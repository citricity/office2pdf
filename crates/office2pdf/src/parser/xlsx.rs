use std::io::Cursor;

use crate::config::{ConvertOptions, PaperSize};
use crate::error::{ConvertError, ConvertWarning};
use crate::ir::{
    Document, ImageData, Margins, Metadata, Page, PageSize, PaperMap, SheetPage, StyleSheet, Table,
    TableBorderPaintModel, TableRow,
};
use crate::parser::Parser;

#[path = "xlsx_cond_fmt_raw.rs"]
pub(crate) mod cond_fmt_raw;

#[path = "xlsx_chartsheet.rs"]
mod chartsheet;
#[path = "xlsx_drawing_extent.rs"]
mod drawing_extent;
#[path = "xlsx_empty_columns.rs"]
mod empty_columns;
#[path = "xlsx_fit_to_page.rs"]
mod fit_to_page;
#[path = "xlsx_format_codes.rs"]
mod format_codes;
#[path = "xlsx_indent.rs"]
mod indent;
#[path = "xlsx_margin_state.rs"]
mod margin_state;
#[path = "xlsx_package_crc.rs"]
mod package_crc;
#[path = "xlsx_paper_state.rs"]
mod paper_state;
#[path = "xlsx_pivot_titles.rs"]
mod pivot_titles;
#[path = "xlsx_print_areas.rs"]
mod print_areas;
#[path = "xlsx_print_headings.rs"]
mod print_headings;
#[path = "xlsx_print_options.rs"]
mod print_options;
#[path = "xlsx_recalc.rs"]
mod recalc;
pub(crate) use recalc::RuleFormulas;
#[path = "xlsx_cell_images.rs"]
mod cell_images;
#[path = "xlsx_row_boundaries.rs"]
mod row_boundaries;
#[path = "xlsx_shared_strings.rs"]
mod shared_strings;
#[path = "xlsx_sheet_format.rs"]
mod sheet_format;
#[path = "xlsx_sparklines.rs"]
mod sparklines;
#[path = "xlsx_tables.rs"]
mod tables;
#[path = "xlsx_windows_fonts.rs"]
mod windows_fonts;
#[path = "xlsx_windows_metrics.rs"]
mod windows_metrics;
#[path = "xlsx_cells.rs"]
mod xlsx_cells;
#[path = "xlsx_drawing.rs"]
pub(crate) mod xlsx_drawing;
#[path = "xlsx_hf.rs"]
mod xlsx_hf;
#[path = "xlsx_hf_pictures.rs"]
mod xlsx_hf_pictures;
#[path = "xlsx_pagination.rs"]
mod xlsx_pagination;
#[path = "xlsx_style.rs"]
pub(crate) mod xlsx_style;

use self::xlsx_cells::*;
use self::xlsx_drawing::*;
use self::xlsx_hf::*;
use self::xlsx_hf_pictures::{HfStory, HfVariant};

// Share cell addressing with conditional formatting and literal formats with charts.
pub(crate) use self::windows_metrics::{GRID_INSET_PT, windows_sheet_line_track_pt};
pub(crate) use self::xlsx_cells::{
    CellPos, CellRange, literal_number_format_text, number_format_sections, parse_cell_ref,
    selected_number_format_section,
};

/// Parser for XLSX (Office Open XML Excel) spreadsheets.
/// The margins Excel prints a sheet at when it states none: 0.7" left and
/// right, 0.75" top and bottom.
const DEFAULT_PRINT_MARGINS: Margins = Margins {
    top: 54.0,
    bottom: 54.0,
    left: 50.4,
    right: 50.4,
};

/// Print margins for a sheet: the worksheet's explicit `<pageMargins>` when
/// present, otherwise Excel's defaults, each snapped to the whole device point
/// Excel prints against.
///
/// Presence comes from the attribute, not from the value: Excel writes
/// `left="0"` for a sheet printed flush to the paper, and reading that zero as
/// "not specified" substituted the 0.7in default and moved the first glyph
/// from x22 to x53 on a workbook declaring it (issue #1812). Only a sheet
/// whose worksheet part carries no `<pageMargins>` attribute for an edge takes
/// that edge's default. Which edges a sheet declares comes from
/// [`margin_state`], because the umya version the published library resolves
/// against maps a declared zero and a missing attribute to the same `0.0`; a
/// part that module could not read keeps the value test rather than
/// collapsing to zero. The far edge Excel itself prints such a sheet against
/// is a separate export behaviour and is not modelled here (issue #1929).
///
/// Excel lays a printed sheet out on whole device points, so a margin the file
/// states in inches reaches the paper floored. Measured on an Excel-for-Mac
/// export of `tests/fixtures/xlsx/ExcelTables.xlsx`, which declares a
/// 0.78740157in top (56.69pt) and a 0.7in left (50.4pt) over 17pt rows: the
/// grid boundaries are 56, 73, 90, 107 and 124 rather than 56.69, 73.69, …,
/// and the first table column starts at x 464 = 50 + six 69pt columns rather
/// than 464.4. Rounding does not fit — 56.69 would round up to 57 — and the
/// row pitch itself is untouched, so it is the origin alone that moves
/// (issue #1127).
///
/// The far margins follow the same rule, which is what puts the printed page's
/// far edges on whole points too. No native export measured here paginates
/// against a fractional bottom margin, so the ≤1pt of printable extent that
/// gains is inferred from the model rather than observed.
fn sheet_print_margins(
    sheet: &umya_spreadsheet::Worksheet,
    declared: Option<&margin_state::DeclaredPrintMargins>,
    layout: crate::config::Layout,
) -> Margins {
    let stated: Margins = sheet_stated_margins(sheet, declared);
    if layout == crate::config::Layout::Windows {
        return windows_metrics::grid_margins(stated);
    }
    Margins {
        top: stated.top.floor(),
        bottom: stated.bottom.floor(),
        left: stated.left.floor(),
        right: stated.right.floor(),
    }
}

/// A sheet's print margins as the file states them, in points, before the
/// flooring [`sheet_print_margins`] applies; an edge the file leaves out
/// takes Excel's default.
fn sheet_stated_margins(
    sheet: &umya_spreadsheet::Worksheet,
    declared: Option<&margin_state::DeclaredPrintMargins>,
) -> Margins {
    let page_margins = sheet.get_page_margins();
    let printed_pt = |declared_edge: Option<bool>, inches: f64, default_pt: f64| -> f64 {
        if declared_edge.unwrap_or(inches > 0.0) {
            inches * 72.0
        } else {
            default_pt
        }
    };
    Margins {
        top: printed_pt(
            declared.map(|edges| edges.top),
            *page_margins.get_top(),
            DEFAULT_PRINT_MARGINS.top,
        ),
        bottom: printed_pt(
            declared.map(|edges| edges.bottom),
            *page_margins.get_bottom(),
            DEFAULT_PRINT_MARGINS.bottom,
        ),
        left: printed_pt(
            declared.map(|edges| edges.left),
            *page_margins.get_left(),
            DEFAULT_PRINT_MARGINS.left,
        ),
        right: printed_pt(
            declared.map(|edges| edges.right),
            *page_margins.get_right(),
            DEFAULT_PRINT_MARGINS.right,
        ),
    }
}

/// The footer margin Excel prints a sheet at when it states none: 0.3".
const DEFAULT_PRINT_FOOTER_MARGIN_PT: f64 = 21.6;

/// The header margin Excel prints a sheet at when it states none: 0.3".
const DEFAULT_PRINT_HEADER_MARGIN_PT: f64 = 21.6;

/// Excel for Mac's measured minimum for a declared worksheet footer margin.
const MIN_PRINT_FOOTER_MARGIN_IN: f64 = 0.25;

/// The footer margin a sheet prints with, in paper points:
/// `<pageMargins>/@footer`, or Excel's default when the sheet states none.
///
/// Presence comes from the package part because umya maps a declared zero and
/// a missing attribute to the same value. Excel for Mac clamps a declared
/// footer margin to at least 0.25in: the native sweep for issue #1931 put
/// values from 0 through 0.26in at the same printed position, 3pt below 0.3in.
/// The renderer floors the resulting margin in sheet coordinates, so keep
/// fractional points here for fitted sheets (issue #1552).
///
/// Excel measures a printed footer up from the paper through this margin, and
/// neither the bottom margin nor the sheet's own body height moves it — both
/// probed one factor at a time against native exports (issue #1142). The
/// value is carried as stated: the renderer floors it to a whole point of the
/// sheet's own coordinate space, which a fitted sheet scales, and a margin
/// floored here on paper could not be re-floored there (issue #1552).
///
/// Excel on Windows (`windows`) prints a declared footer margin as stated,
/// down to 0: the one-factor probes of 0, 0.1 and 0.25in put the footer's
/// baseline the same distance above the paper's edge less the margin.
fn sheet_footer_margin_pt(
    sheet: &umya_spreadsheet::Worksheet,
    declared: Option<&margin_state::DeclaredPrintMargins>,
    windows: bool,
) -> f64 {
    let min_footer_in: f64 = if windows {
        0.0
    } else {
        MIN_PRINT_FOOTER_MARGIN_IN
    };
    match declared.map(|margins| margins.footer) {
        Some(false) => DEFAULT_PRINT_FOOTER_MARGIN_PT,
        Some(true) => sheet.get_page_margins().get_footer().max(min_footer_in) * 72.0,
        None => {
            let footer_in: f64 = *sheet.get_page_margins().get_footer();
            if footer_in > 0.0 {
                footer_in * 72.0
            } else {
                DEFAULT_PRINT_FOOTER_MARGIN_PT
            }
        }
    }
}

/// The header margin a sheet prints with, in paper points:
/// `<pageMargins>/@header`, or Excel's default when the sheet states none.
fn sheet_header_margin_pt(
    sheet: &umya_spreadsheet::Worksheet,
    declared: Option<&margin_state::DeclaredPrintMargins>,
) -> f64 {
    let header_in: f64 = *sheet.get_page_margins().get_header();
    match declared.map(|margins| margins.header) {
        Some(false) => DEFAULT_PRINT_HEADER_MARGIN_PT,
        Some(true) => header_in * 72.0,
        None if header_in > 0.0 => header_in * 72.0,
        None => DEFAULT_PRINT_HEADER_MARGIN_PT,
    }
}

/// What a workbook's header and footer fields print beyond the workbook's
/// text: the file's name and folder (`&F`, `&Z`) from
/// `ConvertOptions::source_path` (the folder only with
/// `ConvertOptions::allow_folder_printing`), the caller's print date and time (`&D`,
/// `&T`), and each sheet's section pictures (`&G`).
struct HfSources<'b> {
    /// The workbook's theme, whose colours `&K` can name.
    theme: Option<&'b umya_spreadsheet::structs::drawing::Theme>,
    file_name: Option<String>,
    folder_path: Option<String>,
    print_date: Option<String>,
    print_time: Option<String>,
    pictures: std::collections::HashMap<String, xlsx_hf_pictures::SheetHfPictures>,
}

impl<'b> HfSources<'b> {
    fn new(
        data: &[u8],
        options: &ConvertOptions,
        theme: &'b umya_spreadsheet::structs::drawing::Theme,
    ) -> Self {
        let source_path: Option<&std::path::Path> = options.source_path.as_deref();
        Self {
            theme: Some(theme),
            file_name: source_path
                .and_then(|path| path.file_stem())
                .map(|stem| stem.to_string_lossy().into_owned()),
            folder_path: source_path
                .filter(|_| options.allow_folder_printing)
                .and_then(source_folder_path),
            print_date: options.xlsx_print_date.clone(),
            print_time: options.xlsx_print_time.clone(),
            pictures: xlsx_hf_pictures::extract_header_footer_pictures(data),
        }
    }

    fn fields<'a>(
        &'a self,
        sheet_name: &'a str,
        story: HfStory,
        variant: HfVariant,
    ) -> HfFields<'a> {
        HfFields {
            sheet_name,
            file_name: self.file_name.as_deref(),
            folder_path: self.folder_path.as_deref(),
            print_date: self.print_date.as_deref(),
            print_time: self.print_time.as_deref(),
            pictures: xlsx_hf_pictures::story_pictures(
                self.pictures.get(sheet_name),
                story,
                variant,
            ),
            theme: self.theme,
        }
    }
}

/// The folder `&Z` prints for a source file: its absolute parent folder,
/// ending in a separator as Excel prints it.
fn source_folder_path(path: &std::path::Path) -> Option<String> {
    let absolute: std::path::PathBuf =
        std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let folder: &std::path::Path = absolute.parent()?;
    let mut text: String = folder.to_string_lossy().into_owned();
    if !text.ends_with(std::path::MAIN_SEPARATOR) {
        text.push(std::path::MAIN_SEPARATOR);
    }
    Some(text)
}

/// Parse a sheet's odd header, recording the header margin it hangs from.
///
/// The margin only places the header on a page Excel maps onto other paper
/// (`SheetPage::paper_map`); elsewhere the header sits in the top margin as
/// before.
fn sheet_print_header(
    sheet: &umya_spreadsheet::Worksheet,
    sheet_name: &str,
    declared_margins: Option<&margin_state::DeclaredPrintMargins>,
    normal_font: Option<&xlsx_cells::NormalFont>,
    sources: &HfSources<'_>,
    warnings: &mut Vec<ConvertWarning>,
) -> Option<crate::ir::HeaderFooter> {
    sheet_header_story(
        sheet.get_header_footer().get_odd_header().get_value(),
        sheet,
        &sources.fields(sheet_name, HfStory::Header, HfVariant::Odd),
        declared_margins,
        normal_font,
        warnings,
    )
}

/// Parse a sheet's odd footer and seat it on the page's bottom edge.
fn sheet_print_footer(
    sheet: &umya_spreadsheet::Worksheet,
    sheet_name: &str,
    declared_margins: Option<&margin_state::DeclaredPrintMargins>,
    normal_font: Option<&xlsx_cells::NormalFont>,
    sources: &HfSources<'_>,
    warnings: &mut Vec<ConvertWarning>,
) -> Option<crate::ir::HeaderFooter> {
    sheet_footer_story(
        sheet.get_header_footer().get_odd_footer().get_value(),
        sheet,
        &sources.fields(sheet_name, HfStory::Footer, HfVariant::Odd),
        declared_margins,
        normal_font,
        warnings,
    )
}

/// Parse one header format string of the sheet, hung from its header margin.
fn sheet_header_story(
    format: &str,
    sheet: &umya_spreadsheet::Worksheet,
    fields: &HfFields<'_>,
    declared_margins: Option<&margin_state::DeclaredPrintMargins>,
    normal_font: Option<&xlsx_cells::NormalFont>,
    warnings: &mut Vec<ConvertWarning>,
) -> Option<crate::ir::HeaderFooter> {
    let mut header = parse_hf_format_string_with_fields(format, fields, normal_font, warnings)?;
    header.distance_from_edge = Some(sheet_header_margin_pt(sheet, declared_margins));
    Some(header)
}

/// Parse one footer format string of the sheet, seated on its footer margin.
fn sheet_footer_story(
    format: &str,
    sheet: &umya_spreadsheet::Worksheet,
    fields: &HfFields<'_>,
    declared_margins: Option<&margin_state::DeclaredPrintMargins>,
    normal_font: Option<&xlsx_cells::NormalFont>,
    warnings: &mut Vec<ConvertWarning>,
) -> Option<crate::ir::HeaderFooter> {
    let mut footer = parse_hf_format_string_with_fields(format, fields, normal_font, warnings)?;
    let windows: bool = normal_font.is_some_and(xlsx_cells::NormalFont::uses_windows_layout);
    footer.distance_from_edge = Some(sheet_footer_margin_pt(sheet, declared_margins, windows));
    Some(footer)
}

/// The first-page and even-page headers and footers a sheet asks for with
/// `differentFirst` and `differentOddEven`; `None` when it sets neither.
///
/// A flag set with its variant left empty still applies: Excel prints no
/// header on those pages rather than the odd one.
fn sheet_header_footer_variants(
    sheet: &umya_spreadsheet::Worksheet,
    sheet_name: &str,
    declared_margins: Option<&margin_state::DeclaredPrintMargins>,
    normal_font: Option<&xlsx_cells::NormalFont>,
    sources: &HfSources<'_>,
    warnings: &mut Vec<ConvertWarning>,
) -> Option<Box<crate::ir::SheetHeaderFooterVariants>> {
    let header_footer = sheet.get_header_footer();
    let mut marginals =
        |header: &str, footer: &str, variant: HfVariant| crate::ir::SheetMarginals {
            header: sheet_header_story(
                header,
                sheet,
                &sources.fields(sheet_name, HfStory::Header, variant),
                declared_margins,
                normal_font,
                warnings,
            ),
            footer: sheet_footer_story(
                footer,
                sheet,
                &sources.fields(sheet_name, HfStory::Footer, variant),
                declared_margins,
                normal_font,
                warnings,
            ),
        };
    let first = header_footer.get_different_first().then(|| {
        marginals(
            header_footer.get_first_header().get_value(),
            header_footer.get_first_footer().get_value(),
            HfVariant::First,
        )
    });
    let even = header_footer.get_different_odd_even().then(|| {
        marginals(
            header_footer.get_even_header().get_value(),
            header_footer.get_even_footer().get_value(),
            HfVariant::Even,
        )
    });
    (first.is_some() || even.is_some())
        .then(|| Box::new(crate::ir::SheetHeaderFooterVariants { first, even }))
}

/// Map an OOXML worksheet paper-size code to portrait dimensions in points.
///
/// Code 0 is not a paper size — it is the zero umya leaves in an unset
/// `UInt32Value`. ECMA-376 defaults an initialised but silent `paperSize` to 1,
/// US Letter, and Excel prints such a sheet on Letter; A4 left it 16.7pt narrow
/// and 49.9pt tall, which repaginated the whole sheet (issue #717). A fully
/// pristine sheet is routed around this schema default by [`sheet_page_size`]
/// because Excel instead follows its current application paper (issue #1382).
///
/// An unrecognised *positive* code names a paper this table does not model;
/// [`sheet_paper`] sends it to the application paper instead.
///
/// Excel prints ISO A-series paper on a whole-point page box — its native
/// exports carry A3 as 842 x 1191pt and A4 as 595 x 842pt — so those rows are
/// rounded rather than the exact millimetre conversion; a fractional box
/// seated every bottom- or right-anchored mark, the footer included, up to
/// 0.45pt off (issue #1730). The JIS B rows have no native export to confirm
/// the same rounding and keep their exact sizes.
/// [`worksheet_paper_size`] as `layout` prints it: Windows Excel puts ISO A
/// paper on its device-unit box ([`windows_metrics::iso_paper_box`]).
fn layout_paper_size(code: u32, layout: crate::config::Layout) -> PageSize {
    if layout == crate::config::Layout::Windows
        && let Some(size) = windows_metrics::iso_paper_box(code)
    {
        return size;
    }
    worksheet_paper_size(code)
}

fn worksheet_paper_size(code: u32) -> PageSize {
    let (width, height) = match code {
        0 => (612.0, 792.0),      // `paperSize` omitted — schema default
        1 | 2 => (612.0, 792.0),  // Letter / Letter Small
        3 => (792.0, 1224.0),     // Tabloid
        4 => (1224.0, 792.0),     // Ledger
        5 => (612.0, 1008.0),     // Legal
        6 => (396.0, 612.0),      // Statement
        7 => (522.0, 756.0),      // Executive
        8 => (842.0, 1191.0),     // A3
        9 | 10 => (595.0, 842.0), // A4 / A4 Small
        11 => (420.0, 595.0),     // A5
        12 => (728.50, 1031.81),  // B4 (JIS)
        13 => (515.91, 728.50),   // B5 (JIS)
        _ => match other_paper_size(code) {
            Some(size) => size,
            None => return PageSize::default(),
        },
    };
    PageSize { width, height }
}

/// Whether `code` names a paper whose size is known: [`worksheet_paper_size`]
/// spells out the codes up to 13.
fn names_known_paper(code: u32) -> bool {
    code <= 13 || other_paper_size(code).is_some()
}

/// Portrait size in points of the less common Windows paper codes
/// (`DMPAPER_*`) that Excel writes into `paperSize`, beyond the ones
/// [`worksheet_paper_size`] spells out. Before these were known, a sheet on A6
/// or Legal Extra printed on A4 instead (issue #2595). The rotated codes
/// are left out: Windows Excel's export prints them on its application paper. Metric paper keeps its
/// exact size to the hundredth of a point, like the JIS B rows; under
/// `--layout windows` it takes Windows Excel's device-unit box instead
/// ([`windows_metrics::iso_paper_box`]).
fn other_paper_size(code: u32) -> Option<(f64, f64)> {
    if let Some((width_mm, height_mm)) = metric_paper_mm(code) {
        let pt = |mm: f64| (mm * 72.0 / 25.4 * 100.0).round() / 100.0;
        return Some((pt(width_mm), pt(height_mm)));
    }
    let (width_in, height_in): (f64, f64) = match code {
        14 => (8.5, 13.0),    // Folio
        16 => (10.0, 14.0),   // 10 x 14 in
        17 => (11.0, 17.0),   // 11 x 17 in
        18 => (8.5, 11.0),    // Note
        19 => (3.875, 8.875), // Envelope #9
        20 => (4.125, 9.5),   // Envelope #10
        21 => (4.5, 10.375),  // Envelope #11
        22 => (4.75, 11.0),   // Envelope #12
        23 => (5.0, 11.5),    // Envelope #14
        24 => (17.0, 22.0),   // C sheet
        25 => (22.0, 34.0),   // D sheet
        26 => (34.0, 44.0),   // E sheet
        37 => (3.875, 7.5),   // Monarch envelope
        38 => (3.625, 6.5),   // 6 3/4 envelope
        39 => (14.875, 11.0), // US standard fanfold
        40 => (8.5, 12.0),    // German standard fanfold
        41 => (8.5, 13.0),    // German legal fanfold
        44 => (9.0, 11.0),    // 9 x 11 in
        45 => (10.0, 11.0),   // 10 x 11 in
        46 => (15.0, 11.0),   // 15 x 11 in
        50 => (9.5, 12.0),    // Letter Extra
        51 => (9.5, 15.0),    // Legal Extra
        52 => (11.69, 18.0),  // Tabloid Extra
        59 => (8.5, 12.69),   // Letter Plus
        90 => (12.0, 11.0),   // 12 x 11 in
        // The forms Windows Excel's PDF export knows past the `DMPAPER_*`
        // codes (see `metric_paper_mm`).
        119 => (28.0, 40.0),
        120 => (9.0, 12.0),
        121 => (12.0, 18.0),
        122 => (18.0, 24.0),
        123 => (24.0, 36.0),
        124 => (30.0, 42.0),
        125 => (36.0, 48.0),
        126 => (2.0, 3.5),
        129 => (14.0, 17.0),
        130 => (3.5, 5.0),
        136 => (3.0, 5.0),
        137 => (5.0, 8.0),
        138 => (13.0, 19.0),
        139 => (10.0, 12.0),
        140 => (4.0, 4.0),
        141 => (5.0, 5.0),
        143 => (10.0, 15.0),
        146 => (12.0, 16.0),
        147 => (13.0, 22.0),
        149 => (16.0, 20.0),
        150 => (17.0, 24.0),
        151 => (18.0, 22.0),
        152 => (20.0, 30.0),
        157 => (30.0, 40.0),
        172 => (4.0, 6.0),
        173 => (5.0, 7.0),
        174 => (8.0, 10.0),
        _ => return None,
    };
    Some((width_in * 72.0, height_in * 72.0))
}

/// Portrait size in millimetres of the metric papers among
/// [`other_paper_size`]'s codes.
fn metric_paper_mm(code: u32) -> Option<(f64, f64)> {
    Some(match code {
        15 => (215.0, 275.0),      // Quarto
        27 => (110.0, 220.0),      // Envelope DL
        28 => (162.0, 229.0),      // Envelope C5
        29 => (324.0, 458.0),      // Envelope C3
        30 => (229.0, 324.0),      // Envelope C4
        31 => (114.0, 162.0),      // Envelope C6
        32 => (114.0, 229.0),      // Envelope C65
        33 | 42 => (250.0, 353.0), // Envelope B4 / ISO B4
        34 => (176.0, 250.0),      // Envelope B5
        35 => (176.0, 125.0),      // Envelope B6
        36 => (110.0, 230.0),      // Italy envelope
        43 => (100.0, 148.0),      // Japanese postcard
        47 => (220.0, 220.0),      // Invitation envelope
        53 => (236.0, 322.0),      // A4 Extra
        // The transverse forms print on the plain paper.
        55 => (210.0, 297.0),     // A4 Transverse
        57 => (227.0, 356.0),     // Super A
        58 => (305.0, 487.0),     // Super B
        60 => (210.0, 330.0),     // A4 Plus
        61 => (148.0, 210.0),     // A5 Transverse
        62 => (182.0, 257.0),     // B5 (JIS) Transverse
        63 => (322.0, 445.0),     // A3 Extra
        64 => (174.0, 235.0),     // A5 Extra
        65 => (201.0, 276.0),     // B5 (ISO) Extra
        66 => (420.0, 594.0),     // A2
        67 => (297.0, 420.0),     // A3 Transverse
        69 => (200.0, 148.0),     // Japanese double postcard
        70 => (105.0, 148.0),     // A6
        71 => (240.0, 332.0),     // Japanese envelope Kaku #2
        72 => (216.0, 277.0),     // Japanese envelope Kaku #3
        73 => (120.0, 235.0),     // Japanese envelope Chou #3
        74 => (90.0, 205.0),      // Japanese envelope Chou #4
        88 => (128.0, 182.0),     // B6 (JIS)
        91 => (105.0, 235.0),     // Japanese envelope You #4
        93 => (146.0, 215.0),     // PRC 16K
        94 | 95 => (97.0, 151.0), // PRC 32K / 32K Big
        96 => (102.0, 165.0),     // PRC envelope #1
        97 => (102.0, 176.0),     // PRC envelope #2
        98 => (125.0, 176.0),     // PRC envelope #3
        99 => (110.0, 208.0),     // PRC envelope #4
        100 => (110.0, 220.0),    // PRC envelope #5
        101 => (120.0, 230.0),    // PRC envelope #6
        102 => (160.0, 230.0),    // PRC envelope #7
        103 => (120.0, 309.0),    // PRC envelope #8
        104 => (229.0, 324.0),    // PRC envelope #9
        105 => (324.0, 458.0),    // PRC envelope #10
        // Codes 119 to 174 are no `DMPAPER_*` names: they are the further
        // forms of the printer a file was saved for. Windows Excel's PDF
        // export prints each on this size, measured one sheet per code.
        127 => (55.0, 85.0),
        128 => (55.0, 91.0),
        131 => (90.0, 225.0),
        132 => (197.0, 267.0),
        133 => (190.0, 240.0),
        134 => (119.0, 197.0),
        135 => (89.0, 119.0),
        142 => (89.0, 89.0),
        144 => (114.0, 162.0),
        145 => (120.0, 176.0),
        148 => (142.0, 205.0),
        153 => (215.0, 345.0),
        154 => (250.0, 353.0),
        155 => (257.0, 364.0),
        156 => (300.0, 900.0),
        158 => (324.0, 458.0),
        159 => (353.0, 500.0),
        160 => (364.0, 515.0),
        161 => (458.0, 648.0),
        162 => (500.0, 707.0),
        163 => (515.0, 728.0),
        164 => (648.0, 917.0),
        165 => (707.0, 1000.0),
        166 => (917.0, 1297.0),
        167 => (98.0, 148.0),
        168 => (54.0, 86.0),
        169 => (841.0, 1189.0),
        170 => (594.0, 841.0),
        171 => (98.0, 190.0),
        _ => return None,
    })
}

/// Select the worksheet's fit-to-page bounds, or its explicit print percentage.
///
/// A sheet asks for exactly one of the two. Fit-to-page is the selected mode
/// when `<pageSetUpPr fitToPage="1"/>` is set, and then `<pageSetup scale>` is
/// inert however the file spells it (issue #1817).
///
/// `fitToWidth` and `fitToHeight` count for nothing unless `<pageSetUpPr
/// fitToPage="1"/>` is also set — Excel writes them into sheets that print at
/// 100% too (issue #530). `fit_to_page::sheets_print_setup` has already
/// applied that gate and ECMA-376's default of one page in each direction. A
/// zero is Excel's "as many pages as it takes", so it bounds nothing.
///
/// The row bound is measured against the whole printed sheet rather than the
/// page handed to pagination, which may hold one streaming chunk or one
/// explicit-break segment of it. The height itself is only summed when that
/// bound binds, since it walks every printed row.
fn sheet_fit(
    sheet: &umya_spreadsheet::Worksheet,
    sheet_name: &str,
    print_setups: &std::collections::HashMap<String, fit_to_page::SheetPrintSetup>,
    printed_rows: (u32, u32),
    ctx: &SheetContext,
) -> xlsx_pagination::SheetFit {
    let setup: Option<&fit_to_page::SheetPrintSetup> = print_setups.get(sheet_name);
    let declared: Option<&fit_to_page::SheetPrintSetup> = setup.filter(|setup| setup.fits_to_page);
    let bound = |pages: u32| -> Option<u32> { (pages > 0).then_some(pages) };
    let pages_tall: Option<u32> = declared.and_then(|fit| bound(fit.pages_tall));
    let fit = xlsx_pagination::SheetFit {
        // Both modes are reported as the sheet declares them; pagination
        // resolves which one applies.
        fits_to_page: declared.is_some(),
        print_percentage: setup.and_then(|setup| setup.print_percentage),
        pages_wide: declared.and_then(|fit| bound(fit.pages_wide)),
        pages_tall,
        sheet_height_pt: pages_tall
            .map_or(0.0, |_| printed_sheet_height_pt(sheet, printed_rows, ctx)),
        scale_limit: None,
    };
    tracing::debug!(
        sheet = sheet_name,
        fits_to_page = fit.fits_to_page,
        print_percentage = ?fit.print_percentage,
        fit_pages_wide = ?fit.pages_wide,
        fit_pages_tall = ?fit.pages_tall,
        "Selected worksheet print scaling"
    );
    fit
}

/// Row-height sum used to choose the sheet's fit-to-page scale.
///
/// Keep the existing aggregation policy (`false`) while #1632 corrects the
/// cell-painted grid. Drawing-anchor controls establish the unrounded path
/// for anchors, but do not establish pagination behavior at the near-whole
/// boundary. TODO(#1632): probe a binding vertical fit across that boundary.
fn printed_sheet_height_pt(
    sheet: &umya_spreadsheet::Worksheet,
    (row_start, row_end): (u32, u32),
    ctx: &SheetContext,
) -> f64 {
    (row_start..=row_end)
        .map(|row| ctx.printed_row_track_pt(sheet, row, false))
        .sum()
}

/// How much taller than their grid tracks the floors of `rows` (built from
/// worksheet row `row_start` on) make them: Windows Excel fits a sheet to its
/// pages by the rows it autofits, so a wrapped auto row counts at its floor
/// (issue #2669). Without it a sheet of wrapped rows in a cell font other than
/// the Normal font's was scaled for rows shorter than it prints and spilled
/// past the pages it is fitted to. On Windows a row whose text outgrows
/// Excel's tallest row states that height instead of a floor, and counts at
/// it, as does any row printed taller than its track.
fn wrapped_row_floor_excess_pt(
    sheet: &umya_spreadsheet::Worksheet,
    rows: &[crate::ir::TableRow],
    row_start: u32,
    ctx: &SheetContext,
) -> f64 {
    (row_start..)
        .zip(rows)
        .filter_map(|(row_idx, row)| {
            let floor: f64 = row
                .minimum_height
                .or(row.height.filter(|_| ctx.uses_windows_layout()))?;
            Some((floor - ctx.printed_row_track_pt(sheet, row_idx, false)).max(0.0))
        })
        .sum()
}

/// Where the print area of `rows` and the printed columns of `ctx` lies on its
/// sheet, behind `lead` of repeated titles.
fn area_place(
    sheet: &umya_spreadsheet::Worksheet,
    ctx: &SheetContext,
    (row_start, row_end): (u32, u32),
    lead: (f64, f64),
) -> xlsx_pagination::AreaPlace {
    let left_pt: f64 = (1..ctx.col_start).map(|col| ctx.column_width_pt(col)).sum();
    let row_pt = |row: u32| ctx.drawn_row_pt(sheet, row);
    let top_pt: f64 = (1..row_start).map(row_pt).sum();
    xlsx_pagination::AreaPlace {
        across: (left_pt, left_pt + ctx.column_widths.iter().sum::<f64>()),
        down: (
            top_pt,
            top_pt + (row_start..=row_end).map(row_pt).sum::<f64>(),
        ),
        lead,
    }
}

/// Whether the sheet's header and footer follow its print scale.
///
/// `headerFooter/@scaleWithDoc` defaults to 1, so a sheet that states nothing —
/// including one with no `<headerFooter>` at all — scales (issue #940).
fn sheet_header_footer_scales_with_doc(
    sheet_name: &str,
    print_setups: &std::collections::HashMap<String, fit_to_page::SheetPrintSetup>,
) -> bool {
    print_setups
        .get(sheet_name)
        .is_none_or(|fit| fit.header_footer_scales_with_doc)
}

/// Whether a worksheet contributes pages to the export.
///
/// A sheet that `xl/workbook.xml` declares `state="hidden"` — or
/// `"veryHidden"`, which additionally keeps it out of the unhide dialog — is
/// not printed by Excel: hiding a lookup sheet is the whole point of the
/// state, and neither the native export nor LibreOffice pages it (issue
/// #1065).
///
/// Naming a sheet through `--sheets` overrides that. The caller has asked for
/// that sheet by name, which is the one way to get a hidden one on paper.
fn sheet_prints(sheet: &umya_spreadsheet::Worksheet, options: &ConvertOptions) -> bool {
    match options.sheet_names.as_deref() {
        Some(names) => names.iter().any(|name| name == sheet.get_name()),
        None => !matches!(
            sheet.get_state(),
            umya_spreadsheet::SheetStateValues::Hidden
                | umya_spreadsheet::SheetStateValues::VeryHidden
        ),
    }
}

/// The first sheet that prints, honouring `sheet_names` and sheet visibility.
fn first_printed_sheet<'a>(
    book: &'a umya_spreadsheet::Spreadsheet,
    options: &ConvertOptions,
) -> Option<&'a umya_spreadsheet::Worksheet> {
    book.get_sheet_collection()
        .iter()
        .find(|sheet| sheet_prints(sheet, options))
}

/// The single page a workbook prints when none of its sheets has a used range.
///
/// The sheet loop skips a sheet with no used cells and no drawings, so such a
/// workbook reached codegen with no pages at all and the Typst default — a
/// blank A4 — stood in for it. That default answers to nothing in the file, so
/// a sheet declaring `<pageSetup paperSize="1"/>` printed on A4 (issue #632).
/// A blank page comes out either way; this one is the size the file asks for.
///
/// The page stays blank. The sheet's header and footer are deliberately not
/// carried onto it: the ground truth for an empty sheet is a blank page, and
/// Excel itself refuses to print one at all ("nothing found to print"), so
/// there is no observed behaviour that puts running text on a page with no
/// cells behind it. Rendering the paper the file asks for is what the evidence
/// supports; inventing content for it is not.
fn empty_workbook_page(
    book: &umya_spreadsheet::Spreadsheet,
    options: &ConvertOptions,
    pristine_paper_sheets: &std::collections::HashSet<String>,
    declared_print_margins: &std::collections::HashMap<String, margin_state::DeclaredPrintMargins>,
) -> Option<SheetPage> {
    let sheet = first_printed_sheet(book, options)?;
    let (sheet_size, paper_map) = sheet_paper(
        sheet,
        pristine_paper_sheets.contains(sheet.get_name()),
        false,
        declared_print_margins.get(sheet.get_name()),
        options,
    );
    Some(SheetPage {
        name: sheet.get_name().to_string(),
        size: sheet_size,
        margins: sheet_print_margins(
            sheet,
            declared_print_margins.get(sheet.get_name()),
            options.layout,
        ),
        table: Table::default(),
        header: None,
        footer: None,
        header_footer_variants: None,
        charts: Vec::new(),
        images: Vec::new(),
        text_boxes: Vec::new(),
        shapes: Vec::new(),
        paper_map,
    })
}

/// The blank page for a workbook with no sheet to print at all, on the
/// caller's `default_paper_size`.
///
/// Without one the document keeps no pages and Typst's own blank A4 stands
/// in, as before. With one, the page answers to the paper the caller set:
/// Excel exported such workbooks on its Letter application paper.
fn blank_application_page(options: &ConvertOptions) -> Option<SheetPage> {
    options.default_paper_size.as_ref()?;
    Some(SheetPage {
        name: String::new(),
        size: application_paper(options),
        margins: DEFAULT_PRINT_MARGINS,
        table: Table::default(),
        header: None,
        footer: None,
        header_footer_variants: None,
        charts: Vec::new(),
        images: Vec::new(),
        text_boxes: Vec::new(),
        shapes: Vec::new(),
        paper_map: None,
    })
}

/// Excel's application paper, which a sheet with no print state prints on:
/// the caller's `default_paper_size`, else A4 as on the reference machine
/// (issue #1382). Named papers use the same boxes as a declared `paperSize`:
/// whole points (issue #1730), or Windows Excel's device-unit box for ISO A
/// paper under `--layout windows`.
fn application_paper(options: &ConvertOptions) -> PageSize {
    match &options.default_paper_size {
        None | Some(PaperSize::A4) => layout_paper_size(9, options.layout),
        Some(PaperSize::Letter) => worksheet_paper_size(1),
        Some(PaperSize::Legal) => worksheet_paper_size(5),
        Some(PaperSize::Custom { width, height }) => PageSize {
            width: *width,
            height: *height,
        },
    }
}

/// The paper a worksheet is laid out on, and the paper it prints on when
/// Excel's A4/Letter mapping moves it there (`SheetPage::paper_map`).
///
/// A sheet with no paper state follows Excel's application paper, A4 on the
/// reference machine (issue #1382), which Excel prints on the same box as a
/// declared A4.
///
/// With `map_paper_size` and a Letter application paper, Excel's "Scale
/// content for A4 or 8.5 x 11" paper sizes" moves a sheet declaring A4
/// (`paperSize="9"`) onto Letter (issue #2515). Excel for Microsoft 365 on
/// Windows, exporting the same public workbooks to a Letter and to an A4
/// printer, shows two behaviours:
///
/// - A sheet printed at its own scale keeps its A4 layout and page breaks and
///   is shrunk onto Letter afterwards, by the whole percentage
///   [`mapped_scale`] works out from its margins: 235 of 236 single-sheet
///   workbooks.
/// - A sheet fitted to pages, or declaring `usePrinterDefaults="0"`, is laid
///   out on Letter instead: all 27 fitted workbooks and all 8 declining the
///   printer's defaults print on Letter with their glyphs at the same size as
///   on A4.
///
/// A4 Small (`paperSize="10"`) is not mapped: all four such workbooks kept
/// their A4 page on the Letter printer.
fn sheet_paper(
    sheet: &umya_spreadsheet::Worksheet,
    uses_application_paper: bool,
    fits_to_page: bool,
    declared_margins: Option<&margin_state::DeclaredPrintMargins>,
    options: &ConvertOptions,
) -> (PageSize, Option<PaperMap>) {
    let page_setup = sheet.get_page_setup();
    let paper_size_code: u32 = *page_setup.get_paper_size();
    // A code naming no paper of its own, `DMPAPER_USER` (256) among them:
    // Windows Excel prints such a sheet on its application paper, like one
    // that declares none (codes 175 to 259, 300, 1000 and 32767 probed).
    let size: PageSize = if (paper_size_code == 0 && uses_application_paper)
        || !names_known_paper(paper_size_code)
    {
        application_paper(options)
    } else {
        layout_paper_size(paper_size_code, options.layout)
    };
    let orient = |size: PageSize| -> PageSize {
        if matches!(
            page_setup.get_orientation(),
            umya_spreadsheet::structs::OrientationValues::Landscape
        ) {
            PageSize {
                width: size.height,
                height: size.width,
            }
        } else {
            size
        }
    };
    let maps: bool = paper_size_code == MAPPED_A4_PAPER_CODE && maps_a4_onto_letter(options);
    if !maps {
        return (orient(size), None);
    }
    let letter: PageSize = orient(worksheet_paper_size(1));
    if fits_to_page {
        return (letter, None);
    }
    let a4: PageSize = orient(size);
    // The mapping's constants were fitted against the whole-point A4 box,
    // so the scale is worked out from it whichever box the page uses.
    let fitted_a4: PageSize = orient(worksheet_paper_size(paper_size_code));
    let margins: Margins = sheet_stated_margins(sheet, declared_margins);
    let scale: f64 = if fitted_a4.width > fitted_a4.height {
        mapped_scale(fitted_a4.width, letter.width, margins.left + margins.right)
    } else {
        mapped_scale(
            fitted_a4.height,
            letter.height,
            margins.top + margins.bottom,
        )
    };
    (
        a4,
        Some(PaperMap {
            paper: letter,
            scale,
        }),
    )
}

/// The share of the long side's printable length on the paper, and the
/// points added to it, that [`mapped_scale`] divides by the page's own.
///
/// Fitted to native Windows exports: a sweep of top and bottom margins from
/// 0 to 3.5in in 0.05in steps, where Excel's scale fell from 93% to 85% one
/// point at a time, and thirteen further margin variants in both
/// orientations. Every one of the 84 sheets matches. Neither the plain ratio
/// of the two lengths nor a fixed allowance on either side fits them all
/// (issue #2515).
const MAPPED_SCALE_LENGTH_SHARE: f64 = 0.98297;
const MAPPED_SCALE_LENGTH_ALLOWANCE_PT: f64 = 4.95;

/// Excel's whole-percent scale for an A4 page whose long side is `source`
/// points, with `margins` points of stated margin along it, mapped onto
/// paper whose long side is `target`. The stated margins, not the floored
/// ones the page is laid out with: the sweep's steps fall between them.
fn mapped_scale(source: f64, target: f64, margins: f64) -> f64 {
    let own: f64 = source - margins;
    if own <= 0.0 {
        return 1.0;
    }
    let ratio: f64 =
        (MAPPED_SCALE_LENGTH_SHARE * (target - margins) + MAPPED_SCALE_LENGTH_ALLOWANCE_PT) / own;
    // A hair over the whole percent keeps a product that lands on one from
    // being floored a point below it.
    ((ratio * 100.0 + 1e-9).floor() / 100.0).clamp(0.10, 1.0)
}

/// `paperSize` code for A4, the only declared paper Excel's mapping moves.
const MAPPED_A4_PAPER_CODE: u32 = 9;

/// Whether the caller asked for Excel's A4/Letter mapping onto a Letter
/// application paper. `paper_size` and `landscape` override every sheet's
/// paper, so they leave nothing to map.
fn maps_a4_onto_letter(options: &ConvertOptions) -> bool {
    options.map_paper_size
        && options.paper_size.is_none()
        && options.landscape.is_none()
        && matches!(options.default_paper_size, Some(PaperSize::Letter))
}

/// Pivot labels found in a print area's own rows and columns, counted from the
/// titles that stand before them.
fn labels_behind_titles(
    labels: pivot_titles::PageTopLabels,
    title_rows: usize,
    title_columns: usize,
) -> pivot_titles::PageTopLabels {
    labels
        .into_iter()
        .map(|(row, entries)| {
            let shifted: Vec<(usize, usize)> = entries
                .into_iter()
                .map(|(column, source)| (column + title_columns, source + title_rows))
                .collect();
            (row + title_rows, shifted)
        })
        .collect()
}

/// Convert absolute print-title columns to 0-based indices within the
/// rendered column range, half-open. None when the titles fall outside it.
fn title_column_indices(print_titles: PrintTitles, ctx: &SheetContext) -> Option<(usize, usize)> {
    let (col_start, col_end) = print_titles.cols?;
    if col_end < ctx.col_start || col_start > ctx.col_end {
        return None;
    }
    let start_idx = col_start.max(ctx.col_start) - ctx.col_start;
    let end_idx = col_end.min(ctx.col_end) - ctx.col_start + 1;
    Some((start_idx as usize, end_idx as usize))
}

/// Excel's reading of a `twoCellAnchor`'s `to` `xdr:colOff`, which is a
/// position inside the `to` column and not an unbounded extension of it.
///
/// The offset counts as written while it stays inside the column. Past its far
/// edge Excel gives the whole-point part of the overrun back, leaving the
/// effective offset within half a point of the column width however far the
/// anchor overruns:
///
/// ```text
/// eff = off                              off <= width
/// eff = off - round(off - width)         otherwise
/// ```
///
/// Measured on Excel for Mac exports of `issue_1066_blip_effect_picture.xlsx`,
/// one factor per variant, reading `width of picture 1` back through
/// AppleScript: a 9-width column sweep under a fixed 963720 EMU offset, and a
/// 16-sample offset sweep over 65pt columns where the picture stops growing at
/// 830000 EMU and then wanders half a point either side of 194pt all the way
/// to 2000000. Adding the offset as written left that fixture's picture 11.00pt
/// wider than the export, the deviation issue #1102 measured and could not
/// attribute.
///
/// A whole-point quantity is being subtracted from a fractional one somewhere
/// in Excel's normalisation; the rule is empirical and no claim is made about
/// which of its internal quantities that is. The `from` offset and both row
/// offsets are left alone — no sweep covers an overrun on those, and every
/// well-formed anchor keeps its offsets inside their track anyway (issue
/// #1149).
fn normalized_to_col_offset_pt(offset_pt: f64, column_width_pt: f64) -> f64 {
    if offset_pt <= column_width_pt {
        return offset_pt;
    }
    // The overrun is positive here, so rounding away from zero is half-up -
    // the convention the rest of the column model rounds by. No sample sits
    // exactly on a half point, so the tie itself is unmeasured.
    offset_pt - (offset_pt - column_width_pt).round()
}

/// The sheet width, at 100%, that prints one page wide: a run of empty
/// columns at least this wide is collapsed. A declared print percentage
/// scales it; a fit-to-page scale is only known after pagination, so such a
/// sheet is measured at 100%.
fn collapse_threshold_pt(
    printable_width_pt: f64,
    setup: Option<&fit_to_page::SheetPrintSetup>,
) -> f64 {
    match setup {
        Some(setup) if !setup.fits_to_page => setup
            .print_percentage
            .map_or(printable_width_pt, |percent| {
                printable_width_pt * 100.0 / f64::from(percent)
            }),
        _ => printable_width_pt,
    }
}

/// [`collapse_threshold_pt`] for a sheet's own paper, margins and print
/// setup.
fn sheet_collapse_threshold_pt(
    sheet: &umya_spreadsheet::Worksheet,
    uses_application_paper: bool,
    declared_margins: Option<&margin_state::DeclaredPrintMargins>,
    setup: Option<&fit_to_page::SheetPrintSetup>,
    options: &ConvertOptions,
) -> f64 {
    // The size the sheet is laid out on; a paper map shrinks it onto the
    // printer's paper only afterwards.
    let (size, _) = sheet_paper(
        sheet,
        uses_application_paper,
        setup.is_some_and(|setup| setup.fits_to_page || setup.declines_printer_defaults),
        declared_margins,
        options,
    );
    let margins: Margins = sheet_print_margins(sheet, declared_margins, options.layout);
    collapse_threshold_pt(size.width - margins.left - margins.right, setup)
}

/// The width of the page the columns of `sheet` print on, in the points they
/// are laid out in before the print scale. `None` where it narrows no column:
/// on Excel for Mac's layout, which was not measured, and on a sheet fitted to
/// its pages, which Excel shrinks by the columns' own widths.
fn page_column_limit(
    sheet: &umya_spreadsheet::Worksheet,
    uses_application_paper: bool,
    declared_margins: Option<&margin_state::DeclaredPrintMargins>,
    setup: Option<&fit_to_page::SheetPrintSetup>,
    print: Option<&print_options::SheetPrintOptions>,
    options: &ConvertOptions,
) -> Option<PageColumnLimit> {
    if options.layout != crate::config::Layout::Windows
        || setup.is_some_and(|setup| setup.fits_to_page)
    {
        return None;
    }
    Some(PageColumnLimit {
        page_width_pt: sheet_collapse_threshold_pt(
            sheet,
            uses_application_paper,
            declared_margins,
            setup,
            options,
        ),
        prints_headings: print.is_some_and(|print| print.prints_headings),
    })
}

/// With `ConvertOptions::skip_empty_columns`, give the sheet's collapsible
/// runs of empty columns zero width before anything is laid out against them
/// (issue #2524). A sheet printing its headings keeps every column. A sheet
/// holding only drawings collapses its declared columns the same way, so its
/// drawings move with them.
#[allow(clippy::too_many_arguments)]
fn collapse_empty_columns(
    ctx: &mut SheetContext,
    sheet: &umya_spreadsheet::Worksheet,
    options: &ConvertOptions,
    prints_headings: bool,
    printable_width_pt: f64,
    charts: Option<&Vec<xlsx_drawing::RawChartAnchor>>,
    images: Option<&Vec<xlsx_drawing::RawImageAnchor>>,
    text_boxes: Option<&Vec<xlsx_drawing::RawTextBoxAnchor>>,
    line_shapes: Option<&Vec<xlsx_drawing::RawLineAnchor>>,
) {
    if !options.skip_empty_columns || prints_headings {
        return;
    }
    let of_geometry = |geometry: &xlsx_drawing::ImageAnchorGeometry| {
        (
            geometry.from_col,
            geometry.from_col_off_emu,
            geometry.to.map(|(col, col_off, _, _)| (col, col_off)),
            geometry.ext_emu.map(|(cx, _)| cx),
        )
    };
    let geometries = charts
        .into_iter()
        .flatten()
        .filter_map(|chart| chart.geometry.as_ref().map(of_geometry))
        .chain(images.into_iter().flatten().map(|image| {
            (
                image.from_col,
                image.from_col_off_emu,
                image.to.map(|(col, col_off, _, _)| (col, col_off)),
                image.ext_emu.map(|(cx, _)| cx),
            )
        }))
        .chain(
            text_boxes
                .into_iter()
                .flatten()
                .map(|text_box| of_geometry(&text_box.geometry)),
        )
        .chain(
            line_shapes
                .into_iter()
                .flatten()
                .map(|line| of_geometry(&line.geometry)),
        );
    let drawings = empty_columns::drawing_columns(geometries);
    empty_columns::collapse_empty_column_runs(ctx, sheet, &drawings, printable_width_pt);
}

/// The last column and row, 1-based, of the area merged at the cell
/// (`at_col`, `at_row`), or the cell's own.
fn merged_area_end(sheet: &umya_spreadsheet::Worksheet, at_col: u32, at_row: u32) -> (u32, u32) {
    sheet
        .get_merge_cells()
        .iter()
        .filter_map(|range| {
            let col = |col: Option<&umya_spreadsheet::ColumnReference>| Some(*col?.get_num());
            let row = |row: Option<&umya_spreadsheet::RowReference>| Some(*row?.get_num());
            let first = (
                col(range.get_coordinate_start_col())?,
                row(range.get_coordinate_start_row())?,
            );
            let last = (
                col(range.get_coordinate_end_col())?,
                row(range.get_coordinate_end_row())?,
            );
            (first == (at_col, at_row)).then_some(last)
        })
        .next()
        .unwrap_or((at_col, at_row))
}

/// The printed width and height of the cell, or merged area, that holds the
/// picture `anchor`.
fn picture_cell_room(
    anchor: &xlsx_drawing::RawImageAnchor,
    sheet: &umya_spreadsheet::Worksheet,
    ctx: &SheetContext,
) -> (f64, f64) {
    let (last_col, last_row): (u32, u32) =
        merged_area_end(sheet, anchor.from_col + 1, anchor.from_row + 1);
    (
        (anchor.from_col + 1..=last_col)
            .map(|col| ctx.column_width_pt(col))
            .sum(),
        (anchor.from_row + 1..=last_row)
            .map(|row| ctx.drawn_row_pt(sheet, row))
            .sum(),
    )
}

/// Whether a picture held by a cell has any of it to print in: a hidden row
/// or column hides it.
fn prints_in_its_cell(
    anchor: &xlsx_drawing::RawImageAnchor,
    sheet: &umya_spreadsheet::Worksheet,
    ctx: &SheetContext,
) -> bool {
    !anchor.fills_cell || {
        let (width, height) = picture_cell_room(anchor, sheet, ctx);
        width > 0.0 && height > 0.0
    }
}

/// Convert a raw drawing anchor into a render-ready image: 1-indexed anchor
/// row plus a size in points resolved against the sheet's column widths and
/// row heights (twoCellAnchor) or the declared extent (oneCellAnchor).
fn anchored_image(
    anchor: xlsx_drawing::RawImageAnchor,
    sheet: &umya_spreadsheet::Worksheet,
    ctx: &SheetContext,
) -> crate::ir::SheetImage {
    const EMU_PER_PT: f64 = 12_700.0;

    let column_width_at = |col_zero_based: u32| -> f64 { ctx.column_width_pt(col_zero_based + 1) };
    // Excel prints a drawing against the same grid it prints the cells
    // against, so an anchor spans printed tracks rather than the heights the
    // worksheet holds. The two agree wherever a workbook's grid does not
    // compact — `theme_color_drawing.xlsx` spans six 18pt rows for 108pt
    // either way (issue #460) — and part where it does: the picture of
    // `issue_1066_blip_effect_picture.xlsx` sits 96.00pt down and 112.00pt
    // tall in the worksheet over 16pt rows, and 90.00pt down and 105.00pt
    // tall in the export over the 15pt track (issue #1102). They part again
    // at the near-whole-point cell round-up issue #1632 adds: the budget
    // fixture's selected-month chart marker keeps its independently
    // native-pinned center (issue #1577's test) only when this sum stays on
    // the un-rounded row 1 track, so `false` here keeps drawing anchors off
    // that round-up (see `native_excel_pdf_row_height`'s doc comment).
    let row_height_at =
        |row_zero_based: u32| -> f64 { ctx.drawn_row_pt(sheet, row_zero_based + 1) };

    // An absolute anchor states its place on the page, which Excel prints as
    // it stands; offsets into a cell stretch with the printed grid.
    let (mut from_x_pt, mut from_y_pt): (f64, f64) = if anchor.absolute {
        (
            anchor.from_col_off_emu as f64 / EMU_PER_PT,
            anchor.from_row_off_emu as f64 / EMU_PER_PT,
        )
    } else {
        ctx.drawing_offset_pt(anchor.from_col_off_emu, anchor.from_row_off_emu)
    };
    // Excel on Windows stops a start offset that passes its cell at the
    // cell's far edge: a shape stated two column widths into C starts at D.
    // Measured for a two-cell anchor only.
    if anchor.to.is_some() && ctx.uses_windows_layout() {
        from_x_pt = from_x_pt.min(column_width_at(anchor.from_col));
        from_y_pt = from_y_pt.min(row_height_at(anchor.from_row));
    }
    let (width, height): (f64, f64) = if let Some((to_col, to_col_off, to_row, to_row_off)) =
        anchor.to
    {
        let to_column_pt: f64 = column_width_at(to_col);
        let (to_x_pt, mut to_y_pt): (f64, f64) = ctx.drawing_offset_pt(to_col_off, to_row_off);
        // Excel on Windows stops the end offset at its row's height.
        if ctx.uses_windows_layout() {
            to_y_pt = to_y_pt.min(row_height_at(to_row));
        }
        let width: f64 = (anchor.from_col..to_col).map(column_width_at).sum::<f64>() - from_x_pt
            + if ctx.uses_windows_layout() && drawing_extent::passes_track(to_x_pt, to_column_pt) {
                // Its edge prints on the next column, and so on that
                // column's page.
                normalized_to_col_offset_pt(to_x_pt, to_column_pt)
                    .max(to_column_pt + drawing_extent::PAST_TRACK_PT)
            } else {
                normalized_to_col_offset_pt(to_x_pt, to_column_pt)
            };
        let height: f64 =
            (anchor.from_row..to_row).map(row_height_at).sum::<f64>() - from_y_pt + to_y_pt;
        (width.max(1.0), height.max(1.0))
    } else if let Some((cx, cy)) = anchor.ext_emu {
        (
            (cx as f64 / EMU_PER_PT).max(1.0),
            (cy as f64 / EMU_PER_PT).max(1.0),
        )
    } else {
        (100.0, 100.0)
    };

    let x_offset_pt: f64 = (0..anchor.from_col).map(column_width_at).sum::<f64>() + from_x_pt;
    // Excel places a drawing at absolute worksheet coordinates, so the
    // vertical origin is the summed height of every row above the anchor
    // row plus its `xdr:rowOff` - the same geometry the width and height
    // already use (issue #474).
    let mut y_offset_pt: f64 = (0..anchor.from_row).map(row_height_at).sum::<f64>() + from_y_pt;
    let mut x_offset_pt: f64 = x_offset_pt;
    let (mut width, mut height): (f64, f64) = (width, height);
    // A picture turned a quarter (45 to 135 degrees, or 225 to 315) is
    // anchored by its turned box: Excel lays the picture out with the
    // anchor's width and height swapped about the anchor's centre, then
    // turns it.
    if anchor.fills_cell {
        let room: (f64, f64) = picture_cell_room(&anchor, sheet, ctx);
        let size: Option<(u32, u32)> = image::ImageReader::new(Cursor::new(&anchor.data[..]))
            .with_guessed_format()
            .ok()
            .and_then(|reader| reader.into_dimensions().ok());
        let (x, y, fitted_width, fitted_height) = cell_images::placement_in_cell(
            room,
            size,
            sheet
                .get_cell((anchor.from_col + 1, anchor.from_row + 1))
                .and_then(|cell| cell.get_style().get_alignment()),
        );
        x_offset_pt += x;
        y_offset_pt += y;
        (width, height) = (fitted_width, fitted_height);
    }
    // An Office add-in frame prints as a small icon at its centre.
    if let Some(icon_pt) = anchor.icon_pt {
        x_offset_pt += (width - icon_pt) / 2.0;
        y_offset_pt += (height - icon_pt) / 2.0;
        (width, height) = (icon_pt, icon_pt);
    }
    let turn = anchor.turn;
    if turn.swaps_anchor_box() {
        x_offset_pt += (width - height) / 2.0;
        y_offset_pt += (height - width) / 2.0;
        std::mem::swap(&mut width, &mut height);
    }

    let image = ImageData {
        rotation_deg: (turn.rotation_deg.rem_euclid(360.0) != 0.0).then_some(turn.rotation_deg),
        flip_h: turn.flip_h,
        flip_v: turn.flip_v,
        data: anchor.data,
        format: anchor.format,
        width: Some(width),
        height: Some(height),
        crop: anchor.crop,
        stroke: None,
        alignment: None,
        stroke_outline: None,
        clip_shape: None,
        fill_rect: None,
        shadow: None,
        paragraph_spacing: None,
        paragraph_indent: None,
    };
    crate::ir::SheetImage {
        anchor_row: anchor.from_row + 1,
        x_offset_pt,
        y_offset_pt,
        image,
        clip_window: None,
    }
}

/// The right and bottom edge, in sheet points, of the frames of the pictures
/// that print as an icon smaller than their frame (Office add-ins): Excel
/// pages a drawing-only sheet by the frame (`split_drawing_only_sheet`).
fn icon_frame_reach_pt(
    anchors: Option<&[xlsx_drawing::RawImageAnchor]>,
    sheet: &umya_spreadsheet::Worksheet,
    ctx: &SheetContext,
) -> (f64, f64) {
    anchors
        .unwrap_or_default()
        .iter()
        .filter(|anchor| anchor.icon_pt.is_some())
        .map(|anchor| {
            let frame = anchored_image(
                xlsx_drawing::RawImageAnchor {
                    from_row: anchor.from_row,
                    from_col: anchor.from_col,
                    from_col_off_emu: anchor.from_col_off_emu,
                    from_row_off_emu: anchor.from_row_off_emu,
                    to: anchor.to,
                    ext_emu: anchor.ext_emu,
                    absolute: anchor.absolute,
                    data: Vec::new().into(),
                    format: anchor.format,
                    turn: anchor.turn,
                    icon_pt: None,
                    crop: None,
                    fills_cell: false,
                },
                sheet,
                ctx,
            );
            (
                frame.x_offset_pt + frame.image.width.unwrap_or(0.0),
                frame.y_offset_pt + frame.image.height.unwrap_or(0.0),
            )
        })
        .fold((0.0, 0.0), |(right, bottom), (x, y)| {
            (f64::max(right, x), f64::max(bottom, y))
        })
}

/// The manual column breaks and page order of one printed range, behind its
/// repeated title columns and the heading gutter.
///
/// Excel starts a page at the column after a break, but not on a sheet fitted
/// to a number of pages across, whose breaks it ignores; rows follow the same
/// rule against the pages down.
fn page_flow(
    sheet: &umya_spreadsheet::Worksheet,
    fit: &xlsx_pagination::SheetFit,
    print: &print_options::SheetPrintOptions,
    ctx: &SheetContext,
    titles: &print_areas::AreaTitles,
    fills_print_area: bool,
) -> xlsx_pagination::PageFlow {
    let before: usize = titles.column_count() + usize::from(print.prints_headings);
    let column_starts: Vec<usize> = if fit.fits_to_page && fit.pages_wide.is_some() {
        Vec::new()
    } else {
        collect_column_breaks(sheet)
            .into_iter()
            .filter(|column| (ctx.col_start..ctx.col_end).contains(column))
            .map(|column| before + (column + 1 - ctx.col_start) as usize)
            .collect()
    };
    xlsx_pagination::PageFlow {
        column_starts,
        row_starts: Vec::new(),
        over_then_down: print.prints_over_then_down,
        fills_print_area,
        has_print_titles: ctx.uses_windows_layout() && titles.are_stated,
        ends_at_drawings: ctx.uses_windows_layout(),
    }
}

/// [`page_flow`] for a sheet of drawings alone, whose tracks begin at A1.
fn drawing_only_page_flow(
    sheet: &umya_spreadsheet::Worksheet,
    print_setups: &std::collections::HashMap<String, fit_to_page::SheetPrintSetup>,
    print: Option<&print_options::SheetPrintOptions>,
) -> xlsx_pagination::PageFlow {
    let fit = print_setups
        .get(sheet.get_name())
        .filter(|setup| setup.fits_to_page);
    let starts = |breaks: Vec<u32>, pages: Option<u32>| -> Vec<usize> {
        if pages.is_some_and(|pages| pages > 0) {
            return Vec::new();
        }
        breaks.into_iter().map(|track| track as usize).collect()
    };
    xlsx_pagination::PageFlow {
        column_starts: starts(collect_column_breaks(sheet), fit.map(|fit| fit.pages_wide)),
        row_starts: starts(collect_row_breaks(sheet), fit.map(|fit| fit.pages_tall)),
        over_then_down: print.is_some_and(|print| print.prints_over_then_down),
        fills_print_area: false,
        has_print_titles: false,
        ends_at_drawings: false,
    }
}

/// Context stand-in for sheets with no used cells, so drawing anchors can
/// still resolve against the sheet's column widths and row heights.
///
/// Such a sheet may still declare `<cols>`, and those widths are read here the
/// way `prepare_sheet_context` reads them for a populated sheet. Only a sheet
/// declaring none falls back to the default width for every column.
///
/// The column metric must come from the workbook Normal font exactly as it
/// does for populated sheets: hardcoding a 7px digit metric laid every
/// drawing-only sheet out on 44.2575pt columns while the workbook's own
/// Calibri-11 metric prices default columns at 53pt, shrinking anchors and
/// distorting picture aspect ratios (issue #620). Without a readable Normal
/// font the shared fallback inspects cell fonts, finds none on an empty
/// sheet, and keeps the legacy 5.25pt unit.
fn empty_sheet_context(
    sheet: &umya_spreadsheet::Worksheet,
    normal_font: Option<&NormalFont>,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
    row_boundary_points: Option<&row_boundaries::RowBoundaryPoints>,
    has_sheet_format_properties: bool,
    hidden: HiddenTracks,
) -> SheetContext {
    let pricing: ColumnPricing = ColumnPricing::of(sheet, normal_font);
    let default_width_pt: f64 = pricing.default_width_pt(sheet, has_sheet_format_properties);

    // A sheet with no used cells can still declare `<cols>`, and a drawing
    // anchored to those columns is placed against their widths. Leaving the
    // window empty priced every column at the default: on a probe declaring
    // width=20, an anchored picture came out 141pt wide at x=144.40 where a
    // reference render puts it 340pt wide at x=280.63 (issue #714).
    let declared: Vec<(u32, f64)> = sheet
        .get_column_dimensions()
        .iter()
        .map(|column| (*column.get_col_num(), *column.get_width()))
        .collect();
    let (col_start, col_end) = match (
        declared.iter().map(|(col, _)| *col).min(),
        declared.iter().map(|(col, _)| *col).max(),
    ) {
        (Some(first), Some(last)) => (first, last),
        // No `<cols>` either: keep the empty window, so every column falls
        // through to the default width as before.
        _ => (1, 0),
    };
    let column_widths: Vec<f64> = (col_start..=col_end)
        .map(|col| {
            if hidden.columns.contains(&col) {
                return 0.0;
            }
            sheet
                .get_column_dimension_by_number(&col)
                .map(|column| pricing.width_pt(*column.get_width()))
                .unwrap_or(default_width_pt)
        })
        .collect();

    SheetContext {
        col_start,
        col_end,
        num_cols: column_widths.len(),
        column_widths,
        default_column_width_pt: default_width_pt,
        declared_column_widths: std::collections::HashMap::new(),
        used_end: (0, 0),
        merge_tops: std::collections::HashMap::new(),
        merge_skips: std::collections::HashSet::new(),
        cond_fmt_overrides: std::collections::HashMap::new(),
        sparklines: std::collections::HashMap::new(),
        normal_font: normal_font.cloned(),
        table_styles: Vec::new(),
        theme: theme.cloned(),
        indexed_colors: None,
        // A sheet with no used cells has no cell to indent; drawings anchor
        // to the grid, which the indent never moves.
        cell_indents: std::collections::HashMap::new(),
        button_insets: std::collections::HashMap::new(),
        row_boundary_points: row_boundary_points.cloned().unwrap_or_default(),
        wrapped_row_heights_pt: std::collections::HashMap::new(),
        indent_unit_pt: resolve_indent_unit_pt(normal_font),
        hidden,
        printed_reach: xlsx_cells::PrintedReach::default(),
        // No cell prints text on a sheet without used cells.
        print_full_cell_text: false,
        right_to_left: false,
        number_display: NumberDisplay::default(),
        default_row_height: windows_metrics::DefaultRowHeight::of(
            sheet,
            has_sheet_format_properties,
        ),
        column_cap_pt: None,
        uncapped_column_widths: std::collections::HashMap::new(),
        // A sheet without used cells prints no headings.
        heading_tracks: print_headings::HeadingTracks::MAC,
        column_font_rows: windows_metrics::ColumnFontRows::of(sheet, normal_font),
        windows_text_scale: 1.0,
        is_fitted_to_pages: false,
        table_ranges: Vec::new(),
    }
}

/// Scale every stated font size of `paragraphs` by `scale`, for text drawn
/// at a diagram's fitted size.
fn scale_paragraph_text(paragraphs: &mut [crate::ir::Paragraph], scale: f64) {
    if (scale - 1.0).abs() < 1e-9 {
        return;
    }
    for paragraph in paragraphs {
        for run in &mut paragraph.runs {
            if let Some(size) = run.style.font_size.as_mut() {
                *size *= scale;
            }
        }
    }
}

/// Keep a legacy form control's anchor offsets inside their cells, as Excel
/// does: an `x:Anchor` offset past its row's height or its column's width
/// stops at the cell's far edge (Windows Excel).
fn clamp_offsets_to_their_cells(
    geometry: &mut xlsx_drawing::ImageAnchorGeometry,
    sheet: &umya_spreadsheet::Worksheet,
    ctx: &SheetContext,
) {
    const EMU_PER_PT: f64 = 12_700.0;
    // The offsets are stated in worksheet points, the tracks in printed ones.
    let (across, down): (f64, f64) = ctx.drawing_offset_ratio();
    let col_emu = |col: u32| (ctx.column_width_pt(col + 1) / across * EMU_PER_PT).round() as i64;
    let row_emu = |row: u32| (ctx.drawn_row_pt(sheet, row + 1) / down * EMU_PER_PT).round() as i64;
    geometry.from_col_off_emu = geometry
        .from_col_off_emu
        .clamp(0, col_emu(geometry.from_col));
    geometry.from_row_off_emu = geometry
        .from_row_off_emu
        .clamp(0, row_emu(geometry.from_row));
    if let Some((col, col_off, row, row_off)) = geometry.to.as_mut() {
        *col_off = (*col_off).clamp(0, col_emu(*col));
        *row_off = (*row_off).clamp(0, row_emu(*row));
    }
}

/// Convert a raw text-box anchor into a render-ready box, sized like images.
fn anchored_text_box(
    mut anchor: xlsx_drawing::RawTextBoxAnchor,
    sheet: &umya_spreadsheet::Worksheet,
    ctx: &SheetContext,
) -> crate::ir::SheetTextBox {
    if anchor.control_label_inset_pt.is_some() {
        clamp_offsets_to_their_cells(&mut anchor.geometry, sheet, ctx);
    }
    let placed = anchored_image(
        xlsx_drawing::RawImageAnchor {
            from_row: anchor.geometry.from_row,
            from_col: anchor.geometry.from_col,
            from_col_off_emu: anchor.geometry.from_col_off_emu,
            from_row_off_emu: anchor.geometry.from_row_off_emu,
            to: anchor.geometry.to,
            ext_emu: anchor.geometry.ext_emu,
            absolute: anchor.geometry.absolute,
            data: Vec::new().into(),
            format: crate::ir::ImageFormat::Png,
            turn: Default::default(),
            icon_pt: None,
            crop: None,
            fills_cell: false,
        },
        sheet,
        ctx,
    );
    let mut x_offset_pt: f64 = placed.x_offset_pt;
    let mut y_offset_pt: f64 = placed.y_offset_pt;
    let mut width: f64 = placed.image.width.unwrap_or(100.0);
    let mut height: f64 = placed.image.height.unwrap_or(50.0);
    // A piece of a SmartArt diagram, fitted to the diagram's frame with its
    // text scaled alike.
    let mut paragraphs = anchor.paragraphs;
    if let Some(part) = anchor.diagram {
        let ((x, y, w, h), scale) = part.place((x_offset_pt, y_offset_pt, width, height));
        (x_offset_pt, y_offset_pt, width, height) = (x, y, w, h);
        scale_paragraph_text(&mut paragraphs, scale);
    }
    // A check box's or option button's label starts after its mark.
    if let Some(inset_pt) = anchor.control_label_inset_pt {
        x_offset_pt += inset_pt;
        width = (width - inset_pt).max(1.0);
    }
    // A shape inside a group takes its own part of the group's anchor.
    if let Some((x, y, w, h)) = anchor.frame {
        x_offset_pt += x * width;
        y_offset_pt += y * height;
        width *= w;
        height *= h;
    } else if anchor
        .shape_geometry
        .as_ref()
        .is_some_and(|geometry| xlsx_drawing::turn_swaps_anchor_box(geometry.rotation_deg))
    {
        // A shape turned a quarter is anchored by the box it fills once
        // turned, as a picture is: lay it out with the anchor's sides swapped
        // about the anchor's centre, then turn it. A grouped shape's frame
        // is its own, unturned (Windows Excel).
        x_offset_pt += (width - height) / 2.0;
        y_offset_pt += (height - width) / 2.0;
        std::mem::swap(&mut width, &mut height);
    }
    let body: Option<crate::ir::SheetTextBody> = anchor.body.map(|mut body| {
        // Measured on Excel for Windows only.
        body.drops_lines_past_bottom &= ctx.uses_windows_layout();
        let (across, down) = anchor
            .shape_geometry
            .as_ref()
            .map_or((0.0, 0.0), |geometry| {
                xlsx_drawing::text_rectangle_inset(geometry, width, height)
            });
        body.insets.left += across;
        body.insets.right += across;
        body.insets.top += down;
        body.insets.bottom += down;
        body
    });
    // Excel draws the shape's preset outline, turned and mirrored as its
    // `a:xfrm` says, and turns its text with it (issue #2580).
    let shape: Option<crate::ir::Shape> = anchor.shape_geometry.map(|geometry| crate::ir::Shape {
        kind: crate::parser::pptx::shapes::prst_to_shape_kind(
            &geometry.preset,
            width,
            height,
            geometry.flip_h,
            geometry.flip_v,
            crate::ir::ArrowHead::None,
            crate::ir::ArrowHead::None,
            &geometry.adjust,
        ),
        fill: anchor.fill,
        gradient_fill: None,
        pattern_fill: None,
        stroke: anchor.border.clone(),
        rotation_deg: (geometry.rotation_deg != 0.0).then_some(geometry.rotation_deg),
        opacity: None,
        stroke_opacity: None,
        stroke_gradient: None,
        shadow: None,
    });
    crate::ir::SheetTextBox {
        anchor_row: placed.anchor_row,
        x_offset_pt,
        y_offset_pt,
        width,
        height,
        paragraphs,
        fill: if shape.is_some() { None } else { anchor.fill },
        border: if shape.is_some() { None } else { anchor.border },
        vertical_center: anchor.vertical_center,
        body,
        clip_window: None,
        shape,
        text_rotation_deg: anchor.text_rotation_deg,
    }
}

/// Convert a raw line-shape anchor into a render-ready sheet shape, sized
/// like images. The line runs corner to corner of its anchor, mirrored by
/// the `a:xfrm` flips; a zero-width anchor is a vertical rule (issue #1566).
fn anchored_line_shape(
    mut anchor: xlsx_drawing::RawLineAnchor,
    sheet: &umya_spreadsheet::Worksheet,
    ctx: &SheetContext,
) -> crate::ir::SheetShape {
    use crate::ir::{ArrowHead, Shape, ShapeKind};

    if anchor.control_mark.is_some() {
        clamp_offsets_to_their_cells(&mut anchor.geometry, sheet, ctx);
    }

    let placed = anchored_image(
        xlsx_drawing::RawImageAnchor {
            from_row: anchor.geometry.from_row,
            from_col: anchor.geometry.from_col,
            from_col_off_emu: anchor.geometry.from_col_off_emu,
            from_row_off_emu: anchor.geometry.from_row_off_emu,
            to: anchor.geometry.to,
            ext_emu: anchor.geometry.ext_emu,
            absolute: anchor.geometry.absolute,
            data: Vec::new().into(),
            format: crate::ir::ImageFormat::Png,
            turn: Default::default(),
            icon_pt: None,
            crop: None,
            fills_cell: false,
        },
        sheet,
        ctx,
    );
    // A form control's mark: a square at the box's left, centred down it.
    if let (Some(shape), Some(mark)) = (anchor.shape.clone(), anchor.control_mark) {
        let box_height: f64 = placed.image.height.unwrap_or(mark.size_pt);
        return crate::ir::SheetShape {
            anchor_row: placed.anchor_row,
            x_offset_pt: placed.x_offset_pt + mark.left_pt,
            y_offset_pt: placed.y_offset_pt + (box_height - mark.size_pt) / 2.0,
            width: mark.size_pt,
            height: mark.size_pt,
            shape,
            clip_window: None,
        };
    }
    // A piece of a SmartArt diagram, fitted to the diagram's frame.
    if let (Some(mut shape), Some(part)) = (anchor.shape.clone(), anchor.diagram) {
        let frame = (
            placed.x_offset_pt,
            placed.y_offset_pt,
            placed.image.width.unwrap_or(1.0),
            placed.image.height.unwrap_or(1.0),
        );
        let ((x, y, width, height), scale) = part.place(frame);
        match &mut shape.kind {
            ShapeKind::Line { x1, y1, x2, y2, .. } => {
                for value in [x1, y1, x2, y2] {
                    *value *= scale;
                }
            }
            ShapeKind::Polyline { points, .. } => {
                for (px, py) in points.iter_mut() {
                    *px *= scale;
                    *py *= scale;
                }
            }
            _ => {}
        }
        return crate::ir::SheetShape {
            anchor_row: placed.anchor_row,
            x_offset_pt: x,
            y_offset_pt: y,
            width,
            height,
            shape,
            clip_window: None,
        };
    }
    if let Some(shape) = anchor.shape {
        return crate::ir::SheetShape {
            anchor_row: placed.anchor_row,
            x_offset_pt: placed.x_offset_pt,
            y_offset_pt: placed.y_offset_pt,
            width: placed.image.width.unwrap_or(1.0),
            height: placed.image.height.unwrap_or(1.0),
            shape,
            clip_window: None,
        };
    }
    // `anchored_image` floors each extent at 1pt so a picture always has a
    // box; a line's collapsed axis is a real zero.
    let (width, height): (f64, f64) = line_anchor_extent(&anchor.geometry, &placed.image);
    let (x1, x2): (f64, f64) = if anchor.flip_h {
        (width, 0.0)
    } else {
        (0.0, width)
    };
    let (y1, y2): (f64, f64) = if anchor.flip_v {
        (height, 0.0)
    } else {
        (0.0, height)
    };
    crate::ir::SheetShape {
        anchor_row: placed.anchor_row,
        x_offset_pt: placed.x_offset_pt,
        y_offset_pt: placed.y_offset_pt,
        width,
        height,
        shape: Shape {
            kind: ShapeKind::Line {
                x1,
                y1,
                x2,
                y2,
                head_end: ArrowHead::None,
                tail_end: ArrowHead::None,
            },
            fill: None,
            gradient_fill: None,
            pattern_fill: None,
            stroke: Some(anchor.stroke),
            rotation_deg: None,
            opacity: None,
            stroke_opacity: None,
            stroke_gradient: None,
            shadow: None,
        },
        clip_window: None,
    }
}

/// The extent a line anchor spans, with an axis the anchor collapses — the
/// same `from` and `to` column, or a zero `cx` — kept at zero rather than
/// the 1pt floor a picture gets.
fn line_anchor_extent(
    geometry: &xlsx_drawing::ImageAnchorGeometry,
    placed: &crate::ir::ImageData,
) -> (f64, f64) {
    let (collapses_width, collapses_height): (bool, bool) =
        if let Some((to_col, to_col_off, to_row, to_row_off)) = geometry.to {
            (
                to_col == geometry.from_col && to_col_off == geometry.from_col_off_emu,
                to_row == geometry.from_row && to_row_off == geometry.from_row_off_emu,
            )
        } else if let Some((cx, cy)) = geometry.ext_emu {
            (cx == 0, cy == 0)
        } else {
            (false, false)
        };
    let width: f64 = if collapses_width {
        0.0
    } else {
        placed.width.unwrap_or(0.0)
    };
    let height: f64 = if collapses_height {
        0.0
    } else {
        placed.height.unwrap_or(0.0)
    };
    (width, height)
}

/// Convert a raw chart anchor into a render-ready sheet chart: the anchor's
/// absolute placement resolved exactly as a picture's is, or no placement at
/// all for a chart no drawing references (issue #982).
fn anchored_chart(
    anchor: xlsx_drawing::RawChartAnchor,
    sheet: &umya_spreadsheet::Worksheet,
    ctx: &SheetContext,
) -> crate::ir::SheetChart {
    let Some(geometry) = anchor.geometry else {
        return crate::ir::SheetChart {
            anchor_row: u32::MAX,
            placement: None,
            chart: anchor.chart,
        };
    };
    let placed = anchored_image(
        xlsx_drawing::RawImageAnchor {
            from_row: geometry.from_row,
            from_col: geometry.from_col,
            from_col_off_emu: geometry.from_col_off_emu,
            from_row_off_emu: geometry.from_row_off_emu,
            to: geometry.to,
            ext_emu: geometry.ext_emu,
            absolute: geometry.absolute,
            data: Vec::new().into(),
            format: crate::ir::ImageFormat::Png,
            turn: Default::default(),
            icon_pt: None,
            crop: None,
            fills_cell: false,
        },
        sheet,
        ctx,
    );
    crate::ir::SheetChart {
        anchor_row: placed.anchor_row,
        placement: Some(crate::ir::SheetChartPlacement {
            x_offset_pt: placed.x_offset_pt,
            y_offset_pt: placed.y_offset_pt,
            width: placed.image.width.unwrap_or(100.0),
            height: placed.image.height.unwrap_or(50.0),
            print_scale: 1.0,
            clip_window: None,
        }),
        chart: anchor.chart,
    }
}

/// The one page a chartsheet prints: its chart alone, seated inside the
/// printable area.
///
/// The chart's own drawing anchor states a position and an extent. Excel for
/// Windows prints the chart just there (`chartsheet::anchored_chart_box`);
/// Excel for Mac ignores both, so the anchor plays no part. Measured
/// on Excel for Mac 16.100 exports of `tests/fixtures/xlsx/any_sheets.xlsx`:
/// halving the drawing's `xdr:ext` and moving its `xdr:pos` each left the
/// exported page byte-identical, while widening a margin moved and resized the
/// printed chart (issue #1099). The page setup therefore fixes the chart's
/// origin. `chartsheet::printed_chart_box` also gives its deterministic
/// page-only extent; Excel's internal-grid far-edge residual remains an
/// explicit error term rather than a fitted page constant (issues #1147 and
/// #1221).
///
/// A chartsheet has no cells at all, so the page carries an empty grid. Its
/// header and footer print as a worksheet's do (issue #2636).
fn chartsheet_page(
    sheet_name: String,
    setup: &chartsheet::ChartsheetPrintSetup,
    raw_charts: Vec<xlsx_drawing::RawChartAnchor>,
    marginals: ChartsheetMarginals<'_>,
) -> SheetPage {
    let ChartsheetMarginals {
        sources,
        normal_font,
        warnings,
    } = marginals;
    let story = |format: Option<&String>,
                 story: HfStory,
                 distance: f64,
                 warnings: &mut Vec<ConvertWarning>| {
        let fields = sources.fields(&sheet_name, story, HfVariant::Odd);
        let mut parsed =
            parse_hf_format_string_with_fields(format?, &fields, normal_font, warnings)?;
        parsed.distance_from_edge = Some(distance);
        Some(parsed)
    };
    let header = story(
        setup.header.as_ref(),
        HfStory::Header,
        setup.header_margin_pt,
        warnings,
    );
    let footer = story(
        setup.footer.as_ref(),
        HfStory::Footer,
        setup.footer_margin_pt,
        warnings,
    );
    let charts: Vec<crate::ir::SheetChart> = raw_charts
        .into_iter()
        .map(|anchor| {
            let mut chart = anchor.chart;
            chart.host = crate::ir::ChartHost::SpreadsheetChartsheet;
            // The box the file states may run past the page, which cuts names.
            let as_stated: bool =
                chart.axis_details.windows_worksheet && !chart.axis_details.whole_names;
            let chart_box: chartsheet::ChartsheetChartBox = as_stated
                .then(|| chartsheet::anchored_chart_box(anchor.geometry.as_ref()))
                .flatten()
                .unwrap_or_else(|| chartsheet::printed_chart_box(setup));
            crate::ir::SheetChart {
                anchor_row: 0,
                placement: Some(crate::ir::SheetChartPlacement {
                    x_offset_pt: chart_box.x_offset_pt,
                    y_offset_pt: chart_box.y_offset_pt,
                    width: chart_box.width,
                    height: chart_box.height,
                    print_scale: 1.0,
                    clip_window: None,
                }),
                chart,
            }
        })
        .collect();
    SheetPage {
        name: sheet_name,
        size: setup.size,
        margins: setup.margins,
        table: Table::default(),
        header,
        footer,
        header_footer_variants: None,
        charts,
        images: Vec::new(),
        text_boxes: Vec::new(),
        shapes: Vec::new(),
        paper_map: None,
    }
}

/// What a chartsheet's header and footer are built from.
struct ChartsheetMarginals<'a> {
    sources: &'a HfSources<'a>,
    normal_font: Option<&'a xlsx_cells::NormalFont>,
    warnings: &'a mut Vec<ConvertWarning>,
}

// Excel's worksheet limits, independent of the document's declared dimension.
// https://support.microsoft.com/en-gb/excel/excel-specifications-and-limits
const EXCEL_MAX_COLUMNS: u32 = 16_384;
const EXCEL_MAX_ROWS: u32 = 1_048_576;

fn validate_xlsx_cell_bounds(book: &umya_spreadsheet::Spreadsheet) -> Result<(), ConvertError> {
    // The reader stores sparse cells. Reject impossible used ranges before our
    // layout preparation expands them into dense row/cell vectors (#1703).
    for (sheet_index, sheet) in book.get_sheet_collection().iter().enumerate() {
        let (column, row): (u32, u32) = sheet.get_highest_column_and_row();
        if column > EXCEL_MAX_COLUMNS || row > EXCEL_MAX_ROWS {
            tracing::warn!(sheet_index, column, row, "XLSX cells exceed the Excel grid");
            return Err(crate::parser::parse_err(format!(
                "XLSX worksheet {} contains cells beyond the Excel grid ({} columns by {} rows): column {column}, row {row}",
                sheet_index + 1,
                EXCEL_MAX_COLUMNS,
                EXCEL_MAX_ROWS,
            )));
        }
    }
    Ok(())
}

pub struct XlsxParser;

impl XlsxParser {
    /// Parse XLSX in streaming mode, returning one `Document` per chunk of rows.
    ///
    /// Each chunk contains a single `SheetPage` with at most `chunk_size` rows.
    /// This allows the caller to compile each chunk independently, bounding peak
    /// memory during Typst compilation.
    ///
    /// A pivot table that repeats its row labels on every printed page
    /// (`itemPrintTitles`) repeats them at the page breaks inside a chunk,
    /// but not on the first page of a later chunk: the item a chunk
    /// continues was labelled in an earlier chunk, whose cells it does not
    /// hold.
    pub fn parse_streaming(
        &self,
        data: &[u8],
        options: &ConvertOptions,
        chunk_size: usize,
    ) -> Result<(Vec<Document>, Vec<ConvertWarning>), ConvertError> {
        // Excel prints parts whose stored checksum is wrong (issue #2670).
        let repaired: Option<Vec<u8>> = package_crc::with_valid_checksums(data);
        let data: &[u8] = repaired.as_deref().unwrap_or(data);
        shared_strings::validate_shared_string_lengths(data)?;
        let cursor = Cursor::new(data);
        let mut book = umya_spreadsheet::reader::xlsx::read_reader(cursor, true).map_err(|e| {
            crate::parser::parse_err(format!("Failed to parse XLSX (umya-spreadsheet): {e}"))
        })?;
        // Excel prints what it recalculates on open, not the cached results
        // (issue #2623), unless asked to print the cached ones.
        if !options.keep_cached_values {
            recalc::recalculate(&mut book, data);
        }
        cell_images::clear_picture_cells(&mut book, data);
        let book = book;
        let _palette = xlsx_style::WorkbookPaletteGuard::install(extract_indexed_colors(data));
        validate_xlsx_cell_bounds(&book)?;

        let metadata = extract_xlsx_metadata(&book);
        let cond_fmt_hints = cond_fmt_raw::extract_cond_fmt_hints(data);
        let sparkline_groups = sparklines::extract_sparkline_groups(data);
        let sparklines_by_sheet = sparklines::resolve_sparklines(&book, &sparkline_groups);
        // umya drops `<alignment indent="N"/>`, so the levels come from the
        // package itself (issue #1109).
        let cell_indents = indent::extract_cell_indents(data);
        // crates.io umya v2 drops `thickTop`, so read both row-boundary flags
        // from the package as one printed-track input (issue #1228).
        let row_boundary_points = row_boundaries::extract_row_boundary_points(data, options.layout);
        let row_style_tags = row_boundaries::extract_row_style_tags(data);
        let rule_formulas = RuleFormulas::new(&book, data);
        let print_setups = fit_to_page::sheets_print_setup(data);
        // Pivot tables that print their row labels again on every page.
        let pivot_label_areas = pivot_titles::extract_pivot_label_areas(data);
        let pristine_paper_sheets = paper_state::pristine_paper_sheets(data);
        let declared_print_margins = margin_state::declared_print_margins(data);
        // umya cannot tell an absent `<sheetFormatPr>` from a present one,
        // and Excel for Mac prices default columns differently (issue #1656).
        let format_properties_less_sheets = sheet_format::sheets_without_format_properties(data);
        let print_options_by_sheet = print_options::sheets_print_options(data);
        let mut table_styles = tables::extract_table_styles(data);
        let workbook_normal_font = extract_normal_font(
            data,
            Some(book.get_theme()),
            options.xlsx_ui_script,
            options.layout,
        );
        let indexed_colors = extract_indexed_colors(data);

        let chartsheet_setups = chartsheet::chartsheet_print_setups(data);
        let page_setup_less_sheets = paper_state::sheets_without_page_setup(data);
        let mut warnings = Vec::new();
        if options.skip_empty_pages && !options.drops_blank_sheet_pages() {
            warnings.push(ConvertWarning::PartialElement {
                format: "XLSX".to_string(),
                element: "skip_empty_pages".to_string(),
                detail: "blank pages are kept in a tagged PDF (--tagged, --pdf-ua, or an \
                         accessible --pdf-a level: a-1a, a-2a, a-3a): leaving them out would \
                         break the tagged table structure"
                    .to_string(),
            });
        }

        let mut chart_map = extract_charts_with_anchors(data, &book);
        for chart in chart_map.values_mut().flatten() {
            xlsx_drawing::localize_chart_date_formats(&mut chart.chart, options.date_order);
            chart.chart.axis_details.windows_worksheet =
                options.layout == crate::config::Layout::Windows || options.print_full_chart_text;
            chart.chart.axis_details.whole_names = options.print_full_chart_text;
        }
        let mut image_map = extract_images_with_anchors(data, &mut warnings);
        let hf_sources = HfSources::new(data, options, book.get_theme());
        let mut text_box_map = extract_text_boxes_with_anchors(data);
        let mut line_shape_map = extract_line_shapes_with_anchors(data);

        let mut chunks = Vec::new();

        let mut area_pager = xlsx_pagination::AreaPager::default();
        // A sheet's context, kept from one of its print areas for the next.
        let mut kept_ctx: Option<SheetContext> = None;
        // What a sheet's header and footer cannot print is told once, not
        // for each print area.
        let mut told_warnings: Vec<ConvertWarning> = Vec::new();

        for job in print_areas::print_jobs(&book, data) {
            let sheet = job.sheet;
            // A worksheet may print on other tracks than the workbook's
            // Normal font gives it (issue #2617).
            let normal_font: Option<NormalFont> = workbook_normal_font.as_ref().map(|font| {
                font.for_sheet(
                    !chartsheet_setups.is_empty(),
                    &page_setup_less_sheets,
                    sheet.get_name(),
                )
            });
            // Sheets the caller excluded by name, and hidden ones nobody
            // asked for, contribute nothing.
            if !sheet_prints(sheet, options) {
                tracing::debug!(
                    sheet = sheet.get_name(),
                    state = ?sheet.get_state(),
                    "skipping sheet that does not print"
                );
                continue;
            }

            // A chartsheet holds no cells, so it never reaches the grid path.
            if let Some(setup) = chartsheet_setups.get(sheet.get_name()) {
                if !job.is_first() {
                    continue;
                }
                let sheet_name = sheet.get_name().to_string();
                let raw_charts = chart_map.remove(&sheet_name).unwrap_or_default();
                chunks.push(Document {
                    metadata: metadata.clone(),
                    pages: vec![Page::Sheet(chartsheet_page(
                        sheet_name,
                        setup,
                        raw_charts,
                        ChartsheetMarginals {
                            sources: &hf_sources,
                            normal_font: normal_font.as_ref(),
                            warnings: &mut warnings,
                        },
                    ))],
                    styles: StyleSheet::default(),
                });
                continue;
            }

            let hidden = HiddenTracks::of(
                sheet,
                print_options_by_sheet
                    .get(sheet.get_name())
                    .is_some_and(|print| print.hides_unwritten_rows),
                options.include_hidden_rows,
                options.include_hidden_columns,
            );
            let prepared: Option<(SheetContext, u32, u32)> = if job.is_first() {
                area_pager = xlsx_pagination::AreaPager::default();
                kept_ctx = None;
                prepare_sheet_context(
                    sheet,
                    normal_font.as_ref(),
                    cond_fmt_hints.get(sheet.get_name()),
                    &rule_formulas,
                    table_styles.remove(sheet.get_name()).unwrap_or_default(),
                    Some(book.get_theme()),
                    cell_indents.get(sheet.get_name()),
                    row_boundary_points.get(sheet.get_name()),
                    row_style_tags.get(sheet.get_name()),
                    sparklines_by_sheet.get(sheet.get_name()),
                    indexed_colors.as_deref(),
                    !format_properties_less_sheets.contains(sheet.get_name()),
                    hidden.clone(),
                    options.print_full_cell_text,
                    print_options_by_sheet
                        .get(sheet.get_name())
                        .is_some_and(|print| print.right_to_left),
                    &job.areas,
                    page_column_limit(
                        sheet,
                        pristine_paper_sheets.contains(sheet.get_name()),
                        declared_print_margins.get(sheet.get_name()),
                        print_setups.get(sheet.get_name()),
                        print_options_by_sheet.get(sheet.get_name()),
                        options,
                    ),
                )
            } else {
                kept_ctx.take().zip(job.area()).map(|(mut ctx, area)| {
                    let (row_start, row_end) = ctx.move_to_area(area);
                    (ctx, row_start, row_end)
                })
            };
            let Some((mut ctx, row_start, row_end)) = prepared else {
                // A sheet without used cells can still carry drawings; give
                // its images a page instead of dropping them.
                let sheet_name = sheet.get_name().to_string();
                let raw_images = image_map.remove(&sheet_name);
                let raw_text_boxes = text_box_map.remove(&sheet_name);
                let raw_line_shapes = line_shape_map.remove(&sheet_name);
                let raw_charts = chart_map.remove(&sheet_name);
                if raw_images.is_some()
                    || raw_text_boxes.is_some()
                    || raw_line_shapes.is_some()
                    || raw_charts.is_some()
                {
                    let mut stub_ctx = empty_sheet_context(
                        sheet,
                        normal_font.as_ref(),
                        Some(book.get_theme()),
                        row_boundary_points.get(sheet.get_name()),
                        !format_properties_less_sheets.contains(sheet.get_name()),
                        hidden,
                    );
                    if options.skip_empty_columns {
                        collapse_empty_columns(
                            &mut stub_ctx,
                            sheet,
                            options,
                            print_options_by_sheet
                                .get(sheet.get_name())
                                .is_some_and(|print| print.prints_headings),
                            sheet_collapse_threshold_pt(
                                sheet,
                                pristine_paper_sheets.contains(sheet.get_name()),
                                declared_print_margins.get(sheet.get_name()),
                                print_setups.get(sheet.get_name()),
                                options,
                            ),
                            raw_charts.as_ref(),
                            raw_images.as_ref(),
                            raw_text_boxes.as_ref(),
                            raw_line_shapes.as_ref(),
                        );
                    }
                    stub_ctx.column_cap_pt = page_column_limit(
                        sheet,
                        pristine_paper_sheets.contains(sheet.get_name()),
                        declared_print_margins.get(sheet.get_name()),
                        print_setups.get(sheet.get_name()),
                        None,
                        options,
                    )
                    .map(|limit| limit.page_width_pt);
                    stub_ctx.cap_columns_at_page();
                    // The rows the drawings reach, for paging the sheet down
                    // them (issue #2519).
                    let anchor_corners = drawing_extent::sheet_anchor_corners(
                        raw_charts.as_ref(),
                        raw_images.as_ref(),
                        raw_text_boxes.as_ref(),
                        raw_line_shapes.as_ref(),
                    );
                    let row_tracks_pt: Vec<f64> =
                        drawing_extent::drawing_row_tracks_pt(&stub_ctx, sheet, &anchor_corners);
                    // And the columns, for paging it across them.
                    let column_tracks_pt: Vec<f64> =
                        drawing_extent::drawing_column_tracks_pt(&stub_ctx, sheet, &anchor_corners);
                    let frame_reach_pt: (f64, f64) =
                        icon_frame_reach_pt(raw_images.as_deref(), sheet, &stub_ctx);
                    let images: Vec<crate::ir::SheetImage> = raw_images
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|anchor| prints_in_its_cell(anchor, sheet, &stub_ctx))
                        .map(|anchor| anchored_image(anchor, sheet, &stub_ctx))
                        .collect();
                    let text_boxes: Vec<crate::ir::SheetTextBox> = raw_text_boxes
                        .unwrap_or_default()
                        .into_iter()
                        .map(|anchor| anchored_text_box(anchor, sheet, &stub_ctx))
                        .collect();
                    let shapes: Vec<crate::ir::SheetShape> = raw_line_shapes
                        .unwrap_or_default()
                        .into_iter()
                        .map(|anchor| anchored_line_shape(anchor, sheet, &stub_ctx))
                        .collect();
                    let charts: Vec<crate::ir::SheetChart> = raw_charts
                        .unwrap_or_default()
                        .into_iter()
                        .map(|anchor| anchored_chart(anchor, sheet, &stub_ctx))
                        .collect();
                    let (sheet_size, paper_map) = sheet_paper(
                        sheet,
                        pristine_paper_sheets.contains(sheet.get_name()),
                        print_setups.get(sheet.get_name()).is_some_and(|setup| {
                            setup.fits_to_page || setup.declines_printer_defaults
                        }),
                        declared_print_margins.get(sheet.get_name()),
                        options,
                    );
                    if !images.is_empty()
                        || !text_boxes.is_empty()
                        || !shapes.is_empty()
                        || !charts.is_empty()
                    {
                        // Excel prints the header and footer on a sheet that
                        // holds only drawings, as on any other.
                        let header = sheet_print_header(
                            sheet,
                            &sheet_name,
                            declared_print_margins.get(&sheet_name),
                            normal_font.as_ref(),
                            &hf_sources,
                            &mut warnings,
                        );
                        let footer = sheet_print_footer(
                            sheet,
                            &sheet_name,
                            declared_print_margins.get(&sheet_name),
                            normal_font.as_ref(),
                            &hf_sources,
                            &mut warnings,
                        );
                        let header_footer_variants = sheet_header_footer_variants(
                            sheet,
                            &sheet_name,
                            declared_print_margins.get(&sheet_name),
                            normal_font.as_ref(),
                            &hf_sources,
                            &mut warnings,
                        );
                        chunks.push(Document {
                            metadata: metadata.clone(),
                            // Drawings past the printable width split into
                            // page-columns as Excel prints them (issue #713),
                            // and each page-column into the page-rows its
                            // drawings reach (issue #2519).
                            pages: xlsx_pagination::split_drawing_only_sheet(
                                SheetPage {
                                    name: sheet_name,
                                    size: sheet_size,
                                    margins: sheet_print_margins(
                                        sheet,
                                        declared_print_margins.get(sheet.get_name()),
                                        options.layout,
                                    ),
                                    table: Table {
                                        seats_on_windows_descent: options.layout
                                            == crate::config::Layout::Windows,
                                        right_to_left: print_options_by_sheet
                                            .get(sheet.get_name())
                                            .is_some_and(|print| print.right_to_left),
                                        ..Table::default()
                                    },
                                    header,
                                    footer,
                                    header_footer_variants,
                                    charts,
                                    images,
                                    text_boxes,
                                    shapes,
                                    paper_map,
                                },
                                options.page_column_cap(),
                                &column_tracks_pt,
                                &row_tracks_pt,
                                frame_reach_pt,
                                &drawing_only_page_flow(
                                    sheet,
                                    &print_setups,
                                    print_options_by_sheet.get(sheet.get_name()),
                                ),
                            )
                            .into_pages(&mut warnings)
                            .into_iter()
                            .map(Page::Sheet)
                            .collect(),
                            styles: StyleSheet::default(),
                        });
                    }
                }
                continue;
            };
            ctx.number_display = NumberDisplay::new(&book, options);
            if options.layout == crate::config::Layout::Windows {
                let (_, paper_map) = sheet_paper(
                    sheet,
                    pristine_paper_sheets.contains(sheet.get_name()),
                    print_setups
                        .get(sheet.get_name())
                        .is_some_and(|setup| setup.fits_to_page || setup.declines_printer_defaults),
                    declared_print_margins.get(sheet.get_name()),
                    options,
                );
                ctx.windows_text_scale =
                    windows_metrics::sheet_text_scale(sheet, paper_map.as_ref());
                ctx.is_fitted_to_pages = print_setups
                    .get(sheet.get_name())
                    .is_some_and(|setup| setup.fits_to_page);
            }
            // Without a print area the printed range reaches the drawings
            // too (issue #2519).
            let mut row_end: u32 = row_end;
            if job.area().is_none() {
                drawing_extent::extend_printed_range_to_drawings(
                    &mut ctx,
                    &mut row_end,
                    sheet,
                    &drawing_extent::sheet_anchor_corners(
                        chart_map.get(sheet.get_name()),
                        image_map.get(sheet.get_name()),
                        text_box_map.get(sheet.get_name()),
                        line_shape_map.get(sheet.get_name()),
                    ),
                );
            }

            if options.skip_empty_columns {
                collapse_empty_columns(
                    &mut ctx,
                    sheet,
                    options,
                    print_options_by_sheet
                        .get(sheet.get_name())
                        .is_some_and(|print| print.prints_headings),
                    sheet_collapse_threshold_pt(
                        sheet,
                        pristine_paper_sheets.contains(sheet.get_name()),
                        declared_print_margins.get(sheet.get_name()),
                        print_setups.get(sheet.get_name()),
                        options,
                    ),
                    chart_map.get(sheet.get_name()),
                    image_map.get(sheet.get_name()),
                    text_box_map.get(sheet.get_name()),
                    line_shape_map.get(sheet.get_name()),
                );
            }

            let print_titles = find_print_titles(&book, sheet);
            let titles = print_areas::AreaTitles::of(&ctx, print_titles, (row_start, row_end));
            // Drawings stand on the rows the wrapped text above them grows, so
            // a sheet with any has its rows built once for their heights,
            // a chunk at a time like those that print.
            let has_drawings: bool = chart_map.contains_key(sheet.get_name())
                || image_map.contains_key(sheet.get_name())
                || text_box_map.contains_key(sheet.get_name())
                || line_shape_map.contains_key(sheet.get_name());
            if has_drawings && ctx.uses_windows_layout() {
                if let Some((title_start, title_end)) = titles.rows_above {
                    let rows = titles.build_rows(sheet, &mut ctx, title_start, title_end);
                    ctx.note_wrapped_rows(&rows, title_start);
                }
                for chunk_start in (row_start..=row_end).step_by(chunk_size.max(1)) {
                    let chunk_end: u32 = chunk_start
                        .saturating_add(chunk_size as u32)
                        .saturating_sub(1)
                        .min(row_end);
                    let rows = titles.build_rows(sheet, &mut ctx, chunk_start, chunk_end);
                    ctx.note_wrapped_rows(&rows, chunk_start);
                }
            }
            let titles_lead_pt: (f64, f64) = titles.lead_pt(sheet, &ctx);
            let area_place: Option<xlsx_pagination::AreaPlace> = job
                .area()
                .map(|_| area_place(sheet, &ctx, (row_start, row_end), titles_lead_pt));

            let sheet_name = sheet.get_name().to_string();
            let sheet_print_options: print_options::SheetPrintOptions = print_options_by_sheet
                .get(&sheet_name)
                .copied()
                .unwrap_or_default();

            // Extract sheet header/footer
            let sheet_header = sheet_print_header(
                sheet,
                &sheet_name,
                declared_print_margins.get(&sheet_name),
                normal_font.as_ref(),
                &hf_sources,
                if job.is_first() {
                    &mut warnings
                } else {
                    &mut told_warnings
                },
            );
            let sheet_footer = sheet_print_footer(
                sheet,
                &sheet_name,
                declared_print_margins.get(&sheet_name),
                normal_font.as_ref(),
                &hf_sources,
                if job.is_first() {
                    &mut warnings
                } else {
                    &mut told_warnings
                },
            );
            let sheet_header_footer_variants = sheet_header_footer_variants(
                sheet,
                &sheet_name,
                declared_print_margins.get(&sheet_name),
                normal_font.as_ref(),
                &hf_sources,
                if job.is_first() {
                    &mut warnings
                } else {
                    &mut told_warnings
                },
            );

            // Pull charts for this sheet
            let mut sheet_charts: Vec<crate::ir::SheetChart> = job
                .drawings_of(&mut chart_map)
                .into_iter()
                .map(|anchor| anchored_chart(anchor, sheet, &ctx))
                .collect();
            if let Some(place) = &area_place {
                // A chart no drawing anchors flows after the first area.
                let (anchored, flowing): (Vec<_>, Vec<_>) = sheet_charts
                    .into_iter()
                    .partition(|chart| chart.placement.is_some());
                sheet_charts = xlsx_pagination::drawings_in_print_area(anchored, place);
                if job.is_first() {
                    sheet_charts.extend(flowing);
                }
            }
            for sheet_chart in &sheet_charts {
                if !crate::render::typst_gen::chart_uses_data_table(&sheet_chart.chart) {
                    continue;
                }
                let title = sheet_chart
                    .chart
                    .title
                    .as_deref()
                    .unwrap_or("untitled")
                    .to_string();
                warnings.push(ConvertWarning::FallbackUsed {
                    format: "XLSX".to_string(),
                    from: format!("chart ({title})"),
                    to: "data table".to_string(),
                });
            }
            sheet_charts.sort_by_key(|sheet_chart| sheet_chart.anchor_row);
            let mut sheet_images: Vec<crate::ir::SheetImage> = job
                .drawings_of(&mut image_map)
                .into_iter()
                .filter(|anchor| prints_in_its_cell(anchor, sheet, &ctx))
                .map(|anchor| anchored_image(anchor, sheet, &ctx))
                .collect();
            if let Some(place) = &area_place {
                sheet_images = xlsx_pagination::drawings_in_print_area(sheet_images, place);
            }
            sheet_images.sort_by_key(|sheet_image| sheet_image.anchor_row);
            let mut sheet_text_boxes: Vec<crate::ir::SheetTextBox> = job
                .drawings_of(&mut text_box_map)
                .into_iter()
                .map(|anchor| anchored_text_box(anchor, sheet, &ctx))
                .collect();
            if let Some(place) = &area_place {
                sheet_text_boxes = xlsx_pagination::drawings_in_print_area(sheet_text_boxes, place);
            }
            sheet_text_boxes.sort_by_key(|text_box| text_box.anchor_row);
            let mut sheet_shapes: Vec<crate::ir::SheetShape> = job
                .drawings_of(&mut line_shape_map)
                .into_iter()
                .map(|anchor| anchored_line_shape(anchor, sheet, &ctx))
                .collect();
            if let Some(place) = &area_place {
                sheet_shapes = xlsx_pagination::drawings_in_print_area(sheet_shapes, place);
            }
            sheet_shapes.sort_by_key(|sheet_shape| sheet_shape.anchor_row);

            let title_columns: Option<(usize, usize)> =
                print_headings::heading_adjusted_title_columns(
                    match titles.column_count() {
                        0 => title_column_indices(print_titles, &ctx),
                        // Title columns can begin left of the range and end in it.
                        count => {
                            let inside = title_column_indices(print_titles, &ctx);
                            Some((0, count + inside.map_or(0, |(_, end)| end)))
                        }
                    },
                    sheet_print_options.prints_headings,
                );
            let mut fit: xlsx_pagination::SheetFit = sheet_fit(
                sheet,
                &sheet_name,
                &print_setups,
                (row_start, row_end),
                &ctx,
            );
            if fit.pages_tall.is_some() {
                fit.sheet_height_pt += titles_lead_pt.1;
            }
            let header_footer_scales_with_doc: bool =
                sheet_header_footer_scales_with_doc(&sheet_name, &print_setups);

            let flow: xlsx_pagination::PageFlow = page_flow(
                sheet,
                &fit,
                &sheet_print_options,
                &ctx,
                &titles,
                job.area().is_some(),
            );

            // Process rows in chunks
            let mut chunk_start = row_start;
            let mut first_chunk = true;
            while chunk_start <= row_end {
                let chunk_end = (chunk_start + chunk_size as u32 - 1).min(row_end);

                let mut rows = titles.build_rows(sheet, &mut ctx, chunk_start, chunk_end);
                // Worksheet row number of each built row, for the printed
                // heading gutter (issue #623).
                let mut sheet_row_numbers: Option<Vec<u32>> = sheet_print_options
                    .prints_headings
                    .then(|| (chunk_start..=chunk_end).collect());
                let mut header_row_count: usize = 0;
                // Title rows put ahead of a later chunk's own rows.
                let mut prepended_title_rows: usize = 0;
                // Rows above the print-title range print once; only the title
                // rows themselves repeat.
                let mut non_repeating_header_row_count: usize = 0;
                if let Some((title_start, title_end)) = titles.rows
                    && title_end < chunk_start
                {
                    // Later chunks don't contain the title rows — prepend them.
                    let mut title_rows = titles.build_rows(sheet, &mut ctx, title_start, title_end);
                    header_row_count = title_rows.len();
                    prepended_title_rows = title_rows.len();
                    title_rows.append(&mut rows);
                    rows = title_rows;
                    if let Some(numbers) = sheet_row_numbers.as_mut() {
                        numbers.splice(0..0, title_start..=title_end);
                    }
                } else if let Some((title_start, title_end)) = titles.rows
                    && title_end >= chunk_start
                    && title_end <= chunk_end
                {
                    non_repeating_header_row_count =
                        title_start.saturating_sub(chunk_start) as usize;
                    header_row_count =
                        (title_end + 1).saturating_sub(title_start.max(chunk_start)) as usize;
                    if let Some((above_start, above_end)) =
                        titles.rows_above.filter(|_| first_chunk)
                    {
                        let above = titles.build_rows(sheet, &mut ctx, above_start, above_end);
                        header_row_count += above.len();
                        prepended_title_rows = above.len();
                        rows.splice(0..0, above);
                        if let Some(numbers) = sheet_row_numbers.as_mut() {
                            numbers.splice(0..0, above_start..=above_end);
                        }
                    }
                }

                let (sheet_size, paper_map) = sheet_paper(
                    sheet,
                    pristine_paper_sheets.contains(sheet.get_name()),
                    print_setups
                        .get(sheet.get_name())
                        .is_some_and(|setup| setup.fits_to_page || setup.declines_printer_defaults),
                    declared_print_margins.get(sheet.get_name()),
                    options,
                );

                let mut sheet_page = SheetPage {
                    name: sheet_name.clone(),
                    size: sheet_size,
                    margins: sheet_print_margins(
                        sheet,
                        declared_print_margins.get(sheet.get_name()),
                        options.layout,
                    ),
                    table: Table {
                        powerpoint: None,
                        rows,
                        column_widths: titles.printed_column_widths(&ctx),
                        header_row_count,
                        non_repeating_header_row_count,
                        alignment: None,
                        default_cell_padding: Some(xlsx_cells::default_cell_padding(
                            ctx.normal_font.as_ref(),
                        )),
                        use_content_driven_row_heights: false,
                        default_vertical_align: Some(crate::ir::CellVerticalAlign::Bottom),
                        seats_bottom_aligned_text_on_descender: true,
                        bottom_aligned_descent_floor_pt: bottom_aligned_descent_floor_pt(
                            ctx.normal_font.as_ref(),
                        ),
                        seats_on_windows_descent: ctx
                            .normal_font
                            .as_ref()
                            .is_some_and(xlsx_cells::NormalFont::uses_windows_layout),
                        border_paint_model: TableBorderPaintModel::ExcelBoundaryBands,
                        prints_gridlines: sheet_print_options.prints_gridlines,
                        prints_headings: false,
                        centers_between_print_margins: sheet_print_options.centers_horizontally,
                        centers_vertically_between_print_margins: sheet_print_options
                            .centers_vertically,
                        right_to_left: sheet_print_options.right_to_left,
                        print_scale: None,
                    },
                    header: sheet_header.clone(),
                    footer: sheet_footer.clone(),
                    header_footer_variants: sheet_header_footer_variants.clone(),
                    charts: if first_chunk {
                        std::mem::take(&mut sheet_charts)
                    } else {
                        vec![]
                    },
                    images: if first_chunk {
                        std::mem::take(&mut sheet_images)
                    } else {
                        vec![]
                    },
                    text_boxes: if first_chunk {
                        std::mem::take(&mut sheet_text_boxes)
                    } else {
                        vec![]
                    },
                    shapes: if first_chunk {
                        first_chunk = false;
                        std::mem::take(&mut sheet_shapes)
                    } else {
                        vec![]
                    },
                    paper_map,
                };
                if let Some(numbers) = sheet_row_numbers.as_deref() {
                    print_headings::augment_page_with_print_headings(
                        &mut sheet_page,
                        numbers,
                        |index| titles.sheet_column(&ctx, index),
                        normal_font.as_ref(),
                        ctx.heading_tracks,
                    );
                }
                // As in `parse`, but within the chunk: a label whose item
                // starts in an earlier chunk is not repeated (see above).
                let page_top_labels: Option<pivot_titles::PageTopLabels> = pivot_label_areas
                    .get(&sheet_page.name)
                    .filter(|_| sheet_row_numbers.is_none())
                    .map(|areas| {
                        pivot_titles::page_top_labels(
                            areas,
                            (chunk_start, chunk_end),
                            (ctx.col_start, ctx.col_end),
                            |column, row| {
                                sheet
                                    .get_cell((column, row))
                                    .is_some_and(|cell| !cell.get_value().is_empty())
                            },
                        )
                    })
                    .map(|labels| {
                        labels_behind_titles(labels, prepended_title_rows, titles.column_count())
                    });
                let settled = area_pager.push(
                    xlsx_pagination::UnsplitPage {
                        page: sheet_page,
                        title_columns,
                        fit,
                        page_top_labels,
                        flow: flow.clone(),
                    },
                    true,
                    job.is_last(),
                );
                for area in settled {
                    chunks.push(Document {
                        metadata: metadata.clone(),
                        pages: xlsx_pagination::split_settled_area(
                            area,
                            header_footer_scales_with_doc,
                            options.page_column_cap(),
                        )
                        .into_pages(&mut warnings)
                        .into_iter()
                        .map(Page::Sheet)
                        .collect(),
                        styles: StyleSheet::default(),
                    });
                }
                chunk_start = chunk_end + 1;
            }
            kept_ctx = Some(ctx);
        }

        if chunks.is_empty()
            && let Some(page) = empty_workbook_page(
                &book,
                options,
                &pristine_paper_sheets,
                &declared_print_margins,
            )
            .or_else(|| blank_application_page(options))
        {
            chunks.push(Document {
                metadata,
                pages: vec![Page::Sheet(page)],
                styles: StyleSheet::default(),
            });
        }

        Ok((chunks, warnings))
    }
}

impl Parser for XlsxParser {
    fn parse(
        &self,
        data: &[u8],
        options: &ConvertOptions,
    ) -> Result<(Document, Vec<ConvertWarning>), ConvertError> {
        // Excel prints parts whose stored checksum is wrong (issue #2670).
        let repaired: Option<Vec<u8>> = package_crc::with_valid_checksums(data);
        let data: &[u8] = repaired.as_deref().unwrap_or(data);
        shared_strings::validate_shared_string_lengths(data)?;
        let cursor = Cursor::new(data);
        let mut book = umya_spreadsheet::reader::xlsx::read_reader(cursor, true).map_err(|e| {
            crate::parser::parse_err(format!("Failed to parse XLSX (umya-spreadsheet): {e}"))
        })?;
        // Excel prints what it recalculates on open, not the cached results
        // (issue #2623), unless asked to print the cached ones.
        if !options.keep_cached_values {
            recalc::recalculate(&mut book, data);
        }
        cell_images::clear_picture_cells(&mut book, data);
        let book = book;
        let _palette = xlsx_style::WorkbookPaletteGuard::install(extract_indexed_colors(data));
        validate_xlsx_cell_bounds(&book)?;

        // Extract metadata from umya-spreadsheet properties
        let metadata = extract_xlsx_metadata(&book);
        let cond_fmt_hints = cond_fmt_raw::extract_cond_fmt_hints(data);
        let sparkline_groups = sparklines::extract_sparkline_groups(data);
        let sparklines_by_sheet = sparklines::resolve_sparklines(&book, &sparkline_groups);
        // umya drops `<alignment indent="N"/>`, so the levels come from the
        // package itself (issue #1109).
        let cell_indents = indent::extract_cell_indents(data);
        // crates.io umya v2 drops `thickTop`, so read both row-boundary flags
        // from the package as one printed-track input (issue #1228).
        let row_boundary_points = row_boundaries::extract_row_boundary_points(data, options.layout);
        let row_style_tags = row_boundaries::extract_row_style_tags(data);
        let rule_formulas = RuleFormulas::new(&book, data);
        let print_setups = fit_to_page::sheets_print_setup(data);
        // Pivot tables that print their row labels again on every page.
        let pivot_label_areas = pivot_titles::extract_pivot_label_areas(data);
        let pristine_paper_sheets = paper_state::pristine_paper_sheets(data);
        let declared_print_margins = margin_state::declared_print_margins(data);
        // umya cannot tell an absent `<sheetFormatPr>` from a present one,
        // and Excel for Mac prices default columns differently (issue #1656).
        let format_properties_less_sheets = sheet_format::sheets_without_format_properties(data);
        let print_options_by_sheet = print_options::sheets_print_options(data);
        let mut table_styles = tables::extract_table_styles(data);
        let workbook_normal_font = extract_normal_font(
            data,
            Some(book.get_theme()),
            options.xlsx_ui_script,
            options.layout,
        );
        let indexed_colors = extract_indexed_colors(data);

        let chartsheet_setups = chartsheet::chartsheet_print_setups(data);
        let page_setup_less_sheets = paper_state::sheets_without_page_setup(data);
        let mut warnings = Vec::new();
        if options.skip_empty_pages && !options.drops_blank_sheet_pages() {
            warnings.push(ConvertWarning::PartialElement {
                format: "XLSX".to_string(),
                element: "skip_empty_pages".to_string(),
                detail: "blank pages are kept in a tagged PDF (--tagged, --pdf-ua, or an \
                         accessible --pdf-a level: a-1a, a-2a, a-3a): leaving them out would \
                         break the tagged table structure"
                    .to_string(),
            });
        }

        // Extract charts with anchor positions per sheet
        let mut chart_map = extract_charts_with_anchors(data, &book);
        for chart in chart_map.values_mut().flatten() {
            xlsx_drawing::localize_chart_date_formats(&mut chart.chart, options.date_order);
            chart.chart.axis_details.windows_worksheet =
                options.layout == crate::config::Layout::Windows || options.print_full_chart_text;
            chart.chart.axis_details.whole_names = options.print_full_chart_text;
        }
        let mut image_map = extract_images_with_anchors(data, &mut warnings);
        let hf_sources = HfSources::new(data, options, book.get_theme());
        let mut text_box_map = extract_text_boxes_with_anchors(data);
        let mut line_shape_map = extract_line_shapes_with_anchors(data);

        let sheet_count = book.get_sheet_collection().len();
        let mut pages = Vec::with_capacity(sheet_count);

        let mut area_pager = xlsx_pagination::AreaPager::default();
        // A sheet's context, kept from one of its print areas for the next.
        let mut kept_ctx: Option<SheetContext> = None;
        // What a sheet's header and footer cannot print is told once, not
        // for each print area.
        let mut told_warnings: Vec<ConvertWarning> = Vec::new();

        for job in print_areas::print_jobs(&book, data) {
            let sheet = job.sheet;
            // A worksheet may print on other tracks than the workbook's
            // Normal font gives it (issue #2617).
            let normal_font: Option<NormalFont> = workbook_normal_font.as_ref().map(|font| {
                font.for_sheet(
                    !chartsheet_setups.is_empty(),
                    &page_setup_less_sheets,
                    sheet.get_name(),
                )
            });
            // Sheets the caller excluded by name, and hidden ones nobody
            // asked for, contribute nothing.
            if !sheet_prints(sheet, options) {
                tracing::debug!(
                    sheet = sheet.get_name(),
                    state = ?sheet.get_state(),
                    "skipping sheet that does not print"
                );
                continue;
            }

            // A chartsheet holds no cells, so it never reaches the grid path.
            if let Some(setup) = chartsheet_setups.get(sheet.get_name()) {
                if !job.is_first() {
                    continue;
                }
                let sheet_name = sheet.get_name().to_string();
                let raw_charts = chart_map.remove(&sheet_name).unwrap_or_default();
                pages.push(Page::Sheet(chartsheet_page(
                    sheet_name,
                    setup,
                    raw_charts,
                    ChartsheetMarginals {
                        sources: &hf_sources,
                        normal_font: normal_font.as_ref(),
                        warnings: &mut warnings,
                    },
                )));
                continue;
            }

            let hidden = HiddenTracks::of(
                sheet,
                print_options_by_sheet
                    .get(sheet.get_name())
                    .is_some_and(|print| print.hides_unwritten_rows),
                options.include_hidden_rows,
                options.include_hidden_columns,
            );
            let prepared: Option<(SheetContext, u32, u32)> = if job.is_first() {
                area_pager = xlsx_pagination::AreaPager::default();
                kept_ctx = None;
                prepare_sheet_context(
                    sheet,
                    normal_font.as_ref(),
                    cond_fmt_hints.get(sheet.get_name()),
                    &rule_formulas,
                    table_styles.remove(sheet.get_name()).unwrap_or_default(),
                    Some(book.get_theme()),
                    cell_indents.get(sheet.get_name()),
                    row_boundary_points.get(sheet.get_name()),
                    row_style_tags.get(sheet.get_name()),
                    sparklines_by_sheet.get(sheet.get_name()),
                    indexed_colors.as_deref(),
                    !format_properties_less_sheets.contains(sheet.get_name()),
                    hidden.clone(),
                    options.print_full_cell_text,
                    print_options_by_sheet
                        .get(sheet.get_name())
                        .is_some_and(|print| print.right_to_left),
                    &job.areas,
                    page_column_limit(
                        sheet,
                        pristine_paper_sheets.contains(sheet.get_name()),
                        declared_print_margins.get(sheet.get_name()),
                        print_setups.get(sheet.get_name()),
                        print_options_by_sheet.get(sheet.get_name()),
                        options,
                    ),
                )
            } else {
                kept_ctx.take().zip(job.area()).map(|(mut ctx, area)| {
                    let (row_start, row_end) = ctx.move_to_area(area);
                    (ctx, row_start, row_end)
                })
            };
            let Some((mut ctx, row_start, row_end)) = prepared else {
                // A sheet without used cells can still carry drawings; give
                // its images a page instead of dropping them.
                let sheet_name = sheet.get_name().to_string();
                let raw_images = image_map.remove(&sheet_name);
                let raw_text_boxes = text_box_map.remove(&sheet_name);
                let raw_line_shapes = line_shape_map.remove(&sheet_name);
                let raw_charts = chart_map.remove(&sheet_name);
                if raw_images.is_some()
                    || raw_text_boxes.is_some()
                    || raw_line_shapes.is_some()
                    || raw_charts.is_some()
                {
                    let mut stub_ctx = empty_sheet_context(
                        sheet,
                        normal_font.as_ref(),
                        Some(book.get_theme()),
                        row_boundary_points.get(sheet.get_name()),
                        !format_properties_less_sheets.contains(sheet.get_name()),
                        hidden,
                    );
                    if options.skip_empty_columns {
                        collapse_empty_columns(
                            &mut stub_ctx,
                            sheet,
                            options,
                            print_options_by_sheet
                                .get(sheet.get_name())
                                .is_some_and(|print| print.prints_headings),
                            sheet_collapse_threshold_pt(
                                sheet,
                                pristine_paper_sheets.contains(sheet.get_name()),
                                declared_print_margins.get(sheet.get_name()),
                                print_setups.get(sheet.get_name()),
                                options,
                            ),
                            raw_charts.as_ref(),
                            raw_images.as_ref(),
                            raw_text_boxes.as_ref(),
                            raw_line_shapes.as_ref(),
                        );
                    }
                    stub_ctx.column_cap_pt = page_column_limit(
                        sheet,
                        pristine_paper_sheets.contains(sheet.get_name()),
                        declared_print_margins.get(sheet.get_name()),
                        print_setups.get(sheet.get_name()),
                        None,
                        options,
                    )
                    .map(|limit| limit.page_width_pt);
                    stub_ctx.cap_columns_at_page();
                    // The rows the drawings reach, for paging the sheet down
                    // them (issue #2519).
                    let anchor_corners = drawing_extent::sheet_anchor_corners(
                        raw_charts.as_ref(),
                        raw_images.as_ref(),
                        raw_text_boxes.as_ref(),
                        raw_line_shapes.as_ref(),
                    );
                    let row_tracks_pt: Vec<f64> =
                        drawing_extent::drawing_row_tracks_pt(&stub_ctx, sheet, &anchor_corners);
                    // And the columns, for paging it across them.
                    let column_tracks_pt: Vec<f64> =
                        drawing_extent::drawing_column_tracks_pt(&stub_ctx, sheet, &anchor_corners);
                    let frame_reach_pt: (f64, f64) =
                        icon_frame_reach_pt(raw_images.as_deref(), sheet, &stub_ctx);
                    let images: Vec<crate::ir::SheetImage> = raw_images
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|anchor| prints_in_its_cell(anchor, sheet, &stub_ctx))
                        .map(|anchor| anchored_image(anchor, sheet, &stub_ctx))
                        .collect();
                    let text_boxes: Vec<crate::ir::SheetTextBox> = raw_text_boxes
                        .unwrap_or_default()
                        .into_iter()
                        .map(|anchor| anchored_text_box(anchor, sheet, &stub_ctx))
                        .collect();
                    let shapes: Vec<crate::ir::SheetShape> = raw_line_shapes
                        .unwrap_or_default()
                        .into_iter()
                        .map(|anchor| anchored_line_shape(anchor, sheet, &stub_ctx))
                        .collect();
                    let charts: Vec<crate::ir::SheetChart> = raw_charts
                        .unwrap_or_default()
                        .into_iter()
                        .map(|anchor| anchored_chart(anchor, sheet, &stub_ctx))
                        .collect();
                    let (sheet_size, paper_map) = sheet_paper(
                        sheet,
                        pristine_paper_sheets.contains(sheet.get_name()),
                        print_setups.get(sheet.get_name()).is_some_and(|setup| {
                            setup.fits_to_page || setup.declines_printer_defaults
                        }),
                        declared_print_margins.get(sheet.get_name()),
                        options,
                    );
                    if !images.is_empty()
                        || !text_boxes.is_empty()
                        || !shapes.is_empty()
                        || !charts.is_empty()
                    {
                        // Excel prints the header and footer on a sheet that
                        // holds only drawings, as on any other.
                        let header = sheet_print_header(
                            sheet,
                            &sheet_name,
                            declared_print_margins.get(&sheet_name),
                            normal_font.as_ref(),
                            &hf_sources,
                            &mut warnings,
                        );
                        let footer = sheet_print_footer(
                            sheet,
                            &sheet_name,
                            declared_print_margins.get(&sheet_name),
                            normal_font.as_ref(),
                            &hf_sources,
                            &mut warnings,
                        );
                        let header_footer_variants = sheet_header_footer_variants(
                            sheet,
                            &sheet_name,
                            declared_print_margins.get(&sheet_name),
                            normal_font.as_ref(),
                            &hf_sources,
                            &mut warnings,
                        );
                        // Drawings past the printable width split into
                        // page-columns as Excel prints them (issue #713).
                        pages.extend(
                            xlsx_pagination::split_drawing_only_sheet(
                                SheetPage {
                                    name: sheet_name,
                                    size: sheet_size,
                                    margins: sheet_print_margins(
                                        sheet,
                                        declared_print_margins.get(sheet.get_name()),
                                        options.layout,
                                    ),
                                    table: Table {
                                        seats_on_windows_descent: options.layout
                                            == crate::config::Layout::Windows,
                                        right_to_left: print_options_by_sheet
                                            .get(sheet.get_name())
                                            .is_some_and(|print| print.right_to_left),
                                        ..Table::default()
                                    },
                                    header,
                                    footer,
                                    header_footer_variants,
                                    charts,
                                    images,
                                    text_boxes,
                                    shapes,
                                    paper_map,
                                },
                                options.page_column_cap(),
                                &column_tracks_pt,
                                &row_tracks_pt,
                                frame_reach_pt,
                                &drawing_only_page_flow(
                                    sheet,
                                    &print_setups,
                                    print_options_by_sheet.get(sheet.get_name()),
                                ),
                            )
                            .into_pages(&mut warnings)
                            .into_iter()
                            .map(Page::Sheet),
                        );
                    }
                }
                continue;
            };
            ctx.number_display = NumberDisplay::new(&book, options);
            if options.layout == crate::config::Layout::Windows {
                let (_, paper_map) = sheet_paper(
                    sheet,
                    pristine_paper_sheets.contains(sheet.get_name()),
                    print_setups
                        .get(sheet.get_name())
                        .is_some_and(|setup| setup.fits_to_page || setup.declines_printer_defaults),
                    declared_print_margins.get(sheet.get_name()),
                    options,
                );
                ctx.windows_text_scale =
                    windows_metrics::sheet_text_scale(sheet, paper_map.as_ref());
                ctx.is_fitted_to_pages = print_setups
                    .get(sheet.get_name())
                    .is_some_and(|setup| setup.fits_to_page);
            }
            // Without a print area the printed range reaches the drawings
            // too (issue #2519).
            let mut row_end: u32 = row_end;
            if job.area().is_none() {
                drawing_extent::extend_printed_range_to_drawings(
                    &mut ctx,
                    &mut row_end,
                    sheet,
                    &drawing_extent::sheet_anchor_corners(
                        chart_map.get(sheet.get_name()),
                        image_map.get(sheet.get_name()),
                        text_box_map.get(sheet.get_name()),
                        line_shape_map.get(sheet.get_name()),
                    ),
                );
            }

            if options.skip_empty_columns {
                collapse_empty_columns(
                    &mut ctx,
                    sheet,
                    options,
                    print_options_by_sheet
                        .get(sheet.get_name())
                        .is_some_and(|print| print.prints_headings),
                    sheet_collapse_threshold_pt(
                        sheet,
                        pristine_paper_sheets.contains(sheet.get_name()),
                        declared_print_margins.get(sheet.get_name()),
                        print_setups.get(sheet.get_name()),
                        options,
                    ),
                    chart_map.get(sheet.get_name()),
                    image_map.get(sheet.get_name()),
                    text_box_map.get(sheet.get_name()),
                    line_shape_map.get(sheet.get_name()),
                );
            }

            let print_titles = find_print_titles(&book, sheet);
            let titles = print_areas::AreaTitles::of(&ctx, print_titles, (row_start, row_end));
            let rows = titles.build_rows(sheet, &mut ctx, row_start, row_end);
            // Breaks outside the printed rows split nothing.
            let mut row_breaks = collect_row_breaks(sheet);
            let mut fit: xlsx_pagination::SheetFit = sheet_fit(
                sheet,
                sheet.get_name(),
                &print_setups,
                (row_start, row_end),
                &ctx,
            );
            row_breaks.retain(|row| (row_start..row_end).contains(row));
            // Fitted to a number of pages down, a sheet keeps none of them.
            if fit.fits_to_page && fit.pages_tall.is_some() {
                row_breaks.clear();
            }
            // The title rows of a page that does not hold them itself.
            let title_rows: Vec<TableRow> = match titles.rows {
                Some((start, end)) if titles.rows_above.is_some() || !row_breaks.is_empty() => {
                    titles.build_rows(sheet, &mut ctx, start, end)
                }
                _ => Vec::new(),
            };
            // Those of them that the first page needs above its own rows.
            let rows_above: Vec<TableRow> =
                titles.rows_above.map_or_else(Vec::new, |(start, end)| {
                    title_rows[..(end + 1 - start) as usize].to_vec()
                });
            ctx.note_wrapped_rows(&rows, row_start);
            if let Some((title_start, _)) = titles.rows_above {
                ctx.note_wrapped_rows(&rows_above, title_start);
            }
            let titles_lead_pt: (f64, f64) = titles.lead_pt(sheet, &ctx);
            let area_place: Option<xlsx_pagination::AreaPlace> = job
                .area()
                .map(|_| area_place(sheet, &ctx, (row_start, row_end), titles_lead_pt));

            let sheet_name = sheet.get_name().to_string();
            let sheet_print_options: print_options::SheetPrintOptions = print_options_by_sheet
                .get(&sheet_name)
                .copied()
                .unwrap_or_default();

            let title_columns: Option<(usize, usize)> =
                print_headings::heading_adjusted_title_columns(
                    match titles.column_count() {
                        0 => title_column_indices(print_titles, &ctx),
                        // Title columns can begin left of the range and end in it.
                        count => {
                            let inside = title_column_indices(print_titles, &ctx);
                            Some((0, count + inside.map_or(0, |(_, end)| end)))
                        }
                    },
                    sheet_print_options.prints_headings,
                );
            if fit.pages_tall.is_some() {
                fit.sheet_height_pt += wrapped_row_floor_excess_pt(sheet, &rows, row_start, &ctx);
                if let Some((title_start, _)) = titles.rows_above {
                    fit.sheet_height_pt += titles.rows_above_track_pt(sheet, &ctx)
                        + wrapped_row_floor_excess_pt(sheet, &rows_above, title_start, &ctx);
                }
            }
            let header_footer_scales_with_doc: bool =
                sheet_header_footer_scales_with_doc(sheet.get_name(), &print_setups);
            let flow: xlsx_pagination::PageFlow = page_flow(
                sheet,
                &fit,
                &sheet_print_options,
                &ctx,
                &titles,
                job.area().is_some(),
            );
            // Only the rows named by `_xlnm.Print_Titles` repeat on later
            // pages. Rows above them still lead the table, but print once, so
            // they go into a non-repeating header block.
            let (non_repeating_header_row_count, header_row_count): (usize, usize) =
                titles.rows.map_or((0, 0), |(title_start, title_end)| {
                    (
                        title_start.saturating_sub(row_start) as usize,
                        (title_end + 1 - title_start) as usize,
                    )
                });

            // Extract sheet header/footer
            let sheet_header = sheet_print_header(
                sheet,
                &sheet_name,
                declared_print_margins.get(&sheet_name),
                normal_font.as_ref(),
                &hf_sources,
                if job.is_first() {
                    &mut warnings
                } else {
                    &mut told_warnings
                },
            );
            let sheet_footer = sheet_print_footer(
                sheet,
                &sheet_name,
                declared_print_margins.get(&sheet_name),
                normal_font.as_ref(),
                &hf_sources,
                if job.is_first() {
                    &mut warnings
                } else {
                    &mut told_warnings
                },
            );
            let sheet_header_footer_variants = sheet_header_footer_variants(
                sheet,
                &sheet_name,
                declared_print_margins.get(&sheet_name),
                normal_font.as_ref(),
                &hf_sources,
                if job.is_first() {
                    &mut warnings
                } else {
                    &mut told_warnings
                },
            );

            // Pull charts for this sheet (if any)
            let mut sheet_charts: Vec<crate::ir::SheetChart> = job
                .drawings_of(&mut chart_map)
                .into_iter()
                .map(|anchor| anchored_chart(anchor, sheet, &ctx))
                .collect();
            if let Some(place) = &area_place {
                // A chart no drawing anchors flows after the first area.
                let (anchored, flowing): (Vec<_>, Vec<_>) = sheet_charts
                    .into_iter()
                    .partition(|chart| chart.placement.is_some());
                sheet_charts = xlsx_pagination::drawings_in_print_area(anchored, place);
                if job.is_first() {
                    sheet_charts.extend(flowing);
                }
            }
            for sheet_chart in &sheet_charts {
                if !crate::render::typst_gen::chart_uses_data_table(&sheet_chart.chart) {
                    continue;
                }
                let title = sheet_chart
                    .chart
                    .title
                    .as_deref()
                    .unwrap_or("untitled")
                    .to_string();
                warnings.push(ConvertWarning::FallbackUsed {
                    format: "XLSX".to_string(),
                    from: format!("chart ({title})"),
                    to: "data table".to_string(),
                });
            }
            // Sort by anchor row
            sheet_charts.sort_by_key(|sheet_chart| sheet_chart.anchor_row);
            let mut sheet_images: Vec<crate::ir::SheetImage> = job
                .drawings_of(&mut image_map)
                .into_iter()
                .filter(|anchor| prints_in_its_cell(anchor, sheet, &ctx))
                .map(|anchor| anchored_image(anchor, sheet, &ctx))
                .collect();
            if let Some(place) = &area_place {
                sheet_images = xlsx_pagination::drawings_in_print_area(sheet_images, place);
            }
            sheet_images.sort_by_key(|sheet_image| sheet_image.anchor_row);
            let mut sheet_text_boxes: Vec<crate::ir::SheetTextBox> = job
                .drawings_of(&mut text_box_map)
                .into_iter()
                .map(|anchor| anchored_text_box(anchor, sheet, &ctx))
                .collect();
            if let Some(place) = &area_place {
                sheet_text_boxes = xlsx_pagination::drawings_in_print_area(sheet_text_boxes, place);
            }
            sheet_text_boxes.sort_by_key(|text_box| text_box.anchor_row);
            let mut sheet_shapes: Vec<crate::ir::SheetShape> = job
                .drawings_of(&mut line_shape_map)
                .into_iter()
                .map(|anchor| anchored_line_shape(anchor, sheet, &ctx))
                .collect();
            if let Some(place) = &area_place {
                sheet_shapes = xlsx_pagination::drawings_in_print_area(sheet_shapes, place);
            }
            sheet_shapes.sort_by_key(|sheet_shape| sheet_shape.anchor_row);

            if row_breaks.is_empty() {
                // No page breaks — single page
                let rows: Vec<TableRow> = rows_above.into_iter().chain(rows).collect();
                let sheet_row_numbers: Option<Vec<u32>> =
                    sheet_print_options.prints_headings.then(|| {
                        titles
                            .rows_above
                            .into_iter()
                            .flat_map(|(start, end)| start..=end)
                            .chain(row_start..=row_end)
                            .collect()
                    });
                let (sheet_size, paper_map) = sheet_paper(
                    sheet,
                    pristine_paper_sheets.contains(sheet.get_name()),
                    print_setups
                        .get(sheet.get_name())
                        .is_some_and(|setup| setup.fits_to_page || setup.declines_printer_defaults),
                    declared_print_margins.get(sheet.get_name()),
                    options,
                );
                let mut sheet_page = SheetPage {
                    name: sheet_name,
                    size: sheet_size,
                    margins: sheet_print_margins(
                        sheet,
                        declared_print_margins.get(sheet.get_name()),
                        options.layout,
                    ),
                    table: Table {
                        powerpoint: None,
                        rows,
                        column_widths: titles.printed_column_widths(&ctx),
                        header_row_count,
                        non_repeating_header_row_count,
                        alignment: None,
                        default_cell_padding: Some(xlsx_cells::default_cell_padding(
                            ctx.normal_font.as_ref(),
                        )),
                        use_content_driven_row_heights: false,
                        default_vertical_align: Some(crate::ir::CellVerticalAlign::Bottom),
                        seats_bottom_aligned_text_on_descender: true,
                        bottom_aligned_descent_floor_pt: bottom_aligned_descent_floor_pt(
                            ctx.normal_font.as_ref(),
                        ),
                        seats_on_windows_descent: ctx
                            .normal_font
                            .as_ref()
                            .is_some_and(xlsx_cells::NormalFont::uses_windows_layout),
                        border_paint_model: TableBorderPaintModel::ExcelBoundaryBands,
                        prints_gridlines: sheet_print_options.prints_gridlines,
                        prints_headings: false,
                        centers_between_print_margins: sheet_print_options.centers_horizontally,
                        centers_vertically_between_print_margins: sheet_print_options
                            .centers_vertically,
                        right_to_left: sheet_print_options.right_to_left,
                        print_scale: None,
                    },
                    header: sheet_header.clone(),
                    footer: sheet_footer.clone(),
                    header_footer_variants: sheet_header_footer_variants.clone(),
                    charts: sheet_charts,
                    images: sheet_images,
                    text_boxes: sheet_text_boxes,
                    shapes: sheet_shapes,
                    paper_map,
                };
                if let Some(numbers) = sheet_row_numbers.as_deref() {
                    print_headings::augment_page_with_print_headings(
                        &mut sheet_page,
                        numbers,
                        |index| titles.sheet_column(&ctx, index),
                        normal_font.as_ref(),
                        ctx.heading_tracks,
                    );
                }
                // The heading gutter adds a row and a column the labels'
                // positions do not count, so a sheet printing headings
                // repeats none.
                let page_top_labels: Option<pivot_titles::PageTopLabels> = pivot_label_areas
                    .get(&sheet_page.name)
                    .filter(|_| sheet_row_numbers.is_none())
                    .map(|areas| {
                        pivot_titles::page_top_labels(
                            areas,
                            (row_start, row_end),
                            (ctx.col_start, ctx.col_end),
                            |column, row| {
                                sheet
                                    .get_cell((column, row))
                                    .is_some_and(|cell| !cell.get_value().is_empty())
                            },
                        )
                    })
                    .map(|labels| {
                        let rows_before: usize = titles
                            .rows_above
                            .map_or(0, |(start, end)| (end + 1 - start) as usize);
                        labels_behind_titles(labels, rows_before, titles.column_count())
                    });
                let settled = area_pager.push(
                    xlsx_pagination::UnsplitPage {
                        page: sheet_page,
                        title_columns,
                        fit,
                        page_top_labels,
                        flow: flow.clone(),
                    },
                    true,
                    job.is_last(),
                );
                for area in settled {
                    pages.extend(
                        xlsx_pagination::split_settled_area(
                            area,
                            header_footer_scales_with_doc,
                            options.page_column_cap(),
                        )
                        .into_pages(&mut warnings)
                        .into_iter()
                        .map(Page::Sheet),
                    );
                }
            } else {
                // Split rows at break points
                // Breaks are 1-indexed row numbers; break after that row
                let mut rows: Vec<TableRow> = rows;
                let starts: Vec<usize> = row_breaks
                    .iter()
                    .filter_map(|row| (row + 1).checked_sub(row_start))
                    .map(|start| start as usize)
                    .filter(|start| (1..rows.len()).contains(start))
                    .collect();
                xlsx_pagination::split_merges_at_rows(
                    &mut rows,
                    titles.column_count() + ctx.column_widths.len(),
                    &starts,
                );
                let mut segments: Vec<(u32, Vec<TableRow>)> = Vec::new();
                let mut current_segment: Vec<TableRow> = Vec::new();
                let mut current_segment_start: u32 = row_start;
                let mut break_idx = 0;

                for (i, row) in rows.into_iter().enumerate() {
                    let actual_row = row_start + i as u32; // 1-indexed row number
                    if current_segment.is_empty() {
                        current_segment_start = actual_row;
                    }
                    current_segment.push(row);

                    // Check if this row is a break point
                    if break_idx < row_breaks.len() && actual_row == row_breaks[break_idx] {
                        segments
                            .push((current_segment_start, std::mem::take(&mut current_segment)));
                        break_idx += 1;
                    }
                }
                // Push remaining rows as the last segment
                if !current_segment.is_empty() {
                    segments.push((current_segment_start, current_segment));
                }
                // A segment whose rows are all left out prints no page, as in
                // Excel: a page break before and after a filtered-out group
                // gave an empty page (issue #2527). One segment always stays.
                let segment_shows = |(start, rows): &(u32, Vec<TableRow>)| {
                    (*start..*start + rows.len() as u32).any(|row| !ctx.hidden.rows.contains(&row))
                };
                if segments.iter().any(segment_shows) {
                    segments.retain(segment_shows);
                }

                let segment_count: usize = segments.len();
                let row_track_pt = |row: u32| ctx.drawn_row_pt(sheet, row);
                let last_row: u32 = segments
                    .last()
                    .map_or(row_start, |(start, rows)| start + rows.len() as u32);
                // The top of each row, and of the one after the last.
                let row_tops_pt: Vec<f64> =
                    xlsx_pagination::running_totals((row_start..last_row).map(row_track_pt));
                // The drawings already stand below the titles of the first page.
                let top_of = |row: u32| titles_lead_pt.1 + row_tops_pt[(row - row_start) as usize];
                let mut first_segment = true;
                for (segment_index, (segment_start_row, mut segment)) in
                    segments.into_iter().enumerate()
                {
                    // A drawing prints on the pages of the rows it lies over.
                    // The first and last segments keep what lies outside every
                    // row, such as a drawing below the last one.
                    let segment_end_row: u32 = segment_start_row + segment.len() as u32;
                    let band_top_pt: f64 = top_of(segment_start_row);
                    let band: (f64, f64) = (
                        if first_segment {
                            f64::NEG_INFINITY
                        } else {
                            band_top_pt
                        },
                        if segment_index + 1 == segment_count {
                            f64::INFINITY
                        } else {
                            top_of(segment_end_row)
                        },
                    );
                    let mut segment_header_rows: usize = 0;
                    let mut segment_lead_rows: usize = 0;
                    // Title rows a later segment repeats, with their original
                    // worksheet numbers for the heading gutter.
                    let mut prepended_title_range: Option<(u32, u32)> = None;
                    if first_segment {
                        prepended_title_range = titles.rows_above;
                        segment.splice(0..0, rows_above.iter().cloned());
                        segment_lead_rows = non_repeating_header_row_count.min(segment.len());
                        segment_header_rows =
                            header_row_count.min(segment.len() - segment_lead_rows);
                    } else if titles.rows.is_some() {
                        // This segment doesn't contain the title rows — prepend.
                        segment_header_rows = title_rows.len();
                        prepended_title_range = titles.rows;
                        segment.splice(0..0, title_rows.iter().cloned());
                    }
                    let lead_pt: f64 = prepended_title_range
                        .map_or(0.0, |(start, end)| (start..=end).map(row_track_pt).sum());
                    let shift_pt: f64 = if first_segment {
                        0.0
                    } else {
                        lead_pt - band_top_pt
                    };
                    first_segment = false;
                    let sheet_row_numbers: Option<Vec<u32>> =
                        sheet_print_options.prints_headings.then(|| {
                            let prepended_rows: usize = prepended_title_range
                                .map(|(start, end)| (end - start + 1) as usize)
                                .unwrap_or(0);
                            let data_rows: u32 = (segment.len() - prepended_rows) as u32;
                            prepended_title_range
                                .map(|(start, end)| (start..=end).collect::<Vec<u32>>())
                                .unwrap_or_default()
                                .into_iter()
                                .chain(segment_start_row..segment_start_row + data_rows)
                                .collect()
                        });
                    let (sheet_size, paper_map) = sheet_paper(
                        sheet,
                        pristine_paper_sheets.contains(sheet.get_name()),
                        print_setups.get(sheet.get_name()).is_some_and(|setup| {
                            setup.fits_to_page || setup.declines_printer_defaults
                        }),
                        declared_print_margins.get(sheet.get_name()),
                        options,
                    );
                    let mut sheet_page = SheetPage {
                        name: sheet_name.clone(),
                        size: sheet_size,
                        margins: sheet_print_margins(
                            sheet,
                            declared_print_margins.get(sheet.get_name()),
                            options.layout,
                        ),
                        table: Table {
                            powerpoint: None,
                            rows: segment,
                            column_widths: titles.printed_column_widths(&ctx),
                            header_row_count: segment_header_rows,
                            non_repeating_header_row_count: segment_lead_rows,
                            alignment: None,
                            default_cell_padding: Some(xlsx_cells::default_cell_padding(
                                ctx.normal_font.as_ref(),
                            )),
                            use_content_driven_row_heights: false,
                            default_vertical_align: Some(crate::ir::CellVerticalAlign::Bottom),
                            seats_bottom_aligned_text_on_descender: true,
                            bottom_aligned_descent_floor_pt: bottom_aligned_descent_floor_pt(
                                ctx.normal_font.as_ref(),
                            ),
                            seats_on_windows_descent: ctx
                                .normal_font
                                .as_ref()
                                .is_some_and(xlsx_cells::NormalFont::uses_windows_layout),
                            border_paint_model: TableBorderPaintModel::ExcelBoundaryBands,
                            prints_gridlines: sheet_print_options.prints_gridlines,
                            prints_headings: false,
                            centers_between_print_margins: sheet_print_options.centers_horizontally,
                            centers_vertically_between_print_margins: sheet_print_options
                                .centers_vertically,
                            right_to_left: sheet_print_options.right_to_left,
                            print_scale: None,
                        },
                        header: sheet_header.clone(),
                        footer: sheet_footer.clone(),
                        header_footer_variants: sheet_header_footer_variants.clone(),
                        charts: xlsx_pagination::drawings_in_row_band(
                            &sheet_charts,
                            band,
                            shift_pt,
                        ),
                        images: xlsx_pagination::drawings_in_row_band(
                            &sheet_images,
                            band,
                            shift_pt,
                        ),
                        text_boxes: xlsx_pagination::drawings_in_row_band(
                            &sheet_text_boxes,
                            band,
                            shift_pt,
                        ),
                        shapes: xlsx_pagination::drawings_in_row_band(
                            &sheet_shapes,
                            band,
                            shift_pt,
                        ),
                        paper_map,
                    };
                    if let Some(numbers) = sheet_row_numbers.as_deref() {
                        print_headings::augment_page_with_print_headings(
                            &mut sheet_page,
                            numbers,
                            |index| titles.sheet_column(&ctx, index),
                            normal_font.as_ref(),
                            ctx.heading_tracks,
                        );
                    }
                    let settled = area_pager.push(
                        xlsx_pagination::UnsplitPage {
                            page: sheet_page,
                            title_columns,
                            fit,
                            page_top_labels: None,
                            flow: flow.clone(),
                        },
                        segment_index + 1 == segment_count,
                        job.is_last(),
                    );
                    for area in settled {
                        pages.extend(
                            xlsx_pagination::split_settled_area(
                                area,
                                header_footer_scales_with_doc,
                                options.page_column_cap(),
                            )
                            .into_pages(&mut warnings)
                            .into_iter()
                            .map(Page::Sheet),
                        );
                    }
                }
            }
            kept_ctx = Some(ctx);
        }

        if pages.is_empty()
            && let Some(page) = empty_workbook_page(
                &book,
                options,
                &pristine_paper_sheets,
                &declared_print_margins,
            )
            .or_else(|| blank_application_page(options))
        {
            pages.push(Page::Sheet(page));
        }

        Ok((
            Document {
                metadata,
                pages,
                styles: StyleSheet::default(),
            },
            warnings,
        ))
    }
}

/// Extract metadata from umya-spreadsheet Properties.
/// Empty strings are converted to None.
fn extract_xlsx_metadata(book: &umya_spreadsheet::Spreadsheet) -> Metadata {
    let props = book.get_properties();
    let non_empty = |s: &str| {
        if s.is_empty() {
            None
        } else {
            Some(s.to_string())
        }
    };
    Metadata {
        title: non_empty(props.get_title()),
        author: non_empty(props.get_creator()),
        subject: non_empty(props.get_subject()),
        description: non_empty(props.get_description()),
        created: non_empty(props.get_created()),
        modified: non_empty(props.get_modified()),
    }
}

#[cfg(test)]
#[path = "xlsx_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "xlsx_drawing_anchor_tests.rs"]
mod drawing_anchor_tests;

#[cfg(test)]
#[path = "xlsx_sheet_layout_tests.rs"]
mod sheet_layout_tests;
