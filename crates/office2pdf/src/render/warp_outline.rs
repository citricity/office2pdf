//! The outlines a DrawingML text warp (`a:prstTxWarp`) fits its text to.
//!
//! A warp is either a set of bands, each a top and a bottom line between which
//! the text is stretched, or a set of tracks that the text runs along at its
//! own size. The presets' guides are those of `presetTextWarpDefinitions`,
//! but for the two of old-style (VML) WordArt that are unlike any of them.

use std::f64::consts::{PI, TAU};

pub(super) type Dot = (f64, f64);

/// Points along a line, each with how far along the text it stands (0..1).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Rail(Vec<(f64, Dot)>);

const ARC_STEPS: usize = 180;
const CURVE_STEPS: usize = 48;

impl Rail {
    /// Text spreads evenly over a rail's length.
    fn along(track: Track) -> Self {
        let length: f64 = track.length().max(f64::MIN_POSITIVE);
        Self(
            track
                .0
                .into_iter()
                .map(|(at, point)| (at / length, point))
                .collect(),
        )
    }

    fn corners(points: &[Dot]) -> Self {
        Self::along(Track::through(points.iter().copied()))
    }

    /// Joined cubic Béziers: a start point and three more for each.
    fn cubics(points: &[Dot]) -> Self {
        let mut curve: Vec<Dot> = points.first().copied().into_iter().collect();
        for piece in 0..points.len().saturating_sub(1) / 3 {
            let [a, b, c, d] = [0, 1, 2, 3].map(|index| points[piece * 3 + index]);
            curve.extend((1..=CURVE_STEPS).map(|step| {
                let t: f64 = step as f64 / CURVE_STEPS as f64;
                let u: f64 = 1.0 - t;
                let blend = |a: f64, b: f64, c: f64, d: f64| -> f64 {
                    u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                };
                (blend(a.0, b.0, c.0, d.0), blend(a.1, b.1, c.1, d.1))
            }));
        }
        Self::along(Track::through(curve))
    }

    fn arc(ellipse: Ellipse, start: f64, sweep: f64) -> Self {
        Self::along(Track::arc(ellipse, start, sweep))
    }

    pub(super) fn at(&self, along: f64) -> Dot {
        interpolate(&self.0, along).0
    }
}

/// A line text runs along, each point with its distance from the start.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Track(Vec<(f64, Dot)>);

impl Track {
    fn through(points: impl IntoIterator<Item = Dot>) -> Self {
        let mut length: f64 = 0.0;
        let mut track: Vec<(f64, Dot)> = Vec::new();
        for point in points {
            if let Some((_, last)) = track.last() {
                length += (point.0 - last.0).hypot(point.1 - last.1);
            }
            track.push((length, point));
        }
        Self(track)
    }

    fn arc(ellipse: Ellipse, start: f64, sweep: f64) -> Self {
        Self::through(
            (0..=ARC_STEPS)
                .map(|step| ellipse.point(start + sweep * step as f64 / ARC_STEPS as f64)),
        )
    }

    pub(super) fn length(&self) -> f64 {
        self.0.last().map_or(0.0, |(length, _)| *length)
    }

    /// The point at a distance and the direction there. The line goes on
    /// straight past its ends.
    pub(super) fn at(&self, distance: f64) -> (Dot, Dot) {
        interpolate(&self.0, distance)
    }
}

fn interpolate(points: &[(f64, Dot)], at: f64) -> (Dot, Dot) {
    if points.len() < 2 {
        return (
            points.first().map_or((0.0, 0.0), |(_, dot)| *dot),
            (1.0, 0.0),
        );
    }
    let next: usize = points
        .partition_point(|(position, _)| *position < at)
        .clamp(1, points.len() - 1);
    let ((from, a), (to, b)) = (points[next - 1], points[next]);
    let share: f64 = if to > from {
        (at - from) / (to - from)
    } else {
        0.0
    };
    let step: Dot = (b.0 - a.0, b.1 - a.1);
    let length: f64 = step.0.hypot(step.1);
    let direction: Dot = if length > 0.0 {
        (step.0 / length, step.1 / length)
    } else {
        (1.0, 0.0)
    };
    ((a.0 + step.0 * share, a.1 + step.1 * share), direction)
}

/// Angles are in radians, clockwise from the right as DrawingML has them, but
/// of the ellipse's own parameter: PowerPoint does not turn them into rays.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Ellipse {
    centre: Dot,
    radii: Dot,
}

impl Ellipse {
    fn point(&self, parameter: f64) -> Dot {
        (
            self.centre.0 + self.radii.0 * parameter.cos(),
            self.centre.1 + self.radii.1 * parameter.sin(),
        )
    }

    fn grown(self, by: f64) -> Self {
        Self {
            radii: ((self.radii.0 + by).max(0.0), (self.radii.1 + by).max(0.0)),
            ..self
        }
    }
}

/// Where the lines that share a track stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stack {
    /// The last line on the track, the ones before it outside.
    Last,
    /// The first line on the track, the ones after it outside.
    First,
    /// The block of lines about the track.
    Middle,
}

/// One track and how its lines stand on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Course {
    pub(super) stack: Stack,
    shape: CourseShape,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum CourseShape {
    Arc {
        ellipse: Ellipse,
        start: f64,
        sweep: f64,
    },
    Line {
        from: Dot,
        to: Dot,
    },
}

impl Course {
    /// The track a line `outside` points out from this course runs along; for
    /// a straight one, `outside` points up.
    pub(super) fn track(&self, outside: f64) -> Track {
        match self.shape {
            CourseShape::Arc {
                ellipse,
                start,
                sweep,
            } => Track::arc(ellipse.grown(outside), start, sweep),
            CourseShape::Line { from, to } => {
                Track::through([from, to].map(|(x, y)| (x, y - outside)))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum WarpOutline {
    Bands(Vec<(Rail, Rail)>),
    Courses(Vec<Course>),
}

/// The outline of `preset` in a box, or `None` when the preset is not known or
/// the box has no area.
pub(super) fn warp_outline(
    preset: &str,
    adjustments: &[(String, f64)],
    (w, h): (f64, f64),
) -> Option<WarpOutline> {
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return None;
    }
    let stated = |names: &[&str]| -> Option<f64> {
        adjustments
            .iter()
            .find(|(name, value)| names.contains(&name.as_str()) && value.is_finite())
            .map(|(_, value)| *value)
    };
    let adjust = |default: f64, low: f64, high: f64| -> f64 {
        stated(&["adj", "adj1"]).unwrap_or(default).clamp(low, high) / 100_000.0
    };
    let second = |default: f64, low: f64, high: f64| -> f64 {
        stated(&["adj2"]).unwrap_or(default).clamp(low, high) / 100_000.0
    };
    // 60000ths of a degree.
    let angle = |default: f64| -> f64 {
        (stated(&["adj", "adj1"])
            .unwrap_or(default)
            .clamp(0.0, 21_599_999.0)
            / 60_000.0)
            .to_radians()
    };
    let flat = |y: f64| Rail::corners(&[(0.0, y), (w, y)]);
    let slope = |left: f64, right: f64| Rail::corners(&[(0.0, left), (w, right)]);
    let peak = |ends: f64, middle: f64| Rail::corners(&[(0.0, ends), (w / 2.0, middle), (w, ends)]);
    // A curve from one side to the other that passes `middle` half way.
    let bow = |ends: f64, middle: f64| {
        let control: f64 = (4.0 * middle - ends) / 3.0;
        Rail::cubics(&[
            (0.0, ends),
            (w / 3.0, control),
            (w * 2.0 / 3.0, control),
            (w, ends),
        ])
    };
    let one = |top: Rail, bottom: Rail| Some(WarpOutline::Bands(vec![(top, bottom)]));
    let whole = Ellipse {
        centre: (w / 2.0, h / 2.0),
        radii: (w / 2.0, h / 2.0),
    };
    // An arc over the top that ends as far round on the right as it starts on
    // the left.
    let over = |start: f64| -> (f64, f64) { (start, (3.0 * PI - 2.0 * start).rem_euclid(TAU)) };
    let full = |sweep: f64| if sweep > 0.0 { sweep } else { TAU };
    let top_arc = |start: f64| Course {
        stack: Stack::Last,
        shape: CourseShape::Arc {
            ellipse: whole,
            start: over(start).0,
            sweep: full(over(start).1),
        },
    };
    // A ring ends as far below the middle as it starts above it.
    let round = |start: f64| -> f64 { full((-2.0 * start).rem_euclid(TAU)) };
    // The same along the bottom, from left to right.
    let bottom_arc = |end: f64| Course {
        stack: Stack::First,
        shape: CourseShape::Arc {
            ellipse: whole,
            start: PI - end,
            sweep: -full((PI - 2.0 * end).rem_euclid(TAU)),
        },
    };

    match preset {
        "textPlain" => {
            let lean: f64 = adjust(50_000.0, 30_000.0, 70_000.0) - 0.5;
            // Leaning right shortens the top at its right and the bottom at
            // its left.
            let short: f64 = w * (1.0 - 2.0 * lean.abs());
            let full_to_short = ((0.0, short), (w - short, w));
            let (top, bottom) = if lean >= 0.0 {
                full_to_short
            } else {
                (full_to_short.1, full_to_short.0)
            };
            one(
                Rail::corners(&[(top.0, 0.0), (top.1, 0.0)]),
                Rail::corners(&[(bottom.0, h), (bottom.1, h)]),
            )
        }
        "textStop" => {
            let y: f64 = h * adjust(25_000.0, 14_286.0, 50_000.0);
            let rail = |ends: f64, middle: f64| {
                Rail::corners(&[
                    (0.0, ends),
                    (w / 3.0, middle),
                    (w * 2.0 / 3.0, middle),
                    (w, ends),
                ])
            };
            one(rail(y, 0.0), rail(h - y, h))
        }
        "textTriangle" => {
            let y: f64 = h * adjust(50_000.0, 0.0, 100_000.0);
            one(peak(y, 0.0), flat(h))
        }
        "textTriangleInverted" => {
            let y: f64 = h * adjust(50_000.0, 0.0, 100_000.0);
            one(flat(0.0), peak(y, h))
        }
        "textChevron" => {
            let y: f64 = h * adjust(25_000.0, 0.0, 50_000.0);
            one(peak(y, 0.0), peak(h, h - y))
        }
        "textChevronInverted" => {
            let y: f64 = h * adjust(75_000.0, 50_000.0, 100_000.0);
            one(peak(0.0, h - y), peak(y, h))
        }
        "textRingInside" | "textRingOutside" => {
            let radius: f64 = h * adjust(60_000.0, 50_000.0, 99_000.0) / 2.0;
            let sweep: f64 = if preset == "textRingInside" {
                TAU
            } else {
                -TAU
            };
            let ring = |y: f64| {
                Rail::arc(
                    Ellipse {
                        centre: (w / 2.0, y),
                        radii: (w / 2.0, radius),
                    },
                    PI,
                    sweep,
                )
            };
            one(ring(radius), ring(h - radius))
        }
        "textArchUp" => Some(WarpOutline::Courses(vec![top_arc(angle(10_800_000.0))])),
        "textArchDown" => Some(WarpOutline::Courses(vec![bottom_arc(angle(0.0))])),
        "textCircle" => {
            let start: f64 = angle(10_800_000.0);
            Some(WarpOutline::Courses(vec![Course {
                stack: Stack::Last,
                shape: CourseShape::Arc {
                    ellipse: whole,
                    start,
                    sweep: round(start),
                },
            }]))
        }
        "textButton" => {
            let start: f64 = angle(10_800_000.0);
            Some(WarpOutline::Courses(vec![
                top_arc(start),
                Course {
                    stack: Stack::Middle,
                    shape: CourseShape::Line {
                        from: (0.0, h / 2.0),
                        to: (w, h / 2.0),
                    },
                },
                bottom_arc((start - PI).rem_euclid(TAU)),
            ]))
        }
        "textArchUpPour" | "textArchDownPour" | "textCirclePour" => {
            let inside: f64 = second(50_000.0, 0.0, 99_000.0);
            let inner = Ellipse {
                radii: (whole.radii.0 * inside, whole.radii.1 * inside),
                ..whole
            };
            if preset == "textArchDownPour" {
                let end: f64 = angle(0.0);
                let sweep: f64 = -full((PI - 2.0 * end).rem_euclid(TAU));
                return one(
                    Rail::arc(inner, PI - end, sweep),
                    Rail::arc(whole, PI - end, sweep),
                );
            }
            let start: f64 = angle(10_800_000.0);
            let sweep: f64 = if preset == "textCirclePour" {
                round(start)
            } else {
                full(over(start).1)
            };
            one(
                Rail::arc(whole, start, sweep),
                Rail::arc(inner, start, sweep),
            )
        }
        "textCurveUp" | "textCurveDown" => {
            let dy: f64 = h * adjust(45_977.0, 0.0, 56_338.0);
            let mut top: [Dot; 4] = [
                (0.0, 0.0),
                (w / 3.0, dy * 0.75),
                (w * 2.0 / 3.0, dy * 1.25),
                (w, dy),
            ];
            if preset == "textCurveUp" {
                let [a, b, c, d] = top;
                top = [(0.0, d.1), (w / 3.0, c.1), (w * 2.0 / 3.0, b.1), (w, a.1)];
            }
            one(Rail::cubics(&top), bow(h - dy * 0.375, h))
        }
        "textCanUp" | "textCanDown" => {
            let (depth, sweep) = if preset == "textCanUp" {
                (h * (1.0 - adjust(85_714.0, 66_667.0, 99_999.0)), PI)
            } else {
                (h * adjust(14_286.0, 0.0, 33_333.0), -PI)
            };
            let rim = |ends: f64| {
                Rail::arc(
                    Ellipse {
                        centre: (w / 2.0, ends),
                        radii: (w / 2.0, depth),
                    },
                    PI,
                    sweep,
                )
            };
            if preset == "textCanUp" {
                one(rim(depth), rim(h))
            } else {
                one(rim(0.0), rim(h - depth))
            }
        }
        "textWave1" | "textWave2" | "textDoubleWave1" | "textWave4" => {
            let double: bool = matches!(preset, "textDoubleWave1" | "textWave4");
            let y: f64 = h * if double {
                adjust(6_250.0, 0.0, 12_500.0)
            } else {
                adjust(12_500.0, 0.0, 20_000.0)
            };
            let swing: f64 = if matches!(preset, "textWave1" | "textDoubleWave1") {
                y * 10.0 / 3.0
            } else {
                -y * 10.0 / 3.0
            };
            // A shift moves the bottom to one side of the top.
            let shift: f64 = w * second(0.0, -10_000.0, 10_000.0) * 2.0;
            let width: f64 = w - shift.abs();
            let wave = |x: f64, y: f64| {
                let pieces: usize = if double { 2 } else { 1 };
                let third: f64 = width / (3 * pieces) as f64;
                let points: Vec<Dot> = (0..=3 * pieces)
                    .map(|index| {
                        let dy: f64 = match index % 3 {
                            1 => -swing,
                            2 => swing,
                            _ => 0.0,
                        };
                        (x + third * index as f64, y + dy)
                    })
                    .collect();
                Rail::cubics(&points)
            };
            one(wave((-shift).max(0.0), y), wave(shift.max(0.0), h - y))
        }
        "textInflate" => {
            let dy: f64 = h * adjust(18_750.0, 0.0, 20_000.0);
            one(bow(dy, 0.0), bow(h - dy, h))
        }
        "textDeflate" => {
            let dy: f64 = h * adjust(18_750.0, 0.0, 37_500.0);
            one(bow(0.0, dy), bow(h, h - dy))
        }
        "textInflateBottom" => {
            let y: f64 = h * adjust(60_000.0, 60_000.0, 100_000.0);
            one(flat(0.0), bow(y, (y + h) / 2.0))
        }
        "textDeflateBottom" => {
            let y: f64 = h * adjust(50_000.0, 6_250.0, 100_000.0);
            one(flat(0.0), bow(h, y))
        }
        "textInflateTop" => {
            let y: f64 = h * adjust(40_000.0, 0.0, 50_000.0);
            one(bow(y, y / 2.0), flat(h))
        }
        // VML's own reach the edge of the shape, whatever they are set to.
        "vmlInflateTop" => one(bow(h * adjust(31_917.0, 0.0, 50_000.0), 0.0), flat(h)),
        "vmlInflateBottom" => one(flat(0.0), bow(h * adjust(68_083.0, 50_000.0, 100_000.0), h)),
        "textDeflateTop" => {
            let y: f64 = h * adjust(50_000.0, 0.0, 93_750.0);
            one(bow(0.0, y), flat(h))
        }
        "textDeflateInflate" => {
            let y: f64 = adjust(35_000.0, 5_000.0, 95_000.0);
            Some(WarpOutline::Bands(vec![
                (flat(0.0), bow(h * 0.45, h * (y - 0.05))),
                (bow(h * 0.55, h * (y + 0.05)), flat(h)),
            ]))
        }
        "textDeflateInflateDeflate" => {
            let y: f64 = adjust(25_000.0, 3_000.0, 47_000.0);
            Some(WarpOutline::Bands(vec![
                (flat(0.0), bow(h * 0.30, h * (y - 0.03))),
                (bow(h * 0.36, h * (y + 0.03)), bow(h * 0.64, h * (0.97 - y))),
                (bow(h * 0.70, h * (1.03 - y)), flat(h)),
            ]))
        }
        "textFadeRight" => {
            let dy: f64 = h * adjust(33_333.0, 0.0, 49_999.0);
            one(slope(0.0, dy), slope(h, h - dy))
        }
        "textFadeLeft" => {
            let dy: f64 = h * adjust(33_333.0, 0.0, 49_999.0);
            one(slope(dy, 0.0), slope(h - dy, h))
        }
        "textFadeUp" | "textFadeDown" => {
            let dx: f64 = w * adjust(33_333.0, 0.0, 49_999.0);
            let (top, bottom) = if preset == "textFadeUp" {
                (dx, 0.0)
            } else {
                (0.0, dx)
            };
            one(
                Rail::corners(&[(top, 0.0), (w - top, 0.0)]),
                Rail::corners(&[(bottom, h), (w - bottom, h)]),
            )
        }
        "textSlantUp" => {
            let y: f64 = h * adjust(55_556.0, 0.0, 100_000.0);
            one(slope(y, 0.0), slope(h, h - y))
        }
        "textSlantDown" => {
            let y: f64 = h * adjust(44_444.0, 28_569.0, 100_000.0);
            one(slope(0.0, h - y), slope(y, h))
        }
        "textCascadeUp" => {
            let y: f64 = h * adjust(44_444.0, 28_570.0, 100_000.0);
            one(slope((h - y) / 4.0, 0.0), slope(h, y))
        }
        "textCascadeDown" => {
            let y: f64 = h * adjust(44_444.0, 28_570.0, 100_000.0);
            one(slope(0.0, (h - y) / 4.0), slope(y, h))
        }
        _ => None,
    }
}

/// Whether [`warp_outline`] knows `preset`.
pub(crate) fn is_known_warp(preset: &str) -> bool {
    warp_outline(preset, &[], (1.0, 1.0)).is_some()
}

/// Whether the text of `preset` runs along tracks rather than being stretched.
pub(super) fn runs_along_tracks(preset: &str) -> bool {
    matches!(
        warp_outline(preset, &[], (1.0, 1.0)),
        Some(WarpOutline::Courses(_))
    )
}

#[cfg(test)]
#[path = "warp_outline_tests.rs"]
mod tests;
