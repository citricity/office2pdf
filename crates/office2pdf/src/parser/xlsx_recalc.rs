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
//! Excel-saved workbooks behave differently from those synthetic ones. Probed
//! by setting the cached results of ordinary formula cells of Excel-saved
//! workbooks to a marker (issue #2682): Excel keeps the cache of a workbook
//! stamped by its own engine (`calcId` 191028 or 191029), and recalculates
//! one stamped by Excel 2019 or earlier (`calcId` 122211 to 181029).
//!
//! A workbook current Excel last calculated carries its own results, so
//! recalculating it changes nothing Excel would print. Workbooks written by
//! other producers (LibreOffice, Apache POI, scripts) or by an older Excel
//! carry results Excel replaces. So office2pdf recalculates, in automatic
//! mode, every formula of a workbook that current Excel did not stamp (no
//! `calcId`, a `calcId` below 191028, or `fullCalcOnLoad`), and in any
//! workbook every formula that has no cached value at all. A formula using something this evaluator does not model
//! (volatile functions, array formulas, structured references, functions not
//! implemented here) keeps its cached value, and formulas that read it use
//! that value too.

use std::cell::{Cell, OnceCell, RefCell};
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

/// The oldest `calcId` whose cached results current Excel keeps: the
/// Microsoft 365 calculation engine stamps 191028 and 191029. Excel
/// recalculates every formula of a workbook stamped by Excel 2019 (181029)
/// or earlier when it opens it (issue #2682).
const CURRENT_EXCEL_CALC_ID: u64 = 191_028;

pub(super) const MAX_COLUMN: u32 = 16_384;
pub(super) const MAX_ROW: u32 = 1_048_576;
/// The longest text a cell holds; a longer result is `#VALUE!`.
pub(super) const MAX_TEXT: usize = 32_767;

/// Formula cells nested deeper than this are left for a later pass, by
/// when the cells they read have been computed. Keeps the stack shallow on
/// long chains (a running balance down hundreds of rows).
const MAX_CELL_DEPTH: usize = 48;
/// Passes over the workbook before giving up on deferred cells.
const MAX_PASSES: usize = 8;
/// Cells read by functions and operators, workbook-wide, before the
/// recalculation stops and leaves the remaining cached values alone.
const WORK_BUDGET: u64 = 20_000_000;
/// Cells the formulas of all of a workbook's conditional formats may read
/// between them. Each cell of a rule may use [`WORK_BUDGET`], so without this
/// a `COUNTIF` over a long column, asked for every cell of it, has no end.
const RULES_WORK_BUDGET: u64 = 200_000_000;
/// Characters a text search compares for the work of reading one cell.
const COMPARISONS_PER_CELL: u64 = 16;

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
    /// Where the reference ends, `(column, row)`, before clipping to the
    /// used area: a whole column stays a column for implicit intersection.
    pub(super) end: (u32, u32),
}

impl Grid {
    pub(super) fn get(&self, row: usize, column: usize) -> Option<&Value> {
        (row < self.rows && column < self.columns)
            .then(|| &self.values[row * self.columns + column])
    }

    /// Rows the reference names, before clipping to the used area.
    pub(super) fn full_rows(&self) -> usize {
        (self.end.1.saturating_sub(self.origin.1) as usize + 1).max(self.rows)
    }

    /// Columns the reference names, before clipping to the used area.
    pub(super) fn full_columns(&self) -> usize {
        (self.end.0.saturating_sub(self.origin.0) as usize + 1).max(self.columns)
    }

    /// The blank cells the reference names past the used area, which the
    /// grid leaves out. A whole sheet names 2^34 cells, past a 32-bit
    /// `usize` (WASM), so cells are counted in `u64`.
    pub(super) fn clipped_blanks(&self) -> u64 {
        cell_count(self.full_rows(), self.full_columns())
            .saturating_sub(cell_count(self.rows, self.columns))
    }
}

/// The cells of a `rows` by `columns` rectangle.
pub(super) fn cell_count(rows: usize, columns: usize) -> u64 {
    rows as u64 * columns as u64
}

/// The length of `text` as Excel measures it against [`MAX_TEXT`]: in
/// UTF-16 units, so a character outside the BMP counts twice.
pub(super) fn text_length(text: &str) -> usize {
    text.encode_utf16().count()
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
    /// The workbook's external books, in `externalReferences` order: the
    /// `[1]`, `[2]`... of a formula.
    external_books: Vec<ExternalBook>,
}

/// Cached cell values by `(column, row)`.
type CachedCells = HashMap<(u32, u32), Value>;

/// An external workbook's cached cells, as the `externalLink` part keeps
/// them for Excel to use while the link is not updated.
#[derive(Debug, Default)]
struct ExternalBook {
    /// The linked file's name, which a formula may use in place of the
    /// index (`'[book.xlsx]Sheet1'!A1`).
    file_name: Option<String>,
    /// Each cached sheet's name and cells.
    sheets: Vec<(String, CachedCells)>,
    /// Sheets whose last refresh failed (`refreshError="1"`): Excel prints
    /// a cell they cache, and `#REF!` for one they do not (issue #2686).
    failed: std::collections::HashSet<usize>,
}

fn read_workbook_xml(data: &[u8]) -> Option<WorkbookXml> {
    let mut archive = crate::parser::open_zip(data).ok()?;
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut archive.by_name("xl/workbook.xml").ok()?, &mut xml).ok()?;
    let mut reader = Reader::from_str(&xml);
    let mut settings = CalcSettings::default();
    let mut sheet_names: Vec<String> = Vec::new();
    let mut names: Vec<DefinedName> = Vec::new();
    let mut external_ids: Vec<String> = Vec::new();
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
                        settings.excel_calculated = calc_id >= CURRENT_EXCEL_CALC_ID
                            && !truthy(attr(&element, b"fullCalcOnLoad"));
                    }
                    b"sheet" => {
                        if let Some(name) = attr(&element, b"name") {
                            sheet_names.push(name);
                        }
                    }
                    b"externalReference" => {
                        if let Some(id) = attr(&element, b"id") {
                            external_ids.push(id);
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
    let external_books: Vec<ExternalBook> = if external_ids.is_empty() {
        Vec::new()
    } else {
        read_external_books(&mut archive, &external_ids)
    };
    Some(WorkbookXml {
        settings,
        sheet_names,
        names,
        external_books,
    })
}

type Archive<'a> = zip::ZipArchive<std::io::Cursor<&'a [u8]>>;

fn read_part(archive: &mut Archive<'_>, name: &str) -> Option<String> {
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut archive.by_name(name).ok()?, &mut xml).ok()?;
    Some(xml)
}

/// The targets of a relationships part, by id.
fn relationship_targets(archive: &mut Archive<'_>, name: &str) -> HashMap<String, String> {
    let mut targets: HashMap<String, String> = HashMap::new();
    let Some(xml) = read_part(archive, name) else {
        return targets;
    };
    let mut reader = Reader::from_str(&xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element))
                if element.local_name().as_ref() == b"Relationship" =>
            {
                let mut id: Option<String> = None;
                let mut target: Option<String> = None;
                for attribute in element.attributes().flatten() {
                    let value: String = String::from_utf8_lossy(&attribute.value).into_owned();
                    match attribute.key.local_name().as_ref() {
                        b"Id" => id = Some(value),
                        b"Target" => target = Some(value),
                        _ => {}
                    }
                }
                if let (Some(id), Some(target)) = (id, target) {
                    targets.insert(id, target);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    targets
}

/// The external books `ids` name, each with its cached sheets. A book whose
/// part cannot be read is kept, empty, so the indices stay right.
fn read_external_books(archive: &mut Archive<'_>, ids: &[String]) -> Vec<ExternalBook> {
    let targets: HashMap<String, String> =
        relationship_targets(archive, "xl/_rels/workbook.xml.rels");
    ids.iter()
        .map(|id| {
            let Some(target) = targets.get(id) else {
                return ExternalBook::default();
            };
            let part: String = match target.strip_prefix('/') {
                Some(absolute) => absolute.to_string(),
                None => format!("xl/{target}"),
            };
            read_external_book(archive, &part).unwrap_or_default()
        })
        .collect()
}

fn read_external_book(archive: &mut Archive<'_>, part: &str) -> Option<ExternalBook> {
    let xml: String = read_part(archive, part)?;
    let (folder, file) = part.rsplit_once('/').unwrap_or(("", part));
    let relationships: HashMap<String, String> =
        relationship_targets(archive, &format!("{folder}/_rels/{file}.rels"));
    let mut book = ExternalBook::default();
    let mut reader = Reader::from_str(&xml);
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
    let mut sheet: Option<usize> = None;
    // The cell being read: its position and type.
    let mut cell: Option<((u32, u32), String)> = None;
    let mut in_value: bool = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) | Ok(Event::Empty(element)) => {
                match element.local_name().as_ref() {
                    b"externalBook" => {
                        book.file_name = attr(&element, b"id")
                            .and_then(|id| relationships.get(&id))
                            .map(|target| {
                                target
                                    .rsplit(['/', '\\'])
                                    .next()
                                    .unwrap_or(target)
                                    .to_string()
                            });
                    }
                    b"sheetName" => {
                        if let Some(name) = attr(&element, b"val") {
                            book.sheets.push((name, HashMap::new()));
                        }
                    }
                    b"sheetData" => {
                        sheet = attr(&element, b"sheetId").and_then(|id| id.parse().ok());
                        if let Some(index) = sheet
                            && matches!(
                                attr(&element, b"refreshError").as_deref(),
                                Some("1" | "true")
                            )
                        {
                            book.failed.insert(index);
                        }
                    }
                    b"cell" => {
                        cell = attr(&element, b"r")
                            .and_then(|reference| formula::parse_cell_name(&reference))
                            .map(|key| (key, attr(&element, b"t").unwrap_or_default()));
                    }
                    b"v" => in_value = true,
                    _ => {}
                }
            }
            Ok(Event::Text(text)) if in_value => {
                if let (Some(index), Some((key, kind))) = (sheet, &cell)
                    && let Some((_, cells)) = book.sheets.get_mut(index)
                    && let Ok(raw) = text.decode()
                    && let Ok(text) = quick_xml::escape::unescape(&raw)
                {
                    let text: &str = &text;
                    let value: Value = match kind.as_str() {
                        "str" | "s" | "inlineStr" => Value::Text(text.to_string()),
                        "b" => Value::Bool(text == "1"),
                        "e" => XlError::parse(text).map_or(Value::Blank, Value::Error),
                        _ => text.trim().parse().map_or(Value::Blank, Value::Number),
                    };
                    cells.insert(*key, value);
                }
            }
            Ok(Event::End(element)) => match element.local_name().as_ref() {
                b"v" => in_value = false,
                b"cell" => cell = None,
                b"sheetData" => sheet = None,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    Some(book)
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
    /// What a cell with no value reads as: blank, or `#REF!` in an external
    /// sheet whose last refresh failed.
    missing: Value,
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

/// Evaluates the formulas of the workbook's conditional formats, with the
/// engine that recalculates its cells: they may read other sheets, defined
/// names and ranges, as a cell's formula may.
///
/// The engine is built on first use, since most workbooks have no such rule.
pub(crate) struct RuleFormulas<'a> {
    book: &'a umya_spreadsheet::Spreadsheet,
    data: &'a [u8],
    engine: OnceCell<Option<RefCell<Engine>>>,
    parsed: RefCell<HashMap<String, Option<Expr>>>,
    /// The work done so far, against `budget`.
    spent: Cell<u64>,
    budget: u64,
}

impl<'a> RuleFormulas<'a> {
    /// `book` is `data` as read and already recalculated, if it is to be.
    pub(super) fn new(book: &'a umya_spreadsheet::Spreadsheet, data: &'a [u8]) -> Self {
        Self {
            book,
            data,
            engine: OnceCell::new(),
            parsed: RefCell::default(),
            spent: Cell::new(0),
            budget: RULES_WORK_BUDGET,
        }
    }

    fn engine(&self) -> Option<&RefCell<Engine>> {
        self.engine
            .get_or_init(|| {
                let mut workbook = read_workbook_xml(self.data)?;
                // The cells hold their final values.
                workbook.settings.excel_calculated = true;
                Some(RefCell::new(Engine::from_book(self.book, &workbook)))
            })
            .as_ref()
    }

    /// Whether the workbook's rules have used up their work, so that no
    /// formula has a value any more.
    pub(crate) fn exhausted(&self) -> bool {
        self.spent.get() > self.budget
    }

    /// `formula`, written for the cell `base` of `sheet`, as it reads for
    /// `cell`: its relative references move with the cell. `None` when it
    /// uses anything the engine does not model, and once the workbook's rules
    /// have used up their work.
    fn value(
        &self,
        sheet: &str,
        formula: &str,
        base: (u32, u32),
        cell: (u32, u32),
    ) -> Option<Value> {
        if self.exhausted() {
            return None;
        }
        let mut parsed = self.parsed.borrow_mut();
        if !parsed.contains_key(formula) {
            let text: &str = formula.trim().trim_start_matches('=');
            parsed.insert(formula.to_string(), formula::parse(text));
        }
        let expr: Expr = formula::shifted(
            parsed.get(formula)?.clone()?,
            i64::from(cell.0) - i64::from(base.0),
            i64::from(cell.1) - i64::from(base.1),
        );
        let mut engine = self.engine()?.borrow_mut();
        let context = Context {
            sheet: *engine.sheet_by_name.get(&sheet.to_lowercase())?,
            cell,
            in_name: false,
            name_depth: 0,
        };
        // Each cell's own budget: a rule may scan a range for every cell.
        engine.work = 0;
        let value: Option<Value> = engine.scalar(&expr, &context).ok();
        // One more for the evaluation itself, which may read no cell.
        self.spent.set(self.spent.get() + engine.work + 1);
        if self.exhausted() {
            tracing::warn!("conditional format formulas cost too much; the rest are left out");
        }
        value
    }

    /// The number a rule's `formula` gives for `cell`.
    pub(crate) fn number(
        &self,
        sheet: &str,
        formula: &str,
        base: (u32, u32),
        cell: (u32, u32),
    ) -> Option<f64> {
        to_number(&self.value(sheet, formula, base, cell)?).ok()
    }

    /// Whether a rule's `formula` holds for `cell`: not for an error, nor
    /// for a formula the engine does not model.
    pub(crate) fn is_true(
        &self,
        sheet: &str,
        formula: &str,
        base: (u32, u32),
        cell: (u32, u32),
    ) -> bool {
        self.value(sheet, formula, base, cell)
            .is_some_and(|value| to_bool(&value) == Ok(true))
    }
}

/// An array formula that is a bare range of the same shape as its area
/// (`{=[1]Sheet1!A1:E3}` over `B4:F6`): each cell of the area shows the
/// range's cell at the same offset. Other array formulas are not modelled.
struct ArrayOfReference {
    /// The area's first and last cells, `(column, row)`.
    area: ((u32, u32), (u32, u32)),
    sheet: Option<String>,
    /// The range's first cell.
    source: (u32, u32),
}

impl ArrayOfReference {
    /// The formula the area's cell `key` evaluates, if it is in the area.
    fn element(&self, key: (u32, u32)) -> Option<String> {
        let ((first_column, first_row), (last_column, last_row)) = self.area;
        if !(first_column..=last_column).contains(&key.0)
            || !(first_row..=last_row).contains(&key.1)
        {
            return None;
        }
        let cell: String = formula::cell_name(
            self.source.0 + (key.0 - first_column),
            self.source.1 + (key.1 - first_row),
        );
        Some(match &self.sheet {
            Some(sheet) => format!("'{}'!{cell}", sheet.replace('\'', "''")),
            None => cell,
        })
    }
}

fn array_of_reference(cell: &umya_spreadsheet::Cell) -> Option<ArrayOfReference> {
    let formula = cell.get_formula_obj()?;
    if !matches!(
        formula.get_formula_type(),
        umya_spreadsheet::CellFormulaValues::Array
    ) {
        return None;
    }
    let Some(Expr::Reference(reference)) = formula::parse(formula.get_text()) else {
        return None;
    };
    let to: RefEnd = reference.to?;
    let (c1, r1, c2, r2) = (
        reference.from.column?,
        reference.from.row?,
        to.column?,
        to.row?,
    );
    let (source, source_end) = ((c1.min(c2), r1.min(r2)), (c1.max(c2), r1.max(r2)));
    let (first, last) = match formula.get_reference().split_once(':') {
        Some((first, last)) => (
            formula::parse_cell_name(first)?,
            formula::parse_cell_name(last)?,
        ),
        None => {
            let only = formula::parse_cell_name(formula.get_reference())?;
            (only, only)
        }
    };
    let coordinate = cell.get_coordinate();
    if first != (*coordinate.get_col_num(), *coordinate.get_row_num())
        || last.0 < first.0
        || last.1 < first.1
        || last.0 - first.0 != source_end.0 - source.0
        || last.1 - first.1 != source_end.1 - source.1
    {
        return None;
    }
    Some(ArrayOfReference {
        area: (first, last),
        sheet: reference.sheet,
        source,
    })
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

/// A cached `#NAME?` for a formula calling a function newer than the
/// saving application (Excel writes those with an `_xlfn.` prefix): an
/// older Excel could not compute it, and the Excel that prints the file
/// does, as for `_xlfn.MINIFS` and `_xlfn.MAXIFS` (issue #2675). A function
/// this evaluator does not model still keeps the cached error.
fn is_newer_function_unknown_when_saved(text: &str, cached: &Value) -> bool {
    matches!(cached, Value::Error(XlError::Name)) && text.contains("_xlfn.")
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
                missing: Value::Blank,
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
            let arrays: Vec<ArrayOfReference> = sheet
                .get_cell_collection()
                .into_iter()
                .filter_map(array_of_reference)
                .collect();
            for cell in sheet.get_cell_collection() {
                let coordinate = cell.get_coordinate();
                let key: (u32, u32) = (*coordinate.get_col_num(), *coordinate.get_row_num());
                if let Some(text) = arrays.iter().find_map(|array| array.element(key)) {
                    let cached: Value = cached_value(cell);
                    model.max_column = model.max_column.max(key.0);
                    model.max_row = model.max_row.max(key.1);
                    let recalculate: bool = recalc_all || matches!(cached, Value::Blank);
                    model.formulas.insert(
                        key,
                        FormulaCell {
                            text,
                            shift: (0, 0),
                            parsed: None,
                            recalculate,
                        },
                    );
                    model.values.insert(key, cached);
                    continue;
                }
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
                    let recalculate: bool = !text.trim().is_empty()
                        && (recalc_all
                            || matches!(cached, Value::Blank)
                            || is_newer_function_unknown_when_saved(&text, &cached));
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
        let mut sheet_by_name: HashMap<String, usize> = sheets
            .iter()
            .enumerate()
            .map(|(index, sheet)| (sheet.name.to_lowercase(), index))
            .collect();
        // An external book's cached sheets, under `[1]Name` and, for the
        // name form, `[book.xlsx]Name`. They hold values only.
        for (position, book) in workbook.external_books.iter().enumerate() {
            for (position_in_book, (name, cells)) in book.sheets.iter().enumerate() {
                let index: usize = sheets.len();
                sheet_by_name.insert(format!("[{}]{name}", position + 1).to_lowercase(), index);
                if let Some(file) = &book.file_name {
                    sheet_by_name
                        .entry(format!("[{file}]{name}").to_lowercase())
                        .or_insert(index);
                }
                sheets.push(SheetModel {
                    name: format!("[{}]{name}", position + 1),
                    max_column: cells.keys().map(|key| key.0).max().unwrap_or(0),
                    max_row: cells.keys().map(|key| key.1).max().unwrap_or(0),
                    values: cells.clone(),
                    formulas: HashMap::new(),
                    hidden_rows: std::collections::HashSet::new(),
                    filter_rows: None,
                    missing: if book.failed.contains(&position_in_book) {
                        Value::Error(XlError::Ref)
                    } else {
                        Value::Blank
                    },
                });
            }
        }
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
            .unwrap_or_else(|| self.sheets[sheet].missing.clone())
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
        // Whole columns (`A:A`) and rows (`1:1`) as written, before clipping.
        let (from_column, from_row) = Self::resolve_end(&reference.from, context);
        let whole_columns: bool = from_row.is_none();
        let whole_rows: bool = from_column.is_none();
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
        // A range past the used area is larger than the cells it clips to;
        // the missing tail is blank (`Grid::clipped_blanks`).
        Ok(Grid {
            rows,
            columns,
            values,
            origin: (c1, r1),
            end: (
                if whole_rows { MAX_COLUMN } else { c2 },
                if whole_columns { MAX_ROW } else { r2 },
            ),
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
                // A book or sheet the external links hold no cache for:
                // Excel cannot read it either.
                if let Some(sheet) = &reference.sheet
                    && sheet.starts_with('[')
                    && !self.sheet_by_name.contains_key(&sheet.to_lowercase())
                {
                    return Ok(Arg::Scalar(Value::Error(XlError::Ref)));
                }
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
/// formula's row, a one-row range the value in its column; a formula
/// outside the range's rows or columns, or a range wider and taller than
/// one cell, gets `#VALUE!` (issue #2684). A one-cell range gives its cell.
fn intersect(grid: &Grid, cell: (u32, u32)) -> Value {
    let (first, last) = (grid.origin, grid.end);
    if first == last {
        return grid.values.first().cloned().unwrap_or(Value::Blank);
    }
    let along = |position: u32, first: u32, last: u32, clipped: usize, step: usize| -> Value {
        if position < first || position > last {
            return Value::Error(XlError::Value);
        }
        let offset: usize = (position - first) as usize;
        // Past the clipped end of a whole column or row: blank.
        if offset < clipped {
            grid.values[offset * step].clone()
        } else {
            Value::Blank
        }
    };
    if first.0 == last.0 {
        return along(cell.1, first.1, last.1, grid.rows, grid.columns);
    }
    if first.1 == last.1 {
        return along(cell.0, first.0, last.0, grid.columns, 1);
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
            (Ok(a), Ok(b)) if text_length(&a) + text_length(&b) > MAX_TEXT => {
                Value::Error(XlError::Value)
            }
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
