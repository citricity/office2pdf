//! Shapes seen through an `a:scene3d` camera.
//!
//! The shape stands in the plane z = 0 about its own centre and is extruded
//! away from the viewer. A preset camera turns it (`Rz(rev)·Rx(lat)·Ry(-lon)`)
//! and projects it: straight on, sheared, or in perspective. The shape's own
//! `a:xfrm/@rot` then turns the projected picture. Every constant below was
//! read off PowerPoint exports of each preset camera and light rig.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::*;
use crate::ir::{ProjectedElement, ProjectionPivot, Subpath};
use crate::parser::xml_util::{get_attr_i64, get_attr_str};

type Point = (f64, f64);
type Rows = [[f64; 3]; 3];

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
const CURVE_STEPS: usize = 24;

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
    rig: Option<String>,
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
            rig: None,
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
                        b"rot" if in_camera => {
                            let degrees = |key: &[u8]| {
                                (get_attr_i64(e, key).unwrap_or(0) as f64 / 60_000.0)
                                    .rem_euclid(360.0)
                            };
                            self.turn = (degrees(b"lat"), degrees(b"lon"), degrees(b"rev"));
                        }
                        b"lightRig" => {
                            self.rig = Some(get_attr_str(e, b"rig").unwrap_or_default());
                        }
                        _ => {}
                    }
                }
                Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                    b"camera" => in_camera = false,
                    b"scene3d" => return,
                    _ => {}
                },
                Ok(Event::Eof) | Err(_) => return,
                _ => {}
            }
        }
    }

    fn read_camera(&mut self, element: &BytesStart<'_>) {
        let (lens, turn) = preset_camera(&get_attr_str(element, b"prst").unwrap_or_default());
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
        self.wireframe =
            get_attr_str(element, b"prstMaterial").as_deref() == Some("legacyWireframe");
    }

    /// Read the colours inside `<a:sp3d>`, whose start tag has been read.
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
        let (lat, lon, rev) = self.turn;
        let (sin_a, cos_a) = lat.to_radians().sin_cos();
        let (sin_b, cos_b) = (-lon).to_radians().sin_cos();
        let (sin_c, cos_c) = rev.to_radians().sin_cos();
        // Rx(lat) · Ry(-lon)
        let tilted: Rows = [
            [cos_b, 0.0, sin_b],
            [sin_a * sin_b, cos_a, -sin_a * cos_b],
            [-cos_a * sin_b, sin_a, cos_a * cos_b],
        ];
        let turned = |k: usize| {
            (
                cos_c * tilted[0][k] - sin_c * tilted[1][k],
                sin_c * tilted[0][k] + cos_c * tilted[1][k],
            )
        };
        let (a, b, c) = (turned(0), turned(1), turned(2));
        [[a.0, b.0, c.0], [a.1, b.1, c.1], tilted[2]]
    }

    fn front_shade(&self, rows: &Rows) -> FrontShade {
        match self.rig.as_deref() {
            Some(rig) => front_shade(rig, [rows[0][2], rows[1][2], rows[2][2]]),
            None => FrontShade {
                diffuse: 1.0,
                gloss: 0.0,
            },
        }
    }
}

/// How a rig lights the front face: its own colour scaled, plus white.
#[derive(Debug, Clone, Copy, PartialEq)]
struct FrontShade {
    diffuse: f64,
    gloss: f64,
}

impl FrontShade {
    fn apply(self, color: Color) -> Color {
        let lit = |channel: u8| {
            (f64::from(channel) * self.diffuse + self.gloss)
                .clamp(0.0, 255.0)
                .round() as u8
        };
        Color::new(lit(color.r), lit(color.g), lit(color.b))
    }
}

/// White a rig adds to a front face, for latitudes and then longitudes of
/// -60, -30, 0, 30 and 60 degrees.
type GlossTable = [[u8; 5]; 5];

fn front_table(rig: &str) -> (f64, GlossTable) {
    match rig {
        "threePt" => (
            1.04,
            [
                [2, 15, 44, 52, 25],
                [0, 7, 53, 70, 20],
                [0, 0, 5, 8, 1],
                [7, 14, 8, 1, 0],
                [27, 38, 29, 13, 3],
            ],
        ),
        "twoPt" => (
            0.99,
            [
                [18, 22, 16, 8, 2],
                [2, 4, 2, 0, 0],
                [0, 0, 6, 16, 4],
                [0, 0, 28, 62, 24],
                [0, 2, 14, 22, 12],
            ],
        ),
        "harsh" => (
            0.84,
            [
                [0, 0, 2, 16, 32],
                [0, 0, 0, 20, 62],
                [0, 0, 0, 3, 17],
                [0, 0, 1, 20, 55],
                [0, 0, 5, 24, 44],
            ],
        ),
        "soft" => (
            0.97,
            [
                [21, 41, 36, 13, 2],
                [13, 45, 35, 5, 0],
                [0, 4, 2, 0, 0],
                [0; 5],
                [0; 5],
            ],
        ),
        "balanced" => (
            0.95,
            [
                [60, 38, 18, 8, 4],
                [8, 2, 0, 0, 0],
                [0, 0, 8, 22, 6],
                [0, 2, 38, 80, 32],
                [0, 4, 18, 30, 16],
            ],
        ),
        "contrasting" | "glow" => (
            1.0,
            [
                [0; 5],
                [7, 0, 0, 0, 7],
                [24, 0, 0, 0, 24],
                [7, 0, 0, 0, 7],
                [0; 5],
            ],
        ),
        "flat" => (
            1.0,
            [
                [12, 25, 42, 51, 45],
                [0, 0, 3, 5, 3],
                [0, 0, 0, 1, 22],
                [0, 0, 0, 40, 95],
                [0, 0, 10, 66, 95],
            ],
        ),
        "brightRoom" => (
            1.0,
            [
                [0; 5],
                [0; 5],
                [0; 5],
                [0, 6, 26, 31, 11],
                [8, 32, 65, 71, 42],
            ],
        ),
        "morning" => (
            0.85,
            [
                [0; 5],
                [6, 0, 0, 0, 0],
                [6, 0, 0, 0, 4],
                [0, 0, 0, 6, 32],
                [0, 0, 2, 10, 26],
            ],
        ),
        rig if rig.starts_with("legacyFlat") => (0.75, [[0; 5]; 5]),
        _ => (1.0, [[0; 5]; 5]),
    }
}

/// `normal` is the front face's, x right, y up and z towards the viewer.
fn front_shade(rig: &str, normal: [f64; 3]) -> FrontShade {
    let (diffuse, table) = front_table(rig);
    // The camera angles that turn a face to this normal.
    let lat: f64 = (-normal[1]).atan2(normal[2].abs()).to_degrees();
    let lon: f64 = (-normal[0]).clamp(-1.0, 1.0).asin().to_degrees();
    let place = |angle: f64| {
        let cell: f64 = (angle.clamp(-60.0, 60.0) + 60.0) / 30.0;
        let low: usize = (cell.floor() as usize).min(3);
        (low, cell - low as f64)
    };
    let ((row, down), (column, along)) = (place(lat), place(lon));
    let at = |r: usize, c: usize| f64::from(table[r][c]);
    let gloss: f64 = (at(row, column) * (1.0 - along) + at(row, column + 1) * along) * (1.0 - down)
        + (at(row + 1, column) * (1.0 - along) + at(row + 1, column + 1) * along) * down;
    // The back of a shape faces away from the lights in front of it.
    let diffuse: f64 = if normal[2] < 0.0 {
        diffuse * 0.75
    } else {
        diffuse
    };
    FrontShade { diffuse, gloss }
}

/// How bright a rig makes a side facing right, up-right and so on round, in
/// steps of 30 degrees.
fn side_table(rig: &str) -> [f64; 12] {
    match rig {
        "twoPt" => [
            0.32, 0.42, 0.51, 0.51, 0.44, 0.43, 0.58, 0.72, 0.78, 0.68, 0.44, 0.27,
        ],
        "harsh" => [
            0.27, 0.27, 0.42, 0.78, 1.06, 1.32, 1.44, 1.38, 1.11, 0.85, 0.48, 0.27,
        ],
        "soft" => [
            0.78, 0.90, 0.97, 0.96, 0.87, 0.72, 0.60, 0.49, 0.41, 0.42, 0.52, 0.66,
        ],
        "balanced" => [
            1.03, 1.23, 1.29, 1.11, 0.74, 0.46, 0.55, 0.73, 0.80, 0.80, 0.68, 0.67,
        ],
        "contrasting" => [1.0; 12],
        "flat" => [
            1.78, 1.37, 1.23, 1.24, 1.0, 1.0, 1.0, 1.01, 1.01, 1.24, 1.23, 1.37,
        ],
        "brightRoom" => [
            1.96, 1.92, 1.75, 1.60, 1.97, 2.12, 2.12, 2.12, 1.97, 1.60, 1.75, 1.93,
        ],
        "glow" => [
            1.67, 1.61, 1.36, 1.13, 1.51, 1.86, 1.96, 1.87, 1.51, 1.13, 1.36, 1.61,
        ],
        "morning" => [
            0.83, 0.80, 0.58, 0.32, 0.25, 0.68, 1.13, 1.41, 1.35, 1.01, 0.67, 0.67,
        ],
        rig if rig.starts_with("legacyFlat") => [
            0.85, 0.83, 0.70, 0.61, 0.70, 0.83, 0.85, 0.83, 0.70, 0.61, 0.70, 0.83,
        ],
        _ => [
            0.16, 0.12, 0.44, 0.72, 0.78, 0.69, 0.72, 0.96, 1.19, 1.17, 1.0, 0.45,
        ],
    }
}

fn side_shade(rig: &str, x: f64, y: f64) -> f64 {
    let table: [f64; 12] = side_table(rig);
    let cell: f64 = y.atan2(x).to_degrees().rem_euclid(360.0) / 30.0;
    let low: usize = cell.floor() as usize % 12;
    let along: f64 = cell - cell.floor();
    table[low] * (1.0 - along) + table[(low + 1) % 12] * along
}

/// The upright box a shape fills on the slide, and its clockwise turn there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SceneFrame {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) rotation_deg: f64,
}

struct Projection {
    rows: Rows,
    lens: Lens,
    zoom: f64,
    lift: f64,
    centre: Point,
    half: Point,
    turn: Point,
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
            shadow: None,
            top_bevel: None,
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

/// Lighten a shape's paint the way the scene's rig does.
fn light(shape: &mut Shape, shade: FrontShade) {
    shape.fill = shape.fill.map(|color| shade.apply(color));
    if let Some(gradient) = &mut shape.gradient_fill {
        for stop in &mut gradient.stops {
            stop.color = shade.apply(stop.color);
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
                    shadow: None,
                    top_bevel: None,
                }),
            });
        }
        split.push(element);
    }
    split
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
    let shade: FrontShade = scene.front_shade(&projection.rows);
    let seen_from_behind: bool = projection.rows[2][2] < 0.0;
    let mut elements: Vec<FixedElement> = split_text_boxes(elements);
    let contour: Option<BorderSide> = scene
        .contour_color
        .filter(|_| scene.contour_width > 0.0)
        .map(|color| BorderSide {
            width: scene.contour_width,
            color,
            style: BorderLineStyle::Solid,
            join: LineJoin::default(),
            cap: LineCap::default(),
        });
    for element in &mut elements {
        if let FixedElementKind::Shape(shape) = &mut element.kind {
            light(shape, shade);
            let lined: bool = shape
                .stroke
                .as_ref()
                .is_some_and(|line| line.style != BorderLineStyle::None);
            if !lined && let Some(contour) = &contour {
                shape.stroke = Some(contour.clone());
            }
        }
    }

    let mut shown: Vec<FixedElement> = side_faces(&elements, scene, &projection);
    if scene.wireframe && scene.depth > 0.0 {
        return shown;
    }
    if scene.faces_viewer() {
        shown.extend(elements);
        return shown;
    }
    let depth: f64 = if seen_from_behind { scene.depth } else { 0.0 };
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
                            .map(|(x, y)| projection.see((x + middle.0, y + middle.1), depth))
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
                            top_bevel: None,
                            ..shape
                        };
                    }
                    shown.push(path);
                }
            }
            // The text is on the front, which is now turned away.
            FixedElementKind::TextBox(_) if seen_from_behind => {}
            _ => {
                let (x, y) = projection.see(middle, depth);
                let matrix: [f64; 4] = projection.slope(middle);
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

/// Turn a text body by the camera of its own `a:bodyPr/a:scene3d`, which
/// looks at the block of text rather than at the shape's box.
pub(super) fn show_text_scene(elements: Vec<FixedElement>, scene: &Scene3d) -> Vec<FixedElement> {
    let frame = SceneFrame {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
        rotation_deg: 0.0,
    };
    let matrix: [f64; 4] = Projection::new(scene, &frame).slope((0.0, 0.0));
    let unmoved: bool = [1.0, 0.0, 0.0, 1.0]
        .iter()
        .zip(matrix)
        .all(|(rest, value)| (rest - value).abs() < 1e-4);
    if unmoved || !matrix.iter().all(|value| value.is_finite()) {
        return elements;
    }
    let mut elements: Vec<FixedElement> = split_text_boxes(elements);
    for element in &mut elements {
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

/// The faces an extrusion adds behind the front one, farthest first.
fn side_faces(
    elements: &[FixedElement],
    scene: &Scene3d,
    projection: &Projection,
) -> Vec<FixedElement> {
    if scene.depth <= 0.0 {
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
    let rings: Vec<(Vec<Point>, bool)> = rings
        .into_iter()
        .map(|(ring, closed)| {
            let ring = ring
                .into_iter()
                .map(|(x, y)| (x + middle.0, y + middle.1))
                .collect();
            (ring, closed)
        })
        .collect();
    if scene.wireframe {
        return wireframe(&rings, scene, projection);
    }

    struct Face {
        points: Vec<(Point, Point)>,
        shade: f64,
        depth: f64,
        edges: usize,
    }
    /// Neighbouring edges this alike in brightness share one face.
    const SHADE_STEP: f64 = 0.03;
    let rig: &str = scene.rig.as_deref().unwrap_or("threePt");
    let mut faces: Vec<Face> = Vec::new();
    for (ring, closed) in &rings {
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
            let row = |r: &[f64; 3]| r[0] * nx + r[1] * ny;
            let (front, back) = (projection.see(from, 0.0), projection.see(from, scene.depth));
            let next: Point = projection.see(to, 0.0);
            let turned_away: bool = (next.0 - front.0) * (back.1 - front.1)
                - (next.1 - front.1) * (back.0 - front.0)
                > 0.0;
            let sign: f64 = if turned_away { -1.0 } else { 1.0 };
            let shade: f64 = side_shade(
                rig,
                sign * row(&projection.rows[0]),
                sign * row(&projection.rows[1]),
            );
            let middle: Point = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
            let depth: f64 = projection.depth_of(middle, scene.depth / 2.0);
            let end: (Point, Point) = (next, projection.see(to, scene.depth));
            match &mut open {
                Some((face, facing))
                    if *facing == turned_away && (face.shade - shade).abs() < SHADE_STEP =>
                {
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
                        },
                        turned_away,
                    ));
                }
            }
        }
        faces.extend(open.map(|(face, _)| face));
    }
    faces.sort_by(|a, b| (a.depth / a.edges as f64).total_cmp(&(b.depth / b.edges as f64)));
    faces
        .into_iter()
        .filter_map(|face| {
            let mut outline: Vec<Point> = face.points.iter().map(|pair| pair.0).collect();
            outline.extend(face.points.iter().rev().map(|pair| pair.1));
            let mut element: FixedElement = slide_path(vec![(outline, true)])?;
            if let FixedElementKind::Shape(shape) = &mut element.kind {
                shape.fill = Some(
                    FrontShade {
                        diffuse: face.shade,
                        gloss: 0.0,
                    }
                    .apply(color),
                );
            }
            Some(element)
        })
        .collect()
}

/// A legacy wire frame: the edges alone, in hairlines.
fn wireframe(
    rings: &[(Vec<Point>, bool)],
    scene: &Scene3d,
    projection: &Projection,
) -> Vec<FixedElement> {
    /// A smooth outline has no corners to join front to back at.
    const MAX_CORNERS: usize = 12;
    let mut lines: Vec<(Vec<Point>, bool)> = Vec::new();
    for (ring, closed) in rings {
        let seen = |depth: f64| -> Vec<Point> {
            ring.iter()
                .map(|&point| projection.see(point, depth))
                .collect()
        };
        lines.push((seen(0.0), *closed));
        lines.push((seen(scene.depth), *closed));
        if ring.len() <= MAX_CORNERS {
            lines.extend(ring.iter().map(|&corner| {
                let ends = vec![
                    projection.see(corner, 0.0),
                    projection.see(corner, scene.depth),
                ];
                (ends, false)
            }));
        }
    }
    let mut element: Option<FixedElement> = slide_path(lines);
    if let Some(FixedElement {
        kind: FixedElementKind::Shape(shape),
        ..
    }) = &mut element
    {
        shape.stroke = Some(BorderSide {
            width: 0.24,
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
