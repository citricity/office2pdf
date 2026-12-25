use super::*;
use crate::ir::{EffectedElement, Effects, Metadata};

/// The one shape of a slide with this in its `p:spPr`, 100 points square at
/// (100, 100), turned by `turn` 60000ths of a degree.
fn shape(turn: i64, fill: &str, effects: &str, text: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="Box"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm rot="{turn}"><a:off x="1270000" y="1270000"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{fill}{effects}</p:spPr>{text}</p:sp>"#
    )
}

const RED: &str = r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
const SHADOW: &str = r#"<a:effectLst><a:outerShdw blurRad="38100" dist="25400" dir="5400000" algn="tl" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="40000"/></a:srgbClr></a:outerShdw></a:effectLst>"#;
const WORDS: &str = r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr sz="1800"/><a:t>Words</a:t></a:r></a:p></p:txBody>"#;

fn elements(shapes: &str) -> Vec<FixedElement> {
    let slide = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    let data = build_test_pptx(9_144_000, 6_858_000, &[slide]);
    let (doc, _) = PptxParser.parse(&data, &ConvertOptions::default()).unwrap();
    match &doc.pages[0] {
        Page::Fixed(page) => page.elements.clone(),
        _ => panic!("a slide is a fixed page"),
    }
}

fn effected(elements: &[FixedElement]) -> &EffectedElement {
    match &elements[0].kind {
        FixedElementKind::Effected(effected) => effected,
        kind => panic!("no effects around {kind:?}"),
    }
}

fn effects(xml: &str) -> Effects {
    let elements = elements(&shape(0, RED, xml, ""));
    effected(&elements).effects.clone()
}

/// The outline of a filled, upright shape casts a shadow that is only moved
/// and blurred, as it did before any other effect was drawn.
#[test]
fn an_ordinary_shadow_stays_with_the_shape() {
    let elements = elements(&shape(0, RED, SHADOW, WORDS));
    match &elements[0].kind {
        FixedElementKind::Shape(shape) => {
            let shadow = shape.shadow.as_ref().unwrap();
            assert_eq!((shadow.blur_radius, shadow.distance), (3.0, 2.0));
        }
        kind => panic!("unexpected {kind:?}"),
    }
}

#[test]
fn a_turned_shape_keeps_its_shadow_in_the_page_axes() {
    let elements = elements(&shape(2_700_000, RED, SHADOW, ""));
    let effected = effected(&elements);
    assert_eq!(effected.rotation_deg, 45.0);
    assert!(!effected.text_casts);
    let shadow = effected.effects.outer_shadow.unwrap();
    assert!(!shadow.pose.turns_with_shape);
    assert_eq!(shadow.pose.anchor, (0.0, 0.0));
    assert_eq!((elements[0].x, elements[0].width), (100.0, 100.0));
    assert_eq!((effected.body[0].x, effected.body[0].y), (0.0, 0.0));
}

#[test]
fn the_text_of_an_unfilled_shape_casts_its_shadow() {
    let elements = elements(&shape(0, "<a:noFill/>", SHADOW, WORDS));
    let effected = effected(&elements);
    assert!(effected.text_casts);
    assert_eq!(effected.text.len(), 1);
}

#[test]
fn scales_skews_and_anchors_are_read() {
    let pose = effects(
        r#"<a:effectLst><a:outerShdw dist="12700" dir="10800000" sx="107000" sy="-50000" kx="1200000" algn="tr"><a:prstClr val="black"/></a:outerShdw></a:effectLst>"#,
    )
    .outer_shadow
    .unwrap()
    .pose;
    assert_eq!(pose.scale, (1.07, -0.5));
    assert_eq!(pose.skew_deg, (20.0, 0.0));
    assert_eq!((pose.anchor, pose.distance), ((1.0, 0.0), 1.0));
    assert!(pose.turns_with_shape);
}

#[test]
fn every_effect_of_a_list_is_read() {
    let effects = effects(
        r#"<a:effectLst><a:glow rad="63500"><a:srgbClr val="00FF00"><a:alpha val="50000"/></a:srgbClr></a:glow><a:innerShdw blurRad="25400"><a:srgbClr val="0000FF"/></a:innerShdw><a:reflection blurRad="6350" stA="60000" endA="900" endPos="40000" sy="-100000" algn="bl"/><a:softEdge rad="127000"/></a:effectLst>"#,
    );
    let glow = effects.glow.unwrap();
    assert_eq!(
        (glow.radius, glow.color, glow.opacity),
        (5.0, [0, 255, 0], 0.5)
    );
    assert_eq!(effects.inner_shadow.unwrap().color, [0, 0, 255]);
    let reflection = effects.reflection.unwrap();
    assert_eq!(
        (reflection.start, reflection.end),
        ((0.6, 0.0), (0.009, 0.4))
    );
    assert_eq!(reflection.pose.scale, (1.0, -1.0));
    assert_eq!(effects.soft_edge, Some(10.0));
    assert!(effects.outer_shadow.is_none());
}

/// An effect list that names nothing takes the inherited ones away.
#[test]
fn an_empty_list_draws_nothing() {
    let elements = elements(&shape(2_700_000, RED, "<a:effectLst/>", ""));
    assert!(matches!(elements[0].kind, FixedElementKind::Shape(_)));
}

#[test]
fn a_run_keeps_its_effects() {
    let words = format!(
        r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr sz="1800">{SHADOW}</a:rPr><a:t>Cast</a:t></a:r><a:r><a:rPr sz="1800"><a:effectLst/></a:rPr><a:t>Bare</a:t></a:r></a:p></p:txBody>"#
    );
    let source = crate::render::typst_gen::generate_typst(&{
        let slide = shape(0, "<a:noFill/>", "", &words);
        crate::ir::Document {
            metadata: Metadata::default(),
            pages: vec![Page::Fixed(FixedPage {
                size: PageSize {
                    width: 720.0,
                    height: 540.0,
                },
                elements: elements(&slide),
                background_color: None,
                background_gradient: None,
                links: Vec::new(),
            })],
            styles: StyleSheet::default(),
        }
    })
    .unwrap()
    .source;
    let boxes = crate::render::pdf::compiled_image_boxes(&source, &[], 0).unwrap();
    assert_eq!(boxes.len(), 1, "one shadow, of the first run");
}

/// A group casts one shadow, from all it holds.
#[test]
fn a_group_has_its_effects_as_a_whole() {
    let members = shape(0, RED, "", WORDS) + &shape(2_700_000, RED, "", "");
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="1270000" cy="1270000"/><a:chOff x="1270000" y="1270000"/><a:chExt cx="1270000" cy="1270000"/></a:xfrm>{SHADOW}</p:grpSpPr>{members}</p:grpSp>"#
    );
    let elements = elements(&group);
    assert_eq!(elements.len(), 1);
    let effected = effected(&elements);
    assert_eq!(effected.body.len(), 2);
    assert!(effected.effects.outer_shadow.is_some());
    assert_eq!((effected.body[0].x, elements[0].x), (0.0, 100.0));
}

#[test]
fn a_preset_shadow_is_an_outer_shadow() {
    let preset = |name: &str| {
        effects(&format!(
            r#"<a:effectLst><a:prstShdw prst="{name}" dist="12700" dir="2700000"><a:srgbClr val="102030"/></a:prstShdw><a:softEdge rad="12700"/></a:effectLst>"#
        ))
        .outer_shadow
    };
    let shadow = preset("shdw1").unwrap();
    assert_eq!((shadow.pose.distance, shadow.color), (1.0, [16, 32, 48]));
    let slanted = preset("shdw7").unwrap().pose;
    assert_eq!((slanted.scale, slanted.anchor), ((1.0, -0.5), (0.5, 1.0)));
    assert!(slanted.skew_deg.0 > 0.0);
    assert!(preset("shdw21").is_none());
}

/// Some writers close every element on its own.
#[test]
fn effects_without_children_may_have_an_end_tag() {
    let effects = effects(
        r#"<a:effectLst><a:reflection stA="50000"></a:reflection><a:softEdge rad="127000"></a:softEdge></a:effectLst>"#,
    );
    assert_eq!(effects.soft_edge, Some(10.0));
    assert_eq!(effects.reflection.unwrap().start, (0.5, 0.0));
}

fn text_body(properties: &str) -> crate::ir::PowerPointTextBody {
    let words = format!(
        r#"<p:txBody><a:bodyPr {properties}/><a:lstStyle/><a:p><a:r><a:rPr sz="1800"/><a:t>Words</a:t></a:r></a:p></p:txBody>"#
    );
    match elements(&shape(0, "<a:noFill/>", "", &words))
        .remove(0)
        .kind
    {
        FixedElementKind::TextBox(text_box) => *text_box.powerpoint.unwrap(),
        kind => panic!("unexpected {kind:?}"),
    }
}

#[test]
fn a_text_box_says_what_becomes_of_the_lines_past_its_end() {
    use crate::ir::TextOverflow;
    for (stated, expected) in [
        ("", TextOverflow::Shown),
        (r#"vertOverflow="overflow""#, TextOverflow::Shown),
        (r#"vertOverflow="clip""#, TextOverflow::Cut),
        (r#"vertOverflow="ellipsis""#, TextOverflow::Ellipsis),
    ] {
        assert_eq!(text_body(stated).overflow, expected);
    }
}

/// PowerPoint for Windows writes the pictures of glows and soft shadows to its
/// PDF with red and blue exchanged; a sharp opaque shadow is a path, and an
/// inner shadow keeps its colour.
#[test]
fn glows_and_soft_shadows_print_with_red_and_blue_exchanged() {
    let orange =
        |alpha: i64| format!(r#"<a:srgbClr val="FF8000"><a:alpha val="{alpha}"/></a:srgbClr>"#);
    let shadow = |name: &str, blur: i64, alpha: i64| {
        let color = orange(alpha);
        format!(r#"<a:{name} blurRad="{blur}" dist="25400" dir="0" sx="110000">{color}</a:{name}>"#)
    };
    let glow = format!(r#"<a:glow rad="63500">{}</a:glow>"#, orange(60_000));
    let list = |shadow: String| format!("<a:effectLst>{glow}{shadow}</a:effectLst>");
    const STATED: [u8; 3] = [255, 128, 0];
    const EXCHANGED: [u8; 3] = [0, 128, 255];
    for (blur, alpha, expected) in [
        (38_100, 100_000, EXCHANGED),
        (0, 50_000, EXCHANGED),
        (0, 100_000, STATED),
    ] {
        let read = effects(&list(shadow("outerShdw", blur, alpha)));
        assert_eq!(read.outer_shadow.unwrap().color, expected);
        assert_eq!(read.glow.unwrap().color, EXCHANGED);
    }
    let read = effects(&list(shadow("innerShdw", 38_100, 50_000)));
    assert_eq!(read.inner_shadow.unwrap().color, STATED);

    let slide = make_slide_xml(&[shape(0, RED, &list(String::new()), "")]);
    let data = build_test_pptx(9_144_000, 6_858_000, &[slide]);
    let options = ConvertOptions {
        true_effect_colors: true,
        ..ConvertOptions::default()
    };
    let (doc, _) = PptxParser.parse(&data, &options).unwrap();
    let Page::Fixed(page) = &doc.pages[0] else {
        panic!("a slide is a fixed page");
    };
    assert_eq!(effected(&page.elements).effects.glow.unwrap().color, STATED);
}
