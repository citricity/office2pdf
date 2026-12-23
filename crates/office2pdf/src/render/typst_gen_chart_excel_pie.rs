//! Worksheet pies and doughnuts, laid out as Excel on Windows prints them.

use super::*;

/// Whether `chart` is a pie or a doughnut drawn here.
pub(super) fn lays_out(chart: &Chart) -> bool {
    matches!(chart_variant(chart), ChartVariant::PiePlot)
        && chart.of_pie.is_none()
        && chart
            .series
            .first()
            .is_some_and(|series| series.present_values().any(|value| value > 0.0))
}

/// A slice of the pie, its angles in radians clockwise of three o'clock.
struct Slice {
    index: usize,
    start: f64,
    sweep: f64,
}

impl Slice {
    fn middle(&self) -> f64 {
        self.start + self.sweep / 2.0
    }
}

fn slices(chart: &Chart, series: &crate::ir::ChartSeries, total: f64) -> Vec<Slice> {
    let mut start: f64 = -std::f64::consts::FRAC_PI_2
        + first_slice_offset_radians(chart)
        + chart
            .axis_details
            .pie_view
            .map_or(0.0, |view| view.turn_deg.to_radians());
    (0..series.values.len())
        .filter_map(|index| {
            let value: f64 = series.value_at_point(index).filter(|value| *value > 0.0)?;
            let sweep: f64 = value / total * std::f64::consts::TAU;
            let slice = Slice {
                index,
                start,
                sweep,
            };
            start += sweep;
            Some(slice)
        })
        .collect()
}

fn outline_stroke(series: &crate::ir::ChartSeries, index: usize) -> String {
    match series.point_outlines.get(index).copied().flatten() {
        Some(outline) => format!(
            "{}pt + {}",
            format_f64(outline.width_pt),
            chart_text_paint(&outline.color, outline.alpha)
        ),
        None => bar_outline_stroke(series),
    }
}

/// The path of a slice of `disc` round `centre`.
fn slice_path(centre: (f64, f64), disc: Disc, slice: &Slice) -> String {
    // Drawn on a circle, then flattened to the disc.
    let flat: f64 = disc.ry / disc.rx;
    let (outer, inner): (f64, f64) = (disc.rx, disc.rx * disc.hole);
    let pieces: usize = (slice.sweep / std::f64::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let step: f64 = slice.sweep / pieces as f64;
    let pair = |(x, y): (f64, f64)| {
        format!(
            "({}pt, {}pt)",
            format_f64(x),
            format_f64(centre.1 + (y - centre.1) * flat)
        )
    };
    let at = |radius: f64, angle: f64| -> (f64, f64) {
        (
            centre.0 + radius * angle.cos(),
            centre.1 + radius * angle.sin(),
        )
    };
    let arc = |path: &mut String, radius: f64, from: f64, step: f64| {
        let handle: f64 = 4.0 / 3.0 * (step / 4.0).tan() * radius;
        for piece in 0..pieces {
            let (a, b): (f64, f64) = (from + step * piece as f64, from + step * (piece + 1) as f64);
            let (start, end) = (at(radius, a), at(radius, b));
            let _ = write!(
                path,
                ", curve.cubic({}, {}, {})",
                pair((start.0 - handle * a.sin(), start.1 + handle * a.cos())),
                pair((end.0 + handle * b.sin(), end.1 - handle * b.cos())),
                pair(end)
            );
        }
    };
    let end: f64 = slice.start + slice.sweep;
    let whole: bool = slice.sweep > std::f64::consts::TAU - 1e-9;
    let mut path = String::new();
    if inner > 0.0 || !whole {
        if inner > 0.0 {
            let _ = write!(path, "curve.move({})", pair(at(inner, slice.start)));
        } else {
            let _ = write!(path, "curve.move({})", pair(centre));
        }
        let _ = write!(path, ", curve.line({})", pair(at(outer, slice.start)));
    } else {
        let _ = write!(path, "curve.move({})", pair(at(outer, slice.start)));
    }
    arc(&mut path, outer, slice.start, step);
    if inner > 0.0 {
        let _ = write!(path, ", curve.line({})", pair(at(inner, end)));
        arc(&mut path, inner, end, -step);
    }
    path.push_str(", curve.close(mode: \"straight\")");
    path
}

/// The legend's entries: one for each category.
fn legend_items(chart: &Chart, series: &crate::ir::ChartSeries) -> Vec<AxisLegendItem> {
    (0..chart.categories.len().max(series.values.len()))
        .map(|index| AxisLegendItem {
            series: 0,
            name: chart
                .categories
                .get(index)
                .map_or_else(|| (index + 1).to_string(), Clone::clone),
            color: slice_color(chart, series, index),
            by_point: true,
        })
        .collect()
}

fn slice_color(chart: &Chart, series: &crate::ir::ChartSeries, index: usize) -> String {
    category_color(
        series,
        index,
        &CHART_CATEGORY_COLORS,
        &chart.theme_accent_colors,
    )
}

/// Where a slice's label goes.
#[derive(Clone, Copy, PartialEq)]
enum Placement {
    Center,
    InsideEnd,
    Outside,
    /// Inside the slice where the label fits there, outside it otherwise.
    BestFit,
}

/// One data label: its lines, its box and where it goes.
struct Label {
    lines: Vec<String>,
    half_w: f64,
    half_h: f64,
    placement: Placement,
}

/// The pie as it lies on the page: a circle, or the ellipse and the depth of
/// a tilted one.
#[derive(Clone, Copy)]
struct Disc {
    rx: f64,
    ry: f64,
    /// The hole's share of the radius.
    hole: f64,
    depth: f64,
}

/// Draw a pie or a doughnut over a frame `(width, height)`.
pub(super) fn generate(out: &mut String, chart: &Chart, frame: (f64, f64)) {
    let Some(series) = chart.series.first() else {
        return;
    };
    let total: f64 = series.present_values().filter(|value| *value > 0.0).sum();
    let (frame_w, frame_h): (f64, f64) = frame;
    let title = ChartTitle::new(chart, frame_w);
    let legend: Option<Legend> = Legend::new(chart, legend_items(chart, series), frame);
    let (left, top, right, foot): (f64, f64, f64, f64) =
        legend.as_ref().map_or((0.0, 0.0, 0.0, 0.0), Legend::bands);
    let doughnut: bool = matches!(chart.chart_type, ChartType::Doughnut);
    let slices: Vec<Slice> = slices(chart, series, total);
    let labels: Vec<Option<Label>> = slices
        .iter()
        .map(|slice| label(chart, series, slice, total, frame_w))
        .collect();
    let stated: Option<Plot> =
        stated_plot_rect(chart, Some(frame), 0.0).map(|(x, y, w, h)| Plot { x, y, w, h });
    let area: Plot = stated.unwrap_or(Plot {
        x: left + PLOT_INSET_PT,
        y: title.band + top + PLOT_INSET_PT,
        w: frame_w - left - right - 2.0 * PLOT_INSET_PT,
        h: frame_h - title.band - top - foot - 2.0 * PLOT_INSET_PT,
    });
    // Labels that may stand outside take a fixed share of the pie.
    let outside: bool = labels
        .iter()
        .flatten()
        .any(|label| matches!(label.placement, Placement::Outside | Placement::BestFit));
    let share: f64 = if stated.is_none() && !doughnut && outside {
        OUTSIDE_LABEL_SHARE
    } else {
        1.0
    };
    let series_explosion: f64 = if doughnut {
        0.0
    } else {
        series.explosion.series
    };
    let disc: Disc = match chart.axis_details.pie_view {
        Some(view) => tilted_disc(view.elevation_deg, &area, share / (1.0 + series_explosion)),
        None => {
            let radius: f64 =
                area.w.min(area.h).max(MIN_PLOT_PT) / 2.0 * share / (1.0 + series_explosion);
            Disc {
                rx: radius,
                ry: radius,
                hole: doughnut_inner_radius(chart, radius).unwrap_or(0.0) / radius,
                depth: 0.0,
            }
        }
    };
    let centre: (f64, f64) = (area.x + area.w / 2.0, area.y + (area.h - disc.depth) / 2.0);
    let bounds: (f64, f64, f64, f64) = (0.5, 0.5, frame_w - 0.5, frame_h - 0.5);

    write_chart_area(out, chart, frame);
    let centres: Vec<(f64, f64)> = slices
        .iter()
        .map(|slice| {
            let explosion: f64 = series.explosion.for_point(slice.index);
            if doughnut {
                centre
            } else if disc.depth > 0.0 {
                (
                    centre.0 + explosion * disc.rx * slice.middle().cos(),
                    centre.1 + explosion * disc.ry * slice.middle().sin(),
                )
            } else {
                exploded_slice_centre(
                    (centre.0, centre.1, disc.rx),
                    (slice.start, slice.sweep),
                    (explosion, series_explosion),
                    bounds,
                )
            }
        })
        .collect();
    if let Some(view) = chart.axis_details.pie_view {
        // The slices at the back first, for the nearer ones to cover.
        let mut order: Vec<usize> = (0..slices.len()).collect();
        order.sort_by(|a, b| {
            let depth = |at: &usize| slices[*at].middle().sin();
            depth(a).total_cmp(&depth(b))
        });
        for at in &order {
            write_slice_walls(
                out,
                chart,
                series,
                &slices[*at],
                centres[*at],
                disc,
                view.elevation_deg,
            );
        }
        for at in order {
            write_slice(out, chart, series, &slices[at], centres[at], disc);
        }
    } else {
        for (slice, centre) in slices.iter().zip(&centres) {
            write_slice(out, chart, series, slice, *centre, disc);
        }
    }
    for ((slice, centre), label) in slices.iter().zip(&centres).zip(&labels) {
        if let Some(label) = label {
            write_label(out, chart, series, slice, (*centre, frame), disc, label);
        }
    }
    title.write(out, chart, frame);
    if let Some(legend) = &legend {
        legend.write(out, chart, frame, title.band);
    }
    write_chart_user_shapes(out, chart, frame, 0.0);
    write_chart_area_end(out, false);
}

fn write_slice(
    out: &mut String,
    chart: &Chart,
    series: &crate::ir::ChartSeries,
    slice: &Slice,
    centre: (f64, f64),
    disc: Disc,
) {
    let _ = writeln!(
        out,
        "#place(top + left, curve(fill: {}, stroke: {}, {}))",
        slice_color(chart, series, slice.index),
        outline_stroke(series, slice.index),
        slice_path(centre, disc, slice),
    );
}

/// How a pie tilted by `elevation_deg` fills `area`, as Excel draws it: the
/// height of its face and its depth, over its width, at five elevations.
fn tilted_disc(elevation_deg: f64, area: &Plot, share: f64) -> Disc {
    const VIEWS: [(f64, f64, f64); 6] = [
        (0.0, 0.0, 0.15),
        (15.0, 0.21, 0.1425),
        (30.0, 0.472, 0.116),
        (45.0, 0.695, 0.082),
        (60.0, 0.862, 0.0485),
        (90.0, 1.0, 0.0),
    ];
    let elevation: f64 = elevation_deg.abs().min(90.0);
    let (mut face, mut depth): (f64, f64) = (1.0, 0.0);
    for pair in VIEWS.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        if (from.0..=to.0).contains(&elevation) {
            let along: f64 = (elevation - from.0) / (to.0 - from.0);
            face = from.1 + (to.1 - from.1) * along;
            depth = from.2 + (to.2 - from.2) * along;
        }
    }
    let width: f64 = TILTED_PIE_SHARE * area.w.min(area.h / (face + depth)).max(MIN_PLOT_PT);
    Disc {
        rx: width * share / 2.0,
        ry: width * share * face / 2.0,
        hole: 0.0,
        // A pie without depth would draw as a flat one.
        depth: (width * share * depth).max(0.01),
    }
}

/// `color` darkened to `share` of its light.
fn shaded(color: &str, share: f64) -> String {
    let parts: Vec<f64> = color
        .strip_prefix("rgb(")
        .and_then(|rest| rest.strip_suffix(')'))
        .map(|rest| {
            rest.split(',')
                .filter_map(|part| part.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default();
    match parts[..] {
        [red, green, blue] => {
            let dim = |part: f64| (part * share).round().clamp(0.0, 255.0);
            format!("rgb({}, {}, {})", dim(red), dim(green), dim(blue))
        }
        _ => color.to_string(),
    }
}

/// The rim of a tilted pie's slice below its face, and its cut faces where
/// it stands apart from its neighbours.
fn write_slice_walls(
    out: &mut String,
    chart: &Chart,
    series: &crate::ir::ChartSeries,
    slice: &Slice,
    centre: (f64, f64),
    disc: Disc,
    elevation_deg: f64,
) {
    use std::f64::consts::{PI, TAU};
    let color: String = slice_color(chart, series, slice.index);
    if color == "none" {
        return;
    }
    let at = |angle: f64| {
        (
            centre.0 + disc.rx * angle.cos(),
            centre.1 + disc.ry * angle.sin(),
        )
    };
    let wall = |out: &mut String, edge: &[(f64, f64)], fill: &str| {
        let corners: Vec<String> = edge
            .iter()
            .copied()
            .chain(edge.iter().rev().map(|(x, y)| (*x, y + disc.depth)))
            .map(|(x, y)| format!("({}pt, {}pt)", format_f64(x), format_f64(y)))
            .collect();
        let _ = writeln!(
            out,
            "#place(top + left, polygon(fill: {fill}, {}))",
            corners.join(", ")
        );
    };
    let end: f64 = slice.start + slice.sweep;
    let apart: bool = series.explosion.for_point(slice.index) > 0.0;
    if apart && slice.sweep < TAU - 1e-9 {
        for angle in [slice.start, end] {
            wall(out, &[centre, at(angle)], &shaded(&color, CUT_FACE_SHADE));
        }
    }
    // The front half of the rim, lit from the left.
    let first: i32 = (slice.start / TAU).floor() as i32;
    for turn in first..=first + 2 {
        let front: f64 = f64::from(turn) * TAU;
        let (from, to): (f64, f64) = (slice.start.max(front), end.min(front + PI));
        if to - from < 1e-6 {
            continue;
        }
        let steps: usize = ((to - from) / RIM_STEP_RAD).ceil() as usize;
        let edge: Vec<(f64, f64)> = (0..=steps)
            .map(|step| at(from + (to - from) * step as f64 / steps as f64))
            .collect();
        let (right, left): (f64, f64) = (from.cos(), to.cos());
        let stops: Vec<String> = (0..=RIM_STOPS)
            .map(|stop| {
                let along: f64 = stop as f64 / RIM_STOPS as f64;
                let x: f64 = left + (right - left) * along;
                let light: f64 = 0.39
                    + (-0.42 * x + (0.46 - 0.01 * elevation_deg) * (1.0 - x * x).max(0.0).sqrt())
                        .max(0.0);
                format!(
                    "({}, {}%)",
                    shaded(&color, light),
                    format_f64(along * 100.0)
                )
            })
            .collect();
        wall(
            out,
            &edge,
            &format!("gradient.linear({})", stops.join(", ")),
        );
    }
}

/// The share of the pie labels outside it leave.
const OUTSIDE_LABEL_SHARE: f64 = 0.86;
/// From the pie's edge to the box of a label outside it, and to that of one
/// inside.
const OUTSIDE_LABEL_GAP_PT: f64 = 4.2;
const INSIDE_LABEL_GAP_PT: f64 = 3.6;
/// The widest a label's box grows, as a share of the chart.
const LABEL_WRAP_SHARE: f64 = 0.2;
/// How much of its area a tilted pie fills.
const TILTED_PIE_SHARE: f64 = 0.972;
/// The light on a slice's cut face.
const CUT_FACE_SHADE: f64 = 0.45;
/// How finely the rim of a tilted pie is drawn and shaded.
const RIM_STEP_RAD: f64 = 0.05;
const RIM_STOPS: usize = 8;

fn label_face<'a>(chart: &'a Chart, series: &'a crate::ir::ChartSeries) -> Face<'a> {
    Face::new(
        part_face(chart, &series.data_labels.typeface),
        chart
            .text_style
            .resolved_bold(series.data_labels.text_style)
            .unwrap_or(false),
        data_label_text_pt(chart, &series.data_labels),
    )
}

fn label(
    chart: &Chart,
    series: &crate::ir::ChartSeries,
    slice: &Slice,
    total: f64,
    frame_w: f64,
) -> Option<Label> {
    let text: String = data_label_text(chart, series, slice.index, total)?;
    let face: Face = label_face(chart, series);
    let room: f64 = frame_w * LABEL_WRAP_SHARE - TITLE_PADDING_PT;
    let lines: Vec<String> = text
        .split('\n')
        .flat_map(|line| wrapped_at_spaces(line, room, &|part| face.width(part)))
        .collect();
    let labels: &crate::ir::DataLabels = &series.data_labels;
    Some(Label {
        half_w: (face.widest(&lines) + TITLE_PADDING_PT) / 2.0,
        half_h: lines.len() as f64 * face.line / 2.0 + 1.0,
        lines,
        placement: match labels.position {
            _ if !labels.position_stated => Placement::BestFit,
            DataLabelPosition::OutsideEnd => Placement::Outside,
            DataLabelPosition::InsideEnd => Placement::InsideEnd,
            _ => Placement::Center,
        },
    })
}

/// Whether a label centred at `at` from the pie's centre stays between the
/// sides of its slice.
fn fits_in_slice(slice: &Slice, disc: Disc, label: &Label, at: (f64, f64)) -> bool {
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .all(|(side, end)| {
            let x: f64 = (at.0 + side * (label.half_w - TITLE_PADDING_PT / 2.0)) / disc.rx;
            let y: f64 = (at.1 + end * label.half_h) / disc.ry;
            let turn: f64 = (y.atan2(x) - slice.start).rem_euclid(std::f64::consts::TAU);
            turn <= slice.sweep
        })
}

/// The middle of `label`, moved from `(dx, dy)` off the pie's `centre` where
/// its box would leave the chart: down or up into it, and sideways clear of
/// the pie again.
fn kept_on_chart(
    (dx, dy): (f64, f64),
    centre: (f64, f64),
    disc: Disc,
    label: &Label,
    frame: (f64, f64),
) -> (f64, f64) {
    let within = |at: f64, half: f64, extent: f64| at.min(extent - half).max(half);
    let y: f64 = within(centre.1 + dy, label.half_h, frame.1) - centre.1;
    let mut x: f64 = dx;
    if (y - dy).abs() > 1e-6 {
        // The pie's half width at the label's inner edge.
        let level: f64 = ((y.abs() - label.half_h).max(0.0) / disc.ry).min(1.0);
        let clear: f64 =
            disc.rx * (1.0 - level * level).sqrt() + label.half_w + OUTSIDE_LABEL_GAP_PT;
        x = clear.max(dx.abs()).copysign(dx);
    }
    (within(centre.0 + x, label.half_w, frame.0) - centre.0, y)
}

fn write_label(
    out: &mut String,
    chart: &Chart,
    series: &crate::ir::ChartSeries,
    slice: &Slice,
    (centre, frame): ((f64, f64), (f64, f64)),
    disc: Disc,
    label: &Label,
) {
    let face: Face = label_face(chart, series);
    let (ux, uy): (f64, f64) = (slice.middle().cos(), slice.middle().sin());
    let middle: f64 = (1.0 + disc.hole) / 2.0;
    let at_middle: (f64, f64) = (middle * disc.rx * ux, middle * disc.ry * uy);
    // An inside label stands off the edge along the slice's middle.
    let reach: f64 = (label.half_w / ux.abs().max(1e-6)).min(label.half_h / uy.abs().max(1e-6))
        + INSIDE_LABEL_GAP_PT;
    let inside: (f64, f64) = ((disc.rx - reach) * ux, (disc.ry - reach) * uy);
    // An outside one stands beside it, or above or under it near the poles.
    let outside: (f64, f64) = (
        (disc.rx + OUTSIDE_LABEL_GAP_PT) * ux + label.half_w * (3.2 * ux).clamp(-1.0, 1.0),
        (disc.ry + OUTSIDE_LABEL_GAP_PT) * uy
            + label.half_h * uy
            + if uy > 0.0 { disc.depth } else { 0.0 },
    );
    let (dx, dy): (f64, f64) = match label.placement {
        _ if disc.hole > 0.0 => at_middle,
        Placement::Center => at_middle,
        Placement::InsideEnd => inside,
        Placement::Outside => outside,
        Placement::BestFit if fits_in_slice(slice, disc, label, inside) => inside,
        Placement::BestFit => outside,
    };
    let (dx, dy): (f64, f64) = kept_on_chart((dx, dy), centre, disc, label, frame);
    let above: f64 = label.lines.len().saturating_sub(1) as f64 * face.line / 2.0;
    let first: f64 = centre.1 + dy - above + face.seat();
    let attrs: String = with_part_face(
        chart_axis_text_attrs(chart, series.data_labels.text_style),
        chart,
        &series.data_labels.typeface,
    );
    for (number, line) in label.lines.iter().enumerate() {
        write_text(
            out,
            (centre.0 + dx, first + number as f64 * face.line),
            Anchor::Center,
            face.width(line),
            face.size,
            &attrs,
            &escape_typst(line),
        );
    }
}
