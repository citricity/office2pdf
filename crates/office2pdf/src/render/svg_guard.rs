//! Checks an SVG picture before Typst sees it.
//!
//! The PDF writer (krilla) aborts the process, with every other job in it, on
//! a repeating gradient whose matrix has no inverse and on coordinates past
//! what an `f32` holds. An SVG that cannot be read, that links to a file or
//! holds a damaged photograph loses the whole document. So each picture is
//! read here first, as Typst reads it, and what the writer would draw is
//! walked with the matrices it would use. What is at fault is cut out: a
//! gradient becomes its last colour, a photograph goes. A picture is refused
//! only if it cannot be read, or if it takes more memory or time than a
//! document may. A safe picture is left byte for byte as it is.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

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
/// What one shape takes once read, in bytes: measured on plots of 120,000
/// markers and metafiles of 390,000 lines.
const NODE_BYTES: usize = 1500;
/// The same for a character set as text, which the reader lays out, and for a
/// byte of an attribute, such as a path's points.
const CHARACTER_BYTES: usize = 2400;
const ATTRIBUTE_BYTES: usize = 3;
/// What an element takes for a gradient it is painted with: the gradient is
/// read once, and each user holds little more than its stops.
const REFERENCE_BYTES: usize = 64;
const PAINTED_SHARE: usize = 100;
/// What a declaration of a style sheet takes for each selector of its rule.
const DECLARATION_BYTES: usize = 48;
/// References kept from style sheets.
const MAX_STYLED_REFERENCES: usize = 5_000_000;
/// What the writer keeps for each time a picture is drawn: for a shape, a
/// group or a letter, and for a point of a path.
const DRAWN_NODE_BYTES: f64 = 100.0;
const DRAWN_POINT_BYTES: f64 = 20.0;
/// How deep an element may refer to one that refers to another.
const MAX_REFERENCE_DEPTH: usize = 256;
/// How deep elements may stand in one another once all that is referred to is
/// written out. The reader and the writer call themselves for each level, and
/// a server's threads have a small stack. Drawings go some dozens deep.
const MAX_LEVELS: usize = 400;
/// XML nodes in a picture, blanks and all.
const MAX_XML_NODES: u32 = 8_000_000;
/// The longest packed picture: a byte unpacks to a thousand at most, and the
/// reader has no limit of its own.
const MAX_PACKED_LENGTH: usize = 1 << 20;
/// The largest number let through where arcs are drawn from it. The reader
/// cuts an arc into more pieces the larger it is, and one without end into
/// pieces without end.
const MAX_ARC_NUMBER: f64 = 1e15;
/// The side, in points, of a picture placed at its own size.
const USUAL_PLACED_SIDE: f32 = 1000.0;
/// Pixels of the bitmaps held at one time to draw a filter.
const MAX_HELD_PIXELS: f64 = 3.5e8;
/// Pixels of a photograph inside a picture: as many as the largest cameras
/// take.
const MAX_PHOTO_PIXELS: u64 = 151_000_000;
/// How fast the writer draws the bitmaps of a filter: a step of it, a pixel
/// looked up around another, and a shape filled, in pixels a second.
const STEP_SPEED: f64 = 4e8;
const LOOK_SPEED: f64 = 1e9;
const FILL_SPEED: f64 = 1e9;
/// Rules of a style sheet held against elements in a second.
const RULE_SPEED: f64 = 1e7;
/// Declarations given to an element in a second.
const DECLARATION_SPEED: f64 = 1e8;
/// Pairs of letters a second: the reader goes through a text again for each.
const TEXT_SPEED: f64 = 3.5e9;
/// What all SVG pictures of a document may take: some three gigabytes with
/// the rest of it, and a few minutes. Nine plots of 40,000 markers take a
/// quarter of that, nine metafiles of 100,000 lines half.
const DOCUMENT_BYTES: f64 = 2.5e9;
const DOCUMENT_SECONDS: f64 = 180.0;
/// Bitmaps inside pictures that the writer may hold unpacked at one time: one
/// for each of its threads, on a large machine.
const UNPACKED_AT_ONCE: usize = 16;
/// What those may take together: sixteen photographs of an ordinary camera,
/// or two of the largest.
const MAX_UNPACKED_BYTES: usize = 2_500_000_000;
/// Different unsafe gradients kept.
const MAX_FAULTS: usize = 4096;
const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";

/// What became of a picture.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Checked {
    /// Safe as it is.
    Safe,
    /// Safe with these bytes.
    Mended(Vec<u8>, Losses),
    /// Cannot be read, or takes too much.
    Refused,
}

/// What a mended picture lost.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Losses {
    /// Gradients in it are plain colours now.
    pub(crate) has_plain_gradient: bool,
    /// Pictures inside it are gone: links, or damaged.
    pub(crate) has_cut_element: bool,
}

/// How a document shows a picture.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Placed {
    /// Its longer side in points, where it is largest.
    pub(crate) side: f32,
    pub(crate) uses: usize,
    /// In how many sizes: what a filter draws is kept once for each.
    pub(crate) sizes: usize,
}

impl Default for Placed {
    fn default() -> Self {
        Self {
            side: USUAL_PLACED_SIDE,
            uses: 1,
            sizes: 1,
        }
    }
}

/// What is left for the SVG pictures of one document: all of them stay read
/// until it is written.
pub(crate) struct Room {
    bytes: f64,
    seconds: f64,
    unpacked: Unpacked,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            bytes: DOCUMENT_BYTES,
            seconds: DOCUMENT_SECONDS,
            unpacked: Unpacked::default(),
        }
    }
}

/// The bytes of the largest bitmaps, which may all be unpacked at one time.
#[derive(Debug, Clone, Default)]
struct Unpacked(Vec<usize>);

impl Unpacked {
    /// Count a bitmap in, and tell whether there is memory for it.
    fn admits(&mut self, bytes: usize) -> bool {
        let place = self.0.partition_point(|other| *other >= bytes);
        self.0.insert(place, bytes);
        self.0.truncate(UNPACKED_AT_ONCE);
        self.0
            .iter()
            .fold(0, |sum: usize, own| sum.saturating_add(*own))
            <= MAX_UNPACKED_BYTES
    }
}

/// What a picture takes.
#[derive(Debug, Clone, Copy, Default)]
struct Cost {
    bytes: f64,
    /// For each time it is drawn.
    bytes_drawn: f64,
    seconds_drawn: f64,
    /// For each size it is drawn in.
    bytes_kept: f64,
}

/// Check an SVG picture and take what it needs from `room`. `font` gives any
/// face, asked for only when the picture sets text in a gradient.
pub(crate) fn check(
    data: &[u8],
    placed: Placed,
    room: &mut Room,
    font: impl Fn() -> Option<typst::text::Font>,
) -> Checked {
    // The SVG reader itself panics on some numbers.
    let nested = Arc::new(Nested::new(room));
    let checked = catch_unwind(AssertUnwindSafe(|| {
        check_or_panic(data, placed, room.bytes, &nested, font)
    }));
    // Reading takes its time whatever comes of it.
    room.seconds = nested.seconds_left();
    let Ok(Some((checked, cost))) = checked else {
        return Checked::Refused;
    };
    let uses = placed.uses.max(1) as f64;
    let seconds = cost.seconds_drawn * uses;
    let bytes = cost.bytes + cost.bytes_drawn * uses + cost.bytes_kept * placed.sizes.max(1) as f64;
    if bytes > room.bytes || seconds > room.seconds {
        return Checked::Refused;
    }
    room.bytes -= bytes;
    room.seconds -= seconds;
    room.unpacked = nested.unpacked().clone();
    checked
}

/// The bytes of a picture, unpacked if need be.
fn unpacked(data: &[u8]) -> Option<Cow<'_, [u8]>> {
    if !data.starts_with(&[0x1f, 0x8b]) {
        return Some(data.into());
    }
    (data.len() <= MAX_PACKED_LENGTH).then_some(())?;
    Some(usvg::decompress_svgz(data).ok()?.into())
}

/// The text of a picture, in whatever encoding; owned if it had to be
/// changed. Typst reads UTF-8 alone, and XML knows no control characters.
pub(crate) fn text_of(data: &[u8]) -> Cow<'_, str> {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().copied().map(unit).collect();
        String::from_utf16_lossy(&units)
    };
    let text: Cow<str> = match data {
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes).into(),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes).into(),
        [b'<', 0, ..] => wide(data, u16::from_le_bytes).into(),
        [0, b'<', ..] => wide(data, u16::from_be_bytes).into(),
        _ => match std::str::from_utf8(data) {
            Ok(text) => text.into(),
            Err(_) => data
                .iter()
                .map(|byte| western(*byte))
                .collect::<String>()
                .into(),
        },
    };
    let is_control = |character: char| matches!(character, '\0'..='\x08' | '\x0B' | '\x0C' | '\x0E'..='\x1F' | '\u{FFFE}' | '\u{FFFF}');
    if text.contains(is_control) {
        text.replace(is_control, " ").into()
    } else {
        text
    }
}

/// A byte of Windows-1252, which holds ISO-8859-1.
fn western(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9F => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

fn check_or_panic(
    data: &[u8],
    placed: Placed,
    most_bytes: f64,
    nested: &Arc<Nested>,
    font: impl Fn() -> Option<typst::text::Font>,
) -> Option<(Checked, Cost)> {
    let data = unpacked(data)?;
    let mut text = text_of(&data);
    let mut is_changed = matches!(text, Cow::Owned(_));
    let mut losses = Losses::default();
    // Without a face the reader leaves text out, and its gradients with it.
    let needs_font =
        text.contains("<!ENTITY") || text.contains("text") && text.contains("linearGradient");
    let reader = Reader::new(
        needs_font.then(font).flatten(),
        most_bytes as usize,
        placed.side,
        nested,
    );
    let mut read = reader.read(&text);
    // A gradient of a picture inside cannot be mended there.
    let is_past_mending = |read: &Result<Read, Trouble>| match read {
        Ok(read) => !read.faults.is_empty() && reader.mended(&text, &read.faults).is_none(),
        Err(trouble) => *trouble == Trouble::Element,
    };
    if is_past_mending(&read) {
        text = reader.without_bad_elements(&text)?.into();
        losses.has_cut_element = true;
        is_changed = true;
        read = reader.read(&text);
    }
    let read = read.ok()?;
    if !read.faults.is_empty() {
        text = reader.mended(&text, &read.faults)?.into();
        losses.has_plain_gradient = true;
        is_changed = true;
    }
    let checked = if is_changed {
        Checked::Mended(text.into_owned().into_bytes(), losses)
    } else {
        Checked::Safe
    };
    Some((checked, read.cost))
}

/// Reads pictures as Typst does, but for the fonts.
struct Reader {
    options: usvg::Options<'static>,
    units_per_em: f32,
    most_bytes: usize,
    placed_side: f32,
    nested: Arc<Nested>,
}

/// What the pictures inside a picture came to.
struct Nested {
    bytes: AtomicUsize,
    /// What is left of the document's time, for these and the picture itself.
    seconds: Mutex<f64>,
    /// Whether one takes more than there is.
    is_too_much: AtomicBool,
    /// Whether one is a link, for which Typst looks in vain and gives up the
    /// whole document, or is damaged, with the same end.
    is_bad: AtomicBool,
    /// Those of the document, before this picture and with it.
    unpacked_before: Unpacked,
    unpacked: Mutex<Unpacked>,
    /// Those looked at, by their hash: whether each is whole.
    known: Mutex<HashMap<u64, bool>>,
}

impl Nested {
    fn new(room: &Room) -> Self {
        Self {
            bytes: AtomicUsize::new(0),
            seconds: Mutex::new(room.seconds),
            unpacked_before: room.unpacked.clone(),
            unpacked: Mutex::new(room.unpacked.clone()),
            is_too_much: AtomicBool::new(false),
            is_bad: AtomicBool::new(false),
            known: Mutex::default(),
        }
    }

    fn seconds_left(&self) -> f64 {
        *self.seconds.lock().unwrap_or_else(|lock| lock.into_inner())
    }

    fn unpacked(&self) -> MutexGuard<'_, Unpacked> {
        self.unpacked
            .lock()
            .unwrap_or_else(|lock| lock.into_inner())
    }

    /// Take time for reading, if there is as much.
    fn spend(&self, seconds: f64) -> bool {
        let mut left = self.seconds.lock().unwrap_or_else(|lock| lock.into_inner());
        let is_enough = seconds <= *left;
        if is_enough {
            *left -= seconds;
        }
        is_enough
    }

    fn start(&self) {
        self.bytes.store(0, Ordering::Relaxed);
        *self.unpacked() = self.unpacked_before.clone();
        self.is_too_much.store(false, Ordering::Relaxed);
        self.is_bad.store(false, Ordering::Relaxed);
    }

    /// Whether a picture may be read. An unread one leaves its mark.
    fn admits(&self, kind: &str, data: &[u8], most_bytes: usize) -> bool {
        if self.is_too_much.load(Ordering::Relaxed) {
            return false;
        }
        let known = |look: &dyn Fn() -> bool| {
            let mut hasher = DefaultHasher::new();
            data.hash(&mut hasher);
            let mut known = self.known.lock().unwrap_or_else(|lock| lock.into_inner());
            *known.entry(hasher.finish()).or_insert_with(look)
        };
        let mut unpacked: usize = 0;
        let bytes = if data.starts_with(b"\x89PNG") {
            let left = most_bytes.saturating_sub(self.bytes.load(Ordering::Relaxed));
            match bytes_of_png(data) {
                Some(bytes) if bytes > left => usize::MAX / 2,
                Some(bytes) if known(&|| is_whole_png(data)) => {
                    unpacked = unpacked_png(data);
                    bytes
                }
                _ => {
                    self.is_bad.store(true, Ordering::Relaxed);
                    return false;
                }
            }
        } else if data.starts_with(b"GIF8") || data.starts_with(b"RIFF") {
            if !known(&|| is_whole_picture(data)) {
                self.is_bad.store(true, Ordering::Relaxed);
                return false;
            }
            let pixels = pixels_of(data);
            unpacked = pixels.saturating_mul(8);
            data.len() + pixels
        } else if data.starts_with(&[0xFF, 0xD8]) || !matches!(kind, "image/svg+xml" | "text/plain")
        {
            data.len()
        } else {
            match weight_of_nested(data, most_bytes) {
                Ok(weight) if self.spend(weight.seconds) => weight.bytes,
                Ok(_) => usize::MAX / 2,
                Err(Trouble::Element) => {
                    self.is_bad.store(true, Ordering::Relaxed);
                    return false;
                }
                Err(Trouble::Whole) => usize::MAX / 2,
            }
        };
        let before = self
            .bytes
            .fetch_add(bytes.min(most_bytes), Ordering::Relaxed);
        // Each step past the limit is the last, so the sum never overflows.
        let is_admitted = before.saturating_add(bytes) <= most_bytes
            && (unpacked == 0 || self.unpacked().admits(unpacked));
        if !is_admitted {
            self.is_too_much.store(true, Ordering::Relaxed);
        }
        is_admitted && !self.is_too_much.load(Ordering::Relaxed)
    }
}

fn pixels_of(data: &[u8]) -> usize {
    (image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format())
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
        .map_or(0, |(width, height)| width as usize * height as usize)
}

fn is_whole_picture(data: &[u8]) -> bool {
    pixels_of(data) as u64 <= MAX_PHOTO_PIXELS && image::load_from_memory(data).is_ok()
}

/// What a PNG takes once read. Several of eight bits are packed for the
/// document at a time, not all; one of sixteen stays as it is.
fn bytes_of_png(data: &[u8]) -> Option<usize> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::EXPAND);
    let reader = decoder.read_info().ok()?;
    let decoded = match reader.info().bit_depth {
        png::BitDepth::Sixteen => reader.output_buffer_size()?,
        _ => reader.info().width as usize * reader.info().height as usize,
    };
    data.len().checked_add(decoded)
}

/// What a PNG takes while the writer packs it: its pixels, and as much again
/// to take them apart into colours and transparency.
fn unpacked_png(data: &[u8]) -> usize {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::EXPAND);
    (decoder.read_info().ok())
        .and_then(|reader| reader.output_buffer_size())
        .map_or(0, |bytes| bytes.saturating_mul(2))
}

/// Whether the writer can read a PNG, told as it reads it.
fn is_whole_png(data: &[u8]) -> bool {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::EXPAND);
    let Ok(mut reader) = decoder.read_info() else {
        return false;
    };
    let info = reader.info();
    if u64::from(info.width) * u64::from(info.height) > MAX_PHOTO_PIXELS {
        return false;
    }
    let Some(length) = reader.output_buffer_size() else {
        return false;
    };
    reader.next_frame(&mut vec![0; length]).is_ok()
}

/// Why a picture cannot be drawn as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trouble {
    /// An element of it that can be cut out.
    Element,
    Whole,
}

struct Read {
    faults: Vec<Fault>,
    cost: Cost,
}

impl Reader {
    fn new(
        font: Option<typst::text::Font>,
        most_bytes: usize,
        placed_side: f32,
        nested: &Arc<Nested>,
    ) -> Self {
        let (admitting, linked) = (Arc::clone(nested), Arc::clone(nested));
        let resolve_data = usvg::ImageHrefResolver::default_data_resolver();
        let mut options = usvg::Options {
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_data: Box::new(move |kind, data, options| {
                    (admitting.admits(kind, &data, most_bytes)).then_some(())?;
                    resolve_data(kind, data, options)
                }),
                resolve_string: Box::new(move |_, _| {
                    linked.is_bad.store(true, Ordering::Relaxed);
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
            most_bytes,
            placed_side,
            nested: Arc::clone(nested),
        }
    }

    /// The unsafe gradients of a picture, and what it takes.
    fn read(&self, text: &str) -> Result<Read, Trouble> {
        let document = roxmltree::Document::parse_with_options(text, xml_options())
            .map_err(|_| Trouble::Whole)?;
        let weight = weight_of(&document, self.most_bytes)?;
        self.nested
            .spend(weight.seconds)
            .then_some(())
            .ok_or(Trouble::Whole)?;
        self.nested.start();
        let tree =
            usvg::Tree::from_xmltree(&document, &self.options).map_err(|_| Trouble::Whole)?;
        let nested = self.nested.bytes.load(Ordering::Relaxed);
        if self.nested.is_too_much.load(Ordering::Relaxed)
            || weight.bytes.saturating_add(nested) > self.most_bytes
        {
            return Err(Trouble::Whole);
        }
        if self.nested.is_bad.load(Ordering::Relaxed) {
            return Err(Trouble::Element);
        }
        let size = tree.size();
        let longer = size.width().max(size.height());
        let mut walk = Walk {
            units_per_em: self.units_per_em,
            faults: Vec::new(),
            known: HashSet::new(),
            most_nodes: self.most_bytes / NODE_BYTES,
            nodes: 0,
            held_pixels: 0.0,
            seconds: 0.0,
            drawn_bytes: 0.0,
            kept_bytes: 0.0,
            layer_pixels: None,
            // Its longer side is the one it is placed at; both are the
            // longest below.
            points_per_unit: self.placed_side / MAX_PLACED_SIDE * size.width().min(size.height())
                / longer,
        };
        let placed = Transform::from_scale(
            MAX_PLACED_SIDE / size.width(),
            MAX_PLACED_SIDE / size.height(),
        );
        walk.group(tree.root(), placed).ok_or(Trouble::Whole)?;
        Ok(Read {
            faults: walk.faults,
            cost: Cost {
                bytes: (weight.bytes + nested) as f64,
                bytes_drawn: walk.drawn_bytes,
                seconds_drawn: walk.seconds,
                bytes_kept: walk.kept_bytes,
            },
        })
    }

    /// The picture without the elements that spoil it: links to other files,
    /// damaged photographs and arcs without end.
    fn without_bad_elements(&self, text: &str) -> Option<String> {
        let document = roxmltree::Document::parse_with_options(text, xml_options()).ok()?;
        let mut bad: Vec<(Range<usize>, String)> = Vec::new();
        for node in document.descendants() {
            let name = node.tag_name().name();
            let is_bad = match name {
                "image" | "feImage" => href_of(node).is_some_and(|href| {
                    !(name == "feImage" && href.value().starts_with('#'))
                        && !self.can_show(href.value())
                }),
                _ => !has_sane_arcs(node) && node != document.root_element(),
            };
            if is_bad {
                // A step of a filter hands its result on.
                let instead = if name == "feImage" {
                    let result = node.attribute("result").unwrap_or_default();
                    let result = escaped(result);
                    format!(
                        "<feFlood xmlns=\"{SVG_NAMESPACE}\" flood-opacity=\"0\" result=\"{result}\"/>"
                    )
                } else {
                    // Something stays, for the rules that count elements.
                    format!("<g xmlns=\"{SVG_NAMESPACE}\"/>")
                };
                bad.push((node.range(), instead));
            }
        }
        replaced(text, bad)
    }

    /// Whether the picture a link names is there and whole.
    fn can_show(&self, href: &str) -> bool {
        if !href.trim_start().starts_with("data:") {
            return false;
        }
        let href = escaped(href);
        let picture = format!(
            "<svg xmlns=\"{SVG_NAMESPACE}\"><image width=\"1\" height=\"1\" href=\"{href}\"/></svg>"
        );
        (self.read(&picture)).is_ok_and(|read| read.faults.is_empty())
    }

    /// The picture with every unsafe gradient turned into its last colour, or
    /// `None` when the gradients cannot be found in the text.
    fn mended(&self, text: &str, faults: &[Fault]) -> Option<String> {
        let document = roxmltree::Document::parse_with_options(text, xml_options()).ok()?;
        let gradients: Vec<roxmltree::Node> = (document.descendants())
            .filter(|node| {
                node.has_tag_name((SVG_NAMESPACE, "linearGradient"))
                    || node.has_tag_name((SVG_NAMESPACE, "radialGradient"))
            })
            .collect();
        let is_safe = |text: &String| self.read(text).is_ok_and(|read| read.faults.is_empty());
        let some = self
            .numbered_faults(text, &gradients)
            .and_then(|numbered| {
                let originals = Originals::of(text, &gradients, &numbered);
                let mut places = originals.links_outside(&numbered);
                let plain = numbered.iter().filter_map(|(number, shape)| {
                    let own = faults.iter().find(|fault| fault.shape == *shape);
                    let node = gradients.get(*number)?;
                    let (color, opacity) = own.map_or_else(
                        || last_color(*node),
                        |fault| (fault.color.clone(), fault.opacity),
                    );
                    let plain = plain_gradient(*node, &color, opacity);
                    Some((node.range(), plain + &originals.copy(*number)))
                });
                places.extend(plain);
                replaced(text, places)
            })
            .filter(is_safe);
        some.or_else(|| {
            // Which ones cannot be told, so all of them.
            let plain = gradients.iter().map(|node| {
                let (color, opacity) = last_color(*node);
                (node.range(), plain_gradient(*node, &color, opacity))
            });
            replaced(text, plain.collect()).filter(is_safe)
        })
    }

    /// The unsafe ones among a picture's gradients, with their shape as in
    /// [`Fault`]. Each is given its number for a colour, so that one reading
    /// tells them all.
    fn numbered_faults(
        &self,
        text: &str,
        gradients: &[roxmltree::Node],
    ) -> Option<BTreeMap<usize, String>> {
        let numbered = gradients.iter().enumerate().filter_map(|(number, node)| {
            let source = text.get(node.range())?;
            let name_end = source.find(|c: char| c.is_whitespace() || c == '/' || c == '>')?;
            let name = source.get(1..name_end)?;
            let prefix = name.split_once(':').map_or("", |(prefix, _)| prefix);
            let colon = if prefix.is_empty() { "" } else { ":" };
            let open = match node.first_child() {
                Some(child) => text.get(node.range().start..child.range().start)?,
                None => {
                    let end = source.rfind("/>").or_else(|| source.find("></"))?;
                    source.get(..end)?
                }
            };
            let open = open.strip_suffix('>').unwrap_or(open);
            let stop = |offset: u8| {
                let color = number + 1;
                format!("<{prefix}{colon}stop offset=\"{offset}\" style=\"stop-color:#{color:06x};stop-opacity:1\"/>")
            };
            Some((node.range(), format!("{open}>{}{}</{name}>", stop(0), stop(1))))
        });
        let text = replaced(text, numbered.collect())?;
        let faults = self.read(&text).ok()?.faults;
        faults
            .into_iter()
            .map(|fault| {
                let number = usize::from_str_radix(fault.color.get(1..)?, 16).ok()?;
                Some((number.checked_sub(1)?, fault.shape))
            })
            .collect()
    }
}

/// The unsafe gradients that others take their stops from, which are kept
/// under another name for them.
struct Originals<'a, 'input> {
    text: &'a str,
    gradients: &'a [roxmltree::Node<'a, 'input>],
    /// The gradient each one refers to.
    parents: Vec<Option<usize>>,
    kept: HashSet<usize>,
    suffix: String,
}

impl<'a, 'input> Originals<'a, 'input> {
    fn of(
        text: &'a str,
        gradients: &'a [roxmltree::Node<'a, 'input>],
        unsafe_ones: &BTreeMap<usize, String>,
    ) -> Self {
        let numbers: HashMap<&str, usize> = (gradients.iter().enumerate())
            .filter_map(|(number, node)| Some((node.attribute("id")?, number)))
            .collect();
        let parents: Vec<Option<usize>> = (gradients.iter())
            .map(|node| {
                let name = href_of(*node)?.value().trim().strip_prefix('#')?;
                numbers.get(name).copied()
            })
            .collect();
        let mut kept = HashSet::new();
        for number in (0..gradients.len()).filter(|number| !unsafe_ones.contains_key(number)) {
            let mut parent = parents[number];
            while let Some(number) = parent.filter(|number| unsafe_ones.contains_key(number)) {
                if !kept.insert(number) {
                    break;
                }
                parent = parents[number];
            }
        }
        let mut suffix = "-whole".to_string();
        while text.contains(&suffix) {
            suffix.push('-');
        }
        Self {
            text,
            gradients,
            parents,
            kept,
            suffix,
        }
    }

    fn name(&self, number: usize) -> String {
        let id = self.gradients[number].attribute("id").unwrap_or_default();
        escaped(id) + &self.suffix
    }

    /// Where a gradient names one that is kept, and what to write there.
    fn link(&self, number: usize) -> Option<(Range<usize>, String)> {
        let parent = self.parents[number].filter(|parent| self.kept.contains(parent))?;
        let place = href_of(self.gradients[number])?.range_value();
        Some((place, format!("#{}", self.name(parent))))
    }

    /// The links of all gradients that stay as they are.
    fn links_outside(&self, unsafe_ones: &BTreeMap<usize, String>) -> Vec<(Range<usize>, String)> {
        (0..self.gradients.len())
            .filter(|number| !unsafe_ones.contains_key(number))
            .filter_map(|number| self.link(number))
            .collect()
    }

    /// The gradient under its other name, if it is kept.
    fn copy(&self, number: usize) -> String {
        let copy = || {
            let node = self.gradients[number];
            let range = node.range();
            let id = node.attribute_node("id")?.range_value();
            let places = (self.link(number).into_iter())
                .chain([(id, self.name(number))])
                .map(|(place, name)| {
                    let start = place.start.checked_sub(range.start)?;
                    Some((start..place.end.checked_sub(range.start)?, name))
                });
            replaced(
                self.text.get(range.clone())?,
                places.collect::<Option<_>>()?,
            )
        };
        (self.kept.contains(&number).then(copy).flatten()).unwrap_or_default()
    }
}

/// The link the reader heeds: the first, whether of XLink or not.
fn href_of<'a, 'input>(
    node: roxmltree::Node<'a, 'input>,
) -> Option<roxmltree::Attribute<'a, 'input>> {
    const XLINK_NAMESPACE: &str = "http://www.w3.org/1999/xlink";
    node.attributes().find(|attribute| {
        attribute.name() == "href"
            && matches!(
                attribute.namespace(),
                None | Some(XLINK_NAMESPACE | SVG_NAMESPACE)
            )
    })
}

/// `text` with each of the places in it replaced.
pub(crate) fn replaced(text: &str, mut places: Vec<(Range<usize>, String)>) -> Option<String> {
    places.sort_by_key(|(range, _)| range.start);
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (range, instead) in places {
        // One inside another, or told of twice.
        if range.start < done {
            continue;
        }
        out.push_str(text.get(done..range.start)?);
        out.push_str(&instead);
        done = range.end;
    }
    out.push_str(text.get(done..)?);
    Some(out)
}

fn escaped(value: &str) -> String {
    (value.replace('&', "&amp;"))
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

/// A gradient element of a single stop, which is a plain colour.
fn plain_gradient(node: roxmltree::Node, color: &str, opacity: f32) -> String {
    let id = escaped(node.attribute("id").unwrap_or_default());
    format!(
        "<linearGradient xmlns=\"{SVG_NAMESPACE}\" id=\"{id}\">\
         <stop offset=\"0\" style=\"stop-color:{color};stop-opacity:{opacity}\"/>\
         </linearGradient>"
    )
}

/// The colour a gradient element states last, as far as that is plain to see.
fn last_color(node: roxmltree::Node) -> (String, f32) {
    let stated = |stop: roxmltree::Node| {
        let style = stop.attribute("style").unwrap_or_default();
        (style.split(';').filter_map(|part| part.split_once(':')))
            .find(|(name, _)| name.trim() == "stop-color")
            .map(|(_, value)| value.trim().to_string())
            .or_else(|| stop.attribute("stop-color").map(str::to_string))
    };
    let color = (node.children().rev())
        .find(|child| child.tag_name().name() == "stop")
        .and_then(stated)
        .filter(|color| (color.chars()).all(|c| c.is_ascii_alphanumeric() || c == '#'));
    (color.unwrap_or_else(|| "#808080".to_string()), 1.0)
}

/// [`weight_of`] for a picture inside a picture.
fn weight_of_nested(data: &[u8], most_bytes: usize) -> Result<Weight, Trouble> {
    let data = unpacked(data).ok_or(Trouble::Element)?;
    let Some(document) = (std::str::from_utf8(&data).ok())
        .and_then(|text| roxmltree::Document::parse_with_options(text, xml_options()).ok())
    else {
        // The reader leaves out what is no SVG.
        return Ok(Weight {
            bytes: data.len(),
            seconds: 0.0,
        });
    };
    weight_of(&document, most_bytes)
}

/// What reading a document takes.
struct Weight {
    bytes: usize,
    seconds: f64,
}

/// What the reader makes of a document, unless that is too much or would
/// never come to an end. It writes an element out again for most references
/// to it, so that a few that refer to one another twice make thousands of
/// millions.
fn weight_of(document: &roxmltree::Document, most_bytes: usize) -> Result<Weight, Trouble> {
    if !has_sane_arcs(document.root_element()) {
        return Err(Trouble::Whole);
    }
    if !document.descendants().all(has_sane_arcs) {
        return Err(Trouble::Element);
    }
    let sheets: Vec<Cow<str>> = (document.descendants())
        .filter(|node| node.tag_name().name() == "style")
        .map(|node| without_comments(node.text().unwrap_or_default()))
        .collect();
    let mut references = References {
        elements: (document.descendants())
            .filter_map(|node| Some((node.attribute("id")?, node)))
            .collect(),
        styles: HashMap::new(),
        styled: 0,
        sizes: HashMap::new(),
        most_bytes,
    };
    let mut rules = Rules::default();
    for sheet in &sheets {
        rules.add(sheet);
    }
    // Told before any of it is written out, here or by the reader.
    let rule_bytes = rules.declared.saturating_mul(DECLARATION_BYTES);
    if rule_bytes > most_bytes || !sheets.iter().all(|sheet| references.add_styles(sheet)) {
        return Err(Trouble::Whole);
    }
    let mut elements = 0_usize;
    let mut seconds = 0.0;
    for node in document.descendants().filter(roxmltree::Node::is_element) {
        elements += 1;
        if node.tag_name().name() == "text" {
            let words = node.descendants().filter(roxmltree::Node::is_text);
            let letters: usize = words.filter_map(|word| word.text()).map(str::len).sum();
            seconds += (letters as f64).powi(2) / TEXT_SPEED;
        }
    }
    let Size { bytes, levels } = references.size(document.root_element(), None, 0);
    let bytes = bytes.saturating_add(rule_bytes);
    if bytes > most_bytes || levels > MAX_LEVELS {
        return Err(Trouble::Whole);
    }
    Ok(Weight {
        bytes,
        seconds: seconds
            + elements as f64 * rules.selectors as f64 / RULE_SPEED
            + elements as f64 * rules.declared as f64 / DECLARATION_SPEED,
    })
}

/// What the rules of style sheets come to: the reader makes one with all its
/// declarations of each selector between commas.
#[derive(Default)]
struct Rules {
    selectors: usize,
    /// Declarations, with one for the selector itself.
    declared: usize,
}

impl Rules {
    fn add(&mut self, sheet: &str) {
        let mut selectors = 1;
        for rule in sheet.split('}') {
            // One without a selector is the rest of the last, after a bracket
            // inside quotes.
            let style = if let Some((selector, style)) = rule.rsplit_once('{') {
                selectors = 1 + selector.matches(',').count();
                self.selectors += selectors;
                style
            } else {
                rule
            };
            let declarations = 2 + style.matches(';').count();
            self.declared = (self.declared).saturating_add(selectors.saturating_mul(declarations));
        }
    }
}

pub(crate) fn without_comments(sheet: &str) -> Cow<'_, str> {
    if !sheet.contains("/*") {
        return sheet.into();
    }
    let mut parts = sheet.split("/*");
    let first = parts.next().unwrap_or_default().to_string();
    parts
        .fold(first, |mut text, part| {
            text.push_str(part.split_once("*/").map_or("", |(_, rest)| rest));
            text
        })
        .into()
}

/// The names in every `url(#name)`, or the one in `#name`.
pub(crate) fn names_in(value: &str) -> impl Iterator<Item = &str> {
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

/// What an element comes to with all it refers to.
#[derive(Clone, Copy)]
struct Size {
    bytes: usize,
    levels: usize,
}

impl Size {
    const TOO_MUCH: Self = Self {
        bytes: usize::MAX,
        levels: usize::MAX,
    };
}

struct References<'a, 'input> {
    elements: HashMap<&'a str, roxmltree::Node<'a, 'input>>,
    /// What style sheets refer to for a class (`.`), an id (`#`), a tag
    /// (` `) or anything (`*`): the property and the name.
    styles: HashMap<(char, &'a str), Vec<(&'a str, &'a str)>>,
    /// How many those are together.
    styled: usize,
    /// The size of each element referred to; too much while it is being
    /// told, so that no circle gets through.
    sizes: HashMap<&'a str, Size>,
    most_bytes: usize,
}

impl<'a, 'input> References<'a, 'input> {
    /// `false` if they are too many.
    #[must_use]
    fn add_styles(&mut self, sheet: &'a str) -> bool {
        const NEVER_MATCHED: [&str; 5] = [":hover", ":active", ":focus", ":link", ":visited"];
        for rule in sheet.split('}') {
            let (selector, style) = rule.rsplit_once('{').unwrap_or(("*", rule));
            let mut found: Vec<_> = references_in(style)
                .filter(|(_, name)| self.elements.contains_key(name))
                .collect();
            found.sort_unstable();
            found.dedup();
            if found.is_empty() {
                continue;
            }
            let is_apart =
                |character: char| character.is_whitespace() || ",>+~/".contains(character);
            for part in selector.split(is_apart).filter(|part| !part.is_empty()) {
                // Nothing is pointed at on a page.
                if NEVER_MATCHED.iter().any(|state| part.ends_with(state)) {
                    continue;
                }
                self.styled += found.len();
                if self.styled > MAX_STYLED_REFERENCES {
                    return false;
                }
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
        true
    }

    fn is_gradient(&self, name: &str) -> bool {
        (self.elements.get(name)).is_some_and(|element| {
            matches!(
                element.tag_name().name(),
                "linearGradient" | "radialGradient"
            )
        })
    }

    /// The size of an element with all in it, written out. `name` is its own.
    fn size(
        &mut self,
        element: roxmltree::Node<'a, 'input>,
        name: Option<&'a str>,
        depth: usize,
    ) -> Size {
        const HOLD_TEXT: [&str; 5] = ["text", "tspan", "textPath", "tref", "a"];
        if depth > MAX_REFERENCE_DEPTH {
            return Size::TOO_MUCH;
        }
        let mut weight: usize = 0;
        let mut above = Vec::new();
        let mut levels = 0_usize;
        for node in element.descendants() {
            while above
                .last()
                .is_some_and(|last| Some(*last) != node.parent())
            {
                above.pop();
            }
            above.push(node);
            let level = above.len();
            levels = levels.max(level);
            if !node.is_element() {
                let is_set = node.is_text()
                    && (node.parent())
                        .is_some_and(|parent| HOLD_TEXT.contains(&parent.tag_name().name()));
                if is_set {
                    let length = node.text().map_or(0, str::len);
                    weight = weight.saturating_add(length.saturating_mul(CHARACTER_BYTES));
                }
                continue;
            }
            weight = weight.saturating_add(NODE_BYTES);
            let mut found: Vec<(&str, &str)> = Vec::new();
            for attribute in node.attributes() {
                let (name, value) = (attribute.name(), attribute.value());
                weight = weight.saturating_add(value.len().saturating_mul(ATTRIBUTE_BYTES));
                match name {
                    "style" => found.extend(references_in(value)),
                    "href" if node.tag_name().name() == "a" || !value.starts_with('#') => {}
                    _ => found.extend(names_in(value).map(|id| (name, id))),
                }
            }
            if !self.styles.is_empty() {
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
            for (property, referred) in found {
                // The reader heeds no reference from an element to itself.
                if name == Some(referred) {
                    continue;
                }
                let own = self.size_of_name(referred, depth);
                levels = levels.max(own.levels.saturating_add(level));
                if own.bytes > 0 {
                    let each = if self.is_gradient(referred) {
                        REFERENCE_BYTES + own.bytes / PAINTED_SHARE
                    } else {
                        own.bytes
                    };
                    weight = weight.saturating_add(each.saturating_mul(uses_of(property, node)));
                }
            }
            if weight > self.most_bytes {
                return Size::TOO_MUCH;
            }
        }
        Size {
            bytes: weight,
            levels,
        }
    }

    fn size_of_name(&mut self, name: &'a str, depth: usize) -> Size {
        if let Some(size) = self.sizes.get(name) {
            return *size;
        }
        let Some(element) = self.elements.get(name).copied() else {
            return Size {
                bytes: 0,
                levels: 0,
            };
        };
        self.sizes.insert(name, Size::TOO_MUCH);
        let size = self.size(element, Some(name), depth + 1);
        self.sizes.insert(name, size);
        size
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

/// Whether every number an arc of an element may come from is small enough to
/// draw it.
fn has_sane_arcs(node: roxmltree::Node) -> bool {
    let is_round = (["r", "rx", "ry"].iter()).any(|name| node.has_attribute(*name));
    node.attributes().all(|attribute| {
        let value = attribute.value();
        match attribute.name() {
            "d" => !value.contains(['a', 'A']) || has_small_numbers(value),
            "r" | "rx" | "ry" | "viewBox" | "font-size" => has_small_numbers(value),
            "x" | "y" | "cx" | "cy" | "width" | "height" => !is_round || has_small_numbers(value),
            _ => true,
        }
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

pub(crate) fn xml_options<'a>() -> roxmltree::ParsingOptions<'a> {
    roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: MAX_XML_NODES,
        ..Default::default()
    }
}

/// A gradient the writer cannot be given.
#[derive(Debug, Clone, PartialEq)]
struct Fault {
    /// Its numbers and its matrix.
    shape: String,
    /// Its last stop.
    color: String,
    opacity: f32,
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
    known: HashSet<String>,
    most_nodes: usize,
    nodes: usize,
    /// Bitmaps held where the walk stands, inside a filter.
    held_pixels: f64,
    seconds: f64,
    /// The bitmaps that go into the document, packed, and once more while it is
    /// put together: noise hardly packs.
    kept_bytes: f64,
    /// What goes into the document anew each time the picture is drawn.
    drawn_bytes: f64,
    /// The size of the bitmap drawn on, inside a filter.
    layer_pixels: Option<f64>,
    /// What turns the units of the matrices at hand to points.
    points_per_unit: f32,
}

impl Walk {
    fn count(&mut self) -> Option<()> {
        self.nodes += 1;
        if self.layer_pixels.is_none() {
            self.drawn_bytes += DRAWN_NODE_BYTES;
        }
        (self.nodes <= self.most_nodes).then_some(())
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
        self.seconds += pixels / STEP_SPEED;
        (self.held_pixels <= MAX_HELD_PIXELS).then_some(())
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
            self.hold(self.layer_pixels.unwrap_or(0.0))?;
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
            let is_noise = (group
                .filters()
                .iter()
                .flat_map(|filter| filter.primitives()))
            .any(|step| matches!(step.kind(), Kind::Turbulence(_)));
            self.kept_bytes += pixels * if is_noise { 10.0 } else { 0.8 };
        }
        self.layer_pixels = Some(pixels);
        // The bitmap itself, and what the steps of a filter leave: about
        // every second is a new one.
        let steps = (group.filters().iter()).map(|filter| filter.primitives().len());
        let steps = steps.sum::<usize>() as f64;
        self.hold(pixels * (2.0 + steps / 2.0))?;
        self.seconds += pixels * steps / STEP_SPEED;
        let across = |radius: f32, side: f32| {
            (f64::from(radius * scale).ceil() * 2.0 + 1.0).min(f64::from(side * scale) + 1.0)
        };
        for filter in group.filters() {
            for primitive in filter.primitives() {
                let looks = match primitive.kind() {
                    Kind::Morphology(shape) => {
                        across(shape.radius_x().get(), own.width())
                            * across(shape.radius_y().get(), own.height())
                    }
                    Kind::ConvolveMatrix(filter) => {
                        f64::from(filter.matrix().columns()) * f64::from(filter.matrix().rows())
                    }
                    Kind::Turbulence(filter) => f64::from(filter.num_octaves()) * 32.0,
                    Kind::Image(image) => {
                        self.own_page(image.root(), matrix)?;
                        0.0
                    }
                    _ => 0.0,
                };
                self.seconds += pixels * looks / LOOK_SPEED;
            }
        }
        Some(())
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
        if let Some(layer) = self.layer_pixels {
            // No more of it is drawn than the bitmap holds.
            let pixels = (Rect::from_xywh(0.0, 0.0, bounds.width(), bounds.height()))
                .and_then(|bounds| self.pixels(bounds, matrix))
                .map_or(layer, |(pixels, _)| pixels.min(layer));
            self.seconds += pixels / FILL_SPEED;
        } else {
            self.drawn_bytes += path.data().points().len() as f64 * DRAWN_POINT_BYTES;
        }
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
        let shape = format!("{numbers:?} {matrix:?}");
        if self.known.insert(format!("{shape} {color} {opacity}")) {
            self.faults.push(Fault {
                shape,
                color,
                opacity,
            });
        }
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
