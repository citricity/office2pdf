//! Constraints: the numeric relations a layout definition states between its
//! shapes' sizes, positions, margins and font sizes.
//!
//! Lengths are millimetres and font sizes and margins are points, and the
//! definitions mix them freely: `h refType="primFontSz" fact="0.8"` makes a
//! shape 0.8 mm high per point of its text.

use std::collections::HashMap;

use super::dom::Element;
use super::model::{DataModel, PointKind};
use super::tree::Node;

macro_rules! value_kinds {
    ($($name:ident = $text:literal),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(super) enum Kind { $($name),* }
        const KIND_NAMES: &[(&str, Kind)] = &[$(($text, Kind::$name)),*];
        pub(super) const VALUE_KINDS: usize = KIND_NAMES.len();
    };
}

value_kinds! {
    W = "w", H = "h", L = "l", T = "t", R = "r", B = "b", CtrX = "ctrX", CtrY = "ctrY",
    WOff = "wOff", HOff = "hOff", LOff = "lOff", TOff = "tOff", ROff = "rOff", BOff = "bOff",
    CtrXOff = "ctrXOff", CtrYOff = "ctrYOff",
    LMarg = "lMarg", TMarg = "tMarg", RMarg = "rMarg", BMarg = "bMarg",
    BegMarg = "begMarg", EndMarg = "endMarg",
    PrimFontSz = "primFontSz", SecFontSz = "secFontSz",
    Sp = "sp", SibSp = "sibSp", SecSibSp = "secSibSp", AlignOff = "alignOff",
    BendDist = "bendDist", BegPad = "begPad", EndPad = "endPad", ConnDist = "connDist",
    Diam = "diam", HArH = "hArH", WArH = "wArH", StemThick = "stemThick",
    PyraAcctRatio = "pyraAcctRatio",
    UserA = "userA", UserB = "userB", UserC = "userC", UserD = "userD", UserE = "userE",
    UserF = "userF", UserG = "userG", UserH = "userH", UserI = "userI", UserJ = "userJ",
    UserK = "userK", UserL = "userL", UserM = "userM", UserN = "userN", UserO = "userO",
    UserP = "userP", UserQ = "userQ", UserR = "userR", UserS = "userS", UserT = "userT",
    UserU = "userU", UserV = "userV", UserW = "userW", UserX = "userX", UserY = "userY",
    UserZ = "userZ",
}

/// The largest length or factor worth following; keeps every product finite.
const LIMIT: f64 = 1.0e9;

impl Constraint<'_> {
    /// Whether the value comes from the extent of the node that states it.
    pub(super) fn reads_own(&self, axis: usize) -> bool {
        self.reference_to.scope == Scope::Itself
            && self.reference.is_some_and(|kind| kind.axis() == Some(axis))
    }
}

impl Kind {
    fn parse(name: &str) -> Option<Self> {
        KIND_NAMES
            .iter()
            .find(|(text, _)| *text == name)
            .map(|(_, kind)| *kind)
    }

    fn is_margin(self) -> bool {
        matches!(self, Self::LMarg | Self::TMarg | Self::RMarg | Self::BMarg)
    }

    fn is_font(self) -> bool {
        matches!(self, Self::PrimFontSz | Self::SecFontSz)
    }

    /// Kinds whose bare constraint only declares them, leaving any value an
    /// outer shape has set.
    fn is_declared_by_name(self) -> bool {
        matches!(self, Self::W | Self::H | Self::ConnDist | Self::Diam)
            || self.is_font()
            || self as usize >= Self::UserA as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Itself,
    Children,
    Descendants,
}

#[derive(Debug, Clone, Copy)]
struct Selector<'a> {
    scope: Scope,
    name: Option<&'a str>,
    point: Option<&'a str>,
}

impl<'a> Selector<'a> {
    fn parse(element: &'a Element, scope: &str, name: &str, point: &str) -> Self {
        Self {
            scope: match element.attr(scope) {
                Some("ch") => Scope::Children,
                Some("des") => Scope::Descendants,
                _ => Scope::Itself,
            },
            name: element.attr(name).filter(|name| !name.is_empty()),
            point: element.attr(point).filter(|kind| *kind != "all"),
        }
    }

    pub(super) fn matches(&self, node: &Node<'_>, model: &DataModel<'_>) -> bool {
        if self.name.is_some_and(|name| name != node.name) {
            return false;
        }
        // A part that names its text itself stands for the point it shows.
        let shown = node.text.first().copied().unwrap_or(node.point);
        let kind = model.points[shown].kind;
        match self.point {
            None => true,
            Some("node") => matches!(kind, PointKind::Node | PointKind::Assistant),
            Some("sibTrans") => kind == PointKind::SiblingTransition,
            Some("parTrans") => kind == PointKind::ParentTransition,
            Some("asst") => kind == PointKind::Assistant,
            Some("doc") => kind == PointKind::Doc,
            Some(_) => kind == PointKind::Node,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Relation {
    Set,
    Equal,
    AtLeast,
    AtMost,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Constraint<'a> {
    kind: Kind,
    target: Selector<'a>,
    reference: Option<Kind>,
    reference_to: Selector<'a>,
    relation: Relation,
    factor: f64,
    value: Option<f64>,
}

fn number(element: &Element, name: &str) -> Option<f64> {
    let raw = element.attr(name)?;
    if raw.eq_ignore_ascii_case("inf") {
        return Some(f64::INFINITY);
    }
    raw.parse::<f64>().ok().filter(|value| !value.is_nan())
}

impl<'a> Constraint<'a> {
    pub(super) fn parse(element: &'a Element) -> Option<Self> {
        Some(Self {
            kind: Kind::parse(element.attr("type")?)?,
            target: Selector::parse(element, "for", "forName", "ptType"),
            reference: element.attr("refType").and_then(Kind::parse),
            reference_to: Selector::parse(element, "refFor", "refForName", "refPtType"),
            relation: match element.attr("op") {
                Some("equ") => Relation::Equal,
                Some("gte") => Relation::AtLeast,
                Some("lte") => Relation::AtMost,
                _ => Relation::Set,
            },
            factor: number(element, "fact")
                .filter(|value| value.is_finite())
                .unwrap_or(1.0)
                .clamp(-LIMIT, LIMIT),
            value: number(element, "val"),
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Rule<'a> {
    pub(super) kind: Kind,
    target: Selector<'a>,
    /// The value the rule may move to; infinite for "as large as needed".
    pub(super) value: Option<f64>,
    pub(super) factor: Option<f64>,
}

impl<'a> Rule<'a> {
    pub(super) fn parse(element: &'a Element) -> Option<Self> {
        Some(Self {
            kind: Kind::parse(element.attr("type")?)?,
            target: Selector::parse(element, "for", "forName", "ptType"),
            value: number(element, "val"),
            factor: number(element, "fact").filter(|value| value.is_finite()),
        })
    }

    /// Whether two shapes state the same rule for the size they share.
    pub(super) fn same_as(&self, other: &Self) -> bool {
        self.kind == other.kind && self.value == other.value && self.factor == other.factor
    }

    pub(super) fn is_own(&self) -> bool {
        self.target.scope == Scope::Itself
    }
}

pub(super) fn targets(
    nodes: &[Node<'_>],
    model: &DataModel<'_>,
    owner: usize,
    rule: &Rule<'_>,
) -> Vec<usize> {
    let mut out = Vec::new();
    select(nodes, model, owner, &rule.target, &mut out);
    out
}

fn select(
    nodes: &[Node<'_>],
    model: &DataModel<'_>,
    owner: usize,
    selector: &Selector<'_>,
    out: &mut Vec<usize>,
) {
    if selector.scope == Scope::Itself {
        if selector.matches(&nodes[owner], model) {
            out.push(owner);
        }
        return;
    }
    for child in &nodes[owner].children {
        if selector.matches(&nodes[*child], model) {
            out.push(*child);
        }
        if selector.scope == Scope::Descendants {
            select(nodes, model, *child, selector, out);
        }
    }
}

/// Shapes inside a node that `owner`, further out, sizes along an axis from
/// anything but another shape inside it.
pub(super) fn sized_by(
    nodes: &[Node<'_>],
    model: &DataModel<'_>,
    owner: usize,
    axis: usize,
    is_inside: &[bool],
    found: &mut Vec<usize>,
) {
    for constraint in &nodes[owner].constraints {
        if constraint.kind.axis() != Some(axis)
            || constraint.target.scope == Scope::Itself
            || matches!(constraint.relation, Relation::AtLeast | Relation::AtMost)
        {
            continue;
        }
        if constraint.reference.is_some() {
            let mut sources = Vec::new();
            select(nodes, model, owner, &constraint.reference_to, &mut sources);
            if sources.iter().any(|source| is_inside[*source]) {
                continue;
            }
        }
        let mut targets = Vec::new();
        select(nodes, model, owner, &constraint.target, &mut targets);
        found.extend(targets.into_iter().filter(|target| is_inside[*target]));
    }
}

/// A shape's extent along an axis before the user's own scaling, falling back
/// from an explicit value to its edges, its aspect ratio, and its container.
pub(super) fn extent(nodes: &[Node<'_>], node: usize, axis: usize) -> f64 {
    let full = |axis: usize| {
        own_extent(nodes, node, axis).unwrap_or_else(|| {
            nodes[node]
                .parent
                .map_or(0.0, |parent| sized_extent(nodes, parent, axis))
        })
    };
    let size = full(axis);
    // A composite with an aspect ratio is the largest such box that fits.
    match nodes[node]
        .algorithm
        .number("ar")
        .filter(|ratio| *ratio > 0.0 && nodes[node].algorithm.kind == "composite")
    {
        Some(ratio) if axis == 0 => size.min(full(1) * ratio),
        Some(ratio) => size.min(full(0) / ratio),
        None => size,
    }
}

/// What a shape's extent would be with another share of what its own
/// constraint takes it from, or of its other extent where it states none.
pub(super) fn share_of(nodes: &[Node<'_>], index: usize, axis: usize, factor: f64) -> f64 {
    let own = nodes[index].constraints.iter().rev().find(|constraint| {
        constraint.kind.axis() == Some(axis)
            && constraint.target.scope == Scope::Itself
            && constraint.reference_to.scope == Scope::Itself
            && !matches!(constraint.relation, Relation::AtLeast | Relation::AtMost)
    });
    own.and_then(|constraint| read(nodes, index, constraint.reference?, true))
        .unwrap_or_else(|| extent(nodes, index, 1 - axis))
        * factor
}

/// [`extent`] as the shape's own contents see it: scaled by the user.
pub(super) fn sized_extent(nodes: &[Node<'_>], node: usize, axis: usize) -> f64 {
    extent(nodes, node, axis) * nodes[node].custom.scale[axis]
}

pub(super) fn own_extent(nodes: &[Node<'_>], index: usize, axis: usize) -> Option<f64> {
    let node = &nodes[index];
    let get = |kind: Kind| node.values[kind as usize];
    let sum = |kind: Kind, offset: Kind| get(kind).map(|value| value + get(offset).unwrap_or(0.0));
    let (size, size_offset, low, low_offset, high, high_offset) = if axis == 0 {
        (
            Kind::W,
            Kind::WOff,
            Kind::L,
            Kind::LOff,
            Kind::R,
            Kind::ROff,
        )
    } else {
        (
            Kind::H,
            Kind::HOff,
            Kind::T,
            Kind::TOff,
            Kind::B,
            Kind::BOff,
        )
    };
    // A width that grew for the text gives way like any other.
    let grown = node.solve.grown[axis].map(|grown| {
        if axis == 0 {
            grown * node.solve.shrink[0]
        } else {
            grown
        }
    });
    sum(size, size_offset)
        .map(|value| value.max(grown.unwrap_or(f64::NEG_INFINITY)))
        .or_else(|| match (sum(low, low_offset), sum(high, high_offset)) {
            (Some(low), Some(high)) => Some((high - low).max(0.0)),
            _ => grown,
        })
}

impl Kind {
    fn axis(self) -> Option<usize> {
        match self {
            Self::W => Some(0),
            Self::H => Some(1),
            _ => None,
        }
    }
}

fn read(nodes: &[Node<'_>], index: usize, kind: Kind, own: bool) -> Option<f64> {
    if let Some(axis) = kind.axis() {
        // What another shape's own bounds left of its size the last time
        // round, not what its container is just stating again.
        if !own && let Some(settled) = nodes[index].solve.settled[axis] {
            return Some(settled);
        }
        return Some(if own {
            sized_extent(nodes, index, axis)
        } else {
            extent(nodes, index, axis)
        });
    }
    let get = |kind: Kind| nodes[index].values[kind as usize];
    // What is measured by a ring goes by the one its shapes came to stand on.
    if kind == Kind::Diam
        && let Some(ring) = nodes[index].solve.ring
    {
        return Some(ring);
    }
    if let Some(value) = get(kind) {
        return Some(value);
    }
    // Edges a sibling refers to but only the size and one other edge define.
    let edge = |axis: usize, low: Kind, centre: Kind, high: Kind, at: f64| -> Option<f64> {
        let size = extent(nodes, index, axis);
        get(low)
            .map(|low| low + size * at)
            .or_else(|| get(centre).map(|centre| centre + size * (at - 0.5)))
            .or_else(|| get(high).map(|high| high + size * (at - 1.0)))
            .or(Some(size * at))
    };
    match kind {
        Kind::L => edge(0, Kind::L, Kind::CtrX, Kind::R, 0.0),
        Kind::CtrX => edge(0, Kind::L, Kind::CtrX, Kind::R, 0.5),
        Kind::R => edge(0, Kind::L, Kind::CtrX, Kind::R, 1.0),
        Kind::T => edge(1, Kind::T, Kind::CtrY, Kind::B, 0.0),
        Kind::CtrY => edge(1, Kind::T, Kind::CtrY, Kind::B, 0.5),
        Kind::B => edge(1, Kind::T, Kind::CtrY, Kind::B, 1.0),
        _ => None,
    }
}

/// Resolve every constraint, outer shapes first so an inner one can refine
/// what it is given. References may point forwards, so passes repeat until
/// nothing moves.
pub(super) fn evaluate<'a>(nodes: &mut [Node<'a>], model: &DataModel<'_>) {
    // Sizes stated for shapes this diagram has none of: others are still
    // measured against them.
    let mut absent: Absent<'_> = HashMap::new();
    for node in nodes.iter_mut() {
        node.solve.squeeze = 1.0;
        node.solve.is_square = false;
        node.solve.is_given = [false; 2];
        node.solve.settled = [None; 2];
        node.solve.is_bound = [false; 2];
    }
    for pass in 0..12 {
        let before: Vec<[Option<f64>; VALUE_KINDS]> =
            nodes.iter().map(|node| node.values).collect();
        for owner in 0..nodes.len() {
            for index in 0..nodes[owner].constraints.len() {
                let constraint = nodes[owner].constraints[index];
                apply(nodes, model, owner, &constraint, pass > 0, &mut absent);
            }
        }
        let settled = nodes.iter().zip(&before).all(|(node, before)| {
            node.values
                .iter()
                .zip(before)
                .all(|(now, then)| match (now, then) {
                    (Some(now), Some(then)) => (now - then).abs() <= 1.0e-6 * now.abs().max(1.0),
                    (None, None) => true,
                    _ => false,
                })
        });
        for index in 0..nodes.len() {
            nodes[index].solve.settled = [0, 1].map(|axis| {
                own_extent(nodes, index, axis).filter(|_| nodes[index].solve.is_bound[axis])
            });
        }
        if settled {
            break;
        }
    }
}

type Absent<'a> = HashMap<(&'a str, usize), f64>;

fn apply<'a>(
    nodes: &mut [Node<'a>],
    model: &DataModel<'_>,
    owner: usize,
    constraint: &Constraint<'a>,
    settled: bool,
    absent: &mut Absent<'a>,
) {
    let mut targets: Vec<usize> = Vec::new();
    select(nodes, model, owner, &constraint.target, &mut targets);
    let missing = if targets.is_empty() {
        let Some(name) = constraint.target.name else {
            return;
        };
        Some(name)
    } else {
        None
    };
    let kind = constraint.kind;
    let to_itself = constraint.target.scope == Scope::Itself;
    let bound = matches!(constraint.relation, Relation::AtLeast | Relation::AtMost);

    let mut factor = constraint.factor;
    // The same size once the shape's aspect ratio has had its say.
    let mut actual: Option<f64> = None;
    let value: Option<f64> = match constraint.reference {
        Some(reference) => {
            let mut sources: Vec<usize> = Vec::new();
            select(nodes, model, owner, &constraint.reference_to, &mut sources);
            let own = constraint.reference_to.scope == Scope::Itself;
            // A bound on another shape's size repeats a font relation for the
            // case where a rule has since made that shape larger. Until then
            // it says nothing new (list1's pair even disagrees with the value
            // PowerPoint uses).
            if bound
                && !own
                && reference.axis().is_some()
                && (kind.axis().is_some() || kind == Kind::TMarg)
                && constraint.reference_to.name != constraint.target.name
            {
                let axis = reference.axis().unwrap_or(0);
                sources.retain(|source| nodes[*source].solve.grown[axis].is_some());
            }
            // A rule may have put another share in the place of this one.
            if let Some(axis) = kind.axis()
                && !bound
                && let Some(ruled) = targets
                    .first()
                    .and_then(|target| nodes[*target].solve.factor[axis])
            {
                factor = ruled;
            }
            let mut found: Option<f64> = None;
            let mut drawn: Option<f64> = None;
            for source in sources {
                if let Some(axis) = reference.axis().filter(|_| !own) {
                    let size = extent(nodes, source, axis);
                    drawn = Some(drawn.map_or(size, |drawn: f64| drawn.max(size)));
                }
                // The gap between rows is first taken from the size a shape was
                // offered, before its aspect ratio made it smaller.
                let offered = reference
                    .axis()
                    .filter(|_| !own && kind == Kind::Sp)
                    .and_then(|axis| own_extent(nodes, source, axis));
                if let Some(mut value) = offered.or_else(|| read(nodes, source, reference, own)) {
                    // A ring's gap shrinks with the shapes it is between.
                    let is_gap = kind == Kind::SibSp && nodes[owner].algorithm.kind == "cycle";
                    if own
                        && (!to_itself || is_gap)
                        && let Some(axis) = reference.axis().map(|axis| kind.axis().unwrap_or(axis))
                    {
                        value *= nodes[owner].solve.scale[axis];
                    }
                    found = Some(found.map_or(value, |found: f64| found.max(value)));
                }
            }
            let found = found.or_else(|| {
                let name = constraint.reference_to.name?;
                absent.get(&(name, reference as usize)).copied()
            });
            actual = drawn.map(|drawn| drawn * factor);
            match found {
                Some(found) => Some(found * factor),
                None => return,
            }
        }
        // So does a gap the ring states outright.
        None if kind == Kind::SibSp && to_itself && nodes[owner].algorithm.kind == "cycle" => {
            constraint
                .value
                .map(|value| value * nodes[owner].solve.scale[0])
        }
        None => constraint.value,
    };

    let Some(value) = value else {
        // No value and no reference: a declaration, or zero.
        if constraint.relation != Relation::Equal || !kind.is_declared_by_name() {
            for target in targets {
                // A rule across a list is as flat as this says.
                let is_flat =
                    kind == Kind::H && !to_itself && nodes[target].outline() == Some("line");
                let slot = &mut nodes[target].values[kind as usize];
                if is_flat || !kind.is_declared_by_name() || slot.is_none() {
                    *slot = Some(if kind.is_font() { 65.0 } else { 0.0 });
                }
            }
        }
        return;
    };
    // An unbounded extent is one its contents decide.
    if !value.is_finite() {
        return;
    }
    let value = value.clamp(-LIMIT, LIMIT);
    if let Some(name) = missing {
        if !bound {
            absent.insert((name, kind as usize), value);
        }
        return;
    }
    let follows_own_width = kind == Kind::H
        && constraint.reference == Some(Kind::W)
        && constraint.relation == Relation::Equal
        && constraint.reference_to.name == constraint.target.name;
    for target in targets {
        let mut value = value;
        if let Some(axis) = kind.axis()
            && !bound
        {
            value *= nodes[target].solve.shrink[axis];
            if !to_itself {
                nodes[target].solve.is_given[axis] = true;
            } else if constraint.reference.is_none() && nodes[target].solve.is_given[axis] {
                // A shape's own size only stands in for one it is not given.
                continue;
            }
            // A composite free to be as tall as it likes has the room there is.
            if to_itself
                && nodes[target].algorithm.kind == "composite"
                && let Some(parent) = nodes[target].parent
                && nodes[target].rules.iter().any(|rule| {
                    rule.is_own() && rule.kind == kind && rule.value == Some(f64::INFINITY)
                })
            {
                value = value.min(sized_extent(nodes, parent, axis));
            }
        }
        if kind.is_font() {
            value = value.min(nodes[target].solve.font_cap[usize::from(kind == Kind::SecFontSz)]);
        }
        // Sizes follow the font the shapes share, but the margins of a shape
        // whose text the user sized follow that text.
        if kind.is_margin()
            && constraint.reference == Some(Kind::PrimFontSz)
            && let Some(fixed) = nodes[target].solve.fixed_font
            && (to_itself || constraint.target.name == constraint.reference_to.name)
        {
            value = fixed * factor;
        }
        // A size tied to another shape's outranks the shape's own default.
        if kind.is_font() {
            let slot = usize::from(kind == Kind::SecFontSz);
            if constraint.relation == Relation::Equal && constraint.reference.is_some() {
                nodes[target].solve.is_tied[slot] = true;
            } else if constraint.relation == Relation::Set
                && constraint.reference.is_none()
                && nodes[target].solve.is_tied[slot]
            {
                continue;
            }
        }
        let current = match kind.axis() {
            Some(axis) if bound => own_extent(nodes, target, axis),
            _ => nodes[target].values[kind as usize],
        };
        if follows_own_width {
            nodes[target].solve.is_square = true;
        }
        if constraint.relation == Relation::AtMost
            && kind == Kind::H
            && nodes[target].solve.is_square
            && let Some(current) = current
            && value > 0.0
            && value < current * (1.0 - 1.0e-6)
        {
            // Height and width are one: the bound is on both.
            nodes[target].solve.squeeze = value / current;
        }
        if bound
            && to_itself
            && let Some(axis) = kind.axis()
        {
            nodes[target].solve.is_bound[axis] = true;
        }
        let next = match constraint.relation {
            Relation::Set | Relation::Equal => value,
            Relation::AtLeast => current.map_or(value, |current| current.max(value)),
            Relation::AtMost => {
                if let Some(axis) = kind.axis() {
                    nodes[target].solve.ceiling[axis] = Some(value);
                    // Stated against a user value, the bound is only on how
                    // far text may push the shape.
                    if constraint
                        .reference
                        .is_some_and(|kind| kind as usize >= Kind::UserA as usize)
                        && nodes[target].solve.grown[axis].is_none()
                    {
                        continue;
                    }
                }
                match current {
                    Some(current) => current.min(value),
                    // The bound may come before the value it limits.
                    None if !settled && kind.axis().is_none() => value,
                    None => match kind.axis() {
                        Some(axis) => extent(nodes, target, axis).min(value),
                        None => value,
                    },
                }
            }
        };
        if kind == Kind::Sp {
            nodes[target].solve.spacing = actual;
        }
        nodes[target].values[kind as usize] = Some(next);
    }
}

/// Which shapes must share one font size, or one height: every `op="equ"`
/// constraint ties its targets together. Returns a group number per node.
pub(super) fn equal_groups(
    nodes: &[Node<'_>],
    model: &DataModel<'_>,
    kinds: &[Kind],
) -> Vec<usize> {
    let mut group: Vec<usize> = (0..nodes.len()).collect();
    fn find(group: &mut [usize], mut index: usize) -> usize {
        while group[index] != index {
            group[index] = group[group[index]];
            index = group[index];
        }
        index
    }
    for owner in 0..nodes.len() {
        for constraint in &nodes[owner].constraints {
            // Fonts a container states for shapes below it are one size too.
            let shares = constraint.relation == Relation::Equal
                || constraint.kind.is_font()
                    && constraint.relation == Relation::Set
                    && constraint.target.scope != Scope::Itself
                    && constraint.target.name.is_some();
            if !shares || !kinds.contains(&constraint.kind) {
                continue;
            }
            let mut targets = Vec::new();
            select(nodes, model, owner, &constraint.target, &mut targets);
            if constraint.relation == Relation::Equal
                && constraint.reference.is_some_and(Kind::is_font)
                && constraint.kind.is_font()
                && constraint.factor == 1.0
            {
                select(nodes, model, owner, &constraint.reference_to, &mut targets);
            }
            targets.retain(|target| kinds.contains(&Kind::H) || nodes[*target].is_text());
            for pair in targets.windows(2) {
                let (a, b) = (find(&mut group, pair[0]), find(&mut group, pair[1]));
                group[a.max(b)] = a.min(b);
            }
        }
    }
    (0..nodes.len())
        .map(|index| find(&mut group, index))
        .collect()
}
