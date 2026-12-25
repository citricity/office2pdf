//! Checks an SVG picture before Typst sees it.
//!
//! The PDF writer (krilla) aborts the process, with every other job in it, on
//! a repeating gradient whose matrix has no inverse and on coordinates past
//! what an `f32` holds; an SVG that cannot be read loses the whole document.
//! So each picture is read here first, as Typst reads it, and what the writer
//! would draw is walked with the matrices it would use. A gradient that is
//! not safe becomes its last colour; what cannot be mended is refused. A safe
//! picture is left byte for byte as it is.

use std::borrow::Cow;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use resvg::usvg::{
    self, Group, ImageKind, LinearGradient, Node, Paint, RadialGradient, Rect, SpreadMethod, Stop,
    Transform, roxmltree,
};

/// The largest coordinate let through. The writer adds, scales and subtracts
/// them as `f32`, which ends at 3.4e38.
const MAX_NUMBER: f32 = 1e30;
/// The writer inverts no matrix with a determinant under 1.46e-11.
const MIN_DETERMINANT: f32 = 2e-11;
/// The same where the glyphs, and so the matrix, are only near the real ones.
const MIN_TEXT_DETERMINANT: f32 = 1e-9;
/// The longest side, in points, a picture is thought to be placed at.
const MAX_PLACED_SIDE: f32 = 1e5;
/// What the writer may be made to draw. It draws a pattern or a mask again
/// for each use, so a few nested ones can ask for endless work. The reader
/// holds up to a kilobyte or so for each.
const MAX_NODES: usize = 500_000;
const BYTES_PER_NODE: f64 = 1200.0;
/// Bytes of attributes or text that weigh as much as a node.
const NODE_LENGTH: usize = 64;
/// What a character set as text weighs, in nodes: the reader lays it out.
const CHARACTER_WEIGHT: usize = 2;
/// The reader holds every rule of a style sheet against every element. So
/// many of these take as long as a node.
const RULES_PER_NODE: usize = 200;
/// How deep an element may refer to one that refers to another.
const MAX_REFERENCE_DEPTH: usize = 256;
/// The longest picture read, unpacked.
const MAX_LENGTH: usize = 64 << 20;
/// The longest packed picture: a byte unpacks to a thousand at most, and the
/// reader has no limit of its own.
const MAX_PACKED_LENGTH: usize = 512 << 10;
/// The largest number let through where arcs are drawn from it. The reader
/// cuts an arc into more pieces the larger it is, and one without end into
/// pieces without end.
const MAX_ARC_NUMBER: f64 = 1e15;
/// The side, in points, a picture is reckoned to be placed at to tell what
/// its filters cost.
const USUAL_PLACED_SIDE: f32 = 1000.0;
/// Pixels read by all filters. The writer draws them as bitmaps, and some of
/// them read a whole field of pixels for each.
const MAX_FILTER_READS: f64 = 1.5e10;
/// Pixels of the bitmaps held at one time to draw a filter.
const MAX_HELD_PIXELS: f64 = 2e8;
/// Pixels of all bitmaps drawn on the way.
const MAX_DRAWN_PIXELS: f64 = 1e9;
const BYTES_PER_PIXEL: f64 = 4.0;
/// Bytes that all SVG pictures of a document may take once read and drawn.
const DOCUMENT_ROOM: f64 = 1e9;
/// Different unsafe gradients kept.
const MAX_FAULTS: usize = 4096;
/// Bytes of SVG read again while looking for the gradients to change.
const MAX_REREAD: usize = 64 << 20;

const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";

/// What became of a picture.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Checked {
    /// Safe as it is.
    Safe,
    /// Safe with these bytes: gradients in it are plain colours now.
    Mended(Vec<u8>),
    /// Cannot be read, or cannot be drawn safely.
    Refused,
}

/// The memory left for the SVG pictures of one document: all of them stay
/// read until it is written.
pub(crate) struct Room(f64);

impl Default for Room {
    fn default() -> Self {
        Self(DOCUMENT_ROOM)
    }
}

/// What a picture takes in bytes.
#[derive(Debug, Clone, Copy, Default)]
struct Cost {
    read: f64,
    /// The bitmaps, for each time the picture is drawn.
    drawn: f64,
}

/// Check an SVG picture and take what it needs from `room`. `uses` tells how
/// often it is drawn, asked for only when that matters. `font` gives any face, asked for only when the
/// picture sets text in a repeating gradient.
pub(crate) fn check(
    data: &[u8],
    room: &mut Room,
    uses: impl Fn() -> usize,
    font: impl Fn() -> Option<typst::text::Font>,
) -> Checked {
    // The SVG reader itself panics on some numbers.
    let Ok(Some((checked, cost))) = catch_unwind(AssertUnwindSafe(|| check_or_panic(data, font)))
    else {
        return Checked::Refused;
    };
    let mut bytes = cost.read;
    if cost.drawn > 0.0 {
        bytes += cost.drawn * uses().max(1) as f64;
    }
    if bytes > room.0 {
        return Checked::Refused;
    }
    room.0 -= bytes;
    checked
}

/// The bytes of a picture, unpacked if need be.
fn unpacked(data: &[u8]) -> Option<Cow<'_, [u8]>> {
    let data: Cow<[u8]> = if data.starts_with(&[0x1f, 0x8b]) {
        (data.len() <= MAX_PACKED_LENGTH).then_some(())?;
        usvg::decompress_svgz(data).ok()?.into()
    } else {
        data.into()
    };
    (data.len() <= MAX_LENGTH).then_some(data)
}

fn check_or_panic(
    data: &[u8],
    font: impl Fn() -> Option<typst::text::Font>,
) -> Option<(Checked, Cost)> {
    let data = unpacked(data)?;
    let text = std::str::from_utf8(&data).ok()?;
    // Without a face the reader leaves text out, and its gradients with it.
    let needs_font =
        text.contains("<!ENTITY") || text.contains("text") && text.contains("linearGradient");
    let reader = Reader::new(needs_font.then(font).flatten());
    let (faults, cost) = reader.read(text)?;
    if faults.is_empty() {
        return Some((Checked::Safe, cost));
    }
    let mended = reader.mended(text, faults)?;
    Some((Checked::Mended(mended.into_bytes()), cost))
}

/// Reads pictures as Typst does, but for the fonts.
struct Reader {
    options: usvg::Options<'static>,
    units_per_em: f32,
    /// What the pictures inside the picture weigh, in nodes. Past counting
    /// where one is no good: one linked to by a file name or an address, for
    /// which Typst looks in vain and gives up the whole document, or one
    /// without end.
    nested_weight: Arc<AtomicUsize>,
}

impl Reader {
    fn new(font: Option<typst::text::Font>) -> Self {
        let nested_weight = Arc::new(AtomicUsize::new(0));
        let (weight, weight_of_links) = (Arc::clone(&nested_weight), Arc::clone(&nested_weight));
        let resolve_data = usvg::ImageHrefResolver::default_data_resolver();
        let mut options = usvg::Options {
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_data: Box::new(move |kind, data, options| {
                    let own = if matches!(kind, "image/svg+xml" | "text/plain") {
                        weight_of_nested(&data)
                    } else {
                        data.len() / NODE_LENGTH
                    };
                    // Far from overflowing: each step past the limit is the last.
                    if weight.load(Ordering::Relaxed) > MAX_NODES
                        || weight.fetch_add(own.min(REFUSED), Ordering::Relaxed) + own.min(REFUSED)
                            > MAX_NODES
                    {
                        return None;
                    }
                    resolve_data(kind, data, options)
                }),
                resolve_string: Box::new(move |_, _| {
                    weight_of_links.store(REFUSED, Ordering::Relaxed);
                    None
                }),
            },
            ..Default::default()
        };
        if let Some(font) = &font {
            Arc::make_mut(&mut options.fontdb).load_font_data(font.data().to_vec());
            options.font_resolver = usvg::FontResolver {
                select_font: Box::new(|_, faces| faces.faces().next().map(|face| face.id)),
                select_fallback: Box::new(|_, _, _| None),
            };
        }
        Self {
            options,
            units_per_em: font
                .and_then(|font| {
                    ttf_parser::Face::parse(font.data(), 0)
                        .ok()
                        .map(|face| face.units_per_em())
                })
                .map_or(1000.0, f32::from),
            nested_weight,
        }
    }

    fn faults(&self, text: &str) -> Option<Vec<Fault>> {
        self.read(text).map(|(faults, _)| faults)
    }

    /// The unsafe gradients of a picture, and what it takes; `None` if it
    /// cannot be read or is unsafe in some other way.
    fn read(&self, text: &str) -> Option<(Vec<Fault>, Cost)> {
        let document = roxmltree::Document::parse_with_options(text, xml_options()).ok()?;
        let weight = weight_of(&document)?;
        self.nested_weight.store(0, Ordering::Relaxed);
        let tree = usvg::Tree::from_xmltree(&document, &self.options).ok()?;
        let weight = weight + self.nested_weight.load(Ordering::Relaxed);
        (weight <= MAX_NODES).then_some(())?;
        let size = tree.size();
        let mut walk = Walk {
            units_per_em: self.units_per_em,
            faults: Vec::new(),
            known: HashMap::new(),
            nodes: 0,
            filter_reads: 0.0,
            held_pixels: 0.0,
            drawn_pixels: 0.0,
            kept_pixels: 0.0,
            layer_pixels: None,
            // Its longer side is the usual one; both are the longest below.
            points_per_unit: USUAL_PLACED_SIDE / MAX_PLACED_SIDE * size.width().min(size.height())
                / size.width().max(size.height()),
        };
        let placed = Transform::from_scale(
            MAX_PLACED_SIDE / size.width(),
            MAX_PLACED_SIDE / size.height(),
        );
        walk.group(tree.root(), placed)?;
        let cost = Cost {
            read: weight.max(walk.nodes) as f64 * BYTES_PER_NODE,
            drawn: walk.kept_pixels * BYTES_PER_PIXEL,
        };
        Some((walk.faults, cost))
    }

    /// The picture with every unsafe gradient turned into its last colour, or
    /// `None` when the gradients cannot be found in the text.
    fn mended(&self, text: &str, mut left: Vec<Fault>) -> Option<String> {
        let gradients: Vec<(std::ops::Range<usize>, String)> =
            roxmltree::Document::parse_with_options(text, xml_options())
                .ok()?
                .descendants()
                .filter(|node| {
                    node.has_tag_name((SVG_NAMESPACE, "linearGradient"))
                        || node.has_tag_name((SVG_NAMESPACE, "radialGradient"))
                })
                .filter_map(|node| Some((node.range(), node.attribute("id")?.to_string())))
                .collect();
        let mut text = text.to_string();
        if gradients.len().saturating_mul(text.len()) > MAX_REREAD {
            return None;
        }
        // From the last on, so that the places of the others stay as they were.
        for (range, id) in gradients.into_iter().rev() {
            let Some(tried) = with_plain_gradient(&text, &range, &id, "#000", 1.0) else {
                continue;
            };
            let Some(after) = self.faults(&tried) else {
                continue;
            };
            let uses = |faults: &[Fault]| faults.iter().map(|fault| fault.uses).sum::<usize>();
            let gone = left.iter().find(|fault| {
                (after.iter().find(|other| other.key == fault.key))
                    .is_none_or(|other| other.uses < fault.uses)
            });
            let Some(gone) = gone.filter(|_| uses(&after) < uses(&left)) else {
                continue;
            };
            text = with_plain_gradient(&text, &range, &id, &gone.color, gone.opacity)?;
            left = after;
            if left.is_empty() {
                // The colour is not all that differs from what was tried.
                return self
                    .faults(&text)
                    .is_some_and(|faults| faults.is_empty())
                    .then_some(text);
            }
        }
        None
    }
}

/// More than any picture may weigh.
const REFUSED: usize = MAX_NODES + 1;

/// [`weight_of`] for a picture inside a picture. What is no SVG weighs what
/// its bytes do.
fn weight_of_nested(data: &[u8]) -> usize {
    let Some(data) = unpacked(data) else {
        return REFUSED;
    };
    let document = (std::str::from_utf8(&data).ok())
        .and_then(|text| roxmltree::Document::parse_with_options(text, xml_options()).ok());
    match document {
        Some(document) => weight_of(&document).unwrap_or(REFUSED),
        None => data.len() / NODE_LENGTH,
    }
}

/// How many nodes the reader makes of a document, or `None` if that is too
/// many or it would never come to an end. It writes an element out again for
/// most references to it, so that a few that refer to one another twice make
/// thousands of millions.
fn weight_of(document: &roxmltree::Document) -> Option<usize> {
    has_sane_arcs(document).then_some(())?;
    let mut references = References {
        elements: (document.descendants())
            .filter_map(|node| Some((node.attribute("id")?, node)))
            .collect(),
        styles: HashMap::new(),
        weights: HashMap::new(),
    };
    let (mut nodes, mut rules) = (0_usize, 0_usize);
    for node in document.descendants() {
        nodes += 1;
        if node.tag_name().name() == "style" {
            let sheet = node.text().unwrap_or_default();
            rules += sheet.matches('{').count();
            references.add_styles(sheet);
        }
    }
    let weight = (references.weight(document.root_element(), 0))
        .saturating_add(nodes.saturating_mul(rules) / RULES_PER_NODE);
    (weight <= MAX_NODES).then_some(weight)
}

/// The names in every `url(#name)`, or the one in `#name`.
fn names_in(value: &str) -> impl Iterator<Item = &str> {
    value.split('#').skip(1).map(|rest| {
        let end = rest.find([')', '"', '\'', ' ']).unwrap_or(rest.len());
        &rest[..end]
    })
}

/// The properties of a style that refer to elements, with the names.
fn references_in(style: &str) -> impl Iterator<Item = (&str, &str)> {
    style.split(';').flat_map(|declaration| {
        let (property, value) = declaration.split_once(':').unwrap_or_default();
        let is_part = |character: char| character.is_ascii_alphanumeric() || character == '-';
        let property = property.trim().rsplit(|part| !is_part(part)).next();
        names_in(value).map(move |name| (property.unwrap_or_default(), name))
    })
}

struct References<'a, 'input> {
    elements: HashMap<&'a str, roxmltree::Node<'a, 'input>>,
    /// What style sheets refer to for a class (`.`), an id (`#`), a tag
    /// (` `) or anything (`*`): the property and the name.
    styles: HashMap<(char, &'a str), Vec<(&'a str, &'a str)>>,
    /// The weight of each element referred to; too much while it is being
    /// told, so that no circle gets through.
    weights: HashMap<&'a str, usize>,
}

impl<'a, 'input> References<'a, 'input> {
    fn add_styles(&mut self, sheet: &'a str) {
        for rule in sheet.split('}') {
            let Some((selector, style)) = rule.rsplit_once('{') else {
                continue;
            };
            let found: Vec<_> = references_in(style)
                .filter(|(_, name)| self.elements.contains_key(name))
                .collect();
            if found.is_empty() {
                continue;
            }
            let is_apart =
                |character: char| character.is_whitespace() || ",>+~/".contains(character);
            for part in selector.split(is_apart).filter(|part| !part.is_empty()) {
                let key = if part.contains(['*', '[', ':']) {
                    ('*', "")
                } else if let Some(at) = part.rfind(['.', '#']) {
                    let kind = if part[at..].starts_with('.') {
                        '.'
                    } else {
                        '#'
                    };
                    (kind, &part[at + 1..])
                } else {
                    (' ', part)
                };
                self.styles.entry(key).or_default().extend(&found);
            }
        }
    }

    fn weight(&mut self, element: roxmltree::Node<'a, 'input>, depth: usize) -> usize {
        if depth > MAX_REFERENCE_DEPTH {
            return REFUSED;
        }
        let mut weight: usize = 0;
        for node in element.descendants() {
            const HOLD_TEXT: [&str; 5] = ["text", "tspan", "textPath", "tref", "a"];
            let is_set = node.is_text()
                && (node.parent())
                    .is_some_and(|parent| HOLD_TEXT.contains(&parent.tag_name().name()));
            let text = node.text().filter(|_| is_set).unwrap_or_default();
            weight = weight.saturating_add(text.len().saturating_mul(CHARACTER_WEIGHT));
            let mut length = 0;
            let mut found: Vec<(&str, &str)> = Vec::new();
            for attribute in node.attributes() {
                let (name, value) = (attribute.name(), attribute.value());
                length += value.len();
                match name {
                    "style" => found.extend(references_in(value)),
                    "href" if node.tag_name().name() == "a" || !value.starts_with('#') => {}
                    _ => found.extend(names_in(value).map(|id| (name, id))),
                }
            }
            if !self.styles.is_empty() && node.is_element() {
                let classes = node.attribute("class").unwrap_or_default();
                let keys = (classes.split_whitespace().map(|class| ('.', class))).chain([
                    ('#', node.attribute("id").unwrap_or_default()),
                    (' ', node.tag_name().name()),
                    ('*', ""),
                ]);
                for key in keys {
                    found.extend(self.styles.get(&key).into_iter().flatten());
                }
            }
            weight = weight.saturating_add(1 + length / NODE_LENGTH);
            for (property, name) in found {
                let own = self.weight_of_name(name, depth);
                if own > 0 {
                    weight = weight.saturating_add(own.saturating_mul(uses_of(property, node)));
                }
            }
            if weight > MAX_NODES {
                return REFUSED;
            }
        }
        weight
    }

    fn weight_of_name(&mut self, name: &'a str, depth: usize) -> usize {
        if let Some(weight) = self.weights.get(name) {
            return *weight;
        }
        let Some(element) = self.elements.get(name).copied() else {
            return 0;
        };
        self.weights.insert(name, REFUSED);
        let weight = self.weight(element, depth + 1);
        self.weights.insert(name, weight);
        weight
    }
}

/// How often what a property of an element refers to may be written out:
/// paints and markers pass on to what is inside, and a marker is drawn at
/// every point of a line.
fn uses_of(property: &str, node: roxmltree::Node) -> usize {
    let is_marker = matches!(property, "marker" | "marker-mid");
    if !is_marker && !matches!(property, "fill" | "stroke" | "marker-start" | "marker-end") {
        return 1;
    }
    let points = |node: roxmltree::Node| {
        let length = |name| node.attribute(name).map_or(0, str::len);
        1 + usize::from(is_marker) * (length("d") + length("points")) / 2
    };
    node.descendants().map(points).sum()
}

/// Whether every number an arc may come from is small enough to draw it.
fn has_sane_arcs(document: &roxmltree::Document) -> bool {
    document.descendants().all(|node| {
        let is_round = (["r", "rx", "ry"].iter()).any(|name| node.has_attribute(*name));
        node.attributes().all(|attribute| {
            let value = attribute.value();
            match attribute.name() {
                "d" => !value.contains(['a', 'A']) || has_small_numbers(value),
                "r" | "rx" | "ry" | "viewBox" | "font-size" => has_small_numbers(value),
                "x" | "y" | "cx" | "cy" | "width" | "height" => {
                    !is_round || has_small_numbers(value)
                }
                _ => true,
            }
        })
    })
}

fn has_small_numbers(text: &str) -> bool {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let mut rest = text;
    while let Some(start) = rest.find(|character: char| character.is_ascii_digit()) {
        rest = &rest[start..];
        let mut end = digits(rest);
        if rest[end..].starts_with('.') {
            end += 1 + digits(&rest[end + 1..]);
        }
        if let Some(power) = rest[end..].strip_prefix(['e', 'E']) {
            let sign = usize::from(power.starts_with(['+', '-']));
            let length = digits(&power[sign..]);
            if length > 0 {
                end += 1 + sign + length;
            }
        }
        if !(rest[..end].parse::<f64>()).is_ok_and(|number| number <= MAX_ARC_NUMBER) {
            return false;
        }
        rest = &rest[end..];
    }
    true
}

fn xml_options<'a>() -> roxmltree::ParsingOptions<'a> {
    roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: 2 * MAX_NODES as u32,
        ..Default::default()
    }
}

/// `text` with one gradient element replaced by one of a single stop, which
/// is a plain colour.
fn with_plain_gradient(
    text: &str,
    range: &std::ops::Range<usize>,
    id: &str,
    color: &str,
    opacity: f32,
) -> Option<String> {
    let id = (id.replace('&', "&amp;"))
        .replace('<', "&lt;")
        .replace('"', "&quot;");
    Some(format!(
        "{}<linearGradient xmlns=\"{SVG_NAMESPACE}\" id=\"{id}\">\
         <stop offset=\"0\" style=\"stop-color:{color};stop-opacity:{opacity}\"/>\
         </linearGradient>{}",
        text.get(..range.start)?,
        text.get(range.end..)?
    ))
}

/// A gradient the writer cannot be given.
#[derive(Debug, Clone, PartialEq)]
struct Fault {
    /// What tells it from the others.
    key: String,
    /// Its last stop.
    color: String,
    opacity: f32,
    /// How often it paints.
    uses: usize,
}

fn is_sane(number: f32) -> bool {
    number.abs() <= MAX_NUMBER
}

fn is_sane_matrix(matrix: Transform) -> bool {
    [
        matrix.sx, matrix.kx, matrix.ky, matrix.sy, matrix.tx, matrix.ty,
    ]
    .into_iter()
    .all(is_sane)
}

/// Whether a box stays in bounds under a matrix.
fn is_sane_box(bounds: Rect, matrix: Transform) -> bool {
    let is_inside = |bounds: Rect| {
        [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()]
            .into_iter()
            .all(is_sane)
    };
    is_inside(bounds) && bounds.transform(matrix).is_some_and(is_inside)
}

/// A walk over what the PDF writer would draw, with the matrices it would
/// use. A step gives `None` where the picture is past mending.
struct Walk {
    units_per_em: f32,
    faults: Vec<Fault>,
    known: HashMap<String, usize>,
    nodes: usize,
    filter_reads: f64,
    /// Bitmaps held where the walk stands, inside a filter.
    held_pixels: f64,
    /// All bitmaps on the way.
    drawn_pixels: f64,
    /// The bitmaps that go into the document.
    kept_pixels: f64,
    /// The size of the bitmap drawn on, inside a filter.
    layer_pixels: Option<f64>,
    /// What turns the units of the matrices at hand to usual points.
    points_per_unit: f32,
}

impl Walk {
    fn count(&mut self) -> Option<()> {
        self.nodes += 1;
        (self.nodes <= MAX_NODES).then_some(())
    }

    /// The pixels of a box, in bitmaps of the writer's resolution, and what
    /// turns its units to them.
    fn pixels(&self, own: Rect, matrix: Transform) -> Option<(f64, f32)> {
        const PIXELS_PER_POINT: f32 = 4.0;
        const MAX_SIDE: f32 = 5000.0;
        let placed = own.transform(matrix)?;
        let scale = (placed.width() / own.width()).max(placed.height() / own.height());
        let scale = (scale * self.points_per_unit * PIXELS_PER_POINT)
            .min(MAX_SIDE / own.width().max(own.height()));
        let side = |length: f32| f64::from(length * scale).ceil() + 1.0;
        Some((side(own.width()) * side(own.height()), scale))
    }

    /// Note bitmaps that stay until the element at hand is drawn.
    fn hold(&mut self, pixels: f64) -> Option<()> {
        self.held_pixels += pixels;
        self.drawn_pixels += pixels;
        (self.held_pixels <= MAX_HELD_PIXELS && self.drawn_pixels <= MAX_DRAWN_PIXELS).then_some(())
    }

    fn group(&mut self, group: &Group, outer: Transform) -> Option<()> {
        self.count()?;
        let matrix = outer.pre_concat(group.transform());
        is_sane_matrix(matrix).then_some(())?;
        let (held, layer) = (self.held_pixels, self.layer_pixels);
        if layer.is_some() && group.should_isolate() {
            let (pixels, _) = self.pixels(group.layer_bounding_box().to_rect(), matrix)?;
            self.layer_pixels = Some(pixels);
            self.hold(pixels)?;
        }
        if let Some(clip) = group.clip_path() {
            self.clip(clip, matrix)?;
        }
        if let Some(mask) = group.mask() {
            self.mask(mask, matrix)?;
        }
        self.filters(group, matrix)?;
        for node in group.children() {
            match node {
                Node::Group(group) => self.group(group, matrix)?,
                Node::Path(path) => self.path(path, matrix)?,
                Node::Text(text) => self.text(text, matrix)?,
                Node::Image(image) => self.image(image, matrix)?,
            }
        }
        (self.held_pixels, self.layer_pixels) = (held, layer);
        Some(())
    }

    fn image(&mut self, image: &usvg::Image, matrix: Transform) -> Option<()> {
        self.count()?;
        is_sane_box(image.bounding_box(), matrix).then_some(())?;
        let held = self.held_pixels;
        if let ImageKind::SVG(tree) = image.kind() {
            self.hold(self.layer_pixels.unwrap_or(0.0))?;
            self.group(tree.root(), matrix)?;
        } else {
            let pixels = f64::from(image.size().width()) * f64::from(image.size().height());
            self.hold(pixels + self.layer_pixels.unwrap_or(0.0))?;
        }
        self.held_pixels = held;
        Some(())
    }

    /// Walk what a mask, a pattern or a filter draws on a page of its own,
    /// which is laid out by `matrix`.
    fn own_page(&mut self, group: &Group, matrix: Transform) -> Option<()> {
        let (x_scale, y_scale) = matrix.get_scale();
        let points = self.points_per_unit;
        self.points_per_unit = points * x_scale.max(y_scale);
        self.group(group, Transform::identity())?;
        self.points_per_unit = points;
        Some(())
    }

    fn filters(&mut self, group: &Group, matrix: Transform) -> Option<()> {
        use usvg::filter::Kind;
        if group.filters().is_empty() {
            return Some(());
        }
        let own = group.layer_bounding_box().to_rect();
        let (pixels, scale) = self.pixels(own, matrix)?;
        if self.layer_pixels.is_none() {
            self.kept_pixels += pixels;
        }
        self.layer_pixels = Some(pixels);
        // The bitmap itself, and what every step of a filter leaves.
        let steps = (group.filters().iter()).map(|filter| filter.primitives().len() + 1);
        self.hold(pixels * (steps.sum::<usize>() + 1) as f64)?;
        let across = |radius: f32, side: f32| {
            (f64::from(radius * scale).ceil() * 2.0 + 1.0).min(f64::from(side * scale) + 1.0)
        };
        for filter in group.filters() {
            for primitive in filter.primitives() {
                let reads = match primitive.kind() {
                    Kind::Morphology(shape) => {
                        across(shape.radius_x().get(), own.width())
                            * across(shape.radius_y().get(), own.height())
                    }
                    Kind::ConvolveMatrix(filter) => {
                        f64::from(filter.matrix().columns()) * f64::from(filter.matrix().rows())
                    }
                    Kind::Turbulence(filter) => f64::from(filter.num_octaves()) * 64.0,
                    Kind::Image(image) => {
                        self.own_page(image.root(), matrix)?;
                        8.0
                    }
                    _ => 8.0,
                };
                self.filter_reads += pixels * reads;
            }
        }
        (self.filter_reads <= MAX_FILTER_READS).then_some(())
    }

    fn clip(&mut self, clip: &usvg::ClipPath, outer: Transform) -> Option<()> {
        self.count()?;
        self.hold(self.layer_pixels.unwrap_or(0.0))?;
        if let Some(clip) = clip.clip_path() {
            self.clip(clip, outer)?;
        }
        self.group(clip.root(), outer.pre_concat(clip.transform()))
    }

    fn mask(&mut self, mask: &usvg::Mask, matrix: Transform) -> Option<()> {
        self.count()?;
        self.hold(self.layer_pixels.unwrap_or(0.0))?;
        if let Some(mask) = mask.mask() {
            self.mask(mask, matrix)?;
        }
        is_sane_box(mask.rect().to_rect(), Transform::identity()).then_some(())?;
        self.own_page(mask.root(), matrix)
    }

    fn path(&mut self, path: &usvg::Path, matrix: Transform) -> Option<()> {
        self.count()?;
        if !path.is_visible() {
            return Some(());
        }
        let bounds = path.data().bounds();
        is_sane_box(bounds, matrix).then_some(())?;
        if let Some(fill) = path.fill() {
            let identity = Transform::identity();
            self.paint(fill.paint(), bounds, matrix, identity, MIN_DETERMINANT)?;
        }
        if let Some(stroke) = path.stroke() {
            // As far as a corner may reach.
            let reach = stroke.width().get() * stroke.miterlimit().get().max(1.0);
            let bounds = Rect::from_ltrb(
                bounds.left() - reach,
                bounds.top() - reach,
                bounds.right() + reach,
                bounds.bottom() + reach,
            )?;
            is_sane_box(bounds, matrix).then_some(())?;
            let identity = Transform::identity();
            self.paint(stroke.paint(), bounds, matrix, identity, MIN_DETERMINANT)?;
        }
        Some(())
    }

    /// The writer places each glyph by a matrix of its own and gives the
    /// paint that matrix's inverse.
    fn text(&mut self, text: &usvg::Text, matrix: Transform) -> Option<()> {
        let units = self.units_per_em;
        for span in text.layouted() {
            let lines = [&span.overline, &span.underline, &span.line_through];
            for line in lines.into_iter().flatten() {
                self.path(line, matrix)?;
            }
            let size = span.font_size.get();
            // More than any face's own box.
            let bounds = Rect::from_ltrb(-8.0 * size, -8.0 * size, 8.0 * size, 8.0 * size)?;
            for glyph in &span.positioned_glyphs {
                self.count()?;
                let placed = glyph
                    .transform()
                    .pre_concat(Transform::from_scale(units / size, units / size));
                let Some(inverse) = placed.invert() else {
                    continue;
                };
                is_sane_box(bounds, matrix.pre_concat(placed)).then_some(())?;
                let paints = [
                    span.fill.as_ref().map(usvg::Fill::paint),
                    span.stroke.as_ref().map(usvg::Stroke::paint),
                ];
                for paint in paints.into_iter().flatten() {
                    self.paint(
                        paint,
                        bounds,
                        matrix.pre_concat(placed),
                        inverse,
                        MIN_TEXT_DETERMINANT,
                    )?;
                }
            }
        }
        Some(())
    }

    fn paint(
        &mut self,
        paint: &Paint,
        bounds: Rect,
        matrix: Transform,
        extra: Transform,
        min_determinant: f32,
    ) -> Option<()> {
        match paint {
            Paint::Color(_) => Some(()),
            Paint::LinearGradient(gradient) => {
                if is_safe_linear(gradient, bounds, matrix, extra, min_determinant) {
                    return Some(());
                }
                let ends = [gradient.x1(), gradient.y1(), gradient.x2(), gradient.y2()];
                self.add_fault(&ends, gradient.transform(), gradient.stops())
            }
            Paint::RadialGradient(gradient) => {
                if is_safe_radial(gradient, matrix.pre_concat(extra)) {
                    return Some(());
                }
                let circle = [gradient.cx(), gradient.cy(), gradient.r().get()];
                self.add_fault(&circle, gradient.transform(), gradient.stops())
            }
            Paint::Pattern(pattern) => {
                let tile = pattern.rect().to_rect();
                let placed = matrix.pre_concat(extra).pre_concat(pattern.transform());
                is_sane_box(tile, placed).then_some(())?;
                let held = self.held_pixels;
                if self.layer_pixels.is_some() {
                    let (pixels, _) = self.pixels(tile, placed)?;
                    self.hold(pixels)?;
                }
                self.own_page(pattern.root(), placed)?;
                self.held_pixels = held;
                Some(())
            }
        }
    }

    fn add_fault(&mut self, numbers: &[f32], matrix: Transform, stops: &[Stop]) -> Option<()> {
        let last = stops.last()?;
        let color = last.color();
        let color = format!("#{:02x}{:02x}{:02x}", color.red, color.green, color.blue);
        let opacity = last.opacity().get();
        let key = format!("{numbers:?} {matrix:?} {color} {opacity}");
        if let Some(&known) = self.known.get(&key) {
            self.faults[known].uses += 1;
            return Some(());
        }
        self.known.insert(key.clone(), self.faults.len());
        self.faults.push(Fault {
            key,
            color,
            opacity,
            uses: 1,
        });
        (self.faults.len() <= MAX_FAULTS).then_some(())
    }
}

fn is_safe_linear(
    gradient: &LinearGradient,
    bounds: Rect,
    matrix: Transform,
    extra: Transform,
    min_determinant: f32,
) -> bool {
    let (x1, y1, x2, y2) = (gradient.x1(), gradient.y1(), gradient.x2(), gradient.y2());
    let own = extra.pre_concat(gradient.transform());
    if ![x1, y1, x2, y2].into_iter().all(is_sane) || !is_sane_matrix(matrix.pre_concat(own)) {
        return false;
    }
    if gradient.spread_method() == SpreadMethod::Pad {
        return true;
    }
    // The writer turns the gradient level, then asks which part of it the
    // shape covers: that takes the inverse.
    let angle = (y2 - y1).atan2(x2 - x1).to_degrees();
    let turned = own.pre_concat(Transform::from_rotate_at(angle, x1, y1));
    let determinant =
        f64::from(turned.sx) * f64::from(turned.sy) - f64::from(turned.kx) * f64::from(turned.ky);
    is_sane_matrix(turned)
        && is_sane_matrix(matrix.pre_concat(turned))
        && (!turned.has_skew() || (determinant as f32).abs() >= min_determinant)
        && turned
            .invert()
            .is_some_and(|inverse| is_sane_matrix(inverse) && is_sane_box(bounds, inverse))
}

fn is_safe_radial(gradient: &RadialGradient, matrix: Transform) -> bool {
    let numbers = [
        gradient.cx(),
        gradient.cy(),
        gradient.r().get(),
        gradient.fx(),
        gradient.fy(),
    ];
    numbers.into_iter().all(is_sane) && is_sane_matrix(matrix.pre_concat(gradient.transform()))
}

#[cfg(test)]
#[path = "svg_guard_tests.rs"]
mod tests;
