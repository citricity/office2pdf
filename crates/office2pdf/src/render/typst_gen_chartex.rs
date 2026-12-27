//! Plots of the chartEx layouts the classic families cannot draw: the marks
//! of a box-and-whisker chart over its axis plot, and the treemap, sunburst
//! and region map that fill a chart area of their own.

use super::*;
use crate::ir::{
    ChartColorRef, ChartExPlot, ChartMark, ChartMarkShape, ChartRegionMap, ChartTreeNode,
};

/// What Excel insets a chartEx plot by inside its chart area, in points.
const EX_PLOT_INSET_PT: f64 = 5.8;
/// The top of Excel's chartEx plot below the top of a titled chart area.
const EX_PLOT_TOP_TITLED_PT: f64 = 26.5;
/// Excel's chartEx data label size, in points.
const EX_LABEL_PT: f64 = 9.0;

/// The size the labels of `chart` print at.
fn label_pt(chart: &Chart) -> f64 {
    chart.axis_details.ex_label_pt.unwrap_or(EX_LABEL_PT)
}
/// The white rule Excel draws between treemap cells and sunburst segments.
const EX_SEPARATOR_PT: f64 = 1.5;
/// The same line on a slide.
const EX_SLIDE_SEPARATOR_PT: f64 = 0.75;

/// The white line between the pieces of `chart`.
fn separator_pt(chart: &Chart) -> f64 {
    if let Some(width) = chart.axis_details.ex_line_pt {
        width
    } else if chart.axis_details.on_slide {
        EX_SLIDE_SEPARATOR_PT
    } else {
        EX_SEPARATOR_PT
    }
}
/// A label's inset from its treemap cell's left edge, and its baseline's
/// height above the cell's bottom (leaves) or below its top (parents).
/// Both grow with the text.
const TREEMAP_LABEL_X_PT: f64 = 3.8;
const TREEMAP_LABEL_BASELINE: (f64, f64) = (3.5, 0.3);
const TREEMAP_PARENT_BASELINE: (f64, f64) = (5.2, 0.8);
/// Region-map fills: regions without a value, and the colour scale's ends.
const MAP_EMPTY_FILL: Color = Color {
    r: 0xd9,
    g: 0xd9,
    b: 0xd9,
};
const MAP_LOW_FILL: Color = Color {
    r: 0xd6,
    g: 0xe1,
    b: 0xf3,
};
/// The width of the region map's colour-scale legend, in points.
const MAP_LEGEND_W_PT: f64 = 40.0;

/// The Typst colour a mark names.
pub(super) fn ex_color(chart: &Chart, color: &ChartColorRef) -> String {
    match color {
        ChartColorRef::Rgb(color) => rgb(color),
        ChartColorRef::Accent { index, lum_mod } => {
            let accents: &[Color] = if chart.theme_accent_colors.is_empty() {
                &DEFAULT_ACCENTS
            } else {
                &chart.theme_accent_colors
            };
            let base: Color = accents[index % accents.len()];
            // Past the accents each round of them is darker or paler.
            let round: usize = index / accents.len();
            let (scale, paler) = ACCENT_ROUNDS[round % ACCENT_ROUNDS.len()];
            let varied: Color = if paler {
                lum_varied(base, scale, 1.0 - scale)
            } else {
                lum_modulated(base, scale)
            };
            rgb(&lum_modulated(varied, *lum_mod))
        }
    }
}

/// How Office's colour styles vary the accents from the second round on: the
/// share of the luminance kept, and whether the rest is made up with white.
const ACCENT_ROUNDS: [(f64, bool); 9] = [
    (1.0, false),
    (0.6, false),
    (0.8, true),
    (0.8, false),
    (0.6, true),
    (0.5, false),
    (0.7, true),
    (0.7, false),
    (0.5, true),
];

/// The Office 2013+ default accents, for a chart whose theme supplied none.
const DEFAULT_ACCENTS: [Color; 6] = [
    Color {
        r: 68,
        g: 114,
        b: 196,
    },
    Color {
        r: 237,
        g: 125,
        b: 49,
    },
    Color {
        r: 165,
        g: 165,
        b: 165,
    },
    Color {
        r: 255,
        g: 192,
        b: 0,
    },
    Color {
        r: 91,
        g: 155,
        b: 213,
    },
    Color {
        r: 112,
        g: 173,
        b: 71,
    },
];

/// `color` with its HSL luminance scaled by `lum_mod`, as `a:lumMod` does.
fn lum_modulated(color: Color, lum_mod: f64) -> Color {
    lum_varied(color, lum_mod, 0.0)
}

/// `color` with its HSL luminance scaled by `lum_mod` and raised by `lum_off`.
fn lum_varied(color: Color, lum_mod: f64, lum_off: f64) -> Color {
    if (lum_mod - 1.0).abs() < f64::EPSILON && lum_off == 0.0 {
        return color;
    }
    let (r, g, b) = (
        f64::from(color.r) / 255.0,
        f64::from(color.g) / 255.0,
        f64::from(color.b) / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    let (h, s) = if d == 0.0 {
        (0.0, 0.0)
    } else {
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let h = if max == r {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        } / 6.0;
        (h, s)
    };
    let l = (l * lum_mod + lum_off).clamp(0.0, 1.0);
    let hue = |p: f64, q: f64, mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    let (r, g, b) = if s == 0.0 {
        (l, l, l)
    } else {
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        (
            hue(p, q, h + 1.0 / 3.0),
            hue(p, q, h),
            hue(p, q, h - 1.0 / 3.0),
        )
    };
    let byte = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    Color::new(byte(r), byte(g), byte(b))
}

/// Where a box-and-whisker chart's data coordinates land on its axis plot.
pub(super) struct AxisMarkFrame {
    pub(super) plot_x: f64,
    pub(super) plot_y: f64,
    pub(super) plot_h: f64,
    /// The width of one category band.
    pub(super) band_w: f64,
}

/// Draw [`ChartExPlot::AxisMarks`] over a column chart's plot, `fraction`
/// mapping a value to its share of the value axis.
pub(super) fn write_axis_marks(
    out: &mut String,
    chart: &Chart,
    marks: &[ChartMark],
    frame: &AxisMarkFrame,
    fraction: &dyn Fn(f64) -> f64,
) {
    let x = |band: f64| frame.plot_x + band * frame.band_w;
    let y = |value: f64| frame.plot_y + (1.0 - fraction(value)) * frame.plot_h;
    for mark in marks {
        let fill: String = mark
            .fill
            .as_ref()
            .map_or_else(|| "none".to_string(), |color| ex_color(chart, color));
        let stroke: String = mark.stroke.as_ref().map_or_else(
            || "none".to_string(),
            |color| {
                format!(
                    "{}pt + {}",
                    format_f64(mark.stroke_width_pt),
                    ex_color(chart, color)
                )
            },
        );
        match &mark.shape {
            ChartMarkShape::Rect { x0, y0, x1, y1 } => {
                let (left, right) = (x(*x0).min(x(*x1)), x(*x0).max(x(*x1)));
                let (top, bottom) = (y(*y0).min(y(*y1)), y(*y0).max(y(*y1)));
                let _ = writeln!(
                    out,
                    "#place(top + left, dx: {}pt, dy: {}pt, rect(width: {}pt, height: {}pt, fill: {fill}, stroke: {stroke}))",
                    format_f64(left),
                    format_f64(top),
                    format_f64(right - left),
                    format_f64(bottom - top),
                );
            }
            ChartMarkShape::Line { x0, y0, x1, y1 } => {
                let _ = writeln!(
                    out,
                    "#place(top + left, line(start: ({}pt, {}pt), end: ({}pt, {}pt), stroke: {stroke}))",
                    format_f64(x(*x0)),
                    format_f64(y(*y0)),
                    format_f64(x(*x1)),
                    format_f64(y(*y1)),
                );
            }
            ChartMarkShape::Cross {
                x: cx,
                y: cy,
                size_pt,
            } => {
                let (px, py, half) = (x(*cx), y(*cy), size_pt / 2.0);
                for (dy0, dy1) in [(-half, half), (half, -half)] {
                    let _ = writeln!(
                        out,
                        "#place(top + left, line(start: ({}pt, {}pt), end: ({}pt, {}pt), stroke: {stroke}))",
                        format_f64(px - half),
                        format_f64(py + dy0),
                        format_f64(px + half),
                        format_f64(py + dy1),
                    );
                }
            }
            ChartMarkShape::Circle {
                x: cx,
                y: cy,
                size_pt,
            } => {
                let _ = writeln!(
                    out,
                    "#place(top + left, dx: {}pt, dy: {}pt, circle(radius: {}pt, fill: {fill}, stroke: {stroke}))",
                    format_f64(x(*cx) - size_pt / 2.0),
                    format_f64(y(*cy) - size_pt / 2.0),
                    format_f64(size_pt / 2.0),
                );
            }
            ChartMarkShape::Label {
                x: lx,
                y: ly,
                dx_pt,
                text,
            } => {
                let _ = writeln!(
                    out,
                    "#place(top + left, dx: {}pt, dy: {}pt, box(height: {}pt)[#align(horizon)[#text(size: {}pt, fill: {fill})[{}]]])",
                    format_f64(x(*lx) + dx_pt),
                    format_f64(y(*ly) - label_pt(chart) * 0.6),
                    format_f64(label_pt(chart) * 1.2),
                    format_f64(label_pt(chart)),
                    escape_typst(text),
                );
            }
        }
    }
}

/// A rectangle in points: left, top, width, height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) w: f64,
    pub(super) h: f64,
}

/// Draw a treemap, sunburst or region map in a chart area of `frame`.
pub(super) fn generate_chart_ex_plot(out: &mut String, chart: &Chart, frame: Option<(f64, f64)>) {
    if let (Some(frame), Some(ChartExPlot::Treemap(nodes) | ChartExPlot::Sunburst(nodes))) =
        (frame, &chart.ex_plot)
        && chart.axis_details.windows_worksheet
    {
        return write_tree_chart(out, chart, nodes, frame);
    }
    let (total_w, total_h): (f64, f64) = frame.unwrap_or((360.0, 216.0));
    let title: Option<&str> = chart.title.as_deref();
    // Excel insets the plot evenly, except below a title, where it starts a
    // fixed distance down the chart area whatever the title's size: the
    // title's band is the rest of that distance.
    let title_h: f64 = if title.is_some() {
        EX_PLOT_TOP_TITLED_PT - EX_PLOT_INSET_PT
    } else {
        0.0
    };
    let content: (f64, f64) = (total_w, (total_h - title_h).max(MIN_PLOT_PT));
    let wraps_title: bool = write_chart_area_start(
        out,
        chart,
        title,
        Some((total_w, total_h)),
        content,
        ChartTitleBand {
            height: title_h,
            fixed: true,
        },
    );
    let top: f64 = EX_PLOT_INSET_PT;
    let mut plot = Area {
        x: EX_PLOT_INSET_PT,
        y: top,
        w: (content.0 - 2.0 * EX_PLOT_INSET_PT).max(MIN_PLOT_PT),
        h: (content.1 - top - EX_PLOT_INSET_PT).max(MIN_PLOT_PT),
    };
    match &chart.ex_plot {
        Some(ChartExPlot::Treemap(nodes)) => {
            plot = reserve_tree_legend(out, chart, nodes, plot);
            write_treemap(out, chart, nodes, plot);
        }
        Some(ChartExPlot::Sunburst(nodes)) => {
            plot = reserve_tree_legend(out, chart, nodes, plot);
            write_sunburst(out, chart, nodes, plot);
        }
        Some(ChartExPlot::RegionMap(map)) => write_region_map(out, chart, map, plot),
        _ => {}
    }
    write_chart_area_end(out, wraps_title);
}

/// Draw a treemap or a sunburst as Office on Windows lays it out, on a slide
/// or a worksheet.
fn write_tree_chart(out: &mut String, chart: &Chart, nodes: &[ChartTreeNode], frame: (f64, f64)) {
    let line: String = format!("{}pt + white", format_f64(separator_pt(chart)));
    // The legend keeps the order of the sheet.
    let mut keyed: Vec<&ChartTreeNode> = nodes.iter().collect();
    keyed.sort_by_key(|node| node.color_index);
    let entries: Vec<(String, String, String)> = keyed
        .into_iter()
        .map(|node| {
            let color = ChartColorRef::Accent {
                index: node.color_index,
                lum_mod: 1.0,
            };
            (node.name.clone(), ex_color(chart, &color), line.clone())
        })
        .collect();
    let (x, y, w, h) = chart_excel::ex::write_surround(out, chart, entries, frame);
    let plot = Area { x, y, w, h };
    if matches!(chart.ex_plot, Some(ChartExPlot::Treemap(_))) {
        write_treemap(out, chart, nodes, plot);
    } else {
        write_sunburst(out, chart, nodes, plot);
    }
    write_chart_user_shapes(out, chart, frame, 0.0);
    write_chart_area_end(out, false);
}

/// Draw a legend of the top-level branches at the right of `plot`, when the
/// chart declares one, and return what is left for the plot.
fn reserve_tree_legend(
    out: &mut String,
    chart: &Chart,
    nodes: &[ChartTreeNode],
    plot: Area,
) -> Area {
    if !chart.has_legend || nodes.is_empty() {
        return plot;
    }
    let names: Vec<String> = nodes.iter().map(|node| node.name.clone()).collect();
    let text_pt: f64 = chart_legend_text_pt(chart);
    let widest: f64 = names
        .iter()
        .map(|name| name.chars().count() as f64 * text_pt * 0.5)
        .fold(0.0, f64::max);
    let legend_w: f64 = (widest + 18.0).min(plot.w / 3.0);
    let row_h: f64 = text_pt * 1.4;
    let start_y: f64 = plot.y + (plot.h - row_h * names.len() as f64).max(0.0) / 2.0;
    let x: f64 = plot.x + plot.w - legend_w;
    for (index, (node, name)) in nodes.iter().zip(&names).enumerate() {
        let color: String = ex_color(
            chart,
            &ChartColorRef::Accent {
                index: node.color_index,
                lum_mod: 1.0,
            },
        );
        let _ = writeln!(
            out,
            "#place(top + left, dx: {}pt, dy: {}pt, box[#box(width: 6pt, height: 6pt, fill: {color})#h(4pt)#text(size: {}pt{})[{}]])",
            format_f64(x),
            format_f64(start_y + index as f64 * row_h),
            format_f64(text_pt),
            chart_legend_text_attrs(chart),
            escape_typst(name)
        );
    }
    Area {
        w: (plot.w - legend_w - 6.0).max(MIN_PLOT_PT),
        ..plot
    }
}

/// What a row may lose in shape by taking another cell.
const ROW_SLACK: f64 = 1.005;

/// Squarified treemap layout (Bruls, Huizing and van Wijk): lay `values`,
/// largest first, into `area` in rows along its shorter side, adding to a
/// row while that improves its cells' aspect ratios. Office weighs the ratios
/// by the cells' sizes, where the paper takes the worst.
pub(super) fn squarify(values: &[f64], area: Area) -> Vec<Area> {
    let total: f64 = values.iter().sum();
    let mut out: Vec<Area> = Vec::with_capacity(values.len());
    if total <= 0.0 || values.is_empty() {
        return vec![
            Area {
                w: 0.0,
                h: 0.0,
                ..area
            };
            values.len()
        ];
    }
    let scale: f64 = area.w * area.h / total;
    let areas: Vec<f64> = values.iter().map(|v| v * scale).collect();
    let mut free = area;
    let mut start = 0;
    while start < areas.len() {
        let side: f64 = free.w.min(free.h);
        let shape = |row: &[f64]| -> f64 {
            let sum: f64 = row.iter().sum();
            if sum <= 0.0 || row.iter().any(|a| *a <= 0.0) {
                return f64::INFINITY;
            }
            let across: f64 = sum / side;
            row.iter()
                .map(|a| {
                    let along: f64 = a / across;
                    a * (along / across).max(across / along)
                })
                .sum::<f64>()
                / sum
        };
        let mut end = start + 1;
        while end < areas.len()
            && shape(&areas[start..=end]) <= shape(&areas[start..end]) * ROW_SLACK
        {
            end += 1;
        }
        let row = &areas[start..end];
        let sum: f64 = row.iter().sum();
        if free.w >= free.h {
            // A column down the left of the free area.
            let col_w: f64 = if free.h > 0.0 { sum / free.h } else { 0.0 };
            let mut y = free.y;
            for a in row {
                let h = if col_w > 0.0 { a / col_w } else { 0.0 };
                out.push(Area {
                    x: free.x,
                    y,
                    w: col_w,
                    h,
                });
                y += h;
            }
            free = Area {
                x: free.x + col_w,
                w: (free.w - col_w).max(0.0),
                ..free
            };
        } else {
            // A row across the top of the free area.
            let row_h: f64 = if free.w > 0.0 { sum / free.w } else { 0.0 };
            let mut x = free.x;
            for a in row {
                let w = if row_h > 0.0 { a / row_h } else { 0.0 };
                out.push(Area {
                    x,
                    y: free.y,
                    w,
                    h: row_h,
                });
                x += w;
            }
            free = Area {
                y: free.y + row_h,
                h: (free.h - row_h).max(0.0),
                ..free
            };
        }
        start = end;
    }
    out
}

/// How high the band of a branch's name is: a part of its own, and one that
/// grows with the text.
const BANNER_H: (f64, f64) = (7.6, 1.22);

/// A label's rough printed width at `size_pt`, for deciding whether it fits.
fn approx_text_w(text: &str, size_pt: f64) -> f64 {
    text.chars().count() as f64 * size_pt * 0.5
}

/// The smallest size a label that must print whole is set in.
const LEAST_WHOLE_PT: f64 = 4.0;

/// The largest size, up to `most`, at which `text` fits in `room` broken at
/// its spaces, the width it needs then, and whether it does fit.
fn whole_label_fit(text: &str, room: (f64, f64), most: f64) -> (f64, f64, bool) {
    let set_in = |size: f64| -> (f64, bool) {
        let (mut lines, mut line, mut widest) = (1.0, 0.0, 0.0_f64);
        for word in text.split_whitespace() {
            // The estimate is short for capitals; leave a word some more.
            let word: f64 = 1.3 * approx_text_w(word, size);
            widest = widest.max(word);
            if line > 0.0 && line + size * 0.5 + word > room.0 {
                (lines, line) = (lines + 1.0, word);
            } else {
                line += word + size * 0.5;
            }
        }
        let fits: bool = widest <= room.0 && lines * size * LINE_H_EM <= room.1;
        (room.0.max(widest), fits)
    };
    let mut size: f64 = most;
    loop {
        let (width, fits) = set_in(size);
        if fits || size <= LEAST_WHOLE_PT {
            return (size, width, fits);
        }
        // In steps by share, so that a huge size takes few of them.
        size = (size * 0.93).max(LEAST_WHOLE_PT.min(most));
    }
}

/// Print `text` whole in `cell` of a treemap, where Office leaves it out:
/// smaller, or over the cells beside it in a colour seen on and off them.
fn write_whole_label(out: &mut String, chart: &Chart, plot: Area, cell: Area, text: &str) {
    let room: (f64, f64) = (cell.w - 2.0 * TREEMAP_LABEL_X_PT, cell.h);
    let (size, width, fits) = whole_label_fit(text, room, label_pt(chart));
    let x: f64 = (cell.x + TREEMAP_LABEL_X_PT).min(plot.x + plot.w - width);
    let _ = writeln!(
        out,
        "#place(top + left, dx: {}pt, dy: {}pt, box(width: {}pt)[#set par(leading: 0.2em)\n#text(size: {}pt, fill: {}, top-edge: \"ascender\", bottom-edge: \"baseline\")[{}]])",
        format_f64(x.max(plot.x)),
        format_f64(cell.y),
        format_f64(width),
        format_f64(size),
        whole_label_paint(fits),
        escape_typst(text),
    );
}

/// Print a region's name whole around `(x, y)`, but on the map's `area`.
fn write_whole_map_label(out: &mut String, area: Area, (x, y): (f64, f64), text: &str, pt: f64) {
    // The estimate is short for capitals.
    let line_w: f64 = 1.3 * approx_text_w(text, pt);
    let width: f64 = line_w.min(area.w);
    let height: f64 = (line_w / width.max(1.0)).ceil() * pt * LINE_H_EM;
    let left: f64 = (x - width / 2.0).min(area.x + area.w - width).max(area.x);
    let top: f64 = (y - height / 2.0).min(area.y + area.h - height).max(area.y);
    let _ = writeln!(
        out,
        "#place(top + left, dx: {}pt, dy: {}pt, box(width: {}pt)[#set par(leading: 0.2em)\n#align(center)[#text(size: {}pt, fill: rgb(64, 64, 64), top-edge: \"ascender\", bottom-edge: \"baseline\")[{}]]])",
        format_f64(left),
        format_f64(top),
        format_f64(width),
        format_f64(pt),
        escape_typst(text),
    );
}

/// White as the other labels on a branch's own colour, dark where the text
/// runs out of it.
fn whole_label_paint(fits: bool) -> String {
    if fits {
        "white".to_string()
    } else {
        rgb(&chart_excel::ex::OFF_MARK_TEXT)
    }
}

fn write_label(out: &mut String, chart: &Chart, (x, baseline): (f64, f64), text: &str) {
    let size: f64 = label_pt(chart);
    let _ = writeln!(
        out,
        "#place(top + left, dx: {}pt, dy: {}pt, text(size: {}pt, fill: white, top-edge: \"ascender\", bottom-edge: \"baseline\")[{}])",
        format_f64(x),
        format_f64(baseline - size * 0.75),
        format_f64(size),
        escape_typst(text),
    );
}

fn write_treemap(out: &mut String, chart: &Chart, nodes: &[ChartTreeNode], plot: Area) {
    let values: Vec<f64> = nodes.iter().map(|node| node.value).collect();
    let cells: Vec<Area> = squarify(&values, plot);
    let label_line: f64 = label_pt(chart) * BANNER_H.1 + BANNER_H.0;
    for (node, cell) in nodes.iter().zip(&cells) {
        let mut cell: Area = *cell;
        if node.banner && cell.h > label_line {
            let _ = writeln!(
                out,
                "#place(top + left, dx: {}pt, dy: {}pt, rect(width: {}pt, height: {}pt, fill: rgb(166, 166, 166), stroke: {}pt + white))",
                format_f64(cell.x),
                format_f64(cell.y),
                format_f64(cell.w),
                format_f64(label_line),
                format_f64(separator_pt(chart)),
            );
            cell.y += label_line;
            cell.h -= label_line;
        }
        write_treemap_node(out, chart, node, cell, plot);
    }
    // Excel lays each top-level branch's name over its top-left corner.
    for (node, cell) in nodes.iter().zip(&cells) {
        if node.children.is_empty() || node.label.is_empty() {
            continue;
        }
        if approx_text_w(&node.label, label_pt(chart)) > cell.w {
            if chart.axis_details.whole_names {
                let band = Area {
                    h: if node.banner { label_line } else { cell.h },
                    ..*cell
                };
                write_whole_label(out, chart, plot, band, &node.label);
            }
        } else {
            write_label(
                out,
                chart,
                (
                    cell.x + TREEMAP_LABEL_X_PT,
                    cell.y
                        + TREEMAP_PARENT_BASELINE.0
                        + TREEMAP_PARENT_BASELINE.1 * label_pt(chart),
                ),
                &node.label,
            );
        }
    }
}

fn write_treemap_node(
    out: &mut String,
    chart: &Chart,
    node: &ChartTreeNode,
    cell: Area,
    plot: Area,
) {
    if !node.children.is_empty() {
        let values: Vec<f64> = node.children.iter().map(|child| child.value).collect();
        for (child, area) in node.children.iter().zip(squarify(&values, cell)) {
            write_treemap_node(out, chart, child, area, plot);
        }
        return;
    }
    let fill: String = ex_color(
        chart,
        &ChartColorRef::Accent {
            index: node.color_index,
            lum_mod: 1.0,
        },
    );
    let _ = writeln!(
        out,
        "#place(top + left, dx: {}pt, dy: {}pt, rect(width: {}pt, height: {}pt, fill: {fill}, stroke: {}pt + white))",
        format_f64(cell.x),
        format_f64(cell.y),
        format_f64(cell.w),
        format_f64(cell.h),
        format_f64(separator_pt(chart)),
    );
    if !node.label.is_empty()
        && approx_text_w(&node.label, label_pt(chart)) + TREEMAP_LABEL_X_PT <= cell.w
        && cell.h >= label_pt(chart) * 1.2
    {
        write_label(
            out,
            chart,
            (
                cell.x + TREEMAP_LABEL_X_PT,
                cell.y + cell.h
                    - TREEMAP_LABEL_BASELINE.0
                    - TREEMAP_LABEL_BASELINE.1 * label_pt(chart),
            ),
            &node.label,
        );
    } else if chart.axis_details.whole_names && !node.label.is_empty() {
        write_whole_label(out, chart, plot, cell, &node.label);
    }
}

/// The deepest level below `nodes`, counting `nodes` as 1.
fn tree_depth(nodes: &[ChartTreeNode]) -> usize {
    nodes
        .iter()
        .map(|node| 1 + tree_depth(&node.children))
        .max()
        .unwrap_or(0)
}

fn write_sunburst(out: &mut String, chart: &Chart, nodes: &[ChartTreeNode], plot: Area) {
    let depth: usize = tree_depth(nodes);
    if depth == 0 {
        return;
    }
    let radius: f64 = plot.w.min(plot.h) / 2.0;
    let centre: (f64, f64) = (plot.x + plot.w / 2.0, plot.y + plot.h / 2.0);
    // Every ring, and the hole in the middle, is one ring width across.
    let ring: f64 = radius / (depth as f64 + 1.0);
    let total: f64 = nodes.iter().map(|node| node.value).sum();
    if total <= 0.0 {
        return;
    }
    let mut labels: Vec<RadialLabel> = Vec::new();
    write_sunburst_level(
        out,
        chart,
        nodes,
        SunburstRing {
            centre,
            ring,
            level: 1,
            start: -std::f64::consts::FRAC_PI_2,
            sweep: std::f64::consts::TAU,
        },
        &mut labels,
    );
    for label in labels {
        // Centred on its segment's middle and turned about that point, the
        // label wraps in the ring's width.
        let box_h: f64 = SUNBURST_LABEL_LINES * label_pt(chart) * LINE_H_EM;
        let _ = writeln!(
            out,
            "#place(top + left, dx: {}pt, dy: {}pt, rotate({}deg, box(width: {}pt, height: {}pt)[#align(center + horizon)[#text(size: {}pt, fill: {})[{}]]]))",
            format_f64(label.x - label.width / 2.0),
            format_f64(label.y - box_h / 2.0),
            format_f64(label.angle_deg),
            format_f64(label.width),
            format_f64(box_h),
            format_f64(label.size),
            whole_label_paint(label.fits),
            escape_typst(&label.text),
        );
    }
}

/// A sunburst label: its segment's middle, its turn and the width it wraps
/// in.
struct RadialLabel {
    x: f64,
    y: f64,
    angle_deg: f64,
    width: f64,
    size: f64,
    /// Whether it stays on its segment.
    fits: bool,
    text: String,
}

/// The most lines a sunburst label's box holds, and a line's height in ems.
const SUNBURST_LABEL_LINES: f64 = 3.0;
const LINE_H_EM: f64 = 1.2;
/// A sunburst label's inset from each edge of its ring.
const SUNBURST_LABEL_PAD_PT: f64 = 2.0;

/// The turn, in degrees clockwise, that runs text along the radius at
/// `angle` (radians, clockwise from three o'clock) and still reads left to
/// right: labels on the left half are turned half a revolution back.
fn radial_turn_deg(angle: f64) -> f64 {
    let mut degrees: f64 = angle.to_degrees().rem_euclid(360.0);
    if degrees > 90.0 && degrees <= 270.0 {
        degrees -= 180.0;
    } else if degrees > 270.0 {
        degrees -= 360.0;
    }
    degrees
}

#[derive(Clone, Copy)]
struct SunburstRing {
    centre: (f64, f64),
    ring: f64,
    level: usize,
    start: f64,
    sweep: f64,
}

fn write_sunburst_level(
    out: &mut String,
    chart: &Chart,
    nodes: &[ChartTreeNode],
    at: SunburstRing,
    labels: &mut Vec<RadialLabel>,
) {
    let total: f64 = nodes.iter().map(|node| node.value).sum();
    if total <= 0.0 {
        return;
    }
    let inner: f64 = at.ring * at.level as f64;
    let outer: f64 = inner + at.ring;
    let mut start: f64 = at.start;
    for node in nodes {
        let sweep: f64 = at.sweep * node.value / total;
        let fill: String = ex_color(
            chart,
            &ChartColorRef::Accent {
                index: node.color_index,
                lum_mod: 1.0,
            },
        );
        let ring: Ring = Ring {
            centre: at.centre,
            inner,
            outer,
            line_pt: separator_pt(chart),
        };
        write_ring_segment(out, &ring, start, sweep, &fill);
        let mid_radius: f64 = (inner + outer) / 2.0;
        let mid_angle: f64 = start + sweep / 2.0;
        // Excel prints a label where its lines, wrapped in the ring's width,
        // fit across the segment's arc.
        let width: f64 = (at.ring - 2.0 * SUNBURST_LABEL_PAD_PT).max(1.0);
        let lines: f64 = (approx_text_w(&node.label, label_pt(chart)) / width)
            .ceil()
            .max(1.0);
        if !node.label.is_empty()
            && lines <= SUNBURST_LABEL_LINES
            && lines * label_pt(chart) * LINE_H_EM <= mid_radius * sweep.abs()
        {
            labels.push(RadialLabel {
                x: at.centre.0 + mid_radius * mid_angle.cos(),
                y: at.centre.1 + mid_radius * mid_angle.sin(),
                angle_deg: radial_turn_deg(mid_angle),
                width,
                size: label_pt(chart),
                fits: true,
                text: node.label.clone(),
            });
        } else if chart.axis_details.whole_names && !node.label.is_empty() {
            let room: (f64, f64) = (width, mid_radius * sweep.abs());
            let (size, width, fits) = whole_label_fit(&node.label, room, label_pt(chart));
            labels.push(RadialLabel {
                x: at.centre.0 + mid_radius * mid_angle.cos(),
                y: at.centre.1 + mid_radius * mid_angle.sin(),
                angle_deg: radial_turn_deg(mid_angle),
                width,
                size,
                fits,
                text: node.label.clone(),
            });
        }
        if !node.children.is_empty() {
            write_sunburst_level(
                out,
                chart,
                &node.children,
                SunburstRing {
                    level: at.level + 1,
                    start,
                    sweep,
                    ..at
                },
                labels,
            );
        }
        start += sweep;
    }
}

/// One ring of a sunburst and the weight of its segments' outline.
struct Ring {
    centre: (f64, f64),
    inner: f64,
    outer: f64,
    line_pt: f64,
}

/// A ring segment between two radii, filled and outlined in white.
fn write_ring_segment(out: &mut String, ring: &Ring, start: f64, sweep: f64, fill: &str) {
    let Ring {
        centre,
        inner,
        outer,
        line_pt,
    } = *ring;
    // Polylines at about two degrees a step are indistinguishable from arcs
    // at chart sizes.
    let steps: usize = ((sweep.abs() / 0.035).ceil() as usize).max(1);
    let mut points: Vec<(f64, f64)> = Vec::with_capacity(2 * steps + 2);
    for i in 0..=steps {
        let angle = start + sweep * i as f64 / steps as f64;
        points.push((
            centre.0 + outer * angle.cos(),
            centre.1 + outer * angle.sin(),
        ));
    }
    for i in (0..=steps).rev() {
        let angle = start + sweep * i as f64 / steps as f64;
        points.push((
            centre.0 + inner * angle.cos(),
            centre.1 + inner * angle.sin(),
        ));
    }
    write_polygon(
        out,
        &points,
        fill,
        &format!("{}pt + white", format_f64(line_pt)),
    );
}

fn write_polygon(out: &mut String, points: &[(f64, f64)], fill: &str, stroke: &str) {
    if points.len() < 3 {
        return;
    }
    let vertices: Vec<String> = points
        .iter()
        .map(|(x, y)| format!("({}pt, {}pt)", format_f64(*x), format_f64(*y)))
        .collect();
    let _ = writeln!(
        out,
        "#place(top + left, polygon(fill: {fill}, stroke: {stroke}, {}))",
        vertices.join(", ")
    );
}

/// Web Mercator's northing for `latitude` degrees, in radians of longitude.
fn mercator_y(latitude: f64) -> f64 {
    let phi = latitude.clamp(-85.0, 85.0).to_radians();
    (std::f64::consts::FRAC_PI_4 + phi / 2.0).tan().ln()
}

fn write_region_map(out: &mut String, chart: &Chart, map: &ChartRegionMap, plot: Area) {
    // The legend takes the right of the plot; the attribution the bottom.
    let legend_w: f64 = if map.has_legend && map.scale_max.is_some() {
        MAP_LEGEND_W_PT
    } else {
        0.0
    };
    let credit_h: f64 = 2.0 * 6.0;
    let area = Area {
        w: (plot.w - legend_w).max(MIN_PLOT_PT),
        h: (plot.h - credit_h).max(MIN_PLOT_PT),
        ..plot
    };
    let high: Color = chart
        .theme_accent_colors
        .first()
        .copied()
        .unwrap_or(DEFAULT_ACCENTS[0]);
    let high: Color = lum_modulated(high, 0.75);
    let (low_value, high_value) = (
        map.scale_min.as_ref().map_or(0.0, |(v, _)| *v),
        map.scale_max.as_ref().map_or(1.0, |(v, _)| *v),
    );
    let shade = |value: f64| -> Color {
        let t = if high_value > low_value {
            ((value - low_value) / (high_value - low_value)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let mix = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * t).round() as u8;
        Color::new(
            mix(MAP_LOW_FILL.r, high.r),
            mix(MAP_LOW_FILL.g, high.g),
            mix(MAP_LOW_FILL.b, high.b),
        )
    };

    // Fit the regions' Mercator extent into the area, centred.
    let mut bounds = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for region in &map.regions {
        for ring in &region.rings {
            for (lon, lat) in ring {
                let (x, y) = (lon.to_radians(), mercator_y(*lat));
                bounds = (
                    bounds.0.min(x),
                    bounds.1.min(y),
                    bounds.2.max(x),
                    bounds.3.max(y),
                );
            }
        }
    }
    if bounds.0 < bounds.2 && bounds.1 < bounds.3 {
        let scale: f64 = (area.w / (bounds.2 - bounds.0)).min(area.h / (bounds.3 - bounds.1));
        let dx: f64 = area.x + (area.w - (bounds.2 - bounds.0) * scale) / 2.0;
        let dy: f64 = area.y + (area.h - (bounds.3 - bounds.1) * scale) / 2.0;
        let project = |(lon, lat): (f64, f64)| -> (f64, f64) {
            (
                dx + (lon.to_radians() - bounds.0) * scale,
                dy + (bounds.3 - mercator_y(lat)) * scale,
            )
        };
        let mut labels: Vec<(f64, f64, f64, String)> = Vec::new();
        // Unvalued regions first, so a valued neighbour's outline is on top.
        let mut ordered: Vec<&crate::ir::ChartMapRegion> = map.regions.iter().collect();
        ordered.sort_by_key(|region| region.value.is_some());
        for region in ordered {
            let fill: String = rgb(&region.value.map_or(MAP_EMPTY_FILL, &shade));
            let mut extent = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            let mut biggest: (f64, &[(f64, f64)]) = (0.0, &[]);
            for ring in &region.rings {
                let points: Vec<(f64, f64)> = ring.iter().map(|p| project(*p)).collect();
                let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                for (x, y) in &points {
                    (x0, y0, x1, y1) = (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y));
                }
                extent = (
                    extent.0.min(x0),
                    extent.1.min(y0),
                    extent.2.max(x1),
                    extent.3.max(y1),
                );
                if (x1 - x0) * (y1 - y0) > biggest.0 {
                    biggest = ((x1 - x0) * (y1 - y0), ring);
                }
                write_polygon(out, &points, &fill, "0.5pt + white");
            }
            if let Some(label) = &region.label {
                // The label sits on the largest outline's box, where it fits.
                let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                for point in biggest.1 {
                    let (x, y) = project(*point);
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
                let text_pt: f64 = 7.0;
                if chart.axis_details.whole_names
                    || approx_text_w(label, text_pt) <= (x1 - x0) && y1 - y0 >= text_pt
                {
                    labels.push(((x0 + x1) / 2.0, (y0 + y1) / 2.0, text_pt, label.clone()));
                }
            }
        }
        for (x, y, size, text) in labels {
            let w = approx_text_w(&text, size);
            if chart.axis_details.whole_names {
                write_whole_map_label(out, area, (x, y), &text, size);
                continue;
            }
            let _ = writeln!(
                out,
                "#place(top + left, dx: {}pt, dy: {}pt, text(size: {}pt, fill: rgb(64, 64, 64))[{}])",
                format_f64(x - w / 2.0),
                format_f64(y - size / 2.0),
                format_f64(size),
                escape_typst(&text),
            );
        }
    }

    // The colour scale: the series name, then a bar from the highest value
    // at the top to the lowest, each end labelled.
    if legend_w > 0.0 {
        let x: f64 = plot.x + plot.w - legend_w + 8.0;
        let mut y: f64 = plot.y + 4.0;
        if let Some(name) = &map.series_name {
            let _ = writeln!(
                out,
                "#place(top + left, dx: {}pt, dy: {}pt, text(size: {}pt{})[{}])",
                format_f64(x),
                format_f64(y),
                format_f64(chart_legend_text_pt(chart)),
                chart_legend_text_attrs(chart),
                escape_typst(name),
            );
            y += chart_legend_text_pt(chart) * 1.6;
        }
        let bar_h: f64 = (plot.h * 0.4).max(24.0);
        let _ = writeln!(
            out,
            "#place(top + left, dx: {}pt, dy: {}pt, rect(width: 8pt, height: {}pt, stroke: none, fill: gradient.linear({}, {}, angle: 90deg)))",
            format_f64(x),
            format_f64(y),
            format_f64(bar_h),
            rgb(&shade(high_value)),
            rgb(&shade(low_value)),
        );
        for ((_, printed), at) in [(&map.scale_max, y), (&map.scale_min, y + bar_h - 6.0)]
            .into_iter()
            .filter_map(|(end, at)| end.as_ref().map(|end| (end, at)))
        {
            let _ = writeln!(
                out,
                "#place(top + left, dx: {}pt, dy: {}pt, text(size: 6pt, fill: rgb(89, 89, 89))[{}])",
                format_f64(x + 11.0),
                format_f64(at),
                escape_typst(printed),
            );
        }
    }

    // The data credits, in Excel's small grey print at the bottom right.
    let mut credits: Vec<String> = Vec::new();
    if let Some(attribution) = &map.attribution {
        credits.push(attribution.clone());
    }
    if !map.copyrights.is_empty() {
        credits.push(format!("© {}", map.copyrights.join(", ")));
    }
    for (index, credit) in credits.iter().enumerate() {
        let _ = writeln!(
            out,
            "#place(top + right, dx: {}pt, dy: {}pt, text(size: 4pt, fill: rgb(89, 89, 89))[{}])",
            format_f64(-(EX_PLOT_INSET_PT + legend_w * 0.0)),
            format_f64(plot.y + plot.h - credit_h + index as f64 * 6.0),
            escape_typst(credit),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row is judged by all its cells, the large ones most.
    #[test]
    fn a_treemaps_rows_weigh_their_cells() {
        let area = Area {
            x: 0.0,
            y: 0.0,
            w: 300.0,
            h: 200.0,
        };
        let cells: Vec<Area> = squarify(&[6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0], area);
        let covered: f64 = cells.iter().map(|cell| cell.w * cell.h).sum();
        assert!((covered - 60_000.0).abs() < 1e-6);
        // The first two share a column, each half its height.
        assert_eq!((cells[0].x, cells[1].x), (0.0, 0.0));
        assert!((cells[0].h - 100.0).abs() < 1e-9 && (cells[0].w - 150.0).abs() < 1e-9);
        assert!(squarify(&[0.0, 0.0], area).iter().all(|cell| cell.w == 0.0));
    }

    /// Past the accents a branch is a darker or a paler one, not the same
    /// again.
    #[test]
    fn branches_past_the_accents_vary_them() {
        let grey = Color {
            r: 100,
            g: 100,
            b: 100,
        };
        assert_eq!(lum_modulated(grey, 0.6).r, 60);
        let paler: u8 = lum_varied(grey, 0.8, 0.2).r;
        assert!((130..=132).contains(&paler), "{paler}");
        assert_eq!(lum_modulated(grey, 1.0), grey);
    }

    /// A chart whose theme states no accents takes Office's own, and each
    /// round of them is another shade.
    #[test]
    fn branches_without_a_theme_vary_too() {
        let colors = std::collections::HashMap::new();
        let scheme = crate::parser::drawingml::SchemeColors {
            colors: &colors,
            aliases: &std::collections::HashMap::new(),
        };
        let xml = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:ser><c:val><c:numLit><c:pt idx="0"><c:v>1</c:v></c:pt></c:numLit></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
        let chart: Chart = crate::parser::chart::parse_chart_xml(xml, &scheme).expect("a chart");
        assert!(chart.theme_accent_colors.is_empty());
        let color = |index: usize| {
            ex_color(
                &chart,
                &ChartColorRef::Accent {
                    index,
                    lum_mod: 1.0,
                },
            )
        };
        let all: std::collections::HashSet<String> =
            (0..2 * DEFAULT_ACCENTS.len()).map(color).collect();
        assert_eq!(all.len(), 2 * DEFAULT_ACCENTS.len());
        assert_eq!(color(0), rgb(&DEFAULT_ACCENTS[0]));
    }
}
