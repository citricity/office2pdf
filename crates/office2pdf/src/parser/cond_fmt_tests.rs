use super::*;

#[test]
fn test_parse_sqref_single_range() {
    let ranges = parse_sqref("A1:C3");
    assert_eq!(ranges.len(), 1);
    assert_eq!(ranges[0].start_col, 1);
    assert_eq!(ranges[0].start_row, 1);
    assert_eq!(ranges[0].end_col, 3);
    assert_eq!(ranges[0].end_row, 3);
}

#[test]
fn test_parse_sqref_single_cell() {
    let ranges = parse_sqref("B5");
    assert_eq!(ranges.len(), 1);
    assert_eq!(ranges[0].start_col, 2);
    assert_eq!(ranges[0].start_row, 5);
    assert_eq!(ranges[0].end_col, 2);
    assert_eq!(ranges[0].end_row, 5);
}

#[test]
fn test_parse_sqref_multiple_ranges() {
    let ranges = parse_sqref("A1:B2 D4:E5");
    assert_eq!(ranges.len(), 2);
}

#[test]
fn test_interpolate_color_extremes() {
    let white = Color::new(255, 255, 255);
    let red = Color::new(255, 0, 0);

    let at_min = interpolate_color(white, red, 0.0);
    assert_eq!(at_min, white);

    let at_max = interpolate_color(white, red, 1.0);
    assert_eq!(at_max, red);
}

#[test]
fn test_interpolate_color_midpoint() {
    let white = Color::new(255, 255, 255);
    let red = Color::new(255, 0, 0);

    let mid = interpolate_color(white, red, 0.5);
    assert_eq!(mid.r, 255);
    assert_eq!(mid.g, 128);
    assert_eq!(mid.b, 128);
}

/// Duplicate and unique rules count each value once over the whole range
/// (rescanning the range per cell was quadratic). Numbers count by value,
/// -0 together with 0; text never counts as a number.
#[test]
fn test_range_value_counts_group_equal_values() {
    let values = [
        RangeValue::Number(1.0),
        RangeValue::Number(-0.0),
        RangeValue::Number(0.0),
        RangeValue::Text("1".to_string()),
        RangeValue::Text("a".to_string()),
        RangeValue::Text("a".to_string()),
        RangeValue::Blank,
        RangeValue::Error,
    ];
    let counts = range_value_counts(values.iter());
    assert_eq!(range_value_count(&counts, &RangeValue::Number(1.0)), 1);
    assert_eq!(range_value_count(&counts, &RangeValue::Number(0.0)), 2);
    assert_eq!(range_value_count(&counts, &RangeValue::Text("1".into())), 1);
    assert_eq!(range_value_count(&counts, &RangeValue::Text("a".into())), 2);
    assert_eq!(range_value_count(&counts, &RangeValue::Blank), 0);
    assert_eq!(range_value_count(&counts, &RangeValue::Error), 0);
}
