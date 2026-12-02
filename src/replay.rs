//! The replay data model: a captured event log and a cursor over it.
//!
//! Same shape as macro playback — a flat array plus an index, O(1) per step — but the events
//! are real captured input with absolute offsets from the start of the recording, rather than
//! authored actions with relative delays.

use crate::types::InputEvent;
use std::time::Duration;

/// One captured event and how long after the recording began it occurred.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordedEvent {
    /// Absolute offset from the recording start.
    pub after: Duration,
    /// Captured input transition.
    pub event: InputEvent,
}

/// Ordered captured event log owned by one recorder or replay cursor at a time.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Recording {
    /// Events in capture order with nondecreasing offsets under a monotonic clock.
    pub events: Vec<RecordedEvent>,
}

/// O(1)-per-step cursor over an owned [`Recording`].
pub struct ReplayPlayer {
    recording: Recording,
    cursor: usize,
}

impl ReplayPlayer {
    /// Takes ownership of `recording` and positions the cursor before its first event.
    pub fn new(recording: Recording) -> Self {
        Self {
            recording,
            cursor: 0,
        }
    }

    /// Returns the next event in capture order, or `None` once the log is exhausted.
    /// Exhaustion is stable: further calls keep returning `None`.
    pub fn step(&mut self) -> Option<&RecordedEvent> {
        let recorded = self.recording.events.get(self.cursor)?;
        self.cursor += 1;
        Some(recorded)
    }

    /// Rewinds the cursor without reallocating or changing the recording.
    pub fn reset(&mut self) {
        self.cursor = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::MouseButton;

    #[test]
    fn replays_in_order_then_stops() {
        let mut player = ReplayPlayer::new(Recording {
            events: vec![RecordedEvent {
                after: Duration::ZERO,
                event: InputEvent::MouseDown(MouseButton::Left),
            }],
        });
        assert!(matches!(
            player.step().unwrap().event,
            InputEvent::MouseDown(_)
        ));
        assert!(player.step().is_none());
        assert!(player.step().is_none(), "exhaustion must be stable");
    }
}
