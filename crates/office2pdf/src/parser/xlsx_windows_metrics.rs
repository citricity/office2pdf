//! Column widths and row heights as Excel for Microsoft 365 on Windows prints
//! them (`Layout::Windows`, issue #2517).
//!
//! Excel on Windows lays a printed sheet out on the printer's own grid, 600
//! device units to the inch (0.12pt each), and derives both tracks from the
//! workbook's Normal font twice: once at screen resolution (96 dpi), where
//! the stored widths and heights are defined, and once at printer
//! resolution. Measured on one-factor synthetic workbooks exported with
//! `ExportAsFixedFormat` from Excel for Microsoft 365 on Windows, nine faces
//! at eight sizes each (Letter, 100%, no `<cols>` beyond the probe columns):
//!
//! - A column `w` characters wide is
//!   `floor((floor(256w) + floor(128/S)) × S / 256)` screen pixels, with `S` the Normal font's maximum digit width in screen
//!   pixels, and prints at `round(pixels × P / S)` device units, with `P` the
//!   same digit width in device units. A default column (no `<col>`, no
//!   `defaultColWidth`) is `baseColWidth × S` pixels plus the
//!   `2 × ceil(S / 4) + 1` pixel padding, rounded up to a multiple of 8
//!   pixels; with no `<sheetFormatPr>` the base is 8, as when the element is
//!   present without the attribute (Excel for Mac uses 10 there).
//! - A row prints at `floor(h × R / H + 0.1)` device units, where `h` is its
//!   worksheet height in points, `H` the Normal font's own default row on
//!   screen (in points) and `R` that row in device units. A row with no
//!   custom height prints exactly `R`, or the scaled screen row of a taller
//!   cell font; Excel recomputes such a row even when it caches an `ht`.
//!
//! `S`, `P`, `H` and `R` come from [`MEASURED`] where the face and size were
//! measured, else from the face's digit advance and line pitch.

use std::borrow::Cow;

use super::xlsx_cells::NormalFont;

/// Device units per point on the 600-dpi grid Excel prints a sheet on.
const DEVICE_UNITS_PER_PT: f64 = 600.0 / 72.0;

/// Screen pixels per point at the 96-dpi resolution stored widths refer to.
const SCREEN_PX_PER_PT: f64 = 96.0 / 72.0;

/// Excel's own default Normal font, used when a workbook has no readable one.
const DEFAULT_FAMILY: &str = "Calibri";
const DEFAULT_SIZE_PT: f64 = 11.0;

/// How far inside the stated left and top margins Windows Excel starts the
/// grid: 4.5 device units. Its first gridline prints at 50.94 x 54.54 under
/// 0.7in and 0.75in margins, at every print scale measured (50-150%), so the
/// inset is paper space, not sheet space. Drawings start at the margins
/// themselves.
pub(crate) const GRID_INSET_PT: f64 = 0.54;

/// The room Windows Excel keeps past the grid's far edges, beyond the grid
/// inset at the near ones: 3 device units. On A4 (4961 x 7016 units) at 0.7in
/// side margins, columns totalling 4113 units stay on the page and 4114 move
/// to the next; at 1in top and bottom margins, rows totalling 5808 units stay
/// and 5809 move. Both leave the inset and this room 7-8 units together (the
/// Letter probe's 4246 and 4253 of 4260 agree), so 4.5 + 3 sits inside both
/// bounds (issue #2609).
const GRID_FRAME_PT: f64 = 0.36;

/// The page box Windows Excel prints metric paper (ISO A and the rest) on,
/// for the worksheet `paperSize` `code`: the paper's millimetre size rounded
/// to whole device units of the 600-dpi grid. Its A4 exports are 595.32 x 841.92pt (4961 x
/// 7016 units), A3 841.92 x 1190.52pt and A6 297.6 x 419.52pt, where Excel
/// for Mac prints on whole points (595 x 842pt for A4, issue #1730). The
/// 0.32pt of A4 width decides whether a sheet's last column fits. `None` for
/// paper this does not cover, which keeps the shared box.
pub(super) fn iso_paper_box(code: u32) -> Option<crate::ir::PageSize> {
    let (width_mm, height_mm): (f64, f64) = match code {
        8 => (297.0, 420.0),      // A3
        9 | 10 => (210.0, 297.0), // A4 / A4 Small
        11 => (148.0, 210.0),     // A5
        // The other metric papers (A6's export is 297.6 x 419.52pt).
        _ => super::metric_paper_mm(code)?,
    };
    let device_pt = |mm: f64| (mm / 25.4 * 600.0).round() / DEVICE_UNITS_PER_PT;
    Some(crate::ir::PageSize {
        width: device_pt(width_mm),
        height: device_pt(height_mm),
    })
}

/// The margins a sheet prints its grid inside on Windows: the stated
/// margins, not floored to whole points as Excel for Mac lays them out, with
/// the grid inset at the near edges and the frame's room at the far ones.
pub(super) fn grid_margins(stated: crate::ir::Margins) -> crate::ir::Margins {
    crate::ir::Margins {
        top: stated.top + GRID_INSET_PT,
        bottom: stated.bottom + GRID_FRAME_PT,
        left: stated.left + GRID_INSET_PT,
        right: stated.right + GRID_FRAME_PT,
    }
}

/// Points Excel on Windows starts a left-aligned cell's pen right of the
/// column's left gridline: a quarter of the cell font's printed digit width,
/// rounded up, plus 3.5 device units. Exact at every face and size of the
/// metric sweep (86 Normal fonts, issue #2517).
pub(super) fn cell_left_inset_pt(family: &str, size_pt: f64) -> f64 {
    let metrics: WindowsFontMetrics = font_metrics(family, size_pt);
    ((metrics.printer_digit_units / 4.0).ceil() + 3.5) / DEVICE_UNITS_PER_PT
}

/// Points Excel on Windows ends a right-aligned cell's text left of the
/// column's right gridline: the left inset's rule, which Calibri 8/11/24,
/// Arial 10 and Aptos 11 probes bear out to 1.4 device units (Arial 36 ends
/// 3 units nearer the gridline). Excel for Mac's right side is a whole point
/// narrower than its left; Windows's is not.
pub(super) fn cell_right_inset_pt(family: &str, size_pt: f64) -> f64 {
    cell_left_inset_pt(family, size_pt)
}

#[path = "xlsx_windows_screen_advances.rs"]
mod screen_advances;

/// Screen pixels of the column width Windows Excel takes off a wrapped
/// line, per pixel of the same width in Calibri 11's 7-pixel digits (see
/// [`screen_wrapped_line_count`]).
const SCREEN_WRAP_SHRINK_PER_CALIBRI_PX: f64 = 1.0 / 33.0;

/// Screen pixels of a 7-pixel-digit column per character of column width.
const CALIBRI_11_SCREEN_DIGIT_PX: f64 = 7.0;

/// The screen pixels per em GDI sets a face at `size_pt` in on a 96-dpi
/// screen.
fn screen_ppem(size_pt: f64) -> f64 {
    ppem(size_pt, SCREEN_PX_PER_PT)
}

/// Each character of `text` in `family` at `size_pt` (bold or not) as it
/// advances on a 96-dpi Windows screen, in pixels; `None` where the face's
/// screen advances are not known or a character is not in the face.
///
/// GDI's hinted advances (`GetCharWidth32W`) of Arial, Calibri, Segoe UI,
/// Tahoma, Times New Roman and Verdana are measured at the pixel ems of their
/// common sizes, and Aptos Narrow's off Excel's autofit (see
/// `screen_advances`). Past Latin-1 an accented letter takes its base
/// letter's advance, and any other character the face's own at the screen em,
/// rounded, which is GDI's width for 247 of Calibri's 255 Cyrillic glyphs.
/// Aptos Narrow is rounded so at its other sizes too: that is the measured
/// advance of 386 of its 388 ASCII advances at 10 and 12 points.
fn screen_advances_px(family: &str, size_pt: f64, bold: bool, text: &str) -> Option<Vec<f64>> {
    let ppem: f64 = screen_ppem(size_pt);
    let table: Option<&[u8; 224]> = screen_advances::SCREEN_ADVANCES
        .iter()
        .find(|(face, table_ppem, table_bold, _)| {
            face.eq_ignore_ascii_case(family)
                && f64::from(*table_ppem) == ppem
                && *table_bold == bold
        })
        .map(|(_, _, _, table)| table);
    let is_aptos_narrow: bool = family.eq_ignore_ascii_case(APTOS_NARROW_FAMILY);
    if table.is_none() && !is_aptos_narrow {
        return None;
    }
    let measured_px = |ch: char| -> Option<f64> {
        let index: usize = (ch as usize).checked_sub(0x20)?;
        table?.get(index).map(|advance| f64::from(*advance))
    };
    text.chars()
        .map(|ch| {
            if let Some(advance_px) = measured_px(ch).or_else(|| measured_px(base_letter(ch)?)) {
                return Some(advance_px);
            }
            let mut utf8: [u8; 4] = [0; 4];
            let ch: &str = ch.encode_utf8(&mut utf8);
            let advances_em: Vec<f64> = if is_aptos_narrow {
                crate::render::sheet_stand_in_advances::reference_advances_em(family, bold, ch)?
            } else {
                crate::render::pdf::glyph_advances_em(family, bold, ch)?
            };
            Some(round_half_up(advances_em.first()? * ppem))
        })
        .collect()
}

/// The unaccented Latin letter `ch` is drawn on, for a letter past Latin-1.
fn base_letter(ch: char) -> Option<char> {
    use unicode_normalization::UnicodeNormalization;

    let base: char = match ch {
        '\u{111}' => 'd',
        '\u{131}' => 'i',
        '\u{142}' => 'l',
        _ => ch.nfd().next()?,
    };
    base.is_ascii_alphabetic().then_some(base)
}

/// The line count Excel on Windows autofits a wrapped cell's row to, from
/// its runs laid out on screen in a column `column_px` screen pixels wide,
/// less `indent_px` of indent, under a Normal font whose digits are
/// `normal_digit_px` wide; `None` where the screen widths of a run's face
/// are not known (see [`screen_advances_px`]), the text holds a tab, or a
/// character the face cannot measure.
///
/// Excel breaks a line at a space or after a hyphen, and a word wider than
/// the line starts a line of its own and breaks at the character where the
/// line fills. A line feed starts a line, and a final one adds an empty line.
/// On screen a line holds the column's pixels less 4.5 and less a 33rd of
/// the pixels the column would be in Calibri 11's 7-pixel digits: for a
/// Calibri 11 Normal font `column_px × 32/33 − 4.5`, exact for every row of
/// Windows Excel exports of 444 wrapped Calibri 11 cells (sentences, paths
/// and long words) in columns of 59 to 280 pixels, where no constant inset
/// fits them all. The same rule fits Windows exports of about 1,700 wrapped
/// cells in eleven other faces and sizes (Arial 8, 9 and 10, Calibri 10 and
/// 12, Tahoma 8 and 10, Times New Roman 10 bold, Verdana 10, bold Arial and
/// Calibri 10), under Calibri 11 and under Normal fonts with 6- and 8-pixel
/// digits, to within a row or two in each 30-row column, where the take-off
/// follows the column's width in characters and not its pixels.
pub(super) fn screen_wrapped_line_count(
    runs: &[crate::ir::Run],
    column_px: f64,
    indent_px: f64,
    normal_digit_px: f64,
) -> Option<usize> {
    let calibri_px: f64 = column_px * CALIBRI_11_SCREEN_DIGIT_PX / normal_digit_px;
    let available_px: f64 =
        column_px - calibri_px * SCREEN_WRAP_SHRINK_PER_CALIBRI_PX - 4.5 - indent_px;
    let mut glyphs: Vec<(char, f64)> = Vec::new();
    for run in runs {
        let family: &str = run.style.font_family.as_deref()?;
        let size_pt: f64 = run.style.font_size?;
        let bold: bool = run.style.bold == Some(true);
        if run.text.contains('\t') {
            return None;
        }
        let text: String = run.text.chars().filter(|ch| *ch != '\r').collect();
        let printable: String = text.chars().filter(|ch| *ch != '\n').collect();
        let mut advances = screen_advances_px(family, size_pt, bold, &printable)?.into_iter();
        for ch in text.chars() {
            if ch == '\n' {
                glyphs.push(('\n', 0.0));
            } else {
                glyphs.push((ch, advances.next()?));
            }
        }
    }
    Some(
        glyphs
            .split(|(ch, _)| *ch == '\n')
            .map(|line| excel_wrapped_line_count(line, available_px))
            .sum(),
    )
}

/// How many lines Excel breaks one paragraph of measured glyphs into at
/// `available` (see [`screen_wrapped_line_count`]). Spaces at a break hang
/// past the line; an empty paragraph is one line.
fn excel_wrapped_line_count(glyphs: &[(char, f64)], available: f64) -> usize {
    let mut lines: usize = 1;
    let mut line_width: f64 = 0.0;
    let mut line_is_empty: bool = true;
    let mut opens_paragraph: bool = true;
    let mut index: usize = 0;
    while index < glyphs.len() {
        let mut space_width: f64 = 0.0;
        while index < glyphs.len() && glyphs[index].0 == ' ' {
            space_width += glyphs[index].1;
            index += 1;
        }
        let start: usize = index;
        while index < glyphs.len() && glyphs[index].0 != ' ' {
            index += 1;
            if glyphs[index - 1].0 == '-' {
                break;
            }
        }
        let word: &[(char, f64)] = &glyphs[start..index];
        if word.is_empty() {
            continue;
        }
        let word_width: f64 = word.iter().map(|(_, width)| width).sum();
        let lead: f64 = if line_is_empty && !opens_paragraph {
            0.0
        } else {
            space_width
        };
        opens_paragraph = false;
        if line_width + lead + word_width <= available {
            line_width += lead + word_width;
            line_is_empty = false;
            continue;
        }
        if !line_is_empty {
            lines += 1;
            line_width = 0.0;
        }
        if word_width <= available {
            line_width = word_width;
            line_is_empty = false;
            continue;
        }
        for (_, width) in word {
            if line_width > 0.0 && line_width + width > available {
                lines += 1;
                line_width = *width;
            } else {
                line_width += width;
            }
        }
        line_is_empty = false;
    }
    lines
}

/// The tallest row Excel stores, in worksheet points.
pub(super) const MAX_ROW_HEIGHT_PT: f64 = 409.5;

/// The worksheet height of a row a sheet with no `<sheetFormatPr>` does not
/// write.
const MISSING_FORMAT_ROW_HEIGHT_PT: f64 = 15.0;

/// Calibri's line pitch (`usWinAscent + usWinDescent`, 2500/2048em): the
/// fallback when a face's own metrics cannot be read.
const CALIBRI_PITCH_EM: f64 = 2500.0 / 2048.0;

/// One face at one size, as Excel on Windows measures it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct WindowsFontMetrics {
    /// Maximum digit width in screen pixels (`S`).
    screen_digit_px: f64,
    /// Maximum digit width in printer device units (`P`).
    printer_digit_units: f64,
    /// The face's default row on screen, in pixels (`H` × 4/3).
    screen_row_px: f64,
    /// The face's default row in printer device units (`R`).
    printer_row_units: f64,
}

/// `(size, S, P, screen row px, printer row units)` per face, read off the
/// gridlines of Windows Excel exports of one-factor synthetic workbooks
/// (issue #2517). Each workbook's Normal font is the face at that size; its
/// columns are 1, 8.43, 2.5 and 13.57 characters wide plus default ones, and
/// its rows are three automatic, three `ht="15"` and three `ht="30"` custom
/// rows. Calibri, Arial and Aptos are measured at 7-36pt, the other faces at
/// 8-20pt. `P` and `R` are exact device-unit counts; `S` and the screen row
/// are the only values consistent with every measured column and row. Where
/// a large face pushed the probe columns onto a second page (Calibri 36,
/// Arial and Aptos 28 and 36), `S` is the digit-advance rule's, which every
/// other measured size of those faces bears out.
///
/// The last five faces were read off automatic rows only: `R` from the face as
/// the Normal font, the screen row from it as a cell font under Calibri 7
/// (issue #2727). Their digit widths are the derived ones, which match.
type MeasuredSizes = &'static [(f64, u16, u16, u16, u16)];
const MEASURED: &[(&str, MeasuredSizes)] = &[
    (
        "Aptos",
        &[
            (7.0, 5, 31, 12, 84),
            (8.0, 6, 36, 15, 95),
            (9.0, 6, 40, 16, 106),
            (10.0, 7, 44, 18, 116),
            (11.0, 8, 49, 20, 127),
            (12.0, 9, 53, 21, 137),
            (13.0, 9, 58, 23, 148),
            (14.0, 10, 62, 25, 159),
            (16.0, 11, 71, 28, 180),
            (18.0, 13, 80, 32, 201),
            (20.0, 14, 89, 35, 225),
            (22.0, 15, 98, 38, 245),
            (24.0, 17, 107, 42, 267),
            (28.0, 20, 124, 48, 309),
            (36.0, 26, 160, 62, 396),
        ],
    ),
    (
        "Arial",
        &[
            (7.0, 5, 32, 12, 76),
            (8.0, 6, 37, 15, 85),
            (9.0, 7, 42, 16, 93),
            (10.0, 7, 46, 17, 103),
            (11.0, 8, 51, 19, 114),
            (12.0, 9, 56, 20, 123),
            (13.0, 9, 60, 22, 132),
            (14.0, 11, 65, 24, 143),
            (16.0, 12, 74, 27, 161),
            (18.0, 13, 83, 31, 181),
            (20.0, 15, 93, 34, 200),
            (22.0, 16, 102, 36, 218),
            (24.0, 18, 111, 40, 238),
            (28.0, 21, 130, 46, 275),
            (36.0, 27, 167, 59, 354),
        ],
    ),
    (
        "Calibri",
        &[
            (7.0, 5, 29, 12, 79),
            (8.0, 6, 34, 15, 90),
            (9.0, 6, 38, 16, 99),
            (10.0, 7, 42, 17, 109),
            (11.0, 7, 47, 20, 121),
            (12.0, 8, 51, 21, 130),
            (13.0, 9, 55, 23, 140),
            (14.0, 10, 59, 25, 150),
            (16.0, 11, 67, 28, 171),
            (18.0, 12, 76, 31, 191),
            (20.0, 14, 85, 35, 212),
            (22.0, 15, 93, 38, 231),
            (24.0, 16, 101, 42, 252),
            (28.0, 19, 118, 48, 293),
            (36.0, 24, 152, 62, 375),
        ],
    ),
    (
        "Cambria",
        &[
            (8.0, 6, 37, 14, 87),
            (9.0, 7, 42, 16, 96),
            (10.0, 7, 46, 17, 105),
            (11.0, 8, 51, 19, 115),
            (12.0, 9, 55, 21, 125),
            (14.0, 11, 65, 24, 145),
            (16.0, 12, 74, 27, 164),
            (20.0, 15, 92, 34, 204),
        ],
    ),
    (
        "Courier New",
        &[
            (8.0, 7, 40, 15, 79),
            (9.0, 7, 45, 16, 88),
            (10.0, 8, 50, 18, 96),
            (11.0, 9, 55, 20, 107),
            (12.0, 10, 60, 21, 115),
            (14.0, 11, 70, 25, 133),
            (16.0, 13, 80, 28, 151),
            (20.0, 16, 100, 35, 187),
        ],
    ),
    (
        "Segoe UI",
        &[
            (8.0, 6, 36, 14, 102),
            (9.0, 6, 40, 16, 114),
            (10.0, 7, 45, 19, 124),
            (11.0, 8, 50, 22, 138),
            (12.0, 9, 54, 23, 148),
            (14.0, 10, 63, 27, 171),
            (16.0, 11, 72, 34, 192),
            (20.0, 15, 90, 41, 241),
        ],
    ),
    (
        "Tahoma",
        &[
            (8.0, 6, 37, 14, 89),
            (9.0, 7, 41, 15, 98),
            (10.0, 7, 45, 17, 108),
            (11.0, 8, 50, 19, 119),
            (12.0, 9, 55, 20, 129),
            (14.0, 10, 64, 24, 149),
            (16.0, 11, 73, 26, 168),
            (20.0, 15, 91, 34, 209),
        ],
    ),
    (
        "Times New Roman",
        &[
            (8.0, 6, 34, 15, 87),
            (9.0, 6, 38, 16, 96),
            (10.0, 6, 42, 17, 106),
            (11.0, 7, 46, 20, 116),
            (12.0, 8, 50, 21, 126),
            (14.0, 9, 59, 25, 145),
            (16.0, 11, 67, 27, 165),
            (20.0, 14, 84, 35, 203),
        ],
    ),
    (
        "Verdana",
        &[
            (8.0, 7, 43, 14, 88),
            (9.0, 8, 48, 15, 100),
            (10.0, 8, 53, 17, 108),
            (11.0, 10, 58, 19, 122),
            (12.0, 10, 64, 20, 129),
            (14.0, 12, 74, 24, 150),
            (16.0, 13, 85, 26, 169),
            (20.0, 17, 106, 33, 210),
        ],
    ),
    (
        "Arial Narrow",
        &[
            (8.0, 5, 31, 17, 86),
            (9.0, 5, 34, 18, 97),
            (10.0, 6, 38, 17, 106),
            (11.0, 7, 42, 22, 116),
            (12.0, 7, 46, 21, 126),
            (14.0, 9, 53, 24, 143),
        ],
    ),
    (
        "Century Gothic",
        &[
            (8.0, 6, 37, 18, 91),
            (9.0, 7, 42, 19, 99),
            (10.0, 7, 46, 18, 108),
            (11.0, 8, 51, 22, 119),
            (12.0, 9, 55, 23, 128),
            (14.0, 11, 65, 24, 151),
            (16.0, 12, 74, 26, 169),
            (18.0, 13, 83, 32, 193),
            (20.0, 15, 93, 35, 212),
        ],
    ),
    (
        "Comic Sans MS",
        &[
            (8.0, 7, 41, 17, 111),
            (9.0, 7, 46, 19, 121),
            (10.0, 8, 51, 20, 133),
            (11.0, 9, 56, 22, 147),
            (12.0, 10, 61, 26, 159),
            (14.0, 12, 71, 28, 183),
            (16.0, 13, 81, 32, 206),
            (18.0, 15, 92, 36, 234),
            (20.0, 16, 102, 42, 256),
        ],
    ),
    (
        "Malgun Gothic",
        &[
            (8.0, 6, 37, 15, 102),
            (9.0, 7, 41, 16, 114),
            (10.0, 7, 46, 18, 124),
            (11.0, 8, 51, 22, 139),
            (12.0, 9, 55, 23, 149),
            (14.0, 10, 64, 27, 172),
            (16.0, 12, 73, 35, 192),
            (18.0, 13, 83, 35, 219),
            (20.0, 15, 92, 42, 242),
        ],
    ),
    (
        "Trebuchet MS",
        &[
            (8.0, 6, 35, 18, 92),
            (9.0, 6, 39, 20, 103),
            (10.0, 7, 44, 20, 113),
            (11.0, 8, 48, 22, 124),
            (12.0, 8, 52, 24, 133),
            (14.0, 10, 61, 25, 154),
            (16.0, 11, 70, 28, 174),
            (18.0, 13, 79, 31, 195),
            (20.0, 14, 88, 37, 216),
        ],
    ),
];

/// The metrics of the Normal font, or of Excel's default Calibri 11 when the
/// workbook has none Excel could read.
///
/// On the chartsheet print grid (`NormalFont::chartsheet_print_grid`) the
/// screen pixels stay the font's, but each prints at the device units of
/// that grid: measured with Arial 10, Calibri 11, Times New Roman 12 and
/// Verdana 10 Normal fonts, every column printed `px × 47/7` units and every
/// row, custom or not, `px × 127/20` (issue #2617).
pub(super) fn normal_font_metrics(normal_font: Option<&NormalFont>) -> WindowsFontMetrics {
    let metrics: WindowsFontMetrics = match normal_font {
        Some(font) => font_metrics(font.grid_family(), font.size_pt),
        None => font_metrics(DEFAULT_FAMILY, DEFAULT_SIZE_PT),
    };
    if !normal_font.is_some_and(|font| font.chartsheet_print_grid) {
        return metrics;
    }
    WindowsFontMetrics {
        printer_digit_units: metrics.screen_digit_px * CHARTSHEET_GRID_COLUMN_UNITS_PER_PX,
        printer_row_units: metrics.screen_row_px * CHARTSHEET_GRID_ROW_UNITS_PER_PX,
        ..metrics
    }
}

/// Device units per screen pixel of a column on the chartsheet print grid.
const CHARTSHEET_GRID_COLUMN_UNITS_PER_PX: f64 = 47.0 / 7.0;

/// Device units per screen pixel of a row on the chartsheet print grid.
const CHARTSHEET_GRID_ROW_UNITS_PER_PX: f64 = 127.0 / 20.0;

/// The metrics of `family` at `size_pt`: measured where [`MEASURED`] lists
/// them, else derived from the face's digit advance and line pitch.
pub(super) fn font_metrics(family: &str, size_pt: f64) -> WindowsFontMetrics {
    let measured = |family: &str| -> Option<WindowsFontMetrics> {
        let family: &str = crate::render::font_subst::alias_family(family).unwrap_or(family);
        let (_, sizes) = MEASURED
            .iter()
            .find(|(face, _)| face.eq_ignore_ascii_case(family))?;
        let &(_, screen_digit_px, printer_digit_units, screen_row_px, printer_row_units) = sizes
            .iter()
            .find(|(size, ..)| (size - size_pt).abs() < 0.01)?;
        Some(WindowsFontMetrics {
            screen_digit_px: f64::from(screen_digit_px),
            printer_digit_units: f64::from(printer_digit_units),
            screen_row_px: f64::from(screen_row_px),
            printer_row_units: f64::from(printer_row_units),
        })
    };
    if let Some(metrics) = measured(family) {
        return metrics;
    }
    // Aptos Narrow prints its rows on Aptos's track and its columns on
    // Calibri's: Windows Excel exports of Aptos Narrow 8-20pt Normal fonts
    // space their rows exactly as Aptos's measured ones, and their columns as
    // Calibri's, whose 11pt digit is a pixel narrower on screen than its
    // advance rounds to.
    if family.eq_ignore_ascii_case(APTOS_NARROW_FAMILY)
        && let (Some(columns), Some(rows)) = (measured("Calibri"), measured("Aptos"))
    {
        return WindowsFontMetrics {
            screen_row_px: rows.screen_row_px,
            printer_row_units: rows.printer_row_units,
            ..columns
        };
    }
    derived_font_metrics(family, size_pt)
}

/// The Normal font of new workbooks in current Excel.
pub(super) const APTOS_NARROW_FAMILY: &str = "Aptos Narrow";

/// Integer pixels per em at `per_pt` pixels per point, as GDI rounds a font
/// size to its device.
fn ppem(size_pt: f64, per_pt: f64) -> f64 {
    round_half_up(size_pt * per_pt)
}

fn round_half_up(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// An estimate for faces and sizes [`MEASURED`] does not list. The digit
/// widths are the face's digit advance at the integer ppem of each device,
/// rounded: that reproduces every measured `P`, and every measured `S` but
/// four the faces' hinting moves (Calibri 11, Times New Roman 10, 11 and
/// 14). The rows are the face's line pitch at each device's ppem plus 2
/// screen pixels and 8 device units: within a pixel and a unit or two of most
/// measured rows, but no closed rule reproduces them all (Times New Roman and
/// Courier New sit 5-10 units off), which is why the measured table exists.
fn derived_font_metrics(family: &str, size_pt: f64) -> WindowsFontMetrics {
    let digit_em: f64 = super::xlsx_cells::digit_advance_em(family, false);
    let pitch_em: f64 = crate::render::pdf::font_line_metrics_em(family)
        .map(|(_, _, pitch)| pitch)
        .filter(|pitch| *pitch > 0.0)
        .unwrap_or(CALIBRI_PITCH_EM);
    let screen_ppem: f64 = ppem(size_pt, SCREEN_PX_PER_PT);
    let printer_ppem: f64 = ppem(size_pt, DEVICE_UNITS_PER_PT);
    WindowsFontMetrics {
        screen_digit_px: round_half_up(digit_em * screen_ppem).max(1.0),
        printer_digit_units: round_half_up(digit_em * printer_ppem).max(1.0),
        screen_row_px: round_half_up(pitch_em * screen_ppem) + 2.0,
        printer_row_units: round_half_up(pitch_em * printer_ppem) + 8.0,
    }
}

/// The print scale (`pageSetup@scale`, as a fraction) Excel rounds a sheet's
/// tracks at, or 1 where the sheet declares none or an out-of-range one.
///
/// Excel scales each track's 100% device-unit count and rounds it to a whole
/// device unit, halves up: measured at 50, 75 and 150% on a Calibri 11 sheet,
/// a 121-unit row prints 61, 91 and 182 units and a 47-unit column 24, 35 and
/// 71. The converter applies the scale to the whole page afterwards, so the
/// track is returned at 100% with that rounding folded in. A sheet fitted to
/// pages prints at a scale computed later; it keeps its declared one here.
pub(super) fn sheet_print_scale(sheet: &umya_spreadsheet::Worksheet) -> f64 {
    let percent: u32 = *sheet.get_page_setup().get_scale();
    if (10..=400).contains(&percent) {
        f64::from(percent) / 100.0
    } else {
        1.0
    }
}

/// Points, at 100%, of a track `units` device units long at 100% once Excel
/// has rounded it at `scale`.
fn units_at_scale_pt(units: f64, scale: f64) -> f64 {
    if (scale - 1.0).abs() < f64::EPSILON {
        return units / DEVICE_UNITS_PER_PT;
    }
    round_half_up(units * scale) / scale / DEVICE_UNITS_PER_PT
}

impl WindowsFontMetrics {
    /// Screen pixels of a column stored `width_chars` wide (ECMA-376
    /// §18.3.1.13's pixel conversion).
    fn column_px(&self, width_chars: f64) -> f64 {
        let digit: f64 = self.screen_digit_px;
        // The width is held in 1/256 characters first: 13.57 at a 15px digit
        // prints 203px, where the unrounded conversion gives 204.
        (((256.0 * width_chars + 1e-9).floor() + (128.0 / digit).floor()) * digit / 256.0).floor()
    }

    /// Points a column of `px` screen pixels prints at.
    fn printed_px_pt(&self, px: f64, scale: f64) -> f64 {
        units_at_scale_pt(
            round_half_up(px * self.printer_digit_units / self.screen_digit_px),
            scale,
        )
    }

    /// Screen pixels of a column that prints `printed_pt` wide at 100%: the
    /// inverse of [`Self::column_width_pt`] at a scale of 1.
    pub(super) fn column_px_of_printed_pt(&self, printed_pt: f64) -> f64 {
        (printed_pt * DEVICE_UNITS_PER_PT * self.screen_digit_px / self.printer_digit_units).round()
    }

    /// Points a column stored `width_chars` wide prints at, before the
    /// sheet's print `scale` (see [`sheet_print_scale`]) shrinks it.
    pub(super) fn column_width_pt(&self, width_chars: f64, scale: f64) -> f64 {
        self.printed_px_pt(self.column_px(width_chars), scale)
    }

    /// Points a column with no `<col>` entry prints at. A declared
    /// `defaultColWidth` prints like a stored width; otherwise the base
    /// (`baseColWidth`, else 8, with or without `<sheetFormatPr>`) gets the
    /// padding and is rounded up to a multiple of 8 pixels.
    pub(super) fn default_column_width_pt(
        &self,
        declared_width_chars: Option<f64>,
        declared_base_chars: Option<u32>,
        scale: f64,
    ) -> f64 {
        if let Some(width_chars) = declared_width_chars {
            return self.column_width_pt(width_chars, scale);
        }
        let digit: f64 = self.screen_digit_px;
        let base: f64 = f64::from(declared_base_chars.unwrap_or(8));
        let padded_px: f64 = base * digit + 2.0 * (digit / 4.0).ceil() + 1.0;
        self.printed_px_pt((padded_px / 8.0).ceil() * 8.0, scale)
    }

    /// Points the row-number gutter of printed headings is wide on a sheet
    /// whose last printed row is `last_row`: room for its digits, three at
    /// least. Measured in eight faces and sizes at three to six digits.
    pub(super) fn heading_gutter_width_pt(&self, last_row: u32) -> f64 {
        let digits: f64 = f64::from(last_row.max(1).ilog10() + 1).max(3.0);
        let digit: f64 = self.printer_digit_units;
        (digits * digit + 2.0 * (digit / 4.0).ceil() + 8.0) / DEVICE_UNITS_PER_PT
    }

    /// Printed points per worksheet point of the grid, across and down: a
    /// drawing's offset inside a cell prints at the ratio the cell's own
    /// track does.
    pub(super) fn grid_print_ratio(&self) -> (f64, f64) {
        (
            self.printer_digit_units
                / DEVICE_UNITS_PER_PT
                / (self.screen_digit_px / SCREEN_PX_PER_PT),
            self.printer_row_units / DEVICE_UNITS_PER_PT / self.screen_row_pt(),
        )
    }

    /// The face's maximum digit width on screen, in pixels (`S`).
    pub(super) fn screen_digit_px(&self) -> f64 {
        self.screen_digit_px
    }

    /// The face's default row on screen, in points.
    pub(super) fn screen_row_pt(&self) -> f64 {
        self.screen_row_px * 0.75
    }

    /// Points a row of worksheet height `height_pt` prints at under this
    /// Normal font, before the sheet's print `scale` shrinks it.
    pub(super) fn printed_row_pt(&self, height_pt: f64, scale: f64) -> f64 {
        let units: f64 = (height_pt * self.printer_row_units / self.screen_row_pt() + 0.1).floor();
        units_at_scale_pt(units.max(1.0), scale)
    }

    /// Points `boundaries` thick row boundaries add to an automatic row, each a
    /// screen pixel (issue #2735).
    pub(super) fn printed_row_boundaries_pt(&self, boundaries: u8, scale: f64) -> f64 {
        if boundaries == 0 {
            return 0.0;
        }
        self.printed_row_pt(f64::from(boundaries) / SCREEN_PX_PER_PT, scale)
    }

    /// Points a row Excel sizes itself prints at under this Normal font when
    /// nothing in it is taller than the Normal font.
    pub(super) fn printed_auto_row_pt(&self, scale: f64) -> f64 {
        // Whole units: only the chartsheet print grid's are not already.
        units_at_scale_pt(round_half_up(self.printer_row_units), scale)
    }
}

/// Points, at 100%, Excel on Windows advances each line of a cell set in
/// `family` at `size_pt`: one automatic row of that face and size on the
/// printer (`R`). Measured on wrapped cells of four lines each: Calibri 11
/// lines advance 121 device units (14.52pt), Arial 10 103, Arial 11 114,
/// Calibri 16 171 and Times New Roman 12 126, whatever the Normal font, as
/// in [`MEASURED`] (issue #2669).
pub(crate) fn windows_sheet_line_track_pt(family: &str, size_pt: f64) -> f64 {
    font_metrics(family, size_pt).printer_row_units / DEVICE_UNITS_PER_PT
}

/// The printed height of `row_idx` under Windows metrics, before any
/// row-boundary border points: a custom height scaled to the printer, else
/// the row Excel sizes from the tallest font its cells hold, those of its
/// columns' styles where it has no cell (see [`ColumnFontRows`]). A sheet whose default height is custom keeps that height for
/// rows that declare none.
pub(super) fn printed_row_height_pt(
    sheet: &umya_spreadsheet::Worksheet,
    row_idx: u32,
    normal_font: &NormalFont,
    defaults: DefaultRowHeight,
    column_font_rows: &ColumnFontRows,
) -> f64 {
    row_height_pt(
        sheet,
        row_idx,
        normal_font,
        defaults,
        Some(column_font_rows),
    )
}

/// [`printed_row_height_pt`] as if the row held only Normal-font cells: the
/// one-line track a wrapped Normal-font cell stacks its lines on, whatever
/// taller font another cell of the row uses.
pub(super) fn printed_normal_row_height_pt(
    sheet: &umya_spreadsheet::Worksheet,
    row_idx: u32,
    normal_font: &NormalFont,
    defaults: DefaultRowHeight,
) -> f64 {
    row_height_pt(sheet, row_idx, normal_font, defaults, None)
}

/// The printed height of the `ht` a row stores, whether or not it is
/// `customHeight`; `None` for a row that stores none.
pub(super) fn printed_stored_row_height_pt(
    sheet: &umya_spreadsheet::Worksheet,
    row_idx: u32,
    normal_font: &NormalFont,
) -> Option<f64> {
    let stored_pt: f64 = *sheet.get_row_dimension(&row_idx)?.get_height();
    (stored_pt > 0.0).then(|| {
        normal_font_metrics(Some(normal_font)).printed_row_pt(stored_pt, sheet_print_scale(sheet))
    })
}

/// The printed height of Excel's tallest row (409.5 worksheet points), which
/// no autofit grows a row past.
pub(super) fn printed_max_row_height_pt(
    sheet: &umya_spreadsheet::Worksheet,
    normal_font: &NormalFont,
) -> f64 {
    normal_font_metrics(Some(normal_font))
        .printed_row_pt(MAX_ROW_HEIGHT_PT, sheet_print_scale(sheet))
}

/// What a sheet's `<sheetFormatPr>` says of the rows with no custom height.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct DefaultRowHeight {
    /// Whether the sheet writes the element at all.
    declared: bool,
    /// Its `defaultRowHeight`, where `customHeight` makes that a set height.
    custom_pt: Option<f64>,
    /// Whether the set height is also that of the rows the sheet writes.
    sizes_written_rows: bool,
}

impl DefaultRowHeight {
    /// A set default sizes every row, however tall its fonts or its wrapped
    /// text, until one row of the sheet stores another height (`ht`, custom
    /// or not): Windows Excel then autofits all the rows the sheet writes
    /// without a custom height, and keeps the default for the others. With a
    /// 20pt default, one row stored at 14.5pt anywhere prints the written
    /// rows at their fonts' 14.5pt and a wrapped one at its four lines; with
    /// the rows stored at 20pt, or at nothing, all print at 20pt
    /// (issue #2734).
    pub(super) fn of(sheet: &umya_spreadsheet::Worksheet, declared: bool) -> Self {
        let format = sheet.get_sheet_format_properties();
        let custom_pt: Option<f64> = Some(*format.get_default_row_height())
            .filter(|height_pt| *format.get_custom_height() && *height_pt > 0.0);
        let sizes_written_rows: bool = custom_pt.is_some_and(|default_pt| {
            sheet
                .get_row_dimensions()
                .iter()
                .map(|row| *row.get_height())
                .all(|height_pt| height_pt <= 0.0 || height_pt == default_pt)
        });
        Self {
            declared,
            custom_pt,
            sizes_written_rows,
        }
    }

    /// Whether a row the sheet writes with no custom height prints at the
    /// default whatever it holds.
    pub(super) fn sizes_written_rows(self) -> bool {
        self.sizes_written_rows
    }
}

fn row_height_pt(
    sheet: &umya_spreadsheet::Worksheet,
    row_idx: u32,
    normal_font: &NormalFont,
    defaults: DefaultRowHeight,
    column_font_rows: Option<&ColumnFontRows>,
) -> f64 {
    let metrics: WindowsFontMetrics = normal_font_metrics(Some(normal_font));
    let scale: f64 = sheet_print_scale(sheet);
    let dimension: Option<&umya_spreadsheet::structs::Row> = sheet.get_row_dimension(&row_idx);
    if let Some(row) = dimension
        && *row.get_custom_height()
        && *row.get_height() > 0.0
    {
        return metrics.printed_row_pt(*row.get_height(), scale);
    }
    // A row the sheet does not write at all, on a sheet with no
    // `<sheetFormatPr>`, prints at the 15pt the element would default to,
    // scaled like any height; with the element, it is sized like a written
    // row (`<row>` with no cells included). Measured on Arial 10 and Calibri
    // 14 sheets: 121 and 120 units against their 103 and 150-unit rows.
    if dimension.is_none() && !defaults.declared {
        return metrics.printed_row_pt(MISSING_FORMAT_ROW_HEIGHT_PT, scale);
    }
    if let Some(default_pt) = defaults.custom_pt
        && (dimension.is_none() || defaults.sizes_written_rows)
    {
        return metrics.printed_row_pt(default_pt, scale);
    }
    let Some(column_font_rows) = column_font_rows else {
        return metrics.printed_auto_row_pt(scale);
    };
    let tallest_row_pt: f64 = baseline_row_pt(&row_font_rows(
        sheet,
        row_idx,
        normal_font,
        column_font_rows,
    ));
    if tallest_row_pt <= 0.0 || tallest_row_pt == metrics.screen_row_pt() {
        metrics.printed_auto_row_pt(scale)
    } else {
        metrics.printed_row_pt(tallest_row_pt, scale)
    }
}

/// What one line of a font asks of an automatic row, in points on screen.
#[derive(Debug, Clone, Copy, PartialEq)]
struct FontRow {
    /// The font's own row.
    row_pt: f64,
    /// The font's descent, where its cell stands on the row's baseline: a
    /// bottom-aligned cell in a measured face.
    descent_pt: Option<f64>,
}

/// The row that holds every one of `font_rows`, or 0 for none. Windows Excel
/// lines bottom-aligned cells up on one baseline, with the deepest descent
/// below it and the tallest rise above, so Arial 12 (20 pixels, 3 of them
/// descent) beside Calibri 11 (20 and 4) takes 21 pixels. A cell aligned
/// elsewhere counts at its own height only (issue #2741).
fn baseline_row_pt(font_rows: &[FontRow]) -> f64 {
    let deepest_pt: f64 = deepest_descent_pt(font_rows);
    font_rows
        .iter()
        .map(|font| {
            font.row_pt
                + font
                    .descent_pt
                    .map_or(0.0, |descent_pt| deepest_pt - descent_pt)
        })
        .fold(0.0, f64::max)
}

fn deepest_descent_pt(font_rows: &[FontRow]) -> f64 {
    font_rows
        .iter()
        .filter_map(|font| font.descent_pt)
        .fold(0.0, f64::max)
}

/// The deepest descent of the fonts of a row, in points on screen.
pub(super) fn row_deepest_descent_pt(
    sheet: &umya_spreadsheet::Worksheet,
    row_idx: u32,
    normal_font: &NormalFont,
    column_font_rows: &ColumnFontRows,
) -> f64 {
    deepest_descent_pt(&row_font_rows(
        sheet,
        row_idx,
        normal_font,
        column_font_rows,
    ))
}

/// The points a wrapped cell's lines are raised by in its row: how much deeper
/// the row's deepest descent is than the cell's own. Two Arial 10 lines in a
/// Calibri 11 workbook take 35 pixels, not 34 (issue #2741).
///
/// `row_deepest_pt` gives [`row_deepest_descent_pt`], which reads the whole
/// row and so is worked out once for all its cells.
pub(super) fn wrapped_cell_lift_pt(
    sheet: &umya_spreadsheet::Worksheet,
    cell: (u32, u32),
    normal_font: &NormalFont,
    row_deepest_pt: impl FnOnce() -> f64,
) -> f64 {
    let Some(own_descent_pt) = sheet
        .get_cell(cell)
        .and_then(|cell| style_font_row(cell.get_style(), normal_font))
        .and_then(|font| font.descent_pt)
    else {
        return 0.0;
    };
    row_deepest_pt() - own_descent_pt
}

/// What the fonts of all of a row's columns ask of it.
fn row_font_rows(
    sheet: &umya_spreadsheet::Worksheet,
    row_idx: u32,
    normal_font: &NormalFont,
    column_font_rows: &ColumnFontRows,
) -> Vec<FontRow> {
    let cells: Vec<&umya_spreadsheet::Cell> = sheet.get_collection_by_row(&row_idx);
    let mut cell_columns: Vec<u32> = cells
        .iter()
        .map(|cell| *cell.get_coordinate().get_col_num())
        .collect();
    cell_columns.sort_unstable();
    let row_style: Option<FontRow> = sheet
        .get_row_dimension(&row_idx)
        .map(|row| row.get_style())
        .and_then(|style| style_font_row(style, normal_font));
    cells
        .into_iter()
        .flat_map(|cell| cell_font_rows(cell, normal_font))
        .chain(column_font_rows.outside_cells(&cell_columns, row_style))
        .collect()
}

/// What the Normal font asks of a row, in a cell with no style of its own.
fn normal_font_row(normal_font: &NormalFont) -> FontRow {
    FontRow {
        row_pt: normal_font_metrics(Some(normal_font)).screen_row_pt(),
        descent_pt: screen_descent_pt(normal_font.grid_family(), normal_font.size_pt, false),
    }
}

/// What the font of `style` asks of a row; `None` where it states no font.
fn style_font_row(style: &umya_spreadsheet::Style, normal_font: &NormalFont) -> Option<FontRow> {
    let font = style.get_font()?;
    let row_pt: f64 = cell_font_screen_row_pt(font, Some(normal_font))?;
    let on_baseline: bool = style.get_alignment().is_none_or(|alignment| {
        *alignment.get_vertical() == umya_spreadsheet::VerticalAlignmentValues::Bottom
    }) && *font.get_vertical_text_alignment().get_val()
        == umya_spreadsheet::VerticalAlignmentRunValues::Baseline;
    let descent_pt: Option<f64> = on_baseline
        .then(|| {
            let printed = super::xlsx_style::printed_font_family(font, Some(normal_font));
            let family: &str = if printed.is_empty() {
                normal_font.grid_family()
            } else {
                &printed
            };
            let size_pt: f64 = stated_or_normal_size_pt(font, Some(normal_font))?;
            screen_descent_pt(family, size_pt, *font.get_bold())
        })
        .flatten();
    Some(FontRow { row_pt, descent_pt })
}

/// The sizes [`SCREEN_DESCENTS`] gives, in points.
const SCREEN_DESCENT_SIZES: [f64; 10] = [8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 16.0, 18.0, 20.0];

/// `(regular, bold)` descents in screen pixels per face, at each of
/// [`SCREEN_DESCENT_SIZES`]: how far Windows Excel raised four bottom-aligned
/// Arial 8 lines for a cell in that font beside them, over Arial 8's own 3
/// pixels (issue #2741). A 3 may stand for less: the method shows no shallower
/// descent than Arial 8's.
type FaceDescents = [(u8, u8); SCREEN_DESCENT_SIZES.len()];
const SCREEN_DESCENTS: &[(&str, FaceDescents)] = &[
    (
        "Aptos",
        [
            (3, 3),
            (3, 3),
            (4, 3),
            (4, 4),
            (4, 4),
            (5, 5),
            (5, 5),
            (6, 6),
            (7, 6),
            (7, 7),
        ],
    ),
    (
        "Arial",
        [
            (3, 3),
            (3, 3),
            (3, 3),
            (3, 4),
            (3, 4),
            (4, 4),
            (4, 4),
            (5, 5),
            (6, 6),
            (6, 7),
        ],
    ),
    (
        "Arial Narrow",
        [
            (4, 4),
            (4, 4),
            (3, 3),
            (5, 5),
            (4, 4),
            (5, 5),
            (4, 4),
            (5, 5),
            (6, 6),
            (6, 6),
        ],
    ),
    (
        "Calibri",
        [
            (3, 3),
            (3, 3),
            (3, 3),
            (4, 4),
            (4, 4),
            (5, 5),
            (5, 5),
            (6, 6),
            (6, 6),
            (7, 7),
        ],
    ),
    (
        "Cambria",
        [
            (3, 3),
            (3, 3),
            (3, 3),
            (3, 3),
            (4, 4),
            (4, 4),
            (4, 4),
            (5, 5),
            (5, 5),
            (6, 6),
        ],
    ),
    (
        "Century Gothic",
        [
            (5, 4),
            (5, 4),
            (4, 3),
            (5, 3),
            (5, 3),
            (4, 3),
            (4, 4),
            (4, 5),
            (6, 5),
            (6, 6),
        ],
    ),
    (
        "Comic Sans MS",
        [
            (4, 5),
            (5, 4),
            (5, 6),
            (5, 6),
            (7, 7),
            (7, 8),
            (7, 8),
            (8, 9),
            (9, 11),
            (11, 11),
        ],
    ),
    (
        "Courier New",
        [
            (3, 3),
            (3, 4),
            (4, 4),
            (4, 5),
            (4, 5),
            (5, 5),
            (5, 6),
            (6, 6),
            (7, 7),
            (7, 8),
        ],
    ),
    (
        "Malgun Gothic",
        [
            (3, 3),
            (3, 3),
            (4, 4),
            (5, 5),
            (5, 5),
            (6, 6),
            (6, 6),
            (9, 9),
            (8, 8),
            (10, 10),
        ],
    ),
    (
        "Segoe UI",
        [
            (3, 3),
            (3, 3),
            (4, 4),
            (5, 5),
            (5, 5),
            (6, 6),
            (6, 6),
            (9, 9),
            (8, 8),
            (10, 10),
        ],
    ),
    (
        "Tahoma",
        [
            (3, 3),
            (3, 3),
            (3, 3),
            (3, 3),
            (3, 3),
            (4, 4),
            (4, 4),
            (4, 4),
            (5, 5),
            (6, 6),
        ],
    ),
    (
        "Times New Roman",
        [
            (3, 3),
            (3, 3),
            (3, 3),
            (4, 3),
            (4, 4),
            (4, 4),
            (5, 5),
            (5, 5),
            (6, 5),
            (7, 6),
        ],
    ),
    (
        "Trebuchet MS",
        [
            (5, 5),
            (6, 6),
            (5, 5),
            (5, 5),
            (6, 6),
            (6, 6),
            (5, 5),
            (6, 6),
            (6, 6),
            (8, 8),
        ],
    ),
    (
        "Verdana",
        [
            (3, 3),
            (3, 3),
            (3, 3),
            (3, 3),
            (3, 3),
            (3, 3),
            (4, 4),
            (4, 4),
            (5, 5),
            (5, 5),
        ],
    ),
];

/// The screen descent, in points, of a measured face and size.
fn screen_descent_pt(family: &str, size_pt: f64, bold: bool) -> Option<f64> {
    let family: &str = crate::render::font_subst::alias_family(family).unwrap_or(family);
    let (_, descents) = SCREEN_DESCENTS
        .iter()
        .find(|(face, _)| face.eq_ignore_ascii_case(family))?;
    let index: usize = SCREEN_DESCENT_SIZES
        .iter()
        .position(|size| (size - size_pt).abs() < 0.01)?;
    let (regular_px, bold_px) = descents[index];
    Some(f64::from(if bold { bold_px } else { regular_px }) / SCREEN_PX_PER_PT)
}

/// The last column of a worksheet, XFD.
const LAST_COLUMN: u32 = 16_384;

/// What each column of a sheet asks of a row that has no cell in it: its `<col
/// style>` font's row, else the Normal font's.
///
/// Excel sizes an automatic row from the fonts of all 16,384 of its columns,
/// so a row is as tall as the Normal font's only while one of them still
/// takes it. With Calibri 8 set on every column of a Calibri 11 workbook,
/// Windows Excel prints 90-unit rows, whether or not the sheet writes them;
/// with one column left out, 121 (issue #2733).
#[derive(Debug, Clone, Default)]
pub(super) struct ColumnFontRows {
    /// The runs of columns of one font, three times over: the deepest descent
    /// first, the tallest rise above the baseline first, and the tallest font
    /// off the baseline first. A row takes no more than those from its fonts,
    /// so it reads each list only down to the first run its cells do not cover.
    by_demand: [Vec<FontRun>; 3],
}

/// First column, last column and font of a run of columns.
type FontRun = (u32, u32, FontRow);

impl ColumnFontRows {
    /// The runs of `sheet`; none for a sheet off the Windows layout.
    pub(super) fn of(
        sheet: &umya_spreadsheet::Worksheet,
        normal_font: Option<&NormalFont>,
    ) -> Self {
        let Some(normal_font) = normal_font.filter(|font| font.uses_windows_layout()) else {
            return Self::default();
        };
        let mut columns: Vec<FontRow> = vec![normal_font_row(normal_font); LAST_COLUMN as usize];
        // A `<col>` range repeats one style over its columns.
        let mut previous: Option<(&umya_spreadsheet::Style, FontRow)> = None;
        for column in sheet.get_column_dimensions() {
            let style: &umya_spreadsheet::Style = column.get_style();
            let font_row: FontRow = match previous {
                Some((same, font_row)) if same == style => font_row,
                _ => match style_font_row(style, normal_font) {
                    Some(font_row) => font_row,
                    None => continue,
                },
            };
            previous = Some((style, font_row));
            if let Some(slot) = (*column.get_col_num() as usize)
                .checked_sub(1)
                .and_then(|index| columns.get_mut(index))
            {
                *slot = font_row;
            }
        }
        let mut runs: Vec<FontRun> = Vec::new();
        for (column, font_row) in (1..).zip(columns) {
            match runs.last_mut() {
                Some((_, last, run)) if *run == font_row => *last = column,
                _ => runs.push((column, column, font_row)),
            }
        }
        let ordered = |demand: fn(&FontRow) -> Option<f64>| {
            let mut ordered: Vec<(f64, FontRun)> = runs
                .iter()
                .filter_map(|run| demand(&run.2).map(|demand| (demand, *run)))
                .collect();
            ordered.sort_by(|(one, _), (other, _)| other.total_cmp(one));
            ordered.into_iter().map(|(_, run)| run).collect()
        };
        Self {
            by_demand: [
                ordered(|font| font.descent_pt),
                ordered(|font| font.descent_pt.map(|descent_pt| font.row_pt - descent_pt)),
                ordered(|font| font.descent_pt.is_none().then_some(font.row_pt)),
            ],
        }
    }

    /// The fonts of the columns of a row outside its cells that decide its
    /// height, `cell_columns` sorted. A row's own style stands in for its
    /// columns'.
    fn outside_cells(
        &self,
        cell_columns: &[u32],
        row_style: Option<FontRow>,
    ) -> impl Iterator<Item = FontRow> {
        let uncovered = |(first, last, _): &&FontRun| {
            let cells_in_run: usize = cell_columns.partition_point(|column| column <= last)
                - cell_columns.partition_point(|column| column < first);
            cells_in_run < (last - first + 1) as usize
        };
        self.by_demand
            .iter()
            .filter_map(move |runs| runs.iter().find(uncovered))
            .map(move |(_, _, font_row)| row_style.unwrap_or(*font_row))
    }
}

/// What the fonts of `cell` ask of its row: its own font, and each superscript
/// or subscript run of a rich-text value.
fn cell_font_rows(cell: &umya_spreadsheet::Cell, normal_font: &NormalFont) -> Vec<FontRow> {
    let mut rows: Vec<FontRow> = vec![
        style_font_row(cell.get_style(), normal_font)
            .unwrap_or_else(|| normal_font_row(normal_font)),
    ];
    if let Some(rich_text) = cell.get_cell_value().get_raw_value().get_rich_text() {
        rows.extend(
            rich_text
                .get_rich_text_elements()
                .iter()
                .filter_map(|element| element.get_run_properties())
                .filter(|run_font| {
                    *run_font.get_vertical_text_alignment().get_val()
                        != umya_spreadsheet::VerticalAlignmentRunValues::Baseline
                })
                .filter_map(|run_font| cell_font_screen_row_pt(run_font, Some(normal_font)))
                .map(|row_pt| FontRow {
                    row_pt,
                    descent_pt: None,
                }),
        );
    }
    rows
}

/// The screen pixels Windows Excel adds to a row for a superscript and a
/// subscript in `family`, at any size: Calibri 11 and 16 rows of 20 and 28
/// pixels take 23 and 31 with a superscript and 24 and 32 with a subscript,
/// Arial 10's 17 take 19 and 21, and Times New Roman 12's 21 take 25 either
/// way, in a cell font or a rich-text run alike (issue #2679). Other faces
/// take Calibri's.
fn script_extra_screen_px(family: &str) -> (f64, f64) {
    if family.eq_ignore_ascii_case("Arial") {
        (2.0, 4.0)
    } else if family.eq_ignore_ascii_case("Times New Roman") {
        (4.0, 4.0)
    } else {
        (3.0, 4.0)
    }
}

/// The size of a cell font: one that states none, as Google Sheets writes
/// them, takes the Normal font's (Windows Excel).
fn stated_or_normal_size_pt(
    font: &umya_spreadsheet::structs::Font,
    normal_font: Option<&NormalFont>,
) -> Option<f64> {
    Some(*font.get_size())
        .filter(|size_pt| *size_pt > 0.0)
        .or(normal_font.map(|normal| normal.size_pt))
}

/// The default screen row of the face a cell font resolves to, at its size:
/// a scheme font through the Normal font's theme faces, a font naming no
/// family through the Normal font's face. A superscript or subscript font
/// takes the pixels Excel adds for it ([`script_extra_screen_px`]).
fn cell_font_screen_row_pt(
    cell_font: &umya_spreadsheet::structs::Font,
    normal_font: Option<&NormalFont>,
) -> Option<f64> {
    let size_pt: f64 = stated_or_normal_size_pt(cell_font, normal_font)?;
    let printed: Cow<'_, str> = super::xlsx_style::printed_font_family(cell_font, normal_font);
    let family: &str = if printed.is_empty() {
        normal_font
            .map(NormalFont::grid_family)
            .unwrap_or(DEFAULT_FAMILY)
    } else {
        &printed
    };
    let (superscript_px, subscript_px) = script_extra_screen_px(family);
    let script_px: f64 = match cell_font.get_vertical_text_alignment().get_val() {
        umya_spreadsheet::VerticalAlignmentRunValues::Superscript => superscript_px,
        umya_spreadsheet::VerticalAlignmentRunValues::Subscript => subscript_px,
        umya_spreadsheet::VerticalAlignmentRunValues::Baseline => 0.0,
    };
    let row_pt: f64 = sheet_line_screen_row_pt(family, size_pt, *cell_font.get_bold());
    Some(row_pt + script_px / SCREEN_PX_PER_PT)
}

/// The faces and sizes whose bold takes a screen row of another height than
/// the regular face's, with the pixels it adds. Read off Windows Excel rows of
/// 8, 9, 10, 11, 12 and 14pt cells: the other sizes of these faces, and
/// Calibri, Cambria, Tahoma and Verdana, take the same row in bold
/// (issue #2740).
const BOLD_ROW_EXTRA_PX: &[(&str, f64, f64)] = &[
    ("Arial", 11.0, 1.0),
    ("Arial", 12.0, 1.0),
    ("Times New Roman", 8.0, -1.0),
    ("Times New Roman", 11.0, -1.0),
    ("Aptos", 10.0, -1.0),
];

/// The screen row, in points, of one line of cell text in `family` at
/// `size_pt`, in the bold or the regular face.
pub(super) fn sheet_line_screen_row_pt(family: &str, size_pt: f64, bold: bool) -> f64 {
    let bold_extra_px: f64 = BOLD_ROW_EXTRA_PX
        .iter()
        .find(|(face, size, _)| {
            bold && face.eq_ignore_ascii_case(family) && (size - size_pt).abs() < 0.01
        })
        .map_or(0.0, |(_, _, extra_px)| *extra_px);
    font_metrics(family, size_pt).screen_row_pt() + bold_extra_px / SCREEN_PX_PER_PT
}

#[cfg(test)]
#[path = "xlsx_windows_metrics_tests.rs"]
mod tests;

/// Device units Excel on Windows advances `text` by in the cell font
/// (`family`, `size_pt`, `bold`): each glyph's advance at the printer's
/// integer ppem, rounded to a whole unit (issue #2517). Measured on Windows
/// exports of numbers and dates in columns one screen pixel apart: Calibri 11
/// prints its digits 47, its slash 36 and its comma 23 units wide, and those
/// sums decide every fit the probes show.
fn printed_text_units(family: &str, size_pt: f64, bold: bool, text: &str) -> f64 {
    let printer_ppem: f64 = ppem(size_pt, DEVICE_UNITS_PER_PT);
    match crate::render::pdf::glyph_advances_em(family, bold, text) {
        Some(advances) => advances
            .into_iter()
            .map(|advance| round_half_up(advance * printer_ppem))
            .sum(),
        None => {
            super::xlsx_cells::estimate_line_width_pt(text, Some(family), size_pt)
                * DEVICE_UNITS_PER_PT
        }
    }
}

/// What Excel on Windows prints for a number whose formatted text may not fit
/// its cell (issue #2517).
///
/// Excel decides in printer device units, against the column's printed
/// width less both cell insets plus one unit: a Calibri 11 column of 40
/// screen pixels (269 units) holds five digits (235 units, insets 31) and
/// one of 39 pixels (262 units) does not. General prices every character
/// but the sign at the cell font's digit width, as on the Mac, shortening the
/// number until it fits; only when no shortened form fits that way does the
/// shortest one get its own glyph widths (`1E+05` fits 232 units of Calibri
/// 11, five digits do not). A number that cannot fit prints as many whole
/// hashes as the same room holds. Measured on Calibri 10 and 11, Arial 10
/// and 12 and Aptos 11 Normal fonts, cell fonts of 9 and 14pt included, in
/// 81 columns 20-100 pixels wide: 7290 cells, all reproduced but a bold
/// Aptos date (its bold digits are narrower in Excel than Aptos Bold's).
///
/// A sheet printed below 100% decides at the scaled size: Excel realises the
/// font at the printer's ppem for that size (an A4 sheet mapped onto Letter
/// at 92% prints Calibri 11 at 84 units, 10.08pt), so a date hashed at 100%
/// can fit the shrunk column.
pub(super) struct WindowsNumericFit<'a> {
    pub(super) family: &'a str,
    pub(super) size_pt: f64,
    pub(super) bold: bool,
    /// The cell's width at 100%, in points.
    pub(super) cell_width_pt: f64,
    /// The cell's indent at 100%, in points.
    pub(super) indent_pt: f64,
    /// The scale the sheet prints at (see [`sheet_text_scale`]).
    pub(super) scale: f64,
}

impl WindowsNumericFit<'_> {
    fn scaled_size_pt(&self) -> f64 {
        self.size_pt * self.scale
    }

    fn digit_units(&self) -> f64 {
        font_metrics(self.family, self.scaled_size_pt()).printer_digit_units
    }

    pub(super) fn room_units(&self) -> f64 {
        let column: f64 = round_half_up(self.cell_width_pt * DEVICE_UNITS_PER_PT * self.scale);
        let insets: f64 = 2.0 * ((self.digit_units() / 4.0).ceil() + 3.5);
        let indent: f64 = (self.indent_pt * DEVICE_UNITS_PER_PT * self.scale).round();
        column - insets - indent + 1.0
    }

    pub(super) fn units(&self, text: &str) -> f64 {
        printed_text_units(self.family, self.scaled_size_pt(), self.bold, text)
    }

    /// Whether `text`, glyph by glyph, fits the room.
    pub(super) fn fits(&self, text: &str) -> bool {
        self.units(text) <= self.room_units()
    }

    /// Whether a General string fits with every character but a leading
    /// minus priced as a digit.
    fn fits_general(&self, text: &str) -> bool {
        let (sign, body) = match text.strip_prefix('-') {
            Some(body) => (self.units("-"), body),
            None => (0.0, text),
        };
        sign + body.chars().count() as f64 * self.digit_units() <= self.room_units()
    }

    /// The hashes Excel fills the cell with: as many whole `#` advances as
    /// the room holds, one at least.
    pub(super) fn hash_fill(&self) -> String {
        let hash: f64 = self.units("#").max(1.0);
        let count: usize = (self.room_units() / hash).floor().max(1.0) as usize;
        "#".repeat(count)
    }

    /// The General form of `value` Excel prints in place of `formatted`, or
    /// `None` when `formatted` fits.
    pub(super) fn general(&self, formatted: &str, value: f64) -> Option<String> {
        if self.fits_general(formatted) {
            return None;
        }
        let shorter: Vec<String> = (1..formatted.chars().count())
            .rev()
            .filter_map(|chars| {
                umya_spreadsheet::helper::number_format::format_general(value, chars)
            })
            .collect();
        if let Some(text) = shorter.iter().find(|text| self.fits_general(text)) {
            return Some(text.clone());
        }
        let shortest = shorter.last().filter(|text| self.fits(text));
        Some(shortest.cloned().unwrap_or_else(|| self.hash_fill()))
    }
}

/// The scale Excel on Windows realises a sheet's cell fonts at when it
/// prints: the declared print scale (see [`sheet_print_scale`]) times the
/// A4-to-Letter mapping's, where one applies. A sheet fitted to pages keeps
/// its declared scale here, as its fitted one is worked out later.
pub(super) fn sheet_text_scale(
    sheet: &umya_spreadsheet::Worksheet,
    paper_map: Option<&crate::ir::PaperMap>,
) -> f64 {
    sheet_print_scale(sheet) * paper_map.map_or(1.0, |map| map.scale)
}
