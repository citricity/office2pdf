//! Printer's colours in photographs, turned to RGB as Office turns them.
//!
//! A photograph shown as it is stays in its inks, beside a profile. One that
//! is cropped or recoloured is read as RGB, and so is every one for PDF/A,
//! which takes a CMYK picture only beside a profile for the whole document.

use std::collections::HashMap;
use std::io::Cursor;

use image::ImageDecoder as _;
use typst::foundations::Bytes;

use super::cmyk_profile::office_color;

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

/// The pixels of a picture as Office shows them. Every picture that is changed
/// is read by this.
pub(crate) fn load_picture(data: &[u8]) -> Option<image::DynamicImage> {
    match office_rgb(data) {
        Some(picture) => Some(picture.into()),
        None => image::load_from_memory(data).ok(),
    }
}

/// A CMYK photograph as a PNG, for a document that keeps its pictures so.
pub(crate) fn cmyk_as_png(data: &[u8]) -> Option<Vec<u8>> {
    let mut png = Cursor::new(Vec::new());
    office_rgb(data)?
        .write_to(&mut png, image::ImageFormat::Png)
        .ok()?;
    Some(png.into_inner())
}

/// The pixels of a CMYK photograph in the colours Office gives its inks.
fn office_rgb(data: &[u8]) -> Option<image::RgbImage> {
    use zune_jpeg::zune_core::{
        bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions,
    };
    if jpeg_components(data)? != 4 {
        return None;
    }
    let options = DecoderOptions::default()
        .set_strict_mode(false)
        .set_max_width(usize::MAX)
        .set_max_height(usize::MAX);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(data), options);
    decoder.decode_headers().ok()?;
    let (width, height) = decoder.dimensions()?;
    let (width, height) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    if u64::from(width) * u64::from(height) > MOST_PIXELS {
        return None;
    }
    let stored = decoder.input_colorspace()?;
    // As they are stored: Adobe's programs write the inks inverted, or cyan,
    // magenta and yellow as brightness and hue.
    decoder.set_options(options.jpeg_set_out_colorspace(stored));
    let samples = decoder.decode().ok()?;
    let mut out = Vec::with_capacity(samples.len() / 4 * 3);
    let mut last: Option<([u8; 4], [u8; 3])> = None;
    for sample in samples.as_chunks::<4>().0 {
        let color = match last {
            Some((known, color)) if known == *sample => color,
            _ => {
                let [first, second, third, black] = *sample;
                let inks = match stored {
                    ColorSpace::YCCK => inks_of_ycc(first, second, third),
                    _ => [255 - first, 255 - second, 255 - third],
                };
                let color = office_color([inks[0], inks[1], inks[2], 255 - black]);
                last = Some((*sample, color));
                color
            }
        };
        out.extend(color);
    }
    image::RgbImage::from_raw(width, height, out)
}

fn inks_of_ycc(y: u8, blue: u8, red: u8) -> [u8; 3] {
    let (y, blue, red) = (
        f32::from(y),
        f32::from(blue) - 128.0,
        f32::from(red) - 128.0,
    );
    [
        y + 1.402 * red,
        y - 0.344_136 * blue - 0.714_136 * red,
        y + 1.772 * blue,
    ]
    .map(|ink| ink.round().clamp(0.0, 255.0) as u8)
}

fn in_rgb(data: &[u8]) -> Option<Vec<u8>> {
    let mut picture: image::DynamicImage = office_rgb(data)?.into();
    // The new file states no orientation of its own.
    let reader = image::ImageReader::with_format(Cursor::new(data), image::ImageFormat::Jpeg);
    let orientation = (reader.into_decoder().ok()).and_then(|mut jpeg| jpeg.orientation().ok());
    if let Some(orientation) = orientation {
        picture.apply_orientation(orientation);
    }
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
