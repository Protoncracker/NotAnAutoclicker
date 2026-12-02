use super::*;
use crate::backend::NullBackend;

/// Rejects every event, to exercise the error paths.
struct DeadBackend;
impl InputBackend for DeadBackend {
    fn send(&self, _: InputEvent) -> Result<(), String> {
        Err("rejected".into())
    }
}

/// Reports foreground only for a specific spec; everything else is "not foreground".
struct OnlySpec(TargetSpec);
impl ForegroundGate for OnlySpec {
    fn is_target_foreground(&self, target: &TargetSpec) -> bool {
        *target == self.0
    }
}

/// Never foreground, no matter the spec — used to prove gated modes actually skip.
struct NeverForeground;
impl ForegroundGate for NeverForeground {
    fn is_target_foreground(&self, _: &TargetSpec) -> bool {
        false
    }
}

fn null_engine() -> Engine<NullBackend> {
    Engine::new(Arc::new(NullBackend), Duration::from_millis(1))
}

#[test]
fn zero_interval_round_trips_as_uncapped() {
    let engine = null_engine();
    engine
        .set_free_run_interval(Duration::ZERO)
        .expect("zero is the explicit uncapped Free Run interval");
    assert_eq!(engine.interval(), Duration::ZERO);

    let constructed = Engine::new(Arc::new(NullBackend), Duration::ZERO);
    assert_eq!(constructed.interval(), Duration::ZERO);

    let positive_sub_microsecond = Engine::new(Arc::new(NullBackend), Duration::from_nanos(1));
    assert_eq!(
        positive_sub_microsecond.interval(),
        Duration::from_micros(1),
        "a positive duration must not collapse into the uncapped sentinel"
    );
}

#[test]
fn interval_round_trips() {
    let engine = null_engine();
    engine
        .set_free_run_interval(Duration::from_micros(250))
        .unwrap();
    assert_eq!(engine.interval(), Duration::from_micros(250));
}

#[test]
fn long_click_releases_when_press_is_rejected() {
    let engine = Engine::new(Arc::new(DeadBackend), Duration::from_millis(1));
    assert!(engine.run_long_click(MouseButton::Left).is_err());
    assert!(
        !engine.is_running(),
        "a rejected press must not leave the engine running"
    );
    assert!(engine.release_failed());
}

#[test]
fn empty_mode_inputs_stop_cleanly() {
    let engine = null_engine();
    assert!(engine.run_multipoint(&[]).is_ok());
    assert!(!engine.is_running());
    assert!(engine
        .run_synchronous(Vec::new(), Duration::from_millis(1))
        .is_ok());
    assert!(!engine.is_running());
}

#[test]
fn key_down_left_unreleased_by_a_macro_is_released_on_stop() {
    let engine = null_engine();
    let macro_ = Macro {
        repeat: false,
        steps: vec![crate::types::MacroStep {
            delay: Duration::from_micros(1),
            action: MacroActionKind::KeyDown(0x41),
        }],
    };
    engine.run_macro(macro_).expect("macro should complete");
    assert!(
        !engine.any_held(),
        "an unmatched KeyDown must be released on exit"
    );
}

#[test]
fn no_target_means_no_gating() {
    let engine = null_engine();
    assert!(engine.target().is_none());
    assert!(engine.foreground_ok());
}

#[test]
fn a_mismatched_target_blocks_dispatch() {
    let matching = TargetSpec::ForegroundProcess("expected.exe".into());
    let engine = Engine::with_gate(
        Arc::new(NullBackend),
        Duration::from_millis(1),
        Arc::new(OnlySpec(matching.clone())),
    );
    engine.set_target(Some(TargetSpec::ForegroundProcess("other.exe".into())));
    assert!(!engine.foreground_ok());
    engine.set_target(Some(matching));
    assert!(engine.foreground_ok());
}

/// Rejects the first two release attempts, then accepts everything after. Two, not one:
/// `run_long_click`'s own `finish()` retries the release itself once its loop notices
/// `running` went false, so a single external `stop()` call is guaranteed to overlap with
/// that internal retry — failing both (regardless of which lands first) keeps the test
/// deterministic rather than racing the background thread's own auto-retry.
struct FlakyReleaseBackend {
    attempts: std::sync::atomic::AtomicUsize,
}
impl InputBackend for FlakyReleaseBackend {
    fn send(&self, event: InputEvent) -> Result<(), String> {
        match event {
            InputEvent::MouseUp(_) if self.attempts.fetch_add(1, Ordering::SeqCst) < 2 => {
                Err("release rejected".into())
            }
            _ => Ok(()),
        }
    }
}

#[test]
fn engine_new_clamps_rather_than_wraps_an_oversized_interval() {
    // `Duration::MAX.as_micros()` vastly exceeds `u64::MAX`; truncating the cast instead of
    // clamping it would silently store some unrelated (and possibly tiny) interval.
    let engine = Engine::new(Arc::new(NullBackend), Duration::MAX);
    assert_eq!(engine.interval(), Duration::from_micros(u64::MAX));
}

#[test]
fn release_failed_clears_once_a_retry_actually_succeeds() {
    let backend = Arc::new(FlakyReleaseBackend {
        attempts: std::sync::atomic::AtomicUsize::new(0),
    });
    let engine = Arc::new(Engine::new(backend, Duration::from_millis(1)));
    let worker = Arc::clone(&engine);
    let handle = std::thread::spawn(move || worker.run_long_click(MouseButton::Left));
    std::thread::sleep(Duration::from_millis(20));

    // This stop() and `run_long_click`'s own internal `finish()`-triggered retry are the
    // two release attempts `FlakyReleaseBackend` is built to fail; by the time `join()`
    // returns, both have already happened (in whichever order).
    engine.stop();
    handle
        .join()
        .unwrap()
        .expect("the press itself must have been accepted");
    assert!(
        engine.release_failed(),
        "both the explicit stop and the loop's own retry were rejected by the backend"
    );
    assert!(
        engine.any_held(),
        "the hold must stay tracked so a further retry can clear it"
    );

    engine.stop(); // third attempt, single-threaded now: the backend accepts it
    assert!(
        !engine.release_failed(),
        "a retry that actually succeeds must clear the stale failure flag"
    );
    assert!(!engine.any_held());
}

#[test]
fn extreme_synchronous_interval_does_not_panic_the_dispatch_thread() {
    // `run_synchronous`'s `interval` is a raw, unclamped `Duration` — unlike the free-run
    // interval, nothing bounds it before it drives `Instant` arithmetic. `Duration::MAX`
    // genuinely overflows `Instant::checked_add` on this platform (confirmed directly: a
    // duration merely as large as `u64::MAX` microseconds does not, but `Duration::MAX`
    // itself does), and `panic = "abort"` in release (Cargo.toml) means that overflow would
    // have taken the whole process down, held button and all, before `saturating_add`.
    let engine = Arc::new(null_engine());
    let worker = Arc::clone(&engine);
    let handle =
        std::thread::spawn(move || worker.run_synchronous(vec![MouseButton::Left], Duration::MAX));
    std::thread::sleep(Duration::from_millis(100));
    engine.stop();
    assert!(handle.join().unwrap().is_ok());
}

#[test]
fn replay_with_a_vanishingly_small_speed_does_not_panic() {
    // `1.0 / 1e-320` overflows to `f64::INFINITY`, which `Duration::from_secs_f64` rejects
    // by panicking — this must be clamped away before it ever reaches that call. `after` is
    // kept tiny (nanoseconds) so the clamped-but-still-slowed wait stays well under a
    // second: `wait_until` has no early-out on `running`, so an unclamped `after` here
    // would make the test itself hang rather than merely proving the clamp works.
    let engine = Arc::new(null_engine());
    let recording = Recording {
        events: vec![crate::replay::RecordedEvent {
            after: Duration::from_nanos(1),
            event: InputEvent::MouseDown(MouseButton::Left),
        }],
    };
    let worker = Arc::clone(&engine);
    let handle = std::thread::spawn(move || worker.run_replay(recording, 1e-320));
    std::thread::sleep(Duration::from_millis(100));
    engine.stop();
    assert!(handle.join().unwrap().is_ok());
}

#[test]
fn replay_with_a_large_offset_at_the_speed_floor_does_not_panic() {
    // `MIN_REPLAY_SPEED` alone only rules out a non-finite quotient. A realistic-looking
    // (if extreme) recorded offset — far under `Duration::MAX` on its own — divided by a
    // speed clamped to that floor produces a *finite* quotient (2e19) that still exceeds
    // `Duration::MAX.as_secs_f64()` (~1.8446744e19), which `Duration::from_secs_f64` panics
    // on directly. `replay_loop` must route the division through `scale_duration` to avoid
    // that, not merely clamp the speed.
    let engine = Arc::new(null_engine());
    let recording = Recording {
        events: vec![crate::replay::RecordedEvent {
            after: Duration::from_secs(20_000_000_000_000),
            event: InputEvent::MouseDown(MouseButton::Left),
        }],
    };
    let worker = Arc::clone(&engine);
    let handle = std::thread::spawn(move || worker.run_replay(recording, 1e-6));
    std::thread::sleep(Duration::from_millis(100));
    engine.stop();
    assert!(handle.join().unwrap().is_ok());
}

#[test]
fn free_run_sends_nothing_while_gated_out() {
    let backend = Arc::new(crate::backend::NullBackend);
    let engine = Arc::new(Engine::with_gate(
        backend,
        Duration::from_millis(1),
        Arc::new(NeverForeground),
    ));
    engine.set_target(Some(TargetSpec::ForegroundProcess("anything.exe".into())));
    let worker = Arc::clone(&engine);
    let handle = std::thread::spawn(move || worker.run_free_run());
    std::thread::sleep(Duration::from_millis(30));
    engine.stop();
    handle.join().unwrap().expect("should stop cleanly");
    assert_eq!(
        engine.click_count(),
        0,
        "a gated-out target must never see a click"
    );
}

#[test]
fn free_run_double_click_dispatches_even_click_count_per_tick() {
    let engine = Arc::new(Engine::new(
        Arc::new(crate::backend::NullBackend),
        Duration::from_millis(10),
    ));
    assert!(!engine.double_click());
    engine.set_double_click(true);
    assert!(engine.double_click());
    let worker = Arc::clone(&engine);
    let handle = std::thread::spawn(move || worker.run_free_run());
    while engine.click_count() < 2 {
        std::thread::yield_now();
    }
    engine.stop();
    handle.join().unwrap().expect("should stop cleanly");
    assert!(engine.click_count() >= 2);
    assert!(!engine.any_held());
}
