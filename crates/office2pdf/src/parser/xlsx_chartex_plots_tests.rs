use super::*;

/// `QUARTILE.EXC` and `QUARTILE.INC` of 1..=9 and of 1..=10, as Excel
/// computes them.
#[test]
fn quartiles_follow_excels_exclusive_and_inclusive_rules() {
    let nine: Vec<f64> = (1..=9).map(f64::from).collect();
    assert_eq!(quantile(&nine, 0.25, true), 2.5);
    assert_eq!(quantile(&nine, 0.75, true), 7.5);
    assert_eq!(quantile(&nine, 0.25, false), 3.0);
    assert_eq!(quantile(&nine, 0.75, false), 7.0);
    let ten: Vec<f64> = (1..=10).map(f64::from).collect();
    assert_eq!(quantile(&ten, 0.25, true), 2.75);
    assert_eq!(quantile(&ten, 0.5, true), 5.5);
    assert_eq!(quantile(&ten, 0.25, false), 3.25);
}

/// A point beyond 1.5 interquartile ranges is an outlier, and the whisker
/// stops at the farthest point inside that reach.
#[test]
fn box_stats_split_off_outliers() {
    let stats = box_stats(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 40.0], true).unwrap();
    assert_eq!(stats.median, 4.5);
    assert_eq!(stats.outliers, [40.0]);
    assert_eq!(stats.high, 7.0);
    assert_eq!(stats.low, 1.0);
    assert_eq!(stats.mean, 68.0 / 8.0);
}
