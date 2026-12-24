use std::collections::HashMap;
use std::fmt::Write;

#[path = "pptx_emf_text.rs"]
mod text;

#[path = "pptx_emf_bitmap.rs"]
pub(super) mod bitmap;

const EMR_HEADER: u32 = 1;
const EMR_SETWINDOWEXTEX: u32 = 9;
const EMR_SETWINDOWORGEX: u32 = 10;
const EMR_SETVIEWPORTEXTEX: u32 = 11;
const EMR_SETVIEWPORTORGEX: u32 = 12;
const EMR_EOF: u32 = 14;
const EMR_SETMAPMODE: u32 = 17;
const EMR_SETPOLYFILLMODE: u32 = 19;
const EMR_SETTEXTALIGN: u32 = 22;
const EMR_SETTEXTCOLOR: u32 = 24;
const EMR_SETBKCOLOR: u32 = 25;
const EMR_MOVETOEX: u32 = 27;
const EMR_SAVEDC: u32 = 33;
const EMR_RESTOREDC: u32 = 34;
const EMR_SETWORLDTRANSFORM: u32 = 35;
const EMR_MODIFYWORLDTRANSFORM: u32 = 36;
const EMR_SELECTOBJECT: u32 = 37;
const EMR_CREATEPEN: u32 = 38;
const EMR_CREATEBRUSHINDIRECT: u32 = 39;
const EMR_DELETEOBJECT: u32 = 40;
const EMR_RECTANGLE: u32 = 43;
const EMR_LINETO: u32 = 54;
const EMR_BEGINPATH: u32 = 59;
const EMR_ENDPATH: u32 = 60;
const EMR_CLOSEFIGURE: u32 = 61;
const EMR_FILLPATH: u32 = 62;
const EMR_STROKEPATH: u32 = 64;
const EMR_POLYGON16: u32 = 86;
const EMR_POLYLINE16: u32 = 87;
const EMR_POLYBEZIERTO16: u32 = 88;
const EMR_POLYLINETO16: u32 = 89;
const EMR_POLYPOLYLINE16: u32 = 90;
const EMR_POLYPOLYGON16: u32 = 91;
const EMR_BITBLT: u32 = 76;
const EMR_STRETCHBLT: u32 = 77;
const EMR_STRETCHDIBITS: u32 = 81;
const EMR_ALPHABLEND: u32 = 114;
const EMR_EXTCREATEFONTINDIRECTW: u32 = 82;
const EMR_EXTTEXTOUTW: u32 = 84;
const EMR_EXTCREATEPEN: u32 = 95;

const BS_SOLID: u32 = 0;
const BS_NULL: u32 = 1;
const PS_SOLID: u32 = 0;
const PS_NULL: u32 = 5;
const PS_INSIDEFRAME: u32 = 6;
const PS_TYPE_MASK: u32 = 0x000F_0000;
const PS_GEOMETRIC: u32 = 0x0001_0000;
const ALTERNATE_FILL_MODE: u32 = 1;
const MM_TEXT: u32 = 1;
const MM_ANISOTROPIC: u32 = 8;
const MWT_IDENTITY: u32 = 1;
const MWT_LEFTMULTIPLY: u32 = 2;
const MWT_RIGHTMULTIPLY: u32 = 3;
const MWT_SET: u32 = 4;
const NULL_BRUSH_STOCK_OBJECT: u32 = 0x8000_0005;
const NULL_PEN_STOCK_OBJECT: u32 = 0x8000_0008;
/// Raster operations that paint without a source bitmap.
const ROP_PATCOPY: u32 = 0x00F0_0021;
const ROP_BLACKNESS: u32 = 0x0000_0042;
const ROP_WHITENESS: u32 = 0x00FF_0062;
/// The raster operation that copies a source bitmap as it is.
const ROP_SRCCOPY: u32 = 0x00CC_0020;
/// `SRCPAINT`: the source ORed onto the destination.
const ROP_SRCPAINT: u32 = 0x00EE_0086;
/// `SRCAND`: the source ANDed onto the destination.
const ROP_SRCAND: u32 = 0x0088_00C6;
/// `BLENDFUNCTION.AlphaFormat`: the source bitmap carries per-pixel alpha.
const AC_SRC_ALPHA: u8 = 0x01;

#[derive(Clone)]
enum EmfObject {
    Brush(BrushStyle),
    Pen(PenStyle),
    Font(text::EmfFont),
}

#[derive(Clone, Copy)]
enum BrushStyle {
    Solid(RgbColor),
    Null,
}

#[derive(Clone, Copy)]
enum PenStyle {
    Solid { color: RgbColor, width: i32 },
    Null,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum FillRule {
    EvenOdd,
    #[default]
    NonZero,
}

#[derive(Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}

#[derive(Clone, Copy)]
struct RgbColor {
    red: u8,
    green: u8,
    blue: u8,
}

impl RgbColor {
    fn from_colorref(colorref: u32) -> Self {
        Self {
            red: (colorref & 0xFF) as u8,
            green: ((colorref >> 8) & 0xFF) as u8,
            blue: ((colorref >> 16) & 0xFF) as u8,
        }
    }

    fn as_svg_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.red, self.green, self.blue)
    }
}

#[derive(Default)]
struct BoundingBox {
    min_x: i32,
    min_y: i32,
    max_x: i32,
    max_y: i32,
    is_empty: bool,
}

impl BoundingBox {
    fn new() -> Self {
        Self {
            min_x: 0,
            min_y: 0,
            max_x: 0,
            max_y: 0,
            is_empty: true,
        }
    }

    fn include(&mut self, point: Point) {
        if self.is_empty {
            self.min_x = point.x;
            self.min_y = point.y;
            self.max_x = point.x;
            self.max_y = point.y;
            self.is_empty = false;
            return;
        }

        self.min_x = self.min_x.min(point.x);
        self.min_y = self.min_y.min(point.y);
        self.max_x = self.max_x.max(point.x);
        self.max_y = self.max_y.max(point.y);
    }

    fn include_points(&mut self, points: &[Point]) {
        for point in points {
            self.include(*point);
        }
    }
}

/// GDI page mapping from logical (window) to device (viewport) units.
#[derive(Clone, Copy, PartialEq)]
struct Mapping {
    mode: u32,
    window_origin: (i32, i32),
    window_extent: (i32, i32),
    viewport_origin: (i32, i32),
    viewport_extent: (i32, i32),
}

impl Default for Mapping {
    fn default() -> Self {
        Self {
            mode: MM_TEXT,
            window_origin: (0, 0),
            window_extent: (1, 1),
            viewport_origin: (0, 0),
            viewport_extent: (1, 1),
        }
    }
}

/// An affine transform as SVG's `matrix(a b c d e f)` writes it:
/// `x' = a·x + c·y + e`, `y' = b·x + d·y + f`. An EMF `XFORM`'s `eM11`,
/// `eM12`, `eM21`, `eM22`, `eDx`, `eDy` are `a` to `f` in that order.
type Matrix = [f64; 6];

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// The transform that applies `first`, then `then`.
fn compose(first: Matrix, then: Matrix) -> Matrix {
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

impl Mapping {
    /// The logical-to-device transform, for the two modes
    /// [`Self::device_to_logical`] handles; `None` for the others.
    fn logical_to_device(&self) -> Option<Matrix> {
        let (window_x, window_y) = self.window_origin;
        let (viewport_x, viewport_y) = self.viewport_origin;
        let (scale_x, scale_y) = match self.mode {
            MM_TEXT => (1.0, 1.0),
            MM_ANISOTROPIC => {
                let (window_cx, window_cy) = self.window_extent;
                let (viewport_cx, viewport_cy) = self.viewport_extent;
                if window_cx == 0 || window_cy == 0 || viewport_cx == 0 || viewport_cy == 0 {
                    return None;
                }
                (
                    f64::from(viewport_cx) / f64::from(window_cx),
                    f64::from(viewport_cy) / f64::from(window_cy),
                )
            }
            _ => return None,
        };
        Some([
            scale_x,
            0.0,
            0.0,
            scale_y,
            f64::from(viewport_x) - f64::from(window_x) * scale_x,
            f64::from(viewport_y) - f64::from(window_y) * scale_y,
        ])
    }

    /// The logical point a device point maps from, for the two modes whose
    /// picture placement was measured natively; `None` for the others.
    fn device_to_logical(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let (window_x, window_y) = self.window_origin;
        let (viewport_x, viewport_y) = self.viewport_origin;
        match self.mode {
            MM_TEXT => Some((
                x - f64::from(viewport_x) + f64::from(window_x),
                y - f64::from(viewport_y) + f64::from(window_y),
            )),
            MM_ANISOTROPIC => {
                let (window_cx, window_cy) = self.window_extent;
                let (viewport_cx, viewport_cy) = self.viewport_extent;
                if viewport_cx == 0 || viewport_cy == 0 {
                    return None;
                }
                Some((
                    (x - f64::from(viewport_x)) * f64::from(window_cx) / f64::from(viewport_cx)
                        + f64::from(window_x),
                    (y - f64::from(viewport_y)) * f64::from(window_cy) / f64::from(viewport_cy)
                        + f64::from(window_y),
                ))
            }
            _ => None,
        }
    }
}

/// What `EMR_SAVEDC` keeps for `EMR_RESTOREDC`. Native PowerPoint restores
/// the brush, pen, font, text alignment and current position, but not the
/// text colour, which keeps whatever was set last; the rest follows GDI.
#[derive(Clone)]
struct DcState {
    brush: Option<BrushStyle>,
    pen: Option<PenStyle>,
    font: Option<text::EmfFont>,
    align: u32,
    background: RgbColor,
    fill_rule: FillRule,
    current_point: Option<Point>,
    mapping: Mapping,
    world: Matrix,
}

enum SvgElement {
    Path(SvgPathElement),
    /// Pre-rendered text markup. Text does not grow the picture's bounds.
    Text(String),
    /// A blitted bitmap's `<image>` markup; its destination grows the bounds.
    Image(String),
}

struct SvgPathElement {
    data: String,
    fill: Option<RgbColor>,
    stroke: Option<RgbColor>,
    stroke_width: Option<i32>,
    fill_rule: FillRule,
}

/// The first of the two blits that paint a transparent bitmap: a mask and
/// the picture, one ORed and one ANDed onto the same destination.
struct PendingMaskBlit {
    destination: [i32; 4],
    rop: u32,
    image: image::RgbaImage,
}

struct EmfSvgConverter {
    objects: HashMap<u32, EmfObject>,
    current_brush: Option<BrushStyle>,
    current_pen: Option<PenStyle>,
    fill_rule: FillRule,
    current_path: Option<String>,
    current_path_points: Vec<Point>,
    current_point: Option<Point>,
    bounds: BoundingBox,
    elements: Vec<SvgElement>,
    text: text::TextState,
    metrics: fn(&str) -> Option<FaceMetrics>,
    next_clip_id: u32,
    skipped_bitmap_records: usize,
    pending_mask_blit: Option<PendingMaskBlit>,
    /// The header's frame in device units, right and bottom one unit out.
    frame_device: Option<[f64; 4]>,
    mapping: Mapping,
    /// The world transform in force (`EMR_SETWORLDTRANSFORM`).
    world: Matrix,
    /// For each element, the world-to-device transform it was painted under;
    /// `None` under a map mode without one.
    element_transforms: Vec<Option<Matrix>>,
    /// The mapping everything so far was painted under.
    paint_mapping: Option<Mapping>,
    /// Set once something is painted under a second mapping or a world
    /// transform, where the frame placement was not measured.
    placement_unverified: bool,
    saved_states: Vec<DcState>,
}

impl EmfSvgConverter {
    fn convert(data: &[u8], metrics: fn(&str) -> Option<FaceMetrics>) -> Option<Vec<u8>> {
        let mut converter = Self {
            objects: HashMap::new(),
            current_brush: None,
            current_pen: None,
            fill_rule: FillRule::NonZero,
            current_path: None,
            current_path_points: Vec::new(),
            current_point: None,
            bounds: BoundingBox::new(),
            elements: Vec::new(),
            text: text::TextState::default(),
            metrics,
            next_clip_id: 0,
            skipped_bitmap_records: 0,
            pending_mask_blit: None,
            frame_device: None,
            mapping: Mapping::default(),
            world: IDENTITY,
            element_transforms: Vec::new(),
            paint_mapping: None,
            placement_unverified: false,
            saved_states: Vec::new(),
        };
        converter.run(data)?;
        converter.finish()
    }

    fn run(&mut self, data: &[u8]) -> Option<()> {
        let mut offset: usize = 0;
        let mut saw_header: bool = false;

        while offset.checked_add(8)? <= data.len() {
            let record_type: u32 = read_u32(data, offset)?;
            let record_size: usize = read_u32(data, offset + 4)? as usize;
            if record_size < 8 || offset.checked_add(record_size)? > data.len() {
                return None;
            }
            let body: &[u8] = &data[offset + 8..offset + record_size];
            offset += record_size;

            if !saw_header {
                if record_type != EMR_HEADER {
                    return None;
                }
                saw_header = true;
                self.frame_device = header_frame_device(body);
                continue;
            }

            self.handle_record(record_type, body)?;
            if record_type == EMR_EOF {
                break;
            }
        }

        saw_header.then_some(())
    }

    fn handle_record(&mut self, record_type: u32, body: &[u8]) -> Option<()> {
        match record_type {
            EMR_SETMAPMODE => self.mapping.mode = read_u32(body, 0)?,
            EMR_SETWINDOWEXTEX => self.mapping.window_extent = read_pair(body)?,
            EMR_SETWINDOWORGEX => self.mapping.window_origin = read_pair(body)?,
            EMR_SETVIEWPORTEXTEX => self.mapping.viewport_extent = read_pair(body)?,
            EMR_SETVIEWPORTORGEX => self.mapping.viewport_origin = read_pair(body)?,
            EMR_SETWORLDTRANSFORM => self.world = read_xform(body)?,
            EMR_MODIFYWORLDTRANSFORM => {
                let xform: Matrix = read_xform(body)?;
                self.world = match read_u32(body, 24)? {
                    MWT_IDENTITY => IDENTITY,
                    // GDI's row-vector product `xform · world`: the new
                    // transform applies first.
                    MWT_LEFTMULTIPLY => compose(xform, self.world),
                    MWT_RIGHTMULTIPLY => compose(self.world, xform),
                    MWT_SET => xform,
                    _ => self.world,
                };
            }
            EMR_SETPOLYFILLMODE => {
                let mode: u32 = read_u32(body, 0)?;
                self.fill_rule = if mode == ALTERNATE_FILL_MODE {
                    FillRule::EvenOdd
                } else {
                    FillRule::NonZero
                };
            }
            EMR_CREATEBRUSHINDIRECT => {
                let handle: u32 = read_u32(body, 0)?;
                let style: u32 = read_u32(body, 4)?;
                let colorref: u32 = read_u32(body, 8)?;
                let brush = match style {
                    BS_SOLID => BrushStyle::Solid(RgbColor::from_colorref(colorref)),
                    BS_NULL => BrushStyle::Null,
                    _ => BrushStyle::Null,
                };
                self.objects.insert(handle, EmfObject::Brush(brush));
            }
            EMR_CREATEPEN => {
                let handle: u32 = read_u32(body, 0)?;
                let style: u32 = read_u32(body, 4)?;
                let width: i32 = read_i32(body, 8)?;
                let colorref: u32 = read_u32(body, 16)?;
                // Native PowerPoint paints a cosmetic pen as a hairline whatever
                // its width, and a geometric pen at its width in logical units.
                // TODO(#2499): the native hairline is 0.24pt at any
                // picture scale; one logical unit is the closest SVG stroke.
                let width: i32 = if style & PS_TYPE_MASK == PS_GEOMETRIC {
                    width.max(1)
                } else {
                    1
                };
                let pen = match style & 0xF {
                    PS_SOLID | PS_INSIDEFRAME => PenStyle::Solid {
                        color: RgbColor::from_colorref(colorref),
                        width,
                    },
                    _ => PenStyle::Null,
                };
                self.objects.insert(handle, EmfObject::Pen(pen));
            }
            EMR_EXTCREATEPEN => {
                let handle: u32 = read_u32(body, 0)?;
                let pen_style: u32 = read_u32(body, 20)? & 0xF;
                let width: i32 = read_u32(body, 24)? as i32;
                let colorref: u32 = read_u32(body, 32)?;
                let pen = match pen_style {
                    PS_SOLID => PenStyle::Solid {
                        color: RgbColor::from_colorref(colorref),
                        width: width.max(1),
                    },
                    PS_NULL => PenStyle::Null,
                    _ => PenStyle::Null,
                };
                self.objects.insert(handle, EmfObject::Pen(pen));
            }
            EMR_SELECTOBJECT => {
                let handle: u32 = read_u32(body, 0)?;
                match self.resolve_object(handle) {
                    Some(EmfObject::Brush(brush)) => self.current_brush = Some(brush),
                    Some(EmfObject::Pen(pen)) => self.current_pen = Some(pen),
                    Some(EmfObject::Font(font)) => self.text.font = Some(font),
                    None => {}
                }
            }
            EMR_DELETEOBJECT => {
                let handle: u32 = read_u32(body, 0)?;
                self.objects.remove(&handle);
            }
            EMR_BEGINPATH => {
                // The current position carries into the path, as in GDI.
                self.current_path = Some(String::new());
                self.current_path_points.clear();
            }
            EMR_MOVETOEX => {
                let point = Point {
                    x: read_i32(body, 0)?,
                    y: read_i32(body, 4)?,
                };
                self.current_point = Some(point);
                if let Some(path) = self.current_path.as_mut() {
                    append_move_to(path, point);
                    self.current_path_points.push(point);
                }
            }
            EMR_LINETO => {
                let point = Point {
                    x: read_i32(body, 0)?,
                    y: read_i32(body, 4)?,
                };
                self.handle_line_to(point);
            }
            EMR_POLYLINETO16 => {
                for point in parse_points16(body, 20, read_u32(body, 16)? as usize)? {
                    self.handle_line_to(point);
                }
            }
            EMR_POLYBEZIERTO16 => self.handle_polybezier_to16(body)?,
            EMR_CLOSEFIGURE => {
                if let Some(path) = self.current_path.as_mut()
                    && !path.is_empty()
                {
                    path.push_str(" Z");
                }
            }
            EMR_ENDPATH => {}
            EMR_FILLPATH => self.flush_path(false),
            EMR_STROKEPATH => self.flush_path(true),
            EMR_POLYGON16 => self.handle_polygon16(body)?,
            EMR_POLYLINE16 => self.handle_polyline16(body)?,
            EMR_POLYPOLYGON16 => self.handle_poly_shape16(body, true)?,
            EMR_POLYPOLYLINE16 => self.handle_poly_shape16(body, false)?,
            EMR_RECTANGLE => {
                let [left, top, right, bottom] = [
                    read_i32(body, 0)?,
                    read_i32(body, 4)?,
                    read_i32(body, 8)?,
                    read_i32(body, 12)?,
                ];
                let corners = rectangle_corners(left, top, right, bottom);
                self.emit_shape(&corners, self.current_fill(), true);
            }
            EMR_BITBLT => self.handle_bitblt(body)?,
            EMR_STRETCHBLT | EMR_ALPHABLEND => self.handle_stretch_blt(record_type, body)?,
            EMR_STRETCHDIBITS => self.handle_stretch_dibits(body)?,
            EMR_SETTEXTALIGN => self.text.align = read_u32(body, 0)?,
            EMR_SETTEXTCOLOR => self.text.color = RgbColor::from_colorref(read_u32(body, 0)?),
            EMR_SETBKCOLOR => {
                self.text.background = RgbColor::from_colorref(read_u32(body, 0)?);
            }
            EMR_EXTCREATEFONTINDIRECTW => {
                let (handle, font) = text::read_font(body)?;
                self.objects.insert(handle, EmfObject::Font(font));
            }
            EMR_EXTTEXTOUTW => {
                let paint = text::paint_text(
                    body,
                    &self.text,
                    self.current_point,
                    self.metrics,
                    &mut self.next_clip_id,
                )?;
                if let Some(([left, top, right, bottom], color)) = paint.background {
                    let corners = rectangle_corners(left, top, right, bottom);
                    self.emit_fill(&corners, color);
                }
                if let Some(markup) = paint.markup {
                    self.push_element(SvgElement::Text(markup));
                }
            }
            EMR_SAVEDC => self.saved_states.push(self.dc_state()),
            EMR_RESTOREDC => self.restore_dc(read_i32(body, 0)?),
            EMR_EOF => {}
            _ => {}
        }
        Some(())
    }

    fn dc_state(&self) -> DcState {
        DcState {
            brush: self.current_brush,
            pen: self.current_pen,
            font: self.text.font.clone(),
            align: self.text.align,
            background: self.text.background,
            fill_rule: self.fill_rule,
            current_point: self.current_point,
            mapping: self.mapping,
            world: self.world,
        }
    }

    /// `EMR_RESTOREDC`: `-n` returns to the state saved `n` SAVEDCs ago and
    /// drops the later ones. MS-EMF allows only negative values.
    fn restore_dc(&mut self, relative: i32) {
        let depth: usize = relative.unsigned_abs() as usize;
        if relative >= 0 || depth > self.saved_states.len() {
            return;
        }
        self.saved_states
            .truncate(self.saved_states.len() - depth + 1);
        let Some(state) = self.saved_states.pop() else {
            return;
        };
        self.current_brush = state.brush;
        self.current_pen = state.pen;
        self.text.font = state.font;
        self.text.align = state.align;
        self.text.background = state.background;
        self.fill_rule = state.fill_rule;
        self.current_point = state.current_point;
        self.mapping = state.mapping;
        self.world = state.world;
    }

    fn push_element(&mut self, element: SvgElement) {
        if self.world != IDENTITY {
            self.placement_unverified = true;
        }
        self.element_transforms.push(
            self.mapping
                .logical_to_device()
                .map(|mapping| compose(self.world, mapping)),
        );
        match self.paint_mapping {
            None => self.paint_mapping = Some(self.mapping),
            Some(mapping) if mapping != self.mapping => self.placement_unverified = true,
            Some(_) => {}
        }
        self.elements.push(element);
    }

    /// The picture box native PowerPoint maps onto the picture: the header
    /// frame carried into logical units by the mapping everything was painted
    /// under, as `[x, y, width, height]`.
    fn frame_box(&self) -> Option<[f64; 4]> {
        if self.placement_unverified {
            return None;
        }
        let [left, top, right, bottom] = self.frame_device?;
        let mapping = self.paint_mapping.unwrap_or(self.mapping);
        let (x0, y0) = mapping.device_to_logical(left, top)?;
        let (x1, y1) = mapping.device_to_logical(right, bottom)?;
        // A mirrored mapping would need a flip a viewBox cannot express.
        (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
    }

    /// `EMR_LINETO`: inside a path bracket it extends the path; outside one it
    /// strokes a segment from the current position with the selected pen.
    fn handle_line_to(&mut self, point: Point) {
        // A device context starts at (0, 0) until something moves it.
        let start = self.current_point.unwrap_or(Point { x: 0, y: 0 });
        self.current_point = Some(point);
        if let Some(path) = self.current_path.as_mut() {
            if path.is_empty() {
                append_move_to(path, start);
                self.current_path_points.push(start);
            }
            let _ = write!(path, " L {} {}", point.x, point.y);
            self.current_path_points.push(point);
            return;
        }

        self.emit_shape(&[start, point], None, false);
    }

    /// `EMR_BITBLT`. Without a source bitmap the raster operation paints the
    /// destination rectangle: the selected brush (`PATCOPY`), black or white.
    /// Bitmaps are not converted, so a blit carrying one is skipped and the
    /// rest of the picture still draws.
    fn handle_bitblt(&mut self, body: &[u8]) -> Option<()> {
        let x: i32 = read_i32(body, 16)?;
        let y: i32 = read_i32(body, 20)?;
        let width: i32 = read_i32(body, 24)?;
        let height: i32 = read_i32(body, 28)?;
        let rop: u32 = read_u32(body, 32)?;
        let bitmap_header_size: u32 = read_u32(body, 80).unwrap_or(0);
        let bitmap_size: u32 = read_u32(body, 88).unwrap_or(0);
        if bitmap_header_size != 0 || bitmap_size != 0 {
            // A blit with a source copies its bitmap onto the destination,
            // pixel for pixel.
            if combines_bitmap(rop) {
                let source = (read_i32(body, 36)?, read_i32(body, 40)?, width, height);
                let destination = [x, y, width, height];
                self.emit_bitmap(body, 76, destination, Some(source), false, 255, rop);
            } else {
                self.skipped_bitmap_records += 1;
            }
            return Some(());
        }

        let color = match rop {
            ROP_PATCOPY => self.current_fill(),
            ROP_BLACKNESS => Some(RgbColor::from_colorref(0x0000_0000)),
            ROP_WHITENESS => Some(RgbColor::from_colorref(0x00FF_FFFF)),
            _ => None,
        };
        if let Some(color) = color {
            let corners =
                rectangle_corners(x, y, x.saturating_add(width), y.saturating_add(height));
            self.emit_fill(&corners, color);
        }
        Some(())
    }

    /// `EMR_STRETCHBLT` and `EMR_ALPHABLEND`: a source bitmap stretched onto
    /// the destination rectangle. A stretch blit draws only a plain copy
    /// (`SRCCOPY`); an alpha blend draws its bitmap's own alpha, scaled by
    /// the blend's constant alpha.
    fn handle_stretch_blt(&mut self, record_type: u32, body: &[u8]) -> Option<()> {
        let destination = [
            read_i32(body, 16)?,
            read_i32(body, 20)?,
            read_i32(body, 24)?,
            read_i32(body, 28)?,
        ];
        let blend: u32 = read_u32(body, 32)?;
        let source = (
            read_i32(body, 36)?,
            read_i32(body, 40)?,
            read_i32(body, 92)?,
            read_i32(body, 96)?,
        );
        let (per_pixel_alpha, constant_alpha, rop) = if record_type == EMR_ALPHABLEND {
            // BLENDFUNCTION: BlendOp, BlendFlags, SourceConstantAlpha,
            // AlphaFormat.
            let bytes = blend.to_le_bytes();
            (bytes[3] & AC_SRC_ALPHA != 0, bytes[2], ROP_SRCCOPY)
        } else if combines_bitmap(blend) {
            (false, 255, blend)
        } else {
            self.skipped_bitmap_records += 1;
            return Some(());
        };
        if read_u32(body, 80).unwrap_or(0) == 0 {
            return Some(());
        }
        self.emit_bitmap(
            body,
            76,
            destination,
            Some(source),
            per_pixel_alpha,
            constant_alpha,
            rop,
        );
        Some(())
    }

    /// `EMR_STRETCHDIBITS`: a bitmap stretched onto the destination
    /// rectangle, its source rectangle counted from the bitmap's bottom-left
    /// as a bottom-up DIB's rows are.
    fn handle_stretch_dibits(&mut self, body: &[u8]) -> Option<()> {
        let (x, y) = (read_i32(body, 16)?, read_i32(body, 20)?);
        let (source_x, source_y) = (read_i32(body, 24)?, read_i32(body, 28)?);
        let (source_width, source_height) = (read_i32(body, 32)?, read_i32(body, 36)?);
        let rop: u32 = read_u32(body, 60)?;
        let (width, height) = (read_i32(body, 64)?, read_i32(body, 68)?);
        if !combines_bitmap(rop) {
            self.skipped_bitmap_records += 1;
            return Some(());
        }
        let bitmap_height: i32 = read_u32(body, 40)
            .and_then(|bmi| body.get(bmi.checked_sub(8)? as usize + 8..)?.get(..4))
            .map(|bytes| i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            .unwrap_or(0);
        // A bottom-up bitmap (positive height) counts `ySrc` from its bottom.
        // The fields come from the file: saturate rather than overflow.
        let top = if bitmap_height > 0 {
            bitmap_height
                .saturating_sub(source_y)
                .saturating_sub(source_height)
        } else {
            source_y
        };
        self.emit_bitmap_at(
            body,
            [40, 44, 48, 52],
            [x, y, width, height],
            Some((source_x, top, source_width, source_height)),
            false,
            255,
            rop,
        );
        Some(())
    }

    /// GDI paints a transparent bitmap with two blits onto one rectangle: a
    /// mask ORed on (white where the picture shows) and the picture ANDed
    /// on, or a mask ANDed on (black where it shows) and the picture ORed
    /// on. The first is held; the second gives the picture its mask as
    /// alpha. A blit without a partner stays skipped.
    fn pair_mask_blit(
        &mut self,
        destination: [i32; 4],
        rop: u32,
        image: image::RgbaImage,
    ) -> Option<image::RgbaImage> {
        match self.pending_mask_blit.take() {
            Some(first) if first.destination == destination && first.rop != rop => {
                // The first blit was counted as skipped when it was held.
                self.skipped_bitmap_records -= 1;
                let shows_where_white = first.rop == ROP_SRCPAINT;
                Some(bitmap::masked(image, &first.image, shows_where_white))
            }
            _ => {
                self.pending_mask_blit = Some(PendingMaskBlit {
                    destination,
                    rop,
                    image,
                });
                None
            }
        }
    }

    /// [`Self::emit_bitmap_at`] for the blit records, whose `offBmiSrc`,
    /// `cbBmiSrc`, `offBitsSrc` and `cbBitsSrc` follow one another from
    /// `fields` in the body.
    #[allow(clippy::too_many_arguments)]
    fn emit_bitmap(
        &mut self,
        body: &[u8],
        fields: usize,
        destination: [i32; 4],
        source: Option<(i32, i32, i32, i32)>,
        per_pixel_alpha: bool,
        constant_alpha: u8,
        rop: u32,
    ) {
        self.emit_bitmap_at(
            body,
            [fields, fields + 4, fields + 8, fields + 12],
            destination,
            source,
            per_pixel_alpha,
            constant_alpha,
            rop,
        );
    }

    /// Paint the bitmap whose location the body holds at `fields`
    /// (`offBmiSrc`, `cbBmiSrc`, `offBitsSrc`, `cbBitsSrc`, offsets counted
    /// from the record's start) over the destination `[x, y, width,
    /// height]`, as the raster operation `rop` says. A bitmap that cannot be
    /// read is skipped.
    #[allow(clippy::too_many_arguments)]
    fn emit_bitmap_at(
        &mut self,
        body: &[u8],
        fields: [usize; 4],
        destination: [i32; 4],
        source: Option<(i32, i32, i32, i32)>,
        per_pixel_alpha: bool,
        constant_alpha: u8,
        rop: u32,
    ) {
        let read = |at: usize| read_u32(body, at).map(|value| value as usize);
        let dib = (|| {
            Some(bitmap::DibSource {
                bmi_offset: read(fields[0])?.checked_sub(8)?,
                bmi_size: read(fields[1])?,
                bits_offset: read(fields[2])?.checked_sub(8)?,
                bits_size: read(fields[3])?,
                source,
                per_pixel_alpha,
                constant_alpha,
            })
        })();
        let [x, y, width, height] = destination;
        let image = dib
            .and_then(|dib| bitmap::decode_dib(body, &dib))
            .and_then(|image| {
                if rop == ROP_SRCCOPY {
                    Some(image)
                } else {
                    self.pair_mask_blit(destination, rop, image)
                }
            });
        let Some(uri) = image.as_ref().and_then(bitmap::data_uri) else {
            self.skipped_bitmap_records += 1;
            return;
        };
        if width == 0 || height == 0 {
            return;
        }
        let (x1, y1) = (x.saturating_add(width), y.saturating_add(height));
        self.bounds.include_points(&rectangle_corners(
            x.min(x1),
            y.min(y1),
            x.max(x1),
            y.max(y1),
        ));
        // A negative extent mirrors the bitmap about its destination.
        let flip = match (width < 0, height < 0) {
            (false, false) => String::new(),
            (mirror_x, mirror_y) => format!(
                " transform=\"translate({} {}) scale({} {})\"",
                // Two `i32`s from the file: their sum needs 64 bits.
                if mirror_x {
                    i64::from(x.min(x1)) + i64::from(x.max(x1))
                } else {
                    0
                },
                if mirror_y {
                    i64::from(y.min(y1)) + i64::from(y.max(y1))
                } else {
                    0
                },
                if mirror_x { -1 } else { 1 },
                if mirror_y { -1 } else { 1 },
            ),
        };
        self.push_element(SvgElement::Image(format!(
            "  <image x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\"{flip} href=\"{uri}\"/>\n",
            x.min(x1),
            y.min(y1),
            width.unsigned_abs(),
            height.unsigned_abs(),
        )));
    }

    fn emit_fill(&mut self, points: &[Point], color: RgbColor) {
        self.bounds.include_points(points);
        self.push_element(SvgElement::Path(SvgPathElement {
            data: polygon_data(points, true),
            fill: Some(color),
            stroke: None,
            stroke_width: None,
            fill_rule: self.fill_rule,
        }));
    }

    /// Paint `points` with `fill` and the selected pen; skip it when neither paints.
    fn emit_shape(&mut self, points: &[Point], fill: Option<RgbColor>, close_path: bool) {
        let stroke: Option<RgbColor> = self.current_stroke_color();
        if fill.is_none() && stroke.is_none() {
            return;
        }
        self.bounds.include_points(points);
        self.push_element(SvgElement::Path(SvgPathElement {
            data: polygon_data(points, close_path),
            fill,
            stroke,
            stroke_width: self.current_stroke_width(),
            fill_rule: self.fill_rule,
        }));
    }

    fn resolve_object(&self, handle: u32) -> Option<EmfObject> {
        if let Some(object) = self.objects.get(&handle).cloned() {
            return Some(object);
        }

        let solid_brush = |colorref: u32| {
            Some(EmfObject::Brush(BrushStyle::Solid(
                RgbColor::from_colorref(colorref),
            )))
        };
        let solid_pen = |colorref: u32| {
            Some(EmfObject::Pen(PenStyle::Solid {
                color: RgbColor::from_colorref(colorref),
                width: 1,
            }))
        };
        // MS-WMF StockObject values.
        match handle {
            0x8000_0000 => solid_brush(0x00FF_FFFF),
            0x8000_0001 => solid_brush(0x00C0_C0C0),
            0x8000_0002 => solid_brush(0x0080_8080),
            0x8000_0003 => solid_brush(0x0040_4040),
            0x8000_0004 => solid_brush(0x0000_0000),
            NULL_BRUSH_STOCK_OBJECT => Some(EmfObject::Brush(BrushStyle::Null)),
            0x8000_0006 => solid_pen(0x00FF_FFFF),
            0x8000_0007 => solid_pen(0x0000_0000),
            NULL_PEN_STOCK_OBJECT => Some(EmfObject::Pen(PenStyle::Null)),
            _ => None,
        }
    }

    fn handle_polybezier_to16(&mut self, body: &[u8]) -> Option<()> {
        let point_count: usize = read_u32(body, 16)? as usize;
        let points: Vec<Point> = parse_points16(body, 20, point_count)?;
        if points.is_empty() {
            return Some(());
        }

        let path = self.current_path.as_mut()?;
        if path.is_empty() {
            let start = self.current_point.unwrap_or(points[0]);
            append_move_to(path, start);
            self.current_path_points.push(start);
            self.current_point = Some(start);
        }

        let mut chunk_start: usize = 0;
        while chunk_start + 2 < points.len() {
            let control1 = points[chunk_start];
            let control2 = points[chunk_start + 1];
            let end_point = points[chunk_start + 2];
            let _ = write!(
                path,
                " C {} {} {} {} {} {}",
                control1.x, control1.y, control2.x, control2.y, end_point.x, end_point.y
            );
            self.current_path_points
                .extend_from_slice(&[control1, control2, end_point]);
            self.current_point = Some(end_point);
            chunk_start += 3;
        }

        Some(())
    }

    fn handle_polygon16(&mut self, body: &[u8]) -> Option<()> {
        let points: Vec<Point> = parse_points16(body, 20, read_u32(body, 16)? as usize)?;
        self.emit_poly_path(&points, true);
        Some(())
    }

    fn handle_polyline16(&mut self, body: &[u8]) -> Option<()> {
        let points: Vec<Point> = parse_points16(body, 20, read_u32(body, 16)? as usize)?;
        self.emit_poly_path(&points, false);
        Some(())
    }

    fn handle_poly_shape16(&mut self, body: &[u8], is_polygon: bool) -> Option<()> {
        let polygon_count: usize = read_u32(body, 16)? as usize;
        let point_count: usize = read_u32(body, 20)? as usize;
        let counts_offset: usize = 24;
        if !holds_items(body, counts_offset, polygon_count) {
            return None;
        }
        let mut counts = Vec::with_capacity(polygon_count);
        for index in 0..polygon_count {
            counts.push(read_u32(body, counts_offset + index * 4)? as usize);
        }

        let points_offset: usize = counts_offset + polygon_count * 4;
        let points: Vec<Point> = parse_points16(body, points_offset, point_count)?;
        let mut point_index: usize = 0;

        for count in counts {
            let next_index: usize = point_index.checked_add(count)?;
            let polygon_points: &[Point] = points.get(point_index..next_index)?;
            self.emit_poly_path(polygon_points, is_polygon);
            point_index = next_index;
        }

        Some(())
    }

    fn emit_poly_path(&mut self, points: &[Point], close_path: bool) {
        if points.is_empty() {
            return;
        }

        let fill: Option<RgbColor> = if close_path {
            self.current_fill()
        } else {
            None
        };
        self.emit_shape(points, fill, close_path);
    }

    fn flush_path(&mut self, stroke_only: bool) {
        let Some(path) = self.current_path.take() else {
            return;
        };
        if path.is_empty() {
            self.current_path_points.clear();
            return;
        }

        let fill: Option<RgbColor> = if stroke_only {
            None
        } else {
            self.current_fill()
        };
        let stroke: Option<RgbColor> = if stroke_only {
            self.current_stroke_color()
        } else {
            None
        };
        let stroke_width: Option<i32> = if stroke_only {
            self.current_stroke_width()
        } else {
            None
        };
        if fill.is_none() && stroke.is_none() {
            self.current_path_points.clear();
            return;
        }

        self.bounds.include_points(&self.current_path_points);
        self.push_element(SvgElement::Path(SvgPathElement {
            data: path,
            fill,
            stroke,
            stroke_width,
            fill_rule: self.fill_rule,
        }));
        // Painting a path leaves the current position where the path ended.
        self.current_path_points.clear();
    }

    fn current_fill(&self) -> Option<RgbColor> {
        match self.current_brush {
            Some(BrushStyle::Solid(color)) => Some(color),
            _ => None,
        }
    }

    fn current_stroke_color(&self) -> Option<RgbColor> {
        match self.current_pen {
            Some(PenStyle::Solid { color, .. }) => Some(color),
            _ => None,
        }
    }

    fn current_stroke_width(&self) -> Option<i32> {
        match self.current_pen {
            Some(PenStyle::Solid { width, .. }) => Some(width.max(1)),
            _ => None,
        }
    }

    fn finish(mut self) -> Option<Vec<u8>> {
        let text_records: usize = self
            .elements
            .iter()
            .filter(|element| matches!(element, SvgElement::Text(_)))
            .count();
        // A picture that paints text is placed the way native PowerPoint
        // places it: its header frame fills the picture box. Text then sits
        // where the metafile put it whatever the drawing around it covers.
        // TODO(#2504): drawings without text keep the drawn-bounds
        // box; frame placement for them was not checked against native exports.
        let frame: Option<[f64; 4]> = if text_records > 0 {
            self.frame_box()
        } else {
            None
        };
        // Painted under a world transform or more than one mapping, the
        // picture is drawn in device units, each element through the
        // transform it was painted under, and the header frame, already in
        // device units, fills the picture box as before (issue #2504).
        let device_frame: Option<[f64; 4]> = if text_records > 0 && frame.is_none() {
            self.device_frame_box()
        } else {
            None
        };
        if text_records > 0 && frame.is_none() && device_frame.is_none() {
            // Under a map mode whose placement was not measured, text would
            // land in a box guessed from the drawing; keep the drawing alone.
            self.elements
                .retain(|element| !matches!(element, SvgElement::Text(_)));
        }
        tracing::debug!(
            elements = self.elements.len(),
            text_records,
            placed_by_frame = frame.is_some(),
            skipped_bitmap_records = self.skipped_bitmap_records,
            has_bounds = !self.bounds.is_empty,
            "EMF converted to SVG"
        );
        if self.elements.is_empty() {
            return None;
        }
        let view_box: [String; 4] = match frame.or(device_frame) {
            Some(frame) => frame.map(format_number),
            None if self.bounds.is_empty => return None,
            None => [
                self.bounds.min_x.to_string(),
                self.bounds.min_y.to_string(),
                (self.bounds.max_x - self.bounds.min_x).max(1).to_string(),
                (self.bounds.max_y - self.bounds.min_y).max(1).to_string(),
            ],
        };

        let mut svg = String::new();
        let _ = writeln!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\">",
            view_box[0], view_box[1], view_box[2], view_box[3]
        );
        let transforms: Vec<Option<Matrix>> = if device_frame.is_some() {
            std::mem::take(&mut self.element_transforms)
        } else {
            Vec::new()
        };
        for (index, element) in self.elements.into_iter().enumerate() {
            let transform: Option<Matrix> = transforms
                .get(index)
                .copied()
                .flatten()
                .filter(|transform| *transform != IDENTITY);
            if let Some(matrix) = transform {
                let _ = writeln!(
                    svg,
                    "<g transform=\"matrix({})\">",
                    matrix.map(format_number).join(" ")
                );
            }
            match element {
                SvgElement::Path(path) => write_path(&mut svg, &path),
                SvgElement::Text(markup) | SvgElement::Image(markup) => svg.push_str(&markup),
            }
            if transform.is_some() {
                svg.push_str("</g>\n");
            }
        }
        svg.push_str("</svg>\n");
        Some(svg.into_bytes())
    }

    /// The header frame in device units as a view box, for a picture whose
    /// every element has a device transform; `None` otherwise.
    fn device_frame_box(&self) -> Option<[f64; 4]> {
        if self.element_transforms.iter().any(Option::is_none) {
            return None;
        }
        let [left, top, right, bottom] = self.frame_device?;
        (right > left && bottom > top).then_some([left, top, right - left, bottom - top])
    }
}

/// Whether a blit with raster operation `rop` paints its bitmap: a plain
/// copy, or half of a masked pair ([`EmfSvgConverter::pair_mask_blit`]).
fn combines_bitmap(rop: u32) -> bool {
    matches!(rop, ROP_SRCCOPY | ROP_SRCPAINT | ROP_SRCAND)
}

/// Write one path element.
fn write_path(svg: &mut String, element: &SvgPathElement) {
    svg.push_str("  <path d=\"");
    svg.push_str(&element.data);
    svg.push('"');
    match element.fill {
        Some(fill) => {
            let _ = write!(svg, " fill=\"{}\"", fill.as_svg_hex());
            if matches!(element.fill_rule, FillRule::EvenOdd) {
                svg.push_str(" fill-rule=\"evenodd\"");
            }
        }
        None => svg.push_str(" fill=\"none\""),
    }
    if let Some(stroke) = element.stroke {
        let _ = write!(svg, " stroke=\"{}\"", stroke.as_svg_hex());
        let _ = write!(
            svg,
            " stroke-width=\"{}\"",
            element.stroke_width.unwrap_or(1)
        );
    }
    svg.push_str("/>\n");
}

/// The header's `rclFrame` (0.01 mm) in device units, with the right and
/// bottom edges one device unit out. The reference device's size comes from
/// `szlMicrometers` when the header carries it, else from `szlMillimeters`.
/// Native PowerPoint maps exactly this box onto the picture (within 1e-4 pt
/// on MM_TEXT probes with a window origin, an MM_ANISOTROPIC probe whose
/// header ratio is not 96 dpi, and a MathType EMF whose micrometres disagree
/// with its millimetres, issue #2497).
fn header_frame_device(body: &[u8]) -> Option<[f64; 4]> {
    let frame = [
        read_i32(body, 16)?,
        read_i32(body, 20)?,
        read_i32(body, 24)?,
        read_i32(body, 28)?,
    ];
    let device = read_pair(body.get(64..)?)?;
    let micrometers = header_micrometers(body).or_else(|| {
        let (x, y) = read_pair(body.get(72..)?)?;
        Some((f64::from(x) * 1000.0, f64::from(y) * 1000.0))
    })?;
    if device.0 <= 0
        || device.1 <= 0
        || micrometers.0 <= 0.0
        || micrometers.1 <= 0.0
        || frame[2] <= frame[0]
        || frame[3] <= frame[1]
    {
        return None;
    }
    // rclFrame counts 0.01 mm, ten micrometres.
    let scale_x: f64 = f64::from(device.0) * 10.0 / micrometers.0;
    let scale_y: f64 = f64::from(device.1) * 10.0 / micrometers.1;
    Some([
        f64::from(frame[0]) * scale_x,
        f64::from(frame[1]) * scale_y,
        f64::from(frame[2]) * scale_x + 1.0,
        f64::from(frame[3]) * scale_y + 1.0,
    ])
}

/// `szlMicrometers` of a header carrying MS-EMF's second header extension:
/// a 108-byte header whose description, if any, starts after it.
fn header_micrometers(body: &[u8]) -> Option<(f64, f64)> {
    const EXTENSION_2_END: u32 = 108;
    let description_chars = read_u32(body, 52)?;
    let description_offset = read_u32(body, 56)?;
    let record_size = u32::try_from(body.len()).ok()?.checked_add(8)?;
    if record_size < EXTENSION_2_END
        || (description_chars != 0 && description_offset < EXTENSION_2_END)
    {
        return None;
    }
    let (x, y) = read_pair(body.get(92..)?)?;
    (x > 0 && y > 0).then(|| (f64::from(x), f64::from(y)))
}

/// Whether an `XForm` (six `f32`s) is the identity.
/// An `XFORM` (six little-endian `f32`s) as a [`Matrix`].
fn read_xform(body: &[u8]) -> Option<Matrix> {
    let mut values: Matrix = IDENTITY;
    for (index, value) in values.iter_mut().enumerate() {
        let raw: f32 = f32::from_le_bytes(body.get(index * 4..index * 4 + 4)?.try_into().ok()?);
        *value = f64::from(raw);
    }
    values
        .iter()
        .all(|value| value.is_finite())
        .then_some(values)
}

fn read_pair(body: &[u8]) -> Option<(i32, i32)> {
    Some((read_i32(body, 0)?, read_i32(body, 4)?))
}

/// A coordinate for SVG markup: whole numbers bare, others to 1/1000 unit.
fn format_number(value: f64) -> String {
    let rounded: f64 = (value * 1000.0).round() / 1000.0;
    if rounded.fract() == 0.0 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded}")
    }
}

fn rectangle_corners(left: i32, top: i32, right: i32, bottom: i32) -> [Point; 4] {
    [
        Point { x: left, y: top },
        Point { x: right, y: top },
        Point {
            x: right,
            y: bottom,
        },
        Point { x: left, y: bottom },
    ]
}

fn polygon_data(points: &[Point], close_path: bool) -> String {
    let mut data = String::new();
    let Some((first, rest)) = points.split_first() else {
        return data;
    };
    append_move_to(&mut data, *first);
    for point in rest {
        let _ = write!(data, " L {} {}", point.x, point.y);
    }
    if close_path {
        data.push_str(" Z");
    }
    data
}

fn append_move_to(out: &mut String, point: Point) {
    if !out.is_empty() {
        out.push(' ');
    }
    let _ = write!(out, "M {} {}", point.x, point.y);
}

/// Whether `data` holds `count` four-byte items from `offset` on, checked
/// before room for the count a record states is set aside.
fn holds_items(data: &[u8], offset: usize, count: usize) -> bool {
    data.len().saturating_sub(offset) / 4 >= count
}

fn parse_points16(data: &[u8], offset: usize, count: usize) -> Option<Vec<Point>> {
    if !holds_items(data, offset, count) {
        return None;
    }
    let mut points = Vec::with_capacity(count);
    for index in 0..count {
        let point_offset: usize = offset.checked_add(index.checked_mul(4)?)?;
        points.push(Point {
            x: read_i16(data, point_offset)? as i32,
            y: read_i16(data, point_offset + 2)? as i32,
        });
    }
    Some(points)
}

fn read_u32(data: &[u8], offset: usize) -> Option<u32> {
    let bytes: [u8; 4] = data.get(offset..offset + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn read_i32(data: &[u8], offset: usize) -> Option<i32> {
    let bytes: [u8; 4] = data.get(offset..offset + 4)?.try_into().ok()?;
    Some(i32::from_le_bytes(bytes))
}

fn read_i16(data: &[u8], offset: usize) -> Option<i16> {
    let bytes: [u8; 2] = data.get(offset..offset + 2)?.try_into().ok()?;
    Some(i16::from_le_bytes(bytes))
}

/// Line metrics of a face, in em, that seat EMF text.
#[derive(Clone, Copy, Debug)]
pub(super) struct FaceMetrics {
    pub(super) ascent_with_gap_em: f64,
    pub(super) line_gap_em: f64,
}

pub(super) fn convert_emf_to_svg(data: &[u8]) -> Option<Vec<u8>> {
    EmfSvgConverter::convert(data, system_face_metrics)
}

/// Seat text on the face's `hhea` ascender plus line gap, the split Word's
/// line box also uses, resolved through the same substitute chain.
fn system_face_metrics(family: &str) -> Option<FaceMetrics> {
    let (ascent_with_gap_em, _, _) = crate::render::pdf::font_line_metrics_em(family)?;
    let line_gap_em: f64 = crate::render::pdf::font_line_gap_em(family).unwrap_or(0.0);
    Some(FaceMetrics {
        ascent_with_gap_em,
        line_gap_em,
    })
}

#[cfg(test)]
pub(super) fn convert_emf_to_svg_with_metrics(
    data: &[u8],
    metrics: fn(&str) -> Option<FaceMetrics>,
) -> Option<Vec<u8>> {
    EmfSvgConverter::convert(data, metrics)
}

#[cfg(test)]
#[path = "pptx_emf_tests.rs"]
mod tests;
