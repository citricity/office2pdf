//! Charts printing what Windows Excel prints: synthetic chart parts, read
//! through the parser and rendered, against geometry measured on Excel's own
//! exports.

use super::*;

/// Parse a classic chart part with no theme behind it.
fn chart_from_xml(xml: &str) -> Chart {
    let colors = std::collections::HashMap::new();
    let aliases = std::collections::HashMap::new();
    let scheme = crate::parser::drawingml::SchemeColors {
        colors: &colors,
        aliases: &aliases,
    };
    let mut chart: Chart =
        crate::parser::chart::parse_chart_xml(xml, &scheme).expect("the chart part parses");
    chart.host = crate::ir::ChartHost::Spreadsheet;
    chart
}

/// The Typst markup of `chart` drawn in a `width` x `height` frame.
fn framed_source(chart: &Chart, width: f64, height: f64) -> String {
    let mut source = String::new();
    generate_chart_in(&mut source, chart, Some((width, height)));
    source
}

const CHART_NS: &str = r#"xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

/// A one-category column or bar chart part whose series carries `sp_pr`.
fn bar_chart_xml(direction: &str, grouping: &str, values: &[&[f64]], sp_pr: &str) -> String {
    let series: String = values
        .iter()
        .enumerate()
        .map(|(index, points)| {
            let pts: String = points
                .iter()
                .enumerate()
                .filter(|(_, v)| v.is_finite())
                .map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#))
                .collect();
            let cats: String = (0..points.len())
                .map(|i| format!(r#"<c:pt idx="{i}"><c:v>c{i}</c:v></c:pt>"#))
                .collect();
            format!(
                r#"<c:ser><c:idx val="{index}"/><c:order val="{index}"/>{sp_pr}<c:cat><c:strLit><c:ptCount val="{n}"/>{cats}</c:strLit></c:cat><c:val><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="{n}"/>{pts}</c:numLit></c:val></c:ser>"#,
                n = points.len()
            )
        })
        .collect();
    let overlap: &str = if grouping.contains("tacked") {
        r#"<c:overlap val="100"/>"#
    } else {
        ""
    };
    let (value_pos, category_pos) = if direction == "bar" {
        ("b", "l")
    } else {
        ("l", "b")
    };
    format!(
        r#"<c:chartSpace {CHART_NS}><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:barChart><c:barDir val="{direction}"/><c:grouping val="{grouping}"/><c:varyColors val="0"/>{series}<c:gapWidth val="150"/>{overlap}<c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{category_pos}"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="2"/><c:crosses val="autoZero"/><c:auto val="1"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{value_pos}"/><c:majorGridlines/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="900"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr><c:crossAx val="1"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx></c:plotArea><c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#
    )
}

/// Excel strokes every bar with the outline its series states (issue #2673).
#[test]
fn a_bar_series_outline_stated_in_its_shape_properties_strokes_every_bar() {
    let sp_pr = r#"<c:spPr><a:solidFill><a:srgbClr val="C55A11"/></a:solidFill><a:ln w="12700"><a:solidFill><a:srgbClr val="00B050"/></a:solidFill></a:ln></c:spPr>"#;
    let chart = chart_from_xml(&bar_chart_xml("bar", "clustered", &[&[4.0, 6.0]], sp_pr));
    let source = framed_source(&chart, 300.0, 200.0);
    let outlined: usize = source
        .matches("fill: rgb(197, 90, 17), stroke: 1pt + rgb(0, 176, 80)")
        .count();
    assert_eq!(
        outlined, 2,
        "both bars take the series' green outline: {source}"
    );
}

#[test]
fn a_bar_series_whose_line_is_switched_off_or_colourless_draws_no_outline() {
    for sp_pr in [
        r#"<c:spPr><a:solidFill><a:srgbClr val="C55A11"/></a:solidFill><a:ln w="12700"><a:noFill/></a:ln></c:spPr>"#,
        r#"<c:spPr><a:solidFill><a:srgbClr val="C55A11"/></a:solidFill><a:ln w="12700"/></c:spPr>"#,
    ] {
        let chart = chart_from_xml(&bar_chart_xml("col", "clustered", &[&[4.0, 6.0]], sp_pr));
        let source = framed_source(&chart, 300.0, 200.0);
        assert_eq!(
            source
                .matches("fill: rgb(197, 90, 17), stroke: none")
                .count(),
            2,
            "{sp_pr}: {source}"
        );
    }
}

/// The percentage tick labels `source` prints, `[0%]` to `[100%]`.
fn percent_ticks(source: &str) -> Vec<u32> {
    (0..=100)
        .filter(|tick| source.contains(&format!("[{tick}%]")))
        .collect()
}

/// A 100% stacked bar chart's labels thin with the plot's width, as Windows
/// Excel's do: steps of 50 in a narrow chart, of 20 in a middling one and of
/// 10 only where the labels stand about 3.8 em apart (issue #2672).
#[test]
fn a_percent_stacked_bar_axis_labels_as_densely_as_its_width_allows() {
    let xml = bar_chart_xml("bar", "percentStacked", &[&[30.0], &[70.0]], "");
    let chart = chart_from_xml(&xml);
    assert_eq!(
        percent_ticks(&framed_source(&chart, 160.0, 120.0)),
        [0, 50, 100]
    );
    assert_eq!(
        percent_ticks(&framed_source(&chart, 280.0, 120.0)),
        [0, 20, 40, 60, 80, 100]
    );
    assert_eq!(
        percent_ticks(&framed_source(&chart, 420.0, 120.0)),
        (0..=10).map(|tick| tick * 10).collect::<Vec<u32>>()
    );
}

/// Up a column chart's value axis the labels need about 1.2 em each.
#[test]
fn a_percent_stacked_column_axis_labels_as_densely_as_its_height_allows() {
    let xml = bar_chart_xml("col", "percentStacked", &[&[30.0], &[70.0]], "");
    let chart = chart_from_xml(&xml);
    assert_eq!(
        percent_ticks(&framed_source(&chart, 240.0, 80.0)),
        [0, 50, 100]
    );
    assert_eq!(
        percent_ticks(&framed_source(&chart, 240.0, 130.0)),
        [0, 20, 40, 60, 80, 100]
    );
    assert_eq!(
        percent_ticks(&framed_source(&chart, 240.0, 220.0)),
        (0..=10).map(|tick| tick * 10).collect::<Vec<u32>>()
    );
}

/// A clustered column axis over 17 takes Excel's 0..18 by 2s where it is tall
/// enough, and 0..20 by 5s, then by 10s, as the plot shortens.
#[test]
fn a_short_column_chart_coarsens_its_unit_and_rounds_its_top_to_it() {
    let chart = chart_from_xml(&bar_chart_xml(
        "col",
        "clustered",
        &[&[17.0, 9.0, 12.0]],
        "",
    ));
    let ticks = |height: f64| -> Vec<u32> {
        let source = framed_source(&chart, 300.0, height);
        (0..=20)
            .filter(|tick| source.contains(&format!("[{tick}]")))
            .collect()
    };
    assert_eq!(ticks(220.0), [0, 2, 4, 6, 8, 10, 12, 14, 16, 18]);
    assert_eq!(ticks(120.0), [0, 5, 10, 15, 20]);
    assert_eq!(ticks(85.0), [0, 10, 20]);
}

/// A value axis with nothing to plot runs 0 to 1, in tenths where the plot is
/// tall enough (issue #2655).
#[test]
fn an_axis_with_no_data_runs_zero_to_one_in_tenths_or_coarser() {
    let xml = bar_chart_xml("col", "clustered", &[&[f64::NAN; 3]], "").replace(
        "<c:crossAx val=\"1\"/>",
        "<c:numFmt formatCode=\"0.0\" sourceLinked=\"0\"/><c:crossAx val=\"1\"/>",
    );
    let chart = chart_from_xml(&xml);
    let tall = framed_source(&chart, 300.0, 220.0);
    for tick in ["0.0", "0.1", "0.5", "0.9", "1.0"] {
        assert!(tall.contains(&format!("[{tick}]")), "{tick}: {tall}");
    }
    let short = framed_source(&chart, 300.0, 125.0);
    assert!(short.contains("[0.2]") && !short.contains("[0.1]") && short.contains("[1.0]"));
    assert!(!short.contains("[1.2]"));
}

/// `xml` with a 10pt bold `title` on its value axis, set by `body_pr`.
fn with_value_axis_title(xml: &str, title: &str, body_pr: &str) -> String {
    let axis_title: String = format!(
        r#"<c:title><c:tx><c:rich>{body_pr}<a:lstStyle/><a:p><a:pPr><a:defRPr sz="1000" b="1"/></a:pPr><a:r><a:rPr lang="en-US" sz="1000" b="1"/><a:t>{title}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#
    );
    xml.replacen(
        r#"<c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/>"#,
        &format!(
            r#"<c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/>{axis_title}"#
        ),
        1,
    )
}

/// A value-axis title set `rot="0"` lies flat left of the tick labels and
/// wraps at its spaces to a fifth of the chart's width, as Windows Excel
/// sets it: fewer lines in a 450pt chart than in a 300pt one, and the plot
/// gives up the width it takes (issue #2678).
#[test]
fn a_flat_value_axis_title_wraps_to_a_fifth_of_the_chart_and_narrows_the_plot() {
    let base = bar_chart_xml("col", "clustered", &[&[10.0, 20.0, 30.0]], "");
    let title = "Alpha beta gamma delta epsilon zeta eta";
    let flat = chart_from_xml(&with_value_axis_title(
        &base,
        title,
        r#"<a:bodyPr rot="0" vert="horz"/>"#,
    ));
    let wide = framed_source(&flat, 450.0, 220.0);
    let narrow = framed_source(&flat, 300.0, 220.0);
    let lines = |source: &str| -> usize {
        source
            .lines()
            .find(|line| line.contains("Alpha"))
            .map_or(0, |line| line.matches(" \\ ").count() + 1)
    };
    assert!(!wide.contains("#rotate(-90deg"), "{wide}");
    assert!(lines(&wide) >= 2, "{wide}");
    assert!(lines(&narrow) > lines(&wide), "{narrow}");

    let turned = chart_from_xml(&with_value_axis_title(
        &base,
        title,
        r#"<a:bodyPr rot="-5400000" vert="horz"/>"#,
    ));
    let turned_source = framed_source(&turned, 300.0, 220.0);
    assert!(turned_source.contains("#rotate(-90deg"), "{turned_source}");
    let first_bar_x = |source: &str| -> f64 {
        let at: usize = source.find("fill: rgb(68, 114, 196)").expect("a bar");
        let line: &str = source[..at].rsplit('\n').next().unwrap_or("");
        line.split("dx: ")
            .nth(1)
            .and_then(|rest| rest.split("pt").next())
            .and_then(|dx| dx.parse().ok())
            .expect("the bar's offset")
    };
    assert!(
        first_bar_x(&narrow) > first_bar_x(&turned_source) + 20.0,
        "the flat title's band pushes the plot right"
    );
}

/// A value-axis title set `vert="wordArtVert"` stacks its letters one under
/// another, a word to a column where the plot is too short to take the
/// whole title in one (issue #2678).
#[test]
fn a_stacked_value_axis_title_sets_its_letters_one_under_another() {
    let base = bar_chart_xml("col", "clustered", &[&[10.0, 20.0, 30.0]], "");
    let chart = chart_from_xml(&with_value_axis_title(
        &base,
        "Upright Letters",
        r#"<a:bodyPr rot="0" vert="wordArtVert"/>"#,
    ));
    let tall = framed_source(&chart, 300.0, 320.0);
    let short = framed_source(&chart, 300.0, 160.0);
    let letter_x = |source: &str, letter: char| -> Vec<String> {
        source
            .lines()
            .filter(|line| line.ends_with(&format!("[{letter}]]])")))
            .filter_map(|line| line.split("dx: ").nth(1))
            .filter_map(|rest| rest.split("pt").next())
            .map(str::to_string)
            .collect()
    };
    assert!(!tall.contains("Upright"), "no word is set whole: {tall}");
    assert_eq!(
        letter_x(&tall, 'U'),
        letter_x(&tall, 'L'),
        "one column when the plot is tall: {tall}"
    );
    assert_ne!(
        letter_x(&short, 'U'),
        letter_x(&short, 'L'),
        "a column a word when it is short: {short}"
    );
}

/// A 3-D chart's depth axis (`c:serAx`) title is that axis' own, not the
/// chart's: Excel prints it right of the plot (issue #2678).
#[test]
fn a_depth_axis_title_is_drawn_beside_the_plot_not_as_the_chart_title() {
    let base = bar_chart_xml("col", "clustered", &[&[10.0, 20.0, 30.0]], "");
    let xml = base
        .replace(
            r#"<c:axId val="1"/><c:axId val="2"/></c:barChart>"#,
            r#"<c:axId val="1"/><c:axId val="2"/><c:axId val="3"/></c:barChart>"#,
        )
        .replace(
            "</c:valAx>",
            r#"</c:valAx><c:serAx><c:axId val="3"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:title><c:tx><c:rich><a:bodyPr rot="-5400000" vert="horz"/><a:lstStyle/><a:p><a:r><a:t>Depth</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:tickLblPos val="nextTo"/><c:crossAx val="2"/><c:crosses val="autoZero"/></c:serAx>"#,
        );
    let chart = chart_from_xml(&xml);
    assert_eq!(chart.title, None);
    assert_eq!(
        chart.axis_details.series_axis_title.as_deref(),
        Some("Depth")
    );
    let source = framed_source(&chart, 300.0, 220.0);
    assert_eq!(source.matches("[Depth]").count(), 1, "{source}");
}

/// A combo plot area: two area series (one patterned, one translucent) and a
/// line on a category axis along the top with a deleted value axis, and an
/// unlined, unmarked scatter on an X/Y value-axis pair of its own whose Y
/// labels print right of the plot. The legend hides the line and the
/// scatter.
fn area_line_scatter_combo_xml() -> String {
    let points = |values: &[f64]| -> String {
        let pts: String = values
            .iter()
            .enumerate()
            .map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#))
            .collect();
        format!(
            r#"<c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="{}"/>{pts}</c:numLit>"#,
            values.len()
        )
    };
    let upper: String = points(&[10.0, 20.0, 40.0, 70.0]);
    let lower: String = points(&[5.0, 10.0, 20.0, 35.0]);
    format!(
        r#"<c:chartSpace {CHART_NS}><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:areaChart><c:grouping val="standard"/><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Upper</c:v></c:tx><c:spPr><a:pattFill prst="ltUpDiag"><a:fgClr><a:srgbClr val="404040"/></a:fgClr><a:bgClr><a:srgbClr val="FFFFFF"/></a:bgClr></a:pattFill><a:ln><a:noFill/></a:ln></c:spPr><c:val>{upper}</c:val></c:ser><c:ser><c:idx val="2"/><c:order val="1"/><c:tx><c:v>Lower</c:v></c:tx><c:spPr><a:solidFill><a:srgbClr val="FFD700"><a:alpha val="80000"/></a:srgbClr></a:solidFill><a:ln><a:noFill/></a:ln></c:spPr><c:val>{lower}</c:val></c:ser><c:axId val="10"/><c:axId val="20"/></c:areaChart><c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/><c:ser><c:idx val="1"/><c:order val="3"/><c:tx><c:v>Edge</c:v></c:tx><c:spPr><a:ln><a:solidFill><a:srgbClr val="404040"/></a:solidFill></a:ln></c:spPr><c:marker><c:symbol val="none"/></c:marker><c:val>{upper}</c:val></c:ser><c:marker val="1"/><c:axId val="10"/><c:axId val="20"/></c:lineChart><c:scatterChart><c:scatterStyle val="lineMarker"/><c:varyColors val="0"/><c:ser><c:idx val="3"/><c:order val="2"/><c:tx><c:v>Sizing</c:v></c:tx><c:spPr><a:ln><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val="none"/></c:marker><c:xVal>{x}</c:xVal><c:yVal>{y}</c:yVal></c:ser><c:axId val="30"/><c:axId val="40"/></c:scatterChart><c:valAx><c:axId val="30"/><c:scaling><c:orientation val="minMax"/><c:max val="30"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:title><c:tx><c:rich><a:bodyPr rot="0" vert="horz"/><a:p><a:r><a:t>Span</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:numFmt formatCode="General" sourceLinked="1"/><c:tickLblPos val="nextTo"/><c:crossAx val="40"/></c:valAx><c:valAx><c:axId val="40"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:numFmt formatCode="&quot;$&quot;#,##0" sourceLinked="0"/><c:tickLblPos val="high"/><c:crossAx val="30"/></c:valAx><c:valAx><c:axId val="20"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="1"/><c:axPos val="r"/><c:tickLblPos val="nextTo"/><c:crossAx val="10"/><c:crosses val="max"/></c:valAx><c:catAx><c:axId val="10"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="t"/><c:tickLblPos val="nextTo"/><c:crossAx val="20"/></c:catAx></c:plotArea><c:legend><c:legendPos val="b"/><c:legendEntry><c:idx val="2"/><c:delete val="1"/></c:legendEntry><c:legendEntry><c:idx val="3"/><c:delete val="1"/></c:legendEntry><c:overlay val="0"/></c:legend><c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#,
        x = points(&[0.0, 30.0]),
        y = points(&[0.0, 50.0]),
    )
}

/// The scatter family keeps its own X/Y axis pair beside the area family,
/// which governs the plot with the line laid over it (issue #2680).
#[test]
fn a_scatter_on_its_own_axis_pair_beside_areas_keeps_its_axes_apart() {
    let chart = chart_from_xml(&area_line_scatter_combo_xml());
    assert_eq!(chart.chart_type, ChartType::Area);
    assert_eq!(
        chart.series.len(),
        3,
        "the scatter's series leaves the plot"
    );
    assert_eq!(chart.plot_type_of(&chart.series[2]), &ChartType::Line);
    assert!(chart.secondary_value_axis.is_none());
    assert!(chart.value_axis_deleted);
    assert!(chart.axis_details.category_axis_on_top);
    let group = chart
        .axis_details
        .xy_group
        .as_ref()
        .expect("the scatter's axis pair");
    assert_eq!(group.series.len(), 1);
    assert_eq!(group.x_axis.max, Some(30.0));
    assert_eq!(group.x_axis.title.as_deref(), Some("Span"));
    assert!(group.y_axis.labels_high);
    assert!(group.y_axis.gridline.is_some());
}

/// Excel fills each area series down to the axis (in its pattern, or its
/// colour at its opacity), prints the scatter's Y labels right of the plot
/// in their format with their gridlines (on a scale covering the areas,
/// whose own axis is deleted), its X labels and title under the plot, and
/// lists only the legend entries left undeleted (issue #2680).
#[test]
fn an_area_combo_fills_its_areas_and_draws_the_scatters_axes() {
    let chart = chart_from_xml(&area_line_scatter_combo_xml());
    let source = framed_source(&chart, 400.0, 260.0);
    let areas: Vec<&str> = source
        .lines()
        .filter(|line| line.contains("polygon(fill:"))
        .collect();
    assert_eq!(areas.len(), 2, "{source}");
    assert!(areas[0].contains("tiling("), "the pattern: {}", areas[0]);
    assert!(
        areas[1].contains("transparentize(20%)"),
        "80% opaque: {}",
        areas[1]
    );
    // The areas' own axis is deleted, so they read against the scatter's Y
    // axis, which covers them cleared by a twentieth: 70 -> 73.5 -> 0..80.
    assert!(source.contains("[\\$80]"), "the Y labels' format: {source}");
    assert!(!source.contains("[\\$90]"), "{source}");
    assert!(
        source.contains("[30]") && source.contains("[Span]"),
        "{source}"
    );
    let y_label_x: f64 = source
        .lines()
        .find(|line| line.ends_with("[\\$0]]])"))
        .and_then(|line| line.split("dx: ").nth(1))
        .and_then(|rest| rest.split("pt").next())
        .and_then(|dx| dx.parse().ok())
        .expect("a $0 label");
    assert!(y_label_x > 300.0, "right of the plot: {y_label_x}");
    assert!(source.contains("[Upper]") && source.contains("[Lower]"));
    // An area's legend swatch ends where a line key would, so the entry's
    // text starts where Excel starts it.
    assert!(
        source.contains("#box(width: 19.2pt, height: 6pt)[#align(right)[#box(width: 6pt"),
        "{source}"
    );
    assert!(!source.contains("[Edge]") && !source.contains("[Sizing]"));
}

/// `a:bodyPr rot="-5400000"` on a column chart's category axis: Excel turns
/// every label a quarter, each ending next to the plot under its column, and
/// prints it in full in a band as deep as the longest label, as on a line
/// plot (#2643; issue #2681).
#[test]
fn a_column_charts_quarter_turned_category_labels_print_upright_and_in_full() {
    let base = bar_chart_xml("col", "clustered", &[&[3.0, 5.0, 2.0, 4.0]], "");
    let turned = base.replacen(
        r#"<c:tickLblPos val="nextTo"/><c:crossAx val="2"/>"#,
        r#"<c:tickLblPos val="nextTo"/><c:txPr><a:bodyPr rot="-5400000"/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="900"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr><c:crossAx val="2"/>"#,
        1,
    );
    let chart = chart_from_xml(&turned);
    assert_eq!(chart.category_axis_label_rotation_deg, Some(-90.0));
    let source = framed_source(&chart, 320.0, 220.0);
    assert_eq!(
        source.matches("rotate(-90deg, reflow: true)").count(),
        4,
        "every category turned a quarter: {source}"
    );
    assert!(!source.contains("rotate(-45deg"), "{source}");
}

/// A line chart over `n` categories numbered from 1, its category labels at
/// `size_hundredths` hundredths of a point.
fn numbered_line_chart_xml(n: usize, size_hundredths: u32) -> String {
    let cats: String = (0..n)
        .map(|i| format!(r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, i + 1))
        .collect();
    let vals: String = (0..n)
        .map(|i| format!(r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, i % 7 + 1))
        .collect();
    format!(
        r#"<c:chartSpace {CHART_NS}><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strLit><c:ptCount val="{n}"/>{cats}</c:strLit></c:cat><c:val><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="{n}"/>{vals}</c:numLit></c:val></c:ser><c:marker val="1"/><c:axId val="1"/><c:axId val="2"/></c:lineChart><c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:tickLblPos val="nextTo"/><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="{size_hundredths}"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:tickLblPos val="nextTo"/><c:crossAx val="1"/></c:valAx></c:plotArea><c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#
    )
}

/// The category labels `source` prints, by number (value tick labels, set
/// right-aligned, left out).
fn printed_numbers(source: &str, n: usize) -> Vec<usize> {
    let labels: Vec<&str> = source
        .lines()
        .filter(|line| !line.contains("align(right"))
        .collect();
    (1..=n)
        .filter(|i| labels.iter().any(|line| line.contains(&format!("[{i}]]"))))
        .collect()
}

/// Windows Excel labels a crowded worksheet line axis at every `step`-th
/// category from the first: turned a quarter where the line pitch takes
/// fewer bands than a flat label (361 at 8pt), else flat (60 at 9pt), and
/// every label where all fit (issue #2688).
#[test]
fn a_crowded_line_category_axis_labels_every_nth_category() {
    let dense = chart_from_xml(&numbered_line_chart_xml(361, 800));
    let source = framed_source(&dense, 420.0, 230.0);
    let shown = printed_numbers(&source, 361);
    assert!(
        shown.len() > 20 && shown.len() < 60,
        "{} labels",
        shown.len()
    );
    assert_eq!(shown[0], 1);
    let step = shown[1] - shown[0];
    assert!(shown.windows(2).all(|pair| pair[1] - pair[0] == step));
    assert!(source.contains("rotate(-90deg, reflow: true)"));

    let sixty = chart_from_xml(&numbered_line_chart_xml(60, 900));
    let source = framed_source(&sixty, 420.0, 230.0);
    let shown = printed_numbers(&source, 60);
    assert_eq!(shown.len(), 30, "every other one: {shown:?}");
    assert!(!source.contains("rotate(-90deg"));

    let thirty = chart_from_xml(&numbered_line_chart_xml(12, 900));
    assert_eq!(
        printed_numbers(&framed_source(&thirty, 420.0, 230.0), 12).len(),
        12
    );
}

/// A titled line chart with a bottom legend over four categories whose
/// labels are turned a quarter, its value axis set at 9pt.
fn turned_label_line_chart_xml(values: &[f64]) -> String {
    let names = ["Alphaa", "Bravooo", "Charlieee", "Deltaaaa"];
    let cats: String = names
        .iter()
        .enumerate()
        .map(|(i, name)| format!(r#"<c:pt idx="{i}"><c:v>{name}</c:v></c:pt>"#))
        .collect();
    let vals: String = values
        .iter()
        .enumerate()
        .map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#))
        .collect();
    let txpr = |rot: &str| {
        format!(
            r#"<c:txPr><a:bodyPr rot="{rot}"/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="900"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#
        )
    };
    format!(
        r#"<c:chartSpace {CHART_NS}><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:pPr><a:defRPr sz="1400"/></a:pPr><a:r><a:t>Series</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:autoTitleDeleted val="0"/><c:plotArea><c:layout/><c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Series</c:v></c:tx><c:marker><c:symbol val="none"/></c:marker><c:cat><c:strLit><c:ptCount val="4"/>{cats}</c:strLit></c:cat><c:val><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="4"/>{vals}</c:numLit></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:lineChart><c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/>{cat_txpr}<c:crossAx val="2"/><c:crossesAt val="-50"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/>{val_txpr}<c:crossAx val="1"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx></c:plotArea><c:legend><c:legendPos val="b"/><c:overlay val="0"/>{leg_txpr}</c:legend><c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#,
        cat_txpr = txpr("-5400000"),
        val_txpr = txpr("-60000000"),
        leg_txpr = txpr("0"),
    )
}

/// The value tick labels `source` prints between `low` and `high`.
fn value_ticks(source: &str, low: i32, high: i32, step: i32) -> Vec<i32> {
    let labels: Vec<&str> = source
        .lines()
        .filter(|line| line.contains("align(right"))
        .collect();
    (low..=high)
        .step_by(step as usize)
        .filter(|tick| {
            let label: String = format!("[{tick}]]").replace('-', "\\-");
            labels.iter().any(|line| line.contains(&label))
        })
        .collect()
}

/// Excel's label-density rule reads the plot as if its category labels were
/// flat, and counts the intervals the cleared data spans rather than the
/// rounded-out axis: a 375pt-wide chart over -29..58 with quarter-turned
/// labels keeps -40..70 by tens at 216pt and at 201pt, and goes by twenties at
/// 186pt (Windows Excel, Microsoft 365).
#[test]
fn turned_category_labels_do_not_thin_the_value_axis_more_than_flat_ones() {
    let chart = chart_from_xml(&turned_label_line_chart_xml(&[-29.0, 10.0, 58.0, -20.0]));
    let tens: Vec<i32> = (-4..=7).map(|tick| tick * 10).collect();
    for height in [216.0, 201.0] {
        let source = framed_source(&chart, 375.75, height);
        assert_eq!(value_ticks(&source, -100, 100, 5), tens, "at {height}pt");
    }
    let source = framed_source(&chart, 375.75, 186.0);
    assert_eq!(
        value_ticks(&source, -100, 100, 5),
        [-40, -20, 0, 20, 40, 60, 80]
    );
    // 5..58 clears to 60.9, which takes seven tens: 0..70 at 171pt, but by
    // twenties at 156pt.
    let chart = chart_from_xml(&turned_label_line_chart_xml(&[5.0, 10.0, 58.0, 20.0]));
    let source = framed_source(&chart, 375.75, 171.0);
    assert_eq!(
        value_ticks(&source, 0, 100, 5),
        [0, 10, 20, 30, 40, 50, 60, 70]
    );
    let source = framed_source(&chart, 375.75, 156.0);
    assert_eq!(value_ticks(&source, 0, 100, 5), [0, 20, 40, 60, 80]);
}

/// `<c:tickLblPos val="none"/>` keeps an axis but prints none of its labels:
/// a bar chart whose value axis states it prints its categories and no
/// values, and a column chart whose category axis states it prints its
/// values and no categories.
#[test]
fn an_axis_whose_tick_labels_are_positioned_none_prints_no_labels() {
    let none = r#"<c:tickLblPos val="none"/>"#;
    let next_to = r#"<c:tickLblPos val="nextTo"/>"#;
    let mut bar = bar_chart_xml("bar", "clustered", &[&[17.0, 9.0, 12.0]], "");
    let at: usize = bar.rfind(next_to).expect("the value axis' position");
    bar.replace_range(at..at + next_to.len(), none);
    let source = framed_source(&chart_from_xml(&bar), 300.0, 200.0);
    assert!(
        !source.contains("[10]") && !source.contains("[0]"),
        "{source}"
    );
    for category in ["[c0]", "[c1]", "[c2]"] {
        assert!(source.contains(category), "{category}: {source}");
    }

    let column =
        bar_chart_xml("col", "clustered", &[&[17.0, 9.0, 12.0]], "").replacen(next_to, none, 1);
    let source = framed_source(&chart_from_xml(&column), 300.0, 200.0);
    assert!(source.contains("[10]"), "{source}");
    assert!(
        !source.contains("[c0]") && !source.contains("[c2]"),
        "{source}"
    );
}

/// A two-series worksheet line chart in 10pt Calibri over four points, its
/// legend named `names` at `legend_pos` (none when empty), its values scaled
/// by `scale`.
fn calibri_line_chart_xml(names: [&str; 2], scale: f64, legend_pos: &str) -> String {
    let series: String = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let pts: String = (0..4)
                .map(|i| {
                    let v: f64 = ((3 * index + 2 * i) % 7 + 1) as f64 * scale;
                    format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#)
                })
                .collect();
            format!(
                r#"<c:ser><c:idx val="{index}"/><c:order val="{index}"/><c:tx><c:v>{name}</c:v></c:tx><c:marker><c:symbol val="none"/></c:marker><c:val><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="4"/>{pts}</c:numLit></c:val><c:smooth val="0"/></c:ser>"#
            )
        })
        .collect();
    let legend: String = if legend_pos.is_empty() {
        String::new()
    } else {
        format!(r#"<c:legend><c:legendPos val="{legend_pos}"/><c:overlay val="0"/></c:legend>"#)
    };
    format!(
        r#"<c:chartSpace {CHART_NS}><c:chart><c:autoTitleDeleted val="0"/><c:plotArea><c:layout/><c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{series}<c:marker val="1"/><c:axId val="1"/><c:axId val="2"/></c:lineChart><c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:tickLblPos val="nextTo"/><c:crossAx val="2"/><c:crosses val="autoZero"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="out"/><c:tickLblPos val="nextTo"/><c:crossAx val="1"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx></c:plotArea>{legend}<c:plotVisOnly val="1"/></c:chart><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr><a:latin typeface="Calibri"/></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr></c:chartSpace>"#
    )
}

/// The left edge and width of the plot `source` draws, from its gridlines.
fn gridline_extent(source: &str) -> (f64, f64) {
    let line: &str = source
        .lines()
        .find(|line| line.contains("line(end: (") && !line.contains("line(end: (0pt"))
        .expect("a horizontal gridline");
    let number = |after: &str| -> f64 {
        let rest: &str = &line[line.find(after).expect(after) + after.len()..];
        rest[..rest.find("pt").expect("pt")]
            .parse()
            .expect("a number")
    };
    (number("dx: "), number("line(end: ("))
}

/// A worksheet line chart's plot runs from its widest value label to its
/// right legend, sized to its widest name: Windows Excel puts the plot 15.5pt
/// plus the widest label in from the chart's left edge, and its right edge
/// 47.5pt plus the widest name in from the right (a 330pt chart, 10pt
/// Calibri).
#[test]
fn a_worksheet_line_plot_spans_from_its_value_labels_to_its_legend_names() {
    let plot = |names: [&str; 2], scale: f64| -> (f64, f64) {
        let chart = chart_from_xml(&calibri_line_chart_xml(names, scale, "r"));
        let (x, w) = gridline_extent(&framed_source(&chart, 330.0, 216.0));
        (x, x + w)
    };
    let (left, right) = plot(["Ab", "Cd"], 1.0);
    assert!((left - 20.2).abs() < 1.0, "plot left {left}");
    assert!((right - 272.0).abs() < 1.5, "plot right {right}");
    let (_, long_right) = plot(["Abcdefghijklmnop", "Qrstuvwxyzabcdef"], 1.0);
    assert!((long_right - 208.0).abs() < 2.0, "plot right {long_right}");
    let (wide_left, _) = plot(["Ab", "Cd"], 10000.0);
    assert!((wide_left - 40.8).abs() < 1.5, "plot left {wide_left}");
}

/// Every value label of a worksheet line chart fits the box it is set in,
/// also where the plot's height thins the unit to one with wider labels than
/// the automatic one (issue #2714).
#[test]
fn a_worksheet_line_chart_value_label_fits_its_box_after_thinning() {
    for scale in [0.45, 0.5, 0.6, 1.0, 4.5, 450.0] {
        for height in [150.0, 216.0, 300.0, 400.0, 600.0] {
            let chart = chart_from_xml(&calibri_line_chart_xml(["Ab", "Cd"], scale, "r"));
            let source: String = framed_source(&chart, 330.0, height);
            for line in source
                .lines()
                .filter(|line| line.contains("#align(right + horizon)[#text(size: 10pt"))
            {
                let width: f64 = {
                    let rest: &str = &line[line.find("box(width: ").expect("box") + 11..];
                    rest[..rest.find("pt").expect("pt")]
                        .parse()
                        .expect("a width")
                };
                let tail: &str = &line[line.rfind(")[").expect("label") + 2..];
                let label: String = tail[..tail.find(']').expect("end")].replace('\\', "");
                let needed: f64 = crate::render::typst_gen::diagrams::chart_text_advance_em(
                    "Calibri", false, &label,
                )
                .expect("Calibri")
                    * 10.0;
                assert!(
                    needed <= width + 0.01,
                    "label {label:?} needs {needed}, box {width} (scale {scale}, height {height})",
                );
            }
        }
    }
}
