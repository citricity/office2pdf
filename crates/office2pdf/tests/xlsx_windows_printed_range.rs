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
/// style 2 a text number format alone. `after` follows the sheet data.
fn workbook(columns: &str, rows: &str, after: &str) -> Vec<u8> {
    workbook_with_names(columns, rows, after, "")
}

/// [`workbook`] with the workbook's `<definedName>` elements.
fn workbook_with_names(columns: &str, rows: &str, after: &str, names: &str) -> Vec<u8> {
    let sheet = format!(
        r#"<worksheet xmlns="{MAIN}"><cols>{columns}</cols><sheetData>{rows}</sheetData>{after}<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"/></worksheet>"#
    );
    let styles = format!(
        r#"<styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFFF00"/></patternFill></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="2" borderId="0" xfId="0" applyFill="1"/><xf numFmtId="49" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs></styleSheet>"#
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
