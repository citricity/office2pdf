//! The text of a diagram shape: which paragraphs it shows, how tall they are
//! at a given size, and their markup.

use std::fmt::Write as _;

use super::dom::Element;
use super::model::DataModel;
use super::tree::Node;
use crate::render::pdf::text_advance_em;
use crate::render::typst_gen::natural_line_shares;

/// Diagram paragraphs are set at 90% line spacing, whatever the theme.
const LINE_SPACING: f64 = 0.9;
/// Space after a paragraph, as a share of its size: labels, then bullets.
const LABEL_SPACE_AFTER: f64 = 0.35;
const BULLET_SPACE_AFTER: f64 = 0.15;
const EMU_PER_POINT: f64 = 12_700.0;
/// The step bullets are indented by, a sixteenth of an inch.
const BULLET_STEP_EMU: u32 = 57_150;
const MAX_CHARACTERS: usize = 20_000;

#[derive(Debug)]
struct Run {
    text: String,
    bold: bool,
    family: String,
    /// A size the user set on this very run.
    size: Option<f64>,
}

#[derive(Debug)]
struct Paragraph {
    /// 0 for the shape's label, 1 and up for bullets under it.
    level: usize,
    runs: Vec<Run>,
    markup: Vec<Markup>,
    alignment: Option<String>,
}

#[derive(Debug)]
enum Markup {
    Run {
        properties: String,
        children: String,
        text: String,
        size: Option<f64>,
    },
    Break,
}

#[derive(Debug)]
pub(super) struct TextBlock {
    paragraphs: Vec<Paragraph>,
    /// The first level set as a bullet; labels above it are centred.
    bullet_level: usize,
    /// Prompt text sizes the shape but does not print.
    pub(super) is_prompt: bool,
    pub(super) has_children: bool,
    /// Whether the text is longer than one shape is given here.
    pub(super) is_cut: bool,
}

/// The fonts text falls back to and the source its markup is copied from.
pub(super) struct TextSource<'s> {
    pub(super) data_xml: &'s str,
    pub(super) minor_font: &'s str,
    pub(super) major_font: &'s str,
}

fn flag(element: Option<&Element>, name: &str) -> Option<bool> {
    element?
        .attr(name)
        .map(|value| value == "1" || value == "true")
}

fn escape(value: &str) -> String {
    quick_xml::escape::escape(value).into_owned()
}

impl TextBlock {
    pub(super) fn build(
        node: &Node<'_>,
        model: &DataModel<'_>,
        source: &TextSource<'_>,
    ) -> Option<Self> {
        if !node.is_text() || node.text.is_empty() {
            return None;
        }
        let top = node
            .text
            .iter()
            .map(|point| model.points[*point].depth)
            .min()?;
        let bullet_level = node
            .algorithm
            .number("stBulletLvl")
            .map_or(2, |level| level.clamp(0.0, 9.0) as usize);
        let mut paragraphs: Vec<Paragraph> = Vec::new();
        let mut prompts: Vec<Paragraph> = Vec::new();
        // Points without text take a line of their own once others have some.
        let mut blanks: Vec<(usize, Paragraph)> = Vec::new();
        let mut has_children = false;
        let mut budget = MAX_CHARACTERS;
        let mut is_cut = false;
        for index in &node.text {
            let point = &model.points[*index];
            let level = point.depth - top;
            has_children |= level > 0;
            let prompt = flag(point.properties, "phldr").unwrap_or(false);
            // A size set by hand survives only when the point says so.
            let keeps_size = flag(point.properties, "custT").unwrap_or(false)
                || node
                    .saved
                    .and_then(|saved| flag(model.points[saved].properties, "custT"))
                    .unwrap_or(false);
            let mut own: Vec<Paragraph> = Vec::new();
            for element in point.text.iter().flat_map(|text| text.children_named("p")) {
                let paragraph = parse_paragraph(element, level, keeps_size, source);
                let length: usize = paragraph.runs.iter().map(|run| run.text.len()).sum();
                budget = budget.saturating_sub(length);
                if budget == 0 {
                    is_cut = true;
                    break;
                }
                own.push(paragraph);
            }
            if own.iter().all(|paragraph| paragraph.runs.is_empty()) {
                if prompt || point.property("phldrT").is_some() && prompt {
                    prompts.push(Paragraph {
                        level,
                        runs: vec![Run {
                            text: point.property("phldrT").unwrap_or("[Text]").to_string(),
                            bold: false,
                            family: source.minor_font.to_string(),
                            size: None,
                        }],
                        markup: Vec::new(),
                        alignment: None,
                    });
                }
                blanks.extend(own.into_iter().map(|blank| (paragraphs.len(), blank)));
                continue;
            }
            paragraphs.extend(own);
        }
        let is_prompt = paragraphs.is_empty();
        for (place, blank) in blanks.into_iter().rev().filter(|_| !is_prompt) {
            paragraphs.insert(place, blank);
        }
        let paragraphs = if is_prompt { prompts } else { paragraphs };
        (!paragraphs.is_empty()).then_some(Self {
            paragraphs,
            bullet_level,
            is_prompt,
            has_children,
            is_cut,
        })
    }

    fn is_bullet(&self, paragraph: &Paragraph) -> bool {
        self.bullet_level > 0 && paragraph.level + 1 >= self.bullet_level
    }

    fn size(paragraph: &Paragraph, primary: f64, secondary: f64) -> f64 {
        if paragraph.level == 0 {
            primary
        } else {
            secondary
        }
    }

    /// The size the user set the first level to, if they did.
    pub(super) fn fixed_size(&self) -> Option<f64> {
        self.largest(|paragraph| paragraph.level == self.first_level())
    }

    pub(super) fn fixed_secondary_size(&self) -> Option<f64> {
        self.largest(|paragraph| paragraph.level > 0)
    }

    fn first_level(&self) -> usize {
        self.paragraphs
            .iter()
            .map(|paragraph| paragraph.level)
            .min()
            .unwrap_or(0)
    }

    fn largest(&self, chosen: impl Fn(&Paragraph) -> bool) -> Option<f64> {
        self.paragraphs
            .iter()
            .filter(|paragraph| chosen(paragraph))
            .flat_map(|paragraph| &paragraph.runs)
            .filter_map(|run| run.size)
            .reduce(f64::max)
    }

    pub(super) fn starts_with_bullet(&self) -> bool {
        self.paragraphs
            .first()
            .is_some_and(|paragraph| self.is_bullet(paragraph))
    }

    /// Height in points of the text wrapped to `width`, or `None` when one of
    /// its words is wider than that; `is_growing` where a shape takes its own
    /// height from it.
    pub(super) fn height(
        &self,
        width: f64,
        primary: f64,
        secondary: f64,
        is_growing: bool,
    ) -> Option<f64> {
        self.stacked(primary, secondary, is_growing, |paragraph, indent, size| {
            paragraph.height(width - indent, size, is_growing)
        })
    }

    /// The heights of the paragraphs, as `height_of` gives them for an indent
    /// and a size, with the space between them.
    fn stacked(
        &self,
        primary: f64,
        secondary: f64,
        is_growing: bool,
        height_of: impl Fn(&Paragraph, f64, f64) -> Option<f64>,
    ) -> Option<f64> {
        let mut total = 0.0;
        for (index, paragraph) in self.paragraphs.iter().enumerate() {
            let size = Self::size(paragraph, primary, secondary);
            let bullet = self.is_bullet(paragraph);
            let indent = if bullet {
                bullet_margin(paragraph.level, size) / EMU_PER_POINT
            } else {
                0.0
            };
            total += height_of(paragraph, indent, size)?;
            if index + 1 < self.paragraphs.len() {
                total += size
                    * line_height(paragraph.family(), is_growing)
                    * if bullet {
                        BULLET_SPACE_AFTER
                    } else {
                        LABEL_SPACE_AFTER
                    };
            }
        }
        Some(total)
    }

    /// Height in points of the text as it prints, and whether any word is
    /// broken in pieces for want of width.
    pub(super) fn printed_height(&self, width: f64, primary: f64, secondary: f64) -> (f64, bool) {
        if let Some(height) = self.height(width, primary, secondary, false) {
            return (height, false);
        }
        // Broken words fill their lines, more or less.
        let total = self.stacked(primary, secondary, false, |paragraph, indent, size| {
            let room = width - indent;
            (paragraph.height(room, size, false))
                .or_else(|| Some(paragraph.broken_height(room, size)))
        });
        (total.unwrap_or_default(), true)
    }

    /// The paragraphs as DrawingML.
    pub(super) fn markup(
        &self,
        primary: f64,
        secondary: f64,
        label_alignment: &str,
        bullet_alignment: &str,
        fill: Option<&str>,
    ) -> String {
        let mut out = String::new();
        for paragraph in &self.paragraphs {
            let size = Self::size(paragraph, primary, secondary);
            let bullet = self.is_bullet(paragraph);
            let level = paragraph.level.min(8);
            let alignment = paragraph.alignment.as_deref().unwrap_or(if bullet {
                bullet_alignment
            } else {
                label_alignment
            });
            let (indent, after) = if bullet {
                (
                    format!(
                        " marL=\"{}\" indent=\"-{}\"",
                        bullet_margin(paragraph.level, size),
                        bullet_step(size)
                    ),
                    BULLET_SPACE_AFTER,
                )
            } else {
                (" marL=\"0\" indent=\"0\"".to_string(), LABEL_SPACE_AFTER)
            };
            let _ = write!(
                out,
                "<a:p><a:pPr lvl=\"{level}\" algn=\"{}\"{indent}>\
                 <a:lnSpc><a:spcPct val=\"90000\"/></a:lnSpc>\
                 <a:spcBef><a:spcPct val=\"0\"/></a:spcBef>\
                 <a:spcAft><a:spcPct val=\"{}\"/></a:spcAft>{}</a:pPr>",
                escape(alignment),
                (after * 100_000.0) as i64,
                if bullet {
                    "<a:buChar char=\"\u{2022}\"/>"
                } else {
                    "<a:buNone/>"
                },
            );
            for piece in &paragraph.markup {
                match piece {
                    Markup::Break => {
                        let _ = write!(
                            out,
                            "<a:br><a:rPr sz=\"{}\"/></a:br>",
                            (size * 100.0) as i64
                        );
                    }
                    Markup::Run {
                        properties,
                        children,
                        text,
                        size: own,
                    } => {
                        let has_fill = children.contains("Fill");
                        let _ = write!(
                            out,
                            "<a:r><a:rPr sz=\"{}\"{properties}>{}{children}</a:rPr><a:t>{}</a:t></a:r>",
                            (own.unwrap_or(size) * 100.0) as i64,
                            if has_fill { "" } else { fill.unwrap_or("") },
                            escape(text),
                        );
                    }
                }
            }
            let _ = write!(
                out,
                "<a:endParaRPr sz=\"{}\"/></a:p>",
                (size * 100.0) as i64
            );
        }
        out
    }
}

/// In a diagram a line is as high as its font is. Where a shape grows with its
/// text, one of Aptos is given more than the font states.
fn line_height(family: &str, is_growing: bool) -> f64 {
    if is_growing && family.eq_ignore_ascii_case("Aptos") {
        return 1.2735;
    }
    let (ascent, descent) = natural_line_shares(family);
    ascent + descent
}

/// Bullets step in by whole sixteenths of an inch, more for larger text.
fn bullet_step(size: f64) -> u32 {
    BULLET_STEP_EMU
        * match size as u32 {
            0..=10 => 1,
            11..=15 => 2,
            16..=19 => 3,
            20..=26 => 4,
            _ => 5,
        }
}

fn bullet_margin(level: usize, size: f64) -> f64 {
    f64::from(bullet_step(size)) * level.clamp(1, 8) as f64
}

impl Paragraph {
    fn family(&self) -> &str {
        self.runs.first().map_or("", |run| run.family.as_str())
    }

    /// The height of the paragraph as one string cut into lines.
    fn broken_height(&self, width: f64, size: f64) -> f64 {
        let (length, largest) = self.runs.iter().fold((0.0, size), |(length, most), run| {
            let size = run.size.unwrap_or(size);
            let advance = text_advance_em(&run.family, run.bold, &run.text)
                .unwrap_or(run.text.chars().count() as f64 * 0.5);
            (length + advance * size, f64::max(most, size))
        });
        let lines = (length / width.max(0.1)).ceil().max(1.0);
        lines * line_height(self.family(), false) * largest * LINE_SPACING
    }

    fn height(&self, width: f64, size: f64, is_growing: bool) -> Option<f64> {
        let largest = self
            .runs
            .iter()
            .filter_map(|run| run.size)
            .fold(None, |most: Option<f64>, size| {
                Some(most.map_or(size, |most| most.max(size)))
            })
            .unwrap_or(size);
        let line = line_height(self.family(), is_growing) * largest * LINE_SPACING;
        let mut lines = 1.0;
        let mut cursor = 0.0;
        // Width of the blanks since the last word: dropped at a line's end.
        let mut pending = 0.0;
        let mut word = 0.0;
        for run in &self.runs {
            let size = run.size.unwrap_or(size);
            for piece in split_words(&run.text) {
                if piece == "\n" {
                    place_word(&mut cursor, &mut pending, &mut word, &mut lines, width)?;
                    lines += 1.0;
                    cursor = 0.0;
                    pending = 0.0;
                    continue;
                }
                let advance = text_advance_em(&run.family, run.bold, piece)
                    .unwrap_or(piece.chars().count() as f64 * 0.5)
                    * size;
                if piece.trim().is_empty() {
                    place_word(&mut cursor, &mut pending, &mut word, &mut lines, width)?;
                    pending += advance;
                } else {
                    word += advance;
                    if piece.ends_with('-') {
                        place_word(&mut cursor, &mut pending, &mut word, &mut lines, width)?;
                    }
                }
            }
        }
        place_word(&mut cursor, &mut pending, &mut word, &mut lines, width)?;
        Some(lines * line)
    }
}

fn place_word(
    cursor: &mut f64,
    pending: &mut f64,
    word: &mut f64,
    lines: &mut f64,
    width: f64,
) -> Option<()> {
    if *word <= 0.0 {
        return Some(());
    }
    if *word > width {
        return None;
    }
    if *cursor > 0.0 && *cursor + *pending + *word > width {
        *lines += 1.0;
        *cursor = *word;
    } else {
        *cursor += *pending + *word;
    }
    *pending = 0.0;
    *word = 0.0;
    Some(())
}

/// Words, the blanks between them, and line breaks, in order.
fn split_words(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let end = if first == '\n' {
            1
        } else if first == ' ' || first == '\t' {
            rest.find(|c: char| c != ' ' && c != '\t')
                .unwrap_or(rest.len())
        } else if is_ideograph(first) {
            first.len_utf8()
        } else {
            rest.char_indices()
                .skip(1)
                .find(|(_, c)| matches!(c, ' ' | '\t' | '\n') || is_ideograph(*c))
                .map_or(rest.len(), |(at, _)| at)
                .min(
                    rest.char_indices()
                        .skip(1)
                        .find(|(_, c)| *c == '-')
                        .map_or(rest.len(), |(at, _)| at + 1),
                )
        };
        let (piece, after) = rest.split_at(end);
        rest = after;
        Some(piece)
    })
}

/// Scripts that break between any two characters.
fn is_ideograph(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

fn parse_paragraph(
    element: &Element,
    level: usize,
    keeps_size: bool,
    source: &TextSource<'_>,
) -> Paragraph {
    let mut runs = Vec::new();
    let mut markup = Vec::new();
    for child in &element.children {
        match child.name.as_str() {
            "br" => {
                runs.push(Run {
                    text: "\n".to_string(),
                    bold: false,
                    family: source.minor_font.to_string(),
                    size: None,
                });
                markup.push(Markup::Break);
            }
            "r" | "fld" => {
                let properties = child.child("rPr");
                let Some(text) = child.child("t") else {
                    continue;
                };
                let text = text_content(text, source.data_xml);
                if text.is_empty() {
                    continue;
                }
                let size = properties
                    .filter(|_| keeps_size)
                    .and_then(|element| element.attr("sz"))
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| (100.0..=400_000.0).contains(value))
                    .map(|value| value / 100.0);
                let family = properties
                    .and_then(|element| element.child("latin"))
                    .and_then(|latin| latin.attr("typeface"))
                    .map_or(source.minor_font, |name| match name {
                        "+mn-lt" => source.minor_font,
                        "+mj-lt" => source.major_font,
                        name => name,
                    });
                let mut attributes = String::new();
                for name in ["lang", "b", "i", "u", "strike", "cap", "baseline", "spc"] {
                    if let Some(value) = properties.and_then(|element| element.attr(name)) {
                        let _ = write!(attributes, " {name}=\"{}\"", escape(value));
                    }
                }
                let children: String = properties
                    .iter()
                    .flat_map(|element| &element.children)
                    .filter(|element| !element.name.starts_with("hlink"))
                    .map(|element| element.raw(source.data_xml))
                    .collect();
                runs.push(Run {
                    text: text.clone(),
                    bold: flag(properties, "b").unwrap_or(false),
                    family: family.to_string(),
                    size,
                });
                markup.push(Markup::Run {
                    properties: attributes,
                    children,
                    text,
                    size,
                });
            }
            _ => {}
        }
    }
    Paragraph {
        level,
        runs,
        markup,
        alignment: element
            .child("pPr")
            .and_then(|properties| properties.attr("algn"))
            .map(str::to_string),
    }
}

/// The characters of a text element, which the tree itself does not keep.
pub(super) fn text_content(element: &Element, source: &str) -> String {
    let raw = element.raw(source);
    let Some(start) = raw.find('>') else {
        return String::new();
    };
    let Some(end) = raw.rfind("</") else {
        return String::new();
    };
    let inner = raw.get(start + 1..end).unwrap_or("");
    quick_xml::escape::unescape(inner)
        .map(|text| text.into_owned())
        .unwrap_or_else(|_| inner.to_string())
}

#[cfg(test)]
mod tests {
    use super::{Paragraph, Run, TextBlock, bullet_step};

    /// The indent of a bullet grows by a step at 11, 16, 20 and 27 points.
    #[test]
    fn a_bullets_indent_grows_in_steps() {
        let steps = |size: f64| bullet_step(size) / bullet_step(8.0);
        assert_eq!(
            [10.0, 11.0, 15.0, 16.0, 20.0, 27.0].map(steps),
            [1, 2, 2, 3, 4, 5]
        );
    }

    /// A word too wide for its shape, which is broken, takes nothing from the
    /// space between the paragraphs nor from the indent of the bullets.
    #[test]
    fn text_with_a_broken_word_keeps_its_spaces_and_indents() {
        let block = |texts: &[(usize, &str)]| TextBlock {
            paragraphs: (texts.iter())
                .map(|(level, text)| Paragraph {
                    level: *level,
                    runs: vec![Run {
                        text: text.to_string(),
                        bold: false,
                        family: "Arial".to_string(),
                        size: None,
                    }],
                    markup: Vec::new(),
                    alignment: None,
                })
                .collect(),
            bullet_level: 1,
            is_prompt: false,
            has_children: true,
            is_cut: false,
        };
        let long = "W".repeat(40);
        let short = [
            (0, "Label"),
            (1, "One"),
            (1, "Two and three and four and five"),
        ];
        let height = |texts: &[(usize, &str)]| block(texts).printed_height(100.0, 20.0, 16.0);
        let (whole, is_broken) = height(&short);
        assert!(!is_broken);
        let (word, is_broken) = height(&[(0, &long)]);
        assert!(is_broken);
        let (both, is_broken) = height(&[&[(0, long.as_str())], &short[..]].concat());
        assert!(is_broken);
        assert!(both > whole + word, "{both} against {whole} and {word}");
    }
}
