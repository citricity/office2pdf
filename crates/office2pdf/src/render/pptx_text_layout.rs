//! PowerPoint's line layout for a slide's text box.
//!
//! Typst breaks, spaces and seats lines by its own rules, so the text of a
//! slide is laid out here by PowerPoint's: this file turns the paragraphs into
//! breakable items with their font metrics, and `pptx_text_layout.typ`
//! measures them, fills the lines and places each one.
//!
//! The rules, measured on synthetic decks exported by PowerPoint 16 for
//! Windows (sizes in points; only what is said to is rounded):
//!
//! - A line is 1.2 times its largest run high, whatever the font. Its
//!   baseline divides that height as the fonts' `usWin` ascent and descent do;
//!   with several fonts each is first scaled to 1.2 times its own size. The
//!   paragraph mark's font counts on the last line. A bullet never does.
//!   In SmartArt a line is as high as its fonts are, whatever its mark's.
//! - `lnSpc` changes the advance and keeps the descent, but the baseline is
//!   never higher than three quarters of the advance; above 100% it is
//!   exactly there. The last line ends at its plain descent.
//! - It prints at 600 dots an inch: a baseline's seat in its line, the place
//!   and thickness of a rule and the spacing of letters are whole dots.
//! - The first paragraph's space before and the last one's space after are
//!   dropped; between paragraphs the two add up.
//! - Lines are filled greedily. They break after a space, a hyphen and a dash
//!   and around East Asian characters (see `pptx_line_breaks.rs` for the marks
//!   kept from a line's edges), and inside a word only when it is wider than
//!   the whole line. Trailing spaces hang.
//! - The text starts at `marL`, or behind the marker if that is wider than
//!   the hanging indent.
//! - A right-to-left paragraph is laid out from the right edge, `marL` on the
//!   right; `algn` still names the side of the page.
//! - A line holds what is no wider than its room, which ends on the last whole
//!   eighth of a point.
//! - A decimal tab lines up the point (or the comma, in a language that writes
//!   one) of the text up to the next tab, else the end of its first number,
//!   else its end.
//! - Overflowing text keeps its anchor: centred text overflows both ways,
//!   bottom-anchored text upwards.

use std::collections::HashMap;
use std::fmt::Write;

use super::lists::renderable_unordered_marker;
use super::pptx_directions::directions;
use super::pptx_line_breaks::{Join, LineBreaks};
use super::*;
use crate::ir::{
    EquationOperator, Justification, LineLanguage, MarkerPicture, MathEquation, PairKerning,
    PowerPointTextBody, TextOverflow, UnderlinePattern, UnderlineStyle, UprightCharacters,
};
use crate::render::font_subst;

const LAYOUT_FUNCTION: &str = include_str!("pptx_text_layout.typ");

/// Small capitals are capitals at this share of the size.
const SMALL_CAPS_SCALE: f64 = 0.8;

/// Bounds for sizes and coordinates a file states, so that layout stays
/// finite: PowerPoint itself stops at 4000pt text and 56 inch slides.
const MAX_FONT_SIZE_PT: f64 = 4_000.0;
const MAX_LENGTH_PT: f64 = 100_000.0;

/// PowerPoint prints on a grid of 600 dots an inch.
const DOT_PT: f64 = 0.12;

/// The distance of tab stops a paragraph does not state.
const DEFAULT_TAB_PT: f64 = 72.0;

const MATHS_FAMILY: &str = "Cambria Math";
/// The free font that stands in for it, see `fonts/README.md`.
const MATHS_STAND_IN: &str = "Sarbria Math";

fn is_maths_family(family: &str) -> bool {
    let family = family.trim();
    family.eq_ignore_ascii_case(MATHS_FAMILY) || family == MATHS_STAND_IN
}

pub(super) fn write_layout_function(out: &mut String) {
    out.push_str(LAYOUT_FUNCTION);
}

fn length(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(-MAX_LENGTH_PT, MAX_LENGTH_PT)
    } else {
        0.0
    }
}

pub(super) fn number(value: f64) -> String {
    format_f64(length(value))
}

/// Which face of a run draws a character, and whether lines break around it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    EastAsian,
}

fn script(character: char) -> Script {
    match character as u32 {
        0x1100..=0x11FF
        | 0x2E80..=0x9FFF
        | 0xA960..=0xA97F
        | 0xAC00..=0xD7FF
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFFEF
        | 0x20000..=0x3FFFF => Script::EastAsian,
        _ => Script::Latin,
    }
}

/// Scripts whose shaping or line breaks need more than words laid side by
/// side; Typst keeps laying those out.
fn has_complex_script(text: &str) -> bool {
    text.chars().any(|character| {
        matches!(
            character as u32,
            0x0700..=0x074F | 0x0780..=0x08FF | 0x0F00..=0x109F
                | 0x1900..=0x1CFF
                | 0xA800..=0xA95F
                | 0xA980..=0xABFF
                | 0x10800..=0x10FFF
                | 0x11000..=0x11FFF
                | 0x1E800..=0x1EFFF
        )
    })
}

/// The longest stretch of Thai, Lao or Khmer laid out here. They put no spaces
/// between words, so a longer one needs a dictionary to break a line in; a name
/// or a few words among other text do not.
const MAX_UNSPACED: usize = 16;

/// Whether `paragraph`, in lines `width` points wide, holds a stretch of Thai,
/// Lao or Khmer that a line may have to end in. A stretch runs on through runs
/// of other styles and through the marks of no width, at which PowerPoint does
/// not break a line: it goes by its dictionary alone.
fn breaks_by_dictionary(paragraph: &Paragraph, width: f64) -> bool {
    let (mut letters, mut across) = (0, 0.0);
    for run in &paragraph.runs {
        let size = font_size(&run.style);
        let spacing = length(run.style.letter_spacing.unwrap_or(0.0));
        for character in run.text.chars() {
            if matches!(character, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}') {
                continue;
            }
            let Some(share) = unspaced_width_em(character) else {
                (letters, across) = (0, 0.0);
                continue;
            };
            letters += 1;
            across += share * size + spacing;
            if letters > MAX_UNSPACED || across > width {
                return true;
            }
        }
    }
    false
}

/// About how wide a letter of a script that puts no spaces between words is,
/// rather too wide than too narrow; `None` for other scripts.
fn unspaced_width_em(character: char) -> Option<f64> {
    match character as u32 {
        // What stands above or below another letter.
        0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E => Some(0.0),
        0x0EB1 | 0x0EB4..=0x0EBC | 0x0EC8..=0x0ECE => Some(0.0),
        0x17B4..=0x17B5 | 0x17B7..=0x17BD | 0x17C6 | 0x17C9..=0x17D3 => Some(0.0),
        0x0E00..=0x0EFF => Some(0.7),
        0x1780..=0x17FF => Some(0.9),
        _ => None,
    }
}

/// Where the rows of stacked text end: after each letter with all its marks,
/// and with those stacked under it.
fn row_ends(text: &str) -> Vec<usize> {
    let mut ends: Vec<usize> = Vec::new();
    let mut end = 0;
    let mut stacks = false;
    for cluster in typst::foundations::Str::from(text).clusters() {
        let typst::foundations::Value::Str(cluster) = cluster else {
            continue;
        };
        end += cluster.len();
        if stacks {
            ends.pop();
        }
        ends.push(end);
        stacks = cluster.as_str().ends_with(STACKING_SIGNS);
    }
    ends
}

/// The signs that put the next letter under the one before. Unicode's clusters
/// end after some of them; the Sinhala one does end a row.
const STACKING_SIGNS: &[char] = &[
    '\u{094D}', '\u{09CD}', '\u{0A4D}', '\u{0ACD}', '\u{0B4D}', '\u{0C4D}', '\u{0CCD}', '\u{0D4D}',
    '\u{17D2}',
];

/// Whether a word's letters join or stack, so that only the whole of it has a
/// width.
fn is_joined(text: &str) -> bool {
    text.chars().any(|character| {
        matches!(
            character as u32,
            0x0600..=0x06FF | 0x0750..=0x077F | 0x0900..=0x0EFF | 0x1780..=0x17FF
                | 0xFB50..=0xFDFF
                | 0xFE70..=0xFEFE
        )
    })
}

/// The font Windows prints emoji in, how far one takes a line, how wide its
/// picture is and how far that hangs, in em.
const WINDOWS_EMOJI: &str = "Segoe UI Emoji";
const EMOJI_ADVANCE_EM: f64 = 1.373;
const EMOJI_WIDTH_EM: f64 = 1.1;
const EMOJI_DROP_EM: f64 = 0.05;

/// The emoji font this machine has, if any.
fn emoji_family() -> Option<&'static str> {
    [
        WINDOWS_EMOJI,
        "Apple Color Emoji",
        "Noto Color Emoji",
        "Twitter Color Emoji",
    ]
    .into_iter()
    .find(|family| font_subst::is_primary_font_available(family))
}

/// Where the emoji that `text` starts with ends, if it starts with one: a
/// character that is a picture unless the text says otherwise, or one with an
/// emoji form that the text asks for, with what changes or joins it. A flag is
/// not one: Windows prints its two letters.
fn emoji_end(text: &str) -> Option<usize> {
    const AS_TEXT: char = '\u{FE0E}';
    const AS_PICTURE: char = '\u{FE0F}';
    const JOINER: char = '\u{200D}';
    let mut characters = text.char_indices().peekable();
    let (_, first) = characters.next()?;
    match characters.peek().map(|(_, next)| *next) {
        Some(AS_TEXT) => return None,
        Some(AS_PICTURE) if has_emoji_form(first) => {}
        // A digit is one only in a keycap.
        Some(AS_PICTURE)
            if matches!(first, '0'..='9' | '#' | '*')
                && text.chars().nth(2) == Some('\u{20E3}') => {}
        _ if is_picture(first) => {}
        _ => return None,
    }
    let mut end = first.len_utf8();
    while let Some(&(offset, character)) = characters.peek() {
        let extends = matches!(
            character,
            AS_PICTURE | '\u{20E3}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}'
        );
        if !extends && character != JOINER {
            break;
        }
        characters.next();
        end = offset + character.len_utf8();
        if character == JOINER
            && let Some((offset, joined)) =
                characters.next_if(|(_, next)| is_picture(*next) || has_emoji_form(*next))
        {
            end = offset + joined.len_utf8();
        }
    }
    Some(end)
}

/// Whether a character is printed as a picture where nothing says how.
fn is_picture(character: char) -> bool {
    matches!(
        character as u32,
        0x231A..=0x231B
            | 0x23E9..=0x23EC
            | 0x23F0
            | 0x23F3
            | 0x25FD..=0x25FE
            | 0x2614..=0x2615
            | 0x2648..=0x2653
            | 0x267F
            | 0x2693
            | 0x26A1
            | 0x26AA..=0x26AB
            | 0x26BD..=0x26BE
            | 0x26C4..=0x26C5
            | 0x26CE
            | 0x26D4
            | 0x26EA
            | 0x26F2..=0x26F3
            | 0x26F5
            | 0x26FA
            | 0x26FD
            | 0x2705
            | 0x270A..=0x270B
            | 0x2728
            | 0x274C
            | 0x274E
            | 0x2753..=0x2755
            | 0x2757
            | 0x2795..=0x2797
            | 0x27B0
            | 0x27BF
            | 0x2B1B..=0x2B1C
            | 0x2B50
            | 0x2B55
            | 0x1F300..=0x1F64F
            | 0x1F680..=0x1F6FF
            | 0x1F7E0..=0x1F7EB
            | 0x1F900..=0x1F9FF
            | 0x1FA70..=0x1FAFF
    )
}

/// Whether a character that is printed as text may be asked for as a picture
/// (the characters Unicode calls emoji, but for digits, `#` and `*`).
fn has_emoji_form(character: char) -> bool {
    is_picture(character)
        || matches!(
            character as u32,
            0xA9
                | 0xAE
                | 0x203C
                | 0x2049
                | 0x2122
                | 0x2139
                | 0x2194..=0x2199
                | 0x21A9..=0x21AA
                | 0x2328
                | 0x23CF
                | 0x23ED..=0x23EF
                | 0x23F1..=0x23F2
                | 0x23F8..=0x23FA
                | 0x24C2
                | 0x25AA..=0x25AB
                | 0x25B6
                | 0x25C0
                | 0x25FB..=0x25FC
                | 0x2600..=0x2604
                | 0x260E
                | 0x2611
                | 0x2618
                | 0x261D
                | 0x2620
                | 0x2622..=0x2623
                | 0x2626
                | 0x262A
                | 0x262E..=0x262F
                | 0x2638..=0x263A
                | 0x2640
                | 0x2642
                | 0x265F..=0x2660
                | 0x2663
                | 0x2665..=0x2666
                | 0x2668
                | 0x267B
                | 0x267E
                | 0x2692
                | 0x2694..=0x2697
                | 0x2699
                | 0x269B..=0x269C
                | 0x26A0
                | 0x26A7
                | 0x26B0..=0x26B1
                | 0x26C8
                | 0x26CF
                | 0x26D1
                | 0x26D3
                | 0x26E9
                | 0x26F0..=0x26F1
                | 0x26F4
                | 0x26F7..=0x26F9
                | 0x2702
                | 0x2708..=0x2709
                | 0x270C..=0x270D
                | 0x270F
                | 0x2712
                | 0x2714
                | 0x2716
                | 0x271D
                | 0x2721
                | 0x2733..=0x2734
                | 0x2744
                | 0x2747
                | 0x2763..=0x2764
                | 0x27A1
                | 0x2934..=0x2935
                | 0x2B05..=0x2B07
                | 0x3030
                | 0x303D
                | 0x3297
                | 0x3299
                | 0x1F004
                | 0x1F0CF
                | 0x1F170..=0x1F171
                | 0x1F17E..=0x1F17F
                | 0x1F18E
                | 0x1F191..=0x1F19A
                | 0x1F201..=0x1F202
                | 0x1F21A
                | 0x1F22F
                | 0x1F232..=0x1F23A
                | 0x1F250..=0x1F251
        )
}

/// The paragraphs of a text box's blocks in source order, or `None` when a
/// block is not text.
fn paragraphs(blocks: &[Block]) -> Option<Vec<&Paragraph>> {
    let mut paragraphs: Vec<&Paragraph> = Vec::new();
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => paragraphs.push(paragraph),
            Block::List(list) => {
                for item in &list.items {
                    let [paragraph] = item.content.as_slice() else {
                        return None;
                    };
                    paragraphs.push(paragraph);
                }
            }
            _ => return None,
        }
    }
    Some(paragraphs)
}

/// The parts of the equation a run holds.
fn equations(run: &Run) -> Option<Vec<&MathEquation>> {
    let equations: Vec<&MathEquation> = run
        .inline_box
        .as_deref()?
        .content
        .iter()
        .map(|block| match block {
            Block::MathEquation(equation) => Some(equation),
            _ => None,
        })
        .collect::<Option<_>>()?;
    (!equations.is_empty()).then_some(equations)
}

/// The styles of one text box, as the layout function reads them.
pub(super) struct Styles<'a> {
    pub(super) source: String,
    /// The first style that sets each of these.
    seen: HashMap<StyleKey, usize>,
    /// How many styles there are.
    count: usize,
    /// What tells one rule from the next: its paint, kind and height.
    rules: Vec<RuleKey>,
    /// Whether a line is as high as its fonts are.
    natural_lines: bool,
    /// How many times as large as its letters the text at hand counts in the
    /// height of its line.
    line_scale: f64,
    ctx: &'a mut GenCtx,
}

/// What makes a style another one, as text: a style holds numbers that have no
/// hash of their own.
type StyleKey = String;

type RuleKey = (
    Option<Color>,
    Option<f64>,
    Option<Box<crate::ir::GlyphFill>>,
    UnderlineStyle,
    bool,
    f64,
);

/// The height of a bullet's picture in its font size, whatever the font.
const MARKER_PICTURE_EM: f64 = 0.7;

impl<'a> Styles<'a> {
    pub(super) fn new(ctx: &'a mut GenCtx) -> Self {
        Self {
            source: String::new(),
            seen: HashMap::new(),
            count: 0,
            line_scale: 1.0,
            rules: Vec::new(),
            natural_lines: false,
            ctx,
        }
    }

    pub(super) fn add_image(&mut self, image: &ImageData) -> String {
        self.ctx.add_image(image)
    }

    /// The style that draws `picture`, standing on the baseline, for its text.
    fn picture(&mut self, picture: &MarkerPicture, style: &TextStyle) -> usize {
        let path = self
            .ctx
            .add_image(&ImageData::plain(picture.data.clone(), picture.format));
        let size = font_size(style);
        let _ = writeln!(
            self.source,
            "(i: it => {{ let g = image(\"{path}\", height: {}pt); box(width: measure(g).width, height: 0pt, place(bottom + left, g)) }}, o: it => it, z: {}, a: 0, d: 0, t: 0, k: false, u: false, r: 0, b: 0, x: 0, c: false, e: false, w: 1, v: none, ru: none, rs: none, l: {}),",
            number(size * MARKER_PICTURE_EM),
            number(size),
            number(size),
        );
        self.added()
    }

    /// The style that draws `bullet` for its text.
    fn drawn_bullet(&mut self, bullet: &DrawnBullet, style: &TextStyle) -> usize {
        let size = font_size(style);
        let paint = style.color.as_ref().map_or("black".to_string(), rgb);
        let _ = writeln!(
            self.source,
            "(i: it => box(width: {}pt, height: 0pt, place(bottom + left, dx: {}pt, dy: {}pt, {})), o: it => it, z: {}, a: 0, d: 0, t: 0, k: false, u: false, r: 0, b: 0, x: 0, c: false, e: false, w: 1, v: none, ru: none, rs: none, l: {}),",
            number(bullet.advance * size),
            number(bullet.left * size),
            number(-bullet.bottom * size),
            bullet.typst(size, &paint),
            number(size),
            number(size),
        );
        self.added()
    }

    /// The style that sets `text`, a part of `run`.
    fn index(&mut self, run: &Run, text: &str, upright: UprightCharacters) -> usize {
        let script = text.chars().next().map_or(Script::Latin, script);
        let family = run
            .style
            .font_family
            .as_deref()
            .map(pptx_fonts::printed_family);
        let script_font = family
            .filter(|_| script == Script::Latin)
            .and_then(|family| pptx_fonts::script_stand_in(family, text));
        let family = family.map(|family| match script {
            Script::Latin => script_font
                .map(|font| font.family)
                .or_else(|| pptx_fonts::hebrew_stand_in(family, text))
                .or_else(|| pptx_fonts::family_for_missing_glyphs(family, text))
                .unwrap_or(family),
            Script::EastAsian => family,
        });
        // How heavy East Asian text is, the Latin font's name does not say.
        let is_other_weight = script == Script::EastAsian
            && family.is_some_and(|name| font_subst::weight_stated_by_family_name(name).is_some());
        let family = if is_other_weight {
            family.map(font_subst::typographic_family)
        } else {
            family
        };
        let emoji = (upright == UprightCharacters::None && emoji_end(text).is_some())
            .then(emoji_family)
            .flatten();
        let family = emoji.or(family);
        // A font whose measures are known keeps them, whatever stands in for it.
        let asked = run.style.font_family.as_deref().filter(|asked| {
            (is_maths_family(asked) || windows_shares(asked).is_some())
                && !pptx_fonts::has_stand_in(asked)
                && family == Some(pptx_fonts::printed_family(asked))
        });
        let is_bold_face = run
            .style
            .font_family
            .as_deref()
            .is_some_and(pptx_fonts::is_missing_bold_face);
        let named_font = (run.style.font_family.as_deref())
            .filter(|asked| family.is_some_and(|family| pptx_fonts::is_stand_in(family, asked)));
        let key = format!(
            "{:?}",
            (
                TextStyle {
                    line_language: None,
                    decimal_comma: None,
                    font_family: asked.or(family).map(str::to_string),
                    ..run.style.clone()
                },
                &run.href,
                script == Script::EastAsian,
                font_subst::text_script(text),
                is_joined(text),
                // A character the font lacks is drawn by another, first in its
                // list; the rest of the run keeps its own.
                !text.is_ascii()
                    && family.is_some_and(|family| {
                        crate::render::pdf::glyph_advances_em(family, false, text).is_none()
                    }),
                font_subst::symbol_fallbacks(text),
                // One font may draw for several, each at a size of its own.
                (is_bold_face, family),
                script_font.map(|font| (font.windows, font.scale)),
                // Whose letters' widths a stand-in keeps.
                (named_font, self.line_scale),
            )
        );
        if let Some(index) = self.seen.get(&key) {
            return *index;
        }
        self.seen.insert(key, self.count);

        let size = font_size(&run.style);
        let mut style = run.style.clone();
        style.font_family = family.map(str::to_string);
        if is_bold_face {
            style.bold = Some(true);
        }
        if let Some(font) = script_font {
            let is_bold = usize::from(style.bold == Some(true));
            style.font_size = Some(size * font.scale[is_bold]);
        }
        if emoji.is_some() {
            // It has one face, which prints in its own colours.
            (style.bold, style.italic, style.east_asian_font_family) = (None, None, None);
        }
        style.east_asian_font_family = style
            .east_asian_font_family
            .map(|family| pptx_fonts::printed_east_asian_family(&family).to_string());
        let named = (run.style.east_asian_font_family.as_deref()).or(family);
        if let Some(korean) = named.and_then(|named| pptx_fonts::korean_family(named, text)) {
            style.east_asian_font_family = Some(korean.to_string());
        }
        if is_other_weight && style.east_asian_font_family.is_some() {
            style.font_family.clone_from(&style.east_asian_font_family);
        }
        // Windows prints a family of heavy letters no heavier for being bold.
        let named = style.font_family.as_deref().unwrap_or_default();
        if font_subst::weight_stated_by_family_name(named)
            .is_some_and(|weight| (600..900).contains(&weight.to_number()))
        {
            style.bold = None;
        }
        // Letter spacing is a whole number of the printer's dots.
        let spacing = (run.style.letter_spacing.unwrap_or(0.0) / DOT_PT).round() * DOT_PT;
        style.letter_spacing = (spacing != 0.0).then_some(spacing);
        let mut advance = 1.0;
        // PowerPoint thickens no text that it paints as a shape.
        let is_plain: bool = style.color_alpha.is_none_or(|alpha| alpha >= 1.0)
            && !matches!(
                style.glyph_fill.as_deref(),
                Some(crate::ir::GlyphFill::Gradient(_))
            );
        let outline = pptx_fonts::synthetic_bold_pt(&style, size).and_then(|width| {
            advance = pptx_fonts::synthetic_bold_advance(
                style.font_family.as_deref().unwrap_or_default(),
            );
            style.bold = None;
            let paint = style.color.as_ref().map_or("black".to_string(), rgb);
            is_plain.then(|| format!(", stroke: {}pt + {paint}", number(width)))
        });
        let family = font_subst::painted_family_for_text(
            style
                .font_family
                .as_deref()
                .unwrap_or(crate::defaults::TYPST_DEFAULT_FONT_FAMILY),
            style.east_asian_font_family.as_deref(),
            text,
        );
        // The font that Windows has for this text, whatever draws it here.
        let named = match script {
            Script::Latin => asked.or(style.font_family.as_deref()),
            Script::EastAsian => (style.east_asian_font_family.as_deref())
                .or(style.font_family.as_deref())
                .filter(|named| font_subst::is_east_asian_family(named))
                .filter(|named| windows_shares(named).is_some()),
        };
        let named = match named {
            _ if emoji.is_some() => WINDOWS_EMOJI,
            _ if script_font.is_some() => script_font.map_or("", |font| font.windows),
            Some(named) => named,
            None if family == "Noto Sans CJK KR" => "Malgun Gothic",
            None => &family,
        };
        // An upright letter takes the height of its row, whatever its width.
        let is_upright = match upright {
            UprightCharacters::All => true,
            UprightCharacters::EastAsian => script == Script::EastAsian,
            _ => false,
        };
        // A stand-in keeps the widths of the font it is there for.
        let replaced = (run.style.font_family.as_deref())
            .filter(|asked| pptx_fonts::is_stand_in(named, asked));
        let narrow_letters = pptx_fonts::missing_ascii_advances(replaced.unwrap_or(named), &style)
            .filter(|_| !is_upright);
        if script == Script::EastAsian && !is_upright {
            advance *= pptx_fonts::east_asian_advance(named, text);
        }
        let measured = if is_maths_family(named) || windows_shares(named).is_some() {
            named
        } else {
            &family
        };
        let (ascent, descent) = shares_of(measured, self.natural_lines);
        let slant = needs_slant(&style, text);
        // PowerPoint kerns only the text a `kern` threshold asks for.
        style.pair_kerning.get_or_insert(PairKerning::Never);
        if slant {
            style.italic = None;
        }
        let mut params = String::new();
        write_text_params_for_text(&mut params, &style, text);
        params.push_str(outline.as_deref().unwrap_or_default());
        let (underline, strike) = self.rules_of(&run.style, &family, size);
        // The layout draws those itself.
        let mut undecorated = run.clone();
        undecorated.style.underline = None;
        undecorated.style.strikethrough = None;
        let wrappers = collect_formatting_wrappers(&undecorated);
        // Text without a fill takes its room and prints nothing.
        let hide = if style.color_alpha.is_some_and(|alpha| alpha <= 0.0) {
            "hide"
        } else {
            ""
        };
        let mut size = size;
        let line_size = size * self.line_scale;
        let (mut ascent, mut descent) = (ascent * line_size, descent * line_size);
        let cell = match upright {
            UprightCharacters::All => {
                let cell = Cell::stacked(measured, size);
                // The line is as wide as its rows are high.
                size = cell.height / 1.2;
                (ascent, descent) = (cell.above, cell.height - cell.above);
                Some(cell)
            }
            UprightCharacters::EastAsian if script == Script::EastAsian => {
                Some(Cell::in_turned_line(size))
            }
            _ => None,
        };
        let cell = cell.unwrap_or_default();
        let separator = if params.is_empty() { "" } else { ", " };
        let draw = if emoji.is_some() {
            // In the room of the Windows font, as large as that draws it.
            format!(
                "{{ let g = text({params}{separator}top-edge: \"baseline\", bottom-edge: \"baseline\", it); \
                 let k = {}pt / calc.max(measure(g).width, 0.1pt) * 100%; \
                 box(width: {}pt, height: 0pt, place(bottom + center, dy: {}pt, {hide}(std.scale(x: k, y: k, origin: bottom + center, g)))) }}",
                number(size * EMOJI_WIDTH_EM),
                number(size * EMOJI_ADVANCE_EM),
                number(size * EMOJI_DROP_EM),
            )
        } else {
            format!("{hide}(text({params}{separator}it))")
        };
        let _ = writeln!(
            self.source,
            "(i: it => {draw}, o: it => [{}#it{}], z: {z}, a: {}, d: {}, t: {}, k: {slant}, u: {is_upright}, r: {}, b: {}, x: {}, c: {}, e: {}, w: {advance}, v: {}, ru: {underline}, rs: {strike}, l: {}),",
            wrappers.concat(),
            "]".repeat(wrappers.len()),
            number(ascent),
            number(descent),
            number(spacing),
            number(cell.height),
            number(cell.baseline),
            number(cell.above),
            is_joined(text),
            if emoji.is_some() {
                "none"
            } else if script == Script::EastAsian {
                "true"
            } else {
                "false"
            },
            narrow_letters.map_or("none".to_string(), |font| format!("\"{font}\"")),
            number(if cell.height > 0.0 { size } else { line_size }),
            z = number(size),
        );
        self.added()
    }

    /// The number of the style just written.
    fn added(&mut self) -> usize {
        self.count += 1;
        self.count - 1
    }

    /// The underline and the strikethrough of `style`, as the layout function
    /// reads them: `y` is a rule's top below the baseline and `t` its
    /// thickness; bars and waves are given in thicknesses, and `g` is the same
    /// for the pieces of one rule.
    ///
    /// PowerPoint hangs a rule from the height its font states instead of
    /// centring it there. A raised run shares the rule of its neighbours; a
    /// lowered one has its own, and so has every struck one. Text that names an
    /// East Asian font takes the underline of that one, whatever its script.
    fn rules_of(&mut self, style: &TextStyle, family: &str, size: f64) -> (String, String) {
        let is_underlined = style.underline == Some(true);
        let is_struck = style.strikethrough == Some(true);
        if !is_underlined && !is_struck {
            return ("none".to_string(), "none".to_string());
        }
        let rules_of = |family: &str| {
            let (weight, is_italic) = (typst_font_weight(style), style.italic == Some(true));
            crate::render::pdf::font_rules_em(family, weight, is_italic)
        };
        let [mut below, mut thickness, above, strike_thickness] =
            rules_of(family).unwrap_or([0.11, 0.06, 0.25, 0.05]);
        let east_asian = style.east_asian_font_family.as_deref();
        // A theme's font that nothing named says nothing.
        if let Some(family) = east_asian.filter(|family| !family.starts_with('+')) {
            [below, thickness] = pptx_fonts::underline_em(family, rules_of);
        }
        let raise = style
            .baseline_shift
            .map_or(0.0, |BaselineShiftEm(shift)| length(shift * size));
        let mut rule = |kind: UnderlineStyle, paint, is_strike, raise: f64, y: f64, t: f64, up| {
            let key: RuleKey = (
                paint,
                style.color_alpha,
                style.glyph_fill.clone(),
                kind,
                is_strike,
                raise,
            );
            let group = self.rules.iter().position(|seen| *seen == key);
            let group = group.unwrap_or_else(|| {
                self.rules.push(key);
                self.rules.len() - 1
            });
            let color = style
                .underline_color
                .filter(|_| !is_strike)
                .map_or("none".to_string(), |color| rgb(&color));
            let (bars, dash, waves) = rule_shape(kind, is_strike);
            format!(
                "(g: {group}, c: {color}, y: {}, t: {}, up: {up}, bars: ({bars}), dash: ({dash}), waves: ({waves}))",
                number((y - raise).clamp(-MAX_FONT_SIZE_PT, MAX_FONT_SIZE_PT)),
                number(t.max(0.0)),
            )
        };
        let underline = if is_underlined {
            rule(
                style.underline_style.unwrap_or_default(),
                style.underline_color.or(style.color),
                false,
                raise.min(0.0),
                below * size,
                thickness * size,
                raise > 0.0,
            )
        } else {
            "none".to_string()
        };
        let strike = if is_struck {
            let pattern = if style.double_strikethrough == Some(true) {
                UnderlinePattern::Double
            } else {
                UnderlinePattern::Solid
            };
            rule(
                UnderlineStyle {
                    pattern,
                    heavy: false,
                },
                style.color,
                true,
                raise,
                -above * size,
                strike_thickness * size,
                false,
            )
        } else {
            "none".to_string()
        };
        (underline, strike)
    }
}

/// The bars, dashes and waves of a rule in its thickness: a bar is its top and
/// height, dashes alternate with gaps, and a wave is its top, height and
/// thickness, where nothing means a hairline.
fn rule_shape(kind: UnderlineStyle, is_strike: bool) -> (&'static str, &'static str, &'static str) {
    let bars = match (kind.pattern, kind.heavy) {
        (UnderlinePattern::Double, _) if is_strike => "(-1, 1), (1, 1)",
        (UnderlinePattern::Double, _) => "(-1, 0.5), (0.5, 0.5)",
        (UnderlinePattern::Wave | UnderlinePattern::DoubleWave, _) => "",
        (_, true) => "(-1, 1.5),",
        (_, false) => "(0, 1),",
    };
    let dash = match kind.pattern {
        UnderlinePattern::Dotted => "1, 1",
        UnderlinePattern::Dash => "3, 2",
        UnderlinePattern::LongDash => "7, 4",
        UnderlinePattern::DotDash => "3, 2, 1, 2",
        UnderlinePattern::DotDotDash => "3, 2, 1, 2, 1, 2",
        _ => "",
    };
    let waves = match (kind.pattern, kind.heavy) {
        (UnderlinePattern::Wave, false) => "(-0.5, 2, 0),",
        (UnderlinePattern::Wave, true) => "(-0.5, 2, 0.5),",
        (UnderlinePattern::DoubleWave, _) => "(-1, 1, 0), (0, 1, 0)",
        _ => "",
    };
    (bars, dash, waves)
}

/// The square a character stands upright in within a turned line, in points.
#[derive(Default)]
struct Cell {
    /// Its height, which is how far along the line it reaches.
    height: f64,
    /// From its top to the character's baseline.
    baseline: f64,
    /// How far it reaches over the line's own baseline.
    above: f64,
}

impl Cell {
    fn in_turned_line(size: f64) -> Self {
        Self {
            height: size,
            baseline: 0.859 * size,
            above: 0.842 * size,
        }
    }

    /// The row of a stacked character: its font's Windows line and a sixth of
    /// that above, as measured with Calibri, Arial and MS Gothic.
    fn stacked(family: &str, size: f64) -> Self {
        let (ascent, descent) = windows_shares(family)
            .or_else(|| crate::render::pdf::font_windows_metrics_em(family))
            .unwrap_or(UNKNOWN_SHARES);
        let line = ascent + descent;
        let height = line * 7.0 / 6.0 * size;
        Self {
            height,
            baseline: (ascent + line / 6.0) * size,
            // What the layout gives a line of 100% above its baseline.
            above: 0.75 * height,
        }
    }
}

fn needs_slant(style: &TextStyle, sample: &str) -> bool {
    // Typst takes Arial Black for the heaviest Arial, and so its italic for that
    // of Arial. On Windows it has none.
    let is_arial_black = (style.font_family.as_deref())
        .is_some_and(|family| family.trim().eq_ignore_ascii_case("Arial Black"));
    style.italic == Some(true)
        && (is_arial_black
            || font_subst::needs_synthetic_oblique(
                style.font_family.as_deref(),
                style.east_asian_font_family.as_deref(),
                sample,
                font_subst::text_script(sample),
            ))
}

fn font_size(style: &TextStyle) -> f64 {
    let size = style
        .font_size
        .unwrap_or(crate::defaults::TYPST_DEFAULT_FONT_SIZE_PT);
    if size.is_finite() {
        size.clamp(0.1, MAX_FONT_SIZE_PT)
    } else {
        crate::defaults::TYPST_DEFAULT_FONT_SIZE_PT
    }
}

/// The ascent and descent in em of fonts that Windows measures otherwise than
/// the font that stands in for them states, or than a face of the same family.
const WINDOWS_SHARES: &[(&str, (f64, f64))] = &[
    ("Aptos", (0.939, 0.2817)),
    ("Aptos Narrow", (0.939, 0.2817)),
    ("Arial Black", (1.1006, 0.3096)),
    ("Ebrima", (1.079, 0.251)),
    ("Leelawadee UI", (1.079, 0.251)),
    ("Malgun Gothic", (1.0884, 0.2417)),
    ("Microsoft JhengHei", (1.0757, 0.2544)),
    ("Microsoft YaHei", (1.0581, 0.2617)),
    ("MS Gothic", (0.8594, 0.1406)),
    ("MS PGothic", (0.8594, 0.1406)),
    ("Nirmala UI", (1.079, 0.251)),
    ("Palatino Linotype", (1.0498, 0.2993)),
    (WINDOWS_EMOJI, (1.079, 0.251)),
    ("SimSun", (0.8594, 0.1406)),
    ("Segoe UI", (1.079, 0.251)),
    ("Tahoma", (1.0005, 0.2065)),
    ("Verdana", (1.0054, 0.21)),
    ("Yu Gothic", (0.9849, 0.3022)),
];

/// Those of a font that nothing is known of.
const UNKNOWN_SHARES: (f64, f64) = (0.95, 0.25);

pub(super) fn windows_shares(family: &str) -> Option<(f64, f64)> {
    WINDOWS_SHARES
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(family.trim()))
        .map(|(_, shares)| *shares)
}

/// A font's ascent and descent in the 1.2em line, in em.
pub(super) fn line_shares(family: &str) -> (f64, f64) {
    if let Some((ascent, descent)) = windows_shares(family) {
        let scale = 1.2 / (ascent + descent);
        return (ascent * scale, descent * scale);
    }
    // The font states room for the tallest formula; a line of text in it takes
    // no more than this.
    if is_maths_family(family) {
        return (0.9744, 0.2183);
    }
    crate::render::pdf::powerpoint_line_box_em_for_families(&[family])
        .filter(|(ascent, descent)| ascent.is_finite() && descent.is_finite())
        .unwrap_or(UNKNOWN_SHARES)
}

/// A font's own ascent and descent in em, as Windows measures it, the gap it
/// asks for between lines counted above.
pub(crate) fn natural_line_shares(family: &str) -> (f64, f64) {
    if let Some(shares) = windows_shares(family) {
        return shares;
    }
    // A line of it is as high as one of Cambria.
    if is_maths_family(family) {
        return (0.95, 0.2223);
    }
    crate::render::pdf::font_chart_band_metrics_em(family)
        .map(|(ascent, descent, height)| (height.max(ascent + descent) - descent, descent))
        .filter(|(ascent, descent)| ascent.is_finite() && descent.is_finite())
        .unwrap_or(UNKNOWN_SHARES)
}

fn shares_of(family: &str, natural_lines: bool) -> (f64, f64) {
    if natural_lines {
        natural_line_shares(family)
    } else {
        line_shares(family)
    }
}

/// The items of one paragraph: `(kind, style, text, link, splits)`, where a
/// link of 1 joins a word to the item before, of 2 prints a hyphen if the line
/// breaks between them and of 3 joins it past the end of the line if need be;
/// a word that splits fills the line it does not fit. A line break of link 1
/// is as high as text, a tab of link 1 lines decimals up at a comma. Kind 0 is a word, 1
/// spaces, 2 a tab, 3 a line break, 4 the marker and 5 a part of an equation,
/// whose text is Typst maths. A last field says whether
/// the item runs from right to left.
struct Items<'a, 'b> {
    out: &'a mut String,
    styles: &'a mut Styles<'b>,
    upright: UprightCharacters,
    /// Whether the line may break before the next word.
    breakable: bool,
    breaks: LineBreaks,
    /// The character the next run starts with.
    following: Option<char>,
    /// Whether a soft hyphen comes before the next word.
    hyphenated: bool,
    /// Which characters of the run at hand run from right to left; empty where
    /// all follow the paragraph.
    directions: Vec<bool>,
    right_to_left: bool,
    /// The direction of the item at hand.
    backwards: bool,
}

impl Items<'_, '_> {
    fn item(&mut self, kind: u8, style: usize, text: &str, join: Join, splits: bool) {
        let link = match join {
            Join::Kept => 1,
            Join::Hanging => 3,
            Join::Free if self.hyphenated && kind == 0 => 2,
            Join::Free => 0,
        };
        let _ = write!(
            self.out,
            "({kind}, {style}, \"{}\", {link}, {splits}, {}),",
            escape_typst_string(text),
            self.backwards,
        );
        self.hyphenated = false;
    }

    /// Write an equation: an item for each part a line may end after.
    fn equation(&mut self, run: &Run, equations: &[&MathEquation]) {
        // Its size and paint are the run's; its font is its own.
        let mut styled = run.clone();
        styled.style.font_family = Some(MATHS_FAMILY.to_string());
        styled.style.east_asian_font_family = None;
        styled.style.letter_spacing = None;
        let style = self.styles.index(&styled, "x", UprightCharacters::None);
        let mut link = u8::from(!self.breakable);
        for equation in equations {
            // The room before its operator, which the start of a line drops.
            let lead = match equation.opens_with {
                EquationOperator::None => 0.0,
                EquationOperator::Binary => 4.0 / 18.0,
                EquationOperator::Relation => 5.0 / 18.0,
            };
            let content = if equation.display {
                format!("$#math.display(${}$)$", equation.content)
            } else {
                format!("${}$", equation.content)
            };
            let _ = write!(
                self.out,
                "(5, {style}, {content}, {link}, false, {}, {lead}, {}),",
                self.backwards,
                equation.opens_with == EquationOperator::Relation
            );
            link = 0;
        }
        self.breaks.gap();
        self.breakable = false;
    }

    fn run(&mut self, run: &Run) {
        if let Some(equations) = equations(run) {
            self.equation(run, &equations);
            return;
        }
        if run.style.small_caps == Some(true) && run.style.all_caps != Some(true) {
            self.small_caps(run);
        } else if run.style.all_caps == Some(true) {
            let mut upper = run.clone();
            upper.text = run.text.to_uppercase();
            self.directions = uppercase_directions(&run.text, &self.directions);
            self.plain(&upper);
        } else {
            self.plain(run);
        }
    }

    fn small_caps(&mut self, run: &Run) {
        let directions = std::mem::take(&mut self.directions);
        let mut start = 0;
        let is_small = |character: char| character.is_lowercase();
        // Raised and lowered text is small already.
        let is_shifted = (run.style.baseline_shift)
            .is_some_and(|crate::ir::BaselineShiftEm(shift)| shift != 0.0);
        while let Some(first) = run.text[start..].chars().next() {
            let end = run.text[start..]
                .find(|character| is_small(character) != is_small(first))
                .map_or(run.text.len(), |offset| start + offset);
            let mut part = run.clone();
            part.style.small_caps = None;
            part.text = run.text[start..end].to_uppercase();
            let before = run.text[..start].chars().count();
            self.directions = uppercase_directions(
                &run.text[start..end],
                directions.get(before..).unwrap_or_default(),
            );
            if is_small(first) && !is_shifted {
                let size = font_size(&run.style);
                part.style.font_size = Some(size * SMALL_CAPS_SCALE);
                part.style.pair_kerning =
                    (run.style.pair_kerning).map(|kerning| kerning.at_part_of(size));
                // Its line stays as high as capitals would make it.
                self.styles.line_scale = 1.0 / SMALL_CAPS_SCALE;
            }
            self.plain(&part);
            self.styles.line_scale = 1.0;
            start = end;
        }
    }

    fn plain(&mut self, run: &Run) {
        let mut word_start: Option<usize> = None;
        let directions = std::mem::take(&mut self.directions);
        let mut directions = directions.iter().copied();
        let mut characters = run.text.char_indices().peekable();
        let is_stacked = self.upright == UprightCharacters::All;
        let mut rows = if is_stacked {
            row_ends(&run.text)
        } else {
            Vec::new()
        }
        .into_iter()
        .peekable();
        let is_kerned = run
            .style
            .pair_kerning
            .is_some_and(|kerning| kerning.applies_at(run.style.font_size));
        while let Some((offset, character)) = characters.next() {
            let direction = directions.next().unwrap_or(self.right_to_left);
            // Letters below one another follow in the order they are read in.
            let backwards = direction && (!is_stacked || self.right_to_left);
            if backwards != self.backwards {
                self.word(run, word_start.take(), offset);
                self.backwards = backwards;
            }
            if let Some(length) = emoji_end(&run.text[offset..]) {
                self.word(run, word_start.take(), offset);
                let end = offset + length;
                while characters.next_if(|(at, _)| *at < end).is_some() {
                    directions.next();
                }
                self.word(run, Some(offset), end);
                continue;
            }
            // PowerPoint takes these for a part of their own: nothing is kerned
            // with one that follows it.
            if matches!(character, '-' | ';') && is_kerned {
                self.word(run, word_start.take(), offset);
            }
            let kind = match character {
                ' ' | '\u{3000}' => 1,
                '\t' => 2,
                '\u{000B}' | '\n' | '\r' => 3,
                // PowerPoint neither prints nor breaks at a zero width space.
                '\u{200B}' | '\u{FEFF}' => 5,
                '\u{00AD}' => 6,
                _ => 0,
            };
            if kind != 0 {
                self.word(run, word_start.take(), offset);
            }
            let next = offset + character.len_utf8();
            match kind {
                0 => {
                    let start = *word_start.get_or_insert(offset);
                    let following = characters.peek().map(|(_, following)| *following);
                    let break_after = script(character) == Script::EastAsian
                        || matches!(character, '-' | '\u{2013}' | '\u{2014}')
                        || following.is_some_and(|c| script(c) == Script::EastAsian);
                    while rows.next_if(|end| *end < next).is_some() {}
                    if is_stacked && rows.peek().is_some_and(|end| *end > next) {
                        continue;
                    }
                    if break_after || is_stacked {
                        self.word(run, Some(start), next);
                        word_start = None;
                        self.breakable = break_after;
                    }
                }
                1 => {
                    let mut end = next;
                    while let Some(&(at, following)) = characters.peek() {
                        if following != character {
                            break;
                        }
                        end = at + following.len_utf8();
                        characters.next();
                        directions.next();
                    }
                    let text = &run.text[offset..end];
                    let style = self.styles.index(run, text, self.upright);
                    self.item(1, style, text, Join::Free, false);
                    self.breaks.gap();
                    self.breakable = true;
                }
                2 | 3 => {
                    let style = self.styles.index(run, "", self.upright);
                    // Unlike `a:br`, a line feed in the text counts for its line.
                    let counts = matches!(character, '\n' | '\r')
                        // And a decimal tab goes by the comma of its language.
                        || kind == 2 && run.style.decimal_comma == Some(true);
                    let join = if counts { Join::Kept } else { Join::Free };
                    self.item(kind, style, "", join, false);
                    self.breaks.gap();
                    self.breakable = true;
                }
                6 => {
                    self.breaks.gap();
                    self.breakable = true;
                    self.hyphenated = true;
                }
                _ => {}
            }
        }
        self.word(run, word_start, run.text.len());
    }

    fn word(&mut self, run: &Run, start: Option<usize>, end: usize) {
        let Some(start) = start.filter(|start| *start < end) else {
            return;
        };
        let text = &run.text[start..end];
        if self.upright == UprightCharacters::All {
            // Each letter is a row of its own, and breaks from the last one only
            // where a word lying flat may break.
            let language = run.style.line_language.unwrap_or(LineLanguage::Other);
            let join = if self.breakable || self.breaks.breaks_words(language) {
                Join::Free
            } else {
                Join::Kept
            };
            let style = self.styles.index(run, text, self.upright);
            self.item(0, style, text, join, false);
            return;
        }
        let script = text.chars().next().map_or(Script::Latin, script);
        let language = run.style.line_language.unwrap_or(LineLanguage::Other);
        let next = run.text[end..].chars().next().or(self.following);
        let mut join = self.breaks.join(text, language, next);
        if join == Join::Free && !self.breakable && script == Script::Latin {
            join = Join::Kept;
        }
        let splits = script == Script::Latin
            && text.chars().nth(1).is_some()
            && text.starts_with(char::is_alphanumeric)
            && self.breaks.breaks_words(language);
        let style = self.styles.index(run, text, self.upright);
        self.item(0, style, text, join, splits);
        self.breakable = script == Script::EastAsian;
    }
}

/// The directions of `text`'s characters once in capitals, which may be more.
fn uppercase_directions(text: &str, directions: &[bool]) -> Vec<bool> {
    text.chars()
        .zip(directions)
        .flat_map(|(character, back)| character.to_uppercase().map(|_| *back))
        .collect()
}

/// A bullet of a symbol font, whose characters are codes and not letters: the
/// private use code of its glyph where the font is there to draw it, else the
/// Unicode character that looks like it.
fn printable_marker(text: &str, style: &TextStyle) -> (String, TextStyle) {
    let family = style.font_family.as_deref().unwrap_or_default();
    let mut characters = text.chars();
    if let (Some(character), None) = (characters.next(), characters.next())
        && is_symbol_family(family)
    {
        let code = symbol_code(character);
        if let Some(glyph) = char::from_u32(0xF000 + code) {
            let glyph = glyph.to_string();
            if let Some(family) = pptx_fonts::symbol_family(family, &glyph) {
                let style = TextStyle {
                    font_family: Some(family.to_string()),
                    ..style.clone()
                };
                return (glyph, style);
            }
        }
        if let Some(look_alike) = wingdings_look_alike(family, code) {
            return (
                look_alike.to_string(),
                TextStyle {
                    font_family: None,
                    ..style.clone()
                },
            );
        }
    }
    let (text, marker_style) = renderable_unordered_marker(text, Some(style));
    (
        text,
        marker_style.unwrap_or_else(|| TextStyle {
            font_family: None,
            ..style.clone()
        }),
    )
}

/// The code of a symbol font's glyph that `character` stands for. PowerPoint
/// takes the characters that Windows-1252 has between 0x80 and 0x9F for those
/// bytes, and the low byte of any other.
fn symbol_code(character: char) -> u32 {
    // Zero where the code page has no character.
    const FROM_0X80: [u16; 32] = [
        0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
        0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC,
        0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
    ];
    let code = character as u32;
    FROM_0X80
        .iter()
        .position(|known| *known != 0 && u32::from(*known) == code)
        .map_or(code & 0xFF, |index| 0x80 + index as u32)
}

fn is_symbol_family(family: &str) -> bool {
    [
        "Symbol",
        "Webdings",
        "Wingdings",
        "Wingdings 2",
        "Wingdings 3",
    ]
    .iter()
    .any(|symbol| family.trim().eq_ignore_ascii_case(symbol))
}

/// A bullet of a symbol font that no free font replaces, drawn as its glyph
/// is: its advance and its box above the baseline, in em.
struct DrawnBullet {
    shape: BulletShape,
    advance: f64,
    left: f64,
    bottom: f64,
    width: f64,
    height: f64,
}

#[derive(Clone, Copy)]
enum BulletShape {
    Disc,
    Ring,
    /// A ring around a disc.
    Target,
    Square,
    Frame,
    Diamond,
    Plus,
    /// A triangle that points to the right.
    Triangle,
}

impl DrawnBullet {
    fn typst(&self, size: f64, paint: &str) -> String {
        let (width, height) = (number(self.width * size), number(self.height * size));
        // A ring's line lies within its box.
        let ring = |share: f64| {
            let line = self.width * share;
            format!(
                "pad({}pt, circle(radius: {}pt, stroke: {}pt + {paint}))",
                number(line * size / 2.0),
                number((self.width - line) * size / 2.0),
                number(line * size),
            )
        };
        let polygon = |points: &[(f64, f64)]| {
            let points: String = points
                .iter()
                .map(|(x, y)| {
                    let (x, y) = (x * self.width * size, y * self.height * size);
                    format!("({}pt, {}pt), ", number(x), number(y))
                })
                .collect();
            format!("polygon(fill: {paint}, {points})")
        };
        match self.shape {
            BulletShape::Disc => {
                format!("ellipse(width: {width}pt, height: {height}pt, fill: {paint})")
            }
            BulletShape::Ring => ring(0.23),
            BulletShape::Target => format!(
                "box(width: {width}pt, height: {height}pt, {{ place(top + left, {}); place(center + horizon, circle(radius: {}pt, fill: {paint})) }})",
                ring(0.1),
                number(self.width * size * 0.23),
            ),
            BulletShape::Square => {
                format!("rect(width: {width}pt, height: {height}pt, fill: {paint})")
            }
            BulletShape::Frame => {
                let line = self.width * size * 0.27;
                format!(
                    "pad({}pt, rect(width: {}pt, height: {}pt, stroke: {}pt + {paint}))",
                    number(line / 2.0),
                    number(self.width * size - line),
                    number(self.height * size - line),
                    number(line),
                )
            }
            BulletShape::Diamond => polygon(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
            BulletShape::Plus => polygon(&[
                (0.42, 0.0),
                (0.58, 0.0),
                (0.58, 0.42),
                (1.0, 0.42),
                (1.0, 0.58),
                (0.58, 0.58),
                (0.58, 1.0),
                (0.42, 1.0),
                (0.42, 0.58),
                (0.0, 0.58),
                (0.0, 0.42),
                (0.42, 0.42),
            ]),
            BulletShape::Triangle => polygon(&[(0.0, 0.0), (1.0, 0.5), (0.0, 1.0)]),
        }
    }
}

/// How to draw the bullet `text` of a symbol font that this machine lacks; the
/// ones that themes and slides are seen to use.
fn drawn_bullet(family: &str, text: &str) -> Option<DrawnBullet> {
    let mut characters = text.chars();
    let (character, None) = (characters.next()?, characters.next()) else {
        return None;
    };
    let family = family.trim().to_lowercase();
    // The advance, then left, bottom, width and height, in thousandths of an em.
    let (shape, [advance, left, bottom, width, height]) =
        match (family.as_str(), symbol_code(character)) {
            ("wingdings 2", 0x96) => (BulletShape::Disc, [361, 84, 266, 194, 191]),
            ("wingdings 2", 0x97) => (BulletShape::Disc, [554, 84, 169, 386, 385]),
            ("wingdings 2", 0x9B) => (BulletShape::Ring, [891, 84, 0, 724, 722]),
            ("wingdings 2", 0x9E) => (BulletShape::Target, [891, 84, 0, 724, 722]),
            ("wingdings 2", 0xA0) => (BulletShape::Square, [361, 84, 266, 194, 191]),
            ("wingdings 2", 0xA1) => (BulletShape::Square, [554, 84, 169, 386, 385]),
            ("wingdings 2", 0xA4) => (BulletShape::Frame, [891, 84, 0, 724, 722]),
            ("wingdings 2", 0xAE) => (BulletShape::Diamond, [713, 84, 89, 546, 544]),
            ("wingdings 2", 0xC9) => (BulletShape::Plus, [891, 84, 0, 724, 722]),
            ("wingdings 3", 0x75) => (BulletShape::Triangle, [879, 84, -55, 724, 833]),
            ("wingdings 3", 0x7D) => (BulletShape::Triangle, [530, 84, 0, 362, 722]),
            ("wingdings 3", 0x84) => (BulletShape::Triangle, [891, 216, 49, 543, 625]),
            ("wingdings 3", 0xAD) => (BulletShape::Square, [289, 48, 266, 193, 191]),
            ("webdings", 0x34) => (BulletShape::Triangle, [1000, 375, 0, 313, 625]),
            _ => return None,
        };
    let em = |thousandths: i32| f64::from(thousandths) / 1000.0;
    (!font_subst::is_primary_font_available(&family)).then(|| DrawnBullet {
        shape,
        advance: em(advance),
        left: em(left),
        bottom: em(bottom),
        width: em(width),
        height: em(height),
    })
}

/// The numbers from one to ten in an open circle, then in a filled one.
const CIRCLED: [&str; 20] = [
    "\u{2460}", "\u{2461}", "\u{2462}", "\u{2463}", "\u{2464}", "\u{2465}", "\u{2466}", "\u{2467}",
    "\u{2468}", "\u{2469}", "\u{2776}", "\u{2777}", "\u{2778}", "\u{2779}", "\u{277A}", "\u{277B}",
    "\u{277C}", "\u{277D}", "\u{277E}", "\u{277F}",
];

/// The bullets PowerPoint's own list gallery takes from Wingdings, and the
/// numbers its lists do.
fn wingdings_look_alike(family: &str, code: u32) -> Option<&'static str> {
    if !family.trim().eq_ignore_ascii_case("Wingdings") {
        return None;
    }
    Some(match code {
        // The numbers in a circle, open and filled.
        0x81..=0x8A => return CIRCLED.get(code as usize - 0x81).copied(),
        0x8C..=0x95 => return CIRCLED.get(code as usize - 0x8C + 10).copied(),
        0x6C => "\u{25CF}",
        0x6E => "\u{25A0}",
        0x6F => "\u{25A1}",
        0x71 => "\u{2751}",
        0x75 => "\u{25C6}",
        0x76 => "\u{2756}",
        0x9F => "\u{2022}",
        0xA7 => "\u{25AA}",
        0xA8 => "\u{25FB}",
        0xD8 => "\u{27A2}",
        0xE0 => "\u{2192}",
        0xFC => "\u{2714}",
        _ => return None,
    })
}

fn write_paragraph(
    out: &mut String,
    style: &ParagraphStyle,
    extra: &crate::ir::PowerPointParagraph,
    body: &PowerPointTextBody,
    items: &str,
) {
    let outer = body.keeps_outer_spacing;
    let mut mark_size = extra.mark_font_size_pt.clamp(0.1, MAX_FONT_SIZE_PT);
    let (mut mark_ascent, mut mark_descent) = match extra.mark_font_family.as_deref() {
        Some(family) => shares_of(pptx_fonts::printed_family(family), body.natural_lines),
        // A line of the mark alone has no other height there.
        None if body.natural_lines => UNKNOWN_SHARES,
        None => (0.0, 0.0),
    };
    if body.upright == UprightCharacters::All {
        let family = extra.mark_font_family.as_deref().unwrap_or("Arial");
        let cell = Cell::stacked(pptx_fonts::printed_family(family), mark_size);
        mark_size = cell.height / 1.2;
        mark_ascent = cell.above / mark_size;
        mark_descent = (cell.height - cell.above) / mark_size;
    }
    let alignment = match style.alignment {
        Some(Alignment::Center) => 1,
        Some(Alignment::Right) => 2,
        Some(Alignment::Justify) => 3,
        _ => 0,
    };
    let fill = match style.line_break_rules.justification {
        Some(Justification::Letters) => 2,
        Some(Justification::Spaces) => 1,
        _ => 0,
    };
    // The file's percentage counts in whole percents.
    let (spacing_kind, spacing) = match style.line_spacing {
        Some(LineSpacing::Proportional(factor)) => (0, (length(factor) * 100.0).round() / 100.0),
        Some(LineSpacing::Exact(points) | LineSpacing::AtLeast(points)) => (1, points),
        None => (0, 1.0),
    };
    let default_tab = style
        .default_tab_stop_pt
        .filter(|width| width.is_finite() && *width >= 1.0)
        .unwrap_or(DEFAULT_TAB_PT);
    let mut stops: Vec<&TabStop> = style
        .tab_stops
        .iter()
        .flatten()
        .filter(|stop| stop.position.is_finite())
        .collect();
    stops.sort_by(|left, right| left.position.total_cmp(&right.position));
    let mut tabs = String::new();
    for stop in stops {
        let kind = match stop.alignment {
            TabAlignment::Left => 0,
            TabAlignment::Center => 1,
            TabAlignment::Right => 2,
            TabAlignment::Decimal => 3,
        };
        let _ = write!(tabs, "({}, {kind}),", number(stop.position));
    }
    let mut flags = String::new();
    if extra.lines_start_together {
        flags.push_str("together: true, ");
    }
    if body.natural_lines {
        flags.push_str("natural: true, ");
    }
    let _ = writeln!(
        out,
        "({flags}al: {alignment}, fi: {fill}, rtl: {}, ml: {}, ind: {}, mr: {}, bef: {}, aft: {}, outer: {outer}, sp: ({spacing_kind}, {}), \
         dtab: {}, tabs: ({tabs}), mz: {}, ma: {}, md: {}, items: ({items})),",
        style.direction == Some(crate::ir::TextDirection::Rtl),
        number(style.indent_left.unwrap_or(0.0)),
        number(style.indent_first_line.unwrap_or(0.0)),
        number(style.indent_right.unwrap_or(0.0)),
        number(style.space_before.unwrap_or(0.0)),
        number(style.space_after.unwrap_or(0.0)),
        number(spacing.max(0.0)),
        number(default_tab),
        number(mark_size),
        number(mark_ascent),
        number(mark_descent),
    );
}

/// The paragraphs of a text as the layout function reads them, their styles
/// added to `styles`, for columns `width` points wide. `None` when it cannot lay the text out.
pub(super) fn paragraphs_source(
    text_box: &TextBoxData,
    body: &PowerPointTextBody,
    width: f64,
    styles: &mut Styles<'_>,
) -> Option<String> {
    let paragraphs = paragraphs(&text_box.content)?;
    // Rows of single letters break between any two, and unwrapped lines never.
    let is_broken = !text_box.no_wrap && body.upright != UprightCharacters::All;
    let line_width = |paragraph: &Paragraph| {
        let inset = |inset: Option<f64>| length(inset.unwrap_or(0.0)).max(0.0);
        if is_broken {
            width - inset(paragraph.style.indent_left) - inset(paragraph.style.indent_right)
        } else {
            f64::INFINITY
        }
    };
    if paragraphs.len() != body.paragraphs.len()
        || paragraphs.iter().any(|paragraph| {
            paragraph.runs.iter().any(|run| {
                run.footnote.is_some()
                    || run.inline_box.is_some() && equations(run).is_none()
                    || has_complex_script(&run.text)
            }) || breaks_by_dictionary(paragraph, line_width(paragraph))
        })
    {
        return None;
    }

    styles.natural_lines = body.natural_lines;
    let mut source = String::new();
    for (paragraph, extra) in paragraphs.iter().zip(&body.paragraphs) {
        let blank = is_pptx_blank_list_item(paragraph);
        let right_to_left = paragraph.style.direction == Some(crate::ir::TextDirection::Rtl);
        let mut items = String::new();
        let mut writer = Items {
            out: &mut items,
            styles: &mut *styles,
            upright: body.upright,
            breakable: true,
            breaks: LineBreaks::new(paragraph.style.line_break_rules),
            following: None,
            hyphenated: false,
            directions: Vec::new(),
            right_to_left,
            backwards: right_to_left,
        };
        if let Some((marker, picture)) = extra
            .marker
            .as_ref()
            .and_then(|marker| Some((marker, marker.picture.as_ref()?)))
        {
            let style = writer.styles.picture(picture, &marker.style);
            writer.item(4, style, "\u{2022}", Join::Free, false);
        } else if let Some(marker) = extra
            .marker
            .as_ref()
            .filter(|marker| !marker.text.is_empty())
        {
            let family = marker.style.font_family.as_deref().unwrap_or_default();
            if let Some(bullet) = drawn_bullet(family, &marker.text) {
                let style = writer.styles.drawn_bullet(&bullet, &marker.style);
                writer.item(4, style, "\u{2022}", Join::Free, false);
            } else {
                let (text, style) = printable_marker(&marker.text, &marker.style);
                let run = Run {
                    text,
                    style: TextStyle {
                        small_caps: None,
                        letter_spacing: None,
                        ..style
                    },
                    href: None,
                    footnote: None,
                    inline_box: None,
                };
                let style = writer.styles.index(&run, &marker.text, body.upright);
                // A number before text from right to left runs that way itself only
                // where the text is centred or justified.
                let is_number = run
                    .text
                    .contains(|character: char| character.is_ascii_digit());
                let is_aligned_to_a_side = !matches!(
                    paragraph.style.alignment,
                    Some(Alignment::Center | Alignment::Justify)
                );
                writer.backwards = right_to_left && !(is_number && is_aligned_to_a_side);
                writer.item(4, style, &run.text, Join::Free, false);
                writer.backwards = right_to_left;
            }
        }
        if !blank {
            let runs: Vec<&Run> = paragraph
                .runs
                .iter()
                .filter(|run| run.text != PPTX_BLANK_LIST_ITEM_SENTINEL)
                .collect();
            let mut directions = directions(&runs, right_to_left).into_iter().flatten();
            let mut runs = runs.into_iter().peekable();
            while let Some(run) = runs.next() {
                writer.directions = directions.next().unwrap_or_default();
                writer.following = runs.peek().and_then(|run| run.text.chars().next());
                writer.run(run);
            }
        }
        write_paragraph(&mut source, &paragraph.style, extra, body, &items);
    }
    Some(source)
}

/// Where text starts, and the room it has, between two insets. Insets that
/// leave less than none are both held to have gone too far.
pub(super) fn seat(start: f64, room: f64) -> (f64, f64) {
    let room = length(room);
    if room < 0.0 {
        (start + room / 2.0, 0.0)
    } else {
        (start, room)
    }
}

pub(super) fn anchor_code(anchor: TextBoxVerticalAlign) -> u8 {
    match anchor {
        TextBoxVerticalAlign::Top => 0,
        TextBoxVerticalAlign::Center => 1,
        TextBoxVerticalAlign::Bottom => 2,
    }
}

/// How far below its place PowerPoint prints text that stands `y` down a page:
/// it stretches the text of a page by a five thousandth, and rounds down it.
fn page_drift(y: f64) -> f64 {
    0.012 + 0.0002 * y.clamp(0.0, MAX_FONT_SIZE_PT)
}

/// Write the text of a slide's text box, laid out as PowerPoint does, placed
/// relative to the box's top left corner; `ctx.slide_text_place` says where
/// on the slide the box is. Returns whether it did: a text it
/// cannot lay out is left to the caller.
pub(super) fn write_text_body(
    out: &mut String,
    text_box: &TextBoxData,
    body: &PowerPointTextBody,
    width: f64,
    height: f64,
    ctx: &mut GenCtx,
) -> bool {
    let (middle, turn) = ctx.slide_text_place;
    let mut styles = Styles::new(ctx);
    // PowerPoint seats text on the middle of insets wider or higher than the
    // box they leave no room in.
    let padding = &text_box.padding;
    let (x, inner_width) = seat(padding.left, width - padding.left - padding.right);
    let (y, inner_height) = seat(padding.top, height - padding.top - padding.bottom);
    // It is down the page whichever way the text runs.
    let drift = page_drift(middle);
    let (sin, cos) = turn.to_radians().sin_cos();
    let (x, y) = (x + drift * sin, y + drift * cos);
    let columns = body.columns.max(1);
    let gap = length(body.column_gap_pt).max(0.0);
    let column_width = ((inner_width - gap * f64::from(columns - 1)) / f64::from(columns)).max(0.0);
    let Some(source) = paragraphs_source(text_box, body, column_width, &mut styles) else {
        return false;
    };
    let _ = writeln!(
        out,
        "#place(top + left, dx: {}pt, dy: {}pt, o2p-pptx-body(({}), {}, {}, ({source}), anchor: {}, center: {}, wrap: {}, cols: {}, gap: {}, back: {}, over: {}))",
        number(x),
        number(y),
        styles.source,
        number(column_width),
        number(inner_height),
        anchor_code(text_box.vertical_align),
        body.anchor_center,
        !text_box.no_wrap,
        columns,
        number(gap),
        body.lines_from_left,
        match body.overflow {
            TextOverflow::Shown => 0,
            TextOverflow::Cut => 1,
            TextOverflow::Ellipsis => 2,
        },
    );
    true
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "pptx_text_layout_tests.rs"]
pub(super) mod tests;
