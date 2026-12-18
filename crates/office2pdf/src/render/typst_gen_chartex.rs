//! Plots of the chartEx layouts the classic families cannot draw: the marks
//! of a box-and-whisker chart over its axis plot.

use super::*;
use crate::ir::{ChartColorRef, ChartMark, ChartMarkShape};

/// Excel's chartEx data label size, in points.
const EX_LABEL_PT: f64 = 9.0;

/// The Typst colour a mark names.
pub(super) fn ex_color(chart: &Chart, color: &ChartColorRef) -> String {
    match color {
        ChartColorRef::Rgb(color) => rgb(color),
        ChartColorRef::Accent { index, lum_mod } => {
            let base: Color = chart
                .theme_accent_colors
                .get(index % chart.theme_accent_colors.len().max(1))
                .copied()
                .unwrap_or_else(|| DEFAULT_ACCENTS[index % DEFAULT_ACCENTS.len()]);
            rgb(&lum_modulated(base, *lum_mod))
        }
    }
}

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
    if (lum_mod - 1.0).abs() < f64::EPSILON {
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
    let l = (l * lum_mod).clamp(0.0, 1.0);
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
            ChartMarkShape::Label { x: lx, y: ly, text } => {
                let _ = writeln!(
                    out,
                    "#place(top + left, dx: {}pt, dy: {}pt, box(height: {}pt)[#align(horizon)[#text(size: {}pt, fill: {fill})[{}]]])",
                    format_f64(x(*lx)),
                    format_f64(y(*ly) - EX_LABEL_PT * 0.6),
                    format_f64(EX_LABEL_PT * 1.2),
                    format_f64(EX_LABEL_PT),
                    escape_typst(text),
                );
            }
        }
    }
}
