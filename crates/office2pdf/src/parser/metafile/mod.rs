//! Windows metafiles (WMF and EMF) replayed as GDI would, for the pictures of
//! a presentation: OLE previews, ActiveX control previews and plain pictures.
//!
//! PowerPoint plays a metafile's GDI records onto the page, so this does the
//! same: [`emf`] and [`wmf`] read the two record formats and drive one device
//! context ([`dc::DeviceContext`]), which writes an SVG in device units whose
//! view box is the picture's frame. The EMF+ drawing a file may hold as well
//! ([`plus`]) is played in place of the GDI records that stand in for it.
//!
//! The older converters in `parser::emf` and `parser::wmf` still serve DOCX
//! and XLSX, whose text placement was measured on their own Office exports.

use super::drawingml::ImageColorChange;
use crate::ir::Color;

mod dc;
mod emf;
mod plus;
mod shapes;
mod text;
mod wmf;

/// Whether `data` starts like a metafile this module plays, whatever the
/// part is called: decks name EMF data `.wmf` and the other way round.
pub(crate) fn is_metafile(data: &[u8]) -> bool {
    emf::is_emf(data) || wmf::is_wmf(data)
}

/// A metafile as an SVG document.
pub(crate) struct Picture {
    pub(crate) svg: Vec<u8>,
    pub(crate) losses: Losses,
}

/// What a converted metafile does not show, though its file does: words may
/// be among it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Losses {
    /// It asks for more than is drawn for one picture.
    pub(crate) is_cut_short: bool,
    /// It holds text as glyph numbers of a font, which say no characters.
    pub(crate) has_glyph_numbers: bool,
}

impl Losses {
    /// What to tell the user, if anything is lost.
    pub(crate) fn describe(self) -> Option<&'static str> {
        match (self.is_cut_short, self.has_glyph_numbers) {
            (false, false) => None,
            (true, false) => Some("too large, part of it omitted"),
            (false, true) => Some("text stored as glyph numbers omitted"),
            (true, true) => {
                Some("too large, part of it omitted; text stored as glyph numbers omitted")
            }
        }
    }
}

/// The metafile as an SVG document, or `None` when it paints nothing.
pub(crate) fn convert_to_svg(data: &[u8]) -> Option<Picture> {
    if emf::is_emf(data) {
        emf::play(data)
    } else if wmf::is_wmf(data) {
        wmf::play(data)
    } else {
        None
    }
}

/// Apply a blip's `<a:clrChange>` to a converted metafile: what paints in one
/// colour paints in the other, or not at all.
pub(crate) fn change_color(svg: &[u8], change: ImageColorChange) -> Option<Vec<u8>> {
    let hex = |color: Color| format!("\"#{:02x}{:02x}{:02x}\"", color.r, color.g, color.b);
    let to = if change.to_alpha == 0 {
        "\"none\"".to_string()
    } else {
        hex(change.to)
    };
    let from = hex(change.from);
    Some(
        std::str::from_utf8(svg)
            .ok()?
            .replace(&format!("fill={from}"), &format!("fill={to}"))
            .replace(&format!("stroke={from}"), &format!("stroke={to}"))
            .into_bytes(),
    )
}

/// Give every colour a converted metafile paints in the one `change` turns it
/// into. Bitmaps inside it stay as they are.
pub(crate) fn map_colors(svg: &[u8], change: impl Fn(Color) -> Color) -> Option<Vec<u8>> {
    const PAINTS: [&str; 3] = ["fill", "stroke", "stop-color"];
    const COLOR: &str = "=\"#";
    let mut rest: &str = std::str::from_utf8(svg).ok()?;
    let mut out = String::with_capacity(rest.len());
    while let Some(at) = rest.find(COLOR).map(|at| at + COLOR.len()) {
        let is_paint: bool = (PAINTS.iter()).any(|paint| rest[..at - COLOR.len()].ends_with(paint));
        let (before, after) = rest.split_at(at);
        out.push_str(before);
        rest = after;
        let channel = |from: usize| {
            after
                .get(from..from + 2)
                .and_then(|digits| u8::from_str_radix(digits, 16).ok())
        };
        if is_paint
            && after.as_bytes().get(6) == Some(&b'"')
            && let (Some(r), Some(g), Some(b)) = (channel(0), channel(2), channel(4))
        {
            let color: Color = change(Color::new(r, g, b));
            out.push_str(&format!("{:02x}{:02x}{:02x}", color.r, color.g, color.b));
            rest = &after[6..];
        }
    }
    out.push_str(rest);
    Some(out.into_bytes())
}

fn read_u16(data: &[u8], offset: usize) -> Option<u16> {
    let bytes = data.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

fn read_i16(data: &[u8], offset: usize) -> Option<i16> {
    read_u16(data, offset).map(|value| value as i16)
}

fn read_u32(data: &[u8], offset: usize) -> Option<u32> {
    let bytes = data.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn read_i32(data: &[u8], offset: usize) -> Option<i32> {
    read_u32(data, offset).map(|value| value as i32)
}

/// A number; what is none, or endless, is as good as missing.
fn read_f32(data: &[u8], offset: usize) -> Option<f64> {
    read_u32(data, offset)
        .map(|value| f64::from(f32::from_bits(value)))
        .filter(|value| value.is_finite())
}

#[cfg(test)]
#[path = "metafile_tests.rs"]
mod tests;
