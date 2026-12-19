//! A `<c:dateAx>` laid out on its time scale, as Excel draws it.
//!
//! Excel gives a date axis one category slot per base time unit from its first
//! date to its last, whether or not a point falls in it: five monthly points
//! spread over 21 months take 22 slots, and the axis labels the first day of
//! each month, not the five dates (Windows Excel for Microsoft 365). A point
//! sits in the slot of its own date. With a base unit of days the slots are
//! the days themselves. A `<c:catAx>`, or a date axis whose categories are not
//! date serials, keeps one slot per point.

use crate::ir::{ChartDateAxis, ChartSeries, ChartTimeUnit};

/// The most slots an axis is spread over; past it the points keep one slot
/// each rather than lay out thousands of empty days.
const MAX_SLOTS: usize = 4000;

/// What a `<c:dateAx>` element states about its time scale.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(super) struct DateAxisSpec {
    pub(super) base: Option<ChartTimeUnit>,
    pub(super) major_unit: Option<f64>,
    pub(super) major_time_unit: Option<ChartTimeUnit>,
    pub(super) min: Option<f64>,
    pub(super) max: Option<f64>,
}

pub(super) fn time_unit(value: &str) -> Option<ChartTimeUnit> {
    match value {
        "days" => Some(ChartTimeUnit::Days),
        "months" => Some(ChartTimeUnit::Months),
        "years" => Some(ChartTimeUnit::Years),
        _ => None,
    }
}

/// Spread `categories` (date serials) and the series' points over the axis'
/// time slots. `None`, leaving everything as it was, when a category is not a
/// number or the span would take more than [`MAX_SLOTS`] slots.
pub(super) fn spread_over_time(
    spec: DateAxisSpec,
    categories: &mut Vec<String>,
    series: &mut [ChartSeries],
) -> Option<ChartDateAxis> {
    // A point whose date cell is blank has no place on the time scale, and
    // Excel leaves it out; any other text means these are not dates.
    let dates: Vec<Option<i64>> = categories
        .iter()
        .map(|category| {
            let category: &str = category.trim();
            if category.is_empty() {
                return Some(None);
            }
            category
                .parse::<f64>()
                .ok()
                .filter(|serial| serial.is_finite() && *serial >= 1.0)
                .map(|serial| Some(serial.floor() as i64))
        })
        .collect::<Option<_>>()?;
    let first: i64 = dates.iter().flatten().copied().min()?;
    let last: i64 = dates.iter().flatten().copied().max()?;
    let base: ChartTimeUnit = spec
        .base
        .unwrap_or_else(|| automatic_base(&dates.iter().flatten().copied().collect::<Vec<i64>>()));
    let start: i64 = spec
        .min
        .filter(|min| min.is_finite())
        .map_or(first, |min| min.floor() as i64);
    let end: i64 = spec
        .max
        .filter(|max| max.is_finite())
        .map_or(last, |max| max.floor() as i64);
    if end < start {
        return None;
    }
    let first_slot: i64 = slot_index(start, base);
    let last_slot: i64 = slot_index(end, base);
    let count: usize = usize::try_from(last_slot - first_slot + 1).ok()?;
    if count > MAX_SLOTS {
        return None;
    }
    let slots: Vec<f64> = (first_slot..=last_slot)
        .map(|slot| slot_start(slot, base) as f64)
        .collect();

    for entry in series.iter_mut() {
        let mut values: Vec<f64> = vec![f64::NAN; count];
        let mut fills = vec![
            None;
            if entry.point_fills.is_empty() {
                0
            } else {
                count
            }
        ];
        let mut modes = vec![
            crate::ir::ChartFillMode::default();
            if entry.point_fill_modes.is_empty() {
                0
            } else {
                count
            }
        ];
        for (point, date) in dates.iter().enumerate() {
            let (Some(date), Some(value)) = (date, entry.values.get(point).copied()) else {
                continue;
            };
            let Ok(slot) = usize::try_from(slot_index(*date, base) - first_slot) else {
                continue;
            };
            if slot >= count || values[slot].is_finite() {
                continue;
            }
            values[slot] = value;
            if let (Some(target), Some(fill)) = (fills.get_mut(slot), entry.point_fills.get(point))
            {
                *target = *fill;
            }
            if let (Some(target), Some(mode)) =
                (modes.get_mut(slot), entry.point_fill_modes.get(point))
            {
                *target = *mode;
            }
        }
        entry.values = values;
        entry.point_fills = fills;
        entry.point_fill_modes = modes;
    }
    *categories = slots.iter().map(|serial| serial.to_string()).collect();

    Some(ChartDateAxis {
        base,
        major: spec.major_unit.map(|unit| {
            (
                (unit.round() as u32).max(1),
                spec.major_time_unit.unwrap_or(base),
            )
        }),
        slots,
    })
}

/// Excel's base unit for dates that state none: years when every date falls
/// on the same day of the same month, months when on the same day of the
/// month, else days.
fn automatic_base(dates: &[i64]) -> ChartTimeUnit {
    let civil: Vec<(i64, u32, u32)> = dates.iter().map(|date| civil_from_serial(*date)).collect();
    let same_day = civil.windows(2).all(|pair| pair[0].2 == pair[1].2);
    let same_month = civil.windows(2).all(|pair| pair[0].1 == pair[1].1);
    match (same_day, same_month) {
        (true, true) if civil.len() > 1 => ChartTimeUnit::Years,
        (true, _) if civil.len() > 1 => ChartTimeUnit::Months,
        _ => ChartTimeUnit::Days,
    }
}

/// A running index of the slot `serial` falls in: the day itself, or the
/// month or year counted from year 0.
fn slot_index(serial: i64, base: ChartTimeUnit) -> i64 {
    let (year, month, _) = civil_from_serial(serial);
    match base {
        ChartTimeUnit::Days => serial,
        ChartTimeUnit::Months => year * 12 + i64::from(month) - 1,
        ChartTimeUnit::Years => year,
    }
}

/// The serial of the first day of slot `slot`.
fn slot_start(slot: i64, base: ChartTimeUnit) -> i64 {
    match base {
        ChartTimeUnit::Days => slot,
        ChartTimeUnit::Months => {
            serial_from_civil(slot.div_euclid(12), slot.rem_euclid(12) as u32 + 1, 1)
        }
        ChartTimeUnit::Years => serial_from_civil(slot, 1, 1),
    }
}

/// The serial `months` calendar months after `serial`, on the same day of the
/// month where the month has it, else on its last day.
pub(crate) fn add_months(serial: i64, months: i64) -> i64 {
    let (year, month, day) = civil_from_serial(serial);
    let index: i64 = year * 12 + i64::from(month) - 1 + months;
    let (year, month) = (index.div_euclid(12), index.rem_euclid(12) as u32 + 1);
    let length: u32 = (serial_from_civil(year + i64::from(month == 12), month % 12 + 1, 1)
        - serial_from_civil(year, month, 1)) as u32;
    serial_from_civil(year, month, day.min(length))
}

/// Days from 1899-12-30 (Excel's serial 0 for every date after February
/// 1900) to the civil date, after Howard Hinnant's `days_from_civil`.
fn serial_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year: i64 = if month <= 2 { year - 1 } else { year };
    let era: i64 = year.div_euclid(400);
    let year_of_era: i64 = year - era * 400;
    let month: i64 = i64::from(month);
    let day_of_year: i64 =
        (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era: i64 = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468 + 25_569
}

/// The civil date of an Excel serial, `(year, month, day)`.
pub(crate) fn civil_from_serial(serial: i64) -> (i64, u32, u32) {
    let days: i64 = serial - 25_569 + 719_468;
    let era: i64 = days.div_euclid(146_097);
    let day_of_era: i64 = days - era * 146_097;
    let year_of_era: i64 =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year: i64 = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index: i64 = (5 * day_of_year + 2) / 153;
    let day: u32 = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month: u32 = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    } as u32;
    let year: i64 = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Which slots of `axis` carry a label: every major unit from the first slot,
/// the stated one or, when the axis states none, the smallest of Excel's
/// steps whose labels number at most `capacity`.
///
/// The steps were read off Windows Excel exports of line charts: an
/// 8-column chart labels 22 monthly slots every month but 58 every third
/// month, 30 daily slots every second day, and 199 or 800 daily slots every
/// month or every second month (never every 7 or 14 days there).
pub(crate) fn label_slots(axis: &ChartDateAxis, capacity: usize) -> Vec<bool> {
    let candidates: Vec<(u32, ChartTimeUnit)> = match axis.major {
        Some(major) => vec![major],
        None => automatic_steps(axis.base),
    };
    let mut shown: Vec<bool> = Vec::new();
    for step in candidates {
        shown = slots_on_step(axis, step);
        if shown.iter().filter(|on| **on).count() <= capacity.max(1) {
            break;
        }
    }
    shown
}

/// Excel's automatic label steps for a base unit, finest first.
fn automatic_steps(base: ChartTimeUnit) -> Vec<(u32, ChartTimeUnit)> {
    use ChartTimeUnit::{Days, Months, Years};
    let years = [
        (1, Years),
        (2, Years),
        (5, Years),
        (10, Years),
        (20, Years),
        (50, Years),
        (100, Years),
    ];
    let months = [(1, Months), (2, Months), (3, Months), (6, Months)];
    let days = [(1, Days), (2, Days), (7, Days)];
    match base {
        Days => days.into_iter().chain(months).chain(years).collect(),
        Months => months.into_iter().chain(years).collect(),
        Years => years.into_iter().collect(),
    }
}

/// The slots a label falls in stepping `step` from the first slot.
fn slots_on_step(axis: &ChartDateAxis, (count, unit): (u32, ChartTimeUnit)) -> Vec<bool> {
    let mut shown: Vec<bool> = vec![false; axis.slots.len()];
    let (Some(first), Some(last)) = (axis.slots.first(), axis.slots.last()) else {
        return shown;
    };
    let (first, last) = (*first as i64, *last as i64);
    let first_slot: i64 = slot_index(first, axis.base);
    for k in 0.. {
        let offset: i64 = k * i64::from(count.max(1));
        let date: i64 = match unit {
            ChartTimeUnit::Days => first + offset,
            ChartTimeUnit::Months => add_months(first, offset),
            ChartTimeUnit::Years => add_months(first, offset * 12),
        };
        if date > last {
            break;
        }
        if let Ok(slot) = usize::try_from(slot_index(date, axis.base) - first_slot)
            && let Some(on) = shown.get_mut(slot)
        {
            *on = true;
        }
    }
    shown
}

#[cfg(test)]
#[path = "chart_date_axis_tests.rs"]
mod tests;
