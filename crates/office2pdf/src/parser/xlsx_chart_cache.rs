//! Chart series whose `c:numRef`/`c:strRef` carries only the `c:f` formula
//! and no cache.
//!
//! Excel writes a cache beside every reference, but other writers (openpyxl,
//! for one) leave it out, and Excel then reads the values from the cells the
//! formula names. The chart parser reads caches only, so such a chart had no
//! data at all. Here a cache is built from the workbook's cells and written
//! into the chart part before it is parsed.

use std::fmt::Write as _;

/// The chart part with a cache filled in for each reference that has none
/// and names a range of `book`'s cells, or `None` when nothing needed one.
pub(super) fn fill_missing_chart_caches(
    chart_xml: &str,
    book: &umya_spreadsheet::Spreadsheet,
) -> Option<String> {
    let prefix: &str = chart_namespace_prefix(chart_xml)?;
    let mut xml: String = chart_xml.to_string();
    let mut changed = false;
    for (kind, cache) in [("numRef", "numCache"), ("strRef", "strCache")] {
        let open = format!("<{prefix}{kind}>");
        let close = format!("</{prefix}{kind}>");
        let mut search_from = 0usize;
        while let Some(found) = xml[search_from..].find(&open) {
            let start = search_from + found;
            let Some(body_end) = xml[start..].find(&close).map(|end| start + end) else {
                break;
            };
            search_from = body_end + close.len();
            let body = &xml[start + open.len()..body_end];
            if body.contains(cache) {
                continue;
            }
            let Some(formula) = element_text(body, &format!("{prefix}f")) else {
                continue;
            };
            let Some(cells) = referenced_cells(book, &formula) else {
                continue;
            };
            let built = build_cache(prefix, cache, &cells, kind == "numRef");
            xml.insert_str(body_end, &built);
            search_from += built.len();
            changed = true;
        }
    }
    changed.then_some(xml)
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
}

/// The cells a `Sheet!$A$1:$A$5` formula names, in order, or `None` when the
/// formula is anything else (a union, a defined name, a 2-D block, another
/// workbook) or names a sheet the book does not have.
pub(super) fn referenced_cells(
    book: &umya_spreadsheet::Spreadsheet,
    formula: &str,
) -> Option<Vec<Option<ReferencedCell>>> {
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
    // reference reads the rows in use.
    let row_hi = row_hi.min(sheet.get_highest_row().max(row_lo));
    let mut cells = Vec::new();
    for col in col_lo..=col_hi {
        for row in row_lo..=row_hi {
            cells.push(sheet.get_cell((col, row)).and_then(|cell| {
                let raw = cell.get_value().to_string();
                if raw.is_empty() {
                    return None;
                }
                let format_code = cell
                    .get_style()
                    .get_number_format()
                    .map(|format| format.get_format_code().to_string())
                    .filter(|code| !code.is_empty() && !code.eq_ignore_ascii_case("General"));
                Some(ReferencedCell {
                    formatted: cell.get_formatted_value(),
                    raw,
                    format_code,
                })
            }));
            if cells.len() > 100_000 {
                return None;
            }
        }
    }
    Some(cells)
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

fn build_cache(
    prefix: &str,
    cache: &str,
    cells: &[Option<ReferencedCell>],
    numeric: bool,
) -> String {
    let mut out = format!("<{prefix}{cache}>");
    if numeric {
        let code = cells
            .iter()
            .flatten()
            .find_map(|cell| cell.format_code.as_deref())
            .unwrap_or("General");
        let _ = write!(
            out,
            "<{prefix}formatCode>{}</{prefix}formatCode>",
            escape(code)
        );
    }
    let _ = write!(out, "<{prefix}ptCount val=\"{}\"/>", cells.len());
    for (index, cell) in cells.iter().enumerate() {
        let Some(cell) = cell else { continue };
        let value = if numeric {
            match cell.raw.trim().parse::<f64>() {
                Ok(value) if value.is_finite() => cell.raw.trim().to_string(),
                _ => continue,
            }
        } else {
            cell.formatted.clone()
        };
        let _ = write!(
            out,
            "<{prefix}pt idx=\"{index}\"><{prefix}v>{}</{prefix}v></{prefix}pt>",
            escape(&value)
        );
    }
    let _ = write!(out, "</{prefix}{cache}>");
    out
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
}
