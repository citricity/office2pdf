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
//!   horizontal, then the outline, then the cells' diagonals. Lines are
//!   centred on the grid.
//! - Each fill and line casts the table's shadow on its own; the text casts
//!   none. A shadow that is neither blurred nor transparent is drawn in shapes,
//!   any other as a bitmap, in which PowerPoint swaps red and blue.

use std::fmt::Write;

use super::pptx_text_layout::{Styles, anchor_code, number, paragraphs_source};
use super::shapes::{shadow_blur_sigma, write_gradient_fill, write_pattern_fill};
use super::*;
use crate::ir::{
    PowerPointTable, PowerPointTableCell, PowerPointTableFill, PowerPointTableLine,
    PowerPointTableShadow,
};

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
    let background = fill_source(&table.background, &mut styles);
    let shadow = table
        .shadow
        .as_ref()
        .map_or("none".to_string(), shadow_source);
    let _ = writeln!(
        out,
        "#o2p-pptx-table(({}), ({}), ({}), ({background}), {shadow}, ({cells}), ({lines}))",
        styles.source,
        numbers(&table.column_widths),
        numbers(&table.row_heights),
    );
    true
}

/// The fill as the entries `fill`, `picture` and `alpha` of a dictionary.
fn fill_source(fill: &PowerPointTableFill, styles: &mut Styles<'_>) -> String {
    let mut source = String::new();
    match (&fill.gradient, &fill.pattern, &fill.color) {
        (Some(gradient), ..) => write_gradient_fill(&mut source, gradient, fill.alpha),
        (None, Some(pattern), _) => write_pattern_fill(&mut source, pattern),
        (None, None, Some(color)) => source = paint(color, fill.alpha),
        (None, None, None) => {}
    }
    if source.is_empty() {
        source.push_str("none");
    }
    let picture = fill.picture.as_deref().map_or("none".to_string(), |image| {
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
    format!(
        "fill: {source}, picture: {picture}, alpha: {}",
        opacity(fill.alpha)
    )
}

fn opacity(alpha: Option<f64>) -> String {
    let alpha = alpha.filter(|alpha| alpha.is_finite()).unwrap_or(1.0);
    number(alpha.clamp(0.0, 1.0))
}

fn shadow_source(cast: &PowerPointTableShadow) -> String {
    let shadow = &cast.shadow;
    let angle = shadow.direction.to_radians();
    let Color { r, g, b } = cast.picture_color;
    format!(
        "(dx: {}, dy: {}, sx: {}, sy: {}, ax: {}, ay: {}, sigma: {}, alpha: {}, paint: {}, \
         soft: \"#{r:02x}{g:02x}{b:02x}\")",
        number(shadow.distance * angle.cos()),
        number(shadow.distance * angle.sin()),
        number(cast.scale.0),
        number(cast.scale.1),
        number(cast.anchor.0),
        number(cast.anchor.1),
        number(shadow_blur_sigma(shadow)),
        opacity(Some(shadow.opacity)),
        rgb(&shadow.color),
    )
}

fn write_cell(
    out: &mut String,
    cell: &PowerPointTableCell,
    table: &PowerPointTable,
    styles: &mut Styles<'_>,
) -> Option<()> {
    let text = &cell.text;
    let body = text.powerpoint.as_deref()?;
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
    // How long the lines of a turned cell are, its row says.
    let line_width = if turn == 0 {
        width - text.padding.left - text.padding.right
    } else {
        f64::INFINITY
    };
    let paragraphs = paragraphs_source(text, body, line_width, styles)?;
    let fill = fill_source(&cell.fill, styles);
    let padding = &text.padding;
    let diagonals: String = cell
        .diagonals
        .iter()
        .enumerate()
        .filter_map(|(at, line)| line.as_ref().map(|line| (at == 1, line)))
        .filter(|(_, (side, _))| side.width > 0.0)
        .map(|(rises, (side, alpha))| format!("({rises}, {}),", stroke_source(side, *alpha)))
        .collect();
    let _ = writeln!(
        out,
        "(row: {}, col: {}, rows: {}, cols: {}, w: {}, left: {}, top: {}, pad: {}, anchor: {}, \
         center: {}, wrap: {}, turn: {turn}, {fill}, \
         diagonals: ({diagonals}), paras: ({paragraphs})),",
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
    );
    Some(())
}

fn write_line(out: &mut String, line: &PowerPointTableLine) {
    let side = &line.side;
    if side.width <= 0.0 {
        return;
    }
    let double = side.style == BorderLineStyle::Double;
    let _ = writeln!(
        out,
        "({}, {}, {}, {}, {}, {}, {double}, {}, {}, {}),",
        line.vertical,
        line.index,
        line.from,
        line.to,
        number(line.extends_before_pt),
        number(line.extends_after_pt),
        number(side.width),
        stroke_source(side, line.alpha),
        opacity(line.alpha),
    );
}

/// A line as a Typst stroke; a double one as either of its two lines.
fn stroke_source(side: &BorderSide, alpha: Option<f64>) -> String {
    let double = side.style == BorderLineStyle::Double;
    let width = if double { side.width / 3.0 } else { side.width };
    let dash = match drawingml_dash_array_pt(side.style, side.width) {
        Some(pattern) => format!(
            "({})",
            super::fmt::capped_dash_array(&pattern, side.width, side.cap)
                .map(|length| format!("{}pt,", number(length)))
                .collect::<String>()
        ),
        None => "none".to_string(),
    };
    let cap = match side.cap {
        LineCap::Flat => "butt",
        LineCap::Round => "round",
        LineCap::Square => "square",
    };
    format!(
        "(paint: {}, thickness: {}pt, dash: {dash}, cap: \"{cap}\")",
        paint(&side.color, alpha),
        number(width),
    )
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "pptx_table_layout_tests.rs"]
mod tests;
