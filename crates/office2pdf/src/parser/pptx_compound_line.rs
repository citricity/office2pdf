//! Compound lines (`a:ln/@cmpd`): one line drawn as two or three strokes.
//!
//! PowerPoint's PDF fills the strokes as one area. How they share the width
//! was read off a Windows export of all four kinds on lines, rectangles,
//! stars, arcs and flipped shapes: the first stroke lies on the left of the
//! path's direction, which is the outside of the presets, and a mirrored shape
//! mirrors its strokes too.

use quick_xml::events::BytesStart;

use super::super::xml_util::get_attr_str;
use crate::ir::{
    ArrowHead, BorderLineStyle, BorderSide, FixedElement, FixedElementKind, ImageOutlineGeometry,
    LineJoin, Shape, ShapeKind, Subpath,
};

type Point = (f64, f64);

/// What `a:ln/@cmpd` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompoundLine {
    Single,
    Double,
    ThickThin,
    ThinThick,
    Triple,
}

/// What an `a:ln` states of its `cmpd`.
pub(super) fn compound_line(line: &BytesStart<'_>) -> Option<CompoundLine> {
    match get_attr_str(line, b"cmpd")?.as_str() {
        "sng" => Some(CompoundLine::Single),
        "dbl" => Some(CompoundLine::Double),
        "thickThin" => Some(CompoundLine::ThickThin),
        "thinThick" => Some(CompoundLine::ThinThick),
        "tri" => Some(CompoundLine::Triple),
        _ => None,
    }
}

impl CompoundLine {
    /// Where each stroke starts and ends, as shares of the line's width from
    /// its left side.
    fn strokes(self) -> &'static [(f64, f64)] {
        const SIXTH: f64 = 1.0 / 6.0;
        const THIRD: f64 = 1.0 / 3.0;
        match self {
            Self::Single => &[(0.0, 1.0)],
            Self::Double => &[(0.0, THIRD), (2.0 * THIRD, 1.0)],
            Self::ThickThin => &[(0.0, 0.6), (0.8, 1.0)],
            Self::ThinThick => &[(0.0, 0.2), (0.4, 1.0)],
            Self::Triple => &[(0.0, SIXTH), (THIRD, 2.0 * THIRD), (5.0 * SIXTH, 1.0)],
        }
    }
}

/// Longest mitre, in half line widths, before the corner is cut off.
const MITRE_LIMIT: f64 = 8.0;
/// The turn a rounded corner may take in one straight step.
const ARC_STEP_DEG: f64 = 10.0;
/// Turns below this belong to a curve, which has no corner to finish.
const SMOOTH_TURN_DEG: f64 = 20.0;
/// Samples round an ellipse and round a quarter of a rounded corner.
const ELLIPSE_SAMPLES: usize = 96;
const CORNER_SAMPLES: usize = 16;
/// Outlines with more vertices than this keep a single line.
const MAX_VERTICES: usize = 20_000;

/// Replace the outline of every shape in `elements` by its strokes. `mirrored`
/// says the shape is flipped one way and not the other.
///
/// Dashed lines and lines with ends keep a single stroke, as do outlines too
/// long to follow.
pub(super) fn split_compound_lines(
    elements: Vec<FixedElement>,
    compound: CompoundLine,
    mirrored: bool,
) -> Vec<FixedElement> {
    if compound == CompoundLine::Single {
        return elements;
    }
    let mut split: Vec<FixedElement> = Vec::with_capacity(elements.len() * 2);
    for mut element in elements {
        if let Some(strokes) = strokes_round_picture(&element, compound, mirrored) {
            if let FixedElementKind::Image(image) = &mut element.kind {
                (image.stroke, image.stroke_outline) = (None, None);
            }
            split.extend([element, strokes]);
            continue;
        }
        let strokes: Option<FixedElement> = strokes_of(&element, compound, mirrored, false);
        if let (Some(strokes), FixedElementKind::Shape(shape)) = (strokes, &mut element.kind) {
            let is_filled: bool = shape.fill.is_some()
                || shape.gradient_fill.is_some()
                || shape.pattern_fill.is_some();
            if is_filled {
                if let Some(stroke) = &mut shape.stroke {
                    (stroke.style, stroke.width) = (BorderLineStyle::None, 0.0);
                }
                shape.stroke_gradient = None;
                split.push(element);
            }
            split.push(strokes);
        } else {
            split.push(element);
        }
    }
    split
}

/// The strokes of a picture's line, which lies outside its edge.
fn strokes_round_picture(
    element: &FixedElement,
    compound: CompoundLine,
    mirrored: bool,
) -> Option<FixedElement> {
    let FixedElementKind::Image(image) = &element.kind else {
        return None;
    };
    let line = image.stroke_outline.as_ref()?;
    let outline = FixedElement {
        kind: FixedElementKind::Shape(Shape {
            kind: match &line.geometry {
                ImageOutlineGeometry::Rectangle => ShapeKind::Rectangle,
                ImageOutlineGeometry::Ellipse => ShapeKind::Ellipse,
                ImageOutlineGeometry::RoundedRectangle { radius_fraction } => {
                    ShapeKind::RoundedRectangle {
                        radius_fraction: *radius_fraction,
                    }
                }
                // The picture is mirrored as it is drawn, its outline with it.
                ImageOutlineGeometry::Path { subpaths } => ShapeKind::Path {
                    subpaths: subpaths
                        .iter()
                        .map(|path| Subpath {
                            vertices: path
                                .vertices
                                .iter()
                                .map(|&(x, y)| {
                                    (
                                        if image.flip_h { 1.0 - x } else { x },
                                        if image.flip_v { 1.0 - y } else { y },
                                    )
                                })
                                .collect(),
                            ..path.clone()
                        })
                        .collect(),
                },
            },
            fill: None,
            gradient_fill: None,
            pattern_fill: None,
            stroke: image.stroke.clone(),
            rotation_deg: image.rotation_deg,
            opacity: None,
            stroke_opacity: line.opacity,
            stroke_gradient: None,
            shadow: None,
        }),
        ..*element
    };
    strokes_of(&outline, compound, mirrored, line.is_outside)
}

fn strokes_of(
    element: &FixedElement,
    compound: CompoundLine,
    mirrored: bool,
    is_outside: bool,
) -> Option<FixedElement> {
    let FixedElementKind::Shape(shape) = &element.kind else {
        return None;
    };
    let stroke: &BorderSide = shape.stroke.as_ref()?;
    let (width, height) = (element.width, element.height);
    let is_plain: bool = stroke.style == BorderLineStyle::Solid
        && stroke.width > 0.0
        && [width, height, stroke.width]
            .iter()
            .all(|size| size.is_finite() && *size < 1e6);
    if !is_plain {
        return None;
    }
    let paths: Vec<Subpath> = outline(&shape.kind, width, height)?;
    if paths.iter().map(|path| path.vertices.len()).sum::<usize>() > MAX_VERTICES {
        return None;
    }
    let half: f64 = stroke.width / 2.0;
    // How far the line reaches to the left of the path.
    let reach: f64 = if is_outside { stroke.width } else { half };
    // Shapes the same both ways round are not mirrored point by point.
    let is_symmetric: bool = matches!(
        shape.kind,
        ShapeKind::Rectangle | ShapeKind::Ellipse | ShapeKind::RoundedRectangle { .. }
    );
    let side: f64 = if mirrored && !is_symmetric { -1.0 } else { 1.0 };
    let mut rings: Vec<Vec<Point>> = Vec::new();
    for path in &paths {
        let points: Vec<Point> = distinct(&path.vertices, path.closed);
        if points.len() < 2 {
            continue;
        }
        let closed: bool = path.closed && points.len() > 2;
        for (from, to) in compound.strokes() {
            let edge = |share: f64| {
                let distance: f64 = side * (reach - share * stroke.width);
                offset(&points, closed, distance, stroke.join, half)
            };
            let (outer, mut inner) = (edge(*from), edge(*to));
            if closed {
                rings.push(outer);
                rings.push(inner);
            } else {
                inner.reverse();
                rings.push(outer.into_iter().chain(inner).collect());
            }
        }
    }
    let vertices = || rings.iter().flatten();
    // A box round the strokes, about the shape's own middle, which it turns on.
    let (middle_x, middle_y) = (width / 2.0, height / 2.0);
    let half_width: f64 = vertices().fold(0.0, |most: f64, (x, _)| most.max((x - middle_x).abs()));
    let half_height: f64 = vertices().fold(0.0, |most: f64, (_, y)| most.max((y - middle_y).abs()));
    if !(half_width > 0.0 && half_height > 0.0 && half_width < 1e6 && half_height < 1e6) {
        return None;
    }
    let subpaths: Vec<Subpath> = rings
        .iter()
        .map(|ring| {
            Subpath::closed_outline(
                ring.iter()
                    .map(|(x, y)| {
                        (
                            (x - middle_x + half_width) / (2.0 * half_width),
                            (y - middle_y + half_height) / (2.0 * half_height),
                        )
                    })
                    .collect(),
            )
        })
        .collect();
    let is_filled: bool =
        shape.fill.is_some() || shape.gradient_fill.is_some() || shape.pattern_fill.is_some();
    Some(FixedElement {
        x: element.x + middle_x - half_width,
        y: element.y + middle_y - half_height,
        width: 2.0 * half_width,
        height: 2.0 * half_height,
        kind: FixedElementKind::Shape(Shape {
            kind: ShapeKind::Path { subpaths },
            fill: Some(stroke.color),
            gradient_fill: shape.stroke_gradient.as_deref().cloned(),
            pattern_fill: None,
            stroke: Some(BorderSide {
                width: 0.0,
                style: BorderLineStyle::None,
                ..stroke.clone()
            }),
            rotation_deg: shape.rotation_deg,
            opacity: shape.stroke_opacity,
            stroke_opacity: None,
            stroke_gradient: None,
            shadow: shape.shadow.clone().filter(|_| !is_filled),
        }),
    })
}

/// The path a shape's line follows, in points; `None` for one with line ends.
pub(super) fn outline(kind: &ShapeKind, width: f64, height: f64) -> Option<Vec<Subpath>> {
    let scaled = |vertices: &[Point]| -> Vec<Point> {
        vertices
            .iter()
            .map(|(x, y)| (x * width, y * height))
            .collect()
    };
    let no_ends =
        |head: &ArrowHead, tail: &ArrowHead| (*head, *tail) == (ArrowHead::None, ArrowHead::None);
    Some(match kind {
        ShapeKind::Rectangle => vec![Subpath::closed_outline(vec![
            (0.0, 0.0),
            (width, 0.0),
            (width, height),
            (0.0, height),
        ])],
        ShapeKind::Ellipse => vec![Subpath::closed_outline(
            (0..ELLIPSE_SAMPLES)
                .map(|step| {
                    let angle: f64 = std::f64::consts::TAU * step as f64 / ELLIPSE_SAMPLES as f64;
                    (
                        width / 2.0 * (1.0 + angle.cos()),
                        height / 2.0 * (1.0 + angle.sin()),
                    )
                })
                .collect(),
        )],
        ShapeKind::RoundedRectangle { radius_fraction } => {
            let radius: f64 = radius_fraction.clamp(0.0, 0.5) * width.min(height);
            let corners: [(Point, f64); 4] = [
                ((radius, radius), 180.0),
                ((width - radius, radius), 270.0),
                ((width - radius, height - radius), 0.0),
                ((radius, height - radius), 90.0),
            ];
            let round = |((x, y), start): &(Point, f64)| -> Vec<Point> {
                let (x, y, start) = (*x, *y, *start);
                (0..=CORNER_SAMPLES)
                    .map(|step| {
                        let share: f64 = step as f64 / CORNER_SAMPLES as f64;
                        let angle: f64 = (start + 90.0 * share).to_radians();
                        (x + radius * angle.cos(), y + radius * angle.sin())
                    })
                    .collect()
            };
            vec![Subpath::closed_outline(
                corners.iter().flat_map(round).collect(),
            )]
        }
        ShapeKind::Line {
            x1,
            y1,
            x2,
            y2,
            head_end,
            tail_end,
        } if no_ends(head_end, tail_end) => {
            vec![Subpath::open_outline(vec![(*x1, *y1), (*x2, *y2)])]
        }
        ShapeKind::Polyline {
            points,
            head_end,
            tail_end,
        } if no_ends(head_end, tail_end) => vec![Subpath::open_outline(points.clone())],
        ShapeKind::Line { .. } | ShapeKind::Polyline { .. } => return None,
        ShapeKind::Polygon { vertices } => vec![Subpath::closed_outline(scaled(vertices))],
        ShapeKind::Path { subpaths } => subpaths
            .iter()
            .map(|path| Subpath {
                vertices: scaled(&path.vertices),
                closed: path.closed,
            })
            .collect(),
    })
}

/// The points of a path without repeats, which have no direction.
fn distinct(points: &[Point], closed: bool) -> Vec<Point> {
    let apart = |a: Point, b: Point| (a.0 - b.0).hypot(a.1 - b.1) > 1e-6;
    let mut kept: Vec<Point> = Vec::with_capacity(points.len());
    for &point in points {
        if point.0.is_finite()
            && point.1.is_finite()
            && kept.last().is_none_or(|&last| apart(last, point))
        {
            kept.push(point);
        }
    }
    while closed && kept.len() > 1 && !apart(kept[0], kept[kept.len() - 1]) {
        kept.pop();
    }
    kept
}

/// The path moved `distance` to the left of its direction (y runs down).
fn offset(points: &[Point], closed: bool, distance: f64, join: LineJoin, half: f64) -> Vec<Point> {
    let count: usize = points.len();
    // From each point to the next: how long, and the way to its left.
    let segment = |from: usize| -> (f64, Point) {
        let (a, b) = (points[from], points[(from + 1) % count]);
        let (x, y) = (b.0 - a.0, b.1 - a.1);
        let length: f64 = x.hypot(y);
        (length, (y / length, -x / length))
    };
    let moved = |at: Point, (x, y): Point, by: f64| (at.0 + x * by, at.1 + y * by);
    let mut path: Vec<Point> = Vec::with_capacity(count + 8);
    for (index, &at) in points.iter().enumerate() {
        let before = (closed || index > 0).then(|| segment((index + count - 1) % count));
        let after = (closed || index + 1 < count).then(|| segment(index));
        let ((length_in, left_in), (length_out, left_out)) = match (before, after) {
            (Some(before), Some(after)) => (before, after),
            (Some(only), None) | (None, Some(only)) => {
                path.push(moved(at, only.1, distance));
                continue;
            }
            (None, None) => continue,
        };
        let cosine: f64 = (left_in.0 * left_out.0 + left_in.1 * left_out.1).clamp(-1.0, 1.0);
        let turn: f64 = (left_in.0 * left_out.1 - left_in.1 * left_out.0).atan2(cosine);
        // From the corner to where the two moved sides meet.
        let mitre: f64 = distance / (1.0 + cosine).max(1e-6);
        let meeting: Point = (
            at.0 + (left_in.0 + left_out.0) * mitre,
            at.1 + (left_in.1 + left_out.1) * mitre,
        );
        let reach: f64 = (meeting.0 - at.0).hypot(meeting.1 - at.1);
        // Turning right (clockwise) leaves a gap on the left.
        let is_outside: bool = turn * distance > 0.0;
        if turn.abs() < SMOOTH_TURN_DEG.to_radians() {
            path.push(meeting);
        } else if !is_outside {
            let room: f64 = length_in.min(length_out).hypot(distance);
            if reach <= room {
                path.push(meeting);
            } else {
                path.extend([moved(at, left_in, distance), moved(at, left_out, distance)]);
            }
        } else {
            match join {
                LineJoin::Miter if reach / distance.abs() <= MITRE_LIMIT && half > 0.0 => {
                    path.push(meeting);
                }
                LineJoin::Round => {
                    let steps: usize = (turn.abs().to_degrees() / ARC_STEP_DEG).ceil() as usize;
                    path.extend((0..=steps).map(|step| {
                        let (sin, cos) = (turn * step as f64 / steps as f64).sin_cos();
                        let left: Point = (
                            left_in.0 * cos - left_in.1 * sin,
                            left_in.0 * sin + left_in.1 * cos,
                        );
                        moved(at, left, distance)
                    }));
                }
                _ => path.extend([moved(at, left_in, distance), moved(at, left_out, distance)]),
            }
        }
    }
    path
}

#[cfg(test)]
#[path = "pptx_compound_line_tests.rs"]
mod tests;
