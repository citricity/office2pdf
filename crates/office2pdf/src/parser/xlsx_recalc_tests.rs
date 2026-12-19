//! Excel recalculates formulas on open and prints its own results, not the
//! cached ones (issue #2623). Probed with Excel for Microsoft 365 on Windows;
//! see the table in `xlsx_recalc.rs`.

use super::super::*;
use crate::ir::{Block, Page, SheetPage, TableCell};
use std::io::Write;

const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// A workbook of `sheets` (name, `<sheetData>` body), with `workbook_tail`
/// (defined names, `calcPr`) after `<sheets>`. Style 1 formats `#,##0.00`,
/// style 2 `d/m/yyyy`.
fn workbook(sheets: &[(&str, &str)], workbook_tail: &str) -> Vec<u8> {
    let mut overrides = String::new();
    let mut sheet_list = String::new();
    let mut relationships = String::new();
    for (index, (name, _)) in sheets.iter().enumerate() {
        let number: usize = index + 1;
        overrides.push_str(&format!(
            r#"<Override PartName="/xl/worksheets/sheet{number}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
        ));
        sheet_list.push_str(&format!(
            r#"<sheet name="{name}" sheetId="{number}" r:id="rId{number}"/>"#
        ));
        relationships.push_str(&format!(
            r#"<Relationship Id="rId{number}" Type="{REL_NS}/worksheet" Target="worksheets/sheet{number}.xml"/>"#
        ));
    }
    let styles_id: usize = sheets.len() + 1;
    let mut parts: Vec<(String, String)> = vec![
        (
            "[Content_Types].xml".to_string(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>{overrides}</Types>"#
            ),
        ),
        (
            "_rels/.rels".to_string(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml".to_string(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{MAIN_NS}" xmlns:r="{REL_NS}"><sheets>{sheet_list}</sheets>{workbook_tail}</workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels".to_string(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}">{relationships}<Relationship Id="rId{styles_id}" Type="{REL_NS}/styles" Target="styles.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/styles.xml".to_string(),
            format!(
                r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="{MAIN_NS}"><numFmts count="2"><numFmt numFmtId="164" formatCode="#,##0.00"/><numFmt numFmtId="165" formatCode="d/m/yyyy"/></numFmts><fonts count="1"><font><sz val="11"/><name val="Calibri"/><family val="2"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="165" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"##
            ),
        ),
    ];
    for (index, (_, data)) in sheets.iter().enumerate() {
        parts.push((
            format!("xl/worksheets/sheet{}.xml", index + 1),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{MAIN_NS}" xmlns:r="{REL_NS}"><sheetData>{data}</sheetData><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"/></worksheet>"#
            ),
        ));
    }
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, body) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("writable entry");
        zip.write_all(body.as_bytes()).expect("writable entry body");
    }
    zip.finish().expect("finished zip").into_inner()
}

/// Column A of `rows`, one cell per row: `(cell XML)`.
fn column_a(cells: &[&str]) -> String {
    cells
        .iter()
        .enumerate()
        .map(|(index, cell)| format!(r#"<row r="{}">{cell}</row>"#, index + 1))
        .collect()
}

fn number(reference: &str, value: f64) -> String {
    format!(r#"<c r="{reference}"><v>{value}</v></c>"#)
}

/// A formula cell with its cached value (and cell type, if any).
fn formula(
    reference: &str,
    text: &str,
    cached: &str,
    cell_type: Option<&str>,
    style: u32,
) -> String {
    let type_attribute: String = cell_type.map_or(String::new(), |kind| format!(r#" t="{kind}""#));
    let text: String = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    format!(r#"<c r="{reference}" s="{style}"{type_attribute}><f>{text}</f><v>{cached}</v></c>"#)
}

/// A formula cell with no cached value at all.
fn formula_without_value(reference: &str, text: &str) -> String {
    format!(r#"<c r="{reference}"><f>{text}</f></c>"#)
}

fn cell_text(cell: &TableCell) -> String {
    cell.content
        .iter()
        .filter_map(|block| match block {
            Block::Paragraph(paragraph) => Some(
                paragraph
                    .runs
                    .iter()
                    .map(|run| run.text.as_str())
                    .collect::<String>(),
            ),
            _ => None,
        })
        .collect()
}

/// The printed text of the first sheet's cells, row by row.
fn printed(data: &[u8]) -> Vec<Vec<String>> {
    let (doc, _warnings) = XlsxParser
        .parse(data, &ConvertOptions::default())
        .expect("workbook parses");
    let page: &SheetPage = match &doc.pages[0] {
        Page::Sheet(page) => page,
        _ => panic!("expected a sheet page"),
    };
    page.table
        .rows
        .iter()
        .map(|row| row.cells.iter().map(cell_text).collect())
        .collect()
}

fn printed_column_a(data: &[u8]) -> Vec<String> {
    printed(data)
        .into_iter()
        .map(|row| row.into_iter().next().unwrap_or_default())
        .collect()
}

const LIBREOFFICE_CALC_PR: &str =
    r#"<calcPr iterateCount="100" refMode="A1" iterate="false" iterateDelta="0.0001"/>"#;

fn sum_workbook(workbook_tail: &str) -> Vec<u8> {
    let data: String = column_a(&[
        &number("A1", 2.0),
        &number("A2", 3.0),
        &formula("A3", "A1+A2", "0", None, 0),
        &formula("A4", "SUM(A1:A3)*10", "0", None, 0),
    ]);
    workbook(&[("Sheet1", &data)], workbook_tail)
}

#[test]
fn test_a_workbook_without_calc_properties_prints_recalculated_results() {
    let column: Vec<String> = printed_column_a(&sum_workbook(""));
    assert_eq!(column[2], "5");
    assert_eq!(column[3], "100");
}

#[test]
fn test_a_workbook_without_a_calc_id_prints_recalculated_results() {
    let column: Vec<String> = printed_column_a(&sum_workbook(LIBREOFFICE_CALC_PR));
    assert_eq!(column[2], "5");
}

#[test]
fn test_calc_id_zero_and_full_calc_on_load_print_recalculated_results() {
    for calc_pr in [
        r#"<calcPr calcId="0"/>"#,
        r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#,
    ] {
        let column: Vec<String> = printed_column_a(&sum_workbook(calc_pr));
        assert_eq!(column[2], "5", "{calc_pr}");
    }
}

#[test]
fn test_manual_calculation_prints_the_cached_results() {
    let column: Vec<String> = printed_column_a(&sum_workbook(r#"<calcPr calcMode="manual"/>"#));
    assert_eq!(column[2], "0");
    assert_eq!(column[3], "0");
}

#[test]
fn test_keep_cached_values_prints_the_cached_results() {
    let options = ConvertOptions {
        keep_cached_values: true,
        ..ConvertOptions::default()
    };
    let (doc, _warnings) = XlsxParser
        .parse(&sum_workbook(""), &options)
        .expect("workbook parses");
    let Page::Sheet(page) = &doc.pages[0] else {
        panic!("expected a sheet page");
    };
    let column: Vec<String> = page
        .table
        .rows
        .iter()
        .map(|row| row.cells.first().map(cell_text).unwrap_or_default())
        .collect();
    assert_eq!(column[2], "0");
    assert_eq!(column[3], "0");
    // The streaming parser honours it too.
    let (chunks, _warnings) = XlsxParser
        .parse_streaming(&sum_workbook(""), &options, 100)
        .expect("workbook parses");
    let Page::Sheet(page) = &chunks[0].pages[0] else {
        panic!("expected a sheet page");
    };
    assert_eq!(cell_text(&page.table.rows[2].cells[0]), "0");
}

#[test]
fn test_an_excel_calculated_workbook_keeps_its_cached_results() {
    // Excel's own results are what it would recompute; keep them.
    let column: Vec<String> = printed_column_a(&sum_workbook(r#"<calcPr calcId="191029"/>"#));
    assert_eq!(column[2], "0");
}

#[test]
fn test_a_formula_without_a_cached_value_is_calculated_in_any_workbook() {
    let data: String = column_a(&[
        &number("A1", 2.0),
        &number("A2", 3.0),
        &formula_without_value("A3", "A1*A2"),
    ]);
    let column: Vec<String> = printed_column_a(&workbook(
        &[("Sheet1", &data)],
        r#"<calcPr calcId="191029"/>"#,
    ));
    assert_eq!(column[2], "6");
}

#[test]
fn test_a_placeholder_text_result_becomes_the_formatted_number() {
    // LibreOffice can store a single space as a numeric formula's result;
    // Excel prints the number in the cell's format.
    let data: String = column_a(&[
        &number("A1", 1234.5),
        &formula("A2", "A1*1", " ", Some("str"), 1),
    ]);
    let column: Vec<String> =
        printed_column_a(&workbook(&[("Sheet1", &data)], LIBREOFFICE_CALC_PR));
    assert_eq!(column[1], "1,234.50");
}

#[test]
fn test_a_libreoffice_add_in_function_prints_name_error() {
    let data: String = column_a(&[
        &number("A1", 45000.0),
        &formula(
            "A2",
            "com.sun.star.sheet.addin.Analysis.getEomonth(A1,1)",
            "45046",
            None,
            0,
        ),
    ]);
    let column: Vec<String> =
        printed_column_a(&workbook(&[("Sheet1", &data)], LIBREOFFICE_CALC_PR));
    assert_eq!(column[1], "#NAME?");
}

#[test]
fn test_an_unmodelled_function_keeps_its_cached_value() {
    let data: String = column_a(&[
        &number("A1", 2.0),
        &formula("A2", "TODAY()", "45000", None, 0),
        &formula("A3", "A2+A1", "0", None, 0),
    ]);
    let column: Vec<String> = printed_column_a(&workbook(&[("Sheet1", &data)], ""));
    assert_eq!(column[1], "45000");
    // A formula reading it uses that cached value.
    assert_eq!(column[2], "45002");
}

#[test]
fn test_a_circular_reference_keeps_its_cached_values() {
    let data: String = column_a(&[
        &formula("A1", "A2+1", "7", None, 0),
        &formula("A2", "A1+1", "8", None, 0),
    ]);
    let column: Vec<String> = printed_column_a(&workbook(&[("Sheet1", &data)], ""));
    assert_eq!(column[..2], ["7".to_string(), "8".to_string()]);
}

#[test]
fn test_relative_defined_names_wrap_around_the_sheet() {
    // As LibreOffice writes them: relative to A1, so `XFD1` is "the column
    // to the left" and `A1048576` "the row above".
    let rows: String = [
        r#"<row r="1"><c r="A1"><v>10</v></c><c r="B1"><f>LEFTCELL*2</f><v>0</v></c></row>"#,
        r#"<row r="2"><c r="A2"><f>ABOVE+1</f><v>0</v></c></row>"#,
    ]
    .concat();
    let names: &str = r#"<definedNames><definedName name="LEFTCELL">Sheet1!XFD1</definedName><definedName name="ABOVE" localSheetId="0">Sheet1!A1048576</definedName></definedNames>"#;
    let rows_printed: Vec<Vec<String>> = printed(&workbook(&[("Sheet1", &rows)], names));
    assert_eq!(rows_printed[0][1], "20");
    assert_eq!(rows_printed[1][0], "11");
}

#[test]
fn test_a_named_column_meets_the_formula_row_by_implicit_intersection() {
    let rows: String = [
        r#"<row r="1"><c r="A1"><v>4</v></c><c r="B1"><f>IF(ISNUMBER(AMOUNTS),AMOUNTS*3,"-")</f><v>0</v></c></row>"#,
        r#"<row r="2"><c r="A2" t="inlineStr"><is><t>x</t></is></c><c r="B2"><f>IF(ISNUMBER(AMOUNTS),AMOUNTS*3,"-")</f><v>0</v></c></row>"#,
    ]
    .concat();
    let names: &str = r#"<definedNames><definedName name="AMOUNTS">Sheet1!$A$1:$A$2</definedName></definedNames>"#;
    let rows_printed: Vec<Vec<String>> = printed(&workbook(&[("Sheet1", &rows)], names));
    assert_eq!(rows_printed[0][1], "12");
    assert_eq!(rows_printed[1][1], "-");
}

#[test]
fn test_references_to_another_sheet_are_followed() {
    let first: String = column_a(&[&formula("A1", "'Rates sheet'!A1*2", "0", None, 0)]);
    let second: String = column_a(&[&formula("A1", "3+4", "0", None, 0)]);
    let column: Vec<String> = printed_column_a(&workbook(
        &[("Sheet1", &first), ("Rates sheet", &second)],
        "",
    ));
    assert_eq!(column[0], "14");
}

#[test]
fn test_date_functions_follow_excel_serials() {
    // 15 January 2024 is serial 45306.
    let data: String = column_a(&[
        &formula("A1", "DATE(2024,1,15)", "0", None, 0),
        &formula("A2", "EOMONTH(A1,1)", "0", None, 0),
        &formula("A3", "EDATE(DATE(2024,1,31),1)", "0", None, 0),
        &formula(
            "A4",
            "DAY(A3)+MONTH(A3)*100+(YEAR(A3)-2000)*10000",
            "0",
            None,
            0,
        ),
        &formula("A5", "DATE(1900,3,1)-DATE(1900,2,28)", "0", None, 0),
    ]);
    let column: Vec<String> = printed_column_a(&workbook(&[("Sheet1", &data)], ""));
    assert_eq!(column[0], "45306");
    // 29 February 2024.
    assert_eq!(column[1], "45351");
    assert_eq!(column[3], "240229");
    // Excel's fictitious 29 February 1900 sits between them.
    assert_eq!(column[4], "2");
}

#[test]
fn test_rounding_and_lookup_functions() {
    let rows: String = [
        r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1" t="inlineStr"><is><t>one</t></is></c></row>"#,
        r#"<row r="2"><c r="A2"><v>5</v></c><c r="B2" t="inlineStr"><is><t>five</t></is></c></row>"#,
        r#"<row r="3"><c r="A3"><v>9</v></c><c r="B3" t="inlineStr"><is><t>nine</t></is></c></row>"#,
        r#"<row r="4"><c r="A4"><f>ROUND(2.675,2)</f><v>0</v></c><c r="B4"><f>VLOOKUP(6,A1:B3,2)</f><v>0</v></c></row>"#,
        r#"<row r="5"><c r="A5"><f>ROUNDUP(-1.21,1)</f><v>0</v></c><c r="B5"><f>VLOOKUP("NINE",B1:B3,1,FALSE)&amp;INDEX(B1:B3,2)</f><v>0</v></c></row>"#,
        r#"<row r="6"><c r="A6"><f>LARGE(A1:A3,2)+MATCH(9,A1:A3,0)</f><v>0</v></c><c r="B6"><f>COUNTIF(A1:A3,"&gt;4")+SUMIF(A1:A3,"&lt;6")*10</f><v>0</v></c></row>"#,
    ]
    .concat();
    let rows_printed: Vec<Vec<String>> = printed(&workbook(&[("Sheet1", &rows)], ""));
    assert_eq!(rows_printed[3][0], "2.68");
    assert_eq!(rows_printed[3][1], "five");
    assert_eq!(rows_printed[4][0], "-1.3");
    assert_eq!(rows_printed[4][1], "ninefive");
    assert_eq!(rows_printed[5][0], "8");
    assert_eq!(rows_printed[5][1], "62");
}

#[test]
fn test_financial_functions() {
    let data: String = column_a(&[
        &formula("A1", "ROUND(PMT(0.01,12,1000),2)", "0", None, 0),
        &formula("A2", "ROUND(NPER(0.01,-100,1000),4)", "0", None, 0),
        &formula("A3", "ROUND(RATE(12,-100,1000),5)", "0", None, 0),
        &formula("A4", "ROUND(EFFECT(0.05,12),5)", "0", None, 0),
    ]);
    let column: Vec<String> = printed_column_a(&workbook(&[("Sheet1", &data)], ""));
    assert_eq!(column[0], "-88.85");
    assert_eq!(column[1], "10.5886");
    assert_eq!(column[2], "0.02923");
    assert_eq!(column[3], "0.05116");
}

#[test]
fn test_text_and_error_results() {
    let data: String = column_a(&[
        &formula(
            "A1",
            r#""a"&LEFT("bcd",2)&UPPER("e")&LEN("fgh")"#,
            "",
            Some("str"),
            0,
        ),
        &formula("A2", "1/0", "0", None, 0),
        &formula("A3", "IFERROR(1/0,\"none\")", "0", None, 0),
        &formula("A4", "IF(1>2,\"yes\")", "0", None, 0),
    ]);
    let column: Vec<String> = printed_column_a(&workbook(&[("Sheet1", &data)], ""));
    assert_eq!(column[0], "abcE3");
    assert_eq!(column[1], "#DIV/0!");
    assert_eq!(column[2], "none");
    assert_eq!(column[3], "FALSE");
}

#[test]
fn test_shared_formula_children_shift_their_references() {
    let data: String = column_a(&[
        &number("A1", 1.0),
        r#"<c r="A2"><f t="shared" ref="A2:A4" si="0">A1+1</f><v>0</v></c>"#,
        r#"<c r="A3"><f t="shared" si="0"/><v>0</v></c>"#,
        r#"<c r="A4"><f t="shared" si="0"/><v>0</v></c>"#,
    ]);
    let column: Vec<String> = printed_column_a(&workbook(&[("Sheet1", &data)], ""));
    assert_eq!(
        column[1..4],
        ["2".to_string(), "3".to_string(), "4".to_string()]
    );
}

#[test]
fn test_writing_results_back_declares_no_rows_or_columns() {
    // A column the file never declared prints at the sheet's default width;
    // `Worksheet::get_cell_mut` would declare it, at umya's 8.38 characters,
    // and narrow it.
    let data: String = format!(
        r#"<row r="2">{}{}</row>"#,
        number("A2", 2.0),
        formula("C2", "A2*2", "0", Some("str"), 0),
    );
    let bytes: Vec<u8> = workbook(&[("Sheet1", &data)], "<calcPr/>");
    let mut book = umya_spreadsheet::reader::xlsx::read_reader(std::io::Cursor::new(&bytes), true)
        .expect("workbook reads");
    let dimensions = |book: &umya_spreadsheet::Spreadsheet| {
        let sheet = book.get_sheet(&0).expect("the sheet");
        (
            sheet.get_column_dimensions().len(),
            sheet.get_row_dimensions().len(),
        )
    };
    let before = dimensions(&book);
    super::recalculate(&mut book, &bytes);
    let sheet = book.get_sheet(&0).expect("the sheet");
    assert_eq!(sheet.get_value((3, 2)), "4");
    assert_eq!(dimensions(&book), before);
}
