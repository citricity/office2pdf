//! Custom table and pivot table styles: the `<tableStyles>` a workbook's
//! `styles.xml` defines, each element (`wholeTable`, `headerRow`,
//! `firstRowStripe`, ...) naming a differential format (`<dxfs>`) by `dxfId`.
//!
//! A table naming one prints that style's paint and no built-in's: Excel
//! fills the header row, bands the body and rules the boundaries as the
//! style's formats say. Reading only the built-in names printed such a
//! table unpainted.

use std::collections::HashMap;
use std::str::FromStr;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::range_style::{ElementFormat, Rule};
use super::{StylePalette, tint};
use crate::ir::Color;
use crate::parser::xlsx::xlsx_style::{
    blend_color, border_style_to_line_style, border_style_to_width, pattern_ink_coverage,
    resolve_style_color,
};
use crate::parser::xml_util::get_attr_str;

/// The elements of every custom style, by the style's name.
pub(super) type CustomTableStyles = HashMap<String, ElementFormats>;

/// A style's elements: the format each one states, and the stripes' sizes.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct ElementFormats {
    formats: HashMap<String, ElementFormat>,
    sizes: HashMap<String, u32>,
}

impl ElementFormats {
    pub(super) fn get(&self, element: &str) -> Option<ElementFormat> {
        self.formats.get(element).copied()
    }

    /// The rows or columns one stripe covers.
    pub(super) fn stripe_size(&self, element: &str) -> u32 {
        self.sizes.get(element).copied().unwrap_or(1).max(1)
    }
}

impl FromIterator<(String, ElementFormat)> for ElementFormats {
    fn from_iter<I: IntoIterator<Item = (String, ElementFormat)>>(elements: I) -> Self {
        Self {
            formats: elements.into_iter().collect(),
            sizes: HashMap::new(),
        }
    }
}

/// A colour element (`fgColor`, `bgColor`, `color`): `rgb`, or `theme`
/// with its `tint`, or `indexed`. Automatic colours resolve to nothing.
fn dxf_color(element: &BytesStart<'_>, palette: &StylePalette) -> Option<Color> {
    if let Some(rgb) = get_attr_str(element, b"rgb") {
        let hex: &str = rgb.get(rgb.len().checked_sub(6)?..)?;
        let value: u32 = u32::from_str_radix(hex, 16).ok()?;
        return Some(Color::new(
            (value >> 16) as u8,
            (value >> 8) as u8,
            value as u8,
        ));
    }
    if let Some(index) = get_attr_str(element, b"indexed") {
        let mut color = umya_spreadsheet::Color::default();
        color.set_indexed(index.parse::<u32>().ok()?);
        return resolve_style_color(&color, None);
    }
    let theme: usize = get_attr_str(element, b"theme")?.parse().ok()?;
    // Theme colour indices swap the light and dark pairs: 0 is `lt1`.
    let base: Color = match theme {
        0 => palette.light,
        1 => palette.dark,
        2 => palette.light2?,
        3 => palette.dark2?,
        accent => *palette.accents.get(accent.checked_sub(4)?)?,
    };
    let amount: f64 = get_attr_str(element, b"tint")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0.0);
    Some(if amount == 0.0 {
        base
    } else {
        tint(base, amount)
    })
}

/// The rule a border side of `style` draws; `None` for no border. A side
/// that states no colour is black.
pub(super) fn side_rule(style: Option<&str>, color: Option<Color>) -> Option<Rule> {
    let style: &str = style?;
    Some(Rule {
        width: border_style_to_width(style)?,
        color: color.unwrap_or(Color::black()),
        line: border_style_to_line_style(style),
    })
}

/// The colour a differential format's pattern fill paints, as Windows Excel
/// prints it: `none` paints nothing; a solid fill, or one that names no
/// pattern, paints `bgColor` and never `fgColor`; a hatch is `fgColor` ink
/// over `bgColor`, blended at the hatch's coverage.
fn dxf_fill(pattern: Option<&str>, fg: Option<Color>, bg: Option<Color>) -> Option<Color> {
    use umya_spreadsheet::PatternValues;
    let coverage: f64 = match pattern.map(PatternValues::from_str) {
        Some(Ok(PatternValues::None)) => return None,
        Some(Ok(hatch)) => pattern_ink_coverage(&hatch),
        Some(Err(_)) | None => 1.0,
    };
    match fg {
        Some(ink) if coverage < 1.0 => {
            Some(blend_color(bg.unwrap_or(Color::white()), ink, coverage))
        }
        _ => bg,
    }
}

/// Every `<dxf>` of `styles.xml`, in order, so a `dxfId` indexes it.
fn parse_dxfs(styles_xml: &str, palette: &StylePalette) -> Vec<ElementFormat> {
    #[derive(Clone, Copy, PartialEq)]
    enum Part {
        None,
        Font,
        Fill,
        Border,
    }
    let mut reader = Reader::from_str(styles_xml);
    let mut dxfs: Vec<ElementFormat> = Vec::new();
    let mut in_dxfs = false;
    let mut current: Option<ElementFormat> = None;
    let mut part = Part::None;
    // The fill's pattern and colours, for `dxf_fill`.
    let mut pattern: Option<String> = None;
    let mut fg: Option<Color> = None;
    let mut bg: Option<Color> = None;
    let mut side: Option<(Vec<u8>, Option<String>)> = None;
    let mut buf: Vec<u8> = Vec::new();
    loop {
        let event = reader.read_event_into(&mut buf);
        let (element, empty) = match event {
            Ok(Event::Start(ref e)) => (e.clone().into_owned(), false),
            Ok(Event::Empty(ref e)) => (e.clone().into_owned(), true),
            Ok(Event::End(ref e)) => {
                match e.local_name().as_ref() {
                    b"dxfs" => in_dxfs = false,
                    b"dxf" => {
                        if let Some(paint) = current.take() {
                            dxfs.push(paint);
                        }
                    }
                    b"font" | b"border" => part = Part::None,
                    b"fill" => {
                        if let Some(paint) = current.as_mut() {
                            paint.fill = dxf_fill(pattern.as_deref(), fg, bg);
                        }
                        part = Part::None;
                    }
                    _ => {}
                }
                buf.clear();
                continue;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {
                buf.clear();
                continue;
            }
        };
        buf.clear();
        let name = element.local_name();
        match name.as_ref() {
            b"dxfs" if !empty => in_dxfs = true,
            b"dxf" if in_dxfs => {
                if empty {
                    dxfs.push(ElementFormat::default());
                } else {
                    current = Some(ElementFormat::default());
                }
            }
            _ if current.is_none() => {}
            b"font" if !empty => part = Part::Font,
            b"fill" if !empty => {
                part = Part::Fill;
                (pattern, fg, bg) = (None, None, None);
            }
            b"patternFill" if part == Part::Fill => {
                pattern = get_attr_str(&element, b"patternType");
            }
            b"border" if !empty => part = Part::Border,
            b"b" if part == Part::Font => {
                let bold = !matches!(
                    get_attr_str(&element, b"val").as_deref(),
                    Some("0" | "false")
                );
                if let Some(paint) = current.as_mut() {
                    paint.bold = Some(bold);
                }
            }
            b"fgColor" if part == Part::Fill => fg = dxf_color(&element, palette),
            b"bgColor" if part == Part::Fill => bg = dxf_color(&element, palette),
            b"left" | b"right" | b"top" | b"bottom" | b"horizontal" | b"vertical"
                if part == Part::Border =>
            {
                let style = get_attr_str(&element, b"style");
                // Stands unless a colour follows.
                set_side(
                    current.as_mut(),
                    name.as_ref(),
                    side_rule(style.as_deref(), None),
                );
                side = (!empty).then(|| (name.as_ref().to_vec(), style));
            }
            b"color" if part == Part::Font => {
                if let Some(paint) = current.as_mut() {
                    paint.ink = dxf_color(&element, palette);
                }
            }
            b"color" if part == Part::Border => {
                if let Some((side_name, style)) = side.take() {
                    let color = dxf_color(&element, palette);
                    set_side(
                        current.as_mut(),
                        &side_name,
                        side_rule(style.as_deref(), color),
                    );
                }
            }
            _ => {}
        }
    }
    dxfs
}

fn set_side(format: Option<&mut ElementFormat>, side: &[u8], rule: Option<Rule>) {
    if let Some(slot) = format.and_then(|format| format.side_mut(side)) {
        *slot = Some(rule);
    }
}

/// Every custom table and pivot table style `styles.xml` defines, by name.
pub(super) fn custom_table_styles(styles_xml: &str, palette: &StylePalette) -> CustomTableStyles {
    if !styles_xml.contains("tableStyleElement") {
        return CustomTableStyles::new();
    }
    let dxfs: Vec<ElementFormat> = parse_dxfs(styles_xml, palette);
    let mut styles: CustomTableStyles = CustomTableStyles::new();
    let mut reader = Reader::from_str(styles_xml);
    let mut current: Option<(String, ElementFormats)> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.local_name().as_ref() == b"tableStyle" => {
                current = get_attr_str(&e, b"name").map(|name| (name, ElementFormats::default()));
            }
            Ok(Event::Empty(e)) if e.local_name().as_ref() == b"tableStyleElement" => {
                if let Some((_, elements)) = current.as_mut()
                    && let Some(kind) = get_attr_str(&e, b"type")
                {
                    let format: ElementFormat = get_attr_str(&e, b"dxfId")
                        .and_then(|id| id.parse::<usize>().ok())
                        .and_then(|id| dxfs.get(id).copied())
                        .unwrap_or_default();
                    if let Some(size) =
                        get_attr_str(&e, b"size").and_then(|size| size.parse::<u32>().ok())
                    {
                        elements.sizes.insert(kind.clone(), size);
                    }
                    elements.formats.insert(kind, format);
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == b"tableStyle" => {
                if let Some((name, elements)) = current.take() {
                    styles.insert(name, elements);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    styles
}
