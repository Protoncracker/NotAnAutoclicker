//! Regression coverage, from outside the crate, for the `SendInputBackend::send` /
//! `InputEvent::MouseMove` normalization contract: a `Point` carried by
//! `MoveTo` — the shape every Sliding Click, Multipoint, and Replay step uses — is an absolute
//! screen-pixel coordinate, and the backend must map it onto the normalized `0..=65535` range
//! `MOUSEEVENTF_ABSOLUTE` requires rather than forwarding it as a raw relative delta. The bug
//! this guards against: sending only `MOUSEEVENTF_MOVE` (no `MOUSEEVENTF_ABSOLUTE`) makes
//! Windows read `dx`/`dy` as a relative pixel offset from the cursor's current position, so
//! every `MoveTo(Point)` lands somewhere near the last cursor position instead of at the
//! authored coordinate.
//!
//! `normalize_absolute_axis`/`normalize_absolute_point` are the portable, host-testable half of
//! that fix — the actual `GetSystemMetrics`-driven call lives in the `cfg(windows)` backend and
//! must be verified on a real desktop rather than mocked here.

use notanautoclicker::backend::{normalize_absolute_axis, normalize_absolute_point};

#[test]
fn a_point_is_not_forwarded_unchanged_as_a_relative_delta() {
    // The historic bug shipped `dx`/`dy` straight through as the relative delta. If this ever
    // regresses to a passthrough, the normalized coordinate for an arbitrary mid-screen point
    // would equal the raw pixel value, which this asserts against for two independent axes.
    let raw_x = 1280;
    let raw_y = 720;
    let (normalized_x, normalized_y) = normalize_absolute_point(raw_x, raw_y, 0, 0, 1920, 1080);
    assert_ne!(
        normalized_x, raw_x,
        "x must be mapped onto the normalized range, not passed through"
    );
    assert_ne!(
        normalized_y, raw_y,
        "y must be mapped onto the normalized range, not passed through"
    );
}

#[test]
fn the_top_left_and_bottom_right_screen_corners_map_to_the_normalized_extremes() {
    let (top_left_x, top_left_y) = normalize_absolute_point(0, 0, 0, 0, 1920, 1080);
    assert_eq!((top_left_x, top_left_y), (0, 0));

    let (bottom_right_x, bottom_right_y) = normalize_absolute_point(1919, 1079, 0, 0, 1920, 1080);
    assert_eq!((bottom_right_x, bottom_right_y), (65535, 65535));
}

#[test]
fn a_point_on_a_secondary_monitor_left_of_the_primary_normalizes_against_the_virtual_origin() {
    // A monitor placed to the left of the primary contributes a negative virtual-desktop
    // origin (`GetSystemMetrics(SM_XVIRTUALSCREEN)`); a point on that monitor must normalize
    // relative to that origin, not to (0, 0), or every Sliding Click / Multipoint target on a
    // secondary monitor would be mapped to the wrong side of the desktop.
    let origin_x = -1920;
    let extent_w = 3840; // primary (1920) + secondary (1920) side by side
    assert_eq!(normalize_absolute_axis(-1920, origin_x, extent_w), 0);
    let midpoint = normalize_absolute_axis(0, origin_x, extent_w);
    assert!(
        (32000..33500).contains(&midpoint),
        "primary-monitor boundary normalized to {midpoint}, expected close to the midpoint"
    );
}

#[test]
fn round_tripping_through_normalization_and_back_lands_within_one_pixel() {
    // What Windows itself does on the way back: `pixel = normalized * extent / 65536`. A point
    // normalized by this crate must survive that inverse mapping to within a pixel, or dispatch
    // would visibly miss the authored target.
    let extent = 2560;
    for pixel in [0, 1, 100, 1280, 2558, 2559] {
        let normalized = normalize_absolute_axis(pixel, 0, extent);
        let back = (normalized as i64 * extent as i64) / 65536;
        assert!(
            (back - pixel as i64).abs() <= 1,
            "pixel {pixel} round-tripped to {back}"
        );
    }
}
