//! The device-independent bitmaps EMF blits carry, as PNG data URIs.
//!
//! `EMR_BITBLT`, `EMR_STRETCHBLT`, `EMR_STRETCHDIBITS` and `EMR_ALPHABLEND`
//! each hold a `BITMAPINFO` and its bits at offsets from the record's start.
//! A BMP file is that pair behind a 14-byte file header, so the `image`
//! crate's BMP decoder reads it; `EMR_ALPHABLEND`'s per-pixel alpha, which a
//! BMP reader drops from a 32-bit `BI_RGB` bitmap, is restored from the bits.

/// A bitmap larger than this many pixels is left out rather than decoded.
const MAX_PIXELS: u64 = 1 << 26;
const BITMAPFILEHEADER_SIZE: usize = 14;
const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;

/// Where a record's bitmap lies, in bytes from the record's start, and the
/// part of it the record copies (`x`, `y`, `width`, `height` in source
/// pixels from the bitmap's top-left).
pub(in crate::parser) struct DibSource {
    pub(in crate::parser) bmi_offset: usize,
    pub(in crate::parser) bmi_size: usize,
    pub(in crate::parser) bits_offset: usize,
    pub(in crate::parser) bits_size: usize,
    pub(in crate::parser) source: Option<(i32, i32, i32, i32)>,
    /// `EMR_ALPHABLEND` with `AC_SRC_ALPHA`: the bits carry premultiplied
    /// alpha.
    pub(in crate::parser) per_pixel_alpha: bool,
    /// `EMR_ALPHABLEND`'s constant alpha, 255 for opaque.
    pub(in crate::parser) constant_alpha: u8,
}

/// `image` as a `data:image/png;base64,` URI.
pub(in crate::parser) fn data_uri(image: &image::RgbaImage) -> Option<String> {
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        base64_encode(&png.into_inner())
    ))
}

/// `picture` shown only where `mask` is white, or black when
/// `shows_where_white` is false. A mask of another size is read at the
/// nearest pixel, as both cover the same rectangle.
pub(in crate::parser) fn masked(
    mut picture: image::RgbaImage,
    mask: &image::RgbaImage,
    shows_where_white: bool,
) -> image::RgbaImage {
    let (width, height) = picture.dimensions();
    let nearest =
        |at: u32, of: u32, to: u32| (u64::from(at) * u64::from(to) / u64::from(of)) as u32;
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        let [red, green, blue, _] = mask
            .get_pixel(
                nearest(x, width, mask.width()),
                nearest(y, height, mask.height()),
            )
            .0;
        let light = ((u16::from(red) + u16::from(green) + u16::from(blue)) / 3) as u8;
        pixel.0[3] = if shows_where_white {
            light
        } else {
            255 - light
        };
    }
    picture
}

/// The bitmap `dib` names in `record` (the whole record, header included),
/// cropped to its source rectangle.
pub(in crate::parser) fn decode_dib(record: &[u8], dib: &DibSource) -> Option<image::RgbaImage> {
    let bmi = record.get(dib.bmi_offset..dib.bmi_offset.checked_add(dib.bmi_size)?)?;
    let bits = record.get(dib.bits_offset..dib.bits_offset.checked_add(dib.bits_size)?)?;
    let header_size = u32::from_le_bytes(bmi.get(0..4)?.try_into().ok()?) as usize;
    if header_size < 40 || bmi.len() < header_size {
        return None;
    }
    let width = i32::from_le_bytes(bmi.get(4..8)?.try_into().ok()?);
    let height = i32::from_le_bytes(bmi.get(8..12)?.try_into().ok()?);
    let bit_count = u16::from_le_bytes(bmi.get(14..16)?.try_into().ok()?);
    let compression = u32::from_le_bytes(bmi.get(16..20)?.try_into().ok()?);
    if width <= 0 || height == 0 {
        return None;
    }
    if u64::from(width.unsigned_abs()) * u64::from(height.unsigned_abs()) > MAX_PIXELS {
        return None;
    }

    let mut file: Vec<u8> = Vec::with_capacity(BITMAPFILEHEADER_SIZE + bmi.len() + bits.len());
    let pixel_offset = (BITMAPFILEHEADER_SIZE + bmi.len()) as u32;
    let file_size = pixel_offset as usize + bits.len();
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&(file_size as u32).to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(&pixel_offset.to_le_bytes());
    file.extend_from_slice(bmi);
    file.extend_from_slice(bits);
    let mut image = image::load_from_memory_with_format(&file, image::ImageFormat::Bmp)
        .ok()?
        .to_rgba8();

    if dib.per_pixel_alpha && bit_count == 32 && matches!(compression, BI_RGB | BI_BITFIELDS) {
        restore_premultiplied_alpha(&mut image, bits, width as u32, height);
    }
    if dib.constant_alpha != 255 {
        for pixel in image.pixels_mut() {
            pixel.0[3] = ((u16::from(pixel.0[3]) * u16::from(dib.constant_alpha)) / 255) as u8;
        }
    }

    let mut image = image::DynamicImage::ImageRgba8(image);
    if let Some((x, y, w, h)) = dib.source {
        let (full_w, full_h) = (image.width() as i64, image.height() as i64);
        let (x, y, w, h) = (i64::from(x), i64::from(y), i64::from(w), i64::from(h));
        let whole = x == 0 && y == 0 && w == full_w && h == full_h;
        if !whole && x >= 0 && y >= 0 && w > 0 && h > 0 && x + w <= full_w && y + h <= full_h {
            image = image.crop_imm(x as u32, y as u32, w as u32, h as u32);
        }
    }
    Some(image.into_rgba8())
}

/// Set each pixel's alpha from a 32-bit bitmap's fourth byte and undo the
/// premultiplication `EMR_ALPHABLEND`'s `AC_SRC_ALPHA` asks for. A bitmap
/// whose alpha bytes are all zero carries none and stays opaque, as GDI
/// treats it.
fn restore_premultiplied_alpha(image: &mut image::RgbaImage, bits: &[u8], width: u32, height: i32) {
    let rows = height.unsigned_abs();
    let stride = width as usize * 4;
    if bits.len() < stride * rows as usize {
        return;
    }
    if !bits.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0) {
        return;
    }
    for row in 0..rows {
        // A positive height is a bottom-up bitmap.
        let source_row = if height > 0 { rows - 1 - row } else { row } as usize;
        for col in 0..width {
            let at = source_row * stride + col as usize * 4;
            let alpha = bits[at + 3];
            let pixel = image.get_pixel_mut(col, row);
            let unpremultiply = |value: u8| -> u8 {
                if alpha == 0 {
                    0
                } else {
                    ((u16::from(value) * 255 + u16::from(alpha) / 2) / u16::from(alpha)).min(255)
                        as u8
                }
            };
            pixel.0 = [
                unpremultiply(bits[at + 2]),
                unpremultiply(bits[at + 1]),
                unpremultiply(bits[at]),
                alpha,
            ];
        }
    }
}

fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::base64_encode;

    #[test]
    fn base64_pads_short_tails() {
        assert_eq!(base64_encode(b"M"), "TQ==");
        assert_eq!(base64_encode(b"Ma"), "TWE=");
        assert_eq!(base64_encode(b"Man"), "TWFu");
    }
}
