//! How a worksheet chart lays out what it prints, against Windows Excel.
use super::chart_text_tests::{chart_space, parsed_chart, rendered_chart};
use super::*;

/// A line chart over `months` monthly date serials whose category axis
/// states `cat_body_pr` as its labels' `a:bodyPr`.
fn monthly_line_chart(months: usize, cat_body_pr: &str) -> String {
    let points = |value: &dyn Fn(usize) -> String| {
        (0..months)
            .map(|index| format!(r#"<c:pt idx="{index}"><c:v>{}</c:v></c:pt>"#, value(index)))
            .collect::<String>()
    };
    let dates: String = points(&|index| {
        // The first of each month from January 2020 (serial 43831).
        crate::parser::chart_date_axis::add_months(43831, index as i64).to_string()
    });
    let values: String = points(&|index| ((index % 5) + 1).to_string());
    chart_space(&format!(
        r#"<c:autoTitleDeleted val="1"/>
<c:plotArea><c:lineChart><c:grouping val="standard"/>
  <c:ser><c:idx val="0"/><c:order val="0"/>
    <c:cat><c:numRef><c:f>Sheet1!$A$2:$A$9</c:f><c:numCache><c:formatCode>mmm\ yyyy</c:formatCode><c:ptCount val="{months}"/>{dates}</c:numCache></c:numRef></c:cat>
    <c:val><c:numRef><c:f>Sheet1!$B$2:$B$9</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{months}"/>{values}</c:numCache></c:numRef></c:val>
  </c:ser>
  <c:axId val="1"/><c:axId val="2"/></c:lineChart>
  <c:dateAx><c:axId val="1"/><c:numFmt formatCode="mmm\ yyyy" sourceLinked="1"/><c:txPr>{cat_body_pr}<a:lstStyle/><a:p><a:pPr><a:defRPr sz="1000"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr><c:crossAx val="2"/><c:baseTimeUnit val="months"/></c:dateAx>
  <c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx>
</c:plotArea>"#
    ))
}

/// `a:bodyPr rot="-5400000"` on the category axis: Excel turns every label
/// a quarter to read bottom to top, and prints each in full however narrow
/// the band it gets (issue #2643).
#[test]
fn quarter_turned_category_labels_print_upright_and_in_full() {
    let xml = monthly_line_chart(12, r#"<a:bodyPr rot="-5400000"/>"#);
    assert_eq!(
        parsed_chart(&xml).category_axis_label_rotation_deg,
        Some(-90.0)
    );
    let source = rendered_chart(&xml);
    assert_eq!(
        source.matches("rotate(-90deg, reflow: true)").count(),
        12,
        "every month prints, turned a quarter"
    );
    assert!(source.contains("[Jan 2020]") && source.contains("[Dec 2020]"));
}

/// Office's `-60000000` sentinel asks for the automatic placement, which
/// turns nothing.
#[test]
fn the_automatic_rotation_sentinel_turns_no_label() {
    let xml = monthly_line_chart(3, r#"<a:bodyPr rot="-60000000"/>"#);
    assert_eq!(parsed_chart(&xml).category_axis_label_rotation_deg, None);
    assert!(!rendered_chart(&xml).contains("rotate(-90deg"));
}

/// A one-series column chart over three categories, with `vary` as its
/// `c:barChart`'s `c:varyColors` and `extra_series` appended to the plot.
fn column_chart(vary: &str, extra_series: &str) -> String {
    chart_space(&format!(
        r#"<c:autoTitleDeleted val="1"/>
<c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{vary}
  <c:ser><c:idx val="0"/><c:order val="0"/>
    <c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Amount</c:v></c:pt></c:strCache></c:strRef></c:tx>
    <c:cat><c:strRef><c:f>Sheet1!$A$2:$A$4</c:f><c:strCache><c:ptCount val="3"/><c:pt idx="0"><c:v>Alpha</c:v></c:pt><c:pt idx="1"><c:v>Bravo</c:v></c:pt><c:pt idx="2"><c:v>Charlie</c:v></c:pt></c:strCache></c:strRef></c:cat>
    <c:val><c:numRef><c:f>Sheet1!$B$2:$B$4</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt><c:pt idx="2"><c:v>4</c:v></c:pt></c:numCache></c:numRef></c:val>
  </c:ser>{extra_series}
  <c:axId val="1"/><c:axId val="2"/></c:barChart>
  <c:catAx><c:axId val="1"/><c:delete val="1"/><c:crossAx val="2"/></c:catAx>
  <c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx>
</c:plotArea>
<c:legend><c:legendPos val="r"/></c:legend>"#
    ))
}

/// `<c:varyColors val="1"/>` on a one-series column chart: Excel lists the
/// categories in the legend, each keyed in its bar's accent, and names the
/// series nowhere (issue #2644).
#[test]
fn a_one_series_chart_varying_its_colours_lists_its_categories() {
    let xml = column_chart(r#"<c:varyColors val="1"/>"#, "");
    assert!(parsed_chart(&xml).vary_colors);
    let source = rendered_chart(&xml);
    for category in ["Alpha", "Bravo", "Charlie"] {
        assert!(
            source.contains(&format!("[{category}]")),
            "{category} has a legend entry"
        );
    }
    assert!(!source.contains("[Amount]"), "the series takes no entry");
}

/// Without the setting, or once a second series joins, the legend lists the
/// series.
#[test]
fn varying_colours_needs_the_setting_and_a_single_series() {
    let plain = rendered_chart(&column_chart(r#"<c:varyColors val="0"/>"#, ""));
    assert!(plain.contains("[Amount]") && !plain.contains("[Alpha]"));
    let second = r#"<c:ser><c:idx val="1"/><c:order val="1"/>
    <c:tx><c:strRef><c:f>Sheet1!$C$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Budget</c:v></c:pt></c:strCache></c:strRef></c:tx>
    <c:val><c:numRef><c:f>Sheet1!$C$2:$C$4</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>2</c:v></c:pt><c:pt idx="1"><c:v>4</c:v></c:pt><c:pt idx="2"><c:v>6</c:v></c:pt></c:numCache></c:numRef></c:val>
  </c:ser>"#;
    let two = column_chart(r#"<c:varyColors val="1"/>"#, second);
    assert!(!parsed_chart(&two).vary_colors);
    let source = rendered_chart(&two);
    assert!(source.contains("[Amount]") && source.contains("[Budget]"));
}

/// The Typst source of the worksheet holding `chart_xml`, converted with
/// `options`.
fn rendered_chart_with(chart_xml: &str, options: &ConvertOptions) -> String {
    let workbook = super::chart_text_tests::workbook_with_chart(chart_xml);
    let (doc, _warnings) = XlsxParser.parse(&workbook, options).unwrap();
    crate::render::typst_gen::generate_typst(&doc)
        .unwrap()
        .source
}

/// A date axis in built-in format 14, which a chart writes as `m/d/yy`:
/// UK Excel prints it in its own short-date order, as it does the cells
/// (issue #2645).
#[test]
fn a_short_date_axis_prints_in_the_regional_date_order() {
    let xml = monthly_line_chart(3, "<a:bodyPr/>").replace(r"mmm\ yyyy", "m/d/yy");
    let uk = ConvertOptions {
        date_order: crate::config::DateOrder::Dmy,
        ..ConvertOptions::default()
    };
    let source = rendered_chart_with(&xml, &uk);
    assert!(source.contains(r"[01\/02\/2020]"), "dd/mm/yyyy under dmy");
    assert!(!source.contains(r"[2\/1\/20]"));
    let us = rendered_chart_with(&xml, &ConvertOptions::default());
    assert!(us.contains(r"[2\/1\/20]"), "mdy keeps the code as written");
}

/// The value -20, 40, 60, -30 of a column chart crossing zero.
fn zero_crossing_chart() -> String {
    column_chart("", "").replace(
        r#"<c:ptCount val="3"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt><c:pt idx="2"><c:v>4</c:v></c:pt>"#,
        r#"<c:ptCount val="4"/><c:pt idx="0"><c:v>-20</c:v></c:pt><c:pt idx="1"><c:v>40</c:v></c:pt><c:pt idx="2"><c:v>60</c:v></c:pt><c:pt idx="3"><c:v>-30</c:v></c:pt>"#,
    )
}

/// A column axis crossing zero takes its unit from the data's span: Excel
/// puts -20, 40, 60, -30 on a -40..70 axis ticked every 10, not every 20
/// (issue #2646).
#[test]
fn a_column_axis_crossing_zero_counts_its_unit_from_the_data_span() {
    let source = rendered_chart(&zero_crossing_chart());
    for tick in [r"\-40", r"\-10", "0", "30", "70"] {
        assert!(source.contains(&format!("[{tick}]")), "tick {tick} prints");
    }
    assert!(!source.contains("[80]"), "the axis stops at 70");
}

/// A PivotChart whose pivot table has no fields yet holds no series and no
/// title: Excel prints the chart frame's name and its placeholder message
/// (issue #2647).
#[test]
fn an_empty_pivot_chart_prints_excels_placeholder() {
    let xml = chart_space(
        r#"<c:autoTitleDeleted val="0"/>
<c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>
  <c:axId val="1"/><c:axId val="2"/></c:barChart>
  <c:catAx><c:axId val="1"/><c:crossAx val="2"/></c:catAx>
  <c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx>
</c:plotArea>
<c:legend><c:legendPos val="r"/></c:legend>"#,
    )
    .replace(
        "<c:chart>",
        "<c:pivotSource><c:name>[Book1.xlsx]Sheet1!PivotTable1</c:name><c:fmtId val=\"0\"/></c:pivotSource><c:chart>",
    );
    assert_eq!(
        parsed_chart(&xml).pivot_placeholder_title.as_deref(),
        Some("Chart 1")
    );
    let source = rendered_chart(&xml);
    assert!(source.contains("[Chart 1]"));
    assert!(
        source.contains("To build a PivotChart, choose fields from the PivotChart Field List.")
    );
    // An ordinary chart with no series stays a bare chart area.
    let plain = rendered_chart(
        &xml.replace("<c:pivotSource>", "<c:x>")
            .replace("</c:pivotSource>", "</c:x>"),
    );
    assert!(!plain.contains("To build a PivotChart"));
}

/// Part names compare case-insensitively in a package: a worksheet whose
/// relationships part is stored in another case than the workbook names the
/// sheet still finds its drawing, and the chart stays on its anchor rather
/// than flowing after the cells (issue #2654).
#[test]
fn a_relationships_part_named_in_another_case_still_anchors_the_chart() {
    use std::io::Write;
    let base = super::chart_text_tests::workbook_with_chart(&column_chart("", ""));
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&base)).unwrap();
    let mut renamed = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(&mut renamed));
        let options = zip::write::SimpleFileOptions::default();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).unwrap();
            let name: String = entry.name().unwrap().into_owned();
            let name: String = name.replace("_rels/sheet1.xml.rels", "_rels/SHEET1.xml.rels");
            writer.start_file(&name, options).unwrap();
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut bytes).unwrap();
            writer.write_all(&bytes).unwrap();
        }
        writer.finish().unwrap();
    }
    let (doc, _warnings) = XlsxParser
        .parse(&renamed, &ConvertOptions::default())
        .unwrap();
    let page = get_sheet_page(&doc, 0);
    assert_eq!(page.charts.len(), 1);
    assert!(
        page.charts[0].placement.is_some(),
        "the chart keeps its drawing anchor"
    );
}

/// The column chart of [`column_chart`] with its three values replaced.
fn column_chart_of(values: [f64; 3]) -> String {
    column_chart("", "").replace(
        r#"<c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt><c:pt idx="2"><c:v>4</c:v></c:pt>"#,
        &format!(
            r#"<c:pt idx="0"><c:v>{}</c:v></c:pt><c:pt idx="1"><c:v>{}</c:v></c:pt><c:pt idx="2"><c:v>{}</c:v></c:pt>"#,
            values[0], values[1], values[2]
        ),
    )
}

/// Data sitting high above zero (its smallest value above five sixths of
/// its largest) gets an axis that starts near it, as in Excel: 500..563
/// takes 460..570 in tens. Data under that ratio keeps an axis from zero
/// (issue #2661).
#[test]
fn narrow_band_data_gets_an_axis_that_does_not_start_at_zero() {
    let source = rendered_chart(&column_chart_of([500.0, 563.0, 530.0]));
    for tick in ["[460]", "[500]", "[570]"] {
        assert!(source.contains(tick), "tick {tick} prints");
    }
    assert!(!source.contains("[0]"), "the axis does not start at zero");
    let wide = rendered_chart(&column_chart_of([40.0, 49.0, 45.0]));
    assert!(wide.contains("[0]") && wide.contains("[60]"));
}

/// `print_full_chart_text` prints every name whole in either layout, where
/// Excel cuts them or leaves some out.
#[test]
fn names_print_whole_in_a_worksheets_chart() {
    let names: String = (0..60)
        .map(|at| {
            format!(r#"<c:pt idx="{at}"><c:v>Name{at}x of many words to be cut</c:v></c:pt>"#)
        })
        .collect();
    let values: String = (0..60)
        .map(|at| format!(r#"<c:pt idx="{at}"><c:v>2</c:v></c:pt>"#))
        .collect();
    let xml: String = chart_space(&format!(
        r#"<c:autoTitleDeleted val="1"/><c:plotArea><c:lineChart><c:grouping val="standard"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:strCache><c:ptCount val="60"/>{names}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache><c:ptCount val="60"/>{values}</c:numCache></c:numRef></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:lineChart><c:catAx><c:axId val="1"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx></c:plotArea>"#
    ));
    for layout in [crate::config::Layout::Mac, crate::config::Layout::Windows] {
        let shown = |print_full_chart_text: bool| -> usize {
            let source: String = rendered_chart_with(
                &xml,
                &ConvertOptions {
                    layout,
                    print_full_chart_text,
                    ..ConvertOptions::default()
                },
            );
            (0..60)
                .filter(|at| source.contains(&format!("Name{at}x")))
                .count()
        };
        assert_eq!(shown(true), 60, "{layout:?}");
        assert!(shown(false) < 60, "{layout:?}");
    }
}
