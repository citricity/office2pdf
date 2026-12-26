//! The outline of several faces of one drawing taken together.
//!
//! A cube is three faces and a smiley a disc with two eyes on it. A picture
//! shows on all of them, so what cuts it is their union. One clip path or one
//! fill can only hold that as an outline of its own: laid into one path as they
//! are, the faces cancel where they overlap, and in a path each they leave
//! seams.

use std::collections::BTreeMap;

use crate::ir::Subpath;

/// Steps across the outline, of which every point takes the nearest.
const STEPS: f64 = 4_194_304.0;
/// Pairs of edges to compare before giving up. A preset takes some thousands.
const MAX_WORK: usize = 4_000_000;
/// Rounding a crossing to a step can move an edge over another point.
const MAX_ROUNDS: usize = 8;

type Point = (i64, i64);

/// Part of an outline, from its lesser to its greater end, with the faces that
/// it bounds.
struct Edge {
    from: Point,
    to: Point,
    faces: Vec<usize>,
}

/// One outline round all that `faces` fill, each of them even-odd on its own.
/// It fills alike under either rule. Faces too intricate to unite come back in
/// one outline as they are.
pub(super) fn union(faces: &[Vec<Subpath>]) -> Vec<Subpath> {
    match faces {
        [] => Vec::new(),
        [face] => face.clone(),
        _ => united(faces).unwrap_or_else(|| faces.concat()),
    }
}

fn united(faces: &[Vec<Subpath>]) -> Option<Vec<Subpath>> {
    let [left, top, right, bottom] = super::preset_geometry::reach(faces.iter().flatten());
    let reach: f64 = (right - left).max(bottom - top);
    if !(reach.is_finite() && reach > 0.0 && left.is_finite() && top.is_finite()) {
        return None;
    }
    let step: f64 = reach / STEPS;
    let on_grid = |&(x, y): &(f64, f64)| -> Point {
        (
            ((x - left) / step).round() as i64,
            ((y - top) / step).round() as i64,
        )
    };
    let mut parts: Vec<(Point, Point, usize)> = Vec::new();
    for (face, subpaths) in faces.iter().enumerate() {
        for path in subpaths.iter().filter(|path| path.vertices.len() >= 3) {
            let next = path.vertices.iter().cycle().skip(1);
            parts.extend(
                (path.vertices.iter().zip(next))
                    .map(|(from, to)| (on_grid(from), on_grid(to), face)),
            );
        }
    }
    let mut work: usize = MAX_WORK;
    let mut edges: Vec<Edge> = merged(parts);
    for round in 0.. {
        let Some(parts) = split(&edges, &mut work)? else {
            break;
        };
        if round == MAX_ROUNDS {
            return None;
        }
        edges = merged(parts);
    }
    let rings: Vec<Vec<Point>> = joined(outer_edges(&edges, faces.len(), &mut work)?)?;
    Some(
        rings
            .into_iter()
            .map(|ring| {
                Subpath::closed_outline(
                    ring.into_iter()
                        .map(|(x, y)| (left + x as f64 * step, top + y as f64 * step))
                        .collect(),
                )
            })
            .collect(),
    )
}

/// Each edge once, from left to right. Where a face runs along one twice, it
/// bounds nothing there.
fn merged(parts: Vec<(Point, Point, usize)>) -> Vec<Edge> {
    let mut parts: Vec<(Point, Point, usize)> = (parts.into_iter())
        .filter(|(from, to, _)| from != to)
        .map(|(from, to, face)| (from.min(to), from.max(to), face))
        .collect();
    parts.sort_unstable();
    let mut edges: Vec<Edge> = Vec::with_capacity(parts.len());
    for same in parts.chunk_by(|a, b| a == b) {
        if same.len() % 2 == 0 {
            continue;
        }
        let (from, to, face) = same[0];
        match edges.last_mut() {
            Some(last) if (last.from, last.to) == (from, to) => last.faces.push(face),
            _ => edges.push(Edge {
                from,
                to,
                faces: vec![face],
            }),
        }
    }
    edges
}

/// On which side of the line from `from` to `to` a point lies: below it, as the
/// page runs, where positive.
fn side(from: Point, to: Point, point: Point) -> i64 {
    (to.0 - from.0) * (point.1 - from.1) - (to.1 - from.1) * (point.0 - from.0)
}

/// Cut the edges, which are in order, wherever they meet. `Some(None)` where
/// they meet at their ends only, `None` when that is too much work.
#[allow(clippy::type_complexity)]
fn split(edges: &[Edge], work: &mut usize) -> Option<Option<Vec<(Point, Point, usize)>>> {
    let mut cuts: Vec<Vec<Point>> = vec![Vec::new(); edges.len()];
    let mut is_cut: bool = false;
    for (index, a) in edges.iter().enumerate() {
        let (top, bottom) = (a.from.1.min(a.to.1), a.from.1.max(a.to.1));
        for (after, b) in edges.iter().enumerate().skip(index + 1) {
            if b.from.0 > a.to.0 {
                break;
            }
            *work = work.checked_sub(1)?;
            if b.from.1.min(b.to.1) > bottom || b.from.1.max(b.to.1) < top {
                continue;
            }
            let mut cut = |edge: usize, point: Point| {
                if point != edges[edge].from && point != edges[edge].to {
                    cuts[edge].push(point);
                    is_cut = true;
                }
            };
            let on_a = [side(a.from, a.to, b.from), side(a.from, a.to, b.to)];
            let on_b = [side(b.from, b.to, a.from), side(b.from, b.to, a.to)];
            if on_a[0].signum() * on_a[1].signum() < 0 && on_b[0].signum() * on_b[1].signum() < 0 {
                let whole = i128::from(on_b[0]) - i128::from(on_b[1]);
                let along = |from: i64, to: i64| {
                    let way = i128::from(to - from) * i128::from(on_b[0]);
                    from + (way as f64 / whole as f64).round() as i64
                };
                let point: Point = (along(a.from.0, a.to.0), along(a.from.1, a.to.1));
                cut(index, point);
                cut(after, point);
                continue;
            }
            let within = |edge: &Edge, (x, y): Point| {
                (edge.from.0..=edge.to.0).contains(&x)
                    && (edge.from.1.min(edge.to.1)..=edge.from.1.max(edge.to.1)).contains(&y)
            };
            for (point, on) in [(b.from, on_a[0]), (b.to, on_a[1])] {
                if on == 0 && within(a, point) {
                    cut(index, point);
                }
            }
            for (point, on) in [(a.from, on_b[0]), (a.to, on_b[1])] {
                if on == 0 && within(b, point) {
                    cut(after, point);
                }
            }
        }
    }
    if !is_cut {
        return Some(None);
    }
    let mut parts: Vec<(Point, Point, usize)> = Vec::new();
    for (edge, mut cuts) in edges.iter().zip(cuts) {
        // An edge runs from its lesser end to its greater one.
        cuts.sort_unstable();
        let mut from: Point = edge.from;
        for to in cuts.into_iter().chain([edge.to]) {
            *work = work.checked_sub(edge.faces.len())?;
            parts.extend(edge.faces.iter().map(|&face| (from, to, face)));
            from = to;
        }
    }
    Some(Some(parts))
}

/// The edges with a face on one side only, run so that it lies to the right.
fn outer_edges(edges: &[Edge], faces: usize, work: &mut usize) -> Option<Vec<(Point, Point)>> {
    let mut outer: Vec<(Point, Point)> = Vec::new();
    let mut is_in: Vec<bool> = vec![false; faces];
    let mut touched: Vec<usize> = Vec::new();
    for (index, edge) in edges.iter().enumerate() {
        // Twice the middle, which may lie between two steps.
        let middle: Point = (edge.from.0 + edge.to.0, edge.from.1 + edge.to.1);
        let is_upright: bool = edge.from.0 == edge.to.0;
        let mut covering: usize = 0;
        let mut toggle = |face: usize, touched: &mut Vec<usize>| {
            is_in[face] = !is_in[face];
            touched.push(face);
            if is_in[face] {
                covering += 1;
            } else {
                covering -= 1;
            }
            covering > 0
        };
        // What lies between the middle and the page's top, or its left for an
        // upright edge.
        let mut before: bool = false;
        for (other, crossed) in edges.iter().enumerate() {
            if 2 * crossed.from.0 > middle.0 {
                break;
            }
            *work = work.checked_sub(1)?;
            let (from, to) = (
                (2 * crossed.from.0, 2 * crossed.from.1),
                (2 * crossed.to.0, 2 * crossed.to.1),
            );
            let is_crossed: bool = other != index
                && if is_upright {
                    (from.1 > middle.1) != (to.1 > middle.1)
                        && side(from, to, middle).signum() == (from.1 - to.1).signum()
                } else {
                    to.0 > middle.0 && side(from, to, middle) > 0
                };
            if is_crossed {
                for &face in &crossed.faces {
                    before = toggle(face, &mut touched);
                }
            }
        }
        let mut after: bool = before;
        for &face in &edge.faces {
            after = toggle(face, &mut touched);
        }
        // Rightwards the page's bottom is on the right; downwards its left is.
        match (before, after, is_upright) {
            (false, true, false) | (true, false, true) => outer.push((edge.from, edge.to)),
            (true, false, false) | (false, true, true) => outer.push((edge.to, edge.from)),
            _ => {}
        }
        *work = work.checked_sub(touched.len())?;
        for face in touched.drain(..) {
            is_in[face] = false;
        }
    }
    Some(outer)
}

/// Join edges end to end into rings. `None` if one stays open.
fn joined(edges: Vec<(Point, Point)>) -> Option<Vec<Vec<Point>>> {
    let mut onward: BTreeMap<Point, Vec<Point>> = BTreeMap::new();
    for (from, to) in edges {
        onward.entry(from).or_default().push(to);
    }
    let mut rings: Vec<Vec<Point>> = Vec::new();
    while let Some((&start, _)) = onward.first_key_value() {
        let mut ring: Vec<Point> = Vec::new();
        let mut at: Point = start;
        loop {
            let next = onward.get_mut(&at)?;
            let to: Point = next.pop()?;
            if next.is_empty() {
                onward.remove(&at);
            }
            // A point in the middle of a straight run says nothing.
            if let [.., from, middle] = ring[..]
                && side(from, middle, at) == 0
                && (middle.0 - from.0) * (at.0 - middle.0) >= 0
                && (middle.1 - from.1) * (at.1 - middle.1) >= 0
            {
                ring.pop();
            }
            ring.push(at);
            at = to;
            if at == start {
                break;
            }
        }
        rings.push(ring);
    }
    Some(rings)
}

#[cfg(test)]
#[path = "pptx_face_union_tests.rs"]
mod tests;
