use super::*;

fn make_smartart_data_xml(items: &[&str]) -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><dgm:dataModel xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dgm:ptLst>"#,
    );
    xml.push_str(
        r#"<dgm:pt modelId="0" type="doc"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:p><a:r><a:t>Root</a:t></a:r></a:p></dgm:t></dgm:pt>"#,
    );
    for (index, item) in items.iter().enumerate() {
        xml.push_str(&format!(
            r#"<dgm:pt modelId="{}" type="node"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:p><a:r><a:t>{item}</a:t></a:r></a:p></dgm:t></dgm:pt>"#,
            index + 1
        ));
    }
    xml.push_str("</dgm:ptLst>");
    xml.push_str("<dgm:cxnLst>");
    for (index, _) in items.iter().enumerate() {
        xml.push_str(&format!(
            r#"<dgm:cxn modelId="{}" type="parOf" srcId="0" destId="{}"/>"#,
            100 + index,
            index + 1,
        ));
    }
    xml.push_str("</dgm:cxnLst>");
    xml.push_str("</dgm:dataModel>");
    xml
}

fn make_smartart_graphic_frame(x: i64, y: i64, cx: i64, cy: i64, dm_rid: &str) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="SmartArt"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram"><dgm:relIds xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" r:dm="{dm_rid}" r:lo="rId99" r:qs="rId98" r:cs="rId97"/></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

fn build_test_pptx_with_smartart(
    slide_cx_emu: i64,
    slide_cy_emu: i64,
    slide_xml: &str,
    data_rid: &str,
    data_xml: &str,
) -> Vec<u8> {
    build_test_pptx_with_diagram_parts(
        slide_cx_emu,
        slide_cy_emu,
        slide_xml,
        data_rid,
        data_xml,
        &[],
    )
}

/// The same package with more parts, as (relationship of the slide's, name in
/// `ppt/diagrams`, content). A part without a relationship is just stored.
fn build_test_pptx_with_diagram_parts(
    slide_cx_emu: i64,
    slide_cy_emu: i64,
    slide_xml: &str,
    data_rid: &str,
    data_xml: &str,
    parts: &[(&str, &str, &[u8])],
) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", opts).unwrap();
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/></Types>"#,
    )
    .unwrap();

    zip.start_file("_rels/.rels", opts).unwrap();
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#,
    )
    .unwrap();

    let presentation_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:sldSz cx="{slide_cx_emu}" cy="{slide_cy_emu}"/><p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst></p:presentation>"#
    );
    zip.start_file("ppt/presentation.xml", opts).unwrap();
    zip.write_all(presentation_xml.as_bytes()).unwrap();

    zip.start_file("ppt/_rels/presentation.xml.rels", opts)
        .unwrap();
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/></Relationships>"#,
    )
    .unwrap();

    zip.start_file("ppt/slides/slide1.xml", opts).unwrap();
    zip.write_all(slide_xml.as_bytes()).unwrap();

    let more_rels: String = parts
        .iter()
        .filter(|(rid, ..)| !rid.is_empty())
        .map(|(rid, name, _)| {
            format!(r#"<Relationship Id="{rid}" Type="urn:part" Target="../diagrams/{name}"/>"#)
        })
        .collect();
    let slide_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="{data_rid}" Type="http://schemas.microsoft.com/office/2007/relationships/diagramData" Target="../diagrams/data1.xml"/>{more_rels}</Relationships>"#
    );
    zip.start_file("ppt/slides/_rels/slide1.xml.rels", opts)
        .unwrap();
    zip.write_all(slide_rels.as_bytes()).unwrap();

    zip.start_file("ppt/diagrams/data1.xml", opts).unwrap();
    zip.write_all(data_xml.as_bytes()).unwrap();
    for (_, name, content) in parts {
        zip.start_file(format!("ppt/diagrams/{name}"), opts)
            .unwrap();
        zip.write_all(content).unwrap();
    }

    zip.finish().unwrap().into_inner()
}

fn get_smartart(elem: &FixedElement) -> &SmartArt {
    match &elem.kind {
        FixedElementKind::SmartArt(smartart) => smartart,
        _ => panic!("Expected SmartArt, got {:?}", elem.kind),
    }
}

#[test]
fn test_slide_with_smartart_produces_items() {
    let smartart_frame =
        make_smartart_graphic_frame(914_400, 1_828_800, 5_486_400, 3_086_100, "rId5");
    let slide_xml = make_slide_xml(&[smartart_frame]);
    let data_xml = make_smartart_data_xml(&["Step 1", "Step 2", "Step 3"]);
    let data = build_test_pptx_with_smartart(SLIDE_CX, SLIDE_CY, &slide_xml, "rId5", &data_xml);

    let parser = PptxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    let page = first_fixed_page(&doc);
    let smartart_elements: Vec<_> = page
        .elements
        .iter()
        .filter(|element| matches!(element.kind, FixedElementKind::SmartArt(_)))
        .collect();
    assert_eq!(smartart_elements.len(), 1);

    let smartart = get_smartart(smartart_elements[0]);
    let texts: Vec<&str> = smartart
        .items
        .iter()
        .map(|item| item.text.as_str())
        .collect();
    assert_eq!(texts, vec!["Step 1", "Step 2", "Step 3"]);
    assert!(smartart.items.iter().all(|item| item.depth == 0));
    assert!((smartart_elements[0].x - 72.0).abs() < 0.1);
    assert!((smartart_elements[0].y - 144.0).abs() < 0.1);
}

#[test]
fn test_slide_with_smartart_and_text_box() {
    let text_box = make_text_box(100_000, 100_000, 500_000, 200_000, "Title");
    let smartart_frame =
        make_smartart_graphic_frame(500_000, 500_000, 3_000_000, 2_000_000, "rId5");
    let slide_xml = make_slide_xml(&[text_box, smartart_frame]);
    let data_xml = make_smartart_data_xml(&["Item A", "Item B"]);
    let data = build_test_pptx_with_smartart(SLIDE_CX, SLIDE_CY, &slide_xml, "rId5", &data_xml);

    let parser = PptxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    let page = first_fixed_page(&doc);
    let smartart_count = page
        .elements
        .iter()
        .filter(|element| matches!(element.kind, FixedElementKind::SmartArt(_)))
        .count();
    let text_box_count = page
        .elements
        .iter()
        .filter(|element| matches!(element.kind, FixedElementKind::TextBox(_)))
        .count();
    assert_eq!(smartart_count, 1);
    assert!(text_box_count >= 1);

    let smartart_element = page
        .elements
        .iter()
        .find(|element| matches!(element.kind, FixedElementKind::SmartArt(_)))
        .unwrap();
    let smartart = get_smartart(smartart_element);
    let texts: Vec<&str> = smartart
        .items
        .iter()
        .map(|item| item.text.as_str())
        .collect();
    assert_eq!(texts, vec!["Item A", "Item B"]);
}

#[test]
fn test_slide_without_smartart_no_smartart_elements() {
    let text_box = make_text_box(0, 0, 500_000, 200_000, "No SmartArt");
    let slide_xml = make_slide_xml(&[text_box]);
    let data = build_test_pptx(SLIDE_CX, SLIDE_CY, &[slide_xml]);

    let parser = PptxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    let page = first_fixed_page(&doc);
    let smartart_count = page
        .elements
        .iter()
        .filter(|element| matches!(element.kind, FixedElementKind::SmartArt(_)))
        .count();
    assert_eq!(smartart_count, 0);
}

#[test]
fn smartart_drawing_cache_preserves_text_body_list_and_run_styles() {
    let drawing_xml = r#"
        <dsp:drawing xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram"
                     xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
          <dsp:spTree>
            <dsp:sp>
              <dsp:spPr>
                <a:xfrm>
                  <a:off x="12700" y="25400"/>
                  <a:ext cx="1270000" cy="2540000"/>
                </a:xfrm>
                <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
                <a:solidFill><a:srgbClr val="DDEEFF"/></a:solidFill>
                <a:ln w="12700">
                  <a:solidFill><a:srgbClr val="112233"/></a:solidFill>
                  <a:prstDash val="solid"/>
                </a:ln>
              </dsp:spPr>
              <dsp:style><a:fontRef idx="minor"/></dsp:style>
              <dsp:txBody>
                <a:bodyPr lIns="127000" tIns="254000" rIns="381000" bIns="508000" anchor="t"/>
                <a:lstStyle/>
                <a:p>
                  <a:pPr lvl="1" marL="254000" indent="-127000" algn="l">
                    <a:lnSpc><a:spcPct val="90000"/></a:lnSpc>
                    <a:spcAft><a:spcPts val="250"/></a:spcAft>
                    <a:buChar char="••"/>
                  </a:pPr>
                  <a:r>
                    <a:rPr sz="1700" b="0">
                      <a:solidFill><a:srgbClr val="000000"/></a:solidFill>
                    </a:rPr>
                    <a:t>First item</a:t>
                  </a:r>
                  <a:endParaRPr sz="1700"/>
                </a:p>
                <a:p>
                  <a:pPr lvl="1" marL="254000" indent="-127000" algn="l">
                    <a:lnSpc><a:spcPct val="90000"/></a:lnSpc>
                    <a:buChar char="••"/>
                  </a:pPr>
                  <a:r>
                    <a:rPr sz="1700" b="0">
                      <a:solidFill><a:srgbClr val="000000"/></a:solidFill>
                    </a:rPr>
                    <a:t>Second item</a:t>
                  </a:r>
                  <a:endParaRPr sz="1700"/>
                </a:p>
              </dsp:txBody>
            </dsp:sp>
          </dsp:spTree>
        </dsp:drawing>
    "#;

    let theme = ThemeData {
        minor_font: Some("Calibri".to_string()),
        ..ThemeData::default()
    };
    let elements = slides::parse_smartart_drawing(
        drawing_xml,
        &theme,
        &default_color_map(),
        &Default::default(),
        (10.0, 20.0),
        None,
        Default::default(),
    );
    let text_box = elements
        .iter()
        .find_map(|element| match &element.kind {
            FixedElementKind::TextBox(text_box) => Some((element, text_box)),
            _ => None,
        })
        .expect("the cache shape produces a styled text box");

    assert!((text_box.0.x - 11.0).abs() < 1e-9);
    assert!((text_box.0.y - 22.0).abs() < 1e-9);
    assert_eq!(
        text_box.1.padding,
        Insets {
            top: 20.0,
            right: 30.0,
            bottom: 40.0,
            left: 10.0,
        }
    );
    assert_eq!(text_box.1.vertical_align, TextBoxVerticalAlign::Top);
    assert_eq!(text_box.1.fill, Some(Color::new(0xDD, 0xEE, 0xFF)));
    assert_eq!(
        text_box
            .1
            .stroke
            .as_ref()
            .map(|stroke| (stroke.width, stroke.color)),
        Some((1.0, Color::new(0x11, 0x22, 0x33)))
    );

    let body = text_box.1.powerpoint.as_deref();
    assert!(body.is_some_and(|body| body.natural_lines));
    let [Block::List(list)] = text_box.1.content.as_slice() else {
        panic!("the two cache paragraphs must remain a single bulleted list");
    };
    assert_eq!(
        list.items[0].content[0].runs[0].style.pair_kerning,
        Some(crate::ir::PairKerning::AtOrAbovePt(12.0))
    );
    assert_eq!(list.items.len(), 2);
    assert_eq!(list.items[0].level, 1);
    assert_eq!(list.items[0].content[0].runs[0].text, "First item");
    assert_eq!(list.items[1].content[0].runs[0].text, "Second item");
    assert_eq!(
        list.level_styles
            .get(&1)
            .and_then(|style| style.marker_text.as_deref()),
        Some("•")
    );

    let first_paragraph = &list.items[0].content[0];
    assert_eq!(first_paragraph.style.alignment, Some(Alignment::Left));
    assert_eq!(first_paragraph.style.indent_left, Some(20.0));
    assert_eq!(first_paragraph.style.indent_first_line, Some(-10.0));
    // 250 hundredths of a point, printed as whole points.
    assert_eq!(first_paragraph.style.space_after, Some(3.0));
    assert!(matches!(
        first_paragraph.style.line_spacing,
        Some(LineSpacing::Proportional(value)) if (value - 0.9).abs() < 1e-9
    ));
    assert_eq!(
        first_paragraph.runs[0].style.font_family.as_deref(),
        Some("Calibri")
    );
    assert_eq!(first_paragraph.runs[0].style.font_size, Some(17.0));
    assert_eq!(first_paragraph.runs[0].style.bold, Some(false));
    assert_eq!(first_paragraph.runs[0].style.color, Some(Color::black()));
}

const ROW_LAYOUT: &str = r#"<dgm:layoutDef xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dgm:layoutNode name="row"><dgm:alg type="lin"/><dgm:shape/><dgm:constrLst><dgm:constr type="w" for="ch" forName="box" refType="w"/><dgm:constr type="h" for="ch" forName="box" refType="h"/></dgm:constrLst><dgm:forEach axis="ch" ptType="node"><dgm:layoutNode name="box" styleLbl="node1"><dgm:alg type="tx"/><dgm:shape type="rect"/><dgm:presOf axis="desOrSelf" ptType="node"/></dgm:layoutNode></dgm:forEach></dgm:layoutNode></dgm:layoutDef>"#;

fn cached_drawing(shapes: &str) -> String {
    format!(
        r#"<dsp:drawing xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><dsp:spTree><dsp:nvGrpSpPr/><dsp:grpSpPr/>{shapes}</dsp:spTree></dsp:drawing>"#
    )
}

fn data_with_drawing(items: &[&str], drawing_rid: &str) -> String {
    make_smartart_data_xml(items).replace(
        "</dgm:dataModel>",
        &format!(
            r#"<dgm:extLst><a:ext uri="x"><dsp:dataModelExt xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" relId="{drawing_rid}"/></a:ext></dgm:extLst></dgm:dataModel>"#
        ),
    )
}

fn parse_page(data: &[u8]) -> FixedPage {
    let (doc, _warnings) = PptxParser.parse(data, &ConvertOptions::default()).unwrap();
    first_fixed_page(&doc).clone()
}

fn text_of(element: &FixedElement) -> String {
    let FixedElementKind::TextBox(text_box) = &element.kind else {
        return String::new();
    };
    format!("{:?}", text_box.content)
}

#[test]
fn a_diagram_without_cached_shapes_is_laid_out_from_its_definition() {
    let frame = make_smartart_graphic_frame(914_400, 914_400, 3_600_000, 1_800_000, "rId5");
    let slide_xml = make_slide_xml(&[frame]);
    let empty = cached_drawing("");
    let layout = ("rId99", "layout1.xml", ROW_LAYOUT.as_bytes());
    for (data_xml, parts) in [
        (make_smartart_data_xml(&["One", "Two"]), vec![layout]),
        (
            data_with_drawing(&["One", "Two"], "rId50"),
            vec![layout, ("rId50", "drawing1.xml", empty.as_bytes())],
        ),
    ] {
        let page = parse_page(&build_test_pptx_with_diagram_parts(
            SLIDE_CX, SLIDE_CY, &slide_xml, "rId5", &data_xml, &parts,
        ));
        assert!(
            !page
                .elements
                .iter()
                .any(|element| matches!(element.kind, FixedElementKind::SmartArt(_)))
        );
        let width = emu_to_pt(1_800_000);
        for (index, text) in ["One", "Two"].into_iter().enumerate() {
            let shape = page
                .elements
                .iter()
                .find(|element| text_of(element).contains(text))
                .expect("a shape for each point");
            assert!((shape.width - width).abs() < 0.1);
            assert!((shape.x - 72.0 - index as f64 * width).abs() < 0.1);
        }
    }
}

/// Another program can rewrite a deck, drop the text of a diagram's data and
/// leave the shapes PowerPoint cached. PowerPoint prints from the data.
#[test]
fn cached_text_the_data_has_lost_is_not_drawn() {
    let frame = make_smartart_graphic_frame(0, 0, 3_600_000, 1_800_000, "rId5");
    let cached = cached_drawing(
        r#"<dsp:sp modelId="p"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="900000" cy="900000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></dsp:spPr><dsp:txBody><a:bodyPr/><a:p><a:r><a:t>Cached</a:t></a:r></a:p></dsp:txBody></dsp:sp>"#,
    );
    let shows_cached = |data_xml: &str| {
        parse_page(&build_test_pptx_with_diagram_parts(
            SLIDE_CX,
            SLIDE_CY,
            &make_slide_xml(std::slice::from_ref(&frame)),
            "rId5",
            data_xml,
            &[
                ("rId99", "layout1.xml", ROW_LAYOUT.as_bytes()),
                ("rId50", "drawing1.xml", cached.as_bytes()),
            ],
        ))
        .elements
        .iter()
        .any(|element| text_of(element).contains("Cached"))
    };
    let data = data_with_drawing(&["One"], "rId50");
    assert!(shows_cached(&data));
    let emptied = data.replace(">One<", "><").replace(">Root<", "><");
    assert!(!shows_cached(&emptied));
}

#[test]
fn a_diagram_keeps_its_place_in_the_stacking_order() {
    let frame = make_smartart_graphic_frame(0, 0, 3_600_000, 1_800_000, "rId5");
    let below = make_text_box(0, 0, 500_000, 200_000, "Below");
    let above = make_text_box(0, 0, 500_000, 200_000, "On top");
    let page = parse_page(&build_test_pptx_with_diagram_parts(
        SLIDE_CX,
        SLIDE_CY,
        &make_slide_xml(&[below, frame, above]),
        "rId5",
        &make_smartart_data_xml(&["Inside"]),
        &[("rId99", "layout1.xml", ROW_LAYOUT.as_bytes())],
    ));
    let at = |text: &str| {
        page.elements
            .iter()
            .position(|element| text_of(element).contains(text))
            .unwrap()
    };
    assert!(at("Below") < at("Inside") && at("Inside") < at("On top"));
}

#[test]
fn a_cached_shapes_picture_comes_from_the_drawings_relationships() {
    let frame = make_smartart_graphic_frame(0, 0, 3_600_000, 1_800_000, "rId5");
    let drawing = cached_drawing(
        r#"<dsp:sp modelId="p"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="900000" cy="900000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></a:blipFill></dsp:spPr></dsp:sp>"#,
    );
    let rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="picture.png"/></Relationships>"#;
    let mut picture = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(1, 1)
        .write_to(&mut picture, image::ImageFormat::Png)
        .unwrap();
    let picture: Vec<u8> = picture.into_inner();
    let page = parse_page(&build_test_pptx_with_diagram_parts(
        SLIDE_CX,
        SLIDE_CY,
        &make_slide_xml(&[frame]),
        "rId5",
        &data_with_drawing(&["One"], "rId50"),
        &[
            ("rId50", "drawing1.xml", drawing.as_bytes()),
            ("", "_rels/drawing1.xml.rels", rels),
            ("", "picture.png", &picture),
        ],
    ));
    assert!(
        page.elements
            .iter()
            .any(|element| matches!(element.kind, FixedElementKind::Image(_)))
    );
}

/// PowerPoint prints no diagram whose frame is hidden.
#[test]
fn a_hidden_diagram_is_left_out() {
    let frame = make_smartart_graphic_frame(0, 0, 914_400, 914_400, "rId5");
    assert_eq!(smartart::scan_smartart_refs(&frame).len(), 1);
    let hidden = frame.replacen("<p:cNvPr ", r#"<p:cNvPr hidden="1" "#, 1);
    assert_ne!(hidden, frame);
    assert!(smartart::scan_smartart_refs(&hidden).is_empty());
    assert_eq!(smartart::scan_smartart_refs(&(hidden + &frame)).len(), 1);
}

/// A group places the diagrams and charts in it, and each is laid out in the
/// size that gives its frame.
#[test]
fn a_group_places_the_diagram_in_it() {
    let frame = make_smartart_graphic_frame(1_000_000, 500_000, 2_000_000, 1_000_000, "rId5");
    let grouped = |inner: &str| {
        format!(
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="3000000" y="2000000"/><a:ext cx="4000000" cy="500000"/><a:chOff x="1000000" y="0"/><a:chExt cx="8000000" cy="1000000"/></a:xfrm></p:grpSpPr>{inner}</p:grpSp>"#
        )
    };
    let place = |xml: &str| {
        let refs = smartart::scan_smartart_refs(xml);
        (refs[0].x, refs[0].y, refs[0].cx, refs[0].cy)
    };
    assert_eq!(place(&frame), (1_000_000, 500_000, 2_000_000, 1_000_000));
    let once = grouped(&frame);
    assert_eq!(place(&once), (3_000_000, 2_250_000, 1_000_000, 500_000));
    assert_eq!(
        place(&grouped(&once)),
        (4_000_000, 3_125_000, 500_000, 250_000)
    );
    let chart = once.replace("<dgm:relIds", r#"<c:chart r:id="rId7"/><dgm:relIds"#);
    let charts = super::package::scan_chart_refs(&chart);
    assert_eq!(
        (charts[0].x, charts[0].y, charts[0].cx, charts[0].cy),
        (3_000_000, 2_250_000, 1_000_000, 500_000)
    );
    // What follows the group stands where it says.
    assert_eq!(
        smartart::scan_smartart_refs(&(once + &frame))[1].x,
        1_000_000
    );
}

/// The text rectangle saved for a shape is where its warp is fitted, and the
/// options reach a diagram's text like any other.
#[test]
fn warped_diagram_text_keeps_its_rectangle_and_the_options() {
    let frame = make_smartart_graphic_frame(0, 0, 3_600_000, 1_800_000, "rId5");
    let drawing = cached_drawing(
        r#"<dsp:sp modelId="p"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></dsp:spPr><dsp:txBody><a:bodyPr><a:prstTxWarp prst="textArchUp"/></a:bodyPr><a:lstStyle/><a:p><a:r><a:rPr sz="1200"/><a:t>Bent</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm><a:off x="127000" y="254000"/><a:ext cx="635000" cy="381000"/></dsp:txXfrm></dsp:sp>"#,
    );
    let data = build_test_pptx_with_diagram_parts(
        SLIDE_CX,
        SLIDE_CY,
        &make_slide_xml(&[frame]),
        "rId5",
        &data_with_drawing(&["Bent"], "rId50"),
        &[("rId50", "drawing1.xml", drawing.as_bytes())],
    );
    let warped = |options: &ConvertOptions| {
        let (doc, _) = PptxParser.parse(&data, options).unwrap();
        first_fixed_page(&doc)
            .elements
            .iter()
            .filter(|element| matches!(element.kind, FixedElementKind::Warped(_)))
            .map(|element| [element.x, element.y, element.width, element.height])
            .collect::<Vec<_>>()
    };
    assert_eq!(
        warped(&ConvertOptions::default()),
        [[10.0, 20.0, 50.0, 30.0]]
    );
    let straight = ConvertOptions {
        straighten_wordart: true,
        ..Default::default()
    };
    assert!(warped(&straight).is_empty());
}

/// A free form without a text rectangle leaves its text unwrapped at its
/// corner, but a diagram says where the text of its shapes goes.
#[test]
fn text_of_a_drawn_diagram_shape_wraps_in_the_rectangle_saved_for_it() {
    let frame = make_smartart_graphic_frame(0, 0, 3_600_000, 1_800_000, "rId5");
    let drawing = cached_drawing(
        r#"<dsp:sp modelId="p"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom></dsp:spPr><dsp:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr sz="1200"/><a:t>Some words</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm><a:off x="127000" y="254000"/><a:ext cx="635000" cy="381000"/></dsp:txXfrm></dsp:sp>"#,
    );
    let data = build_test_pptx_with_diagram_parts(
        SLIDE_CX,
        SLIDE_CY,
        &make_slide_xml(&[frame]),
        "rId5",
        &data_with_drawing(&["Some words"], "rId50"),
        &[("rId50", "drawing1.xml", drawing.as_bytes())],
    );
    let (doc, _) = PptxParser
        .parse(&data, &ConvertOptions::default())
        .expect("the deck");
    let element = first_fixed_page(&doc)
        .elements
        .iter()
        .find(|element| match &element.kind {
            FixedElementKind::TextBox(text_box) => !text_box.content.is_empty(),
            _ => false,
        })
        .expect("the shape's text");
    assert_eq!(
        [element.x, element.y, element.width, element.height],
        [10.0, 20.0, 50.0, 30.0]
    );
    assert!(!text_box_data(element).no_wrap);
}

/// The text of a shape with effects, on a curve or before a camera is held one
/// level down.
#[test]
fn all_text_of_a_diagram_has_lines_as_high_as_its_fonts() {
    const SHADOW: &str = r#"<a:effectLst><a:outerShdw blurRad="38100" dist="25400"><a:srgbClr val="000000"/></a:outerShdw></a:effectLst>"#;
    const CAMERA: &str = r#"<a:scene3d><a:camera prst="isometricLeftDown"/><a:lightRig rig="threePt" dir="t"/></a:scene3d>"#;
    const ARCH: &str = r#"<a:prstTxWarp prst="textArchUp"><a:avLst/></a:prstTxWarp>"#;
    fn natural(element: &FixedElement) -> Vec<bool> {
        match &element.kind {
            FixedElementKind::TextBox(text) if text.content.is_empty() => Vec::new(),
            FixedElementKind::TextBox(text) => {
                vec![
                    text.powerpoint
                        .as_ref()
                        .is_some_and(|body| body.natural_lines),
                ]
            }
            FixedElementKind::Projected(projected) => natural(&projected.element),
            FixedElementKind::Warped(warped) => natural(&warped.element),
            FixedElementKind::Effected(effected) => {
                effected.text.iter().flat_map(natural).collect()
            }
            _ => Vec::new(),
        }
    }
    let mut nested = 0;
    for (fill, shape, body) in [
        ("<a:noFill/>", SHADOW, ""),
        ("<a:noFill/>", CAMERA, ""),
        ("<a:noFill/>", "", ARCH),
    ] {
        let drawing = format!(
            r#"<dsp:drawing xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{fill}{shape}</dsp:spPr><dsp:txBody><a:bodyPr>{body}</a:bodyPr><a:lstStyle/><a:p><a:r><a:rPr sz="1800"/><a:t>Words</a:t></a:r></a:p></dsp:txBody></dsp:sp></dsp:spTree></dsp:drawing>"#
        );
        let elements = slides::parse_smartart_drawing(
            &drawing,
            &ThemeData::default(),
            &default_color_map(),
            &Default::default(),
            (0.0, 0.0),
            None,
            Default::default(),
        );
        nested += usize::from(
            elements
                .iter()
                .all(|element| !matches!(element.kind, FixedElementKind::TextBox(_))),
        );
        let lines: Vec<bool> = elements.iter().flat_map(natural).collect();
        assert_eq!(lines, [true], "{shape}{body}");
    }
    assert_eq!(nested, 3);
}

/// Items a layout has no shape for are left out as in PowerPoint, with a
/// warning; `include_hidden_objects` lists them under or beside the diagram.
#[test]
fn items_a_layout_leaves_out_are_reported_or_listed() {
    let shape = |text: &str| {
        format!(
            r#"<dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1800000" cy="900000"/></a:xfrm><a:prstGeom prst="rect"/></dsp:spPr><dsp:txBody><a:bodyPr/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></dsp:txBody></dsp:sp>"#
        )
    };
    let one_only = ROW_LAYOUT.replace(
        r#"<dgm:forEach axis="ch" ptType="node">"#,
        r#"<dgm:forEach axis="ch" ptType="node" cnt="1">"#,
    );
    let frame = make_smartart_graphic_frame(914_400, 914_400, 3_600_000, 1_800_000, "rId5");
    let slide_xml = make_slide_xml(&[frame]);
    let run = |data_xml: &str, cached: &str, layout: &str, all: bool| {
        let cached = cached_drawing(cached);
        let parts = [
            ("rId99", "layout1.xml", layout.as_bytes()),
            ("rId50", "drawing1.xml", cached.as_bytes()),
        ];
        let deck = build_test_pptx_with_diagram_parts(
            SLIDE_CX, SLIDE_CY, &slide_xml, "rId5", data_xml, &parts,
        );
        let options = ConvertOptions {
            include_hidden_objects: all,
            ..Default::default()
        };
        let (doc, warnings) = PptxParser.parse(&deck, &options).unwrap();
        let listed: Vec<FixedElement> = (first_fixed_page(&doc).elements.iter())
            .filter(|element| matches!(element.kind, FixedElementKind::SmartArt(_)))
            .cloned()
            .collect();
        let reasons: Vec<String> = (warnings.iter().map(ToString::to_string))
            .filter(|reason| reason.contains("--include-hidden-objects"))
            .collect();
        (listed, reasons)
    };
    let data_xml = data_with_drawing(&["Al", "Alan", "Bea"], "rId50");
    // Laid out here, and from a cache; a cache may break words and lines.
    for (cached, left) in [(String::new(), 2), (shape("Alan") + &shape(" BEA"), 1)] {
        let (listed, reasons) = run(&data_xml, &cached, &one_only, false);
        assert!(listed.is_empty());
        assert_eq!(reasons.len(), 1);
        assert!(reasons[0].contains(&format!("{left} of 3 items")) && !reasons[0].contains("Al"));
        let (listed, reasons) = run(&data_xml, &cached, &one_only, true);
        assert!(reasons.is_empty());
        assert_eq!(get_smartart(&listed[0]).items.len(), left);
        // Under the frame, whose foot is at 213.7pt.
        let place = &listed[0];
        assert!(
            place.y + 0.1 > emu_to_pt(2_714_400) && place.height > 100.0,
            "{place:?}"
        );
    }
    let (listed, reasons) = run(&data_xml, "", ROW_LAYOUT, false);
    assert!(listed.is_empty() && reasons.is_empty());
}
