//! Printer's colours in photographs, for archived PDFs.
//!
//! PDF/A takes a CMYK picture only beside a profile for such colours, and the
//! export would fail as a whole. Office writes RGB there, so do we.

use std::collections::HashMap;
use std::io::Cursor;

use image::ImageDecoder as _;
use typst::foundations::Bytes;

const JPEG_QUALITY: u8 = 92;
/// As many pixels as the largest cameras take, or 450 MB while one picture is
/// turned. A larger picture is left as it is.
const MOST_PIXELS: u64 = 151_000_000;

/// The number of colour components a JPEG's frame header states.
pub(super) fn jpeg_components(data: &[u8]) -> Option<u8> {
    let mut at = data.starts_with(&[0xFF, 0xD8]).then_some(2_usize)?;
    loop {
        let [0xFF, marker] = *data.get(at..at.checked_add(2)?)? else {
            return None;
        };
        if marker == 0xFF {
            at += 1;
            continue;
        }
        if matches!(marker, 0x01 | 0xD0..=0xD8) {
            at += 2;
            continue;
        }
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            return data.get(at + 9).copied();
        }
        let length = data.get(at + 2..at + 4)?;
        at = at.checked_add(2 + usize::from(u16::from_be_bytes([length[0], length[1]])))?;
    }
}

fn in_rgb(data: &[u8]) -> Option<Vec<u8>> {
    if jpeg_components(data)? != 4 {
        return None;
    }
    let reader = image::ImageReader::with_format(Cursor::new(data), image::ImageFormat::Jpeg);
    let (width, height) = reader.into_dimensions().ok()?;
    if u64::from(width) * u64::from(height) > MOST_PIXELS {
        return None;
    }
    let reader = image::ImageReader::with_format(Cursor::new(data), image::ImageFormat::Jpeg);
    let mut decoder = reader.into_decoder().ok()?;
    // The new file states no orientation of its own.
    let orientation = decoder.orientation().ok();
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        picture.apply_orientation(orientation);
    }
    let picture = picture.into_rgb8();
    let mut jpeg = Vec::new();
    picture
        .write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
            &mut jpeg,
            JPEG_QUALITY,
        ))
        .ok()?;
    Some(jpeg)
}

/// Turn the CMYK photographs among `images` into RGB ones.
pub(super) fn turn_to_rgb(images: &mut HashMap<String, Bytes>) {
    for data in images.values_mut() {
        if let Some(jpeg) = in_rgb(data) {
            *data = Bytes::new(jpeg);
        }
    }
}

#[cfg(test)]
#[path = "cmyk_pictures_tests.rs"]
mod tests;
