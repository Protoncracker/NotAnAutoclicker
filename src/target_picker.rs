//! Portable ownership model for a drag-to-target selection transaction.

use crate::types::TargetBinding;

/// Terminal reason for abandoning an active target-selection transaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectionCancelReason {
    /// User pressed Escape.
    Escape,
    /// The picker lost its mouse capture unexpectedly.
    CaptureLost,
    /// Win32 cancelled the current modal interaction.
    CancelMode,
    /// The application window was deactivated.
    Deactivated,
    /// The application closed during selection.
    Closed,
    /// The candidate could not be validated as a safe selectable target.
    InvalidCandidate,
}

/// Current ownership state of the target picker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PickerState {
    /// No selection transaction owns capture.
    Idle,
    /// A drag selection is active.
    Selecting {
        /// Opaque root-window identifier currently under the pointer, if any.
        candidate_root: Option<u64>,
    },
}

/// Observable result of applying one event to a [`TargetPicker`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PickerOutcome {
    /// No state visible to the controller changed.
    None,
    /// The preview should highlight the optional opaque root-window identifier.
    PreviewChanged(Option<u64>),
    /// Selection completed with a validated binding.
    Committed(TargetBinding),
    /// Selection ended without replacing the previous binding.
    Cancelled(SelectionCancelReason),
}

/// Portable transaction state that preserves the last valid binding until commit.
#[derive(Clone, Debug)]
pub struct TargetPicker {
    state: PickerState,
    previous: Option<TargetBinding>,
}

impl TargetPicker {
    /// Creates an idle picker that retains `previous` for cancellation recovery.
    pub fn new(previous: Option<TargetBinding>) -> Self {
        Self {
            state: PickerState::Idle,
            previous,
        }
    }
    /// Borrows the current picker state.
    pub fn state(&self) -> &PickerState {
        &self.state
    }
    /// Borrows the last committed binding, if any.
    pub fn previous(&self) -> Option<&TargetBinding> {
        self.previous.as_ref()
    }
    /// Begins a selection transaction with no preview candidate.
    pub fn begin(&mut self) {
        self.state = PickerState::Selecting {
            candidate_root: None,
        };
    }
    /// Updates the candidate root and reports only actual preview changes.
    ///
    /// Calls made while idle are no-ops.
    pub fn preview(&mut self, root: Option<u64>) -> PickerOutcome {
        match &mut self.state {
            PickerState::Selecting { candidate_root } if *candidate_root != root => {
                *candidate_root = root;
                PickerOutcome::PreviewChanged(root)
            }
            _ => PickerOutcome::None,
        }
    }
    /// Commits `binding`, returns to idle, and replaces the previous binding.
    ///
    /// Calls made while idle are no-ops.
    pub fn commit(&mut self, binding: TargetBinding) -> PickerOutcome {
        if !matches!(self.state, PickerState::Selecting { .. }) {
            return PickerOutcome::None;
        }
        self.previous = Some(binding.clone());
        self.state = PickerState::Idle;
        PickerOutcome::Committed(binding)
    }
    /// Returns an active transaction to idle without changing the previous binding.
    ///
    /// Calls made while idle are no-ops.
    pub fn cancel(&mut self, reason: SelectionCancelReason) -> PickerOutcome {
        if !matches!(self.state, PickerState::Selecting { .. }) {
            return PickerOutcome::None;
        }
        self.state = PickerState::Idle;
        PickerOutcome::Cancelled(reason)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Point, RuntimeWindowIdentity, Size, TargetAnchor};
    fn binding(root: u64) -> TargetBinding {
        TargetBinding {
            identity: RuntimeWindowIdentity {
                root_id: root,
                process_id: 7,
                process_name: "firefox.exe".into(),
                title: "Probe".into(),
            },
            anchor: TargetAnchor {
                client_point: Point { x: 10, y: 20 },
                reference_size: Size {
                    width: 800,
                    height: 600,
                },
            },
        }
    }
    #[test]
    fn failed_selection_preserves_previous() {
        let old = binding(1);
        let mut p = TargetPicker::new(Some(old.clone()));
        p.begin();
        p.cancel(SelectionCancelReason::InvalidCandidate);
        assert_eq!(p.previous(), Some(&old));
    }
    #[test]
    fn every_cleanup_returns_to_idle() {
        for why in [
            SelectionCancelReason::Escape,
            SelectionCancelReason::CaptureLost,
            SelectionCancelReason::CancelMode,
            SelectionCancelReason::Deactivated,
            SelectionCancelReason::Closed,
        ] {
            let mut p = TargetPicker::new(None);
            p.begin();
            assert_eq!(p.cancel(why), PickerOutcome::Cancelled(why));
            assert_eq!(p.state(), &PickerState::Idle);
        }
    }
}
