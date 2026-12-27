//! Worksheet charts on axes, laid out as Excel on Windows prints them.
//!
//! The renderers in the parent module are calibrated on Excel for Mac and
//! PowerPoint. Excel on Windows places the same chart by one set of rules for
//! every family that plots on axes: a fixed inset round the plot, tick labels
//! seated by their face's window metrics, and title and legend bands that
//! follow their text size. Nothing is moved to whole points.
//!
//! All coordinates here are the chart frame's own, in unscaled points. The
//! face metrics are the window ascent `a`, the window descent `d` and the
//! leaded line height, in ems.

use super::*;

#[path = "typst_gen_chart_excel_analysis.rs"]
mod analysis;
#[path = "typst_gen_chart_excel_bubble.rs"]
mod bubble;
#[path = "typst_gen_chart_excel_ex.rs"]
pub(super) mod ex;
#[path = "typst_gen_chart_excel_labels.rs"]
mod labels;
#[path = "typst_gen_chart_excel_levels.rs"]
mod levels;
#[path = "typst_gen_chart_excel_look.rs"]
mod look;
#[path = "typst_gen_chart_excel_pie.rs"]
mod pie;
#[path = "typst_gen_chart_excel_radar.rs"]
mod radar;
#[path = "typst_gen_chart_excel_rich.rs"]
mod rich;
#[path = "typst_gen_chart_excel_table.rs"]
mod table;
#[path = "typst_gen_chart_excel_3d.rs"]
mod three_d;

use crate::ir::{ChartAxisCrossing, ChartLine, ChartTextStyle, ChartTitleTurn, ChartValueAxisRole};

/// Clear space between the plot and the chart area's edge, or the band of
/// whatever stands between them, on a side without tick labels.
const PLOT_INSET_PT: f64 = 11.0;
/// How far labels beside a vertical axis sit above their tick's middle.
const SIDE_LABEL_LIFT_PT: f64 = 0.5;
/// Clear space between a tick label and the chart area's edge.
const LABEL_EDGE_PT: f64 = 6.5;
/// What a title's band takes beyond its lines.
const TITLE_BAND_PT: f64 = 9.0;
/// The chart title's size where the file states none.
const TITLE_PT: f64 = 18.0;
/// The chart title's first line starts this far below the chart area's top.
const TITLE_TOP_PT: f64 = 7.55;
/// From the corner a title states to its text's left and top.
const STATED_TITLE_INSET_PT: (f64, f64) = (2.9, 1.5);
/// The chart title's size over a chart text size that is stated.
const TITLE_SCALE: f64 = 1.2;
/// A left axis title's line starts this far right of its band's edge.
const LEFT_TITLE_LEAD_PT: f64 = 15.0;
/// The same on a slide.
const SLIDE_LEFT_TITLE_LEAD_PT: f64 = 12.55;
/// A right axis title's descent ends this far left of its band's edge.
const RIGHT_TITLE_TRAIL_PT: f64 = 9.9;
/// A bottom axis title's descent ends this far above its band's edge.
const BOTTOM_TITLE_TRAIL_PT: f64 = 12.5;
/// The label of a horizontal axis' display unit, read upwards, stands this far
/// short of the plot's right edge and starts this far above its band's foot.
const UNIT_LABEL_TRAIL_PT: f64 = 5.1;
const UNIT_LABEL_FOOT_PT: f64 = 6.1;
/// Longest line of a chart or axis title, as a share of the chart's extent.
const TITLE_WRAP_SHARE: f64 = 0.8;
/// What a chart title's or a data label's box takes beside its text.
const TITLE_PADDING_PT: f64 = 5.8;
/// What a legend row's band takes beyond its line.
const LEGEND_ROW_BAND_PT: f64 = 12.0;
/// A bottom legend's descent ends this far above the chart area's edge.
const LEGEND_ROW_TRAIL_PT: f64 = 9.4;
/// A top legend's first line starts this far below the title's band.
const LEGEND_ROW_LEAD_PT: f64 = 8.6;
/// The widest a side legend grows, as a share of the chart.
const SIDE_LEGEND_SHARE: f64 = 0.345;
/// What the names of a legend beside a slide's plot have on top of that.
const SLIDE_SIDE_LEGEND_ROOM_PT: f64 = 1.5;
/// The column a legend's line sample stands in the middle of; a square's is
/// twice its side.
const LEGEND_LINE_CELL_PT: f64 = 24.0;
/// How far right of the middle of its column a key stands.
const LEGEND_KEY_SHIFT_PT: f64 = 0.75;
/// A legend above or below the plot is this much wider than its entries, which
/// it spreads evenly, but no wider than this share of the chart.
const LEGEND_ROW_STRETCH: f64 = 1.2;
const LEGEND_ROW_SHARE: f64 = 0.9;
/// What a row takes on top of its pitch where PowerPoint counts how many rows
/// a legend may have.
const LEGEND_CUT_ROW_PT: f64 = 0.55;
/// What the columns of a legend of several rows leave of that width at least.
const LEGEND_GRID_SPARE_PT: f64 = 1.0;
/// How much nearer the chart area's edge a legend of several rows ends.
const LEGEND_GRID_DROP_PT: f64 = 1.5;
/// In a box the file states: what an entry takes beyond its key and name, and
/// on top of that beside the plot; from a column's middle, and from a gap in
/// a lone row, to a key; and the least height of a row, over the text size.
const BOX_ENTRY_SPACE_PT: f64 = 3.15;
const BOX_SIDE_ENTRY_SPACE_PT: f64 = 3.0;
const BOX_COLUMN_LEAD_PT: f64 = 2.7;
const BOX_ROW_LEAD_PT: f64 = 4.2;
const BOX_ROW_SHARE: f64 = 1.04;
/// How much of its height each further line of a name adds to that: 14pt names
/// of two lines keep rows 30pt high, not 29.7pt.
const BOX_LOWER_LINE_SHARE: f64 = 0.9;
/// Where a legend starts of which the file states only the corner.
const STATED_COLUMN_LEAD_PT: f64 = 5.0;
const STATED_ROW_LIFT_PT: f64 = 0.6;
/// Between the plot and a side legend's keys: squares, then line samples.
const SIDE_LEGEND_LEAD_PT: (f64, f64) = (16.0, 15.6);
/// How a side legend's lead follows its text size, per point beyond 10pt.
const SIDE_LEGEND_LEAD_SLOPE: f64 = 0.3;
/// A legend in the top right corner takes this much off the plot's foot.
const TOP_RIGHT_LEGEND_FOOT_PT: f64 = 6.0;
/// Between a side legend's widest entry and the chart area's edge.
const SIDE_LEGEND_TRAIL_PT: f64 = 10.1;
/// From the chart area's edge to a left legend's entries.
const SIDE_LEGEND_EDGE_PT: f64 = 7.5;
/// What a side legend's row takes beyond its line.
const SIDE_LEGEND_ROW_PT: f64 = 5.9;
/// A square legend key's side, as a share of the text's window height.
const LEGEND_SQUARE_SHARE: f64 = 0.45;
/// The gap after a square key, as a share of its side, and after a line key.
const LEGEND_SQUARE_GAP_SHARE: f64 = 0.44;
const LEGEND_LINE_GAP_PT: f64 = 2.1;
/// The size of a marker that states neither its shape nor its size.
const AUTOMATIC_MARKER_PT: f64 = 7.0;
/// The largest marker the schema allows.
const MAX_MARKER_PT: f64 = 72.0;
/// The weight of a series line that states none.
const LINE_PT: f64 = 2.25;
/// Between a data label and its bar's end or its marker: beside it, and above
/// or below it.
const LABEL_SIDE_GAP_PT: f64 = 5.9;
/// From the name of a radar's unit to its outermost ring.
const RADAR_UNIT_GAP_PT: f64 = 24.0;
const LABEL_STACK_GAP_PT: f64 = 4.5;
/// The disc a marker's shadow is drawn as, beside its half size.
const MARKER_SHADE_SHARE: f64 = 0.85;
/// The room labels leave for a point without a marker, from its middle.
const UNMARKED_POINT_PT: f64 = 2.7;
/// The radius of a chart area's rounded corners.
const CORNER_RADIUS_PT: f64 = 10.0;
/// The outline of a bar inverted for being negative.
const INVERTED_OUTLINE: &str = "0.75pt + rgb(0, 0, 0)";
/// Clear space two neighbouring flat category labels keep, in ems.
const FLAT_LABEL_GAP_EM: f64 = 0.25;
/// What a leaning label's end reaches past its text, sideways.
const LEAN_OVERHANG_PT: f64 = 3.5;
/// How many minor units an axis that states none counts in a major one, how
/// long a minor tick is beside a major one, and an automatic minor gridline.
const MINOR_UNITS_PER_MAJOR: f64 = 5.0;
const MINOR_TICK_SHARE: f64 = 0.75;
const AUTOMATIC_MINOR_GRIDLINE: &str = "0.75pt + rgb(188, 188, 188)";
const ELLIPSIS: &str = "\u{2026}";
/// What leaning gives up of the length a turned category label may have, per
/// cosine of its angle.
const TURNED_LABEL_LEAN_PT: f64 = 17.7;
/// The longest line of a category label beside the plot: half the chart less
/// this.
const SIDE_CATEGORY_TRIM_PT: f64 = 12.5;
/// The same on a slide: half of what titles and legend leave, less this and
/// this many ems. Measured at 8 to 24pt in frames 160 to 900pt wide.
const SLIDE_SIDE_CATEGORY_TRIM: (f64, f64) = (10.4, 0.42);
/// What labels beside a plot whose place is stated keep clear of the chart
/// area's edge: 12pt ones break at 10.6 to 11 of the 23.5pt beside it.
const STATED_SIDE_LABEL_EDGE_PT: f64 = 1.7;
/// What the last value label under such a plot keeps clear of it.
const STATED_FOOT_LABEL_EDGE_PT: f64 = 6.05;
/// The share of a category's slot beside a stated 3-D plot that its name gets.
const STATED_3D_SLOT_SHARE: f64 = 0.8;
/// What labels beside a plot that had to move give up of half the chart:
/// 155.4pt fit in a chart 329.2pt wide, and 156 do not.
const CROWDED_SIDE_LABEL_TRIM_PT: f64 = 9.0;
/// What leaning gives up on a slide, per cosine of its angle: this many ems
/// less this. Measured at 8 to 18pt in frames 120 to 480pt high.
const SLIDE_LABEL_LEAN: (f64, f64) = (2.2, 10.0);
/// How far apart, in ems, a slide's labels stand upright.
const SLIDE_TURNED_PITCH_EM: f64 = 1.2285;
/// The least height a slide's plot is left.
const MIN_SLIDE_PLOT_PT: f64 = 8.0;
/// The same between the labels of a date axis, and the pitch they need to
/// lean, across it. Measured on Excel between 0.3 and 1.0, and between 1.4 and
/// 1.55.
const DATE_LABEL_GAP_EM: f64 = 0.5;
const DATE_LEAN_EM: f64 = 1.45;
/// How far labels lean that fit neither on one line nor on several.
const HALF_TURN_DEG: f64 = 45.0;
const HALF_TURN_NUDGE_DEG: f64 = 0.3;

/// Whether `chart` is drawn here: one in a workbook laid out for Windows,
/// a pie or a chart plotted on axes the classic way.
pub(super) fn lays_out(chart: &Chart) -> bool {
    chart.axis_details.windows_worksheet
        && matches!(
            chart.host,
            crate::ir::ChartHost::Spreadsheet
                | crate::ir::ChartHost::SpreadsheetChartsheet
                | crate::ir::ChartHost::Presentation
        )
        && match &chart.ex_plot {
            Some(_) => ex::plan_of(chart).is_some(),
            None => pie::lays_out(chart) || radar::lays_out(chart) || plots_on_axes(chart),
        }
}

fn plots_on_axes(chart: &Chart) -> bool {
    chart.axis_details.xy_group.is_none()
        && (chart.axis_details.series_axis_title.is_none() || three_d::view_of(chart).is_some())
        && matches!(
            chart_variant(chart),
            ChartVariant::AxisPlot | ChartVariant::LinePlot
        )
}

/// A face at one size, in points.
#[derive(Clone, Copy)]
struct Face<'a> {
    family: &'a str,
    bold: bool,
    size: f64,
    ascent: f64,
    descent: f64,
    line: f64,
    /// How much further than usual the face's labels stand from their axis.
    offset: f64,
}

/// How wide East Asian faces set a letter of their scripts, in ems; `None` for
/// letters of others.
fn ideograph_width_em(letter: char) -> Option<f64> {
    match letter {
        // The half-width forms of the block of full-width ones.
        '\u{ff61}'..='\u{ffdc}' | '\u{ffe8}'..='\u{ffee}' => Some(0.5),
        '\u{3040}'..='\u{9fff}'
        | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}'
        | '\u{ff00}'..='\u{ffef}' => Some(1.0),
        _ => None,
    }
}

impl<'a> Face<'a> {
    fn new(family: Option<&'a str>, bold: bool, size: f64) -> Self {
        let family: &str = family.unwrap_or(crate::defaults::TYPST_DEFAULT_FONT_FAMILY);
        let own =
            super::super::pptx_text_layout::windows_shares(family).map(|(ascent, descent)| {
                ChartFaceLineBox::from_face_metrics_em(ascent, descent, ascent + descent)
            });
        let metrics: ChartFaceLineBox = own
            .or_else(|| chart_face_line_box_em(family))
            .or_else(|| chart_face_line_box_em("Calibri"))
            .unwrap_or(ChartFaceLineBox::from_face_metrics_em(0.95, 0.27, 1.22));
        Face {
            family,
            bold,
            size,
            ascent: metrics.window_ascent_em * size,
            descent: metrics.window_descent_em * size,
            line: metrics.leaded_em * size,
            offset: 0.0,
        }
    }

    /// The face of labels `percent` of the usual distance from their axis
    /// (`c:lblOffset`): each 100 is a quarter of a line.
    fn offset_by(self, percent: Option<f64>) -> Self {
        let line: f64 = self.line;
        Face {
            offset: percent.map_or(0.0, |percent| (percent - 100.0) / 100.0 * line / 4.0),
            ..self
        }
    }

    fn width(&self, text: &str) -> f64 {
        let em: Option<f64> = chart_text_advance_em(self.family, self.bold, text);
        em.unwrap_or_else(|| self.stood_in_width(text)) * self.size
    }

    /// The width in ems of text the face lacks letters for. The face that
    /// stands in for it sets an ideograph an em wide.
    fn stood_in_width(&self, text: &str) -> f64 {
        let mut ideographs: f64 = 0.0;
        let mut rest = String::new();
        for letter in text.chars() {
            match ideograph_width_em(letter) {
                Some(width) => {
                    let own = chart_text_advance_em(
                        self.family,
                        self.bold,
                        letter.encode_utf8(&mut [0; 4]),
                    );
                    ideographs += own.unwrap_or(width);
                }
                None => rest.push(letter),
            }
        }
        ideographs
            + chart_text_advance_em(self.family, self.bold, &rest)
                .unwrap_or(0.5 * rest.chars().count() as f64)
    }

    fn widest(&self, texts: &[String]) -> f64 {
        texts
            .iter()
            .map(|text| self.width(text))
            .fold(0.0, f64::max)
    }

    /// The width a line is seated by: on a slide the dots of a line cut short
    /// hang past where its words end.
    fn seated_width(&self, chart: &Chart, text: &str) -> f64 {
        match text.strip_suffix(ELLIPSIS) {
            Some(words) if chart.axis_details.on_slide => self.width(words),
            _ => self.width(text),
        }
    }

    fn widest_seated(&self, chart: &Chart, texts: &[String]) -> f64 {
        texts
            .iter()
            .map(|text| self.seated_width(chart, text))
            .fold(0.0, f64::max)
    }

    /// From a line's middle down to its baseline.
    fn seat(&self) -> f64 {
        (self.ascent - self.descent) / 2.0
    }

    /// From the middle of an axis label beside the plot down to its baseline.
    /// On a slide, measured at 26 sizes of three faces, the lift is a quarter
    /// of what the face's line is higher than its size.
    fn axis_seat(&self, chart: &Chart) -> f64 {
        let lift: f64 = if chart.axis_details.on_slide {
            (self.ascent + self.descent - self.size) / 4.0
        } else {
            SIDE_LABEL_LIFT_PT
        };
        self.seat() - lift
    }

    /// Between a value label and the plot beside it.
    fn clearance(&self) -> f64 {
        self.ascent * 5.0 / 6.0 + self.descent / 2.0 + self.offset
    }

    /// From the plot's bottom edge down to the first label's baseline.
    fn drop(&self) -> f64 {
        self.ascent * 5.0 / 3.0 + self.offset
    }

    /// From the plot's bottom edge down to a label's top edge.
    fn label_gap(&self) -> f64 {
        self.drop() - self.ascent
    }
}

#[derive(Clone, Copy)]
enum Anchor {
    Left,
    Center,
    Right,
}

/// Set `text` on the baseline `y`, its anchor at `x`.
fn write_text(
    out: &mut String,
    (x, y): (f64, f64),
    anchor: Anchor,
    width: f64,
    size: f64,
    attrs: &str,
    markup: &str,
) {
    // Room to spare: a face measured narrower than it prints must not wrap.
    let box_w: f64 = width * 1.3 + 4.0 * size;
    let (left, align): (f64, &str) = match anchor {
        Anchor::Left => (x, "left"),
        Anchor::Center => (x - box_w / 2.0, "center"),
        Anchor::Right => (x - box_w, "right"),
    };
    let _ = writeln!(
        out,
        "#place(top + left, dx: {}pt, dy: {}pt, box(width: {}pt)[#align({align})[#text(top-edge: 0pt, bottom-edge: 0pt, size: {}pt{attrs})[{markup}]]])",
        format_f64(left),
        format_f64(y),
        format_f64(box_w),
        format_f64(size),
    );
}

/// Set `text` turned by `deg`, its anchor at `(x, y)` on its baseline.
fn write_turned_text(
    out: &mut String,
    (x, y): (f64, f64),
    deg: f64,
    anchor: Anchor,
    (width, size): (f64, f64),
    attrs: &str,
    markup: &str,
) {
    let box_w: f64 = width * 1.3 + 4.0 * size;
    let (back, align): (f64, &str) = match anchor {
        Anchor::Left => (0.0, "left"),
        Anchor::Center => (box_w / 2.0, "center"),
        Anchor::Right => (box_w, "right"),
    };
    let turn: f64 = deg.to_radians();
    let _ = writeln!(
        out,
        "#place(top + left, dx: {}pt, dy: {}pt, rotate({}deg, origin: top + left, box(width: {}pt)[#align({align})[#text(top-edge: 0pt, bottom-edge: 0pt, size: {}pt{attrs})[{markup}]]]))",
        format_f64(x - back * turn.cos()),
        format_f64(y - back * turn.sin()),
        format_f64(deg),
        format_f64(box_w),
        format_f64(size),
    );
}

fn write_rule(out: &mut String, from: (f64, f64), to: (f64, f64), stroke: &str) {
    let _ = writeln!(
        out,
        "#place(top + left, dx: {}pt, dy: {}pt, line(end: ({}pt, {}pt), stroke: {stroke}))",
        format_f64(from.0),
        format_f64(from.1),
        format_f64(to.0 - from.0),
        format_f64(to.1 - from.1),
    );
}

/// The typeface of a part that states `own`, else the chart's.
fn part_face<'a>(chart: &'a Chart, own: &'a Option<String>) -> Option<&'a str> {
    own.as_deref().or(chart.text_font_family.as_deref())
}

/// `attrs` with the typeface a part states for itself.
fn with_part_face(attrs: String, chart: &Chart, own: &Option<String>) -> String {
    match own {
        Some(_) => with_face_for(attrs, chart, &chart.text_sample(), own),
        None => attrs,
    }
}

/// `attrs` with the typeface stated for `text` alone. A data label asks for
/// its own words: sampling the whole chart for each of its labels grows with
/// the square of its points.
fn with_face_for(attrs: String, chart: &Chart, text: &str, own: &Option<String>) -> String {
    match own {
        Some(family) => format!("{attrs}, {}", chart_face_attrs(chart.host, family, text)),
        None => attrs,
    }
}

/// The plot rectangle.
#[derive(Clone, Copy, Debug)]
struct Plot {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Plot {
    fn right(&self) -> f64 {
        self.x + self.w
    }

    fn bottom(&self) -> f64 {
        self.y + self.h
    }
}

/// The least a line of a turned label holds where names print whole, over the
/// size: a few letters, whatever room there is.
const LEAST_WHOLE_LINE_EM: f64 = 6.0;

/// How the category axis sets its labels.
#[derive(Clone, Debug, PartialEq)]
struct CategoryPlan {
    /// The slots that carry a label, with the lines it breaks into.
    labels: Vec<(usize, Vec<String>)>,
    /// The turn of every label, in degrees; `None` for level ones.
    turn: Option<f64>,
    /// How far apart the lines of a turned label stand, where names print
    /// whole: they share its slot.
    pitch: f64,
    /// How far up turned labels are moved to end on the chart.
    lift: f64,
}

/// The defaults of a chart that states nothing, filled in: 10pt text, an
/// 18pt bold title and a 2.25pt line.
fn with_windows_defaults(chart: &Chart) -> Chart {
    let mut chart: Chart = chart.clone();
    if chart.axis_details.on_slide {
        // PowerPoint shares the engine but draws no outline round the chart.
        chart.host = crate::ir::ChartHost::Spreadsheet;
        // A line of a stated width and no paint is none either.
        if matches!(
            chart.chart_area_outline,
            ChartAreaOutline::Default | ChartAreaOutline::Explicit { color: None, .. }
        ) {
            chart.chart_area_outline = ChartAreaOutline::Suppressed;
        }
    }
    if chart.title_text_style.size_pt.is_none() {
        chart.title_text_style.size_pt = Some(chart.text_style.size_pt.map_or(TITLE_PT, |size| {
            (size * TITLE_SCALE * 100.0).round() / 100.0
        }));
    }
    let text_pt: f64 = *chart
        .text_style
        .size_pt
        .get_or_insert(CHART_DEFAULT_TEXT_PT);
    for style in [
        &mut chart.axis_title_styles.category,
        &mut chart.axis_title_styles.value,
        &mut chart.axis_details.secondary_value_title_style,
    ] {
        style.size_pt.get_or_insert(text_pt);
    }
    chart.theme_accent_colors = automatic_palette(&chart);
    for series in &mut chart.series {
        let look: Option<&crate::ir::ChartStyleLook> = series.style_look.as_deref();
        series
            .line_width_pt
            .get_or_insert(look.and_then(|look| look.line_pt).unwrap_or(LINE_PT));
        // A marker of the automatic shape and size is larger than one whose
        // shape alone is stated.
        let marker_pt: f64 = match series.marker_symbol {
            // On a slide it grows with its line: 7pt on 2.25pt, 10 on 3.75
            // and 19 on 8.
            None if look.is_some() => series
                .line_width_pt
                .filter(|width| width.is_finite())
                .map_or(AUTOMATIC_MARKER_PT, |width| {
                    (2.0 * width + 2.5).clamp(AUTOMATIC_MARKER_PT, MAX_MARKER_PT)
                }),
            None => AUTOMATIC_MARKER_PT,
            Some(_) => SERIES_MARKER_SIZE_PT,
        };
        series.marker_style.size_pt.get_or_insert(marker_pt);
        let labels: &mut crate::ir::DataLabels = &mut series.data_labels;
        if !labels.separator_stated {
            let share_of_category: bool = labels.show_category
                && labels.show_percent
                && !labels.show_value
                && !labels.show_series;
            labels.separator = if share_of_category { "\n" } else { ", " }.to_string();
        }
    }
    chart
}

/// The colours the chart's series, or a pie's points, take where the file
/// states none, one for each.
///
/// The chart style picks the accents: all six (`c:style` 2, 10, 18, ...) or
/// one of them (3 to 8, 11 to 16, ...). Once more marks than accents need
/// colours, Excel does not repeat them but spreads each accent from dark to
/// light over the rounds.
pub(super) fn automatic_palette(chart: &Chart) -> Vec<Color> {
    let accents: &[Color] = &chart.theme_accent_colors;
    let style: i64 = chart.axis_details.chart_style.unwrap_or(2) % 100;
    let base: Vec<Color> = match usize::try_from((style - 1).rem_euclid(8) - 2) {
        Ok(only) => accents.get(only).copied().into_iter().collect(),
        // The greys of style 1 are not told apart from the six accents.
        Err(_) => accents.to_vec(),
    };
    if base.is_empty() {
        return accents.to_vec();
    }
    let by_point: bool =
        chart.vary_colors || matches!(chart.chart_type, ChartType::Pie | ChartType::Doughnut);
    let marks: usize = if by_point {
        chart
            .series
            .iter()
            .map(|s| s.values.len())
            .max()
            .unwrap_or(0)
            // The slice that stands for a pie of pie's second plot.
            + usize::from(chart.of_pie.is_some())
    } else {
        chart.series.len()
    };
    let rounds: usize = marks.div_ceil(base.len()).max(1);
    (0..rounds)
        .flat_map(|round| {
            let place: f64 = (round + 1) as f64 / (rounds + 1) as f64;
            base.iter().map(move |accent| spread_accent(*accent, place))
        })
        .collect()
}

/// `accent` at `place` between its darkest and its lightest automatic
/// variant, itself in the middle: a shade before, a tint after, in linear
/// light.
fn spread_accent(accent: Color, place: f64) -> Color {
    let keep: f64 = 1.0 - (place - 0.5).abs() * 1.4;
    let floor: f64 = if place > 0.5 { 1.0 - keep } else { 0.0 };
    let channel = |value: u8| -> u8 {
        let share: f64 = f64::from(value) / 255.0;
        let linear: f64 = if share <= 0.04045 {
            share / 12.92
        } else {
            ((share + 0.055) / 1.055).powf(2.4)
        };
        let mixed: f64 = linear * keep + floor;
        let encoded: f64 = if mixed <= 0.003_130_8 {
            mixed * 12.92
        } else {
            1.055 * mixed.powf(1.0 / 2.4) - 0.055
        };
        (encoded * 255.0).round() as u8
    };
    Color {
        r: channel(accent.r),
        g: channel(accent.g),
        b: channel(accent.b),
    }
}

/// The chart's X value axis, posed as the primary value axis of a chart
/// whose values are the X values, so one scale rule serves both.
fn x_axis_chart(chart: &Chart) -> Chart {
    let mut posed: Chart = chart.clone();
    for series in &mut posed.series {
        series.values = (0..series.values.len())
            .map(|index| match series.value_at_point(index) {
                Some(_) => xy_x_value(series, index),
                None => f64::NAN,
            })
            .chain((1..=bubble::placeless_points(chart, series)).map(|place| place as f64))
            .collect();
        series.value_axis = ChartValueAxisRole::Primary;
        series.number_format = None;
        series.drawn = None;
    }
    posed.grouping = ChartGrouping::Clustered;
    let pose: &crate::ir::ChartAxisPose = &chart.axis_details.pose;
    posed.axis_details.pose.value_reversed = pose.category_reversed;
    posed.axis_details.pose.category_crossing = pose.value_crossing;
    posed.axis_details.pose.value_minor_unit = pose.category_minor_unit;
    posed.value_axis_min = chart.axis_details.x_axis_min;
    posed.value_axis_max = chart.axis_details.x_axis_max;
    posed.value_axis_major_unit = chart.axis_details.x_axis_major_unit;
    posed.axis_details.value_unit = chart.axis_details.x_axis_unit.clone();
    posed.value_axis_number_format = chart.category_axis_number_format.clone();
    posed.value_axis_text_style = chart.category_axis_text_style;
    posed.value_axis_text_font_family = chart.category_axis_text_font_family.clone();
    posed
}

fn value_scale(chart: &Chart, role: ChartValueAxisRole, len: f64, horizontal: bool) -> ValueScale {
    value_scale_in(chart, role, len, horizontal, SLIDE_VERTICAL_UNITS)
}

/// [`value_scale`] where a slide's labels need `units` up the plot.
fn value_scale_in(
    chart: &Chart,
    role: ChartValueAxisRole,
    len: f64,
    horizontal: bool,
    units: (f64, f64),
) -> ValueScale {
    let pose: &crate::ir::ChartAxisPose = &chart.axis_details.pose;
    let run = ValueAxisRun {
        len_pt: len,
        horizontal,
        windows: true,
        slide: chart.axis_details.on_slide.then_some(units),
    };
    let mut scale: ValueScale = if is_bubble_chart(chart) {
        bubble::value_scale(chart, role, run)
    } else {
        excel_value_scale_for_axis(
            chart,
            role,
            nice_axis(chart_auto_max_value(chart, role)),
            Some(run),
        )
    };
    if role == ChartValueAxisRole::Secondary {
        scale.reversed = pose.secondary_value_reversed;
        return scale;
    }
    scale.reversed = pose.value_reversed;
    scale.crossing = match pose.category_crossing {
        ChartAxisCrossing::Automatic => 0.0,
        ChartAxisCrossing::Minimum => scale.min,
        ChartAxisCrossing::Maximum => scale.max,
        ChartAxisCrossing::At(value) => value.max(scale.min).min(scale.max),
    };
    scale
}

/// Where an axis' labels stand: across the plot, as a share of it from the
/// left or the bottom edge, and on which side of that line.
#[derive(Clone, Copy)]
struct LabelSeat {
    at: f64,
    /// Beyond the line, to its right or above it.
    beyond: bool,
}

impl LabelSeat {
    /// `axis_at` is where the axis itself stands; `reversed` whether the axis
    /// across it is.
    fn new(
        axis_at: f64,
        reversed: bool,
        crossing: ChartAxisCrossing,
        at_edge: bool,
        high: bool,
    ) -> Self {
        if at_edge {
            let beyond: bool = high != reversed;
            return LabelSeat {
                at: if beyond { 1.0 } else { 0.0 },
                beyond,
            };
        }
        LabelSeat {
            at: axis_at,
            beyond: reversed != (crossing == ChartAxisCrossing::Maximum),
        }
    }

    /// How much of the plot lies on the labels' side of their line.
    fn share(&self) -> f64 {
        if self.beyond { 1.0 - self.at } else { self.at }
    }
}

/// The values between a scale's major ticks that its minor ones stand on.
fn minor_ticks(scale: ValueScale, stated_unit: Option<f64>) -> Vec<f64> {
    let minor = ValueScale {
        step: stated_unit
            .filter(|unit| *unit < scale.step)
            .unwrap_or(scale.step / MINOR_UNITS_PER_MAJOR),
        ..scale
    };
    let is_major = |tick: f64| -> bool {
        let steps: f64 = (tick - scale.min) / scale.step;
        (steps - steps.round()).abs() < 1e-6
    };
    minor
        .ticks()
        .into_iter()
        .filter(|tick| !is_major(*tick))
        .collect()
}

/// [`tick_reach`] of a minor tick, which is shorter; none unless stated.
fn minor_tick_reach(mark: Option<crate::ir::AxisTickMark>, size_pt: f64) -> Option<(f64, f64)> {
    let (outward, inward): (f64, f64) = tick_reach(mark?, size_pt)?;
    Some((outward * MINOR_TICK_SHARE, inward * MINOR_TICK_SHARE))
}

/// Where the value axis stands along the categories, as a share of the plot
/// from the first category's end; for a scatter chart, see its X scale.
fn value_axis_place(chart: &Chart) -> f64 {
    let pose: &crate::ir::ChartAxisPose = &chart.axis_details.pose;
    let along: f64 = match pose.value_crossing {
        ChartAxisCrossing::Automatic | ChartAxisCrossing::Minimum => 0.0,
        ChartAxisCrossing::Maximum => 1.0,
        // A date axis counts in days, not in categories.
        ChartAxisCrossing::At(_) if chart.date_axis.is_some() => 0.0,
        ChartAxisCrossing::At(number) => {
            ((number - 1.0) / category_spans(chart).max(1.0)).clamp(0.0, 1.0)
        }
    };
    if pose.category_reversed {
        1.0 - along
    } else {
        along
    }
}

fn tick_labels(chart: &Chart, role: ChartValueAxisRole, scale: ValueScale) -> Vec<String> {
    let format: Option<&str> = value_axis_number_format(chart, role);
    let unit: f64 = display_unit(chart, role, true);
    scale
        .ticks()
        .iter()
        .map(|tick| value_axis_tick_label(chart, *tick / unit, format))
        .collect()
}

/// The lines a chart title or an axis title breaks into.
fn title_lines(text: &str, starts: &[usize], face: &Face, max_w: f64) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut from: usize = 0;
    for to in starts.iter().copied().chain([text.len()]) {
        if let Some(paragraph) = text.get(from..to) {
            lines.extend(wrapped_at_spaces(paragraph, max_w, &|line| {
                face.width(line)
            }));
        }
        from = to;
    }
    if lines.is_empty() {
        lines.push(text.to_string());
    }
    lines
}

/// `text` broken at its spaces, and inside a word wider than `max_w`, whose
/// end the next words follow on its line.
fn flowed_lines(text: &str, max_w: f64, face: &Face) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        if let Some(line) = lines.last_mut() {
            let joined: String = format!("{line} {word}");
            if face.width(&joined) <= max_w {
                *line = joined;
                continue;
            }
        }
        if face.width(word) <= max_w {
            lines.push(word.to_string());
        } else {
            lines.extend(broken_lines(word, max_w, face));
        }
    }
    lines
}

/// `text` broken at its spaces into lines at most `max_w` wide, a word wider
/// than that broken inside.
fn broken_lines(text: &str, max_w: f64, face: &Face) -> Vec<String> {
    if face.width(text) <= max_w {
        return vec![text.to_string()];
    }
    let mut lines: Vec<String> = Vec::new();
    for line in wrapped_at_spaces(text, max_w, &|line| face.width(line)) {
        let mut rest = String::new();
        for letter in line.chars() {
            rest.push(letter);
            if face.width(&rest) > max_w && rest.chars().count() > 1 {
                rest.pop();
                lines.push(std::mem::replace(&mut rest, letter.to_string()));
            }
        }
        lines.push(rest);
    }
    lines
}

/// One axis title: its lines and the band they take.
struct AxisTitle<'a> {
    text: &'a str,
    typeface: &'a Option<String>,
    style: ChartTextStyle,
    turn: ChartTitleTurn,
    face: Face<'a>,
    lines: Vec<String>,
    /// Whether it stands at the far end of its axis, as the name of a display
    /// unit does, rather than at its middle.
    at_end: bool,
}

impl<'a> AxisTitle<'a> {
    fn new(
        chart: &'a Chart,
        text: Option<&'a str>,
        typeface: &'a Option<String>,
        style: ChartTextStyle,
        turn: ChartTitleTurn,
        extent: f64,
    ) -> Option<Self> {
        let text: &str = text?;
        let (_, bold, size) = axis_title_face(chart, style);
        let face = Face::new(part_face(chart, typeface), bold, size);
        Some(AxisTitle {
            typeface,
            text,
            style,
            turn,
            face,
            lines: title_lines(text, &[], &face, extent * TITLE_WRAP_SHARE),
            at_end: false,
        })
    }

    /// The label of the display unit of a value axis.
    fn of_unit(
        chart: &'a Chart,
        role: ChartValueAxisRole,
        unit: Option<&'a crate::ir::ChartDisplayUnit>,
        extent: f64,
    ) -> Option<Self> {
        // An axis that does not count in its unit does not name it either.
        let unit: &crate::ir::ChartDisplayUnit =
            unit.filter(|_| display_unit(chart, role, true) != 1.0)?;
        let label = AxisTitle::new(
            chart,
            unit.label.as_deref(),
            &unit.label_typeface,
            unit.label_style,
            unit.label_turn,
            extent,
        )?;
        Some(AxisTitle {
            at_end: true,
            ..label
        })
    }

    /// The name of a radar's unit, which lies to the left of the top of its
    /// rings.
    fn write_beside_rings(&self, out: &mut String, chart: &Chart, (left, top): (f64, f64)) {
        let attrs: String = with_part_face(
            title_attrs(&axis_title_text_args(chart, self.style)),
            chart,
            self.typeface,
        );
        for (index, line) in self.lines.iter().enumerate() {
            write_text(
                out,
                (
                    left - RADAR_UNIT_GAP_PT,
                    top + (index as f64 + 1.0) * self.face.line,
                ),
                Anchor::Right,
                self.face.width(line),
                self.face.size,
                &attrs,
                &title_markup(chart, line, self.style, self.face.size),
            );
        }
    }

    /// Whether it reads up a horizontal axis' foot.
    fn stands_upright(&self) -> bool {
        self.at_end
            && !matches!(
                self.turn,
                ChartTitleTurn::Automatic | ChartTitleTurn::Flat | ChartTitleTurn::Turned(0.0)
            )
    }

    /// The band beside a vertical axis.
    fn side_band(&self, chart: &Chart, frame: (f64, f64)) -> f64 {
        match self.turn {
            ChartTitleTurn::Flat | ChartTitleTurn::Stacked => {
                side_title_layout(chart, self.text, self.style, self.turn, Some(frame)).band_pt()
                    + TITLE_BAND_PT
            }
            _ => self.lines.len() as f64 * self.face.line + TITLE_BAND_PT,
        }
    }

    /// The band under a horizontal axis.
    fn bottom_band(&self, chart: &Chart, frame: (f64, f64)) -> f64 {
        if self.turn == ChartTitleTurn::Stacked {
            return stacked_bottom_title_layout(chart, self.text, Some(frame)).bottom_band_pt()
                + TITLE_BAND_PT;
        }
        if self.stands_upright() {
            return self.face.widest(&self.lines) + TITLE_BAND_PT;
        }
        self.lines.len() as f64 * self.face.line + TITLE_BAND_PT
    }

    /// Set the title in the vertical band whose outer edge is at `edge`,
    /// centred on the plot.
    fn write_side(
        &self,
        out: &mut String,
        chart: &Chart,
        frame: (f64, f64),
        plot: Plot,
        edge: f64,
        on_right: bool,
    ) {
        let args: String = axis_title_text_args(chart, self.style);
        let attrs: String = with_part_face(title_attrs(&args), chart, self.typeface);
        let middle: f64 = if self.at_end {
            plot.y + (TITLE_PADDING_PT + self.face.widest(&self.lines)) / 2.0
        } else {
            plot.y + plot.h / 2.0
        };
        let deg: f64 = match self.turn {
            ChartTitleTurn::Flat | ChartTitleTurn::Stacked => {
                let layout: SideTitleLayout =
                    side_title_layout(chart, self.text, self.style, self.turn, Some(frame));
                let band_x: f64 = if on_right {
                    edge - TITLE_BAND_PT - layout.band_pt()
                } else {
                    edge + TITLE_BAND_PT
                };
                write_side_axis_title(
                    out, chart, self.text, self.style, &layout, band_x, plot.y, plot.h,
                );
                return;
            }
            ChartTitleTurn::Turned(deg) if deg > 0.0 => 90.0,
            _ => -90.0,
        };
        let last: usize = self.lines.len() - 1;
        for (index, line) in self.lines.iter().enumerate() {
            // The lines run left to right for text read upwards and right to
            // left for text read downwards.
            let along: f64 = if deg < 0.0 { index } else { last - index } as f64 * self.face.line;
            let left_edge: f64 = if on_right {
                edge - RIGHT_TITLE_TRAIL_PT
                    - (self.face.ascent + self.face.descent)
                    - last as f64 * self.face.line
            } else {
                edge + if chart.axis_details.on_slide {
                    SLIDE_LEFT_TITLE_LEAD_PT
                } else {
                    LEFT_TITLE_LEAD_PT
                }
            };
            let into_line: f64 = if deg < 0.0 {
                self.face.ascent
            } else {
                self.face.descent
            };
            write_turned_text(
                out,
                (left_edge + along + into_line, middle),
                deg,
                Anchor::Center,
                (self.face.width(line), self.face.size),
                &attrs,
                &title_markup(chart, line, self.style, self.face.size),
            );
        }
    }

    /// Set the title in the horizontal band whose bottom edge is at `edge`.
    fn write_bottom(
        &self,
        out: &mut String,
        chart: &Chart,
        frame: (f64, f64),
        plot: Plot,
        edge: f64,
    ) {
        if self.turn == ChartTitleTurn::Stacked {
            let band: f64 = self.bottom_band(chart, frame) - TITLE_BAND_PT / 2.0;
            write_bottom_axis_title(
                out,
                chart,
                self.text,
                Some(frame),
                plot.x,
                plot.w,
                edge - band,
            );
            return;
        }
        let attrs: String = with_part_face(
            title_attrs(&axis_title_text_args(chart, self.style)),
            chart,
            self.typeface,
        );
        if self.stands_upright() {
            for (index, line) in self.lines.iter().rev().enumerate() {
                write_turned_text(
                    out,
                    (
                        plot.x + plot.w - UNIT_LABEL_TRAIL_PT - index as f64 * self.face.line,
                        edge - UNIT_LABEL_FOOT_PT,
                    ),
                    -90.0,
                    Anchor::Left,
                    (self.face.width(line), self.face.size),
                    &attrs,
                    &title_markup(chart, line, self.style, self.face.size),
                );
            }
            return;
        }
        let (x, anchor): (f64, Anchor) = if self.at_end {
            (plot.right(), Anchor::Right)
        } else {
            (plot.x + plot.w / 2.0, Anchor::Center)
        };
        for (index, line) in self.lines.iter().rev().enumerate() {
            write_text(
                out,
                (
                    x,
                    edge - BOTTOM_TITLE_TRAIL_PT
                        - self.face.descent
                        - index as f64 * self.face.line,
                ),
                anchor,
                self.face.width(line),
                self.face.size,
                &attrs,
                &title_markup(chart, line, self.style, self.face.size),
            );
        }
    }
}

/// A title's line, `size` large, as markup. PowerPoint and Excel kern titles
/// even where the chart's other text is not kerned, but not across a hyphen or
/// an underscore, nor under the size the title's `kern` starts from.
fn title_markup(chart: &Chart, line: &str, style: ChartTextStyle, size: f64) -> String {
    let small: bool = style
        .kerned_from_pt
        .is_some_and(|from| from <= 0.0 || size < from);
    // Typst mixes up the letters of right-to-left text it is not to kern.
    if small && !line.chars().any(crate::ir::is_right_to_left) {
        return format!("#text(kerning: false)[{}]", escape_typst(line));
    }
    if !chart.axis_details.unkerned {
        return escape_typst(line);
    }
    line.split_inclusive(['-', '_'])
        .flat_map(|part| {
            let (name, mark) = match part.strip_suffix(['-', '_']) {
                Some(name) => (name, &part[name.len()..]),
                None => (part, ""),
            };
            [(name, true), (mark, false)]
        })
        .filter(|(text, _)| !text.is_empty())
        .map(|(text, kerned)| format!("#text(kerning: {kerned})[{}]", escape_typst(text)))
        .collect()
}

/// The attributes of [`axis_title_text_args`] without the size it leads with.
fn title_attrs(args: &str) -> String {
    args.split_once(',')
        .map(|(_, rest)| format!(",{rest}"))
        .unwrap_or_default()
}

/// One legend entry, ready to draw.
struct LegendEntry {
    name: String,
    /// The lines its name breaks into.
    lines: Vec<String>,
    key: LegendKey,
    width: f64,
}

/// What stands before a legend entry's name.
enum LegendKey {
    Square {
        fill: String,
        stroke: String,
    },
    Line {
        series: usize,
        color: String,
    },
    /// A trendline's stroke, unless it is switched off.
    Trend {
        stroke: Option<String>,
    },
}

/// Whether a legend beside the plot lists the last series of a family first,
/// so its order follows the series' up the plot: stacked columns and areas and
/// clustered bars.
fn lists_last_series_first(chart: &Chart, family: &ChartType) -> bool {
    match family {
        ChartType::Bar => chart.grouping == ChartGrouping::Clustered,
        ChartType::Column | ChartType::Area => chart.grouping != ChartGrouping::Clustered,
        _ => false,
    }
}

/// The legend: where it stands and what it takes from the plot.
struct Legend<'a> {
    entries: Vec<LegendEntry>,
    face: Face<'a>,
    position: LegendPosition,
    /// Whether the keys are line samples wide.
    wide_keys: bool,
    /// [`SIDE_LEGEND_LEAD_SLOPE`]; on slides line samples stand still.
    lead_slope: f64,
    key_w: f64,
    key_gap: f64,
    /// The width of the column the keys stand in, their gaps included.
    key_cell: f64,
    /// The widest a legend above or below the plot grows.
    row_room: f64,
    /// The rows of a horizontal legend: entry indices.
    rows: Vec<Vec<usize>>,
    /// The rows of a horizontal legend that stand below the shown ones, empty:
    /// a slide's legend takes half the chart's height at most.
    empty_rows: usize,
    /// Whether every entry of a column takes the height of the tallest.
    on_slide: bool,
    /// The lines of the tallest entry.
    most_lines: usize,
    /// List every entry, whether or not there is room.
    whole_names: bool,
    /// The widest entry as it would stand beside the plot without a stated box.
    free_w: f64,
    /// How many columns the entries fill in a stated box, one row of them
    /// running on without columns.
    box_columns: usize,
    overlay: bool,
    /// The box the file places the legend in; its extent is zero where the
    /// file states only the corner.
    stated: Option<Plot>,
    /// The chart's width and height.
    frame: (f64, f64),
}

impl<'a> Legend<'a> {
    fn new(chart: &'a Chart, mut items: Vec<AxisLegendItem>, frame: (f64, f64)) -> Option<Self> {
        if !chart.has_legend {
            return None;
        }
        let face = Face::new(
            part_face(chart, &chart.axis_details.typefaces.legend),
            chart_legend_text_is_bold(chart),
            chart_legend_text_pt(chart),
        );
        // The plot area's families are listed in the order they are painted.
        let family = |item: &AxisLegendItem| match chart.plot_type_of(&chart.series[item.series]) {
            ChartType::Area => 0,
            ChartType::Bar | ChartType::Column => 1,
            ChartType::Line => 2,
            _ => 3,
        };
        items.sort_by_key(family);
        // Each family's entries, and whether it lists its last one first.
        let families: Vec<(usize, bool)> = items
            .chunk_by(|a, b| family(a) == family(b))
            .map(|run| {
                let series: &crate::ir::ChartSeries = &chart.series[run[0].series];
                let kind: &ChartType = chart.plot_type_of(series);
                (run.len(), lists_last_series_first(chart, kind))
            })
            .collect();
        // A 3-D line is a ribbon, keyed by its colour like a bar.
        let is_line = |series: &crate::ir::ChartSeries| {
            three_d::view_of(chart).is_none()
                && matches!(
                    chart.plot_type_of(series),
                    ChartType::Line | ChartType::Scatter
                )
        };
        // The trendlines are listed after every series.
        let trends: Vec<(&crate::ir::ChartTrendline, String)> = chart
            .series
            .iter()
            .enumerate()
            .flat_map(|(at, series)| {
                let name: String =
                    (series.name.clone()).unwrap_or_else(|| default_series_name(chart, at));
                series
                    .trendlines
                    .iter()
                    .filter(|trend| !trend.legend_hidden)
                    .map(move |trend| (trend, analysis::trend_name(trend, &name)))
            })
            .collect();
        let wide_keys: bool = items
            .iter()
            .filter(|item| !item.by_point)
            .map(|item| &chart.series[item.series])
            .any(|series| is_line(series) && !series.line_hidden)
            || !trends.is_empty();
        let side: f64 = LEGEND_SQUARE_SHARE * (face.ascent + face.descent);
        let (key_w, key_gap): (f64, f64) = if wide_keys {
            (LEGEND_KEY_LEN_PT, LEGEND_LINE_GAP_PT)
        } else {
            (side, LEGEND_SQUARE_GAP_SHARE * side)
        };
        let entries: Vec<LegendEntry> = items
            .into_iter()
            .map(|item| {
                let series: &crate::ir::ChartSeries = &chart.series[item.series];
                let key: LegendKey = if !item.by_point && is_line(series) {
                    LegendKey::Line {
                        series: item.series,
                        color: item.color,
                    }
                } else if matches!(chart.plot_type_of(series), ChartType::Area) {
                    LegendKey::Square {
                        fill: fill_paint(series, &item.color, None),
                        stroke: bar_outline_stroke(series),
                    }
                } else {
                    let hidden: bool =
                        series.fill_mode == crate::ir::ChartFillMode::Suppressed && !item.by_point;
                    LegendKey::Square {
                        fill: if hidden {
                            "none".to_string()
                        } else if item.by_point {
                            point_paint(series, item.point, &item.color, None)
                        } else {
                            fill_paint(series, &item.color, None)
                        },
                        stroke: if item.by_point {
                            pie::outline_stroke(series, item.point)
                        } else {
                            bar_outline_stroke(series)
                        },
                    }
                };
                LegendEntry {
                    width: key_w + key_gap + face.width(&item.name),
                    lines: vec![item.name.clone()],
                    name: item.name,
                    key,
                }
            })
            .chain(trends.into_iter().map(|(trend, name)| LegendEntry {
                width: key_w + key_gap + face.width(&name),
                lines: vec![name.clone()],
                name,
                key: LegendKey::Trend {
                    stroke: analysis::trend_stroke(trend),
                },
            }))
            .collect();
        if entries.is_empty() {
            return None;
        }
        let mut legend = Legend {
            entries,
            face,
            position: chart.legend_position,
            wide_keys,
            lead_slope: if wide_keys && chart.axis_details.on_slide {
                0.0
            } else {
                SIDE_LEGEND_LEAD_SLOPE
            },
            key_w,
            key_gap,
            key_cell: if wide_keys {
                LEGEND_LINE_CELL_PT
            } else {
                2.0 * side
            },
            row_room: LEGEND_ROW_SHARE * frame.0,
            rows: Vec::new(),
            empty_rows: 0,
            on_slide: chart.axis_details.on_slide,
            whole_names: chart.axis_details.whole_names,
            most_lines: 1,
            free_w: 0.0,
            box_columns: 1,
            overlay: chart.axis_details.legend_overlay,
            stated: chart.axis_details.legend_origin.map(|(x, y)| {
                let (w, h) = chart.axis_details.legend_size.unwrap_or_default();
                Plot {
                    x: x * frame.0,
                    y: y * frame.1,
                    w: w * frame.0,
                    h: h * frame.1,
                }
            }),
            frame,
        };
        if legend.position.is_horizontal() {
            legend.rows = legend.break_rows();
            // PowerPoint keeps the rows that half the chart holds, the last one
            // in part, or under a title in full.
            let titled: bool = ChartTitle::new(chart, frame.0).band > 0.0;
            let most: f64 = if titled {
                frame.1 / 2.0 / legend.row_pitch()
            } else {
                (frame.1 / 2.0 / (legend.row_pitch() + LEGEND_CUT_ROW_PT)).ceil()
            };
            if legend.on_slide
                && legend.stated.is_none()
                && !legend.whole_names
                && legend.rows.len() as f64 > most
            {
                legend.rows.truncate((most as usize).max(1));
                legend.empty_rows = usize::from(most > 1.0);
            }
        }
        let boxed: Option<Plot> = legend.stated_box();
        if let Some(stated) = boxed {
            legend.box_columns = legend.columns_in(stated.w);
        }
        // PowerPoint lists clustered bars last one first in a row as well.
        if chart.axis_details.on_slide
            && legend.position.is_horizontal()
            && (boxed.is_none() || legend.box_columns != 1)
            && chart.chart_type == ChartType::Bar
            && chart.grouping == ChartGrouping::Clustered
        {
            // Trendlines follow the series, whichever way those run.
            let series: usize = families.iter().map(|(len, _)| len).sum();
            legend.entries[..series].reverse();
        }
        // A row that breaks into a single column is listed as one.
        let lone_column: bool = legend.on_slide
            && boxed.is_none()
            && legend.position.is_horizontal()
            && legend.rows.len() > 1
            && legend.rows[0].len() == 1
            && chart.chart_type != ChartType::Bar;
        if lone_column {
            let mut from: usize = 0;
            for (len, last_first) in &families {
                if *last_first {
                    legend.entries[from..from + len].reverse();
                }
                from += len;
            }
        }
        if boxed.map_or(!legend.position.is_horizontal(), |_| {
            legend.box_columns == 1
        }) {
            let mut from: usize = 0;
            for (len, last_first) in families {
                if last_first {
                    legend.entries[from..from + len].reverse();
                }
                from += len;
            }
            let more: f64 = if legend.on_slide {
                SLIDE_SIDE_LEGEND_ROOM_PT
            } else {
                0.0
            };
            // No word of a name that prints whole is broken where the chart has
            // room for it.
            let least: f64 = if legend.whole_names {
                legend.widest_word().min(legend.room_on_chart())
            } else {
                0.0
            };
            let usual: f64 = frame.0 * SIDE_LEGEND_SHARE - SIDE_LEGEND_TRAIL_PT + more;
            legend.wrap_names(usual.max(least));
            legend.free_w = legend.widest_entry();
            if let Some(stated) = boxed {
                legend.wrap_names((stated.w - SIDE_LEGEND_TRAIL_PT / 2.0).max(least));
            }
        } else {
            legend.free_w = legend.widest_entry();
        }
        if legend.whole_names {
            legend.keep_on_chart();
        }
        Some(legend)
    }

    /// How wide an entry of a column may be before it runs off the chart.
    fn room_on_chart(&self) -> f64 {
        let left: f64 = self.stated.map_or(0.0, |stated| stated.x);
        (self.frame.0 - left).max(self.frame.0 / 4.0) - SIDE_LEGEND_TRAIL_PT
    }

    /// The width of an entry of nothing but the widest word of all names.
    fn widest_word(&self) -> f64 {
        let words = (self.entries.iter()).flat_map(|entry| entry.name.split_whitespace());
        let widest: f64 = words.map(|word| self.face.width(word)).fold(0.0, f64::max);
        // A little more, or rounding breaks the word after all.
        self.key_w + self.key_gap + widest + 0.01
    }

    /// Break the names that would run off the chart, or into the next column.
    fn keep_on_chart(&mut self) {
        let most: f64 = self.room_on_chart() + SIDE_LEGEND_TRAIL_PT;
        let room: f64 = match self.stated_box() {
            Some(stated) if self.box_columns == 1 => (stated.w - BOX_COLUMN_LEAD_PT)
                .max(self.widest_word())
                .min(most),
            Some(stated) => (stated.w / self.box_columns as f64 - BOX_COLUMN_LEAD_PT).min(most),
            None if self.position.is_horizontal() => {
                (LEGEND_ROW_SHARE * most).min(most - self.key_lead())
            }
            None => most - SIDE_LEGEND_TRAIL_PT,
        };
        if self.widest_entry() > room {
            self.wrap_names(room.max(self.key_w + self.key_gap + 2.0 * self.face.size));
            if self.position.is_horizontal() && self.stated_box().is_none() {
                self.rows = self.break_rows();
            }
        }
    }

    /// From one row to the next: closer than PowerPoint's where the names print
    /// whole and there are more than half of the chart holds.
    fn row_step(&self) -> f64 {
        if !self.whole_names {
            return self.row_pitch();
        }
        let step: f64 = self.row_pitch() + (self.most_lines - 1) as f64 * self.face.line;
        let below: f64 = self
            .stated
            .map_or(self.frame.1 / 2.0, |stated| self.frame.1 - stated.y);
        step.min(below.max(self.face.line) / self.rows.len().max(1) as f64)
    }

    /// What an entry of a row takes: its key's column and its name.
    fn entry_room(&self, entry: &LegendEntry) -> f64 {
        entry.width - self.key_w - self.key_gap + self.key_cell
    }

    /// What the entries of the legend take in one row.
    fn row_taken(&self) -> f64 {
        self.entries
            .iter()
            .map(|entry| self.entry_room(entry))
            .sum()
    }

    /// The space round each entry of a lone row.
    fn row_space(&self) -> f64 {
        let taken: f64 = self.row_taken();
        let width: f64 = (LEGEND_ROW_STRETCH * taken).min(self.row_room);
        ((width - taken) / (self.entries.len() + 1) as f64).max(0.0)
    }

    /// From the start of an entry to its key.
    fn key_lead(&self) -> f64 {
        (self.key_cell - self.key_w) / 2.0 + LEGEND_KEY_SHIFT_PT
    }

    /// How wide the widest entry of a row is.
    fn column_width(&self) -> f64 {
        self.widest_entry() - self.key_w - self.key_gap + self.key_cell
    }

    /// One row, or as few as leave each column room for the widest entry.
    fn break_rows(&self) -> Vec<Vec<usize>> {
        let all: Vec<usize> = (0..self.entries.len()).collect();
        if self.row_taken() <= self.row_room {
            return vec![all];
        }
        let most: usize = ((self.row_room - LEGEND_GRID_SPARE_PT) / self.column_width())
            .floor()
            .max(1.0) as usize;
        let rows: usize = all.len().div_ceil(most);
        all.chunks(all.len().div_ceil(rows))
            .map(<[usize]>::to_vec)
            .collect()
    }

    fn widest_entry(&self) -> f64 {
        self.entries
            .iter()
            .map(|entry| entry.width)
            .fold(0.0, f64::max)
    }

    /// How much nearer the edge the rows stand than a lone one.
    fn grid_drop(&self) -> f64 {
        if self.rows.len() > 1 {
            LEGEND_GRID_DROP_PT
        } else {
            0.0
        }
    }

    fn row_pitch(&self) -> f64 {
        self.face.line + SIDE_LEGEND_ROW_PT
    }

    /// The box the file states with a size.
    fn stated_box(&self) -> Option<Plot> {
        self.stated
            .filter(|stated| stated.w > 0.0 && stated.h > 0.0)
    }

    /// How many columns the entries fill in a stated box `width` wide: one row
    /// where they all fit side by side, else as few columns as keep the rows
    /// that the most columns would give.
    fn columns_in(&self, width: f64) -> usize {
        let count: usize = self.entries.len();
        let taken: f64 = self.entries.iter().map(|entry| entry.width).sum::<f64>()
            + count as f64 * BOX_ENTRY_SPACE_PT;
        if taken <= width {
            return count;
        }
        let space: f64 = BOX_ENTRY_SPACE_PT + self.side_space();
        let most: usize =
            ((width / (self.widest_entry() + space)).floor() as usize).clamp(1, count);
        count.div_ceil(count.div_ceil(most))
    }

    /// What an entry of a legend beside the plot takes on top of one above or
    /// below it.
    fn side_space(&self) -> f64 {
        if self.position.is_horizontal() {
            0.0
        } else {
            BOX_SIDE_ENTRY_SPACE_PT
        }
    }

    /// Break the names that overrun a side legend's `max_w`.
    fn wrap_names(&mut self, max_w: f64) {
        let lead: f64 = self.key_w + self.key_gap;
        let room: f64 = max_w - lead;
        if room <= 0.0 {
            return;
        }
        let face: Face = self.face;
        for entry in &mut self.entries {
            entry.lines = if self.on_slide {
                flowed_lines(&entry.name, room, &face)
            } else {
                wrapped_at_spaces(&entry.name, room, &|line| face.width(line))
            };
            entry.width = lead + face.widest(&entry.lines);
        }
        let lines = self.entries.iter().map(|entry| entry.lines.len());
        self.most_lines = lines.max().unwrap_or(1);
    }

    fn entry_height(&self, entry: &LegendEntry) -> f64 {
        let lines: usize = if self.on_slide && !self.whole_names {
            self.most_lines
        } else {
            entry.lines.len()
        };
        lines as f64 * self.face.line + SIDE_LEGEND_ROW_PT
    }

    /// What the legend takes off the plot's `(left, top, right, bottom)`,
    /// for a side legend as the distance between plot and chart area.
    fn bands(&self) -> (f64, f64, f64, f64) {
        if self.overlay {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let lead: f64 = if self.wide_keys {
            SIDE_LEGEND_LEAD_PT.1
        } else {
            SIDE_LEGEND_LEAD_PT.0
        };
        let side: f64 = lead
            + self.free_w
            + SIDE_LEGEND_TRAIL_PT
            + self.lead_slope * (self.face.size - CHART_DEFAULT_TEXT_PT);
        let row: f64 = (self.rows.len() + self.empty_rows).max(1) as f64 * self.row_step()
            + LEGEND_ROW_BAND_PT
            - SIDE_LEGEND_ROW_PT
            - self.grid_drop();
        match self.position {
            LegendPosition::Left => (side - PLOT_INSET_PT, 0.0, 0.0, 0.0),
            LegendPosition::Right => (0.0, 0.0, side - PLOT_INSET_PT, 0.0),
            // A legend in the corner keeps the plot clear of its row as well
            // as of its column.
            LegendPosition::TopRight => (
                0.0,
                (self.entries.iter())
                    .map(|entry| self.entry_height(entry))
                    .sum::<f64>()
                    .min(if self.whole_names {
                        self.frame.1 / 2.0
                    } else {
                        f64::INFINITY
                    }),
                side - PLOT_INSET_PT,
                TOP_RIGHT_LEGEND_FOOT_PT,
            ),
            LegendPosition::Top => (0.0, row, 0.0, 0.0),
            LegendPosition::Bottom => (0.0, 0.0, 0.0, row),
        }
    }

    fn write(&self, out: &mut String, chart: &Chart, frame: (f64, f64), title_band: f64) {
        let attrs: String = with_part_face(
            chart_legend_text_attrs(chart),
            chart,
            &chart.axis_details.typefaces.legend,
        );
        if let Some(stated) = self.stated_box() {
            self.write_box(out, chart, stated, &attrs);
        } else if self.position.is_horizontal() {
            self.write_rows(out, chart, frame, title_band, &attrs);
        } else {
            self.write_column(out, chart, frame, title_band, &attrs);
        }
    }

    fn write_rows(
        &self,
        out: &mut String,
        chart: &Chart,
        (w, h): (f64, f64),
        title_band: f64,
        attrs: &str,
    ) {
        let pitch: f64 = self.row_step();
        let line: f64 = self.face.line.min(pitch / self.most_lines as f64);
        let below: f64 = (self.rows.len() + self.empty_rows - 1) as f64 * pitch
            + if self.whole_names {
                (self.most_lines - 1) as f64 * line
            } else {
                0.0
            };
        let first: f64 = match (self.stated, self.position) {
            (Some(stated), _) => {
                stated.y + LEGEND_ROW_BAND_PT / 4.0 + self.face.ascent - STATED_ROW_LIFT_PT
            }
            (None, LegendPosition::Top) => title_band + LEGEND_ROW_LEAD_PT + self.face.ascent,
            _ => h - LEGEND_ROW_TRAIL_PT + self.grid_drop() - self.face.descent - below,
        };
        // Several rows stand in columns, side by side.
        let column: Option<f64> = (self.rows.len() > 1).then(|| self.column_width());
        let space: f64 = column.map_or_else(|| self.row_space(), |_| 0.0);
        let legend_w: f64 = match column {
            Some(column) => column * self.rows[0].len() as f64,
            None => self.row_taken() + (self.entries.len() + 1) as f64 * space,
        };
        let left: f64 = self
            .stated
            .map_or(w / 2.0 - legend_w / 2.0, |stated| stated.x)
            + space
            + self.key_lead();
        for (number, row) in self.rows.iter().enumerate() {
            let mut x: f64 = left;
            for index in row {
                let entry: &LegendEntry = &self.entries[*index];
                let baseline: f64 = first + number as f64 * pitch;
                self.write_entry(out, chart, entry, (x, baseline), line, attrs);
                x += column.unwrap_or_else(|| self.entry_room(entry) + space);
            }
        }
        // The rows list the entries in order.
        let shown: usize = self.rows.iter().map(Vec::len).sum();
        Self::note_left_out(out, self.entries.iter().skip(shown));
    }

    /// Spread the entries over the box the file states: as many rows as it has
    /// room for, all as high, and columns all as wide, or one row whose
    /// entries stand equally far apart.
    fn write_box(&self, out: &mut String, chart: &Chart, stated: Plot, attrs: &str) {
        let count: usize = self.entries.len();
        let lines: usize = self
            .entries
            .iter()
            .map(|entry| entry.lines.len())
            .max()
            .unwrap_or(1);
        let lower_lines: f64 = lines.saturating_sub(1) as f64 * self.face.line;
        let columns: usize = self.box_columns.clamp(1, count);
        let least: f64 = BOX_ROW_SHARE * self.face.size + BOX_LOWER_LINE_SHARE * lower_lines;
        let needed: usize = count.div_ceil(columns);
        let rows: usize = if self.whole_names {
            needed
        } else {
            ((stated.h / least).floor() as usize).clamp(1, needed)
        };
        let row_h: f64 = stated.h / rows as f64;
        let line: f64 = if self.whole_names {
            self.face.line.min(row_h / lines as f64)
        } else {
            self.face.line
        };
        let lower_lines: f64 = lines.saturating_sub(1) as f64 * line;
        let baseline = |row: usize| {
            stated.y + (row as f64 + 0.5) * row_h - lower_lines / 2.0 + self.key_drop()
        };
        if columns == count && count > 1 {
            let taken: f64 = self.entries.iter().map(|entry| entry.width).sum::<f64>()
                + count as f64 * BOX_ENTRY_SPACE_PT;
            let gap: f64 = ((stated.w - taken) / (count + 1) as f64).max(0.0);
            let mut x: f64 = stated.x + gap + BOX_ROW_LEAD_PT;
            for entry in &self.entries {
                self.write_entry(out, chart, entry, (x, baseline(0)), line, attrs);
                x += entry.width + BOX_ENTRY_SPACE_PT + gap;
            }
            return;
        }
        let column_w: f64 = stated.w / columns as f64;
        let lead: f64 =
            (column_w - self.widest_entry() - self.side_space()) / 2.0 + BOX_COLUMN_LEAD_PT;
        let shown: usize = if self.whole_names {
            count
        } else {
            rows * columns
        };
        for (at, entry) in self.entries.iter().take(shown).enumerate() {
            let x: f64 = stated.x + (at % columns) as f64 * column_w + lead;
            self.write_entry(out, chart, entry, (x, baseline(at / columns)), line, attrs);
        }
        Self::note_left_out(out, self.entries.iter().skip(shown));
    }

    fn write_column(
        &self,
        out: &mut String,
        chart: &Chart,
        (w, h): (f64, f64),
        title_band: f64,
        attrs: &str,
    ) {
        let (top, foot): (f64, f64) = (title_band, h);
        let room: f64 = match self.stated {
            Some(_) => h,
            None => foot - top - PLOT_INSET_PT,
        };
        let mut shown: usize = 0;
        let mut height: f64 = 0.0;
        for entry in &self.entries {
            if shown > 0 && height + self.entry_height(entry) > room && !self.whole_names {
                break;
            }
            height += self.entry_height(entry);
            shown += 1;
        }
        // Where all names are to print, those the chart has no room for stand
        // closer together.
        let squeeze: f64 = match self.stated {
            _ if !self.whole_names || height <= 0.0 => 1.0,
            Some(stated) => {
                let below: f64 = h - stated.y - self.face.line / 2.0;
                (below.max(self.face.line) / height).min(1.0)
            }
            None => (room.max(self.face.line) / height).min(1.0),
        };
        let height: f64 = height * squeeze;
        let line: f64 = self.face.line * squeeze;
        let x: f64 = match (self.stated, self.position) {
            (Some(stated), _) => stated.x + STATED_COLUMN_LEAD_PT,
            (None, LegendPosition::Left) => SIDE_LEGEND_EDGE_PT + self.key_lead(),
            _ => w - SIDE_LEGEND_TRAIL_PT - self.widest_entry(),
        };
        let mut y: f64 = match (self.stated, self.position) {
            (Some(stated), _) => stated.y,
            (None, LegendPosition::TopRight) => {
                top + LEGEND_ROW_LEAD_PT + 0.3 - SIDE_LEGEND_ROW_PT / 2.0
            }
            _ => ((top + foot - height) / 2.0).max(top.min(h)),
        };
        for entry in self.entries.iter().take(shown) {
            let baseline: f64 = y + self.row_pitch() * squeeze / 2.0 + self.key_drop();
            self.write_entry(out, chart, entry, (x, baseline), line, attrs);
            y += self.entry_height(entry) * squeeze;
        }
        Self::note_left_out(out, self.entries.iter().skip(shown));
    }

    /// From a key's middle down to its entry's baseline.
    fn key_drop(&self) -> f64 {
        0.29 * self.face.size
    }

    fn write_entry(
        &self,
        out: &mut String,
        chart: &Chart,
        entry: &LegendEntry,
        (x, baseline): (f64, f64),
        line_h: f64,
        attrs: &str,
    ) {
        let middle: f64 = baseline - self.key_drop();
        match &entry.key {
            LegendKey::Square { fill, stroke } => {
                let side: f64 = LEGEND_SQUARE_SHARE * (self.face.ascent + self.face.descent);
                let _ = writeln!(
                    out,
                    "#place(top + left, dx: {}pt, dy: {}pt, rect(width: {}pt, height: {}pt, fill: {fill}, stroke: {stroke}))",
                    format_f64(x),
                    format_f64(middle - side / 2.0),
                    format_f64(self.key_w),
                    format_f64(side),
                );
            }
            LegendKey::Trend { stroke } => {
                if let Some(stroke) = stroke {
                    write_rule(out, (x, middle), (x + self.key_w, middle), stroke);
                }
            }
            LegendKey::Line { series, color } => {
                let s: &crate::ir::ChartSeries = &chart.series[*series];
                if !s.line_hidden {
                    write_rule(
                        out,
                        (x, middle),
                        (x + self.key_w, middle),
                        &line_stroke(s, color),
                    );
                }
                let size: f64 = series_marker_size_pt(s).min(legend_marker_cap_pt(self.face.size));
                out.push_str(&marker_markup(
                    *series,
                    s,
                    (x + self.key_w / 2.0, middle),
                    color,
                    size,
                ));
            }
        }
        chart_comments::begin(out, Role::Legend, &entry.name);
        for (number, line) in entry.lines.iter().enumerate() {
            write_text(
                out,
                (
                    x + self.key_w + self.key_gap,
                    baseline + number as f64 * line_h,
                ),
                Anchor::Left,
                entry.width,
                self.face.size,
                attrs,
                &escape_typst(line),
            );
        }
        chart_comments::end(out);
    }

    /// Say which `entries` the legend has no room for.
    fn note_left_out<'e>(out: &mut String, entries: impl Iterator<Item = &'e LegendEntry>) {
        for entry in entries {
            chart_comments::left_out(out, Role::Legend, &entry.name);
        }
    }
}

/// How the category labels stand under a plot `plot_w` wide.
///
/// Turned labels longer than about half of the chart's free height `free_h`
/// are cut short.
fn plan_categories(chart: &Chart, face: &Face, plot_w: f64, free_h: f64) -> CategoryPlan {
    let mut plan: CategoryPlan = arrange_categories(chart, face, plot_w);
    if chart.axis_details.whole_names {
        let reach: f64 = free_h / 2.0 - PLOT_INSET_PT;
        return hold_whole(chart, plan, face, plot_w, reach);
    }
    if let Some(deg) = plan.turn {
        let turn: f64 = deg.to_radians();
        let on_slide: bool = chart.axis_details.on_slide;
        let lean: f64 = if on_slide {
            (SLIDE_LABEL_LEAN.0 * face.size - SLIDE_LABEL_LEAN.1).max(0.0)
        } else {
            TURNED_LABEL_LEAN_PT
        };
        let reach: f64 = free_h / 2.0 - PLOT_INSET_PT - lean * turn.cos().abs();
        let longest: f64 = (reach / turn.sin().abs().max(0.01)).max(0.0);
        for line in plan.labels.iter_mut().flat_map(|(_, lines)| lines) {
            if on_slide {
                shorten_at_words(line, face, longest);
            } else {
                shorten(line, face, longest);
            }
        }
    }
    plan
}

/// `plan` where all its labels stand whole within `reach` below the plot, or
/// else all of them upright, on as many lines as that takes: PowerPoint would
/// cut them or leave some out.
fn hold_whole(
    chart: &Chart,
    plan: CategoryPlan,
    face: &Face,
    plot_w: f64,
    reach: f64,
) -> CategoryPlan {
    let texts: Vec<String> = chart
        .categories
        .iter()
        .map(|category| formatted_category_axis_label(chart, category))
        .collect();
    // Dates left out can be read off the ones beside them.
    let is_date: bool = date_axis_labels_shown(chart, plot_w).is_some();
    let fits: bool = match plan.turn {
        None => plan.lines() as f64 * face.line <= reach.max(face.line),
        Some(deg) => {
            let turn: f64 = deg.to_radians();
            let across: f64 = (face.ascent + face.descent) * turn.cos().abs();
            face.label_gap() + face.widest(&texts) * turn.sin().abs() + across <= reach
        }
    };
    if fits && (is_date || plan.labels.len() >= texts.len()) {
        return plan;
    }
    // At least a few letters to a line, over the plot where need be.
    let room: f64 = reach - face.label_gap();
    let longest: f64 = room.max(LEAST_WHOLE_LINE_EM * face.size);
    let labels: Vec<(usize, Vec<String>)> = texts
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let mut lines: Vec<String> = flowed_lines(text, longest, face);
            if lines.is_empty() {
                lines.push(String::new());
            }
            (index, lines)
        })
        .collect();
    let most: usize = labels
        .iter()
        .map(|(_, lines)| lines.len())
        .max()
        .unwrap_or(1);
    let slot: f64 = plot_w / category_spans(chart).max(1.0);
    CategoryPlan {
        labels,
        turn: Some(match plan.turn {
            Some(deg) if deg > 0.0 => 90.0,
            _ => -90.0,
        }),
        pitch: face.line.min(slot / most as f64),
        lift: longest - room,
    }
}

/// Cut turned labels that run past `room` below a plot whose place is stated,
/// which cannot make way for them.
fn cut_to_room(chart: &Chart, plan: &mut CategoryPlan, face: &Face, plot_w: f64, room: f64) {
    if chart.axis_details.whole_names {
        let held = CategoryPlan {
            labels: std::mem::take(&mut plan.labels),
            ..*plan
        };
        *plan = hold_whole(chart, held, face, plot_w, room);
        return;
    }
    let Some(deg) = plan.turn else { return };
    let turn: f64 = deg.to_radians();
    let reach: f64 = room - face.label_gap() - (face.ascent + face.descent) * turn.cos().abs();
    let longest: f64 = reach / turn.sin().abs().max(0.01);
    // With no room for a few letters the labels are left to overrun.
    if longest < 2.0 * face.size {
        return;
    }
    for line in plan.labels.iter_mut().flat_map(|(_, lines)| lines) {
        if chart.axis_details.on_slide {
            shorten_at_words(line, face, longest);
        } else {
            shorten(line, face, longest);
        }
    }
}

/// Cut `text` short with an ellipsis where it is wider than `max_w`: after its
/// last word that fits, or inside the first one, which keeps a letter.
fn shorten_at_words(text: &mut String, face: &Face, max_w: f64) {
    let mut cut: String = text.clone();
    shorten(&mut cut, face, max_w);
    if cut == *text {
        return;
    }
    let kept: usize = cut.len() - ELLIPSIS.len();
    let whole_word: bool = text[kept..].starts_with(char::is_whitespace);
    let end: usize = if whole_word {
        kept
    } else {
        text[..kept]
            .rfind(char::is_whitespace)
            .filter(|end| !text[..*end].trim().is_empty())
            .unwrap_or(kept)
    };
    let first: usize = text.chars().next().map_or(0, char::len_utf8);
    text.truncate(end.max(first));
    text.truncate(text.trim_end().len());
    text.push_str(ELLIPSIS);
}

/// [`side_label_lines`], or where names print whole as many lines as this one
/// takes, up to `widest_w` wide where one of its words needs that.
fn name_lines(
    chart: &Chart,
    text: &str,
    (max_w, widest_w): (f64, f64),
    most: usize,
    face: &Face,
) -> Vec<String> {
    if !chart.axis_details.whole_names {
        return side_label_lines(text, max_w, most, face);
    }
    let widest: f64 = (text.split_whitespace())
        .map(|word| face.width(word))
        .fold(0.0, f64::max);
    flowed_lines(text, max_w.max((widest + 0.1).min(widest_w)), face)
}

/// The lines of a label beside the plot, at most `most` of them: what is left
/// over goes on after the last, cut short.
fn side_label_lines(text: &str, max_w: f64, most: usize, face: &Face) -> Vec<String> {
    let mut lines: Vec<String> = if most == usize::MAX {
        broken_lines(text, max_w, face)
    } else {
        flowed_lines(text, max_w, face)
    };
    if lines.len() <= most.max(1) {
        return lines;
    }
    lines.truncate(most.max(1) - 1);
    let mut last: String = lines_rest(text, &lines);
    shorten_at_words(&mut last, face, max_w);
    lines.push(last);
    lines
}

/// What of `text` is left after `lines`, which hold it from its start in
/// letters other than spaces.
fn lines_rest(text: &str, lines: &[String]) -> String {
    let taken: usize = lines
        .iter()
        .flat_map(|line| line.chars())
        .filter(|letter| !letter.is_whitespace())
        .count();
    let rest: usize = text
        .char_indices()
        .filter(|(_, letter)| !letter.is_whitespace())
        .nth(taken)
        .map_or(text.len(), |(start, _)| start);
    text[rest..].to_string()
}

/// Cut `text` short with an ellipsis where it is wider than `max_w`.
fn shorten(text: &mut String, face: &Face, max_w: f64) {
    if face.width(text) <= max_w {
        return;
    }
    let ellipsis: f64 = face.width(ELLIPSIS);
    let ends: Vec<usize> = text.char_indices().map(|(end, _)| end).collect();
    // How many letters can stay, by halves: measuring at every letter of a
    // very long label takes time that grows with its square.
    let kept: usize =
        ends.partition_point(|end| *end == 0 || face.width(&text[..*end]) + ellipsis <= max_w);
    text.truncate(ends.get(kept.saturating_sub(1)).copied().unwrap_or(0));
    text.push_str(ELLIPSIS);
}

fn arrange_categories(chart: &Chart, face: &Face, plot_w: f64) -> CategoryPlan {
    let texts: Vec<String> = chart
        .categories
        .iter()
        .map(|category| formatted_category_axis_label(chart, category))
        .collect();
    let count: usize = texts.len().max(1);
    let band: f64 = plot_w / category_spans(chart).max(1.0);
    let on_slide: bool = chart.axis_details.on_slide;
    let turned_pitch: f64 = if on_slide {
        SLIDE_TURNED_PITCH_EM * face.size
    } else {
        1.22 * face.size
    };
    let one_line = |step: usize, turn: Option<f64>| -> CategoryPlan {
        CategoryPlan {
            labels: (0..texts.len())
                .step_by(step.max(1))
                .map(|index| (index, vec![texts[index].clone()]))
                .collect(),
            turn,
            pitch: 0.0,
            lift: 0.0,
        }
    };
    let widest: f64 = face.widest(&texts);
    // Level labels on a slide may touch.
    let gap: f64 = if on_slide {
        0.0
    } else {
        FLAT_LABEL_GAP_EM * face.size
    };
    // A slide breaks dates at their spaces as it does other names, where all
    // of them show and their words fit.
    let slot: f64 = slide_slot(chart, plot_w, band);
    let breaks_dates: bool = on_slide
        && chart.category_axis_label_rotation_deg.is_none()
        && (texts.iter().flat_map(|text| text.split_whitespace()))
            .all(|word| face.width(word) <= slot);
    if let Some(shown) = date_axis_labels_shown(chart, plot_w)
        && !(breaks_dates && shown.iter().all(|shown| *shown))
    {
        let labels: Vec<(usize, Vec<String>)> = (0..texts.len())
            .filter(|index| shown.get(*index).copied().unwrap_or(true))
            .map(|index| (index, vec![texts[index].clone()]))
            .collect();
        let step: usize = match labels[..] {
            [(first, _), (second, _), ..] => second - first,
            _ => 1,
        };
        let pitch: f64 = band * step as f64;
        let turn: Option<f64> = match chart.category_axis_label_rotation_deg {
            Some(deg) if deg != 0.0 => Some(deg),
            Some(_) => None,
            None if widest + DATE_LABEL_GAP_EM * face.size <= pitch => None,
            None if pitch * HALF_TURN_DEG.to_radians().sin() >= DATE_LEAN_EM * face.size => {
                Some(-HALF_TURN_DEG)
            }
            None => Some(-90.0),
        };
        return CategoryPlan {
            labels,
            turn,
            pitch: 0.0,
            lift: 0.0,
        };
    }
    let bands =
        |extent: f64| -> usize { ((extent / band - 1e-9).ceil().max(1.0) as usize).min(count) };
    let stated_step: Option<usize> = chart.axis_details.category_label_skip;
    if let Some(deg) = chart
        .category_axis_label_rotation_deg
        .filter(|deg| *deg != 0.0)
    {
        return one_line(
            stated_step.unwrap_or_else(|| bands(turned_pitch)),
            Some(deg),
        );
    }
    let step: usize = stated_step.unwrap_or(1);
    let band: f64 = slot;
    let room: f64 = band * step as f64;
    if widest <= room {
        return one_line(step, None);
    }
    // Labels that fit once broken at their spaces are broken.
    let shown: Vec<usize> = (0..texts.len()).step_by(step).collect();
    let words_fit: bool = shown.iter().all(|index| {
        texts[*index]
            .split_whitespace()
            .all(|word| face.width(word) <= room)
    });
    if words_fit {
        return CategoryPlan {
            labels: shown
                .iter()
                .map(|index| {
                    let lines: Vec<String> =
                        wrapped_at_spaces(&texts[*index], room, &|line| face.width(line));
                    (*index, lines)
                })
                .collect(),
            turn: None,
            pitch: 0.0,
            lift: 0.0,
        };
    }
    // Under outer levels the labels no line holds stand upright.
    if !chart.axis_details.category_levels.is_empty() {
        return one_line(step, Some(-90.0));
    }
    // Labels no line holds lean halfway, and stand upright where their
    // slots are too narrow even for that.
    let slanted: bool = room * HALF_TURN_DEG.to_radians().sin() >= face.line;
    let turned_only: Option<f64> = chart
        .category_axis_label_rotation_deg
        .is_none()
        .then_some(if slanted { -HALF_TURN_DEG } else { -90.0 });
    if stated_step.is_some() || (slanted && turned_only.is_some()) {
        return one_line(step, turned_only);
    }
    let flat: usize = bands(widest + gap);
    let turned: usize = bands(turned_pitch);
    if turned < flat && turned_only.is_some() {
        // With some labels left out a slide's others may have room to lean.
        let pitch: f64 = room * turned as f64;
        let leans: bool = on_slide && pitch * HALF_TURN_DEG.to_radians().sin() >= face.line;
        one_line(
            turned,
            if leans {
                Some(-HALF_TURN_DEG)
            } else {
                turned_only
            },
        )
    } else {
        one_line(flat, None)
    }
}

/// The room of one level label, of slots `band` wide.
fn slide_slot(chart: &Chart, plot_w: f64, band: f64) -> f64 {
    if chart.axis_details.on_slide && points_on_ticks(chart) {
        // The end labels have half a slot inside the plot.
        plot_w / (chart.categories.len() as f64 - 0.5)
    } else {
        band
    }
}

/// How many slots of a bar chart share a label: slots shorter than a line show
/// every other label, or fewer.
fn side_label_step(details: &crate::ir::ChartAxisDetails, face: &Face, slot: f64) -> usize {
    details
        .category_label_skip
        .unwrap_or_else(|| ((face.ascent + face.descent) / slot).ceil() as usize)
        .max(1)
}

/// Whether the points stand on the category ticks rather than between them:
/// never over a data table, whose columns are the categories'.
fn points_on_ticks(chart: &Chart) -> bool {
    chart.axis_details.category_points_on_ticks
        && chart.data_table.is_none()
        && chart.categories.len() >= 2
        && match chart.chart_type {
            ChartType::Bar => false,
            // Columns read against the other axis are cut at the plot's sides.
            ChartType::Column => {
                let mut first_axis = (chart.series.iter())
                    .filter(|series| series.value_axis == ChartValueAxisRole::Primary)
                    .peekable();
                chart.axis_details.on_slide
                    && first_axis.peek().is_some()
                    && first_axis.all(|series| {
                        matches!(
                            chart.plot_type_of(series),
                            ChartType::Line | ChartType::Area
                        )
                    })
            }
            _ => true,
        }
}

/// How many category bands the plot is divided into.
fn category_spans(chart: &Chart) -> f64 {
    let count: f64 = chart.categories.len().max(1) as f64;
    if points_on_ticks(chart) {
        count - 1.0
    } else {
        count
    }
}

/// The band the category labels take under the plot, edge clearance included.
fn category_band(chart: &Chart, plan: &CategoryPlan, face: &Face) -> f64 {
    match plan.turn {
        None => {
            let lines: usize = plan
                .labels
                .iter()
                .map(|(_, lines)| lines.len())
                .max()
                .unwrap_or(1);
            LABEL_EDGE_PT + face.drop() + face.descent + lines.saturating_sub(1) as f64 * face.line
        }
        Some(deg) => {
            let widest: f64 = plan
                .labels
                .iter()
                .map(|(_, lines)| face.widest_seated(chart, lines))
                .fold(0.0, f64::max);
            let turn: f64 = deg.to_radians();
            LABEL_EDGE_PT + face.label_gap() + widest * turn.sin().abs() - plan.lift
                + (face.ascent + face.descent) * turn.cos().abs()
        }
    }
}

/// How far leaning labels reach past the plot's left and right edges, edge
/// clearance included: the first one when they read upwards, the last one
/// when they read downwards.
fn slant_overhang(plan: &CategoryPlan, face: &Face, chart: &Chart, plot_w: f64) -> (f64, f64) {
    let Some(deg) = plan.turn.filter(|deg| deg.abs() < 89.0) else {
        return (0.0, 0.0);
    };
    let spans: f64 = category_spans(chart).max(1.0);
    let slot: f64 = plot_w / spans;
    let first: f64 = if points_on_ticks(chart) {
        0.0
    } else {
        slot / 2.0
    };
    let turn: f64 = deg.to_radians();
    let count: usize = chart.categories.len();
    let reach = |(index, lines): &(usize, Vec<String>)| -> f64 {
        let index: &usize = &if chart.axis_details.pose.category_reversed {
            count.saturating_sub(index + 1)
        } else {
            *index
        };
        let from_edge: f64 = if deg < 0.0 {
            first + *index as f64 * slot
        } else {
            plot_w - first - *index as f64 * slot
        };
        LABEL_EDGE_PT + face.widest_seated(chart, lines) * turn.cos() + LEAN_OVERHANG_PT - from_edge
    };
    // PowerPoint makes way for the label nearest the edge alone, and lets a
    // longer one behind it run past the chart's.
    let nearest: Option<f64> = if (deg < 0.0) != chart.axis_details.pose.category_reversed {
        plan.labels.first().map(reach)
    } else {
        plan.labels.last().map(reach)
    };
    let widest: f64 = if chart.axis_details.on_slide {
        nearest.unwrap_or(0.0).max(0.0)
    } else {
        plan.labels.iter().map(reach).fold(0.0, f64::max)
    };
    if deg < 0.0 {
        (widest, 0.0)
    } else {
        (0.0, widest)
    }
}

/// Set the category labels of a vertical plot where `place` puts each: it is
/// given the label's number and half its width, zero for a turned one.
fn write_category_labels(
    out: &mut String,
    chart: &Chart,
    plan: &CategoryPlan,
    face: &Face,
    place: &dyn Fn(usize, f64) -> (f64, f64),
    on_top: bool,
) {
    let attrs: String = chart_category_text_attrs(chart);
    note_skipped_categories(out, chart, |index| {
        plan.labels.iter().any(|(shown, _)| *shown == index)
    });
    for (index, lines) in &plan.labels {
        begin_category(out, chart, *index);
        let half_w: f64 = if plan.turn.is_some() {
            0.0
        } else {
            face.widest(lines) / 2.0
        };
        let (x, axis_y): (f64, f64) = place(*index, half_w);
        if let Some(deg) = plan.turn {
            // MuPDF draws the hinted glyphs of some fonts as large blots at
            // exactly half a right angle.
            let deg: f64 = if chart.axis_details.on_slide && deg.abs() == HALF_TURN_DEG {
                deg + HALF_TURN_NUDGE_DEG.copysign(deg)
            } else {
                deg
            };
            // Text read upwards ends at the axis, text read downwards starts
            // there; both centre on their category.
            let edge: f64 = if on_top {
                axis_y - face.label_gap()
            } else {
                axis_y + face.label_gap()
            };
            let anchor: Anchor = if (deg < 0.0) != on_top {
                Anchor::Right
            } else {
                Anchor::Left
            };
            let turn: f64 = deg.to_radians();
            let middle: f64 = lines.len().saturating_sub(1) as f64 / 2.0;
            for (number, label) in lines.iter().enumerate() {
                if label.is_empty() {
                    continue;
                }
                // The next line of text read upwards stands to its right.
                let aside: f64 = (number as f64 - middle) * plan.pitch;
                let seat: f64 = face.seat();
                // PowerPoint seats a cut label by what is left of its words: the
                // dots reach past where the label would end.
                let hang: f64 = if chart.axis_details.on_slide
                    && matches!(anchor, Anchor::Right)
                    && label.ends_with('…')
                {
                    face.width("…")
                } else {
                    0.0
                };
                write_turned_text(
                    out,
                    (
                        x - (seat + aside) * turn.sin() + hang * turn.cos(),
                        edge - plan.lift
                            + (face.ascent * turn.cos().abs()).min(face.ascent)
                            + hang * turn.sin(),
                    ),
                    deg,
                    anchor,
                    (face.width(label), face.size),
                    &attrs,
                    &escape_category_axis_label(label),
                );
            }
            chart_comments::end(out);
            continue;
        }
        for (number, line) in lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let baseline: f64 = if on_top {
                axis_y
                    - face.label_gap()
                    - face.descent
                    - (lines.len() - 1 - number) as f64 * face.line
            } else {
                axis_y + face.drop() + number as f64 * face.line
            };
            write_text(
                out,
                (x, baseline),
                Anchor::Center,
                face.width(line),
                face.size,
                &attrs,
                &escape_category_axis_label(line),
            );
        }
        chart_comments::end(out);
    }
}

impl CategoryPlan {
    /// The lines of the tallest label.
    fn lines(&self) -> usize {
        self.labels
            .iter()
            .map(|(_, lines)| lines.len())
            .max()
            .unwrap_or(1)
    }

    /// How far the first and the last label reach past their categories,
    /// which stand on the plot's edges.
    fn end_reach(&self, face: &Face) -> (f64, f64) {
        match self.turn {
            Some(deg) => {
                let across: f64 = (face.ascent + face.descent) * deg.to_radians().cos().abs();
                (across, across)
            }
            None => {
                let half = |label: Option<&(usize, Vec<String>)>| -> f64 {
                    label.map_or(0.0, |(_, lines)| face.widest(lines) / 2.0)
                };
                (half(self.labels.first()), half(self.labels.last()))
            }
        }
    }
}

/// The extent left for the plot along one direction, when tick labels stand
/// at an axis that crosses inside it: the part of the plot beyond the axis,
/// `share` of it, already holds some or all of the labels' `band`.
fn run_beside_crossing(room: f64, band: f64, share: f64) -> f64 {
    let run: f64 = room - PLOT_INSET_PT;
    if share * run >= band - PLOT_INSET_PT {
        run
    } else {
        (room - band) / (1.0 - share).max(0.05)
    }
}

/// Whether PowerPoint reads bars against the other value axis because their
/// own, the second one, is deleted. Bars that would stand on the first axis'
/// ones then are left alone.
fn reads_one_scale(chart: &Chart) -> bool {
    chart.axis_details.on_slide
        && !chart.value_axis_deleted
        && chart_secondary_axis(chart).is_some_and(|axis| axis.deleted)
        && (chart.grouping == ChartGrouping::Clustered
            || chart.grouping != ChartGrouping::PercentStacked
                && (chart.series.iter())
                    .filter(|series| series.value_axis == ChartValueAxisRole::Secondary)
                    .all(|series| !stacks(chart, series)))
}

/// Draw `chart` over a frame `(width, height)`.
pub(super) fn generate(out: &mut String, chart: &Chart, frame: (f64, f64)) {
    let chart: &Chart = &with_windows_defaults(chart);
    if let Some(plan) = ex::plan_of(chart) {
        return ex::generate(out, chart, plan, frame);
    }
    if pie::lays_out(chart) {
        return pie::generate(out, chart, frame);
    }
    if radar::lays_out(chart) {
        return radar::generate(out, chart, frame);
    }
    let (frame_w, frame_h): (f64, f64) = frame;
    let details: &crate::ir::ChartAxisDetails = &chart.axis_details;
    let pose: &crate::ir::ChartAxisPose = &details.pose;
    let horizontal: bool = matches!(chart.chart_type, ChartType::Bar);
    let xy: bool = is_xy_chart(chart);
    let x_chart: Option<Chart> =
        xy.then(|| analysis::scaled_chart(chart, x_axis_chart(chart), true));
    // What the automatic value axes have to reach.
    let mut scaled: Chart = analysis::scaled_chart(chart, chart.clone(), false);
    let view: Option<crate::ir::ChartView3d> = three_d::view_of(chart);
    if view.is_some() {
        scaled = three_d::without_headroom(scaled);
    }
    // PowerPoint reads the bars of a deleted second axis against the one left.
    let one_scale: bool = reads_one_scale(chart);
    if one_scale {
        for series in &mut scaled.series {
            series.value_axis = ChartValueAxisRole::Primary;
        }
    }
    let scaled: &Chart = &scaled;

    let value_face = Face::new(
        chart.value_axis_font_family(),
        chart
            .text_style
            .resolved_bold(chart.value_axis_text_style)
            .unwrap_or(false),
        chart_axis_text_pt(chart, chart.value_axis_text_style),
    );
    let category_face = Face::new(
        chart.category_axis_font_family(),
        chart
            .text_style
            .resolved_bold(chart.category_axis_text_style)
            .unwrap_or(false),
        chart_axis_text_pt(chart, chart.category_axis_text_style),
    )
    .offset_by(chart.axis_details.category_label_offset);
    let value_labels: bool = !chart.value_axis_deleted && !details.value_labels_hidden;
    // A data table's header row names the categories of a vertical plot.
    let table_chart: Option<Chart> = table::legend_chart(chart).filter(|_| !xy);
    let mut data_table: Option<table::DataTable> = table_chart
        .as_ref()
        .and_then(|posed| table::DataTable::new(posed, frame));
    let table_heads_plot: bool = data_table.is_some() && !horizontal;
    let category_labels: bool =
        !chart.category_axis_deleted && !details.category_labels_hidden && !table_heads_plot;
    let secondary: Option<&crate::ir::ChartSecondaryValueAxis> =
        chart_secondary_axis(chart).filter(|_| !horizontal);
    let secondary_drawn: Option<&crate::ir::ChartSecondaryValueAxis> =
        secondary.filter(|axis| !axis.deleted);
    let secondary_labelled = secondary_drawn.filter(|_| !details.secondary_value_labels_hidden);
    let secondary_face: Option<Face> = secondary_labelled.map(|axis| {
        Face::new(
            axis.text_font_family
                .as_deref()
                .or(chart.text_font_family.as_deref()),
            chart
                .text_style
                .resolved_bold(axis.text_style)
                .unwrap_or(false),
            chart_axis_text_pt(chart, axis.text_style),
        )
    });

    // Titles.
    let title = ChartTitle::new(chart, frame_w);
    let title_band: f64 = title.band;
    let value_title: Option<AxisTitle> = AxisTitle::new(
        chart,
        details.stated_value_title.as_deref(),
        &details.typefaces.value_title,
        chart.axis_title_styles.value,
        details.value_title_turn,
        if horizontal { frame_w } else { frame_h },
    );
    let category_title: Option<AxisTitle> = AxisTitle::new(
        chart,
        details.stated_category_title.as_deref(),
        &details.typefaces.category_title,
        chart.axis_title_styles.category,
        details.category_title_turn,
        if horizontal { frame_h } else { frame_w },
    );
    let secondary_title: Option<AxisTitle> = AxisTitle::new(
        chart,
        details
            .secondary_value_title
            .as_deref()
            .filter(|_| secondary_drawn.is_some() || details.secondary_value_title_alone)
            // The title of a 3-D chart's depth axis stands there too.
            .or(details.series_axis_title.as_deref()),
        &details.typefaces.secondary_value_title,
        details.secondary_value_title_style,
        details.secondary_value_title_turn,
        frame_h,
    );
    let (side_title, bottom_title) = if horizontal {
        (&category_title, &value_title)
    } else {
        (&value_title, &category_title)
    };
    let value_unit: Option<AxisTitle> = AxisTitle::of_unit(
        chart,
        ChartValueAxisRole::Primary,
        details.value_unit.as_ref().filter(|_| value_labels),
        if horizontal { frame_w } else { frame_h },
    );
    let (side_unit, bottom_unit) = if horizontal {
        (None, value_unit)
    } else {
        let of_x: Option<AxisTitle> =
            x_chart
                .as_ref()
                .filter(|_| category_labels)
                .and_then(|posed| {
                    AxisTitle::of_unit(
                        posed,
                        ChartValueAxisRole::Primary,
                        posed.axis_details.value_unit.as_ref(),
                        frame_w,
                    )
                });
        (value_unit, of_x)
    };
    let secondary_unit: Option<AxisTitle> = AxisTitle::of_unit(
        chart,
        ChartValueAxisRole::Secondary,
        (details.secondary_value_unit.as_ref()).filter(|_| secondary_drawn.is_some()),
        frame_h,
    );

    // The bands round the plot, tick labels aside.
    let legend: Option<Legend> = Legend::new(chart, axis_legend_items(chart), frame);
    let (legend_l, legend_t, legend_r, legend_b): (f64, f64, f64, f64) =
        legend.as_ref().map_or((0.0, 0.0, 0.0, 0.0), Legend::bands);
    // Which side of the plot an axis' labels take. Where along the plot it
    // stands is settled with the scale.
    let side_seat = |scale: ValueScale| -> LabelSeat {
        if horizontal {
            LabelSeat::new(
                scale.zero_fraction(),
                scale.reversed,
                pose.category_crossing,
                details.category_labels_at_edge,
                pose.category_labels_high,
            )
        } else {
            LabelSeat::new(
                if xy {
                    scale.zero_fraction()
                } else {
                    value_axis_place(chart)
                },
                pose.category_reversed,
                pose.value_crossing,
                details.value_labels_at_edge,
                pose.value_labels_high,
            )
        }
    };
    // The axis along the foot of the plot, or its head.
    let foot_seat = |scale: ValueScale| -> LabelSeat {
        if horizontal {
            LabelSeat::new(
                value_axis_place(chart),
                pose.category_reversed,
                pose.value_crossing,
                details.value_labels_at_edge,
                pose.value_labels_high,
            )
        } else {
            LabelSeat::new(
                scale.zero_fraction(),
                scale.reversed,
                pose.category_crossing,
                details.category_labels_at_edge,
                pose.category_labels_high,
            )
        }
    };
    let on_right: bool = {
        let mut posed = ValueScale::plain(0.0, 1.0, 1.0);
        posed.reversed = pose.value_reversed;
        side_seat(posed).beyond
    };
    // PowerPoint keeps the title at the axis that stands in for a deleted
    // one, wherever its labels are.
    let title_on_right: bool = if details.secondary_value_title_alone && !horizontal {
        pose.category_reversed != (pose.value_crossing == ChartAxisCrossing::Maximum)
    } else {
        on_right
    };
    // A second value axis takes the other side.
    let (left_title, right_title) = if title_on_right {
        (&secondary_title, side_title)
    } else {
        (side_title, &secondary_title)
    };
    let (left_unit, right_unit) = if on_right {
        (&secondary_unit, &side_unit)
    } else {
        (&side_unit, &secondary_unit)
    };
    let side_band = |title: &Option<AxisTitle>| -> f64 {
        title
            .as_ref()
            .map_or(0.0, |title| title.side_band(chart, frame))
    };
    let foot_band = |title: &Option<AxisTitle>| -> f64 {
        title
            .as_ref()
            .map_or(0.0, |title| title.bottom_band(chart, frame))
    };
    let band_l: f64 = legend_l + side_band(left_title) + side_band(left_unit);
    let band_r: f64 = legend_r + side_band(right_title) + side_band(right_unit);
    let band_b: f64 = legend_b + foot_band(bottom_title) + foot_band(&bottom_unit);
    let (left_face, bottom_face): (&Face, &Face) = if horizontal {
        (&category_face, &value_face)
    } else {
        (&value_face, &category_face)
    };
    let (left_labels, bottom_labels): (bool, bool) = if horizontal {
        (category_labels, value_labels)
    } else {
        (value_labels, category_labels)
    };
    let top_pad: f64 = if left_labels && !(details.on_slide && horizontal) {
        PLOT_INSET_PT.max(5.0 + 0.5 * (left_face.ascent + left_face.descent))
    } else {
        PLOT_INSET_PT
    };
    let outer_levels: usize = details.category_levels.len();
    let labels_band: f64 = if bottom_labels && !horizontal && outer_levels > 0 {
        levels::foot_band(
            outer_levels,
            bottom_face,
            levels::lines_depth(bottom_face, 1),
        )
    } else if bottom_labels {
        LABEL_EDGE_PT + bottom_face.drop() + bottom_face.descent
    } else {
        PLOT_INSET_PT
    };
    let flat_band: f64 = data_table
        .as_ref()
        .map_or(labels_band, |table| table.foot_band(labels_band));
    let mut stated: Option<Plot> =
        stated_plot_rect(chart, Some(frame), 0.0).map(|(x, y, w, h)| Plot { x, y, w, h });
    // On a slide a stated plot stands where its labels stay in the chart.
    let held: bool = details.on_slide && view.is_none() && !chart.categories.is_empty();
    if let (Some(plot), Some(_)) = (&mut stated, &view) {
        // A box without any extent cannot be turned.
        (plot.w, plot.h) = (plot.w.max(1.0), plot.h.max(1.0));
    }
    let mut crowded = false;
    // From the ends of the plot to where the outer value labels want the
    // chart's edges.
    let mut foot_ends: (f64, f64) = (STATED_FOOT_LABEL_EDGE_PT, STATED_FOOT_LABEL_EDGE_PT);
    // The lowest its foot can stand over one line of labels.
    let lowest_foot =
        |face: &Face| -> f64 { frame_h - STATED_SIDE_LABEL_EDGE_PT - face.descent - face.drop() };
    if let (Some(plot), true) = (&mut stated, held && (horizontal || xy) && bottom_labels) {
        let posed: &Chart = x_chart.as_ref().unwrap_or(scaled);
        let scale: ValueScale = value_scale(posed, ChartValueAxisRole::Primary, plot.w, true);
        let labels: Vec<String> = tick_labels(posed, ChartValueAxisRole::Primary, scale);
        let reach = |label: Option<&String>| -> f64 {
            label.map_or(0.0, |label| bottom_face.width(label)) / 2.0 + STATED_FOOT_LABEL_EDGE_PT
        };
        let ends: [f64; 2] = [reach(labels.first()), reach(labels.last())];
        foot_ends = if scale.reversed {
            (ends[1], ends[0])
        } else {
            (ends[0], ends[1])
        };
        let over: f64 = plot.x + plot.w + foot_ends.1 - frame_w;
        if over > 0.0 {
            plot.x -= over;
            crowded = horizontal;
        }
        // Names inside the plot leave its first value label at the edge.
        let inside: bool = horizontal && side_seat(scale).share() > 0.0;
        if inside && plot.x < foot_ends.0 {
            plot.x = foot_ends.0;
            plot.w = plot.w.min(frame_w - foot_ends.1 - plot.x).max(MIN_PLOT_PT);
            crowded = true;
        }
        if horizontal && plot.bottom() > lowest_foot(bottom_face) {
            let y: f64 = (plot.y + lowest_foot(bottom_face) - plot.bottom()).max(0.0);
            plot.h = (lowest_foot(bottom_face) - y).min(plot.h);
            plot.y = y;
        }
    }
    let top: f64 = title_band + legend_t + top_pad;
    let automatic_h: f64 = frame_h - top - band_b - flat_band;
    // A slide's value axis takes the unit it would have at its automatic
    // length, however high the plot is stated, and as if the category labels
    // were there where only they are switched off.
    let hidden_labels: f64 =
        if !horizontal && !chart.category_axis_deleted && details.category_labels_hidden {
            LABEL_EDGE_PT + bottom_face.drop() + bottom_face.descent - PLOT_INSET_PT
        } else {
            0.0
        };
    let flat_h: f64 = match &stated {
        _ if details.on_slide => automatic_h - hidden_labels,
        Some(plot) => plot.h,
        None => automatic_h,
    };

    // How much of the plot area's extent along the value axis a 3-D plot
    // leaves that axis.
    let value_share: f64 = view.map_or(1.0, |view| {
        let rough = Plot {
            x: 0.0,
            y: 0.0,
            w: match &stated {
                Some(plot) if details.on_slide => plot.w,
                _ => frame_w - band_l - band_r - 40.0,
            }
            .max(MIN_PLOT_PT),
            h: flat_h.max(MIN_PLOT_PT),
        };
        three_d::Scene::new(chart, view, rough).value_run()
            / if horizontal { rough.w } else { rough.h }
    });
    let flat_h: f64 = flat_h * value_share;
    let units: (f64, f64) = if view.is_some() {
        SLIDE_3D_UNITS
    } else {
        SLIDE_VERTICAL_UNITS
    };

    // The plot's width follows the labels down its left edge, and those
    // follow the scale, which only needs the plot's length.
    let mut value_scale_primary: ValueScale = value_scale_in(
        scaled,
        ChartValueAxisRole::Primary,
        if horizontal { frame_w } else { flat_h },
        horizontal,
        units,
    );
    let secondary_scale: Option<ValueScale> = secondary.map(|_| match one_scale {
        true => value_scale_primary,
        false => value_scale_in(scaled, ChartValueAxisRole::Secondary, flat_h, false, units),
    });
    let right_labels: Vec<String> = secondary_drawn
        .zip(secondary_scale)
        .map_or_else(Vec::new, |(_, scale)| {
            tick_labels(chart, ChartValueAxisRole::Secondary, scale)
        });
    let left_texts: Vec<String> = if horizontal {
        chart
            .categories
            .iter()
            .map(|category| formatted_category_axis_label(chart, category))
            .collect()
    } else {
        tick_labels(chart, ChartValueAxisRole::Primary, value_scale_primary)
    };
    // Beside the plot of a bar chart a label may take half the chart, and on a
    // slide as many lines as its slots are high.
    let automatic_side_room: f64 = if details.on_slide {
        (frame_w - band_l - band_r) / 2.0
            - SLIDE_SIDE_CATEGORY_TRIM.0
            - SLIDE_SIDE_CATEGORY_TRIM.1 * left_face.size
    } else {
        frame_w / 2.0 - SIDE_CATEGORY_TRIM_PT
    };
    let side_lines: usize = if details.on_slide && horizontal {
        let slot: f64 =
            stated.map_or(automatic_h, |plot| plot.h) / chart.categories.len().max(1) as f64;
        // In a stated 3-D plot they get less.
        let share: f64 = if view.is_some() && stated.is_some() {
            STATED_3D_SLOT_SHARE
        } else {
            1.0
        };
        let step: usize = side_label_step(details, left_face, slot);
        (share * slot * step as f64 / left_face.line) as usize
    } else {
        usize::MAX
    };
    let crowded_room: f64 = frame_w / 2.0 - CROWDED_SIDE_LABEL_TRIM_PT;
    // What the names beside a stated plot take where they may be `room` wide.
    let names_run = |room: f64| -> f64 {
        if !(details.on_slide && horizontal && stated.is_some() && left_labels) {
            return 0.0;
        }
        let widest: f64 = left_texts
            .iter()
            .map(|text| {
                let lines = name_lines(chart, text, (room, crowded_room), side_lines, left_face);
                left_face.widest_seated(chart, &lines)
            })
            .fold(0.0, f64::max);
        widest + left_face.clearance() + STATED_SIDE_LABEL_EDGE_PT
    };
    let (names_beside, automatic_names): (f64, f64) =
        (names_run(crowded_room), names_run(automatic_side_room));
    // From the chart's edge to the line the names stand at.
    let side_reach = |plot: &Plot| -> f64 {
        let line: f64 = plot.x + side_seat(value_scale_primary).at * plot.w;
        if on_right {
            frame_w - band_r - line
        } else {
            line - band_l
        }
    };
    if let (Some(plot), true) = (&mut stated, names_beside > 0.0 && outer_levels == 0) {
        let edge: f64 = if view.is_some() {
            0.0
        } else {
            STATED_SIDE_LABEL_EDGE_PT
        };
        let short: f64 = names_beside - side_reach(plot);
        // Names at the left are cut to what room there is, if any. At the
        // right the plot always makes way.
        let makes_way: bool = on_right
            || crowded
            || details.whole_names
            || side_reach(plot) - left_face.clearance() - edge <= 0.0;
        if makes_way && short > 0.0 {
            let (least, most): (f64, f64) = (
                (band_l + foot_ends.0).min(plot.x),
                (frame_w - band_r - foot_ends.1).max(plot.right()),
            );
            if on_right {
                let right: f64 = plot.right() - short;
                plot.x = (plot.x - short).max(least);
                plot.w = (right - plot.x).max(MIN_PLOT_PT);
            } else {
                plot.x += short;
                plot.w = (plot.w).min(most - plot.x).max(MIN_PLOT_PT);
            }
            crowded = true;
        }
    }
    let side_room: f64 = if crowded {
        crowded_room
    } else if let (Some(plot), true) = (&stated, details.on_slide) {
        // What the stated plot leaves them, which PowerPoint keeps to.
        (side_reach(plot) - left_face.clearance() - STATED_SIDE_LABEL_EDGE_PT).max(0.0)
    } else {
        automatic_side_room
    };
    let left_lines: Vec<Vec<String>> = left_texts
        .iter()
        .map(|text| {
            if horizontal {
                name_lines(
                    chart,
                    text,
                    (side_room, crowded_room),
                    side_lines,
                    left_face,
                )
            } else {
                vec![text.clone()]
            }
        })
        .collect();
    let left_w: f64 = left_lines
        .iter()
        .map(|lines| left_face.widest_seated(chart, lines))
        .fold(0.0, f64::max);
    let left_band: f64 = if left_labels && horizontal && outer_levels > 0 {
        levels::side_band(outer_levels, left_face, left_w)
    } else if left_labels {
        LABEL_EDGE_PT + left_w + left_face.clearance()
    } else {
        PLOT_INSET_PT
    };
    let mut moved = false;
    if let Some(plot) = &mut stated
        && held
        && !horizontal
        && left_labels
    {
        if !on_right && side_seat(value_scale_primary).share() == 0.0 {
            let least: f64 = left_face.clearance() + left_w + STATED_SIDE_LABEL_EDGE_PT;
            moved = least > plot.x;
            plot.x = plot.x.max(least);
            if moved {
                plot.w = plot.w.min(frame_w - plot.x).max(MIN_PLOT_PT);
            }
            // So do those of a second axis, across the plot.
            if let Some(face) = &secondary_face {
                let most: f64 = frame_w
                    - face.widest(&right_labels)
                    - face.clearance()
                    - STATED_SIDE_LABEL_EDGE_PT;
                if plot.right() > most {
                    plot.x = (most - plot.w).max(least.min(plot.x));
                    plot.w = (most - plot.x).max(MIN_PLOT_PT);
                }
            }
        }
        let least: f64 = left_face.line / 2.0;
        plot.y = plot.y.max(least.min(frame_h - plot.h));
    }
    let is_stated: bool = stated.is_some();
    // The names' column runs under an axis title.
    let left_band: f64 = data_table.as_ref().map_or(left_band, |table| {
        (table.left_band() + legend_l - band_l).max(left_band)
    });
    // The band of the labels of the second axis, across from the first's.
    let mut right_pad: f64 = secondary_face.as_ref().map_or(PLOT_INSET_PT, |face| {
        LABEL_EDGE_PT + face.widest(&right_labels) + face.clearance()
    });
    if let Some(view) = &view {
        right_pad += three_d::depth_labels_width(chart, view, &category_face);
    }
    let room_w: f64 = frame_w - band_l - band_r;
    let mut x_scale: Option<ValueScale> = None;
    // How long the axis along the foot of a stated plot were at its automatic
    // length, which PowerPoint takes its unit for where it is the longer.
    let automatic_run: f64 = if held && horizontal && is_stated && left_labels {
        room_w - automatic_names + STATED_SIDE_LABEL_EDGE_PT - LABEL_EDGE_PT - PLOT_INSET_PT
    } else {
        0.0
    };
    // PowerPoint picks the unit of an axis along the foot before the labels
    // beside the plot have taken their room.
    let foot_run = |plot_w: f64| -> f64 {
        if details.on_slide && stated.is_some() && !crowded {
            plot_w.max(automatic_run)
        } else if view.is_some() && stated.is_some() {
            // A 3-D plot's axis is as long as its names leave it.
            room_w - PLOT_INSET_PT - names_beside
        } else if details.on_slide {
            room_w - 2.0 * PLOT_INSET_PT
        } else {
            plot_w
        }
    };
    let mut seat: LabelSeat = side_seat(value_scale_primary);
    // An axis crossing inside the plot keeps its labels there.
    let near_band: f64 = if horizontal || xy {
        left_band
    } else {
        room_w - right_pad - run_beside_crossing(room_w - right_pad, left_band, seat.share())
    };
    let mut plot_w: f64 = stated
        .map_or((room_w - near_band - right_pad).max(MIN_PLOT_PT), |plot| {
            plot.w
        });
    let mut left: f64 = band_l + if on_right { right_pad } else { near_band };
    if horizontal || xy {
        // The last label along the bottom stands half outside the plot. Its
        // text follows the scale, so settle both together.
        for _ in 0..2 {
            let (posed, scale): (&Chart, ValueScale) = match &x_chart {
                Some(posed) => (
                    posed,
                    value_scale(posed, ChartValueAxisRole::Primary, foot_run(plot_w), true),
                ),
                None => (
                    chart,
                    value_scale(
                        scaled,
                        ChartValueAxisRole::Primary,
                        // A plot that made way has its axis' own length.
                        if view.is_some() && details.on_slide && is_stated {
                            if crowded {
                                foot_run(plot_w)
                            } else {
                                (foot_run(plot_w) + PLOT_INSET_PT) * value_share
                            }
                        } else {
                            foot_run(plot_w) * value_share
                        },
                        true,
                    ),
                ),
            };
            if xy {
                x_scale = Some(scale);
            } else {
                value_scale_primary = scale;
            }
            let last: f64 = tick_labels(posed, ChartValueAxisRole::Primary, scale)
                .last()
                .filter(|_| bottom_labels)
                .map_or(0.0, |label| bottom_face.width(label));
            if secondary_drawn.is_none() && view.is_none() {
                // The name of a display unit takes the room it would lying down.
                let unit: f64 = bottom_unit
                    .as_ref()
                    .map_or(0.0, |unit| unit.face.widest(&unit.lines));
                right_pad = PLOT_INSET_PT + last.max(unit) / 2.0;
            }
            // Labels standing at an axis inside the plot leave the edge clear.
            seat = side_seat(scale);
            let share: f64 = if left_labels { seat.share() } else { 0.0 };
            let first: f64 = tick_labels(posed, ChartValueAxisRole::Primary, scale)
                .first()
                .filter(|_| bottom_labels)
                .map_or(0.0, |label| bottom_face.width(label));
            let room: f64 = room_w - right_pad;
            if stated.is_none() {
                plot_w = run_beside_crossing(room, left_band, share)
                    .min(room - PLOT_INSET_PT - first / 2.0)
                    .max(MIN_PLOT_PT);
                left = band_l + if on_right { right_pad } else { room - plot_w };
            }
        }
    }

    let free_h: f64 = frame_h - title_band - legend_t - band_b;
    // Under a 3-D plot on a slide the labels have what the turned box leaves.
    let label_run = |plot_w: f64| -> f64 {
        let Some(view) = view.filter(|_| details.on_slide) else {
            return plot_w;
        };
        let rough = Plot {
            x: 0.0,
            y: 0.0,
            w: plot_w,
            h: flat_h.max(MIN_PLOT_PT),
        };
        let run: f64 = if is_stated || view.perspective.is_some() {
            three_d::label_run(chart, plot_w)
        } else {
            three_d::Scene::new(chart, view, rough).label_run()
        };
        run.min(plot_w).max(MIN_PLOT_PT)
    };
    let mut plan: Option<CategoryPlan> = (category_labels && !horizontal && !xy)
        .then(|| plan_categories(chart, &category_face, label_run(plot_w), free_h));
    if let (Some(plot), Some(current), true) = (
        &mut stated,
        &mut plan,
        held && bottom_labels && outer_levels == 0 && data_table.is_none(),
    ) && current.turn.is_none()
        && !foot_seat(value_scale_primary).beyond
        && foot_seat(value_scale_primary).share() == 0.0
    {
        let lines = |plan: &CategoryPlan| -> usize {
            (plan.labels.iter().map(|(_, lines)| lines.len()).max()).unwrap_or(1)
        };
        let lowest: f64 = lowest_foot(&category_face);
        let deeper = |lines: usize| lines.saturating_sub(1) as f64 * category_face.line;
        let count: usize = lines(current);
        if count > 1 && plot.bottom() + deeper(count) > lowest {
            let near: f64 = (near_band - LABEL_EDGE_PT + STATED_SIDE_LABEL_EDGE_PT).max(0.0);
            let wide: f64 = (room_w - near).max(MIN_PLOT_PT);
            let wider: CategoryPlan = plan_categories(chart, &category_face, wide, free_h);
            let h: f64 = plot.bottom().min(lowest) - deeper(lines(&wider)) - plot.y;
            if !moved && lines(&wider) <= 2 {
                // PowerPoint leaves such labels on one line, over one another.
                for (index, lines) in &mut current.labels {
                    *lines = vec![formatted_category_axis_label(
                        chart,
                        &chart.categories[*index],
                    )];
                }
            } else if h >= MIN_SLIDE_PLOT_PT && wider.turn.is_none() {
                // Longer ones get all the width there is, and the plot what
                // they leave.
                plot_w = wide;
                *plot = Plot {
                    x: band_l + if on_right { 0.0 } else { near },
                    w: wide,
                    h,
                    ..*plot
                };
                *current = wider;
            }
        }
    }
    if let (Some(stated), Some(plan), true) = (stated, &mut plan, details.on_slide) {
        cut_to_room(
            chart,
            plan,
            &category_face,
            stated.w,
            frame_h - band_b - stated.bottom(),
        );
    }
    if stated.is_none() && details.on_slide && points_on_ticks(chart) {
        // The labels at either end keep clear of the chart area's edges.
        for _ in 0..2 {
            let Some(current) = &plan else { break };
            let (first, last): (f64, f64) = current.end_reach(&category_face);
            let (pad_l, pad_r): (f64, f64) = if on_right {
                (right_pad, near_band)
            } else {
                (near_band, right_pad)
            };
            let pad_l: f64 = pad_l.max(PLOT_INSET_PT + first);
            left = band_l + pad_l;
            plot_w = (room_w - pad_l - pad_r.max(PLOT_INSET_PT + last)).max(MIN_PLOT_PT);
            plan = Some(plan_categories(
                chart,
                &category_face,
                label_run(plot_w),
                free_h,
            ));
        }
    }
    if stated.is_none() {
        // Leaning labels push the plot's edge in, which narrows their slots
        // without changing how far they lean.
        for _ in 0..2 {
            let Some(current) = &plan else { break };
            let (over_l, over_r): (f64, f64) =
                slant_overhang(current, &category_face, chart, plot_w);
            let (pad_l, pad_r): (f64, f64) = if on_right {
                (right_pad, near_band)
            } else {
                (near_band, right_pad)
            };
            if over_l <= pad_l && over_r <= pad_r {
                break;
            }
            left = band_l + pad_l.max(over_l);
            plot_w = (frame_w - band_r - pad_r.max(over_r) - left).max(MIN_PLOT_PT);
            // PowerPoint keeps the labels it chose for the wider slots.
            if details.on_slide {
                continue;
            }
            let narrowed: CategoryPlan = plan_categories(chart, &category_face, plot_w, free_h);
            if narrowed.turn == current.turn {
                plan = Some(narrowed);
            }
        }
    }
    let bottom_band: f64 = if let Some(table) = &mut data_table {
        table.set_header(chart, plot_w / chart.categories.len().max(1) as f64);
        table.foot_band(labels_band)
    } else {
        plan.as_ref().map_or(flat_band, |plan| {
            if outer_levels > 0 {
                levels::foot_band(
                    outer_levels,
                    &category_face,
                    levels::inner_depth(plan, &category_face),
                )
            } else {
                category_band(chart, plan, &category_face)
            }
        })
    };
    let plot: Plot = stated.unwrap_or_else(|| {
        let room: f64 = frame_h - top - band_b;
        let foot: LabelSeat = foot_seat(value_scale_primary);
        let share: f64 = if bottom_labels { foot.share() } else { 0.0 };
        // The value label at the foot of the plot reaches below it.
        let inset: f64 = if details.on_slide {
            top_pad
        } else {
            PLOT_INSET_PT
        };
        let h: f64 = run_beside_crossing(room, bottom_band, share)
            .min(room - inset)
            .max(if details.on_slide {
                MIN_SLIDE_PLOT_PT
            } else {
                MIN_PLOT_PT
            });
        Plot {
            x: left,
            // Labels above the plot leave their band at its foot.
            y: if foot.beyond && !table_heads_plot {
                frame_h - band_b - inset - h
            } else {
                top
            },
            w: plot_w,
            h,
        }
    });
    let foot: LabelSeat = foot_seat(value_scale_primary);

    write_chart_area(out, chart, frame);
    write_plot_area(out, chart, plot);

    let canvas = Canvas {
        chart,
        frame,
        plot,
        room: (
            frame_w - band_l - band_r,
            frame_h - title_band - legend_t - band_b,
        ),
        horizontal,
        primary: value_scale_primary,
        secondary: secondary_scale,
        x_scale,
    };
    // A 3-D plot stands in a box of its own, and its labels along that.
    let scene: Option<three_d::Scene> = view.map(|view| three_d::Scene::new(chart, view, plot));
    if let Some(scene) = &scene {
        scene.write(out, value_scale_primary);
        scene.write_depth_labels(out, &category_face);
    } else {
        canvas.write(out);
    }

    // Tick labels.
    let beside_axis = |face: &Face| -> f64 {
        scene
            .as_ref()
            .map_or_else(|| face.axis_seat(chart), |scene| scene.axis_seat(face))
    };
    if value_labels {
        let texts: Vec<String> =
            tick_labels(chart, ChartValueAxisRole::Primary, value_scale_primary);
        let attrs: String = chart_value_text_attrs(chart);
        let axis_x: f64 = plot.x + seat.at * plot.w;
        let foot_y: f64 = plot.bottom() - foot.at * plot.h;
        for (tick, text) in value_scale_primary.ticks().iter().zip(&texts) {
            let at: f64 = value_scale_primary.fraction(*tick);
            let (axis_x, foot_y, along): (f64, f64, f64) = match &scene {
                Some(scene) => {
                    let (x, y): (f64, f64) = scene.value_place(at);
                    (x, y, if horizontal { x } else { y })
                }
                None if horizontal => (axis_x, foot_y, plot.x + at * plot.w),
                None => (axis_x, foot_y, plot.y + (1.0 - at) * plot.h),
            };
            let (point, anchor): ((f64, f64), Anchor) = if horizontal {
                (
                    (
                        along,
                        if foot.beyond {
                            foot_y - value_face.label_gap() - value_face.descent
                        } else {
                            foot_y + value_face.drop()
                        },
                    ),
                    Anchor::Center,
                )
            } else {
                let y: f64 = along + beside_axis(&value_face);
                if seat.beyond {
                    ((axis_x + value_face.clearance(), y), Anchor::Left)
                } else {
                    ((axis_x - value_face.clearance(), y), Anchor::Right)
                }
            };
            write_text(
                out,
                point,
                anchor,
                value_face.width(text),
                value_face.size,
                &attrs,
                &escape_typst(text),
            );
        }
    }
    let axis_y: f64 = plot.bottom() - foot.at * plot.h;
    if outer_levels > 0 && category_labels && !xy && scene.is_none() {
        let inner: f64 = if horizontal {
            left_w
        } else {
            plan.as_ref()
                .map_or(0.0, |plan| levels::inner_depth(plan, &category_face))
        };
        levels::write(out, chart, &category_face, plot, horizontal, inner);
    }
    if let Some(plan) = &plan {
        write_category_labels(
            out,
            chart,
            plan,
            &category_face,
            &|index, half_w| match &scene {
                Some(scene) => {
                    scene.label_under_axis(index, value_scale_primary.zero_fraction(), half_w)
                }
                None => (canvas.category_x(index), axis_y),
            },
            foot.beyond,
        );
    }
    if let (Some(posed), Some(scale), true) = (&x_chart, x_scale, category_labels) {
        let attrs: String = chart_category_text_attrs(chart);
        for (tick, text) in
            scale
                .ticks()
                .iter()
                .zip(tick_labels(posed, ChartValueAxisRole::Primary, scale))
        {
            write_text(
                out,
                (
                    plot.x + scale.fraction(*tick) * plot.w,
                    if foot.beyond {
                        axis_y - category_face.label_gap() - category_face.descent
                    } else {
                        axis_y + category_face.drop()
                    },
                ),
                Anchor::Center,
                category_face.width(&text),
                category_face.size,
                &attrs,
                &escape_typst(&text),
            );
        }
    }
    if horizontal && category_labels {
        let attrs: String = chart_category_text_attrs(chart);
        let axis_x: f64 = plot.x + seat.at * plot.w;
        let step: usize = if details.whole_names {
            1
        } else {
            side_label_step(details, &category_face, canvas.band())
        };
        note_skipped_categories(out, chart, |index| index % step == 0);
        for (index, lines) in left_lines.iter().enumerate().step_by(step) {
            begin_category(out, chart, index);
            let block_w: f64 = category_face.widest_seated(chart, lines);
            // Whole names share their slots, one over another if need be.
            let pitch: f64 = if details.whole_names {
                (category_face.line).min(canvas.band() / lines.len().max(1) as f64)
            } else {
                category_face.line
            };
            let above: f64 = lines.len().saturating_sub(1) as f64 * pitch / 2.0;
            let (axis_x, middle): (f64, f64) = match &scene {
                Some(scene) => scene.category_place(index, value_scale_primary.zero_fraction()),
                None => (axis_x, canvas.category_y(index)),
            };
            for (number, line) in lines.iter().enumerate() {
                let hang: f64 = category_face.width(line) - category_face.seated_width(chart, line);
                write_text(
                    out,
                    (
                        if seat.beyond {
                            axis_x + category_face.clearance() + block_w / 2.0 + hang / 2.0
                        } else {
                            axis_x - category_face.clearance() - block_w / 2.0 + hang / 2.0
                        },
                        middle + beside_axis(&category_face) - above + number as f64 * pitch,
                    ),
                    Anchor::Center,
                    category_face.width(line),
                    category_face.size,
                    &attrs,
                    &escape_category_axis_label(line),
                );
            }
            chart_comments::end(out);
        }
    }
    if let (Some(axis), Some(scale), Some(face)) =
        (secondary_drawn, secondary_scale, secondary_face.as_ref())
    {
        let attrs: String =
            chart_axis_font_attrs(chart, axis.text_style, axis.text_font_family.as_deref());
        for (tick, text) in scale.ticks().iter().zip(&right_labels) {
            let (x, anchor): (f64, Anchor) = if on_right {
                (plot.x - face.clearance(), Anchor::Right)
            } else {
                (plot.right() + face.clearance(), Anchor::Left)
            };
            write_text(
                out,
                (
                    x,
                    plot.y + (1.0 - scale.fraction(*tick)) * plot.h + face.axis_seat(chart),
                ),
                anchor,
                face.width(text),
                face.size,
                &attrs,
                &escape_typst(text),
            );
        }
    }

    if let Some(table) = &data_table {
        table.write(out, chart, plot, labels_band);
    }

    // Titles and legend.
    if let Some(title) = left_title {
        title.write_side(out, chart, frame, plot, legend_l, false);
    }
    if let Some(title) = right_title {
        title.write_side(out, chart, frame, plot, frame_w - legend_r, true);
    }
    if let Some(title) = bottom_title {
        title.write_bottom(out, chart, frame, plot, frame_h - legend_b);
    }
    // The name of a display unit stands between the title and the numbers.
    if let Some(unit) = left_unit {
        let edge: f64 = legend_l + side_band(left_title);
        unit.write_side(out, chart, frame, plot, edge, false);
    }
    if let Some(unit) = right_unit {
        let edge: f64 = frame_w - legend_r - side_band(right_title);
        unit.write_side(out, chart, frame, plot, edge, true);
    }
    if let Some(unit) = &bottom_unit {
        let edge: f64 = frame_h - legend_b - foot_band(bottom_title);
        unit.write_bottom(out, chart, frame, plot, edge);
    }
    title.write(out, chart, frame);
    if let Some(legend) = &legend {
        legend.write(out, chart, frame, title_band);
    }
    write_chart_user_shapes(out, chart, frame, 0.0);
    write_chart_area_end(out, false);
}

/// Open the chart area: its fill, its outline and its corners.
fn write_chart_area(out: &mut String, chart: &Chart, (frame_w, frame_h): (f64, f64)) {
    let details: &crate::ir::ChartAxisDetails = &chart.axis_details;
    let radius: String = if details.rounded_corners.unwrap_or(details.absent_is_true) {
        format!(", radius: {}pt", format_f64(CORNER_RADIUS_PT))
    } else {
        String::new()
    };
    let _ = writeln!(
        out,
        "#box(width: {}pt, height: {}pt, fill: {}, stroke: {}{radius})[",
        format_f64(frame_w),
        format_f64(frame_h),
        chart_area_fill(&chart.chart_area_fill, Some((frame_w, frame_h))),
        chart_area_stroke(&chart.chart_area_outline, chart.host),
    );
    if details.unkerned {
        out.push_str("#set text(kerning: false)\n");
    }
}

/// The chart title: its lines and the band they take off the plot.
struct ChartTitle<'a> {
    lines: Vec<String>,
    /// The lines of a title whose runs look different.
    rich: Option<rich::RichText<'a>>,
    face: Face<'a>,
    band: f64,
}

impl<'a> ChartTitle<'a> {
    fn new(chart: &'a Chart, frame_w: f64) -> Self {
        Self::wrapped_at(chart, frame_w * TITLE_WRAP_SHARE - TITLE_PADDING_PT)
    }

    fn wrapped_at(chart: &'a Chart, max_w: f64) -> Self {
        let face = Face::new(
            part_face(chart, &chart.axis_details.typefaces.title),
            chart
                .title_text_style
                .bold
                .or(chart.text_style.bold)
                .unwrap_or(true),
            chart_area_title_pt(chart),
        );
        let lines: Vec<String> = chart_area_title(chart).map_or_else(Vec::new, |text| {
            let starts: &[usize] = if chart.title.is_some() {
                &chart.axis_details.title_paragraph_starts
            } else {
                &[]
            };
            title_lines(text, starts, &face, max_w)
        });
        let runs: &[crate::ir::ChartRichRun] = &chart.axis_details.title_runs;
        let rich = (!runs.is_empty() && !lines.is_empty()).then(|| {
            let shown = runs.iter().map(|run| match &run.content {
                crate::ir::DataLabelRun::Text(text) => (text.clone(), run),
                crate::ir::DataLabelRun::Field(_) => (run.cached.clone(), run),
            });
            let base = ChartTextStyle {
                bold: Some(chart.text_style.bold.unwrap_or(true)),
                ..ChartTextStyle::default()
            };
            let size: f64 = (chart.text_style.size_pt).map_or(TITLE_PT, |size| {
                (size * TITLE_SCALE * 100.0).round() / 100.0
            });
            let own_face = &chart.axis_details.typefaces.title;
            rich::RichText::new(chart, shown, base, own_face, size, max_w).in_title(chart)
        });
        let height: f64 = rich
            .as_ref()
            .map_or(lines.len() as f64 * face.line, |rich| rich.height);
        let band: f64 = if lines.is_empty() || chart.axis_details.title_overlay {
            0.0
        } else {
            TITLE_BAND_PT + height
        };
        ChartTitle {
            lines,
            rich,
            face,
            band,
        }
    }

    /// Set the title, centred on the chart or at the corner it states.
    fn write(&self, out: &mut String, chart: &Chart, frame: (f64, f64)) {
        self.write_from(out, chart, frame, TITLE_TOP_PT);
    }

    /// [`Self::write`], its first line starting `head` down the chart area.
    fn write_from(
        &self,
        out: &mut String,
        chart: &Chart,
        (frame_w, frame_h): (f64, f64),
        head: f64,
    ) {
        let face: &Face = &self.face;
        let attrs: String = with_part_face(
            chart_area_title_attrs(chart),
            chart,
            &chart.axis_details.typefaces.title,
        );
        let (centre, top): (f64, f64) = match chart.title_layout {
            Some(layout) => (
                layout.x * frame_w
                    + STATED_TITLE_INSET_PT.0
                    + (self.rich.as_ref())
                        .map_or_else(|| face.widest(&self.lines), |rich| rich.width)
                        / 2.0,
                layout.y * frame_h + STATED_TITLE_INSET_PT.1,
            ),
            None => (frame_w / 2.0, head),
        };
        if let Some(rich) = &self.rich {
            return rich.write(out, centre, top);
        }
        let first: f64 = top + face.line - face.descent;
        for (index, line) in self.lines.iter().enumerate() {
            write_text(
                out,
                (centre, first + index as f64 * face.line),
                Anchor::Center,
                face.width(line),
                face.size,
                &attrs,
                &title_markup(chart, line, chart.title_text_style, face.size),
            );
        }
    }
}

/// The plot rectangle's own fill and outline, when the file states them.
fn write_plot_area(out: &mut String, chart: &Chart, plot: Plot) {
    let fill: String = chart_area_fill(&chart.axis_details.plot_area_fill, Some((plot.w, plot.h)));
    let stroke: String = match chart.axis_details.plot_area_outline {
        ChartAreaOutline::Default => "none".to_string(),
        ref outline => chart_area_stroke(outline, chart.host),
    };
    if fill == "none" && stroke == "none" {
        return;
    }
    let _ = writeln!(
        out,
        "#place(top + left, dx: {}pt, dy: {}pt, rect(width: {}pt, height: {}pt, fill: {fill}, stroke: {stroke}))",
        format_f64(plot.x),
        format_f64(plot.y),
        format_f64(plot.w),
        format_f64(plot.h),
    );
}

/// The laid-out plot and its scales, on which the series are drawn.
struct Canvas<'a> {
    chart: &'a Chart,
    frame: (f64, f64),
    plot: Plot,
    /// What the title, the legend and the axis titles leave of the chart.
    room: (f64, f64),
    horizontal: bool,
    primary: ValueScale,
    secondary: Option<ValueScale>,
    x_scale: Option<ValueScale>,
}

/// How far the ticks of one kind reach out of and into the plot, if any are
/// drawn, and where along the axis they stand.
type TickSet = (Option<(f64, f64)>, Vec<f64>);

/// Where a bar starts and ends along its value axis, on the page.
#[derive(Clone, Copy)]
struct BarEnds {
    foot: f64,
    tip: f64,
    /// It grows left or down.
    backward: bool,
}

/// One point of a stacked or plain series, as shares of its value axis.
#[derive(Clone, Copy)]
struct Span {
    base: f64,
    end: f64,
    /// What one of the series' own units comes to.
    unit: f64,
}

/// Whether `series` adds up with the others of its family.
fn stacks(chart: &Chart, series: &crate::ir::ChartSeries) -> bool {
    chart.grouping != ChartGrouping::Clustered && stands_in_the_stack(chart, series)
}

/// Where the point `index` of series `s` starts and ends on its axis, a
/// waterfall's aside; one that stands on no other starts at `crossing`.
fn series_span(chart: &Chart, s: usize, index: usize, crossing: f64) -> Option<Span> {
    let series: &crate::ir::ChartSeries = chart.series.get(s)?;
    if !stacks(chart, series) {
        let base: Option<f64> =
            (series.drawn.as_ref()).and_then(|drawn| drawn.bases.get(index).copied());
        return Some(Span {
            base: base.unwrap_or(crossing),
            end: series.drawn_at_point(index)?,
            unit: series.drawn_unit(index),
        });
    }
    let value: f64 = series.value_at_point(index).unwrap_or(0.0);
    let peers = || {
        chart
            .series
            .iter()
            .enumerate()
            .filter(|(_, peer)| stacks(chart, peer) && peer.value_axis == series.value_axis)
            .map(|(at, peer)| (at, peer.value_at_point(index).unwrap_or(0.0)))
    };
    let is_bar: bool = matches!(
        chart.plot_type_of(series),
        ChartType::Bar | ChartType::Column
    );
    // Bars pile positives and negatives apart; lines and areas add up.
    let below: f64 = peers()
        .filter(|(at, other)| *at < s && (!is_bar || (*other < 0.0) == (value < 0.0)))
        .map(|(_, other)| other)
        .sum();
    let unit: f64 = if chart.grouping == ChartGrouping::PercentStacked {
        let total: f64 = peers().map(|(_, other)| other.abs()).sum();
        if total > 0.0 { 100.0 / total } else { 0.0 }
    } else {
        1.0
    };
    Some(Span {
        base: below * unit,
        end: (below + value) * unit,
        unit,
    })
}

impl Canvas<'_> {
    /// The flat plot: its grid, marks, axes and labels.
    fn write(&self, out: &mut String) {
        self.write_gridlines(out);
        self.write_areas(out);
        self.write_bars(out);
        self.write_stack_lines(out);
        self.write_axes(out);
        for group in &self.chart.axis_details.joins {
            self.write_drop_lines(out, group);
            self.write_high_low_lines(out, group);
            self.write_up_down_bars(out, group);
        }
        self.write_error_bars(out);
        self.write_lines(out);
        self.write_trendlines(out);
        self.write_data_labels(out);
    }

    fn band(&self) -> f64 {
        let run: f64 = if self.horizontal {
            self.plot.h
        } else {
            self.plot.w
        };
        run / category_spans(self.chart).max(1.0)
    }

    /// The middle of category `index` across a vertical plot.
    fn category_x(&self, index: usize) -> f64 {
        self.category_x_at(index as f64)
    }

    fn category_x_at(&self, place: f64) -> f64 {
        let half: f64 = if points_on_ticks(self.chart) {
            0.0
        } else {
            0.5
        };
        let along: f64 = (place + half) * self.band();
        if self.chart.axis_details.pose.category_reversed {
            self.plot.right() - along
        } else {
            self.plot.x + along
        }
    }

    /// The middle of category `index` up a horizontal plot.
    fn category_y(&self, index: usize) -> f64 {
        self.category_y_at(index as f64)
    }

    fn category_y_at(&self, place: f64) -> f64 {
        let along: f64 = (place + 0.5) * self.band();
        if self.chart.axis_details.pose.category_reversed {
            self.plot.y + along
        } else {
            self.plot.bottom() - along
        }
    }

    fn scale_of(&self, series: &crate::ir::ChartSeries) -> ValueScale {
        series_value_scale(series, self.primary, self.secondary)
    }

    /// Where the point `index` of series `s` starts and ends, on its scale.
    fn span(&self, s: usize, index: usize) -> Option<Span> {
        let series: &crate::ir::ChartSeries = &self.chart.series[s];
        // A waterfall's columns state both their ends; its base is not drawn.
        if let Some(running) = ex::plan_of(self.chart)
            .map(|plan| &plan.running)
            .filter(|running| !running.is_empty())
        {
            series.value_at_point(index).filter(|_| s > 0)?;
            let (base, end): (f64, f64) = (*running.get(index)?)?;
            return Some(Span {
                base,
                end,
                unit: 1.0,
            });
        }
        series_span(self.chart, s, index, self.scale_of(series).crossing)
    }

    fn point(&self, s: usize, index: usize) -> Option<(f64, f64)> {
        let series: &crate::ir::ChartSeries = &self.chart.series[s];
        if stacks(self.chart, series) {
            series.value_at_point(index)?;
        }
        let at: f64 = self.scale_of(series).raw_fraction(self.span(s, index)?.end);
        if self.horizontal {
            return Some((self.plot.x + at * self.plot.w, self.category_y(index)));
        }
        let x: f64 = match self.x_scale {
            Some(scale) => {
                self.plot.x + scale.raw_fraction(xy_x_value(series, index)) * self.plot.w
            }
            None => self.category_x(index),
        };
        Some((x, self.plot.y + (1.0 - at) * self.plot.h))
    }

    fn inside(&self, (x, y): (f64, f64)) -> bool {
        x >= self.plot.x - PLOT_EDGE_EPSILON_PT
            && x <= self.plot.right() + PLOT_EDGE_EPSILON_PT
            && y >= self.plot.y - PLOT_EDGE_EPSILON_PT
            && y <= self.plot.bottom() + PLOT_EDGE_EPSILON_PT
    }

    /// The clip a series needs when some of its points overrun the plot.
    fn clip_for(&self, points: &[(f64, f64)]) -> Option<WorksheetPlotClip> {
        points
            .iter()
            .any(|point| !self.inside(*point))
            .then_some(WorksheetPlotClip {
                x: self.plot.x,
                y: self.plot.y,
                width: self.plot.w,
                height: self.plot.h,
            })
    }

    /// The runs of consecutive points a line or an area is drawn through.
    fn paths(&self, s: usize) -> Vec<Vec<(usize, (f64, f64))>> {
        let mut paths: Vec<Vec<(usize, (f64, f64))>> = vec![Vec::new()];
        let count: usize = if self.x_scale.is_some() {
            self.chart.series[s].values.len()
        } else {
            self.chart.categories.len()
        };
        for index in 0..count {
            match self.point(s, index) {
                Some(point) => {
                    if let Some(path) = paths.last_mut() {
                        path.push((index, point));
                    }
                }
                // A date axis has empty slots between its points.
                None if self.chart.date_axis.is_some() => {}
                None => paths.push(Vec::new()),
            }
        }
        paths.retain(|path| !path.is_empty());
        paths
    }

    /// How far along the plot the category axis' minor marks stand: halfway
    /// between the categories' boundaries, or on an X axis' minor units.
    fn category_minor_marks(&self) -> Vec<f64> {
        match self.x_scale {
            Some(scale) => minor_ticks(scale, self.chart.axis_details.pose.category_minor_unit)
                .into_iter()
                .map(|tick| scale.fraction(tick) * self.plot.w)
                .collect(),
            None => (0..category_spans(self.chart) as usize)
                .map(|index| (index as f64 + 0.5) * self.band())
                .collect(),
        }
    }

    fn write_gridlines(&self, out: &mut String) {
        let plot: Plot = self.plot;
        let across = |out: &mut String, x: f64, stroke: &str| {
            write_rule(out, (x, plot.y), (x, plot.bottom()), stroke);
        };
        let along = |out: &mut String, y: f64, stroke: &str| {
            write_rule(out, (plot.x, y), (plot.right(), y), stroke);
        };
        let stroke_of = |line: Option<ChartLine>| line.and_then(chart_chrome_stroke);
        // Minor gridlines run under the major ones.
        let pose: &crate::ir::ChartAxisPose = &self.chart.axis_details.pose;
        let minor_stroke_of = |line: Option<ChartLine>| match line {
            Some(ChartLine::Automatic) => Some(AUTOMATIC_MINOR_GRIDLINE.to_string()),
            line => stroke_of(line),
        };
        if let Some(stroke) = minor_stroke_of(pose.category_minor_gridline) {
            for at in self.category_minor_marks() {
                if self.horizontal {
                    along(out, plot.y + at, &stroke);
                } else {
                    across(out, plot.x + at, &stroke);
                }
            }
        }
        if let Some(stroke) = minor_stroke_of(pose.value_minor_gridline) {
            for tick in minor_ticks(self.primary, pose.value_minor_unit) {
                let at: f64 = self.primary.fraction(tick);
                if self.horizontal {
                    across(out, plot.x + at * plot.w, &stroke);
                } else {
                    along(out, plot.y + (1.0 - at) * plot.h, &stroke);
                }
            }
        }
        // PowerPoint draws no gridline under an axis; Excel's stays as it was.
        let chart: &Chart = self.chart;
        let under = |deleted: bool, line: ChartLine, axis_at: f64| {
            (chart.axis_details.on_slide && !deleted && chart_chrome_stroke(line).is_some())
                .then_some(axis_at)
        };
        let is_under = |axis: Option<f64>, at: f64| axis.is_some_and(|x| (x - at).abs() < 1e-6);
        let category_axis: Option<f64> = under(
            chart.category_axis_deleted,
            chart.category_axis_line,
            self.primary.zero_fraction(),
        );
        let value_axis: Option<f64> = under(
            chart.value_axis_deleted,
            chart.value_axis_line,
            self.x_scale
                .map_or_else(|| value_axis_place(chart), |scale| scale.zero_fraction()),
        );
        if let Some(stroke) = stroke_of(self.chart.axis_details.category_gridline) {
            if let Some(scale) = self.x_scale {
                for tick in scale.ticks() {
                    if is_under(value_axis, scale.fraction(tick)) {
                        continue;
                    }
                    across(out, plot.x + scale.fraction(tick) * plot.w, &stroke);
                }
            } else {
                let spans: usize = category_spans(self.chart) as usize;
                for boundary in 0..=spans {
                    let offset: f64 = boundary as f64 * self.band();
                    let share: f64 = boundary as f64 / spans.max(1) as f64;
                    if is_under(
                        value_axis,
                        if self.horizontal { 1.0 - share } else { share },
                    ) {
                        continue;
                    }
                    if self.horizontal {
                        along(out, plot.y + offset, &stroke);
                    } else {
                        across(out, plot.x + offset, &stroke);
                    }
                }
            }
        }
        if let Some(stroke) = stroke_of(self.chart.axis_details.value_gridline) {
            for tick in self.primary.ticks() {
                let at: f64 = self.primary.fraction(tick);
                if is_under(category_axis, at) {
                    continue;
                }
                if self.horizontal {
                    across(out, plot.x + at * plot.w, &stroke);
                } else {
                    along(out, plot.y + (1.0 - at) * plot.h, &stroke);
                }
            }
        }
    }

    fn write_areas(&self, out: &mut String) {
        for (s, series) in self.chart.series.iter().enumerate() {
            if !matches!(self.chart.plot_type_of(series), ChartType::Area) {
                continue;
            }
            let color: String = series_color(series, s, 0, &self.chart.theme_accent_colors);
            let scale: ValueScale = self.scale_of(series);
            for path in self.paths(s) {
                if path.len() < 2 {
                    continue;
                }
                let top: Vec<(f64, f64)> = path.iter().map(|(_, point)| *point).collect();
                let foot = path.iter().rev().map(|(index, (x, _))| {
                    let base: f64 = self.span(s, *index).map_or(0.0, |span| span.base);
                    (
                        *x,
                        self.plot.y + (1.0 - scale.raw_fraction(base)) * self.plot.h,
                    )
                });
                let outline: Vec<(f64, f64)> = top.iter().copied().chain(foot).collect();
                let clip: Option<WorksheetPlotClip> = self.clip_for(&outline);
                if clip.is_none() {
                    look::write_polygon_shadow(out, series, &outline);
                }
                let coords: String = outline
                    .iter()
                    .map(|(x, y)| format!("({}pt, {}pt)", format_f64(*x), format_f64(*y)))
                    .collect::<Vec<String>>()
                    .join(", ");
                write_plotted(
                    out,
                    clip,
                    &format!(
                        "#place(top + left, polygon(fill: {}, stroke: {}, {coords}))",
                        fill_paint(series, &color, None),
                        bar_outline_stroke(series),
                    ),
                );
            }
        }
    }

    /// The bars of one axis group share a band; a group read against the
    /// other axis has the whole band to itself and covers the first.
    fn write_bars(&self, out: &mut String) {
        for role in [ChartValueAxisRole::Primary, ChartValueAxisRole::Secondary] {
            for index in 0..self.chart.categories.len() {
                for (s, rect) in self.bar_rects(role, index) {
                    let series: &crate::ir::ChartSeries = &self.chart.series[s];
                    let color: String = if self.chart.vary_colors {
                        category_color(
                            series,
                            index,
                            &CHART_SERIES_COLORS,
                            &self.chart.theme_accent_colors,
                        )
                    } else {
                        series_fill(series, s, index, &self.chart.theme_accent_colors)
                    };
                    let inverted: bool = series
                        .invert_if_negative
                        .unwrap_or(self.chart.axis_details.absent_is_true)
                        && color != "none"
                        && self.is_negative(series, index);
                    if color != "none" {
                        look::write_rect_shadow(out, series, rect);
                    }
                    write_clipped_bar_rect(
                        out,
                        None,
                        self.plot.x,
                        self.plot.y,
                        self.plot.w,
                        self.plot.h,
                        rect.x,
                        rect.y,
                        rect.w,
                        rect.h,
                        &if inverted {
                            "white".to_string()
                        } else {
                            point_paint(series, index, &color, Some((rect.w, rect.h)))
                        },
                        &if inverted {
                            INVERTED_OUTLINE.to_string()
                        } else {
                            bar_outline_stroke(series)
                        },
                    );
                }
            }
        }
    }

    fn bar_rects(&self, role: ChartValueAxisRole, index: usize) -> Vec<(usize, Plot)> {
        let slots: Vec<usize> = (0..self.chart.series.len())
            .filter(|s| {
                let series: &crate::ir::ChartSeries = &self.chart.series[*s];
                series.value_axis == role
                    && matches!(
                        self.chart.plot_type_of(series),
                        ChartType::Bar | ChartType::Column
                    )
            })
            .collect();
        let band: f64 = self.band();
        // Each group of bars has its own gap and overlap.
        let layout: crate::ir::BarBandLayout = (self.chart.axis_details.bar_groups.iter())
            .find(|group| {
                self.chart.axis_details.on_slide
                    && slots.first().is_some_and(|s| group.series.contains(s))
            })
            .map_or(self.chart.bar_band_layout, |group| group.layout);
        let bars: BandBars = band_bars(band, slots.len(), layout);
        let start: f64 = if points_on_ticks(self.chart) {
            index as f64 - 0.5
        } else {
            index as f64
        };
        slots
            .into_iter()
            .enumerate()
            .filter_map(|(slot, s)| {
                let span: Span = self.span(s, index)?;
                let scale: ValueScale = self.scale_of(&self.chart.series[s]);
                let (base, end): (f64, f64) =
                    (scale.raw_fraction(span.base), scale.raw_fraction(span.end));
                let (near, far): (f64, f64) = (base.min(end), base.max(end));
                let across: f64 = start * band + bars.lead + slot as f64 * bars.step;
                let reversed: bool = self.chart.axis_details.pose.category_reversed;
                let rect: Plot = if self.horizontal {
                    Plot {
                        x: self.plot.x + near * self.plot.w,
                        // The categories run upwards and so do their bars.
                        y: if reversed {
                            self.plot.y + across
                        } else {
                            self.plot.bottom() - across - bars.thickness
                        },
                        w: (far - near) * self.plot.w,
                        h: bars.thickness,
                    }
                } else {
                    Plot {
                        x: if reversed {
                            self.plot.right() - across - bars.thickness
                        } else {
                            self.plot.x + across
                        },
                        y: self.plot.y + (1.0 - far) * self.plot.h,
                        w: bars.thickness,
                        h: (far - near) * self.plot.h,
                    }
                };
                Some((s, rect))
            })
            .collect()
    }

    /// One axis line where `seat` puts it, and its ticks: how far each set
    /// reaches out of and into the plot, and where along the axis they stand.
    fn write_axis(
        &self,
        out: &mut String,
        upright: bool,
        seat: LabelSeat,
        stroke: &str,
        ticks: &[TickSet],
    ) {
        let plot: Plot = self.plot;
        let (x, y): (f64, f64) = (plot.x + seat.at * plot.w, plot.bottom() - seat.at * plot.h);
        if upright {
            write_left_axis_line(out, x, plot.y, plot.h, stroke);
        } else {
            write_bottom_axis_line(out, plot.x, y, plot.w, stroke);
        }
        for (reach, marks) in ticks {
            let Some((outward, inward)) = *reach else {
                continue;
            };
            let reach: (f64, f64) = if seat.beyond {
                (inward, outward)
            } else {
                (outward, inward)
            };
            for mark in marks {
                if upright {
                    write_tick_left_of_plot(out, x, plot.y + mark, reach, stroke);
                } else {
                    write_tick_under_plot(out, plot.x + mark, y, reach, stroke);
                }
            }
        }
    }

    /// The axis lines and their tick marks, under the lines and markers.
    fn write_axes(&self, out: &mut String) {
        let chart: &Chart = self.chart;
        let plot: Plot = self.plot;
        let pose: &crate::ir::ChartAxisPose = &chart.axis_details.pose;
        // Ticks point the way an axis' own labels would stand.
        let value_seat = LabelSeat::new(
            self.x_scale
                .map_or_else(|| value_axis_place(chart), |scale| scale.zero_fraction()),
            pose.category_reversed,
            pose.value_crossing,
            false,
            false,
        );
        let category_seat = LabelSeat::new(
            self.primary.zero_fraction(),
            self.primary.reversed,
            pose.category_crossing,
            false,
            false,
        );
        let value_size: f64 = chart_axis_text_pt(chart, chart.value_axis_text_style);
        let category_size: f64 = chart_axis_text_pt(chart, chart.category_axis_text_style);
        let value_minor: Vec<f64> = minor_ticks(self.primary, pose.value_minor_unit)
            .iter()
            .map(|tick| self.primary.fraction(*tick))
            .collect();
        let value_major: Vec<f64> = self
            .primary
            .ticks()
            .iter()
            .map(|tick| self.primary.fraction(*tick))
            .collect();
        let value_run: f64 = if self.horizontal { plot.w } else { plot.h };
        // Up a vertical axis the values run from the plot's foot.
        let value_mark = |share: &f64| -> f64 {
            if self.horizontal {
                share * value_run
            } else {
                (1.0 - share) * value_run
            }
        };
        if !chart.value_axis_deleted
            && let Some(stroke) = chart_chrome_stroke(chart.value_axis_line)
        {
            self.write_axis(
                out,
                !self.horizontal,
                value_seat,
                &stroke,
                &[
                    (
                        tick_reach(chart.value_axis_major_tick_mark, value_size),
                        value_major.iter().map(value_mark).collect(),
                    ),
                    (
                        minor_tick_reach(pose.value_minor_tick_mark, value_size),
                        value_minor.iter().map(value_mark).collect(),
                    ),
                ],
            );
        }
        if !chart.category_axis_deleted
            && let Some(stroke) = chart_chrome_stroke(chart.category_axis_line)
        {
            let marks: Vec<f64> = match self.x_scale {
                Some(scale) => scale
                    .ticks()
                    .iter()
                    .map(|tick| scale.fraction(*tick) * plot.w)
                    .collect(),
                None => (0..=category_spans(chart) as usize)
                    .map(|boundary| boundary as f64 * self.band())
                    .collect(),
            };
            self.write_axis(
                out,
                self.horizontal,
                category_seat,
                &stroke,
                &[
                    (
                        tick_reach(chart.category_axis_major_tick_mark, category_size),
                        marks,
                    ),
                    (
                        minor_tick_reach(pose.category_minor_tick_mark, category_size),
                        self.category_minor_marks(),
                    ),
                ],
            );
        }
        if let (Some(axis), Some(scale), false) = (
            chart_secondary_axis(chart).filter(|axis| !axis.deleted),
            self.secondary,
            self.horizontal,
        ) && let Some(stroke) = chart_chrome_stroke(axis.line)
        {
            let axis_x: f64 = if value_seat.beyond && !self.horizontal {
                plot.x
            } else {
                plot.right()
            };
            write_left_axis_line(out, axis_x, plot.y, plot.h, &stroke);
            if let Some((outward, inward)) = tick_reach(
                axis.major_tick_mark,
                chart_axis_text_pt(chart, axis.text_style),
            ) {
                for tick in scale.ticks() {
                    write_tick_left_of_plot(
                        out,
                        axis_x,
                        plot.y + (1.0 - scale.fraction(tick)) * plot.h,
                        if value_seat.beyond {
                            (outward, inward)
                        } else {
                            (inward, outward)
                        },
                        &stroke,
                    );
                }
            }
        }
    }

    /// The lines joining each category's highest and lowest points of a group.
    fn write_high_low_lines(&self, out: &mut String, group: &crate::ir::ChartJoins) {
        let Some(stroke) = group.high_low_lines.and_then(chart_chrome_stroke) else {
            return;
        };
        let lines: Vec<usize> = self.joined(group, &[ChartType::Line]);
        for index in 0..self.chart.categories.len() {
            let points: Vec<(f64, f64)> =
                lines.iter().filter_map(|s| self.point(*s, index)).collect();
            let lowest: f64 = points.iter().map(|point| point.1).fold(f64::MIN, f64::max);
            let highest: f64 = points.iter().map(|point| point.1).fold(f64::MAX, f64::min);
            if let Some((x, _)) = points.first().filter(|_| highest < lowest) {
                write_rule(
                    out,
                    (*x, highest.max(self.plot.y)),
                    (*x, lowest.min(self.plot.bottom())),
                    &stroke,
                );
            }
        }
    }

    /// The lines from each category's highest point of a group to the category
    /// axis, which crosses the value axis the group is drawn on.
    fn write_drop_lines(&self, out: &mut String, group: &crate::ir::ChartJoins) {
        let Some(stroke) = group.drop_lines.and_then(chart_chrome_stroke) else {
            return;
        };
        let members: Vec<usize> = self.joined(group, &[ChartType::Line, ChartType::Area]);
        let Some(first) = members.first() else {
            return;
        };
        let scale: ValueScale = self.scale_of(&self.chart.series[*first]);
        let foot: f64 = self.plot.bottom() - scale.zero_fraction() * self.plot.h;
        for index in 0..self.chart.categories.len() {
            let highest: Option<(f64, f64)> = members
                .iter()
                .filter_map(|s| self.point(*s, index))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((x, y)) = highest {
                write_rule(out, (x, y.max(self.plot.y)), (x, foot), &stroke);
            }
        }
    }

    /// The series of a group that are drawn as one of `families`.
    fn joined(&self, group: &crate::ir::ChartJoins, families: &[ChartType]) -> Vec<usize> {
        group
            .series
            .clone()
            .filter(|s| {
                (self.chart.series.get(*s))
                    .is_some_and(|series| families.contains(self.chart.plot_type_of(series)))
            })
            .collect()
    }

    /// A bar from the point of a group's first line to its last one's in each
    /// category.
    fn write_up_down_bars(&self, out: &mut String, group: &crate::ir::ChartJoins) {
        let Some(bars) = group.up_down_bars else {
            return;
        };
        let lines: Vec<usize> = self.joined(group, &[ChartType::Line]);
        let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
            return;
        };
        // PowerPoint draws none for a line that stands alone.
        if first == last {
            return;
        }
        let width: f64 = self.band() / (1.0 + bars.gap_width_percent / 100.0);
        for index in 0..self.chart.categories.len() {
            let (Some((x, from)), Some((_, to))) =
                (self.point(*first, index), self.point(*last, index))
            else {
                continue;
            };
            let look = if to <= from { bars.up } else { bars.down };
            let held = |y: f64| y.clamp(self.plot.y, self.plot.bottom());
            let (top, foot): (f64, f64) = (held(from.min(to)), held(from.max(to)));
            let _ = writeln!(
                out,
                "#place(top + left, dx: {}pt, dy: {}pt, rect(width: {}pt, height: {}pt, fill: {}, stroke: {}))",
                format_f64(x - width / 2.0),
                format_f64(top),
                format_f64(width),
                format_f64(foot - top),
                chart_area_fill(&look.fill, Some((width, foot - top))),
                match look.outline {
                    ChartLine::Automatic => "0.75pt + rgb(0, 0, 0)".to_string(),
                    line => chart_chrome_stroke(line).unwrap_or_else(|| "none".to_string()),
                },
            );
        }
    }

    /// The lines joining the ends of each stacked series from bar to bar.
    fn write_stack_lines(&self, out: &mut String) {
        let Some(stroke) = (self.chart.axis_details.stack_lines).and_then(chart_chrome_stroke)
        else {
            return;
        };
        if self.chart.grouping == ChartGrouping::Clustered {
            return;
        }
        let role = ChartValueAxisRole::Primary;
        for index in 1..self.chart.categories.len() {
            let before: Vec<(usize, Plot)> = self.bar_rects(role, index - 1);
            for (s, rect) in self.bar_rects(role, index) {
                let Some((_, prior)) = before.iter().find(|(at, _)| *at == s) else {
                    continue;
                };
                let (Some(from), Some(to)) = (self.bar_ends(s, index - 1), self.bar_ends(s, index))
                else {
                    continue;
                };
                // From the side of one bar that faces the other.
                if self.horizontal {
                    let up: bool = rect.y < prior.y;
                    let edge = |bar: &Plot, top: bool| if top { bar.y } else { bar.bottom() };
                    write_rule(
                        out,
                        (from.tip, edge(prior, up)),
                        (to.tip, edge(&rect, !up)),
                        &stroke,
                    );
                } else {
                    let on: bool = rect.x > prior.x;
                    let edge = |bar: &Plot, right: bool| if right { bar.right() } else { bar.x };
                    write_rule(
                        out,
                        (edge(prior, on), from.tip),
                        (edge(&rect, !on), to.tip),
                        &stroke,
                    );
                }
            }
        }
    }

    fn write_lines(&self, out: &mut String) {
        for (s, series) in self.chart.series.iter().enumerate() {
            let color: String = series_color(series, s, 0, &self.chart.theme_accent_colors);
            if is_bubble_chart(self.chart) {
                bubble::write_series(out, self.chart, (s, series), &color, self.room, |index| {
                    self.point(s, index)
                });
                continue;
            }
            if !matches!(
                self.chart.plot_type_of(series),
                ChartType::Line | ChartType::Scatter
            ) {
                continue;
            }
            let paths: Vec<Vec<(usize, (f64, f64))>> = self.paths(s);
            for path in &paths {
                if path.len() < 2 || series.line_hidden {
                    continue;
                }
                let points: Vec<(f64, f64)> = path.iter().map(|(_, point)| *point).collect();
                let segments: String = if series
                    .smooth
                    .unwrap_or(self.chart.axis_details.absent_is_true)
                    && points.len() > 2
                {
                    smooth_curve_segments(&points)
                } else {
                    polyline_curve_segments(&points)
                };
                write_plotted(
                    out,
                    self.clip_for(&points),
                    &format!(
                        "{}#place(top + left, curve(stroke: {}, {segments}))",
                        look::line_shadow(series, series_line_pt(series), &segments),
                        line_stroke(series, &color),
                    ),
                );
            }
            for (_, (x, y)) in paths.iter().flatten() {
                if self.inside((*x, *y)) {
                    let half: f64 = series_marker_size_pt(series) / 2.0;
                    if series.marker_symbol != Some(MarkerSymbol::Off) {
                        // The shapes differ little under a blur: that of the
                        // disc with their mean extent stands for all.
                        let shade: f64 = half * MARKER_SHADE_SHARE;
                        look::write_disc_shadow(out, series, (*x, *y), (shade, shade), 0.0);
                    }
                    out.push_str(&marker_markup(
                        s,
                        series,
                        (*x, *y),
                        &color,
                        series_marker_size_pt(series),
                    ));
                }
            }
        }
    }

    fn write_data_labels(&self, out: &mut String) {
        let chart: &Chart = self.chart;
        for role in [ChartValueAxisRole::Primary, ChartValueAxisRole::Secondary] {
            for index in 0..chart.categories.len() {
                let rects: Vec<(usize, Plot)> = self.bar_rects(role, index);
                let total: f64 =
                    category_total(rects.iter().map(|(s, _)| &chart.series[*s]), index);
                for (s, rect) in rects {
                    if let Some(ends) = self.bar_ends(s, index) {
                        self.write_bar_label(out, (s, index), rect, ends, total, Some(self.frame));
                    }
                }
            }
        }
        let radii = is_bubble_chart(chart).then(|| bubble::Radii::new(chart, self.room));
        for (s, series) in chart.series.iter().enumerate() {
            let family: &ChartType = chart.plot_type_of(series);
            if series.data_labels.is_empty() || matches!(family, ChartType::Bar | ChartType::Column)
            {
                continue;
            }
            for index in 0..series.values.len() {
                if let Some(point) = self.point(s, index).filter(|point| self.inside(*point)) {
                    self.write_point_label(out, (s, index), point, radii.as_ref());
                }
            }
        }
    }

    /// Whether `invertIfNegative` counts a bar as negative: a stacked one where
    /// its own value is, wherever the category axis crosses, and any other
    /// where it ends below that crossing. Measured in Excel and PowerPoint for
    /// Windows.
    fn is_negative(&self, series: &crate::ir::ChartSeries, index: usize) -> bool {
        if stacks(self.chart, series) {
            return series
                .value_at_point(index)
                .is_some_and(|value| value < 0.0);
        }
        (series.drawn_at_point(index)).is_some_and(|value| value < self.scale_of(series).crossing)
    }

    /// The ends of a flat bar. Office starts a bar at the plot's edge where its
    /// foot lies outside, and lets it run on to its end: 31 on an axis from 40
    /// grows down.
    fn bar_ends(&self, s: usize, index: usize) -> Option<BarEnds> {
        let span: Span = self.span(s, index)?;
        let scale: ValueScale = self.scale_of(self.chart.series.get(s)?);
        let (from, to): (f64, f64) = (scale.fraction(span.base), scale.raw_fraction(span.end));
        let place = |share: f64| {
            if self.horizontal {
                self.plot.x + share * self.plot.w
            } else {
                self.plot.y + (1.0 - share) * self.plot.h
            }
        };
        Some(BarEnds {
            foot: place(from),
            tip: place(to),
            backward: to < from || (to == from && scale.reversed),
        })
    }

    /// The label of the bar `rect`, kept in a chart of the size `inside`.
    fn write_bar_label(
        &self,
        out: &mut String,
        (s, index): (usize, usize),
        rect: Plot,
        ends: BarEnds,
        total: f64,
        inside: Option<(f64, f64)>,
    ) {
        let series: &crate::ir::ChartSeries = &self.chart.series[s];
        let Some(text) = data_label_text_sharing(self.chart, series, index, total, None) else {
            return;
        };
        let label = labels::PointLabel::new(self.chart, series, index, &text, self.frame);
        let BarEnds {
            foot,
            tip,
            backward: negative,
        } = ends;
        let gap: f64 = if self.horizontal {
            LABEL_SIDE_GAP_PT
        } else {
            LABEL_STACK_GAP_PT
        };
        let middle: (f64, f64) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        // The bar's far end and its foot, whichever way it grows.
        let position: DataLabelPosition = label.position.unwrap_or(series.data_labels.position);
        let half_w: f64 = label.text_w / 2.0;
        let half_h: f64 = label.text_h / 2.0;
        let half: f64 = if self.horizontal { half_w } else { half_h };
        let outward: f64 = if self.horizontal != negative {
            1.0
        } else {
            -1.0
        };
        let along: f64 = match position {
            DataLabelPosition::Center => (foot + tip) / 2.0,
            DataLabelPosition::InsideEnd => tip - outward * (half + gap),
            DataLabelPosition::InsideBase => foot + outward * (half + gap),
            _ => tip + outward * (half + gap),
        };
        let centre: (f64, f64) = if self.horizontal {
            (along, middle.1)
        } else {
            (middle.0, along)
        };
        let centre: (f64, f64) = inside.map_or(centre, |frame| label.kept_inside(centre, frame));
        let aim: f64 = tip - outward * labels::BAR_TIP_PT;
        let aim: (f64, f64) = if self.horizontal {
            (aim, middle.1)
        } else {
            (middle.0, aim)
        };
        label.write(out, centre, aim);
    }

    fn write_point_label(
        &self,
        out: &mut String,
        (s, index): (usize, usize),
        (x, y): (f64, f64),
        bubbles: Option<&bubble::Radii>,
    ) {
        let series: &crate::ir::ChartSeries = &self.chart.series[s];
        let Some(text) = data_label_text_sharing(self.chart, series, index, 0.0, None) else {
            return;
        };
        let label = labels::PointLabel::new(self.chart, series, index, &text, self.frame);
        let labels: &crate::ir::DataLabels = &series.data_labels;
        let marked: bool = series.marker_symbol != Some(MarkerSymbol::Off);
        let marker: f64 = if let Some(radii) = bubbles {
            radii.of(series, index).unwrap_or(0.0)
        } else if marked {
            series_marker_size_pt(series) / 2.0
        } else {
            UNMARKED_POINT_PT
        };
        let reach: f64 = marker + LABEL_SIDE_GAP_PT;
        let aside: f64 = reach + label.text_w / 2.0;
        let above: f64 = marker + LABEL_STACK_GAP_PT + label.text_h / 2.0;
        // A label that was moved and states no position goes from its default.
        let position: DataLabelPosition = if let Some(own) = label.position {
            own
        } else if labels.position_stated && label.moved.is_none() {
            labels.position
        } else if matches!(self.chart.plot_type_of(series), ChartType::Area) {
            DataLabelPosition::Center
        } else {
            DataLabelPosition::Right
        };
        let (dx, dy): (f64, f64) = match position {
            DataLabelPosition::Right => (aside, 0.0),
            DataLabelPosition::Left => (-aside, 0.0),
            DataLabelPosition::Above | DataLabelPosition::OutsideEnd => (0.0, -above),
            DataLabelPosition::Below | DataLabelPosition::InsideBase => (0.0, above),
            DataLabelPosition::Center | DataLabelPosition::InsideEnd => (0.0, 0.0),
        };
        // PowerPoint labels an area halfway down it.
        let halfway: f64 = if self.chart.axis_details.on_slide
            && !self.horizontal
            && matches!(self.chart.plot_type_of(series), ChartType::Area)
        {
            self.span(s, index).map_or(0.0, |span| {
                let share: f64 = self.scale_of(series).fraction(span.base);
                (self.plot.y + (1.0 - share) * self.plot.h - y) / 2.0
            })
        } else {
            0.0
        };
        label.write(out, (x + dx, y + dy + halfway), (x, y));
    }
}

/// One marker `size` points across, centred on `(x, y)`: the shape its series
/// states or the next of Excel's nine, outlined in the series' colour.
fn marker_markup(
    series_index: usize,
    series: &crate::ir::ChartSeries,
    (x, y): (f64, f64),
    color: &str,
    size: f64,
) -> String {
    const CYCLE: [MarkerSymbol; 9] = [
        MarkerSymbol::Diamond,
        MarkerSymbol::Square,
        MarkerSymbol::Triangle,
        MarkerSymbol::Cross,
        MarkerSymbol::Star,
        MarkerSymbol::Circle,
        MarkerSymbol::Plus,
        MarkerSymbol::Dot,
        MarkerSymbol::Dash,
    ];
    let style = &series.marker_style;
    let fill: String = if style.fill_mode == crate::ir::ChartFillMode::Suppressed {
        "none".to_string()
    } else {
        match style.fill {
            None => look::fill(series, color, None),
            _ => marker_paint(style.fill, style.fill_alpha, color),
        }
    };
    let stroke: String = match style.line {
        ChartLine::Suppressed => "none".to_string(),
        ChartLine::Automatic => format!("0.75pt + {}", look::line(series, color)),
        ChartLine::Explicit {
            width_pt,
            color: outline,
            alpha,
        } => format!(
            "{}pt + {}",
            format_f64(width_pt.unwrap_or(0.75)),
            marker_paint(outline, alpha, color)
        ),
    };
    let half: f64 = size / 2.0;
    let pair = |(dx, dy): (f64, f64)| {
        format!(
            "({}pt, {}pt)",
            format_f64(x + dx * half),
            format_f64(y + dy * half)
        )
    };
    let polygon = |corners: &[(f64, f64)]| -> String {
        let corners: Vec<String> = corners.iter().map(|corner| pair(*corner)).collect();
        format!(
            "#place(top + left, polygon(fill: {fill}, stroke: {stroke}, {}))\n",
            corners.join(", ")
        )
    };
    let strokes = |lines: &[[(f64, f64); 2]]| -> String {
        let lines: Vec<String> = lines
            .iter()
            .map(|[from, to]| format!("curve.move({}), curve.line({})", pair(*from), pair(*to)))
            .collect();
        format!(
            "#place(top + left, curve(stroke: {stroke}, {}))\n",
            lines.join(", ")
        )
    };
    let bar =
        |from: f64| -> String { polygon(&[(from, -0.2), (1.0, -0.2), (1.0, 0.2), (from, 0.2)]) };
    let slants = [[(-1.0, -1.0), (1.0, 1.0)], [(1.0, -1.0), (-1.0, 1.0)]];
    let upright = [(0.0, -1.0), (0.0, 1.0)];
    match series
        .marker_symbol
        .unwrap_or(CYCLE[series_index % CYCLE.len()])
    {
        MarkerSymbol::Off => String::new(),
        MarkerSymbol::Diamond => polygon(&[(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)]),
        MarkerSymbol::Square => polygon(&[(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]),
        MarkerSymbol::Triangle => polygon(&[(0.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]),
        MarkerSymbol::Circle => format!(
            "#place(top + left, dx: {}pt, dy: {}pt, circle(radius: {}pt, fill: {fill}, stroke: {stroke}))\n",
            format_f64(x - half),
            format_f64(y - half),
            format_f64(half)
        ),
        MarkerSymbol::Cross => strokes(&slants),
        MarkerSymbol::Star => strokes(&[slants[0], slants[1], upright]),
        // Excel draws a plus and a dot from the point rightwards only.
        MarkerSymbol::Plus => strokes(&[upright, [(0.0, 0.0), (1.0, 0.0)]]),
        MarkerSymbol::Dot => bar(0.0),
        MarkerSymbol::Dash => bar(-1.0),
    }
}

/// The most marks of one series that get a gradient fitted to their size. Each
/// such paint is its own, and thousands of them cost gigabytes, while marks so
/// many are too small to show the difference.
const SIZED_PAINTS: usize = 500;

/// A filled series' paint, gradients and patterns included, on a mark `size`
/// wide and high, where that is known.
fn fill_paint(series: &crate::ir::ChartSeries, color: &str, size: Option<(f64, f64)>) -> String {
    let size: Option<(f64, f64)> = size.filter(|_| series.values.len() <= SIZED_PAINTS);
    match &series.area_paint {
        Some(paint) => own_paint(paint, color, size),
        None => look::fill(series, color, size),
    }
}

/// What `paint` makes of a mark whose plain colour is `color`.
fn own_paint(paint: &crate::ir::ChartAreaPaint, color: &str, size: Option<(f64, f64)>) -> String {
    match paint {
        crate::ir::ChartAreaPaint::Gradient(gradient) => {
            chart_area_fill(&ChartAreaFill::Gradient(*gradient), size)
        }
        _ => area_paint(Some(paint), color),
    }
}

/// The paint of one point, `color` being the plain colour it resolves to: a
/// point's own fill replaces the series' gradient or pattern.
fn point_paint(
    series: &crate::ir::ChartSeries,
    index: usize,
    color: &str,
    size: Option<(f64, f64)>,
) -> String {
    let size: Option<(f64, f64)> = size.filter(|_| series.values.len() <= SIZED_PAINTS);
    let own = series.point_paints.iter().find(|(at, _)| *at == index);
    if let Some((_, paint)) = own {
        own_paint(paint, color, size)
    } else if color == "none" || series.point_fills.get(index).copied().flatten().is_some() {
        color.to_string()
    } else {
        fill_paint(series, color, size)
    }
}

/// A dash array for a stroke `width_pt` wide. A round or square cap adds half
/// the width to each end of a dash, so Excel shortens the dashes by as much.
fn dash_array(
    dash: BorderLineStyle,
    width_pt: f64,
    cap: Option<crate::ir::LineCap>,
) -> Option<String> {
    let dashes = fmt::drawingml_dash_array_pt(dash, width_pt)?;
    let lengths: Vec<String> = fmt::capped_dash_array(&dashes, width_pt, cap.unwrap_or_default())
        .map(|length| format!("{}pt", format_f64(length)))
        .collect();
    Some(format!("({})", lengths.join(", ")))
}

/// A plain or a dashed stroke.
fn dashed_stroke(
    color: &str,
    width_pt: f64,
    dash: Option<BorderLineStyle>,
    cap: Option<crate::ir::LineCap>,
) -> String {
    let width: String = format_f64(width_pt);
    let Some(dash) = dash.and_then(|dash| dash_array(dash, width_pt, cap)) else {
        return format!("{width}pt + {color}");
    };
    let cap: &str = match cap {
        Some(crate::ir::LineCap::Round) => ", cap: \"round\"",
        Some(crate::ir::LineCap::Square) => ", cap: \"square\"",
        _ => "",
    };
    format!("(paint: {color}, thickness: {width}pt, dash: {dash}{cap})")
}

/// The stroke of a series' line, dashes included.
fn line_stroke(series: &crate::ir::ChartSeries, color: &str) -> String {
    let seen_through: Option<String> = series
        .outline
        .filter(|outline| outline.alpha.is_some() && rgb(&outline.color) == color)
        .map(|outline| chart_text_paint(&outline.color, outline.alpha));
    let color: &str = &seen_through.unwrap_or_else(|| look::line(series, color));
    let stroke: String = series_stroke(series, color);
    let width: f64 = series_line_pt(series);
    let cap: Option<crate::ir::LineCap> = series.line_geometry.cap;
    match series
        .line_dash
        .and_then(|dash| dash_array(dash, width, cap))
        .zip(stroke.strip_suffix(')').filter(|_| stroke.starts_with('(')))
    {
        Some((dash, open)) => format!("{open}, dash: {dash})"),
        None if series.line_dash.is_some() => dashed_stroke(color, width, series.line_dash, cap),
        None => stroke,
    }
}

/// The curve Excel draws through a smoothed series' points: a cubic between
/// each two, its tangent at a point a sixth of the way between the point's
/// neighbours, and at either end a third of the way to the next point.
fn smooth_curve_segments(points: &[(f64, f64)]) -> String {
    let last: usize = points.len() - 1;
    let handle = |index: usize| -> (f64, f64) {
        let (before, after) = (
            points[index.saturating_sub(1)],
            points[(index + 1).min(last)],
        );
        let share: f64 = if index == 0 || index == last {
            3.0
        } else {
            6.0
        };
        ((after.0 - before.0) / share, (after.1 - before.1) / share)
    };
    let pair = |(x, y): (f64, f64)| format!("({}pt, {}pt)", format_f64(x), format_f64(y));
    let mut segments: String = format!("curve.move({})", pair(points[0]));
    for index in 0..last {
        let (from, to) = (points[index], points[index + 1]);
        let (out_x, out_y) = handle(index);
        let (in_x, in_y) = handle(index + 1);
        let _ = write!(
            segments,
            ", curve.cubic({}, {}, {})",
            pair((from.0 + out_x, from.1 + out_y)),
            pair((to.0 - in_x, to.1 - in_y)),
            pair(to)
        );
    }
    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A label cut short keeps every letter that fits beside the ellipsis.
    #[test]
    fn a_shortened_label_keeps_the_most_letters_that_fit() {
        let face = Face::new(Some("Calibri"), false, 10.0);
        let label = "Regional totals and more".repeat(3);
        for max_w in [0.0, 5.0, 12.0, 40.0, 133.0] {
            let mut text = label.clone();
            shorten(&mut text, &face, max_w);
            let kept = text.strip_suffix(ELLIPSIS).expect("cut short");
            assert!(label.starts_with(kept));
            let fits =
                |letters: usize| face.width(&label[..letters]) + face.width(ELLIPSIS) <= max_w;
            assert!(kept.is_empty() || fits(kept.len()), "{max_w}");
            assert!(!fits(kept.len() + 1), "{max_w}");
        }
        let mut empty = String::new();
        shorten(&mut empty, &face, -1.0);
        assert_eq!(empty, ELLIPSIS);
        let mut whole = label.clone();
        shorten(&mut whole, &face, 10_000.0);
        assert_eq!(whole, label);
    }

    /// A face without ideographs has them from one that sets them an em wide,
    /// and their half-width forms half of one.
    #[test]
    fn ideographs_a_face_lacks_are_an_em_wide() {
        let face = Face::new(Some("Calibri"), false, 10.0);
        let latin = face.width("AB");
        for (text, ems) in [
            ("\u{65e5}\u{672c}", 2.0),
            ("\u{ff21}\u{ff22}", 2.0),
            ("\u{f900}", 1.0),
            ("\u{ff76}\u{ff85}", 1.0),
        ] {
            let width = face.width(&format!("A{text}B"));
            assert!((width - latin - ems * 10.0).abs() < 1e-6, "{text}: {width}");
        }
    }
}
