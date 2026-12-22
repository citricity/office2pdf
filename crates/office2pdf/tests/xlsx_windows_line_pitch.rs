#![cfg(not(target_arch = "wasm32"))]
//! The vertical metrics of a wrapped cell's lines as Windows Excel (Microsoft
//! 365) prints them: each line advances by its face's printed row track
//! (issue #2669), and a final line feed keeps the empty line it opens, which
//! the cell's vertical alignment counts (issue #2642).

use std::io::{Cursor, Write};
use std::process::Command;

use office2pdf::config::{ConvertOptions, Format, Layout};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// A cell's column, vertical alignment and text.
type Cell<'a> = (&'a str, &'a str, &'a str);

/// A row's attributes and its cells.
type Row<'a> = (&'a str, &'a [Cell<'a>]);

/// A Calibri 11 workbook whose columns A to C are 30 characters wide and
/// whose rows are `rows`: each the row's attributes and its `(column,
/// vertical alignment, text)` cells, wrapped.
fn workbook(rows: &[Row<'_>]) -> Vec<u8> {
    let alignments: [&str; 3] = ["top", "center", "bottom"];
    let xfs: String = alignments
        .iter()
        .map(|vertical| {
            format!(
                r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment wrapText="1" vertical="{vertical}"/></xf>"#
            )
        })
        .collect();
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="4"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>{xfs}</cellXfs></styleSheet>"#
    );
    let sheet_rows: String = rows
        .iter()
        .enumerate()
        .map(|(index, (attributes, cells))| {
            let row: usize = index + 1;
            let cells: String = cells
                .iter()
                .map(|(column, vertical, text)| {
                    let style: usize = alignments
                        .iter()
                        .position(|alignment| alignment == vertical)
                        .expect("a known alignment")
                        + 1;
                    format!(
                        r#"<c r="{column}{row}" s="{style}" t="inlineStr"><is><t xml:space="preserve">{text}</t></is></c>"#
                    )
                })
                .collect();
            format!(r#"<row r="{row}" {attributes}>{cells}</row>"#)
        })
        .collect();
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}" xmlns:r="{REL}"><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="3" width="30" customWidth="1"/></cols><sheetData>{sheet_rows}</sheetData><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"/></worksheet>"#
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

/// The top of each printed word on the workbook's first page, by its text,
/// or `None` where `pdftotext` is not installed.
fn word_tops(xlsx: &[u8], name: &str) -> Option<Vec<(String, f64)>> {
    let options = ConvertOptions {
        layout: Layout::Windows,
        ..ConvertOptions::default()
    };
    let result = office2pdf::convert_bytes(xlsx, Format::Xlsx, &options)
        .expect("the workbook should convert");
    let work_dir = std::env::temp_dir().join(format!("o2p_windows_line_pitch_{name}"));
    std::fs::create_dir_all(&work_dir).unwrap();
    let pdf_path = work_dir.join("out.pdf");
    std::fs::write(&pdf_path, &result.pdf).unwrap();
    let output = Command::new("pdftotext")
        .args(["-bbox", "-f", "1", "-l", "1"])
        .arg(&pdf_path)
        .arg("-")
        .output();
    let _ = std::fs::remove_dir_all(&work_dir);
    let Some(output) = output.ok().filter(|output| output.status.success()) else {
        eprintln!("skipping: pdftotext is not installed");
        return None;
    };
    let html: String = String::from_utf8_lossy(&output.stdout).into_owned();
    Some(
        html.split("<word ")
            .skip(1)
            .filter_map(|word| {
                let top: f64 = word
                    .split("yMin=\"")
                    .nth(1)?
                    .split('"')
                    .next()?
                    .parse()
                    .ok()?;
                let text: &str = word.split('>').nth(1)?.split('<').next()?;
                Some((text.to_string(), top))
            })
            .collect(),
    )
}

fn top_of(words: &[(String, f64)], text: &str) -> f64 {
    words
        .iter()
        .find(|(word, _)| word == text)
        .unwrap_or_else(|| panic!("{text} is printed: {words:?}"))
        .1
}

/// Six Calibri 11 lines advance 14.52pt each, the 121-device-unit row
/// track, where Excel for Mac's pitch is 14pt.
#[test]
fn windows_wrapped_lines_advance_on_the_row_track() {
    let Some(words) = word_tops(
        &workbook(&[("", &[("A", "top", "l1\nl2\nl3\nl4\nl5\nl6")])]),
        "track",
    ) else {
        return;
    };
    for line in 1..6 {
        let advance: f64 =
            top_of(&words, &format!("l{}", line + 1)) - top_of(&words, &format!("l{line}"));
        assert!(
            (advance - 14.52).abs() < 0.02,
            "line {line} advances {advance}pt, Windows Excel 14.52pt"
        );
    }
}

/// `alpha beta` and a line feed is a two-line block: bottom-aligned, it
/// prints a line above a one-line cell beside it, and centred in a 45pt row,
/// half a line above.
#[test]
fn windows_wrapped_final_line_feed_keeps_its_empty_line() {
    let Some(words) = word_tops(
        &workbook(&[
            (
                "",
                &[("A", "bottom", "alpha beta\n"), ("B", "bottom", "gamma")],
            ),
            (
                r#"ht="45" customHeight="1""#,
                &[("A", "center", "delta epsilon\n"), ("B", "center", "zeta")],
            ),
        ]),
        "line_feed",
    ) else {
        return;
    };
    let bottom: f64 = top_of(&words, "gamma") - top_of(&words, "alpha");
    assert!(
        (bottom - 14.52).abs() < 0.3,
        "the bottom-aligned block stands {bottom}pt above its neighbour, Windows Excel a line"
    );
    let centre: f64 = top_of(&words, "zeta") - top_of(&words, "delta");
    assert!(
        (centre - 7.26).abs() < 0.3,
        "the centred block stands {centre}pt above its neighbour, Windows Excel half a line"
    );
}
