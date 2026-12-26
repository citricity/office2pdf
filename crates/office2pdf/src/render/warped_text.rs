//! Fit WordArt text to its warp.
//!
//! PowerPoint paints warped text as outlines and lays the text itself, unseen,
//! where it would stand unwarped, which is what a reader selects. So does this
//! pass: codegen lays the text out in a clipped box that opens with a
//! [`WARP_MARKER`] metadata, and once Typst has shaped and wrapped it, the
//! glyphs' outlines are drawn along the warp and the glyphs themselves turned
//! clear. Those of Word's old-style WordArt are stretched over their outlines,
//! unless they run along a track.

use typst::foundations::Value;
use typst::introspection::{MetadataElem, Tag};
use typst::layout::{
    Abs, Angle, Axes, Em, Frame, FrameItem, GroupItem, Point, Ratio, Size, Transform,
};
use typst::model::{Destination, LinkMarker};
use typst::syntax::Span;
use typst::text::{Glyph, TextItem};
use typst::visualize::{Color, Curve, CurveItem, FillRule, Geometry, Gradient, Paint, Shape};
use typst_layout::Page;

use super::effects::{TEXT_EFFECTS_MARKER, marker, run_effects, surrounded};
use super::frame_raster::{Bounds, ink_bounds};
use super::plain_text;
use crate::ir::{FrameAlign, WordFit};

use super::warp_outline::{Course, Dot, Rail, Stack, Track, WarpOutline, warp_outline};

/// What the metadata of a box of warped text starts with.
pub(super) const WARP_MARKER: &str = "o2p-warp";

/// The marker's text: the preset, the box, each line's alignment as a share of
/// the free width before it, the adjustments, a letter for each [`Fit`], and
/// the matrix of the camera that looks at the text.
pub(super) fn warp_marker(
    preset: &str,
    (width, height): (f64, f64),
    alignments: &[f64],
    adjustments: &[(String, f64)],
    fit: Fit,
    camera: Option<[f64; 4]>,
    word_lines: Option<&WordLines>,
) -> String {
    let alignments: Vec<String> = alignments.iter().map(f64::to_string).collect();
    let adjustments: Vec<String> = adjustments
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    format!(
        "{WARP_MARKER}|{preset}|{width}|{height}|{}|{}|{}{}|{}|{}",
        alignments.join(","),
        adjustments.join(","),
        if fit.wraps { "w" } else { "" },
        if fit.fills_track { "f" } else { "" },
        camera
            .map(|matrix| matrix.map(|value| value.to_string()).join(","))
            .unwrap_or_default(),
        word_lines.map(WordLines::to_marker).unwrap_or_default(),
    )
}

/// The lines of old-style WordArt from Word.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct WordLines {
    pub(super) fit: WordFit,
    pub(super) count: usize,
    /// Which of them hold more than blanks.
    pub(super) written: Vec<usize>,
    /// The clockwise turn of the shape and where it is aligned across and down
    /// its page.
    pub(super) rotation_deg: f64,
    pub(super) aligns: [Option<FrameAlign>; 2],
}

impl WordLines {
    fn to_marker(&self) -> String {
        let written: Vec<String> = self.written.iter().map(usize::to_string).collect();
        let fit: &str = match self.fit {
            WordFit::Lines => "lines",
            WordFit::Ink => "ink",
        };
        let aligns: String = (self.aligns.iter())
            .map(|align| match align {
                None => '-',
                Some(FrameAlign::Start) => 's',
                Some(FrameAlign::Center) => 'c',
                Some(FrameAlign::End) => 'e',
            })
            .collect();
        format!(
            "{fit}:{}:{}:{}:{aligns}",
            self.count,
            written.join(","),
            self.rotation_deg
        )
    }

    fn parse(marker: &str) -> Option<Self> {
        let mut parts = marker.split(':');
        Some(Self {
            fit: match parts.next()? {
                "lines" => WordFit::Lines,
                "ink" => WordFit::Ink,
                _ => return None,
            },
            count: parts.next()?.parse().ok()?,
            written: (parts.next()?.split(','))
                .filter_map(|index| index.parse().ok())
                .collect(),
            rotation_deg: parts.next()?.parse().ok()?,
            aligns: {
                let mut aligns = parts.next()?.chars().map(|align| match align {
                    's' => Some(FrameAlign::Start),
                    'c' => Some(FrameAlign::Center),
                    'e' => Some(FrameAlign::End),
                    _ => None,
                });
                [aligns.next()?, aligns.next()?]
            },
        })
    }

    /// How Word moves an aligned shape for its ink: what it aligns is the
    /// shape's box, laid on its side where the shape is turned that far,
    /// together with the ink that sticks out of it.
    fn moved_for_ink(&self, ink: &Frame, (width, height): (f64, f64)) -> Transform {
        if self.aligns == [None, None] {
            return Transform::identity();
        }
        let turn = Transform::rotate(Angle::deg(self.rotation_deg));
        let about_centre = turn.pre_concat(Transform::translate(
            Abs::pt(-width / 2.0),
            Abs::pt(-height / 2.0),
        ));
        let Some(ink) = ink_bounds(ink, about_centre) else {
            return Transform::identity();
        };
        let is_on_side: bool = (45.0..135.0).contains(&self.rotation_deg.rem_euclid(180.0));
        let (across, down) = if is_on_side {
            (height / 2.0, width / 2.0)
        } else {
            (width / 2.0, height / 2.0)
        };
        let shift = |align: Option<FrameAlign>, half: f64, from: f64, to: f64| -> f64 {
            let (before, after) = ((-half - from).max(0.0), (to - half).max(0.0));
            match align {
                None => 0.0,
                Some(FrameAlign::Start) => before,
                Some(FrameAlign::Center) => (before - after) / 2.0,
                Some(FrameAlign::End) => -after,
            }
        };
        let (x, y) = (
            shift(self.aligns[0], across, ink[0], ink[2]),
            shift(self.aligns[1], down, ink[1], ink[3]),
        );
        // In the shape's own directions.
        let (sin, cos) = self.rotation_deg.to_radians().sin_cos();
        Transform::translate(Abs::pt(x * cos + y * sin), Abs::pt(y * cos - x * sin))
    }
}

/// What besides the outline sets the size of the text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Fit {
    /// Its lines wrap, which drops the spaces at their ends.
    pub(super) wraps: bool,
    /// Converted from old WordArt, whose text is as large as its track holds.
    pub(super) fills_track: bool,
}

struct Warp {
    fit: Fit,
    width: f64,
    height: f64,
    outline: WarpOutline,
    alignments: Vec<f64>,
    camera: Option<[f64; 4]>,
    word_lines: Option<WordLines>,
}

impl Warp {
    /// How the drawn letters are turned by a camera, or moved by Word.
    fn shown(&self, ink: &Frame, reached: Option<Bounds>) -> Transform {
        if let Some((matrix, bounds)) = self.camera.zip(reached) {
            return shown_about(matrix, bounds);
        }
        (self.word_lines.as_ref()).map_or(Transform::identity(), |lines| {
            lines.moved_for_ink(ink, (self.width, self.height))
        })
    }
}

fn parse_marker(text: &str) -> Option<Warp> {
    let mut parts = text
        .strip_prefix(WARP_MARKER)?
        .strip_prefix('|')?
        .split('|');
    let preset: &str = parts.next()?;
    let width: f64 = parts.next()?.parse().ok()?;
    let height: f64 = parts.next()?.parse().ok()?;
    let alignments: Vec<f64> = parts
        .next()?
        .split(',')
        .filter_map(|value| value.parse().ok())
        .collect();
    let adjustments: Vec<(String, f64)> = parts
        .next()?
        .split(',')
        .filter_map(|entry| {
            let (name, value) = entry.split_once('=')?;
            Some((name.to_string(), value.parse().ok()?))
        })
        .collect();
    let flags: &str = parts.next().unwrap_or_default();
    let camera: Vec<f64> = parts
        .next()?
        .split(',')
        .filter_map(|value| value.parse().ok())
        .collect();
    Some(Warp {
        fit: Fit {
            wraps: flags.contains('w'),
            fills_track: flags.contains('f'),
        },
        width,
        height,
        outline: warp_outline(preset, &adjustments, (width, height))?,
        alignments,
        camera: camera.try_into().ok(),
        word_lines: parts.next().and_then(WordLines::parse),
    })
}

pub(super) fn warp_marked_text(pages: &mut [Page]) {
    for page in pages.iter_mut() {
        if holds_marker(&page.frame) {
            warp_frame(&mut page.frame);
        }
    }
}

fn marker_of(item: &FrameItem) -> Option<Warp> {
    let FrameItem::Tag(Tag::Start(content, _)) = item else {
        return None;
    };
    match &content.to_packed::<MetadataElem>()?.value {
        Value::Str(text) => parse_marker(text.as_str()),
        _ => None,
    }
}

fn holds_marker(frame: &Frame) -> bool {
    frame.items().any(|(_, item)| match item {
        FrameItem::Group(group) => holds_marker(&group.frame),
        item => marker_of(item).is_some(),
    })
}

/// The marker of the box this frame is, not looking into boxes inside it.
fn own_marker(frame: &Frame) -> Option<Warp> {
    frame.items().find_map(|(_, item)| match item {
        FrameItem::Group(group) if group.clip.is_none() => own_marker(&group.frame),
        FrameItem::Group(_) => None,
        item => marker_of(item),
    })
}

fn warp_frame(frame: &mut Frame) {
    let mut items: Vec<(Point, FrameItem)> = frame.items().cloned().collect();
    for (_, item) in &mut items {
        let FrameItem::Group(group) = item else {
            continue;
        };
        if !holds_marker(&group.frame) {
            continue;
        }
        match own_marker(&group.frame).filter(|_| group.clip.is_some()) {
            Some(warp) => {
                group.clip = None;
                let turned: Transform = warp_box(&mut group.frame, &warp);
                group.transform = group.transform.pre_concat(turned);
            }
            None => warp_frame(&mut group.frame),
        }
    }
    frame.clear();
    frame.push_multiple(items);
}

/// Something of the text to draw, its outline in the box's points.
struct Inked {
    outline: Vec<Stroke>,
    paint: Paint,
    stroke: Option<typst::visualize::FixedStroke>,
    /// Along the line, where a rigid piece turns about.
    middle: f64,
    baseline: f64,
    /// An underline or a strike, which bends with its line.
    is_rule: bool,
}

#[derive(Debug, Clone, Copy)]
enum Stroke {
    Move(Dot),
    Line(Dot),
    Cubic(Dot, Dot, Dot),
    Close,
}

struct Line {
    baseline: f64,
    /// How far above its baseline the line meets a track.
    rise: f64,
    size: f64,
    /// How far Windows has the font reach above and below its baseline.
    ascent: f64,
    descent: f64,
    left: f64,
    right: f64,
    pieces: Vec<Inked>,
    /// The advances of its glyphs, blank ones among them.
    letters: Vec<Letter>,
    /// Marks laid out apart from the letters they are read with, where those
    /// are drawn as real text.
    marks: Vec<(Dot, TextItem)>,
}

/// One glyph to read, whatever is drawn for it.
struct Letter {
    text: TextItem,
    reach: Reach,
    baseline: f64,
}

/// Where along its line a glyph starts and ends.
#[derive(Debug, Clone, Copy)]
struct Reach {
    left: f64,
    right: f64,
    is_space: bool,
}

/// More glyphs than any WordArt holds; past it the text is left as it is.
const MOST_GLYPHS: usize = 20_000;

/// Draw the text of a box along its warp. Returns how the camera shows it: its
/// map leaves the middle of the drawn letters in place.
fn warp_box(frame: &mut Frame, warp: &Warp) -> Transform {
    let mut lines: Vec<Line> = Vec::new();
    let mut glyphs: usize = 0;
    collect(frame, Transform::identity(), &mut lines, &mut glyphs);
    if glyphs == 0 || glyphs > MOST_GLYPHS {
        return Transform::identity();
    }
    lines.sort_by(|a, b| a.baseline.total_cmp(&b.baseline));
    let mut lines: Vec<Line> = join_lines(lines);
    lines.iter_mut().for_each(join_marks);
    let line_box: Option<[f64; 4]> = warp
        .word_lines
        .as_ref()
        .and_then(|stated| set_as_word(&mut lines, stated));
    let mut placed: Vec<GroupItem> = Vec::new();
    let drawn: Vec<Shape> = match &warp.outline {
        WarpOutline::Bands(bands) => stretch(&lines, bands, warp.fit.wraps, line_box),
        WarpOutline::Courses(courses) => follow(&lines, courses, warp, &mut placed),
    };
    if plain_text::is_on() {
        let rules: Vec<Shape> = match &warp.outline {
            WarpOutline::Courses(courses) if !placed.is_empty() => {
                for line in &mut lines {
                    line.pieces.retain(|piece| piece.is_rule);
                }
                follow(&lines, courses, warp, &mut Vec::new())
            }
            _ => Vec::new(),
        };
        return set_plainly(frame, warp, drawn, placed, rules, &lines);
    }
    let effects = run_effects(frame);
    // Straight text and its links part ways here, so all of it gets the link.
    let link: Option<Destination> = (!placed.is_empty()).then(|| first_link(frame)).flatten();
    let tags: Option<(FrameItem, FrameItem)> = link.as_ref().and_then(|_| link_tags(frame));
    // A reader of old WordArt from Word finds the words where they are drawn.
    let fills_box: bool = warp.word_lines.is_some() && placed.is_empty();
    if fills_box {
        let mut ink = Frame::hard(frame.size());
        for shape in drawn.iter().cloned() {
            ink.push(Point::zero(), FrameItem::Shape(shape, Span::detached()));
        }
        if let Some(reached) = ink_bounds(&ink, Transform::identity()) {
            fill_with_text(frame, reached, &lines);
        }
    }
    clear_ink(frame);
    if !placed.is_empty() {
        // Text along a track is read where its letters stand.
        frame.clear();
    }
    // Text that does not wrap was laid out in a wider box; bring it home.
    let left: f64 = lines
        .iter()
        .map(|line| line.left)
        .fold(f64::INFINITY, f64::min);
    let right: f64 = lines.iter().map(|line| line.right).fold(left, f64::max);
    if placed.is_empty() && !fills_box && (left > warp.width || right > warp.width) {
        let share: f64 = warp.alignments.first().copied().unwrap_or(0.0);
        let home: f64 = share * (warp.width - (right - left)).max(0.0);
        frame.translate(Point::with_x(Abs::pt(home - left)));
    }
    let mut ink = Frame::hard(frame.size());
    let covered: Option<(Point, Point)> = outline_box(&drawn);
    for shape in drawn {
        push_shape(&mut ink, shape, covered);
    }
    let reached: Option<Bounds> = ink_bounds(&ink, Transform::identity());
    let (open, close) = tags.unzip();
    frame.push_multiple(open.map(|tag| (Point::zero(), tag)));
    if let (Some(link), Some([left, top, right, bottom])) = (link, reached) {
        let size = Size::new(Abs::pt(right - left), Abs::pt(bottom - top));
        frame.push(
            Point::new(Abs::pt(left), Abs::pt(top)),
            FrameItem::Link(link, size),
        );
    }
    let turned: Transform = warp.shown(&ink, reached);
    match effects {
        Some(effects) => frame.push_multiple(surrounded(ink, effects)),
        None => frame.push_frame(Point::zero(), ink),
    }
    frame.push_multiple(
        placed
            .into_iter()
            .map(|letter| (Point::zero(), FrameItem::Group(letter))),
    );
    frame.push_multiple(close.map(|tag| (Point::zero(), tag)));
    turned
}

/// Set warped text as real letters, with no outlines of them. Along a track each
/// letter stands where its outline would; text between two rails fills the box
/// round its outlines as far as [`kept_apart`] lets it, but does not bend with
/// the rails.
fn set_plainly(
    frame: &mut Frame,
    warp: &Warp,
    drawn: Vec<Shape>,
    placed: Vec<GroupItem>,
    rules: Vec<Shape>,
    lines: &[Line],
) -> Transform {
    let mut ink = Frame::hard(frame.size());
    let covered: Option<(Point, Point)> = outline_box(&drawn);
    let has_letters: bool = !placed.is_empty();
    for shape in drawn {
        push_shape(&mut ink, shape, covered);
    }
    let reached: Option<Bounds> = ink_bounds(&ink, Transform::identity());
    let turned: Transform = warp.shown(&ink, reached);
    if has_letters {
        let link: Option<Destination> = first_link(frame);
        let (link_open, link_close) = link_tags(frame).unzip();
        let (open, close) = run_marks(frame);
        frame.clear();
        frame.push_multiple(link_open.map(|tag| (Point::zero(), tag)));
        frame.push_multiple(open);
        frame.push_multiple(
            (placed.into_iter()).map(|letter| (Point::zero(), FrameItem::Group(letter))),
        );
        frame.push_multiple(close);
        for rule in rules {
            push_shape(frame, rule, covered);
        }
        if let (Some(link), Some([left, top, right, bottom])) = (link, reached) {
            let size = Size::new(Abs::pt(right - left), Abs::pt(bottom - top));
            let at = Point::new(Abs::pt(left), Abs::pt(top));
            frame.push(at, FrameItem::Link(link, size));
        }
        frame.push_multiple(link_close.map(|tag| (Point::zero(), tag)));
        return turned;
    }
    if let Some(reached) = reached {
        fill_with_text(frame, reached, lines);
    }
    turned
}

/// Stretch real text over the box round its outlines, as far as [`kept_apart`]
/// lets it.
fn fill_with_text(frame: &mut Frame, reached: Bounds, lines: &[Line]) {
    let Some(own) = ink_bounds(frame, Transform::identity()) else {
        return;
    };
    /// More than any box needs, and few enough for a PDF.
    const MOST: f64 = 1_000.0;
    let along = |from: usize| {
        let share: f64 = (reached[from + 2] - reached[from]) / (own[from + 2] - own[from]);
        if share.is_finite() {
            share.clamp(1.0 / MOST, MOST)
        } else {
            1.0
        }
    };
    let (x, y) = kept_apart(along(0), along(1), smallest_space(lines));
    // In the middle of its box, where it does not fill it.
    let home = |from: usize, share: f64| {
        let middle = |bounds: Bounds| (bounds[from] + bounds[from + 2]) / 2.0;
        Abs::pt(middle(reached) - middle(own) * share)
    };
    let mut group = GroupItem::new(frame.clone());
    group.transform = Transform {
        tx: home(0, x),
        ty: home(1, y),
        ..Transform::scale(Ratio::new(x), Ratio::new(y))
    };
    frame.clear();
    frame.push(Point::zero(), FrameItem::Group(group));
}

/// The scales along and across a text, made less unlike where readers of the
/// PDF would lose words: the larger one shrinks. They tell words by the gap
/// between them against the height of the type, take a letter close to one like
/// it for a second print of that, and part letters that stand far apart.
/// Measured with Poppler, MuPDF and PDFium over seven fonts: a space has to be
/// 0.2 to 0.25 of the height wide, and kerned letters part from 2.3 times the width.
fn kept_apart(x: f64, y: f64, space: f64) -> (f64, f64) {
    const SPACE: f64 = 0.26;
    const WIDEST: f64 = 1.8;
    /// What letters side by side need, whatever the space.
    const NARROWEST: f64 = 0.7;
    let narrowest: f64 = (SPACE / space).clamp(NARROWEST, WIDEST);
    (x.min(y * WIDEST), y.min(x / narrowest))
}

/// The advance of the smallest space of a text, in ems.
fn smallest_space(lines: &[Line]) -> f64 {
    (lines.iter())
        .flat_map(|line| {
            let spaces = line.letters.iter().filter(|letter| letter.reach.is_space);
            spaces.map(|letter| (letter.reach.right - letter.reach.left) / line.size)
        })
        .filter(|share| *share > 0.0)
        .fold(f64::INFINITY, f64::min)
}

type Items = Vec<(Point, FrameItem)>;

/// The first and the last of the markers of a frame's runs with effects.
fn run_marks(frame: &Frame) -> (Items, Items) {
    fn gather(frame: &Frame, marks: &mut Items) {
        for (_, item) in frame.items() {
            match item {
                FrameItem::Group(group) => gather(&group.frame, marks),
                item if marker(item).is_some_and(|text| text.starts_with(TEXT_EFFECTS_MARKER)) => {
                    marks.push((Point::zero(), item.clone()));
                }
                _ => {}
            }
        }
    }
    let mut marks: Vec<(Point, FrameItem)> = Vec::new();
    gather(frame, &mut marks);
    let close = marks.pop();
    marks.truncate(1);
    (marks, close.into_iter().collect())
}

/// The corners of the box round everything drawn, lines left out.
fn outline_box(shapes: &[Shape]) -> Option<(Point, Point)> {
    shapes
        .iter()
        .map(|shape| shape.bbox(false))
        .map(|bounds| (bounds.min, bounds.max))
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// Draw a shape, its gradient spanning all the warped text: PowerPoint fits a
/// linear one to the box round the letters and a circle round that box.
fn push_shape(ink: &mut Frame, mut shape: Shape, covered: Option<(Point, Point)>) {
    let circle: bool = match &shape.fill {
        Some(Paint::Gradient(gradient)) => {
            // From the middle; any other focus is stated as shares of the box.
            matches!(gradient, Gradient::Radial(radial) if radial.center == Axes::splat(Ratio::new(0.5)))
        }
        _ => {
            ink.push(Point::zero(), FrameItem::Shape(shape, Span::detached()));
            return;
        }
    };
    let Some((mut min, max)) = covered else {
        return;
    };
    let mut size: Size = (max - min).to_size();
    if circle {
        let across: Abs = Abs::pt(size.x.to_pt().hypot(size.y.to_pt()));
        min += Point::new((size.x - across) / 2.0, (size.y - across) / 2.0);
        size = Size::splat(across);
    }
    if let Geometry::Curve(curve) = &mut shape.geometry {
        curve.translate(Point::new(-min.x, -min.y));
    }
    let mut container = Frame::hard(size);
    container.push(Point::zero(), FrameItem::Shape(shape, Span::detached()));
    ink.push_frame(min, container);
}

/// A linear map `[xx, xy, yx, yy]` about the middle of a box.
fn shown_about([xx, xy, yx, yy]: [f64; 4], [left, top, right, bottom]: Bounds) -> Transform {
    let (x, y) = (Abs::pt((left + right) / 2.0), Abs::pt((top + bottom) / 2.0));
    Transform::translate(x, y)
        .pre_concat(Transform {
            sx: Ratio::new(xx),
            ky: Ratio::new(yx),
            kx: Ratio::new(xy),
            sy: Ratio::new(yy),
            tx: Abs::zero(),
            ty: Abs::zero(),
        })
        .pre_concat(Transform::translate(-x, -y))
}

/// Gather each text item as a line of its own.
fn collect(frame: &Frame, transform: Transform, lines: &mut Vec<Line>, glyphs: &mut usize) {
    for (position, item) in frame.items() {
        let at: Transform = transform.pre_concat(Transform::translate(position.x, position.y));
        match item {
            FrameItem::Group(group) => {
                collect(&group.frame, at.pre_concat(group.transform), lines, glyphs);
            }
            FrameItem::Text(text) => {
                *glyphs = glyphs.saturating_add(text.glyphs.len());
                if *glyphs > MOST_GLYPHS {
                    return;
                }
                lines.push(text_line(text, at));
            }
            // An underline or a strike belongs to the line above it.
            FrameItem::Shape(shape, _) => {
                if let Some(last) = lines.last_mut()
                    && let Some(rule) = rule_piece(shape, at, last.baseline)
                {
                    last.pieces.push(rule);
                }
            }
            _ => {}
        }
    }
}

fn dot(point: Point) -> Dot {
    (point.x.to_pt(), point.y.to_pt())
}

fn text_line(text: &TextItem, at: Transform) -> Line {
    let size: f64 = text.size.to_pt();
    let scale: f64 = size / text.font.units_per_em();
    let face = text.font.ttf();
    let (ascent, descent) = windows_extent(face);
    let origin: Dot = dot(Point::zero().transform(at));
    let mut pen: f64 = 0.0;
    let mut pieces: Vec<Inked> = Vec::new();
    let mut letters: Vec<Letter> = Vec::new();
    let mut marks: Vec<(Dot, Glyph)> = Vec::new();
    let mut cluster: Option<std::ops::Range<usize>> = None;
    for glyph in &text.glyphs {
        let advance: f64 = glyph.x_advance.at(text.size).to_pt();
        let offset: Dot = (
            pen + glyph.x_offset.at(text.size).to_pt(),
            -glyph.y_offset.at(text.size).to_pt(),
        );
        let mut outline = GlyphOutline {
            strokes: Vec::new(),
            pen: (0.0, 0.0),
            place: Box::new(|x: f32, y: f32| {
                dot(Point::new(
                    Abs::pt(offset.0 + f64::from(x) * scale),
                    Abs::pt(offset.1 - f64::from(y) * scale),
                )
                .transform(at))
            }),
        };
        if face
            .outline_glyph(ttf_parser::GlyphId(glyph.id), &mut outline)
            .is_some()
        {
            pieces.push(Inked {
                outline: outline.strokes,
                paint: text.fill.clone(),
                stroke: text.stroke.clone(),
                middle: origin.0 + pen + advance / 2.0,
                baseline: origin.1,
                is_rule: false,
            });
        }
        // Glyphs that stand for the same characters are read once. A mark over
        // a letter may be an item of its own, with the text of both.
        let is_mark: bool = advance == 0.0
            && (text.text.get(glyph.range())).is_some_and(|read| read.chars().count() > 1);
        if is_mark {
            // Read with its letter, but it has to be seen too.
            if plain_text::is_on() {
                marks.push(((origin.0 + pen, origin.1), glyph.clone()));
            }
            continue;
        }
        if cluster.as_ref() == Some(&glyph.range())
            && let Some(last) = letters.last_mut()
        {
            if plain_text::is_on() {
                let mut glyph: Glyph = glyph.clone();
                glyph.range = last.text.glyphs[0].range.clone();
                last.text.glyphs.push(glyph);
            }
            last.reach.right += advance;
            pen += advance;
            continue;
        }
        let read = letter(text, glyph);
        cluster = read.is_some().then(|| glyph.range());
        letters.extend(read.map(|text| Letter {
            reach: Reach {
                left: origin.0 + pen,
                right: origin.0 + pen + advance,
                is_space: text.text.trim().is_empty(),
            },
            text,
            baseline: origin.1,
        }));
        pen += advance;
    }
    Line {
        baseline: origin.1,
        rise: track_rise(f64::from(face.ascender()), f64::from(face.descender())) * size,
        size,
        ascent: ascent * size,
        descent: descent * size,
        left: origin.0,
        right: origin.0 + pen,
        pieces,
        letters,
        marks: (marks.into_iter())
            .map(|(at, glyph)| {
                (
                    at,
                    TextItem {
                        glyphs: vec![glyph],
                        ..text.clone()
                    },
                )
            })
            .collect(),
    }
}

/// The font's reach above and below the baseline in ems, as Windows takes it.
fn windows_extent(face: &ttf_parser::Face) -> (f64, f64) {
    let (ascent, descent) = face.tables().os2.map_or_else(
        || (face.ascender(), face.descender()),
        |table| (table.windows_ascender(), table.windows_descender()),
    );
    let em: f64 = f64::from(face.units_per_em()).max(1.0);
    (f64::from(ascent).abs() / em, f64::from(descent).abs() / em)
}

/// A clear text of this one glyph, or one as the glyph is if that is not drawn.
fn letter(text: &TextItem, glyph: &Glyph) -> Option<TextItem> {
    let characters: &str = text.text.get(glyph.range())?;
    let mut glyph: Glyph = glyph.clone();
    glyph.range = 0..u16::try_from(characters.len()).ok()?;
    let is_drawn: bool = plain_text::is_on();
    Some(TextItem {
        fill: if is_drawn {
            text.fill.clone()
        } else {
            Paint::Solid(Color::from_u8(0, 0, 0, 0))
        },
        stroke: text.stroke.clone().filter(|_| is_drawn),
        text: characters.into(),
        glyphs: vec![glyph],
        ..text.clone()
    })
}

/// Set each mark that was laid out apart with the letter it is over: of those
/// with the same characters, the one nearest to the ink of the mark. Its pen
/// stands at the end of that letter, as near to the next one.
fn join_marks(line: &mut Line) {
    for ((x, y), mark) in std::mem::take(&mut line.marks) {
        let ink = mark.bbox();
        let over: f64 = x + (ink.min.x + ink.max.x).to_pt() / 2.0;
        let read: &str = (mark.glyphs.first())
            .and_then(|glyph| mark.text.get(glyph.range()))
            .unwrap_or_default();
        let nearest = line
            .letters
            .iter_mut()
            .filter(|letter| {
                letter.text.font == mark.font
                    && letter.text.size == mark.size
                    && !letter.reach.is_space
            })
            .min_by(|a, b| {
                let off = |letter: &Letter| {
                    let Reach { left, right, .. } = letter.reach;
                    ((left + right) / 2.0 - over).abs()
                };
                let is_other = |letter: &Letter| letter.text.text != read;
                (is_other(a).cmp(&is_other(b))).then(off(a).total_cmp(&off(b)))
            });
        let (Some(letter), Some(glyph)) = (nearest, mark.glyphs.first()) else {
            continue;
        };
        let size: Abs = letter.text.size;
        let pen: Abs = letter.text.width();
        let mut glyph: Glyph = glyph.clone();
        glyph.range = letter.text.glyphs[0].range.clone();
        glyph.x_offset += Em::from_abs(Abs::pt(x - letter.reach.left) - pen, size);
        glyph.y_offset += Em::from_abs(Abs::pt(letter.baseline - y), size);
        letter.text.glyphs.push(glyph);
    }
}

/// How far above its baseline PowerPoint hangs a line on a track, in ems: a
/// line is 1.2 em high, split as the font's ascent and descent are, and the
/// track runs 0.779 em below its top. Measured over nine families.
fn track_rise(ascent: f64, descent: f64) -> f64 {
    let height: f64 = ascent - descent;
    if ascent > 0.0 && height > 0.0 {
        0.779 - 1.2 * ascent / height
    } else {
        -0.19
    }
}

struct GlyphOutline<F> {
    strokes: Vec<Stroke>,
    pen: (f32, f32),
    place: Box<F>,
}

impl<F: Fn(f32, f32) -> Dot> ttf_parser::OutlineBuilder for GlyphOutline<F> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pen = (x, y);
        self.strokes.push(Stroke::Move((self.place)(x, y)));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.pen = (x, y);
        self.strokes.push(Stroke::Line((self.place)(x, y)));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let pen: (f32, f32) = self.pen;
        let toward = |from: f32, control: f32| from + (control - from) * 2.0 / 3.0;
        self.curve_to(
            toward(pen.0, x1),
            toward(pen.1, y1),
            toward(x, x1),
            toward(y, y1),
            x,
            y,
        );
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.pen = (x, y);
        self.strokes.push(Stroke::Cubic(
            (self.place)(x1, y1),
            (self.place)(x2, y2),
            (self.place)(x, y),
        ));
    }

    fn close(&mut self) {
        self.strokes.push(Stroke::Close);
    }
}

/// A level line drawn with the text, as the bar it paints.
fn rule_piece(shape: &Shape, at: Transform, baseline: f64) -> Option<Inked> {
    let stroke = shape.stroke.as_ref()?;
    let Geometry::Line(end) = &shape.geometry else {
        return None;
    };
    let (from, to) = (dot(Point::zero().transform(at)), dot(end.transform(at)));
    let half: f64 = stroke.thickness.to_pt() / 2.0;
    if (from.1 - to.1).abs() > 0.01 || half <= 0.0 {
        return None;
    }
    Some(Inked {
        outline: vec![
            Stroke::Move((from.0, from.1 - half)),
            Stroke::Line((to.0, to.1 - half)),
            Stroke::Line((to.0, to.1 + half)),
            Stroke::Line((from.0, from.1 + half)),
            Stroke::Close,
        ],
        paint: stroke.paint.clone(),
        stroke: None,
        middle: (from.0 + to.0) / 2.0,
        baseline,
        is_rule: true,
    })
}

/// Put the items that share a baseline, or nearly do (a raised character),
/// on one line. The largest type sets where the line meets its track.
fn join_lines(items: Vec<Line>) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for item in items {
        match lines.last_mut() {
            Some(line)
                if item.baseline - line.baseline < 0.5 * line.size.min(item.size)
                    || (item.right <= item.left && item.pieces.is_empty()) =>
            {
                if item.size > line.size {
                    line.baseline = item.baseline;
                    line.rise = item.rise;
                    line.size = item.size;
                    (line.ascent, line.descent) = (item.ascent, item.descent);
                }
                line.left = line.left.min(item.left);
                line.right = line.right.max(item.right);
                line.pieces.extend(item.pieces);
                line.letters.extend(item.letters);
                line.marks.extend(item.marks);
            }
            _ => lines.push(item),
        }
    }
    lines
}

/// Share `count` lines among `parts`, the first ones taking what is left over.
fn shares(count: usize, parts: usize) -> Vec<std::ops::Range<usize>> {
    let parts: usize = parts.max(1);
    let mut from: usize = 0;
    (0..parts)
        .map(|part| {
            let share: usize = count / parts + usize::from(part < count % parts);
            let range = from..from + share;
            from += share;
            range
        })
        .collect()
}

/// How far a line reaches to either side, where spaces at its ends count: one
/// before the text whole, and one after it whole too unless the text wraps,
/// which leaves it no more than the advance of the last letter.
fn spaced_ends(line: &[Reach], wraps: bool) -> Option<(Option<f64>, Option<f64>)> {
    let first: usize = line.iter().position(|letter| !letter.is_space)?;
    let last: usize = line.iter().rposition(|letter| !letter.is_space)?;
    let left = (first > 0).then_some(line[0].left);
    let right = line[last + 1..]
        .last()
        .map(|end| if wraps { line[last].right } else { end.right });
    Some((left, right))
}

/// Stretch the text's ink over the bands. The ink's width is that of all the
/// lines, its height that of the lines in each band.
/// With a `line_box` that is stretched instead.
fn stretch(
    lines: &[Line],
    bands: &[(Rail, Rail)],
    wraps: bool,
    line_box: Option<[f64; 4]>,
) -> Vec<Shape> {
    let everything: Option<[f64; 4]> = ink_box(lines);
    let Some([mut left, _, mut right, _]) = everything.filter(|ink| ink[2] > ink[0]) else {
        return Vec::new();
    };
    for line in lines {
        let reaches: Vec<Reach> = line.letters.iter().map(|letter| letter.reach).collect();
        let (start, end) = spaced_ends(&reaches, wraps).unwrap_or_default();
        left = left.min(start.unwrap_or(left));
        right = right.max(end.unwrap_or(right));
    }
    if let Some(line_box) = line_box {
        (left, right) = (line_box[0], line_box[2]);
    }
    // Several bands give every line the reach of the tallest and deepest.
    let reach: Option<(f64, f64)> = (bands.len() > 1).then(|| {
        lines
            .iter()
            .filter_map(|line| {
                let ink: [f64; 4] = ink_box(std::slice::from_ref(line))?;
                Some((line.baseline - ink[1], ink[3] - line.baseline))
            })
            .fold((0.0_f64, 0.0_f64), |most, line| {
                (most.0.max(line.0), most.1.max(line.1))
            })
    });
    let mut drawn: Vec<Shape> = Vec::new();
    for ((top, bottom), share) in bands.iter().zip(shares(lines.len(), bands.len())) {
        let lines: &[Line] = &lines[share];
        let Some([_, mut high, _, mut low]) = ink_box(lines).filter(|ink| ink[3] > ink[1]) else {
            continue;
        };
        if let (Some((up, down)), Some(first), Some(last)) = (reach, lines.first(), lines.last()) {
            high = first.baseline - up;
            low = last.baseline + down;
        }
        if let (Some(line_box), true) = (line_box, bands.len() == 1) {
            (high, low) = (line_box[1], line_box[3]);
        }
        let bend = |(x, y): Dot| -> Dot {
            let along: f64 = (x - left) / (right - left);
            let down: f64 = (y - high) / (low - high);
            let (a, b) = (top.at(along), bottom.at(along));
            (a.0 + (b.0 - a.0) * down, a.1 + (b.1 - a.1) * down)
        };
        paint(
            lines
                .iter()
                .flat_map(|line| &line.pieces)
                .map(|piece| (piece, bend_outline(&piece.outline, &bend))),
            &mut drawn,
        );
    }
    drawn
}

/// Set the lines of old-style WordArt as far apart as Word has them, which is
/// what Windows takes for the font's ascent and descent. Returns the box Word
/// stretches where that is the lines': all advances wide, and at the top one em
/// less the descent above the first baseline, whatever the font's ascent.
fn set_as_word(lines: &mut [Line], stated: &WordLines) -> Option<[f64; 4]> {
    let widest = |of: fn(&Line) -> f64| lines.iter().map(of).fold(0.0_f64, f64::max);
    let (size, ascent, descent) = (
        widest(|line| line.size),
        widest(|line| line.ascent),
        widest(|line| line.descent),
    );
    let pitch: f64 = ascent + descent;
    let is_whole: bool = stated.written.len() == lines.len();
    for (at, line) in lines.iter_mut().enumerate() {
        let index: usize = if is_whole { stated.written[at] } else { at };
        let down: f64 = index as f64 * pitch - line.baseline;
        line.baseline += down;
        for piece in &mut line.pieces {
            piece.baseline += down;
            piece.outline = turn_outline(&piece.outline, &|(x, y)| (x, y + down));
        }
        for letter in &mut line.letters {
            letter.baseline += down;
        }
    }
    if stated.fit == WordFit::Ink {
        return None;
    }
    let left: f64 = lines
        .iter()
        .map(|line| line.left)
        .fold(f64::INFINITY, f64::min);
    let right: f64 = lines.iter().map(|line| line.right).fold(left, f64::max);
    let last: usize = stated.count.max(lines.len()).saturating_sub(1);
    let line_box = [left, descent - size, right, last as f64 * pitch + descent];
    (right > left && line_box[3] > line_box[1]).then_some(line_box)
}

fn ink_box(lines: &[Line]) -> Option<[f64; 4]> {
    let mut ink: Option<[f64; 4]> = None;
    let mut take = |(x, y): Dot| {
        let [left, high, right, low] = ink.unwrap_or([x, y, x, y]);
        ink = Some([left.min(x), high.min(y), right.max(x), low.max(y)]);
    };
    for piece in lines.iter().flat_map(|line| &line.pieces) {
        let mut pen: Dot = (0.0, 0.0);
        for stroke in &piece.outline {
            match *stroke {
                Stroke::Move(to) | Stroke::Line(to) => {
                    take(to);
                    pen = to;
                }
                Stroke::Cubic(a, b, to) => {
                    for step in 1..=8 {
                        take(cubic_at(pen, a, b, to, f64::from(step) / 8.0));
                    }
                    pen = to;
                }
                Stroke::Close => {}
            }
        }
    }
    ink
}

fn mix(a: Dot, b: Dot, share: f64) -> Dot {
    (a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share)
}

fn cubic_at(a: Dot, b: Dot, c: Dot, d: Dot, t: f64) -> Dot {
    let (ab, bc, cd) = (mix(a, b, t), mix(b, c, t), mix(c, d, t));
    mix(mix(ab, bc, t), mix(bc, cd, t), t)
}

/// Bend an outline, cut finely enough for its straight edges to curve.
fn bend_outline(outline: &[Stroke], bend: &impl Fn(Dot) -> Dot) -> Vec<Stroke> {
    const PIECES: usize = 24;
    let mut bent: Vec<Stroke> = Vec::with_capacity(outline.len() * PIECES);
    let (mut pen, mut start): (Dot, Dot) = ((0.0, 0.0), (0.0, 0.0));
    let line = |from: Dot, to: Dot, bent: &mut Vec<Stroke>| {
        let (a, middle, b) = (bend(from), bend(mix(from, to, 0.5)), bend(to));
        let sag: f64 = (middle.0 - (a.0 + b.0) / 2.0).hypot(middle.1 - (a.1 + b.1) / 2.0);
        // A piece's middle can stay put while its quarters do not.
        let quarter: Dot = bend(mix(from, to, 0.25));
        let even: Dot = mix(a, b, 0.25);
        let skew: f64 = (quarter.0 - even.0).hypot(quarter.1 - even.1);
        let pieces: usize = if sag.max(skew) > 0.02 { PIECES } else { 1 };
        for piece in 1..=pieces {
            bent.push(Stroke::Line(bend(mix(
                from,
                to,
                piece as f64 / pieces as f64,
            ))));
        }
    };
    for stroke in outline {
        match *stroke {
            Stroke::Move(to) => {
                bent.push(Stroke::Move(bend(to)));
                (pen, start) = (to, to);
            }
            Stroke::Line(to) => {
                line(pen, to, &mut bent);
                pen = to;
            }
            Stroke::Cubic(a, b, to) => {
                bent.push(Stroke::Cubic(bend(a), bend(b), bend(to)));
                pen = to;
            }
            Stroke::Close => {
                if pen != start {
                    line(pen, start, &mut bent);
                }
                bent.push(Stroke::Close);
                pen = start;
            }
        }
    }
    bent
}

/// Run the lines along the courses, each glyph turned but not bent.
fn follow(
    lines: &[Line],
    courses: &[Course],
    warp: &Warp,
    letters: &mut Vec<GroupItem>,
) -> Vec<Shape> {
    // Text too long for its track is set smaller, all of it alike, and with it
    // the distance from line to line. That moves the tracks a little.
    let mut scale: f64 = 1.0;
    let mut placed: Vec<(usize, Track)> = Vec::new();
    for _ in 0..FITTING_ROUNDS {
        placed = tracks(lines, courses, scale);
        let fitting: f64 = placed
            .iter()
            .map(|(index, track)| track.length() / (lines[*index].right - lines[*index].left))
            .filter(|share| share.is_finite())
            .fold(f64::INFINITY, f64::min);
        let next: f64 = if !fitting.is_finite() {
            1.0
        } else if warp.fit.fills_track {
            fitting
        } else {
            fitting.min(1.0)
        };
        let settled: bool = (next - scale).abs() < 1e-4;
        scale = next;
        if settled {
            break;
        }
    }
    let mut drawn: Vec<Shape> = Vec::new();
    for (index, track) in &placed {
        let line: &Line = &lines[*index];
        let free: f64 = track.length() - (line.right - line.left) * scale;
        let indent: f64 = free * warp.alignments.get(*index).copied().unwrap_or(0.0);
        let turned = |middle: f64, baseline: f64, (px, py): Dot| -> Dot {
            let ((x, y), (across, down)) = track.at(indent + (middle - line.left) * scale);
            let dx: f64 = (px - middle) * scale;
            let dy: f64 = (py - baseline - line.rise) * scale;
            (x + across * dx - down * dy, y + down * dx + across * dy)
        };
        paint(
            line.pieces.iter().map(|piece| {
                let turn = |at: Dot| turned(piece.middle, piece.baseline, at);
                let bend = |(px, py): Dot| -> Dot {
                    let ((x, y), (across, down)) = track.at(indent + (px - line.left) * scale);
                    let dy: f64 = (py - piece.baseline - line.rise) * scale;
                    (x - down * dy, y + across * dy)
                };
                let outline: Vec<Stroke> = if piece.is_rule {
                    bend_outline(&piece.outline, &bend)
                } else {
                    turn_outline(&piece.outline, &turn)
                };
                (piece, outline)
            }),
            &mut drawn,
        );
        for letter in &line.letters {
            let Reach { left, right, .. } = letter.reach;
            let middle: f64 = (left + right) / 2.0;
            let start: Dot = turned(middle, letter.baseline, (left, letter.baseline));
            let (_, (across, down)) = track.at(indent + (middle - line.left) * scale);
            let mut text: TextItem = letter.text.clone();
            text.size *= scale;
            let mut frame = Frame::hard(Size::zero());
            frame.push(Point::zero(), FrameItem::Text(text));
            let mut group = GroupItem::new(frame);
            group.transform = Transform {
                sx: Ratio::new(across),
                ky: Ratio::new(down),
                kx: Ratio::new(-down),
                sy: Ratio::new(across),
                tx: Abs::pt(start.0),
                ty: Abs::pt(start.1),
            };
            if start.0.is_finite() && start.1.is_finite() && scale > 0.0 {
                letters.push(group);
            }
        }
    }
    drawn
}

/// How often the size of the text and the length of its tracks are matched.
const FITTING_ROUNDS: usize = 12;

/// The track of each line, the lines set at `scale` of their size.
fn tracks(lines: &[Line], courses: &[Course], scale: f64) -> Vec<(usize, Track)> {
    let mut placed: Vec<(usize, Track)> = Vec::new();
    for (course, share) in courses.iter().zip(shares(lines.len(), courses.len())) {
        // Where a line meets its track.
        let hang = |line: &Line| line.baseline + line.rise;
        let Some((first, last)) = lines[share.clone()]
            .first()
            .zip(lines[share.clone()].last())
        else {
            continue;
        };
        let level: f64 = match course.stack {
            Stack::Last => hang(last),
            Stack::First => hang(first),
            Stack::Middle if share.len() == 1 => hang(first),
            // The middle of the block of 1.2 em lines.
            Stack::Middle => {
                let top: f64 = hang(first) - 0.779 * first.size;
                let bottom: f64 = hang(last) + (1.2 - 0.779) * last.size;
                (top + bottom) / 2.0
            }
        };
        for index in share {
            let above: f64 = (level - hang(&lines[index])) * scale;
            let outside: f64 = match course.stack {
                Stack::First => -above,
                Stack::Last | Stack::Middle => above,
            };
            placed.push((index, course.track(outside)));
        }
    }
    placed
}

fn turn_outline(outline: &[Stroke], turn: &impl Fn(Dot) -> Dot) -> Vec<Stroke> {
    outline
        .iter()
        .map(|stroke| match *stroke {
            Stroke::Move(to) => Stroke::Move(turn(to)),
            Stroke::Line(to) => Stroke::Line(turn(to)),
            Stroke::Cubic(a, b, to) => Stroke::Cubic(turn(a), turn(b), turn(to)),
            Stroke::Close => Stroke::Close,
        })
        .collect()
}

/// Draw pieces of one look as one shape, so that a gradient runs over all of
/// them.
fn paint<'a>(pieces: impl Iterator<Item = (&'a Inked, Vec<Stroke>)>, drawn: &mut Vec<Shape>) {
    let from: usize = drawn.len();
    for (piece, outline) in pieces {
        let point = |(x, y): Dot| Point::new(Abs::pt(x), Abs::pt(y));
        let finite: bool = outline.iter().all(|stroke| match stroke {
            Stroke::Move(a) | Stroke::Line(a) => a.0.is_finite() && a.1.is_finite(),
            Stroke::Cubic(a, b, c) => [a, b, c]
                .iter()
                .all(|dot| dot.0.is_finite() && dot.1.is_finite()),
            Stroke::Close => true,
        });
        if !finite {
            continue;
        }
        let items = outline.into_iter().map(|stroke| match stroke {
            Stroke::Move(to) => CurveItem::Move(point(to)),
            Stroke::Line(to) => CurveItem::Line(point(to)),
            Stroke::Cubic(a, b, to) => CurveItem::Cubic(point(a), point(b), point(to)),
            Stroke::Close => CurveItem::Close,
        });
        match drawn[from..].last_mut() {
            Some(Shape {
                geometry: Geometry::Curve(curve),
                fill,
                stroke,
                ..
            }) if fill.as_ref() == Some(&piece.paint) && *stroke == piece.stroke => {
                curve.0.extend(items);
            }
            _ => drawn.push(Shape {
                geometry: Geometry::Curve(Curve(items.collect())),
                fill: Some(piece.paint.clone()),
                fill_rule: FillRule::NonZero,
                stroke: piece.stroke.clone(),
            }),
        }
    }
}

/// The tags round the first link of a frame, between which a tagged PDF
/// expects it.
fn link_tags(frame: &Frame) -> Option<(FrameItem, FrameItem)> {
    fn find(frame: &Frame, wanted: &dyn Fn(&Tag) -> bool) -> Option<Tag> {
        frame.items().find_map(|(_, item)| match item {
            FrameItem::Group(group) => find(&group.frame, wanted),
            FrameItem::Tag(tag) if wanted(tag) => Some(tag.clone()),
            _ => None,
        })
    }
    let is_link = |tag: &Tag| matches!(tag, Tag::Start(content, _) if content.is::<LinkMarker>());
    let start: Tag = find(frame, &is_link)?;
    let location = start.location();
    let end: Tag = find(frame, &|tag| {
        matches!(tag, Tag::End(..)) && tag.location() == location
    })?;
    Some((FrameItem::Tag(start), FrameItem::Tag(end)))
}

/// Keep the text for readers and leave its ink to the outlines.
fn first_link(frame: &Frame) -> Option<Destination> {
    frame.items().find_map(|(_, item)| match item {
        FrameItem::Group(group) => first_link(&group.frame),
        FrameItem::Link(link, _) => Some(link.clone()),
        _ => None,
    })
}

pub(super) fn clear_ink(frame: &mut Frame) {
    let mut items: Vec<(Point, FrameItem)> = Vec::new();
    for (position, item) in frame.items() {
        let kept: FrameItem = match item {
            FrameItem::Group(group) => {
                let mut group = group.clone();
                clear_ink(&mut group.frame);
                FrameItem::Group(group)
            }
            FrameItem::Text(text) => {
                let mut text: TextItem = text.clone();
                text.fill = Paint::Solid(Color::from_u8(0, 0, 0, 0));
                text.stroke = None;
                FrameItem::Text(text)
            }
            FrameItem::Shape(..) => continue,
            item => item.clone(),
        };
        items.push((*position, kept));
    }
    frame.clear();
    frame.push_multiple(items);
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "warped_text_tests.rs"]
mod tests;
