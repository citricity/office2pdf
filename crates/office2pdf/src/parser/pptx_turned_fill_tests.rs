use super::*;
use crate::ir::{GradientStop, LinearAxis};

fn gradient(angle: f64, keeps_to_page: bool) -> GradientFill {
    let stop = |position: f64| GradientStop {
        position,
        color: crate::ir::Color::black(),
        alpha: None,
    };
    GradientFill {
        stops: vec![stop(0.0), stop(1.0)],
        angle,
        axis: LinearAxis {
            keeps_to_page,
            ..LinearAxis::default()
        },
        ..GradientFill::default()
    }
}

fn placed(rotation_deg: f64, flip_h: bool, flip_v: bool) -> PlacedFill {
    PlacedFill {
        size: (90.0, 45.0),
        rotation_deg,
        flip_h,
        flip_v,
        page_box: None,
    }
}

/// PowerPoint measures the page's box round the outline: half of a square cut
/// along its diagonal and turned by 45 degrees is half as high.
#[test]
fn a_gradient_that_keeps_to_the_page_runs_over_the_outlines_box() {
    let mut half = [Subpath::closed_outline(vec![
        (0.0, 0.0),
        (1.0, 1.0),
        (0.0, 1.0),
    ])];
    let page_box = turned_box(&mut half, (100.0, 100.0), -45.0);
    let [left, top, right, bottom] = page_box.expect("a box");
    let reach = 50.0 * 2.0_f64.sqrt();
    for (edge, expected) in [(left, -reach), (top, 0.0), (right, reach), (bottom, reach)] {
        assert!((edge - expected).abs() < 1e-9, "{edge} {expected}");
    }
    let fill = PlacedFill {
        size: (100.0, 100.0),
        page_box,
        ..placed(-45.0, false, false)
    };
    let (from, to) = fill.lay_out(gradient(90.0, true), false).window.unwrap();
    // The upper half of the square lies before the gradient starts.
    assert!(
        (from + 1.0).abs() < 1e-9 && (to - 1.0).abs() < 1e-9,
        "{from} {to}"
    );
    assert_eq!(turned_box(&mut [], (1.0, 1.0), 45.0), None);
}

#[test]
fn a_flip_mirrors_a_gradient_that_goes_with_its_shape() {
    let angle = |flip_h, flip_v| {
        placed(0.0, flip_h, flip_v)
            .lay_out(gradient(30.0, false), false)
            .angle
    };
    assert_eq!(angle(true, false), 150.0);
    assert_eq!(angle(false, true), 330.0);
    assert_eq!(angle(true, true), 210.0);
}

#[test]
fn a_gradient_that_keeps_to_the_page_ignores_flips_and_turns() {
    let flat = placed(0.0, true, true).lay_out(gradient(30.0, true), false);
    assert_eq!((flat.angle, flat.window), (30.0, None));
    // Turned by 30 degrees the box on the page is 100.4 wide; the shape shows
    // all but the corners of it along its own axis.
    let turned = placed(30.0, false, false).lay_out(gradient(0.0, true), false);
    assert_eq!(turned.angle, 330.0);
    let (from, to) = turned.window.expect("a window");
    assert!(from.abs() < 1e-9 && (to - 1.0).abs() < 1e-9, "{from} {to}");
    let slanted = placed(30.0, false, false).lay_out(gradient(60.0, true), false);
    let (from, to) = slanted.window.expect("a window");
    assert!(from > 0.05 && (from + to - 1.0).abs() < 1e-9, "{from} {to}");
}

#[test]
fn a_focus_moves_with_a_flip_and_stays_on_the_page_at_a_quarter_turn() {
    let path = GradientPath {
        shape: GradientPathShape::Rectangle,
        focus: [0.2, 0.3, 0.2, 0.3],
        bounds: [0.0, 0.0, 1.0, 1.0],
    };
    let focus = |fill: PlacedFill, keeps_to_page: bool| {
        let gradient = GradientFill {
            path: Some(path),
            ..gradient(0.0, keeps_to_page)
        };
        let [left, top, ..] = fill.lay_out(gradient, false).path.expect("a path").focus;
        (left, top)
    };
    assert_eq!(focus(placed(0.0, true, false), false), (0.8, 0.3));
    assert_eq!(focus(placed(0.0, true, false), true), (0.2, 0.3));
    let (left, top) = focus(placed(90.0, false, false), true);
    assert!((left - 0.3).abs() < 1e-9 && (top - 0.8).abs() < 1e-9);
}

#[test]
fn a_shape_without_size_keeps_a_finite_gradient() {
    for size in [(0.0, 0.0), (f64::NAN, 1.0), (1e300, 1e-300)] {
        let fill = PlacedFill {
            size,
            ..placed(33.0, true, false)
        };
        let laid_out = fill.lay_out(gradient(45.0, true), false);
        assert!(laid_out.angle.is_finite());
    }
}

#[test]
fn a_turned_shape_with_a_pattern_is_drawn_upright() {
    use crate::ir::{Color, PatternFill, PatternPreset, Shape};
    let shape = |page_origin: Option<(f64, f64)>| FixedElement {
        x: 10.0,
        y: 20.0,
        width: 100.0,
        height: 40.0,
        kind: FixedElementKind::Shape(Shape {
            kind: ShapeKind::Rectangle,
            fill: None,
            gradient_fill: None,
            pattern_fill: Some(PatternFill {
                preset: PatternPreset::Percent20,
                foreground: Color::black(),
                background: Color::white(),
                page_origin,
            }),
            stroke: None,
            rotation_deg: Some(90.0),
            opacity: None,
            stroke_opacity: None,
            stroke_gradient: None,
            shadow: None,
        }),
    };
    let mut elements = [shape(Some((10.0, 20.0))), shape(None)];
    keep_patterns_upright(&mut elements);
    let placed: Vec<[i64; 4]> = elements
        .iter()
        .map(|e| [e.x, e.y, e.width, e.height].map(|v| v.round() as i64))
        .collect();
    // The middle stays; a pattern outside slides turns as it did.
    assert_eq!(placed, [[40, -10, 40, 100], [10, 20, 100, 40]]);
    let turns: Vec<Option<f64>> = elements
        .iter()
        .map(|element| match &element.kind {
            FixedElementKind::Shape(shape) => shape.rotation_deg,
            _ => None,
        })
        .collect();
    assert_eq!(turns, [None, Some(90.0)]);
}
