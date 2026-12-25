//! Metafile text, placed as GDI places it: from the reference point by the
//! text alignment, the font's ascent and the record's own character steps.

use std::fmt::Write;

use super::dc::{DeviceContext, Matrix, Point, Rgb, apply, number};
use super::shapes::Path;
use crate::render::font_subst::family_chain_for_text;
use crate::render::pdf::{font_chart_band_metrics_em, font_gdi_heights, glyph_advances_em};

const TA_UPDATECP: u32 = 0x1;
const TA_RIGHT: u32 = 0x2;
const TA_CENTER: u32 = 0x6;
const TA_BOTTOM: u32 = 0x8;
const TA_BASELINE: u32 = 0x18;
const ETO_OPAQUE: u32 = 0x2;
const ETO_CLIPPED: u32 = 0x4;
pub(super) const ETO_GLYPH_INDEX: u32 = 0x10;

const SYMBOL_CHARSET: u8 = 2;
const EASTEUROPE_CHARSET: u8 = 238;
/// `lfPitchAndFamily`'s family bits.
const FF_ROMAN: u8 = 0x10;
const FF_MODERN: u8 = 0x30;

/// How far the drawn font's own steps may drift from the record's, in em,
/// before each character is placed on its own.
const STEP_TOLERANCE_EM: f64 = 0.03;
/// A record's characters past this many are left out.
pub(super) const MAX_CHARS: usize = 1 << 16;

#[derive(Clone, Debug, Default)]
pub(super) struct Font {
    /// `lfHeight`: the em height when negative, the cell height when positive.
    pub(super) height: i32,
    /// Tenths of a degree, counter-clockwise.
    pub(super) escapement: i32,
    pub(super) weight: i32,
    pub(super) italic: bool,
    pub(super) underline: bool,
    pub(super) strikeout: bool,
    pub(super) charset: u8,
    pub(super) pitch_and_family: u8,
    pub(super) face: String,
}

impl Font {
    fn is_symbol(&self) -> bool {
        self.charset == SYMBOL_CHARSET || self.face.eq_ignore_ascii_case("Symbol")
    }

    /// Decode the text a record carries in this font's own character set. The
    /// record's steps, one per byte, become one per character.
    pub(super) fn decode(
        &self,
        bytes: &[u8],
        steps: Option<Vec<f64>>,
    ) -> (Vec<char>, Option<Vec<f64>>) {
        if self.is_symbol() {
            return (decode_ansi(bytes, SYMBOL_CHARSET), steps);
        }
        let Some(code_page) = code_page(self.charset) else {
            return (decode_ansi(bytes, self.charset), steps);
        };
        let Some(text) = decode_code_page(bytes, code_page) else {
            return (decode_ansi(bytes, self.charset), steps);
        };
        if text.len() == bytes.len() {
            return (text, steps);
        }
        let lengths = character_lengths(bytes, code_page);
        // Characters that do not match the bytes take the font's own steps.
        let steps = steps.filter(|_| lengths.len() == text.len()).map(|steps| {
            let mut at = 0;
            lengths
                .iter()
                .map(|length| {
                    let from = at;
                    at += length;
                    steps.get(from..at).unwrap_or(&[]).iter().sum()
                })
                .collect()
        });
        (text, steps)
    }

    fn is_bold(&self) -> bool {
        self.weight >= 600
    }

    /// The face GDI's font mapper falls back to for the family bits.
    fn fallback(&self) -> &'static str {
        match self.pitch_and_family & 0xF0 {
            FF_ROMAN => "Times New Roman",
            FF_MODERN => "Courier New",
            _ => "Arial",
        }
    }

    /// The face to draw with, then its stand-ins.
    fn families(&self, text: &str) -> Vec<String> {
        let mut families = if self.face.is_empty() {
            Vec::new()
        } else {
            family_chain_for_text(&self.face, None, text)
        };
        for family in family_chain_for_text(self.fallback(), None, text) {
            if !families.contains(&family) {
                families.push(family);
            }
        }
        families
    }

    pub(super) fn line_height_em(&self) -> f64 {
        let (ascent, descent) = self.metrics();
        ascent + descent
    }

    /// `text` in lines of at most `most` em, broken at its spaces.
    pub(super) fn wrap(&self, text: &[char], most: f64) -> Vec<Vec<char>> {
        let all: String = text.iter().collect();
        let advances = [self.face.as_str(), self.fallback()]
            .into_iter()
            .find_map(|face| glyph_advances_em(face, self.is_bold(), &all))
            .filter(|advances| advances.len() == text.len());
        let Some(advances) = advances.filter(|_| most.is_finite()) else {
            return vec![text.to_vec()];
        };
        let mut lines = Vec::new();
        let (mut start, mut width) = (0, 0.0);
        // The last space on the line, and the line's width up to and with it.
        let mut space: Option<(usize, f64)> = None;
        for (at, (character, advance)) in text.iter().zip(&advances).enumerate() {
            width += advance;
            if *character == ' ' {
                space = Some((at, width));
            } else if width > most
                && let Some((break_at, up_to)) = space.take()
            {
                lines.push(text[start..break_at].to_vec());
                start = break_at + 1;
                width -= up_to;
            }
        }
        lines.push(text[start..].to_vec());
        lines
    }

    /// Ascent and descent in em, as `TEXTMETRIC` counts them.
    fn metrics(&self) -> (f64, f64) {
        self.face_and_metrics()
            .map_or((0.905, 0.212), |(_, metrics)| metrics)
    }

    fn face_and_metrics(&self) -> Option<(&str, (f64, f64))> {
        [self.face.as_str(), self.fallback()]
            .into_iter()
            .filter(|face| !face.is_empty())
            .find_map(|face| {
                let (ascent, descent, _) = font_chart_band_metrics_em(face)?;
                Some((face, (ascent, descent)))
            })
    }

    /// The em, the ascent and the descent GDI's font mapper settles on, in
    /// logical units.
    fn mapped_size(&self) -> (f64, f64, f64) {
        const DEFAULT_EM: f64 = 16.0;
        let (ascent_em, descent_em) = self.metrics();
        let heights = self
            .face_and_metrics()
            .map(|(face, _)| font_gdi_heights(face, self.is_bold()))
            .unwrap_or_default();
        // The largest size whose cell fits, where the table goes on past it.
        let fitting = |cell: f64| {
            let last = (heights.iter())
                .rposition(|own| f64::from(own.ascent) + f64::from(own.descent) <= cell)?;
            (last + 1 < heights.len()).then(|| f64::from(heights[last].size))
        };
        let em = match self.height {
            0 => DEFAULT_EM,
            height if height < 0 => f64::from(height.unsigned_abs()),
            height => {
                let cell = f64::from(height);
                fitting(cell).unwrap_or(cell / (ascent_em + descent_em).max(0.1))
            }
        };
        if let Some(own) = heights.iter().find(|own| f64::from(own.size) == em) {
            return (em, own.ascent.into(), own.descent.into());
        }
        // A stand-in's half of a unit may fall just short of one.
        let whole = |share: f64| (share * em + 0.05).round();
        (em, whole(ascent_em), whole(descent_em))
    }
}

/// One text record.
pub(super) struct TextRecord {
    pub(super) reference: Point,
    pub(super) options: u32,
    pub(super) rectangle: [f64; 4],
    pub(super) text: Vec<char>,
    /// The step after each character, in logical units.
    pub(super) steps: Option<Vec<f64>>,
}

impl TextRecord {
    /// Characters and steps from UTF-16 units and one step per unit.
    pub(super) fn from_utf16(
        units: &[u16],
        steps: Option<Vec<f64>>,
    ) -> (Vec<char>, Option<Vec<f64>>) {
        let mut text = Vec::new();
        let mut merged = steps.as_ref().map(|_| Vec::new());
        let mut at = 0usize;
        for decoded in char::decode_utf16(units.iter().copied()) {
            let character = decoded.unwrap_or(char::REPLACEMENT_CHARACTER);
            let next = at + character.len_utf16();
            text.push(character);
            if let (Some(merged), Some(steps)) = (merged.as_mut(), steps.as_ref()) {
                merged.push(steps.get(at..next).unwrap_or(&[]).iter().sum());
            }
            at = next;
        }
        (text, merged)
    }
}

/// The encoding of a `lfCharSet` other than the Western, Central European and
/// Symbol ones, which [`decode_ansi`] knows.
fn code_page(charset: u8) -> Option<&'static str> {
    Some(match charset {
        128 => "shift_jis",
        129 => "euc-kr",
        134 => "gbk",
        136 => "big5",
        161 => "windows-1253",
        162 => "windows-1254",
        163 => "windows-1258",
        177 => "windows-1255",
        178 => "windows-1256",
        186 => "windows-1257",
        204 => "windows-1251",
        222 => "windows-874",
        _ => return None,
    })
}

/// Decode `bytes` by the mail reader's table of encodings, which are the
/// Windows code pages under these names.
fn decode_code_page(bytes: &[u8], code_page: &str) -> Option<Vec<char>> {
    let mut message = format!("Content-Type: text/plain; charset={code_page}\r\n\r\n").into_bytes();
    message.extend(bytes);
    let text = mailparse::parse_mail(&message).ok()?.get_body().ok()?;
    Some(text.chars().collect())
}

/// How many bytes each character of a double-byte code page takes.
fn character_lengths(bytes: &[u8], code_page: &str) -> Vec<usize> {
    let is_lead = |byte: u8| match code_page {
        "shift_jis" => matches!(byte, 0x81..=0x9F | 0xE0..=0xFC),
        _ => matches!(byte, 0x81..=0xFE),
    };
    let mut lengths = Vec::new();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let length = if is_lead(byte) && at + 1 < bytes.len() {
            2
        } else {
            1
        };
        lengths.push(length);
        at += length;
    }
    lengths
}

/// Decode the single-byte text of a font's character set.
pub(super) fn decode_ansi(bytes: &[u8], charset: u8) -> Vec<char> {
    let high = if charset == EASTEUROPE_CHARSET {
        CP1250_HIGH
    } else {
        CP1252_HIGH
    };
    bytes
        .iter()
        .map(|&byte| match byte {
            0..=0x7F => char::from(byte),
            _ if charset == SYMBOL_CHARSET => char::from(byte),
            0x80..=0x9F if charset != EASTEUROPE_CHARSET => high
                .chars()
                .nth(usize::from(byte) - 0x80)
                .unwrap_or('\u{FFFD}'),
            _ if charset == EASTEUROPE_CHARSET => high
                .chars()
                .nth(usize::from(byte) - 0x80)
                .unwrap_or('\u{FFFD}'),
            _ => char::from(byte),
        })
        .collect()
}

const CP1252_HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8D}Ž\u{8F}\u{90}‘’“”•–—˜™š›œ\u{9D}žŸ";
const CP1250_HIGH: &str = "€\u{81}‚\u{83}„…†‡\u{88}‰Š‹ŚŤŽŹ\u{90}‘’“”•–—\u{98}™š›śťžź\
    \u{A0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{AD}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľż\
    ŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
/// The Symbol font's characters from 0x20 to 0x7E and from 0xA0 to 0xFE.
const SYMBOL_LOW: &str = " !∀#∃%&∋()∗+,−./0123456789:;<=>?≅ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ[∴]⊥_\u{203E}αβχδεφγηιϕκλμνοπθρστυϖωξψζ{|}∼";
const SYMBOL_HIGH: &str = "€ϒ′≤⁄∞ƒ♣♦♥♠↔←↑→↓°±″≥×∝∂•÷≠≡≈…⏐⎯↵ℵℑℜ℘⊗⊕∅∩∪⊃⊇⊄⊂⊆∈∉∠∇®©™∏√⋅¬∧∨⇔⇐⇑⇒⇓◊〈®©™∑⎛⎜⎝⎡⎢⎣⎧⎨⎩⎪\u{F8FF}〉∫⌠⎮⌡⎞⎟⎠⎤⎥⎦⎫⎬⎭";

/// A character of a symbol font as the character that draws it.
fn symbol_character(character: char, face: &str) -> char {
    let code = match character as u32 {
        code @ 0x20..=0xFF => code,
        code @ 0xF020..=0xF0FF => code - 0xF000,
        _ => return character,
    };
    if !face.eq_ignore_ascii_case("Symbol") {
        // Webdings, Wingdings and the like map their glyphs at U+F000.
        return char::from_u32(0xF000 + code).unwrap_or(character);
    }
    let (table, first) = if code < 0xA0 {
        (SYMBOL_LOW, 0x20)
    } else {
        (SYMBOL_HIGH, 0xA0)
    };
    table
        .chars()
        .nth((code - first) as usize)
        .unwrap_or(character)
}

/// Paint one text record on `dc`.
pub(super) fn paint(dc: &mut DeviceContext, record: TextRecord) {
    let matrix = dc.transform();
    let clip_before = (record.options & ETO_CLIPPED != 0).then(|| dc.state.clone());
    let [left, top, right, bottom] = record.rectangle;
    let has_rectangle = right > left && bottom > top;
    if has_rectangle && record.options & ETO_OPAQUE != 0 {
        let path = Path::rectangle((left, top), (right, bottom), &matrix);
        dc.fill_figure(&path, dc.state.background);
    }
    if has_rectangle && clip_before.is_some() {
        dc.intersect_clip_rect([(left, top), (right, bottom)]);
    }
    let end = if record.options & ETO_GLYPH_INDEX == 0 {
        paint_characters(dc, record, &matrix)
    } else {
        // Glyph numbers mean nothing without the font they were taken from.
        None
    };
    if let Some(state) = clip_before {
        dc.state = state;
    }
    if let Some(end) = end {
        dc.state.position = end;
    }
}

/// Paint the characters; returns the new current position under
/// `TA_UPDATECP`.
fn paint_characters(dc: &mut DeviceContext, record: TextRecord, matrix: &Matrix) -> Option<Point> {
    let font = dc.state.font.clone();
    let align = dc.state.text_align;
    let mut characters: Vec<(char, Option<f64>)> = Vec::new();
    dc.losses.is_cut_short |= record.text.len() > MAX_CHARS;
    for (index, &character) in record.text.iter().take(MAX_CHARS).enumerate() {
        let step = record
            .steps
            .as_ref()
            .and_then(|steps| steps.get(index).copied());
        if character.is_control() {
            continue;
        }
        let character = if font.is_symbol() {
            symbol_character(character, &font.face)
        } else {
            character
        };
        characters.push((character, step));
    }
    let text: String = characters.iter().map(|(character, _)| *character).collect();

    let (em, ascent, descent) = font.mapped_size();
    let [a, b, c, d, _, _] = *matrix;
    let (scale_x, scale_y) = (a.hypot(b), c.hypot(d));
    let size = em * scale_y;
    if characters.is_empty() || !size.is_finite() || size <= 0.0 {
        return None;
    }

    // Steps in device units, from the record or the font itself.
    let measured = |face: &str| glyph_advances_em(face, font.is_bold(), &text);
    let natural = [font.face.as_str(), font.fallback()]
        .into_iter()
        .filter(|face| !face.is_empty())
        .find_map(measured)
        .filter(|advances| advances.len() == characters.len());
    let recorded: Option<Vec<f64>> = characters
        .iter()
        .map(|(_, step)| step.map(|step| step * scale_x))
        .collect();
    let steps = recorded.clone().or_else(|| {
        natural
            .as_ref()
            .map(|advances| advances.iter().map(|advance| advance * size).collect())
    });
    let width: Option<f64> = steps.as_ref().map(|steps| steps.iter().sum());

    let update_position = align & TA_UPDATECP != 0;
    let reference = if update_position {
        dc.state.position
    } else {
        record.reference
    };
    let origin = apply(matrix, reference);
    // GDI turns text with the axes but never mirrors it.
    let turn = {
        let [wa, wb, ..] = dc.state.world;
        wb.atan2(wa) - f64::from(font.escapement).to_radians() / 10.0
    };
    // Exact at the quarter turns, without the residue of 1e-17.
    let whole_zero = |value: f64| if value.abs() < 1e-12 { 0.0 } else { value };
    let (sin, cos) = (whole_zero(turn.sin()), whole_zero(turn.cos()));
    let (ascent, descent) = (ascent * scale_y, descent * scale_y);
    let baseline = match align & TA_BASELINE {
        TA_BASELINE => 0.0,
        TA_BOTTOM => -descent,
        _ => ascent,
    };
    let (start, anchor) = match (align & TA_CENTER, width) {
        (TA_CENTER, Some(width)) => (-width / 2.0, ""),
        (TA_RIGHT, Some(width)) => (-width, ""),
        (TA_CENTER, None) => (0.0, " text-anchor=\"middle\""),
        (TA_RIGHT, None) => (0.0, " text-anchor=\"end\""),
        _ => (0.0, ""),
    };
    let at = |along: f64, down: f64| {
        (
            origin.0 + along * cos - down * sin,
            origin.1 + along * sin + down * cos,
        )
    };

    let extent = width.unwrap_or(size * characters.len() as f64);
    let mut cell = Path::default();
    let (cell_top, cell_bottom) = (baseline - ascent, baseline + descent);
    cell.polygon(
        &[
            at(start, cell_top),
            at(start + extent, cell_top),
            at(start + extent, cell_bottom),
            at(start, cell_bottom),
        ],
        &super::dc::IDENTITY,
    );
    if dc.state.opaque_background && steps.is_some() {
        dc.fill_figure(&cell, dc.state.background);
    }

    if !text.trim().is_empty()
        && let Some(bounds) = cell.bounds()
    {
        // Characters on the record's own steps, where the font's differ.
        let mut positions: Vec<f64> = vec![start];
        if let Some(recorded) = &recorded
            && drifts(recorded, natural.as_deref(), size)
        {
            for step in &recorded[..recorded.len() - 1] {
                positions.push(positions[positions.len() - 1] + step);
            }
        }
        let style = style_attributes(&font, &text, size, dc.state.text_color);
        let upright = sin.abs() < 1e-9 && cos > 0.0;
        let (shift_x, y, transform) = if upright {
            (origin.0, origin.1 + baseline, String::new())
        } else {
            let (x, y) = origin;
            let transform = format!(
                " transform=\"matrix({cos} {sin} {} {cos} {} {})\"",
                -sin,
                number(x),
                number(y)
            );
            (0.0, baseline, transform)
        };
        let x: Vec<String> = positions.iter().map(|x| number(x + shift_x)).collect();
        dc.count_letters(text.len());
        dc.emit(
            bounds,
            &format!(
                "<text x=\"{}\" y=\"{}\"{style}{anchor}{transform} xml:space=\"preserve\">{}</text>",
                x.join(" "),
                number(y),
                escape(&text)
            ),
        );
    }

    let advance = width.filter(|_| update_position && scale_x > 0.0)? / scale_x;
    Some((reference.0 + advance, reference.1))
}

/// Whether a font's own steps leave the recorded ones behind.
fn drifts(recorded: &[f64], natural: Option<&[f64]>, size: f64) -> bool {
    let Some(natural) = natural else {
        return true;
    };
    let mut drift: f64 = 0.0;
    recorded
        .iter()
        .zip(natural)
        .take(recorded.len().saturating_sub(1))
        .any(|(recorded, natural)| {
            drift += recorded - natural * size;
            drift.abs() > STEP_TOLERANCE_EM * size
        })
}

fn style_attributes(font: &Font, text: &str, size: f64, color: Rgb) -> String {
    let families: Vec<String> = font
        .families(text)
        .iter()
        .map(|family| format!("'{}'", family.replace('\\', "\\\\").replace('\'', "\\'")))
        .collect();
    let mut style = format!(
        " font-family=\"{}\" font-size=\"{}\" fill=\"{}\"",
        escape(&families.join(", ")),
        number(size),
        color.hex()
    );
    if font.is_bold() {
        style.push_str(" font-weight=\"700\"");
    }
    if font.italic {
        style.push_str(" font-style=\"italic\"");
    }
    let decorations = match (font.underline, font.strikeout) {
        (true, true) => "underline line-through",
        (true, false) => "underline",
        (false, true) => "line-through",
        (false, false) => return style,
    };
    let _ = write!(style, " text-decoration=\"{decorations}\"");
    style
}

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Not characters XML allows: one would lose the whole picture,
            // and the presentation with it.
            '\u{FFFE}' | '\u{FFFF}' => out.push('\u{FFFD}'),
            '\0'..='\u{8}' | '\u{B}' | '\u{C}' | '\u{E}'..='\u{1F}' => {}
            other => out.push(other),
        }
    }
    out
}
