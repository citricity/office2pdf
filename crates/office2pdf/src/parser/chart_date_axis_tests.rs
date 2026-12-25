use super::*;

fn serial(year: i64, month: u32, day: u32) -> i64 {
    serial_from_civil(year, month, day)
}

#[test]
fn serials_round_trip_through_civil_dates() {
    assert_eq!(serial(1900, 3, 1), 61);
    assert_eq!(serial(2020, 1, 1), 43831);
    for value in [61, 43831, 43890, 43891, 45000, 2_958_465] {
        let (year, month, day) = civil_from_serial(value);
        assert_eq!(serial(year, month, day), value);
    }
}

#[test]
fn adding_months_keeps_the_day_or_takes_the_month_end() {
    assert_eq!(add_months(serial(2020, 1, 5), 1), serial(2020, 2, 5));
    assert_eq!(add_months(serial(2020, 1, 31), 1), serial(2020, 2, 29));
    assert_eq!(add_months(serial(2019, 12, 15), 14), serial(2021, 2, 15));
}

fn series(values: &[f64]) -> ChartSeries {
    ChartSeries {
        style_look: None,
        drawn: None,
        x_values: Vec::new(),
        bubble_sizes: Vec::new(),
        line_hidden: false,
        legend_hidden: false,
        outline: None,
        area_paint: None,
        smooth: None,
        line_dash: None,
        point_outlines: Vec::new(),
        point_paints: Vec::new(),
        invert_if_negative: None,
        trendlines: Vec::new(),
        error_bars: Vec::new(),
        name: None,
        values: values.to_vec(),
        fill: None,
        fill_mode: crate::ir::ChartFillMode::Automatic,
        point_fill_modes: Vec::new(),
        point_fills: Vec::new(),
        data_labels: crate::ir::DataLabels::default(),
        number_format: None,
        plot_type: None,
        value_axis: crate::ir::ChartValueAxisRole::Primary,
        marker_symbol: None,
        marker_style: Default::default(),
        line_width_pt: None,
        line_geometry: Default::default(),
        explosion: Default::default(),
    }
}

#[test]
fn monthly_points_spread_over_one_slot_a_month() {
    // Five points over 21 months: 22 slots, each the first of its month.
    let dates = [
        serial(2019, 3, 3),
        serial(2019, 4, 19),
        serial(2019, 6, 5),
        serial(2020, 2, 11),
        serial(2020, 12, 10),
    ];
    let mut categories: Vec<String> = dates.iter().map(|d| d.to_string()).collect();
    let mut all = vec![series(&[1.0, 2.0, 3.0, 4.0, 5.0])];
    let axis = spread_over_time(
        DateAxisSpec {
            base: Some(ChartTimeUnit::Months),
            ..DateAxisSpec::default()
        },
        &mut categories,
        &mut all,
    )
    .expect("a date axis");

    assert_eq!(categories.len(), 22);
    assert_eq!(categories[0], serial(2019, 3, 1).to_string());
    assert_eq!(categories[21], serial(2020, 12, 1).to_string());
    assert_eq!(axis.slots.len(), 22);
    let placed: Vec<(usize, f64)> = all[0]
        .values
        .iter()
        .enumerate()
        .filter(|(_, value)| value.is_finite())
        .map(|(slot, value)| (slot, *value))
        .collect();
    assert_eq!(
        placed,
        vec![(0, 1.0), (1, 2.0), (3, 3.0), (11, 4.0), (21, 5.0)]
    );
}

#[test]
fn stated_bounds_and_daily_slots() {
    let mut categories: Vec<String> = [serial(2020, 1, 5), serial(2020, 1, 9)]
        .iter()
        .map(|d| d.to_string())
        .collect();
    let mut all = vec![series(&[1.0, 2.0])];
    let axis = spread_over_time(
        DateAxisSpec {
            base: Some(ChartTimeUnit::Days),
            min: Some(serial(2020, 1, 1) as f64),
            max: Some(serial(2020, 1, 10) as f64),
            major_unit: Some(2.0),
            major_time_unit: None,
        },
        &mut categories,
        &mut all,
    )
    .expect("a date axis");
    assert_eq!(categories.len(), 10);
    assert!(all[0].values[4] == 1.0 && all[0].values[8] == 2.0);
    assert_eq!(axis.major, Some((2, ChartTimeUnit::Days)));
}

#[test]
fn text_categories_keep_their_slots() {
    let mut categories = vec!["North".to_string(), "South".to_string()];
    let mut all = vec![series(&[1.0, 2.0])];
    assert!(spread_over_time(DateAxisSpec::default(), &mut categories, &mut all).is_none());
    assert_eq!(categories.len(), 2);
}

#[test]
fn the_base_unit_follows_the_dates_when_unstated() {
    let months = [serial(2020, 1, 15), serial(2020, 4, 15)];
    let days = [serial(2020, 1, 15), serial(2020, 1, 16)];
    let years = [serial(2020, 6, 1), serial(2023, 6, 1)];
    assert_eq!(automatic_base(&months), ChartTimeUnit::Months);
    assert_eq!(automatic_base(&days), ChartTimeUnit::Days);
    assert_eq!(automatic_base(&years), ChartTimeUnit::Years);
}

fn axis(
    base: ChartTimeUnit,
    start: i64,
    end: i64,
    major: Option<(u32, ChartTimeUnit)>,
) -> ChartDateAxis {
    let first = slot_index(start, base);
    let last = slot_index(end, base);
    ChartDateAxis {
        base,
        major,
        slots: (first..=last)
            .map(|slot| slot_start(slot, base) as f64)
            .collect(),
    }
}

fn labelled(shown: &[bool]) -> Vec<usize> {
    shown
        .iter()
        .enumerate()
        .filter(|(_, on)| **on)
        .map(|(i, _)| i)
        .collect()
}

#[test]
fn automatic_labels_take_the_smallest_interval_that_fits() {
    // Windows Excel, an 8-column line chart (room for about 24 labels):
    // 22 monthly slots label every month; 58 every third month.
    let a = axis(
        ChartTimeUnit::Months,
        serial(2019, 3, 3),
        serial(2020, 12, 10),
        None,
    );
    assert_eq!(labelled(&label_slots(&a, 24)).len(), 22);
    let b = axis(
        ChartTimeUnit::Months,
        serial(2019, 3, 10),
        serial(2023, 12, 10),
        None,
    );
    assert_eq!(
        labelled(&label_slots(&b, 24)),
        (0..58).step_by(3).collect::<Vec<_>>()
    );
    // Half the room: every second month.
    assert_eq!(labelled(&label_slots(&a, 11)).len(), 11);
    // 199 days: monthly from the first date, on its day of the month.
    let c = axis(
        ChartTimeUnit::Days,
        serial(2020, 1, 5),
        serial(2020, 7, 22),
        None,
    );
    let shown = labelled(&label_slots(&c, 24));
    assert_eq!(shown.len(), 7);
    assert_eq!(c.slots[shown[1]] as i64, serial(2020, 2, 5));
    // 30 days: every second day.
    let d = axis(
        ChartTimeUnit::Days,
        serial(2020, 1, 5),
        serial(2020, 2, 3),
        None,
    );
    assert_eq!(
        labelled(&label_slots(&d, 24)),
        (0..30).step_by(2).collect::<Vec<_>>()
    );
}

#[test]
fn a_stated_major_unit_labels_every_unit_from_the_first_slot() {
    let a = axis(
        ChartTimeUnit::Days,
        serial(2020, 1, 1),
        serial(2020, 8, 1),
        Some((2, ChartTimeUnit::Months)),
    );
    let shown: Vec<i64> = labelled(&label_slots(&a, 1))
        .into_iter()
        .map(|slot| a.slots[slot] as i64)
        .collect();
    assert_eq!(
        shown,
        vec![
            serial(2020, 1, 1),
            serial(2020, 3, 1),
            serial(2020, 5, 1),
            serial(2020, 7, 1)
        ]
    );
}

#[test]
fn a_point_without_a_date_is_left_off_the_time_scale() {
    let mut categories: Vec<String> = vec![
        serial(2020, 1, 5).to_string(),
        String::new(),
        serial(2020, 3, 5).to_string(),
    ];
    let mut all = vec![series(&[1.0, 2.0, 3.0])];
    spread_over_time(
        DateAxisSpec {
            base: Some(ChartTimeUnit::Months),
            ..DateAxisSpec::default()
        },
        &mut categories,
        &mut all,
    )
    .expect("a date axis");
    assert_eq!(categories.len(), 3);
    assert_eq!(all[0].values[0], 1.0);
    assert!(all[0].values[1].is_nan());
    assert_eq!(all[0].values[2], 3.0);
}
