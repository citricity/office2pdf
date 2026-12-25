//! Shared XML parsing utility functions.
//!
//! These free functions eliminate duplication across pptx, docx, xlsx, chart,
//! and omml parsers.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::ir::Color;

/// The XML version every OOXML part declares (`<?xml version="1.0"?>`).
/// quick-xml 0.40 made attribute and text normalization take it explicitly;
/// OOXML follows the XML 1.0 rules.
pub(crate) const OOXML_XML_VERSION: quick_xml::XmlVersion = quick_xml::XmlVersion::Explicit1_0;

/// Get a string attribute value from an XML element.
/// Matches on full qualified name first (e.g. `r:id`), then local name.
pub(crate) fn get_attr_str(e: &quick_xml::events::BytesStart, key: &[u8]) -> Option<String> {
    for attr in e.attributes().flatten() {
        if attr.key.as_ref() == key || attr.key.local_name().as_ref() == key {
            return attr
                .normalized_value(OOXML_XML_VERSION)
                .ok()
                .map(|v| v.to_string());
        }
    }
    None
}

/// Get an i64 attribute value from an XML element.
pub(crate) fn get_attr_i64(e: &quick_xml::events::BytesStart, key: &[u8]) -> Option<i64> {
    get_attr_str(e, key).and_then(|v| v.parse().ok())
}

/// Read a DrawingML position or length, in EMU. It may be written as a
/// universal measure ("1in"), and some programs write decimals. One that
/// states something nobody can read is 1, not nought: the shape has a place.
pub(crate) fn get_attr_emu(e: &quick_xml::events::BytesStart, key: &[u8]) -> Option<i64> {
    const UNITS: [(&str, f64); 7] = [
        ("in", 914_400.0),
        ("cm", 360_000.0),
        ("mm", 36_000.0),
        ("pt", 12_700.0),
        ("pc", 152_400.0),
        ("pi", 152_400.0),
        ("", 1.0),
    ];
    const LIMIT: f64 = (1_u64 << 40) as f64;
    let stated = get_attr_str(e, key)?;
    let stated = stated.trim();
    if stated.is_empty() {
        return None;
    }
    if let Ok(emu) = stated.parse() {
        return Some(emu);
    }
    let emu = UNITS.iter().find_map(|(unit, emu)| {
        let number: f64 = stated.strip_suffix(unit)?.trim().parse().ok()?;
        number.is_finite().then_some(number * emu)
    });
    Some(emu.map_or(1, |emu| emu.clamp(-LIMIT, LIMIT).round() as i64))
}

/// Resolve one `Event::GeneralRef` back to the text it stands for.
///
/// The reader splits a text node at every entity or character reference, so a
/// loop that reads only `Event::Text` deletes the character the reference
/// encodes — `room &amp; board` arrived as two text events with the `&` gone
/// (issue #1183).
pub(crate) fn decode_general_ref(reference: &quick_xml::events::BytesRef<'_>) -> Option<String> {
    let decoded = reference.decode().ok()?;
    let wrapped: String = format!("&{};", decoded.as_ref());
    Some(quick_xml::escape::unescape(&wrapped).ok()?.into_owned())
}

/// Skip an XML element and all its children, consuming events until the
/// matching end tag is found. `end_tag` is the local name of the element.
pub(crate) fn skip_element(reader: &mut Reader<&[u8]>, end_tag: &[u8]) {
    let mut depth = 1u32;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                if e.local_name().as_ref() == end_tag {
                    depth += 1;
                }
            }
            Ok(Event::End(ref e)) => {
                if e.local_name().as_ref() == end_tag {
                    depth -= 1;
                    if depth == 0 {
                        return;
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => return,
            _ => {}
        }
    }
}

/// Parse a 6-character hex color string (e.g. "FF0000") to an IR Color.
pub(crate) fn parse_hex_color(hex: &str) -> Option<Color> {
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color::new(r, g, b))
}

/// Parse an RGB or ARGB hex string into an IR Color.
///
/// OOXML producers use both six-digit `RRGGBB` and eight-digit `AARRGGBB`
/// encodings. Alpha is currently ignored because the IR color is opaque.
pub(crate) fn parse_argb_color(argb: &str) -> Option<Color> {
    match argb.len() {
        6 => parse_hex_color(argb),
        8 => {
            let r = u8::from_str_radix(&argb[2..4], 16).ok()?;
            let g = u8::from_str_radix(&argb[4..6], 16).ok()?;
            let b = u8::from_str_radix(&argb[6..8], 16).ok()?;
            Some(Color::new(r, g, b))
        }
        _ => None,
    }
}

/// Resolve a relative path (like `../drawings/drawing1.xml`) against a base directory.
pub(crate) fn resolve_relative_path(base_dir: &str, relative: &str) -> String {
    if relative.starts_with('/') {
        return relative.trim_start_matches('/').to_string();
    }
    let mut parts: Vec<&str> = if base_dir.is_empty() {
        Vec::new()
    } else {
        base_dir.split('/').collect()
    };
    for segment in relative.split('/') {
        match segment {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// One `<Relationship>` entry from an OPC `.rels` part.
pub(crate) struct RelationshipEntry {
    pub id: String,
    pub target: String,
    pub rel_type: Option<String>,
}

/// Parse an OPC `.rels` part into its `<Relationship>` entries in document
/// order. Entries without an `Id` or `Target` are dropped; a missing `Type`
/// is kept as `None` (some producers omit it).
pub(crate) fn parse_relationships(xml: &str) -> Vec<RelationshipEntry> {
    let mut entries: Vec<RelationshipEntry> = Vec::new();
    let mut reader = Reader::from_str(xml);

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                if e.local_name().as_ref() == b"Relationship"
                    && let (Some(id), Some(target)) =
                        (get_attr_str(e, b"Id"), get_attr_str(e, b"Target"))
                {
                    entries.push(RelationshipEntry {
                        id,
                        target,
                        rel_type: get_attr_str(e, b"Type"),
                    });
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    entries
}

/// Parse a .rels XML file and return a map of Id → Target.
pub(crate) fn parse_rels_id_target(xml: &str) -> std::collections::HashMap<String, String> {
    parse_relationships(xml)
        .into_iter()
        .map(|entry| (entry.id, entry.target))
        .collect()
}

#[cfg(test)]
#[path = "xml_util_tests.rs"]
mod tests;

/// The drawing groups open around an element, for a scan that goes through a
/// slide without building its groups: whether one is hidden, since PowerPoint
/// leaves out everything a hidden group holds, and where they place it.
#[derive(Default)]
pub(crate) struct OpenGroups {
    open: Vec<OpenGroup>,
    in_properties: bool,
    in_transform: bool,
}

/// A group's own `<a:xfrm>`, corner and size, and its children's space.
#[derive(Default)]
struct OpenGroup {
    is_hidden: bool,
    at: [i64; 2],
    size: [i64; 2],
    child_at: [i64; 2],
    child_size: [i64; 2],
}

impl OpenGroups {
    /// Note a start tag, or an empty element.
    pub(crate) fn open(&mut self, element: &BytesStart<'_>, is_empty: bool) {
        let pair = |names: [&[u8]; 2]| {
            names.map(|name| {
                get_attr_str(element, name)
                    .and_then(|value| value.parse::<i64>().ok())
                    .unwrap_or(0)
            })
        };
        match element.local_name().as_ref() {
            b"grpSp" if !is_empty => self.open.push(OpenGroup::default()),
            b"nvGrpSpPr" => self.in_properties = !is_empty,
            b"grpSpPr" => self.in_transform = !is_empty,
            b"cNvPr" if self.in_properties => {
                if let Some(group) = self.open.last_mut() {
                    group.is_hidden = get_attr_str(element, b"hidden")
                        .is_some_and(|value| value == "1" || value == "true");
                }
            }
            name if self.in_transform => {
                if let Some(group) = self.open.last_mut() {
                    match name {
                        b"off" => group.at = pair([b"x", b"y"]),
                        b"ext" if get_attr_str(element, b"cx").is_some() => {
                            group.size = pair([b"cx", b"cy"]);
                        }
                        b"chOff" => group.child_at = pair([b"x", b"y"]),
                        b"chExt" => group.child_size = pair([b"cx", b"cy"]),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn close(&mut self, local_name: &[u8]) {
        match local_name {
            b"grpSp" => {
                self.open.pop();
            }
            b"nvGrpSpPr" => self.in_properties = false,
            b"grpSpPr" => self.in_transform = false,
            _ => {}
        }
    }

    pub(crate) fn is_inside_hidden(&self) -> bool {
        self.open.iter().any(|group| group.is_hidden)
    }

    /// Where a frame `[x, y, cx, cy]` of the innermost group stands on the
    /// slide. A chart or diagram is laid out in the size this gives it.
    pub(crate) fn place(&self, frame: [i64; 4]) -> [i64; 4] {
        let mut placed: [i64; 4] = frame;
        for group in self.open.iter().rev() {
            for axis in 0..2 {
                let scale: f64 = if group.child_size[axis] > 0 && group.size[axis] > 0 {
                    group.size[axis] as f64 / group.child_size[axis] as f64
                } else {
                    1.0
                };
                let from_corner = placed[axis].saturating_sub(group.child_at[axis]);
                placed[axis] =
                    group.at[axis].saturating_add((from_corner as f64 * scale).round() as i64);
                placed[axis + 2] = (placed[axis + 2] as f64 * scale).round() as i64;
            }
        }
        placed
    }
}
