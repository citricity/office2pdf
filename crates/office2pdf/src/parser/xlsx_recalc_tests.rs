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
    workbook_with_parts(sheets, workbook_tail, "", &[])
}

/// [`workbook`] with more workbook relationships and package parts.
fn workbook_with_parts(
    sheets: &[(&str, &str)],
    workbook_tail: &str,
    extra_relationships: &str,
    extra_parts: &[(&str, &str)],
) -> Vec<u8> {
    let mut overrides = String::new();
    let mut sheet_list = String::new();
    let mut relationships = String::from(extra_relationships);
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
        // Column widths, if any, lead the sheet's data.
        let (columns, data): (&str, &str) = match data.split_once("</cols>") {
            Some((columns, data)) => (columns, data),
            None => ("", data),
        };
        let columns: String = if columns.is_empty() {
            String::new()
        } else {
            format!("{columns}</cols>")
        };
        parts.push((
            format!("xl/worksheets/sheet{}.xml", index + 1),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{MAIN_NS}" xmlns:r="{REL_NS}">{columns}<sheetData>{data}</sheetData><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"/></worksheet>"#
            ),
        ));
    }
    parts.extend(
        extra_parts
            .iter()
            .map(|(name, body)| (name.to_string(), body.to_string())),
    );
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
    // Current Excel's own results are what it would recompute; keep them.
    for calc_pr in [
        r#"<calcPr calcId="191029"/>"#,
        r#"<calcPr calcId="191028"/>"#,
    ] {
        let column: Vec<String> = printed_column_a(&sum_workbook(calc_pr));
        assert_eq!(column[2], "0", "{calc_pr}");
    }
}

#[test]
fn test_a_workbook_last_calculated_by_an_older_excel_prints_recalculated_results() {
    // Excel 2007 to 2019 stamps; current Excel recalculates them on open.
    for calc_id in [
        "122211", "124519", "125725", "145621", "152511", "162913", "171027", "181029",
    ] {
        let calc_pr: String = format!(r#"<calcPr calcId="{calc_id}"/>"#);
        let column: Vec<String> = printed_column_a(&sum_workbook(&calc_pr));
        assert_eq!(column[2], "5", "{calc_pr}");
    }
}

#[test]
fn test_a_newer_function_cached_as_name_error_is_calculated_in_an_excel_workbook() {
    // Excel 2016 saves `MINIFS` and `MAXIFS` as `#NAME?`; current Excel
    // computes them when it opens the file.
    let data: String = column_a(&[
        &number("A1", 2.0),
        &number("A2", 3.0),
        r#"<c r="A3" t="e"><f>_xlfn.MAXIFS(A1:A2,A1:A2,"&gt;0")</f><v>#NAME?</v></c>"#,
        r#"<c r="A4" t="e"><f>NOSUCHFUNCTION(A1)</f><v>#NAME?</v></c>"#,
    ]);
    let column: Vec<String> = printed_column_a(&workbook(
        &[("Sheet1", &data)],
        r#"<calcPr calcId="191029"/>"#,
    ));
    assert_eq!(column[2], "3");
    assert_eq!(column[3], "#NAME?");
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

/// An add-in linked as an external book has gone with the machine that saved
/// the file: probed, Excel prints `#NAME?`, and `IFERROR` catches it.
#[test]
fn test_a_function_of_an_external_book_prints_name_error() {
    let data: String = column_a(&[
        &formula("A1", r#"[1]!Quote("x")"#, "old", Some("str"), 0),
        &formula(
            "A2",
            r#"IFERROR([1]!Quote(1),"caught")"#,
            "old",
            Some("str"),
            0,
        ),
    ]);
    let sheets = [("Sheet1", data.as_str())];
    assert_eq!(
        printed_column_a(&workbook(&sheets, "")),
        ["#NAME?", "caught"]
    );
    // Results current Excel calculated are kept.
    assert_eq!(
        printed_column_a(&workbook(&sheets, r#"<calcPr calcId="191029"/>"#)),
        ["old", "old"]
    );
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

/// A range met outside its rows or columns is `#VALUE!` in Excel, not the
/// blank past its end; a whole column stays blank below the used cells.
#[test]
fn test_a_range_outside_the_formula_row_or_column_is_a_value_error() {
    let rows: String = [
        r#"<row r="1"><c r="A1"><v>4</v></c><c r="B1"><v>6</v></c></row>"#,
        r#"<row r="2"><c r="A2"><v>5</v></c></row>"#,
        r#"<row r="4"><c r="C4"><f>A1:A2*2</f><v>0</v></c><c r="D4"><f>ABS(A1:B1)</f><v>0</v></c><c r="E4"><f>ISERROR(A1:A2)</f><v>0</v></c><c r="F4"><f>A:A+1</f><v>0</v></c></row>"#,
        r#"<row r="5"><c r="A5"><f>A1:B1*2</f><v>0</v></c></row>"#,
    ]
    .concat();
    let rows_printed: Vec<Vec<String>> = printed(&workbook(&[("Sheet1", &rows)], ""));
    assert_eq!(rows_printed[3][2], "#VALUE!");
    assert_eq!(rows_printed[3][3], "#VALUE!");
    assert_eq!(rows_printed[3][4], "TRUE");
    assert_eq!(rows_printed[3][5], "1");
    assert_eq!(rows_printed[4][0], "8");
}

/// Aggregates skip text and booleans in a referenced cell, as in a range.
#[test]
fn test_aggregates_skip_text_and_booleans_in_referenced_cells() {
    let rows: String = [
        r#"<row r="1"><c r="A1"><v>4</v></c><c r="B1" t="inlineStr"><is><t>x</t></is></c><c r="C1" t="b"><v>1</v></c><c r="D1"><v>-2</v></c></row>"#,
        r#"<row r="2"><c r="A2"><f>SUM(A1,B1,C1)</f><v>0</v></c><c r="B2"><f>MIN(B1,C1,D1)</f><v>0</v></c><c r="C2"><f>PRODUCT(A1,B1)</f><v>0</v></c><c r="D2"><f>AND(A1,B1)</f><v>0</v></c><c r="E2"><f>SUM(A1,TRUE)</f><v>0</v></c><c r="F2"><f>MAX(B1,C1)</f><v>0</v></c></row>"#,
    ]
    .concat();
    let rows_printed: Vec<Vec<String>> = printed(&workbook(&[("Sheet1", &rows)], ""));
    assert_eq!(rows_printed[1][..6], ["4", "-2", "4", "TRUE", "5", "0"]);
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
fn test_date_counts_its_days_along_excels_1900_calendar() {
    // Windows Excel: `DATE(1900,2,29)` and `DATE(1900,1,60)` are both the
    // fictitious 29 February (60), and a day count from January runs on
    // through it (`DATE(1900,1,22222)` is 22222).
    let data: String = column_a(&[
        &formula("A1", "DATE(1900,2,29)", "0", None, 0),
        &formula("A2", "DATE(1900,1,60)", "0", None, 0),
        &formula("A3", "DATE(1900,1,22222)", "0", None, 0),
        &formula("A4", "DATE(1900,3,0)", "0", None, 0),
        &formula("A5", "DATE(1900,1,59)", "0", None, 0),
    ]);
    let column: Vec<String> = printed_column_a(&workbook(&[("Sheet1", &data)], ""));
    assert_eq!(column, ["60", "60", "22222", "60", "59"]);
}

#[test]
fn test_approximate_lookups_binary_search_unsorted_keys_as_excel_does() {
    // Probed with `MATCH(wanted, C:L, 1)` in Windows Excel over unsorted
    // rows of ten cells: Excel halves the range rather than scanning it.
    let cases: [(&[f64], f64, &str); 4] = [
        (&[14.0, 2.0, 13.0, 10.0, 15.0, 2.0, 18.0, 10.0], 10.0, "2"),
        (&[16.0, 16.0, 18.0, 0.0, 18.0, 20.0, 0.0], 1.0, "#N/A"),
        (&[2.0, 7.0, 3.0, 8.0, 5.0], 8.0, "5"),
        (&[5.0, 0.0, 1.0, 16.0, 6.0], 16.0, "5"),
    ];
    let mut rows: String = String::new();
    for (index, (keys, wanted, _)) in cases.iter().enumerate() {
        let row: usize = index + 1;
        let cells: String = keys
            .iter()
            .enumerate()
            .map(|(column, key)| {
                let letter: char = (b'C' + column as u8) as char;
                number(&format!("{letter}{row}"), *key)
            })
            .collect();
        rows.push_str(&format!(
            r#"<row r="{row}">{}{cells}</row>"#,
            formula(
                &format!("A{row}"),
                &format!("MATCH({wanted},C{row}:L{row},1)"),
                "0",
                None,
                0
            )
        ));
    }
    let printed_rows: Vec<Vec<String>> = printed(&workbook(&[("Sheet1", &rows)], ""));
    let found: Vec<&str> = printed_rows.iter().map(|row| row[0].as_str()).collect();
    let expected: Vec<&str> = cases.iter().map(|case| case.2).collect();
    assert_eq!(found, expected);
}

#[test]
fn test_countif_with_an_error_criterion_counts_that_error() {
    let data: String = column_a(&[
        &formula("A1", "1/0", "0", None, 0),
        &formula("A2", "1/0", "0", None, 0),
        &formula("A3", "NA()", "0", None, 0),
        &number("A4", 4.0),
        &formula("A5", "COUNTIF(A1:A4,1/0)", "0", None, 0),
    ]);
    let column: Vec<String> = printed_column_a(&workbook(&[("Sheet1", &data)], ""));
    assert_eq!(column[4], "2");
}

#[test]
fn test_text_with_a_bracketed_text_placeholder_is_a_value_error() {
    // Windows Excel: `[@]` is no format code, whatever the value.
    let data: String = column_a(&[
        &formula("A1", r#"TEXT(TRUE,"0;0;0;[@]")"#, "0", None, 0),
        &formula("A2", r#"TEXT("ab","[@]")"#, "0", None, 0),
        &formula("A3", r#"TEXT(TRUE,"0;0;0;@")"#, "0", None, 0),
    ]);
    let column: Vec<String> = printed_column_a(&workbook(&[("Sheet1", &data)], ""));
    assert_eq!(column, ["#VALUE!", "#VALUE!", "TRUE"]);
}

#[test]
fn test_text_reads_decimals_after_a_month_code_in_a_time_format() {
    // Windows Excel: `TEXT(0.0855,"[m]:mm.0")` is `123:01.2`, the month
    // then the tenths of the seconds.
    let data: String = column_a(&[&formula("A1", r#"TEXT(0.0855,"[m]:mm.0")"#, "0", None, 0)]);
    let column: Vec<String> = printed_column_a(&workbook(&[("Sheet1", &data)], ""));
    assert_eq!(column, ["123:01.2"]);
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

/// What Sheet1's column A prints for each of `formulas` (no cached values),
/// over a data sheet `D` probed with Excel for Microsoft 365 on Windows:
/// `E1:E3` 1, 2, 3; `E4` `=SUBTOTAL(9,E1:E3)`; `E5` 100 on a hidden row;
/// `E6` "txt"; `E7` 5; `F1:F3` "a", "b", "c"; `Z1` empty.
fn evaluated(formulas: &[&str]) -> Vec<String> {
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let cells: Vec<String> = formulas
        .iter()
        .enumerate()
        .map(|(index, text)| {
            format!(
                r#"<c r="A{}" t="str"><f>{}</f></c>"#,
                index + 1,
                escape(text)
            )
        })
        .collect();
    // A wide column A, as in the probe, so General shows every digit.
    let sheet: String = format!(
        r#"<cols><col min="1" max="1" width="30" customWidth="1"/></cols>{}"#,
        column_a(&cells.iter().map(String::as_str).collect::<Vec<&str>>())
    );
    let text = |reference: &str, value: &str| {
        format!(r#"<c r="{reference}" t="inlineStr"><is><t>{value}</t></is></c>"#)
    };
    let data: String = [
        format!(
            r#"<row r="1">{}{}</row>"#,
            number("E1", 1.0),
            text("F1", "a")
        ),
        format!(
            r#"<row r="2">{}{}</row>"#,
            number("E2", 2.0),
            text("F2", "b")
        ),
        format!(
            r#"<row r="3">{}{}</row>"#,
            number("E3", 3.0),
            text("F3", "c")
        ),
        format!(
            r#"<row r="4"><c r="E4"><f>{}</f></c></row>"#,
            escape("SUBTOTAL(9,E1:E3)")
        ),
        format!(r#"<row r="5" hidden="1">{}</row>"#, number("E5", 100.0)),
        format!(r#"<row r="6">{}</row>"#, text("E6", "txt")),
        format!(r#"<row r="7">{}</row>"#, number("E7", 5.0)),
    ]
    .concat();
    printed_column_a(&workbook(&[("Sheet1", &sheet), ("D", &data)], ""))
}

fn assert_evaluates(cases: &[(&str, &str)]) {
    let formulas: Vec<&str> = cases.iter().map(|(formula, _)| *formula).collect();
    let printed: Vec<String> = evaluated(&formulas);
    for ((formula, expected), got) in cases.iter().zip(printed) {
        assert_eq!(&got, expected, "{formula}");
    }
}

/// The functions conditional formats lean on: a text rule's `SEARCH` and
/// `LEFT`, a Gantt bar's `MEDIAN`, a banding rule's `ISEVEN`.
#[test]
fn test_functions_of_conditional_format_formulas() {
    assert_evaluates(&[
        (r#"SEARCH("PIE","Apple pie")"#, "7"),
        (r#"SEARCH("p","Apple pie",4)"#, "7"),
        (r#"ISERROR(SEARCH("pear","Apple pie"))"#, "TRUE"),
        (r#"SEARCH("","abc")"#, "1"),
        (r#"SEARCH("p?e","Apple pie")"#, "3"),
        (r#"SEARCH("~?","who?")"#, "4"),
        (r#"SEARCH("a","abc",9)"#, "#VALUE!"),
        (r#"SEARCH("a","abca",2)"#, "4"),
        (r#"SEARCH("a*e","banane")"#, "2"),
        (r#"SEARCH("a*x","banane")"#, "#VALUE!"),
        (r#"SEARCH("*n?","banane",3)"#, "3"),
        (r#"SEARCH("bananes","banane")"#, "#VALUE!"),
        (r#"SEARCH("","abc",4)"#, "4"),
        (r#"SEARCH("x",REPT("ab",16000)&"x")"#, "32001"),
        (r#"SEARCH("x*b",REPT("ab",16000)&"x")"#, "#VALUE!"),
        ("SEARCH(\"x\",\"\u{1f600}x\")", "2"),
        ("SEARCH(\"x\",\"x\u{1f600}x\",3)", "3"),
        ("LEN(\"\u{1f600}x\")", "2"),
        ("LEN(LEFT(\"\u{1f600}x\",1))", "1"),
        ("MEDIAN(5,D!E1,D!E3)", "3"),
        ("MEDIAN(D!E1:E3,5)", "2.5"),
        ("ISEVEN(4)", "TRUE"),
        ("ISODD(-3.9)", "TRUE"),
        ("ISODD(2)", "FALSE"),
    ]);
}

/// `MINIFS` and `MAXIFS` as Windows Excel recalculates them on open: the
/// least or greatest matched number, 0 when nothing matches. Workbooks from
/// older Excel store `#NAME?` for them.
#[test]
fn test_minifs_and_maxifs_reduce_the_matched_numbers() {
    assert_evaluates(&[
        (r##"_xlfn.MINIFS(D!E1:E3,D!F1:F3,"<>b")"##, "1"),
        (r##"_xlfn.MAXIFS(D!E1:E3,D!F1:F3,"<>b")"##, "3"),
        (r##"_xlfn.MAXIFS(D!E1:E3,D!F1:F3,"b",D!E1:E3,">1")"##, "2"),
        (r##"_xlfn.MINIFS(D!E1:E3,D!F1:F3,"z")"##, "0"),
    ]);
}

/// Windows Excel's `TEXT` results for the codes the formatter missed
/// (English, United States).
#[test]
fn test_text_matches_excel_for_weekday_decimal_percent_and_exponent_codes() {
    assert_evaluates(&[
        (r##"TEXT(45000,"aaa")"##, "Wed"),
        (r##"TEXT(45000,"aaaa")"##, "Wednesday"),
        (r##"TEXT(45000,"ddd aaa")"##, "Wed Wed"),
        (r##"TEXT(45000,"e")"##, "2023"),
        (r##"TEXT(1234.5,"#.##0")"##, "1234.50"),
        (r##"TEXT(0.5,"#.##0")"##, ".50"),
        (r##"TEXT(1234567.891,"#.##0")"##, "1234567.891"),
        (r##"TEXT(0.1234,"0,00%")"##, "012%"),
        (r##"TEXT(12.3456,"0,00%")"##, "1,235%"),
        (r##""["&TEXT(0.25,"# ?/?")&"]""##, "[ 1/4]"),
        (r##"TEXT(3.25,"# ?/?")"##, "3 1/4"),
        (r##"TEXT(123456.789,"0E+0")"##, "1E+5"),
        (r##"TEXT(123456.789,"0e+0")"##, "#VALUE!"),
        (r##"TEXT(123456.789,"#e-#")"##, "#VALUE!"),
        (r##"TEXT(123456.789,"0.0e+00")"##, "#VALUE!"),
        (r##"TEXT(1.5,"0 d")"##, "#VALUE!"),
        (r##"TEXT(1.5,"0.0 h")"##, "#VALUE!"),
        (r##"TEXT(1.5,"# m")"##, "#VALUE!"),
        (r##"TEXT(1.5,"0 \d")"##, "2 d"),
        (r##"TEXT(0.75,"[h]:mm:ss.00")"##, "18:00:00.00"),
    ]);
}

/// Windows Excel's `TEXT` results for time formats, one-section
/// conditions and booleans in a text section (issue #2687).
#[test]
fn test_text_matches_excel_for_times_conditions_and_booleans() {
    let time: &str = "(2/24+3/(24*60)+4/(24*60*60))";
    let cases: Vec<(String, &str)> = vec![
        (format!(r#"TEXT({time},"[h]:m:s.000")"#), "2:3:4.000"),
        (format!(r#"TEXT(1.5+{time},"[h]:m:s.000")"#), "38:3:4.000"),
        (format!(r#"TEXT({time},"[m]:s.000")"#), "123:4.000"),
        (
            format!(r#"TEXT({time},"[h]"" [hrs, ""mm""] elapsed""")"#),
            "2 [hrs, 03] elapsed",
        ),
        (format!(r#"TEXT({time},"[h]:mm:ss.000")"#), "2:03:04.000"),
        (format!(r#"TEXT(1.5+{time},"mm:ss.00")"#), "03:04.00"),
        (format!(r#"TEXT(-{time},"[h]:mm:ss.000")"#), "#VALUE!"),
        (format!(r#"TEXT(-{time},"[s]")"#), "-7384"),
        (format!(r#"TEXT({time},"h:m"" @ text ""[ss]")"#), "#VALUE!"),
        (
            format!(r#"TEXT({time},"[s]"" [sec, ""ss""] elapsed""")"#),
            "7384 [sec, 7384] elapsed",
        ),
        (
            format!(r#"TEXT(-(1.5+{time}),"[h]"" [hrs, ""hh""] elapsed""")"#),
            "-38 [hrs, 38] elapsed",
        ),
        (
            format!(r#"TEXT(-{time},"[h]"" [hrs, ""mm""] elapsed""")"#),
            "#VALUE!",
        ),
        (r#"TEXT(150,"[<99]#"" abc""")"#.to_string(), "150"),
        (r#"TEXT(5,"[<99]#"" abc""")"#.to_string(), "5 abc"),
        (r#"TEXT(-7,"[>99]0.0"" big""")"#.to_string(), "-7"),
        (r#"TEXT(99,"[<>99]#"" abc""")"#.to_string(), "99"),
        (r#"TEXT(TRUE,";;;-@-")"#.to_string(), "-TRUE-"),
        (r#"TEXT(FALSE,";;;""ab""")"#.to_string(), "ab"),
        (r#"TEXT(TRUE,"0")"#.to_string(), "TRUE"),
    ];
    let cases: Vec<(&str, &str)> = cases
        .iter()
        .map(|(formula, expected)| (formula.as_str(), *expected))
        .collect();
    assert_evaluates(&cases);
}

#[test]
fn test_text_formats_a_value_as_excel_does() {
    assert_evaluates(&[
        (r##"TEXT(1234.567,"#,##0.00")"##, "1,234.57"),
        (r##"TEXT(0.25,"0%")"##, "25%"),
        (r##"TEXT(45000,"dd/mm/yyyy")"##, "15/03/2023"),
        // Letters English Excel does not read as format codes.
        (r##"TEXT(45000,"jj/mm/aaaa")"##, "#VALUE!"),
        (r##"TEXT(45000.5,"hh:mm")"##, "12:00"),
        (r##"TEXT(-5,"0.0")"##, "-5.0"),
        (r##"TEXT("abc","0.00")"##, "abc"),
        (r##"TEXT("12","0.00")"##, "12.00"),
        (r##"TEXT(1/3,"General")"##, "0.333333333"),
        (r##"TEXT(1234567890123,"General")"##, "1.23457E+12"),
        (r##"TEXT(5,"000")"##, "005"),
        (r##"TEXT(TRUE,"0")"##, "TRUE"),
        (r##"TEXT(12,"[>10]""big"";""small""")"##, "big"),
        (r##"TEXT(-1234.5,"#,##0;(#,##0)")"##, "(1,235)"),
        (r##"TEXT(0,"0;-0;""zero""")"##, "zero"),
        (r##"TEXT(45000,"dddd")"##, "Wednesday"),
        (r###"TEXT(7,"##")"###, "7"),
        (r##"TEXT("abc","@ ""x""")"##, "abc x"),
        (r##"TEXT(D!Z1,"0")"##, "0"),
        (r##"TEXT(0.5,"h AM/PM")"##, "12 PM"),
        (r##"TEXT(1234.5,"0.0E+00")"##, "1.2E+03"),
        (r##"TEXT(45000,"d mmm yy")"##, "15 Mar 23"),
        (r##"TEXT(-0.4,"0")"##, "0"),
        (r##"TEXT(1234.5,"")"##, ""),
        (r##"TEXT(2.5,"0")"##, "3"),
        (r##"TEXT(1234.5678,"$#,##0.00")"##, "$1,234.57"),
        (r###""0:"&TEXT(ABS(-7),"##")"###, "0:7"),
        (
            r##"TEXT(45000,"yyyy-mm-dd hh:mm:ss")"##,
            "2023-03-15 00:00:00",
        ),
        (r##"TEXT(0.75,"[h]:mm")"##, "18:00"),
        (r##"TEXT(-3,"0;0")"##, "3"),
        (r##"TEXT(45000,"mmmm d, yyyy")"##, "March 15, 2023"),
        (r##"TEXT(1234.5,"[$-409]#,##0")"##, "1,235"),
        (
            r##"TEXT(-1234.5,"#,##0.00_);[Red](#,##0.00)")"##,
            "(1,234.50)",
        ),
        (r##"TEXT(5,"n")"##, "#VALUE!"),
        (r##"TEXT("x","0;0;0")"##, "x"),
        (r##"TEXT(12345,"0,")"##, "12"),
        (r###"TEXT(0,"##")"###, ""),
    ]);
}

#[test]
fn test_subtotal_skips_nested_subtotals_and_hidden_rows() {
    assert_evaluates(&[
        ("SUBTOTAL(9,D!E1:E3)", "6"),
        ("SUBTOTAL(9,D!E1:E5)", "106"),
        ("SUBTOTAL(109,D!E1:E5)", "6"),
        ("SUBTOTAL(1,D!E1:E3)", "2"),
        ("SUBTOTAL(2,D!E1:E6)", "4"),
        ("SUBTOTAL(3,D!E1:E6)", "5"),
        ("SUBTOTAL(4,D!E1:E3)", "3"),
        ("SUBTOTAL(5,D!E1:E3)", "1"),
        ("SUBTOTAL(6,D!E1:E3)", "6"),
        ("SUBTOTAL(7,D!E1:E3)", "1"),
        ("SUBTOTAL(8,D!E1:E3)", "0.816496581"),
        ("SUBTOTAL(10,D!E1:E3)", "1"),
        ("SUBTOTAL(11,D!E1:E3)", "0.666666667"),
        ("SUBTOTAL(103,D!E1:E6)", "4"),
        ("SUBTOTAL(9,D!E1:E3,D!E5)", "106"),
        ("SUBTOTAL(12,D!E1:E3)", "#VALUE!"),
    ]);
}

#[test]
fn test_text_helpers_t_substitute_and_timevalue() {
    assert_evaluates(&[
        (r#"T("abc")"#, "abc"),
        ("T(5)", ""),
        ("T(D!E7)", ""),
        (r#"SUBSTITUTE("a-b-c","-","+")"#, "a+b+c"),
        (r#"SUBSTITUTE("a-b-c","-","+",2)"#, "a-b+c"),
        (r#"SUBSTITUTE("aaa","a","")"#, ""),
        ("SUBSTITUTE(123,2,9)", "193"),
        (r#"TIMEVALUE("0:30")"#, "0.020833333"),
        (r#"TIMEVALUE("12:30 PM")"#, "0.520833333"),
        (r#"TIMEVALUE("0:7")"#, "0.004861111"),
        (r#"TIMEVALUE("x")"#, "#VALUE!"),
        (r#"TIMEVALUE("2023-03-15 18:00")"#, "0.75"),
        (r#"TIMEVALUE("0:")"#, "0"),
        (r#"TIMEVALUE("25:00")"#, "0.041666667"),
        (r#"TIMEVALUE("0:75")"#, "0.052083333"),
        (r#"TIMEVALUE("12:00 AM")"#, "0"),
        (r#"TIMEVALUE("1:2:3.5")"#, "0.043096065"),
    ]);
}

#[test]
fn test_floor_rounds_down_to_a_multiple() {
    assert_evaluates(&[
        ("FLOOR(7.5,2)", "6"),
        ("FLOOR(-7.5,-2)", "-6"),
        ("FLOOR(-7.5,2)", "-8"),
        ("FLOOR(7.5,-2)", "#NUM!"),
        ("FLOOR(7.5,0)", "#DIV/0!"),
        ("FLOOR(0.234,0.01)", "0.23"),
    ]);
}

#[test]
fn test_textjoin_and_xlookup() {
    assert_evaluates(&[
        (r#"_xlfn.TEXTJOIN(", ",TRUE,"a","","b")"#, "a, b"),
        (r#"_xlfn.TEXTJOIN("-",FALSE,D!E1:E3,"")"#, "1-2-3-"),
        (r#"_xlfn.TEXTJOIN("",TRUE,D!E1:E3,D!E6)"#, "123txt"),
        ("_xlfn.XLOOKUP(2,D!E1:E3,D!F1:F3)", "b"),
        (r#"_xlfn.XLOOKUP(9,D!E1:E3,D!F1:F3,"none")"#, "none"),
        ("_xlfn.XLOOKUP(9,D!E1:E3,D!F1:F3)", "#N/A"),
        (r#"_xlfn.XLOOKUP("b*",D!F1:F3,D!E1:E3,,2)"#, "2"),
        ("_xlfn.XLOOKUP(2.5,D!E1:E3,D!F1:F3,,-1)", "b"),
        ("_xlfn.XLOOKUP(2.5,D!E1:E3,D!F1:F3,,1)", "c"),
        ("_xlfn.XLOOKUP(2,D!E1:E3,D!F1:F3,,0,-1)", "b"),
        (r#"_xlfn.XLOOKUP("B",D!F1:F3,D!E1:E3)"#, "2"),
    ]);
}

/// A workbook linking two external books: `[1]` (`ext.xlsx`) caches sheet
/// `Data` with `A1` 7, `B1` "abc", `A2` an empty text cell and `A3` 5;
/// `[2]` caches only sheet `Gone`, whose refresh failed, with `A1` 9. Sheet1's column A holds `formulas`, with no cached
/// values, and `B1:C2` the array formula `{=[1]Data!A1:B2}`.
fn external_link_workbook(formulas: &[&str]) -> Vec<u8> {
    let book = |id: &str, body: &str| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><externalLink xmlns="{MAIN_NS}" xmlns:r="{REL_NS}"><externalBook r:id="{id}">{body}</externalBook></externalLink>"#
        )
    };
    let link = |target: &str| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/externalLinkPath" Target="{target}" TargetMode="External"/></Relationships>"#
        )
    };
    let first: String = book(
        "rId1",
        r#"<sheetNames><sheetName val="Data"/></sheetNames><sheetDataSet><sheetData sheetId="0"><row r="1"><cell r="A1"><v>7</v></cell><cell r="B1" t="str"><v>abc</v></cell></row><row r="2"><cell r="A2" t="str"></cell></row><row r="3"><cell r="A3"><v>5</v></cell></row></sheetData></sheetDataSet>"#,
    );
    let second: String = book(
        "rId1",
        r#"<sheetNames><sheetName val="Gone"/></sheetNames><sheetDataSet><sheetData sheetId="0" refreshError="1"><row r="1"><cell r="A1"><v>9</v></cell></row></sheetData></sheetDataSet>"#,
    );
    let (first_link, second_link) = (link("ext.xlsx"), link("missing.xlsx"));
    let mut rows: Vec<String> = formulas
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let text: String = text.replace('&', "&amp;").replace('\'', "&apos;");
            format!(
                r#"<row r="{}"><c r="A{}"><f>{text}</f></c></row>"#,
                index + 1,
                index + 1
            )
        })
        .collect();
    rows[0] = rows[0].replace(
        "</row>",
        r#"<c r="B1"><f t="array" ref="B1:C2">[1]Data!A1:B2</f></c><c r="C1"/></row>"#,
    );
    rows[1] = rows[1].replace("</row>", r#"<c r="B2"/><c r="C2"/></row>"#);
    workbook_with_parts(
        &[("Sheet1", &rows.concat())],
        r#"<externalReferences><externalReference r:id="rId10"/><externalReference r:id="rId11"/></externalReferences>"#,
        &format!(
            r#"<Relationship Id="rId10" Type="{REL_NS}/externalLink" Target="externalLinks/externalLink1.xml"/><Relationship Id="rId11" Type="{REL_NS}/externalLink" Target="externalLinks/externalLink2.xml"/>"#
        ),
        &[
            ("xl/externalLinks/externalLink1.xml", &first),
            ("xl/externalLinks/_rels/externalLink1.xml.rels", &first_link),
            ("xl/externalLinks/externalLink2.xml", &second),
            (
                "xl/externalLinks/_rels/externalLink2.xml.rels",
                &second_link,
            ),
        ],
    )
}

#[test]
fn test_external_references_read_the_external_link_cache() {
    // Probed with Excel for Microsoft 365 on Windows (the linked files do
    // not exist): Excel prints the cached values, 0 for a cell the cache
    // lacks or holds empty, and #REF! for a book or sheet it has no cache
    // of. A cached sheet whose refresh failed prints the cells it caches
    // and #REF! for the rest, as Excel-printed workbooks show (issue #2686).
    let rows: Vec<Vec<String>> = printed(&external_link_workbook(&[
        "[1]Data!A1",
        "[1]Data!B1",
        "[1]Data!C1",
        "[1]Data!A2",
        "SUM([1]Data!A1:A3)",
        "'[other.xlsx]Data'!A1",
        "[1]Missing!A1",
        "[2]Data!A1",
        "'[ext.xlsx]Data'!A1",
        "[1]Data!A1+1",
        "[2]Gone!A1",
        "[2]Gone!B1",
    ]));
    let column_a: Vec<&str> = rows.iter().map(|row| row[0].as_str()).collect();
    assert_eq!(
        column_a,
        [
            "7", "abc", "0", "0", "12", "#REF!", "#REF!", "#REF!", "7", "8", "9", "#REF!"
        ]
    );
    // The array formula shows the range cell by cell.
    assert_eq!(rows[0][1..3], ["7", "abc"]);
    assert_eq!(rows[1][1..3], ["0", "0"]);
}

/// A cell holds at most 32,767 characters: `&`, `CONCAT` and `CONCATENATE`
/// give `#VALUE!` past that, as Windows Excel does.
#[test]
fn test_joining_text_past_the_cell_limit_is_a_value_error() {
    assert_evaluates(&[
        (r#"LEN(REPT("a",32766)&"b")"#, "32767"),
        (r#"LEN(REPT("a",32767)&"b")"#, "#VALUE!"),
        (
            r#"LEN(_xlfn.CONCAT(REPT("a",20000),REPT("b",12767)))"#,
            "32767",
        ),
        (
            r#"LEN(_xlfn.CONCAT(REPT("a",20000),REPT("b",20000)))"#,
            "#VALUE!",
        ),
        (
            r#"LEN(CONCATENATE(REPT("a",20000),REPT("b",20000)))"#,
            "#VALUE!",
        ),
        (
            r#"LEN(_xlfn.CONCAT(REPT("a",20000),D!F1:F3,REPT("b",12765)))"#,
            "#VALUE!",
        ),
    ]);
}

/// A range past the sheet's used area still names its blank cells: Windows
/// Excel counts them in `COUNTBLANK` and in criteria that match blanks, and
/// ranges of one shape pair up cell by cell however far each reaches into
/// data. (`D`'s used area ends at row 7.)
#[test]
fn test_ranges_past_the_used_area_count_their_blank_cells() {
    assert_evaluates(&[
        ("COUNTBLANK(D!E1:E10)", "3"),
        ("COUNTBLANK(D!F1:F10)", "7"),
        (r#"COUNTIF(D!E1:E10,"")"#, "3"),
        (r#"COUNTIF(D!F1:F10,"<>b")"#, "9"),
        (r#"COUNTIF(D!E1:E10,">0")"#, "6"),
        (r#"COUNTIFS(D!E1:E10,"",D!F1:F10,"")"#, "3"),
        (r#"COUNTIFS(D!E1:E3,">0",D!E6:E8,"<>z")"#, "3"),
        (r#"SUMIFS(D!E1:E3,D!E6:E8,"")"#, "3"),
        (r#"COUNTIFS(D!E1:E3,">0",D!E6:E9,"<>z")"#, "#VALUE!"),
        ("_xlfn.XLOOKUP(2,D!E1:E3,D!E6:E8)", "5"),
        (r#"_xlfn.XLOOKUP(3,D!E1:E3,D!E6:E8)&"""#, ""),
        ("_xlfn.XLOOKUP(2,D!E1:E3,D!E6:E9)", "#VALUE!"),
    ]);
}

/// `AVERAGEIF` and `AVERAGEIFS` divide by the matched cells whose average
/// range holds a number, as Windows Excel does: text and blanks there are
/// skipped, and none left is `#DIV/0!`.
#[test]
fn test_averageif_divides_by_the_matched_numbers_only() {
    assert_evaluates(&[
        (r#"AVERAGEIF(D!F1:F7,"<>b",D!E1:E7)"#, "23"),
        (r#"AVERAGEIFS(D!E1:E7,D!F1:F7,"<>b")"#, "23"),
        (r#"AVERAGEIF(D!F1:F3,"<>b",D!E6:E8)"#, "#DIV/0!"),
    ]);
}

/// A chain of binary operators nests one level per operator. Past the
/// modelled depth (`=A1+...+A1` with 4,000 terms) the cell keeps its cached
/// value instead of risking the stack; a shorter chain is recalculated.
#[test]
fn test_a_very_long_operator_chain_keeps_its_cached_value() {
    let chain = |terms: usize| vec!["A1"; terms].join("+");
    let data: String = column_a(&[
        &number("A1", 1.0),
        &formula("A2", &chain(200), "0", None, 0),
        &formula("A3", &chain(4000), "9", None, 0),
    ]);
    let column: Vec<String> = printed_column_a(&workbook(&[("Sheet1", &data)], ""));
    assert_eq!(column[1], "200");
    assert_eq!(column[2], "9");
}

/// `DATE`, `EDATE` and `EOMONTH` take any number from the file. A year
/// past 9999 (or below 0), or a month or day so large the date leaves
/// Excel's calendar, is `#NUM!` in Windows Excel, never an overflow.
#[test]
fn test_dates_from_huge_numbers_are_num_errors() {
    assert_evaluates(&[
        ("DATE(2000,1,1)", "36526"),
        ("DATE(10000,1,1)", "#NUM!"),
        ("DATE(10000,-11,1)", "#NUM!"),
        ("DATE(-1,1,1)", "#NUM!"),
        ("DATE(2000,1,1E+300)", "#NUM!"),
        ("DATE(2000,-1E+300,1)", "#NUM!"),
        ("DATE(2000,1E+300,-1E+300)", "#NUM!"),
        ("EDATE(1,1E+300)", "#NUM!"),
        ("EDATE(1,-1E+300)", "#NUM!"),
        ("EOMONTH(1,-1E+300)", "#NUM!"),
        ("EOMONTH(1,1E+300)", "#NUM!"),
    ]);
}

/// Excel's criteria wildcards, `*`, `?` and `~` escapes, matched in linear
/// time: a pattern of many stars against a long text that fails at its end
/// no longer backtracks exponentially.
#[test]
fn test_wildcards_match_in_linear_time() {
    use super::functions::wildcard_match;
    assert!(wildcard_match("a?c", "ABC"));
    assert!(!wildcard_match("a?c", "ac"));
    assert!(wildcard_match("a*", "a"));
    assert!(wildcard_match("*b*", "abc"));
    assert!(!wildcard_match("*b", "abc"));
    assert!(wildcard_match("~*", "*"));
    assert!(!wildcard_match("~*", "x"));
    assert!(wildcard_match("~?x", "?x"));
    assert!(!wildcard_match("~?x", "ax"));
    assert!(wildcard_match("a~", "a~"));
    assert!(wildcard_match("~~", "~"));
    assert!(wildcard_match("**", ""));
    let pattern: String = "*a".repeat(30) + "*b";
    let text: String = "a".repeat(5_000);
    assert!(!wildcard_match(&pattern, &text));
    assert!(wildcard_match(&pattern, &(text + "b")));
}

/// `SUBSTITUTE` past the cell text limit is `#VALUE!`, and the result's
/// length is known before it is built: a text of 20,000 `a`s with each
/// replaced by 1,000 characters (20 million) is refused, not built.
#[test]
fn test_substitute_past_the_cell_limit_is_a_value_error() {
    assert_evaluates(&[
        (r#"LEN(SUBSTITUTE(REPT("a",16383),"a","bb"))"#, "32766"),
        (r#"LEN(SUBSTITUTE(REPT("a",16384),"a","bb"))"#, "#VALUE!"),
        (r#"LEN(SUBSTITUTE(REPT("a",32767),"a","bb",2))"#, "#VALUE!"),
        (r#"LEN(SUBSTITUTE(REPT("a",32766),"a","bb",2))"#, "32767"),
        (
            r#"LEN(SUBSTITUTE(REPT("a",20000),"a",REPT("b",1000)))"#,
            "#VALUE!",
        ),
    ]);
    assert_eq!(
        super::more::substitute_length(20_000, 20_000, 1, 1_000),
        20_000_000
    );
}

/// The cell limit is 32,767 UTF-16 units: a character outside the BMP takes
/// two, and one that is two bytes of UTF-8 takes one. `LEN` counts characters.
#[test]
fn test_the_cell_limit_counts_utf16_units() {
    assert_evaluates(&[
        (r#"LEN(REPT("é",32767))"#, "32767"),
        (r#"LEN(REPT("😀",16383))"#, "16383"),
        (r#"LEN(REPT("😀",16384))"#, "#VALUE!"),
        (r#"LEN(REPT("😀",16383)&"ab")"#, "#VALUE!"),
        (r#"LEN(_xlfn.CONCAT(REPT("😀",16383),"ab"))"#, "#VALUE!"),
        (
            r#"LEN(_xlfn.TEXTJOIN("",TRUE,REPT("😀",16383),"ab"))"#,
            "#VALUE!",
        ),
        (r#"LEN(SUBSTITUTE(REPT("a",32766),"a","😀b",1))"#, "#VALUE!"),
    ]);
}

/// A whole sheet names 2^34 cells, more than a 32-bit `usize` holds: the
/// count is a `u64`, so a 32-bit WASM build neither wraps nor panics.
#[test]
fn test_a_whole_sheet_of_blank_cells_is_counted_in_64_bits() {
    let grid = recalc::Grid {
        rows: 1,
        columns: 1,
        values: vec![recalc::Value::Number(1.0)],
        origin: (1, 1),
        end: (16_384, 1_048_576),
    };
    assert_eq!(grid.clipped_blanks(), (1_u64 << 34) - 1);
}

/// The formulas of a workbook's conditional formats share one amount of work,
/// so a rule that reads a long range for each of many cells comes to an end.
#[test]
fn conditional_format_formulas_share_a_work_budget() {
    let data = workbook(
        &[(
            "Sheet1",
            &column_a(&[r#"<c r="A1"><v>1</v></c>"#, r#"<c r="A2"><v>1</v></c>"#]),
        )],
        "",
    );
    let book =
        umya_spreadsheet::reader::xlsx::read_reader(std::io::Cursor::new(&data), true).unwrap();
    let count =
        |rules: &RuleFormulas<'_>| rules.number("Sheet1", "COUNTIF($A$1:$A$2,A1)", (1, 1), (1, 1));
    let mut rules = RuleFormulas::new(&book, &data);
    assert_eq!(count(&rules), Some(2.0));
    assert_eq!(count(&rules), Some(2.0));
    rules.budget = rules.spent.get();
    assert_eq!(count(&rules), Some(2.0), "the last one within the budget");
    assert!(rules.exhausted());
    assert_eq!(count(&rules), None);
}
