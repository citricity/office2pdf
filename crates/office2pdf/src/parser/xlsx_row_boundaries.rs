//! Printed points reserved by worksheet row-boundary flags.
//!
//! The crates.io v2 release of umya-spreadsheet reads `thickBot` but drops
//! `thickTop`, so the two flags are read together from the raw worksheet XML.
//! This keeps the published crate on the same dependency API as its packaged
//! build while preserving both sides of Excel's printed-boundary rule
//! (issue #1228).

use crate::config::Layout;
use crate::parser::xml_util::OOXML_XML_VERSION;
use std::collections::{HashMap, HashSet};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::cond_fmt_raw::{
    parse_relationships, parse_sheet_relationships, read_zip_text, worksheet_path,
};

/// The boundaries reserved in each row's own track, by 1-indexed row number:
/// a printed point each on Excel for Mac's layout, a screen pixel each on
/// Excel for Windows's.
pub(crate) type RowBoundaryPoints = HashMap<u32, u8>;

/// Every sheet's row-boundary points, keyed by worksheet name.
pub(crate) type SheetRowBoundaryPoints = HashMap<String, RowBoundaryPoints>;

fn attr_value(reader: &Reader<&[u8]>, element: &BytesStart<'_>, name: &[u8]) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.local_name().as_ref() == name)
        .and_then(|attribute| {
            attribute
                .decoded_and_normalized_value(OOXML_XML_VERSION, reader.decoder())
                .ok()
                .map(|value| value.into_owned())
        })
}

fn attr_is_true(reader: &Reader<&[u8]>, element: &BytesStart<'_>, name: &[u8]) -> bool {
    attr_value(reader, element, name)
        .is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
}

/// Parse the extra printed points carried by one worksheet's `<row>` flags.
///
/// A non-custom row contributes one point to its own track for `thickTop` and
/// one point to the following row's track for `thickBot`. A custom row's
/// declared height already includes both boundaries, so its flags contribute
/// nothing further.
///
/// Excel for Windows reserves both in the flagged row itself: a 121-unit row
/// prints at 127 with either flag and at 133 with both, and the row after it
/// at 121 (issue #2735).
fn parse_worksheet_row_boundary_points(xml: &str, layout: Layout) -> RowBoundaryPoints {
    let mut points: RowBoundaryPoints = HashMap::new();
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    loop {
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element))
                if element.local_name().as_ref() == b"row" =>
            {
                let Some(row_idx) =
                    attr_value(&reader, &element, b"r").and_then(|value| value.parse::<u32>().ok())
                else {
                    continue;
                };
                if attr_is_true(&reader, &element, b"customHeight") {
                    continue;
                }
                if attr_is_true(&reader, &element, b"thickTop") {
                    *points.entry(row_idx).or_default() += 1;
                }
                let bottom_row_idx: Option<u32> = match layout {
                    Layout::Windows => Some(row_idx),
                    _ => row_idx.checked_add(1),
                };
                if attr_is_true(&reader, &element, b"thickBot")
                    && let Some(bottom_row_idx) = bottom_row_idx
                {
                    *points.entry(bottom_row_idx).or_default() += 1;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    points
}

/// Extract every worksheet's row-boundary points from an XLSX package.
pub(crate) fn extract_row_boundary_points(data: &[u8], layout: Layout) -> SheetRowBoundaryPoints {
    let Ok(mut archive) = crate::parser::open_zip(data) else {
        return HashMap::new();
    };
    let Some(workbook_xml) = read_zip_text(&mut archive, "xl/workbook.xml") else {
        return HashMap::new();
    };
    let Some(relationships_xml) = read_zip_text(&mut archive, "xl/_rels/workbook.xml.rels") else {
        return HashMap::new();
    };
    let relationships = parse_relationships(&relationships_xml);

    let mut result: SheetRowBoundaryPoints = HashMap::new();
    for (sheet_name, relationship_id) in parse_sheet_relationships(&workbook_xml) {
        let Some(target) = relationships.get(&relationship_id) else {
            continue;
        };
        let Some(worksheet_xml) = read_zip_text(&mut archive, &worksheet_path(target)) else {
            continue;
        };
        let points = parse_worksheet_row_boundary_points(&worksheet_xml, layout);
        if !points.is_empty() {
            result.insert(sheet_name, points);
        }
    }
    result
}

/// 1-indexed rows, by worksheet name, whose `s` adds no printed row: it
/// comes without `spans`, or without the `customFormat` that applies it.
pub(crate) type SheetUnspannedStyleRows = HashMap<String, HashSet<u32>>;

/// The rows of one worksheet whose row style does not extend the print.
///
/// Windows Excel prints a filled row style's row only when the `<row>`
/// declares the columns its cells span: a self-closing `<row s="2"
/// customFormat="1"/>` with a solid fill past the last inked cell adds no
/// printed row, while the same row with `spans="1:5"` extends the printed
/// rows to it. Without `customFormat` the style is not the row's at all, and
/// `spans` changes nothing. A `<row>` with no `r` is the one after the row
/// before it. (All from Windows Excel exports of synthetic workbooks.)
fn parse_worksheet_unspanned_style_rows(xml: &str) -> HashSet<u32> {
    let mut rows: HashSet<u32> = HashSet::new();
    let mut last_row: u32 = 0;
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    loop {
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element))
                if element.local_name().as_ref() == b"row" =>
            {
                last_row = attr_value(&reader, &element, b"r")
                    .and_then(|value| value.parse::<u32>().ok())
                    .unwrap_or(last_row.saturating_add(1));
                let extends: bool = attr_is_true(&reader, &element, b"customFormat")
                    && attr_value(&reader, &element, b"spans").is_some();
                if attr_value(&reader, &element, b"s").is_some() && !extends {
                    rows.insert(last_row);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    rows
}

/// Every worksheet's rows with a row style but no `spans`
/// ([`parse_worksheet_unspanned_style_rows`]).
pub(crate) fn extract_unspanned_style_rows(data: &[u8]) -> SheetUnspannedStyleRows {
    let Ok(mut archive) = crate::parser::open_zip(data) else {
        return HashMap::new();
    };
    let Some(workbook_xml) = read_zip_text(&mut archive, "xl/workbook.xml") else {
        return HashMap::new();
    };
    let Some(relationships_xml) = read_zip_text(&mut archive, "xl/_rels/workbook.xml.rels") else {
        return HashMap::new();
    };
    let relationships = parse_relationships(&relationships_xml);
    let mut result: SheetUnspannedStyleRows = HashMap::new();
    for (sheet_name, relationship_id) in parse_sheet_relationships(&workbook_xml) {
        let Some(target) = relationships.get(&relationship_id) else {
            continue;
        };
        let Some(worksheet_xml) = read_zip_text(&mut archive, &worksheet_path(target)) else {
            continue;
        };
        let rows = parse_worksheet_unspanned_style_rows(&worksheet_xml);
        if !rows.is_empty() {
            result.insert(sheet_name, rows);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_flags_reserve_current_top_and_previous_bottom() {
        let points = |layout: Layout| {
            parse_worksheet_row_boundary_points(
                r#"<worksheet><sheetData>
                <row r="1" thickTop="1" thickBot="1"/>
                <row r="2" thickTop="true"/>
                <row r="3"/>
            </sheetData></worksheet>"#,
                layout,
            )
        };

        assert_eq!(points(Layout::Mac), HashMap::from([(1, 1), (2, 2)]));
        assert_eq!(points(Layout::Windows), HashMap::from([(1, 2), (2, 1)]));
    }

    /// Probed on Windows Excel: only a row that applies its style and declares
    /// its `spans` extends the print, whether or not the rows are numbered.
    #[test]
    fn only_an_applied_and_spanned_row_style_extends_the_print() {
        let rows = parse_worksheet_unspanned_style_rows(
            r#"<worksheet><sheetData>
                <row r="3" s="1" customFormat="1" spans="1:5"/>
                <row r="4" s="1" spans="1:5"/>
                <row r="5" s="1" customFormat="1"/>
                <row r="6" s="1"/>
                <row spans="1:5"/>
                <row s="1" customFormat="1"/>
                <row s="1" customFormat="true" spans="1:5"/>
            </sheetData></worksheet>"#,
        );

        assert_eq!(rows, HashSet::from([4, 5, 6, 8]));
    }

    #[test]
    fn custom_height_flags_add_no_second_reservation() {
        let points = parse_worksheet_row_boundary_points(
            r#"<worksheet><sheetData>
                <row r="1" customHeight="1" thickTop="1" thickBot="1"/>
                <row r="2" customHeight="true" thickTop="true"/>
            </sheetData></worksheet>"#,
            Layout::Mac,
        );

        assert!(points.is_empty());
    }
}
