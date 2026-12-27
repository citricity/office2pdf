//! Running a layout definition over the data model: `forEach`, `choose` and
//! `layoutNode` become a tree of shapes-to-be, each with the algorithm,
//! constraints and rules that apply to it.

use std::collections::HashMap;

use super::constraints::{Constraint, Rule, VALUE_KINDS};
use super::dom::Element;
use super::model::DataModel;

/// Shapes one diagram may produce. PowerPoint's own diagrams stay in the
/// hundreds; the bound is for files built to explode.
const MAX_NODES: usize = 3_000;
const MAX_STEPS: usize = 200_000;
const MAX_DEPTH: usize = 90;

#[derive(Debug, Clone, Default)]
pub(super) struct Algorithm<'a> {
    pub(super) kind: &'a str,
    parameters: Vec<(&'a str, &'a str)>,
}

impl<'a> Algorithm<'a> {
    fn parse(element: &'a Element) -> Self {
        Self {
            kind: element.attr("type").unwrap_or("composite"),
            parameters: element
                .children_named("param")
                .filter_map(|param| Some((param.attr("type")?, param.attr("val")?)))
                .collect(),
        }
    }

    pub(super) fn parameter(&self, name: &str) -> Option<&'a str> {
        self.parameters
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| *value)
    }

    pub(super) fn number(&self, name: &str) -> Option<f64> {
        self.parameter(name)?
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
    }
}

/// How a user moved or resized one shape, as fractions of its own size.
#[derive(Debug, Clone, Copy)]
pub(super) struct Custom {
    pub(super) scale: [f64; 2],
    pub(super) offset: [f64; 2],
    pub(super) angle_deg: f64,
    pub(super) radius_scale: f64,
    pub(super) radius_shift: f64,
}

impl Default for Custom {
    fn default() -> Self {
        Self {
            scale: [1.0, 1.0],
            offset: [0.0, 0.0],
            angle_deg: 0.0,
            radius_scale: 1.0,
            radius_shift: 0.0,
        }
    }
}

impl Custom {
    fn parse(properties: Option<&Element>) -> Self {
        let fraction = |name: &str| -> Option<f64> {
            let raw = properties?.attr(name)?;
            let value = match raw.strip_suffix('%') {
                Some(percent) => percent.parse::<f64>().ok()? / 100.0,
                None => raw.parse::<f64>().ok()? / 100_000.0,
            };
            value.is_finite().then(|| value.clamp(-1_000.0, 1_000.0))
        };
        let offset = |axis: &str| {
            fraction(&format!("custLinFact{axis}")).unwrap_or(0.0)
                + fraction(&format!("custLinFactNeighbor{axis}")).unwrap_or(0.0)
        };
        Self {
            scale: [
                fraction("custScaleX").unwrap_or(1.0).max(0.0),
                fraction("custScaleY").unwrap_or(1.0).max(0.0),
            ],
            offset: [offset("X"), offset("Y")],
            angle_deg: properties
                .and_then(|element| element.attr("custAng"))
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite())
                .map_or(0.0, |value| value / 60_000.0),
            radius_scale: fraction("custRadScaleRad").unwrap_or(1.0),
            radius_shift: fraction("custRadScaleInc").unwrap_or(0.0),
        }
    }
}

#[derive(Debug)]
pub(super) struct Node<'a> {
    pub(super) name: &'a str,
    /// The content point this shape stands for.
    pub(super) point: usize,
    /// The saved presentation point that carries its formatting.
    pub(super) saved: Option<usize>,
    pub(super) parent: Option<usize>,
    pub(super) children: Vec<usize>,
    pub(super) algorithm: Algorithm<'a>,
    pub(super) shape: Option<&'a Element>,
    pub(super) constraints: Vec<Constraint<'a>>,
    pub(super) rules: Vec<Rule<'a>>,
    /// Content points whose text the shape shows.
    pub(super) text: Vec<usize>,
    /// Whether the definition says which points `text` is.
    states_text: bool,
    pub(super) style_label: Option<&'a str>,
    pub(super) reverse_order: Option<bool>,
    variables: HashMap<&'a str, &'a str>,
    pub(super) custom: Custom,
    pub(super) values: [Option<f64>; VALUE_KINDS],
    pub(super) solve: super::solve::State,
}

impl<'a> Node<'a> {
    /// The drawn geometry: a preset's name, `conn` for a connector, or
    /// nothing for a node that only arranges others.
    pub(super) fn outline(&self) -> Option<&'a str> {
        let shape: &'a Element = self.shape?;
        shape
            .attr("type")
            .filter(|kind| !kind.is_empty() && *kind != "none")
    }

    pub(super) fn hides_geometry(&self) -> bool {
        self.shape
            .and_then(|shape| shape.attr("hideGeom"))
            .is_some_and(|value| value == "1" || value == "true")
    }

    pub(super) fn is_visible(&self) -> bool {
        self.outline().is_some() && !self.hides_geometry()
    }

    pub(super) fn is_connector(&self) -> bool {
        self.algorithm.kind == "conn"
    }

    pub(super) fn is_text(&self) -> bool {
        self.algorithm.kind == "tx"
    }

    /// The outline's rotation, normalized to a turn.
    pub(super) fn rotation_deg(&self) -> f64 {
        self.shape
            .and_then(|shape| shape.attr("rot"))
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .unwrap_or(0.0)
            .rem_euclid(360.0)
    }
}

pub(super) struct Builder<'a, 'm> {
    model: &'m DataModel<'a>,
    named: HashMap<&'a str, &'a Element>,
    pub(super) nodes: Vec<Node<'a>>,
    steps: usize,
    /// Whether a bound left part of the diagram out.
    is_cut: bool,
}

impl<'a, 'm> Builder<'a, 'm> {
    pub(super) fn build(layout: &'a Element, model: &'m DataModel<'a>) -> Option<Vec<Node<'a>>> {
        let mut named = HashMap::new();
        collect_named(layout, &mut named);
        let mut builder = Self {
            model,
            named,
            nodes: Vec::new(),
            steps: 0,
            is_cut: false,
        };
        let root = layout.child("layoutNode")?;
        builder.layout_node(root, model.root, None, 0);
        // Part of a diagram would lose names without a word.
        (!builder.nodes.is_empty() && !builder.is_cut && !model.is_cut()).then_some(builder.nodes)
    }

    fn layout_node(
        &mut self,
        element: &'a Element,
        point: usize,
        parent: Option<usize>,
        depth: usize,
    ) {
        if self.nodes.len() >= MAX_NODES || depth > MAX_DEPTH {
            self.is_cut = true;
            return;
        }
        let name = element.attr("name").unwrap_or("");
        let saved = self.model.presentation(point, name);
        let properties = saved.and_then(|saved| self.model.points[saved].properties);
        let index = self.nodes.len();
        self.nodes.push(Node {
            name,
            point,
            saved,
            parent,
            children: Vec::new(),
            algorithm: Algorithm {
                kind: "composite",
                parameters: Vec::new(),
            },
            shape: None,
            constraints: Vec::new(),
            rules: Vec::new(),
            text: Vec::new(),
            states_text: false,
            style_label: element.attr("styleLbl").filter(|label| !label.is_empty()),
            reverse_order: element.attr("chOrder").map(|order| order == "t"),
            variables: HashMap::new(),
            custom: Custom::parse(properties),
            values: [None; VALUE_KINDS],
            solve: Default::default(),
        });
        if let Some(parent) = parent {
            self.nodes[parent].children.push(index);
        }
        // The definition's defaults first, so that what the user picked for
        // this shape wins.
        let saved_variables = properties.and_then(|element| element.child("presLayoutVars"));
        for source in [element.child("varLst"), saved_variables]
            .into_iter()
            .flatten()
        {
            for variable in &source.children {
                let value = variable
                    .attr("val")
                    .unwrap_or_else(|| default_variable(&variable.name));
                self.nodes[index].variables.insert(&variable.name, value);
            }
        }
        self.contents(element, point, index, depth + 1);
        // A text shape that does not say what it presents shows its own point.
        let node = &mut self.nodes[index];
        if !node.states_text && node.algorithm.kind == "tx" {
            node.text = vec![point];
        }
    }

    fn contents(&mut self, element: &'a Element, point: usize, node: usize, depth: usize) {
        if depth > MAX_DEPTH {
            self.is_cut = true;
            return;
        }
        for child in &element.children {
            self.steps += 1;
            if self.steps >= MAX_STEPS {
                self.is_cut = true;
                return;
            }
            match child.name.as_str() {
                "layoutNode" => self.layout_node(child, point, Some(node), depth),
                "forEach" => {
                    let body = match child.attr("ref").filter(|name| !name.is_empty()) {
                        Some(name) => match self.named.get(name) {
                            Some(body) => *body,
                            None => continue,
                        },
                        None => child,
                    };
                    for selected in self.model.select(point, body) {
                        self.contents(body, selected, node, depth + 1);
                    }
                }
                "choose" => {
                    let branch = child
                        .children_named("if")
                        .find(|condition| self.holds(condition, point, node))
                        .or_else(|| child.child("else"));
                    if let Some(branch) = branch {
                        self.contents(branch, point, node, depth + 1);
                    }
                }
                "alg" => self.nodes[node].algorithm = Algorithm::parse(child),
                "shape" => self.nodes[node].shape = Some(child),
                "presOf" => {
                    self.nodes[node].states_text = true;
                    self.nodes[node].text = self.model.select(point, child);
                    if self.nodes[node].text.len() > MAX_NODES {
                        self.is_cut = true;
                        return;
                    }
                }
                "constrLst" => self.nodes[node]
                    .constraints
                    .extend(child.children_named("constr").filter_map(Constraint::parse)),
                "ruleLst" => self.nodes[node]
                    .rules
                    .extend(child.children_named("rule").filter_map(Rule::parse)),
                _ => {}
            }
        }
    }

    /// A layout variable, looked up through the enclosing shapes.
    fn variable(&self, name: &str, node: usize) -> &str {
        let mut current = Some(node);
        while let Some(index) = current {
            if let Some(value) = self.nodes[index].variables.get(name) {
                return value;
            }
            current = self.nodes[index].parent;
        }
        default_variable(name)
    }

    fn holds(&self, condition: &Element, point: usize, node: usize) -> bool {
        let expected = condition.attr("val").unwrap_or("");
        let operator = condition.attr("op").unwrap_or("equ");
        let function = condition.attr("func").unwrap_or("");
        if function == "var" {
            let actual = self.variable(condition.attr("arg").unwrap_or(""), node);
            return match (actual.parse::<i64>(), expected.parse::<i64>()) {
                (Ok(actual), Ok(expected)) => compare(actual, operator, expected),
                _ if operator == "neq" => actual != expected,
                _ => actual == expected,
            };
        }
        let selected = self.model.select(point, condition);
        let actual: i64 = match function {
            "cnt" => selected.len() as i64,
            "pos" | "revPos" | "posEven" | "posOdd" => {
                let Some(first) = selected
                    .iter()
                    .copied()
                    .find(|candidate| *candidate == point)
                    .or_else(|| selected.first().copied())
                else {
                    return false;
                };
                let (position, count) = self.model.position(first);
                match function {
                    "pos" => position as i64,
                    "revPos" => (count + 1).saturating_sub(position) as i64,
                    "posEven" => i64::from(position % 2 == 0),
                    _ => i64::from(position % 2 == 1),
                }
            }
            "depth" => selected
                .first()
                .map_or(0, |selected| self.model.points[*selected].depth as i64),
            "maxDepth" => {
                // Depth below the point the last axis started from.
                let axis = condition.attr("axis").unwrap_or("");
                let base = match axis.split_whitespace().next() {
                    Some("par") => self.model.points[point]
                        .parent
                        .map_or(0, |parent| self.model.points[parent].depth),
                    Some("root") => 0,
                    _ => self.model.points[point].depth,
                };
                selected
                    .iter()
                    .map(|selected| self.model.points[*selected].depth)
                    .max()
                    .map_or(0, |deepest| deepest.saturating_sub(base) as i64)
            }
            _ => return false,
        };
        expected
            .parse::<i64>()
            .is_ok_and(|expected| compare(actual, operator, expected))
    }
}

/// What a layout variable stands at when it is not stated.
fn default_variable(name: &str) -> &'static str {
    match name {
        "dir" => "norm",
        "hierBranch" => "std",
        "chMax" | "chPref" => "-1",
        "bulletEnabled" | "orgChart" => "0",
        "animLvl" | "animOne" => "none",
        _ => "",
    }
}

fn compare(actual: i64, operator: &str, expected: i64) -> bool {
    match operator {
        "equ" => actual == expected,
        "neq" => actual != expected,
        "gt" => actual > expected,
        "lt" => actual < expected,
        "gte" => actual >= expected,
        "lte" => actual <= expected,
        _ => false,
    }
}

fn collect_named<'a>(element: &'a Element, named: &mut HashMap<&'a str, &'a Element>) {
    for child in &element.children {
        if child.name == "forEach"
            && child.attr("ref").is_none_or(str::is_empty)
            && let Some(name) = child.attr("name")
        {
            named.entry(name).or_insert(child);
        }
        collect_named(child, named);
    }
}
