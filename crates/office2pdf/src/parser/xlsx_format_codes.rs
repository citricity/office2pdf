//! Number-format readings the formatting dependency gets wrong (issue #2676),
//! probed with `TEXT` in Excel for Microsoft 365 on Windows (English, United States).

use std::borrow::Cow;

/// Characters of `format` that are format codes rather than literals: the
/// byte index of each character outside quoted text, escapes (`\x`), skip
/// and fill controls (`_x`, `*x`) and bracketed controls.
fn code_positions(format: &str) -> Vec<(usize, char)> {
    let mut positions: Vec<(usize, char)> = Vec::new();
    let mut chars = format.char_indices();
    let mut quoted: bool = false;
    while let Some((index, ch)) = chars.next() {
        if quoted {
            quoted = ch != '"';
            continue;
        }
        match ch {
            '"' => quoted = true,
            '\\' | '_' | '*' => {
                chars.next();
            }
            '[' => {
                for (_, inner) in chars.by_ref() {
                    if inner == ']' {
                        break;
                    }
                }
            }
            _ => positions.push((index, ch)),
        }
    }
    positions
}

/// `format` with the date codes the dependency does not know written as the
/// ones it does: a run of three or more `a` is the weekday (`aaa` prints
/// `Wed`, `aaaa` `Wednesday`, as `ddd` and `dddd` do), and in a section
/// with no digit placeholder `e` is the year (`e` and `ee` print `2023`).
pub(super) fn with_known_date_codes(format: &str) -> Cow<'_, str> {
    let positions: Vec<(usize, char)> = code_positions(format);
    let lowered: String = format.to_ascii_lowercase();
    if lowered.contains("general") {
        return Cow::Borrowed(format);
    }
    let mut replacements: Vec<(usize, usize, String)> = Vec::new();
    let mut section_start: usize = 0;
    while section_start < positions.len() {
        let section_end: usize = positions[section_start..]
            .iter()
            .position(|(_, ch)| *ch == ';')
            .map_or(positions.len(), |offset| section_start + offset);
        let section: &[(usize, char)] = &positions[section_start..section_end];
        let has_digits: bool = section.iter().any(|(_, ch)| matches!(ch, '0' | '#' | '?'));
        let mut index: usize = 0;
        while index < section.len() {
            let ch: char = section[index].1.to_ascii_lowercase();
            if ch != 'a' && ch != 'e' {
                index += 1;
                continue;
            }
            // A run of the same letter, adjacent in the format string.
            let mut end: usize = index + 1;
            while end < section.len()
                && section[end].1.to_ascii_lowercase() == ch
                && section[end].0 == section[end - 1].0 + 1
            {
                end += 1;
            }
            let run: usize = end - index;
            let start_byte: usize = section[index].0;
            let end_byte: usize = section[end - 1].0 + 1;
            if ch == 'a' && run >= 3 {
                replacements.push((start_byte, end_byte, "d".repeat(run.min(4))));
            } else if ch == 'e' && !has_digits {
                replacements.push((start_byte, end_byte, "yyyy".to_string()));
            }
            index = end;
        }
        section_start = section_end + 1;
    }
    if replacements.is_empty() {
        return Cow::Borrowed(format);
    }
    let mut rewritten: String = String::with_capacity(format.len() + 4);
    let mut last: usize = 0;
    for (start, end, text) in replacements {
        rewritten.push_str(&format[last..start]);
        rewritten.push_str(&text);
        last = end;
    }
    rewritten.push_str(&format[last..]);
    Cow::Owned(rewritten)
}

/// `value`'s plain decimal digits rounded half away from zero to `places`
/// decimals: the integer digits and exactly `places` fractional digits.
fn rounded_digits(value: f64, places: usize) -> (String, String) {
    let text: String = format!("{}", value.abs());
    let (integer, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut digits: Vec<u8> = integer
        .bytes()
        .chain(fraction.bytes().chain(std::iter::repeat(b'0')).take(places))
        .map(|byte| byte - b'0')
        .collect();
    if fraction
        .as_bytes()
        .get(places)
        .is_some_and(|next| *next >= b'5')
    {
        let mut position: usize = digits.len();
        loop {
            if position == 0 {
                digits.insert(0, 1);
                break;
            }
            position -= 1;
            if digits[position] == 9 {
                digits[position] = 0;
            } else {
                digits[position] += 1;
                break;
            }
        }
    }
    let split: usize = digits.len() - places;
    let render = |part: &[u8]| part.iter().map(|digit| char::from(b'0' + digit)).collect();
    (render(&digits[..split]), render(&digits[split..]))
}

/// Group `digits` in threes with commas.
fn grouped(digits: &str) -> String {
    let mut out: String = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// The integer part of a plain number: `digits` padded to the pattern's
/// `0` count, grouped when the pattern puts a comma between placeholders. A
/// pattern of `#` alone prints nothing for zero.
fn integer_part(digits: &str, pattern: &str) -> String {
    let zeros: usize = pattern.chars().filter(|ch| *ch == '0').count();
    let digits: &str = digits.trim_start_matches('0');
    let padded: String = if digits.len() < zeros {
        format!("{}{digits}", "0".repeat(zeros - digits.len()))
    } else {
        digits.to_string()
    };
    if pattern.trim_end_matches(',').contains(',') {
        grouped(&padded)
    } else {
        padded
    }
}

/// A one-section plain number format (`#`, `0`, grouping commas, a decimal
/// point) whose decimals put a `#` before a `0`, or whose integer part has
/// no `0`: the dependency reads every `#` as a `0`.
///
/// Excel prints the significant decimals, then a `0` for each `0`
/// placeholder past them: `#.##0` prints 0.5 as `.50`, 1.25 as `1.250` and
/// 12 as `12.0`; `0.#00` prints 0.5 as `0.500`; `#.0#0` prints 12 as
/// `12.00`. A `#`-only integer part prints nothing for a value below one.
pub(super) fn irregular_decimal_text(value: f64, format: &str) -> Option<String> {
    let (integer, decimals) = format.split_once('.')?;
    if !integer.chars().all(|ch| matches!(ch, '#' | '0' | ','))
        || decimals.is_empty()
        || !decimals.chars().all(|ch| matches!(ch, '#' | '0'))
        || !value.is_finite()
    {
        return None;
    }
    let hash_before_zero: bool = decimals
        .find('#')
        .is_some_and(|hash| decimals[hash..].contains('0'));
    if !hash_before_zero && integer.contains('0') {
        return None;
    }
    let places: usize = decimals.len();
    let (integer_digits, fraction_digits) = rounded_digits(value, places);
    let significant: usize = fraction_digits.trim_end_matches('0').len();
    let padding: usize = decimals
        .chars()
        .skip(significant)
        .filter(|ch| *ch == '0')
        .count();
    let fraction: String = format!("{}{}", &fraction_digits[..significant], "0".repeat(padding));
    let integer_text: String = integer_part(&integer_digits, integer);
    let negative: bool = value < 0.0
        && (integer_text.chars().any(|ch| ch != '0' && ch != ',')
            || fraction.chars().any(|ch| ch != '0'));
    Some(format!(
        "{}{integer_text}.{fraction}",
        if negative { "-" } else { "" }
    ))
}

/// A one-section percentage whose integer part groups or pads (`0,00%`,
/// `#,##0%`), which the dependency's percentage path ignores: Excel prints
/// 0.1234 as `012%` with `0,00%` and 12.3456 as `1,235%`.
pub(super) fn grouped_percent_text(value: f64, format: &str) -> Option<String> {
    let body: &str = format.strip_suffix('%')?;
    let (integer, decimals) = body.split_once('.').unwrap_or((body, ""));
    if integer.is_empty()
        || !integer.chars().all(|ch| matches!(ch, '#' | '0' | ','))
        || !decimals.chars().all(|ch| ch == '0')
        || !value.is_finite()
    {
        return None;
    }
    let zeros: usize = integer.chars().filter(|ch| *ch == '0').count();
    if !integer.trim_end_matches(',').contains(',') && zeros <= 1 {
        return None;
    }
    // Shift the decimal digits rather than multiply the double, so a tie
    // such as 1.065 stays 106.5.
    let text: String = format!("{}", value.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let fraction: String = format!("{fraction}00");
    let shifted: String = format!("{whole}{}.{}", &fraction[..2], &fraction[2..]);
    let shifted: f64 = shifted.parse().ok()?;
    let (integer_digits, fraction_digits) = rounded_digits(shifted, decimals.len());
    let integer_text: String = integer_part(&integer_digits, integer);
    let negative: bool = value < 0.0
        && (integer_text.chars().any(|ch| ch != '0' && ch != ',')
            || fraction_digits.chars().any(|ch| ch != '0'));
    let sign: &str = if negative { "-" } else { "" };
    Some(if decimals.is_empty() {
        format!("{sign}{integer_text}%")
    } else {
        format!("{sign}{integer_text}.{fraction_digits}%")
    })
}

/// Whether a fraction format whose integer part is a lone `#` before a
/// space (`# ?/?`) prints that space ahead of a proper fraction: the `#`
/// prints nothing for a value below one, and Excel keeps the literal, so
/// `TEXT(0.25,"# ?/?")` is ` 1/4`.
pub(super) fn keeps_blank_integer_space(value: f64, format: &str) -> bool {
    value > 0.0
        && value < 1.0
        && format.starts_with("# ")
        && !format.contains(';')
        && format.contains('/')
}

/// Whether `format` is one section with a condition (`[<99]#" abc"`) that
/// `value` fails: Excel then prints the number in General, so 150 is `150`.
pub(super) fn fails_its_only_condition(value: f64, format: &str) -> bool {
    if code_positions(format).iter().any(|(_, ch)| *ch == ';') {
        return false;
    }
    let mut rest: &str = format;
    while let Some(after) = rest.strip_prefix('[') {
        let Some(close) = after.find(']') else {
            return false;
        };
        let control: &str = after[..close].trim();
        rest = &after[close + 1..];
        let (operator, number) = ["<=", ">=", "<>", "<", ">", "="]
            .iter()
            .find_map(|operator| control.strip_prefix(operator).map(|tail| (*operator, tail)))
            .unwrap_or(("", ""));
        if operator.is_empty() {
            continue;
        }
        let Ok(limit) = number.trim().parse::<f64>() else {
            return false;
        };
        let met: bool = match operator {
            "<=" => value <= limit,
            ">=" => value >= limit,
            "<>" => value != limit,
            "<" => value < limit,
            ">" => value > limit,
            _ => value == limit,
        };
        return !met;
    }
    false
}

/// One piece of a time-only format section.
enum TimePart {
    Literal(String),
    /// `h`, `m` or `s`, its width, and whether it is elapsed (`[h]`).
    Code(char, usize, bool),
    /// Decimal places of the seconds.
    Fraction(usize),
}

/// A one-section format of time codes only (`[h]:m:s.000`, `mm:ss.0`,
/// `[h]" hrs "mm`), as pieces; `None` for anything else.
fn time_parts(format: &str) -> Option<Vec<TimePart>> {
    let chars: Vec<char> = format.chars().collect();
    let mut parts: Vec<TimePart> = Vec::new();
    let mut index: usize = 0;
    while index < chars.len() {
        let ch: char = chars[index];
        match ch {
            '"' => {
                let close: usize = chars[index + 1..].iter().position(|ch| *ch == '"')?;
                parts.push(TimePart::Literal(
                    chars[index + 1..index + 1 + close].iter().collect(),
                ));
                index += close + 2;
            }
            '\\' => {
                parts.push(TimePart::Literal(chars.get(index + 1)?.to_string()));
                index += 2;
            }
            '[' => {
                let close: usize = chars[index + 1..].iter().position(|ch| *ch == ']')?;
                let control: String = chars[index + 1..index + 1 + close]
                    .iter()
                    .collect::<String>()
                    .to_ascii_lowercase();
                let code: char = control.chars().next()?;
                if !matches!(code, 'h' | 'm' | 's') || control.chars().any(|ch| ch != code) {
                    return None;
                }
                parts.push(TimePart::Code(code, control.len(), true));
                index += close + 2;
            }
            '.' if matches!(parts.last(), Some(TimePart::Code('s', _, _))) => {
                let zeros: usize = chars[index + 1..]
                    .iter()
                    .take_while(|ch| **ch == '0')
                    .count();
                if zeros == 0 {
                    return None;
                }
                parts.push(TimePart::Fraction(zeros));
                index += zeros + 1;
            }
            _ if matches!(ch.to_ascii_lowercase(), 'h' | 'm' | 's') => {
                let code: char = ch.to_ascii_lowercase();
                let run: usize = chars[index..]
                    .iter()
                    .take_while(|next| next.to_ascii_lowercase() == code)
                    .count();
                parts.push(TimePart::Code(code, run, false));
                index += run;
            }
            ':' | ' ' | '-' | '/' | ',' | '(' | ')' => {
                parts.push(TimePart::Literal(ch.to_string()));
                index += 1;
            }
            _ => return None,
        }
    }
    let codes: Vec<(char, bool)> = parts
        .iter()
        .filter_map(|part| match part {
            TimePart::Code(code, _, elapsed) => Some((*code, *elapsed)),
            _ => None,
        })
        .collect();
    // A plain `m` is the minute only after an hour code or before a second
    // code, whatever literals stand between; otherwise it is the month.
    let minutes: bool = codes.iter().enumerate().all(|(index, (code, elapsed))| {
        *code != 'm'
            || *elapsed
            || (index > 0 && codes[index - 1].0 == 'h')
            || codes.get(index + 1).is_some_and(|next| next.0 == 's')
    });
    (!codes.is_empty() && minutes).then_some(parts)
}

/// `value` formatted with a time-only format section, which the dependency
/// misreads (`s` before decimals, `mm` after quoted text), probed with
/// `TEXT` in Windows Excel (issue #2687). A code of the elapsed unit after
/// the elapsed one repeats its total (`[s]" "ss` prints 7384 twice).
///
/// `Some(None)` where Excel's `TEXT` is `#VALUE!`: an elapsed code after
/// a minute code, or a negative time in the 1900 date system, unless every
/// code is the elapsed hours or seconds with no decimals (`[s]`, `[h]" "hh`).
/// In the 1904 system a negative time prints with a minus sign. `None` for
/// other formats.
pub(super) fn time_text(value: f64, format: &str, date1904: bool) -> Option<Option<String>> {
    let parts: Vec<TimePart> = time_parts(format)?;
    if !value.is_finite() {
        return None;
    }
    let codes: Vec<(char, usize, bool)> = parts
        .iter()
        .filter_map(|part| match part {
            TimePart::Code(code, width, elapsed) => Some((*code, *width, *elapsed)),
            _ => None,
        })
        .collect();
    // An elapsed code after a minute code is `#VALUE!` (`h:m" "[ss]`); after
    // other codes it counts its own total (`h" "[s]`).
    let after_minutes: bool = codes.iter().enumerate().any(|(index, code)| {
        code.2
            && codes[..index]
                .iter()
                .any(|before| before.0 == 'm' && !before.2)
    });
    if after_minutes {
        return Some(None);
    }
    let places: usize = parts
        .iter()
        .find_map(|part| match part {
            TimePart::Fraction(places) => Some(*places),
            _ => None,
        })
        .unwrap_or(0);
    let elapsed_unit: Option<char> = codes.iter().find(|code| code.2).map(|code| code.0);
    let signed_in_1900: bool = places == 0
        && matches!(elapsed_unit, Some('h' | 's'))
        && codes.iter().all(|code| Some(code.0) == elapsed_unit);
    if value < 0.0 && !date1904 && !signed_in_1900 {
        return Some(None);
    }
    let scale: f64 = 10f64.powi(places as i32);
    let ticks: f64 = (value.abs() * 86_400.0 * scale).round();
    let fraction: u64 = (ticks % scale) as u64;
    let seconds: u64 = (ticks / scale).floor() as u64;
    let mut text: String = String::new();
    if value < 0.0 && ticks > 0.0 {
        text.push('-');
    }
    for part in &parts {
        match part {
            TimePart::Literal(literal) => text.push_str(literal),
            TimePart::Fraction(places) => {
                text.push('.');
                text.push_str(&format!("{fraction:0places$}"));
            }
            TimePart::Code(code, width, elapsed) => {
                let elapsed: bool = *elapsed || elapsed_unit == Some(*code);
                let amount: u64 = match (code, elapsed) {
                    ('h', true) => seconds / 3600,
                    ('h', false) => seconds / 3600 % 24,
                    ('m', true) => seconds / 60,
                    ('m', false) => seconds / 60 % 60,
                    ('s', true) => seconds,
                    _ => seconds % 60,
                };
                let width: usize = (*width).clamp(1, 2).max(if elapsed { *width } else { 1 });
                text.push_str(&format!("{amount:0width$}"));
            }
        }
    }
    Some(Some(text))
}

#[cfg(test)]
#[path = "xlsx_format_codes_tests.rs"]
mod tests;
