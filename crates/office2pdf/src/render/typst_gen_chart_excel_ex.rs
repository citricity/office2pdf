//! Waterfalls, funnels, histograms and paretos (chartEx charts a classic
//! family draws) as Excel on Windows lays them out.
//!
//! Excel sets these charts by rules of their own: everything keeps one edge
//! clearance from the chart area, each part takes its text plus a fixed
//! padding, and category labels that do not fit side by side are set in two
//! rows before they lean.

use super::*;
use crate::ir::{ChartExClassic, ChartExPlot};

/// How far right of the chart area's middle an extended chart's legend stands.
const ROW_SHIFT_PT: f64 = 1.8;
/// Clear space between the outermost part on each side and the chart area.
const EDGE_PT: f64 = 5.47;
/// Between a tick label, or an axis title, and what stands further in.
const CLEARANCE_PT: f64 = 6.55;
/// What a side without labels adds to [`EDGE_PT`].
const BARE_PT: f64 = 1.07;
/// What a plot without axes adds to [`EDGE_PT`].
const NO_AXES_PT: f64 = 0.33;
/// Between the title or the legend and the plot's part of the chart.
const BAND_GAP_PT: f64 = 3.8;
/// What the title's line leaves of the room between the edge clearances.
const TITLE_MARGIN_PT: f64 = 8.0;
/// What a legend's box adds to its row, and to its widest entry.
const LEGEND_PAD_PT: f64 = 14.0;
/// The same on a slide, along a row, and the least a row of small text takes.
const SLIDE_LEGEND_PAD_PT: f64 = 10.3;
const SLIDE_LEGEND_ROW_PT: f64 = 25.0;
const LEGEND_SIDE_PAD_PT: f64 = 14.4;
/// From a side legend's box to its keys.
const LEGEND_KEY_LEAD_PT: f64 = 8.95;
const LEGEND_KEY_PT: f64 = 7.08;
const LEGEND_KEY_GAP_PT: f64 = 3.96;
/// Between the entries along a legend's row, and between a side legend's.
const LEGEND_ENTRY_GAP_PT: f64 = 7.4;
const LEGEND_ENTRY_LEAD_PT: f64 = 7.0;
/// What a second value axis adds beside each axis and above the plot.
const TWO_AXES_SIDE_PT: f64 = 6.48;
const TWO_AXES_TOP_PT: f64 = 0.85;
/// The widest a staggered label is set, over its slot.
const STAGGER_SHARE: f64 = 1.27;
/// The narrowest slot whose label is cut to stand in one of two rows, over
/// the size.
const CUT_SLOT_EM: f64 = 4.6;
/// The turns labels lean by, the flattest that holds them first.
const LEANS_DEG: [f64; 2] = [30.0, 60.0];
/// How far the first leaning label may push the plot in.
const LEAN_PUSH_PT: f64 = 5.0;
/// How far apart leaning labels stand across their lines, over the size.
const LEAN_PITCH_EM: f64 = 1.56;
/// The most of the chart's height the category labels take.
const LABELS_HEIGHT_SHARE: f64 = 0.3;
/// The narrowest slot every label is shown in, over the size.
const SHOWN_SLOT_EM: f64 = 0.9;

/// The colour of a label that prints whole beside or across the mark that it
/// does not fit in: seen on the chart's ground and on most marks.
pub(in super::super) const OFF_MARK_TEXT: Color = Color::new(38, 38, 38);

/// The plan of a chart laid out here.
pub(super) fn plan_of(chart: &Chart) -> Option<&ChartExClassic> {
    match &chart.ex_plot {
        Some(ChartExPlot::Classic(plan)) => Some(plan),
        _ => None,
    }
}

/// `text` cut at a space, an ellipsis after it, to fit in `room`; `None`
/// where not even its first word does.
fn cut_at_words(text: &str, room: f64, face: &Face) -> Option<String> {
    if face.width(text) <= room {
        return Some(text.to_string());
    }
    let ends: Vec<usize> = text.match_indices(' ').map(|(at, _)| at).collect();
    // Longer cuts are wider, so the last that fits is found by halves.
    let cut = |end: usize| format!("{}{ELLIPSIS}", text[..end].trim_end());
    let fitting: usize = ends.partition_point(|end| face.width(&cut(*end)) <= room);
    fitting
        .checked_sub(1)
        .and_then(|last| ends.get(last))
        .map(|end| cut(*end))
        .filter(|cut| cut.chars().count() > 1)
}

/// How far off its place Excel sets a label it cut short.
fn cut_shift(text: &str, face: &Face) -> f64 {
    if text.ends_with(ELLIPSIS) {
        face.width(ELLIPSIS) / 2.0
    } else {
        0.0
    }
}

/// How the category labels stand under a vertical plot.
#[derive(Debug, PartialEq)]
enum Setting {
    /// Side by side in one row, or alternately in the second one and the
    /// first.
    Rows(usize),
    /// Turned, by these degrees, to read upwards.
    Turned(f64),
    /// Upright, on lines this far apart: whole names that none of the others
    /// holds, given one after another with line breaks between.
    Whole(f64),
}

/// `room` is what stands left of the plot for the first one to lean into.
fn set_categories(texts: &[String], face: &Face, slot: f64, room: f64) -> (Setting, Vec<String>) {
    if face.widest(texts) <= slot {
        return (Setting::Rows(1), texts.to_vec());
    }
    let cut: Option<Vec<String>> = texts
        .iter()
        .map(|text| cut_at_words(text, STAGGER_SHARE * slot, face))
        .collect();
    if let Some(cut) = cut
        && (cut == texts || slot >= CUT_SLOT_EM * face.size)
    {
        return (Setting::Rows(2), cut);
    }
    // The first label may push the plot in only a little.
    let first: f64 = texts.first().map_or(0.0, |text| face.width(text));
    let deg: f64 = LEANS_DEG
        .into_iter()
        .find(|deg| {
            let turn: f64 = deg.to_radians();
            slot * turn.sin() >= LEAN_PITCH_EM * face.size
                && first * turn.cos() <= room + slot / 2.0 + LEAN_PUSH_PT
        })
        .unwrap_or(90.0);
    (Setting::Turned(deg), texts.to_vec())
}

/// The height turned labels take, cutting short those that would take more
/// than their share of the chart.
fn turned_height(texts: &mut [String], face: &Face, deg: f64, frame_h: f64) -> f64 {
    let turn: f64 = deg.to_radians();
    let across: f64 = (face.ascent + face.descent) * turn.cos();
    let longest: f64 = ((LABELS_HEIGHT_SHARE * frame_h - across) / turn.sin()).max(0.0);
    for text in texts.iter_mut() {
        if face.width(text) > longest {
            match cut_at_words(text, longest, face) {
                Some(cut) => *text = cut,
                None => shorten(text, face, longest),
            }
        }
    }
    face.widest(texts) * turn.sin() + across
}

/// The widest of some lines.
fn widest_line(lines: &[String], face: &Face) -> String {
    let widest = lines
        .iter()
        .max_by(|a, b| face.width(a).total_cmp(&face.width(b)));
    widest.cloned().unwrap_or_default()
}

/// How whole names stand under slots `slot` wide: as PowerPoint sets them
/// where it cuts none, or else upright on several lines.
fn set_whole(
    texts: &[String],
    face: &Face,
    (setting, names): (Setting, Vec<String>),
    slot: f64,
    frame_h: f64,
) -> (Setting, Vec<String>) {
    let widest_word: f64 = (texts.iter().flat_map(|text| text.split_whitespace()))
        .map(|word| face.width(word) + 0.01)
        .fold(0.0, f64::max);
    let longest: f64 = (LABELS_HEIGHT_SHARE * frame_h)
        .max(4.0 * face.size)
        .max(widest_word.min(WHOLE_WORD_SHARE * frame_h));
    let fits: bool = match setting {
        Setting::Turned(deg) => {
            let turn: f64 = deg.to_radians();
            slot >= SHOWN_SLOT_EM * face.size
                && face.widest(texts) * turn.sin() + (face.ascent + face.descent) * turn.cos()
                    <= longest
        }
        _ => names == texts,
    };
    if fits {
        return (setting, names);
    }
    let names: Vec<String> = texts
        .iter()
        .map(|text| flowed_lines(text, longest, face).join("\n"))
        .collect();
    let most: usize = names
        .iter()
        .map(|name| name.lines().count())
        .max()
        .unwrap_or(1)
        .max(1);
    (Setting::Whole(face.line.min(slot / most as f64)), names)
}

/// The legend: its entries' names and paints.
struct ExLegend<'a> {
    entries: Vec<(String, String, String)>,
    /// The lines of each name where names print whole; its entry holds the
    /// widest of them then.
    whole: Vec<Vec<String>>,
    face: Face<'a>,
    /// What the band of its row takes beyond the line, gap aside.
    row_pad: f64,
}

impl<'a> ExLegend<'a> {
    /// Names are cut to what a chart `frame_w` wide has room for: its whole
    /// width in a row, and the share a legend may take beside its plot.
    fn new(chart: &'a Chart, frame_w: f64) -> Option<Self> {
        let entries: Vec<(String, String, String)> = axis_legend_items(chart)
            .into_iter()
            .map(|item| {
                let series: &crate::ir::ChartSeries = &chart.series[item.series];
                (
                    item.name,
                    fill_paint(series, &item.color, None),
                    bar_outline_stroke(series),
                )
            })
            .collect();
        Self::of(chart, frame_w, entries)
    }

    /// The same for these entries, each a name, a fill and an outline.
    fn of(
        chart: &'a Chart,
        frame_w: f64,
        mut entries: Vec<(String, String, String)>,
    ) -> Option<Self> {
        if !chart.has_legend {
            return None;
        }
        let face = Face::new(
            part_face(chart, &chart.axis_details.typefaces.legend),
            chart_legend_text_is_bold(chart),
            chart_legend_text_pt(chart),
        );
        let room: f64 = if chart.legend_position.is_horizontal() {
            frame_w - 2.0 * EDGE_PT
        } else {
            SIDE_LEGEND_SHARE * frame_w
        };
        let longest: f64 = room - LEGEND_KEY_PT - LEGEND_KEY_GAP_PT;
        let mut whole: Vec<Vec<String>> = Vec::new();
        for (name, _, _) in &mut entries {
            if chart.axis_details.whole_names {
                let lines: Vec<String> = flowed_lines(name, longest.max(2.0 * face.size), &face);
                *name = widest_line(&lines, &face);
                whole.push(lines);
            } else {
                shorten(name, &face, longest.max(0.0));
            }
        }
        let row_pad: f64 = if chart.axis_details.on_slide {
            SLIDE_LEGEND_PAD_PT.max(SLIDE_LEGEND_ROW_PT - face.line)
        } else {
            LEGEND_PAD_PT
        };
        (!entries.is_empty()).then_some(ExLegend {
            entries,
            whole,
            face,
            row_pad,
        })
    }

    fn entry_width(&self, name: &str) -> f64 {
        LEGEND_KEY_PT + LEGEND_KEY_GAP_PT + self.face.width(name)
    }

    fn widest(&self) -> f64 {
        self.entries
            .iter()
            .map(|(name, _, _)| self.entry_width(name))
            .fold(0.0, f64::max)
    }

    /// What the legend takes off the plot's `(left, top, right, bottom)`.
    fn bands(&self, position: LegendPosition) -> (f64, f64, f64, f64) {
        let side: f64 = self.widest() + LEGEND_SIDE_PAD_PT + BAND_GAP_PT;
        let more: usize = self.whole.iter().map(Vec::len).max().unwrap_or(1).max(1) - 1;
        let row: f64 = (1 + more) as f64 * self.face.line + self.row_pad + BAND_GAP_PT;
        match position {
            LegendPosition::Left => (side, 0.0, 0.0, 0.0),
            LegendPosition::Right | LegendPosition::TopRight => (0.0, 0.0, side, 0.0),
            LegendPosition::Top => (0.0, row, 0.0, 0.0),
            LegendPosition::Bottom => (0.0, 0.0, 0.0, row),
        }
    }

    fn write(&self, out: &mut String, chart: &Chart, (w, h): (f64, f64), title_band: f64) {
        let attrs: String = with_part_face(
            chart_legend_text_attrs(chart),
            chart,
            &chart.axis_details.typefaces.legend,
        );
        let half_row: f64 = (self.face.line + self.row_pad) / 2.0;
        let mut entry = |index: usize, x: f64, middle: f64, line_h: f64| {
            let (name, fill, stroke) = &self.entries[index];
            let _ = writeln!(
                out,
                "#place(top + left, dx: {}pt, dy: {}pt, rect(width: {LEGEND_KEY_PT}pt, height: {LEGEND_KEY_PT}pt, fill: {fill}, stroke: {stroke}))",
                format_f64(x),
                format_f64(middle - LEGEND_KEY_PT / 2.0),
            );
            let lines: &[String] = match self.whole.get(index) {
                Some(lines) => lines,
                None => std::slice::from_ref(name),
            };
            for (number, line) in lines.iter().enumerate() {
                write_text(
                    out,
                    (
                        x + LEGEND_KEY_PT + LEGEND_KEY_GAP_PT,
                        middle + self.face.seat() + number as f64 * line_h,
                    ),
                    Anchor::Left,
                    self.face.width(line),
                    self.face.size,
                    &attrs,
                    &escape_typst(line),
                );
            }
        };
        let most_lines: usize = self.whole.iter().map(Vec::len).max().unwrap_or(1).max(1);
        // The lines below the first, which stand at most over half the chart.
        let line_h: f64 = self.face.line.min(h / 2.0 / most_lines as f64);
        let below: f64 = (most_lines - 1) as f64 * line_h;
        if chart.legend_position.is_horizontal() {
            let middle: f64 = if chart.legend_position == LegendPosition::Top {
                EDGE_PT + title_band + half_row
            } else {
                h - EDGE_PT - half_row - below
            };
            let taken: f64 = self
                .entries
                .iter()
                .map(|(name, _, _)| self.entry_width(name))
                .sum::<f64>()
                + (self.entries.len() - 1) as f64 * LEGEND_ENTRY_GAP_PT;
            let mut x: f64 = w / 2.0 + ROW_SHIFT_PT - taken / 2.0;
            for (index, (name, _, _)) in self.entries.iter().enumerate() {
                let width: f64 = self.entry_width(name);
                // Entries of a row wider than the chart stand over one another.
                let x_kept: f64 = if self.whole.is_empty() {
                    x
                } else {
                    x.min(w - EDGE_PT - width).max(EDGE_PT)
                };
                entry(index, x_kept, middle, line_h);
                x += width + LEGEND_ENTRY_GAP_PT;
            }
            return;
        }
        let pitch: f64 = self.face.line + LEGEND_ENTRY_LEAD_PT;
        let x: f64 = if chart.legend_position == LegendPosition::Left {
            EDGE_PT + LEGEND_KEY_LEAD_PT
        } else {
            w - EDGE_PT - LEGEND_SIDE_PAD_PT - self.widest() + LEGEND_KEY_LEAD_PT
        };
        // Whole names share the chart's height, however many there are.
        let (pitch, line_h): (f64, f64) = if self.whole.is_empty() {
            (pitch, line_h)
        } else {
            let pitch: f64 = pitch + (most_lines - 1) as f64 * self.face.line;
            let pitch: f64 =
                pitch.min((h - title_band).max(pitch / 2.0) / self.entries.len() as f64);
            (pitch, self.face.line.min(pitch / most_lines as f64))
        };
        let first: f64 = (title_band + h) / 2.0
            - ((self.entries.len() - 1) as f64 * pitch + (most_lines - 1) as f64 * line_h) / 2.0;
        for index in 0..self.entries.len() {
            entry(index, x, first + index as f64 * pitch, line_h);
        }
    }
}

/// The chart whose clustered values reach as far as a waterfall's columns.
fn spanned_chart(chart: &Chart, plan: &ChartExClassic) -> Chart {
    let mut spanned: Chart = chart.clone();
    if plan.running.is_empty() {
        return spanned;
    }
    spanned.grouping = ChartGrouping::Clustered;
    let ends = |pick: fn(&(f64, f64)) -> f64| -> Vec<f64> {
        plan.running
            .iter()
            .map(|span| span.as_ref().map_or(0.0, pick))
            .collect()
    };
    let sides: [Vec<f64>; 2] = [ends(|span| span.0), ends(|span| span.1)];
    spanned.series.truncate(sides.len());
    for (series, values) in spanned.series.iter_mut().zip(sides) {
        series.values = values;
    }
    spanned
}

/// Draw the chart area, the title and a legend of `entries` (each a name, a
/// fill and an outline), and return what they leave for a plot without axes.
pub(in crate::render::typst_gen) fn write_surround(
    out: &mut String,
    chart: &Chart,
    entries: Vec<(String, String, String)>,
    frame: (f64, f64),
) -> (f64, f64, f64, f64) {
    let (frame_w, frame_h): (f64, f64) = frame;
    let title = ChartTitle::wrapped_at(chart, frame_w - 2.0 * EDGE_PT - TITLE_MARGIN_PT);
    let title_band: f64 = title_band(&title);
    let legend: Option<ExLegend> = ExLegend::of(chart, frame_w, entries);
    let (left, top, right, bottom): (f64, f64, f64, f64) =
        legend.as_ref().map_or((0.0, 0.0, 0.0, 0.0), |legend| {
            legend.bands(chart.legend_position)
        });
    write_chart_area(out, chart, frame);
    title.write_from(out, chart, frame, EDGE_PT);
    if let Some(legend) = &legend {
        legend.write(out, chart, frame, title_band);
    }
    let edge: f64 = EDGE_PT + NO_AXES_PT;
    (
        edge + left,
        edge + title_band + top,
        (frame_w - left - right - 2.0 * edge).max(MIN_PLOT_PT),
        (frame_h - title_band - top - bottom - 2.0 * edge).max(MIN_PLOT_PT),
    )
}

/// What the title takes off the top of the chart.
fn title_band(title: &ChartTitle) -> f64 {
    if title.lines.is_empty() {
        0.0
    } else {
        title.lines.len() as f64 * title.face.line + BAND_GAP_PT
    }
}

/// Draw `chart` over a frame `(width, height)`.
pub(super) fn generate(out: &mut String, chart: &Chart, plan: &ChartExClassic, frame: (f64, f64)) {
    let (frame_w, frame_h): (f64, f64) = frame;
    let details: &crate::ir::ChartAxisDetails = &chart.axis_details;
    let funnel: bool = matches!(chart.chart_type, ChartType::Bar);
    let axis_face =
        |family: Option<&'_ str>, style: ChartTextStyle| -> (Option<String>, bool, f64) {
            (
                family.map(str::to_string),
                chart.text_style.resolved_bold(style).unwrap_or(false),
                chart_axis_text_pt(chart, style),
            )
        };
    let value: (Option<String>, bool, f64) =
        axis_face(chart.value_axis_font_family(), chart.value_axis_text_style);
    let value_face = Face::new(value.0.as_deref(), value.1, value.2);
    let category: (Option<String>, bool, f64) = axis_face(
        chart.category_axis_font_family(),
        chart.category_axis_text_style,
    );
    let category_face = Face::new(category.0.as_deref(), category.1, category.2);
    let value_labels: bool = !funnel && !chart.value_axis_deleted;
    let category_labels: bool = !chart.category_axis_deleted;

    let title = ChartTitle::wrapped_at(chart, frame_w - 2.0 * EDGE_PT - TITLE_MARGIN_PT);
    let title_band: f64 = title_band(&title);
    let legend: Option<ExLegend> = ExLegend::new(chart, frame_w);
    let (legend_l, legend_t, legend_r, legend_b): (f64, f64, f64, f64) =
        legend.as_ref().map_or((0.0, 0.0, 0.0, 0.0), |legend| {
            legend.bands(chart.legend_position)
        });
    let axis_title = |text: &'_ Option<String>, style: ChartTextStyle| {
        text.clone().map(|text| {
            let (_, bold, size) = axis_title_face(chart, style);
            (text, bold, size, style)
        })
    };
    let value_title = axis_title(&details.stated_value_title, chart.axis_title_styles.value);
    let category_title = axis_title(
        &details.stated_category_title,
        chart.axis_title_styles.category,
    );
    let (side_title, foot_title) = if funnel {
        (category_title, value_title)
    } else {
        (value_title, category_title)
    };
    let title_line = |title: &Option<(String, bool, f64, ChartTextStyle)>| -> f64 {
        title.as_ref().map_or(0.0, |(_, bold, size, _)| {
            Face::new(chart.text_font_family.as_deref(), *bold, *size).line + CLEARANCE_PT
        })
    };

    // The second value axis, a pareto's percentages.
    let secondary: Option<&crate::ir::ChartSecondaryValueAxis> =
        chart_secondary_axis(chart).filter(|axis| !axis.deleted && !funnel);
    let (two_side, two_top): (f64, f64) = if secondary.is_some() {
        (TWO_AXES_SIDE_PT, TWO_AXES_TOP_PT)
    } else {
        (0.0, 0.0)
    };
    let edge_l: f64 = EDGE_PT + legend_l + title_line(&side_title) + two_side;
    let edge_r: f64 = EDGE_PT + legend_r + two_side;
    let top: f64 = EDGE_PT
        + title_band
        + legend_t
        + two_top
        + if value_labels {
            value_face.line / 2.0
        } else {
            BARE_PT
        };
    let floor: f64 = frame_h - EDGE_PT - legend_b - title_line(&foot_title);

    let texts: Vec<String> = chart
        .categories
        .iter()
        .map(|category| formatted_category_axis_label(chart, category))
        .collect();
    let count: f64 = texts.len().max(1) as f64;
    let spanned: Chart = spanned_chart(chart, plan);
    // Excel needs a little less room for each of these charts' tick labels.
    let slack: f64 = EXCEL_VERTICAL_UNIT_SLACK_EM * value_face.size;
    let scales = |plot_h: f64| -> (ValueScale, Option<ValueScale>) {
        let scale: ValueScale = if funnel {
            let widest: f64 = (0..chart.categories.len())
                .map(|index| category_total(chart.series.iter().skip(1), index))
                .fold(0.0, f64::max);
            let widest: f64 = if widest > 0.0 { widest } else { 1.0 };
            ValueScale::plain(0.0, widest, widest)
        } else {
            value_scale(&spanned, ChartValueAxisRole::Primary, plot_h + slack, false)
        };
        (
            scale,
            secondary.map(|_| value_scale(chart, ChartValueAxisRole::Secondary, plot_h, false)),
        )
    };
    let one_row: f64 = if category_labels && !funnel {
        category_face.line + CLEARANCE_PT
    } else {
        BARE_PT
    };
    let (mut scale, mut secondary_scale) = scales((floor - one_row - top).max(MIN_PLOT_PT));
    let secondary_face: Option<Face> = secondary.map(|axis| {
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
    let second_labels = |scale: Option<ValueScale>| -> Vec<String> {
        scale.map_or_else(Vec::new, |scale| {
            tick_labels(chart, ChartValueAxisRole::Secondary, scale)
        })
    };
    // Beside a funnel the names take up to a third of the chart.
    let side_names: Vec<String> = texts
        .iter()
        .map(|text| {
            let room: f64 = frame_w / 3.0 - BAND_GAP_PT;
            if details.whole_names {
                return flowed_lines(text, room, &category_face).join("\n");
            }
            cut_at_words(text, room, &category_face).unwrap_or_else(|| {
                let mut text: String = text.clone();
                shorten(&mut text, &category_face, room);
                text
            })
        })
        .collect();
    let left_w: Option<f64> = if funnel {
        let cut: bool = side_names != texts;
        category_labels.then(|| {
            if cut {
                frame_w / 3.0 - BAND_GAP_PT
            } else {
                category_face.widest(&side_names)
            }
        })
    } else {
        value_labels
            .then(|| value_face.widest(&tick_labels(chart, ChartValueAxisRole::Primary, scale)))
    };
    let mut left: f64 = edge_l + left_w.map_or(BARE_PT, |w| w + CLEARANCE_PT);
    let mut right: f64 = frame_w
        - edge_r
        - secondary_face.as_ref().map_or(BARE_PT, |face| {
            face.widest(&second_labels(secondary_scale)) + CLEARANCE_PT
        });
    let slot_of = |left: f64, right: f64| (right - left).max(MIN_PLOT_PT) / count;

    // The category labels of a vertical plot, and what they take under it.
    let mut setting: Setting = Setting::Rows(1);
    let mut names: Vec<String> = Vec::new();
    let mut foot: f64 = one_row;
    if category_labels && !funnel && !texts.is_empty() {
        (setting, names) = set_categories(
            &texts,
            &category_face,
            slot_of(left, right),
            left - EDGE_PT - legend_l,
        );
        if details.whole_names {
            let slot: f64 = slot_of(left, right);
            (setting, names) = set_whole(&texts, &category_face, (setting, names), slot, frame_h);
        }
        foot = CLEARANCE_PT
            + match setting {
                Setting::Rows(rows) => rows as f64 * category_face.line,
                Setting::Turned(deg) => turned_height(&mut names, &category_face, deg, frame_h),
                Setting::Whole(_) => names
                    .iter()
                    .flat_map(|name| name.lines())
                    .map(|line| category_face.width(line))
                    .fold(0.0, f64::max),
            };
        // The outermost labels stay clear of the chart area's edges.
        let half_slot: f64 = slot_of(left, right) / 2.0;
        let reach = |name: Option<&String>| name.map_or(0.0, |name| category_face.width(name));
        let (over_l, over_r): (f64, f64) = match setting {
            Setting::Rows(_) => (reach(names.first()) / 2.0, reach(names.last()) / 2.0),
            Setting::Turned(deg) => {
                let turn: f64 = deg.to_radians();
                let line: f64 = category_face.line / 2.0 * turn.sin();
                (reach(names.first()) * turn.cos() + line, line)
            }
            Setting::Whole(_) => (0.0, 0.0),
        };
        left = left.max(EDGE_PT + legend_l + over_l - half_slot);
        right = right.min(frame_w - EDGE_PT - legend_r - over_r + half_slot);
    }
    let plot = Plot {
        x: left,
        y: top,
        w: (right - left).max(MIN_PLOT_PT),
        h: (floor - foot - top).max(MIN_PLOT_PT),
    };
    if foot > one_row {
        (scale, secondary_scale) = scales(plot.h);
    }

    write_chart_area(out, chart, frame);
    write_plot_area(out, chart, plot);
    let canvas = Canvas {
        chart,
        frame,
        plot,
        room: (plot.w, plot.h),
        horizontal: funnel,
        primary: scale,
        secondary: secondary_scale,
        x_scale: None,
    };
    if !funnel {
        canvas.write_gridlines(out);
    }
    canvas.write_bars(out);
    if plan.connectors {
        write_connectors(out, &canvas, plan);
    }
    canvas.write_axes(out);
    canvas.write_lines(out);
    write_labels(out, &canvas, plan);

    if value_labels {
        let attrs: String = chart_value_text_attrs(chart);
        let labels: Vec<String> = tick_labels(chart, ChartValueAxisRole::Primary, scale);
        for (tick, text) in scale.ticks().iter().zip(&labels) {
            write_text(
                out,
                (
                    plot.x - CLEARANCE_PT,
                    plot.y + (1.0 - scale.fraction(*tick)) * plot.h + value_face.seat(),
                ),
                Anchor::Right,
                value_face.width(text),
                value_face.size,
                &attrs,
                &escape_typst(text),
            );
        }
    }
    if let (Some(axis), Some(scale), Some(face)) =
        (secondary, secondary_scale, secondary_face.as_ref())
    {
        let attrs: String =
            chart_axis_font_attrs(chart, axis.text_style, axis.text_font_family.as_deref());
        for (tick, text) in scale.ticks().iter().zip(&second_labels(secondary_scale)) {
            write_text(
                out,
                (
                    plot.right() + CLEARANCE_PT,
                    plot.y + (1.0 - scale.fraction(*tick)) * plot.h + face.seat(),
                ),
                Anchor::Left,
                face.width(text),
                face.size,
                &attrs,
                &escape_typst(text),
            );
        }
    }
    let attrs: String = chart_category_text_attrs(chart);
    if funnel && category_labels {
        let step: usize = if details.whole_names {
            1
        } else {
            (category_face.line / canvas.band()).ceil().max(1.0) as usize
        };
        // The bars run upwards, so the first category is the last one here.
        for (from_top, name) in side_names.iter().rev().enumerate().step_by(step) {
            // Whole names take as many lines as they need, over one another
            // where a bar is lower than that.
            let lines: Vec<&str> = name.lines().collect();
            let pitch: f64 = category_face
                .line
                .min(canvas.band() / lines.len().max(1) as f64);
            let above: f64 = lines.len().saturating_sub(1) as f64 * pitch / 2.0;
            for (number, line) in lines.iter().enumerate() {
                write_text(
                    out,
                    (
                        plot.x - CLEARANCE_PT - cut_shift(line, &category_face),
                        plot.y + (from_top as f64 + 0.5) * canvas.band() + category_face.seat()
                            - above
                            + number as f64 * pitch,
                    ),
                    Anchor::Right,
                    category_face.width(line),
                    category_face.size,
                    &attrs,
                    &escape_category_axis_label(line),
                );
            }
        }
    }
    write_names(out, &canvas, &category_face, &setting, &names, &attrs);

    let title_attrs_of = |style: ChartTextStyle, typeface: &Option<String>| {
        with_part_face(
            title_attrs(&axis_title_text_args(chart, style)),
            chart,
            typeface,
        )
    };
    let typefaces = &details.typefaces;
    let (side_typeface, foot_typeface) = if funnel {
        (&typefaces.category_title, &typefaces.value_title)
    } else {
        (&typefaces.value_title, &typefaces.category_title)
    };
    if let Some((text, bold, size, style)) = &side_title {
        let face = Face::new(part_face(chart, side_typeface), *bold, *size);
        write_turned_text(
            out,
            (EDGE_PT + legend_l + face.ascent, plot.y + plot.h / 2.0),
            -90.0,
            Anchor::Center,
            (face.width(text), face.size),
            &title_attrs_of(*style, side_typeface),
            &escape_typst(text),
        );
    }
    if let Some((text, bold, size, style)) = &foot_title {
        let face = Face::new(part_face(chart, foot_typeface), *bold, *size);
        write_text(
            out,
            (
                plot.x + plot.w / 2.0,
                frame_h - EDGE_PT - legend_b - face.descent,
            ),
            Anchor::Center,
            face.width(text),
            face.size,
            &title_attrs_of(*style, foot_typeface),
            &escape_typst(text),
        );
    }
    title.write_from(out, chart, frame, EDGE_PT);
    if let Some(legend) = &legend {
        legend.write(out, chart, frame, title_band);
    }
    write_chart_user_shapes(out, chart, frame, 0.0);
    write_chart_area_end(out, false);
}

/// Set the category labels under a vertical plot.
fn write_names(
    out: &mut String,
    canvas: &Canvas,
    face: &Face,
    setting: &Setting,
    names: &[String],
    attrs: &str,
) {
    let foot: f64 = canvas.plot.bottom() + CLEARANCE_PT;
    let step: usize = match setting {
        Setting::Rows(_) | Setting::Whole(_) => 1,
        Setting::Turned(_) => (SHOWN_SLOT_EM * face.size / canvas.band()).ceil().max(1.0) as usize,
    };
    for (index, name) in names.iter().enumerate().step_by(step) {
        let x: f64 = canvas.category_x(index);
        match setting {
            Setting::Rows(rows) => {
                // The first label stands in the lower row.
                let row: usize = (rows - 1) * usize::from(index % 2 == 0);
                write_text(
                    out,
                    (
                        x + cut_shift(name, face),
                        foot + face.ascent + row as f64 * face.line,
                    ),
                    Anchor::Center,
                    face.width(name),
                    face.size,
                    attrs,
                    &escape_category_axis_label(name),
                );
            }
            Setting::Whole(pitch) => {
                let middle: f64 = name.lines().count().saturating_sub(1) as f64 / 2.0;
                for (number, line) in name.lines().enumerate() {
                    write_turned_text(
                        out,
                        (x + face.seat() + (number as f64 - middle) * pitch, foot),
                        -90.0,
                        Anchor::Right,
                        (face.width(line), face.size),
                        attrs,
                        &escape_category_axis_label(line),
                    );
                }
            }
            Setting::Turned(deg) => {
                let turn: f64 = deg.to_radians();
                write_turned_text(
                    out,
                    (
                        x + face.seat() * turn.sin(),
                        foot + face.ascent * turn.cos(),
                    ),
                    -deg,
                    Anchor::Right,
                    (face.width(name), face.size),
                    attrs,
                    &escape_category_axis_label(name),
                );
            }
        }
    }
}

/// The lines from each waterfall column to the next, at the running total.
fn write_connectors(out: &mut String, canvas: &Canvas, plan: &ChartExClassic) {
    let columns: Vec<(Plot, f64, f64)> = plan
        .running
        .iter()
        .enumerate()
        .filter_map(|(index, span)| {
            let (start, end): (f64, f64) = (*span)?;
            let (from, to): (f64, f64) = if index_is_total(plan, index) {
                (end, end)
            } else {
                (start, end)
            };
            let (_, rect) = canvas
                .bar_rects(ChartValueAxisRole::Primary, index)
                .into_iter()
                .next()?;
            Some((rect, from, to))
        })
        .collect();
    for pair in columns.windows(2) {
        let [(from, _, end), (to, start, _)] = pair else {
            continue;
        };
        let y =
            |value: f64| canvas.plot.y + (1.0 - canvas.primary.raw_fraction(value)) * canvas.plot.h;
        if to.x > from.right() {
            // A total that is not where the columns got to leaves a slope.
            write_rule(out, (from.right(), y(*end)), (to.x, y(*start)), CONNECTOR);
        }
    }
}

/// Whether a waterfall's column is a total, which starts at nothing after
/// columns that got somewhere.
fn index_is_total(plan: &ChartExClassic, index: usize) -> bool {
    plan.running
        .get(index)
        .copied()
        .flatten()
        .is_some_and(|(start, _)| start == 0.0)
        && plan.running[..index]
            .iter()
            .rev()
            .find_map(|span| *span)
            .is_some_and(|(_, end)| end != 0.0)
}

/// How Excel draws a waterfall's connector lines.
const CONNECTOR: &str = "0.75pt + rgb(217, 217, 217)";

/// The data labels: past the end of a column, inside a funnel's bar where the
/// text fits it both ways.
fn write_labels(out: &mut String, canvas: &Canvas, plan: &ChartExClassic) {
    let chart: &Chart = canvas.chart;
    // The series with its labels in a colour that stands out from the points
    // behind them, which few colours do for any number of points.
    let mut recolored: Vec<(usize, Color, crate::ir::ChartSeries)> = Vec::new();
    for index in 0..chart.categories.len() {
        for (s, rect) in canvas.bar_rects(ChartValueAxisRole::Primary, index) {
            let series: &crate::ir::ChartSeries = &chart.series[s];
            let Some(text) = data_label_text_sharing(chart, series, index, 0.0, None) else {
                continue;
            };
            let label = labels::PointLabel::new(chart, series, index, &text, canvas.frame);
            let middle: (f64, f64) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            let fits: bool = label.text_h <= rect.h && label.text_w <= rect.w;
            let place: (f64, f64) = if canvas.horizontal && fits {
                middle
            } else if canvas.horizontal {
                if !chart.axis_details.whole_names {
                    continue;
                }
                let half: f64 = label.text_w / 2.0;
                (rect.right() + CLEARANCE_PT + half, middle.1)
            } else {
                let falls: bool = match plan.running.get(index).copied().flatten() {
                    Some((start, end)) => end < start,
                    None => series
                        .value_at_point(index)
                        .is_some_and(|value| value < 0.0),
                };
                let half: f64 = if plan.labels_inside {
                    -label.text_h / 2.0
                } else {
                    label.text_h / 2.0
                };
                let y: f64 = if falls {
                    rect.bottom() + half
                } else {
                    rect.y - half
                };
                (middle.0, y)
            };
            let place: (f64, f64) = if chart.axis_details.whole_names && label.moved.is_none() {
                label.kept_inside(place, canvas.frame)
            } else {
                place
            };
            // A label with its middle on a mark must stand out from it; that of
            // a lower column lies on the chart's own ground.
            let on_mark: bool = if canvas.horizontal {
                fits
            } else {
                plan.labels_inside && (rect.y..=rect.bottom()).contains(&place.1)
            };
            let color: Option<Color> = on_mark
                .then(|| {
                    let behind: Color = series
                        .fill_for_point(index)
                        .or_else(|| chart.theme_accent_colors.first().copied())
                        .filter(|_| !plan.shaded)
                        .unwrap_or(Color::new(255, 255, 255));
                    labels::readable_color(chart, series, behind)
                })
                .flatten();
            // Its own colour may be meant for the bar it does not fit in.
            let color: Option<Color> =
                color.or((canvas.horizontal && !fits).then_some(OFF_MARK_TEXT));
            let Some(color) = color else {
                label.write(out, place, middle);
                continue;
            };
            let known = |own: &(usize, Color, _)| (own.0, own.1) == (s, color);
            let at: usize = recolored.iter().position(known).unwrap_or_else(|| {
                recolored.push((s, color, with_label_color(series, color)));
                recolored.len() - 1
            });
            let series: &crate::ir::ChartSeries = &recolored[at].2;
            if let Some(text) = data_label_text_sharing(chart, series, index, 0.0, None) {
                labels::PointLabel::new(chart, series, index, &text, canvas.frame)
                    .write(out, place, middle);
            }
        }
    }
}

/// `series` with all its labels in `color`.
fn with_label_color(series: &crate::ir::ChartSeries, color: Color) -> crate::ir::ChartSeries {
    let mut recolored = series.clone();
    recolored.data_labels.text_style.color = Some(color);
    for point in &mut recolored.data_labels.points {
        if let Some(look) = &mut point.look {
            look.text_style.color = Some(color);
        }
        for run in &mut point.runs {
            run.style.color = Some(color);
        }
    }
    recolored
}
