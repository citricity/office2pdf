//! What a chart style draws automatic marks with on a slide: the shaded fills
//! and outlines of the theme, and the shadow each mark casts.

use super::*;
use crate::ir::{ChartAreaGradient, ChartMarkLook, ChartSeries, ChartStyleLook, Shadow};

/// How many layers a shadow's soft edge is built from, and how far the edge
/// reaches to either side of the mark's own, as a share of the blur radius.
const LAYERS: u8 = 6;
const EDGE_SHARE: f64 = 0.7;
/// A series of more marks than this has them too close for shadows to show.
const MAX_SHADED_MARKS: usize = 1_000;

/// The look of `color`, where it is one the chart gave the series.
fn look_of<'a>(series: &'a ChartSeries, color: &str) -> Option<&'a ChartMarkLook> {
    series
        .style_look
        .as_deref()
        .filter(|_| series.fill.is_none())?
        .marks
        .iter()
        .find(|mark| rgb(&mark.color) == color)
}

/// The gradient of a mark whose plain colour is `color`.
pub(super) fn gradient(series: &ChartSeries, color: Color) -> Option<ChartAreaGradient> {
    look_of(series, &rgb(&color)).and_then(|look| look.fill)
}

/// The paint of a mark whose plain colour is `color`.
pub(super) fn fill(series: &ChartSeries, color: &str, size: Option<(f64, f64)>) -> String {
    look_of(series, color)
        .and_then(|look| look.fill)
        .map_or_else(
            || color.to_string(),
            |gradient| chart_area_fill(&ChartAreaFill::Gradient(gradient), size),
        )
}

/// The colour of a line, or of a marker's outline, whose plain colour is
/// `color`.
pub(super) fn line(series: &ChartSeries, color: &str) -> String {
    look_of(series, color).map_or_else(|| color.to_string(), |look| rgb(&look.line))
}

/// The layers of the shadow `series`' marks cast: how far each reaches beyond
/// the mark, where it stands and its paint.
fn layers(series: &ChartSeries) -> Vec<(f64, (f64, f64), String)> {
    let Some(shadow) = series
        .style_look
        .as_deref()
        .filter(|_| series.values.len() <= MAX_SHADED_MARKS)
        .and_then(|look: &ChartStyleLook| look.shadow.as_ref())
    else {
        return Vec::new();
    };
    let Shadow {
        blur_radius,
        distance,
        direction,
        color,
        opacity,
    } = shadow;
    let turn: f64 = direction.to_radians();
    let shift: (f64, f64) = (distance * turn.cos(), distance * turn.sin());
    let reach: f64 = blur_radius.max(0.0) * EDGE_SHARE;
    let paint: String = rgb_with_alpha(
        color,
        (opacity.clamp(0.0, 1.0) * 255.0 / f64::from(LAYERS)).round() as u8,
    );
    (0..LAYERS)
        .map(|layer| {
            let along: f64 = (f64::from(layer) + 0.5) / f64::from(LAYERS);
            (reach * (2.0 * along - 1.0), shift, paint.clone())
        })
        .collect()
}

/// The shadow of a bar.
pub(super) fn write_rect_shadow(out: &mut String, series: &ChartSeries, rect: Plot) {
    for (beyond, (dx, dy), paint) in layers(series) {
        let (w, h): (f64, f64) = (rect.w + 2.0 * beyond, rect.h + 2.0 * beyond);
        if w <= 0.0 || h <= 0.0 {
            continue;
        }
        let _ = writeln!(
            out,
            "#place(top + left, dx: {}pt, dy: {}pt, rect(width: {}pt, height: {}pt, radius: {}pt, fill: {paint}, stroke: none))",
            format_f64(rect.x + dx - beyond),
            format_f64(rect.y + dy - beyond),
            format_f64(w),
            format_f64(h),
            format_f64(beyond.max(0.0).min(w.min(h) / 2.0)),
        );
    }
}

/// The shadow of a round mark, an ellipse with a hole of `hole` its size.
pub(super) fn write_disc_shadow(
    out: &mut String,
    series: &ChartSeries,
    (x, y): (f64, f64),
    (rx, ry): (f64, f64),
    hole: f64,
) {
    for (beyond, (dx, dy), paint) in layers(series) {
        let (rx, ry): (f64, f64) = (rx + beyond, ry + beyond);
        if rx <= 0.0 || ry <= 0.0 {
            continue;
        }
        if hole > 0.0 {
            // A ring as a thick circle.
            let inner: f64 = (rx - beyond) * hole - beyond;
            let band: f64 = (rx - inner.max(0.0)).max(0.0);
            let radius: f64 = rx - band / 2.0;
            let _ = writeln!(
                out,
                "#place(top + left, dx: {}pt, dy: {}pt, circle(radius: {}pt, fill: none, stroke: {}pt + {paint}))",
                format_f64(x + dx - radius),
                format_f64(y + dy - radius),
                format_f64(radius),
                format_f64(band),
            );
            continue;
        }
        let _ = writeln!(
            out,
            "#place(top + left, dx: {}pt, dy: {}pt, ellipse(width: {}pt, height: {}pt, fill: {paint}, stroke: none))",
            format_f64(x + dx - rx),
            format_f64(y + dy - ry),
            format_f64(2.0 * rx),
            format_f64(2.0 * ry),
        );
    }
}

/// The shadow of a line `width` wide along the curve `segments`.
pub(super) fn line_shadow(series: &ChartSeries, width: f64, segments: &str) -> String {
    let mut markup = String::new();
    for (beyond, (dx, dy), paint) in layers(series) {
        let width: f64 = width + 2.0 * beyond;
        if width > 0.0 {
            let _ = writeln!(
                markup,
                "#place(top + left, dx: {}pt, dy: {}pt, curve(stroke: {}pt + {paint}, {segments}))",
                format_f64(dx),
                format_f64(dy),
                format_f64(width),
            );
        }
    }
    markup
}

/// The shadow of a filled polygon: its layers are strokes of one shape.
pub(super) fn write_polygon_shadow(out: &mut String, series: &ChartSeries, corners: &[(f64, f64)]) {
    let points: String = corners
        .iter()
        .map(|(x, y)| format!("({}pt, {}pt)", format_f64(*x), format_f64(*y)))
        .collect::<Vec<String>>()
        .join(", ");
    for (beyond, (dx, dy), paint) in layers(series) {
        let edge: f64 = beyond.max(0.0) * 2.0;
        let _ = writeln!(
            out,
            "#place(top + left, dx: {}pt, dy: {}pt, polygon(fill: {paint}, stroke: {}pt + {paint}, {points}))",
            format_f64(dx),
            format_f64(dy),
            format_f64(edge),
        );
    }
}
