//! A worksheet chart in three dimensions (`<c:bar3DChart>`,
//! `<c:line3DChart>`, `<c:area3DChart>`), as Excel on Windows prints it: the
//! plot is a box seen a little from the right and from above, either with
//! right-angled axes, its depth drawn slantwise, or in perspective.
//!
//! The front of the box is laid out like a flat plot, so a point is given in
//! three coordinates: across and down the front from its top left corner, and
//! back from it.

use super::*;
use crate::ir::{ChartAreaGradient, ChartBarShape, ChartView3d};

/// What the walls and bars keep clear of the plot area: left, top, right and
/// bottom.
const SLANTED_INSETS: [f64; 4] = [1.9, 3.0, 3.0, 1.9];
/// How much farther than at a distance where the box just fills the plot area
/// the viewer stands.
const VIEW_CLEARANCE: f64 = 1.028;
/// The field of view as the file states it, twice the degrees that the height
/// of the plot area takes.
const FIELD_RANGE: std::ops::RangeInclusive<f64> = 1.0..=240.0;
/// How dark each side of a solid is painted, the front being the series' own
/// colour.
const TOP_SHADE: f64 = 0.755;
const RIGHT_SHADE: f64 = 0.635;
const LEFT_SHADE: f64 = 0.9;
const BOTTOM_SHADE: f64 = 0.5;
/// The sides a round bar is drawn with.
const ROUND_SIDES: usize = 32;
/// With more bars than this, round ones are drawn square: at a few to the
/// point nothing of the shape shows.
const MAX_ROUND_BARS: usize = 5_000;
/// From the depth axis to its labels, with right-angled axes and without.
const SLANTED_DEPTH_LABEL_PT: f64 = 11.8;
const DEPTH_LABEL_PT: f64 = 5.9;
/// What the latter adds for the text size, and for that and how flat the axis
/// lies on the page: measured at 17 poses.
const DEPTH_LABEL_SIZE_SHARE: f64 = 0.05;
const DEPTH_LABEL_SLOPE_SHARE: f64 = 0.41;
/// How far across to how far down the depth axis runs where its labels hang
/// under it: between 1.1 and 2.2.
const FLAT_DEPTH_AXIS: f64 = 1.6;
/// What the depth axis' labels take off the plot besides the widest.
const DEPTH_LABEL_TRAIL_PT: f64 = 1.7;

/// How much longer than a flat chart's a value axis has to run to keep its
/// labels: 124pt are too short for nine intervals of 10pt ones, 126pt are not.
const VALUE_LABELS_PT: f64 = 6.0;

type Point = [f64; 3];

/// What a level category label keeps clear of its slot under a 3-D plot on a
/// slide.
const LABEL_CLEARANCE_PT: f64 = 5.25;
/// How wide PowerPoint takes the category labels' slots for, all together,
/// along an edge `edge` long: a share of it for each label, also where the
/// points stand on the ticks and the first and last have half a slot.
pub(super) fn label_run(chart: &Chart, edge: f64) -> f64 {
    let slot: f64 = edge / chart.categories.len().max(1) as f64;
    (slot - LABEL_CLEARANCE_PT) * category_spans(chart).max(1.0)
}

/// How much wider PowerPoint draws a 3-D plot's gridlines than they state.
const SLIDE_GRIDLINE_SCALE: f64 = 1.9;

/// The stroke of a gridline on the walls.
fn wall_stroke(line: ChartLine, on_slide: bool) -> Option<String> {
    let scaled: ChartLine = match line {
        ChartLine::Explicit {
            width_pt: Some(width),
            color,
            alpha,
        } if on_slide => ChartLine::Explicit {
            width_pt: Some(width * SLIDE_GRIDLINE_SCALE),
            color,
            alpha,
        },
        other => other,
    };
    chart_chrome_stroke(scaled)
}

/// The view `chart` is drawn in here, if it is.
pub(super) fn view_of(chart: &Chart) -> Option<ChartView3d> {
    let details: &crate::ir::ChartAxisDetails = &chart.axis_details;
    let family: &ChartType = &chart.chart_type;
    let one_family: bool = chart
        .series
        .iter()
        .all(|series| chart.plot_type_of(series) == family);
    details.view_3d.filter(|view| {
        one_family
            && !chart.categories.is_empty()
            && !details.pose.value_reversed
            && !details.pose.category_reversed
            && chart.data_table.is_none()
            && chart_secondary_axis(chart).is_none()
            && (0.0..=90.0).contains(&view.elevation_deg)
            && (0.0..90.0).contains(&view.turn_deg)
            && matches!(
                family,
                ChartType::Bar | ChartType::Column | ChartType::Line | ChartType::Area
            )
    })
}

/// The chart an automatic value axis is read from. Excel leaves no headroom
/// past a 3-D chart's outermost marks, where a flat chart's clears them by a
/// twentieth, so the marks are taken that much closer to zero.
pub(super) fn without_headroom(mut chart: Chart) -> Chart {
    for value in chart
        .series
        .iter_mut()
        .flat_map(|series| &mut series.values)
    {
        *value /= 1.05 + 1e-9;
    }
    chart
}

/// How much farther than 10pt names those of `size` stand from the depth axis
/// of a chart in perspective: measured at 14pt and 18pt.
fn larger_text_gap(size: f64) -> f64 {
    0.55 * (size - 10.0).max(0.0)
}

/// The room the names along the depth axis take beside the plot.
pub(super) fn depth_labels_width(chart: &Chart, view: &ChartView3d, face: &Face) -> f64 {
    if !names_series(chart, view) {
        return 0.0;
    }
    let names: Vec<String> = (0..chart.series.len())
        .map(|s| series_name(chart, s))
        .collect();
    face.widest(&names) + DEPTH_LABEL_TRAIL_PT + larger_text_gap(face.size)
}

fn names_series(chart: &Chart, view: &ChartView3d) -> bool {
    view.in_depth && view.series_axis && !chart.series.is_empty()
}

fn series_name(chart: &Chart, s: usize) -> String {
    (chart.series[s].name.clone()).unwrap_or_else(|| default_series_name(chart, s))
}

/// The box and how its points land on the page.
pub(super) struct Scene<'a> {
    chart: &'a Chart,
    view: ChartView3d,
    horizontal: bool,
    /// The box' extent across, down and back.
    size: Point,
    /// One series' slot along the depth.
    slot: f64,
    scale: f64,
    shift: (f64, f64),
    /// The viewer's distance from the box' centre; `None` with right-angled
    /// axes.
    distance: Option<f64>,
    /// How far the box' centre stands right of and above the line of sight.
    pan: (f64, f64),
}

impl<'a> Scene<'a> {
    /// The box filling the plot area `plot`.
    pub(super) fn new(chart: &'a Chart, view: ChartView3d, plot: Plot) -> Self {
        let horizontal: bool = matches!(chart.chart_type, ChartType::Bar);
        let categories: f64 = chart.categories.len().max(1) as f64;
        let slots: f64 = if view.in_depth {
            chart.series.len().max(1) as f64
        } else {
            1.0
        };
        // A row of series takes a category's band each; bars side by side
        // are as deep as they are wide, besides the gap.
        let bands: f64 = match chart.chart_type {
            ChartType::Bar | ChartType::Column if !view.in_depth => {
                band_bars(1.0, chart.series.len(), chart.bar_band_layout).thickness
                    * (1.0 + view.gap_depth_percent / 100.0)
            }
            _ => 1.0,
        };
        let slot_of = |run: f64| run / categories * bands * view.depth_percent / 100.0;
        // The front keeps the plot area's proportions, unless the file states
        // others. A row of series takes some of the height: the front is as
        // high as half the categories and series together, in whole ones,
        // out of the categories.
        let share: f64 = if view.in_depth {
            ((categories + slots) / 2.0).floor() / categories
        } else {
            1.0
        };
        let height: f64 = match view.height_percent {
            Some(percent) if !horizontal => plot.w * share * percent / 100.0,
            _ => plot.h * share,
        };
        // Bars lie along the width, which the percentage then measures.
        let width: f64 = match view.height_percent {
            Some(percent) if horizontal => plot.h * share * percent / 100.0,
            _ => plot.w,
        };
        let size: Point = [
            width,
            height,
            slots * slot_of(if horizontal { height } else { plot.w }),
        ];
        let mut scene = Self {
            chart,
            view,
            horizontal,
            size,
            slot: size[2] / slots,
            scale: 1.0,
            shift: (0.0, 0.0),
            distance: None,
            pan: (0.0, 0.0),
        };
        if let Some(field) = view.perspective {
            scene.stand_back(field, plot);
            return scene;
        }
        let corners: Vec<(f64, f64)> = (0..8)
            .map(|corner| {
                scene.page([
                    if corner & 1 == 0 { 0.0 } else { size[0] },
                    if corner & 2 == 0 { 0.0 } else { size[1] },
                    if corner & 4 == 0 { 0.0 } else { size[2] },
                ])
            })
            .collect();
        let edge = |pick: fn(&(f64, f64)) -> f64| -> (f64, f64) {
            let run = || corners.iter().map(pick);
            (
                run().fold(f64::MAX, f64::min),
                run().fold(f64::MIN, f64::max),
            )
        };
        let ((left, right), (top, bottom)) = (edge(|p| p.0), edge(|p| p.1));
        let [inset_l, inset_t, inset_r, inset_b] = SLANTED_INSETS;
        let room: (f64, f64) = (
            (plot.w - inset_l - inset_r).max(1.0),
            (plot.h - inset_t - inset_b).max(1.0),
        );
        let scale: f64 = (room.0 / (right - left)).min(room.1 / (bottom - top));
        scene.scale = scale;
        scene.shift = (
            plot.x + inset_l + (room.0 - scale * (right + left)) / 2.0,
            plot.y + inset_t + (room.1 - scale * (bottom + top)) / 2.0,
        );
        scene
    }

    /// Take the viewer to where the box fills `plot`, seen at `field`: the
    /// line of sight meets the middle of the plot area, and the box is centred
    /// between the edges that it would touch from as near as it can be seen
    /// whole.
    fn stand_back(&mut self, field: f64, plot: Plot) {
        let field: f64 = field.clamp(*FIELD_RANGE.start(), *FIELD_RANGE.end());
        let rise: f64 = (field / 4.0).to_radians().tan();
        let slopes: (f64, f64) = (rise * plot.w / plot.h.max(1.0), rise);
        let corners: Vec<Point> = (0..8)
            .map(|corner| {
                self.seen([
                    if corner & 1 == 0 { 0.0 } else { self.size[0] },
                    if corner & 2 == 0 { 0.0 } else { self.size[1] },
                    if corner & 4 == 0 { 0.0 } else { self.size[2] },
                ])
            })
            .collect();
        // How near the viewer may come, and how far off the line of sight the
        // box' centre then stands.
        let fit = |axis: usize, slope: f64| -> (f64, f64) {
            let reach = |side: f64| -> f64 {
                corners
                    .iter()
                    .map(|corner| side * corner[axis] + slope * corner[2])
                    .fold(f64::MIN, f64::max)
            };
            let (after, before): (f64, f64) = (reach(1.0), reach(-1.0));
            ((after + before) / (2.0 * slope), (before - after) / 2.0)
        };
        let (across, up): ((f64, f64), (f64, f64)) = (fit(0, slopes.0), fit(1, slopes.1));
        let distance: f64 = (VIEW_CLEARANCE * across.0.max(up.0)).max(1.0);
        self.pan = (across.1, up.1);
        self.distance = Some(distance);
        self.scale = plot.h / 2.0 / rise / distance;
        self.shift = (plot.x + plot.w / 2.0, plot.y + plot.h / 2.0);
    }

    /// `point` as seen from the front of the turned box: right of its centre,
    /// above it and nearer than it.
    fn seen(&self, [x, y, z]: Point) -> Point {
        let (elevation, turn): (f64, f64) = (
            self.view.elevation_deg.to_radians(),
            self.view.turn_deg.to_radians(),
        );
        let (x, up, near): (f64, f64, f64) = (
            x - self.size[0] / 2.0,
            self.size[1] / 2.0 - y,
            self.size[2] / 2.0 - z,
        );
        let level: f64 = x * turn.sin() + near * turn.cos();
        [
            x * turn.cos() - near * turn.sin(),
            up * elevation.cos() - level * elevation.sin(),
            up * elevation.sin() + level * elevation.cos(),
        ]
    }

    /// How long the value axis runs on the page, about, less what a 3-D
    /// axis' labels need besides a flat one's.
    pub(super) fn value_run(&self) -> f64 {
        let labels: f64 = if self.chart.axis_details.on_slide && !self.horizontal {
            0.0
        } else {
            VALUE_LABELS_PT
        };
        self.scale * self.size[usize::from(!self.horizontal)] - labels
    }

    /// [`label_run`] of the box's front edge.
    pub(super) fn label_run(&self) -> f64 {
        let [w, h, _] = self.size;
        let (from, to) = (self.page([0.0, h, 0.0]), self.page([w, h, 0.0]));
        label_run(self.chart, (to.0 - from.0).abs())
    }

    fn page(&self, [x, y, z]: Point) -> (f64, f64) {
        let (elevation, turn): (f64, f64) = (
            self.view.elevation_deg.to_radians(),
            self.view.turn_deg.to_radians(),
        );
        let (at_x, at_y): (f64, f64) = match self.distance {
            None => (x + z * turn.sin(), y - z * elevation.sin()),
            Some(distance) => {
                let [right, up, near]: Point = self.seen([x, y, z]);
                let shrink: f64 = distance / (distance - near).max(distance / 10.0);
                ((right + self.pan.0) * shrink, -(up + self.pan.1) * shrink)
            }
        };
        (
            self.shift.0 + self.scale * at_x,
            self.shift.1 + self.scale * at_y,
        )
    }

    /// The direction from `point` to the viewer.
    fn toward_viewer(&self, point: Point) -> Point {
        let (elevation, turn): (f64, f64) = (
            self.view.elevation_deg.to_radians(),
            self.view.turn_deg.to_radians(),
        );
        match self.distance {
            None => [turn.sin(), -elevation.sin(), -1.0],
            Some(distance) => {
                let (right, up): (f64, f64) = (-self.pan.0, -self.pan.1);
                let level: f64 = distance * elevation.cos() - up * elevation.sin();
                let eye: Point = [
                    self.size[0] / 2.0 + level * turn.sin() + right * turn.cos(),
                    self.size[1] / 2.0 - distance * elevation.sin() - up * elevation.cos(),
                    self.size[2] / 2.0 - level * turn.cos() + right * turn.sin(),
                ];
                [eye[0] - point[0], eye[1] - point[1], eye[2] - point[2]]
            }
        }
    }

    /// How far along its axis the middle of category `index` stands: on a
    /// tick, or between two.
    fn category_share(&self, index: usize) -> f64 {
        let half: f64 = if points_on_ticks(self.chart) {
            0.0
        } else {
            0.5
        };
        (index as f64 + half) / category_spans(self.chart).max(1.0)
    }

    fn write_line(&self, out: &mut String, points: &[Point], stroke: &str) {
        let points: Vec<(f64, f64)> = points.iter().map(|point| self.page(*point)).collect();
        let _ = writeln!(
            out,
            "#place(top + left, curve(stroke: {stroke}, {}))",
            polyline_curve_segments(&points)
        );
    }

    /// One flat side of a solid, unless it faces away. `both` paints a sheet
    /// seen from either side.
    fn write_side(&self, out: &mut String, corners: &[Point], color: Color, both: bool) {
        self.write_shaded_side(out, corners, color, None, both);
    }

    /// [`Self::write_side`] of a solid painted with `gradient`, upright.
    fn write_shaded_side(
        &self,
        out: &mut String,
        corners: &[Point],
        color: Color,
        gradient: Option<ChartAreaGradient>,
        both: bool,
    ) {
        let full: Color = color;
        let normal: Point = cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]));
        let length: f64 = dot(normal, normal).sqrt();
        if length <= 0.0 {
            return;
        }
        let mut normal: Point = normal.map(|part| part / length);
        if dot(normal, self.toward_viewer(corners[0])) <= 0.0 {
            if !both {
                return;
            }
            normal = normal.map(|part| -part);
        }
        // A shaded side runs from the gradient's start at its foot to its end
        // at its head, which is all that shows from above.
        let level: bool = normal[1].abs() > 0.99;
        let color: Color = match gradient {
            Some(gradient) if normal[1] < 0.0 => gradient.end,
            Some(gradient) => gradient.start,
            None => color,
        };
        let mut color: Color = shaded(color, normal);
        if both && matches!(self.chart.chart_type, ChartType::Line) {
            color = blend(color, full);
        }
        let paint: String = match gradient.filter(|_| !level) {
            Some(gradient) => chart_area_fill(
                &ChartAreaFill::Gradient(ChartAreaGradient {
                    start: shaded(gradient.start, normal),
                    end: shaded(gradient.end, normal),
                    ..gradient
                }),
                None,
            ),
            None => rgb(&color),
        };
        let points: Vec<(f64, f64)> = corners.iter().map(|corner| self.page(*corner)).collect();
        // The sides share their edges, so a hairline closes the seams.
        let _ = writeln!(
            out,
            "#place(top + left, curve(fill: {paint}, stroke: 0.25pt + {paint}, {}, curve.close()))",
            polyline_curve_segments(&points)
        );
    }

    /// Gridlines over the floor or a side wall and up the back wall.
    fn write_walls(&self, out: &mut String, scale: ValueScale) {
        let details: &crate::ir::ChartAxisDetails = &self.chart.axis_details;
        let [w, h, d] = self.size;
        let up = |y: f64| [[0.0, y, 0.0], [0.0, y, d], [w, y, d]];
        let across = |x: f64| [[x, h, 0.0], [x, h, d], [x, 0.0, d]];
        if let Some(stroke) = details
            .category_gridline
            .and_then(|line| wall_stroke(line, details.on_slide))
        {
            let count: usize = category_spans(self.chart) as usize;
            for boundary in 0..=count {
                let share: f64 = boundary as f64 / count.max(1) as f64;
                if self.horizontal {
                    self.write_line(out, &up(share * h), &stroke);
                } else {
                    self.write_line(out, &across(share * w), &stroke);
                }
            }
        }
        if let Some(stroke) = details
            .value_gridline
            .and_then(|line| wall_stroke(line, details.on_slide))
        {
            for tick in scale.ticks() {
                let share: f64 = scale.fraction(tick);
                if self.horizontal {
                    self.write_line(out, &across(share * w), &stroke);
                } else {
                    self.write_line(out, &up((1.0 - share) * h), &stroke);
                }
            }
        }
    }

    /// The two ends of a mark along the depth, `slot` slots back.
    fn depth_of(&self, slot: usize) -> (f64, f64) {
        let mark: f64 = self.slot / (1.0 + self.view.gap_depth_percent / 100.0);
        let near: f64 = slot as f64 * self.slot + (self.slot - mark) / 2.0;
        (near, near + mark)
    }

    fn color_of(&self, s: usize, index: usize) -> Color {
        let series: &crate::ir::ChartSeries = &self.chart.series[s];
        let own: Option<Color> = if self.chart.vary_colors {
            series
                .fill_for_point(index)
                .or_else(|| accent(self.chart, index))
        } else {
            series
                .fill_for_point(index)
                .or_else(|| accent(self.chart, s))
        };
        own.unwrap_or_else(|| Color::new(0x5b, 0x9b, 0xd5))
    }

    /// The series, from the back of the box to the front.
    fn write_marks(&self, out: &mut String, scale: ValueScale) {
        let [w, h, _] = self.size;
        let mut flat: Chart = self.chart.clone();
        if self.view.in_depth {
            flat.bar_band_layout.overlap_percent = 100.0;
        }
        let canvas = Canvas {
            chart: &flat,
            frame: (w, h),
            room: (w, h),
            plot: Plot {
                x: 0.0,
                y: 0.0,
                w,
                h,
            },
            horizontal: self.horizontal,
            primary: scale,
            secondary: None,
            x_scale: None,
        };
        let count: usize = self.chart.series.len();
        let slots: Vec<Vec<usize>> = if self.view.in_depth {
            (0..count).rev().map(|s| vec![s]).collect()
        } else {
            vec![(0..count).collect()]
        };
        let bars: bool = matches!(self.chart.chart_type, ChartType::Bar | ChartType::Column);
        if !bars {
            for members in &slots {
                let depth: (f64, f64) =
                    self.depth_of(if self.view.in_depth { members[0] } else { 0 });
                for s in members {
                    self.write_band(out, &canvas, *s, depth);
                }
            }
            return;
        }
        // Each slot's bars by category, the farthest slot first.
        let mut rows: Vec<Vec<(usize, usize, Plot)>> = vec![Vec::new(); slots.len()];
        for index in 0..self.chart.categories.len() {
            let mut rects: Vec<(usize, Plot)> = canvas
                .bar_rects(ChartValueAxisRole::Primary, index)
                .into_iter()
                .filter(|(s, _)| {
                    self.chart.series[*s].value_at_point(index).is_some()
                        && self.chart.series[*s].paints_fill_for_point(index)
                })
                .collect();
            // Nearer bars hide farther ones: those to the right, and those
            // higher up.
            rects.sort_by(|(_, a), (_, b)| {
                if self.horizontal {
                    b.y.total_cmp(&a.y).then(a.x.total_cmp(&b.x))
                } else {
                    a.x.total_cmp(&b.x).then(b.y.total_cmp(&a.y))
                }
            });
            for (s, rect) in rects {
                let row: usize = if self.view.in_depth { count - 1 - s } else { 0 };
                rows[row].push((s, index, rect));
            }
        }
        for (members, row) in slots.iter().zip(rows) {
            let depth: (f64, f64) = self.depth_of(if self.view.in_depth { members[0] } else { 0 });
            for (s, index, rect) in row {
                let negative: bool = self.chart.series[s]
                    .value_at_point(index)
                    .is_some_and(|value| value < 0.0);
                let series: &crate::ir::ChartSeries = &self.chart.series[s];
                let color: Color = self.color_of(s, index);
                let gradient: Option<ChartAreaGradient> = match series.fill_for_point(index) {
                    Some(_) => None,
                    None => look::gradient(series, color),
                };
                self.write_bar(out, rect, depth, negative, (color, gradient));
            }
        }
    }

    /// A bar standing on `rect`'s foot: a block, or a shape turned about its
    /// own axis, that keeps its girth or comes to a point.
    fn write_bar(
        &self,
        out: &mut String,
        rect: Plot,
        (near, far): (f64, f64),
        negative: bool,
        (color, gradient): (Color, Option<ChartAreaGradient>),
    ) {
        let shape: ChartBarShape = self.view.shape;
        let bars: usize = self.chart.categories.len() * self.chart.series.len();
        let round: bool = bars <= MAX_ROUND_BARS
            && matches!(shape, ChartBarShape::Cylinder | ChartBarShape::Cone);
        let pointed: bool = matches!(shape, ChartBarShape::Pyramid | ChartBarShape::Cone);
        // The girth, as shares of half its extent across and back, turning
        // from the front to the left.
        let girth: Vec<(f64, f64)> = if round {
            (0..ROUND_SIDES)
                .map(|side| {
                    let turn: f64 = std::f64::consts::TAU * side as f64 / ROUND_SIDES as f64;
                    (-turn.sin(), -turn.cos())
                })
                .collect()
        } else {
            vec![(1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
        };
        let middle: f64 = (near + far) / 2.0;
        let (foot, tip): (f64, f64) = match (self.horizontal, negative) {
            (true, false) => (rect.x, rect.right()),
            (true, true) => (rect.right(), rect.x),
            (false, false) => (rect.bottom(), rect.y),
            (false, true) => (rect.y, rect.bottom()),
        };
        let at = |(across, back): (f64, f64), along: f64, wide: f64| -> Point {
            let z: f64 = middle + wide * back * (far - near) / 2.0;
            if self.horizontal {
                [
                    along,
                    rect.y + rect.h / 2.0 + wide * across * rect.h / 2.0,
                    z,
                ]
            } else {
                [
                    rect.x + rect.w / 2.0 + wide * across * rect.w / 2.0,
                    along,
                    z,
                ]
            }
        };
        let ends: [(f64, f64); 2] = [(foot, 1.0), (tip, if pointed { 0.0 } else { 1.0 })];
        let centre: Point = at((0.0, 0.0), (foot + tip) / 2.0, 1.0);
        let mut sides: Vec<Vec<Point>> = (0..girth.len())
            .map(|side| {
                let next: usize = (side + 1) % girth.len();
                let mut corners: Vec<Point> = vec![
                    at(girth[side], ends[0].0, ends[0].1),
                    at(girth[next], ends[0].0, ends[0].1),
                    at(girth[next], ends[1].0, ends[1].1),
                ];
                if !pointed {
                    corners.push(at(girth[side], ends[1].0, ends[1].1));
                }
                corners
            })
            .collect();
        for (along, wide) in ends {
            if wide > 0.0 {
                sides.push(girth.iter().map(|turn| at(*turn, along, wide)).collect());
            }
        }
        for mut corners in sides {
            // Wind every side so that its normal leaves the solid.
            let normal: Point = cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]));
            if dot(normal, sub(corners[0], centre)) < 0.0 {
                corners.reverse();
            }
            self.write_shaded_side(out, &corners, color, gradient, false);
        }
    }

    /// A line as a ribbon, an area as a slab.
    fn write_band(&self, out: &mut String, canvas: &Canvas, s: usize, (near, far): (f64, f64)) {
        let area: bool = matches!(self.chart.chart_type, ChartType::Area);
        let color: Color = self.color_of(s, 0);
        let path: Vec<(usize, (f64, f64))> = canvas
            .paths(s)
            .into_iter()
            .flatten()
            .map(|(index, (_, y))| (index, (self.category_share(index) * self.size[0], y)))
            .collect();
        for pair in path.windows(2) {
            let ((_, a), (_, b)) = (pair[0], pair[1]);
            self.write_side(
                out,
                &[
                    [a.0, a.1, near],
                    [b.0, b.1, near],
                    [b.0, b.1, far],
                    [a.0, a.1, far],
                ],
                color,
                true,
            );
        }
        if !area || path.len() < 2 {
            return;
        }
        let base = |index: usize| -> f64 {
            let span: Option<Span> = canvas.span(s, index);
            let at: f64 = span.map_or(0.0, |span| canvas.primary.fraction(span.base));
            (1.0 - at) * self.size[1]
        };
        let (last, (x, y)) = path[path.len() - 1];
        self.write_side(
            out,
            &[
                [x, y, near],
                [x, base(last), near],
                [x, base(last), far],
                [x, y, far],
            ],
            color,
            true,
        );
        let mut front: Vec<Point> = path.iter().map(|(_, (x, y))| [*x, *y, near]).collect();
        front.extend(
            path.iter()
                .rev()
                .map(|(index, (x, _))| [*x, base(*index), near]),
        );
        // Its first corners can lie in one line, so the front's shade is
        // stated rather than read from them.
        let paint: String = rgb(&color);
        let points: Vec<(f64, f64)> = front.iter().map(|corner| self.page(*corner)).collect();
        let _ = writeln!(
            out,
            "#place(top + left, curve(fill: {paint}, {}, curve.close()))",
            polyline_curve_segments(&points)
        );
    }

    /// The axes along the front's left and lower edges, and the depth axis.
    fn write_axes(&self, out: &mut String, scale: ValueScale) {
        let chart: &Chart = self.chart;
        let [w, h, d] = self.size;
        let left = |share: f64| [0.0, (1.0 - share) * h, 0.0];
        let foot = |share: f64| [share * w, h, 0.0];
        let count: usize = category_spans(chart) as usize;
        let mut axis = |line: ChartLine,
                        mark: crate::ir::AxisTickMark,
                        size: f64,
                        upright: bool,
                        shares: Vec<f64>| {
            let Some(stroke) = chart_chrome_stroke(line) else {
                return;
            };
            let place = |share: f64| if upright { left(share) } else { foot(share) };
            self.write_line(out, &[place(0.0), place(1.0)], &stroke);
            let Some((outward, inward)) = tick_reach(mark, size) else {
                return;
            };
            for share in shares {
                let (x, y): (f64, f64) = self.page(place(share));
                let (from, to) = if upright {
                    ((x - outward, y), (x + inward, y))
                } else {
                    ((x, y + outward), (x, y - inward))
                };
                write_rule(out, from, to, &stroke);
            }
        };
        if !chart.value_axis_deleted {
            axis(
                chart.value_axis_line,
                chart.value_axis_major_tick_mark,
                chart_axis_text_pt(chart, chart.value_axis_text_style),
                !self.horizontal,
                scale
                    .ticks()
                    .iter()
                    .map(|tick| scale.fraction(*tick))
                    .collect(),
            );
        }
        if !chart.category_axis_deleted {
            axis(
                chart.category_axis_line,
                chart.category_axis_major_tick_mark,
                chart_axis_text_pt(chart, chart.category_axis_text_style),
                self.horizontal,
                (0..=count)
                    .map(|at| at as f64 / count.max(1) as f64)
                    .collect(),
            );
        }
        if names_series(chart, &self.view)
            && let Some(stroke) = chart_chrome_stroke(chart.category_axis_line)
        {
            self.write_line(out, &[[w, h, 0.0], [w, h, d]], &stroke);
            let size: f64 = chart_axis_text_pt(chart, chart.category_axis_text_style);
            let mark = chart.category_axis_major_tick_mark;
            if let Some((outward, inward)) = tick_reach(mark, size) {
                for boundary in 0..=chart.series.len() {
                    let (x, y): (f64, f64) = self.page([w, h, boundary as f64 * self.slot]);
                    write_rule(out, (x - inward, y), (x + outward, y), &stroke);
                }
            }
        }
    }

    pub(super) fn write(&self, out: &mut String, scale: ValueScale) {
        self.write_walls(out, scale);
        self.write_axes(out, scale);
        self.write_marks(out, scale);
        self.write_labels(out, scale);
    }

    /// The data labels, each over the end of its mark.
    fn write_labels(&self, out: &mut String, scale: ValueScale) {
        let [w, h, _] = self.size;
        let canvas = Canvas {
            chart: self.chart,
            frame: (w, h),
            room: (w, h),
            plot: Plot {
                x: 0.0,
                y: 0.0,
                w,
                h,
            },
            horizontal: self.horizontal,
            primary: scale,
            secondary: None,
            x_scale: None,
        };
        for index in 0..self.chart.categories.len() {
            let rects: Vec<(usize, Plot)> = canvas.bar_rects(ChartValueAxisRole::Primary, index);
            let total: f64 =
                category_total(rects.iter().map(|(s, _)| &self.chart.series[*s]), index);
            for (s, rect) in rects {
                let (near, far): (f64, f64) = self.depth_of(if self.view.in_depth { s } else { 0 });
                let middle: f64 = (near + far) / 2.0;
                let (from, to): ((f64, f64), (f64, f64)) = (
                    self.page([rect.x, rect.y, middle]),
                    self.page([rect.right(), rect.bottom(), middle]),
                );
                let seen = Plot {
                    x: from.0,
                    y: from.1.min(to.1),
                    w: to.0 - from.0,
                    h: (to.1 - from.1).abs(),
                };
                // The bar runs along the turned box, not the flat plot.
                let backward: bool =
                    scale.reversed != canvas.is_negative(&self.chart.series[s], index);
                let (low, high): (f64, f64) = if self.horizontal {
                    (seen.x, seen.right())
                } else {
                    (seen.bottom(), seen.y)
                };
                let (foot, tip): (f64, f64) = if backward { (high, low) } else { (low, high) };
                let ends = BarEnds {
                    foot,
                    tip,
                    backward,
                };
                canvas.write_bar_label(out, (s, index), seen, ends, total, None);
            }
        }
    }

    /// [`Face::axis_seat`]; on a slide a label beside an axis in perspective is
    /// not lifted.
    pub(super) fn axis_seat(&self, face: &Face) -> f64 {
        if self.chart.axis_details.on_slide && self.distance.is_some() {
            face.seat()
        } else {
            face.axis_seat(self.chart)
        }
    }

    /// Where the value `share` of the way along its axis is labelled from.
    pub(super) fn value_place(&self, share: f64) -> (f64, f64) {
        if self.horizontal {
            self.page([share * self.size[0], self.size[1], 0.0])
        } else {
            self.page([0.0, (1.0 - share) * self.size[1], 0.0])
        }
    }

    /// Where the category `index` is labelled from: the foot of the box, or
    /// on a slide the place `crossing` up it where the bars stand.
    pub(super) fn category_place(&self, index: usize, crossing: f64) -> (f64, f64) {
        let share: f64 = self.category_share(index);
        let crossing: f64 = if self.chart.axis_details.on_slide
            && !self.chart.axis_details.category_labels_at_edge
        {
            crossing
        } else {
            0.0
        };
        if self.horizontal {
            self.page([crossing * self.size[0], (1.0 - share) * self.size[1], 0.0])
        } else {
            self.page([share * self.size[0], (1.0 - crossing) * self.size[1], 0.0])
        }
    }

    /// [`Self::category_place`] of a label reaching `half_w` to either side:
    /// under a sloping axis it hangs low enough for its corner to clear it.
    pub(super) fn label_under_axis(&self, index: usize, crossing: f64, half_w: f64) -> (f64, f64) {
        let (x, y): (f64, f64) = self.category_place(index, crossing);
        let near: (f64, f64) = self.page([0.0, self.size[1], 0.0]);
        let far: (f64, f64) = self.page([self.size[0], self.size[1], 0.0]);
        let across: f64 = (far.0 - near.0).abs().max(1.0);
        let slope: f64 = ((far.1 - near.1).abs() / across).min(1.0);
        (x, y + half_w * slope)
    }

    /// The series' names down the depth axis, on a chart `frame_w` wide.
    pub(super) fn write_depth_labels(&self, out: &mut String, face: &Face, frame_w: f64) {
        if !names_series(self.chart, &self.view) {
            return;
        }
        let attrs: String = chart_category_text_attrs(self.chart);
        let corner: f64 = {
            let (near, back) = (
                self.page([self.size[0], self.size[1], 0.0]),
                self.page([self.size[0], self.size[1], self.size[2]]),
            );
            (back.0 - near.0).abs() / (back.1 - near.1).abs().max(0.1)
        };
        // The flatter the axis, the farther a label beside it stands off for
        // its corner to clear it; past a point it hangs under the axis.
        let gap: f64 = if self.distance.is_some() {
            DEPTH_LABEL_PT
                + larger_text_gap(face.size)
                + (DEPTH_LABEL_SIZE_SHARE + DEPTH_LABEL_SLOPE_SHARE * corner) * face.size
        } else {
            SLANTED_DEPTH_LABEL_PT
        };
        let under: bool = self.distance.is_some() && corner > FLAT_DEPTH_AXIS;
        // Names closer than a line show every other one, or fewer.
        let foot = |back: f64| self.page([self.size[0], self.size[1], back]).1;
        let pitch: f64 = (foot(0.0) - foot(self.slot)).abs().max(0.1);
        let step: usize = if self.chart.axis_details.whole_names {
            1
        } else {
            (face.line / pitch).ceil().max(1.0) as usize
        };
        for s in (0..self.chart.series.len()).step_by(step) {
            let name: String = series_name(self.chart, s);
            let (x, y): (f64, f64) =
                self.page([self.size[0], self.size[1], (s as f64 + 0.5) * self.slot]);
            let (place, anchor): ((f64, f64), Anchor) = if under {
                let lower: f64 = face.width(&name) / 2.0 / corner;
                ((x, y + face.drop() + lower), Anchor::Center)
            } else {
                ((x + gap, y + self.axis_seat(face)), Anchor::Left)
            };
            // One that prints whole stays on the chart, over the plot, and is
            // set smaller where it is longer than the chart.
            let width: f64 = face.width(&name);
            let (place, share): ((f64, f64), f64) = if self.chart.axis_details.whole_names {
                let share: f64 = (frame_w / width.max(0.1)).min(1.0);
                let before: f64 = if under { share * width / 2.0 } else { 0.0 };
                let most: f64 = frame_w - (share * width - before);
                ((place.0.min(most).max(before), place.1), share)
            } else {
                (place, 1.0)
            };
            write_text(
                out,
                place,
                anchor,
                share * width,
                share * face.size,
                &attrs,
                &escape_typst(&name),
            );
        }
    }
}

fn accent(chart: &Chart, index: usize) -> Option<Color> {
    let accents: &[Color] = &chart.theme_accent_colors;
    (!accents.is_empty()).then(|| accents[index % accents.len()])
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Halfway between two colours: a ribbon is thin enough to let light through.
fn blend(a: Color, b: Color) -> Color {
    let part = |a: u8, b: u8| ((u16::from(a) + u16::from(b)) / 2) as u8;
    Color::new(part(a.r, b.r), part(a.g, b.g), part(a.b, b.b))
}

/// `color` on a side facing `normal`, a unit vector.
fn shaded(color: Color, normal: Point) -> Color {
    let side: f64 = if normal[0] > 0.0 {
        RIGHT_SHADE
    } else {
        LEFT_SHADE
    };
    let level: f64 = if normal[1] < 0.0 {
        TOP_SHADE
    } else {
        BOTTOM_SHADE
    };
    let light: f64 = normal[0].powi(2) * side + normal[1].powi(2) * level + normal[2].powi(2);
    let part = |channel: u8| (f64::from(channel) * light).round().clamp(0.0, 255.0) as u8;
    Color::new(part(color.r), part(color.g), part(color.b))
}
