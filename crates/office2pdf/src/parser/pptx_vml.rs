//! The legacy VML drawing of a slide part.
//!
//! PowerPoint 2007 wrote an OLE object's or a control's preview picture only
//! here, named by the `spid` of the `p:oleObj` or `p:control`; slide show ink
//! annotations live here and nowhere else.

use quick_xml::NsReader;
use quick_xml::events::{BytesStart, Event};

use super::*;
use crate::parser::xml_util::parse_hex_color;

/// Shapes read from one drawing part.
const MAX_SHAPES: usize = 4096;
/// An ink path's numbers read from one shape.
const MAX_PATH_NUMBERS: usize = 1 << 20;

/// What a VML shape says of the picture it frames.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct VmlFrame {
    /// `[left, top, width, height]` in points.
    pub(super) bounds: Option<[f64; 4]>,
    pub(super) stroke: Option<BorderSide>,
}

#[derive(Debug, Default)]
pub(super) struct VmlShape {
    /// The shape's id, reduced to its number as [`shape_key`] does.
    pub(super) key: String,
    pub(super) bounds: Option<[f64; 4]>,
    /// The picture's relationship id in the drawing's own relationships.
    pub(super) image: Option<String>,
    stroked: Option<bool>,
    stroke_color: Option<Color>,
    stroke_width: Option<f64>,
    origin: (f64, f64),
    size: Option<(f64, f64)>,
    path: String,
    is_ink: bool,
}

impl VmlShape {
    pub(super) fn frame(&self) -> VmlFrame {
        // The picture shape type these use is not stroked by itself.
        let stroke = (self.stroked == Some(true)).then(|| BorderSide {
            width: self.stroke_width.unwrap_or(0.75),
            color: self.stroke_color.unwrap_or_else(Color::black),
            style: BorderLineStyle::Solid,
            join: LineJoin::default(),
            cap: LineCap::default(),
        });
        VmlFrame {
            bounds: self.bounds,
            stroke,
        }
    }

    /// An ink annotation as a picture of its strokes.
    fn ink_element(&self) -> Option<FixedElement> {
        let [x, y, width, height] = self.bounds?;
        let (size_x, size_y) = self.size?;
        if !self.is_ink || !(width > 0.0 && height > 0.0 && size_x > 0.0 && size_y > 0.0) {
            return None;
        }
        let stroke_width = self.stroke_width.unwrap_or(0.75);
        let path = svg_path(&self.path, self.origin, (width / size_x, height / size_y))?;
        let color = self.stroke_color.unwrap_or_else(Color::black);
        // The strokes' own width reaches past the shape's box.
        let margin = stroke_width.clamp(0.0, 1000.0);
        let (width, height) = (width + 2.0 * margin, height + 2.0 * margin);
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {width} {height}\">\
             <path d=\"{path}\" fill=\"none\" stroke=\"#{:02x}{:02x}{:02x}\" \
             stroke-width=\"{stroke_width}\" stroke-linecap=\"round\" \
             stroke-linejoin=\"round\"/></svg>",
            -margin, -margin, color.r, color.g, color.b
        );
        Some(FixedElement {
            x: x - margin,
            y: y - margin,
            width,
            height,
            kind: FixedElementKind::Image(ImageData {
                data: svg.into_bytes().into(),
                format: ImageFormat::Svg,
                rotation_deg: None,
                flip_h: false,
                flip_v: false,
                width: Some(width),
                height: Some(height),
                crop: None,
                stroke: None,
                alignment: None,
                stroke_outline: None,
                clip_shape: None,
                fill_rect: None,
                shadow: None,
                paragraph_spacing: None,
                paragraph_indent: None,
            }),
        })
    }
}

/// The key a picture of shape `spid` is filed under among a part's images:
/// `1026` and `_x0000_s1026` name the same shape.
pub(super) fn shape_key(spid: &str) -> String {
    format!("vml:{}", spid.strip_prefix("_x0000_s").unwrap_or(spid))
}

/// The shapes of a VML drawing. A part that stops being XML keeps what came
/// before.
pub(super) fn parse_shapes(xml: &str) -> Vec<VmlShape> {
    let mut reader = NsReader::from_str(xml);
    reader.config_mut().check_end_names = false;
    let mut shapes: Vec<VmlShape> = Vec::new();
    let mut inside = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref element)) => match element.local_name().as_ref() {
                b"shape" | b"rect" => {
                    if shapes.len() == MAX_SHAPES {
                        break;
                    }
                    inside = true;
                    shapes.push(read_shape(element));
                }
                _ if inside => read_child(element, shapes.last_mut()),
                _ => {}
            },
            Ok(Event::Empty(ref element)) if inside => read_child(element, shapes.last_mut()),
            Ok(Event::End(ref element))
                if matches!(element.local_name().as_ref(), b"shape" | b"rect") =>
            {
                inside = false;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    shapes
}

/// The ink annotations drawn over the slide.
pub(super) fn ink_elements<R: Read + std::io::Seek>(
    slide_path: &str,
    archive: &mut ZipArchive<R>,
) -> Vec<FixedElement> {
    package::vml_parts(slide_path, archive)
        .iter()
        .flat_map(|(_, xml)| parse_shapes(xml))
        .filter_map(|shape| shape.ink_element())
        .collect()
}

fn read_shape(element: &BytesStart<'_>) -> VmlShape {
    let text = |name: &[u8]| get_attr_str(element, name);
    let pair = |name: &[u8]| {
        let value = text(name)?;
        let (x, y) = value.split_once(',')?;
        Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
    };
    let mut bounds = [None; 4];
    for declaration in text(b"style").unwrap_or_default().split(';') {
        let Some((name, value)) = declaration.split_once(':') else {
            continue;
        };
        let slot = match name.trim() {
            "left" => 0,
            "top" => 1,
            "width" => 2,
            "height" => 3,
            _ => continue,
        };
        bounds[slot] = length_pt(value);
    }
    let bounds = match bounds {
        [left, top, Some(width), Some(height)] => {
            Some([left.unwrap_or(0.0), top.unwrap_or(0.0), width, height])
        }
        _ => None,
    };
    VmlShape {
        // A named shape keeps its number in `o:spid`.
        key: shape_key(&text(b"o:spid").or_else(|| text(b"id")).unwrap_or_default()),
        bounds,
        image: None,
        stroked: text(b"stroked").map(|value| matches!(value.as_str(), "t" | "true" | "1")),
        stroke_color: text(b"strokecolor").and_then(|value| color(&value)),
        stroke_width: text(b"strokeweight").and_then(|value| length_pt(&value)),
        origin: pair(b"coordorigin").unwrap_or((0.0, 0.0)),
        size: pair(b"coordsize"),
        path: text(b"path").unwrap_or_default(),
        is_ink: false,
    }
}

fn read_child(element: &BytesStart<'_>, shape: Option<&mut VmlShape>) {
    let Some(shape) = shape else {
        return;
    };
    match element.local_name().as_ref() {
        b"imagedata" => {
            shape.image =
                get_attr_str(element, b"o:relid").or_else(|| get_attr_str(element, b"r:id"));
        }
        b"ink" => shape.is_ink = true,
        _ => {}
    }
}

/// A VML length in points; bare numbers are pixels.
fn length_pt(value: &str) -> Option<f64> {
    let value = value.trim();
    let split = value
        .find(|c: char| c.is_ascii_alphabetic())
        .unwrap_or(value.len());
    let (number, unit) = value.split_at(split);
    let scale = match unit {
        "pt" => 1.0,
        "in" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "px" | "" => 0.75,
        _ => return None,
    };
    let length = number.trim().parse::<f64>().ok()? * scale;
    (length.is_finite() && length.abs() < 1e6).then_some(length)
}

/// `#rrggbb`, `#rgb` or a colour name, before any `[index]` note.
fn color(value: &str) -> Option<Color> {
    let value = value.split_whitespace().next()?;
    if let Some(hex) = value.strip_prefix('#') {
        let long: String = if hex.len() == 3 {
            hex.chars().flat_map(|digit| [digit, digit]).collect()
        } else {
            hex.to_string()
        };
        return parse_hex_color(&long);
    }
    let hex = match value {
        "black" => "000000",
        "white" => "FFFFFF",
        "red" => "FF0000",
        "lime" => "00FF00",
        "green" => "008000",
        "blue" => "0000FF",
        "yellow" => "FFFF00",
        "aqua" => "00FFFF",
        "fuchsia" => "FF00FF",
        "gray" => "808080",
        "silver" => "C0C0C0",
        "maroon" => "800000",
        "navy" => "000080",
        "olive" => "808000",
        "purple" => "800080",
        "teal" => "008080",
        _ => return None,
    };
    parse_hex_color(hex)
}

/// A VML path's moves, lines and curves as SVG path data in points, measured
/// from the shape's corner. An omitted number is zero.
fn svg_path(path: &str, origin: (f64, f64), scale: (f64, f64)) -> Option<String> {
    use std::fmt::Write;

    let bytes = path.as_bytes();
    let mut out = String::new();
    let mut read = 0usize;
    let mut position = (0.0, 0.0);
    let mut at = 0usize;
    while at < bytes.len() {
        let start = at;
        while at < bytes.len() && bytes[at].is_ascii_alphabetic() {
            at += 1;
        }
        let mut command = &path[start..at];
        // `x` and `e` run into the command that follows them.
        while let Some(rest) = command.strip_prefix(['x', 'e']) {
            if command.starts_with('x') && !out.is_empty() {
                out.push('Z');
            }
            command = rest;
        }
        let start = at;
        while at < bytes.len() && !bytes[at].is_ascii_alphabetic() {
            at += 1;
        }
        let numbers: Vec<f64> = coordinates(&path[start..at]);
        read += numbers.len();
        if read > MAX_PATH_NUMBERS {
            return None;
        }
        let (letter, points, relative) = match command {
            "m" => ('M', 1, false),
            "t" => ('M', 1, true),
            "l" => ('L', 1, false),
            "r" => ('L', 1, true),
            "c" => ('C', 3, false),
            "v" => ('C', 3, true),
            _ => continue,
        };
        for chunk in numbers.chunks(points * 2) {
            let base = if relative { position } else { (0.0, 0.0) };
            out.push(letter);
            for index in 0..points {
                let value = |offset: usize| chunk.get(index * 2 + offset).copied().unwrap_or(0.0);
                position = (base.0 + value(0), base.1 + value(1));
                let _ = write!(
                    out,
                    "{:.3} {:.3} ",
                    (position.0 - origin.0) * scale.0,
                    (position.1 - origin.1) * scale.1
                );
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Comma-separated numbers, where a sign may stand for the comma and nothing
/// at all for a zero.
fn coordinates(text: &str) -> Vec<f64> {
    let mut numbers = Vec::new();
    for field in text.split([',', ' ']) {
        let mut rest = field.trim();
        // `10-5` is two numbers.
        while let Some(split) = rest.get(1..).and_then(|tail| tail.find('-')) {
            let (head, tail) = rest.split_at(split + 1);
            numbers.push(head.parse().unwrap_or(0.0));
            rest = tail;
        }
        numbers.push(rest.parse().unwrap_or(0.0));
    }
    numbers.retain(|number: &f64| number.is_finite());
    numbers
}
