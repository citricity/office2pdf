use std::collections::HashMap;

use crate::ir::{BorderSide, Color, DataBarAxis, DataBarInfo, IconShading};
use crate::parser::xlsx::RuleFormulas;
use crate::parser::xlsx::cond_fmt_raw::{
    DxfStatement, IconThreshold, RawCondFmtHint, RawCondFmtHints, X14AxisPosition, X14Color,
    X14DataBar, X14IconSet, X14Rule,
};
use crate::parser::xlsx::xlsx_style::{
    blend_color, extract_border_side, pattern_ink_coverage, resolve_style_color,
};
use crate::parser::xlsx::{CellPos, CellRange, parse_cell_ref};
use crate::parser::xml_util;

/// A conditional formatting override for a specific cell.
#[derive(Default)]
pub(crate) struct CondFmtOverride {
    pub background: Option<Color>,
    pub font_color: Option<Color>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strikethrough: Option<bool>,
    pub data_bar: Option<DataBarInfo>,
    pub icon_text: Option<String>,
    pub icon_color: Option<Color>,
    pub icon_shading: Option<IconShading>,
    /// The number format a matching rule's dxf sets (`<dxf><numFmt>`), which
    /// Excel shows the value in instead of the cell's own (issue #2563).
    pub number_format: Option<String>,
    /// Only the bar or icon prints, not the value.
    pub hides_value: bool,
    /// The border sides a matching rule's dxf states.
    pub borders: StatedSides,
    /// The rule carries `stopIfTrue`: no rule below it formats the cell.
    stops: bool,
}

/// Border sides a differential format states: `Some(None)` is one it states
/// empty, which clears the cell's own.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct StatedSides {
    pub top: Option<Option<BorderSide>>,
    pub bottom: Option<Option<BorderSide>>,
    pub left: Option<Option<BorderSide>>,
    pub right: Option<Option<BorderSide>>,
}

impl CondFmtOverride {
    /// Whether applying it changes a cell at all.
    fn is_empty(&self) -> bool {
        !self.stops
            && self.background.is_none()
            && self.font_color.is_none()
            && self.bold.is_none()
            && self.italic.is_none()
            && self.underline.is_none()
            && self.strikethrough.is_none()
            && self.number_format.is_none()
            && self.borders == StatedSides::default()
    }
}

/// Parse an sqref string (e.g., "A1:C10" or "A1") into a list of CellRanges.
fn parse_sqref(sqref: &str) -> Vec<CellRange> {
    sqref
        .split_whitespace()
        .filter_map(|part| {
            if let Some((start_str, end_str)) = part.split_once(':') {
                let (sc, sr) = parse_cell_ref(start_str)?;
                let (ec, er) = parse_cell_ref(end_str)?;
                Some(CellRange {
                    start_col: sc,
                    start_row: sr,
                    end_col: ec,
                    end_row: er,
                })
            } else {
                let (c, r) = parse_cell_ref(part)?;
                Some(CellRange {
                    start_col: c,
                    start_row: r,
                    end_col: c,
                    end_row: r,
                })
            }
        })
        .collect()
}

use xml_util::parse_argb_color;

/// Try to get a numeric value from a cell.
fn cell_numeric_value(cell: &umya_spreadsheet::Cell) -> Option<f64> {
    let raw = cell.get_raw_value().to_string();
    if let Ok(v) = raw.parse::<f64>() {
        return Some(v);
    }
    cell.get_value().to_string().parse::<f64>().ok()
}

/// Extract formatting overrides from a conditional formatting rule's style.
fn extract_cond_fmt_style(
    rule: &umya_spreadsheet::ConditionalFormattingRule,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
    raw_hint: Option<&RawCondFmtHint>,
) -> CondFmtOverride {
    let mut result = CondFmtOverride {
        stops: *rule.get_stop_if_true(),
        ..CondFmtOverride::default()
    };

    if let Some(style) = rule.get_style() {
        // The pattern fill is read first and directly: `Style::get_background_color`
        // hands back the `fgColor` whatever the `patternType` is, which for a
        // hatch is the ink rather than what the cell prints — the Gantt
        // legend's `lightUp` bars came out solid dark purple instead of the
        // quarter-strength lilac beside them (issues #926, #852). It is no
        // fallback either: Windows Excel paints nothing for a solid fill
        // that states only its `fgColor`.
        let stated: DxfStatement = raw_hint.and_then(|hint| hint.dxf).unwrap_or_default();
        if !stated.no_fill {
            result.background = dxf_fill_color(style, theme);
        }
        if let Some(borders) = style.get_borders() {
            let side = |stated: bool, border: &umya_spreadsheet::Border| {
                stated.then(|| extract_border_side(border, theme))
            };
            result.borders = StatedSides {
                top: side(stated.top, borders.get_top()),
                bottom: side(stated.bottom, borders.get_bottom()),
                left: side(stated.left, borders.get_left()),
                right: side(stated.right, borders.get_right()),
            };
        }
        result.number_format = style
            .get_number_format()
            .map(|number_format| number_format.get_format_code().to_string());
        if let Some(font) = style.get_font() {
            // umya reads an absent trait as false, which must not unset the
            // cell's own; one stated to be off does.
            result.bold = stated.bold.or(font.get_bold().then_some(true));
            result.italic = stated.italic.or(font.get_italic().then_some(true));
            result.strikethrough =
                (stated.strikethrough).or(font.get_strikethrough().then_some(true));
            result.underline = stated.underline.or((*font.get_font_underline().get_val()
                != umya_spreadsheet::UnderlineValues::None)
                .then_some(true));
            let color_argb = font.get_color().get_argb();
            if !color_argb.is_empty() && color_argb != "FF000000" {
                result.font_color = parse_argb_color(color_argb);
            } else if color_argb.is_empty() {
                result.font_color = resolve_style_color(font.get_color(), theme);
            }
        }
    }

    result
}

/// Interpolate between two colors based on a ratio (0.0 = color_a, 1.0 = color_b).
fn interpolate_color(color_a: Color, color_b: Color, ratio: f64) -> Color {
    let ratio = ratio.clamp(0.0, 1.0);
    let r = (color_a.r as f64 + (color_b.r as f64 - color_a.r as f64) * ratio).round() as u8;
    let g = (color_a.g as f64 + (color_b.g as f64 - color_a.g as f64) * ratio).round() as u8;
    let b = (color_a.b as f64 + (color_b.b as f64 - color_a.b as f64) * ratio).round() as u8;
    Color::new(r, g, b)
}

/// Collect all numeric values in ranges from the sheet (for color scale min/max).
fn collect_numeric_values_in_ranges(
    sheet: &umya_spreadsheet::Worksheet,
    ranges: &[CellRange],
) -> Vec<f64> {
    let mut values = Vec::new();
    for range in ranges {
        for row in range.start_row..=range.end_row {
            for col in range.start_col..=range.end_col {
                if let Some(cell) = sheet.get_cell((col, row))
                    && let Some(val) = cell_numeric_value(cell)
                {
                    values.push(val);
                }
            }
        }
    }
    values
}

/// Compute the min, max, and range span of a set of values.
/// Returns `None` if the slice is empty.
fn compute_min_max(values: &[f64]) -> Option<(f64, f64, f64)> {
    if values.is_empty() {
        return None;
    }
    let min_val: f64 = values.iter().cloned().fold(f64::INFINITY, f64::min);
    let max_val: f64 = values.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let val_range: f64 = max_val - min_val;
    Some((min_val, max_val, val_range))
}

/// Apply a text rule (containsText, notContainsText, beginsWith, endsWith).
/// Excel writes its test as a formula, which is what it paints by; the `text`
/// attribute only fills in its dialog, and stands in where no formula is.
fn apply_text_rule(
    sheet: &umya_spreadsheet::Worksheet,
    rule: &umya_spreadsheet::ConditionalFormattingRule,
    ranges: &[CellRange],
    formulas: &RuleFormulas<'_>,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
    raw_hint: Option<&RawCondFmtHint>,
    overrides: &mut HashMap<CellPos, CondFmtOverride>,
) {
    let written: Option<String> = raw_hint.and_then(|hint| hint.formulas.first().cloned());
    let Some(formula) = written.or_else(|| text_rule_formula(rule, ranges)) else {
        return;
    };
    let fmt = extract_cond_fmt_style(rule, theme, raw_hint);
    apply_formula_rule(sheet, &formula, &fmt, ranges, formulas, overrides);
}

/// The formula Excel writes for a text rule on its `text`.
fn text_rule_formula(
    rule: &umya_spreadsheet::ConditionalFormattingRule,
    ranges: &[CellRange],
) -> Option<String> {
    use umya_spreadsheet::ConditionalFormatValues;
    let text: String = rule.get_text().replace('"', "\"\"");
    if text.is_empty() {
        return None;
    }
    let cell: String = a1_reference(formula_base(ranges)?);
    match rule.get_type() {
        ConditionalFormatValues::ContainsText => {
            Some(format!(r#"NOT(ISERROR(SEARCH("{text}",{cell})))"#))
        }
        ConditionalFormatValues::NotContainsText => {
            Some(format!(r#"ISERROR(SEARCH("{text}",{cell}))"#))
        }
        ConditionalFormatValues::BeginsWith => {
            Some(format!(r#"LEFT({cell},LEN("{text}"))="{text}""#))
        }
        ConditionalFormatValues::EndsWith => {
            Some(format!(r#"RIGHT({cell},LEN("{text}"))="{text}""#))
        }
        _ => None,
    }
}

/// The cell a rule's relative references are written for: the top-left
/// corner of all its ranges together, whatever order they are listed in.
fn formula_base(ranges: &[CellRange]) -> Option<(u32, u32)> {
    Some((
        ranges.iter().map(|range| range.start_col).min()?,
        ranges.iter().map(|range| range.start_row).min()?,
    ))
}

/// Apply a `cellIs` rule: each cell compared with the rule's operands, which
/// are formulas like any other (a number, a quoted text, a reference).
fn apply_cell_is_rule(
    sheet: &umya_spreadsheet::Worksheet,
    rule: &umya_spreadsheet::ConditionalFormattingRule,
    ranges: &[CellRange],
    formulas: &RuleFormulas<'_>,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
    raw_hint: Option<&RawCondFmtHint>,
    overrides: &mut HashMap<CellPos, CondFmtOverride>,
) {
    use umya_spreadsheet::EnumTrait;
    let Some(hint) = raw_hint else {
        return;
    };
    let fmt = extract_cond_fmt_style(rule, theme, raw_hint);
    let operator: &str = rule.get_operator().get_value_string();
    if let Some(formula) =
        formula_base(ranges).and_then(|base| cell_is_formula(operator, &hint.formulas, base))
    {
        apply_formula_rule(sheet, &formula, &fmt, ranges, formulas, overrides);
    }
}

/// Apply a ColorScale conditional formatting rule to cells in the given ranges.
fn apply_color_scale_rule(
    sheet: &umya_spreadsheet::Worksheet,
    rule: &umya_spreadsheet::ConditionalFormattingRule,
    ranges: &[CellRange],
    formulas: &RuleFormulas<'_>,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
    overrides: &mut HashMap<CellPos, CondFmtOverride>,
) {
    let Some(cs) = rule.get_color_scale() else {
        return;
    };

    let colors: Vec<Option<Color>> = cs
        .get_color_collection()
        .iter()
        .map(|color| resolve_style_color(color, theme))
        .collect();

    if colors.len() < 2 {
        return;
    }

    let Some(scale) = ValueScale::of(sheet, ranges, formulas) else {
        return;
    };
    // Each colour stop sits on the value its `<cfvo>` names. A stop with no
    // resolvable cfvo is spaced evenly between the endpoints, which is what
    // the whole ramp used to do.
    let cfvos = cs.get_cfvo_collection();
    let last_stop: f64 = (colors.len() - 1) as f64;
    let mut anchors: Vec<f64> = (0..colors.len())
        .map(|index| {
            cfvos
                .get(index)
                .and_then(|cfvo| scale.cfvo(cfvo))
                .unwrap_or(scale.min + scale.span() * (index as f64 / last_stop))
        })
        .collect();
    // Bounds given from high to low read as if given from low to high.
    anchors.sort_by(f64::total_cmp);

    let resolved_colors: Vec<Color> = colors
        .iter()
        .enumerate()
        .map(|(index, color)| {
            color.unwrap_or(if index == 0 {
                Color::white()
            } else if index + 1 == colors.len() {
                Color::black()
            } else {
                Color::new(255, 255, 0)
            })
        })
        .collect();

    for range in ranges {
        for row in range.start_row..=range.end_row {
            for col in range.start_col..=range.end_col {
                if let Some(cell) = sheet.get_cell((col, row))
                    && let Some(val) = cell_numeric_value(cell)
                {
                    let (segment, ratio) = color_scale_position(val, &anchors);
                    let color: Color = interpolate_color(
                        resolved_colors[segment],
                        resolved_colors[segment + 1],
                        ratio,
                    );

                    let entry = overrides.entry((col, row)).or_default();
                    entry.background = Some(color);
                }
            }
        }
    }
}

/// Apply a DataBar conditional formatting rule to cells in the given ranges.
#[allow(clippy::too_many_arguments)]
fn apply_data_bar_rule(
    sheet: &umya_spreadsheet::Worksheet,
    rule: &umya_spreadsheet::ConditionalFormattingRule,
    ranges: &[CellRange],
    formulas: &RuleFormulas<'_>,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
    overrides: &mut HashMap<CellPos, CondFmtOverride>,
    raw_hint: Option<&RawCondFmtHint>,
    sheet_right_to_left: bool,
) {
    let Some(db) = rule.get_data_bar() else {
        return;
    };

    let bar_color: Color = db
        .get_color_collection()
        .first()
        .and_then(|color| resolve_style_color(color, theme))
        .unwrap_or(Color::new(0x63, 0x8E, 0xC6)); // default blue

    let Some(scale) = ValueScale::of(sheet, ranges, formulas) else {
        return;
    };

    let extension: Option<&X14DataBar> = raw_hint.and_then(|hint| hint.x14_bar.as_ref());
    let color = |color: &Option<X14Color>| color.as_ref().and_then(|c| x14_color(c, theme));
    let track = DataBarTrack::of(&scale, db, raw_hint, sheet_right_to_left);
    let axis: Option<DataBarAxis> = extension
        .and_then(|bar| color(&bar.axis_color))
        .zip(track.axis_pct())
        .map(|(color, position_pct)| DataBarAxis {
            position_pct,
            color,
        });

    for range in ranges {
        for row in range.start_row..=range.end_row {
            for col in range.start_col..=range.end_col {
                if let Some(cell) = sheet.get_cell((col, row))
                    && let Some(val) = cell_numeric_value(cell)
                {
                    let (start_pct, fill_pct, leftwards) = track.bar(val);
                    let border = extension.and_then(|bar| {
                        (val < 0.0)
                            .then(|| color(&bar.negative_border))
                            .flatten()
                            .or_else(|| color(&bar.border))
                    });
                    let negative_fill = extension
                        .filter(|_| val < 0.0)
                        .and_then(|bar| color(&bar.negative_fill));
                    let entry = overrides.entry((col, row)).or_default();
                    entry.hides_value |= raw_hint.is_some_and(|hint| hint.hides_value);
                    entry.data_bar = Some(DataBarInfo {
                        color: negative_fill.unwrap_or(bar_color),
                        fill_pct,
                        start_pct,
                        leftwards,
                        solid: extension.is_some_and(|bar| bar.solid),
                        border,
                        axis,
                    });
                }
            }
        }
    }
}

/// How a data bar format turns values into bars, in percent of the cell.
///
/// The Excel 2007 rule alone draws every bar from the left edge, the least
/// value as long as `minLength` (10 by default) and the greatest `maxLength`
/// (90). With the Excel 2010 extension beside it, negative values grow
/// leftwards from an axis at zero, which stands where the bounds put it, or
/// in the middle with both sides on one scale.
struct DataBarTrack {
    low: f64,
    high: f64,
    min_length: f64,
    max_length: f64,
    /// `None` draws every bar from the edge.
    axis: Option<X14AxisPosition>,
    right_to_left: bool,
}

impl DataBarTrack {
    fn of(
        scale: &ValueScale<'_>,
        bar: &umya_spreadsheet::DataBar,
        raw_hint: Option<&RawCondFmtHint>,
        sheet_right_to_left: bool,
    ) -> Self {
        let extension: Option<&X14DataBar> = raw_hint.and_then(|hint| hint.x14_bar.as_ref());
        // Fixed bounds (num/percent) are independent of the values, exactly
        // like Excel; automatic ones always take in zero.
        let bound = |index: usize| {
            extension
                .and_then(|bar| bar.cfvos.get(index))
                .and_then(|(kind, operand)| match kind.as_str() {
                    "autoMin" => Some(scale.min.min(0.0)),
                    "autoMax" => Some(scale.max.max(0.0)),
                    kind => scale.threshold(kind, operand),
                })
                .or_else(|| scale.cfvo(bar.get_cfvo_collection().get(index)?))
        };
        let low: f64 = bound(0).unwrap_or(scale.min);
        let high: f64 = bound(1).unwrap_or(scale.max);
        let length = |extended: Option<u32>, plain: Option<u32>, default: u32| {
            f64::from(extended.or(plain).unwrap_or(default))
        };
        // The plain rule scales backwards between bounds given backwards: from
        // 5 to 0, the least value has the longest bar.
        let (low, high): (f64, f64) = if extension.is_some() {
            (low.min(high), low.max(high))
        } else {
            (low, high)
        };
        Self {
            low,
            high,
            min_length: length(
                extension.and_then(|bar| bar.min_length),
                raw_hint.and_then(|hint| hint.min_length),
                10,
            ),
            max_length: length(
                extension.and_then(|bar| bar.max_length),
                raw_hint.and_then(|hint| hint.max_length),
                90,
            ),
            axis: extension
                .map(|bar| bar.axis)
                .filter(|axis| *axis != X14AxisPosition::None),
            right_to_left: extension
                .and_then(|bar| bar.right_to_left)
                .unwrap_or(sheet_right_to_left),
        }
    }

    /// How far along the track a value lies, from 0 at the lower bound.
    fn fraction(&self, value: f64) -> f64 {
        if self.high == self.low {
            0.5
        } else {
            ((value - self.low) / (self.high - self.low)).clamp(0.0, 1.0)
        }
    }

    /// Where the axis line stands, where there is one to draw: between the
    /// two sides, so not at the edge of a range on one side of zero.
    fn axis_pct(&self) -> Option<f64> {
        let position: f64 = match self.axis? {
            X14AxisPosition::Middle => 50.0,
            _ if self.low < 0.0 && self.high > 0.0 => 100.0 * self.fraction(0.0),
            _ => return None,
        };
        Some(if self.right_to_left {
            100.0 - position
        } else {
            position
        })
    }

    /// The bar of `value`: its left end, its length, and whether it grows
    /// leftwards.
    fn bar(&self, value: f64) -> (f64, f64, bool) {
        let (start, length, leftwards): (f64, f64, bool) = match self.axis {
            Some(X14AxisPosition::Middle) => {
                let widest: f64 = self.low.abs().max(self.high.abs());
                let share: f64 = (value.abs() / widest.max(f64::EPSILON)).min(1.0);
                let length: f64 = 50.0 * share;
                (
                    if value < 0.0 { 50.0 - length } else { 50.0 },
                    length,
                    value < 0.0,
                )
            }
            Some(_) if self.low < 0.0 => {
                let zero: f64 = 100.0 * self.fraction(0.0);
                let end: f64 = 100.0 * self.fraction(value);
                (zero.min(end), (end - zero).abs(), end < zero)
            }
            _ => (
                0.0,
                self.min_length + (self.max_length - self.min_length) * self.fraction(value),
                false,
            ),
        };
        if self.right_to_left {
            (100.0 - start - length, length, !leftwards)
        } else {
            (start, length, leftwards)
        }
    }
}

/// Where a value sits on a ramp whose stops are pinned to `anchors`, which
/// ascend.
///
/// Returns the index of the segment the value falls in and how far along it
/// is, so the caller interpolates between that segment's two colours. A
/// value on several stops takes the last one's colour where that ends the
/// ramp, and the first one's otherwise, as Windows Excel paints a range of
/// equal values.
fn color_scale_position(value: f64, anchors: &[f64]) -> (usize, f64) {
    let last: usize = anchors.len().saturating_sub(2);
    if anchors.last().is_some_and(|end| value >= *end) {
        return (last, 1.0);
    }
    for index in 0..=last {
        let (low, high) = (anchors[index], anchors[index + 1]);
        if value <= low {
            return (index, 0.0);
        }
        if value <= high {
            return (index, (value - low) / (high - low));
        }
    }
    (0, 0.0)
}

/// The numbers a colour scale, data bar or icon set measures its thresholds
/// (`<cfvo>`) against.
struct ValueScale<'a> {
    values: Vec<f64>,
    min: f64,
    max: f64,
    sheet: &'a str,
    base: (u32, u32),
    formulas: &'a RuleFormulas<'a>,
}

impl<'a> ValueScale<'a> {
    /// `None` when the ranges hold no number.
    fn of(
        sheet: &'a umya_spreadsheet::Worksheet,
        ranges: &[CellRange],
        formulas: &'a RuleFormulas<'a>,
    ) -> Option<Self> {
        let values: Vec<f64> = collect_numeric_values_in_ranges(sheet, ranges);
        let (min, max, _) = compute_min_max(&values)?;
        Some(Self {
            values,
            min,
            max,
            sheet: sheet.get_name(),
            base: formula_base(ranges)?,
            formulas,
        })
    }

    fn span(&self) -> f64 {
        self.max - self.min
    }

    /// The value a threshold of `kind` names. A `percentile` is one *of the
    /// data*, which is only the same number as a linear position for evenly
    /// spread values (#653). Any operand may be a formula, `num` with a cell
    /// reference being the common one. `None` for a kind it does not know or
    /// a formula without a number.
    fn threshold(&self, kind: &str, operand: &str) -> Option<f64> {
        let number = || {
            operand.parse::<f64>().ok().or_else(|| {
                self.formulas
                    .number(self.sheet, operand, self.base, self.base)
            })
        };
        match kind {
            "min" => Some(self.min),
            "max" => Some(self.max),
            "num" | "formula" => number(),
            "percent" => Some(self.min + self.span() * (number()? / 100.0)),
            "percentile" => Some(percentile(&self.values, number()?)),
            _ => None,
        }
    }

    fn cfvo(&self, cfvo: &umya_spreadsheet::ConditionalFormatValueObject) -> Option<f64> {
        use umya_spreadsheet::EnumTrait;
        self.threshold(cfvo.get_type().get_value_string(), cfvo.get_val())
    }
}

/// Apply an IconSet conditional formatting rule to cells in the given ranges.
fn apply_icon_set_rule(
    sheet: &umya_spreadsheet::Worksheet,
    rule: &umya_spreadsheet::ConditionalFormattingRule,
    ranges: &[CellRange],
    formulas: &RuleFormulas<'_>,
    overrides: &mut HashMap<CellPos, CondFmtOverride>,
    raw_hint: Option<&RawCondFmtHint>,
) {
    let Some(scale) = ValueScale::of(sheet, ranges, formulas) else {
        return;
    };
    let (min_val, val_range) = (scale.min, scale.span());

    // Prefer the cfvos parsed from the raw worksheet XML: umya-spreadsheet
    // drops those written as start/end tag pairs, and its values do not
    // carry the cfvo type, so treating every value as a percentage misplaced
    // the bands (issue #406).
    let stated: Vec<IconBandStart> = raw_hint
        .map(|hint| band_starts(&hint.icon_cfvos, &scale))
        .filter(|starts| starts.len() >= 2)
        .unwrap_or_else(|| {
            // Legacy fallback: umya's cfvos (no type) treated as percent.
            rule.get_icon_set()
                .map(|is| is.get_cfvo_collection())
                .unwrap_or(&[])
                .iter()
                .filter_map(|cfvo| {
                    let pct: f64 = cfvo.get_val().parse().ok()?;
                    Some(IconBandStart::at(min_val + val_range * (pct / 100.0)))
                })
                .collect()
        });

    // Default to 3-icon equal-thirds if no thresholds available
    let starts: Vec<IconBandStart> = if stated.len() >= 2 {
        stated
    } else {
        [0.0, 1.0 / 3.0, 2.0 / 3.0]
            .map(|share| IconBandStart::at(min_val + val_range * share))
            .to_vec()
    };

    let set_type: &str = raw_hint
        .and_then(|hint| hint.icon_set_type.as_deref())
        .unwrap_or("");
    let mut icons: Vec<Option<IconBand>> = icon_set_glyphs(set_type, starts.len().max(3))
        .into_iter()
        .map(Some)
        .collect();
    if raw_hint.is_some_and(|hint| hint.icons_reversed) {
        icons.reverse();
    }
    let hides_value: bool = raw_hint.is_some_and(|hint| hint.hides_value);
    set_icons(sheet, ranges, &starts, &icons, hides_value, overrides);
}

/// Apply an icon set only the Excel 2010 extension holds: one of the sets it
/// added (stars, triangles, boxes) or a mix of icons, any of them none.
fn apply_x14_icon_set(
    sheet: &umya_spreadsheet::Worksheet,
    set: &X14IconSet,
    ranges: &[CellRange],
    formulas: &RuleFormulas<'_>,
    overrides: &mut HashMap<CellPos, CondFmtOverride>,
) {
    let Some(scale) = ValueScale::of(sheet, ranges, formulas) else {
        return;
    };
    let starts: Vec<IconBandStart> = band_starts(&set.thresholds, &scale);
    if starts.len() < 2 {
        return;
    }
    let mut icons: Vec<Option<IconBand>> = if set.custom.is_empty() {
        icon_set_glyphs(set.set_type.as_deref().unwrap_or(""), starts.len())
            .into_iter()
            .map(Some)
            .collect()
    } else {
        set.custom
            .iter()
            .map(|(of, icon)| {
                (of != "NoIcons")
                    .then(|| icon_set_glyphs(of, 0).into_iter().nth(*icon))
                    .flatten()
            })
            .collect()
    };
    if set.reversed {
        icons.reverse();
    }
    set_icons(sheet, ranges, &starts, &icons, set.hides_value, overrides);
}

/// Where a band of an icon set starts.
#[derive(Debug, Clone, Copy)]
struct IconBandStart {
    value: f64,
    /// The band leaves the value itself to the one below.
    exclusive: bool,
}

impl IconBandStart {
    fn at(value: f64) -> Self {
        Self {
            value,
            exclusive: false,
        }
    }
}

fn band_starts(thresholds: &[IconThreshold], scale: &ValueScale<'_>) -> Vec<IconBandStart> {
    thresholds
        .iter()
        .filter_map(|threshold| {
            Some(IconBandStart {
                value: scale.threshold(&threshold.kind, &threshold.operand)?,
                exclusive: threshold.exclusive,
            })
        })
        .collect()
}

/// Give each number of `ranges` the icon of its band, if that has one.
fn set_icons(
    sheet: &umya_spreadsheet::Worksheet,
    ranges: &[CellRange],
    starts: &[IconBandStart],
    icons: &[Option<IconBand>],
    hides_value: bool,
    overrides: &mut HashMap<CellPos, CondFmtOverride>,
) {
    for range in ranges {
        for row in range.start_row..=range.end_row {
            for col in range.start_col..=range.end_col {
                if let Some(value) = sheet.get_cell((col, row)).and_then(cell_numeric_value) {
                    let band: usize = evaluate_icon_index(value, starts, icons.len());
                    let icon: Option<IconBand> = icons.get(band).copied().flatten();
                    let entry = overrides.entry((col, row)).or_default();
                    entry.hides_value |= hides_value;
                    entry.icon_text = icon.map(|(glyph, _, _)| glyph.to_string());
                    entry.icon_color = icon.and_then(|(_, color, _)| color);
                    entry.icon_shading = icon.and_then(|(_, _, shading)| shading);
                }
            }
        }
    }
}

/// The paint of one icon colour: a flat fill in a darker outline, as Windows
/// Excel's sprites print them. Excel for Mac shades its `3Arrows` along the
/// diagonal instead; the Windows icons are the ones followed.
const fn icon_paint(fill: Color, outline: Color) -> IconShading {
    IconShading {
        fill_start: fill,
        fill_end: fill,
        outline,
    }
}

const ICON_RED: IconShading = icon_paint(
    Color {
        r: 214,
        g: 85,
        b: 50,
    },
    Color {
        r: 158,
        g: 56,
        b: 28,
    },
);
const ICON_YELLOW: IconShading = icon_paint(
    Color {
        r: 234,
        g: 194,
        b: 130,
    },
    Color {
        r: 164,
        g: 128,
        b: 43,
    },
);
const ICON_GREEN: IconShading = icon_paint(
    Color {
        r: 104,
        g: 164,
        b: 144,
    },
    Color {
        r: 50,
        g: 111,
        b: 91,
    },
);
const ICON_GRAY: IconShading = icon_paint(
    Color {
        r: 128,
        g: 128,
        b: 128,
    },
    Color {
        r: 100,
        g: 98,
        b: 98,
    },
);
const ICON_BLACK: IconShading = icon_paint(
    Color {
        r: 80,
        g: 80,
        b: 80,
    },
    Color {
        r: 59,
        g: 59,
        b: 59,
    },
);

/// `4RedToBlack`'s middle steps, and the lighter red it ends in.
const ICON_LIGHT_GRAY: IconShading =
    icon_paint(Color::new(177, 177, 177), Color::new(135, 135, 135));
const ICON_PINK: IconShading = icon_paint(Color::new(237, 178, 163), Color::new(177, 133, 121));
const ICON_LIGHT_RED: IconShading = icon_paint(Color::new(216, 99, 68), Color::new(177, 70, 41));

// The arrow and circle bands are recorded as these shared codepoints so the
// renderer can recognize them and draw Excel's own shapes — filled arrows
// (issue #377), filled discs (issue #536) — instead of a character. So are the
// other sets' icons, which it draws from Excel's sprites.
use crate::ir::{
    ICON_ARROW_DOWN as ARROW_DOWN, ICON_ARROW_DOWN_RIGHT as ARROW_DOWN_RIGHT,
    ICON_ARROW_RIGHT as ARROW_RIGHT, ICON_ARROW_UP as ARROW_UP,
    ICON_ARROW_UP_RIGHT as ARROW_UP_RIGHT, ICON_BARS, ICON_BOXES, ICON_CHECK, ICON_CHECK_DISC,
    ICON_CIRCLE as CIRCLE, ICON_CROSS, ICON_CROSS_DISC, ICON_DASH, ICON_DIAMOND, ICON_EXCLAMATION,
    ICON_EXCLAMATION_DISC, ICON_FLAG, ICON_FRAMED_LIGHT, ICON_QUARTERS, ICON_STAR, ICON_STAR_EMPTY,
    ICON_STAR_HALF, ICON_TRIANGLE_DOWN, ICON_TRIANGLE_UP, ICON_WARNING,
};

/// One band of an icon set: the glyph the parser records, the flat colour it
/// carries, and its fill and outline where the renderer draws a shape for it.
type IconBand = (&'static str, Option<Color>, Option<IconShading>);

/// A band the renderer draws as a filled and outlined shape.
fn shape_band(glyph: &'static str, paint: IconShading) -> IconBand {
    (glyph, Some(paint.fill_start), Some(paint))
}

/// A band whose icon has the same colours in every set.
fn fixed_band(glyph: &'static str) -> IconBand {
    (glyph, None, None)
}

/// A band of an unknown set type, which carries no colour of its own.
fn uncolored_band(glyph: &'static str) -> IconBand {
    (glyph, None, None)
}

/// Map an OOXML iconSet type to per-band [`IconBand`]s, low band first.
/// An absent attribute means the spec default 3TrafficLights1. Unknown set
/// types fall back to colored arrows of the requested band count.
fn icon_set_glyphs(set_type: &str, band_count: usize) -> Vec<IconBand> {
    let effective_type: &str = if set_type.is_empty() {
        "3TrafficLights1"
    } else {
        set_type
    };
    match effective_type {
        "3TrafficLights1" => vec![
            shape_band(CIRCLE, ICON_RED),
            shape_band(CIRCLE, ICON_YELLOW),
            shape_band(CIRCLE, ICON_GREEN),
        ],
        "3TrafficLights2" => vec![
            shape_band(ICON_FRAMED_LIGHT, ICON_RED),
            shape_band(ICON_FRAMED_LIGHT, ICON_YELLOW),
            shape_band(ICON_FRAMED_LIGHT, ICON_GREEN),
        ],
        "3Signs" => vec![
            shape_band(ICON_DIAMOND, ICON_RED),
            shape_band(ICON_WARNING, ICON_YELLOW),
            shape_band(CIRCLE, ICON_GREEN),
        ],
        "4RedToBlack" => vec![
            shape_band(CIRCLE, ICON_BLACK),
            shape_band(CIRCLE, ICON_LIGHT_GRAY),
            shape_band(CIRCLE, ICON_PINK),
            shape_band(CIRCLE, ICON_LIGHT_RED),
        ],
        "3Stars" => [ICON_STAR_EMPTY, ICON_STAR_HALF, ICON_STAR]
            .map(|star| shape_band(star, ICON_YELLOW))
            .to_vec(),
        "3Triangles" => vec![
            shape_band(ICON_TRIANGLE_DOWN, ICON_RED),
            shape_band(ICON_DASH, ICON_YELLOW),
            shape_band(ICON_TRIANGLE_UP, ICON_GREEN),
        ],
        // The lowest of four ratings already has a bar.
        "4Rating" => ICON_BARS[1..].iter().copied().map(fixed_band).collect(),
        "5Rating" => ICON_BARS.map(fixed_band).to_vec(),
        "5Quarters" => ICON_QUARTERS.map(fixed_band).to_vec(),
        "5Boxes" => ICON_BOXES.map(fixed_band).to_vec(),
        "4TrafficLights" => vec![
            shape_band(CIRCLE, ICON_BLACK),
            shape_band(CIRCLE, ICON_RED),
            shape_band(CIRCLE, ICON_YELLOW),
            shape_band(CIRCLE, ICON_GREEN),
        ],
        "3Symbols" => vec![
            shape_band(ICON_CROSS_DISC, ICON_RED),
            shape_band(ICON_EXCLAMATION_DISC, ICON_YELLOW),
            shape_band(ICON_CHECK_DISC, ICON_GREEN),
        ],
        "3Symbols2" => vec![
            shape_band(ICON_CROSS, ICON_LIGHT_RED),
            shape_band(ICON_EXCLAMATION, ICON_YELLOW),
            shape_band(ICON_CHECK, ICON_GREEN),
        ],
        "3Flags" => vec![
            shape_band(ICON_FLAG, ICON_RED),
            shape_band(ICON_FLAG, ICON_YELLOW),
            shape_band(ICON_FLAG, ICON_GREEN),
        ],
        "3Arrows" => vec![
            shape_band(ARROW_DOWN, ICON_RED),
            shape_band(ARROW_RIGHT, ICON_YELLOW),
            shape_band(ARROW_UP, ICON_GREEN),
        ],
        "3ArrowsGray" => vec![
            shape_band(ARROW_DOWN, ICON_GRAY),
            shape_band(ARROW_RIGHT, ICON_GRAY),
            shape_band(ARROW_UP, ICON_GRAY),
        ],
        "4Arrows" => vec![
            shape_band(ARROW_DOWN, ICON_RED),
            shape_band(ARROW_DOWN_RIGHT, ICON_YELLOW),
            shape_band(ARROW_UP_RIGHT, ICON_YELLOW),
            shape_band(ARROW_UP, ICON_GREEN),
        ],
        "4ArrowsGray" => vec![
            shape_band(ARROW_DOWN, ICON_GRAY),
            shape_band(ARROW_DOWN_RIGHT, ICON_GRAY),
            shape_band(ARROW_UP_RIGHT, ICON_GRAY),
            shape_band(ARROW_UP, ICON_GRAY),
        ],
        "5Arrows" => vec![
            shape_band(ARROW_DOWN, ICON_RED),
            shape_band(ARROW_DOWN_RIGHT, ICON_YELLOW),
            shape_band(ARROW_RIGHT, ICON_YELLOW),
            shape_band(ARROW_UP_RIGHT, ICON_YELLOW),
            shape_band(ARROW_UP, ICON_GREEN),
        ],
        "5ArrowsGray" => vec![
            shape_band(ARROW_DOWN, ICON_GRAY),
            shape_band(ARROW_DOWN_RIGHT, ICON_GRAY),
            shape_band(ARROW_RIGHT, ICON_GRAY),
            shape_band(ARROW_UP_RIGHT, ICON_GRAY),
            shape_band(ARROW_UP, ICON_GRAY),
        ],
        _ => {
            if band_count >= 5 {
                vec![
                    uncolored_band(ARROW_DOWN),
                    uncolored_band(ARROW_DOWN_RIGHT),
                    uncolored_band(ARROW_RIGHT),
                    uncolored_band(ARROW_UP_RIGHT),
                    uncolored_band(ARROW_UP),
                ]
            } else {
                vec![
                    uncolored_band(ARROW_DOWN),
                    uncolored_band(ARROW_RIGHT),
                    uncolored_band(ARROW_UP),
                ]
            }
        }
    }
}

/// The colour a differential format's `<fill>` paints.
///
/// A dxf inverts the cell convention: its *solid* fill states the colour in
/// `bgColor` and leaves `fgColor` as `auto`, which is why the cond-format path
/// reads the background where `extract_cell_background` reads the foreground.
/// A hatch keeps the cell meaning — `fgColor` is the ink over a `bgColor`
/// ground — so the two composite the same way (issue #926).
///
/// Both are commonly `<… theme="N" tint="T"/>` with no ARGB of their own, so
/// they resolve against the workbook scheme; reading the bare ARGB found
/// nothing at all and every conditional fill in the Gantt template of #841 was
/// dropped (issues #853, #852).
pub(crate) fn dxf_fill_color(
    style: &umya_spreadsheet::Style,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
) -> Option<Color> {
    let pattern = style.get_fill()?.get_pattern_fill()?;
    let pattern_type: &umya_spreadsheet::PatternValues = pattern.get_pattern_type();
    let background: Option<Color> = pattern
        .get_background_color()
        .and_then(|color| resolve_style_color(color, theme));
    // A dxf that states no `patternType` at all is a solid fill of its
    // `bgColor` — Excel writes a conditional format's plain fill that way, and
    // treating the absent attribute as "no fill" dropped every band and
    // highlight in the Gantt template of #841.
    let coverage: f64 = match pattern_type {
        umya_spreadsheet::PatternValues::None | umya_spreadsheet::PatternValues::Solid => 1.0,
        hatch => pattern_ink_coverage(hatch),
    };
    if coverage >= 1.0 {
        return background;
    }
    let foreground: Option<Color> = pattern
        .get_foreground_color()
        .and_then(|color| resolve_style_color(color, theme));
    match (foreground, background) {
        // `bgColor auto="1"` resolves to nothing and means the sheet's own
        // white, which is what a hatch over an unfilled cell sits on.
        (Some(ink), ground) => Some(blend_color(ground.unwrap_or(Color::white()), ink, coverage)),
        (None, ground) => ground,
    }
}

/// Apply one `cfRule type="expression"` across its ranges.
///
/// The rule's formula is evaluated once per cell, with relative references
/// rebased onto that cell from the top-left of the `sqref` — which is how
/// `H$4=period_selected` reads "the period number above me" in every column of
/// the range. A formula the evaluator does not model answers `None` and the
/// cell is left alone rather than painted on a guess (issue #852).
fn apply_expression_rule(
    sheet: &umya_spreadsheet::Worksheet,
    rule: &umya_spreadsheet::ConditionalFormattingRule,
    ranges: &[CellRange],
    formulas: &RuleFormulas<'_>,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
    raw_hint: Option<&RawCondFmtHint>,
    overrides: &mut HashMap<CellPos, CondFmtOverride>,
) {
    let Some(formula) = raw_hint.and_then(|hint| hint.formulas.first()) else {
        return;
    };
    let fmt = extract_cond_fmt_style(rule, theme, raw_hint);
    apply_formula_rule(sheet, formula, &fmt, ranges, formulas, overrides);
}

/// Paint `fmt` on every cell of `ranges` where `formula` is true, evaluated
/// per cell with its relative references rebased from [`formula_base`].
fn apply_formula_rule(
    sheet: &umya_spreadsheet::Worksheet,
    formula: &str,
    fmt: &CondFmtOverride,
    ranges: &[CellRange],
    formulas: &RuleFormulas<'_>,
    overrides: &mut HashMap<CellPos, CondFmtOverride>,
) {
    if fmt.is_empty() {
        return;
    }
    // A whole-column reference covers a million rows; nothing past the
    // sheet's used range prints.
    let (max_col, max_row) = sheet.get_highest_column_and_row();
    let Some(base) = formula_base(ranges) else {
        return;
    };
    for range in ranges {
        for row in range.start_row..=range.end_row.min(max_row) {
            for col in range.start_col..=range.end_col.min(max_col) {
                if formulas.exhausted() {
                    return;
                }
                if !formulas.is_true(sheet.get_name(), formula, base, (col, row)) {
                    continue;
                }
                merge_override(overrides.entry((col, row)).or_default(), fmt);
            }
        }
    }
}

/// Merge a matching rule's dxf into a cell's override. The rules come lowest
/// priority first, so one that stops the others drops what they gave.
fn merge_override(entry: &mut CondFmtOverride, fmt: &CondFmtOverride) {
    if fmt.stops {
        *entry = CondFmtOverride::default();
    }
    entry.background = fmt.background.or(entry.background);
    entry.font_color = fmt.font_color.or(entry.font_color);
    entry.bold = fmt.bold.or(entry.bold);
    entry.italic = fmt.italic.or(entry.italic);
    entry.underline = fmt.underline.or(entry.underline);
    entry.strikethrough = fmt.strikethrough.or(entry.strikethrough);
    for (side, stated) in [
        (&mut entry.borders.top, &fmt.borders.top),
        (&mut entry.borders.bottom, &fmt.borders.bottom),
        (&mut entry.borders.left, &fmt.borders.left),
        (&mut entry.borders.right, &fmt.borders.right),
    ] {
        if stated.is_some() {
            side.clone_from(stated);
        }
    }
    if fmt.number_format.is_some() {
        entry.number_format = fmt.number_format.clone();
    }
}

/// What a cell holds, as the range rules compare it.
#[derive(Clone, PartialEq)]
enum RangeValue {
    Blank,
    Number(f64),
    /// Lower-cased: Excel's duplicate test ignores case.
    Text(String),
    Error,
}

/// What a duplicate/unique rule counts a value as: numbers by their bits
/// (with -0 as 0, which `==` treats as equal), text as it is.
#[derive(PartialEq, Eq, Hash)]
enum RangeValueKey<'a> {
    Number(u64),
    Text(&'a str),
}

fn range_value_key(value: &RangeValue) -> Option<RangeValueKey<'_>> {
    match value {
        RangeValue::Number(number) => {
            let number = if *number == 0.0 { 0.0 } else { *number };
            Some(RangeValueKey::Number(number.to_bits()))
        }
        RangeValue::Text(text) => Some(RangeValueKey::Text(text)),
        RangeValue::Blank | RangeValue::Error => None,
    }
}

/// How often each number and text occurs in a range, counted once so that a
/// duplicate/unique rule needs one lookup per cell, not a rescan.
fn range_value_counts<'a>(
    values: impl Iterator<Item = &'a RangeValue>,
) -> HashMap<RangeValueKey<'a>, usize> {
    let mut counts = HashMap::new();
    for key in values.filter_map(range_value_key) {
        *counts.entry(key).or_insert(0) += 1;
    }
    counts
}

fn range_value_count(counts: &HashMap<RangeValueKey<'_>, usize>, value: &RangeValue) -> usize {
    range_value_key(value)
        .and_then(|key| counts.get(&key).copied())
        .unwrap_or(0)
}

fn range_value(cell: Option<&umya_spreadsheet::Cell>) -> RangeValue {
    let Some(cell) = cell else {
        return RangeValue::Blank;
    };
    if cell.get_data_type() == "e" {
        return RangeValue::Error;
    }
    if cell.get_data_type() != "s"
        && let Some(number) = cell_numeric_value(cell)
    {
        return RangeValue::Number(number);
    }
    let text = cell.get_value().to_string();
    if text.trim().is_empty() {
        RangeValue::Blank
    } else {
        RangeValue::Text(text.to_lowercase())
    }
}

/// Rules that judge each cell against the whole range: top/bottom N (or N
/// percent), above/below the average (optionally by N standard deviations),
/// duplicate and unique values, blanks and errors. Measured on a Windows
/// Excel export (2026-12-18): "top 10 %" of 21 values marks 2 (the count is
/// floored), "bottom 15 %" 3; the standard deviation is the population one;
/// a blank is an absent cell or white space only; duplicates compare numbers
/// and text separately.
fn apply_range_rule(
    sheet: &umya_spreadsheet::Worksheet,
    rule: &umya_spreadsheet::ConditionalFormattingRule,
    ranges: &[CellRange],
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
    raw_hint: Option<&RawCondFmtHint>,
    overrides: &mut HashMap<CellPos, CondFmtOverride>,
) {
    use umya_spreadsheet::ConditionalFormatValues;
    let fmt = extract_cond_fmt_style(rule, theme, raw_hint);
    if fmt.is_empty() {
        return;
    }
    // A whole-column reference covers a million rows; nothing past the
    // sheet's used range prints.
    let (max_col, max_row) = sheet.get_highest_column_and_row();
    let mut cells: Vec<(CellPos, RangeValue)> = Vec::new();
    for range in ranges {
        for row in range.start_row..=range.end_row.min(max_row.max(range.start_row)) {
            for col in range.start_col..=range.end_col.min(max_col.max(range.start_col)) {
                cells.push(((col, row), range_value(sheet.get_cell((col, row)))));
            }
        }
    }
    let numbers: Vec<f64> = cells
        .iter()
        .filter_map(|(_, value)| match value {
            RangeValue::Number(number) => Some(*number),
            _ => None,
        })
        .collect();

    let matches: Box<dyn Fn(&RangeValue) -> bool> = match rule.get_type() {
        ConditionalFormatValues::Top10 => {
            if numbers.is_empty() {
                return;
            }
            let rank = (*rule.get_rank()).max(1) as usize;
            let count = if *rule.get_percent() {
                (numbers.len() * rank.min(100) / 100).max(1)
            } else {
                rank
            }
            .min(numbers.len());
            let bottom = *rule.get_bottom();
            let mut sorted = numbers.clone();
            sorted.sort_by(f64::total_cmp);
            if !bottom {
                sorted.reverse();
            }
            let threshold = sorted[count - 1];
            Box::new(move |value| match value {
                RangeValue::Number(number) if bottom => *number <= threshold,
                RangeValue::Number(number) => *number >= threshold,
                _ => false,
            })
        }
        ConditionalFormatValues::AboveAverage => {
            if numbers.is_empty() {
                return;
            }
            let mean = numbers.iter().sum::<f64>() / numbers.len() as f64;
            let deviations = f64::from((*rule.get_std_dev()).max(0));
            let spread = if deviations > 0.0 {
                let variance =
                    numbers.iter().map(|n| (n - mean).powi(2)).sum::<f64>() / numbers.len() as f64;
                deviations * variance.sqrt()
            } else {
                0.0
            };
            // `aboveAverage` defaults to true; umya reports an absent
            // attribute as false, so the raw attribute decides.
            let above = raw_hint.and_then(|hint| hint.above_average).unwrap_or(true);
            let equal = *rule.get_equal_average();
            Box::new(move |value| match value {
                RangeValue::Number(number) if above => {
                    let threshold = mean + spread;
                    *number > threshold || (equal && *number == threshold)
                }
                RangeValue::Number(number) => {
                    let threshold = mean - spread;
                    *number < threshold || (equal && *number == threshold)
                }
                _ => false,
            })
        }
        ConditionalFormatValues::DuplicateValues | ConditionalFormatValues::UniqueValues => {
            let duplicates = *rule.get_type() == ConditionalFormatValues::DuplicateValues;
            let counts = range_value_counts(cells.iter().map(|(_, value)| value));
            Box::new(move |value| {
                if !matches!(value, RangeValue::Number(_) | RangeValue::Text(_)) {
                    return false;
                }
                (range_value_count(&counts, value) > 1) == duplicates
            })
        }
        ConditionalFormatValues::ContainsBlanks => Box::new(|value| *value == RangeValue::Blank),
        ConditionalFormatValues::NotContainsBlanks => Box::new(|value| *value != RangeValue::Blank),
        ConditionalFormatValues::ContainsErrors => Box::new(|value| *value == RangeValue::Error),
        ConditionalFormatValues::NotContainsErrors => Box::new(|value| *value != RangeValue::Error),
        _ => return,
    };
    for (position, value) in &cells {
        if matches(value) {
            merge_override(overrides.entry(*position).or_default(), &fmt);
        }
    }
}

/// A conditional format of the sheet with the ranges it applies to: one umya
/// read, or one only the worksheet's Excel 2010 extension holds.
enum SheetRule<'a> {
    Main(
        &'a umya_spreadsheet::ConditionalFormattingRule,
        Vec<CellRange>,
    ),
    X14(&'a X14Rule, Vec<CellRange>),
}

/// The colour an `x14:dxf` names, resolved against the workbook theme.
fn x14_color(
    color: &X14Color,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
) -> Option<Color> {
    let mut umya_color = umya_spreadsheet::Color::default();
    match color {
        X14Color::Argb(argb) => {
            umya_color.set_argb(argb.as_str());
        }
        X14Color::Theme(index, tint) => {
            umya_color.set_theme_index(*index);
            if *tint != 0.0 {
                umya_color.set_tint(*tint);
            }
        }
    }
    resolve_style_color(&umya_color, theme)
}

/// The relative A1 reference of a 1-based cell.
fn a1_reference((col, row): (u32, u32)) -> String {
    let mut letters: Vec<u8> = Vec::new();
    let mut n: u32 = col;
    while n > 0 {
        let rem = (n - 1) % 26;
        letters.push(b'A' + rem as u8);
        n = (n - 1) / 26;
    }
    letters.reverse();
    format!("{}{row}", String::from_utf8(letters).unwrap_or_default())
}

/// The formula a `cellIs` rule is true by: its operands compared with the
/// rule's base cell, which [`apply_formula_rule`] rebases onto each
/// cell.
fn cell_is_formula(operator: &str, operands: &[String], base: (u32, u32)) -> Option<String> {
    let first: &str = operands.first()?;
    let cell: String = a1_reference(base);
    let compare = |op: &str, operand: &str| format!("{cell}{op}({operand})");
    Some(match operator {
        "equal" => compare("=", first),
        "notEqual" => compare("<>", first),
        "greaterThan" => compare(">", first),
        "greaterThanOrEqual" => compare(">=", first),
        "lessThan" => compare("<", first),
        "lessThanOrEqual" => compare("<=", first),
        // Excel takes the two bounds in either order.
        "between" | "notBetween" => {
            let second: &str = operands.get(1)?;
            let inside = format!(
                "OR(AND({},{}),AND({},{}))",
                compare(">=", first),
                compare("<=", second),
                compare(">=", second),
                compare("<=", first)
            );
            if operator == "between" {
                inside
            } else {
                format!("NOT({inside})")
            }
        }
        _ => return None,
    })
}

/// The formula an extension rule is true by. Excel writes a text rule's
/// whole test as its first formula.
fn x14_rule_formula(rule: &X14Rule, base: (u32, u32)) -> Option<String> {
    if rule.kind != "cellIs" {
        return rule.formulas.first().cloned();
    }
    cell_is_formula(rule.operator.as_deref()?, &rule.formulas, base)
}

/// Apply one rule only the worksheet's Excel 2010 extension holds: a
/// formula-decided rule with its differential format inline, or an icon set. umya reads
/// none of the extension, so these rules printed nothing.
fn apply_x14_rule(
    sheet: &umya_spreadsheet::Worksheet,
    rule: &X14Rule,
    ranges: &[CellRange],
    formulas: &RuleFormulas<'_>,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
    overrides: &mut HashMap<CellPos, CondFmtOverride>,
) {
    if let Some(set) = &rule.icon_set {
        return apply_x14_icon_set(sheet, set, ranges, formulas, overrides);
    }
    let fmt = CondFmtOverride {
        background: rule.fill.as_ref().and_then(|color| x14_color(color, theme)),
        font_color: rule
            .font_color
            .as_ref()
            .and_then(|color| x14_color(color, theme)),
        bold: rule.bold,
        italic: rule.italic,
        underline: rule.underline,
        strikethrough: rule.strikethrough,
        stops: rule.stops,
        ..CondFmtOverride::default()
    };
    if let Some(formula) = formula_base(ranges).and_then(|base| x14_rule_formula(rule, base)) {
        apply_formula_rule(sheet, &formula, &fmt, ranges, formulas, overrides);
    }
}

/// Build a map of conditional formatting overrides for all cells in the sheet.
pub(crate) fn build_cond_fmt_overrides(
    sheet: &umya_spreadsheet::Worksheet,
    raw_hints: Option<&RawCondFmtHints>,
    formulas: &RuleFormulas<'_>,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
    sheet_right_to_left: bool,
) -> HashMap<(u32, u32), CondFmtOverride> {
    let mut overrides: HashMap<CellPos, CondFmtOverride> = HashMap::new();
    let mut ordered: Vec<(i32, SheetRule<'_>)> = Vec::new();

    for cf in sheet.get_conditional_formatting_collection() {
        let sqref = cf.get_sequence_of_references().get_sqref();
        let ranges: Vec<CellRange> = parse_sqref(&sqref);
        if ranges.is_empty() {
            continue;
        }

        for rule in cf.get_conditional_collection() {
            ordered.push((*rule.get_priority(), SheetRule::Main(rule, ranges.clone())));
        }
    }
    // A rule only the Excel 2010 extension holds shares the main rules'
    // priorities.
    for (priority, hint) in raw_hints.into_iter().flatten() {
        if let Some(rule) = hint.x14_rule.as_ref() {
            let ranges: Vec<CellRange> = parse_sqref(&rule.sqref);
            if !ranges.is_empty() {
                ordered.push((*priority, SheetRule::X14(rule, ranges)));
            }
        }
    }
    // Excel resolves overlapping rules highest priority first — the
    // smallest `priority` number, across the sheet — and a cell keeps the
    // first fill that matches, so the rules apply lowest priority first.
    // Applying them in document order let a low-priority band paint over
    // the bar above it (issue #852).
    ordered.sort_by_key(|(priority, _)| std::cmp::Reverse(*priority));

    for (_, sheet_rule) in ordered {
        let (rule, ranges) = match sheet_rule {
            SheetRule::Main(rule, ranges) => (rule, ranges),
            SheetRule::X14(rule, ranges) => {
                apply_x14_rule(sheet, rule, &ranges, formulas, theme, &mut overrides);
                continue;
            }
        };
        {
            use umya_spreadsheet::ConditionalFormatValues;
            let raw_hint = raw_hints.and_then(|hints| hints.get(rule.get_priority()));

            match rule.get_type() {
                ConditionalFormatValues::CellIs => {
                    apply_cell_is_rule(
                        sheet,
                        rule,
                        &ranges,
                        formulas,
                        theme,
                        raw_hint,
                        &mut overrides,
                    );
                }
                ConditionalFormatValues::ContainsText
                | ConditionalFormatValues::NotContainsText
                | ConditionalFormatValues::BeginsWith
                | ConditionalFormatValues::EndsWith => {
                    apply_text_rule(
                        sheet,
                        rule,
                        &ranges,
                        formulas,
                        theme,
                        raw_hint,
                        &mut overrides,
                    );
                }
                ConditionalFormatValues::ColorScale => {
                    apply_color_scale_rule(sheet, rule, &ranges, formulas, theme, &mut overrides);
                }
                ConditionalFormatValues::DataBar => {
                    apply_data_bar_rule(
                        sheet,
                        rule,
                        &ranges,
                        formulas,
                        theme,
                        &mut overrides,
                        raw_hint,
                        sheet_right_to_left,
                    );
                }
                ConditionalFormatValues::IconSet => {
                    apply_icon_set_rule(sheet, rule, &ranges, formulas, &mut overrides, raw_hint);
                }
                ConditionalFormatValues::Top10
                | ConditionalFormatValues::AboveAverage
                | ConditionalFormatValues::DuplicateValues
                | ConditionalFormatValues::UniqueValues
                | ConditionalFormatValues::ContainsBlanks
                | ConditionalFormatValues::NotContainsBlanks
                | ConditionalFormatValues::ContainsErrors
                | ConditionalFormatValues::NotContainsErrors => {
                    apply_range_rule(sheet, rule, &ranges, theme, raw_hint, &mut overrides);
                }
                ConditionalFormatValues::Expression => {
                    apply_expression_rule(
                        sheet,
                        rule,
                        &ranges,
                        formulas,
                        theme,
                        raw_hint,
                        &mut overrides,
                    );
                }
                _ => {}
            }
        }
    }

    overrides
}

/// The `pct`-th percentile (0-100) of `values` using linear interpolation
/// between closest ranks — Excel's `PERCENTILE.INC` convention.
fn percentile(values: &[f64], pct: f64) -> f64 {
    let mut sorted: Vec<f64> = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    if sorted.is_empty() {
        return 0.0;
    }
    if sorted.len() == 1 {
        return sorted[0];
    }
    let rank: f64 = (pct / 100.0) * (sorted.len() as f64 - 1.0);
    let lower: usize = rank.floor() as usize;
    let upper: usize = rank.ceil() as usize;
    let weight: f64 = rank - lower as f64;
    sorted[lower] * (1.0 - weight) + sorted[upper] * weight
}

/// Determine which icon index a value falls into based on thresholds.
fn evaluate_icon_index(val: f64, starts: &[IconBandStart], num_icons: usize) -> usize {
    if num_icons == 0 {
        return 0;
    }
    // Iterate thresholds from highest to lowest
    for i in (1..starts.len()).rev() {
        let start: IconBandStart = starts[i];
        if val > start.value || (val == start.value && !start.exclusive) {
            return (i).min(num_icons - 1);
        }
    }
    0
}

#[cfg(test)]
#[path = "cond_fmt_tests.rs"]
mod tests;
