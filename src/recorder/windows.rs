use super::*;
use crate::{
    ring_buffer::SpscRing,
    types::{MouseButton, Point},
};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering},
        Mutex, OnceLock,
    },
    thread::JoinHandle,
    time::Duration,
};

type Wparam = usize;
type Lparam = isize;
type Lresult = isize;

const WH_MOUSE_LL: i32 = 14;
const WH_KEYBOARD_LL: i32 = 13;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_MBUTTONDOWN: u32 = 0x0207;
const WM_MBUTTONUP: u32 = 0x0208;
const WM_KEYDOWN: u32 = 0x0100;
const WM_KEYUP: u32 = 0x0101;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_SYSKEYUP: u32 = 0x0105;

/// Ring capacity, in events. Power of two, as `SpscRing` requires. Sized so a drain thread
/// stalled for a full scheduling quantum still cannot overflow it at a 1 kHz mouse report
/// rate; at ~24 bytes per slot this is ~48 KB, allocated once when recording first starts.
const RING_CAPACITY: usize = 2048;

/// How long the drain thread sleeps between sweeps. Short enough that the ring stays
/// nearly empty, long enough that draining costs no measurable CPU.
const DRAIN_INTERVAL: Duration = Duration::from_millis(2);

#[repr(C)]
struct MsllHookStruct {
    pt: Point,
    mouse_data: u32,
    flags: u32,
    time: u32,
    extra: usize,
}
#[repr(C)]
struct KbdllHookStruct {
    vk_code: u32,
    scan_code: u32,
    flags: u32,
    time: u32,
    extra: usize,
}

#[link(name = "user32")]
extern "system" {
    fn SetWindowsHookExW(
        id_hook: i32,
        proc: Option<extern "system" fn(i32, Wparam, Lparam) -> Lresult>,
        hmod: isize,
        thread_id: u32,
    ) -> isize;
    fn UnhookWindowsHookEx(hook: isize) -> i32;
    fn CallNextHookEx(hook: isize, code: i32, wparam: Wparam, lparam: Lparam) -> Lresult;
}

/// Capture queue. Producers are the mouse and keyboard hook callbacks (serialized on the
/// same thread, see the module note); consumer is the drain thread. Exactly one producer
/// and one consumer are ever live at a time, which is what `SpscRing` requires — see
/// `begin_recording` and `end_recording` for how that is sequenced.
static EVENTS: OnceLock<SpscRing<(Instant, InputEvent), RING_CAPACITY>> = OnceLock::new();
/// Live mouse-hook handle, or 0. An atomic rather than a `Mutex` because the callback reads it.
static HOOK: AtomicIsize = AtomicIsize::new(0);
/// Live keyboard-hook handle, or 0.
static KEYBOARD_HOOK: AtomicIsize = AtomicIsize::new(0);
/// Drives the drain thread's lifetime.
static DRAINING: AtomicBool = AtomicBool::new(false);
/// True between `begin_recording` and `end_recording`, for UI status.
static RECORDING: AtomicBool = AtomicBool::new(false);
/// Events successfully queued this session, for a live count without touching the log.
static CAPTURED: AtomicU64 = AtomicU64::new(0);
/// Events discarded because the ring was full. Surfaced rather than silently swallowed.
static DROPPED: AtomicU64 = AtomicU64::new(0);
/// The drain thread's handle, and the log it hands back on exit.
static DRAIN_THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
static FINISHED: Mutex<Option<Recording>> = Mutex::new(None);

fn events() -> &'static SpscRing<(Instant, InputEvent), RING_CAPACITY> {
    EVENTS.get_or_init(SpscRing::new)
}

/// The low-level mouse hook.
///
/// Hard constraint: no locks, no allocation, no blocking calls. Windows will silently
/// remove a hook whose callback overruns `LowLevelHooksTimeout`, which would end the
/// recording without any error surfacing. Everything expensive happens on the drain thread.
extern "system" fn mouse_hook_proc(code: i32, wparam: Wparam, lparam: Lparam) -> Lresult {
    if code >= 0 {
        let event = match wparam as u32 {
            WM_LBUTTONDOWN => Some(InputEvent::MouseDown(MouseButton::Left)),
            WM_LBUTTONUP => Some(InputEvent::MouseUp(MouseButton::Left)),
            WM_RBUTTONDOWN => Some(InputEvent::MouseDown(MouseButton::Right)),
            WM_RBUTTONUP => Some(InputEvent::MouseUp(MouseButton::Right)),
            WM_MBUTTONDOWN => Some(InputEvent::MouseDown(MouseButton::Middle)),
            WM_MBUTTONUP => Some(InputEvent::MouseUp(MouseButton::Middle)),
            WM_MOUSEMOVE => {
                // Only dereference the payload for the one message that needs coordinates.
                // SAFETY: for a non-negative WH_MOUSE_LL callback, Windows documents lparam as
                // a valid MSLLHOOKSTRUCT pointer for the duration of this callback.
                let data = unsafe { &*(lparam as *const MsllHookStruct) };
                Some(InputEvent::MouseMove(Point {
                    x: data.pt.x,
                    y: data.pt.y,
                }))
            }
            _ => None,
        };
        if let Some(event) = event {
            if events().push((Instant::now(), event)).is_ok() {
                CAPTURED.fetch_add(1, Ordering::Relaxed);
            } else {
                DROPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    // SAFETY: forwarding the exact hook parameters is required by the hook contract; the stored
    // handle is either the active hook or zero, which CallNextHookEx explicitly accepts.
    unsafe { CallNextHookEx(HOOK.load(Ordering::Relaxed), code, wparam, lparam) }
}

/// The low-level keyboard hook. Same constraints as `mouse_hook_proc`: no locks, no
/// allocation. `WM_SYSKEYDOWN`/`WM_SYSKEYUP` (keys pressed with Alt held) are captured
/// too, so a recorded gesture that used an Alt-combo replays faithfully.
extern "system" fn keyboard_hook_proc(code: i32, wparam: Wparam, lparam: Lparam) -> Lresult {
    if code >= 0 {
        let event = match wparam as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                // SAFETY: for a non-negative WH_KEYBOARD_LL callback, Windows documents lparam
                // as a valid KBDLLHOOKSTRUCT pointer for this callback's duration.
                let data = unsafe { &*(lparam as *const KbdllHookStruct) };
                Some(InputEvent::KeyDown(data.vk_code as u16))
            }
            WM_KEYUP | WM_SYSKEYUP => {
                // SAFETY: same WH_KEYBOARD_LL payload guarantee as the key-down branch above.
                let data = unsafe { &*(lparam as *const KbdllHookStruct) };
                Some(InputEvent::KeyUp(data.vk_code as u16))
            }
            _ => None,
        };
        if let Some(event) = event {
            if events().push((Instant::now(), event)).is_ok() {
                CAPTURED.fetch_add(1, Ordering::Relaxed);
            } else {
                DROPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    // SAFETY: forwards the unchanged callback parameters; a zero/stale previous-hook handle is
    // documented as ignored by CallNextHookEx on current Windows.
    unsafe { CallNextHookEx(KEYBOARD_HOOK.load(Ordering::Relaxed), code, wparam, lparam) }
}

/// Pops everything currently queued into `recorder`. Returns the number drained.
fn drain_into(recorder: &mut Recorder) -> usize {
    let mut count = 0;
    while let Some((at, event)) = events().pop() {
        recorder.record_at(at, event);
        count += 1;
    }
    count
}

/// Starts capturing mouse and keyboard input.
///
/// Must be called from the thread that pumps the message loop: low-level hooks are
/// dispatched through that thread's queue. Idempotent — calling it while already
/// recording is a no-op that keeps the existing session.
pub fn begin_recording() -> Result<(), String> {
    if RECORDING.load(Ordering::Acquire) {
        return Ok(());
    }

    // Retire any previous drain thread before touching the ring, so there is never more
    // than one consumer.
    join_drain_thread();

    let mut recorder = Recorder::new();
    drain_into(&mut recorder); // discard anything stale left in the ring
    recorder.start();

    CAPTURED.store(0, Ordering::Release);
    DROPPED.store(0, Ordering::Release);
    FINISHED
        .lock()
        .map_err(|_| "recorder state poisoned")?
        .take();

    // SAFETY: callback uses the required system ABI and has process lifetime; module/thread zero
    // is the documented form for a global low-level hook installed from this executable.
    let mouse_handle = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), 0, 0) };
    if mouse_handle == 0 {
        return Err("failed to install the mouse hook".into());
    }
    HOOK.store(mouse_handle, Ordering::Release);

    // SAFETY: same callback lifetime and global low-level-hook contract as the mouse hook.
    let keyboard_handle =
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), 0, 0) };
    if keyboard_handle == 0 {
        // Don't leave the mouse hook dangling on a partial failure.
        // SAFETY: mouse_handle was returned successfully above and is still owned here.
        unsafe { UnhookWindowsHookEx(mouse_handle) };
        HOOK.store(0, Ordering::Release);
        return Err("failed to install the keyboard hook".into());
    }
    KEYBOARD_HOOK.store(keyboard_handle, Ordering::Release);

    DRAINING.store(true, Ordering::Release);
    RECORDING.store(true, Ordering::Release);
    let thread = std::thread::spawn(move || {
        let mut recorder = recorder;
        while DRAINING.load(Ordering::Acquire) {
            drain_into(&mut recorder);
            std::thread::sleep(DRAIN_INTERVAL);
        }
        drain_into(&mut recorder); // final sweep after the hooks are gone
        if let Ok(mut slot) = FINISHED.lock() {
            *slot = Some(recorder.stop());
        }
    });
    if let Ok(mut slot) = DRAIN_THREAD.lock() {
        *slot = Some(thread);
    }
    Ok(())
}

/// Stops capturing and returns everything recorded since `begin_recording`.
///
/// Order matters: both hooks are removed first so the producers are provably finished,
/// then the drain thread is told to stop and joined, so its final sweep sees an empty ring
/// and no event can be lost between the two.
pub fn end_recording() -> Recording {
    let mouse_handle = HOOK.swap(0, Ordering::AcqRel);
    if mouse_handle != 0 {
        // SAFETY: the atomic swap transfers ownership of this live hook handle to this branch.
        unsafe { UnhookWindowsHookEx(mouse_handle) };
    }
    let keyboard_handle = KEYBOARD_HOOK.swap(0, Ordering::AcqRel);
    if keyboard_handle != 0 {
        // SAFETY: the atomic swap transfers ownership of this live hook handle to this branch.
        unsafe { UnhookWindowsHookEx(keyboard_handle) };
    }
    RECORDING.store(false, Ordering::Release);
    DRAINING.store(false, Ordering::Release);
    join_drain_thread();
    FINISHED
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
        .unwrap_or_default()
}

fn join_drain_thread() {
    let thread = DRAIN_THREAD.lock().ok().and_then(|mut slot| slot.take());
    if let Some(thread) = thread {
        let _ = thread.join();
    }
}

/// Returns whether the low-level hooks and drain session are currently active.
pub fn is_recording() -> bool {
    RECORDING.load(Ordering::Acquire)
}

/// Events captured so far this session. Read from the hook's own counter, so it stays live
/// even if the drain thread is momentarily behind.
pub fn recorded_len() -> usize {
    CAPTURED.load(Ordering::Relaxed) as usize
}

/// Events discarded because the queue was full. Non-zero means the recording has gaps and
/// the UI must say so rather than presenting it as complete.
pub fn dropped_events() -> u64 {
    DROPPED.load(Ordering::Relaxed)
}
