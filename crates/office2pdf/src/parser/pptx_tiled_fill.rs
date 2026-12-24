//! Pictures repeated across a shape or background (`a:blipFill/a:tile`).
//!
//! The repeats are painted into one bitmap the size of the filled box, which
//! then goes the way of any stretched picture fill. PowerPoint repeats the
//! picture unmirrored whatever `flip` says, so nothing here reads it.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::super::xml_util::{get_attr_i64, get_attr_str};
use super::shapes::parse_src_rect;
use crate::ir::ImageCrop;
use crate::parser::units::emu_to_pt;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct PictureTile {
    /// How far the first repeat is moved, in points.
    offset: (f64, f64),
    /// Of the picture's own size.
    scale: (f64, f64),
    /// Where the first repeat lies in the box, as shares of the free space.
    anchor: (f64, f64),
}

pub(super) fn read_tile(element: &BytesStart<'_>) -> PictureTile {
    let length = |name: &[u8]| emu_to_pt(get_attr_i64(element, name).unwrap_or(0));
    let scale = |name: &[u8]| get_attr_i64(element, name).unwrap_or(100_000) as f64 / 100_000.0;
    let anchor: (f64, f64) = match get_attr_str(element, b"algn").as_deref() {
        Some("t") => (0.5, 0.0),
        Some("tr") => (1.0, 0.0),
        Some("l") => (0.0, 0.5),
        Some("ctr") => (0.5, 0.5),
        Some("r") => (1.0, 0.5),
        Some("bl") => (0.0, 1.0),
        Some("b") => (0.5, 1.0),
        Some("br") => (1.0, 1.0),
        _ => (0.0, 0.0),
    };
    PictureTile {
        offset: (length(b"tx"), length(b"ty")),
        scale: (scale(b"sx"), scale(b"sy")),
        anchor,
    }
}

/// The tile of a slide part's `<p:bg>` picture, with the part of the picture
/// it repeats.
pub(super) fn background_tile(xml: &str) -> Option<(PictureTile, Option<ImageCrop>)> {
    let mut reader: Reader<&[u8]> = Reader::from_str(xml);
    let mut in_background: bool = false;
    let mut crop: Option<ImageCrop> = None;
    loop {
        match reader.read_event().ok()? {
            Event::Start(ref element) | Event::Empty(ref element) => {
                match element.local_name().as_ref() {
                    b"bgPr" => in_background = true,
                    b"spTree" => return None,
                    b"srcRect" if in_background => crop = parse_src_rect(element),
                    b"tile" if in_background => return Some((read_tile(element), crop)),
                    _ => {}
                }
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

/// The pixels to the inch a PNG or JPEG states, or PowerPoint's 96.
fn stated_density(data: &[u8]) -> (f64, f64) {
    const DEFAULT: (f64, f64) = (96.0, 96.0);
    let number = |at: usize, size: usize| -> Option<f64> {
        let bytes: &[u8] = data.get(at..at.checked_add(size)?)?;
        Some(
            bytes
                .iter()
                .fold(0.0, |sum, byte| sum * 256.0 + f64::from(*byte)),
        )
    };
    let stated = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        // The physical size stands before the image data, after few chunks.
        let mut at: usize = 8;
        (0..64).find_map(|_| {
            let length: usize = number(at, 4)? as usize;
            let kind: &[u8] = data.get(at.checked_add(4)?..at.checked_add(8)?)?;
            if kind == b"pHYs" && data.get(at.checked_add(16)?) == Some(&1) {
                return Some((number(at + 8, 4)? * 0.0254, number(at + 12, 4)? * 0.0254));
            }
            at = at.checked_add(length)?.checked_add(12)?;
            None
        })
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF, 0xE0]) && data.get(6..11) == Some(b"JFIF\0") {
        let unit: f64 = match data.get(13) {
            Some(1) => 1.0,
            Some(2) => 2.54,
            _ => 0.0,
        };
        number(14, 2)
            .zip(number(16, 2))
            .map(|(x, y)| (x * unit, y * unit))
    } else {
        None
    };
    stated
        .filter(|(x, y)| (1.0..=100_000.0).contains(x) && (1.0..=100_000.0).contains(y))
        .unwrap_or(DEFAULT)
}

/// The bitmap's pixels to the inch: enough for the clean edge of a shape cut
/// out of it.
const LEAST_DENSITY: f64 = 192.0;
const MOST_PIXELS: f64 = 8_000_000.0;

/// Repeat a picture over a box, as a PNG.
pub(super) fn repeat_picture(
    data: &[u8],
    crop: Option<ImageCrop>,
    tile: &PictureTile,
    (width, height): (f64, f64),
) -> Option<Vec<u8>> {
    let density: (f64, f64) = stated_density(data);
    let mut picture = image::load_from_memory(data).ok()?.into_rgba8();
    if let Some(crop) = crop {
        let (across, down) = (f64::from(picture.width()), f64::from(picture.height()));
        let edge = |share: f64, length: f64| (share * length).round().clamp(0.0, length) as u32;
        let (left, top) = (edge(crop.left, across), edge(crop.top, down));
        let (right, bottom) = (
            edge(1.0 - crop.right, across),
            edge(1.0 - crop.bottom, down),
        );
        picture = image::imageops::crop_imm(
            &picture,
            left,
            top,
            right.checked_sub(left)?,
            bottom.checked_sub(top)?,
        )
        .to_image();
    }
    let pixels: (f64, f64) = (f64::from(picture.width()), f64::from(picture.height()));
    let step: (f64, f64) = (
        pixels.0 * 72.0 / density.0 * tile.scale.0,
        pixels.1 * 72.0 / density.1 * tile.scale.1,
    );
    let usable = |length: f64| length.is_finite() && length > 1e-3;
    if ![step.0, step.1, width, height].into_iter().all(usable) {
        return None;
    }
    // Pixels to the point, a whole number of them to each of the picture's.
    let finer = |own: f64| own * (LEAST_DENSITY / 72.0 / own).ceil().clamp(1.0, 64.0);
    let mut fine: (f64, f64) = (finer(pixels.0 / step.0), finer(pixels.1 / step.1));
    let excess: f64 = width * fine.0 * height * fine.1 / MOST_PIXELS;
    if excess > 1.0 {
        fine = (fine.0 / excess.sqrt(), fine.1 / excess.sqrt());
    }
    let size = |length: f64, fine: f64| (length * fine).round().clamp(1.0, 16_384.0) as u32;
    let (across, down): (u32, u32) = (size(width, fine.0), size(height, fine.1));
    // Which of the picture's pixels each row or column of the bitmap shows.
    let sources = |count: u32, length: f64, step: f64, origin: f64, pixels: f64| -> Vec<u32> {
        (0..count)
            .map(|index| {
                let at: f64 = (f64::from(index) + 0.5) * length / f64::from(count) - origin;
                let share: f64 = (at / step).rem_euclid(1.0);
                (share * pixels).floor().clamp(0.0, pixels - 1.0) as u32
            })
            .collect()
    };
    let origin: (f64, f64) = (
        tile.anchor.0 * (width - step.0) + tile.offset.0,
        tile.anchor.1 * (height - step.1) + tile.offset.1,
    );
    if !(origin.0.is_finite() && origin.1.is_finite()) {
        return None;
    }
    let columns: Vec<u32> = sources(across, width, step.0, origin.0, pixels.0);
    let rows: Vec<u32> = sources(down, height, step.1, origin.1, pixels.1);
    let filled = image::RgbaImage::from_fn(across, down, |x, y| {
        *picture.get_pixel(columns[x as usize], rows[y as usize])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(filled)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some(out.into_inner())
}

#[cfg(test)]
#[path = "pptx_tiled_fill_tests.rs"]
mod tests;
