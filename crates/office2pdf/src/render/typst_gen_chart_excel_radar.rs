//! Radar charts as PowerPoint lays them out: rings round the middle of the
//! chart area, as large as the category labels round them leave room for.

use super::*;

/// What a radar keeps clear of the chart area's edge, besides its labels:
/// above and below, and at either side, each with a share of the text size.
const STACK_CLEARANCE: (f64, f64) = (5.8, 0.31);
const SIDE_CLEARANCE: (f64, f64) = (8.15, 0.275);
/// How far a category label stands off the end of its spoke, and how its
/// baseline moves with the spoke's height, in ems.
const LABEL_GAP_EM: f64 = 0.285;
const LABEL_RISE_EM: f64 = 0.275;
const LABEL_TOP_LIFT_EM: f64 = 0.656;
const LABEL_FOOT_DROP_EM: f64 = 1.22;
/// How wide a category label may grow before it wraps, from the width the
/// rings and their labels share.
const LABEL_ROOM: (f64, f64) = (0.25, 5.8);
/// The lines of all labels, one above the other, fill at most this share of
/// the height; every label has two in any case.
const LABEL_STACK_SHARE: f64 = 1.5;
const LEAST_LABEL_LINES: usize = 2;
/// The value labels end this far left of the middle, and stand on baselines
/// this far under their rings, in ems.
const VALUE_GAP_EM: f64 = 1.01;
const VALUE_DROP_EM: f64 = 0.342;
/// The radius that `n` rings need is this many times `n`, and this much more,
/// in ems of the value labels: nine fit 8.5, five 4.16 but not 3.9.
const RING_UNITS: (f64, f64) = (1.09, -1.35);
const RING_LEAST_PT: f64 = 11.97;
/// From a point to the middle of its label, as a share of the rings' radius.
const POINT_LABEL_SHARE: f64 = 0.2;
/// Categories a radar draws spokes for.
const MAX_SPOKES: usize = 2000;

pub(super) fn lays_out(chart: &Chart) -> bool {
    chart.axis_details.on_slide
        && matches!(chart_variant(chart), ChartVariant::RadarPlot)
        && chart.categories.len() <= MAX_SPOKES
}

/// Draw a radar over a frame `(width, height)`.
pub(super) fn generate(out: &mut String, chart: &Chart, frame: (f64, f64)) {
    let (frame_w, frame_h): (f64, f64) = frame;
    let details: &crate::ir::ChartAxisDetails = &chart.axis_details;
    let face_of = |family: Option<&'_ str>, style: crate::ir::ChartTextStyle| -> (bool, f64) {
        let _ = family;
        (
            chart.text_style.resolved_bold(style).unwrap_or(false),
            chart_axis_text_pt(chart, style),
        )
    };
    let (value_bold, value_pt) =
        face_of(chart.value_axis_font_family(), chart.value_axis_text_style);
    let value_face = Face::new(chart.value_axis_font_family(), value_bold, value_pt);
    let (bold, pt) = face_of(
        chart.category_axis_font_family(),
        chart.category_axis_text_style,
    );
    let category_face = Face::new(chart.category_axis_font_family(), bold, pt);
    let title = ChartTitle::new(chart, frame_w);
    // Its series are lines, keyed as a line chart's are.
    let mut keyed: Chart = chart.clone();
    keyed.chart_type = if details.radar_filled {
        ChartType::Area
    } else {
        ChartType::Line
    };
    for series in &mut keyed.series {
        series.plot_type = None;
    }
    let legend: Option<Legend> = Legend::new(&keyed, axis_legend_items(&keyed), frame);
    let (band_l, band_t, band_r, band_b): (f64, f64, f64, f64) =
        legend.as_ref().map_or((0.0, 0.0, 0.0, 0.0), Legend::bands);

    let spokes: usize = chart.categories.len();
    let texts: Vec<String> = chart
        .categories
        .iter()
        .map(|category| formatted_category_axis_label(chart, category))
        .collect();
    let labelled: bool = !chart.category_axis_deleted && !details.category_labels_hidden;
    let room = Plot {
        x: band_l,
        y: title.band + band_t,
        w: (frame_w - band_l - band_r).max(MIN_PLOT_PT),
        h: (frame_h - title.band - band_t - band_b).max(MIN_PLOT_PT),
    };
    let area: Plot =
        stated_plot_rect(chart, Some(frame), 0.0).map_or(room, |(x, y, w, h)| Plot { x, y, w, h });
    let size: f64 = category_face.size;
    let most_lines: usize = (LABEL_STACK_SHARE * area.h
        / (spokes.max(1) as f64 * category_face.line))
        .max(LEAST_LABEL_LINES as f64) as usize;
    let label_w: f64 = (LABEL_ROOM.0 * area.w - LABEL_ROOM.1).max(size);
    let texts: Vec<Vec<String>> = texts
        .iter()
        .map(|text| {
            name_lines(
                chart,
                text,
                (label_w, area.w / 2.0),
                most_lines,
                &category_face,
            )
        })
        .collect();
    let widest: f64 = (texts.iter())
        .map(|lines| category_face.widest(lines))
        .fold(0.0, f64::max);
    let radius: f64 = if chart.plot_area_layout.is_some() {
        area.w.min(area.h) / 2.0
    } else if labelled {
        // Wrapped labels take the height of one line more, however many
        // they have.
        let lines: f64 = if texts.iter().any(|lines| lines.len() > 1) {
            2.0
        } else {
            1.0
        };
        let above: f64 = lines * category_face.line + STACK_CLEARANCE.0 + STACK_CLEARANCE.1 * size;
        let beside: f64 = widest + SIDE_CLEARANCE.0 + SIDE_CLEARANCE.1 * size;
        (area.h / 2.0 - above).min(area.w / 2.0 - beside)
    } else {
        area.w.min(area.h) / 2.0 - PLOT_INSET_PT
    }
    .max(MIN_PLOT_PT / 2.0);
    let centre: (f64, f64) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    // The outermost ring may carry the largest value itself.
    // Smaller labels than 12pt ones leave no room for more rings. The axis
    // also takes the unit of an upright one half as long as the plot area.
    let ring_scale: f64 = (RING_LEAST_PT / value_face.size.max(1.0)).max(1.0);
    let ring_units: (f64, f64) = (ring_scale * RING_UNITS.0, ring_scale * RING_UNITS.1);
    let bare: Chart = three_d::without_headroom(chart.clone());
    let role = ChartValueAxisRole::Primary;
    let scale: ValueScale = [
        value_scale_in(&bare, role, radius, false, ring_units),
        value_scale(&bare, role, area.h / 2.0, false),
    ]
    .into_iter()
    .min_by_key(|scale| scale.ticks().len())
    .unwrap_or_else(|| value_scale(&bare, role, radius, false));
    let turn = |index: usize| -> f64 { index as f64 / spokes as f64 * std::f64::consts::TAU };
    let place = |index: usize, share: f64| -> (f64, f64) {
        // A value that is not a number sits at the centre.
        let share: f64 = if share.is_nan() { 0.0 } else { share };
        let share: f64 = share.clamp(0.0, 1.0) * radius;
        (
            centre.0 + share * turn(index).sin(),
            centre.1 - share * turn(index).cos(),
        )
    };
    let ring = |points: &[(f64, f64)]| -> String {
        points
            .iter()
            .map(|(x, y)| format!("({}pt, {}pt)", format_f64(*x), format_f64(*y)))
            .collect::<Vec<String>>()
            .join(", ")
    };

    write_chart_area(out, chart, frame);
    if let Some(stroke) = chart_chrome_stroke(chart.major_gridline_line) {
        for tick in scale.ticks() {
            let corners: Vec<(f64, f64)> = (0..spokes)
                .map(|index| place(index, scale.fraction(tick)))
                .collect();
            let _ = writeln!(
                out,
                "#place(top + left, polygon(fill: none, stroke: {stroke}, {}))",
                ring(&corners)
            );
        }
    }
    if let Some(stroke) = details.category_gridline.and_then(chart_chrome_stroke) {
        for index in 0..spokes {
            write_rule(out, centre, place(index, 1.0), &stroke);
        }
    }
    let mut labels = String::new();
    for (at, series) in chart.series.iter().enumerate() {
        let color: String = series_color(series, at, 0, &chart.theme_accent_colors);
        let points: Vec<Option<(f64, f64)>> = (0..spokes)
            .map(|index| {
                series
                    .value_at_point(index)
                    .map(|value| place(index, scale.fraction(value)))
            })
            .collect();
        for (index, point) in points.iter().enumerate() {
            let (Some((x, y)), Some(text)) = (
                *point,
                data_label_text_sharing(chart, series, index, 0.0, None),
            ) else {
                continue;
            };
            // A label stands on its spoke, beyond the point.
            let label = labels::PointLabel::new(chart, series, index, &text, frame);
            let (across, up): (f64, f64) = (turn(index).sin(), turn(index).cos());
            let off: f64 = POINT_LABEL_SHARE * radius;
            let middle: (f64, f64) = (x + across * off, y - up * off);
            label.write(&mut labels, middle, (x, y));
        }
        if details.radar_filled {
            let corners: Vec<(f64, f64)> =
                points.iter().map(|point| point.unwrap_or(centre)).collect();
            look::write_polygon_shadow(out, series, &corners);
            let _ = writeln!(
                out,
                "#place(top + left, polygon(fill: {}, stroke: {}, {}))",
                fill_paint(series, &color, None),
                bar_outline_stroke(series),
                ring(&corners)
            );
            continue;
        }
        if !series.line_hidden {
            // The line closes only over points that are there.
            for index in 0..spokes {
                let next: usize = (index + 1) % spokes;
                if let (Some(from), Some(to)) = (points[index], points[next]) {
                    let segments: String = polyline_curve_segments(&[from, to]);
                    if points.iter().any(Option::is_none) {
                        let _ = writeln!(
                            out,
                            "#place(top + left, curve(stroke: {}, {segments}))",
                            line_stroke(series, &color)
                        );
                    }
                }
            }
            if points.iter().all(Option::is_some) {
                let corners: Vec<(f64, f64)> = points.iter().copied().flatten().collect();
                let closed: Vec<(f64, f64)> =
                    corners.iter().chain(corners.first()).copied().collect();
                out.push_str(&look::line_shadow(
                    series,
                    series_line_pt(series),
                    &polyline_curve_segments(&closed),
                ));
                let _ = writeln!(
                    out,
                    "#place(top + left, polygon(fill: none, stroke: {}, {}))",
                    line_stroke(series, &color),
                    ring(&corners)
                );
            }
        }
        for point in points.iter().flatten() {
            out.push_str(&marker_markup(
                at,
                series,
                *point,
                &color,
                series_marker_size_pt(series),
            ));
        }
    }
    if labelled {
        let attrs: String = chart_category_text_attrs(chart);
        for (index, lines) in texts.iter().enumerate() {
            begin_category(out, chart, index);
            let (x, y): (f64, f64) = place(index, 1.0);
            let (across, up): (f64, f64) = (turn(index).sin(), turn(index).cos());
            let (anchor, drop): (Anchor, f64) = if across.abs() > 1e-6 {
                (
                    if across > 0.0 {
                        Anchor::Left
                    } else {
                        Anchor::Right
                    },
                    LABEL_GAP_EM - LABEL_RISE_EM * up,
                )
            } else if up > 0.0 {
                (Anchor::Center, -LABEL_TOP_LIFT_EM)
            } else {
                (Anchor::Center, LABEL_FOOT_DROP_EM)
            };
            // The lines stand centred on each other: over the topmost spoke,
            // under the lowest, and level with any other.
            // Where names print whole, they keep to the chart.
            let line_h: f64 = if details.whole_names {
                (category_face.line).min(frame_h / 4.0 / lines.len().max(1) as f64)
            } else {
                category_face.line
            };
            let (more, half_w): (f64, f64) = (
                lines.len().saturating_sub(1) as f64 * line_h,
                category_face.widest(lines) / 2.0,
            );
            let (lead, shift): (f64, f64) = match anchor {
                Anchor::Left => (more / 2.0, half_w),
                Anchor::Right => (more / 2.0, -half_w),
                Anchor::Center if up > 0.0 => (more, 0.0),
                Anchor::Center => (0.0, 0.0),
            };
            let first: (f64, f64) = (
                x + LABEL_GAP_EM * across * size + shift,
                y + drop * size - lead,
            );
            for (number, line) in lines
                .iter()
                .enumerate()
                .filter(|(_, line)| !line.is_empty())
            {
                write_text(
                    out,
                    (first.0, first.1 + number as f64 * line_h),
                    Anchor::Center,
                    category_face.width(line),
                    size,
                    &attrs,
                    &escape_category_axis_label(line),
                );
            }
            chart_comments::end(out);
        }
    }
    if !chart.value_axis_deleted && !details.value_labels_hidden {
        let attrs: String = chart_value_text_attrs(chart);
        let labels: Vec<String> = tick_labels(chart, ChartValueAxisRole::Primary, scale);
        for (tick, text) in scale.ticks().iter().zip(&labels) {
            write_text(
                out,
                (
                    centre.0 - VALUE_GAP_EM * value_face.size,
                    centre.1 - scale.fraction(*tick) * radius + VALUE_DROP_EM * value_face.size,
                ),
                Anchor::Right,
                value_face.width(text),
                value_face.size,
                &attrs,
                &escape_typst(text),
            );
        }
    }
    out.push_str(&labels);
    let unit: Option<AxisTitle> = AxisTitle::of_unit(
        chart,
        ChartValueAxisRole::Primary,
        (details.value_unit.as_ref())
            .filter(|_| !chart.value_axis_deleted && !details.value_labels_hidden),
        frame_w,
    );
    if let Some(unit) = &unit {
        unit.write_beside_rings(out, chart, (centre.0 - radius, centre.1 - radius));
    }
    title.write(out, chart, frame);
    if let Some(legend) = &legend {
        legend.write(out, &keyed, frame, title.band);
    }
    write_chart_user_shapes(out, chart, frame, 0.0);
    write_chart_area_end(out, false);
}
