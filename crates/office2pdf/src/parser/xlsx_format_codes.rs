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
/// with no digit placeholder `e` is the year (`e` and `ee` print `2023`) and
/// the era code `g` prints nothing, as Excel does outside the locales with
/// eras. An empty `[$]` prefix is dropped, and so is a locale's before
/// `General`, which the dependency prints as the word.
pub(super) fn with_known_date_codes(format: &str) -> Cow<'_, str> {
    if let Some(rest) = format.strip_prefix("[$]") {
        return Cow::Owned(with_known_date_codes(rest).into_owned());
    }
    if let Some((_, rest)) = format
        .strip_prefix("[$-")
        .and_then(|tag| tag.split_once(']'))
        && rest.eq_ignore_ascii_case("general")
    {
        return Cow::Owned(rest.to_string());
    }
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
            if !matches!(ch, 'a' | 'e' | 'g') {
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
            } else if ch == 'g' && !has_digits {
                replacements.push((start_byte, end_byte, String::new()));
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

#[path = "xlsx_format_numbers.rs"]
mod numbers;

/// `value` printed with a number format of digit placeholders, literals and
/// currency symbols, spaces at its ends trimmed; `None` for a format of
/// another kind (dates, fractions, exponents, General, repeat fills,
/// conditions), which stays with the dependency.
///
/// A format with one section prints a negative number's minus sign before
/// everything else (`-(5)` with `(0)`); a section for negative numbers says
/// itself how they look.
pub(super) fn number_text(value: f64, format: &str) -> Option<String> {
    let sections: Vec<&str> = super::xlsx_cells::number_format_sections(format)?;
    let section: &str = super::xlsx_cells::selected_number_format_section(format, value)?;
    let (text, shows_digit) = numbers::section_text(value, section)?;
    let sign: &str = if value < 0.0 && sections.len() == 1 && shows_digit {
        "-"
    } else {
        ""
    };
    Some(format!("{sign}{text}").trim().to_string())
}

/// The digit zero of the script a format's `[$-NNxxxxxx]` prefix names, `NN`
/// being the numeral system. Excel prints the digits in it and leaves the
/// separators as they are; the language in the low bytes plays no part.
pub(super) fn native_zero(format: &str) -> Option<char> {
    let tag: &str = format.split_once("[$")?.1.split_once(']')?.0;
    let hex: &str = tag.rsplit_once('-')?.1;
    let numerals: u32 = u32::from_str_radix(hex, 16).ok()? >> 24;
    let zero: u32 = match numerals {
        0x02 => 0x0660, // Arabic-Indic
        0x03 => 0x06F0, // Extended Arabic-Indic (Persian)
        0x04 => 0x0966, // Devanagari
        0x05 => 0x09E6, // Bengali
        0x06 => 0x0A66, // Gurmukhi
        0x07 => 0x0AE6, // Gujarati
        0x08 => 0x0B66, // Odia
        0x09 => 0x0BE6, // Tamil
        0x0A => 0x0C66, // Telugu
        0x0B => 0x0CE6, // Kannada
        0x0C => 0x0D66, // Malayalam
        0x0D => 0x0E50, // Thai
        0x0E => 0x0ED0, // Lao
        0x0F => 0x0F20, // Tibetan
        0x10 => 0x1040, // Myanmar
        0x12 => 0x17E0, // Khmer
        0x13 => 0x1810, // Mongolian
        _ => return None,
    };
    char::from_u32(zero)
}

/// `text` with its ASCII digits written in the script whose zero is `zero`.
pub(super) fn in_native_digits(text: &str, zero: char) -> String {
    text.chars()
        .map(|ch| {
            ch.to_digit(10)
                .and_then(|digit| char::from_u32(u32::from(zero) + digit))
                .unwrap_or(ch)
        })
        .collect()
}

/// `format` with its Japanese era codes written as the quoted era and year
/// of date serial `value`, under a Japanese locale prefix (`[$-411]`, or the
/// `[$-ja-JP-x-gannen]` that prints an era's first year as `元`): `g` is the
/// era's initial, `gg` its first character, `ggg` its name, and `e` and `ee`
/// the year in it. `None` for any other format: elsewhere `g` prints nothing
/// and `e` is the calendar year.
pub(super) fn with_japanese_era(value: f64, format: &str, date1904: bool) -> Option<String> {
    let tag: &str = format.split_once("[$-")?.1.split_once(']')?.0;
    let japanese: bool = tag.to_ascii_lowercase().starts_with("ja-jp")
        || u32::from_str_radix(tag, 16).is_ok_and(|lcid| lcid & 0xFFFF == 0x411);
    // The letters of `General` are no era codes.
    if !japanese
        || format.to_ascii_lowercase().contains("general")
        || !value.is_finite()
        || !(0.0..2_958_466.0).contains(&value)
    {
        return None;
    }
    // Each era with the date it began on.
    const ERAS: [((i64, i64, i64), &str, &str); 5] = [
        ((2019, 5, 1), "R", "令和"),
        ((1989, 1, 8), "H", "平成"),
        ((1926, 12, 25), "S", "昭和"),
        ((1912, 7, 30), "T", "大正"),
        ((1868, 1, 25), "M", "明治"),
    ];
    let date: (i64, i64, i64) = civil_date(value.floor() as i64, date1904);
    let (start, initial, name) = ERAS.iter().find(|(start, _, _)| date >= *start)?;
    let year: i64 = date.0 - start.0 + 1;
    let positions: Vec<(usize, char)> = code_positions(format);
    // The sections that print a number, whose `E` is an exponent's.
    let mut section: usize = 0;
    let mut number_sections: Vec<usize> = Vec::new();
    for (_, ch) in &positions {
        match ch {
            ';' => section += 1,
            '0' | '#' | '?' if number_sections.last() != Some(&section) => {
                number_sections.push(section);
            }
            _ => {}
        }
    }
    section = 0;
    let mut rewritten = String::new();
    let mut last: usize = 0;
    let mut index: usize = 0;
    while index < positions.len() {
        let (byte, ch) = positions[index];
        let ch: char = ch.to_ascii_lowercase();
        let run: usize = positions[index..]
            .iter()
            .enumerate()
            .take_while(|(offset, (at, other))| {
                *at == byte + offset && other.to_ascii_lowercase() == ch
            })
            .count();
        section += if ch == ';' { run } else { 0 };
        let text: Option<String> = match (ch, run) {
            _ if number_sections.binary_search(&section).is_ok() => None,
            ('g', 1) => Some(initial.to_string()),
            ('g', 2) => name.chars().next().map(String::from),
            ('g', _) => Some(name.to_string()),
            ('e', _) if year == 1 && tag.to_ascii_lowercase().ends_with("gannen") => {
                Some("元".to_string())
            }
            ('e', 1) => Some(year.to_string()),
            ('e', _) => Some(format!("{year:02}")),
            _ => None,
        };
        if let Some(text) = text {
            rewritten.push_str(&format[last..byte]);
            rewritten.push('"');
            rewritten.push_str(&text);
            rewritten.push('"');
            last = byte + run;
        }
        index += run;
    }
    (last > 0).then(|| {
        rewritten.push_str(&format[last..]);
        // The dependency knows prefixes by number only.
        rewritten.replace(&format!("[$-{tag}]"), "[$-411]")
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
