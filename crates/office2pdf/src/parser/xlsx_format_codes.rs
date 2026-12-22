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

#[path = "xlsx_format_locale_names.rs"]
mod locale_names;

/// The locale a format's `[$-LCID]` or `[$symbol-LCID]` prefix names: the
/// low 16 bits of its hexadecimal tag (the bits above pick a calendar or
/// numeral system).
fn format_lcid(format: &str) -> Option<u32> {
    let mut rest: &str = format;
    while let Some(start) = rest.find("[$") {
        let after: &str = &rest[start + 2..];
        let end: usize = after.find(']')?;
        let tag: &str = &after[..end];
        if let Some((_, hex)) = tag.rsplit_once('-')
            && let Ok(lcid) = u32::from_str_radix(hex, 16)
        {
            return Some(lcid & 0xFFFF);
        }
        rest = &after[end..];
    }
    None
}

/// The month (0 for January) and weekday (0 for Sunday) Excel shows for
/// date serial `value`.
fn month_and_weekday(value: f64, date1904: bool) -> Option<(usize, usize)> {
    if !value.is_finite() || !(0.0..2_958_466.0).contains(&value) {
        return None;
    }
    let serial: i64 = (value + 0.5 / 86_400.0).floor() as i64;
    let weekday: i64 = if date1904 {
        (serial + 1461).rem_euclid(7)
    } else {
        (serial - 1).rem_euclid(7)
    };
    let (_, month, _) = civil_date(serial, date1904);
    Some(((month - 1) as usize, weekday as usize))
}

/// `format` with its month and weekday names (`mmm`, `mmmm`, `mmmmm`,
/// `ddd`, `dddd`) written as the quoted names of the locale its `[$-LCID]`
/// prefix names, for date serial `value`: Windows Excel prints a Czech
/// `[$-405]mmmm` as `leden`, where the formatting dependency prints the
/// English `January`. `None` when the format names no tabled locale or
/// holds no names.
pub(super) fn with_locale_date_names(value: f64, format: &str, date1904: bool) -> Option<String> {
    let lcid: u32 = format_lcid(format)?;
    let names = locale_names::LOCALES
        .iter()
        .find(|names| names.lcid == lcid)?;
    let (month, weekday) = month_and_weekday(value, date1904)?;
    let positions: Vec<(usize, char)> = code_positions(format);
    let mut replacements: Vec<(usize, usize, String)> = Vec::new();
    let mut index: usize = 0;
    while index < positions.len() {
        let ch: char = positions[index].1.to_ascii_lowercase();
        let mut end: usize = index + 1;
        while end < positions.len()
            && positions[end].1.to_ascii_lowercase() == ch
            && positions[end].0 == positions[end - 1].0 + 1
        {
            end += 1;
        }
        let run: usize = end - index;
        let name: Option<String> = match (ch, run) {
            ('m', 3) => Some(names.months_short[month].to_string()),
            ('m', 5) => names.months_long[month].chars().next().map(String::from),
            ('m', 4..) => Some(names.months_long[month].to_string()),
            ('d', 3) => Some(names.days_short[weekday].to_string()),
            ('d', 4..) => Some(names.days_long[weekday].to_string()),
            _ => None,
        };
        if let Some(name) = name {
            let start_byte: usize = positions[index].0;
            let end_byte: usize = positions[end - 1].0 + 1;
            replacements.push((start_byte, end_byte, format!("\"{name}\"")));
        }
        index = end;
    }
    if replacements.is_empty() {
        return None;
    }
    let mut rewritten: String = String::with_capacity(format.len() + 16);
    let mut last: usize = 0;
    for (start, end, text) in replacements {
        rewritten.push_str(&format[last..start]);
        rewritten.push_str(&text);
        last = end;
    }
    rewritten.push_str(&format[last..]);
    Some(rewritten)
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
    /// A date code beside an elapsed one: `m` (the month), `d` (the day)
    /// or `y` (the year), and its width.
    Date(char, usize),
}

/// A one-section format of time codes (`[h]:m:s.000`, `mm:ss.0`,
/// `[h]" hrs "mm`), as pieces; `None` for anything else. A format with an
/// elapsed code may also hold numeric date codes (`[m]:mm` prints the
/// month after the minutes).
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
            '.' if matches!(
                parts.last(),
                Some(TimePart::Code('s', _, _) | TimePart::Code('m', _, false))
            ) =>
            {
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
            _ if matches!(ch.to_ascii_lowercase(), 'h' | 'm' | 's' | 'd' | 'y') => {
                let code: char = ch.to_ascii_lowercase();
                let run: usize = chars[index..]
                    .iter()
                    .take_while(|next| next.to_ascii_lowercase() == code)
                    .count();
                match code {
                    'd' if run <= 2 => parts.push(TimePart::Date('d', run)),
                    'y' => parts.push(TimePart::Date('y', run)),
                    'd' => return None,
                    'm' if run > 2 => return None,
                    _ => parts.push(TimePart::Code(code, run, false)),
                }
                index += run;
            }
            ':' | ' ' | '-' | '/' | ',' | '(' | ')' => {
                parts.push(TimePart::Literal(ch.to_string()));
                index += 1;
            }
            _ => return None,
        }
    }
    // A plain `m` is the minute after an hour code or a plain second code,
    // or before a plain second code, whatever literals stand between;
    // otherwise it is the month (`[m]:mm` and `mm:[ss]` print the month).
    let codes: Vec<(char, bool)> = parts
        .iter()
        .filter_map(|part| match part {
            TimePart::Code(code, _, elapsed) => Some((*code, *elapsed)),
            TimePart::Date(code, _) => Some((*code, false)),
            _ => None,
        })
        .collect();
    let mut code_index: usize = 0;
    for part in &mut parts {
        let TimePart::Code(code, width, elapsed) = *part else {
            if matches!(part, TimePart::Date(..)) {
                code_index += 1;
            }
            continue;
        };
        let at: usize = code_index;
        code_index += 1;
        if code != 'm' || elapsed {
            continue;
        }
        let minute: bool = (at > 0 && matches!(codes[at - 1], ('h', _) | ('s', false)))
            || codes.get(at + 1).is_some_and(|next| *next == ('s', false));
        if !minute {
            *part = TimePart::Date('m', width);
        }
    }
    let has_time: bool = parts.iter().any(|part| matches!(part, TimePart::Code(..)));
    let has_elapsed: bool = parts
        .iter()
        .any(|part| matches!(part, TimePart::Code(_, _, true)));
    let has_date: bool = parts.iter().any(|part| matches!(part, TimePart::Date(..)));
    (has_time && (has_elapsed || !has_date)).then_some(parts)
}

/// The year, month and day Excel shows for whole day serial `days`: the
/// 1900 system shows serial 0 as 0 January 1900 and serial 60 as the
/// fictitious 29 February 1900.
fn civil_date(days: i64, date1904: bool) -> (i64, i64, i64) {
    let since_epoch: i64 = if date1904 {
        days - 24_107
    } else if days <= 31 {
        return (1900, 1, days);
    } else if days <= 60 {
        return (1900, 2, days - 31);
    } else {
        days - 25_569
    };
    // Howard Hinnant's `civil_from_days`, from 1970-01-01.
    let z: i64 = since_epoch + 719_468;
    let era: i64 = z.div_euclid(146_097);
    let doe: i64 = z - era * 146_097;
    let yoe: i64 = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy: i64 = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp: i64 = (5 * doy + 2) / 153;
    let day: i64 = doy - (153 * mp + 2) / 5 + 1;
    let month: i64 = if mp < 10 { mp + 3 } else { mp - 9 };
    let year: i64 = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// `value` formatted with a time-only format section, which the dependency
/// misreads (`s` before decimals, `mm` after quoted text), probed with
/// `TEXT` in Windows Excel (issues #2687 and #2698). A code of the elapsed
/// unit after the elapsed one repeats its total (`[s]" "ss` prints 7384
/// twice).
///
/// Elapsed codes count from zero in both date systems. An elapsed code
/// after a plain second or minute code, or after the month, does not count
/// the time: Windows Excel prints half a day plus the seconds digits read as
/// days (`s:[h]` prints `7:184` for 2:03:07.2).
///
/// `Some(None)` where Excel's `TEXT` is `#VALUE!`: elapsed minutes after an
/// hour code, elapsed seconds after a minute code, or a negative time in
/// the 1900 date system, unless every code is the elapsed hours or seconds
/// with no decimals (`[s]`, `[h]" "hh`). In the 1904 system a negative time
/// prints with a minus sign. `None` for other formats.
pub(super) fn time_text(value: f64, format: &str, date1904: bool) -> Option<Option<String>> {
    let parts: Vec<TimePart> = time_parts(format)?;
    if !value.is_finite() {
        return None;
    }
    let codes: Vec<(char, usize, bool)> = parts
        .iter()
        .filter_map(|part| match part {
            TimePart::Code(code, width, elapsed) => Some((*code, *width, *elapsed)),
            TimePart::Date(code, width) => Some((code.to_ascii_uppercase(), *width, false)),
            _ => None,
        })
        .collect();
    // `h:[mm]` and `h:m" "[ss]` are `#VALUE!`; `h" "[s]` counts its own
    // total and `s:m" "[hh]` prints the half-day reading.
    let invalid: bool = codes.iter().enumerate().any(|(index, code)| {
        let before = &codes[..index];
        code.2
            && ((code.0 == 'm' && before.iter().any(|before| before.0 == 'h' && !before.2))
                || (code.0 == 's' && before.iter().any(|before| before.0 == 'm' && !before.2)))
    });
    if invalid {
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
    let (year, month, day) = civil_date((seconds / 86_400) as i64, date1904);
    // The half-day reading of an elapsed code after a plain second, minute
    // or month code: the seconds past the shown minute, as days, plus half
    // a day.
    let exact_seconds: f64 = value.abs() * 86_400.0;
    let rounded_seconds: f64 = exact_seconds.round();
    let half_day_reading: f64 = 0.5 + (exact_seconds - 60.0 * (rounded_seconds / 60.0).floor());
    let mut text: String = String::new();
    if value < 0.0 && ticks > 0.0 {
        text.push('-');
    }
    let mut seen: Vec<(char, bool)> = Vec::new();
    for part in &parts {
        match part {
            TimePart::Literal(literal) => text.push_str(literal),
            TimePart::Fraction(places) => {
                text.push('.');
                text.push_str(&format!("{fraction:0places$}"));
            }
            TimePart::Date(code, width) => {
                seen.push((code.to_ascii_uppercase(), false));
                match code {
                    'y' if *width <= 2 => text.push_str(&format!("{:02}", year.rem_euclid(100))),
                    'y' => text.push_str(&format!("{year:04}")),
                    'm' => text.push_str(&format!("{month:0width$}", width = *width)),
                    _ => text.push_str(&format!("{day:0width$}", width = *width)),
                }
            }
            TimePart::Code(code, width, elapsed) => {
                let reads_half_day: bool = *elapsed
                    && seen
                        .iter()
                        .any(|(before, elapsed)| !elapsed && matches!(before, 's' | 'm' | 'M'));
                seen.push((*code, *elapsed));
                let elapsed: bool = *elapsed || elapsed_unit == Some(*code);
                let amount: u64 = if reads_half_day {
                    let per_day: f64 = match code {
                        'h' => 24.0,
                        'm' => 1440.0,
                        _ => 86_400.0,
                    };
                    (half_day_reading * per_day).floor().max(0.0) as u64
                } else {
                    match (code, elapsed) {
                        ('h', true) => seconds / 3600,
                        ('h', false) => seconds / 3600 % 24,
                        ('m', true) => seconds / 60,
                        ('m', false) => seconds / 60 % 60,
                        ('s', true) => seconds,
                        _ => seconds % 60,
                    }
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
