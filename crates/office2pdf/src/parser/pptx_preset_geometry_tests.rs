use super::*;
use crate::ir::Color;

fn source<'a>(preset: &'a str, adjustments: &'a [(String, f64)]) -> GeometrySource<'a> {
    GeometrySource {
        preset,
        width: 2_000_000,
        height: 1_000_000,
        flip_h: false,
        flip_v: false,
        head_end: ArrowHead::None,
        tail_end: ArrowHead::None,
        adjustments,
    }
}

/// A cube's top is a lighter and its side a darker tone of the fill.
#[test]
fn a_cube_paints_its_faces_in_their_own_tones() {
    let cube = resolve_preset(&source("cube", &[]));
    let tones: Vec<PathTone> = cube
        .painted_paths
        .iter()
        .map(|path| path.paint.tone)
        .collect();
    assert!(tones.contains(&PathTone::LightenLess), "{tones:?}");
    assert!(tones.contains(&PathTone::DarkenLess), "{tones:?}");
    let grey: Color = Color::new(100, 100, 100);
    assert_eq!(PathTone::LightenLess.apply(grey), Color::new(131, 131, 131));
    assert_eq!(PathTone::DarkenLess.apply(grey), Color::new(80, 80, 80));
}

/// `ST_ShapeType` names once drawn as plain rectangles.
#[test]
fn presets_without_a_primitive_take_their_defined_outline() {
    for preset in [
        "octagon",
        "plus",
        "wave",
        "moon",
        "gear6",
        "curvedConnector3",
    ] {
        let resolved = resolve_preset(&source(preset, &[]));
        assert!(
            matches!(&resolved.kind, ShapeKind::Path { subpaths } if !subpaths.is_empty()),
            "{preset}: {:?}",
            resolved.kind
        );
    }
}

#[test]
fn an_adjustment_is_taken_by_name() {
    let extent = |adjustments: &[(String, f64)]| -> f64 {
        let ShapeKind::Path { subpaths } = resolve_preset(&source("octagon", adjustments)).kind
        else {
            panic!("an octagon is a path");
        };
        subpaths[0].vertices[0].1
    };
    assert!((extent(&[]) - 0.29289).abs() < 1e-4);
    assert!((extent(&[("adj".to_string(), 10_000.0)]) - 0.1).abs() < 1e-4);
    assert!((extent(&[("other".to_string(), 10_000.0)]) - 0.29289).abs() < 1e-4);
}

#[test]
fn a_flip_mirrors_the_text_rectangle_with_the_outline() {
    let upright = resolve_preset(&source("homePlate", &[])).text_rect.unwrap();
    let flipped = resolve_preset(&GeometrySource {
        flip_h: true,
        ..source("homePlate", &[])
    })
    .text_rect
    .unwrap();
    assert!((flipped.left - (1.0 - upright.right)).abs() < 1e-9);
    assert!((flipped.right - (1.0 - upright.left)).abs() < 1e-9);
}

/// The callouts' accent bar is a closed path of two points.
#[test]
fn a_closed_line_is_still_drawn() {
    let callout = resolve_preset(&source("accentCallout1", &[]));
    let lines: usize = callout
        .painted_paths
        .iter()
        .flat_map(|path| &path.subpaths)
        .filter(|subpath| subpath.vertices.len() == 2)
        .count();
    assert_eq!(lines, 2, "the bar and the leader");
}

#[test]
fn a_box_without_an_extent_evaluates_to_nothing() {
    assert!(evaluate_preset("octagon", 0, 0, &[]).is_none());
    assert!(evaluate_preset("octagon", -5, 10, &[]).is_none());
    assert!(evaluate_preset("noSuchPreset", 10, 10, &[]).is_none());
}

/// Arrowheads go on the open part of a path; a closed part of it keeps its
/// outline.
#[test]
fn a_closed_part_beside_an_open_one_with_ends_keeps_its_outline() {
    let subpath = |closed: bool| Subpath {
        vertices: vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)],
        closed,
    };
    let subpaths = vec![subpath(true), subpath(false)];
    let element = FixedElement {
        x: 0.0,
        y: 0.0,
        width: 10.0,
        height: 10.0,
        kind: FixedElementKind::Shape(Shape {
            kind: ShapeKind::Path {
                subpaths: subpaths.clone(),
            },
            fill: Some(Color::new(1, 2, 3)),
            gradient_fill: None,
            pattern_fill: None,
            stroke: Some(crate::ir::BorderSide {
                width: 1.0,
                color: Color::black(),
                style: crate::ir::BorderLineStyle::Solid,
                join: Default::default(),
                cap: Default::default(),
            }),
            rotation_deg: None,
            opacity: None,
            stroke_opacity: None,
            stroke_gradient: None,
            shadow: None,
        }),
    };
    let painted = [PaintedPath {
        subpaths,
        paint: PathPaint::default(),
    }];
    let stroked: Vec<usize> =
        paint_paths(element, &painted, (ArrowHead::None, ArrowHead::Triangle))
            .iter()
            .filter_map(|element| match &element.kind {
                FixedElementKind::Shape(shape) if shape.stroke.is_some() => {
                    Some(match &shape.kind {
                        ShapeKind::Path { subpaths } => {
                            assert!(subpaths.iter().all(|subpath| subpath.closed));
                            subpaths.len()
                        }
                        _ => 0,
                    })
                }
                _ => None,
            })
            .collect();
    assert_eq!(stroked, [1, 0], "the box, then the line with its end");
}

/// The lid of a can shows the top of the gradient that runs down all of it.
#[test]
fn a_gradient_lies_on_the_shape_and_not_on_each_face() {
    let face = |top: f64, bottom: f64| [0.0, top, 1.0, bottom];
    const WHOLE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];
    let down = crate::ir::GradientFill {
        angle: 90.0,
        ..Default::default()
    };
    let part = |gradient: &crate::ir::GradientFill, top: f64, bottom: f64| {
        let (from, to) = shown_part(gradient, face(top, bottom), WHOLE, (300.0, 100.0)).unwrap();
        ((from * 1e6).round() / 1e6, (to * 1e6).round() / 1e6)
    };
    assert_eq!(part(&down, 0.0, 0.25), (0.0, 0.25));
    let half = crate::ir::GradientFill {
        window: Some((0.0, 0.5)),
        ..down.clone()
    };
    assert_eq!(part(&half, 0.5, 1.0), (0.25, 0.5));
    // A freeform's drawn in the lower half of its box.
    let lower = shown_part(&down, face(0.75, 1.0), face(0.5, 1.0), (300.0, 100.0));
    let (from, to) = lower.unwrap();
    assert!((from - 0.5).abs() < 1e-9 && (to - 1.0).abs() < 1e-9);
    let none: [f64; 4] = reach(&[]);
    assert_eq!(shown_part(&down, none, none, (300.0, 100.0)), None);
    assert_eq!(shown_part(&down, WHOLE, WHOLE, (0.0, 0.0)), None);
}

/// ECMA-376's own file swaps the top and the right of this one's.
#[test]
fn a_pie_holds_its_text_in_its_inscribed_box() {
    let rect = resolve_preset(&source("pie", &[])).text_rect.unwrap();
    let inset = 0.5 - 0.5_f64.sqrt() / 2.0;
    for (actual, expected) in [
        (rect.left, inset),
        (rect.top, inset),
        (rect.right, 1.0 - inset),
        (rect.bottom, 1.0 - inset),
    ] {
        assert!((actual - expected).abs() < 1e-3, "{rect:?}");
    }
}

#[test]
fn a_preset_without_a_text_rectangle_starts_its_text_at_the_corner() {
    for preset in ["line", "lineInv", "chartPlus", "chartStar", "chartX"] {
        let rect = resolve_preset(&source(preset, &[])).text_rect.unwrap();
        assert_eq!(
            (rect.left, rect.top, rect.right, rect.bottom),
            (0.0, 0.0, 0.0, 0.0),
            "{preset}"
        );
    }
}

/// The definitions stroke the cross first, under the box they then fill.
#[test]
fn a_charts_cross_is_painted_over_its_box() {
    for preset in ["chartPlus", "chartStar", "chartX"] {
        let tones: Vec<bool> = resolve_preset(&source(preset, &[]))
            .painted_paths
            .iter()
            .map(|path| path.paint.tone == PathTone::Unfilled)
            .collect();
        assert_eq!(tones, [false, true], "{preset}");
    }
}
