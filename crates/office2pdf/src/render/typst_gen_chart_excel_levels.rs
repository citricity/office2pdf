//! The outer levels of a category axis: each groups the categories of the
//! level inside it, in a band of its own between rules.

use super::*;

/// Between a level's labels and the rule beyond them, and between the last
/// level and the chart area's edge.
const BAND_TRAIL_PT: f64 = 0.75;
const EDGE_PT: f64 = 5.0;

/// The room the labels take under the plot: the innermost level's, `lines` of
/// text each, and one line for every level around it.
pub(super) fn foot_band(levels: usize, face: &Face, lines: usize) -> f64 {
    EDGE_PT + inner_depth(face, lines) + levels as f64 * inner_depth(face, 1)
}

fn inner_depth(face: &Face, lines: usize) -> f64 {
    face.drop() + face.descent + BAND_TRAIL_PT + lines.saturating_sub(1) as f64 * face.line
}

/// The room beside the plot of a bar chart, whose outer levels read upwards.
pub(super) fn side_band(levels: usize, face: &Face, widest: f64) -> f64 {
    EDGE_PT + face.clearance() + widest + BAND_TRAIL_PT + levels as f64 * side_depth(face)
}

fn side_depth(face: &Face) -> f64 {
    face.clearance() + face.ascent + face.descent + BAND_TRAIL_PT
}

/// The groups of one level: the first category of each, the one after its
/// last, and its name.
fn groups(level: &[(usize, String)], count: usize) -> Vec<(usize, usize, &str)> {
    level
        .iter()
        .enumerate()
        .map(|(at, (first, name))| {
            let end: usize = level.get(at + 1).map_or(count, |(next, _)| *next);
            (*first, end.min(count), name.as_str())
        })
        .filter(|(first, end, _)| first < end)
        .collect()
}

/// Rule the bands off and name the outer groups. `inner` is what the
/// innermost labels take: the lines of the tallest, or the widest's width.
pub(super) fn write(
    out: &mut String,
    chart: &Chart,
    face: &Face,
    plot: Plot,
    horizontal: bool,
    inner: f64,
) {
    let count: usize = chart.categories.len().max(1);
    let attrs: String = chart_category_text_attrs(chart);
    let stroke: Option<String> = chart_chrome_stroke(chart.category_axis_line);
    let along = |index: usize| -> f64 {
        let share: f64 = index as f64 / count as f64;
        let share: f64 = if chart.axis_details.pose.category_reversed {
            1.0 - share
        } else {
            share
        };
        if horizontal {
            plot.bottom() - share * plot.h
        } else {
            plot.x + share * plot.w
        }
    };
    let rule = |out: &mut String, index: usize, from: f64, to: f64| {
        if let Some(stroke) = &stroke {
            let at: f64 = along(index);
            let (from, to) = if horizontal {
                ((from, at), (to, at))
            } else {
                ((at, from), (at, to))
            };
            write_rule(out, from, to, stroke);
        }
    };
    let mut edge: f64 = if horizontal {
        let edge: f64 = plot.x - (face.clearance() + inner + BAND_TRAIL_PT);
        for index in 0..=count {
            rule(out, index, plot.x, edge);
        }
        edge
    } else {
        let edge: f64 = plot.bottom() + inner_depth(face, inner as usize);
        for index in 0..=count {
            rule(out, index, plot.bottom(), edge);
        }
        edge
    };
    for level in &chart.axis_details.category_levels {
        let next: f64 = if horizontal {
            edge - side_depth(face)
        } else {
            edge + inner_depth(face, 1)
        };
        let groups: Vec<(usize, usize, &str)> = groups(level, count);
        for (first, _, _) in &groups {
            rule(out, *first, edge, next);
        }
        rule(out, count, edge, next);
        for (first, end, name) in groups.into_iter().filter(|(_, _, name)| !name.is_empty()) {
            let middle: f64 = (along(first) + along(end)) / 2.0;
            if horizontal {
                write_turned_text(
                    out,
                    (edge - face.clearance() - face.descent, middle),
                    -90.0,
                    Anchor::Center,
                    (face.width(name), face.size),
                    &attrs,
                    &escape_category_axis_label(name),
                );
            } else {
                write_text(
                    out,
                    (middle, edge + face.drop()),
                    Anchor::Center,
                    face.width(name),
                    face.size,
                    &attrs,
                    &escape_category_axis_label(name),
                );
            }
        }
        edge = next;
    }
}
