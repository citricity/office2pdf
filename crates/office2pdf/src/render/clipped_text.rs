//! Leave glyphs that no clip lets show out of the PDF's text layer.
//!
//! Several layouts draw content in full and clip it to a window: a merged
//! line or a spilled cell value that crosses a page-column edge is drawn on
//! both pages, each clipped to its own columns; a chart, picture or text box
//! that crosses a page break or a page-column edge is drawn on every page it
//! touches and clipped to that page's print area; a cell's overflowing text
//! is clipped at its neighbour. The clipped-away part paints nothing, but a
//! PDF clip only hides ink: the glyphs stay in the content stream, and any
//! text extractor that does not intersect each glyph with the clip (most of
//! them, and every one built on a plain content-stream walk) reads them. A
//! converted workbook then carries invisible, extractable copies of text that
//! printed on another page, which Excel's own PDFs never do — and which a
//! reader reviewing the PDF by eye cannot see to redact.
//!
//! This pass walks every completed page with the transform and clip each
//! item is painted under (the page itself is the outermost clip) and drops
//! each glyph whose box lies wholly outside that clip, and each picture that
//! does (an SVG picture, such as a converted EMF preview, carries text of its
//! own). The rule is decided on what is painted, so the pass never changes a
//! pixel:
//!
//! - A glyph any part of which can show stays, so the visible part of a word
//!   cut at a clip edge is still there on every page it shows on.
//! - A word (a run of non-whitespace glyphs) whose first character shows
//!   keeps its clipped-off end too: the page that shows where a word starts
//!   reads the whole word, while the page that shows only its tail reads
//!   just the glyphs it paints.
//!
//! The clip is tracked as the device-space bounding box of each clip curve,
//! intersected down the tree. That box covers at least the area the curve
//! lets through, so a glyph is only ever dropped when it is certainly out of
//! sight. A glyph's box is its ink box from the font's outline (the advance
//! box between the ascender and descender for a glyph without an outline,
//! such as a space). Runs set vertically, where a glyph advances down the
//! line, are left as placed.

use typst::layout::{Abs, Em, Frame, FrameItem, Point, Size, Transform};
use typst::text::{Glyph, TextItem};
use typst::visualize::CurveItem;
use typst_layout::Page;

/// An axis-aligned box in page points.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Bounds {
    fn of_points(points: impl IntoIterator<Item = Point>) -> Option<Self> {
        let mut bounds: Option<Self> = None;
        for point in points {
            let (x, y) = (point.x.to_pt(), point.y.to_pt());
            if !x.is_finite() || !y.is_finite() {
                return None;
            }
            bounds = Some(match bounds {
                None => Self {
                    x0: x,
                    y0: y,
                    x1: x,
                    y1: y,
                },
                Some(b) => Self {
                    x0: b.x0.min(x),
                    y0: b.y0.min(y),
                    x1: b.x1.max(x),
                    y1: b.y1.max(y),
                },
            });
        }
        bounds
    }

    /// The overlap of two boxes; an empty overlap keeps its inverted
    /// extent, so nothing can lie inside it.
    fn intersect(self, other: Self) -> Self {
        Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }

    /// Whether `self` lies wholly outside `clip`. Touching an edge counts as
    /// outside: a box that only meets the clip's boundary paints nothing.
    fn wholly_outside(self, clip: Self) -> bool {
        self.x1 <= clip.x0 || self.x0 >= clip.x1 || self.y1 <= clip.y0 || self.y0 >= clip.y1
    }
}

/// Drop every glyph that no clip lets show, on every page.
pub(super) fn drop_clipped_glyphs(pages: &mut [Page]) {
    for page in pages.iter_mut() {
        let size: Size = page.frame.size();
        let page_box = Bounds {
            x0: 0.0,
            y0: 0.0,
            x1: size.x.to_pt(),
            y1: size.y.to_pt(),
        };
        strip_frame(&mut page.frame, Transform::identity(), page_box);
    }
}

/// Strip `frame`, painted under `transform` and `clip`; whether anything in
/// it changed. A frame with nothing to drop is left untouched, so its shared
/// item list is not copied.
fn strip_frame(frame: &mut Frame, transform: Transform, clip: Bounds) -> bool {
    let mut replacements: Vec<(usize, Vec<(Point, FrameItem)>)> = Vec::new();
    for (index, (position, item)) in frame.items().enumerate() {
        let at: Transform = transform.pre_concat(Transform::translate(position.x, position.y));
        match item {
            FrameItem::Group(group) => {
                let inner: Transform = at.pre_concat(group.transform);
                let inner_clip: Bounds = match &group.clip {
                    Some(curve) => {
                        let points = curve.0.iter().flat_map(|segment| match segment {
                            CurveItem::Move(p) | CurveItem::Line(p) => vec![*p],
                            CurveItem::Cubic(a, b, c) => vec![*a, *b, *c],
                            CurveItem::Close => vec![],
                        });
                        match Bounds::of_points(points.map(|p| p.transform_inf(inner))) {
                            Some(curve_box) => clip.intersect(curve_box),
                            // An empty or non-finite clip curve: keep what is
                            // inside it rather than guess what it hides.
                            None => continue,
                        }
                    }
                    None => clip,
                };
                let mut group = group.clone();
                if strip_frame(&mut group.frame, inner, inner_clip) {
                    replacements.push((index, vec![(*position, FrameItem::Group(group))]));
                }
            }
            FrameItem::Text(text) => {
                if let Some(parts) = strip_text(text, at, clip) {
                    let parts = parts
                        .into_iter()
                        .map(|(dx, part)| {
                            (
                                Point::new(position.x + dx, position.y),
                                FrameItem::Text(part),
                            )
                        })
                        .collect();
                    replacements.push((index, parts));
                }
            }
            // A picture can carry text of its own (an SVG's, such as an EMF
            // preview's). Only a picture wholly out of sight can go: one
            // that partly shows is painted, and its text left, as it is.
            FrameItem::Image(_, size, _) => {
                let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
                    .map(|(fx, fy)| Point::new(size.x * fx, size.y * fy).transform_inf(at));
                if Bounds::of_points(corners).is_some_and(|picture| picture.wholly_outside(clip)) {
                    replacements.push((index, Vec::new()));
                }
            }
            _ => {}
        }
    }
    if replacements.is_empty() {
        return false;
    }
    let mut items: Vec<(Point, FrameItem)> = Vec::with_capacity(frame.items().len());
    let mut pending = replacements.into_iter().peekable();
    for (index, entry) in frame.items().enumerate() {
        match pending.next_if(|(at, _)| *at == index) {
            Some((_, replacement)) => items.extend(replacement),
            None => items.push(entry.clone()),
        }
    }
    frame.clear();
    frame.push_multiple(items);
    true
}

/// The runs of `text` that keep at least one glyph, each with its offset
/// along the run from the item's origin, or `None` when every glyph stays.
fn strip_text(text: &TextItem, transform: Transform, clip: Bounds) -> Option<Vec<(Abs, TextItem)>> {
    if text.glyphs.is_empty()
        || text
            .glyphs
            .iter()
            .any(|glyph| glyph.y_advance != Em::zero())
    {
        return None;
    }
    let size: Abs = text.size;
    let metrics = text.font.metrics();
    let units_per_em: f64 = text.font.units_per_em();
    let mut pens: Vec<Abs> = Vec::with_capacity(text.glyphs.len());
    let mut shows: Vec<bool> = Vec::with_capacity(text.glyphs.len());
    let mut pen: Abs = Abs::zero();
    for glyph in &text.glyphs {
        pens.push(pen);
        let x: f64 = (pen + glyph.x_offset.at(size)).to_pt();
        let y: f64 = -glyph.y_offset.at(size).to_pt();
        let scale: f64 = size.to_pt() / units_per_em;
        let (left, top, right, bottom) = match text
            .font
            .ttf()
            .glyph_bounding_box(ttf_parser::GlyphId(glyph.id))
        {
            Some(ink) => (
                f64::from(ink.x_min) * scale,
                -f64::from(ink.y_max) * scale,
                f64::from(ink.x_max) * scale,
                -f64::from(ink.y_min) * scale,
            ),
            None => (
                0.0,
                -metrics.ascender.at(size).to_pt(),
                glyph.x_advance.at(size).to_pt(),
                -metrics.descender.at(size).to_pt(),
            ),
        };
        let corners = [(left, top), (right, top), (left, bottom), (right, bottom)]
            .map(|(dx, dy)| Point::new(Abs::pt(x + dx), Abs::pt(y + dy)).transform_inf(transform));
        let shown: bool = match Bounds::of_points(corners) {
            Some(ink_box) => !ink_box.wholly_outside(clip),
            None => true,
        };
        shows.push(shown);
        pen += glyph.x_advance.at(size);
    }
    if shows.iter().all(|shown| *shown) {
        return None;
    }

    let keeps: Vec<bool> = keep_whole_words(text, &shows);
    let mut parts: Vec<(Abs, TextItem)> = Vec::new();
    let mut start: Option<usize> = None;
    for index in 0..=text.glyphs.len() {
        let kept: bool = keeps.get(index).copied().unwrap_or(false);
        match (start, kept) {
            (None, true) => start = Some(index),
            (Some(from), false) => {
                parts.push((pens[from], slice_run(text, from..index)));
                start = None;
            }
            _ => {}
        }
    }
    Some(parts)
}

/// Which glyphs stay: every glyph that shows, and the rest of each word whose
/// first character (in reading order) shows.
fn keep_whole_words(text: &TextItem, shows: &[bool]) -> Vec<bool> {
    let mut keeps: Vec<bool> = shows.to_vec();
    let is_space = |glyph: &Glyph| -> bool {
        let source: &str = text.text.get(glyph.range()).unwrap_or("");
        !source.is_empty() && source.chars().all(char::is_whitespace)
    };
    let mut index: usize = 0;
    while index < text.glyphs.len() {
        if is_space(&text.glyphs[index]) {
            index += 1;
            continue;
        }
        let from: usize = index;
        while index < text.glyphs.len() && !is_space(&text.glyphs[index]) {
            index += 1;
        }
        let first: usize = (from..index)
            .min_by_key(|&at| text.glyphs[at].range.start)
            .expect("a word holds at least one glyph");
        if shows[first] {
            keeps[from..index].fill(true);
        }
    }
    keeps
}

/// The glyphs `range` of `text` as an item of their own, carrying just the
/// source text those glyphs were shaped from.
fn slice_run(text: &TextItem, range: std::ops::Range<usize>) -> TextItem {
    let glyphs: &[Glyph] = &text.glyphs[range];
    let low: u16 = glyphs
        .iter()
        .map(|glyph| glyph.range.start)
        .min()
        .unwrap_or(0);
    let high: u16 = glyphs
        .iter()
        .map(|glyph| glyph.range.end)
        .max()
        .unwrap_or(0);
    let mut part: TextItem = text.clone();
    part.text = text
        .text
        .get(usize::from(low)..usize::from(high))
        .unwrap_or("")
        .into();
    part.glyphs = glyphs
        .iter()
        .map(|glyph| {
            let mut glyph: Glyph = glyph.clone();
            glyph.range = glyph.range.start - low..glyph.range.end - low;
            glyph
        })
        .collect();
    part
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "clipped_text_tests.rs"]
mod tests;
