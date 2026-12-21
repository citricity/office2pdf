//! More worksheet functions for the recalculation (issue #2623): the ones
//! the recalculated workbooks of a real-world corpus used most that the first
//! set left out. Each follows Excel for Microsoft 365 on Windows, probed with
//! synthetic workbooks (the expected values in `xlsx_recalc_tests.rs`).

use super::formula::{Expr, XlError};
use super::{
    Arg, Context, Engine, Eval, Stop, Value, compare_values, parse_number_text, round_significant,
    to_bool, to_number, to_text,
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

use super::MAX_TEXT;

/// `SUBTOTAL(function, ref, ...)`. It skips cells that hold a `SUBTOTAL` (or
/// `AGGREGATE`) formula themselves, rows an AutoFilter hides, and, for the
/// 101-111 forms, every hidden row.
pub(super) fn subtotal(engine: &mut Engine, arguments: &[Expr], context: &Context) -> Eval<Value> {
    let [function, references @ ..] = arguments else {
        return Err(Stop::Unsupported);
    };
    if references.is_empty() {
        return Err(Stop::Unsupported);
    }
    let function: Value = engine.scalar(function, context)?;
    let code: f64 = try_xl!(to_number(&function)).trunc();
    let skip_hidden: bool = code > 100.0;
    let kind: f64 = if skip_hidden { code - 100.0 } else { code };
    if !(1.0..=11.0).contains(&kind) {
        return Ok(Value::Error(XlError::Value));
    }
    let mut values: Vec<Value> = Vec::new();
    for reference in references {
        let Expr::Reference(reference) = reference else {
            return Err(Stop::Unsupported);
        };
        values.extend(engine.subtotal_values(reference, context, skip_hidden)?);
    }
    let mut numbers: Vec<f64> = Vec::new();
    for value in &values {
        match value {
            Value::Number(number) => numbers.push(*number),
            Value::Error(error) if kind != 2.0 && kind != 3.0 => {
                return Ok(Value::Error(*error));
            }
            _ => {}
        }
    }
    let count: f64 = numbers.len() as f64;
    let sum: f64 = numbers.iter().sum();
    let variance = |sample: bool| -> Option<f64> {
        let divisor: f64 = if sample { count - 1.0 } else { count };
        if divisor <= 0.0 {
            return None;
        }
        let mean: f64 = sum / count;
        Some(
            numbers
                .iter()
                .map(|number| (number - mean) * (number - mean))
                .sum::<f64>()
                / divisor,
        )
    };
    let div0 = Value::Error(XlError::Div0);
    Ok(match kind as u32 {
        1 if count == 0.0 => div0,
        1 => Value::Number(sum / count),
        2 => Value::Number(count),
        3 => Value::Number(
            values
                .iter()
                .filter(|value| !matches!(value, Value::Blank))
                .count() as f64,
        ),
        4 => Value::Number(if count == 0.0 {
            0.0
        } else {
            numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        }),
        5 => Value::Number(if count == 0.0 {
            0.0
        } else {
            numbers.iter().copied().fold(f64::INFINITY, f64::min)
        }),
        6 => Value::Number(if count == 0.0 {
            0.0
        } else {
            numbers.iter().product()
        }),
        7 => variance(true).map_or(div0, |value| Value::Number(value.sqrt())),
        8 => variance(false).map_or(div0, |value| Value::Number(value.sqrt())),
        9 => Value::Number(sum),
        10 => variance(true).map_or(div0, Value::Number),
        _ => variance(false).map_or(div0, Value::Number),
    })
}

/// The functions of this module that take evaluated arguments.
pub(super) const NAMES: [&str; 7] = [
    "TEXT",
    "T",
    "SUBSTITUTE",
    "TEXTJOIN",
    "TIMEVALUE",
    "FLOOR",
    "XLOOKUP",
];

/// Evaluate one of [`NAMES`].
pub(super) fn call(
    date1904: bool,
    name: &str,
    args: &[Arg],
    missing: &[bool],
    context: &Context,
) -> Eval<Value> {
    let scalar = |index: usize| -> Option<Value> {
        args.get(index).map(|argument| match argument {
            Arg::Scalar(value) => value.clone(),
            Arg::Range(grid) => super::intersect(grid, context.cell),
        })
    };
    let given = |index: usize| !missing.get(index).copied().unwrap_or(true);
    let count: usize = args.len();
    Ok(match name {
        "TEXT" => {
            if count != 2 {
                return Err(Stop::Unsupported);
            }
            let value: Value = scalar(0).ok_or(Stop::Unsupported)?;
            let format: String = try_xl!(to_text(&scalar(1).ok_or(Stop::Unsupported)?));
            text_function(&value, &format, date1904)
        }
        "T" => {
            if count != 1 {
                return Err(Stop::Unsupported);
            }
            let value: Value = match &args[0] {
                Arg::Scalar(value) => value.clone(),
                Arg::Range(grid) => grid.values.first().cloned().unwrap_or(Value::Blank),
            };
            match value {
                Value::Text(text) => Value::Text(text),
                Value::Error(error) => Value::Error(error),
                _ => Value::Text(String::new()),
            }
        }
        "SUBSTITUTE" => {
            if !(3..=4).contains(&count) {
                return Err(Stop::Unsupported);
            }
            let text: String = try_xl!(to_text(&scalar(0).ok_or(Stop::Unsupported)?));
            let old: String = try_xl!(to_text(&scalar(1).ok_or(Stop::Unsupported)?));
            let new: String = try_xl!(to_text(&scalar(2).ok_or(Stop::Unsupported)?));
            let instance: Option<f64> = if given(3) {
                Some(try_xl!(to_number(&scalar(3).ok_or(Stop::Unsupported)?)).trunc())
            } else {
                None
            };
            substitute(&text, &old, &new, instance)
        }
        "TEXTJOIN" => {
            if count < 3 {
                return Err(Stop::Unsupported);
            }
            let Arg::Scalar(delimiter) = &args[0] else {
                // A range of delimiters cycles through them: not modelled.
                return Err(Stop::Unsupported);
            };
            let delimiter: String = try_xl!(to_text(delimiter));
            let ignore_empty: bool = try_xl!(to_bool(&scalar(1).ok_or(Stop::Unsupported)?));
            let mut parts: Vec<String> = Vec::new();
            for argument in &args[2..] {
                let values: &[Value] = match argument {
                    Arg::Scalar(value) => std::slice::from_ref(value),
                    Arg::Range(grid) => &grid.values,
                };
                for value in values {
                    let text: String = try_xl!(to_text(value));
                    if ignore_empty && text.is_empty() {
                        continue;
                    }
                    parts.push(text);
                }
            }
            let joined: String = parts.join(&delimiter);
            if joined.chars().count() > MAX_TEXT {
                Value::Error(XlError::Value)
            } else {
                Value::Text(joined)
            }
        }
        "TIMEVALUE" => {
            if count != 1 {
                return Err(Stop::Unsupported);
            }
            match scalar(0).ok_or(Stop::Unsupported)? {
                Value::Text(text) => time_value(&text)?,
                Value::Error(error) => Value::Error(error),
                _ => Value::Error(XlError::Value),
            }
        }
        "FLOOR" => {
            if count != 2 {
                return Err(Stop::Unsupported);
            }
            let number: f64 = try_xl!(to_number(&scalar(0).ok_or(Stop::Unsupported)?));
            let significance: f64 = try_xl!(to_number(&scalar(1).ok_or(Stop::Unsupported)?));
            floor(number, significance)
        }
        "XLOOKUP" => {
            if !(3..=6).contains(&count) {
                return Err(Stop::Unsupported);
            }
            xlookup(args, &scalar, &given)?
        }
        _ => return Err(Stop::Unsupported),
    })
}

/// `TEXT(value, format)`: the value as a cell formatted with `format` would
/// print it. Text that reads as a number is formatted as that number; other
/// text goes through the format's text section, or comes back unchanged; a
/// boolean comes back as `TRUE` or `FALSE`. A format using letters Excel
/// does not accept (`jj/mm/aaaa`, a French date written for French Excel)
/// is `#VALUE!`.
fn text_function(value: &Value, format: &str, date1904: bool) -> Value {
    if let Value::Error(error) = value {
        return Value::Error(*error);
    }
    // A bracketed text placeholder is no format code: `TEXT(TRUE,"0;0;0;[@]")`
    // is `#VALUE!` whatever the value.
    if sections(format)
        .iter()
        .any(|section| has_unquoted_bracket(section, "@"))
    {
        return Value::Error(XlError::Value);
    }
    let number: f64 = match value {
        Value::Error(error) => return Value::Error(*error),
        // A boolean is text to a format's text section: `-@-` prints `-TRUE-`.
        Value::Bool(flag) => {
            let text: &str = if *flag { "TRUE" } else { "FALSE" };
            return Value::Text(match text_section(format) {
                Some(section) => apply_text_section(&section, text),
                None => text.to_string(),
            });
        }
        Value::Blank => 0.0,
        Value::Number(number) => *number,
        Value::Text(text) => match parse_number_text(text) {
            Some(number) => number,
            None => {
                return match text_section(format) {
                    Some(section) => Value::Text(apply_text_section(&section, text)),
                    None => Value::Text(text.clone()),
                };
            }
        },
    };
    if format.is_empty() {
        return Value::Text(String::new());
    }
    // A time format reads by its own rules, decimals after a month code
    // included (`[m]:mm.0`, issue #2698).
    match super::super::format_codes::time_text(number, format, date1904) {
        Some(Some(text)) => return Value::Text(text),
        Some(None) => return Value::Error(XlError::Value),
        None => {}
    }
    if !is_valid_format(format) {
        return Value::Error(XlError::Value);
    }
    let text: String = super::super::xlsx_cells::format_number_with_code(number, format, date1904);
    // A negative number that rounds to zero loses its sign: `TEXT(-0.4,"0")`
    // is `0`.
    if !text.chars().any(|ch| ch.is_ascii_digit() && ch != '0')
        && let Some(unsigned) = text.strip_prefix('-')
    {
        return Value::Text(unsigned.to_string());
    }
    Value::Text(text)
}

/// The format's sections, split at semicolons outside quotes, escapes and
/// brackets.
fn sections(format: &str) -> Vec<String> {
    let mut sections: Vec<String> = vec![String::new()];
    let mut chars = format.chars();
    let mut quoted: bool = false;
    let mut bracket: bool = false;
    while let Some(ch) = chars.next() {
        let current: &mut String = sections.last_mut().expect("one section at least");
        match ch {
            '"' => {
                quoted = !quoted;
                current.push(ch);
            }
            '\\' if !quoted => {
                current.push(ch);
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            '[' if !quoted => {
                bracket = true;
                current.push(ch);
            }
            ']' if !quoted => {
                bracket = false;
                current.push(ch);
            }
            ';' if !quoted && !bracket => sections.push(String::new()),
            _ => current.push(ch),
        }
    }
    sections
}

/// The section a text value prints with: the fourth, or a lone section
/// holding `@`.
fn text_section(format: &str) -> Option<String> {
    let mut sections: Vec<String> = sections(format);
    if sections.len() >= 4 {
        return Some(sections.swap_remove(3));
    }
    (sections.len() == 1 && has_unquoted(&sections[0], '@')).then(|| sections.swap_remove(0))
}

/// Whether `section` holds the bracketed control `[control]` outside
/// quotes and escapes.
fn has_unquoted_bracket(section: &str, control: &str) -> bool {
    let mut chars = section.chars();
    let mut quoted: bool = false;
    while let Some(ch) = chars.next() {
        match ch {
            '"' => quoted = !quoted,
            '\\' if !quoted => {
                chars.next();
            }
            '[' if !quoted => {
                let inner: String = chars.by_ref().take_while(|ch| *ch != ']').collect();
                if inner == control {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn has_unquoted(section: &str, wanted: char) -> bool {
    let mut chars = section.chars();
    let mut quoted: bool = false;
    while let Some(ch) = chars.next() {
        match ch {
            '"' => quoted = !quoted,
            '\\' if !quoted => {
                chars.next();
            }
            _ if ch == wanted && !quoted => return true,
            _ => {}
        }
    }
    false
}

/// A text section with `@` replaced by the text and its literals unquoted.
fn apply_text_section(section: &str, text: &str) -> String {
    let mut out = String::new();
    let mut chars = section.chars();
    let mut quoted: bool = false;
    while let Some(ch) = chars.next() {
        match ch {
            '"' => quoted = !quoted,
            _ if quoted => out.push(ch),
            '\\' => out.extend(chars.next()),
            '@' => out.push_str(text),
            // Padding and fill controls print nothing here.
            '_' | '*' => {
                chars.next();
            }
            '[' => {
                for inner in chars.by_ref() {
                    if inner == ']' {
                        break;
                    }
                }
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Whether Excel accepts `format`: every letter outside quotes, escapes and
/// brackets is a format code (`General`, the date and time letters, `AM/PM`
/// and `A/P`, the exponent `E+`/`E-`, `B1`/`B2`, and the `aaa` weekday), and
/// no section mixes digit placeholders with date or time codes.
/// Probed: `TEXT(45000,"aaa")` is `Wed`, but `jj/mm/aaaa` and `n` are
/// `#VALUE!`. Only a capital `E` starts an exponent: a lower-case `e` is the
/// year, so `0e+0`, `#e-#` and `0.0e+00` are `#VALUE!` like `0 d`, `0.0 h`
/// and `# m`, while `0E+0` prints `1E+5` and `e` alone the year.
fn is_valid_format(format: &str) -> bool {
    format.split(';').all(is_valid_section)
}

/// [`is_valid_format`] for one section (a `;` inside quotes splits a
/// section here too, which only ever makes a quoted literal shorter).
fn is_valid_section(section: &str) -> bool {
    let chars: Vec<char> = section.chars().collect();
    let mut index: usize = 0;
    let starts = |index: usize, word: &str| -> bool {
        let tail: String = chars[index..].iter().take(word.chars().count()).collect();
        tail.eq_ignore_ascii_case(word)
    };
    let mut has_digits: bool = false;
    let mut has_date_codes: bool = false;
    // A seconds code, so `ss.00` reads its zeros as fractions of a second.
    let mut after_seconds: bool = false;
    while index < chars.len() {
        let ch: char = chars[index];
        match ch {
            '"' => {
                index += 1;
                while index < chars.len() && chars[index] != '"' {
                    index += 1;
                }
                index += 1;
            }
            '\\' | '_' | '*' => index += 2,
            '[' => {
                let start: usize = index;
                while index < chars.len() && chars[index] != ']' {
                    index += 1;
                }
                let control: String = chars[start + 1..index.min(chars.len())]
                    .iter()
                    .collect::<String>()
                    .to_ascii_lowercase();
                let elapsed: bool =
                    !control.is_empty() && control.chars().all(|ch| matches!(ch, 'h' | 'm' | 's'));
                has_date_codes |= elapsed;
                after_seconds = elapsed && control.starts_with('s');
                index += 1;
                continue;
            }
            _ if starts(index, "General") => index += 7,
            _ if starts(index, "AM/PM") => {
                has_date_codes = true;
                index += 5;
            }
            _ if starts(index, "A/P") => {
                has_date_codes = true;
                index += 3;
            }
            'E' if chars
                .get(index + 1)
                .is_some_and(|next| *next == '+' || *next == '-') =>
            {
                index += 2;
            }
            'B' | 'b'
                if chars
                    .get(index + 1)
                    .is_some_and(|next| matches!(next, '1' | '2')) =>
            {
                index += 2;
            }
            '.' if after_seconds => {
                index += 1;
                while chars.get(index) == Some(&'0') {
                    index += 1;
                }
            }
            '0' | '#' | '?' => {
                has_digits = true;
                index += 1;
            }
            _ if ch.is_ascii_alphabetic() => {
                let lower: char = ch.to_ascii_lowercase();
                if !matches!(lower, 'y' | 'm' | 'd' | 'h' | 's' | 'e' | 'g' | 'a') {
                    return false;
                }
                has_date_codes = true;
                after_seconds = lower == 's';
                index += 1;
                continue;
            }
            _ => index += 1,
        }
        after_seconds = false;
    }
    !(has_digits && has_date_codes)
}

/// `SUBSTITUTE`: every occurrence of `old`, or only the `instance`-th.
fn substitute(text: &str, old: &str, new: &str, instance: Option<f64>) -> Value {
    if let Some(instance) = instance
        && instance < 1.0
    {
        return Value::Error(XlError::Value);
    }
    if old.is_empty() {
        return Value::Text(text.to_string());
    }
    // The result's length is worked out first, so a result past the cell
    // limit is never built.
    let (text_length, old_length, new_length) = (
        text.chars().count(),
        old.chars().count(),
        new.chars().count(),
    );
    let replaced: usize = match instance {
        None => text.matches(old).count(),
        Some(instance) => usize::from(text.match_indices(old).nth(instance as usize - 1).is_some()),
    };
    if substitute_length(text_length, replaced, old_length, new_length) > MAX_TEXT {
        return Value::Error(XlError::Value);
    }
    Value::Text(match instance {
        None => text.replace(old, new),
        Some(instance) => match text.match_indices(old).nth(instance as usize - 1) {
            Some((start, _)) => format!("{}{new}{}", &text[..start], &text[start + old.len()..]),
            None => text.to_string(),
        },
    })
}

/// The length, in characters, of `text_length` characters with `replaced`
/// runs of `old_length` each replaced by `new_length` (saturating).
pub(super) fn substitute_length(
    text_length: usize,
    replaced: usize,
    old_length: usize,
    new_length: usize,
) -> usize {
    (text_length - replaced * old_length).saturating_add(replaced.saturating_mul(new_length))
}

/// `TIMEVALUE`: the time of day a text names, as a fraction of a day. A
/// leading date is ignored. Forms not modelled keep the cached value.
fn time_value(text: &str) -> Eval<Value> {
    let trimmed: &str = text.trim();
    let (body, meridiem): (&str, Option<bool>) = {
        let upper: String = trimmed.to_ascii_uppercase();
        if let Some(stripped) = upper.strip_suffix("PM") {
            (&trimmed[..stripped.trim_end().len()], Some(true))
        } else if let Some(stripped) = upper.strip_suffix("AM") {
            (&trimmed[..stripped.trim_end().len()], Some(false))
        } else {
            (trimmed, None)
        }
    };
    // The time is the last space-separated part; a date may precede it.
    let time: &str = body.rsplit(' ').next().unwrap_or(body);
    if !time.contains(':') {
        return if time.chars().any(|ch| ch.is_ascii_digit()) {
            Err(Stop::Unsupported)
        } else {
            Ok(Value::Error(XlError::Value))
        };
    }
    let parts: Vec<&str> = time.split(':').collect();
    if parts.len() > 3 {
        return Err(Stop::Unsupported);
    }
    // An empty field counts as 0 (`TIMEVALUE("0:")` is 0).
    let field = |part: &str| -> Option<f64> {
        if part.is_empty() {
            return Some(0.0);
        }
        part.bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
            .then(|| part.parse().ok())
            .flatten()
    };
    let hours: f64 = field(parts[0]).ok_or(Stop::Unsupported)?;
    let minutes: f64 = field(parts[1]).ok_or(Stop::Unsupported)?;
    let seconds: f64 = match parts.get(2) {
        Some(part) => field(part).ok_or(Stop::Unsupported)?,
        None => 0.0,
    };
    // Minutes past 59 carry into the hour (`0:75` is 1:15); seconds past
    // 59 are not modelled.
    if parts[0].is_empty() || hours.fract() != 0.0 || minutes.fract() != 0.0 || seconds >= 60.0 {
        return Err(Stop::Unsupported);
    }
    let hours: f64 = match meridiem {
        Some(_) if hours == 0.0 || hours > 12.0 => return Err(Stop::Unsupported),
        Some(pm) => hours % 12.0 + if pm { 12.0 } else { 0.0 },
        None => hours,
    };
    let day: f64 = (hours * 3600.0 + minutes * 60.0 + seconds) / 86_400.0;
    Ok(Value::Number(day.fract()))
}

/// `FLOOR(number, significance)`: down to a multiple of `significance`,
/// toward zero for a negative significance.
fn floor(number: f64, significance: f64) -> Value {
    if number == 0.0 {
        return Value::Number(0.0);
    }
    if significance == 0.0 {
        return Value::Error(XlError::Div0);
    }
    if number > 0.0 && significance < 0.0 {
        return Value::Error(XlError::Num);
    }
    let quotient: f64 = round_significant(number / significance, 15);
    let result: f64 = round_significant(quotient.floor() * significance, 15);
    Value::Number(if result == 0.0 { 0.0 } else { result })
}

/// `XLOOKUP(lookup, lookup_array, return_array, [if_not_found],
/// [match_mode], [search_mode])` over a one-row or one-column array,
/// returning one value.
fn xlookup(
    args: &[Arg],
    scalar: &dyn Fn(usize) -> Option<Value>,
    given: &dyn Fn(usize) -> bool,
) -> Eval<Value> {
    let wanted: Value = scalar(0).ok_or(Stop::Unsupported)?;
    if let Value::Error(error) = wanted {
        return Ok(Value::Error(error));
    }
    let (Arg::Range(keys), Arg::Range(results)) = (&args[1], &args[2]) else {
        return Err(Stop::Unsupported);
    };
    // Shapes compare as written, before clipping to the used area: keys
    // past the clip are blank and never match.
    let (key_rows, key_columns) = (keys.full_rows(), keys.full_columns());
    if key_rows != 1 && key_columns != 1 {
        return Ok(Value::Error(XlError::Value));
    }
    let length: usize = keys.values.len();
    // The return array runs the same way as the lookup array; a wider one
    // would spill a row or column, which is not modelled.
    let vertical: bool = key_columns == 1 && key_rows > 1;
    let (along, across, full_length) = if vertical {
        (results.full_rows(), results.full_columns(), key_rows)
    } else {
        (results.full_columns(), results.full_rows(), key_columns)
    };
    if across != 1 {
        return Err(Stop::Unsupported);
    }
    if along != full_length {
        return Ok(Value::Error(XlError::Value));
    }
    let mode = |index: usize, default: f64| -> Result<f64, XlError> {
        if given(index) {
            to_number(&scalar(index).unwrap_or(Value::Blank)).map(f64::trunc)
        } else {
            Ok(default)
        }
    };
    let match_mode: f64 = try_xl!(mode(4, 0.0));
    let search_mode: f64 = try_xl!(mode(5, 1.0));
    if ![-1.0, 0.0, 1.0, 2.0].contains(&match_mode)
        || ![-2.0, -1.0, 1.0, 2.0].contains(&search_mode)
    {
        return Ok(Value::Error(XlError::Value));
    }
    let same_kind = |key: &Value| {
        matches!(
            (&wanted, key),
            (Value::Number(_), Value::Number(_))
                | (Value::Text(_), Value::Text(_))
                | (Value::Bool(_), Value::Bool(_))
        )
    };
    let order: Vec<usize> = if search_mode < 0.0 {
        (0..length).rev().collect()
    } else {
        (0..length).collect()
    };
    let mut best: Option<usize> = None;
    for position in order {
        let key: &Value = &keys.values[position];
        if match_mode == 2.0 {
            if let (Value::Text(pattern), Value::Text(text)) = (&wanted, key)
                && super::functions::wildcard_match(pattern, text)
            {
                best = Some(position);
                break;
            }
            if !matches!(wanted, Value::Text(_))
                && same_kind(key)
                && compare_values(&wanted, key).is_eq()
            {
                best = Some(position);
                break;
            }
            continue;
        }
        if !same_kind(key) {
            continue;
        }
        let ordering: std::cmp::Ordering = compare_values(key, &wanted);
        if ordering.is_eq() {
            best = Some(position);
            break;
        }
        // The nearest key on the wanted side, first found wins a tie.
        let closer = |current: Option<usize>| -> bool {
            current.is_none_or(|current| {
                let held: &Value = &keys.values[current];
                if match_mode < 0.0 {
                    compare_values(key, held).is_gt()
                } else {
                    compare_values(key, held).is_lt()
                }
            })
        };
        if (match_mode < 0.0 && ordering.is_lt() || match_mode > 0.0 && ordering.is_gt())
            && closer(best)
        {
            best = Some(position);
        }
    }
    Ok(match best {
        Some(position) => results
            .values
            .get(position)
            .cloned()
            .unwrap_or(Value::Blank),
        None if given(3) => scalar(3).unwrap_or(Value::Blank),
        None => Value::Error(XlError::Na),
    })
}
