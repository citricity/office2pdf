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
    let object =
        r#"<p:oleObj spid="_x0000_s1026" r:id="rId7" progId="Sheet"><p:embed/></p:oleObj>"#;
    let elements = parse(
        &ole_frame(object),
        vml_drawing(
            r##"<v:shape id="_x0000_s1026" type="#_x0000_t75" style='position:absolute;left:1pt;top:2pt;width:3pt;height:4pt'><v:imagedata o:relid="rId1" o:title=""/></v:shape>"##,
        ),
    );
    assert_eq!(elements.len(), 1);
    // The other spelling of the id: a named shape.
    let named = r##"<v:shape id="Object_x0020_1" o:spid="_x0000_s1026" type="#_x0000_t75" style="width:3pt;height:4pt"><v:imagedata o:relid="rId1"/></v:shape>"##;
    assert_eq!(parse(&ole_frame(object), vml_drawing(named)).len(), 1);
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

#[test]
fn a_metafiles_faces_make_the_conversion_look_for_fonts() {
    let page = |format: ImageFormat, data: &[u8]| {
        let mut elements = parse(
            &preview(r#"<a:blip r:embed="rId3"/>"#, ""),
            vec![image("rId3", "image1.bmp", make_test_bmp())],
        );
        let FixedElementKind::Image(picture) = &mut elements[0].kind else {
            panic!("the picture is drawn");
        };
        picture.format = format;
        picture.data = data.to_vec().into();
        let slide = make_slide_xml(&[]);
        let data = build_test_pptx_with_images(SLIDE_CX, SLIDE_CY, &[(slide, Vec::new())]);
        let (mut doc, _) = PptxParser.parse(&data, &ConvertOptions::default()).unwrap();
        let Page::Fixed(page) = &mut doc.pages[0] else {
            panic!("a slide is a fixed page");
        };
        page.elements = elements;
        crate::render::font_subst::document_requests_font_families(&doc)
    };
    assert!(page(
        ImageFormat::Svg,
        br#"<svg><text font-family="'Calibri'"/></svg>"#
    ));
    assert!(!page(ImageFormat::Svg, b"<svg><path/></svg>"));
    assert!(!page(ImageFormat::Bmp, &make_test_bmp()));
}

#[test]
fn effects_a_picture_keeps_switched_off_are_not_drawn() {
    let hidden = r#"<a:extLst><a:ext uri="{AF507438-7753-43E0-B8FC-AC1667EBCBE1}"><a14:hiddenEffects xmlns:a14="urn:a14"><a:effectLst><a:outerShdw dist="35921" dir="2700000"><a:srgbClr val="808080"/></a:outerShdw></a:effectLst></a14:hiddenEffects></a:ext><a:ext uri="{909E8E84-426E-40DD-AFC4-6F175D3DCCD1}"><a14:hiddenFill xmlns:a14="urn:a14"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a14:hiddenFill></a:ext></a:extLst>"#;
    let elements = parse(
        &preview(r#"<a:blip r:embed="rId3"/>"#, hidden),
        vec![image("rId3", "image1.bmp", make_test_bmp())],
    );
    assert_eq!(elements.len(), 1);
    assert!(get_image(&elements[0]).shadow.is_none());
}

#[test]
fn a_pictures_own_fill_lies_under_it() {
    let elements = parse(
        &preview(
            r#"<a:blip r:embed="rId3"/>"#,
            r#"<a:solidFill><a:srgbClr val="FFFF00"/></a:solidFill><a:ln><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:ln>"#,
        ),
        vec![image("rId3", "image1.bmp", make_test_bmp())],
    );
    assert_eq!(elements.len(), 2);
    assert_eq!(get_shape(&elements[0]).fill, Some(Color::new(255, 255, 0)));
    assert_eq!(bounds(&elements[0]), bounds(&elements[1]));
    let stroke = get_image(&elements[1]).stroke.clone().unwrap();
    assert_eq!(stroke.color, Color::new(0, 0, 255));
}

#[test]
fn a_picture_without_an_image_of_its_own_leaves_a_blank_frame() {
    for blip in [
        r#"<a:blip r:link="rId3"/>"#,
        r#"<a:blip r:embed="rId3"/>"#,
        "",
    ] {
        let elements = parse(&preview(blip, ""), Vec::new());
        assert_eq!(elements.len(), 1);
        assert_eq!(bounds(&elements[0]), [100.0, 50.0, 200.0, 100.0]);
        let frame = String::from_utf8_lossy(&get_image(&elements[0]).data).into_owned();
        assert!(frame.contains(r##"stroke="#000""##), "{frame}");
    }
}

#[test]
fn a_preset_outline_crops_the_picture() {
    let picture =
        preview(r#"<a:blip r:embed="rId3"/>"#, "").replace(r#"prst="rect""#, r#"prst="triangle""#);
    let elements = parse(&picture, vec![image("rId3", "image1.wmf", green_wmf())]);
    let svg = String::from_utf8_lossy(&get_image(&elements[0]).data).into_owned();
    assert!(svg.contains("<clipPath"), "{svg}");

    // A preset we draw no outline of our own for comes from its definition.
    let picture = preview(r#"<a:blip r:embed="rId3"/>"#, "")
        .replace(r#"prst="rect""#, r#"prst="parallelogram""#);
    let elements = parse(&picture, vec![image("rId3", "image1.wmf", green_wmf())]);
    let svg = String::from_utf8_lossy(&get_image(&elements[0]).data).into_owned();
    assert!(svg.contains("<clipPath"), "{svg}");
}

/// The first two corners round by the first adjustment, the others by the
/// second.
#[test]
fn a_crop_to_a_preset_takes_all_its_adjustments() {
    let clip = |preset: &str, adjustments: &str| {
        let picture = preview(r#"<a:blip r:embed="rId3"/>"#, "")
            .replace(r#"prst="rect""#, &format!(r#"prst="{preset}""#))
            .replacen(
                "<a:avLst/>",
                &format!("<a:avLst>{adjustments}</a:avLst>"),
                1,
            );
        let elements = parse(&picture, vec![image("rId3", "image1.wmf", green_wmf())]);
        let svg = String::from_utf8_lossy(&get_image(&elements[0]).data).into_owned();
        let start = svg.find("<clipPath").expect("a clip");
        svg[start..start + svg[start..].find("</clipPath>").unwrap()].to_string()
    };
    let gd = |name: &str, value: u32| format!(r#"<a:gd name="{name}" fmla="val {value}"/>"#);
    let top = clip("round2SameRect", &(gd("adj1", 40_000) + &gd("adj2", 0)));
    let both = clip(
        "round2SameRect",
        &(gd("adj1", 40_000) + &gd("adj2", 40_000)),
    );
    assert_ne!(both, top);
}

/// Whether the clip of a converted picture shows the point, each of its paths
/// even-odd on its own. The WMF's window is 100 by 50.
fn shows(svg: &[u8], x: f64, y: f64) -> bool {
    let svg = String::from_utf8_lossy(svg);
    let start = svg.find("<clipPath").expect("a clip");
    let clip = &svg[start..start + svg[start..].find("</clipPath>").unwrap()];
    clip.split("<path").skip(1).any(|path| {
        let path = path.split(" d=\"").nth(1).unwrap();
        let mut crossings = 0;
        for outline in path.split('"').next().unwrap().split('Z') {
            let numbers: Vec<f64> = outline
                .split([' ', 'M', 'L'])
                .filter_map(|word| word.parse().ok())
                .collect();
            let points: Vec<(f64, f64)> = numbers.chunks(2).map(|at| (at[0], at[1])).collect();
            for (at, &(x1, y1)) in points.iter().enumerate() {
                let (x2, y2) = points[(at + 1) % points.len()];
                if (y1 > y) != (y2 > y) && x < x1 + (y - y1) / (y2 - y1) * (x2 - x1) {
                    crossings += 1;
                }
            }
        }
        crossings % 2 == 1
    })
}

/// The eyes of a smiley lie on its face, and icons on their buttons: they are
/// no holes in the picture.
#[test]
fn a_face_on_a_face_cuts_no_hole() {
    for preset in [
        "smileyFace",
        "actionButtonHome",
        "actionButtonReturn",
        "foldedCorner",
        "cube",
    ] {
        let picture = preview(r#"<a:blip r:embed="rId3"/>"#, "")
            .replace(r#"prst="rect""#, &format!(r#"prst="{preset}""#));
        let elements = parse(&picture, vec![image("rId3", "image1.wmf", green_wmf())]);
        let svg = &get_image(&elements[0]).data;
        for step in 0..60 {
            let share = f64::from(step) / 59.0;
            // A little off the middle, where no edge runs along the scan.
            for y in [19.3, 24.7] {
                let x = 22.3 + 55.0 * share;
                assert!(shows(svg, x, y), "{preset} has a hole at {x} {y}");
            }
            let (x, y) = (50.3, 12.6 + 25.0 * share);
            assert!(shows(svg, x, y), "{preset} has a hole at {x} {y}");
        }
    }
}

/// PDF/A-1b knows no soft mask, which the PDF writer takes for a clip of
/// several paths, and other output shows seams where they meet.
#[test]
fn a_picture_on_several_faces_is_cut_by_one_path() {
    use crate::config::PdfStandard;
    let picture = preview(r#"<a:blip r:embed="rId3"/>"#, "").replace(r#""rect""#, r#""cube""#);
    let slide = make_slide_xml(&[picture]);
    let data = build_test_pptx_with_images(
        SLIDE_CX,
        SLIDE_CY,
        &[(slide, vec![image("rId3", "image1.wmf", green_wmf())])],
    );
    for standard in [None, Some(PdfStandard::PdfA1b)] {
        let options = ConvertOptions {
            pdf_standard: standard,
            ..ConvertOptions::default()
        };
        let (doc, _warnings) = PptxParser.parse(&data, &options).unwrap();
        let output = crate::render::typst_gen::generate_typst_with_options(&doc, &options).unwrap();
        let pdf = crate::render::pdf::compile_to_pdf(
            &output.source,
            &output.images,
            standard,
            &[],
            false,
            false,
        )
        .expect("a document");
        let has_mask = pdf.windows(6).any(|part| part == b"/SMask");
        assert!(!has_mask, "{standard:?}");
    }
}

/// What fills the box of a transparent picture lies under all of its faces.
#[test]
fn the_fill_behind_a_picture_has_no_holes() {
    for preset in ["smileyFace", "foldedCorner"] {
        let fill = r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
        let picture = preview(r#"<a:blip r:embed="rId3"/>"#, fill)
            .replace(r#""rect""#, &format!(r#""{preset}""#));
        let elements = parse(&picture, vec![image("rId3", "image1.wmf", green_wmf())]);
        let FixedElementKind::Shape(shape) = &elements[0].kind else {
            panic!("no fill behind {preset}");
        };
        let ShapeKind::Path { subpaths } = &shape.kind else {
            panic!("no outline: {:?}", shape.kind);
        };
        assert_eq!(subpaths.len(), 1, "{preset}");
    }
}

/// Neither do they when the picture stays upright on the turned shape.
#[test]
fn an_upright_picture_shows_on_every_face_of_a_turned_shape() {
    for geometry in [
        r#"<a:prstGeom prst="foldedCorner"><a:avLst/></a:prstGeom>"#,
        r#"<a:prstGeom prst="cube"><a:avLst/></a:prstGeom>"#,
        r#"<a:prstGeom prst="can"><a:avLst/></a:prstGeom>"#,
        r#"<a:prstGeom prst="leftBracket"><a:avLst/></a:prstGeom>"#,
        r#"<a:custGeom><a:pathLst><a:path w="9" h="9" fill="lighten"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="9" y="0"/></a:lnTo><a:lnTo><a:pt x="9" y="9"/></a:lnTo><a:lnTo><a:pt x="0" y="9"/></a:lnTo></a:path><a:path w="9" h="9"><a:moveTo><a:pt x="2" y="2"/></a:moveTo><a:lnTo><a:pt x="7" y="2"/></a:lnTo><a:lnTo><a:pt x="7" y="7"/></a:lnTo><a:lnTo><a:pt x="2" y="7"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
    ] {
        let shape = format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="s"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm rot="5400000"><a:off x="1270000" y="635000"/><a:ext cx="2540000" cy="1270000"/></a:xfrm>{geometry}<a:blipFill rotWithShape="0"><a:blip r:embed="rId3"/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>"#
        );
        let elements = parse(&shape, vec![image("rId3", "image1.wmf", green_wmf())]);
        let svg = &get_image(&elements[0]).data;
        for step in 0..60 {
            let x = 22.3 + 55.0 * f64::from(step) / 59.0;
            assert!(shows(svg, x, 24.7), "{geometry} has a hole at {x}");
        }
    }
}

/// A shape with a picture fill that keeps to the page or not.
fn filled(attributes: &str, geometry: &str, with_shape: bool) -> Vec<FixedElement> {
    let shape = format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="s"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm{attributes}><a:off x="1270000" y="635000"/><a:ext cx="2540000" cy="1270000"/></a:xfrm>{geometry}<a:blipFill rotWithShape="{}"><a:blip r:embed="rId3"/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>"#,
        u8::from(with_shape)
    );
    parse(&shape, vec![image("rId3", "image1.wmf", green_wmf())])
}

#[test]
fn an_upright_picture_is_cut_to_a_turned_ellipse_too() {
    let ellipse = r#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#;
    let elements = filled(r#" rot="1800000""#, ellipse, false);
    let svg = &get_image(&elements[0]).data;
    assert!(shows(svg, 50.3, 24.7));
    assert!(!shows(svg, 2.0, 2.0) && !shows(svg, 98.0, 48.0));
}

/// PowerPoint fills no part of a connector, whatever its box.
#[test]
fn a_connector_shows_nothing_of_its_picture() {
    let picture = preview(r#"<a:blip r:embed="rId3"/>"#, "")
        .replace(r#"prst="rect""#, r#"prst="bentConnector3""#);
    let elements = parse(&picture, vec![image("rId3", "image1.wmf", green_wmf())]);
    let svg = &get_image(&elements[0]).data;
    assert!(!shows(svg, 50.3, 24.7) && !shows(svg, 10.0, 10.0));
}

/// The picture is stretched over what is drawn, on a turned shape as well.
#[test]
fn a_freeforms_picture_fits_what_is_drawn() {
    let quarter = r#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="5" y="0"/></a:lnTo><a:lnTo><a:pt x="5" y="5"/></a:lnTo><a:lnTo><a:pt x="0" y="5"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#;
    let near = |actual: [f64; 4], expected: [f64; 4]| {
        let far = |(a, b): (&f64, &f64)| (a - b).abs() > 0.01;
        assert!(!actual.iter().zip(&expected).any(far), "{actual:?}");
    };
    near(
        bounds(&filled("", quarter, true)[0]),
        [100.0, 50.0, 100.0, 50.0],
    );
    near(
        bounds(&filled(r#" flipH="1""#, quarter, true)[0]),
        [200.0, 50.0, 100.0, 50.0],
    );
    // Turned by a quarter about (200, 100), its middle comes to (225, 50).
    near(
        bounds(&filled(r#" rot="5400000""#, quarter, true)[0]),
        [175.0, 25.0, 100.0, 50.0],
    );
}

#[test]
fn a_crop_past_the_edges_leaves_a_margin() {
    // The source rectangle is twice as wide as the picture.
    let picture = preview(r#"<a:blip r:embed="rId3"/>"#, "").replace(
        r#"<a:blip r:embed="rId3"/>"#,
        r#"<a:blip r:embed="rId3"/><a:srcRect l="-50000" r="-50000" b="50000"/><a:stretch/>"#,
    );
    let elements = parse(&picture, vec![image("rId3", "image1.wmf", green_wmf())]);
    let image = get_image(&elements[0]);
    let margin = image.fill_rect.expect("a margin");
    assert_eq!((margin.left, margin.right), (0.25, 0.25));
    assert_eq!((margin.top, margin.bottom), (0.0, 0.0));
    assert_eq!(image.crop.map(|crop| crop.bottom), Some(0.5));
}

#[test]
fn a_transparent_colour_leaves_the_picture() {
    let blip = r#"<a:blip r:embed="rId3"><a:clrChange><a:clrFrom><a:srgbClr val="FF0000"/></a:clrFrom><a:clrTo><a:srgbClr val="FF0000"><a:alpha val="0"/></a:srgbClr></a:clrTo></a:clrChange></a:blip>"#;
    let elements = parse(
        &preview(blip, ""),
        vec![image("rId3", "image1.bmp", make_test_bmp())],
    );
    let pixels = image::load_from_memory(&get_image(&elements[0]).data)
        .unwrap()
        .into_rgba8();
    assert_eq!(pixels.get_pixel(0, 0).0[3], 0);

    let green = blip.replace("FF0000", "00FF00");
    let elements = parse(
        &preview(&green, ""),
        vec![image("rId3", "image1.wmf", green_wmf())],
    );
    let svg = String::from_utf8_lossy(&get_image(&elements[0]).data).into_owned();
    assert!(
        svg.contains("fill=\"none\"") && !svg.contains("#00ff00"),
        "{svg}"
    );
}

#[test]
fn a_flat_pictures_line_lies_outside_and_a_solid_ones_astride() {
    let is_outside = |solid: &str| {
        let properties = format!(
            r#"<a:ln w="38100"><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:ln>{solid}"#
        );
        let picture = preview(r#"<a:blip r:embed="rId3"/>"#, &properties);
        let elements = parse(&picture, vec![image("rId3", "image1.wmf", green_wmf())]);
        let outline = get_image(&elements[0]).stroke_outline.clone();
        outline.expect("a line").is_outside
    };
    assert!(is_outside(""));
    assert!(!is_outside(
        r#"<a:sp3d><a:bevelT w="25400" h="19050"/></a:sp3d>"#
    ));
}

#[test]
fn an_empty_text_box_without_paint_draws_no_line() {
    let shape = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="b"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp>"#;
    let elements = parse(shape, Vec::new());
    let outline = get_shape(&elements[0]).stroke.as_ref();
    assert_eq!(outline.map(|line| line.style), Some(BorderLineStyle::None));

    // Nor does a connector that states no line, which still converts.
    let connector = shape.replace(r#"prst="rect""#, r#"prst="line""#);
    let slide = make_slide_xml(&[connector]);
    let data = build_test_pptx(9_144_000, 6_858_000, &[slide]);
    let options = ConvertOptions::default();
    let (document, _) = PptxParser.parse(&data, &options).unwrap();
    let source = crate::render::typst_gen::generate_typst(&document)
        .unwrap()
        .source;
    assert!(!source.contains("#line("), "{source}");
}

/// The frame's `hidden` covers the preview in it, which does not repeat it.
#[test]
fn a_hidden_ole_objects_preview_is_left_out() {
    let fill = r#"<a:blip r:embed="rId3"/><a:stretch><a:fillRect/></a:stretch>"#;
    let with_picture = format!(
        r#"<p:oleObj r:id="rId7" progId="Sheet"><p:embed/>{}</p:oleObj>"#,
        preview(fill, "")
    );
    let legacy =
        r#"<p:oleObj spid="_x0000_s1026" r:id="rId7" progId="Sheet"><p:embed/></p:oleObj>"#;
    let shape = r##"<v:shape id="_x0000_s1026" type="#_x0000_t75" style="width:3pt;height:4pt"><v:imagedata o:relid="rId1"/></v:shape>"##;
    for (object, shown) in [(with_picture.as_str(), 1), (legacy, 1)] {
        let frame = ole_frame(object);
        let hidden = frame.replacen("<p:cNvPr ", r#"<p:cNvPr hidden="1" "#, 1);
        assert_ne!(frame, hidden);
        let parts = || {
            let mut parts = vml_drawing(shape);
            parts.push(image("rId3", "image1.wmf", green_wmf()));
            parts
        };
        assert_eq!(parse(&frame, parts()).len(), shown);
        assert_eq!(parse(&hidden, parts()).len(), 0);
    }
}
