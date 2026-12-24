//! A small read-only element tree for the diagram parts.
//!
//! The layout interpreter revisits the same definition nodes once per data
//! point, which a pull parser cannot do. Each element keeps the byte span of
//! its source so shape properties and text can be copied through verbatim.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::parser::xml_util::OOXML_XML_VERSION;

/// Bounds that keep a hostile part from exhausting the stack or the heap.
const MAX_DEPTH: usize = 128;
const MAX_ELEMENTS: usize = 400_000;

#[derive(Debug, Default)]
pub(super) struct Element {
    pub(super) name: String,
    attributes: Vec<(String, String)>,
    pub(super) children: Vec<Element>,
    /// The element's own markup, start tag through end tag.
    pub(super) span: (usize, usize),
}

impl Element {
    pub(super) fn attr(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub(super) fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|child| child.name == name)
    }

    pub(super) fn children_named<'a>(
        &'a self,
        name: &'a str,
    ) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |child| child.name == name)
    }

    pub(super) fn raw<'a>(&self, source: &'a str) -> &'a str {
        source.get(self.span.0..self.span.1).unwrap_or("")
    }
}

fn open(element: &BytesStart<'_>, start: usize) -> Element {
    Element {
        name: String::from_utf8_lossy(element.local_name().as_ref()).into_owned(),
        attributes: element
            .attributes()
            .flatten()
            .filter_map(|attribute| {
                let key = String::from_utf8_lossy(attribute.key.local_name().as_ref()).into_owned();
                let value = attribute.normalized_value(OOXML_XML_VERSION).ok()?;
                Some((key, value.into_owned()))
            })
            .collect(),
        children: Vec::new(),
        span: (start, start),
    }
}

/// Parse a whole part and return its root element.
pub(super) fn parse(xml: &str) -> Option<Element> {
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<Element> = vec![Element::default()];
    let mut count: usize = 0;
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(element)) => {
                count += 1;
                if stack.len() > MAX_DEPTH || count > MAX_ELEMENTS {
                    return None;
                }
                stack.push(open(&element, start));
            }
            Ok(Event::Empty(element)) => {
                count += 1;
                if count > MAX_ELEMENTS {
                    return None;
                }
                let mut child = open(&element, start);
                child.span.1 = reader.buffer_position() as usize;
                stack.last_mut()?.children.push(child);
            }
            Ok(Event::End(_)) => {
                let mut child = stack.pop()?;
                child.span.1 = reader.buffer_position() as usize;
                stack.last_mut()?.children.push(child);
            }
            Ok(Event::Eof) => break,
            Err(_) => return None,
            _ => {}
        }
    }
    let root = stack.pop()?;
    if !stack.is_empty() {
        return None;
    }
    root.children.into_iter().next()
}
