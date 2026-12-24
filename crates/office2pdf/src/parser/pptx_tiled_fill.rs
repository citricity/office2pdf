//! Pictures repeated across a shape or background (`a:blipFill/a:tile`).
//!
//! The repeats are painted into one bitmap the size of the filled box, which
//! then goes the way of any stretched picture fill. PowerPoint repeats the
//! picture unmirrored whatever `flip` says, so nothing here reads it.

use quick_xml::events::BytesStart;

use super::super::xml_util::{get_attr_i64, get_attr_str};
use crate::ir::{GradientFill, ImageCrop};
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

impl Default for PictureTile {
    fn default() -> Self {
        Self {
            offset: (0.0, 0.0),
            scale: (1.0, 1.0),
            anchor: (0.0, 0.0),
        }
    }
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
/// What PowerPoint thins a denser picture out to before repeating it.
const PRINTED_DENSITY: f64 = 200.0;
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
    let mut pixels: (f64, f64) = (f64::from(picture.width()), f64::from(picture.height()));
    let step: (f64, f64) = (
        pixels.0 * 72.0 / density.0 * tile.scale.0,
        pixels.1 * 72.0 / density.1 * tile.scale.1,
    );
    let usable = |length: f64| length.is_finite() && length > 1e-3;
    if ![step.0, step.1, width, height].into_iter().all(usable) {
        return None;
    }
    let printed = |own: f64, step: f64| own.min((step * PRINTED_DENSITY / 72.0).floor().max(1.0));
    let thinned: (f64, f64) = (printed(pixels.0, step.0), printed(pixels.1, step.1));
    if thinned != pixels {
        picture = image::imageops::resize(
            &picture,
            thinned.0 as u32,
            thinned.1 as u32,
            image::imageops::FilterType::Triangle,
        );
        pixels = thinned;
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

/// A picture multiplied by a linear gradient over the box it fills
/// (`a:fillOverlay blend="mult"`), as a PNG. Its sides lie at `shown` across
/// and down the box: at 0 and 1 unless it is cropped or inset.
pub(super) fn multiply_picture(
    data: &[u8],
    overlay: &GradientFill,
    (width, height): (f64, f64),
    [(left, right), (top, bottom)]: [(f64, f64); 2],
) -> Option<Vec<u8>> {
    if overlay.path.is_some() || overlay.stops.is_empty() || !(width > 0.0 && height > 0.0) {
        return None;
    }
    let overlay: GradientFill = overlay.clone().laid_out(width, height);
    let (sin, cos): (f64, f64) = overlay.angle.to_radians().sin_cos();
    let reach: f64 = (width * cos).abs() + (height * sin).abs();
    let (from, to): (f64, f64) = overlay.window.unwrap_or((0.0, 1.0));
    // The colour at each step of the way, as factors of the picture's.
    const STEPS: usize = 1024;
    let factors: Vec<[f64; 3]> = (0..=STEPS)
        .map(|step| factor_at(&overlay, step as f64 / STEPS as f64))
        .collect();
    let mut picture = image::load_from_memory(data).ok()?.into_rgba8();
    let (across, down) = (f64::from(picture.width()), f64::from(picture.height()));
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        let across: f64 = left + (f64::from(x) + 0.5) / across * (right - left);
        let down: f64 = top + (f64::from(y) + 0.5) / down * (bottom - top);
        let at: f64 = 0.5 + ((across - 0.5) * width * cos + (down - 0.5) * height * sin) / reach;
        let at: f64 = (from + at * (to - from)).clamp(0.0, 1.0);
        let factor: &[f64; 3] = &factors[(at * STEPS as f64).round() as usize];
        for (value, factor) in pixel.0.iter_mut().zip(factor) {
            *value = (f64::from(*value) * factor).round() as u8;
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(picture)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some(out.into_inner())
}

/// What the gradient at `position` leaves of the red, green and blue under it.
fn factor_at(gradient: &GradientFill, position: f64) -> [f64; 3] {
    let factor = |stop: &crate::ir::GradientStop| -> [f64; 3] {
        let opacity: f64 = stop.alpha.unwrap_or(1.0).clamp(0.0, 1.0);
        [stop.color.r, stop.color.g, stop.color.b]
            .map(|value| 1.0 - opacity + opacity * f64::from(value) / 255.0)
    };
    let after = gradient
        .stops
        .iter()
        .find(|stop| stop.position >= position)
        .or(gradient.stops.last());
    let before = gradient
        .stops
        .iter()
        .rev()
        .find(|stop| stop.position <= position)
        .or(gradient.stops.first());
    let (Some(before), Some(after)) = (before, after) else {
        return [1.0; 3];
    };
    let span: f64 = after.position - before.position;
    let share: f64 = if span > 0.0 {
        ((position - before.position) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (from, to) = (factor(before), factor(after));
    [0, 1, 2].map(|part| from[part] + (to[part] - from[part]) * share)
}

#[cfg(test)]
#[path = "pptx_tiled_fill_tests.rs"]
mod tests;
