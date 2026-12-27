//! The text styles of a worksheet shape: its `a:lstStyle`, its paragraphs'
//! `a:pPr`, and the marks of its bulleted and numbered paragraphs, read with
//! the slide text parser's own rules.

use std::collections::{BTreeMap, HashMap};

use quick_xml::Reader;
use quick_xml::events::BytesStart;

use super::*;
use crate::parser::drawingml::ThemeFontScheme;

/// The widest margin or indent the schema allows, in points.
const MAX_INDENT_PT: f64 = 4032.0;
/// The largest number the schema lets a list start at.
const MAX_LIST_START: u32 = 32_767;
/// The deepest level a paragraph can stand at.
const MAX_LEVEL: u32 = 8;
/// The last number letters count to, thirty of a kind; the count then starts
/// over, so that no mark grows with its list.
const MAX_LETTER_NUMBER: u32 = 780;
/// A line of text over its size, for spacing stated as a share of it.
const LINE_EM: f64 = 1.2;

/// The styles in force while a worksheet shape's text is read.
pub(in crate::parser) struct SheetTextStyles {
    theme: ThemeData,
    fonts: ThemeFontScheme,
    color_map: ColorMapData,
    list: PptxTextBodyStyleDefaults,
    paragraph: SheetParagraphStyles,
    /// Each open level's numbering and the last number it printed.
    numbers: BTreeMap<u32, (PptxAutoNumbering, u32)>,
    /// What the last paragraph asks for below it; `None` before the first.
    space_after: Option<f64>,
}

#[derive(Default)]
struct SheetParagraphStyles {
    level: u32,
    style: ParagraphStyle,
    run: TextStyle,
    bullet: PptxBulletDefinition,
}

impl SheetTextStyles {
    pub(in crate::parser) fn new(
        colors: &HashMap<String, Color>,
        fonts: &ThemeFontScheme,
        aliases: &HashMap<String, String>,
    ) -> Self {
        SheetTextStyles {
            // Without theme faces their references stay as they are written,
            // so that one can be told from a face stated outright.
            theme: ThemeData {
                colors: colors.clone(),
                ..ThemeData::default()
            },
            fonts: fonts.clone(),
            color_map: ColorMapData {
                aliases: aliases.clone(),
            },
            list: PptxTextBodyStyleDefaults::default(),
            paragraph: SheetParagraphStyles::default(),
            numbers: BTreeMap::new(),
            space_after: None,
        }
    }

    /// Start another shape's text.
    pub(in crate::parser) fn clear(&mut self) {
        self.list = PptxTextBodyStyleDefaults::default();
        self.numbers.clear();
        self.space_after = None;
        self.start_paragraph();
    }

    /// Read the `a:lstStyle` just opened, up to its end.
    pub(in crate::parser) fn read_list_style(&mut self, reader: &mut Reader<&[u8]>) {
        self.list = parse_pptx_list_style(reader, &self.theme, &self.color_map);
    }

    pub(in crate::parser) fn start_paragraph(&mut self) {
        self.paragraph = self.paragraph_at(0, None);
    }

    /// Read an `a:pPr`, and its children up to its end when it is `open`.
    pub(in crate::parser) fn read_paragraph_properties(
        &mut self,
        element: &BytesStart<'_>,
        reader: &mut Reader<&[u8]>,
        open: bool,
    ) {
        let children: String = if open {
            reader
                .read_text(element.name())
                .ok()
                .and_then(|text| text.decode().ok().map(|text| text.into_owned()))
                .unwrap_or_default()
        } else {
            String::new()
        };
        // A paragraph's properties are a list level's, under another name.
        let attributes = String::from_utf8_lossy(element.attributes_raw()).into_owned();
        let level: String = format!("<lvl1pPr {attributes}>{children}</lvl1pPr></lstStyle>");
        let own: PptxTextBodyStyleDefaults =
            parse_pptx_list_style(&mut Reader::from_str(&level), &self.theme, &self.color_map);
        let level: u32 = extract_paragraph_level(element).min(MAX_LEVEL);
        self.paragraph = self.paragraph_at(level, own.levels.get(&0));
    }

    fn paragraph_at(&self, level: u32, own: Option<&PptxTextLevelStyle>) -> SheetParagraphStyles {
        let mut paragraph = SheetParagraphStyles {
            level,
            style: self.list.paragraph_style_for_level(level),
            run: self.list.run_style_for_level(level),
            bullet: self.list.bullet_for_level(level),
        };
        if let Some(own) = own {
            paragraph.style.merge_from(&own.paragraph);
            paragraph.run.merge_from(&own.run);
            merge_pptx_bullet_definition(&mut paragraph.bullet, &own.bullet);
        }
        let run: &mut TextStyle = &mut paragraph.run;
        run.script_fonts = None;
        run.font_family =
            (run.font_family.take()).and_then(|face| self.fonts.resolve_typeface(&face));
        paragraph
    }

    /// What a run of the open paragraph takes where it states nothing;
    /// `color` is the shape's own text colour.
    pub(in crate::parser) fn run_style(&self, color: Option<Color>) -> TextStyle {
        let mut style: TextStyle = self.paragraph.run.clone();
        style.color = style.color.or(color);
        style
    }

    /// Give a finished paragraph its style and its bullet or number.
    pub(in crate::parser) fn finish_paragraph(&mut self, paragraph: &mut Paragraph) {
        let runs: &[Run] = &paragraph.runs;
        let size_pt: f64 = runs
            .iter()
            .filter_map(|run| run.style.font_size)
            .fold(f64::NAN, f64::max);
        let gap = |stated: Option<f64>, share: Option<f64>| -> f64 {
            let size_pt: f64 = if size_pt.is_finite() {
                size_pt
            } else {
                crate::defaults::TYPST_DEFAULT_FONT_SIZE_PT
            };
            stated
                .or(share.map(|share| share * size_pt * LINE_EM))
                .filter(|gap| gap.is_finite())
                .map_or(0.0, |gap| gap.clamp(0.0, MAX_INDENT_PT))
        };
        let mut style: ParagraphStyle = self.paragraph.style.clone();
        // Both paragraphs' gaps stand between them, and none before the first.
        let above: f64 = self.space_after.map_or(0.0, |after| {
            after + gap(style.space_before, style.space_before_percent)
        });
        self.space_after = Some(gap(style.space_after, style.space_after_percent));
        style.space_before = Some(above);
        style.space_after = Some(0.0);
        style.space_before_percent = None;
        style.space_after_percent = None;
        style.alignment = style.alignment.filter(|side| *side != Alignment::Left);
        let left: f64 = style.indent_left.unwrap_or(0.0).clamp(0.0, MAX_INDENT_PT);
        style.indent_left = Some(left).filter(|left| *left > 0.0);
        style.indent_first_line = style
            .indent_first_line
            .map(|indent| indent.clamp(-left, MAX_INDENT_PT))
            .filter(|indent| *indent != 0.0);

        if let Some(mark) = self.mark(runs) {
            style.has_inline_list_number = true;
            paragraph.runs.insert(0, mark);
        }
        style.paragraph_mark_text_style = paragraph.style.paragraph_mark_text_style.take();
        if paragraph.runs.is_empty() && style.paragraph_mark_text_style.is_none() {
            let mut mark: TextStyle = self.paragraph.run.clone();
            mark.font_family = mark.font_family.or_else(|| self.fonts.minor_latin.clone());
            style.paragraph_mark_text_style = Some(Box::new(mark));
        }
        paragraph.style = style;
    }

    /// The open paragraph's bullet or number, counting it.
    fn mark(&mut self, runs: &[Run]) -> Option<Run> {
        let SheetParagraphStyles {
            level, run, bullet, ..
        } = &self.paragraph;
        // An empty paragraph has no mark, and does not end its list.
        let first: &Run = runs.iter().find(|run| !run.text.is_empty())?;
        let text: String = match bullet.kind.as_ref() {
            Some(PptxBulletKind::Character(character)) => character.clone(),
            Some(PptxBulletKind::Picture(_)) => "\u{2022}".to_string(),
            Some(PptxBulletKind::AutoNumber(numbering)) => {
                let number: u32 = match self.numbers.get(level) {
                    Some((last, number)) if last == numbering => number.saturating_add(1),
                    _ => numbering.start_at.unwrap_or(1).min(MAX_LIST_START),
                };
                let text: String = numbered(numbering, number);
                self.numbers.retain(|open, _| open < level);
                self.numbers.insert(*level, (numbering.clone(), number));
                text
            }
            Some(PptxBulletKind::None) | None => {
                self.numbers.retain(|open, _| open < level);
                return None;
            }
        };
        let mut style: TextStyle =
            resolve_pptx_marker_style(bullet, runs, Some(&first.style), run, run)
                .unwrap_or_default();
        // A theme face stated for the mark leaves it in the text's own.
        if style
            .font_family
            .as_deref()
            .is_some_and(|face| face.starts_with('+'))
        {
            style.font_family = first.style.font_family.clone();
        }
        Some(Run {
            text,
            style,
            href: None,
            footnote: None,
            inline_box: None,
        })
    }
}

fn numbered(numbering: &PptxAutoNumbering, number: u32) -> String {
    let Some(pattern) = &numbering.numbering_pattern else {
        return format!("{number}.");
    };
    let mut text = String::new();
    for (literal, symbol) in &pattern.pieces {
        text.push_str(literal);
        text.push_str(&match symbol {
            // Windows Excel counts z, aa, bb, as Word does.
            'a' | 'A' => crate::numbering::format_word_alphabetic_counter(
                number.saturating_sub(1) % MAX_LETTER_NUMBER + 1,
                *symbol == 'A',
            ),
            'i' | 'I' => crate::numbering::format_roman_counter(number, *symbol == 'I'),
            _ => number.to_string(),
        });
    }
    text + &pattern.suffix
}
