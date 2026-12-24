//! What a date field (`<a:fld type="datetime1">` and its kin) prints.
//!
//! PowerPoint does not print the text such a field saves: it writes the
//! moment of the export in the field's format, which depends on the language
//! of its text. `pptx_date_formats.tsv` holds the formats and names, checked
//! against a deck with every field type in 50 languages.

use crate::config::{SlideDate, SlideMoment};

const FORMATS: &str = include_str!("pptx_date_formats.tsv");

/// Columns of [`FORMATS`] before the 13 patterns.
const NAME_COLUMNS: usize = 8;

const ENGLISH_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const ENGLISH_DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// The moment the date fields of a deck print, or `None` to print what they
/// save.
pub(super) fn moment(date: SlideDate) -> Option<SlideMoment> {
    match date {
        SlideDate::Export => Some(SlideMoment::now()),
        SlideDate::Stored => None,
        SlideDate::At(moment) => Some(moment),
    }
}

/// The text a field of `field_type` prints at `moment`, or `None` when it is
/// not a date field or its format is not known.
pub(super) fn field_text(
    field_type: &str,
    language: Option<&str>,
    moment: SlideMoment,
) -> Option<String> {
    let number: usize = match field_type.strip_prefix("datetime")? {
        "" | "FigureOut" => 1,
        number => number.parse().ok()?,
    };
    if !(1..=13).contains(&number) {
        return None;
    }
    let row = row(language.unwrap_or("en-US"))?;
    let pattern = row.get(NAME_COLUMNS + number - 1)?;
    (*pattern != "-").then(|| format(pattern, &row, moment).trim_end().to_string())
}

/// The formats of a language, or those of its nearest relative: PowerPoint
/// knows more regions than the table lists.
fn row(language: &str) -> Option<Vec<&'static str>> {
    let rows = || FORMATS.lines().filter(|line| !line.starts_with('#'));
    let tag = |line: &'static str| line.split('\t').next().unwrap_or_default();
    let primary = |tag: &str| {
        tag.split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_lowercase()
    };
    let wanted = primary(language);
    rows()
        .find(|line| tag(line).eq_ignore_ascii_case(language))
        .or_else(|| {
            // English outside the listed regions is the international kind.
            rows().find(|line| primary(tag(line)) == wanted && tag(line) != "en-US")
        })
        .map(|line| line.split('\t').collect())
}

fn format(pattern: &str, row: &[&str], moment: SlideMoment) -> String {
    let column = |index: usize| row.get(index).copied().unwrap_or_default();
    let name = |list: &str, index: usize| -> String {
        list.split('/').nth(index).unwrap_or_default().to_string()
    };
    let alone = |with_day: usize| match column(with_day + 1) {
        "" => column(with_day),
        other => other,
    };
    let month = usize::from(moment.month.saturating_sub(1)).min(11);
    let day = weekday(moment);
    let hour = u32::from(moment.hour);
    let clock = (hour + 11) % 12 + 1;

    let mut out = String::new();
    let mut characters = pattern.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\'' {
            out.extend(characters.by_ref().take_while(|next| *next != '\''));
            continue;
        }
        if !character.is_ascii_alphabetic() {
            out.push(character);
            continue;
        }
        let mut count = 1;
        while characters.next_if_eq(&character).is_some() {
            count += 1;
        }
        let digits = |value: u32| match count {
            1 => value.to_string(),
            _ => format!("{value:02}"),
        };
        out.push_str(&match (character, count) {
            ('d', 4) => name(column(5), day),
            ('e', _) => ENGLISH_DAYS[day].to_string(),
            ('d', _) => digits(u32::from(moment.day)),
            ('M', 4) => name(column(1), month),
            ('N', 4) => name(alone(1), month),
            ('M', 3) => name(column(3), month),
            ('N', _) => name(alone(3), month),
            ('L', 4) => ENGLISH_MONTHS[month].to_string(),
            ('L', _) => ENGLISH_MONTHS[month][..3].to_string(),
            ('M', _) => digits(u32::from(moment.month)),
            ('y', 4) => format!("{:04}", moment.year),
            ('y', _) => format!("{:02}", moment.year % 100),
            ('H', _) => digits(hour),
            ('h', _) => digits(clock),
            ('m', _) => digits(u32::from(moment.minute)),
            ('s', _) => digits(u32::from(moment.second)),
            ('t', _) => column(if hour < 12 { 6 } else { 7 }).to_string(),
            ('a', _) => if hour < 12 { "AM" } else { "PM" }.to_string(),
            _ => String::new(),
        });
    }
    out
}

/// The day of the week, 0 for Sunday, by Sakamoto's method.
fn weekday(moment: SlideMoment) -> usize {
    const SHIFT: [u32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let month = usize::from(moment.month.saturating_sub(1)).min(11);
    let year = u32::from(moment.year) + 400 - u32::from(month < 2);
    ((year + year / 4 - year / 100 + year / 400 + SHIFT[month] + u32::from(moment.day)) % 7)
        as usize
}

#[cfg(test)]
#[path = "pptx_date_fields_tests.rs"]
mod tests;
