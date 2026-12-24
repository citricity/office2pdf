#![cfg(not(target_arch = "wasm32"))]
//! A wrapped cell breaks its lines as Windows Excel prints them (issue
//! #2653): only at a space or after a hyphen, and a word wider than the line
//! starts a line of its own and breaks at the character where the line fills.
//!
//! The expected lines are Windows Excel's (Microsoft 365) export of the same
//! cells: Calibri 11 in a 93-pixel (13.33-character) column.

mod common;

use std::io::{Cursor, Write};

use office2pdf::config::{ConvertOptions, Format, Layout, XlsxUiScript};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// A 13.33-character column A holding each of `cells`, wrapped and
/// top-aligned, one to a row.
fn workbook(cells: &[&str]) -> Vec<u8> {
    workbook_aligned(cells, r#"wrapText="1" vertical="top""#, "")
}

/// [`workbook`] with the cells' `alignment` attributes and the rows' own
/// attributes.
fn workbook_aligned(cells: &[&str], alignment: &str, row_attributes: &str) -> Vec<u8> {
    workbook_styled(cells, alignment, row_attributes, "", "13.333333333333")
}

/// [`workbook_aligned`] with extra elements in the Calibri 11 font (a
/// `<scheme val="minor"/>`) and column A `width` characters wide. The
/// package has no theme part.
fn workbook_styled(
    cells: &[&str],
    alignment: &str,
    row_attributes: &str,
    font_extra: &str,
    width: &str,
) -> Vec<u8> {
    workbook_printed(cells, alignment, row_attributes, font_extra, width, "")
}

/// [`workbook_styled`] with more attributes on its `<pageSetup>`.
fn workbook_printed(
    cells: &[&str],
    alignment: &str,
    row_attributes: &str,
    font_extra: &str,
    width: &str,
    page_setup: &str,
) -> Vec<u8> {
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/>{font_extra}</font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment {alignment}/></xf></cellXfs></styleSheet>"#
    );
    let rows: String = cells
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let row: usize = index + 1;
            format!(r#"<row r="{row}"{row_attributes}><c r="A{row}" s="1" t="inlineStr"><is><t>{text}</t></is></c></row>"#)
        })
        .collect();
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}" xmlns:r="{REL}"><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="{width}" customWidth="1"/></cols><sheetData>{rows}</sheetData><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"{page_setup}/></worksheet>"#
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

/// The printed lines of the workbook's one page, top to bottom, or `None`
/// where `pdftotext` is not installed.
fn printed_lines(xlsx: &[u8], name: &str) -> Option<Vec<String>> {
    printed_lines_with(xlsx, name, XlsxUiScript::default())
}

/// [`printed_lines`] for an Excel whose user interface is `ui_script`.
fn printed_lines_with(xlsx: &[u8], name: &str, ui_script: XlsxUiScript) -> Option<Vec<String>> {
    if !common::is_pdftotext_available() {
        eprintln!("skipping: pdftotext is not installed");
        return None;
    }
    let options = ConvertOptions {
        layout: Layout::Windows,
        xlsx_ui_script: ui_script,
        ..ConvertOptions::default()
    };
    let result = office2pdf::convert_bytes(xlsx, Format::Xlsx, &options)
        .expect("the workbook should convert");
    let work_dir = std::env::temp_dir().join(format!("o2p_windows_sheet_wrap_{name}"));
    let text: String = common::extract_text_from_pdf_bytes(&result.pdf, &work_dir);
    let _ = std::fs::remove_dir_all(&work_dir);
    Some(
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

#[test]
fn windows_wrapped_cell_breaks_a_long_word_where_its_line_fills() {
    let Some(lines) = printed_lines(
        &workbook(&["ab qwertyuiopasdfghjklzxcvbnmqwertyuiop"]),
        "long_word",
    ) else {
        return;
    };
    assert_eq!(
        lines,
        ["ab", "qwertyuiopasdf", "ghjklzxcvbnmq", "wertyuiop"],
        "Windows Excel's lines"
    );
}

/// A long word still ends a line after each hyphen whose next part no longer
/// fits, though another part of it is wider than a line. `pdftotext` joins a
/// line that ends in a hyphen to the next, which `|` marks here.
#[test]
fn windows_wrapped_cell_breaks_a_long_word_after_its_hyphens_first() {
    for (index, (text, expected)) in [
        (
            "somebody@mail.example-company.org",
            &["somebody@ma", "il.example|company.org"][..],
        ),
        (
            "a-qwertyuiopasdfghjklzxcvbnm-ab",
            &["a|qwertyuiopasdf", "ghjklzxcvbnm|ab"][..],
        ),
        (
            "ab qwertyuiopasdfghj-klz-xcvbnmqwert",
            &["ab", "qwertyuiopasdf", "ghj-klz|xcvbnmqwert"][..],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let Some(lines) = printed_lines(&workbook(&[text]), &format!("hyphens_{index}")) else {
            return;
        };
        let expected: Vec<String> = expected.iter().map(|line| line.replace('|', "")).collect();
        assert_eq!(lines, expected, "Windows Excel's lines");
    }
}

#[test]
fn windows_wrapped_cell_does_not_break_at_a_slash() {
    let Some(lines) = printed_lines(&workbook(&["aaa/bbb/ccc/ddd/eee/fff/ggg/hhh/iii"]), "slash")
    else {
        return;
    };
    assert_eq!(
        lines,
        ["aaa/bbb/ccc/d", "dd/eee/fff/ggg/", "hhh/iii"],
        "Windows Excel's lines"
    );
}

/// A line ends after a hyphen before digits too, after a hyphen that opens a
/// number and after the second of two, though Unicode's line breaking keeps
/// those together; it does not end before or after a dash, or after a slash,
/// a question mark or a closing sign inside a word. Windows Excel's lines for
/// an 18-character column. `pdftotext` drops a line's last hyphen, which `|`
/// marks here.
#[test]
fn windows_wrapped_cell_breaks_after_a_hyphen_before_digits() {
    for (index, (text, expected)) in [
        ("alpha beta gam 1234-567", &["alpha beta gam 1234|567"][..]),
        (
            "alpha beta ga 2020-01-15",
            &["alpha beta ga 2020|01-15"][..],
        ),
        ("alpha beta gamma -12345", &["alpha beta gamma |12345"][..]),
        (
            "alpha beta gam 1234--567",
            &["alpha beta gam 1234-|567"][..],
        ),
        ("alpha beta gam $-567.00", &["alpha beta gam $|567.00"][..]),
        (
            "alpha beta gam 1234/567",
            &["alpha beta gam", "1234/567"][..],
        ),
        (
            "alpha beta gam 1234\u{2014}567",
            &["alpha beta gam", "1234\u{2014}567"][..],
        ),
        (
            "alpha beta gam 12?34567",
            &["alpha beta gam", "12?34567"][..],
        ),
        (
            "alpha beta gam 1234}567",
            &["alpha beta gam", "1234}567"][..],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let xlsx = workbook_styled(&[text], r#"wrapText="1" vertical="top""#, "", "", "18");
        let Some(lines) = printed_lines(&xlsx, &format!("digits_{index}")) else {
            return;
        };
        let expected: Vec<String> = expected.iter().map(|line| line.replace('|', "")).collect();
        assert_eq!(lines, expected, "Windows Excel's lines");
    }
}

/// Turned text runs along its row, not across its column: a long word that
/// fits the 250pt row is not broken at the narrow column's measure.
#[test]
fn windows_turned_wrapped_cell_keeps_its_long_word_whole() {
    let Some(lines) = printed_lines(
        &workbook_aligned(
            &["ab qwertyuiopasdfghjklzxcvbnmqwertyuiop"],
            r#"wrapText="1" textRotation="90""#,
            r#" ht="250" customHeight="1""#,
        ),
        "turned",
    ) else {
        return;
    };
    assert!(
        lines
            .iter()
            .any(|line| line.contains("qwertyuiopasdfghjklzxcvbnmqwertyuiop")),
        "the word was broken: {lines:?}"
    );
}

/// A theme-less package's minor-scheme font prints in Aptos Narrow on
/// Windows Excel (issue #2640); a long word breaks where an Aptos Narrow line
/// fills, though a stand-in face paints it (issue #2716). Windows Excel's
/// lines for a 27.78-character column.
#[test]
fn windows_theme_less_wrapped_cell_breaks_a_long_word_on_aptos_narrow_advances() {
    let Some(lines) = printed_lines_with(
        &workbook_styled(
            &[
                "sfeed/nuer/eehseo/lhel/ommu/lus/oel/istdt/ilyatulwantl/lema/ydhihuhnio/poeli/rnvhicetrsa",
            ],
            r#"wrapText="1" vertical="top""#,
            "",
            r#"<scheme val="minor"/>"#,
            "27.777777777778",
        ),
        "theme_less_long_word",
        XlsxUiScript::Latin,
    ) else {
        return;
    };
    assert_eq!(
        lines,
        [
            "sfeed/nuer/eehseo/lhel/ommu/lus",
            "/oel/istdt/ilyatulwantl/lema/ydhih",
            "uhnio/poeli/rnvhicetrsa"
        ],
        "Windows Excel's lines"
    );
}

/// A cell that does not wrap keeps its line whole in a column a fraction of a
/// point too narrow for it, whichever way the text's width is worked out.
#[test]
fn windows_unwrapped_cell_never_breaks_a_line_that_barely_overflows() {
    for pixel in 0..24 {
        let width: f64 = 15.0 + f64::from(pixel) / 7.0;
        let data = workbook_styled(
            &["General/Cumulative"],
            r#"vertical="top""#,
            "",
            "<b/>",
            &width.to_string(),
        );
        let Some(lines) = printed_lines(&data, &format!("unwrapped_{pixel}")) else {
            return;
        };
        assert_eq!(lines, ["General/Cumulative"], "a column of {width}");
    }
}

/// Each glyph rounds to a whole printer unit at the size on the page, so a
/// line takes more of its cell on a scaled sheet than at 100%.
#[test]
fn windows_unwrapped_cell_never_breaks_a_line_on_a_scaled_sheet() {
    for scale in [25, 40, 55, 70, 85] {
        for pixel in 0..12 {
            let width: f64 = 15.0 + f64::from(pixel) / 7.0;
            let data = workbook_printed(
                &["General/Cumulative"],
                r#"vertical="top""#,
                "",
                "<b/>",
                &width.to_string(),
                &format!(r#" scale="{scale}""#),
            );
            let Some(lines) = printed_lines(&data, &format!("scaled_{scale}_{pixel}")) else {
                return;
            };
            assert_eq!(
                lines,
                ["General/Cumulative"],
                "a column of {width} at {scale}%"
            );
        }
    }
}
