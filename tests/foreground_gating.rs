//! Foreground-gated dispatch, exercised through the public API with a
//! fake `ForegroundGate` so the behavior is deterministic without a real desktop or window
//! focus to manipulate.

mod common;

use common::ProbeBackend;
use notanautoclicker::engine::{AlwaysForeground, Engine, ForegroundGate};
use notanautoclicker::types::{MouseButton, Point, TargetPoint, TargetSpec};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// A gate whose answer can be flipped at runtime, to simulate a target window gaining and
/// losing focus mid-run.
struct SwitchableGate(AtomicBool);
impl SwitchableGate {
    fn new(initial: bool) -> Self {
        Self(AtomicBool::new(initial))
    }
    fn set(&self, value: bool) {
        self.0.store(value, Ordering::Release);
    }
}
impl ForegroundGate for SwitchableGate {
    fn is_target_foreground(&self, _: &TargetSpec) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

fn some_target() -> TargetSpec {
    TargetSpec::ForegroundProcess("anything.exe".into())
}

#[test]
fn no_target_set_ignores_the_gate_entirely() {
    // Even a gate that always says "no" must not affect dispatch when no target is configured
    // — this is the default, unconfigured behavior every existing mode relied on before
    // targeting existed.
    let probe = Arc::new(ProbeBackend::new());
    let engine = Arc::new(Engine::with_gate(
        Arc::clone(&probe),
        Duration::from_millis(2),
        Arc::new(SwitchableGate::new(false)),
    ));
    // No `set_target` call: `target()` stays `None`.
    assert!(engine.target().is_none());

    let worker = Arc::clone(&engine);
    let handle = thread::spawn(move || worker.run_free_run());
    thread::sleep(Duration::from_millis(30));
    engine.stop();
    handle.join().unwrap().expect("should stop cleanly");

    assert!(
        probe.accepted_count() > 0,
        "no target means no gating, so clicks must land"
    );
}

#[test]
fn a_gated_out_target_blocks_free_run_and_resuming_lets_it_through() {
    let probe = Arc::new(ProbeBackend::new());
    let gate = Arc::new(SwitchableGate::new(false));
    let dyn_gate: Arc<dyn ForegroundGate> = gate.clone();
    let engine = Arc::new(Engine::with_gate(
        Arc::clone(&probe),
        Duration::from_millis(2),
        dyn_gate,
    ));
    engine.set_target(Some(some_target()));

    let worker = Arc::clone(&engine);
    let handle = thread::spawn(move || worker.run_free_run());
    thread::sleep(Duration::from_millis(30));
    assert_eq!(
        probe.accepted_count(),
        0,
        "gated out: no clicks should have landed yet"
    );

    gate.set(true); // the target "gains focus"
    thread::sleep(Duration::from_millis(30));
    engine.stop();
    handle.join().unwrap().expect("should stop cleanly");

    assert!(
        probe.accepted_count() > 0,
        "once the target is foreground, clicks must resume"
    );
}

#[test]
fn a_gated_macro_pauses_in_place_instead_of_skipping_steps() {
    use notanautoclicker::macro_engine::Macro;
    use notanautoclicker::types::{MacroActionKind, MacroStep, MouseButton};

    let probe = Arc::new(ProbeBackend::new());
    let gate = Arc::new(SwitchableGate::new(false));
    let dyn_gate: Arc<dyn ForegroundGate> = gate.clone();
    let engine = Arc::new(Engine::with_gate(
        Arc::clone(&probe),
        Duration::from_millis(1),
        dyn_gate,
    ));
    engine.set_target(Some(some_target()));

    let macro_ = Macro {
        repeat: false,
        steps: vec![MacroStep {
            delay: Duration::from_micros(1),
            action: MacroActionKind::Click(MouseButton::Left),
        }],
    };

    let worker = Arc::clone(&engine);
    let handle = thread::spawn(move || worker.run_macro(macro_));

    // While gated out, the single step must never fire — a "skip forward" implementation
    // would have already consumed it and finished by now.
    thread::sleep(Duration::from_millis(40));
    assert_eq!(
        probe.accepted_count(),
        0,
        "the step must still be pending, not skipped"
    );
    assert!(
        engine.is_running(),
        "a gated macro must keep waiting, not finish early"
    );

    gate.set(true);
    handle
        .join()
        .unwrap()
        .expect("should complete once the target is foreground");
    assert_eq!(
        probe.accepted_count(),
        2,
        "one Click == one down + one up in the ledger"
    );
}

#[test]
fn default_gate_is_always_foreground() {
    assert!(AlwaysForeground.is_target_foreground(&some_target()));
}

#[test]
fn a_gated_out_target_blocks_synchronous_and_resuming_lets_it_through() {
    // Synchronous behaves as a periodic mode like Free Run and Multipoint:
    // a gated-out tick is skipped, not queued. Only Free Run had a test for this; Synchronous
    // drives multiple buttons through the same tick and deserves the same proof.
    let probe = Arc::new(ProbeBackend::new());
    let gate = Arc::new(SwitchableGate::new(false));
    let dyn_gate: Arc<dyn ForegroundGate> = gate.clone();
    let engine = Arc::new(Engine::with_gate(
        Arc::clone(&probe),
        Duration::from_millis(2),
        dyn_gate,
    ));
    engine.set_target(Some(some_target()));

    let worker = Arc::clone(&engine);
    let handle = thread::spawn(move || {
        worker.run_synchronous(
            vec![MouseButton::Left, MouseButton::Right],
            Duration::from_millis(2),
        )
    });
    thread::sleep(Duration::from_millis(30));
    assert_eq!(
        probe.accepted_count(),
        0,
        "gated out: neither button should have fired yet"
    );

    gate.set(true); // the target "gains focus"
    thread::sleep(Duration::from_millis(30));
    engine.stop();
    handle.join().unwrap().expect("should stop cleanly");

    assert!(
        probe.accepted_count() > 0,
        "once the target is foreground, synchronous clicks must resume"
    );
}

#[test]
fn a_gated_out_multipoint_keeps_its_own_schedule_and_does_not_backlog_on_resume() {
    // A due-but-not-foreground point still advances its own schedule rather than firing late
    // once the target regains focus. That is a specific behavioral
    // promise distinct from "gating blocks dispatch" — a naive implementation that instead
    // paused the due-clock while gated out would fire every missed tick in a burst the instant
    // focus returned, which is exactly what this test rules out.
    let probe = Arc::new(ProbeBackend::new());
    let gate = Arc::new(SwitchableGate::new(false));
    let dyn_gate: Arc<dyn ForegroundGate> = gate.clone();
    let engine = Arc::new(Engine::with_gate(
        Arc::clone(&probe),
        Duration::from_millis(1),
        dyn_gate,
    ));
    engine.set_target(Some(some_target()));

    let points = vec![TargetPoint {
        point: Point { x: 1, y: 1 },
        interval: Duration::from_millis(3),
        phase: Duration::ZERO,
        button: MouseButton::Left,
    }];

    let worker = Arc::clone(&engine);
    let handle = thread::spawn(move || worker.run_multipoint(&points));

    // Gated out long enough that ~20 ticks would be due at a 3ms interval, if the schedule were
    // frozen instead of advancing while gated out.
    thread::sleep(Duration::from_millis(60));
    assert_eq!(engine.click_count(), 0, "no click may land while gated out");

    gate.set(true);
    thread::sleep(Duration::from_millis(15)); // room for only a handful of intervals to fire
    engine.stop();
    handle.join().unwrap().expect("should stop cleanly");

    let fired = engine.click_count();
    assert!(
        fired > 0,
        "the point must resume firing once the target is foreground again"
    );
    assert!(fired <= 10, "a burst of {fired} clicks on resume means the ~20 gated-out ticks backlogged instead of being skipped");
}

#[test]
fn long_click_stays_held_through_a_later_loss_of_focus() {
    // Long Click gates only the initial press; once held, a focus change
    // does not release the button by itself, matching a physically-held mouse button.
    let probe = Arc::new(ProbeBackend::new());
    let gate = Arc::new(SwitchableGate::new(true)); // foreground from the start, so the press lands
    let dyn_gate: Arc<dyn ForegroundGate> = gate.clone();
    let engine = Arc::new(Engine::with_gate(
        Arc::clone(&probe),
        Duration::from_millis(1),
        dyn_gate,
    ));
    engine.set_target(Some(some_target()));

    let worker = Arc::clone(&engine);
    let handle = thread::spawn(move || worker.run_long_click(MouseButton::Left));
    thread::sleep(Duration::from_millis(20));
    assert!(
        engine.any_held(),
        "the initial press must have landed while the target was foreground"
    );
    assert_eq!(probe.accepted_count(), 1, "exactly the one press so far");

    gate.set(false); // the target now loses focus
    thread::sleep(Duration::from_millis(20));
    assert!(
        engine.any_held(),
        "losing focus after the press must not release the held button"
    );
    assert_eq!(
        probe.accepted_count(),
        1,
        "no release should have been sent just from losing focus"
    );

    engine.stop();
    handle.join().unwrap().expect("should stop cleanly");
    assert!(
        !engine.any_held(),
        "stop must still release it regardless of current focus"
    );
}
