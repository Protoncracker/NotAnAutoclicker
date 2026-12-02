//! Portable UI run-state transitions and status text selection.

use crate::types::TargetPauseReason;

/// Shortcut field currently owned by press-to-capture interaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HotkeySlot {
    /// Run-mode toggle shortcut.
    Toggle,
    /// Emergency stop and release shortcut.
    Emergency,
}
/// Portable UI workflow state used to select status text and legal transitions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UiRunState {
    /// No modal workflow or dispatch is active.
    Idle,
    /// One shortcut field owns keyboard capture.
    CapturingHotkey(HotkeySlot),
    /// Pointer-driven target selection owns mouse capture.
    SelectingTarget,
    /// Auto-detect is waiting for its visible countdown to expire.
    AutoDetectCountdown {
        /// Milliseconds remaining in the countdown snapshot.
        remaining_ms: u32,
    },
    /// Countdown elapsed and the controller is waiting for an eligible foreground target.
    WaitingForAutoTarget,
    /// Configuration is valid and ready to start dispatch.
    Armed,
    /// Dispatch is active.
    Running,
    /// Dispatch remains active but is gated by a target-safety reason.
    Paused(TargetPauseReason),
    /// A stop was requested and safe release is completing.
    Stopping,
    /// A workflow failed with user-facing diagnostic text.
    Error(String),
}
/// Input event accepted by the portable UI workflow state machine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UiEvent {
    /// Begin press-to-capture for the selected shortcut slot.
    BeginHotkeyCapture(HotkeySlot),
    /// Begin pointer-driven target selection.
    BeginSelection,
    /// Begin auto-detect with a countdown duration in milliseconds.
    BeginAutoDetect(u32),
    /// Advance from countdown to foreground-target waiting.
    CountdownElapsed,
    /// Report that target selection or detection produced a valid target.
    TargetResolved,
    /// Start dispatch from the armed state.
    Start,
    /// Pause running dispatch for a target-safety reason.
    TargetPaused(TargetPauseReason),
    /// Resume when the same target becomes safe again.
    TargetEligible,
    /// Request safe stop from armed, running, or paused state.
    StopRequested,
    /// Report that stop and safe release completed.
    Stopped,
    /// Cancel the current modal capture, selection, or detection workflow.
    Cancel,
    /// Convert any current state into an error state.
    Fail,
}

impl UiRunState {
    /// Applies one event and returns the resulting state.
    ///
    /// Events illegal for the current state are stable no-ops. The method is pure and performs
    /// no Win32 calls, allocation only occurring when [`UiEvent::Fail`] formats its diagnostic.
    pub fn transition(self, event: UiEvent) -> Self {
        use UiEvent::*;
        use UiRunState::*;
        match (self, event) {
            (Running | Paused(_) | Armed, StopRequested) => Stopping,
            (Stopping, Stopped) => Idle,
            (Idle, BeginHotkeyCapture(slot)) => CapturingHotkey(slot),
            (Idle, BeginSelection) => SelectingTarget,
            (Idle, BeginAutoDetect(ms)) => AutoDetectCountdown { remaining_ms: ms },
            (AutoDetectCountdown { .. }, CountdownElapsed) => WaitingForAutoTarget,
            (WaitingForAutoTarget | SelectingTarget, TargetResolved) => Armed,
            (Armed, Start) => Running,
            (Running, TargetPaused(reason)) => Paused(reason),
            (Paused(_), TargetEligible) => Running,
            (
                CapturingHotkey(_)
                | SelectingTarget
                | AutoDetectCountdown { .. }
                | WaitingForAutoTarget,
                Cancel,
            ) => Idle,
            (state, Fail) => Error(format!("operation failed while {state:?}")),
            (state, _) => state,
        }
    }
    /// Returns the stable short status label for this state without allocation.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::CapturingHotkey(_) => "Capturing shortcut",
            Self::SelectingTarget => "Selecting target",
            Self::AutoDetectCountdown { .. } => "Detecting target",
            Self::WaitingForAutoTarget => "Waiting for target",
            Self::Armed => "Armed",
            Self::Running => "Running",
            Self::Paused(_) => "Paused",
            Self::Stopping => "Stopping",
            Self::Error(_) => "Error",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn target_loss_pauses_and_same_target_resumes() {
        let s = UiRunState::Armed
            .transition(UiEvent::Start)
            .transition(UiEvent::TargetPaused(TargetPauseReason::PointCovered));
        assert_eq!(s.label(), "Paused");
        assert_eq!(s.transition(UiEvent::TargetEligible), UiRunState::Running);
    }
    #[test]
    fn countdown_is_cancellable() {
        assert_eq!(
            UiRunState::Idle
                .transition(UiEvent::BeginAutoDetect(3000))
                .transition(UiEvent::Cancel),
            UiRunState::Idle
        );
    }
}
