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
