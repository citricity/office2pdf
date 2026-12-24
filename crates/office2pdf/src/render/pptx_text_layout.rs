//! PowerPoint's line layout for a slide's text box.
//!
//! Typst breaks, spaces and seats lines by its own rules, so the text of a
//! slide is laid out here by PowerPoint's: this file turns the paragraphs into
//! breakable items with their font metrics, and `pptx_text_layout.typ`
//! measures them, fills the lines and places each one.
//!
//! The rules, measured on synthetic decks exported by PowerPoint 16 for
//! Windows (sizes in points, nothing rounded):
//!
//! - A line is 1.2 times its largest run high, whatever the font. Its
//!   baseline divides that height as the fonts' `usWin` ascent and descent do;
//!   with several fonts each is first scaled to 1.2 times its own size. The
//!   paragraph mark's font counts on the last line. A bullet never does.
//! - `lnSpc` changes the advance and keeps the descent, but the baseline is
//!   never higher than three quarters of the advance; above 100% it is
//!   exactly there. The last line ends at its plain descent.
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
//! - Overflowing text keeps its anchor: centred text overflows both ways,
//!   bottom-anchored text upwards.

use std::fmt::Write;

use super::lists::renderable_unordered_marker;
use super::pptx_line_breaks::{Join, LineBreaks};
use super::*;
use crate::ir::{
    LineLanguage, MarkerPicture, PairKerning, PowerPointTextBody, TextOverflow, UprightCharacters,
};
use crate::render::font_subst;

const LAYOUT_FUNCTION: &str = include_str!("pptx_text_layout.typ");

/// Small capitals are capitals at this share of the size.
const SMALL_CAPS_SCALE: f64 = 0.8;

/// Bounds for sizes and coordinates a file states, so that layout stays
/// finite: PowerPoint itself stops at 4000pt text and 56 inch slides.
const MAX_FONT_SIZE_PT: f64 = 4_000.0;
const MAX_LENGTH_PT: f64 = 100_000.0;

/// The distance of tab stops a paragraph does not state.
const DEFAULT_TAB_PT: f64 = 72.0;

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
fn needs_complex_layout(text: &str) -> bool {
    text.chars().any(|character| {
        matches!(
            character as u32,
            0x0700..=0x074F | 0x0780..=0x109F
                | 0x1780..=0x17FF
                | 0x1900..=0x1CFF
                | 0xA800..=0xA95F
                | 0xA980..=0xABFF
                | 0x10800..=0x10FFF
                | 0x11000..=0x11FFF
                | 0x1E800..=0x1EFFF
        )
    })
}

/// Whether a word's letters join, so that only the whole of it has a width.
fn is_joined(text: &str) -> bool {
    text.chars().any(|character| {
        matches!(
            character as u32,
            0x0600..=0x06FF | 0x0750..=0x077F | 0xFB50..=0xFDFF | 0xFE70..=0xFEFE
        )
    })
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

/// The styles of one text box, as the layout function reads them.
pub(super) struct Styles<'a> {
    pub(super) source: String,
    /// What each style sets; nothing for a picture's.
    keys: Vec<Option<StyleKey>>,
    ctx: &'a mut GenCtx,
}

type StyleKey = (
    TextStyle,
    Option<crate::ir::LinkTarget>,
    Script,
    font_subst::TextScript,
    bool,
);

/// The height of a bullet's picture in its font size, whatever the font.
const MARKER_PICTURE_EM: f64 = 0.7;

impl<'a> Styles<'a> {
    pub(super) fn new(ctx: &'a mut GenCtx) -> Self {
        Self {
            source: String::new(),
            keys: Vec::new(),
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
            "(i: it => {{ let g = image(\"{path}\", height: {}pt); box(width: measure(g).width, height: 0pt, place(bottom + left, g)) }}, o: it => it, z: {}, a: 0, d: 0, t: 0, k: false, u: false, r: 0, b: 0, x: 0, c: false, w: 1),",
            number(size * MARKER_PICTURE_EM),
            number(size),
        );
        self.keys.push(None);
        self.keys.len() - 1
    }

    /// The style that sets `text`, a part of `run`.
    fn index(&mut self, run: &Run, text: &str, upright: UprightCharacters) -> usize {
        let script = text.chars().next().map_or(Script::Latin, script);
        let key = (
            TextStyle {
                line_language: None,
                ..run.style.clone()
            },
            run.href.clone(),
            script,
            font_subst::text_script(text),
            is_joined(text),
        );
        if let Some(index) = self
            .keys
            .iter()
            .position(|seen| seen.as_ref() == Some(&key))
        {
            return index;
        }
        self.keys.push(Some(key));

        let size = font_size(&run.style);
        let mut style = run.style.clone();
        style.font_family = style
            .font_family
            .map(|family| pptx_fonts::printed_family(&family).to_string());
        // Letter spacing keeps to the grid of the advances.
        let spacing = (run.style.letter_spacing.unwrap_or(0.0) * 8.0).round() / 8.0;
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
        let (ascent, descent) = line_shares(&family);
        let slant = needs_slant(&style, text);
        // PowerPoint kerns only the text a `kern` threshold asks for.
        style.pair_kerning.get_or_insert(PairKerning::Never);
        if slant {
            style.italic = None;
        }
        let mut params = String::new();
        write_text_params_for_text(&mut params, &style, text);
        params.push_str(outline.as_deref().unwrap_or_default());
        let wrappers = collect_formatting_wrappers(run);
        // Text without a fill takes its room and prints nothing.
        let hide = if style.color_alpha.is_some_and(|alpha| alpha <= 0.0) {
            "hide"
        } else {
            ""
        };
        let mut size = size;
        let (mut ascent, mut descent) = (ascent * size, descent * size);
        let cell = match upright {
            UprightCharacters::All => {
                let cell = Cell::stacked(&family, size);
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
        let is_upright = cell.is_some();
        let cell = cell.unwrap_or_default();
        let _ = writeln!(
            self.source,
            "(i: it => {hide}(text({params}{}it)), o: it => [{}#it{}], z: {z}, a: {}, d: {}, t: {}, k: {slant}, u: {is_upright}, r: {}, b: {}, x: {}, c: {}, w: {advance}),",
            if params.is_empty() { "" } else { ", " },
            wrappers.concat(),
            "]".repeat(wrappers.len()),
            number(ascent),
            number(descent),
            number(spacing),
            number(cell.height),
            number(cell.baseline),
            number(cell.above),
            is_joined(text),
            z = number(size),
        );
        self.keys.len() - 1
    }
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
        let (ascent, descent) =
            crate::render::pdf::font_windows_metrics_em(family).unwrap_or((0.95, 0.25));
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
    style.italic == Some(true)
        && font_subst::needs_synthetic_oblique(
            style.font_family.as_deref(),
            style.east_asian_font_family.as_deref(),
            sample,
            font_subst::text_script(sample),
        )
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

/// A font's ascent and descent in the 1.2em line, in em.
fn line_shares(family: &str) -> (f64, f64) {
    // Its Windows release has other metrics than the one Office for Mac brings.
    if family.trim().eq_ignore_ascii_case("Lucida Sans Unicode") {
        return (0.8135, 0.3865);
    }
    crate::render::pdf::powerpoint_line_box_em_for_families(&[family])
        .filter(|(ascent, descent)| ascent.is_finite() && descent.is_finite())
        .unwrap_or((0.95, 0.25))
}

/// The items of one paragraph: `(kind, style, text, link, splits)`, where a
/// link of 1 joins a word to the item before, of 2 prints a hyphen if the line
/// breaks between them and of 3 joins it past the end of the line if need be;
/// a word that splits fills the line it does not fit. Kind 0 is a word, 1 spaces, 2 a tab, 3 a line break and 4
/// the marker.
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
            "({kind}, {style}, \"{}\", {link}, {splits}),",
            escape_typst_string(text),
        );
        self.hyphenated = false;
    }

    fn run(&mut self, run: &Run) {
        if run.style.small_caps == Some(true) && run.style.all_caps != Some(true) {
            self.small_caps(run);
        } else if run.style.all_caps == Some(true) {
            let mut upper = run.clone();
            upper.text = run.text.to_uppercase();
            self.plain(&upper);
        } else {
            self.plain(run);
        }
    }

    fn small_caps(&mut self, run: &Run) {
        let mut start = 0;
        let is_small = |character: char| character.is_lowercase();
        while let Some(first) = run.text[start..].chars().next() {
            let end = run.text[start..]
                .find(|character| is_small(character) != is_small(first))
                .map_or(run.text.len(), |offset| start + offset);
            let mut part = run.clone();
            part.style.small_caps = None;
            part.text = run.text[start..end].to_uppercase();
            if is_small(first) {
                part.style.font_size = Some(font_size(&run.style) * SMALL_CAPS_SCALE);
            }
            self.plain(&part);
            start = end;
        }
    }

    fn plain(&mut self, run: &Run) {
        let mut word_start: Option<usize> = None;
        let mut characters = run.text.char_indices().peekable();
        while let Some((offset, character)) = characters.next() {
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
                    if break_after || self.upright == UprightCharacters::All {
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
                    }
                    let text = &run.text[offset..end];
                    let style = self.styles.index(run, text, self.upright);
                    self.item(1, style, text, Join::Free, false);
                    self.breaks.gap();
                    self.breakable = true;
                }
                2 | 3 => {
                    let style = self.styles.index(run, "", self.upright);
                    self.item(kind, style, "", Join::Free, false);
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

/// A bullet of a symbol font, whose characters are codes and not letters: the
/// private use code of its glyph where the font is there to draw it, else the
/// Unicode character that looks like it.
fn printable_marker(text: &str, style: &TextStyle) -> (String, TextStyle) {
    let family = style.font_family.as_deref().unwrap_or_default();
    let mut characters = text.chars();
    if let (Some(character), None) = (characters.next(), characters.next())
        && is_symbol_family(family)
    {
        let code = character as u32 & 0xFF;
        if let Some(glyph) = char::from_u32(0xF000 + code) {
            let glyph = glyph.to_string();
            if font_subst::is_primary_font_available(family)
                && crate::render::pdf::glyph_advances_em(family, false, &glyph).is_some()
            {
                return (glyph, style.clone());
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

/// The bullets PowerPoint's own list gallery takes from Wingdings.
fn wingdings_look_alike(family: &str, code: u32) -> Option<&'static str> {
    if !family.trim().eq_ignore_ascii_case("Wingdings") {
        return None;
    }
    Some(match code {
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
    items: &str,
    upright: UprightCharacters,
) {
    let mut mark_size = extra.mark_font_size_pt.clamp(0.1, MAX_FONT_SIZE_PT);
    let (mut mark_ascent, mut mark_descent) = extra
        .mark_font_family
        .as_deref()
        .map_or((0.0, 0.0), |family| {
            line_shares(pptx_fonts::printed_family(family))
        });
    if upright == UprightCharacters::All {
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
            TabAlignment::Right | TabAlignment::Decimal => 2,
        };
        let _ = write!(tabs, "({}, {kind}),", number(stop.position));
    }
    let _ = writeln!(
        out,
        "(al: {alignment}, rtl: {}, ml: {}, ind: {}, mr: {}, bef: {}, aft: {}, sp: ({spacing_kind}, {}), \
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
/// added to `styles`. `None` when it cannot lay the text out.
pub(super) fn paragraphs_source(
    text_box: &TextBoxData,
    body: &PowerPointTextBody,
    styles: &mut Styles<'_>,
) -> Option<String> {
    let paragraphs = paragraphs(&text_box.content)?;
    if paragraphs.len() != body.paragraphs.len()
        || paragraphs.iter().any(|paragraph| {
            paragraph.runs.iter().any(|run| {
                run.footnote.is_some()
                    || run.inline_box.is_some()
                    || needs_complex_layout(&run.text)
            })
        })
    {
        return None;
    }

    let mut source = String::new();
    for (paragraph, extra) in paragraphs.iter().zip(&body.paragraphs) {
        let blank = is_pptx_blank_list_item(paragraph);
        let mut items = String::new();
        let mut writer = Items {
            out: &mut items,
            styles: &mut *styles,
            upright: body.upright,
            breakable: true,
            breaks: LineBreaks::new(paragraph.style.line_break_rules),
            following: None,
            hyphenated: false,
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
            writer.item(4, style, &run.text, Join::Free, false);
        }
        if !blank {
            let mut runs = paragraph
                .runs
                .iter()
                .filter(|run| run.text != PPTX_BLANK_LIST_ITEM_SENTINEL)
                .peekable();
            while let Some(run) = runs.next() {
                writer.following = runs.peek().and_then(|run| run.text.chars().next());
                writer.run(run);
            }
        }
        write_paragraph(&mut source, &paragraph.style, extra, &items, body.upright);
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

/// Write the text of a slide's text box, laid out as PowerPoint does, placed
/// relative to the box's top left corner. Returns whether it did: a text it
/// cannot lay out is left to the caller.
pub(super) fn write_text_body(
    out: &mut String,
    text_box: &TextBoxData,
    body: &PowerPointTextBody,
    width: f64,
    height: f64,
    ctx: &mut GenCtx,
) -> bool {
    let mut styles = Styles::new(ctx);
    let Some(source) = paragraphs_source(text_box, body, &mut styles) else {
        return false;
    };

    // PowerPoint seats text on the middle of insets wider or higher than the
    // box they leave no room in.
    let padding = &text_box.padding;
    let (x, inner_width) = seat(padding.left, width - padding.left - padding.right);
    let (y, inner_height) = seat(padding.top, height - padding.top - padding.bottom);
    let columns = body.columns.max(1);
    let gap = length(body.column_gap_pt).max(0.0);
    let column_width = ((inner_width - gap * f64::from(columns - 1)) / f64::from(columns)).max(0.0);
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
