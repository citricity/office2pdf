//! A chart's data table (`<c:dTable>`): the grid Excel prints under a column
//! or line plot, a header row of category names in place of the category
//! axis labels, then one row per series with its legend key, its name and its
//! value in every category's column.

use super::*;
use crate::ir::ChartDataTable;

/// A table row's height, as a multiple of its text size (Excel: 13.2pt rows
/// at 8.28pt text).
const ROW_EM: f64 = 1.6;
/// The key column: its left inset, the key's width and the gap after it.
const KEY_INSET_PT: f64 = 2.9;
const LINE_KEY_W_PT: f64 = 17.7;
const BOX_KEY_W_PT: f64 = 5.0;
const KEY_GAP_PT: f64 = 2.0;
/// The space after the longest series name.
const NAME_TRAIL_PT: f64 = 6.5;
/// Excel's table rules.
const RULE: &str = "0.75pt + rgb(217, 217, 217)";

/// Where the table goes and how big it is.
pub(super) struct DataTableLayout {
    pub(super) table: ChartDataTable,
    pub(super) text_pt: f64,
    pub(super) row_h: f64,
    /// The width of the name column, left of the plot.
    pub(super) name_w: f64,
    /// The whole table's height: the header row and one row per series.
    pub(super) height: f64,
    /// Whether the keys are line keys (a line plot) or boxes.
    line_keys: bool,
}

/// The table's layout for `chart`, or `None` when it has none.
pub(super) fn data_table_layout(chart: &Chart, line_keys: bool) -> Option<DataTableLayout> {
    let table = chart.data_table?;
    let text_pt: f64 = chart_axis_text_pt(chart, chart.category_axis_text_style);
    let row_h: f64 = text_pt * ROW_EM;
    let names: Vec<String> = table_series(chart).map(|(_, name, _)| name).collect();
    let widest: f64 = names
        .iter()
        .map(|name| name.chars().count() as f64 * text_pt * 0.52)
        .fold(0.0, f64::max);
    let key_w: f64 = if !table.keys.unwrap_or(false) {
        0.0
    } else if line_keys {
        LINE_KEY_W_PT
    } else {
        BOX_KEY_W_PT
    };
    Some(DataTableLayout {
        table,
        text_pt,
        row_h,
        name_w: KEY_INSET_PT + key_w + KEY_GAP_PT + widest + NAME_TRAIL_PT,
        height: row_h * (names.len() + 1) as f64,
        line_keys,
    })
}

/// The series the table lists: index, printed name, series.
fn table_series(chart: &Chart) -> impl Iterator<Item = (usize, String, &crate::ir::ChartSeries)> {
    chart.series.iter().enumerate().map(|(index, series)| {
        (
            index,
            series
                .name
                .clone()
                .unwrap_or_else(|| default_series_name(chart, index)),
            series,
        )
    })
}

/// Where a plot laid out without category labels goes once the table takes
/// the bottom of it and its name column the left: `(x, width, height)`.
pub(super) fn plot_beside_table(
    layout: &DataTableLayout,
    (plot_x, plot_w, plot_h): (f64, f64, f64),
) -> (f64, f64, f64) {
    let shift: f64 = (layout.name_w - plot_x).max(0.0);
    (
        plot_x + shift,
        (plot_w - shift).max(MIN_PLOT_PT),
        (plot_h - layout.height).max(MIN_PLOT_PT),
    )
}

/// Draw the table with its top edge on the plot's bottom edge `top`.
pub(super) fn write_data_table(
    out: &mut String,
    chart: &Chart,
    layout: &DataTableLayout,
    plot_x: f64,
    plot_w: f64,
    top: f64,
) {
    let columns: usize = chart.categories.len().max(1);
    let band: f64 = plot_w / columns as f64;
    let left: f64 = plot_x - layout.name_w;
    let right: f64 = plot_x + plot_w;
    let bottom: f64 = top + layout.height;
    let size: String = format_f64(layout.text_pt);
    let attrs: String = chart_axis_text_attrs(chart, chart.category_axis_text_style);
    let line = |out: &mut String, x0: f64, y0: f64, x1: f64, y1: f64| {
        let _ = writeln!(
            out,
            "#place(top + left, line(start: ({}pt, {}pt), end: ({}pt, {}pt), stroke: {RULE}))",
            format_f64(x0),
            format_f64(y0),
            format_f64(x1),
            format_f64(y1),
        );
    };
    let cell = |out: &mut String, x: f64, y: f64, w: f64, text: &str, align: &str| {
        let _ = writeln!(
            out,
            "#place(top + left, dx: {}pt, dy: {}pt, box(width: {}pt, height: {}pt)[#align({align} + horizon)[#text(size: {size}pt{attrs})[{}]]])",
            format_f64(x),
            format_f64(y),
            format_f64(w),
            format_f64(layout.row_h),
            escape_typst(text),
        );
    };

    // The header row: category names over their columns.
    for (index, category) in chart.categories.iter().enumerate() {
        let label: String = chart_category_table_label(chart, category);
        chart_comments::begin(out, Role::Category, &label);
        cell(
            out,
            plot_x + index as f64 * band,
            top,
            band,
            &label,
            "center",
        );
        chart_comments::end(out);
    }
    // One row per series.
    for (row, (index, name, series)) in table_series(chart).enumerate() {
        let y: f64 = top + layout.row_h * (row + 1) as f64;
        let mut name_x: f64 = left + KEY_INSET_PT;
        if layout.table.keys.unwrap_or(false) {
            let color: String = series_color(series, index, 0, &chart.theme_accent_colors);
            let centre_y: f64 = y + layout.row_h / 2.0;
            if layout.line_keys {
                let _ = writeln!(
                    out,
                    "#place(top + left, line(start: ({}pt, {}pt), end: ({}pt, {}pt), stroke: 2pt + {color}))",
                    format_f64(name_x),
                    format_f64(centre_y),
                    format_f64(name_x + LINE_KEY_W_PT),
                    format_f64(centre_y),
                );
                name_x += LINE_KEY_W_PT;
            } else {
                let _ = writeln!(
                    out,
                    "#place(top + left, dx: {}pt, dy: {}pt, rect(width: {}pt, height: {}pt, fill: {color}, stroke: none))",
                    format_f64(name_x),
                    format_f64(centre_y - BOX_KEY_W_PT / 2.0),
                    format_f64(BOX_KEY_W_PT),
                    format_f64(BOX_KEY_W_PT),
                );
                name_x += BOX_KEY_W_PT;
            }
            name_x += KEY_GAP_PT;
        }
        chart_comments::begin(out, Role::Series, &name);
        cell(out, name_x, y, plot_x - name_x, &name, "left");
        chart_comments::end(out);
        for column in 0..chart.categories.len() {
            let Some(value) = series.value_at_point(column) else {
                continue;
            };
            let text: String = chart_data_label_text(value, series_label_number_format(series));
            cell(out, plot_x + column as f64 * band, y, band, &text, "center");
        }
    }

    // The rules: under the header and between rows, between columns, and
    // round the series rows.
    let rows: usize = table_series(chart).count();
    if layout.table.horizontal_borders.unwrap_or(false) {
        line(out, plot_x, top, right, top);
        for row in 1..=rows {
            let y = top + layout.row_h * row as f64;
            line(out, left, y, right, y);
        }
    }
    if layout.table.vertical_borders.unwrap_or(false) {
        for column in 0..=columns {
            let x = plot_x + column as f64 * band;
            line(out, x, top, x, bottom);
        }
    }
    if layout.table.outline.unwrap_or(false) {
        let first_row = top + layout.row_h;
        line(out, left, first_row, left, bottom);
        line(out, left, bottom, right, bottom);
        line(out, right, top, right, bottom);
        line(out, left, first_row, plot_x, first_row);
    }
}

/// A category as the header row prints it: through the category axis'
/// number format, like the axis label it replaces.
fn chart_category_table_label(chart: &Chart, category: &str) -> String {
    formatted_category_axis_label(chart, category)
}
