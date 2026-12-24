#![cfg(not(target_arch = "wasm32"))]
//! The range of cells Windows Excel prints on a sheet with no print area, and
//! the pages it ends on.
//!
//! Every page count is Windows Excel's (Microsoft 365) export of the same
//! workbook: letter portrait at 0.75in by 0.7in margins, columns 24
//! characters wide, of which three fit a page.

use std::io::{Cursor, Write};

use office2pdf::config::{ConvertOptions, Format, Layout};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

const COLUMNS: &str = r#"<col min="1" max="12" width="24" customWidth="1"/>"#;

/// Three columns of text in row 1.
const THREE_CELLS: &str = r#"<c r="A1" t="inlineStr"><is><t>a</t></is></c><c r="B1" t="inlineStr"><is><t>b</t></is></c><c r="C1" t="inlineStr"><is><t>c</t></is></c>"#;

/// A one-sheet workbook of Calibri 11 whose style 1 is a yellow fill and
/// style 2 a text number format alone. Styles 3 to 5 name a fill of no
/// pattern, a border of no lines, and that fill with `applyFill` off. `after`
/// follows the sheet data.
fn workbook(columns: &str, rows: &str, after: &str) -> Vec<u8> {
    workbook_with_names(columns, rows, after, "")
}

/// [`workbook`] with the workbook's `<definedName>` elements.
fn workbook_with_names(columns: &str, rows: &str, after: &str, names: &str) -> Vec<u8> {
    let sheet = format!(
        r#"<worksheet xmlns="{MAIN}"><cols>{columns}</cols><sheetData>{rows}</sheetData>{after}<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"/></worksheet>"#
    );
    let styles = format!(
        r#"<styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="4"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFFF00"/></patternFill></fill><fill><patternFill patternType="none"/></fill></fills><borders count="2"><border/><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="6"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="2" borderId="0" xfId="0" applyFill="1"/><xf numFmtId="49" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="0" fontId="0" fillId="3" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="1" xfId="0"/><xf numFmtId="0" fontId="0" fillId="3" borderId="0" xfId="0" applyFill="0"/></cellXfs></styleSheet>"#
    );
    let names = if names.is_empty() {
        String::new()
    } else {
        format!("<definedNames>{names}</definedNames>")
    };
    let parts: [(&str, String); 6] = [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#.to_string(),
        ),
        (
            "_rels/.rels",
            format!(
                r#"<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                r#"<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets>{names}</workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"<Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/styles" Target="styles.xml"/></Relationships>"#
            ),
        ),
        ("xl/worksheets/sheet1.xml", sheet),
        ("xl/styles.xml", styles),
    ];
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The pages the workbook prints on, read whole and in chunks.
fn page_count(xlsx: &[u8]) -> u32 {
    let pages = |streaming: bool| {
        let options = ConvertOptions {
            layout: Layout::Windows,
            max_page_columns: None,
            streaming,
            ..ConvertOptions::default()
        };
        office2pdf::convert_bytes(xlsx, Format::Xlsx, &options)
            .expect("the workbook should convert")
            .metrics
            .expect("a conversion reports its metrics")
            .page_count
    };
    let whole: u32 = pages(false);
    assert_eq!(whole, pages(true), "streaming prints the same pages");
    whole
}

/// A text cell counts however empty, a formula's empty result included; a
/// cell that carries only a number format does not.
#[test]
fn an_empty_text_past_the_page_prints_a_blank_page() {
    for (cell, below, expected) in [
        (r#"<c r="D1" t="inlineStr"><is><t></t></is></c>"#, "", 2),
        (r#"<c r="D1" t="str"><f>""</f><v></v></c>"#, "", 2),
        (r#"<c r="D1" s="2"/>"#, "", 1),
        (
            "",
            r#"<row r="60"><c r="A60" t="inlineStr"><is><t></t></is></c></row>"#,
            2,
        ),
    ] {
        let rows = format!(r#"<row r="1">{THREE_CELLS}{cell}</row>{below}"#);
        assert_eq!(
            page_count(&workbook(COLUMNS, &rows, "")),
            expected,
            "{rows}"
        );
    }
}

/// The fill of a row's own style prints pages out to the last column that any
/// row of the same 16 holds a cell or spans, and no further.
#[test]
fn a_filled_row_style_prints_as_far_as_its_block_of_rows() {
    let filled = r#"s="1" customFormat="1""#;
    for (rows, expected) in [
        (
            format!(r#"<row r="1" spans="1:8" {filled}>{THREE_CELLS}</row>"#),
            3,
        ),
        (format!(r#"<row r="1" {filled}>{THREE_CELLS}</row>"#), 1),
        (
            format!(r#"<row r="1" {filled}>{THREE_CELLS}</row><row r="7"><c r="H7" s="2"/></row>"#),
            3,
        ),
        (
            format!(
                r#"<row r="1" spans="1:3" {filled}>{THREE_CELLS}</row><row r="17"><c r="H17" s="2"/></row>"#
            ),
            1,
        ),
        (
            format!(
                r#"<row r="1">{THREE_CELLS}</row><row r="7" spans="1:8"><c r="H7" s="2"/></row>"#
            ),
            1,
        ),
        // Down the sheet: rows 5 and 6 share row 1's block, 20 and 21 do not.
        (
            format!(
                r#"<row r="1">{THREE_CELLS}</row><row r="5" ht="400" customHeight="1" {filled}/><row r="6" ht="400" customHeight="1" {filled}/>"#
            ),
            2,
        ),
        (
            format!(
                r#"<row r="1">{THREE_CELLS}</row><row r="20" ht="400" customHeight="1" {filled}/><row r="21" ht="400" customHeight="1" {filled}/>"#
            ),
            1,
        ),
    ] {
        assert_eq!(
            page_count(&workbook(COLUMNS, &rows, "")),
            expected,
            "{rows}"
        );
    }
}

/// A row's own style stands only where the row holds no cell of its own, so
/// its fill prints out to the last such column.
#[test]
fn a_filled_row_style_stops_at_the_rows_own_cells() {
    for (cells, expected) in [("DEFGH", 1), ("GH", 2), ("EFGH", 2), ("DEFG", 3)] {
        let cells: String = cells
            .chars()
            .map(|column| format!(r#"<c r="{column}1"/>"#))
            .collect();
        let rows =
            format!(r#"<row r="1" spans="1:8" s="1" customFormat="1">{THREE_CELLS}{cells}</row>"#);
        assert_eq!(
            page_count(&workbook(COLUMNS, &rows, "")),
            expected,
            "{rows}"
        );
    }
}

/// The last page-column ends at its last page that counts: rows filled only
/// by a style whose block stops short of it print no page of it.
#[test]
fn a_row_style_fill_past_its_block_adds_no_last_page() {
    let filled = r#"spans="1:3" ht="400" customHeight="1" s="1" customFormat="1""#;
    let rows = format!(
        r#"<row r="1">{THREE_CELLS}<c r="D1"><v>1</v></c><c r="E1"><v>1</v></c></row><row r="20" {filled}/><row r="21" {filled}/>"#
    );
    assert_eq!(page_count(&workbook(COLUMNS, &rows, "")), 3);
}

/// What stands in hidden rows and columns prints nothing, and widens or
/// lengthens nothing.
#[test]
fn hidden_rows_and_columns_do_not_extend_the_printed_range() {
    let first = format!(r#"<row r="1">{THREE_CELLS}</row>"#);
    let hidden_column = r#"<col min="1" max="9" width="24" customWidth="1"/><col min="10" max="10" width="24" hidden="1" customWidth="1"/>"#;
    for (columns, rows, after, expected) in [
        (
            COLUMNS,
            r#"<row r="5" hidden="1"><c r="H5"><v>1</v></c></row>"#,
            "",
            1,
        ),
        (
            COLUMNS,
            r#"<row r="120" hidden="1"><c r="A120"><v>1</v></c></row>"#,
            "",
            1,
        ),
        (
            COLUMNS,
            r#"<row r="60" hidden="1"><c r="A60"><v>1</v></c></row><row r="61"><c r="A61"><v>1</v></c></row>"#,
            "",
            2,
        ),
        (
            hidden_column,
            r#"<row r="60"><c r="J60"><v>1</v></c></row>"#,
            "",
            1,
        ),
        (
            COLUMNS,
            r#"<row r="5" hidden="1"><c r="A5"><v>1</v></c></row>"#,
            r#"<mergeCells><mergeCell ref="G5:H5"/></mergeCells>"#,
            1,
        ),
    ] {
        assert_eq!(
            page_count(&workbook(columns, &format!("{first}{rows}"), after)),
            expected,
            "{rows}"
        );
    }
}

/// With no print titles the last page-column ends at its last inked page.
/// With any, rows or columns, it prints on every page-row, whether or not the
/// titles reach it.
#[test]
fn print_titles_keep_the_last_page_column_on_every_page_row() {
    let mut rows = format!(r#"<row r="1">{THREE_CELLS}<c r="D1"><v>1</v></c></row>"#);
    for row in 2..=120 {
        rows += &format!(r#"<row r="{row}"><c r="A{row}"><v>{row}</v></c></row>"#);
    }
    let titles = |range: &str| {
        format!(
            r#"<definedName name="_xlnm.Print_Titles" localSheetId="0">Sheet1!{range}</definedName>"#
        )
    };
    for (names, expected) in [
        (String::new(), 4),
        (titles("$5:$5"), 6),
        (titles("$A:$A"), 6),
    ] {
        assert_eq!(
            page_count(&workbook_with_names(COLUMNS, &rows, "", &names)),
            expected,
            "{names}"
        );
    }
}

/// A fill or border of its own makes an empty cell or row count, though the
/// fill is no fill and the border has no line.
#[test]
fn a_style_that_names_a_fill_or_border_counts_though_it_paints_nothing() {
    let first = format!(r#"<row r="1">{THREE_CELLS}</row>"#);
    let row_style = |style: u32| {
        format!(r#"<row r="1" spans="1:8" s="{style}" customFormat="1">{THREE_CELLS}</row>"#)
    };
    let cell = |style: u32| format!(r#"{first}<row r="60"><c r="A60" s="{style}"/></row>"#);
    for (rows, expected) in [
        (cell(2), 1),
        (cell(3), 2),
        (cell(4), 2),
        (cell(5), 2),
        (cell(3).replace("/></row>", "></c></row>"), 2),
        (cell(3).replace(r#"r="60""#, r#"r="60" hidden="1""#), 1),
        (row_style(2), 1),
        (row_style(3), 3),
        (row_style(4), 3),
    ] {
        assert_eq!(
            page_count(&workbook(COLUMNS, &rows, "")),
            expected,
            "{rows}"
        );
    }
}
