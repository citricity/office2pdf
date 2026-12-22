//! A cell that holds an empty string stops a neighbour's text from painting
//! across it.
//!
//! Excel paints an unwrapped left-aligned line on across the blank cells to
//! its right, but a cell holding a value is not blank, even when the value is
//! the empty string: a shared string `<si><t/></si>`, an inline `<is><t/></is>`
//! or a formula whose result is `""`. Windows Excel prints the line clipped at
//! its own column edge there; only a cell with no value at all lets it through.

use super::cell_text_limit_tests::workbook;
use super::*;

const LONG_TEXT: &str = "a line of text far too long for the column it starts in";

/// The width A1's text may paint across in a workbook whose row 1 holds
/// `cells`, the long text in A1 followed by `neighbours`.
fn a1_spill_and_own_width(neighbours: &str, shared_strings: Option<&str>) -> (f64, f64) {
    let cells: String = format!(
        r#"<c r="A1" t="inlineStr"><is><t>{LONG_TEXT}</t></is></c>{neighbours}<c r="F1" t="inlineStr"><is><t>end</t></is></c>"#
    );
    let data = workbook("", &cells, "", shared_strings);
    let (doc, _warnings) = XlsxParser
        .parse(&data, &ConvertOptions::default())
        .expect("workbook parses");
    let page: &SheetPage = get_sheet_page(&doc, 0);
    let spill: f64 = page.table.rows[0].cells[0]
        .spill_width
        .expect("an overrunning unwrapped cell has a paint width");
    (spill, page.table.column_widths[0])
}

#[test]
fn test_empty_shared_string_neighbour_stops_the_spill() {
    let (spill, own) =
        a1_spill_and_own_width(r#"<c r="B1" t="s"><v>0</v></c>"#, Some("<si><t/></si>"));
    assert!(
        (spill - own).abs() < 0.5,
        "an empty shared string holds the line to A's {own}pt, got {spill}pt"
    );
}

#[test]
fn test_empty_inline_string_neighbour_stops_the_spill() {
    let (spill, own) = a1_spill_and_own_width(r#"<c r="B1" t="inlineStr"><is><t/></is></c>"#, None);
    assert!(
        (spill - own).abs() < 0.5,
        "an empty inline string holds the line to A's {own}pt, got {spill}pt"
    );
}

#[test]
fn test_empty_formula_result_neighbour_stops_the_spill() {
    let (spill, own) = a1_spill_and_own_width(r#"<c r="B1" t="str"><f>""</f><v></v></c>"#, None);
    assert!(
        (spill - own).abs() < 0.5,
        "a formula returning \"\" holds the line to A's {own}pt, got {spill}pt"
    );
}

#[test]
fn test_styled_blank_neighbour_still_lets_the_line_spill() {
    let (spill, own) = a1_spill_and_own_width(r#"<c r="B1" s="0"/>"#, None);
    assert!(
        spill > own * 1.5,
        "a cell with no value is blank, so the line paints on past A's {own}pt, got {spill}pt"
    );
}
