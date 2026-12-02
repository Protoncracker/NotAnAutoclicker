use std::cell::RefCell;
use std::time::Duration;

#[link(name = "kernel32")]
extern "system" {
    fn CreateWaitableTimerExW(
        attrs: *const core::ffi::c_void,
        name: *const u16,
        flags: u32,
        access: u32,
    ) -> isize;
    fn SetWaitableTimer(
        timer: isize,
        due_time: *const i64,
        period: i32,
        completion: *const core::ffi::c_void,
        arg: *const core::ffi::c_void,
        resume: i32,
    ) -> i32;
    fn WaitForSingleObject(handle: isize, millis: u32) -> u32;
    fn CloseHandle(handle: isize) -> i32;
}

const CREATE_WAITABLE_TIMER_HIGH_RESOLUTION: u32 = 0x0000_0002;
const TIMER_ALL_ACCESS: u32 = 0x1F_0003;
const INFINITE: u32 = 0xFFFF_FFFF;

/// Owns one waitable timer handle for the thread's lifetime. Closed on thread exit via
/// `Drop`, rather than leaking one handle per dispatch thread spawned.
struct TimerHandle(isize);

impl Drop for TimerHandle {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: TimerHandle uniquely owns this nonzero kernel handle until drop.
            unsafe { CloseHandle(self.0) };
        }
    }
}

thread_local! {
    /// Lazily created on first use, reused for every subsequent wait on this thread. `None`
    /// until first use; `Some(TimerHandle(0))` after a failed creation, so failure is
    /// remembered instead of retried on every call.
    static TIMER: RefCell<Option<TimerHandle>> = const { RefCell::new(None) };
}

/// Sleeps for `duration` using this thread's high-resolution waitable timer.
///
/// Returns `false` if no timer could be created or armed at all, asking the caller to fall
/// back to `thread::sleep` — this keeps a Windows version without high-resolution timer
/// support (or any waitable timer support) working exactly as it did before this path
/// existed, rather than erroring.
pub fn sleep_precise(duration: Duration) -> bool {
    TIMER.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            // SAFETY: null optional pointers request an unnamed timer with default security;
            // flags/access are documented constants and no borrowed data is retained.
            let mut handle = unsafe {
                CreateWaitableTimerExW(
                    std::ptr::null(),
                    std::ptr::null(),
                    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                    TIMER_ALL_ACCESS,
                )
            };
            if handle == 0 {
                // Pre-1803 Windows doesn't understand the high-resolution flag. A plain
                // waitable timer is still tighter than Sleep() alone once the spin tail in
                // `wait_until` covers the remainder.
                // SAFETY: same unnamed/default-security contract, without the optional flag.
                handle = unsafe {
                    CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), 0, TIMER_ALL_ACCESS)
                };
            }
            *slot = Some(TimerHandle(handle));
        }

        let handle = slot.as_ref().expect("just initialized above").0;
        if handle == 0 {
            return false;
        }

        // Negative due time = relative delay, in 100ns units (LARGE_INTEGER). Clamped to
        // at least one unit so a sub-100ns duration can't become zero — SetWaitableTimer
        // treats a non-negative due time as an absolute point in time, which would fire
        // "immediately" for the wrong reason rather than the right one.
        let hundred_ns = (duration.as_nanos() / 100).max(1).min(i64::MAX as u128) as i64;
        let due_time = -hundred_ns;

        // SAFETY: handle is the live thread-local timer; due_time remains valid for this
        // synchronous call and null completion pointers request no asynchronous callback.
        if unsafe { SetWaitableTimer(handle, &due_time, 0, std::ptr::null(), std::ptr::null(), 0) }
            == 0
        {
            return false;
        }
        // SAFETY: handle remains owned by the thread-local TimerHandle for the entire wait.
        unsafe { WaitForSingleObject(handle, INFINITE) };
        true
    })
}
