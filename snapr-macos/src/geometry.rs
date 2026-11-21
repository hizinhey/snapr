//! Pure coordinate helpers for capture and the selection overlay. No AppKit here.
//!
//! Coordinate systems:
//! - AppKit global: points, origin at the bottom-left of the PRIMARY screen, y up. Other
//!   displays may sit at negative x/y.
//! - Display-local: points, origin at the top-left of one display, y down (matches the
//!   captured image and the flipped overlay view).

use snapr_core::{Point, Rect};

/// Converts a rect in AppKit global coordinates into display-local top-left-origin points.
pub fn global_to_display_local(global: Rect, display_frame: Rect) -> Rect {
    Rect {
        x: global.x - display_frame.x,
        y: (display_frame.y + display_frame.h) - (global.y + global.h),
        w: global.w,
        h: global.h,
    }
}

/// Inverse of [`global_to_display_local`].
pub fn display_local_to_global(local: Rect, display_frame: Rect) -> Rect {
    Rect {
        x: local.x + display_frame.x,
        y: (display_frame.y + display_frame.h) - (local.y + local.h),
        w: local.w,
        h: local.h,
    }
}

/// A usable pixels-per-point factor: non-finite or non-positive scales fall back to 1.
fn sane_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// Snaps a rect (points) to the integer pixel grid at `scale` pixels per point: each edge
/// is rounded to a whole pixel, so `w * scale` and `h * scale` are whole numbers. Reverse
/// or zero-size input yields a normalised, non-negative size instead of panicking.
pub fn snap_to_pixels(rect: Rect, scale: f32) -> Rect {
    let s = sane_scale(scale);
    let snap = |v: f32| {
        if v.is_finite() {
            (v * s).round() / s
        } else {
            0.0
        }
    };
    let (x0, x1) = (snap(rect.x), snap(rect.x + rect.w));
    let (y0, y1) = (snap(rect.y), snap(rect.y + rect.h));
    Rect {
        x: x0.min(x1),
        y: y0.min(y1),
        w: (x1 - x0).abs(),
        h: (y1 - y0).abs(),
    }
}

/// Whether `p` (AppKit global, y up) is on the display whose frame is `frame`, with
/// `NSMouseInRect` semantics for an unflipped rect: left and TOP edges inclusive, right and
/// bottom exclusive. `NSEvent.mouseLocation` reports `y == maxY` on a display's top pixel
/// row, so a half-open `[minY, maxY)` test would miss it and pick the wrong display.
pub fn point_in_screen(p: Point, frame: Rect) -> bool {
    p.x >= frame.x && p.x < frame.x + frame.w && p.y > frame.y && p.y <= frame.y + frame.h
}

/// `"W × H"` of a rect given in points, expressed in pixels.
pub fn selection_label(rect_points: Rect, scale: f32) -> String {
    let s = sane_scale(scale);
    let px = |v: f32| (v.abs() * s).round().max(0.0) as u32;
    format!("{} × {}", px(rect_points.w), px(rect_points.h))
}

/// Gap between the cursor and the size label, in points.
const LABEL_OFFSET: f32 = 12.0;

/// Top-left of a `label_w × label_h` label placed near `cursor` (display-local points):
/// below-right of the cursor, flipped to the other side when it would leave the display,
/// and always kept inside `bounds_w × bounds_h`.
pub fn label_origin(
    cursor: Point,
    label_w: f32,
    label_h: f32,
    bounds_w: f32,
    bounds_h: f32,
) -> Point {
    let place = |c: f32, size: f32, bound: f32| {
        let mut v = c + LABEL_OFFSET;
        if v + size > bound {
            v = c - LABEL_OFFSET - size;
        }
        v.min(bound - size).max(0.0)
    };
    Point {
        x: place(cursor.x, label_w, bounds_w),
        y: place(cursor.y, label_h, bounds_h),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    fn pt(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    fn round_trip(global: Rect, display: Rect) {
        let back = display_local_to_global(global_to_display_local(global, display), display);
        assert_eq!(back, global, "display {display:?}");
    }

    #[test]
    fn primary_display_at_origin_flips_y() {
        let display = r(0.0, 0.0, 1440.0, 900.0);
        // 100x50 rect whose bottom edge is 800 pt above the screen bottom -> 50 pt from top.
        let g = r(10.0, 800.0, 100.0, 50.0);
        assert_eq!(
            global_to_display_local(g, display),
            r(10.0, 50.0, 100.0, 50.0)
        );
        round_trip(g, display);
    }

    #[test]
    fn display_left_of_primary_at_negative_x() {
        let display = r(-1920.0, 0.0, 1920.0, 1080.0);
        let g = r(-1900.0, 1000.0, 200.0, 60.0);
        assert_eq!(
            global_to_display_local(g, display),
            r(20.0, 20.0, 200.0, 60.0)
        );
        round_trip(g, display);
    }

    #[test]
    fn display_above_primary_positive_y() {
        let display = r(0.0, 900.0, 2560.0, 1440.0);
        let g = r(100.0, 2240.0, 300.0, 100.0);
        // top of display = 2340; top of rect = 2340 -> local y 0.
        assert_eq!(
            global_to_display_local(g, display),
            r(100.0, 0.0, 300.0, 100.0)
        );
        round_trip(g, display);
    }

    #[test]
    fn display_below_primary_negative_y() {
        let display = r(200.0, -1080.0, 1920.0, 1080.0);
        let g = r(300.0, -500.0, 50.0, 40.0);
        // top of display = 0; top of rect = -460 -> local y 460.
        assert_eq!(
            global_to_display_local(g, display),
            r(100.0, 460.0, 50.0, 40.0)
        );
        round_trip(g, display);
    }

    #[test]
    fn snap_at_scale_2_rounds_edges_to_half_points() {
        let s = snap_to_pixels(r(10.3, 20.6, 100.2, 50.1), 2.0);
        // edges in px: 20.6->21, 41.2->41, 221->221, 141.4->141
        assert_eq!(s, r(10.5, 20.5, 100.0, 50.0));
        // editor rect in points equals document pixel size / scale exactly
        assert_eq!(s.w * 2.0, (s.w * 2.0).round());
        assert_eq!(s.h * 2.0, (s.h * 2.0).round());
    }

    #[test]
    fn snap_leaves_aligned_rect_unchanged() {
        let a = r(10.5, 20.0, 99.5, 0.5);
        assert_eq!(snap_to_pixels(a, 2.0), a);
        let b = r(3.0, 4.0, 5.0, 6.0);
        assert_eq!(snap_to_pixels(b, 1.0), b);
    }

    #[test]
    fn snap_never_negative_or_nan_for_reverse_or_zero_input() {
        for rect in [
            r(10.0, 10.0, -5.0, -3.0),
            r(4.0, 4.0, 0.0, 0.0),
            r(0.0, 0.0, 0.1, 0.1),
        ] {
            for scale in [1.0, 2.0, 0.0] {
                let s = snap_to_pixels(rect, scale);
                for v in [s.x, s.y, s.w, s.h] {
                    assert!(v.is_finite(), "{rect:?} @ {scale} -> {s:?}");
                }
                assert!(s.w >= 0.0 && s.h >= 0.0, "{rect:?} @ {scale} -> {s:?}");
            }
        }
    }

    #[test]
    fn label_is_in_pixels() {
        assert_eq!(selection_label(r(0.0, 0.0, 160.0, 120.0), 2.0), "320 × 240");
        assert_eq!(selection_label(r(5.0, 5.0, 320.0, 240.0), 1.0), "320 × 240");
        assert_eq!(selection_label(r(0.0, 0.0, 10.5, 0.5), 2.0), "21 × 1");
    }

    #[test]
    fn point_in_screen_top_edge_is_inside() {
        let f = r(0.0, 0.0, 1440.0, 900.0);
        // NSEvent.mouseLocation reports y == maxY on the top pixel row.
        assert!(point_in_screen(pt(100.0, 900.0), f));
        assert!(point_in_screen(pt(100.0, 450.0), f));
    }

    #[test]
    fn point_in_screen_bottom_edge_is_outside() {
        let f = r(0.0, 0.0, 1440.0, 900.0);
        assert!(!point_in_screen(pt(100.0, 0.0), f));
        assert!(point_in_screen(pt(100.0, 0.5), f));
    }

    #[test]
    fn point_in_screen_left_inside_right_outside() {
        let f = r(-1920.0, 0.0, 1920.0, 1080.0);
        assert!(point_in_screen(pt(-1920.0, 500.0), f));
        assert!(!point_in_screen(pt(0.0, 500.0), f));
        assert!(!point_in_screen(pt(-1921.0, 500.0), f));
    }

    #[test]
    fn shared_horizontal_boundary_belongs_to_exactly_one_display() {
        let primary = r(0.0, 0.0, 1440.0, 900.0);
        let above = r(0.0, 900.0, 2560.0, 1440.0);
        for p in [pt(100.0, 900.0), pt(0.0, 900.0), pt(1000.0, 900.0)] {
            let hits = [primary, above].iter().filter(|f| point_in_screen(p, **f)).count();
            assert_eq!(hits, 1, "{p:?}");
        }
        // The top row of the upper (secondary) display belongs to it.
        assert!(point_in_screen(pt(100.0, 2340.0), above));
        assert!(!point_in_screen(pt(100.0, 2340.0), primary));
    }

    #[test]
    fn label_sits_below_right_of_cursor() {
        assert_eq!(
            label_origin(pt(100.0, 100.0), 60.0, 20.0, 1000.0, 800.0),
            pt(112.0, 112.0)
        );
    }

    #[test]
    fn label_flips_near_bottom_right_and_stays_on_screen() {
        assert_eq!(
            label_origin(pt(990.0, 795.0), 60.0, 20.0, 1000.0, 800.0),
            pt(918.0, 763.0)
        );
        // Display smaller than the label: pinned at the origin, never negative.
        assert_eq!(
            label_origin(pt(5.0, 5.0), 60.0, 20.0, 40.0, 10.0),
            pt(0.0, 0.0)
        );
    }
}
