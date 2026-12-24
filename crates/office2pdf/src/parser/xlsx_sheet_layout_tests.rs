//! How a sheet's own settings lay its grid out on paper: default row heights,
//! page breaks across, page order and sheet direction. Every expectation was
//! read off a Windows Excel export of the same synthetic sheet.

use std::io::Cursor;

use super::XlsxParser;
use crate::config::{ConvertOptions, Layout, PaperSize};
use crate::ir::{Block, Document, Page, SheetPage, TableCell};
use crate::parser::Parser;

/// A one-sheet workbook around `worksheet_xml`, the worksheet's children.
pub(super) fn sheet_xlsx(worksheet_xml: &str, defined_names: &str) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut write = |path: &str, body: &str| {
        zip.start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, body.as_bytes()).unwrap();
    };
    write(
        "[Content_Types].xml",
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
    );
    write(
        "_rels/.rels",
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
    );
    write(
        "xl/workbook.xml",
        &format!(
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets>{defined_names}</workbook>"#
        ),
    );
    write(
        "xl/_rels/workbook.xml.rels",
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#,
    );
    // Styles 1 to 6: wrapped, 20pt, left, right, thick left border, and
    // fill-aligned.
    write(
        "xl/styles.xml",
        r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><sz val="20"/><name val="Calibri"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFFF00"/></patternFill></fill></fills><borders count="2"><border/><border><left style="thick"><color rgb="FFFF0000"/></left><right/><top/><bottom/></border></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="8"><xf xfId="0"/><xf xfId="0" applyAlignment="1"><alignment wrapText="1"/></xf><xf xfId="0" fontId="1" applyFont="1"/><xf xfId="0" applyAlignment="1"><alignment horizontal="left"/></xf><xf xfId="0" applyAlignment="1"><alignment horizontal="right"/></xf><xf xfId="0" borderId="1" applyBorder="1"/><xf xfId="0" applyAlignment="1"><alignment horizontal="fill"/></xf><xf xfId="0" fillId="2" applyFill="1"/></cellXfs></styleSheet>"#,
    );
    write(
        "xl/worksheets/sheet1.xml",
        &format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{worksheet_xml}</worksheet>"#
        ),
    );
    zip.finish().unwrap().into_inner()
}

const MARGINS: &str =
    r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>"#;

fn text_cell(reference: &str, style: u32, text: &str) -> String {
    format!(r#"<c r="{reference}" s="{style}" t="inlineStr"><is><t>{text}</t></is></c>"#)
}

fn row(number: u32, cells: &str) -> String {
    format!(r#"<row r="{number}">{cells}</row>"#)
}

fn windows_letter() -> ConvertOptions {
    ConvertOptions {
        layout: Layout::Windows,
        default_paper_size: Some(PaperSize::Letter),
        ..ConvertOptions::default()
    }
}

fn sheet_pages(documents: Vec<Document>) -> Vec<SheetPage> {
    documents
        .into_iter()
        .flat_map(|document| document.pages)
        .map(|page| match page {
            Page::Sheet(page) => page,
            _ => panic!("an XLSX page is a sheet page"),
        })
        .collect()
}

/// The pages `parse` gives, after checking that `parse_streaming` in one
/// chunk gives the same grids.
fn printed_pages(data: &[u8]) -> Vec<SheetPage> {
    let options = windows_letter();
    let (document, _) = XlsxParser.parse(data, &options).unwrap();
    let pages = sheet_pages(vec![document]);
    let (chunks, _) = XlsxParser.parse_streaming(data, &options, 100_000).unwrap();
    let streamed = sheet_pages(chunks);
    assert_eq!(page_texts(&streamed), page_texts(&pages), "streamed pages");
    pages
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

fn row_texts(page: &SheetPage, row: usize) -> Vec<String> {
    page.table.rows[row].cells.iter().map(cell_text).collect()
}

fn page_texts(pages: &[SheetPage]) -> Vec<Vec<Vec<String>>> {
    pages
        .iter()
        .map(|page| {
            (0..page.table.rows.len())
                .map(|row| row_texts(page, row))
                .collect()
        })
        .collect()
}

/// Row heights of a sheet with a 20pt default: a plain row, one of four
/// wrapped lines, one in a 20pt font, one the sheet does not write, and a
/// last one carrying `last_row_attributes`.
fn default_height_rows(format: &str, last_row_attributes: &str) -> Vec<Option<f64>> {
    let rows: String = [
        row(1, &text_cell("A1", 0, "plain")),
        row(2, &text_cell("A2", 1, "one two three four five six seven")),
        row(3, &text_cell("A3", 2, "tall")),
        format!(r#"<row r="5"{last_row_attributes}><c r="A5"><v>1</v></c></row>"#),
    ]
    .concat();
    let pages = printed_pages(&sheet_xlsx(
        &format!(
            r#"<sheetFormatPr defaultRowHeight="20"{format}/><sheetData>{rows}</sheetData>{MARGINS}"#
        ),
        "",
    ));
    pages[0]
        .table
        .rows
        .iter()
        .map(|row| row.height.or(row.minimum_height))
        .collect()
}

#[test]
fn a_custom_default_row_height_sizes_every_row_while_none_stores_another() {
    const DEFAULT: Option<f64> = Some(19.32);
    for stored in ["", r#" ht="20""#, r#" ht="20" customHeight="1""#] {
        let heights = default_height_rows(r#" customHeight="1""#, stored);
        assert_eq!(heights, [DEFAULT; 5], "stored {stored:?}");
    }
}

#[test]
fn a_row_storing_another_height_makes_written_rows_fit_their_text() {
    let custom = r#" customHeight="1""#;
    let auto = default_height_rows("", "");
    for (stored, last) in [
        (r#" ht="14.5""#, auto[0]),
        (r#" ht="30" customHeight="1""#, Some(29.04)),
    ] {
        let heights = default_height_rows(custom, stored);
        assert_eq!(heights[..3], auto[..3], "written rows, stored {stored:?}");
        assert_eq!(heights[3], Some(19.32), "the unwritten row, {stored:?}");
        assert_eq!(heights[4], last, "the row storing {stored:?}");
    }
}

#[test]
fn zero_height_hides_the_rows_a_sheet_does_not_write() {
    let rows: String = [1, 2, 9]
        .map(|number| row(number, &text_cell(&format!("A{number}"), 0, "shown")))
        .concat();
    let data = sheet_xlsx(
        &format!(
            r#"<sheetFormatPr defaultRowHeight="15" zeroHeight="1"/><sheetData>{rows}</sheetData>{MARGINS}"#
        ),
        "",
    );
    let pages = printed_pages(&data);
    let shown: Vec<bool> = pages[0]
        .table
        .rows
        .iter()
        .map(|row| row.height != Some(0.0))
        .collect();
    assert_eq!(
        shown,
        [true, true, false, false, false, false, false, false, true]
    );
    let everything = ConvertOptions {
        include_hidden_rows: true,
        ..windows_letter()
    };
    let (document, _) = XlsxParser.parse(&data, &everything).unwrap();
    let pages = sheet_pages(vec![document]);
    assert!(
        pages[0]
            .table
            .rows
            .iter()
            .all(|row| row.height != Some(0.0))
    );
}

#[test]
fn a_printer_form_code_prints_on_its_size_and_an_unknown_one_on_the_application_paper() {
    let size = |code: u32| -> (f64, f64) {
        let data = sheet_xlsx(
            &format!(
                r#"<sheetData>{}</sheetData>{MARGINS}<pageSetup paperSize="{code}"/>"#,
                row(1, &text_cell("A1", 0, "paper"))
            ),
            "",
        );
        let page = &printed_pages(&data)[0];
        (page.size.width, page.size.height)
    };
    // The PDF export's page boxes, rounded to 0.12pt device units.
    for (code, expected) in [
        (55, (595.32, 841.92)),
        (62, (515.88, 728.52)),
        (119, (2016.0, 2880.0)),
        (126, (144.0, 252.0)),
        (165, (2004.12, 2834.64)),
        (174, (576.0, 720.0)),
        (75, (612.0, 792.0)),
        (118, (612.0, 792.0)),
        (185, (612.0, 792.0)),
        (1000, (612.0, 792.0)),
    ] {
        let printed = size(code);
        assert!(
            (printed.0 - expected.0).abs() < 0.01 && (printed.1 - expected.1).abs() < 0.01,
            "code {code}: {printed:?}"
        );
    }
}

/// Cells A1 to the `columns`th column of row `rows`, each holding its own
/// reference.
fn grid(rows: u32, columns: u32) -> String {
    let cells: String = (1..=rows)
        .map(|number| {
            let cells: String = (0..columns)
                .map(|column| {
                    let reference = format!("{}{number}", char::from(b'A' + column as u8));
                    text_cell(&reference, 0, &reference)
                })
                .collect();
            row(number, &cells)
        })
        .collect();
    format!("<sheetData>{cells}</sheetData>")
}

const ROW_BREAK: &str =
    r#"<rowBreaks count="1" manualBreakCount="1"><brk id="5" max="16383" man="1"/></rowBreaks>"#;
const COLUMN_BREAK: &str =
    r#"<colBreaks count="1" manualBreakCount="1"><brk id="3" max="1048575" man="1"/></colBreaks>"#;

/// First and last text of every page of a sheet, `parse` only: streaming does
/// not split at row breaks.
fn page_corners(worksheet_xml: &str, defined_names: &str) -> Vec<String> {
    let data = sheet_xlsx(worksheet_xml, defined_names);
    let (document, _) = XlsxParser.parse(&data, &windows_letter()).unwrap();
    sheet_pages(vec![document])
        .iter()
        .map(|page| {
            let texts: Vec<String> = (0..page.table.rows.len())
                .flat_map(|row| row_texts(page, row))
                .filter(|text| !text.is_empty())
                .collect();
            match (texts.first(), texts.last()) {
                (Some(first), Some(last)) => format!("{first}-{last}"),
                _ => String::new(),
            }
        })
        .collect()
}

#[test]
fn a_manual_column_break_starts_a_page() {
    let data = |setup: &str, breaks: &str| {
        sheet_xlsx(
            &format!("{}{MARGINS}{setup}{breaks}", grid(10, 8)),
            r#"<definedNames><definedName name="_xlnm.Print_Titles" localSheetId="0">S!$A:$A</definedName></definedNames>"#,
        )
    };
    let pages = printed_pages(&data("", COLUMN_BREAK));
    assert_eq!(pages.len(), 2);
    assert_eq!(row_texts(&pages[0], 0), ["A1", "B1", "C1"]);
    assert_eq!(
        row_texts(&pages[1], 0),
        ["A1", "D1", "E1", "F1", "G1", "H1"],
        "the title column repeats"
    );
    for (id, page_count) in [(8, 1), (12, 1)] {
        let breaks = COLUMN_BREAK.replace("\"3\"", &format!("\"{id}\""));
        let pages = printed_pages(&data("", &breaks));
        assert_eq!(pages.len(), page_count, "a break after column {id}");
    }
}

#[test]
fn a_sheet_fitted_in_a_direction_ignores_its_breaks_there() {
    let fitted = |wide: u32, tall: u32| {
        page_corners(
            &format!(
                r#"<sheetPr><pageSetUpPr fitToPage="1"/></sheetPr>{}{MARGINS}<pageSetup fitToWidth="{wide}" fitToHeight="{tall}"/>{ROW_BREAK}{COLUMN_BREAK}"#,
                grid(10, 8)
            ),
            "",
        )
    };
    assert_eq!(fitted(1, 1), ["A1-H10"]);
    assert_eq!(fitted(1, 0), ["A1-H5", "A6-H10"]);
    assert_eq!(fitted(0, 1), ["A1-C10", "D1-H10"]);
    assert_eq!(fitted(0, 0).len(), 4);
}

#[test]
fn pages_run_down_each_page_column_over_manual_row_breaks() {
    let sheet = |setup: &str| {
        page_corners(
            &format!("{}{MARGINS}{setup}{ROW_BREAK}{COLUMN_BREAK}", grid(10, 8)),
            "",
        )
    };
    assert_eq!(sheet(""), ["A1-C5", "A6-C10", "D1-H5", "D6-H10"]);
    assert_eq!(
        sheet(r#"<pageSetup pageOrder="overThenDown"/>"#),
        ["A1-C5", "D1-H5", "A6-C10", "D6-H10"]
    );
}

#[test]
fn over_then_down_prints_the_pages_across_first() {
    let setup = r#"<pageSetup pageOrder="overThenDown"/>"#;
    let xml = format!("{}{MARGINS}{setup}", grid(60, 12));
    assert_eq!(
        page_corners(&xml, ""),
        ["A1-I47", "J1-L47", "A48-I60", "J48-L60"]
    );
    // Titles and headings repeat on every page.
    let xml = format!(
        r#"{}<printOptions headings="1" gridLines="1"/>{MARGINS}{setup}"#,
        grid(60, 12)
    );
    let titles = r#"<definedNames><definedName name="_xlnm.Print_Titles" localSheetId="0">S!$1:$2</definedName></definedNames>"#;
    let data = sheet_xlsx(&xml, titles);
    let (document, _) = XlsxParser.parse(&data, &windows_letter()).unwrap();
    let pages = sheet_pages(vec![document]);
    assert_eq!(pages.len(), 4);
    let first_column = |page: &SheetPage| -> Vec<String> {
        (0..4).map(|row| row_texts(page, row)[0].clone()).collect()
    };
    assert_eq!(first_column(&pages[0]), ["", "1", "2", "3"]);
    assert_eq!(first_column(&pages[1]), ["", "1", "2", "3"]);
    let repeated = first_column(&pages[2]);
    assert_eq!(repeated[..3], ["", "1", "2"]);
    assert!(repeated[3].parse::<u32>().unwrap() > 40, "{repeated:?}");
    assert_eq!(repeated, first_column(&pages[3]));
}

#[test]
fn a_blank_page_prints_before_a_later_inked_one_down_the_last_page_column() {
    let sheet = |last: &str| {
        page_corners(
            &format!(
                "<sheetData>{}{}</sheetData>{MARGINS}{ROW_BREAK}",
                row(1, &text_cell("A1", 0, "x")),
                row(9, last)
            ),
            "",
        )
    };
    assert_eq!(sheet(&text_cell("L9", 0, "z")), ["x-x", "", "", "z-z"]);
    assert_eq!(sheet(&text_cell("A9", 0, "z")), ["x-x", "z-z"]);
}

#[test]
fn a_line_short_of_the_last_printed_column_ends_at_a_manual_column_break() {
    let xml = |last: &str, breaks: &str| {
        format!(
            r#"<cols><col min="1" max="8" width="20" customWidth="1"/></cols><sheetData>{}{}</sheetData>{MARGINS}{breaks}"#,
            row(1, &text_cell("C1", 0, &"a long line ".repeat(8))),
            row(2, &text_cell(last, 0, "z")),
        )
    };
    let continued = |last: &str, breaks: &str| -> bool {
        printed_pages(&sheet_xlsx(&xml(last, breaks), ""))[1..]
            .iter()
            .any(|page| row_texts(page, 0).iter().any(|text| !text.is_empty()))
    };
    assert!(continued("E2", ""), "it goes on past an automatic break");
    assert!(!continued("H2", ""), "no value where the line runs");
    assert!(!continued("H2", COLUMN_BREAK));
    assert!(continued("D2", COLUMN_BREAK), "it reaches the last column");
}

/// A line runs off its page where nothing stops it before the page's edge, and
/// not where a cell on the next page does: Windows Excel cuts the first past
/// the edge and the second inside its cell.
#[test]
fn a_line_runs_off_the_page_only_where_no_cell_stops_it() {
    // Twenty-character columns, four to a page: D is the first page's last.
    let runs_off = |next: &str| -> bool {
        let xml = format!(
            r#"<cols><col min="1" max="8" width="20" customWidth="1"/></cols><sheetData>{}</sheetData>{MARGINS}"#,
            row(
                1,
                &format!("{}{next}", text_cell("D1", 0, &"a long line ".repeat(4)))
            ),
        );
        let pages = printed_pages(&sheet_xlsx(&xml, ""));
        pages[0].table.rows[0]
            .cells
            .iter()
            .any(|cell| cell.spill_runs_off_page)
    };
    assert!(runs_off(""));
    assert!(runs_off(&text_cell("F1", 0, "z")));
    assert!(!runs_off(&text_cell("E1", 0, "z")));
}

/// Windows Excel draws a line that crosses into the next page again there only
/// where it reaches the first column with a value on that page, or the page's
/// last column past the used range. Its own export of each sheet decides
/// these cases.
#[test]
fn a_line_goes_on_only_to_a_column_with_a_value_on_the_page() {
    // Twenty-character columns, four to a page. Row 1's line ends in column E
    // and row 2's in column G.
    let continued_beside = |more: &str, merge: &str| -> Vec<(usize, usize)> {
        let long = |repeats: usize| "a long line ".repeat(repeats);
        let xml = format!(
            r#"<cols><col min="1" max="16" width="20" customWidth="1"/></cols><sheetData>{}{}{more}</sheetData>{merge}{MARGINS}"#,
            row(1, &text_cell("A1", 0, &long(10))),
            row(2, &text_cell("A2", 0, &long(14))),
        );
        printed_pages(&sheet_xlsx(&xml, ""))
            .iter()
            .enumerate()
            .skip(1)
            .flat_map(|(index, page)| {
                (0..2)
                    .filter(|row| row_texts(page, *row).iter().any(|text| !text.is_empty()))
                    .map(move |row| (index + 1, row + 1))
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let continued = |more: &str| continued_beside(more, "");
    let far = |cells: &str| row(9, &format!("{cells}{}", text_cell("L9", 0, "z")));
    assert_eq!(continued(""), [(2, 2)], "past the used range");
    assert_eq!(continued(&far("")), [], "a page without a value");
    assert_eq!(continued(&far(&text_cell("F9", 0, "z"))), [(2, 2)]);
    assert_eq!(continued(&far(&text_cell("E9", 0, "z"))), [(2, 1), (2, 2)]);
    assert_eq!(
        continued(&far(r#"<c r="E9" t="str"><f>""</f><v></v></c>"#)),
        [(2, 1), (2, 2)],
        "an empty string is a value"
    );
    assert_eq!(
        continued(&far(r#"<c r="E9" s="1"/>"#)),
        [],
        "a style is not"
    );
    let lower_page = format!(
        "{}{}",
        row(9, &text_cell("L9", 0, "z")),
        row(70, &text_cell("E70", 0, "z"))
    );
    assert_eq!(continued(&lower_page), [], "a value on the page below");
    let last_used = row(9, &text_cell("H9", 0, "z"));
    assert_eq!(continued(&last_used), [], "neither line reaches H");
    // A row's own fill runs on over the columns past the used range.
    let filled_row = r#"<row r="9" s="7" customFormat="1"><c r="A9"><v>1</v></c></row>"#;
    assert_eq!(
        continued(filled_row),
        [(2, 2)],
        "a filled row uses no column"
    );
    let filled_cell = r#"<row r="9"><c r="L9" s="7"/></row>"#;
    assert_eq!(continued(filled_cell), [], "a filled cell uses its own");
    let merge = r#"<mergeCells count="1"><mergeCell ref="C9:F9"/></mergeCells>"#;
    assert_eq!(
        continued_beside(&far(&text_cell("C9", 0, "z")), merge),
        [(2, 1), (2, 2)],
        "a merged value stands in every column it covers"
    );
    assert_eq!(
        continued_beside(&far(""), merge),
        [],
        "an empty merge does not"
    );
}

/// Windows Excel takes every cell of a table for one holding a value, whatever
/// the table's style: a line goes on to a page where only empty table cells
/// stand, on the pages the table reaches.
#[test]
fn a_line_goes_on_to_the_empty_cells_of_a_table() {
    let continues_beside_table = |range: &str| -> bool {
        let xml = format!(
            r#"<cols><col min="1" max="16" width="20" customWidth="1"/></cols><sheetData>{}{}</sheetData>{MARGINS}<tableParts count="1"><tablePart xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId1"/></tableParts>"#,
            row(1, &text_cell("A1", 0, &"a long line ".repeat(10))),
            row(9, &text_cell("L9", 0, "z")),
        );
        let mut zip = zip::ZipWriter::new_append(Cursor::new(sheet_xlsx(&xml, ""))).unwrap();
        for (path, body) in [
            (
                "xl/worksheets/_rels/sheet1.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table1.xml"/></Relationships>"#.to_string(),
            ),
            (
                "xl/tables/table1.xml",
                format!(
                    r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="T" displayName="T" ref="{range}" headerRowCount="0" totalsRowShown="0"><tableColumns count="2"><tableColumn id="1" name="C1"/><tableColumn id="2" name="C2"/></tableColumns></table>"#
                ),
            ),
        ] {
            zip.start_file(path, zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut zip, body.as_bytes()).unwrap();
        }
        let data: Vec<u8> = zip.finish().unwrap().into_inner();
        printed_pages(&data)
            .get(1)
            .is_some_and(|page| row_texts(page, 0).iter().any(|text| !text.is_empty()))
    };
    assert!(continues_beside_table("E9:F12"));
    assert!(
        !continues_beside_table("E90:F92"),
        "a table on the page below"
    );
}

/// The used range is the sheet's, not that of the rows between two manual row
/// breaks: a page that values of a later part reach past is no page past the
/// used range.
#[test]
fn a_line_ends_by_the_used_range_of_the_whole_sheet() {
    let continues_above = |below: &str| -> bool {
        let xml = format!(
            r#"<cols><col min="1" max="16" width="20" customWidth="1"/></cols><sheetData>{}{}</sheetData>{MARGINS}<rowBreaks count="1" manualBreakCount="1"><brk id="5" max="16383" man="1"/></rowBreaks>"#,
            row(1, &text_cell("A1", 0, &"a long line ".repeat(14))),
            row(9, below),
        );
        // Only `parse` keeps to manual row breaks.
        let (document, _) = XlsxParser
            .parse(&sheet_xlsx(&xml, ""), &windows_letter())
            .unwrap();
        sheet_pages(vec![document])
            .iter()
            .filter(|page| {
                row_texts(page, 0)
                    .iter()
                    .any(|text| text.contains("a long line"))
            })
            .count()
            > 1
    };
    assert!(continues_above(&text_cell("A9", 0, "z")));
    assert!(!continues_above(&text_cell("L9", 0, "z")));
}

/// Windows Excel repeats a fill-aligned text up to the cell's right edge, not
/// to the inset from it.
#[test]
fn a_fill_aligned_text_repeats_up_to_the_cells_right_edge() {
    for (width, text, copies) in [
        ("8.43", "12", 4),
        ("8.43", "ab", 4),
        ("9.5", "=", 9),
        ("14", "Wa", 5),
        ("20", "abc", 7),
        ("20", "abcd", 5),
    ] {
        let xml = format!(
            r#"<cols><col min="1" max="1" width="{width}" customWidth="1"/></cols><sheetData>{}</sheetData>{MARGINS}"#,
            row(1, &text_cell("A1", 6, text)),
        );
        let pages = printed_pages(&sheet_xlsx(&xml, ""));
        assert_eq!(
            row_texts(&pages[0], 0)[0],
            text.repeat(copies),
            "`{text}` across {width} characters"
        );
    }
}

const RIGHT_TO_LEFT: &str =
    r#"<sheetViews><sheetView rightToLeft="1" workbookViewId="0"/></sheetViews>"#;

#[test]
fn a_right_to_left_sheet_prints_the_mirror_image_of_its_pages() {
    let xml = format!("{RIGHT_TO_LEFT}{}{MARGINS}", grid(60, 12));
    let pages = printed_pages(&sheet_xlsx(&xml, ""));
    assert_eq!(pages.len(), 2, "the rows flow down each page-column");
    assert_eq!(
        row_texts(&pages[0], 0),
        ["I1", "H1", "G1", "F1", "E1", "D1", "C1", "B1", "A1"]
    );
    assert_eq!(row_texts(&pages[1], 0), ["L1", "K1", "J1"]);
    assert!(pages.iter().all(|page| page.table.right_to_left));
}

#[test]
fn a_right_to_left_sheet_repeats_its_titles_and_headings_on_the_right() {
    let xml = format!(
        r#"{RIGHT_TO_LEFT}{}<printOptions headings="1"/>{MARGINS}"#,
        grid(3, 12)
    );
    let titles = r#"<definedNames><definedName name="_xlnm.Print_Titles" localSheetId="0">S!$A:$A</definedName></definedNames>"#;
    let pages = printed_pages(&sheet_xlsx(&xml, titles));
    let last = pages.last().unwrap();
    let texts = row_texts(last, 1);
    assert_eq!(texts[texts.len() - 2..], ["A1", "1"], "{texts:?}");
    assert_eq!(texts[0], "L1");
}

#[test]
fn a_mirrored_merge_keeps_its_place_and_borders_change_sides() {
    let xml = format!(
        r#"{RIGHT_TO_LEFT}<sheetData>{}{}{}</sheetData><mergeCells count="1"><mergeCell ref="B1:C2"/></mergeCells>{MARGINS}"#,
        row(
            1,
            &[
                text_cell("A1", 5, "a"),
                text_cell("B1", 0, "m"),
                text_cell("D1", 0, "d")
            ]
            .concat()
        ),
        row(
            2,
            &[text_cell("A2", 0, "a2"), text_cell("D2", 0, "d2")].concat()
        ),
        row(3, &text_cell("A3", 0, "a3")),
    );
    let page = &printed_pages(&sheet_xlsx(&xml, ""))[0];
    assert_eq!(row_texts(page, 0), ["d", "m", "a"]);
    assert_eq!(row_texts(page, 1), ["d2", "a2"], "the merge covers B2:C2");
    assert_eq!(row_texts(page, 2), ["", "", "", "a3"]);
    let border = page.table.rows[0].cells[2].border.as_ref().unwrap();
    assert!(
        border.right.is_some() && border.left.is_none(),
        "the left border is on the side of the earlier columns"
    );
}

#[test]
fn a_right_to_left_sheet_spills_text_over_the_columns_it_prints_across() {
    let long = "one two three four five six";
    let page = |cells: String| {
        let xml = format!(
            "{RIGHT_TO_LEFT}<sheetData>{}{}</sheetData>{MARGINS}",
            row(1, &cells),
            row(2, &text_cell("F2", 0, "end"))
        );
        printed_pages(&sheet_xlsx(&xml, "")).remove(0)
    };
    // A left-aligned line runs right, over the earlier columns C to A.
    let left = page(text_cell("D1", 0, long));
    let widths = &left.table.column_widths;
    let own: f64 = widths[2];
    let earlier: f64 = widths[3..].iter().sum();
    let spill = left.table.rows[0].cells[2].spill_width.unwrap();
    assert!(
        spill > own && spill <= own + earlier + 0.01,
        "{spill} of {own} and {earlier}"
    );
    // One with B occupied stops at C.
    let blocked = page([text_cell("B1", 0, "b"), text_cell("D1", 0, long)].concat());
    let spill = blocked.table.rows[0].cells[2].spill_width.unwrap();
    assert!((spill - own - widths[3]).abs() < 0.01, "{spill}");
}

#[test]
fn a_line_goes_on_leftwards_past_a_right_to_left_page() {
    let xml = format!(
        "{RIGHT_TO_LEFT}<sheetData>{}{}</sheetData>{MARGINS}",
        row(1, &text_cell("H1", 4, &"a long line ".repeat(5))),
        row(2, &text_cell("L2", 0, "end"))
    );
    let pages = printed_pages(&sheet_xlsx(&xml, ""));
    let next = pages[1].table.rows[0].cells.last().unwrap();
    assert_eq!(cell_text(next), "a long line ".repeat(5));
    let window = next.merge_window.expect("the rest of the line");
    let reach: f64 = next.spill_width.unwrap();
    assert_eq!(window.offset_pt, 0.0);
    assert!(window.width_pt > reach, "part of it printed on page 1");
    assert!(next.spill_reach_left_pt.unwrap() > 0.0);
}

#[test]
fn data_bars_grow_from_the_right_on_a_right_to_left_sheet() {
    let bar = |view: &str| {
        let xml = format!(
            r##"{view}<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="A2"><v>4</v></c></row></sheetData><conditionalFormatting sqref="A1:A2"><cfRule type="dataBar" priority="1"><dataBar><cfvo type="min"/><cfvo type="max"/><color rgb="FF638EC6"/></dataBar></cfRule></conditionalFormatting>{MARGINS}"##
        );
        let pages = printed_pages(&sheet_xlsx(&xml, ""));
        let bar = pages[0].table.rows[0].cells[0].data_bar.clone().unwrap();
        (bar.start_pct, bar.fill_pct, bar.leftwards)
    };
    assert_eq!(bar(""), (0.0, 10.0, false));
    assert_eq!(bar(RIGHT_TO_LEFT), (90.0, 10.0, true));
}

#[test]
fn a_line_ending_at_a_manual_break_still_prints_the_blank_page_past_it() {
    let xml = |lower: &str| {
        format!(
            r#"<sheetData>{}{}</sheetData>{MARGINS}<rowBreaks count="1" manualBreakCount="1"><brk id="3" max="16383" man="1"/></rowBreaks>{COLUMN_BREAK}"#,
            row(1, &text_cell("A1", 0, &"a long line ".repeat(9))),
            row(5, &text_cell("A5", 0, lower)),
        )
    };
    let pages = |lower: &str| page_corners(&xml(lower), "").len();
    assert_eq!(pages("short"), 3);
    assert_eq!(pages(&"a long line ".repeat(4)), 4);
}

#[test]
fn heading_tracks_follow_the_normal_font_and_the_last_row_number() {
    let tracks = |rows: &str, format: &str| -> (f64, Option<f64>) {
        let xml = format!(
            r#"{format}<sheetData>{rows}</sheetData><printOptions headings="1"/>{MARGINS}"#
        );
        let pages = printed_pages(&sheet_xlsx(&xml, ""));
        let table = &pages[0].table;
        assert!(
            pages
                .iter()
                .all(|page| page.table.column_widths[0] == table.column_widths[0]),
            "every page has the same gutter"
        );
        (table.column_widths[0], table.rows[0].height)
    };
    let first = row(1, &text_cell("A1", 0, "a"));
    let (three_digits, strip) = tracks(&first, "");
    assert!((three_digits - 20.76).abs() < 0.01, "{three_digits}");
    let to_1100 = format!("{first}{}", row(1100, &text_cell("A1100", 0, "z")));
    let (four_digits, _) = tracks(&to_1100, "");
    assert!((four_digits - three_digits - 5.64).abs() < 0.01);
    let tall = r#"<sheetFormatPr defaultRowHeight="30" customHeight="1"/>"#;
    assert_eq!(
        tracks(&first, tall).1,
        strip,
        "a set default does not count"
    );
    assert!((strip.unwrap() - 14.52).abs() < 0.05, "{strip:?}");
}

#[test]
fn a_column_wider_than_the_page_prints_as_wide_as_the_page() {
    let sheet = |print: &str| {
        format!(
            r#"<cols><col min="1" max="1" width="20" customWidth="1"/><col min="2" max="2" width="136" customWidth="1"/></cols><sheetData>{}</sheetData>{print}{MARGINS}"#,
            row(
                1,
                &format!(
                    "{}{}{}",
                    text_cell("A1", 0, "a"),
                    text_cell("B1", 0, "b"),
                    text_cell("C1", 0, "c")
                )
            )
        )
    };
    let widths = |xml: &str| -> Vec<Vec<f64>> {
        printed_pages(&sheet_xlsx(xml, ""))
            .iter()
            .map(|page| page.table.column_widths.clone())
            .collect()
    };
    let pages = widths(&sheet(""));
    assert_eq!(pages.len(), 3, "each column has a page of its own");
    let page = &printed_pages(&sheet_xlsx(&sheet(""), ""))[1];
    let printable: f64 = page.size.width - page.margins.left - page.margins.right;
    assert!((pages[1][0] - printable).abs() < 0.01);

    let headed = widths(&sheet(r#"<printOptions headings="1"/>"#));
    let across: f64 = headed[1].iter().sum();
    assert!(
        (across - printable).abs() < 0.01,
        "the headings' gutter comes off the column: {across}"
    );
}

#[test]
fn a_long_line_in_a_page_wide_column_runs_on_to_the_next_page() {
    let line = "word ".repeat(26);
    let xml = |next: &str| {
        format!(
            r#"<cols><col min="1" max="1" width="136" customWidth="1"/></cols><sheetData>{}</sheetData>{MARGINS}"#,
            row(1, &format!("{}{next}", text_cell("A1", 0, &line)))
        )
    };
    let pages = printed_pages(&sheet_xlsx(&xml(""), ""));
    assert_eq!(pages.len(), 2, "the line's tail prints on a second page");
    let blocked = printed_pages(&sheet_xlsx(&xml(&text_cell("B1", 0, "next")), ""));
    assert_eq!(blocked.len(), 2);
    assert_eq!(
        row_texts(&blocked[1], 0),
        ["next"],
        "a filled cell ends the line at its column"
    );
}

#[test]
fn a_row_wrapped_in_a_page_wide_column_keeps_the_height_of_its_own_width() {
    let line = "word ".repeat(70);
    let xml = format!(
        r#"<cols><col min="1" max="1" width="136" customWidth="1"/></cols><sheetData>{}{}</sheetData>{MARGINS}"#,
        row(1, &text_cell("A1", 1, &line)),
        row(2, &text_cell("A2", 0, "one line"))
    );
    let wrap = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment wrapText="1"/></xf>"#;
    let rows = &printed_pages(&sheet_xlsx(&xml, wrap))[0].table.rows;
    let lines = rows[0].height.expect("a set height") / rows[1].height.expect("a set height");
    assert!(
        (lines - 3.0).abs() < 0.05,
        "{lines} lines, as Excel's own export"
    );
}

/// Column A filled down to row 120 (three pages), and one cell on a second
/// page-column at `E{inked_row}`.
fn two_page_columns(inked_row: u32, after: &str) -> String {
    let rows: String = (1..=120)
        .map(|index| {
            let mut cells = text_cell(&format!("A{index}"), 0, "a");
            if index == inked_row {
                cells.push_str(&text_cell(&format!("E{index}"), 0, "e"));
            }
            row(index, &cells)
        })
        .collect();
    format!(
        r#"<cols><col min="1" max="5" width="24" customWidth="1"/></cols><sheetData>{rows}</sheetData>{after}"#
    )
}

const HEADINGS: &str = r#"<printOptions headings="1"/>"#;

#[test]
fn headings_and_gridlines_run_on_to_the_foot_of_the_last_page() {
    let row_count = |print: &str| {
        let xml = two_page_columns(3, &format!("{print}{MARGINS}"));
        let pages = printed_pages(&sheet_xlsx(&xml, ""));
        pages.last().unwrap().table.rows.len()
    };
    assert_eq!(row_count(""), 3, "nothing prints below the last ink");
    // The strip of letters and 46 rows, or 47 rows, fill the page.
    assert_eq!(row_count(HEADINGS), 47);
    assert_eq!(row_count(r#"<printOptions gridLines="1"/>"#), 47);
}

#[test]
fn heading_letters_alone_print_no_page_after_a_manual_row_break() {
    let breaks = r#"<rowBreaks count="1" manualBreakCount="1"><brk id="10" max="16383" man="1"/></rowBreaks>"#;
    let xml = two_page_columns(3, &format!("{HEADINGS}{MARGINS}{breaks}"));
    let options = windows_letter();
    let (document, _) = XlsxParser.parse(&sheet_xlsx(&xml, ""), &options).unwrap();
    let pages = sheet_pages(vec![document]);
    // Two parts of column A, then the second page-column of the first part.
    assert_eq!(pages.len(), 3);
    assert_eq!(pages[2].table.rows.len(), 11);
}

#[test]
fn over_then_down_drops_blank_pages_from_the_last_page_row_only() {
    let setup = r#"<pageSetup paperSize="1" pageOrder="overThenDown"/>"#;
    let xml = two_page_columns(3, &format!("{MARGINS}{setup}"));
    let pages = printed_pages(&sheet_xlsx(&xml, ""));
    let blank: Vec<bool> = pages
        .iter()
        .map(|page| (0..page.table.rows.len()).all(|row| row_texts(page, row).concat().is_empty()))
        .collect();
    assert_eq!(blank, [false, false, false, true, false]);
}

#[test]
fn every_page_of_a_print_area_prints() {
    let area = |reference: &str| {
        format!(
            r#"<definedNames><definedName name="_xlnm.Print_Area" localSheetId="0">S!{reference}</definedName></definedNames>"#
        )
    };
    let xml = two_page_columns(3, MARGINS);
    let row_count = |names: &str| -> usize {
        let pages = printed_pages(&sheet_xlsx(&xml, names));
        pages.last().unwrap().table.rows.len()
    };
    assert_eq!(row_count(""), 3);
    assert_eq!(row_count(&area("$A$1:$E$120")), 120);
    assert_eq!(row_count(&area("$A:$E")), 120);
}
