#![cfg(not(target_arch = "wasm32"))]
//! Centred and right-aligned text wider than its cell spills into empty
//! neighbouring cells, as Excel prints it (issue #2522).
//!
//! Probed against Windows Excel (Microsoft 365): a centred line stays centred
//! on its cell and paints across empty cells on both sides, each side
//! stopping at the first occupied cell; a right-aligned line paints
//! leftwards the same way. Columns A, C:G are 10 characters wide and B 4.

use std::io::{Cursor, Write};

use office2pdf::config::{ConvertOptions, Format};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// `{prefix}01` .. `{prefix}16`.
fn tokens(prefix: &str) -> Vec<String> {
    (1..=16)
        .map(|index| format!("{prefix}{index:02}"))
        .collect()
}

fn cell(reference: &str, text: &str, style: u32) -> String {
    format!(r#"<c r="{reference}" t="inlineStr" s="{style}"><is><t>{text}</t></is></c>"#)
}

/// Row 1: D1 centred, its row otherwise empty. Row 2: C2 occupied, D2
/// centred. Row 3: F3 right-aligned, its row otherwise empty. Row 4: D4
/// occupied, F4 right-aligned.
fn workbook() -> Vec<u8> {
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="center"/></xf><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="right"/></xf></cellXfs></styleSheet>"#
    );
    let rows: String = [
        cell("D1", &tokens("ca").join(" "), 1),
        format!(
            "{}{}",
            cell("C2", "blockb", 0),
            cell("D2", &tokens("cb").join(" "), 1)
        ),
        cell("F3", &tokens("ra").join(" "), 2),
        format!(
            "{}{}",
            cell("D4", "blockr", 0),
            cell("F4", &tokens("rb").join(" "), 2)
        ),
    ]
    .iter()
    .enumerate()
    .map(|(index, cells)| format!(r#"<row r="{}">{cells}</row>"#, index + 1))
    .collect();
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}" xmlns:r="{REL}"><cols><col min="1" max="1" width="10" customWidth="1"/><col min="2" max="2" width="4" customWidth="1"/><col min="3" max="7" width="10" customWidth="1"/></cols><sheetData>{rows}</sheetData><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"/></worksheet>"#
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

fn printed_text() -> String {
    let result = office2pdf::convert_bytes(&workbook(), Format::Xlsx, &ConvertOptions::default())
        .expect("the workbook should convert");
    pdf_extract::extract_text_from_mem(&result.pdf).expect("the PDF should read")
}

fn printed(text: &str, prefix: &str) -> Vec<usize> {
    let words: Vec<&str> = text.split_whitespace().collect();
    tokens(prefix)
        .iter()
        .enumerate()
        .filter(|(_, token)| words.contains(&token.as_str()))
        .map(|(index, _)| index + 1)
        .collect()
}

#[test]
fn centred_and_right_aligned_text_spills_into_empty_neighbours() {
    let text = printed_text();
    // Excel: ca02..ca16, the first cut at the sheet's left edge.
    let centred = printed(&text, "ca");
    assert!((3..=15).all(|n| centred.contains(&n)), "{centred:?}");
    // Excel: cb08..cb16, cut at D's left gridline by the occupied C.
    let centred_blocked = printed(&text, "cb");
    assert!(
        (10..=15).all(|n| centred_blocked.contains(&n)),
        "{centred_blocked:?}"
    );
    assert!(
        centred_blocked.iter().all(|n| *n >= 7),
        "{centred_blocked:?}"
    );
    // Excel: ra04..ra16, cut at the sheet's left edge.
    let right = printed(&text, "ra");
    assert!((5..=16).all(|n| right.contains(&n)), "{right:?}");
    // Excel: rb12..rb16, cut at E's left gridline by the occupied D.
    let right_blocked = printed(&text, "rb");
    assert!(
        (13..=16).all(|n| right_blocked.contains(&n)),
        "{right_blocked:?}"
    );
    assert!(right_blocked.iter().all(|n| *n >= 11), "{right_blocked:?}");
}
