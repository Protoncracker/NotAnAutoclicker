//! Input capture: a portable recording model plus the Windows low-level-hook adapter.
//!
//! The split matters for correctness, not just tidiness. Windows silently unhooks a
//! `WH_MOUSE_LL`/`WH_KEYBOARD_LL` callback that takes too long to return, so the callbacks
//! here do the minimum possible: classify the message, read the clock, and push into a
//! lock-free SPSC ring. Neither locks nor allocates. A dedicated drain thread pops from that
//! ring into the growable event log, so a `Vec` reallocation can never stall the OS hook chain.
//!
//! Both hooks share the same ring and the same drain thread. Low-level hooks are dispatched
//! through the installing thread's message queue, so both callbacks execute serialized on that
//! one thread — there is never more than one producer at a time, which is what `SpscRing`
//! requires.
//!
//! Events are timestamped **at capture**, in the callback, and the capture instant travels
//! through the ring. Timestamping at drain time instead would smear replay timing by however
//! long the event sat in the queue.

use crate::{
    replay::{RecordedEvent, Recording},
    types::InputEvent,
};
use std::time::Instant;

/// Portable recording model. Holds the growable event log and the recording's time origin.
///
/// This type is not thread-safe by itself; on Windows it is owned exclusively by the drain
/// thread (see [`windows`]). Tests drive it directly.
pub struct Recorder {
    started: Option<Instant>,
    recording: Recording,
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

impl Recorder {
    /// Creates an idle recorder with an empty event log.
    pub fn new() -> Self {
        Self {
            started: None,
            recording: Recording::default(),
        }
    }

    /// Begins a recording, discarding anything previously captured but not taken.
    pub fn start(&mut self) {
        self.started = Some(Instant::now());
        self.recording.events.clear();
    }

    /// Records `event` as having occurred at `at`.
    ///
    /// `at` is the capture instant, not the call instant. An `at` earlier than the recording's
    /// start — possible if an event was already in flight when `start` ran — saturates to zero
    /// rather than panicking on a reversed `Instant` subtraction. Events arriving while not
    /// recording are dropped.
    pub fn record_at(&mut self, at: Instant, event: InputEvent) {
        if let Some(start) = self.started {
            self.recording.events.push(RecordedEvent {
                after: at.saturating_duration_since(start),
                event,
            });
        }
    }

    /// Convenience for callers that capture and record in the same breath.
    pub fn record(&mut self, event: InputEvent) {
        self.record_at(Instant::now(), event)
    }

    /// Ends the recording and takes ownership of the captured log.
    pub fn stop(&mut self) -> Recording {
        self.started = None;
        std::mem::take(&mut self.recording)
    }

    /// Returns whether a recording time origin is active.
    pub fn is_recording(&self) -> bool {
        self.started.is_some()
    }
    /// Returns the number of captured events in constant time.
    pub fn len(&self) -> usize {
        self.recording.events.len()
    }
    /// Returns whether the current event log is empty in constant time.
    pub fn is_empty(&self) -> bool {
        self.recording.events.is_empty()
    }
}

#[cfg(windows)]
/// Low-level mouse/keyboard hook adapter and allocation-free callback queue.
pub mod windows;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::MouseButton;
    use std::time::Duration;

    #[test]
    fn ignores_events_before_start() {
        let mut recorder = Recorder::new();
        recorder.record(InputEvent::MouseDown(MouseButton::Left));
        assert!(
            recorder.is_empty(),
            "events outside a recording session must be dropped"
        );
    }

    #[test]
    fn timestamps_are_relative_to_start() {
        let mut recorder = Recorder::new();
        recorder.start();
        let origin = Instant::now();
        recorder.record_at(
            origin + Duration::from_millis(30),
            InputEvent::MouseUp(MouseButton::Right),
        );
        let recording = recorder.stop();
        assert_eq!(recording.events.len(), 1);
        // The origin is captured inside `start`, marginally before `origin`, so the stored
        // offset is at least the 30ms gap.
        assert!(recording.events[0].after >= Duration::from_millis(30));
    }

    #[test]
    fn capture_before_start_saturates_instead_of_panicking() {
        let mut recorder = Recorder::new();
        let stale = Instant::now();
        std::thread::sleep(Duration::from_millis(2));
        recorder.start();
        recorder.record_at(stale, InputEvent::MouseDown(MouseButton::Middle));
        assert_eq!(recorder.stop().events[0].after, Duration::ZERO);
    }

    #[test]
    fn stop_takes_the_log_and_ends_the_session() {
        let mut recorder = Recorder::new();
        recorder.start();
        recorder.record(InputEvent::MouseDown(MouseButton::Left));
        assert!(recorder.is_recording());
        assert_eq!(recorder.stop().events.len(), 1);
        assert!(!recorder.is_recording());
        assert!(
            recorder.stop().events.is_empty(),
            "a second stop must not re-yield the log"
        );
    }

    #[test]
    fn restart_discards_the_previous_session() {
        let mut recorder = Recorder::new();
        recorder.start();
        recorder.record(InputEvent::MouseDown(MouseButton::Left));
        recorder.start();
        assert!(recorder.is_empty());
    }
}
