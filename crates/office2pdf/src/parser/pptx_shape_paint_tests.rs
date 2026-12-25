//! How shapes, lines and backgrounds are painted, each case read off a
//! PowerPoint export of the same markup.

use super::theme_tests::build_test_pptx_with_layout_master;
use super::*;
use crate::ir::{GlyphFill, GradientPathShape, LineEnd, LineEndKind, ProjectionPivot};

const XFRM: &str =
    r#"<a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="2540000" cy="1270000"/></a:xfrm>"#;
const RECT: &str = r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#;
const BLUE: &str = r#"<a:solidFill><a:srgbClr val="0000FF"/></a:solidFill>"#;

fn sp(attributes: &str, properties: &str, body: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="s"{attributes}/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{properties}</p:spPr>{body}</p:sp>"#
    )
}

fn text(body_pr: &str, run_pr: &str) -> String {
    format!(
        r#"<p:txBody>{body_pr}<a:p><a:r><a:rPr lang="en-US">{run_pr}</a:rPr><a:t>AB</a:t></a:r></a:p></p:txBody>"#
    )
}

fn parse(data: &[u8]) -> FixedPage {
    let (document, _warnings) = PptxParser.parse(data, &ConvertOptions::default()).unwrap();
    first_fixed_page(&document).clone()
}

fn page(shapes: &[String]) -> FixedPage {
    parse(&build_test_pptx(
        SLIDE_CX,
        SLIDE_CY,
        &[make_slide_xml(shapes)],
    ))
}

fn page_with_background(background: &str) -> FixedPage {
    parse(&build_test_pptx(
        SLIDE_CX,
        SLIDE_CY,
        &[make_slide_xml_with_bg(background, &[])],
    ))
}

fn stroke_width(line: &str) -> f64 {
    let shape = sp("", &format!("{XFRM}{RECT}{BLUE}{line}"), "");
    let page = page(&[shape]);
    get_shape(&page.elements[0]).stroke.as_ref().unwrap().width
}

#[test]
fn a_line_without_a_width_is_three_quarters_of_a_point() {
    assert_eq!(stroke_width(&format!("<a:ln>{BLUE}</a:ln>")), 0.75);
}

#[test]
fn a_line_of_no_width_is_still_a_hairline() {
    assert_eq!(stroke_width(&format!(r#"<a:ln w="0">{BLUE}</a:ln>"#)), 0.14);
}

#[test]
fn hidden_objects_and_hidden_groups_are_left_out() {
    let shown = sp("", &format!("{XFRM}{RECT}{BLUE}"), "");
    let hidden = sp(r#" hidden="1""#, &format!("{XFRM}{RECT}{BLUE}"), "");
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="g" hidden="true"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shown}</p:grpSp>"#
    );
    assert_eq!(page(&[hidden, group, shown]).elements.len(), 1);
}

#[test]
fn a_translucent_background_lies_over_white() {
    let page = page_with_background(
        r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="FF0000"><a:alpha val="25000"/></a:srgbClr></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#,
    );
    assert_eq!(page.background_color, Some(Color::new(255, 191, 191)));
}

#[test]
fn a_path_gradient_keeps_its_focus_and_its_bounds() {
    let page = page_with_background(
        r#"<p:bg><p:bgPr><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:path path="circle"><a:fillToRect r="100000" b="100000"/></a:path><a:tileRect l="-100000" t="-100000"/></a:gradFill><a:effectLst/></p:bgPr></p:bg>"#,
    );
    let path = page.background_gradient.unwrap().path.unwrap();
    assert_eq!(path.shape, GradientPathShape::Circle);
    assert_eq!(path.focus, [0.0; 4]);
    assert_eq!(path.bounds, [-1.0, -1.0, 1.0, 1.0]);
}

/// `a:uFill` colours the underline, not the text over it.
#[test]
fn an_underlines_fill_leaves_the_text_alone() {
    let run = r#"<a:solidFill><a:srgbClr val="00FF00"/></a:solidFill><a:uFill><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:uFill>"#;
    let page = page(&[sp("", &format!("{XFRM}{RECT}"), &text("<a:bodyPr/>", run))]);
    let Block::Paragraph(paragraph) = &text_box_blocks(&page.elements[0])[0] else {
        panic!("expected a paragraph");
    };
    assert_eq!(paragraph.runs[0].style.color, Some(Color::new(0, 255, 0)));
}

#[test]
fn an_upside_down_flip_turns_the_text_half_round() {
    for (flip, turn) in [(r#"flipV="1""#, Some(180.0)), (r#"flipH="1""#, None)] {
        let xfrm = XFRM.replace("<a:xfrm>", &format!("<a:xfrm {flip}>"));
        let page = page(&[sp("", &format!("{xfrm}{RECT}"), &text("<a:bodyPr/>", ""))]);
        assert_eq!(text_box_data(&page.elements[0]).shape_rotation_deg, turn);
    }
}

#[test]
fn a_line_end_keeps_its_type_and_size() {
    let line = format!(
        r#"{XFRM}<a:prstGeom prst="line"><a:avLst/></a:prstGeom><a:ln w="12700">{BLUE}<a:headEnd type="oval" w="sm" len="lg"/><a:tailEnd type="stealth"/></a:ln>"#
    );
    let page = page(&[sp("", &line, "")]);
    let ShapeKind::Line {
        head_end, tail_end, ..
    } = &get_shape(&page.elements[0]).kind
    else {
        panic!("expected a line");
    };
    let end = |kind, width, length| {
        ArrowHead::Sized(LineEnd {
            kind,
            width,
            length,
        })
    };
    assert_eq!(*head_end, end(LineEndKind::Oval, 2, 5));
    assert_eq!(*tail_end, end(LineEndKind::Stealth, 3, 3));
}

fn layered(slide_attribute: &str, layout_attribute: &str) -> usize {
    let part = |root: &str, attribute: &str| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><p:{root} xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"{attribute}><p:cSld><p:spTree>{}</p:spTree></p:cSld></p:{root}>"#,
            sp("", &format!("{XFRM}{RECT}{BLUE}"), "")
        )
    };
    parse(&build_test_pptx_with_layout_master(
        SLIDE_CX,
        SLIDE_CY,
        &part("sld", slide_attribute),
        &part("sldLayout", layout_attribute),
        &part("sldMaster", ""),
    ))
    .elements
    .len()
}

#[test]
fn a_part_can_turn_off_the_shapes_behind_it() {
    let off = r#" showMasterSp="0""#;
    assert_eq!(layered("", ""), 3);
    assert_eq!(layered("", off), 2);
    assert_eq!(layered(off, ""), 1);
    assert_eq!(layered(r#" showMasterSp="1""#, ""), 3);
}

fn scene(camera: &str) -> String {
    format!(
        r#"<a:scene3d><a:camera prst="{camera}</a:camera><a:lightRig rig="contrasting" dir="t"/></a:scene3d>"#
    )
}

/// A camera that only revolves turns the shape and its text together, on top
/// of the shape's own turn.
#[test]
fn a_revolving_camera_turns_shape_and_text() {
    let camera = scene(r#"orthographicFront"><a:rot lat="0" lon="0" rev="5400000"/>"#);
    let xfrm = XFRM.replace("<a:xfrm>", r#"<a:xfrm rot="1800000">"#);
    let page = page(&[sp(
        "",
        &format!("{xfrm}{RECT}{BLUE}{camera}"),
        &text("<a:bodyPr/>", ""),
    )]);
    let turn = page
        .elements
        .iter()
        .find_map(|element| match &element.kind {
            FixedElementKind::TextBox(text_box) => text_box.shape_rotation_deg,
            _ => None,
        });
    assert_eq!(turn, Some(300.0));
}

#[test]
fn a_tilting_camera_projects_shape_and_text() {
    let camera = scene(r#"orthographicFront"><a:rot lat="0" lon="3600000" rev="0"/>"#);
    let page = page(&[sp(
        "",
        &format!("{XFRM}{RECT}{BLUE}{camera}"),
        &text("<a:bodyPr/>", ""),
    )]);
    assert_eq!(page.elements.len(), 2);
    // 200pt across seen at 60 degrees is 100pt across.
    assert!((page.elements[0].width - 100.0).abs() < 1e-6);
    let FixedElementKind::Projected(projected) = &page.elements[1].kind else {
        panic!("expected projected text");
    };
    assert_eq!(projected.pivot, ProjectionPivot::Frame);
    assert!((projected.matrix[0] - 0.5).abs() < 1e-6);
}

/// The body's own camera leaves the shape as it was.
#[test]
fn a_text_camera_turns_the_text_alone() {
    let camera = scene(r#"orthographicFront"><a:rot lat="0" lon="0" rev="5400000"/>"#);
    let page = page(&[sp(
        "",
        &format!("{XFRM}{RECT}{BLUE}"),
        &text(&format!("<a:bodyPr>{camera}</a:bodyPr>"), ""),
    )]);
    let shape = get_shape(&page.elements[0]);
    assert_eq!((shape.rotation_deg, page.elements[0].width), (None, 200.0));
    let FixedElementKind::Projected(projected) = &page.elements[1].kind else {
        panic!("expected projected text");
    };
    assert_eq!(projected.pivot, ProjectionPivot::Text);
    // A quarter turn anticlockwise: right becomes up.
    assert!((projected.matrix[2] + 1.0).abs() < 1e-6);
}

#[test]
fn a_bodys_rotation_turns_the_text_within_the_shape() {
    let xfrm = XFRM.replace("<a:xfrm>", r#"<a:xfrm rot="1800000">"#);
    let page = page(&[sp(
        "",
        &format!("{xfrm}{RECT}{BLUE}"),
        &text(r#"<a:bodyPr rot="720000"/>"#, ""),
    )]);
    assert_eq!(get_shape(&page.elements[0]).rotation_deg, Some(30.0));
    assert_eq!(
        text_box_data(&page.elements[1]).shape_rotation_deg,
        Some(42.0)
    );
}

#[test]
fn a_warp_keeps_its_name_and_adjustments() {
    let body = r#"<a:bodyPr><a:prstTxWarp prst="textArchUp"><a:avLst><a:gd name="adj" fmla="val 9798606"/></a:avLst></a:prstTxWarp></a:bodyPr>"#;
    let shape = |body: &str| {
        let shape = sp("", &format!("{XFRM}{RECT}{BLUE}"), &text(body, ""));
        page(&[shape]).elements
    };
    let elements = shape(body);
    let FixedElementKind::Warped(warped) = &elements[1].kind else {
        panic!("expected warped text");
    };
    assert_eq!(warped.preset, "textArchUp");
    assert_eq!(warped.adjustments, vec![("adj".to_string(), 9_798_606.0)]);
    // The shape itself is not bent.
    assert!(matches!(elements[0].kind, FixedElementKind::Shape(_)));

    let plain = shape(r#"<a:bodyPr><a:prstTxWarp prst="textNoShape"/></a:bodyPr>"#);
    assert!(
        !plain
            .iter()
            .any(|element| matches!(element.kind, FixedElementKind::Warped(_)))
    );
}

#[test]
fn a_runs_gradient_and_outline_are_kept() {
    let shape = |properties: &str| {
        let shape = sp(
            "",
            &format!("{XFRM}{RECT}"),
            &format!(
                r#"<p:txBody><a:bodyPr/><a:p><a:r><a:rPr>{properties}</a:rPr><a:t>x</a:t></a:r></a:p></p:txBody>"#
            ),
        );
        let page = page(&[shape]);
        let text = text_box_data(page.elements.last().unwrap());
        let Block::Paragraph(paragraph) = &text.content[0] else {
            panic!("expected a paragraph");
        };
        paragraph.runs[0].style.clone()
    };
    let red = r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
    let blue = r#"<a:solidFill><a:srgbClr val="0000FF"/></a:solidFill>"#;

    // The outline's colour is not the text's.
    let style = shape(&format!(r#"<a:ln w="12700">{red}</a:ln>{blue}"#));
    assert_eq!(style.color, Some(Color::new(0, 0, 255)));
    let outline = style.glyph_outline.unwrap();
    assert_eq!((outline.width, outline.color), (1.0, Color::new(255, 0, 0)));

    let style = shape(&format!(r#"<a:ln w="12700">{red}</a:ln><a:noFill/>"#));
    assert_eq!(style.glyph_fill.as_deref(), Some(&GlyphFill::Hollow));

    let style = shape(
        r#"<a:ln/><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill>"#,
    );
    assert!(style.glyph_outline.is_none());
    assert!(matches!(
        style.glyph_fill.as_deref(),
        Some(GlyphFill::Gradient(gradient)) if gradient.angle == 90.0 && gradient.stops.len() == 2
    ));
}

/// A body's scene turns about its text, bulleted or not.
#[test]
fn a_bulleted_body_turns_about_the_middle_of_its_text() {
    let body = |bullet: &str| {
        let paragraph = format!(
            r#"<a:p><a:pPr marL="342900" indent="-342900">{bullet}</a:pPr><a:r><a:rPr sz="2000"/><a:t>HE</a:t></a:r></a:p>"#
        );
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="a"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="3810000" cy="3810000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr><a:scene3d><a:camera prst="orthographicFront"><a:rot lat="3600000" lon="0" rev="0"/></a:camera><a:lightRig rig="threePt" dir="t"/></a:scene3d></a:bodyPr>{}</p:txBody></p:sp>"#,
            paragraph.repeat(3)
        )
    };
    let top = |bullet: &str| {
        let deck = build_test_pptx(SLIDE_CX, SLIDE_CY, &[make_slide_xml(&[body(bullet)])]);
        let (document, _warnings) = PptxParser.parse(&deck, &ConvertOptions::default()).unwrap();
        let output = crate::render::typst_gen::generate_typst(&document).unwrap();
        let runs = crate::render::pdf::compiled_text_runs(&output.source, 0).unwrap();
        runs.iter()
            .filter(|run| run.text == "HE")
            .map(|run| run.baseline_pt)
            .fold(f64::INFINITY, f64::min)
    };
    let plain: f64 = top("");
    let bulleted: f64 = top(r#"<a:buChar char="-"/>"#);
    assert!((plain - bulleted).abs() < 2.0, "{plain} {bulleted}");
}

/// The camera turns the finished drawing, with a gradient that keeps to the
/// page when the shape itself is turned.
#[test]
fn a_revolving_camera_turns_a_gradient_that_keeps_to_the_page() {
    let gradient = |xfrm: &str, camera: &str| {
        let fill = r#"<a:gradFill rotWithShape="0"><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFF00"/></a:gs><a:gs pos="100000"><a:srgbClr val="00B0F0"/></a:gs></a:gsLst><a:lin ang="0" scaled="0"/></a:gradFill>"#;
        let page = page(&[sp("", &format!("{xfrm}{RECT}{fill}{camera}"), "")]);
        let shape = get_shape(&page.elements[0]);
        let angle = shape.gradient_fill.as_ref().expect("a gradient").angle;
        (shape.rotation_deg, angle)
    };
    let camera = scene(r#"orthographicFront"><a:rot lat="0" lon="0" rev="5400000"/>"#);
    assert_eq!(gradient(XFRM, &camera), (Some(270.0), 0.0));
    let turned = XFRM.replace("<a:xfrm>", r#"<a:xfrm rot="5400000">"#);
    assert_eq!(gradient(&turned, ""), (Some(90.0), 270.0));
}

/// A gradient that keeps to the page runs over what the turned outline
/// reaches. A freeform's is laid on what is drawn, however little of the box.
#[test]
fn a_turned_freeforms_gradient_runs_over_what_is_drawn() {
    let window = |geometry: &str| {
        let fill = r#"<a:gradFill rotWithShape="0"><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFF00"/></a:gs><a:gs pos="100000"><a:srgbClr val="00B0F0"/></a:gs></a:gsLst><a:lin ang="0" scaled="0"/></a:gradFill>"#;
        let xfrm = XFRM.replace("<a:xfrm>", r#"<a:xfrm rot="5400000">"#);
        let page = page(&[sp("", &format!("{xfrm}{geometry}{fill}"), "")]);
        let shape = get_shape(&page.elements[0]);
        shape.gradient_fill.as_ref().expect("a gradient").window
    };
    let half = r#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="10" y="5"/></a:lnTo><a:lnTo><a:pt x="0" y="5"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#;
    let near = |window: Option<(f64, f64)>| {
        let (from, to) = window.unwrap_or((0.0, 1.0));
        from.abs() < 1e-6 && (to - 1.0).abs() < 1e-6
    };
    assert!(near(window(RECT)));
    assert!(near(window(half)));
    assert!(!near(window(&RECT.replace("rect", "wave"))));
}

/// A freeform that is a mere line in a box with height has no box of its own
/// for its gradient to lie on.
#[test]
fn a_flat_freeforms_gradient_line_shows_both_its_colours() {
    let paint = r#"<a:gradFill rotWithShape="0"><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFF00"/></a:gs><a:gs pos="100000"><a:srgbClr val="00B0F0"/></a:gs></a:gsLst><a:lin ang="0" scaled="0"/></a:gradFill>"#;
    let flat = r#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="5"/></a:moveTo><a:lnTo><a:pt x="5" y="5"/></a:lnTo><a:lnTo><a:pt x="10" y="5"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#;
    let xfrm = XFRM.replace("<a:xfrm>", r#"<a:xfrm rot="1800000">"#);
    let page = page(&[sp(
        "",
        &format!(r#"{xfrm}{flat}{paint}<a:ln w="38100">{paint}</a:ln>"#),
        "",
    )]);
    let shape = get_shape(&page.elements[0]);
    let gradient = shape.stroke_gradient.as_ref().expect("a gradient line");
    let (from, to) = gradient.window.unwrap_or((0.0, 1.0));
    assert!(from < 0.3 && to > 0.7 && to - from < 3.0, "{from} {to}");
}

/// A circle spreads from the middle of what is drawn of a freeform.
#[test]
fn a_freeforms_round_gradient_starts_in_the_middle_of_what_is_drawn() {
    let paint = r#"<a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFF00"/></a:gs><a:gs pos="100000"><a:srgbClr val="00B0F0"/></a:gs></a:gsLst><a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path></a:gradFill>"#;
    let half = r#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="10" y="5"/></a:lnTo><a:lnTo><a:pt x="0" y="5"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#;
    let page = page(&[sp("", &format!("{XFRM}{half}{paint}"), "")]);
    let gradient = get_shape(&page.elements[0]).gradient_fill.as_ref().unwrap();
    let path = gradient.path.as_ref().expect("a path gradient");
    assert_eq!(path.focus, [0.5, 0.25, 0.5, 0.25]);
    assert_eq!(path.bounds, [0.0, 0.0, 1.0, 0.5]);
}

/// A deck of `slides` alike whose theme paints shapes with `media`.
fn deck(slides: usize, shapes: &str, media: &[u8]) -> Vec<u8> {
    let slide = make_slide_xml(&[shapes.to_string()]);
    let theme = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><a:themeElements><a:clrScheme name="T"><a:accent1><a:srgbClr val="336699"/></a:accent1></a:clrScheme><a:fmtScheme name="T"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:blipFill><a:blip r:embed="rId7"><a:duotone><a:schemeClr val="phClr"/><a:prstClr val="white"/></a:duotone></a:blip><a:stretch><a:fillRect/></a:stretch></a:blipFill></a:fillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;
    let data = super::theme_tests::build_test_pptx_with_theme(
        9_144_000,
        6_858_000,
        &vec![slide; slides],
        theme,
    );
    let mut file = zip::ZipWriter::new_append(std::io::Cursor::new(data)).unwrap();
    let options = zip::write::SimpleFileOptions::default();
    file.start_file("ppt/theme/_rels/theme1.xml.rels", options)
        .unwrap();
    file.write_all(br#"<Relationships><Relationship Id="rId7" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/theme.bmp"/></Relationships>"#).unwrap();
    file.start_file("ppt/media/theme.bmp", options).unwrap();
    file.write_all(media).unwrap();
    file.finish().unwrap().into_inner()
}

fn styled(geometry: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="s"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="{geometry}"><a:avLst/></a:prstGeom></p:spPr><p:style><a:lnRef idx="0"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="2"><a:schemeClr val="accent1"><a:alpha val="30000"/></a:schemeClr></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style></p:sp>"#
    )
}

fn deck_elements(data: &[u8]) -> Vec<crate::ir::FixedElement> {
    let (document, _warnings) = PptxParser
        .parse(data, &crate::config::ConvertOptions::default())
        .unwrap();
    (document.pages.into_iter())
        .flat_map(|page| match page {
            crate::ir::Page::Fixed(page) => page.elements,
            _ => Vec::new(),
        })
        .collect()
}

/// The theme's picture is coloured once, and all shapes share its bytes.
#[test]
fn shapes_alike_share_one_picture_across_slides() {
    use crate::ir::FixedElementKind;
    let shapes = [styled("rect"), styled("rect"), styled("star5")].concat();
    let media = super::image_tests::make_test_bmp();
    let images: Vec<_> = deck_elements(&deck(2, &shapes, &media))
        .into_iter()
        .map(|element| match element.kind {
            FixedElementKind::Image(image) => image.data,
            kind => panic!("no picture: {kind:?}"),
        })
        .collect();
    assert_eq!(images.len(), 6);
    let same = [(0, 1), (0, 3), (0, 4), (2, 5)];
    assert!(same.iter().all(|&(a, b)| images[a].is_same(&images[b])));
    assert!(!images[0].is_same(&images[2]), "a star is cut out");
}

/// PowerPoint prints the theme's picture opaque whatever the reference's alpha;
/// the plain colour in place of one that cannot be read keeps it.
#[test]
fn the_references_alpha_is_the_plain_colours_only() {
    use crate::ir::FixedElementKind;
    let media = super::image_tests::make_test_bmp();
    let FixedElementKind::Image(shown) = &deck_elements(&deck(1, &styled("rect"), &media))[0].kind
    else {
        panic!("no picture");
    };
    let shown = image::load_from_memory(&shown.data).unwrap().to_rgba8();
    assert!(shown.pixels().all(|pixel| pixel[3] == 255));
    let plain = deck_elements(&deck(1, &styled("rect"), b"II\xbc\x01 no picture"));
    let shape = plain
        .iter()
        .find_map(|element| match &element.kind {
            FixedElementKind::Shape(shape) => Some(shape),
            _ => None,
        })
        .expect("the plain colour");
    assert_eq!(shape.opacity, Some(0.3));
}

/// Two faces side by side in the left half of a freeform's box show the two
/// halves of its gradient, not two quarters.
#[test]
fn a_freeforms_faces_share_the_gradient_over_what_is_drawn() {
    let paint = r#"<a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFF00"/></a:gs><a:gs pos="100000"><a:srgbClr val="00B0F0"/></a:gs></a:gsLst><a:lin ang="0" scaled="0"/></a:gradFill>"#;
    let face = |tone: &str, from: u32, to: u32| {
        format!(
            r#"<a:path w="100" h="100"{tone}><a:moveTo><a:pt x="{from}" y="0"/></a:moveTo><a:lnTo><a:pt x="{to}" y="0"/></a:lnTo><a:lnTo><a:pt x="{to}" y="50"/></a:lnTo><a:lnTo><a:pt x="{from}" y="50"/></a:lnTo><a:close/></a:path>"#
        )
    };
    let faces = [face(r#" fill="lighten""#, 0, 25), face("", 25, 50)].concat();
    let page = page(&[sp(
        "",
        &format!("{XFRM}<a:custGeom><a:pathLst>{faces}</a:pathLst></a:custGeom>{paint}"),
        "",
    )]);
    let windows: Vec<(f64, f64)> = page
        .elements
        .iter()
        .map(|element| get_shape(element).gradient_fill.as_ref().unwrap())
        .map(|gradient| gradient.window.expect("a part of the gradient"))
        .collect();
    let expected = [(0.0, 0.5), (0.5, 1.0)];
    assert_eq!(windows.len(), expected.len());
    for ((from, to), (first, last)) in windows.iter().zip(expected) {
        assert!((from - first).abs() < 1e-9 && (to - last).abs() < 1e-9);
    }
}

/// PowerPoint lays a callout's fill on its box, however far the leader runs,
/// and the gradient of its line on box and leader together.
#[test]
fn a_callouts_leader_widens_its_lines_gradient_only() {
    let paint = r#"<a:gradFill rotWithShape="KEEPS"><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFF00"/></a:gs><a:gs pos="100000"><a:srgbClr val="00B0F0"/></a:gs></a:gsLst><a:lin ang="0" scaled="0"/></a:gradFill>"#;
    let freeform = r#"<a:custGeom><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="50" y="0"/></a:lnTo><a:lnTo><a:pt x="50" y="50"/></a:lnTo><a:lnTo><a:pt x="0" y="50"/></a:lnTo><a:close/></a:path><a:path w="100" h="100" fill="none"><a:moveTo><a:pt x="50" y="50"/></a:moveTo><a:lnTo><a:pt x="100" y="100"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#;
    let callout = r#"<a:prstGeom prst="borderCallout1"><a:avLst/></a:prstGeom>"#;
    // The leader starts at -8333 and ends at -38333 of the width.
    let far = 0.38333 / 1.38333;
    let of_callout = [(far, 1.0), (0.0, 0.3 / 1.38333)];
    for (geometry, lines) in [(freeform, [(0.0, 0.5), (0.5, 1.0)]), (callout, of_callout)] {
        for keeps in ["1", "0"] {
            let paint = paint.replace("KEEPS", keeps);
            let xfrm = XFRM.to_string();
            let page = page(&[sp(
                "",
                &format!(r#"{xfrm}{geometry}{paint}<a:ln w="38100">{paint}</a:ln>"#),
                "",
            )]);
            let near = |window: Option<(f64, f64)>, (from, to): (f64, f64)| {
                let (start, end) = window.unwrap_or((0.0, 1.0));
                assert!(
                    (start - from).abs() < 1e-3 && (end - to).abs() < 1e-3,
                    "{geometry} {keeps}: {start} {end}, not {from} {to}"
                );
            };
            let shapes: Vec<&Shape> = page.elements.iter().map(get_shape).collect();
            assert_eq!(shapes.len(), 2);
            near(shapes[0].gradient_fill.as_ref().unwrap().window, (0.0, 1.0));
            for (shape, line) in shapes.iter().zip(lines) {
                near(shape.stroke_gradient.as_ref().unwrap().window, line);
            }
        }
    }
}

/// A face without a line stays without one under a gradient that spreads.
#[test]
fn a_round_gradient_brings_no_line_of_its_own() {
    let paint = r#"<a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFF00"/></a:gs><a:gs pos="100000"><a:srgbClr val="00B0F0"/></a:gs></a:gsLst><a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path></a:gradFill><a:ln w="12700"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln>"#;
    let callout = r#"<a:prstGeom prst="callout1"><a:avLst/></a:prstGeom>"#;
    let page = page(&[sp("", &format!("{XFRM}{callout}{paint}"), "")]);
    let face = get_shape(&page.elements[0]);
    assert!(face.gradient_fill.is_some());
    let line = face.stroke.as_ref().expect("a word on the line");
    assert_eq!(line.style, BorderLineStyle::None);
}
