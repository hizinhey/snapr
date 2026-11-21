use crate::types::{Point, Rect, Rgba};

#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKind {
    Arrow { from: Point, to: Point },
    Rect(Rect),
    Ellipse(Rect),
    Pen(Vec<Point>),
    Highlight(Vec<Point>),
    Text { origin: Point, text: String, size: f32 },
    Blur(Rect),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub id: u64,
    pub kind: ShapeKind,
    pub color: Rgba,
    pub stroke: f32,
}

fn dist_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 { 0.0 } else { (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0) };
    let (cx, cy) = (a.x + t * dx, a.y + t * dy);
    ((p.x - cx).powi(2) + (p.y - cy).powi(2)).sqrt()
}

fn near_polyline(p: Point, pts: &[Point], tol: f32) -> bool {
    match pts {
        [] => false,
        [a] => dist_to_segment(p, *a, *a) <= tol,
        _ => pts.windows(2).any(|w| dist_to_segment(p, w[0], w[1]) <= tol),
    }
}

fn contains(r: Rect, p: Point) -> bool {
    p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h
}

fn grow(r: Rect, d: f32) -> Rect {
    Rect { x: r.x - d, y: r.y - d, w: r.w + 2.0 * d, h: r.h + 2.0 * d }
}

fn pts_bounds(pts: &[Point]) -> Rect {
    let Some(first) = pts.first() else {
        return Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
    };
    pts.iter().fold(Rect { x: first.x, y: first.y, w: 0.0, h: 0.0 }, |r, q| {
        let x0 = r.x.min(q.x);
        let y0 = r.y.min(q.y);
        let x1 = (r.x + r.w).max(q.x);
        let y1 = (r.y + r.h).max(q.y);
        Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
    })
}

impl Shape {
    pub fn bounds(&self) -> Rect {
        match &self.kind {
            ShapeKind::Arrow { from, to } => Rect::from_points(*from, *to),
            ShapeKind::Rect(r) | ShapeKind::Ellipse(r) | ShapeKind::Blur(r) => *r,
            ShapeKind::Pen(pts) | ShapeKind::Highlight(pts) => pts_bounds(pts),
            ShapeKind::Text { origin, text, size } => {
                // Approximation until real glyph metrics are available.
                let (n, widest) = text
                    .split('\n')
                    .fold((0usize, 0usize), |(n, w), l| (n + 1, w.max(l.chars().count())));
                Rect {
                    x: origin.x,
                    y: origin.y,
                    w: widest as f32 * size * 0.6,
                    h: n as f32 * size * 1.2,
                }
            }
        }
    }

    pub fn hit(&self, p: Point) -> bool {
        let tol = self.stroke / 2.0 + 4.0;
        match &self.kind {
            ShapeKind::Arrow { from, to } => dist_to_segment(p, *from, *to) <= tol,
            ShapeKind::Rect(r) => contains(grow(*r, tol), p) && !contains(grow(*r, -tol), p),
            ShapeKind::Ellipse(r) => {
                let (a, b) = (r.w / 2.0, r.h / 2.0);
                if a <= 0.0 || b <= 0.0 {
                    return contains(grow(*r, tol), p);
                }
                let (cx, cy) = (r.x + a, r.y + b);
                let d = (((p.x - cx) / a).powi(2) + ((p.y - cy) / b).powi(2)).sqrt();
                (d - 1.0).abs() * a.min(b) <= tol
            }
            ShapeKind::Blur(r) => contains(grow(*r, tol), p),
            ShapeKind::Pen(pts) | ShapeKind::Highlight(pts) => near_polyline(p, pts, tol),
            ShapeKind::Text { .. } => contains(self.bounds(), p),
        }
    }

    pub(crate) fn translate(&mut self, dx: f32, dy: f32) {
        let mv = |q: &mut Point| {
            q.x += dx;
            q.y += dy;
        };
        match &mut self.kind {
            ShapeKind::Arrow { from, to } => {
                mv(from);
                mv(to);
            }
            ShapeKind::Rect(r) | ShapeKind::Ellipse(r) | ShapeKind::Blur(r) => {
                r.x += dx;
                r.y += dy;
            }
            ShapeKind::Pen(pts) | ShapeKind::Highlight(pts) => pts.iter_mut().for_each(mv),
            ShapeKind::Text { origin, .. } => mv(origin),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    #[test]
    fn hit_test_arrow_near_line_true_far_false() {
        let s = Shape {
            id: 1,
            kind: ShapeKind::Arrow { from: p(0.0, 0.0), to: p(100.0, 0.0) },
            color: Rgba(255, 0, 0, 255),
            stroke: 4.0,
        };
        assert!(s.hit(p(50.0, 3.0)));
        assert!(!s.hit(p(50.0, 20.0)));
        assert!(!s.hit(p(150.0, 0.0)));
    }

    #[test]
    fn hit_test_rect_outline_not_interior_but_blur_interior() {
        let r = Rect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };
        let rect = Shape { id: 1, kind: ShapeKind::Rect(r), color: Rgba(0, 0, 0, 255), stroke: 2.0 };
        assert!(rect.hit(p(0.0, 50.0)));
        assert!(!rect.hit(p(50.0, 50.0)));
        let blur = Shape { id: 2, kind: ShapeKind::Blur(r), color: Rgba(0, 0, 0, 255), stroke: 2.0 };
        assert!(blur.hit(p(50.0, 50.0)));
        assert!(!blur.hit(p(200.0, 50.0)));
    }

    #[test]
    fn text_bounds_approximation() {
        let s = Shape {
            id: 1,
            kind: ShapeKind::Text { origin: p(10.0, 20.0), text: "ab\ncde".into(), size: 10.0 },
            color: Rgba(0, 0, 0, 255),
            stroke: 3.0,
        };
        let b = s.bounds();
        assert_eq!((b.x, b.y), (10.0, 20.0));
        assert!((b.w - 18.0).abs() < 1e-4);
        assert!((b.h - 24.0).abs() < 1e-4);
        assert!(s.hit(p(15.0, 30.0)));
    }
}
