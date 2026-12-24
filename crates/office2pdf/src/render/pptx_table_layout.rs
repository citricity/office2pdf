//! PowerPoint's layout of a slide's table.
//!
//! The rules, measured on tables exported by PowerPoint 16 for Windows:
//!
//! - Columns are as wide as `a:gridCol` says, whatever the graphic frame's
//!   size. A row is as high as `a:tr` says or its highest text and margins;
//!   a cell spanning rows grows the last of them.
//! - A cell's text is laid out like a text box's (see `pptx_text_layout.rs`).
//!   Turned text wraps at the row height and never grows the row.
//! - Fills are painted first, then the inner lines, vertical before
//!   horizontal, then the outline. Lines are centred on the grid.

use std::fmt::Write;

use super::pptx_text_layout::{Styles, anchor_code, number, paragraphs_source};
use super::shapes::{write_gradient_fill, write_pattern_fill};
use super::*;
use crate::ir::{PowerPointTable, PowerPointTableCell, PowerPointTableLine};

const LAYOUT_FUNCTION: &str = include_str!("pptx_table_layout.typ");

pub(super) fn write_layout_function(out: &mut String) {
    out.push_str(LAYOUT_FUNCTION);
}

fn paint(color: &Color, alpha: Option<f64>) -> String {
    match alpha.filter(|alpha| alpha.is_finite() && *alpha < 1.0) {
        Some(alpha) => rgb_with_alpha(color, (alpha.max(0.0) * 255.0).round() as u8),
        None => rgb(color),
    }
}

fn numbers(values: &[f64]) -> String {
    values
        .iter()
        .map(|value| format!("{},", number(value.max(0.0))))
        .collect()
}

/// Write `table` at the top left corner of its frame. Returns whether it did:
/// a table with a text the layout cannot set is left to the caller.
pub(super) fn write_table(out: &mut String, table: &PowerPointTable, ctx: &mut GenCtx) -> bool {
    let mut styles = Styles::new(ctx);
    let mut cells = String::new();
    for cell in &table.cells {
        if write_cell(&mut cells, cell, table, &mut styles).is_none() {
            return false;
        }
    }
    let mut lines = String::new();
    for line in &table.lines {
        write_line(&mut lines, line);
    }
    let _ = writeln!(
        out,
        "#o2p-pptx-table(({}), ({}), ({}), {}, ({cells}), ({lines}))",
        styles.source,
        numbers(&table.column_widths),
        numbers(&table.row_heights),
        table
            .background
            .as_ref()
            .map_or("none".to_string(), |(color, alpha)| paint(color, *alpha)),
    );
    true
}

fn write_cell(
    out: &mut String,
    cell: &PowerPointTableCell,
    table: &PowerPointTable,
    styles: &mut Styles<'_>,
) -> Option<()> {
    let text = &cell.text;
    let body = text.powerpoint.as_deref()?;
    let paragraphs = paragraphs_source(text, body, styles)?;
    let width: f64 = table
        .column_widths
        .get(cell.column..cell.column + cell.column_span)?
        .iter()
        .sum();
    let turn = match text.text_rotation_deg {
        Some(turn) if (turn - 90.0).abs() < 1.0 => 90,
        Some(turn) if (turn - 270.0).abs() < 1.0 => 270,
        _ => 0,
    };
    let fill = match (&cell.gradient_fill, &cell.pattern_fill) {
        (Some(gradient), _) => {
            let mut source = String::new();
            write_gradient_fill(&mut source, gradient, None);
            source
        }
        (None, Some(pattern)) => {
            let mut source = String::new();
            write_pattern_fill(&mut source, pattern);
            source
        }
        (None, None) => cell
            .fill
            .as_ref()
            .map_or("none".to_string(), |color| paint(color, cell.fill_alpha)),
    };
    let picture = cell
        .picture_fill
        .as_deref()
        .map_or("none".to_string(), |image| {
            let part = image.fill_rect.unwrap_or_default();
            let share = |value: f64| number(value * 100.0);
            format!(
                "(path: \"{}\", x: {}%, y: {}%, w: {}%, h: {}%)",
                styles.add_image(image),
                share(part.left),
                share(part.top),
                share((1.0 - part.left - part.right).max(0.0)),
                share((1.0 - part.top - part.bottom).max(0.0)),
            )
        });
    let padding = &text.padding;
    let _ = writeln!(
        out,
        "(row: {}, col: {}, rows: {}, cols: {}, w: {}, left: {}, top: {}, pad: {}, anchor: {}, \
         center: {}, wrap: {}, turn: {turn}, fill: {}, picture: {picture}, \
         paras: ({paragraphs})),",
        cell.row,
        cell.column,
        cell.row_span,
        cell.column_span,
        number((width - padding.left - padding.right).max(0.0)),
        number(padding.left),
        number(padding.top),
        number(padding.top + padding.bottom),
        anchor_code(text.vertical_align),
        body.anchor_center,
        !text.no_wrap,
        if fill.is_empty() { "none" } else { &fill },
    );
    Some(())
}

fn write_line(out: &mut String, line: &PowerPointTableLine) {
    let side = &line.side;
    if side.width <= 0.0 {
        return;
    }
    let double = side.style == BorderLineStyle::Double;
    let width = if double { side.width / 3.0 } else { side.width };
    let dash = match drawingml_dash_array_pt(side.style, side.width) {
        Some(pattern) => format!(
            "({})",
            pattern
                .iter()
                .map(|length| format!("{}pt,", number(*length)))
                .collect::<String>()
        ),
        None => "none".to_string(),
    };
    let _ = writeln!(
        out,
        "({}, {}, {}, {}, {}, {}, {double}, {}, (paint: {}, thickness: {}pt, dash: {dash})),",
        line.vertical,
        line.index,
        line.from,
        line.to,
        number(line.extends_before_pt),
        number(line.extends_after_pt),
        number(side.width),
        rgb(&side.color),
        number(width),
    );
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "pptx_table_layout_tests.rs"]
mod tests;
