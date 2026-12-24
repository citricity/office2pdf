//! Windows metafiles (WMF and EMF) replayed as GDI would, for the pictures of
//! a presentation: OLE previews, ActiveX control previews and plain pictures.
//!
//! PowerPoint plays a metafile's GDI records onto the page, so this does the
//! same: [`emf`] and [`wmf`] read the two record formats and drive one device
//! context ([`dc::DeviceContext`]), which writes an SVG in device units whose
//! view box is the picture's frame. EMF+ comments are left out: the files
//! that carry them carry the GDI records too.
//!
//! The older converters in `parser::emf` and `parser::wmf` still serve DOCX
//! and XLSX, whose text placement was measured on their own Office exports.

mod dc;
mod emf;
mod shapes;
mod text;
mod wmf;

/// Written on every one-pixel cosmetic stroke, whose printed width does not
/// follow the picture's scale; [`resolve_hairlines`] replaces it.
const HAIRLINE: &str = "stroke-width=\"1\" data-hairline=\"1\"";
/// The width PowerPoint prints a zero-width pen at: one pixel at 96 dpi.
const HAIRLINE_PT: f64 = 0.75;

/// Whether `data` starts like a metafile this module plays, whatever the
/// part is called: decks name EMF data `.wmf` and the other way round.
pub(crate) fn is_metafile(data: &[u8]) -> bool {
    emf::is_emf(data) || wmf::is_wmf(data)
}

/// The metafile as an SVG document, or `None` when it paints nothing.
pub(crate) fn convert_to_svg(data: &[u8]) -> Option<Vec<u8>> {
    if emf::is_emf(data) {
        emf::play(data)
    } else if wmf::is_wmf(data) {
        wmf::play(data)
    } else {
        None
    }
}

/// Give the cosmetic strokes of a converted metafile their printed width,
/// once the size its whole view box prints at is known.
pub(crate) fn resolve_hairlines(svg: Vec<u8>, width_pt: f64, height_pt: f64) -> Vec<u8> {
    let Ok(text) = String::from_utf8(svg) else {
        return Vec::new();
    };
    if !text.contains(HAIRLINE) {
        return text.into_bytes();
    }
    let view: Vec<f64> = text
        .split_once("viewBox=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(view, _)| {
            view.split_ascii_whitespace()
                .filter_map(|value| value.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    let &[_, _, view_width, view_height] = view.as_slice() else {
        return text.into_bytes();
    };
    let scale = ((width_pt / view_width) * (height_pt / view_height))
        .abs()
        .sqrt();
    let width = HAIRLINE_PT / scale;
    if !width.is_finite() || width <= 0.0 {
        return text.into_bytes();
    }
    text.replace(HAIRLINE, &format!("stroke-width=\"{}\"", dc::number(width)))
        .into_bytes()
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

fn read_f32(data: &[u8], offset: usize) -> Option<f64> {
    read_u32(data, offset).map(|value| f64::from(f32::from_bits(value)))
}

#[cfg(test)]
#[path = "metafile_tests.rs"]
mod tests;
