//! Bubble charts as Excel on Windows draws them: how large a bubble is, and
//! how far the automatic axes stand back from the points to hold them.

use super::*;
use crate::ir::{ChartSeries, ChartValueAxisRole};

/// How far each end of an automatic axis stands back at a bubble scale of
/// 100, as a share of what the points span.
const REACH_SHARE: f64 = 0.15;
/// The same on a slide: a point at 2.58 of an axis from zero ends it at 3.5,
/// and one at 2.57 at 3.
const SLIDE_REACH_SHARE: f64 = 1.0 / 6.0;
/// What the plots leave of the chart that a bubble is measured by.
const MARGIN_PT: f64 = 10.0;
/// The span of an axis whose series state sizes and no places.
const PLACELESS_REACH: f64 = 1.2;
/// Data whose lower end is within this share of its upper leaves zero out.
const ZERO_SHARE: f64 = 5.0 / 6.0;
/// The largest `c:bubbleScale` the schema allows, over 100.
const MAX_SCALE: f64 = 3.0;

fn scale_of(chart: &Chart) -> f64 {
    let stated: f64 = chart.axis_details.bubbles.scale_percent.unwrap_or(100.0) / 100.0;
    if stated.is_finite() {
        stated.clamp(0.0, MAX_SCALE)
    } else {
        1.0
    }
}

/// How many points a series of sizes alone has: one that states no values,
/// which keeps its axes and draws nothing.
pub(super) fn placeless_points(chart: &Chart, series: &ChartSeries) -> usize {
    if is_bubble_chart(chart) && series.values.is_empty() {
        series.bubble_sizes.len()
    } else {
        0
    }
}

/// The scale of the axis `role`, its unit coarsened until its labels fit
/// `run`. The points of an automatic end stand clear of it by a share of what
/// they span, which counts from zero when the axis does.
pub(super) fn value_scale(
    chart: &Chart,
    role: ChartValueAxisRole,
    run: ValueAxisRun,
) -> ValueScale {
    let values = || {
        axis_series(chart, role)
            .flat_map(|series| series.present_values())
            .filter(|value| value.is_finite())
    };
    let (min, max): (f64, f64) = if values().next().is_some() {
        (
            values().fold(f64::INFINITY, f64::min),
            values().fold(f64::NEG_INFINITY, f64::max),
        )
    } else {
        (0.0, PLACELESS_REACH)
    };
    // Whether the axis starts, or ends, at zero.
    let from_zero: bool = min >= 0.0 && (min == max || min <= max * ZERO_SHARE);
    let to_zero: bool = max <= 0.0;
    let span: f64 = if to_zero {
        -min
    } else if from_zero {
        max
    } else {
        max - min
    };
    let span: f64 = if span.is_finite() && span > 0.0 {
        span
    } else {
        1.0
    };
    let on_slide: bool = chart.axis_details.on_slide;
    let share: f64 = if on_slide {
        SLIDE_REACH_SHARE
    } else {
        REACH_SHARE
    };
    let reach: f64 = share * scale_of(chart) * span;
    let low: f64 = min - reach;
    // An end that falls on zero itself is pushed out a unit further.
    let low: f64 = if low.abs() < 1e-9 * span {
        if on_slide { 0.0 } else { -1e-8 * span }
    } else if from_zero {
        low.min(0.0)
    } else {
        low
    };
    let high: f64 = if to_zero { 0.0 } else { max + reach };

    let (stated_min, stated_max, stated_unit) = stated_value_axis_scaling(chart, role);
    let stated = |bound: Option<f64>| bound.filter(|value| value.is_finite());
    let (stated_min, stated_max) = (stated(stated_min), stated(stated_max));
    let from: f64 = stated_min.unwrap_or(low);
    let to: f64 = stated_max.unwrap_or(high);
    let extent: f64 = to - from;
    if !(extent.is_finite() && extent > 0.0) {
        return ValueScale::plain(0.0, 1.0, 0.2);
    }
    let step: f64 = stated(stated_unit)
        .filter(|unit| *unit > 0.0)
        .unwrap_or_else(|| {
            if stated_max.is_some() {
                return stated_interval_unit(extent);
            }
            let magnitude: f64 = 10f64.powf(extent.log10().floor());
            MAJOR_UNIT_FRACTIONS
                .iter()
                .find(|(upper, _)| extent / magnitude < *upper)
                .map_or(1.0, |(_, fraction)| *fraction)
                * magnitude
        });
    let scale = ValueScale::plain(
        stated_min.unwrap_or_else(|| (low / step + 1e-9).floor() * step),
        stated_max.unwrap_or_else(|| (high / step - 1e-9).ceil() * step),
        step,
    );
    if !(scale.min.is_finite() && scale.max.is_finite() && scale.step > 0.0) {
        return ValueScale::plain(0.0, 1.0, 0.2);
    }
    thinned_for_label_density(chart, role, scale, (low, high), run)
}

/// How large the bubbles of a chart are.
pub(super) struct Radii<'a> {
    bubbles: &'a crate::ir::ChartBubbles,
    /// The largest size there is, and the width of its bubble.
    largest: f64,
    widest: f64,
}

impl<'a> Radii<'a> {
    /// The largest bubble of `chart` is as wide as a share of the shorter side
    /// of `room`, what the title, the legend and the axis titles leave of it.
    pub(super) fn new(chart: &'a Chart, room: (f64, f64)) -> Self {
        let bubbles: &crate::ir::ChartBubbles = &chart.axis_details.bubbles;
        let share: f64 = 0.3 * scale_of(chart);
        Radii {
            bubbles,
            largest: (chart.series.iter())
                .flat_map(|series| series.bubble_sizes.iter().copied())
                .filter_map(|size| shown(bubbles, size))
                .fold(0.0, f64::max),
            widest: (room.0.min(room.1) - MARGIN_PT).max(0.0) * share / (1.0 + share),
        }
    }

    /// The radius of one bubble, if it is drawn.
    pub(super) fn of(&self, series: &ChartSeries, index: usize) -> Option<f64> {
        let part: f64 = match series.bubble_sizes.get(index).copied() {
            Some(size) if size.is_finite() => shown(self.bubbles, size)? / self.largest,
            _ => 1.0,
        };
        let part: f64 = if self.bubbles.by_width {
            part
        } else {
            part.sqrt()
        };
        Some(self.widest / 2.0 * part)
    }
}

/// The size a bubble shows, if any.
fn shown(bubbles: &crate::ir::ChartBubbles, size: f64) -> Option<f64> {
    let size: f64 = if bubbles.show_negative {
        size.abs()
    } else {
        size
    };
    (size.is_finite() && size > 0.0).then_some(size)
}

/// Draw the bubbles of series `at`.
pub(super) fn write_series(
    out: &mut String,
    chart: &Chart,
    (at, series): (usize, &ChartSeries),
    color: &str,
    room: (f64, f64),
    position: impl Fn(usize) -> Option<(f64, f64)>,
) {
    let radii = Radii::new(chart, room);
    for index in 0..series.values.len() {
        let (Some((x, y)), Some(radius)) = (position(index), radii.of(series, index)) else {
            continue;
        };
        let fill: String = match series_fill(series, at, index, &chart.theme_accent_colors) {
            fill if fill == "none" => color.to_string(),
            fill => point_paint(series, index, &fill, Some((2.0 * radius, 2.0 * radius))),
        };
        look::write_disc_shadow(out, series, (x, y), (radius, radius), 0.0);
        let _ = writeln!(
            out,
            "#place(top + left, dx: {}pt, dy: {}pt, circle(radius: {}pt, fill: {fill}, stroke: {}))",
            format_f64(x - radius),
            format_f64(y - radius),
            format_f64(radius),
            pie::outline_stroke(series, index),
        );
    }
}
