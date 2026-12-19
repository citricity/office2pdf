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
