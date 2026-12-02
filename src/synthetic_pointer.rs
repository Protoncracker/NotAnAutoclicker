//! Cursor-independent primary-button events and the optional Windows synthetic-pen adapter.

use crate::types::Point;

/// Availability state of the guarded independent-pointer implementation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IndependentPointerCapability {
    /// Capability has not yet been probed.
    Unknown,
    /// Required documented APIs are absent on this Windows version.
    UnsupportedOs,
    /// The APIs exist but device creation failed.
    DeviceCreationFailed {
        /// Win32 error code captured immediately after the failure.
        os_code: u32,
    },
    /// Device creation succeeded, but browser acceptance is not verified for this build.
    AvailableUnverified,
    /// The exact released build has passed the external browser acceptance matrix.
    VerifiedThisBuild,
}
/// One primary synthetic-pointer contact transition at an absolute screen point.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetedPointerEvent {
    /// Begins the primary contact.
    PrimaryDown(Point),
    /// Ends the primary contact.
    PrimaryUp(Point),
}
/// Fail-closed error returned by independent-pointer device creation or injection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TargetedPointerError {
    /// Required documented Windows APIs are unavailable.
    Unsupported,
    /// Device creation failed with the contained Win32 error code.
    DeviceUnavailable(u32),
    /// A point could not be represented safely by the Windows pointer structures.
    InvalidPoint,
    /// A contact-down frame was rejected with the contained Win32 error code.
    InjectionRejected(u32),
    /// A contact-up frame was rejected with the contained Win32 error code.
    ReleaseRejected(u32),
}
impl std::fmt::Display for TargetedPointerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => write!(
                f,
                "independent pointer is unsupported on this Windows version"
            ),
            Self::DeviceUnavailable(c) => write!(
                f,
                "synthetic pointer device creation failed (Windows error {c})"
            ),
            Self::InvalidPoint => write!(f, "target point is invalid"),
            Self::InjectionRejected(c) => write!(
                f,
                "synthetic pointer injection was rejected (Windows error {c})"
            ),
            Self::ReleaseRejected(c) => write!(
                f,
                "synthetic pointer release was rejected (Windows error {c})"
            ),
        }
    }
}
impl std::error::Error for TargetedPointerError {}

#[cfg(windows)]
/// Windows 10 synthetic-pen adapter loaded dynamically from documented User32 APIs.
pub mod windows;
