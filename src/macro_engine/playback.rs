//! In-memory authored macro model and O(1)-per-step playback cursor.

use crate::types::{MacroActionKind, MacroStep};
use std::time::Duration;

/// Authored sequence of relative-delay actions with optional whole-sequence repetition.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Macro {
    /// Ordered authored steps; each delay is relative to the preceding action.
    pub steps: Vec<MacroStep>,
    /// Whether playback returns to the first step after the last.
    pub repeat: bool,
}

/// Walks a macro's steps, yielding each action with its cumulative due time from the start of
/// playback. O(1) per step: a flat array and a cursor, no pointer chasing.
#[derive(Clone, Debug, Default)]
pub struct MacroPlayer {
    macro_: Macro,
    cursor: usize,
    due_after: Duration,
}

impl MacroPlayer {
    /// Takes ownership of `macro_` and creates a cursor before its first step.
    pub fn new(macro_: Macro) -> Self {
        Self {
            macro_,
            cursor: 0,
            due_after: Duration::ZERO,
        }
    }

    /// Returns the next `(due_time_from_start, action)`, or `None` when playback is finished.
    ///
    /// Due times accumulate across repeats rather than restarting, so a looping macro keeps a
    /// single monotonic schedule instead of resetting its clock every cycle. An empty step
    /// list terminates immediately even when `repeat` is set — otherwise a repeating empty
    /// macro would spin a core forever.
    pub fn step(&mut self) -> Option<(Duration, MacroActionKind)> {
        if self.macro_.steps.is_empty() {
            return None;
        }
        if self.cursor == self.macro_.steps.len() {
            if !self.macro_.repeat {
                return None;
            }
            self.cursor = 0;
        }

        let step = self.macro_.steps[self.cursor].clone();
        self.cursor += 1;
        self.due_after += step.delay;
        Some((self.due_after, step.action))
    }

    /// Rewinds the cursor and cumulative due time without reallocating or changing the macro.
    pub fn reset(&mut self) {
        self.cursor = 0;
        self.due_after = Duration::ZERO;
    }
}
