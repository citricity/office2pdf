//! Shared chart XML parser for DOCX, PPTX and XLSX packages.
//!
//! Parses chart*.xml parts and extracts chart type,
//! title, category labels, and series data into IR `Chart` structs.

use std::collections::HashMap;

use crate::parser::xml_util::OOXML_XML_VERSION;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::chart_style::ChartDefaults;
use super::drawingml::{self, ColorTransform, SchemeColors};
use super::xml_util;
use crate::ir::{
    AxisTickMark, BarBandLayout, Chart, ChartAreaFill, ChartAreaOutline, ChartFillMode,
    ChartGrouping, ChartHost, ChartLine, ChartMarkerStyle, ChartPlotAreaLayout,
    ChartSecondaryValueAxis, ChartSeries, ChartTextStyle, ChartTitleLayout, ChartTitleTurn,
    ChartType, ChartValueAxisRole, Color, DataLabelPosition, DataLabels, LegendPosition,
    MarkerSymbol, ValueAxisSide,
};

/// Mapping from XML chart element tag names to their corresponding `ChartType`.
/// Both 2-D and 3-D variants map to the same logical type.
///
/// The bar family maps to `Column` because that is the orientation ECMA-376
/// gives `ST_BarDir`'s `val` attribute by default, and the one Excel and
/// PowerPoint write for their default clustered chart. `<c:barDir val="bar"/>`
/// overrides it; see [`bar_direction_chart_type`].
const CHART_TAG_TYPES: &[(&[u8], ChartType)] = &[
    (b"barChart", ChartType::Column),
    (b"bar3DChart", ChartType::Column),
    (b"lineChart", ChartType::Line),
    (b"line3DChart", ChartType::Line),
    (b"pieChart", ChartType::Pie),
    (b"pie3DChart", ChartType::Pie),
    (b"doughnutChart", ChartType::Doughnut),
    (b"areaChart", ChartType::Area),
    (b"area3DChart", ChartType::Area),
    (b"scatterChart", ChartType::Scatter),
    (b"stockChart", ChartType::Line),
];

/// Display labels for the plot-area families ECMA-376 defines that no plot
/// implementation covers. They render through the data-table fallback, which
/// prints this label as the chart's kind.
///
/// Dropping them instead made the chart vanish with no diagnostic, taking the
/// whole graphic frame with it (issue #544).
const UNPLOTTED_CHART_LABELS: &[(&[u8], &str)] = &[
    (b"radarChart", crate::ir::RADAR_CHART_LABEL),
    (b"bubbleChart", crate::ir::BUBBLE_CHART_LABEL),
    (b"surfaceChart", "Surface Chart"),
    (b"surface3DChart", "Surface Chart"),
];

/// The settings of a `<c:ofPieChart>` body.
///
/// Gap and size follow Windows Excel, which reads a chart stating no
/// `<c:gapWidth>` as 100 (the schema says 150) and no `<c:secondPieSize>` as
/// 75. A split position Excel could not use falls back to its automatic split.
fn of_pie_settings(plot: &PlotAreaProps) -> crate::ir::ChartOfPie {
    use crate::ir::{ChartOfPieKind, ChartOfPieSplit};
    let percent = |value: &Option<String>, low: f64, high: f64, default: f64| -> f64 {
        value
            .as_deref()
            .and_then(|value| value.trim().trim_end_matches('%').parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .map_or(default, |value| value.clamp(low, high))
    };
    let split_pos: Option<f64> = plot
        .split_pos
        .as_deref()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite());
    let split: ChartOfPieSplit = match (plot.split_type.as_deref(), split_pos) {
        (Some("pos"), Some(position)) if position >= 1.0 => {
            ChartOfPieSplit::Position(position as usize)
        }
        (Some("val"), Some(limit)) => ChartOfPieSplit::Value(limit),
        (Some("percent"), Some(limit)) => ChartOfPieSplit::Percent(limit),
        (Some("cust"), _) => ChartOfPieSplit::Custom(plot.second_pie_points.clone()),
        _ => ChartOfPieSplit::Auto,
    };
    crate::ir::ChartOfPie {
        kind: match plot.of_pie_type.as_deref() {
            Some("bar") => ChartOfPieKind::Bar,
            _ => ChartOfPieKind::Pie,
        },
        split,
        gap_width_percent: percent(&plot.gap_width, 0.0, 500.0, 100.0),
        second_size_percent: percent(&plot.second_pie_size, 5.0, 200.0, 75.0),
        series_lines: plot.series_lines,
    }
}

/// Resolve a plot-area element to the chart type it opens.
///
/// Families with a plot implementation take it; the rest keep their data and
/// a readable label so the fallback can draw them. Anything else whose name
/// ends in `Chart` is a family this list has not caught up with, and is better
/// rendered as a table than dropped.
fn chart_type_for_tag(tag: &[u8]) -> Option<ChartType> {
    if let Some((_, chart_type)) = CHART_TAG_TYPES.iter().find(|(name, _)| *name == tag) {
        return Some(chart_type.clone());
    }
    if let Some((_, label)) = UNPLOTTED_CHART_LABELS.iter().find(|(name, _)| *name == tag) {
        return Some(ChartType::Other(label.to_string()));
    }
    // The suffix is enough on its own: the part's own `chartSpace` and `chart`
    // elements differ in case or ending, and every element that does carry it
    // is a plot-area family.
    let name: &str = std::str::from_utf8(tag).ok()?;
    name.ends_with("Chart")
        .then(|| ChartType::Other(generic_chart_label(name)))
}

/// Turn an unknown `fooBarChart` element name into `Foo Bar Chart`.
fn generic_chart_label(element: &str) -> String {
    let mut label = String::new();
    for (index, character) in element.char_indices() {
        if index > 0 && character.is_ascii_uppercase() {
            label.push(' ');
        }
        if index == 0 {
            label.extend(character.to_uppercase());
        } else {
            label.push(character);
        }
    }
    label
}

/// Resolve a `<c:legendPos>` value to the edge the legend sits on.
fn legend_position_for(value: &str) -> LegendPosition {
    match value {
        "b" => LegendPosition::Bottom,
        "l" => LegendPosition::Left,
        "t" => LegendPosition::Top,
        "tr" => LegendPosition::TopRight,
        _ => LegendPosition::Right,
    }
}

/// Say where a group of a family other than the chart's is drawn, when not at
/// its own numbers: its lines stack on one another by its own grouping, and on
/// the axes of a 100% stacked chart one counts as a hundred percent.
fn place_laid_over_group(group: &mut [ChartSeries], stack: ChartGrouping, chart: ChartGrouping) {
    let lines: bool = (group.iter()).all(|entry| entry.plot_type == Some(ChartType::Line));
    // Stacked areas would hide one another.
    let stack: ChartGrouping = if lines || group.len() == 1 {
        stack
    } else {
        ChartGrouping::Clustered
    };
    let one: f64 = match chart {
        ChartGrouping::PercentStacked => 100.0,
        _ => 1.0,
    };
    if stack == ChartGrouping::Clustered && one == 1.0 {
        return;
    }
    let points: usize = (group.iter().map(|entry| entry.values.len()).max()).unwrap_or(0);
    let shares: bool = stack == ChartGrouping::PercentStacked;
    for entry in group.iter_mut() {
        entry.drawn = Some(crate::ir::ChartDrawnValues {
            bases: Vec::new(),
            values: vec![f64::NAN; entry.values.len()],
            units: vec![one; entry.values.len()],
            shares,
        });
    }
    for index in 0..points {
        let whole: f64 = (group.iter())
            .filter_map(|entry| entry.value_at_point(index))
            .map(f64::abs)
            .sum();
        let unit: f64 = match shares {
            true if whole > 0.0 => one / whole,
            true => 0.0,
            false => one,
        };
        let mut sum: f64 = 0.0;
        for entry in group.iter_mut() {
            let Some(value) = entry.value_at_point(index) else {
                continue;
            };
            if stack == ChartGrouping::Clustered {
                sum = 0.0;
            }
            sum += value;
            if let Some(drawn) = &mut entry.drawn {
                drawn.values[index] = sum * unit;
                drawn.units[index] = unit;
            }
        }
    }
}

/// How bars share their band, with the defaults for what is not stated.
fn bar_layout((gap_width_percent, overlap_percent): (Option<f64>, Option<f64>)) -> BarBandLayout {
    let default_band_layout: BarBandLayout = BarBandLayout::default();
    BarBandLayout {
        gap_width_percent: gap_width_percent.unwrap_or(default_band_layout.gap_width_percent),
        overlap_percent: overlap_percent.unwrap_or(default_band_layout.overlap_percent),
    }
}

/// Put what a value axis of a 100% stacked chart states in percent, which its
/// renderers lay the axis out in; the file counts a whole as one.
fn state_in_percent(axis: &mut Axis) {
    for stated in [
        &mut axis.min,
        &mut axis.max,
        &mut axis.major_unit,
        &mut axis.minor_unit,
    ] {
        *stated = stated.map(|value| value * 100.0);
    }
}

/// Resolve a `<c:grouping>` value to the way a category's series combine.
///
/// Line and area charts spell their unstacked form `standard` where the bar
/// family spells it `clustered`; both mean one mark per series.
fn chart_grouping_for(value: &str) -> ChartGrouping {
    match value {
        "stacked" => ChartGrouping::Stacked,
        "percentStacked" => ChartGrouping::PercentStacked,
        _ => ChartGrouping::Clustered,
    }
}

/// Resolve a `<c:barDir>` value to the chart orientation it selects.
///
/// `<c:barDir>` is exclusive to the bar family, so `None` — either an absent
/// element or a non-bar chart — leaves the tag's own mapping in place.
fn bar_direction_chart_type(direction: Option<&str>) -> Option<ChartType> {
    match direction? {
        "bar" => Some(ChartType::Bar),
        "col" => Some(ChartType::Column),
        _ => None,
    }
}

/// Parse a chart XML file (e.g., `word/charts/chart1.xml`) into a `Chart` IR.
pub(crate) fn parse_chart_xml(xml: &str, scheme: &SchemeColors<'_>) -> Option<Chart> {
    parse_chart_xml_with_defaults(xml, scheme, ChartDefaults::default())
}

pub(super) fn parse_chart_xml_with_defaults(
    xml: &str,
    scheme: &SchemeColors<'_>,
    defaults: ChartDefaults,
) -> Option<Chart> {
    let xml: &str = &super::chart_sparse::close_up_sparse_caches(xml);
    let mut reader = Reader::from_str(xml);
    let stroke_defaults = defaults.stroke;
    // PowerPoint uses classic style 2 when the chart omits c:style.
    let mut style = Some(2);
    let mut chart_type = None;
    let mut hole_size_percent: Option<u32> = None;
    let mut of_pie: Option<crate::ir::ChartOfPie> = None;
    let mut bubbles = crate::ir::ChartBubbles::default();
    let mut first_slice_angle_deg: Option<u32> = None;
    let mut title = None;
    let mut categories: Vec<String> = Vec::new();
    let mut series: Vec<ChartSeries> = Vec::new();
    let mut grouping: Option<ChartGrouping> = None;
    let mut gap_width_percent: Option<f64> = None;
    let mut overlap_percent: Option<f64> = None;
    let mut joins: Vec<crate::ir::ChartJoins> = Vec::new();
    let mut stack_lines: Option<ChartLine> = None;
    let mut stock: bool = false;
    let mut legend_position: Option<LegendPosition> = None;
    // `<c:legend>` presence, not its position: a chart that declares no legend
    // still gets a default position, so the position alone cannot say whether
    // one was asked for (issue #762).
    let mut has_legend: bool = false;
    let mut legend_deleted_entries: Vec<usize> = Vec::new();
    let mut auto_title_deleted: bool = false;
    // `<c:title>` present but naming no text of its own. Office supplies the
    // string for one of those, so the element's absence and its emptiness are
    // different states and `title` alone cannot tell them apart (issue #1146).
    let mut has_automatic_title: bool = false;
    // Every axis the plot area declares, in document order. A combo plot area
    // may carry two of each — one pair per axis group — and which family reads
    // against which is settled by `<c:axId>` reference once the whole plot
    // area has been read (issue #1374).
    let mut category_axes: Vec<Axis> = Vec::new();
    // How the category cells print, from their cache; the category axis
    // prints through it when it states no format of its own.
    let mut category_cache_format: Option<CategoryFormat> = None;
    let mut value_axes: Vec<Axis> = Vec::new();
    let mut series_axis: Option<Axis> = None;
    let mut bar_groups: Vec<crate::ir::ChartBarGroup> = Vec::new();
    // The series each family declared, with the `<c:axId>` pair it names.
    let mut plain_cells: Vec<bool> = Vec::new();
    let mut family_stacks: Vec<(std::ops::Range<usize>, ChartGrouping)> = Vec::new();
    let mut family_axis_ids: Vec<(std::ops::Range<usize>, Vec<String>)> = Vec::new();
    // The series range of the family whose first series named the categories.
    let mut categories_family: Option<std::ops::Range<usize>> = None;
    // `c:chartSpace/c:spPr` is a *sibling* of `c:chart`, and the schema puts it
    // after it. This loop is flat over every Start event, so without that
    // marker a `c:spPr` belonging to `c:plotArea` would be read as the chart
    // area's own (#637).
    let mut chart_element_ended: bool = false;
    let mut chart_area_fill: ChartAreaFill = ChartAreaFill::Unspecified;
    let mut chart_area_outline: ChartAreaOutline = ChartAreaOutline::Default;
    // `c:chartSpace/c:txPr` is a sibling of `c:chart` for the same reason
    // `c:spPr` is, so it needs the same marker: an axis carries a `c:txPr` of
    // its own inside `c:plotArea`, and a flat loop would read that one (#668).
    let mut text_font_family: Option<String> = None;
    let mut typefaces = crate::ir::ChartTypefaces::default();
    let mut text_style: ChartTextStyle = ChartTextStyle::default();
    // The title's own `c:tx/c:rich` run properties over its `c:txPr` govern the
    // title alone, the rich text winning where both speak (issue #1424); the
    // chart space's `c:txPr` governs everything else and is a poor stand-in
    // for it (issue #1215).
    let mut title_text_style: ChartTextStyle = ChartTextStyle::default();
    let mut title_layout: Option<ChartTitleLayout> = None;
    let mut title_overlay: bool = false;
    let mut rounded_corners: Option<bool> = None;
    let mut view = StatedView::default();
    let mut view_3d: Option<crate::ir::ChartView3d> = None;
    let mut pie_view: Option<crate::ir::ChartPieView> = None;
    let mut title_paragraph_starts: Vec<usize> = Vec::new();
    let mut title_runs: Vec<crate::ir::ChartRichRun> = Vec::new();
    let mut legend_origin: Option<(f64, f64)> = None;
    let mut legend_size: Option<(f64, f64)> = None;
    let mut legend_overlay: bool = false;
    let mut plot_area_fill: ChartAreaFill = ChartAreaFill::Unspecified;
    let mut plot_area_outline: ChartAreaOutline = ChartAreaOutline::Default;
    // A legend can override the chart space's run properties independently of
    // its position and visibility (issue #1236).
    let mut legend_text_style: ChartTextStyle = ChartTextStyle::default();
    // `c:layout` is written by the title, the legend and every data-label group
    // as well, so the plot area's own is told from theirs by where it sits. The
    // elements that carry the others consume their own subtrees before this
    // loop sees them, but the marker keeps that from being an assumption (#1182).
    let mut in_plot_area: bool = false;
    let mut plot_area_layout: Option<ChartPlotAreaLayout> = None;
    let mut data_table: Option<crate::ir::ChartDataTable> = None;
    // `<c:varyColors val="1"/>` on a bar or column family.
    let mut bar_vary_colors: bool = false;
    // `<c:pivotSource>`: the chart is a PivotChart.
    let mut pivot_source: bool = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == b"style" => {
                style = xml_util::get_attr_i64(&e, b"val");
            }
            Ok(Event::Start(e) | Event::Empty(e))
                if e.local_name().as_ref() == b"roundedCorners" =>
            {
                rounded_corners = Some(ct_boolean(&e));
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"view3D" => {
                view = parse_view_3d(&mut reader);
            }
            Ok(Event::Start(ref e)) => {
                let local = e.local_name();
                let tag: &[u8] = local.as_ref();
                if tag == b"pivotSource" {
                    pivot_source = true;
                }
                if tag == b"spPr" && chart_element_ended {
                    (chart_area_fill, chart_area_outline) =
                        parse_chart_area_properties(&mut reader, scheme);
                } else if tag == b"spPr" && in_plot_area {
                    // The families and axes consume their own `c:spPr`, so
                    // one met here is the plot area's.
                    (plot_area_fill, plot_area_outline) =
                        parse_chart_area_properties(&mut reader, scheme);
                } else if tag == b"txPr" && chart_element_ended {
                    let (family, style, _) = parse_chart_text_properties(&mut reader, scheme);
                    text_font_family = family;
                    text_style = style;
                } else if tag == b"plotArea" {
                    in_plot_area = true;
                } else if tag == b"layout" && in_plot_area && plot_area_layout.is_none() {
                    plot_area_layout = parse_plot_area_layout(&mut reader);
                } else if tag == b"dTable" && in_plot_area {
                    let (table, typeface) = parse_data_table(&mut reader, scheme);
                    data_table = Some(table);
                    typefaces.data_table = typeface;
                } else if tag == b"legend" {
                    // Declared, unless the element switches itself off.
                    let legend: ParsedLegend = parse_legend(&mut reader, scheme);
                    has_legend = !legend.deleted;
                    legend_deleted_entries = legend.deleted_entries;
                    legend_position = legend_position.or(legend.position);
                    legend_text_style = legend.style;
                    typefaces.legend = legend.typeface;
                    legend_origin = legend.origin;
                    legend_size = legend.size;
                    legend_overlay = legend.overlay;
                } else if tag == b"title" && title.is_none() {
                    let parsed: ParsedChartTitle = parse_chart_title(&mut reader, scheme);
                    title = parsed.text;
                    has_automatic_title = !parsed.names_own_text;
                    title_text_style = parsed.style;
                    typefaces.title = parsed.typeface;
                    title_layout = parsed.layout;
                    title_overlay = parsed.overlay;
                    title_paragraph_starts = parsed.paragraph_starts;
                    title_runs = parsed.runs;
                } else if tag == b"catAx" {
                    category_axes.push(parse_axis(&mut reader, b"catAx", scheme));
                } else if tag == b"dateAx" {
                    // A date axis is a category axis whose labels are date
                    // serials; Excel prints them through the axis' number
                    // format. Left unread, its title and format were lost and
                    // the serials printed raw.
                    category_axes.push(parse_axis(&mut reader, b"dateAx", scheme));
                } else if tag == b"valAx" {
                    value_axes.push(parse_axis(&mut reader, b"valAx", scheme));
                } else if tag == b"serAx" {
                    // A 3-D chart's depth axis. Consumed whole, or its title
                    // would be read as the chart's own.
                    series_axis = Some(parse_axis(&mut reader, b"serAx", scheme));
                } else if let Some(ct) = chart_type_for_tag(tag) {
                    let mut plot = PlotAreaProps {
                        // Only the classic multicolor styles share this accent cycle.
                        classic_pie: tag == b"pieChart"
                            && !defaults.has_related_style
                            && matches!(style, Some(2 | 10 | 18 | 26 | 34 | 42)),
                        ..Default::default()
                    };
                    if tag == b"pie3DChart" {
                        pie_view = Some(view.of_pie());
                    }
                    let three_d: bool =
                        matches!(tag, b"bar3DChart" | b"line3DChart" | b"area3DChart");
                    let family_first_series: usize = series.len();
                    let had_categories: bool = !categories.is_empty();
                    parse_chart_series(
                        &mut reader,
                        tag,
                        &mut categories,
                        &mut series,
                        &mut plot,
                        scheme,
                    );
                    if !had_categories && !categories.is_empty() {
                        categories_family = Some(family_first_series..series.len());
                    }
                    family_axis_ids
                        .push((family_first_series..series.len(), plot.axis_ids.clone()));
                    category_cache_format = category_cache_format.or(plot.category_format.take());
                    plain_cells.append(&mut plot.plain_cells);
                    if let Some(stack) = plot.grouping.as_deref().map(chart_grouping_for) {
                        family_stacks.push((family_first_series..series.len(), stack));
                    }
                    let family: ChartType = match ct {
                        // `<c:ofPieChart>` draws as a pie with a second plot
                        // beside it, which its body describes.
                        ChartType::Other(_) if tag == b"ofPieChart" => {
                            of_pie = Some(of_pie_settings(&plot));
                            ChartType::Pie
                        }
                        other => {
                            bar_direction_chart_type(plot.bar_direction.as_deref()).unwrap_or(other)
                        }
                    };
                    if tag == b"bubbleChart" {
                        bubbles = plot.bubbles;
                    }
                    if three_d {
                        view_3d = Some(view.of_axes(tag, &plot));
                    }
                    // Which family drew which series, so a combo plot area's
                    // line does not draw as a column and vice versa. Normalised
                    // against the chart's own family once it is settled, below
                    // (issue #1067).
                    // dataPointLine is for 2-D line/scatter and unfilled radar.
                    // line3DChart and filled radar normalize to the same IR
                    // families but use different chart-style entries.
                    let uses_line_defaults = matches!(tag, b"lineChart" | b"scatterChart")
                        || (tag == b"radarChart" && plot.radar_style.as_deref() != Some("filled"));
                    for entry in &mut series[family_first_series..] {
                        entry.plot_type = Some(family.clone());
                        if uses_line_defaults {
                            let geometry = &mut entry.line_geometry;
                            geometry.cap = geometry.cap.or(stroke_defaults.cap);
                            if geometry.join.is_none() {
                                geometry.join = stroke_defaults.join;
                                geometry.miter_limit = stroke_defaults.miter_limit;
                            }
                        }
                    }
                    // The bar family governs the chart: the value scale and the
                    // category bands are the ones its columns are drawn to, and
                    // the other families lay over them. Without this a
                    // `<c:lineChart>` following a `<c:barChart>` took the type
                    // and the grouping with it, and the columns vanished
                    // (issue #1067).
                    //
                    // A scatter family yields to any family already governing,
                    // for the same reason at the other end: `<c:scatterChart>`
                    // carries no `<c:cat>` — each point states its own x — so it
                    // never declares the category bands the family beside it
                    // did. Letting the `<c:scatterChart>` that follows the
                    // `<c:lineChart>` in `Monthly college budget1.xlsx` take the
                    // type dropped the whole chart to the data-table fallback,
                    // which no scatter plot exists to spare it (issue #1123).
                    if matches!(family, ChartType::Bar | ChartType::Column)
                        && plot.vary_colors == Some(true)
                    {
                        bar_vary_colors = true;
                    }
                    // A line family laid over an area family is drawn over
                    // the areas, which keep the plot (issue #2680).
                    let yields_to_governing_family: bool = (chart_type.is_some()
                        && matches!(family, ChartType::Scatter))
                        || (matches!(chart_type, Some(ChartType::Area))
                            && matches!(family, ChartType::Line));
                    if !matches!(chart_type, Some(ChartType::Bar | ChartType::Column))
                        && !yields_to_governing_family
                    {
                        chart_type = Some(family);
                        grouping = plot.grouping.as_deref().map(chart_grouping_for);
                        // Only the doughnut family writes it.
                        if matches!(chart_type, Some(ChartType::Doughnut)) {
                            hole_size_percent =
                                plot.hole_size.as_deref().and_then(|v| v.parse().ok());
                        }
                        // Both circular families write it; no other family
                        // declares the element at all.
                        if matches!(chart_type, Some(ChartType::Pie | ChartType::Doughnut)) {
                            first_slice_angle_deg = plot
                                .first_slice_ang
                                .as_deref()
                                .and_then(first_slice_angle_degrees);
                        }
                    }
                    // A combo plot area holds one element per chart family and
                    // only the bar family carries these two, so the family that
                    // declared them keeps them however many follow it.
                    // `<c:ofPieChart>` writes its own `<c:gapWidth>`, which
                    // spaces its two plots rather than any bars.
                    let (gap_width, overlap) = match tag {
                        b"ofPieChart" => (None, None),
                        // `<c:bar3DChart>` has no `<c:overlap>`: its stacks
                        // stand on one another by their grouping alone.
                        b"bar3DChart"
                            if matches!(
                                plot.grouping.as_deref(),
                                Some("stacked" | "percentStacked")
                            ) =>
                        {
                            (plot.bar_band_layout().0, Some(100.0))
                        }
                        _ => plot.bar_band_layout(),
                    };
                    if plot.high_low_lines.is_some()
                        || plot.drop_lines.is_some()
                        || plot.up_down_bars.is_some()
                    {
                        joins.push(crate::ir::ChartJoins {
                            series: family_first_series..series.len(),
                            high_low_lines: plot.high_low_lines,
                            drop_lines: plot.drop_lines,
                            up_down_bars: plot.up_down_bars,
                        });
                    }
                    stock |= tag == b"stockChart";
                    if tag == b"barChart" {
                        bar_groups.push(crate::ir::ChartBarGroup {
                            series: family_first_series..series.len(),
                            grouping: (plot.grouping.as_deref())
                                .map(chart_grouping_for)
                                .unwrap_or_default(),
                            layout: bar_layout((gap_width, overlap)),
                        });
                        stack_lines = stack_lines.or(plot.stack_lines);
                    }
                    gap_width_percent = gap_width_percent.or(gap_width);
                    overlap_percent = overlap_percent.or(overlap);
                }
            }
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"legend" => {
                has_legend = true;
            }
            // `<c:title/>` with no children names no text either, which is the
            // whole condition for an automatic title.
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"title" && title.is_none() => {
                has_automatic_title = true;
            }
            // `CT_Boolean`, so always self-closing; an earlier arm already
            // owns every `Start` event in this loop.
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"autoTitleDeleted" => {
                auto_title_deleted = ct_boolean(e);
            }
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"legendPos" => {
                legend_position = xml_util::get_attr_str(e, b"val")
                    .as_deref()
                    .map(legend_position_for);
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"plotArea" => {
                in_plot_area = false;
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"chart" => {
                chart_element_ended = true;
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    let chart_type = chart_type?;
    // Excel varies the colours by point only while the chart plots a single
    // series; with two or more the setting has no effect.
    // An empty PivotChart prints Excel's placeholder; see
    // `Chart::pivot_placeholder_title`.
    let pivot_placeholder_title: Option<String> =
        (pivot_source && series.is_empty()).then(String::new);
    let vary_colors: bool = bar_vary_colors
        && series.len() == 1
        && matches!(chart_type, ChartType::Bar | ChartType::Column);
    // `plot_type` records the family only where it differs from the chart's,
    // so a single-family chart carries none of it and hand-built IR reads the
    // same as parsed IR (issue #1067).
    for entry in &mut series {
        if entry.plot_type.as_ref() == Some(&chart_type) {
            entry.plot_type = None;
        }
    }

    // A scatter or bubble plot has two value axes and no category axis: the
    // horizontal one (`axPos` `b` or `t`, else the first the family names)
    // is its X axis, and stands in the category axis' place so its title
    // and number format reach the X tick labels.
    let is_xy: bool = matches!(chart_type, ChartType::Scatter)
        || matches!(&chart_type, ChartType::Other(label) if label == crate::ir::BUBBLE_CHART_LABEL);
    if is_xy && category_axes.is_empty() && value_axes.len() >= 2 {
        let first_named: Option<&String> = family_axis_ids.first().and_then(|(_, ids)| ids.first());
        let x_index: usize = value_axes
            .iter()
            .position(|axis| matches!(axis.position.as_deref(), Some("b" | "t")))
            .or_else(|| {
                first_named.and_then(|id| {
                    value_axes
                        .iter()
                        .position(|axis| axis.id.as_ref() == Some(id))
                })
            })
            .unwrap_or(0);
        category_axes.push(value_axes.remove(x_index));
        // A second family brings its own X axis along with its Y axis, and
        // reads its values against the latter.
        if value_axes.len() >= 2
            && value_axes
                .iter()
                .any(|axis| matches!(axis.position.as_deref(), Some("l" | "r")))
        {
            value_axes.retain(|axis| !matches!(axis.position.as_deref(), Some("b" | "t")));
        }
    }

    // A scatter family naming two value axes and no category axis, beside a
    // category family, plots on an axis pair of its own (issue #2680).
    let xy_family: Option<(std::ops::Range<usize>, Axis, Axis)> = if is_xy {
        None
    } else {
        take_xy_family(&category_axes, &mut value_axes, &mut family_axis_ids)
    };
    // The scatter's X values are no categories of the family beside it.
    if let Some((range, _, _)) = &xy_family
        && categories_family.as_ref() == Some(range)
    {
        categories.clear();
        category_cache_format = None;
    }

    let AxisGroups {
        category_axis,
        value_axis,
        secondary_value_axis,
    } = resolve_axis_groups(category_axes, value_axes, &family_axis_ids, &mut series);

    // Charts may omit <c:cat> entirely; Excel then labels the category axis
    // 1..N (the point count of the longest series).
    if categories.is_empty() {
        let point_count: usize = series
            .iter()
            .enumerate()
            .filter(|(index, _)| {
                !xy_family
                    .as_ref()
                    .is_some_and(|(range, _, _)| range.contains(index))
            })
            .map(|(_, s)| s.values.len())
            .max()
            .unwrap_or(0);
        categories = (1..=point_count).map(|i| i.to_string()).collect();
    }

    // A date axis spreads its points over time, one slot per base unit. Names
    // held as texts are no dates, whatever numbers they look like.
    let of_texts: bool = category_cache_format == Some(CategoryFormat::Texts);
    let category_cache_format: Option<String> = match category_cache_format {
        Some(CategoryFormat::Code(code)) => Some(code),
        _ => None,
    };
    let date_axis: Option<crate::ir::ChartDateAxis> =
        (category_axis.is_date && !is_xy && !of_texts)
            .then(|| {
                super::chart_date_axis::spread_over_time(
                    super::chart_date_axis::DateAxisSpec {
                        base: category_axis.base_time_unit,
                        major_unit: category_axis.major_unit,
                        major_time_unit: category_axis.major_time_unit,
                        min: category_axis.min,
                        max: category_axis.max,
                    },
                    &mut categories,
                    &mut series,
                )
            })
            .flatten();

    let governing: ChartGrouping = grouping.unwrap_or_default();
    for (range, stack) in family_stacks {
        if let Some(group) = series.get_mut(range)
            && group.iter().all(|entry| {
                matches!(
                    entry.plot_type,
                    Some(ChartType::Line | ChartType::Area | ChartType::Bar | ChartType::Column)
                )
            })
        {
            place_laid_over_group(group, stack, governing);
        }
    }
    let (mut category_axis, mut value_axis) = (category_axis, value_axis);
    let mut secondary_value_axis: Option<Axis> = secondary_value_axis;
    if governing == ChartGrouping::PercentStacked {
        state_in_percent(&mut value_axis);
        secondary_value_axis.iter_mut().for_each(state_in_percent);
        if let crate::ir::ChartAxisCrossing::At(value) = &mut category_axis.crossing {
            *value *= 100.0;
        }
    }

    // A label position the part left out is settled by the grouping, which is
    // only known once the whole plot has been read: a clustered bar puts its
    // labels beyond the bar's end, a stacked one centres them because an
    // outside label would land on the segment above (ECMA-376 §21.2.2.49).
    let grouping: ChartGrouping = grouping.unwrap_or_default();
    if matches!(grouping, ChartGrouping::Clustered) {
        for entry in &mut series {
            if !entry.data_labels.position_stated {
                entry.data_labels.position = DataLabelPosition::OutsideEnd;
            }
        }
    }

    for index in legend_deleted_entries {
        let count: usize = series.len();
        if let Some(entry) = series.get_mut(index) {
            entry.legend_hidden = true;
        } else if let Some(trend) = series
            .iter_mut()
            .flat_map(|entry| &mut entry.trendlines)
            .nth(index - count)
        {
            trend.legend_hidden = true;
        }
    }

    // Taken out only now: a deleted legend entry counts the scatter's series
    // in document order.
    let xy_group: Option<crate::ir::ChartXyGroup> = xy_family.map(|(range, x_axis, y_axis)| {
        let range = range.start.min(series.len())..range.end.min(series.len());
        // The groups after it move up.
        joins.retain(|group| group.series.start != range.start);
        for series in (joins.iter_mut().map(|group| &mut group.series))
            .chain(bar_groups.iter_mut().map(|group| &mut group.series))
        {
            if series.start >= range.end {
                series.start -= range.len();
                series.end -= range.len();
            }
        }
        plain_cells.drain(range.start..range.end.min(plain_cells.len()));
        crate::ir::ChartXyGroup {
            at: range.start,
            series: series.drain(range).collect(),
            x_axis: xy_axis(x_axis),
            y_axis: xy_axis(y_axis),
        }
    });

    // Classic chart styles 41 to 48 are the dark ones: a chart stating no
    // chart-area fill of its own prints on `dk1` (black on Windows Excel).
    if chart_area_fill == ChartAreaFill::Unspecified && matches!(style, Some(41..=48)) {
        chart_area_fill = ChartAreaFill::Solid(
            drawingml::resolve_scheme_color(scheme, "dk1").unwrap_or(Color::new(0, 0, 0)),
        );
    }

    let value_axis_number_format: Option<String> = resolved_value_axis_number_format(
        grouping,
        &value_axis,
        series.first(),
        &series,
        &plain_cells,
        ChartValueAxisRole::Primary,
    );
    let secondary_number_format: Option<String> = secondary_value_axis.as_ref().and_then(|axis| {
        resolved_value_axis_number_format(
            grouping,
            axis,
            None,
            &series,
            &plain_cells,
            ChartValueAxisRole::Secondary,
        )
    });
    let mut chart = Chart {
        chart_type,
        hole_size_percent,
        first_slice_angle_deg,
        title,
        categories,
        series,
        grouping,
        legend_position: legend_position.unwrap_or_default(),
        has_legend,
        auto_title_deleted,
        has_automatic_title,
        title_layout,
        plot_area_layout,
        // The chart part names the drawing its user shapes live in through a
        // relationship, which only the package that holds it can resolve — as
        // with the theme above, the loader fills these in (issue #1186).
        user_shapes: Vec::new(),
        ex_plot: None,
        data_table,
        axis_title_styles: crate::ir::ChartAxisTitleStyles {
            category: category_axis.title_style,
            value: value_axis.title_style,
        },
        category_axis_label_rotation_deg: category_axis.label_rotation_deg,
        vary_colors,
        pivot_placeholder_title,
        of_pie,
        category_axis_title: category_axis.title,
        value_axis_title: value_axis.title,
        category_axis_major_tick_mark: category_axis.major_tick_mark,
        value_axis_major_tick_mark: value_axis.major_tick_mark,
        category_axis_line: category_axis.line,
        value_axis_line: value_axis.line,
        value_axis_major_unit: value_axis.major_unit,
        value_axis_min: value_axis.min,
        value_axis_max: value_axis.max,
        // Office hangs the gridlines off whichever axis they run across; the
        // value axis carries the horizontal set our renderer draws.
        // An absent element draws no gridlines. A present but unstyled
        // element keeps its automatic stroke rather than borrowing another
        // axis' styling (issue #1271).
        major_gridline_line: value_axis
            .gridline
            .or(category_axis.gridline)
            .unwrap_or(ChartLine::Suppressed),
        category_axis_deleted: category_axis.deleted,
        value_axis_deleted: value_axis.deleted,
        bar_band_layout: bar_layout((gap_width_percent, overlap_percent)),
        // The chart part names no theme of its own; the package that holds it
        // does. Whoever loaded this XML fills these in, since only they know
        // which theme part applies.
        theme_accent_colors: Vec::new(),
        chart_area_fill,
        chart_area_outline,
        // As with the theme, the chart part does not know which application's
        // package holds it; the loader sets this (issue #823).
        host: ChartHost::default(),
        // A `+mn-lt` token stays as written for the same reason: resolving it
        // needs the package theme, which only the loader has.
        text_font_family,
        text_style,
        title_text_style,
        legend_text_style,
        category_axis_text_font_family: category_axis.font_family,
        value_axis_text_font_family: value_axis.font_family,
        category_axis_text_style: category_axis.text_style,
        value_axis_text_style: value_axis.text_style,
        // Nor does a date axis' format change them.
        category_axis_number_format: (category_axis.number_format)
            .filter(|_| !(of_texts && category_axis.is_date))
            .or(category_cache_format),
        date_axis,
        value_axis_number_format,
        axis_details: {
            let series_axis: Option<Axis> = series_axis.filter(|axis| !axis.deleted);
            let series_axis_drawn: bool = series_axis.is_some();
            crate::ir::ChartAxisDetails {
                typefaces: crate::ir::ChartTypefaces {
                    category_title: category_axis.title_typeface,
                    value_title: value_axis.title_typeface,
                    secondary_value_title: secondary_value_axis
                        .as_ref()
                        .and_then(|axis| axis.title_typeface.clone()),
                    ..typefaces
                },
                pose: crate::ir::ChartAxisPose {
                    category_crossing: category_axis.crossing,
                    value_crossing: value_axis.crossing,
                    category_reversed: category_axis.reversed,
                    value_reversed: value_axis.reversed,
                    secondary_value_reversed: secondary_value_axis
                        .as_ref()
                        .is_some_and(|axis| axis.reversed),
                    category_labels_high: category_axis.tick_label_position.as_deref()
                        == Some("high"),
                    value_labels_high: value_axis.tick_label_position.as_deref() == Some("high"),
                    category_minor_gridline: category_axis.minor_gridline,
                    value_minor_gridline: value_axis.minor_gridline,
                    category_minor_tick_mark: category_axis.minor_tick_mark,
                    value_minor_tick_mark: value_axis.minor_tick_mark,
                    category_minor_unit: category_axis.minor_unit,
                    value_minor_unit: value_axis.minor_unit,
                },
                value_title_turn: value_axis.title_turn,
                category_title_turn: category_axis.title_turn,
                series_axis_title_style: series_axis
                    .as_ref()
                    .map(|axis| axis.title_style)
                    .unwrap_or_default(),
                series_axis_title_turn: series_axis
                    .as_ref()
                    .map(|axis| axis.title_turn)
                    .unwrap_or_default(),
                series_axis_title: series_axis.and_then(|axis| axis.title),
                xy_group,
                category_axis_on_top: category_axis.position.as_deref() == Some("t"),
                category_points_on_ticks: value_axis.cross_between.as_deref() == Some("midCat"),
                value_labels_hidden: value_axis.tick_label_position.as_deref() == Some("none"),
                whole_names: false,
                secondary_value_labels_hidden: secondary_value_axis
                    .as_ref()
                    .is_some_and(|axis| axis.tick_label_position.as_deref() == Some("none")),
                category_labels_hidden: category_axis.tick_label_position.as_deref()
                    == Some("none"),
                category_labels_at_edge: labels_keep_to_edge(
                    category_axis.tick_label_position.as_deref(),
                ),
                value_labels_at_edge: labels_keep_to_edge(
                    value_axis.tick_label_position.as_deref(),
                ),
                title_overlay,
                title_paragraph_starts,
                title_runs,
                windows_worksheet: false,
                flow_size: None,
                on_slide: false,
                ex_label_pt: None,
                ex_line_pt: None,
                radar_filled: false,
                unkerned: false,
                category_levels: Vec::new(),
                absent_is_true: false,
                pie_view,
                view_3d: view_3d.map(|view| crate::ir::ChartView3d {
                    series_axis: series_axis_drawn,
                    ..view
                }),
                joins,
                bar_groups: if bar_groups.len() > 1 {
                    bar_groups
                } else {
                    Vec::new()
                },
                stack_lines,
                stock,
                chart_style: style,
                rounded_corners,
                legend_origin,
                names_as_written: None,
                bubbles,
                legend_size,
                legend_overlay,
                category_label_skip: category_axis.label_skip,
                category_label_offset: category_axis.label_offset,
                category_gridline: category_axis.gridline,
                value_gridline: value_axis.gridline,
                x_axis_min: category_axis.min,
                x_axis_max: category_axis.max,
                x_axis_major_unit: category_axis.major_unit,
                secondary_value_title: secondary_value_axis
                    .as_ref()
                    .and_then(|axis| axis.stated_title.clone()),
                stated_category_title: category_axis.stated_title.clone(),
                stated_value_title: value_axis.stated_title.clone(),
                value_unit: value_axis.unit.clone(),
                x_axis_unit: category_axis.unit.clone(),
                secondary_value_unit: secondary_value_axis
                    .as_ref()
                    .and_then(|axis| axis.unit.clone()),
                secondary_value_title_style: secondary_value_axis
                    .as_ref()
                    .map(|axis| axis.title_style)
                    .unwrap_or_default(),
                secondary_value_title_turn: secondary_value_axis
                    .as_ref()
                    .map(|axis| axis.title_turn)
                    .unwrap_or_default(),
                secondary_value_title_alone: false,
                secondary_value_marks: secondary_value_axis
                    .as_ref()
                    .map(|axis| {
                        let labels = axis.tick_label_position.as_deref();
                        crate::ir::ChartValueAxisMarks {
                            labels_high: labels == Some("high"),
                            labels_at_edge: labels_keep_to_edge(labels),
                            gridline: axis.gridline,
                            minor_gridline: axis.minor_gridline,
                            minor_tick_mark: axis.minor_tick_mark,
                            minor_unit: axis.minor_unit,
                        }
                    })
                    .unwrap_or_default(),
                plot_area_fill,
                plot_area_outline,
            }
        },
        secondary_value_axis: secondary_value_axis.map(|axis| ChartSecondaryValueAxis {
            side: match axis.position.as_deref() {
                Some("l") => ValueAxisSide::Left,
                _ => ValueAxisSide::Right,
            },
            deleted: axis.deleted,
            number_format: secondary_number_format,
            major_unit: axis.major_unit,
            min: axis.min,
            max: axis.max,
            major_tick_mark: axis.major_tick_mark,
            line: axis.line,
            text_font_family: axis.font_family,
            text_style: axis.text_style,
        }),
    };
    set_in_capitals(&mut chart);
    Some(chart)
}

/// Put the strings whose text properties say `cap="all"` in capitals: the
/// chart draws what the model holds.
fn set_in_capitals(chart: &mut Chart) {
    let space: ChartTextStyle = chart.text_style;
    let capitals = |style: ChartTextStyle| space.overridden_by(style).all_caps == Some(true);
    let raise = |text: &mut Option<String>| {
        if let Some(text) = text {
            *text = text.to_uppercase();
        }
    };

    if capitals(chart.title_text_style) {
        if let Some(title) = chart.title.as_mut() {
            // A letter's capital may take more bytes than the letter.
            for start in &mut chart.axis_details.title_paragraph_starts {
                *start = title
                    .get(..*start)
                    .map_or(*start, |before| before.to_uppercase().len());
            }
            *title = title.to_uppercase();
        } else if !chart.auto_title_deleted {
            // The automatic title is the lone series' name.
            let lone: Option<&String> = match chart.series.as_slice() {
                [only] => only.name.as_ref(),
                _ => None,
            };
            let words: Option<&str> = lone
                .map(String::as_str)
                .or(chart.has_automatic_title.then_some(AUTOMATIC_CHART_TITLE));
            chart.title = words.map(str::to_uppercase);
        }
    }
    if capitals(chart.axis_title_styles.category) {
        raise(&mut chart.category_axis_title);
        raise(&mut chart.axis_details.stated_category_title);
    }
    if capitals(chart.axis_title_styles.value) {
        raise(&mut chart.value_axis_title);
        raise(&mut chart.axis_details.stated_value_title);
    }
    if capitals(chart.axis_details.secondary_value_title_style) {
        raise(&mut chart.axis_details.secondary_value_title);
    }
    if capitals(chart.axis_details.series_axis_title_style) {
        raise(&mut chart.axis_details.series_axis_title);
    }
    // A pie names its points in the legend, every other chart its series.
    let by_point: bool = matches!(chart.chart_type, ChartType::Pie | ChartType::Doughnut);
    let (names, points): (bool, bool) = (
        capitals(chart.legend_text_style),
        capitals(chart.category_axis_text_style),
    );
    let raises_series: bool = names && !by_point;
    let raises_points: bool = if by_point { names } else { points };
    if !raises_series && !raises_points {
        return;
    }
    chart.axis_details.names_as_written = Some(Box::new(crate::ir::ChartNames {
        categories: chart.categories.clone(),
        series: chart.series.iter().map(|one| one.name.clone()).collect(),
    }));
    if raises_points {
        for category in &mut chart.categories {
            *category = category.to_uppercase();
        }
    }
    if raises_series {
        // The automatic title keeps the name as it is written.
        if let ([only], None, false) = (
            chart.series.as_slice(),
            &chart.title,
            chart.auto_title_deleted,
        ) {
            chart.title = only.name.clone();
        }
        for series in &mut chart.series {
            raise(&mut series.name);
        }
    }
}

/// Read `c:plotArea/c:layout` into the rectangle it gives the plotting area.
///
/// Only the shape Excel and PowerPoint write for a plot the user dragged or
/// resized is taken: `layoutTarget="inner"`, both modes `edge`, and all four
/// values present. `factor` — the `ST_LayoutMode` default, and so what an
/// omitted mode means — offsets the automatic layout instead of naming an edge,
/// and `outer` measures the plot area with its tick labels rather than the
/// plotting rectangle. Reading either as an edge fraction would move the plot
/// somewhere nothing asked for, so anything else keeps the automatic layout
/// (issue #1182).
fn parse_plot_area_layout(reader: &mut Reader<&[u8]>) -> Option<ChartPlotAreaLayout> {
    let mut layout_target: Option<String> = None;
    let mut x_mode: Option<String> = None;
    let mut y_mode: Option<String> = None;
    let mut x: Option<f64> = None;
    let mut y: Option<f64> = None;
    let mut width: Option<f64> = None;
    let mut height: Option<f64> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                let local = e.local_name();
                let value = || xml_util::get_attr_str(e, b"val");
                let number = || value().and_then(|raw| parse_finite(&raw));
                match local.as_ref() {
                    b"layoutTarget" => layout_target = value(),
                    b"xMode" => x_mode = value(),
                    b"yMode" => y_mode = value(),
                    b"x" => x = number(),
                    b"y" => y = number(),
                    b"w" => width = number(),
                    b"h" => height = number(),
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"layout" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    if layout_target.as_deref() != Some("inner")
        || x_mode.as_deref() != Some("edge")
        || y_mode.as_deref() != Some("edge")
    {
        return None;
    }
    let (x, y, width, height) = (x?, y?, width?, height?);
    // A plot with no extent draws nothing, and a non-finite fraction would take
    // the whole placement with it.
    if !(x.is_finite() && y.is_finite() && width > 0.0 && height > 0.0) {
        return None;
    }
    // A rectangle that starts before the chart area or is larger than it is
    // dropped whole: native Excel for Mac 16 exports of
    // `tests/fixtures/xlsx/issue_1181_fit_to_height.xlsx` with one value of the
    // cash-flow chart's layout rewritten — `c:x` -0.1, `c:y` -0.1, `c:w` 1.05
    // or 1.2, `c:h` 1.05 — each laid that plot out automatically, the same
    // inset on all four sides with the stated `c:x` and `c:y` ignored too,
    // where `c:x` 0 and `c:w` 1 both still counted (issue #1272). A rectangle
    // that merely runs past the far edge is kept; the renderer pulls it back.
    if x < 0.0 || y < 0.0 || width > 1.0 || height > 1.0 {
        return None;
    }
    Some(ChartPlotAreaLayout {
        x,
        y,
        width,
        height,
    })
}

/// Read `c:title/c:layout` into its chart-relative top-left anchor.
///
/// Unlike a plot-area rectangle, a PowerPoint title commonly states only
/// edge-mode `x` and `y`: its width and height remain automatic. An omitted
/// mode means `factor`, whose values offset an application-computed position,
/// so only two explicit edge modes are deterministic enough to carry into the
/// renderer (issue #1423).
fn parse_title_layout(reader: &mut Reader<&[u8]>) -> Option<ChartTitleLayout> {
    parse_edge_layout(reader).map(|(layout, _)| layout)
}

/// The furthest a manual layout may place an element, in chart widths or
/// heights.
const MAX_LAYOUT_FRACTION: f64 = 100.0;

/// [`parse_title_layout`] with the `c:w` and `c:h` a legend's layout adds.
fn parse_edge_layout(reader: &mut Reader<&[u8]>) -> Option<(ChartTitleLayout, Option<(f64, f64)>)> {
    let mut w: Option<f64> = None;
    let mut h: Option<f64> = None;
    let mut x_mode: Option<String> = None;
    let mut y_mode: Option<String> = None;
    let mut x: Option<f64> = None;
    let mut y: Option<f64> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                let local = e.local_name();
                let value = || xml_util::get_attr_str(e, b"val");
                let number = || value().and_then(|raw| parse_finite(&raw));
                match local.as_ref() {
                    b"xMode" => x_mode = value(),
                    b"yMode" => y_mode = value(),
                    b"x" => x = number(),
                    b"y" => y = number(),
                    b"w" => w = number(),
                    b"h" => h = number(),
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"layout" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    if x_mode.as_deref() != Some("edge") || y_mode.as_deref() != Some("edge") {
        return None;
    }
    let (x, y) = (x?, y?);
    // Fractions of the chart: one far outside it is no place to draw at.
    let near = |fraction: f64| fraction.abs() <= MAX_LAYOUT_FRACTION;
    (near(x) && near(y)).then_some((
        ChartTitleLayout { x, y },
        w.zip(h).filter(|(w, h)| near(*w) && near(*h)),
    ))
}

/// `ST_TextFontSize` ends at 400,000 hundredths of a point.
const MAX_TEXT_PT: f64 = 4_000.0;

/// The look a chart style part gives the title, or `None` where it has none
/// for it. What it leaves out is as plain text has it.
pub(crate) fn style_title_look(style: &str, scheme: &SchemeColors<'_>) -> Option<ChartTextStyle> {
    const COLORS: [&[u8]; 4] = [b"srgbClr", b"schemeClr", b"sysClr", b"prstClr"];
    let mut reader = Reader::from_str(style);
    let mut look: Option<ChartTextStyle> = None;
    let mut in_font: bool = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) if in_font && COLORS.contains(&e.local_name().as_ref()) => {
                let parsed = drawingml::parse_color_from_start(&mut reader, e, scheme);
                if let Some(look) = &mut look {
                    (look.color, look.alpha) = (parsed.color, parsed.alpha);
                }
            }
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"title" => {
                    look = Some(ChartTextStyle {
                        bold: Some(false),
                        ..ChartTextStyle::default()
                    });
                }
                b"fontRef" => in_font = look.is_some(),
                b"defRPr" => {
                    if let Some(look) = &mut look {
                        read_def_rpr_into(e, look);
                        // No size DrawingML allows is larger.
                        look.size_pt = look.size_pt.filter(|size| *size <= MAX_TEXT_PT);
                    }
                }
                name if in_font && COLORS.contains(&name) => {
                    if let Some(look) = &mut look {
                        look.color = drawingml::parse_color_from_empty(e, scheme).color;
                    }
                }
                _ => {}
            },
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"title" => return look,
                b"fontRef" => in_font = false,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// Read `c:chartSpace/c:txPr` into the face and the run properties its
/// `a:defRPr` declares.
///
/// `a:latin`'s absence is the common case — the chart then inherits the theme's
/// minor font — and is reported as `None` rather than as a face, so the loader
/// can tell "said nothing" from "said this" (issue #668). The same holds for
/// each run property (issue #669).
fn parse_chart_text_properties(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> (Option<String>, ChartTextStyle, TextBodyProps) {
    let mut typeface: Option<String> = None;
    let mut style: ChartTextStyle = ChartTextStyle::default();
    let mut body: TextBodyProps = TextBodyProps::default();
    // `a:solidFill` also appears under `a:ln` and other siblings inside a
    // `c:txPr`, so the colour is only taken while inside the run properties
    // themselves (issue #916).
    let mut in_def_rpr: bool = false;
    let mut in_solid_fill: bool = false;
    loop {
        match reader.read_event() {
            // A colour element written with children keeps its transforms
            // there, so its start tag alone is not the colour: the
            // `<a:schemeClr val="tx1">` every string of the workbook in #1160
            // names is lifted by lumMod 65% / lumOff 35% to #595959, and
            // reading only the tag printed all of them pure black. This has to
            // precede the shared start/empty arm below, which cannot consume
            // the children (issue #1160).
            Ok(Event::Start(ref e))
                if in_solid_fill
                    && matches!(
                        e.local_name().as_ref(),
                        b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                    ) =>
            {
                // Parsed even once a colour is known, because the element has
                // to be consumed either way to leave the reader on its sibling
                // — `<a:latin>` follows `<a:solidFill>` inside `<a:defRPr>`.
                let parsed = drawingml::parse_color_from_start(reader, e, scheme);
                // `<a:alpha>` is this colour's own child, so it is taken with
                // the colour it modifies and never on its own (issue #1677).
                if style.color.is_none() && parsed.color.is_some() {
                    style.color = parsed.color;
                    style.alpha = parsed.alpha;
                }
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                match e.local_name().as_ref() {
                    b"bodyPr" => {
                        body.ellipsis = xml_util::get_attr_str(e, b"vertOverflow")
                            .is_some_and(|value| value == "ellipsis");
                        body.rotation_deg = xml_util::get_attr_str(e, b"rot")
                            .and_then(|raw| raw.trim().parse::<i64>().ok())
                            .and_then(stated_text_rotation_deg);
                    }
                    b"latin" if typeface.is_none() => {
                        // An empty `typeface=""` names no face; Office writes
                        // that to mean "inherit", which is what `None` says.
                        typeface = xml_util::get_attr_str(e, b"typeface")
                            .filter(|face| !face.trim().is_empty());
                    }
                    b"defRPr" => {
                        read_def_rpr_into(e, &mut style);
                        in_def_rpr = true;
                    }
                    b"solidFill" if in_def_rpr => in_solid_fill = true,
                    // A self-closing colour element has no `<a:alpha>` child,
                    // so this arm leaves the opacity alone (issue #1677).
                    _ if in_solid_fill && style.color.is_none() => {
                        style.color = drawingml::parse_color_from_empty(e, scheme).color;
                    }
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"txPr" => break,
                b"defRPr" => in_def_rpr = false,
                b"solidFill" => in_solid_fill = false,
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    (typeface, style, body)
}

/// Read a `c:txPr` that governs one element rather than the whole chart space,
/// keeping only its run properties.
fn parse_chart_text_style(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> (Option<String>, ChartTextStyle) {
    let (typeface, style, _) = parse_chart_text_properties(reader, scheme);
    (typeface, style)
}

/// Read an axis typeface, run properties, and body overflow policy.
fn parse_axis_text_properties(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> (Option<String>, ChartTextStyle, Option<f64>) {
    let (typeface, mut style, body) = parse_chart_text_properties(reader, scheme);
    style.ellipsis_overflow = body.ellipsis;
    (typeface, style, body.rotation_deg)
}

/// What a `c:txPr`'s `a:bodyPr` says beyond the run properties.
#[derive(Debug, Clone, Copy, Default)]
struct TextBodyProps {
    /// `@vertOverflow="ellipsis"`.
    ellipsis: bool,
    /// `@rot`, in degrees; see [`stated_text_rotation_deg`].
    rotation_deg: Option<f64>,
}

/// A `a:bodyPr@rot` in 60,000ths of a degree as the degrees it turns the
/// text by. Office writes `-60000000` (a thousand turns) for "automatic",
/// which states no turn at all, and the schema bounds a real one to
/// -90..90 degrees.
fn stated_text_rotation_deg(raw: i64) -> Option<f64> {
    (-5_400_000..=5_400_000)
        .contains(&raw)
        .then(|| raw as f64 / 60_000.0)
}

/// Take `a:defRPr`'s run properties, leaving untouched whatever it omits.
///
/// Only the first `a:defRPr` counts: `c:txPr` holds one paragraph, and a later
/// `a:endParaRPr` describes the empty run after the text rather than the text.
fn read_def_rpr_into(element: &quick_xml::events::BytesStart<'_>, style: &mut ChartTextStyle) {
    if style.size_pt.is_none() {
        // `@sz` is in hundredths of a point.
        style.size_pt = xml_util::get_attr_str(element, b"sz")
            .and_then(|raw| parse_finite(&raw))
            .filter(|hundredths| *hundredths > 0.0)
            .map(|hundredths| hundredths / 100.0);
    }
    if style.bold.is_none() {
        style.bold =
            xml_util::get_attr_str(element, b"b").map(|raw| matches!(raw.trim(), "1" | "true"));
    }
    if style.letter_spacing_hundredths.is_none() {
        // DrawingML character spacing is in hundredths of a point and may be
        // negative. Unlike an absent attribute, an explicit zero is still a
        // declaration that overrides the chart-space default.
        style.letter_spacing_hundredths =
            xml_util::get_attr_str(element, b"spc").and_then(|raw| raw.parse::<i32>().ok());
    }
    if style.all_caps.is_none() {
        style.all_caps = xml_util::get_attr_str(element, b"cap").map(|raw| raw.trim() == "all");
    }
    if style.kerned_from_pt.is_none() {
        style.kerned_from_pt = xml_util::get_attr_str(element, b"kern")
            .and_then(|raw| parse_finite(&raw))
            .map(|hundredths| hundredths / 100.0);
    }
    if style.italic.is_none() {
        style.italic =
            xml_util::get_attr_str(element, b"i").map(|raw| matches!(raw.trim(), "1" | "true"));
    }
}

/// Read `c:chartSpace/c:spPr` into the chart area's fill and outline.
///
/// A top-level fill paints the whole chart, while a fill nested in `a:ln`
/// colours only the outline. Keeping those contexts separate prevents the
/// line colour from becoming the background when no area fill exists (#1217).
/// A gradient stop's opacity from its colour's `<a:alpha>`: opaque when
/// absent. PowerPoint paints a 30% `alpha` chart area as a faint wash.
fn gradient_opacity(alpha: Option<f64>) -> f64 {
    alpha.map_or(1.0, |alpha| alpha.clamp(0.0, 1.0))
}

/// The outline's absent / no-fill / explicit states remain as defined in #637.
fn parse_chart_area_properties(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> (ChartAreaFill, ChartAreaOutline) {
    let mut fill: ChartAreaFill = ChartAreaFill::Unspecified;
    let mut in_line: bool = false;
    let mut saw_line: bool = false;
    let mut suppressed: bool = false;
    let mut width_pt: Option<f64> = None;
    let mut line_color: Option<Color> = None;
    let mut in_area_solid_fill: bool = false;
    let mut in_line_solid_fill: bool = false;
    // A top-level `<a:gradFill>`: its stops by position, whether it runs
    // from the centre, and its angle.
    let mut in_area_gradient: bool = false;
    let mut gradient_stop: Option<f64> = None;
    let mut gradient_stops: Vec<(f64, Color, f64)> = Vec::new();
    let mut gradient_path: Option<crate::ir::GradientPathShape> = None;
    let mut gradient_focus: (f32, f32) = (0.5, 0.5);
    let mut gradient_angle_deg: f64 = 0.0;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) if !in_line && e.local_name().as_ref() == b"gradFill" => {
                in_area_gradient = true;
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"gradFill" => {
                in_area_gradient = false;
            }
            Ok(Event::Start(ref e)) if in_area_gradient && e.local_name().as_ref() == b"gs" => {
                gradient_stop = xml_util::get_attr_str(e, b"pos")
                    .and_then(|pos| parse_finite(&pos))
                    .map(|pos| pos / 100_000.0);
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"gs" => {
                gradient_stop = None;
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if in_area_gradient && e.local_name().as_ref() == b"lin" =>
            {
                gradient_angle_deg = xml_util::get_attr_str(e, b"ang")
                    .and_then(|ang| parse_finite(&ang))
                    .map_or(0.0, |ang| (ang / 60_000.0) % 360.0);
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if in_area_gradient && e.local_name().as_ref() == b"path" =>
            {
                gradient_path = Some(gradient_path_shape(e));
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if in_area_gradient && e.local_name().as_ref() == b"fillToRect" =>
            {
                gradient_focus = gradient_focus_of(e);
            }
            Ok(Event::Start(ref e))
                if gradient_stop.is_some()
                    && matches!(
                        e.local_name().as_ref(),
                        b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                    ) =>
            {
                let parsed = drawingml::parse_color_from_start(reader, e, scheme);
                if let (Some(pos), Some(color)) = (gradient_stop, parsed.color) {
                    gradient_stops.push((pos, color, gradient_opacity(parsed.alpha)));
                }
            }
            Ok(Event::Empty(ref e))
                if gradient_stop.is_some()
                    && matches!(
                        e.local_name().as_ref(),
                        b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                    ) =>
            {
                let parsed = drawingml::parse_color_from_empty(e, scheme);
                if let (Some(pos), Some(color)) = (gradient_stop, parsed.color) {
                    gradient_stops.push((pos, color, gradient_opacity(parsed.alpha)));
                }
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if e.local_name().as_ref() == b"ln" =>
            {
                in_line = true;
                saw_line = true;
                width_pt = width_pt.or_else(|| stated_line_width_pt(e));
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if in_line && e.local_name().as_ref() == b"noFill" =>
            {
                suppressed = true;
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if !in_line && e.local_name().as_ref() == b"noFill" =>
            {
                fill = ChartAreaFill::Transparent;
            }
            Ok(Event::Start(ref e)) if !in_line && e.local_name().as_ref() == b"pattFill" => {
                fill = parse_pattern(reader, e, scheme)
                    .map_or(ChartAreaFill::Unspecified, ChartAreaFill::Pattern);
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"solidFill" => {
                if in_line {
                    in_line_solid_fill = true;
                } else {
                    in_area_solid_fill = true;
                }
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"solidFill" => {
                in_area_solid_fill = false;
                in_line_solid_fill = false;
            }
            Ok(Event::Start(ref e))
                if (in_area_solid_fill || in_line_solid_fill)
                    && matches!(
                        e.local_name().as_ref(),
                        b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                    ) =>
            {
                let parsed = drawingml::parse_color_from_start(reader, e, scheme).color;
                if in_line_solid_fill {
                    line_color = line_color.or(parsed);
                } else if let Some(color) = parsed {
                    fill = ChartAreaFill::Solid(color);
                }
            }
            Ok(Event::Empty(ref e))
                if (in_area_solid_fill || in_line_solid_fill)
                    && matches!(
                        e.local_name().as_ref(),
                        b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                    ) =>
            {
                let parsed = drawingml::parse_color_from_empty(e, scheme).color;
                if in_line_solid_fill {
                    line_color = line_color.or(parsed);
                } else if let Some(color) = parsed {
                    fill = ChartAreaFill::Solid(color);
                }
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"ln" => {
                in_line = false;
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"spPr" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    gradient_stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let (Some(first), Some(last)) = (gradient_stops.first(), gradient_stops.last()) {
        fill = ChartAreaFill::Gradient(crate::ir::ChartAreaGradient {
            start: first.1,
            end: last.1,
            path: gradient_path,
            focus: gradient_focus,
            angle_deg: gradient_angle_deg,
            stop_positions: flat_ends(&gradient_stops),
            stop_opacities: (first.2, last.2),
            middle: middle_stops(&gradient_stops),
        });
    }

    let outline: ChartAreaOutline = if !saw_line {
        ChartAreaOutline::Default
    } else if suppressed {
        ChartAreaOutline::Suppressed
    } else {
        ChartAreaOutline::Explicit {
            width_pt,
            color: line_color,
        }
    };

    (fill, outline)
}

/// EMU in one point. `a:ln/@w` is in EMU.
const EMU_PER_POINT: f64 = 12700.0;

/// What Office strokes a zero-width line with: the printer's thinnest line,
/// 0.14pt in Windows Excel's PDFs. LibreOffice writes `w="0"` on every chart
/// line it leaves at its default.
const HAIRLINE_PT: f64 = 0.14;

/// The width `<a:ln w>` states, in points.
fn stated_line_width_pt(line: &BytesStart<'_>) -> Option<f64> {
    xml_util::get_attr_str(line, b"w")
        .and_then(|width| parse_finite(&width))
        .filter(|emu| *emu >= 0.0)
        .map(|emu| (emu / EMU_PER_POINT).max(HAIRLINE_PT))
}

/// Take out the scatter family that plots on a value-axis pair of its own
/// beside the category family that governs the plot: its series' range,
/// and its X and Y axes (the horizontal one, by `axPos`, else the first it
/// names, is X). The family leaves `family_axis_ids`, and its axes
/// `value_axes`, so neither is read as the secondary group.
fn take_xy_family(
    category_axes: &[Axis],
    value_axes: &mut Vec<Axis>,
    family_axis_ids: &mut Vec<(std::ops::Range<usize>, Vec<String>)>,
) -> Option<(std::ops::Range<usize>, Axis, Axis)> {
    let names_category = |ids: &[String]| {
        ids.iter().any(|id| {
            category_axes
                .iter()
                .any(|axis| axis.id.as_ref() == Some(id))
        })
    };
    if !family_axis_ids
        .first()
        .is_some_and(|(_, ids)| names_category(ids))
    {
        return None;
    }
    let position =
        |id: &String, axes: &[Axis]| axes.iter().position(|axis| axis.id.as_ref() == Some(id));
    let family: usize = family_axis_ids.iter().position(|(_, ids)| {
        !names_category(ids)
            && ids
                .iter()
                .filter(|id| position(id, value_axes).is_some())
                .count()
                == 2
    })?;
    let (range, ids) = family_axis_ids.remove(family);
    let named: Vec<&String> = ids
        .iter()
        .filter(|id| position(id, value_axes).is_some())
        .collect();
    let horizontal = |id: &String| {
        value_axes
            .iter()
            .find(|axis| axis.id.as_ref() == Some(id))
            .is_some_and(|axis| matches!(axis.position.as_deref(), Some("b" | "t")))
    };
    let (x_id, y_id): (String, String) = if horizontal(named[1]) && !horizontal(named[0]) {
        (named[1].clone(), named[0].clone())
    } else {
        (named[0].clone(), named[1].clone())
    };
    let x_axis: Axis = value_axes.remove(position(&x_id, value_axes)?);
    let y_axis: Axis = value_axes.remove(position(&y_id, value_axes)?);
    Some((range, x_axis, y_axis))
}

/// What the renderer needs of one axis of a [`crate::ir::ChartXyGroup`].
fn xy_axis(axis: Axis) -> crate::ir::ChartXyAxis {
    crate::ir::ChartXyAxis {
        deleted: axis.deleted,
        min: axis.min,
        max: axis.max,
        major_unit: axis.major_unit,
        number_format: axis.unlinked_number_format.or(axis.number_format),
        title: axis.title,
        title_style: axis.title_style,
        labels_high: axis.tick_label_position.as_deref() == Some("high"),
        gridline: axis.gridline,
        text_style: axis.text_style,
    }
}

/// The axes a plot area's families read against, settled by reference.
struct AxisGroups {
    /// The category axis of the primary group — the one whose furniture is
    /// drawn.
    category_axis: Axis,
    /// The value axis of the primary group.
    value_axis: Axis,
    /// The value axis of a second group, when some family reads against it.
    secondary_value_axis: Option<Axis>,
}

/// Settle which `<c:catAx>` and `<c:valAx>` each family plots against.
///
/// The primary group is the one the first family references through its
/// `<c:axId>` pair — Office writes the primary group's families first — and
/// falls back to the first axis of each kind for a part naming no ids, which
/// is what every single-group chart amounts to. A family referencing another
/// `<c:valAx>` puts its series on the secondary axis, which is kept only when
/// something reads against it. Document order of the axis elements plays no
/// part: the #1220 deck writes its axes primary-first, but nothing requires
/// that (issue #1374).
///
/// TODO(three value axes): ECMA-376 allows only two axis groups in a 2-D plot
/// area, so a third referenced `<c:valAx>` is read as the primary one.
fn resolve_axis_groups(
    mut category_axes: Vec<Axis>,
    mut value_axes: Vec<Axis>,
    family_axis_ids: &[(std::ops::Range<usize>, Vec<String>)],
    series: &mut [ChartSeries],
) -> AxisGroups {
    fn referenced<'a>(ids: &'a [String], axes: &[Axis]) -> Option<&'a str> {
        ids.iter()
            .map(String::as_str)
            .find(|id| axes.iter().any(|axis| axis.id.as_deref() == Some(*id)))
    }
    fn take(axes: &mut Vec<Axis>, id: Option<&str>) -> Option<Axis> {
        let index: usize = axes
            .iter()
            .position(|axis| axis.id.is_some() && axis.id.as_deref() == id)?;
        Some(axes.remove(index))
    }
    fn take_or_first(axes: &mut Vec<Axis>, id: Option<&str>) -> Axis {
        take(axes, id)
            .or_else(|| (!axes.is_empty()).then(|| axes.remove(0)))
            .unwrap_or_default()
    }

    // The primary group is the first family's, unless its category axis is
    // switched off where another's is drawn: a file may write the secondary
    // group first.
    let draws_categories = |ids: &[String]| {
        category_axes
            .iter()
            .any(|axis| !axis.deleted && axis.id.as_ref().is_some_and(|id| ids.contains(id)))
    };
    let primary_ids: &[String] = family_axis_ids
        .iter()
        .find(|(_, ids)| draws_categories(ids))
        .or_else(|| family_axis_ids.first())
        .map(|(_, ids)| ids.as_slice())
        .unwrap_or(&[]);
    let primary_value_id: Option<String> = referenced(primary_ids, &value_axes)
        .map(str::to_string)
        .or_else(|| value_axes.first().and_then(|axis| axis.id.clone()));
    let primary_category_id: Option<String> = referenced(primary_ids, &category_axes)
        .map(str::to_string)
        .or_else(|| category_axes.first().and_then(|axis| axis.id.clone()));

    let mut secondary_value_id: Option<String> = None;
    for (range, ids) in family_axis_ids {
        let Some(id) = referenced(ids, &value_axes) else {
            continue;
        };
        if primary_value_id.as_deref() == Some(id) {
            continue;
        }
        let secondary_id: &str = secondary_value_id.get_or_insert_with(|| id.to_string());
        if secondary_id != id {
            continue;
        }
        for entry in &mut series[range.clone()] {
            entry.value_axis = ChartValueAxisRole::Secondary;
        }
    }

    let secondary_value_axis: Option<Axis> = take(&mut value_axes, secondary_value_id.as_deref());
    AxisGroups {
        category_axis: take_or_first(&mut category_axes, primary_category_id.as_deref()),
        value_axis: take_or_first(&mut value_axes, primary_value_id.as_deref()),
        secondary_value_axis,
    }
}

/// What one `<c:catAx>` or `<c:valAx>` element says about itself.
#[derive(Default)]
struct Axis {
    /// The title whatever its turn, empty when the file states an empty one.
    stated_title: Option<String>,
    /// `<c:dispUnits>`.
    unit: Option<crate::ir::ChartDisplayUnit>,
    /// `<c:axId>` — the identity a chart family references this axis by.
    id: Option<String>,
    /// `<c:axPos>` — the plot edge the axis runs along: `l`, `r`, `t` or `b`.
    position: Option<String>,
    font_family: Option<String>,
    title: Option<String>,
    /// The title's run properties.
    title_style: ChartTextStyle,
    title_typeface: Option<String>,
    /// How the title's text is set.
    title_turn: ChartTitleTurn,
    major_tick_mark: AxisTickMark,
    deleted: bool,
    text_style: ChartTextStyle,
    /// `c:txPr/a:bodyPr@rot` in degrees, when it states a turn.
    label_rotation_deg: Option<f64>,
    /// `<c:numFmt formatCode>` — how this axis prints its tick labels.
    number_format: Option<String>,
    /// The `<c:numFmt formatCode>`, `General` included, when the element
    /// states `sourceLinked="0"`: a format of the axis' own rather than the
    /// one its data carries.
    unlinked_number_format: Option<String>,
    /// What `<c:spPr>` says about the axis' own line.
    line: ChartLine,
    /// Presence and stroke of `<c:majorGridlines>`. `None` means absent;
    /// `Some(Automatic)` means present without a declared stroke.
    gridline: Option<ChartLine>,
    /// The same for `<c:minorGridlines>`.
    minor_gridline: Option<ChartLine>,
    minor_tick_mark: Option<AxisTickMark>,
    minor_unit: Option<f64>,
    /// `<c:crosses>` or `<c:crossesAt>`.
    crossing: crate::ir::ChartAxisCrossing,
    /// `<c:scaling><c:orientation val="maxMin"/>`.
    reversed: bool,
    /// `<c:majorUnit>` — the tick interval this axis states.
    major_unit: Option<f64>,
    /// `<c:scaling><c:min>` — the value this axis starts at.
    min: Option<f64>,
    /// `<c:scaling><c:max>` — the value this axis ends at.
    max: Option<f64>,
    /// `<c:tickLblPos val>`: `nextTo`, `high`, `low` or `none`.
    tick_label_position: Option<String>,
    /// `<c:crossBetween val>` on a value axis: `between` or `midCat`.
    cross_between: Option<String>,
    /// `<c:tickLblSkip>`: a label every n-th category.
    label_skip: Option<usize>,
    /// `<c:lblOffset>`, in percent.
    label_offset: Option<f64>,
    /// Whether this is a `<c:dateAx>`.
    is_date: bool,
    /// `<c:baseTimeUnit>` of a date axis.
    base_time_unit: Option<crate::ir::ChartTimeUnit>,
    /// `<c:majorTimeUnit>` of a date axis.
    major_time_unit: Option<crate::ir::ChartTimeUnit>,
}

/// Whether an axis' tick labels keep to an edge of the plot (`low`, `high`)
/// rather than standing beside the axis line wherever it crosses.
fn labels_keep_to_edge(position: Option<&str>) -> bool {
    matches!(position, Some("low" | "high"))
}

/// The number format a value axis prints its tick labels in.
///
/// A 100% stacked chart's axis runs over shares of each stack, not over the
/// data, so Excel ignores the data's format there: unless the axis states a
/// format of its own (`sourceLinked="0"`), it prints `0%`, whatever format the
/// data or the axis' linked `<c:numFmt>` carries (`0.0%` included). Measured
/// on Excel for Microsoft 365 on Windows: a linked `General`, `0%` or `0.0%`
/// and an absent `<c:numFmt>` all print `0%` to `100%`; an unlinked `0.00`
/// prints `0.00` to `1.00`.
///
/// Elsewhere a linked axis prints the format its first series' values carry:
/// the code the axis itself states is only a copy, which may be stale.
///
/// Beside a 100% stacked chart, an axis with only laid-over series is an
/// ordinary one, which must say so where nothing gives it a format.
fn resolved_value_axis_number_format(
    grouping: ChartGrouping,
    axis: &Axis,
    first_series: Option<&ChartSeries>,
    series: &[ChartSeries],
    plain_cells: &[bool],
    role: ChartValueAxisRole,
) -> Option<String> {
    let percent: bool = grouping == ChartGrouping::PercentStacked;
    let on_axis = || series.iter().filter(|entry| entry.value_axis == role);
    let of_shares = |entry: &ChartSeries| match &entry.drawn {
        Some(drawn) => drawn.shares,
        None => percent,
    };
    let shares: bool = match on_axis().next() {
        None => percent,
        Some(_) if percent => on_axis().any(of_shares),
        Some(_) => on_axis().all(of_shares),
    };
    if shares {
        return Some(
            axis.unlinked_number_format
                .clone()
                .unwrap_or_else(|| "0%".to_string()),
        );
    }
    let first_series = first_series.or_else(|| on_axis().next().filter(|_| percent));
    // Such an axis copies the format its shares had: plain cells print plainly.
    if percent
        && axis.unlinked_number_format.is_none()
        && (series.iter().zip(plain_cells))
            .find(|(entry, _)| entry.value_axis == role)
            .is_some_and(|(_, plain)| *plain)
    {
        return Some("General".to_string());
    }
    let source: Option<&String> = first_series
        .and_then(|series| series.number_format.as_ref())
        .filter(|_| axis.unlinked_number_format.is_none());
    source
        .filter(|_| axis.number_format.is_some())
        .or(axis.number_format.as_ref())
        .or(axis.unlinked_number_format.as_ref())
        .or(source.filter(|_| percent))
        .cloned()
        .or_else(|| percent.then(|| "General".to_string()))
}

/// The `formatCode` a `<c:numFmt>` states, when it states one that is not
/// `General`.
///
/// `General` is Excel's "no format" and applying it would only reformat the
/// number the plain path already prints (issue #865).
fn explicit_format_code(element: &quick_xml::events::BytesStart<'_>) -> Option<String> {
    let code = xml_util::get_attr_str(element, b"formatCode")?;
    let code = code.trim();
    (!code.is_empty() && !code.eq_ignore_ascii_case("General")).then(|| code.to_string())
}

/// The format a data label's `<c:numFmt>` gives it: none where it is linked to
/// the source, whose cells then state it.
fn unlinked_format_code(element: &quick_xml::events::BytesStart<'_>) -> Option<String> {
    let linked: bool = xml_util::get_attr_str(element, b"sourceLinked")
        .is_some_and(|value| matches!(value.trim(), "1" | "true"));
    explicit_format_code(element).filter(|_| !linked)
}

/// Read a `<c:scaling>` body, reporting the interval it fixes the axis to.
///
/// `<c:min>` and `<c:max>` are optional and independent: a part may fix one
/// end and leave the other to the automatic scale. A bound that is not a
/// finite number is dropped rather than propagated as a NaN that would make
/// every plotted position vanish (issue #1184).
///
/// `<c:orientation val="maxMin"/>` reverses the axis.
fn parse_axis_scaling(reader: &mut Reader<&[u8]>, axis: &mut Axis) {
    let mut min: Option<f64> = None;
    let mut max: Option<f64> = None;
    let bound = |element: &quick_xml::events::BytesStart<'_>| -> Option<f64> {
        xml_util::get_attr_str(element, b"val")
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite())
    };
    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"min" => min = bound(e).or(min),
                b"max" => max = bound(e).or(max),
                b"orientation" => {
                    axis.reversed = xml_util::get_attr_str(e, b"val").as_deref() == Some("maxMin");
                }
                _ => {}
            },
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"scaling" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    axis.min = min;
    axis.max = max;
}

/// The words Office prints for a chart title that states none.
pub(crate) const AUTOMATIC_CHART_TITLE: &str = "Chart Title";

/// The placeholder Office prints for an axis `<c:title>` with no `<c:tx>`.
const AUTOMATIC_AXIS_TITLE: &str = "Axis Title";

/// Read an axis element, consuming it to `end_tag`.
///
/// Axis titles sit after the plot-area family element, so they never reach the
/// `<c:title>` branch that captures the chart's own title.
fn parse_axis(reader: &mut Reader<&[u8]>, end_tag: &[u8], scheme: &SchemeColors<'_>) -> Axis {
    let mut axis: Axis = Axis {
        is_date: end_tag == b"dateAx",
        ..Axis::default()
    };
    loop {
        match reader.read_event() {
            // An axis `<c:title>` with no `<c:tx>` is automatic, and Office
            // prints its placeholder, "Axis Title", there: dropping it left
            // the axis untitled where Excel prints two words.
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"title" => {
                let ParsedChartTitle {
                    text,
                    names_own_text,
                    style,
                    typeface,
                    turn,
                    ..
                } = parse_chart_title(reader, scheme);
                let text =
                    text.or_else(|| (!names_own_text).then(|| AUTOMATIC_AXIS_TITLE.to_string()));
                if axis.stated_title.is_none() {
                    axis.stated_title = Some(text.clone().unwrap_or_default());
                    axis.title_style = style;
                    axis.title_typeface = typeface;
                    axis.title_turn = turn;
                }
                let text: Option<String> = text.filter(|_| !title_turn_is_oblique(turn));
                axis.title = axis.title.or(text);
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"dispUnits" => {
                axis.unit = parse_display_unit(reader, scheme);
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"txPr" => {
                (axis.font_family, axis.text_style, axis.label_rotation_deg) =
                    parse_axis_text_properties(reader, scheme);
            }
            // The axis' own line, and the gridlines' — both are an `<a:ln>`
            // inside a `<c:spPr>`, and both are dropped without this (#900).
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"spPr" => {
                axis.line = parse_chart_line(reader, b"spPr", scheme);
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"majorGridlines" => {
                axis.gridline = Some(parse_chart_line(reader, b"majorGridlines", scheme));
            }
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"majorGridlines" => {
                axis.gridline = Some(ChartLine::Automatic);
            }
            // `<c:scaling>` is the only place an axis states a bound, and it
            // holds `<c:orientation>` too, so it is consumed as a body rather
            // than matched flat: `min`/`max` mean nothing outside it (#1184).
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"scaling" => {
                parse_axis_scaling(reader, &mut axis);
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"minorGridlines" => {
                axis.minor_gridline = Some(parse_chart_line(reader, b"minorGridlines", scheme));
            }
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"minorGridlines" => {
                axis.minor_gridline = Some(ChartLine::Automatic);
            }
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"minorTickMark" =>
            {
                axis.minor_tick_mark = xml_util::get_attr_str(e, b"val")
                    .as_deref()
                    .map(axis_tick_mark_for);
            }
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"minorUnit" =>
            {
                axis.minor_unit = xml_util::get_attr_str(e, b"val")
                    .and_then(|value| parse_finite(&value))
                    .filter(|unit| *unit > 0.0);
            }
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if matches!(e.local_name().as_ref(), b"crosses" | b"crossesAt") =>
            {
                let stated: String = xml_util::get_attr_str(e, b"val").unwrap_or_default();
                axis.crossing = match stated.as_str() {
                    "min" => crate::ir::ChartAxisCrossing::Minimum,
                    "max" => crate::ir::ChartAxisCrossing::Maximum,
                    _ => parse_finite(&stated).map_or(
                        crate::ir::ChartAxisCrossing::Automatic,
                        crate::ir::ChartAxisCrossing::At,
                    ),
                };
            }
            // Office writes `<c:majorTickMark val="out"/>` self-closing, so the
            // `Start` arm alone would never see it.
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"majorTickMark" =>
            {
                axis.major_tick_mark = xml_util::get_attr_str(e, b"val")
                    .as_deref()
                    .map(axis_tick_mark_for)
                    .unwrap_or_default();
            }
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"majorUnit" =>
            {
                axis.major_unit = xml_util::get_attr_str(e, b"val")
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|unit| unit.is_finite() && *unit > 0.0);
            }
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"delete" =>
            {
                axis.deleted = ct_boolean(e);
            }
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if matches!(e.local_name().as_ref(), b"baseTimeUnit" | b"majorTimeUnit") =>
            {
                let unit = xml_util::get_attr_str(e, b"val")
                    .as_deref()
                    .and_then(super::chart_date_axis::time_unit);
                if e.local_name().as_ref() == b"baseTimeUnit" {
                    axis.base_time_unit = unit;
                } else {
                    axis.major_time_unit = unit;
                }
            }
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"axId" =>
            {
                axis.id = xml_util::get_attr_str(e, b"val");
            }
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"axPos" =>
            {
                axis.position = xml_util::get_attr_str(e, b"val");
            }
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"tickLblPos" =>
            {
                axis.tick_label_position = xml_util::get_attr_str(e, b"val");
            }
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"tickLblSkip" =>
            {
                axis.label_skip = xml_util::get_attr_str(e, b"val")
                    .and_then(|val| val.parse().ok())
                    .filter(|skip| *skip > 0);
            }
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"lblOffset" =>
            {
                axis.label_offset = xml_util::get_attr_str(e, b"val")
                    .and_then(|val| val.trim_end_matches('%').parse().ok())
                    .filter(|percent| (0.0..=1000.0).contains(percent));
            }
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"crossBetween" =>
            {
                axis.cross_between = xml_util::get_attr_str(e, b"val");
            }
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"numFmt" =>
            {
                axis.number_format = explicit_format_code(e);
                axis.unlinked_number_format = xml_util::get_attr_str(e, b"sourceLinked")
                    .filter(|linked| matches!(linked.as_str(), "0" | "false"))
                    .and_then(|_| xml_util::get_attr_str(e, b"formatCode"))
                    .map(|code| code.trim().to_string())
                    .filter(|code| !code.is_empty());
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == end_tag => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    axis
}

/// What a `<c:legend>` says.
struct ParsedLegend {
    deleted: bool,
    position: Option<LegendPosition>,
    style: ChartTextStyle,
    typeface: Option<String>,
    deleted_entries: Vec<usize>,
    /// The edge-mode corner its `<c:layout>` states.
    origin: Option<(f64, f64)>,
    /// The width and height that layout states.
    size: Option<(f64, f64)>,
    /// `<c:overlay val="1"/>`.
    overlay: bool,
}

/// Consume a `<c:legend>` body, reporting whether it switches itself off and
/// which edge it names, and the run properties its entries take.
///
/// `<c:legend><c:delete val="1"/></c:legend>` is how Office records a legend
/// that was turned off but whose settings were kept, the same shape the axes
/// use. The position comes back from here too because this consumes the body,
/// so `<c:legendPos>` never reaches the caller's loop (issue #762).
fn parse_legend(reader: &mut Reader<&[u8]>, scheme: &SchemeColors<'_>) -> ParsedLegend {
    let mut origin: Option<(f64, f64)> = None;
    let mut size: Option<(f64, f64)> = None;
    let mut overlay: bool = false;
    let mut deleted = false;
    let mut deleted_entries: Vec<usize> = Vec::new();
    let mut position: Option<LegendPosition> = None;
    let mut typeface: Option<String> = None;
    let mut style: ChartTextStyle = ChartTextStyle::default();
    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"delete" => deleted = ct_boolean(e),
                b"overlay" => overlay = ct_boolean(e),
                b"legendPos" => {
                    position = xml_util::get_attr_str(e, b"val")
                        .as_deref()
                        .map(legend_position_for);
                }
                _ => {}
            },
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                // A `c:legendEntry` can carry a `c:txPr` for one overridden
                // entry. Do not promote that narrower scope to every entry in
                // the legend merely because we encounter it first.
                b"legendEntry" => {
                    if let Some(index) = parse_deleted_legend_entry(reader) {
                        deleted_entries.push(index);
                    }
                }
                b"txPr" => (typeface, style) = parse_chart_text_style(reader, scheme),
                b"layout" => {
                    if let Some((layout, extent)) = parse_edge_layout(reader) {
                        origin = Some((layout.x, layout.y));
                        size = extent;
                    }
                }
                _ => {}
            },
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"legend" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    ParsedLegend {
        deleted,
        position,
        style,
        typeface,
        deleted_entries,
        origin,
        size,
        overlay,
    }
}

/// A `c:legendEntry`'s index when it deletes its entry. Its `c:txPr` is
/// read past: it styles one entry, not the whole legend.
fn parse_deleted_legend_entry(reader: &mut Reader<&[u8]>) -> Option<usize> {
    let mut index: Option<usize> = None;
    let mut deleted = false;
    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"idx" => index = xml_util::get_attr_str(e, b"val").and_then(|v| v.parse().ok()),
                b"delete" => deleted = ct_boolean(e),
                _ => {}
            },
            Ok(Event::Start(ref e)) => {
                let name = e.local_name().as_ref().to_vec();
                xml_util::skip_element(reader, &name);
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"legendEntry" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    index.filter(|_| deleted)
}

/// The switches of a `<c:dTable>`; each is `None` unless the element names it.
fn parse_data_table(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> (crate::ir::ChartDataTable, Option<String>) {
    let mut table = crate::ir::ChartDataTable::default();
    let mut typeface: Option<String> = None;
    let mut depth: usize = 1;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) if depth == 1 && e.local_name().as_ref() == b"spPr" => {
                table.line = parse_chart_line(reader, b"spPr", scheme);
            }
            Ok(Event::Start(ref e)) if depth == 1 && e.local_name().as_ref() == b"txPr" => {
                (typeface, table.text_style) = parse_chart_text_style(reader, scheme);
            }
            Ok(Event::Start(_)) => depth += 1,
            Ok(Event::Empty(ref e)) if depth == 1 => match e.local_name().as_ref() {
                b"showHorzBorder" => table.horizontal_borders = Some(ct_boolean(e)),
                b"showVertBorder" => table.vertical_borders = Some(ct_boolean(e)),
                b"showOutline" => table.outline = Some(ct_boolean(e)),
                b"showKeys" => table.keys = Some(ct_boolean(e)),
                _ => {}
            },
            Ok(Event::End(_)) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    (table, typeface)
}

/// Read a `CT_Boolean` element's own state.
///
/// ECMA-376 defaults `val` to true, so a bare `<c:delete/>` or `<c:showVal/>`
/// turns the flag on.
fn ct_boolean(element: &quick_xml::events::BytesStart) -> bool {
    xml_util::get_attr_str(element, b"val")
        .map(|value| value == "1" || value == "true")
        .unwrap_or(true)
}

/// Resolve a `<c:majorTickMark>` value to the side its ticks reach from.
fn axis_tick_mark_for(value: &str) -> AxisTickMark {
    match value {
        "none" => AxisTickMark::None,
        "in" => AxisTickMark::Inside,
        "cross" => AxisTickMark::Cross,
        _ => AxisTickMark::Outside,
    }
}

/// Which run properties the reader is inside while reading a `<c:rich>`.
///
/// `<a:pPr><a:defRPr>` states the paragraph's defaults and `<a:r><a:rPr>` one
/// run's overrides; both carry an `<a:solidFill>`, so the colour has to know
/// which of the two it belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RichRunScope {
    Paragraph,
    Run,
}

/// Read a title's `<c:rich>`: the text it names and the run properties that
/// paint it.
///
/// PowerPoint writes a chart title's formatting here, not in the `<c:txPr>`
/// beside it: `chart8.xml` of the deck in issue #1220 states `b="1"` over
/// `<a:schemeClr val="accent2">` on the run, while its `<c:txPr>` repeats the
/// regular grey paragraph default for the empty run after the text. The
/// subtree was read for its text alone, so both titles printed regular grey.
///
/// A title is one string in the model, so where several runs state the same
/// property the first one that states it wins — the rule `<c:txPr>` already
/// follows for a repeated `<a:defRPr>`.
fn parse_chart_rich_text(reader: &mut Reader<&[u8]>, scheme: &SchemeColors<'_>) -> ParsedRichText {
    let mut turn: ChartTitleTurn = ChartTitleTurn::Automatic;
    let mut text = String::new();
    let mut paragraph_starts: Vec<usize> = Vec::new();
    let mut in_t: bool = false;
    let mut paragraph: ChartTextStyle = ChartTextStyle::default();
    let mut run: ChartTextStyle = ChartTextStyle::default();
    let mut scope: Option<RichRunScope> = None;
    let mut in_p_pr: bool = false;
    let mut in_run: bool = false;
    let mut in_solid_fill: bool = false;
    // `<a:ln>` inside the run properties outlines the glyphs, and its own
    // `<a:solidFill>` is not the colour the text is painted in (issue #916).
    let mut in_line: bool = false;
    let mut paragraph_face: Option<String> = None;
    let mut run_face: Option<String> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if e.local_name().as_ref() == b"latin" =>
            {
                let face: &mut Option<String> = match scope {
                    Some(RichRunScope::Paragraph) => &mut paragraph_face,
                    Some(RichRunScope::Run) => &mut run_face,
                    None => continue,
                };
                if face.is_none() {
                    *face = xml_util::get_attr_str(e, b"typeface");
                }
            }
            // A colour element written with children keeps its transforms
            // there, so its start tag alone is not the colour; this arm has to
            // precede the shared start/empty one below, which cannot consume
            // the children (issue #1160).
            Ok(Event::Start(ref e))
                if in_solid_fill
                    && matches!(
                        e.local_name().as_ref(),
                        b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                    ) =>
            {
                let parsed = drawingml::parse_color_from_start(reader, e, scheme);
                if let Some(target) = rich_scope_style(scope, &mut paragraph, &mut run) {
                    // The colour and its `<a:alpha>` child move together
                    // (issue #1677).
                    if target.color.is_none() && parsed.color.is_some() {
                        target.color = parsed.color;
                        target.alpha = parsed.alpha;
                    }
                }
            }
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"bodyPr" => turn = title_turn(e),
                b"p" | b"br" if !text.is_empty() => paragraph_starts.push(text.len()),
                b"pPr" => in_p_pr = true,
                b"r" => in_run = true,
                b"ln" => in_line = true,
                b"defRPr" if in_p_pr => {
                    read_def_rpr_into(e, &mut paragraph);
                    scope = Some(RichRunScope::Paragraph);
                }
                b"rPr" if in_run => {
                    read_def_rpr_into(e, &mut run);
                    scope = Some(RichRunScope::Run);
                }
                b"solidFill" if scope.is_some() && !in_line => in_solid_fill = true,
                b"t" => in_t = true,
                _ => {}
            },
            Ok(Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"bodyPr" => turn = title_turn(e),
                b"p" | b"br" if !text.is_empty() => paragraph_starts.push(text.len()),
                // A self-closing property element opens no scope: `<a:ln>`'s
                // fill would otherwise still be read as the text colour.
                b"defRPr" if in_p_pr => read_def_rpr_into(e, &mut paragraph),
                b"rPr" if in_run => read_def_rpr_into(e, &mut run),
                _ if in_solid_fill => {
                    if let Some(target) = rich_scope_style(scope, &mut paragraph, &mut run) {
                        target.color = target
                            .color
                            .or(drawingml::parse_color_from_empty(e, scheme).color);
                    }
                }
                _ => {}
            },
            Ok(Event::Text(ref t)) if in_t => {
                if let Ok(s) = t.xml_content(OOXML_XML_VERSION) {
                    text.push_str(s.as_ref());
                }
            }
            Ok(Event::GeneralRef(ref reference)) if in_t => {
                if let Some(s) = xml_util::decode_general_ref(reference) {
                    text.push_str(&s);
                }
            }
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"rich" => break,
                b"pPr" => in_p_pr = false,
                // `<a:endParaRPr>` describes the empty run after the text, so
                // leaving the run here keeps it out of the title's style.
                b"r" => in_run = false,
                b"ln" => in_line = false,
                b"defRPr" | b"rPr" => scope = None,
                b"solidFill" => in_solid_fill = false,
                b"t" => in_t = false,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    ParsedRichText {
        typeface: run_face.or(paragraph_face),
        text,
        paragraph_starts,
        style: paragraph.overridden_by(run),
        turn,
    }
}

/// How many runs of one chart string keep a look of their own.
const MAX_RICH_RUNS: usize = 200;

/// Read the runs of a `<c:rich>`, whose start tag was read, each with what it
/// or its paragraph states.
fn read_rich_runs(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> Vec<crate::ir::ChartRichRun> {
    use crate::ir::{ChartRichRun, DataLabelRun};
    #[derive(Clone, Default)]
    struct Look {
        style: ChartTextStyle,
        typeface: Option<String>,
        underline: Option<bool>,
    }
    fn read(element: &BytesStart<'_>) -> Look {
        let mut look = Look::default();
        read_def_rpr_into(element, &mut look.style);
        look.underline = xml_util::get_attr_str(element, b"u").map(|raw| raw.trim() != "none");
        look
    }
    let mut runs: Vec<ChartRichRun> = Vec::new();
    let mut paragraph = Look::default();
    let mut run = Look::default();
    // The look being read, and whether it is the paragraph's.
    let mut open: Option<bool> = None;
    let mut field: Option<String> = None;
    let (mut text, mut cached) = (String::new(), String::new());
    let mut in_t: bool = false;
    let mut paragraphs: usize = 0;
    let push = |runs: &mut Vec<ChartRichRun>, content: DataLabelRun, over: &Look, run: &Look| {
        if runs.len() < MAX_RICH_RUNS {
            runs.push(ChartRichRun {
                content,
                cached: String::new(),
                style: over.style.overridden_by(run.style),
                typeface: run.typeface.clone().or_else(|| over.typeface.clone()),
                underline: run.underline.or(over.underline).unwrap_or(false),
            });
        }
    };
    loop {
        let event = reader.read_event();
        match event {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                let is_start: bool = matches!(event, Ok(Event::Start(_)));
                let local = e.local_name();
                match local.as_ref() {
                    b"p" => {
                        if paragraphs > 0 {
                            let feed = DataLabelRun::Text("\n".to_string());
                            push(&mut runs, feed, &paragraph, &run);
                        }
                        paragraphs += 1;
                        (paragraph, run) = Default::default();
                    }
                    b"br" => {
                        let feed = DataLabelRun::Text("\n".to_string());
                        push(&mut runs, feed, &paragraph, &run);
                    }
                    b"r" | b"fld" => {
                        run = Look::default();
                        if local.as_ref() == b"fld" && is_start {
                            let kind = xml_util::get_attr_str(e, b"type").unwrap_or_default();
                            field = Some(match (kind.as_str(), xml_util::get_attr_str(e, b"id")) {
                                ("CELLREF", Some(id)) => format!("CELLREF{id}"),
                                _ => kind,
                            });
                        }
                    }
                    // A field's own paragraph properties are not the line's.
                    b"defRPr" if field.is_none() => {
                        paragraph = read(e);
                        open = is_start.then_some(true);
                    }
                    b"rPr" => {
                        run = read(e);
                        open = is_start.then_some(false);
                    }
                    b"t" if is_start => in_t = true,
                    b"latin" => {
                        let face = xml_util::get_attr_str(e, b"typeface");
                        match open {
                            Some(true) => paragraph.typeface = face,
                            Some(false) => run.typeface = face,
                            None => {}
                        }
                    }
                    // Their colours aren't the text's.
                    b"ln" | b"effectLst" | b"effectDag" | b"highlight" | b"uLn" | b"uFill"
                        if is_start =>
                    {
                        xml_util::skip_element(reader, local.as_ref());
                    }
                    b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr" if open.is_some() => {
                        let parsed = if is_start {
                            drawingml::parse_color_from_start(reader, e, scheme)
                        } else {
                            drawingml::parse_color_from_empty(e, scheme)
                        };
                        let look: &mut Look = if open == Some(true) {
                            &mut paragraph
                        } else {
                            &mut run
                        };
                        if look.style.color.is_none() && parsed.color.is_some() {
                            (look.style.color, look.style.alpha) = (parsed.color, parsed.alpha);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(ref part)) if in_t => {
                if let Ok(value) = part.xml_content(OOXML_XML_VERSION) {
                    text.push_str(&value);
                }
            }
            Ok(Event::GeneralRef(ref reference)) if in_t => {
                text.extend(xml_util::decode_general_ref(reference));
            }
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"defRPr" | b"rPr" => open = None,
                b"t" => {
                    in_t = false;
                    let mut read: String = std::mem::take(&mut text);
                    if paragraph.style.overridden_by(run.style).all_caps == Some(true) {
                        read = read.to_uppercase();
                    }
                    if field.is_some() {
                        cached.push_str(&read);
                    } else if !read.is_empty() {
                        push(&mut runs, DataLabelRun::Text(read), &paragraph, &run);
                    }
                }
                b"fld" => {
                    if let Some(kind) = field.take() {
                        let read: usize = runs.len();
                        push(&mut runs, DataLabelRun::Field(kind), &paragraph, &run);
                        let cached: String = std::mem::take(&mut cached);
                        if let Some(entry) = runs.get_mut(read) {
                            entry.cached = cached;
                        }
                    }
                }
                b"rich" => break,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    runs
}

/// Whether every run that prints anything looks like the first one, and like
/// text a chart sets by its one style.
fn looks_alike(runs: &[crate::ir::ChartRichRun]) -> bool {
    let mut shown = runs.iter().filter(
        |run| !matches!(&run.content, crate::ir::DataLabelRun::Text(text) if text.trim().is_empty()),
    );
    let Some(first) = shown.next() else {
        return true;
    };
    let alike = |run: &crate::ir::ChartRichRun| {
        (run.style, &run.typeface, run.underline) == (first.style, &first.typeface, false)
    };
    alike(first) && shown.all(alike)
}

/// What a title's `<c:tx><c:rich>` says.
struct ParsedRichText {
    text: String,
    typeface: Option<String>,
    /// Byte offsets into `text` where a new paragraph or line starts.
    paragraph_starts: Vec<usize>,
    style: ChartTextStyle,
    turn: ChartTitleTurn,
}

/// What a `<c:title>` says.
struct ParsedChartTitle {
    text: Option<String>,
    /// It carries a `<c:tx>`, so its text is its own and not automatic.
    names_own_text: bool,
    style: ChartTextStyle,
    typeface: Option<String>,
    layout: Option<ChartTitleLayout>,
    turn: ChartTitleTurn,
    /// `<c:overlay val="1"/>`.
    overlay: bool,
    /// Byte offsets into `text` where a new paragraph or line starts.
    paragraph_starts: Vec<usize>,
    /// The title's runs, where they look different from one another.
    runs: Vec<crate::ir::ChartRichRun>,
}

/// Whether a title is turned by other than a quarter (20 or -45 degrees,
/// `a:bodyPr rot`). Only the Windows worksheet layout sets such a title;
/// the others leave it out.
fn title_turn_is_oblique(turn: ChartTitleTurn) -> bool {
    matches!(turn, ChartTitleTurn::Turned(deg) if deg != 0.0 && deg.abs() != 90.0)
}

/// How a title's `a:bodyPr` sets its text: `vert="wordArtVert"` stacks the
/// letters, `vert="vert"`/`"vert270"` turn the text a quarter either way, and
/// otherwise a stated `rot` turns it (`0` lies flat). Office's
/// `-60000000` "automatic" states nothing.
fn title_turn(element: &quick_xml::events::BytesStart<'_>) -> ChartTitleTurn {
    match xml_util::get_attr_str(element, b"vert").as_deref() {
        Some("wordArtVert" | "wordArtVertRtl") => return ChartTitleTurn::Stacked,
        Some("vert" | "eaVert") => return ChartTitleTurn::Turned(90.0),
        Some("vert270") => return ChartTitleTurn::Turned(-90.0),
        _ => {}
    }
    match xml_util::get_attr_i64(element, b"rot").and_then(stated_text_rotation_deg) {
        Some(0.0) => ChartTitleTurn::Flat,
        Some(deg) => ChartTitleTurn::Turned(deg),
        None => ChartTitleTurn::Automatic,
    }
}

/// The style the run properties currently being read belong to.
fn rich_scope_style<'a>(
    scope: Option<RichRunScope>,
    paragraph: &'a mut ChartTextStyle,
    run: &'a mut ChartTextStyle,
) -> Option<&'a mut ChartTextStyle> {
    match scope {
        Some(RichRunScope::Paragraph) => Some(paragraph),
        Some(RichRunScope::Run) => Some(run),
        None => None,
    }
}

/// Parse the chart title text and its own run properties from `<c:title>`.
///
/// Returns the text, whether the element named text of its own — a `<c:tx>` —,
/// what its `<c:txPr>` declares, and any deterministic manual edge anchor. A
/// title without a `<c:tx>` is *automatic*: it carries the formatting for a
/// string the application supplies (issue #1146), so an empty result there
/// means something different from an empty `<c:tx>`.
///
/// The `<c:txPr>` is the title's own, and outranks the chart space's for the
/// string it governs: `any_sheets.xlsx` states `sz="1400" b="0"` in grey there
/// beside a chart space that states nothing at all (issue #1215). The
/// `<c:tx><c:rich>` runs that carry the string are more specific still, and
/// outrank that `<c:txPr>` in turn (issue #1424).
fn parse_chart_title(reader: &mut Reader<&[u8]>, scheme: &SchemeColors<'_>) -> ParsedChartTitle {
    parse_titled(reader, scheme, b"title")
}

/// The unit an axis' `<c:dispUnits>`, whose start tag was read, counts in.
fn parse_display_unit(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> Option<crate::ir::ChartDisplayUnit> {
    let mut unit: Option<(f64, String)> = None;
    let mut label: Option<ParsedChartTitle> = None;
    let mut labelled: bool = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"dispUnitsLbl" => {
                labelled = true;
                label = Some(parse_titled(reader, scheme, b"dispUnitsLbl"));
            }
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"dispUnitsLbl" => {
                labelled = true;
            }
            Ok(Event::Start(ref e) | Event::Empty(ref e))
                if matches!(e.local_name().as_ref(), b"builtInUnit" | b"custUnit") =>
            {
                let stated: String = xml_util::get_attr_str(e, b"val").unwrap_or_default();
                unit = named_unit(&stated);
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"dispUnits" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let (size, name) = unit?;
    let own: Option<String> = label.as_ref().and_then(|label| label.text.clone());
    Some(crate::ir::ChartDisplayUnit {
        size,
        label: labelled.then(|| own.unwrap_or(name)),
        label_style: label.as_ref().map(|label| label.style).unwrap_or_default(),
        label_turn: label.as_ref().map(|label| label.turn).unwrap_or_default(),
        label_typeface: label.and_then(|label| label.typeface),
    })
}

/// The size of an `ST_BuiltInUnit`, or of a number of one's own, and the words
/// Office labels it with.
fn named_unit(stated: &str) -> Option<(f64, String)> {
    let (size, name): (f64, Option<&str>) = match stated {
        "hundreds" => (1e2, Some("Hundreds")),
        "thousands" => (1e3, Some("Thousands")),
        "tenThousands" => (1e4, None),
        "hundredThousands" => (1e5, None),
        "millions" => (1e6, Some("Millions")),
        "tenMillions" => (1e7, None),
        "hundredMillions" => (1e8, None),
        "billions" => (1e9, Some("Billions")),
        "trillions" => (1e12, Some("Trillions")),
        number => (parse_finite(number).filter(|size| *size > 0.0)?, None),
    };
    let name: String = name.map_or_else(|| format!("x {size}"), str::to_string);
    Some((size, name))
}

/// [`parse_chart_title`] for any element of a title's make.
fn parse_titled(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
    tag: &[u8],
) -> ParsedChartTitle {
    let mut overlay: bool = false;
    let mut paragraph_starts: Vec<usize> = Vec::new();
    let mut runs: Vec<crate::ir::ChartRichRun> = Vec::new();
    let mut text = String::new();
    let mut in_t = false;
    let mut names_own_text = false;
    let mut tx_pr_style: ChartTextStyle = ChartTextStyle::default();
    let mut typeface: Option<String> = None;
    let mut rich_style: ChartTextStyle = ChartTextStyle::default();
    let mut layout: Option<ChartTitleLayout> = None;
    let mut turn: ChartTitleTurn = ChartTitleTurn::Automatic;
    let mut tx_pr_rotation_deg: Option<f64> = None;
    let mut depth = 1u32;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let local = e.local_name();
                if local.as_ref() == tag {
                    depth += 1;
                } else if local.as_ref() == b"txPr" {
                    // Consumes through `</c:txPr>`, so the reader comes back on
                    // the title's next sibling.
                    let (stated, style, body) = parse_chart_text_properties(reader, scheme);
                    typeface = typeface.or(stated);
                    tx_pr_style = style;
                    tx_pr_rotation_deg = body.rotation_deg;
                } else if local.as_ref() == b"layout" {
                    layout = parse_title_layout(reader);
                } else if local.as_ref() == b"tx" {
                    names_own_text = true;
                } else if local.as_ref() == b"rich" {
                    // Consumes through `</c:rich>`, text included, so `a:t`
                    // never reaches the arm below.
                    runs = read_rich_runs(&mut reader.clone(), scheme);
                    let rich: ParsedRichText = parse_chart_rich_text(reader, scheme);
                    turn = rich.turn;
                    typeface = rich.typeface.or(typeface);
                    paragraph_starts.extend(rich.paragraph_starts.iter().map(|at| at + text.len()));
                    text.push_str(&rich.text);
                    rich_style = rich_style.overridden_by(rich.style);
                } else if matches!(local.as_ref(), b"t" | b"v") {
                    // `c:v` is the cached text of a title linked to a cell.
                    in_t = true;
                }
            }
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"overlay" => {
                overlay = ct_boolean(e);
            }
            Ok(Event::Text(ref t)) if in_t => {
                if let Ok(s) = t.xml_content(OOXML_XML_VERSION) {
                    text.push_str(s.as_ref());
                }
            }
            Ok(Event::GeneralRef(ref reference)) if in_t => {
                if let Some(s) = xml_util::decode_general_ref(reference) {
                    text.push_str(&s);
                }
            }
            Ok(Event::End(ref e)) => {
                let local = e.local_name();
                if matches!(local.as_ref(), b"t" | b"v") {
                    in_t = false;
                } else if local.as_ref() == tag {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    // An automatic title takes its turn from its `c:txPr`.
    if turn == ChartTitleTurn::Automatic
        && let Some(deg) = tx_pr_rotation_deg
    {
        turn = if deg == 0.0 {
            ChartTitleTurn::Flat
        } else {
            ChartTitleTurn::Turned(deg)
        };
    }
    let leading: usize = text.len() - text.trim_start().len();
    let trimmed = text.trim().to_string();
    let paragraph_starts: Vec<usize> = paragraph_starts
        .into_iter()
        .filter_map(|at| at.checked_sub(leading))
        .filter(|at| (1..trimmed.len()).contains(at))
        .collect();
    let title: Option<String> = if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    };
    if looks_alike(&runs) {
        runs.clear();
    }
    for run in &mut runs {
        run.style = tx_pr_style.overridden_by(run.style);
        run.typeface = run.typeface.take().or_else(|| typeface.clone());
    }
    ParsedChartTitle {
        runs,
        text: title,
        names_own_text,
        style: tx_pr_style.overridden_by(rich_style),
        typeface,
        layout,
        turn,
        overlay,
        paragraph_starts,
    }
}

/// Plot-area settings that sit beside `<c:ser>` inside a chart type element.
///
/// Office writes them all self-closing, so they arrive as `Empty` events.
#[derive(Debug, Default)]
struct PlotAreaProps {
    /// `<c:barDir>`, exclusive to the bar family.
    bar_direction: Option<String>,
    /// `<c:grouping>`.
    grouping: Option<String>,
    /// `<c:radarStyle>` selects filled versus line-based radar styling.
    radar_style: Option<String>,
    /// `<c:ofPieType>`, exclusive to `<c:ofPieChart>`.
    of_pie_type: Option<String>,
    /// `<c:splitType>`, `<c:splitPos>`, `<c:secondPieSize>`, the
    /// `<c:custSplit>` points and `<c:serLines>`, all exclusive to
    /// `<c:ofPieChart>`.
    split_type: Option<String>,
    split_pos: Option<String>,
    second_pie_size: Option<String>,
    second_pie_points: Vec<usize>,
    series_lines: bool,
    /// `<c:bubbleScale>`, `<c:sizeRepresents>` and `<c:showNegBubbles>`,
    /// exclusive to `<c:bubbleChart>`.
    bubbles: crate::ir::ChartBubbles,
    /// `<c:hiLowLines>`, written after a line family's series.
    high_low_lines: Option<ChartLine>,
    /// `<c:dropLines>` and `<c:upDownBars>`, likewise, and `<c:serLines>` with
    /// its look.
    drop_lines: Option<ChartLine>,
    up_down_bars: Option<crate::ir::ChartUpDownBars>,
    stack_lines: Option<ChartLine>,
    /// `<c:gapWidth>`, exclusive to the bar family. Office writes it after the
    /// last `</c:ser>`, so it lands here rather than on a series.
    gap_width: Option<String>,
    /// `<c:gapDepth>` and `<c:shape>`, which the 3-D families write.
    gap_depth: Option<String>,
    shape: Option<String>,
    /// `<c:overlap>`, exclusive to the bar family, and likewise trailing.
    overlap: Option<String>,
    /// `<c:holeSize>`, exclusive to the doughnut family (issue #679).
    hole_size: Option<String>,
    /// `<c:firstSliceAng>`, declared by the pie and doughnut families alone,
    /// and written after the last `</c:ser>` as `<c:gapWidth>` is
    /// (issue #1429).
    first_slice_ang: Option<String>,
    /// A classic multicolor pie varies by point unless the plot disables it.
    classic_pie: bool,
    vary_colors: Option<bool>,
    /// `<c:axId>`, one per axis the family plots against, trailing the series
    /// like `<c:gapWidth>` does (issue #1374).
    axis_ids: Vec<String>,
    /// The `<c:formatCode>` of the category cache that became the chart's
    /// categories, when this family supplied them.
    category_format: Option<CategoryFormat>,
    /// For each of the family's series, whether its values' cache states the
    /// format `General`.
    plain_cells: Vec<bool>,
}

/// What a `<c:view3D>` states.
#[derive(Default)]
struct StatedView {
    rot_x: Option<f64>,
    rot_y: Option<f64>,
    height_percent: Option<f64>,
    depth_percent: Option<f64>,
    right_angles: bool,
    perspective: Option<f64>,
}

impl StatedView {
    /// Excel looks down on a 3-D pie that states no view by 30 degrees.
    fn of_pie(&self) -> crate::ir::ChartPieView {
        crate::ir::ChartPieView {
            elevation_deg: self.rot_x.unwrap_or(30.0),
            turn_deg: self.rot_y.unwrap_or(0.0),
            perspective: self.perspective.unwrap_or(30.0),
        }
    }

    /// The view of a 3-D chart on axes, whose body stated `plot`.
    fn of_axes(&self, tag: &[u8], plot: &PlotAreaProps) -> crate::ir::ChartView3d {
        use crate::ir::ChartBarShape;
        crate::ir::ChartView3d {
            elevation_deg: self.rot_x.unwrap_or(15.0),
            turn_deg: self.rot_y.unwrap_or(20.0).rem_euclid(360.0),
            perspective: (!self.right_angles).then(|| self.perspective.unwrap_or(30.0)),
            height_percent: self.height_percent,
            depth_percent: self.depth_percent.unwrap_or(100.0),
            gap_depth_percent: plot
                .gap_depth
                .as_deref()
                .and_then(|value| bar_percent(value, 0.0, 500.0))
                .unwrap_or(150.0),
            in_depth: match plot.grouping.as_deref() {
                Some(grouping) => grouping == "standard",
                None => tag != b"bar3DChart",
            },
            series_axis: false,
            shape: match plot.shape.as_deref() {
                Some("cylinder") => ChartBarShape::Cylinder,
                Some("cone" | "coneToMax") => ChartBarShape::Cone,
                Some("pyramid" | "pyramidToMax") => ChartBarShape::Pyramid,
                _ => ChartBarShape::Box,
            },
        }
    }
}

fn parse_view_3d(reader: &mut Reader<&[u8]>) -> StatedView {
    let mut view = StatedView::default();
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => {
                // What the schema allows, which Excel holds a file to.
                let stated = |low: f64, high: f64| {
                    xml_util::get_attr_str(e, b"val")
                        .and_then(|value| parse_finite(value.trim_end_matches('%')))
                        .map(|value| value.clamp(low, high))
                };
                match e.local_name().as_ref() {
                    b"rotX" => view.rot_x = stated(-90.0, 90.0),
                    b"rotY" => view.rot_y = stated(0.0, 360.0),
                    b"hPercent" => view.height_percent = stated(5.0, 500.0),
                    b"depthPercent" => view.depth_percent = stated(20.0, 2000.0),
                    b"rAngAx" => view.right_angles = ct_boolean(e),
                    b"perspective" => view.perspective = stated(0.0, 240.0),
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"view3D" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    view
}

impl PlotAreaProps {
    /// Record `e` when it is one of the settings this struct carries.
    fn absorb(&mut self, e: &quick_xml::events::BytesStart) -> bool {
        match e.local_name().as_ref() {
            b"barDir" => self.bar_direction = xml_util::get_attr_str(e, b"val"),
            b"grouping" => self.grouping = xml_util::get_attr_str(e, b"val"),
            b"radarStyle" => self.radar_style = xml_util::get_attr_str(e, b"val"),
            b"ofPieType" => self.of_pie_type = xml_util::get_attr_str(e, b"val"),
            b"splitType" => self.split_type = xml_util::get_attr_str(e, b"val"),
            b"splitPos" => self.split_pos = xml_util::get_attr_str(e, b"val"),
            b"secondPieSize" => self.second_pie_size = xml_util::get_attr_str(e, b"val"),
            b"secondPiePt" => self
                .second_pie_points
                .extend(xml_util::get_attr_str(e, b"val").and_then(|v| v.parse::<usize>().ok())),
            b"serLines" => self.series_lines = true,
            b"bubbleScale" => {
                self.bubbles.scale_percent = xml_util::get_attr_str(e, b"val")
                    .and_then(|value| bar_percent(&value, 0.0, 300.0));
            }
            b"sizeRepresents" => {
                self.bubbles.by_width = xml_util::get_attr_str(e, b"val").as_deref() == Some("w");
            }
            b"showNegBubbles" => self.bubbles.show_negative = ct_boolean(e),
            b"gapWidth" => self.gap_width = xml_util::get_attr_str(e, b"val"),
            b"gapDepth" => self.gap_depth = xml_util::get_attr_str(e, b"val"),
            b"shape" => self.shape = xml_util::get_attr_str(e, b"val"),
            b"overlap" => self.overlap = xml_util::get_attr_str(e, b"val"),
            b"holeSize" => self.hole_size = xml_util::get_attr_str(e, b"val"),
            b"firstSliceAng" => self.first_slice_ang = xml_util::get_attr_str(e, b"val"),
            b"varyColors" => self.vary_colors = Some(ct_boolean(e)),
            b"axId" => self.axis_ids.extend(xml_util::get_attr_str(e, b"val")),
            _ => return false,
        }
        true
    }

    /// The band layout this element declares, as far as it declares one.
    ///
    /// Nothing is substituted for an absent or unreadable element: the caller
    /// keeps looking, and only a chart that declared nothing anywhere falls
    /// back to [`BarBandLayout::default`].
    fn bar_band_layout(&self) -> (Option<f64>, Option<f64>) {
        (
            self.gap_width
                .as_deref()
                .and_then(|value| bar_percent(value, 0.0, 500.0)),
            self.overlap
                .as_deref()
                .and_then(|value| bar_percent(value, -100.0, 100.0)),
        )
    }
}

/// Read `<c:gapWidth>`'s or `<c:overlap>`'s `val`, held to the range its type
/// allows.
///
/// `ST_GapAmount` and `ST_Overlap` are each a union of a bare integer and a
/// percentage string, so `"90"` and `"90%"` describe the same chart. Office
/// enforces the ranges itself — PowerPoint 16.0 refuses to open a file whose
/// gapWidth reads 1000 while opening 500 happily — so a value outside them
/// describes no drawable chart and the nearest bound is the closest reading of
/// what it meant.
fn bar_percent(value: &str, low: f64, high: f64) -> Option<f64> {
    value
        .trim()
        .trim_end_matches('%')
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|percent| percent.is_finite())
        .map(|percent| percent.clamp(low, high))
}

/// Read `<c:firstSliceAng>`'s `val` as degrees clockwise of twelve o'clock.
///
/// `ST_FirstSliceAng` is an unsigned integer the schema bounds to 0..360, and
/// PowerPoint's own dial offers exactly that range. A file outside it
/// describes no drawable rotation, so the nearest bound is the closest reading
/// of what it meant — the same treatment `<c:gapWidth>` gets in
/// [`bar_percent`] (issue #1429).
fn first_slice_angle_degrees(value: &str) -> Option<u32> {
    value
        .trim()
        .parse::<i64>()
        .ok()
        .map(|degrees| degrees.clamp(0, 360) as u32)
}

/// Classic Office pies darken early accent cycles and lighten later ones
/// (#2510). Native exports count value slots including gaps. They quantize
/// the interpolation to whole percentages before subtracting 70.
fn pie_palette(
    scheme: &SchemeColors<'_>,
    count: usize,
    vary: bool,
) -> Option<impl FnMut(usize) -> Color> {
    let accents: [Color; 6] = drawingml::theme_accent_palette(scheme.colors)
        .try_into()
        .ok()?;
    let steps = count / accents.len() + 2;
    // Large value caches repeat the same whole percentage over many cycles.
    // Keep only the last transformed color of each accent within this series.
    let mut shades = [None; 6];
    Some(move |index| {
        if !vary {
            return accents[0];
        }
        let cycle = index / accents.len();
        let percent = (140 * (cycle + 1) / steps) as i32 - 70;
        let slot = index % accents.len();
        if let Some((previous, color)) = shades[slot]
            && previous == percent
        {
            return color;
        }
        let transform = if percent < 0 {
            ColorTransform::Shade(f64::from(100 + percent) / 100.0)
        } else {
            ColorTransform::Tint(f64::from(100 - percent) / 100.0)
        };
        let color = drawingml::apply_color_transforms(accents[slot], &[transform]);
        shades[slot] = Some((percent, color));
        color
    })
}

/// Read a `<c:upDownBars>`. One that states no look is white going up and
/// black going down, both in a thin black outline.
fn parse_up_down_bars(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> crate::ir::ChartUpDownBars {
    use crate::ir::ChartBoxLook;
    // The text colour, black as a rule, at a twentieth and at all but one.
    let plain = |fill: Color| ChartBoxLook {
        fill: ChartAreaFill::Solid(fill),
        outline: ChartLine::Automatic,
    };
    let mut bars = crate::ir::ChartUpDownBars {
        gap_width_percent: 150.0,
        up: plain(Color::new(249, 249, 249)),
        down: plain(Color::new(63, 63, 63)),
    };
    let mut rising: bool = true;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e) | Event::Empty(ref e))
                if e.local_name().as_ref() == b"gapWidth" =>
            {
                bars.gap_width_percent = xml_util::get_attr_str(e, b"val")
                    .and_then(|value| bar_percent(&value, 0.0, 500.0))
                    .unwrap_or(150.0);
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"upBars" => rising = true,
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"downBars" => rising = false,
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"spPr" => {
                let (fill, outline) = parse_chart_area_properties(reader, scheme);
                let look: &mut ChartBoxLook = if rising { &mut bars.up } else { &mut bars.down };
                if fill != ChartAreaFill::Unspecified {
                    look.fill = fill;
                }
                look.outline = match outline {
                    ChartAreaOutline::Default => ChartLine::Automatic,
                    ChartAreaOutline::Suppressed => ChartLine::Suppressed,
                    ChartAreaOutline::Explicit { width_pt, color } => ChartLine::Explicit {
                        width_pt,
                        color,
                        alpha: None,
                    },
                };
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"upDownBars" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    bars
}

/// Parse series data from within a chart type element (e.g., `<c:barChart>`).
fn parse_chart_series(
    reader: &mut Reader<&[u8]>,
    end_tag: &[u8],
    categories: &mut Vec<String>,
    series: &mut Vec<ChartSeries>,
    plot: &mut PlotAreaProps,
    scheme: &SchemeColors<'_>,
) {
    // The series without labels of their own, which take the group's.
    let mut unlabelled: Vec<usize> = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                if e.local_name().as_ref() == b"ser" {
                    // CT_PieChart places varyColors before the first series.
                    let pie = plot.classic_pie.then_some(plot.vary_colors.unwrap_or(true));
                    let (ser, (cats, cats_format), labelled, plain) =
                        parse_single_series(reader, scheme, pie);
                    plot.plain_cells.push(plain);
                    if !labelled {
                        unlabelled.push(series.len());
                    }
                    // Use categories from first series that has them
                    if categories.is_empty() && !cats.is_empty() {
                        *categories = cats;
                        plot.category_format = cats_format;
                    }
                    series.push(ser);
                } else if e.local_name().as_ref() == b"dLbls" {
                    let labels: DataLabels = parse_data_labels(reader, scheme);
                    for index in unlabelled.drain(..) {
                        if let Some(entry) = series.get_mut(index) {
                            entry.data_labels = labels.clone();
                        }
                    }
                } else if e.local_name().as_ref() == b"hiLowLines" {
                    plot.high_low_lines = Some(parse_chart_line(reader, b"hiLowLines", scheme));
                } else if e.local_name().as_ref() == b"dropLines" {
                    plot.drop_lines = Some(parse_chart_line(reader, b"dropLines", scheme));
                } else if e.local_name().as_ref() == b"serLines" {
                    plot.series_lines = true;
                    plot.stack_lines = Some(parse_chart_line(reader, b"serLines", scheme));
                } else if e.local_name().as_ref() == b"upDownBars" {
                    plot.up_down_bars = Some(parse_up_down_bars(reader, scheme));
                } else {
                    plot.absorb(e);
                }
            }
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"hiLowLines" => {
                plot.high_low_lines = Some(ChartLine::Automatic);
            }
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"dropLines" => {
                plot.drop_lines = Some(ChartLine::Automatic);
            }
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"serLines" => {
                plot.series_lines = true;
                plot.stack_lines = Some(ChartLine::Automatic);
            }
            Ok(Event::Empty(ref e)) => {
                plot.absorb(e);
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == end_tag => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
}

/// Parse a single `<c:ser>` element and return the series data + category labels.
fn parse_single_series(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
    pie_vary_colors: Option<bool>,
) -> (
    ChartSeries,
    (Vec<String>, Option<CategoryFormat>),
    bool,
    bool,
) {
    let mut name = None;
    let mut labelled: bool = false;
    let mut values = Vec::new();
    let mut categories = Vec::new();
    let mut category_format: Option<CategoryFormat> = None;
    let mut fill: Option<Color> = None;
    let mut fill_mode = ChartFillMode::Automatic;
    let mut data_labels: DataLabels = DataLabels::default();
    // Keyed by `<c:idx>` because `<c:dPt>` entries are written only for the
    // points that override the series, and not necessarily in order.
    let mut point_fills: std::collections::BTreeMap<usize, (Option<Color>, ChartFillMode)> =
        std::collections::BTreeMap::new();
    let mut number_format: Option<String> = None;
    let mut plain_cells: bool = false;
    let mut marker_symbol: Option<MarkerSymbol> = None;
    let mut marker_style = ChartMarkerStyle::default();
    let mut line_width_pt: Option<f64> = None;
    let mut line_geometry = crate::ir::ChartStrokeGeometry::default();
    let mut line_hidden = false;
    let mut outline: Option<crate::ir::ChartSeriesOutline> = None;
    let mut area_paint: Option<crate::ir::ChartAreaPaint> = None;
    let mut x_values: Vec<f64> = Vec::new();
    let mut bubble_sizes: Vec<f64> = Vec::new();
    let mut explosion: crate::ir::ChartExplosion = crate::ir::ChartExplosion::default();
    let mut smooth: Option<bool> = None;
    let mut line_dash: Option<crate::ir::BorderLineStyle> = None;
    // Kept by point until the values are known: a point can state any index.
    let mut stated_outlines: Vec<(usize, crate::ir::ChartSeriesOutline)> = Vec::new();
    let mut point_paints: Vec<(usize, crate::ir::ChartAreaPaint)> = Vec::new();
    let mut invert_if_negative: Option<bool> = None;
    let mut trendlines: Vec<crate::ir::ChartTrendline> = Vec::new();
    let mut error_bars: Vec<crate::ir::ChartErrorBars> = Vec::new();
    let mut point_formats: Vec<(usize, String)> = Vec::new();
    let mut label_range: Vec<Option<String>> = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"tx" => name = parse_series_text(reader),
                b"bubbleSize" => bubble_sizes = parse_value_data(reader).values,
                b"cat" => (categories, category_format) = parse_category_data(reader),
                b"val" | b"yVal" => {
                    let parsed: ValueData = parse_value_data(reader);
                    values = parsed.values;
                    number_format = parsed.format_code;
                    plain_cells = parsed.states_general;
                    point_formats = parsed.point_formats;
                }
                // The series' own fill and stroke geometry. This match is flat,
                // so it would also see a `<c:spPr>` nested inside a sibling
                // element; every element that can carry one is consumed by its
                // own branch first, leaving only the series-level one here.
                b"spPr" => {
                    let properties = parse_shape_properties(reader, b"spPr", scheme);
                    fill = fill.or(properties.fill);
                    if fill_mode == ChartFillMode::Automatic {
                        fill_mode = properties.fill_mode;
                    }
                    line_width_pt = line_width_pt.or(properties.line_width_pt);
                    line_hidden = line_hidden || properties.line_suppressed;
                    area_paint = area_paint.or(properties.area_paint);
                    line_dash = line_dash.or(properties.line_dash);
                    outline = outline.or(properties.outline());
                    line_geometry.cap = line_geometry.cap.or(properties.line_geometry.cap);
                    line_geometry.join = line_geometry.join.or(properties.line_geometry.join);
                    line_geometry.miter_limit = line_geometry
                        .miter_limit
                        .or(properties.line_geometry.miter_limit);
                }
                b"dPt" => {
                    let point = parse_data_point(reader, scheme);
                    if let Some(index) = point.index {
                        if let Some(point_explosion) = point.explosion {
                            explosion.points.push((index, point_explosion));
                        }
                        if let Some(point_outline) = point.outline {
                            stated_outlines.push((index, point_outline));
                        }
                        if let Some(paint) = point.area_paint {
                            point_paints.push((index, paint));
                        }
                        if point.has_shape {
                            point_fills.insert(index, (point.fill, point.fill_mode));
                        }
                    }
                }
                // Consumed whole for the same reason as `<c:dLbls>`: the
                // marker carries an `<c:spPr>` for the symbol's own fill.
                b"marker" => (marker_symbol, marker_style) = parse_series_marker(reader, scheme),
                // Consumed whole: `<c:dLbls>` carries an `<c:spPr>` of its
                // own for the label box, which would otherwise be read as the
                // series fill.
                b"dLbls" => {
                    data_labels = parse_data_labels(reader, scheme);
                    labelled = true;
                }
                // So do these, for their own lines.
                b"trendline" => trendlines.push(parse_trendline(reader, scheme)),
                b"errBars" => error_bars.extend(parse_error_bars(reader, scheme)),
                b"datalabelsRange" => label_range = parse_label_range(reader),
                // A scatter or bubble series' X values. The first series'
                // also stand in as the chart's categories, for the plots that
                // have no X axis of their own; every series keeps its own
                // numbers, which is what an XY plot places its points by.
                b"xVal" => {
                    let (x_labels, x_format) = parse_category_data(reader);
                    let numbers: Vec<f64> = x_labels
                        .iter()
                        .map(|label| label.trim().parse::<f64>().unwrap_or(f64::NAN))
                        .collect();
                    if numbers.iter().any(|x| x.is_finite()) {
                        x_values = numbers;
                    }
                    if categories.is_empty() {
                        (categories, category_format) = (x_labels, x_format);
                    }
                }
                _ => {}
            },
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"explosion" => {
                explosion.series = explosion_fraction(e).unwrap_or(0.0);
            }
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"smooth" => {
                smooth = Some(ct_boolean(e));
            }
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"invertIfNegative" => {
                invert_if_negative = Some(ct_boolean(e));
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"ser" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    data_labels.range = label_range;
    stated_outlines.retain(|(index, _)| *index < values.len());
    let outline_count = (stated_outlines.iter().map(|(index, _)| index + 1).max()).unwrap_or(0);
    let mut point_outlines = vec![None; outline_count];
    for (index, point_outline) in stated_outlines {
        point_outlines[index] = Some(point_outline);
    }
    let point_count = point_fills.keys().last().map_or(0, |last| last + 1);
    let mut point_fill_modes = vec![ChartFillMode::Automatic; point_count];
    let mut colors = vec![None; point_count];
    let mut palette = pie_vary_colors.and_then(|vary| pie_palette(scheme, values.len(), vary));
    if let Some(paint) = &mut palette
        && fill_mode == ChartFillMode::Automatic
        && (values.len() >= 6 || pie_vary_colors == Some(false) || fill.is_some())
    {
        // Short varying pies already use the unmodified theme accents, unless
        // an outline color would otherwise be mistaken for the series fill.
        colors.resize(point_count.max(values.len()), None);
        for (index, color) in colors.iter_mut().take(values.len()).enumerate() {
            *color = Some(paint(index));
        }
    }
    for (index, (color, mode)) in point_fills {
        // On a classic pie, a point's own spPr starts a new fill decision.
        // Even an outline-only spPr restores automatic paint over series noFill.
        if let Some(paint) = &mut palette
            && mode == ChartFillMode::Automatic
            && index < values.len()
        {
            colors[index] = Some(paint(index));
            point_fill_modes[index] = ChartFillMode::Explicit;
        } else {
            colors[index] = color;
            point_fill_modes[index] = mode;
        }
    }

    if data_labels.number_format.is_none() && !data_labels.is_empty() {
        let mut positions: HashMap<usize, usize> = HashMap::new();
        for (at, own) in data_labels.points.iter().enumerate() {
            positions.entry(own.index).or_insert(at);
        }
        for (index, code) in point_formats {
            let at: usize = *positions.entry(index).or_insert_with(|| {
                data_labels.points.push(crate::ir::PointDataLabel {
                    index,
                    ..Default::default()
                });
                data_labels.points.len() - 1
            });
            data_labels.points[at].number_format = Some(code);
        }
    }
    // In order, the first of each index standing: `DataLabels::point`.
    data_labels.points.sort_by_key(|point| point.index);
    data_labels.points.dedup_by_key(|point| point.index);

    (
        ChartSeries {
            x_values,
            bubble_sizes,
            line_hidden,
            legend_hidden: false,
            outline,
            area_paint,
            smooth,
            line_dash,
            point_outlines,
            point_paints,
            invert_if_negative,
            trendlines,
            error_bars,
            name,
            values,
            fill,
            fill_mode,
            point_fills: colors,
            point_fill_modes,
            data_labels,
            number_format,
            // Filled in by the caller, which knows the family element this
            // series was read inside (issue #1067).
            plot_type: None,
            value_axis: ChartValueAxisRole::Primary,
            marker_symbol,
            marker_style,
            line_width_pt,
            line_geometry,
            explosion,
            style_look: None,
            drawn: None,
        },
        (categories, category_format),
        labelled,
        plain_cells,
    )
}

/// An element's `val` as a number.
fn stated_number(e: &quick_xml::events::BytesStart<'_>) -> Option<f64> {
    parse_finite(xml_util::get_attr_str(e, b"val")?.trim())
}

/// An element's `val` as a fraction of the chart, unless it lies far outside.
fn stated_fraction(e: &quick_xml::events::BytesStart<'_>) -> Option<f64> {
    stated_number(e).filter(|fraction| fraction.abs() <= MAX_LAYOUT_FRACTION)
}

/// Read a `<c:trendline>`, consuming it whole.
fn parse_trendline(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> crate::ir::ChartTrendline {
    use crate::ir::ChartTrendKind;
    let mut trend = crate::ir::ChartTrendline::default();
    let mut kind = String::new();
    let mut order: u8 = 2;
    let mut period: u16 = 2;
    let mut in_name = false;
    let mut name = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"name" => in_name = true,
                b"spPr" => {
                    let properties = parse_shape_properties(reader, b"spPr", scheme);
                    trend.line = properties.line();
                    trend.dash = properties.line_dash;
                    trend.cap = properties.line_geometry.cap;
                }
                b"trendlineLbl" => trend.label = parse_trendline_label(reader, scheme),
                _ => {}
            },
            Ok(Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"trendlineType" => {
                    kind = xml_util::get_attr_str(e, b"val").unwrap_or_default();
                }
                b"order" => order = stated_number(e).map_or(order, |value| value as u8),
                b"period" => period = stated_number(e).map_or(period, |value| value as u16),
                b"forward" => trend.forward = stated_number(e).unwrap_or(0.0),
                b"backward" => trend.backward = stated_number(e).unwrap_or(0.0),
                b"intercept" => trend.intercept = stated_number(e),
                b"dispRSqr" => trend.show_r_squared = ct_boolean(e),
                b"dispEq" => trend.show_equation = ct_boolean(e),
                _ => {}
            },
            Ok(Event::Text(ref text)) if in_name => {
                if let Ok(value) = text.xml_content(OOXML_XML_VERSION) {
                    name.push_str(value.as_ref());
                }
            }
            Ok(Event::GeneralRef(ref reference)) if in_name => {
                if let Some(value) = xml_util::decode_general_ref(reference) {
                    name.push_str(&value);
                }
            }
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"name" => in_name = false,
                b"trendline" => break,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    trend.name = Some(name).filter(|name| !name.is_empty());
    trend.kind = match kind.as_str() {
        "exp" => ChartTrendKind::Exponential,
        "log" => ChartTrendKind::Logarithmic,
        "power" => ChartTrendKind::Power,
        "poly" => ChartTrendKind::Polynomial(order),
        "movingAvg" => ChartTrendKind::MovingAverage(period),
        _ => ChartTrendKind::Linear,
    };
    trend
}

/// Read a `<c:trendlineLbl>`, consuming it whole.
fn parse_trendline_label(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> crate::ir::ChartTrendLabel {
    let mut label = crate::ir::ChartTrendLabel::default();
    let (mut x, mut y): (Option<f64>, Option<f64>) = (None, None);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"spPr" => xml_util::skip_element(reader, b"spPr"),
                b"tx" => xml_util::skip_element(reader, b"tx"),
                b"txPr" => {
                    (label.typeface, label.text_style) = parse_chart_text_style(reader, scheme);
                }
                _ => {}
            },
            Ok(Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"x" => x = stated_fraction(e),
                b"y" => y = stated_fraction(e),
                b"numFmt" => label.number_format = explicit_format_code(e),
                _ => {}
            },
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"trendlineLbl" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    label.offset = x.zip(y);
    label
}

/// Read a `<c:errBars>`, consuming it whole.
fn parse_error_bars(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> Option<crate::ir::ChartErrorBars> {
    use crate::ir::ChartErrorAmount;
    let mut along_x = false;
    let mut kind = String::new();
    let mut sides = String::new();
    let mut no_end_cap = false;
    let mut amount: f64 = 0.0;
    let (mut plus, mut minus): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    let mut line = ChartLine::Automatic;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"plus" => plus = parse_value_data(reader).values,
                b"minus" => minus = parse_value_data(reader).values,
                b"spPr" => line = parse_shape_properties(reader, b"spPr", scheme).line(),
                _ => {}
            },
            Ok(Event::Empty(ref e)) => {
                let stated = || xml_util::get_attr_str(e, b"val").unwrap_or_default();
                match e.local_name().as_ref() {
                    b"errDir" => along_x = stated() == "x",
                    b"errBarType" => sides = stated(),
                    b"errValType" => kind = stated(),
                    b"noEndCap" => no_end_cap = ct_boolean(e),
                    b"val" => amount = stated_number(e).unwrap_or(0.0),
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"errBars" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    Some(crate::ir::ChartErrorBars {
        along_x,
        plus: sides != "minus",
        minus: sides != "plus",
        amount: match kind.as_str() {
            "cust" => ChartErrorAmount::Custom { plus, minus },
            "percentage" => ChartErrorAmount::Percentage(amount),
            "stdDev" => ChartErrorAmount::StandardDeviation(amount),
            "stdErr" => ChartErrorAmount::StandardError,
            "fixedVal" => ChartErrorAmount::Fixed(amount),
            _ => return None,
        },
        no_end_cap,
        line,
    })
}

/// The width of an `<a:ln>` that states a colour but no `w`: Office's
/// 9525 EMU hairline.
const DEFAULT_SERIES_OUTLINE_PT: f64 = 0.75;

/// Read a `<c:dLbls>` element, consuming it whole.
///
/// `CT_DLbls` is `dLbl*` followed by the group-level settings, and a per-point
/// `<c:dLbl>` repeats the same `showVal`/`showCatName`/… names. This loop
/// matches on local name alone, so each `<c:dLbl>` is consumed whole by
/// [`parse_point_data_label`] and kept as that point's override; read flat, a
/// single point's override would become the series default whenever the
/// group-level settings are absent.
fn parse_data_labels(reader: &mut Reader<&[u8]>, scheme: &SchemeColors<'_>) -> DataLabels {
    let mut labels = DataLabels::default();
    let mut in_separator: bool = false;
    let mut separator = String::new();
    // `<c:dLblPos>` is optional; `None` here means the grouping's default is
    // applied later, once the plot family is known (issue #901).
    let mut stated_position: Option<DataLabelPosition> = None;
    let mut extension = LabelExtension::default();
    let (mut leaders, mut leaders_hidden): (bool, bool) = (false, false);
    let mut leader_style: Option<crate::ir::ChartSeriesOutline> = None;

    loop {
        let event = reader.read_event();
        match event {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"dLbl" if matches!(event, Ok(Event::Start(_))) => {
                    labels.points.push(parse_point_data_label(reader, scheme));
                }
                b"spPr" if matches!(event, Ok(Event::Start(_))) => {
                    labels.frame = parse_shape_properties(reader, b"spPr", scheme).label_frame();
                }
                b"extLst" if matches!(event, Ok(Event::Start(_))) => {
                    extension = parse_label_extension(reader);
                }
                b"showLeaderLines" => leaders = ct_boolean(e),
                b"leaderLines" if matches!(event, Ok(Event::Start(_))) => {
                    let line = parse_shape_properties(reader, b"leaderLines", scheme);
                    leaders_hidden = line.line_suppressed;
                    leader_style = line.outline();
                }
                b"showVal" => labels.show_value = ct_boolean(e),
                b"showCatName" => labels.show_category = ct_boolean(e),
                b"showSerName" => labels.show_series = ct_boolean(e),
                b"showPercent" => labels.show_percent = ct_boolean(e),
                b"numFmt" => labels.number_format = unlinked_format_code(e),
                b"dLblPos" => {
                    stated_position = xml_util::get_attr_str(e, b"val")
                        .as_deref()
                        .and_then(data_label_position_for);
                }
                b"separator" => in_separator = true,
                // Only the group-level `c:txPr` reaches here — a per-point
                // `<c:dLbl>` is consumed whole above.
                b"txPr" => {
                    (labels.typeface, labels.text_style) = parse_chart_text_style(reader, scheme);
                }
                _ => {}
            },
            Ok(Event::Text(ref text)) if in_separator => {
                if let Ok(value) = text.xml_content(OOXML_XML_VERSION) {
                    separator.push_str(value.as_ref());
                }
            }
            Ok(Event::GeneralRef(ref reference)) if in_separator => {
                if let Some(value) = xml_util::decode_general_ref(reference) {
                    separator.push_str(&value);
                }
            }
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"separator" => in_separator = false,
                b"dLbls" => break,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    extension.shape(&mut labels.frame);
    labels.show_range = extension.show_range.unwrap_or(false);
    if leaders && !leaders_hidden {
        labels.leader_lines = leader_style.or(Some(crate::ir::ChartSeriesOutline {
            width_pt: LEADER_LINE_PT,
            color: Color::black(),
            alpha: None,
        }));
    }
    if !separator.is_empty() {
        labels.separator = separator;
        labels.separator_stated = true;
    }
    // A position the part did not state is settled by the grouping, which the
    // caller knows; `Center` stands in until then and matches the stacked
    // default, so only a clustered plot has to override it.
    if let Some(position) = stated_position {
        labels.position = position;
        labels.position_stated = true;
    }
    labels
}

/// The weight of a leader line that states none.
const LEADER_LINE_PT: f64 = 0.5;

/// What the Office 2013 extension of a `<c:dLbl>` or `<c:dLbls>` adds.
#[derive(Default)]
struct LabelExtension {
    /// `<c15:spPr><a:prstGeom>` and its adjustments.
    geometry: Option<(String, Vec<f64>)>,
    /// `<c15:layout>`'s width and height, as fractions of the chart's.
    size: Option<(f64, f64)>,
    /// `<c15:showDataLabelsRange>`.
    show_range: Option<bool>,
    /// `<c15:dlblFTEntry>`: the text of the cell each field names, by its id.
    cells: Vec<(String, String)>,
}

impl LabelExtension {
    /// Give a label's box the outline stated here.
    fn shape(&mut self, frame: &mut Option<crate::ir::DataLabelFrame>) {
        if let (Some(frame), Some((preset, adjust))) = (frame, self.geometry.take()) {
            frame.preset = Some(preset);
            frame.adjust = adjust;
        }
    }
}

/// Which text of a field's cell is being read.
#[derive(Clone, Copy, PartialEq)]
enum LabelCellPart {
    None,
    Id,
    Text,
}

/// Read a label's `<c:extLst>`, whose start tag was read.
fn parse_label_extension(reader: &mut Reader<&[u8]>) -> LabelExtension {
    let mut extension = LabelExtension::default();
    let mut part = LabelCellPart::None;
    let (mut width, mut height): (Option<f64>, Option<f64>) = (None, None);
    let number = |e: &quick_xml::events::BytesStart<'_>| {
        stated_fraction(e).filter(|fraction| *fraction > 0.0)
    };
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"prstGeom" => {
                    extension.geometry =
                        xml_util::get_attr_str(e, b"prst").map(|preset| (preset, Vec::new()));
                }
                b"gd" => {
                    if let (Some((_, adjust)), Some(value)) = (
                        extension.geometry.as_mut(),
                        xml_util::get_attr_str(e, b"fmla")
                            .and_then(|formula| parse_finite(formula.strip_prefix("val ")?)),
                    ) {
                        adjust.push(value);
                    }
                }
                b"w" => width = number(e),
                b"h" => height = number(e),
                b"showDataLabelsRange" => extension.show_range = Some(ct_boolean(e)),
                b"txfldGUID" => part = LabelCellPart::Id,
                b"v" => part = LabelCellPart::Text,
                b"dlblFTEntry" if extension.cells.len() < MAX_RICH_RUNS => {
                    extension.cells.push(Default::default());
                }
                _ => {}
            },
            Ok(Event::Text(ref text)) => {
                if let (Some(cell), Ok(value)) = (
                    extension.cells.last_mut(),
                    text.xml_content(OOXML_XML_VERSION),
                ) {
                    match part {
                        LabelCellPart::Id => cell.0.push_str(value.trim()),
                        LabelCellPart::Text => cell.1.push_str(&value),
                        LabelCellPart::None => {}
                    }
                }
            }
            Ok(Event::GeneralRef(ref reference)) if part == LabelCellPart::Text => {
                if let Some(cell) = extension.cells.last_mut() {
                    cell.1.extend(xml_util::decode_general_ref(reference));
                }
            }
            Ok(Event::End(ref e)) if matches!(e.local_name().as_ref(), b"txfldGUID" | b"v") => {
                part = LabelCellPart::None;
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"extLst" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    extension.size = width.zip(height);
    extension
}

/// Read a label's `<c:layout>`: how far it was moved, and whether that counts
/// from the chart's edges.
fn parse_label_offset(reader: &mut Reader<&[u8]>) -> (Option<(f64, f64)>, (bool, bool)) {
    let mut from_edge: (bool, bool) = (false, false);
    let (mut x, mut y): (Option<f64>, Option<f64>) = (None, None);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                let edge: bool = xml_util::get_attr_str(e, b"val").as_deref() == Some("edge");
                let value: Option<f64> = stated_fraction(e);
                match e.local_name().as_ref() {
                    b"xMode" => from_edge.0 = edge,
                    b"yMode" => from_edge.1 = edge,
                    b"x" => x = value,
                    b"y" => y = value,
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"layout" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let offset = (x.is_some() || y.is_some()).then(|| (x.unwrap_or(0.0), y.unwrap_or(0.0)));
    (offset, from_edge)
}

/// Read one per-point `<c:dLbl>`, consuming it whole.
///
/// Its custom `<c:tx><c:rich>` text replaces the generated label, with each
/// `<a:fld>` field standing for the point's own value of it; its show flags
/// and `<c:delete>` override the series' for that point alone. Skipping the
/// element printed the series' generated label where Excel prints the
/// custom text.
fn parse_point_data_label(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> crate::ir::PointDataLabel {
    use crate::ir::{DataLabelLook, DataLabelRun, PointDataLabel};
    let mut extension = LabelExtension::default();
    // The run properties of the custom text: the first run's over the
    // paragraph's.
    let mut run_style: Option<ChartTextStyle> = None;
    let mut in_run_properties = false;
    let mut point = PointDataLabel::default();
    let mut runs: Vec<DataLabelRun> = Vec::new();
    let mut in_rich = false;
    let mut in_t = false;
    let mut field: Option<String> = None;
    let mut paragraphs = 0usize;
    loop {
        let event = reader.read_event();
        match event {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                let is_start = matches!(event, Ok(Event::Start(_)));
                let local = e.local_name();
                match local.as_ref() {
                    b"idx" if !in_rich => {
                        point.index = xml_util::get_attr_str(e, b"val")
                            .and_then(|value| value.parse().ok())
                            .unwrap_or(0);
                    }
                    b"delete" if !in_rich => point.deleted = ct_boolean(e),
                    b"showVal" => point.show_value = Some(ct_boolean(e)),
                    b"showCatName" => point.show_category = Some(ct_boolean(e)),
                    b"showSerName" => point.show_series = Some(ct_boolean(e)),
                    b"showPercent" => point.show_percent = Some(ct_boolean(e)),
                    b"spPr" if is_start && !in_rich => {
                        point.look.get_or_insert_default().frame =
                            parse_shape_properties(reader, b"spPr", scheme).label_frame();
                    }
                    b"txPr" if is_start && !in_rich => {
                        let (typeface, text_style) = parse_chart_text_style(reader, scheme);
                        let look: &mut DataLabelLook = point.look.get_or_insert_default();
                        (look.typeface, look.text_style) = (typeface, text_style);
                    }
                    b"layout" if is_start && !in_rich => {
                        (point.offset, point.offset_from_edge) = parse_label_offset(reader);
                    }
                    b"extLst" if is_start && !in_rich => extension = parse_label_extension(reader),
                    b"dLblPos" if !in_rich => {
                        point.position = xml_util::get_attr_str(e, b"val")
                            .as_deref()
                            .and_then(data_label_position_for);
                    }
                    b"defRPr" | b"rPr" if in_rich && runs.is_empty() => {
                        let mut own = ChartTextStyle::default();
                        read_def_rpr_into(e, &mut own);
                        let style: &mut ChartTextStyle = run_style.get_or_insert_default();
                        style.size_pt = own.size_pt.or(style.size_pt);
                        style.bold = own.bold.or(style.bold);
                        in_run_properties = is_start;
                    }
                    // Their colours aren't the text's.
                    b"ln" | b"effectLst" | b"effectDag" | b"highlight" | b"uLn" | b"uFill"
                        if is_start && in_rich && in_run_properties =>
                    {
                        xml_util::skip_element(reader, local.as_ref());
                    }
                    b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                        if in_rich && in_run_properties =>
                    {
                        let parsed = if is_start {
                            drawingml::parse_color_from_start(reader, e, scheme)
                        } else {
                            drawingml::parse_color_from_empty(e, scheme)
                        };
                        if let (Some(style), Some(color)) = (run_style.as_mut(), parsed.color) {
                            style.color = Some(color);
                        }
                    }
                    b"rich" if is_start => {
                        in_rich = true;
                        point.runs = read_rich_runs(&mut reader.clone(), scheme);
                    }
                    b"p" if in_rich && is_start => {
                        if paragraphs > 0 {
                            runs.push(DataLabelRun::Text(" ".to_string()));
                        }
                        paragraphs += 1;
                    }
                    b"fld" if in_rich && is_start => {
                        field = Some(xml_util::get_attr_str(e, b"type").unwrap_or_default());
                    }
                    b"t" if in_rich && is_start => in_t = true,
                    // Anything else is read past.
                    _ if is_start && !in_rich && local.as_ref() != b"tx" => {
                        let name = e.name().as_ref().to_vec();
                        let _ = reader.read_to_end(quick_xml::name::QName(&name));
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(ref text)) if in_t => {
                if let Ok(value) = text.xml_content(OOXML_XML_VERSION)
                    && field.is_none()
                {
                    runs.push(DataLabelRun::Text(value.to_string()));
                }
            }
            Ok(Event::GeneralRef(ref reference)) if in_t => {
                if let Some(value) = xml_util::decode_general_ref(reference)
                    && field.is_none()
                {
                    runs.push(DataLabelRun::Text(value));
                }
            }
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"t" => in_t = false,
                b"fld" => {
                    if let Some(kind) = field.take() {
                        runs.push(DataLabelRun::Field(kind));
                    }
                }
                b"defRPr" | b"rPr" => in_run_properties = false,
                b"rich" => in_rich = false,
                b"dLbl" if !in_rich => break,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    if paragraphs > 0 {
        point.text = Some(runs);
    }
    if let Some(style) = run_style {
        let look: &mut DataLabelLook = point.look.get_or_insert_default();
        look.text_style.size_pt = style.size_pt.or(look.text_style.size_pt);
        look.text_style.bold = style.bold.or(look.text_style.bold);
        look.text_style.color = style.color.or(look.text_style.color);
    }
    if let Some(look) = point.look.as_mut() {
        extension.shape(&mut look.frame);
    }
    point.size = extension.size;
    point.show_range = extension.show_range;
    // A field that names a cell prints that cell's text.
    for run in &mut point.runs {
        if let DataLabelRun::Field(kind) = &run.content
            && let Some(id) = kind.strip_prefix("CELLREF")
            && let Some((_, text)) = extension.cells.iter().find(|(own, _)| own == id)
        {
            run.content = DataLabelRun::Text(text.clone());
        }
    }
    point
}

/// `<c:dLblPos val>` as ECMA-376 §21.2.2.49 names the positions. `bestFit`
/// is not mapped: it describes a placement this renderer does not draw, and
/// guessing one would move a label the file did not ask to move. `t`, `b`,
/// `l` and `r` place a line or scatter point's label beside the point.
fn data_label_position_for(value: &str) -> Option<DataLabelPosition> {
    match value {
        "ctr" => Some(DataLabelPosition::Center),
        "outEnd" => Some(DataLabelPosition::OutsideEnd),
        "inEnd" => Some(DataLabelPosition::InsideEnd),
        "inBase" => Some(DataLabelPosition::InsideBase),
        "l" => Some(DataLabelPosition::Left),
        "r" => Some(DataLabelPosition::Right),
        "t" => Some(DataLabelPosition::Above),
        "b" => Some(DataLabelPosition::Below),
        _ => None,
    }
}

/// Read a series marker's symbol, size, and independent shape styling.
///
/// Consumed whole whether or not it names one this renderer draws: the element
/// carries an `<c:spPr>` for the symbol's own fill, which the flat series loop
/// would otherwise read as the series fill.
///
/// The `<c:marker val="1"/>` that sits beside the `<c:ser>` elements of a
/// `<c:lineChart>` is a different element — `CT_Boolean`, saying whether the
/// family shows markers at all — and never reaches here, being empty.
fn parse_series_marker(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> (Option<MarkerSymbol>, ChartMarkerStyle) {
    let mut symbol: Option<MarkerSymbol> = None;
    let mut style = ChartMarkerStyle::default();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if e.local_name().as_ref() == b"symbol" =>
            {
                symbol = xml_util::get_attr_str(e, b"val")
                    .as_deref()
                    .and_then(marker_symbol_for);
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if e.local_name().as_ref() == b"size" =>
            {
                style.size_pt = xml_util::get_attr_str(e, b"val")
                    .and_then(|v| v.parse::<u8>().ok())
                    .filter(|v| (2..=72).contains(v))
                    .map(f64::from);
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"spPr" => {
                parse_marker_properties(reader, scheme, &mut style);
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"marker" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    (symbol, style)
}

/// Marker fill and outline are separate paints; neither may leak into the
/// series colour or into the other paint when the first is absent.
fn parse_marker_properties(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
    style: &mut ChartMarkerStyle,
) {
    let mut in_line = false;
    let mut in_solid_fill = false;
    loop {
        let event = reader.read_event();
        let starts_line = matches!(&event, Ok(Event::Start(e)) if e.local_name().as_ref() == b"ln");
        match event {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if e.local_name().as_ref() == b"ln" =>
            {
                in_line = starts_line;
                style.line = ChartLine::Explicit {
                    width_pt: stated_line_width_pt(e),
                    color: None,
                    alpha: None,
                };
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if e.local_name().as_ref() == b"noFill" =>
            {
                if in_line {
                    style.line = ChartLine::Suppressed;
                } else {
                    style.fill_mode = ChartFillMode::Suppressed;
                }
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"solidFill" => {
                in_solid_fill = true;
                if !in_line {
                    style.fill_mode = ChartFillMode::Explicit;
                }
            }
            Ok(Event::Start(ref e))
                if in_solid_fill
                    && matches!(
                        e.local_name().as_ref(),
                        b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                    ) =>
            {
                let parsed = drawingml::parse_color_from_start(reader, e, scheme);
                set_marker_paint(style, in_line, parsed.color, parsed.alpha);
            }
            Ok(Event::Empty(ref e))
                if in_solid_fill
                    && matches!(
                        e.local_name().as_ref(),
                        b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                    ) =>
            {
                let parsed = drawingml::parse_color_from_empty(e, scheme);
                set_marker_paint(style, in_line, parsed.color, parsed.alpha);
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"solidFill" => {
                in_solid_fill = false
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"ln" => in_line = false,
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"spPr" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
}

fn set_marker_paint(
    style: &mut ChartMarkerStyle,
    in_line: bool,
    color: Option<Color>,
    alpha: Option<f64>,
) {
    if in_line {
        if let ChartLine::Explicit {
            color: line_color,
            alpha: line_alpha,
            ..
        } = &mut style.line
        {
            *line_color = color;
            *line_alpha = alpha;
        }
    } else {
        style.fill = color;
        style.fill_alpha = alpha;
    }
}

/// `<c:symbol val>` as ECMA-376 §21.2.3.29 `ST_MarkerStyle` names the symbols.
///
/// `auto` is the file asking for the automatic symbol, so it maps to `None`
/// like an absent element. `picture` maps there too, for want of a shape to
/// draw it as: the automatic cycle at least keeps adjacent series apart, where
/// substituting one named symbol for another would state something the file
/// did not.
fn marker_symbol_for(value: &str) -> Option<MarkerSymbol> {
    match value {
        "none" => Some(MarkerSymbol::Off),
        "circle" => Some(MarkerSymbol::Circle),
        "diamond" => Some(MarkerSymbol::Diamond),
        "square" => Some(MarkerSymbol::Square),
        "triangle" => Some(MarkerSymbol::Triangle),
        "x" => Some(MarkerSymbol::Cross),
        "star" => Some(MarkerSymbol::Star),
        "plus" => Some(MarkerSymbol::Plus),
        "dot" => Some(MarkerSymbol::Dot),
        "dash" => Some(MarkerSymbol::Dash),
        _ => None,
    }
}

/// What one `<c:dPt>` states.
struct DataPoint {
    index: Option<usize>,
    /// Whether it carries an `<c:spPr>`. A point with no shape properties
    /// inherits the series fill unchanged.
    has_shape: bool,
    fill: Option<Color>,
    fill_mode: ChartFillMode,
    area_paint: Option<crate::ir::ChartAreaPaint>,
    outline: Option<crate::ir::ChartSeriesOutline>,
    /// `<c:explosion>`, as a fraction of the radius.
    explosion: Option<f64>,
}

/// A number an attribute states. `inf` and `NaN` parse as numbers in Rust,
/// but no length or angle written from one is valid Typst.
fn parse_finite(raw: &str) -> Option<f64> {
    raw.parse::<f64>().ok().filter(|value| value.is_finite())
}

/// `<c:explosion val>` (a percentage of the radius) as a fraction.
fn explosion_fraction(e: &quick_xml::events::BytesStart) -> Option<f64> {
    xml_util::get_attr_str(e, b"val")
        .and_then(|val| parse_finite(&val))
        .filter(|val| val.is_finite())
        .map(|val| val.clamp(0.0, 400.0) / 100.0)
}

fn parse_data_point(reader: &mut Reader<&[u8]>, scheme: &SchemeColors<'_>) -> DataPoint {
    let mut index: Option<usize> = None;
    let mut has_shape = false;
    let mut fill: Option<Color> = None;
    let mut fill_mode = ChartFillMode::Automatic;
    let mut explosion: Option<f64> = None;
    let mut outline: Option<crate::ir::ChartSeriesOutline> = None;
    let mut area_paint: Option<crate::ir::ChartAreaPaint> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"explosion" => {
                explosion = explosion_fraction(e);
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"spPr" => {
                has_shape = true;
                let properties = parse_shape_properties(reader, b"spPr", scheme);
                outline = outline.or(properties.outline());
                area_paint = area_paint.or(properties.area_paint);
                fill = fill.or(match properties.area_paint {
                    // The plain colour of a point filled with a gradient.
                    Some(crate::ir::ChartAreaPaint::Gradient(gradient)) => Some(gradient.start),
                    _ => properties.fill,
                });
                if fill_mode == ChartFillMode::Automatic {
                    fill_mode = match properties.area_paint {
                        Some(_) => ChartFillMode::Explicit,
                        None => properties.fill_mode,
                    };
                }
            }
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"spPr" => has_shape = true,
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if e.local_name().as_ref() == b"idx" =>
            {
                // Per-point paints address the same slots as the value cache.
                index = xml_util::get_attr_str(e, b"val")
                    .and_then(|val| val.parse().ok())
                    .filter(|&idx| idx < MAX_CHART_CACHE_POINTS);
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"dPt" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    DataPoint {
        index,
        has_shape,
        fill,
        fill_mode,
        outline,
        area_paint,
        explosion,
    }
}

/// Read an `<a:ln>` nested anywhere up to `end_tag` into the stroke it states.
///
/// Returns `None` when the element carries no `<a:ln>` at all, which is the
/// difference between "use the automatic line" and "use this one".
fn parse_chart_line(
    reader: &mut Reader<&[u8]>,
    end_tag: &[u8],
    scheme: &SchemeColors<'_>,
) -> ChartLine {
    let mut saw_line: bool = false;
    let mut suppressed: bool = false;
    let mut width_pt: Option<f64> = None;
    let mut color: Option<Color> = None;
    let mut alpha: Option<f64> = None;
    let mut in_line: bool = false;
    let mut in_solid_fill: bool = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if e.local_name().as_ref() == b"ln" =>
            {
                in_line = true;
                saw_line = true;
                width_pt = width_pt.or_else(|| stated_line_width_pt(e));
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if in_line && e.local_name().as_ref() == b"noFill" =>
            {
                suppressed = true;
            }
            Ok(Event::Start(ref e)) if in_line && e.local_name().as_ref() == b"solidFill" => {
                in_solid_fill = true;
            }
            // A horizontal line shows the start of a gradient that runs down
            // the page, which is how the chart styles write them.
            Ok(Event::Start(ref e)) if in_line && e.local_name().as_ref() == b"gradFill" => {
                if let (Some(gradient), None) = (parse_gradient(reader, scheme), color) {
                    color = Some(gradient.start);
                    alpha = Some(gradient.stop_opacities.0).filter(|opacity| *opacity < 1.0);
                }
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"solidFill" => {
                in_solid_fill = false;
            }
            Ok(Event::Start(ref e))
                if in_solid_fill
                    && matches!(
                        e.local_name().as_ref(),
                        b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                    ) =>
            {
                let parsed = drawingml::parse_color_from_start(reader, e, scheme);
                if color.is_none() {
                    color = parsed.color;
                    alpha = parsed.alpha;
                }
            }
            Ok(Event::Empty(ref e))
                if in_solid_fill
                    && matches!(
                        e.local_name().as_ref(),
                        b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                    ) =>
            {
                let parsed = drawingml::parse_color_from_empty(e, scheme);
                if color.is_none() {
                    color = parsed.color;
                    alpha = parsed.alpha;
                }
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"ln" => {
                in_line = false;
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == end_tag => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    if !saw_line {
        ChartLine::Automatic
    } else if suppressed {
        ChartLine::Suppressed
    } else {
        ChartLine::Explicit {
            width_pt,
            color,
            alpha,
        }
    }
}

/// What a `<c:spPr>` says about the shape it belongs to.
#[derive(Debug, Clone, Copy, Default)]
struct ShapeProperties {
    /// Only shape-level fill declarations affect filled marks. A line's fill
    /// can still supply its colour without changing shape-fill inheritance.
    fill_mode: ChartFillMode,
    /// The first `<a:solidFill>` colour anywhere inside, which for a line
    /// series is the one nested in its `<a:ln>` — that is where a line states
    /// its colour.
    fill: Option<Color>,
    /// The width `<a:ln w="…">` states, in points. `None` when the element
    /// carries no `<a:ln>`, or one that names no usable width.
    line_width_pt: Option<f64>,
    line_geometry: crate::ir::ChartStrokeGeometry,
    /// `<a:ln><a:noFill/>`: the line itself is switched off.
    line_suppressed: bool,
    /// The colour `<a:ln><a:solidFill>` states, with its opacity.
    line_color: Option<(Color, Option<f64>)>,
    /// `<a:ln><a:prstDash>`.
    line_dash: Option<crate::ir::BorderLineStyle>,
    /// The shape's own fill, where a plain colour does not say it all.
    area_paint: Option<crate::ir::ChartAreaPaint>,
}

impl ShapeProperties {
    /// The shape's line, for an element that is one.
    fn line(&self) -> ChartLine {
        if self.line_suppressed {
            ChartLine::Suppressed
        } else if self.line_color.is_none() && self.line_width_pt.is_none() {
            ChartLine::Automatic
        } else {
            ChartLine::Explicit {
                width_pt: self.line_width_pt,
                color: self.line_color.map(|(color, _)| color),
                alpha: self.line_color.and_then(|(_, alpha)| alpha),
            }
        }
    }

    /// The box these properties draw around a data label, if they paint one.
    fn label_frame(&self) -> Option<crate::ir::DataLabelFrame> {
        let frame = crate::ir::DataLabelFrame {
            fill: self
                .fill
                .filter(|_| self.fill_mode == ChartFillMode::Explicit),
            outline: self.outline(),
            ..Default::default()
        };
        (frame.fill.is_some() || frame.outline.is_some()).then_some(frame)
    }

    /// The outline the shape states with a colour of its own.
    fn outline(&self) -> Option<crate::ir::ChartSeriesOutline> {
        self.line_color
            .filter(|_| !self.line_suppressed)
            .map(|(color, alpha)| crate::ir::ChartSeriesOutline {
                width_pt: self.line_width_pt.unwrap_or(DEFAULT_SERIES_OUTLINE_PT),
                color,
                alpha,
            })
    }
}

/// The ends of an `<a:gradFill>` whose start tag was read.
fn parse_gradient(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> Option<crate::ir::ChartAreaGradient> {
    let mut stop: Option<f64> = None;
    let mut stops: Vec<(f64, Color, f64)> = Vec::new();
    let mut path: Option<crate::ir::GradientPathShape> = None;
    let mut focus: (f32, f32) = (0.5, 0.5);
    let mut angle_deg: f64 = 0.0;
    loop {
        let event = reader.read_event();
        let mut color: Option<drawingml::ParsedColor> = None;
        match &event {
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().as_ref() {
                b"gs" => {
                    stop = xml_util::get_attr_str(e, b"pos")
                        .and_then(|pos| parse_finite(&pos))
                        .map(|pos| pos / 100_000.0);
                }
                b"lin" => {
                    angle_deg = xml_util::get_attr_str(e, b"ang")
                        .and_then(|ang| parse_finite(&ang))
                        .map_or(0.0, |ang| (ang / 60_000.0) % 360.0);
                }
                b"path" => path = Some(gradient_path_shape(e)),
                b"fillToRect" => focus = gradient_focus_of(e),
                b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr" => {
                    color = Some(if matches!(event, Ok(Event::Start(_))) {
                        drawingml::parse_color_from_start(reader, e, scheme)
                    } else {
                        drawingml::parse_color_from_empty(e, scheme)
                    });
                }
                _ => {}
            },
            Ok(Event::End(e)) if e.local_name().as_ref() == b"gradFill" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        if let Some(parsed) = color
            && let (Some(pos), Some(color)) = (stop, parsed.color)
        {
            stops.push((pos, color, gradient_opacity(parsed.alpha)));
        }
    }
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (first, last) = (stops.first()?, stops.last()?);
    Some(crate::ir::ChartAreaGradient {
        start: first.1,
        end: last.1,
        path,
        focus,
        angle_deg,
        stop_positions: flat_ends(&stops),
        stop_opacities: (first.2, last.2),
        middle: middle_stops(&stops),
    })
}

/// What `<a:path path="…">` spreads outwards as.
fn gradient_path_shape(element: &BytesStart<'_>) -> crate::ir::GradientPathShape {
    use crate::ir::GradientPathShape;
    match xml_util::get_attr_str(element, b"path").as_deref() {
        Some("circle") => GradientPathShape::Circle,
        Some("rect") => GradientPathShape::Rectangle,
        _ => GradientPathShape::Shape,
    }
}

/// The middle of `<a:fillToRect>`, whose sides are stated as insets, in shares
/// of the width and the height.
fn gradient_focus_of(element: &BytesStart<'_>) -> (f32, f32) {
    let inset = |name: &[u8]| -> f64 {
        xml_util::get_attr_str(element, name)
            .and_then(|share| parse_finite(&share))
            .map_or(0.0, |share| (share / 100_000.0).clamp(0.0, 1.0))
    };
    let middle =
        |near: &[u8], far: &[u8]| ((inset(near) + 1.0 - inset(far)) / 2.0).clamp(0.0, 1.0) as f32;
    (middle(b"l", b"r"), middle(b"t", b"b"))
}

/// Whether two stops of a gradient paint alike.
fn same_stop(one: &(f64, Color, f64), other: &(f64, Color, f64)) -> bool {
    one.1 == other.1 && (one.2 - other.2).abs() < 1e-6
}

/// Where a gradient of ordered stops leaves its first colour and where it
/// reaches its last: the stops next to an end may repeat it.
fn flat_ends(stops: &[(f64, Color, f64)]) -> (f64, f64) {
    let same = same_stop;
    let place = |stop: Option<&(f64, Color, f64)>| stop.map_or(0.0, |stop| stop.0.clamp(0.0, 1.0));
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return (0.0, 1.0);
    };
    if first.0 == last.0 {
        // All at one place: from end to end.
        return (0.0, 1.0);
    }
    if stops.iter().all(|stop| same(stop, first)) {
        return (place(Some(first)), place(Some(last)));
    }
    (
        place(stops.iter().take_while(|stop| same(stop, first)).last()),
        place(
            stops
                .iter()
                .rev()
                .take_while(|stop| same(stop, last))
                .last(),
        ),
    )
}

/// The ordered stops between the two [`flat_ends`]; of more than there is room
/// for, some at even places among them.
fn middle_stops(
    stops: &[(f64, Color, f64)],
) -> [Option<(f32, Color, f32)>; crate::ir::CHART_GRADIENT_MIDDLE_STOPS] {
    // By their order, not their places: two colours at one place are an edge.
    let runs = |stop: Option<&(f64, Color, f64)>, back: bool| -> usize {
        let Some(end) = stop else { return 0 };
        if back {
            (stops.iter().rev())
                .take_while(|stop| same_stop(stop, end))
                .count()
        } else {
            (stops.iter())
                .take_while(|stop| same_stop(stop, end))
                .count()
        }
    };
    let from: usize = runs(stops.first(), false);
    let to: usize = stops.len() - runs(stops.last(), true);
    let between: Vec<(f32, Color, f32)> = stops
        .get(from..to)
        .unwrap_or_default()
        .iter()
        .map(|(at, color, opacity)| (*at as f32, *color, *opacity as f32))
        .collect();
    let room: usize = crate::ir::CHART_GRADIENT_MIDDLE_STOPS;
    std::array::from_fn(|place| {
        let at: usize = if between.len() > room {
            // The middle of each of as many even runs.
            (2 * place + 1) * between.len() / (2 * room)
        } else {
            place
        };
        between.get(at).copied()
    })
}

/// Read only the chart style's direct dataPointLine shape properties. Other
/// style roles and nested extension properties cannot supply series defaults.
pub(super) fn parse_series_stroke_defaults(xml: &str) -> crate::ir::ChartStrokeGeometry {
    let mut reader = Reader::from_str(xml);
    let mut path: Vec<Vec<u8>> = Vec::new();
    let mut geometry = crate::ir::ChartStrokeGeometry::default();
    loop {
        let event = reader.read_event();
        let is_start = matches!(&event, Ok(Event::Start(_)));
        match event {
            Ok(Event::Start(ref element)) | Ok(Event::Empty(ref element)) => {
                let name = element.local_name();
                let in_series_shape = path.len() >= 3
                    && path[0] == b"chartStyle"
                    && path[1] == b"dataPointLine"
                    && path[2] == b"spPr";
                if in_series_shape && path.len() == 3 && name.as_ref() == b"ln" {
                    geometry.cap = geometry.cap.or_else(|| read_line_cap(element));
                }
                if in_series_shape
                    && path.len() == 4
                    && path[3] == b"ln"
                    && geometry.join.is_none()
                    && let Some((join, limit)) = read_line_join(element)
                {
                    geometry.join = Some(join);
                    geometry.miter_limit = limit;
                }
                if is_start {
                    path.push(name.as_ref().to_vec());
                }
            }
            Ok(Event::End(_)) => {
                path.pop();
            }
            Ok(Event::Eof) if path.is_empty() => return geometry,
            Ok(Event::Eof) | Err(_) => return crate::ir::ChartStrokeGeometry::default(),
            _ => {}
        }
    }
}

fn read_line_cap(element: &quick_xml::events::BytesStart<'_>) -> Option<crate::ir::LineCap> {
    crate::parser::drawingml::line_cap(element)
}

fn read_line_join(
    element: &quick_xml::events::BytesStart<'_>,
) -> Option<(crate::ir::LineJoin, Option<f64>)> {
    match element.local_name().as_ref() {
        b"round" => Some((crate::ir::LineJoin::Round, None)),
        b"bevel" => Some((crate::ir::LineJoin::Bevel, None)),
        b"miter" => {
            // DrawingML percentages use 100000 for 100%. Native Excel's
            // omitted-limit control exports a ratio of 8.
            let limit = xml_util::get_attr_str(element, b"lim")
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && *value > 0.0)
                .map_or(8.0, |value| value / 100_000.0);
            Some((crate::ir::LineJoin::Miter, Some(limit)))
        }
        _ => None,
    }
}

/// Read a `<c:spPr>` into its fill mode, colour hint, and stroke geometry,
/// consuming up to `end_tag`.
///
/// A chart part declares no theme of its own, so `<a:schemeClr>` resolves
/// against the theme of the document the graphic frame sits in, which the
/// caller supplies (issue #876).
fn parse_shape_properties(
    reader: &mut Reader<&[u8]>,
    end_tag: &[u8],
    scheme: &SchemeColors<'_>,
) -> ShapeProperties {
    let mut in_solid_fill: bool = false;
    let mut in_line: bool = false;
    let mut properties = ShapeProperties::default();

    loop {
        let event = reader.read_event();
        match &event {
            Ok(Event::Start(e)) if e.local_name().as_ref() == b"ln" => in_line = true,
            Ok(Event::End(e)) if e.local_name().as_ref() == b"ln" => in_line = false,
            _ => {}
        }
        match event {
            // The first `<a:ln>` is the shape's own; `w` is in EMU
            // (ECMA-376 §20.1.2.1.15 `ST_LineWidth`), and an `<a:ln>` naming
            // no `w` states nothing about weight (issue #1113).
            //
            // `w="0"` beside `<a:noFill/>` is the "no outline" idiom and
            // weighs nothing; on a visible line it is a hairline.
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if e.local_name().as_ref() == b"ln" =>
            {
                properties.line_width_pt =
                    properties.line_width_pt.or_else(|| stated_line_width_pt(e));
                properties.line_geometry.cap =
                    properties.line_geometry.cap.or_else(|| read_line_cap(e));
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if in_line && e.local_name().as_ref() == b"prstDash" =>
            {
                properties.line_dash = xml_util::get_attr_str(e, b"val")
                    .filter(|preset| preset != "solid")
                    .map(|preset| crate::parser::pptx::shapes::pptx_dash_to_border_style(&preset));
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if in_line && matches!(e.local_name().as_ref(), b"round" | b"bevel" | b"miter") =>
            {
                if properties.line_geometry.join.is_none()
                    && let Some((join, limit)) = read_line_join(e)
                {
                    properties.line_geometry.join = Some(join);
                    properties.line_geometry.miter_limit = limit;
                }
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"solidFill" => {
                in_solid_fill = true;
                if !in_line && properties.fill_mode == ChartFillMode::Automatic {
                    properties.fill_mode = ChartFillMode::Explicit;
                }
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if !in_line && e.local_name().as_ref() == b"noFill" =>
            {
                properties.fill_mode = ChartFillMode::Suppressed;
            }
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if in_line && e.local_name().as_ref() == b"noFill" =>
            {
                properties.line_suppressed = true;
            }
            Ok(Event::Start(ref e)) if !in_line && e.local_name().as_ref() == b"gradFill" => {
                let gradient = parse_gradient(reader, scheme);
                properties.area_paint = properties
                    .area_paint
                    .or(gradient.map(crate::ir::ChartAreaPaint::Gradient));
            }
            Ok(Event::Start(ref e)) if !in_line && e.local_name().as_ref() == b"pattFill" => {
                let pattern = parse_pattern(reader, e, scheme);
                if properties.fill_mode == ChartFillMode::Automatic {
                    properties.fill_mode = ChartFillMode::Explicit;
                }
                properties.fill = properties
                    .fill
                    .or(pattern.map(|pattern| pattern.foreground));
                properties.area_paint = properties
                    .area_paint
                    .or(pattern.map(crate::ir::ChartAreaPaint::Pattern));
            }
            Ok(Event::Start(ref e))
                if in_solid_fill
                    && matches!(
                        e.local_name().as_ref(),
                        b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                    ) =>
            {
                let parsed = drawingml::parse_color_from_start(reader, e, scheme);
                if !in_line && properties.fill.is_none() && properties.area_paint.is_none() {
                    properties.area_paint = parsed
                        .alpha
                        .filter(|alpha| *alpha < 1.0)
                        .map(crate::ir::ChartAreaPaint::Translucent);
                }
                properties.fill = properties.fill.or(parsed.color);
                if in_line && properties.line_color.is_none() {
                    properties.line_color = parsed.color.map(|color| (color, parsed.alpha));
                }
            }
            Ok(Event::Empty(ref e))
                if in_solid_fill
                    && matches!(
                        e.local_name().as_ref(),
                        b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                    ) =>
            {
                let parsed = drawingml::parse_color_from_empty(e, scheme);
                properties.fill = properties.fill.or(parsed.color);
                if in_line && properties.line_color.is_none() {
                    properties.line_color = parsed.color.map(|color| (color, parsed.alpha));
                }
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"solidFill" => {
                in_solid_fill = false;
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == end_tag => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    if properties.line_suppressed {
        properties.line_width_pt = properties
            .line_width_pt
            .filter(|width_pt| *width_pt > HAIRLINE_PT);
    }
    properties
}

/// The `<a:pattFill>` whose start tag is `element`, consuming it.
fn parse_pattern(
    reader: &mut Reader<&[u8]>,
    element: &quick_xml::events::BytesStart<'_>,
    scheme: &SchemeColors<'_>,
) -> Option<crate::ir::PatternFill> {
    let preset: Option<crate::ir::PatternPreset> = xml_util::get_attr_str(element, b"prst")
        .as_deref()
        .and_then(crate::ir::PatternPreset::from_ooxml);
    let (foreground, background) = parse_pattern_colors(reader, scheme);
    preset.map(|preset| crate::ir::PatternFill {
        preset,
        foreground: foreground.unwrap_or_else(Color::black),
        background: background.unwrap_or_else(Color::white),
        page_origin: None,
    })
}

/// The `<a:fgClr>` and `<a:bgClr>` of an `<a:pattFill>` whose start tag was
/// just read, consuming it.
fn parse_pattern_colors(
    reader: &mut Reader<&[u8]>,
    scheme: &SchemeColors<'_>,
) -> (Option<Color>, Option<Color>) {
    let mut foreground: Option<Color> = None;
    let mut background: Option<Color> = None;
    let mut in_background: bool = false;
    loop {
        let color: Option<Color> = match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"fgClr" => {
                    in_background = false;
                    None
                }
                b"bgClr" => {
                    in_background = true;
                    None
                }
                b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr" => {
                    drawingml::parse_color_from_start(reader, e, scheme).color
                }
                _ => None,
            },
            Ok(Event::Empty(ref e))
                if matches!(
                    e.local_name().as_ref(),
                    b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
                ) =>
            {
                drawingml::parse_color_from_empty(e, scheme).color
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"pattFill" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => None,
        };
        if let Some(color) = color {
            if in_background {
                background = background.or(Some(color));
            } else {
                foreground = foreground.or(Some(color));
            }
        }
    }
    (foreground, background)
}

/// Parse series name from `<c:tx>`.
fn parse_series_text(reader: &mut Reader<&[u8]>) -> Option<String> {
    let mut text = String::new();
    let mut in_v = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                if e.local_name().as_ref() == b"v" {
                    in_v = true;
                }
            }
            Ok(Event::Text(ref t)) if in_v => {
                if let Ok(s) = t.xml_content(OOXML_XML_VERSION) {
                    text.push_str(s.as_ref());
                }
            }
            Ok(Event::GeneralRef(ref reference)) if in_v => {
                if let Some(s) = xml_util::decode_general_ref(reference) {
                    text.push_str(&s);
                }
            }
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"v" => in_v = false,
                b"tx" => break,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// Worksheet-backed Office charts cannot address more than this many rows.
/// Capping cache expansion prevents a malformed `idx` from allocating an
/// attacker-sized vector while preserving every valid Excel row index.
pub(crate) const MAX_CHART_CACHE_POINTS: usize = 1_048_576;

/// Read a cached point's declared index, falling back to sequence order for a
/// malformed point that omits the schema-required `idx` attribute.
fn chart_cache_point_index(element: &BytesStart<'_>, next_index: usize) -> Option<usize> {
    let index: usize = xml_util::get_attr_str(element, b"idx")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(next_index);
    if index < MAX_CHART_CACHE_POINTS {
        Some(index)
    } else {
        tracing::warn!(
            point_index = index,
            maximum_points = MAX_CHART_CACHE_POINTS,
            "ignoring chart cache point outside the worksheet row limit"
        );
        None
    }
}

/// Read `<c:ptCount>` without allowing it to expand a cache past Excel's row
/// limit.
fn chart_cache_point_count(element: &BytesStart<'_>) -> Option<usize> {
    let count: usize = xml_util::get_attr_str(element, b"val")?.parse().ok()?;
    if count > MAX_CHART_CACHE_POINTS {
        tracing::warn!(
            declared_points = count,
            maximum_points = MAX_CHART_CACHE_POINTS,
            "capping chart cache point count at the worksheet row limit"
        );
        Some(MAX_CHART_CACHE_POINTS)
    } else {
        Some(count)
    }
}

/// Place a cached point at its declared slot, filling unlisted slots as gaps.
fn set_chart_cache_point<T: Clone>(
    points: &mut Vec<T>,
    index: usize,
    value: T,
    missing_value: T,
) -> bool {
    let Some(required_len) = index.checked_add(1) else {
        return false;
    };
    if required_len > MAX_CHART_CACHE_POINTS {
        return false;
    }
    if required_len > points.len() {
        let additional: usize = required_len - points.len();
        if points.try_reserve(additional).is_err() {
            tracing::warn!(
                requested_points = required_len,
                "could not reserve memory for indexed chart cache points"
            );
            return false;
        }
        points.resize(required_len, missing_value);
    }
    points[index] = value;
    true
}

/// Extend a cache to its declared point count so trailing gaps remain present.
fn resize_chart_cache_to_count<T: Clone>(
    points: &mut Vec<T>,
    point_count: Option<usize>,
    missing_value: T,
) {
    let Some(point_count) = point_count else {
        return;
    };
    let point_count: usize = point_count.min(MAX_CHART_CACHE_POINTS);
    if point_count <= points.len() {
        return;
    }
    let additional: usize = point_count - points.len();
    if points.try_reserve(additional).is_ok() {
        points.resize(point_count, missing_value);
    } else {
        tracing::warn!(
            requested_points = point_count,
            "could not reserve memory for declared chart cache points"
        );
    }
}

/// Read the cached texts of a `<c15:datalabelsRange>`, whose start tag was
/// read.
fn parse_label_range(reader: &mut Reader<&[u8]>) -> Vec<Option<String>> {
    let mut texts: Vec<Option<String>> = Vec::new();
    let (mut next, mut at): (usize, Option<usize>) = (0, None);
    let mut in_v: bool = false;
    let mut text = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"pt" => at = chart_cache_point_index(e, next),
                b"v" => in_v = true,
                _ => {}
            },
            Ok(Event::Text(ref part)) if in_v => {
                if let Ok(value) = part.xml_content(OOXML_XML_VERSION) {
                    text.push_str(&value);
                }
            }
            Ok(Event::GeneralRef(ref reference)) if in_v => {
                text.extend(xml_util::decode_general_ref(reference));
            }
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"v" => in_v = false,
                b"pt" => {
                    let read: String = std::mem::take(&mut text);
                    if let Some(at) = at.take() {
                        set_chart_cache_point(&mut texts, at, Some(read), None);
                        next = at + 1;
                    }
                }
                b"datalabelsRange" => break,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    texts
}

/// How the cells of a chart's categories print.
#[derive(Debug, Clone, PartialEq)]
enum CategoryFormat {
    /// They hold texts, whatever those look like.
    Texts,
    /// They hold numbers, in this format.
    Code(String),
}

/// Parse category labels or scatter x-values from `<c:cat>` / `<c:xVal>`
/// caches, with the format their cells have.
fn parse_category_data(reader: &mut Reader<&[u8]>) -> (Vec<String>, Option<CategoryFormat>) {
    let mut categories: Vec<String> = Vec::new();
    // A `<c:numCache>`'s `<c:formatCode>`: how the source cells print the
    // category values (dates, mostly).
    let mut format_code: Option<CategoryFormat> = None;
    let mut in_format_code = false;
    let mut current_text = String::new();
    let mut in_v = false;
    let mut in_point = false;
    let mut current_point_index: Option<usize> = None;
    let mut next_point_index: usize = 0;
    let mut point_count: Option<usize> = None;
    let mut in_multi_level_cache = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"multiLvlStrCache" => in_multi_level_cache = true,
                b"strCache" | b"strLit" => format_code = Some(CategoryFormat::Texts),
                b"ptCount" if !in_multi_level_cache => {
                    point_count = chart_cache_point_count(e);
                }
                b"pt" if !in_multi_level_cache => {
                    in_point = true;
                    current_point_index = chart_cache_point_index(e, next_point_index);
                    current_text.clear();
                }
                b"v" => {
                    in_v = true;
                    current_text.clear();
                }
                b"formatCode" if !in_multi_level_cache => {
                    in_format_code = true;
                    current_text.clear();
                }
                _ => {}
            },
            // One label is one `<c:v>`, not one text event. The reader splits a
            // text node at every entity reference, so a label collected event by
            // event turned `room &amp; board` into the two labels `room ` and
            // ` board` — three of six categories doubled, and every bar past the
            // first labelled with a neighbour's word (issue #1183).
            Ok(Event::Text(ref t)) if in_v || in_format_code => {
                if let Ok(s) = t.xml_content(OOXML_XML_VERSION) {
                    current_text.push_str(s.as_ref());
                }
            }
            Ok(Event::GeneralRef(ref reference)) if in_v || in_format_code => {
                if let Some(s) = xml_util::decode_general_ref(reference) {
                    current_text.push_str(&s);
                }
            }
            Ok(Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"ptCount" if !in_multi_level_cache => {
                    point_count = chart_cache_point_count(e);
                }
                b"pt" if !in_multi_level_cache => {
                    if let Some(index) = chart_cache_point_index(e, next_point_index)
                        && set_chart_cache_point(
                            &mut categories,
                            index,
                            String::new(),
                            String::new(),
                        )
                    {
                        next_point_index = next_point_index.max(index.saturating_add(1));
                    }
                }
                _ => {}
            },
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"v" => {
                    in_v = false;
                    if !in_point && !in_multi_level_cache && !current_text.is_empty() {
                        categories.push(std::mem::take(&mut current_text));
                        next_point_index = categories.len();
                    } else if in_multi_level_cache && !current_text.is_empty() {
                        // Multi-level caches are flattened by this parser; keep
                        // their existing order until the IR models level paths.
                        categories.push(std::mem::take(&mut current_text));
                    }
                }
                b"pt" if in_point => {
                    if let Some(index) = current_point_index
                        && set_chart_cache_point(
                            &mut categories,
                            index,
                            std::mem::take(&mut current_text),
                            String::new(),
                        )
                    {
                        next_point_index = next_point_index.max(index.saturating_add(1));
                    }
                    current_point_index = None;
                    in_point = false;
                }
                b"multiLvlStrCache" => in_multi_level_cache = false,
                b"formatCode" if in_format_code => {
                    in_format_code = false;
                    let code = std::mem::take(&mut current_text);
                    let code = code.trim();
                    if !code.is_empty() && !code.eq_ignore_ascii_case("General") {
                        format_code = Some(CategoryFormat::Code(code.to_string()));
                    }
                }
                b"cat" | b"xVal" => break,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    if !in_multi_level_cache {
        // The chart's counts are cut to what all its points ask for. Names may
        // be few beside many values, and the plot is as long as they state.
        resize_chart_cache_to_count(&mut categories, point_count, String::new());
    }
    (categories, format_code)
}

/// What a `<c:val>` holds: its points, the format they share and the formats
/// of the points that state their own.
struct ValueData {
    values: Vec<f64>,
    format_code: Option<String>,
    /// The cache says `General`, which is not the same as saying nothing.
    states_general: bool,
    point_formats: Vec<(usize, String)>,
}

/// Parse numeric values from `<c:val>` or `<c:yVal>`, with the cache's
/// `<c:formatCode>` when it states one.
///
/// `General` is Excel's "no format" and is reported as `None`: applying it
/// would only reformat the number the plain path already prints.
fn parse_value_data(reader: &mut Reader<&[u8]>) -> ValueData {
    let mut values = Vec::new();
    let mut format_code: Option<String> = None;
    let mut states_general: bool = false;
    let mut point_formats: Vec<(usize, String)> = Vec::new();
    let mut in_v = false;
    let mut in_format_code = false;
    let mut in_point = false;
    let mut current_point_index: Option<usize> = None;
    let mut current_point_value: Option<f64> = None;
    let mut next_point_index: usize = 0;
    let mut point_count: Option<usize> = None;
    let mut current_text = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"ptCount" => point_count = chart_cache_point_count(e),
                b"pt" => {
                    in_point = true;
                    current_point_index = chart_cache_point_index(e, next_point_index);
                    if let Some(index) = current_point_index
                        && let Some(code) = xml_util::get_attr_str(e, b"formatCode")
                    {
                        point_formats.push((index, code));
                    }
                    current_point_value = None;
                }
                b"v" => {
                    in_v = true;
                    current_text.clear();
                }
                b"formatCode" => {
                    in_format_code = true;
                    current_text.clear();
                }
                _ => {}
            },
            Ok(Event::Text(ref t)) if in_v || in_format_code => {
                if let Ok(s) = t.xml_content(OOXML_XML_VERSION) {
                    current_text.push_str(s.as_ref());
                }
            }
            Ok(Event::GeneralRef(ref reference)) if in_v || in_format_code => {
                if let Some(s) = xml_util::decode_general_ref(reference) {
                    current_text.push_str(&s);
                }
            }
            Ok(Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"ptCount" => point_count = chart_cache_point_count(e),
                b"pt" => {
                    if let Some(index) = chart_cache_point_index(e, next_point_index)
                        && set_chart_cache_point(&mut values, index, f64::NAN, f64::NAN)
                    {
                        next_point_index = next_point_index.max(index.saturating_add(1));
                    }
                }
                _ => {}
            },
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"v" => {
                    in_v = false;
                    let parsed_value: Option<f64> = current_text
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|value| value.is_finite());
                    if in_point {
                        current_point_value = parsed_value;
                    } else {
                        values.push(parsed_value.unwrap_or(f64::NAN));
                    }
                }
                b"pt" if in_point => {
                    if let Some(index) = current_point_index
                        && set_chart_cache_point(
                            &mut values,
                            index,
                            current_point_value.unwrap_or(f64::NAN),
                            f64::NAN,
                        )
                    {
                        next_point_index = next_point_index.max(index.saturating_add(1));
                    }
                    current_point_index = None;
                    current_point_value = None;
                    in_point = false;
                }
                b"formatCode" => {
                    in_format_code = false;
                    let code = current_text.trim();
                    states_general = code.eq_ignore_ascii_case("General");
                    if !code.is_empty() && !states_general {
                        format_code = Some(code.to_string());
                    }
                }
                b"val" | b"yVal" | b"bubbleSize" | b"plus" | b"minus" => break,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    // Each series keeps its own, so a count far past the points held asks for
    // nothing but memory.
    let slots: usize = super::chart_sparse::allowed_slots(values.len());
    resize_chart_cache_to_count(
        &mut values,
        point_count.map(|count| count.min(slots)),
        f64::NAN,
    );
    ValueData {
        values,
        format_code,
        states_general,
        point_formats,
    }
}

/// The longest side of a Word page, 22 inches.
const MOST_EXTENT_EMU: f64 = 22.0 * 914_400.0;

/// A chart in a Word file's body: the index of the body's child it is in, its
/// relationship id and the size of its drawing in points.
pub(crate) type ChartReference = (usize, String, Option<(f64, f64)>);

/// Scan document.xml for chart relationship IDs.
///
/// Returns one for each chart reference found in drawing elements, whose
/// `<wp:extent>` states its size.
pub(crate) fn scan_chart_references(xml: &str) -> Vec<ChartReference> {
    let mut extent: Option<(f64, f64)> = None;
    let mut results = Vec::new();
    let mut reader = Reader::from_str(xml);

    let mut in_body = false;
    let mut body_child_index: usize = 0;
    let mut depth_in_body: u32 = 0;
    let mut in_graphic_data = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let local = e.local_name();
                let name = local.as_ref();

                if name == b"body" {
                    in_body = true;
                    depth_in_body = 0;
                    body_child_index = 0;
                    continue;
                }

                if in_body {
                    depth_in_body += 1;
                }

                // Each drawing states its own size.
                if matches!(name, b"inline" | b"anchor") {
                    extent = None;
                }
                if name == b"graphicData" {
                    for attr in e.attributes().flatten() {
                        if attr.key.local_name().as_ref() == b"uri"
                            && let Ok(val) = attr.normalized_value(OOXML_XML_VERSION)
                            && val.contains("chart")
                        {
                            in_graphic_data = true;
                        }
                    }
                }
            }
            Ok(Event::Empty(ref e)) => {
                let local = e.local_name();
                let name = local.as_ref();

                if in_body {
                    depth_in_body += 1;
                    // Empty elements open and close immediately
                    depth_in_body -= 1;
                }

                if name == b"extent" {
                    let side = |name: &[u8]| -> Option<f64> {
                        let emu: f64 = xml_util::get_attr_str(e, name)?.parse().ok()?;
                        (emu > 0.0 && emu <= MOST_EXTENT_EMU).then_some(emu / EMU_PER_POINT)
                    };
                    extent = side(b"cx").zip(side(b"cy"));
                }
                if in_graphic_data && name == b"chart" {
                    for attr in e.attributes().flatten() {
                        if attr.key.local_name().as_ref() == b"id"
                            && let Ok(val) = attr.normalized_value(OOXML_XML_VERSION)
                        {
                            results.push((body_child_index, val.to_string(), extent));
                        }
                    }
                }

                // Empty graphicData can't contain a chart child element, skip
            }
            Ok(Event::End(ref e)) => {
                let name = e.local_name();
                if name.as_ref() == b"body" {
                    in_body = false;
                } else if name.as_ref() == b"graphicData" {
                    in_graphic_data = false;
                } else if in_body && depth_in_body > 0 {
                    depth_in_body -= 1;
                    if depth_in_body == 0 {
                        body_child_index += 1;
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    results
}

/// Scan `word/_rels/document.xml.rels` for chart relationship targets.
///
/// Returns a map from relationship ID to chart file path (e.g., "rId4" → "word/charts/chart1.xml").
pub(crate) fn scan_chart_rels(rels_xml: &str) -> std::collections::HashMap<String, String> {
    crate::parser::xml_util::parse_relationships(rels_xml)
        .into_iter()
        .filter(|entry| {
            entry
                .rel_type
                .as_deref()
                .is_some_and(|rel_type| rel_type.contains("chart"))
        })
        .map(|entry| {
            // Target is relative to word/ directory
            let full_path = if let Some(stripped) = entry.target.strip_prefix('/') {
                stripped.to_string()
            } else {
                format!("word/{}", entry.target)
            };
            (entry.id, full_path)
        })
        .collect()
}

#[cfg(test)]
#[path = "chart_tests.rs"]
mod tests;
