//! The data table under a worksheet chart (`<c:dTable>`), laid out as Excel
//! on Windows prints it: a header row of category names, then a row per
//! series with its key, its name and its values, each column as wide as its
//! category's band.

use super::*;

/// How wide a word of a name that prints whole may be before it is broken, in
/// ems: more than an email address takes.
const WHOLE_WORD_EM: f64 = 25.0;
/// The largest share of the chart's height that its data table may take where
/// names print whole.
const WHOLE_TABLE_SHARE: f64 = 0.75;
/// Between the chart area's edge, or the band below, and the table: under a
/// vertical plot, and to its left.
const FOOT_PT: f64 = 5.0;
const SIDE_PT: f64 = 17.0;
/// What a series row and the header row take beyond their lines.
const ROW_PADDING_PT: f64 = 3.35;
const HEADER_PADDING_PT: f64 = 3.1;
/// What a header cell keeps clear of its text on a slide.
const SLIDE_HEADER_CLEARANCE_PT: f64 = 5.55;
/// How far from the table's edge a series name may end on a slide before it
/// wraps, as a share of the chart's width.
const SLIDE_NAME_SHARE: f64 = 0.375;
/// The header row's share of the height the series rows leave it on a slide.
const SLIDE_HEADER_SHARE: f64 = 0.5;
/// From a row's top to its text's ascent.
const ROW_LEAD_PT: f64 = 1.1;
/// From the table's edge to a name without a key, and from the longest name
/// to the plot.
const NAME_LEAD_PT: f64 = 1.9;
const NAME_TRAIL_PT: f64 = 2.7;
/// From the table's edge to a key: a square's, which grows with the text, and
/// a line's.
const SQUARE_LEAD: (f64, f64) = (0.8, 0.27);
const LINE_LEAD_PT: f64 = 3.0;
/// A bar chart's value labels keep this much more off the table.
const UNDER_LABELS_PT: f64 = 1.0;

struct Row<'a> {
    series: usize,
    /// The series' legend entry, for its key and name.
    legend: Legend<'a>,
    /// Its name's lines, where it takes several.
    name: Vec<String>,
}

pub(super) struct DataTable<'a> {
    table: crate::ir::ChartDataTable,
    face: Face<'a>,
    /// Bar charts keep their category labels, and list the last series first.
    under_bars: bool,
    rows: Vec<Row<'a>>,
    /// The header row's cells, each in its lines.
    header: Vec<Vec<String>>,
    key_lead: f64,
    absent_is_true: bool,
    /// The chart's height, on a slide.
    frame_h: Option<f64>,
    /// The most the table may take under the plot, and how far its lines are
    /// pushed together to keep to that where names print whole.
    most_h: f64,
    squeeze: f64,
}

/// `chart` with its legend naming every series, in the table's own text.
pub(super) fn legend_chart(chart: &Chart) -> Option<Chart> {
    let table: crate::ir::ChartDataTable = chart.data_table?;
    let mut posed: Chart = chart.clone();
    posed.has_legend = true;
    posed.vary_colors = false;
    posed.legend_position = LegendPosition::Bottom;
    posed.axis_details.legend_origin = None;
    posed.legend_text_style = table.text_style;
    for series in &mut posed.series {
        series.legend_hidden = false;
    }
    Some(posed)
}

impl<'a> DataTable<'a> {
    /// The table of `posed`, made by [`legend_chart`].
    pub(super) fn new(posed: &'a Chart, frame: (f64, f64)) -> Option<Self> {
        let table: crate::ir::ChartDataTable = posed.data_table?;
        let face = Face::new(
            part_face(posed, &posed.axis_details.typefaces.data_table),
            posed
                .text_style
                .resolved_bold(table.text_style)
                .unwrap_or(false),
            chart_axis_text_pt(posed, table.text_style),
        );
        let under_bars: bool = matches!(posed.chart_type, ChartType::Bar);
        let mut rows: Vec<Row> = series_legend_items(posed)
            .into_iter()
            .filter_map(|item| {
                Some(Row {
                    series: item.series,
                    legend: Legend::new(posed, vec![item], frame)?,
                    name: Vec::new(),
                })
            })
            .collect();
        if under_bars {
            rows.reverse();
        } else {
            // Stacked series are listed as they stand: the last on top.
            let stack = |row: &Row| {
                let series: &crate::ir::ChartSeries = &posed.series[row.series];
                match &series.drawn {
                    None => stacks(posed, series).then_some(false),
                    Some(drawn) => (drawn.shares
                        || posed.grouping != ChartGrouping::PercentStacked)
                        .then_some(true),
                }
            };
            rows.chunk_by_mut(|one, next| stack(one).is_some() && stack(one) == stack(next))
                .for_each(<[Row]>::reverse);
        }
        // One line key makes room for a line in every row.
        let wide: Option<(f64, f64)> = rows
            .iter()
            .find(|row| row.legend.wide_keys)
            .map(|row| (row.legend.key_w, row.legend.key_gap));
        let key_lead: f64 = if wide.is_some() {
            LINE_LEAD_PT
        } else {
            SQUARE_LEAD.0 + SQUARE_LEAD.1 * face.size
        };
        for row in &mut rows {
            row.legend.face = face;
            if let Some((key_w, key_gap)) = wide {
                (row.legend.key_w, row.legend.key_gap) = (key_w, key_gap);
            }
        }
        let mut table = DataTable {
            frame_h: posed.axis_details.on_slide.then_some(frame.1),
            most_h: WHOLE_TABLE_SHARE * frame.1,
            squeeze: 1.0,
            table,
            face,
            under_bars,
            rows,
            header: Vec::new(),
            key_lead,
            absent_is_true: posed.axis_details.absent_is_true,
        };
        if posed.axis_details.on_slide {
            let room: f64 = (SLIDE_NAME_SHARE * frame.0 - table.name_x()).max(face.size);
            for row in &mut table.rows {
                let entry: &mut LegendEntry = &mut row.legend.entries[0];
                let lines: Vec<String> = flowed_lines(&entry.name, room, &face);
                // The table draws a name of several lines itself, centred.
                if lines.len() > 1 {
                    entry.lines.clear();
                    row.name = lines;
                }
            }
        }
        Some(table)
    }

    /// What a switch says, or the reading of one left out.
    fn draws(&self, switch: Option<bool>) -> bool {
        switch.unwrap_or(self.absent_is_true)
    }

    /// From the table's edge to the names.
    fn name_x(&self) -> f64 {
        match self.rows.first() {
            Some(row) if self.draws(self.table.keys) => {
                self.key_lead + row.legend.key_w + row.legend.key_gap
            }
            _ => NAME_LEAD_PT,
        }
    }

    /// The width of the names' column.
    fn name_w(&self) -> f64 {
        let widest: f64 = self
            .rows
            .iter()
            .map(|row| {
                let lines: &[String] = &row.legend.entries[0].lines;
                self.face.widest(lines).max(self.face.widest(&row.name))
            })
            .fold(0.0, f64::max);
        self.name_x() + widest + NAME_TRAIL_PT
    }

    /// The least band left of the plot that holds the names.
    pub(super) fn left_band(&self) -> f64 {
        let edge: f64 = if self.under_bars {
            PLOT_INSET_PT
        } else {
            SIDE_PT
        };
        edge + self.name_w()
    }

    /// Break the category names into columns `band` wide.
    pub(super) fn set_header(&mut self, chart: &Chart, band: f64) {
        // PowerPoint cuts names that would take more than half of what the
        // series leave.
        let most: Option<usize> = self.frame_h.map(|height| {
            let free: f64 = height - self.rows.len() as f64 * self.row_h();
            (SLIDE_HEADER_SHARE * free / self.face.line).max(1.0) as usize
        });
        self.header = chart
            .categories
            .iter()
            .map(|category| {
                if let Some(most) = most {
                    return name_lines(
                        chart,
                        &formatted_category_axis_label(chart, category),
                        {
                            let room: f64 = band - SLIDE_HEADER_CLEARANCE_PT;
                            (
                                room.max(self.face.size / 2.0),
                                (1.5 * band).max(WHOLE_WORD_EM * self.face.size),
                            )
                        },
                        most,
                        &self.face,
                    );
                }
                let name: String = formatted_category_axis_label(chart, category);
                if chart.axis_details.whole_names {
                    let room: f64 = (band - NAME_LEAD_PT).max(self.face.size / 2.0);
                    let widest: f64 = (1.5 * band).max(WHOLE_WORD_EM * self.face.size);
                    return name_lines(chart, &name, (room, widest), usize::MAX, &self.face);
                }
                broken_lines(&name, band - NAME_LEAD_PT, &self.face)
            })
            .collect();
        if chart.axis_details.whole_names {
            let taken: f64 = self.header_h() + self.rows_h();
            self.squeeze = (self.squeeze * self.most_h / taken).min(1.0);
        }
    }

    /// From one line of a name to the next.
    fn pitch(&self) -> f64 {
        self.face.line * self.squeeze
    }

    fn row_h(&self) -> f64 {
        (self.face.ascent + self.face.descent + ROW_PADDING_PT) * self.squeeze
    }

    /// The height of one series' row, which its name's lines raise.
    fn height_of(&self, row: &Row) -> f64 {
        self.row_h() + row.name.len().saturating_sub(1) as f64 * self.pitch()
    }

    fn rows_h(&self) -> f64 {
        self.rows.iter().map(|row| self.height_of(row)).sum()
    }

    fn header_h(&self) -> f64 {
        let lines: usize = self.header.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let padding: f64 = if self.under_bars {
            0.0
        } else {
            HEADER_PADDING_PT
        };
        (self.face.ascent + self.face.descent + padding) * self.squeeze
            + (lines - 1) as f64 * self.pitch()
    }

    /// The band under the plot that holds the table and, for a bar chart, the
    /// value labels' `labels_band` above it.
    pub(super) fn foot_band(&self, labels_band: f64) -> f64 {
        let table: f64 = self.header_h() + self.rows_h();
        if self.under_bars {
            labels_band + UNDER_LABELS_PT + table + PLOT_INSET_PT
        } else {
            table + FOOT_PT
        }
    }

    pub(super) fn write(&self, out: &mut String, chart: &Chart, plot: Plot, labels_band: f64) {
        let face: &Face = &self.face;
        let attrs: String = with_part_face(
            chart_axis_text_attrs(chart, self.table.text_style),
            chart,
            &chart.axis_details.typefaces.data_table,
        );
        let top: f64 = if self.under_bars {
            plot.bottom() + labels_band + UNDER_LABELS_PT
        } else {
            plot.bottom()
        };
        let left: f64 = plot.x - self.name_w();
        let band: f64 = plot.w / self.header.len().max(1) as f64;
        let body: f64 = top + self.header_h();
        let foot: f64 = body + self.rows_h();
        let first: f64 = if self.under_bars {
            face.ascent
        } else {
            face.ascent + ROW_LEAD_PT
        };
        let centre = |column: usize| plot.x + (column as f64 + 0.5) * band;
        let set = |out: &mut String, at: (f64, f64), anchor: Anchor, text: &str| {
            write_text(
                out,
                at,
                anchor,
                face.width(text),
                face.size,
                &attrs,
                &escape_typst(text),
            );
        };
        let tallest: usize = self.header.iter().map(Vec::len).max().unwrap_or(0);
        for (column, lines) in self.header.iter().enumerate() {
            // PowerPoint centres the shorter names on the tallest.
            let drop: f64 = if self.frame_h.is_some() {
                (tallest - lines.len()) as f64 * self.pitch() / 2.0
            } else {
                0.0
            };
            for (number, line) in lines.iter().enumerate() {
                let y: f64 = top + first + drop + number as f64 * self.pitch();
                set(out, (centre(column), y), Anchor::Center, line);
            }
        }
        let mut row_tops: Vec<f64> = Vec::with_capacity(self.rows.len());
        let mut row_top: f64 = body;
        for row in &self.rows {
            row_tops.push(row_top);
            let baseline: f64 = row_top + face.ascent + ROW_LEAD_PT;
            row_top += self.height_of(row);
            let entry: &LegendEntry = &row.legend.entries[0];
            if self.draws(self.table.keys) {
                row.legend.write_entry(
                    out,
                    chart,
                    entry,
                    (left + self.key_lead, baseline),
                    self.pitch(),
                    &attrs,
                );
            } else if row.name.is_empty() {
                set(
                    out,
                    (left + NAME_LEAD_PT, baseline),
                    Anchor::Left,
                    &entry.name,
                );
            }
            let name_middle: f64 = left + self.name_x() + face.widest(&row.name) / 2.0;
            for (number, line) in row.name.iter().enumerate() {
                let y: f64 = baseline + number as f64 * self.pitch();
                set(out, (name_middle, y), Anchor::Center, line);
            }
            let baseline: f64 = baseline + (self.height_of(row) - self.row_h()) / 2.0;
            let series: &crate::ir::ChartSeries = &chart.series[row.series];
            for column in 0..self.header.len() {
                if let Some(value) = series.value_at_point(column) {
                    let text: String =
                        chart_data_label_text(value, series.number_format.as_deref());
                    set(out, (centre(column), baseline), Anchor::Center, &text);
                }
            }
        }
        let Some(stroke) = chart_chrome_stroke(self.table.line) else {
            return;
        };
        let right: f64 = plot.right();
        if self.draws(self.table.outline) {
            write_rule(out, (plot.x, top), (right, top), &stroke);
            write_rule(out, (left, body), (right, body), &stroke);
            write_rule(out, (left, foot), (right, foot), &stroke);
            write_rule(out, (left, body), (left, foot), &stroke);
            write_rule(out, (plot.x, top), (plot.x, foot), &stroke);
            write_rule(out, (right, top), (right, foot), &stroke);
        }
        if self.draws(self.table.horizontal_borders) {
            let from: usize = usize::from(self.draws(self.table.outline));
            for y in row_tops.iter().skip(from) {
                write_rule(out, (left, *y), (right, *y), &stroke);
            }
        }
        if self.draws(self.table.vertical_borders) {
            for column in 1..self.header.len() {
                let x: f64 = plot.x + column as f64 * band;
                write_rule(out, (x, top), (x, foot), &stroke);
            }
        }
    }
}
