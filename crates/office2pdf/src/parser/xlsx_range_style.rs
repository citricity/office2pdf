//! A table or pivot table style laid over a range of cells.
//!
//! Both kinds of style are a list of elements (`wholeTable`, `headerRow`,
//! `firstRowStripe`, ...), each formatting one area of the range. Where
//! areas overlap, each property (the fill, the ink, every border side) comes
//! from the last element in Excel's order that states it.

use std::collections::{HashMap, HashSet};

use crate::ir::{BorderLineStyle, BorderSide, CellBorder, Color, LineCap, LineJoin};

/// One border side a style draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Rule {
    pub(super) width: f64,
    pub(super) color: Color,
    pub(super) line: BorderLineStyle,
}

/// What a style's element states: its differential format. `horizontal` and
/// `vertical` rule between the rows and columns inside its area.
///
/// A side the element does not mention is `None`; one it states without a
/// line is `Some(None)`, which clears the rule of the elements below it.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(super) struct ElementFormat {
    pub(super) fill: Option<Color>,
    pub(super) ink: Option<Color>,
    pub(super) bold: Option<bool>,
    pub(super) top: Option<Option<Rule>>,
    pub(super) bottom: Option<Option<Rule>>,
    pub(super) left: Option<Option<Rule>>,
    pub(super) right: Option<Option<Rule>>,
    pub(super) horizontal: Option<Option<Rule>>,
    pub(super) vertical: Option<Option<Rule>>,
}

impl ElementFormat {
    pub(super) fn side_mut(&mut self, side: &[u8]) -> Option<&mut Option<Option<Rule>>> {
        Some(match side {
            b"top" => &mut self.top,
            b"bottom" => &mut self.bottom,
            b"left" => &mut self.left,
            b"right" => &mut self.right,
            b"horizontal" => &mut self.horizontal,
            b"vertical" => &mut self.vertical,
            _ => return None,
        })
    }
}

/// Rows or columns an element covers: `first..=last`, or, for a stripe,
/// every `size` of them at `offset` in each `period`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Span {
    first: u32,
    last: u32,
    stripe: Option<(u32, u32, u32)>,
}

impl Span {
    pub(super) fn all(first: u32, last: u32) -> Self {
        Self {
            first,
            last,
            stripe: None,
        }
    }

    pub(super) fn stripe(first: u32, last: u32, period: u32, offset: u32, size: u32) -> Self {
        Self {
            first,
            last,
            stripe: Some((period.max(1), offset, size)),
        }
    }

    /// The unbroken piece of the span that holds `index`.
    fn piece(&self, index: u32) -> Option<(u32, u32)> {
        if !(self.first..=self.last).contains(&index) {
            return None;
        }
        let Some((period, offset, size)) = self.stripe else {
            return Some((self.first, self.last));
        };
        let start: u32 = (index - (index - self.first) % period).checked_add(offset)?;
        (index >= start && index - start < size)
            .then(|| (start, start.saturating_add(size - 1).min(self.last)))
    }
}

/// One element's format over the area it covers. A higher `rank` wins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct StyledArea {
    pub(super) cols: Span,
    pub(super) rows: Span,
    pub(super) rank: u8,
    pub(super) format: ElementFormat,
}

/// A rectangle of cells, 1-based and inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Block {
    pub(super) first_col: u32,
    pub(super) last_col: u32,
    pub(super) first_row: u32,
    pub(super) last_row: u32,
}

impl Block {
    fn contains(&self, col: u32, row: u32) -> bool {
        (self.first_col..=self.last_col).contains(&col)
            && (self.first_row..=self.last_row).contains(&row)
    }
}

/// The style over one table or pivot table.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::parser::xlsx) struct RangeStyle {
    /// The table itself first; a pivot table's page fields follow.
    blocks: Vec<Block>,
    areas: Vec<StyledArea>,
    /// Areas of a single row each, by row: a pivot table has thousands.
    row_areas: HashMap<u32, Vec<StyledArea>>,
    /// The ink the sheet prints anyway, which the style need not state.
    default_ink: Color,
    /// A pivot table's labels that leave room for an expand button.
    buttons: HashSet<(u32, u32)>,
}

/// What the highest-ranked element that states a side says of it.
type Edge = Option<(u8, Option<Rule>)>;

/// The four sides of one cell, each with its element's rank.
#[derive(Debug, Default, Clone, Copy)]
struct CellEdges {
    top: Edge,
    bottom: Edge,
    left: Edge,
    right: Edge,
}

/// An edge's rule, where it has one to draw.
fn drawn(edge: Edge) -> Option<(u8, Rule)> {
    edge.and_then(|(rank, rule)| rule.map(|rule| (rank, rule)))
}

/// The rule on a boundary two cells share. The higher-ranked edge decides, and
/// one that clears the boundary leaves it bare: a header row stating no bottom
/// rule takes the table's inner rule under it away in Windows Excel too.
fn shared(own: Edge, other: Edge) -> Option<(u8, Rule)> {
    match (own, other) {
        (Some((own_rank, None)), Some((rank, Some(rule)))) if rank == own_rank => {
            Some((rank, rule))
        }
        (own, other) => drawn(stronger(own, other)),
    }
}

/// The higher-ranked of two, the first of equals.
fn stronger<T>(own: Option<(u8, T)>, other: Option<(u8, T)>) -> Option<(u8, T)> {
    match (own, other) {
        (Some(own), Some(other)) if other.0 > own.0 => Some(other),
        (own, other) => own.or(other),
    }
}

impl RangeStyle {
    /// `None` when the areas would print nothing.
    pub(super) fn new(
        blocks: Vec<Block>,
        areas: Vec<StyledArea>,
        row_areas: HashMap<u32, Vec<StyledArea>>,
        default_ink: Color,
    ) -> Option<Self> {
        let paints = |area: &StyledArea| area.format != ElementFormat::default();
        (areas.iter().any(paints) || row_areas.values().flatten().any(paints)).then_some(Self {
            blocks,
            areas,
            row_areas,
            default_ink,
            buttons: HashSet::new(),
        })
    }

    /// `style` with the cells an expand button takes room in; those alone,
    /// painting nothing, where there is no style. `None` with neither.
    pub(super) fn with_buttons(style: Option<Self>, buttons: HashSet<(u32, u32)>) -> Option<Self> {
        if buttons.is_empty() {
            return style;
        }
        let unpainted = || Self {
            blocks: Vec::new(),
            areas: Vec::new(),
            row_areas: HashMap::new(),
            default_ink: Color::black(),
            buttons: HashSet::new(),
        };
        Some(Self {
            buttons,
            ..style.unwrap_or_else(unpainted)
        })
    }

    #[cfg(test)]
    pub(super) fn row_area_count(&self) -> usize {
        self.row_areas.values().map(Vec::len).sum()
    }

    pub(in crate::parser::xlsx) fn button_cells(&self) -> impl Iterator<Item = (u32, u32)> {
        self.buttons.iter().copied()
    }

    /// First and last column the style can visibly paint. The range may
    /// contain value-less cells whose fill or rules still print.
    pub(in crate::parser::xlsx) fn painted_col_range(&self) -> Option<(u32, u32)> {
        let first: u32 = self.blocks.iter().map(|block| block.first_col).min()?;
        Some((first, self.painted_end_col()?))
    }

    /// Last column the style can visibly paint.
    pub(in crate::parser::xlsx) fn painted_end_col(&self) -> Option<u32> {
        self.blocks.iter().map(|block| block.last_col).max()
    }

    /// Last row the style can visibly paint (issue #2475).
    pub(in crate::parser::xlsx) fn painted_end_row(&self) -> Option<u32> {
        self.blocks.iter().map(|block| block.last_row).max()
    }

    fn block_at(&self, col: u32, row: u32) -> Option<&Block> {
        self.blocks.iter().find(|block| block.contains(col, row))
    }

    fn areas_at(&self, col: u32, row: u32) -> impl Iterator<Item = &StyledArea> {
        self.areas
            .iter()
            .chain(self.row_areas.get(&row).into_iter().flatten())
            .filter(move |area| area.cols.piece(col).is_some() && area.rows.piece(row).is_some())
    }

    /// The value the highest-ranked element at `(col, row)` states.
    fn stated_at<T>(
        &self,
        col: u32,
        row: u32,
        property: impl Fn(&ElementFormat) -> Option<T>,
    ) -> Option<T> {
        self.areas_at(col, row)
            .filter_map(|area| property(&area.format).map(|value| (area.rank, value)))
            // `max_by_key` keeps the last of equals, the later element.
            .max_by_key(|(rank, _)| *rank)
            .map(|(_, value)| value)
    }

    /// The fill at `(col, row)`, or `None` where the style paints none.
    pub(in crate::parser::xlsx) fn fill_at(&self, col: u32, row: u32) -> Option<Color> {
        self.stated_at(col, row, |format| format.fill)
    }

    /// Whether the style prints `(col, row)` bold.
    pub(in crate::parser::xlsx) fn bolds_at(&self, col: u32, row: u32) -> bool {
        self.stated_at(col, row, |format| format.bold)
            .unwrap_or(false)
    }

    /// The ink the style prints `(col, row)` in, where it is not the
    /// workbook's own dark ink.
    pub(in crate::parser::xlsx) fn ink_at(&self, col: u32, row: u32) -> Option<Color> {
        self.stated_at(col, row, |format| format.ink)
            .filter(|ink| *ink != self.default_ink)
    }

    fn edges_at(&self, col: u32, row: u32) -> CellEdges {
        let mut edges = CellEdges::default();
        for area in self.areas_at(col, row) {
            let (Some((first_col, last_col)), Some((first_row, last_row))) =
                (area.cols.piece(col), area.rows.piece(row))
            else {
                continue;
            };
            let format: &ElementFormat = &area.format;
            let mut lay = |slot: fn(&mut CellEdges) -> &mut Edge, rule| {
                let slot = slot(&mut edges);
                *slot = stronger(
                    Option::map(rule, |rule: Option<Rule>| (area.rank, rule)),
                    slot.take(),
                );
            };
            let pick = |outer: bool, side: Option<Option<Rule>>, inner: Option<Option<Rule>>| {
                if outer { side } else { inner }
            };
            lay(
                |edges| &mut edges.top,
                pick(row == first_row, format.top, format.horizontal),
            );
            lay(
                |edges| &mut edges.bottom,
                pick(row == last_row, format.bottom, format.horizontal),
            );
            lay(
                |edges| &mut edges.left,
                pick(col == first_col, format.left, format.vertical),
            );
            lay(
                |edges| &mut edges.right,
                pick(col == last_col, format.right, format.vertical),
            );
        }
        edges
    }

    /// The style's rules at `(col, row)`.
    ///
    /// Each boundary is ruled once, so two neighbours never lay two bands on
    /// it: by the row above it and by the column to its right. Only the
    /// range's own top and right edges hang on the cells they close.
    pub(in crate::parser::xlsx) fn border_at(&self, col: u32, row: u32) -> Option<CellBorder> {
        let block: &Block = self.block_at(col, row)?;
        let edges: CellEdges = self.edges_at(col, row);
        let below: Edge = (row < block.last_row)
            .then(|| self.edges_at(col, row + 1).top)
            .flatten();
        let before: Edge = (col > block.first_col)
            .then(|| self.edges_at(col - 1, row).right)
            .flatten();
        let side = |rule: Option<(u8, Rule)>| {
            rule.map(|(_, rule)| BorderSide {
                width: rule.width,
                color: rule.color,
                style: rule.line,
                join: LineJoin::Round,
                cap: LineCap::Flat,
            })
        };
        let border = CellBorder {
            top: side(drawn(edges.top).filter(|_| row == block.first_row)),
            bottom: side(shared(edges.bottom, below)),
            left: side(shared(edges.left, before)),
            right: side(drawn(edges.right).filter(|_| col == block.last_col)),
        };
        let CellBorder {
            top,
            bottom,
            left,
            right,
        } = &border;
        (top.is_some() || bottom.is_some() || left.is_some() || right.is_some()).then_some(border)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A stripe's offset comes from the file and may not fit.
    #[test]
    fn a_stripe_offset_past_the_last_row_covers_nothing() {
        let span = Span::stripe(2, 10, 3, u32::MAX, 2);
        assert!((2..=10).all(|row| span.piece(row).is_none()));
    }
}
