//! The paint a table style lays over an Excel table (`xl/tables/*.xml`) or
//! a pivot table (`xl/pivotTables/*.xml`).
//!
//! A table's styling lives only in `<tableStyleInfo>`. None of it is recoverable
//! from the cell records: every body cell of the audited table carries a
//! `cellXfs` entry with `fillId="0"` and no border, so reading styles alone
//! leaves all 171 rows white (issue #532) and every rule missing (issue #1080).

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::Event;

use super::xlsx_cells::parse_column_letters;
use super::xlsx_drawing::{parse_rels_by_type, read_zip_entry_string, resolve_relative_xl_path};
use crate::ir::Color;
use crate::parser::xml_util::get_attr_str;

#[path = "xlsx_table_custom_styles.rs"]
mod custom_styles;
use custom_styles::{CustomTableStyles, ElementFormats, custom_table_styles};
#[path = "xlsx_pivot_styles.rs"]
mod pivot_styles;
#[path = "xlsx_range_style.rs"]
mod range_style;
#[path = "xlsx_style_presets.rs"]
mod style_presets;
pub(super) use range_style::RangeStyle;
use range_style::{Block, Span, StyledArea};
use style_presets::built_in_style;

/// The style paint for each sheet that declares one, keyed by sheet name.
pub(super) type SheetTableStyles = HashMap<String, Vec<RangeStyle>>;

/// The theme slots a built-in table style resolves its colours against.
struct StylePalette {
    /// `accent1`..`accent6`, in order.
    accents: Vec<Color>,
    /// `lt1`, the background the accent-less styles shade their band out of.
    light: Color,
    /// `dk1`, which those same styles rule in.
    dark: Color,
    /// `lt2` and `dk2`, which only a custom style's colours name.
    light2: Option<Color>,
    dark2: Option<Color>,
}

/// The elements of the style `name`: a workbook's own style shadows a
/// built-in of the same name.
fn named_style(
    name: &str,
    palette: &StylePalette,
    custom: &CustomTableStyles,
) -> Option<ElementFormats> {
    custom
        .get(name)
        .cloned()
        .or_else(|| built_in_style(name, palette))
}

/// Excel's integer HLS range.
///
/// The OOXML note on `tint` names 255, but only 240 — the range Win32's
/// `RGBToHLS` has always used — reproduces a native export: a `4F81BD`
/// accent 1 tinted 0.8 prints `DCE6F1`, which 255 misses by a level
/// (`DBE5F1`) and a per-channel RGB tint misses the other way (`DCE6F2`,
/// issue #1125).
const HLS_MAX: i32 = 240;
const RGB_MAX: i32 = 255;

/// Move `color`'s luminance `amount` of the way to white, or to black where
/// `amount` is negative, the way OOXML's `tint` attribute does.
///
/// Measured against native Excel-for-Mac exports of one table restyled under
/// two Office themes: `4F81BD` gives `DCE6F1`/`95B3D7`, `5B9BD5` gives
/// `DDEBF7`/`9BC2E6` and `C0504D` gives `F2DCDB`/`DA9694` at 0.8 and 0.4, and
/// white gives `D9D9D9` at -0.15. The moved luminance truncates rather than
/// rounds — rounding misses four of those seven by a level.
fn tint(color: Color, amount: f64) -> Color {
    let (hue, luminance, saturation): (i32, i32, i32) = to_hls(color);
    let moved: f64 = if amount < 0.0 {
        f64::from(luminance) * (1.0 + amount)
    } else {
        f64::from(luminance) * (1.0 - amount) + f64::from(HLS_MAX) * amount
    };
    from_hls(hue, moved as i32, saturation)
}

/// Win32's `RGBToHLS`, in the integer arithmetic it is defined with.
fn to_hls(color: Color) -> (i32, i32, i32) {
    let (red, green, blue): (i32, i32, i32) =
        (i32::from(color.r), i32::from(color.g), i32::from(color.b));
    let brightest: i32 = red.max(green).max(blue);
    let darkest: i32 = red.min(green).min(blue);
    let sum: i32 = brightest + darkest;
    let span: i32 = brightest - darkest;
    let luminance: i32 = (sum * HLS_MAX + RGB_MAX) / (2 * RGB_MAX);
    if span == 0 {
        return (0, luminance, 0);
    }
    let saturation: i32 = if luminance <= HLS_MAX / 2 {
        (span * HLS_MAX + sum / 2) / sum
    } else {
        (span * HLS_MAX + (2 * RGB_MAX - sum) / 2) / (2 * RGB_MAX - sum)
    };
    let distance =
        |channel: i32| -> i32 { ((brightest - channel) * (HLS_MAX / 6) + span / 2) / span };
    let hue: i32 = if red == brightest {
        distance(blue) - distance(green)
    } else if green == brightest {
        HLS_MAX / 3 + distance(red) - distance(blue)
    } else {
        2 * HLS_MAX / 3 + distance(green) - distance(red)
    };
    (hue.rem_euclid(HLS_MAX), luminance, saturation)
}

/// Win32's `HLSToRGB`.
///
/// Its zero-saturation shortcut is left out on purpose: it truncates where the
/// general path rounds, which lands `D8D8D8` for the `lt1` shade a native
/// export bands `D9D9D9`. With no saturation the general path collapses to the
/// same single level anyway, so dropping the shortcut only changes the
/// rounding.
fn from_hls(hue: i32, luminance: i32, saturation: i32) -> Color {
    let upper: i32 = if luminance <= HLS_MAX / 2 {
        (luminance * (HLS_MAX + saturation) + HLS_MAX / 2) / HLS_MAX
    } else {
        luminance + saturation - (luminance * saturation + HLS_MAX / 2) / HLS_MAX
    };
    let lower: i32 = 2 * luminance - upper;
    let channel = |hue_offset: i32| -> u8 {
        let level: i32 = hue_level(lower, upper, hue + hue_offset);
        ((level * RGB_MAX + HLS_MAX / 2) / HLS_MAX).clamp(0, RGB_MAX) as u8
    };
    Color::new(channel(HLS_MAX / 3), channel(0), channel(-HLS_MAX / 3))
}

/// One channel's level, interpolated between `lower` and `upper` across the
/// hue wheel — Win32's `HueToRGB`.
fn hue_level(lower: i32, upper: i32, hue: i32) -> i32 {
    let hue: i32 = hue.rem_euclid(HLS_MAX);
    let sixth: i32 = HLS_MAX / 6;
    if hue < sixth {
        lower + ((upper - lower) * hue + HLS_MAX / 12) / sixth
    } else if hue < HLS_MAX / 2 {
        upper
    } else if hue < 2 * HLS_MAX / 3 {
        lower + ((upper - lower) * (2 * HLS_MAX / 3 - hue) + HLS_MAX / 12) / sixth
    } else {
        lower
    }
}

/// Read a table part's style paint.
///
/// `None` when the range is unreadable, or when the style resolves to nothing
/// the table would print: a name neither the workbook nor Excel defines, or
/// a style whose only paint is a stripe the table turned off.
#[cfg(test)]
fn parse_table_part(xml: &str, palette: &StylePalette) -> Option<RangeStyle> {
    parse_table_part_with(xml, palette, &CustomTableStyles::new())
}

/// What a table's `<tableStyleInfo>` asks for.
#[derive(Debug, Default, Clone, Copy)]
struct TableStyleOptions {
    first_column: bool,
    last_column: bool,
    row_stripes: bool,
    column_stripes: bool,
}

/// [`parse_table_part`] for a workbook whose `styles.xml` defines the
/// custom table styles `custom`, which a table names as it names a built-in.
fn parse_table_part_with(
    xml: &str,
    palette: &StylePalette,
    custom: &CustomTableStyles,
) -> Option<RangeStyle> {
    let mut reader = Reader::from_str(xml);
    let mut range: Option<(u32, u32, u32, u32)> = None;
    let mut header_rows: u32 = 0;
    let mut totals_row_count: u32 = 0;
    let mut style: Option<ElementFormats> = None;
    let mut options = TableStyleOptions::default();

    loop {
        let event = reader.read_event();
        let element = match event {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => e.clone(),
            Ok(Event::Eof) | Err(_) => break,
            _ => continue,
        };
        match element.local_name().as_ref() {
            b"table" => {
                range = get_attr_str(&element, b"ref")
                    .as_deref()
                    .and_then(parse_range);
                header_rows = get_attr_str(&element, b"headerRowCount")
                    .and_then(|value| value.parse::<u32>().ok())
                    // ECMA-376 defaults headerRowCount to 1.
                    .unwrap_or(1);
                totals_row_count = get_attr_str(&element, b"totalsRowCount")
                    .and_then(|value| value.parse::<u32>().ok())
                    .unwrap_or(0);
            }
            b"tableStyleInfo" => {
                let shows = |name: &[u8]| is_true(get_attr_str(&element, name).as_deref());
                options = TableStyleOptions {
                    first_column: shows(b"showFirstColumn"),
                    last_column: shows(b"showLastColumn"),
                    row_stripes: shows(b"showRowStripes"),
                    column_stripes: shows(b"showColumnStripes"),
                };
                style = get_attr_str(&element, b"name")
                    .as_deref()
                    .and_then(|name| named_style(name, palette, custom));
            }
            _ => {}
        }
    }

    let (first_col, first_row, last_col, last_row) = range?;
    let table = Block {
        first_col,
        last_col,
        first_row,
        last_row,
    };
    let areas: Vec<StyledArea> =
        table_areas(&style?, table, header_rows, totals_row_count, options);
    RangeStyle::new(vec![table], areas, HashMap::new(), palette.dark)
}

fn is_true(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true"))
}

/// The areas a table style's elements cover, in the order Excel lays them:
/// each later element wins over the ones before it.
///
/// The stripes alternate from the top of the body rather than from row 1,
/// and from the table's first column whether or not that is emphasised; they
/// leave out the header and the totals row. The first and last columns run
/// the table's height.
fn table_areas(
    style: &ElementFormats,
    table: Block,
    header_rows: u32,
    totals_rows: u32,
    options: TableStyleOptions,
) -> Vec<StyledArea> {
    let first_body: u32 = table.first_row.saturating_add(header_rows);
    // Past the last row when the table declares no totals row.
    let first_total: u32 = table
        .last_row
        .saturating_add(1)
        .saturating_sub(totals_rows)
        .max(first_body);
    let (all_cols, all_rows) = (
        Span::all(table.first_col, table.last_col),
        Span::all(table.first_row, table.last_row),
    );
    let body_rows = Span::all(first_body, first_total.saturating_sub(1));
    let header = Span::all(table.first_row, first_body.saturating_sub(1));
    let totals = Span::all(first_total, table.last_row);
    let first_col = Span::all(table.first_col, table.first_col);
    let last_col = Span::all(table.last_col, table.last_col);
    let stripes = |first: u32, last: u32, second: bool, kind: [&str; 2]| {
        let sizes: [u32; 2] = kind.map(|element| style.stripe_size(element));
        let offset: u32 = if second { sizes[0] } else { 0 };
        Span::stripe(
            first,
            last,
            sizes[0].saturating_add(sizes[1]),
            offset,
            sizes[usize::from(second)],
        )
    };
    let columns = |second: bool| {
        stripes(
            table.first_col,
            table.last_col,
            second,
            ["firstColumnStripe", "secondColumnStripe"],
        )
    };
    let rows = |second: bool| {
        stripes(
            first_body,
            first_total.saturating_sub(1),
            second,
            ["firstRowStripe", "secondRowStripe"],
        )
    };
    [
        ("wholeTable", true, all_cols, all_rows),
        (
            "firstColumnStripe",
            options.column_stripes,
            columns(false),
            body_rows,
        ),
        (
            "secondColumnStripe",
            options.column_stripes,
            columns(true),
            body_rows,
        ),
        ("firstRowStripe", options.row_stripes, all_cols, rows(false)),
        ("secondRowStripe", options.row_stripes, all_cols, rows(true)),
        ("lastColumn", options.last_column, last_col, all_rows),
        ("firstColumn", options.first_column, first_col, all_rows),
        ("headerRow", true, all_cols, header),
        ("totalRow", true, all_cols, totals),
        ("firstHeaderCell", options.first_column, first_col, header),
        ("lastHeaderCell", options.last_column, last_col, header),
        ("firstTotalCell", options.first_column, first_col, totals),
        ("lastTotalCell", options.last_column, last_col, totals),
    ]
    .into_iter()
    .zip(0u8..)
    .filter(|((_, shown, _, _), _)| *shown)
    .filter_map(|((element, _, cols, rows), rank)| {
        Some(StyledArea {
            cols,
            rows,
            rank,
            format: style.get(element)?,
        })
    })
    .collect()
}

/// Parse an `A4:H175`-style range into `(start_col, start_row, end_col, end_row)`.
/// A table without a header row can be a single cell, written `A2`.
fn parse_range(reference: &str) -> Option<(u32, u32, u32, u32)> {
    let (start, end) = reference.split_once(':').unwrap_or((reference, reference));
    let (start_col, start_row) = parse_cell_reference(start)?;
    let (end_col, end_row) = parse_cell_reference(end)?;
    Some((start_col, start_row, end_col, end_row))
}

/// Parse an `A4`-style reference into a 1-based `(column, row)`.
fn parse_cell_reference(reference: &str) -> Option<(u32, u32)> {
    let split: usize = reference.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = reference.split_at(split);
    Some((parse_column_letters(letters)?, digits.parse().ok()?))
}

/// The theme slots the built-in styles resolve against.
///
/// A workbook without a theme part, as some libraries write, takes the one a
/// new workbook gets in current Excel: the Office 2023 theme.
fn style_palette(theme_xml: &str) -> StylePalette {
    let scheme = crate::parser::drawingml::parse_theme_color_scheme(theme_xml);
    let slot = |name: &str, office: Color| scheme.get(name).copied().unwrap_or(office);
    let accents: [Color; 6] = [
        Color::new(0x15, 0x60, 0x82),
        Color::new(0xE9, 0x71, 0x32),
        Color::new(0x19, 0x6B, 0x24),
        Color::new(0x0F, 0x9E, 0xD5),
        Color::new(0xA0, 0x2B, 0x93),
        Color::new(0x4E, 0xA7, 0x2E),
    ];
    StylePalette {
        accents: (1..=6)
            .zip(accents)
            .map(|(index, office)| slot(&format!("accent{index}"), office))
            .collect(),
        light: slot("lt1", Color::white()),
        dark: slot("dk1", Color::black()),
        light2: Some(slot("lt2", Color::new(0xE8, 0xE8, 0xE8))),
        dark2: Some(slot("dk2", Color::new(0x0E, 0x28, 0x41))),
    }
}

/// Collect every sheet's table and pivot table style paint from the workbook.
pub(super) fn extract_table_styles(data: &[u8]) -> SheetTableStyles {
    let Ok(mut archive) = crate::parser::open_zip(data) else {
        return SheetTableStyles::new();
    };
    let workbook_xml: String = read_zip_entry_string(&mut archive, "xl/workbook.xml");
    let workbook_rels_xml: String =
        read_zip_entry_string(&mut archive, "xl/_rels/workbook.xml.rels");
    let rid_to_target = super::xlsx_drawing::parse_rels_targets(&workbook_rels_xml);

    let theme_path: String = parse_rels_by_type(&workbook_rels_xml, "theme")
        .first()
        .map(|target| resolve_relative_xl_path("xl", target))
        .unwrap_or_else(|| "xl/theme/theme1.xml".to_string());
    let theme_xml: String = read_zip_entry_string(&mut archive, &theme_path);
    let palette: StylePalette = style_palette(&theme_xml);
    let styles_xml: String = read_zip_entry_string(&mut archive, "xl/styles.xml");
    let custom: CustomTableStyles = custom_table_styles(&styles_xml, &palette);

    let mut styles: SheetTableStyles = HashMap::new();
    for (sheet_name, sheet_rid) in super::xlsx_drawing::parse_workbook_sheet_rids(&workbook_xml) {
        let Some(sheet_target) = rid_to_target.get(&sheet_rid) else {
            continue;
        };
        let sheet_path: String = format!("xl/{sheet_target}");
        let filename: &str = sheet_path.rsplit('/').next().unwrap_or(&sheet_path);
        let rels_path: String = format!("xl/worksheets/_rels/{filename}.rels");
        let rels_xml: String = read_zip_entry_string(&mut archive, &rels_path);
        if rels_xml.is_empty() {
            continue;
        }
        let mut sheet_styles: Vec<RangeStyle> = Vec::new();
        for target in parse_rels_by_type(&rels_xml, "table") {
            let table_path: String = resolve_relative_xl_path("xl/worksheets", &target);
            let table_xml: String = read_zip_entry_string(&mut archive, &table_path);
            if table_xml.is_empty() {
                continue;
            }
            if let Some(parsed) = parse_table_part_with(&table_xml, &palette, &custom) {
                sheet_styles.push(parsed);
            }
        }
        for target in parse_rels_by_type(&rels_xml, "pivotTable") {
            let pivot_path: String = resolve_relative_xl_path("xl/worksheets", &target);
            let pivot_xml: String = read_zip_entry_string(&mut archive, &pivot_path);
            sheet_styles.extend(pivot_styles::parse_pivot_part(
                &pivot_xml, &palette, &custom,
            ));
        }
        if !sheet_styles.is_empty() {
            styles.insert(sheet_name, sheet_styles);
        }
    }
    styles
}

#[cfg(test)]
#[path = "xlsx_tables_tests.rs"]
mod tests;
