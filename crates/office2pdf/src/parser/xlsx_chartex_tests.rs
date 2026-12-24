//! Worksheet drawings holding Office 2016 "chartEx" charts (waterfall,
//! funnel, histogram, pareto, box-and-whisker, treemap, sunburst, region map)
//! inside `mc:AlternateContent`.
use super::*;

const CHARTEX_URI: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";

/// A workbook whose first sheet holds `cells` and a drawing with the given
/// anchors (the children of `xdr:wsDr`). Each `(rId, target, xml)` in
/// `parts` is written at `xl/charts/<target>` and related from the drawing.
pub(super) fn build_xlsx_with_drawing(
    cells: &[(&str, &str)],
    anchors: &str,
    parts: &[(&str, &str, &str)],
) -> Vec<u8> {
    use std::io::Write;
    let base = build_xlsx_bytes("Sheet1", cells);
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&base)).unwrap();
    let mut out = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(&mut out));
        let options = zip::write::SimpleFileOptions::default();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).unwrap();
            let name = entry.name().expect("entry name").into_owned();
            writer.start_file(&name, options).unwrap();
            if name == "xl/worksheets/sheet1.xml" {
                let mut xml = String::new();
                std::io::Read::read_to_string(&mut entry, &mut xml).unwrap();
                writer
                    .write_all(
                        xml.replace("</worksheet>", r#"<drawing r:id="rId1"/></worksheet>"#)
                            .as_bytes(),
                    )
                    .unwrap();
            } else {
                std::io::copy(&mut entry, &mut writer).unwrap();
            }
        }
        writer
            .start_file("xl/worksheets/_rels/sheet1.xml.rels", options)
            .unwrap();
        writer
            .write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/>
</Relationships>"#,
            )
            .unwrap();
        writer
            .start_file("xl/drawings/drawing1.xml", options)
            .unwrap();
        writer
            .write_all(
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"
          xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
          xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{anchors}</xdr:wsDr>"#
                )
                .as_bytes(),
            )
            .unwrap();
        writer
            .start_file("xl/drawings/_rels/drawing1.xml.rels", options)
            .unwrap();
        let mut rels = String::from(
            r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
        );
        for (rid, target, _) in parts {
            let rel_type = if target.starts_with("chartEx") {
                "http://schemas.microsoft.com/office/2014/relationships/chartEx"
            } else {
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart"
            };
            rels.push_str(&format!(
                r#"<Relationship Id="{rid}" Type="{rel_type}" Target="../charts/{target}"/>"#
            ));
        }
        rels.push_str("</Relationships>");
        writer.write_all(rels.as_bytes()).unwrap();
        for (_, target, xml) in parts {
            writer
                .start_file(format!("xl/charts/{target}"), options)
                .unwrap();
            writer.write_all(xml.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
    }
    out
}

/// A two-cell anchor holding a chartEx frame for `rid`, with the
/// "This chart isn't available in your version of Excel" text box Excel
/// writes as its `mc:Fallback`.
fn chartex_anchor_with_fallback(rid: &str, fallback_text: &str) -> String {
    format!(
        r#"<xdr:twoCellAnchor>
  <xdr:from><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
  <xdr:to><xdr:col>9</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>20</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>
  <mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">
    <mc:Choice xmlns:cx1="http://schemas.microsoft.com/office/drawing/2015/9/8/chartex" Requires="cx1">
      <xdr:graphicFrame macro="">
        <xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Chart 1"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>
        <xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm>
        <a:graphic><a:graphicData uri="{CHARTEX_URI}"><cx:chart xmlns:cx="{CHARTEX_URI}" r:id="{rid}"/></a:graphicData></a:graphic>
      </xdr:graphicFrame>
    </mc:Choice>
    <mc:Fallback>
      <xdr:sp macro="" textlink="">
        <xdr:nvSpPr><xdr:cNvPr id="2" name="Chart 1"/><xdr:cNvSpPr><a:spLocks noTextEdit="1"/></xdr:cNvSpPr></xdr:nvSpPr>
        <xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1" cy="1"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:ln w="9525"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></xdr:spPr>
        <xdr:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{fallback_text}</a:t></a:r></a:p></xdr:txBody>
      </xdr:sp>
    </mc:Fallback>
  </mc:AlternateContent>
  <xdr:clientData/>
</xdr:twoCellAnchor>"#
    )
}

fn sheet_text_box_text(page: &SheetPage) -> String {
    let mut text = String::new();
    for text_box in &page.text_boxes {
        text.push_str(&format!("{:?}", text_box));
    }
    text
}

/// Excel draws the chartEx chart named by `mc:Choice`; the `mc:Fallback`
/// text box is only for readers without chartEx support, so it never
/// prints. Its words used to print in the chart's place.
#[test]
fn chartex_fallback_text_box_is_not_printed() {
    let data = build_xlsx_with_drawing(
        &[("A1", "x")],
        &chartex_anchor_with_fallback("rId1", "fallbackplaceholder"),
        &[("rId1", "chartEx1.xml", "<cx:chartSpace/>")],
    );
    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let page = get_sheet_page(&doc, 0);
    assert!(
        !sheet_text_box_text(page).contains("fallbackplaceholder"),
        "the mc:Fallback text box must not be drawn"
    );
    assert!(page.shapes.is_empty(), "nor its outline");
}

/// A text box under an `mc:AlternateContent` whose Choice is not a chartEx
/// frame is unaffected.
#[test]
fn text_box_outside_chartex_alternate_content_is_kept() {
    let anchor = r#"<xdr:twoCellAnchor>
  <xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
  <xdr:to><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>
  <xdr:sp><xdr:spPr/><xdr:txBody><a:bodyPr/><a:p><a:r><a:t>plainbox</a:t></a:r></a:p></xdr:txBody></xdr:sp>
  <xdr:clientData/>
</xdr:twoCellAnchor>"#;
    let data = build_xlsx_with_drawing(&[("A1", "x")], anchor, &[]);
    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    assert!(sheet_text_box_text(get_sheet_page(&doc, 0)).contains("plainbox"));
}

// ---------------------------------------------------------------------------
// chartEx charts drawn as the classic chart they look like.
// ---------------------------------------------------------------------------

const CX_NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex""#;

const CX_AXES: &str = r#"<cx:axis id="0"><cx:catScaling gapWidth="0.5"/><cx:tickLabels/></cx:axis><cx:axis id="1"><cx:valScaling/><cx:majorGridlines/><cx:tickLabels/></cx:axis>"#;

/// A `cx:chartSpace` with one `cx:data` block, the plot area's series and
/// axes, and an optional legend.
fn chartex_space(data: &str, title: &str, series: &str, axes: &str, legend: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cx:chartSpace {CX_NS}><cx:chartData><cx:data id="0">{data}</cx:data></cx:chartData><cx:chart><cx:title pos="t" align="ctr" overlay="0"><cx:tx><cx:txData><cx:v>{title}</cx:v></cx:txData></cx:tx></cx:title><cx:plotArea><cx:plotAreaRegion>{series}</cx:plotAreaRegion>{axes}</cx:plotArea>{legend}</cx:chart></cx:chartSpace>"#
    )
}

/// The parsed workbook holding `cells`, `chartex_xml` as its one chartEx
/// part, and `names` as workbook-level defined names.
fn chartex_doc(cells: &[(&str, &str)], chartex_xml: &str, names: &[(&str, &str)]) -> Document {
    let mut data = build_xlsx_with_drawing(
        cells,
        &chartex_anchor_with_fallback("rId1", "fallbackplaceholder"),
        &[("rId1", "chartEx1.xml", chartex_xml)],
    );
    if !names.is_empty() {
        data = with_defined_names(&data, names);
    }
    XlsxParser
        .parse(&data, &ConvertOptions::default())
        .unwrap()
        .0
}

/// `data` with `names` added to `xl/workbook.xml` as hidden defined names,
/// the way Excel names every chartEx formula `_xlchart.v1.N`.
fn with_defined_names(data: &[u8], names: &[(&str, &str)]) -> Vec<u8> {
    use std::io::Write;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
    let mut out = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(&mut out));
        let options = zip::write::SimpleFileOptions::default();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).unwrap();
            let name = entry.name().expect("entry name").into_owned();
            writer.start_file(&name, options).unwrap();
            if name == "xl/workbook.xml" {
                let mut xml = String::new();
                std::io::Read::read_to_string(&mut entry, &mut xml).unwrap();
                let defined: String = names
                    .iter()
                    .map(|(name, range)| {
                        format!(r#"<definedName name="{name}" hidden="1">{range}</definedName>"#)
                    })
                    .collect();
                let xml = xml.replace(
                    "</sheets>",
                    &format!("</sheets><definedNames>{defined}</definedNames>"),
                );
                writer.write_all(xml.as_bytes()).unwrap();
            } else {
                std::io::copy(&mut entry, &mut writer).unwrap();
            }
        }
        writer.finish().unwrap();
    }
    out
}

fn only_chart(doc: &Document) -> &Chart {
    let page = get_sheet_page(doc, 0);
    assert_eq!(page.charts.len(), 1, "the chartEx chart should be parsed");
    &page.charts[0].chart
}

/// Rendered Typst source with Typst's `\-` escape undone.
fn rendered(doc: &Document) -> String {
    crate::render::typst_gen::generate_typst(doc)
        .unwrap()
        .source
        .replace("\\-", "-")
}

const WATERFALL_CELLS: &[(&str, &str)] = &[
    ("A1", "Item"),
    ("B1", "Amount"),
    ("A2", "Start"),
    ("A3", "Up"),
    ("A4", "Down"),
    ("A5", "End"),
    ("B2", "100"),
    ("B3", "45"),
    ("B4", "-20"),
    ("B5", "125"),
];

fn waterfall_series(subtotals: &str) -> String {
    format!(
        r#"<cx:series layoutId="waterfall" uniqueId="{{00000000-0000-0000-0000-000000000001}}"><cx:dataLabels pos="outEnd"><cx:visibility seriesName="0" categoryName="0" value="1"/></cx:dataLabels><cx:dataId val="0"/><cx:layoutPr><cx:subtotals>{subtotals}</cx:subtotals></cx:layoutPr></cx:series>"#
    )
}

/// Excel draws a waterfall's rises, falls and totals as floating columns
/// labelled with each point's own value, under a legend of "Increase",
/// "Decrease" and "Total". It used to print nothing at all.
#[test]
fn waterfall_chartex_is_drawn_as_floating_columns() {
    let xml = chartex_space(
        r#"<cx:strDim type="cat"><cx:f>_xlchart.v1.0</cx:f></cx:strDim><cx:numDim type="val"><cx:f>_xlchart.v1.1</cx:f></cx:numDim>"#,
        "Bridge",
        &waterfall_series(r#"<cx:idx val="0"/><cx:idx val="3"/>"#),
        CX_AXES,
        r#"<cx:legend pos="t" align="ctr" overlay="0"/>"#,
    );
    let doc = chartex_doc(
        WATERFALL_CELLS,
        &xml,
        &[
            ("_xlchart.v1.0", "Sheet1!$A$2:$A$5"),
            ("_xlchart.v1.1", "Sheet1!$B$2:$B$5"),
        ],
    );
    let chart = only_chart(&doc);
    assert_eq!(chart.chart_type, ChartType::Column);
    assert_eq!(chart.grouping, ChartGrouping::Stacked);
    assert_eq!(chart.categories, ["Start", "Up", "Down", "End"]);
    // The unpainted base each floating bar stands on; the totals have none.
    assert_eq!(chart.series[0].values[1..3], [100.0, 125.0]);
    assert!(chart.series[0].values[0].is_nan() && chart.series[0].values[3].is_nan());
    assert!(chart.series[0].legend_hidden);
    let source = rendered(&doc);
    for word in [
        "Bridge", "Increase", "Decrease", "Total", "-20", "45", "125",
    ] {
        assert!(source.contains(word), "{word} should print");
    }
    assert!(!source.contains("Series1"), "the base has no legend entry");
}

/// A funnel prints each stage's name beside a centred bar, the first stage
/// on top, with no value axis.
#[test]
fn funnel_chartex_is_drawn_as_centred_bars() {
    let xml = chartex_space(
        r#"<cx:strDim type="cat"><cx:f>Sheet1!$A$2:$A$4</cx:f></cx:strDim><cx:numDim type="val"><cx:f>Sheet1!$B$2:$B$4</cx:f></cx:numDim>"#,
        "Pipeline",
        r#"<cx:series layoutId="funnel" uniqueId="{00000000-0000-0000-0000-000000000002}"><cx:dataLabels pos="ctr"><cx:visibility seriesName="0" categoryName="0" value="1"/></cx:dataLabels><cx:dataId val="0"/></cx:series>"#,
        r#"<cx:axis id="0"><cx:catScaling gapWidth="0.06"/><cx:tickLabels/></cx:axis>"#,
        "",
    );
    let doc = chartex_doc(
        &[
            ("A2", "Leads"),
            ("A3", "Calls"),
            ("A4", "Wins"),
            ("B2", "500"),
            ("B3", "300"),
            ("B4", "40"),
        ],
        &xml,
        &[],
    );
    let chart = only_chart(&doc);
    assert_eq!(chart.chart_type, ChartType::Bar);
    // A bar chart runs bottom-up, so the first stage comes last.
    assert_eq!(chart.categories, ["Wins", "Calls", "Leads"]);
    assert_eq!(chart.series[0].values, [230.0, 100.0, 0.0]);
    assert_eq!(chart.series[1].values, [40.0, 300.0, 500.0]);
    let source = rendered(&doc);
    for word in ["Pipeline", "Leads", "500", "40"] {
        assert!(source.contains(word), "{word} should print");
    }
}

const HISTOGRAM_VALUES: [&str; 15] = [
    "3", "7", "8", "12", "13", "13", "15", "18", "21", "22", "25", "31", "34", "40", "41",
];

fn histogram_doc(binning: &str) -> Document {
    let cells: Vec<(String, &str)> = HISTOGRAM_VALUES
        .iter()
        .enumerate()
        .map(|(i, value)| (format!("A{}", i + 2), *value))
        .collect();
    let cells: Vec<(&str, &str)> = cells.iter().map(|(at, v)| (at.as_str(), *v)).collect();
    let xml = chartex_space(
        r#"<cx:numDim type="val"><cx:f>Sheet1!$A$2:$A$16</cx:f></cx:numDim>"#,
        "Scores",
        &format!(
            r#"<cx:series layoutId="clusteredColumn" uniqueId="{{00000000-0000-0000-0000-000000000003}}"><cx:dataId val="0"/><cx:layoutPr>{binning}</cx:layoutPr></cx:series>"#
        ),
        CX_AXES,
        "",
    );
    chartex_doc(&cells, &xml, &[])
}

/// With no stated bins, Excel picks the width by Scott's rule (rounded,
/// here 17) from the smallest value, closed on the right.
#[test]
fn histogram_chartex_counts_its_automatic_bins() {
    let doc = histogram_doc(r#"<cx:binning intervalClosed="r"/>"#);
    let chart = only_chart(&doc);
    assert_eq!(chart.categories, ["[3, 20]", "(20, 37]", "(37, 54]"]);
    assert_eq!(chart.series[0].values, [8.0, 5.0, 2.0]);
}

/// A stated bin width, with underflow and overflow bins.
#[test]
fn histogram_chartex_honours_its_bin_width_and_overflow_bins() {
    let doc = histogram_doc(
        r#"<cx:binning intervalClosed="r" underflow="10" overflow="30"><cx:binSize val="5"/></cx:binning>"#,
    );
    let chart = only_chart(&doc);
    assert_eq!(
        chart.categories,
        [
            "≤ 10", "(10, 15]", "(15, 20]", "(20, 25]", "(25, 30]", "> 30"
        ]
    );
    assert_eq!(chart.series[0].values, [3.0, 4.0, 1.0, 3.0, 0.0, 4.0]);
}

/// A pareto sums each category, sorts the columns largest first, and lays
/// the cumulative share over them on a 0-100% axis.
#[test]
fn pareto_chartex_sorts_its_columns_and_adds_the_cumulative_line() {
    let xml = chartex_space(
        r#"<cx:strDim type="cat"><cx:f>Sheet1!$A$2:$A$6</cx:f></cx:strDim><cx:numDim type="val"><cx:f>Sheet1!$B$2:$B$6</cx:f></cx:numDim>"#,
        "Causes",
        r#"<cx:series layoutId="clusteredColumn" uniqueId="{00000000-0000-0000-0000-000000000004}"><cx:dataId val="0"/><cx:layoutPr><cx:aggregation/></cx:layoutPr><cx:axisId val="1"/></cx:series><cx:series layoutId="paretoLine" ownerIdx="0" uniqueId="{00000000-0000-0000-0000-000000000005}"><cx:axisId val="2"/></cx:series>"#,
        r#"<cx:axis id="0"><cx:catScaling gapWidth="0"/><cx:tickLabels/></cx:axis><cx:axis id="1"><cx:valScaling/><cx:tickLabels/></cx:axis><cx:axis id="2"><cx:valScaling max="1" min="0"/><cx:units unit="percentage"/><cx:tickLabels/></cx:axis>"#,
        "",
    );
    let doc = chartex_doc(
        &[
            ("A2", "Q"),
            ("A3", "R"),
            ("A4", "S"),
            ("A5", "Q"),
            ("A6", "R"),
            ("B2", "2"),
            ("B3", "1"),
            ("B4", "5"),
            ("B5", "4"),
            ("B6", "3"),
        ],
        &xml,
        &[],
    );
    let chart = only_chart(&doc);
    assert_eq!(chart.categories, ["Q", "S", "R"]);
    assert_eq!(chart.series[0].values, [6.0, 5.0, 4.0]);
    assert_eq!(chart.series[1].values, [0.4, 11.0 / 15.0, 1.0]);
    let axis = chart.secondary_value_axis.as_ref().expect("a 0-100% axis");
    assert_eq!(axis.number_format.as_deref(), Some("0%"));
    assert!(rendered(&doc).contains("100%"));
}

const BOX_CELLS: &[(&str, &str)] = &[
    ("A1", "1"),
    ("A2", "2"),
    ("A3", "3"),
    ("A4", "4"),
    ("A5", "5"),
    ("A6", "6"),
    ("A7", "7"),
    ("A8", "40"),
    ("B1", "2"),
    ("B2", "4"),
    ("B3", "6"),
    ("B4", "8"),
];

fn box_series(id: usize, visibility: &str, labels: &str) -> String {
    format!(
        r#"<cx:series layoutId="boxWhisker" uniqueId="{{00000000-0000-0000-0000-00000000000{id}}}">{labels}<cx:dataId val="{id}"/><cx:layoutPr>{visibility}<cx:statistics quartileMethod="exclusive"/></cx:layoutPr></cx:series>"#
    )
}

/// The box-and-whisker part two series of values make, with `series` as its
/// plot area's series.
fn box_doc(series: &str) -> Document {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cx:chartSpace {CX_NS}><cx:chartData><cx:data id="0"><cx:numDim type="val"><cx:f>Sheet1!$A$1:$A$8</cx:f></cx:numDim></cx:data><cx:data id="1"><cx:numDim type="val"><cx:f>Sheet1!$B$1:$B$4</cx:f></cx:numDim></cx:data></cx:chartData><cx:chart><cx:title pos="t" align="ctr" overlay="0"/><cx:plotArea><cx:plotAreaRegion>{series}</cx:plotAreaRegion><cx:axis id="0"><cx:catScaling gapWidth="1"/><cx:tickLabels/></cx:axis><cx:axis id="1"><cx:valScaling/><cx:majorGridlines/><cx:tickLabels/></cx:axis></cx:plotArea></cx:chart></cx:chartSpace>"#
    );
    chartex_doc(BOX_CELLS, &xml, &[])
}

fn axis_marks(chart: &Chart) -> &[crate::ir::ChartMark] {
    match &chart.ex_plot {
        Some(crate::ir::ChartExPlot::AxisMarks(marks)) => marks,
        other => panic!("expected box marks, got {other:?}"),
    }
}

/// Excel draws one box per series side by side in the category's band, each
/// from the first to the third quartile with whiskers, a median line and a
/// mean marker, over value axis ticks and the placeholder title. It used to
/// print nothing.
#[test]
fn box_whisker_chartex_draws_boxes_over_axes() {
    let doc = box_doc(&format!(
        "{}{}",
        box_series(0, "", ""),
        box_series(1, "", "")
    ));
    let chart = only_chart(&doc);
    assert_eq!(chart.chart_type, ChartType::Column);
    assert_eq!(chart.categories, ["1"]);
    let marks = axis_marks(chart);
    let boxes: Vec<(f64, f64, f64, f64)> = marks
        .iter()
        .filter_map(|mark| match mark.shape {
            crate::ir::ChartMarkShape::Rect { x0, y0, x1, y1 } => Some((x0, y0, x1, y1)),
            _ => None,
        })
        .collect();
    // QUARTILE.EXC of 1..7 and 40, and of 2, 4, 6, 8.
    assert_eq!(boxes.len(), 2);
    assert_eq!((boxes[0].1, boxes[0].3), (2.25, 6.75));
    assert_eq!((boxes[1].1, boxes[1].3), (2.5, 7.5));
    // Side by side, the pair centred in the band.
    assert!(boxes[0].2 < boxes[1].0);
    assert!(((boxes[0].0 + boxes[1].2) / 2.0 - 0.5).abs() < 1e-9);
    // The outlier is a point, the whisker stops at 7.
    assert!(marks.iter().any(|mark| matches!(
        mark.shape,
        crate::ir::ChartMarkShape::Circle { y, .. } if y == 40.0
    )));
    assert!(marks.iter().any(|mark| matches!(
        mark.shape,
        crate::ir::ChartMarkShape::Line { y0, y1, .. } if y0 == 7.0 && y1 == 7.0
    )));
    let source = rendered(&doc);
    for word in ["Chart Title", "40", "20"] {
        assert!(source.contains(word), "{word} should print");
    }
    assert!(
        !source.contains("Series"),
        "the shell series have no visible names"
    );
}

/// With data labels, each box prints its five statistics and its mean.
#[test]
fn box_whisker_chartex_labels_its_statistics() {
    let doc = box_doc(&box_series(
        1,
        "",
        r#"<cx:dataLabels><cx:visibility seriesName="0" categoryName="0" value="1"/></cx:dataLabels>"#,
    ));
    let labels: Vec<String> = axis_marks(only_chart(&doc))
        .iter()
        .filter_map(|mark| match &mark.shape {
            crate::ir::ChartMarkShape::Label { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["8", "7.5", "5", "2.5", "2", "5"]);
}

/// Excel sets the quartile labels at the box's right edge, the whisker
/// ends' at their caps, and the mean's past its marker, not all at the
/// box's centre.
#[test]
fn box_whisker_chartex_labels_sit_right_of_their_marks() {
    use crate::ir::ChartMarkShape;
    let doc = box_doc(&format!(
        "{}{}",
        box_series(
            1,
            "",
            r#"<cx:dataLabels pos="r"><cx:visibility seriesName="0" categoryName="0" value="1"/></cx:dataLabels>"#,
        ),
        box_series(0, "", "")
    ));
    let marks = axis_marks(only_chart(&doc));
    let box_right: f64 = marks
        .iter()
        .find_map(|mark| match mark.shape {
            ChartMarkShape::Rect { x0, x1, .. } => Some(x0.max(x1)),
            _ => None,
        })
        .unwrap();
    let cap_right: f64 = marks
        .iter()
        .find_map(|mark| match mark.shape {
            ChartMarkShape::Line { x0, x1, y0, y1 } if y0 == y1 && y0 == 8.0 => Some(x0.max(x1)),
            _ => None,
        })
        .unwrap();
    let mean_x: f64 = marks
        .iter()
        .find_map(|mark| match mark.shape {
            ChartMarkShape::Cross { x, .. } => Some(x),
            _ => None,
        })
        .unwrap();
    let labels: Vec<(String, f64, f64)> = marks
        .iter()
        .filter_map(|mark| match &mark.shape {
            ChartMarkShape::Label { x, dx_pt, text, .. } => Some((text.clone(), *x, *dx_pt)),
            _ => None,
        })
        .collect();
    let at = |index: usize| (labels[index].1, labels[index].2);
    for (index, label) in labels.iter().enumerate().take(4).skip(1) {
        assert_eq!(at(index).0, box_right, "{label:?}");
    }
    assert_eq!(at(0).0, cap_right);
    assert_eq!(at(4).0, cap_right);
    assert_eq!(at(5).0, mean_x);
    assert!(at(5).1 > at(1).1, "the mean's label clears its marker");
    let first_label: usize = marks
        .iter()
        .position(|mark| matches!(mark.shape, ChartMarkShape::Label { .. }))
        .unwrap();
    assert!(
        marks[first_label..]
            .iter()
            .all(|mark| matches!(mark.shape, ChartMarkShape::Label { .. })),
        "labels print over every box"
    );
}

/// A treemap with a three-level hierarchy whose blank cells continue the
/// parent above. Leaves are labelled with their names, top-level branches
/// get their own colour and their name over their corner.
fn hierarchy_doc(layout: &str) -> Document {
    let xml = chartex_space(
        r#"<cx:strDim type="cat"><cx:f>_xlchart.v1.0</cx:f></cx:strDim><cx:numDim type="size"><cx:f>_xlchart.v1.1</cx:f></cx:numDim>"#,
        "Tree",
        &format!(
            r#"<cx:series layoutId="{layout}"><cx:dataLabels pos="ctr"><cx:visibility seriesName="0" categoryName="1" value="0"/></cx:dataLabels><cx:dataId val="0"/><cx:layoutPr/></cx:series>"#
        ),
        "",
        "",
    );
    chartex_doc(
        &[
            ("A1", "North"),
            ("B1", "Alpha"),
            ("C1", "Aa"),
            ("D1", "3"),
            ("C2", "Ab"),
            ("D2", "5"),
            ("B3", "Beta"),
            ("C3", "Ba"),
            ("D3", "4"),
            ("A4", "South"),
            ("B4", "Gamma"),
            ("D4", "6"),
            ("B5", "Delta"),
            ("D5", "2"),
        ],
        &xml,
        &[
            ("_xlchart.v1.0", "Sheet1!$A$1:$C$5"),
            ("_xlchart.v1.1", "Sheet1!$D$1:$D$5"),
        ],
    )
}

fn tree_nodes(chart: &Chart) -> &[crate::ir::ChartTreeNode] {
    match &chart.ex_plot {
        Some(crate::ir::ChartExPlot::Treemap(nodes) | crate::ir::ChartExPlot::Sunburst(nodes)) => {
            nodes
        }
        other => panic!("expected a hierarchy, got {other:?}"),
    }
}

#[test]
fn treemap_chartex_reads_the_hierarchy_and_prints_its_labels() {
    let doc = hierarchy_doc("treemap");
    let chart = only_chart(&doc);
    let nodes = tree_nodes(chart);
    // Largest first at every level: North (12) before South (8).
    let names: Vec<&str> = nodes.iter().map(|node| node.name.as_str()).collect();
    assert_eq!(names, ["North", "South"]);
    assert_eq!((nodes[0].value, nodes[1].value), (12.0, 8.0));
    let alpha = &nodes[0].children[0];
    assert_eq!(alpha.name, "Alpha");
    let leaves: Vec<&str> = alpha.children.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(leaves, ["Ab", "Aa"]);
    // A row ending one level early is a leaf there.
    assert!(nodes[1].children[0].children.is_empty());
    assert_eq!(nodes[1].children[0].label, "Gamma");
    assert!(nodes[1].children.iter().all(|n| n.color_index == 1));
    let source = rendered(&doc);
    // Each name prints once in its cell, and again on the chart.
    for word in ["North", "South", "Ab", "Aa", "Ba", "Gamma", "Delta"] {
        assert_eq!(source.matches(&format!("[{word}]")).count(), 2, "{word}");
    }
    assert!(source.contains("Tree"));
    // Middle levels are not labelled.
    assert_eq!(source.matches("[Alpha]").count(), 1);
    assert!(!source.contains("Bar Chart") && !source.contains("Column Chart"));
}

/// A sunburst draws a ring per level around a hole and labels its segments.
#[test]
fn sunburst_chartex_draws_rings() {
    let doc = hierarchy_doc("sunburst");
    let source = rendered(&doc);
    // Two branches, four middle nodes or early leaves, three deep leaves.
    assert_eq!(source.matches("polygon(").count(), 9, "{source}");
    for word in ["North", "South"] {
        assert_eq!(source.matches(&format!("[{word}]")).count(), 2, "{word}");
    }
}

/// `data` as standard base64.
fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (i, b)| acc | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A region map draws the regions Excel cached, shading the ones the data
/// names, with the colour scale and the data credits Excel prints.
#[test]
fn region_map_chartex_draws_cached_regions_and_credits() {
    let cache = r#"<cx:clear xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex"><cx:geoLocationQueryResults><cx:geoLocationQueryResult><cx:geoLocationQuery countryRegion="Squareland" entityType="countryRegion"/><cx:geoLocations><cx:geoLocation latitude="5" longitude="15" entityName="Squareland" entityType="countryRegion"/></cx:geoLocations></cx:geoLocationQueryResult></cx:geoLocationQueryResults><cx:geoDataEntityQueryResults><cx:geoDataEntityQueryResult><cx:geoDataEntityQuery entityType="countryRegion" entityId="1"/><cx:geoData entityName="Squareland" entityId="1" east="20" west="10" north="10" south="0"><cx:geoPolygons><cx:geoPolygon numPoints="4" polygonId="1" pcaRings="1,gy4y10m6Bg25v30m6Bgy4y10m6B-x4y10m6B"/></cx:geoPolygons><cx:copyrights><cx:copyright>Mapmakers</cx:copyright></cx:copyrights></cx:geoData></cx:geoDataEntityQueryResult><cx:geoDataEntityQueryResult><cx:geoDataEntityQuery entityType="countryRegion" entityId="2"/><cx:geoData entityName="Triangleland" entityId="2" east="40" west="30" north="10" south="0"><cx:geoPolygons><cx:geoPolygon numPoints="3" polygonId="2" pcaRings="1,g25x857rQg-r4x__iE-o68u__iE"/></cx:geoPolygons></cx:geoData></cx:geoDataEntityQueryResult></cx:geoDataEntityQueryResults></cx:clear>"#;
    // One stored DEFLATE block holding the cache.
    let mut deflated = vec![0x01];
    let len = cache.len() as u16;
    deflated.extend_from_slice(&len.to_le_bytes());
    deflated.extend_from_slice(&(!len).to_le_bytes());
    deflated.extend_from_slice(cache.as_bytes());
    let series = format!(
        r#"<cx:series layoutId="regionMap"><cx:tx><cx:txData><cx:v>Score</cx:v></cx:txData></cx:tx><cx:dataId val="0"/><cx:layoutPr><cx:geography cultureLanguage="en-US" cultureRegion="GB" attribution="Powered by Bing"><cx:geoCache provider="{{E9337A44-BEBE-4D9F-B70C-5C5E7DAFC167}}"><cx:binary>{}</cx:binary></cx:geoCache></cx:geography></cx:layoutPr></cx:series>"#,
        base64(&deflated)
    );
    let xml = chartex_space(
        r#"<cx:strDim type="cat"><cx:f>Sheet1!$A$1:$A$1</cx:f></cx:strDim><cx:numDim type="colorVal"><cx:f>Sheet1!$B$1:$B$1</cx:f></cx:numDim>"#,
        "Map",
        &series,
        "",
        r#"<cx:legend pos="r" align="min" overlay="0"/>"#,
    );
    let doc = chartex_doc(&[("A1", "Squareland"), ("B1", "7")], &xml, &[]);
    let chart = only_chart(&doc);
    let Some(crate::ir::ChartExPlot::RegionMap(map)) = &chart.ex_plot else {
        panic!("expected a region map");
    };
    assert_eq!(map.regions.len(), 2);
    assert_eq!(map.regions[0].value, Some(7.0));
    assert_eq!(map.regions[1].value, None);
    assert_eq!(map.copyrights, ["Mapmakers"]);
    let source = rendered(&doc);
    assert_eq!(source.matches("polygon(").count(), 2, "{source}");
    for word in ["Map", "Score", "Powered by Bing", "Mapmakers"] {
        assert!(source.contains(word), "{word} should print");
    }
}

/// A funnel as Excel writes one whose title was typed into the chart (the
/// text in `cx:title/cx:txPr`, no `cx:tx`), with its own fill and outline,
/// and a category axis number format.
#[test]
fn funnel_chartex_keeps_its_typed_title_fill_and_category_format() {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cx:chartSpace {CX_NS}><cx:chartData><cx:data id="0"><cx:numDim type="val"><cx:f>Sheet1!$A$1:$A$3</cx:f></cx:numDim></cx:data></cx:chartData><cx:chart><cx:title pos="t" align="ctr" overlay="0"><cx:txPr><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Typed heading</a:t></a:r></a:p></cx:txPr></cx:title><cx:plotArea><cx:plotAreaRegion><cx:series layoutId="funnel"><cx:spPr><a:solidFill><a:srgbClr val="C55A11"/></a:solidFill><a:ln w="12600"><a:solidFill><a:srgbClr val="00B050"/></a:solidFill></a:ln></cx:spPr><cx:dataLabels><cx:visibility seriesName="0" categoryName="0" value="1"/></cx:dataLabels><cx:dataId val="0"/></cx:series></cx:plotAreaRegion><cx:axis id="0"><cx:catScaling gapWidth="0.06"/><cx:tickLabels/><cx:numFmt formatCode="0.00E+00" sourceLinked="0"/></cx:axis></cx:plotArea></cx:chart></cx:chartSpace>"#
    );
    let doc = chartex_doc(&[("A1", "9"), ("A2", "6"), ("A3", "2")], &xml, &[]);
    let chart = only_chart(&doc);
    assert_eq!(chart.title.as_deref(), Some("Typed heading"));
    assert_eq!(
        chart.series[1].fill,
        Some(crate::ir::Color::new(0xC5, 0x5A, 0x11))
    );
    assert_eq!(
        chart.category_axis_number_format.as_deref(),
        Some("0.00E+00")
    );
    let source = rendered(&doc);
    assert!(source.contains("1.00E+00"), "{source}");
    assert!(!source.contains("Chart Title"));
}

/// A chartEx title that states no run properties prints as Excel's chartEx
/// default, 14pt regular grey, not the classic family's bold black; one that
/// states its own keeps them.
#[test]
fn chartex_title_defaults_to_regular_grey_and_keeps_its_own_run_properties() {
    let plain = chartex_doc(
        WATERFALL_CELLS,
        &chartex_space(
            r#"<cx:strDim type="cat"><cx:f>Sheet1!$A$2:$A$5</cx:f></cx:strDim><cx:numDim type="val"><cx:f>Sheet1!$B$2:$B$5</cx:f></cx:numDim>"#,
            "Bridge",
            &waterfall_series(""),
            CX_AXES,
            "",
        ),
        &[],
    );
    let style = only_chart(&plain).title_text_style;
    assert_eq!(style.size_pt, Some(14.0));
    assert_eq!(style.bold, Some(false));
    assert_eq!(style.color, Some(crate::ir::Color::new(0x59, 0x59, 0x59)));
    assert!(!rendered(&plain).contains("weight: \"bold\")[Bridge]"));
    // Laid out as a chartEx: its plot starts where Excel's does, whatever
    // the title's size.
    assert!(matches!(
        &only_chart(&plain).ex_plot,
        Some(crate::ir::ChartExPlot::Classic(_))
    ));

    let typed = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cx:chartSpace {CX_NS}><cx:chartData><cx:data id="0"><cx:numDim type="val"><cx:f>Sheet1!$A$1:$A$3</cx:f></cx:numDim></cx:data></cx:chartData><cx:chart><cx:title pos="t" align="ctr" overlay="0"><cx:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr/></a:pPr><a:r><a:rPr lang="en-US" sz="1800" b="1"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></a:rPr><a:t>Typed heading</a:t></a:r></a:p></cx:txPr></cx:title><cx:plotArea><cx:plotAreaRegion><cx:series layoutId="funnel"><cx:dataId val="0"/></cx:series></cx:plotAreaRegion><cx:axis id="0"><cx:catScaling gapWidth="0.06"/><cx:tickLabels/></cx:axis></cx:plotArea></cx:chart></cx:chartSpace>"#
    );
    let doc = chartex_doc(&[("A1", "9"), ("A2", "6"), ("A3", "2")], &typed, &[]);
    let style = only_chart(&doc).title_text_style;
    assert_eq!(style.size_pt, Some(18.0));
    assert_eq!(style.bold, Some(true));
    assert_eq!(style.color, Some(crate::ir::Color::new(0xC0, 0x00, 0x00)));
}

/// What a chartEx part leaves to its style part prints as Excel's chartEx
/// defaults: 9pt #595959 axis and legend text, #D9D9D9 hairline gridlines,
/// category axis and chart-area outline, and no value axis line. What the
/// part states for its axes, gridlines, legend and chart area is kept.
#[test]
fn chartex_axes_legend_and_area_default_to_excels_chartex_style() {
    let cells = WATERFALL_CELLS;
    let data = r#"<cx:strDim type="cat"><cx:f>Sheet1!$A$2:$A$5</cx:f></cx:strDim><cx:numDim type="val"><cx:f>Sheet1!$B$2:$B$5</cx:f></cx:numDim>"#;
    let doc = chartex_doc(
        cells,
        &chartex_space(
            data,
            "Bridge",
            &waterfall_series(""),
            CX_AXES,
            r#"<cx:legend pos="t" align="ctr" overlay="0"/>"#,
        ),
        &[],
    );
    let chart = only_chart(&doc);
    let grey = crate::ir::Color::new(0x59, 0x59, 0x59);
    let rule = crate::ir::Color::new(0xD9, 0xD9, 0xD9);
    for style in [
        chart.category_axis_text_style,
        chart.value_axis_text_style,
        chart.legend_text_style,
    ] {
        assert_eq!(style.size_pt, Some(9.0));
        assert_eq!(style.color, Some(grey));
    }
    assert!(matches!(
        chart.major_gridline_line,
        ChartLine::Explicit { color: Some(c), .. } if c == rule
    ));
    assert!(matches!(
        chart.category_axis_line,
        ChartLine::Explicit { color: Some(c), .. } if c == rule
    ));
    assert_eq!(chart.value_axis_line, ChartLine::Suppressed);
    assert!(matches!(
        chart.chart_area_outline,
        crate::ir::ChartAreaOutline::Explicit { color: Some(c), .. } if c == rule
    ));

    let line = r#"<cx:spPr><a:ln w="0"><a:solidFill><a:srgbClr val="B3B3B3"/></a:solidFill></a:ln></cx:spPr>"#;
    let text = r#"<cx:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1200" b="0"/></a:pPr><a:endParaRPr lang="en-US" sz="1000"/></a:p></cx:txPr>"#;
    let stated = chartex_space(
        data,
        "Bridge",
        &waterfall_series(""),
        &format!(
            r#"<cx:axis id="0"><cx:catScaling gapWidth="0.5"/><cx:majorTickMarks type="out"/><cx:tickLabels/>{line}{text}</cx:axis><cx:axis id="1"><cx:valScaling/><cx:majorGridlines>{line}</cx:majorGridlines><cx:tickLabels/>{line}{text}</cx:axis>"#
        ),
        &format!(r#"<cx:legend pos="r" align="ctr" overlay="0">{text}</cx:legend>"#),
    )
    .replace(
        "</cx:chart></cx:chartSpace>",
        r#"</cx:chart><cx:spPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:ln w="0"><a:noFill/></a:ln></cx:spPr></cx:chartSpace>"#,
    );
    let doc = chartex_doc(cells, &stated, &[]);
    let chart = only_chart(&doc);
    assert_eq!(chart.value_axis_text_style.size_pt, Some(10.0));
    assert_eq!(chart.legend_text_style.size_pt, Some(10.0));
    // The size counts where the end mark states it, not the paragraph.
    let unmarked = stated.replace(r#" sz="1000"/></a:p>"#, "/></a:p>");
    let doc = chartex_doc(cells, &unmarked, &[]);
    assert_eq!(only_chart(&doc).value_axis_text_style.size_pt, Some(9.0));
    // Excel prints a chartEx line of no width not at all.
    assert_eq!(chart.major_gridline_line, ChartLine::Suppressed);
    assert_eq!(chart.value_axis_line, ChartLine::Suppressed);
    assert_eq!(
        chart.category_axis_major_tick_mark,
        crate::ir::AxisTickMark::Outside
    );
    assert_eq!(
        chart.chart_area_outline,
        crate::ir::ChartAreaOutline::Suppressed
    );
}

/// A funnel point's own `cx:dataLabel` outranks the series' labels: its
/// number format, what it shows and its separator; a hidden point prints
/// none, and a series with no name prints Excel's "Series1".
#[test]
fn funnel_chartex_point_labels_keep_their_own_format_and_visibility() {
    let xml = chartex_space(
        r#"<cx:strDim type="cat"><cx:f>Sheet1!$A$2:$A$5</cx:f></cx:strDim><cx:numDim type="val"><cx:f>Sheet1!$B$2:$B$5</cx:f></cx:numDim>"#,
        "Pipeline",
        r#"<cx:series layoutId="funnel"><cx:dataLabels pos="ctr"><cx:visibility seriesName="0" categoryName="1" value="1"/><cx:separator>; </cx:separator><cx:dataLabel idx="0"><cx:numFmt formatCode="0.00%" sourceLinked="0"/><cx:visibility seriesName="0" categoryName="0" value="1"/></cx:dataLabel><cx:dataLabel idx="1"><cx:visibility seriesName="1" categoryName="0" value="0"/></cx:dataLabel><cx:dataLabelHidden idx="2"/></cx:dataLabels><cx:dataId val="0"/></cx:series>"#,
        r#"<cx:axis id="0"><cx:catScaling gapWidth="0.06"/><cx:tickLabels/></cx:axis>"#,
        "",
    );
    let doc = chartex_doc(
        &[
            ("A2", "Leads"),
            ("A3", "Calls"),
            ("A4", "Demos"),
            ("A5", "Wins"),
            ("B2", "5"),
            ("B3", "3"),
            ("B4", "2"),
            ("B5", "1"),
        ],
        &xml,
        &[],
    );
    let source = rendered(&doc);
    for label in ["500.00%", "Series1", "Wins; 1"] {
        assert!(source.contains(label), "{label} should print: {source}");
    }
    assert!(
        !source.contains("Demos; 2"),
        "a hidden label prints nothing"
    );
    assert!(!source.contains("Leads; 5"));
    let line = source
        .lines()
        .find(|line| line.contains("[Wins; 1]"))
        .unwrap();
    assert!(!line.contains("bold"), "labels print regular: {line}");
}

/// Excel runs a sunburst's labels along the radius, turned to read left to
/// right: the bottom leaf of the probe reads straight down.
#[test]
fn sunburst_chartex_labels_run_along_the_radius() {
    let source = rendered(&hierarchy_doc("sunburst"));
    let line = source
        .lines()
        .find(|line| line.contains("[Ba]"))
        .expect("the bottom leaf is labelled");
    assert!(line.contains("rotate(90deg"), "{line}");
}

/// Excel orders a level's equal siblings last first: it sorts them smallest
/// first, in sheet order, and draws that order reversed.
#[test]
fn sunburst_chartex_orders_equal_siblings_last_first() {
    let xml = chartex_space(
        r#"<cx:strDim type="cat"><cx:f>Sheet1!$A$1:$B$3</cx:f></cx:strDim><cx:numDim type="size"><cx:f>Sheet1!$C$1:$C$3</cx:f></cx:numDim>"#,
        "Tree",
        r#"<cx:series layoutId="sunburst"><cx:dataLabels pos="ctr"><cx:visibility seriesName="0" categoryName="1" value="0"/></cx:dataLabels><cx:dataId val="0"/><cx:layoutPr/></cx:series>"#,
        "",
        "",
    );
    let doc = chartex_doc(
        &[
            ("A1", "Top"),
            ("B1", "x"),
            ("C1", "3"),
            ("B2", "y"),
            ("C2", "4"),
            ("B3", "z"),
            ("C3", "4"),
        ],
        &xml,
        &[],
    );
    let names: Vec<&str> = tree_nodes(only_chart(&doc))[0]
        .children
        .iter()
        .map(|node| node.name.as_str())
        .collect();
    assert_eq!(names, ["z", "y", "x"]);
}

/// A chartEx part nested far deeper than any real one is refused: the walks
/// over its tree recurse once per level and would overflow the stack.
#[test]
fn a_very_deeply_nested_chartex_part_does_not_overflow_the_stack() {
    let depth = 200_000;
    let title = format!("{}t{}", "<cx:x>".repeat(depth), "</cx:x>".repeat(depth));
    let xml = chartex_space("", &title, &waterfall_series(""), "", "");
    let doc = chartex_doc(&[("A1", "1")], &xml, &[]);
    assert!(!doc.pages.is_empty());
}

/// A hierarchy's tree is one level deep per cached `cx:lvl`, so the levels
/// are capped too.
#[test]
fn a_hierarchy_with_very_many_levels_does_not_overflow_the_stack() {
    let levels: String = r#"<cx:lvl ptCount="1"><cx:pt idx="0">n</cx:pt></cx:lvl>"#.repeat(50_000);
    let data = format!(
        r#"<cx:strDim type="cat">{levels}</cx:strDim><cx:numDim type="size"><cx:lvl ptCount="1"><cx:pt idx="0">5</cx:pt></cx:lvl></cx:numDim>"#
    );
    let series = r#"<cx:series layoutId="sunburst"><cx:dataId val="0"/><cx:layoutPr/></cx:series>"#;
    let doc = chartex_doc(
        &[("A1", "1")],
        &chartex_space(&data, "t", series, "", ""),
        &[],
    );
    assert!(!rendered(&doc).is_empty());
}

// ---------------------------------------------------------------------------
// The Windows layout: Excel's own exports of the same charts, 360pt x 216pt.
// ---------------------------------------------------------------------------

/// The Typst source of a chartEx chart of `values` over `names`, laid out for
/// Windows.
fn windows_source(
    names: &[&str],
    values: &[f64],
    series: &str,
    axes: &str,
    legend: &str,
) -> String {
    let point = |(at, value): (usize, String)| format!(r#"<cx:pt idx="{at}">{value}</cx:pt>"#);
    let level = |points: Vec<String>| -> String {
        let count: usize = points.len();
        let points: String = points.into_iter().enumerate().map(point).collect();
        format!(r#"<cx:lvl ptCount="{count}">{points}</cx:lvl>"#)
    };
    let mut data = String::new();
    if !names.is_empty() {
        let names = level(names.iter().map(ToString::to_string).collect());
        data += &format!(r#"<cx:strDim type="cat">{names}</cx:strDim>"#);
    }
    let numbers = level(values.iter().map(f64::to_string).collect());
    data += &format!(r#"<cx:numDim type="val">{numbers}</cx:numDim>"#);
    let mut doc = chartex_doc(
        &[("A1", "x")],
        &chartex_space(&data, "Titled", series, axes, legend),
        &[],
    );
    let crate::ir::Page::Sheet(page) = &mut doc.pages[0] else {
        panic!("expected a sheet page");
    };
    let chart = &mut page.charts[0];
    chart.chart.axis_details.windows_worksheet = true;
    chart.chart.text_font_family = Some("Calibri".to_string());
    let placement = chart.placement.as_mut().expect("a placed chart");
    (placement.width, placement.height) = (360.0, 216.0);
    rendered(&doc)
}

/// The number after `key` in `line`.
fn number_after(line: &str, key: &str) -> f64 {
    let rest: &str = &line[line.find(key).expect("the key is there") + key.len()..];
    let end: usize = rest
        .find(|letter: char| !(letter.is_ascii_digit() || "-.".contains(letter)))
        .unwrap_or(rest.len());
    rest[..end].parse().expect("a number")
}

fn assert_near(found: f64, excel: f64, what: &str) {
    assert!(
        (found - excel).abs() < 0.6,
        "{what}: {found}, Excel {excel}"
    );
}

/// The baselines `text` is set on.
fn baselines(source: &str, text: &str) -> Vec<f64> {
    source
        .lines()
        .filter(|line| line.contains("place(") && line.contains(&format!("[{text}]")))
        .map(|line| number_after(line, "dy: "))
        .collect()
}

/// The filled boxes: left, top, width and height.
fn boxes(source: &str) -> Vec<[f64; 4]> {
    source
        .lines()
        .filter(|line| line.contains("rect(width: ") && !line.contains("fill: none"))
        .map(|line| ["dx: ", "dy: ", "rect(width: ", "height: "].map(|key| number_after(line, key)))
        .collect()
}

const SIX: [&str; 6] = ["Alpha", "Bravo", "Chart", "Delta", "Early", "Fable"];

/// A rising column's label stands on it and a falling one's hangs from it,
/// lines join the columns, and the plot starts where Excel's does below the
/// title and the legend.
#[test]
fn a_waterfall_stands_where_excel_for_windows_puts_it() {
    let source = windows_source(
        &SIX,
        &[10.0, 20.0, -5.0, 8.0, 12.0, -7.0],
        &waterfall_series(""),
        CX_AXES,
        r#"<cx:legend pos="t" align="ctr" overlay="0"/>"#,
    );
    // The axis' and the column's.
    let twenty = baselines(&source, "20");
    assert!(
        [111.10, 143.14]
            .iter()
            .all(|at| twenty.iter().any(|found| (found - at).abs() < 0.6)),
        "{twenty:?}"
    );
    for (text, excel) in [
        ("Titled", 18.82),
        ("Increase", 41.9),
        ("-5", 135.43),
        ("-7", 100.99),
        ("50", 63.67),
        ("45", 76.9),
        ("Alpha", 208.13),
    ] {
        assert_near(baselines(&source, text)[0], excel, text);
    }
    let first = boxes(&source)
        .into_iter()
        .find(|[_, _, w, _]| *w > 30.0 && *w < 40.0)
        .expect("a column");
    for (found, excel) in first.iter().zip([30.36, 166.56, 36.84, 26.4]) {
        assert_near(*found, excel, "the first column");
    }
    let connectors: usize = source
        .lines()
        .filter(|line| line.contains("line(end: (18.") && line.contains(", 0pt)"))
        .count();
    assert_eq!(connectors, 5, "one line between two columns");
}

/// A waterfall may run below zero, which its two stacked piles cannot show.
#[test]
fn a_waterfall_runs_below_zero() {
    let source = windows_source(
        &SIX,
        &[-10.0, 5.0, -20.0, 30.0, -8.0, 4.0],
        &waterfall_series(""),
        CX_AXES,
        "",
    );
    for (tick, there) in [("-30", true), ("-35", false), ("10", true), ("15", false)] {
        assert_eq!(!baselines(&source, tick).is_empty(), there, "{tick}");
    }
}

/// A funnel's bars fill its height, their labels in their middle.
#[test]
fn a_funnel_fills_its_chart() {
    let series = r#"<cx:series layoutId="funnel"><cx:dataLabels pos="ctr"><cx:visibility seriesName="0" categoryName="0" value="1"/></cx:dataLabels><cx:dataId val="0"/></cx:series>"#;
    let axes = r#"<cx:axis id="0"><cx:catScaling gapWidth="0.06"/><cx:tickLabels/></cx:axis>"#;
    let legend = r#"<cx:legend pos="b" align="ctr" overlay="0"/>"#;
    let source = windows_source(
        &SIX,
        &[100.0, 80.0, 60.0, 40.0, 20.0, 10.0],
        series,
        axes,
        legend,
    );
    for (text, excel) in [
        ("100", 43.2),
        ("10", 170.98),
        ("Alpha", 43.2),
        ("Fable", 170.98),
    ] {
        assert_near(baselines(&source, text)[0], excel, text);
    }
    let first = boxes(&source)
        .into_iter()
        .find(|[_, _, w, _]| *w > 300.0 && *w < 330.0)
        .expect("the widest bar");
    for (found, excel) in first.iter().zip([33.36, 28.2, 320.04, 24.0]) {
        assert_near(*found, excel, "the widest bar");
    }
    assert!(source.contains("[Series1]") && !source.contains("[Series2]"));
}

/// Labels too wide for their slots stand in two rows, then lean, then stand
/// upright.
#[test]
fn chartex_category_labels_are_staggered_before_they_turn() {
    let source = |names: &[String]| {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let values: Vec<f64> = vec![5.0; names.len()];
        windows_source(&names, &values, &waterfall_series(""), CX_AXES, "")
    };
    let items =
        |count: usize| -> Vec<String> { (1..=count).map(|at| format!("Item {at}")).collect() };
    let rows = source(&items(12));
    assert_near(baselines(&rows, "Item 1")[0], 208.13, "the lower row");
    assert_near(baselines(&rows, "Item 2")[0], 197.04, "the upper row");
    assert!(source(&items(20)).contains("rotate(-60deg"));
    assert!(source(&items(40)).contains("rotate(-90deg"));
    let long: Vec<String> = [
        "Bravo second name",
        "Alpha",
        "Chart",
        "Delta",
        "Early",
        "Fable",
    ]
    .map(String::from)
    .to_vec();
    assert!(source(&long).contains("[Bravo second\u{2026}]"));
}

/// A histogram's bounds print at most ten digits.
#[test]
fn histogram_bounds_print_ten_digits() {
    let series = r#"<cx:series layoutId="clusteredColumn"><cx:dataId val="0"/><cx:layoutPr><cx:binning intervalClosed="r"><cx:binCount val="3"/></cx:binning></cx:layoutPr></cx:series>"#;
    let source = windows_source(&[], &[1.0, 4.0, 8.0, 15.0], series, CX_AXES, "");
    assert!(source.contains("5.666666667") && source.contains("10.33333333"));
    assert!(!source.contains("5.6666666667") && !source.contains("10.333333333"));
}
