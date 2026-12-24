//! The worksheet functions the recalculation models (issue #2623).
//!
//! Each follows Excel's documented behaviour for the cases a printed
//! workbook needs. A function not listed here is not modelled: the formula
//! keeps its cached value. Volatile functions (`NOW`, `TODAY`, `RAND`,
//! `OFFSET`, `INDIRECT`, `CELL`, `INFO`) are deliberately absent, since the
//! value Excel prints for them depends on the moment and place of printing.

use super::formula::{Expr, XlError};
use super::{
    Arg, Context, Engine, Eval, Grid, Stop, Value, compare_values, finite, parse_number_text,
    round_significant, to_bool, to_number, to_text,
};

/// Bail out of a function with an Excel error value.
macro_rules! try_xl {
    ($expr:expr) => {
        match $expr {
            Ok(value) => value,
            Err(error) => return Ok(Value::Error(error)),
        }
    };
}

pub(super) fn call(
    engine: &mut Engine,
    name: &str,
    arguments: &[Expr],
    context: &Context,
) -> Eval<Value> {
    // Conditional functions evaluate only the branch they take.
    match name {
        "IF" => return if_function(engine, arguments, context),
        "SUBTOTAL" => return super::more::subtotal(engine, arguments, context),
        "IFERROR" | "IFNA" => {
            let [value, fallback] = arguments else {
                return Err(Stop::Unsupported);
            };
            let value: Value = engine.scalar(value, context)?;
            let caught: bool = match &value {
                Value::Error(XlError::Na) => true,
                Value::Error(_) => name == "IFERROR",
                _ => false,
            };
            return if caught {
                missing_as_zero(engine, fallback, context)
            } else {
                Ok(value)
            };
        }
        _ => {}
    }
    if is_foreign_add_in(name) {
        // An add-in's function Excel has no counterpart for.
        return Ok(Value::Error(XlError::Name));
    }
    if name == "ROW" || name == "COLUMN" {
        return Ok(Value::Number(f64::from(match arguments.first() {
            None => {
                if name == "ROW" {
                    context.cell.1
                } else {
                    context.cell.0
                }
            }
            Some(Expr::Reference(reference)) => {
                let (_, column, row, _, _) = engine.rectangle(reference, context)?;
                if name == "ROW" { row } else { column }
            }
            Some(_) => return Err(Stop::Unsupported),
        })));
    }
    let mut args: Vec<Arg> = arguments
        .iter()
        .map(|argument| engine.arg(argument, context))
        .collect::<Eval<Vec<Arg>>>()?;
    // These skip text and booleans in a referenced cell as in a range: Excel
    // gives `SUM(A1,B1)` the numbers among A1 and B1, where a typed `"x"` or
    // `TRUE` argument is coerced (issue #2685).
    if matches!(
        name,
        "SUM" | "PRODUCT" | "AVERAGE" | "MEDIAN" | "MIN" | "MAX" | "COUNT" | "AND" | "OR" | "XOR"
    ) {
        for (argument, expr) in args.iter_mut().zip(arguments) {
            if let (Arg::Scalar(value), Expr::Reference(reference)) = (&*argument, expr)
                && reference.to.is_none()
            {
                *argument = Arg::Range(Grid {
                    rows: 1,
                    columns: 1,
                    values: vec![value.clone()],
                    origin: context.cell,
                    end: context.cell,
                });
            }
        }
    }
    let missing: Vec<bool> = arguments
        .iter()
        .map(|argument| matches!(argument, Expr::Missing))
        .collect();
    let scalar = |index: usize| -> Option<Value> {
        args.get(index).map(|argument| match argument {
            Arg::Scalar(value) => value.clone(),
            Arg::Range(grid) => super::intersect(grid, context.cell),
        })
    };
    let number = |index: usize| -> Option<Result<f64, XlError>> {
        scalar(index).map(|value| to_number(&value))
    };
    // An optional numeric argument: absent or left empty means `default`.
    let optional = |index: usize, default: f64| -> Result<f64, XlError> {
        if missing.get(index).copied().unwrap_or(true) {
            Ok(default)
        } else {
            number(index).unwrap_or(Ok(default))
        }
    };
    let count: usize = args.len();
    let need = |low: usize, high: usize| -> Eval<()> {
        if (low..=high).contains(&count) {
            Ok(())
        } else {
            Err(Stop::Unsupported)
        }
    };
    let value: Value = match name {
        "TRUE" => {
            need(0, 0)?;
            Value::Bool(true)
        }
        "FALSE" => {
            need(0, 0)?;
            Value::Bool(false)
        }
        "NA" => {
            need(0, 0)?;
            Value::Error(XlError::Na)
        }
        "PI" => {
            need(0, 0)?;
            Value::Number(std::f64::consts::PI)
        }
        "ISNUMBER" | "ISTEXT" | "ISNONTEXT" | "ISBLANK" | "ISLOGICAL" | "ISERROR" | "ISERR"
        | "ISNA" => {
            need(1, 1)?;
            let value: Value = scalar(0).ok_or(Stop::Unsupported)?;
            Value::Bool(match name {
                "ISNUMBER" => matches!(value, Value::Number(_)),
                "ISTEXT" => matches!(value, Value::Text(_)),
                "ISNONTEXT" => !matches!(value, Value::Text(_)),
                "ISBLANK" => matches!(value, Value::Blank),
                "ISLOGICAL" => matches!(value, Value::Bool(_)),
                "ISERROR" => matches!(value, Value::Error(_)),
                "ISERR" => matches!(value, Value::Error(error) if error != XlError::Na),
                _ => matches!(value, Value::Error(XlError::Na)),
            })
        }
        "NOT" => {
            need(1, 1)?;
            Value::Bool(!try_xl!(to_bool(&scalar(0).ok_or(Stop::Unsupported)?)))
        }
        "AND" | "OR" | "XOR" => {
            need(1, 255)?;
            let mut flags: Vec<bool> = Vec::new();
            for argument in &args {
                match argument {
                    Arg::Scalar(value) => flags.push(try_xl!(to_bool(value))),
                    Arg::Range(grid) => {
                        for value in &grid.values {
                            match value {
                                Value::Error(error) => return Ok(Value::Error(*error)),
                                Value::Bool(flag) => flags.push(*flag),
                                Value::Number(number) => flags.push(*number != 0.0),
                                _ => {}
                            }
                        }
                    }
                }
            }
            if flags.is_empty() {
                return Ok(Value::Error(XlError::Value));
            }
            Value::Bool(match name {
                "AND" => flags.iter().all(|flag| *flag),
                "OR" => flags.iter().any(|flag| *flag),
                _ => flags.iter().filter(|flag| **flag).count() % 2 == 1,
            })
        }
        "SUM" | "PRODUCT" | "AVERAGE" | "MIN" | "MAX" | "COUNT" | "COUNTA" | "COUNTBLANK" => {
            need(1, 255)?;
            aggregate(name, &args)
        }
        "MEDIAN" => {
            need(1, 255)?;
            let mut values: Vec<f64> = try_xl!(numbers_in(&args));
            if values.is_empty() {
                return Ok(Value::Error(XlError::Num));
            }
            values.sort_by(f64::total_cmp);
            let middle: usize = values.len() / 2;
            Value::Number(if values.len().is_multiple_of(2) {
                (values[middle - 1] + values[middle]) / 2.0
            } else {
                values[middle]
            })
        }
        "LARGE" | "SMALL" => {
            need(2, 2)?;
            let mut values: Vec<f64> = try_xl!(numbers_in(&args[..1]));
            let k: f64 = try_xl!(number(1).ok_or(Stop::Unsupported)?);
            if k < 1.0 || k > values.len() as f64 {
                return Ok(Value::Error(XlError::Num));
            }
            values.sort_by(f64::total_cmp);
            let k: usize = k.ceil() as usize;
            Value::Number(if name == "SMALL" {
                values[k - 1]
            } else {
                values[values.len() - k]
            })
        }
        "ROUND" | "ROUNDUP" | "ROUNDDOWN" => {
            need(2, 2)?;
            let value: f64 = try_xl!(number(0).ok_or(Stop::Unsupported)?);
            let digits: f64 = try_xl!(number(1).ok_or(Stop::Unsupported)?);
            finite(round(value, digits.trunc() as i32, name))
        }
        "INT" => {
            need(1, 1)?;
            Value::Number(try_xl!(number(0).ok_or(Stop::Unsupported)?).floor())
        }
        "TRUNC" => {
            need(1, 2)?;
            let value: f64 = try_xl!(number(0).ok_or(Stop::Unsupported)?);
            let digits: f64 = try_xl!(optional(1, 0.0));
            finite(round(value, digits.trunc() as i32, "ROUNDDOWN"))
        }
        "ABS" => {
            need(1, 1)?;
            Value::Number(try_xl!(number(0).ok_or(Stop::Unsupported)?).abs())
        }
        "SIGN" => {
            need(1, 1)?;
            let value: f64 = try_xl!(number(0).ok_or(Stop::Unsupported)?);
            Value::Number(if value > 0.0 {
                1.0
            } else if value < 0.0 {
                -1.0
            } else {
                0.0
            })
        }
        "SQRT" => {
            need(1, 1)?;
            let value: f64 = try_xl!(number(0).ok_or(Stop::Unsupported)?);
            if value < 0.0 {
                Value::Error(XlError::Num)
            } else {
                Value::Number(value.sqrt())
            }
        }
        "POWER" => {
            need(2, 2)?;
            let base: f64 = try_xl!(number(0).ok_or(Stop::Unsupported)?);
            let exponent: f64 = try_xl!(number(1).ok_or(Stop::Unsupported)?);
            finite(base.powf(exponent))
        }
        "ISEVEN" | "ISODD" => {
            need(1, 1)?;
            let value: f64 = try_xl!(number(0).ok_or(Stop::Unsupported)?);
            Value::Bool((value.trunc() % 2.0 == 0.0) == (name == "ISEVEN"))
        }
        "MOD" => {
            need(2, 2)?;
            let dividend: f64 = try_xl!(number(0).ok_or(Stop::Unsupported)?);
            let divisor: f64 = try_xl!(number(1).ok_or(Stop::Unsupported)?);
            if divisor == 0.0 {
                Value::Error(XlError::Div0)
            } else {
                Value::Number(dividend - divisor * (dividend / divisor).floor())
            }
        }
        "DATE" => {
            need(3, 3)?;
            let year: f64 = try_xl!(number(0).ok_or(Stop::Unsupported)?);
            let month: f64 = try_xl!(number(1).ok_or(Stop::Unsupported)?);
            let day: f64 = try_xl!(number(2).ok_or(Stop::Unsupported)?);
            let mut year: i64 = year.trunc() as i64;
            // Excel's years run 0..=9999; 0..1900 count from 1900.
            if !(0..=9999).contains(&year) {
                return Ok(Value::Error(XlError::Num));
            }
            if year < 1900 {
                year += 1900;
            }
            match dates::serial(
                year,
                month.trunc() as i64,
                day.trunc() as i64,
                engine.date1904,
            ) {
                Some(serial) => Value::Number(serial as f64),
                None => Value::Error(XlError::Num),
            }
        }
        "YEAR" | "MONTH" | "DAY" => {
            need(1, 1)?;
            let serial: f64 = try_xl!(number(0).ok_or(Stop::Unsupported)?);
            let Some((year, month, day)) = dates::civil(serial.floor() as i64, engine.date1904)
            else {
                return Ok(Value::Error(XlError::Num));
            };
            Value::Number(match name {
                "YEAR" => year,
                "MONTH" => month,
                _ => day,
            } as f64)
        }
        "EDATE" | "EOMONTH" => {
            need(2, 2)?;
            let start: f64 = try_xl!(number(0).ok_or(Stop::Unsupported)?);
            let months: f64 = try_xl!(number(1).ok_or(Stop::Unsupported)?);
            let Some((year, month, day)) = dates::civil(start.floor() as i64, engine.date1904)
            else {
                return Ok(Value::Error(XlError::Num));
            };
            let month: i64 = month.saturating_add(months.trunc() as i64);
            let serial: Option<i64> = if name == "EOMONTH" {
                dates::serial(year, month.saturating_add(1), 0, engine.date1904)
            } else {
                let last: i64 = dates::days_in_month(year, month);
                dates::serial(year, month, day.min(last), engine.date1904)
            };
            match serial {
                Some(serial) if serial >= 0 => Value::Number(serial as f64),
                _ => Value::Error(XlError::Num),
            }
        }
        "LEN" => {
            need(1, 1)?;
            let text: String = try_xl!(to_text(&scalar(0).ok_or(Stop::Unsupported)?));
            // Characters, as Windows Excel counts them: an emoji is one.
            Value::Number(text.chars().count() as f64)
        }
        "SEARCH" => {
            need(2, 3)?;
            let needle: String = try_xl!(to_text(&scalar(0).ok_or(Stop::Unsupported)?));
            let text: String = try_xl!(to_text(&scalar(1).ok_or(Stop::Unsupported)?));
            let start: f64 = try_xl!(optional(2, 1.0));
            let first: usize = start as usize;
            if first == 0 || first > text.chars().count() + 1 {
                return Ok(Value::Error(XlError::Value));
            }
            let budget: u64 = super::WORK_BUDGET.saturating_sub(engine.work);
            let (found, comparisons) = wildcard_find(
                &needle,
                &text,
                first - 1,
                budget * super::COMPARISONS_PER_CELL,
            );
            engine.work += comparisons / super::COMPARISONS_PER_CELL;
            if engine.work >= super::WORK_BUDGET {
                return Err(Stop::Unsupported);
            }
            match found {
                Some(position) => Value::Number(position as f64 + 1.0),
                None => Value::Error(XlError::Value),
            }
        }
        "LEFT" | "RIGHT" => {
            need(1, 2)?;
            let text: String = try_xl!(to_text(&scalar(0).ok_or(Stop::Unsupported)?));
            let length: f64 = try_xl!(optional(1, 1.0));
            if length < 0.0 {
                return Ok(Value::Error(XlError::Value));
            }
            let chars: Vec<char> = text.chars().collect();
            let length: usize = (length as usize).min(chars.len());
            Value::Text(if name == "LEFT" {
                chars[..length].iter().collect()
            } else {
                chars[chars.len() - length..].iter().collect()
            })
        }
        "MID" => {
            need(3, 3)?;
            let text: String = try_xl!(to_text(&scalar(0).ok_or(Stop::Unsupported)?));
            let start: f64 = try_xl!(number(1).ok_or(Stop::Unsupported)?);
            let length: f64 = try_xl!(number(2).ok_or(Stop::Unsupported)?);
            if start < 1.0 || length < 0.0 {
                return Ok(Value::Error(XlError::Value));
            }
            Value::Text(
                text.chars()
                    .skip(start as usize - 1)
                    .take(length as usize)
                    .collect(),
            )
        }
        "LOWER" | "UPPER" | "TRIM" => {
            need(1, 1)?;
            let text: String = try_xl!(to_text(&scalar(0).ok_or(Stop::Unsupported)?));
            Value::Text(match name {
                "LOWER" => text.to_lowercase(),
                "UPPER" => text.to_uppercase(),
                _ => text
                    .split(' ')
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" "),
            })
        }
        "REPT" => {
            need(2, 2)?;
            let text: String = try_xl!(to_text(&scalar(0).ok_or(Stop::Unsupported)?));
            let times: f64 = try_xl!(number(1).ok_or(Stop::Unsupported)?);
            if times < 0.0 || super::text_length(&text) as f64 * times > super::MAX_TEXT as f64 {
                return Ok(Value::Error(XlError::Value));
            }
            Value::Text(text.repeat(times as usize))
        }
        "CONCATENATE" | "CONCAT" => {
            need(1, 255)?;
            // Each part is measured before it is added, so a result past
            // the cell limit is never built.
            let mut parts: Vec<String> = Vec::new();
            for argument in &args {
                match argument {
                    Arg::Scalar(value) => parts.push(try_xl!(to_text(value))),
                    Arg::Range(grid) if name == "CONCAT" => {
                        for value in &grid.values {
                            parts.push(try_xl!(to_text(value)));
                        }
                    }
                    Arg::Range(grid) => {
                        parts.push(try_xl!(to_text(&super::intersect(grid, context.cell))));
                    }
                }
            }
            let length: usize = parts.iter().map(|part| super::text_length(part)).sum();
            if length > super::MAX_TEXT {
                return Ok(Value::Error(XlError::Value));
            }
            Value::Text(parts.concat())
        }
        "EFFECT" => {
            need(2, 2)?;
            let nominal: f64 = try_xl!(number(0).ok_or(Stop::Unsupported)?);
            let periods: f64 = try_xl!(number(1).ok_or(Stop::Unsupported)?).trunc();
            if nominal <= 0.0 || periods < 1.0 {
                return Ok(Value::Error(XlError::Num));
            }
            finite((1.0 + nominal / periods).powf(periods) - 1.0)
        }
        "PMT" | "NPER" | "PV" | "FV" => {
            need(3, 5)?;
            let first: f64 = try_xl!(number(0).ok_or(Stop::Unsupported)?);
            let second: f64 = try_xl!(number(1).ok_or(Stop::Unsupported)?);
            let third: f64 = try_xl!(number(2).ok_or(Stop::Unsupported)?);
            let fourth: f64 = try_xl!(optional(3, 0.0));
            let due: f64 = if try_xl!(optional(4, 0.0)) != 0.0 {
                1.0
            } else {
                0.0
            };
            finance(name, first, second, third, fourth, due)
        }
        "RATE" => {
            need(3, 6)?;
            let periods: f64 = try_xl!(number(0).ok_or(Stop::Unsupported)?);
            let payment: f64 = try_xl!(number(1).ok_or(Stop::Unsupported)?);
            let present: f64 = try_xl!(number(2).ok_or(Stop::Unsupported)?);
            let future: f64 = try_xl!(optional(3, 0.0));
            let due: f64 = if try_xl!(optional(4, 0.0)) != 0.0 {
                1.0
            } else {
                0.0
            };
            let guess: f64 = try_xl!(optional(5, 0.1));
            match rate(periods, payment, present, future, due, guess) {
                Some(rate) => Value::Number(rate),
                None => Value::Error(XlError::Num),
            }
        }
        "INDEX" => {
            need(2, 3)?;
            let row: f64 = try_xl!(number(1).ok_or(Stop::Unsupported)?);
            let column: f64 = try_xl!(optional(2, 0.0));
            let grid: Grid = match &args[0] {
                Arg::Range(grid) => grid.clone(),
                Arg::Scalar(value) => Grid {
                    rows: 1,
                    columns: 1,
                    values: vec![value.clone()],
                    origin: (1, 1),
                    end: (1, 1),
                },
            };
            let (row, column) = (row.trunc(), column.trunc());
            if row < 0.0 || column < 0.0 {
                return Ok(Value::Error(XlError::Value));
            }
            // One index into a single row or column picks along it.
            let (row, column) = if count == 2 && grid.rows == 1 {
                (1.0, row)
            } else if count == 2 {
                (row, 1.0)
            } else {
                (row, column)
            };
            if row == 0.0 || column == 0.0 {
                // A whole row or column of the range: not modelled.
                return Err(Stop::Unsupported);
            }
            match grid.get(row as usize - 1, column as usize - 1) {
                Some(value) => value.clone(),
                None => Value::Error(XlError::Ref),
            }
        }
        "VLOOKUP" | "HLOOKUP" => {
            need(3, 4)?;
            let wanted: Value = scalar(0).ok_or(Stop::Unsupported)?;
            if let Value::Error(error) = wanted {
                return Ok(Value::Error(error));
            }
            let Arg::Range(table) = &args[1] else {
                return Err(Stop::Unsupported);
            };
            let index: f64 = try_xl!(number(2).ok_or(Stop::Unsupported)?).trunc();
            let approximate: bool = if missing.get(3).copied().unwrap_or(true) {
                true
            } else {
                try_xl!(to_bool(&scalar(3).ok_or(Stop::Unsupported)?))
            };
            let vertical: bool = name == "VLOOKUP";
            let keys: usize = if vertical { table.rows } else { table.columns };
            let width: usize = if vertical { table.columns } else { table.rows };
            if index < 1.0 {
                return Ok(Value::Error(XlError::Value));
            }
            if index as usize > width {
                return Ok(Value::Error(XlError::Ref));
            }
            let key_at = |position: usize| {
                if vertical {
                    table.get(position, 0)
                } else {
                    table.get(0, position)
                }
            };
            let full_keys: usize = if vertical {
                table.full_rows()
            } else {
                table.full_columns()
            };
            let found: Option<usize> = lookup_position(
                &wanted,
                keys,
                full_keys,
                key_at,
                if approximate { 1 } else { 0 },
            );
            match found {
                Some(position) => {
                    let value: Option<&Value> = if vertical {
                        table.get(position, index as usize - 1)
                    } else {
                        table.get(index as usize - 1, position)
                    };
                    value.cloned().unwrap_or(Value::Blank)
                }
                None => Value::Error(XlError::Na),
            }
        }
        "MATCH" => {
            need(2, 3)?;
            let wanted: Value = scalar(0).ok_or(Stop::Unsupported)?;
            if let Value::Error(error) = wanted {
                return Ok(Value::Error(error));
            }
            let Arg::Range(range) = &args[1] else {
                return Err(Stop::Unsupported);
            };
            if range.rows != 1 && range.columns != 1 {
                return Ok(Value::Error(XlError::Na));
            }
            let kind: f64 = try_xl!(optional(2, 1.0));
            let kind: i32 = if kind > 0.0 {
                1
            } else if kind < 0.0 {
                -1
            } else {
                0
            };
            let full_count: usize = if range.rows == 1 {
                range.full_columns()
            } else {
                range.full_rows()
            };
            match lookup_position(
                &wanted,
                range.values.len(),
                full_count,
                |position| range.values.get(position),
                kind,
            ) {
                Some(position) => Value::Number((position + 1) as f64),
                None => Value::Error(XlError::Na),
            }
        }
        "COUNTIF" | "SUMIF" | "AVERAGEIF" => {
            need(2, 3)?;
            let Arg::Range(range) = &args[0] else {
                return Err(Stop::Unsupported);
            };
            let criterion: Criterion = Criterion::new(&scalar(1).ok_or(Stop::Unsupported)?);
            let sum_range: &Grid = match args.get(2) {
                Some(Arg::Range(grid)) => grid,
                Some(Arg::Scalar(_)) => return Err(Stop::Unsupported),
                None => range,
            };
            conditional(name, &[(range, criterion)], sum_range)
        }
        "COUNTIFS" | "SUMIFS" | "AVERAGEIFS" | "MINIFS" | "MAXIFS" => {
            let pairs_start: usize = usize::from(name != "COUNTIFS");
            if count < pairs_start + 2 || !(count - pairs_start).is_multiple_of(2) {
                return Err(Stop::Unsupported);
            }
            let mut pairs: Vec<(&Grid, Criterion)> = Vec::new();
            for pair in (pairs_start..count).step_by(2) {
                let Arg::Range(range) = &args[pair] else {
                    return Err(Stop::Unsupported);
                };
                pairs.push((
                    range,
                    Criterion::new(&scalar(pair + 1).ok_or(Stop::Unsupported)?),
                ));
            }
            let sum_range: &Grid = match (pairs_start, args.first()) {
                (1, Some(Arg::Range(grid))) => grid,
                (1, _) => return Err(Stop::Unsupported),
                _ => pairs[0].0,
            };
            let base: &str = &name[..name.len() - 1];
            conditional(base, &pairs, sum_range)
        }
        _ if super::more::NAMES.contains(&name) => {
            return super::more::call(engine.date1904, name, &args, &missing, context);
        }
        _ => {
            return Err(Stop::Unsupported);
        }
    };
    Ok(value)
}

/// A function LibreOffice writes under its own add-in name, or one of an
/// add-in kept as an external book (`[1]!Quote`). Excel cannot resolve
/// either, so the formula prints `#NAME?` once Excel recalculates.
fn is_foreign_add_in(name: &str) -> bool {
    name.starts_with('[')
        || name.starts_with("COM.SUN.STAR.")
        || name.starts_with("ORG.OPENOFFICE.")
        || name.starts_with("ORG.LIBREOFFICE.")
}

fn if_function(engine: &mut Engine, arguments: &[Expr], context: &Context) -> Eval<Value> {
    if arguments.is_empty() || arguments.len() > 3 {
        return Err(Stop::Unsupported);
    }
    let condition: Value = engine.scalar(&arguments[0], context)?;
    let condition: bool = try_xl!(to_bool(&condition));
    match (condition, arguments.get(1), arguments.get(2)) {
        (true, Some(branch), _) | (false, _, Some(branch)) => {
            missing_as_zero(engine, branch, context)
        }
        (flag, _, _) => Ok(Value::Bool(flag)),
    }
}

/// A taken branch left empty, as in `IF(A1,,2)`, gives 0.
fn missing_as_zero(engine: &mut Engine, branch: &Expr, context: &Context) -> Eval<Value> {
    if matches!(branch, Expr::Missing) {
        return Ok(Value::Number(0.0));
    }
    engine.scalar(branch, context)
}

/// Every number among `args`: numbers in ranges, coerced scalars.
fn numbers_in(args: &[Arg]) -> Result<Vec<f64>, XlError> {
    let mut numbers: Vec<f64> = Vec::new();
    for argument in args {
        match argument {
            Arg::Scalar(value) => numbers.push(to_number(value)?),
            Arg::Range(grid) => {
                for value in &grid.values {
                    match value {
                        Value::Number(number) => numbers.push(*number),
                        Value::Error(error) => return Err(*error),
                        _ => {}
                    }
                }
            }
        }
    }
    Ok(numbers)
}

fn aggregate(name: &str, args: &[Arg]) -> Value {
    match name {
        "COUNT" | "COUNTA" | "COUNTBLANK" => {
            let mut total: u64 = 0;
            for argument in args {
                let values: &[Value] = match argument {
                    Arg::Scalar(value) => std::slice::from_ref(value),
                    Arg::Range(grid) => &grid.values,
                };
                let scalar: bool = matches!(argument, Arg::Scalar(_));
                if let (Arg::Range(grid), "COUNTBLANK") = (argument, name) {
                    total += grid.clipped_blanks();
                }
                total += values
                    .iter()
                    .filter(|value| match name {
                        "COUNT" => {
                            matches!(value, Value::Number(_))
                                || (scalar
                                    && match value {
                                        Value::Bool(_) => true,
                                        Value::Text(text) => parse_number_text(text).is_some(),
                                        _ => false,
                                    })
                        }
                        "COUNTA" => !matches!(value, Value::Blank),
                        _ => {
                            matches!(value, Value::Blank)
                                || matches!(value, Value::Text(text) if text.is_empty())
                        }
                    })
                    .count() as u64;
            }
            Value::Number(total as f64)
        }
        _ => {
            let numbers: Vec<f64> = match numbers_in(args) {
                Ok(numbers) => numbers,
                Err(error) => return Value::Error(error),
            };
            match name {
                "SUM" => finite(numbers.iter().sum()),
                "PRODUCT" => finite(if numbers.is_empty() {
                    0.0
                } else {
                    numbers.iter().product()
                }),
                "AVERAGE" => {
                    if numbers.is_empty() {
                        Value::Error(XlError::Div0)
                    } else {
                        finite(numbers.iter().sum::<f64>() / numbers.len() as f64)
                    }
                }
                "MIN" => Value::Number(if numbers.is_empty() {
                    0.0
                } else {
                    numbers.iter().copied().fold(f64::INFINITY, f64::min)
                }),
                _ => Value::Number(if numbers.is_empty() {
                    0.0
                } else {
                    numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                }),
            }
        }
    }
}

/// `ROUND`, `ROUNDUP` and `ROUNDDOWN`. The scaled value is first taken to
/// Excel's 15 significant digits, so `ROUND(2.675, 2)` is 2.68 as in Excel
/// although the double just below 2.675 is what is stored.
fn round(value: f64, digits: i32, mode: &str) -> f64 {
    let digits: i32 = digits.clamp(-308, 308);
    let factor: f64 = 10f64.powi(digits);
    let scaled: f64 = round_significant(value * factor, 15);
    let magnitude: f64 = scaled.abs();
    let rounded: f64 = match mode {
        "ROUNDUP" => magnitude.ceil(),
        "ROUNDDOWN" => magnitude.trunc(),
        _ => (magnitude + 0.5).floor(),
    };
    let result: f64 = rounded.copysign(value) / factor;
    if result == 0.0 { 0.0 } else { result }
}

fn finance(name: &str, first: f64, second: f64, third: f64, fourth: f64, due: f64) -> Value {
    match name {
        // PMT(rate, nper, pv, fv, type)
        "PMT" => {
            let (rate, periods, present, future) = (first, second, third, fourth);
            if periods == 0.0 {
                return Value::Error(XlError::Num);
            }
            if rate == 0.0 {
                return finite(-(present + future) / periods);
            }
            let growth: f64 = (1.0 + rate).powf(periods);
            finite(-(rate * (future + present * growth)) / ((1.0 + rate * due) * (growth - 1.0)))
        }
        // NPER(rate, pmt, pv, fv, type)
        "NPER" => {
            let (rate, payment, present, future) = (first, second, third, fourth);
            if rate == 0.0 {
                if payment == 0.0 {
                    return Value::Error(XlError::Num);
                }
                return finite(-(present + future) / payment);
            }
            let adjusted: f64 = payment * (1.0 + rate * due);
            let numerator: f64 = (adjusted - future * rate) / (adjusted + present * rate);
            if numerator <= 0.0 || rate <= -1.0 {
                return Value::Error(XlError::Num);
            }
            finite(numerator.ln() / (1.0 + rate).ln())
        }
        // PV(rate, nper, pmt, fv, type)
        "PV" => {
            let (rate, periods, payment, future) = (first, second, third, fourth);
            if rate == 0.0 {
                return finite(-future - payment * periods);
            }
            let growth: f64 = (1.0 + rate).powf(periods);
            finite((-future - payment * (1.0 + rate * due) * (growth - 1.0) / rate) / growth)
        }
        // FV(rate, nper, pmt, pv, type)
        _ => {
            let (rate, periods, payment, present) = (first, second, third, fourth);
            if rate == 0.0 {
                return finite(-present - payment * periods);
            }
            let growth: f64 = (1.0 + rate).powf(periods);
            finite(-present * growth - payment * (1.0 + rate * due) * (growth - 1.0) / rate)
        }
    }
}

/// `RATE` by Newton's method from `guess`, as Excel does: at most 20 steps,
/// converged when a step moves the rate by under 1e-7.
fn rate(
    periods: f64,
    payment: f64,
    present: f64,
    future: f64,
    due: f64,
    guess: f64,
) -> Option<f64> {
    let balance = |rate: f64| -> f64 {
        if rate.abs() < 1e-12 {
            return present + payment * periods + future;
        }
        let growth: f64 = (1.0 + rate).powf(periods);
        present * growth + payment * (1.0 + rate * due) * (growth - 1.0) / rate + future
    };
    let mut rate: f64 = guess;
    for _ in 0..20 {
        let value: f64 = balance(rate);
        let step: f64 = 1e-6 * rate.abs().max(1e-6);
        let slope: f64 = (balance(rate + step) - balance(rate - step)) / (2.0 * step);
        if slope == 0.0 || !slope.is_finite() {
            return None;
        }
        let next: f64 = rate - value / slope;
        if !next.is_finite() || next <= -1.0 {
            return None;
        }
        if (next - rate).abs() < 1e-7 {
            return Some(next);
        }
        rate = next;
    }
    None
}

/// Where `wanted` sits among `count` keys. Kind 0: the first equal key
/// (text compared without case, `*` and `?` wildcards honoured). Kind 1:
/// Windows Excel's binary search, which on unsorted keys need not find the
/// last key not above it ([`ascending_search`]). Kind -1: the last key not
/// below it, keys taken as sorted descending.
fn lookup_position<'a>(
    wanted: &Value,
    count: usize,
    full_count: usize,
    key_at: impl Fn(usize) -> Option<&'a Value>,
    kind: i32,
) -> Option<usize> {
    use std::cmp::Ordering;
    let same_kind = |key: &Value| {
        matches!(
            (wanted, key),
            (Value::Number(_), Value::Number(_))
                | (Value::Text(_), Value::Text(_))
                | (Value::Bool(_), Value::Bool(_))
        )
    };
    if kind > 0 {
        return ascending_search(wanted, count, full_count.max(count), |position| {
            key_at(position).filter(|key| same_kind(key))
        });
    }
    let mut best: Option<usize> = None;
    for position in 0..count {
        let key: &Value = key_at(position)?;
        if kind == 0 {
            let equal: bool = match (wanted, key) {
                (Value::Text(pattern), Value::Text(text)) => wildcard_match(pattern, text),
                _ => same_kind(key) && compare_values(wanted, key) == Ordering::Equal,
            };
            if equal {
                return Some(position);
            }
            continue;
        }
        if !same_kind(key) {
            continue;
        }
        let ordering: Ordering = compare_values(key, wanted);
        let fits: bool = if kind > 0 {
            ordering != Ordering::Greater
        } else {
            ordering != Ordering::Less
        };
        if fits {
            best = Some(position);
        } else {
            break;
        }
    }
    best
}

/// The approximate match of `VLOOKUP`, `HLOOKUP` and `MATCH(..., 1)` over
/// `count` keys, as Windows Excel searches them: halve the range at its
/// middle key (rounded down); a blank or a key of another type gives way to
/// the next comparable key to its right, and a half with none is dropped;
/// an equal key is the answer at once; else keep the half that can hold a
/// larger key not above `wanted`. `comparable` gives a key of `wanted`'s
/// type among the `stored` keys; the range runs on blank to `count` keys
/// (the size the reference names, not the used area it was clipped to).
/// Fitted to 120 probes of `MATCH` over unsorted rows with blanks and mixed
/// types (issue #2701).
fn ascending_search<'a>(
    wanted: &Value,
    stored: usize,
    count: usize,
    comparable: impl Fn(usize) -> Option<&'a Value>,
) -> Option<usize> {
    use std::cmp::Ordering;
    let mut best: Option<usize> = None;
    let (mut low, mut high): (usize, usize) = (0, count);
    while low < high {
        let middle: usize = low + (high - 1 - low) / 2;
        let Some((position, key)) = (middle..high.min(stored))
            .find_map(|position| comparable(position).map(|key| (position, key)))
        else {
            high = middle;
            continue;
        };
        match compare_values(key, wanted) {
            Ordering::Equal => return Some(position),
            Ordering::Less => {
                best = Some(position);
                low = position + 1;
            }
            Ordering::Greater => high = position,
        }
    }
    best
}

/// Excel's criteria wildcards: `*` any run, `?` one character, `~` escapes
/// the next character (a trailing `~` is itself). Matched with one pointer
/// into each side and the last `*` to fall back to, so the time is linear in
/// the text for each star rather than exponential.
pub(super) fn wildcard_match(pattern: &str, text: &str) -> bool {
    let tokens: Vec<Token> = wildcard_tokens(&pattern.to_lowercase());
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let (mut at_pattern, mut at_text) = (0usize, 0usize);
    // The last star seen, and the text position it now stands for.
    let mut fallback: Option<(usize, usize)> = None;
    while at_text < text.len() {
        match tokens.get(at_pattern) {
            Some(Token::Any) => {
                at_pattern += 1;
                at_text += 1;
            }
            Some(Token::Literal(ch)) if *ch == text[at_text] => {
                at_pattern += 1;
                at_text += 1;
            }
            Some(Token::Star) => {
                fallback = Some((at_pattern, at_text));
                at_pattern += 1;
            }
            _ => match fallback {
                // Let the star take one more character and retry.
                Some((star, taken)) => {
                    fallback = Some((star, taken + 1));
                    at_pattern = star + 1;
                    at_text = taken + 1;
                }
                None => return false,
            },
        }
    }
    tokens[at_pattern..]
        .iter()
        .all(|token| *token == Token::Star)
}

/// A part of a wildcard pattern.
#[derive(Clone, Copy, PartialEq)]
enum Token {
    Star,
    Any,
    Literal(char),
}

fn wildcard_tokens(pattern: &str) -> Vec<Token> {
    let mut tokens: Vec<Token> = Vec::new();
    let mut chars = pattern.chars();
    while let Some(ch) = chars.next() {
        tokens.push(match ch {
            '*' => Token::Star,
            '?' => Token::Any,
            '~' => Token::Literal(chars.next().unwrap_or('~')),
            other => Token::Literal(other),
        });
    }
    tokens
}

/// Where `pattern`, with the criteria wildcards, first matches in `text` from
/// its character `from` on, ignoring case, and the characters compared to
/// find out. Both count from 0. The search gives up at `limit` comparisons.
///
/// The pieces between the stars are looked for one after the other, each from
/// where the one before ended. If the pieces after the first are not in the
/// text from there, no later place for the first has them either.
fn wildcard_find(pattern: &str, text: &str, from: usize, limit: u64) -> (Option<usize>, u64) {
    let tokens: Vec<Token> = wildcard_tokens(&lowercased(pattern).collect::<String>());
    // Lowercasing can make several characters of one, so each keeps the
    // position of its own.
    let text: Vec<(usize, char)> = text
        .chars()
        .enumerate()
        .skip(from)
        .flat_map(|(position, ch)| ch.to_lowercase().map(move |lower| (position, lower)))
        .collect();
    let mut comparisons: u64 = 0;
    let mut found: Option<usize> = None;
    let mut at: usize = 0;
    for piece in tokens.split(|token| *token == Token::Star) {
        let mut starts = at..=text.len().saturating_sub(piece.len());
        let place: Option<usize> = starts.find(|start| {
            if comparisons >= limit {
                return true;
            }
            piece.iter().zip(&text[*start..]).all(|(token, (_, ch))| {
                comparisons += 1;
                *token == Token::Any || *token == Token::Literal(*ch)
            })
        });
        if comparisons >= limit {
            return (None, comparisons);
        }
        let Some(place) = place.filter(|place| place + piece.len() <= text.len()) else {
            return (None, comparisons);
        };
        found = found.or(Some(
            text.get(place)
                .map_or(from + text.len(), |(position, _)| *position),
        ));
        at = place + piece.len();
    }
    (found, comparisons)
}

/// `text` in lower case, letter by letter: unlike [`str::to_lowercase`], a
/// letter's place in its word makes no difference.
fn lowercased(text: &str) -> impl Iterator<Item = char> {
    text.chars().flat_map(char::to_lowercase)
}

/// A `COUNTIF`-style criterion.
struct Criterion {
    operator: &'static str,
    operand: Value,
}

impl Criterion {
    fn new(value: &Value) -> Self {
        let Value::Text(text) = value else {
            return Self {
                operator: "=",
                operand: match value {
                    Value::Blank => Value::Number(0.0),
                    other => other.clone(),
                },
            };
        };
        let (operator, rest): (&'static str, &str) = ["<=", ">=", "<>", "<", ">", "="]
            .iter()
            .find_map(|operator| text.strip_prefix(operator).map(|rest| (*operator, rest)))
            .unwrap_or(("=", text.as_str()));
        let operand: Value = if let Some(number) = parse_number_text(rest) {
            Value::Number(number)
        } else if rest.eq_ignore_ascii_case("TRUE") {
            Value::Bool(true)
        } else if rest.eq_ignore_ascii_case("FALSE") {
            Value::Bool(false)
        } else {
            Value::Text(rest.to_string())
        };
        Self { operator, operand }
    }

    fn accepts(&self, value: &Value) -> bool {
        use std::cmp::Ordering;
        match (&self.operand, value) {
            // `""` or `"="` matches blanks (and empty text); `"<>"` the rest.
            (Value::Text(wanted), _) if wanted.is_empty() => {
                let empty: bool = matches!(value, Value::Blank)
                    || matches!(value, Value::Text(text) if text.is_empty());
                if self.operator == "<>" {
                    !empty
                } else {
                    self.operator == "=" && empty
                }
            }
            (Value::Text(pattern), Value::Text(text))
                if self.operator == "=" || self.operator == "<>" =>
            {
                wildcard_match(pattern, text) == (self.operator == "=")
            }
            (Value::Text(_), _) if self.operator == "<>" => true,
            // An error criterion (`COUNTIF(A1:A9,1/0)`) counts that error.
            (Value::Error(wanted), actual) => {
                matches!(actual, Value::Error(error) if error == wanted)
            }
            (wanted, actual) => {
                let comparable: bool = matches!(
                    (wanted, actual),
                    (Value::Number(_), Value::Number(_))
                        | (Value::Text(_), Value::Text(_))
                        | (Value::Bool(_), Value::Bool(_))
                );
                if !comparable {
                    return self.operator == "<>";
                }
                let ordering: Ordering = compare_values(actual, wanted);
                match self.operator {
                    "=" => ordering.is_eq(),
                    "<>" => !ordering.is_eq(),
                    "<" => ordering.is_lt(),
                    "<=" => ordering.is_le(),
                    ">" => ordering.is_gt(),
                    _ => ordering.is_ge(),
                }
            }
        }
    }
}

fn conditional(name: &str, pairs: &[(&Grid, Criterion)], sum_range: &Grid) -> Value {
    // Shapes compare as written: ranges of one shape may clip to the used
    // area differently, and a cell past a grid's clip is blank.
    let (full_rows, full_columns) = (pairs[0].0.full_rows(), pairs[0].0.full_columns());
    if pairs
        .iter()
        .any(|(grid, _)| grid.full_rows() != full_rows || grid.full_columns() != full_columns)
    {
        return Value::Error(XlError::Value);
    }
    // Every cell any grid, the sum range included, holds is visited.
    let grids = || pairs.iter().map(|(grid, _)| *grid).chain([sum_range]);
    let rows: usize = grids()
        .map(|grid| grid.rows)
        .max()
        .unwrap_or(0)
        .min(full_rows);
    let columns: usize = grids()
        .map(|grid| grid.columns)
        .max()
        .unwrap_or(0)
        .min(full_columns);
    let mut total: f64 = 0.0;
    let mut matched: u64 = 0;
    // The matched cells whose sum range holds a number: what an average
    // divides by.
    let mut numbers: usize = 0;
    // Past every grid's clip all the criteria ranges are blank, and so is
    // the sum range: those cells match together or not at all.
    if pairs
        .iter()
        .all(|(_, criterion)| criterion.accepts(&Value::Blank))
    {
        matched += super::cell_count(full_rows, full_columns)
            .saturating_sub(super::cell_count(rows, columns));
    }
    // MINIFS and MAXIFS over the matched numbers; none matched gives 0.
    let mut least: Option<f64> = None;
    let mut most: Option<f64> = None;
    for row in 0..rows {
        for column in 0..columns {
            if !pairs.iter().all(|(grid, criterion)| {
                criterion.accepts(grid.get(row, column).unwrap_or(&Value::Blank))
            }) {
                continue;
            }
            matched += 1;
            if let Some(Value::Number(number)) = sum_range.get(row, column) {
                numbers += 1;
                total += number;
                least = Some(least.map_or(*number, |least| least.min(*number)));
                most = Some(most.map_or(*number, |most| most.max(*number)));
            }
        }
    }
    match name {
        "COUNTIF" => Value::Number(matched as f64),
        "SUMIF" => finite(total),
        "MINIF" => Value::Number(least.unwrap_or(0.0)),
        "MAXIF" => Value::Number(most.unwrap_or(0.0)),
        _ => {
            if numbers == 0 {
                Value::Error(XlError::Div0)
            } else {
                finite(total / numbers as f64)
            }
        }
    }
}

/// Excel's date serials. In the 1900 system serial 60 is the fictitious
/// 29 February 1900 and serial 1 is 1 January 1900; in the 1904 system
/// serial 0 is 1 January 1904.
pub(super) mod dates {
    /// Days since 1970-01-01 of a proleptic Gregorian date. Years and days
    /// come from the file, so the arithmetic is wide enough for any `i64`
    /// year a caller passes; [`in_range`] narrows the result.
    fn days_from_civil(year: i128, month: i128, day: i128) -> i128 {
        let year: i128 = if month <= 2 { year - 1 } else { year };
        let era: i128 = year.div_euclid(400);
        let year_of_era: i128 = year - era * 400;
        let month_index: i128 = (month + 9) % 12;
        let day_of_year: i128 = (153 * month_index + 2) / 5 + day - 1;
        let day_of_era: i128 =
            year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }

    /// Excel's serials run from 0 to 2,958,465 (31 December 9999).
    const MAX_SERIAL: i64 = 2_958_465;

    fn in_range(serial: i128) -> Option<i64> {
        (0..=i128::from(MAX_SERIAL))
            .contains(&serial)
            .then_some(serial as i64)
    }

    fn civil_from_days(days: i64) -> (i64, i64, i64) {
        let z: i64 = days + 719_468;
        let era: i64 = z.div_euclid(146_097);
        let day_of_era: i64 = z - era * 146_097;
        let year_of_era: i64 =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year: i64 =
            day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month_index: i64 = (5 * day_of_year + 2) / 153;
        let day: i64 = day_of_year - (153 * month_index + 2) / 5 + 1;
        let month: i64 = if month_index < 10 {
            month_index + 3
        } else {
            month_index - 9
        };
        (
            if month <= 2 {
                year_of_era + era * 400 + 1
            } else {
                year_of_era + era * 400
            },
            month,
            day,
        )
    }

    pub(in super::super) fn days_in_month(year: i64, month: i64) -> i64 {
        let (year, month) = (i128::from(year), i128::from(month));
        let year: i128 = year + (month - 1).div_euclid(12);
        let month: i128 = (month - 1).rem_euclid(12) + 1;
        let next: i128 = if month == 12 {
            days_from_civil(year + 1, 1, 1)
        } else {
            days_from_civil(year, month + 1, 1)
        };
        // 28 to 31: always fits.
        (next - days_from_civil(year, month, 1)) as i64
    }

    /// The serial of a date whose month and day may overflow, as `DATE`
    /// normalises them. `None` outside Excel's range.
    pub(in super::super) fn serial(year: i64, month: i64, day: i64, date1904: bool) -> Option<i64> {
        let (year, month, day) = (i128::from(year), i128::from(month), i128::from(day));
        let year: i128 = year + (month - 1).div_euclid(12);
        let month: i128 = (month - 1).rem_euclid(12) + 1;
        // The day counts on from the month's first day along Excel's own
        // calendar, so in the 1900 system `DATE(1900,2,29)` and
        // `DATE(1900,1,60)` are serial 60, the fictitious 29 February.
        let first: i128 = days_from_civil(year, month, 1);
        let first_serial: i128 = if date1904 {
            first - days_from_civil(1904, 1, 1)
        } else if first >= days_from_civil(1900, 3, 1) {
            first - days_from_civil(1899, 12, 30)
        } else {
            first - days_from_civil(1899, 12, 31)
        };
        in_range(first_serial + day - 1)
    }

    /// The date of a serial.
    pub(in super::super) fn civil(serial: i64, date1904: bool) -> Option<(i64, i64, i64)> {
        if !(0..=MAX_SERIAL).contains(&serial) {
            return None;
        }
        // Days since 1970 of a serial in range: always fits.
        let days = |epoch: i128| (epoch + i128::from(serial)) as i64;
        if date1904 {
            return Some(civil_from_days(days(days_from_civil(1904, 1, 1))));
        }
        match serial {
            0 => Some((1900, 1, 0)),
            60 => Some((1900, 2, 29)),
            1..=59 => Some(civil_from_days(days(days_from_civil(1899, 12, 31)))),
            _ => Some(civil_from_days(days(days_from_civil(1899, 12, 30)))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A long pattern that nearly matches at every place costs the product of
    /// both lengths, so the search stops at its limit, not after the text.
    #[test]
    fn a_text_search_gives_up_at_its_limit() {
        let text = "a".repeat(32_767);
        let pattern = format!("{}b", "a".repeat(16_000));
        let (found, comparisons) = wildcard_find(&pattern, &text, 0, 100_000);
        assert_eq!(found, None);
        assert!((100_000..200_000).contains(&comparisons));
        assert_eq!(wildcard_find("aab", "aaaab", 0, 100_000).0, Some(2));
    }
}
