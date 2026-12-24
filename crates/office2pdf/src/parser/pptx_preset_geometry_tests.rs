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
