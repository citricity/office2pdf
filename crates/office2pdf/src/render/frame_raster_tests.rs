use super::*;
use typst::syntax::Span;
use typst::visualize::Color;

fn plane(width: usize, height: usize, covered: impl Fn(usize, usize) -> bool) -> Plane {
    Plane {
        width,
        height,
        samples: (0..width * height)
            .map(|index| f32::from(u8::from(covered(index % width, index / width))))
            .collect(),
    }
}

fn count(plane: &Plane) -> usize {
    plane.samples.iter().filter(|sample| **sample > 0.5).count()
}

#[test]
fn growing_rounds_the_corners() {
    let mut dot = plane(21, 21, |x, y| (x, y) == (10, 10));
    dot.grow(5.0);
    assert_eq!(dot.samples[10 * 21 + 5], 0.5, "five to the left");
    assert_eq!(dot.samples[10 * 21 + 4], 0.0, "six to the left");
    assert_eq!(dot.samples[6 * 21 + 6], 0.0, "four and four diagonally");
    assert!((65..=73).contains(&count(&dot)), "{}", count(&dot));
}

/// What lies past the bitmap counts as clear, so a shape that fills it is
/// drawn in from its sides.
#[test]
fn shrinking_draws_in_from_the_edge_of_the_bitmap() {
    let mut full = plane(20, 12, |_, _| true);
    full.grow(-3.0);
    assert_eq!(full.samples[6 * 20 + 1], 0.0);
    assert_eq!(full.samples[6 * 20 + 10], 1.0);
    assert!(
        (14 * 6..=16 * 8).contains(&count(&full)),
        "{}",
        count(&full)
    );
}

#[test]
fn a_blur_keeps_the_sum_and_ends_at_three_deviations() {
    let mut dot = plane(41, 41, |x, y| (x, y) == (20, 20));
    dot.blur(4.0);
    let sum: f32 = dot.samples.iter().sum();
    assert!((sum - 1.0).abs() < 1e-3, "{sum}");
    assert_eq!(dot.samples[20 * 41 + 7], 0.0);
    assert!(dot.samples[20 * 41 + 8] > 0.0);
}

/// A wide blur is done on a coarser copy, and a boundless one ends.
#[test]
fn a_wide_blur_falls_off_as_a_narrow_one_does() {
    let mut half = plane(900, 9, |x, _| x < 450);
    half.blur(63.9);
    let mut wide = plane(900, 9, |x, _| x < 450);
    wide.blur(64.1);
    for (narrow, wide) in half.samples.iter().zip(&wide.samples) {
        assert!((narrow - wide).abs() < 0.01, "{narrow} {wide}");
    }
    wide.blur(1e12);
    assert!(wide.samples.iter().all(|sample| *sample < 0.01));
}

#[test]
fn a_bitmap_shows_the_fill_and_leaves_the_line_out_on_request() {
    let mut frame = Frame::hard(Size::splat(Abs::pt(20.0)));
    let mut shape = Geometry::Rect(Size::splat(Abs::pt(10.0))).filled(Paint::Solid(Color::BLACK));
    shape.stroke = Some(FixedStroke::from_pair(Color::BLACK, Abs::pt(4.0)));
    frame.push(
        Point::new(Abs::pt(5.0), Abs::pt(5.0)),
        FrameItem::Shape(shape, Span::detached()),
    );
    let bounds: Bounds = ink_bounds(&frame, Transform::identity()).unwrap();
    assert_eq!(bounds, [3.0, 3.0, 17.0, 17.0]);
    let grid = Grid::over([0.0, 0.0, 20.0, 20.0], 0.0, 2.0).unwrap();
    let ink = |ink| {
        count(&Plane::alpha_of(
            &draw(&[(&frame, Transform::identity())], grid, ink).unwrap(),
        ))
    };
    assert_eq!(ink(Ink::All), 28 * 28);
    assert_eq!(ink(Ink::Fills), 20 * 20);
}

#[test]
fn a_grid_over_nothing_is_none() {
    assert!(Grid::over([0.0, 0.0, 0.0, 5.0], 0.0, 1.0).is_none());
    assert!(Grid::over([0.0, 0.0, f64::NAN, 5.0], 1.0, 1.0).is_none());
    let huge = Grid::over([0.0, 0.0, 90_000.0, 10.0], 0.0, 4.0).unwrap();
    assert!(huge.width <= 4000 && huge.height >= 1);
}
