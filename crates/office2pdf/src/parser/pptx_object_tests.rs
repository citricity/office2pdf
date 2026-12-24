//! Embedded objects, controls and ink: what PowerPoint draws from a preview
//! picture, wherever the deck keeps it.

use super::image_tests::{TestSlideImage, build_test_pptx_with_images, get_image, make_test_bmp};
use super::*;

const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A WMF without the placeable header: a green rectangle over its window.
fn green_wmf() -> Vec<u8> {
    let words = |values: &[u16]| -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    };
    let mut data = words(&[1, 9, 0x300, 0, 0, 0, 0, 0, 0]);
    data.extend(words(&[5, 0, 0x020B, 0, 0]));
    data.extend(words(&[5, 0, 0x020C, 50, 100]));
    data.extend(words(&[7, 0, 0x02FC, 0, 0xFF00, 0, 0]));
    data.extend(words(&[4, 0, 0x012D, 0]));
    // PATBLT: PATCOPY, height, width, top, left.
    data.extend(words(&[9, 0, 0x061D, 0x0021, 0x00F0, 50, 100, 0, 0]));
    data.extend(words(&[3, 0, 0]));
    data
}

fn image(rid: &str, name: &str, data: Vec<u8>) -> TestSlideImage {
    TestSlideImage {
        rid: rid.to_string(),
        path: format!("../media/{name}"),
        data,
        relationship_type: None,
    }
}

fn parse(shapes: &str, parts: Vec<TestSlideImage>) -> Vec<FixedElement> {
    let slide = make_slide_xml(&[shapes.to_string()]);
    let data = build_test_pptx_with_images(SLIDE_CX, SLIDE_CY, &[(slide, parts)]);
    let (doc, warnings) = PptxParser.parse(&data, &ConvertOptions::default()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    first_fixed_page(&doc).elements.clone()
}

fn bounds(element: &FixedElement) -> [f64; 4] {
    [element.x, element.y, element.width, element.height]
}

fn assert_green(element: &FixedElement) {
    let image = get_image(element);
    assert_eq!(image.format, ImageFormat::Svg);
    let svg = String::from_utf8_lossy(&image.data);
    assert!(svg.contains("fill=\"#00ff00\""), "{svg}");
}

fn preview(fill: &str, line: &str) -> String {
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="0" name=""/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill>{fill}</p:blipFill><p:spPr><a:xfrm><a:off x="1270000" y="635000"/><a:ext cx="2540000" cy="1270000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{line}</p:spPr></p:pic>"#
    )
}

fn ole_frame(object: &str) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Object"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="1270000" y="635000"/><a:ext cx="2540000" cy="1270000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/presentationml/2006/ole">{object}</a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

/// The legacy drawing, and beside it the relationships that name its picture.
fn vml_drawing(shape: &str) -> Vec<TestSlideImage> {
    let xml = format!(
        r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"><v:shapetype id="_x0000_t75" filled="f" stroked="f"/>{shape}</xml>"##
    );
    let rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{RELS}/image" Target="../media/image9.wmf"/></Relationships>"#
    );
    let part = |rid: &str, kind: &str, path: &str, data: Vec<u8>| TestSlideImage {
        rid: rid.to_string(),
        path: path.to_string(),
        data,
        relationship_type: Some(format!("{RELS}/{kind}")),
    };
    vec![
        part(
            "rId8",
            "vmlDrawing",
            "../drawings/vmlDrawing1.vml",
            xml.into_bytes(),
        ),
        part(
            "rId9",
            "other",
            "../drawings/_rels/vmlDrawing1.vml.rels",
            rels.into_bytes(),
        ),
        part("rId10", "other", "../media/image9.wmf", green_wmf()),
    ]
}

#[test]
fn an_ole_objects_preview_is_drawn_with_its_crop_and_outline() {
    let object = format!(
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:v="urn:schemas-microsoft-com:vml" Requires="v"><p:oleObj spid="_x0000_s1026" r:id="rId7" progId="Sheet"><p:embed/></p:oleObj></mc:Choice><mc:Fallback><p:oleObj r:id="rId7" progId="Sheet"><p:embed/>{}</p:oleObj></mc:Fallback></mc:AlternateContent>"#,
        preview(
            r#"<a:blip r:embed="rId3"/><a:srcRect l="25000"/><a:stretch><a:fillRect/></a:stretch>"#,
            r#"<a:ln w="9525"><a:solidFill><a:srgbClr val="008000"/></a:solidFill></a:ln>"#,
        )
    );
    let elements = parse(
        &ole_frame(&object),
        vec![image("rId3", "image1.wmf", green_wmf())],
    );
    assert_eq!(elements.len(), 1);
    assert_eq!(bounds(&elements[0]), [100.0, 50.0, 200.0, 100.0]);
    assert_green(&elements[0]);
    let image = get_image(&elements[0]);
    assert!((image.crop.as_ref().unwrap().left - 0.25).abs() < 1e-9);
    assert!((image.stroke.as_ref().unwrap().width - 0.75).abs() < 1e-9);
}

#[test]
fn an_ole_object_without_a_picture_is_drawn_from_the_legacy_drawing() {
    let elements = parse(
        &ole_frame(
            r#"<p:oleObj spid="_x0000_s1026" r:id="rId7" progId="Sheet"><p:embed/></p:oleObj>"#,
        ),
        vml_drawing(
            r##"<v:shape id="_x0000_s1026" type="#_x0000_t75" style='position:absolute;left:1pt;top:2pt;width:3pt;height:4pt'><v:imagedata o:relid="rId1" o:title=""/></v:shape>"##,
        ),
    );
    assert_eq!(elements.len(), 1);
    // The frame is where the slide says, not where the drawing does.
    assert_eq!(bounds(&elements[0]), [100.0, 50.0, 200.0, 100.0]);
    assert_green(&elements[0]);
    assert!(get_image(&elements[0]).stroke.is_none());
}

#[test]
fn a_control_is_drawn_from_its_picture_or_from_the_legacy_drawing() {
    let shape = r##"<v:shape id="_x0000_s1027" type="#_x0000_t75" stroked="t" strokecolor="#903" style='position:absolute;left:10pt;top:20pt;width:30pt;height:40pt'><v:imagedata o:relid="rId1"/></v:shape>"##;
    let old = r#"<p:controls><p:control spid="1027" name="Box" r:id="rId7" imgW="1" imgH="1"/></p:controls>"#;
    let elements = parse(old, vml_drawing(shape));
    assert_eq!(elements.len(), 1);
    assert_eq!(bounds(&elements[0]), [10.0, 20.0, 30.0, 40.0]);
    assert_green(&elements[0]);
    let stroke = get_image(&elements[0]).stroke.clone().unwrap();
    assert_eq!(stroke.color, Color::new(0x99, 0, 0x33));

    let mut parts = vml_drawing(shape);
    parts.push(image("rId3", "image1.wmf", green_wmf()));
    let new = format!(
        r#"<p:controls><p:control spid="1027" name="Box" r:id="rId7">{}</p:control></p:controls>"#,
        preview(r#"<a:blip r:embed="rId3"/>"#, "")
    );
    let elements = parse(&new, parts);
    assert_eq!(elements.len(), 1);
    assert_eq!(bounds(&elements[0]), [100.0, 50.0, 200.0, 100.0]);
}

#[test]
fn a_pictures_content_decides_its_format_not_its_name() {
    let picture = preview(r#"<a:blip r:embed="rId3"/>"#, "");
    let elements = parse(&picture, vec![image("rId3", "image1.emf", green_wmf())]);
    assert_green(&elements[0]);
    let elements = parse(&picture, vec![image("rId3", "image1.emf", make_test_bmp())]);
    assert_eq!(get_image(&elements[0]).format, ImageFormat::Bmp);
}

#[test]
fn slide_show_ink_is_drawn_over_the_slide() {
    let ink = r##"<v:shape id="_x0000_s1028" style='position:absolute;left:20pt;top:30pt;width:100pt;height:50pt' coordorigin="1000,2000" coordsize="200,100" path="m1000,2000v10,20,,40,-20-10em1100,2050l1200,2100e" filled="f" strokecolor="#7030a0" strokeweight="1pt"><v:stroke endcap="round"/><o:ink i="AA==" annotation="t"/></v:shape>"##;
    let elements = parse("", vml_drawing(ink));
    assert_eq!(elements.len(), 1);
    // The box grows by the stroke's width on every side.
    assert_eq!(bounds(&elements[0]), [19.0, 29.0, 102.0, 52.0]);
    let svg = String::from_utf8_lossy(&get_image(&elements[0]).data).into_owned();
    assert!(
        svg.contains("M0.000 0.000 C5.000 10.000 0.000 20.000 -10.000 -5.000 "),
        "{svg}"
    );
    assert!(svg.contains("M50.000 25.000 L100.000 50.000 "), "{svg}");
    assert!(
        svg.contains("stroke=\"#7030a0\" stroke-width=\"1\""),
        "{svg}"
    );

    // A shape that is not ink is the slide's own business.
    let plain = ink.replace(r#"<o:ink i="AA==" annotation="t"/>"#, "");
    assert!(parse("", vml_drawing(&plain)).is_empty());
}

#[test]
fn damaged_legacy_drawings_draw_nothing() {
    for shape in [
        r#"<v:shape id="_x0000_s1" style="left:nan;width:1e999pt;height:-5pt" coordsize="0,0" path="m,,,,c1,2v"><o:ink/>"#,
        r#"<v:shape id="_x0000_s1" style="width:5pt;height:5pt" coordsize="1,1" path="qé12,3xe--5"><o:ink/></v:shape>"#,
        r#"<v:shape><v:imagedata o:relid="rId99"/></v:shape><v:sh"#,
    ] {
        assert!(parse("", vml_drawing(shape)).is_empty(), "{shape}");
    }
}
