//! chartEx layouts no classic chart family can draw: box-and-whisker,
//! treemap, sunburst and region map.
//!
//! Each is read into a [`ChartExPlot`] the renderer draws, and a classic
//! `c:chartSpace` "shell" the chart parser reads for everything around the
//! plot: the title, the legend and, for a box-and-whisker chart, the axes.

use std::fmt::Write as _;

use super::super::chart_cache::{cell_position, referenced_cells};
use super::{
    Dimension, Node, cached_level_points, chart_area_xml, escape, general, legend_text_xml,
    parse_tree, read_axes, read_dimension, resolve_name, text_of, title_xml,
};
use crate::ir::{
    ChartColorRef, ChartExPlot, ChartMapRegion, ChartMark, ChartMarkShape, ChartRegionMap,
    ChartTreeNode,
};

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
/// The gap between a box-and-whisker label and the mark it labels.
const LABEL_GAP_PT: f64 = 1.0;

/// The plot and shell of a chartEx part whose layout is one of those this
/// module draws, or `None` for any other.
pub(super) fn chartex_ex_plot(
    root: &Node,
    book: &umya_spreadsheet::Spreadsheet,
) -> Option<(String, ChartExPlot)> {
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
    let title: String = title_xml(
        chart.child("title"),
        "Chart Title",
        super::EX_TITLE_TXPR,
        book,
    );
    let legend_pos: Option<&str> = chart
        .child("legend")
        .map(|legend| match legend.attr("pos") {
            Some("t") => "t",
            Some("b") => "b",
            Some("l") => "l",
            _ => "r",
        });
    let frame = ShellFrame {
        title,
        legend_pos,
        legend_text: chart
            .child("legend")
            .map(legend_text_xml)
            .unwrap_or_default(),
        chart_area: chart_area_xml(root),
    };
    match layout {
        "boxWhisker" => {
            let series: Vec<&Node> = all_series
                .into_iter()
                .filter(|series| series.attr("layoutId") == Some("boxWhisker"))
                .collect();
            box_whisker(&series, &data_for, plot_area, &frame, book)
        }
        "treemap" | "sunburst" => {
            let series = all_series[0];
            let nodes = hierarchy(series, data_for(series)?, book)?;
            let shell = shell_xml(&frame, "", &[]);
            let plot = if layout == "treemap" {
                ChartExPlot::Treemap(nodes)
            } else {
                ChartExPlot::Sunburst(nodes)
            };
            Some((shell, plot))
        }
        "regionMap" => {
            let series = all_series[0];
            let map = region_map(series, data_for(series)?, legend_pos.is_some(), book);
            Some((
                shell_xml(
                    &ShellFrame {
                        legend_pos: None,
                        ..frame
                    },
                    "",
                    &[],
                ),
                ChartExPlot::RegionMap(map),
            ))
        }
        _ => None,
    }
}

/// A classic chart holding `series_xml` as an otherwise bare column chart,
/// with the given title and legend. `hidden_legend` lists the series indices
/// whose legend entries are deleted.
/// What a shell carries around its plot, translated from the chartEx part.
struct ShellFrame<'a> {
    title: String,
    legend_pos: Option<&'a str>,
    /// The legend's `c:txPr`.
    legend_text: String,
    /// The chart area's `c:spPr`.
    chart_area: String,
}

fn shell_xml(frame: &ShellFrame<'_>, plot_xml: &str, hidden_legend: &[usize]) -> String {
    let title: &str = &frame.title;
    let mut out = String::new();
    out.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:roundedCorners val="0"/><c:chart>"#,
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
    if let Some(position) = frame.legend_pos {
        let _ = write!(out, r#"<c:legend><c:legendPos val="{position}"/>"#);
        for index in hidden_legend {
            let _ = write!(
                out,
                r#"<c:legendEntry><c:idx val="{index}"/><c:delete val="1"/></c:legendEntry>"#
            );
        }
        let _ = write!(
            out,
            r#"<c:overlay val="0"/>{}</c:legend>"#,
            frame.legend_text
        );
    }
    let _ = write!(
        out,
        r#"<c:plotVisOnly val="1"/></c:chart>{}</c:chartSpace>"#,
        frame.chart_area
    );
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
    frame: &ShellFrame<'_>,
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
    // Excel prints every label over every box, so they are drawn last.
    let mut labels: Vec<ChartMark> = Vec::new();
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
                // Excel sets each label just right of what it labels: the
                // whisker ends' at their caps, the quartiles' at the box's
                // right edge, the mean's and the points' past their markers.
                let mut printed: Vec<(f64, f64, f64)> = vec![
                    (stats.high, centre + cap, 0.0),
                    (stats.q3, right, 0.0),
                    (stats.median, right, 0.0),
                    (stats.q1, right, 0.0),
                    (stats.low, centre + cap, 0.0),
                ];
                if shown("meanMarker", true) {
                    printed.push((stats.mean, centre, MEAN_MARKER_PT / 2.0));
                }
                printed.extend(
                    points
                        .iter()
                        .map(|value| (*value, centre, POINT_MARKER_PT / 2.0)),
                );
                for (value, x, dx_pt) in printed {
                    labels.push(ChartMark {
                        shape: ChartMarkShape::Label {
                            x,
                            y: value,
                            dx_pt: dx_pt + LABEL_GAP_PT,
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

    marks.extend(labels);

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
        r#"<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="{}"/><c:axPos val="b"/>{}{}<c:crossAx val="2"/></c:catAx>"#,
        u8::from(axes.category_deleted),
        axes.category_title,
        axes.category_tail,
    );
    let _ = write!(
        plot,
        r#"<c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="{}"/><c:axPos val="l"/>{}{}{}<c:crossAx val="1"/></c:valAx>"#,
        u8::from(axes.value_deleted),
        if axes.value_deleted {
            ""
        } else {
            &axes.value_gridlines
        },
        axes.value_title,
        axes.value_tail,
    );
    Some((
        shell_xml(frame, &plot, &hidden),
        ChartExPlot::AxisMarks(marks),
    ))
}

/// The cells of each column of a 2-D `Sheet!$A$1:$C$9` range, leftmost
/// column first, as printed. `None` for any other formula.
fn columns_of(book: &umya_spreadsheet::Spreadsheet, formula: &str) -> Option<Vec<Vec<String>>> {
    let formula = resolve_name(book, formula);
    let (sheet, range) = formula.trim().rsplit_once('!')?;
    let (first, last) = range.split_once(':').unwrap_or((range, range));
    let (c0, r0) = cell_position(first)?;
    let (c1, r1) = cell_position(last)?;
    let mut columns = Vec::new();
    for col in c0.min(c1)..=c0.max(c1) {
        let letters = column_letters(col);
        let one = format!(
            "{sheet}!${letters}${}:${letters}${}",
            r0.min(r1),
            r0.max(r1)
        );
        let cells = referenced_cells(book, &one)?;
        columns.push(
            cells
                .into_iter()
                .map(|cell| cell.map(|cell| cell.formatted).unwrap_or_default())
                .collect(),
        );
    }
    Some(columns)
}

fn column_letters(mut col: u32) -> String {
    let mut letters = Vec::new();
    while col > 0 {
        let rem = ((col - 1) % 26) as u8;
        letters.push((b'A' + rem) as char);
        col = (col - 1) / 26;
    }
    letters.iter().rev().collect()
}

/// The most category levels a hierarchy keeps, outermost first. Each is one
/// level of the [`ChartTreeNode`] tree, which is built and drawn recursively.
const MAX_HIERARCHY_LEVELS: usize = 64;

/// A hierarchical `cx:strDim`'s levels, outermost first, one entry per point.
fn category_levels(dim: &Node, book: &umya_spreadsheet::Spreadsheet) -> Vec<Vec<String>> {
    let cached: Vec<&Node> = dim.children_named("lvl").collect();
    if !cached.is_empty() {
        // The cache lists the leaf level first.
        return cached
            .iter()
            .rev()
            .take(MAX_HIERARCHY_LEVELS)
            .map(|level| cached_level_points(level, String::new(), Node::deep_text))
            .collect();
    }
    let mut levels = dim
        .child("f")
        .and_then(|f| columns_of(book, f.text.trim()))
        .unwrap_or_default();
    levels.truncate(MAX_HIERARCHY_LEVELS);
    levels
}

/// The most one row of a treemap or a sunburst counts for, and one over the
/// least.
const LARGEST_TREE_SIZE: f64 = 1e60;

/// The tree a treemap or sunburst draws, largest node first at every level.
///
/// Each row is a path from the outermost level to its deepest non-blank
/// cell; a blank cell above that takes the value last seen in its column,
/// the way Excel reads a hierarchy laid out with merged-looking blanks.
fn hierarchy(
    series: &Node,
    data: &Node,
    book: &umya_spreadsheet::Spreadsheet,
) -> Option<Vec<ChartTreeNode>> {
    let levels: Vec<Vec<String>> = data
        .children
        .iter()
        .find(|dim| dim.name == "strDim" && dim.attr("type") == Some("cat"))
        .map(|dim| category_levels(dim, book))
        .unwrap_or_default();
    let sizes: Dimension = data
        .children
        .iter()
        .find(|dim| dim.name == "numDim")
        .map(|dim| read_dimension(dim, book))
        .unwrap_or_default();
    let labels = series.child("dataLabels");
    let visibility = labels.and_then(|labels| labels.child("visibility"));
    let flag = |name: &str, default: bool| -> bool {
        labels.is_some()
            && visibility
                .and_then(|v| v.attr(name))
                .map_or(default, |v| v == "1" || v == "true")
    };
    let (show_name, show_value) = (flag("categoryName", true), flag("value", false));

    let rows: usize = sizes
        .points
        .len()
        .max(levels.iter().map(Vec::len).max().unwrap_or(0));
    let mut roots: Vec<ChartTreeNode> = Vec::new();
    let mut last_seen: Vec<String> = vec![String::new(); levels.len()];
    for row in 0..rows {
        // Sizes are added up, squared and divided, so none may be near the
        // largest or the smallest number there is.
        let Some(size) = sizes
            .number(row)
            .filter(|size| *size > 0.0)
            .map(|size| size.clamp(1.0 / LARGEST_TREE_SIZE, LARGEST_TREE_SIZE))
        else {
            continue;
        };
        let cell = |level: usize| -> String {
            levels[level]
                .get(row)
                .map(|text| text.trim().to_string())
                .unwrap_or_default()
        };
        let Some(deepest) = (0..levels.len())
            .rev()
            .find(|level| !cell(*level).is_empty())
        else {
            continue;
        };
        let mut path: Vec<String> = Vec::new();
        for level in 0..=deepest {
            let text = cell(level);
            if text.is_empty() {
                path.push(last_seen[level].clone());
            } else {
                last_seen[level] = text.clone();
                for deeper in last_seen.iter_mut().skip(level + 1) {
                    deeper.clear();
                }
                path.push(text);
            }
        }
        let printed: String = sizes
            .printed(row)
            .map_or_else(|| general(size), str::to_string);
        insert(&mut roots, &path, size, &printed);
    }
    finish(&mut roots, None, show_name, show_value);
    if series.attr("layoutId") == Some("treemap") {
        // Office draws equal branches of a treemap in sheet order; those of a
        // sunburst stay last first.
        roots.sort_by(|a, b| (b.value.total_cmp(&a.value)).then(a.color_index.cmp(&b.color_index)));
        let place = series
            .path(&["layoutPr", "parentLabelLayout"])
            .and_then(|layout| layout.attr("val"));
        for branch in roots
            .iter_mut()
            .filter(|branch| !branch.children.is_empty())
        {
            branch.banner = place == Some("banner");
            if place == Some("none") {
                branch.label.clear();
            }
        }
    }
    (!roots.is_empty()).then_some(roots)
}

/// Add a leaf at `path`, joining the last sibling at each level when it has
/// the same name (a run of rows under one parent).
fn insert(nodes: &mut Vec<ChartTreeNode>, path: &[String], size: f64, printed: &str) {
    let Some((name, rest)) = path.split_first() else {
        return;
    };
    let joins: bool = !rest.is_empty()
        && nodes
            .last()
            .is_some_and(|last| last.name == *name && !last.children.is_empty());
    if !joins {
        nodes.push(ChartTreeNode {
            name: name.clone(),
            label: if rest.is_empty() {
                printed.to_string()
            } else {
                String::new()
            },
            value: 0.0,
            color_index: 0,
            banner: false,
            children: Vec::new(),
        });
    }
    let node = nodes.last_mut().expect("just pushed or joined");
    if rest.is_empty() {
        node.value = size;
    } else {
        insert(&mut node.children, rest, size, printed);
    }
}

/// Sum each parent's size, sort every level largest first, colour every
/// branch by its top-level node and compose the labels.
fn finish(nodes: &mut [ChartTreeNode], color: Option<usize>, show_name: bool, show_value: bool) {
    for (index, node) in nodes.iter_mut().enumerate() {
        // A top-level branch keeps the colour of its place in the sheet,
        // wherever its size puts it.
        node.color_index = color.unwrap_or(index);
        if !node.children.is_empty() {
            finish(&mut node.children, color, show_name, show_value);
            node.value = node.children.iter().map(|child| child.value).sum();
        }
    }
    // Excel sorts a level smallest first, keeping sheet order between equal
    // siblings, and draws that order reversed: largest first, and equal
    // siblings last first.
    nodes.sort_by(|a, b| a.value.total_cmp(&b.value));
    nodes.reverse();
    for node in nodes.iter_mut() {
        if color.is_none() {
            let branch: usize = node.color_index;
            for child in node.children.iter_mut() {
                recolor(child, branch);
            }
        }
        let value_text = if node.children.is_empty() {
            std::mem::take(&mut node.label)
        } else {
            general(node.value)
        };
        let mut parts: Vec<String> = Vec::new();
        if show_name {
            parts.push(node.name.clone());
        }
        // Only a leaf prints its value.
        if show_value && node.children.is_empty() {
            parts.push(value_text);
        }
        node.label = parts.join(", ");
    }
}

fn recolor(node: &mut ChartTreeNode, color: usize) {
    node.color_index = color;
    for child in node.children.iter_mut() {
        recolor(child, color);
    }
}

/// A region map: the regions in the part's cached Bing data, shaded by the
/// values the data names them with.
fn region_map(
    series: &Node,
    data: &Node,
    has_legend: bool,
    book: &umya_spreadsheet::Spreadsheet,
) -> ChartRegionMap {
    let names: Dimension = data
        .children
        .iter()
        .find(|dim| dim.name == "strDim")
        .map(|dim| read_dimension(dim, book))
        .unwrap_or_default();
    let values: Dimension = data
        .children
        .iter()
        .find(|dim| dim.name == "numDim")
        .map(|dim| read_dimension(dim, book))
        .unwrap_or_default();
    let geography = series.path(&["layoutPr", "geography"]);
    let mut map = ChartRegionMap {
        series_name: series.child("tx").and_then(|tx| text_of(tx, book)),
        has_legend,
        attribution: geography
            .and_then(|g| g.attr("attribution"))
            .map(str::to_string),
        ..ChartRegionMap::default()
    };
    let mut lowest: Option<(f64, String)> = None;
    let mut highest: Option<(f64, String)> = None;
    let mut valued: Vec<(String, f64)> = Vec::new();
    for index in 0..names.points.len().max(values.points.len()) {
        let (Some(name), Some(value)) = (names.printed(index), values.number(index)) else {
            continue;
        };
        let printed = values
            .printed(index)
            .map_or_else(|| general(value), str::to_string);
        if lowest.as_ref().is_none_or(|(low, _)| value < *low) {
            lowest = Some((value, printed.clone()));
        }
        if highest.as_ref().is_none_or(|(high, _)| value > *high) {
            highest = Some((value, printed));
        }
        valued.push((name.trim().to_string(), value));
    }
    map.scale_min = lowest;
    map.scale_max = highest;

    let Some(cache) = geography
        .and_then(|g| g.path(&["geoCache", "binary"]))
        .and_then(|binary| decode_geo_cache(&binary.text))
    else {
        return map;
    };
    let Some(cache) = parse_tree(&cache) else {
        return map;
    };
    // Which entity each data row names: its name finds a location, and the
    // location's point finds the entity Excel resolved it to.
    let mut location_of: Vec<(String, (String, String))> = Vec::new();
    let mut entity_at: Vec<((String, String), String)> = Vec::new();
    let mut regions: Vec<(String, String, ChartMapRegion)> = Vec::new();
    let mut copyrights: Vec<String> = Vec::new();
    walk(&cache, &mut |node: &Node| match node.name.as_str() {
        "geoLocationQueryResult" => {
            let query = node.child("geoLocationQuery");
            let name = query.and_then(|q| {
                [
                    "countryRegion",
                    "adminDistrict1",
                    "adminDistrict2",
                    "postalCode",
                ]
                .iter()
                .find_map(|key| q.attr(key))
            });
            let location = node.path(&["geoLocations", "geoLocation"]);
            if let (Some(name), Some(location)) = (name, location) {
                location_of.push((
                    name.to_string(),
                    (
                        location.attr("latitude").unwrap_or_default().to_string(),
                        location.attr("longitude").unwrap_or_default().to_string(),
                    ),
                ));
            }
        }
        "geoDataPointToEntityQueryResult" => {
            let entity = node
                .child("geoDataPointToEntityQuery")
                .and_then(|q| q.attr("entityId"));
            let point = node.child("geoDataPointQuery");
            if let (Some(entity), Some(point)) = (entity, point) {
                entity_at.push((
                    (
                        point.attr("latitude").unwrap_or_default().to_string(),
                        point.attr("longitude").unwrap_or_default().to_string(),
                    ),
                    entity.to_string(),
                ));
            }
        }
        "geoData" => {
            let id = node.attr("entityId").unwrap_or_default().to_string();
            let name = node.attr("entityName").unwrap_or_default().to_string();
            let mut region = ChartMapRegion::default();
            for polygon in node
                .child("geoPolygons")
                .into_iter()
                .flat_map(|p| p.children_named("geoPolygon"))
            {
                if let Some(rings) = polygon.attr("pcaRings") {
                    region.rings.extend(decode_pca_rings(rings));
                }
            }
            if let Some(list) = node.child("copyrights") {
                for copyright in list.children_named("copyright") {
                    let text = copyright.text.trim().to_string();
                    if !text.is_empty() && !copyrights.contains(&text) {
                        copyrights.push(text);
                    }
                }
            }
            if !region.rings.is_empty() && !regions.iter().any(|(known, _, _)| *known == id) {
                regions.push((id, name, region));
            }
        }
        _ => {}
    });
    for (name, value) in &valued {
        let entity: Option<&String> = location_of
            .iter()
            .find(|(query, _)| query.eq_ignore_ascii_case(name))
            .and_then(|(_, point)| {
                entity_at
                    .iter()
                    .find(|(at, _)| at == point)
                    .map(|(_, id)| id)
            });
        let found = regions.iter_mut().find(|(id, entity_name, _)| {
            entity.is_some_and(|entity| entity == id) || entity_name.eq_ignore_ascii_case(name)
        });
        if let Some((_, _, region)) = found {
            region.value = Some(*value);
            region.label = Some(name.clone());
        }
    }
    map.regions = regions.into_iter().map(|(_, _, region)| region).collect();
    map.copyrights = copyrights;
    map
}

fn walk(node: &Node, visit: &mut dyn FnMut(&Node)) {
    visit(node);
    for child in &node.children {
        walk(child, visit);
    }
}

/// The XML a `cx:geoCache/cx:binary` holds: base64 of raw DEFLATE.
fn decode_geo_cache(binary: &str) -> Option<String> {
    let raw = decode_base64(binary)?;
    String::from_utf8(inflate(&raw)?).ok()
}

/// Standard base64, ignoring whitespace.
pub(super) fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for byte in text.bytes() {
        let value: u32 = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        }
        .into();
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// A raw DEFLATE stream (RFC 1951) inflated, or `None` if it is malformed.
/// Output is capped at 64 MiB.
pub(super) fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    const LIMIT: usize = 64 << 20;
    const LENGTH_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LENGTH_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];

    struct Bits<'a> {
        data: &'a [u8],
        pos: usize,
        bit: u32,
    }
    impl Bits<'_> {
        fn take(&mut self, count: u32) -> Option<u32> {
            let mut value = 0u32;
            for i in 0..count {
                let byte = *self.data.get(self.pos)?;
                value |= u32::from((byte >> self.bit) & 1) << i;
                self.bit += 1;
                if self.bit == 8 {
                    self.bit = 0;
                    self.pos += 1;
                }
            }
            Some(value)
        }
    }
    /// Canonical Huffman code: symbol counts per length, symbols by code.
    struct Huffman {
        counts: [u16; 16],
        symbols: Vec<u16>,
    }
    impl Huffman {
        fn new(lengths: &[u8]) -> Huffman {
            let mut counts = [0u16; 16];
            for length in lengths {
                counts[*length as usize] += 1;
            }
            counts[0] = 0;
            let mut offsets = [0u16; 16];
            for len in 1..15 {
                offsets[len + 1] = offsets[len] + counts[len];
            }
            let mut symbols = vec![0u16; lengths.len()];
            for (symbol, length) in lengths.iter().enumerate() {
                if *length != 0 {
                    symbols[offsets[*length as usize] as usize] = symbol as u16;
                    offsets[*length as usize] += 1;
                }
            }
            Huffman { counts, symbols }
        }
        fn decode(&self, bits: &mut Bits<'_>) -> Option<u16> {
            let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
            for len in 1..16 {
                code |= bits.take(1)? as i32;
                let count = i32::from(self.counts[len]);
                if code - count < first {
                    return self.symbols.get((index + code - first) as usize).copied();
                }
                index += count;
                first = (first + count) << 1;
                code <<= 1;
            }
            None
        }
    }

    let mut bits = Bits {
        data,
        pos: 0,
        bit: 0,
    };
    let mut out: Vec<u8> = Vec::new();
    loop {
        // A stream cut off after a sync flush (an empty stored block that is
        // not the final one) ends where its data does: Excel writes some
        // chartEx geography caches so, and zlib inflates them whole
        // (issue #2658).
        if bits.pos >= data.len() && !out.is_empty() {
            break;
        }
        let last = bits.take(1)?;
        match bits.take(2)? {
            0 => {
                if bits.bit != 0 {
                    bits.bit = 0;
                    bits.pos += 1;
                }
                let header = data.get(bits.pos..bits.pos + 4)?;
                let len = usize::from(u16::from_le_bytes([header[0], header[1]]));
                bits.pos += 4;
                out.extend_from_slice(data.get(bits.pos..bits.pos + len)?);
                bits.pos += len;
            }
            kind @ (1 | 2) => {
                let (lit, dist) = if kind == 1 {
                    let mut lengths = [0u8; 288];
                    lengths[..144].fill(8);
                    lengths[144..256].fill(9);
                    lengths[256..280].fill(7);
                    lengths[280..].fill(8);
                    (Huffman::new(&lengths), Huffman::new(&[5u8; 30]))
                } else {
                    let nlen = bits.take(5)? as usize + 257;
                    let ndist = bits.take(5)? as usize + 1;
                    let ncode = bits.take(4)? as usize + 4;
                    let mut code_lengths = [0u8; 19];
                    for slot in ORDER.iter().take(ncode) {
                        code_lengths[*slot] = bits.take(3)? as u8;
                    }
                    let code = Huffman::new(&code_lengths);
                    let mut lengths: Vec<u8> = Vec::with_capacity(nlen + ndist);
                    while lengths.len() < nlen + ndist {
                        let symbol = code.decode(&mut bits)?;
                        let (value, repeat) = match symbol {
                            0..=15 => (symbol as u8, 1),
                            16 => (*lengths.last()?, 3 + bits.take(2)?),
                            17 => (0, 3 + bits.take(3)?),
                            _ => (0, 11 + bits.take(7)?),
                        };
                        for _ in 0..repeat {
                            lengths.push(value);
                        }
                    }
                    if lengths.len() != nlen + ndist {
                        return None;
                    }
                    (
                        Huffman::new(&lengths[..nlen]),
                        Huffman::new(&lengths[nlen..]),
                    )
                };
                loop {
                    let symbol = lit.decode(&mut bits)?;
                    match symbol {
                        0..=255 => out.push(symbol as u8),
                        256 => break,
                        _ => {
                            let i = usize::from(symbol - 257);
                            let length = usize::from(*LENGTH_BASE.get(i)?)
                                + bits.take(u32::from(LENGTH_EXTRA[i]))? as usize;
                            let d = usize::from(dist.decode(&mut bits)?);
                            let distance = usize::from(*DIST_BASE.get(d)?)
                                + bits.take(u32::from(DIST_EXTRA[d]))? as usize;
                            if distance > out.len() {
                                return None;
                            }
                            let start = out.len() - distance;
                            for k in 0..length {
                                out.push(out[start + k]);
                            }
                        }
                    }
                    if out.len() > LIMIT {
                        return None;
                    }
                }
            }
            _ => return None,
        }
        if last == 1 || out.len() > LIMIT {
            break;
        }
    }
    Some(out)
}

/// The rings of a `pcaRings` value, `count,ring[,ring...]`, each ring in Bing
/// Maps' point compression: base-64 digits of zig-zag deltas on a diagonal
/// pairing, at 1e-5 degree. Points are `(longitude, latitude)`.
pub(super) fn decode_pca_rings(value: &str) -> Vec<Vec<(f64, f64)>> {
    const SAFE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";
    let mut parts = value.split(',');
    let _count = parts.next();
    let mut rings = Vec::new();
    for encoded in parts {
        let mut points = Vec::new();
        let (mut x_sum, mut y_sum) = (0i64, 0i64);
        let mut bytes = encoded.bytes();
        'points: loop {
            let mut n: u64 = 0;
            let mut shift: u32 = 0;
            loop {
                let Some(byte) = bytes.next() else {
                    break 'points;
                };
                let Some(digit) = SAFE.iter().position(|c| *c == byte) else {
                    break 'points;
                };
                if shift > 60 {
                    break 'points;
                }
                n |= ((digit as u64) & 31) << shift;
                shift += 5;
                if digit < 32 {
                    break;
                }
            }
            let diagonal: u64 = ((((8 * n + 5) as f64).sqrt() - 1.0) / 2.0) as u64;
            let n = n - diagonal * (diagonal + 1) / 2;
            let (ny, nx) = (n as i64, (diagonal - n) as i64);
            let unzig = |v: i64| (v >> 1) ^ -(v & 1);
            x_sum += unzig(nx);
            y_sum += unzig(ny);
            points.push((x_sum as f64 * 1e-5, y_sum as f64 * 1e-5));
        }
        if points.len() >= 3 {
            rings.push(points);
        }
    }
    rings
}

#[cfg(test)]
#[path = "xlsx_chartex_plots_tests.rs"]
mod tests;
