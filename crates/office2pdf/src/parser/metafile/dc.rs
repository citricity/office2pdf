//! The device context a metafile's records paint on, written as SVG.
//!
//! Every coordinate goes to device units before it reaches the SVG, through
//! the world transform and page mapping in force when its record ran, so a
//! file may change either as often as it likes.

use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;

use super::shapes::Path;
use super::text::Font;
use crate::parser::emf::bitmap;

/// `[a b c d e f]`: `x' = a·x + c·y + e`, `y' = b·x + d·y + f`.
pub(super) type Matrix = [f64; 6];
pub(super) const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
pub(super) type Point = (f64, f64);

/// Output past this many bytes is dropped: a small file can repeat records
/// that each write far more than they take.
const MAX_OUTPUT: usize = 64 << 20;
const MAX_SAVED_STATES: usize = 4096;
/// Nested clip paths beyond this many are left out of the intersection.
const MAX_CLIP_PATHS: usize = 8;

pub(super) const MM_TEXT: u32 = 1;
pub(super) const MM_ISOTROPIC: u32 = 7;
pub(super) const MM_ANISOTROPIC: u32 = 8;

const ROP_SRCCOPY: u32 = 0x00CC_0020;
const ROP_SRCPAINT: u32 = 0x00EE_0086;
const ROP_SRCAND: u32 = 0x0088_00C6;
const ROP_SRCINVERT: u32 = 0x0066_0046;
const ROP_NOTSRCCOPY: u32 = 0x0033_0008;
const ROP_PATINVERT: u32 = 0x005A_0049;
/// The page where the brush is white, black elsewhere.
const ROP_DPA: u32 = 0x00A0_00C9;
const ROP_PATCOPY: u32 = 0x00F0_0021;
const ROP_BLACKNESS: u32 = 0x0000_0042;
const ROP_WHITENESS: u32 = 0x00FF_0062;

const R2_BLACK: u32 = 1;
const R2_MASKPEN: u32 = 9;
const R2_NOP: u32 = 11;
const R2_WHITE: u32 = 16;

/// The transform that applies `first`, then `then`.
pub(super) fn compose(first: Matrix, then: Matrix) -> Matrix {
    let [a1, b1, c1, d1, e1, f1] = first;
    let [a2, b2, c2, d2, e2, f2] = then;
    [
        a1 * a2 + b1 * c2,
        a1 * b2 + b1 * d2,
        c1 * a2 + d1 * c2,
        c1 * b2 + d1 * d2,
        e1 * a2 + f1 * c2 + e2,
        e1 * b2 + f1 * d2 + f2,
    ]
}

pub(super) fn apply(matrix: &Matrix, (x, y): Point) -> Point {
    let [a, b, c, d, e, f] = *matrix;
    (a * x + c * y + e, b * x + d * y + f)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Rgb(pub(super) u8, pub(super) u8, pub(super) u8);

impl Rgb {
    pub(super) const BLACK: Self = Self(0, 0, 0);
    pub(super) const WHITE: Self = Self(255, 255, 255);

    pub(super) fn from_colorref(value: u32) -> Self {
        Self(value as u8, (value >> 8) as u8, (value >> 16) as u8)
    }

    pub(super) fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PenStyle {
    Solid,
    Dash,
    Dot,
    DashDot,
    DashDotDot,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Pen {
    pub(super) color: Rgb,
    /// Logical units.
    pub(super) width: f64,
    pub(super) dash: PenStyle,
    pub(super) cap: &'static str,
    pub(super) join: &'static str,
}

impl Pen {
    /// The pen a `PS_*` style word describes; `None` for `PS_NULL`.
    pub(super) fn new(style: u32, width: f64, color: Rgb) -> Option<Self> {
        let dash = match style & 0xF {
            1 => PenStyle::Dash,
            2 => PenStyle::Dot,
            3 => PenStyle::DashDot,
            4 => PenStyle::DashDotDot,
            5 => return None,
            _ => PenStyle::Solid,
        };
        Some(Self {
            color,
            width: width.abs(),
            dash,
            cap: match style & 0xF00 {
                0x100 => "square",
                0x200 => "butt",
                _ => "round",
            },
            join: match style & 0xF000 {
                0x1000 => "bevel",
                0x2000 => "miter",
                _ => "round",
            },
        })
    }
}

/// The most pixels a brush's pattern may have to be repeated as a picture.
const MAX_TILE_PIXELS: u32 = 1 << 16;

/// The pattern of a brush, repeated from the picture's corner at one screen
/// pixel per pixel.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Tile {
    Picture(Rc<image::RgbaImage>),
    /// A WMF's monochrome bitmap, black where the text colour of the moment
    /// goes and white where the background's does.
    Monochrome(Rc<image::RgbaImage>),
    /// One of the `HS_*` hatches: its lines' colour is the brush's, and the
    /// background shows between them where it is opaque.
    Hatch(u32),
}

/// What a pattern's look depends on: its bitmap or hatch, the colours of its
/// lines, the text and the background, and whether that is opaque.
type TileKey = ((usize, u32), Rgb, Rgb, Rgb, bool);

/// More patterns than a drawing has; the rest are filled with one colour.
const MAX_TILES: usize = 4096;

impl Tile {
    fn key(&self, color: Rgb, state: &State) -> TileKey {
        let look: (usize, u32) = match self {
            Self::Picture(image) => (Rc::as_ptr(image) as usize, 0),
            Self::Monochrome(image) => (Rc::as_ptr(image) as usize, 1),
            Self::Hatch(hatch) => (0, *hatch),
        };
        (
            look,
            color,
            state.text_color,
            state.background,
            state.opaque_background,
        )
    }

    pub(super) fn monochrome(image: image::RgbaImage) -> Option<Self> {
        match Self::picture(image)? {
            Self::Picture(image) => Some(Self::Monochrome(image)),
            tile => Some(tile),
        }
    }

    pub(super) fn picture(image: image::RgbaImage) -> Option<Self> {
        let pixels: u32 = image.width().checked_mul(image.height())?;
        (1..=MAX_TILE_PIXELS)
            .contains(&pixels)
            .then(|| Self::Picture(Rc::new(image)))
    }

    /// The hatch of a `BS_HATCHED` brush.
    pub(super) fn hatch(style: u32, hatch: u32) -> Option<Self> {
        const BS_HATCHED: u32 = 2;
        (style == BS_HATCHED && hatch < 6).then_some(Self::Hatch(hatch))
    }

    /// The pattern as `state` paints it now, its lines in `color`.
    fn image(&self, color: Rgb, state: &State) -> Rc<image::RgbaImage> {
        let pixel = |color: Option<Rgb>| {
            image::Rgba(color.map_or([0; 4], |Rgb(red, green, blue)| [red, green, blue, 255]))
        };
        let hatch: u32 = match self {
            Self::Picture(image) => return image.clone(),
            Self::Monochrome(image) => {
                let mut colored: image::RgbaImage = image.as_ref().clone();
                for own in colored.pixels_mut() {
                    let is_dark: bool = own.0[0] < 128;
                    *own = pixel(Some(if is_dark {
                        state.text_color
                    } else {
                        state.background
                    }));
                }
                return Rc::new(colored);
            }
            Self::Hatch(hatch) => *hatch,
        };
        let between: Option<Rgb> = state.opaque_background.then_some(state.background);
        Rc::new(image::RgbaImage::from_fn(8, 8, |x, y| {
            let (across, down) = (y == 0, x == 0);
            let (falling, rising) = (x == y, x + y == 7);
            let is_line: bool = match hatch {
                0 => across,
                1 => down,
                2 => falling,
                3 => rising,
                4 => across || down,
                _ => falling || rising,
            };
            pixel(if is_line { Some(color) } else { between })
        }))
    }
}

/// The page mapping from logical to device units.
#[derive(Clone, Copy, Debug)]
pub(super) struct Mapping {
    pub(super) mode: u32,
    pub(super) window_origin: Point,
    pub(super) window_extent: Point,
    pub(super) viewport_origin: Point,
    pub(super) viewport_extent: Point,
}

/// What `SAVEDC` keeps.
#[derive(Clone)]
pub(super) struct State {
    pub(super) world: Matrix,
    pub(super) mapping: Mapping,
    /// The brush's colour; the average one of a pattern.
    pub(super) brush: Option<Rgb>,
    pub(super) tile: Option<Tile>,
    /// A WMF monochrome pattern in place of a plain brush: the part of it in
    /// the background's colour.
    pub(super) brush_pattern: Option<f64>,
    pub(super) pen: Option<Pen>,
    pub(super) font: Font,
    pub(super) text_align: u32,
    pub(super) text_color: Rgb,
    pub(super) background: Rgb,
    pub(super) opaque_background: bool,
    pub(super) even_odd: bool,
    pub(super) rop2: u32,
    pub(super) clockwise_arcs: bool,
    pub(super) position: Point,
    clip: Clip,
    meta_clip: Clip,
}

/// A clip region: a device rectangle and the clip paths it is cut by.
#[derive(Clone, Default, Debug)]
struct Clip {
    rect: Option<[f64; 4]>,
    paths: Vec<u32>,
}

impl Clip {
    fn add_rect(&mut self, rect: [f64; 4]) {
        self.rect = Some(match self.rect {
            None => rect,
            Some(old) => {
                let left = old[0].max(rect[0]);
                let top = old[1].max(rect[1]);
                [
                    left,
                    top,
                    old[2].min(rect[2]).max(left),
                    old[3].min(rect[3]).max(top),
                ]
            }
        });
    }

    fn add_path(&mut self, id: u32) {
        if self.paths.len() < MAX_CLIP_PATHS {
            self.paths.push(id);
        }
    }
}

/// The first of the blits that together paint a masked bitmap.
struct PendingBlit {
    corners: [Point; 4],
    rop: u32,
    image: image::RgbaImage,
}

/// A see-through fill under way, as GDI+ writes one for GDI: the page
/// inverted by the brush, part of its pixels kept by a mask in the figure's
/// shape, and the page inverted back.
struct SeeThrough {
    color: Rgb,
    corners: Path,
    shape: Option<(Path, bool, f64)>,
}

pub(super) struct DeviceContext {
    /// The device box the picture's frame shows, `[left, top, right, bottom]`.
    pub(super) frame: Option<[f64; 4]>,
    pub(super) pixels_per_mm: Point,
    /// The 96 dpi pixel PowerPoint plays the metafile at, in device units: no
    /// pen draws thinner.
    pub(super) screen_pixel: f64,
    /// The width a pen of no width draws at, in device units.
    pub(super) hairline: f64,
    /// A pixel of a hatch, in device units.
    pub(super) hatch_pixel: f64,
    /// Whether the records stand in for EMF+ ones, whose lines they fill as
    /// outlines already as wide as the line.
    pub(super) widened_lines: bool,
    /// Whether the records at hand only stand in for EMF+ ones already played:
    /// they set state, and paint nothing.
    pub(super) muted: bool,
    pub(super) state: State,
    saved: Vec<State>,
    /// The path bracket being built, then the last one that ended.
    open_path: Option<Path>,
    ended_path: Option<Path>,
    pending: Option<PendingBlit>,
    see_through: Option<SeeThrough>,
    svg: String,
    next_id: u32,
    /// The last pattern written, and its element.
    last_tile: Option<(Rc<image::RgbaImage>, u32)>,
    /// The paint of every brush used so far, so that none is drawn twice.
    tile_paints: HashMap<TileKey, (Tile, Option<String>)>,
    last_rect_clip: Option<([f64; 4], u32)>,
    bounds: Option<[f64; 4]>,
}

impl DeviceContext {
    pub(super) fn new() -> Self {
        Self {
            frame: None,
            // 96 dots per inch, until a header says otherwise.
            pixels_per_mm: (96.0 / 25.4, 96.0 / 25.4),
            screen_pixel: 1.0,
            hairline: 1.0,
            hatch_pixel: 4.0 / 3.0,
            widened_lines: false,
            muted: false,
            state: State {
                world: IDENTITY,
                mapping: Mapping {
                    mode: MM_TEXT,
                    window_origin: (0.0, 0.0),
                    window_extent: (1.0, 1.0),
                    viewport_origin: (0.0, 0.0),
                    viewport_extent: (1.0, 1.0),
                },
                brush: Some(Rgb::WHITE),
                tile: None,
                brush_pattern: None,
                pen: Pen::new(0, 0.0, Rgb::BLACK),
                font: Font::default(),
                text_align: 0,
                text_color: Rgb::BLACK,
                background: Rgb::WHITE,
                opaque_background: true,
                even_odd: true,
                rop2: 13,
                clockwise_arcs: false,
                position: (0.0, 0.0),
                clip: Clip::default(),
                meta_clip: Clip::default(),
            },
            saved: Vec::new(),
            open_path: None,
            ended_path: None,
            pending: None,
            see_through: None,
            svg: String::new(),
            next_id: 0,
            last_tile: None,
            tile_paints: HashMap::new(),
            last_rect_clip: None,
            bounds: None,
        }
    }

    /// Go on without painting, or paint again.
    pub(super) fn set_muted(&mut self, muted: bool) {
        self.flush_pending();
        self.muted = muted;
    }

    pub(super) fn has_painted(&self) -> bool {
        self.bounds.is_some()
    }

    /// The SVG document, or `None` when nothing was painted.
    pub(super) fn finish(mut self) -> Option<Vec<u8>> {
        self.flush_pending();
        let bounds = self.bounds?;
        let [left, top, right, bottom] = self.frame.unwrap_or(bounds);
        let (width, height) = (right - left, bottom - top);
        if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
            return None;
        }
        Some(
            format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\">\n{}</svg>\n",
                number(left),
                number(top),
                number(width),
                number(height),
                self.svg
            )
            .into_bytes(),
        )
    }

    /// The transform from logical to device units.
    pub(super) fn transform(&self) -> Matrix {
        let mapping = &self.state.mapping;
        let (window_cx, window_cy) = mapping.window_extent;
        let (viewport_cx, viewport_cy) = mapping.viewport_extent;
        let ratio = |to: f64, from: f64| if from == 0.0 { 1.0 } else { to / from };
        let (per_mm_x, per_mm_y) = self.pixels_per_mm;
        // The fixed modes point y up.
        let fixed = |mm: f64| (per_mm_x * mm, -per_mm_y * mm);
        let (scale_x, scale_y) = match mapping.mode {
            2 => fixed(0.1),
            3 => fixed(0.01),
            4 => fixed(0.254),
            5 => fixed(0.0254),
            6 => fixed(25.4 / 1440.0),
            MM_ISOTROPIC => {
                let x = ratio(viewport_cx, window_cx);
                let y = ratio(viewport_cy, window_cy);
                let size = x.abs().min(y.abs());
                (size.copysign(x), size.copysign(y))
            }
            MM_ANISOTROPIC => (ratio(viewport_cx, window_cx), ratio(viewport_cy, window_cy)),
            _ => (1.0, 1.0),
        };
        compose(
            self.state.world,
            [
                scale_x,
                0.0,
                0.0,
                scale_y,
                mapping.viewport_origin.0 - mapping.window_origin.0 * scale_x,
                mapping.viewport_origin.1 - mapping.window_origin.1 * scale_y,
            ],
        )
    }

    pub(super) fn save(&mut self) {
        if self.saved.len() < MAX_SAVED_STATES {
            self.saved.push(self.state.clone());
        }
    }

    /// `-n` goes back to the state saved `n` saves ago, `n` to the n-th.
    pub(super) fn restore(&mut self, index: i32) {
        let count = self.saved.len();
        let distance = index.unsigned_abs() as usize;
        let keep = if index < 0 {
            count.checked_sub(distance)
        } else {
            distance.checked_sub(1).filter(|&keep| keep < count)
        };
        if let Some(keep) = keep.filter(|&keep| keep < count) {
            self.flush_pending();
            self.state = self.saved.swap_remove(keep);
            self.saved.truncate(keep);
        }
    }

    // ── Paths ───────────────────────────────────────────────────────

    pub(super) fn begin_path(&mut self) {
        self.open_path = Some(Path::default());
        self.ended_path = None;
    }

    pub(super) fn end_path(&mut self) {
        self.ended_path = self.open_path.take();
    }

    pub(super) fn abort_path(&mut self) {
        self.open_path = None;
        self.ended_path = None;
    }

    pub(super) fn close_figure(&mut self) {
        if let Some(path) = self.open_path.as_mut() {
            path.close();
        }
    }

    pub(super) fn paint_ended_path(&mut self, fill: bool, stroke: bool) {
        if let Some(path) = self.ended_path.take() {
            self.paint(&path, fill, stroke);
        }
    }

    pub(super) fn move_to(&mut self, point: Point) {
        self.state.position = point;
        let device = apply(&self.transform(), point);
        if let Some(path) = self.open_path.as_mut() {
            path.move_to(device);
        }
    }

    /// Lines, or curves of three points each, from the current position.
    pub(super) fn draw_to(&mut self, points: &[Point], curves: bool) {
        let Some(&last) = points.last() else {
            return;
        };
        let matrix = self.transform();
        let start = apply(&matrix, self.state.position);
        self.state.position = last;
        let extend = |path: &mut Path| {
            if !path.has_position() {
                path.move_to(start);
            }
            path.extend(points, curves, &matrix);
        };
        if let Some(path) = self.open_path.as_mut() {
            extend(path);
        } else {
            let mut path = Path::default();
            extend(&mut path);
            self.paint(&path, false, true);
        }
    }

    /// Paint a figure in device units, or add it to the open path bracket.
    pub(super) fn figure(&mut self, figure: Path, fill: bool, stroke: bool) {
        if let Some(path) = self.open_path.as_mut() {
            path.append(&figure);
        } else {
            self.paint(&figure, fill, stroke);
        }
    }

    fn paint(&mut self, path: &Path, fill: bool, stroke: bool) {
        let Some(bounds) = path.bounds() else {
            return;
        };
        let recolor = |color: Rgb, rop2: u32| match rop2 {
            R2_BLACK => Rgb::BLACK,
            R2_WHITE => Rgb::WHITE,
            _ => color,
        };
        let rop2 = self.state.rop2;
        if rop2 == R2_NOP {
            return;
        }
        if rop2 == R2_MASKPEN && fill && self.shape_see_through(path, self.state.even_odd) {
            return;
        }
        let brush = self.state.brush.filter(|_| fill);
        let pen = self.state.pen.filter(|_| stroke);
        if let Some(color) = brush {
            let paint: String = match rop2 {
                R2_BLACK | R2_WHITE => None,
                _ => self.tile_paint(color),
            }
            .unwrap_or_else(|| recolor(color, rop2).hex());
            let rule = if self.state.even_odd {
                " fill-rule=\"evenodd\""
            } else {
                ""
            };
            self.emit(
                bounds,
                &format!("<path d=\"{}\" fill=\"{paint}\"{rule}/>", path.data(),),
            );
        }
        if let Some(pen) = pen {
            let [a, b, c, d, _, _] = self.transform();
            let scale = (a * d - b * c).abs().sqrt();
            let width = pen.width * scale;
            let thin = !width.is_finite() || width <= self.hairline;
            // The hair round an outline in its own colour is not to be seen in
            // PowerPoint, which draws the EMF+ line itself.
            if thin && self.widened_lines && brush == Some(pen.color) {
                return;
            }
            let unit = if thin { self.hairline } else { width };
            let mut attributes = format!("stroke=\"{}\" ", recolor(pen.color, rop2).hex());
            if thin {
                // A one-pixel line runs through its pixels' centres.
                let half = number(unit / 2.0);
                let _ = write!(
                    attributes,
                    "stroke-width=\"{}\" transform=\"translate({half} {half})\"",
                    number(unit)
                );
            } else {
                let _ = write!(
                    attributes,
                    "stroke-width=\"{}\" stroke-linecap=\"{}\" stroke-linejoin=\"{}\" \
                     stroke-miterlimit=\"10\"",
                    number(unit),
                    pen.cap,
                    pen.join
                );
            }
            let dashes: &[f64] = match pen.dash {
                PenStyle::Solid => &[],
                PenStyle::Dash => &[3.0, 1.0],
                PenStyle::Dot => &[1.0, 1.0],
                PenStyle::DashDot => &[3.0, 1.0, 1.0, 1.0],
                PenStyle::DashDotDot => &[3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
            };
            if !dashes.is_empty() {
                let list: Vec<String> = dashes.iter().map(|dash| number(dash * unit)).collect();
                let _ = write!(attributes, " stroke-dasharray=\"{}\"", list.join(" "));
            }
            let reach = unit;
            self.emit(
                [
                    bounds[0] - reach,
                    bounds[1] - reach,
                    bounds[2] + reach,
                    bounds[3] + reach,
                ],
                &format!("<path d=\"{}\" fill=\"none\" {attributes}/>", path.data()),
            );
        }
    }

    /// The paint of the selected brush's pattern, its element written before.
    fn tile_paint(&mut self, color: Rgb) -> Option<String> {
        let tile: Tile = self.state.tile.clone().filter(|_| !self.muted)?;
        let key: TileKey = tile.key(color, &self.state);
        if let Some((_, paint)) = self.tile_paints.get(&key) {
            return paint.clone();
        }
        if self.tile_paints.len() >= MAX_TILES || self.svg.len() >= MAX_OUTPUT {
            return None;
        }
        let paint: Option<String> = self.new_tile_paint(&tile, color);
        // The tile is kept so that its address, part of the key, stays its own.
        self.tile_paints.insert(key, (tile, paint.clone()));
        paint
    }

    fn new_tile_paint(&mut self, tile: &Tile, color: Rgb) -> Option<String> {
        let image = tile.image(color, &self.state);
        let pixel = match tile {
            Tile::Hatch(_) => self.hatch_pixel,
            _ => self.screen_pixel,
        };
        self.pattern_paint(image, pixel)
    }

    /// The paint that repeats `image` from the frame's corner, `pixel` device
    /// units to each of its pixels.
    pub(super) fn pattern_paint(
        &mut self,
        image: Rc<image::RgbaImage>,
        pixel: f64,
    ) -> Option<String> {
        // Small patterns repeat in a larger picture, as PowerPoint writes
        // them: every edge of a tile is a seam a viewer may show.
        let (width, height) = image.dimensions();
        let image = if width <= 8 && height <= 8 {
            Rc::new(image::RgbaImage::from_fn(width * 4, height * 4, |x, y| {
                *image.get_pixel(x % width, y % height)
            }))
        } else {
            image
        };
        if let Some((last, id)) = &self.last_tile
            && *last == image
        {
            return Some(format!("url(#mt{id})"));
        }
        let uri: String = bitmap::data_uri(&image)?;
        if self.svg.len().saturating_add(uri.len()) > MAX_OUTPUT {
            return None;
        }
        self.flush_pending();
        self.next_id += 1;
        let id: u32 = self.next_id;
        let [left, top, _, _] = self.frame.unwrap_or_default();
        let side = |pixels: u32| number(f64::from(pixels) * pixel);
        let (width, height) = (side(image.width()), side(image.height()));
        let _ = writeln!(
            self.svg,
            "<pattern id=\"mt{id}\" patternUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" \
             width=\"{width}\" height=\"{height}\"><image width=\"{width}\" \
             height=\"{height}\" preserveAspectRatio=\"none\" \
             image-rendering=\"optimizeSpeed\" href=\"{uri}\"/></pattern>",
            number(left),
            number(top),
        );
        self.last_tile = Some((image, id));
        Some(format!("url(#mt{id})"))
    }

    /// Fill a figure in device units with a brush that is not selected.
    pub(super) fn fill_with(&mut self, path: &Path, brush: Option<Rgb>, tile: Option<Tile>) {
        let brush = std::mem::replace(&mut self.state.brush, brush);
        let tile = std::mem::replace(&mut self.state.tile, tile);
        self.fill_with_brush(path);
        self.state.brush = brush;
        self.state.tile = tile;
    }

    /// Fill a figure in device units with the selected brush.
    fn fill_with_brush(&mut self, path: &Path) {
        let (Some(color), Some(bounds)) = (self.state.brush, path.bounds()) else {
            return;
        };
        let paint: String = self.tile_paint(color).unwrap_or_else(|| color.hex());
        self.emit(
            bounds,
            &format!("<path d=\"{}\" fill=\"{paint}\"/>", path.data()),
        );
    }

    /// Fill a figure in device units with `color`, whatever is selected.
    pub(super) fn fill_figure(&mut self, path: &Path, color: Rgb) {
        if let Some(bounds) = path.bounds() {
            self.emit(
                bounds,
                &format!("<path d=\"{}\" fill=\"{}\"/>", path.data(), color.hex()),
            );
        }
    }

    /// A fill of its own markup, such as a gradient, over a device box.
    pub(super) fn emit_with_id(&mut self, bounds: [f64; 4], markup: impl FnOnce(u32) -> String) {
        self.next_id += 1;
        let markup = markup(self.next_id);
        self.emit(bounds, &markup);
    }

    // ── Clipping ────────────────────────────────────────────────────

    pub(super) fn intersect_clip_rect(&mut self, corners: [Point; 2]) {
        self.flush_pending();
        let path = Path::rectangle(corners[0], corners[1], &self.transform());
        if let Some(bounds) = path.bounds() {
            if path.is_upright_rectangle() {
                self.state.clip.add_rect(bounds);
            } else {
                let id = self.define_clip(&path, false);
                self.state.clip.add_path(id);
            }
        }
    }

    pub(super) fn exclude_clip_rect(&mut self, corners: [Point; 2]) {
        self.flush_pending();
        let mut path = Path::rectangle((-1e6, -1e6), (1e6, 1e6), &IDENTITY);
        path.append(&Path::rectangle(corners[0], corners[1], &self.transform()));
        let id = self.define_clip(&path, true);
        self.state.clip.add_path(id);
    }

    /// `EXTSELECTCLIPRGN` with a region of device rectangles.
    pub(super) fn select_clip_region(&mut self, region: &[[f64; 4]], intersect: bool) {
        self.flush_pending();
        if !intersect {
            self.state.clip = Clip::default();
        }
        match region {
            [] => {}
            [rect] => self.state.clip.add_rect(*rect),
            rects => {
                let path = Path::rectangles(rects);
                let id = self.define_clip(&path, false);
                self.state.clip.add_path(id);
            }
        }
    }

    pub(super) fn select_clip_path(&mut self, replace: bool) {
        let Some(path) = self.ended_path.take() else {
            return;
        };
        if replace {
            self.clear_clip();
        }
        self.clip_to(&path, self.state.even_odd);
    }

    pub(super) fn clear_clip(&mut self) {
        self.flush_pending();
        self.state.clip = Clip::default();
    }

    /// Cut the clip by a figure in device units.
    pub(super) fn clip_to(&mut self, path: &Path, even_odd: bool) {
        self.flush_pending();
        if path.is_upright_rectangle()
            && let Some(bounds) = path.bounds()
        {
            self.state.clip.add_rect(bounds);
        } else {
            let id = self.define_clip(path, even_odd);
            self.state.clip.add_path(id);
        }
    }

    pub(super) fn offset_clip(&mut self, (dx, dy): Point) {
        self.flush_pending();
        let [a, b, c, d, _, _] = self.transform();
        if let Some(rect) = self.state.clip.rect.as_mut() {
            let (x, y) = (a * dx + c * dy, b * dx + d * dy);
            *rect = [rect[0] + x, rect[1] + y, rect[2] + x, rect[3] + y];
        }
    }

    /// `SETMETARGN`: the clip joins the meta region and starts over.
    pub(super) fn set_meta_region(&mut self) {
        self.flush_pending();
        let clip = std::mem::take(&mut self.state.clip);
        if let Some(rect) = clip.rect {
            self.state.meta_clip.add_rect(rect);
        }
        for id in clip.paths {
            self.state.meta_clip.add_path(id);
        }
    }

    pub(super) fn define_clip(&mut self, path: &Path, even_odd: bool) -> u32 {
        self.next_id += 1;
        let id = self.next_id;
        if self.svg.len() < MAX_OUTPUT {
            let rule = if even_odd {
                " clip-rule=\"evenodd\""
            } else {
                ""
            };
            let _ = writeln!(
                self.svg,
                "<clipPath id=\"mf{id}\"><path d=\"{}\"{rule}/></clipPath>",
                path.data()
            );
        }
        id
    }

    // ── Bitmaps ─────────────────────────────────────────────────────

    /// `PATBLT`, and the blits that carry no bitmap.
    pub(super) fn pattern_blit(&mut self, rect: [f64; 4], rop: u32) {
        let color = match rop {
            ROP_PATCOPY => self.state.brush.filter(|_| self.state.tile.is_none()),
            ROP_BLACKNESS => Some(Rgb::BLACK),
            ROP_WHITENESS => Some(Rgb::WHITE),
            _ => None,
        };
        let [x, y, width, height] = rect;
        if width == 0.0 || height == 0.0 {
            return;
        }
        let path = Path::rectangle((x, y), (x + width, y + height), &self.transform());
        match rop {
            ROP_PATINVERT => return self.invert_page(path),
            ROP_DPA => {
                self.shape_see_through(&path, false);
                return;
            }
            _ => {}
        }
        if let Some(color) = color {
            self.fill_figure(&path, color);
        } else if rop == ROP_PATCOPY {
            self.fill_with_brush(&path);
        }
    }

    /// The first and the last step of a see-through fill.
    fn invert_page(&mut self, corners: Path) {
        let started = self
            .see_through
            .take()
            .filter(|started| started.corners.data() == corners.data());
        match (started, self.state.brush) {
            (Some(started), Some(color)) if started.color == color => {
                if let Some((path, even_odd, opacity)) = started.shape
                    && let Some(bounds) = path.bounds()
                {
                    let rule = if even_odd {
                        " fill-rule=\"evenodd\""
                    } else {
                        ""
                    };
                    self.emit(
                        bounds,
                        &format!(
                            "<path d=\"{}\" fill=\"{}\" fill-opacity=\"{}\"{rule}/>",
                            path.data(),
                            color.hex(),
                            number(opacity)
                        ),
                    );
                }
            }
            (_, Some(color)) => {
                self.see_through = Some(SeeThrough {
                    color,
                    corners,
                    shape: None,
                });
            }
            _ => {}
        }
    }

    /// The step between: the mask's black pixels take the fill, and
    /// PowerPoint prints their share as the opacity, in steps of a 64th.
    /// False when no such fill is under way.
    fn shape_see_through(&mut self, path: &Path, even_odd: bool) -> bool {
        let (Some(_), Some(tile)) = (&self.see_through, &self.state.tile) else {
            return false;
        };
        let mask = tile.image(Rgb::BLACK, &self.state);
        let dark = mask.pixels().filter(|pixel| pixel.0[0] < 128).count();
        let all = (mask.width() * mask.height()).max(1);
        let opacity = (dark as f64 / f64::from(all) * 256.0 / 255.0).min(1.0);
        if let Some(under_way) = &mut self.see_through {
            under_way.shape = Some((path.clone(), even_odd, opacity));
        }
        true
    }

    /// Paint `image` over the logical rectangle `[x, y, width, height]`.
    ///
    /// GDI draws a bitmap with a transparent part in two blits onto one
    /// rectangle, a mask that clears the picture's shape and the picture
    /// combined into it; the first waits here for the second.
    pub(super) fn blit(&mut self, rect: [f64; 4], image: image::RgbaImage, rop: u32) {
        let [x, y, width, height] = rect;
        if width == 0.0 || height == 0.0 || self.muted {
            return;
        }
        let matrix = self.transform();
        let corners = [
            apply(&matrix, (x, y)),
            apply(&matrix, (x + width, y)),
            apply(&matrix, (x + width, y + height)),
            apply(&matrix, (x, y + height)),
        ];
        match rop {
            ROP_SRCCOPY => self.emit_image(corners, &image),
            ROP_NOTSRCCOPY => {
                let mut image = image;
                image::imageops::invert(&mut image);
                self.emit_image(corners, &image);
            }
            ROP_SRCAND | ROP_SRCPAINT | ROP_SRCINVERT => {
                let first = self
                    .pending
                    .take_if(|first| first.corners == corners && first.rop != rop);
                match first {
                    Some(mask) if mask.rop == ROP_SRCAND => {
                        self.emit_image(corners, &bitmap::masked(image, &mask.image, false));
                    }
                    Some(mask) if mask.rop == ROP_SRCPAINT => {
                        self.emit_image(corners, &bitmap::masked(image, &mask.image, true));
                    }
                    // `SRCINVERT`, `SRCAND`, `SRCINVERT`: the first picture
                    // is undone by the third blit.
                    _ => {
                        self.flush_pending();
                        self.pending = Some(PendingBlit {
                            corners,
                            rop,
                            image,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    /// Paint a mask or picture whose other half never came: what it leaves
    /// of the page beneath shows through. Called before the clip changes too:
    /// a blit is cut by the clip it was made under.
    fn flush_pending(&mut self) {
        let Some(blit) = self.pending.take() else {
            return;
        };
        let mut image = blit.image;
        for pixel in image.pixels_mut() {
            let [red, green, blue, _] = pixel.0;
            pixel.0[3] = if blit.rop == ROP_SRCAND {
                255 - red.min(green).min(blue)
            } else {
                red.max(green).max(blue)
            };
        }
        self.emit_image(blit.corners, &image);
    }

    pub(super) fn emit_image(&mut self, corners: [Point; 4], image: &image::RgbaImage) {
        let Some(uri) = bitmap::data_uri(image) else {
            return;
        };
        let [origin, right, _, down] = corners;
        let upright =
            origin.1 == right.1 && origin.0 == down.0 && right.0 > origin.0 && down.1 > origin.1;
        let place = if upright {
            format!(
                "x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
                number(origin.0),
                number(origin.1),
                number(right.0 - origin.0),
                number(down.1 - origin.1)
            )
        } else {
            let (width, height) = (f64::from(image.width()), f64::from(image.height()));
            format!(
                "width=\"{width}\" height=\"{height}\" transform=\"matrix({} {} {} {} {} {})\"",
                (right.0 - origin.0) / width,
                (right.1 - origin.1) / width,
                (down.0 - origin.0) / height,
                (down.1 - origin.1) / height,
                number(origin.0),
                number(origin.1)
            )
        };
        let mut path = Path::default();
        path.polygon(&corners, &IDENTITY);
        if let Some(bounds) = path.bounds() {
            self.emit(
                bounds,
                &format!("<image {place} preserveAspectRatio=\"none\" href=\"{uri}\"/>"),
            );
        }
    }

    // ── Output ──────────────────────────────────────────────────────

    /// Write one element covering the device box `bounds`, cut by the clip.
    pub(super) fn emit(&mut self, bounds: [f64; 4], markup: &str) {
        if self.muted {
            return;
        }
        self.flush_pending();
        if bounds.iter().any(|value| !value.is_finite())
            || self.svg.len().saturating_add(markup.len()) > MAX_OUTPUT
        {
            return;
        }
        let mut clip = self.state.meta_clip.clone();
        if let Some(rect) = self.state.clip.rect {
            clip.add_rect(rect);
        }
        let mut ids = clip.paths;
        ids.extend(&self.state.clip.paths);
        let mut shown = bounds;
        if let Some(rect) = clip.rect {
            if bounds[2] < rect[0]
                || bounds[0] > rect[2]
                || bounds[3] < rect[1]
                || bounds[1] > rect[3]
                || rect[0] >= rect[2]
                || rect[1] >= rect[3]
            {
                return;
            }
            let inside = bounds[0] >= rect[0]
                && bounds[1] >= rect[1]
                && bounds[2] <= rect[2]
                && bounds[3] <= rect[3];
            if !inside {
                shown = [
                    bounds[0].max(rect[0]),
                    bounds[1].max(rect[1]),
                    bounds[2].min(rect[2]),
                    bounds[3].min(rect[3]),
                ];
                let id = match self.last_rect_clip {
                    Some((last, id)) if last == rect => id,
                    _ => {
                        let id = self.define_clip(&Path::rectangles(&[rect]), false);
                        self.last_rect_clip = Some((rect, id));
                        id
                    }
                };
                ids.push(id);
            }
        }
        for id in &ids {
            let _ = write!(self.svg, "<g clip-path=\"url(#mf{id})\">");
        }
        self.svg.push_str(markup);
        for _ in &ids {
            self.svg.push_str("</g>");
        }
        self.svg.push('\n');
        self.bounds = Some(match self.bounds {
            None => shown,
            Some(old) => [
                old[0].min(shown[0]),
                old[1].min(shown[1]),
                old[2].max(shown[2]),
                old[3].max(shown[3]),
            ],
        });
    }
}

/// A picture file's pixels, unless they are too many to hold.
pub(super) fn decode_picture(data: &[u8]) -> Option<image::RgbaImage> {
    const MAX_SIDE: u32 = 1 << 15;
    const MAX_BYTES: u64 = 1 << 28;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_BYTES);
    reader.limits(limits);
    reader.decode().ok().map(image::DynamicImage::into_rgba8)
}

/// A coordinate for SVG markup, to 1/1000 unit.
pub(super) fn number(value: f64) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    // A number SVG does not know would lose the whole picture.
    if rounded == 0.0 || !rounded.is_finite() {
        "0".to_string()
    } else {
        format!("{rounded}")
    }
}
