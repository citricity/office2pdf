//! The words a worksheet chart prints, against what Windows Excel prints for
//! the same chart part.
use super::chartex_tests::build_xlsx_with_drawing;
use super::*;

/// A two-cell anchor (C5:J21) holding a `c:chart` frame for `rId1`.
pub(super) fn chart_anchor() -> &'static str {
    r#"<xdr:twoCellAnchor>
  <xdr:from><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
  <xdr:to><xdr:col>9</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>20</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>
  <xdr:graphicFrame macro="">
    <xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Chart 1"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>
    <xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm>
    <a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId1"/></a:graphicData></a:graphic>
  </xdr:graphicFrame>
  <xdr:clientData/>
</xdr:twoCellAnchor>"#
}

/// A `c:chartSpace` around `chart_body` (the children of `c:chart`).
pub(super) fn chart_space(chart_body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
              xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
              xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <c:chart>{chart_body}</c:chart>
</c:chartSpace>"#
    )
}

/// The workbook holding `chart_xml` as its first sheet's only chart.
///
/// The sheet has no data cells, so the chart's references are pointed at
/// another workbook: Excel keeps their caches, as nothing here replaces them.
pub(super) fn workbook_with_chart(chart_xml: &str) -> Vec<u8> {
    let external = chart_xml.replace("<c:f>", "<c:f>[1]");
    workbook_with_chart_over(&[("A1", "x")], &external)
}

/// The same, over a sheet holding `cells`.
pub(super) fn workbook_with_chart_over(cells: &[(&str, &str)], chart_xml: &str) -> Vec<u8> {
    build_xlsx_with_drawing(cells, chart_anchor(), &[("rId1", "chart1.xml", chart_xml)])
}

/// The worksheet's first chart, parsed from a workbook holding `chart_xml`.
pub(super) fn parsed_chart(chart_xml: &str) -> Chart {
    let (doc, _warnings) = XlsxParser
        .parse(&workbook_with_chart(chart_xml), &ConvertOptions::default())
        .unwrap();
    let page = get_sheet_page(&doc, 0);
    assert_eq!(page.charts.len(), 1, "the chart should be parsed");
    page.charts[0].chart.clone()
}

/// The Typst source the worksheet holding `chart_xml` renders to.
pub(super) fn rendered_chart(chart_xml: &str) -> String {
    let (doc, _warnings) = XlsxParser
        .parse(&workbook_with_chart(chart_xml), &ConvertOptions::default())
        .unwrap();
    assert_eq!(
        get_sheet_page(&doc, 0).charts.len(),
        1,
        "the chart should be parsed"
    );
    crate::render::typst_gen::generate_typst(&doc)
        .unwrap()
        .source
}

fn one_series_line_chart(series_extra: &str, chart_extra: &str) -> String {
    chart_space(&format!(
        r#"{chart_extra}<c:autoTitleDeleted val="0"/>
<c:plotArea><c:lineChart><c:grouping val="standard"/>
  <c:ser><c:idx val="0"/><c:order val="0"/>
    <c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Revenue</c:v></c:pt></c:strCache></c:strRef></c:tx>
    {series_extra}
    <c:cat><c:strRef><c:f>Sheet1!$A$2:$A$3</c:f><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>North</c:v></c:pt><c:pt idx="1"><c:v>South</c:v></c:pt></c:strCache></c:strRef></c:cat>
    <c:val><c:numRef><c:f>Sheet1!$B$2:$B$3</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="2"/><c:pt idx="0"><c:v>3.7</c:v></c:pt><c:pt idx="1"><c:v>5.3</c:v></c:pt></c:numCache></c:numRef></c:val>
  </c:ser>
  <c:axId val="1"/><c:axId val="2"/></c:lineChart>
  <c:catAx><c:axId val="1"/><c:crossAx val="2"/></c:catAx>
  <c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx>
</c:plotArea>
<c:legend><c:legendPos val="r"/></c:legend>"#
    ))
}

/// Excel titles a one-series line chart that states no title with the
/// series' name, as it does a one-series column chart.
#[test]
fn one_series_line_chart_prints_the_series_name_as_its_title() {
    let source = rendered_chart(&one_series_line_chart("", ""));
    assert!(
        source.matches("Revenue").count() >= 2,
        "the series name is printed as the title as well as in the legend"
    );
}

/// A chart part may start with a byte-order mark, as some writers leave one.
#[test]
fn a_chart_part_with_a_byte_order_mark_is_read() {
    let xml = one_series_line_chart("", "");
    let marked = parsed_chart(&format!("\u{feff}{xml}"));
    assert_eq!(format!("{marked:?}"), format!("{:?}", parsed_chart(&xml)));
}

/// A one-series pie chart is titled the same way.
#[test]
fn one_series_pie_chart_prints_the_series_name_as_its_title() {
    let xml = one_series_line_chart("", "")
        .replace("<c:lineChart><c:grouping val=\"standard\"/>", "<c:pieChart><c:varyColors val=\"1\"/>")
        .replace("<c:axId val=\"1\"/><c:axId val=\"2\"/></c:lineChart>", "</c:pieChart>")
        .replace(
            "<c:catAx><c:axId val=\"1\"/><c:crossAx val=\"2\"/></c:catAx>\n  <c:valAx><c:axId val=\"2\"/><c:crossAx val=\"1\"/></c:valAx>",
            "",
        );
    let source = rendered_chart(&xml);
    assert!(
        source.contains("Revenue"),
        "the pie is titled with its series' name"
    );
}

/// Two unnamed column series. Excel's legend calls them "Series1" and
/// "Series2", with no space.
#[test]
fn unnamed_series_are_named_like_excel() {
    let xml = chart_space(
        r#"<c:autoTitleDeleted val="1"/>
<c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>
  <c:ser><c:idx val="0"/><c:order val="0"/>
    <c:cat><c:strRef><c:f>Sheet1!$A$2:$A$3</c:f><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>North</c:v></c:pt><c:pt idx="1"><c:v>South</c:v></c:pt></c:strCache></c:strRef></c:cat>
    <c:val><c:numRef><c:f>Sheet1!$B$2:$B$3</c:f><c:numCache><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt></c:numCache></c:numRef></c:val>
  </c:ser>
  <c:ser><c:idx val="1"/><c:order val="1"/>
    <c:cat><c:strRef><c:f>Sheet1!$A$2:$A$3</c:f><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>North</c:v></c:pt><c:pt idx="1"><c:v>South</c:v></c:pt></c:strCache></c:strRef></c:cat>
    <c:val><c:numRef><c:f>Sheet1!$C$2:$C$3</c:f><c:numCache><c:ptCount val="2"/><c:pt idx="0"><c:v>4</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt></c:numCache></c:numRef></c:val>
  </c:ser>
  <c:axId val="1"/><c:axId val="2"/></c:barChart>
  <c:catAx><c:axId val="1"/><c:crossAx val="2"/></c:catAx>
  <c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx>
</c:plotArea>
<c:legend><c:legendPos val="r"/></c:legend>"#,
    );
    let source = rendered_chart(&xml);
    assert!(source.contains("Series1") && source.contains("Series2"));
    assert!(!source.contains("Series 1"));
}

/// A column chart whose axes carry a `c:title` with no `c:tx`: Excel prints
/// the "Axis Title" placeholder on both.
#[test]
fn automatic_axis_titles_print_the_placeholder() {
    let xml = chart_space(
        r#"<c:autoTitleDeleted val="1"/>
<c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>
  <c:ser><c:idx val="0"/><c:order val="0"/>
    <c:cat><c:strRef><c:f>Sheet1!$A$2:$A$3</c:f><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>North</c:v></c:pt><c:pt idx="1"><c:v>South</c:v></c:pt></c:strCache></c:strRef></c:cat>
    <c:val><c:numRef><c:f>Sheet1!$B$2:$B$3</c:f><c:numCache><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt></c:numCache></c:numRef></c:val>
  </c:ser>
  <c:axId val="1"/><c:axId val="2"/></c:barChart>
  <c:catAx><c:axId val="1"/><c:title><c:overlay val="0"/></c:title><c:crossAx val="2"/></c:catAx>
  <c:valAx><c:axId val="2"/><c:title><c:overlay val="0"/></c:title><c:crossAx val="1"/></c:valAx>
</c:plotArea>"#,
    );
    let source = rendered_chart(&xml);
    assert_eq!(
        source.matches("Axis Title").count(),
        2,
        "both axes are titled"
    );
}

/// An axis title turned by other than a quarter prints nothing in Windows
/// Excel: the automatic placeholder whose `c:txPr` turns it 20 degrees, and a
/// title of its own turned -45. A quarter turn still prints.
#[test]
fn an_obliquely_turned_axis_title_prints_nothing() {
    let xml = chart_space(
        r#"<c:autoTitleDeleted val="1"/>
<c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>
  <c:ser><c:idx val="0"/><c:order val="0"/>
    <c:cat><c:strRef><c:f>Sheet1!$A$2:$A$3</c:f><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>North</c:v></c:pt><c:pt idx="1"><c:v>South</c:v></c:pt></c:strCache></c:strRef></c:cat>
    <c:val><c:numRef><c:f>Sheet1!$B$2:$B$3</c:f><c:numCache><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt></c:numCache></c:numRef></c:val>
  </c:ser>
  <c:axId val="1"/><c:axId val="2"/></c:barChart>
  <c:catAx><c:axId val="1"/><c:title><c:tx><c:rich><a:bodyPr rot="-2700000"/><a:p><a:r><a:t>Region</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:crossAx val="2"/></c:catAx>
  <c:valAx><c:axId val="2"/><c:title><c:overlay val="0"/><c:txPr><a:bodyPr rot="1200000" vert="horz"/><a:lstStyle/><a:p><a:pPr><a:defRPr/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr></c:title><c:crossAx val="1"/></c:valAx>
</c:plotArea>"#,
    );
    let source = rendered_chart(&xml);
    assert!(!source.contains("Axis Title"), "{source}");
    assert!(!source.contains("Region"), "{source}");

    let upright = xml
        .replace(r#"rot="-2700000""#, r#"rot="-5400000""#)
        .replace(r#"rot="1200000""#, r#"rot="5400000""#);
    let source = rendered_chart(&upright);
    assert!(
        source.contains("Axis Title") && source.contains("Region"),
        "{source}"
    );
}

/// A line chart over a `c:dateAx` whose categories are date serials: Excel
/// prints them through the axis' number format.
#[test]
fn date_axis_labels_print_through_their_number_format() {
    let xml = chart_space(
        r#"<c:autoTitleDeleted val="1"/>
<c:plotArea><c:lineChart><c:grouping val="standard"/>
  <c:ser><c:idx val="0"/><c:order val="0"/>
    <c:cat><c:numRef><c:f>Sheet1!$A$2:$A$4</c:f><c:numCache><c:formatCode>mmm\-yy</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>45292</c:v></c:pt><c:pt idx="1"><c:v>45323</c:v></c:pt><c:pt idx="2"><c:v>45352</c:v></c:pt></c:numCache></c:numRef></c:cat>
    <c:val><c:numRef><c:f>Sheet1!$B$2:$B$4</c:f><c:numCache><c:ptCount val="3"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt><c:pt idx="2"><c:v>4</c:v></c:pt></c:numCache></c:numRef></c:val>
  </c:ser>
  <c:axId val="1"/><c:axId val="2"/></c:lineChart>
  <c:dateAx><c:axId val="1"/><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Month</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:numFmt formatCode="mmm yyyy" sourceLinked="0"/><c:crossAx val="2"/><c:baseTimeUnit val="months"/></c:dateAx>
  <c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx>
</c:plotArea>"#,
    );
    let source = rendered_chart(&xml);
    assert!(source.contains("Jan 2024") && source.contains("Mar 2024"));
    assert!(!source.contains("45292"), "no raw serial prints");
}

/// The same chart with no axis format: the labels print the way the
/// category cells do, through the cache's format code.
#[test]
fn date_axis_labels_fall_back_to_the_cache_format() {
    let xml = chart_space(
        r#"<c:autoTitleDeleted val="1"/>
<c:plotArea><c:lineChart><c:grouping val="standard"/>
  <c:ser><c:idx val="0"/><c:order val="0"/>
    <c:cat><c:numRef><c:f>Sheet1!$A$2:$A$3</c:f><c:numCache><c:formatCode>mmm\-yy</c:formatCode><c:ptCount val="2"/><c:pt idx="0"><c:v>45292</c:v></c:pt><c:pt idx="1"><c:v>45323</c:v></c:pt></c:numCache></c:numRef></c:cat>
    <c:val><c:numRef><c:f>Sheet1!$B$2:$B$3</c:f><c:numCache><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt></c:numCache></c:numRef></c:val>
  </c:ser>
  <c:axId val="1"/><c:axId val="2"/></c:lineChart>
  <c:dateAx><c:axId val="1"/><c:crossAx val="2"/></c:dateAx>
  <c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx>
</c:plotArea>"#,
    );
    // Typst markup escapes the hyphen.
    let source = rendered_chart(&xml).replace("\\-", "-");
    assert!(source.contains("Jan-24") && source.contains("Feb-24"));
}

/// A line series with `showVal`: Excel prints each point's value beside it.
#[test]
fn line_chart_prints_its_data_labels() {
    let labels = r#"<c:dLbls><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls>"#;
    let source = rendered_chart(&one_series_line_chart(labels, ""));
    assert!(source.contains("[3.7]") && source.contains("[5.3]"));
}

/// A column chart whose references carry only `c:f`, no cache (as openpyxl
/// writes them): Excel reads the cells, and prints their categories and
/// values.
#[test]
fn chart_with_no_cached_values_reads_the_cells() {
    let xml = chart_space(
        r#"<c:autoTitleDeleted val="1"/>
<c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>
  <c:ser><c:idx val="0"/><c:order val="0"/>
    <c:tx><c:strRef><c:f>Sheet1!$B$1</c:f></c:strRef></c:tx>
    <c:dLbls><c:showVal val="1"/></c:dLbls>
    <c:cat><c:strRef><c:f>'Sheet1'!$A$2:$A$3</c:f></c:strRef></c:cat>
    <c:val><c:numRef><c:f>Sheet1!$B$2:$B$3</c:f></c:numRef></c:val>
  </c:ser>
  <c:axId val="1"/><c:axId val="2"/></c:barChart>
  <c:catAx><c:axId val="1"/><c:crossAx val="2"/></c:catAx>
  <c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx>
</c:plotArea>
<c:legend><c:legendPos val="r"/></c:legend>"#,
    );
    let data = workbook_with_chart_over(
        &[
            ("A1", "Region"),
            ("B1", "Units"),
            ("A2", "North"),
            ("B2", "37"),
            ("A3", "South"),
            ("B3", "53"),
        ],
        &xml,
    );
    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let chart = &get_sheet_page(&doc, 0).charts[0].chart;
    assert_eq!(chart.categories, vec!["North", "South"]);
    assert_eq!(chart.series[0].name.as_deref(), Some("Units"));
    assert_eq!(chart.series[0].values, vec![37.0, 53.0]);
}

/// Excel plots the cells, not the cache saved beside the reference: a cache
/// older than the cells or shorter than the range is read again, text plots
/// as zero, an empty cell as a gap.
#[test]
fn a_stale_chart_cache_gives_way_to_the_cells() {
    let xml = chart_space(
        r#"<c:autoTitleDeleted val="1"/>
<c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>
  <c:ser><c:idx val="0"/><c:order val="0"/>
    <c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Old</c:v></c:pt></c:strCache></c:strRef></c:tx>
    <c:cat><c:strRef><c:f>Sheet1!$A$2:$A$5</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Gone</c:v></c:pt></c:strCache></c:strRef></c:cat>
    <c:val><c:numRef><c:f>Sheet1!$B$2:$B$5</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="1"/><c:pt idx="0"><c:v>9</c:v></c:pt></c:numCache></c:numRef></c:val>
  </c:ser>
  <c:axId val="1"/><c:axId val="2"/></c:barChart>
  <c:catAx><c:axId val="1"/><c:crossAx val="2"/></c:catAx>
  <c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx>
</c:plotArea>"#,
    );
    let data = workbook_with_chart_over(
        &[
            ("A1", "Region"),
            ("B1", "R & D"),
            ("A2", "North"),
            ("B2", "37"),
            ("A3", "South"),
            ("B3", "n/a"),
            ("A4", "East"),
            ("A5", "West"),
            ("B5", "53"),
        ],
        &xml,
    );
    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let chart = &get_sheet_page(&doc, 0).charts[0].chart;
    assert_eq!(chart.categories, vec!["North", "South", "East", "West"]);
    assert_eq!(chart.series[0].name.as_deref(), Some("R & D"));
    let values = &chart.series[0].values;
    assert_eq!((values[0], values[1], values[3]), (37.0, 0.0, 53.0));
    assert!(!values[2].is_finite(), "an empty cell is a gap");
}

/// Per-point `c:dLbl`s: one replaces its label with custom rich text (with a
/// value field), one deletes its label. Excel prints the custom text, the
/// generated label for the point with no override, and nothing for the
/// deleted one.
#[test]
fn per_point_data_labels_override_the_series_labels() {
    let labels = r#"<c:dLbls>
  <c:dLbl><c:idx val="0"/><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Peak </a:t></a:r><a:fld id="{00000000-0000-0000-0000-000000000001}" type="VALUE"><a:t>[VALUE]</a:t></a:fld></a:p></c:rich></c:tx><c:showVal val="1"/></c:dLbl>
  <c:dLbl><c:idx val="2"/><c:delete val="1"/></c:dLbl>
  <c:showVal val="1"/></c:dLbls>"#;
    let xml = chart_space(&format!(
        r#"<c:autoTitleDeleted val="1"/>
<c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>
  <c:ser><c:idx val="0"/><c:order val="0"/>{labels}
    <c:cat><c:strRef><c:f>Sheet1!$A$2:$A$4</c:f><c:strCache><c:ptCount val="3"/><c:pt idx="0"><c:v>North</c:v></c:pt><c:pt idx="1"><c:v>South</c:v></c:pt><c:pt idx="2"><c:v>East</c:v></c:pt></c:strCache></c:strRef></c:cat>
    <c:val><c:numRef><c:f>Sheet1!$B$2:$B$4</c:f><c:numCache><c:ptCount val="3"/><c:pt idx="0"><c:v>7.25</c:v></c:pt><c:pt idx="1"><c:v>3.5</c:v></c:pt><c:pt idx="2"><c:v>4.75</c:v></c:pt></c:numCache></c:numRef></c:val>
  </c:ser>
  <c:axId val="1"/><c:axId val="2"/></c:barChart>
  <c:catAx><c:axId val="1"/><c:crossAx val="2"/></c:catAx>
  <c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx>
</c:plotArea>"#
    ));
    let source = rendered_chart(&xml);
    assert!(
        source.contains("[Peak 7.25]"),
        "the custom label with its value field"
    );
    assert!(source.contains("[3.5]"), "the generated label");
    assert!(!source.contains("[4.75]"), "the deleted label");
    assert!(
        !source.contains("[7.25]"),
        "not the generated label in the custom one's place"
    );
}

/// A line chart whose axes carry titles: Excel prints both, as it does on a
/// column chart.
#[test]
fn line_chart_prints_its_axis_titles() {
    let xml = one_series_line_chart("", "")
        .replace(
            r#"<c:catAx><c:axId val="1"/>"#,
            r#"<c:catAx><c:axId val="1"/><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Region</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#,
        )
        .replace(
            r#"<c:valAx><c:axId val="2"/>"#,
            r#"<c:valAx><c:axId val="2"/><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Units</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#,
        );
    let source = rendered_chart(&xml);
    assert!(source.contains("[Region]") && source.contains("[Units]"));
}

fn xy_chart(family: &str, series_extra: &str) -> String {
    chart_space(&format!(
        r#"<c:autoTitleDeleted val="1"/>
<c:plotArea><c:{family}>
  <c:ser><c:idx val="0"/><c:order val="0"/>
    <c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Alpha</c:v></c:pt></c:strCache></c:strRef></c:tx>
    <c:spPr><a:ln w="19050"><a:noFill/></a:ln></c:spPr>
    <c:xVal><c:numRef><c:f>Sheet1!$A$2:$A$4</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>1.5</c:v></c:pt><c:pt idx="1"><c:v>4</c:v></c:pt><c:pt idx="2"><c:v>8</c:v></c:pt></c:numCache></c:numRef></c:xVal>
    <c:yVal><c:numRef><c:f>Sheet1!$B$2:$B$4</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>12</c:v></c:pt><c:pt idx="1"><c:v>9</c:v></c:pt><c:pt idx="2"><c:v>21</c:v></c:pt></c:numCache></c:numRef></c:yVal>
    {series_extra}
  </c:ser>
  <c:axId val="1"/><c:axId val="2"/></c:{family}>
  <c:valAx><c:axId val="1"/><c:axPos val="b"/><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Hours</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:crossAx val="2"/></c:valAx>
  <c:valAx><c:axId val="2"/><c:axPos val="l"/><c:majorGridlines/><c:crossAx val="1"/></c:valAx>
</c:plotArea>
<c:legend><c:legendPos val="r"/></c:legend>"#
    ))
}

/// A scatter chart is plotted, not tabulated: its X axis counts out the X
/// values (0 to 9 here) and carries its title, its Y axis the Y values, and
/// a marker-only series draws no line.
#[test]
fn scatter_chart_is_plotted_on_two_value_axes() {
    let chart = parsed_chart(&xy_chart("scatterChart", ""));
    assert_eq!(chart.series[0].x_values, vec![1.5, 4.0, 8.0]);
    assert!(chart.series[0].line_hidden);
    assert_eq!(chart.category_axis_title.as_deref(), Some("Hours"));
    let source = rendered_chart(&xy_chart("scatterChart", ""));
    assert!(
        !source.contains("Scatter Chart"),
        "not the framed data table"
    );
    for tick in ["[0]", "[3]", "[9]", "[25]"] {
        assert!(source.contains(tick), "tick {tick}");
    }
    assert!(source.contains("[Hours]") && source.contains("[Alpha]"));
    assert!(
        !source.contains("curve("),
        "a marker-only series draws no line"
    );
}

/// A bubble chart draws one bubble per point, sized by `c:bubbleSize`.
#[test]
fn bubble_chart_draws_its_bubbles() {
    let sizes = r#"<c:bubbleSize><c:numRef><c:f>Sheet1!$C$2:$C$4</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>12</c:v></c:pt><c:pt idx="2"><c:v>6</c:v></c:pt></c:numCache></c:numRef></c:bubbleSize>"#;
    let xml = xy_chart("bubbleChart", sizes);
    assert_eq!(
        parsed_chart(&xml).series[0].bubble_sizes,
        vec![3.0, 12.0, 6.0]
    );
    let source = rendered_chart(&xml);
    assert!(
        !source.contains("Bubble Chart"),
        "not the framed data table"
    );
    assert_eq!(source.matches("circle(radius").count(), 3);
}

/// A `c:legendEntry` with `c:delete` takes its series out of the legend;
/// the series is still plotted.
#[test]
fn deleted_legend_entry_is_left_out_of_the_legend() {
    let xml = chart_space(
        r#"<c:autoTitleDeleted val="1"/>
<c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>
  <c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Keptname</c:v></c:tx>
    <c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>North</c:v></c:pt><c:pt idx="1"><c:v>South</c:v></c:pt></c:strLit></c:cat>
    <c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt></c:numLit></c:val></c:ser>
  <c:ser><c:idx val="1"/><c:order val="1"/><c:tx><c:v>Goneentry</c:v></c:tx>
    <c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>North</c:v></c:pt><c:pt idx="1"><c:v>South</c:v></c:pt></c:strLit></c:cat>
    <c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>4</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt></c:numLit></c:val></c:ser>
  <c:axId val="1"/><c:axId val="2"/></c:barChart>
  <c:catAx><c:axId val="1"/><c:crossAx val="2"/></c:catAx>
  <c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx>
</c:plotArea>
<c:legend><c:legendPos val="b"/><c:legendEntry><c:idx val="1"/><c:delete val="1"/></c:legendEntry></c:legend>"#,
    );
    let chart = parsed_chart(&xml);
    assert_eq!(chart.series.len(), 2, "both series are plotted");
    assert!(chart.series[1].legend_hidden && !chart.series[0].legend_hidden);
    let source = rendered_chart(&xml);
    assert!(source.contains("Keptname"));
    assert!(!source.contains("Goneentry"));
}
