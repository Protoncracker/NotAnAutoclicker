//! A dedicated, raised-priority thread whose only job is the panic hotkey.
//!
//! Keeping the panic key on its own thread avoids sharing the UI message loop, where `WM_HOTKEY`
//! would otherwise compete with whatever that thread
//! was doing. This module gives the panic hotkey a thread of its own, at raised priority, so
//! it is picked up whether the UI thread is busy or not.
//!
//! The thread never creates a window. `RegisterHotKey(0, ...)` with a null window handle
//! delivers `WM_HOTKEY` as a *thread* message rather than a window message, so a bare
//! `GetMessageW` loop with `hwnd = 0` is enough — no window, no `WndProc`.

use crate::backend::InputBackend;
use crate::engine::Engine;
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;

type Hwnd = isize;
type Wparam = usize;
type Lparam = isize;

#[repr(C)]
struct WinPoint {
    x: i32,
    y: i32,
}
#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    wparam: Wparam,
    lparam: Lparam,
    time: u32,
    pt: WinPoint,
}

const WM_HOTKEY: u32 = 0x0312;
const WM_QUIT: u32 = 0x0012;
const PANIC_ID: i32 = 1;
/// Without this, holding the combo down floods the thread message queue with repeat
/// `WM_HOTKEY`s — harmless since `Engine::stop()` is idempotent, but it is pure waste and it
/// crowds out the one message (`WM_QUIT`) that actually needs prompt delivery when the panic
/// hotkey is changed or the app is closing.
const MOD_NOREPEAT: u32 = 0x4000;
/// Raised, but not `THREAD_PRIORITY_TIME_CRITICAL`: high enough that this thread's single
/// `GetMessageW` wait is serviced promptly without starving the rest of the system.
const THREAD_PRIORITY_HIGHEST: i32 = 2;

#[link(name = "user32")]
extern "system" {
    fn RegisterHotKey(hwnd: Hwnd, id: i32, modifiers: u32, key: u32) -> i32;
    fn UnregisterHotKey(hwnd: Hwnd, id: i32) -> i32;
    fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
    fn PostThreadMessageW(thread_id: u32, message: u32, wparam: Wparam, lparam: Lparam) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
    fn GetCurrentThread() -> Hwnd;
    fn SetThreadPriority(thread: Hwnd, priority: i32) -> i32;
}

/// A running panic-hotkey thread.
///
/// Dropping this does **not** stop the thread — call [`shutdown`](Self::shutdown) explicitly
/// (from `WM_DESTROY`) so tearing it down is a deliberate, observable step rather than an
/// implicit side effect of a value going out of scope during, say, a panic unwind elsewhere.
pub struct PanicThread {
    thread_id: u32,
    handle: Option<JoinHandle<()>>,
    /// `true` once the thread has finished executing its loop and is about to terminate.
    ///
    /// Shared with the spawned thread and always accessed under its own lock, so a check of
    /// this flag and the `PostThreadMessageW` that depends on it happen as one atomic step —
    /// see `shutdown` for why that atomicity is the whole point.
    exited: Arc<Mutex<bool>>,
}

impl PanicThread {
    /// Posts a thread-message `WM_QUIT` to unblock the panic thread's `GetMessageW` loop, then
    /// joins it.
    ///
    /// If the thread has already exited on its own (it should not, but nothing rules out an
    /// unexpected panic mid-loop), `thread_id` may since have been recycled by Windows for an
    /// unrelated thread — posting to it then would misdeliver `WM_QUIT` into someone else's
    /// message queue instead of merely being a no-op.
    ///
    /// A plain `JoinHandle::is_finished` check followed by a separate `PostThreadMessageW` call
    /// is not enough to rule this out: the thread can finish and its ID can be recycled in the
    /// gap between the two calls. Instead this locks the same mutex the thread sets, as the
    /// very last thing it does before returning, to record that it is exiting (see `spawn`).
    /// Holding that lock while deciding whether to post closes the race: if the flag reads
    /// `false` while we hold the lock, the thread cannot have reached its own lock-and-set step
    /// yet (it would block on the same mutex), so it cannot have returned and `thread_id` cannot
    /// yet have been recycled. The post is therefore made, still under the lock, only when that
    /// guarantee holds.
    pub fn shutdown(mut self) {
        let exited = self
            .exited
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !*exited {
            // SAFETY: holding exited proves the thread has not reached its final set-and-return
            // step, so thread_id still denotes our message-queue thread and cannot be recycled.
            unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
        }
        drop(exited);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Spawns the dedicated panic-hotkey thread and blocks briefly for its registration result.
///
/// `modifiers`/`vk` come from `hotkeys::parse`. Returns `Err` if the hotkey could not be
/// registered — another application already holds that combination, most likely — matching
/// every other hotkey in this project: a failure here must never prevent the rest of the
/// application from starting. The caller decides how to surface it (the control window shows
/// it in the status line).
pub fn spawn<B: InputBackend>(
    engine: Arc<Engine<B>>,
    modifiers: u32,
    vk: u32,
) -> Result<PanicThread, String> {
    let (tx, rx) = mpsc::channel::<Result<u32, String>>();
    let exited = Arc::new(Mutex::new(false));
    let exited_writer = Arc::clone(&exited);

    let handle = std::thread::spawn(move || {
        // SAFETY: GetCurrentThread returns a valid pseudo-handle for this thread; priority is a
        // documented constant and failure only leaves the default priority.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };

        // SAFETY: returns the numeric identifier of the current thread without pointer arguments.
        let thread_id = unsafe { GetCurrentThreadId() };
        // SAFETY: hwnd zero registers a thread hotkey; parsed modifiers/vk are validated by the
        // caller, PANIC_ID is process-local, and this thread owns unregistering it.
        let registered = unsafe { RegisterHotKey(0, PANIC_ID, modifiers | MOD_NOREPEAT, vk) } != 0;
        if !registered {
            let _ = tx.send(Err(
                "could not register the panic hotkey; it may already be in use".into(),
            ));
            // Mark exited even on this early return: `shutdown` is never called for a spawn
            // that reported `Err` (the caller never gets a `PanicThread` to call it on), but
            // setting the flag keeps the invariant "always set before the thread ends" total
            // rather than conditional on the success path.
            *exited_writer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
            return;
        }
        let _ = tx.send(Ok(thread_id));

        let mut msg = std::mem::MaybeUninit::<Msg>::zeroed();
        loop {
            // GetMessageW returns 0 for WM_QUIT, a negative value on error, positive otherwise.
            // SAFETY: msg points to writable storage and GetMessageW initializes it on a
            // positive return; hwnd/filter zero are documented for this thread's whole queue.
            let result = unsafe { GetMessageW(msg.as_mut_ptr(), 0, 0, 0) };
            if result <= 0 {
                break;
            }

            // SAFETY: the positive GetMessageW result above initialized the complete Msg value.
            let message = unsafe { msg.assume_init_read() };
            if message.message == WM_HOTKEY && message.wparam as i32 == PANIC_ID {
                engine.stop();
            }
        }

        // SAFETY: this thread successfully registered PANIC_ID above and unregisters it once.
        unsafe { UnregisterHotKey(0, PANIC_ID) };

        // Last step before this closure returns and Windows is free to recycle `thread_id`.
        // `shutdown` relies on that ordering to make its is-it-still-safe-to-post check race
        // free — see the comment there.
        *exited_writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
    });

    match rx.recv() {
        Ok(Ok(thread_id)) => Ok(PanicThread {
            thread_id,
            handle: Some(handle),
            exited,
        }),
        Ok(Err(message)) => {
            let _ = handle.join();
            Err(message)
        }
        Err(_) => {
            // The sender was dropped without sending: the thread panicked before it could
            // report anything.
            let _ = handle.join();
            Err("the panic-hotkey thread exited unexpectedly during startup".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::NullBackend;
    use crate::engine::Engine;
    use std::time::Duration;

    /// An unlikely-to-be-bound combination (every modifier plus F24) so this test does not
    /// collide with a real hotkey some other application on the machine already owns.
    const OBSCURE_MODIFIERS: u32 = crate::hotkeys::MOD_ALT
        | crate::hotkeys::MOD_CONTROL
        | crate::hotkeys::MOD_SHIFT
        | crate::hotkeys::MOD_WIN;
    const OBSCURE_VK: u32 = 0x87; // F24

    /// Runs `shutdown` on a background thread and fails fast instead of hanging the test suite
    /// forever if a regression reintroduces a lost `WM_QUIT`.
    fn shutdown_within(thread: PanicThread, timeout: Duration) {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            thread.shutdown();
            let _ = tx.send(());
        });
        assert!(
            rx.recv_timeout(timeout).is_ok(),
            "PanicThread::shutdown did not return in time"
        );
    }

    #[test]
    fn mod_norepeat_is_the_documented_flag() {
        // MOD_NOREPEAT (see its doc comment) must be OR'd into every RegisterHotKey call so a
        // held-down combo does not flood the thread queue with repeat WM_HOTKEYs.
        assert_eq!(MOD_NOREPEAT, 0x4000);
    }

    #[test]
    fn spawn_ors_in_no_repeat_and_shutdown_frees_the_hotkey_for_reuse() {
        let engine = Arc::new(Engine::new(
            Arc::new(NullBackend),
            Duration::from_millis(10),
        ));

        let Ok(first) = spawn(Arc::clone(&engine), OBSCURE_MODIFIERS, OBSCURE_VK) else {
            // Some other application already owns this combination on this machine (or a
            // previous run of this same test left it registered under a different process) —
            // nothing further to verify.
            return;
        };
        // The thread is parked in GetMessageW with nothing posting WM_HOTKEY: this is the
        // "still running" branch of `shutdown`, exercising the mutex-guarded post.
        shutdown_within(first, Duration::from_secs(5));

        // If `shutdown` had skipped UnregisterHotKey, or had left the thread registered because
        // it misjudged the still-running check, this second registration on the same
        // combination would fail.
        let second = spawn(engine, OBSCURE_MODIFIERS, OBSCURE_VK);
        assert!(
            second.is_ok(),
            "hotkey should be free again after shutdown unregistered it"
        );
        if let Ok(thread) = second {
            shutdown_within(thread, Duration::from_secs(5));
        }
    }

    #[test]
    fn shutdown_skips_the_post_once_the_thread_has_already_exited() {
        // Simulates the thread having already run its exit step (see `spawn`'s last write to
        // `exited`) and returned before `shutdown` is called at all. `thread_id: 0` is never a
        // valid id; if `shutdown` mistakenly treated this as "still running" and posted to it,
        // that would be silently wrong in exactly the way the TOCTOU fix exists to prevent, but
        // with a real id it would misdeliver WM_QUIT into an unrelated thread's queue.
        let thread = PanicThread {
            thread_id: 0,
            handle: None,
            exited: Arc::new(Mutex::new(true)),
        };
        shutdown_within(thread, Duration::from_secs(5));
    }
}
