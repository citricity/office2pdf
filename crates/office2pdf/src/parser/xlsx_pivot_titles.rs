//! Pivot tables that repeat their row labels at the top of every printed
//! page (`pivotTableDefinition/@itemPrintTitles`, Excel's "Repeat row labels
//! on each printed page").
//!
//! In outline or tabular form each row field has a column of its own, and a
//! row prints only the label of the deepest field it starts: the labels of
//! the items it belongs to stand on rows above it. When a page break falls
//! inside an item, Excel prints those outer labels again in the first row of
//! the next page, in the empty cells of their own columns. Windows Excel
//! exports of outline pivot tables show the labels of the item a page
//! continues on that page's first row, on every page-column.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::Event;

use super::cond_fmt_raw::{
    parse_relationships, parse_sheet_relationships, read_zip_text, worksheet_path,
};
use crate::parser::xml_util::{get_attr_str, resolve_relative_path};

/// The part of a pivot table whose row labels repeat: its data rows and its
/// row-label columns, 1-based and inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PivotLabelArea {
    pub(crate) first_row: u32,
    pub(crate) last_row: u32,
    pub(crate) first_col: u32,
    pub(crate) last_col: u32,
}

/// Every sheet's pivot tables that repeat their row labels, keyed by sheet
/// name.
pub(crate) type SheetPivotLabelAreas = HashMap<String, Vec<PivotLabelArea>>;

/// The repeating label area one `pivotTableDefinition` describes, or `None`
/// when it does not repeat its labels or has fewer than two label columns
/// (a single column has no outer label to repeat).
fn parse_pivot_label_area(xml: &str) -> Option<PivotLabelArea> {
    let mut reader = Reader::from_str(xml);
    let mut repeats: bool = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element)) => {
                match element.local_name().as_ref() {
                    b"pivotTableDefinition" => {
                        repeats = get_attr_str(&element, b"itemPrintTitles")
                            .is_some_and(|value| value == "1" || value == "true");
                        if !repeats {
                            return None;
                        }
                    }
                    b"location" if repeats => {
                        let reference: String = get_attr_str(&element, b"ref")?;
                        let first_data_row: u32 =
                            get_attr_str(&element, b"firstDataRow")?.parse().ok()?;
                        let first_data_col: u32 =
                            get_attr_str(&element, b"firstDataCol")?.parse().ok()?;
                        let (start, end) = reference.split_once(':')?;
                        let (start_col, start_row) = cell_reference(start)?;
                        let (end_col, end_row) = cell_reference(end)?;
                        if first_data_col < 2 {
                            return None;
                        }
                        // From the file: neither sum may overflow.
                        let first_row: u32 = start_row.checked_add(first_data_row)?;
                        let last_col: u32 =
                            start_col.saturating_add(first_data_col - 1).min(end_col);
                        return (first_row <= end_row && start_col < last_col).then_some(
                            PivotLabelArea {
                                first_row,
                                last_row: end_row,
                                first_col: start_col,
                                last_col,
                            },
                        );
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// A worksheet's last row and column; a reference past them is invalid.
const MAX_ROW: u32 = 1_048_576;
const MAX_COLUMN: u32 = 16_384;

/// `(column, row)`, 1-based, of an `A1`-style reference.
fn cell_reference(reference: &str) -> Option<(u32, u32)> {
    let reference: &str = reference.trim().trim_start_matches('$');
    let letters: usize = reference
        .chars()
        .take_while(|ch| ch.is_ascii_alphabetic())
        .count();
    if letters == 0 || letters > 3 {
        return None;
    }
    let column: u32 = reference[..letters].chars().fold(0, |column, ch| {
        column * 26 + (ch.to_ascii_uppercase() as u32 - 'A' as u32 + 1)
    });
    let row: u32 = reference[letters..].trim_start_matches('$').parse().ok()?;
    ((1..=MAX_ROW).contains(&row) && (1..=MAX_COLUMN).contains(&column)).then_some((column, row))
}

/// The repeating pivot label areas of every worksheet in an XLSX package.
pub(crate) fn extract_pivot_label_areas(data: &[u8]) -> SheetPivotLabelAreas {
    let mut result: SheetPivotLabelAreas = HashMap::new();
    let Ok(mut archive) = crate::parser::open_zip(data) else {
        return result;
    };
    if !archive
        .file_names()
        .flatten()
        .any(|name| name.contains("pivotTable"))
    {
        return result;
    }
    let Some(workbook_xml) = read_zip_text(&mut archive, "xl/workbook.xml") else {
        return result;
    };
    let Some(relationships_xml) = read_zip_text(&mut archive, "xl/_rels/workbook.xml.rels") else {
        return result;
    };
    let relationships = parse_relationships(&relationships_xml);
    for (sheet_name, relationship_id) in parse_sheet_relationships(&workbook_xml) {
        let Some(target) = relationships.get(&relationship_id) else {
            continue;
        };
        let sheet_path: String = worksheet_path(target);
        let (sheet_dir, sheet_file) = sheet_path.rsplit_once('/').unwrap_or(("", &sheet_path));
        let rels_path: String = format!("{sheet_dir}/_rels/{sheet_file}.rels");
        let Some(sheet_rels_xml) = read_zip_text(&mut archive, &rels_path) else {
            continue;
        };
        let areas: Vec<PivotLabelArea> =
            crate::parser::xml_util::parse_relationships(&sheet_rels_xml)
                .into_iter()
                .filter(|entry| {
                    entry
                        .rel_type
                        .as_deref()
                        .is_some_and(|kind| kind.ends_with("/pivotTable"))
                })
                .filter_map(|entry| {
                    let path: String = resolve_relative_path(sheet_dir, &entry.target);
                    read_zip_text(&mut archive, &path)
                })
                .filter_map(|xml| parse_pivot_label_area(&xml))
                .collect();
        if !areas.is_empty() {
            result.insert(sheet_name, areas);
        }
    }
    result
}

/// The labels to repeat, by 0-based table row: for each row that could start
/// a printed page, the 0-based table columns to fill and the table row whose
/// cell in that column holds the label.
pub(crate) type PageTopLabels = HashMap<usize, Vec<(usize, usize)>>;

/// The outer labels each row of `areas` continues, worked out from which of
/// the label cells hold text (`has_label(column, row)`, 1-based). A row whose
/// first label stands in column `k` belongs to the items labelled last in
/// every column left of `k`. Table row 0 is sheet row `row_start` and table
/// column 0 is sheet column `col_start`; rows and columns outside
/// `row_start..=row_end` and `col_start..=col_end` are left out.
pub(crate) fn page_top_labels(
    areas: &[PivotLabelArea],
    (row_start, row_end): (u32, u32),
    (col_start, col_end): (u32, u32),
    has_label: impl Fn(u32, u32) -> bool,
) -> PageTopLabels {
    let mut labels: PageTopLabels = HashMap::new();
    for area in areas {
        let width: usize = (area.last_col - area.first_col + 1) as usize;
        let mut last_label_row: Vec<Option<u32>> = vec![None; width];
        // Rows past the printed range carry no label anyone sees.
        for row in area.first_row..=area.last_row.min(row_end) {
            let Some(first) =
                (0..width).find(|offset| has_label(area.first_col + *offset as u32, row))
            else {
                continue;
            };
            if (row_start..=row_end).contains(&row) {
                let entries: Vec<(usize, usize)> = (0..first)
                    .filter_map(|offset| {
                        let column: u32 = area.first_col + offset as u32;
                        let source: u32 = last_label_row[offset]?;
                        ((col_start..=col_end).contains(&column)
                            && (row_start..=row_end).contains(&source))
                        .then(|| ((column - col_start) as usize, (source - row_start) as usize))
                    })
                    .collect();
                if !entries.is_empty() {
                    labels
                        .entry((row - row_start) as usize)
                        .or_default()
                        .extend(entries);
                }
            }
            // A new item at `first` closes every item nested deeper.
            for slot in last_label_row.iter_mut().skip(first + 1) {
                *slot = None;
            }
            for (offset, slot) in last_label_row.iter_mut().enumerate().skip(first) {
                if has_label(area.first_col + offset as u32, row) {
                    *slot = Some(row);
                }
            }
        }
    }
    labels
}

#[cfg(test)]
#[path = "xlsx_pivot_titles_tests.rs"]
mod tests;
