//! Wait scheduling for the dispatch loop.
//!
//! A pure `sleep` cannot hit a sub-millisecond deadline: the OS scheduler's granularity is
//! coarser than the intervals this tool targets. A pure spin hits it exactly but pins a core
//! for the entire wait. [`wait_until`] does both — sleep for everything except the final
//! [`SPIN_WINDOW`], then spin out the remainder — so a 1 ms interval costs roughly 100 µs of
//! busy-waiting instead of a saturated core.
//!
//! On Windows, the sleep half goes through a per-thread high-resolution waitable timer
//! (`CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`, Windows 10 1803+) instead of `thread::sleep`,
//! tightening the sleep's own precision to roughly 0.5ms instead of the default ~15.6ms
//! scheduler quantum. If timer creation or arming fails for any reason — an older Windows
//! version, a policy blocking the handle — `wait_until` silently falls back to `thread::sleep`,
//! so behavior degrades to exactly what shipped before this existed rather than erroring.
//!
//! The split arithmetic is factored out as [`split_wait`] so it can be tested deterministically
//! without depending on how the host actually schedules threads.

use std::time::{Duration, Instant};

/// How long before the deadline to stop sleeping and start spinning. Comfortably wider than
/// typical scheduler jitter, narrow enough that the busy-wait stays negligible.
pub const SPIN_WINDOW: Duration = Duration::from_micros(100);

/// Splits `remaining` into `(sleep_for, spin_for)`.
///
/// A wait shorter than the spin window is spun entirely: sleeping for it would overshoot the
/// deadline by more than the wait itself.
pub fn split_wait(remaining: Duration) -> (Duration, Duration) {
    if remaining > SPIN_WINDOW {
        (remaining - SPIN_WINDOW, SPIN_WINDOW)
    } else {
        (Duration::ZERO, remaining)
    }
}

/// Fallback step used only when `instant + duration` itself would overflow — i.e. only for
/// inputs already this pathological. Deliberately short: every dispatch loop in `engine.rs`
/// re-checks `running` only *after* its `wait_until` call returns, so this fallback stands in
/// for "keep that stop-check cadence intact" rather than "push the deadline out as far as
/// possible." A caller stuck repeatedly hitting the overflow branch (a user-set interval near
/// `Duration::MAX`, for instance) still notices `running` go false within roughly this long on
/// each pass, not roughly never — the difference between a 50ms-late stop and one that needs a
/// wait measured in hours to be noticed.
const OVERFLOW_FALLBACK: Duration = Duration::from_millis(50);

/// Conservative floor for [`scale_duration`]'s clamp, kept comfortably below the true
/// `Duration::MAX.as_secs_f64()` (~1.8446744e19). `Duration::from_secs_f64` panics via its own
/// bit-level bounds check, not via a simple comparison against that constant, so clamping right
/// up against the literal value risks landing on the wrong side of its exact float-precision
/// boundary. Values at or past this floor are far beyond any real recording or speed a caller
/// would supply, so returning `Duration::MAX` for all of them (without ever handing the
/// oversized quotient to `from_secs_f64`) loses nothing a real caller could observe.
const SCALE_DURATION_MAX_SECS: f64 = 1.8e19;

/// Divides `duration` by `speed`, returning `Duration::MAX` instead of panicking when the
/// quotient is non-finite or would exceed what a `Duration` can represent.
///
/// `Duration::from_secs_f64` panics on two distinct inputs: a non-finite value (`NaN`/`±∞`), and
/// a *finite* value whose magnitude exceeds `Duration::MAX`. A speed floor alone (as
/// `engine::MIN_REPLAY_SPEED` applies before calling this) only rules out the first case: an
/// ordinary, realistically-sized recorded offset divided by a speed sitting at that floor can
/// still produce a finite quotient larger than `Duration::MAX` (e.g. an offset of
/// `2 * 10^13` seconds — itself far under `Duration::MAX` — divided by `1e-6` is `2e19`, past
/// `Duration::MAX.as_secs_f64() ~= 1.8446744e19`). This function is the single place that
/// quotient is turned into a `Duration`, so it is the one place that has to guard both panic
/// conditions.
pub fn scale_duration(duration: Duration, speed: f64) -> Duration {
    let scaled_secs = duration.as_secs_f64() / speed;
    if !scaled_secs.is_finite() || scaled_secs >= SCALE_DURATION_MAX_SECS {
        Duration::MAX
    } else if scaled_secs <= 0.0 {
        Duration::ZERO
    } else {
        Duration::from_secs_f64(scaled_secs)
    }
}

/// Adds `duration` to `instant`, saturating instead of panicking when the result would overflow
/// what the platform can represent.
///
/// `Instant + Duration` panics on overflow, and `Cargo.toml` sets `panic = "abort"` for release
/// builds — an overflow here would abort the whole process before
/// `Engine::finish` ever ran its release path, the one panic class an abort build does not
/// unwind through. The values that drive this arithmetic in `engine.rs` — a synchronous-mode
/// interval (unclamped, unlike the free-run interval), a multipoint phase/interval, a replay
/// offset scaled by an arbitrary speed — are all consumer-facing inputs, so this has to degrade
/// to "push the deadline out and let `running` be rechecked soon" instead of taking the process
/// — and every held button with it — down.
pub fn saturating_add(instant: Instant, duration: Duration) -> Instant {
    instant
        .checked_add(duration)
        .unwrap_or_else(|| instant.checked_add(OVERFLOW_FALLBACK).unwrap_or(instant))
}

/// Blocks until `target`. Returns immediately if the deadline has already passed, so a loop
/// that has fallen behind catches up rather than compounding the lag.
pub fn wait_until(target: Instant) {
    let now = Instant::now();
    if target <= now {
        return;
    }

    let (sleep, _) = split_wait(target - now);
    if !sleep.is_zero() {
        #[cfg(windows)]
        let handled = windows::sleep_precise(sleep);
        #[cfg(not(windows))]
        let handled = false;

        if !handled {
            std::thread::sleep(sleep);
        }
    }

    // Sleep may return early or late; spin out whatever is actually left.
    while Instant::now() < target {
        std::hint::spin_loop();
    }
}

#[cfg(windows)]
mod windows;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_long_wait() {
        assert_eq!(
            split_wait(Duration::from_millis(1)),
            (Duration::from_micros(900), Duration::from_micros(100))
        );
    }

    #[test]
    fn keeps_short_wait_spinning() {
        assert_eq!(
            split_wait(Duration::from_micros(5)),
            (Duration::ZERO, Duration::from_micros(5))
        );
    }

    #[test]
    fn spins_the_whole_window_at_the_boundary() {
        assert_eq!(split_wait(SPIN_WINDOW), (Duration::ZERO, SPIN_WINDOW));
    }

    #[test]
    fn a_zero_wait_asks_for_nothing() {
        assert_eq!(split_wait(Duration::ZERO), (Duration::ZERO, Duration::ZERO));
    }

    #[test]
    fn a_past_deadline_returns_immediately() {
        let started = Instant::now();
        wait_until(started - Duration::from_secs(1));
        assert!(
            started.elapsed() < Duration::from_millis(50),
            "an expired deadline must not block"
        );
    }

    #[test]
    fn hits_a_short_deadline() {
        // Exercises the real platform path on Windows (the high-resolution timer or its
        // fallback); on other hosts, the plain sleep-then-spin path.
        let target = Instant::now() + Duration::from_millis(5);
        wait_until(target);
        assert!(Instant::now() >= target);
    }

    #[test]
    fn repeated_waits_on_one_thread_reuse_the_timer_without_hanging() {
        // Regression guard for the thread-local timer handle: creating it once and reusing it
        // must not deadlock or leak in a way that breaks the second call.
        for _ in 0..5 {
            wait_until(Instant::now() + Duration::from_micros(200));
        }
    }

    #[test]
    fn saturating_add_does_not_panic_on_overflow() {
        // A raw `Instant::now() + Duration::MAX` panics; this must not, and must still move
        // forward in time rather than silently freezing the deadline in place.
        let now = Instant::now();
        let result = saturating_add(now, Duration::MAX);
        assert!(
            result >= now,
            "an overflowing add must still push the deadline forward"
        );
    }

    #[test]
    fn saturating_add_matches_checked_add_when_it_fits() {
        let now = Instant::now();
        let small = Duration::from_millis(5);
        assert_eq!(saturating_add(now, small), now.checked_add(small).unwrap());
    }

    #[test]
    fn scale_duration_matches_plain_division_when_it_fits() {
        assert_eq!(
            scale_duration(Duration::from_secs(10), 2.0),
            Duration::from_secs(5)
        );
    }

    #[test]
    fn scale_duration_clamps_a_non_finite_quotient() {
        // `1ns / 1e-320` overflows to `f64::INFINITY`.
        assert_eq!(
            scale_duration(Duration::from_nanos(1), 1e-320),
            Duration::MAX
        );
    }

    #[test]
    fn scale_duration_clamps_a_finite_but_out_of_range_quotient() {
        // A realistic recorded offset, far under `Duration::MAX`, divided by a speed at the
        // floor `engine::MIN_REPLAY_SPEED` clamps callers to: the quotient is finite (2e19) but
        // still exceeds `Duration::MAX.as_secs_f64()` (~1.8446744e19), which
        // `Duration::from_secs_f64` would panic on directly.
        let after = Duration::from_secs(20_000_000_000_000);
        assert_eq!(scale_duration(after, 1e-6), Duration::MAX);
    }

    #[test]
    fn scale_duration_treats_a_non_positive_quotient_as_zero() {
        assert_eq!(scale_duration(Duration::ZERO, 1.0), Duration::ZERO);
    }
}
