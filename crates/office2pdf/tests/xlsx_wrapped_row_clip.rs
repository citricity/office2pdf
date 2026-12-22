#![cfg(not(target_arch = "wasm32"))]
//! Wrapped text taller than its fixed-height row prints only the lines the
//! cell holds, as Excel does.
//!
//! Windows Excel (Microsoft 365) prints such a cell from its top and cuts it
//! at its bottom gridline, whatever its vertical alignment: with 80 words
//! wrapped in a 30pt row it prints the first two lines and nothing over the
//! next row.

use std::io::{Cursor, Write};

use office2pdf::config::{ConvertOptions, Format};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// `Wrapaa`, `Wrapab`, ...: 80 distinct words, none a part of another.
fn words() -> Vec<String> {
    (0..80u8)
        .map(|index| {
            format!(
                "Wrap{}{}",
                char::from(b'a' + index / 26),
                char::from(b'a' + index % 26)
            )
        })
        .collect()
}

/// A 30-character column A whose 30pt row 1 holds `words()` wrapped with
/// `vertical` alignment, and a row 2 below it.
fn workbook(vertical: &str) -> Vec<u8> {
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment wrapText="1" vertical="{vertical}"/></xf></cellXfs></styleSheet>"#
    );
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}" xmlns:r="{REL}"><cols><col min="1" max="1" width="30" customWidth="1"/></cols><sheetData><row r="1" ht="30" customHeight="1"><c r="A1" s="1" t="inlineStr"><is><t>{}</t></is></c></row><row r="2" ht="15" customHeight="1"><c r="A2" t="inlineStr"><is><t>Nextrow</t></is></c></row></sheetData><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"/></worksheet>"#,
        words().join(" ")
    );
    package(sheet, styles)
}

/// A one-sheet workbook of `sheet` and `styles`.
fn package(sheet: String, styles: String) -> Vec<u8> {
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

/// The words the PDF prints: clipped-away glyphs are kept out of its text
/// layer, so a clip-blind reader sees just what shows.
fn printed_words(xlsx: &[u8]) -> Vec<String> {
    let result = office2pdf::convert_bytes(xlsx, Format::Xlsx, &ConvertOptions::default())
        .expect("the workbook should convert");
    let text: String =
        pdf_extract::extract_text_from_mem(&result.pdf).expect("the PDF should read");
    let mut all_words: Vec<String> = words();
    all_words.push("Nextrow".into());
    let squeezed: String = text.split_whitespace().collect();
    all_words
        .into_iter()
        .filter(|word| squeezed.contains(word.as_str()))
        .collect()
}

#[test]
fn wrapped_text_taller_than_its_fixed_row_prints_its_first_lines_only() {
    for vertical in ["top", "center", "bottom"] {
        let printed = printed_words(&workbook(vertical));
        let all = words();
        assert!(printed.contains(&all[0]), "{vertical}: {printed:?}");
        assert!(!printed.contains(&all[79]), "{vertical}: {printed:?}");
        assert!(
            printed.contains(&"Nextrow".to_string()),
            "{vertical}: {printed:?}"
        );
        // Two lines of four or five words each, and part of a third at most.
        assert!(printed.len() <= 16, "{vertical}: {} words", printed.len());
    }
}

/// Column A 30 characters wide, with `words()[..12]` wrapped in the merge
/// A1:A3 over a 15pt custom row 1 and auto rows 2 and 3, whose wrapped
/// `alpha beta` in the default-width column B takes two lines each.
fn merged_workbook() -> Vec<u8> {
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment wrapText="1" vertical="top"/></xf></cellXfs></styleSheet>"#
    );
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}" xmlns:r="{REL}"><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="30" customWidth="1"/></cols><sheetData><row r="1" ht="15" customHeight="1"><c r="A1" s="1" t="inlineStr"><is><t>{}</t></is></c></row><row r="2"><c r="B2" s="1" t="inlineStr"><is><t>alpha beta</t></is></c></row><row r="3"><c r="B3" s="1" t="inlineStr"><is><t>alpha beta</t></is></c></row></sheetData><mergeCells count="1"><mergeCell ref="A1:A3"/></mergeCells><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"/></worksheet>"#,
        words()[..12].join(" ")
    );
    package(sheet, styles)
}

/// Windows Excel prints a wrapped merge down rows to the merge's foot, not
/// its first row's: the merge's later rows here are auto rows, so they state
/// no fixed track, and the merge was cut at its 15pt first row (issue
/// #2662).
#[test]
fn wrapped_merge_over_auto_rows_prints_past_its_first_row() {
    let options = ConvertOptions {
        layout: office2pdf::config::Layout::Windows,
        ..ConvertOptions::default()
    };
    let result = office2pdf::convert_bytes(&merged_workbook(), Format::Xlsx, &options)
        .expect("the workbook should convert");
    let text: String =
        pdf_extract::extract_text_from_mem(&result.pdf).expect("the PDF should read");
    let squeezed: String = text.split_whitespace().collect();
    let missing: Vec<String> = words()[..12]
        .iter()
        .filter(|word| !squeezed.contains(word.as_str()))
        .cloned()
        .collect();
    assert!(missing.is_empty(), "{} of 12 words cut", missing.len());
}
