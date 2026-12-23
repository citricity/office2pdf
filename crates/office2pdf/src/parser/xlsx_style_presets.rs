//! Excel's built-in table and pivot table styles, as ECMA-376 Part 1 states
//! them (the `presetTableStyles` of its SpreadsheetML styles annex).
//!
//! Each family runs in bands of seven: a style without an accent, then
//! accents 1 to 6. Within a band the accented styles differ by the accent
//! alone, so each band is stored twice: its accent-less member and the
//! pattern its accented members share.
//!
//! One line states one element: its name, then what its differential format
//! sets. Colours are `lt` and `dk` (the theme's `lt1` and `dk1`), `ac` (the
//! style's accent), `nx` (the accent after it) or `ac1`, with a tint in
//! percent; a border side is `style/colour`, or `none` for one the style
//! states to be bare.

use super::custom_styles::{ElementFormats, side_rule};
use super::range_style::{ElementFormat, Rule};
use super::{StylePalette, tint};
use crate::ir::Color;

type Band = &'static [&'static str];

const TABLE_LIGHT: &[&[&str]] = &[
    // TableStyleLight1
    &[
        "wholeTable ink=dk top=thin/dk bottom=thin/dk",
        "headerRow bold ink=dk bottom=thin/dk",
        "totalRow bold ink=dk top=thin/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=lt-15",
        "firstColumnStripe fill=lt-15",
    ],
    // TableStyleLight2..7
    &[
        "wholeTable ink=ac-25 top=thin/ac bottom=thin/ac",
        "headerRow bold ink=ac-25 bottom=thin/ac",
        "totalRow bold ink=ac-25 top=thin/ac",
        "firstColumn bold ink=ac-25",
        "lastColumn bold ink=ac-25",
        "firstRowStripe fill=ac+80",
        "firstColumnStripe fill=ac+80",
    ],
    // TableStyleLight8
    &[
        "wholeTable ink=dk left=thin/dk right=thin/dk top=thin/dk bottom=thin/dk",
        "headerRow bold ink=lt fill=dk",
        "totalRow bold ink=dk top=double/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe top=thin/dk",
        "secondRowStripe top=thin/dk",
        "firstColumnStripe left=thin/dk",
        "secondColumnStripe left=thin/dk",
    ],
    // TableStyleLight9..14
    &[
        "wholeTable ink=dk left=thin/ac right=thin/ac top=thin/ac bottom=thin/ac",
        "headerRow bold ink=lt fill=ac",
        "totalRow bold ink=dk top=double/ac",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe top=thin/ac",
        "secondRowStripe top=thin/ac",
        "firstColumnStripe left=thin/ac",
        "secondColumnStripe left=thin/ac",
    ],
    // TableStyleLight15
    &[
        "wholeTable ink=dk left=thin/dk right=thin/dk top=thin/dk bottom=thin/dk vertical=thin/dk horizontal=thin/dk",
        "headerRow bold ink=dk bottom=medium/dk",
        "totalRow bold ink=dk top=double/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=lt-15",
        "firstColumnStripe fill=lt-15",
    ],
    // TableStyleLight16..21
    &[
        "wholeTable ink=dk left=thin/ac right=thin/ac top=thin/ac bottom=thin/ac vertical=thin/ac horizontal=thin/ac",
        "headerRow bold ink=dk bottom=medium/ac",
        "totalRow bold ink=dk top=double/ac",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=ac+80",
        "firstColumnStripe fill=ac+80",
    ],
];

const TABLE_MEDIUM: &[&[&str]] = &[
    // TableStyleMedium1
    &[
        "wholeTable ink=dk left=thin/dk right=thin/dk top=thin/dk bottom=thin/dk horizontal=thin/dk",
        "headerRow bold ink=lt fill=dk",
        "totalRow bold ink=dk top=double/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=lt-15",
        "firstColumnStripe fill=lt-15",
    ],
    // TableStyleMedium2..7
    &[
        "wholeTable ink=dk left=thin/ac+40 right=thin/ac+40 top=thin/ac+40 bottom=thin/ac+40 horizontal=thin/ac+40",
        "headerRow bold ink=lt fill=ac",
        "totalRow bold ink=dk top=double/ac",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=ac+80",
        "firstColumnStripe fill=ac+80",
    ],
    // TableStyleMedium8
    &[
        "wholeTable ink=dk fill=lt-15 vertical=thin/lt horizontal=thin/lt",
        "headerRow bold ink=lt fill=dk bottom=thick/lt",
        "totalRow bold ink=lt fill=dk top=thick/lt",
        "firstColumn bold ink=lt fill=dk",
        "lastColumn bold ink=lt fill=dk",
        "firstRowStripe fill=lt-35",
        "firstColumnStripe fill=lt-35",
    ],
    // TableStyleMedium9..14
    &[
        "wholeTable ink=dk fill=ac+80 vertical=thin/lt horizontal=thin/lt",
        "headerRow bold ink=lt fill=ac bottom=thick/lt",
        "totalRow bold ink=lt fill=ac top=thick/lt",
        "firstColumn bold ink=lt fill=ac",
        "lastColumn bold ink=lt fill=ac",
        "firstRowStripe fill=ac+60",
        "firstColumnStripe fill=ac+60",
    ],
    // TableStyleMedium15
    &[
        "wholeTable ink=dk left=thin/dk right=thin/dk top=medium/dk bottom=medium/dk vertical=thin/dk horizontal=thin/dk",
        "headerRow bold ink=lt fill=dk bottom=medium/dk",
        "totalRow top=double/dk",
        "firstColumn bold ink=lt fill=dk",
        "lastColumn bold ink=lt fill=dk",
        "firstRowStripe fill=lt-15",
        "firstColumnStripe fill=lt-15",
    ],
    // TableStyleMedium16..21
    &[
        "wholeTable ink=dk top=medium/dk bottom=medium/dk",
        "headerRow bold ink=lt fill=ac bottom=medium/dk",
        "totalRow top=double/dk",
        "firstColumn bold ink=lt fill=ac",
        "lastColumn bold ink=lt fill=ac",
        "firstRowStripe fill=lt-15",
        "firstColumnStripe fill=lt-15",
    ],
    // TableStyleMedium22
    &[
        "wholeTable ink=dk fill=lt-15 left=thin/dk right=thin/dk top=thin/dk bottom=thin/dk vertical=thin/dk horizontal=thin/dk",
        "headerRow bold ink=dk",
        "totalRow bold ink=dk top=medium/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=lt-35",
        "firstColumnStripe fill=lt-35",
    ],
    // TableStyleMedium23..28
    &[
        "wholeTable ink=dk fill=ac+80 left=thin/ac+40 right=thin/ac+40 top=thin/ac+40 bottom=thin/ac+40 vertical=thin/ac+40 horizontal=thin/ac+40",
        "headerRow bold ink=dk",
        "totalRow bold ink=dk top=medium/ac",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=ac+60",
        "firstColumnStripe fill=ac+60",
    ],
];

const TABLE_DARK: &[&[&str]] = &[
    // TableStyleDark1
    &[
        "wholeTable ink=lt fill=dk+45",
        "headerRow bold ink=lt fill=dk bottom=medium/lt",
        "totalRow bold ink=lt fill=dk+15 top=medium/lt",
        "firstColumn bold ink=lt fill=dk+25 right=medium/lt",
        "lastColumn bold ink=lt fill=dk+25 left=medium/lt",
        "firstRowStripe fill=dk+25",
        "firstColumnStripe fill=dk+25",
    ],
    // TableStyleDark2..7
    &[
        "wholeTable ink=lt fill=ac",
        "headerRow bold ink=lt fill=dk bottom=medium/lt",
        "totalRow bold ink=lt fill=ac-50 top=medium/lt",
        "firstColumn bold ink=lt fill=ac-25 right=medium/lt",
        "lastColumn bold ink=lt fill=ac-25 left=medium/lt",
        "firstRowStripe fill=ac-25",
        "firstColumnStripe fill=ac-25",
    ],
    // TableStyleDark8
    &[
        "wholeTable fill=lt-15",
        "headerRow ink=lt fill=dk",
        "totalRow bold ink=dk top=double/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=lt-35",
        "firstColumnStripe fill=lt-35",
    ],
    // TableStyleDark9..11
    &[
        "wholeTable fill=ac+80",
        "headerRow ink=lt fill=nx",
        "totalRow bold ink=dk top=double/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=ac+60",
        "firstColumnStripe fill=ac+60",
    ],
];

/// The element formats of the built-in style `name`, or `None` for a name
/// no built-in style carries, or one whose accent the theme does not state.
pub(super) fn built_in_style(name: &str, palette: &StylePalette) -> Option<ElementFormats> {
    let (family, last, digits): (&[Band], usize, &str) = [
        ("TableStyleLight", TABLE_LIGHT, 21),
        ("TableStyleMedium", TABLE_MEDIUM, 28),
        ("TableStyleDark", TABLE_DARK, 11),
    ]
    .into_iter()
    .find_map(|(prefix, family, last)| {
        name.strip_prefix(prefix)
            .map(|digits| (family, last, digits))
    })?;
    let index: usize = digits.parse().ok()?;
    if !(1..=last).contains(&index) {
        return None;
    }
    let (band, member) = ((index - 1) / 7, (index - 1) % 7);
    // The Dark table styles past 8 pair the accents: 9 takes 1 and 2.
    let accent: usize = if name.starts_with("TableStyleDark") && band == 1 {
        member * 2 - usize::from(member > 0)
    } else {
        member
    };
    let lines: Band = family.get(band * 2 + usize::from(member > 0))?;
    lines
        .iter()
        .map(|line| {
            let (element, format) = line.split_once(' ')?;
            Some((element.to_string(), parse_format(format, accent, palette)?))
        })
        .collect()
}

fn parse_format(text: &str, accent: usize, palette: &StylePalette) -> Option<ElementFormat> {
    let mut format = ElementFormat::default();
    for word in text.split(' ') {
        let Some((key, value)) = word.split_once('=') else {
            format.bold = Some(true);
            continue;
        };
        match key {
            "ink" => format.ink = Some(preset_color(value, accent, palette)?),
            "fill" => format.fill = Some(preset_color(value, accent, palette)?),
            side => {
                let rule: Option<Rule> = match value.split_once('/') {
                    Some((style, color)) => {
                        side_rule(Some(style), Some(preset_color(color, accent, palette)?))
                    }
                    None => None,
                };
                *format.side_mut(side.as_bytes())? = Some(rule);
            }
        }
    }
    Some(format)
}

/// A colour word: a slot, then a signed tint in percent.
fn preset_color(word: &str, accent: usize, palette: &StylePalette) -> Option<Color> {
    let split: usize = word.find(['+', '-']).unwrap_or(word.len());
    let (slot, percent) = word.split_at(split);
    let accent_color = |index: usize| palette.accents.get(index.checked_sub(1)?).copied();
    let base: Color = match slot {
        "lt" => palette.light,
        "dk" => palette.dark,
        "ac" => accent_color(accent)?,
        "nx" => accent_color(accent + 1)?,
        _ => accent_color(slot.strip_prefix("ac")?.parse().ok()?)?,
    };
    if percent.is_empty() {
        return Some(base);
    }
    let percent: i32 = percent.parse().ok()?;
    Some(tint(base, f64::from(percent) / 100.0))
}
