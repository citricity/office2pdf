//! The paint a pivot table's style lays over it (`xl/pivotTables/*.xml`).
//!
//! `<pivotTableStyleInfo>` names a built-in or custom style, and Excel paints
//! it over the cells when it prints; none of it is in the cell records. Which
//! element covers a row or a column follows from the pivot table's layout:
//! `<rowItems>` and `<colItems>` say of each body row and data column whether
//! it is an item, a subtotal or a grand total, and at which field's depth.
//! A pivot table that names no style prints none, whatever the workbook's
//! `defaultPivotStyle` is.

use std::collections::{HashMap, HashSet};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::custom_styles::{CustomTableStyles, ElementFormats};
use super::range_style::{Block, RangeStyle, Span, StyledArea};
use super::{StylePalette, is_true, named_style, parse_range};
use crate::parser::xml_util::get_attr_str;

/// The elements of a pivot table style, in the order Excel lays them: each
/// later one wins over the ones before it.
const ELEMENT_ORDER: [&str; 24] = [
    "wholeTable",
    "pageFieldLabels",
    "pageFieldValues",
    "firstColumnStripe",
    "secondColumnStripe",
    "firstRowStripe",
    "secondRowStripe",
    "firstColumn",
    "headerRow",
    "firstHeaderCell",
    "firstSubtotalColumn",
    "secondSubtotalColumn",
    "thirdSubtotalColumn",
    "firstSubtotalRow",
    "secondSubtotalRow",
    "thirdSubtotalRow",
    "blankRow",
    "firstColumnSubheading",
    "secondColumnSubheading",
    "thirdColumnSubheading",
    "firstRowSubheading",
    "secondRowSubheading",
    "thirdRowSubheading",
    "lastColumn",
];
const GRAND_TOTAL_ROW: &str = "totalRow";

const SUBTOTAL_COLUMNS: [&str; 3] = [
    "firstSubtotalColumn",
    "secondSubtotalColumn",
    "thirdSubtotalColumn",
];
const SUBTOTAL_ROWS: [&str; 3] = ["firstSubtotalRow", "secondSubtotalRow", "thirdSubtotalRow"];
const COLUMN_SUBHEADINGS: [&str; 3] = [
    "firstColumnSubheading",
    "secondColumnSubheading",
    "thirdColumnSubheading",
];
const ROW_SUBHEADINGS: [&str; 3] = [
    "firstRowSubheading",
    "secondRowSubheading",
    "thirdRowSubheading",
];

/// The element of a field at `depth`: past the first, the second and third
/// elements alternate. Windows Excel colours the labels of an eight-field
/// `PivotStyleLight2` pivot table so.
fn element_at_depth(elements: [&'static str; 3], depth: usize) -> &'static str {
    match depth {
        0 => elements[0],
        depth if depth % 2 == 1 => elements[1],
        _ => elements[2],
    }
}

/// How many nested fields a style's headings follow. Every row holds an area
/// for each field it is nested in, so the depth a file states must not set
/// their number; no pivot table people read nests this deep.
const MAX_STYLED_DEPTH: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemKind {
    Data,
    Subtotal,
    Grand,
    Blank,
}

/// One `<i>` of `<rowItems>` or `<colItems>`: a body row or a data column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LineItem {
    kind: ItemKind,
    /// How many outer fields repeat the line before (`r`).
    repeated: usize,
    /// How many fields the line names itself (`<x>`).
    named: usize,
}

impl LineItem {
    fn read(element: &BytesStart<'_>) -> Self {
        let kind = match get_attr_str(element, b"t").as_deref() {
            None | Some("data") => ItemKind::Data,
            Some("grand") => ItemKind::Grand,
            Some("blank") => ItemKind::Blank,
            Some(_) => ItemKind::Subtotal,
        };
        Self {
            kind,
            repeated: get_attr_str(element, b"r")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(0)
                .min(MAX_STYLED_DEPTH),
            named: 0,
        }
    }

    /// The depth of the deepest field the line names.
    fn depth(&self) -> usize {
        (self.repeated + self.named).saturating_sub(1)
    }

    /// Whether the line belongs to the item of the field at `depth` that a
    /// line before it named.
    fn nests_in(&self, depth: usize) -> bool {
        match self.kind {
            ItemKind::Data => self.repeated > depth,
            ItemKind::Subtotal => self.depth() > depth,
            ItemKind::Grand | ItemKind::Blank => false,
        }
    }
}

/// Whether a row field shares its column with the field nested in it
/// (compact form) or not (outline and tabular form).
#[derive(Debug, Clone, Copy)]
struct FieldLayout {
    compact: bool,
}

/// The index that stands for the data fields in a list of fields.
const DATA_FIELDS: i64 = -2;

/// What a `pivotTableDefinition` says of its layout and its style.
#[derive(Debug, Default)]
struct PivotTable {
    range: Option<(u32, u32, u32, u32)>,
    first_header_row: u32,
    first_data_row: u32,
    first_data_col: u32,
    page_rows: u32,
    page_cols: u32,
    page_fields: u32,
    page_over_then_down: bool,
    fields: Vec<FieldLayout>,
    /// The row fields, outermost first; `-2` stands for the data fields.
    row_fields: Vec<i64>,
    /// The column fields, likewise.
    column_fields: Vec<i64>,
    /// `showDrill="0"` leaves the expand buttons out.
    buttons: bool,
    row_items: Vec<LineItem>,
    column_items: Vec<LineItem>,
    style_name: Option<String>,
    row_headers: bool,
    column_headers: bool,
    row_stripes: bool,
    column_stripes: bool,
    last_column: bool,
}

fn number(element: &BytesStart<'_>, name: &[u8]) -> u32 {
    get_attr_str(element, name)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

impl PivotTable {
    fn parse(xml: &str) -> Self {
        let mut pivot = Self::default();
        let mut reader = Reader::from_str(xml);
        // The list the elements being read belong to.
        let mut list: Vec<u8> = Vec::new();
        loop {
            let element = match reader.read_event() {
                Ok(Event::Start(element) | Event::Empty(element)) => element,
                Ok(Event::End(element)) if element.local_name().as_ref() == list => {
                    list.clear();
                    continue;
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => continue,
            };
            let flag = |name: &[u8]| is_true(get_attr_str(&element, name).as_deref());
            let flag_unless_off = |name: &[u8]| {
                get_attr_str(&element, name).is_none_or(|value| is_true(Some(&value)))
            };
            match element.local_name().as_ref() {
                b"pivotTableDefinition" => {
                    pivot.page_over_then_down = flag(b"pageOverThenDown");
                    pivot.buttons = flag_unless_off(b"showDrill");
                }
                b"location" => {
                    pivot.range = get_attr_str(&element, b"ref")
                        .as_deref()
                        .and_then(parse_range);
                    pivot.first_header_row = number(&element, b"firstHeaderRow");
                    pivot.first_data_row = number(&element, b"firstDataRow");
                    pivot.first_data_col = number(&element, b"firstDataCol");
                    pivot.page_rows = number(&element, b"rowPageCount");
                    pivot.page_cols = number(&element, b"colPageCount");
                }
                b"pivotField" => pivot.fields.push(FieldLayout {
                    compact: flag_unless_off(b"compact") && flag_unless_off(b"outline"),
                }),
                b"pageField" => pivot.page_fields += 1,
                name @ (b"rowFields" | b"colFields" | b"rowItems" | b"colItems") => {
                    list = name.to_vec();
                }
                b"field" => {
                    let fields = match list.as_slice() {
                        b"rowFields" => &mut pivot.row_fields,
                        b"colFields" => &mut pivot.column_fields,
                        _ => continue,
                    };
                    fields.push(
                        get_attr_str(&element, b"x")
                            .and_then(|value| value.parse().ok())
                            .unwrap_or(DATA_FIELDS),
                    );
                }
                b"i" if list == b"rowItems" => pivot.row_items.push(LineItem::read(&element)),
                b"i" if list == b"colItems" => pivot.column_items.push(LineItem::read(&element)),
                b"x" => {
                    let items = match list.as_slice() {
                        b"rowItems" => &mut pivot.row_items,
                        b"colItems" => &mut pivot.column_items,
                        _ => continue,
                    };
                    if let Some(item) = items.last_mut() {
                        item.named += 1;
                    }
                }
                b"pivotTableStyleInfo" => {
                    pivot.style_name = get_attr_str(&element, b"name");
                    pivot.row_headers = flag(b"showRowHeaders");
                    pivot.column_headers = flag(b"showColHeaders");
                    pivot.row_stripes = flag(b"showRowStripes");
                    pivot.column_stripes = flag(b"showColStripes");
                    pivot.last_column = flag(b"showLastColumn");
                }
                _ => {}
            }
        }
        pivot
    }

    /// The column, from the table's first, that holds the labels of the row
    /// field at `depth`.
    fn label_column(&self, depth: usize) -> u32 {
        self.row_fields
            .iter()
            .take(depth)
            .filter(|field| {
                !usize::try_from(**field)
                    .ok()
                    .and_then(|field| self.fields.get(field))
                    .is_some_and(|field| field.compact)
            })
            .count() as u32
    }

    /// The row, from the table's first, that holds the labels of the column
    /// field at `depth`.
    fn heading_row(&self, depth: usize) -> u32 {
        self.first_header_row.saturating_add(depth as u32)
    }

    /// The label cells Excel leaves room for an expand button in: those of a
    /// field with another nested in it, and, where the innermost row field
    /// shares its column with an outer one, its labels too. Measured on a
    /// Windows Excel export of compact, outline and tabular tables; the
    /// button itself does not print.
    fn button_cells(&self) -> HashSet<(u32, u32)> {
        let mut cells: HashSet<(u32, u32)> = HashSet::new();
        let Some((first_col, first_row, last_col, last_row)) = self.range.filter(|_| self.buttons)
        else {
            return cells;
        };
        let innermost: usize = self.row_fields.len().saturating_sub(1);
        let has_button = |depth: usize| {
            depth < innermost
                || (innermost > 0
                    && self.label_column(innermost) == self.label_column(innermost - 1))
        };
        let rows = first_row.saturating_add(self.first_data_row)..=last_row;
        for (item, row) in self.row_items.iter().zip(rows) {
            if item.kind != ItemKind::Data {
                continue;
            }
            for depth in (item.repeated..=item.depth()).filter(|depth| has_button(*depth)) {
                cells.insert((first_col.saturating_add(self.label_column(depth)), row));
            }
        }
        let innermost: usize = self.column_fields.len().saturating_sub(1);
        let cols = first_col.saturating_add(self.first_data_col)..=last_col;
        for (item, col) in self.column_items.iter().zip(cols) {
            if item.kind != ItemKind::Data {
                continue;
            }
            for depth in item.repeated..=item.depth() {
                if depth < innermost && self.column_fields[depth] != DATA_FIELDS {
                    cells.insert((col, first_row.saturating_add(self.heading_row(depth))));
                }
            }
        }
        cells
    }

    /// The page (report filter) fields' label cells and value cells: one
    /// block of each per page-field column. They stand above the table with
    /// one row between, each column of them one column apart.
    fn page_blocks(&self, table: Block) -> Vec<(Block, Block)> {
        let (rows, cols) = (self.page_rows, self.page_cols.max(1));
        let Some(first_row) = table
            .first_row
            .checked_sub(rows.saturating_add(1))
            .filter(|row| *row > 0 && rows > 0)
        else {
            return Vec::new();
        };
        let fields: u32 = self.page_fields.max(1);
        // A column past the last field holds none, whatever count is stated.
        (0..cols.min(fields))
            .filter_map(|col| {
                let filled: u32 = if self.page_over_then_down {
                    fields.saturating_sub(col).div_ceil(cols)
                } else {
                    fields.saturating_sub(col.saturating_mul(rows)).min(rows)
                };
                let label_col: u32 = table.first_col.checked_add(col.checked_mul(3)?)?;
                let cells = |column: u32| Block {
                    first_col: column,
                    last_col: column,
                    first_row,
                    last_row: first_row + filled.max(1) - 1,
                };
                (filled > 0).then(|| (cells(label_col), cells(label_col + 1)))
            })
            .collect()
    }
}

/// The areas of one pivot table's style, as they are collected.
struct AreaList<'a> {
    style: &'a ElementFormats,
    areas: Vec<StyledArea>,
    row_areas: HashMap<u32, Vec<StyledArea>>,
}

impl AreaList<'_> {
    fn area(&self, element: &str, cols: Span, rows: Span) -> Option<StyledArea> {
        let rank: usize = ELEMENT_ORDER
            .iter()
            .position(|name| *name == element)
            .unwrap_or(ELEMENT_ORDER.len());
        Some(StyledArea {
            cols,
            rows,
            rank: rank as u8,
            format: self.style.get(element)?,
        })
    }

    fn push(&mut self, element: &str, cols: Span, rows: Span) {
        self.areas.extend(self.area(element, cols, rows));
    }

    fn push_row(&mut self, element: &str, cols: Span, row: u32) {
        if let Some(area) = self.area(element, cols, Span::all(row, row)) {
            self.row_areas.entry(row).or_default().push(area);
        }
    }
}

/// Read how a pivot table part prints: its style's paint, where it names a
/// style the workbook or Excel defines, and its labels' expand buttons.
/// `None` where it has neither.
pub(super) fn parse_pivot_part(
    xml: &str,
    palette: &StylePalette,
    custom: &CustomTableStyles,
) -> Option<RangeStyle> {
    let pivot = PivotTable::parse(xml);
    RangeStyle::with_buttons(paint(&pivot, palette, custom), pivot.button_cells())
}

fn paint(
    pivot: &PivotTable,
    palette: &StylePalette,
    custom: &CustomTableStyles,
) -> Option<RangeStyle> {
    let style: ElementFormats = named_style(pivot.style_name.as_deref()?, palette, custom)?;
    let (first_col, first_row, last_col, last_row) = pivot.range?;
    let table = Block {
        first_col,
        last_col,
        first_row,
        last_row,
    };
    let mut list = AreaList {
        style: &style,
        areas: Vec::new(),
        row_areas: HashMap::new(),
    };
    let mut blocks: Vec<Block> = vec![table];
    for (labels, values) in pivot.page_blocks(table) {
        let block = Block {
            last_col: values.last_col,
            ..labels
        };
        for (element, cells) in [
            ("wholeTable", block),
            ("pageFieldLabels", labels),
            ("pageFieldValues", values),
        ] {
            list.push(
                element,
                Span::all(cells.first_col, cells.last_col),
                Span::all(cells.first_row, cells.last_row),
            );
        }
        blocks.push(block);
    }

    let first_data_row: u32 = first_row.saturating_add(pivot.first_data_row);
    let first_data_col: u32 = first_col.saturating_add(pivot.first_data_col);
    let all_cols = Span::all(first_col, last_col);
    let all_rows = Span::all(first_row, last_row);
    let body_rows = Span::all(first_data_row, last_row);
    let header_rows = Span::all(first_row, first_data_row.saturating_sub(1));
    // The header row that holds the labels of the column field at `depth`.
    let label_row = |depth: usize| first_row.saturating_add(pivot.heading_row(depth));
    list.push("wholeTable", all_cols, all_rows);

    let grand_rows: u32 = pivot
        .row_items
        .iter()
        .rev()
        .take_while(|item| item.kind == ItemKind::Grand)
        .count() as u32;
    let stripes = |first: u32, last: u32, second: bool, kind: [&str; 2]| {
        let sizes: [u32; 2] = kind.map(|element| style.stripe_size(element));
        Span::stripe(
            first,
            last,
            sizes[0].saturating_add(sizes[1]),
            if second { sizes[0] } else { 0 },
            sizes[usize::from(second)],
        )
    };
    if pivot.column_stripes {
        let kind = ["firstColumnStripe", "secondColumnStripe"];
        for (second, element) in [false, true].into_iter().zip(kind) {
            list.push(
                element,
                stripes(first_data_col, last_col, second, kind),
                body_rows,
            );
        }
    }
    if pivot.row_stripes {
        let kind = ["firstRowStripe", "secondRowStripe"];
        for (second, element) in [false, true].into_iter().zip(kind) {
            let last: u32 = last_row.saturating_sub(grand_rows);
            list.push(
                element,
                all_cols,
                stripes(first_data_row, last, second, kind),
            );
        }
    }
    if pivot.row_headers && pivot.first_data_col > 0 {
        list.push(
            "firstColumn",
            Span::all(first_col, first_data_col - 1),
            all_rows,
        );
    }
    if pivot.column_headers {
        list.push("headerRow", all_cols, header_rows);
        if pivot.row_headers {
            list.push(
                "firstHeaderCell",
                Span::all(first_col, first_col),
                Span::all(first_row, first_row),
            );
        }
        // A column field's labels stand in one row, over the columns of its
        // items and subtotals, not over an outer field's.
        for depth in 0..pivot.column_fields.len().min(MAX_STYLED_DEPTH) {
            let row: u32 = label_row(depth);
            if row >= first_data_row {
                break;
            }
            for (item, col) in pivot.column_items.iter().zip(first_data_col..=last_col) {
                if item.kind != ItemKind::Grand && item.depth() >= depth {
                    list.push_row(
                        element_at_depth(COLUMN_SUBHEADINGS, depth),
                        Span::all(col, col),
                        row,
                    );
                }
            }
        }
    }
    for (item, col) in pivot.column_items.iter().zip(first_data_col..=last_col) {
        let col = Span::all(col, col);
        match item.kind {
            // From its own heading down.
            ItemKind::Subtotal => {
                let first: u32 = label_row(item.depth()).min(first_data_row);
                list.push(
                    element_at_depth(SUBTOTAL_COLUMNS, item.depth()),
                    col,
                    Span::all(first, last_row),
                );
            }
            ItemKind::Grand if pivot.last_column => list.push("lastColumn", col, all_rows),
            _ => {}
        }
    }

    let innermost: usize = (pivot.row_fields.len().saturating_sub(1)).min(MAX_STYLED_DEPTH);
    for ((index, item), row) in (pivot.row_items.iter().enumerate()).zip(first_data_row..=last_row)
    {
        let from_label = |depth: usize| {
            Span::all(
                first_col
                    .saturating_add(pivot.label_column(depth))
                    .min(last_col),
                last_col,
            )
        };
        match item.kind {
            ItemKind::Grand => list.push_row(GRAND_TOTAL_ROW, all_cols, row),
            ItemKind::Blank => list.push_row("blankRow", all_cols, row),
            ItemKind::Subtotal => list.push_row(
                element_at_depth(SUBTOTAL_ROWS, item.depth()),
                from_label(item.depth()),
                row,
            ),
            // A row whose deepest field nests others heads them. In tabular
            // form an item shares its row with the first it nests, and its
            // heading is its label column, down to its last nested row.
            ItemKind::Data if pivot.row_headers => {
                for depth in (item.repeated..=item.depth()).filter(|depth| *depth < innermost) {
                    let element = element_at_depth(ROW_SUBHEADINGS, depth);
                    if depth == item.depth() {
                        list.push_row(element, from_label(depth), row);
                        continue;
                    }
                    let col: u32 = first_col.saturating_add(pivot.label_column(depth));
                    let nested: usize = pivot.row_items[index + 1..]
                        .iter()
                        .take_while(|next| next.nests_in(depth))
                        .count();
                    let last: u32 = row.saturating_add(nested as u32).min(last_row);
                    if let Some(area) =
                        list.area(element, Span::all(col, col), Span::all(row, last))
                    {
                        for row in row..=last {
                            list.row_areas.entry(row).or_default().push(area);
                        }
                    }
                }
            }
            ItemKind::Data => {}
        }
    }
    let AreaList {
        areas, row_areas, ..
    } = list;
    RangeStyle::new(blocks, areas, row_areas, palette.dark)
}

#[cfg(test)]
#[path = "xlsx_pivot_styles_tests.rs"]
mod tests;
