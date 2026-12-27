//! The diagram's data model: content points, their tree, and the presentation
//! points that carry a user's changes to the generated shapes.

use std::cell::Cell;
use std::collections::HashMap;

use super::dom::Element;

/// A content connection: parent, place among its children, child, and the
/// points that stand for the parent and sibling transitions.
type Link = (usize, i64, usize, Option<usize>, Option<usize>);

const MAX_POINTS: usize = 20_000;
const MAX_TREE_DEPTH: usize = 64;
const MAX_STEP: i64 = 1 << 20;
/// Points all the axis walks of one diagram may look at together. Each walk is
/// bounded by the data, but a walk per point over all points is not.
const MAX_WALKED: usize = 5_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PointKind {
    Doc,
    Node,
    Assistant,
    ParentTransition,
    SiblingTransition,
    Presentation,
}

#[derive(Debug)]
pub(super) struct Point<'a> {
    pub(super) id: &'a str,
    pub(super) kind: PointKind,
    pub(super) properties: Option<&'a Element>,
    pub(super) shape: Option<&'a Element>,
    pub(super) text: Option<&'a Element>,
    pub(super) style: Option<&'a Element>,
    pub(super) parent: Option<usize>,
    pub(super) depth: usize,
    /// Child points in document order, each node between its two transitions.
    pub(super) children: Vec<usize>,
    /// Its index in its parent's `children`.
    place: usize,
    /// Its place among its siblings of the same sort, from 1, and how many
    /// there are.
    rank: (usize, usize),
    /// A sibling transition with no node after it.
    is_last_transition: bool,
}

impl Point<'_> {
    pub(super) fn is_node(&self) -> bool {
        matches!(self.kind, PointKind::Node | PointKind::Assistant)
    }

    pub(super) fn property(&self, name: &str) -> Option<&str> {
        self.properties?.attr(name)
    }
}

#[derive(Debug)]
pub(super) struct DataModel<'a> {
    pub(super) points: Vec<Point<'a>>,
    pub(super) root: usize,
    presentation: HashMap<(&'a str, &'a str), usize>,
    /// Points looked at so far, up to [`MAX_WALKED`].
    walked: Cell<usize>,
    /// Whether a bound left points out.
    is_cut: Cell<bool>,
}

impl<'a> DataModel<'a> {
    pub(super) fn parse(root: &'a Element) -> Option<Self> {
        let list = root.child("ptLst")?;
        let mut points: Vec<Point<'a>> = Vec::new();
        let mut index: HashMap<&str, usize> = HashMap::new();
        for element in list.children_named("pt").take(MAX_POINTS) {
            let id = element.attr("modelId")?;
            let kind = match element.attr("type").unwrap_or("node") {
                "doc" => PointKind::Doc,
                "asst" => PointKind::Assistant,
                "parTrans" => PointKind::ParentTransition,
                "sibTrans" => PointKind::SiblingTransition,
                "pres" => PointKind::Presentation,
                _ => PointKind::Node,
            };
            index.insert(id, points.len());
            points.push(Point {
                id,
                kind,
                properties: element.child("prSet"),
                shape: element.child("spPr"),
                text: element.child("t"),
                style: element.child("style"),
                parent: None,
                depth: 0,
                children: Vec::new(),
                place: 0,
                rank: (1, 1),
                is_last_transition: kind == PointKind::SiblingTransition,
            });
        }
        let root_index = points
            .iter()
            .position(|point| point.kind == PointKind::Doc)?;

        // parOf connections are the content tree; the others describe the
        // presentation PowerPoint last built, which is what we rebuild.
        let mut links: Vec<Link> = Vec::new();
        if let Some(connections) = root.child("cxnLst") {
            for connection in connections.children_named("cxn").take(MAX_POINTS) {
                if connection.attr("type").unwrap_or("parOf") != "parOf" {
                    continue;
                }
                let look = |name: &str| connection.attr(name).and_then(|id| index.get(id).copied());
                let (Some(source), Some(target)) = (look("srcId"), look("destId")) else {
                    continue;
                };
                let order = connection
                    .attr("srcOrd")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(0);
                links.push((
                    source,
                    order,
                    target,
                    look("parTransId"),
                    look("sibTransId"),
                ));
            }
        }
        links.sort_by_key(|link| (link.0, link.1));
        for (source, _, target, before, after) in links {
            if target == root_index || points[target].parent.is_some() || source == target {
                continue;
            }
            for child in [before, Some(target), after].into_iter().flatten() {
                if points[child].parent.is_none() && child != root_index && child != source {
                    points[child].parent = Some(source);
                    points[source].children.push(child);
                }
            }
        }
        // Depths come from the walk down, so a cycle in the links is simply
        // never reached.
        let mut is_cut: bool = list.children_named("pt").nth(MAX_POINTS).is_some()
            || root
                .child("cxnLst")
                .is_some_and(|all| all.children_named("cxn").nth(MAX_POINTS).is_some());
        let mut queue: Vec<usize> = vec![root_index];
        while let Some(current) = queue.pop() {
            let depth = points[current].depth + 1;
            for child in points[current].children.clone() {
                if depth < MAX_TREE_DEPTH {
                    points[child].depth = depth;
                    queue.push(child);
                }
            }
            if depth >= MAX_TREE_DEPTH {
                is_cut |= !points[current].children.is_empty();
                points[current].children.clear();
            }
        }

        for parent in 0..points.len() {
            place_children(&mut points, parent);
        }

        let mut presentation: HashMap<(&'a str, &'a str), usize> = HashMap::new();
        for element in list.children_named("pt").take(MAX_POINTS) {
            if element.attr("type") != Some("pres") {
                continue;
            }
            if let Some(properties) = element.child("prSet")
                && let Some(owner) = properties.attr("presAssocID")
                && let Some(name) = properties.attr("presName")
                && let Some(point) = element.attr("modelId").and_then(|id| index.get(id))
            {
                presentation.entry((owner, name)).or_insert(*point);
            }
        }
        Some(Self {
            points,
            root: root_index,
            presentation,
            walked: Cell::new(0),
            is_cut: Cell::new(is_cut),
        })
    }

    /// Whether a bound left points of the diagram out.
    pub(super) fn is_cut(&self) -> bool {
        self.is_cut.get() || self.is_exhausted()
    }

    fn is_exhausted(&self) -> bool {
        self.walked.get() > MAX_WALKED
    }

    /// The presentation point saved for a layout node of that name over that
    /// content point.
    pub(super) fn presentation(&self, owner: usize, name: &str) -> Option<usize> {
        self.presentation
            .get(&(self.points[owner].id, name))
            .copied()
    }

    fn siblings(&self, point: usize) -> (&[usize], usize) {
        let Some(parent) = self.points[point].parent else {
            return (&[], 0);
        };
        (&self.points[parent].children, self.points[point].place)
    }

    fn descend(&self, point: usize, out: &mut Vec<usize>) {
        for child in &self.points[point].children {
            out.push(*child);
            self.descend(*child, out);
        }
    }

    /// The points one axis step away from `point`, before type filtering.
    fn step(&self, point: usize, axis: &str) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        match axis {
            "self" => out.push(point),
            "ch" => out.extend(&self.points[point].children),
            "des" => self.descend(point, &mut out),
            "desOrSelf" => {
                out.push(point);
                self.descend(point, &mut out);
            }
            "par" => out.extend(self.points[point].parent),
            "ancst" | "ancstOrSelf" => {
                let mut current = if axis == "ancst" {
                    self.points[point].parent
                } else {
                    Some(point)
                };
                while let Some(ancestor) = current
                    && out.len() < MAX_TREE_DEPTH
                {
                    out.push(ancestor);
                    current = self.points[ancestor].parent;
                }
            }
            "followSib" | "follow" => {
                let (siblings, position) = self.siblings(point);
                for sibling in siblings.iter().skip(position + 1) {
                    out.push(*sibling);
                    if axis == "follow" {
                        self.descend(*sibling, &mut out);
                    }
                }
            }
            "precedSib" | "preced" => {
                let (siblings, position) = self.siblings(point);
                for sibling in siblings.iter().take(position) {
                    out.push(*sibling);
                    if axis == "preced" {
                        self.descend(*sibling, &mut out);
                    }
                }
            }
            "root" => out.push(self.root),
            _ => {}
        }
        out
    }

    fn matches(&self, point: usize, kind: &str) -> bool {
        let point = self.points[point].kind;
        match kind {
            "all" => point != PointKind::Presentation,
            "doc" => point == PointKind::Doc,
            "node" => matches!(point, PointKind::Node | PointKind::Assistant),
            "norm" => point == PointKind::Node,
            "nonNorm" => point != PointKind::Node,
            "asst" => point == PointKind::Assistant,
            // Transitions are not "non-assistants" here: the layouts use this
            // to draw a box per ordinary child.
            "nonAsst" => point == PointKind::Node,
            "parTrans" => point == PointKind::ParentTransition,
            "sibTrans" => point == PointKind::SiblingTransition,
            "pres" => point == PointKind::Presentation,
            _ => false,
        }
    }

    /// Follow an iterator's axis list from `from`.
    pub(super) fn select(&self, from: usize, iterator: &Element) -> Vec<usize> {
        let list = |name: &'static str| -> Vec<&str> {
            iterator
                .attr(name)
                .map(|value| value.split_whitespace().collect())
                .unwrap_or_default()
        };
        let axes = list("axis");
        if axes.is_empty() || axes == ["none"] {
            return Vec::new();
        }
        let (kinds, starts, counts, steps, hides) = (
            list("ptType"),
            list("st"),
            list("cnt"),
            list("step"),
            list("hideLastTrans"),
        );
        let number = |values: &[&str], index: usize, default: i64| -> i64 {
            values
                .get(index)
                .and_then(|value| value.parse().ok())
                .unwrap_or(default)
        };
        let mut current: Vec<usize> = vec![from];
        for (index, axis) in axes.iter().take(16).enumerate() {
            let kind = kinds.get(index).copied().unwrap_or("all");
            let hide = !matches!(hides.get(index).copied(), Some("0" | "false"));
            let mut next: Vec<usize> = Vec::new();
            for point in &current {
                if self.is_exhausted() {
                    return Vec::new();
                }
                let walked: Vec<usize> = self.step(*point, axis);
                self.walked.set(self.walked.get() + walked.len() + 1);
                let found: Vec<usize> = walked
                    .into_iter()
                    .filter(|candidate| self.matches(*candidate, kind))
                    .filter(|candidate| !(hide && self.points[*candidate].is_last_transition))
                    .collect();
                let length = found.len() as i64;
                let step = match number(&steps, index, 1) {
                    0 => 1,
                    step => step.clamp(-MAX_STEP, MAX_STEP),
                };
                let count = number(&counts, index, 0);
                // A negative start counts back from the end, and so does a
                // backward walk that names no start.
                let start = number(&starts, index, if step < 0 { -1 } else { 1 });
                let mut at = if start < 0 {
                    (length.saturating_add(start)).max(0)
                } else {
                    start - 1
                };
                let mut taken: i64 = 0;
                while at >= 0 && at < length && (count <= 0 || taken < count) {
                    next.push(found[at as usize]);
                    at += step;
                    taken += 1;
                }
                if next.len() > MAX_POINTS {
                    next.truncate(MAX_POINTS);
                    self.is_cut.set(true);
                    break;
                }
            }
            current = next;
        }
        current
    }

    /// Position of a point among its siblings of the same sort, and how many
    /// there are.
    pub(super) fn position(&self, point: usize) -> (usize, usize) {
        self.points[point].rank
    }
}

/// Note where each child of `parent` stands among the others.
fn place_children(points: &mut [Point<'_>], parent: usize) {
    let children = points[parent].children.clone();
    // Nodes of either kind count together, transitions each with their own.
    let sort = |point: &Point<'_>| (!point.is_node()).then_some(point.kind as usize);
    let mut counts: HashMap<Option<usize>, usize> = HashMap::new();
    for (place, &child) in children.iter().enumerate() {
        let count = counts.entry(sort(&points[child])).or_default();
        *count += 1;
        points[child].rank.0 = *count;
        points[child].place = place;
    }
    let mut node_follows = false;
    for &child in children.iter().rev() {
        let point = &mut points[child];
        point.rank.1 = counts[&sort(point)];
        point.is_last_transition &= !node_follows;
        node_follows |= point.is_node();
    }
}
