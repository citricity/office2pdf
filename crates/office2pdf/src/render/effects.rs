//! Shadows, glows, soft edges and reflections of a slide's shapes and text.
//!
//! PDF has no operator for any of them, and PowerPoint prints them as
//! pictures under and over the shape. So does this pass: codegen puts the
//! shape in a box that opens with an [`EFFECTS_MARKER`] metadata, or a run
//! between two [`TEXT_EFFECTS_MARKER`]s, and once Typst has laid the page out
//! the effects are drawn from what stands there.
//!
//! Measured on synthetic decks exported by PowerPoint 16 for Windows:
//!
//! - Every blur is a Gaussian of a third of `blurRad`, cut off at `blurRad`.
//! - A shadow or reflection is the source scaled and skewed about the point
//!   `algn` names on the box around its ink, lines included, and then moved.
//! - A soft edge draws the source in by 0.87 of its radius, and blurs that by
//!   a third of it; a glow grows it by 0.46 of its radius, corners rounded,
//!   and blurs that by a sixth.
//! - The shape casts its shadow with its glow and soft edge.
//! - A run's reflection hangs from its line's baseline.
//! - The lengths of a run's effects are stated for type of about 72 points and
//!   grow with the type's size to the power 0.69, a reflection's distance in
//!   its own way ([`mirror_drop`]). WordArt drawn along a warp takes them as
//!   they stand, like a shape.

use resvg::tiny_skia::{ColorU8, Pixmap};
use typst::foundations::{Bytes, Value};
use typst::introspection::{MetadataElem, Tag};
use typst::layout::{Abs, Frame, FrameItem, GroupItem, Point, Ratio, Size, Transform};
use typst::syntax::Span;
use typst::text::TextItem;
use typst::visualize::{
    Curve, Image, Paint, PixelEncoding, PixelFormat, RasterFormat, RasterImage,
};
use typst_layout::Page;

use super::frame_raster::{Bounds, Grid, Ink, Plane, draw, ink_bounds, join};
use super::plain_text;
use super::relief::{light_pictures, raise};
use super::warped_text::clear_ink;
use crate::ir::{EffectPose, EffectShadow, Effects, Glow, Reflection};

/// What the metadata of a shape with effects starts with.
pub(super) const EFFECTS_MARKER: &str = "o2p-effects|";
/// What the metadata around a run with effects starts with; alone, it ends
/// the run.
pub(super) const TEXT_EFFECTS_MARKER: &str = "o2p-text-effects|";

/// The metadata in the box of a shape's text, which its body has not.
pub(super) const EFFECTS_TEXT_MARKER: &str = "o2p-shape-text";

/// What a shape's marker says.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct ShapeEffects {
    pub(super) effects: Effects,
    /// The middle of the shape in its box, and its turn about that.
    pub(super) centre: (f64, f64),
    pub(super) rotation_deg: f64,
    pub(super) text_casts: bool,
}

/// Blur in standard deviations per point of `blurRad`.
const BLUR_SIGMA: f64 = 1.0 / 3.0;
const GLOW_REACH: f64 = 0.46;
const GLOW_SIGMA: f64 = 1.0 / 6.0;
const SOFT_EDGE_REACH: f64 = 0.87;
const SOFT_EDGE_SIGMA: f64 = 1.0 / 3.0;

/// Samples per point of anything with a sharp edge.
const SHARP: f64 = 4.0;

/// Samples per point enough for a blur of `sigma` points.
fn fineness(sigma: f64) -> f64 {
    if sigma <= 0.0 {
        return SHARP;
    }
    (8.0 / sigma).clamp(1.0, SHARP)
}

pub(super) fn draw_effects(pages: &mut [Page]) {
    for page in pages.iter_mut() {
        if holds_marker(&page.frame) {
            draw_in(&mut page.frame, Transform::identity(), &mut None);
        }
    }
}

/// The samples all layers of a document may have together. They stay in memory
/// until the PDF is written.
const MAX_SAMPLES: f64 = 200_000_000.0;

/// Start a document, whose layers may take all of [`MAX_SAMPLES`].
pub(super) fn start_document() {
    SAMPLES_LEFT.set(MAX_SAMPLES);
}

thread_local! {
    static SAMPLES_LEFT: std::cell::Cell<f64> = const { std::cell::Cell::new(MAX_SAMPLES) };
}

/// A grid no finer than what is left of the document's samples allows.
fn grid_over([left, top, right, bottom]: Bounds, margin: f64, scale: f64) -> Option<Grid> {
    /// A layer never takes more than this share of what is left.
    const MAX_SHARE: f64 = 0.1;
    let area: f64 = (right - left + 2.0 * margin) * (bottom - top + 2.0 * margin);
    let left_over: f64 = SAMPLES_LEFT.get();
    let finest: f64 = (left_over * MAX_SHARE / area.max(1e-6)).sqrt();
    let grid = Grid::over([left, top, right, bottom], margin, scale.min(finest))?;
    SAMPLES_LEFT.set(left_over - f64::from(grid.width) * f64::from(grid.height));
    Some(grid)
}

pub(super) fn marker(item: &FrameItem) -> Option<&str> {
    let FrameItem::Tag(Tag::Start(content, _)) = item else {
        return None;
    };
    match &content.to_packed::<MetadataElem>()?.value {
        Value::Str(text) => Some(text.as_str()),
        _ => None,
    }
}

fn holds_marker(frame: &Frame) -> bool {
    frame.items().any(|(_, item)| match item {
        FrameItem::Group(group) => holds_marker(&group.frame),
        item => marker(item).is_some_and(|text| {
            text.starts_with(EFFECTS_MARKER) || text.starts_with(TEXT_EFFECTS_MARKER)
        }),
    })
}

/// The effects of the box this frame is, not looking into boxes inside it.
fn own_marker(frame: &Frame) -> Option<ShapeEffects> {
    frame.items().find_map(|(_, item)| match item {
        FrameItem::Group(group) if group.clip.is_none() => own_marker(&group.frame),
        FrameItem::Group(_) => None,
        item => serde_json::from_str(marker(item)?.strip_prefix(EFFECTS_MARKER)?).ok(),
    })
}

/// Whether the box this frame is holds a shape's text.
fn is_text_box(frame: &Frame) -> bool {
    frame.items().any(|(_, item)| match item {
        FrameItem::Group(group) => group.clip.is_none() && is_text_box(&group.frame),
        item => marker(item) == Some(EFFECTS_TEXT_MARKER),
    })
}

fn holds_text(frame: &Frame) -> bool {
    frame.items().any(|(_, item)| match item {
        FrameItem::Group(group) => holds_text(&group.frame),
        item => matches!(item, FrameItem::Text(_)),
    })
}

/// The effects of the first run in a frame that has any.
pub(super) fn run_effects(frame: &Frame) -> Option<Effects> {
    frame.items().find_map(|(_, item)| match item {
        FrameItem::Group(group) => run_effects(&group.frame),
        item => serde_json::from_str(marker(item)?.strip_prefix(TEXT_EFFECTS_MARKER)?).ok(),
    })
}

/// `ink` with its effects drawn around it.
pub(super) fn surrounded(ink: Frame, effects: Effects) -> Vec<(Point, FrameItem)> {
    let whole = |frame: Frame| {
        let mut group = GroupItem::new(frame);
        group.clip = Some(Curve::rect(group.frame.size()));
        FrameItem::Group(group)
    };
    let mut frame = Frame::hard(ink.size());
    frame.push(Point::zero(), whole(ink));
    draw_around(
        &mut frame,
        &ShapeEffects {
            effects,
            centre: (0.0, 0.0),
            rotation_deg: 0.0,
            text_casts: false,
        },
    );
    frame.items().cloned().collect()
}

fn draw_in(frame: &mut Frame, transform: Transform, run: &mut Option<Effects>) {
    let mut items: Vec<(Point, FrameItem)> = frame.items().cloned().collect();
    // The run each item stands in. A group may open one, or stand in one that
    // was opened beside it.
    let mut runs: Vec<Option<Effects>> = Vec::with_capacity(items.len());
    for (position, item) in &mut items {
        if let Some(text) = marker(item).and_then(|text| text.strip_prefix(TEXT_EFFECTS_MARKER)) {
            *run = serde_json::from_str(text).ok();
        }
        runs.push(run.clone());
        let FrameItem::Group(group) = item else {
            continue;
        };
        let at = transform
            .pre_concat(Transform::translate(position.x, position.y))
            .pre_concat(group.transform);
        // A run's text may stand in a box of its own.
        if run.is_none() && !holds_marker(&group.frame) {
            continue;
        }
        draw_in(&mut group.frame, at, run);
        if group.clip.is_some()
            && let Some(shape) = own_marker(&group.frame)
        {
            group.clip = None;
            draw_around(&mut group.frame, &shape);
        }
    }
    frame.clear();
    frame.push_multiple(draw_runs(items, transform, &runs));
}

// ── Shapes ──────────────────────────────────────────────────────────────

/// Unclip the boxes a marked shape's body and text stand in, and add the
/// effects around them.
fn draw_around(frame: &mut Frame, marked: &ShapeEffects) {
    let mut held: Vec<GroupItem> = Vec::new();
    let note: Option<FrameItem> = plain_text::is_on().then(|| kept_note(frame)).flatten();
    gather_boxes(frame, Transform::identity(), &mut held);
    let (texts, bodies): (Vec<GroupItem>, Vec<GroupItem>) = held
        .into_iter()
        .partition(|group| is_text_box(&group.frame));
    let (mut body, text) = (bodies.into_iter().next(), texts.into_iter().next());
    // A copy of the text would be in all that is drawn of the shape.
    let (is_plain, mut shape) = (plain_text::is_on(), marked.clone());
    if is_plain {
        shape.text_casts = false;
        if body.as_ref().is_some_and(|body| holds_text(&body.frame)) {
            shape.effects.soft_edge = None;
        }
    }
    // A bevel lights the picture anew, so it starts from the unlit one.
    let raised: Option<Layer> = shape.effects.relief.as_ref().and_then(|relief| {
        let group = body.as_mut()?;
        let turned: Transform = turn(-shape.rotation_deg, shape.centre);
        let is_picture: bool = holds_picture(&group.frame);
        // The light turns with the shape.
        let at: Transform = turned.pre_concat(group.transform);
        let layer = if is_plain {
            let textless: Frame = plain_text::without_text(&group.frame);
            raise(&[(&textless, at)], relief, is_picture)
        } else {
            raise(&[(&group.frame, at)], relief, is_picture)
        };
        if is_picture {
            group.frame = light_pictures(&group.frame, relief);
        }
        layer
    });
    let mut items: Vec<(Point, FrameItem)> = Vec::new();
    let mut add = |item: FrameItem| items.push((Point::zero(), item));

    let turned: Transform = turn(-shape.rotation_deg, shape.centre);
    let textless: Option<GroupItem> = body.as_ref().map(|group| {
        let mut group = group.clone();
        if is_plain {
            group.frame = plain_text::without_text(&group.frame);
        }
        group
    });
    if is_plain && let Some(body) = &mut body {
        plain_text::unclip_text(&mut body.frame);
    }
    let casting: Vec<(&Frame, Transform)> = textless
        .iter()
        .chain(text.as_ref().filter(|_| shape.text_casts))
        .map(|group| (&group.frame, group.transform))
        .collect();
    let every: Vec<(&Frame, Transform)> = textless
        .iter()
        .chain(text.as_ref().filter(|_| !is_plain))
        .map(|group| (&group.frame, group.transform))
        .collect();
    let solid: Vec<(&Frame, Transform)> = textless
        .iter()
        .map(|group| (&group.frame, group.transform))
        .collect();
    let effects: &Effects = &shape.effects;
    let axes = |pose: &EffectPose| {
        if pose.turns_with_shape {
            turned
        } else {
            Transform::identity()
        }
    };

    if let Some(reflection) = &effects.reflection {
        let axes = axes(&reflection.pose);
        if let Some(bounds) = bounds(&every, axes) {
            add_layer(
                &mut add,
                reflect(&every, axes, bounds, 0.0, reflection),
                axes,
            );
        }
    }
    if let Some(shadow) = &effects.outer_shadow {
        let axes = axes(&shadow.pose);
        let layer = cast(&casting, axes, shadow, effects);
        add_layer(&mut add, layer, axes);
    }
    if let Some(glow) = &effects.glow {
        add_layer(
            &mut add,
            shine(&solid, Transform::identity(), glow),
            Transform::identity(),
        );
    }
    match effects.soft_edge {
        Some(radius) => {
            // The shape's own axes, whose box cuts the edge off.
            add_layer(&mut add, soften(&solid, turned, radius), turned);
            // The picture shows the words of a group, but nobody could find them.
            if let Some(body) = body.as_ref().filter(|body| holds_text(&body.frame)) {
                let mut words = body.clone();
                clear_ink(&mut words.frame);
                add(FrameItem::Group(words));
            }
        }
        None => {
            // One that shows what lies behind it would show itself there under
            // its relief, which holds all of it.
            let shows_through: bool = raised.as_ref().is_some_and(|(layer, _)| {
                layer
                    .pixels()
                    .iter()
                    .all(|pixel| pixel.alpha() < NEARLY_OPAQUE)
            });
            if let Some(body) = body.as_ref().filter(|body| {
                !shows_through || holds_text(&body.frame) || holds_picture(&body.frame)
            }) {
                add(FrameItem::Group(body.clone()));
            }
        }
    }
    add_layer(&mut add, raised, turned);
    if let Some(shadow) = &effects.inner_shadow {
        let axes = axes(&shadow.pose);
        add_layer(&mut add, sink(&solid, axes, shadow), axes);
    }
    if let Some(text) = text {
        add(FrameItem::Group(text));
    }
    if let Some(note) = note {
        items.insert(0, (Point::zero(), note));
    }
    frame.clear();
    frame.push_multiple(items);
}

/// The marker of a shape's effects in a box of its own, where no pass takes it
/// for one that is still to be drawn. [`effects_in_note`] reads it.
fn kept_note(frame: &Frame) -> Option<FrameItem> {
    fn find(frame: &Frame) -> Option<&FrameItem> {
        frame.items().find_map(|(_, item)| match item {
            FrameItem::Group(group) if group.clip.is_none() => find(&group.frame),
            FrameItem::Group(_) => None,
            item => marker(item)
                .is_some_and(|text| text.starts_with(EFFECTS_MARKER))
                .then_some(item),
        })
    }
    let mut frame_of_note = Frame::hard(Size::zero());
    frame_of_note.push(Point::zero(), find(frame)?.clone());
    let mut group = GroupItem::new(frame_of_note);
    group.clip = Some(Curve::rect(Size::zero()));
    Some(FrameItem::Group(group))
}

/// The effects that [`kept_note`] kept in an item.
pub(super) fn effects_in_note(item: &FrameItem) -> Option<Effects> {
    let FrameItem::Group(group) = item else {
        return None;
    };
    let (_, item) = group
        .frame
        .items()
        .next()
        .filter(|_| group.clip.is_some() && group.frame.items().len() == 1)?;
    let shape: ShapeEffects =
        serde_json::from_str(marker(item)?.strip_prefix(EFFECTS_MARKER)?).ok()?;
    Some(shape.effects)
}

fn holds_picture(frame: &Frame) -> bool {
    frame.items().any(|(_, item)| match item {
        FrameItem::Group(group) => holds_picture(&group.frame),
        item => matches!(item, FrameItem::Image(..)),
    })
}

/// The outermost clipped boxes of a frame, unclipped.
fn gather_boxes(frame: &Frame, transform: Transform, boxes: &mut Vec<GroupItem>) {
    for (position, item) in frame.items() {
        let FrameItem::Group(group) = item else {
            continue;
        };
        let at = transform
            .pre_concat(Transform::translate(position.x, position.y))
            .pre_concat(group.transform);
        if group.clip.is_some() {
            let mut own = group.clone();
            own.clip = None;
            own.transform = at;
            boxes.push(own);
        } else {
            gather_boxes(&group.frame, at, boxes);
        }
    }
}

/// A clockwise turn about a point.
fn turn(degrees: f64, (x, y): (f64, f64)) -> Transform {
    let angle = typst::layout::Angle::deg(degrees);
    Transform::translate(Abs::pt(x), Abs::pt(y))
        .pre_concat(Transform::rotate(angle))
        .pre_concat(Transform::translate(Abs::pt(-x), Abs::pt(-y)))
}

/// The alpha of a layer too strong to see through.
const NEARLY_OPAQUE: u8 = 250;

/// A bitmap and where it lies.
type Layer = (Pixmap, Grid);

/// Add a bitmap drawn in the axes `axes` leads to.
fn add_layer(add: &mut impl FnMut(FrameItem), layer: Option<Layer>, axes: Transform) {
    let Some((position, image)) = layer.and_then(picture) else {
        return;
    };
    let Some(back) = axes.invert() else { return };
    let mut frame = Frame::hard(Size::zero());
    frame.push(position, image);
    let mut group = GroupItem::new(frame);
    group.transform = back;
    add(FrameItem::Group(group));
}

/// How far beyond the ink its colours are spread, in samples.
const SPREAD: usize = 12;

/// Give clear samples the colour of the ink beside them. A viewer that scales
/// the bitmap mixes colours apart from opacity, and black would show as a
/// line along every edge.
fn spread_colors(samples: &mut [u8], width: usize) {
    let count: usize = samples.len() / 4;
    let mut colored: Vec<bool> = samples
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[3] > 0)
        .collect();
    let around = |index: usize| {
        let column: usize = index % width;
        [
            (column > 0).then(|| index - 1),
            (column + 1 < width).then_some(index + 1),
            index.checked_sub(width),
            Some(index + width).filter(|below| *below < count),
        ]
        .into_iter()
        .flatten()
    };
    let mut edge: Vec<usize> = (0..count)
        .filter(|index| colored[*index] && around(*index).any(|next| !colored[next]))
        .collect();
    for _ in 0..SPREAD {
        let mut further: Vec<usize> = Vec::new();
        for from in edge {
            for next in around(from) {
                if !colored[next] {
                    colored[next] = true;
                    samples.copy_within(from * 4..from * 4 + 3, next * 4);
                    further.push(next);
                }
            }
        }
        edge = further;
    }
}

fn picture((pixmap, grid): Layer) -> Option<(Point, FrameItem)> {
    if pixmap.pixels().iter().all(|pixel| pixel.alpha() == 0) {
        return None;
    }
    let mut samples: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    spread_colors(&mut samples, pixmap.width() as usize);
    let format = RasterFormat::Pixel(PixelFormat {
        encoding: PixelEncoding::Rgba8,
        width: grid.width,
        height: grid.height,
    });
    let raster = RasterImage::plain(Bytes::new(samples), format).ok()?;
    Some((
        Point::new(Abs::pt(grid.left), Abs::pt(grid.top)),
        FrameItem::Image(Image::plain(raster), grid.size(), Span::detached()),
    ))
}

fn bounds(frames: &[(&Frame, Transform)], axes: Transform) -> Option<Bounds> {
    frames
        .iter()
        .map(|(frame, transform)| ink_bounds(frame, axes.pre_concat(*transform)))
        .fold(None, join)
}

fn under<'a>(frames: &[(&'a Frame, Transform)], by: Transform) -> Vec<(&'a Frame, Transform)> {
    frames
        .iter()
        .map(|(frame, transform)| (*frame, by.pre_concat(*transform)))
        .collect()
}

/// Where a pose takes the points of a source in `bounds`.
fn posed(pose: &EffectPose, [left, top, right, bottom]: Bounds) -> Transform {
    let (x, y) = (
        left + pose.anchor.0 * (right - left),
        top + pose.anchor.1 * (bottom - top),
    );
    let (sin, cos) = pose.direction_deg.to_radians().sin_cos();
    let tangent = |degrees: f64| Ratio::new(degrees.to_radians().tan());
    let shape = Transform {
        sx: Ratio::new(pose.scale.0),
        kx: tangent(pose.skew_deg.0),
        ky: tangent(pose.skew_deg.1),
        sy: Ratio::new(pose.scale.1),
        tx: Abs::zero(),
        ty: Abs::zero(),
    };
    Transform::translate(
        Abs::pt(x + pose.distance * cos),
        Abs::pt(y + pose.distance * sin),
    )
    .pre_concat(shape)
    .pre_concat(Transform::translate(Abs::pt(-x), Abs::pt(-y)))
}

/// One colour, as strong as a plane says.
fn tint(plane: &Plane, [r, g, b]: [u8; 3], opacity: f64) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(plane.width as u32, plane.height as u32)?;
    let opacity: f32 = opacity as f32 * 255.0;
    for (pixel, sample) in pixmap.pixels_mut().iter_mut().zip(&plane.samples) {
        let alpha: u8 = (sample * opacity).round().clamp(0.0, 255.0) as u8;
        *pixel = ColorU8::from_rgba(r, g, b, alpha).premultiply();
    }
    Some(pixmap)
}

/// The shadow of what the frames show.
fn cast(
    frames: &[(&Frame, Transform)],
    axes: Transform,
    shadow: &EffectShadow,
    effects: &Effects,
) -> Option<Layer> {
    let pose: Transform = posed(&shadow.pose, bounds(frames, axes)?);
    let posed = under(frames, pose.pre_concat(axes));
    let sigma: f64 = shadow.blur_radius * BLUR_SIGMA;
    let glow: f64 = effects.glow.map_or(0.0, |glow| glow.radius);
    let soft: f64 = effects.soft_edge.unwrap_or(0.0);
    let inner: f64 = sigma.hypot(soft * SOFT_EDGE_SIGMA);
    let grid = grid_over(
        bounds(&posed, Transform::identity())?,
        shadow.blur_radius + glow + 0.5,
        fineness(inner),
    )?;
    let mut plane = Plane::alpha_of(&draw(&posed, grid, Ink::All)?);
    if soft > 0.0 {
        plane.grow(-soft * SOFT_EDGE_REACH * grid.scale);
    }
    // The glow casts a shadow too, as strong as the glow is.
    let halo: Option<(Plane, f32)> = effects.glow.map(|glow| {
        let mut halo = plane.clone();
        halo.grow(glow.radius * GLOW_REACH * grid.scale);
        halo.blur(inner.hypot(glow.radius * GLOW_SIGMA) * grid.scale);
        (halo, glow.opacity as f32)
    });
    plane.blur(inner * grid.scale);
    if let Some((halo, strength)) = halo {
        for (sample, halo) in plane.samples.iter_mut().zip(&halo.samples) {
            *sample += (1.0 - *sample) * halo * strength;
        }
    }
    Some((tint(&plane, shadow.color, shadow.opacity)?, grid))
}

fn shine(frames: &[(&Frame, Transform)], axes: Transform, glow: &Glow) -> Option<Layer> {
    let sigma: f64 = glow.radius * GLOW_SIGMA;
    let frames = under(frames, axes);
    let grid = grid_over(
        bounds(&frames, Transform::identity())?,
        glow.radius + 0.5,
        fineness(sigma),
    )?;
    let mut plane = Plane::alpha_of(&draw(&frames, grid, Ink::All)?);
    plane.grow(glow.radius * GLOW_REACH * grid.scale);
    plane.blur(sigma * grid.scale);
    Some((tint(&plane, glow.color, glow.opacity)?, grid))
}

fn soften(frames: &[(&Frame, Transform)], axes: Transform, radius: f64) -> Option<Layer> {
    let frames = under(frames, axes);
    let grid = grid_over(bounds(&frames, Transform::identity())?, 0.0, SHARP)?;
    let mut drawn = draw(&frames, grid, Ink::All)?;
    // The mask is smooth, so a coarser one is as good.
    let coarse = grid_over(
        bounds(&frames, Transform::identity())?,
        0.0,
        fineness(radius * SOFT_EDGE_SIGMA),
    )?;
    let mut mask = Plane::alpha_of(&draw(&frames, coarse, Ink::All)?);
    let whole: Vec<f32> = mask.samples.clone();
    mask.grow(-radius * SOFT_EDGE_REACH * coarse.scale);
    mask.blur(radius * SOFT_EDGE_SIGMA * coarse.scale);
    let share: f64 = coarse.scale / grid.scale;
    let columns: usize = drawn.width() as usize;
    let at = |samples: &[f32], x: usize, y: usize| {
        samples[y.min(mask.height - 1) * mask.width + x.min(mask.width - 1)]
    };
    for (index, pixel) in drawn.pixels_mut().iter_mut().enumerate() {
        if pixel.alpha() == 0 {
            continue;
        }
        let place = |index: usize| ((index as f64 + 0.5) * share - 0.5).max(0.0);
        let (x, y) = (place(index % columns), place(index / columns));
        let (left, top) = (x as usize, y as usize);
        let (dx, dy) = ((x - left as f64) as f32, (y - top as f64) as f32);
        let mix = |samples: &[f32]| {
            (at(samples, left, top) * (1.0 - dx) + at(samples, left + 1, top) * dx) * (1.0 - dy)
                + (at(samples, left, top + 1) * (1.0 - dx) + at(samples, left + 1, top + 1) * dx)
                    * dy
        };
        // What was half clear before stays so.
        let kept: f32 = (mix(&mask.samples) / mix(&whole).max(0.05)).clamp(0.0, 1.0);
        let color = pixel.demultiply();
        let alpha: u8 = (f32::from(color.alpha()) * kept).round() as u8;
        *pixel = ColorU8::from_rgba(color.red(), color.green(), color.blue(), alpha).premultiply();
    }
    Some((drawn, grid))
}

/// The shadow the rim of a hole of the frames' shape throws into it.
fn sink(frames: &[(&Frame, Transform)], axes: Transform, shadow: &EffectShadow) -> Option<Layer> {
    let frames = under(frames, axes);
    let sigma: f64 = shadow.blur_radius * BLUR_SIGMA;
    let grid = grid_over(bounds(&frames, Transform::identity())?, 0.5, SHARP)?;
    let filled = Plane::alpha_of(&draw(&frames, grid, Ink::Fills)?);
    let (sin, cos) = shadow.pose.direction_deg.to_radians().sin_cos();
    // `dir` names the side the shadow lies on, so the light falls in from
    // the other one.
    let moved = Transform::translate(
        Abs::pt(-shadow.pose.distance * cos),
        Abs::pt(-shadow.pose.distance * sin),
    );
    let mut opening = Plane::alpha_of(&draw(&under(&frames, moved), grid, Ink::Fills)?);
    opening.blur(sigma * grid.scale);
    for (sample, filled) in opening.samples.iter_mut().zip(&filled.samples) {
        *sample = (1.0 - *sample).max(0.0) * filled;
    }
    Some((tint(&opening, shadow.color, shadow.opacity)?, grid))
}

/// The mirror image under what the frames show, `source` being the box it is
/// mirrored about and, from `gap` below it, fades over.
fn reflect(
    frames: &[(&Frame, Transform)],
    axes: Transform,
    source: Bounds,
    gap: f64,
    reflection: &Reflection,
) -> Option<Layer> {
    let height: f64 = source[3] - source[1] + gap;
    let pose: Transform = posed(&reflection.pose, source);
    let back: Transform = pose.invert()?;
    let sigma: f64 = reflection.blur_radius * BLUR_SIGMA;
    let shown = under(frames, pose.pre_concat(axes));
    let grid = grid_over(
        bounds(&shown, Transform::identity())?,
        reflection.blur_radius + 0.5,
        fineness(sigma),
    )?;
    let mut drawn = draw(&shown, grid, Ink::All)?;
    let ((start, from), (end, to)) = (reflection.start, reflection.end);
    let strength = |down: f64| -> f64 {
        if !(0.0..=1.0).contains(&down) || (down > to && to < 1.0) {
            return 0.0;
        }
        let along: f64 = ((down - from) / (to - from).max(1e-6)).clamp(0.0, 1.0);
        start + (end - start) * along
    };
    let columns: usize = drawn.width() as usize;
    for (index, pixel) in drawn.pixels_mut().iter_mut().enumerate() {
        if pixel.alpha() == 0 {
            continue;
        }
        let place = |index: usize| (index as f64 + 0.5) / grid.scale;
        let point = Point::new(
            Abs::pt(grid.left + place(index % columns)),
            Abs::pt(grid.top + place(index / columns)),
        )
        .transform(back);
        let kept: f64 = strength((source[3] + gap - point.y.to_pt()) / height.max(1e-6));
        let color = pixel.demultiply();
        let alpha: u8 = (f64::from(color.alpha()) * kept).round().clamp(0.0, 255.0) as u8;
        *pixel = ColorU8::from_rgba(color.red(), color.green(), color.blue(), alpha).premultiply();
    }
    if sigma > 0.0 {
        drawn = blurred(&drawn, sigma * grid.scale)?;
    }
    Some((drawn, grid))
}

/// Blur every channel.
fn blurred(pixmap: &Pixmap, sigma: f64) -> Option<Pixmap> {
    let channel = |of: fn(resvg::tiny_skia::PremultipliedColorU8) -> u8| {
        let mut plane = Plane::channel(pixmap, of);
        plane.blur(sigma);
        plane.samples
    };
    let channels = [
        channel(|pixel| pixel.red()),
        channel(|pixel| pixel.green()),
        channel(|pixel| pixel.blue()),
        channel(|pixel| pixel.alpha()),
    ];
    let mut out = Pixmap::new(pixmap.width(), pixmap.height())?;
    for (index, pixel) in out.pixels_mut().iter_mut().enumerate() {
        let level = |channel: &[f32]| (channel[index] * 255.0).round().clamp(0.0, 255.0) as u8;
        let alpha: u8 = level(&channels[3]);
        let color = |channel: &[f32]| level(channel).min(alpha);
        if let Some(value) = resvg::tiny_skia::PremultipliedColorU8::from_rgba(
            color(&channels[0]),
            color(&channels[1]),
            color(&channels[2]),
            alpha,
        ) {
            *pixel = value;
        }
    }
    Some(out)
}

// ── Runs ────────────────────────────────────────────────────────────────

/// The glyphs of one line with the same effects.
struct RunShare {
    effects: Effects,
    baseline: Abs,
    frame: Frame,
    /// The first and the last of the items.
    span: (usize, usize),
    /// How far above the baseline the line's type reaches.
    rise: f64,
    /// The size of its largest type.
    size: f64,
    /// How far down the baseline a reflection stands per point of its `dist`.
    drop: f64,
}

/// What the lengths of a run's effects are multiplied by.
fn length_share(size: f64) -> f64 {
    0.982 * (size / 72.0).max(0.0).powf(0.69)
}

/// How far a reflection is moved down for each point of its `dist`: measured
/// at sizes from 8 to 96 in Arial, Times New Roman and Calibri.
fn mirror_drop(text: &TextItem) -> f64 {
    let face = text.font.ttf();
    let descent: f64 = -f64::from(face.descender()) / text.font.units_per_em();
    text.size.to_pt() / 36.0 * (1.0 + 5.0 * descent.clamp(0.0, 1.0))
}

impl RunShare {
    /// The run's effects at the size of its type.
    fn scaled(&self) -> Effects {
        let share: f64 = length_share(self.size);
        let shadow = |shadow: EffectShadow| EffectShadow {
            blur_radius: shadow.blur_radius * share,
            pose: EffectPose {
                distance: shadow.pose.distance * share,
                ..shadow.pose
            },
            ..shadow
        };
        Effects {
            outer_shadow: self.effects.outer_shadow.map(shadow),
            inner_shadow: self.effects.inner_shadow.map(shadow),
            glow: self.effects.glow.map(|glow| Glow {
                radius: glow.radius * share,
                ..glow
            }),
            reflection: self.effects.reflection.map(|reflection| Reflection {
                blur_radius: reflection.blur_radius * share,
                pose: EffectPose {
                    distance: reflection.pose.distance * self.drop,
                    ..reflection.pose
                },
                ..reflection
            }),
            ..self.effects.clone()
        }
    }
}

/// Add the effects of the runs whose text stands right among `items`.
/// `runs` holds the effects of the run each item stands in.
fn draw_runs(
    items: Vec<(Point, FrameItem)>,
    transform: Transform,
    runs: &[Option<Effects>],
) -> Vec<(Point, FrameItem)> {
    if plain_text::is_on() {
        return items;
    }
    let mut shares: Vec<RunShare> = Vec::new();
    for (index, ((position, item), run)) in items.iter().zip(runs).enumerate() {
        let (Some(effects), FrameItem::Text(text)) = (run, item) else {
            continue;
        };
        if is_clear(text) {
            continue;
        }
        let rise: f64 = line_rise(text);
        match shares.last_mut() {
            Some(share)
                if share.effects == *effects
                    && (share.baseline - position.y).to_pt().abs() < 0.01 =>
            {
                share.frame.push(*position, item.clone());
                share.span.1 = index;
                share.rise = share.rise.max(rise);
                share.size = share.size.max(text.size.to_pt());
                share.drop = share.drop.max(mirror_drop(text));
            }
            _ => {
                let mut frame = Frame::hard(Size::zero());
                frame.push(*position, item.clone());
                shares.push(RunShare {
                    effects: effects.clone(),
                    baseline: position.y,
                    frame,
                    span: (index, index),
                    rise,
                    size: text.size.to_pt(),
                    drop: mirror_drop(text),
                });
            }
        }
    }
    if shares.is_empty() {
        return items;
    }
    // The slide's axes seen from here, for effects that do not turn.
    let turned: f64 = transform.ky.get().atan2(transform.sx.get()).to_degrees();
    let mut below: Vec<(usize, FrameItem)> = Vec::new();
    let mut above: Vec<(usize, FrameItem)> = Vec::new();
    for share in &shares {
        let effects: Effects = share.scaled();
        let frames = [(&share.frame, Transform::identity())];
        let axes = |pose: &EffectPose| {
            if pose.turns_with_shape || turned == 0.0 {
                Transform::identity()
            } else {
                Transform::rotate(typst::layout::Angle::deg(turned))
            }
        };
        let mut under = |item: FrameItem| below.push((share.span.0, item));
        if let Some(reflection) = &effects.reflection
            && let Some([left, _, right, _]) = bounds(&frames, Transform::identity())
        {
            let baseline: f64 = share.baseline.to_pt();
            let source: Bounds = [left, baseline - share.rise, right, baseline];
            // It fades from halfway between the letters and their image.
            let gap: f64 = reflection.pose.distance.max(0.0) / 2.0;
            let layer = reflect(&frames, Transform::identity(), source, gap, reflection);
            add_layer(&mut under, layer, Transform::identity());
        }
        if let Some(shadow) = &effects.outer_shadow {
            let axes = axes(&shadow.pose);
            add_layer(&mut under, cast(&frames, axes, shadow, &effects), axes);
        }
        if let Some(glow) = &effects.glow {
            let axes = Transform::identity();
            add_layer(&mut under, shine(&frames, axes, glow), axes);
        }
        let mut over = |item: FrameItem| above.push((share.span.1, item));
        if let Some(relief) = &effects.relief {
            add_layer(
                &mut over,
                raise(&frames, relief, false),
                Transform::identity(),
            );
        }
        if let Some(shadow) = &effects.inner_shadow {
            let axes = axes(&shadow.pose);
            add_layer(&mut over, sink(&frames, axes, shadow), axes);
        }
    }
    let (mut below, mut above) = (below.into_iter().peekable(), above.into_iter().peekable());
    let mut out: Vec<(Point, FrameItem)> = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        while let Some((_, layer)) = below.next_if(|(at, _)| *at == index) {
            out.push((Point::zero(), layer));
        }
        out.push(item);
        while let Some((_, layer)) = above.next_if(|(at, _)| *at == index) {
            out.push((Point::zero(), layer));
        }
    }
    out
}

fn is_clear(text: &TextItem) -> bool {
    matches!(&text.fill, Paint::Solid(color) if color.to_vec4_u8()[3] == 0) && text.stroke.is_none()
}

/// PowerPoint's 1.2 em line, the share of it above the baseline.
fn line_rise(text: &TextItem) -> f64 {
    let face = text.font.ttf();
    let (ascent, descent) = (f64::from(face.ascender()), f64::from(-face.descender()));
    let share: f64 = if ascent > 0.0 && ascent + descent > 0.0 {
        ascent / (ascent + descent)
    } else {
        0.8
    };
    1.2 * text.size.to_pt() * share
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "effects_tests.rs"]
mod tests;
