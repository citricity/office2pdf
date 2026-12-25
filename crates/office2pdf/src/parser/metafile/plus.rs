//! EMF+ records (MS-EMFPLUS), the GDI+ drawing that EMF comments carry.
//!
//! PowerPoint plays these where a file has them, so a see-through fill is
//! see-through and a gradient is one shading. The GDI records between them
//! only stand in for a reader that knows no EMF+, except after `GetDC`, which
//! hands the drawing over to GDI: Office writes all its text that way. A
//! record this module does not play leaves the word to its stand-ins too.

use std::collections::HashMap;
use std::rc::Rc;

use super::dc::{
    self, DefinedImage, DeviceContext, IDENTITY, Matrix, Point, State, apply, compose,
    device_gradient, number,
};
use super::shapes::{ArcClosing, Path};
use super::text::{self, TextRecord};
use super::{read_f32, read_i16, read_u16, read_u32};
use crate::ir::PatternPreset;

/// An object in pieces may not grow past this.
const MAX_OBJECT: usize = 64 << 20;
const MAX_SAVED: usize = 4096;
const MAX_STOPS: usize = 256;
/// Sides of a path gradient that are shaded one by one.
const MAX_SIDES: usize = 64;
const MAX_REGION_DEPTH: usize = 16;
/// Text is set at so many units to one of the world's, as the device context
/// counts a font's height in whole ones.
const FINE: f64 = 64.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Argb(u32);

impl Argb {
    fn hex(self) -> String {
        format!("#{:06x}", self.0 & 0xFF_FFFF)
    }

    fn opacity(self) -> f64 {
        f64::from(self.0 >> 24) / 255.0
    }

    fn mix(self, other: Self, share: f64) -> Self {
        self.mix_by(other, share, 1.0)
    }

    /// The mix of the light the colours stand for.
    fn mix_light(self, other: Self, share: f64) -> Self {
        self.mix_by(other, share, 2.2)
    }

    fn mix_by(self, other: Self, share: f64, gamma: f64) -> Self {
        let channel = |shift: u32, gamma: f64| {
            let own = |color: Self| (f64::from(color.0 >> shift & 255) / 255.0).powf(gamma);
            let (a, b) = (own(self), own(other));
            let mixed = (a + (b - a) * share).max(0.0).powf(1.0 / gamma);
            ((mixed * 255.0).round() as u32).min(255) << shift
        };
        Self(channel(24, 1.0) | channel(16, gamma) | channel(8, gamma) | channel(0, gamma))
    }

    /// ` name="#rrggbb" name-opacity="…"`.
    fn attributes(self, name: &str) -> String {
        let mut text = format!("{name}=\"{}\"", self.hex());
        if self.0 >> 24 != 255 {
            text.push_str(&format!(
                " {}-opacity=\"{}\"",
                name.trim_end_matches("-color"),
                number(self.opacity())
            ));
        }
        text
    }
}

type Stops = Vec<(f64, Argb)>;

#[derive(Clone, Debug)]
enum Brush {
    Solid(Argb),
    Hatch {
        preset: PatternPreset,
        lines: Argb,
        between: Argb,
    },
    Linear {
        /// `[left, top, width, height]`; the colours run from left to right.
        rect: [f64; 4],
        transform: Matrix,
        wrap: u32,
        stops: Stops,
    },
    /// Colours running from a boundary to a centre, which has the offset 1.
    Path {
        center: Point,
        boundary: Outline,
        transform: Matrix,
        stops: Stops,
    },
    /// Textures, which the stand-ins paint.
    Other,
}

#[derive(Clone, Debug)]
struct Pen {
    width: f64,
    unit: u32,
    dashes: Vec<f64>,
    dash_offset: f64,
    cap: &'static str,
    join: &'static str,
    miter_limit: f64,
    brush: Brush,
    /// Whether arrowheads, compound lines or an inset make it more than a
    /// plain stroke.
    is_special: bool,
}

/// A path's points and their types, as stored.
#[derive(Clone, Debug, Default)]
struct Outline {
    points: Vec<Point>,
    kinds: Vec<u8>,
    winding: bool,
}

impl Outline {
    fn path(&self, matrix: &Matrix) -> Path {
        let mut path = Path::default();
        let mut at = 0;
        while let (Some(&point), Some(&kind)) = (self.points.get(at), self.kinds.get(at)) {
            let mut last = kind;
            match kind & 7 {
                0 => path.move_to(apply(matrix, point)),
                3 if at + 2 < self.points.len().min(self.kinds.len()) => {
                    path.curve_to([0, 1, 2].map(|step| apply(matrix, self.points[at + step])));
                    last = self.kinds[at + 2];
                    at += 2;
                }
                _ if path.has_position() => path.line_to(apply(matrix, point)),
                _ => path.move_to(apply(matrix, point)),
            }
            if last & 0x80 != 0 {
                path.close();
            }
            at += 1;
        }
        path
    }

    fn has_curves(&self) -> bool {
        self.kinds.iter().any(|kind| kind & 7 == 3)
    }
}

#[derive(Clone, Debug)]
enum Region {
    Everything,
    Nothing,
    Rect([f64; 4]),
    Path(Outline),
    Pair(u32, Box<Region>, Box<Region>),
}

impl Region {
    fn points(&self) -> usize {
        match self {
            Self::Path(outline) => outline.points.len(),
            Self::Pair(_, first, second) => first.points() + second.points(),
            _ => 4,
        }
    }
}

enum Object {
    Brush(Brush),
    Pen(Pen),
    Path(Outline),
    Region(Region),
    Image(Picture),
    Font(TextFont),
    Layout(TextLayout),
}

/// A bitmap as the file stores it, decoded only when it is drawn: a small
/// file can hold pictures of any size.
struct Picture {
    data: Vec<u8>,
    /// The parts drawn so far, `[left, top, right, bottom]` in its pixels.
    drawn: HashMap<[u32; 4], Option<DefinedImage>>,
}

/// A GDI+ font. The size is in `unit`s.
struct TextFont {
    size: f64,
    unit: u32,
    style: u32,
    family: String,
}

/// Where a string stands in its box, 0 to 2 from its near to its far side.
#[derive(Clone, Copy, Default)]
struct TextLayout {
    along: u32,
    down: u32,
    is_one_line: bool,
}

struct Saved {
    index: u32,
    state: State,
    own_world: Matrix,
    container: Matrix,
    page_scale: f64,
}

pub(super) struct Plus {
    objects: HashMap<u8, Object>,
    /// The object still coming in pieces: its kind and place, and its bytes.
    partial: Option<(u16, Vec<u8>)>,
    /// The GDI+ side's state while GDI's own is in the device context.
    state: State,
    saved: Vec<Saved>,
    /// The world transform within the container at hand, and the container's.
    own_world: Matrix,
    container: Matrix,
    /// The picture decoded last, and the place it is stored at.
    decoded: Option<(u8, Rc<image::RgbaImage>)>,
    page_scale: f64,
    dpi: f64,
    /// GDI records stand in for the EMF+ ones.
    has_stand_ins: bool,
}

/// Whether the file's EMF+ records draw, or hand over to GDI: a header alone
/// says nothing about the GDI records that follow it.
pub(super) fn draws(mut kinds: impl Iterator<Item = u16>) -> bool {
    kinds.any(|kind| kind == 0x4004 || is_drawing(kind))
}

fn is_drawing(kind: u16) -> bool {
    matches!(kind, 0x4009..=0x401C | 0x4036 | 0x4037)
}

/// The records of one EMF+ comment: kind, flags and data.
pub(super) fn records(comment: &[u8]) -> impl Iterator<Item = (u16, u16, &[u8])> {
    let mut offset = 0usize;
    std::iter::from_fn(move || {
        let kind = read_u16(comment, offset)?;
        let flags = read_u16(comment, offset + 2)?;
        let size = read_u32(comment, offset + 4)? as usize;
        let length = read_u32(comment, offset + 8)? as usize;
        let start = offset + 12;
        if size < 12 {
            return None;
        }
        let end = start.checked_add(length)?.min(comment.len());
        offset = offset.checked_add(size)?;
        Some((kind, flags, comment.get(start..end)?))
    })
}

impl Plus {
    pub(super) fn new(dc: &DeviceContext) -> Self {
        Self {
            objects: HashMap::new(),
            partial: None,
            state: dc.state.clone(),
            saved: Vec::new(),
            own_world: dc.state.world,
            container: IDENTITY,
            decoded: None,
            page_scale: 1.0,
            dpi: 96.0,
            has_stand_ins: true,
        }
    }

    /// Play one comment's records. Returns whether GDI draws from here on.
    pub(super) fn play(&mut self, dc: &mut DeviceContext, comment: &[u8]) -> bool {
        dc.set_muted(false);
        std::mem::swap(&mut dc.state, &mut self.state);
        let mut gdi_draws = false;
        // Something drawn here was left to the GDI records after the comment,
        // which stand in for all of it.
        let mut is_left_out = false;
        for (kind, flags, data) in records(comment) {
            const GET_DC: u16 = 0x4004;
            const END_OF_FILE: u16 = 0x4002;
            if dc.is_full() {
                break;
            }
            let was_played = self.record(dc, kind, flags, data);
            if matches!(kind, GET_DC | END_OF_FILE) {
                gdi_draws = true;
            } else if is_drawing(kind) {
                gdi_draws = false;
                // One cut short is as good as one not known.
                is_left_out |= was_played != Some(true);
            }
        }
        std::mem::swap(&mut dc.state, &mut self.state);
        gdi_draws || is_left_out
    }

    /// World and page to device pixels.
    fn matrix(&self, dc: &DeviceContext) -> Matrix {
        self.matrix_of(&dc.state)
    }

    fn matrix_of(&self, state: &State) -> Matrix {
        let scale = self.page_scale;
        compose(state.world, [scale, 0.0, 0.0, scale, 0.0, 0.0])
    }

    /// `None` for a record too short for its fields, `Some(false)` for one
    /// that is left to its stand-ins.
    fn record(
        &mut self,
        dc: &mut DeviceContext,
        kind: u16,
        flags: u16,
        data: &[u8],
    ) -> Option<bool> {
        const COMPRESSED: u16 = 0x4000;
        const IS_COLOR: u16 = 0x8000;
        const RELATIVE: u16 = 0x800;
        let id = flags as u8;
        let small = flags & COMPRESSED != 0;
        let matrix = self.matrix(dc);
        let color_or_brush = |offset: usize| -> Option<Result<Argb, u8>> {
            let value = read_u32(data, offset)?;
            Some(if flags & IS_COLOR != 0 {
                Ok(Argb(value))
            } else {
                Err(value as u8)
            })
        };
        let append = flags & 0x2000 != 0;
        match kind {
            0x4001 => {
                self.has_stand_ins = flags & 1 != 0;
                if let Some(dpi) = read_u32(data, 8).filter(|dpi| (1..100_000).contains(dpi)) {
                    self.dpi = f64::from(dpi);
                }
            }
            0x4008 => return self.object(dc, flags, data),
            0x4009 => {
                let color = Argb(read_u32(data, 0)?);
                if let Some([left, top, right, bottom]) = dc.frame {
                    let page = Path::rectangle((left, top), (right, bottom), &IDENTITY);
                    fill(dc, &page, false, &Brush::Solid(color), &matrix);
                }
            }
            0x400A | 0x400B => {
                let at = if kind == 0x400A { 4 } else { 0 };
                let count = read_u32(data, at)? as usize;
                let size = if small { 8 } else { 16 };
                if data.len().saturating_sub(at + 4) / size < count {
                    return None;
                }
                dc.count_points(count * 4);
                let mut path = Path::default();
                for index in 0..count {
                    let [x, y, width, height] =
                        rect(data, at + 4 + index.checked_mul(size)?, small)?;
                    path.append(&Path::rectangle((x, y), (x + width, y + height), &matrix));
                }
                return if kind == 0x400A {
                    // Overlapping rectangles are each filled.
                    self.fill(dc, &path, true, color_or_brush(0)?)
                } else {
                    self.stroke(dc, &path, id)
                };
            }
            0x400C | 0x400D | 0x4019 => {
                let at = if kind == 0x400C { 4 } else { 0 };
                let count = read_u32(data, at)? as usize;
                if flags & RELATIVE != 0 {
                    return Some(false);
                }
                let points = points(data, at + 4, count, small)?;
                dc.count_points(count);
                let mut path = Path::default();
                path.polyline(&points, kind == 0x4019, &matrix);
                let closed = kind == 0x400C || (kind == 0x400D && append);
                if closed {
                    path.close();
                }
                return if kind == 0x400C {
                    self.fill(dc, &path, false, color_or_brush(0)?)
                } else {
                    self.stroke(dc, &path, id)
                };
            }
            0x400E | 0x400F => {
                let at = if kind == 0x400E { 4 } else { 0 };
                let [x, y, width, height] = rect(data, at, small)?;
                let path = Path::ellipse([x, y, x + width, y + height], &matrix);
                return if kind == 0x400E {
                    self.fill(dc, &path, false, color_or_brush(0)?)
                } else {
                    self.stroke(dc, &path, id)
                };
            }
            0x4010..=0x4012 => {
                let at = if kind == 0x4010 { 4 } else { 0 };
                let (start, sweep) = (read_f32(data, at)?, read_f32(data, at + 4)?);
                let [x, y, width, height] = rect(data, at + 8, small)?;
                // A sweep of nothing draws nothing; GDI's arcs, whose ends
                // are points, would go all the way round.
                if sweep.abs() < 1e-4 {
                    return Some(true);
                }
                let bounds = [x, y, x + width, y + height];
                let closing = if kind == 0x4012 {
                    ArcClosing::Open
                } else {
                    ArcClosing::Pie
                };
                let path = if sweep.abs() >= 360.0 {
                    Path::ellipse(bounds, &matrix)
                } else {
                    let center = (x + width / 2.0, y + height / 2.0);
                    let radial = |degrees: f64| {
                        let (sin, cos) = degrees.to_radians().sin_cos();
                        (center.0 + cos * 1000.0, center.1 + sin * 1000.0)
                    };
                    Path::ellipse_part(
                        bounds,
                        radial(start),
                        radial(start + sweep),
                        sweep > 0.0,
                        closing,
                        &matrix,
                    )
                };
                return if kind == 0x4010 {
                    self.fill(dc, &path, false, color_or_brush(0)?)
                } else {
                    self.stroke(dc, &path, id)
                };
            }
            0x4014 => {
                let Some(Object::Path(outline)) = self.objects.get(&id) else {
                    return Some(false);
                };
                dc.count_points(outline.points.len());
                let (path, winding) = (outline.path(&matrix), outline.winding);
                return self.fill(dc, &path, winding, color_or_brush(0)?);
            }
            0x4015 => {
                let Some(Object::Path(outline)) = self.objects.get(&id) else {
                    return Some(false);
                };
                dc.count_points(outline.points.len());
                let path = outline.path(&matrix);
                return self.stroke(dc, &path, read_u32(data, 0)? as u8);
            }
            0x401A | 0x401B => {
                const UNIT_PIXEL: u32 = 2;
                if read_u32(data, 4)? != UNIT_PIXEL || flags & RELATIVE != 0 {
                    return Some(false);
                }
                let source = rect(data, 8, false)?;
                let corners = if kind == 0x401A {
                    let [x, y, width, height] = rect(data, 24, small)?;
                    [(x, y), (x + width, y), (x, y + height)]
                } else {
                    let corners = points(data, 28, 3, small)?;
                    [corners[0], corners[1], corners[2]]
                };
                return self.draw_image(dc, id, source, corners.map(|at| apply(&matrix, at)));
            }
            0x4025 => self.save(dc, read_u32(data, 0)?),
            0x4028 => {
                self.save(dc, read_u32(data, 0)?);
                self.container = dc.state.world;
                self.set_world(dc, IDENTITY);
            }
            0x4026 | 0x4029 => self.restore(dc, read_u32(data, 0)?),
            0x4027 => {
                let to = rect(data, 0, false)?;
                let from = rect(data, 16, false)?;
                self.save(dc, read_u32(data, 32)?);
                self.container = dc.state.world;
                if from[2] != 0.0 && from[3] != 0.0 {
                    let (x, y) = (to[2] / from[2], to[3] / from[3]);
                    let into = [x, 0.0, 0.0, y, to[0] - from[0] * x, to[1] - from[1] * y];
                    self.container = compose(into, self.container);
                }
                self.set_world(dc, IDENTITY);
            }
            0x402A => self.set_world(dc, transform(data, 0)?),
            0x402B => self.set_world(dc, IDENTITY),
            0x402C..=0x402F => {
                let value = |index: usize| read_f32(data, index * 4);
                let change: Matrix = match kind {
                    0x402C => transform(data, 0)?,
                    0x402D => [1.0, 0.0, 0.0, 1.0, value(0)?, value(1)?],
                    0x402E => [value(0)?, 0.0, 0.0, value(1)?, 0.0, 0.0],
                    _ => {
                        let (sin, cos) = value(0)?.to_radians().sin_cos();
                        [cos, sin, -sin, cos, 0.0, 0.0]
                    }
                };
                let world = if append {
                    compose(self.own_world, change)
                } else {
                    compose(change, self.own_world)
                };
                self.set_world(dc, world);
            }
            0x4030 => {
                let scale = read_f32(data, 0)? * self.unit_pixels(u32::from(id));
                if scale.is_finite() && scale > 0.0 {
                    self.page_scale = scale;
                }
            }
            0x4031 => dc.clear_clip(),
            0x4032 => {
                let [x, y, width, height] = rect(data, 0, false)?;
                clip(
                    dc,
                    Region::Rect([x, y, x + width, y + height]),
                    flags,
                    &matrix,
                );
            }
            0x4033 | 0x4034 => {
                let region = match self.objects.get(&id) {
                    Some(Object::Path(outline)) => Region::Path(outline.clone()),
                    Some(Object::Region(region)) => region.clone(),
                    _ => return None,
                };
                dc.count_points(region.points());
                clip(dc, region, flags, &matrix);
            }
            0x4035 => {
                // The page mapping is the identity on this side.
                dc.offset_clip((
                    read_f32(data, 0)? * self.page_scale,
                    read_f32(data, 4)? * self.page_scale,
                ));
            }
            0x401C if !self.has_stand_ins => {
                let color = color_or_brush(0)?;
                let layout = read_u32(data, 4)? as u8;
                let count = read_u32(data, 8)? as usize;
                let bounds = rect(data, 12, false)?;
                let bytes = data.get(28..)?;
                dc.losses.is_cut_short |= count > text::MAX_CHARS;
                let units: Vec<u16> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .take(count.min(text::MAX_CHARS))
                    .map(|unit| u16::from_le_bytes(*unit))
                    .collect();
                return self.string(dc, id, color, layout, bounds, &units);
            }
            0x4036 if !self.has_stand_ins => {
                return self.glyphs(dc, id, color_or_brush(0)?, data);
            }
            // FillRegion, the cardinal splines, strings and glyph runs.
            0x4013 | 0x4016..=0x4018 | 0x401C | 0x4036 | 0x4037 => return Some(false),
            _ => {}
        }
        Some(true)
    }

    /// Device pixels in one of a `UnitType`.
    fn unit_pixels(&self, unit: u32) -> f64 {
        match unit {
            3 => self.dpi / 72.0,
            4 => self.dpi,
            5 => self.dpi / 300.0,
            6 => self.dpi / 25.4,
            _ => 1.0,
        }
    }

    fn save(&mut self, dc: &DeviceContext, index: u32) {
        if self.saved.len() < MAX_SAVED {
            self.saved.push(Saved {
                index,
                state: dc.state.clone(),
                own_world: self.own_world,
                container: self.container,
                page_scale: self.page_scale,
            });
        }
    }

    /// Set the world transform, which is told from the container at hand.
    fn set_world(&mut self, dc: &mut DeviceContext, world: Matrix) {
        self.own_world = world;
        dc.state.world = compose(world, self.container);
    }

    fn restore(&mut self, dc: &mut DeviceContext, index: u32) {
        if let Some(at) = self.saved.iter().rposition(|saved| saved.index == index) {
            self.saved.truncate(at + 1);
            if let Some(saved) = self.saved.pop() {
                dc.state = saved.state;
                self.own_world = saved.own_world;
                self.container = saved.container;
                self.page_scale = saved.page_scale;
            }
        }
    }

    /// Paint `source` of an image onto the parallelogram of three device
    /// points: the corners at its top left, top right and bottom left.
    fn draw_image(
        &mut self,
        dc: &mut DeviceContext,
        place: u8,
        [x, y, width, height]: [f64; 4],
        [origin, right, down]: [Point; 3],
    ) -> Option<bool> {
        let Some(Object::Image(picture)) = self.objects.get_mut(&place) else {
            return Some(false);
        };
        let Some(size) = picture_size(&picture.data) else {
            return Some(false);
        };
        let (full_width, full_height) = (f64::from(size.0), f64::from(size.1));
        if !(width > 0.0 && height > 0.0) {
            return Some(true);
        }
        // Whole pixels of the picture, at least one; what the source counts
        // beyond the picture stays empty.
        let x0 = x.round().clamp(0.0, full_width - 1.0);
        let y0 = y.round().clamp(0.0, full_height - 1.0);
        let x1 = (x + width).round().clamp(x0 + 1.0, full_width);
        let y1 = (y + height).round().clamp(y0 + 1.0, full_height);
        let near = |a: f64, b: f64| (a - b).abs() <= 1.0;
        let fits = near(x, x0) && near(y, y0) && near(x + width, x1) && near(y + height, y1);
        let at = |at_x: f64, at_y: f64| {
            let (across, along) = if fits {
                ((at_x - x0) / (x1 - x0), (at_y - y0) / (y1 - y0))
            } else {
                ((at_x - x) / width, (at_y - y) / height)
            };
            (
                origin.0 + (right.0 - origin.0) * across + (down.0 - origin.0) * along,
                origin.1 + (right.1 - origin.1) * across + (down.1 - origin.1) * along,
            )
        };
        let corners = [at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)];
        let part = [x0 as u32, y0 as u32, x1 as u32, y1 as u32];
        if !picture.drawn.contains_key(&part) {
            let decoded = match &self.decoded {
                Some((last, image)) if *last == place => Some(image.clone()),
                _ => read_image(dc, &picture.data).map(Rc::new),
            };
            let image = decoded.as_ref().and_then(|image| {
                let [left, top, right, bottom] = part;
                if image.dimensions() == (right, bottom) && (left, top) == (0, 0) {
                    dc.define_image(image)
                } else {
                    let part = image::imageops::crop_imm(
                        image.as_ref(),
                        left,
                        top,
                        right - left,
                        bottom - top,
                    );
                    dc.define_image(&part.to_image())
                }
            });
            picture.drawn.insert(part, image);
            self.decoded = decoded.map(|image| (place, image));
        }
        let Some(Some(image)) = picture.drawn.get_mut(&part) else {
            return Some(false);
        };
        dc.emit_defined_image(corners, image);
        Some(true)
    }

    fn fill(
        &self,
        dc: &mut DeviceContext,
        path: &Path,
        winding: bool,
        brush: Result<Argb, u8>,
    ) -> Option<bool> {
        let brush = match brush {
            Ok(color) => Brush::Solid(color),
            Err(id) => match self.objects.get(&id) {
                Some(Object::Brush(brush)) => brush.clone(),
                _ => return Some(false),
            },
        };
        let matrix = self.matrix(dc);
        Some(fill(dc, path, winding, &brush, &matrix))
    }

    fn stroke(&self, dc: &mut DeviceContext, path: &Path, pen: u8) -> Option<bool> {
        let Some(Object::Pen(pen)) = self.objects.get(&pen) else {
            return Some(false);
        };
        let Brush::Solid(color) = &pen.brush else {
            return Some(false);
        };
        // A plain line is better than none.
        if pen.is_special && self.has_stand_ins {
            return Some(false);
        }
        let Some([left, top, right, bottom]) = path.bounds() else {
            return Some(true);
        };
        const UNIT_WORLD: u32 = 0;
        let scale = if pen.unit == UNIT_WORLD {
            let [a, b, c, d, _, _] = self.matrix(dc);
            (a * d - b * c).abs().sqrt()
        } else {
            self.unit_pixels(pen.unit)
        };
        let width = Some(pen.width * scale)
            .filter(|width| width.is_finite())
            .map_or(1.0, |width| width.max(1.0));
        let mut markup = format!(
            "<path d=\"{}\" fill=\"none\" {} stroke-width=\"{}\" stroke-linecap=\"{}\" \
             stroke-linejoin=\"{}\" stroke-miterlimit=\"{}\"",
            path.data(),
            color.attributes("stroke"),
            number(width),
            pen.cap,
            pen.join,
            number(pen.miter_limit),
        );
        let total: f64 = pen.dashes.iter().sum();
        if total > 0.0 {
            let list: Vec<String> = (pen.dashes.iter())
                .map(|dash| number(dash * width))
                .collect();
            markup.push_str(&format!(
                " stroke-dasharray=\"{}\" stroke-dashoffset=\"{}\"",
                list.join(" "),
                number(pen.dash_offset * width)
            ));
        }
        markup.push_str("/>");
        dc.emit(
            [left - width, top - width, right + width, bottom + width],
            &markup,
        );
        Some(true)
    }

    /// A `DrawString` record, one line for each of the string's own.
    fn string(
        &self,
        dc: &mut DeviceContext,
        font: u8,
        color: Result<Argb, u8>,
        layout: u8,
        [x, y, width, height]: [f64; 4],
        units: &[u16],
    ) -> Option<bool> {
        /// The room GDI+ leaves at either end of a line.
        const SIDE_ROOM_EM: f64 = 1.0 / 6.0;
        let Some(size) = self.text_state(dc, font, color) else {
            return Some(false);
        };
        let Some((size, before)) = size else {
            return Some(true);
        };
        let layout = match self.objects.get(&layout) {
            Some(Object::Layout(layout)) => *layout,
            _ => TextLayout::default(),
        };
        let state = &mut dc.state;
        // Left, centre and right of `SetTextAlign`.
        state.text_align = [0, 6, 2][layout.along.min(2) as usize];
        let line_height = state.font.line_height_em() * size;
        let room = size * SIDE_ROOM_EM;
        let left = match layout.along {
            1 => x + width / 2.0,
            2 => x + width - room,
            _ => x + room,
        };
        let most = if width > 0.0 && !layout.is_one_line {
            (width - 2.0 * room) / size
        } else {
            f64::INFINITY
        };
        let lines: Vec<Vec<char>> = units
            .split(|unit| *unit == u16::from(b'\n'))
            .flat_map(|line| state.font.wrap(&TextRecord::from_utf16(line, None).0, most))
            .collect();
        let spare = height - line_height * lines.len() as f64;
        let mut top = y + spare * f64::from(layout.down.min(2)) / 2.0;
        for text in lines {
            text::paint(
                dc,
                TextRecord {
                    reference: (left * FINE, top * FINE),
                    options: 0,
                    rectangle: [0.0; 4],
                    text,
                    steps: None,
                },
            );
            top += line_height;
        }
        dc.state = before;
        Some(true)
    }

    /// A `DrawDriverString` record: characters, each on its own point of the
    /// baseline or only the first of them. Glyph numbers mean nothing without
    /// the font they were taken from.
    fn glyphs(
        &self,
        dc: &mut DeviceContext,
        font: u8,
        color: Result<Argb, u8>,
        data: &[u8],
    ) -> Option<bool> {
        const IS_TEXT: u32 = 1;
        const IS_VERTICAL: u32 = 2;
        const HAS_FIRST_ONLY: u32 = 4;
        const TA_BASELINE: u32 = 24;
        let options = read_u32(data, 4)?;
        let has_matrix = read_u32(data, 8)? != 0;
        let count = read_u32(data, 12)? as usize;
        let bytes = data.get(16..16usize.checked_add(count.checked_mul(2)?)?)?;
        let positions_at = 16 + bytes.len();
        let positions = points(data, positions_at, count, false)?;
        if options & IS_TEXT == 0 || options & IS_VERTICAL != 0 {
            dc.losses.has_glyph_numbers |= count > 0;
            return Some(false);
        }
        let Some(size) = self.text_state(dc, font, color) else {
            return Some(false);
        };
        let Some((size, before)) = size else {
            return Some(true);
        };
        if has_matrix {
            let own = transform(data, positions_at + count * 8)?;
            let scale = |scale: f64| [scale, 0.0, 0.0, scale, 0.0, 0.0];
            let fine = compose(compose(scale(1.0 / FINE), own), scale(FINE));
            dc.state.world = compose(fine, dc.state.world);
        }
        dc.state.text_align = TA_BASELINE;
        let units: Vec<u16> = (bytes.as_chunks::<2>().0.iter())
            .map(|unit| u16::from_le_bytes(*unit))
            .collect();
        // Characters that follow each other on one baseline are one text, so
        // that its words stay whole.
        let follows = |at: usize| {
            let (last, next) = (positions[at - 1], positions[at]);
            options & HAS_FIRST_ONLY != 0
                || (last.1 == next.1 && (0.0..3.0 * size).contains(&(next.0 - last.0)))
        };
        let mut start = 0;
        dc.losses.is_cut_short |= units.len() > text::MAX_CHARS;
        while start < units.len().min(text::MAX_CHARS) {
            let end = (start + 1..units.len())
                .find(|&at| !follows(at))
                .unwrap_or(units.len());
            let steps = (options & HAS_FIRST_ONLY == 0 && end - start > 1).then(|| {
                let mut steps: Vec<f64> = positions[start..end]
                    .windows(2)
                    .map(|pair| (pair[1].0 - pair[0].0) * FINE)
                    .collect();
                // Only the background and the current position look at it.
                steps.push(0.0);
                steps
            });
            let (text, steps) = TextRecord::from_utf16(&units[start..end], steps);
            text::paint(
                dc,
                TextRecord {
                    reference: (positions[start].0 * FINE, positions[start].1 * FINE),
                    options: 0,
                    rectangle: [0.0; 4],
                    text,
                    steps,
                },
            );
            start = end;
        }
        dc.state = before;
        Some(true)
    }

    /// Set up `dc` to write in a font and colour, [`FINE`] units to one of
    /// the world's. Returns the size in world units and the state before;
    /// `Some(None)` for a size that does not show, `None` for no font.
    fn text_state(
        &self,
        dc: &mut DeviceContext,
        font: u8,
        color: Result<Argb, u8>,
    ) -> Option<Option<(f64, State)>> {
        const UNIT_WORLD: u32 = 0;
        let Some(Object::Font(font)) = self.objects.get(&font) else {
            return None;
        };
        let color = match color {
            Ok(color) => color,
            Err(id) => match self.objects.get(&id) {
                Some(Object::Brush(Brush::Solid(color))) => *color,
                _ => Argb(0xFF00_0000),
            },
        };
        let size = if font.unit == UNIT_WORLD {
            font.size
        } else {
            font.size * self.unit_pixels(font.unit) / self.page_scale
        };
        if !(size.is_finite() && (1e-3..1e6).contains(&size)) {
            return Some(None);
        }
        let before = dc.state.clone();
        let state = &mut dc.state;
        state.world = compose(
            [1.0 / FINE, 0.0, 0.0, 1.0 / FINE, 0.0, 0.0],
            self.matrix_of(state),
        );
        state.opaque_background = false;
        state.text_color = dc::Rgb((color.0 >> 16) as u8, (color.0 >> 8) as u8, color.0 as u8);
        state.font = text::Font {
            height: -((size * FINE).round() as i32),
            weight: if font.style & 1 != 0 { 700 } else { 400 },
            italic: font.style & 2 != 0,
            underline: font.style & 4 != 0,
            strikeout: font.style & 8 != 0,
            charset: 1,
            face: font.family.clone(),
            ..text::Font::default()
        };
        Some(Some((size, before)))
    }

    // ── Objects ─────────────────────────────────────────────────────────

    fn object(&mut self, dc: &mut DeviceContext, flags: u16, data: &[u8]) -> Option<bool> {
        const CONTINUES: u16 = 0x8000;
        let place = flags & !CONTINUES;
        if flags & CONTINUES != 0 {
            let total = read_u32(data, 0)? as usize;
            let (_, bytes) = match &mut self.partial {
                Some(partial) if partial.0 == place => partial,
                partial => partial.insert((place, Vec::new())),
            };
            if bytes.len() + data.len() <= MAX_OBJECT {
                bytes.extend(&data[4..]);
            } else {
                dc.losses.is_cut_short = true;
            }
            if bytes.len() < total {
                return None;
            }
            let (_, bytes) = self.partial.take()?;
            self.insert(place, &bytes);
        } else if let Some((_, mut bytes)) = self.partial.take_if(|partial| partial.0 == place) {
            bytes.extend(data);
            self.insert(place, &bytes);
        } else {
            self.partial = None;
            self.insert(place, data);
        }
        None
    }

    fn insert(&mut self, place: u16, data: &[u8]) {
        let object = match place >> 8 & 0x7F {
            1 => read_brush(data).map(Object::Brush),
            2 => read_pen(data).map(Object::Pen),
            3 => read_path(data).map(Object::Path),
            4 => {
                let mut offset = 8;
                read_region(data, &mut offset, 0).map(Object::Region)
            }
            5 => {
                self.decoded = None;
                Some(Object::Image(Picture {
                    data: data.to_vec(),
                    drawn: HashMap::new(),
                }))
            }
            6 => read_font(data).map(Object::Font),
            7 => read_layout(data).map(Object::Layout),
            _ => None,
        };
        // One that cannot be read must not leave the last one in its place.
        match object {
            Some(object) => self.objects.insert(place as u8, object),
            None => self.objects.remove(&(place as u8)),
        };
    }
}

// ── Painting ────────────────────────────────────────────────────────────

/// Fill a figure in device units. `matrix` takes the brush's own space there.
fn fill(
    dc: &mut DeviceContext,
    path: &Path,
    winding: bool,
    brush: &Brush,
    matrix: &Matrix,
) -> bool {
    let Some(bounds) = path.bounds() else {
        return true;
    };
    let rule = if winding {
        ""
    } else {
        " fill-rule=\"evenodd\""
    };
    let data = path.data();
    match brush {
        Brush::Other => return false,
        Brush::Solid(color) => {
            if color.0 >> 24 != 0 {
                let paint = color.attributes("fill");
                dc.emit(bounds, &format!("<path d=\"{data}\" {paint}{rule}/>"));
            }
        }
        Brush::Hatch {
            preset,
            lines,
            between,
        } => {
            // A pixel of the pattern is a point of the picture's own size.
            let pixel = dc.hatch_pixel;
            let image = image::RgbaImage::from_fn(8, 8, |x, y| {
                let share =
                    crate::render::typst_gen::pattern_coverage(*preset, x as usize, y as usize);
                let Argb(color) = between.mix(*lines, f64::from(share) / 255.0);
                let [alpha, red, green, blue] = color.to_be_bytes();
                image::Rgba([red, green, blue, alpha])
            });
            let Some(paint) = dc.pattern_paint(std::rc::Rc::new(image), pixel) else {
                return false;
            };
            dc.emit(
                bounds,
                &format!("<path d=\"{data}\" fill=\"{paint}\"{rule}/>"),
            );
        }
        Brush::Linear {
            rect: [x, y, width, _],
            transform,
            wrap,
            stops,
        } => {
            let to_device = compose(*transform, *matrix);
            let Some(ends) = device_gradient((*x, *y), (x + width, *y), &to_device) else {
                return fill_plainly(dc, path, winding, stops, matrix);
            };
            let spread = spread_method(*wrap, bounds, &to_device, *x, *width);
            let shared = dc.define_stops(stop_list(stops, false), stops.len());
            dc.emit_with_id(bounds, |id| {
                format!(
                    "<linearGradient id=\"mp{id}\" {}{spread} href=\"#ms{shared}\"/>\
                     <path d=\"{data}\" fill=\"url(#mp{id})\"{rule}/>",
                    ends_attributes(ends),
                )
            });
        }
        Brush::Path {
            center,
            boundary,
            transform,
            stops,
        } => {
            let to_device = compose(*transform, *matrix);
            dc.count_points(boundary.points.len());
            if !fill_from_center(dc, path, rule, *center, boundary, &to_device, stops) {
                return fill_plainly(dc, path, winding, stops, matrix);
            }
        }
    }
    true
}

/// Fill a figure in one of a gradient's colours, for a gradient too small or
/// too large to be told.
fn fill_plainly(
    dc: &mut DeviceContext,
    path: &Path,
    winding: bool,
    stops: &[(f64, Argb)],
    matrix: &Matrix,
) -> bool {
    let color = stops.last().map_or(Argb(0), |(_, color)| *color);
    fill(dc, path, winding, &Brush::Solid(color), matrix)
}

fn ends_attributes([from, to]: [Point; 2]) -> String {
    format!(
        "gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"",
        from.0, from.1, to.0, to.1
    )
}

/// How the colours go on past the gradient's box: only said where the figure
/// reaches clearly beyond it, as a rounding error would show a sliver of the
/// other end's colour.
fn spread_method(
    wrap: u32,
    bounds: [f64; 4],
    to_device: &Matrix,
    x: f64,
    width: f64,
) -> &'static str {
    const CLAMP: u32 = 4;
    let [a, b, c, d, e, f] = *to_device;
    let determinant = a * d - b * c;
    if wrap >= CLAMP || determinant == 0.0 || width == 0.0 {
        return "";
    }
    let [left, top, right, bottom] = bounds;
    let is_inside = [(left, top), (right, top), (right, bottom), (left, bottom)]
        .iter()
        .all(|&(at_x, at_y)| {
            let own = (d * (at_x - e) - c * (at_y - f)) / determinant;
            (-0.02..=1.02).contains(&((own - x) / width))
        });
    match wrap {
        _ if is_inside => "",
        0 | 2 => " spreadMethod=\"repeat\"",
        _ => " spreadMethod=\"reflect\"",
    }
}

fn matrix_attribute(matrix: &Matrix) -> String {
    let [a, b, c, d, e, f] = matrix;
    format!("matrix({a} {b} {c} {d} {e} {f})")
}

/// `<stop>` elements; `from_center` for stops counted from the boundary in.
fn stop_list(stops: &[(f64, Argb)], from_center: bool) -> String {
    let stop = |offset: f64, color: Argb| {
        format!(
            "<stop offset=\"{}\" {}/>",
            number(offset),
            color.attributes("stop-color")
        )
    };
    if from_center {
        (stops.iter().rev())
            .map(|&(offset, color)| stop(1.0 - offset, color))
            .collect()
    } else {
        (stops.iter())
            .map(|&(offset, color)| stop(offset, color))
            .collect()
    }
}

/// A path gradient: a round one as one shading over the boundary's box, one
/// with straight sides as a shading per side, each running to its side. False
/// where it cannot be told.
fn fill_from_center(
    dc: &mut DeviceContext,
    path: &Path,
    rule: &str,
    center: Point,
    boundary: &Outline,
    to_device: &Matrix,
    stops: &[(f64, Argb)],
) -> bool {
    let (Some(bounds), Some([left, top, right, bottom])) =
        (path.bounds(), boundary.path(&IDENTITY).bounds())
    else {
        return false;
    };
    let radii = ((right - left) / 2.0, (bottom - top) / 2.0);
    let middle = ((left + right) / 2.0, (top + bottom) / 2.0);
    let round = compose([radii.0, 0.0, 0.0, radii.1, middle.0, middle.1], *to_device);
    if !dc::is_plain_transform(&round) {
        return false;
    }
    let focus = (
        ((center.0 - middle.0) / radii.0).clamp(-0.99, 0.99),
        ((center.1 - middle.1) / radii.1).clamp(-0.99, 0.99),
    );
    let list = stop_list(stops, true);
    let shared = dc.define_stops(list.clone(), stops.len());
    let data = path.data();
    dc.emit_with_id(bounds, |id| {
        format!(
            "<radialGradient id=\"mp{id}\" gradientUnits=\"userSpaceOnUse\" cx=\"0\" cy=\"0\" \
             r=\"1\" fx=\"{}\" fy=\"{}\" gradientTransform=\"{}\" href=\"#ms{shared}\"/>\
             <path d=\"{data}\" fill=\"url(#mp{id})\"{rule}/>",
            number(focus.0),
            number(focus.1),
            matrix_attribute(&round),
        )
    });
    let is_see_through = stops.iter().any(|(_, color)| color.0 >> 24 != 255);
    let corners = &boundary.points;
    if boundary.has_curves() || is_see_through || !(3..=MAX_SIDES).contains(&corners.len()) {
        return true;
    }
    let clip = dc.define_clip(path, rule.contains("evenodd"));
    for (index, &from) in corners.iter().enumerate() {
        let to = corners[(index + 1) % corners.len()];
        let side = (to.0 - from.0, to.1 - from.1);
        let length = side.0 * side.0 + side.1 * side.1;
        if length == 0.0 {
            continue;
        }
        // The foot of the perpendicular from the centre to the side.
        let along = ((center.0 - from.0) * side.0 + (center.1 - from.1) * side.1) / length;
        let foot = (from.0 + side.0 * along, from.1 + side.1 * along);
        let Some(ends) = device_gradient(center, foot, to_device) else {
            continue;
        };
        dc.define_stops(list.clone(), stops.len());
        let mut triangle = Path::default();
        triangle.polygon(&[from, to, center], to_device);
        dc.emit_with_id(bounds, |id| {
            format!(
                "<linearGradient id=\"mp{id}\" {} href=\"#ms{shared}\"/>\
                 <g clip-path=\"url(#mf{clip})\"><path d=\"{}\" fill=\"url(#mp{id})\"/></g>",
                ends_attributes(ends),
                triangle.data(),
            )
        });
    }
    true
}

/// Combine `region` into the clip as the record's flags say.
fn clip(dc: &mut DeviceContext, region: Region, flags: u16, matrix: &Matrix) {
    match flags >> 8 & 0xF {
        0 => {
            dc.clear_clip();
            intersect(dc, &region, matrix);
        }
        1 => intersect(dc, &region, matrix),
        4 => exclude(dc, &region, matrix),
        // A union or complement: rather too much than too little.
        _ => dc.clear_clip(),
    }
}

fn intersect(dc: &mut DeviceContext, region: &Region, matrix: &Matrix) {
    const AND: u32 = 1;
    const OR: u32 = 2;
    const EXCLUDE: u32 = 4;
    match region {
        Region::Pair(AND, first, second) => {
            intersect(dc, first, matrix);
            intersect(dc, second, matrix);
        }
        Region::Pair(OR, ..) => {
            let mut path = Path::default();
            if add_union(&mut path, region, matrix) {
                dc.clip_to(&path, false);
            }
        }
        Region::Pair(EXCLUDE, first, second) => {
            intersect(dc, first, matrix);
            exclude(dc, second, matrix);
        }
        Region::Pair(..) | Region::Everything => {}
        Region::Nothing => dc.clip_to(&Path::rectangle((0.0, 0.0), (0.0, 0.0), &IDENTITY), false),
        Region::Rect([left, top, right, bottom]) => {
            dc.clip_to(
                &Path::rectangle((*left, *top), (*right, *bottom), matrix),
                false,
            );
        }
        Region::Path(outline) => dc.clip_to(&outline.path(matrix), !outline.winding),
    }
}

/// Gather a union's parts; false when it holds more than figures.
fn add_union(path: &mut Path, region: &Region, matrix: &Matrix) -> bool {
    match region {
        Region::Nothing => true,
        Region::Rect([left, top, right, bottom]) => {
            path.append(&Path::rectangle((*left, *top), (*right, *bottom), matrix));
            true
        }
        Region::Path(outline) => {
            path.append(&outline.path(matrix));
            true
        }
        Region::Pair(2, first, second) => {
            add_union(path, first, matrix) && add_union(path, second, matrix)
        }
        _ => false,
    }
}

fn exclude(dc: &mut DeviceContext, region: &Region, matrix: &Matrix) {
    let mut hole = Path::default();
    if add_union(&mut hole, region, matrix) {
        let mut path = Path::rectangle((-1e6, -1e6), (1e6, 1e6), &IDENTITY);
        path.append(&hole);
        dc.clip_to(&path, true);
    }
}

// ── Reading ─────────────────────────────────────────────────────────────

/// `[x, y, width, height]` in floats, or in 16-bit whole numbers.
fn rect(data: &[u8], offset: usize, small: bool) -> Option<[f64; 4]> {
    let value = |index: usize| {
        if small {
            read_i16(data, offset.checked_add(index * 2)?).map(f64::from)
        } else {
            read_f32(data, offset.checked_add(index * 4)?)
        }
    };
    Some([value(0)?, value(1)?, value(2)?, value(3)?])
}

fn points(data: &[u8], offset: usize, count: usize, small: bool) -> Option<Vec<Point>> {
    let size = if small { 4 } else { 8 };
    let bytes = data.get(offset..offset.checked_add(count.checked_mul(size)?)?)?;
    (0..count)
        .map(|index| {
            let at = index * size;
            Some(if small {
                (
                    f64::from(read_i16(bytes, at)?),
                    f64::from(read_i16(bytes, at + 2)?),
                )
            } else {
                (read_f32(bytes, at)?, read_f32(bytes, at + 4)?)
            })
        })
        .collect()
}

fn transform(data: &[u8], offset: usize) -> Option<Matrix> {
    let mut matrix = IDENTITY;
    for (index, value) in matrix.iter_mut().enumerate() {
        *value = read_f32(data, offset.checked_add(index * 4)?)?;
    }
    Some(matrix)
}

fn read_path(data: &[u8]) -> Option<Outline> {
    const RUN_LENGTHS: u32 = 0x1000;
    const RELATIVE: u32 = 0x800;
    const COMPRESSED: u32 = 0x4000;
    const WINDING: u32 = 0x2000;
    let count = read_u32(data, 4)? as usize;
    let flags = read_u32(data, 8)?;
    if flags & (RUN_LENGTHS | RELATIVE) != 0 {
        return None;
    }
    let small = flags & COMPRESSED != 0;
    let points = points(data, 12, count, small)?;
    let kinds_at = 12 + count * if small { 4 } else { 8 };
    Some(Outline {
        points,
        kinds: data.get(kinds_at..kinds_at.checked_add(count)?)?.to_vec(),
        winding: flags & WINDING != 0,
    })
}

fn read_region(data: &[u8], offset: &mut usize, depth: usize) -> Option<Region> {
    let kind = read_u32(data, *offset)?;
    *offset += 4;
    Some(match kind {
        1..=5 if depth < MAX_REGION_DEPTH => Region::Pair(
            kind,
            Box::new(read_region(data, offset, depth + 1)?),
            Box::new(read_region(data, offset, depth + 1)?),
        ),
        0x1000_0000 => {
            let [x, y, width, height] = rect(data, *offset, false)?;
            *offset += 16;
            Region::Rect([x, y, x + width, y + height])
        }
        0x1000_0001 => {
            let size = read_u32(data, *offset)? as usize;
            let start = *offset + 4;
            let end = start.checked_add(size)?;
            *offset = end;
            Region::Path(read_path(data.get(start..end)?)?)
        }
        0x1000_0002 => Region::Nothing,
        0x1000_0003 => Region::Everything,
        _ => return None,
    })
}

fn read_brush(data: &[u8]) -> Option<Brush> {
    let color = |offset: usize| read_u32(data, offset).map(Argb);
    Some(match read_u32(data, 4)? {
        0 => Brush::Solid(color(8)?),
        1 => Brush::Hatch {
            preset: hatch(read_u32(data, 8)?),
            lines: color(12)?,
            between: color(16)?,
        },
        3 => {
            const IS_PATH: u32 = 1;
            let flags = read_u32(data, 8)?;
            let center_color = color(16)?;
            let center = (read_f32(data, 20)?, read_f32(data, 24)?);
            let count = read_u32(data, 28)? as usize;
            // Sides of many colours are given the first.
            let edge = if count > 0 { color(32)? } else { center_color };
            let mut offset = 32usize.checked_add(count.checked_mul(4)?)?;
            let size = read_u32(data, offset)? as usize;
            offset += 4;
            let boundary = if flags & IS_PATH != 0 {
                let end = offset.checked_add(size)?;
                let path = read_path(data.get(offset..end)?)?;
                offset = end;
                path
            } else {
                let points = points(data, offset, size, false)?;
                offset += size * 8;
                Outline {
                    kinds: (0..size).map(|index| u8::from(index > 0)).collect(),
                    points,
                    winding: false,
                }
            };
            let (transform, stops) = read_blend(data, offset, flags, edge, center_color)?;
            Brush::Path {
                center,
                boundary,
                transform,
                stops,
            }
        }
        4 => {
            let flags = read_u32(data, 8)?;
            let (transform, stops) = read_blend(data, 48, flags, color(32)?, color(36)?)?;
            Brush::Linear {
                rect: rect(data, 16, false)?,
                transform,
                wrap: read_u32(data, 12)?,
                stops,
            }
        }
        _ => Brush::Other,
    })
}

/// A gradient's optional parts: its transform, then its colours or how it
/// goes from `start` to `end`.
fn read_blend(
    data: &[u8],
    mut offset: usize,
    flags: u32,
    start: Argb,
    end: Argb,
) -> Option<(Matrix, Stops)> {
    const HAS_TRANSFORM: u32 = 2;
    const HAS_COLORS: u32 = 4;
    const HAS_FACTORS: u32 = 8;
    const IS_GAMMA_CORRECTED: u32 = 0x80;
    let mix = |share: f64| {
        if flags & IS_GAMMA_CORRECTED != 0 {
            start.mix_light(end, share)
        } else {
            start.mix(end, share)
        }
    };
    let mut matrix = IDENTITY;
    if flags & HAS_TRANSFORM != 0 {
        matrix = transform(data, offset)?;
        offset += 24;
    }
    const STEPS: u32 = 16;
    let mut stops: Stops = if flags & IS_GAMMA_CORRECTED != 0 {
        (0..=STEPS)
            .map(|step| f64::from(step) / f64::from(STEPS))
            .map(|share| (share, mix(share)))
            .collect()
    } else {
        vec![(0.0, start), (1.0, end)]
    };
    if flags & (HAS_COLORS | HAS_FACTORS) != 0 {
        let count = read_u32(data, offset)? as usize;
        if (1..=MAX_STOPS).contains(&count) {
            stops = (0..count)
                .map(|index| {
                    let position = read_f32(data, offset + 4 + index * 4)?.clamp(0.0, 1.0);
                    let value = offset + 4 + (count + index) * 4;
                    Some((
                        position,
                        if flags & HAS_COLORS != 0 {
                            Argb(read_u32(data, value)?)
                        } else {
                            mix(read_f32(data, value)?.clamp(0.0, 1.0))
                        },
                    ))
                })
                .collect::<Option<_>>()?;
        }
    }
    Some((matrix, stops))
}

fn read_pen(data: &[u8]) -> Option<Pen> {
    let flags = read_u32(data, 8)?;
    let mut offset = 20usize;
    // Each field is there only when its flag is set.
    let mut field = |flag: u32| -> Option<u32> {
        if flags & flag == 0 {
            return None;
        }
        offset += 4;
        read_u32(data, offset - 4)
    };
    const HAS_TRANSFORM: u32 = 1;
    let mut pen_transform = false;
    if flags & HAS_TRANSFORM != 0 {
        pen_transform = true;
        for _ in 0..6 {
            field(HAS_TRANSFORM);
        }
    }
    let start_cap = field(0x2).unwrap_or(0);
    let end_cap = field(0x4).unwrap_or(0);
    let join = field(0x8).unwrap_or(0);
    let miter_limit = field(0x10).map_or(10.0, |bits| f64::from(f32::from_bits(bits)));
    let style = field(0x20).unwrap_or(0);
    let dash_cap = field(0x40).unwrap_or(0);
    let dash_offset = field(0x80).map_or(0.0, |bits| f64::from(f32::from_bits(bits)));
    let mut dashes: Vec<f64> = match style {
        1 => vec![3.0, 1.0],
        2 => vec![1.0, 1.0],
        3 => vec![3.0, 1.0, 1.0, 1.0],
        4 => vec![3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        _ => Vec::new(),
    };
    if flags & 0x100 != 0 {
        let count = read_u32(data, offset)? as usize;
        if count > MAX_STOPS {
            return None;
        }
        dashes = (0..count)
            .map(|index| read_f32(data, offset + 4 + index * 4))
            .collect::<Option<_>>()?;
        offset += 4 + count * 4;
    }
    if !dashes.iter().all(|dash| dash.is_finite() && *dash >= 0.0) {
        dashes.clear();
    }
    let mut is_special = pen_transform;
    if flags & 0x200 != 0 {
        is_special |= read_u32(data, offset)? != 0;
        offset += 4;
    }
    for flag in [0x400, 0x800, 0x1000] {
        if flags & flag != 0 {
            is_special = true;
            let size = read_u32(data, offset)? as usize;
            // A compound line counts numbers, a custom cap bytes.
            let bytes = if flag == 0x400 { 4 } else { 1 };
            offset = offset
                .checked_add(4)?
                .checked_add(size.checked_mul(bytes)?)?;
        }
    }
    // Triangles and the anchors at a line's ends.
    is_special |= start_cap > 2 || end_cap > 2;
    let cap = if dashes.is_empty() {
        start_cap
    } else {
        dash_cap
    };
    Some(Pen {
        width: read_f32(data, 16)?,
        unit: read_u32(data, 12)?,
        dashes,
        dash_offset: Some(dash_offset)
            .filter(|offset| offset.is_finite())
            .unwrap_or(0.0),
        cap: match cap {
            1 => "square",
            2 => "round",
            _ => "butt",
        },
        join: match join {
            1 => "bevel",
            2 => "round",
            _ => "miter",
        },
        miter_limit: Some(miter_limit)
            .filter(|limit| limit.is_finite())
            .map_or(10.0, |limit| limit.max(1.0)),
        brush: read_brush(data.get(offset..)?)?,
        is_special,
    })
}

/// Whether a bitmap object holds a picture file; `None` for a metafile.
fn is_compressed(data: &[u8]) -> Option<bool> {
    const BITMAP: u32 = 1;
    const COMPRESSED: u32 = 1;
    (read_u32(data, 4)? == BITMAP).then_some(read_u32(data, 24)? == COMPRESSED)
}

/// Its size in pixels, as the picture itself states it.
fn picture_size(data: &[u8]) -> Option<(u32, u32)> {
    let (width, height) = if is_compressed(data)? {
        image::ImageReader::new(std::io::Cursor::new(data.get(28..)?))
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()?
    } else {
        (read_u32(data, 8)?, read_u32(data, 12)?)
    };
    (width > 0 && height > 0).then_some((width, height))
}

/// A bitmap object, compressed or not; not one that is a metafile itself.
fn read_image(dc: &mut DeviceContext, data: &[u8]) -> Option<image::RgbaImage> {
    if is_compressed(data)? {
        return dc::decode_picture(dc, data.get(28..)?);
    }
    let (width, height) = (read_u32(data, 8)?, read_u32(data, 12)?);
    let stride = read_u32(data, 16)? as usize;
    let bits = data.get(28..)?;
    let (bytes, has_alpha, is_premultiplied) = match read_u32(data, 20)? {
        0x0026_200A => (4usize, true, false),
        0x000E_200B => (4, true, true),
        0x0002_2009 => (4, false, false),
        0x0002_1808 => (3, false, false),
        _ => return None,
    };
    let row = (width as usize).checked_mul(bytes)?;
    if width == 0 || height == 0 || stride < row {
        return None;
    }
    let needed = stride.checked_mul(height as usize - 1)?.checked_add(row)?;
    if bits.len() < needed || !dc.may_decode(width, height) {
        return None;
    }
    Some(image::RgbaImage::from_fn(width, height, |x, y| {
        let at = y as usize * stride + x as usize * bytes;
        let alpha = if has_alpha { bits[at + 3] } else { 255 };
        let own = |value: u8| {
            if is_premultiplied && alpha != 0 {
                (u16::from(value) * 255 / u16::from(alpha)).min(255) as u8
            } else {
                value
            }
        };
        image::Rgba([own(bits[at + 2]), own(bits[at + 1]), own(bits[at]), alpha])
    }))
}

/// The preset of a `HatchStyle`.
fn hatch(style: u32) -> PatternPreset {
    use PatternPreset::*;
    const STYLES: [PatternPreset; 53] = [
        Horizontal,
        Vertical,
        DownwardDiagonal,
        UpwardDiagonal,
        LargeGrid,
        DiagonalCross,
        Percent5,
        Percent10,
        Percent20,
        Percent25,
        Percent30,
        Percent40,
        Percent50,
        Percent60,
        Percent70,
        Percent75,
        Percent80,
        Percent90,
        LightDownwardDiagonal,
        LightUpwardDiagonal,
        DarkDownwardDiagonal,
        DarkUpwardDiagonal,
        WideDownwardDiagonal,
        WideUpwardDiagonal,
        LightVertical,
        LightHorizontal,
        NarrowVertical,
        NarrowHorizontal,
        DarkVertical,
        DarkHorizontal,
        DashedDownwardDiagonal,
        DashedUpwardDiagonal,
        DashedHorizontal,
        DashedVertical,
        SmallConfetti,
        LargeConfetti,
        ZigZag,
        Wave,
        DiagonalBrick,
        HorizontalBrick,
        Weave,
        Plaid,
        Divot,
        DotGrid,
        DottedDiamond,
        Shingle,
        Trellis,
        Sphere,
        SmallGrid,
        SmallCheck,
        LargeCheck,
        OpenDiamond,
        SolidDiamond,
    ];
    STYLES.get(style as usize).copied().unwrap_or(Horizontal)
}

fn read_font(data: &[u8]) -> Option<TextFont> {
    const MOST_LETTERS: usize = 64;
    let length = read_u32(data, 20)? as usize;
    let family: Vec<u16> = (0..length.min(MOST_LETTERS))
        .map_while(|index| read_u16(data, 24 + index * 2))
        .take_while(|&unit| unit != 0)
        .collect();
    Some(TextFont {
        size: read_f32(data, 4)?,
        unit: read_u32(data, 8)?,
        style: read_u32(data, 12)?,
        family: String::from_utf16_lossy(&family),
    })
}

fn read_layout(data: &[u8]) -> Option<TextLayout> {
    const NO_WRAP: u32 = 0x1000;
    Some(TextLayout {
        along: read_u32(data, 12)?,
        down: read_u32(data, 16)?,
        is_one_line: read_u32(data, 4)? & NO_WRAP != 0,
    })
}
