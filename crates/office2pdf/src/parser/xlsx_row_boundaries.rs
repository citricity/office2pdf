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
use super::xlsx_cells::parse_cell_ref;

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

/// What each worksheet's `<row>` tags say of their row styles, by name.
pub(crate) type SheetRowStyleTags = HashMap<String, RowStyleTags>;

/// What the `<row>` and `<c>` tags of one worksheet say of what counts as
/// something to print beside the ink.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct RowStyleTags {
    /// Rows whose `s` comes without the `customFormat` that applies it: the
    /// style is not the row's at all, whatever its `spans`.
    unapplied: HashSet<u32>,
    /// Rows whose `s` comes without `spans`, or is unapplied.
    unspanned: HashSet<u32>,
    /// The last column the `spans` of any row of a block of rows name, by
    /// block ([`row_block`]).
    block_span_ends: HashMap<u32, u32>,
    /// Rows whose own style is a [`FilledOrBordered`] one.
    formatted_rows: HashSet<u32>,
    /// The (column, row) of each cell with nothing in it but such a style.
    formatted_cells: HashSet<(u32, u32)>,
}

/// The cell formats, by index, that name a fill or a border other than the
/// stylesheet's first. Windows Excel prints out to a cell or row in one,
/// blank pages and all, even where the fill is no fill and the border has no
/// line, and whatever `applyFill` and `applyBorder` say.
type FilledOrBordered = HashSet<u32>;

fn parse_filled_or_bordered(styles_xml: &str) -> FilledOrBordered {
    let mut formats = FilledOrBordered::new();
    let mut reader = Reader::from_str(styles_xml);
    let mut in_cell_formats: bool = false;
    let mut index: u32 = 0;
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) if element.local_name().as_ref() == b"cellXfs" => {
                in_cell_formats = true;
            }
            Ok(Event::End(element)) if element.local_name().as_ref() == b"cellXfs" => break,
            Ok(Event::Start(element) | Event::Empty(element))
                if in_cell_formats && element.local_name().as_ref() == b"xf" =>
            {
                let names_one = |attribute: &[u8]| {
                    attr_value(&reader, &element, attribute)
                        .and_then(|id| id.parse::<u32>().ok())
                        .is_some_and(|id| id != 0)
                };
                if names_one(b"fillId") || names_one(b"borderId") {
                    formats.insert(index);
                }
                index = index.saturating_add(1);
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    formats
}

/// The block of 16 rows (1-16, 17-32, ...) a 1-based row is stored in. Excel
/// keeps one range of columns for the rows of a block together.
pub(crate) fn row_block(row: u32) -> u32 {
    row.saturating_sub(1) / 16
}

impl RowStyleTags {
    /// Whether the row's own style applies to it.
    pub(crate) fn applies_to(&self, row: u32) -> bool {
        !self.unapplied.contains(&row)
    }

    /// Whether the row applies its style and names the columns it spans.
    pub(crate) fn spans(&self, row: u32) -> bool {
        !self.unspanned.contains(&row)
    }

    /// Whether the row applies a style with a fill or border of its own.
    pub(crate) fn formats_row(&self, row: u32) -> bool {
        self.formatted_rows.contains(&row)
    }

    /// Whether the cell holds nothing but a style with a fill or border.
    pub(crate) fn formats_cell(&self, col: u32, row: u32) -> bool {
        self.formatted_cells.contains(&(col, row))
    }

    /// The last column any row of each block spans.
    pub(crate) fn block_span_ends(&self) -> &HashMap<u32, u32> {
        &self.block_span_ends
    }

    /// Read the tags of one worksheet. A `<row>` with no `r` is the one after
    /// the row before it.
    fn parse(xml: &str, formats: &FilledOrBordered) -> Self {
        let mut tags = Self::default();
        let mut last_row: u32 = 0;
        // The formatted cell just opened, until anything stands in it.
        let mut open_cell: Option<(u32, u32)> = None;
        let mut reader = Reader::from_str(xml);
        reader.config_mut().trim_text(true);
        let formatted_cell = |reader: &Reader<&[u8]>, element: &BytesStart<'_>| {
            if formats.is_empty() || element.local_name().as_ref() != b"c" {
                return None;
            }
            formats
                .get(&attr_value(reader, element, b"s")?.parse().ok()?)
                .and_then(|_| parse_cell_ref(&attr_value(reader, element, b"r")?))
        };
        loop {
            match reader.read_event() {
                Ok(Event::Empty(element)) if element.local_name().as_ref() == b"c" => {
                    tags.formatted_cells
                        .extend(formatted_cell(&reader, &element));
                }
                Ok(Event::End(element)) if element.local_name().as_ref() == b"c" => {
                    tags.formatted_cells.extend(open_cell.take());
                }
                Ok(Event::Start(element) | Event::Empty(element))
                    if element.local_name().as_ref() != b"row" =>
                {
                    open_cell = formatted_cell(&reader, &element);
                }
                Ok(Event::Start(element) | Event::Empty(element)) => {
                    last_row = attr_value(&reader, &element, b"r")
                        .and_then(|value| value.parse::<u32>().ok())
                        .unwrap_or(last_row.saturating_add(1));
                    let spans: Option<String> = attr_value(&reader, &element, b"spans");
                    let span_end: Option<u32> = spans
                        .iter()
                        .flat_map(|spans| spans.split_ascii_whitespace())
                        .filter_map(|span| span.split_once(':')?.1.parse::<u32>().ok())
                        .filter(|end| (1..=LAST_COLUMN).contains(end))
                        .max();
                    if let Some(end) = span_end {
                        let block_end = tags.block_span_ends.entry(row_block(last_row));
                        let block_end: &mut u32 = block_end.or_default();
                        *block_end = end.max(*block_end);
                    }
                    if let Some(style) = attr_value(&reader, &element, b"s") {
                        let is_applied: bool = attr_is_true(&reader, &element, b"customFormat");
                        if !is_applied {
                            tags.unapplied.insert(last_row);
                        } else if style.parse().is_ok_and(|style| formats.contains(&style)) {
                            tags.formatted_rows.insert(last_row);
                        }
                        if !is_applied || spans.is_none() {
                            tags.unspanned.insert(last_row);
                        }
                    }
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
        tags
    }
}

/// Excel's last column.
const LAST_COLUMN: u32 = 16_384;

/// Every worksheet's [`RowStyleTags`].
pub(crate) fn extract_row_style_tags(data: &[u8]) -> SheetRowStyleTags {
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
    let formats: FilledOrBordered = read_zip_text(&mut archive, "xl/styles.xml")
        .map(|xml| parse_filled_or_bordered(&xml))
        .unwrap_or_default();
    let mut result: SheetRowStyleTags = HashMap::new();
    for (sheet_name, relationship_id) in parse_sheet_relationships(&workbook_xml) {
        let Some(target) = relationships.get(&relationship_id) else {
            continue;
        };
        let Some(worksheet_xml) = read_zip_text(&mut archive, &worksheet_path(target)) else {
            continue;
        };
        let tags = RowStyleTags::parse(&worksheet_xml, &formats);
        if tags != RowStyleTags::default() {
            result.insert(sheet_name, tags);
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
        let tags = RowStyleTags::parse(
            r#"<worksheet><sheetData>
                <row r="3" s="1" customFormat="1" spans="1:5"/>
                <row r="4" s="1" spans="1:5"/>
                <row r="5" s="1" customFormat="1"/>
                <row r="6" s="1"/>
                <row spans="1:5"/>
                <row s="1" customFormat="1"/>
                <row s="1" customFormat="true" spans="1:5"/>
            </sheetData></worksheet>"#,
            &HashSet::new(),
        );

        assert_eq!(tags.unspanned, HashSet::from([4, 5, 6, 8]));
        assert_eq!(tags.unapplied, HashSet::from([4, 6]));
        assert_eq!(tags.block_span_ends, HashMap::from([(0, 5)]));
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
