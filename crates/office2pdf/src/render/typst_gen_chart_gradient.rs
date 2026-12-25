//! The gradients of charts (`<a:gradFill>` in a chart part), which Excel, Word
//! and PowerPoint paint alike and as they paint a shape's.

use super::super::path_gradients;
use super::*;
use crate::ir::{ChartAreaGradient, GradientPathShape, GradientStop};

/// Below this width or height the ease of a two-colour gradient is not to be
/// seen, and a chart may hold thousands of such bars.
const EASE_FROM_PT: f64 = 2.0;
/// Below this one the sides of a rectangular gradient are not to be told from a
/// radial one, which costs a tenth of the memory.
const SIDES_FROM_PT: f64 = 4.0;
/// A radial paint that reaches its last colour in the corners.
const CORNER_RADIUS: &str = "70.711%";

/// The stops as Typst takes them, their colours mixed in sRGB.
fn stops(gradient: &ChartAreaGradient, fine: bool) -> String {
    let alpha = |opacity: f64| (opacity < 1.0).then_some(opacity);
    let (from, to) = gradient.stop_positions;
    let plain: bool = gradient.middle.iter().all(Option::is_none);
    let mut stated: Vec<GradientStop> = vec![GradientStop {
        position: from,
        color: gradient.start,
        alpha: alpha(gradient.stop_opacities.0),
    }];
    stated.extend(
        gradient
            .middle
            .iter()
            .flatten()
            .map(|(at, color, opacity)| GradientStop {
                position: f64::from(*at),
                color: *color,
                alpha: alpha(f64::from(*opacity)),
            }),
    );
    stated.push(GradientStop {
        position: to,
        color: gradient.end,
        alpha: alpha(gradient.stop_opacities.1),
    });
    // Two opaque colours at the very ends ease into each other.
    let eased: bool = fine
        && plain
        && from <= 0.0
        && to >= 1.0
        && gradient.start != gradient.end
        && stated.iter().all(|stop| stop.alpha.is_none());
    let drawn: Vec<GradientStop> = path_gradients::drawn_stops(&GradientFill {
        stops: stated,
        eased,
        ..GradientFill::default()
    });
    let mut list = String::new();
    for stop in &drawn {
        let paint: String = match stop.alpha {
            Some(alpha) => rgb_with_alpha(&stop.color, (alpha * 255.0).round() as u8),
            None => rgb(&stop.color),
        };
        // A place is kept to a thousandth of a per cent.
        let at: f64 = (stop.position * 100_000.0).round() / 1000.0;
        let _ = write!(list, "({paint}, {}%), ", format_f64(at));
    }
    list.push_str("space: rgb");
    list
}

/// The paint of `gradient` on a mark `size` wide and high, where that is known.
pub(super) fn paint(gradient: &ChartAreaGradient, size: Option<(f64, f64)>) -> String {
    let size: Option<(f64, f64)> = size.filter(|(w, h)| *w > 0.0 && *h > 0.0);
    let fine: bool = size.is_none_or(|(w, h)| w.min(h) >= EASE_FROM_PT);
    let stops: String = stops(gradient, fine);
    let Some(shape) = gradient.path else {
        return format!(
            "gradient.linear({stops}, angle: {}deg)",
            format_f64(gradient.angle_deg)
        );
    };
    // Typst's own radial paint is as wide and as high as what it fills.
    let (Some((w, h)), true) = (size, fine) else {
        return format!("gradient.radial({stops}, radius: {CORNER_RADIUS})");
    };
    let tile = |body: &str| {
        format!(
            "tiling(size: ({}pt, {}pt), {{ {body} }})",
            format_f64(w),
            format_f64(h)
        )
    };
    if shape == GradientPathShape::Circle {
        // A true circle about the middle and through the corners, wherever its
        // focus is stated: so Excel, Word and PowerPoint draw it.
        let across: f64 = w.hypot(h);
        return tile(&format!(
            "place(top + left, dx: {}pt, dy: {}pt, square(size: {}pt, fill: gradient.radial({stops}, radius: 50%)))",
            format_f64((w - across) / 2.0),
            format_f64((h - across) / 2.0),
            format_f64(across),
        ));
    }
    if w.min(h) < SIDES_FROM_PT {
        return format!("gradient.radial({stops}, radius: {CORNER_RADIUS})");
    }
    // From the focus to each side, the colours keep level with the side.
    let focus: (f64, f64) = (
        f64::from(gradient.focus.0).clamp(0.0, 1.0) * w,
        f64::from(gradient.focus.1).clamp(0.0, 1.0) * h,
    );
    let sides = [
        ((0.0, 0.0), (0.0, h), focus.0, 180),
        ((w, 0.0), (w, h), w - focus.0, 0),
        ((0.0, 0.0), (w, 0.0), focus.1, 270),
        ((0.0, h), (w, h), h - focus.1, 90),
    ];
    let opaque: bool = gradient.stop_opacities.0 >= 1.0
        && gradient.stop_opacities.1 >= 1.0
        && (gradient.middle.iter().flatten()).all(|(_, _, opacity)| *opacity >= 1.0);
    // The sides share their edges, so a hairline closes the seams. Where they
    // let through what is behind them, it would show as a cross itself.
    let stroke: &str = if opaque { "0.1pt + side" } else { "none" };
    let mut body = String::new();
    for (from, to, reach, angle) in sides {
        if reach < 0.01 {
            continue;
        }
        let point = |(x, y): (f64, f64)| format!("({}pt, {}pt)", format_f64(x), format_f64(y));
        let _ = write!(
            body,
            "let side = gradient.linear({stops}, angle: {angle}deg); \
             place(top + left, polygon(fill: side, stroke: {stroke}, {}, {}, {})); ",
            point(focus),
            point(from),
            point(to),
        );
    }
    tile(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::new(255, 0, 0);
    const BLUE: Color = Color::new(0, 0, 255);

    fn plain(path: Option<GradientPathShape>) -> ChartAreaGradient {
        ChartAreaGradient {
            start: RED,
            end: BLUE,
            path,
            focus: (0.5, 0.5),
            angle_deg: 90.0,
            stop_positions: (0.0, 1.0),
            stop_opacities: (1.0, 1.0),
            middle: Default::default(),
        }
    }

    #[test]
    fn two_colours_ease_into_each_other_and_mix_in_srgb() {
        let paint: String = paint(&plain(None), Some((70.0, 350.0)));
        // Measured in Excel, Word and PowerPoint: (189, 0, 182) half way.
        assert!(paint.contains("(rgb(186, 0, 186), 50%)"), "{paint}");
        assert!(paint.contains("space: rgb"), "{paint}");
    }

    #[test]
    fn a_colour_between_keeps_the_blend_even() {
        let mut gradient: ChartAreaGradient = plain(None);
        gradient.middle[0] = Some((0.5, Color::new(255, 255, 0), 1.0));
        let paint: String = paint(&gradient, None);
        assert_eq!(paint.matches("%)").count(), 3, "{paint}");
    }

    #[test]
    fn a_circle_stays_round_on_a_tall_bar() {
        let paint: String = paint(&plain(Some(GradientPathShape::Circle)), Some((30.0, 40.0)));
        assert!(paint.contains("square(size: 50pt"), "{paint}");
        assert!(paint.contains("dx: -10pt, dy: -5pt"), "{paint}");
    }

    #[test]
    fn a_rectangle_runs_to_each_side_and_from_a_corner_to_two() {
        let mut gradient: ChartAreaGradient = plain(Some(GradientPathShape::Rectangle));
        let sides = |gradient: &ChartAreaGradient| {
            paint(gradient, Some((30.0, 40.0)))
                .matches("polygon(")
                .count()
        };
        assert_eq!(sides(&gradient), 4);
        gradient.focus = (0.0, 0.0);
        assert_eq!(sides(&gradient), 2);
    }

    #[test]
    fn a_translucent_rectangle_has_no_strokes_over_its_sides() {
        let mut gradient: ChartAreaGradient = plain(Some(GradientPathShape::Rectangle));
        assert!(paint(&gradient, Some((30.0, 40.0))).contains("stroke: 0.1pt + side"));
        gradient.stop_opacities = (0.5, 0.5);
        let paint: String = paint(&gradient, Some((30.0, 40.0)));
        assert!(
            paint.contains("stroke: none") && !paint.contains("0.1pt"),
            "{paint}"
        );
    }

    #[test]
    fn a_tiny_rectangle_is_radial() {
        let gradient: ChartAreaGradient = plain(Some(GradientPathShape::Rectangle));
        assert!(paint(&gradient, Some((3.0, 40.0))).starts_with("gradient.radial("));
    }

    #[test]
    fn two_colours_at_one_place_meet_in_an_edge() {
        let mut gradient: ChartAreaGradient = plain(None);
        gradient.stop_positions = (0.5, 0.5);
        let paint: String = paint(&gradient, None);
        assert_eq!(paint.matches(", 50%)").count(), 2, "{paint}");
    }

    #[test]
    fn marks_without_a_size_or_a_range_still_have_a_paint() {
        let mut gradient: ChartAreaGradient = plain(Some(GradientPathShape::Circle));
        gradient.stop_positions = (0.4, 0.4);
        // Both at one place: an edge there, not a blend.
        for size in [None, Some((0.0, 10.0)), Some((0.01, 10.0))] {
            let paint: String = paint(&gradient, size);
            assert!(paint.starts_with("gradient.radial("), "{paint}");
            assert!(paint.contains("0%)") && paint.contains("100%)"), "{paint}");
        }
    }
}
