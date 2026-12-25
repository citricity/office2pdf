//! The colours an SVG picture paints in, changed as a blip's effects ask.
//!
//! Where a colour says how much is seen, as in a mask, a changed one could show
//! what the picture hides. Such a picture is not rewritten at all, nor is one
//! whose colours cannot be told for certain.

use std::ops::Range;

use resvg::usvg::roxmltree::{Document, Node};

use crate::ir::Color;
use crate::render::svg_guard;

/// Attributes and style properties that hold a colour.
const PAINTS: [&str; 6] = [
    "fill",
    "stroke",
    "stop-color",
    "flood-color",
    "lighting-color",
    "color",
];
/// Words in a style after which colours show or hide, or cannot be told.
const UNSURE_WORDS: [&str; 5] = ["mask", "blend", "inherit", "!", "\\"];
/// Elements that make colours into what is seen, or where.
const UNSURE_ELEMENTS: [&str; 5] = [
    "mask",
    "feImage",
    "feBlend",
    "feDisplacementMap",
    "feSpecularLighting",
];
/// Undoes what the picture's own sheet says of the elements put around it.
const AS_IT_IS: &str = "display:inline;visibility:visible;transform:scale(1);filter:none;mask:none;\
                        mix-blend-mode:normal;overflow:hidden";

/// An SVG picture with the places of its root.
pub(crate) struct SvgText<'input> {
    text: &'input str,
    document: Document<'input>,
}

impl<'input> SvgText<'input> {
    pub(crate) fn parse(text: &'input str) -> Option<Self> {
        let document = Document::parse_with_options(text, svg_guard::xml_options()).ok()?;
        (document.root_element().tag_name().name() == "svg").then_some(Self { text, document })
    }

    fn elements(&self) -> impl Iterator<Item = Node<'_, 'input>> {
        self.document.descendants().filter(Node::is_element)
    }

    /// Where the name of an element ends, for an attribute to follow.
    fn name_end(&self, node: Node) -> Option<usize> {
        let start: usize = node.range().start;
        let ends = |character: char| character.is_whitespace() || "/>".contains(character);
        Some(start + self.text.get(start..)?.find(ends)?)
    }

    /// The size the picture is drawn in: what its root states, or else that of
    /// its box.
    pub(crate) fn size(&self) -> Option<(f64, f64)> {
        let root = self.document.root_element();
        let view_box: Option<Vec<f64>> = root.attribute("viewBox").and_then(|stated| {
            (stated.split(|c: char| c.is_whitespace() || c == ','))
                .filter(|part| !part.is_empty())
                .map(|part| part.parse().ok())
                .collect()
        });
        let of_box = |index: usize| match view_box.as_deref() {
            Some(numbers @ [_, _, _, _]) => Some(numbers[index]),
            _ => None,
        };
        let length = |name: &str, index: usize| match root.attribute(name).map(str::trim) {
            None => of_box(index),
            Some(stated) => match stated.strip_suffix('%') {
                Some(share) => Some(of_box(index)? * share.trim().parse::<f64>().ok()? / 100.0),
                None => pixels(stated),
            },
        };
        let (width, height) = (length("width", 2)?, length("height", 3)?);
        let is_size = |value: f64| value.is_finite() && value > 0.0;
        (is_size(width) && is_size(height)).then_some((width, height))
    }

    /// The whole picture within another that first holds `before` and draws it
    /// in the given style. Its own sheets see it as it was.
    pub(crate) fn within(&self, style: &str, before: &str) -> Option<Vec<u8>> {
        let (width, height) = self.size()?;
        let root = self.document.root_element();
        let own = root.range();
        // A picture in another has a place, and a size in the other's units.
        let mut places: Vec<(Range<usize>, String)> = Vec::new();
        let mut added = String::new();
        for (name, value) in [("x", 0.0), ("y", 0.0), ("width", width), ("height", height)] {
            match root.attribute_node(name) {
                Some(stated) => places.push((stated.range_value(), value.to_string())),
                None => added.push_str(&format!(" {name}=\"{value}\"")),
            }
        }
        let name_end: usize = self.name_end(root)?;
        places.push((name_end..name_end, added));
        let open = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" \
             viewBox=\"0 0 {width} {height}\" style=\"opacity:1;{AS_IT_IS}\">{before}\
             <g style=\"opacity:1;clip-path:none;{AS_IT_IS};{style}\">"
        );
        // Only a document type has to stay in front.
        if !self.text.get(..own.start)?.contains("<!DOCTYPE") {
            places.push((0..own.start, open));
        } else {
            places.push((own.start..own.start, open));
        }
        places.push((own.end..own.end, "</g></svg>".to_string()));
        checked(svg_guard::replaced(self.text, places)?)
    }
}

/// Whether a picture holds words, or one that cannot be read may.
pub(crate) fn may_hold_text(svg: &[u8]) -> bool {
    let text = svg_guard::text_of(svg);
    SvgText::parse(&text).is_none_or(|svg| {
        (svg.elements()).any(|node| node.tag_name().name() == "text" || holds_svg(node))
    })
}

/// Whether an element shows an SVG picture of its own.
fn holds_svg(node: Node) -> bool {
    matches!(node.tag_name().name(), "image" | "feImage")
        && (node.attributes()).any(|own| {
            let link: &str = own.value().trim_start();
            own.name() == "href"
                && !["png", "jpeg", "jpg", "gif", "webp"].iter().any(|kind| {
                    (link.strip_prefix("data:image/")).is_some_and(|rest| rest.starts_with(kind))
                })
        })
}

/// A length in pixels, as a picture without a `viewBox` counts.
fn pixels(length: &str) -> Option<f64> {
    let length: &str = length.trim();
    let units: usize = (length.bytes().rev())
        .take_while(u8::is_ascii_alphabetic)
        .count();
    let (number, unit) = length.split_at_checked(length.len() - units)?;
    let scale: f64 = match unit {
        "" | "px" => 1.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        _ => return None,
    };
    Some(number.trim().parse::<f64>().ok()? * scale)
}

/// What was made of a picture, if it can still be read.
fn checked(out: String) -> Option<Vec<u8>> {
    SvgText::parse(&out)?;
    Some(out.into_bytes())
}

/// Give every colour a picture paints in the one `change` turns it into, in
/// attributes and in styles; none leaves the area unpainted. Words, comments
/// and the bitmaps inside it stay as they are. `None` if that is not certain
/// to change its colours alone, and all of them.
pub(crate) fn map_colors(svg: &[u8], change: impl Fn(Color) -> Option<Color>) -> Option<Vec<u8>> {
    let text = svg_guard::text_of(svg);
    let svg = SvgText::parse(&text)?;
    let mut places: Vec<(Range<usize>, String)> = Vec::new();
    for node in svg.elements() {
        let name: &str = node.tag_name().name();
        if UNSURE_ELEMENTS.contains(&name) || !keeps_opacity(node) || holds_svg(node) {
            return None;
        }
        if name == "style" {
            // Its text may come in pieces, of which one at most is a sheet.
            let mut pieces = node.children().filter(Node::is_text);
            let Some(piece) = pieces.next() else {
                continue;
            };
            let sheet = svg_guard::without_comments(piece.text()?);
            if pieces.next().is_some() || sheet.contains('[') {
                return None;
            }
            if let Some(mapped) = map_declarations(&sheet, &change)? {
                places.push((piece.range(), escaped(&mapped)));
            }
            continue;
        }
        for attribute in node.attributes() {
            let value: &str = attribute.value();
            let mapped = match attribute.name() {
                "mask" => return None,
                "style" => map_declarations(value, &change)?,
                name if PAINTS.contains(&name) => map_value(name, value, &change)?,
                _ => None,
            };
            if let Some(mapped) = mapped {
                places.push((attribute.range_value(), escaped(&mapped)));
            }
        }
        // What states no colour has one all the same.
        let black = Color::black();
        let unstated: &[(&str, Color)] = match name {
            "svg" if node == svg.document.root_element() => &[("fill", black), ("color", black)],
            "stop" => &[("stop-color", black)],
            "feFlood" | "feDropShadow" => &[("flood-color", black)],
            "feDiffuseLighting" => &[("lighting-color", Color::white())],
            _ => &[],
        };
        let mut added = String::new();
        for (property, color) in unstated {
            if !states(node, property)
                && let Some(value) = instead_of(property, *color, None, &change)
            {
                added.push_str(&format!(" {property}=\"{value}\""));
            }
        }
        if !added.is_empty() {
            let at: usize = svg.name_end(node)?;
            places.push((at..at, added));
        }
    }
    checked(svg_guard::replaced(&text, places)?)
}

/// Whether what an element makes of colours leaves alone how much is seen.
fn keeps_opacity(node: Node) -> bool {
    if node.tag_name().name() != "feColorMatrix" {
        return true;
    }
    match node.attribute("type") {
        Some("saturate" | "hueRotate") => return true,
        None | Some("matrix") => {}
        _ => return false,
    }
    let Some(values) = node.attribute("values") else {
        return true;
    };
    let numbers: Option<Vec<f64>> = (values.split(|c: char| c.is_whitespace() || c == ','))
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().ok())
        .collect();
    numbers.is_some_and(|numbers| {
        numbers.len() == 20 && numbers[15..18].iter().all(|number| *number == 0.0)
    })
}

/// Whether an element states a property itself.
fn states(node: Node, property: &str) -> bool {
    node.attribute(property).is_some()
        || (node.attribute("style").unwrap_or_default().split(';'))
            .filter_map(|part| part.split_once(':'))
            .any(|(name, _)| name.trim() == property)
}

/// The text of a style or a sheet with its colours changed, or nothing if none
/// is; `None` if they cannot be told.
fn map_declarations(
    text: &str,
    change: &impl Fn(Color) -> Option<Color>,
) -> Option<Option<String>> {
    if UNSURE_WORDS.iter().any(|word| text.contains(word)) {
        return None;
    }
    let mut out = String::new();
    let mut copied: usize = 0;
    let mut start: usize = 0;
    for part in text.split(['{', '}', ';']) {
        if let Some((name, value)) = part.split_once(':')
            && PAINTS.contains(&name.trim())
            && let Some(mapped) = map_value(name.trim(), value, change)?
        {
            let at: usize = start + name.len() + 1;
            out.push_str(&text[copied..at]);
            out.push_str(&mapped);
            copied = at + value.len();
        }
        start += part.len() + 1;
    }
    if copied == 0 {
        return Some(None);
    }
    out.push_str(&text[copied..]);
    Some(Some(out))
}

/// The value of a paint with its colour changed, or nothing if it stays; `None`
/// if it is not understood.
fn map_value(
    property: &str,
    value: &str,
    change: &impl Fn(Color) -> Option<Color>,
) -> Option<Option<String>> {
    let mut rest: &str = value.trim();
    let mut before: &str = "";
    // A colour to fall back on follows what is referred to.
    if rest.starts_with("url(") {
        let end: usize = rest.find(')')? + 1;
        (before, rest) = (&rest[..end], rest[end..].trim_start());
        if rest.is_empty() {
            return Some(None);
        }
    }
    let same = ["none", "currentColor", "currentcolor", "transparent"];
    if same.contains(&rest) || rest.starts_with("context-") {
        return Some(None);
    }
    let (color, alpha, length) = color_at(rest)?;
    if length < rest.len() {
        return None;
    }
    let instead = instead_of(property, color, alpha, change);
    Some(instead.map(|instead| format!("{before} {instead}").trim_start().to_string()))
}

/// How the colour is written that takes the place of another, if one does.
fn instead_of(
    property: &str,
    color: Color,
    alpha: Option<f64>,
    change: &impl Fn(Color) -> Option<Color>,
) -> Option<String> {
    match change(color) {
        Some(instead) if instead == color => None,
        Some(Color { r, g, b }) => Some(match alpha {
            None => format!("#{r:02x}{g:02x}{b:02x}"),
            Some(alpha) => format!("rgba({r}, {g}, {b}, {alpha})"),
        }),
        None if matches!(property, "fill" | "stroke") => Some("none".to_string()),
        // Taken out of a gradient, it would thin the colours beside it.
        None if property == "stop-color" => None,
        None => Some("rgba(0, 0, 0, 0)".to_string()),
    }
}

/// The picture seen through, as `<a:alphaModFix>` asks.
pub(crate) fn with_opacity(svg: &[u8], opacity: f64) -> Option<Vec<u8>> {
    let opacity: f64 = opacity.clamp(0.0, 1.0);
    let text = svg_guard::text_of(svg);
    SvgText::parse(&text)?.within(&format!("opacity:{opacity}"), "")
}

fn escaped(value: &str) -> String {
    (value.replace('&', "&amp;"))
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// The colour a text begins with, how much is seen of it if that is stated,
/// and how long it is written.
fn color_at(text: &str) -> Option<(Color, Option<f64>, usize)> {
    if let Some(digits) = text.strip_prefix('#') {
        let digits: &str = &digits[..digits.bytes().take_while(u8::is_ascii_hexdigit).count()];
        let value = u32::from_str_radix(digits, 16).ok()?;
        let wide = |shift: u32| ((value >> shift) & 15) as u8 * 17;
        let long = |shift: u32| (value >> shift) as u8;
        let (color, alpha) = match digits.len() {
            3 => (Color::new(wide(8), wide(4), wide(0)), None),
            4 => (Color::new(wide(12), wide(8), wide(4)), Some(wide(0))),
            6 => (Color::new(long(16), long(8), long(0)), None),
            8 => (Color::new(long(24), long(16), long(8)), Some(long(0))),
            _ => return None,
        };
        let alpha = alpha.map(|alpha| f64::from(alpha) / 255.0);
        return Some((color, alpha, digits.len() + 1));
    }
    let length: usize = text.bytes().take_while(u8::is_ascii_alphabetic).count();
    if length > 32 {
        return None;
    }
    let name: String = text[..length].to_ascii_lowercase();
    if !matches!(name.as_str(), "rgb" | "rgba" | "hsl" | "hsla") {
        let color = super::drawingml::preset_color(&name)?;
        return Some((color, None, length));
    }
    let inner: &str = text[length..].strip_prefix('(')?;
    let end: usize = inner.bytes().take(128).position(|byte| byte == b')')?;
    // A number, and whether it is a percentage.
    let parts: Vec<(f64, bool)> = (inner.get(..end)?)
        .split(|c: char| c.is_whitespace() || ",/".contains(c))
        .filter(|part| !part.is_empty())
        .map(|part| {
            let part: &str = part.strip_suffix("deg").unwrap_or(part);
            let number: &str = part.strip_suffix('%').unwrap_or(part);
            let value: f64 = number.parse().ok()?;
            (value.is_finite()).then_some((value, number.len() < part.len()))
        })
        .collect::<Option<_>>()?;
    let ([first, second, third], alpha) = match parts[..] {
        [a, b, c] => ([a, b, c], None),
        [a, b, c, d] => ([a, b, c], Some(d)),
        _ => return None,
    };
    let share = |(value, is_percent): (f64, bool)| {
        (if is_percent { value / 100.0 } else { value }).clamp(0.0, 1.0)
    };
    let color = if name.starts_with("hsl") {
        let percent = |(value, _): (f64, bool)| (value / 100.0).clamp(0.0, 1.0);
        let (hue, saturation, light) = (first.0.rem_euclid(360.0), percent(second), percent(third));
        let reach: f64 = saturation * light.min(1.0 - light);
        let channel = |offset: f64| {
            let at: f64 = (offset + hue / 30.0) % 12.0;
            let value: f64 = light - reach * (at - 3.0).min(9.0 - at).clamp(-1.0, 1.0);
            (value * 255.0).round() as u8
        };
        Color::new(channel(0.0), channel(8.0), channel(4.0))
    } else {
        let channel = |(value, is_percent): (f64, bool)| {
            (value * if is_percent { 2.55 } else { 1.0 })
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Color::new(channel(first), channel(second), channel(third))
    };
    Some((color, alpha.map(share), length + 1 + end + 1))
}

#[cfg(test)]
#[path = "svg_colors_tests.rs"]
mod tests;
