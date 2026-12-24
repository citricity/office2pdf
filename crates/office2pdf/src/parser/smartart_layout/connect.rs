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
    /// An arrow round a circle, clockwise from `start_deg` to its tip.
    Arc {
        /// The box of the preset, which the head's outer corner touches.
        frame: [f64; 4],
        breadth: f64,
        head_deg: f64,
        start_deg: f64,
        tip_deg: f64,
        /// Mirrored left to right: the tip is at the connector's start.
        reversed: bool,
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

pub(super) fn ends(solver: &Solver<'_, '_>, index: usize) -> Option<(usize, usize)> {
    let node = &solver.nodes[index];
    let joined = joined_points(solver, node.point);
    let from = endpoint(
        solver,
        index,
        joined.map(|(from, _)| from),
        node.algorithm.parameter("srcNode"),
    )?;
    let to = endpoint(
        solver,
        index,
        joined.map(|(_, to)| to),
        node.algorithm.parameter("dstNode"),
    )?;
    (from != to).then_some((from, to))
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
    let near = reach(from, direction, round);
    let clear = distance - near - reach(to, direction, round);
    let begin = [
        start[0] + direction[0] * near,
        start[1] + direction[1] * near,
    ];
    Some((begin, direction, clear))
}

pub(super) fn distance(solver: &Solver<'_, '_>, index: usize) -> Option<f64> {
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

/// A curved arrow on the circle of the connector's stated diameter, clockwise
/// from one shape's connection site to the other's.
///
/// The measures are those of PowerPoint's segmented cycle: a shaft of .6 of
/// the arrow's breadth and a head of 1.4 of it, half as long as the breadth.
fn arc(solver: &Solver<'_, '_>, index: usize) -> Option<Connector> {
    let node = &solver.nodes[index];
    let algorithm = &node.algorithm;
    let reversed = match (algorithm.parameter("begSty"), algorithm.parameter("endSty")) {
        (Some("arr"), Some("noArr")) => true,
        (None | Some("noArr"), None | Some("arr")) => false,
        _ => return None,
    };
    let radius = node.values[Kind::Diam as usize]? / 2.0;
    let breadth = extent(&solver.nodes, index, 1);
    let (from, to) = ends(solver, index)?;
    let end = |shape: usize, sites: Option<&str>| {
        let area = rectangle(solver, shape);
        sites
            .and_then(|names| site(area, names.split_whitespace().next()?))
            .map_or(centre(area), |(at, _)| at)
    };
    let start = end(from, algorithm.parameter("begPts"));
    let stop = end(to, algorithm.parameter("endPts"));
    let half = [(stop[0] - start[0]) / 2.0, (stop[1] - start[1]) / 2.0];
    let reach = half[0].hypot(half[1]);
    if radius <= 0.0 || breadth <= 0.0 || reach <= 1.0e-6 {
        return None;
    }
    // The centre lies to the right of the way from one to the other.
    let away = (radius * radius - reach * reach).max(0.0).sqrt() / reach;
    let middle = [
        start[0] + half[0] - half[1] * away,
        start[1] + half[1] + half[0] * away,
    ];
    let angle = |at: [f64; 2]| {
        let across = at[0] - middle[0];
        // A mirrored arrow turns the other way from the other side.
        let across = if reversed { -across } else { across };
        (at[1] - middle[1])
            .atan2(across)
            .to_degrees()
            .rem_euclid(360.0)
    };
    let (start_deg, tip_deg) = if reversed {
        (angle(stop), angle(start))
    } else {
        (angle(start), angle(stop))
    };
    let side = 2.0 * radius + 1.3 * breadth;
    Some(Connector::Arc {
        frame: [middle[0] - side / 2.0, middle[1] - side / 2.0, side, side],
        breadth,
        head_deg: (breadth / 2.0 / radius).to_degrees(),
        start_deg,
        tip_deg,
        reversed,
    })
}

pub(super) fn connector(solver: &Solver<'_, '_>, index: usize) -> Option<Connector> {
    let node = &solver.nodes[index];
    let algorithm = &node.algorithm;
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
    if algorithm.parameter("connRout") == Some("curve")
        && let Some(arc) = arc(solver, index)
    {
        return Some(arc);
    }
    let [before, after] = paddings(node, clear);
    let length = clear - before - after;
    if length <= 0.0 {
        return None;
    }
    let breadth = extent(&solver.nodes, index, 1);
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
