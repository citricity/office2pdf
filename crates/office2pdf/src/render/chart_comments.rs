//! PDF comments with the whole names of charts, for
//! `ConvertOptions::chart_text_comments`.
//!
//! Office cuts the names in a chart short, or leaves some out, where it has no
//! room for them, and so does office2pdf. A reader who searches the PDF for
//! such a name does not find it. While [`enter`]'s guard lives, codegen puts a
//! marker before and after each label of a chart, with its whole text, and one
//! for each name it leaves out. The markers print nothing. [`collect`] then
//! finds the letters that the finished pages show of each label in its name,
//! so that it does not matter how the rest was lost, and [`write`] adds a
//! comment to the PDF over each label that lacks some.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use typst::layout::{Frame, FrameItem, Point, Transform};
use typst::text::TextItem;
use typst_layout::Page;

use super::clipped_text::{Bounds, clip_of, glyph_inks, kept_glyphs, page_box};
use super::effects::marker;
use super::typst_gen::escape_typst_string;
use crate::error::ConvertError;
use crate::ir::{Chart, ChartHost};

/// What the metadata of all markers starts with.
const MARKER: &str = "o2p-chart-text";
/// Between the parts of a marker; no text of an XML file holds it.
const SEPARATOR: char = '\u{1f}';

/// What a name is to its chart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Role {
    /// A category on its axis, or at the head of a data table.
    Category,
    /// A series on the depth axis of a 3-D chart, or in a data table.
    Series,
    /// An entry of the legend, be it a series or a category.
    Legend,
    /// The label on a bar, or on a piece of a treemap, a sunburst or a map.
    Label,
}

const ROLES: [Role; 4] = [Role::Category, Role::Series, Role::Legend, Role::Label];

impl Role {
    /// The name in the comment's private data.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Role::Category => "Category",
            Role::Series => "Series",
            Role::Legend => "Legend",
            Role::Label => "Label",
        }
    }
}

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    /// How many charts are drawn so far.
    static CHARTS: Cell<u32> = const { Cell::new(0) };
}

/// Ends what [`enter`] began, also where the conversion panics.
pub(crate) struct Guard {
    before: bool,
}

/// Mark the labels of charts, if `on`, until the guard is dropped.
pub(crate) fn enter(on: bool) -> Guard {
    CHARTS.set(0);
    Guard {
        before: ON.replace(on),
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        ON.set(self.before);
    }
}

pub(super) fn is_on() -> bool {
    ON.get()
}

fn write_marker(out: &mut String, (x, y): (f64, f64), parts: &[&str]) {
    let mut text: String = MARKER.to_string();
    for part in parts {
        text.push(SEPARATOR);
        text.push_str(part);
    }
    out.push_str(&format!(
        "#place(top + left, dx: {x}pt, dy: {y}pt, metadata(\"{}\"))\n",
        escape_typst_string(&text)
    ));
}

/// Say that `chart` follows, `size` large.
pub(super) fn start_chart(out: &mut String, chart: &Chart, (w, h): (f64, f64)) {
    if !is_on() {
        return;
    }
    let number: u32 = CHARTS.get() + 1;
    CHARTS.set(number);
    // A sheet draws a chart once for each page that it reaches, and what it
    // holds tells that it is the same. Any other chart is on one page.
    let mut held = DefaultHasher::new();
    (&chart.title, &chart.categories).hash(&mut held);
    for series in &chart.series {
        series.name.hash(&mut held);
    }
    (w.to_bits(), h.to_bits()).hash(&mut held);
    if chart.host != ChartHost::Spreadsheet {
        number.hash(&mut held);
    }
    let (number, held) = (number.to_string(), held.finish().to_string());
    let (w, h) = (w.to_string(), h.to_string());
    write_marker(out, (0.0, 0.0), &["chart", &number, &held, &w, &h]);
}

/// Say that the label of `whole` follows, up to [`end`].
pub(super) fn begin(out: &mut String, role: Role, whole: &str) {
    if is_on() {
        write_marker(out, (0.0, 0.0), &["label", role.name(), whole]);
    }
}

/// End what [`begin`] began.
pub(super) fn end(out: &mut String) {
    if is_on() {
        write_marker(out, (0.0, 0.0), &["end"]);
    }
}

/// Say that the chart leaves `name` out beside the labels of the same role.
pub(super) fn left_out(out: &mut String, role: Role, name: &str) {
    if is_on() {
        write_marker(out, (0.0, 0.0), &["out", role.name(), name]);
    }
}

/// Say that `name` is left out of the piece of the chart at `x`, `y`, `w`, `h`.
pub(super) fn left_out_of(out: &mut String, name: &str, (x, y, w, h): (f64, f64, f64, f64)) {
    if is_on() {
        let (w, h) = (w.to_string(), h.to_string());
        let parts = ["piece", Role::Label.name(), name, &w, &h];
        write_marker(out, (x, y), &parts);
    }
}

/// A name, or several of one place, that a chart does not print whole.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Comment {
    /// The page's index.
    pub(crate) page: usize,
    pub(crate) role: Role,
    /// The whole names: the one of a label cut short, or all those left out of
    /// one place.
    pub(crate) names: Vec<String>,
    /// What the page shows of a label cut short; `None` for names left out.
    pub(crate) visible: Option<Visible>,
    /// The corners of the label, or of the place, in points from the page's
    /// lower left corner: along the foot of the text and back along its head.
    pub(crate) corners: Corners,
}

/// What the page shows of a name.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Visible {
    /// The parts of the name that show, in its characters (code points): each
    /// from its first up to, but not with, its last. `None` where the letters
    /// on the page could not be matched to the name.
    pub(crate) ranges: Option<Vec<(usize, usize)>>,
    /// Those parts one after another.
    pub(crate) text: String,
    /// Whether an ellipsis that is not of the name follows.
    pub(crate) ellipsis: bool,
}

/// `pdf` with `comments` on its pages.
#[cfg(feature = "pdf-ops")]
pub(super) use super::chart_comments_pdf::write;

/// Without the `pdf-ops` feature nothing can write them, which the conversion
/// has already said ([`check_built_in`]).
#[cfg(not(feature = "pdf-ops"))]
pub(super) fn write(pdf: Vec<u8>, _: &[Comment]) -> Result<Vec<u8>, ConvertError> {
    Ok(pdf)
}

/// Refuse a conversion that asks for the comments from a build without them:
/// a PDF that lacks them says nothing of it.
pub(crate) fn check_built_in(wanted: bool) -> Result<(), ConvertError> {
    if wanted && !cfg!(feature = "pdf-ops") {
        return Err(ConvertError::Render(
            "chart_text_comments needs the pdf-ops feature of office2pdf".to_string(),
        ));
    }
    Ok(())
}

/// The corners of a box that may be turned, along its foot and back along its
/// head.
type Corners = [(f64, f64); 4];

/// Which chart a label is of.
#[derive(Debug, Clone, Copy)]
struct ChartAt {
    number: u32,
    /// The same for each part of a chart that crosses pages.
    held: u64,
    /// Its box on the page it starts on.
    corners: Corners,
}

/// A label that ends, or a name left out, on the way through the pages.
struct Label {
    page: usize,
    chart: ChartAt,
    role: Role,
    whole: String,
    visible: Visible,
    /// Whether some of the name does not show.
    is_cut: bool,
    /// The box of what shows, along the text.
    corners: Option<Corners>,
}

/// The box round points, along a text that runs in the direction `along`.
#[derive(Clone, Copy)]
struct TurnedBox {
    along: (f64, f64),
    bounds: Option<Bounds>,
}

impl TurnedBox {
    fn hold(&mut self, (x, y): (f64, f64)) {
        let (cos, sin) = self.along;
        let point = Bounds {
            x0: x * cos + y * sin,
            y0: y * cos - x * sin,
            x1: x * cos + y * sin,
            y1: y * cos - x * sin,
        };
        self.bounds = Some(self.bounds.map_or(point, |bounds| bounds.union(point)));
    }

    /// The corners along its foot and back along its head.
    fn corners(&self) -> Option<Corners> {
        let (cos, sin) = self.along;
        let bounds = self.bounds?;
        let turned = |x: f64, y: f64| (x * cos - y * sin, y * cos + x * sin);
        Some([
            turned(bounds.x0, bounds.y1),
            turned(bounds.x1, bounds.y1),
            turned(bounds.x1, bounds.y0),
            turned(bounds.x0, bounds.y0),
        ])
    }
}

/// The upright box round `corners`.
fn upright(corners: &[(f64, f64)]) -> Option<Bounds> {
    let of = |(x, y): &(f64, f64)| Bounds {
        x0: *x,
        y0: *y,
        x1: *x,
        y1: *y,
    };
    corners.iter().map(of).reduce(Bounds::union)
}

fn corners_of(bounds: Bounds) -> Corners {
    [
        (bounds.x0, bounds.y1),
        (bounds.x1, bounds.y1),
        (bounds.x1, bounds.y0),
        (bounds.x0, bounds.y0),
    ]
}

/// Whether a reader would miss `letter`: white space may be a line break on
/// the page, or nothing at its end, and the others print nothing.
fn is_letter(letter: char) -> bool {
    !letter.is_whitespace()
        && !letter.is_control()
        && !matches!(
            letter,
            '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{2069}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
        )
}

const ELLIPSIS: char = '\u{2026}';

/// The letters of a label as it was laid out, before any was clipped: for each
/// run its letters, and whether the PDF keeps them.
type Drawn = Vec<Vec<(char, bool)>>;

/// Find the letters that a label shows in its `whole` name: what shows, and
/// whether that lacks some of it.
fn match_letters(whole: &str, mut drawn: Drawn) -> (Visible, bool) {
    let name: Vec<char> = whole.chars().collect();
    let letters: Vec<usize> = (0..name.len()).filter(|at| is_letter(name[*at])).collect();
    // Only a name that is cut short ends in an ellipsis that it has not.
    let count: usize = drawn.iter().map(Vec::len).sum();
    let own_end: bool =
        count == letters.len() && letters.last().is_some_and(|at| name[*at] == ELLIPSIS);
    let mut ellipsis: bool = false;
    if !own_end
        && let Some(run) = drawn.iter_mut().rev().find(|run| !run.is_empty())
        && let Some((_, kept)) = run.pop_if(|(letter, _)| *letter == ELLIPSIS)
    {
        ellipsis = kept;
    }
    let is_at = |run: &[(char, bool)], from: usize| -> bool {
        letters.len() >= from + run.len()
            && run
                .iter()
                .zip(&letters[from..])
                .all(|((letter, _), at)| *letter == name[*at])
    };
    let mut shows: Vec<bool> = vec![false; letters.len()];
    let mut taken: Vec<bool> = vec![false; letters.len()];
    let mut next: usize = 0;
    let mut is_matched: bool = true;
    for run in drawn.iter().filter(|run| !run.is_empty()) {
        // The runs follow each other through the name. Those of a line that
        // mixes directions may not, but one that it holds once is told anyway.
        let from: Option<usize> = if is_at(run, next) {
            Some(next)
        } else {
            let free = |from: &usize| {
                is_at(run, *from) && !taken[*from..from + run.len()].iter().any(|taken| *taken)
            };
            let mut places = (0..letters.len()).filter(free);
            places.next().filter(|_| places.next().is_none())
        };
        let Some(from) = from else {
            is_matched = false;
            break;
        };
        for (at, (_, kept)) in (from..).zip(run) {
            taken[at] = true;
            shows[at] = *kept;
        }
        next = from + run.len();
    }
    if !is_matched {
        let text: String = (drawn.iter().flatten())
            .filter(|(_, kept)| *kept)
            .map(|(letter, _)| *letter)
            .collect();
        let is_cut: bool = lacks_letters(whole, &text);
        let visible = Visible {
            ranges: None,
            text,
            ellipsis,
        };
        return (visible, is_cut);
    }
    // White space between two letters that show goes with them.
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (number, at) in letters.iter().enumerate() {
        if !shows[number] {
            continue;
        }
        match ranges.last_mut() {
            Some(last) if number > 0 && shows[number - 1] => last.1 = at + 1,
            _ => ranges.push((*at, at + 1)),
        }
    }
    let visible = Visible {
        text: (ranges.iter())
            .flat_map(|(from, to)| &name[*from..*to])
            .collect(),
        ranges: Some(ranges),
        ellipsis,
    };
    (visible, shows.contains(&false))
}

/// Whether `shown` lacks letters of `whole`, in whatever order they come.
fn lacks_letters(whole: &str, shown: &str) -> bool {
    let mut left: HashMap<char, usize> = HashMap::new();
    for letter in shown.chars() {
        *left.entry(letter).or_default() += 1;
    }
    (whole.chars().filter(|letter| is_letter(*letter))).any(|letter| match left.get_mut(&letter) {
        Some(count) if *count > 0 => {
            *count -= 1;
            false
        }
        _ => true,
    })
}

struct Open {
    role: Role,
    whole: String,
    drawn: Drawn,
    held: Option<TurnedBox>,
}

/// A name left out of a chart.
struct Out {
    page: usize,
    chart: ChartAt,
    role: Role,
    name: String,
    /// The box of the piece that it would stand on.
    piece: Option<Corners>,
}

/// What the way through the pages has met so far.
#[derive(Default)]
struct Walk {
    page: usize,
    chart: Option<ChartAt>,
    open: Option<Open>,
    labels: Vec<Label>,
    out: Vec<Out>,
}

impl Walk {
    fn frame(&mut self, frame: &Frame, transform: Transform, clip: Bounds) {
        for (position, item) in frame.items() {
            let at: Transform = transform.pre_concat(Transform::translate(position.x, position.y));
            match item {
                FrameItem::Group(group) => {
                    let inner: Transform = at.pre_concat(group.transform);
                    let clip: Bounds = clip_of(group, inner, clip).unwrap_or(Bounds::ALL);
                    self.frame(&group.frame, inner, clip);
                }
                FrameItem::Text(text) => self.text(text, at, clip),
                item => {
                    if let Some(parts) = (marker(item))
                        .and_then(|text| text.strip_prefix(MARKER))
                        .and_then(|text| text.strip_prefix(SEPARATOR))
                    {
                        self.marker(&parts.split(SEPARATOR).collect::<Vec<_>>(), at);
                    }
                }
            }
        }
    }

    fn text(&mut self, text: &TextItem, at: Transform, clip: Bounds) {
        let Some(open) = &mut self.open else { return };
        let keeps: Vec<bool> =
            kept_glyphs(text, at, clip).unwrap_or_else(|| vec![true; text.glyphs.len()]);
        // Each letter with the glyph that draws it.
        let kept_at = |place: usize| -> bool {
            (text.glyphs.iter().zip(&keeps))
                .any(|(glyph, kept)| *kept && glyph.range().contains(&place))
        };
        open.drawn.push(
            (text.text.char_indices())
                .filter(|(_, letter)| is_letter(*letter))
                .map(|(place, letter)| (letter, kept_at(place)))
                .collect(),
        );
        let held: &mut TurnedBox = open.held.get_or_insert_with(|| {
            let (x, y) = (at.sx.get(), at.ky.get());
            let length: f64 = x.hypot(y);
            TurnedBox {
                along: if length > 0.0 {
                    (x / length, y / length)
                } else {
                    (1.0, 0.0)
                },
                bounds: None,
            }
        });
        for ((glyph, ink), kept) in text.glyphs.iter().zip(glyph_inks(text)).zip(keeps) {
            let source: &str = text.text.get(glyph.range()).unwrap_or("");
            if !kept || !source.chars().any(is_letter) {
                continue;
            }
            for point in ink {
                let point = point.transform_inf(at);
                held.hold((point.x.to_pt(), point.y.to_pt()));
            }
        }
    }

    fn marker(&mut self, parts: &[&str], at: Transform) {
        let box_at = |w: &str, h: &str| -> Option<Corners> {
            let (w, h): (f64, f64) = (w.parse().ok()?, h.parse().ok()?);
            let corners = [(0.0, h), (w, h), (w, 0.0), (0.0, 0.0)].map(|(x, y)| {
                let point = Point::new(typst::layout::Abs::pt(x), typst::layout::Abs::pt(y))
                    .transform_inf(at);
                (point.x.to_pt(), point.y.to_pt())
            });
            Some(corners)
        };
        let role_of = |name: &str| ROLES.into_iter().find(|role| role.name() == name);
        match parts {
            ["chart", number, held, w, h] => {
                if let (Ok(number), Ok(held), Some(corners)) =
                    (number.parse(), held.parse(), box_at(w, h))
                {
                    self.chart = Some(ChartAt {
                        number,
                        held,
                        corners,
                    });
                }
            }
            ["label", role, whole] => {
                self.open = role_of(role).map(|role| Open {
                    role,
                    whole: whole.to_string(),
                    drawn: Vec::new(),
                    held: None,
                });
            }
            ["end"] => {
                if let (Some(open), Some(chart)) = (self.open.take(), self.chart) {
                    let (visible, is_cut) = match_letters(&open.whole, open.drawn);
                    self.labels.push(Label {
                        page: self.page,
                        chart,
                        role: open.role,
                        whole: open.whole,
                        visible,
                        is_cut,
                        corners: open.held.and_then(|held| held.corners()),
                    });
                }
            }
            ["out" | "piece", role, name, size @ ..] => {
                if let (Some(role), Some(chart)) = (role_of(role), self.chart) {
                    self.out.push(Out {
                        page: self.page,
                        chart,
                        role,
                        name: name.to_string(),
                        piece: match size {
                            [w, h] => box_at(w, h),
                            _ => None,
                        },
                    });
                }
            }
            _ => {}
        }
    }
}

/// The names that the charts on the laid-out `pages` do not print whole. Of
/// letters that are clipped off, those count that
/// [`super::clipped_text::drop_clipped_glyphs`] keeps.
pub(super) fn collect(pages: &[Page]) -> Vec<Comment> {
    let mut walk = Walk::default();
    for (index, page) in pages.iter().enumerate() {
        walk.page = index;
        walk.frame(&page.frame, Transform::identity(), page_box(page));
    }
    let Walk {
        labels, mut out, ..
    } = walk;
    let mut comments: Vec<Comment> = Vec::new();
    for label in &labels {
        if !label.is_cut {
            continue;
        }
        if let Some(corners) = label.corners {
            comments.push(Comment {
                page: label.page,
                role: label.role,
                names: vec![label.whole.clone()],
                visible: Some(label.visible.clone()),
                corners,
            });
            continue;
        }
        // Nothing of it shows here. A chart that crosses pages may show it on
        // another one.
        let elsewhere: bool = labels.iter().any(|other| {
            other.page != label.page
                && (other.chart.held, other.role) == (label.chart.held, label.role)
                && other.whole == label.whole
                && other.corners.is_some()
        });
        if !elsewhere {
            out.push(Out {
                page: label.page,
                chart: label.chart,
                role: label.role,
                name: label.whole.clone(),
                piece: None,
            });
        }
    }

    let on_page = |page: usize, corners: &[(f64, f64)]| -> Option<Bounds> {
        let bounds = upright(corners)?.intersect(page_box(&pages[page]));
        (bounds.x0 < bounds.x1 && bounds.y0 < bounds.y1).then_some(bounds)
    };
    // The pieces that a page shows, by chart and name.
    let pieces: HashSet<(u64, String)> = (out.iter())
        .filter(|left| (left.piece).is_some_and(|piece| on_page(left.page, &piece).is_some()))
        .map(|left| (left.chart.held, left.name.clone()))
        .collect();
    let mut left_out: BTreeMap<(usize, u32, Role), (ChartAt, Vec<String>)> = BTreeMap::new();
    for left in out {
        let Out {
            page,
            chart,
            role,
            name,
            piece,
        } = left;
        if let Some(corners) = piece.filter(|piece| on_page(page, piece).is_some()) {
            comments.push(Comment {
                page,
                role,
                names: vec![name],
                visible: None,
                corners,
            });
            continue;
        }
        // A piece without an area, or off the page: its name joins the others,
        // unless another page of the chart shows the piece.
        if piece.is_none() || !pieces.contains(&(chart.held, name.clone())) {
            let (_, names) = left_out
                .entry((page, chart.number, role))
                .or_insert_with(|| (chart, Vec::new()));
            names.push(name);
        }
    }
    // Where the names would stand: over the others of their axis or legend.
    let place = |page: usize, number: u32, role: Role| -> Option<Bounds> {
        labels
            .iter()
            .filter(|label| (label.page, label.chart.number, label.role) == (page, number, role))
            .filter_map(|label| upright(&label.corners?))
            .reduce(Bounds::union)
    };
    for ((page, number, role), (chart, names)) in left_out {
        let mut bounds = place(page, number, role);
        if bounds.is_none() {
            let elsewhere: bool = labels.iter().any(|label| {
                label.page != page
                    && (label.chart.held, label.role) == (chart.held, role)
                    && label.corners.is_some()
            });
            if elsewhere {
                continue;
            }
            bounds = on_page(page, &chart.corners);
        }
        let Some(bounds) = bounds else { continue };
        comments.push(Comment {
            page,
            role,
            names,
            visible: None,
            corners: corners_of(bounds),
        });
    }
    comments.sort_by_key(|comment| comment.page);
    // From the lower left corner of the page, as a PDF counts.
    for comment in &mut comments {
        let height: f64 = pages[comment.page].frame.size().y.to_pt();
        for (_, y) in &mut comment.corners {
            *y = height - *y;
        }
    }
    comments
}

#[cfg(test)]
#[path = "chart_comments_tests.rs"]
mod tests;
