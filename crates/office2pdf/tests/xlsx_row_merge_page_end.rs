#![cfg(not(target_arch = "wasm32"))]
//! A cell merged down rows that crosses the end of a page is cut there, as
//! Excel cuts it: the page breaks between the same two rows it would without
//! the merge, and the merge's text prints where the whole merge puts it.
//!
//! office2pdf kept such a merge whole, so it moved to the next page with every
//! row it covers and left the first page short.

use std::io::{Cursor, Write};

use office2pdf::config::{ConvertOptions, Format, Layout};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// `Wrapaa`, `Wrapab`, ...: a line each, fewer than the merge holds.
fn words() -> Vec<String> {
    (0..14u8)
        .map(|index| {
            format!(
                "Wrap{}{}",
                char::from(b'a' + index / 26),
                char::from(b'a' + index % 26)
            )
        })
        .collect()
}

/// Sixty 20pt rows on Letter paper, 35 to a page. Rows 30 to 44 are merged in
/// columns B to E, so each merge crosses the end of page 1:
/// B's text sits at the merge's top, C's at its middle, D's at its foot, and
/// E holds `words()`, one a line, from its top on into page 2. `row_breaks` ends the
/// worksheet.
fn workbook(row_breaks: &str) -> Vec<u8> {
    let xf = |vertical: &str, wrap: u8| {
        format!(
            r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment vertical="{vertical}" wrapText="{wrap}"/></xf>"#
        )
    };
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="4">{}{}{}{}</cellXfs></styleSheet>"#,
        xf("top", 0),
        xf("center", 0),
        xf("bottom", 0),
        xf("top", 1),
    );
    let text = |reference: &str, style: u8, value: &str| {
        format!(
            r#"<c r="{reference}" s="{style}" t="inlineStr"><is><t xml:space="preserve">{value}</t></is></c>"#
        )
    };
    let rows: String = (1..=60)
        .map(|row| {
            let mut cells: String = text(&format!("A{row}"), 0, &format!("Row{row:02}"));
            if row == 30 {
                cells += &text("B30", 0, "Topmost");
                cells += &text("C30", 1, "Middle");
                cells += &text("D30", 2, "Lowest");
                cells += &text("E30", 3, &words().join("\n"));
            }
            format!(r#"<row r="{row}" ht="20" customHeight="1">{cells}</row>"#)
        })
        .collect();
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}" xmlns:r="{REL}"><sheetData>{rows}</sheetData><mergeCells count="4"><mergeCell ref="B30:B44"/><mergeCell ref="C30:C44"/><mergeCell ref="D30:D44"/><mergeCell ref="E30:E44"/></mergeCells><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"/>{row_breaks}</worksheet>"#
    );
    let parts: [(&str, String); 6] = [
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#.to_string(),
        ),
        (
            "_rels/.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/styles" Target="styles.xml"/></Relationships>"#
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

fn pages(data: &[u8]) -> Vec<String> {
    let options = ConvertOptions {
        layout: Layout::Windows,
        ..ConvertOptions::default()
    };
    let result = office2pdf::convert_bytes(data, Format::Xlsx, &options)
        .expect("the workbook should convert");
    pdf_extract::extract_text_from_mem_by_pages(&result.pdf).expect("the PDF should read")
}

fn pages_with(pages: &[String], text: &str) -> Vec<usize> {
    (1..)
        .zip(pages)
        .filter(|(_, page)| page.contains(text))
        .map(|(number, _)| number)
        .collect()
}

#[test]
fn a_merge_across_a_page_end_breaks_with_its_rows() {
    let pages = pages(&workbook(""));
    assert_eq!(pages.len(), 2);
    // The page ends where its rows fill it, not above the merge.
    assert_eq!(pages_with(&pages, "Row30"), [1]);
    assert_eq!(pages_with(&pages, "Row34"), [1]);
    assert_eq!(pages_with(&pages, "Row36"), [2]);
    // Each text prints once, on the page the whole merge puts it on.
    assert_eq!(pages_with(&pages, "Topmost"), [1]);
    assert_eq!(pages_with(&pages, "Middle"), [2]);
    assert_eq!(pages_with(&pages, "Lowest"), [2]);
}

#[test]
fn a_merge_across_a_manual_break_breaks_with_its_rows() {
    let after_row_33 = r#"<rowBreaks count="1" manualBreakCount="1"><brk id="33" max="16383" man="1"/></rowBreaks>"#;
    let pages = pages(&workbook(after_row_33));
    assert_eq!(pages.len(), 2);
    assert_eq!(pages_with(&pages, "Row33"), [1]);
    assert_eq!(pages_with(&pages, "Row34"), [2]);
    assert_eq!(pages_with(&pages, "Topmost"), [1]);
    assert_eq!(pages_with(&pages, "Middle"), [2]);
    assert_eq!(pages_with(&pages, "Lowest"), [2]);
}

#[test]
fn lines_down_a_merge_across_a_page_end_print_on_both_pages() {
    let pages = pages(&workbook(""));
    let first: usize = words()
        .iter()
        .filter(|word| pages[0].contains(word.as_str()))
        .count();
    assert!(first >= 6, "{pages:?}");
    for word in words() {
        assert!(!pages_with(&pages, &word).is_empty(), "{word}");
    }
}
