//! The print areas of each worksheet, and the title rows and columns they
//! repeat.
//!
//! `_xlnm.Print_Area` may name several ranges. Windows Excel prints them in
//! the order stated, each from a new page, at one fit-to-page scale: the
//! smallest any of them needs. The sheet's titles print above and to the left
//! of every area that starts past them.

use std::collections::HashMap;
use std::rc::Rc;

use quick_xml::Reader;
use quick_xml::events::Event;

use super::cond_fmt_raw::attr_value;
use super::xlsx_cells::{
    CellRange, PrintTitles, SheetContext, build_rows_for_range, parse_cell_ref,
    parse_column_letters,
};
use crate::ir::TableRow;

const LAST_COLUMN: u32 = 16_384;
const LAST_ROW: u32 = 1_048_576;
/// The most areas a definition can name: Excel's 8,192 characters, at the
/// three of `A1,` for each. Every area prints again whatever it covers, so a
/// made-up file must not name them without end.
const MAX_AREAS: usize = 8_192 / 3;

/// One range of a print area. Whole columns (`$A:$C`) leave the rows open
/// and whole rows the columns: they print as far as the sheet is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PrintArea {
    pub(super) columns: Option<(u32, u32)>,
    pub(super) rows: Option<(u32, u32)>,
}

impl PrintArea {
    fn parse(part: &str) -> Option<Self> {
        let range: String = part.rsplit('!').next()?.trim().replace('$', "");
        let (start, end) = range.split_once(':').unwrap_or((&range, &range));
        let ordered = |one: u32, other: u32, last: u32| {
            (one > 0 && other > 0).then(|| (one.min(other).min(last), one.max(other).min(last)))
        };
        let area = if let (Some((col, row)), Some((end_col, end_row))) =
            (parse_cell_ref(start), parse_cell_ref(end))
        {
            Self {
                columns: Some(ordered(col, end_col, LAST_COLUMN)?),
                rows: Some(ordered(row, end_row, LAST_ROW)?),
            }
        } else if let (Some(col), Some(end_col)) =
            (parse_column_letters(start), parse_column_letters(end))
        {
            Self {
                columns: Some(ordered(col, end_col, LAST_COLUMN)?),
                rows: None,
            }
        } else {
            Self {
                columns: None,
                rows: Some(ordered(start.parse().ok()?, end.parse().ok()?, LAST_ROW)?),
            }
        };
        Some(area)
    }

    /// Whether the used range decides how far the area prints.
    pub(super) fn is_open(&self) -> bool {
        self.columns.is_none() || self.rows.is_none()
    }

    /// The cells the area prints on a sheet used to `(column, row)`.
    pub(super) fn within(&self, used_end: (u32, u32)) -> CellRange {
        let (start_col, end_col) = self.columns.unwrap_or((1, used_end.0.max(1)));
        let (start_row, end_row) = self.rows.unwrap_or((1, used_end.1.max(1)));
        CellRange {
            start_col,
            start_row,
            end_col,
            end_row,
        }
    }
}

/// The ranges of a `Print_Area` definition, in order, without those that no
/// longer name cells (`#REF!`). A comma inside a quoted sheet name separates
/// nothing.
pub(super) fn parse_print_areas(definition: &str) -> Vec<PrintArea> {
    let mut quoted = false;
    definition
        .split(|character: char| {
            quoted ^= character == '\'';
            character == ',' && !quoted
        })
        .filter_map(PrintArea::parse)
        .take(MAX_AREAS)
        .collect()
}

/// Each sheet's `Print_Area` as the workbook part writes it, by sheet name.
/// umya drops the cell ranges of a definition that also names whole columns
/// or rows.
fn stated_print_areas(data: &[u8]) -> HashMap<String, String> {
    let workbook: Option<String> = crate::parser::open_zip(data).ok().and_then(|mut archive| {
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut archive.by_name("xl/workbook.xml").ok()?, &mut xml)
            .ok()?;
        Some(xml)
    });
    workbook.map_or_else(HashMap::new, |xml| print_areas_in_workbook(&xml))
}

fn print_areas_in_workbook(xml: &str) -> HashMap<String, String> {
    let mut reader = Reader::from_str(xml);
    let mut sheets: Vec<String> = Vec::new();
    let mut areas: HashMap<String, String> = HashMap::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element))
                if element.local_name().as_ref() == b"sheet" =>
            {
                sheets.push(attr_value(&reader, &element, b"name").unwrap_or_default());
            }
            Ok(Event::Start(element)) if element.local_name().as_ref() == b"definedName" => {
                let is_print_area: bool = attr_value(&reader, &element, b"name")
                    .is_some_and(|name| name == "_xlnm.Print_Area");
                let sheet: Option<&String> = attr_value(&reader, &element, b"localSheetId")
                    .and_then(|index| index.parse::<usize>().ok())
                    .and_then(|index| sheets.get(index));
                if let (true, Some(sheet)) = (is_print_area, sheet)
                    && let Ok(raw) = reader.read_text(element.name())
                    && let Ok(raw) = raw.decode()
                    && let Ok(definition) = quick_xml::escape::unescape(&raw)
                {
                    areas.insert(sheet.clone(), definition.into_owned());
                }
            }
            Ok(Event::Eof) | Err(_) => return areas,
            _ => {}
        }
    }
}

/// One thing a worksheet prints: one of its print areas, or the whole sheet
/// when it has none.
pub(super) struct PrintJob<'a> {
    pub(super) sheet: &'a umya_spreadsheet::Worksheet,
    /// Every print area of the sheet, in order.
    pub(super) areas: Rc<[PrintArea]>,
    index: usize,
}

impl PrintJob<'_> {
    pub(super) fn area(&self) -> Option<PrintArea> {
        self.areas.get(self.index).copied()
    }

    pub(super) fn is_first(&self) -> bool {
        self.index == 0
    }

    pub(super) fn is_last(&self) -> bool {
        self.index + 1 >= self.areas.len()
    }

    /// The sheet's drawings in `by_sheet`, which each of its jobs needs.
    pub(super) fn drawings_of<T: Clone>(&self, by_sheet: &mut HashMap<String, Vec<T>>) -> Vec<T> {
        let name: &str = self.sheet.get_name();
        if self.is_last() {
            by_sheet.remove(name)
        } else {
            by_sheet.get(name).cloned()
        }
        .unwrap_or_default()
    }
}

/// What the workbook prints, sheet by sheet.
pub(super) fn print_jobs<'a>(
    book: &'a umya_spreadsheet::Spreadsheet,
    data: &[u8],
) -> Vec<PrintJob<'a>> {
    let stated: HashMap<String, String> = stated_print_areas(data);
    book.get_sheet_collection()
        .iter()
        .flat_map(|sheet| {
            let areas: Rc<[PrintArea]> = stated
                .get(sheet.get_name())
                .cloned()
                .or_else(|| {
                    sheet
                        .get_defined_names()
                        .iter()
                        .find(|name| name.get_name() == "_xlnm.Print_Area")
                        .map(|name| name.get_address())
                })
                .map(|definition| parse_print_areas(&definition))
                .unwrap_or_default()
                .into();
            (0..areas.len().max(1)).map(move |index| PrintJob {
                sheet,
                areas: Rc::clone(&areas),
                index,
            })
        })
        .collect()
}

/// The sheet's print titles as one printed range repeats them.
pub(super) struct AreaTitles {
    /// Whether the sheet states any, on whichever side of the range.
    pub(super) are_stated: bool,
    /// The title rows every page after the first repeats.
    pub(super) rows: Option<(u32, u32)>,
    /// Those of them above the range, which its first page prints too.
    pub(super) rows_above: Option<(u32, u32)>,
    /// The title columns left of the range, and their widths.
    columns: Option<(u32, u32)>,
    column_widths: Vec<f64>,
}

impl AreaTitles {
    pub(super) fn of(ctx: &SheetContext, titles: PrintTitles, printed_rows: (u32, u32)) -> Self {
        let (row_start, row_end) = printed_rows;
        let before = |(start, end): (u32, u32), first: u32| {
            (start < first).then(|| (start, end.min(first - 1)))
        };
        let columns: Option<(u32, u32)> =
            titles.cols.and_then(|titles| before(titles, ctx.col_start));
        Self {
            are_stated: titles.rows.is_some() || titles.cols.is_some(),
            rows: titles
                .rows
                .filter(|(start, _)| *start <= row_end)
                .map(|(start, end)| (start, end.min(row_end))),
            rows_above: titles.rows.and_then(|titles| before(titles, row_start)),
            columns,
            column_widths: columns.map_or_else(Vec::new, |(start, end)| {
                (start..=end).map(|col| ctx.column_width_pt(col)).collect()
            }),
        }
    }

    /// How many title columns stand before the range's own.
    pub(super) fn column_count(&self) -> usize {
        self.column_widths.len()
    }

    /// How far right and down the titles move what the range itself prints.
    pub(super) fn lead_pt(
        &self,
        sheet: &umya_spreadsheet::Worksheet,
        ctx: &SheetContext,
    ) -> (f64, f64) {
        let rows_pt: f64 = self.rows_above.map_or(0.0, |(start, end)| {
            (start..=end).map(|row| ctx.drawn_row_pt(sheet, row)).sum()
        });
        (self.column_widths.iter().sum(), rows_pt)
    }

    /// The grid tracks of the title rows above the range, whatever height
    /// wrapped text gives them.
    pub(super) fn rows_above_track_pt(
        &self,
        sheet: &umya_spreadsheet::Worksheet,
        ctx: &SheetContext,
    ) -> f64 {
        self.rows_above.map_or(0.0, |(start, end)| {
            (start..=end)
                .map(|row| ctx.printed_row_track_pt(sheet, row, false))
                .sum()
        })
    }

    /// The widths of all printed columns, the titles' first.
    pub(super) fn printed_column_widths(&self, ctx: &SheetContext) -> Vec<f64> {
        [&self.column_widths[..], &ctx.column_widths[..]].concat()
    }

    /// The worksheet column of the printed column `index`.
    pub(super) fn sheet_column(&self, ctx: &SheetContext, index: usize) -> u32 {
        match self.columns {
            Some((start, _)) if index < self.column_count() => start + index as u32,
            _ => ctx.col_start + (index - self.column_count()) as u32,
        }
    }

    /// Rows `row_start` to `row_end` of the range, behind the title columns.
    pub(super) fn build_rows(
        &self,
        sheet: &umya_spreadsheet::Worksheet,
        ctx: &mut SheetContext,
        row_start: u32,
        row_end: u32,
    ) -> Vec<TableRow> {
        let mut rows: Vec<TableRow> = build_rows_for_range(sheet, ctx, row_start, row_end);
        let Some(columns) = self.columns else {
            return rows;
        };
        let titles: Vec<TableRow> = ctx.with_columns(columns, |ctx| {
            build_rows_for_range(sheet, ctx, row_start, row_end)
        });
        for (row, title) in rows.iter_mut().zip(titles) {
            // Excel gives a row one height across the sheet.
            row.minimum_height = match (row.minimum_height, title.minimum_height) {
                (Some(own), Some(other)) => Some(own.max(other)),
                (own, _) => own,
            };
            row.cells.splice(0..0, title.cells);
        }
        rows
    }
}

#[cfg(test)]
#[path = "xlsx_print_areas_tests.rs"]
mod tests;
