//! Connectors: which two shapes one joins, and the arrow or line between.

use super::constraints::{Kind, extent};
use super::emit::paddings;
use super::model::PointKind;
use super::solve::Solver;

#[derive(Debug)]
pub(super) enum Connector {
    Arrow {
        preset: &'static str,
        centre: [f64; 2],
        length: f64,
        breadth: f64,
        angle_deg: f64,
    },
    /// A shape round a circle: the preset with its box and adjustments.
    Arc {
        preset: &'static str,
        frame: [f64; 4],
        adjustments: Vec<i64>,
    },
    /// A line round a circle, angles clockwise from the right.
    Curve {
        middle: [f64; 2],
        radius: f64,
        start_deg: f64,
        sweep_deg: f64,
    },
    Path(Vec<[f64; 2]>),
}

fn rectangle(solver: &Solver<'_, '_>, index: usize) -> [f64; 4] {
    let state = &solver.nodes[index].solve;
    [state.at[0], state.at[1], state.size[0], state.size[1]]
}

fn centre([x, y, width, height]: [f64; 4]) -> [f64; 2] {
    [x + width / 2.0, y + height / 2.0]
}

/// The content points a transition leads from and to.
fn joined_points(solver: &Solver<'_, '_>, point: usize) -> Option<(usize, usize)> {
    let points = &solver.model.points;
    let parent = points[point].parent?;
    let siblings = &points[parent].children;
    let at = siblings.iter().position(|sibling| *sibling == point)?;
    let next = siblings[at + 1..]
        .iter()
        .chain(&siblings[..at])
        .copied()
        .find(|sibling| points[*sibling].is_node())?;
    if points[point].kind == PointKind::ParentTransition {
        return Some((parent, next));
    }
    let previous = siblings[..at]
        .iter()
        .rev()
        .copied()
        .find(|sibling| points[*sibling].is_node())?;
    Some((previous, next))
}

/// The shape that stands for `point`: the named one, or the first drawn.
fn endpoint(
    solver: &Solver<'_, '_>,
    connector: usize,
    point: Option<usize>,
    name: Option<&str>,
) -> Option<usize> {
    let nodes = &solver.nodes;
    let named = |index: &usize| {
        name.filter(|name| !name.is_empty())
            .is_some_and(|name| nodes[*index].name == name)
    };
    let nearest = |candidates: &dyn Fn(&usize) -> bool| {
        (0..nodes.len())
            .filter(|index| candidates(index))
            .min_by_key(|index| index.abs_diff(connector))
    };
    if let Some(point) = point {
        let found = nearest(&|index| named(index) && nodes[*index].point == point).or_else(|| {
            (0..nodes.len()).find(|index| {
                let node = &nodes[*index];
                node.point == point && !node.is_connector() && node.is_visible()
            })
        });
        if found.is_some() {
            return found;
        }
    }
    nearest(&named)
}

/// The one shape of a given name, which a connector may name as its end
/// whatever point that stands for.
fn only_named(solver: &Solver<'_, '_>, name: Option<&str>) -> Option<usize> {
    let name = name.filter(|name| !name.is_empty())?;
    let mut found = (0..solver.nodes.len()).filter(|index| solver.nodes[*index].name == name);
    found.next().filter(|_| found.next().is_none())
}

pub(super) fn ends(solver: &Solver<'_, '_>, index: usize) -> Option<(usize, usize)> {
    let node = &solver.nodes[index];
    let joined = joined_points(solver, node.point);
    let from = endpoint(
        solver,
        index,
        joined.map(|(from, _)| from),
        node.algorithm.parameter("srcNode"),
    )?;
    let name = node.algorithm.parameter("dstNode");
    let to = only_named(solver, name)
        .or_else(|| endpoint(solver, index, joined.map(|(_, to)| to), name))?;
    // A ring's one arrow may lead from a shape round to itself.
    (from != to || is_curved(solver, index)).then_some((from, to))
}

fn is_in_cycle(solver: &Solver<'_, '_>, index: usize) -> bool {
    solver.nodes[index]
        .parent
        .is_some_and(|parent| solver.nodes[parent].algorithm.kind == "cycle")
}

/// How far from its centre a line at that angle leaves a shape.
fn reach([_, _, width, height]: [f64; 4], [dx, dy]: [f64; 2], round: bool) -> f64 {
    if round {
        // Shapes on a ring count as circles of their own width.
        return width / 2.0;
    }
    let across = if dx.abs() > 1.0e-9 {
        width / 2.0 / dx.abs()
    } else {
        f64::INFINITY
    };
    let down = if dy.abs() > 1.0e-9 {
        height / 2.0 / dy.abs()
    } else {
        f64::INFINITY
    };
    let reach = across.min(down);
    if reach.is_finite() { reach } else { 0.0 }
}

/// Direction and clear distance between the two shapes a connector joins.
fn gap(solver: &Solver<'_, '_>, index: usize) -> Option<([f64; 2], [f64; 2], f64)> {
    let (from, to) = ends(solver, index)?;
    let (from, to) = (rectangle(solver, from), rectangle(solver, to));
    let (start, end) = (centre(from), centre(to));
    let across = [end[0] - start[0], end[1] - start[1]];
    let distance = across[0].hypot(across[1]);
    if distance <= 1.0e-6 {
        return None;
    }
    let direction = across.map(|part| part / distance);
    let round = is_in_cycle(solver, index);
    // One that ends at a shape's centre runs in under it.
    let edge = |name: &str, area: [f64; 4]| {
        if solver.nodes[index].algorithm.parameter(name) == Some("ctr") {
            0.0
        } else {
            reach(area, direction, round)
        }
    };
    let near = edge("begPts", from);
    let clear = distance - near - edge("endPts", to);
    let begin = [
        start[0] + direction[0] * near,
        start[1] + direction[1] * near,
    ];
    Some((begin, direction, clear))
}

pub(super) fn distance(solver: &Solver<'_, '_>, index: usize) -> Option<f64> {
    if is_curved(solver, index)
        && let Some(round) = round(solver, index)
    {
        return Some(round.distance);
    }
    gap(solver, index).map(|(_, _, clear)| clear.max(0.0))
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Horizontal,
    Vertical,
    Centre,
}

fn site([x, y, width, height]: [f64; 4], name: &str) -> Option<([f64; 2], Side)> {
    let (left, middle, right) = (x, x + width / 2.0, x + width);
    let (top, centre, bottom) = (y, y + height / 2.0, y + height);
    Some(match name {
        "tL" => ([left, top], Side::Vertical),
        "tCtr" => ([middle, top], Side::Vertical),
        "tR" => ([right, top], Side::Vertical),
        "midL" => ([left, centre], Side::Horizontal),
        "midR" => ([right, centre], Side::Horizontal),
        "bL" => ([left, bottom], Side::Vertical),
        "bCtr" => ([middle, bottom], Side::Vertical),
        "bR" => ([right, bottom], Side::Vertical),
        "ctr" => ([middle, centre], Side::Centre),
        _ => return None,
    })
}

fn sites(rectangle: [f64; 4], names: Option<&str>) -> Vec<([f64; 2], Side)> {
    names
        .unwrap_or("auto")
        .split_whitespace()
        .take(9)
        .filter_map(|name| site(rectangle, name))
        .collect()
}

/// The way round a circle a connector takes, angles in degrees clockwise from
/// the right.
struct Round {
    middle: [f64; 2],
    radius: f64,
    start_deg: f64,
    /// Clockwise where it is positive.
    sweep_deg: f64,
    /// The straight way between its ends, before any padding.
    distance: f64,
}

fn is_curved(solver: &Solver<'_, '_>, index: usize) -> bool {
    matches!(
        solver.nodes[index].algorithm.parameter("connRout"),
        Some("curve" | "longCurve")
    )
}

/// The angle at which the circle round `middle` leaves a shape it runs
/// through the centre of, going the way of `turn`.
fn leaving(area: [f64; 4], is_round: bool, middle: [f64; 2], radius: f64, turn: f64) -> f64 {
    let at = centre(area);
    let own = (at[1] - middle[1]).atan2(at[0] - middle[0]);
    let half = [area[2] / 2.0, area[3] / 2.0];
    let is_inside = |angle: f64| {
        let point = [
            middle[0] + radius * angle.cos() - at[0],
            middle[1] + radius * angle.sin() - at[1],
        ];
        if is_round {
            (point[0] / half[0]).hypot(point[1] / half[1]) < 1.0
        } else {
            point[0].abs() < half[0] && point[1].abs() < half[1]
        }
    };
    const STEP: f64 = std::f64::consts::PI / 180.0;
    let Some(steps) = (1..=180).find(|step| !is_inside(own + turn * STEP * f64::from(*step)))
    else {
        return own;
    };
    let (mut inside, mut outside) = (f64::from(steps - 1), f64::from(steps));
    for _ in 0..30 {
        let half_way = (inside + outside) / 2.0;
        if is_inside(own + turn * STEP * half_way) {
            inside = half_way;
        } else {
            outside = half_way;
        }
    }
    own + turn * STEP * outside
}

/// The circle a curved connector of a stated diameter follows; a negative
/// diameter turns it the other way, and a long curve goes round the far side.
fn round(solver: &Solver<'_, '_>, index: usize) -> Option<Round> {
    let node = &solver.nodes[index];
    let algorithm = &node.algorithm;
    let diameter = node.values[Kind::Diam as usize]?;
    let (from, to) = ends(solver, index)?;
    let point = |shape: usize, names: Option<&str>| {
        let area = rectangle(solver, shape);
        let name = names.and_then(|names| names.split_whitespace().next());
        let stated = name.and_then(|name| site(area, name)).map(|(at, _)| at);
        (stated.unwrap_or(centre(area)), name == Some("radial"))
    };
    let (start, from_edge) = point(from, algorithm.parameter("begPts"));
    let (stop, to_edge) = point(to, algorithm.parameter("endPts"));
    let half = [(stop[0] - start[0]) / 2.0, (stop[1] - start[1]) / 2.0];
    let reach = half[0].hypot(half[1]);
    let radius = (diameter.abs() / 2.0).max(reach);
    if diameter == 0.0 || !radius.is_finite() || reach <= 1.0e-6 {
        return None;
    }
    let mut turn = diameter.signum();
    // The centre lies to the right of the way there when that is clockwise.
    let away = (radius * radius - reach * reach).max(0.0).sqrt() / reach * turn;
    let middle = [
        start[0] + half[0] - half[1] * away,
        start[1] + half[1] + half[0] * away,
    ];
    if algorithm.parameter("connRout") == Some("longCurve") {
        turn = -turn;
    }
    let angle = |shape: usize, at: [f64; 2], from_edge: bool, turn: f64| {
        if from_edge {
            let is_round = solver.nodes[shape].outline() == Some("ellipse");
            leaving(rectangle(solver, shape), is_round, middle, radius, turn)
        } else {
            (at[1] - middle[1]).atan2(at[0] - middle[0])
        }
    };
    let begin = angle(from, start, from_edge, turn).to_degrees();
    let end = angle(to, stop, to_edge, -turn).to_degrees();
    let sweep = turn * (turn * (end - begin)).rem_euclid(360.0);
    Some(Round {
        middle,
        radius,
        start_deg: begin,
        sweep_deg: sweep,
        distance: 2.0 * radius * (sweep.to_radians() / 2.0).sin().abs(),
    })
}

/// A connector on a circle: an arrow with a body, or a line.
///
/// Its body is .6 of its breadth thick, with a head as wide as that breadth
/// and half as long, unless its constraints say otherwise. The preset's box
/// stands off the circle by half the head and a quarter of the body.
fn arc(solver: &Solver<'_, '_>, index: usize) -> Option<Connector> {
    let node = &solver.nodes[index];
    let algorithm = &node.algorithm;
    let Round {
        middle,
        radius,
        start_deg,
        sweep_deg,
        ..
    } = round(solver, index)?;
    let value = |kind: Kind| node.values[kind as usize].filter(|value| value.is_finite());
    let turn = sweep_deg.signum();
    let padding = |kind: Kind| (value(kind).unwrap_or(0.0) / radius).to_degrees();
    let (before, after) = (padding(Kind::BegPad), padding(Kind::EndPad));
    let sweep = sweep_deg.abs() - before - after;
    if sweep <= 0.0 || !sweep.is_finite() {
        return None;
    }
    let sweep = sweep.min(359.9);
    let start_deg = start_deg + turn * before;
    if algorithm.parameter("dim") == Some("1D") {
        return Some(Connector::Curve {
            middle,
            radius,
            start_deg,
            sweep_deg: turn * sweep,
        });
    }
    let breadth = extent(&solver.nodes, index, 1);
    let body = value(Kind::StemThick).unwrap_or(0.6 * breadth);
    let has_arrow = [("begSty", "noArr"), ("endSty", "arr")]
        .map(|(name, default)| algorithm.parameter(name).unwrap_or(default) != "noArr");
    if has_arrow == [true, true] {
        return None;
    }
    let is_plain = has_arrow == [false, false];
    let head = if is_plain {
        [0.0; 2]
    } else {
        [
            value(Kind::HArH).unwrap_or(breadth),
            value(Kind::WArH).unwrap_or(breadth / 2.0),
        ]
    };
    let side = 2.0 * radius + head[0] + body / 2.0;
    if body <= 0.0 || !side.is_finite() {
        return None;
    }
    // An arrow whose tip is at the start is the one that comes the other way.
    let (begin, tip, clockwise) = if has_arrow[0] {
        (start_deg + turn * sweep, start_deg, turn < 0.0)
    } else {
        (start_deg, start_deg + turn * sweep, turn > 0.0)
    };
    let (first, last) = if clockwise {
        (begin, tip)
    } else {
        (tip, begin)
    };
    Some(Connector::Arc {
        preset: match (is_plain, clockwise) {
            (true, _) => "blockArc",
            (false, true) => "circularArrow",
            (false, false) => "leftCircularArrow",
        },
        frame: [middle[0] - side / 2.0, middle[1] - side / 2.0, side, side],
        adjustments: if is_plain {
            vec![
                (first.rem_euclid(360.0) * 60_000.0).round() as i64,
                (last.rem_euclid(360.0) * 60_000.0).round() as i64,
                (body / side * 100_000.0).round() as i64,
            ]
        } else {
            let head_deg = (head[1] / radius).to_degrees();
            let base = if clockwise {
                tip - head_deg
            } else {
                tip + head_deg
            };
            vec![
                (body / side * 100_000.0).round() as i64,
                (head_deg * 60_000.0).round() as i64,
                (base.rem_euclid(360.0) * 60_000.0).round() as i64,
                (begin.rem_euclid(360.0) * 60_000.0).round() as i64,
                ((head[0] - body / 2.0) / side * 100_000.0).round() as i64,
            ]
        },
    })
}

pub(super) fn connector(solver: &Solver<'_, '_>, index: usize) -> Option<Connector> {
    let node = &solver.nodes[index];
    let algorithm = &node.algorithm;
    if is_curved(solver, index)
        && let Some(arc) = arc(solver, index)
    {
        return Some(arc);
    }
    let (begin, direction, clear) = gap(solver, index)?;
    if algorithm.parameter("dim") == Some("1D") {
        let (from, to) = ends(solver, index)?;
        let (from, to) = (rectangle(solver, from), rectangle(solver, to));
        let starts = sites(from, algorithm.parameter("begPts"));
        let stops = sites(to, algorithm.parameter("endPts"));
        let straight = vec![
            begin,
            [
                begin[0] + direction[0] * clear,
                begin[1] + direction[1] * clear,
            ],
        ];
        let nearest = starts
            .iter()
            .flat_map(|start| stops.iter().map(move |stop| (*start, *stop)))
            .min_by(|(a, b), (c, d)| {
                let length = |p: &[f64; 2], q: &[f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
                length(&a.0, &b.0).total_cmp(&length(&c.0, &d.0))
            });
        let Some(((start, leaving), (stop, arriving))) = nearest else {
            return Some(Connector::Path(straight));
        };
        if algorithm.parameter("connRout") != Some("bend") {
            return Some(Connector::Path(vec![start, stop]));
        }
        let bend = |axis: usize| {
            let run = stop[axis] - start[axis];
            let distance = node.values[Kind::BendDist as usize]
                .filter(|distance| *distance > 0.0)
                .map_or(run.abs() / 2.0, |distance| distance.min(run.abs()))
                * run.signum();
            if algorithm.parameter("bendPt") == Some("end") {
                stop[axis] - distance
            } else {
                start[axis] + distance
            }
        };
        let mut path = match (leaving, arriving) {
            (Side::Vertical, Side::Horizontal) => vec![start, [start[0], stop[1]], stop],
            (Side::Horizontal, Side::Vertical) => vec![start, [stop[0], start[1]], stop],
            (Side::Horizontal, _) => {
                let at = bend(0);
                vec![start, [at, start[1]], [at, stop[1]], stop]
            }
            _ => {
                let at = bend(1);
                vec![start, [start[0], at], [stop[0], at], stop]
            }
        };
        path.dedup_by(|a, b| (a[0] - b[0]).abs() < 1.0e-3 && (a[1] - b[1]).abs() < 1.0e-3);
        return (path.len() > 1).then_some(Connector::Path(path));
    }
    let [before, after] = paddings(node, clear);
    let length = clear - before - after;
    if length <= 0.0 {
        return None;
    }
    let breadth = node.values[Kind::HArH as usize]
        .filter(|breadth| *breadth > 0.0)
        .unwrap_or_else(|| extent(&solver.nodes, index, 1));
    let along = before + length / 2.0;
    let has_arrow = |name: &str, default: bool| match algorithm.parameter(name) {
        Some("noArr") => false,
        Some("arr") => true,
        _ => default,
    };
    let preset = match (has_arrow("begSty", false), has_arrow("endSty", true)) {
        (true, true) => "leftRightArrow",
        (true, false) => "leftArrow",
        (false, true) => "rightArrow",
        (false, false) => "rect",
    };
    Some(Connector::Arrow {
        preset,
        centre: [
            begin[0] + direction[0] * along,
            begin[1] + direction[1] * along,
        ],
        length,
        breadth,
        angle_deg: direction[1].atan2(direction[0]).to_degrees(),
    })
}
