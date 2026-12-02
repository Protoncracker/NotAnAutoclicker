//! Portable shortcut-capture state. Win32 controls translate key messages into these events.

use crate::hotkeys::{HotkeyChord, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};

/// Modifier keys understood by the shortcut-capture state machine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Modifier {
    /// Control key.
    Control,
    /// Shift key.
    Shift,
    /// Alt key.
    Alt,
    /// Windows logo key.
    Win,
}

impl Modifier {
    fn flag(self) -> u32 {
        match self {
            Self::Control => MOD_CONTROL,
            Self::Shift => MOD_SHIFT,
            Self::Alt => MOD_ALT,
            Self::Win => MOD_WIN,
        }
    }
}

/// Result of one shortcut-capture event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureOutcome {
    /// Capture remains active and needs another event.
    Pending,
    /// A validated chord was captured and capture is now inactive.
    Completed(HotkeyChord),
    /// Capture ended without changing the previous chord.
    Cancelled,
}

/// Portable state for one press-to-capture shortcut interaction.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HotkeyCaptureState {
    previous: HotkeyChord,
    held: u32,
    active: bool,
}

impl HotkeyCaptureState {
    /// Begins capture while retaining `previous` for cancellation recovery.
    pub fn begin(previous: HotkeyChord) -> Self {
        Self {
            previous,
            held: 0,
            active: true,
        }
    }
    /// Returns the chord that was active when capture began.
    pub fn previous(&self) -> HotkeyChord {
        self.previous
    }
    /// Returns the modifier flags currently held during capture.
    pub fn held_modifiers(&self) -> u32 {
        self.held
    }
    /// Returns whether the state still accepts capture events.
    pub fn is_active(&self) -> bool {
        self.active
    }
    /// Applies one modifier transition; inactive captures remain cancelled.
    pub fn modifier(&mut self, modifier: Modifier, down: bool) -> CaptureOutcome {
        if !self.active {
            return CaptureOutcome::Cancelled;
        }
        if down {
            self.held |= modifier.flag();
        } else {
            self.held &= !modifier.flag();
        }
        CaptureOutcome::Pending
    }
    /// Applies a non-modifier key press and completes the chord when valid.
    ///
    /// Auto-repeat is ignored, Escape cancels, and invalid virtual-key codes return the same
    /// validation error as [`HotkeyChord::new`].
    pub fn key_down(&mut self, vk: u32, repeat: bool) -> Result<CaptureOutcome, String> {
        if !self.active {
            return Ok(CaptureOutcome::Cancelled);
        }
        if repeat {
            return Ok(CaptureOutcome::Pending);
        }
        if vk == 0x1B {
            self.active = false;
            return Ok(CaptureOutcome::Cancelled);
        }
        let chord = HotkeyChord::new(self.held, vk)?;
        self.active = false;
        Ok(CaptureOutcome::Completed(chord))
    }
    /// Cancels capture when its control loses focus.
    pub fn focus_lost(&mut self) -> CaptureOutcome {
        self.active = false;
        CaptureOutcome::Cancelled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn old() -> HotkeyChord {
        HotkeyChord::new(0, 0x75).unwrap()
    }
    #[test]
    fn held_modifiers_complete_in_canonical_value_form() {
        let mut state = HotkeyCaptureState::begin(old());
        state.modifier(Modifier::Shift, true);
        state.modifier(Modifier::Control, true);
        assert_eq!(
            state.key_down(0x41, false).unwrap(),
            CaptureOutcome::Completed(HotkeyChord::new(MOD_CONTROL | MOD_SHIFT, 0x41).unwrap())
        );
    }
    #[test]
    fn repeat_is_ignored() {
        let mut s = HotkeyCaptureState::begin(old());
        assert_eq!(s.key_down(0x41, true).unwrap(), CaptureOutcome::Pending);
        assert!(s.is_active());
    }
    #[test]
    fn escape_and_focus_loss_restore_previous() {
        let mut s = HotkeyCaptureState::begin(old());
        assert_eq!(s.key_down(0x1B, false).unwrap(), CaptureOutcome::Cancelled);
        assert_eq!(s.previous(), old());
        let mut s = HotkeyCaptureState::begin(old());
        assert_eq!(s.focus_lost(), CaptureOutcome::Cancelled);
    }
}
