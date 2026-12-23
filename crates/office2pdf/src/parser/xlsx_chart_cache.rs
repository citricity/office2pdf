//! Chart data read from the cells the series refer to.
//!
//! Excel writes a cache beside every `c:f` reference, but reads the cells
//! again when it opens the workbook: a cache that is missing (openpyxl writes
//! none), older than the cells, or shorter than the range is never what it
//! plots. The chart parser reads caches only, so here each reference whose
//! cache does not say what the workbook's cells say gets one built from them
//! before the part is parsed.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// What a reference supplies, which decides how its cells are read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Numbers to plot: `c:val`, `c:yVal`, `c:bubbleSize`, error amounts.
    Values,
    /// `c:cat` and `c:xVal`: numbers, or text as soon as one cell holds some.
    Categories,
    /// A series name or a title: one string, printed from hidden cells too.
    Name,
}

/// What reading a workbook's charts from their cells may still cost: any
/// number of series can name the same long range. Once it is spent the
/// remaining charts plot the caches they carry.
pub(super) struct CacheBudget {
    cells: usize,
    text_bytes: usize,
}

impl Default for CacheBudget {
    fn default() -> Self {
        Self {
            cells: 5_000_000,
            text_bytes: 256 * 1024 * 1024,
        }
    }
}

impl CacheBudget {
    fn is_spent(&self) -> bool {
        self.cells == 0 || self.text_bytes == 0
    }

    fn spend(&mut self, cells: &[Option<ReferencedCell>]) {
        self.cells = self.cells.saturating_sub(cells.len().max(1));
        let bytes: usize = cells
            .iter()
            .flatten()
            .map(|cell| cell.formatted.len())
            .sum();
        self.text_bytes = self.text_bytes.saturating_sub(bytes);
    }
}

/// The chart part with the caches its cells disagree with rebuilt, or `None`
/// when every cache stands.
pub(super) fn refresh_chart_caches(
    chart_xml: &str,
    book: &umya_spreadsheet::Spreadsheet,
    budget: &mut CacheBudget,
) -> Option<String> {
    use quick_xml::events::Event;
    let prefix: &str = chart_namespace_prefix(chart_xml)?;
    // A PivotChart plots its pivot table, not the cells it printed to.
    let pivot: bool = chart_xml.contains(&format!("<{prefix}pivotSource"));
    let visible_only: bool = plots_visible_cells_only(chart_xml, prefix);

    let mut out = String::with_capacity(chart_xml.len());
    let mut copied: usize = 0;
    let mut roles: Vec<Role> = Vec::new();
    let mut open: Option<usize> = None;
    let mut reader = quick_xml::Reader::from_str(chart_xml);
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"cat" | b"xVal" => roles.push(Role::Categories),
                b"val" | b"yVal" | b"bubbleSize" | b"plus" | b"minus" => roles.push(Role::Values),
                b"tx" => roles.push(Role::Name),
                b"numRef" | b"strRef" => open = Some(start),
                _ => {}
            },
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"cat" | b"xVal" | b"val" | b"yVal" | b"bubbleSize" | b"plus" | b"minus"
                | b"tx" => {
                    roles.pop();
                }
                b"numRef" | b"strRef" => {
                    let (Some(from), Some(&role)) = (open.take(), roles.last()) else {
                        continue;
                    };
                    let to = reader.buffer_position() as usize;
                    let numeric = e.local_name().as_ref() == b"numRef";
                    let element = &chart_xml[from..to];
                    let plot = PlotRules {
                        pivot,
                        visible_only,
                    };
                    if !budget.is_spent()
                        && let Some(fresh) =
                            refreshed_reference(element, prefix, role, numeric, plot, book, budget)
                    {
                        out.push_str(&chart_xml[copied..from]);
                        out.push_str(&fresh);
                        copied = to;
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(_) => return None,
            _ => {}
        }
    }
    (copied > 0).then(|| {
        out.push_str(&chart_xml[copied..]);
        out
    })
}

/// `<c:plotVisOnly>`: cells of hidden rows and columns are not plotted, which
/// is also what a part that states nothing gets.
fn plots_visible_cells_only(xml: &str, prefix: &str) -> bool {
    xml.find(&format!("<{prefix}plotVisOnly"))
        .and_then(|at| xml[at..].split_once('>'))
        .is_none_or(|(tag, _)| !tag.contains("\"0\"") && !tag.contains("\"false\""))
}

/// What a chart says of how all its references are read.
#[derive(Clone, Copy)]
struct PlotRules {
    pivot: bool,
    visible_only: bool,
}

/// The `c:numRef`/`c:strRef` written again over its cells, or `None` when its
/// cache already says what they say or they cannot be read.
fn refreshed_reference(
    element: &str,
    prefix: &str,
    role: Role,
    numeric: bool,
    PlotRules {
        pivot,
        visible_only,
    }: PlotRules,
    book: &umya_spreadsheet::Spreadsheet,
    budget: &mut CacheBudget,
) -> Option<String> {
    let kept: Option<CachedPoints> = cached_points(element, prefix);
    if pivot && kept.is_some() {
        return None;
    }
    let formula: String = element_text(element, &format!("{prefix}f"))?;
    let range: ReferencedRange = named_range(book, &formula, budget)?;
    budget.spend(&range.cells);
    // A formula nothing worked out a value for: what was plotted last is
    // nearer than nothing.
    if kept.is_some() && range.has_unknown {
        return None;
    }
    let count: usize = range.cells.len();
    let mut cells: Vec<Option<ReferencedCell>> = range
        .cells
        .into_iter()
        .zip(range.hidden)
        .filter(|(_, hidden)| role == Role::Name || !visible_only || !hidden)
        .map(|(cell, _)| cell)
        .collect();
    // Categories hidden to the last one leave the points without labels.
    if cells.is_empty() && role == Role::Categories {
        cells.resize_with(count, || None);
    }
    let numeric: bool = numeric
        && !(role == Role::Categories
            && cells
                .iter()
                .any(|cell| cell.as_ref().is_some_and(|cell| cell.is_text)));
    let points: Vec<Option<String>> = cells
        .iter()
        .map(|cell| {
            let cell = cell.as_ref()?;
            if !numeric {
                return Some(cell.formatted.chars().take(LONGEST_TEXT).collect());
            }
            match cell.raw.trim().parse::<f64>() {
                Ok(value) if value.is_finite() => Some(cell.raw.trim().to_string()),
                // Text and every error but #N/A plot as zero.
                _ if role == Role::Values => match cell.raw.trim() {
                    "TRUE" if !cell.is_text => Some("1".to_string()),
                    "#N/A" if !cell.is_text => None,
                    _ => Some("0".to_string()),
                },
                _ => None,
            }
        })
        .collect();
    // The first cell's format is the series'; Excel labels each other point
    // in its own cell's.
    let format_of = |cell: &Option<ReferencedCell>| -> Option<String> {
        cell.as_ref()
            .map(|cell| cell.format_code.clone().unwrap_or("General".to_string()))
    };
    let format_code: String = cells
        .iter()
        .find_map(format_of)
        .unwrap_or("General".to_string());
    let own_format = |index: usize| -> Option<String> {
        format_of(&cells[index]).filter(|code| *code != format_code)
    };
    if let Some(kept) = &kept
        && kept.numeric == numeric
        && kept.agree_with(&points)
        && (role != Role::Values
            || !numeric
            || (kept.format_code == format_code
                && (0..points.len())
                    .all(|index| kept.point_formats.get(&index).cloned() == own_format(index))))
    {
        return None;
    }
    let (kind, cache) = if numeric {
        ("numRef", "numCache")
    } else {
        ("strRef", "strCache")
    };
    let mut out = format!(
        "<{prefix}{kind}><{prefix}f>{}</{prefix}f><{prefix}{cache}>",
        escape(&formula)
    );
    if numeric {
        let _ = write!(
            out,
            "<{prefix}formatCode>{}</{prefix}formatCode>",
            escape(&format_code)
        );
    }
    let _ = write!(out, "<{prefix}ptCount val=\"{}\"/>", points.len());
    for (index, point) in points.iter().enumerate() {
        if let Some(value) = point {
            let own: String = own_format(index)
                .filter(|_| numeric)
                .map(|code| format!(" formatCode=\"{}\"", escape(&code)))
                .unwrap_or_default();
            let _ = write!(
                out,
                "<{prefix}pt idx=\"{index}\"{own}><{prefix}v>{}</{prefix}v></{prefix}pt>",
                escape(value)
            );
        }
    }
    let _ = write!(out, "</{prefix}{cache}></{prefix}{kind}>");
    Some(out)
}

/// What a reference's own cache holds.
struct CachedPoints {
    numeric: bool,
    count: usize,
    points: BTreeMap<usize, String>,
    /// The series' number format, and those of the points that differ.
    format_code: String,
    point_formats: BTreeMap<usize, String>,
}

impl CachedPoints {
    /// Whether the cache says what the cells say: as many points, each the
    /// same number or the same text.
    fn agree_with(&self, fresh: &[Option<String>]) -> bool {
        self.count == fresh.len()
            && fresh.iter().enumerate().all(|(index, new)| {
                let old = self.points.get(&index).map(|value| value.trim());
                if !self.numeric {
                    return old.unwrap_or_default() == new.as_deref().unwrap_or_default().trim();
                }
                let number = |text: Option<&str>| {
                    text.and_then(|text| text.trim().parse::<f64>().ok())
                        .filter(|value| value.is_finite())
                };
                match (number(old), number(new.as_deref())) {
                    (Some(old), Some(new)) => {
                        (old - new).abs() <= 1e-9 * old.abs().max(new.abs()).max(1e-300)
                    }
                    (None, None) => true,
                    _ => false,
                }
            })
    }
}

/// The cache inside a reference, or `None` where it has none.
fn cached_points(element: &str, prefix: &str) -> Option<CachedPoints> {
    use quick_xml::events::Event;
    let numeric = element.contains(&format!("<{prefix}numCache"));
    if !numeric && !element.contains(&format!("<{prefix}strCache")) {
        return None;
    }
    let mut kept = CachedPoints {
        numeric,
        count: 0,
        points: BTreeMap::new(),
        format_code: element_text(element, &format!("{prefix}formatCode"))
            .unwrap_or("General".to_string()),
        point_formats: BTreeMap::new(),
    };
    let mut index: Option<usize> = None;
    let mut in_value = false;
    let mut reader = quick_xml::Reader::from_str(element);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"ptCount" => {
                    kept.count = crate::parser::xml_util::get_attr_str(e, b"val")
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(0);
                }
                b"pt" => {
                    index = crate::parser::xml_util::get_attr_str(e, b"idx")
                        .and_then(|value| value.parse().ok());
                    if let Some(index) = index
                        && let Some(code) = crate::parser::xml_util::get_attr_str(e, b"formatCode")
                        && code != kept.format_code
                    {
                        kept.point_formats.insert(index, code);
                    }
                }
                b"v" => in_value = true,
                _ => {}
            },
            Ok(Event::End(ref e)) => {
                if e.local_name().as_ref() == b"v" {
                    in_value = false;
                }
            }
            Ok(Event::Text(ref text)) if in_value => {
                if let Some(index) = index {
                    kept.points
                        .entry(index)
                        .or_default()
                        .push_str(&String::from_utf8_lossy(text));
                }
            }
            Ok(Event::GeneralRef(ref name)) if in_value => {
                if let Some(index) = index {
                    let entity = format!("&{};", String::from_utf8_lossy(name));
                    let text = quick_xml::escape::unescape(&entity)
                        .map(|text| text.into_owned())
                        .unwrap_or(entity);
                    kept.points.entry(index).or_default().push_str(&text);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    Some(kept)
}

/// The prefix the part's root element is written with: `c:` for
/// `<c:chartSpace>`, empty for an unprefixed one.
fn chart_namespace_prefix(xml: &str) -> Option<&str> {
    let root = xml.find("chartSpace")?;
    let open = xml[..root].rfind('<')?;
    let prefix = &xml[open + 1..root];
    (prefix.is_empty() || prefix.ends_with(':')).then_some(prefix)
}

/// The text of the first `<name>…</name>` in `body`, unescaped.
fn element_text(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let start = body.find(&open)? + open.len();
    let end = start + body[start..].find(&format!("</{name}>"))?;
    let text = body[start..end].trim();
    (!text.is_empty()).then(|| {
        text.replace("&apos;", "'")
            .replace("&quot;", "\"")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
    })
}

/// One referenced cell: its value as stored, as printed, and the number
/// format it prints through.
pub(super) struct ReferencedCell {
    pub(super) raw: String,
    pub(super) formatted: String,
    pub(super) format_code: Option<String>,
    /// The cell holds a string rather than a number, a boolean or an error.
    is_text: bool,
}

/// The cells of a reference, and which of them sit in a hidden row or column.
struct ReferencedRange {
    cells: Vec<Option<ReferencedCell>>,
    hidden: Vec<bool>,
    /// Whether one is a formula the file stores no result for.
    has_unknown: bool,
}

/// The range `formula` names, itself or through a defined name
/// (`Sheet1!Sales`, `Book1.xlsx!Sales`).
fn named_range(
    book: &umya_spreadsheet::Spreadsheet,
    formula: &str,
    room: &CacheBudget,
) -> Option<ReferencedRange> {
    if let Some(range) = referenced_range(book, formula, room) {
        return Some(range);
    }
    let name: &str = formula
        .rsplit_once('!')
        .map_or(formula, |(_, name)| name)
        .trim();
    let address: String = super::chartex::resolve_name(book, name);
    (address != name)
        .then(|| referenced_range(book, &address, room))
        .flatten()
}

/// The cells a `Sheet!$A$1:$A$5` formula names, in order, or `None` when the
/// formula is anything else (a union, a defined name, a 2-D block, another
/// workbook) or names a sheet the book does not have.
pub(super) fn referenced_cells(
    book: &umya_spreadsheet::Spreadsheet,
    formula: &str,
) -> Option<Vec<Option<ReferencedCell>>> {
    referenced_range(book, formula, &CacheBudget::default()).map(|range| range.cells)
}

/// A sheet's last row.
const LAST_ROW: u32 = 1_048_576;
/// The most cells one reference is read for.
const LONGEST_RANGE: usize = 100_000;
/// The longest text a chart takes from a cell.
const LONGEST_TEXT: usize = 255;

/// `None` too for a range that asks for more than `room` has left, found
/// before its cells are read and while their text is.
fn referenced_range(
    book: &umya_spreadsheet::Spreadsheet,
    formula: &str,
    room: &CacheBudget,
) -> Option<ReferencedRange> {
    let (sheet_part, range) = formula.trim().rsplit_once('!')?;
    let sheet_name = match sheet_part.strip_prefix('\'') {
        Some(quoted) => quoted.strip_suffix('\'')?.replace("''", "'"),
        None => sheet_part.to_string(),
    };
    if sheet_name.contains('[') || range.contains(',') {
        return None;
    }
    let (first, last) = match range.split_once(':') {
        Some((first, last)) => (cell_position(first)?, cell_position(last)?),
        None => {
            let only = cell_position(range)?;
            (only, only)
        }
    };
    let (col_lo, col_hi) = (first.0.min(last.0), first.0.max(last.0));
    let (row_lo, row_hi) = (first.1.min(last.1), first.1.max(last.1));
    if col_lo != col_hi && row_lo != row_hi {
        return None;
    }
    let sheet = book.get_sheet_by_name(&sheet_name)?;
    // Nothing past the sheet's highest row holds a cell: a whole-column
    // reference reads the rows in use. A shorter one plots its blank rows.
    let row_hi = if row_hi >= LAST_ROW {
        row_hi.min(sheet.get_highest_row().max(row_lo))
    } else {
        row_hi
    };
    // A series that ends on its table's totals row stops short of it. One
    // that runs on past the table plots it.
    let ends_in_totals = sheet.get_tables().iter().any(|table| {
        let (start, end) = table.get_area();
        *table.get_totals_row_count() > 0
            && *end.get_row_num() == row_hi
            && (*start.get_col_num()..=*end.get_col_num()).contains(&col_lo)
    });
    let row_hi = if ends_in_totals && row_lo < row_hi {
        row_hi - 1
    } else {
        row_hi
    };
    let size = (u64::from(col_hi) + 1).saturating_sub(u64::from(col_lo))
        * (u64::from(row_hi) + 1).saturating_sub(u64::from(row_lo));
    if size > room.cells.min(LONGEST_RANGE) as u64 {
        return None;
    }
    let mut cells = Vec::new();
    let mut hidden = Vec::new();
    let mut has_unknown = false;
    let mut text_bytes: usize = 0;
    for col in col_lo..=col_hi {
        let column_hidden = sheet
            .get_column_dimension_by_number(&col)
            .is_some_and(|column| *column.get_hidden());
        for row in row_lo..=row_hi {
            hidden.push(
                column_hidden
                    || sheet
                        .get_row_dimension(&row)
                        .is_some_and(|row| *row.get_hidden()),
            );
            cells.push(sheet.get_cell((col, row)).and_then(|cell| {
                let raw = cell.get_value().to_string();
                // An empty string is text, not a blank cell.
                let is_text: bool = cell.get_data_type() == "s";
                if raw.is_empty() && !is_text {
                    has_unknown |= cell.is_formula();
                    return None;
                }
                let format_code = cell
                    .get_style()
                    .get_number_format()
                    .map(|format| format.get_format_code().to_string())
                    .filter(|code| !code.is_empty() && !code.eq_ignore_ascii_case("General"));
                let formatted: String = cell.get_formatted_value();
                text_bytes += formatted.len();
                Some(ReferencedCell {
                    formatted,
                    raw,
                    format_code,
                    is_text,
                })
            }));
            if text_bytes > room.text_bytes {
                return None;
            }
        }
    }
    Some(ReferencedRange {
        cells,
        hidden,
        has_unknown,
    })
}

/// `$B$12` (dollars optional) as a 1-based `(column, row)`.
pub(super) fn cell_position(reference: &str) -> Option<(u32, u32)> {
    let reference = reference.replace('$', "");
    let split = reference.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = reference.split_at(split);
    if letters.is_empty() || letters.len() > 3 || !letters.chars().all(|c| c.is_ascii_alphabetic())
    {
        return None;
    }
    let col = letters.chars().fold(0u32, |acc, c| {
        acc * 26 + (c.to_ascii_uppercase() as u32 - 'A' as u32 + 1)
    });
    let row: u32 = digits.parse().ok().filter(|row| *row > 0)?;
    // Past the worksheet's last row or column is no cell.
    (row <= 1_048_576 && col <= 16_384).then_some((col, row))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A chart over whole columns (`$A$1:$A$1048576`) reads the rows that
    /// hold cells, not a million blanks; a reference past the sheet's last
    /// row or column names no cells at all.
    #[test]
    fn referenced_rows_stop_at_the_sheet_and_its_last_row() {
        let mut book = umya_spreadsheet::new_file();
        let sheet = book.get_sheet_mut(&0).unwrap();
        for row in 1..=3u32 {
            sheet
                .get_cell_mut((1, row))
                .set_value_number(f64::from(row));
        }
        let cells = referenced_cells(&book, "Sheet1!$A$1:$A$1048576").expect("cells");
        assert_eq!(cells.len(), 3);
        assert!(cells.iter().all(Option::is_some));
        assert!(referenced_cells(&book, "Sheet1!$A$1:$A$1048577").is_none());
        assert!(referenced_cells(&book, "Sheet1!$XFE$1").is_none());
        let short = referenced_cells(&book, "Sheet1!$A$2:$A$3").expect("cells");
        assert_eq!(short.len(), 2);
    }

    /// A formula that returns an empty string plots as zero, as text does.
    #[test]
    fn a_formulas_empty_string_plots_as_zero() {
        let mut book = book();
        let sheet = book.get_sheet_mut(&0).unwrap();
        let value = sheet.get_cell_mut((2, 3)).get_cell_value_mut();
        value.set_value_string("");
        value.set_formula("IF(A1=1,1,\"\")");
        let fresh = refreshed(CHART, &book).expect("a new cache");
        assert!(
            fresh.contains(r#"<c:pt idx="1"><c:v>0</c:v></c:pt>"#),
            "{fresh}"
        );
    }

    fn refreshed(xml: &str, book: &umya_spreadsheet::Spreadsheet) -> Option<String> {
        refresh_chart_caches(xml, book, &mut CacheBudget::default())
    }

    const CHART: &str = r#"<c:chartSpace><c:chart><c:ser><c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Units</c:v></c:pt></c:strCache></c:strRef></c:tx><c:val><c:numRef><c:f>Sheet1!$B$2:$B$4</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt><c:pt idx="2"><c:v>3</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser><c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#;

    fn book() -> umya_spreadsheet::Spreadsheet {
        let mut book = umya_spreadsheet::new_file();
        let sheet = book.get_sheet_mut(&0).unwrap();
        sheet.get_cell_mut((2, 1)).set_value_string("Units");
        for row in 2..=4u32 {
            sheet
                .get_cell_mut((2, row))
                .set_value_number(f64::from(row) - 1.0);
        }
        book
    }

    /// A formula without a stored result says nothing of what it plots.
    #[test]
    fn a_formula_without_a_result_leaves_the_cache() {
        let mut book = book();
        let value = (book.get_sheet_mut(&0).unwrap())
            .get_cell_mut((2, 3))
            .get_cell_value_mut();
        value.set_blank();
        value.set_formula("NOSUCH()");
        assert!(refreshed(CHART, &book).is_none());
    }

    /// Once the workbook's charts have read as much as they may, the rest
    /// keep their caches.
    #[test]
    fn a_spent_budget_leaves_the_caches() {
        let mut book = book();
        (book.get_sheet_mut(&0).unwrap())
            .get_cell_mut((2, 3))
            .set_value_number(9.0);
        assert!(refreshed(CHART, &book).is_some());
        let mut budget = CacheBudget {
            cells: 1,
            ..CacheBudget::default()
        };
        assert!(refresh_chart_caches(CHART, &book, &mut budget).is_none());
        // The name's one cell fits; the three values then do not.
        assert_eq!(budget.cells, 0);
        let mut two = CacheBudget {
            cells: 3,
            ..CacheBudget::default()
        };
        assert!(refresh_chart_caches(CHART, &book, &mut two).is_none());
        assert_eq!(two.cells, 2, "a range past the budget is not read");
        let room = CacheBudget {
            text_bytes: 2,
            ..CacheBudget::default()
        };
        assert!(referenced_range(&book, "Sheet1!$B$2:$B$4", &room).is_none());
    }

    /// A number that labels a point is read again too, as its cell prints it.
    #[test]
    fn a_number_cached_as_text_follows_its_cell() {
        let mut book = book();
        let sheet = book.get_sheet_mut(&0).unwrap();
        sheet.get_cell_mut((5, 1)).set_value_number(2025.0);
        let names = |cached: &str| {
            format!(
                r#"<c:chartSpace><c:ser><c:tx><c:strRef><c:f>Sheet1!$E$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{cached}</c:v></c:pt></c:strCache></c:strRef></c:tx></c:ser></c:chartSpace>"#
            )
        };
        let fresh = refreshed(&names("2024"), &book).expect("a new cache");
        assert!(fresh.contains("<c:v>2025</c:v>"), "{fresh}");
        assert!(refreshed(&names("2025"), &book).is_none());
    }

    /// A cache that says what the cells say is left as Excel wrote it.
    #[test]
    fn a_cache_that_matches_its_cells_stands() {
        assert!(refreshed(CHART, &book()).is_none());
    }

    /// Excel prints a series in its cells' number formats, not the cache's.
    #[test]
    fn a_stale_number_format_gives_way_to_the_cells() {
        let mut book = book();
        let sheet = book.get_sheet_mut(&0).unwrap();
        for (row, code) in [(2u32, "#,##0"), (3, "#,##0"), (4, "0.00")] {
            sheet
                .get_style_mut((2, row))
                .get_number_format_mut()
                .set_format_code(code);
        }
        let fresh = refreshed(CHART, &book).expect("a new cache");
        assert!(
            fresh.contains("<c:formatCode>#,##0</c:formatCode>"),
            "{fresh}"
        );
        assert!(
            fresh.contains(r##"<c:pt idx="2" formatCode="0.00"><c:v>3</c:v>"##),
            "{fresh}"
        );
        assert!(refreshed(&fresh, &book).is_none());
    }

    /// The points of a hidden row leave the series, unless the chart plots
    /// hidden cells; a hidden heading still names it.
    #[test]
    fn hidden_rows_are_not_plotted() {
        let mut book = book();
        let sheet = book.get_sheet_mut(&0).unwrap();
        for row in [1u32, 3] {
            sheet.get_row_dimension_mut(&row).set_hidden(true);
        }
        let fresh = refreshed(CHART, &book).expect("a new cache");
        assert!(fresh.contains(
            r#"<c:ptCount val="2"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>3</c:v>"#
        ));
        assert!(fresh.contains("<c:v>Units</c:v>"));
        let all = CHART.replace(r#"plotVisOnly val="1""#, r#"plotVisOnly val="0""#);
        assert!(refreshed(&all, &book).is_none());
    }

    /// Excel leaves a table's totals row out of a series that covers it and
    /// the rows above it.
    #[test]
    fn a_tables_totals_row_is_not_plotted() {
        let mut book = book();
        let mut table = umya_spreadsheet::structs::Table::new("Sales", ("B1", "B4"));
        table.set_totals_row_count(1);
        book.get_sheet_mut(&0).unwrap().add_table(table);
        let fresh = refreshed(CHART, &book).expect("a new cache");
        assert!(fresh.contains(r#"<c:ptCount val="2"/>"#), "{fresh}");
        // A series that runs on past the table plots the row, and the blank
        // one after it.
        let past = CHART.replace("$B$2:$B$4", "$B$2:$B$5");
        let fresh = refreshed(&past, &book).expect("a new cache");
        assert!(fresh.contains(r#"<c:ptCount val="4"/>"#), "{fresh}");
        assert!(fresh.contains(r#"<c:pt idx="2"><c:v>3</c:v>"#), "{fresh}");
    }

    /// Excel takes the first 255 characters of a cell's text.
    #[test]
    fn a_long_name_is_cut() {
        let mut book = book();
        let sheet = book.get_sheet_mut(&0).unwrap();
        sheet.get_cell_mut((2, 1)).set_value_string("n".repeat(300));
        let fresh = refreshed(CHART, &book).expect("a new cache");
        assert!(fresh.contains(&format!("<c:v>{}</c:v>", "n".repeat(255))));
    }
}
