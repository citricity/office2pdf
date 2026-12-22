//! Cells styled `<alignment shrinkToFit="1"/>`.
//!
//! Measured on Excel for Microsoft 365 on Windows (PDF export) with synthetic
//! workbooks: Calibri 11, column A 12 characters wide, B holding a short word.
//!
//! | A1 | printed |
//! | --- | --- |
//! | 20, 40, 80 characters of text | one line filling the cell at 5.52, 2.64, 1.44pt |
//! | 40 characters, B empty | shrunk the same way; it does not spill |
//! | `wrapText` too | wraps at full size |
//! | 123456789012, General | `1.23457E+11` at full size |
//! | 123456789.125, `#,##0.00` | `123,456,789.13` at 9.96pt, not `####` |

use super::*;
use std::io::Write;

const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// Cell styles of [`workbook`].
const PLAIN: u32 = 0;
const SHRINK: u32 = 1;
const SHRINK_AND_WRAP: u32 = 2;
const SHRINK_FIXED_DECIMALS: u32 = 3;

/// One A1 value of [`workbook`].
enum Value<'a> {
    Text(&'a str),
    Number(f64),
}

/// A one-sheet workbook, column A 12 characters wide, whose A1 holds `a1` in
/// cell style `style`, and B1 the word "next" when `occupied_b1`.
fn workbook(a1: Value<'_>, style: u32, occupied_b1: bool) -> Vec<u8> {
    let a1: String = match a1 {
        Value::Text(text) => format!(
            r#"<c r="A1" s="{style}" t="inlineStr"><is><t xml:space="preserve">{text}</t></is></c>"#
        ),
        Value::Number(number) => format!(r#"<c r="A1" s="{style}"><v>{number}</v></c>"#),
    };
    let b1: &str = if occupied_b1 {
        r#"<c r="B1" t="inlineStr"><is><t>next</t></is></c>"#
    } else {
        ""
    };
    let xf = |alignment: &str, number_format: u32| -> String {
        format!(
            r#"<xf numFmtId="{number_format}" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1" applyNumberFormat="1"><alignment {alignment}/></xf>"#
        )
    };
    let cell_xfs: String = [
        r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#.to_string(),
        xf(r#"shrinkToFit="1""#, 0),
        xf(r#"shrinkToFit="1" wrapText="1""#, 0),
        xf(r#"shrinkToFit="1""#, 4),
    ]
    .concat();
    let parts: [(&str, String); 6] = [
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#.to_string(),
        ),
        (
            "_rels/.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{MAIN_NS}" xmlns:r="{REL_NS}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL_NS}/styles" Target="styles.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/styles.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="{MAIN_NS}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/><family val="2"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="4">{cell_xfs}</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#
            ),
        ),
        (
            "xl/worksheets/sheet1.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{MAIN_NS}" xmlns:r="{REL_NS}"><cols><col min="1" max="1" width="12" customWidth="1"/></cols><sheetData><row r="1">{a1}{b1}</row></sheetData><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"/></worksheet>"#
            ),
        ),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, body) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("writable entry");
        zip.write_all(body.as_bytes()).expect("writable entry body");
    }
    zip.finish().expect("finished zip").into_inner()
}

/// What A1 prints: its text, the size of its first run, and how far past
/// column A's right edge its line may paint (0 when it is clipped there,
/// `None` when it carries no spill width).
fn a1(data: &[u8], layout: crate::config::Layout) -> (String, f64, Option<f64>) {
    let options = ConvertOptions {
        layout,
        ..ConvertOptions::default()
    };
    let (doc, _warnings) = XlsxParser.parse(data, &options).expect("workbook parses");
    let page: &SheetPage = get_sheet_page(&doc, 0);
    let cell = &page.table.rows[0].cells[0];
    let runs: Vec<&Run> = cell
        .content
        .iter()
        .flat_map(|block| match block {
            Block::Paragraph(paragraph) => paragraph.runs.iter().collect(),
            _ => Vec::new(),
        })
        .collect();
    let text: String = runs.iter().map(|run| run.text.as_str()).collect();
    let size: f64 = runs
        .first()
        .and_then(|run| run.style.font_size)
        .unwrap_or(11.0);
    let reach: Option<f64> = cell
        .spill_width
        .map(|width| width - page.table.column_widths[0]);
    (text, size, reach)
}

const LAYOUTS: [crate::config::Layout; 2] =
    [crate::config::Layout::Mac, crate::config::Layout::Windows];

/// Whether `size` is a whole number of 600-dpi device units.
fn on_device_step(size: f64) -> bool {
    let units: f64 = size / (72.0 / 600.0);
    (units - units.round()).abs() < 1e-6
}

#[test]
fn shrink_to_fit_text_prints_smaller_on_one_line_in_its_cell() {
    for layout in LAYOUTS {
        let text: String = "Qa".repeat(10);
        let (printed, twenty, reach) = a1(&workbook(Value::Text(&text), SHRINK, true), layout);
        assert_eq!(printed, text, "{layout:?}: the whole text prints");
        assert!(
            twenty < 11.0,
            "{layout:?}: 20 characters shrink, got {twenty}pt"
        );
        assert!(
            on_device_step(twenty),
            "{layout:?}: {twenty}pt is off the 0.12pt step"
        );
        assert_eq!(
            reach,
            Some(0.0),
            "{layout:?}: a shrunk line stays in its cell"
        );

        // Twice the text prints at about half the size, as Excel's 5.52 and
        // 2.64pt do.
        let (_, forty, _) = a1(
            &workbook(Value::Text(&"Qa".repeat(20)), SHRINK, true),
            layout,
        );
        assert!(
            (forty * 2.0 - twenty).abs() <= 0.36,
            "{layout:?}: 40 characters print at {forty}pt against {twenty}pt for 20"
        );
    }
}

#[test]
fn shrink_to_fit_text_that_fits_keeps_its_size() {
    for layout in LAYOUTS {
        let (_, size, _) = a1(&workbook(Value::Text("Qd"), SHRINK, true), layout);
        assert_eq!(size, 11.0, "{layout:?}");
    }
}

#[test]
fn shrink_to_fit_text_never_spills_into_empty_neighbours() {
    for layout in LAYOUTS {
        let text: String = "Qq".repeat(20);
        let (_, shrunk, reach) = a1(&workbook(Value::Text(&text), SHRINK, false), layout);
        assert!(shrunk < 11.0, "{layout:?}: got {shrunk}pt");
        assert_eq!(reach, Some(0.0), "{layout:?}");

        // Without the flag the same line spills across the empty B.
        let (_, plain, reach) = a1(&workbook(Value::Text(&text), PLAIN, false), layout);
        assert_eq!(plain, 11.0, "{layout:?}");
        assert!(
            reach.is_some_and(|reach| reach > 0.0),
            "{layout:?}: an unshrunk line spills, reach {reach:?}"
        );
    }
}

#[test]
fn wrap_text_wins_over_shrink_to_fit() {
    for layout in LAYOUTS {
        let text: String = "Qe wrap ".repeat(8);
        let (_, size, _) = a1(&workbook(Value::Text(&text), SHRINK_AND_WRAP, true), layout);
        assert_eq!(size, 11.0, "{layout:?}");
    }
}

#[test]
fn shrink_to_fit_prints_a_fixed_format_number_smaller_not_as_hashes() {
    for layout in LAYOUTS {
        let data = workbook(Value::Number(123456789.125), SHRINK_FIXED_DECIMALS, true);
        let (printed, size, _) = a1(&data, layout);
        assert_eq!(printed, "123,456,789.13", "{layout:?}");
        assert!(size < 11.0 && size > 8.0, "{layout:?}: got {size}pt");
        assert!(
            on_device_step(size),
            "{layout:?}: {size}pt is off the 0.12pt step"
        );
    }
}

#[test]
fn shrink_to_fit_general_number_shortens_before_it_shrinks() {
    let data = workbook(Value::Number(123456789012.0), SHRINK, true);
    let (printed, size, _) = a1(&data, crate::config::Layout::Windows);
    assert_eq!(printed, "1.23457E+11");
    assert_eq!(size, 11.0);
}

/// Under the Windows layout a number shrinks by the printer-unit fit Excel
/// decides its hashes with: `123,456,789.13` prints at 9.96pt, as Excel's
/// export does.
#[test]
fn a_windows_layout_number_shrinks_to_excels_size() {
    let data = workbook(Value::Number(123456789.125), SHRINK_FIXED_DECIMALS, true);
    let (_, size, _) = a1(&data, crate::config::Layout::Windows);
    assert!((size - 9.96).abs() < 1e-9, "got {size}pt");
}
