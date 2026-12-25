use super::*;

const FRAME: SceneFrame = SceneFrame {
    x: 260.0,
    y: 220.0,
    width: 200.0,
    height: 100.0,
    rotation_deg: 0.0,
    own_turn_deg: 0.0,
};

fn scene(xml: &str) -> Scene3d {
    let mut scene = Scene3d::default();
    let mut reader = Reader::from_str(xml);
    let theme = ThemeData::default();
    let color_map = ColorMapData::default();
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"scene3d" => {
                scene.read_scene(&mut reader);
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"sp3d" => {
                scene.read_solid(e);
                scene.read_solid_colors(&mut reader, &theme, &color_map);
            }
            Ok(Event::Empty(ref e)) if e.local_name().as_ref() == b"sp3d" => scene.read_solid(e),
            Ok(Event::Eof) | Err(_) => return scene,
            _ => {}
        }
    }
}

fn camera(preset: &str) -> Scene3d {
    scene(&format!(
        r#"<a:scene3d><a:camera prst="{preset}"/><a:lightRig rig="threePt" dir="t"/></a:scene3d>"#
    ))
}

fn corner(scene: &Scene3d, corner: Point, depth: f64) -> Point {
    let (x, y) = Projection::new(scene, &FRAME).see(corner, depth);
    (x - 360.0, 270.0 - y)
}

fn close(actual: Point, expected: Point) {
    // The corners were read off 288 dpi renderings of PowerPoint's PDFs.
    assert!(
        (actual.0 - expected.0).abs() < 1.0 && (actual.1 - expected.1).abs() < 1.0,
        "{actual:?} is not {expected:?}"
    );
}

/// Where PowerPoint puts the top left and top right corner of a 200 by 100
/// point rectangle, right and up from its centre.
#[test]
fn preset_cameras_put_the_corners_where_powerpoint_does() {
    for (preset, top_left, top_right) in [
        ("orthographicFront", (-100.0, 50.0), (100.0, 50.0)),
        ("isometricRightUp", (-71.0, 0.6), (71.0, 81.8)),
        ("isometricOffAxis1Right", (-90.0, 34.2), (90.0, 61.2)),
        ("perspectiveRelaxed", (-96.5, 31.0), (96.5, 31.0)),
    ] {
        let scene: Scene3d = camera(preset);
        close(corner(&scene, (-100.0, -50.0), 0.0), top_left);
        close(corner(&scene, (100.0, -50.0), 0.0), top_right);
    }
}

#[test]
fn oblique_and_legacy_cameras_shift_only_what_lies_behind() {
    for (preset, depth, behind) in [
        ("obliqueTopLeft", 36.0, (-107.6, 57.6)),
        ("legacyObliqueTopLeft", 36.0, (-112.7, 62.7)),
        ("legacyObliqueTop", 36.0, (-100.0, 68.0)),
        ("legacyPerspectiveTopRight", 288.0, (-14.3, 78.6)),
    ] {
        let scene: Scene3d = camera(preset);
        close(corner(&scene, (-100.0, -50.0), 0.0), (-100.0, 50.0));
        close(corner(&scene, (-100.0, -50.0), depth), behind);
    }
}

#[test]
fn a_stated_rotation_replaces_the_cameras_own() {
    let scene: Scene3d = scene(
        r#"<a:scene3d><a:camera prst="isometricRightUp"><a:rot lat="0" lon="0" rev="5400000"/></a:camera><a:lightRig rig="threePt" dir="t"><a:rot lat="0" lon="0" rev="1200000"/></a:lightRig></a:scene3d>"#,
    );
    assert!(scene.faces_viewer());
    assert_eq!(scene.flat_turn(), -90.0);
}

fn rectangle(fill: Color) -> FixedElement {
    let mut element: FixedElement = slide_path(vec![(
        vec![
            (260.0, 220.0),
            (460.0, 220.0),
            (460.0, 320.0),
            (260.0, 320.0),
        ],
        true,
    )])
    .unwrap();
    if let FixedElementKind::Shape(shape) = &mut element.kind {
        shape.kind = ShapeKind::Rectangle;
        shape.fill = Some(fill);
    }
    element
}

fn fills(elements: &[FixedElement]) -> Vec<Color> {
    elements
        .iter()
        .map(|element| match &element.kind {
            FixedElementKind::Shape(shape) => shape.fill.unwrap(),
            _ => panic!("expected a shape"),
        })
        .collect()
}

/// PowerPoint's isometric box: left side, top and front in view, the top
/// darkest of the three.
#[test]
fn an_extrusion_shows_its_sides_behind_the_front() {
    let scene: Scene3d = scene(
        r#"<x><a:scene3d><a:camera prst="isometricRightUp"/><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d extrusionH="457200"><a:extrusionClr><a:srgbClr val="C03020"/></a:extrusionClr></a:sp3d></x>"#,
    );
    let shown = show_scene(vec![rectangle(Color::new(0x50, 0x78, 0xA0))], &scene, FRAME);
    let colors: Vec<Color> = fills(&shown);
    assert_eq!(colors.len(), 5);
    let front: Color = colors[4];
    assert!(front.b > 0xA0 && front.b < 0xC0, "{front:?}");
    assert!(
        colors[..4]
            .iter()
            .any(|side| (0x70..0xA0).contains(&side.r) && side.g < 0x30),
        "no dark top: {colors:?}"
    );
}

#[test]
fn an_extrusion_without_a_colour_takes_the_lines_or_the_fills() {
    let scene: Scene3d = scene(
        r#"<x><a:scene3d><a:camera prst="isometricRightUp"/><a:lightRig rig="contrasting" dir="t"/></a:scene3d><a:sp3d extrusionH="457200"/></x>"#,
    );
    let plain: FixedElement = rectangle(Color::new(0, 0, 200));
    let side: Color = fills(&show_scene(vec![plain.clone()], &scene, FRAME))[0];
    assert!(side.b > 150 && side.r < 50, "{side:?}");
    let mut lined: FixedElement = plain;
    if let FixedElementKind::Shape(shape) = &mut lined.kind {
        shape.stroke = Some(BorderSide {
            width: 3.0,
            color: Color::new(200, 0, 0),
            style: BorderLineStyle::Solid,
            ..no_line()
        });
    }
    let side: Color = fills(&show_scene(vec![lined], &scene, FRAME))[0];
    assert!(side.r > 150 && side.b < 50, "{side:?}");
}

#[test]
fn a_shape_turned_edge_on_or_absurdly_deep_stays_finite() {
    for xml in [
        r#"<x><a:scene3d><a:camera prst="orthographicFront"><a:rot lat="5400000" lon="0" rev="0"/></a:camera></a:scene3d><a:sp3d extrusionH="99999999999999"/></x>"#,
        r#"<x><a:scene3d><a:camera prst="perspectiveFront" fov="0" zoom="0"/></a:scene3d><a:sp3d z="99999999999999" extrusionH="1"/></x>"#,
    ] {
        let shown = show_scene(vec![rectangle(Color::black())], &scene(xml), FRAME);
        assert!(shown.iter().all(|element| {
            [element.x, element.y, element.width, element.height]
                .iter()
                .all(|value| value.is_finite())
        }));
    }
}

fn front(xml: &str, fill: Color) -> Color {
    *fills(&show_scene(vec![rectangle(fill)], &scene(xml), FRAME))
        .last()
        .unwrap()
}

#[track_caller]
fn assert_color(actual: Color, expected: (u8, u8, u8)) {
    let near = |a: u8, b: u8| a.abs_diff(b) <= 9;
    assert!(
        near(actual.r, expected.0) && near(actual.g, expected.1) && near(actual.b, expected.2),
        "{actual:?} is not {expected:?}"
    );
}

const PALE: Color = Color {
    r: 0xA0,
    g: 0xC0,
    b: 0xE0,
};

/// The colours PowerPoint prints for a pale front: a rig keeps its place while
/// an ordinary camera goes round the shape, and follows a legacy camera.
#[test]
fn a_turned_front_is_lit_from_where_its_camera_leaves_the_lights() {
    for (camera, turn, rig, revolution, expected) in [
        (
            "orthographicFront",
            (0, 300, 0),
            "threePt",
            0,
            (0xA8, 0xCA, 0xEA),
        ),
        (
            "orthographicFront",
            (0, 225, 0),
            "twoPt",
            90,
            (0x2A, 0x31, 0x38),
        ),
        (
            "orthographicFront",
            (20, 330, 0),
            "threePt",
            120,
            (0xDB, 0xF9, 0xFF),
        ),
        (
            "legacyObliqueFront",
            (0, 300, 0),
            "twoPt",
            0,
            (0x3D, 0x48, 0x54),
        ),
        (
            "legacyObliqueBottomRight",
            (0, 10, 20),
            "threePt",
            0,
            (0xDF, 0xFF, 0xFF),
        ),
    ] {
        let (lat, lon, rev) = turn;
        let xml = format!(
            r#"<x><a:scene3d><a:camera prst="{camera}"><a:rot lat="{}" lon="{}" rev="{}"/></a:camera><a:lightRig rig="{rig}" dir="t"><a:rot lat="0" lon="0" rev="{}"/></a:lightRig></a:scene3d></x>"#,
            lat * 60_000,
            lon * 60_000,
            rev * 60_000,
            revolution * 60_000,
        );
        assert_color(front(&xml, PALE), expected);
    }
}

#[test]
fn a_material_changes_the_light() {
    let lit = |material: &str| {
        let xml = format!(
            r#"<x><a:scene3d><a:camera prst="orthographicFront"><a:rot lat="19800000" lon="0" rev="0"/></a:camera><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d prstMaterial="{material}"/></x>"#
        );
        front(&xml, Color::new(0x60, 0x60, 0x60)).r
    };
    assert_color(Color::new(lit("warmMatte"), 0, 0), (0x99, 0, 0));
    assert_eq!(lit("matte"), 100);
    assert!(lit("metal") > lit("plastic") && lit("plastic") > 0x99);
}

#[test]
fn translucent_powder_shows_what_lies_behind() {
    let powder = scene(r#"<x><a:sp3d prstMaterial="translucentPowder"/></x>"#);
    let shown = show_scene(vec![rectangle(PALE)], &powder, FRAME);
    match &shown[0].kind {
        FixedElementKind::Shape(shape) => assert_eq!(shape.opacity, Some(0.72)),
        other => panic!("a shape, got {other:?}"),
    }
}

/// A bevel is drawn with the finished shape, which then is not lit here.
#[test]
fn a_bevel_becomes_a_relief_only_where_the_shape_faces_the_viewer() {
    let solid = r#"<a:sp3d contourW="12700"><a:bevelT w="127000" prst="angle"/><a:contourClr><a:srgbClr val="804000"/></a:contourClr></a:sp3d>"#;
    let facing = scene(&format!("<x>{solid}</x>"));
    let relief = facing.relief().unwrap();
    let bevel = relief.bevel.unwrap();
    assert_eq!((bevel.width, bevel.height), (10.0, 6.0));
    assert_eq!(bevel.shape, BevelShape::Angle);
    assert_eq!(relief.contour, Some((1.0, [0x80, 0x40, 0])));
    let shown = show_scene(vec![rectangle(PALE)], &facing, FRAME);
    assert_eq!(fills(&shown), vec![PALE]);

    let turned = scene(&format!(
        r#"<x><a:scene3d><a:camera prst="isometricRightUp"/></a:scene3d>{solid}</x>"#
    ));
    assert!(turned.relief().is_none());
}

#[test]
fn a_wire_frame_draws_edges_and_no_faces() {
    let wires = |depth: i64| {
        let scene = scene(&format!(
            r#"<x><a:scene3d><a:camera prst="obliqueTopLeft"/><a:lightRig rig="twoPt" dir="t"/></a:scene3d><a:sp3d extrusionH="{depth}" prstMaterial="legacyWireframe"/></x>"#
        ));
        let shown = show_scene(vec![rectangle(PALE)], &scene, FRAME);
        assert_eq!(shown.len(), 1);
        match &shown[0].kind {
            FixedElementKind::Shape(Shape {
                kind: ShapeKind::Path { subpaths },
                fill: None,
                ..
            }) => subpaths.len(),
            kind => panic!("unexpected {kind:?}"),
        }
    };
    assert_eq!(wires(914_400), 6);
    assert_eq!(wires(0), 1);
}

/// A box of 200 by 50 points with one line of 20 pt text.
fn line(text: &str, alignment: Option<Alignment>) -> FixedElement {
    FixedElement {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 50.0,
        kind: FixedElementKind::TextBox(TextBoxData {
            content: vec![Block::Paragraph(Paragraph {
                style: ParagraphStyle {
                    alignment,
                    ..ParagraphStyle::default()
                },
                runs: vec![Run {
                    text: text.to_string(),
                    style: TextStyle {
                        font_size: Some(20.0),
                        ..TextStyle::default()
                    },
                    href: None,
                    footnote: None,
                    inline_box: None,
                }],
            })],
            padding: Insets::default(),
            vertical_align: TextBoxVerticalAlign::Top,
            fill: None,
            opacity: None,
            stroke: None,
            shape_kind: None,
            no_wrap: false,
            auto_fit: false,
            text_rotation_deg: None,
            shape_rotation_deg: None,
            powerpoint: None,
        }),
    }
}

fn letters(xml: &str) -> Option<Relief> {
    let element: FixedElement = line("Solid", None);
    let shown = show_text_scene(vec![element], &scene(xml), false)
        .elements
        .remove(0);
    let element = match shown.kind {
        FixedElementKind::Projected(projected) => projected.element,
        kind => FixedElement { kind, ..shown },
    };
    let FixedElementKind::TextBox(text_box) = element.kind else {
        panic!("no text box");
    };
    let Some(Block::Paragraph(paragraph)) = text_box.content.first() else {
        panic!("no paragraph");
    };
    let effects = paragraph.runs[0].style.effects.clone();
    effects.and_then(|effects| effects.relief)
}

#[test]
fn letters_are_solid_only_where_that_can_be_seen() {
    let camera = |lat: i64| {
        format!(
            r#"<a:scene3d><a:camera prst="orthographicFront"><a:rot lat="{}" lon="0" rev="0"/></a:camera><a:lightRig rig="threePt" dir="t"/></a:scene3d>"#,
            lat * 60_000
        )
    };
    let deep = r#"<a:sp3d extrusionH="127000"/>"#;
    let relief = letters(&format!("<x>{}{deep}</x>", camera(30))).unwrap();
    // Ten points back show five up; the letters are laid out before the
    // camera squeezes them to 0.87 of their height.
    let (x, y) = relief.depth.unwrap().shift;
    assert!(x.abs() < 0.01 && (y + 5.0 / 0.866).abs() < 0.05, "{x} {y}");
    assert!(letters(&format!("<x>{}{deep}</x>", camera(0))).is_none());
    assert!(letters(&format!("<x>{}</x>", camera(30))).is_none());
    let bevelled = letters(&format!("<x>{}<a:sp3d><a:bevelT/></a:sp3d></x>", camera(0)));
    assert!(bevelled.unwrap().bevel.is_some());
}

/// A rig that states no turn of its own is turned by the side it stands on.
#[test]
fn a_rig_stands_on_the_side_it_names() {
    let lit = |rig: &str| {
        let xml = format!(
            r#"<x><a:scene3d><a:camera prst="orthographicFront"><a:rot lat="0" lon="19800000" rev="0"/></a:camera><a:lightRig rig="harsh" {rig}</a:lightRig></a:scene3d></x>"#
        );
        front(&xml, PALE)
    };
    let turned = |degrees: i64| {
        lit(&format!(
            r#"dir="t"><a:rot lat="0" lon="0" rev="{}"/>"#,
            degrees * 60_000
        ))
    };
    assert_eq!(lit(r#"dir="r">"#), turned(90));
    assert_eq!(lit(r#"dir="bl">"#), turned(225));
    assert_eq!(lit(r#"dir="t">"#), turned(0));
    assert_eq!(
        lit(r#"dir="r"><a:rot lat="0" lon="0" rev="0"/>"#),
        turned(0)
    );
}

/// A shape with any thickness has no soft edge and no inner shadow; one that
/// only stands before a camera has both.
#[test]
fn a_solid_shape_loses_the_effects_on_its_front() {
    let softened = |solid: &str| {
        let mut effects = Effects {
            soft_edge: Some(5.0),
            ..Effects::default()
        };
        scene(&format!(
            r#"<x><a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="t"/></a:scene3d>{solid}</x>"#
        ))
        .limit(&mut effects);
        effects.soft_edge.is_some()
    };
    assert!(softened(""));
    assert!(softened(r#"<a:sp3d prstMaterial="matte"></a:sp3d>"#));
    assert!(!softened(r#"<a:sp3d><a:bevelT w="25400"/></a:sp3d>"#));
    assert!(!softened(r#"<a:sp3d extrusionH="50800"></a:sp3d>"#));
}

/// PowerPoint's sides start where the line round the shape ends, at sharp
/// corners, and a hole's inside it.
#[test]
fn sides_start_at_the_outer_edge_of_the_line() {
    let square = |half: f64| vec![(-half, -half), (half, -half), (half, half), (-half, half)];
    let mut hole = square(10.0);
    hole.reverse();
    let rings = [
        (square(20.0), true),
        (square(10.0), true),
        (hole, true),
        (square(5.0), false),
    ];
    // The middle two lie on each other, and neither goes round the other's
    // corner twice over.
    let grown = grown_rings(rings[..2].to_vec(), 2.0);
    assert_eq!(grown[0].0, square(22.0));
    assert_eq!(grown[1].0, square(8.0));
    let turned = grown_rings(vec![rings[0].clone(), rings[2].clone()], 2.0);
    let mut inner = square(8.0);
    inner.reverse();
    assert_eq!(turned[1].0, inner);
    assert_eq!(grown_rings(vec![rings[3].clone()], 2.0)[0].0, square(5.0));
    // An eighth-turn corner reaches 1/sin 22.5 degrees out.
    let sharp = grown_rings(
        vec![(vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], true)],
        0.5,
    );
    assert!((sharp[0].0[0].0 + 0.5 / 22.5_f64.to_radians().tan()).abs() < 1e-9);
    for odd in [
        vec![],
        vec![(0.0, 0.0)],
        vec![(1.0, 1.0); 5],
        vec![(0.0, 0.0), (10.0, 0.0), (0.0, 0.0), (10.0, 0.0)],
    ] {
        let out = grown_rings(vec![(odd, true)], 3.0);
        assert!(out[0].0.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
    }
}

/// An oblique camera has every side equally far away; those it sees must cover
/// those it does not.
#[test]
fn sides_facing_away_are_painted_first() {
    let shape = rectangle(Color::new(200, 200, 200));
    let scene = scene(
        r#"<x><a:scene3d><a:camera prst="obliqueTopLeft"/><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d extrusionH="1828800"/></x>"#,
    );
    let projection = Projection::new(&scene, &FRAME);
    let faces = side_faces(std::slice::from_ref(&shape), &scene, &projection);
    assert_eq!(faces.len(), 4);
    let middle = (shape.x + shape.width / 2.0, shape.y + shape.height / 2.0);
    let seen: Vec<bool> = faces
        .iter()
        .map(|face| {
            // The top and the left reach out beyond the front.
            let centre = (face.x + face.width / 2.0, face.y + face.height / 2.0);
            centre.0 < middle.0 && face.width < face.height
                || centre.1 < middle.1 && face.width > face.height
        })
        .collect();
    assert_eq!(seen, [false, false, true, true]);
}

/// A diagram's quick style may look at the whole of it from the side: its
/// shapes stay in one plane, turned ones too.
#[test]
fn a_diagrams_style_turns_it_as_a_whole() {
    let style = |camera: &str| {
        format!(
            r#"<dgm:styleDef xmlns:dgm="d" xmlns:a="a"><dgm:scene3d><a:camera prst="{camera}"/><a:lightRig rig="threePt" dir="t"/></dgm:scene3d><dgm:styleLbl name="node0"><dgm:scene3d><a:camera prst="isometricLeftDown"/></dgm:scene3d></dgm:styleLbl></dgm:styleDef>"#
        )
    };
    let size = (600.0, 400.0);
    assert!(DiagramView::read(&style("orthographicFront"), size).is_none());
    assert!(DiagramView::read("<broken", size).is_none());
    let view = DiagramView::read(&style("isometricRightUp"), size).unwrap();

    let shown = |x: f64, own_turn_deg: f64| -> FixedElement {
        let mut shape = rectangle(PALE);
        (shape.x, shape.y, shape.width, shape.height) = (x, 150.0, 100.0, 100.0);
        let frame = SceneFrame {
            own_turn_deg,
            ..view.frame
        };
        let scene = Scene3d::default().seen_as(&view.scene);
        show_scene(vec![shape], &scene, frame).remove(0)
    };
    // Straight above one another on the screen's slope, not each about itself.
    let (left, right) = (shown(0.0, 0.0), shown(500.0, 0.0));
    assert!((left.y - right.y).abs() > 100.0, "{} {}", left.y, right.y);
    assert!((left.width - right.width).abs() < 1e-6);
    // A square turned a quarter covers the same place.
    let turned = shown(0.0, 90.0);
    assert!((turned.x - left.x).abs() < 1e-6 && (turned.height - left.height).abs() < 1e-6);
    assert!(shown(0.0, 45.0).width > left.width + 10.0);
}

/// The text of a wide bar stands where the camera puts the text, not where a
/// view that bends about the bar's middle would.
#[test]
fn text_at_one_end_of_a_bar_is_seen_there() {
    let middle = |text: &str, alignment| text_middle(&line(text, Some(alignment)));
    assert_eq!(middle("ten chars.", Alignment::Left), -50.0);
    assert_eq!(middle("ten chars.", Alignment::Right), 50.0);
    assert_eq!(middle("ten chars.", Alignment::Center), 0.0);
    assert_eq!(middle(&"ten chars.".repeat(9), Alignment::Left), 0.0);
    assert_eq!(text_middle(&rectangle(PALE)), 0.0);
}
