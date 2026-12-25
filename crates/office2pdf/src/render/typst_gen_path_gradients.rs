//! Gradients that spread from a focus rather than along a line (`a:path`).
//!
//! PowerPoint grows a circle, a rectangle or the shape's own outline from the
//! focus to the gradient's box. Typst has only an elliptical radial paint, so
//! the gradient is laid down as flat bands, largest first, each cut to the
//! shape.

use std::fmt::Write;

use super::*;
use crate::ir::{GradientPath, GradientPathShape, GradientStop};

type Point = (f64, f64);

/// Colour levels one band may span.
const LEVELS_PER_BAND: f64 = 3.0;
const MAX_BANDS_PER_STOP: usize = 64;
const CIRCLE_POINTS: usize = 96;
/// A shape with more vertices than this is painted in one colour.
const MAX_VERTICES: usize = 4000;

/// The stops in order, reaching from 0 to 1.
pub(super) fn full_range_stops(stops: &[GradientStop]) -> Vec<GradientStop> {
    let mut sorted: Vec<GradientStop> = stops
        .iter()
        .filter(|stop| stop.position.is_finite())
        .cloned()
        .collect();
    sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
    for stop in &mut sorted {
        stop.position = stop.position.clamp(0.0, 1.0);
    }
    // Before the first stop and past the last the colour stays as it is.
    if let Some(first) = sorted.first().cloned().filter(|stop| stop.position > 0.0) {
        sorted.insert(
            0,
            GradientStop {
                position: 0.0,
                ..first
            },
        );
    }
    if let Some(last) = sorted.last().cloned().filter(|stop| stop.position < 1.0) {
        sorted.push(GradientStop {
            position: 1.0,
            ..last
        });
    }
    sorted
}

/// Steps enough for the curve of an eased gradient to look like one.
const EASED_STEPS: usize = 32;
/// The bell the blend sums up reaches two deviations either way.
const DEVIATIONS: f64 = 2.0;
const GAMMA: f64 = 2.2;

/// The stops to draw a gradient with, in order and from 0 to 1.
///
/// Measured on PowerPoint's own two-colour gradients: the blend is the area
/// under a normal curve cut off two deviations from its middle, and the
/// colours are mixed as light, with a gamma of 2.2.
///
/// Where the fill shows only part of the gradient, or more than all of it,
/// they are the stops of what it shows.
///
/// A gradient there and back between two colours eases both ways. Along a line
/// PowerPoint turns it round in the middle, wherever the stop between is.
pub(crate) fn drawn_stops(gradient: &GradientFill) -> Vec<GradientStop> {
    let stops: Vec<GradientStop> = whole_stops(gradient);
    let Some((from, to)) = gradient.window.filter(|(from, to)| to > from) else {
        return stops;
    };
    let mut seen = vec![stop_at(&stops, from)];
    seen.extend(
        stops
            .iter()
            .filter(|stop| stop.position > from && stop.position < to)
            .cloned(),
    );
    seen.push(stop_at(&stops, to));
    for stop in &mut seen {
        stop.position = ((stop.position - from) / (to - from)).clamp(0.0, 1.0);
    }
    seen
}

/// The colour of a gradient at `position`, which may lie outside it.
pub(super) fn stop_at(stops: &[GradientStop], position: f64) -> GradientStop {
    let after: usize = stops.partition_point(|stop| stop.position <= position);
    let to: &GradientStop = &stops[after.min(stops.len() - 1)];
    let from: &GradientStop = &stops[after.max(1) - 1];
    let span: f64 = to.position - from.position;
    let share: f64 = if span > 0.0 {
        ((position - from.position) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mix = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * share).round() as u8;
    GradientStop {
        position,
        color: Color::new(
            mix(from.color.r, to.color.r),
            mix(from.color.g, to.color.g),
            mix(from.color.b, to.color.b),
        ),
        alpha: (from.alpha.is_some() || to.alpha.is_some()).then(|| {
            let (from, to) = (from.alpha.unwrap_or(1.0), to.alpha.unwrap_or(1.0));
            from + (to - from) * share
        }),
    }
}

fn whole_stops(gradient: &GradientFill) -> Vec<GradientStop> {
    let stops: Vec<GradientStop> = full_range_stops(&gradient.stops);
    match stops.as_slice() {
        [from, to] if gradient.eased => eased(from, to),
        [from, between, to] if gradient.eased => {
            let mut between: GradientStop = between.clone();
            if gradient.path.is_none() {
                between.position = 0.5;
            }
            let mut there: Vec<GradientStop> = eased(from, &between);
            there.extend(eased(&between, to).into_iter().skip(1));
            there
        }
        _ => stops,
    }
}

/// The stops of an eased blend from one colour to the next.
fn eased(from: &GradientStop, to: &GradientStop) -> Vec<GradientStop> {
    // Up to `end` deviations from the middle, by Simpson's rule.
    let area = |end: f64| -> f64 {
        const PARTS: usize = 32;
        let width: f64 = (end + DEVIATIONS) / PARTS as f64;
        (0..=PARTS)
            .map(|part| {
                let at: f64 = part as f64 * width - DEVIATIONS;
                let weight: f64 = match part {
                    0 | PARTS => 1.0,
                    _ => 2.0 + 2.0 * (part % 2) as f64,
                };
                weight * (-at * at / 2.0).exp() * width / 3.0
            })
            .sum()
    };
    let whole: f64 = area(DEVIATIONS);
    (0..=EASED_STEPS)
        .map(|step| {
            let along: f64 = step as f64 / EASED_STEPS as f64;
            let share: f64 = area((2.0 * along - 1.0) * DEVIATIONS) / whole;
            let mix = |a: u8, b: u8| {
                let light = |level: u8| (f64::from(level) / 255.0).powf(GAMMA);
                let mixed: f64 = light(a) * (1.0 - share) + light(b) * share;
                (mixed.max(0.0).powf(1.0 / GAMMA) * 255.0).round() as u8
            };
            GradientStop {
                position: from.position + (to.position - from.position) * along,
                color: Color::new(
                    mix(from.color.r, to.color.r),
                    mix(from.color.g, to.color.g),
                    mix(from.color.b, to.color.b),
                ),
                alpha: None,
            }
        })
        .collect()
}

/// A stop's own opacity and the fill's together.
pub(super) fn combined_alpha(stop: Option<f64>, fill: Option<f64>) -> Option<f64> {
    match (stop, fill) {
        (Some(stop), Some(fill)) => Some(stop * fill),
        (stop, fill) => stop.or(fill),
    }
}

/// Bands from the outside in: how far out each reaches, its colour and its
/// opacity where it is not opaque.
fn bands(stops: &[GradientStop]) -> Vec<(f64, Color, Option<f64>)> {
    let mut bands: Vec<(f64, Color, Option<f64>)> = Vec::new();
    for pair in stops.windows(2).rev() {
        let (from, to) = (&pair[0], &pair[1]);
        let span: f64 = to.position - from.position;
        if span <= 0.0 {
            continue;
        }
        let alphas: Option<(f64, f64)> = (from.alpha.is_some() || to.alpha.is_some())
            .then(|| (from.alpha.unwrap_or(1.0), to.alpha.unwrap_or(1.0)));
        let levels: u8 = from
            .color
            .r
            .abs_diff(to.color.r)
            .max(from.color.g.abs_diff(to.color.g))
            .max(from.color.b.abs_diff(to.color.b));
        let levels: f64 = alphas
            .map_or(0.0, |(a, b)| (a - b).abs() * 255.0)
            .max(f64::from(levels));
        let count: usize =
            ((levels / LEVELS_PER_BAND).ceil() as usize).clamp(1, MAX_BANDS_PER_STOP);
        for step in (0..count).rev() {
            let middle: f64 = (step as f64 + 0.5) / count as f64;
            let mix = |a: u8, b: u8| {
                (f64::from(a) + (f64::from(b) - f64::from(a)) * middle).round() as u8
            };
            bands.push((
                from.position + span * (step + 1) as f64 / count as f64,
                Color::new(
                    mix(from.color.r, to.color.r),
                    mix(from.color.g, to.color.g),
                    mix(from.color.b, to.color.b),
                ),
                alphas.map(|(a, b)| a + (b - a) * middle),
            ));
        }
    }
    bands
}

/// The convex outline a band reaches at `reach` (0 at the focus, 1 outside).
fn band_outline(path: &GradientPath, ellipse: bool, size: Point, reach: f64) -> Vec<Point> {
    let scaled = |[left, top, right, bottom]: [f64; 4]| {
        [left * size.0, top * size.1, right * size.0, bottom * size.1]
    };
    let outer: [f64; 4] = scaled(path.bounds);
    let centre: Point = ((outer[0] + outer[2]) / 2.0, (outer[1] + outer[3]) / 2.0);
    let half: Point = ((outer[2] - outer[0]) / 2.0, (outer[3] - outer[1]) / 2.0);
    let round = |radius_x: f64, radius_y: f64| -> Vec<Point> {
        (0..CIRCLE_POINTS)
            .map(|step| {
                let angle: f64 = std::f64::consts::TAU * step as f64 / CIRCLE_POINTS as f64;
                (
                    centre.0 + radius_x * angle.cos(),
                    centre.1 + radius_y * angle.sin(),
                )
            })
            .collect()
    };
    match path.shape {
        GradientPathShape::Circle => {
            let radius: f64 = half.0.hypot(half.1) * reach;
            round(radius, radius)
        }
        GradientPathShape::Shape if ellipse => round(half.0 * reach, half.1 * reach),
        GradientPathShape::Rectangle | GradientPathShape::Shape => {
            let focus: [f64; 4] = scaled(path.focus);
            let at = |edge: usize| focus[edge] + (outer[edge] - focus[edge]) * reach;
            vec![
                (at(0), at(1)),
                (at(2), at(1)),
                (at(2), at(3)),
                (at(0), at(3)),
            ]
        }
    }
}

/// Cut `ring` to the inside of a clockwise (y down) convex outline.
fn cut_to(ring: &[Point], convex: &[Point]) -> Vec<Point> {
    let mut kept: Vec<Point> = ring.to_vec();
    for index in 0..convex.len() {
        let (a, b) = (convex[index], convex[(index + 1) % convex.len()]);
        let side = |p: Point| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        if kept.iter().all(|&point| side(point) >= 0.0) {
            continue;
        }
        let mut next: Vec<Point> = Vec::with_capacity(kept.len() + 4);
        for position in 0..kept.len() {
            let (from, to) = (kept[position], kept[(position + 1) % kept.len()]);
            let (from_side, to_side) = (side(from), side(to));
            if from_side >= 0.0 {
                next.push(from);
            }
            if (from_side >= 0.0) != (to_side >= 0.0) {
                let share: f64 = from_side / (from_side - to_side);
                next.push((
                    from.0 + (to.0 - from.0) * share,
                    from.1 + (to.1 - from.1) * share,
                ));
            }
        }
        kept = next;
        if kept.len() < 3 {
            return Vec::new();
        }
    }
    kept
}

fn shape_rings(kind: &ShapeKind, width: f64, height: f64) -> Vec<Vec<Point>> {
    let scaled = |vertices: &[Point]| -> Vec<Point> {
        vertices
            .iter()
            .map(|(x, y)| (x * width, y * height))
            .collect()
    };
    let arc = |centre: Point, radius: Point, start: f64, sweep: f64, steps: usize| {
        (0..=steps)
            .map(|step| {
                let angle: f64 = start + sweep * step as f64 / steps as f64;
                (
                    centre.0 + radius.0 * angle.cos(),
                    centre.1 + radius.1 * angle.sin(),
                )
            })
            .collect::<Vec<Point>>()
    };
    use std::f64::consts::{FRAC_PI_2, TAU};
    match kind {
        ShapeKind::Rectangle => vec![vec![
            (0.0, 0.0),
            (width, 0.0),
            (width, height),
            (0.0, height),
        ]],
        ShapeKind::Ellipse => {
            let half: Point = (width / 2.0, height / 2.0);
            let mut ring: Vec<Point> = arc(half, half, 0.0, TAU, CIRCLE_POINTS);
            ring.pop();
            vec![ring]
        }
        ShapeKind::RoundedRectangle { radius_fraction } => {
            let r: f64 = radius_fraction.clamp(0.0, 0.5) * width.min(height);
            let corners: [Point; 4] = [
                (width - r, height - r),
                (r, height - r),
                (r, r),
                (width - r, r),
            ];
            vec![
                corners
                    .iter()
                    .enumerate()
                    .flat_map(|(index, &corner)| {
                        arc(corner, (r, r), FRAC_PI_2 * index as f64, FRAC_PI_2, 12)
                    })
                    .collect(),
            ]
        }
        ShapeKind::Polygon { vertices } => vec![scaled(vertices)],
        ShapeKind::Path { subpaths } => subpaths
            .iter()
            .map(|subpath| scaled(&subpath.vertices))
            .collect(),
        ShapeKind::Line { .. } | ShapeKind::Polyline { .. } => Vec::new(),
    }
}

fn write_rings(out: &mut String, rings: &[Vec<Point>], color: &Color, opacity: Option<f64>) {
    if rings.iter().all(Vec::is_empty) {
        return;
    }
    out.push_str("#place(top + left)[#curve(fill-rule: \"even-odd\", stroke: none");
    write_fill_color(out, color, opacity);
    for ring in rings.iter().filter(|ring| !ring.is_empty()) {
        for (index, (x, y)) in ring.iter().enumerate() {
            let verb: &str = if index == 0 { "move" } else { "line" };
            let _ = write!(
                out,
                ", curve.{verb}(({}pt, {}pt))",
                format_f64(*x),
                format_f64(*y)
            );
        }
        out.push_str(", curve.close()");
    }
    out.push_str(")]\n");
}

/// Paint `gradient` inside an outline.
pub(super) fn write_path_gradient(
    out: &mut String,
    gradient: &GradientFill,
    path: &GradientPath,
    kind: &ShapeKind,
    (width, height): (f64, f64),
    opacity: Option<f64>,
) {
    let finite: bool = width.is_finite()
        && height.is_finite()
        && path
            .focus
            .iter()
            .chain(&path.bounds)
            .all(|edge| edge.is_finite());
    let rings: Vec<Vec<Point>> = shape_rings(kind, width, height);
    let stops: Vec<GradientStop> = drawn_stops(gradient);
    let Some(outermost) = stops.last() else {
        return;
    };
    if !finite || rings.iter().map(Vec::len).sum::<usize>() > MAX_VERTICES {
        write_rings(
            out,
            &rings,
            &outermost.color,
            combined_alpha(outermost.alpha, opacity),
        );
        return;
    }
    let ellipse: bool = matches!(kind, ShapeKind::Ellipse);
    let translucent: bool = opacity.is_some_and(|opacity| opacity < 1.0)
        || stops.iter().any(|stop| stop.alpha.is_some());
    let cut = |reach: f64| -> Vec<Vec<Point>> {
        let outline: Vec<Point> = band_outline(path, ellipse, (width, height), reach);
        rings.iter().map(|ring| cut_to(ring, &outline)).collect()
    };
    let bands: Vec<(f64, Color, Option<f64>)> = bands(&stops);
    let mut covered: Option<Vec<Vec<Point>>> = None;
    for (index, (reach, color, alpha)) in bands.iter().enumerate() {
        let mut area: Vec<Vec<Point>> = match covered.take() {
            Some(area) => area,
            // The outermost colour carries on past the gradient's own box.
            None => rings.clone(),
        };
        let next: Option<Vec<Vec<Point>>> = bands.get(index + 1).map(|(reach, ..)| cut(*reach));
        debug_assert!(*reach >= 0.0);
        if translucent && let Some(next) = &next {
            // Laid over one another translucent bands would build up, so each
            // stops where the next begins.
            area.extend(next.iter().cloned());
        }
        write_rings(out, &area, color, combined_alpha(*alpha, opacity));
        covered = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(position: f64, color: Color) -> GradientStop {
        GradientStop {
            position,
            color,
            alpha: None,
        }
    }

    #[test]
    fn a_gradient_that_starts_late_holds_its_first_colour_until_then() {
        let red: Color = Color::new(255, 0, 0);
        let blue: Color = Color::new(0, 0, 255);
        let stops = full_range_stops(&[stop(0.8, blue), stop(0.35, red)]);
        let positions: Vec<f64> = stops.iter().map(|stop| stop.position).collect();
        assert_eq!(positions, vec![0.0, 0.35, 0.8, 1.0]);
        assert_eq!((stops[0].color, stops[3].color), (red, blue));
    }

    #[test]
    fn a_plain_gradient_eases_from_colour_to_colour() {
        let mut gradient = GradientFill {
            stops: vec![
                stop(0.0, Color::new(255, 0, 0)),
                stop(1.0, Color::new(255, 255, 255)),
            ],
            eased: true,
            ..GradientFill::default()
        };
        let green: Vec<u8> = drawn_stops(&gradient)
            .iter()
            .step_by(4)
            .map(|stop| stop.color.g)
            .collect();
        // As PowerPoint's own curve has it.
        for (ours, printed) in green.iter().zip([0, 63, 106, 148, 187, 217, 238, 250, 255]) {
            assert!(ours.abs_diff(printed) <= 1, "{ours} {printed}");
        }
        gradient.eased = false;
        assert_eq!(drawn_stops(&gradient).len(), 2);
    }

    /// Read off PowerPoint's own functions for 0, 70 and 100 %.
    #[test]
    fn a_gradient_there_and_back_turns_round_in_the_middle_of_a_line() {
        let red: Color = Color::new(255, 0, 0);
        let mut gradient = GradientFill {
            stops: vec![
                stop(0.0, red),
                stop(0.7, Color::new(255, 255, 255)),
                stop(1.0, red),
            ],
            eased: true,
            ..GradientFill::default()
        };
        let green = |gradient: &GradientFill, at: f64| stop_at(&drawn_stops(gradient), at).color.g;
        for (at, printed) in [(0.1, 88), (0.2, 156), (0.4, 243), (0.5, 255), (0.8, 156)] {
            assert!(green(&gradient, at).abs_diff(printed) <= 4, "{at}");
        }
        gradient.path = Some(GradientPath {
            shape: GradientPathShape::Rectangle,
            focus: [0.5, 0.5, 0.5, 0.5],
            bounds: [0.0, 0.0, 1.0, 1.0],
        });
        assert_eq!(green(&gradient, 0.7), 255);
    }

    #[test]
    fn a_circle_reaches_the_corners_of_its_box() {
        let path = GradientPath {
            shape: GradientPathShape::Circle,
            focus: [0.0, 0.0, 0.0, 0.0],
            bounds: [0.0, 0.0, 1.0, 1.0],
        };
        let outline = band_outline(&path, false, (400.0, 120.0), 1.0);
        let furthest: f64 = outline
            .iter()
            .map(|(x, _)| *x)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!((furthest - (200.0 + 200.0_f64.hypot(60.0))).abs() < 1e-6);
    }

    #[test]
    fn a_rectangle_shrinks_onto_its_focus() {
        let path = GradientPath {
            shape: GradientPathShape::Rectangle,
            focus: [1.0, 1.0, 1.0, 1.0],
            bounds: [0.0, 0.0, 1.0, 1.0],
        };
        assert_eq!(
            band_outline(&path, false, (100.0, 40.0), 0.5),
            vec![(50.0, 20.0), (100.0, 20.0), (100.0, 40.0), (50.0, 40.0)]
        );
    }

    #[test]
    fn a_band_is_cut_to_the_shape() {
        let ring = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let band = vec![(5.0, -5.0), (15.0, -5.0), (15.0, 5.0), (5.0, 5.0)];
        let mut cut = cut_to(&ring, &band);
        cut.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(cut, vec![(5.0, 0.0), (5.0, 5.0), (10.0, 0.0), (10.0, 5.0)]);
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;
    use crate::ir::LinearAxis;

    fn red_to_blue(angle: f64, axis: LinearAxis) -> GradientFill {
        let stop = |position: f64, color: Color| GradientStop {
            position,
            color,
            alpha: None,
        };
        GradientFill {
            stops: vec![
                stop(0.0, Color::new(200, 0, 0)),
                stop(1.0, Color::new(0, 0, 200)),
            ],
            angle,
            axis,
            ..GradientFill::default()
        }
    }

    #[test]
    fn a_tile_wider_than_the_fill_shows_only_part_of_the_gradient() {
        let axis = LinearAxis {
            insets: [0.0, 0.0, -1.0, 0.0],
            ..LinearAxis::default()
        };
        let drawn = drawn_stops(&red_to_blue(0.0, axis).laid_out(300.0, 100.0));
        assert_eq!(drawn[0].color, Color::new(200, 0, 0));
        assert_eq!(drawn.last().unwrap().color, Color::new(100, 0, 100));
        assert_eq!(drawn.last().unwrap().position, 1.0);
    }

    #[test]
    fn a_scaled_angle_is_measured_on_a_square() {
        let axis = LinearAxis {
            scaled: true,
            ..LinearAxis::default()
        };
        let laid_out = red_to_blue(45.0, axis).laid_out(300.0, 100.0);
        assert!(
            (laid_out.angle - 71.565).abs() < 0.001,
            "{}",
            laid_out.angle
        );
        assert_eq!(laid_out.window, None);
        let upright = red_to_blue(90.0, axis).laid_out(300.0, 100.0);
        assert!((upright.angle - 90.0).abs() < 0.001);
    }
}
