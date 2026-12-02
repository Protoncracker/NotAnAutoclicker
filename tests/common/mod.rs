//! Shared test doubles.

#![allow(dead_code)] // each integration test binary uses a different subset

use notanautoclicker::backend::InputBackend;
use notanautoclicker::types::{InputEvent, MouseButton};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// An `InputBackend` that records everything it accepts and can be told to start rejecting.
///
/// Used to assert the safe-release invariant from the outside: whatever the engine *thinks*
/// it did, the ledger of events that actually reached the backend must never end with a
/// button still down.
pub struct ProbeBackend {
    accepted: Mutex<Vec<InputEvent>>,
    attempts: AtomicUsize,
    /// Index of the first attempt to reject. `usize::MAX` never rejects.
    fail_from: usize,
}

impl ProbeBackend {
    /// Accepts every event.
    pub fn new() -> Self {
        Self {
            accepted: Mutex::new(Vec::new()),
            attempts: AtomicUsize::new(0),
            fail_from: usize::MAX,
        }
    }

    /// Accepts the first `n` events, then rejects everything — including the engine's own
    /// release attempts, which is the worst case the invariant has to survive.
    pub fn failing_after(n: usize) -> Self {
        Self {
            accepted: Mutex::new(Vec::new()),
            attempts: AtomicUsize::new(0),
            fail_from: n,
        }
    }

    pub fn accepted(&self) -> Vec<InputEvent> {
        self.accepted.lock().expect("probe poisoned").clone()
    }

    pub fn accepted_count(&self) -> usize {
        self.accepted.lock().expect("probe poisoned").len()
    }

    /// Net press count per button, indexed by `MouseButton::code()`.
    ///
    /// A positive entry means more presses than releases reached the backend — a button left
    /// physically down. Zero is a clean ledger. Negative means a redundant release was sent,
    /// which is the deliberate, harmless cost of the engine's pessimistic held-tracking.
    pub fn outstanding(&self) -> [i32; 3] {
        let mut net = [0i32; 3];
        for event in self.accepted().iter() {
            match event {
                InputEvent::MouseDown(button) => net[button.code() as usize] += 1,
                InputEvent::MouseUp(button) => net[button.code() as usize] -= 1,
                _ => {}
            }
        }
        net
    }

    /// True if any button ended up held. This is the condition the whole safety story exists
    /// to make impossible.
    pub fn left_button_held(&self) -> bool {
        self.outstanding().iter().any(|&n| n > 0)
    }

    /// Net press count per virtual-key code that appeared in the ledger. Same idea as
    /// `outstanding()`, for keyboard events — a positive entry means a key was left held.
    pub fn outstanding_keys(&self) -> std::collections::HashMap<u16, i32> {
        let mut net = std::collections::HashMap::new();
        for event in self.accepted().iter() {
            match event {
                InputEvent::KeyDown(key) => *net.entry(*key).or_insert(0) += 1,
                InputEvent::KeyUp(key) => *net.entry(*key).or_insert(0) -= 1,
                _ => {}
            }
        }
        net
    }

    pub fn any_key_held(&self) -> bool {
        self.outstanding_keys().values().any(|&n| n > 0)
    }
}

impl Default for ProbeBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl InputBackend for ProbeBackend {
    fn send(&self, event: InputEvent) -> Result<(), String> {
        if self.attempts.fetch_add(1, Ordering::SeqCst) >= self.fail_from {
            return Err("probe backend is rejecting input".into());
        }
        self.accepted.lock().expect("probe poisoned").push(event);
        Ok(())
    }
}

pub const ALL_BUTTONS: [MouseButton; 3] =
    [MouseButton::Left, MouseButton::Right, MouseButton::Middle];

/// Unique temp path for a test that needs to touch the filesystem, so parallel tests never
/// collide on the same file.
pub fn temp_path(tag: &str) -> std::path::PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "naac-test-{}-{}-{}.bin",
        std::process::id(),
        tag,
        n
    ))
}
