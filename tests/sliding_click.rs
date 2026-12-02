//! Sliding Clicks (drag macro authoring), executed end to end: build a drag macro, run it
//! through the real engine, and check the backend's ledger.

mod common;

use common::ProbeBackend;
use notanautoclicker::engine::Engine;
use notanautoclicker::sliding::{build_drag_macro, SlidingCurve};
use notanautoclicker::types::{InputEvent, MouseButton, Point};
use std::sync::Arc;
use std::time::Duration;

#[test]
fn a_generated_drag_presses_moves_and_releases_in_order() {
    let probe = Arc::new(ProbeBackend::new());
    let engine = Engine::new(Arc::clone(&probe), Duration::from_millis(1));

    let macro_ = build_drag_macro(
        Point { x: 0, y: 0 },
        Point { x: 30, y: 0 },
        Duration::from_millis(30),
        3,
        SlidingCurve::Linear,
        MouseButton::Left,
    );
    engine
        .run_macro(macro_)
        .expect("the drag should run to completion");

    let events = probe.accepted();
    assert_eq!(
        events[0],
        InputEvent::MouseMove(Point { x: 0, y: 0 }),
        "must move to the start first"
    );
    assert_eq!(events[1], InputEvent::MouseDown(MouseButton::Left));
    assert_eq!(
        events.last().unwrap(),
        &InputEvent::MouseUp(MouseButton::Left),
        "must release at the very end"
    );
    assert!(
        events.contains(&InputEvent::MouseMove(Point { x: 30, y: 0 })),
        "must reach the exact end point"
    );

    assert!(
        !engine.any_held(),
        "the drag must not leave the button held"
    );
    assert_eq!(probe.outstanding(), [0, 0, 0]);
}

#[test]
fn a_drag_interrupted_mid_flight_still_releases() {
    // A backend that dies partway through the move sequence — the press already landed, so
    // the release path is what has to clean it up, exactly like the other modes.
    let probe = Arc::new(ProbeBackend::failing_after(3)); // move-to-start, down, one move, then dies
    let engine = Engine::new(Arc::clone(&probe), Duration::from_millis(1));

    let macro_ = build_drag_macro(
        Point { x: 0, y: 0 },
        Point { x: 100, y: 100 },
        Duration::from_millis(50),
        20,
        SlidingCurve::Bezier { curviness: 0.3 },
        MouseButton::Right,
    );
    assert!(
        engine.run_macro(macro_).is_err(),
        "a dying backend must surface as an error"
    );
    assert!(!engine.is_running());
    assert!(
        !engine.any_held() || engine.release_failed(),
        "either released, or honestly reported as stuck"
    );
}

#[test]
fn zero_steps_still_runs_as_a_direct_press_and_release() {
    let probe = Arc::new(ProbeBackend::new());
    let engine = Engine::new(Arc::clone(&probe), Duration::from_millis(1));
    let macro_ = build_drag_macro(
        Point { x: 5, y: 5 },
        Point { x: 9, y: 9 },
        Duration::from_millis(10),
        0,
        SlidingCurve::Linear,
        MouseButton::Middle,
    );
    engine
        .run_macro(macro_)
        .expect("should complete even with no intermediate points");
    assert_eq!(
        probe.accepted(),
        vec![
            InputEvent::MouseMove(Point { x: 5, y: 5 }),
            InputEvent::MouseDown(MouseButton::Middle),
            InputEvent::MouseMove(Point { x: 9, y: 9 }),
            InputEvent::MouseUp(MouseButton::Middle),
        ]
    );
}
