//! Turning constraints into rectangles: each algorithm places a node's
//! children, and what does not fit is shrunk the way the definition's rules
//! say, or in proportion where they say nothing.

use super::constraints::{Kind, equal_groups, evaluate, extent, own_extent, sized_extent, targets};
use super::model::{DataModel, PointKind};
use super::text::TextBlock;
use super::tree::Node;

/// A line of items: each with its place along it, then its length and breadth.
type Line = (Vec<(usize, f64)>, f64, f64);

/// Constraint passes one diagram may cost; past it the current state stands.
const MAX_WORK: usize = 60_000_000;
const TOLERANCE: f64 = 1.0e-3;
/// How often a shape grows for its text before its height stands: each pass
/// leaves the share of the last growth that went to the margins.
const MAX_GROWTH_PASSES: usize = 24;
/// How far past the frame text may reach, as a share of it: the shapes of
/// some layouts stand out a little.
const FRAME_SLACK: f64 = 0.02;
/// Text a diagram is reduced to below this size, in points, is not worth it.
const LEAST_REDUCED_FONT: f64 = 4.0;
/// Fewer letters a line than this many ems hold are no words any more.
const LEAST_BROKEN_WIDTH: f64 = 2.0;

/// What the solver has decided about a node so far.
#[derive(Debug, Clone)]
pub(super) struct State {
    /// An extent a rule let the node's text push out.
    pub(super) grown: [Option<f64>; 2],
    /// How large that extent may get.
    pub(super) ceiling: [Option<f64>; 2],
    /// A factor a rule raised on the node's own extent constraint.
    pub(super) factor: [Option<f64>; 2],
    /// The share of its own extent the node lets its contents count on.
    pub(super) scale: [f64; 2],
    /// Reduction of the node's constrained extent.
    pub(super) shrink: [f64; 2],
    /// The size the user set the shape's text to, which nothing changes.
    pub(super) fixed_font: Option<f64>,
    /// How far each side of a shape in a pyramid leans in.
    pub(super) slant: Option<[f64; 2]>,
    /// Whether another shape's font size sets this one's, primary first.
    pub(super) is_tied: [bool; 2],
    /// Whether the height is defined as equal to the width, and by how much
    /// a bound on the one would have to reduce both.
    pub(super) is_square: bool,
    /// The extent the last round of constraints ended with.
    pub(super) settled: [Option<f64>; 2],
    /// Whether the shape's own constraints put a bound on the extent.
    pub(super) is_bound: [bool; 2],
    /// The gap between a grid's rows as drawn, where it depends on a shape
    /// whose aspect ratio makes it smaller than its constraints say.
    pub(super) spacing: Option<f64>,
    /// Whether a container states the extent.
    pub(super) is_given: [bool; 2],
    pub(super) squeeze: f64,
    /// Largest primary and secondary font sizes that still fit.
    pub(super) font_cap: [f64; 2],
    pub(super) size: [f64; 2],
    /// The size before the user's own scaling.
    natural: [f64; 2],
    /// Position in the parent, then in the diagram.
    pub(super) at: [f64; 2],
    /// Clear distance between the shapes a connector joins, once placed.
    pub(super) connector_gap: Option<f64>,
    /// The diameter of the ring a cycle puts its shapes on.
    pub(super) ring: Option<f64>,
    /// Clockwise turn a cycle gave the shape.
    pub(super) angle_deg: f64,
    /// The box a hierarchy lines up: the node's own, without descendants.
    anchor: [f64; 4],
    content: [f64; 2],
}

impl Default for State {
    fn default() -> Self {
        Self {
            grown: [None; 2],
            ceiling: [None; 2],
            factor: [None; 2],
            scale: [1.0; 2],
            shrink: [1.0; 2],
            fixed_font: None,
            slant: None,
            is_tied: [false; 2],
            is_square: false,
            is_given: [false; 2],
            settled: [None; 2],
            is_bound: [false; 2],
            spacing: None,
            squeeze: 1.0,
            font_cap: [f64::INFINITY; 2],
            size: [0.0; 2],
            natural: [0.0; 2],
            at: [0.0; 2],
            connector_gap: None,
            ring: None,
            angle_deg: 0.0,
            anchor: [0.0; 4],
            content: [0.0; 2],
        }
    }
}

/// Whether text at `place` shows on the slide, within a hair of the frame.
fn is_inside(frame: [f64; 2], place: &[f64; 4]) -> bool {
    (0..2).all(|axis| {
        let slack = frame[axis] * FRAME_SLACK;
        place[axis] >= -slack && place[axis + 2] <= frame[axis] + slack
    })
}

pub(super) struct Solver<'a, 'm> {
    pub(super) nodes: Vec<Node<'a>>,
    pub(super) model: &'m DataModel<'a>,
    /// Text per node; empty for a node that shows none.
    pub(super) texts: Vec<Option<TextBlock>>,
    pub(super) frame: [f64; 2],
    work: usize,
}

impl<'a, 'm> Solver<'a, 'm> {
    pub(super) fn new(
        mut nodes: Vec<Node<'a>>,
        model: &'m DataModel<'a>,
        texts: Vec<Option<TextBlock>>,
        frame: [f64; 2],
    ) -> Self {
        for (node, text) in nodes.iter_mut().zip(&texts) {
            node.solve.fixed_font = text.as_ref().and_then(TextBlock::fixed_size);
        }
        Self {
            nodes,
            model,
            texts,
            frame,
            work: 0,
        }
    }

    /// Work out where every shape stands. `false` when the text cannot be
    /// shown in the frame at a size anyone could read.
    #[must_use]
    pub(super) fn solve(&mut self) -> bool {
        self.settle();
        for _ in 0..4 {
            let fonts = self.fit_fonts();
            let heights = self.equalize();
            if !(fonts || heights) || self.exhausted() {
                break;
            }
            self.settle();
        }
        // A tree whose shapes and gaps are stated as lengths, which nothing
        // in the frame changes, is drawn as large as they say and then
        // reduced as a whole, its text with it.
        let zoom = if self.is_family(0) && !self.exhausted() {
            let ratio = self.overflow(0);
            ratio[0].min(ratio[1]).clamp(1.0e-3, 1.0)
        } else {
            1.0
        };
        if zoom < 1.0 - TOLERANCE {
            self.frame = self.frame.map(|extent| extent / zoom);
        }
        self.evaluate();
        self.arrange(0);
        let size = self.nodes[0].solve.size;
        self.place(
            0,
            [0, 1].map(|axis| ((self.frame[axis] - size[axis]) / 2.0).max(0.0)),
        );
        // Connectors state their paddings against the gap they end up with.
        for index in 0..self.nodes.len() {
            if self.nodes[index].is_connector() {
                self.nodes[index].solve.connector_gap = super::connect::distance(self, index);
            }
        }
        self.evaluate();
        if zoom < 1.0 - TOLERANCE {
            self.reduce(zoom);
        }
        self.keep_text_in_frame()
    }

    /// Move a diagram whose text reaches past the frame back into it, reduced
    /// as a whole where it is larger. What lies off the slide does not print.
    fn keep_text_in_frame(&mut self) -> bool {
        let frame = self.frame;
        for index in 0..self.nodes.len() {
            self.fit_lone_text(index);
        }
        for _ in 0..4 {
            let shown: Vec<usize> = (0..self.nodes.len())
                .filter(|index| self.prints_text(*index))
                .collect();
            let Some(places) = (shown.iter())
                .map(|index| self.printed_text(*index))
                .collect::<Option<Vec<_>>>()
            else {
                return false;
            };
            if places.iter().all(|place| is_inside(frame, place)) {
                return true;
            }
            let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            for (index, place) in shown.iter().zip(&places) {
                let state = &self.nodes[*index].solve;
                for axis in 0..2 {
                    let shape = [state.at[axis], state.at[axis] + state.size[axis]];
                    bounds[axis] = bounds[axis].min(place[axis]).min(shape[0]);
                    bounds[axis + 2] = bounds[axis + 2].max(place[axis + 2]).max(shape[1]);
                }
            }
            let factor = (0..2)
                .map(|axis| frame[axis] / (bounds[axis + 2] - bounds[axis]).max(1.0e-6))
                .fold(1.0, f64::min);
            if factor < 1.0 {
                // A size nothing states is reduced like the others.
                for index in &shown {
                    let (primary, secondary) = self.fonts(*index);
                    let cap = &mut self.nodes[*index].solve.font_cap;
                    *cap = [cap[0].min(primary), cap[1].min(secondary)];
                }
                self.reduce(factor);
                self.frame = frame;
                if (shown.iter()).any(|index| self.fonts(*index).0 < LEAST_REDUCED_FONT) {
                    return false;
                }
            }
            for node in &mut self.nodes {
                for axis in 0..2 {
                    let [low, high] = [bounds[axis], bounds[axis + 2]].map(|edge| edge * factor);
                    node.solve.at[axis] +=
                        (-low).max(0.0) - (high - frame[axis]).clamp(0.0, low.max(0.0));
                }
            }
        }
        false
    }

    /// Set text that its shape breaks into letters, or that runs off the frame
    /// from a shape it is too long for, smaller than the definition lets it
    /// be, down to the size at which it fits.
    fn fit_lone_text(&mut self, index: usize) {
        if !self.prints_text(index)
            || self.nodes[index].solve.fixed_font.is_some()
            || (self.printed_text(index)).is_some_and(|place| is_inside(self.frame, &place))
            || self.text_fits(&[index])
        {
            return;
        }
        let kept = self.nodes[index].solve.font_cap;
        let top = self.fonts(index).0;
        let (mut low, mut high) = (LEAST_REDUCED_FONT, top);
        while low < high {
            let middle = ((low + high + 1.0) / 2.0).floor();
            self.nodes[index].solve.font_cap = [kept[0].min(middle), kept[1].min(middle)];
            if self.text_fits(&[index]) {
                low = middle;
            } else {
                high = middle - 1.0;
            }
        }
        self.nodes[index].solve.font_cap = [kept[0].min(low), kept[1].min(low)];
    }

    /// Whether the drawing holds a shape with text for the node.
    pub(super) fn prints_text(&self, index: usize) -> bool {
        self.nodes[index]
            .outline()
            .is_some_and(|outline| outline != "conn")
            && self.is_showing_text(index)
            && self.texts[index]
                .as_ref()
                .is_some_and(|text| !text.is_prompt)
    }

    /// Left, top, right and bottom of the text a node prints, in the diagram;
    /// `None` when its shape is so narrow that only letters are left of words.
    fn printed_text(&self, index: usize) -> Option<[f64; 4]> {
        let node = &self.nodes[index];
        let text = self.texts[index].as_ref()?;
        let turn = super::emit::turn_deg(node);
        let (area, own_turn) = super::emit::text_place(node, turn);
        let margins = self
            .margins(index)
            .map(|margin| margin / super::POINTS_PER_MM);
        let (primary, secondary) = self.fonts(index);
        let width = area[2] - margins[0] - margins[2];
        let room = area[3] - margins[1] - margins[3];
        let (height, is_broken) =
            text.printed_height(width * super::POINTS_PER_MM, primary, secondary);
        if is_broken && width * super::POINTS_PER_MM < primary * LEAST_BROKEN_WIDTH {
            return None;
        }
        let height = height / super::POINTS_PER_MM;
        let slack = match super::emit::anchor(self, index, text) {
            "t" => 0.0,
            "b" => room - height,
            _ => (room - height) / 2.0,
        };
        let (left, top) = (area[0] + margins[0], area[1] + margins[1] + slack);
        // The text turns about the middle of its box.
        let centre = [area[0] + area[2] / 2.0, area[1] + area[3] / 2.0];
        let (sin, cos) = own_turn.to_radians().sin_cos();
        let mut out = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for [x, y] in [
            [left, top],
            [left + width, top],
            [left, top + height],
            [left + width, top + height],
        ] {
            let (x, y) = (x - centre[0], y - centre[1]);
            let at = [centre[0] + x * cos - y * sin, centre[1] + x * sin + y * cos];
            for axis in 0..2 {
                out[axis] = out[axis].min(at[axis]);
                out[axis + 2] = out[axis + 2].max(at[axis]);
            }
        }
        out.iter().all(|edge| edge.is_finite()).then_some(out)
    }

    /// Multiply every length and font size worked out so far.
    fn reduce(&mut self, factor: f64) {
        self.frame = self.frame.map(|extent| extent * factor);
        for node in &mut self.nodes {
            let state = &mut node.solve;
            let maybe = (node.values.iter_mut())
                .chain(&mut state.grown)
                .chain(&mut state.ceiling)
                .chain(&mut state.settled)
                .chain([
                    &mut state.spacing,
                    &mut state.connector_gap,
                    &mut state.ring,
                ])
                .flatten();
            let known = (state.font_cap.iter_mut())
                .chain(&mut state.size)
                .chain(&mut state.natural)
                .chain(&mut state.at)
                .chain(&mut state.anchor)
                .chain(&mut state.content);
            for length in maybe.chain(known) {
                *length *= factor;
            }
        }
    }

    fn is_family(&self, index: usize) -> bool {
        matches!(self.nodes[index].algorithm.kind, "hierRoot" | "hierChild")
    }

    fn exhausted(&self) -> bool {
        self.work > MAX_WORK
    }

    fn evaluate(&mut self) {
        let constraints: usize = self.nodes.iter().map(|node| node.constraints.len()).sum();
        self.work += 100 * self.nodes.len() + constraints * 60;
        for node in &mut self.nodes {
            node.values = [None; super::constraints::VALUE_KINDS];
            node.solve.ceiling = [None; 2];
            node.values[Kind::ConnDist as usize] = node.solve.connector_gap;
        }
        self.nodes[0].values[Kind::W as usize] = Some(self.frame[0]);
        self.nodes[0].values[Kind::H as usize] = Some(self.frame[1]);
        evaluate(&mut self.nodes, self.model);
    }

    fn measure(&mut self) {
        // Containers that stretch to their contents feed those extents back
        // into the constraints, a level at a time.
        for _ in 0..8 {
            self.evaluate();
            self.arrange(0);
            let mut settled = true;
            for index in 0..self.nodes.len() {
                for axis in 0..2 {
                    if !self.is_elastic(index, axis) {
                        continue;
                    }
                    let state = &mut self.nodes[index].solve;
                    let content = state.content[axis].clamp(0.0, 1.0e6);
                    settled &=
                        state.grown[axis].is_some_and(|grown| (grown - content).abs() <= TOLERANCE);
                    state.grown[axis] = Some(content);
                }
            }
            if settled || self.exhausted() {
                break;
            }
        }
    }

    /// Whether a rule lets a container stretch to whatever it holds.
    fn is_elastic(&self, index: usize, axis: usize) -> bool {
        let node = &self.nodes[index];
        node.algorithm.kind == "lin"
            && index != 0
            && !node.children.is_empty()
            && node.rules.iter().any(|rule| {
                rule.is_own()
                    && rule.kind == [Kind::W, Kind::H][axis]
                    && rule.value == Some(f64::INFINITY)
            })
    }

    /// Whether a node sizes itself around an elastic child.
    fn wraps_elastic(&self, index: usize, axis: usize) -> bool {
        index != 0
            && self.nodes[index].algorithm.kind == "lin"
            && self.nodes[index]
                .children
                .iter()
                .any(|child| self.is_elastic(*child, axis))
    }

    /// Whether a node's own box is given, rather than taken from its contents.
    fn is_definite(&self, index: usize, axis: usize) -> bool {
        if index == 0 {
            return true;
        }
        if self.is_elastic(index, axis) || self.wraps_elastic(index, axis) {
            return false;
        }
        // A family is as large as its members, even where a size is stated for
        // every shape that stands for a point.
        let kind = self.nodes[index].algorithm.kind;
        if own_extent(&self.nodes, index, axis).is_some()
            && !(self.is_family(index)
                && self.nodes[index]
                    .parent
                    .is_some_and(|parent| self.is_family(parent)))
        {
            return true;
        }
        match kind {
            // Part of a composite gets the composite's own box.
            "lin"
                if self.nodes[index]
                    .parent
                    .is_some_and(|parent| self.nodes[parent].algorithm.kind == "composite") =>
            {
                true
            }
            // These wrap their contents when nothing sizes them.
            "lin" | "snake" | "hierRoot" | "hierChild" => false,
            _ => true,
        }
    }

    fn overflow(&self, index: usize) -> [f64; 2] {
        let content = self.nodes[index].solve.content;
        [0, 1].map(|axis| {
            if !self.is_definite(index, axis) || content[axis] <= 0.0 {
                return 1.0;
            }
            sized_extent(&self.nodes, index, axis).max(if self.is_nested_row(index) {
                self.nodes[index].solve.size[axis]
            } else {
                0.0
            }) / content[axis]
        })
    }

    /// Resolve sizes, then shrink the contents of every box they overflow.
    fn settle(&mut self) {
        self.measure();
        for index in 0..self.nodes.len() {
            if self.exhausted() {
                return;
            }
            if matches!(
                self.nodes[index].algorithm.kind,
                "lin" | "snake" | "cycle" | "hierRoot" | "hierChild" | "composite"
            ) && !self.nodes[index].children.is_empty()
            {
                self.fit_contents(index);
            }
        }
    }

    fn fits(&self, index: usize) -> bool {
        self.overflow(index)
            .iter()
            .all(|ratio| *ratio >= 1.0 - TOLERANCE)
    }

    fn fit_contents(&mut self, index: usize) {
        if self.nodes[index].algorithm.kind == "composite" {
            self.fit_composite(index);
            return;
        }
        if self.fits(index) {
            return;
        }
        // The node's own rules first, in the order given.
        for rule in self.nodes[index].rules.clone() {
            if rule.is_own() {
                continue;
            }
            let chosen = targets(&self.nodes, self.model, index, &rule);
            if let (Kind::W | Kind::H, Some(factor), None) = (rule.kind, rule.factor, rule.value) {
                // The rule's share takes the place of the constraint's.
                for node in &chosen {
                    self.nodes[*node].solve.factor[usize::from(rule.kind == Kind::H)] =
                        Some(factor.max(0.0));
                }
                self.measure();
                if self.fits(index) {
                    return;
                }
                continue;
            }
            let Some(floor) = rule.value.filter(|value| value.is_finite()) else {
                continue;
            };
            if chosen.is_empty() {
                continue;
            }
            match rule.kind {
                Kind::PrimFontSz => {
                    let start = chosen
                        .iter()
                        .filter_map(|node| self.nodes[*node].values[Kind::PrimFontSz as usize])
                        .fold(0.0_f64, f64::max)
                        .min(400.0);
                    let floor = floor.max(1.0);
                    let caps: Vec<f64> = chosen
                        .iter()
                        .map(|node| self.nodes[*node].solve.font_cap[0])
                        .collect();
                    let growing: Vec<usize> = (0..self.nodes.len())
                        .filter(|node| self.is_showing_text(*node))
                        .collect();
                    let (mut low, mut high) = (floor.floor() as i64, start.floor() as i64);
                    while low < high && !self.exhausted() {
                        let middle = (low + high + 1) / 2;
                        for (node, cap) in chosen.iter().zip(&caps) {
                            self.nodes[*node].solve.font_cap[0] = cap.min(middle as f64);
                        }
                        self.regrow(&growing);
                        self.equalize();
                        self.measure();
                        if self.fits(index) {
                            low = middle;
                        } else {
                            high = middle - 1;
                        }
                    }
                    for (node, cap) in chosen.iter().zip(&caps) {
                        self.nodes[*node].solve.font_cap[0] = cap.min(low as f64);
                    }
                    self.regrow(&growing);
                    self.equalize();
                    self.measure();
                }
                Kind::W | Kind::H => {
                    let axis = usize::from(rule.kind == Kind::H);
                    self.shrink_children(index, axis, &chosen);
                }
                _ => {}
            }
            if self.fits(index) {
                return;
            }
        }
        let untouched: Vec<[[f64; 2]; 2]> = self
            .nodes
            .iter()
            .map(|node| [node.solve.scale, node.solve.shrink])
            .collect();
        for _ in 0..10 {
            if self.fits(index) || self.exhausted() {
                return;
            }
            let before = self.nodes[index].solve.content;
            let ratio = self.needed_scale(index);
            if self.nodes[index].algorithm.kind == "lin" {
                for axis in 0..2 {
                    if ratio[axis] < 1.0 {
                        self.scale_line(index, axis, ratio[axis]);
                    }
                }
            } else {
                let both = ratio[0].min(ratio[1]);
                self.nodes[index].solve.scale[0] *= both;
                self.nodes[index].solve.scale[1] *= both;
            }
            self.measure();
            let after = self.nodes[index].solve.content;
            for axis in 0..2 {
                let stuck = after[axis] > before[axis] * (1.0 - 1.0e-6);
                if ratio[axis] >= 1.0 - TOLERANCE || !stuck || self.fits(index) {
                    continue;
                }
                // The extent that overflows follows from the other one, or
                // from nothing here: then the children themselves give way.
                let other = 1 - axis;
                let untouched = self.nodes[index].solve.scale[other];
                self.nodes[index].solve.scale[other] *= ratio[axis];
                self.measure();
                if self.nodes[index].solve.content[axis] > before[axis] * (1.0 - 1.0e-6) {
                    self.nodes[index].solve.scale[other] = untouched;
                    let children = self.nodes[index].children.clone();
                    self.shrink_children(index, axis, &children);
                }
            }
        }
        if self.fits(index) || self.exhausted() {
            return;
        }
        // Nothing here has a say: a shape further out sizes what is inside.
        let sized = self.sized_from_outside(index);
        if sized.iter().all(Vec::is_empty) {
            return;
        }
        let kept: Vec<[[f64; 2]; 2]> = self
            .nodes
            .iter()
            .map(|node| [node.solve.scale, node.solve.shrink])
            .collect();
        let restore = |solver: &mut Self, factors: &[[[f64; 2]; 2]]| {
            for (node, [scale, shrink]) in solver.nodes.iter_mut().zip(factors) {
                node.solve.scale = *scale;
                node.solve.shrink = *shrink;
            }
            solver.measure();
        };
        restore(self, &untouched);
        for axis in [1, 0] {
            for by in [axis, 1 - axis] {
                if !sized[by].is_empty() {
                    self.shrink_to_fit(index, axis, by, &sized[by]);
                }
            }
        }
        if !self.fits(index) {
            restore(self, &kept);
        }
    }

    /// Shapes inside a node whose size, along each axis, a shape further out
    /// takes from something that is not inside the node.
    fn sized_from_outside(&self, index: usize) -> [Vec<usize>; 2] {
        let mut is_inside = vec![false; self.nodes.len()];
        for node in index + 1..self.nodes.len() {
            // Parents come before their children.
            is_inside[node] = self.nodes[node]
                .parent
                .is_some_and(|parent| parent == index || is_inside[parent]);
        }
        let mut sized = [Vec::new(), Vec::new()];
        let mut owner = self.nodes[index].parent;
        while let Some(outer) = owner {
            for (axis, found) in sized.iter_mut().enumerate() {
                super::constraints::sized_by(
                    &self.nodes,
                    self.model,
                    outer,
                    axis,
                    &is_inside,
                    found,
                );
            }
            owner = self.nodes[outer].parent;
        }
        for found in &mut sized {
            found.sort_unstable();
            found.dedup();
        }
        sized
    }

    /// Scale everything in a line by one factor: the children sized by the
    /// line, and once those give way also the ones (gaps and overlaps, mostly)
    /// that take their size from elsewhere.
    fn scale_line(&mut self, index: usize, axis: usize, ratio: f64) {
        let children = self.nodes[index].children.clone();
        let extents = |solver: &Self| -> Vec<f64> {
            children
                .iter()
                .map(|child| extent(&solver.nodes, *child, axis))
                .collect()
        };
        let before: Vec<f64> = extents(self);
        self.nodes[index].solve.scale[axis] *= ratio;
        self.evaluate();
        let kept: Vec<bool> = extents(self)
            .iter()
            .zip(&before)
            .map(|(now, was)| (now - was).abs() <= 1.0e-6 * was.abs())
            .collect();
        if kept.iter().all(|kept| *kept) {
            return;
        }
        for ((child, kept), was) in children.iter().zip(kept).zip(before) {
            if kept && was != 0.0 {
                self.nodes[*child].solve.shrink[axis] *= ratio;
            }
        }
    }

    /// A composite's child is never larger than the composite, and one whose
    /// height follows its width gives way in both.
    fn fit_composite(&mut self, index: usize) {
        for child in self.nodes[index].children.clone() {
            if self.nodes[child].solve.squeeze < 1.0 - TOLERANCE {
                self.nodes[child].solve.shrink[0] *= self.nodes[child].solve.squeeze;
                self.measure();
            }
            for axis in [1, 0] {
                let limit = sized_extent(&self.nodes, index, axis);
                let current = extent(&self.nodes, child, axis);
                if limit <= 0.0 || current <= limit * (1.0 + TOLERANCE) {
                    continue;
                }
                let ratio = limit / current;
                self.nodes[child].solve.shrink[1 - axis] *= ratio;
                self.measure();
                if extent(&self.nodes, child, axis) > limit * (1.0 + TOLERANCE) {
                    self.nodes[child].solve.shrink[1 - axis] /= ratio;
                    self.nodes[child].solve.shrink[axis] *= ratio;
                    self.measure();
                }
            }
        }
    }

    /// Reduce some children by one factor until the row they are in fits.
    fn shrink_children(&mut self, index: usize, axis: usize, chosen: &[usize]) {
        self.shrink_to_fit(index, axis, axis, chosen);
    }

    /// The same, where the extent along `by` is the one that gives way.
    fn shrink_to_fit(&mut self, index: usize, axis: usize, by: usize, chosen: &[usize]) {
        if !self.is_definite(index, axis) {
            return;
        }
        let before: Vec<f64> = chosen
            .iter()
            .map(|node| self.nodes[*node].solve.shrink[by])
            .collect();
        let excess = |solver: &mut Self, factor: f64| {
            for (node, before) in chosen.iter().zip(&before) {
                solver.nodes[*node].solve.shrink[by] = before * factor;
            }
            solver.measure();
            solver.nodes[index].solve.content[axis] - sized_extent(&solver.nodes, index, axis)
        };
        // An extent is the largest of several lines in the factor, so stepping
        // down along the last slope never passes the point where it fits.
        let (mut last, mut last_excess) = (1.0_f64, excess(self, 1.0));
        if last_excess <= TOLERANCE {
            return;
        }
        let mut factor = 0.99_f64;
        for _ in 0..24 {
            let now = excess(self, factor);
            if now <= TOLERANCE * 0.1 || self.exhausted() {
                return;
            }
            let slope = (last_excess - now) / (last - factor);
            (last, last_excess) = (factor, now);
            factor = if slope > 1.0e-6 {
                (factor - now / slope).max(0.0)
            } else {
                factor / 2.0
            };
            if last - factor < 1.0e-9 {
                return;
            }
        }
    }

    /// The factor that would make the contents fit if they all scaled alike.
    fn needed_scale(&mut self, index: usize) -> [f64; 2] {
        if self.nodes[index].algorithm.kind != "snake" {
            return self.overflow(index).map(|ratio| ratio.min(1.0));
        }
        // Rows re-wrap as their items shrink, so look for the largest scale
        // at which the wrapped grid fits.
        let bounds = [0, 1].map(|axis| {
            if self.is_definite(index, axis) {
                sized_extent(&self.nodes, index, axis)
            } else {
                f64::INFINITY
            }
        });
        let fits = |solver: &Self, scale: f64| {
            let (content, _) = solver.snake(index, bounds, scale, false);
            (0..2).all(|axis| content[axis] <= bounds[axis] * (1.0 + 1.0e-9))
        };
        let mut best = 0.0;
        // The fit is not monotonic across a change of row length, so scan
        // before narrowing down.
        for step in (1..=200).rev() {
            let scale = f64::from(step) / 200.0;
            if fits(self, scale) {
                best = scale;
                break;
            }
        }
        let (mut low, mut high) = (best, (best + 1.0 / 200.0).min(1.0));
        for _ in 0..30 {
            let middle = (low + high) / 2.0;
            if fits(self, middle) {
                low = middle;
            } else {
                high = middle;
            }
        }
        [low.max(1.0e-4); 2]
    }

    // ---- text ----------------------------------------------------------

    fn is_showing_text(&self, index: usize) -> bool {
        self.nodes[index].is_text() && self.texts[index].is_some()
    }

    pub(super) fn fonts(&self, index: usize) -> (f64, f64) {
        let node = &self.nodes[index];
        let primary = node
            .solve
            .fixed_font
            .unwrap_or_else(|| {
                node.values[Kind::PrimFontSz as usize]
                    .unwrap_or(65.0)
                    .min(node.solve.font_cap[0])
            })
            .clamp(1.0, 400.0)
            .floor();
        let secondary = self.texts[index]
            .as_ref()
            .and_then(TextBlock::fixed_secondary_size)
            .or(node.values[Kind::SecFontSz as usize])
            .unwrap_or((primary * 0.78).round())
            .min(node.solve.font_cap[1])
            .clamp(1.0, 400.0)
            .floor();
        (primary, secondary)
    }

    /// Left, top, right and bottom margins in points.
    pub(super) fn margins(&self, index: usize) -> [f64; 4] {
        let (font, _) = self.fonts(index);
        [Kind::LMarg, Kind::TMarg, Kind::RMarg, Kind::BMarg].map(|kind| {
            self.nodes[index].values[kind as usize]
                .unwrap_or(font * 0.56)
                .clamp(0.0, 1.0e6)
        })
    }

    /// The box text has, margins off, in points.
    fn text_room(&self, index: usize) -> [f64; 2] {
        let node = &self.nodes[index];
        let in_pyramid = node
            .parent
            .and_then(|level| self.nodes[level].parent)
            .is_some_and(|parent| self.nodes[parent].algorithm.kind == "pyra");
        let size = if in_pyramid {
            node.solve.size
        } else {
            [0, 1].map(|axis| sized_extent(&self.nodes, index, axis))
        };
        let area = super::emit::text_area(node, size);
        let margins = self.margins(index);
        // Text in a shape that a ring turned stands across it.
        let is_across = super::emit::upright_turns(node.solve.angle_deg) % 2 == 1
            && node
                .algorithm
                .parameter("autoTxRot")
                .is_none_or(|way| way == "upr");
        if is_across {
            return [
                area[3] * super::POINTS_PER_MM - margins[0] - margins[2],
                area[2] * super::POINTS_PER_MM - margins[1] - margins[3],
            ];
        }
        [
            area[2] * super::POINTS_PER_MM - margins[0] - margins[2],
            area[3] * super::POINTS_PER_MM - margins[1] - margins[3],
        ]
    }

    /// Points by which the text is too tall for its shape, or `None` when a
    /// word is wider than it.
    fn text_excess(&self, index: usize, is_growing: bool) -> Option<f64> {
        let Some(text) = &self.texts[index] else {
            return Some(f64::NEG_INFINITY);
        };
        let room = self.text_room(index);
        let (primary, secondary) = self.fonts(index);
        let needed = text.height(room[0], primary, secondary, is_growing)?;
        Some(needed - room[1])
    }

    fn text_fits(&self, group: &[usize]) -> bool {
        group.iter().all(|node| {
            self.text_excess(*node, false)
                .is_some_and(|excess| excess <= 0.01)
        })
    }

    fn fit_fonts(&mut self) -> bool {
        let groups = equal_groups(
            &self.nodes,
            self.model,
            &[Kind::PrimFontSz, Kind::SecFontSz],
        );
        let mut members: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        for index in 0..self.nodes.len() {
            if self.is_showing_text(index) && self.nodes[index].solve.fixed_font.is_none() {
                members[groups[index]].push(index);
            }
        }
        // Text the user sized stands apart: only its shape can give.
        for index in 0..self.nodes.len() {
            if self.is_showing_text(index) && self.nodes[index].solve.fixed_font.is_some() {
                members.push(vec![index]);
            }
        }
        let mut changed = false;
        for group in members.into_iter().filter(|group| !group.is_empty()) {
            if self.exhausted() {
                break;
            }
            // A shape collapsed to nothing has no say in the shared size.
            let group: Vec<usize> = group
                .into_iter()
                .filter(|node| {
                    self.text_room(*node)[0] > 0.0 || self.nodes[*node].solve.size[0] > 0.0
                })
                .collect();
            if !group.is_empty() && !self.text_fits(&group) {
                changed |= self.fit_group(&group);
            }
        }
        changed
    }

    fn fit_group(&mut self, group: &[usize]) -> bool {
        // The shapes' own rules, then those of the containers above them.
        // Each rule is tried on all of the shapes before the next one.
        let mut placed: Vec<(usize, Option<usize>, super::constraints::Rule<'a>)> = Vec::new();
        let mut fonts: Vec<super::constraints::Rule<'a>> = Vec::new();
        for node in group {
            let own = self.nodes[*node].rules.iter().filter(|rule| rule.is_own());
            for (place, rule) in own.enumerate() {
                if matches!(rule.kind, Kind::W | Kind::H) {
                    placed.push((place, Some(*node), *rule));
                } else if !fonts.iter().any(|known| known.same_as(rule)) {
                    fonts.push(*rule);
                    placed.push((place, None, *rule));
                }
            }
        }
        placed.sort_by_key(|(place, _, _)| *place);
        let mut rules: Vec<(Option<usize>, super::constraints::Rule<'a>)> = placed
            .into_iter()
            .map(|(_, owner, rule)| (owner, rule))
            .collect();
        let mut ancestor = self.nodes[group[0]].parent;
        while let Some(index) = ancestor {
            for rule in &self.nodes[index].rules {
                if rule.kind == Kind::PrimFontSz
                    && !rule.is_own()
                    && targets(&self.nodes, self.model, index, rule)
                        .iter()
                        .any(|target| group.contains(target))
                {
                    rules.push((None, *rule));
                }
            }
            ancestor = self.nodes[index].parent;
        }
        let mut changed = false;
        let mut widened = false;
        for (owner, rule) in rules {
            if widened && rule.kind != Kind::W {
                self.equalize_along(0);
                self.evaluate();
                widened = false;
            }
            if self.text_fits(group) {
                break;
            }
            match rule.kind {
                Kind::PrimFontSz | Kind::SecFontSz => {
                    if self.nodes[group[0]].solve.fixed_font.is_some() {
                        continue;
                    }
                    let Some(floor) = rule.value.filter(|value| value.is_finite()) else {
                        continue;
                    };
                    let slot = usize::from(rule.kind == Kind::SecFontSz);
                    let top = group
                        .iter()
                        .map(|node| {
                            let fonts = self.fonts(*node);
                            if slot == 0 { fonts.0 } else { fonts.1 }
                        })
                        .fold(0.0_f64, f64::max);
                    let (mut low, mut high) = (floor.max(1.0) as i64, top as i64);
                    if low >= high {
                        continue;
                    }
                    while low < high {
                        let middle = (low + high + 1) / 2;
                        self.cap_fonts(group, slot, middle as f64);
                        self.regrow(group);
                        if self.text_fits(group) {
                            low = middle;
                        } else {
                            high = middle - 1;
                        }
                    }
                    self.cap_fonts(group, slot, low as f64);
                    self.regrow(group);
                    changed = true;
                }
                Kind::H | Kind::W => {
                    let axis = usize::from(rule.kind == Kind::H);
                    if let Some(owner) = owner {
                        let grew = self.grow(owner, axis, &rule);
                        widened |= grew && axis == 0;
                        changed |= grew;
                        self.evaluate();
                    }
                }
                _ => {}
            }
        }
        changed
    }

    /// Work out again, for the current font sizes, how tall shapes that grow
    /// with their text have to be.
    fn regrow(&mut self, group: &[usize]) {
        let mut growing: Vec<(usize, super::constraints::Rule<'a>)> = Vec::new();
        for node in group {
            // A rule after the font's own only counts once the font gave up.
            if let Some(rule) = self.nodes[*node]
                .rules
                .iter()
                .take_while(|rule| rule.kind != Kind::PrimFontSz)
                .find(|rule| rule.is_own() && rule.kind == Kind::H)
            {
                growing.push((*node, *rule));
                self.nodes[*node].solve.grown[1] = None;
            }
        }
        self.evaluate();
        // The margins of a shape may be a share of its height, and then take
        // part of what it grew by.
        for _ in 0..MAX_GROWTH_PASSES {
            let mut grew = false;
            for (node, rule) in &growing {
                grew |= self.grow(*node, 1, rule);
            }
            if !grew || self.exhausted() {
                break;
            }
            self.evaluate();
        }
    }

    fn cap_fonts(&mut self, group: &[usize], slot: usize, size: f64) {
        for node in group {
            self.nodes[*node].solve.font_cap[slot] = size;
        }
    }

    /// Let a rule widen or heighten a shape until its text fits.
    fn grow(&mut self, node: usize, axis: usize, rule: &super::constraints::Rule<'_>) -> bool {
        let current = extent(&self.nodes, node, axis);
        let excess = match self.text_excess(node, axis == 1) {
            Some(excess) if excess <= 0.01 => return false,
            _ if axis == 0 => return self.widen(node, rule),
            Some(excess) => excess / super::POINTS_PER_MM,
            // A word too wide is no reason to grow taller.
            None => return false,
        };
        let mut limit = self.nodes[node].solve.ceiling[axis].unwrap_or(f64::INFINITY);
        if let Some(factor) = rule.factor {
            limit = limit.min(extent(&self.nodes, node, 1 - axis) * factor);
        }
        if let Some(value) = rule.value.filter(|value| value.is_finite()) {
            limit = limit.min(value);
        }
        // A part of an entry in a list that already fills its frame has nothing
        // to grow into: the entries would push each other off the slide.
        let entry = self.nodes[node].parent.unwrap_or(0);
        if self.nodes[entry].algorithm.kind == "composite"
            && self.nodes[entry].parent.is_some_and(|list| {
                let list = &self.nodes[list];
                list.algorithm.kind == "lin"
                    && matches!(list.algorithm.parameter("linDir"), Some("fromT" | "fromB"))
                    && list.solve.scale[1] < 1.0 - TOLERANCE
            })
        {
            return false;
        }
        let target = (current + excess).min(limit).min(1.0e6);
        if target <= current + TOLERANCE {
            return false;
        }
        self.nodes[node].solve.grown[axis] = Some(target);
        true
    }

    /// Let a rule widen a shape, once, until its text fits, as far as the
    /// rule's own share of what the width is taken from.
    fn widen(&mut self, node: usize, rule: &super::constraints::Rule<'_>) -> bool {
        // A ring has no room to give that its other shapes would not lose.
        let is_in_ring = self.nodes[node]
            .parent
            .is_some_and(|parent| self.nodes[parent].algorithm.kind == "cycle");
        if self.nodes[node].solve.grown[0].is_some() || is_in_ring {
            return false;
        }
        let current = extent(&self.nodes, node, 0);
        let mut limit = self.nodes[node].solve.ceiling[0].unwrap_or(f64::INFINITY);
        if let Some(factor) = rule.factor {
            limit = limit.min(super::constraints::share_of(&self.nodes, node, 0, factor));
        }
        if let Some(value) = rule.value.filter(|value| value.is_finite()) {
            limit = limit.min(value);
        }
        let limit = self.width_in_frame(node, current, limit.min(1.0e4));
        if limit <= current + TOLERANCE {
            return false;
        }
        let (mut low, mut high) = (current, limit);
        let shrink = self.nodes[node].solve.shrink[0].max(1.0e-6);
        for _ in 0..16 {
            let middle = (low + high) / 2.0;
            self.nodes[node].solve.grown[0] = Some(middle / shrink);
            self.evaluate();
            if self
                .text_excess(node, true)
                .is_some_and(|excess| excess <= 0.01)
            {
                high = middle;
            } else {
                low = middle;
            }
            if self.exhausted() {
                break;
            }
        }
        self.nodes[node].solve.grown[0] = Some(high / shrink);
        self.evaluate();
        true
    }

    /// How wide a shape may get, up to `limit`, before a side of it leaves the
    /// frame: no text shows past the edge of a slide.
    fn width_in_frame(&mut self, node: usize, current: f64, limit: f64) -> f64 {
        if limit <= current + TOLERANCE {
            return limit;
        }
        let shrink = self.nodes[node].solve.shrink[0].max(1.0e-6);
        let mut sides = |width: f64| {
            self.nodes[node].solve.grown[0] = Some(width / shrink);
            self.evaluate();
            self.arrange(0);
            let mut left = 0.0;
            let mut inner = Some(node);
            while let Some(index) = inner {
                left += self.nodes[index].solve.at[0];
                inner = self.nodes[index].parent;
            }
            [left, left + self.nodes[node].solve.size[0]]
        };
        let (now, then) = (sides(current), sides(limit));
        self.nodes[node].solve.grown[0] = None;
        self.evaluate();
        // Either side moves in proportion to the width.
        let share = [
            (now[0], now[0] - then[0]),
            (self.frame[0] - now[1], then[1] - now[1]),
        ]
        .into_iter()
        .filter(|(room, moved)| moved > room && *moved > 0.0)
        .map(|(room, moved)| (room / moved).max(0.0))
        .fold(1.0, f64::min);
        current + (limit - current) * share
    }

    /// Shapes tied to one height all take the tallest, and those tied to one
    /// width the widest.
    fn equalize(&mut self) -> bool {
        let heights = self.equalize_along(1);
        self.equalize_along(0) || heights
    }

    fn equalize_along(&mut self, axis: usize) -> bool {
        if self
            .nodes
            .iter()
            .all(|node| node.solve.grown[axis].is_none())
        {
            return false;
        }
        let groups = equal_groups(&self.nodes, self.model, &[[Kind::W, Kind::H][axis]]);
        let mut largest: Vec<f64> = vec![f64::NEG_INFINITY; self.nodes.len()];
        for index in 0..self.nodes.len() {
            if let Some(grown) = self.nodes[index].solve.grown[axis] {
                largest[groups[index]] = largest[groups[index]].max(grown);
            }
        }
        let mut changed = false;
        for index in 0..self.nodes.len() {
            let size = largest[groups[index]];
            if size.is_finite()
                && extent(&self.nodes, index, axis) < size - TOLERANCE
                && self.nodes[index].solve.grown[axis] != Some(size)
            {
                self.nodes[index].solve.grown[axis] = Some(size);
                changed = true;
            }
        }
        changed
    }

    // ---- placement -----------------------------------------------------

    /// Place a node's children relative to it, and return its size.
    fn arrange(&mut self, index: usize) -> [f64; 2] {
        for child in self.nodes[index].children.clone() {
            self.arrange(child);
            self.nodes[child].solve.at = [0.0; 2];
        }
        let mut size = [
            sized_extent(&self.nodes, index, 0),
            sized_extent(&self.nodes, index, 1),
        ];
        self.nodes[index].solve.anchor = [0.0, 0.0, size[0], size[1]];
        self.nodes[index].solve.natural = [0, 1].map(|axis| extent(&self.nodes, index, axis));
        if self.nodes[index].children.is_empty() {
            if self.nodes[index].algorithm.kind == "lin" {
                // A row of nothing.
                size = [0.0; 2];
                self.nodes[index].solve.natural = size;
            }
        } else {
            size = match self.nodes[index].algorithm.kind {
                "lin" => self.arrange_line(index, size),
                "snake" => self.arrange_snake(index, size),
                "cycle" => self.arrange_cycle(index, size),
                "hierChild" => self.arrange_siblings(index, size),
                "hierRoot" => self.arrange_family(index, size),
                "pyra" => self.arrange_pyramid(index, size),
                "conn" | "tx" | "sp" => size,
                _ => self.arrange_composite(index, size),
            };
        }
        self.nodes[index].solve.size = size;
        size
    }

    fn size(&self, index: usize) -> [f64; 2] {
        self.nodes[index].solve.size
    }

    fn is_nested_row(&self, index: usize) -> bool {
        self.nodes[index].algorithm.kind == "lin"
            && self.nodes[index]
                .parent
                .is_some_and(|parent| self.nodes[parent].algorithm.kind == "lin")
    }

    /// Finish a container: record what its contents need, size it if nothing
    /// else does, and move the contents to where the group is aligned.
    fn enclose(
        &mut self,
        index: usize,
        size: [f64; 2],
        content: [f64; 2],
        align: [f64; 2],
    ) -> [f64; 2] {
        self.nodes[index].solve.content = content;
        let mut size = size;
        let mut shift = [0.0; 2];
        for axis in 0..2 {
            if self.wraps_elastic(index, axis) || !self.is_definite(index, axis) {
                size[axis] = content[axis];
                self.nodes[index].solve.natural[axis] = content[axis];
            }
            shift[axis] = (size[axis] - content[axis]) * align[axis];
        }
        for child in self.nodes[index].children.clone() {
            for (at, shift) in self.nodes[child].solve.at.iter_mut().zip(shift) {
                *at += shift;
            }
        }
        let anchor = &mut self.nodes[index].solve.anchor;
        anchor[0] += shift[0];
        anchor[1] += shift[1];
        size
    }

    fn arrange_line(&mut self, index: usize, mut size: [f64; 2]) -> [f64; 2] {
        let algorithm = &self.nodes[index].algorithm;
        let direction = algorithm.parameter("linDir").unwrap_or("fromL");
        let main = usize::from(matches!(direction, "fromT" | "fromB"));
        let cross = 1 - main;
        let share = |name: &str, default: f64| match algorithm.parameter(name) {
            Some("l" | "t") => 0.0,
            Some("r" | "b") => 1.0,
            Some("ctr" | "mid") => 0.5,
            _ => default,
        };
        let align = [share("horzAlign", 0.5), share("vertAlign", 0.5)];
        let across = if main == 0 {
            share("nodeVertAlign", 0.5)
        } else {
            share("nodeHorzAlign", 0.5)
        };
        let mut order = self.nodes[index].children.clone();
        if matches!(direction, "fromR" | "fromB") {
            order.reverse();
        }
        // A spacer nothing sizes across the row has no say in how wide it is.
        let is_spacer = |child: &usize| {
            self.nodes[*child].algorithm.kind == "sp"
                && own_extent(&self.nodes, *child, cross).is_none()
        };
        let breadth = order
            .iter()
            .filter(|child| !is_spacer(child))
            .map(|child| self.size(*child)[cross])
            .fold(0.0_f64, f64::max);
        // An overlap can put the row's ends anywhere, so track both.
        let (mut cursor, mut low, mut high) = (0.0_f64, 0.0_f64, 0.0_f64);
        for child in &order {
            let extent = self.size(*child)[main];
            let slack = (breadth - self.size(*child)[cross]) * across;
            let state = &mut self.nodes[*child].solve;
            state.at[main] = cursor;
            state.at[cross] = slack;
            cursor += extent;
            low = low.min(cursor);
            high = high.max(cursor);
        }
        for child in &order {
            self.nodes[*child].solve.at[main] -= low;
        }
        let mut content = [0.0; 2];
        content[main] = high - low;
        content[cross] = breadth;
        if self.is_nested_row(index) {
            // A row inside a row takes no more room than its members would
            // before the user resized them, and as much as they do now.
            let natural: f64 = order
                .iter()
                .map(|child| self.nodes[*child].solve.natural[main])
                .sum();
            for (axis, needed) in [(main, content[main].max(natural)), (cross, breadth)] {
                if self.is_definite(index, axis)
                    && (needed < size[axis] || (axis == cross || natural <= size[axis] * 1.001))
                {
                    size[axis] = needed;
                    self.nodes[index].solve.natural[axis] = needed;
                }
            }
        }
        self.enclose(index, size, content, align)
    }

    /// Rows of items left to right, or columns top to bottom, for contents
    /// scaled by `scale`. Returns the grid's size and each child's place.
    /// How far the parts of a composite reach past its far side, as a multiple
    /// of its size: a grid leaves them room.
    fn overhang(&self, index: usize, axis: usize) -> f64 {
        let node = &self.nodes[index];
        let own = extent(&self.nodes, index, axis);
        if node.algorithm.kind != "composite" || own <= 0.0 {
            return 1.0;
        }
        let near = [Kind::L, Kind::T][axis] as usize;
        let reach = node
            .children
            .iter()
            .filter_map(|child| {
                Some(self.nodes[*child].values[near]? + extent(&self.nodes, *child, axis))
            })
            .fold(own, f64::max);
        (reach / own).clamp(1.0, 2.0)
    }

    fn snake(
        &self,
        index: usize,
        bounds: [f64; 2],
        scale: f64,
        placing: bool,
    ) -> ([f64; 2], Vec<(usize, [f64; 2])>) {
        let node = &self.nodes[index];
        let algorithm = &node.algorithm;
        let main = usize::from(algorithm.parameter("flowDir") == Some("col"));
        let cross = 1 - main;
        let grow = algorithm.parameter("grDir").unwrap_or("tL");
        let (from_right, from_bottom) = (grow.ends_with('R'), grow.starts_with('b'));
        let reversing = algorithm.parameter("contDir") == Some("revDir");
        let centred = algorithm.parameter("off") == Some("ctr");
        let spacing = if placing {
            node.solve.spacing
        } else {
            node.values[Kind::Sp as usize]
        };

        // An item that is not a node separates its neighbours.
        let mut lines: Vec<Line> = Vec::new();
        let mut current: Vec<(usize, f64)> = Vec::new();
        let (mut cursor, mut line_end, mut breadth) = (0.0_f64, 0.0_f64, 0.0_f64);
        let mut gap = 0.0_f64;
        for child in &node.children {
            let size = self.size(*child).map(|extent| extent * scale);
            let is_item = self.model.points[self.nodes[*child].point].is_node();
            if is_item && !current.is_empty() && cursor + size[main] > bounds[main] * (1.0 + 1.0e-9)
            {
                lines.push((std::mem::take(&mut current), line_end, breadth));
                (cursor, line_end, breadth) = (0.0, 0.0, 0.0);
            }
            if !is_item {
                gap = gap.max(size[main]);
                cursor += size[main];
                continue;
            }
            current.push((*child, cursor));
            cursor += size[main];
            line_end = cursor;
            breadth = breadth.max(size[cross] * self.overhang(*child, cross));
        }
        if !current.is_empty() {
            lines.push((current, line_end, breadth));
        }
        let between = spacing.map_or(gap, |spacing| spacing * scale).max(0.0);
        let widest = lines.iter().map(|line| line.1).fold(0.0_f64, f64::max);
        let total: f64 = lines.iter().map(|line| line.2).sum::<f64>()
            + between * lines.len().saturating_sub(1) as f64;
        let mut content = [0.0; 2];
        content[main] = widest;
        content[cross] = total;

        let mut places = Vec::new();
        let mut across = 0.0;
        for (row, (items, end, breadth)) in lines.iter().enumerate() {
            let inset = if centred { (widest - end) / 2.0 } else { 0.0 };
            for (child, at) in items {
                let size = self.size(*child).map(|extent| extent * scale);
                let mut place = [0.0; 2];
                place[main] = inset + at;
                let room = size[cross] * self.overhang(*child, cross);
                place[cross] = across + (breadth - room) / 2.0;
                if reversing && row % 2 == 1 {
                    place[main] = widest - place[main] - size[main];
                }
                if from_right {
                    place[0] = content[0] - place[0] - size[0];
                }
                if from_bottom {
                    place[1] = content[1] - place[1] - size[1];
                }
                places.push((*child, place));
            }
            across += breadth + between;
        }
        (content, places)
    }

    fn arrange_snake(&mut self, index: usize, size: [f64; 2]) -> [f64; 2] {
        let bounds = [0, 1].map(|axis| {
            if self.is_definite(index, axis) {
                size[axis]
            } else {
                f64::INFINITY
            }
        });
        let (content, places) = self.snake(index, bounds, 1.0, true);
        for (child, place) in places {
            self.nodes[child].solve.at = place;
        }
        self.enclose(index, size, content, [0.5, 0.5])
    }

    fn arrange_composite(&mut self, index: usize, mut size: [f64; 2]) -> [f64; 2] {
        let children = self.nodes[index].children.clone();
        let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        for child in &children {
            for axis in 0..2 {
                let node = &self.nodes[*child];
                let get = |kind: Kind, offset: Kind| {
                    node.values[kind as usize]
                        .map(|value| value + node.values[offset as usize].unwrap_or(0.0))
                };
                let (low, high, centre) = if axis == 0 {
                    (
                        get(Kind::L, Kind::LOff),
                        get(Kind::R, Kind::ROff),
                        get(Kind::CtrX, Kind::CtrXOff),
                    )
                } else {
                    (
                        get(Kind::T, Kind::TOff),
                        get(Kind::B, Kind::BOff),
                        get(Kind::CtrY, Kind::CtrYOff),
                    )
                };
                let actual = node.solve.size[axis];
                let given = extent(&self.nodes, *child, axis);
                let at = match (low, centre, high) {
                    (Some(low), _, _) => low,
                    (_, Some(centre), _) => centre - given / 2.0,
                    (_, _, Some(high)) => high - given,
                    _ => 0.0,
                } + (given - actual) / 2.0;
                self.nodes[*child].solve.at[axis] = at;
                // A row counts by what stands in it.
                let is_row = self.nodes[*child].algorithm.kind == "lin";
                let parts = &self.nodes[*child].children;
                let (from, to) = if is_row {
                    parts.iter().map(|part| &self.nodes[*part].solve).fold(
                        (f64::INFINITY, f64::NEG_INFINITY),
                        |(from, to), part| {
                            (
                                from.min(part.at[axis]),
                                to.max(part.at[axis] + part.size[axis]),
                            )
                        },
                    )
                } else {
                    (0.0, actual)
                };
                bounds[axis][0] = bounds[axis][0].min(at + from);
                bounds[axis][1] = bounds[axis][1].max(at + to);
            }
        }
        let algorithm = &self.nodes[index].algorithm;
        let mut shift = [0.0; 2];
        for (axis, name) in [(0, "horzAlign"), (1, "vertAlign")] {
            let [low, high] = bounds[axis];
            if low > high {
                continue;
            }
            let slack = size[axis] - (high - low);
            shift[axis] = match algorithm.parameter(name) {
                Some("none") => 0.0,
                Some("l" | "t") => -low,
                Some("r" | "b") => slack - low,
                _ => slack / 2.0 - low,
            };
        }
        for child in &children {
            for axis in 0..2 {
                self.nodes[*child].solve.at[axis] += shift[axis];
            }
        }
        // Text that pushed a child out pushes the composite out with it.
        let is_free = self.nodes[index]
            .rules
            .iter()
            .any(|rule| rule.is_own() && rule.kind == Kind::H && rule.value == Some(f64::INFINITY));
        if is_free
            || children
                .iter()
                .any(|child| self.nodes[*child].solve.grown[1].is_some())
        {
            let needed = bounds[1][1] - bounds[1][0];
            if needed > size[1] {
                for child in &children {
                    self.nodes[*child].solve.at[1] += (needed - size[1]) / 2.0;
                }
                size[1] = needed;
            }
        }
        let in_family = self.nodes[index]
            .parent
            .is_some_and(|parent| self.nodes[parent].algorithm.kind == "hierRoot");
        if in_family {
            // A box resized by hand takes the room it needs in the tree.
            for axis in 0..2 {
                let [low, high] = bounds[axis];
                if high - low > size[axis] {
                    for child in &children {
                        self.nodes[*child].solve.at[axis] -= low + shift[axis];
                    }
                    self.nodes[index].solve.anchor[axis + 2] = high - low;
                    size[axis] = high - low;
                }
            }
        }
        for axis in 0..2 {
            let [low, high] = bounds[axis];
            if high - low < size[axis] && high > low && self.is_sized_by_parts(index, axis) {
                for child in &children {
                    self.nodes[*child].solve.at[axis] -= low + shift[axis];
                }
                size[axis] = high - low;
                self.nodes[index].solve.natural[axis] = size[axis];
            }
        }
        self.nodes[index].solve.content = size;
        size
    }

    /// Whether a composite in a row takes no more of it than its parts do:
    /// they all state how large they are, and none by the composite's size.
    fn is_sized_by_parts(&self, index: usize, axis: usize) -> bool {
        let node = &self.nodes[index];
        let is_in_row =
            (node.parent).is_some_and(|parent| self.nodes[parent].algorithm.kind == "lin");
        is_in_row
            && (node.children.iter()).all(|child| own_extent(&self.nodes, *child, axis).is_some())
            && !node
                .constraints
                .iter()
                .any(|constraint| constraint.reads_own(axis))
    }

    fn arrange_cycle(&mut self, index: usize, size: [f64; 2]) -> [f64; 2] {
        let algorithm = &self.nodes[index].algorithm;
        let start = algorithm.number("stAng").unwrap_or(0.0);
        let span = algorithm
            .number("spanAng")
            .unwrap_or(360.0)
            .clamp(-360.0, 360.0);
        let along = algorithm.parameter("rotPath") == Some("alongPath");
        let centred = algorithm.parameter("ctrShpMap") == Some("fNode");
        let mut ring: Vec<usize> = self.nodes[index]
            .children
            .iter()
            .copied()
            .filter(|child| !self.nodes[*child].is_connector())
            .collect();
        let middle = if centred && !ring.is_empty() {
            Some(ring.remove(0))
        } else {
            None
        };
        let value = |kind: Kind| self.nodes[index].values[kind as usize];
        let count = ring.len();
        let step = if count == 0 {
            0.0
        } else if span.abs() >= 360.0 {
            span / count as f64
        } else {
            span / count.saturating_sub(1).max(1) as f64
        };
        // From a shape's centre to its edge, the way of that sine and cosine;
        // shapes that turn with the ring count as upright.
        let reach = |child: usize, sin: f64, cos: f64| -> f64 {
            let [width, height] = self.size(child).map(|extent| extent / 2.0);
            if !along && self.nodes[child].outline() == Some("ellipse") {
                let share = (sin / width).hypot(cos / height);
                return if share.is_finite() && share > 0.0 {
                    1.0 / share
                } else {
                    0.0
                };
            }
            (width / sin.abs().max(1.0e-9)).min(height / cos.abs().max(1.0e-9))
        };
        let angle_of = |order: f64| (start + step * order).to_radians().sin_cos();
        let widest = ring
            .iter()
            .map(|child| self.size(*child)[0])
            .fold(0.0_f64, f64::max);
        let mut radius: f64 = 0.0;
        let half_turn = (step.abs().to_radians() / 2.0).sin();
        // Where the ring is not closed, its last shape has none after it.
        let pairs = if span.abs() >= 360.0 {
            count
        } else {
            count.saturating_sub(1)
        };
        if count > 1
            && half_turn > 1.0e-6
            && let Some(gap) = value(Kind::SibSp)
        {
            // Shapes keep their distance along the line between centres.
            let needed = (0..pairs)
                .map(|order| {
                    // That line is square to the way out halfway along it.
                    let (sin, cos) = angle_of(order as f64 + 0.5);
                    reach(ring[order], cos, sin) + reach(ring[(order + 1) % count], cos, sin)
                })
                .fold(0.0_f64, f64::max);
            let from = |gap: f64| (needed + gap) / 2.0 / half_turn;
            // An overlap that would take turned shapes to the middle is not
            // made at all.
            radius = if along && from(gap) < widest / 2.0 {
                from(gap.max(0.0))
            } else {
                from(gap)
            };
        }
        if let Some(diameter) = value(Kind::Diam)
            && (value(Kind::SibSp).is_none() || span.abs() < 360.0)
        {
            radius = radius.max(diameter / 2.0);
        }
        if let (Some(middle), Some(gap)) = (middle, value(Kind::Sp)) {
            let needed = ring
                .iter()
                .enumerate()
                .map(|(order, child)| {
                    let (sin, cos) = angle_of(order as f64);
                    reach(middle, sin, cos) + reach(*child, sin, cos)
                })
                .fold(0.0_f64, f64::max);
            radius = radius.max(needed + gap);
        }
        let diameter = (radius > 0.0).then_some(2.0 * radius);
        self.nodes[index].solve.ring = diameter;
        let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        let mut place = |solver: &mut Self, child: usize, centre: [f64; 2], angle: f64| {
            let size = solver.size(child);
            let (sin, cos) = angle.to_radians().sin_cos();
            let turned = if along {
                size
            } else {
                [
                    size[0] * cos.abs() + size[1] * sin.abs(),
                    size[0] * sin.abs() + size[1] * cos.abs(),
                ]
            };
            let state = &mut solver.nodes[child].solve;
            state.angle_deg = angle;
            for axis in 0..2 {
                state.at[axis] = centre[axis] - size[axis] / 2.0;
                bounds[axis][0] = bounds[axis][0].min(centre[axis] - turned[axis] / 2.0);
                bounds[axis][1] = bounds[axis][1].max(centre[axis] + turned[axis] / 2.0);
            }
        };
        if let Some(middle) = middle {
            place(self, middle, [0.0, 0.0], 0.0);
        }
        for (order, child) in ring.iter().enumerate() {
            let custom = self.nodes[*child].custom;
            let angle = start + step * (order as f64 + custom.radius_shift);
            let (sin, cos) = angle.to_radians().sin_cos();
            let radius = if count > 1 || middle.is_some() {
                radius * custom.radius_scale
            } else {
                0.0
            };
            let turn = if along { angle.rem_euclid(360.0) } else { 0.0 };
            place(self, *child, [radius * sin, -radius * cos], turn);
        }
        if !(bounds[0][0].is_finite() && bounds[1][0].is_finite()) {
            return size;
        }
        for child in self.nodes[index].children.clone() {
            if !self.nodes[child].is_connector() {
                for (axis, [low, _]) in bounds.iter().enumerate() {
                    self.nodes[child].solve.at[axis] -= low;
                }
            }
        }
        let content = bounds.map(|[low, high]| high - low);
        self.enclose(index, size, content, [0.5, 0.5])
    }

    /// The children of one parent in a hierarchy, side by side.
    fn arrange_siblings(&mut self, index: usize, size: [f64; 2]) -> [f64; 2] {
        let node = &self.nodes[index];
        let direction = node.algorithm.parameter("linDir").unwrap_or("fromL");
        let second = node.algorithm.parameter("secLinDir");
        let main = usize::from(matches!(direction, "fromT" | "fromB"));
        let cross = 1 - main;
        let far = matches!(node.algorithm.parameter("chAlign"), Some("r" | "b"));
        let gap = node.values[Kind::SibSp as usize].unwrap_or(0.0);
        let row_gap = node.values[Kind::SecSibSp as usize].unwrap_or(gap);
        let mut members: Vec<usize> = node
            .children
            .iter()
            .copied()
            .filter(|child| !self.nodes[*child].is_connector())
            .collect();
        let mut content = [0.0_f64; 2];
        if second.is_some() {
            // Hanging in pairs either side of the stem.
            let half = |solver: &Self, column: usize| {
                members
                    .iter()
                    .skip(column)
                    .step_by(2)
                    .map(|child| solver.size(*child)[main])
                    .fold(0.0_f64, f64::max)
            };
            let first = half(self, 0);
            let widths = [first, half(self, 1)];
            let mut top = 0.0;
            for pair in members.chunks(2) {
                let mut depth = 0.0_f64;
                for (column, child) in pair.iter().enumerate() {
                    let extent = self.size(*child);
                    let near = if column == 0 {
                        first - extent[main]
                    } else {
                        first + gap
                    };
                    let state = &mut self.nodes[*child].solve;
                    state.at[main] = near;
                    state.at[cross] = top;
                    depth = depth.max(extent[cross]);
                }
                top += depth + row_gap;
            }
            content[main] = first
                + if members.len() > 1 {
                    gap + widths[1]
                } else {
                    0.0
                };
            content[cross] = (top - row_gap).max(0.0);
            self.nodes[index].solve.anchor = if main == 0 {
                [first + gap / 2.0, 0.0, 0.0, content[1]]
            } else {
                [0.0, first + gap / 2.0, content[0], 0.0]
            };
            return self.enclose(index, size, content, [0.5, 0.0]);
        }
        if matches!(direction, "fromR" | "fromB") {
            members.reverse();
        }
        let breadth = members
            .iter()
            .map(|child| self.size(*child)[cross])
            .fold(0.0_f64, f64::max);
        // Subtrees nest into each other's gaps: each goes as close as the
        // boxes already placed beside its own allow.
        let mut placed: Vec<[f64; 4]> = Vec::new();
        let mut anchor = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for child in &members {
            let extent = self.size(*child);
            let root = self.nodes[*child].solve.anchor;
            let across = if far { breadth - extent[cross] } else { 0.0 };
            let boxes = self.family_boxes(*child);
            self.work += placed.len() * boxes.len();
            let mut at = 0.0_f64;
            if !placed.is_empty() && self.exhausted() {
                at = content[main] + gap;
            } else {
                for own in &boxes {
                    let (low, high) = (own[cross] + across, own[cross] + across + own[cross + 2]);
                    for other in &placed {
                        if low < other[cross] + other[cross + 2] - TOLERANCE
                            && other[cross] < high - TOLERANCE
                        {
                            at = at.max(other[main] + other[main + 2] + gap - own[main]);
                        }
                    }
                }
            }
            for own in boxes {
                let mut own = own;
                own[main] += at;
                own[cross] += across;
                placed.push(own);
            }
            let state = &mut self.nodes[*child].solve;
            state.at[main] = at;
            state.at[cross] = across;
            for axis in 0..2 {
                anchor[axis] = anchor[axis].min(state.at[axis] + root[axis]);
                anchor[axis + 2] =
                    anchor[axis + 2].max(state.at[axis] + root[axis] + root[axis + 2]);
            }
            content[main] = content[main].max(at + extent[main]);
        }
        if members.is_empty() {
            anchor = [0.0; 4];
        }
        content[cross] = breadth;
        self.nodes[index].solve.anchor = [
            anchor[0],
            anchor[1],
            anchor[2] - anchor[0],
            anchor[3] - anchor[1],
        ];
        let align = ["horzAlign", "vertAlign"].map(|name| {
            match self.nodes[index].algorithm.parameter(name) {
                Some("l" | "t") => 0.0,
                Some("r" | "b") => 1.0,
                _ => 0.5,
            }
        });
        self.enclose(index, size, content, align)
    }

    /// The boxes of a subtree's members, relative to the subtree.
    fn family_boxes(&self, index: usize) -> Vec<[f64; 4]> {
        let mut out = Vec::new();
        let mut stack = vec![(index, [0.0, 0.0])];
        while let Some((index, origin)) = stack.pop() {
            let node = &self.nodes[index];
            if matches!(node.algorithm.kind, "hierRoot" | "hierChild") {
                for child in &node.children {
                    let at = self.nodes[*child].solve.at;
                    stack.push((*child, [origin[0] + at[0], origin[1] + at[1]]));
                }
            } else if !node.is_connector() {
                let size = node.solve.size;
                out.push([origin[0], origin[1], size[0], size[1]]);
            }
        }
        out
    }

    /// A parent with its assistants and children.
    fn arrange_family(&mut self, index: usize, size: [f64; 2]) -> [f64; 2] {
        let node = &self.nodes[index];
        let align = node.algorithm.parameter("hierAlign").unwrap_or("tCtrCh");
        let gap = node.values[Kind::Sp as usize].unwrap_or(0.0);
        let hang = node.values[Kind::AlignOff as usize].unwrap_or(0.0);
        let mut root = None;
        let mut blocks: Vec<usize> = Vec::new();
        for child in &node.children {
            match self.nodes[*child].algorithm.kind {
                "conn" => {}
                "hierChild" => {
                    if !self.nodes[*child].children.is_empty() {
                        blocks.push(*child);
                    }
                }
                _ if root.is_none() => root = Some(*child),
                _ => {}
            }
        }
        let Some(root) = root else {
            return self.arrange_line(index, size);
        };
        // Assistants stand between their manager and the ordinary reports.
        blocks.sort_by_key(|block| {
            self.nodes[*block].children.iter().all(|child| {
                self.model.points[self.nodes[*child].point].kind != PointKind::Assistant
                    && !self.nodes[*child].is_connector()
            })
        });
        blocks.sort_by_key(|block| !self.has_assistants(*block));

        // Work along the growth axis: down for t*, right for l* and so on.
        let first = align.chars().next().unwrap_or('t');
        let main = usize::from(matches!(first, 't' | 'b'));
        let cross = 1 - main;
        let backwards = matches!(first, 'b' | 'r');
        let second = align.get(1..).unwrap_or("CtrCh");
        let root_size = self.size(root);
        let mut boxes: Vec<(usize, [f64; 2])> = vec![(root, [0.0, 0.0])];
        let mut depth = root_size[main];
        for block in &blocks {
            let extent = self.size(*block);
            let anchor = self.nodes[*block].solve.anchor;
            let mut place = [0.0; 2];
            depth += gap;
            place[main] = depth;
            depth += extent[main];
            let middle = root_size[cross] / 2.0 - (anchor[cross] + anchor[cross + 2] / 2.0);
            // Assistants hang either side of the stem wherever the reports go.
            let is_straddling = self.nodes[*block]
                .algorithm
                .parameter("secLinDir")
                .is_some();
            place[cross] = match second {
                _ if is_straddling => middle,
                "L" | "T" => root_size[cross] * hang,
                "R" | "B" => root_size[cross] * (1.0 - hang) - extent[cross],
                "CtrDes" => (root_size[cross] - extent[cross]) / 2.0,
                _ => middle,
            };
            boxes.push((*block, place));
        }
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for (child, place) in &boxes {
            low = low.min(place[cross]);
            high = high.max(place[cross] + self.size(*child)[cross]);
        }
        let mut content = [0.0; 2];
        content[main] = depth;
        content[cross] = high - low;
        for (child, place) in &boxes {
            let extent = self.size(*child)[main];
            let state = &mut self.nodes[*child].solve;
            state.at[cross] = place[cross] - low;
            state.at[main] = if backwards {
                depth - place[main] - extent
            } else {
                place[main]
            };
        }
        let at = self.nodes[root].solve.at;
        self.nodes[index].solve.anchor = [at[0], at[1], root_size[0], root_size[1]];
        self.enclose(index, size, content, [0.5, 0.5])
    }

    fn has_assistants(&self, block: usize) -> bool {
        self.nodes[block].children.iter().any(|child| {
            !self.nodes[*child].is_connector()
                && self.model.points[self.nodes[*child].point].kind == PointKind::Assistant
        })
    }

    /// Slices of a triangle, the first at the top, with the text that goes
    /// with each beside it.
    fn arrange_pyramid(&mut self, index: usize, size: [f64; 2]) -> [f64; 2] {
        let node = &self.nodes[index];
        let children: Vec<usize> = node.children.clone();
        let upward = node.algorithm.parameter("linDir") == Some("fromB");
        let named = |name: &str| node.algorithm.parameter(name).unwrap_or("");
        let (level, beside, beside_text) = (
            named("pyraLvlNode"),
            named("pyraAcctBkgdNode"),
            named("pyraAcctTxNode"),
        );
        let is_before = named("pyraAcctPos") == "bef";
        let total: f64 = children
            .iter()
            .map(|child| self.nodes[*child].custom.scale[1].max(0.01))
            .sum();
        if children.is_empty() || total <= 0.0 {
            return size;
        }
        let kept = node.values[Kind::PyraAcctRatio as usize]
            .unwrap_or(0.0)
            .clamp(0.0, 1.0)
            * size[0];
        let whole = size[0] - kept;
        let triangle = if is_before { kept } else { 0.0 };
        let mut from_top = 0.0;
        for child in children {
            let share = self.nodes[child].custom.scale[1].max(0.01) / total;
            let height = size[1] * share;
            let edges =
                [from_top, from_top + share].map(|down| if upward { down } else { 1.0 - down });
            let (wide, narrow) = (
                edges[0].max(edges[1]) * whole,
                edges[0].min(edges[1]) * whole,
            );
            let state = &mut self.nodes[child].solve;
            state.size = [wide, height];
            state.at = [triangle + (whole - wide) / 2.0, size[1] * from_top];
            from_top += share;
            // The level's sides lie on the triangle's.
            let lean = (wide - narrow) / 2.0;
            let parts = self.nodes[child].children.clone();
            let width_of = |solver: &Self, part: usize| extent(&solver.nodes, part, 0);
            let base = parts
                .iter()
                .find(|part| self.nodes[**part].name == level)
                .map(|part| width_of(self, *part))
                .filter(|width| *width > 0.0);
            for part in parts {
                let name = self.nodes[part].name;
                let is_ground = !beside.is_empty() && name == beside;
                let is_note = !beside_text.is_empty() && name == beside_text;
                // What stands beside a level starts under its slope, its text
                // where the level is widest.
                let (left, width, sides) = if is_ground || is_note {
                    let start = if is_ground { lean } else { 0.0 };
                    let width = (kept + (whole - wide) / 2.0 + start).max(0.0);
                    let left = if is_before {
                        start - width
                    } else {
                        wide - start
                    };
                    let slope = if is_before == upward {
                        [lean, 0.0]
                    } else {
                        [0.0, lean]
                    };
                    (left, width, slope)
                } else {
                    let share = match base {
                        Some(base) if name != level => {
                            (width_of(self, part) / base).clamp(0.0, 1.0)
                        }
                        _ => 1.0,
                    };
                    (wide * (1.0 - share) / 2.0, wide * share, [lean; 2])
                };
                let is_turned = (name == level && !upward) || (is_ground && upward);
                let state = &mut self.nodes[part].solve;
                state.size = [width, height];
                state.at = [left, 0.0];
                state.slant = Some(sides);
                state.angle_deg = if is_turned { 180.0 } else { 0.0 };
            }
        }
        self.nodes[index].solve.content = size;
        size
    }

    /// Turn positions within parents into positions in the frame, adding the
    /// user's own moves.
    fn place(&mut self, index: usize, origin: [f64; 2]) {
        for axis in 0..2 {
            let node = &mut self.nodes[index];
            let size = node.solve.size[axis];
            let moved = node.custom.offset[axis] * size / node.custom.scale[axis].max(1.0e-6);
            let mut at = origin[axis] + node.solve.at[axis];
            if moved != 0.0 {
                // A shape can be dragged to the frame's edge but not past it.
                at = (at + moved).min(self.frame[axis] - size).max(0.0);
            }
            node.solve.at[axis] = at;
        }
        let at = self.nodes[index].solve.at;
        for child in self.nodes[index].children.clone() {
            self.place(child, at);
        }
    }
}
