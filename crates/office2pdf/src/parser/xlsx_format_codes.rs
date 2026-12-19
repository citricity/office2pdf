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

#[cfg(test)]
#[path = "xlsx_format_codes_tests.rs"]
mod tests;
