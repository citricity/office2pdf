//! Recalculating formula cells the way Excel does on open (issue #2623).
//!
//! Excel does not print a workbook's cached formula results: in automatic
//! calculation mode it recalculates every formula when it opens the file, and
//! prints what it computed. Probed with Excel for Microsoft 365 on Windows
//! (synthetic one-sheet workbooks holding `A2=2`, `A3=3` and formulas whose
//! cached values are wrong):
//!
//! | workbook | `=A2+A3`, cached 0 | `=SUM(A2:A3)*10`, cached 0 | LibreOffice add-in call, cached 45000 |
//! | --- | --- | --- | --- |
//! | no `calcPr` | 5 | 50 | `#NAME?` |
//! | `calcPr` without `calcId` (LibreOffice) | 5 | 50 | `#NAME?` |
//! | `calcId="0"`, `"124519"`, `"191029"` or `"999999"` | 5 | 50 | `#NAME?` |
//! | `calcMode="manual"` | 0 | 0 | 45000 |
//!
//! A workbook Excel itself last calculated carries its own results, so
//! recalculating it changes nothing Excel would print. Workbooks written by
//! other producers (LibreOffice, Apache POI, scripts) often carry stale,
//! blank or placeholder results instead, and those are what Excel replaces.
//! So office2pdf recalculates, in automatic mode, every formula of a workbook
//! that no Excel calculation stamped (no `calcId`, `calcId="0"`, or
//! `fullCalcOnLoad`), and in any workbook every formula that has no cached
//! value at all. A formula using something this evaluator does not model
//! (volatile functions, array formulas, structured references, functions not
//! implemented here) keeps its cached value, and formulas that read it use
//! that value too.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::Event;

#[path = "xlsx_recalc_formula.rs"]
mod formula;
#[path = "xlsx_recalc_functions.rs"]
mod functions;
#[path = "xlsx_recalc_more.rs"]
mod more;

use self::formula::{BinaryOp, Expr, RefEnd, Reference, XlError};

pub(super) const MAX_COLUMN: u32 = 16_384;
pub(super) const MAX_ROW: u32 = 1_048_576;

/// Formula cells nested deeper than this are left for a later pass, by
/// when the cells they read have been computed. Keeps the stack shallow on
/// long chains (a running balance down hundreds of rows).
const MAX_CELL_DEPTH: usize = 48;
/// Passes over the workbook before giving up on deferred cells.
const MAX_PASSES: usize = 8;
/// Cells read by functions and operators, workbook-wide, before the
/// recalculation stops and leaves the remaining cached values alone.
const WORK_BUDGET: u64 = 20_000_000;

/// A value as a formula sees it.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value {
    Number(f64),
    Text(String),
    Bool(bool),
    Error(XlError),
    Blank,
}

/// Why an evaluation stopped without a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stop {
    /// Something this evaluator does not model: keep the cached value.
    Unsupported,
    /// Too deep for now: retry in a later pass.
    Deferred,
    /// A circular reference: every cell on it keeps its cached value.
    Cycle,
}

pub(super) type Eval<T> = Result<T, Stop>;

/// A function argument: one value, or a rectangle of them.
#[derive(Debug, Clone)]
pub(super) enum Arg {
    Scalar(Value),
    Range(Grid),
}

/// A rectangle of values, row by row.
#[derive(Debug, Clone)]
pub(super) struct Grid {
    pub(super) rows: usize,
    pub(super) columns: usize,
    pub(super) values: Vec<Value>,
    /// Where the rectangle starts, for implicit intersection.
    pub(super) origin: (u32, u32),
}

impl Grid {
    pub(super) fn get(&self, row: usize, column: usize) -> Option<&Value> {
        (row < self.rows && column < self.columns)
            .then(|| &self.values[row * self.columns + column])
    }
}

/// What the workbook says about calculation.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct CalcSettings {
    manual: bool,
    /// An Excel calculation stamped the cached values.
    excel_calculated: bool,
    date1904: bool,
}

#[derive(Debug, Clone)]
struct DefinedName {
    name: String,
    /// The sheet a sheet-scoped name belongs to, by workbook position.
    local_sheet: Option<usize>,
    formula: String,
}

struct WorkbookXml {
    settings: CalcSettings,
    /// Sheet names in workbook order (`localSheetId` counts these).
    sheet_names: Vec<String>,
    names: Vec<DefinedName>,
}

fn read_workbook_xml(data: &[u8]) -> Option<WorkbookXml> {
    let mut archive = crate::parser::open_zip(data).ok()?;
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut archive.by_name("xl/workbook.xml").ok()?, &mut xml).ok()?;
    let mut reader = Reader::from_str(&xml);
    let mut settings = CalcSettings::default();
    let mut sheet_names: Vec<String> = Vec::new();
    let mut names: Vec<DefinedName> = Vec::new();
    let attr = |element: &quick_xml::events::BytesStart<'_>, key: &[u8]| -> Option<String> {
        element
            .attributes()
            .flatten()
            .find(|attribute| attribute.key.local_name().as_ref() == key)
            .map(|attribute| {
                let raw: String = String::from_utf8_lossy(&attribute.value).into_owned();
                quick_xml::escape::unescape(&raw).map_or(raw.clone(), |value| value.into_owned())
            })
    };
    let truthy = |value: Option<String>| value.is_some_and(|value| value == "1" || value == "true");
    loop {
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element)) => {
                match element.local_name().as_ref() {
                    b"workbookPr" => settings.date1904 = truthy(attr(&element, b"date1904")),
                    b"calcPr" => {
                        settings.manual = attr(&element, b"calcMode").as_deref() == Some("manual");
                        let calc_id: u64 = attr(&element, b"calcId")
                            .and_then(|value| value.parse().ok())
                            .unwrap_or(0);
                        settings.excel_calculated =
                            calc_id > 0 && !truthy(attr(&element, b"fullCalcOnLoad"));
                    }
                    b"sheet" => {
                        if let Some(name) = attr(&element, b"name") {
                            sheet_names.push(name);
                        }
                    }
                    b"definedName" => {
                        let Some(name) = attr(&element, b"name") else {
                            continue;
                        };
                        let local_sheet: Option<usize> =
                            attr(&element, b"localSheetId").and_then(|value| value.parse().ok());
                        let tag = element.name().to_owned();
                        if let Ok(raw) = reader.read_text(quick_xml::name::QName(tag.as_ref()))
                            && let Ok(raw) = raw.decode()
                            && let Ok(text) = quick_xml::escape::unescape(&raw)
                        {
                            names.push(DefinedName {
                                name,
                                local_sheet,
                                formula: text.into_owned(),
                            });
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    Some(WorkbookXml {
        settings,
        sheet_names,
        names,
    })
}

struct FormulaCell {
    text: String,
    /// How far a shared formula's child sits from its master, whose text
    /// `text` is.
    shift: (i64, i64),
    parsed: Option<Option<Expr>>,
    /// Whether this cell's result is recalculated rather than read.
    recalculate: bool,
}

struct SheetModel {
    name: String,
    values: HashMap<(u32, u32), Value>,
    formulas: HashMap<(u32, u32), FormulaCell>,
    max_column: u32,
    max_row: u32,
    /// Rows the sheet hides.
    hidden_rows: std::collections::HashSet<u32>,
    /// The AutoFilter's rows, whose hidden rows are filtered out.
    filter_rows: Option<(u32, u32)>,
}

#[derive(Debug, Clone, PartialEq)]
enum CellState {
    Running,
    Done(Value),
    /// Not modelled: the cached value stands.
    Failed,
}

pub(super) struct Engine {
    sheets: Vec<SheetModel>,
    sheet_by_name: HashMap<String, usize>,
    names: Vec<DefinedName>,
    parsed_names: HashMap<usize, Option<Expr>>,
    states: HashMap<(usize, u32, u32), CellState>,
    pub(super) date1904: bool,
    depth: usize,
    work: u64,
}

/// Where a formula is being evaluated.
#[derive(Debug, Clone, Copy)]
pub(super) struct Context {
    sheet: usize,
    cell: (u32, u32),
    /// Inside a defined name, relative references are offsets from `A1`
    /// applied to `cell`, wrapping around the sheet's edges.
    in_name: bool,
    name_depth: usize,
}

/// Recalculate `book`'s formula cells as Excel would on open (see the module
/// documentation), writing the results back into the cells.
pub(super) fn recalculate(book: &mut umya_spreadsheet::Spreadsheet, data: &[u8]) {
    let Some(workbook) = read_workbook_xml(data) else {
        return;
    };
    if workbook.settings.manual {
        return;
    }
    let mut engine: Engine = Engine::from_book(book, &workbook);
    if engine
        .sheets
        .iter()
        .all(|sheet| sheet.formulas.values().all(|cell| !cell.recalculate))
    {
        return;
    }
    let results: Vec<(usize, (u32, u32), Value)> = engine.run();
    for (sheet_index, (column, row), value) in results {
        let sheet_name: &str = &engine.sheets[sheet_index].name;
        let Some(sheet) = book.get_sheet_by_name_mut(sheet_name) else {
            continue;
        };
        // `get_cell_mut` would also create the cell's row and column
        // dimensions, which narrows a column the file left at the sheet's
        // default width; the cell itself always exists, so reach it directly.
        if let Some(cell) = sheet
            .get_collection_to_hashmap_mut()
            .get_mut(&(row, column))
        {
            write_result(cell, value);
        }
    }
}

fn write_result(cell: &mut umya_spreadsheet::Cell, value: Value) {
    let cell_value = cell.get_cell_value_mut();
    let formula: Option<umya_spreadsheet::CellFormula> = cell_value.get_formula_obj().cloned();
    match value {
        Value::Number(number) => {
            cell_value.set_value_number(number);
        }
        Value::Text(text) => {
            cell_value.set_value_string(text);
        }
        Value::Bool(flag) => {
            cell_value.set_value_bool(flag);
        }
        Value::Error(error) => {
            cell_value.set_error(error.text());
        }
        Value::Blank => {
            cell_value.set_value_number(0.0);
        }
    }
    if let Some(formula) = formula {
        cell_value.set_formula_obj(formula);
    }
}

fn cached_value(cell: &umya_spreadsheet::Cell) -> Value {
    use umya_spreadsheet::CellRawValue;
    match cell.get_cell_value().get_raw_value() {
        CellRawValue::Numeric(number) => Value::Number(*number),
        CellRawValue::Bool(flag) => Value::Bool(*flag),
        CellRawValue::Error(error) => {
            XlError::parse(&error.to_string()).map_or(Value::Blank, Value::Error)
        }
        CellRawValue::String(text) | CellRawValue::Lazy(text) => Value::Text(text.to_string()),
        CellRawValue::RichText(rich) => Value::Text(rich.get_text().into_owned()),
        CellRawValue::Empty => Value::Blank,
    }
}

impl Engine {
    fn from_book(book: &umya_spreadsheet::Spreadsheet, workbook: &WorkbookXml) -> Self {
        let recalc_all: bool = !workbook.settings.excel_calculated;
        let mut sheets: Vec<SheetModel> = Vec::new();
        for sheet in book.get_sheet_collection() {
            let mut model = SheetModel {
                name: sheet.get_name().to_string(),
                values: HashMap::new(),
                formulas: HashMap::new(),
                max_column: 0,
                max_row: 0,
                hidden_rows: sheet
                    .get_row_dimensions()
                    .iter()
                    .filter(|row| *row.get_hidden())
                    .map(|row| *row.get_row_num())
                    .collect(),
                filter_rows: sheet.get_auto_filter().and_then(|filter| {
                    let range = filter.get_range();
                    let start = range.get_coordinate_start_row()?;
                    let end = range.get_coordinate_end_row()?;
                    Some((*start.get_num(), *end.get_num()))
                }),
            };
            // umya shifts a shared formula's references only when they sit
            // at or past its master cell (row-insertion semantics), so the
            // children are rebuilt here from the master's own text.
            let mut masters: HashMap<u32, ((u32, u32), String)> = HashMap::new();
            for cell in sheet.get_cell_collection() {
                if let Some(formula) = cell.get_formula_obj()
                    && matches!(
                        formula.get_formula_type(),
                        umya_spreadsheet::CellFormulaValues::Shared
                    )
                    && !formula.get_reference().is_empty()
                {
                    let coordinate = cell.get_coordinate();
                    masters.insert(
                        *formula.get_shared_index(),
                        (
                            (*coordinate.get_col_num(), *coordinate.get_row_num()),
                            formula.get_text().to_string(),
                        ),
                    );
                }
            }
            for cell in sheet.get_cell_collection() {
                let coordinate = cell.get_coordinate();
                let key: (u32, u32) = (*coordinate.get_col_num(), *coordinate.get_row_num());
                model.max_column = model.max_column.max(key.0);
                model.max_row = model.max_row.max(key.1);
                let cached: Value = cached_value(cell);
                if let Some(formula) = cell.get_formula_obj() {
                    use umya_spreadsheet::CellFormulaValues;
                    let (text, shift): (String, (i64, i64)) = match formula.get_formula_type() {
                        CellFormulaValues::Shared if formula.get_reference().is_empty() => {
                            match masters.get(formula.get_shared_index()) {
                                Some((origin, text)) => (
                                    text.clone(),
                                    (
                                        i64::from(key.0) - i64::from(origin.0),
                                        i64::from(key.1) - i64::from(origin.1),
                                    ),
                                ),
                                None => (String::new(), (0, 0)),
                            }
                        }
                        CellFormulaValues::Normal | CellFormulaValues::Shared => {
                            (formula.get_text().to_string(), (0, 0))
                        }
                        // Array and data-table formulas are not modelled.
                        _ => (String::new(), (0, 0)),
                    };
                    let recalculate: bool =
                        !text.trim().is_empty() && (recalc_all || matches!(cached, Value::Blank));
                    model.formulas.insert(
                        key,
                        FormulaCell {
                            text,
                            shift,
                            parsed: None,
                            recalculate,
                        },
                    );
                }
                model.values.insert(key, cached);
            }
            sheets.push(model);
        }
        let sheet_by_name: HashMap<String, usize> = sheets
            .iter()
            .enumerate()
            .map(|(index, sheet)| (sheet.name.to_lowercase(), index))
            .collect();
        // `localSheetId` counts the workbook's `<sheet>` list; map it onto
        // the sheets as loaded.
        let names: Vec<DefinedName> = workbook
            .names
            .iter()
            .filter_map(|name| {
                let local_sheet: Option<usize> = match name.local_sheet {
                    None => None,
                    Some(position) => Some(
                        *sheet_by_name.get(&workbook.sheet_names.get(position)?.to_lowercase())?,
                    ),
                };
                Some(DefinedName {
                    local_sheet,
                    ..name.clone()
                })
            })
            .collect();
        Self {
            sheets,
            sheet_by_name,
            names,
            parsed_names: HashMap::new(),
            states: HashMap::new(),
            date1904: workbook.settings.date1904,
            depth: 0,
            work: 0,
        }
    }

    /// Evaluate every recalculated cell, top to bottom, and return those
    /// whose result differs from the cached one.
    fn run(&mut self) -> Vec<(usize, (u32, u32), Value)> {
        let mut order: Vec<(usize, u32, u32)> = Vec::new();
        for (sheet_index, sheet) in self.sheets.iter().enumerate() {
            for (key, cell) in &sheet.formulas {
                if cell.recalculate {
                    order.push((sheet_index, key.1, key.0));
                }
            }
        }
        order.sort_unstable();
        for _ in 0..MAX_PASSES {
            let mut deferred: bool = false;
            for &(sheet, row, column) in &order {
                if self.work > WORK_BUDGET {
                    break;
                }
                if matches!(self.cell_value(sheet, column, row), Err(Stop::Deferred)) {
                    deferred = true;
                }
            }
            if !deferred || self.work > WORK_BUDGET {
                break;
            }
        }
        let mut results: Vec<(usize, (u32, u32), Value)> = Vec::new();
        for &(sheet, row, column) in &order {
            if let Some(CellState::Done(value)) = self.states.get(&(sheet, column, row)) {
                let value: Value = match value {
                    Value::Blank => Value::Number(0.0),
                    other => other.clone(),
                };
                if self.sheets[sheet].values.get(&(column, row)) != Some(&value) {
                    results.push((sheet, (column, row), value));
                }
            }
        }
        results
    }

    fn cached(&self, sheet: usize, column: u32, row: u32) -> Value {
        self.sheets[sheet]
            .values
            .get(&(column, row))
            .cloned()
            .unwrap_or(Value::Blank)
    }

    /// The value of one cell: computed if it is recalculated, else cached.
    pub(super) fn cell_value(&mut self, sheet: usize, column: u32, row: u32) -> Eval<Value> {
        self.work += 1;
        let recalculated: bool = self.sheets[sheet]
            .formulas
            .get(&(column, row))
            .is_some_and(|cell| cell.recalculate);
        if !recalculated {
            return Ok(self.cached(sheet, column, row));
        }
        match self.states.get(&(sheet, column, row)) {
            Some(CellState::Done(value)) => return Ok(value.clone()),
            // A formula we do not model: what was last stored is the best
            // answer available.
            Some(CellState::Failed) => return Ok(self.cached(sheet, column, row)),
            Some(CellState::Running) => return Err(Stop::Cycle),
            None => {}
        }
        if self.depth >= MAX_CELL_DEPTH {
            return Err(Stop::Deferred);
        }
        let parsed: Option<Expr> = {
            let cell: &mut FormulaCell = self.sheets[sheet]
                .formulas
                .get_mut(&(column, row))
                .expect("recalculated cells are formula cells");
            if cell.parsed.is_none() {
                let (columns, rows) = cell.shift;
                cell.parsed = Some(
                    formula::parse(&cell.text).map(|expr| formula::shifted(expr, columns, rows)),
                );
            }
            cell.parsed.clone().flatten()
        };
        let Some(expr) = parsed else {
            self.states.insert((sheet, column, row), CellState::Failed);
            return Ok(self.cached(sheet, column, row));
        };
        self.states.insert((sheet, column, row), CellState::Running);
        self.depth += 1;
        let context = Context {
            sheet,
            cell: (column, row),
            in_name: false,
            name_depth: 0,
        };
        let result: Eval<Value> = self.scalar(&expr, &context);
        self.depth -= 1;
        match result {
            Ok(value) => {
                // A formula never yields a blank: `=A1` of an empty A1 is 0.
                let value: Value = match value {
                    Value::Blank => Value::Number(0.0),
                    other => other,
                };
                self.states
                    .insert((sheet, column, row), CellState::Done(value.clone()));
                Ok(value)
            }
            Err(Stop::Unsupported) => {
                self.states.insert((sheet, column, row), CellState::Failed);
                Ok(self.cached(sheet, column, row))
            }
            Err(Stop::Deferred) => {
                self.states.remove(&(sheet, column, row));
                Err(Stop::Deferred)
            }
            Err(Stop::Cycle) => {
                self.states.insert((sheet, column, row), CellState::Failed);
                Err(Stop::Cycle)
            }
        }
    }

    fn sheet_index(&self, name: Option<&str>, context: &Context) -> Eval<usize> {
        match name {
            None => Ok(context.sheet),
            Some(name) => self
                .sheet_by_name
                .get(&name.to_lowercase())
                .copied()
                .ok_or(Stop::Unsupported),
        }
    }

    /// Resolve one reference end to a position. Inside a defined name a
    /// relative part is an offset from `A1`, applied to the evaluating cell
    /// and wrapped around the sheet (`XFD1` there means "one column left").
    fn resolve_end(end: &RefEnd, context: &Context) -> (Option<u32>, Option<u32>) {
        let shift = |value: Option<u32>, absolute: bool, origin: u32, size: u32| {
            value.map(|value| {
                if context.in_name && !absolute {
                    (value - 1 + origin - 1) % size + 1
                } else {
                    value
                }
            })
        };
        (
            shift(end.column, end.column_absolute, context.cell.0, MAX_COLUMN),
            shift(end.row, end.row_absolute, context.cell.1, MAX_ROW),
        )
    }

    /// A reference as a rectangle `(sheet, first column, first row, last
    /// column, last row)`, whole rows and columns clipped to the used area.
    fn rectangle(
        &self,
        reference: &Reference,
        context: &Context,
    ) -> Eval<(usize, u32, u32, u32, u32)> {
        let sheet: usize = self.sheet_index(reference.sheet.as_deref(), context)?;
        let (c1, r1) = Self::resolve_end(&reference.from, context);
        let (c2, r2) = match &reference.to {
            Some(to) => Self::resolve_end(to, context),
            None => (c1, r1),
        };
        let model: &SheetModel = &self.sheets[sheet];
        let (c1, c2) = match (c1, c2) {
            (Some(a), Some(b)) => (a.min(b), a.max(b)),
            _ => (1, model.max_column.max(1)),
        };
        let (r1, r2) = match (r1, r2) {
            (Some(a), Some(b)) => (a.min(b), a.max(b)),
            _ => (1, model.max_row.max(1)),
        };
        Ok((sheet, c1, r1, c2, r2))
    }

    fn grid(&mut self, reference: &Reference, context: &Context) -> Eval<Grid> {
        let (sheet, c1, r1, c2, r2) = self.rectangle(reference, context)?;
        // Clip to the cells that exist; nothing beyond is anything but blank.
        let model: &SheetModel = &self.sheets[sheet];
        let last_column: u32 = c2.min(model.max_column.max(c1));
        let last_row: u32 = r2.min(model.max_row.max(r1));
        let rows: usize = (last_row - r1 + 1) as usize;
        let columns: usize = (last_column - c1 + 1) as usize;
        let cells: u64 = rows as u64 * columns as u64;
        if cells > 4_000_000 {
            return Err(Stop::Unsupported);
        }
        self.work += cells;
        if self.work > WORK_BUDGET {
            return Err(Stop::Unsupported);
        }
        let mut values: Vec<Value> = Vec::with_capacity(rows * columns);
        for row in r1..=last_row {
            for column in c1..=last_column {
                values.push(self.cell_value(sheet, column, row)?);
            }
        }
        // A whole-column range is taller than the cells it clips to; the
        // missing tail is blank, which no modelled function counts.
        Ok(Grid {
            rows,
            columns,
            values,
            origin: (c1, r1),
        })
    }

    /// The values of a `SUBTOTAL` reference, without the cells it skips:
    /// nested `SUBTOTAL`/`AGGREGATE` formulas, rows an AutoFilter hides and,
    /// with `skip_hidden`, every hidden row.
    pub(super) fn subtotal_values(
        &mut self,
        reference: &Reference,
        context: &Context,
        skip_hidden: bool,
    ) -> Eval<Vec<Value>> {
        let grid: Grid = self.grid(reference, context)?;
        let (sheet, ..) = self.rectangle(reference, context)?;
        let model: &SheetModel = &self.sheets[sheet];
        let mut values: Vec<Value> = Vec::with_capacity(grid.values.len());
        for row_offset in 0..grid.rows {
            let row: u32 = grid.origin.1 + row_offset as u32;
            if model.hidden_rows.contains(&row)
                && (skip_hidden
                    || model
                        .filter_rows
                        .is_some_and(|(first, last)| (first..=last).contains(&row)))
            {
                continue;
            }
            for column_offset in 0..grid.columns {
                let column: u32 = grid.origin.0 + column_offset as u32;
                let nested: bool = model.formulas.get(&(column, row)).is_some_and(|cell| {
                    let upper: String = cell.text.to_ascii_uppercase();
                    upper.contains("SUBTOTAL(") || upper.contains("AGGREGATE(")
                });
                if !nested {
                    values.push(grid.values[row_offset * grid.columns + column_offset].clone());
                }
            }
        }
        Ok(values)
    }

    /// The parsed definition of `name` as seen from sheet `scope`: its own
    /// sheet-scoped name first, else the workbook-level one.
    fn name_expr(&mut self, name: &str, scope: usize) -> Option<Expr> {
        let lower: String = name.to_lowercase();
        let found: Option<usize> = self
            .names
            .iter()
            .position(|defined| {
                defined.local_sheet == Some(scope) && defined.name.to_lowercase() == lower
            })
            .or_else(|| {
                self.names.iter().position(|defined| {
                    defined.local_sheet.is_none() && defined.name.to_lowercase() == lower
                })
            });
        let index: usize = found?;
        if !self.parsed_names.contains_key(&index) {
            let parsed: Option<Expr> = formula::parse(&self.names[index].formula);
            self.parsed_names.insert(index, parsed);
        }
        self.parsed_names[&index].clone()
    }

    /// Evaluate an argument, keeping a range a range.
    pub(super) fn arg(&mut self, expr: &Expr, context: &Context) -> Eval<Arg> {
        match expr {
            Expr::Reference(reference) => {
                if reference.to.is_none() {
                    let (sheet, column, row, _, _) = self.rectangle(reference, context)?;
                    return Ok(Arg::Scalar(self.cell_value(sheet, column, row)?));
                }
                Ok(Arg::Range(self.grid(reference, context)?))
            }
            Expr::Name(scope, name) => {
                if context.name_depth >= 16 {
                    return Err(Stop::Unsupported);
                }
                let scope: usize = self.sheet_index(scope.as_deref(), context)?;
                let Some(inner) = self.name_expr(name, scope) else {
                    // An undefined name: not something to guess at.
                    return Err(Stop::Unsupported);
                };
                let inner_context = Context {
                    in_name: true,
                    name_depth: context.name_depth + 1,
                    ..*context
                };
                self.arg(&inner, &inner_context)
            }
            Expr::Missing => Ok(Arg::Scalar(Value::Blank)),
            other => Ok(Arg::Scalar(self.eval(other, context)?)),
        }
    }

    /// Evaluate to one value; a range meets the formula's cell by implicit
    /// intersection, as in every formula Excel did not store as an array.
    pub(super) fn scalar(&mut self, expr: &Expr, context: &Context) -> Eval<Value> {
        match self.arg(expr, context)? {
            Arg::Scalar(value) => Ok(value),
            Arg::Range(grid) => Ok(intersect(&grid, context.cell)),
        }
    }

    fn eval(&mut self, expr: &Expr, context: &Context) -> Eval<Value> {
        match expr {
            Expr::Number(number) => Ok(Value::Number(*number)),
            Expr::Text(text) => Ok(Value::Text(text.clone())),
            Expr::Bool(flag) => Ok(Value::Bool(*flag)),
            Expr::Error(error) => Ok(Value::Error(*error)),
            Expr::Missing => Ok(Value::Blank),
            Expr::Reference(_) | Expr::Name(..) => self.scalar(expr, context),
            Expr::Negate(inner) => {
                let value: Value = self.scalar(inner, context)?;
                Ok(match to_number(&value) {
                    Ok(number) => Value::Number(-number),
                    Err(error) => Value::Error(error),
                })
            }
            Expr::Percent(inner) => {
                let value: Value = self.scalar(inner, context)?;
                Ok(match to_number(&value) {
                    Ok(number) => Value::Number(number / 100.0),
                    Err(error) => Value::Error(error),
                })
            }
            Expr::Binary(op, left, right) => {
                let left: Value = self.scalar(left, context)?;
                let right: Value = self.scalar(right, context)?;
                Ok(binary(*op, &left, &right))
            }
            Expr::Call(name, arguments) => functions::call(self, name, arguments, context),
        }
    }
}

/// Excel's implicit intersection: a one-column range gives the value on the
/// formula's row, a one-row range the value in its column; otherwise
/// `#VALUE!`. A one-cell range gives its cell.
fn intersect(grid: &Grid, cell: (u32, u32)) -> Value {
    if grid.rows == 1 && grid.columns == 1 {
        return grid.values[0].clone();
    }
    if grid.columns == 1 && cell.1 >= grid.origin.1 {
        let offset: usize = (cell.1 - grid.origin.1) as usize;
        if offset < grid.rows {
            return grid.values[offset].clone();
        }
        // Past the clipped end of a whole column: blank.
        return Value::Blank;
    }
    if grid.rows == 1 && cell.0 >= grid.origin.0 {
        let offset: usize = (cell.0 - grid.origin.0) as usize;
        if offset < grid.columns {
            return grid.values[offset].clone();
        }
        return Value::Blank;
    }
    Value::Error(XlError::Value)
}

/// A value as a number in arithmetic: blank is 0, a boolean 1 or 0, numeric
/// text its number; other text is `#VALUE!`.
pub(super) fn to_number(value: &Value) -> Result<f64, XlError> {
    match value {
        Value::Number(number) => Ok(*number),
        Value::Bool(flag) => Ok(if *flag { 1.0 } else { 0.0 }),
        Value::Blank => Ok(0.0),
        Value::Error(error) => Err(*error),
        Value::Text(text) => parse_number_text(text).ok_or(XlError::Value),
    }
}

/// Text Excel reads as a number in arithmetic (`"12"`, `" 1.5 "`, `"1e3"`,
/// `"50%"`).
pub(super) fn parse_number_text(text: &str) -> Option<f64> {
    let trimmed: &str = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(percent) = trimmed.strip_suffix('%') {
        return percent
            .trim()
            .parse::<f64>()
            .ok()
            .map(|number| number / 100.0);
    }
    let plain: String = trimmed.replace(',', "");
    let number: f64 = plain.parse().ok()?;
    number.is_finite().then_some(number)
}

/// A value as text, the way `&` and text functions see it.
pub(super) fn to_text(value: &Value) -> Result<String, XlError> {
    match value {
        Value::Number(number) => Ok(number_text(*number)),
        Value::Bool(flag) => Ok(if *flag { "TRUE" } else { "FALSE" }.to_string()),
        Value::Blank => Ok(String::new()),
        Value::Text(text) => Ok(text.clone()),
        Value::Error(error) => Err(*error),
    }
}

/// A number as General text with Excel's 15 significant digits.
pub(super) fn number_text(number: f64) -> String {
    if number == 0.0 {
        return "0".to_string();
    }
    let rounded: f64 = round_significant(number, 15);
    let text: String = format!("{rounded}");
    if text.contains('e') || rounded.abs() >= 1e15 || rounded.abs() < 1e-9 {
        // Excel switches to scientific notation here; model it plainly.
        let formatted: String = format!("{rounded:.14E}");
        let (mantissa, exponent) = formatted.split_once('E').unwrap_or((&formatted, "0"));
        let mantissa: &str = mantissa.trim_end_matches('0').trim_end_matches('.');
        let exponent: i32 = exponent.parse().unwrap_or(0);
        let sign: char = if exponent < 0 { '-' } else { '+' };
        return format!("{mantissa}E{sign}{:02}", exponent.abs());
    }
    text
}

/// `number` rounded to `digits` significant digits.
pub(super) fn round_significant(number: f64, digits: i32) -> f64 {
    if number == 0.0 || !number.is_finite() {
        return number;
    }
    format!("{:.*e}", (digits - 1).max(0) as usize, number)
        .parse()
        .unwrap_or(number)
}

/// Excel's truthiness for a condition.
pub(super) fn to_bool(value: &Value) -> Result<bool, XlError> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        Value::Number(number) => Ok(*number != 0.0),
        Value::Blank => Ok(false),
        Value::Error(error) => Err(*error),
        Value::Text(text) => {
            if text.eq_ignore_ascii_case("TRUE") {
                Ok(true)
            } else if text.eq_ignore_ascii_case("FALSE") {
                Ok(false)
            } else {
                Err(XlError::Value)
            }
        }
    }
}

fn binary(op: BinaryOp, left: &Value, right: &Value) -> Value {
    if let Value::Error(error) = left {
        return Value::Error(*error);
    }
    if let Value::Error(error) = right {
        return Value::Error(*error);
    }
    match op {
        BinaryOp::Concat => match (to_text(left), to_text(right)) {
            (Ok(a), Ok(b)) => Value::Text(a + &b),
            (Err(error), _) | (_, Err(error)) => Value::Error(error),
        },
        BinaryOp::Equal
        | BinaryOp::NotEqual
        | BinaryOp::Less
        | BinaryOp::LessEqual
        | BinaryOp::Greater
        | BinaryOp::GreaterEqual => {
            let ordering: std::cmp::Ordering = compare_values(left, right);
            Value::Bool(match op {
                BinaryOp::Equal => ordering.is_eq(),
                BinaryOp::NotEqual => !ordering.is_eq(),
                BinaryOp::Less => ordering.is_lt(),
                BinaryOp::LessEqual => ordering.is_le(),
                BinaryOp::Greater => ordering.is_gt(),
                _ => ordering.is_ge(),
            })
        }
        _ => {
            let (a, b) = match (to_number(left), to_number(right)) {
                (Ok(a), Ok(b)) => (a, b),
                (Err(error), _) | (_, Err(error)) => return Value::Error(error),
            };
            let result: f64 = match op {
                BinaryOp::Add => a + b,
                BinaryOp::Subtract => a - b,
                BinaryOp::Multiply => a * b,
                BinaryOp::Divide => {
                    if b == 0.0 {
                        return Value::Error(XlError::Div0);
                    }
                    a / b
                }
                _ => {
                    if a == 0.0 && b == 0.0 {
                        return Value::Error(XlError::Num);
                    }
                    a.powf(b)
                }
            };
            finite(result)
        }
    }
}

pub(super) fn finite(number: f64) -> Value {
    if number.is_finite() {
        Value::Number(number)
    } else {
        Value::Error(XlError::Num)
    }
}

/// Excel's comparison order: numbers < text < booleans; text compares
/// without case; a blank is 0, `""` or FALSE, whichever the other side is.
pub(super) fn compare_values(left: &Value, right: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let rank = |value: &Value| match value {
        Value::Number(_) => 0,
        Value::Text(_) => 1,
        Value::Bool(_) => 2,
        Value::Error(_) | Value::Blank => 3,
    };
    let (left, right) = match (left, right) {
        (Value::Blank, Value::Blank) => return Ordering::Equal,
        (Value::Blank, other) => (blank_as(other), other.clone()),
        (other, Value::Blank) => (other.clone(), blank_as(other)),
        (a, b) => (a.clone(), b.clone()),
    };
    match (&left, &right) {
        (Value::Number(a), Value::Number(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
        (Value::Text(a), Value::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        (a, b) => rank(a).cmp(&rank(b)),
    }
}

fn blank_as(other: &Value) -> Value {
    match other {
        Value::Text(_) => Value::Text(String::new()),
        Value::Bool(_) => Value::Bool(false),
        _ => Value::Number(0.0),
    }
}

#[cfg(test)]
#[path = "xlsx_recalc_tests.rs"]
mod tests;
