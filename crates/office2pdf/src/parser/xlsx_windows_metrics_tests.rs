use super::*;
use crate::config::{ConvertOptions, Layout};
use crate::ir::{Document, Page, SheetPage};
use crate::parser::Parser;
use std::io::Write;

/// How far a printed edge may sit from Windows Excel's.
const TOLERANCE_PT: f64 = 0.25;

const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// A one-sheet synthetic workbook whose only font is the Normal font
/// `family` at `size_pt`: `sheet_head` (`<sheetFormatPr>`, `<cols>`) and
/// `sheet_data` go into the worksheet. Letter portrait at Excel's default
/// margins with gridlines printed, as the Windows probes were.
fn workbook(family: &str, size_pt: f64, sheet_head: &str, sheet_data: &str) -> Vec<u8> {
    workbook_at_scale(family, size_pt, sheet_head, sheet_data, None)
}

fn workbook_at_scale(
    family: &str,
    size_pt: f64,
    sheet_head: &str,
    sheet_data: &str,
    scale: Option<u32>,
) -> Vec<u8> {
    workbook_with_formats(family, size_pt, sheet_head, sheet_data, scale, "", "")
}

/// [`workbook_at_scale`] with `num_fmts` (`<numFmt>` elements) declared and
/// `extra_xfs` (`<xf>` elements) appended to `cellXfs` after the default
/// style 0.
fn workbook_with_formats(
    family: &str,
    size_pt: f64,
    sheet_head: &str,
    sheet_data: &str,
    scale: Option<u32>,
    num_fmts: &str,
    extra_xfs: &str,
) -> Vec<u8> {
    workbook_on_paper(
        family, size_pt, sheet_head, sheet_data, scale, num_fmts, extra_xfs, 1,
    )
}

/// [`workbook_with_formats`] on the paper `paper_size` codes.
#[allow(clippy::too_many_arguments)]
fn workbook_on_paper(
    family: &str,
    size_pt: f64,
    sheet_head: &str,
    sheet_data: &str,
    scale: Option<u32>,
    num_fmts: &str,
    extra_xfs: &str,
    paper_size: u32,
) -> Vec<u8> {
    workbook_with_fonts(
        family, size_pt, "", sheet_head, sheet_data, scale, num_fmts, extra_xfs, paper_size,
    )
}

/// [`workbook_on_paper`] with `extra_fonts` after the Normal font, for an
/// `extra_xfs` style to name by `fontId` from 1.
#[allow(clippy::too_many_arguments)]
fn workbook_with_fonts(
    family: &str,
    size_pt: f64,
    extra_fonts: &str,
    sheet_head: &str,
    sheet_data: &str,
    scale: Option<u32>,
    num_fmts: &str,
    extra_xfs: &str,
    paper_size: u32,
) -> Vec<u8> {
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#;
    let root_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    );
    let workbook = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{MAIN_NS}" xmlns:r="{REL_NS}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#
    );
    let workbook_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL_NS}/styles" Target="styles.xml"/></Relationships>"#
    );
    let num_fmts_element: String = if num_fmts.is_empty() {
        String::new()
    } else {
        format!("<numFmts>{num_fmts}</numFmts>")
    };
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="{MAIN_NS}">{num_fmts_element}<fonts><font><sz val="{size_pt}"/><name val="{family}"/><family val="2"/></font>{extra_fonts}</fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>{extra_xfs}</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#
    );
    let scale_attr: String = scale.map_or(String::new(), |scale| format!(r#" scale="{scale}""#));
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{MAIN_NS}" xmlns:r="{REL_NS}">{sheet_head}<sheetData>{sheet_data}</sheetData><printOptions gridLines="1"/><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="{paper_size}" orientation="portrait"{scale_attr}/></worksheet>"#
    );
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, body) in [
        ("[Content_Types].xml", content_types.to_string()),
        ("_rels/.rels", root_rels),
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", workbook_rels),
        ("xl/styles.xml", styles),
        ("xl/worksheets/sheet1.xml", sheet),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("writable entry");
        zip.write_all(body.as_bytes()).expect("writable entry body");
    }
    zip.finish().expect("finished zip").into_inner()
}

fn inline_cell(reference: &str) -> String {
    format!(r#"<c r="{reference}" t="inlineStr"><is><t>x</t></is></c>"#)
}

fn sheet_pages(data: &[u8], layout: Layout) -> Vec<SheetPage> {
    let options = ConvertOptions {
        layout,
        ..Default::default()
    };
    let (doc, _warnings): (Document, _) = super::super::XlsxParser
        .parse(data, &options)
        .expect("synthetic workbook parses");
    doc.pages
        .into_iter()
        .map(|page| match page {
            Page::Sheet(sheet) => sheet,
            _ => panic!("expected only sheet pages"),
        })
        .collect()
}

/// The page's column edges from its grid origin.
fn column_edges(page: &SheetPage) -> Vec<f64> {
    edges(page.table.column_widths.iter().copied())
}

/// The page's row edges from its grid origin.
fn row_edges(page: &SheetPage) -> Vec<f64> {
    edges(
        page.table
            .rows
            .iter()
            .map(|row| row.height.expect("a fixed printed track")),
    )
}

fn edges(tracks: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut position: f64 = 0.0;
    let mut out: Vec<f64> = vec![0.0];
    for track in tracks {
        position += track;
        out.push(position);
    }
    out
}

fn assert_edges_match(label: &str, actual: &[f64], windows: &[f64]) {
    assert!(
        actual.len() >= windows.len(),
        "{label}: {} edges printed, Windows Excel prints {}: {actual:?}",
        actual.len(),
        windows.len()
    );
    for (index, (actual, windows)) in actual.iter().zip(windows).enumerate() {
        assert!(
            (actual - windows).abs() <= TOLERANCE_PT,
            "{label}: edge {index} at {actual:.3}pt, Windows Excel prints it at {windows:.2}pt"
        );
    }
}

fn probe_cols() -> String {
    let widths: [f64; 9] = [1.0, 3.0, 5.0, 8.43, 10.0, 12.0, 15.0, 20.0, 30.0];
    widths
        .iter()
        .enumerate()
        .map(|(index, width)| {
            let col = index + 1;
            format!(r#"<col min="{col}" max="{col}" width="{width}" customWidth="1"/>"#)
        })
        .collect()
}

/// Columns A:I at 1, 3, 5, 8.43, 10, 12, 15, 20 and 30 characters, then
/// default columns, text in A1 and K4.
fn column_probe(family: &str, size_pt: f64, default_row_height: f64) -> Vec<u8> {
    workbook(
        family,
        size_pt,
        &format!(
            r#"<sheetFormatPr defaultRowHeight="{default_row_height}"/><cols>{}</cols>"#,
            probe_cols()
        ),
        &format!(
            r#"<row r="1">{}</row><row r="4">{}</row>"#,
            inline_cell("A1"),
            inline_cell("K4")
        ),
    )
}

/// `(family, size, defaultRowHeight, page 1 edges, page 2 edges)`.
type ColumnCase = (&'static str, f64, f64, &'static [f64], &'static [f64]);

/// Column edges of the column probe on both of its pages, from the
/// gridlines of Windows Excel's export.
#[test]
fn windows_column_edges_match_windows_excel() {
    let cases: [ColumnCase; 3] = [
        (
            "Calibri",
            11.0,
            15.0,
            &[
                0.0, 5.64, 22.58, 50.78, 98.3, 154.73, 222.41, 307.03, 419.86,
            ],
            &[0.0, 169.25, 220.85, 272.47],
        ),
        (
            "Arial",
            10.0,
            12.75,
            &[0.0, 5.52, 22.1, 49.7, 96.26, 151.49, 217.73, 300.55, 410.98],
            &[0.0, 165.65, 216.17, 266.69],
        ),
        (
            "Aptos",
            11.0,
            15.0,
            &[
                0.0, 5.88, 23.54, 52.94, 102.14, 160.97, 231.53, 319.75, 437.38,
            ],
            &[0.0, 176.45, 229.37, 282.31],
        ),
    ];
    for (family, size_pt, default_row_height, page_1, page_2) in cases {
        let pages = sheet_pages(
            &column_probe(family, size_pt, default_row_height),
            Layout::Windows,
        );
        assert_eq!(
            pages.len(),
            2,
            "{family} {size_pt}: Windows Excel prints 2 pages"
        );
        assert_edges_match(
            &format!("{family} {size_pt} page 1"),
            &column_edges(&pages[0]),
            page_1,
        );
        assert_edges_match(
            &format!("{family} {size_pt} page 2"),
            &column_edges(&pages[1]),
            page_2,
        );
    }
}

/// With no `<sheetFormatPr>`, Windows Excel prices default columns on the
/// same 8-character base as with one, not Excel for Mac's 10, and prints a
/// row the sheet does not write at a scaled 15pt.
#[test]
fn windows_default_columns_without_sheet_format_properties_match_windows_excel() {
    let cases: [(&str, f64, &[f64], &[f64]); 3] = [
        (
            "Calibri",
            11.0,
            &[
                0.0, 51.62, 103.22, 154.85, 206.45, 258.05, 309.67, 361.27, 412.9, 464.5,
            ],
            &[0.0, 14.52, 29.06, 43.58],
        ),
        (
            "Arial",
            10.0,
            &[
                0.0, 50.54, 101.06, 151.61, 202.13, 252.65, 303.19, 353.71, 404.26, 454.78, 505.3,
            ],
            &[0.0, 12.36, 26.9, 39.26],
        ),
        (
            "Aptos",
            11.0,
            &[
                0.0, 52.94, 105.86, 158.81, 211.73, 264.65, 317.59, 370.51, 423.46, 476.38,
            ],
            &[0.0, 15.24, 30.5, 45.74],
        ),
    ];
    for (family, size_pt, columns, rows) in cases {
        let data = workbook(
            family,
            size_pt,
            "",
            &format!(
                r#"<row r="1">{}</row><row r="3">{}</row>"#,
                inline_cell("A1"),
                inline_cell("L3")
            ),
        );
        let pages = sheet_pages(&data, Layout::Windows);
        assert_eq!(
            pages.len(),
            2,
            "{family} {size_pt}: Windows Excel prints 2 pages"
        );
        assert_edges_match(
            &format!("{family} {size_pt} columns"),
            &column_edges(&pages[0]),
            columns,
        );
        assert_edges_match(
            &format!("{family} {size_pt} rows"),
            &row_edges(&pages[0]),
            rows,
        );
    }
}

/// Three automatic rows, then three custom rows at each of eleven heights:
/// every row edge of the first page, from Windows Excel's gridlines.
#[test]
fn windows_row_edges_match_windows_excel() {
    let heights: [f64; 11] = [
        5.0, 10.0, 12.75, 14.4, 15.0, 15.75, 18.0, 20.0, 24.0, 30.0, 45.5,
    ];
    let mut rows = String::new();
    let mut row: u32 = 1;
    for _ in 0..3 {
        rows += &format!(
            r#"<row r="{row}">{}</row>"#,
            inline_cell(&format!("A{row}"))
        );
        row += 1;
    }
    for height in heights {
        for _ in 0..3 {
            rows += &format!(
                r#"<row r="{row}" ht="{height}" customHeight="1">{}</row>"#,
                inline_cell(&format!("A{row}"))
            );
            row += 1;
        }
    }
    let cases: [(&str, f64, &[f64]); 2] = [
        (
            "Calibri",
            11.0,
            &[
                0.0, 14.52, 29.06, 43.58, 48.38, 53.18, 57.98, 67.58, 77.18, 86.78, 99.02, 111.26,
                123.5, 137.42, 151.34, 165.26, 179.78, 194.33, 208.85, 224.09, 239.33, 254.57,
                271.97, 289.37, 306.77, 326.09, 345.41, 364.75, 387.91, 411.07, 434.23, 463.27,
                492.31, 521.35, 565.42, 609.46, 653.5,
            ],
        ),
        (
            "Aptos",
            11.0,
            &[
                0.0, 15.24, 30.5, 45.74, 50.78, 55.82, 60.86, 70.94, 81.02, 91.1, 104.06, 117.02,
                129.98, 144.62, 159.26, 173.9, 189.14, 204.41, 219.65, 235.61, 251.57, 267.53,
                285.77, 304.01, 322.25, 342.53, 362.83, 383.11, 407.47, 431.83, 456.19, 486.67,
                517.15, 547.66, 593.86, 640.06,
            ],
        ),
    ];
    for (family, size_pt, windows) in cases {
        let data = workbook(
            family,
            size_pt,
            r#"<sheetFormatPr defaultRowHeight="15"/>"#,
            &rows,
        );
        let pages = sheet_pages(&data, Layout::Windows);
        assert_edges_match(
            &format!("{family} {size_pt} rows"),
            &row_edges(&pages[0]),
            windows,
        );
    }
}

/// Default row pitch for Normal fonts at several sizes: 30 rows with no `ht`
/// anywhere, each at the pitch Windows Excel prints.
#[test]
fn windows_default_row_pitch_matches_windows_excel() {
    let cases: [(&str, f64, f64); 19] = [
        ("Calibri", 8.0, 10.80),
        ("Calibri", 9.0, 11.88),
        ("Calibri", 10.0, 13.08),
        ("Calibri", 11.0, 14.52),
        ("Calibri", 12.0, 15.60),
        ("Calibri", 14.0, 18.00),
        ("Calibri", 16.0, 20.52),
        ("Arial", 10.0, 12.36),
        ("Arial", 12.0, 14.76),
        ("Aptos", 11.0, 15.24),
        ("Times New Roman", 11.0, 13.92),
        ("Verdana", 10.0, 12.96),
        // Issue #2727.
        ("Arial Narrow", 11.0, 13.92),
        ("Century Gothic", 9.0, 11.88),
        ("Comic Sans MS", 16.0, 24.72),
        ("Malgun Gothic", 11.0, 16.68),
        ("맑은 고딕", 11.0, 16.68),
        ("Trebuchet MS", 10.0, 13.56),
        ("Trebuchet MS", 11.0, 14.88),
    ];
    let rows: String = (1..=30)
        .map(|row| {
            format!(
                r#"<row r="{row}">{}</row>"#,
                inline_cell(&format!("A{row}"))
            )
        })
        .collect();
    for (family, size_pt, pitch_pt) in cases {
        let data = workbook(
            family,
            size_pt,
            r#"<sheetFormatPr defaultRowHeight="15"/>"#,
            &rows,
        );
        let pages = sheet_pages(&data, Layout::Windows);
        let windows: Vec<f64> = (0..=30).map(|row| f64::from(row) * pitch_pt).collect();
        assert_edges_match(
            &format!("{family} {size_pt}"),
            &row_edges(&pages[0]),
            &windows,
        );
    }
}

/// A taller cell font raises an automatic row to that face's screen row,
/// scaled to the printer by the Normal font (Windows Excel: 151, 187, 254
/// and 187 device units under a Calibri 11 Normal font).
#[test]
fn windows_rows_grow_to_a_taller_cell_font() {
    let metrics: WindowsFontMetrics = font_metrics("Calibri", 11.0);
    for (family, size_pt, windows_pt) in [
        ("Calibri", 14.0, 18.12),
        ("Calibri", 18.0, 22.44),
        ("Calibri", 24.0, 30.48),
        ("Arial", 18.0, 22.44),
    ] {
        let printed: f64 =
            metrics.printed_row_pt(font_metrics(family, size_pt).screen_row_pt(), 1.0);
        assert!(
            (printed - windows_pt).abs() < 0.01,
            "{family} {size_pt} under Calibri 11: {printed:.3}pt, Windows Excel {windows_pt}pt"
        );
    }
}

/// At a print scale, Excel rounds each scaled track to a whole device unit.
/// The sheet's tracks are already at the scale; edges at 75% from Windows
/// Excel's gridlines.
#[test]
fn windows_tracks_round_at_the_print_scale() {
    let mut rows = String::new();
    let mut row: u32 = 1;
    for _ in 0..3 {
        rows += &format!(
            r#"<row r="{row}">{}</row>"#,
            inline_cell(&format!("A{row}"))
        );
        row += 1;
    }
    for height in [10.0, 15.0, 20.0, 30.0] {
        for _ in 0..3 {
            rows += &format!(
                r#"<row r="{row}" ht="{height}" customHeight="1">{}</row>"#,
                inline_cell(&format!("A{row}"))
            );
            row += 1;
        }
    }
    rows += &format!(
        r#"<row r="{row}">{}</row>"#,
        inline_cell(&format!("K{row}"))
    );
    let data = workbook_at_scale(
        "Calibri",
        11.0,
        &format!(
            r#"<sheetFormatPr defaultRowHeight="15"/><cols>{}</cols>"#,
            probe_cols()
        ),
        &rows,
        Some(75),
    );
    let pages = sheet_pages(&data, Layout::Windows);
    assert_edges_match(
        "75% columns",
        &column_edges(&pages[0]),
        &[
            0.0, 4.2, 16.94, 38.06, 73.7, 116.06, 166.85, 230.33, 314.95, 441.94,
        ],
    );
    assert_edges_match(
        "75% rows",
        &row_edges(&pages[0]),
        &[
            0.0, 10.92, 21.84, 32.78, 39.98, 47.18, 54.38, 65.3, 76.22, 87.14, 101.66, 116.18,
            130.7, 152.54, 174.38, 196.25, 207.17,
        ],
    );
}

/// Without `Layout::Windows` nothing moves: the Calibri 11 column probe
/// keeps Excel for Mac's whole-point widths and 14pt rows.
#[test]
fn mac_layout_keeps_the_mac_metrics() {
    let pages = sheet_pages(&column_probe("Calibri", 11.0, 15.0), Layout::Mac);
    assert_eq!(pages[0].table.column_widths[..4], [6.0, 18.0, 30.0, 51.0]);
    assert_eq!(pages[0].table.rows[0].height, Some(14.0));
}

/// The digit-width rule for unmeasured faces and sizes reproduces a
/// measured entry the face's hinting does not move.
#[test]
fn derived_digit_widths_follow_the_measured_rule() {
    let derived: WindowsFontMetrics = derived_font_metrics("Calibri", 14.0);
    let measured: WindowsFontMetrics = font_metrics("Calibri", 14.0);
    assert_eq!(derived.screen_digit_px, measured.screen_digit_px);
    assert_eq!(derived.printer_digit_units, measured.printer_digit_units);
}

/// Windows Excel starts the grid 0.54pt inside the stated left and top
/// margins and keeps 0.48pt for its frame past the far edges, without
/// flooring the margins to whole points as Excel for Mac does.
#[test]
fn windows_grid_sits_inside_the_stated_margins() {
    let pages = sheet_pages(&column_probe("Calibri", 11.0, 15.0), Layout::Windows);
    let margins = pages[0].margins;
    for (edge, actual, windows) in [
        ("left", margins.left, 50.94),
        ("top", margins.top, 54.54),
        ("right", margins.right, 50.76),
        ("bottom", margins.bottom, 54.36),
    ] {
        assert!(
            (actual - windows).abs() < 1e-9,
            "{edge} margin {actual}, Windows grid edge {windows}"
        );
    }
    let mac = sheet_pages(&column_probe("Calibri", 11.0, 15.0), Layout::Mac);
    assert_eq!(mac[0].margins.left, 50.0);
    assert_eq!(mac[0].margins.top, 54.0);
}

/// Nine 64px Calibri 11 columns and a tenth of 56 or 57px: 4246 and 4253
/// device units of a 4260-unit printable width. Windows Excel keeps the
/// tenth column on the first page at 56px and moves it to the second at
/// 57px, because the grid inset and frame take their room too.
#[test]
fn windows_column_fit_counts_the_grid_inset_and_frame() {
    for (last_width, page_1_columns) in [(7.9296875, 10), (8.07421875, 9)] {
        let mut cols: String = (1..=9)
            .map(|col| {
                format!(r#"<col min="{col}" max="{col}" width="9.07421875" customWidth="1"/>"#)
            })
            .collect();
        cols += &format!(r#"<col min="10" max="10" width="{last_width}" customWidth="1"/>"#);
        let data = workbook(
            "Calibri",
            11.0,
            &format!(r#"<sheetFormatPr defaultRowHeight="15"/><cols>{cols}</cols>"#),
            &format!(
                r#"<row r="1">{}</row><row r="3">{}</row>"#,
                inline_cell("A1"),
                inline_cell("L3")
            ),
        );
        let pages = sheet_pages(&data, Layout::Windows);
        assert_eq!(
            pages[0].table.column_widths.len(),
            page_1_columns,
            "tenth column {last_width} characters wide"
        );
    }
}

/// Windows Excel prints ISO A paper on its printer's 600-dpi device-unit
/// box: its A4 exports are 595.32 x 841.92pt (4961 x 7016 units), A3
/// 841.92 x 1190.52pt and A6 297.6 x 419.52pt, where Excel for Mac rounds to
/// whole points (595 x 842pt for A4, issue #1730).
#[test]
fn windows_iso_paper_prints_on_the_device_unit_box() {
    for (code, windows, mac) in [
        (8, (841.92, 1190.52), (842.0, 1191.0)),
        (9, (595.32, 841.92), (595.0, 842.0)),
        (11, (419.52, 595.32), (420.0, 595.0)),
    ] {
        let data = workbook_on_paper(
            "Calibri",
            11.0,
            r#"<sheetFormatPr defaultRowHeight="15"/>"#,
            &format!(r#"<row r="1">{}</row>"#, inline_cell("A1")),
            None,
            "",
            "",
            code,
        );
        for (layout, (width, height)) in [(Layout::Windows, windows), (Layout::Mac, mac)] {
            let size = sheet_pages(&data, layout)[0].size;
            assert!(
                (size.width - width).abs() < 1e-9 && (size.height - height).abs() < 1e-9,
                "paperSize {code} under {layout:?}: {}x{}, expected {width}x{height}",
                size.width,
                size.height
            );
        }
    }
}

/// Nine 64px Calibri 11 columns and a 36px tenth total 4112 device units.
/// On Windows Excel's A4 box at 0.7in margins that leaves room for the grid
/// inset and frame (4121 - 8.5 units), so all ten print on page 1; on the
/// whole-point 595pt box (4118.3 units) the tenth would move to a second page.
#[test]
fn windows_a4_column_fit_uses_the_device_unit_page_width() {
    let mut cols: String = (1..=9)
        .map(|col| format!(r#"<col min="{col}" max="{col}" width="9.07421875" customWidth="1"/>"#))
        .collect();
    cols += r#"<col min="10" max="10" width="5.140625" customWidth="1"/>"#;
    let data = workbook_on_paper(
        "Calibri",
        11.0,
        &format!(r#"<sheetFormatPr defaultRowHeight="15"/><cols>{cols}</cols>"#),
        &format!(
            r#"<row r="1">{}{}</row>"#,
            inline_cell("A1"),
            inline_cell("J1")
        ),
        None,
        "",
        "",
        9,
    );
    let pages = sheet_pages(&data, Layout::Windows);
    assert_eq!(
        pages.len(),
        1,
        "all ten columns fit Windows Excel's A4 page"
    );
    assert_eq!(pages[0].table.column_widths.len(), 10);
}

/// Ten Calibri 11 columns of the given pixel widths on A4 at 0.7in side
/// margins: Windows Excel keeps all ten on page 1 when they total 4113
/// device units and moves the tenth to page 2 at 4114 (4121 printable).
#[test]
fn windows_a4_column_fit_matches_windows_excel() {
    for (widths, page_1_columns) in [
        (
            [
                6.21875, 11.21875, 6.359375, 6.21875, 12.359375, 8.359375, 6.21875, 7.21875,
                10.9296875, 11.7890625,
            ],
            10,
        ),
        (
            [
                11.9296875,
                6.359375,
                8.21875,
                12.64453125,
                8.359375,
                6.9296875,
                10.21875,
                4.21875,
                5.21875,
                12.7890625,
            ],
            9,
        ),
    ] {
        let cols: String = widths
            .iter()
            .enumerate()
            .map(|(index, width)| {
                let col = index + 1;
                format!(r#"<col min="{col}" max="{col}" width="{width}" customWidth="1"/>"#)
            })
            .collect();
        let data = workbook_on_paper(
            "Calibri",
            11.0,
            &format!(r#"<sheetFormatPr defaultRowHeight="15"/><cols>{cols}</cols>"#),
            &format!(
                r#"<row r="1">{}{}</row>"#,
                inline_cell("A1"),
                inline_cell("J1")
            ),
            None,
            "",
            "",
            9,
        );
        let pages = sheet_pages(&data, Layout::Windows);
        assert_eq!(
            pages[0].table.column_widths.len(),
            page_1_columns,
            "columns {widths:?}"
        );
    }
}

/// Fifty 15pt Calibri 11 rows (121 device units each) and a last row of
/// `last_units` on A4 at 0.75in top and bottom margins (6116 printable
/// units): by the probes' 7-8 unit reserve, 6108 units fit one page and 6109
/// need two.
#[test]
fn windows_a4_row_fit_keeps_the_measured_reserve() {
    for (last_units, pages) in [(58.0, 1), (59.0, 2)] {
        let last_ht: f64 = (last_units + 0.5) * 15.0 / 121.0;
        let mut rows: String = (1..=50)
            .map(|row| {
                format!(
                    r#"<row r="{row}" ht="15" customHeight="1">{}</row>"#,
                    inline_cell(&format!("A{row}"))
                )
            })
            .collect();
        rows += &format!(
            r#"<row r="51" ht="{last_ht:.4}" customHeight="1">{}</row>"#,
            inline_cell("A51")
        );
        let data = workbook_on_paper(
            "Calibri",
            11.0,
            r#"<sheetFormatPr defaultRowHeight="15"/>"#,
            &rows,
            None,
            "",
            "",
            9,
        );
        let options = ConvertOptions {
            layout: Layout::Windows,
            ..Default::default()
        };
        let count = crate::convert_bytes(&data, crate::config::Format::Xlsx, &options)
            .expect("converts")
            .metrics
            .expect("metrics")
            .page_count;
        assert_eq!(count, pages, "last row {last_units} units");
    }
}

/// Windows Excel prints an auto row whose wrapped cell takes `n` lines at
/// least at `n` of the row's one-line tracks: wrapped, centred Calibri 11 cells in a
/// 12-character column under a Calibri 11 Normal font print 29.04, 43.56 and
/// 58.08pt rows (242, 363 and 484 device units) for two, three and four lines,
/// whatever height the row caches.
#[test]
fn windows_wrapped_auto_row_prints_whole_line_tracks() {
    let styles_xf: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="center" wrapText="1"/></xf>"#;
    let mut rows: String = String::new();
    let texts: [&str; 3] = [
        "aaaa bbbb cccc dddd",
        "aaaa bbbb cccc dddd eeee ffff",
        "aaaa bbbb cccc dddd eeee ffff gggg hhhh",
    ];
    for (index, text) in texts.iter().enumerate() {
        let row: usize = index + 1;
        rows += &format!(
            r#"<row r="{row}"><c r="A{row}" s="1" t="inlineStr"><is><t>{text}</t></is></c></row>"#
        );
    }
    rows += r#"<row r="4"><c r="A4" s="2" t="inlineStr"><is><t>aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk</t></is></c></row>"#;
    let styles_xf: String = format!(
        r#"{styles_xf}<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1" applyAlignment="1"><alignment horizontal="center" wrapText="1"/></xf>"#
    );
    let data = workbook_with_fonts(
        "Calibri",
        11.0,
        r#"<font><sz val="9"/><name val="Calibri"/><family val="2"/></font>"#,
        r#"<sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="12" customWidth="1"/></cols>"#,
        &rows,
        None,
        "",
        &styles_xf,
        1,
    );
    let pages = sheet_pages(&data, Layout::Windows);
    let heights: Vec<Option<f64>> = pages[0]
        .table
        .rows
        .iter()
        .map(|row| row.minimum_height)
        .collect();
    for (row, windows_pt) in [(0, 29.04), (1, 43.56), (2, 58.08)] {
        assert!(
            pages[0].table.rows[row].height.is_none(),
            "its text still grows it"
        );
        let height = heights[row].expect("a wrapped Windows auto row has a floor");
        assert!(
            (height - windows_pt).abs() < 0.01,
            "row {} prints {height}pt, Windows Excel {windows_pt}pt",
            row + 1
        );
    }
    // A smaller face's lines stack on its own screen row (Calibri 9's 16
    // pixels), printed as a row height is (issue #2669), and one pixel up on
    // the baseline of the row's Normal-font columns: 33, 49 and 65 pixels for
    // two, three and four lines (issue #2741).
    let calibri_9_floor: f64 = heights[3].expect("a wrapped Calibri 9 row has a floor too");
    let units: f64 = (calibri_9_floor * 600.0 / 72.0).round();
    assert!(
        (2..10).any(|lines: u32| units == (f64::from(lines * 16 + 1) * 121.0 / 20.0 + 0.1).floor()),
        "row 4 floors at {calibri_9_floor}pt, not whole 16-pixel Calibri 9 lines and a pixel"
    );
    let mac = sheet_pages(&data, Layout::Mac);
    assert!(
        mac[0].table.rows[0].height.is_none(),
        "Mac keeps content-sized rows"
    );
}

/// A print scale shrinks a wrapped auto row's floor with the rest of the
/// sheet. Left at full size, a sheet printing at 66% kept its wrapped rows at
/// their unscaled heights and printed about 30 rows a page where Windows
/// Excel prints 45.
#[test]
fn windows_wrapped_auto_row_floor_follows_the_print_scale() {
    let styles_xf: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="center" wrapText="1"/></xf>"#;
    let rows: &str =
        r#"<row r="1"><c r="A1" s="1" t="inlineStr"><is><t>aaaa bbbb cccc dddd</t></is></c></row>"#;
    let floor = |scale: Option<u32>| -> f64 {
        let data = workbook_on_paper(
            "Calibri",
            11.0,
            r#"<sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="12" customWidth="1"/></cols>"#,
            rows,
            scale,
            "",
            styles_xf,
            1,
        );
        sheet_pages(&data, Layout::Windows)[0].table.rows[0]
            .minimum_height
            .expect("a wrapped Windows auto row has a floor")
    };
    let unscaled: f64 = floor(None);
    assert!((unscaled - 29.04).abs() < 0.01, "unscaled floor {unscaled}");
    let scaled: f64 = floor(Some(50));
    assert!(
        // Windows measures the scaled sheet's tracks in its own device
        // units, so the floor lands near, not on, half the unscaled one.
        (scaled - unscaled * 0.5).abs() < 0.5,
        "floor at 50% is {scaled}pt"
    );
}

/// A wrapped Normal-font cell stacks its lines on the Normal font's track
/// even when another cell of the row is set in a taller font: two lines of
/// Calibri 11 beside a one-line Calibri 16 cell floor the row at two Calibri 11
/// tracks, not two Calibri 16 ones (issue #2609's rule, which doubled such
/// rows and pushed the sheet's later rows down a page), and the two pixels
/// Calibri 16's deeper descent raises them: Windows Excel prints 254 device
/// units, 30.48pt (issue #2741).
#[test]
fn windows_wrapped_auto_row_counts_normal_tracks_beside_a_taller_font() {
    let styles_xf: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="center" wrapText="1"/></xf><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/>"#;
    let rows: &str = r#"<row r="1"><c r="A1" s="1" t="inlineStr"><is><t>aaaa bbbb cccc dddd</t></is></c><c r="B1" s="2" t="inlineStr"><is><t>x</t></is></c></row>"#;
    let data = workbook_with_fonts(
        "Calibri",
        11.0,
        r#"<font><sz val="16"/><name val="Calibri"/><family val="2"/></font>"#,
        r#"<sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="12" customWidth="1"/></cols>"#,
        rows,
        None,
        "",
        styles_xf,
        1,
    );
    let pages = sheet_pages(&data, Layout::Windows);
    let floor: f64 = pages[0].table.rows[0]
        .minimum_height
        .expect("a wrapped Windows auto row has a floor");
    assert!(
        (floor - 30.48).abs() < 0.01,
        "two Calibri 11 lines floor the row at 30.48pt, got {floor}pt"
    );
}

/// Windows Excel's pen starts `ceil(P / 4) + 3.5` device units right of the
/// column's left gridline, P the cell font's printed digit width: 1.86pt
/// for Calibri 11 where Excel for Mac insets 3pt.
#[test]
fn windows_cell_text_insets_match_windows_excel() {
    for (family, size_pt, windows_units) in [
        ("Calibri", 8.0, 12.5),
        ("Calibri", 11.0, 15.5),
        ("Calibri", 36.0, 41.5),
        ("Arial", 10.0, 15.5),
        ("Arial", 36.0, 45.5),
        ("Aptos", 11.0, 16.5),
        ("Verdana", 20.0, 30.5),
    ] {
        let inset_pt: f64 = cell_left_inset_pt(family, size_pt);
        assert!(
            (inset_pt - windows_units * 0.12).abs() < 1e-9,
            "{family} {size_pt}: {inset_pt}pt"
        );
    }
}

/// A Windows-layout sheet hands the renderer Windows's seat and insets; a
/// Mac one keeps the Mac seat and its whole-point insets.
#[test]
fn windows_layout_selects_the_windows_cell_seat() {
    let data = column_probe("Calibri", 11.0, 15.0);
    let windows = sheet_pages(&data, Layout::Windows);
    assert!(windows[0].table.seats_on_windows_descent);
    let padding = windows[0]
        .table
        .default_cell_padding
        .expect("sheet padding");
    assert!((padding.left - 1.86).abs() < 1e-9, "{padding:?}");
    assert!((padding.right - 1.86).abs() < 1e-9, "{padding:?}");
    let mac = sheet_pages(&data, Layout::Mac);
    assert!(!mac[0].table.seats_on_windows_descent);
    let padding = mac[0].table.default_cell_padding.expect("sheet padding");
    assert_eq!((padding.left, padding.right), (3.0, 2.0));
}

/// The text of every cell in the page's first row, left to right.
fn first_row_texts(page: &SheetPage) -> Vec<String> {
    page.table.rows[0]
        .cells
        .iter()
        .map(|cell| {
            cell.content
                .iter()
                .filter_map(|block| match block {
                    crate::ir::Block::Paragraph(paragraph) => Some(
                        paragraph
                            .runs
                            .iter()
                            .map(|run| run.text.as_str())
                            .collect::<String>(),
                    ),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

/// A Calibri 11 sheet whose row 1 holds `value` in style 1 (`num_fmt_id`)
/// in columns `widths_px` screen pixels wide.
fn numeric_fit_probe(value: f64, num_fmt_id: u32, widths_px: &[u32]) -> Vec<u8> {
    numeric_fit_probe_at_scale(value, num_fmt_id, widths_px, None)
}

fn numeric_fit_probe_at_scale(
    value: f64,
    num_fmt_id: u32,
    widths_px: &[u32],
    scale: Option<u32>,
) -> Vec<u8> {
    // The stored width that is exactly `px` pixels at Calibri 11's 7px digit.
    let width_chars = |px: u32| (f64::from(px * 256).div_euclid(7.0) + 1.0 - 18.0) / 256.0;
    let cols: String = widths_px
        .iter()
        .enumerate()
        .map(|(index, px)| {
            let col = index + 1;
            let width = width_chars(*px);
            format!(r#"<col min="{col}" max="{col}" width="{width}" customWidth="1"/>"#)
        })
        .collect();
    let cells: String = (0..widths_px.len())
        .map(|index| {
            let reference = format!("{}1", char::from(b'A' + index as u8));
            format!(r#"<c r="{reference}" s="1"><v>{value}</v></c>"#)
        })
        .collect();
    workbook_with_formats(
        "Calibri",
        11.0,
        &format!("<cols>{cols}</cols>"),
        &format!(r#"<row r="1">{cells}</row>"#),
        scale,
        r#"<numFmt numFmtId="164" formatCode="dd/mm/yyyy"/>"#,
        &format!(
            r#"<xf numFmtId="{num_fmt_id}" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>"#
        ),
    )
}

fn windows_first_row(data: &[u8]) -> Vec<String> {
    first_row_texts(&sheet_pages(data, Layout::Windows)[0])
}

/// Windows Excel prints a dd/mm/yyyy date in a Calibri 11 column of 72
/// screen pixels and hashes it at 71: the date's 448 device units fit 483
/// less the 31-unit insets plus one, and not 477 (issue #2517). Excel for
/// Mac's whole-point glyph widths would hash it at both.
#[test]
fn windows_layout_fits_a_date_in_printer_units() {
    let texts = windows_first_row(&numeric_fit_probe(45678.0, 164, &[72, 71]));
    assert_eq!(texts, ["21/01/2025", "#########"]);
}

/// Five digits fit 40 pixels and not 39; the hashes fill whole `#` advances.
#[test]
fn windows_layout_fits_fixed_format_digits_in_printer_units() {
    let texts = windows_first_row(&numeric_fit_probe(12345.0, 1, &[40, 39, 25, 24]));
    assert_eq!(texts, ["12345", "#####", "###", "##"]);
}

/// General shortens with every character priced as a digit, and falls back
/// to the shortest form's own glyph widths before hashing: Windows Excel
/// prints 1234.56789 as 1234.6 at 47 pixels and 1235 at 46, and 123456 as
/// 1E+05 at 39 pixels and hashes at 38.
#[test]
fn windows_layout_shortens_general_numbers_in_printer_units() {
    let decimals = windows_first_row(&numeric_fit_probe(1234.56789, 0, &[47, 46, 75, 74]));
    assert_eq!(decimals, ["1234.6", "1235", "1234.56789", "1234.5679"]);
    let integers = windows_first_row(&numeric_fit_probe(123456.0, 0, &[47, 46, 39, 38]));
    assert_eq!(integers, ["123456", "1E+05", "1E+05", "####"]);
}

/// Windows' "Roman" vector font, which no bundled face carries, prices its
/// digits on GDI's own advances: 8, 48 and 476 at 16, 100 and 1000 ppem.
#[test]
fn roman_vector_font_digits_take_gdi_advances() {
    let metrics = font_metrics("Roman", 12.0);
    assert_eq!(metrics.screen_digit_px, 8.0);
    assert_eq!(metrics.printer_digit_units, 48.0);
}

/// At a 92% print scale Windows Excel realises Calibri 11 at 84 device units
/// and the 71-pixel column at 439, so the date that hashes at 100% fits.
#[test]
fn windows_layout_fits_numbers_at_the_scaled_font() {
    let texts = windows_first_row(&numeric_fit_probe_at_scale(
        45678.0,
        164,
        &[71, 70],
        Some(92),
    ));
    assert_eq!(texts, ["21/01/2025", "#########"]);
}

/// Aptos Narrow, the Normal font of new workbooks in current Excel, prints
/// its default rows on Aptos's track: Windows Excel exports of one-factor
/// Aptos Narrow 8, 10, 11, 12, 14, 16 and 20 workbooks space their rows 95,
/// 116, 127, 137, 159, 180 and 225 device units apart, Aptos's measured rows
/// exactly. Deriving them from a fallback pitch printed Aptos Narrow 11 rows
/// at 14.40pt where Excel prints 15.24pt, three rows a page too many.
#[test]
fn aptos_narrow_rows_take_aptos_measured_track() {
    for (size_pt, units) in [
        (8.0, 95.0),
        (10.0, 116.0),
        (11.0, 127.0),
        (12.0, 137.0),
        (14.0, 159.0),
        (16.0, 180.0),
        (20.0, 225.0),
    ] {
        let narrow = font_metrics("Aptos Narrow", size_pt);
        let aptos = font_metrics("Aptos", size_pt);
        assert_eq!(narrow.printer_row_units, units, "Aptos Narrow {size_pt}");
        assert_eq!(
            narrow.screen_row_px, aptos.screen_row_px,
            "Aptos Narrow {size_pt}"
        );
    }
}

/// Aptos Narrow's columns print on Calibri's: at 11pt its screen digit is 7
/// pixels, not the 8 its advance rounds to (issue #2722).
#[test]
fn aptos_narrow_columns_match_windows_excel() {
    for (size_pt, default_pt, fifteen_chars_pt) in [(11.0, 51.6, 84.6), (12.0, 55.08, 91.8)] {
        let data = workbook(
            "Aptos Narrow",
            size_pt,
            r#"<cols><col min="2" max="2" width="15" customWidth="1"/></cols>"#,
            &format!(
                "<row r=\"1\">{}{}{}</row>",
                inline_cell("A1"),
                inline_cell("B1"),
                inline_cell("C1")
            ),
        );
        let page: &SheetPage = &sheet_pages(&data, Layout::Windows)[0];
        assert_edges_match(
            &format!("Aptos Narrow {size_pt}"),
            &column_edges(page)[..3],
            &[0.0, default_pt, default_pt + fifteen_chars_pt],
        );
    }
}

/// A Normal font Windows does not have prices the grid on Windows Excel's
/// stand-in: default and 15-character columns, and auto rows, read off its
/// exports (issue #2721).
#[test]
fn a_missing_normal_font_prices_the_grid_on_its_stand_in() {
    for (family, default_pt, fifteen_chars_pt, row_pt) in [
        ("Carlito", 55.08, 91.8, 13.68),
        ("Liberation Sans", 55.08, 91.8, 13.68),
        ("Roboto", 51.6, 84.6, 14.52),
        ("Lucida Sans Typewriter", 51.6, 84.6, 14.52),
    ] {
        let data = workbook(
            family,
            11.0,
            r#"<sheetFormatPr defaultRowHeight="15"/><cols><col min="2" max="2" width="15" customWidth="1"/></cols>"#,
            &format!(
                "<row r=\"3\">{}{}</row>",
                inline_cell("A3"),
                inline_cell("C3")
            ),
        );
        let page: &SheetPage = &sheet_pages(&data, Layout::Windows)[0];
        assert_edges_match(
            family,
            &column_edges(page)[..3],
            &[0.0, default_pt, default_pt + fifteen_chars_pt],
        );
        assert_edges_match(family, &row_edges(page)[..3], &[0.0, row_pt, 2.0 * row_pt]);
    }
}

/// `data` without its `xl/styles.xml`.
fn without_stylesheet(data: &[u8]) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).expect("a zip");
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let entry = archive.by_index(index).expect("readable entry");
        if entry.name().is_ok_and(|name| name != "xl/styles.xml") {
            zip.raw_copy_file(entry).expect("copied entry");
        }
    }
    zip.finish().expect("finished zip").into_inner()
}

/// Windows Excel prints a package with no stylesheet part in the Normal font
/// of a new workbook: rows of 127 units, in Aptos Narrow.
#[test]
fn a_workbook_without_a_stylesheet_prints_in_aptos_narrow() {
    let rows = format!(
        r#"<row r="1">{}</row><row r="2">{}</row>"#,
        inline_cell("A1"),
        inline_cell("A2")
    );
    let data = without_stylesheet(&workbook("Calibri", 11.0, "", &rows));
    let pages = sheet_pages(&data, Layout::Windows);

    assert_edges_match("rows", &row_edges(&pages[0]), &[0.0, 15.24, 30.48]);
    assert_eq!(
        cell_font_families(&pages[0])[0].as_deref(),
        Some("Aptos Narrow")
    );
}

/// A workbook whose worksheet (Arial 10 Normal font, columns 7.125 and 5.875
/// characters, an auto row and a custom 15pt row) is followed by a
/// chartsheet, the worksheet writing a `<pageSetup>` or not.
fn chartsheet_workbook(worksheet_page_setup: bool) -> Vec<u8> {
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/chartsheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml"/><Override PartName="/xl/drawings/drawing1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/><Override PartName="/xl/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#;
    let root_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    );
    let workbook = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{MAIN_NS}" xmlns:r="{REL_NS}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/><sheet name="Chart1" sheetId="2" r:id="rId3"/></sheets></workbook>"#
    );
    let workbook_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL_NS}/styles" Target="styles.xml"/><Relationship Id="rId3" Type="{REL_NS}/chartsheet" Target="chartsheets/sheet1.xml"/></Relationships>"#
    );
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="{MAIN_NS}"><fonts count="1"><font><sz val="10"/><name val="Arial"/><family val="2"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#
    );
    let page_setup: &str = if worksheet_page_setup {
        r#"<pageSetup orientation="portrait"/>"#
    } else {
        ""
    };
    let cells: String = ["A1", "B1", "C1"].map(inline_cell).concat();
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{MAIN_NS}" xmlns:r="{REL_NS}"><cols><col min="1" max="1" width="7.125" customWidth="1"/><col min="2" max="2" width="5.875" customWidth="1"/></cols><sheetData><row r="1">{cells}</row><row r="2" ht="15" customHeight="1">{}</row></sheetData><printOptions gridLines="1"/><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>{page_setup}</worksheet>"#,
        inline_cell("A2")
    );
    let chartsheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><chartsheet xmlns="{MAIN_NS}" xmlns:r="{REL_NS}"><sheetPr/><sheetViews><sheetView workbookViewId="0"/></sheetViews><pageMargins left="0.75" right="0.75" top="1" bottom="1" header="0.5" footer="0.5"/><drawing r:id="rId1"/></chartsheet>"#
    );
    let chartsheet_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#
    );
    let drawing = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{REL_NS}"><xdr:absoluteAnchor><xdr:pos x="0" y="0"/><xdr:ext cx="8666667" cy="6299200"/><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Chart 1"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId1"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:absoluteAnchor></xdr:wsDr>"#
    );
    let drawing_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/chart" Target="../charts/chart1.xml"/></Relationships>"#
    );
    let chart = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:layout/><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numLit><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numLit></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:axPos val="b"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:axPos val="l"/><c:crossAx val="1"/></c:valAx></c:plotArea></c:chart></c:chartSpace>"#;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, body) in [
        ("[Content_Types].xml", content_types.to_string()),
        ("_rels/.rels", root_rels),
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", workbook_rels),
        ("xl/styles.xml", styles),
        ("xl/worksheets/sheet1.xml", sheet),
        ("xl/chartsheets/sheet1.xml", chartsheet),
        ("xl/chartsheets/_rels/sheet1.xml.rels", chartsheet_rels),
        ("xl/drawings/drawing1.xml", drawing),
        ("xl/drawings/_rels/drawing1.xml.rels", drawing_rels),
        ("xl/charts/chart1.xml", chart.to_string()),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("writable entry");
        zip.write_all(body.as_bytes()).expect("writable entry body");
    }
    zip.finish().expect("finished zip").into_inner()
}

/// The first two columns' and rows' printed edges of the workbook's
/// worksheet under `layout`.
fn chartsheet_workbook_grid(worksheet_page_setup: bool, layout: Layout) -> (Vec<f64>, Vec<f64>) {
    let pages: Vec<SheetPage> = sheet_pages(&chartsheet_workbook(worksheet_page_setup), layout);
    let page: &SheetPage = pages.first().expect("the worksheet prints");
    let columns: Vec<f64> = column_edges(page).into_iter().take(3).collect();
    let rows: Vec<f64> = row_edges(page).into_iter().take(3).collect();
    (columns, rows)
}

/// Windows Excel prints a worksheet with no `<pageSetup>`, in a workbook
/// holding a chartsheet, on other tracks than its Arial 10 Normal font
/// gives it: the 50 and 41px columns at 336 and 275 device units (47 per 7
/// pixels) rather than 329 and 269, the 17px auto row at 108 units and the
/// custom 15pt row at 127 (127 per 20 pixels) rather than 103 and 121
/// (issue #2617).
#[test]
fn a_page_setup_less_worksheet_beside_a_chartsheet_prints_on_the_chartsheet_grid() {
    let (columns, rows) = chartsheet_workbook_grid(false, Layout::Windows);
    for (actual, windows) in columns.iter().zip([0.0, 40.32, 73.32]) {
        assert!((actual - windows).abs() < 0.01, "columns {columns:?}");
    }
    for (actual, windows) in rows.iter().zip([0.0, 12.96, 28.20]) {
        assert!((actual - windows).abs() < 0.01, "rows {rows:?}");
    }
}

/// With its own `<pageSetup>` the same worksheet keeps its Normal font's
/// tracks: 329 and 269-unit columns, 103 and 121-unit rows.
#[test]
fn a_worksheet_with_a_page_setup_beside_a_chartsheet_keeps_its_font_tracks() {
    let (columns, rows) = chartsheet_workbook_grid(true, Layout::Windows);
    for (actual, windows) in columns.iter().zip([0.0, 39.48, 71.76]) {
        assert!((actual - windows).abs() < 0.01, "columns {columns:?}");
    }
    for (actual, windows) in rows.iter().zip([0.0, 12.36, 26.88]) {
        assert!((actual - windows).abs() < 0.01, "rows {rows:?}");
    }
}

/// `workbook` with the Normal font (and the cell font at `fontId` 1, if
/// any) declared `scheme` (`minor`/`major`); the package has no theme part.
fn themeless_scheme_workbook(normal_font: &str, extra_fonts: &str, sheet_data: &str) -> Vec<u8> {
    let data = workbook_with_fonts(
        "Calibri",
        11.0,
        extra_fonts,
        "",
        sheet_data,
        None,
        "",
        r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/>"#,
        1,
    );
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).expect("readable zip");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).expect("readable entry");
        let name = entry.name().expect("entry name").to_string();
        let mut body = String::new();
        std::io::Read::read_to_string(&mut entry, &mut body).expect("utf-8 part");
        if name == "xl/styles.xml" {
            body = body.replacen(
                r#"<font><sz val="11"/><name val="Calibri"/><family val="2"/></font>"#,
                normal_font,
                1,
            );
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("writable entry");
        out.write_all(body.as_bytes()).expect("writable entry body");
    }
    out.finish().expect("finished zip").into_inner()
}

fn latin_sheet_pages(data: &[u8], layout: Layout) -> Vec<SheetPage> {
    let options = ConvertOptions {
        layout,
        xlsx_ui_script: crate::config::XlsxUiScript::Latin,
        ..Default::default()
    };
    let (doc, _warnings): (Document, _) = super::super::XlsxParser
        .parse(data, &options)
        .expect("synthetic workbook parses");
    doc.pages
        .into_iter()
        .map(|page| match page {
            Page::Sheet(sheet) => sheet,
            _ => panic!("expected only sheet pages"),
        })
        .collect()
}

fn cell_font_families(page: &SheetPage) -> Vec<Option<String>> {
    page.table
        .rows
        .iter()
        .flat_map(|row| row.cells.iter())
        .flat_map(|cell| cell.content.iter())
        .filter_map(|block| match block {
            crate::ir::Block::Paragraph(paragraph) => paragraph.runs.first(),
            _ => None,
        })
        .map(|run| run.style.font_family.clone())
        .collect()
}

/// With no theme part, Windows Excel (Latin UI) resolves a `scheme="minor"`
/// font through its built-in Office theme, whose minor face is Aptos Narrow:
/// a Calibri 11 minor Normal font prints exactly as an Aptos Narrow 11 one,
/// in Aptos Narrow on 15.24pt rows, and so does a minor cell font under an
/// Arial Normal font. Major and scheme-less fonts keep their declared face
/// (issue #2640).
#[test]
fn a_themeless_minor_scheme_font_prints_in_aptos_narrow_on_windows() {
    let rows = format!(
        r#"<row r="1">{}</row><row r="2">{}</row><row r="3">{}</row>"#,
        inline_cell("A1"),
        inline_cell("A2"),
        inline_cell("L3")
    );
    let minor_calibri =
        r#"<font><sz val="11"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font>"#;
    let named_aptos_narrow =
        r#"<font><sz val="11"/><name val="Aptos Narrow"/><family val="2"/></font>"#;

    let minor = latin_sheet_pages(
        &themeless_scheme_workbook(minor_calibri, "", &rows),
        Layout::Windows,
    );
    let named = latin_sheet_pages(
        &themeless_scheme_workbook(named_aptos_narrow, "", &rows),
        Layout::Windows,
    );
    assert_edges_match(
        "minor rows",
        &row_edges(&minor[0]),
        &[0.0, 15.24, 30.5, 45.74],
    );
    assert_edges_match(
        "minor columns",
        &column_edges(&minor[0]),
        &column_edges(&named[0]),
    );
    assert!(
        cell_font_families(&minor[0])
            .iter()
            .all(|family| family.as_deref() == Some("Aptos Narrow")),
        "every cell paints in Aptos Narrow: {:?}",
        cell_font_families(&minor[0])
    );

    // A minor cell font over an Arial Normal font: the cell paints in Aptos
    // Narrow, the grid stays Arial's.
    let arial_normal = r#"<font><sz val="10"/><name val="Arial"/><family val="2"/></font>"#;
    let minor_cell_font =
        r#"<font><sz val="11"/><name val="Arial"/><family val="2"/><scheme val="minor"/></font>"#;
    let styled_cell = r#"<row r="1"><c r="A1" s="1" t="inlineStr"><is><t>x</t></is></c></row>"#;
    let pages = latin_sheet_pages(
        &themeless_scheme_workbook(arial_normal, minor_cell_font, styled_cell),
        Layout::Windows,
    );
    assert_eq!(
        cell_font_families(&pages[0]),
        vec![Some("Aptos Narrow".to_string())]
    );

    // A major scheme font keeps its declared face, as does any font on the
    // Mac layout, which this rule was not measured on.
    let major_calibri =
        r#"<font><sz val="11"/><name val="Calibri"/><family val="2"/><scheme val="major"/></font>"#;
    for (font, layout) in [
        (major_calibri, Layout::Windows),
        (minor_calibri, Layout::Mac),
    ] {
        let pages = latin_sheet_pages(&themeless_scheme_workbook(font, "", &rows), layout);
        assert!(
            cell_font_families(&pages[0])
                .iter()
                .all(|family| family.as_deref() == Some("Calibri")),
            "{layout:?} {font}: {:?}",
            cell_font_families(&pages[0])
        );
    }
    let windows_major = latin_sheet_pages(
        &themeless_scheme_workbook(major_calibri, "", &rows),
        Layout::Windows,
    );
    assert_edges_match(
        "major rows",
        &row_edges(&windows_major[0]),
        &[0.0, 14.52, 29.06, 43.58],
    );
}

fn calibri_runs(text: &str, bold: bool) -> Vec<crate::ir::Run> {
    vec![crate::ir::Run {
        text: text.to_string(),
        style: crate::ir::TextStyle {
            font_family: Some("Calibri".to_string()),
            font_size: Some(11.0),
            bold: bold.then_some(true),
            ..crate::ir::TextStyle::default()
        },
        href: None,
        footnote: None,
        inline_box: None,
    }]
}

/// Windows Excel autofits a wrapped Calibri 11 row on GDI's screen advances:
/// lines hold `px × 32/33 − 4.5` pixels, break at spaces and after hyphens,
/// and a word wider than a line starts a new one and breaks where it fills.
/// The counts are those of Windows Excel exports of the same cells.
#[test]
fn screen_wrap_counts_excel_autofit_lines() {
    for (text, column_px, excel_lines) in [
        // Prints on one line of a 64-pixel column, but takes two on screen.
        ("alpha beta", 64.0, 2),
        // A trailing line feed adds an empty line.
        ("alpha beta\n", 64.0, 3),
        ("alpha beta\n\n", 64.0, 4),
        ("alpha\nbeta", 64.0, 2),
        // A long word starts its own line and breaks by character.
        ("ab qwertyuiopasdfghjklzxcvbnmqwertyuiop", 93.0, 4),
        // Hyphens break, slashes do not.
        ("xx-yy-zz-ww-vv-uu-tt-ss-rr-qq-pp-oo", 93.0, 3),
        ("aaa/bbb/ccc/ddd/eee/fff/ggg/hhh/iii", 93.0, 3),
        ("abcdefghijklm abcdefghijklm", 93.0, 4),
        ("ab cd ef gh ij kl mn op qr st", 93.0, 2),
    ] {
        assert_eq!(
            screen_wrapped_line_count(&calibri_runs(text, false), column_px, 0.0, 7.0),
            Some(excel_lines),
            "{text:?} in {column_px}px"
        );
    }
}

/// Faces whose screen advances were not measured give no count, so their
/// rows keep the print-metric estimate.
#[test]
fn screen_wrap_is_unknown_for_unmeasured_faces() {
    let mut runs = calibri_runs("alpha beta", false);
    runs[0].style.font_family = Some("Comic Sans MS".to_string());
    assert_eq!(screen_wrapped_line_count(&runs, 64.0, 0.0, 7.0), None);
    let mut runs = calibri_runs("alpha beta", false);
    runs[0].style.font_size = Some(13.0);
    assert_eq!(screen_wrapped_line_count(&runs, 64.0, 0.0, 7.0), None);
    assert_eq!(
        screen_wrapped_line_count(&calibri_runs("alpha\tbeta", false), 64.0, 0.0, 7.0),
        None
    );
}

fn face_runs(family: &str, size_pt: f64, bold: bool, text: &str) -> Vec<crate::ir::Run> {
    let mut runs = calibri_runs(text, bold);
    runs[0].style.font_family = Some(family.to_string());
    runs[0].style.font_size = Some(size_pt);
    runs
}

/// Other faces wrap on screen on their own GDI advances by Calibri 11's
/// rule: the counts are those Windows Excel autofits these cells to, set in
/// each face under a Calibri 11 Normal font in a 59-pixel (8.43-character)
/// column.
#[test]
fn screen_wrap_counts_other_faces_lines() {
    for (family, size_pt, bold, text, excel_lines) in [
        (
            "Tahoma",
            8.0,
            false,
            "oktssKrn V enhdy72iE aREo Gsex2yPf",
            4,
        ),
        ("Arial", 10.0, false, "eGnaqee hxna P anrnAC-urWEd", 4),
        (
            "Arial",
            8.0,
            false,
            "t hMo3co7n mdrYI zeroj8Rio ccvd5 erbey;",
            6,
        ),
        (
            "Arial",
            9.0,
            false,
            "tah Ln 0uO5nHeedH mqgogzlf 7setaE aoa.",
            6,
        ),
        ("Arial", 10.0, true, "oiB 5PptaanDAt nph", 3),
        (
            "Calibri",
            10.0,
            false,
            "rHlgY 4sbi5eEl speretndV UFpxY uVyLM",
            5,
        ),
        (
            "Calibri",
            10.0,
            true,
            "e2h6tni Nqsni9p N6ts6uv3 N-VFu edMiLe466",
            6,
        ),
        ("Calibri", 12.0, false, "ycnca2ela 3rlhba5rwg", 4),
        (
            "Times New Roman",
            10.0,
            true,
            "iWeihoCif-ydhhh olau POcla. ioiteh",
            5,
        ),
        ("Verdana", 10.0, false, "sp e d4tnnjmTK W Jd u otlt", 5),
        ("Tahoma", 10.0, false, "rQiG4h; m)", 2),
        (
            "Aptos Narrow",
            11.0,
            false,
            "evSTink nssAeehoT zisknGY idnnroern5",
            6,
        ),
        ("Aptos Narrow", 11.0, false, "ltvitnehw RSlestdn", 4),
    ] {
        assert_eq!(
            screen_wrapped_line_count(&face_runs(family, size_pt, bold, text), 59.0, 0.0, 7.0),
            Some(excel_lines),
            "{family} {size_pt} {text:?}"
        );
    }
}

/// Aptos Narrow, which GDI does not have, wraps on whole pixels like the
/// rest, and a letter past Latin-1 is as wide as its base letter. Windows
/// Excel autofits these cells to these lines; the face's unhinted advances
/// gave each a line more or fewer.
#[test]
fn screen_wrap_counts_aptos_narrow_lines_on_whole_pixels() {
    for (size_pt, bold, text, column_px, excel_lines) in [
        (
            11.0,
            false,
            "apirr9ed 9Iia ahpnbsf buyhJ EeS akX rsi",
            93.0,
            4,
        ),
        (
            11.0,
            false,
            "\u{16F}\u{159}b mcsbfk g\u{165}tpm mg\u{10F}pn\u{17E}a\u{10D}\u{16F}\u{165} vkml\u{E1}u\u{161}\u{11B}r fi\u{10D}\u{159}b\u{159}\u{11B}",
            308.0,
            2,
        ),
        (
            10.0,
            false,
            "the quarter sent every all deliveries need",
            70.0,
            4,
        ),
        (10.0, true, "Northern all managers the", 70.0, 4),
    ] {
        assert_eq!(
            screen_wrapped_line_count(
                &face_runs("Aptos Narrow", size_pt, bold, text),
                column_px,
                0.0,
                7.0
            ),
            Some(excel_lines),
            "{size_pt} {text:?}"
        );
    }
}

/// The line gives up a 33rd of the column's width in Calibri 11's 7-pixel
/// digits, whatever the Normal font's: Windows Excel autofits these cells
/// set in their Normal font (Verdana 10, 8-pixel digits, in a 160-pixel
/// column; Arial 8, 6-pixel digits, in a 200-pixel one) to these lines,
/// one fewer and one more than a 33rd of the column's own pixels gives.
#[test]
fn screen_wrap_takes_off_the_columns_width_in_characters() {
    assert_eq!(
        screen_wrapped_line_count(
            &face_runs(
                "Verdana",
                10.0,
                false,
                "x ia5h5 ltii9bw rDtsToe frr hhmtrFj8 Pfy7syo Ng aeueDwEl rB",
            ),
            160.0,
            0.0,
            8.0,
        ),
        Some(3)
    );
    assert_eq!(
        screen_wrapped_line_count(
            &face_runs("Arial", 8.0, false, "GiReonRI iCfcsEE s1eznh DobmF8hcht;"),
            200.0,
            0.0,
            6.0,
        ),
        Some(2)
    );
}

/// An Arial 10 Normal font's wrapped auto row takes its screen lines: a
/// cell Windows Excel prints in a six-line (74.16pt) row of a 59-pixel
/// (8.43-character) column.
#[test]
fn windows_wrapped_arial_auto_row_takes_its_screen_lines() {
    let wrap_xf: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>"#;
    let data = workbook_with_fonts(
        "Arial",
        10.0,
        "",
        r#"<sheetFormatPr defaultRowHeight="12.75"/><cols><col min="1" max="1" width="8.43" customWidth="1"/></cols>"#,
        r#"<row r="1"><c r="A1" s="1" t="inlineStr"><is><t>oktssKrn V enhdy72iE aREo Gsex2yPf</t></is></c></row>"#,
        None,
        "",
        wrap_xf,
        1,
    );
    let pages = sheet_pages(&data, Layout::Windows);
    let row = &pages[0].table.rows[0];
    assert!(row.height.is_none(), "the row is autofit");
    let floor: f64 = row
        .minimum_height
        .expect("a wrapped Windows auto row has a floor");
    assert!(
        (floor - 74.16).abs() < 0.01,
        "the row floors at {floor}pt, Windows Excel prints 74.16pt"
    );
}

/// A wrapped auto row prints at the lines Excel autofits it to on screen,
/// even where its text prints on fewer: `alpha beta` prints on one line of a
/// default column in a two-line (29.04pt) row, and a 216-character path in a
/// 194-pixel column prints five lines in a six-line (87.12pt) row.
#[test]
fn windows_wrapped_auto_row_takes_its_screen_lines() {
    let wrap_xf: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>"#;
    let path: &str = "trsegeql/inynuruheeir/evpi/yhibsgnehnac/reoz/tkossre/hslit/lipsnysot/atof/eruaoi/tsd/clityrmf/hyl/ssstrwsea/ahat/ueteltdt/ceeacstw/ncnrttr/rriettjnko/yadeadntyd";
    let rows: String = format!(
        r#"<row r="1"><c r="A1" s="1" t="inlineStr"><is><t>alpha beta</t></is></c></row><row r="2"><c r="B2" s="1" t="inlineStr"><is><t>{path}</t></is></c></row>"#
    );
    let data = workbook_with_fonts(
        "Calibri",
        11.0,
        "",
        r#"<sheetFormatPr defaultRowHeight="14.4"/><cols><col min="2" max="2" width="27.777777777778" customWidth="1"/></cols>"#,
        &rows,
        None,
        "",
        wrap_xf,
        1,
    );
    let pages = sheet_pages(&data, Layout::Windows);
    for (row, windows_pt) in [(0, 29.04), (1, 87.12)] {
        let table_row = &pages[0].table.rows[row];
        assert!(table_row.height.is_none(), "row {} is autofit", row + 1);
        let floor: f64 = table_row
            .minimum_height
            .expect("a wrapped Windows auto row has a floor");
        assert!(
            (floor - windows_pt).abs() < 0.01,
            "row {} floors at {floor}pt, Windows Excel prints {windows_pt}pt",
            row + 1
        );
    }
}

/// A theme-less package stating an Office 2007 or 2010 `defaultThemeVersion`
/// gets that version's Office theme on Windows, whose minor face is Calibri:
/// a Calibri 11 minor Normal font prints on 14.52pt Calibri rows at 124226,
/// and on Aptos Narrow's 15.24pt from 153222 on (issue #2640).
#[test]
fn a_themeless_minor_font_keeps_calibri_under_an_office_2010_theme_version() {
    let rows = format!(
        r#"<row r="1">{}</row><row r="2">{}</row>"#,
        inline_cell("A1"),
        inline_cell("A2")
    );
    let minor_calibri =
        r#"<font><sz val="11"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font>"#;
    for (version, rows_pt, family) in [
        ("123820", [0.0, 14.52, 29.04], "Calibri"),
        ("124226", [0.0, 14.52, 29.04], "Calibri"),
        ("153222", [0.0, 15.24, 30.5], "Aptos Narrow"),
        ("164011", [0.0, 15.24, 30.5], "Aptos Narrow"),
    ] {
        let data = themeless_scheme_workbook(minor_calibri, "", &rows);
        let data = with_workbook_properties(
            &data,
            &format!(r#"<workbookPr defaultThemeVersion="{version}"/>"#),
        );
        let pages = latin_sheet_pages(&data, Layout::Windows);
        assert_edges_match(
            &format!("rows at {version}"),
            &row_edges(&pages[0]),
            &rows_pt,
        );
        assert!(
            cell_font_families(&pages[0])
                .iter()
                .all(|cell_family| cell_family.as_deref() == Some(family)),
            "{version}: {:?}",
            cell_font_families(&pages[0])
        );
    }
}

/// `data` with `workbook_pr` placed before the workbook's `<sheets>`.
fn with_workbook_properties(data: &[u8], workbook_pr: &str) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).expect("readable zip");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).expect("readable entry");
        let name = entry.name().expect("entry name").to_string();
        let mut body = String::new();
        std::io::Read::read_to_string(&mut entry, &mut body).expect("utf-8 part");
        if name == "xl/workbook.xml" {
            body = body.replacen("<sheets>", &format!("{workbook_pr}<sheets>"), 1);
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("writable entry");
        out.write_all(body.as_bytes()).expect("writable entry body");
    }
    out.finish().expect("finished zip").into_inner()
}

/// A wrapped cell in another font autofits its row to its lines of that
/// font's screen row, printed as any row height is: four lines of Arial 10,
/// Arial 11, Times New Roman 12 and Calibri 16 under a Calibri 11 Normal
/// font print 49.32, 55.08, 60.96 and 81.24pt rows in Windows Excel (17, 19,
/// 21 and 28 pixels a line; issue #2669).
#[test]
fn windows_wrapped_auto_row_stacks_another_fonts_screen_rows() {
    let faces: [(&str, f64, f64); 4] = [
        ("Arial", 10.0, 49.32),
        ("Arial", 11.0, 55.08),
        ("Times New Roman", 12.0, 60.96),
        ("Calibri", 16.0, 81.24),
    ];
    let mut fonts: String = String::new();
    let mut xfs: String = String::new();
    let mut rows: String = String::new();
    for (index, (family, size_pt, _)) in faces.iter().enumerate() {
        let row: usize = index + 1;
        let font_id: usize = index + 1;
        fonts += &format!(r#"<font><sz val="{size_pt}"/><name val="{family}"/></font>"#);
        xfs += &format!(
            r#"<xf numFmtId="0" fontId="{font_id}" fillId="0" borderId="0" xfId="0" applyFont="1" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>"#
        );
        rows += &format!(
            "<row r=\"{row}\"><c r=\"A{row}\" s=\"{font_id}\" t=\"inlineStr\"><is><t>one\ntwo\nthree\nfour</t></is></c></row>"
        );
    }
    let data = workbook_with_fonts(
        "Calibri",
        11.0,
        &fonts,
        r#"<sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="30" customWidth="1"/></cols>"#,
        &rows,
        None,
        "",
        &xfs,
        1,
    );
    let pages = sheet_pages(&data, Layout::Windows);
    for (index, (family, size_pt, windows_pt)) in faces.iter().enumerate() {
        let row = &pages[0].table.rows[index];
        assert!(row.height.is_none(), "{family} {size_pt} is autofit");
        let floor: f64 = row.minimum_height.expect("a wrapped row has a floor");
        assert!(
            (floor - windows_pt).abs() < 0.01,
            "{family} {size_pt}: {floor}pt, Windows Excel {windows_pt}pt"
        );
    }
}

/// Excel stops a row at 409.5 worksheet points: 27 wrapped Calibri 11 lines
/// autofit to 392.04pt, while 28 or 40 print at the 409.5pt row's 396.36pt
/// (3303 device units) and the lines past it are clipped (issue #2671).
#[test]
fn windows_wrapped_auto_row_stops_at_the_tallest_row() {
    let wrap_xf: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>"#;
    let lines = |count: usize| -> String {
        (1..=count)
            .map(|line| format!("c{line}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let rows: String = [27, 28, 40]
        .iter()
        .enumerate()
        .map(|(index, count)| {
            let row: usize = index + 1;
            format!(
                r#"<row r="{row}"><c r="A{row}" s="1" t="inlineStr"><is><t>{}</t></is></c></row>"#,
                lines(*count)
            )
        })
        .collect();
    let data = workbook_with_fonts(
        "Calibri",
        11.0,
        "",
        r#"<sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="30" customWidth="1"/></cols>"#,
        &rows,
        None,
        "",
        wrap_xf,
        1,
    );
    let pages = sheet_pages(&data, Layout::Windows);
    let rows = &pages[0].table.rows;
    assert_eq!(rows[0].height, None, "27 lines autofit");
    let floor: f64 = rows[0].minimum_height.expect("27 lines have a floor");
    assert!((floor - 392.04).abs() < 0.01, "27 lines: {floor}pt");
    for (index, count) in [(1, 28), (2, 40)] {
        let height: f64 = rows[index]
            .height
            .expect("text past the tallest row prints at it");
        assert!((height - 396.36).abs() < 0.01, "{count} lines: {height}pt");
        assert_eq!(rows[index].minimum_height, None);
    }
}

/// Windows Excel makes an automatic row taller for superscript and subscript
/// text, in a cell font or in a rich-text run (shared strings): under a Calibri 11 Normal
/// font a Calibri 11 superscript row takes 23 screen pixels and a subscript
/// one 24, against the plain row's 20, and a Times New Roman 12 subscript
/// row 25 against 21 (issue #2679).
#[test]
fn windows_script_text_makes_an_auto_row_taller() {
    let fonts: &str = r#"<font><vertAlign val="superscript"/><sz val="11"/><name val="Calibri"/></font><font><vertAlign val="subscript"/><sz val="11"/><name val="Calibri"/></font><font><vertAlign val="subscript"/><sz val="12"/><name val="Times New Roman"/></font>"#;
    let xfs: String = (1..=3)
        .map(|font_id| {
            format!(
                r#"<xf numFmtId="0" fontId="{font_id}" fillId="0" borderId="0" xfId="0" applyFont="1"/>"#
            )
        })
        .collect();
    let rows: String = format!(
        r#"<row r="1"><c r="A1" s="1" t="inlineStr"><is><t>x</t></is></c></row><row r="2"><c r="A2" s="2" t="inlineStr"><is><t>x</t></is></c></row><row r="3"><c r="A3" s="3" t="inlineStr"><is><t>x</t></is></c></row><row r="4">{}</row>"#,
        inline_cell("A4")
    );
    let data = workbook_with_fonts(
        "Calibri",
        11.0,
        fonts,
        r#"<sheetFormatPr defaultRowHeight="15"/>"#,
        &rows,
        None,
        "",
        &xfs,
        1,
    );
    let pages = sheet_pages(&data, Layout::Windows);
    let heights: Vec<f64> = pages[0]
        .table
        .rows
        .iter()
        .take(4)
        .map(|row| row.height.expect("a one-line row prints a fixed track"))
        .collect();
    for (row, (actual, windows)) in heights.iter().zip([16.68, 17.4, 18.12, 14.52]).enumerate() {
        assert!(
            (actual - windows).abs() < 0.01,
            "row {} prints {actual}pt, Windows Excel {windows}pt",
            row + 1
        );
    }
}

/// A sheet fitted to one page tall is scaled for the heights its wrapped auto
/// rows print at: twenty rows of four Arial 10 lines under a Calibri 11
/// Normal font take 49.32pt each, 986.4pt in all, so Letter's 684pt fits
/// them at 69%, where their 14.52pt grid tracks alone would need no scaling
/// and the rows would run onto a second page (issue #2669).
#[test]
fn windows_fit_to_height_counts_wrapped_row_floors() {
    let fonts: &str = r#"<font><sz val="10"/><name val="Arial"/></font>"#;
    let xfs: &str = r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>"#;
    let rows: String = (1..=20)
        .map(|row| {
            format!(
                "<row r=\"{row}\"><c r=\"A{row}\" s=\"1\" t=\"inlineStr\"><is><t>one\ntwo\nthree\nfour</t></is></c></row>"
            )
        })
        .collect();
    let data = workbook_with_fonts(
        "Calibri",
        11.0,
        fonts,
        r#"<sheetPr><pageSetUpPr fitToPage="1"/></sheetPr><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="30" customWidth="1"/></cols>"#,
        &rows,
        None,
        "",
        xfs,
        1,
    );
    let pages = sheet_pages(&data, Layout::Windows);
    assert_eq!(pages.len(), 1, "the fitted rows print on one page");
    let scale: f64 = pages[0]
        .table
        .print_scale
        .expect("the sheet is scaled to fit");
    assert!(
        (scale - 0.69).abs() < 1e-9,
        "fitted at {scale}, Windows Excel 0.69"
    );
}

/// A wrapped auto row that outgrows Excel's tallest row prints at that
/// height (409.5pt, 3303 device units under Calibri 11), and the sheet is
/// fitted to its pages for that height too: three such rows take 1189pt, so
/// Letter's 684pt fits them at 57%. Rows stopped at the tallest row counted at
/// their grid tracks alone, so the sheet was left unscaled and ran onto
/// three pages.
#[test]
fn windows_fit_to_height_counts_rows_at_the_tallest_row() {
    let lines: String = (1..=40)
        .map(|line| format!("line {line}"))
        .collect::<Vec<String>>()
        .join("\n");
    let rows: String = (1..=3)
        .map(|row| {
            format!(
                "<row r=\"{row}\"><c r=\"A{row}\" s=\"1\" t=\"inlineStr\"><is><t>{lines}</t></is></c></row>"
            )
        })
        .collect();
    let xfs: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>"#;
    let data = workbook_with_fonts(
        "Calibri",
        11.0,
        "",
        r#"<sheetPr><pageSetUpPr fitToPage="1"/></sheetPr><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="30" customWidth="1"/></cols>"#,
        &rows,
        None,
        "",
        xfs,
        1,
    );
    let pages = sheet_pages(&data, Layout::Windows);
    assert_eq!(pages.len(), 1, "the fitted rows print on one page");
    let scale: f64 = pages[0]
        .table
        .print_scale
        .expect("the sheet is scaled to fit");
    assert!((scale - 0.57).abs() < 1e-9, "fitted at {scale}");
}

/// A wrapped cell turned straight up (`textRotation="90"`) wraps along its
/// row, as Windows Excel prints it: an auto row grows to the turned line up
/// to Excel's tallest row (409.5pt, printed 396pt) and the rest wraps onto
/// further turned lines, and a custom row wraps it at its own height. The
/// row had been sized as if the cell wrapped across its column (one line
/// tall, its turned text placed over the rows below), and the text had
/// wrapped at the column's width, then turned.
#[test]
fn a_wrapped_turned_cell_wraps_along_its_row() {
    let turned_xf: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment vertical="top" wrapText="1" textRotation="90"/></xf>"#;
    let long: &str = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon";
    let rows: String = format!(
        r#"<row r="1"><c r="A1" s="1" t="inlineStr"><is><t>{long}</t></is></c></row><row r="2" ht="60" customHeight="1"><c r="A2" s="1" t="inlineStr"><is><t>{long}</t></is></c></row>"#
    );
    let data = workbook_with_fonts(
        "Calibri",
        11.0,
        "",
        r#"<sheetFormatPr defaultRowHeight="14.4"/><cols><col min="1" max="1" width="30" customWidth="1"/></cols>"#,
        &rows,
        None,
        "",
        turned_xf,
        1,
    );
    let options = ConvertOptions {
        layout: Layout::Windows,
        ..Default::default()
    };
    let (doc, _warnings): (Document, _) = super::super::XlsxParser
        .parse(&data, &options)
        .expect("synthetic workbook parses");
    let Page::Sheet(sheet) = &doc.pages[0] else {
        panic!("expected a sheet page");
    };
    let auto_row: f64 = sheet.table.rows[0]
        .height
        .expect("the turned row prints at a set height");
    assert!(
        (auto_row - 396.0).abs() < 1.0,
        "the auto row grows to Excel's tallest, 396pt printed, not {auto_row}pt"
    );
    let source: String = crate::render::typst_gen::generate_typst(&doc)
        .expect("the sheet renders")
        .source;
    let measures: Vec<f64> = source
        .match_indices("#rotate(-90deg, reflow: true)[#box(width: ")
        .map(|(index, pattern)| {
            let rest: &str = &source[index + pattern.len()..];
            rest[..rest.find("pt").expect("a measure in points")]
                .parse::<f64>()
                .expect("a number")
        })
        .collect();
    assert_eq!(measures.len(), 2, "both turned cells wrap along their rows");
    let turned_at: usize = source
        .find("#rotate(-90deg, reflow: true)[#box(width: ")
        .expect("a turned cell");
    let turned: &str = &source[turned_at..];
    let cell_end: usize = turned.find("]]]").expect("the turned cell closes");
    assert!(
        turned[..cell_end].contains("#set align(right)"),
        "a top-aligned line turned up ends at the row's top"
    );
    assert!(
        turned[..cell_end].contains(", clip: true)[#align(bottom)["),
        "the turned lines are cut at the cell's edges, set across it as text turned up is"
    );
    assert!(
        measures[0] > 380.0 && measures[0] < auto_row,
        "the auto row's line is its height less the insets: {}",
        measures[0]
    );
    assert!(
        measures[1] > 50.0 && measures[1] < 58.1,
        "the 60pt row's line is its printed height less the insets: {}",
        measures[1]
    );
}

/// Excel never wraps a number or a date: a wrapped cell holding one shows
/// it on one line (or as `#`s), so it does not grow its auto row. On
/// screen `1,234,567,890` is wider than an 85-pixel column's line (its
/// commas take 4 pixels, where they print at half a digit), though it
/// prints in the column, and its row had been floored at two lines.
#[test]
fn a_wrapped_number_keeps_its_auto_row_one_line_tall() {
    let wrap_xf: &str = r#"<xf numFmtId="3" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>"#;
    let data = workbook_with_fonts(
        "Calibri",
        11.0,
        "",
        r#"<sheetFormatPr defaultRowHeight="14.4"/><cols><col min="1" max="1" width="12.14" customWidth="1"/></cols>"#,
        r#"<row r="1"><c r="A1" s="1"><v>1234567890</v></c></row>"#,
        None,
        "",
        wrap_xf,
        1,
    );
    let pages = sheet_pages(&data, Layout::Windows);
    let row = &pages[0].table.rows[0];
    assert_eq!(
        row.minimum_height, None,
        "a wrapped number takes one line, so its auto row has no wrapped floor"
    );
}

/// The Windows layout sizes an auto row from its fonts, not the `ht` it
/// stores, but a row holding turned text stores Excel's fit of it: such a
/// row had printed one line tall, so its turned lines wrapped at a line's
/// height, one character to a line.
#[test]
fn an_auto_row_of_turned_text_keeps_its_stored_height() {
    let turned_xf: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="center" wrapText="1" textRotation="90"/></xf>"#;
    let data = workbook_with_fonts(
        "Calibri",
        11.0,
        "",
        r#"<sheetFormatPr defaultRowHeight="15"/>"#,
        r#"<row r="1" ht="42"><c r="A1" s="1" t="inlineStr"><is><t>Quarter totals</t></is></c></row>"#,
        None,
        "",
        turned_xf,
        1,
    );
    let pages = sheet_pages(&data, Layout::Windows);
    let height: f64 = pages[0].table.rows[0].height.expect("a stored height");
    assert!(
        (height - 42.0).abs() < 1.5,
        "the row prints at its stored 42pt, not {height}pt"
    );
}

/// The baselines, from the top of the first page, of the text runs that
/// start `text`.
fn printed_baselines(document: &Document, text: &str) -> Vec<f64> {
    let source: String = crate::render::typst_gen::generate_typst(document)
        .expect("the sheet generates Typst")
        .source;
    crate::render::pdf::compiled_text_runs(&source, 0)
        .expect("the sheet compiles")
        .into_iter()
        .filter(|run| run.text.starts_with(text))
        .map(|run| run.baseline_pt)
        .collect()
}

/// A border takes no room in a Windows Excel row: wrapped rows with and
/// without thin borders print at the same pitch, their lines' tracks alone.
/// Each row used to grow by the borders' width (issue #2725).
#[test]
fn windows_wrapped_auto_rows_are_no_taller_for_their_borders() {
    let xf: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>"#;
    let rows: String = (1..=4)
        .map(|row| {
            format!(
                r#"<row r="{row}"><c r="A{row}" s="1" t="inlineStr"><is><t>aaaa bbbb cccc dddd</t></is></c></row>"#
            )
        })
        .collect();
    let data = workbook_with_formats(
        "Arial",
        10.0,
        r#"<sheetFormatPr defaultRowHeight="12.75"/><cols><col min="1" max="1" width="12" customWidth="1"/></cols>"#,
        &rows,
        None,
        "",
        xf,
    );
    let options = ConvertOptions {
        layout: Layout::Windows,
        ..Default::default()
    };
    let (plain, _): (Document, _) = super::super::XlsxParser
        .parse(&data, &options)
        .expect("synthetic workbook parses");
    let mut bordered: Document = plain.clone();
    let side = crate::ir::BorderSide {
        width: 1.0,
        color: crate::ir::Color::black(),
        style: crate::ir::BorderLineStyle::Solid,
        join: crate::ir::LineJoin::Round,
        cap: crate::ir::LineCap::Flat,
    };
    for page in &mut bordered.pages {
        let Page::Sheet(sheet) = page else {
            panic!("expected only sheet pages");
        };
        for cell in sheet.table.rows.iter_mut().flat_map(|row| &mut row.cells) {
            cell.border = Some(crate::ir::CellBorder {
                top: Some(side.clone()),
                bottom: Some(side.clone()),
                ..Default::default()
            });
        }
    }
    let plain_baselines: Vec<f64> = printed_baselines(&plain, "aaaa");
    let bordered_baselines: Vec<f64> = printed_baselines(&bordered, "aaaa");
    assert_eq!(plain_baselines.len(), 4);
    for (name, baselines) in [("plain", plain_baselines), ("bordered", bordered_baselines)] {
        for pair in baselines.windows(2) {
            let pitch: f64 = pair[1] - pair[0];
            assert!(
                (pitch - 2.0 * 103.0 * 0.12).abs() < 0.02,
                "{name} rows print {pitch}pt apart, not two 12.36pt lines"
            );
        }
    }
}

/// A sheet split into page-columns gives each row one shared height, and that
/// height is still the wrapped lines' tracks alone: 24.72pt for two Arial 10
/// lines. It was measured on a line box taller than the one the cells are
/// drawn in, so every row of a split sheet grew (issue #2725).
#[test]
fn windows_wrapped_auto_rows_keep_their_tracks_across_page_columns() {
    let xf: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>"#;
    let data = workbook_with_formats(
        "Arial",
        10.0,
        r#"<sheetFormatPr defaultRowHeight="12.75"/><cols><col min="1" max="1" width="12" customWidth="1"/><col min="2" max="3" width="80" customWidth="1"/></cols>"#,
        r#"<row r="1"><c r="A1" s="1" t="inlineStr"><is><t>aaaa bbbb cccc dddd</t></is></c><c r="C1" t="inlineStr"><is><t>x</t></is></c></row>"#,
        None,
        "",
        xf,
    );
    let pages = sheet_pages(&data, Layout::Windows);
    assert!(pages.len() > 1, "the sheet splits into page-columns");
    for page in &pages {
        let height: f64 = page.table.rows[0]
            .minimum_height
            .expect("a wrapped Windows auto row has a floor");
        assert!(
            (height - 2.0 * 103.0 * 0.12).abs() < 0.02,
            "the row floors at {height}pt, not two 12.36pt lines"
        );
    }
}

/// Cells in fonts Windows Excel does not have print in the face it takes
/// instead, on that face's row: Arial (103 units at 10pt) for an unknown sans
/// or class-less family, Times New Roman for a roman one, Calibri for an
/// Office font it has not downloaded. Excel for Mac's layout keeps the names
/// (issue #2721).
#[test]
fn windows_cells_print_in_the_stand_in_of_a_font_excel_lacks() {
    let fonts: &str = r#"<font><sz val="14"/><name val="Clear Sans"/><family val="2"/></font><font><sz val="14"/><name val="Technika"/></font><font><sz val="14"/><name val="Liberation Serif"/><family val="1"/></font><font><sz val="14"/><name val="Roboto"/></font><font><sz val="14"/><name val="Georgia"/><family val="1"/></font>"#;
    let xfs: String = (1..=5)
        .map(|font| {
            format!(r#"<xf numFmtId="0" fontId="{font}" fillId="0" borderId="0" xfId="0" applyFont="1"/>"#)
        })
        .collect();
    let rows: String = (1..=5)
        .map(|row| {
            format!(
                r#"<row r="{row}"><c r="A{row}" s="{row}" t="inlineStr"><is><t>x</t></is></c></row>"#
            )
        })
        .collect();
    let data = workbook_with_fonts(
        "Calibri",
        8.0,
        fonts,
        r#"<sheetFormatPr defaultRowHeight="11.25"/>"#,
        &rows,
        None,
        "",
        &xfs,
        1,
    );
    let printed = |layout: Layout| -> Vec<Option<String>> {
        sheet_pages(&data, layout)[0]
            .table
            .rows
            .iter()
            .map(|row| {
                let Some(crate::ir::Block::Paragraph(paragraph)) = row.cells[0].content.first()
                else {
                    panic!("a cell's text is a paragraph");
                };
                paragraph.runs[0].style.font_family.clone()
            })
            .collect()
    };
    let families = |names: [&str; 5]| names.map(|name| Some(name.to_string())).to_vec();
    assert_eq!(
        printed(Layout::Windows),
        families(["Arial", "Arial", "Times New Roman", "Calibri", "Georgia"])
    );
    assert_eq!(
        printed(Layout::Mac),
        families([
            "Clear Sans",
            "Technika",
            "Liberation Serif",
            "Roboto",
            "Georgia"
        ])
    );
    let heights: Vec<f64> = sheet_pages(&data, Layout::Windows)[0]
        .table
        .rows
        .iter()
        .map(|row| row.height.expect("a fixed row"))
        .collect();
    let arial_14_px: f64 = font_metrics("Arial", 14.0).screen_row_pt();
    let normal: WindowsFontMetrics = font_metrics("Calibri", 8.0);
    assert!((heights[0] - normal.printed_row_pt(arial_14_px, 1.0)).abs() < 0.01);
    assert_eq!(heights[0], heights[1]);
}

/// A cell that names no font inherits the Normal font, and with it the face
/// Windows Excel prints for a Normal font it does not have (issue #2721).
#[test]
fn windows_unstyled_cells_print_in_the_normal_fonts_stand_in() {
    let data = workbook(
        "Clear Sans",
        10.0,
        r#"<sheetFormatPr defaultRowHeight="12.75"/>"#,
        &format!(r#"<row r="1">{}</row>"#, inline_cell("A1")),
    );
    for (layout, family) in [(Layout::Windows, "Arial"), (Layout::Mac, "Clear Sans")] {
        assert_eq!(
            cell_font_families(&sheet_pages(&data, layout)[0]),
            [Some(family.to_string())]
        );
    }
}

/// The same faces as cell fonts raise a row to their own screen row: under a
/// Calibri 7 Normal font (12 pixels, 79 units) Windows Excel prints Comic Sans
/// MS 16 at 210 device units, Malgun Gothic 11 at 144, Century Gothic 20 at
/// 230 and Trebuchet MS 8 at 118 (issue #2727).
#[test]
fn windows_rows_grow_to_measured_faces_screen_rows() {
    let normal: WindowsFontMetrics = font_metrics("Calibri", 7.0);
    for (family, size_pt, units) in [
        ("Comic Sans MS", 16.0, 210.0),
        ("Malgun Gothic", 11.0, 144.0),
        ("Century Gothic", 20.0, 230.0),
        ("Trebuchet MS", 8.0, 118.0),
    ] {
        let row_pt: f64 = font_metrics(family, size_pt).screen_row_pt();
        let printed: f64 = normal.printed_row_pt(row_pt, 1.0) * DEVICE_UNITS_PER_PT;
        assert!(
            (printed - units).abs() < 1.01,
            "{family} {size_pt} prints {printed} units, Windows Excel {units}"
        );
    }
}

/// Windows Excel sizes an automatic row from the fonts of all its columns: a
/// cell's, else the row style's, else the column style's, else the Normal
/// font. Under a Calibri 11 Normal font (121 device units), Calibri 8 rows
/// print at 90 and Calibri 10 ones at 102 where no column is left to the
/// Normal font (issue #2733).
#[test]
fn windows_rows_take_the_tallest_font_of_all_their_columns() {
    let units = |cols: &str, row_style: &str| -> Vec<f64> {
        let rows: String = [
            format!(r#"<row r="1"{row_style}><c r="A1" s="1"><v>1</v></c></row>"#),
            format!(r#"<row r="2"{row_style}><c r="A2" s="2"><v>1</v></c></row>"#),
            format!(r#"<row r="3"{row_style}>{}</row>"#, inline_cell("A3")),
            r#"<row r="5"><c r="A5" s="1"><v>1</v></c></row>"#.to_string(),
        ]
        .concat();
        let data = workbook_with_fonts(
            "Calibri",
            11.0,
            r#"<font><sz val="8"/><name val="Calibri"/><family val="2"/></font><font><sz val="10"/><name val="Calibri"/><family val="2"/></font>"#,
            &format!(r#"<sheetFormatPr defaultRowHeight="12.75"/>{cols}"#),
            &rows,
            None,
            "",
            r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="0" fontId="2" fillId="0" borderId="0" xfId="0" applyFont="1"/>"#,
            1,
        );
        sheet_pages(&data, Layout::Windows)[0]
            .table
            .rows
            .iter()
            .map(|row| (row.height.expect("a fixed row") * DEVICE_UNITS_PER_PT).round())
            .collect()
    };
    let col = |first: u32, last: u32, style: u32| {
        format!(r#"<col min="{first}" max="{last}" width="12" style="{style}" customWidth="1"/>"#)
    };
    let cols = |runs: &[String]| format!("<cols>{}</cols>", runs.concat());
    assert_eq!(
        units(&cols(&[col(1, 16_384, 1)]), ""),
        [90.0, 102.0, 121.0, 90.0, 90.0]
    );
    assert_eq!(
        units(
            &cols(&[col(1, 300, 1), col(301, 301, 2), col(302, 16_384, 1)]),
            ""
        ),
        [102.0, 102.0, 121.0, 102.0, 102.0]
    );
    // Cells stand in for the columns they fill: only A is in the Normal font.
    assert_eq!(
        units(&cols(&[col(2, 16_384, 1)]), ""),
        [90.0, 102.0, 121.0, 121.0, 90.0]
    );
    // One column left to the Normal font brings its row back.
    for runs in [
        vec![col(1, 16_383, 1)],
        vec![col(1, 300, 1), col(302, 16_384, 1)],
    ] {
        assert_eq!(units(&cols(&runs), ""), [121.0; 5]);
    }
    // A row's own style covers the columns it has no cell in.
    assert_eq!(
        units("", r#" s="1" customFormat="1""#),
        [90.0, 102.0, 121.0, 121.0, 121.0]
    );
}

/// Windows Excel adds one screen pixel (six device units under Calibri 11) to
/// an automatic row for `thickTop` and one for `thickBot`, both to the flagged
/// row: 127 units with either and 133 with both, the next row 121
/// (issue #2735).
#[test]
fn windows_thick_boundaries_add_a_pixel_to_their_own_row() {
    let cell = |row: u32| inline_cell(&format!("A{row}"));
    let rows: String = [
        format!(r#"<row r="1" thickBot="1">{}</row>"#, cell(1)),
        format!(r#"<row r="2">{}</row>"#, cell(2)),
        format!(r#"<row r="3" thickTop="1">{}</row>"#, cell(3)),
        format!(r#"<row r="4" thickTop="1" thickBot="1">{}</row>"#, cell(4)),
        format!(r#"<row r="5">{}</row>"#, cell(5)),
    ]
    .concat();
    let data = workbook(
        "Calibri",
        11.0,
        r#"<sheetFormatPr defaultRowHeight="15"/>"#,
        &rows,
    );
    let units: Vec<f64> = sheet_pages(&data, Layout::Windows)[0]
        .table
        .rows
        .iter()
        .map(|row| (row.height.expect("a fixed row") * DEVICE_UNITS_PER_PT).round())
        .collect();
    assert_eq!(units, [127.0, 121.0, 127.0, 133.0, 121.0]);
}

/// Bold faces take their own screen row, for one line and for each wrapped
/// one: Arial 11 bold is 20 pixels where the regular face is 19, and Times New
/// Roman 11 bold 19 where the regular is 20. Under Calibri 7 (12 pixels, 79
/// device units) Windows Excel prints 131 and 125 units, and 263 and 250 for
/// two lines (issue #2740).
#[test]
fn windows_rows_take_the_bold_faces_height() {
    let units = |family: &str, bold: &str| -> Vec<f64> {
        let cell = |reference: &str, style: u32, text: &str| {
            format!(
                r#"<c r="{reference}" s="{style}" t="inlineStr"><is><t xml:space="preserve">{text}</t></is></c>"#
            )
        };
        let data = workbook_with_fonts(
            "Calibri",
            7.0,
            &format!(r#"<font>{bold}<sz val="11"/><name val="{family}"/><family val="2"/></font>"#),
            r#"<sheetFormatPr defaultRowHeight="9"/>"#,
            &format!(
                r#"<row r="1">{}</row><row r="2">{}</row>"#,
                cell("A1", 1, "x"),
                cell("A2", 2, "x&#10;x")
            ),
            None,
            "",
            r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1" applyAlignment="1"><alignment vertical="top"/></xf><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>"#,
            1,
        );
        sheet_pages(&data, Layout::Windows)[0]
            .table
            .rows
            .iter()
            .filter_map(|row| row.height.or(row.minimum_height))
            .map(|height_pt| (height_pt * DEVICE_UNITS_PER_PT).round())
            .collect()
    };
    assert_eq!(units("Arial", ""), [125.0, 250.0]);
    assert_eq!(units("Arial", "<b/>"), [131.0, 263.0]);
    assert_eq!(units("Times New Roman", ""), [131.0, 263.0]);
    assert_eq!(units("Times New Roman", "<b/>"), [125.0, 250.0]);
}

/// A cell font that states no size, as Google Sheets writes them, asks for the
/// row its face takes at the Normal font's: under Arial 14, 149 device units
/// for Calibri where Arial's own row takes 143 (Windows Excel).
#[test]
fn windows_rows_size_a_font_without_a_size_as_the_normal_one() {
    let data = workbook_with_fonts(
        "Arial",
        14.0,
        r#"<font><name val="Calibri"/></font>"#,
        r#"<sheetFormatPr defaultRowHeight="15"/>"#,
        r#"<row r="1"><c r="A1" s="1" t="inlineStr"><is><t>x</t></is></c></row>"#,
        None,
        "",
        r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/>"#,
        1,
    );
    let height_pt = sheet_pages(&data, Layout::Windows)[0].table.rows[0].height;
    let units = (height_pt.expect("a fixed row") * DEVICE_UNITS_PER_PT).round();
    assert_eq!(units, 149.0);
}

/// Bottom-aligned cells share the row's baseline, so the row holds the
/// deepest descent under the tallest rise. Under Calibri 11 (20 pixels, 121
/// device units) Windows Excel prints an Arial 12 row at 21 pixels where Arial
/// 12 alone takes 20, and two and three wrapped Arial 10 lines at 35 and 52
/// where the lines alone take 34 and 51. Top-aligned cells add nothing
/// (issue #2741).
#[test]
fn windows_rows_hold_their_fonts_on_one_baseline() {
    let units = |alignment: &str| -> Vec<f64> {
        let cell = |row: u32, style: u32, text: &str| {
            format!(
                r#"<row r="{row}"><c r="A{row}" s="{style}" t="inlineStr"><is><t xml:space="preserve">{text}</t></is></c></row>"#
            )
        };
        let xf = |font: u32| {
            format!(
                r#"<xf numFmtId="0" fontId="{font}" fillId="0" borderId="0" xfId="0" applyFont="1" applyAlignment="1"><alignment {alignment} wrapText="1"/></xf>"#
            )
        };
        let font = |family: &str, size: u32| {
            format!(r#"<font><sz val="{size}"/><name val="{family}"/><family val="2"/></font>"#)
        };
        let data = workbook_with_fonts(
            "Calibri",
            11.0,
            &[
                font("Arial", 12),
                font("Trebuchet MS", 9),
                font("Arial", 10),
            ]
            .concat(),
            r#"<sheetFormatPr defaultRowHeight="15"/>"#,
            &[
                cell(1, 1, "x"),
                cell(2, 2, "x"),
                cell(3, 3, "x"),
                cell(4, 3, "x&#10;x"),
                cell(5, 3, "x&#10;x&#10;x"),
            ]
            .concat(),
            None,
            "",
            &[xf(1), xf(2), xf(3)].concat(),
            1,
        );
        sheet_pages(&data, Layout::Windows)[0]
            .table
            .rows
            .iter()
            .filter_map(|row| row.height.or(row.minimum_height))
            .map(|height_pt| (height_pt * DEVICE_UNITS_PER_PT).round())
            .collect()
    };
    assert_eq!(units(""), [127.0, 133.0, 121.0, 211.0, 314.0]);
    assert_eq!(
        units(r#"vertical="top""#),
        [121.0, 121.0, 121.0, 205.0, 308.0]
    );
    assert_eq!(
        units(r#"vertical="center""#),
        [121.0, 121.0, 121.0, 205.0, 308.0]
    );
}

/// `family val="0"` states no class, so an absent Normal font gives way to
/// the same stand-in as without the element.
#[test]
fn a_normal_font_of_class_zero_has_no_class() {
    let family = |class: &str| {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("xl/styles.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        let xml = format!(
            r#"<styleSheet><fonts><font><sz val="10"/><name val="Tms Rmn"/>{class}</font></fonts></styleSheet>"#
        );
        std::io::Write::write_all(&mut zip, xml.as_bytes()).unwrap();
        let data = zip.finish().unwrap().into_inner();
        super::super::xlsx_cells::extract_normal_font(
            &data,
            None,
            crate::config::XlsxUiScript::Latin,
            Layout::Windows,
        )
        .expect("a Normal font")
        .grid_family()
        .to_string()
    };
    assert_eq!(family(""), "Times New Roman");
    assert_eq!(family(r#"<family val="0"/>"#), "Times New Roman");
    assert_eq!(family(r#"<family val="2"/>"#), "Arial");
}
