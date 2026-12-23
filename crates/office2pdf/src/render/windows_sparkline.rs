//! Sparklines as Excel on Windows prints them.
//!
//! It draws each one as a picture with a clear background over its whole
//! cell, at 200 dots per inch whatever the print scale. All measures here
//! are in sheet points, read off its exports of probe workbooks (a Calibri
//! 11 sheet, twelve or fewer points, at 100% and 50%).

use std::io::Cursor;

use crate::ir::{Color, SparklineInfo, SparklineKind};

const DOTS_PER_PT: f64 = 200.0 / 72.0;
/// Room left at each side, and above and below, of the points.
const SIDE_MARGIN_PT: f64 = 1.5;
const VERTICAL_MARGIN_PT: f64 = 3.0;
/// A column leaves this share of its point's room clear on either side.
const COLUMN_GAP: f64 = 1.0 / 7.0;
const AXIS_WIDTH_PT: f64 = 0.95;
/// Half a marker's diagonal at the line weights measured, both in points;
/// lighter lines keep the first and heavier ones the last.
const MARKER_REACH: [(f64, f64); 5] = [(1.0, 1.4), (1.5, 1.9), (2.25, 3.0), (3.0, 3.5), (6.0, 5.0)];
const SAMPLES: u32 = 4;

/// What a sparkline is painted with, in dots, later marks over earlier.
enum Mark {
    /// `left, top, right, bottom`.
    Box([f64; 4]),
    Line {
        points: Vec<(f64, f64)>,
        reach: f64,
    },
    Diamond {
        centre: (f64, f64),
        reach: f64,
    },
}

impl Mark {
    fn covers(&self, x: f64, y: f64) -> bool {
        match self {
            Mark::Box([left, top, right, bottom]) => {
                x >= *left && x < *right && y >= *top && y < *bottom
            }
            Mark::Line { points, reach } => {
                let last = points.len().saturating_sub(2);
                // The points run from left to right, so only the segments
                // that come within reach of `x` can cover it.
                let from = points.partition_point(|point| point.0 < x - reach);
                let to = points.partition_point(|point| point.0 <= x + reach);
                let near = from.saturating_sub(1)..=to.min(last);
                near.filter_map(|index| Some((index, points.get(index..index + 2)?)))
                    .any(|(index, pair)| {
                        let [(ax, ay), (bx, by)] = [pair[0], pair[1]];
                        let (dx, dy) = (bx - ax, by - ay);
                        let along = ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy);
                        // The line's two ends are cut square; its corners join.
                        if (index == 0 && along < 0.0) || (index == last && along > 1.0) {
                            return false;
                        }
                        let along = along.clamp(0.0, 1.0);
                        (x - ax - along * dx).hypot(y - ay - along * dy) <= *reach
                    })
            }
            Mark::Diamond { centre, reach } => {
                (x - centre.0).abs() + (y - centre.1).abs() <= *reach
            }
        }
    }

    /// The dots the mark may touch: `left, top, right, bottom`.
    fn bounds(&self) -> [f64; 4] {
        match self {
            Mark::Box(edges) => *edges,
            Mark::Line { points, reach } => points.iter().fold(
                [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
                |[left, top, right, bottom], (x, y)| {
                    [
                        left.min(x - reach),
                        top.min(y - reach),
                        right.max(x + reach),
                        bottom.max(y + reach),
                    ]
                },
            ),
            Mark::Diamond { centre, reach } => [
                centre.0 - reach,
                centre.1 - reach,
                centre.0 + reach,
                centre.1 + reach,
            ],
        }
    }
}

/// The most points marked or drawn as columns: a cell is a few hundred dots
/// wide, so of any more only every so many show.
const MOST_MARKS: usize = 10_000;

fn marker_reach_pt(line_weight_pt: f64) -> f64 {
    let (mut below, mut reach) = MARKER_REACH[0];
    for (weight, at) in MARKER_REACH {
        if line_weight_pt <= weight {
            let share = if weight > below {
                ((line_weight_pt - below) / (weight - below)).max(0.0)
            } else {
                1.0
            };
            return reach + (at - reach) * share;
        }
        (below, reach) = (weight, at);
    }
    reach
}

/// The marks of `sparkline` in a cell of `width_pt` by `height_pt`, in
/// sheet points; `dots` is the dots a sheet point prints as.
fn marks(
    sparkline: &SparklineInfo,
    width_pt: f64,
    height_pt: f64,
    dots: f64,
) -> Vec<(Mark, Color)> {
    let values: &[Option<f64>] = &sparkline.values;
    let present = || values.iter().flatten().copied();
    let lowest: f64 = sparkline
        .minimum
        .unwrap_or_else(|| present().fold(f64::INFINITY, f64::min));
    let highest: f64 = sparkline
        .maximum
        .unwrap_or_else(|| present().fold(f64::NEG_INFINITY, f64::max));
    let pitch: f64 = (width_pt - 2.0 * SIDE_MARGIN_PT) / values.len().max(1) as f64;
    // A cell no wider than the margins has no room for a sparkline.
    if pitch <= 0.0 {
        return Vec::new();
    }
    let (top, bottom): (f64, f64) = (VERTICAL_MARGIN_PT, height_pt - VERTICAL_MARGIN_PT);
    let height_of = |value: f64| -> f64 {
        let share = if highest > lowest {
            (value.clamp(lowest, highest) - lowest) / (highest - lowest)
        } else if value == 0.0 {
            0.5
        } else {
            1.0
        };
        bottom - (bottom - top) * share
    };
    let slot = |index: usize| SIDE_MARGIN_PT + pitch * index as f64;
    let colour = |index: usize| {
        sparkline
            .point_colors
            .get(index)
            .copied()
            .flatten()
            .unwrap_or(sparkline.color)
    };

    let stride: usize = values.len().div_ceil(MOST_MARKS).max(1);
    let mut marks: Vec<(Mark, Color)> = Vec::new();
    let mut axis: Option<(Mark, Color)> = sparkline.axis_color.and_then(|color| {
        let y = match sparkline.kind {
            SparklineKind::WinLoss => (top + bottom) / 2.0,
            _ => height_of(0.0),
        };
        (lowest < 0.0 && highest > 0.0).then_some((
            Mark::Box([
                SIDE_MARGIN_PT * dots,
                (y - AXIS_WIDTH_PT / 2.0) * dots,
                (width_pt - SIDE_MARGIN_PT) * dots,
                (y + AXIS_WIDTH_PT / 2.0) * dots,
            ]),
            color,
        ))
    });

    if sparkline.kind == SparklineKind::Line {
        marks.extend(axis.take());
        let point = |index: usize, value: f64| {
            ((slot(index) + pitch / 2.0) * dots, height_of(value) * dots)
        };
        let mut run: Vec<(f64, f64)> = Vec::new();
        // A missing value ends one line and starts the next.
        for (index, value) in values.iter().copied().chain([None]).enumerate() {
            match value {
                Some(value) => run.push(point(index, value)),
                None if sparkline.spans_gaps && index < values.len() => {}
                None => {
                    let points = std::mem::take(&mut run);
                    if points.len() > 1 {
                        let reach = sparkline.line_weight_pt / 2.0 * dots;
                        marks.push((Mark::Line { points, reach }, sparkline.color));
                    }
                }
            }
        }
        let reach = marker_reach_pt(sparkline.line_weight_pt) * dots;
        for (index, value) in values.iter().enumerate().step_by(stride) {
            if let Some(value) = value
                && let Some(color) = sparkline.point_colors.get(index).copied().flatten()
            {
                let centre = point(index, *value);
                marks.push((Mark::Diamond { centre, reach }, color));
            }
        }
        return marks;
    }

    let middle: f64 = (top + bottom) / 2.0;
    for (index, value) in values.iter().enumerate().step_by(stride) {
        let Some(value) = value.filter(|value| *value != 0.0) else {
            continue;
        };
        let (from, to): (f64, f64) = match (sparkline.kind, value > 0.0) {
            (SparklineKind::WinLoss, true) => (middle, top),
            (SparklineKind::WinLoss, false) => (middle, bottom),
            // Equal values all fill the room, up or down.
            (_, up) if highest <= lowest => {
                if up {
                    (bottom, top)
                } else {
                    (top, bottom)
                }
            }
            _ => (height_of(0.0), height_of(value)),
        };
        let (upper, lower): (f64, f64) = (from.min(to) * dots, from.max(to) * dots);
        // A column that reaches nowhere prints as a hairline.
        let lower: f64 = if lower - upper < 1.0 {
            upper.floor() + 1.0
        } else {
            lower
        };
        let upper: f64 = upper.min(lower - 1.0);
        marks.push((
            Mark::Box([
                (slot(index) + pitch * COLUMN_GAP) * dots,
                upper,
                (slot(index) + pitch * (1.0 - COLUMN_GAP)) * dots,
                lower,
            ]),
            colour(index),
        ));
    }
    marks.extend(axis);
    marks
}

/// `sparkline` as a PNG for a cell of `width_pt` by `height_pt` in sheet
/// points, printed at `scale`; `None` when it draws nothing.
pub(super) fn png(
    sparkline: &SparklineInfo,
    width_pt: f64,
    height_pt: f64,
    scale: f64,
) -> Option<Vec<u8>> {
    let dots: f64 = DOTS_PER_PT * scale;
    let width: u32 = (width_pt * dots).round().max(1.0) as u32;
    let height: u32 = (height_pt * dots).round().max(1.0) as u32;
    let marks = marks(sparkline, width_pt, height_pt, dots);
    if marks.is_empty() {
        return None;
    }
    let mut image = image::RgbaImage::new(width, height);
    for (mark, color) in &marks {
        let [left, top, right, bottom] = mark.bounds();
        let span = |from: f64, to: f64, limit: u32| {
            (from.floor().max(0.0) as u32)..(to.ceil().max(0.0) as u32).min(limit)
        };
        for y in span(top, bottom, height) {
            for x in span(left, right, width) {
                let covered: u32 = (0..SAMPLES * SAMPLES)
                    .filter(|sample| {
                        let at = |sample: u32| (f64::from(sample) + 0.5) / f64::from(SAMPLES);
                        mark.covers(
                            f64::from(x) + at(sample % SAMPLES),
                            f64::from(y) + at(sample / SAMPLES),
                        )
                    })
                    .count() as u32;
                if covered > 0 {
                    let alpha = (covered * 255 / (SAMPLES * SAMPLES)) as u8;
                    let ink = image::Rgba([color.r, color.g, color.b, alpha]);
                    image::Pixel::blend(image.get_pixel_mut(x, y), &ink);
                }
            }
        }
    }
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    Some(bytes.into_inner())
}

#[cfg(test)]
#[path = "windows_sparkline_tests.rs"]
mod tests;
