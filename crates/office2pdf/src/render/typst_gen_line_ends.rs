//! Line ends the way PowerPoint draws them.
//!
//! An end is sized in multiples of the line width, which counts as at least
//! two points, and PowerPoint's PDF paints the end and the shortened line as
//! one fill. The numbers below were read off a Windows PowerPoint export of
//! every type, size and a range of widths.

use std::fmt::Write;

use super::shapes::write_line_paint;
use super::*;
use crate::ir::{GradientStop, LineEnd, LineEndKind};

type Point = (f64, f64);

/// The narrowest width an end is sized for.
const LEAST_END_WIDTH: f64 = 2.0;
/// Points sampled around a quarter of an oval or a round cap.
const QUARTER_SAMPLES: usize = 8;

/// One end laid out on a unit axis: how much of the line it replaces, and its
/// outline with x running back from the tip and y across the line.
struct EndShape {
    trim: f64,
    outline: Vec<Point>,
}

fn end_shape(end: LineEnd, line_width: f64) -> EndShape {
    let unit: f64 = line_width.max(LEAST_END_WIDTH);
    let half: f64 = f64::from(end.width) * unit / 2.0;
    let length: f64 = f64::from(end.length) * unit;
    match end.kind {
        LineEndKind::Triangle => EndShape {
            trim: length - unit / 2.0,
            outline: vec![(0.0, 0.0), (length, half), (length, -half)],
        },
        LineEndKind::Stealth => {
            // The notch reaches 1, 2 or 3 units in for the three lengths.
            let notch: f64 = match end.length {
                0..=2 => 1.0,
                3 => 2.0,
                _ => 3.0,
            } * unit;
            EndShape {
                trim: notch.max(length - notch),
                outline: vec![
                    (0.0, 0.0),
                    (length, half),
                    (notch.max(length - notch), 0.0),
                    (length, -half),
                ],
            }
        }
        LineEndKind::Diamond => EndShape {
            trim: 0.0,
            outline: vec![
                (length / 2.0, 0.0),
                (0.0, half),
                (-length / 2.0, 0.0),
                (0.0, -half),
            ],
        },
        LineEndKind::Oval => EndShape {
            trim: 0.0,
            outline: (0..4 * QUARTER_SAMPLES)
                .map(|step| {
                    let angle: f64 =
                        std::f64::consts::TAU * step as f64 / (4 * QUARTER_SAMPLES) as f64;
                    (length / 2.0 * angle.cos(), half * angle.sin())
                })
                .collect(),
        },
        LineEndKind::Arrow => open_arrow(half + unit / 4.0, length, line_width.max(0.1)),
    }
}

/// Two strokes of the line's own width meeting in a mitre at the tip, with
/// round caps at the back.
fn open_arrow(half: f64, length: f64, stroke: f64) -> EndShape {
    let arm: f64 = half.hypot(length);
    let (sin, cos): (f64, f64) = (half / arm, length / arm);
    let radius: f64 = stroke / 2.0;
    // The mitre's outer point is the tip, so the strokes' own joint is behind.
    let joint: f64 = radius / sin;
    let mut upper: Vec<Point> = vec![(0.0, 0.0)];
    let centre: Point = (joint + length, half);
    // The outer edge's normal points forward and outward; go round to the inner.
    let start: f64 = cos.atan2(-sin);
    for step in 0..=2 * QUARTER_SAMPLES {
        let angle: f64 = start - std::f64::consts::PI * step as f64 / (2 * QUARTER_SAMPLES) as f64;
        upper.push((
            centre.0 + radius * angle.cos(),
            centre.1 + radius * angle.sin(),
        ));
    }
    upper.push((2.0 * joint, 0.0));
    let lower: Vec<Point> = upper[1..upper.len() - 1]
        .iter()
        .rev()
        .map(|&(x, y)| (x, -y))
        .collect();
    upper.extend(lower);
    EndShape {
        trim: joint,
        outline: upper,
    }
}

/// Take `trim` off the end of a line, and say which way it runs into its tip.
fn trim_end(points: &mut Vec<Point>, trim: f64, reach: f64) -> Option<(Point, Point)> {
    let tip: Point = *points.last()?;
    let at = |points: &[Point], distance: f64| -> (usize, Point) {
        let mut left: f64 = distance;
        for index in (1..points.len()).rev() {
            let (to, from) = (points[index], points[index - 1]);
            let span: f64 = (to.0 - from.0).hypot(to.1 - from.1);
            if span >= left && span > 0.0 {
                let share: f64 = left / span;
                return (
                    index,
                    (
                        to.0 + (from.0 - to.0) * share,
                        to.1 + (from.1 - to.1) * share,
                    ),
                );
            }
            left -= span;
        }
        (1, points[0])
    };
    let (_, back) = at(points, reach);
    let span: f64 = (tip.0 - back.0).hypot(tip.1 - back.1);
    if span <= 1e-6 {
        return None;
    }
    let direction: Point = ((tip.0 - back.0) / span, (tip.1 - back.1) / span);
    if trim > 0.0 {
        let (index, end) = at(points, trim);
        points.truncate(index);
        points.push(end);
    }
    Some((tip, direction))
}

/// Draw a line, given in the element's own points, and its ends.
pub(super) fn write_line_with_ends(
    out: &mut String,
    stroke: &Option<BorderSide>,
    opacity: Option<f64>,
    gradient: Option<&GradientFill>,
    points: &[Point],
    head_end: ArrowHead,
    tail_end: ArrowHead,
) {
    let Some(side) = stroke
        .as_ref()
        .filter(|stroke| stroke.style != BorderLineStyle::None)
    else {
        return;
    };
    let mut line: Vec<Point> = points
        .iter()
        .copied()
        .filter(|point| point.0.is_finite() && point.1.is_finite())
        .collect();
    if line.len() < 2 {
        return;
    }
    let mut ends: Vec<Vec<Point>> = Vec::new();
    for end in [tail_end, head_end] {
        if let ArrowHead::Sized(end) = end {
            let shape: EndShape = end_shape(end, side.width);
            let reach: f64 = f64::from(end.length) * side.width.max(LEAST_END_WIDTH);
            if let Some((tip, (ux, uy))) = trim_end(&mut line, shape.trim, reach) {
                ends.push(
                    shape
                        .outline
                        .iter()
                        .map(|&(back, across)| {
                            (
                                tip.0 - ux * back - uy * across,
                                tip.1 - uy * back + ux * across,
                            )
                        })
                        .collect(),
                );
            }
        }
        line.reverse();
    }

    out.push_str("#place(top + left)[#curve(fill: none");
    write_line_paint(out, stroke, opacity, gradient);
    for (index, (x, y)) in line.iter().enumerate() {
        let verb: &str = if index == 0 { "move" } else { "line" };
        let _ = write!(
            out,
            ", curve.{verb}(({}pt, {}pt))",
            format_f64(*x),
            format_f64(*y)
        );
    }
    out.push_str(")]\n");
    for outline in ends {
        out.push_str("#place(top + left)[#curve(stroke: none");
        let own: Option<GradientStop> = gradient
            .filter(|gradient| gradient.stops.len() > 1)
            .map(|gradient| color_under(gradient, points, outline[0]));
        match own {
            Some(stop) => write_fill_color(out, &stop.color, stop.alpha),
            None => write_fill_color(out, &side.color, opacity),
        }
        for (index, (x, y)) in outline.iter().enumerate() {
            let verb: &str = if index == 0 { "move" } else { "line" };
            let _ = write!(
                out,
                ", curve.{verb}(({}pt, {}pt))",
                format_f64(*x),
                format_f64(*y)
            );
        }
        out.push_str(", curve.close())]\n");
    }
}

/// The colour a linear gradient over the box round `points` has at one of them.
fn color_under(gradient: &GradientFill, points: &[Point], at: Point) -> GradientStop {
    let span = |axis: fn(&Point) -> f64| {
        let (low, high) = points
            .iter()
            .map(axis)
            .filter(|value| value.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
                (low.min(value), high.max(value))
            });
        ((low + high) / 2.0, high - low)
    };
    let ((x, width), (y, height)) = (span(|point| point.0), span(|point| point.1));
    let (down, along) = gradient.angle.to_radians().sin_cos();
    let length: f64 = (width * along).abs() + (height * down).abs();
    let share: f64 = if length > 0.0 {
        0.5 + ((at.0 - x) * along + (at.1 - y) * down) / length
    } else {
        0.5
    };
    let stops: Vec<GradientStop> = super::path_gradients::drawn_stops(gradient);
    super::path_gradients::stop_at(&stops, share)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{LineCap, LineJoin, LinearAxis};

    fn end(kind: LineEndKind, width: u8, length: u8) -> LineEnd {
        LineEnd {
            kind,
            width,
            length,
        }
    }

    /// Read off PowerPoint: a medium triangle on a 3pt line is 9pt each way
    /// and the line stops 7.5pt short; on a 1pt line it is sized for 2pt.
    #[test]
    fn a_triangle_is_sized_by_a_line_of_at_least_two_points() {
        let wide = end_shape(end(LineEndKind::Triangle, 3, 3), 3.0);
        assert_eq!(wide.trim, 7.5);
        assert_eq!(wide.outline[1], (9.0, 4.5));
        let thin = end_shape(end(LineEndKind::Triangle, 3, 5), 1.0);
        assert_eq!(thin.trim, 9.0);
        assert_eq!(thin.outline[1], (10.0, 3.0));
    }

    #[test]
    fn a_stealth_end_is_notched_where_the_line_stops() {
        let shape = end_shape(end(LineEndKind::Stealth, 3, 5), 3.0);
        assert_eq!(shape.trim, 9.0);
        assert_eq!(shape.outline[2], (9.0, 0.0));
    }

    /// The open arrow's joint sits 2.976pt behind the tip on a 3pt line.
    #[test]
    fn an_open_arrow_mitres_to_the_tip() {
        let shape = end_shape(end(LineEndKind::Arrow, 3, 3), 3.0);
        assert!((shape.trim - 2.976).abs() < 0.01, "{}", shape.trim);
        // The first cap point ends the outer edge: (11.21, 6.55) from the tip.
        let (x, y) = shape.outline[1];
        assert!(
            (x - 11.21).abs() < 0.02 && (y - 6.55).abs() < 0.02,
            "{x} {y}"
        );
    }

    #[test]
    fn trimming_walks_back_along_a_bent_line() {
        let mut line = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 4.0)];
        let (tip, direction) = trim_end(&mut line, 6.0, 4.0).unwrap();
        assert_eq!(tip, (10.0, 4.0));
        assert_eq!(direction, (0.0, 1.0));
        assert_eq!(line, vec![(0.0, 0.0), (8.0, 0.0)]);
    }

    #[test]
    fn a_line_shorter_than_its_end_keeps_two_points() {
        let mut line = vec![(0.0, 0.0), (3.0, 0.0)];
        assert!(trim_end(&mut line, 7.5, 9.0).is_some());
        assert_eq!(line.len(), 2);
    }

    /// PowerPoint runs a line's gradient on into its ends.
    #[test]
    fn an_end_takes_the_gradients_colour_at_its_tip() {
        let stop = |position: f64, color: Color| GradientStop {
            position,
            color,
            alpha: None,
        };
        let gradient = GradientFill {
            stops: vec![
                stop(0.0, Color::new(255, 0, 0)),
                stop(1.0, Color::new(0, 0, 255)),
            ],
            angle: 0.0,
            path: None,
            eased: false,
            axis: LinearAxis::default(),
            window: None,
        };
        let points = [(0.0, 0.0), (100.0, 50.0)];
        let color = |at: Point| color_under(&gradient, &points, at).color;
        assert_eq!(color((100.0, 50.0)), Color::new(0, 0, 255));
        assert_eq!(color((0.0, 0.0)), Color::new(255, 0, 0));
        assert_eq!(color((50.0, 0.0)), Color::new(128, 0, 128));
        // Of a gradient shown from its middle on, the line starts in the middle.
        let shown = GradientFill {
            window: Some((0.5, 1.0)),
            ..gradient.clone()
        };
        let color = |at: Point| color_under(&shown, &points, at).color;
        assert_eq!(color((0.0, 0.0)), Color::new(128, 0, 128));
        assert_eq!(color((100.0, 50.0)), Color::new(0, 0, 255));
        let mut out = String::new();
        let stroke = Some(BorderSide {
            width: 3.0,
            color: Color::new(255, 0, 0),
            style: BorderLineStyle::Solid,
            join: LineJoin::Round,
            cap: LineCap::Flat,
        });
        let tail = ArrowHead::Sized(end(LineEndKind::Triangle, 3, 3));
        write_line_with_ends(
            &mut out,
            &stroke,
            None,
            Some(&gradient),
            &points,
            ArrowHead::None,
            tail,
        );
        assert!(out.contains("stroke: (paint: gradient.linear("), "{out}");
        assert!(out.contains("fill: rgb(0, 0, 255)"), "{out}");
    }
}
