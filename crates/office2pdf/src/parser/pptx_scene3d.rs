//! Shapes seen through an `a:scene3d` camera.
//!
//! The shape stands in the plane z = 0 about its own centre and is extruded
//! away from the viewer. A preset camera turns it (`Rz(rev)·Rx(lat)·Ry(-lon)`)
//! and projects it: straight on, sheared, or in perspective. The shape's own
//! `a:xfrm/@rot` then turns the projected picture. Every constant below was
//! read off PowerPoint exports of each preset camera and light rig.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::effects::wrap_in_effects;
use super::lighting::{Rows, lighting, material, turn_rows};
use super::*;
use crate::ir::{
    Bevel, BevelShape, Depth, Direction, Effects, Lighting, Material, ProjectedElement,
    ProjectionPivot, Relief, Shade, Subpath,
};
use crate::parser::xml_util::{get_attr_i64, get_attr_str};

type Point = (f64, f64);

/// Distance of a perspective camera is this over `tan(fov / 2)`, in points,
/// whatever the slide's size.
const PERSPECTIVE_REACH: f64 = 450.0;
/// The legacy perspective cameras stand 10 inches away.
const LEGACY_DISTANCE: f64 = 720.0;
/// How far outside the shape's corner a legacy camera's vanishing point lies.
const LEGACY_VANISHING_MARGIN: f64 = 100.0;
/// The nearest a point may come to the camera, as a share of its distance.
const NEAREST_SHARE: f64 = 0.02;
/// Past this an extrusion is no longer drawn longer (100 inches).
const LONGEST_DEPTH: f64 = 7200.0;
/// An outline with more edges than this casts no sides.
const MAX_SIDE_EDGES: usize = 4000;
/// How much of a shape of translucent powder shows.
const POWDER_OPACITY: f64 = 0.72;
/// How wide a letter is on average, over its size.
const MEAN_LETTER_EM: f64 = 0.5;
const CURVE_STEPS: usize = 24;

/// How far a rig that states no `a:rot` is turned, by its `a:lightRig/@dir`.
fn side_turn_deg(side: &str) -> f64 {
    match side {
        "tr" => 45.0,
        "r" => 90.0,
        "br" => 135.0,
        "b" => 180.0,
        "bl" => 225.0,
        "l" => 270.0,
        "tl" => 315.0,
        _ => 0.0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Lens {
    Straight,
    /// Points behind the shape shift by this much per point of depth.
    Oblique(f64, f64),
    /// Field of view in degrees.
    Perspective(f64),
    /// Vanishing towards a point beyond this corner of the shape.
    Vanishing(f64, f64),
}

/// `a:scene3d` and `a:sp3d`, as far as they are drawn.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Scene3d {
    lens: Lens,
    /// Latitude, longitude and revolution in degrees.
    turn: (f64, f64, f64),
    zoom: f64,
    /// A legacy camera takes its lights along.
    carries_lights: bool,
    rig: Option<String>,
    rig_turn: (f64, f64, f64),
    material: Material,
    /// The material lets what lies behind the shape through.
    see_through: bool,
    bevel: Option<Bevel>,
    /// How far in front of the slide the shape stands.
    lift: f64,
    depth: f64,
    depth_color: Option<Color>,
    contour_width: f64,
    contour_color: Option<Color>,
    wireframe: bool,
}

impl Default for Scene3d {
    fn default() -> Self {
        Self {
            lens: Lens::Straight,
            turn: (0.0, 0.0, 0.0),
            zoom: 1.0,
            carries_lights: false,
            rig: None,
            rig_turn: (0.0, 0.0, 0.0),
            material: Material::default(),
            see_through: false,
            bevel: None,
            lift: 0.0,
            depth: 0.0,
            depth_color: None,
            contour_width: 0.0,
            contour_color: None,
            wireframe: false,
        }
    }
}

/// The lens and the turn a preset camera starts from.
fn preset_camera(name: &str) -> (Lens, (f64, f64, f64)) {
    let slant = |x: f64, y: f64, share: f64| {
        let reach: f64 = if x != 0.0 && y != 0.0 {
            share * std::f64::consts::FRAC_1_SQRT_2
        } else {
            share
        };
        Lens::Oblique(x * reach, y * reach)
    };
    let direction = |suffix: &str| -> Point {
        let x: f64 = if suffix.ends_with("Left") {
            -1.0
        } else if suffix.ends_with("Right") {
            1.0
        } else {
            0.0
        };
        let y: f64 = if suffix.starts_with("Top") {
            1.0
        } else if suffix.starts_with("Bottom") {
            -1.0
        } else {
            0.0
        };
        (x, y)
    };
    let upright: (f64, f64, f64) = (0.0, 0.0, 0.0);
    if let Some(suffix) = name.strip_prefix("legacyOblique") {
        let (x, y) = direction(suffix);
        return (slant(x, y, 0.5), upright);
    }
    if let Some(suffix) = name.strip_prefix("oblique") {
        let (x, y) = direction(suffix);
        return (slant(x, y, 0.3), upright);
    }
    if let Some(suffix) = name.strip_prefix("legacyPerspective") {
        let (x, y) = direction(suffix);
        return (Lens::Vanishing(x, y), upright);
    }
    let turn: (f64, f64, f64) = match name {
        "isometricTopUp" => (324.6, 314.7, 60.2),
        "isometricTopDown" => (324.6, 45.3, 299.8),
        "isometricBottomUp" => (35.4, 45.3, 60.2),
        "isometricBottomDown" => (35.4, 314.7, 299.8),
        "isometricLeftUp" => (325.0, 45.0, 0.0),
        "isometricLeftDown" => (35.0, 45.0, 0.0),
        "isometricRightUp" => (35.0, 315.0, 0.0),
        "isometricRightDown" => (325.0, 315.0, 0.0),
        "isometricOffAxis1Left" => (18.0, 64.0, 0.0),
        "isometricOffAxis1Right" => (18.0, 334.0, 0.0),
        "isometricOffAxis1Top" => (301.3, 306.5, 57.6),
        "isometricOffAxis2Left" => (18.0, 26.0, 0.0),
        "isometricOffAxis2Right" => (18.0, 296.0, 0.0),
        "isometricOffAxis2Top" => (301.3, 53.5, 302.4),
        "isometricOffAxis3Left" => (342.0, 64.0, 0.0),
        "isometricOffAxis3Right" => (342.0, 334.0, 0.0),
        "isometricOffAxis3Bottom" => (58.7, 306.5, 302.4),
        "isometricOffAxis4Left" => (342.0, 26.0, 0.0),
        "isometricOffAxis4Right" => (342.0, 296.0, 0.0),
        "isometricOffAxis4Bottom" => (58.7, 53.5, 57.6),
        "perspectiveLeft" => (0.0, 20.0, 0.0),
        "perspectiveRight" => (0.0, 340.0, 0.0),
        "perspectiveAbove" => (340.0, 0.0, 0.0),
        "perspectiveBelow" => (20.0, 0.0, 0.0),
        "perspectiveAboveLeftFacing" => (39.3, 14.3, 341.1),
        "perspectiveAboveRightFacing" => (39.3, 345.7, 18.9),
        "perspectiveContrastingLeftFacing" => (10.4, 43.9, 356.4),
        "perspectiveContrastingRightFacing" => (10.4, 316.1, 3.6),
        "perspectiveHeroicLeftFacing" => (349.0, 14.3, 2.6),
        "perspectiveHeroicRightFacing" => (349.0, 345.7, 357.4),
        "perspectiveHeroicExtremeLeftFacing" => (8.1, 34.5, 357.1),
        "perspectiveHeroicExtremeRightFacing" => (8.1, 325.5, 2.9),
        "perspectiveRelaxed" => (309.6, 0.0, 0.0),
        "perspectiveRelaxedModerately" => (324.8, 0.0, 0.0),
        _ => upright,
    };
    let lens: Lens = if name.contains("HeroicExtreme") {
        Lens::Perspective(80.0)
    } else if name.starts_with("perspective") {
        Lens::Perspective(45.0)
    } else {
        Lens::Straight
    };
    (lens, turn)
}

impl Scene3d {
    /// Read `<a:scene3d>`, whose start tag has just been read.
    pub(super) fn read_scene(&mut self, reader: &mut Reader<&[u8]>) {
        let mut in_camera: bool = false;
        let mut in_rig: bool = false;
        loop {
            let event = reader.read_event();
            let is_start: bool = matches!(event, Ok(Event::Start(_)));
            match event {
                Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                    match e.local_name().as_ref() {
                        b"camera" => {
                            in_camera = is_start;
                            self.read_camera(e);
                        }
                        b"rot" if in_camera || in_rig => {
                            let degrees = |key: &[u8]| {
                                (get_attr_i64(e, key).unwrap_or(0) as f64 / 60_000.0)
                                    .rem_euclid(360.0)
                            };
                            let turn = (degrees(b"lat"), degrees(b"lon"), degrees(b"rev"));
                            if in_camera {
                                self.turn = turn;
                            } else {
                                self.rig_turn = turn;
                            }
                        }
                        b"lightRig" => {
                            in_rig = is_start;
                            self.rig = Some(get_attr_str(e, b"rig").unwrap_or_default());
                            let side = get_attr_str(e, b"dir").unwrap_or_default();
                            self.rig_turn = (0.0, 0.0, side_turn_deg(&side));
                        }
                        _ => {}
                    }
                }
                Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                    b"camera" => in_camera = false,
                    b"lightRig" => in_rig = false,
                    b"scene3d" => return,
                    _ => {}
                },
                Ok(Event::Eof) | Err(_) => return,
                _ => {}
            }
        }
    }

    fn read_camera(&mut self, element: &BytesStart<'_>) {
        let preset: String = get_attr_str(element, b"prst").unwrap_or_default();
        let (lens, turn) = preset_camera(&preset);
        self.carries_lights = preset.starts_with("legacy");
        self.lens = lens;
        self.turn = turn;
        if let (Lens::Perspective(_), Some(fov)) = (lens, get_attr_i64(element, b"fov")) {
            self.lens = Lens::Perspective((fov as f64 / 60_000.0).clamp(1.0, 170.0));
        }
        if let Some(zoom) = get_attr_i64(element, b"zoom") {
            self.zoom = (zoom as f64 / 100_000.0).clamp(0.01, 100.0);
        }
    }

    /// Read the attributes of `<a:sp3d>`.
    pub(super) fn read_solid(&mut self, element: &BytesStart<'_>) {
        let points = |key: &[u8]| emu_to_pt(get_attr_i64(element, key).unwrap_or(0));
        self.lift = points(b"z").clamp(-LONGEST_DEPTH, LONGEST_DEPTH);
        self.depth = points(b"extrusionH").clamp(0.0, LONGEST_DEPTH);
        self.contour_width = points(b"contourW").clamp(0.0, LONGEST_DEPTH);
        let preset: String = get_attr_str(element, b"prstMaterial").unwrap_or_default();
        self.wireframe = preset == "legacyWireframe";
        self.material = material(&preset);
        self.see_through = preset == "translucentPowder";
    }

    fn read_bevel(&mut self, element: &BytesStart<'_>) {
        // What PowerPoint takes for a size left out.
        const DEFAULT_SIZE: i64 = 76_200;
        let points = |key: &[u8]| {
            emu_to_pt(get_attr_i64(element, key).unwrap_or(DEFAULT_SIZE)).clamp(0.0, LONGEST_DEPTH)
        };
        let shape: Option<BevelShape> = match get_attr_str(element, b"prst") {
            Some(preset) => BevelShape::from_preset(&preset),
            None => Some(BevelShape::default()),
        };
        let (width, height) = (points(b"w"), points(b"h"));
        self.bevel = shape
            .filter(|_| width > 0.0 && height > 0.0)
            .map(|shape| Bevel {
                width,
                height,
                shape,
            });
    }

    /// Read the bevel and the colours inside `<a:sp3d>`, whose start tag has
    /// been read.
    pub(super) fn read_solid_colors(
        &mut self,
        reader: &mut Reader<&[u8]>,
        theme: &ThemeData,
        color_map: &ColorMapData,
    ) {
        let mut in_depth_color: bool = false;
        let mut in_contour_color: bool = false;
        loop {
            let color: Option<Color> = match reader.read_event() {
                Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                    b"bevelT" => {
                        self.read_bevel(e);
                        None
                    }
                    b"extrusionClr" => {
                        in_depth_color = true;
                        None
                    }
                    b"contourClr" => {
                        in_contour_color = true;
                        None
                    }
                    _ if in_depth_color || in_contour_color => {
                        parse_color_from_start(reader, e, theme, color_map).color
                    }
                    _ => None,
                },
                Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"bevelT" => {
                    self.read_bevel(e);
                    None
                }
                Ok(Event::Empty(ref e)) if in_depth_color || in_contour_color => {
                    parse_color_from_empty(e, theme, color_map).color
                }
                Ok(Event::End(ref e)) => {
                    match e.local_name().as_ref() {
                        b"extrusionClr" => in_depth_color = false,
                        b"contourClr" => in_contour_color = false,
                        b"sp3d" => return,
                        _ => {}
                    }
                    None
                }
                Ok(Event::Eof) | Err(_) => return,
                _ => None,
            };
            if color.is_some() {
                if in_depth_color {
                    self.depth_color = color;
                } else {
                    self.contour_color = color;
                }
            }
        }
    }

    /// The solid this describes, before the camera and the lights of `view`.
    pub(super) fn seen_as(self, view: &Scene3d) -> Scene3d {
        Scene3d {
            lens: view.lens,
            turn: view.turn,
            zoom: view.zoom,
            carries_lights: view.carries_lights,
            rig: view.rig.clone(),
            rig_turn: view.rig_turn,
            ..self
        }
    }

    /// Whether the camera only turns the shape in the plane of the slide.
    pub(super) fn faces_viewer(&self) -> bool {
        let level = |angle: f64| angle < 0.01 || angle > 359.99;
        let at_rest: bool = self.lift == 0.0 || self.lens == Lens::Straight;
        level(self.turn.0) && level(self.turn.1) && self.zoom == 1.0 && at_rest
    }

    /// The clockwise turn a camera that [`faces_viewer`](Self::faces_viewer)
    /// gives the shape.
    pub(super) fn flat_turn(&self) -> f64 {
        -self.turn.2
    }

    fn rows(&self) -> Rows {
        turn_rows(self.turn)
    }

    /// The light on the shape, or `None` where the scene has no light rig.
    fn lighting(&self) -> Option<Lighting> {
        // A bevel without a rig is lit by the ordinary one.
        let rig: &str = match &self.rig {
            Some(rig) => rig,
            None if self.bevel.is_some() || self.depth > 0.0 => "threePt",
            None => return None,
        };
        let towards_camera: Direction = match self.lens {
            Lens::Oblique(x, y) => [x, y, 1.0],
            _ => [0.0, 0.0, 1.0],
        };
        Some(lighting(
            rig,
            self.rig_turn,
            &self.rows(),
            towards_camera,
            // A legacy camera's revolution turns the lights with the shape.
            self.carries_lights
                .then(|| turn_rows((self.turn.0, self.turn.1, 0.0)))
                .as_ref(),
            self.material,
        ))
    }

    /// The bevel of a shape that faces the viewer.
    pub(super) fn relief(&self) -> Option<Relief> {
        let bevel: Bevel = self
            .bevel
            .filter(|_| self.faces_viewer() && !self.wireframe)?;
        Some(Relief {
            lighting: self.lighting()?,
            bevel: Some(bevel),
            depth: None,
            contour: self.contour(),
        })
    }

    /// The form a picture is shown in: its front is lit even where it is flat.
    pub(super) fn picture_relief(&self) -> Option<Relief> {
        self.front_relief().filter(|_| self.faces_viewer())
    }

    /// The same of the front alone, wherever the camera stands.
    pub(super) fn front_relief(&self) -> Option<Relief> {
        if self.wireframe {
            return None;
        }
        Some(Relief {
            lighting: self.lighting()?,
            bevel: self.bevel,
            depth: None,
            contour: self.contour(),
        })
    }

    /// PowerPoint draws neither a soft edge nor an inner shadow on a shape
    /// with a bevel, a contour or some depth.
    pub(super) fn limit(&self, effects: &mut Effects) {
        if self.bevel.is_some() || self.depth > 0.0 || self.contour().is_some() {
            effects.soft_edge = None;
            effects.inner_shadow = None;
        }
    }

    fn contour(&self) -> Option<(f64, [u8; 3])> {
        self.contour_color
            .filter(|_| self.contour_width > 0.0)
            .map(|color| (self.contour_width, [color.r, color.g, color.b]))
    }

    /// The form this camera shows letters in. They are laid out flat, so what
    /// lies behind them is given in the directions `matrix` then projects.
    fn text_relief(&self, projection: &Projection, matrix: [f64; 4]) -> Option<Relief> {
        let rgb = |color: Color| [color.r, color.g, color.b];
        let depth: Option<Depth> = (self.depth > 0.0 && projection.rows[2][2] > 0.0)
            .then(|| {
                let (front, back) = (
                    projection.see((0.0, 0.0), 0.0),
                    projection.see((0.0, 0.0), self.depth),
                );
                let (x, y) = (back.0 - front.0, back.1 - front.1);
                let area: f64 = matrix[0] * matrix[3] - matrix[1] * matrix[2];
                if area.abs() < 0.02 {
                    return None;
                }
                let shift: Point = (
                    (matrix[3] * x - matrix[1] * y) / area,
                    (matrix[0] * y - matrix[2] * x) / area,
                );
                (shift.0.hypot(shift.1) > 0.05).then_some(Depth {
                    shift,
                    color: self.depth_color.map(rgb),
                })
            })
            .flatten();
        // Letters with no thickness have no edge to run a contour along.
        let contour: Option<(f64, [u8; 3])> = self
            .contour()
            .filter(|_| self.bevel.is_some() || self.depth > 0.0);
        if self.wireframe || self.bevel.is_none() && depth.is_none() && contour.is_none() {
            return None;
        }
        Some(Relief {
            lighting: self.lighting()?,
            bevel: self.bevel,
            depth,
            contour,
        })
    }
}

/// The bevel a theme's `a:effectStyle` gives a shape, beside its shadow.
pub(super) fn effect_style_scene(
    index: i64,
    theme: &ThemeData,
    color_map: &ColorMapData,
) -> Option<Scene3d> {
    let place: usize = usize::try_from(index.checked_sub(1)?).ok()?;
    let mut reader = Reader::from_str(theme.effect_styles.get(place)?);
    let mut scene = Scene3d::default();
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"scene3d" => scene.read_scene(&mut reader),
                b"sp3d" => {
                    scene.read_solid(e);
                    scene.read_solid_colors(&mut reader, theme, color_map);
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    scene.bevel.is_some().then_some(scene)
}

/// The upright box a shape fills on the slide, and its clockwise turn there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SceneFrame {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) rotation_deg: f64,
    /// The clockwise turn of each element in the plane the camera sees, about
    /// its own middle: a shape's in a diagram seen as a whole.
    pub(super) own_turn_deg: f64,
}

/// How a diagram is seen as a whole, by its style's camera.
#[derive(Debug, Clone)]
pub(super) struct DiagramView {
    pub(super) scene: Scene3d,
    /// The diagram's extent.
    pub(super) frame: SceneFrame,
}

impl DiagramView {
    /// The view that a diagram's quick style gives it, unless that looks
    /// straight at the slide.
    pub(super) fn read(quick_style: &str, (width, height): (f64, f64)) -> Option<Self> {
        let mut reader = Reader::from_str(quick_style);
        loop {
            match reader.read_event() {
                Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"scene3d" => break,
                // The labels' own scenes come after the diagram's.
                Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"styleLbl" => return None,
                Ok(Event::Eof) | Err(_) => return None,
                _ => {}
            }
        }
        let mut scene = Scene3d::default();
        scene.read_scene(&mut reader);
        (!scene.faces_viewer()).then_some(DiagramView {
            scene,
            frame: SceneFrame {
                x: 0.0,
                y: 0.0,
                width,
                height,
                rotation_deg: 0.0,
                own_turn_deg: 0.0,
            },
        })
    }
}

struct Projection {
    rows: Rows,
    lens: Lens,
    zoom: f64,
    lift: f64,
    centre: Point,
    half: Point,
    turn: Point,
    /// Sine and cosine of [`SceneFrame::own_turn_deg`].
    own_turn: Point,
}

impl Projection {
    fn new(scene: &Scene3d, frame: &SceneFrame) -> Self {
        let (sin, cos) = frame.rotation_deg.to_radians().sin_cos();
        Self {
            rows: scene.rows(),
            lens: scene.lens,
            zoom: scene.zoom,
            lift: scene.lift,
            centre: (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0),
            half: (frame.width / 2.0, frame.height / 2.0),
            turn: (sin, cos),
            own_turn: frame.own_turn_deg.to_radians().sin_cos(),
        }
    }

    /// Where the camera shows a point of the shape's plane, given in points
    /// from the shape's centre (y down), `depth` behind its front face.
    fn see(&self, (x, y): Point, depth: f64) -> Point {
        let from: [f64; 3] = [x, -y, self.lift - depth];
        let row = |r: &[f64; 3]| r[0] * from[0] + r[1] * from[1] + r[2] * from[2];
        let (mut px, mut py, pz) = (row(&self.rows[0]), row(&self.rows[1]), row(&self.rows[2]));
        let shrink = |distance: f64| distance / (distance - pz).max(distance * NEAREST_SHARE);
        match self.lens {
            Lens::Straight => {}
            Lens::Oblique(shift_x, shift_y) => {
                px -= shift_x * pz;
                py -= shift_y * pz;
            }
            Lens::Perspective(fov) => {
                let share: f64 = shrink(PERSPECTIVE_REACH / (fov / 2.0).to_radians().tan());
                px *= share;
                py *= share;
            }
            Lens::Vanishing(corner_x, corner_y) => {
                let share: f64 = shrink(LEGACY_DISTANCE);
                let vanishing: Point = (
                    corner_x * (self.half.0 + LEGACY_VANISHING_MARGIN),
                    corner_y * (self.half.1 + LEGACY_VANISHING_MARGIN),
                );
                px = vanishing.0 + (px - vanishing.0) * share;
                py = vanishing.1 + (py - vanishing.1) * share;
            }
        }
        let (px, py) = (px * self.zoom, -py * self.zoom);
        let (sin, cos) = self.turn;
        (
            self.centre.0 + px * cos - py * sin,
            self.centre.1 + px * sin + py * cos,
        )
    }

    /// A point given from its element's middle, turned with the element.
    fn turned(&self, (x, y): Point) -> Point {
        let (sin, cos) = self.own_turn;
        (x * cos - y * sin, x * sin + y * cos)
    }

    /// The linear part of the projection around a point of the front face, as
    /// `[xx, xy, yx, yy]`.
    fn slope(&self, (x, y): Point) -> [f64; 4] {
        const STEP: f64 = 0.5;
        let across: (Point, Point) = (self.see((x - STEP, y), 0.0), self.see((x + STEP, y), 0.0));
        let down: (Point, Point) = (self.see((x, y - STEP), 0.0), self.see((x, y + STEP), 0.0));
        [
            across.1.0 - across.0.0,
            down.1.0 - down.0.0,
            across.1.1 - across.0.1,
            down.1.1 - down.0.1,
        ]
    }

    fn depth_of(&self, (x, y): Point, depth: f64) -> f64 {
        self.rows[2][0] * x - self.rows[2][1] * y - self.rows[2][2] * depth
    }
}

/// A shape's outlines in points from the centre of its box.
fn outline_rings(kind: &ShapeKind, width: f64, height: f64) -> Vec<(Vec<Point>, bool)> {
    let from_unit = |(x, y): &Point| ((x - 0.5) * width, (y - 0.5) * height);
    let from_corner = |(x, y): Point| (x - width / 2.0, y - height / 2.0);
    let ring: Vec<Point> = match kind {
        ShapeKind::Rectangle => rounded_ring(width, height, 0.0),
        ShapeKind::RoundedRectangle { radius_fraction } => rounded_ring(
            width,
            height,
            radius_fraction.clamp(0.0, 0.5) * width.min(height),
        ),
        ShapeKind::Ellipse => (0..4 * CURVE_STEPS)
            .map(|step| {
                let angle: f64 = std::f64::consts::TAU * step as f64 / (4 * CURVE_STEPS) as f64;
                (width / 2.0 * angle.cos(), height / 2.0 * angle.sin())
            })
            .collect(),
        ShapeKind::Polygon { vertices } => vertices.iter().map(from_unit).collect(),
        ShapeKind::Path { subpaths } => {
            return subpaths
                .iter()
                .map(|subpath| {
                    (
                        subpath.vertices.iter().map(from_unit).collect(),
                        subpath.closed,
                    )
                })
                .collect();
        }
        ShapeKind::Line { x1, y1, x2, y2, .. } => {
            return vec![(
                vec![from_corner((*x1, *y1)), from_corner((*x2, *y2))],
                false,
            )];
        }
        ShapeKind::Polyline { points, .. } => {
            return vec![(points.iter().copied().map(from_corner).collect(), false)];
        }
    };
    vec![(ring, true)]
}

fn rounded_ring(width: f64, height: f64, radius: f64) -> Vec<Point> {
    let (x, y) = (width / 2.0, height / 2.0);
    if radius <= 0.0 {
        return vec![(-x, -y), (x, -y), (x, y), (-x, y)];
    }
    let corners: [(Point, f64); 4] = [
        ((x - radius, radius - y), -90.0),
        ((x - radius, y - radius), 0.0),
        ((radius - x, y - radius), 90.0),
        ((radius - x, radius - y), 180.0),
    ];
    corners
        .iter()
        .flat_map(|&((cx, cy), start)| {
            (0..=CURVE_STEPS / 3).map(move |step| {
                let angle: f64 =
                    (start + 90.0 * step as f64 / (CURVE_STEPS / 3) as f64).to_radians();
                (cx + radius * angle.cos(), cy + radius * angle.sin())
            })
        })
        .collect()
}

/// A closed or open path through slide points, as an element of its own.
fn slide_path(rings: Vec<(Vec<Point>, bool)>) -> Option<FixedElement> {
    let mut low: Point = (f64::INFINITY, f64::INFINITY);
    let mut high: Point = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &(x, y) in rings.iter().flat_map(|(ring, _)| ring) {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        low = (low.0.min(x), low.1.min(y));
        high = (high.0.max(x), high.1.max(y));
    }
    if low.0 > high.0 {
        return None;
    }
    let size: Point = ((high.0 - low.0).max(1e-3), (high.1 - low.1).max(1e-3));
    let subpaths: Vec<Subpath> = rings
        .into_iter()
        .map(|(ring, closed)| Subpath {
            vertices: ring
                .into_iter()
                .map(|(x, y)| ((x - low.0) / size.0, (y - low.1) / size.1))
                .collect(),
            closed,
        })
        .collect();
    Some(FixedElement {
        x: low.0,
        y: low.1,
        width: size.0,
        height: size.1,
        kind: FixedElementKind::Shape(Shape {
            kind: ShapeKind::Path { subpaths },
            fill: None,
            gradient_fill: None,
            pattern_fill: None,
            stroke: Some(no_line()),
            rotation_deg: None,
            opacity: None,
            stroke_opacity: None,
            stroke_gradient: None,
            shadow: None,
        }),
    })
}

fn no_line() -> BorderSide {
    BorderSide {
        width: 0.0,
        color: Color::black(),
        style: BorderLineStyle::None,
        join: LineJoin::default(),
        cap: LineCap::default(),
    }
}

fn lit(color: Color, shade: Shade) -> Color {
    Color::new(
        shade.apply(color.r),
        shade.apply(color.g),
        shade.apply(color.b),
    )
}

/// Lighten a shape's paint the way the scene's rig does.
fn light(shape: &mut Shape, shade: Shade) {
    shape.fill = shape.fill.map(|color| lit(color, shade));
    if let Some(gradient) = &mut shape.gradient_fill {
        for stop in &mut gradient.stops {
            stop.color = lit(stop.color, shade);
        }
    }
}

/// Give a flat box with a fill a shape of its own behind its text.
pub(super) fn split_text_boxes(elements: Vec<FixedElement>) -> Vec<FixedElement> {
    let mut split: Vec<FixedElement> = Vec::new();
    for mut element in elements {
        if let FixedElementKind::TextBox(text_box) = &mut element.kind
            && (text_box.fill.is_some() || text_box.stroke.is_some())
        {
            split.push(FixedElement {
                x: element.x,
                y: element.y,
                width: element.width,
                height: element.height,
                kind: FixedElementKind::Shape(Shape {
                    kind: ShapeKind::Rectangle,
                    fill: text_box.fill.take(),
                    gradient_fill: None,
                    pattern_fill: None,
                    stroke: Some(text_box.stroke.take().unwrap_or_else(no_line)),
                    rotation_deg: text_box.shape_rotation_deg,
                    opacity: text_box.opacity.take(),
                    stroke_opacity: None,
                    stroke_gradient: None,
                    shadow: None,
                }),
            });
        }
        split.push(element);
    }
    split
}

/// A shape as its scene shows it.
pub(super) struct ShownShape {
    pub(super) elements: Vec<FixedElement>,
    /// Whether PowerPoint shows none of its text.
    pub(super) has_hidden_text: bool,
}

/// [`show_scene`] for a shape, filled or not, that may hold text the camera
/// does not see: it is left out, or drawn flat if it `keeps_hidden`.
pub(super) fn show_shape_scene(
    elements: Vec<FixedElement>,
    scene: &Scene3d,
    frame: SceneFrame,
    is_filled: bool,
    keeps_hidden: bool,
) -> ShownShape {
    if !hides_text(scene, &frame, is_filled) {
        return ShownShape {
            elements: show_scene(elements, scene, frame),
            has_hidden_text: false,
        };
    }
    hide_text(elements, keeps_hidden, |body| {
        show_scene(body, scene, frame)
    })
}

/// A shape without its text, or with it as it was if that is kept.
fn hide_text(
    elements: Vec<FixedElement>,
    keeps_hidden: bool,
    show: impl FnOnce(Vec<FixedElement>) -> Vec<FixedElement>,
) -> ShownShape {
    let is_text = |element: &FixedElement| match &element.kind {
        FixedElementKind::TextBox(text_box) => !text_box.content.is_empty(),
        FixedElementKind::Warped(_) => true,
        _ => false,
    };
    let (text, body): (Vec<_>, Vec<_>) =
        (split_text_boxes(elements).into_iter()).partition(is_text);
    let mut elements: Vec<FixedElement> = show(body);
    let has_text: bool = text.iter().any(has_words);
    if keeps_hidden {
        elements.extend(text);
    }
    ShownShape {
        elements,
        has_hidden_text: has_text && !keeps_hidden,
    }
}

/// Whether what a camera makes of a plane has no width left to see.
fn is_edge_on([xx, xy, yx, yy]: [f64; 4]) -> bool {
    const LEAST_AREA: f64 = 1e-3;
    let area: f64 = (xx * yy - xy * yx).abs();
    area.is_nan() || area <= LEAST_AREA
}

fn has_words(element: &FixedElement) -> bool {
    match &element.kind {
        FixedElementKind::TextBox(text_box) => text_box.content.iter().any(|block| match block {
            Block::Paragraph(paragraph) => {
                (paragraph.runs.iter()).any(|run| !run.text.trim().is_empty())
            }
            _ => true,
        }),
        FixedElementKind::Warped(warped) => has_words(&warped.element),
        _ => false,
    }
}

/// Whether the camera sees nothing of the text on a shape's front: a wire
/// frame has none, from the side it has no width, and from behind a filled
/// solid stands before it. Through a flat shape PowerPoint shows it mirrored.
fn hides_text(scene: &Scene3d, frame: &SceneFrame, is_filled: bool) -> bool {
    if scene.wireframe {
        return true;
    }
    if scene.faces_viewer() {
        return false;
    }
    let projection = Projection::new(scene, frame);
    let is_solid: bool = is_filled && (scene.depth > 0.0 || scene.bevel.is_some());
    is_edge_on(projection.slope((0.0, 0.0))) || is_solid && projection.rows[2][2] < 0.0
}

/// Draw a shape's finished elements as its scene shows them.
///
/// The elements are the shape's without its `a:xfrm/@rot`, which `frame`
/// carries, unless the camera [faces the viewer](Scene3d::faces_viewer): then
/// they already hold the whole turn.
pub(super) fn show_scene(
    elements: Vec<FixedElement>,
    scene: &Scene3d,
    frame: SceneFrame,
) -> Vec<FixedElement> {
    show_scene_with_front(elements, scene, frame, Effects::default())
}

/// The same of a picture, whose front carries effects of its own that the
/// camera turns with it.
pub(super) fn show_scene_with_front(
    elements: Vec<FixedElement>,
    scene: &Scene3d,
    frame: SceneFrame,
    front: Effects,
) -> Vec<FixedElement> {
    let numbers: [f64; 5] = [
        frame.x,
        frame.y,
        frame.width,
        frame.height,
        frame.rotation_deg,
    ];
    if numbers.iter().any(|value| !value.is_finite()) {
        return elements;
    }
    let projection = Projection::new(scene, &frame);
    let seen_from_behind: bool = projection.rows[2][2] < 0.0;
    // A bevelled front is lit when it is drawn.
    let shade: Option<Shade> = scene
        .lighting()
        .filter(|_| scene.relief().is_none())
        .map(|lighting| lighting.shade([0.0, 0.0, if seen_from_behind { -1.0 } else { 1.0 }]));
    let mut elements: Vec<FixedElement> = split_text_boxes(elements);
    let contour: Option<BorderSide> = scene
        .contour_color
        .filter(|_| scene.contour_width > 0.0 && scene.relief().is_none())
        .map(|color| BorderSide {
            width: scene.contour_width,
            color,
            style: BorderLineStyle::Solid,
            join: LineJoin::default(),
            cap: LineCap::default(),
        });
    for element in &mut elements {
        if let FixedElementKind::Shape(shape) = &mut element.kind {
            if let Some(shade) = shade {
                light(shape, shade);
            }
            if scene.see_through {
                shape.opacity = Some(shape.opacity.unwrap_or(1.0) * POWDER_OPACITY);
            }
        }
    }
    // The sides show the shape's own colours, not the contour's.
    let mut shown: Vec<FixedElement> = side_faces(&elements, scene, &projection);
    if scene.wireframe {
        return shown;
    }
    for element in &mut elements {
        if let FixedElementKind::Shape(shape) = &mut element.kind {
            let lined: bool = shape
                .stroke
                .as_ref()
                .is_some_and(|line| line.style != BorderLineStyle::None);
            if !lined && let Some(contour) = &contour {
                shape.stroke = Some(contour.clone());
            }
        }
    }
    if scene.faces_viewer() {
        shown.extend(elements);
        return shown;
    }
    let place = (frame.x, frame.y, frame.width, frame.height);
    let elements = wrap_in_effects(elements, front, place, 0.0, true);
    // The outline lies at the foot of a bevel.
    let foot: f64 = scene.bevel.map_or(0.0, |bevel| bevel.height);
    let depth: f64 = if seen_from_behind {
        foot + scene.depth
    } else {
        foot
    };
    for element in elements {
        let middle: Point = (
            element.x + element.width / 2.0 - projection.centre.0,
            element.y + element.height / 2.0 - projection.centre.1,
        );
        match element.kind {
            FixedElementKind::Shape(shape) => {
                let rings = outline_rings(&shape.kind, element.width, element.height)
                    .into_iter()
                    .map(|(ring, closed)| {
                        let ring = ring
                            .into_iter()
                            .map(|point| {
                                let (x, y) = projection.turned(point);
                                projection.see((x + middle.0, y + middle.1), depth)
                            })
                            .collect();
                        (ring, closed)
                    })
                    .collect();
                if let Some(mut path) = slide_path(rings) {
                    if let FixedElementKind::Shape(projected) = &mut path.kind {
                        let kind: ShapeKind = projected.kind.clone();
                        *projected = Shape {
                            kind,
                            rotation_deg: None,
                            ..shape
                        };
                    }
                    shown.push(path);
                }
            }
            _ => {
                // Straight lines bend in perspective where text cannot, so it
                // is shown as its own middle is.
                let (sin, cos) = projection.own_turn;
                let off: f64 = text_middle(&element);
                let seen: Point = (middle.0 + off * cos, middle.1 + off * sin);
                let [xx, xy, yx, yy]: [f64; 4] = projection.slope(seen);
                let (x, y) = projection.see(seen, depth);
                let (x, y) = (
                    x - off * (xx * cos + xy * sin),
                    y - off * (yx * cos + yy * sin),
                );
                let matrix: [f64; 4] = [
                    xx * cos + xy * sin,
                    xy * cos - xx * sin,
                    yx * cos + yy * sin,
                    yy * cos - yx * sin,
                ];
                if !matrix.iter().all(|value| value.is_finite()) {
                    continue;
                }
                shown.push(FixedElement {
                    x: x - element.width / 2.0,
                    y: y - element.height / 2.0,
                    width: element.width,
                    height: element.height,
                    kind: FixedElementKind::Projected(Box::new(ProjectedElement {
                        element,
                        matrix,
                        pivot: ProjectionPivot::Frame,
                        rotation_deg: 0.0,
                    })),
                });
            }
        }
    }
    shown
}

/// How far right of its box's middle the text of an element stands, roughly.
fn text_middle(element: &FixedElement) -> f64 {
    let FixedElementKind::TextBox(text_box) = &element.kind else {
        return 0.0;
    };
    if text_box.text_rotation_deg.is_some() || text_box.shape_rotation_deg.is_some() {
        return 0.0;
    }
    let room: f64 = element.width - text_box.padding.left - text_box.padding.right;
    let mut widest: f64 = 0.0;
    let mut side: Alignment = Alignment::Center;
    for block in &text_box.content {
        let Block::Paragraph(paragraph) = block else {
            return 0.0;
        };
        let width: f64 = (paragraph.runs.iter())
            .map(|run| {
                let size: f64 = run.style.font_size.unwrap_or(18.0);
                run.text.chars().count() as f64 * size * MEAN_LETTER_EM
            })
            .sum();
        if width > widest {
            widest = width;
            side = paragraph.style.alignment.unwrap_or(Alignment::Left);
        }
    }
    let spare: f64 = (room - widest).max(0.0) / 2.0;
    match side {
        Alignment::Left | Alignment::Justify => -spare,
        Alignment::Right => spare,
        Alignment::Center => 0.0,
    }
}

/// Turn a text body by the camera of its own `a:bodyPr/a:scene3d`, which
/// looks at the block of text rather than at the shape's box.
/// From the side none of it is seen: it is left out, or drawn flat if the
/// caller `keeps_hidden`.
pub(super) fn show_text_scene(
    elements: Vec<FixedElement>,
    scene: &Scene3d,
    keeps_hidden: bool,
) -> ShownShape {
    let frame = SceneFrame {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
        rotation_deg: 0.0,
        own_turn_deg: 0.0,
    };
    let projection = Projection::new(scene, &frame);
    let matrix: [f64; 4] = projection.slope((0.0, 0.0));
    if is_edge_on(matrix) {
        return hide_text(elements, keeps_hidden, |body| body);
    }
    ShownShape {
        elements: turn_text_scene(elements, scene, &projection, matrix),
        has_hidden_text: false,
    }
}

fn turn_text_scene(
    mut elements: Vec<FixedElement>,
    scene: &Scene3d,
    projection: &Projection,
    matrix: [f64; 4],
) -> Vec<FixedElement> {
    if let Some(relief) = scene.text_relief(projection, matrix) {
        for element in &mut elements {
            emboss(element, &relief);
        }
    }
    let unmoved: bool = [1.0, 0.0, 0.0, 1.0]
        .iter()
        .zip(matrix)
        .all(|(rest, value)| (rest - value).abs() < 1e-4);
    if unmoved || !matrix.iter().all(|value| value.is_finite()) {
        return elements;
    }
    let mut elements: Vec<FixedElement> = split_text_boxes(elements);
    for element in &mut elements {
        if let FixedElementKind::Warped(warped) = &mut element.kind {
            warped.camera = Some(matrix);
            continue;
        }
        let FixedElementKind::TextBox(text_box) = &mut element.kind else {
            continue;
        };
        if text_box.content.is_empty() {
            continue;
        }
        let rotation_deg: f64 = text_box.shape_rotation_deg.take().unwrap_or(0.0);
        let inner = FixedElement {
            x: element.x,
            y: element.y,
            width: element.width,
            height: element.height,
            kind: element.kind.clone(),
        };
        element.kind = FixedElementKind::Projected(Box::new(ProjectedElement {
            element: inner,
            matrix,
            pivot: ProjectionPivot::Text,
            rotation_deg,
        }));
    }
    elements
}

/// Give the letters of an element a relief, its bullets included.
fn emboss(element: &mut FixedElement, relief: &Relief) {
    let text_box: &mut TextBoxData = match &mut element.kind {
        FixedElementKind::TextBox(text_box) => text_box,
        FixedElementKind::Warped(warped) => return emboss(&mut warped.element, relief),
        _ => return,
    };
    let raise = |style: &mut TextStyle| {
        let effects: &mut Box<Effects> = style.effects.get_or_insert_default();
        effects.relief = Some(relief.clone());
    };
    for block in &mut text_box.content {
        let paragraphs: Vec<&mut Paragraph> = match block {
            Block::Paragraph(paragraph) => vec![paragraph],
            Block::List(list) => list
                .items
                .iter_mut()
                .flat_map(|item| &mut item.content)
                .collect(),
            _ => continue,
        };
        for run in paragraphs.into_iter().flat_map(|own| &mut own.runs) {
            raise(&mut run.style);
        }
    }
    for paragraph in text_box
        .powerpoint
        .iter_mut()
        .flat_map(|body| &mut body.paragraphs)
    {
        if let Some(marker) = &mut paragraph.marker {
            raise(&mut marker.style);
        }
    }
}

/// Move each closed outline by `by` away from what it encloses, a hole's inwards
/// and the rest outwards, keeping the corners sharp.
fn grown_rings(rings: Vec<(Vec<Point>, bool)>, by: f64) -> Vec<(Vec<Point>, bool)> {
    /// The longest a corner grows, in units of `by`: Office's mitre limit.
    const MITRE_LIMIT: f64 = 10.0;
    if by <= 0.0 {
        return rings;
    }
    let grow = |index: usize| -> Vec<Point> {
        let ring: &[Point] = &rings[index].0;
        let mut points: Vec<Point> = ring.to_vec();
        points.dedup_by(|a, b| (a.0 - b.0).hypot(a.1 - b.1) < 1e-6);
        while points.len() > 1 && {
            let (first, last) = (points[0], points[points.len() - 1]);
            (first.0 - last.0).hypot(first.1 - last.1) < 1e-6
        } {
            points.pop();
        }
        let count: usize = points.len();
        if count < 3 {
            return ring.to_vec();
        }
        let side: f64 = if clockwise_solid(&rings, index) {
            by
        } else {
            -by
        };
        let normal = |at: usize| {
            let (a, b) = (points[at % count], points[(at + 1) % count]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let length: f64 = dx.hypot(dy);
            (dy / length * side, -dx / length * side)
        };
        let mut grown: Vec<Point> = Vec::with_capacity(count);
        for (at, &(x, y)) in points.iter().enumerate() {
            let (before, after) = (normal(at + count - 1), normal(at));
            let along: f64 = 1.0 + (before.0 * after.0 + before.1 * after.1) / (by * by);
            if along > 2.0 / (MITRE_LIMIT * MITRE_LIMIT) {
                grown.push((
                    x + (before.0 + after.0) / along,
                    y + (before.1 + after.1) / along,
                ));
            } else {
                grown.push((x + before.0, y + before.1));
                grown.push((x + after.0, y + after.1));
            }
        }
        grown
    };
    (0..rings.len())
        .map(|index| {
            let closed: bool = rings[index].1;
            let ring = if closed {
                grow(index)
            } else {
                rings[index].0.clone()
            };
            (ring, closed)
        })
        .collect()
}

/// Whether the solid lies to the right of an outline as it runs: a clockwise
/// one round it, or an anticlockwise hole.
fn clockwise_solid(rings: &[(Vec<Point>, bool)], index: usize) -> bool {
    /// Outlines past this many are not searched for holes.
    const MAX_NESTED: usize = 64;
    let ring: &[Point] = &rings[index].0;
    let count: usize = ring.len();
    let area: f64 = (0..count)
        .map(|at| {
            let (a, b) = (ring[at], ring[(at + 1) % count]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum();
    let hole: bool = rings.len() <= MAX_NESTED
        && rings
            .iter()
            .enumerate()
            .filter(|(other, (around, closed))| {
                *other != index && *closed && ring.first().is_some_and(|&at| encloses(around, at))
            })
            .count()
            % 2
            == 1;
    (area > 0.0) != hole
}

/// Whether a closed outline goes round a point.
fn encloses(ring: &[Point], (x, y): Point) -> bool {
    let count: usize = ring.len();
    (0..count)
        .filter(|&at| {
            let (a, b) = (ring[at], ring[(at + 1) % count]);
            (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0
        })
        .count()
        % 2
        == 1
}

/// The faces an extrusion adds behind the front one, farthest first.
fn side_faces(
    elements: &[FixedElement],
    scene: &Scene3d,
    projection: &Projection,
) -> Vec<FixedElement> {
    if scene.depth <= 0.0 && !scene.wireframe {
        return Vec::new();
    }
    // Seen straight on, the front hides the rest.
    let tilted: bool = projection.rows[2][2].abs() < 0.99999;
    let hidden: bool = !tilted
        && matches!(
            scene.lens,
            Lens::Straight | Lens::Oblique(0.0, 0.0) | Lens::Vanishing(0.0, 0.0)
        );
    let solid = elements
        .iter()
        .filter_map(|element| match &element.kind {
            FixedElementKind::Shape(shape) => Some((
                element,
                outline_rings(&shape.kind, element.width, element.height),
                shape
                    .stroke
                    .as_ref()
                    .filter(|line| line.style != BorderLineStyle::None)
                    .map(|line| line.color)
                    .or(shape.fill)
                    .or_else(|| {
                        let stops = &shape.gradient_fill.as_ref()?.stops;
                        stops.first().map(|stop| stop.color)
                    }),
            )),
            FixedElementKind::Image(_) => Some((
                element,
                outline_rings(&ShapeKind::Rectangle, element.width, element.height),
                Some(Color::new(0x80, 0x80, 0x80)),
            )),
            _ => None,
        })
        .next();
    let Some((element, rings, own_color)) = solid else {
        return Vec::new();
    };
    let Some(color) = scene.depth_color.or(own_color) else {
        return Vec::new();
    };
    if (hidden && !scene.wireframe)
        || rings.iter().map(|(ring, _)| ring.len()).sum::<usize>() > MAX_SIDE_EDGES
    {
        return Vec::new();
    }
    let middle: Point = (
        element.x + element.width / 2.0 - projection.centre.0,
        element.y + element.height / 2.0 - projection.centre.1,
    );
    // The sides, and a wire frame, start at the outer edge of the line.
    let line: f64 = match &element.kind {
        FixedElementKind::Shape(Shape {
            stroke: Some(line), ..
        }) if line.style != BorderLineStyle::None => line.width,
        _ => 0.0,
    };
    let rings: Vec<(Vec<Point>, bool)> = grown_rings(rings, line / 2.0)
        .into_iter()
        .map(|(ring, closed)| {
            let ring = ring
                .into_iter()
                .map(|point| {
                    let (x, y) = projection.turned(point);
                    (x + middle.0, y + middle.1)
                })
                .collect();
            (ring, closed)
        })
        .collect();
    if scene.wireframe {
        return wireframe(&rings, scene, projection);
    }

    struct Face {
        points: Vec<(Point, Point)>,
        shade: Shade,
        depth: f64,
        edges: usize,
        /// Seen from inside the solid, whose nearer faces cover it.
        hidden: bool,
    }
    /// Neighbouring edges this alike in brightness share one face.
    const SHADE_STEP: f64 = 0.03;
    let alike = |a: Shade, b: Shade| {
        (a.scale - b.scale).abs() + (a.white - b.white).abs() / 255.0 < SHADE_STEP
    };
    let Some(lighting) = scene.lighting() else {
        return Vec::new();
    };
    let foot: f64 = scene.bevel.map_or(0.0, |bevel| bevel.height);
    let mut faces: Vec<Face> = Vec::new();
    for (index, (ring, closed)) in rings.iter().enumerate() {
        let solid_right: bool = clockwise_solid(&rings, index);
        let count: usize = ring.len();
        let edges: usize = if *closed {
            count
        } else {
            count.saturating_sub(1)
        };
        let mut open: Option<(Face, bool)> = None;
        for index in 0..edges {
            let (from, to) = (ring[index], ring[(index + 1) % count]);
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let length: f64 = dx.hypot(dy);
            if length < 1e-9 {
                continue;
            }
            // The side's normal, y up, turned to face the viewer.
            let (nx, ny) = (dy / length, dx / length);
            let (front, back) = (
                projection.see(from, foot),
                projection.see(from, foot + scene.depth),
            );
            let next: Point = projection.see(to, foot);
            let turned_away: bool = (next.0 - front.0) * (back.1 - front.1)
                - (next.1 - front.1) * (back.0 - front.0)
                > 0.0;
            let sign: f64 = if turned_away { -1.0 } else { 1.0 };
            let shade: Shade = lighting.shade([sign * nx, sign * ny, 0.0]);
            let middle: Point = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
            let depth: f64 = projection.depth_of(middle, scene.depth / 2.0);
            let end: (Point, Point) = (next, projection.see(to, foot + scene.depth));
            match &mut open {
                Some((face, facing)) if *facing == turned_away && alike(face.shade, shade) => {
                    face.points.push(end);
                    face.depth += depth;
                    face.edges += 1;
                }
                _ => {
                    faces.extend(open.take().map(|(face, _)| face));
                    open = Some((
                        Face {
                            points: vec![(front, back), end],
                            shade,
                            depth,
                            edges: 1,
                            hidden: *closed && turned_away == solid_right,
                        },
                        turned_away,
                    ));
                }
            }
        }
        faces.extend(open.map(|(face, _)| face));
    }
    faces.sort_by(|a, b| {
        (b.hidden.cmp(&a.hidden))
            .then((a.depth / a.edges as f64).total_cmp(&(b.depth / b.edges as f64)))
    });
    faces
        .into_iter()
        .filter_map(|face| {
            let mut outline: Vec<Point> = face.points.iter().map(|pair| pair.0).collect();
            outline.extend(face.points.iter().rev().map(|pair| pair.1));
            let mut element: FixedElement = slide_path(vec![(outline, true)])?;
            if let FixedElementKind::Shape(shape) = &mut element.kind {
                shape.fill = Some(lit(color, face.shade));
            }
            Some(element)
        })
        .collect()
}

/// A legacy wire frame: the edges alone, in thin black lines.
fn wireframe(
    rings: &[(Vec<Point>, bool)],
    scene: &Scene3d,
    projection: &Projection,
) -> Vec<FixedElement> {
    /// A smooth outline is joined front to back at every other of its points.
    const MAX_CORNERS: usize = 12;
    let mut lines: Vec<(Vec<Point>, bool)> = Vec::new();
    for (ring, closed) in rings {
        let seen = |depth: f64| -> Vec<Point> {
            ring.iter()
                .map(|&point| projection.see(point, depth))
                .collect()
        };
        lines.push((seen(0.0), *closed));
        if scene.depth <= 0.0 {
            continue;
        }
        lines.push((seen(scene.depth), *closed));
        let apart: usize = if ring.len() <= MAX_CORNERS { 1 } else { 2 };
        lines.extend(ring.iter().step_by(apart).map(|&corner| {
            let ends = vec![
                projection.see(corner, 0.0),
                projection.see(corner, scene.depth),
            ];
            (ends, false)
        }));
    }
    let mut element: Option<FixedElement> = slide_path(lines);
    if let Some(FixedElement {
        kind: FixedElementKind::Shape(shape),
        ..
    }) = &mut element
    {
        shape.stroke = Some(BorderSide {
            width: 0.52,
            color: Color::black(),
            style: BorderLineStyle::Solid,
            join: LineJoin::default(),
            cap: LineCap::default(),
        });
    }
    element.into_iter().collect()
}

#[cfg(test)]
#[path = "pptx_scene3d_tests.rs"]
mod tests;
