//! The full user-facing workflow, across module boundaries: capture input, convert it to a
//! macro, persist it, load it back, and execute it. Each module has its own unit tests; this
//! checks that the seams between them line up — in particular that a recording's absolute
//! timestamps survive the round trip through the macro format's relative per-step delays.

mod common;

use common::{temp_path, ProbeBackend};
use notanautoclicker::engine::Engine;
use notanautoclicker::macro_engine::{from_recording, load_macro, save_macro, Macro, MacroPlayer};
use notanautoclicker::replay::{RecordedEvent, Recording, ReplayPlayer};
use notanautoclicker::types::{InputEvent, MacroActionKind, MacroStep, MouseButton, Point};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Builds a recording with exact capture offsets.
///
/// Deliberately constructs `Recording` directly instead of driving a `Recorder`: a real
/// recorder stamps its origin from the wall clock, so offsets would carry sub-millisecond
/// jitter and make the delay assertions below flaky. `Recorder`'s own timestamping is covered
/// by its unit tests.
fn staged_recording(events: &[(u64, InputEvent)]) -> Recording {
    Recording {
        events: events
            .iter()
            .map(|(offset_ms, event)| RecordedEvent {
                after: Duration::from_millis(*offset_ms),
                event: event.clone(),
            })
            .collect(),
    }
}

#[test]
fn a_recorded_drag_survives_the_whole_round_trip() {
    let recording = staged_recording(&[
        (0, InputEvent::MouseDown(MouseButton::Left)),
        (10, InputEvent::MouseMove(Point { x: 100, y: 150 })),
        (25, InputEvent::MouseMove(Point { x: 120, y: 170 })),
        (40, InputEvent::MouseUp(MouseButton::Left)),
    ]);

    let macro_ = from_recording(&recording);
    assert_eq!(macro_.steps.len(), 4);

    // Absolute capture times become per-step gaps.
    let gaps: Vec<u64> = macro_
        .steps
        .iter()
        .map(|s| s.delay.as_millis() as u64)
        .collect();
    assert_eq!(
        gaps,
        vec![0, 10, 15, 15],
        "delays must be differences, not absolute offsets"
    );

    // Through the on-disk format and back.
    let path = temp_path("pipeline");
    save_macro(&path, &macro_).expect("save should succeed");
    let loaded = load_macro(&path).expect("load should succeed");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        loaded, macro_,
        "the file format must not perturb a converted recording"
    );

    // And executed, the ledger reproduces the original gesture exactly.
    let probe = Arc::new(ProbeBackend::new());
    let engine = Engine::new(Arc::clone(&probe), Duration::from_millis(1));
    engine.run_macro(loaded).expect("macro should run");

    assert_eq!(
        probe.accepted(),
        vec![
            InputEvent::MouseDown(MouseButton::Left),
            InputEvent::MouseMove(Point { x: 100, y: 150 }),
            InputEvent::MouseMove(Point { x: 120, y: 170 }),
            InputEvent::MouseUp(MouseButton::Left),
        ]
    );
    assert_eq!(probe.outstanding(), [0, 0, 0]);
}

#[test]
fn keyboard_events_are_captured_and_converted_like_mouse_events() {
    // The recorder now captures WH_KEYBOARD_LL alongside WH_MOUSE_LL, and the SendInput
    // backend now supports KEYBDINPUT, so a keyboard event in the middle of a gesture
    // converts into steps instead of being silently dropped.
    let recording = staged_recording(&[
        (0, InputEvent::MouseDown(MouseButton::Left)),
        (5, InputEvent::KeyDown(0x41)),
        (6, InputEvent::KeyUp(0x41)),
        (10, InputEvent::MouseUp(MouseButton::Left)),
    ]);
    let macro_ = from_recording(&recording);
    assert_eq!(macro_.steps.len(), 4);
    assert_eq!(macro_.steps[1].action, MacroActionKind::KeyDown(0x41));
    assert_eq!(macro_.steps[1].delay, Duration::from_millis(5));
    assert_eq!(macro_.steps[2].action, MacroActionKind::KeyUp(0x41));
    assert_eq!(macro_.steps[2].delay, Duration::from_millis(1));
    assert_eq!(macro_.steps[3].delay, Duration::from_millis(4));
}

#[test]
fn an_empty_recording_converts_and_runs_without_incident() {
    let macro_ = from_recording(&Recording::default());
    assert!(macro_.steps.is_empty());
    assert!(!macro_.repeat);

    let probe = Arc::new(ProbeBackend::new());
    let engine = Engine::new(Arc::clone(&probe), Duration::from_millis(1));
    engine
        .run_macro(macro_)
        .expect("an empty macro is a no-op, not an error");
    assert!(!engine.is_running());
    assert_eq!(probe.accepted_count(), 0);
}

#[test]
fn a_converted_recording_does_not_loop_by_default() {
    // Recording once and finding it repeats forever would be a nasty surprise; the repeat
    // flag is something the user opts into in the UI.
    let recording = staged_recording(&[(0, InputEvent::MouseDown(MouseButton::Left))]);
    assert!(!from_recording(&recording).repeat);
}

#[test]
fn macro_player_accumulates_due_times_across_repeats() {
    let macro_ = Macro {
        repeat: true,
        steps: vec![
            MacroStep {
                delay: Duration::from_millis(5),
                action: MacroActionKind::Click(MouseButton::Left),
            },
            MacroStep {
                delay: Duration::from_millis(15),
                action: MacroActionKind::Click(MouseButton::Right),
            },
        ],
    };
    let mut player = MacroPlayer::new(macro_);
    let due: Vec<u64> = (0..5)
        .map(|_| {
            player
                .step()
                .expect("repeating macro never ends")
                .0
                .as_millis() as u64
        })
        .collect();
    assert_eq!(
        due,
        vec![5, 20, 25, 40, 45],
        "due times are cumulative, not per-cycle"
    );
}

#[test]
fn macro_player_stops_at_the_end_when_not_repeating() {
    let macro_ = Macro {
        repeat: false,
        steps: vec![MacroStep {
            delay: Duration::from_millis(1),
            action: MacroActionKind::Click(MouseButton::Left),
        }],
    };
    let mut player = MacroPlayer::new(macro_);
    assert!(player.step().is_some());
    assert!(player.step().is_none());
    assert!(
        player.step().is_none(),
        "exhaustion must be stable, not alternating"
    );
}

#[test]
fn an_empty_repeating_macro_terminates_instead_of_spinning() {
    // A repeat flag on an empty step list must not become an infinite loop that pins a core.
    let mut player = MacroPlayer::new(Macro {
        repeat: true,
        steps: Vec::new(),
    });
    assert!(player.step().is_none());

    let probe = Arc::new(ProbeBackend::new());
    let engine = Engine::new(Arc::clone(&probe), Duration::from_millis(1));
    engine
        .run_macro(Macro {
            repeat: true,
            steps: Vec::new(),
        })
        .expect("should terminate");
    assert!(!engine.is_running());
}

#[test]
fn replay_player_replays_in_order_and_resets() {
    let recording = Recording {
        events: vec![
            RecordedEvent {
                after: Duration::ZERO,
                event: InputEvent::MouseDown(MouseButton::Left),
            },
            RecordedEvent {
                after: Duration::from_millis(5),
                event: InputEvent::MouseUp(MouseButton::Left),
            },
        ],
    };
    let mut player = ReplayPlayer::new(recording);
    assert_eq!(player.step().map(|r| r.after), Some(Duration::ZERO));
    assert_eq!(
        player.step().map(|r| r.after),
        Some(Duration::from_millis(5))
    );
    assert!(player.step().is_none());

    player.reset();
    assert_eq!(
        player.step().map(|r| r.after),
        Some(Duration::ZERO),
        "reset must rewind to the start"
    );
}

#[test]
fn replay_speed_scales_total_duration() {
    // 4x speed should finish a 200ms recording in appreciably less than 200ms. This asserts a
    // generous bound so a loaded CI machine cannot make it flaky.
    let recording = Recording {
        events: vec![RecordedEvent {
            after: Duration::from_millis(200),
            event: InputEvent::MouseDown(MouseButton::Left),
        }],
    };
    let probe = Arc::new(ProbeBackend::new());
    let engine = Engine::new(Arc::clone(&probe), Duration::from_millis(1));

    let started = Instant::now();
    engine
        .run_replay(recording, 4.0)
        .expect("replay should run");
    let elapsed = started.elapsed();

    // The recording ends on an unbalanced press, so the ledger is the press plus the engine's
    // own closing release.
    assert_eq!(
        probe.accepted(),
        vec![
            InputEvent::MouseDown(MouseButton::Left),
            InputEvent::MouseUp(MouseButton::Left)
        ]
    );
    assert!(
        elapsed < Duration::from_millis(150),
        "4x speed took {elapsed:?}, which is not scaled"
    );
}
