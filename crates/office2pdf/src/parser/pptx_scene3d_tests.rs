use super::*;

const FRAME: SceneFrame = SceneFrame {
    x: 260.0,
    y: 220.0,
    width: 200.0,
    height: 100.0,
    rotation_deg: 0.0,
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
