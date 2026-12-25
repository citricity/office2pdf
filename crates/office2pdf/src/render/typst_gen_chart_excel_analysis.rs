//! What a worksheet chart draws from its series rather than through them:
//! trendlines (`<c:trendline>`) with their equations, and error bars
//! (`<c:errBars>`), as Excel on Windows prints them.

use super::*;
use crate::ir::{ChartErrorAmount, ChartErrorBars, ChartTrendKind, ChartTrendline};

/// Excel's automatic trendline and error bar stroke.
const AUTOMATIC_STROKE_PT: f64 = 0.75;
const AUTOMATIC_COLOR: Color = Color { r: 0, g: 0, b: 0 };
/// Half the length of an error bar's end cap.
const CAP_HALF_PT: f64 = 2.25;
/// How far short of a trendline's end its label ends.
const LABEL_LEAD_PT: f64 = 9.0;
/// The straight pieces a curved trendline is drawn with.
const CURVE_STEPS: usize = 96;
/// A raised exponent's size and rise, as shares of the text size.
const EXPONENT_SIZE: f64 = 0.667;
const EXPONENT_RISE: f64 = 0.3;

/// A trendline fitted to its series: `coefficients` are a polynomial's from
/// the constant up, or the two of `a + b·f(x)` on the transformed axes.
struct Fit {
    kind: ChartTrendKind,
    coefficients: Vec<f64>,
    r_squared: f64,
}

/// The points of series `s` by the values its axis counts, a stacked point's
/// being its stack's so far: a category chart's stand at 1, 2, 3, ...
fn drawn_points(chart: &Chart, s: usize) -> Vec<(f64, f64)> {
    let mut drawn: Vec<(f64, f64)> = points(chart, &chart.series[s]);
    let heights = (0..chart.series[s].values.len())
        .filter(|index| chart.series[s].value_at_point(*index).is_some())
        .map(|index| series_span(chart, s, index, 0.0).map_or(f64::NAN, |span| span.end));
    if !is_xy_chart(chart) {
        for (point, height) in drawn.iter_mut().zip(heights) {
            point.1 = height / whole_on_axis(chart);
        }
        drawn.retain(|point| point.1.is_finite());
    }
    drawn
}

/// The points of a series, by value: a category chart's stand at 1, 2, 3, ...
fn points(chart: &Chart, series: &crate::ir::ChartSeries) -> Vec<(f64, f64)> {
    let xy: bool = is_xy_chart(chart);
    (0..series.values.len())
        .filter_map(|index| {
            let x: f64 = if xy {
                xy_x_value(series, index)
            } else {
                index as f64 + 1.0
            };
            Some((x, series.value_at_point(index)?)).filter(|(x, _)| x.is_finite())
        })
        .collect()
}

/// The least-squares polynomial of `order` through `points`, through
/// `constant` at zero where one is stated.
fn polynomial(points: &[(f64, f64)], order: usize, constant: Option<f64>) -> Option<Vec<f64>> {
    let first: usize = usize::from(constant.is_some());
    let unknowns: usize = order + 1 - first;
    if points.len() < unknowns {
        return None;
    }
    // Fitted about the mean and in units of the spread, so that high powers
    // of large values (years, dates) keep their digits.
    let mean: f64 = if constant.is_some() {
        0.0
    } else {
        points.iter().map(|point| point.0).sum::<f64>() / points.len() as f64
    };
    let spread: f64 = points
        .iter()
        .map(|point| (point.0 - mean).abs())
        .fold(0.0, f64::max);
    if spread <= 0.0 {
        return None;
    }
    let mut rows: Vec<Vec<f64>> = vec![vec![0.0; unknowns + 1]; unknowns];
    for (x, y) in points {
        let t: f64 = (x - mean) / spread;
        let powers: Vec<f64> = (first..=order).map(|power| t.powi(power as i32)).collect();
        for (row, by) in rows.iter_mut().zip(&powers) {
            for (cell, power) in row.iter_mut().zip(&powers) {
                *cell += by * power;
            }
            row[unknowns] += by * (y - constant.unwrap_or(0.0));
        }
    }
    let scaled: Vec<f64> = solve(rows)?;
    // Back to powers of x: expand each ((x - mean) / spread)^n.
    let mut coefficients: Vec<f64> = vec![0.0; order + 1];
    coefficients[0] = constant.unwrap_or(0.0);
    let mut term: Vec<f64> = vec![1.0];
    for power in 0..=order {
        if power > 0 {
            let mut next: Vec<f64> = vec![0.0; term.len() + 1];
            for (at, factor) in term.iter().enumerate() {
                next[at] -= factor * mean / spread;
                next[at + 1] += factor / spread;
            }
            term = next;
        }
        if power >= first {
            for (coefficient, factor) in coefficients.iter_mut().zip(&term) {
                *coefficient += scaled[power - first] * factor;
            }
        }
    }
    Some(coefficients)
}

/// Gauss-Jordan elimination with row pivoting over an augmented matrix.
fn solve(mut rows: Vec<Vec<f64>>) -> Option<Vec<f64>> {
    let count: usize = rows.len();
    for column in 0..count {
        let pivot: usize = (column..count)
            .max_by(|a, b| rows[*a][column].abs().total_cmp(&rows[*b][column].abs()))?;
        rows.swap(column, pivot);
        let lead: f64 = rows[column][column];
        if lead.abs() < 1e-12 {
            return None;
        }
        for cell in &mut rows[column] {
            *cell /= lead;
        }
        let basis: Vec<f64> = rows[column].clone();
        for (at, row) in rows.iter_mut().enumerate() {
            if at != column {
                let factor: f64 = row[column];
                for (cell, by) in row.iter_mut().zip(&basis) {
                    *cell -= factor * by;
                }
            }
        }
    }
    Some(rows.into_iter().map(|row| row[count]).collect())
}

fn evaluate(coefficients: &[f64], x: f64) -> f64 {
    coefficients
        .iter()
        .rev()
        .fold(0.0, |sum, coefficient| sum * x + coefficient)
}

/// The R² Excel prints: how the values and the fitted ones correlate, on the
/// plain axes even where the fit was made on logarithms.
fn squared_correlation(pairs: &[(f64, f64)]) -> f64 {
    let count: f64 = pairs.len() as f64;
    let (a, b): (f64, f64) = (
        pairs.iter().map(|pair| pair.0).sum::<f64>() / count,
        pairs.iter().map(|pair| pair.1).sum::<f64>() / count,
    );
    let (mut both, mut left, mut right): (f64, f64, f64) = (0.0, 0.0, 0.0);
    for (x, y) in pairs {
        both += (x - a) * (y - b);
        left += (x - a).powi(2);
        right += (y - b).powi(2);
    }
    if left * right > 0.0 {
        both * both / (left * right)
    } else {
        1.0
    }
}

impl Fit {
    fn new(trend: &ChartTrendline, points: &[(f64, f64)]) -> Option<Self> {
        let kind: ChartTrendKind = trend.kind;
        let (log_x, log_y): (bool, bool) = match kind {
            ChartTrendKind::Exponential => (false, true),
            ChartTrendKind::Logarithmic => (true, false),
            ChartTrendKind::Power => (true, true),
            _ => (false, false),
        };
        let moved: Vec<(f64, f64)> = points
            .iter()
            .map(|(x, y)| {
                (
                    if log_x { x.ln() } else { *x },
                    if log_y { y.ln() } else { *y },
                )
            })
            .collect();
        if moved.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
            return None;
        }
        let order: usize = match kind {
            ChartTrendKind::Polynomial(order) => usize::from(order).clamp(2, 6),
            ChartTrendKind::MovingAverage(_) => return None,
            _ => 1,
        };
        let constant: Option<f64> = match kind {
            ChartTrendKind::Exponential => trend.intercept.filter(|at| *at > 0.0).map(f64::ln),
            ChartTrendKind::Logarithmic | ChartTrendKind::Power => None,
            _ => trend.intercept,
        };
        let coefficients: Vec<f64> = polynomial(&moved, order, constant)?;
        let mut fit = Self {
            kind,
            coefficients,
            r_squared: 0.0,
        };
        let fitted: Vec<(f64, f64)> = points.iter().map(|(x, y)| (*y, fit.at(*x))).collect();
        fit.r_squared = squared_correlation(&fitted);
        Some(fit)
    }

    fn at(&self, x: f64) -> f64 {
        match self.kind {
            ChartTrendKind::Exponential => evaluate(&self.coefficients, x).exp(),
            ChartTrendKind::Logarithmic => evaluate(&self.coefficients, x.ln()),
            ChartTrendKind::Power => evaluate(&self.coefficients, x.ln()).exp(),
            _ => evaluate(&self.coefficients, x),
        }
    }

    /// The equation's text, its raised parts marked.
    fn equation(&self, format: Option<&str>) -> Vec<(String, bool)> {
        let number = |value: f64| trend_number(value, format);
        let signed = |value: f64| {
            let sign: &str = if value < 0.0 { "-" } else { "+" };
            format!(" {sign} {}", number(value.abs()))
        };
        let (a, b): (f64, f64) = (self.coefficients[0], self.coefficients[1]);
        let plain = |text: String| (text, false);
        match self.kind {
            ChartTrendKind::Exponential => vec![
                plain(format!("y = {}e", number(a.exp()))),
                (format!("{}x", number(b)), true),
            ],
            ChartTrendKind::Power => vec![
                plain(format!("y = {}x", number(a.exp()))),
                (number(b), true),
            ],
            ChartTrendKind::Logarithmic => {
                vec![plain(format!("y = {}ln(x){}", number(b), signed(a)))]
            }
            _ => {
                let mut parts: Vec<(String, bool)> = Vec::new();
                let mut open: String = "y = ".to_string();
                let mut first: bool = true;
                for (power, factor) in self.coefficients.iter().enumerate().skip(1).rev() {
                    // `y = -x + 20`, and `y = 40` for a level line.
                    let size: String = number(factor.abs());
                    if format.is_none() && size == "0" {
                        continue;
                    }
                    open.push_str(match (first, *factor < 0.0) {
                        (true, true) => "-",
                        (true, false) => "",
                        (false, true) => " - ",
                        (false, false) => " + ",
                    });
                    first = false;
                    if format.is_some() || size != "1" {
                        open.push_str(&size);
                    }
                    open.push('x');
                    if power > 1 {
                        parts.push(plain(std::mem::take(&mut open)));
                        parts.push((power.to_string(), true));
                    }
                }
                if first {
                    open.push_str(&number(a));
                } else if a != 0.0 {
                    open.push_str(&signed(a));
                }
                parts.push(plain(open));
                parts
            }
        }
    }
}

/// A trendline label's General: four decimals, and five digits in all.
fn trend_number(value: f64, format: Option<&str>) -> String {
    if format.is_some() {
        return chart_value_label_formatted(value, format);
    }
    let size: f64 = value.abs();
    if size > 0.0 && size < 5e-5 {
        return chart_value_label_formatted(value, Some("0E+00"));
    }
    let whole: usize = if size >= 1.0 {
        size.log10().floor() as usize + 1
    } else {
        0
    };
    let text: String = format!("{value:.*}", 5_usize.saturating_sub(whole).min(4));
    match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_string(),
        false => text,
    }
}

/// The name Excel gives a trendline that states none.
pub(super) fn trend_name(trend: &ChartTrendline, series_name: &str) -> String {
    if let Some(name) = &trend.name {
        return name.clone();
    }
    let kind: String = match trend.kind {
        ChartTrendKind::Linear => "Linear".to_string(),
        ChartTrendKind::Exponential => "Expon.".to_string(),
        ChartTrendKind::Logarithmic => "Log.".to_string(),
        ChartTrendKind::Power => "Power".to_string(),
        ChartTrendKind::Polynomial(_) => "Poly.".to_string(),
        ChartTrendKind::MovingAverage(period) => format!("{period} per. Mov. Avg."),
    };
    format!("{kind} ({series_name})")
}

/// Points along a line, in values.
type Run = Vec<(f64, f64)>;

/// The line a trendline is drawn through, and what it was fitted by.
fn trend_run(trend: &ChartTrendline, points: &[(f64, f64)]) -> Option<(Run, Option<Fit>)> {
    if let ChartTrendKind::MovingAverage(period) = trend.kind {
        // The longest Excel offers.
        let period: usize = usize::from(period).clamp(2, 255);
        let run: Run = points
            .windows(period)
            .map(|window| {
                (
                    window[period - 1].0,
                    window.iter().map(|point| point.1).sum::<f64>() / period as f64,
                )
            })
            .collect();
        return (run.len() > 1).then_some((run, None));
    }
    let fit: Fit = Fit::new(trend, points)?;
    let low: f64 = points.iter().map(|point| point.0).fold(f64::MAX, f64::min) - trend.backward;
    let high: f64 = points.iter().map(|point| point.0).fold(f64::MIN, f64::max) + trend.forward;
    let steps: usize = if trend.kind == ChartTrendKind::Linear {
        1
    } else {
        CURVE_STEPS
    };
    let run: Run = (0..=steps)
        .map(|step| {
            let x: f64 = low + (high - low) * step as f64 / steps as f64;
            (x, fit.at(x))
        })
        .filter(|(x, y)| x.is_finite() && y.is_finite())
        .collect();
    (run.len() > 1).then_some((run, Some(fit)))
}

/// What the error bars of a series are measured by, whatever the point.
struct Spread {
    count: f64,
    mean: f64,
    /// The sample's standard deviation, of two values or more.
    deviation: Option<f64>,
}

impl Spread {
    fn of(values: &[f64]) -> Self {
        let count: f64 = values.len() as f64;
        let mean: f64 = values.iter().sum::<f64>() / count.max(1.0);
        let squares: f64 = values.iter().map(|other| (other - mean).powi(2)).sum();
        Self {
            count,
            mean,
            deviation: (count > 1.0).then(|| (squares / (count - 1.0)).sqrt()),
        }
    }
}

/// Where an error bar can hang: a point's own value, where it is drawn on the
/// axis, and what one of its units comes to there.
struct Anchorage {
    value: f64,
    at: f64,
    unit: f64,
}

/// The points of series `s` that have a value, as its error bars measure them.
fn anchorages(chart: &Chart, s: usize, along_x: bool) -> Vec<(usize, Anchorage)> {
    let series: &crate::ir::ChartSeries = &chart.series[s];
    let xy: bool = is_xy_chart(chart);
    (0..series.values.len())
        .filter_map(|index| {
            let value: f64 = series.value_at_point(index)?;
            let plain = |value: f64| Anchorage {
                value,
                at: value,
                unit: 1.0,
            };
            let anchorage: Anchorage = match (along_x, xy) {
                (true, true) => plain(xy_x_value(series, index)),
                (true, false) => plain(index as f64 + 1.0),
                (false, true) => plain(value),
                (false, false) => {
                    let span: Span = series_span(chart, s, index, 0.0)?;
                    Anchorage {
                        value,
                        at: span.end,
                        unit: span.unit,
                    }
                }
            };
            anchorage.at.is_finite().then_some((index, anchorage))
        })
        .collect()
}

/// How far an error bar reaches below and above point `number` of those that
/// have a value, and the height it hangs from, all on the axis. The spread is
/// that of the heights: stacked lines adding up to the same have none.
fn error_reach(
    bars: &ChartErrorBars,
    spread: &Spread,
    number: usize,
    point: &Anchorage,
) -> Option<(f64, f64, f64)> {
    let own = |amounts: &[f64]| -> f64 {
        // One literal amount stands for every point.
        let only: usize = if amounts.len() == 1 { 0 } else { number };
        (amounts.get(only).copied())
            .filter(|amount| amount.is_finite())
            .unwrap_or(0.0)
            * point.unit
    };
    let (centre, minus, plus): (f64, f64, f64) = match &bars.amount {
        ChartErrorAmount::Fixed(amount) => {
            let amount: f64 = amount * point.unit;
            (point.at, amount, amount)
        }
        ChartErrorAmount::Percentage(percent) => {
            let amount: f64 = point.value.abs() * percent / 100.0 * point.unit;
            (point.at, amount, amount)
        }
        ChartErrorAmount::StandardDeviation(times) => {
            let amount: f64 = spread.deviation? * times;
            (spread.mean, amount, amount)
        }
        ChartErrorAmount::StandardError => {
            let amount: f64 = spread.deviation? / spread.count.sqrt();
            (point.at, amount, amount)
        }
        ChartErrorAmount::Custom { plus, minus } => (point.at, own(minus), own(plus)),
    };
    [minus, plus, centre]
        .iter()
        .all(|amount| amount.is_finite())
        .then_some((
            if bars.minus { minus } else { 0.0 },
            if bars.plus { plus } else { 0.0 },
            centre,
        ))
}

fn spread_of(points: &[(usize, Anchorage)]) -> Spread {
    let heights: Vec<f64> = points.iter().map(|(_, point)| point.at).collect();
    Spread::of(&heights)
}

/// What the error bars of series `s` along one axis reach on it.
fn error_ends(chart: &Chart, s: usize, along_x: bool) -> Vec<f64> {
    let points: Vec<(usize, Anchorage)> = anchorages(chart, s, along_x);
    let spread: Spread = spread_of(&points);
    chart.series[s]
        .error_bars
        .iter()
        .filter(|bars| bars.along_x == along_x)
        .flat_map(|bars| {
            points.iter().enumerate().filter_map(|(at, (_, point))| {
                error_reach(bars, &spread, at, point)
                    .map(|(minus, plus, centre)| [centre - minus, centre + plus])
            })
        })
        .flatten()
        .collect()
}

/// The chart an automatic axis scale is read from: `posed`, the chart itself
/// or its X axis' stand-in, plus what `chart`'s trendlines and error bars
/// reach along that axis.
pub(super) fn scaled_chart(chart: &Chart, posed: Chart, along_x: bool) -> Chart {
    let mut scaled: Chart = posed;
    if matches!(chart.chart_type, ChartType::Bar) && along_x {
        return scaled;
    }
    for (s, series) in chart.series.iter().enumerate() {
        let mut reached: Vec<f64> = error_ends(chart, s, along_x);
        let points: Vec<(f64, f64)> = drawn_points(chart, s);
        let up: f64 = whole_on_axis(chart);
        for trend in &series.trendlines {
            if let Some((run, _)) = trend_run(trend, &points) {
                reached.extend(run.iter().map(|(x, y)| if along_x { *x } else { *y * up }));
            }
        }
        reached.retain(|value| value.is_finite());
        let low: f64 = reached.iter().copied().fold(f64::MAX, f64::min);
        let high: f64 = reached.iter().copied().fold(f64::MIN, f64::max);
        if !reached.is_empty() && low.is_finite() && high.is_finite() {
            let mut reach: crate::ir::ChartSeries = series.clone();
            reach.values = vec![low, high];
            reach.plot_type = Some(ChartType::Line);
            // Not one more series of the stack.
            reach.drawn = Some(crate::ir::ChartDrawnValues {
                bases: Vec::new(),
                values: reach.values.clone(),
                units: Vec::new(),
                shares: false,
            });
            if along_x {
                reach.value_axis = ChartValueAxisRole::Primary;
            }
            scaled.series.push(reach);
        }
    }
    scaled
}

/// The stroke of a trendline or an error bar.
fn stroke_of(
    line: crate::ir::ChartLine,
    dash: Option<BorderLineStyle>,
    cap: Option<crate::ir::LineCap>,
) -> Option<String> {
    let (width, color): (f64, String) = match line {
        ChartLine::Suppressed => return None,
        ChartLine::Automatic => (AUTOMATIC_STROKE_PT, rgb(&AUTOMATIC_COLOR)),
        ChartLine::Explicit {
            width_pt,
            color,
            alpha,
        } => (
            width_pt.unwrap_or(AUTOMATIC_STROKE_PT),
            rgb_with_alpha(
                &color.unwrap_or(AUTOMATIC_COLOR),
                (alpha.unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8,
            ),
        ),
    };
    Some(dashed_stroke(&color, width, dash, cap))
}

/// The stroke of a trendline's line and legend key.
pub(super) fn trend_stroke(trend: &ChartTrendline) -> Option<String> {
    stroke_of(trend.line, trend.dash, trend.cap)
}

impl Canvas<'_> {
    /// Where the value `(x, y)` of `series` is plotted, whatever its axes.
    fn place(&self, series: &crate::ir::ChartSeries, (x, y): (f64, f64)) -> (f64, f64) {
        let up: f64 = (self.scale_of(series)).raw_fraction(y * whole_on_axis(self.chart));
        if self.horizontal {
            return (self.plot.x + up * self.plot.w, self.category_y_at(x - 1.0));
        }
        (
            match self.x_scale {
                Some(scale) => self.plot.x + scale.raw_fraction(x) * self.plot.w,
                None => self.category_x_at(x - 1.0),
            },
            self.plot.y + (1.0 - up) * self.plot.h,
        )
    }

    pub(super) fn write_error_bars(&self, out: &mut String) {
        for (s, series) in self.chart.series.iter().enumerate() {
            for bars in &series.error_bars {
                let Some(stroke) = stroke_of(bars.line, None, None) else {
                    continue;
                };
                // Along a category axis there is nothing to measure.
                if bars.along_x && self.x_scale.is_none() {
                    continue;
                }
                let points: Vec<(usize, Anchorage)> = anchorages(self.chart, s, bars.along_x);
                let spread: Spread = spread_of(&points);
                for (at, (index, point)) in points.iter().enumerate() {
                    let Some((minus, plus, centre)) = error_reach(bars, &spread, at, point) else {
                        continue;
                    };
                    let Some((x, y)) = self.mark_of(s, *index) else {
                        continue;
                    };
                    let scale: ValueScale = match (bars.along_x, self.x_scale) {
                        (true, Some(scale)) => scale,
                        _ => self.scale_of(series),
                    };
                    let along = |value: f64| scale.fraction(value);
                    let across: bool = bars.along_x || self.horizontal;
                    let end = |value: f64| {
                        if across {
                            (self.plot.x + along(value) * self.plot.w, y)
                        } else {
                            (x, self.plot.y + (1.0 - along(value)) * self.plot.h)
                        }
                    };
                    if minus == 0.0 && plus == 0.0 {
                        continue;
                    }
                    let (low, high): (f64, f64) = (centre - minus, centre + plus);
                    write_rule(out, end(low), end(high), &stroke);
                    if bars.no_end_cap {
                        continue;
                    }
                    for (reach, tip) in [(minus, low), (plus, high)] {
                        let inside: bool = (scale.min..=scale.max).contains(&tip);
                        if reach == 0.0 || !inside {
                            continue;
                        }
                        let (tip_x, tip_y): (f64, f64) = end(tip);
                        let (dx, dy): (f64, f64) = if across {
                            (0.0, CAP_HALF_PT)
                        } else {
                            (CAP_HALF_PT, 0.0)
                        };
                        write_rule(
                            out,
                            (tip_x - dx, tip_y - dy),
                            (tip_x + dx, tip_y + dy),
                            &stroke,
                        );
                    }
                }
            }
        }
    }

    /// The middle of the point's own mark: a bar's across its thickness.
    fn mark_of(&self, s: usize, index: usize) -> Option<(f64, f64)> {
        let series: &crate::ir::ChartSeries = &self.chart.series[s];
        if !matches!(
            self.chart.plot_type_of(series),
            ChartType::Bar | ChartType::Column
        ) {
            return self.point(s, index);
        }
        self.bar_rects(series.value_axis, index)
            .into_iter()
            .find(|(at, _)| *at == s)
            .map(|(_, rect)| (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0))
    }

    pub(super) fn write_trendlines(&self, out: &mut String) {
        for (s, series) in self.chart.series.iter().enumerate() {
            let points: Vec<(f64, f64)> = drawn_points(self.chart, s);
            for trend in &series.trendlines {
                let Some((run, fit)) = trend_run(trend, &points) else {
                    continue;
                };
                let run: Vec<(f64, f64)> = (run.iter().map(|value| self.place(series, *value)))
                    .filter(|(x, y)| x.is_finite() && y.is_finite())
                    .collect();
                if let Some(stroke) = trend_stroke(trend) {
                    write_plotted(
                        out,
                        self.clip_for(&run),
                        &format!(
                            "#place(top + left, curve(stroke: {stroke}, {}))",
                            polyline_curve_segments(&run)
                        ),
                    );
                }
                if let (Some(fit), Some(end)) = (fit, run.last()) {
                    self.write_trend_label(out, trend, &fit, *end);
                }
            }
        }
    }

    fn write_trend_label(
        &self,
        out: &mut String,
        trend: &ChartTrendline,
        fit: &Fit,
        end: (f64, f64),
    ) {
        let format: Option<&str> = trend.label.number_format.as_deref();
        let mut lines: Vec<Vec<(String, bool)>> = Vec::new();
        if trend.show_equation {
            lines.push(fit.equation(format));
        }
        if trend.show_r_squared {
            lines.push(vec![(
                format!("R² = {}", trend_number(fit.r_squared, format)),
                false,
            )]);
        }
        if lines.is_empty() {
            return;
        }
        let face = Face::new(
            part_face(self.chart, &trend.label.typeface),
            self.chart
                .text_style
                .resolved_bold(trend.label.text_style)
                .unwrap_or(false),
            chart_axis_text_pt(self.chart, trend.label.text_style),
        );
        let raised = Face::new(Some(face.family), false, face.size * EXPONENT_SIZE);
        let width = |line: &[(String, bool)]| -> f64 {
            line.iter()
                .map(|(text, up)| {
                    if *up {
                        raised.width(text)
                    } else {
                        face.width(text)
                    }
                })
                .sum()
        };
        let widest: f64 = lines.iter().map(|line| width(line)).fold(0.0, f64::max);
        let (dx, dy): (f64, f64) = trend.label.offset.unwrap_or_default();
        let middle: (f64, f64) = (
            end.0 - LABEL_LEAD_PT - widest / 2.0 + dx * self.frame.0,
            end.1 + dy * self.frame.1,
        );
        let attrs: String = with_part_face(
            chart_axis_text_attrs(self.chart, trend.label.text_style),
            self.chart,
            &trend.label.typeface,
        );
        let top: f64 = middle.1 - (lines.len() - 1) as f64 * face.line / 2.0;
        for (number, line) in lines.iter().enumerate() {
            let mut x: f64 = middle.0 - width(line) / 2.0;
            let baseline: f64 = top + number as f64 * face.line + face.seat();
            for (text, up) in line {
                let part: &Face = if *up { &raised } else { &face };
                let rise: f64 = if *up { EXPONENT_RISE * face.size } else { 0.0 };
                // A space at a part's start would be dropped with the box it
                // opens.
                let word: &str = text.trim_start();
                let lead: f64 = part.width(text) - part.width(word);
                write_text(
                    out,
                    (x + lead, baseline - rise),
                    Anchor::Left,
                    part.width(word),
                    part.size,
                    &attrs,
                    &escape_typst(word),
                );
                x += part.width(text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POINTS: [(f64, f64); 6] = [
        (1.0, 3.2),
        (2.0, 5.1),
        (4.0, 7.7),
        (5.0, 12.3),
        (7.0, 15.9),
        (9.0, 28.4),
    ];

    fn label(kind: ChartTrendKind, intercept: Option<f64>) -> String {
        let trend = ChartTrendline {
            kind,
            intercept,
            ..ChartTrendline::default()
        };
        let fit = Fit::new(&trend, &POINTS).expect("a fit");
        let text: String = fit
            .equation(None)
            .into_iter()
            .map(|(text, up)| if up { format!("^{text}") } else { text })
            .collect();
        format!("{text}; {}", trend_number(fit.r_squared, None))
    }

    /// The labels Excel for Microsoft 365 printed for the same six points.
    #[test]
    fn trendlines_fit_as_excels_do() {
        assert_eq!(
            label(ChartTrendKind::Linear, None),
            "y = 2.9515x - 1.6735; 0.9232"
        );
        assert_eq!(
            label(ChartTrendKind::Exponential, None),
            "y = 2.789e^0.2608x; 0.9861"
        );
        assert_eq!(
            label(ChartTrendKind::Logarithmic, None),
            "y = 9.6289ln(x) - 0.4689; 0.7334"
        );
        assert_eq!(
            label(ChartTrendKind::Power, None),
            "y = 2.773x^0.9367; 0.9153"
        );
        assert_eq!(
            label(ChartTrendKind::Polynomial(3), None),
            "y = 0.0616x^3 - 0.6136x^2 + 3.6787x - 0.1094; 0.9893"
        );
        assert!(label(ChartTrendKind::Linear, Some(0.0)).starts_with("y = 2.6852x;"));
    }
}
