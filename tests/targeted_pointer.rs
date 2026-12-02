use notanautoclicker::{
    backend::InputBackend,
    engine::Engine,
    synthetic_pointer::{IndependentPointerCapability, TargetedPointerEvent},
    types::{InputEvent, Point},
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

#[derive(Default)]
struct TargetProbe {
    events: Mutex<Vec<TargetedPointerEvent>>,
    reject_up: AtomicBool,
}
impl InputBackend for TargetProbe {
    fn send(&self, _: InputEvent) -> Result<(), String> {
        Ok(())
    }
    fn targeted_pointer_capability(&self) -> IndependentPointerCapability {
        IndependentPointerCapability::AvailableUnverified
    }
    fn send_targeted_pointer(&self, event: TargetedPointerEvent) -> Result<(), String> {
        if matches!(event, TargetedPointerEvent::PrimaryUp(_))
            && self.reject_up.load(Ordering::Acquire)
        {
            return Err("release rejected".into());
        }
        self.events.lock().unwrap().push(event);
        Ok(())
    }
}
fn point() -> Point {
    Point { x: 742, y: 518 }
}

#[test]
fn uncapped_targeted_taps_increment_once_and_are_balanced() {
    let backend = Arc::new(TargetProbe::default());
    let engine = Arc::new(Engine::new(backend.clone(), Duration::ZERO));
    let worker = engine.clone();
    let thread = std::thread::spawn(move || worker.run_targeted_free_run(|| Ok(point())));
    std::thread::sleep(Duration::from_millis(15));
    engine.stop();
    thread.join().unwrap().unwrap();
    let events = backend.events.lock().unwrap();
    assert!(!events.is_empty());
    assert_eq!(events.len() % 2, 0);
    assert_eq!(engine.click_count() as usize, events.len() / 2);
    assert!(!engine.any_held());
}

#[test]
fn target_loss_sends_nothing_and_does_not_backlog() {
    let backend = Arc::new(TargetProbe::default());
    let engine = Arc::new(Engine::new(backend.clone(), Duration::from_millis(2)));
    let worker = engine.clone();
    let thread = std::thread::spawn(move || {
        worker
            .run_targeted_free_run(|| Err(notanautoclicker::types::TargetPauseReason::PointCovered))
    });
    std::thread::sleep(Duration::from_millis(12));
    assert_eq!(engine.observable_run_state(), 2);
    engine.stop();
    thread.join().unwrap().unwrap();
    assert!(backend.events.lock().unwrap().is_empty());
    assert_eq!(engine.click_count(), 0);
}

#[test]
fn rejected_up_remains_tracked_until_a_retry_succeeds() {
    let backend = Arc::new(TargetProbe::default());
    backend.reject_up.store(true, Ordering::Release);
    let engine = Engine::new(backend.clone(), Duration::from_millis(1));
    assert!(engine.run_targeted_free_run(|| Ok(point())).is_err());
    assert!(engine.any_held());
    assert!(engine.release_failed());
    backend.reject_up.store(false, Ordering::Release);
    engine.stop();
    assert!(!engine.any_held());
    assert!(!engine.release_failed());
}

#[test]
fn concurrent_stops_do_not_strand_contact() {
    let backend = Arc::new(TargetProbe::default());
    let engine = Arc::new(Engine::new(backend, Duration::from_millis(1)));
    let worker = engine.clone();
    let thread = std::thread::spawn(move || worker.run_targeted_free_run(|| Ok(point())));
    std::thread::sleep(Duration::from_millis(8));
    let callers: Vec<_> = (0..8)
        .map(|_| {
            let e = engine.clone();
            std::thread::spawn(move || e.stop())
        })
        .collect();
    for c in callers {
        c.join().unwrap();
    }
    thread.join().unwrap().unwrap();
    assert!(!engine.any_held());
    assert!(!engine.release_failed());
}
