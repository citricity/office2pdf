//! How a gradient lies on a shape that is turned or flipped.
//!
//! Read off a Windows PowerPoint export of every flip, with and without a
//! turn: a gradient that goes with its shape is mirrored by a flip; one that
//! does not (`rotWithShape="0"`) keeps its direction on the page and runs over
//! the page's box round the turned shape. A pattern keeps to the page always.

use super::compound_line::outline;
use crate::ir::{
    FixedElement, FixedElementKind, GradientFill, GradientPath, GradientPathShape, ShapeKind,
    Subpath,
};

/// A filled shape as its `a:xfrm` places it; the size in any unit.
pub(super) struct PlacedFill {
    pub(super) size: (f64, f64),
    pub(super) rotation_deg: f64,
    pub(super) flip_h: bool,
    pub(super) flip_v: bool,
    /// The page's box round the turned outline ([`turned_box`]), where that is
    /// not a rectangle.
    pub(super) page_box: Option<[f64; 4]>,
}

/// An outline in shares of its box, turned about the middle of that box, and
/// the left, top, right and bottom of what comes out, from that middle.
pub(super) fn turned_box(
    subpaths: &mut [Subpath],
    (width, height): (f64, f64),
    rotation_deg: f64,
) -> Option<[f64; 4]> {
    let (sin, cos) = rotation_deg.to_radians().sin_cos();
    let mut edges: [f64; 4] = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for (x, y) in subpaths.iter_mut().flat_map(|path| &mut path.vertices) {
        let (dx, dy) = ((*x - 0.5) * width, (*y - 0.5) * height);
        (*x, *y) = (dx * cos - dy * sin, dx * sin + dy * cos);
        edges = [
            edges[0].min(*x),
            edges[1].min(*y),
            edges[2].max(*x),
            edges[3].max(*y),
        ];
    }
    let [left, top, right, bottom] = edges;
    (edges.iter().all(|edge| edge.is_finite()) && right >= left && (right > left || bottom > top))
        .then_some(edges)
}

impl PlacedFill {
    /// The gradient as it lies on the shape before the shape is turned. On a
    /// line it is measured over the box of the turned line instead.
    pub(super) fn lay_out(&self, gradient: GradientFill, is_line: bool) -> GradientFill {
        if gradient.axis.keeps_to_page {
            return self.kept_to_page(gradient, is_line);
        }
        let mut gradient: GradientFill = gradient.laid_out(self.size.0, self.size.1);
        if let Some(path) = &mut gradient.path {
            path.focus = self.mirrored(path.focus);
            path.bounds = self.mirrored(path.bounds);
        }
        if self.flip_h {
            gradient.angle = 180.0 - gradient.angle;
        }
        if self.flip_v {
            gradient.angle = -gradient.angle;
        }
        if self.flip_h || self.flip_v {
            gradient.angle = gradient.angle.rem_euclid(360.0);
        }
        gradient
    }

    fn mirrored(&self, [left, top, right, bottom]: [f64; 4]) -> [f64; 4] {
        let (left, right) = if self.flip_h {
            (1.0 - right, 1.0 - left)
        } else {
            (left, right)
        };
        let (top, bottom) = if self.flip_v {
            (1.0 - bottom, 1.0 - top)
        } else {
            (top, bottom)
        };
        [left, top, right, bottom]
    }

    fn kept_to_page(&self, gradient: GradientFill, is_line: bool) -> GradientFill {
        let (width, height) = self.size;
        let (sin, cos) = self.rotation_deg.to_radians().sin_cos();
        let half: (f64, f64) = (
            (width * cos.abs() + height * sin.abs()) / 2.0,
            (width * sin.abs() + height * cos.abs()) / 2.0,
        );
        let [left, top, right, bottom] =
            self.page_box.unwrap_or([-half.0, -half.1, half.0, half.1]);
        let page: (f64, f64) = (right - left, bottom - top);
        // From the shape's middle to that of the box.
        let shift: (f64, f64) = ((left + right) / 2.0, (top + bottom) / 2.0);
        let is_turned: bool = self.rotation_deg.rem_euclid(360.0) != 0.0;
        if !is_turned || !(width > 0.0 || height > 0.0) && !is_line {
            return gradient.laid_out(width, height);
        }
        let mut gradient: GradientFill = gradient.laid_out(page.0, page.1);
        if let Some(path) = &mut gradient.path {
            if !(width > 0.0 && height > 0.0) {
                return gradient;
            }
            let shift: (f64, f64) = (
                (shift.0 * cos + shift.1 * sin) / width,
                (shift.1 * cos - shift.0 * sin) / height,
            );
            turn_path(path, (width, height), page, shift, self.rotation_deg);
            return gradient;
        }
        let reach = |(width, height): (f64, f64), degrees: f64| -> f64 {
            let (sin, cos) = degrees.to_radians().sin_cos();
            (width * cos).abs() + (height * sin).abs()
        };
        let on_page: f64 = reach(page, gradient.angle);
        let (down, across) = gradient.angle.to_radians().sin_cos();
        let before: f64 = shift.0 * across + shift.1 * down;
        gradient.angle = (gradient.angle - self.rotation_deg).rem_euclid(360.0);
        if !is_line && on_page > 0.0 {
            let share: f64 = reach((width, height), gradient.angle) / on_page;
            let (from, to) = gradient.window.unwrap_or((0.0, 1.0));
            let middle: f64 = 0.5 - before / on_page;
            let at = |part: f64| from + (to - from) * part;
            gradient.window = Some((at(middle - share / 2.0), at(middle + share / 2.0)));
        }
        gradient
    }
}

/// Fit a gradient that spreads from a focus to the page's box round the shape.
/// A circle does so at any angle, a rectangle only at right angles: at others
/// it turns with the shape.
fn turn_path(
    path: &mut GradientPath,
    size: (f64, f64),
    page: (f64, f64),
    shift: (f64, f64),
    degrees: f64,
) {
    if path.shape == GradientPathShape::Circle {
        let (x, y) = (page.0 / size.0 / 2.0, page.1 / size.1 / 2.0);
        let (middle_x, middle_y) = (0.5 + shift.0, 0.5 + shift.1);
        path.bounds = [middle_x - x, middle_y - y, middle_x + x, middle_y + y];
        return;
    }
    let quarters: f64 = degrees.rem_euclid(360.0) / 90.0;
    if quarters.fract() != 0.0 {
        return;
    }
    for _ in 0..quarters as usize {
        // What lies on the page's left lies on the bottom of a shape turned
        // clockwise by a quarter.
        for edges in [&mut path.focus, &mut path.bounds] {
            let [left, top, right, bottom] = *edges;
            *edges = [top, 1.0 - right, bottom, 1.0 - left];
        }
    }
}

/// Turn the outline of every shape with a pattern rather than the shape, whose
/// pattern would turn with it.
pub(super) fn keep_patterns_upright(elements: &mut [FixedElement]) {
    for element in elements {
        let (width, height) = (element.width, element.height);
        let FixedElementKind::Shape(shape) = &mut element.kind else {
            continue;
        };
        let turn: f64 = shape.rotation_deg.unwrap_or(0.0);
        let Some(pattern) = shape.pattern_fill.as_mut() else {
            continue;
        };
        if pattern.page_origin.is_none() || turn.rem_euclid(360.0) == 0.0 || !turn.is_finite() {
            continue;
        }
        let Some(mut paths) = outline(&shape.kind, width, height) else {
            continue;
        };
        let (sin, cos) = turn.to_radians().sin_cos();
        let (middle_x, middle_y) = (width / 2.0, height / 2.0);
        // From the middle, which stays where it is.
        let (mut half_width, mut half_height): (f64, f64) = (0.0, 0.0);
        for (x, y) in paths.iter_mut().flat_map(|path| &mut path.vertices) {
            let (dx, dy) = (*x - middle_x, *y - middle_y);
            (*x, *y) = (dx * cos - dy * sin, dx * sin + dy * cos);
            half_width = half_width.max(x.abs());
            half_height = half_height.max(y.abs());
        }
        if !(half_width > 0.0 && half_height > 0.0 && half_width < 1e6 && half_height < 1e6) {
            continue;
        }
        let share = |along: f64, half: f64| (along + half) / (2.0 * half);
        let subpaths: Vec<Subpath> = paths
            .into_iter()
            .map(|path| Subpath {
                vertices: path
                    .vertices
                    .iter()
                    .map(|(x, y)| (share(*x, half_width), share(*y, half_height)))
                    .collect(),
                closed: path.closed,
            })
            .collect();
        element.x += middle_x - half_width;
        element.y += middle_y - half_height;
        (element.width, element.height) = (2.0 * half_width, 2.0 * half_height);
        pattern.page_origin = Some((element.x, element.y));
        shape.kind = ShapeKind::Path { subpaths };
        shape.rotation_deg = None;
    }
}

#[cfg(test)]
#[path = "pptx_turned_fill_tests.rs"]
mod tests;
