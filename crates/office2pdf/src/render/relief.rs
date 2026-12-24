//! Draws a front as a lit solid: its bevel, its contour and, for letters, the
//! sides an extrusion shows. PowerPoint prints all of these as pictures too.

use resvg::tiny_skia::{
    ColorU8, FillRule, Paint as SkiaPaint, PathBuilder, PathSegment, Pixmap, PremultipliedColorU8,
};
use typst::foundations::Bytes;
use typst::layout::{Frame, FrameItem, Transform};
use typst::visualize::{ExchangeFormat, Image, ImageKind, RasterFormat, RasterImage};

use super::frame_raster::{Bounds, Grid, Ink, Plane, draw, ink_bounds, join, outlines};
use crate::ir::{Bevel, Depth, Direction, Lighting, Relief, Shade};

/// Samples per point: letters and narrow bevels would show steps where a wide
/// one does not.
const FINEST: f64 = 8.0;
const COARSEST: f64 = 4.0;
/// Samples over the width of a bevel that are enough.
const BEVEL_SAMPLES: f64 = 24.0;
const WANTED_SIDE: f64 = 2000.0;
/// The most pieces the sides of one drawing are painted in.
const MAX_SIDE_PIECES: usize = 400_000;

const FRONT: Direction = [0.0, 0.0, 1.0];

/// Weaker light than this changes no picture that anyone could tell.
const FAINT: f64 = 0.01;
/// Larger pictures are left as they are.
const MOST_PIXELS: u64 = 60_000_000;
const JPEG_QUALITY: u8 = 90;

/// `frame` with its pictures lit as a level front is, each at its own fineness.
pub(super) fn light_pictures(frame: &Frame, relief: &Relief) -> Frame {
    let shade: Shade = relief.lighting.shade(FRONT);
    if (shade.scale - 1.0).abs() < FAINT && shade.white.abs() < FAINT * 255.0 {
        return frame.clone();
    }
    light_in(frame, shade)
}

fn light_in(frame: &Frame, shade: Shade) -> Frame {
    let mut lit: Frame = frame.clone();
    lit.clear();
    for (position, item) in frame.items() {
        let item: FrameItem = match item {
            FrameItem::Group(group) => {
                let mut group = group.clone();
                group.frame = light_in(&group.frame, shade);
                FrameItem::Group(group)
            }
            FrameItem::Image(image, size, span) => FrameItem::Image(
                lit_image(image, shade).unwrap_or_else(|| image.clone()),
                *size,
                *span,
            ),
            item => item.clone(),
        };
        lit.push(*position, item);
    }
    lit
}

fn lit_image(image: &Image, shade: Shade) -> Option<Image> {
    let ImageKind::Raster(raster) = image.kind() else {
        return None;
    };
    if u64::from(raster.width()) * u64::from(raster.height()) > MOST_PIXELS {
        return None;
    }
    let is_photo: bool = raster.format() == RasterFormat::Exchange(ExchangeFormat::Jpg);
    let mut bytes = std::io::Cursor::new(Vec::new());
    let light = |channels: &mut [u8]| {
        for channel in channels {
            *channel = shade.apply(*channel);
        }
    };
    let format: ExchangeFormat = if is_photo {
        let mut picture = raster.dynamic().to_rgb8();
        picture.pixels_mut().for_each(|pixel| light(&mut pixel.0));
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY);
        picture.write_with_encoder(encoder).ok()?;
        ExchangeFormat::Jpg
    } else {
        let mut picture = raster.dynamic().to_rgba8();
        picture
            .pixels_mut()
            .for_each(|pixel| light(&mut pixel.0[..3]));
        picture.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
        ExchangeFormat::Png
    };
    let raster = RasterImage::plain(Bytes::new(bytes.into_inner()), format).ok()?;
    Some(Image::plain(raster))
}

/// What the frames show, in relief. With `rim_only` all but the bevel stays
/// clear, for a picture finer than this bitmap.
pub(super) fn raise(
    frames: &[(&Frame, Transform)],
    relief: &Relief,
    rim_only: bool,
) -> Option<(Pixmap, Grid)> {
    if rim_only && relief.bevel.is_none() && relief.contour.is_none() {
        return None;
    }
    let own: Bounds = frames
        .iter()
        .map(|(frame, transform)| ink_bounds(frame, *transform))
        .fold(None, join)?;
    let (right, down) = relief.depth.map_or((0.0, 0.0), |depth| depth.shift);
    let bounds: Bounds = [
        own[0] + right.min(0.0),
        own[1] + down.min(0.0),
        own[2] + right.max(0.0),
        own[3] + down.max(0.0),
    ];
    let margin: f64 = relief.contour.map_or(0.0, |(width, _)| width) + 0.5;
    let side: f64 = (bounds[2] - bounds[0]).max(bounds[3] - bounds[1]);
    let detail: f64 = relief
        .bevel
        .map_or(FINEST, |bevel| BEVEL_SAMPLES / bevel.width);
    let scale: f64 = detail
        .min(WANTED_SIDE / side.max(1.0))
        .clamp(COARSEST, FINEST);
    let grid = Grid::over(bounds, margin, scale)?;
    let drawn: Pixmap = draw(frames, grid, Ink::All)?;
    let mut canvas = Pixmap::new(grid.width, grid.height)?;
    if let Some(depth) = &relief.depth {
        draw_sides(&mut canvas, frames, grid, depth, &relief.lighting, &drawn);
    }
    if let Some((width, color)) = relief.contour {
        let mut around = Plane::alpha_of(&drawn);
        around.grow(width * grid.scale);
        let shade: Shade = relief.lighting.shade(FRONT);
        let [r, g, b] = color.map(|channel| shade.apply(channel));
        for (pixel, share) in canvas.pixels_mut().iter_mut().zip(&around.samples) {
            let alpha: u8 = (share * 255.0).round().clamp(0.0, 255.0) as u8;
            *pixel = over(ColorU8::from_rgba(r, g, b, alpha), *pixel);
        }
    }
    draw_front(&mut canvas, &drawn, grid, relief, rim_only);
    Some((canvas, grid))
}

/// `top` laid over `under`.
fn over(top: ColorU8, under: PremultipliedColorU8) -> PremultipliedColorU8 {
    let top: PremultipliedColorU8 = top.premultiply();
    if top.alpha() == 255 || under.alpha() == 0 {
        return top;
    }
    let left: u16 = 255 - u16::from(top.alpha());
    let mix = |top: u8, under: u8| (u16::from(top) + u16::from(under) * left / 255).min(255) as u8;
    let alpha: u8 = mix(top.alpha(), under.alpha());
    PremultipliedColorU8::from_rgba(
        mix(top.red(), under.red()).min(alpha),
        mix(top.green(), under.green()).min(alpha),
        mix(top.blue(), under.blue()).min(alpha),
        alpha,
    )
    .unwrap_or(top)
}

fn draw_front(canvas: &mut Pixmap, drawn: &Pixmap, grid: Grid, relief: &Relief, rim_only: bool) {
    let flat: Shade = relief.lighting.shade(FRONT);
    let slopes = relief.bevel.map(|bevel| {
        let mut inside: Plane = Plane::alpha_of(drawn).distance_inside();
        inside.blur(1.0);
        (bevel, inside)
    });
    let columns: usize = drawn.width() as usize;
    for (index, (pixel, source)) in canvas
        .pixels_mut()
        .iter_mut()
        .zip(drawn.pixels())
        .enumerate()
    {
        if source.alpha() == 0 {
            continue;
        }
        let normal: Option<Direction> = slopes.as_ref().and_then(|(bevel, inside)| {
            bevel_normal(bevel, inside, grid.scale, index % columns, index / columns)
        });
        if normal.is_none() && rim_only {
            // The picture itself shows here, not what lies behind the front.
            let left: u16 = 255 - u16::from(source.alpha());
            let fade = |channel: u8| (u16::from(channel) * left / 255) as u8;
            *pixel = PremultipliedColorU8::from_rgba(
                fade(pixel.red()),
                fade(pixel.green()),
                fade(pixel.blue()),
                fade(pixel.alpha()),
            )
            .unwrap_or(*pixel);
            continue;
        }
        let shade: Shade = normal.map_or(flat, |normal| relief.lighting.shade(normal));
        let color: ColorU8 = source.demultiply();
        let lit = ColorU8::from_rgba(
            shade.apply(color.red()),
            shade.apply(color.green()),
            shade.apply(color.blue()),
            color.alpha(),
        );
        *pixel = over(lit, *pixel);
    }
}

/// Which way the bevel faces at a sample, or `None` on the level inside it.
fn bevel_normal(
    bevel: &Bevel,
    inside: &Plane,
    scale: f64,
    x: usize,
    y: usize,
) -> Option<Direction> {
    let at = |x: usize, y: usize| {
        f64::from(inside.samples[y.min(inside.height - 1) * inside.width + x.min(inside.width - 1)])
    };
    let depth: f64 = at(x, y) / scale;
    if depth >= bevel.width {
        return None;
    }
    let slope: f64 = bevel.slope(depth);
    let across: f64 = at(x + 1, y) - at(x.saturating_sub(1), y);
    let down: f64 = at(x, y + 1) - at(x, y.saturating_sub(1));
    let length: f64 = across.hypot(down);
    if length < 1e-6 {
        return Some(FRONT);
    }
    // Along a ridge both sides cancel, and the front lies level.
    let slope: f64 = slope * length.min(1.0) / length;
    // It rises inwards, so it faces outwards.
    let (x, y) = (-across * slope, down * slope);
    let size: f64 = (x * x + y * y + 1.0).sqrt();
    Some([x / size, y / size, 1.0 / size])
}

/// Paint what an extrusion shows behind the front, back to front.
fn draw_sides(
    canvas: &mut Pixmap,
    frames: &[(&Frame, Transform)],
    grid: Grid,
    depth: &Depth,
    lighting: &Lighting,
    drawn: &Pixmap,
) {
    let own: Option<ColorU8> = drawn
        .pixels()
        .iter()
        .max_by_key(|pixel| pixel.alpha())
        .map(|pixel| pixel.demultiply());
    let Some(color) = depth
        .color
        .or(own.map(|color| [color.red(), color.green(), color.blue()]))
    else {
        return;
    };
    let edges: Vec<((f32, f32), (f32, f32), [u8; 3])> = edges(frames, grid)
        .into_iter()
        .filter_map(|(from, to)| {
            let (dx, dy) = (f64::from(to.0 - from.0), f64::from(to.1 - from.1));
            let length: f64 = dx.hypot(dy);
            if length < 1e-6 {
                return None;
            }
            // A side hidden from the viewer is painted over by a nearer one.
            let normal: Direction = [dy / length, dx / length, 0.0];
            let faces: f64 = normal[0] * lighting.viewer[0] + normal[1] * lighting.viewer[1];
            let sign: f64 = if faces < 0.0 { -1.0 } else { 1.0 };
            let shade: Shade = lighting.shade(normal.map(|part| part * sign));
            Some((from, to, color.map(|channel| shade.apply(channel))))
        })
        .collect();
    let (right, down) = (
        (depth.shift.0 * grid.scale) as f32,
        (depth.shift.1 * grid.scale) as f32,
    );
    let steps: usize = ((right.hypot(down) / 0.8).ceil() as usize)
        .min(MAX_SIDE_PIECES / edges.len().max(1))
        .max(1);
    for step in (0..steps).rev() {
        let (far, near) = ((step + 1) as f32 / steps as f32, step as f32 / steps as f32);
        for (from, to, [r, g, b]) in &edges {
            let mut path = PathBuilder::new();
            path.move_to(from.0 + right * far, from.1 + down * far);
            path.line_to(to.0 + right * far, to.1 + down * far);
            path.line_to(to.0 + right * near, to.1 + down * near);
            path.line_to(from.0 + right * near, from.1 + down * near);
            path.close();
            let Some(path) = path.finish() else { continue };
            let mut paint = SkiaPaint::default();
            paint.set_color_rgba8(*r, *g, *b, 255);
            paint.anti_alias = false;
            canvas.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                resvg::tiny_skia::Transform::identity(),
                None,
            );
        }
    }
}

type Edge = ((f32, f32), (f32, f32));

/// The outlines of what the frames fill, in samples, curves cut to pieces.
fn edges(frames: &[(&Frame, Transform)], grid: Grid) -> Vec<Edge> {
    const PIECES: usize = 6;
    let mut edges: Vec<Edge> = Vec::new();
    for path in outlines(frames, grid) {
        let (mut start, mut at) = ((0.0, 0.0), (0.0, 0.0));
        for segment in path.segments() {
            let from = at;
            let mut curve = |of: &dyn Fn(f32) -> (f32, f32)| {
                for piece in 1..=PIECES {
                    let next = of(piece as f32 / PIECES as f32);
                    edges.push((at, next));
                    at = next;
                }
            };
            match segment {
                PathSegment::MoveTo(to) => {
                    start = (to.x, to.y);
                    at = start;
                }
                PathSegment::LineTo(to) => {
                    edges.push((at, (to.x, to.y)));
                    at = (to.x, to.y);
                }
                PathSegment::QuadTo(control, to) => {
                    curve(&|t| {
                        let s = 1.0 - t;
                        let mix = |a: f32, b: f32, c: f32| s * s * a + 2.0 * s * t * b + t * t * c;
                        (mix(from.0, control.x, to.x), mix(from.1, control.y, to.y))
                    });
                }
                PathSegment::CubicTo(a, b, to) => {
                    curve(&|t| {
                        let s = 1.0 - t;
                        let mix = |p: f32, q: f32, r: f32, u: f32| {
                            s * s * s * p + 3.0 * s * t * (s * q + t * r) + t * t * t * u
                        };
                        (mix(from.0, a.x, b.x, to.x), mix(from.1, a.y, b.y, to.y))
                    });
                }
                PathSegment::Close => {
                    edges.push((at, start));
                    at = start;
                }
            }
        }
    }
    edges
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "relief_tests.rs"]
mod tests;
