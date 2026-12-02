//! The safety invariant, exercised across every click mode.
//!
//! IntentBlueprint success metric: *no stop path can leave a button held*. These tests assert
//! it from outside the engine, against the ledger of events that actually reached the backend,
//! for both clean stops and a backend that rejects everything mid-run.

mod common;

use common::{ProbeBackend, ALL_BUTTONS};
use notanautoclicker::backend::NullBackend;
use notanautoclicker::engine::Engine;
use notanautoclicker::macro_engine::Macro;
use notanautoclicker::replay::{RecordedEvent, Recording};
use notanautoclicker::types::{
    InputEvent, MacroActionKind, MacroStep, MouseButton, Point, TargetPoint,
};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// Long enough for a mode loop to complete several iterations at test intervals.
const RUN_FOR: Duration = Duration::from_millis(60);

fn engine_with(probe: Arc<ProbeBackend>) -> Arc<Engine<ProbeBackend>> {
    Arc::new(Engine::new(probe, Duration::from_millis(2)))
}

/// Asserts the post-conditions every `run_*` must satisfy on return, no matter how it exited.
fn assert_safe_exit(engine: &Engine<ProbeBackend>, probe: &ProbeBackend, what: &str) {
    assert!(
        !engine.is_running(),
        "{what}: engine still reports running after returning"
    );

    if engine.release_failed() {
        // The backend refused a release. The engine is allowed to leave the button down in
        // that case — but only because it said so. It must still be tracking the hold so a
        // retry can clear it.
        assert!(
            engine.any_held(),
            "{what}: reported a failed release but is not tracking any hold"
        );
        return;
    }

    assert!(
        !engine.any_held(),
        "{what}: engine still tracks a held button or key"
    );
    let outstanding = probe.outstanding();
    for (index, &net) in outstanding.iter().enumerate() {
        assert!(
            net <= 0,
            "{what}: button {index} left held (net {net} presses in the backend ledger)"
        );
    }
    for (key, net) in probe.outstanding_keys() {
        assert!(
            net <= 0,
            "{what}: key {key:#x} left held (net {net} presses in the backend ledger)"
        );
    }
}

/// A mode entry point, boxed so several can be held in one table.
type ModeRunner = Box<dyn Fn(Arc<Engine<ProbeBackend>>) -> Result<(), String> + Send>;

/// Runs `body` on a worker thread, stops the engine after `RUN_FOR`, and returns its result.
fn run_then_stop<F>(engine: Arc<Engine<ProbeBackend>>, body: F) -> Result<(), String>
where
    F: FnOnce(Arc<Engine<ProbeBackend>>) -> Result<(), String> + Send + 'static,
{
    let worker = Arc::clone(&engine);
    let handle = thread::spawn(move || body(worker));
    thread::sleep(RUN_FOR);
    engine.stop();
    handle.join().expect("mode thread panicked")
}

// ---------- clean stops ----------

#[test]
fn free_run_stops_clean() {
    let probe = Arc::new(ProbeBackend::new());
    let engine = engine_with(Arc::clone(&probe));
    run_then_stop(Arc::clone(&engine), |e| e.run_free_run()).expect("free run should stop cleanly");
    assert!(probe.accepted_count() > 0, "free run sent no input at all");
    assert_safe_exit(&engine, &probe, "free_run");
}

#[test]
fn uncapped_free_run_dispatches_and_stops_cleanly() {
    let probe = Arc::new(ProbeBackend::new());
    let engine = engine_with(Arc::clone(&probe));
    engine
        .set_free_run_interval(Duration::ZERO)
        .expect("zero selects uncapped Free Run");

    let worker = Arc::clone(&engine);
    let handle = thread::spawn(move || worker.run_free_run());
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    while probe.accepted_count() < 200 && std::time::Instant::now() < deadline {
        thread::yield_now();
    }
    engine.stop();
    handle
        .join()
        .expect("uncapped mode thread panicked")
        .expect("uncapped mode should stop cleanly");

    assert!(
        probe.accepted_count() >= 200,
        "uncapped Free Run did not make prompt progress"
    );
    assert_safe_exit(&engine, &probe, "uncapped_free_run");
}

#[test]
fn synchronous_stops_clean_for_every_button() {
    let probe = Arc::new(ProbeBackend::new());
    let engine = engine_with(Arc::clone(&probe));
    run_then_stop(Arc::clone(&engine), |e| {
        e.run_synchronous(ALL_BUTTONS.to_vec(), Duration::from_millis(2))
    })
    .expect("synchronous should stop cleanly");
    assert_safe_exit(&engine, &probe, "synchronous");
}

#[test]
fn multipoint_stops_clean() {
    let probe = Arc::new(ProbeBackend::new());
    let engine = engine_with(Arc::clone(&probe));
    let points = vec![
        TargetPoint {
            point: Point { x: 10, y: 20 },
            interval: Duration::from_millis(2),
            phase: Duration::ZERO,
            button: MouseButton::Left,
        },
        TargetPoint {
            point: Point { x: 30, y: 40 },
            interval: Duration::from_millis(3),
            phase: Duration::from_millis(1),
            button: MouseButton::Right,
        },
    ];
    run_then_stop(Arc::clone(&engine), move |e| e.run_multipoint(&points))
        .expect("multipoint should stop cleanly");
    assert_safe_exit(&engine, &probe, "multipoint");
}

#[test]
fn long_click_holds_then_releases() {
    let probe = Arc::new(ProbeBackend::new());
    let engine = engine_with(Arc::clone(&probe));

    let worker = Arc::clone(&engine);
    let handle = thread::spawn(move || worker.run_long_click(MouseButton::Right));
    thread::sleep(RUN_FOR);

    // The distinguishing property of this mode: the button really is down while it runs.
    assert!(
        engine.any_held(),
        "long click should be holding a button mid-run"
    );
    assert_eq!(
        probe.outstanding()[MouseButton::Right.code() as usize],
        1,
        "expected exactly one un-released press"
    );

    engine.stop();
    handle
        .join()
        .expect("long click thread panicked")
        .expect("long click should stop cleanly");

    assert_safe_exit(&engine, &probe, "long_click");
    assert_eq!(
        probe.outstanding(),
        [0, 0, 0],
        "long click must end with a balanced ledger"
    );
}

#[test]
fn macro_runs_to_completion_and_releases() {
    let probe = Arc::new(ProbeBackend::new());
    let engine = engine_with(Arc::clone(&probe));
    // A macro that deliberately ends while a button is still down — the sequence itself
    // strands a hold, so only the engine's release path can clear it.
    let macro_ = Macro {
        repeat: false,
        steps: vec![
            MacroStep {
                delay: Duration::from_micros(1),
                action: MacroActionKind::Click(MouseButton::Left),
            },
            MacroStep {
                delay: Duration::from_micros(1),
                action: MacroActionKind::MoveTo(Point { x: 5, y: 5 }),
            },
            MacroStep {
                delay: Duration::from_micros(1),
                action: MacroActionKind::Down(MouseButton::Middle),
            },
        ],
    };
    engine.run_macro(macro_).expect("macro should complete");
    assert_safe_exit(&engine, &probe, "macro");
    assert_eq!(
        probe.outstanding(),
        [0, 0, 0],
        "the unbalanced Down must have been released on exit"
    );
}

#[test]
fn macro_with_unmatched_key_down_releases_the_key() {
    let probe = Arc::new(ProbeBackend::new());
    let engine = engine_with(Arc::clone(&probe));
    // A macro that presses a key and never releases it — same shape as the unbalanced Down
    // above, but for the keyboard side of held-tracking.
    let macro_ = Macro {
        repeat: false,
        steps: vec![MacroStep {
            delay: Duration::from_micros(1),
            action: MacroActionKind::KeyDown(0x41),
        }],
    };
    engine.run_macro(macro_).expect("macro should complete");
    assert_safe_exit(&engine, &probe, "macro_key");
    assert!(
        !probe.any_key_held(),
        "the unmatched KeyDown must have been released on exit"
    );
}

#[test]
fn replay_ends_with_a_balanced_ledger() {
    let probe = Arc::new(ProbeBackend::new());
    let engine = engine_with(Arc::clone(&probe));
    // Recording ends mid-drag: a press with no matching release.
    let recording = Recording {
        events: vec![
            RecordedEvent {
                after: Duration::ZERO,
                event: InputEvent::MouseDown(MouseButton::Left),
            },
            RecordedEvent {
                after: Duration::from_millis(1),
                event: InputEvent::MouseMove(Point { x: 1, y: 2 }),
            },
        ],
    };
    engine
        .run_replay(recording, 1.0)
        .expect("replay should complete");
    assert_safe_exit(&engine, &probe, "replay");
    assert_eq!(probe.outstanding(), [0, 0, 0]);
}

// ---------- rejection paths ----------

/// Modes that dispatch continuously, so a backend that starts rejecting is guaranteed to be
/// hit by the loop itself. Long Click is excluded on purpose: it sends exactly one press and
/// then idles, so it cannot discover a later failure — it has its own tests below.
#[test]
fn every_dispatching_mode_surfaces_a_backend_that_dies_mid_run() {
    // Reject after a couple of accepted events so each mode fails partway, not at the door.
    let modes: Vec<(&str, ModeRunner)> = vec![
        (
            "free_run",
            Box::new(|e: Arc<Engine<ProbeBackend>>| e.run_free_run()),
        ),
        (
            "synchronous",
            Box::new(|e: Arc<Engine<ProbeBackend>>| {
                e.run_synchronous(ALL_BUTTONS.to_vec(), Duration::from_millis(1))
            }),
        ),
        (
            "multipoint",
            Box::new(|e: Arc<Engine<ProbeBackend>>| {
                let points = [TargetPoint {
                    point: Point { x: 1, y: 1 },
                    interval: Duration::from_millis(1),
                    phase: Duration::ZERO,
                    button: MouseButton::Left,
                }];
                e.run_multipoint(&points)
            }),
        ),
    ];

    for (name, body) in modes {
        let probe = Arc::new(ProbeBackend::failing_after(3));
        let engine = engine_with(Arc::clone(&probe));
        let worker = Arc::clone(&engine);
        let handle = thread::spawn(move || body(worker));

        // Watchdog: the mode is expected to abort on its own, but a regression that ignores
        // the error must fail the assertion below rather than hang the suite forever.
        thread::sleep(RUN_FOR);
        engine.stop();
        let result = handle.join().expect("mode thread panicked");

        assert!(
            result.is_err(),
            "{name}: a dead backend must surface as an error, not a silent stop"
        );
        assert_safe_exit(&engine, &probe, name);
    }
}

#[test]
fn a_rejected_release_is_reported_rather_than_hidden() {
    // Accept exactly the press, then reject everything — including the release.
    let probe = Arc::new(ProbeBackend::failing_after(1));
    let engine = engine_with(Arc::clone(&probe));

    let worker = Arc::clone(&engine);
    let handle = thread::spawn(move || worker.run_long_click(MouseButton::Left));
    thread::sleep(RUN_FOR);
    engine.stop();
    handle
        .join()
        .expect("thread panicked")
        .expect("the press itself was accepted");

    assert!(!engine.is_running());
    assert!(
        engine.release_failed(),
        "a refused release must be reported, not treated as a clean stop"
    );
    assert!(
        engine.any_held(),
        "the hold must stay tracked so a retry can clear it"
    );
    assert_eq!(
        probe.outstanding()[MouseButton::Left.code() as usize],
        1,
        "the button is genuinely still down"
    );
}

#[test]
fn stop_is_idempotent_and_safe_before_anything_runs() {
    let probe = Arc::new(ProbeBackend::new());
    let engine = engine_with(Arc::clone(&probe));
    engine.stop();
    engine.stop();
    assert!(!engine.is_running());
    assert!(!engine.release_failed());
    assert_eq!(
        probe.accepted_count(),
        0,
        "stopping an idle engine must not inject input"
    );
}

#[test]
fn stopping_before_the_loop_starts_still_exits() {
    let probe = Arc::new(ProbeBackend::new());
    let engine = engine_with(Arc::clone(&probe));
    // Race the stop ahead of the run: the loop must notice and exit rather than spin forever.
    let worker = Arc::clone(&engine);
    let handle = thread::spawn(move || worker.run_free_run());
    engine.stop();
    thread::sleep(Duration::from_millis(20));
    engine.stop();
    handle
        .join()
        .expect("thread panicked")
        .expect("should exit cleanly");
    assert_safe_exit(&engine, &probe, "immediate_stop");
}

#[test]
fn concurrent_stops_from_many_threads_are_safe() {
    let probe = Arc::new(ProbeBackend::new());
    let engine = engine_with(Arc::clone(&probe));
    engine
        .set_free_run_interval(Duration::ZERO)
        .expect("exercise concurrent stop under uncapped saturation");
    let worker = Arc::clone(&engine);
    let handle = thread::spawn(move || worker.run_free_run());
    thread::sleep(Duration::from_millis(20));

    // Mimics the panic hotkey firing while the UI Stop button is also pressed.
    let stoppers: Vec<_> = (0..8)
        .map(|_| {
            let e = Arc::clone(&engine);
            thread::spawn(move || e.stop())
        })
        .collect();
    for stopper in stoppers {
        stopper.join().expect("stopper panicked");
    }

    handle
        .join()
        .expect("thread panicked")
        .expect("should exit cleanly");
    assert_safe_exit(&engine, &probe, "concurrent_stop");
}

// ---------- interval validation ----------

#[test]
fn zero_and_absurd_intervals_are_handled() {
    let engine = Engine::new(Arc::new(NullBackend), Duration::from_millis(1));
    assert!(engine.set_free_run_interval(Duration::ZERO).is_ok());
    assert_eq!(engine.interval(), Duration::ZERO);
    assert!(engine
        .set_free_run_interval(Duration::from_micros(1))
        .is_ok());
    assert!(engine
        .set_free_run_interval(Duration::from_secs(86_400))
        .is_ok());
    assert_eq!(engine.interval(), Duration::from_secs(86_400));
}

#[test]
fn replay_speed_rejects_nonsense_without_dividing_by_zero() {
    for speed in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let probe = Arc::new(ProbeBackend::new());
        let engine = engine_with(Arc::clone(&probe));
        let recording = Recording {
            events: vec![RecordedEvent {
                after: Duration::from_millis(1),
                event: InputEvent::MouseDown(MouseButton::Left),
            }],
        };
        engine
            .run_replay(recording, speed)
            .unwrap_or_else(|e| panic!("speed {speed} should fall back to 1.0, got {e}"));
        assert_safe_exit(&engine, &probe, "replay_speed");
    }
}

#[test]
fn a_backend_rejecting_the_very_first_event_is_still_safe() {
    let probe = Arc::new(ProbeBackend::failing_after(0));
    let engine = engine_with(Arc::clone(&probe));
    assert!(engine.run_long_click(MouseButton::Middle).is_err());
    assert!(!engine.is_running());
    assert_eq!(probe.accepted_count(), 0);
}
