use super::*;
use crate::ir::{Color, LineCap};

fn element(kind: ShapeKind, join: LineJoin, filled: bool) -> FixedElement {
    FixedElement {
        x: 30.0,
        y: 290.0,
        width: 100.0,
        height: 70.0,
        kind: FixedElementKind::Shape(Shape {
            kind,
            fill: filled.then(|| Color::new(1, 2, 3)),
            gradient_fill: None,
            pattern_fill: None,
            stroke: Some(BorderSide {
                width: 9.0,
                color: Color::black(),
                style: BorderLineStyle::Solid,
                join,
                cap: LineCap::Flat,
            }),
            rotation_deg: None,
            opacity: None,
            stroke_opacity: Some(0.5),
            stroke_gradient: None,
            shadow: None,
        }),
    }
}

/// Every ring of the strokes, in page points.
fn rings(element: &FixedElement) -> Vec<Vec<Point>> {
    let FixedElementKind::Shape(Shape {
        kind: ShapeKind::Path { subpaths },
        ..
    }) = &element.kind
    else {
        panic!("strokes are one path");
    };
    (subpaths.iter())
        .map(|path| {
            (path.vertices.iter())
                .map(|(x, y)| {
                    (
                        element.x + x * element.width,
                        element.y + y * element.height,
                    )
                })
                .collect()
        })
        .collect()
}

fn left(ring: &[Point]) -> f64 {
    ring.iter().map(|point| point.0).fold(f64::MAX, f64::min)
}

#[test]
fn a_rectangle_gets_the_strokes_powerpoint_prints() {
    let edges = |compound| -> Vec<f64> {
        let split = split_compound_lines(
            vec![element(ShapeKind::Rectangle, LineJoin::Round, true)],
            compound,
            false,
        );
        assert_eq!(split.len(), 2, "the fill and the strokes over it");
        rings(&split[1])
            .iter()
            .map(|ring| (left(ring) * 100.0).round() / 100.0)
            .collect()
    };
    assert_eq!(edges(CompoundLine::Double), [25.5, 28.5, 31.5, 34.5]);
    assert_eq!(edges(CompoundLine::ThickThin), [25.5, 30.9, 32.7, 34.5]);
    assert_eq!(edges(CompoundLine::ThinThick), [25.5, 27.3, 29.1, 34.5]);
    assert_eq!(
        edges(CompoundLine::Triple),
        [25.5, 27.0, 28.5, 31.5, 33.0, 34.5]
    );
}

#[test]
fn the_thick_stroke_lies_left_of_a_line_and_changes_sides_when_mirrored() {
    let line = ShapeKind::Line {
        x1: 0.0,
        y1: 0.0,
        x2: 100.0,
        y2: 0.0,
        head_end: ArrowHead::None,
        tail_end: ArrowHead::None,
    };
    let top = |mirrored: bool| {
        let split = split_compound_lines(
            vec![element(line.clone(), LineJoin::Round, false)],
            CompoundLine::ThickThin,
            mirrored,
        );
        assert_eq!(split.len(), 1, "a line has no fill to keep");
        let thick = &rings(&split[0])[0];
        let ys = || thick.iter().map(|point| point.1);
        (
            (ys().fold(f64::MAX, f64::min) * 100.0).round() / 100.0,
            (ys().fold(f64::MIN, f64::max) * 100.0).round() / 100.0,
        )
    };
    assert_eq!(top(false), (285.5, 290.9));
    assert_eq!(top(true), (289.1, 294.5));
}

#[test]
fn corners_follow_the_join_outside_and_stay_sharp_inside() {
    let corners = |join| {
        let split = split_compound_lines(
            vec![element(ShapeKind::Rectangle, join, false)],
            CompoundLine::Double,
            false,
        );
        rings(&split[0]).iter().map(Vec::len).collect::<Vec<_>>()
    };
    assert_eq!(corners(LineJoin::Miter), [4, 4, 4, 4]);
    assert_eq!(corners(LineJoin::Bevel), [8, 8, 4, 4]);
    assert_eq!(corners(LineJoin::Round), [40, 40, 4, 4]);
}

#[test]
fn lines_that_cannot_be_split_stay_as_they_are() {
    let odd = |change: fn(&mut FixedElement)| {
        let mut element = element(ShapeKind::Rectangle, LineJoin::Round, false);
        change(&mut element);
        let split = split_compound_lines(vec![element], CompoundLine::Triple, false);
        let FixedElementKind::Shape(shape) = &split[0].kind else {
            panic!("a shape");
        };
        (split.len(), matches!(shape.kind, ShapeKind::Rectangle))
    };
    assert_eq!(odd(|element| element.width = f64::NAN), (1, true));
    assert_eq!(odd(|element| element.height = 1e300), (1, true));
    assert_eq!(
        odd(|element| {
            if let FixedElementKind::Shape(shape) = &mut element.kind {
                shape.stroke.as_mut().expect("a stroke").style = BorderLineStyle::Dashed;
            }
        }),
        (1, true)
    );
}

#[test]
fn the_strokes_of_a_picture_lie_outside_it() {
    let picture = FixedElement {
        kind: FixedElementKind::Image(crate::ir::ImageData {
            data: vec![0u8].into(),
            format: crate::ir::ImageFormat::Png,
            rotation_deg: None,
            flip_h: false,
            flip_v: false,
            width: None,
            height: None,
            crop: None,
            stroke: Some(BorderSide {
                width: 9.0,
                color: Color::black(),
                style: BorderLineStyle::Solid,
                join: LineJoin::Miter,
                cap: LineCap::Flat,
            }),
            stroke_outline: Some(crate::ir::ImageStrokeOutline {
                geometry: ImageOutlineGeometry::Rectangle,
                opacity: None,
                is_outside: true,
            }),
            alignment: None,
            clip_shape: None,
            fill_rect: None,
            shadow: None,
            paragraph_spacing: None,
            paragraph_indent: None,
        }),
        ..element(ShapeKind::Rectangle, LineJoin::Miter, false)
    };
    let split = split_compound_lines(vec![picture], CompoundLine::Double, false);
    assert_eq!(split.len(), 2);
    let FixedElementKind::Image(image) = &split[0].kind else {
        panic!("the picture comes first");
    };
    assert!(image.stroke.is_none());
    let edges: Vec<f64> = rings(&split[1])
        .iter()
        .map(|ring| left(ring).round())
        .collect();
    assert_eq!(edges, [21.0, 24.0, 27.0, 30.0]);
}

#[test]
fn the_strokes_of_a_mirrored_picture_follow_what_it_shows() {
    let triangle = Subpath::closed_outline(vec![(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
    let picture = FixedElement {
        kind: FixedElementKind::Image(crate::ir::ImageData {
            data: vec![0u8].into(),
            format: crate::ir::ImageFormat::Png,
            rotation_deg: None,
            flip_h: true,
            flip_v: false,
            width: None,
            height: None,
            crop: None,
            stroke: Some(BorderSide {
                width: 9.0,
                color: Color::black(),
                style: BorderLineStyle::Solid,
                join: LineJoin::Miter,
                cap: LineCap::Flat,
            }),
            stroke_outline: Some(crate::ir::ImageStrokeOutline {
                geometry: ImageOutlineGeometry::Path {
                    subpaths: vec![triangle],
                },
                opacity: None,
                is_outside: true,
            }),
            alignment: None,
            clip_shape: None,
            fill_rect: None,
            shadow: None,
            paragraph_spacing: None,
            paragraph_indent: None,
        }),
        ..element(ShapeKind::Rectangle, LineJoin::Miter, false)
    };
    let split = split_compound_lines(vec![picture], CompoundLine::Double, true);
    assert_eq!(split.len(), 2);
    let FixedElementKind::Image(image) = &split[0].kind else {
        panic!("the picture comes first");
    };
    assert!(image.stroke.is_none());
    // The upright side is on the right now, and the strokes outside it.
    let right = |ring: &Vec<(f64, f64)>| ring.iter().map(|at| at.0).fold(f64::MIN, f64::max);
    let furthest = rings(&split[1]).iter().map(right).fold(f64::MIN, f64::max);
    let edge = split[0].x + split[0].width;
    assert!((furthest - edge - 9.0).abs() < 0.1, "{furthest} {edge}");
}
