//! Shared DrawingML primitives: scheme-color resolution, OOXML color
//! transforms (tint, shade, hue, sat, lum and so on), picture
//! transparency, and validation of raster media before it reaches the renderer.
//!
//! DrawingML color markup (`<a:srgbClr>`, `<a:schemeClr>`, `<a:sysClr>` with
//! nested transform children) is identical across pptx, docx, and xlsx parts.
//! This module holds the single implementation; format parsers supply their
//! own theme palette and alias map through [`SchemeColors`]. Raster picture
//! parts likewise share one sniff-and-decode validation path here.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::ir::{Color, DeclaredFontClass, ImageFormat, LineCap};
use crate::parser::xml_util::{get_attr_i64, get_attr_str, parse_hex_color};

#[path = "drawingml_colors.rs"]
mod colors;
pub(crate) use colors::{is_color, preset as preset_color};

/// Detect and fully decode a supported raster image.
///
/// OOXML relationship targets are only labels: a `.png` part can still hold
/// corrupt bytes or bytes in another supported format. Sniffing followed by a
/// complete decode keeps malformed media out of Typst while preserving the
/// payload's actual format for both PPTX and XLSX.
pub(crate) fn validated_raster_format(data: &[u8]) -> Option<ImageFormat> {
    let detected = image::guess_format(data).ok()?;
    let format = match detected {
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::Gif => ImageFormat::Gif,
        image::ImageFormat::Bmp => ImageFormat::Bmp,
        image::ImageFormat::Tiff => ImageFormat::Tiff,
        _ => return None,
    };
    image::load_from_memory_with_format(data, detected).ok()?;
    Some(format)
}

/// The end geometry an `a:ln/@cap` names, or `None` when the element states no
/// cap or names a value `ST_LineCap` does not define.
///
/// `None` and `flat` are the same rendered stroke — DrawingML's default is
/// `flat` — but they are different facts: an absent attribute lets a referenced
/// theme line decide, while `cap="flat"` overrides it. Chart lines and shape
/// outlines read the same attribute, so one mapping serves both (issues #1590,
/// #1682).
pub(crate) fn line_cap(element: &BytesStart<'_>) -> Option<LineCap> {
    match get_attr_str(element, b"cap").as_deref() {
        Some("flat") => Some(LineCap::Flat),
        Some("rnd") => Some(LineCap::Round),
        Some("sq") => Some(LineCap::Square),
        _ => None,
    }
}

/// A format-agnostic view of a theme's color scheme.
///
/// `aliases` carries format-specific scheme aliases, such as the pptx
/// `<p:clrMap>` or xlsx's implicit `bg`/`tx` mappings. Pass an empty map when
/// the format has no alias layer.
pub(crate) struct SchemeColors<'a> {
    pub(crate) colors: &'a HashMap<String, Color>,
    pub(crate) aliases: &'a HashMap<String, String>,
}

/// The `<a:clrScheme>` slot a background or text scheme name stands for when
/// nothing maps it onto one.
///
/// A theme names its slots `dk1`/`lt1`/`dk2`/`lt2`, while the parts that *use*
/// a colour name them `tx1`/`bg1`/`tx2`/`bg2`. PowerPoint bridges the two with
/// the slide master's `<p:clrMap>`, which is why [`SchemeColors::aliases`]
/// exists — but a workbook and a document carry no such part, and neither does
/// a chart part in any host, so for them the pairing is implicit and this is
/// where it lives (ECMA-376 §20.1.6.2).
///
/// Without it `<a:schemeClr val="tx1">` resolved to nothing, and every chart
/// frame and major gridline that names it fell back to the renderer's built-in
/// grey — RGB 134 against the RGB 217 the file asked for (issue #1145).
fn light_dark_slot_for(scheme_name: &str) -> Option<&'static str> {
    match scheme_name {
        "tx1" => Some("dk1"),
        "bg1" => Some("lt1"),
        "tx2" => Some("dk2"),
        "bg2" => Some("lt2"),
        _ => None,
    }
}

/// Resolve a scheme color name (e.g. `accent1`, `bg1`) against the theme.
///
/// The alias map is consulted first; if the aliased entry is missing, the raw
/// name is tried so a partially populated theme still resolves. Only once both
/// spellings have missed does the implicit [`light_dark_slot_for`] pairing
/// apply, so a declared map — including one that swaps the pair for a
/// light-on-dark master — always outranks it.
pub(crate) fn resolve_scheme_color(scheme: &SchemeColors<'_>, scheme_name: &str) -> Option<Color> {
    let mapped_name = scheme
        .aliases
        .get(scheme_name)
        .map(String::as_str)
        .unwrap_or(scheme_name);

    let named = |name: &str| -> Option<Color> { scheme.colors.get(name).copied() };

    named(mapped_name)
        .or_else(|| named(scheme_name))
        .or_else(|| light_dark_slot_for(mapped_name).and_then(named))
        .or_else(|| light_dark_slot_for(scheme_name).and_then(named))
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum ColorTransform {
    Tint(f64),
    Shade(f64),
    /// In degrees, as `HueOff` is.
    Hue(f64),
    HueMod(f64),
    HueOff(f64),
    Sat(f64),
    SatMod(f64),
    SatOff(f64),
    Lum(f64),
    LumMod(f64),
    LumOff(f64),
    /// Set, scale or shift the light of channel 0, 1 or 2.
    Channel(usize, ChannelChange),
    Complement,
    Inverse,
    Gray,
    Gamma,
    InverseGamma,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum ChannelChange {
    To(f64),
    By(f64),
    Plus(f64),
}

/// A parsed DrawingML color: the resolved RGB value plus an optional alpha.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ParsedColor {
    pub(crate) color: Option<Color>,
    pub(crate) alpha: Option<f64>,
}

fn parse_base_color(element: &BytesStart<'_>, scheme: &SchemeColors<'_>) -> Option<Color> {
    match element.local_name().as_ref() {
        b"srgbClr" => get_attr_str(element, b"val").and_then(|hex| parse_hex_color(&hex)),
        b"schemeClr" => {
            get_attr_str(element, b"val").and_then(|name| resolve_scheme_color(scheme, &name))
        }
        b"sysClr" => get_attr_str(element, b"lastClr").and_then(|hex| parse_hex_color(&hex)),
        b"prstClr" => get_attr_str(element, b"val").and_then(|name| colors::preset(&name)),
        b"scrgbClr" => colors::linear(element),
        b"hslClr" => colors::hsl(element),
        _ => None,
    }
}

pub(crate) fn parse_color_transform(element: &BytesStart<'_>) -> Option<ColorTransform> {
    let name = element.local_name();
    match name.as_ref() {
        b"comp" => return Some(ColorTransform::Complement),
        b"inv" => return Some(ColorTransform::Inverse),
        b"gray" => return Some(ColorTransform::Gray),
        b"gamma" => return Some(ColorTransform::Gamma),
        b"invGamma" => return Some(ColorTransform::InverseGamma),
        _ => {}
    }
    let raw_value = get_attr_i64(element, b"val")? as f64;
    // DrawingML stores hue angles in 1/60,000 degree units, unlike the
    // percentage scale everything else uses.
    let degrees = raw_value / 60_000.0;
    let share = raw_value / 100_000.0;
    Some(match name.as_ref() {
        b"tint" => ColorTransform::Tint(share),
        b"shade" => ColorTransform::Shade(share),
        b"hue" => ColorTransform::Hue(degrees),
        b"hueMod" => ColorTransform::HueMod(share),
        b"hueOff" => ColorTransform::HueOff(degrees),
        b"sat" => ColorTransform::Sat(share),
        b"satMod" => ColorTransform::SatMod(share),
        b"satOff" => ColorTransform::SatOff(share),
        b"lum" => ColorTransform::Lum(share),
        b"lumMod" => ColorTransform::LumMod(share),
        b"lumOff" => ColorTransform::LumOff(share),
        b"red" => ColorTransform::Channel(0, ChannelChange::To(share)),
        b"redMod" => ColorTransform::Channel(0, ChannelChange::By(share)),
        b"redOff" => ColorTransform::Channel(0, ChannelChange::Plus(share)),
        b"green" => ColorTransform::Channel(1, ChannelChange::To(share)),
        b"greenMod" => ColorTransform::Channel(1, ChannelChange::By(share)),
        b"greenOff" => ColorTransform::Channel(1, ChannelChange::Plus(share)),
        b"blue" => ColorTransform::Channel(2, ChannelChange::To(share)),
        b"blueMod" => ColorTransform::Channel(2, ChannelChange::By(share)),
        b"blueOff" => ColorTransform::Channel(2, ChannelChange::Plus(share)),
        _ => return None,
    })
}

/// The opacity after `a:alpha`, `a:alphaMod` or `a:alphaOff`, where it is
/// `alpha` before; as it was after any other element.
fn changed_alpha(element: &BytesStart<'_>, alpha: Option<f64>) -> Option<f64> {
    let share = || get_attr_i64(element, b"val").map(|value| value as f64 / 100_000.0);
    let before = alpha.unwrap_or(1.0);
    match element.local_name().as_ref() {
        b"alpha" => share(),
        b"alphaMod" => share().map_or(alpha, |share| Some((before * share).clamp(0.0, 1.0))),
        b"alphaOff" => share().map_or(alpha, |share| Some((before + share).clamp(0.0, 1.0))),
        _ => alpha,
    }
}

/// Decode one 0-255 sRGB channel to linear light.
///
/// `a:shade` scales light, not the encoded byte. Halving the byte of `#4472C4`
/// gives `#223962`, where PowerPoint renders `#2F528F` — the value this curve
/// reproduces on all three channels (issue #667).
fn srgb_channel_to_linear(channel: f64) -> f64 {
    let normalized: f64 = channel / 255.0;
    if normalized <= 0.040_45 {
        normalized / 12.92
    } else {
        ((normalized + 0.055) / 1.055).powf(2.4)
    }
}

/// Re-encode linear light as a 0-255 sRGB channel, inverting
/// [`srgb_channel_to_linear`].
fn linear_to_srgb_channel(linear: f64) -> f64 {
    let encoded: f64 = if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    encoded * 255.0
}

/// Apply colour transforms one after another, as Office does: a tint before
/// `lumMod` is not a tint after it. Only the result is rounded to whole
/// channels, and every step leaves them within their range.
pub(crate) fn apply_color_transforms(color: Color, transforms: &[ColorTransform]) -> Color {
    let mut rgb: [f64; 3] = [color.r, color.g, color.b].map(f64::from);
    for transform in transforms {
        rgb = match *transform {
            // Tint and shade work in linear light. Blending encoded sRGB bytes
            // makes tints too dark; the rectangle probe covers both theme and
            // direct colors, and PowerPoint's shade uses this curve (#667).
            ColorTransform::Tint(t) => {
                rgb.map(|c| linear_to_srgb_channel(1.0 - t + srgb_channel_to_linear(c) * t))
            }
            ColorTransform::Shade(s) => {
                rgb.map(|c| linear_to_srgb_channel(srgb_channel_to_linear(c) * s))
            }
            ColorTransform::Channel(channel, change) => {
                let mut changed = rgb;
                if let Some(value) = changed.get_mut(channel) {
                    let light = srgb_channel_to_linear(*value);
                    let light = match change {
                        ChannelChange::To(share) => share,
                        ChannelChange::By(share) => light * share,
                        ChannelChange::Plus(share) => light + share,
                    };
                    *value = linear_to_srgb_channel(light);
                }
                changed
            }
            ColorTransform::Inverse => {
                rgb.map(|c| linear_to_srgb_channel(1.0 - srgb_channel_to_linear(c)))
            }
            // Brightness is weighed in encoded bytes here, not in light.
            ColorTransform::Gray => [0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]; 3],
            // Between these two, tint and shade work on encoded bytes.
            ColorTransform::Gamma => rgb.map(|c| linear_to_srgb_channel(c / 255.0)),
            ColorTransform::InverseGamma => rgb.map(|c| srgb_channel_to_linear(c) * 255.0),
            _ => {
                let [red, green, blue] = rgb;
                let (mut hue, mut saturation, mut lightness) =
                    channels_to_hsl(red / 255.0, green / 255.0, blue / 255.0);
                match *transform {
                    ColorTransform::Hue(value) => hue = value.rem_euclid(360.0),
                    ColorTransform::HueMod(value) => hue = (hue * value).rem_euclid(360.0),
                    ColorTransform::HueOff(value) => hue = (hue + value).rem_euclid(360.0),
                    ColorTransform::Complement => hue = (hue + 180.0).rem_euclid(360.0),
                    ColorTransform::Sat(value) => saturation = value,
                    // Saturation may pass full: PowerPoint paints #00ADDC with
                    // `shade` 94% and `satMod` 135% as #00BDFB, clipping the
                    // channels and not the saturation.
                    ColorTransform::SatMod(value) => saturation *= value,
                    // Below none it is the colour across the wheel.
                    ColorTransform::SatOff(value) => saturation += value,
                    ColorTransform::Lum(value) => lightness = value.clamp(0.0, 1.0),
                    ColorTransform::LumMod(value) => {
                        lightness = (lightness * value).clamp(0.0, 1.0)
                    }
                    ColorTransform::LumOff(value) => {
                        lightness = (lightness + value).clamp(0.0, 1.0)
                    }
                    _ => {}
                }
                hsl_to_channels(hue, saturation, lightness)
            }
        }
        .map(|c| c.clamp(0.0, 255.0));
    }
    let [red, green, blue] = rgb.map(|c| c.round() as u8);
    Color::new(red, green, blue)
}

/// Parse a self-closing color element (no transform children possible).
pub(crate) fn parse_color_from_empty(
    element: &BytesStart<'_>,
    scheme: &SchemeColors<'_>,
) -> ParsedColor {
    ParsedColor {
        color: parse_base_color(element, scheme),
        alpha: None,
    }
}

/// Parse a color element with children, consuming events through its end tag
/// and applying any nested transforms.
pub(crate) fn parse_color_from_start(
    reader: &mut Reader<&[u8]>,
    element: &BytesStart<'_>,
    scheme: &SchemeColors<'_>,
) -> ParsedColor {
    let base_color = parse_base_color(element, scheme);
    let mut transforms: Vec<ColorTransform> = Vec::new();
    let mut alpha: Option<f64> = None;
    let mut depth: usize = 1;

    while depth > 0 {
        match reader.read_event() {
            Ok(Event::Start(ref child)) => {
                depth += 1;
                if let Some(transform) = parse_color_transform(child) {
                    transforms.push(transform);
                } else {
                    alpha = changed_alpha(child, alpha);
                }
            }
            Ok(Event::Empty(ref child)) => {
                if let Some(transform) = parse_color_transform(child) {
                    transforms.push(transform);
                } else {
                    alpha = changed_alpha(child, alpha);
                }
            }
            Ok(Event::End(_)) => {
                depth -= 1;
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    let color = base_color.map(|base| apply_color_transforms(base, &transforms));

    ParsedColor { color, alpha }
}

/// Hue in degrees, saturation and lightness of channels from 0 to 1. A grey has
/// no hue: not a number.
fn channels_to_hsl(red: f64, green: f64, blue: f64) -> (f64, f64, f64) {
    let max = red.max(green.max(blue));
    let min = red.min(green.min(blue));
    let delta = max - min;
    let lightness = (max + min) / 2.0;

    if delta == 0.0 {
        return (f64::NAN, 0.0, lightness);
    }

    let saturation = delta / (1.0 - (2.0 * lightness - 1.0).abs());
    let hue_sector = if max == red {
        ((green - blue) / delta).rem_euclid(6.0)
    } else if max == green {
        ((blue - red) / delta) + 2.0
    } else {
        ((red - green) / delta) + 4.0
    };

    (60.0 * hue_sector, saturation, lightness)
}

fn hsl_to_rgb(hue: f64, saturation: f64, lightness: f64) -> Color {
    let [red, green, blue] =
        hsl_to_channels(hue, saturation, lightness).map(|c| c.clamp(0.0, 255.0).round() as u8);
    Color::new(red, green, blue)
}

/// The channels from 0 to 255, out of range where the saturation is. Office
/// turns a grey that is given saturation orange, by a hue out of range too.
fn hsl_to_channels(hue: f64, saturation: f64, lightness: f64) -> [f64; 3] {
    if saturation == 0.0 {
        return [lightness * 255.0; 3];
    }

    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    if hue.is_nan() {
        let least = lightness - chroma / 2.0;
        return [chroma, 0.0, -2.0 * chroma].map(|part| (least + part) * 255.0);
    }
    let hue_prime = hue / 60.0;
    let secondary = chroma * (1.0 - ((hue_prime.rem_euclid(2.0)) - 1.0).abs());
    let match_lightness = lightness - chroma / 2.0;

    let (red, green, blue) = match hue_prime {
        h if (0.0..1.0).contains(&h) => (chroma, secondary, 0.0),
        h if (1.0..2.0).contains(&h) => (secondary, chroma, 0.0),
        h if (2.0..3.0).contains(&h) => (0.0, chroma, secondary),
        h if (3.0..4.0).contains(&h) => (0.0, secondary, chroma),
        h if (4.0..5.0).contains(&h) => (secondary, 0.0, chroma),
        _ => (chroma, 0.0, secondary),
    };

    [red, green, blue].map(|value| (value + match_lightness) * 255.0)
}

/// Scheme slot names defined by `<a:clrScheme>`.
const CLR_SCHEME_SLOTS: &[&str] = &[
    "dk1", "dk2", "lt1", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

/// `accent1`..`accent6` of a parsed theme palette, in order.
///
/// A chart series that states no fill of its own takes its colour from this
/// list. The result is empty unless all six are present, so a partial theme
/// leaves the renderer on its built-in palette rather than cycling through a
/// short list and repeating colours the file never named (issue #670).
pub(crate) fn theme_accent_palette(colors: &HashMap<String, Color>) -> Vec<Color> {
    let accents: Vec<Color> = (1..=6)
        .filter_map(|index| colors.get(&format!("accent{index}")).copied())
        .collect();
    if accents.len() == 6 {
        accents
    } else {
        Vec::new()
    }
}

/// Read `<a:alphaModFix amt>` as a 0.0-1.0 transparency factor.
///
/// `amt` is a percentage in thousandths of a percent, so the `amt="70000"`
/// Excel and PowerPoint both write means "draw this picture at 70% strength".
pub(crate) fn parse_alpha_mod_fix(element: &BytesStart<'_>) -> Option<f64> {
    get_attr_i64(element, b"amt").map(|amount| (amount as f64 / 100_000.0).clamp(0.0, 1.0))
}

/// Multiply the image's alpha channel by `alpha` and re-encode as PNG.
///
/// Typst has no per-image opacity and background-overlay tricks break on
/// non-white fills, so `<a:alphaModFix>` is baked into the pixels instead.
/// Returns `None` for anything the image decoder cannot read — an SVG, or a
/// metafile already converted to one — leaving the caller on the original
/// bytes.
pub(crate) fn apply_image_alpha(data: &[u8], alpha: f64) -> Option<(Vec<u8>, ImageFormat)> {
    let decoded = crate::render::load_picture(data)?;
    let mut rgba = decoded.into_rgba8();
    for pixel in rgba.pixels_mut() {
        pixel[3] = (f64::from(pixel[3]) * alpha).round().clamp(0.0, 255.0) as u8;
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rgba)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some((out.into_inner(), ImageFormat::Png))
}

/// A blip's `<a:clrChange>`: every pixel of the `from` colour is drawn as
/// `to`, whose alpha (0-255) is usually 0, making that colour transparent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ImageColorChange {
    pub(crate) from: Color,
    pub(crate) to: Color,
    pub(crate) to_alpha: u8,
}

/// The RGB of a DrawingML colour element Excel writes inside `a:clrFrom` and
/// `a:clrTo`: `a:srgbClr`, `a:sysClr` (its `lastClr`), or `a:prstClr` with
/// one of the basic preset names. Scheme colours need the theme and are not
/// read here.
pub(crate) fn plain_color_element(element: &BytesStart<'_>) -> Option<Color> {
    match element.local_name().as_ref() {
        b"srgbClr" => get_attr_str(element, b"val").and_then(|hex| parse_hex_color(&hex)),
        b"sysClr" => get_attr_str(element, b"lastClr").and_then(|hex| parse_hex_color(&hex)),
        b"prstClr" => {
            let (r, g, b) = match get_attr_str(element, b"val")?.as_str() {
                "black" => (0, 0, 0),
                "white" => (255, 255, 255),
                "red" => (255, 0, 0),
                "lime" => (0, 255, 0),
                "green" => (0, 128, 0),
                "blue" => (0, 0, 255),
                "yellow" => (255, 255, 0),
                "cyan" | "aqua" => (0, 255, 255),
                "magenta" | "fuchsia" => (255, 0, 255),
                "gray" | "grey" => (128, 128, 128),
                "silver" => (192, 192, 192),
                _ => return None,
            };
            Some(Color::new(r, g, b))
        }
        _ => None,
    }
}

/// Draw every pixel of `change.from`'s colour as `change.to`, and re-encode
/// as PNG, the way Office applies a picture's `<a:clrChange>` (commonly
/// "set transparent colour"). An image the decoder cannot read is `None`.
pub(crate) fn apply_image_color_change(
    data: &[u8],
    change: ImageColorChange,
) -> Option<(Vec<u8>, ImageFormat)> {
    let decoded = crate::render::load_picture(data)?;
    let mut rgba = decoded.into_rgba8();
    let from = [change.from.r, change.from.g, change.from.b];
    for pixel in rgba.pixels_mut() {
        if pixel.0[0..3] == from {
            *pixel = image::Rgba([change.to.r, change.to.g, change.to.b, change.to_alpha]);
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rgba)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some((out.into_inner(), ImageFormat::Png))
}

/// Convert an image's RGB channels to luma while leaving alpha unchanged.
///
/// DrawingML's `<a:grayscl>` effect has no direct equivalent in Typst, so it
/// is baked into supported raster assets. Unsupported image data is left to
/// the caller unchanged, matching the alpha-effect fallback above.
pub(crate) fn apply_image_grayscale(data: &[u8]) -> Option<(Vec<u8>, ImageFormat)> {
    let decoded = crate::render::load_picture(data)?;
    let mut rgba = decoded.into_rgba8();
    for pixel in rgba.pixels_mut() {
        let red = f64::from(pixel[0]);
        let green = f64::from(pixel[1]);
        let blue = f64::from(pixel[2]);
        // As PowerPoint weighs the stored channels: pure red becomes 54.
        let luma = (0.2126 * red + 0.7152 * green + 0.0722 * blue).round() as u8;
        pixel[0] = luma;
        pixel[1] = luma;
        pixel[2] = luma;
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rgba)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some((out.into_inner(), ImageFormat::Png))
}

fn theme_color_element(element: &BytesStart<'_>) -> Option<Color> {
    match element.local_name().as_ref() {
        b"srgbClr" => get_attr_str(element, b"val").and_then(|hex| parse_hex_color(&hex)),
        b"sysClr" => get_attr_str(element, b"lastClr").and_then(|hex| parse_hex_color(&hex)),
        _ => None,
    }
}

/// Enter a direct child, skipping siblings and their entire subtrees.
fn enter_theme_child(reader: &mut Reader<&[u8]>, child: &[u8]) -> bool {
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.local_name().as_ref() == child => return true,
            Ok(Event::Start(e)) => {
                if reader.read_to_end(e.name()).is_err() {
                    return false;
                }
            }
            Ok(Event::End(_) | Event::Eof) | Err(_) => return false,
            _ => {}
        }
    }
}

/// Only `themeElements/clrScheme` supplies the active palette. Alternatives in
/// `extraClrSchemeLst` repeat the same slot names, even for missing slots (#2508).
pub(crate) fn parse_theme_color_scheme(xml: &str) -> HashMap<String, Color> {
    let mut colors = HashMap::new();
    let mut reader = Reader::from_str(xml);
    for tag in [b"theme".as_slice(), b"themeElements", b"clrScheme"] {
        if !enter_theme_child(&mut reader, tag) {
            return colors;
        }
    }

    let mut current_slot = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if current_slot.is_none() => {
                let local = e.local_name();
                current_slot = CLR_SCHEME_SLOTS
                    .iter()
                    .copied()
                    .find(|slot| slot.as_bytes() == local.as_ref());
                if current_slot.is_none() && reader.read_to_end(e.name()).is_err() {
                    break;
                }
            }
            Ok(Event::Start(e) | Event::Empty(e)) => {
                if let Some(slot) = current_slot
                    && let Some(color) = theme_color_element(&e)
                {
                    colors.insert(slot.to_owned(), color);
                }
            }
            Ok(Event::End(e)) => {
                if e.local_name().as_ref() == b"clrScheme" {
                    break;
                }
                if current_slot.is_some_and(|slot| slot.as_bytes() == e.local_name().as_ref()) {
                    current_slot = None;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    colors
}

/// The Latin typefaces a theme part's `<a:fontScheme>` declares. A slot the
/// theme leaves empty stays `None`, because DrawingML spells "inherit" as an
/// empty `typeface` and an empty family would select nothing.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct ThemeFontScheme {
    pub(crate) major_latin: Option<String>,
    pub(crate) minor_latin: Option<String>,
}

impl ThemeFontScheme {
    /// Resolve the chart default and explicit axis typefaces using its package theme.
    /// An absent axis declaration keeps inheriting the resolved chart default.
    pub(crate) fn resolve_chart_text_fonts(&self, chart: &mut crate::ir::Chart) {
        chart.text_font_family =
            self.resolve_chart_text_typeface(chart.text_font_family.as_deref());
        for family in part_typefaces_mut(chart) {
            *family = family
                .as_deref()
                .and_then(|declared| self.resolve_typeface(declared));
        }
    }

    /// Resolve a DrawingML `typeface` attribute. The placeholders `+mj-lt`
    /// and `+mn-lt` name this scheme's major and minor Latin fonts; any
    /// other value is a literal family name.
    pub(crate) fn resolve_typeface(&self, typeface: &str) -> Option<String> {
        match typeface {
            "" => None,
            "+mj-lt" => self.major_latin.clone(),
            "+mn-lt" => self.minor_latin.clone(),
            literal => Some(literal.to_string()),
        }
    }

    /// The face a chart sets its strings in, given whatever its
    /// `c:chartSpace/c:txPr` declared.
    ///
    /// Chart text is body text, so a chart that names nothing lands where an
    /// explicit `+mn-lt` would: the theme's minor font. Without this the text
    /// fell through to the engine's own default, which is a serif face that
    /// appears nowhere else in the document (issue #668).
    pub(crate) fn resolve_chart_text_typeface(&self, declared: Option<&str>) -> Option<String> {
        match declared {
            Some(typeface) => self.resolve_typeface(typeface),
            None => self.minor_latin.clone(),
        }
    }
}

/// The typefaces the parts of a chart state for themselves.
pub(crate) fn part_typefaces_mut(
    chart: &mut crate::ir::Chart,
) -> impl Iterator<Item = &mut Option<String>> {
    let secondary_axis_family: Option<&mut Option<String>> = chart
        .secondary_value_axis
        .as_mut()
        .map(|axis| &mut axis.text_font_family);
    let label_faces = chart.series.iter_mut().flat_map(|series| {
        let labels = &mut series.data_labels;
        let points = labels.points.iter_mut();
        series
            .trendlines
            .iter_mut()
            .map(|trend| &mut trend.label.typeface)
            .chain([&mut labels.typeface])
            .chain(points.filter_map(|point| Some(&mut point.look.as_mut()?.typeface)))
    });
    let details: &mut crate::ir::ChartAxisDetails = &mut chart.axis_details;
    let unit_faces = (details.value_unit.iter_mut())
        .chain(details.x_axis_unit.iter_mut())
        .chain(details.secondary_value_unit.iter_mut())
        .map(|unit| &mut unit.label_typeface);
    let typefaces: &mut crate::ir::ChartTypefaces = &mut details.typefaces;
    [
        &mut chart.category_axis_text_font_family,
        &mut chart.value_axis_text_font_family,
        &mut typefaces.title,
        &mut typefaces.category_title,
        &mut typefaces.value_title,
        &mut typefaces.secondary_value_title,
        &mut typefaces.legend,
        &mut typefaces.data_table,
    ]
    .into_iter()
    .chain(label_faces)
    .chain(secondary_axis_family)
    .chain(unit_faces)
}

/// Parse just the `<a:fontScheme>` Latin typefaces out of a theme part
/// (`theme1.xml`).
pub(crate) fn parse_theme_font_scheme(xml: &str) -> ThemeFontScheme {
    let mut fonts = ThemeFontScheme::default();
    let mut reader = Reader::from_str(xml);
    let mut in_major: bool = false;
    let mut in_minor: bool = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"majorFont" => in_major = true,
                b"minorFont" => in_minor = true,
                _ => {}
            },
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"majorFont" => in_major = false,
                b"minorFont" => in_minor = false,
                _ => {}
            },
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"latin" => {
                let typeface: Option<String> =
                    get_attr_str(e, b"typeface").filter(|typeface| !typeface.is_empty());
                // Only a slot's first `<a:latin>` is its Latin face; the
                // script-specific `<a:font>` entries that follow are not.
                if in_major {
                    fonts.major_latin = fonts.major_latin.take().or(typeface);
                } else if in_minor {
                    fonts.minor_latin = fonts.minor_latin.take().or(typeface);
                }
                // Both first matches are final. Some themes append hundreds of palettes.
                if fonts.major_latin.is_some() && fonts.minor_latin.is_some() {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    fonts
}

#[cfg(test)]
#[path = "drawingml_tests.rs"]
mod tests;

/// Classify a face from `@pitchFamily` and `@panose` (issue #891).
///
/// `pitchFamily`'s high nibble is the family — 1 roman, 2 swiss, 3 modern —
/// and is checked first because it states the class outright. PANOSE digit 2
/// is the serif style, where 11..13 are the sans variants and 15 is rounded
/// sans (Calibri's `020F…`); 2..10 are the serif ones. Digit 1 must be 02,
/// Latin Text, for digit 2 to carry that meaning at all.
pub(crate) fn declared_font_class(
    panose: Option<&str>,
    pitch_family: Option<&str>,
) -> Option<DeclaredFontClass> {
    if let Some(value) = pitch_family.and_then(|raw| raw.trim().parse::<u8>().ok()) {
        match value >> 4 {
            1 => return Some(DeclaredFontClass::Serif),
            2 => return Some(DeclaredFontClass::SansSerif),
            3 => return Some(DeclaredFontClass::Monospace),
            _ => {}
        }
    }
    let panose = panose?.trim();
    if panose.len() < 4 || u8::from_str_radix(&panose[0..2], 16).ok()? != 2 {
        return None;
    }
    match u8::from_str_radix(&panose[2..4], 16).ok()? {
        11..=13 | 15 => Some(DeclaredFontClass::SansSerif),
        2..=10 => Some(DeclaredFontClass::Serif),
        _ => None,
    }
}

/// Collect every `<a:latin>` in a part that states its family class.
///
/// One sweep per part beats threading the attributes through each of the ten
/// places a run's typeface is read, and the answer is the same: a family's
/// class does not vary by where it is named.
pub(crate) fn scan_declared_font_classes(xml: &str, out: &mut HashMap<String, DeclaredFontClass>) {
    let mut reader: Reader<&[u8]> = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"latin" =>
            {
                let Some(typeface) = get_attr_str(e, b"typeface") else {
                    continue;
                };
                // `+mn-lt`/`+mj-lt` name the theme's slot, not a face.
                if typeface.starts_with('+') || typeface.trim().is_empty() {
                    continue;
                }
                if let Some(class) = declared_font_class(
                    get_attr_str(e, b"panose").as_deref(),
                    get_attr_str(e, b"pitchFamily").as_deref(),
                ) {
                    out.entry(typeface.trim().to_ascii_lowercase())
                        .or_insert(class);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
}
