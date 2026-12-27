//! What the pictographs of a symbol font read as in PowerPoint's PDFs.
//!
//! The characters of Symbol and Wingdings are private use codes, which no
//! reader can search for or say. PowerPoint draws the font's own glyph and
//! writes the Unicode character that looks like it behind it, for these codes
//! and no others, whether the glyph is a bullet or typed text (measured with a
//! deck of every code in eleven symbol fonts). The glyphs stay as they are.

use typst::foundations::Value;
use typst::introspection::{MetadataElem, Tag};
use typst::layout::{Frame, FrameItem, Point};
use typst::text::TextItem;
use typst_layout::Page;

/// The metadata value codegen puts on a slide, whose symbols read this way.
pub(super) const MARKER: &str = "office2pdf-pptx-symbol-text";

const SYMBOL: &[(char, char)] = &[
    ('\u{F028}', '('),
    ('\u{F029}', ')'),
    ('\u{F02B}', '+'),
    ('\u{F02D}', '\u{2212}'),
    ('\u{F03D}', '='),
    ('\u{F05E}', '\u{22A5}'),
    ('\u{F0AE}', '\u{2192}'),
    ('\u{F0B7}', '\u{2022}'),
    ('\u{F0BE}', '\u{23AF}'),
    ('\u{F0D3}', '\u{00A9}'),
    ('\u{F0E3}', '\u{00A9}'),
];

const WINGDINGS: &[(char, char)] = &[
    ('\u{F04A}', '\u{263A}'),
    ('\u{F06C}', '\u{26AB}'),
    ('\u{F06E}', '\u{25FC}'),
    ('\u{F071}', '\u{2751}'),
    ('\u{F073}', '\u{2B27}'),
    ('\u{F074}', '\u{29EB}'),
    ('\u{F075}', '\u{25C6}'),
    ('\u{F076}', '\u{2756}'),
    ('\u{F0A7}', '\u{25AA}'),
    ('\u{F0D8}', '\u{27A2}'),
    ('\u{F0E0}', '\u{2192}'),
    ('\u{F0E8}', '\u{2794}'),
    ('\u{F0FC}', '\u{2713}'),
];

/// Give the symbols of every marked page the text PowerPoint gives them.
pub(super) fn name_symbols(pages: &mut [Page]) {
    for page in pages.iter_mut().filter(|page| is_marked(&page.frame)) {
        name_in_frame(&mut page.frame);
    }
}

fn is_marked(frame: &Frame) -> bool {
    frame.items().any(|(_, item)| match item {
        FrameItem::Tag(Tag::Start(content, _)) => content.to_packed::<MetadataElem>().is_some_and(
            |element| matches!(&element.value, Value::Str(text) if text.as_str() == MARKER),
        ),
        FrameItem::Group(group) => is_marked(&group.frame),
        _ => false,
    })
}

fn name_in_frame(frame: &mut Frame) -> bool {
    let mut changed = false;
    let items: Vec<(Point, FrameItem)> = frame
        .items()
        .map(|(position, item)| {
            let item = match item {
                FrameItem::Group(group) => {
                    let mut group = group.clone();
                    if name_in_frame(&mut group.frame) {
                        changed = true;
                        FrameItem::Group(group)
                    } else {
                        item.clone()
                    }
                }
                FrameItem::Text(text) => match named(text) {
                    Some(text) => {
                        changed = true;
                        FrameItem::Text(text)
                    }
                    None => item.clone(),
                },
                _ => item.clone(),
            };
            (*position, item)
        })
        .collect();
    if changed {
        frame.clear();
        frame.push_multiple(items);
    }
    changed
}

/// `text` reading as PowerPoint has it, if any of its characters changes.
fn named(text: &TextItem) -> Option<TextItem> {
    let (reading, offsets) = reading(&text.font.info().family, &text.text)?;
    let mut named = text.clone();
    named.text = reading.into();
    for glyph in &mut named.glyphs {
        glyph.range = *offsets.get(usize::from(glyph.range.start))?
            ..*offsets.get(usize::from(glyph.range.end))?;
    }
    Some(named)
}

/// What `text` reads as in `family`, and where each of its bytes moves to.
fn reading(family: &str, text: &str) -> Option<(String, Vec<u16>)> {
    let table = match family {
        "Symbol" | "Wine Symbol" => SYMBOL,
        "Wingdings" | "Wine Wingdings" => WINGDINGS,
        _ => return None,
    };
    let mut offsets: Vec<u16> = Vec::with_capacity(text.len() + 1);
    let mut reading = String::new();
    for character in text.chars() {
        let start = u16::try_from(reading.len()).ok()?;
        offsets.extend(std::iter::repeat_n(start, character.len_utf8()));
        // A letter typed in the font stands for the glyph of the same number.
        let character = match u32::from(character) {
            code @ 0x21..=0xFF => char::from_u32(0xF000 + code).unwrap_or(character),
            _ => character,
        };
        let look_alike = table.iter().find(|(code, _)| *code == character);
        reading.push(look_alike.map_or(character, |(_, look_alike)| *look_alike));
    }
    offsets.push(u16::try_from(reading.len()).ok()?);
    (reading != text).then_some((reading, offsets))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "symbol_text_tests.rs"]
mod tests;
