//! Pictures recoloured between two colours (`a:blip/a:duotone`), made
//! brighter or given contrast (`a:lum`), or cut to black and white
//! (`a:biLevel`).

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::theme::{ColorMapData, ThemeData, parse_color_from_empty, parse_color_from_start};
use crate::ir::Color;
use crate::parser::xml_util::get_attr_i64;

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

/// The brightness Office takes a pixel for: Rec. 709's weights on the stored
/// channels, 0 to 255.
fn brightness([red, green, blue, _]: [f64; 4]) -> f64 {
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

fn png(picture: image::RgbaImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(picture)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some(out.into_inner())
}

/// `a:lum` and `a:biLevel`, as shares of 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PictureTones {
    bright: f64,
    contrast: f64,
    /// Pixels at least this bright turn white, the others black.
    threshold: Option<f64>,
}

impl PictureTones {
    pub(super) fn read(&mut self, element: &BytesStart<'_>) {
        let share = |name: &[u8]| {
            get_attr_i64(element, name).map(|value| (value as f64 / 100_000.0).clamp(-1.0, 1.0))
        };
        if element.local_name().as_ref() == b"biLevel" {
            self.threshold = share(b"thresh");
        } else {
            self.bright = share(b"bright").unwrap_or(0.0);
            self.contrast = share(b"contrast").unwrap_or(0.0);
        }
    }

    /// What becomes of one opaque colour.
    fn of_color(self, color: Color) -> Color {
        let mut channels = [color.r, color.g, color.b].map(f64::from);
        if let Some(threshold) = self.threshold {
            let [r, g, b] = channels;
            channels = [if brightness([r, g, b, 0.0]) >= threshold * 255.0 {
                255.0
            } else {
                0.0
            }; 3];
        }
        let (slope, shift) = self.line();
        let [r, g, b] =
            channels.map(|channel| (channel * slope + shift).clamp(0.0, 255.0).round() as u8);
        Color::new(r, g, b)
    }

    /// The recoloured SVG picture, or `None` when there is nothing to do.
    pub(super) fn apply_to_svg(self, svg: &[u8]) -> Option<Vec<u8>> {
        if self == Self::default() {
            return None;
        }
        crate::parser::svg_colors::map_colors(svg, |color| Some(self.of_color(color)))
    }

    /// How steeply a channel rises, and where it starts.
    fn line(self) -> (f64, f64) {
        // Read off PowerPoint's own output for twelve pairs: contrast turns
        // each channel about the middle, and widens the brightness with it.
        let slope: f64 = if self.contrast > 0.0 {
            1.0 / (1.0 - self.contrast).max(1e-3)
        } else {
            1.0 + self.contrast
        };
        let shift: f64 = 127.5 * (1.0 - slope) + 255.0 * self.bright * (1.0 + slope) / 2.0;
        (slope, shift)
    }

    /// The recoloured bitmap as a PNG, or `None` when there is nothing to do.
    pub(super) fn apply(self, data: &[u8]) -> Option<Vec<u8>> {
        if self == Self::default() {
            return None;
        }
        let (slope, shift) = self.line();
        let mut picture = crate::render::load_picture(data)?.into_rgba8();
        for pixel in picture.pixels_mut() {
            if let Some(threshold) = self.threshold {
                let white: bool = brightness(pixel.0.map(f64::from)) >= threshold * 255.0;
                pixel.0[..3].fill(if white { 255 } else { 0 });
            }
            if (self.bright, self.contrast) == (0.0, 0.0) {
                continue;
            }
            // PowerPoint leaves the colours scaled by their opacity, so that
            // see-through edges come out darker.
            let opacity: f64 = f64::from(pixel.0[3]) / 255.0;
            for channel in &mut pixel.0[..3] {
                let toned: f64 = (f64::from(*channel) * slope + shift).clamp(0.0, 255.0);
                *channel = (toned * opacity).round() as u8;
            }
        }
        png(picture)
    }
}

/// What a duotone makes of one colour: PowerPoint weighs the stored channels as
/// Rec. 709 does and mixes the two colours in sRGB.
fn duotone(color: Color, [dark, light]: [Color; 2]) -> Color {
    let share: f64 = brightness([color.r, color.g, color.b, 0].map(f64::from)) / 255.0;
    let mix = |dark: u8, light: u8| {
        (f64::from(dark) + (f64::from(light) - f64::from(dark)) * share).round() as u8
    };
    Color::new(
        mix(dark.r, light.r),
        mix(dark.g, light.g),
        mix(dark.b, light.b),
    )
}

/// Colour a bitmap by its brightness, as a PNG.
pub(super) fn recolor(data: &[u8], colors: [Color; 2]) -> Option<Vec<u8>> {
    let mut picture = crate::render::load_picture(data)?.into_rgba8();
    for pixel in picture.pixels_mut() {
        let [r, g, b, _] = pixel.0;
        let color: Color = duotone(Color::new(r, g, b), colors);
        pixel.0[..3].copy_from_slice(&[color.r, color.g, color.b]);
    }
    png(picture)
}

/// Colour an SVG picture likewise, a converted metafile too.
pub(super) fn recolor_svg(svg: &[u8], colors: [Color; 2]) -> Option<Vec<u8>> {
    crate::parser::svg_colors::map_colors(svg, |color| Some(duotone(color, colors)))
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

    fn toned(tones: PictureTones, colors: &[[u8; 3]]) -> Vec<[u8; 3]> {
        let picture = image::RgbImage::from_fn(colors.len() as u32, 1, |x, _| {
            image::Rgb(colors[x as usize])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
        let recolored = tones.apply(&out.into_inner()).unwrap();
        let recolored = image::load_from_memory(&recolored).unwrap().into_rgb8();
        recolored.pixels().map(|pixel| pixel.0).collect()
    }

    /// What PowerPoint made of black, 136, white and a red, for each pair of
    /// brightness and contrast.
    #[test]
    fn brightness_and_contrast_are_powerpoints() {
        let cases: [(f64, f64, [u8; 3]); 9] = [
            (0.2, 0.0, [51, 187, 255]),
            (-0.6, 0.0, [0, 0, 101]),
            (0.0, 0.2, [0, 138, 255]),
            (0.0, -0.2, [25, 134, 229]),
            (0.0, 0.7, [0, 155, 255]),
            (0.0, -0.7, [89, 130, 165]),
            (0.7, -0.7, [205, 246, 255]),
            (0.4, 0.4, [50, 255, 255]),
            (-0.3, -0.4, [0, 71, 142]),
        ];
        for (bright, contrast, expected) in cases {
            let tones = PictureTones {
                bright,
                contrast,
                threshold: None,
            };
            let got = toned(tones, &[[0; 3], [136; 3], [255; 3], [255, 0, 0]]);
            for (got, expected) in got.iter().zip(expected) {
                assert!(
                    got[0].abs_diff(expected) <= 1,
                    "{bright} {contrast} {got:?}"
                );
            }
            assert!(got[3][0].abs_diff(expected[2]) <= 1 && got[3][1].abs_diff(expected[0]) <= 1);
        }
    }

    #[test]
    fn two_levels_split_at_the_threshold() {
        let tones = PictureTones {
            threshold: Some(0.75),
            ..PictureTones::default()
        };
        let got = toned(tones, &[[187; 3], [204; 3], [255, 0, 0], [0, 255, 128]]);
        assert_eq!(got, [[0; 3], [255; 3], [0; 3], [255; 3]]);
    }

    #[test]
    fn odd_values_neither_fail_nor_change_an_untouched_picture() {
        assert_eq!(PictureTones::default().apply(b""), None);
        let mut tones = PictureTones::default();
        for (name, value) in [("bright", i64::MAX), ("contrast", i64::MIN)] {
            let mut element = BytesStart::new("a:lum");
            element.push_attribute((name, value.to_string().as_str()));
            tones.read(&element);
            assert_eq!(tones.apply(b"not a picture"), None);
            toned(tones, &[[10, 20, 30]]);
        }
    }

    /// PowerPoint's picture: 205 where opaque, 78 on average at some 40%.
    #[test]
    fn brightness_darkens_see_through_edges() {
        let picture = image::RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, 0, 102]));
        let mut out = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
        let tones = PictureTones {
            bright: 0.7,
            contrast: -0.7,
            threshold: None,
        };
        let toned = tones.apply(&out.into_inner()).unwrap();
        let toned = image::load_from_memory(&toned).unwrap().into_rgba8();
        assert_eq!(toned.get_pixel(0, 0).0, [82, 82, 82, 102]);
    }
}
