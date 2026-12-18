//! chartEx layouts no classic chart family can draw: box-and-whisker.
//!
//! Each is read into a [`ChartExPlot`] the renderer draws, and a classic
//! `c:chartSpace` "shell" the chart parser reads for everything around the
//! plot: the title, the legend and, for a box-and-whisker chart, the axes.

use std::fmt::Write as _;

use super::{
    Dimension, Node, escape, general, parse_tree, read_axes, read_dimension, text_of, title_xml,
};
use crate::ir::{ChartColorRef, ChartExPlot, ChartMark, ChartMarkShape};

/// Excel's default outline width for chartEx series, in points.
const DEFAULT_LINE_PT: f64 = 0.75;
/// The share of a box's width its whisker caps span.
const WHISKER_CAP_SHARE: f64 = 0.3;
/// The gap between neighbouring boxes of one category, as a share of a box's
/// width.
const BOX_GAP_SHARE: f64 = 0.1;
/// The size of the mean's `x` marker and of a point marker, in points.
const MEAN_MARKER_PT: f64 = 6.0;
const POINT_MARKER_PT: f64 = 5.0;

/// The plot and shell of a chartEx part whose layout is one of those this
/// module draws, or `None` for any other.
pub(crate) fn chartex_ex_plot(
    xml: &str,
    book: &umya_spreadsheet::Spreadsheet,
) -> Option<(String, ChartExPlot)> {
    let root = parse_tree(xml)?;
    if root.name != "chartSpace" {
        return None;
    }
    let chart = root.child("chart")?;
    let plot_area = chart.child("plotArea")?;
    let region = plot_area.child("plotAreaRegion")?;
    let all_series: Vec<&Node> = region.children_named("series").collect();
    let layout: &str = all_series.first()?.attr("layoutId")?;
    let chart_data = root.child("chartData")?;
    let data_for = |series: &Node| -> Option<&Node> {
        let id: &str = series
            .child("dataId")
            .and_then(|id| id.attr("val"))
            .unwrap_or("0");
        chart_data
            .children_named("data")
            .find(|data| data.attr("id").unwrap_or("0") == id)
    };
    let title: String = title_xml(chart.child("title"), "Chart Title", book);
    let legend_pos: Option<&str> = chart
        .child("legend")
        .map(|legend| match legend.attr("pos") {
            Some("t") => "t",
            Some("b") => "b",
            Some("l") => "l",
            _ => "r",
        });
    match layout {
        "boxWhisker" => {
            let series: Vec<&Node> = all_series
                .into_iter()
                .filter(|series| series.attr("layoutId") == Some("boxWhisker"))
                .collect();
            box_whisker(&series, &data_for, plot_area, &title, legend_pos, book)
        }
        _ => None,
    }
}

/// A classic chart holding `series_xml` as an otherwise bare column chart,
/// with the given title and legend. `hidden_legend` lists the series indices
/// whose legend entries are deleted.
fn shell_xml(
    title: &str,
    legend_pos: Option<&str>,
    plot_xml: &str,
    hidden_legend: &[usize],
) -> String {
    let mut out = String::new();
    out.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:chart>"#,
    );
    out.push_str(title);
    let _ = write!(
        out,
        r#"<c:autoTitleDeleted val="{}"/><c:plotArea>"#,
        u8::from(title.is_empty())
    );
    if plot_xml.is_empty() {
        out.push_str(r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="1"/><c:axPos val="b"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="1"/><c:axPos val="l"/><c:crossAx val="1"/></c:valAx>"#);
    } else {
        out.push_str(plot_xml);
    }
    out.push_str("</c:plotArea>");
    if let Some(position) = legend_pos {
        let _ = write!(out, r#"<c:legend><c:legendPos val="{position}"/>"#);
        for index in hidden_legend {
            let _ = write!(
                out,
                r#"<c:legendEntry><c:idx val="{index}"/><c:delete val="1"/></c:legendEntry>"#
            );
        }
        out.push_str(r#"<c:overlay val="0"/></c:legend>"#);
    }
    out.push_str(r#"<c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#);
    out
}

/// The outline width a series' `cx:spPr/a:ln@w` states, in points.
fn line_width_pt(series: &Node) -> f64 {
    series
        .path(&["spPr", "ln"])
        .and_then(|ln| ln.attr("w"))
        .and_then(|w| w.parse::<f64>().ok())
        .map_or(DEFAULT_LINE_PT, |emu| emu / 12700.0)
}

/// The value at quantile `p` of `sorted`, by Excel's `QUARTILE.EXC`
/// (`exclusive`) or `QUARTILE.INC` interpolation, clamped to the data.
pub(super) fn quantile(sorted: &[f64], p: f64, exclusive: bool) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    if n == 1 {
        return sorted[0];
    }
    let position: f64 = if exclusive {
        p * (n as f64 + 1.0) - 1.0
    } else {
        p * (n as f64 - 1.0)
    };
    let position = position.clamp(0.0, (n - 1) as f64);
    let low = position.floor() as usize;
    let high = (low + 1).min(n - 1);
    sorted[low] + (sorted[high] - sorted[low]) * (position - low as f64)
}

/// What one box of a box-and-whisker chart draws.
#[derive(Debug, PartialEq)]
pub(super) struct BoxStats {
    pub(super) q1: f64,
    pub(super) median: f64,
    pub(super) q3: f64,
    pub(super) mean: f64,
    /// The whiskers' ends: the farthest points within 1.5 interquartile
    /// ranges of the box.
    pub(super) low: f64,
    pub(super) high: f64,
    pub(super) outliers: Vec<f64>,
    pub(super) inliers: Vec<f64>,
}

pub(super) fn box_stats(values: &[f64], exclusive: bool) -> Option<BoxStats> {
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(f64::total_cmp);
    let q1 = quantile(&sorted, 0.25, exclusive);
    let median = quantile(&sorted, 0.5, exclusive);
    let q3 = quantile(&sorted, 0.75, exclusive);
    let reach = 1.5 * (q3 - q1);
    let (inliers, outliers): (Vec<f64>, Vec<f64>) = sorted
        .iter()
        .partition(|v| **v >= q1 - reach && **v <= q3 + reach);
    let low = inliers.first().copied().unwrap_or(q1).min(q1);
    let high = inliers.last().copied().unwrap_or(q3).max(q3);
    let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
    Some(BoxStats {
        q1,
        median,
        q3,
        mean,
        low,
        high,
        outliers,
        inliers,
    })
}

fn accent(index: usize, lum_mod: f64) -> Option<ChartColorRef> {
    Some(ChartColorRef::Accent { index, lum_mod })
}

/// A box-and-whisker chart: per category, one box per series, side by side
/// the way clustered columns stand, over a column chart's axes.
fn box_whisker<'a>(
    series: &[&'a Node],
    data_for: &dyn Fn(&'a Node) -> Option<&'a Node>,
    plot_area: &Node,
    title: &str,
    legend_pos: Option<&str>,
    book: &umya_spreadsheet::Spreadsheet,
) -> Option<(String, ChartExPlot)> {
    // Each series' points, grouped by category label in first-seen order.
    let mut categories: Vec<String> = Vec::new();
    let mut grouped: Vec<Vec<Vec<f64>>> = Vec::new();
    for entry in series {
        let Some(data) = data_for(entry) else {
            grouped.push(Vec::new());
            continue;
        };
        let values: Dimension = data
            .children
            .iter()
            .find(|dim| dim.name == "numDim")
            .map(|dim| read_dimension(dim, book))
            .unwrap_or_default();
        let labels: Option<Dimension> = data
            .children
            .iter()
            .find(|dim| dim.name == "strDim" && dim.attr("type") == Some("cat"))
            .map(|dim| read_dimension(dim, book));
        let mut by_category: Vec<Vec<f64>> = Vec::new();
        for index in 0..values.points.len() {
            let Some(value) = values.number(index) else {
                continue;
            };
            let label: String = labels
                .as_ref()
                .and_then(|labels| labels.printed(index))
                .unwrap_or("1")
                .to_string();
            let slot = match categories.iter().position(|known| *known == label) {
                Some(slot) => slot,
                None => {
                    categories.push(label);
                    categories.len() - 1
                }
            };
            if by_category.len() <= slot {
                by_category.resize(slot + 1, Vec::new());
            }
            by_category[slot].push(value);
        }
        grouped.push(by_category);
    }
    if categories.is_empty() {
        categories.push("1".to_string());
    }

    let axes = read_axes(plot_area, book);
    let gap: f64 = plot_area
        .children_named("axis")
        .find_map(|axis| axis.child("catScaling"))
        .and_then(|scaling| scaling.attr("gapWidth"))
        .and_then(|gap| gap.parse::<f64>().ok())
        .unwrap_or(1.0)
        .max(0.0);
    let boxes = series.len().max(1) as f64;
    let cluster: f64 = 1.0 / (1.0 + gap);
    let box_w: f64 = cluster / (boxes + BOX_GAP_SHARE * (boxes - 1.0));
    let step: f64 = box_w * (1.0 + BOX_GAP_SHARE);

    let mut marks: Vec<ChartMark> = Vec::new();
    let mut highest: Vec<f64> = vec![0.0; categories.len()];
    let mut lowest: Vec<f64> = vec![0.0; categories.len()];
    for (j, entry) in series.iter().enumerate() {
        let visibility = entry.path(&["layoutPr", "visibility"]);
        let shown = |name: &str, default: bool| -> bool {
            visibility
                .and_then(|v| v.attr(name))
                .map_or(default, |v| v == "1" || v == "true")
        };
        let exclusive: bool = entry
            .path(&["layoutPr", "statistics"])
            .and_then(|s| s.attr("quartileMethod"))
            != Some("inclusive");
        let labelled: bool = entry
            .child("dataLabels")
            .map(|labels| {
                labels
                    .child("visibility")
                    .is_none_or(|v| v.attr("value") != Some("0"))
            })
            .unwrap_or(false);
        let width: f64 = line_width_pt(entry);
        let fill = accent(j, 1.0);
        let line = accent(j, 0.75);
        let mark = |shape: ChartMarkShape, filled: bool| ChartMark {
            shape,
            fill: if filled { fill.clone() } else { None },
            stroke: line.clone(),
            stroke_width_pt: width,
        };
        let mut means: Vec<(f64, f64)> = Vec::new();
        for (i, values) in grouped[j].iter().enumerate() {
            let Some(stats) = box_stats(values, exclusive) else {
                continue;
            };
            highest[i] = highest[i].max(stats.high).max(
                stats
                    .outliers
                    .iter()
                    .copied()
                    .fold(f64::NEG_INFINITY, f64::max),
            );
            lowest[i] = lowest[i]
                .min(stats.low)
                .min(stats.outliers.iter().copied().fold(f64::INFINITY, f64::min));
            let left: f64 = i as f64 + 0.5 - cluster / 2.0 + j as f64 * step;
            let right: f64 = left + box_w;
            let centre: f64 = left + box_w / 2.0;
            let cap: f64 = box_w * WHISKER_CAP_SHARE / 2.0;
            for (end, edge) in [(stats.high, stats.q3), (stats.low, stats.q1)] {
                marks.push(mark(
                    ChartMarkShape::Line {
                        x0: centre - cap,
                        y0: end,
                        x1: centre + cap,
                        y1: end,
                    },
                    false,
                ));
                marks.push(mark(
                    ChartMarkShape::Line {
                        x0: centre,
                        y0: edge,
                        x1: centre,
                        y1: end,
                    },
                    false,
                ));
            }
            marks.push(mark(
                ChartMarkShape::Rect {
                    x0: left,
                    y0: stats.q1,
                    x1: right,
                    y1: stats.q3,
                },
                true,
            ));
            marks.push(mark(
                ChartMarkShape::Line {
                    x0: left,
                    y0: stats.median,
                    x1: right,
                    y1: stats.median,
                },
                false,
            ));
            if shown("meanMarker", true) {
                marks.push(mark(
                    ChartMarkShape::Cross {
                        x: centre,
                        y: stats.mean,
                        size_pt: MEAN_MARKER_PT,
                    },
                    false,
                ));
            }
            means.push((centre, stats.mean));
            let mut points: Vec<f64> = Vec::new();
            if shown("outliers", true) {
                points.extend(&stats.outliers);
            }
            if shown("nonoutliers", false) {
                points.extend(&stats.inliers);
            }
            for value in &points {
                marks.push(ChartMark {
                    shape: ChartMarkShape::Circle {
                        x: centre,
                        y: *value,
                        size_pt: POINT_MARKER_PT,
                    },
                    fill: None,
                    stroke: line.clone(),
                    stroke_width_pt: width,
                });
            }
            if labelled {
                let mut printed: Vec<f64> =
                    vec![stats.high, stats.q3, stats.median, stats.q1, stats.low];
                if shown("meanMarker", true) {
                    printed.push(stats.mean);
                }
                printed.extend(&points);
                for value in printed {
                    marks.push(ChartMark {
                        shape: ChartMarkShape::Label {
                            x: centre + box_w * 0.02,
                            y: value,
                            text: general(value),
                        },
                        fill: Some(ChartColorRef::Rgb(crate::ir::Color::new(0x40, 0x40, 0x40))),
                        stroke: None,
                        stroke_width_pt: 0.0,
                    });
                }
            }
        }
        if shown("meanLine", false) && means.len() > 1 {
            for pair in means.windows(2) {
                marks.push(mark(
                    ChartMarkShape::Line {
                        x0: pair[0].0,
                        y0: pair[0].1,
                        x1: pair[1].0,
                        y1: pair[1].1,
                    },
                    false,
                ));
            }
        }
    }

    // The shell: one key-only series per box series, for the legend, and
    // unpainted ones whose columns reach the boxes' extremes, so the value
    // axis scales to the boxes as Excel's does.
    let mut plot = String::new();
    plot.push_str(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>"#,
    );
    let point_list = |values: &[f64]| -> String {
        let mut list = format!(r#"<c:numLit><c:ptCount val="{}"/>"#, values.len());
        for (i, value) in values.iter().enumerate() {
            let _ = write!(list, r#"<c:pt idx="{i}"><c:v>{value}</c:v></c:pt>"#);
        }
        list.push_str("</c:numLit>");
        list
    };
    let mut category_list = format!(r#"<c:strLit><c:ptCount val="{}"/>"#, categories.len());
    for (i, category) in categories.iter().enumerate() {
        let _ = write!(
            category_list,
            r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#,
            escape(category)
        );
    }
    category_list.push_str("</c:strLit>");
    let zeros: Vec<f64> = vec![0.0; categories.len()];
    let mut hidden: Vec<usize> = Vec::new();
    let mut index = 0usize;
    for (j, entry) in series.iter().enumerate() {
        let name: String = entry
            .child("tx")
            .and_then(|tx| text_of(tx, book))
            .unwrap_or_default();
        let _ = write!(
            plot,
            r#"<c:ser><c:idx val="{index}"/><c:order val="{index}"/><c:tx><c:v>{}</c:v></c:tx><c:spPr><a:solidFill><a:schemeClr val="accent{}"/></a:solidFill></c:spPr><c:cat>{category_list}</c:cat><c:val>{}</c:val></c:ser>"#,
            escape(&name),
            j % 6 + 1,
            point_list(&zeros)
        );
        index += 1;
    }
    for extent in [&highest, &lowest] {
        if extent.iter().all(|v| *v == 0.0) {
            continue;
        }
        let _ = write!(
            plot,
            r#"<c:ser><c:idx val="{index}"/><c:order val="{index}"/><c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr><c:cat>{category_list}</c:cat><c:val>{}</c:val></c:ser>"#,
            point_list(extent)
        );
        hidden.push(index);
        index += 1;
    }
    let _ = write!(
        plot,
        r#"<c:gapWidth val="{}"/><c:axId val="1"/><c:axId val="2"/></c:barChart>"#,
        (gap * 100.0).round().clamp(0.0, 500.0) as u32
    );
    let _ = write!(
        plot,
        r#"<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="{}"/><c:axPos val="b"/>{}<c:majorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="2"/></c:catAx>"#,
        u8::from(axes.category_deleted),
        axes.category_title,
    );
    let _ = write!(
        plot,
        r#"<c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="{}"/><c:axPos val="l"/>{}{}<c:majorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="1"/></c:valAx>"#,
        u8::from(axes.value_deleted),
        if axes.gridlines && !axes.value_deleted {
            "<c:majorGridlines/>"
        } else {
            ""
        },
        axes.value_title,
    );
    Some((
        shell_xml(title, legend_pos, &plot, &hidden),
        ChartExPlot::AxisMarks(marks),
    ))
}

#[cfg(test)]
#[path = "xlsx_chartex_plots_tests.rs"]
mod tests;
