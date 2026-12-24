//! Figures in device units, as SVG path data.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::fmt::Write;

use super::dc::{Matrix, Point, apply, number};

/// SVG path data and the box its points span.
#[derive(Clone, Default, Debug)]
pub(super) struct Path {
    data: String,
    bounds: Option<[f64; 4]>,
    has_position: bool,
    /// Points added, to tell a lone rectangle from anything else.
    corners: Vec<Point>,
}

impl Path {
    pub(super) fn data(&self) -> &str {
        &self.data
    }

    /// `[left, top, right, bottom]`, `None` when the path is empty or a
    /// point is not finite.
    pub(super) fn bounds(&self) -> Option<[f64; 4]> {
        self.bounds
            .filter(|bounds| bounds.iter().all(|value| value.is_finite()))
    }

    pub(super) fn has_position(&self) -> bool {
        self.has_position
    }

    fn point(&mut self, (x, y): Point) {
        let _ = write!(self.data, "{} {} ", number(x), number(y));
        // NaN would vanish in `min`/`max`; let it spoil the box instead.
        let (x, y) = if x.is_finite() && y.is_finite() {
            (x, y)
        } else {
            (f64::INFINITY, f64::INFINITY)
        };
        self.bounds = Some(match self.bounds {
            None => [x, y, x, y],
            Some([left, top, right, bottom]) => {
                [left.min(x), top.min(y), right.max(x), bottom.max(y)]
            }
        });
        if self.corners.len() <= 5 {
            self.corners.push((x, y));
        }
    }

    pub(super) fn move_to(&mut self, point: Point) {
        self.data.push('M');
        self.point(point);
        self.has_position = true;
    }

    pub(super) fn line_to(&mut self, point: Point) {
        self.data.push('L');
        self.point(point);
    }

    pub(super) fn curve_to(&mut self, points: [Point; 3]) {
        self.data.push('C');
        for point in points {
            self.point(point);
        }
        // A curve is never a rectangle.
        self.corners.resize(6, (0.0, 0.0));
    }

    pub(super) fn close(&mut self) {
        if self.has_position {
            self.data.push_str("Z ");
        }
    }

    pub(super) fn append(&mut self, other: &Self) {
        self.data.push_str(&other.data);
        self.has_position |= other.has_position;
        self.corners.extend(&other.corners);
        self.corners.truncate(6);
        self.bounds = match (self.bounds, other.bounds) {
            (Some(a), Some(b)) => Some([
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]),
            (a, b) => a.or(b),
        };
    }

    /// Lines, or curves of three points each, from the current position.
    pub(super) fn extend(&mut self, points: &[Point], curves: bool, matrix: &Matrix) {
        if curves {
            for chunk in points.as_chunks::<3>().0 {
                self.curve_to(chunk.map(|point| apply(matrix, point)));
            }
        } else {
            for &point in points {
                self.line_to(apply(matrix, point));
            }
        }
    }

    pub(super) fn polyline(&mut self, points: &[Point], curves: bool, matrix: &Matrix) {
        if let Some((&first, rest)) = points.split_first() {
            self.move_to(apply(matrix, first));
            self.extend(rest, curves, matrix);
        }
    }

    pub(super) fn polygon(&mut self, points: &[Point], matrix: &Matrix) {
        self.polyline(points, false, matrix);
        if !points.is_empty() {
            self.close();
        }
    }

    pub(super) fn rectangle((x0, y0): Point, (x1, y1): Point, matrix: &Matrix) -> Self {
        let mut path = Self::default();
        path.polygon(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], matrix);
        path
    }

    /// Device rectangles `[left, top, right, bottom]`.
    pub(super) fn rectangles(rects: &[[f64; 4]]) -> Self {
        let mut path = Self::default();
        for &[left, top, right, bottom] in rects {
            path.append(&Self::rectangle(
                (left, top),
                (right, bottom),
                &super::dc::IDENTITY,
            ));
        }
        path
    }

    /// Whether the path is one rectangle with upright edges, which its box
    /// then describes in full.
    pub(super) fn is_upright_rectangle(&self) -> bool {
        let points = match self.corners.as_slice() {
            [a, b, c, d] => [a, b, c, d],
            [a, b, c, d, e] if a == e => [a, b, c, d],
            _ => return false,
        };
        let upright = |a: &Point, b: &Point| a.0 == b.0 || a.1 == b.1;
        let crossing = |a: &Point, b: &Point| a.0 != b.0 && a.1 != b.1;
        (0..4).all(|at| upright(points[at], points[(at + 1) % 4]))
            && crossing(points[0], points[2])
            && crossing(points[1], points[3])
    }

    /// Part of the ellipse in the logical box `[left, top, right, bottom]`,
    /// from the angle `start` through `sweep` radians, y pointing down.
    fn arc(&mut self, bounds: [f64; 4], start: f64, sweep: f64, matrix: &Matrix) {
        let [left, top, right, bottom] = bounds;
        let center = ((left + right) / 2.0, (top + bottom) / 2.0);
        let radii = ((right - left) / 2.0, (bottom - top) / 2.0);
        let at = |cos: f64, sin: f64| {
            apply(matrix, (center.0 + radii.0 * cos, center.1 + radii.1 * sin))
        };
        let steps = (sweep.abs() / FRAC_PI_2).ceil().clamp(1.0, 4.0);
        let step = sweep / steps;
        let handle = 4.0 / 3.0 * (step / 4.0).tan();
        let first = at(start.cos(), start.sin());
        if self.has_position && !self.data.ends_with("Z ") {
            self.line_to(first);
        } else {
            self.move_to(first);
        }
        for index in 0..steps as usize {
            let (sin0, cos0) = (start + step * index as f64).sin_cos();
            let (sin1, cos1) = (start + step * (index + 1) as f64).sin_cos();
            self.curve_to([
                at(cos0 - handle * sin0, sin0 + handle * cos0),
                at(cos1 + handle * sin1, sin1 - handle * cos1),
                at(cos1, sin1),
            ]);
        }
    }

    pub(super) fn ellipse(bounds: [f64; 4], matrix: &Matrix) -> Self {
        let mut path = Self::default();
        path.arc(bounds, 0.0, TAU, matrix);
        path.close();
        path
    }

    pub(super) fn round_rectangle(bounds: [f64; 4], corner: Point, matrix: &Matrix) -> Self {
        let [left, top, right, bottom] = bounds;
        let width = corner.0.abs().min((right - left).abs());
        let height = corner.1.abs().min((bottom - top).abs());
        let mut path = Self::default();
        for (index, (x, y)) in [
            (left, top),
            (right - width, top),
            (right - width, bottom - height),
            (left, bottom - height),
        ]
        .into_iter()
        .enumerate()
        {
            path.arc(
                [x, y, x + width, y + height],
                FRAC_PI_2 * (index as f64 + 2.0),
                FRAC_PI_2,
                matrix,
            );
        }
        path.close();
        path
    }

    /// An arc, chord or pie of the ellipse in `bounds`, between the radials
    /// through two points.
    pub(super) fn ellipse_part(
        bounds: [f64; 4],
        from: Point,
        to: Point,
        clockwise: bool,
        closing: ArcClosing,
        matrix: &Matrix,
    ) -> Self {
        let [left, top, right, bottom] = bounds;
        let center = ((left + right) / 2.0, (top + bottom) / 2.0);
        let (rx, ry) = ((right - left) / 2.0, (bottom - top) / 2.0);
        let mut path = Self::default();
        if rx == 0.0 || ry == 0.0 {
            return path;
        }
        let angle = |point: Point| ((point.1 - center.1) / ry).atan2((point.0 - center.0) / rx);
        let start = angle(from);
        let mut sweep = angle(to) - start;
        if clockwise && sweep <= 0.0 {
            sweep += TAU;
        } else if !clockwise && sweep >= 0.0 {
            sweep -= TAU;
        }
        if closing == ArcClosing::Pie {
            path.move_to(apply(matrix, center));
        }
        path.arc(bounds, start, sweep, matrix);
        if closing != ArcClosing::Open {
            path.close();
        }
        path
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ArcClosing {
    Open,
    Chord,
    Pie,
}
