//! Pictures recoloured between two colours (`a:blip/a:duotone`).

use quick_xml::Reader;
use quick_xml::events::Event;

use super::theme::{ColorMapData, ThemeData, parse_color_from_empty, parse_color_from_start};
use crate::ir::Color;

/// The colours that take the place of black and white, read to the end of the
/// `a:duotone` whose start was just read.
pub(super) fn read_duotone(
    reader: &mut Reader<&[u8]>,
    theme: &ThemeData,
    color_map: &ColorMapData,
) -> Option<[Color; 2]> {
    let mut colors: Vec<Color> = Vec::with_capacity(2);
    loop {
        let color = match reader.read_event().ok()? {
            Event::Start(ref element) => {
                parse_color_from_start(reader, element, theme, color_map).color
            }
            Event::Empty(ref element) => parse_color_from_empty(element, theme, color_map).color,
            Event::End(ref element) if element.local_name().as_ref() == b"duotone" => break,
            Event::Eof => return None,
            _ => continue,
        };
        if colors.len() < 2 {
            colors.push(color?);
        }
    }
    colors.try_into().ok()
}

/// Colour a bitmap by its brightness, as a PNG. PowerPoint weighs the stored
/// channels as Rec. 709 does and mixes the two colours in sRGB.
pub(super) fn recolor(data: &[u8], [dark, light]: [Color; 2]) -> Option<Vec<u8>> {
    let mut picture = image::load_from_memory(data).ok()?.into_rgba8();
    for pixel in picture.pixels_mut() {
        let [red, green, blue, _] = pixel.0.map(f64::from);
        let share: f64 = (0.2126 * red + 0.7152 * green + 0.0722 * blue) / 255.0;
        let mix = |dark: u8, light: u8| {
            (f64::from(dark) + (f64::from(light) - f64::from(dark)) * share).round() as u8
        };
        pixel.0[0] = mix(dark.r, light.r);
        pixel.0[1] = mix(dark.g, light.g);
        pixel.0[2] = mix(dark.b, light.b);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(picture)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colours PowerPoint gave six patches between two duotone colours, as
    /// read off its resampled picture.
    #[test]
    fn brightness_picks_between_the_two_colours() {
        let patches: [([u8; 3], [u8; 3]); 6] = [
            ([0, 0, 0], [0x40, 0x20, 0x00]),
            ([255, 255, 255], [0xFF, 0xF0, 0xC0]),
            ([255, 0, 0], [0x66, 0x4B, 0x27]),
            ([0, 255, 0], [0xC6, 0xB4, 0x89]),
            ([0, 0, 255], [0x4A, 0x2F, 0x0D]),
            ([200, 100, 50], [0x9A, 0x7E, 0x57]),
        ];
        let picture = image::RgbImage::from_fn(6, 1, |x, _| image::Rgb(patches[x as usize].0));
        let mut out = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
        let colors = [Color::new(0x40, 0x20, 0), Color::new(0xFF, 0xF0, 0xC0)];
        let recolored = recolor(&out.into_inner(), colors).unwrap();
        let recolored = image::load_from_memory(&recolored).unwrap().into_rgb8();
        for (pixel, (_, expected)) in recolored.pixels().zip(patches) {
            for (channel, expected) in pixel.0.into_iter().zip(expected) {
                assert!(channel.abs_diff(expected) <= 4, "{pixel:?} {expected}");
            }
        }
    }
}
