//! Draws part of a laid-out page to a bitmap, for the effects PDF has no
//! operators for: a blur, a soft edge, a picture's transparent parts.

use resvg::tiny_skia::{
    self, FillRule, FilterQuality, Mask, Paint as SkiaPaint, PathBuilder, Pattern, Pixmap,
    PixmapPaint, PremultipliedColorU8, Shader, SpreadMode, Stroke as SkiaStroke, StrokeDash,
};
use typst::layout::{Abs, Frame, FrameItem, Point, Size, Transform};
use typst::text::TextItem;
use typst::visualize::{
    Curve, CurveItem, FixedStroke, Geometry, Gradient, Image, ImageKind, LineCap, LineJoin, Paint,
    Shape,
};

/// A box in points: left, top, right, bottom.
pub(super) type Bounds = [f64; 4];

/// What of the items to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ink {
    All,
    /// Fills, glyphs and pictures, without any line.
    Fills,
}

/// Where a bitmap lies and how fine it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Grid {
    pub(super) left: f64,
    pub(super) top: f64,
    /// Samples per point.
    pub(super) scale: f64,
    pub(super) width: u32,
    pub(super) height: u32,
}

/// The longest side of a bitmap in samples; a larger one is drawn coarser.
const MAX_SIDE: f64 = 4000.0;

impl Grid {
    /// A grid over `bounds` with `margin` points around, or `None` when there
    /// is nothing to cover.
    pub(super) fn over(bounds: Bounds, margin: f64, scale: f64) -> Option<Self> {
        let [left, top, right, bottom] = bounds;
        let (width, height) = (right - left + 2.0 * margin, bottom - top + 2.0 * margin);
        if !(width.is_finite() && height.is_finite()) || width <= 0.0 || height <= 0.0 {
            return None;
        }
        let scale: f64 = scale.min(MAX_SIDE / width).min(MAX_SIDE / height);
        Some(Self {
            left: left - margin,
            top: top - margin,
            scale,
            width: ((width * scale).ceil() as u32).max(1),
            height: ((height * scale).ceil() as u32).max(1),
        })
    }

    /// Maps points to samples.
    pub(super) fn to_samples(self) -> tiny_skia::Transform {
        tiny_skia::Transform::from_row(
            self.scale as f32,
            0.0,
            0.0,
            self.scale as f32,
            (-self.left * self.scale) as f32,
            (-self.top * self.scale) as f32,
        )
    }

    pub(super) fn size(self) -> Size {
        Size::new(
            Abs::pt(f64::from(self.width) / self.scale),
            Abs::pt(f64::from(self.height) / self.scale),
        )
    }
}

pub(super) fn skia(transform: Transform) -> tiny_skia::Transform {
    tiny_skia::Transform::from_row(
        transform.sx.get() as f32,
        transform.ky.get() as f32,
        transform.kx.get() as f32,
        transform.sy.get() as f32,
        transform.tx.to_pt() as f32,
        transform.ty.to_pt() as f32,
    )
}

/// Draw frames, each under its own transform, on a clear bitmap.
pub(super) fn draw(frames: &[(&Frame, Transform)], grid: Grid, ink: Ink) -> Option<Pixmap> {
    let mut canvas = Pixmap::new(grid.width, grid.height)?;
    for (frame, transform) in frames {
        let at = skia(*transform).post_concat(grid.to_samples());
        draw_frame(&mut canvas, frame, at, None, ink);
    }
    Some(canvas)
}

/// Draw one item of a frame, `position` being its place there.
pub(super) fn draw_item(
    canvas: &mut Pixmap,
    position: Point,
    item: &FrameItem,
    transform: tiny_skia::Transform,
    clip: Option<&Mask>,
) {
    let mut lone = Frame::hard(Size::zero());
    lone.push(position, item.clone());
    draw_frame(canvas, &lone, transform, clip, Ink::All);
}

/// Fill a page's whole box.
pub(super) fn fill_page(canvas: &mut Pixmap, paint: &Paint, page: Bounds, grid: Grid) {
    let [left, top, right, bottom] = page.map(|side| side as f32);
    if let Some(rect) = tiny_skia::Rect::from_ltrb(left, top, right, bottom) {
        let path = PathBuilder::from_rect(rect);
        let at = grid.to_samples();
        fill_path(canvas, &path, paint, FillRule::Winding, at, None);
    }
}

/// `outer`, or the whole canvas, as far as a group's clip lets through.
pub(super) fn clip_within(
    canvas: &Pixmap,
    outer: Option<&Mask>,
    curve: &Curve,
    at: tiny_skia::Transform,
) -> Option<Mask> {
    let path = curve_path(&curve.0)?;
    match outer {
        Some(outer) => {
            let mut mask = outer.clone();
            mask.intersect_path(&path, FillRule::Winding, true, at);
            Some(mask)
        }
        None => Mask::new(canvas.width(), canvas.height()).map(|mut mask| {
            mask.fill_path(&path, FillRule::Winding, true, at);
            mask
        }),
    }
}

/// The box on the page around a group's clip.
pub(super) fn clip_bounds(curve: &Curve, at: Transform) -> Option<Bounds> {
    curve_path(&curve.0).and_then(|path| path_bounds(&path, at, 0.0))
}

fn draw_frame(
    canvas: &mut Pixmap,
    frame: &Frame,
    transform: tiny_skia::Transform,
    clip: Option<&Mask>,
    ink: Ink,
) {
    for (position, item) in frame.items() {
        let at = transform.pre_translate(position.x.to_pt() as f32, position.y.to_pt() as f32);
        match item {
            FrameItem::Group(group) => {
                let inner = at.pre_concat(skia(group.transform));
                let Some(curve) = &group.clip else {
                    draw_frame(canvas, &group.frame, inner, clip, ink);
                    continue;
                };
                if curve_path(&curve.0).is_none() {
                    continue;
                }
                let mask: Option<Mask> = clip_within(canvas, clip, curve, inner);
                draw_frame(canvas, &group.frame, inner, mask.as_ref(), ink);
            }
            FrameItem::Text(text) => draw_text(canvas, text, at, clip, ink),
            FrameItem::Shape(shape, _) => draw_shape(canvas, shape, at, clip, ink),
            FrameItem::Image(image, size, _) => draw_image(canvas, image, *size, at, clip),
            FrameItem::Link(..) | FrameItem::Tag(_) => {}
        }
    }
}

fn curve_path(items: &[CurveItem]) -> Option<tiny_skia::Path> {
    let mut path = PathBuilder::new();
    let at = |point: &Point| (point.x.to_pt() as f32, point.y.to_pt() as f32);
    for item in items {
        match item {
            CurveItem::Move(to) => path.move_to(at(to).0, at(to).1),
            CurveItem::Line(to) => path.line_to(at(to).0, at(to).1),
            CurveItem::Cubic(a, b, to) => {
                let (a, b, to) = (at(a), at(b), at(to));
                path.cubic_to(a.0, a.1, b.0, b.1, to.0, to.1);
            }
            CurveItem::Close => path.close(),
        }
    }
    path.finish()
}

fn geometry_path(geometry: &Geometry) -> Option<tiny_skia::Path> {
    match geometry {
        Geometry::Line(end) => {
            let mut path = PathBuilder::new();
            path.move_to(0.0, 0.0);
            path.line_to(end.x.to_pt() as f32, end.y.to_pt() as f32);
            path.finish()
        }
        Geometry::Rect(size) => {
            let (width, height) = (size.x.to_pt() as f32, size.y.to_pt() as f32);
            tiny_skia::Rect::from_xywh(0.0, 0.0, width, height).map(PathBuilder::from_rect)
        }
        Geometry::Curve(curve) => curve_path(&curve.0),
    }
}

fn draw_shape(
    canvas: &mut Pixmap,
    shape: &Shape,
    at: tiny_skia::Transform,
    clip: Option<&Mask>,
    ink: Ink,
) {
    let Some(path) = geometry_path(&shape.geometry) else {
        return;
    };
    if let Some(fill) = &shape.fill
        && !matches!(shape.geometry, Geometry::Line(_))
    {
        let rule = match shape.fill_rule {
            typst::visualize::FillRule::NonZero => FillRule::Winding,
            typst::visualize::FillRule::EvenOdd => FillRule::EvenOdd,
        };
        fill_path(canvas, &path, fill, rule, at, clip);
    }
    if ink == Ink::All
        && let Some(stroke) = &shape.stroke
    {
        stroke_path(canvas, &path, stroke, at, clip);
    }
}

fn stroke_path(
    canvas: &mut Pixmap,
    path: &tiny_skia::Path,
    stroke: &FixedStroke,
    at: tiny_skia::Transform,
    clip: Option<&Mask>,
) {
    let width: f32 = stroke.thickness.to_pt() as f32;
    if width <= 0.0 {
        return;
    }
    let dash: Option<StrokeDash> = stroke.dash.as_ref().and_then(|dash| {
        let mut array: Vec<f32> = dash.array.iter().map(|len| len.to_pt() as f32).collect();
        if array.len() % 2 == 1 {
            array.extend_from_within(..);
        }
        StrokeDash::new(array, dash.phase.to_pt() as f32)
    });
    let outline = SkiaStroke {
        width,
        miter_limit: stroke.miter_limit.get() as f32,
        line_cap: match stroke.cap {
            LineCap::Butt => tiny_skia::LineCap::Butt,
            LineCap::Round => tiny_skia::LineCap::Round,
            LineCap::Square => tiny_skia::LineCap::Square,
        },
        line_join: match stroke.join {
            LineJoin::Miter => tiny_skia::LineJoin::Miter,
            LineJoin::Round => tiny_skia::LineJoin::Round,
            LineJoin::Bevel => tiny_skia::LineJoin::Bevel,
        },
        dash,
    };
    let dashed: Option<tiny_skia::Path> = match &outline.dash {
        Some(dash) => path.dash(dash, 1.0),
        None => None,
    };
    let scale: f32 = tiny_skia::PathStroker::compute_resolution_scale(&at);
    if let Some(drawn) = dashed.as_ref().unwrap_or(path).stroke(&outline, scale) {
        fill_path(canvas, &drawn, &stroke.paint, FillRule::Winding, at, clip);
    }
}

fn plain_paint(color: &typst::visualize::Color) -> SkiaPaint<'static> {
    let [r, g, b, a] = color.to_vec4_u8();
    let mut paint = SkiaPaint::default();
    paint.set_color_rgba8(r, g, b, a);
    paint.anti_alias = true;
    paint
}

fn fill_path(
    canvas: &mut Pixmap,
    path: &tiny_skia::Path,
    paint: &Paint,
    rule: FillRule,
    at: tiny_skia::Transform,
    clip: Option<&Mask>,
) {
    match paint {
        Paint::Solid(color) => {
            canvas.fill_path(path, &plain_paint(color), rule, at, clip);
        }
        Paint::Gradient(gradient) => {
            let bounds = path.bounds();
            let area = [bounds.left(), bounds.top(), bounds.width(), bounds.height()];
            fill_gradient(canvas, (path, rule), gradient, area, at, clip);
        }
        Paint::Tiling(tiling) => {
            let step = tiling.size() + tiling.spacing();
            let (width, height) = (step.x.to_pt() as f32, step.y.to_pt() as f32);
            let finer: f32 = (at.sx.hypot(at.ky)).max(1.0);
            let samples = |length: f32| ((length * finer).ceil() as u32).clamp(1, 2048);
            let Some(mut tile) = Pixmap::new(samples(width), samples(height)) else {
                return;
            };
            let (across, down) = (
                tile.width() as f32 / width.max(1e-3),
                tile.height() as f32 / height.max(1e-3),
            );
            draw_frame(
                &mut tile,
                tiling.frame(),
                tiny_skia::Transform::from_scale(across, down),
                None,
                Ink::All,
            );
            let paint = SkiaPaint {
                shader: Pattern::new(
                    tile.as_ref(),
                    SpreadMode::Repeat,
                    FilterQuality::Bilinear,
                    1.0,
                    tiny_skia::Transform::from_scale(1.0 / across, 1.0 / down),
                ),
                anti_alias: true,
                ..SkiaPaint::default()
            };
            canvas.fill_path(path, &paint, rule, at, clip);
        }
    }
}

/// Fill a path with a gradient over `area` (left, top, width, height).
fn fill_gradient(
    canvas: &mut Pixmap,
    (path, rule): (&tiny_skia::Path, FillRule),
    gradient: &Gradient,
    [left, top, width, height]: [f32; 4],
    at: tiny_skia::Transform,
    clip: Option<&Mask>,
) {
    let Some(back) = at.invert() else { return };
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let Some(mut covered) = Pixmap::new(canvas.width(), canvas.height()) else {
        return;
    };
    let white = SkiaPaint {
        shader: Shader::SolidColor(tiny_skia::Color::WHITE),
        anti_alias: true,
        ..SkiaPaint::default()
    };
    covered.fill_path(path, &white, rule, at, clip);
    let columns: usize = covered.width() as usize;
    for (index, pixel) in covered.pixels_mut().iter_mut().enumerate() {
        let cover: u8 = pixel.alpha();
        if cover == 0 {
            continue;
        }
        let mut point = tiny_skia::Point::from_xy(
            (index % columns) as f32 + 0.5,
            (index / columns) as f32 + 0.5,
        );
        back.map_point(&mut point);
        let [r, g, b, a] = gradient
            .sample_at((point.x - left, point.y - top), (width, height))
            .to_vec4_u8();
        let alpha: u8 = (u16::from(a) * u16::from(cover) / 255) as u8;
        *pixel = tiny_skia::ColorU8::from_rgba(r, g, b, alpha).premultiply();
    }
    canvas.draw_pixmap(
        0,
        0,
        covered.as_ref(),
        &PixmapPaint::default(),
        tiny_skia::Transform::identity(),
        None,
    );
}

/// A glyph outline in the text's points, `x` along the line.
struct GlyphPath {
    path: PathBuilder,
    scale: f32,
    offset: (f32, f32),
}

impl GlyphPath {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.offset.0 + x * self.scale,
            self.offset.1 - y * self.scale,
        )
    }
}

impl ttf_parser::OutlineBuilder for GlyphPath {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.line_to(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let ((x1, y1), (x, y)) = (self.at(x1, y1), self.at(x, y));
        self.path.quad_to(x1, y1, x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let ((x1, y1), (x2, y2), (x, y)) = (self.at(x1, y1), self.at(x2, y2), self.at(x, y));
        self.path.cubic_to(x1, y1, x2, y2, x, y);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

/// The outlines of a text's glyphs, in one path.
fn text_path(text: &TextItem) -> Option<tiny_skia::Path> {
    let face = text.font.ttf();
    let mut glyphs = GlyphPath {
        path: PathBuilder::new(),
        scale: (text.size.to_pt() / text.font.units_per_em()) as f32,
        offset: (0.0, 0.0),
    };
    let mut pen: f64 = 0.0;
    for glyph in &text.glyphs {
        glyphs.offset = (
            (pen + glyph.x_offset.at(text.size).to_pt()) as f32,
            -glyph.y_offset.at(text.size).to_pt() as f32,
        );
        let _ = face.outline_glyph(ttf_parser::GlyphId(glyph.id), &mut glyphs);
        pen += glyph.x_advance.at(text.size).to_pt();
    }
    glyphs.path.finish()
}

fn draw_text(
    canvas: &mut Pixmap,
    text: &TextItem,
    at: tiny_skia::Transform,
    clip: Option<&Mask>,
    ink: Ink,
) {
    let Some(path) = text_path(text) else { return };
    fill_path(canvas, &path, &text.fill, FillRule::Winding, at, clip);
    if ink == Ink::All
        && let Some(stroke) = &text.stroke
    {
        stroke_path(canvas, &path, stroke, at, clip);
    }
}

fn draw_image(
    canvas: &mut Pixmap,
    image: &Image,
    size: Size,
    at: tiny_skia::Transform,
    clip: Option<&Mask>,
) {
    let (width, height) = (size.x.to_pt() as f32, size.y.to_pt() as f32);
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    match image.kind() {
        ImageKind::Raster(raster) => {
            let across: f32 = width * at.sx.hypot(at.ky);
            let down: f32 = height * at.kx.hypot(at.sy);
            let Some(picture) = raster_pixmap(raster.dynamic(), across, down) else {
                return;
            };
            let paint = SkiaPaint {
                shader: Pattern::new(
                    picture.as_ref(),
                    SpreadMode::Pad,
                    FilterQuality::Bilinear,
                    1.0,
                    tiny_skia::Transform::from_scale(
                        width / picture.width() as f32,
                        height / picture.height() as f32,
                    ),
                ),
                anti_alias: true,
                ..SkiaPaint::default()
            };
            if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, 0.0, width, height) {
                canvas.fill_path(
                    &PathBuilder::from_rect(rect),
                    &paint,
                    FillRule::Winding,
                    at,
                    clip,
                );
            }
        }
        ImageKind::Svg(svg) => {
            let drawing = svg.tree();
            let own = drawing.size();
            let at = at.pre_scale(width / own.width(), height / own.height());
            let Some(mut picture) = Pixmap::new(canvas.width(), canvas.height()) else {
                return;
            };
            resvg::render(drawing, at, &mut picture.as_mut());
            canvas.draw_pixmap(
                0,
                0,
                picture.as_ref(),
                &PixmapPaint::default(),
                tiny_skia::Transform::identity(),
                clip,
            );
        }
        ImageKind::Pdf(_) => {}
    }
}

/// A picture's samples, no more of them than about the ones it is shown at.
fn raster_pixmap(picture: &image::DynamicImage, across: f32, down: f32) -> Option<Pixmap> {
    let shown = |length: f32| (length.ceil().clamp(1.0, 8192.0)) as u32;
    let (width, height) = (
        picture.width().min(shown(across)),
        picture.height().min(shown(down)),
    );
    let samples: image::RgbaImage = if (width, height) == (picture.width(), picture.height()) {
        picture.to_rgba8()
    } else {
        picture.thumbnail_exact(width, height).to_rgba8()
    };
    let mut pixmap = Pixmap::new(samples.width(), samples.height())?;
    for (pixel, sample) in pixmap.pixels_mut().iter_mut().zip(samples.pixels()) {
        let [r, g, b, a] = sample.0;
        *pixel = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    Some(pixmap)
}

/// The outlines of the glyphs and filled shapes of frames, in samples.
pub(super) fn outlines(frames: &[(&Frame, Transform)], grid: Grid) -> Vec<tiny_skia::Path> {
    fn gather(frame: &Frame, transform: tiny_skia::Transform, paths: &mut Vec<tiny_skia::Path>) {
        for (position, item) in frame.items() {
            let at = transform.pre_translate(position.x.to_pt() as f32, position.y.to_pt() as f32);
            let path: Option<tiny_skia::Path> = match item {
                FrameItem::Group(group) => {
                    gather(&group.frame, at.pre_concat(skia(group.transform)), paths);
                    None
                }
                FrameItem::Text(text) => text_path(text),
                FrameItem::Shape(shape, _) if shape.fill.is_some() => {
                    geometry_path(&shape.geometry)
                }
                _ => None,
            };
            paths.extend(path.and_then(|path| path.transform(at)));
        }
    }
    let mut paths: Vec<tiny_skia::Path> = Vec::new();
    for (frame, transform) in frames {
        let at = skia(*transform).post_concat(grid.to_samples());
        gather(frame, at, &mut paths);
    }
    paths
}

/// The box all ink of a frame lies in, lines included.
pub(super) fn ink_bounds(frame: &Frame, transform: Transform) -> Option<Bounds> {
    let mut bounds: Option<Bounds> = None;
    for (position, item) in frame.items() {
        let at = transform.pre_concat(Transform::translate(position.x, position.y));
        let own: Option<Bounds> = match item {
            FrameItem::Group(group) => {
                let inner = at.pre_concat(group.transform);
                let held = ink_bounds(&group.frame, inner);
                match &group.clip {
                    Some(curve) => clip_bounds(curve, inner)
                        .zip(held)
                        .and_then(|(clip, held)| meet(clip, held)),
                    None => held,
                }
            }
            FrameItem::Text(text) => {
                text_path(text).and_then(|path| path_bounds(&path, at, line_reach(&text.stroke)))
            }
            FrameItem::Shape(shape, _) => {
                let visible = shape.fill.is_some() || line_reach(&shape.stroke) > 0.0;
                geometry_path(&shape.geometry)
                    .filter(|_| visible)
                    .and_then(|path| path_bounds(&path, at, line_reach(&shape.stroke)))
            }
            FrameItem::Image(_, size, _) => {
                corners([0.0, 0.0, size.x.to_pt() as f32, size.y.to_pt() as f32], at)
            }
            FrameItem::Link(..) | FrameItem::Tag(_) => None,
        };
        bounds = join(bounds, own);
    }
    bounds
}

fn line_reach(stroke: &Option<FixedStroke>) -> f64 {
    stroke
        .as_ref()
        .map_or(0.0, |stroke| stroke.thickness.to_pt().max(0.0) / 2.0)
}

fn path_bounds(path: &tiny_skia::Path, at: Transform, reach: f64) -> Option<Bounds> {
    let drawn = path.clone().transform(skia(at))?;
    let tight = drawn.compute_tight_bounds()?;
    let grow = (
        reach * at.sx.get().hypot(at.kx.get()),
        reach * at.ky.get().hypot(at.sy.get()),
    );
    Some([
        f64::from(tight.left()) - grow.0,
        f64::from(tight.top()) - grow.1,
        f64::from(tight.right()) + grow.0,
        f64::from(tight.bottom()) + grow.1,
    ])
}

fn corners([left, top, right, bottom]: [f32; 4], at: Transform) -> Option<Bounds> {
    let mut points = [
        tiny_skia::Point::from_xy(left, top),
        tiny_skia::Point::from_xy(right, top),
        tiny_skia::Point::from_xy(right, bottom),
        tiny_skia::Point::from_xy(left, bottom),
    ];
    skia(at).map_points(&mut points);
    points.iter().fold(None, |bounds, point| {
        let (x, y) = (f64::from(point.x), f64::from(point.y));
        join(bounds, Some([x, y, x, y]))
    })
}

pub(super) fn join(a: Option<Bounds>, b: Option<Bounds>) -> Option<Bounds> {
    match (a, b) {
        (Some(a), Some(b)) => Some([
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]),
        (a, b) => a.or(b),
    }
}

pub(super) fn meet(a: Bounds, b: Bounds) -> Option<Bounds> {
    let met = [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ];
    (met[0] <= met[2] && met[1] <= met[3]).then_some(met)
}

/// One channel of a bitmap, each sample from nothing (0) to all (1).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Plane {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) samples: Vec<f32>,
}

impl Plane {
    pub(super) fn alpha_of(pixmap: &Pixmap) -> Self {
        Self::channel(pixmap, PremultipliedColorU8::alpha)
    }

    pub(super) fn channel(pixmap: &Pixmap, of: impl Fn(PremultipliedColorU8) -> u8) -> Self {
        Self {
            width: pixmap.width() as usize,
            height: pixmap.height() as usize,
            samples: pixmap
                .pixels()
                .iter()
                .map(|pixel| f32::from(of(*pixel)) / 255.0)
                .collect(),
        }
    }

    /// Blur with a Gaussian of `sigma` samples, cut off at three.
    pub(super) fn blur(&mut self, sigma: f64) {
        if sigma < 0.05 || self.samples.is_empty() {
            return;
        }
        // A wide blur of a coarser copy looks the same and is far less work.
        const WIDE: f64 = 64.0;
        if sigma >= WIDE {
            let step: usize = (sigma / (WIDE / 2.0)) as usize;
            let mut coarse: Self = self.shrunk(step.min(self.width.max(self.height)));
            coarse.blur(sigma / step as f64);
            self.stretch_from(&coarse, step);
            return;
        }
        let reach: usize = (3.0 * sigma).ceil() as usize;
        let mut kernel: Vec<f32> = (0..=reach)
            .map(|step| (-0.5 * (step as f64 / sigma).powi(2)).exp() as f32)
            .collect();
        let total: f32 = kernel[0] + 2.0 * kernel[1..].iter().sum::<f32>();
        kernel.iter_mut().for_each(|weight| *weight /= total);

        // Rows, then columns a row of samples at a time.
        let (width, height) = (self.width, self.height);
        let mut across: Vec<f32> = vec![0.0; self.samples.len()];
        for (from, to) in self
            .samples
            .chunks_exact(width)
            .zip(across.chunks_exact_mut(width))
        {
            if from.iter().all(|sample| *sample == 0.0) {
                continue;
            }
            for (x, out) in to.iter_mut().enumerate() {
                let mut sum: f32 = from[x] * kernel[0];
                for (step, weight) in kernel.iter().enumerate().skip(1) {
                    let left = x.checked_sub(step).map_or(0.0, |x| from[x]);
                    let right = from.get(x + step).copied().unwrap_or(0.0);
                    sum += (left + right) * weight;
                }
                *out = sum;
            }
        }
        for y in 0..height {
            let out = &mut self.samples[y * width..(y + 1) * width];
            out.fill(0.0);
            let first: usize = y.saturating_sub(reach);
            for row in first..=(y + reach).min(height - 1) {
                let weight: f32 = kernel[row.abs_diff(y)];
                for (sum, sample) in out.iter_mut().zip(&across[row * width..(row + 1) * width]) {
                    *sum += sample * weight;
                }
            }
        }
    }

    /// A copy of one sample, their average, for every `step` by `step`.
    fn shrunk(&self, step: usize) -> Self {
        let (width, height) = (self.width.div_ceil(step), self.height.div_ceil(step));
        let mut samples: Vec<f32> = vec![0.0; width * height];
        let weight: f32 = 1.0 / (step * step) as f32;
        for (y, row) in self.samples.chunks_exact(self.width).enumerate() {
            for (x, sample) in row.iter().enumerate() {
                samples[y / step * width + x / step] += sample * weight;
            }
        }
        Self {
            width,
            height,
            samples,
        }
    }

    /// Take the values of a copy [`shrunk`](Self::shrunk) by `step`.
    fn stretch_from(&mut self, coarse: &Self, step: usize) {
        let place = |at: usize, count: usize| -> (usize, usize, f32) {
            let at: f64 = ((at as f64 + 0.5) / step as f64 - 0.5).clamp(0.0, (count - 1) as f64);
            let from: usize = at as usize;
            (from, (from + 1).min(count - 1), (at - from as f64) as f32)
        };
        let columns: Vec<(usize, usize, f32)> =
            (0..self.width).map(|x| place(x, coarse.width)).collect();
        for (y, row) in self.samples.chunks_exact_mut(self.width).enumerate() {
            let (above, below, down) = place(y, coarse.height);
            let line = |y: usize| &coarse.samples[y * coarse.width..(y + 1) * coarse.width];
            let (above, below) = (line(above), line(below));
            for (sample, (left, right, across)) in row.iter_mut().zip(&columns) {
                let mix = |line: &[f32]| line[*left] * (1.0 - across) + line[*right] * across;
                *sample = mix(above) * (1.0 - down) + mix(below) * down;
            }
        }
    }

    /// Grow the covered part by `reach` samples, corners rounded; shrink it
    /// where `reach` is negative, the outside of the bitmap counting as clear.
    pub(super) fn grow(&mut self, reach: f64) {
        let inward: bool = reach < 0.0;
        let distance: Vec<f64> = self.squared_distances(0.5, inward);
        let reach: f64 = reach.abs();
        for (sample, squared) in self.samples.iter_mut().zip(distance) {
            let over: f64 = (reach + 0.5 - squared.sqrt()).clamp(0.0, 1.0);
            *sample = if inward { 1.0 - over } else { over } as f32;
        }
    }
}

impl Plane {
    /// How far each covered sample lies from the edge, in samples.
    pub(super) fn distance_inside(&self) -> Self {
        // Something half clear all over has its edge where it is less so.
        let most: f32 = self.samples.iter().copied().fold(0.0, f32::max);
        let distances: Vec<f64> = self.squared_distances(most / 2.0, true);
        Self {
            width: self.width,
            height: self.height,
            samples: distances
                .into_iter()
                .map(|squared| (squared.sqrt() - 0.5).max(0.0) as f32)
                .collect(),
        }
    }

    /// The square of each sample's distance to the nearest covered one, or to
    /// the nearest clear one for `inward`. A covered sample has at least
    /// `threshold`.
    fn squared_distances(&self, threshold: f32, inward: bool) -> Vec<f64> {
        let mut distance: Vec<f64> = self
            .samples
            .iter()
            .map(|sample| {
                if (*sample >= threshold) != inward {
                    0.0
                } else {
                    f64::INFINITY
                }
            })
            .collect();
        let (width, height) = (self.width, self.height);
        let mut line: Vec<f64> = Vec::new();
        for row in distance.chunks_exact_mut(width) {
            line.clear();
            line.extend_from_slice(row);
            nearest(&line, row, inward);
        }
        let mut column: Vec<f64> = vec![0.0; height];
        for x in 0..width {
            line.clear();
            line.extend((0..height).map(|y| distance[y * width + x]));
            nearest(&line, &mut column, inward);
            for (y, value) in column.iter().enumerate() {
                distance[y * width + x] = *value;
            }
        }
        distance
    }
}

/// The lower envelope of the parabolas over `from`: one pass of the exact
/// squared distance transform (Felzenszwalb and Huttenlocher). With `edges`,
/// the places just outside the line count as distance nought.
fn nearest(from: &[f64], to: &mut [f64], edges: bool) {
    let mut roots: Vec<(f64, f64)> = Vec::new();
    let mut starts: Vec<f64> = Vec::new();
    let outside = [(-1.0, 0.0), (from.len() as f64, 0.0)];
    let places = outside[..usize::from(edges)]
        .iter()
        .copied()
        .chain(from.iter().enumerate().map(|(x, value)| (x as f64, *value)))
        .chain(outside[2 - usize::from(edges)..].iter().copied());
    for (x, height) in places.filter(|(_, height)| height.is_finite()) {
        let mut start: f64 = f64::NEG_INFINITY;
        while let Some((root, low)) = roots.last() {
            start = ((height + x * x) - (low + root * root)) / (2.0 * (x - root));
            if start > *starts.last().unwrap_or(&f64::NEG_INFINITY) {
                break;
            }
            roots.pop();
            starts.pop();
            start = f64::NEG_INFINITY;
        }
        roots.push((x, height));
        starts.push(start);
    }
    if roots.is_empty() {
        to.fill(f64::INFINITY);
        return;
    }
    let mut on: usize = 0;
    for (x, value) in to.iter_mut().enumerate() {
        let x: f64 = x as f64;
        while on + 1 < roots.len() && starts[on + 1] < x {
            on += 1;
        }
        let (root, low) = roots[on];
        *value = low + (x - root) * (x - root);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "frame_raster_tests.rs"]
mod tests;
