//! Dispatch loops and the safe-release state machine.
//!
//! The invariant this module exists to guarantee (IntentBlueprint success metric): **no exit
//! path from a `run_*` method can leave a button or key held, or the engine believing it is
//! running.** Every `run_*` is a thin wrapper that routes its outcome — success, early break,
//! or backend error — through `Engine::finish`, which stops the engine and releases
//! everything tracked as held. Nothing returns to the caller before that has happened.
//!
//! Held-button and held-key tracking are deliberately *pessimistic*: the flag is raised
//! **before** the press is sent and lowered only **after** a release is confirmed. A crash or
//! rejection between the two therefore over-reports a hold, costing at most one spurious
//! release, instead of under-reporting one and stranding a physically-held button or key on
//! the user's desktop.

use crate::{
    backend::InputBackend,
    macro_engine::{Macro, MacroPlayer},
    replay::{Recording, ReplayPlayer},
    synthetic_pointer::TargetedPointerEvent,
    timing::{saturating_add, scale_duration, wait_until},
    types::{
        InputEvent, MacroActionKind, MouseButton, Point, TargetPauseReason, TargetPoint, TargetSpec,
    },
};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// Longest a mode loop sleeps before re-checking `running`, so a stop request is honoured
/// promptly even when the mode itself has nothing to do (Long Click, idle multipoint).
const STOP_POLL: Duration = Duration::from_millis(20);

/// How long a foreground-gated loop waits before re-checking whether its target regained the
/// foreground. Short enough that dispatch resumes promptly once the window comes forward,
/// long enough that the polling itself costs nothing measurable.
const GATE_POLL: Duration = Duration::from_millis(20);

/// Floor for `run_replay`'s speed multiplier. `replay_loop` divides a recorded offset by
/// `speed`; below this floor a long recording's offset can divide out to `f64::INFINITY`.
/// Comfortably below any speed a user would ever choose, so this only ever clamps pathological
/// values, not real ones. This floor alone does not make the quotient safe to hand to
/// `Duration::from_secs_f64`: an ordinary large offset divided by a speed at this floor is still
/// finite but can exceed `Duration::MAX`, which that call also panics on — `replay_loop` routes
/// the division through `timing::scale_duration`, which clamps that case too.
const MIN_REPLAY_SPEED: f64 = 1e-6;

/// Decides whether a [`TargetSpec`] currently owns the foreground.
///
/// Dispatch either fires unconditionally (`AlwaysForeground`, the default — no gating,
/// exactly like a physical mouse) or only while
/// a named process/title is in front (`target::windows::WindowsForegroundGate`). Tests
/// substitute a fake to make skip/resume behavior deterministic without a real desktop.
pub trait ForegroundGate: Send + Sync + 'static {
    /// Returns whether `target` currently permits dispatch.
    ///
    /// Implementations must be thread-safe and should fail closed when they cannot validate a
    /// target. The method is called at most once per authored action, not from a spin loop.
    fn is_target_foreground(&self, target: &TargetSpec) -> bool;
}

/// No gating: every target is always considered foreground. This is the engine's default, so
/// dispatch behaves exactly as it did before targeting existed unless a target is explicitly set.
pub struct AlwaysForeground;

impl ForegroundGate for AlwaysForeground {
    fn is_target_foreground(&self, _: &TargetSpec) -> bool {
        true
    }
}

/// Thread-safe dispatch coordinator with pessimistic held-input ownership.
///
/// One engine may be shared across the UI, dispatch, and emergency-stop threads. Mode loops are
/// synchronous: callers own the thread until the loop ends, while [`Engine::stop`] may be called
/// concurrently. Every terminal path releases tracked input before returning.
pub struct Engine<B: InputBackend> {
    backend: Arc<B>,
    running: AtomicBool,
    interval_us: AtomicU64,
    clicks: AtomicU64,
    /// Indexed by `MouseButton::code()`. See the module note on pessimistic tracking.
    held: [AtomicBool; 3],
    /// Indexed by the low 8 bits of a VK code — Win32 virtual-key codes are byte-sized, and
    /// `InputEvent`/`MacroActionKind` carry `u16` only for header-format headroom.
    held_keys: [AtomicBool; 256],
    /// Set when the most recent `release_held` pass left a button or key it couldn't release,
    /// meaning it may genuinely still be down; cleared the next time `release_held` finds
    /// nothing left outstanding. See `release_held` for why this is recomputed per pass rather
    /// than latched permanently once anything has ever failed.
    release_failed: AtomicBool,
    /// Foreground-gating target, set before a run starts via `set_target`. Read at most once
    /// per dispatched action, never per spin iteration, so a `Mutex` here does not reintroduce
    /// unbounded wait latency on the hot dispatch path.
    target: Mutex<Option<TargetSpec>>,
    gate: Arc<dyn ForegroundGate>,
    /// Serializes synthetic down/up/release ownership. `Some(point)` is pessimistically set
    /// before down and cleared only after an accepted up.
    synthetic_contact: Mutex<Option<Point>>,
    double_click: AtomicBool,
    run_state: AtomicU64,
    pause_reason: AtomicU64,
}

impl<B: InputBackend> Engine<B> {
    /// Creates an idle engine using `backend`, `interval`, and unconditional foreground access.
    ///
    /// Zero is preserved as the explicit uncapped Free Run value. A positive sub-microsecond
    /// duration is normalized to one microsecond so it cannot accidentally become uncapped.
    pub fn new(backend: Arc<B>, interval: Duration) -> Self {
        Self::with_gate(backend, interval, Arc::new(AlwaysForeground))
    }

    /// As `new`, but with an explicit foreground gate — real desktop code injects
    /// `target::windows::WindowsForegroundGate`; tests inject a fake.
    pub fn with_gate(backend: Arc<B>, interval: Duration, gate: Arc<dyn ForegroundGate>) -> Self {
        Self {
            backend,
            running: AtomicBool::new(false),
            interval_us: AtomicU64::new(Self::interval_micros(interval)),
            clicks: AtomicU64::new(0),
            held: [
                AtomicBool::new(false),
                AtomicBool::new(false),
                AtomicBool::new(false),
            ],
            held_keys: std::array::from_fn(|_| AtomicBool::new(false)),
            release_failed: AtomicBool::new(false),
            target: Mutex::new(None),
            gate,
            synthetic_contact: Mutex::new(None),
            double_click: AtomicBool::new(false),
            run_state: AtomicU64::new(0),
            pause_reason: AtomicU64::new(0),
        }
    }

    // ---------- state ----------

    /// Converts a `Duration` to the microsecond count `interval_us` stores, clamping instead of
    /// truncating when it doesn't fit in a `u64`. Exact zero is reserved for uncapped Free Run.
    /// Positive sub-microsecond durations clamp to one microsecond, while oversized durations
    /// clamp to `u64::MAX`; neither boundary may silently wrap into the uncapped sentinel.
    fn interval_micros(duration: Duration) -> u64 {
        if duration.is_zero() {
            0
        } else {
            duration.as_micros().clamp(1, u64::MAX as u128) as u64
        }
    }

    /// Atomically updates the interval used by free-running click modes.
    ///
    /// Zero selects uncapped Free Run. Positive sub-microsecond and oversized durations clamp to
    /// the nearest representable positive microsecond interval instead of becoming uncapped or
    /// wrapping. The `Result` shape remains for public-interface compatibility.
    pub fn set_free_run_interval(&self, duration: Duration) -> Result<(), &'static str> {
        self.interval_us
            .store(Self::interval_micros(duration), Ordering::Release);
        Ok(())
    }

    /// Returns the current free-running interval from an atomic snapshot.
    pub fn interval(&self) -> Duration {
        Duration::from_micros(self.interval_us.load(Ordering::Acquire))
    }
    /// Sets whether Free Run dispatches two consecutive clicks per tick (`true`) or one (`false`).
    pub fn set_double_click(&self, enabled: bool) {
        self.double_click.store(enabled, Ordering::Release);
    }
    /// Returns whether Free Run double-click action is enabled.
    pub fn double_click(&self) -> bool {
        self.double_click.load(Ordering::Acquire)
    }
    /// Marks the engine running. This does not spawn a thread or dispatch input by itself.
    pub fn start(&self) {
        self.running.store(true, Ordering::Release);
    }
    /// Returns whether dispatch has been marked running.
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }
    /// Returns the monotonically increasing count of accepted click actions.
    pub fn click_count(&self) -> u64 {
        self.clicks.load(Ordering::Acquire)
    }
    /// 0 Idle, 1 Running, 2 Paused, 3 Stopping, 4 Error.
    pub fn observable_run_state(&self) -> u64 {
        self.run_state.load(Ordering::Acquire)
    }
    /// Returns the current target-related pause reason, or `None` when not target-paused.
    pub fn pause_reason(&self) -> Option<TargetPauseReason> {
        match self.pause_reason.load(Ordering::Acquire) {
            1 => Some(TargetPauseReason::Closed),
            2 => Some(TargetPauseReason::RecycledWindow),
            3 => Some(TargetPauseReason::NotForeground),
            4 => Some(TargetPauseReason::Minimized),
            5 => Some(TargetPauseReason::PointOutsideClient),
            6 => Some(TargetPauseReason::PointCovered),
            7 => Some(TargetPauseReason::InspectionDenied),
            _ => None,
        }
    }

    /// Sets (or clears, with `None`) the foreground-gating target. Takes effect on the next
    /// `run_*` call; changing it mid-run is not supported (dispatch threads read it once at
    /// each action, so a change becomes visible on the next action, but there is no promise of
    /// exactly when).
    pub fn set_target(&self, target: Option<TargetSpec>) {
        if let Ok(mut guard) = self.target.lock() {
            *guard = target;
        }
    }

    /// Clones the current dispatch target.
    ///
    /// A poisoned target lock fails closed to `None` rather than panicking.
    pub fn target(&self) -> Option<TargetSpec> {
        self.target.lock().ok().and_then(|guard| guard.clone())
    }

    /// True when a release attempt was rejected and a button or key may still physically be down.
    pub fn release_failed(&self) -> bool {
        self.release_failed.load(Ordering::Acquire)
    }

    /// True while any button or key is tracked as pressed. Exposed for tests and status display.
    pub fn any_held(&self) -> bool {
        self.held.iter().any(|h| h.load(Ordering::Acquire))
            || self.held_keys.iter().any(|h| h.load(Ordering::Acquire))
            || self
                .synthetic_contact
                .lock()
                .map(|v| v.is_some())
                .unwrap_or(true)
    }

    /// Requests a stop and releases everything tracked as held. Idempotent and safe to call
    /// from any thread, including from the panic-hotkey thread while a dispatch loop is
    /// mid-flight.
    pub fn stop(&self) {
        self.running.store(false, Ordering::Release);
        self.run_state.store(3, Ordering::Release);
        self.release_held();
    }

    /// Sends a release for each button and key tracked as held. A flag is cleared only once its
    /// release is accepted; if the backend rejects it, the flag stays raised so a later call
    /// retries it.
    ///
    /// `release_failed` is recomputed from the live `held`/`held_keys` state after the attempts
    /// above, not OR'd into forever and not taken from a boolean this call accumulated locally
    /// while it ran: it is set when something is genuinely still held *as of right now*, and
    /// cleared when nothing is, so a retry that actually succeeds stops being reported as a
    /// failure. Leaving it permanently latched once anything ever failed once would keep
    /// telling the user a button might still be down after a later stop had actually cleared it
    /// — `release_failed` should only stay set when the OS itself rejected the release.
    ///
    /// Reading `any_held()` fresh here (rather than storing a `still_held` bool this call
    /// tracked across its own loop) matters under concurrency: `stop()` is documented safe to
    /// call from any thread, including from a panic hotkey racing `finish()`'s own internal
    /// `stop()` on the dispatch thread. Two overlapping `release_held()` calls can both attempt
    /// to release the same slot; if each call instead stored a boolean it computed purely from
    /// its own attempts, whichever call's `store` lands last would win outright — even if that
    /// call's own view was the stale one, discarding a more current result the other call had
    /// already written. Deriving the stored value from the shared atomics instead means
    /// whichever call finishes last reports the true state as of that moment, not a snapshot
    /// frozen at the start of its own pass.
    pub fn release_held(&self) {
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            let slot = &self.held[button.code() as usize];
            if !slot.load(Ordering::Acquire) {
                continue;
            }
            if self.backend.send(InputEvent::MouseUp(button)).is_ok() {
                slot.store(false, Ordering::Release);
            }
        }
        for (code, slot) in self.held_keys.iter().enumerate() {
            if !slot.load(Ordering::Acquire) {
                continue;
            }
            if self.backend.send(InputEvent::KeyUp(code as u16)).is_ok() {
                slot.store(false, Ordering::Release);
            }
        }
        if let Ok(mut contact) = self.synthetic_contact.lock() {
            if let Some(point) = *contact {
                if self
                    .backend
                    .send_targeted_pointer(TargetedPointerEvent::PrimaryUp(point))
                    .is_ok()
                {
                    *contact = None;
                }
            }
        }
        self.release_failed
            .store(self.any_held(), Ordering::Release);
        if !self.is_running() {
            self.run_state
                .store(if self.release_failed() { 4 } else { 0 }, Ordering::Release);
        }
    }

    /// Terminal step for every `run_*`: stop dispatch and release everything held before the
    /// outcome reaches the caller. Routing all exits through here is what makes the
    /// safe-release invariant hold for error paths, not just clean ones.
    fn finish(&self, outcome: Result<(), String>) -> Result<(), String> {
        self.stop();
        outcome
    }

    /// True when dispatch is allowed to act right now: no target set, or the target owns the
    /// foreground. Checked once per action, not per tick, so its cost never lands on a spin loop.
    fn foreground_ok(&self) -> bool {
        match self.target.lock() {
            Ok(guard) => match &*guard {
                None => true,
                Some(target) => self.gate.is_target_foreground(target),
            },
            Err(_) => true,
        }
    }

    // ---------- dispatch primitives ----------

    /// Executes one authored macro action, maintaining held-button and held-key tracking.
    fn action(&self, action: MacroActionKind) -> Result<(), String> {
        match action {
            MacroActionKind::Click(button) => {
                // Raise before the press: a click is one atomic down+up at the backend, but a
                // partial acceptance still leaves the button down, and the flag is what gets
                // it released.
                self.held[button.code() as usize].store(true, Ordering::Release);
                self.backend.click(button)?;
                self.held[button.code() as usize].store(false, Ordering::Release);
                self.clicks.fetch_add(1, Ordering::Relaxed);
            }
            MacroActionKind::Down(button) => {
                self.held[button.code() as usize].store(true, Ordering::Release);
                self.backend.send(InputEvent::MouseDown(button))?;
            }
            MacroActionKind::Up(button) => {
                self.backend.send(InputEvent::MouseUp(button))?;
                self.held[button.code() as usize].store(false, Ordering::Release);
            }
            MacroActionKind::MoveTo(point) => self.backend.send(InputEvent::MouseMove(point))?,
            MacroActionKind::KeyPress(key) => {
                let slot = &self.held_keys[(key & 0xFF) as usize];
                slot.store(true, Ordering::Release);
                self.backend.send(InputEvent::KeyDown(key))?;
                self.backend.send(InputEvent::KeyUp(key))?;
                slot.store(false, Ordering::Release);
            }
            MacroActionKind::KeyDown(key) => {
                self.held_keys[(key & 0xFF) as usize].store(true, Ordering::Release);
                self.backend.send(InputEvent::KeyDown(key))?;
            }
            MacroActionKind::KeyUp(key) => {
                self.backend.send(InputEvent::KeyUp(key))?;
                self.held_keys[(key & 0xFF) as usize].store(false, Ordering::Release);
            }
        }
        Ok(())
    }

    /// Replays an already-captured `InputEvent` (Replay mode) rather than an authored action.
    /// Counts a click on the completing mouse-up of a pair.
    fn dispatch_event(&self, event: InputEvent) -> Result<(), String> {
        match event {
            InputEvent::MouseDown(button) => {
                self.held[button.code() as usize].store(true, Ordering::Release);
                self.backend.send(InputEvent::MouseDown(button))?;
            }
            InputEvent::MouseUp(button) => {
                self.backend.send(InputEvent::MouseUp(button))?;
                self.held[button.code() as usize].store(false, Ordering::Release);
                self.clicks.fetch_add(1, Ordering::Relaxed);
            }
            InputEvent::MouseMove(point) => self.backend.send(InputEvent::MouseMove(point))?,
            InputEvent::KeyDown(key) => {
                self.held_keys[(key & 0xFF) as usize].store(true, Ordering::Release);
                self.backend.send(InputEvent::KeyDown(key))?;
            }
            InputEvent::KeyUp(key) => {
                self.backend.send(InputEvent::KeyUp(key))?;
                self.held_keys[(key & 0xFF) as usize].store(false, Ordering::Release);
            }
        }
        Ok(())
    }
}

mod modes;

#[cfg(test)]
mod tests;
