//! How a run's glyphs are painted: `a:rPr`'s `a:gradFill`, `a:noFill` and
//! `a:ln`.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::super::xml_util::get_attr_i64;
use super::theme::{
    ColorMapData, ParsedColor, ThemeData, parse_color_from_empty, parse_color_from_start,
    parse_shape_gradient_fill,
};
use crate::ir::{Color, GlyphFill, GlyphOutline, GradientFill, TextStyle};
use crate::parser::units::emu_to_pt;

/// Take the `a:gradFill` whose start was just read.
pub(super) fn fill_with_gradient(
    style: &mut TextStyle,
    reader: &mut Reader<&[u8]>,
    theme: &ThemeData,
    color_map: &ColorMapData,
) {
    if let Some(gradient) = parse_shape_gradient_fill(reader, theme, color_map)
        && let Some(first) = gradient.stops.first()
    {
        style.color = Some(first.color);
        style.color_alpha = None;
        style.glyph_fill = Some(Box::new(GlyphFill::Gradient(gradient)));
    }
}

/// Take the `a:effectLst` whose start was just read; an empty one switches
/// inherited effects off.
pub(super) fn cast_effects(
    style: &mut TextStyle,
    reader: &mut Reader<&[u8]>,
    theme: &ThemeData,
    color_map: &ColorMapData,
) {
    style.effects = Some(Box::new(super::effects::read_effects(
        reader, theme, color_map,
    )));
}

/// `a:noFill`: only an outline, if anything, is drawn.
pub(super) fn leave_unfilled(style: &mut TextStyle) {
    style.color = Some(style.color.unwrap_or(Color::black()));
    style.glyph_fill = Some(Box::new(GlyphFill::Hollow));
}

/// Take the `a:ln` whose start was just read, to its end.
pub(super) fn outline_glyphs(
    style: &mut TextStyle,
    reader: &mut Reader<&[u8]>,
    line: &BytesStart<'_>,
    theme: &ThemeData,
    color_map: &ColorMapData,
) {
    // The default of `a:ln/@w` is 9525 EMU.
    let width: f64 = emu_to_pt(get_attr_i64(line, b"w").unwrap_or(9525)).max(0.0);
    let mut paint: Option<ParsedColor> = None;
    let mut gradient: Option<GradientFill> = None;
    let mut is_unpainted: bool = false;
    let mut depth: usize = 1;
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(ref element) => match element.local_name().as_ref() {
                name if crate::parser::drawingml::is_color(name) => {
                    // Reads the element's end too.
                    let color = parse_color_from_start(reader, element, theme, color_map);
                    paint.get_or_insert(color);
                }
                // Reads the gradient's end too.
                b"gradFill" => {
                    gradient = parse_shape_gradient_fill(reader, theme, color_map);
                }
                name => {
                    is_unpainted |= name == b"noFill";
                    depth += 1;
                }
            },
            Event::Empty(ref element) => match element.local_name().as_ref() {
                name if crate::parser::drawingml::is_color(name) => {
                    paint.get_or_insert(parse_color_from_empty(element, theme, color_map));
                }
                name => is_unpainted |= name == b"noFill",
            },
            Event::End(_) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if is_unpainted {
        style.glyph_outline = Some(GlyphOutline {
            width: 0.0,
            color: Color::black(),
            alpha: None,
            gradient: None,
        });
    } else if let Some(gradient) = gradient
        && let Some(first) = gradient.stops.first()
    {
        style.glyph_outline = Some(GlyphOutline {
            width,
            color: first.color,
            alpha: first.alpha,
            gradient: (gradient.stops.len() > 1).then(|| Box::new(gradient)),
        });
    } else if let Some(color) = paint.as_ref().and_then(|paint| paint.color) {
        style.glyph_outline = Some(GlyphOutline {
            width,
            color,
            alpha: paint.and_then(|paint| paint.alpha),
            gradient: None,
        });
    }
}
