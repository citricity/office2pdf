//! The diagram's data model: content points, their tree, and the presentation
//! points that carry a user's changes to the generated shapes.

use std::collections::HashMap;

use super::dom::Element;

/// A content connection: parent, place among its children, child, and the
/// points that stand for the parent and sibling transitions.
type Link = (usize, i64, usize, Option<usize>, Option<usize>);

const MAX_POINTS: usize = 20_000;
const MAX_TREE_DEPTH: usize = 64;
const MAX_STEP: i64 = 1 << 20;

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
                points[current].children.clear();
            }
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
        })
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
        let children = self.points[parent].children.as_slice();
        let position = children
            .iter()
            .position(|child| *child == point)
            .unwrap_or(0);
        (children, position)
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

    fn is_last_transition(&self, point: usize) -> bool {
        if self.points[point].kind != PointKind::SiblingTransition {
            return false;
        }
        let (siblings, position) = self.siblings(point);
        !siblings
            .iter()
            .skip(position + 1)
            .any(|sibling| self.points[*sibling].is_node())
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
                let found: Vec<usize> = self
                    .step(*point, axis)
                    .into_iter()
                    .filter(|candidate| self.matches(*candidate, kind))
                    .filter(|candidate| !(hide && self.is_last_transition(*candidate)))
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
        let (siblings, _) = self.siblings(point);
        let same: Vec<usize> = siblings
            .iter()
            .copied()
            .filter(|sibling| {
                self.points[*sibling].is_node() == self.points[point].is_node()
                    && (self.points[point].is_node()
                        || self.points[*sibling].kind == self.points[point].kind)
            })
            .collect();
        let position = same.iter().position(|sibling| *sibling == point);
        (position.map_or(1, |index| index + 1), same.len().max(1))
    }
}
