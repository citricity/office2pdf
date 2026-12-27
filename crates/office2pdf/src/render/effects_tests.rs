use super::*;
use crate::ir::{Color, Document, FixedElement, FixedElementKind, FixedPage, Page as IrPage};
use crate::ir::{EffectedElement, Metadata, PageSize, Shape, ShapeKind, StyleSheet};

fn pose(distance: f64, direction_deg: f64) -> EffectPose {
    EffectPose {
        distance,
        direction_deg,
        scale: (1.0, 1.0),
        skew_deg: (0.0, 0.0),
        anchor: (0.5, 1.0),
        turns_with_shape: true,
    }
}

fn shadow(blur_radius: f64, pose: EffectPose) -> Effects {
    Effects {
        outer_shadow: Some(EffectShadow {
            blur_radius,
            color: [0, 0, 0],
            opacity: 1.0,
            pose,
        }),
        ..Effects::default()
    }
}

/// The boxes of the pictures drawn for a red rectangle of 100 by 60 points at
/// (200, 100): left, top, right and bottom.
fn drawn(effects: Effects, rotation_deg: f64) -> Vec<Bounds> {
    let rectangle = Shape {
        kind: ShapeKind::Rectangle,
        fill: Some(Color::new(255, 0, 0)),
        gradient_fill: None,
        pattern_fill: None,
        stroke: None,
        rotation_deg: Some(rotation_deg).filter(|turn| *turn != 0.0),
        opacity: None,
        stroke_opacity: None,
        stroke_gradient: None,
        shadow: None,
    };
    let element = |x, y, kind| FixedElement {
        x,
        y,
        width: 100.0,
        height: 60.0,
        kind,
    };
    let effected = EffectedElement {
        body: vec![element(0.0, 0.0, FixedElementKind::Shape(rectangle))],
        text: Vec::new(),
        text_casts: false,
        effects,
        rotation_deg,
    };
    let document = Document {
        metadata: Metadata::default(),
        pages: vec![IrPage::Fixed(FixedPage {
            size: PageSize {
                width: 500.0,
                height: 300.0,
            },
            elements: vec![element(
                200.0,
                100.0,
                FixedElementKind::Effected(Box::new(effected)),
            )],
            background_color: None,
            background_gradient: None,
            links: Vec::new(),
        })],
        styles: StyleSheet::default(),
    };
    let source = crate::render::typst_gen::generate_typst(&document)
        .unwrap()
        .source;
    crate::render::pdf::compiled_image_boxes(&source, &[], 0)
        .unwrap()
        .iter()
        .map(|picture| {
            picture.corners.iter().fold(
                [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
                |[left, top, right, bottom], (x, y)| {
                    [left.min(*x), top.min(*y), right.max(*x), bottom.max(*y)]
                },
            )
        })
        .collect()
}

fn close(actual: Bounds, expected: Bounds) {
    for (actual_side, side) in actual.iter().zip(expected) {
        assert!(
            (actual_side - side).abs() < 1.2,
            "{actual:?} is not {expected:?}"
        );
    }
}

/// PowerPoint's shadow reaches its blur radius past the shape, no further.
#[test]
fn a_shadow_reaches_its_blur_radius() {
    let boxes = drawn(shadow(12.0, pose(10.0, 0.0)), 0.0);
    assert_eq!(boxes.len(), 1);
    close(boxes[0], [198.0, 88.0, 322.0, 172.0]);
}

#[test]
fn a_scaled_shadow_grows_away_from_its_anchor() {
    let mut pose = pose(0.0, 0.0);
    pose.scale = (1.5, 0.5);
    pose.anchor = (0.0, 1.0);
    close(
        drawn(shadow(0.0, pose), 0.0)[0],
        [200.0, 130.0, 350.0, 160.0],
    );
}

#[test]
fn a_skew_leans_a_shadow_over_its_anchor() {
    let mut pose = pose(0.0, 0.0);
    pose.skew_deg = (45.0, 0.0);
    // Its top leans 60 points to the left, the bottom stays.
    close(
        drawn(shadow(0.0, pose), 0.0)[0],
        [140.0, 100.0, 300.0, 160.0],
    );
}

#[test]
fn only_a_shadow_that_turns_with_the_shape_moves_in_its_axes() {
    let mut own = pose(20.0, 0.0);
    let turned: Bounds = drawn(shadow(0.0, own), 90.0)[0];
    own.turns_with_shape = false;
    let fixed: Bounds = drawn(shadow(0.0, own), 90.0)[0];
    // Turned a quarter, the shape stands at (220, 80) to (280, 180).
    close(turned, [220.0, 100.0, 280.0, 200.0]);
    close(fixed, [240.0, 80.0, 300.0, 180.0]);
}

#[test]
fn a_reflection_hangs_from_the_foot_of_the_shape() {
    let mut pose = pose(4.0, 90.0);
    pose.scale = (1.0, -1.0);
    let effects = Effects {
        reflection: Some(Reflection {
            blur_radius: 0.0,
            start: (0.5, 0.0),
            end: (0.0, 1.0),
            pose,
        }),
        ..Effects::default()
    };
    close(drawn(effects, 0.0)[0], [200.0, 164.0, 300.0, 224.0]);
}

#[test]
fn a_soft_edge_stays_inside_the_shape_and_an_inner_shadow_too() {
    let effects = Effects {
        soft_edge: Some(10.0),
        inner_shadow: Some(EffectShadow {
            blur_radius: 6.0,
            color: [0, 0, 0],
            opacity: 1.0,
            pose: pose(3.0, 45.0),
        }),
        ..Effects::default()
    };
    let boxes = drawn(effects, 0.0);
    assert_eq!(boxes.len(), 2);
    for found in boxes {
        close(found, [200.0, 100.0, 300.0, 160.0]);
    }
}

#[test]
fn a_glow_lies_around_the_shape() {
    let effects = Effects {
        glow: Some(Glow {
            radius: 15.0,
            color: [0, 255, 0],
            opacity: 0.4,
        }),
        ..Effects::default()
    };
    close(drawn(effects, 0.0)[0], [185.0, 85.0, 315.0, 175.0]);
}

/// An inner shadow lies on the side `dir` leads to.
#[test]
fn an_inner_shadow_darkens_the_side_it_points_to() {
    let mut frame = Frame::hard(Size::new(Abs::pt(40.0), Abs::pt(40.0)));
    frame.push(
        Point::zero(),
        FrameItem::Shape(
            typst::visualize::Geometry::Rect(Size::splat(Abs::pt(40.0)))
                .filled(Paint::Solid(typst::visualize::Color::WHITE)),
            Span::detached(),
        ),
    );
    let shadow = EffectShadow {
        blur_radius: 0.0,
        color: [0, 0, 0],
        opacity: 1.0,
        pose: pose(10.0, 0.0),
    };
    let (drawn, grid) = sink(
        &[(&frame, Transform::identity())],
        Transform::identity(),
        &shadow,
    )
    .unwrap();
    let alpha = |x: f64| {
        let place = |at: f64, from: f64| ((at - from) * grid.scale) as u32;
        let column: u32 = place(x, grid.left);
        drawn.pixel(column, place(20.0, grid.top)).unwrap().alpha()
    };
    assert_eq!((alpha(5.0), alpha(20.0), alpha(35.0)), (0, 0, 255));
}

#[test]
fn a_marker_that_is_no_effect_is_left_alone() {
    let source = "#metadata(\"o2p-effects|nonsense\")#box(clip: true, width: 9pt, height: 9pt)[#metadata(\"o2p-effects|nonsense\")x]";
    let runs = crate::render::pdf::compiled_text_runs(source, 0).unwrap();
    assert_eq!(runs.len(), 1);
}

/// The lengths of a run's effects follow the size of its type.
#[test]
fn text_effects_grow_with_the_type() {
    for (size, share) in [(8.0, 0.219), (18.0, 0.375), (36.0, 0.606), (72.0, 0.981)] {
        assert!((length_share(size) - share).abs() < 0.015, "{size}");
    }
}

/// Text with a gradient stands in a frame of its own by the time its effects
/// are drawn, beside the marker of its run.
#[test]
fn text_with_a_gradient_has_its_effects_too() {
    let effects = serde_json::to_string(&shadow(0.0, pose(5.0, 90.0))).unwrap();
    let shadows = |fill: &str| {
        let source = format!(
            "#metadata({:?})#text(fill: {fill}, size: 40pt)[ab]#metadata({:?})#text(fill: {fill})[cd]",
            format!("{TEXT_EFFECTS_MARKER}{effects}"),
            TEXT_EFFECTS_MARKER,
        );
        crate::render::pdf::compiled_image_boxes(&source, &[], 0)
            .unwrap()
            .len()
    };
    assert_eq!(shadows("red"), 1);
    assert_eq!(shadows("gradient.linear(red, blue)"), 1);
}

/// The shadow of a glow is as strong as the glow.
#[test]
fn a_glow_casts_a_shadow_of_its_own_strength() {
    let mut frame = Frame::hard(Size::splat(Abs::pt(100.0)));
    frame.push(
        Point::splat(Abs::pt(30.0)),
        FrameItem::Shape(
            typst::visualize::Geometry::Rect(Size::splat(Abs::pt(40.0)))
                .filled(Paint::Solid(typst::visualize::Color::BLACK)),
            Span::detached(),
        ),
    );
    let mut effects = shadow(0.0, pose(0.0, 0.0));
    effects.glow = Some(Glow {
        radius: 20.0,
        color: [255, 0, 0],
        opacity: 0.4,
    });
    let cast_shadow = effects.outer_shadow.unwrap();
    let frames = [(&frame, Transform::identity())];
    let (pixels, grid) = cast(&frames, Transform::identity(), &cast_shadow, &effects).unwrap();
    let alpha = |x: f64| {
        let at = |place: f64, from: f64| ((place - from) * grid.scale) as u32;
        let pixel = pixels.pixel(at(x, grid.left), at(50.0, grid.top)).unwrap();
        f64::from(pixel.alpha()) / 255.0
    };
    assert!((alpha(50.0) - 1.0).abs() < 0.02);
    assert!((alpha(72.0) - 0.4).abs() < 0.03, "{}", alpha(72.0));
    assert!(alpha(89.0) < 0.03);
}

#[test]
fn clear_samples_take_the_colour_beside_them() {
    let mut samples = vec![0; 5 * 3 * 4];
    let ink = (5 + 1) * 4;
    samples[ink..ink + 4].copy_from_slice(&[10, 20, 30, 40]);
    spread_colors(&mut samples, 5);
    for (index, pixel) in samples.as_chunks::<4>().0.iter().enumerate() {
        let alpha = if index == 6 { 40 } else { 0 };
        assert_eq!(*pixel, [10, 20, 30, alpha]);
    }
}

/// What lies behind a shape shows through its bevel, not the shape again.
#[test]
fn a_bevelled_shape_that_shows_through_is_painted_once() {
    let painted = |alpha: u8| -> usize {
        let paint = typst::visualize::Color::from_u8(0, 0, 200, alpha);
        let mut inside = Frame::hard(Size::splat(Abs::pt(40.0)));
        inside.push(
            Point::zero(),
            FrameItem::Shape(
                typst::visualize::Geometry::Rect(Size::splat(Abs::pt(40.0)))
                    .filled(Paint::Solid(paint)),
                Span::detached(),
            ),
        );
        let mut body = GroupItem::new(inside);
        body.clip = Some(typst::visualize::Curve::rect(Size::splat(Abs::pt(40.0))));
        let mut frame = Frame::hard(Size::splat(Abs::pt(40.0)));
        frame.push(Point::zero(), FrameItem::Group(body));
        let relief = crate::ir::Relief {
            lighting: crate::ir::Lighting {
                ambient: 1.0,
                lights: Vec::new(),
                viewer: [0.0, 0.0, 1.0],
                material: crate::ir::Material::default(),
            },
            bevel: None,
            depth: None,
            contour: None,
        };
        let shape = ShapeEffects {
            effects: Effects {
                relief: Some(relief),
                ..Effects::default()
            },
            rotation_deg: 0.0,
            centre: (20.0, 20.0),
            text_casts: false,
        };
        draw_around(&mut frame, &shape);
        frame.items().count()
    };
    assert_eq!((painted(255), painted(180)), (2, 1));
}
