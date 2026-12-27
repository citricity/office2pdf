//! Worksheet pies and doughnuts, laid out as Excel on Windows prints them.

use super::*;

/// Whether `chart` is a pie or a doughnut drawn here.
pub(super) fn lays_out(chart: &Chart) -> bool {
    matches!(chart_variant(chart), ChartVariant::PiePlot)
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

    /// The slice as it shows on a tilted pie whose back half looks shorter
    /// than its front, by this share of the ellipse's half height.
    fn foreshortened(&self, share: f64) -> Slice {
        use std::f64::consts::TAU;
        let seen = |angle: f64| -> f64 {
            let (sin, cos) = angle.sin_cos();
            let shown: f64 = (sin - share).atan2(cos * (1.0 - share * share).sqrt());
            shown + TAU * ((angle - shown) / TAU).round()
        };
        let start: f64 = seen(self.start);
        Slice {
            index: self.index,
            start,
            sweep: if self.sweep > TAU - 1e-9 {
                self.sweep
            } else {
                seen(self.start + self.sweep) - start
            },
        }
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

pub(super) fn outline_stroke(series: &crate::ir::ChartSeries, index: usize) -> String {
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
            let _ = write!(
                path,
                "curve.move({})",
                pair((centre.0, centre.1 - disc.apex / flat))
            );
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
            point: index,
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
struct Label<'a> {
    drawn: labels::PointLabel<'a>,
    half_w: f64,
    half_h: f64,
    placement: Placement,
}

impl Label<'_> {
    /// The height of the lines after the first.
    fn lower_lines_pt(&self) -> f64 {
        self.drawn.lower_lines_pt()
    }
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
    /// How far above the ellipse's middle a tilted pie's own middle shows: its
    /// back half looks shorter than the front.
    apex: f64,
}

impl Disc {
    /// The same disc seen `scale` times as large.
    fn scaled(self, scale: f64) -> Self {
        Disc {
            rx: self.rx * scale,
            ry: self.ry * scale,
            depth: self.depth * scale,
            apex: self.apex * scale,
            ..self
        }
    }
}

/// Draw a pie or a doughnut over a frame `(width, height)`.
pub(super) fn generate(out: &mut String, chart: &Chart, frame: (f64, f64)) {
    let Some(series) = chart.series.first() else {
        return;
    };
    let total: f64 = series.present_values().filter(|value| *value > 0.0).sum();
    if let Some(of_pie) = chart.of_pie.as_ref() {
        return generate_of_pie(out, chart, series, of_pie, total, frame);
    }
    let (frame_w, frame_h): (f64, f64) = frame;
    let title = ChartTitle::new(chart, frame_w);
    let legend: Option<Legend> = Legend::new(chart, legend_items(chart, series), frame);
    let (left, top, right, foot): (f64, f64, f64, f64) =
        legend.as_ref().map_or((0.0, 0.0, 0.0, 0.0), Legend::bands);
    let doughnut: bool = matches!(chart.chart_type, ChartType::Doughnut);
    let slices: Vec<Slice> = slices(chart, series, total);
    let percents: Vec<f64> = whole_percents(series, series.values.len(), total);
    let labels: Vec<Option<Label>> = slices
        .iter()
        .map(|slice| label(chart, series, slice, (total, &percents), frame))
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
    // PowerPoint treats a labelled ring as such a pie; Excel leaves it whole.
    let outside: bool = if doughnut {
        chart.axis_details.on_slide && labels.iter().any(Option::is_some)
    } else {
        outside
    };
    let share: f64 = if stated.is_none() && outside {
        OUTSIDE_LABEL_SHARE
    } else {
        1.0
    };
    // Excel leaves a ring whole; PowerPoint takes its pieces apart as well.
    let whole: bool = doughnut && !(chart.axis_details.on_slide && chart.series.len() == 1);
    let series_explosion: f64 = if whole { 0.0 } else { series.explosion.series };
    let disc: Disc = match chart.axis_details.pie_view {
        Some(view) => tilted_disc(view, &area, share, tilted_shift(series_explosion)),
        None => {
            let side: f64 = area.w.min(area.h).max(MIN_PLOT_PT);
            // On a slide labels outside take an eighth of the room before its
            // margin.
            let side: f64 = if share < 1.0 && chart.axis_details.on_slide {
                (OUTSIDE_LABEL_ROOM * (side + 2.0 * PLOT_INSET_PT) - 2.0 * PLOT_INSET_PT)
                    .max(MIN_PLOT_PT.min(side))
            } else {
                side * share
            };
            let radius: f64 = side / 2.0 / (1.0 + series_explosion);
            Disc {
                rx: radius,
                ry: radius,
                hole: doughnut_inner_radius(chart, radius).unwrap_or(0.0) / radius,
                depth: 0.0,
                apex: 0.0,
            }
        }
    };
    let centre: (f64, f64) = (area.x + area.w / 2.0, area.y + (area.h - disc.depth) / 2.0);
    let bounds: (f64, f64, f64, f64) = (0.5, 0.5, frame_w - 0.5, frame_h - 0.5);

    write_chart_area(out, chart, frame);
    let tilted: bool = disc.depth > 0.0;
    // How a tilted pie's own angles show, and how large each slice does.
    let foreshortening: f64 = disc.apex / disc.ry;
    let scales: Vec<f64> = slices
        .iter()
        .map(|slice| {
            let shift: f64 = tilted_shift(series.explosion.for_point(slice.index));
            1.0 / (1.0 - foreshortening * shift * slice.middle().sin())
        })
        .collect();
    let discs: Vec<Disc> = scales
        .iter()
        .map(|scale| if tilted { disc.scaled(*scale) } else { disc })
        .collect();
    let centres: Vec<(f64, f64)> = slices
        .iter()
        .zip(&discs)
        .map(|(slice, own)| {
            let explosion: f64 = series.explosion.for_point(slice.index);
            if whole {
                centre
            } else if tilted {
                let shift: f64 = tilted_shift(explosion);
                (
                    centre.0 + shift * own.rx * slice.middle().cos(),
                    centre.1 - disc.apex + shift * own.ry * slice.middle().sin() + own.apex,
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
    let slices: Vec<Slice> = if tilted {
        slices
            .iter()
            .map(|slice| slice.foreshortened(foreshortening))
            .collect()
    } else {
        slices
    };
    let mut write_labels: bool = true;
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
                discs[*at],
                view.elevation_deg,
            );
        }
        for at in order {
            write_slice(out, chart, series, &slices[at], centres[at], discs[at]);
        }
    } else if doughnut && chart.series.len() > 1 {
        write_rings(out, chart, centre, disc, frame);
        write_labels = false;
    } else {
        if let (Some(centre), true) = (
            centres.first(),
            centres.windows(2).all(|two| two[0] == two[1]),
        ) {
            look::write_disc_shadow(out, series, *centre, (disc.rx, disc.ry), disc.hole);
        }
        for (slice, centre) in slices.iter().zip(&centres) {
            write_slice(out, chart, series, slice, *centre, disc);
        }
    }
    for (((slice, centre), label), disc) in slices.iter().zip(&centres).zip(&labels).zip(&discs) {
        let disc: Disc = *disc;
        if let Some(label) = label.as_ref().filter(|_| write_labels) {
            let on_slide: bool = chart.axis_details.on_slide;
            write_label(out, series, slice, (*centre, frame), disc, label, on_slide);
        }
    }
    title.write(out, chart, frame);
    if let Some(legend) = &legend {
        legend.write(out, chart, frame, title.band);
    }
    write_chart_user_shapes(out, chart, frame, 0.0);
    write_chart_area_end(out, false);
}

/// Draw every series of a doughnut as a ring of its own, all as wide, the first
/// one round the hole. The labels follow, over all rings.
fn write_rings(out: &mut String, chart: &Chart, centre: (f64, f64), disc: Disc, frame: (f64, f64)) {
    let hole: f64 = disc.rx * disc.hole;
    let width: f64 = (disc.rx - hole) / chart.series.len() as f64;
    let rings: Vec<(&crate::ir::ChartSeries, f64, Vec<Slice>, Disc)> = chart
        .series
        .iter()
        .enumerate()
        .filter_map(|(at, series)| {
            let total: f64 = (series.values.iter())
                .filter(|value| **value > 0.0 && value.is_finite())
                .sum();
            let outer: f64 = hole + width * (at + 1) as f64;
            let ring = Disc {
                rx: outer,
                ry: outer,
                hole: (outer - width) / outer,
                ..disc
            };
            (total > 0.0 && total.is_finite() && outer > 0.0)
                .then(|| (series, total, slices(chart, series, total), ring))
        })
        .collect();
    for (series, _, slices, ring) in &rings {
        look::write_disc_shadow(out, series, centre, (ring.rx, ring.ry), ring.hole);
        for slice in slices {
            write_slice(out, chart, series, slice, centre, *ring);
        }
    }
    for (series, total, slices, ring) in &rings {
        let percents: Vec<f64> = whole_percents(series, series.values.len(), *total);
        for slice in slices {
            if let Some(label) = label(chart, series, slice, (*total, &percents), frame) {
                let on_slide: bool = chart.axis_details.on_slide;
                write_label(out, series, slice, (centre, frame), *ring, &label, on_slide);
            }
        }
    }
}

/// What `generate_of_pie` names the slice that stands for the second plot.
const OTHER_NAME: &str = "Other";
/// The share of a pie of pie its outside labels leave, where a bar of pie
/// leaves what a pie does.
const OF_PIE_OUTSIDE_LABEL_SHARE: f64 = 13.0 / 15.0;
/// The stroke of the lines from the "Other" slice to the second plot.
const SERIES_LINE: &str = "0.5pt + rgb(0, 0, 0)";
/// From a bar's side to the box of a label beside it.
const BAR_LABEL_GAP_PT: f64 = 3.2;
/// The widest gap and second plot the schema allows, in percent.
const MAX_GAP_PERCENT: f64 = 500.0;
const MAX_SECOND_SIZE_PERCENT: f64 = 200.0;

/// Draw a pie of pie or a bar of pie: the points that stay clockwise from the
/// foot of an "Other" slice centred on three o'clock, and the rest in a second
/// plot to its right. The two are as large as the plot area lets them be and
/// stand in its middle.
fn generate_of_pie(
    out: &mut String,
    chart: &Chart,
    series: &crate::ir::ChartSeries,
    of_pie: &crate::ir::ChartOfPie,
    total: f64,
    frame: (f64, f64),
) {
    use std::f64::consts::{PI, TAU};
    let (frame_w, frame_h): (f64, f64) = frame;
    let title = ChartTitle::new(chart, frame_w);
    let legend: Option<Legend> = Legend::new(chart, legend_items(chart, series), frame);
    let (left, top, right, foot): (f64, f64, f64, f64) =
        legend.as_ref().map_or((0.0, 0.0, 0.0, 0.0), Legend::bands);

    let count: usize = series.values.len();
    let value = |index: usize| -> f64 {
        series
            .value_at_point(index)
            .filter(|value| *value > 0.0)
            .unwrap_or(0.0)
    };
    let moved: Vec<bool> = of_pie.second_plot_points(&series.values);
    let moves = |index: &usize| moved.get(*index).copied().unwrap_or(false);
    let other: f64 = (0..count).filter(moves).map(value).sum();
    // The "Other" slice is a point of its own, after the last one.
    let mut posed: Chart = chart.clone();
    posed.categories.resize(count, String::new());
    posed.categories.push(OTHER_NAME.to_string());
    if let Some(names) = posed.axis_details.names_as_written.as_mut() {
        names.categories.resize(count, String::new());
        names.categories.push(OTHER_NAME.to_string());
    }
    if let Some(series) = posed.series.first_mut() {
        series.values.push(other);
    }
    let Some(posed_series) = posed.series.first() else {
        return;
    };

    let half_other: f64 = (other / total).min(1.0) * PI;
    let arranged = |points: &mut dyn Iterator<Item = usize>, whole: f64| -> Vec<Slice> {
        let mut start: f64 = half_other;
        points
            .filter(|index| value(*index) > 0.0)
            .map(|index| {
                let slice = Slice {
                    index,
                    start,
                    sweep: value(index) / whole * TAU,
                };
                start += slice.sweep;
                slice
            })
            .collect()
    };
    let mut first: Vec<Slice> = arranged(&mut (0..count).filter(|index| !moves(index)), total);
    let second: Vec<Slice> = arranged(&mut (0..count).filter(moves), other);
    if other > 0.0 {
        first.push(Slice {
            index: count,
            start: -half_other,
            sweep: 2.0 * half_other,
        });
    }
    let percents: Vec<f64> = whole_percents(series, count, total);
    let label_of = |slice: &Slice| label(&posed, posed_series, slice, (total, &percents), frame);
    let first_labels: Vec<Option<Label>> = first.iter().map(label_of).collect();
    let second_labels: Vec<Option<Label>> = second.iter().map(label_of).collect();

    let area: Plot = stated_plot_rect(chart, Some(frame), 0.0).map_or(
        Plot {
            x: left + PLOT_INSET_PT,
            y: title.band + top + PLOT_INSET_PT,
            w: frame_w - left - right - 2.0 * PLOT_INSET_PT,
            h: frame_h - title.band - top - foot - 2.0 * PLOT_INSET_PT,
        },
        |(x, y, w, h)| Plot { x, y, w, h },
    );
    // Every extent below is in radii of the first pie.
    let percent = |stated: f64, most: f64, absent: f64| -> f64 {
        if stated.is_finite() {
            stated.max(0.0).min(most) / 100.0
        } else {
            absent
        }
    };
    let gap: f64 = percent(of_pie.gap_width_percent, MAX_GAP_PERCENT, 1.0);
    let size: f64 = percent(of_pie.second_size_percent, MAX_SECOND_SIZE_PERCENT, 0.75);
    let bar: bool = matches!(of_pie.kind, crate::ir::ChartOfPieKind::Bar);
    let (gap, second_w): (f64, f64) = if bar {
        (gap / 2.0, size)
    } else {
        (gap, 2.0 * size)
    };
    let across: f64 = 2.0 + gap + second_w;
    let outside: bool = first_labels
        .iter()
        .chain(&second_labels)
        .flatten()
        .any(|label| matches!(label.placement, Placement::Outside | Placement::BestFit));
    let share: f64 = match (outside, bar) {
        (false, _) => 1.0,
        (true, true) => OUTSIDE_LABEL_SHARE,
        (true, false) => OF_PIE_OUTSIDE_LABEL_SHARE,
    };
    let radius: f64 = (area.w / across)
        .min(area.h / (2.0 * size).max(2.0))
        .max(MIN_PLOT_PT / 2.0)
        * share;
    let disc_of = |radius: f64| Disc {
        rx: radius,
        ry: radius,
        hole: 0.0,
        depth: 0.0,
        apex: 0.0,
    };
    let middle: f64 = area.y + area.h / 2.0;
    let centre: (f64, f64) = (area.x + (area.w - across * radius) / 2.0 + radius, middle);
    let second_left: f64 = centre.0 + radius * (1.0 + gap);
    // Never a circle without a radius, which labels are measured by.
    let second_disc: Disc = disc_of((size * radius).max(0.01));
    let second_centre: (f64, f64) = (second_left + second_disc.rx, middle);
    let bar_box = Plot {
        x: second_left,
        y: middle - size * radius,
        w: size * radius,
        h: 2.0 * size * radius,
    };

    write_chart_area(out, chart, frame);
    if of_pie.series_lines && other > 0.0 {
        let edge: (f64, f64) = (radius * half_other.cos(), radius * half_other.sin());
        for side in [-1.0, 1.0] {
            let from: (f64, f64) = (centre.0 + edge.0, centre.1 + side * edge.1);
            // To the bar's corner, or to where the line touches the pie.
            let to: (f64, f64) = if bar {
                (bar_box.x, middle + side * size * radius)
            } else {
                let (dx, dy): (f64, f64) = (from.0 - second_centre.0, from.1 - middle);
                let turn: f64 = (second_disc.rx / dx.hypot(dy).max(second_disc.rx)).acos();
                let angle: f64 = dy.atan2(dx) - side * turn;
                (
                    second_centre.0 + second_disc.rx * angle.cos(),
                    middle + second_disc.rx * angle.sin(),
                )
            };
            write_rule(out, from, to, SERIES_LINE);
        }
    }
    for slice in &first {
        write_slice(out, &posed, posed_series, slice, centre, disc_of(radius));
    }
    // Where each point of a bar stands, top to bottom.
    let mut drop: f64 = bar_box.y;
    let steps: Vec<Plot> = second
        .iter()
        .map(|slice| {
            let step = Plot {
                y: drop,
                h: slice.sweep / TAU * bar_box.h,
                ..bar_box
            };
            drop += step.h;
            step
        })
        .collect();
    for (slice, step) in second.iter().zip(&steps) {
        if bar {
            let _ = writeln!(
                out,
                "#place(top + left, dx: {}pt, dy: {}pt, rect(width: {}pt, height: {}pt, fill: {}, stroke: {}))",
                format_f64(step.x),
                format_f64(step.y),
                format_f64(step.w),
                format_f64(step.h),
                look::fill(
                    posed_series,
                    &slice_color(&posed, posed_series, slice.index),
                    None,
                ),
                outline_stroke(posed_series, slice.index),
            );
        } else {
            write_slice(out, &posed, posed_series, slice, second_centre, second_disc);
        }
    }
    for (slice, label) in first.iter().zip(&first_labels) {
        if let Some(label) = label {
            let place = (centre, frame);
            write_label(
                out,
                posed_series,
                slice,
                place,
                disc_of(radius),
                label,
                chart.axis_details.on_slide,
            );
        }
    }
    for ((slice, step), label) in second.iter().zip(&steps).zip(&second_labels) {
        let Some(label) = label else { continue };
        if !bar {
            let place = (second_centre, frame);
            write_label(
                out,
                posed_series,
                slice,
                place,
                second_disc,
                label,
                chart.axis_details.on_slide,
            );
            continue;
        }
        let x: f64 = match label.placement {
            Placement::Center => step.x + step.w / 2.0,
            Placement::InsideEnd => step.right() - INSIDE_LABEL_GAP_PT - label.half_w,
            Placement::Outside | Placement::BestFit => {
                step.right() + BAR_LABEL_GAP_PT + label.half_w
            }
        };
        let y: f64 = step.y + step.h / 2.0;
        label.drawn.write(out, (x, y), (step.right(), y));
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
        point_paint(
            series,
            slice.index,
            &slice_color(chart, series, slice.index),
            None,
        ),
        outline_stroke(series, slice.index),
        slice_path(centre, disc, slice),
    );
}

/// The least angle a tilted pie is drawn from.
const MIN_PIE_ELEVATION_DEG: f64 = 0.01;

/// How a pie tilted by `elevation_deg` fills `area`, as Excel draws it: the
/// height of its face and its depth, over its width, at five elevations.
///
/// `shift` is how far its slices stand out, over its radius.
fn tilted_disc(view: crate::ir::ChartPieView, area: &Plot, share: f64, shift: f64) -> Disc {
    const VIEWS: [(f64, f64, f64); 6] = [
        (0.0, 0.0, 0.15),
        (15.0, 0.21, 0.1425),
        (30.0, 0.472, 0.116),
        (45.0, 0.695, 0.082),
        (60.0, 0.862, 0.0485),
        (90.0, 1.0, 0.0),
    ];
    // A pie seen from its side still has a face, too thin to see.
    let elevation: f64 = view.elevation_deg.abs().clamp(MIN_PIE_ELEVATION_DEG, 90.0);
    let (mut face, mut depth): (f64, f64) = (1.0, 0.0);
    for pair in VIEWS.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        if (from.0..=to.0).contains(&elevation) {
            let along: f64 = (elevation - from.0) / (to.0 - from.0);
            face = from.1 + (to.1 - from.1) * along;
            depth = from.2 + (to.2 - from.2) * along;
        }
    }
    let out: f64 = 1.0 + shift;
    let width: f64 = TILTED_PIE_SHARE
        * (area.w / out)
            .min(area.h / (face * out + depth))
            .max(MIN_PLOT_PT);
    let near: f64 = PIE_NEARNESS * (view.perspective / 30.0) * elevation.to_radians().cos();
    Disc {
        rx: width * share / 2.0,
        ry: width * share * face / 2.0,
        hole: 0.0,
        // A pie without depth would draw as a flat one.
        depth: (width * share * depth).max(0.01),
        apex: width * share * face / 2.0 * (near / out).min(0.9),
    }
}

/// How far off the middle a tilted pie's slice stands, over its radius.
fn tilted_shift(explosion: f64) -> f64 {
    explosion / (1.0 + explosion)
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
            let apex: (f64, f64) = (centre.0, centre.1 - disc.apex);
            wall(out, &[apex, at(angle)], &shaded(&color, CUT_FACE_SHADE));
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
/// The same of a flat pie on a slide, before the margin round the plot is
/// taken off: measured at four sizes.
const OUTSIDE_LABEL_ROOM: f64 = 0.875;
/// From the pie's edge to the box of a label outside it, across and up the
/// page: fixed in a workbook, and shares of the pie's radius on a slide.
const OUTSIDE_LABEL_SIDE_GAP_PT: f64 = 6.1;
const OUTSIDE_LABEL_END_GAP_PT: f64 = 4.9;
const OUTSIDE_LABEL_SIDE_GAP: f64 = 0.05;
const OUTSIDE_LABEL_END_GAP: f64 = 0.04;
/// From the pie's edge to the box of a label inside it.
const INSIDE_LABEL_GAP_PT: f64 = 3.6;
/// How far a label outside may reach into the pie before it is moved aside.
const OUTSIDE_LABEL_OVERLAP_PT: f64 = 4.0;
/// Excel's best fit, measured on 150 labels: how far off the pie's edge it
/// tries a label, how far the label may stick out of its slice, how finely it
/// looks for room, and how wide labels lean and hang.
/// A label it puts outside stays this far inside the chart.
const BEST_FIT_MARGIN_PT: f64 = 3.0;
const BEST_FIT_RIM_PT: f64 = 1.4;
const BEST_FIT_SPILL_PT: f64 = 4.0;
const BEST_FIT_STEP_RAD: f64 = std::f64::consts::PI / 180.0;
const BEST_FIT_LEAN: f64 = 0.25;
const BEST_FIT_LEVEL_HALF_W_PT: f64 = 11.5;
const BEST_FIT_HANG: f64 = 0.2;
/// How much of its area a tilted pie fills.
const TILTED_PIE_SHARE: f64 = 0.972;
/// The radius of a tilted pie over its distance from the viewer, in the usual
/// perspective of 30.
const PIE_NEARNESS: f64 = 0.215;
/// The light on a slice's cut face.
const CUT_FACE_SHADE: f64 = 0.45;
/// How finely the rim of a tilted pie is drawn and shaded.
const RIM_STEP_RAD: f64 = 0.05;
const RIM_STOPS: usize = 8;

/// The whole percents Excel for Windows prints for a pie's points, which add
/// up to 100: where the rounded ones do not, the points furthest from their
/// rounded share give way, the first ones first.
fn whole_percents(series: &crate::ir::ChartSeries, points: usize, total: f64) -> Vec<f64> {
    let shares: Vec<f64> = (0..points)
        .map(|index| {
            series
                .value_at_point(index)
                .filter(|value| *value > 0.0 && total > 0.0)
                .map_or(0.0, |value| value / total * 100.0)
        })
        .collect();
    let mut whole: Vec<f64> = shares.iter().map(|share| share.round()).collect();
    let missing: f64 = 100.0 - whole.iter().sum::<f64>();
    if !missing.is_finite() || missing.abs() > points as f64 {
        return whole;
    }
    let step: f64 = missing.signum();
    let mut order: Vec<usize> = (0..points).filter(|index| shares[*index] > 0.0).collect();
    // To a billionth, so that equal shares stay in their order.
    let short = |index: usize| ((shares[index] - whole[index]) * step * 1e9).round();
    order.sort_by(|a, b| short(*b).total_cmp(&short(*a)));
    order.truncate(missing.abs().round() as usize);
    for index in order {
        whole[index] += step;
    }
    whole
}

fn label<'a>(
    chart: &'a Chart,
    series: &'a crate::ir::ChartSeries,
    slice: &Slice,
    (total, percents): (f64, &[f64]),
    frame: (f64, f64),
) -> Option<Label<'a>> {
    let percent: Option<f64> = percents.get(slice.index).copied();
    let text: LabelText = data_label_text_sharing(chart, series, slice.index, total, percent)?;
    let drawn = labels::PointLabel::new(chart, series, slice.index, &text, frame);
    let labels: &crate::ir::DataLabels = &series.data_labels;
    let (wider, higher): (f64, f64) = drawn.spread();
    let position: Option<DataLabelPosition> = drawn
        .position
        .or(labels.position_stated.then_some(labels.position));
    Some(Label {
        half_w: (drawn.text_w + TITLE_PADDING_PT + wider) / 2.0,
        half_h: (drawn.text_h + higher) / 2.0 + 1.0,
        placement: match position {
            // A label that was moved goes from its place outside.
            None if drawn.moved.is_some() => Placement::Outside,
            None => Placement::BestFit,
            Some(DataLabelPosition::OutsideEnd) => Placement::Outside,
            Some(DataLabelPosition::InsideEnd) => Placement::InsideEnd,
            Some(_) => Placement::Center,
        },
        drawn,
    })
}

/// How far from the pie's centre along `angle` a box of half `(w, h)` goes
/// before one of its corners is `rim` off the pie's edge, or nothing where it
/// reaches that already at the centre.
fn reach_inside(disc: Disc, angle: f64, (w, h): (f64, f64), rim: f64) -> Option<f64> {
    let flat: f64 = disc.rx / disc.ry;
    let (ux, uy): (f64, f64) = (angle.cos().abs(), angle.sin().abs() * flat);
    let (h, radius): (f64, f64) = (h * flat, disc.rx - rim);
    // The corner `(w + t ux, h + t uy)` on the circle.
    let (a, b, c): (f64, f64, f64) = (
        ux * ux + uy * uy,
        w * ux + h * uy,
        w * w + h * h - radius * radius,
    );
    let reach: f64 = ((b * b - a * c).max(0.0).sqrt() - b) / a;
    (radius > 0.0 && c < 0.0 && reach.is_finite()).then_some(reach)
}

/// Whether Excel's best fit keeps `label` in its slice: its box has to stand
/// between the slice's sides somewhere along the pie's edge,
/// give or take `BEST_FIT_SPILL_PT`.
fn fits_in_slice(slice: &Slice, disc: Disc, label: &Label) -> bool {
    let half: f64 = slice.sweep / 2.0;
    let middle: f64 = slice.middle();
    let (w, h): (f64, f64) = (label.half_w, label.half_h);
    let fits_at = |angle: f64| {
        reach_inside(disc, angle, (w, h), BEST_FIT_RIM_PT).is_some_and(|reach| {
            let at: (f64, f64) = (reach * angle.cos(), reach * angle.sin());
            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .iter()
                .all(|(side, end)| {
                    let (x, y): (f64, f64) = (at.0 + side * w, at.1 + end * h);
                    let along: f64 = x * middle.cos() + y * middle.sin();
                    let across: f64 = (y * middle.cos() - x * middle.sin()).abs();
                    across * half.cos() - along * half.sin() <= BEST_FIT_SPILL_PT
                })
        })
    };
    let steps: usize = (half / BEST_FIT_STEP_RAD) as usize;
    (0..=steps).any(|step| {
        let turn: f64 = step as f64 * BEST_FIT_STEP_RAD;
        fits_at(middle + turn) || fits_at(middle - turn)
    })
}

/// Where best fit puts a label it keeps in its slice: a corner of its box on
/// the pie's edge. A wide label leans to the side, and hangs lower the wider
/// it is.
fn best_fit_inside(slice: &Slice, disc: Disc, label: &Label) -> Option<(f64, f64)> {
    let (w, h): (f64, f64) = (label.half_w, label.half_h);
    let lean: f64 = (h / w).min(1.0).powf(BEST_FIT_LEAN);
    let (uy, ux): (f64, f64) = slice.middle().sin_cos();
    let angle: f64 = (uy * lean).atan2(ux);
    let reach: f64 = reach_inside(disc, angle, (w, h), 0.0)?;
    let hang: f64 = ((w - BEST_FIT_LEVEL_HALF_W_PT) * BEST_FIT_HANG)
        .max(0.0)
        .min(label.lower_lines_pt() / 2.0);
    Some((reach * angle.cos(), reach * angle.sin() + hang))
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
    let margin: f64 = if matches!(label.placement, Placement::BestFit) {
        BEST_FIT_MARGIN_PT
    } else {
        0.0
    };
    let within =
        |at: f64, half: f64, extent: f64| at.min(extent - half - margin).max(half + margin);
    let y: f64 = within(centre.1 + dy, label.half_h, frame.1) - centre.1;
    let mut x: f64 = dx;
    if (y - dy).abs() > 1e-6 {
        // The pie's half width at the label's inner edge, less what the label
        // may cover of it.
        let cover: f64 = 1.0 - OUTSIDE_LABEL_OVERLAP_PT / disc.rx.max(OUTSIDE_LABEL_OVERLAP_PT);
        let level: f64 = (y.abs() - label.half_h).max(0.0) / disc.ry;
        if level < cover {
            let clear: f64 = disc.rx * (cover * cover - level * level).sqrt() + label.half_w;
            x = clear.max(dx.abs()).copysign(dx);
        }
    }
    (within(centre.0 + x, label.half_w, frame.0) - centre.0, y)
}

fn write_label(
    out: &mut String,
    series: &crate::ir::ChartSeries,
    slice: &Slice,
    (centre, frame): ((f64, f64), (f64, f64)),
    disc: Disc,
    label: &Label,
    slide: bool,
) {
    let (ux, uy): (f64, f64) = (slice.middle().cos(), slice.middle().sin());
    let middle: f64 = (1.0 + disc.hole) / 2.0;
    let at_middle: (f64, f64) = (
        middle * disc.rx * ux,
        middle * disc.ry * uy - (1.0 - middle) * disc.apex,
    );
    // An inside label stands off the edge along the slice's middle.
    let reach: f64 = (label.half_w / ux.abs().max(1e-6)).min(label.half_h / uy.abs().max(1e-6))
        + INSIDE_LABEL_GAP_PT;
    let inside: (f64, f64) = ((disc.rx - reach) * ux, (disc.ry - reach) * uy);
    // An outside one stands beside it, or above or under it near the poles.
    let depth: f64 = if uy > 0.0 { disc.depth } else { 0.0 };
    let outside: (f64, f64) = if slide {
        (
            disc.rx * (1.0 + OUTSIDE_LABEL_SIDE_GAP) * ux
                + label.half_w * (3.0 * ux / uy.abs().max(1e-6)).clamp(-1.0, 1.0),
            disc.ry * (1.0 + OUTSIDE_LABEL_END_GAP) * uy
                + label.half_h * (uy / ux.abs().max(1e-6)).clamp(-1.0, 1.0)
                + depth,
        )
    } else {
        (
            (disc.rx + OUTSIDE_LABEL_SIDE_GAP_PT) * ux + label.half_w * (3.2 * ux).clamp(-1.0, 1.0),
            (disc.ry + OUTSIDE_LABEL_END_GAP_PT + label.half_h) * uy + depth,
        )
    };
    let (dx, dy): (f64, f64) = match label.placement {
        _ if disc.hole > 0.0 => at_middle,
        Placement::Center => at_middle,
        Placement::InsideEnd => inside,
        Placement::Outside => outside,
        Placement::BestFit if fits_in_slice(slice, disc, label) => {
            // PowerPoint keeps the label on the slice's middle.
            let on_slide = || {
                let half: (f64, f64) = (label.half_w, label.half_h);
                let reach: f64 = reach_inside(disc, slice.middle(), half, 0.0)?;
                Some((reach * ux, reach * uy))
            };
            if slide {
                on_slide().unwrap_or(outside)
            } else {
                best_fit_inside(slice, disc, label).unwrap_or(outside)
            }
        }
        Placement::BestFit => outside,
    };
    let (dx, dy): (f64, f64) = kept_on_chart((dx, dy), centre, disc, label, frame);
    let at: (f64, f64) = (centre.0 + dx, centre.1 + dy);
    let edge: (f64, f64) = if disc.hole > 0.0 {
        (centre.0 + at_middle.0, centre.1 + at_middle.1)
    } else {
        (centre.0 + disc.rx * ux, centre.1 + disc.ry * uy)
    };
    if let Some(line) = &series.data_labels.leader_lines
        && disc.hole == 0.0
    {
        label.drawn.write_leader(out, line, edge, at);
    }
    label.drawn.write(out, at, edge);
}
