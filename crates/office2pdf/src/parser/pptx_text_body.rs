//! The text-body facts PowerPoint's line layout needs beside the IR's blocks:
//! default text styles, formatted markers, end marks, columns.

use super::*;
use crate::ir::{PowerPointMarker, PowerPointParagraph, PowerPointTextBody};

/// The size of text no run, list style, master or presentation default sizes.
const DEFAULT_TEXT_SIZE_PT: f64 = 18.0;

/// Levels a DrawingML paragraph can state: `lvl` runs from 0 to 8.
const LEVEL_COUNT: usize = 9;

/// Give every run the size and face PowerPoint falls back to: 18pt in the
/// theme's minor font.
pub(super) fn resolve_default_text_styles(entries: &mut [PptxParagraphEntry], theme: &ThemeData) {
    let resolve = |style: &mut TextStyle| {
        style.font_size.get_or_insert(DEFAULT_TEXT_SIZE_PT);
        if style.font_family.is_none() {
            style.font_family.clone_from(&theme.minor_font);
        }
    };
    for entry in entries {
        for run in &mut entry.paragraph.runs {
            resolve(&mut run.style);
        }
        entry
            .paragraph_mark_font_size_pt
            .get_or_insert(DEFAULT_TEXT_SIZE_PT);
        if let Some(
            PptxListMarker::Ordered { marker_style, .. }
            | PptxListMarker::Unordered { marker_style, .. },
        ) = &mut entry.list_marker
        {
            resolve(marker_style.get_or_insert_with(TextStyle::default));
        }
    }
}

/// An empty paragraph without `endParaRPr` is as high as the text before it,
/// not as its own level's defaults.
pub(super) fn continue_previous_mark(
    previous: Option<&PptxParagraphEntry>,
    style: &mut ParagraphStyle,
    font_size_pt: &mut Option<f64>,
) {
    let Some(previous) = previous else {
        return;
    };
    let size = match previous.paragraph.runs.last() {
        Some(run) => run.style.font_size,
        None => previous.paragraph_mark_font_size_pt,
    };
    if size.is_some() {
        *font_size_pt = size;
    }
    style
        .paragraph_mark_font_family
        .clone_from(&previous.paragraph.style.paragraph_mark_font_family);
}

pub(super) fn powerpoint_text_body(
    entries: &[PptxParagraphEntry],
    settings: &text::PptxTextBoxSettings,
) -> PowerPointTextBody {
    let mut numbering = Numbering::default();
    PowerPointTextBody {
        paragraphs: entries
            .iter()
            .map(|entry| {
                // A space or a line break is text enough for a marker.
                let is_blank = pptx_paragraph_is_blank_list_item(&entry.paragraph)
                    || entry.paragraph.runs.iter().all(|run| run.text.is_empty());
                PowerPointParagraph {
                    marker: numbering.marker(entry, is_blank),
                    mark_font_family: entry
                        .paragraph
                        .style
                        .paragraph_mark_font_family
                        .as_deref()
                        .map(str::to_string),
                    mark_font_size_pt: entry
                        .paragraph_mark_font_size_pt
                        .unwrap_or(DEFAULT_TEXT_SIZE_PT),
                    lines_start_together: entry.lines_start_together,
                }
            })
            .collect(),
        anchor_center: settings.anchor_center,
        keeps_outer_spacing: settings.keeps_outer_spacing,
        columns: settings.columns,
        column_gap_pt: settings.column_gap_pt,
        upright: settings.upright,
        natural_lines: false,
        lines_from_left: settings.lines_from_left,
        overflow: settings.overflow,
    }
}

/// The automatic number each level has reached.
#[derive(Default)]
struct Numbering {
    levels: [Option<(PptxAutoNumbering, u32)>; LEVEL_COUNT],
}

impl Numbering {
    /// A level goes on counting over deeper paragraphs. A paragraph of the
    /// same level that is not numbered, or is numbered another way, ends the
    /// count, and so does a shallower paragraph. An empty numbered paragraph
    /// prints no number and leaves the counts alone.
    fn marker(&mut self, entry: &PptxParagraphEntry, is_blank: bool) -> Option<PowerPointMarker> {
        if is_blank && entry.list_marker.is_some() {
            return None;
        }
        let level = (entry.level as usize).min(LEVEL_COUNT - 1);
        for deeper in &mut self.levels[level + 1..] {
            *deeper = None;
        }
        let Some(marker) = entry.list_marker.as_ref() else {
            self.levels[level] = None;
            return None;
        };
        match marker {
            PptxListMarker::Unordered {
                marker_text,
                marker_style,
                picture,
                ..
            } => {
                self.levels[level] = None;
                Some(PowerPointMarker {
                    text: marker_text.clone(),
                    style: marker_style.clone().unwrap_or_default(),
                    picture: picture.clone(),
                })
            }
            PptxListMarker::Ordered {
                auto_numbering,
                marker_style,
            } => {
                let number = match &self.levels[level] {
                    Some((previous, number)) if previous == auto_numbering => {
                        number.saturating_add(1)
                    }
                    _ => auto_numbering.start_at.unwrap_or(1),
                };
                self.levels[level] = Some((auto_numbering.clone(), number));
                Some(PowerPointMarker {
                    text: format_auto_number(&auto_numbering.scheme, number),
                    style: marker_style.clone().unwrap_or_default(),
                    picture: None,
                })
            }
        }
    }
}

/// A number in one of DrawingML's `ST_TextAutonumberScheme` forms.
fn format_auto_number(scheme: &str, number: u32) -> String {
    let (kind, form) = ["alphaLc", "alphaUc", "arabic", "romanLc", "romanUc"]
        .iter()
        .find_map(|kind| scheme.strip_prefix(kind).map(|form| (*kind, form)))
        .unwrap_or(("", scheme));
    let digits = match kind {
        "alphaLc" => alphabetic(number, 'a'),
        "alphaUc" => alphabetic(number, 'A'),
        "romanLc" => roman(number).to_lowercase(),
        "romanUc" => roman(number),
        "arabic" => number.to_string(),
        _ if scheme.starts_with("circleNum") => return circled(number),
        _ if scheme.starts_with("ea1") => ideographic(number),
        _ => number.to_string(),
    };
    match form {
        "ParenBoth" => format!("({digits})"),
        "ParenR" => format!("{digits})"),
        "Plain" | "ea1ChsPlain" | "ea1ChtPlain" | "ea1JpnKorPlain" => digits,
        "DbPlain" => full_width(&digits),
        "DbPeriod" => format!("{}\u{FF0E}", full_width(&digits)),
        "ea1JpnChsDbPeriod" => format!("{digits}\u{FF0E}"),
        "1Minus" | "2Minus" => format!("{digits}-"),
        _ => format!("{digits}."),
    }
}

/// 1 is `a`, 26 `z`, 27 `aa`, 28 `bb`.
fn alphabetic(number: u32, first: char) -> String {
    let index = number.saturating_sub(1);
    let letter = char::from_u32(first as u32 + index % 26).unwrap_or(first);
    // DrawingML numbers stop at 32767.
    let repeats = (index / 26 + 1).min(1_261) as usize;
    std::iter::repeat_n(letter, repeats).collect()
}

fn roman(number: u32) -> String {
    const NUMERALS: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut rest = number.min(32_767);
    let mut text = String::new();
    for (value, numeral) in NUMERALS {
        while rest >= value {
            text.push_str(numeral);
            rest -= value;
        }
    }
    text
}

fn circled(number: u32) -> String {
    match number {
        1..=20 => char::from_u32(0x2460 + number - 1).map(String::from),
        _ => None,
    }
    .unwrap_or_else(|| number.to_string())
}

fn full_width(digits: &str) -> String {
    digits
        .chars()
        .map(|digit| match digit {
            '0'..='9' => char::from_u32(digit as u32 - '0' as u32 + 0xFF10).unwrap_or(digit),
            other => other,
        })
        .collect()
}

fn ideographic(number: u32) -> String {
    const DIGITS: [char; 10] = ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
    let digit = |value: u32| DIGITS[(value % 10) as usize];
    match number {
        1..=9 => digit(number).to_string(),
        10..=99 => {
            let mut text = String::new();
            if number >= 20 {
                text.push(digit(number / 10));
            }
            text.push('十');
            if !number.is_multiple_of(10) {
                text.push(digit(number));
            }
            text
        }
        _ => number
            .to_string()
            .chars()
            .filter_map(|c| c.to_digit(10))
            .map(digit)
            .collect(),
    }
}

#[cfg(test)]
#[path = "pptx_text_body_tests.rs"]
mod tests;
