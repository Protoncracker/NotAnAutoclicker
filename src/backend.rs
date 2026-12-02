//! The seam between scheduling and documented local input.
//!
//! This is **not** an evasion layer — concealing synthetic input, emulating HID hardware, and
//! bypassing access controls are permanent non-goals.
//! product's protections are out of scope for this project. Every implementation here uses
//! documented Win32 APIs and reports OS rejection rather than hiding it.

use crate::{
    synthetic_pointer::{IndependentPointerCapability, TargetedPointerEvent},
    types::{InputEvent, MouseButton, Point},
};

/// Dispatch target for a single input event.
///
/// Contract:
/// - `send` returns `Err` when the operating system rejects the event. Implementations must
///   never swallow a rejection: the engine relies on that error to abort the run and release
///   held buttons instead of continuing to believe input is landing.
/// - `click` delivers a press and its matching release, or fails as a unit. A partial click
///   (press accepted, release rejected) must be reported as `Err` so the caller's
///   safe-release path runs.
/// - Implementations are shared across threads (`Send + Sync`) and are internally stateless;
///   the engine owns all held-button (and held-key) tracking, so there is no
///   release-everything method here.
pub trait InputBackend: Send + Sync + 'static {
    /// Delivers one input event or returns the backend's actionable rejection message.
    ///
    /// Implementations may be called from dispatch and emergency-stop threads. A successful
    /// return means the backend accepted the event, not that another application consumed it.
    fn send(&self, event: InputEvent) -> Result<(), String>;

    /// Press and release `button`. The default is two `send` calls; backends that can deliver
    /// both records in one system call should override this (see `SendInputBackend::click`).
    fn click(&self, button: MouseButton) -> Result<(), String> {
        self.send(InputEvent::MouseDown(button))?;
        self.send(InputEvent::MouseUp(button))
    }

    /// Reports whether this backend can create an independent targeted pointer.
    ///
    /// The default is fail-closed and performs no platform work.
    fn targeted_pointer_capability(&self) -> IndependentPointerCapability {
        IndependentPointerCapability::UnsupportedOs
    }

    /// Delivers one independent-pointer event without moving the system mouse cursor.
    ///
    /// The default rejects the request. Implementations must return an error for partial or
    /// rejected injection so the engine can run its safe-release path.
    fn send_targeted_pointer(&self, _event: TargetedPointerEvent) -> Result<(), String> {
        Err("independent pointer is unsupported".into())
    }
}

/// Accepts and discards every event. Used by tests and by any build without a platform backend.
#[derive(Default)]
pub struct NullBackend;

impl InputBackend for NullBackend {
    fn send(&self, _: InputEvent) -> Result<(), String> {
        Ok(())
    }
}

/// Maps one absolute screen-pixel coordinate onto the normalized `0..=65535` range that
/// `SendInput`'s `MOUSEEVENTF_ABSOLUTE` expects, given the target extent's origin and size
/// (the primary screen, or — for multi-monitor correctness — the virtual desktop spanning every
/// monitor). Pure integer math, no OS call, so it is testable on any host without a display.
///
/// `origin`/`extent` describe the axis being mapped (an X or a Y pass); `value` is the pixel
/// coordinate on that same axis. `extent <= 1` (a degenerate or unqueryable metric) maps
/// everything to `0` rather than dividing by zero or a negative span.
///
/// The `extent - 1` denominator (not `extent`) is deliberate: it is what makes the last pixel in
/// the range map to exactly `65535` rather than falling just short of it, which matters because
/// the OS maps the normalized value back with `pixel = normalized * extent / 65536`.
pub fn normalize_absolute_axis(value: i32, origin: i32, extent: i32) -> i32 {
    if extent <= 1 {
        return 0;
    }
    let span = (extent - 1) as i64;
    let numerator = (value - origin) as i64 * 65535 + span / 2; // round to nearest, not truncate
    (numerator / span).clamp(0, 65535) as i32
}

/// Convenience wrapper over [`normalize_absolute_axis`] for an (x, y) pair sharing one origin
/// and extent per axis.
pub fn normalize_absolute_point(
    x: i32,
    y: i32,
    origin_x: i32,
    origin_y: i32,
    extent_w: i32,
    extent_h: i32,
) -> (i32, i32) {
    (
        normalize_absolute_axis(x, origin_x, extent_w),
        normalize_absolute_axis(y, origin_y, extent_h),
    )
}

#[cfg(test)]
mod portable_tests {
    use super::*;

    #[test]
    fn axis_endpoints_map_to_the_full_normalized_range() {
        // A 1920-pixel-wide screen: pixel 0 must map to 0 and pixel 1919 (the last valid pixel)
        // must map to exactly 65535, not 65534 or short of it — see the doc comment on why the
        // denominator is `extent - 1`.
        assert_eq!(normalize_absolute_axis(0, 0, 1920), 0);
        assert_eq!(normalize_absolute_axis(1919, 0, 1920), 65535);
    }

    #[test]
    fn axis_midpoint_is_approximately_half_normalized_range() {
        let mid = normalize_absolute_axis(960, 0, 1920);
        assert!(
            (32000..33500).contains(&mid),
            "midpoint normalized to {mid}, expected close to 32767"
        );
    }

    #[test]
    fn axis_honors_a_nonzero_origin_for_a_secondary_monitor() {
        // A secondary monitor to the left of the primary has a negative virtual-desktop origin;
        // a point at that monitor's own pixel 0 is `origin` pixels away from (0, 0).
        assert_eq!(normalize_absolute_axis(-1920, -1920, 1920), 0);
        assert_eq!(normalize_absolute_axis(-1, -1920, 1920), 65535);
    }

    #[test]
    fn axis_clamps_rather_than_wraps_when_the_point_is_outside_the_extent() {
        // A cursor position captured a frame before a resolution change, or an off-screen
        // multipoint target, must not wrap around `u16`-style; it clamps to the nearest edge.
        assert_eq!(normalize_absolute_axis(-100, 0, 1920), 0);
        assert_eq!(normalize_absolute_axis(5000, 0, 1920), 65535);
    }

    #[test]
    fn axis_degenerate_extent_maps_everything_to_zero_without_dividing_by_zero() {
        assert_eq!(normalize_absolute_axis(0, 0, 0), 0);
        assert_eq!(normalize_absolute_axis(0, 0, 1), 0);
        assert_eq!(normalize_absolute_axis(500, 0, -10), 0);
    }

    #[test]
    fn point_normalizes_each_axis_independently() {
        assert_eq!(normalize_absolute_point(0, 0, 0, 0, 1920, 1080), (0, 0));
        assert_eq!(
            normalize_absolute_point(1919, 1079, 0, 0, 1920, 1080),
            (65535, 65535)
        );
    }
}

#[cfg(windows)]
/// Documented Win32 `SendInput` and synthetic-pointer backend adapters.
pub mod windows;
