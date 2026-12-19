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
