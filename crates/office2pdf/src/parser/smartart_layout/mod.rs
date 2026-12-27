//! Laying out a SmartArt diagram from its definition.
//!
//! PowerPoint caches the shapes of a diagram in a drawing part, but it lays
//! the diagram out again when that cache is missing or empty. This module
//! does the same: it runs the layout definition over the data model, solves
//! its constraints, and writes the shapes as the drawing part would have held
//! them.

mod cache;
mod connect;
mod constraints;
mod dom;
mod emit;
mod model;
// An axis picks its value from several arrays at once.
#[allow(clippy::needless_range_loop)]
mod solve;
mod style;
mod text;
mod tree;

#[cfg(test)]
mod tests;

use std::collections::HashMap;

const POINTS_PER_MM: f64 = 72.0 / 25.4;
const EMU_PER_MM: f64 = 36_000.0;
/// Larger parts than any real diagram's are left alone.
const MAX_PART_BYTES: usize = 16 << 20;

/// The diagram parts a slide's graphic frame points at.
pub(crate) struct DiagramParts<'a> {
    pub(crate) data: &'a str,
    pub(crate) layout: &'a str,
    pub(crate) colors: Option<&'a str>,
    pub(crate) quick_style: Option<&'a str>,
}

impl DiagramParts<'_> {
    fn are_usable(&self) -> bool {
        [
            Some(self.data),
            Some(self.layout),
            self.colors,
            self.quick_style,
        ]
        .into_iter()
        .flatten()
        .all(|part| part.len() <= MAX_PART_BYTES)
    }
}

/// What the diagram takes from the presentation's theme.
pub(crate) struct DiagramTheme<'a> {
    pub(crate) minor_font: &'a str,
    pub(crate) major_font: &'a str,
    pub(crate) colors: HashMap<String, [u8; 3]>,
}

/// Lay a diagram out in a frame of that size and return its shapes as a
/// drawing part, or `None` when the parts cannot be used.
pub(crate) fn generate_drawing(
    parts: &DiagramParts<'_>,
    theme: &DiagramTheme<'_>,
    frame_emu: (i64, i64),
) -> Option<String> {
    if !parts.are_usable() || frame_emu.0 <= 0 || frame_emu.1 <= 0 {
        return None;
    }
    let data = dom::parse(parts.data)?;
    let layout = dom::parse(parts.layout)?;
    let colors = parts.colors.and_then(dom::parse);
    let quick_style = parts.quick_style.and_then(dom::parse);
    let model = model::DataModel::parse(&data)?;
    let nodes = tree::Builder::build(&layout, &model)?;
    let source = text::TextSource {
        data_xml: parts.data,
        minor_font: theme.minor_font,
        major_font: theme.major_font,
    };
    let texts: Vec<_> = nodes
        .iter()
        .map(|node| text::TextBlock::build(node, &model, &source))
        .collect();
    if texts.iter().flatten().any(|text| text.is_cut) {
        return None;
    }
    let frame = [frame_emu.0, frame_emu.1].map(|extent| extent as f64 / EMU_PER_MM);
    let mut solver = solve::Solver::new(nodes, &model, texts, frame);
    if !solver.solve() || hides_all_text(&solver, parts.data) {
        return None;
    }
    let styles = styles(parts, theme, colors.as_ref(), quick_style.as_ref());
    let drawing = emit::drawing(&solver, &styles, parts.data);
    let completed = cache::complete(&drawing, (&data, parts.data), &styles, frame_emu, false);
    Some(completed.unwrap_or(drawing))
}

/// Whether the shapes show nothing of what the diagram says, for want of a
/// text algorithm in its definition.
fn hides_all_text(solver: &solve::Solver<'_, '_>, data_xml: &str) -> bool {
    !(0..solver.nodes.len()).any(|index| solver.prints_text(index))
        && (solver.model.points.iter())
            .filter(|point| point.is_node() && point.depth > 0)
            .filter_map(|point| point.text)
            .flat_map(|text| text.children_named("p"))
            .flat_map(|paragraph| &paragraph.children)
            .flat_map(|run| run.children_named("t"))
            .any(|text| !text::text_content(text, data_xml).trim().is_empty())
}

/// A drawing PowerPoint cached, with what it adds to that when it prints, or
/// `None` when nothing is to be added.
pub(crate) fn complete_drawing(
    drawing: &str,
    parts: &DiagramParts<'_>,
    theme: &DiagramTheme<'_>,
    frame_emu: (i64, i64),
) -> Option<String> {
    if !parts.are_usable() || drawing.len() > MAX_PART_BYTES {
        return None;
    }
    let data = dom::parse(parts.data)?;
    let colors = parts.colors.and_then(dom::parse);
    let styles = styles(parts, theme, colors.as_ref(), None);
    cache::complete(drawing, (&data, parts.data), &styles, frame_emu, true)
}

fn styles<'a>(
    parts: &DiagramParts<'a>,
    theme: &DiagramTheme<'_>,
    colors: Option<&'a dom::Element>,
    quick_style: Option<&'a dom::Element>,
) -> style::Styles<'a> {
    style::Styles {
        colors: colors.zip(parts.colors),
        quick_style: quick_style.zip(parts.quick_style),
        theme: theme.colors.clone(),
    }
}
