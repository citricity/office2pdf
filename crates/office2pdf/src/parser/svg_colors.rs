//! The colours an SVG picture paints in, changed as a blip's effects ask.
//!
//! In a mask a colour says how much is seen, so what a mask or a clip path
//! holds or refers to keeps its colours: changed, it could show what the
//! picture hides.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use resvg::usvg::roxmltree::{Document, Node, NodeId};

use super::drawingml::ImageColorChange;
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
/// Those an element takes from the one around it.
const INHERITED: [&str; 3] = ["fill", "stroke", "color"];
/// Marks an element that keeps its colours, for the rules of style sheets.
const KEPT: &str = "o2p-kept";
/// Characters read to find out what masks refer to and inherit.
const MAX_STEPS: usize = 50_000_000;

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

    fn root(&self) -> Node<'_, 'input> {
        self.document.root_element()
    }

    /// Where the start tag of an element ends, before its `>` or `/>`.
    fn start_tag_end(&self, node: Node) -> Option<usize> {
        let start: usize = node.range().start;
        let mut quote: Option<u8> = None;
        let bytes: &[u8] = self.text.as_bytes().get(start..)?;
        let end: usize = bytes.iter().position(|&byte| {
            match quote {
                Some(open) if byte == open => quote = None,
                None if matches!(byte, b'"' | b'\'') => quote = Some(byte),
                _ => {}
            }
            quote.is_none() && byte == b'>'
        })?;
        Some(start + end - usize::from(bytes[..end].ends_with(b"/")))
    }

    /// Where the name of an element ends, for an attribute to follow.
    fn name_end(&self, node: Node) -> Option<usize> {
        let start: usize = node.range().start;
        let ends = |character: char| character.is_whitespace() || "/>".contains(character);
        Some(start + self.text.get(start..)?.find(ends)?)
    }

    /// Everything inside an element, or `None` if it has no end tag.
    fn inside(&self, node: Node) -> Option<Range<usize>> {
        let open: usize = self.start_tag_end(node)?;
        let range = node.range();
        if self.text.as_bytes().get(open) != Some(&b'>') {
            return None;
        }
        let close: usize = range.start + self.text.get(range)?.rfind("</")?;
        (open < close).then_some(open + 1..close)
    }

    /// The box the picture draws in: what it states, or its own size.
    pub(crate) fn view_box(&self) -> Option<[f64; 4]> {
        let root = self.root();
        let numbers: [f64; 4] = if let Some(stated) = root.attribute("viewBox") {
            let numbers: Vec<f64> = stated
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|part| !part.is_empty())
                .map(|part| part.parse().ok())
                .collect::<Option<_>>()?;
            numbers.try_into().ok()?
        } else {
            let length = |name: &str| pixels(root.attribute(name)?);
            [0.0, 0.0, length("width")?, length("height")?]
        };
        let [_, _, width, height] = numbers;
        (numbers.iter().all(|value| value.is_finite()) && width > 0.0 && height > 0.0)
            .then_some(numbers)
    }

    /// The picture with all it draws in a group of the given attributes,
    /// behind what `before` makes of the prefix of its names.
    pub(crate) fn wrapped(
        &self,
        attributes: &str,
        before: impl FnOnce(&str) -> String,
    ) -> Option<Vec<u8>> {
        let root = self.root();
        let inside = self.inside(root)?;
        let name = self
            .text
            .get(root.range().start + 1..self.name_end(root)?)?;
        let prefix = name.strip_suffix("svg")?;
        let (head, body) = (&self.text[..inside.start], &self.text[inside.clone()]);
        let (tail, before) = (&self.text[inside.end..], before(prefix));
        let out = format!("{head}{before}<{prefix}g {attributes}>{body}</{prefix}g>{tail}");
        checked(out)
    }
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
/// attributes and in styles; none leaves the area unpainted. Words, comments,
/// masks and the bitmaps inside it stay as they are. `None` if it cannot be
/// read, or not told what its masks take from the rest.
pub(crate) fn map_colors(svg: &[u8], change: impl Fn(Color) -> Option<Color>) -> Option<Vec<u8>> {
    let text = svg_guard::text_of(svg);
    let svg = SvgText::parse(&text)?;
    let elements = || svg.document.descendants().filter(Node::is_element);
    if elements().any(shows_by_color) {
        return None;
    }
    let sheets: Vec<(Node, Cow<str>)> = elements()
        .filter(|node| node.tag_name().name() == "style")
        .filter_map(|node| Some((node, svg_guard::without_comments(node.text()?))))
        .collect();
    let rules: Vec<Rule> = (sheets.iter())
        .flat_map(|(_, sheet)| rules_of(sheet))
        .collect();
    let kept = Kept::of(&svg, &rules)?;
    let mut places: Vec<(Range<usize>, String)> = Vec::new();
    let has_colored_rules: bool = rules.iter().any(|rule| rule.has_color);
    for (node, sheet) in &sheets {
        if let Some(mapped) = map_declarations(sheet, &change) {
            let mut mapped: String = mapped;
            if !kept.elements.is_empty() {
                (rules_of(sheet).iter()).for_each(|rule| rule.write_for_kept(&mut mapped));
            }
            places.push((svg.inside(*node)?, escaped(&mapped)));
        }
    }
    let black = Color::black();
    for node in elements() {
        let mut added = String::new();
        if kept.elements.contains(&node.id()) {
            if has_colored_rules {
                added.push_str(&format!(" {KEPT}=\"\""));
            }
            if is_mask(node) {
                // What is around it changes, and it does not.
                for (property, value) in Kept::inherited(node) {
                    added.push_str(&format!(" {property}=\"{}\"", escaped(value)));
                }
            }
        } else {
            for attribute in node.attributes().filter(|own| own.namespace().is_none()) {
                let value: &str = attribute.value();
                let mapped = if attribute.name() == "style" {
                    map_declarations(value, &change)
                } else {
                    (PAINTS.iter().find(|paint| **paint == attribute.name()))
                        .and_then(|paint| map_value(paint, value, &change))
                };
                if let Some(mapped) = mapped {
                    places.push((attribute.range_value(), escaped(&mapped)));
                }
            }
            // What states no colour has one all the same.
            let is_root: bool = node == svg.root();
            let unstated: &[(&str, Color)] = match node.tag_name().name() {
                "svg" if is_root => &[("fill", black), ("color", black)],
                "stop" => &[("stop-color", black)],
                "feFlood" | "feDropShadow" => &[("flood-color", black)],
                "feDiffuseLighting" | "feSpecularLighting" => &[("lighting-color", Color::white())],
                _ => &[],
            };
            for (property, color) in unstated {
                let instead: Option<Color> = change(*color);
                if instead != Some(*color)
                    && (instead.is_some() || *property == "fill")
                    && stated(node, property).is_none()
                {
                    added.push_str(&format!(" {property}=\"{}\"", written(instead, None)));
                }
            }
        }
        if !added.is_empty() {
            let at: usize = svg.name_end(node)?;
            places.push((at..at, added));
        }
    }
    checked(svg_guard::replaced(&text, places)?)
}

fn is_mask(node: Node) -> bool {
    matches!(node.tag_name().name(), "mask" | "clipPath")
}

/// Whether a step of a filter makes colours into how much is seen.
fn shows_by_color(node: Node) -> bool {
    if node.tag_name().name() != "feColorMatrix" {
        return false;
    }
    match node.attribute("type") {
        Some("luminanceToAlpha") => true,
        Some("saturate" | "hueRotate") => false,
        _ => (node.attribute("values").unwrap_or_default())
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|part| !part.is_empty())
            .skip(15)
            .take(3)
            .any(|part| part.parse::<f64>().is_ok_and(|number| number != 0.0)),
    }
}

/// What an element states for a property itself.
fn stated<'a>(node: Node<'a, '_>, property: &str) -> Option<&'a str> {
    (declarations(node.attribute("style").unwrap_or_default()))
        .filter(|(name, _)| *name == property)
        .last()
        .map(|(_, value)| value)
        .or_else(|| node.attribute(property))
}

/// The declarations of a style, trimmed.
fn declarations(style: &str) -> impl Iterator<Item = (&str, &str)> {
    style.split(';').filter_map(|part| {
        let (name, value) = part.split_once(':')?;
        Some((name.trim(), value.trim()))
    })
}

/// A rule of a style sheet, for the selectors between its commas.
struct Rule<'a> {
    selectors: &'a str,
    style: &'a str,
    has_color: bool,
}

/// The rules of a sheet without comments; those the reader passes over, such
/// as `@media`, are left out.
fn rules_of(sheet: &str) -> Vec<Rule<'_>> {
    let mut rules: Vec<Rule> = Vec::new();
    let (mut start, mut depth, mut open) = (0_usize, 0_usize, 0_usize);
    for (at, byte) in sheet.bytes().enumerate() {
        match byte {
            b'{' => {
                if depth == 0 {
                    open = at;
                }
                depth += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    let selectors: &str = sheet.get(start..open).unwrap_or_default().trim();
                    let style: &str = sheet.get(open + 1..at).unwrap_or_default();
                    if !selectors.starts_with('@') && !selectors.is_empty() {
                        rules.push(Rule {
                            selectors,
                            style,
                            has_color: (declarations(style))
                                .any(|(name, _)| PAINTS.contains(&name)),
                        });
                    }
                    (start, open) = (at + 1, at + 1);
                }
            }
            b';' if depth == 0 => (start, open) = (at + 1, at + 1),
            _ => {}
        }
    }
    rules
}

impl Rule<'_> {
    /// The rule as it was, for the elements that keep their colours: it says
    /// more than the changed one, and so counts before it.
    fn write_for_kept(&self, out: &mut String) {
        if !self.has_color {
            return;
        }
        let colors: String = (self.style.split(';'))
            .filter(|part| {
                (part.split_once(':')).is_some_and(|(name, _)| PAINTS.contains(&name.trim()))
            })
            .map(|part| part.to_string() + ";")
            .collect();
        let mut start: char = '\n';
        for selector in self.selectors.split(',') {
            out.push(start);
            out.push_str(&format!("{}[{KEPT}]", selector.trim()));
            start = ',';
        }
        out.push_str(&format!("{{{colors}}}"));
    }

    /// Whether the rule may hold for an element, by its name, classes and id.
    fn may_match(&self, node: Node) -> bool {
        self.selectors.split(',').any(|selector| {
            let last: &str = (selector.trim())
                .rsplit(|c: char| c.is_whitespace() || ">+~".contains(c))
                .next()
                .unwrap_or_default();
            let end: usize = last.find(['[', ':']).unwrap_or(last.len());
            let last: &str = &last[..end];
            let name_end: usize = last.find(['.', '#']).unwrap_or(last.len());
            let (name, mut rest) = last.split_at(name_end);
            if !(name.is_empty() || name == "*" || name == node.tag_name().name()) {
                return false;
            }
            while let Some(kind) = rest.chars().next() {
                let own: &str = &rest[1..];
                let end: usize = own.find(['.', '#']).unwrap_or(own.len());
                let has: bool = if kind == '.' {
                    (node.attribute("class").unwrap_or_default())
                        .split_whitespace()
                        .any(|class| class == &own[..end])
                } else {
                    node.attribute("id") == Some(&own[..end])
                };
                if !has {
                    return false;
                }
                rest = &own[end..];
            }
            true
        })
    }
}

/// The elements whose colours stay: masks and clip paths, with all they hold
/// and refer to.
#[derive(Default)]
struct Kept {
    elements: HashSet<NodeId>,
}

impl Kept {
    fn of(svg: &SvgText, rules: &[Rule]) -> Option<Self> {
        let mut kept = Self::default();
        let mut waiting: Vec<Node> = (svg.document.descendants())
            .filter(|node| is_mask(*node))
            .collect();
        if waiting.is_empty() {
            return Some(kept);
        }
        let mut steps: usize = 0;
        let mut spend = |count: usize| {
            steps = steps.saturating_add(count);
            (steps <= MAX_STEPS).then_some(())
        };
        let selectors: usize = rules.iter().map(|rule| rule.selectors.len()).sum();
        let length = |node: Node| {
            (node.attributes())
                .map(|attribute| attribute.value().len())
                .sum::<usize>()
        };
        // What it takes from around it has to be plain to see.
        for mask in &waiting {
            for around in mask.ancestors().skip(1).filter(Node::is_element) {
                spend(1 + selectors + length(around))?;
                let is_told = |rule: &Rule| !(rule.has_color && rule.may_match(around));
                rules.iter().all(is_told).then_some(())?;
            }
        }
        let named: HashMap<&str, Node> = (svg.document.descendants())
            .filter_map(|node| Some((node.attribute("id")?, node)))
            .collect();
        while let Some(top) = waiting.pop() {
            for node in top.descendants().filter(Node::is_element) {
                spend(1)?;
                if !kept.elements.insert(node.id()) {
                    continue;
                }
                spend(selectors + length(node))?;
                let styles = (rules.iter())
                    .filter(|rule| rule.style.contains('#') && rule.may_match(node))
                    .map(|rule| rule.style);
                let values = node.attributes().map(|attribute| attribute.value());
                for value in values.chain(styles).filter(|value| value.contains('#')) {
                    waiting.extend(
                        svg_guard::names_in(value)
                            .filter_map(|name| named.get(name))
                            .filter(|node| !kept.elements.contains(&node.id())),
                    );
                }
            }
        }
        Some(kept)
    }

    /// The colours a mask takes from the elements around it.
    fn inherited<'a>(mask: Node<'a, '_>) -> impl Iterator<Item = (&'static str, &'a str)> {
        INHERITED.into_iter().filter_map(move |property| {
            if stated(mask, property).is_some() {
                return None;
            }
            let around = (mask.ancestors().skip(1))
                .filter_map(|around| stated(around, property))
                .find(|value| *value != "inherit");
            let unstated = (property != "stroke").then_some("#000000");
            Some((property, around.or(unstated)?))
        })
    }
}

/// The text of a style or a sheet with its colours changed; `None` if none is.
fn map_declarations(text: &str, change: &impl Fn(Color) -> Option<Color>) -> Option<String> {
    let mut out = String::new();
    let mut copied: usize = 0;
    let mut start: usize = 0;
    for part in text.split(['{', '}', ';']) {
        if let Some((name, value)) = part.split_once(':')
            && let Some(paint) = PAINTS.iter().find(|paint| **paint == name.trim())
            && let Some(mapped) = map_value(paint, value, change)
        {
            let at: usize = start + name.len() + 1;
            out.push_str(&text[copied..at]);
            out.push_str(&mapped);
            copied = at + value.len();
        }
        start += part.len() + 1;
    }
    if copied == 0 {
        return None;
    }
    out.push_str(&text[copied..]);
    Some(out)
}

/// The value of a paint with its colour changed; `None` if it stays.
fn map_value(
    property: &str,
    value: &str,
    change: &impl Fn(Color) -> Option<Color>,
) -> Option<String> {
    let mut rest: &str = value.trim_start();
    // A colour to fall back on follows what is referred to.
    if rest.starts_with("url(") {
        rest = rest[rest.find(')')? + 1..].trim_start();
    }
    let at: usize = value.len() - rest.len();
    let (color, alpha, length) = color_at(rest)?;
    let instead: Option<Color> = change(color);
    if instead == Some(color) || instead.is_none() && !matches!(property, "fill" | "stroke") {
        return None;
    }
    let instead: String = written(instead, alpha);
    Some(format!("{}{instead}{}", &value[..at], &rest[length..]))
}

/// Apply a blip's `<a:clrChange>`: what paints in one colour paints in the
/// other, or not at all.
pub(crate) fn change_color(svg: &[u8], change: ImageColorChange) -> Option<Vec<u8>> {
    let to: Option<Color> = (change.to_alpha > 0).then_some(change.to);
    map_colors(svg, |color| {
        if color == change.from {
            to
        } else {
            Some(color)
        }
    })
}

/// The picture seen through, as `<a:alphaModFix>` asks.
pub(crate) fn with_opacity(svg: &[u8], opacity: f64) -> Option<Vec<u8>> {
    let opacity: f64 = opacity.clamp(0.0, 1.0);
    let text = svg_guard::text_of(svg);
    SvgText::parse(&text)?.wrapped(&format!("opacity=\"{opacity}\""), |_| String::new())
}

fn escaped(value: &str) -> String {
    (value.replace('&', "&amp;"))
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn written(color: Option<Color>, alpha: Option<f64>) -> String {
    match (color, alpha) {
        (None, _) => "none".to_string(),
        (Some(color), None) => format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b),
        (Some(color), Some(alpha)) => {
            format!("rgba({}, {}, {}, {alpha})", color.r, color.g, color.b)
        }
    }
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
