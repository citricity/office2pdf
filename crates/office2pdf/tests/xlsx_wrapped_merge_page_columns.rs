#![cfg(not(target_arch = "wasm32"))]
//! A wrapped merged cell that crosses a page-column boundary prints its text
//! laid out across the whole merge, each page-column printing the part that
//! falls on it, as Excel does.
//!
//! Windows Excel (Microsoft 365) wraps such a merge at the merge's full width
//! and cuts the lines at the page-column edge; the rest of each line prints
//! on the next page-column. office2pdf wrapped the text inside the first
//! part alone, where a fixed-height row cut most of it off, and left the
//! second part blank.

use std::io::{Cursor, Write};

use office2pdf::config::{ConvertOptions, Format};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// `Wrapaa`, `Wrapab`, ...: 60 distinct words, none a part of another.
fn words() -> Vec<String> {
    (0..60u8)
        .map(|index| {
            format!(
                "Wrap{}{}",
                char::from(b'a' + index / 26),
                char::from(b'a' + index % 26)
            )
        })
        .collect()
}

/// Columns A (40 characters) and B (60 characters) are wider together than a
/// Letter page, so B prints on a second page-column. A1:B1 is one merge
/// holding `words()` wrapped, in a 120pt row that holds every line at the
/// merge's width but not at column A's.
fn workbook() -> Vec<u8> {
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment wrapText="1" vertical="top"/></xf></cellXfs></styleSheet>"#
    );
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}" xmlns:r="{REL}"><cols><col min="1" max="1" width="40" customWidth="1"/><col min="2" max="2" width="60" customWidth="1"/></cols><sheetData><row r="1" ht="120" customHeight="1"><c r="A1" s="1" t="inlineStr"><is><t>{}</t></is></c><c r="B1" s="1"/></row></sheetData><mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"/></worksheet>"#,
        words().join(" ")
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

/// The words each page prints whole.
fn printed_words_per_page() -> Vec<Vec<String>> {
    let result = office2pdf::convert_bytes(&workbook(), Format::Xlsx, &ConvertOptions::default())
        .expect("the workbook should convert");
    let pages: Vec<String> =
        pdf_extract::extract_text_from_mem_by_pages(&result.pdf).expect("the PDF should read");
    pages
        .iter()
        .map(|text| {
            let squeezed: String = text.split_whitespace().collect();
            words()
                .into_iter()
                .filter(|word| squeezed.contains(word.as_str()))
                .collect()
        })
        .collect()
}

#[test]
fn wrapped_merge_across_a_page_column_boundary_prints_on_both_page_columns() {
    let pages = printed_words_per_page();
    assert_eq!(pages.len(), 2, "{pages:?}");
    assert!(!pages[0].is_empty(), "{pages:?}");
    assert!(
        !pages[1].is_empty(),
        "the merge's second part prints its share of the lines: {pages:?}"
    );
    let printed: usize = pages.iter().map(Vec::len).sum();
    // A word cut by the page-column edge prints on neither page whole.
    assert!(
        printed >= 45,
        "the lines fit the row at the merge's width: {printed} of 60 words"
    );
    // The last line is printed, on the first or the second page-column.
    assert!(
        pages.iter().any(|page| page.contains(&words()[59])),
        "{pages:?}"
    );
}
