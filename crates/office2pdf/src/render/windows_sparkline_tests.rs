use super::*;

const SERIES: Color = Color { r: 0, g: 0, b: 0 };
const HIGH: Color = Color { r: 200, g: 0, b: 0 };

/// Values printed in a 108pt by 36pt cell: 300 by 100 dots.
fn printed(kind: SparklineKind, values: &[f64]) -> SparklineInfo {
    SparklineInfo {
        kind,
        values: values.iter().copied().map(Some).collect(),
        ..SparklineInfo::line(Vec::new(), SERIES)
    }
}

fn raster(sparkline: &SparklineInfo) -> image::RgbaImage {
    let png = png(sparkline, 108.0, 36.0, 1.0).expect("something to print");
    let image = image::load_from_memory(&png).unwrap().to_rgba8();
    assert_eq!(image.dimensions(), (300, 100));
    image
}

/// The rows inked in column `x`: the first, and the one past the last.
fn inked(image: &image::RgbaImage, x: u32) -> Option<(u32, u32)> {
    let rows: Vec<u32> = (0..image.height())
        .filter(|y| image.get_pixel(x, *y).0[3] > 127)
        .collect();
    Some((*rows.first()?, rows.last()? + 1))
}

/// Columns rise from the lowest value, or from zero when the values cross
/// it, between 3pt margins; the lowest prints a hairline and a zero nothing
/// (Windows Excel).
#[test]
fn columns_stand_on_zero_or_on_the_lowest_value() {
    // Three slots of 35pt; their middles in dots.
    let middles = [53, 150, 247];
    let rows = |values: &[f64]| {
        let image = raster(&printed(SparklineKind::Column, values));
        middles.map(|x| inked(&image, x))
    };
    let (top, bottom) = (8, 92);
    assert_eq!(
        rows(&[2.0, 6.0, 4.0]),
        [Some((91, 92)), Some((top, bottom)), Some((50, bottom)),]
    );
    assert_eq!(
        rows(&[4.0, 0.0, -4.0]),
        [Some((top, 50)), None, Some((50, bottom)),]
    );
    assert_eq!(rows(&[3.0, 3.0, 3.0]), [Some((top, bottom)); 3]);
}

/// A win/loss sparkline prints every gain and loss alike, up or down from
/// the middle.
#[test]
fn win_loss_columns_all_reach_as_far() {
    let image = raster(&printed(SparklineKind::WinLoss, &[9.0, -1.0, 2.0]));
    assert_eq!(
        [53, 150, 247].map(|x| inked(&image, x)),
        [Some((8, 50)), Some((50, 92)), Some((8, 50))]
    );
}

/// The picture is clear where nothing is drawn, so the cell's fill shows;
/// a point's own colour replaces the series', and the axis prints over
/// columns that cross zero.
#[test]
fn point_colours_and_the_axis_paint_over_a_clear_background() {
    let axis = Color::new(128, 128, 128);
    let sparkline = SparklineInfo {
        point_colors: vec![None, Some(HIGH)],
        axis_color: Some(axis),
        ..printed(SparklineKind::Column, &[-5.0, 5.0])
    };
    let image = raster(&sparkline);
    assert_eq!(image.get_pixel(2, 2).0[3], 0);
    assert_eq!(image.get_pixel(75, 80).0, [0, 0, 0, 255]);
    assert_eq!(image.get_pixel(225, 20).0, [200, 0, 0, 255]);
    assert_eq!(image.get_pixel(150, 50).0, [128, 128, 128, 255]);
}

/// A line runs through the middles of its points' slots, marks those with a
/// colour, and breaks at a missing value.
#[test]
fn a_line_marks_its_coloured_points_and_breaks_at_a_gap() {
    let sparkline = SparklineInfo {
        values: vec![Some(1.0), Some(1.0), None, Some(5.0)],
        point_colors: vec![None, None, None, Some(HIGH)],
        ..printed(SparklineKind::Line, &[])
    };
    let image = raster(&sparkline);
    // Slots of 26.25pt from 1.5pt; the 0.75pt line lies on the lowest value.
    assert!(inked(&image, 80).is_some_and(|(top, bottom)| top >= 90 && bottom <= 93));
    assert_eq!(inked(&image, 180), None);
    let spanning = raster(&SparklineInfo {
        spans_gaps: true,
        ..sparkline.clone()
    });
    assert!(inked(&spanning, 180).is_some(), "joined past the gap");
    let middle = 259;
    assert_eq!(image.get_pixel(middle, 9).0, [200, 0, 0, 255]);
    assert_eq!(inked(&image, middle + 6), None);
}

/// A line over a very long range prints in reasonable time, and a cell too
/// narrow for the margins prints nothing.
#[test]
fn a_line_over_a_long_range_prints_and_a_sliver_of_a_cell_does_not() {
    let values: Vec<f64> = (0..200_000).map(|index| f64::from(index % 7)).collect();
    let sparkline = printed(SparklineKind::Line, &values);
    assert!(inked(&raster(&sparkline), 150).is_some());
    assert!(png(&sparkline, 2.0, 36.0, 1.0).is_none());
}
