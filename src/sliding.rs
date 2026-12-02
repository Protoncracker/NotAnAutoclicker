//! Sliding-click (drag) macro authoring: generates an interpolated move path between two
//! points instead of requiring one be captured by recording.
//!
//! Playback of a drag was already possible before this module existed — a recorded drag is
//! just `Down` -> N `MoveTo` steps -> `Up`, and `Engine::run_macro` doesn't care whether those
//! steps were captured or generated. This module is the missing
//! generator. Points are precomputed once, here, rather than interpolated live during
//! playback, matching every other mode's O(1)-per-step dispatch.

use crate::macro_engine::Macro;
use crate::types::{MacroActionKind, MacroStep, MouseButton, Point};
use std::time::Duration;

/// How intermediate points are interpolated between the start and end of a drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SlidingCurve {
    /// A straight line.
    Linear,
    /// A quadratic Bezier curve. `curviness` scales how far the control point is offset
    /// perpendicular to the straight line, as a fraction of the line's length — `0.0` tracks
    /// the straight line, `0.2`-`0.4` reads as a natural-looking drag.
    Bezier {
        /// Signed perpendicular control-point offset as a fraction of path length.
        curviness: f32,
    },
}

/// Upper bound on interpolated steps this function will ever act on. Two things break above it
/// if left unchecked: `steps as u32` below wraps to some smaller (possibly zero) value once
/// `steps` passes `u32::MAX`, and dividing `duration` by a wrapped-to-zero divisor panics;
/// `steps + 3` also risks overflowing `usize`'s capacity math on the `Vec::with_capacity` call
/// right below. `steps` is a plain `usize` argument on a public function with no `Result` to
/// report a rejection through, so out-of-range values are clamped rather than rejected — the
/// UI already caps this far lower (10,000, see `ui.rs`'s `parse_sliding`); this is the
/// library-level floor every other caller of this public function gets for free.
const MAX_DRAG_STEPS: usize = 1_000_000;

/// Builds a one-shot drag macro: move to `start`, press `button`, move through `steps`
/// interpolated points to `end`, release `button`.
///
/// `duration` is spread evenly across the `steps` intermediate moves; the release follows the
/// final move with no extra delay, since a real drag ends the instant the button lifts.
/// `steps == 0` degenerates to press-at-start, release-at-end with no path in between — a
/// straight teleport rather than a drag, but `steps` is user input and this must not panic on
/// the boundary value. `steps` above `MAX_DRAG_STEPS` is clamped down to it for the same reason
/// (see `MAX_DRAG_STEPS`), rather than panicking on an oversized value either.
pub fn build_drag_macro(
    start: Point,
    end: Point,
    duration: Duration,
    steps: usize,
    curve: SlidingCurve,
    button: MouseButton,
) -> Macro {
    let steps = steps.min(MAX_DRAG_STEPS);
    let mut macro_steps = Vec::with_capacity(steps + 3);
    macro_steps.push(MacroStep {
        delay: Duration::ZERO,
        action: MacroActionKind::MoveTo(start),
    });
    macro_steps.push(MacroStep {
        delay: Duration::ZERO,
        action: MacroActionKind::Down(button),
    });

    if steps == 0 {
        macro_steps.push(MacroStep {
            delay: Duration::ZERO,
            action: MacroActionKind::MoveTo(end),
        });
        macro_steps.push(MacroStep {
            delay: Duration::ZERO,
            action: MacroActionKind::Up(button),
        });
        return Macro {
            steps: macro_steps,
            repeat: false,
        };
    }

    let per_step_delay = duration / steps as u32;
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let point = interpolate(start, end, t, curve);
        macro_steps.push(MacroStep {
            delay: per_step_delay,
            action: MacroActionKind::MoveTo(point),
        });
    }
    macro_steps.push(MacroStep {
        delay: Duration::ZERO,
        action: MacroActionKind::Up(button),
    });

    Macro {
        steps: macro_steps,
        repeat: false,
    }
}

/// Evaluates the path at `t` in `0.0..=1.0`.
fn interpolate(start: Point, end: Point, t: f32, curve: SlidingCurve) -> Point {
    match curve {
        SlidingCurve::Linear => lerp(start, end, t),
        SlidingCurve::Bezier { curviness } => {
            let control = control_point(start, end, curviness);
            quadratic_bezier(start, control, end, t)
        }
    }
}

fn lerp(start: Point, end: Point, t: f32) -> Point {
    Point {
        x: start.x + ((end.x - start.x) as f32 * t).round() as i32,
        y: start.y + ((end.y - start.y) as f32 * t).round() as i32,
    }
}

/// A control point offset perpendicular to the start-end line, scaled by `curviness` times the
/// line's length, kept in floating point so a zero curviness folds back to an *exact* midpoint
/// rather than one already rounded to an integer pixel. A zero-length line (start == end) has
/// no defined perpendicular, so it falls back to the midpoint (== start == end) instead of
/// dividing by zero.
fn control_point(start: Point, end: Point, curviness: f32) -> (f32, f32) {
    let dx = (end.x - start.x) as f32;
    let dy = (end.y - start.y) as f32;
    let length = (dx * dx + dy * dy).sqrt();
    let mid_x = (start.x + end.x) as f32 / 2.0;
    let mid_y = (start.y + end.y) as f32 / 2.0;
    if length == 0.0 {
        return (mid_x, mid_y);
    }
    // Perpendicular unit vector (rotate the direction vector 90 degrees), scaled by curviness
    // times the line length, offset from the midpoint.
    let (nx, ny) = (-dy / length, dx / length);
    let offset = curviness * length;
    (mid_x + nx * offset, mid_y + ny * offset)
}

fn quadratic_bezier(p0: Point, control: (f32, f32), p2: Point, t: f32) -> Point {
    let u = 1.0 - t;
    let x = u * u * p0.x as f32 + 2.0 * u * t * control.0 + t * t * p2.x as f32;
    let y = u * u * p0.y as f32 + 2.0 * u * t * control.1 + t * t * p2.y as f32;
    Point {
        x: x.round() as i32,
        y: y.round() as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(macro_: &Macro) -> Vec<MacroActionKind> {
        macro_.steps.iter().map(|s| s.action.clone()).collect()
    }

    #[test]
    fn structure_is_move_down_n_moves_up() {
        let macro_ = build_drag_macro(
            Point { x: 0, y: 0 },
            Point { x: 100, y: 0 },
            Duration::from_millis(100),
            4,
            SlidingCurve::Linear,
            MouseButton::Left,
        );
        assert_eq!(macro_.steps.len(), 4 + 3); // MoveTo(start) + Down + 4 moves + Up
        assert!(!macro_.repeat);
        assert_eq!(
            macro_.steps[0].action,
            MacroActionKind::MoveTo(Point { x: 0, y: 0 })
        );
        assert_eq!(
            macro_.steps[1].action,
            MacroActionKind::Down(MouseButton::Left)
        );
        assert_eq!(
            *macro_.steps.last().unwrap(),
            MacroStep {
                delay: Duration::ZERO,
                action: MacroActionKind::Up(MouseButton::Left)
            }
        );
    }

    #[test]
    fn linear_path_ends_exactly_at_the_target() {
        let macro_ = build_drag_macro(
            Point { x: 0, y: 0 },
            Point { x: 100, y: 200 },
            Duration::from_millis(100),
            10,
            SlidingCurve::Linear,
            MouseButton::Left,
        );
        let last_move = macro_.steps[macro_.steps.len() - 2].action.clone();
        assert_eq!(
            last_move,
            MacroActionKind::MoveTo(Point { x: 100, y: 200 }),
            "the final move must land exactly on the requested end point"
        );
    }

    #[test]
    fn delay_is_spread_evenly_across_the_moves() {
        let macro_ = build_drag_macro(
            Point { x: 0, y: 0 },
            Point { x: 10, y: 0 },
            Duration::from_millis(100),
            5,
            SlidingCurve::Linear,
            MouseButton::Left,
        );
        // steps[2..7] are the 5 MoveTo actions; each should carry 20ms.
        for step in &macro_.steps[2..7] {
            assert_eq!(step.delay, Duration::from_millis(20));
        }
    }

    #[test]
    fn zero_steps_degenerates_to_a_direct_press_and_release_without_panicking() {
        let macro_ = build_drag_macro(
            Point { x: 5, y: 5 },
            Point { x: 50, y: 60 },
            Duration::from_millis(100),
            0,
            SlidingCurve::Linear,
            MouseButton::Right,
        );
        assert_eq!(
            actions(&macro_),
            vec![
                MacroActionKind::MoveTo(Point { x: 5, y: 5 }),
                MacroActionKind::Down(MouseButton::Right),
                MacroActionKind::MoveTo(Point { x: 50, y: 60 }),
                MacroActionKind::Up(MouseButton::Right),
            ]
        );
    }

    #[test]
    fn a_steps_count_past_u32_range_does_not_panic() {
        // Before the `MAX_DRAG_STEPS` clamp, `steps as u32` would wrap this to 0 and the
        // subsequent `duration / steps as u32` would panic with a divide-by-zero.
        let steps = u32::MAX as usize + 1;
        let macro_ = build_drag_macro(
            Point { x: 0, y: 0 },
            Point { x: 10, y: 10 },
            Duration::from_millis(100),
            steps,
            SlidingCurve::Linear,
            MouseButton::Left,
        );
        assert_eq!(
            macro_.steps.len(),
            MAX_DRAG_STEPS + 3,
            "an oversized step count must clamp, not panic or allocate unbounded"
        );
    }

    #[test]
    fn a_zero_length_drag_does_not_divide_by_zero() {
        let macro_ = build_drag_macro(
            Point { x: 20, y: 20 },
            Point { x: 20, y: 20 },
            Duration::from_millis(50),
            3,
            SlidingCurve::Bezier { curviness: 0.5 },
            MouseButton::Left,
        );
        assert_eq!(macro_.steps.len(), 6);
        for step in &macro_.steps {
            if let MacroActionKind::MoveTo(point) = &step.action {
                assert_eq!(*point, Point { x: 20, y: 20 });
            }
        }
    }

    #[test]
    fn bezier_with_zero_curviness_stays_within_a_pixel_of_linear() {
        let start = Point { x: 0, y: 0 };
        let end = Point { x: 100, y: 50 };
        let linear = build_drag_macro(
            start,
            end,
            Duration::from_millis(100),
            8,
            SlidingCurve::Linear,
            MouseButton::Left,
        );
        let flat_bezier = build_drag_macro(
            start,
            end,
            Duration::from_millis(100),
            8,
            SlidingCurve::Bezier { curviness: 0.0 },
            MouseButton::Left,
        );
        for (a, b) in linear.steps.iter().zip(flat_bezier.steps.iter()) {
            if let (MacroActionKind::MoveTo(p1), MacroActionKind::MoveTo(p2)) =
                (&a.action, &b.action)
            {
                assert!(
                    (p1.x - p2.x).abs() <= 1 && (p1.y - p2.y).abs() <= 1,
                    "zero curviness should track the straight line closely: {p1:?} vs {p2:?}"
                );
            }
        }
    }

    #[test]
    fn bezier_with_nonzero_curviness_bows_away_from_the_line() {
        let start = Point { x: 0, y: 0 };
        let end = Point { x: 100, y: 0 };
        let curved = build_drag_macro(
            start,
            end,
            Duration::from_millis(100),
            8,
            SlidingCurve::Bezier { curviness: 0.3 },
            MouseButton::Left,
        );
        // The midpoint move (t=0.5, the 4th of 8 moves) should be off the y=0 line.
        let MacroActionKind::MoveTo(mid) = &curved.steps[5].action else {
            panic!("expected a move step")
        };
        assert_ne!(
            mid.y, 0,
            "curviness should bow the path off the straight line"
        );
    }
}
