//! Shared data types with no OS dependency: the vocabulary every other module speaks.

use std::time::Duration;

/// Mouse button supported by dispatch, recording, and macro persistence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MouseButton {
    /// Primary mouse button.
    Left,
    /// Secondary mouse button.
    Right,
    /// Middle mouse button.
    Middle,
}

/// Signed screen- or client-space pixel coordinate, as defined by the containing contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Point {
    /// Horizontal coordinate in pixels.
    pub x: i32,
    /// Vertical coordinate in pixels.
    pub y: i32,
}

/// Signed pixel extent validated by the consuming boundary when positivity is required.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Size {
    /// Horizontal extent in pixels.
    pub width: i32,
    /// Vertical extent in pixels.
    pub height: i32,
}

/// Runtime-only identity for one exact top-level window. `root_id` is opaque outside the
/// platform adapter and must never be persisted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeWindowIdentity {
    /// Opaque top-level window identifier valid only for the current process run.
    pub root_id: u64,
    /// Process identifier captured with `root_id` to detect recycled handles.
    pub process_id: u32,
    /// Bare executable name shown to the user and used for legacy process targeting.
    pub process_name: String,
    /// Window title captured when the target was selected.
    pub title: String,
}

/// A selected point in client coordinates plus the client size used to validate it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TargetAnchor {
    /// Point relative to the selected window's client origin.
    pub client_point: Point,
    /// Positive client extent observed during selection.
    pub reference_size: Size,
}

/// Runtime window identity and its selected client-area anchor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TargetBinding {
    /// Exact runtime window selected by the user.
    pub identity: RuntimeWindowIdentity,
    /// Client-relative point to resolve immediately before dispatch.
    pub anchor: TargetAnchor,
}

/// Reason targeted dispatch is paused instead of injecting into an unverified destination.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetPauseReason {
    /// The selected window no longer exists.
    Closed,
    /// The opaque window handle now belongs to a different process.
    RecycledWindow,
    /// Another top-level window owns the foreground.
    NotForeground,
    /// The selected window is minimized.
    Minimized,
    /// The saved client point is outside the window's current client area.
    PointOutsideClient,
    /// Another root window covers the resolved screen point.
    PointCovered,
    /// The platform adapter could not establish the target facts safely.
    InspectionDenied,
}

/// One authored step's action. `KeyPress` is an atomic down+up pulse for hand-authored macros;
/// `KeyDown`/`KeyUp` are the split form a real recording captures, mirroring the mouse
/// `Down`/`Up` split above.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MacroActionKind {
    /// Atomic mouse press and release.
    Click(MouseButton),
    /// Mouse-button press whose ownership remains tracked until a matching release.
    Down(MouseButton),
    /// Mouse-button release.
    Up(MouseButton),
    /// Absolute system-cursor movement to a screen pixel.
    MoveTo(Point),
    /// Atomic virtual-key press and release.
    KeyPress(u16),
    /// Virtual-key press whose ownership remains tracked until a matching release.
    KeyDown(u16),
    /// Virtual-key release.
    KeyUp(u16),
}

/// One authored macro action and its delay relative to the preceding action.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MacroStep {
    /// Delay after the previous action and before this action.
    pub delay: Duration,
    /// Action to dispatch when the delay expires.
    pub action: MacroActionKind,
}

/// One independently scheduled point in multipoint modes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TargetPoint {
    /// Absolute screen coordinate to click.
    pub point: Point,
    /// Positive period between clicks at this point.
    pub interval: Duration,
    /// Initial offset from the shared run start.
    pub phase: Duration,
    /// Mouse button dispatched at this point.
    pub button: MouseButton,
}

/// User-visible engine mode selection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClickMode {
    /// Repeated clicks at one configured interval.
    FreeRun,
    /// Authored `NAAC1` macro playback.
    Macro,
    /// Captured input replay.
    Replay,
    /// Per-point independent schedules.
    Multipoint,
    /// One shared schedule applied to all points.
    Synchronous,
    /// Hold one button until stopped.
    LongClick,
    /// Generated drag-path playback.
    SlidingClick,
}

/// Lowest-level portable event accepted by an [`crate::backend::InputBackend`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InputEvent {
    /// Mouse-button press.
    MouseDown(MouseButton),
    /// Mouse-button release.
    MouseUp(MouseButton),
    /// Absolute system-cursor movement to a screen pixel.
    MouseMove(Point),
    /// Virtual-key press.
    KeyDown(u16),
    /// Virtual-key release.
    KeyUp(u16),
}

/// A foreground-window rule for gated dispatch. `None` in the engine means
/// no gating: dispatch fires regardless of what owns the foreground, same as a physical mouse.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TargetSpec {
    /// Permit dispatch only while the named executable owns the foreground.
    ForegroundProcess(String),
    /// Permit dispatch only while the exact window title owns the foreground.
    ForegroundTitle(String),
}

impl MouseButton {
    /// Returns the stable `NAAC1`/held-state code: left `0`, right `1`, middle `2`.
    pub fn code(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::Right => 1,
            Self::Middle => 2,
        }
    }
    /// Decodes the stable button code, returning `None` for unassigned values.
    pub fn from_code(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Left),
            1 => Some(Self::Right),
            2 => Some(Self::Middle),
            _ => None,
        }
    }
}
