//! The text Excel prints in a cell that does not wrap (issue #2578).
//!
//! Excel on Windows and on Mac print at most 1,024 UTF-16 code units of each
//! text run of such a cell, however far its line would reach; a cell that
//! wraps prints its whole text. Measured on synthetic one-cell workbooks
//! (Calibri 11, Letter portrait), counting the characters of each printed
//! page with the text extractor; both exporters agreed on every probe:
//!
//! | cell A1 | printed per page |
//! | --- | --- |
//! | 3,000 digits, unwrapped (inline, shared string, one-run rich text, `REPT` result) | 1,024 |
//! | 10 emoji then 3,000 digits, unwrapped | 10 emoji and 1,004 digits |
//! | 10 `é` then 3,000 digits, unwrapped | 10 `é` and 1,014 digits |
//! | 30 lines of 99 digits, unwrapped | 1,014 digits and 10 line feeds |
//! | rich text, runs of 1,500 and 1,500, unwrapped | 1,024 and 1,024 |
//! | rich text, runs of 600 and 1,000, unwrapped | 600 and 1,000 |
//! | 3,000 digits, unwrapped, merged across A1:J1 | 1,024 |
//! | 1,500 digits, wrapped in a column wide enough to show them | 1,500 |
//! | rich text, runs of 1,100 and 400, wrapped | 1,100 and 400 |
//! | 25 lines of 60 digits, wrapped | 1,500 digits |

use super::*;
use std::io::Write;

const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// A one-sheet workbook whose row 1 holds `cells`; style 1 wraps text.
/// `shared_strings` is the body of `xl/sharedStrings.xml`, if any.
pub(super) fn workbook(
    sheet_head: &str,
    cells: &str,
    sheet_tail: &str,
    shared_strings: Option<&str>,
) -> Vec<u8> {
    let sst_type: &str = if shared_strings.is_some() {
        r#"<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>"#
    } else {
        ""
    };
    let sst_rel: String = if shared_strings.is_some() {
        format!(
            r#"<Relationship Id="rId3" Type="{REL_NS}/sharedStrings" Target="sharedStrings.xml"/>"#
        )
    } else {
        String::new()
    };
    let mut parts: Vec<(&str, String)> = vec![
        (
            "[Content_Types].xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>{sst_type}</Types>"#
            ),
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
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL_NS}/styles" Target="styles.xml"/>{sst_rel}</Relationships>"#
            ),
        ),
        (
            "xl/styles.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="{MAIN_NS}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/><family val="2"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment wrapText="1" vertical="top"/></xf></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#
            ),
        ),
        (
            "xl/worksheets/sheet1.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{MAIN_NS}" xmlns:r="{REL_NS}">{sheet_head}<sheetData><row r="1">{cells}</row></sheetData>{sheet_tail}<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"/></worksheet>"#
            ),
        ),
    ];
    if let Some(sst) = shared_strings {
        parts.push((
            "xl/sharedStrings.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="{MAIN_NS}" count="1" uniqueCount="1">{sst}</sst>"#
            ),
        ));
    }
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, body) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("writable entry");
        zip.write_all(body.as_bytes()).expect("writable entry body");
    }
    zip.finish().expect("finished zip").into_inner()
}

/// An inline-string A1 holding `text` in cell style `style`.
fn inline_a1(text: &str, style: u32) -> String {
    format!(
        r#"<c r="A1" s="{style}" t="inlineStr"><is><t xml:space="preserve">{text}</t></is></c>"#
    )
}

/// A shared-string A1 in cell style `style`.
fn shared_a1(style: u32) -> String {
    format!(r#"<c r="A1" s="{style}" t="s"><v>0</v></c>"#)
}

/// A rich-text shared string of one run per entry of `runs`.
fn rich_string(runs: &[String]) -> String {
    let runs: String = runs
        .iter()
        .map(|text| {
            format!(r#"<r><rPr><sz val="11"/><rFont val="Calibri"/></rPr><t xml:space="preserve">{text}</t></r>"#)
        })
        .collect();
    format!("<si>{runs}</si>")
}

/// The runs A1 prints, converted with `print_full_cell_text`.
fn a1_runs(data: &[u8], print_full_cell_text: bool) -> Vec<String> {
    let options = ConvertOptions {
        print_full_cell_text,
        ..ConvertOptions::default()
    };
    let (doc, _warnings) = XlsxParser.parse(data, &options).expect("workbook parses");
    let page: &SheetPage = get_sheet_page(&doc, 0);
    page.table.rows[0].cells[0]
        .content
        .iter()
        .flat_map(|block| match block {
            Block::Paragraph(paragraph) => {
                paragraph.runs.iter().map(|run| run.text.clone()).collect()
            }
            _ => Vec::new(),
        })
        .collect()
}

fn digits(count: usize) -> String {
    "0123456789".chars().cycle().take(count).collect()
}

/// Columns 255 characters wide, as wide as Excel allows.
const WIDE_A: &str = r#"<cols><col min="1" max="1" width="255" customWidth="1"/></cols>"#;

#[test]
fn test_unwrapped_cell_prints_its_first_1024_characters() {
    let data = workbook("", &inline_a1(&digits(3000), 0), "", None);
    assert_eq!(a1_runs(&data, false), vec![digits(1024)]);
}

#[test]
fn test_print_full_cell_text_prints_the_whole_unwrapped_text() {
    let data = workbook("", &inline_a1(&digits(3000), 0), "", None);
    assert_eq!(a1_runs(&data, true), vec![digits(3000)]);
}

#[test]
fn test_unwrapped_text_at_the_limit_prints_whole() {
    let data = workbook("", &inline_a1(&digits(1024), 0), "", None);
    assert_eq!(a1_runs(&data, false), vec![digits(1024)]);
}

#[test]
fn test_the_limit_counts_utf16_code_units() {
    // An emoji takes two code units, an accented letter one.
    let emoji: String = "\u{1F600}".repeat(10);
    let data = workbook(
        "",
        &inline_a1(&format!("{emoji}{}", digits(3000)), 0),
        "",
        None,
    );
    assert_eq!(
        a1_runs(&data, false),
        vec![format!("{emoji}{}", digits(1004))]
    );

    let accents: String = "\u{e9}".repeat(10);
    let data = workbook(
        "",
        &inline_a1(&format!("{accents}{}", digits(3000)), 0),
        "",
        None,
    );
    assert_eq!(
        a1_runs(&data, false),
        vec![format!("{accents}{}", digits(1014))]
    );
}

#[test]
fn test_an_astral_character_straddling_the_limit_is_left_out_whole() {
    let text: String = format!("{}\u{1F600}{}", digits(1023), digits(10));
    assert_eq!(unwrapped_run_printed_text(&text), digits(1023));
}

#[test]
fn test_line_feeds_count_toward_the_limit() {
    let text: String = vec!["5".repeat(99); 30].join("\n");
    let data = workbook("", &inline_a1(&text, 0), "", None);
    let printed: String = a1_runs(&data, false).concat();
    assert_eq!(printed.encode_utf16().count(), 1024);
    // The line feeds print on the line, as spaces.
    assert_eq!(printed.matches(' ').count(), 10);
    assert_eq!(printed.chars().filter(|ch| *ch == '5').count(), 1014);
}

#[test]
fn test_shared_strings_and_formula_results_are_cut_like_inline_text() {
    let sst: String = format!("<si><t>{}</t></si>", digits(3000));
    let data = workbook("", &shared_a1(0), "", Some(&sst));
    assert_eq!(a1_runs(&data, false), vec![digits(1024)]);

    let sevens: String = "7".repeat(3000);
    let formula: String = format!(r#"<c r="A1" t="str"><f>REPT("7",3000)</f><v>{sevens}</v></c>"#);
    let data = workbook("", &formula, "", None);
    assert_eq!(a1_runs(&data, false), vec!["7".repeat(1024)]);
}

#[test]
fn test_each_rich_text_run_is_cut_on_its_own() {
    let sst: String = rich_string(&["1".repeat(1500), "2".repeat(1500)]);
    let data = workbook("", &shared_a1(0), "", Some(&sst));
    assert_eq!(
        a1_runs(&data, false),
        vec!["1".repeat(1024), "2".repeat(1024)]
    );

    let sst: String = rich_string(&["1".repeat(600), "2".repeat(1000)]);
    let data = workbook("", &shared_a1(0), "", Some(&sst));
    assert_eq!(
        a1_runs(&data, false),
        vec!["1".repeat(600), "2".repeat(1000)]
    );
}

#[test]
fn test_a_merged_unwrapped_cell_is_cut_too() {
    let merge = r#"<mergeCells count="1"><mergeCell ref="A1:J1"/></mergeCells>"#;
    let data = workbook("", &inline_a1(&digits(3000), 0), merge, None);
    assert_eq!(a1_runs(&data, false), vec![digits(1024)]);
}

#[test]
fn test_a_wrapped_cell_prints_its_whole_text() {
    let data = workbook(WIDE_A, &inline_a1(&digits(1500), 1), "", None);
    assert_eq!(a1_runs(&data, false), vec![digits(1500)]);

    let sst: String = rich_string(&["1".repeat(1100), "2".repeat(400)]);
    let data = workbook(WIDE_A, &shared_a1(1), "", Some(&sst));
    assert_eq!(
        a1_runs(&data, false),
        vec!["1".repeat(1100), "2".repeat(400)]
    );

    let lines: String = vec!["5".repeat(60); 25].join("\n");
    let data = workbook(WIDE_A, &inline_a1(&lines, 1), "", None);
    assert_eq!(a1_runs(&data, false).concat(), lines);
}

/// The columns a parsed workbook prints, across every page, at
/// `--max-page-columns 0`.
fn printed_columns(data: &[u8], print_full_cell_text: bool) -> usize {
    let options = ConvertOptions {
        print_full_cell_text,
        max_page_columns: Some(0),
        ..ConvertOptions::default()
    };
    let (doc, _warnings) = XlsxParser.parse(data, &options).expect("workbook parses");
    doc.pages
        .iter()
        .map(|page| match page {
            Page::Sheet(sheet) => sheet.table.column_widths.len(),
            _ => 0,
        })
        .sum()
}

#[test]
fn test_only_the_printed_head_widens_the_inferred_range() {
    // 3,000 digits reach about 21,000pt; the 1,024 Excel prints, about
    // 7,200pt. The inferred range stops where the printed head ends.
    let data = workbook("", &inline_a1(&digits(3000), 0), "", None);
    let cut: usize = printed_columns(&data, false);
    let full: usize = printed_columns(&data, true);
    assert!(cut * 2 < full, "cut {cut} columns, full {full}");

    // Each rich-text run keeps its own 1,024, so two long runs reach about
    // twice as far as one plain value.
    let sst: String = rich_string(&["1".repeat(1500), "2".repeat(1500)]);
    let rich = workbook("", &shared_a1(0), "", Some(&sst));
    let rich_cut: usize = printed_columns(&rich, false);
    assert!(
        rich_cut * 2 > cut * 3,
        "rich {rich_cut} columns, plain {cut}"
    );
}

/// A rich-text shared string of `(bold, text)` runs in Verdana 11.
fn verdana_rich_string(runs: &[(bool, String)]) -> String {
    let runs: String = runs
        .iter()
        .map(|(bold, text)| {
            let bold: &str = if *bold { "<b/>" } else { "" };
            format!(r#"<r><rPr>{bold}<sz val="11"/><rFont val="Verdana"/></rPr><t xml:space="preserve">{text}</t></r>"#)
        })
        .collect();
    format!("<si>{runs}</si>")
}

#[test]
fn test_a_bold_run_reaches_as_far_as_its_bold_glyphs() {
    // Verdana's bold `a` is about 11% wider than its regular one. Excel on
    // Windows prints 600 bold and 400 regular `a`s on 15 Letter pages and
    // 1,000 regular ones on 14; pricing the bold run on the regular face
    // printed both on 14.
    let regular = workbook(
        "",
        &shared_a1(0),
        "",
        Some(&verdana_rich_string(&[(false, "a".repeat(1000))])),
    );
    let bold = workbook(
        "",
        &shared_a1(0),
        "",
        Some(&verdana_rich_string(&[
            (true, "a".repeat(600)),
            (false, "a".repeat(400)),
        ])),
    );
    let regular_columns: usize = printed_columns(&regular, false);
    let bold_columns: usize = printed_columns(&bold, false);
    // 600 × 11pt × the bold face's extra advance is several default columns.
    assert!(
        bold_columns >= regular_columns + 3,
        "bold {bold_columns} columns, regular {regular_columns}"
    );
}

#[test]
fn test_unwrapped_line_feeds_stay_on_one_spilling_line() {
    // Excel on Windows prints 30 lines of 99 digits in an unwrapped A1 as
    // one line across 13 Letter pages, as many as 1,024 digits without line
    // feeds; the line feeds draw as zero-width spaces. Breaking the line at
    // them printed one page.
    let lines: String = vec![digits(99); 30].join("\n");
    let data = workbook("", &inline_a1(&lines, 0), "", None);
    let printed: String = a1_runs(&data, false).concat();
    assert!(!printed.contains('\n'), "the line is not broken");
    assert_eq!(
        printed.matches(' ').count(),
        10,
        "1,024 units hold 10 breaks"
    );
    let plain = workbook("", &inline_a1(&digits(3000), 0), "", None);
    let with_breaks: usize = printed_columns(&data, false);
    let without: usize = printed_columns(&plain, false);
    assert!(
        with_breaks + 1 >= without && with_breaks <= without + 1,
        "line feeds {with_breaks} columns, plain {without}"
    );

    // A CR LF is one break, and a wrapped cell keeps its lines.
    let data = workbook("", &inline_a1("ab\r\ncd\nef", 0), "", None);
    assert_eq!(a1_runs(&data, false).concat(), "ab cd ef");
    let data = workbook("", &inline_a1("ab\ncd", 1), "", None);
    assert_eq!(a1_runs(&data, false).concat(), "ab\ncd");
}
