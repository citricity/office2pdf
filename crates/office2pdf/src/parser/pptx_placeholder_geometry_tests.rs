use super::*;
use std::io::Write;
use zip::write::SimpleFileOptions as FileOptions;

// ── Helpers ──────────────────────────────────────────────────────────

const LAYOUT_HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8"?><p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;
const LAYOUT_FOOTER: &str = "</p:spTree></p:cSld></p:sldLayout>";

const MASTER_HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8"?><p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;
const MASTER_FOOTER: &str = "</p:spTree></p:cSld></p:sldMaster>";

/// A placeholder `<p:sp>` for a slide, layout, or master.
/// `ph_attrs` is the raw attribute string of `<p:ph>` (e.g. `type="title"` or `idx="1"`).
/// `xfrm_emu` is `Some((x, y, cx, cy))` for an explicit `<a:xfrm>`, or `None` to inherit.
fn make_placeholder_sp(
    ph_attrs: &str,
    xfrm_emu: Option<(i64, i64, i64, i64)>,
    text: &str,
) -> String {
    let sp_pr: String = match xfrm_emu {
        Some((x, y, cx, cy)) => format!(
            r#"<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm></p:spPr>"#
        ),
        None => "<p:spPr/>".to_string(),
    };
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Placeholder"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph {ph_attrs}/></p:nvPr></p:nvSpPr>{sp_pr}<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

fn make_slide_with_shapes(shapes: &[String]) -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#,
    );
    for shape in shapes {
        xml.push_str(shape);
    }
    xml.push_str("</p:spTree></p:cSld></p:sld>");
    xml
}

fn make_layout_with_shapes(shapes: &[String]) -> String {
    let mut xml = String::from(LAYOUT_HEADER);
    for shape in shapes {
        xml.push_str(shape);
    }
    xml.push_str(LAYOUT_FOOTER);
    xml
}

fn make_master_with_shapes(shapes: &[String]) -> String {
    let mut xml = String::from(MASTER_HEADER);
    for shape in shapes {
        xml.push_str(shape);
    }
    xml.push_str(MASTER_FOOTER);
    xml
}

fn parse_document(data: &[u8]) -> Document {
    let parser = PptxParser;
    let (doc, _warnings) = parser.parse(data, &ConvertOptions::default()).unwrap();
    doc
}

/// Find the text box element containing the given text.
fn find_text_box_with_text<'a>(page: &'a FixedPage, needle: &str) -> &'a FixedElement {
    page.elements
        .iter()
        .find(|element| {
            if let FixedElementKind::TextBox(text_box) = &element.kind {
                text_box.content.iter().any(|block| match block {
                    Block::Paragraph(paragraph) => {
                        paragraph.runs.iter().any(|run| run.text.contains(needle))
                    }
                    Block::List(list) => list
                        .items
                        .iter()
                        .flat_map(|item| &item.content)
                        .flat_map(|paragraph| &paragraph.runs)
                        .any(|run| run.text.contains(needle)),
                    _ => false,
                })
            } else {
                false
            }
        })
        .unwrap_or_else(|| panic!("no text box containing {needle:?}"))
}

fn assert_geometry(element: &FixedElement, x_emu: i64, y_emu: i64, cx_emu: i64, cy_emu: i64) {
    let expected: [f64; 4] = [
        emu_to_pt(x_emu),
        emu_to_pt(y_emu),
        emu_to_pt(cx_emu),
        emu_to_pt(cy_emu),
    ];
    let actual: [f64; 4] = [element.x, element.y, element.width, element.height];
    for (index, (value, want)) in actual.iter().zip(expected.iter()).enumerate() {
        assert!(
            (value - want).abs() < 0.01,
            "geometry component {index}: got {value}, want {want} (element: x={} y={} w={} h={})",
            element.x,
            element.y,
            element.width,
            element.height
        );
    }
}

// ── Slide → layout inheritance ───────────────────────────────────────

#[test]
fn test_title_placeholder_inherits_layout_geometry() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(r#"type="title""#, None, "Hello")]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp(
        r#"type="title""#,
        Some((457_200, 274_638, 8_229_600, 1_143_000)),
        "Layout title",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let element = find_text_box_with_text(page, "Hello");
    assert_geometry(element, 457_200, 274_638, 8_229_600, 1_143_000);
}

#[test]
fn test_ctr_title_placeholder_matches_layout_title_family() {
    // A slide `title` placeholder must match a layout `ctrTitle` placeholder
    // (and vice versa): both belong to the title family.
    let slide = make_slide_with_shapes(&[make_placeholder_sp(r#"type="title""#, None, "Hello")]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp(
        r#"type="ctrTitle""#,
        Some((685_800, 2_130_425, 7_772_400, 1_470_025)),
        "Centered layout title",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let element = find_text_box_with_text(page, "Hello");
    assert_geometry(element, 685_800, 2_130_425, 7_772_400, 1_470_025);
}

#[test]
fn test_body_placeholders_match_layout_by_idx() {
    let slide = make_slide_with_shapes(&[
        make_placeholder_sp(r#"type="body" idx="1""#, None, "Left"),
        make_placeholder_sp(r#"type="body" idx="2""#, None, "Right"),
    ]);
    let layout = make_layout_with_shapes(&[
        make_placeholder_sp(
            r#"type="body" idx="1""#,
            Some((457_200, 1_600_200, 4_038_600, 4_525_963)),
            "Layout left",
        ),
        make_placeholder_sp(
            r#"type="body" idx="2""#,
            Some((4_648_200, 1_600_200, 4_038_600, 4_525_963)),
            "Layout right",
        ),
    ]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let left = find_text_box_with_text(page, "Left");
    assert_geometry(left, 457_200, 1_600_200, 4_038_600, 4_525_963);
    let right = find_text_box_with_text(page, "Right");
    assert_geometry(right, 4_648_200, 1_600_200, 4_038_600, 4_525_963);
}

// ── Layout → master fallback ─────────────────────────────────────────

#[test]
fn test_layout_placeholder_without_geometry_falls_back_to_master() {
    // The layout declares the placeholder but omits <a:xfrm>; geometry must
    // come from the master's matching placeholder.
    let slide =
        make_slide_with_shapes(&[make_placeholder_sp(r#"type="body" idx="1""#, None, "Hello")]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp(
        r#"type="body" idx="1""#,
        None,
        "Layout body",
    )]);
    let master = make_master_with_shapes(&[make_placeholder_sp(
        r#"type="body" idx="1""#,
        Some((457_200, 1_600_200, 8_229_600, 4_525_963)),
        "Master body",
    )]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let element = find_text_box_with_text(page, "Hello");
    assert_geometry(element, 457_200, 1_600_200, 8_229_600, 4_525_963);
}

#[test]
fn test_subtitle_placeholder_falls_back_to_master_body() {
    // `subTitle` has no direct master counterpart; it must normalize to the
    // master `body` placeholder when the layout provides no geometry.
    let slide = make_slide_with_shapes(&[make_placeholder_sp(
        r#"type="subTitle" idx="1""#,
        None,
        "Hello",
    )]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp(
        r#"type="subTitle" idx="1""#,
        None,
        "Layout subtitle",
    )]);
    let master = make_master_with_shapes(&[make_placeholder_sp(
        r#"type="body" idx="1""#,
        Some((1_371_600, 3_886_200, 6_400_800, 1_752_600)),
        "Master body",
    )]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let element = find_text_box_with_text(page, "Hello");
    assert_geometry(element, 1_371_600, 3_886_200, 6_400_800, 1_752_600);
}

#[test]
fn test_footer_placeholder_matches_master_by_type_despite_idx_mismatch() {
    // Real decks give the footer different idx values on each level
    // (layout idx="11", master idx="4"); the footer family matches by type.
    let slide = make_slide_with_shapes(&[make_placeholder_sp(
        r#"type="ftr" sz="quarter" idx="11""#,
        None,
        "Prislista",
    )]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp(
        r#"type="ftr" sz="quarter" idx="11""#,
        None,
        "Layout footer",
    )]);
    let master = make_master_with_shapes(&[make_placeholder_sp(
        r#"type="ftr" sz="quarter" idx="4""#,
        Some((3_124_200, 6_356_350, 2_895_600, 365_125)),
        "Master footer",
    )]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let element = find_text_box_with_text(page, "Prislista");
    assert_geometry(element, 3_124_200, 6_356_350, 2_895_600, 365_125);
}

// ── Explicit slide geometry wins ─────────────────────────────────────

#[test]
fn test_placeholder_with_explicit_xfrm_keeps_own_geometry() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(
        r#"type="title""#,
        Some((914_400, 914_400, 3_657_600, 914_400)),
        "Hello",
    )]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp(
        r#"type="title""#,
        Some((457_200, 274_638, 8_229_600, 1_143_000)),
        "Layout title",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let element = find_text_box_with_text(page, "Hello");
    assert_geometry(element, 914_400, 914_400, 3_657_600, 914_400);
}

// ── Picture placeholder ──────────────────────────────────────────────

/// Build a PPTX with one slide (with an image), one layout, and one master.
fn build_test_pptx_with_layout_master_and_image(
    slide_xml: &str,
    layout_xml: &str,
    master_xml: &str,
    image_extension: &str,
    image_bytes: &[u8],
) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = FileOptions::default();

    let ct = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="{image_extension}" ContentType="image/{image_extension}"/><Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/><Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/></Types>"#
    );
    zip.start_file("[Content_Types].xml", opts).unwrap();
    zip.write_all(ct.as_bytes()).unwrap();

    zip.start_file("_rels/.rels", opts).unwrap();
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#,
    )
    .unwrap();

    let pres = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:sldSz cx="{SLIDE_CX}" cy="{SLIDE_CY}"/><p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst></p:presentation>"#,
    );
    zip.start_file("ppt/presentation.xml", opts).unwrap();
    zip.write_all(pres.as_bytes()).unwrap();

    zip.start_file("ppt/_rels/presentation.xml.rels", opts)
        .unwrap();
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/></Relationships>"#,
    )
    .unwrap();

    zip.start_file("ppt/slides/slide1.xml", opts).unwrap();
    zip.write_all(slide_xml.as_bytes()).unwrap();

    zip.start_file("ppt/slides/_rels/slide1.xml.rels", opts)
        .unwrap();
    zip.write_all(
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/><Relationship Id="rId10" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.{image_extension}"/></Relationships>"#
        )
        .as_bytes(),
    )
    .unwrap();

    zip.start_file("ppt/slideLayouts/slideLayout1.xml", opts)
        .unwrap();
    zip.write_all(layout_xml.as_bytes()).unwrap();

    zip.start_file("ppt/slideLayouts/_rels/slideLayout1.xml.rels", opts)
        .unwrap();
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/><Relationship Id="rId10" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/layout.png"/></Relationships>"#,
    )
    .unwrap();

    zip.start_file("ppt/slideMasters/slideMaster1.xml", opts)
        .unwrap();
    zip.write_all(master_xml.as_bytes()).unwrap();

    zip.start_file("ppt/media/layout.png", opts).unwrap();
    zip.write_all(&make_opaque_png()).unwrap();

    zip.start_file(format!("ppt/media/image1.{image_extension}"), opts)
        .unwrap();
    zip.write_all(image_bytes).unwrap();

    zip.finish().unwrap().into_inner()
}

#[test]
fn test_picture_placeholder_inherits_layout_geometry() {
    let pic = r#"<p:pic><p:nvPicPr><p:cNvPr id="3" name="Picture"/><p:cNvPicPr/><p:nvPr><p:ph type="pic" idx="1"/></p:nvPr></p:nvPicPr><p:blipFill><a:blip r:embed="rId10"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr/></p:pic>"#;
    let slide = make_slide_with_shapes(&[pic.to_string()]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp(
        r#"type="pic" idx="1""#,
        Some((2_286_000, 1_143_000, 4_572_000, 3_429_000)),
        "Layout picture caption",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master_and_image(
        &slide,
        &layout,
        &master,
        "bmp",
        &image_tests::make_test_bmp(),
    );

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let element = page
        .elements
        .iter()
        .find(|element| matches!(element.kind, FixedElementKind::Image(_)))
        .expect("no image element on page");
    assert_geometry(element, 2_286_000, 1_143_000, 4_572_000, 3_429_000);
}

/// An empty placeholder prints the picture that fills the layout's, which the
/// layout names as the slide names another of its own.
#[test]
fn test_an_empty_placeholder_prints_the_picture_that_fills_the_layouts() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(r#"type="pic" idx="1""#, None, "")]);
    let filled = make_filled_placeholder_sp(
        r#"type="pic" idx="1""#,
        (2_286_000, 1_143_000, 4_572_000, 3_429_000),
        "FFFFFF",
        "Click to add a picture",
    )
    .replace(
        r#"<a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill>"#,
        r#"<a:blipFill><a:blip r:embed="rId10"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>"#,
    );
    let data = build_test_pptx_with_layout_master_and_image(
        &slide,
        &make_layout_with_shapes(&[filled]),
        &make_master_with_shapes(&[]),
        "bmp",
        &image_tests::make_test_bmp(),
    );

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let pictures: Vec<_> = (page.elements.iter())
        .filter_map(|element| match &element.kind {
            FixedElementKind::Image(image) => Some((element, image)),
            _ => None,
        })
        .collect();
    assert_eq!(pictures.len(), 1);
    assert_geometry(pictures[0].0, 2_286_000, 1_143_000, 4_572_000, 3_429_000);
    assert_eq!(pictures[0].1.format, ImageFormat::Png);
}

// ── Picture placeholder shape geometry (issue #1373) ─────────────────

/// A layout picture placeholder that states its own outline: the "crop to
/// shape" a template applies to every photo dropped into it. Mirrors a real
/// template's `<a:noFill/>` and invisible outline.
fn make_shaped_picture_placeholder_sp(
    ph_attrs: &str,
    (x, y, cx, cy): (i64, i64, i64, i64),
    geometry_xml: &str,
) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Picture Placeholder"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph {ph_attrs}/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>{geometry_xml}<a:noFill/><a:ln w="387350"><a:noFill/></a:ln></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Click icon to add picture</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

/// A slide picture bound to a placeholder, with the given `<p:spPr>` body.
fn make_placeholder_pic(ph_attrs: &str, sp_pr_body: &str) -> String {
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="3" name="Picture"/><p:cNvPicPr/><p:nvPr><p:ph {ph_attrs}/></p:nvPr></p:nvPicPr><p:blipFill><a:blip r:embed="rId10"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{sp_pr_body}</p:spPr></p:pic>"#
    )
}

/// An opaque 16x16 PNG: large enough that its corners lie outside any
/// inscribed ellipse or centred triangle while its centre lies inside.
fn make_opaque_png() -> Vec<u8> {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        16,
        16,
        image::Rgba([200, 120, 40, 255]),
    ))
    .write_to(&mut png, image::ImageFormat::Png)
    .unwrap();
    png.into_inner()
}

fn first_image(page: &FixedPage) -> (&FixedElement, &ImageData) {
    let element = page
        .elements
        .iter()
        .find(|element| matches!(element.kind, FixedElementKind::Image(_)))
        .expect("no image element on page");
    (element, image_tests::get_image(element))
}

/// Alpha at the top-left corner and at the centre of a decoded image.
fn corner_and_centre_alpha(image: &ImageData) -> (u8, u8) {
    let decoded = image::load_from_memory(&image.data)
        .expect("image data decodes")
        .into_rgba8();
    let (width, height) = decoded.dimensions();
    (
        decoded.get_pixel(0, 0)[3],
        decoded.get_pixel(width / 2, height / 2)[3],
    )
}

const ELLIPSE_PRSTGEOM: &str = r#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#;

/// Issue #1373: a photo dropped into a template's circular picture placeholder
/// carries `<p:spPr/>` and inherits the layout's `ellipse` exactly as it
/// inherits the layout's position. Painting the whole raster leaves the
/// photo's rectangular canvas visible around the circle.
#[test]
fn test_picture_placeholder_inherits_the_layout_ellipse_clip() {
    let slide = make_slide_with_shapes(&[make_placeholder_pic(r#"type="pic" idx="14""#, "")]);
    let layout = make_layout_with_shapes(&[make_shaped_picture_placeholder_sp(
        r#"type="pic" idx="14""#,
        (1_772_412, 2_219_248, 2_414_016, 2_414_016),
        ELLIPSE_PRSTGEOM,
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master_and_image(
        &slide,
        &layout,
        &master,
        "png",
        &make_opaque_png(),
    );

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let (element, image) = first_image(page);
    assert_geometry(element, 1_772_412, 2_219_248, 2_414_016, 2_414_016);
    // An ellipse is baked into the alpha channel, never a Typst radius.
    assert_eq!(image.clip_shape, None);
    assert_eq!(image.format, ImageFormat::Png);
    let (corner, centre) = corner_and_centre_alpha(image);
    assert_eq!(
        corner, 0,
        "corner outside the inherited ellipse must be transparent"
    );
    assert_eq!(
        centre, 255,
        "centre inside the inherited ellipse must stay opaque"
    );
}

/// DrawingML inherits each shape property on its own: a picture that restates
/// its `<a:xfrm>` but stays silent on geometry still takes the layout's clip.
#[test]
fn test_picture_with_its_own_xfrm_still_inherits_the_layout_clip() {
    let slide = make_slide_with_shapes(&[make_placeholder_pic(
        r#"type="pic" idx="17""#,
        r#"<a:xfrm><a:off x="8005572" y="2196083"/><a:ext cx="2414016" cy="2414016"/></a:xfrm>"#,
    )]);
    let layout = make_layout_with_shapes(&[make_shaped_picture_placeholder_sp(
        r#"type="pic" idx="17""#,
        (100, 200, 1_000_000, 1_000_000),
        ELLIPSE_PRSTGEOM,
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master_and_image(
        &slide,
        &layout,
        &master,
        "png",
        &make_opaque_png(),
    );

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let (element, image) = first_image(page);
    assert_geometry(element, 8_005_572, 2_196_083, 2_414_016, 2_414_016);
    let (corner, centre) = corner_and_centre_alpha(image);
    assert_eq!(
        corner, 0,
        "the slide's own xfrm does not cancel the inherited clip"
    );
    assert_eq!(centre, 255);
}

/// A picture that states its own geometry has answered; the layout's ellipse
/// must not override a slide-side rectangle.
#[test]
fn test_a_picture_declared_geometry_overrides_the_layout_clip() {
    let png = make_opaque_png();
    let slide = make_slide_with_shapes(&[make_placeholder_pic(
        r#"type="pic" idx="14""#,
        r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#,
    )]);
    let layout = make_layout_with_shapes(&[make_shaped_picture_placeholder_sp(
        r#"type="pic" idx="14""#,
        (1_772_412, 2_219_248, 2_414_016, 2_414_016),
        ELLIPSE_PRSTGEOM,
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master_and_image(&slide, &layout, &master, "png", &png);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let (_, image) = first_image(page);
    assert_eq!(image.clip_shape, None);
    assert_eq!(
        image.data, png,
        "an unclipped rectangle keeps the original bytes"
    );
}

/// A layout picture placeholder can also be an `<a:custGeom>`; that path
/// inherits along the same chain and is baked into the alpha mask.
#[test]
fn test_picture_placeholder_inherits_the_layout_custom_geometry_mask() {
    let slide = make_slide_with_shapes(&[make_placeholder_pic(r#"type="pic" idx="14""#, "")]);
    let layout = make_layout_with_shapes(&[make_shaped_picture_placeholder_sp(
        r#"type="pic" idx="14""#,
        (1_772_412, 2_219_248, 2_414_016, 2_414_016),
        TRIANGLE_CUSTGEOM,
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master_and_image(
        &slide,
        &layout,
        &master,
        "png",
        &make_opaque_png(),
    );

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let (_, image) = first_image(page);
    assert_eq!(image.format, ImageFormat::Png);
    let (corner, centre) = corner_and_centre_alpha(image);
    assert_eq!(
        corner, 0,
        "the top-left corner lies outside the inherited triangle"
    );
    assert_eq!(centre, 255, "the centre lies inside the inherited triangle");
}

// ── Layout placeholder fill ──────────────────────────────────────────

/// Like `make_placeholder_sp`, but the shape carries a solid fill — the shape
/// property a colour band behind a title lives on.
fn make_filled_placeholder_sp(
    ph_attrs: &str,
    xfrm_emu: (i64, i64, i64, i64),
    fill_hex: &str,
    text: &str,
) -> String {
    let (x, y, cx, cy) = xfrm_emu;
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Placeholder"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph {ph_attrs}/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:solidFill><a:srgbClr val="{fill_hex}"/></a:solidFill></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

/// Every fill painted on the page, whatever element carries it. A filled box
/// with text renders as a text box with a background; without text it renders
/// as a shape. Both are the same ink, so the assertion is about the ink.
fn painted_fills(page: &FixedPage) -> Vec<Color> {
    page.elements
        .iter()
        .filter_map(|element| match &element.kind {
            FixedElementKind::Shape(shape) => shape.fill,
            FixedElementKind::TextBox(text_box) => text_box.fill,
            _ => None,
        })
        .collect()
}

fn element_with_fill(page: &FixedPage, fill: Color) -> &FixedElement {
    page.elements
        .iter()
        .find(|element| match &element.kind {
            FixedElementKind::Shape(shape) => shape.fill == Some(fill),
            FixedElementKind::TextBox(text_box) => text_box.fill == Some(fill),
            _ => false,
        })
        .expect("an element carries the inherited fill")
}

fn page_text(page: &FixedPage) -> String {
    fn block_text(blocks: &[Block]) -> String {
        blocks
            .iter()
            .map(|block| match block {
                Block::Paragraph(p) => p.runs.iter().map(|r| r.text.as_str()).collect::<String>(),
                _ => String::new(),
            })
            .collect()
    }
    page.elements
        .iter()
        .map(|element| match &element.kind {
            FixedElementKind::TextBox(tb) => block_text(&tb.content),
            _ => String::new(),
        })
        .collect()
}

/// A slide placeholder inherits its shape properties from the layout's
/// matching placeholder, so the colour band behind a title is declared there
/// while the slide carries only the text. The layout copy is not drawn — its
/// prompt text would come with it — so the fill has to reach the slide's own
/// shape (issue #856).
#[test]
fn test_layout_placeholder_fill_is_drawn_behind_the_slide_text() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(r#"type="title""#, None, "Hello")]);
    let layout = make_layout_with_shapes(&[make_filled_placeholder_sp(
        r#"type="title""#,
        (0, 5_367_528, 12_188_952, 1_490_472),
        "7048E8",
        "Click to edit title",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);

    assert!(
        painted_fills(page).contains(&Color::new(0x70, 0x48, 0xE8)),
        "the layout placeholder's fill must be drawn, got {:?}",
        painted_fills(page)
    );
    assert!(
        page_text(page).contains("Hello"),
        "the slide's own text must still render"
    );
    assert!(
        !page_text(page).contains("Click to edit title"),
        "the layout's prompt text must stay out of the output"
    );
}

/// The slide placeholder also inherits its geometry from the layout, so the
/// band lands on the layout's box.
#[test]
fn test_the_drawn_layout_placeholder_keeps_its_own_geometry() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(r#"type="title""#, None, "Hello")]);
    let layout = make_layout_with_shapes(&[make_filled_placeholder_sp(
        r#"type="title""#,
        (0, 5_367_528, 12_188_952, 1_490_472),
        "7048E8",
        "Click to edit title",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let band = element_with_fill(page, Color::new(0x70, 0x48, 0xE8));

    assert_geometry(band, 0, 5_367_528, 12_188_952, 1_490_472);
}

/// A layout placeholder with nothing to paint stays out of the output, so an
/// empty prompt box does not become a stray element.
#[test]
fn test_an_unfilled_layout_placeholder_still_draws_nothing() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(r#"type="title""#, None, "Hello")]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp(
        r#"type="title""#,
        Some((457_200, 274_638, 8_229_600, 1_143_000)),
        "Click to edit title",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);

    assert!(
        painted_fills(page).is_empty(),
        "nothing to paint means no fill, got {:?}",
        painted_fills(page)
    );
    assert!(!page_text(page).contains("Click to edit title"));
}

/// `<a:noFill/>` on the layout placeholder is an answer, not a gap: it must
/// end the chain rather than let the master's fill through. Without this, a
/// template's transparent subtitle boxes picked up the master's band.
#[test]
fn test_a_layout_no_fill_ends_the_inheritance_chain() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(
        r#"type="body" idx="1""#,
        None,
        "Subtitle",
    )]);
    let layout = make_layout_with_shapes(&[
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Placeholder"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="5367528"/><a:ext cx="12188952" cy="1490472"/></a:xfrm><a:noFill/></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Prompt</a:t></a:r></a:p></p:txBody></p:sp>"#
            .to_string(),
    ]);
    let master = make_master_with_shapes(&[make_filled_placeholder_sp(
        r#"type="body" idx="1""#,
        (0, 5_367_528, 12_188_952, 1_490_472),
        "7048E8",
        "Master prompt",
    )]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);

    assert!(
        !painted_fills(page).contains(&Color::new(0x70, 0x48, 0xE8)),
        "the layout's noFill must stop the master's band, got {:?}",
        painted_fills(page)
    );
}

/// With no `noFill` in the way, the master's fill does reach the slide — so
/// the test above is pinning the veto, not an inability to inherit at depth.
#[test]
fn test_a_master_fill_reaches_a_slide_through_a_silent_layout() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(
        r#"type="body" idx="1""#,
        None,
        "Subtitle",
    )]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp(
        r#"type="body" idx="1""#,
        Some((0, 5_367_528, 12_188_952, 1_490_472)),
        "Prompt",
    )]);
    let master = make_master_with_shapes(&[make_filled_placeholder_sp(
        r#"type="body" idx="1""#,
        (0, 5_367_528, 12_188_952, 1_490_472),
        "7048E8",
        "Master prompt",
    )]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);

    assert!(
        painted_fills(page).contains(&Color::new(0x70, 0x48, 0xE8)),
        "the master's fill must reach the slide, got {:?}",
        painted_fills(page)
    );
}

// ── Layout placeholder shape geometry ────────────────────────────────

/// Like `make_filled_placeholder_sp`, but the shape body carries the given
/// geometry XML (`<a:custGeom>…</a:custGeom>` or `<a:prstGeom …/>`) between
/// the `<a:xfrm>` and the fill — the shape of issue #1029's template panels.
fn make_shaped_filled_placeholder_sp(
    ph_attrs: &str,
    (x, y, cx, cy): (i64, i64, i64, i64),
    geometry_xml: &str,
    fill_hex: &str,
    text: &str,
) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Placeholder"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph {ph_attrs}/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>{geometry_xml}<a:solidFill><a:srgbClr val="{fill_hex}"/></a:solidFill></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

/// A right-triangle `<a:custGeom>`: distinctive enough that inheriting it is
/// unmistakable from a rectangle fallback.
const TRIANGLE_CUSTGEOM: &str = r#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="l" t="t" r="r" b="b"/><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="0" y="100"/></a:moveTo><a:lnTo><a:pt x="50" y="0"/></a:lnTo><a:lnTo><a:pt x="100" y="100"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#;

fn shape_kind_of_fill(page: &FixedPage, fill: Color) -> &ShapeKind {
    match &element_with_fill(page, fill).kind {
        FixedElementKind::Shape(shape) => &shape.kind,
        other => panic!("the fill must sit on a shape element, got {other:?}"),
    }
}

fn assert_is_the_triangle(kind: &ShapeKind) {
    let ShapeKind::Path { subpaths } = kind else {
        panic!("the inherited geometry must flatten to a path, got {kind:?}");
    };
    assert_eq!(subpaths.len(), 1, "one <a:path> yields one subpath");
    let expected: [(f64, f64); 3] = [(0.0, 1.0), (0.5, 0.0), (1.0, 1.0)];
    let vertices: &Vec<(f64, f64)> = &subpaths[0].vertices;
    for want in expected {
        assert!(
            vertices
                .iter()
                .any(|(x, y)| (x - want.0).abs() < 1e-6 && (y - want.1).abs() < 1e-6),
            "vertex {want:?} missing from {vertices:?}"
        );
    }
}

/// Issue #1029: the layout's title band is not a rectangle unless it says so.
/// The deck's blue panels are `<a:custGeom>` paths on the layout placeholder;
/// painting the inherited fill into the bounding box squared off every curved
/// corner. The path must inherit along the same chain as the fill.
#[test]
fn test_layout_placeholder_custom_geometry_shapes_the_inherited_fill() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(r#"type="title""#, None, "Hello")]);
    let layout = make_layout_with_shapes(&[make_shaped_filled_placeholder_sp(
        r#"type="title""#,
        (6_123_207, 0, 6_067_453, 6_857_999),
        TRIANGLE_CUSTGEOM,
        "32B5DF",
        "Click to edit title",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);

    assert_is_the_triangle(shape_kind_of_fill(page, Color::new(0x32, 0xB5, 0xDF)));
    assert!(page_text(page).contains("Hello"));
    // The text keeps to the rectangle the path states, here all of it.
    let (width, no_wrap) = page
        .elements
        .iter()
        .find_map(|element| match &element.kind {
            FixedElementKind::TextBox(text_box) => Some((element.width, text_box.no_wrap)),
            _ => None,
        })
        .expect("the title is a text box");
    assert!((width - 6_067_453.0 / 12_700.0).abs() < 0.01, "{width}");
    assert!(!no_wrap);
    assert!(!page_text(page).contains("Click to edit title"));
}

/// A slide that states its own geometry has answered; the layout's path must
/// not override it.
#[test]
fn test_a_slide_declared_geometry_overrides_the_layout_path() {
    let slide = make_slide_with_shapes(&[make_shaped_filled_placeholder_sp(
        r#"type="title""#,
        (0, 0, 2_000_000, 1_000_000),
        r#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#,
        "CD41B0",
        "Hello",
    )]);
    let layout = make_layout_with_shapes(&[make_shaped_filled_placeholder_sp(
        r#"type="title""#,
        (6_123_207, 0, 6_067_453, 6_857_999),
        TRIANGLE_CUSTGEOM,
        "32B5DF",
        "Click to edit title",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);

    assert!(
        matches!(
            shape_kind_of_fill(page, Color::new(0xCD, 0x41, 0xB0)),
            ShapeKind::Ellipse
        ),
        "the slide's own preset must win"
    );
}

/// A layout placeholder can also state a preset: a `roundRect` band must
/// inherit as a rounded rectangle, not fall back to the bounding box.
#[test]
fn test_a_layout_preset_geometry_inherits_like_a_custom_one() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(r#"type="title""#, None, "Hello")]);
    let layout = make_layout_with_shapes(&[make_shaped_filled_placeholder_sp(
        r#"type="title""#,
        (0, 0, 2_000_000, 1_000_000),
        r#"<a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>"#,
        "32B5DF",
        "Click to edit title",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);

    assert!(
        matches!(
            shape_kind_of_fill(page, Color::new(0x32, 0xB5, 0xDF)),
            ShapeKind::RoundedRectangle { .. }
        ),
        "a layout roundRect must inherit as a rounded rectangle"
    );
}

/// A silent layout chains into the master for shape geometry exactly as it
/// does for fill.
#[test]
fn test_a_master_shape_geometry_reaches_a_slide_through_a_silent_layout() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(r#"type="title""#, None, "Hello")]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp(r#"type="title""#, None, "Prompt")]);
    let master = make_master_with_shapes(&[make_shaped_filled_placeholder_sp(
        r#"type="title""#,
        (6_123_207, 0, 6_067_453, 6_857_999),
        TRIANGLE_CUSTGEOM,
        "32B5DF",
        "Master prompt",
    )]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);

    assert_is_the_triangle(shape_kind_of_fill(page, Color::new(0x32, 0xB5, 0xDF)));
}

// ── Slide → layout `<a:bodyPr>` inheritance ──────────────────────────

/// A placeholder `<p:sp>` whose `<a:bodyPr>` carries the given attributes.
/// `body_pr_attrs` is the raw attribute string (e.g. `anchor="b"`).
fn make_placeholder_sp_with_body_pr(
    ph_attrs: &str,
    xfrm_emu: Option<(i64, i64, i64, i64)>,
    body_pr_attrs: &str,
    text: &str,
) -> String {
    let sp_pr: String = match xfrm_emu {
        Some((x, y, cx, cy)) => format!(
            r#"<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm></p:spPr>"#
        ),
        None => "<p:spPr/>".to_string(),
    };
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Placeholder"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph {ph_attrs}/></p:nvPr></p:nvSpPr>{sp_pr}<p:txBody><a:bodyPr {body_pr_attrs}/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

fn text_box_of<'a>(page: &'a FixedPage, needle: &str) -> &'a TextBoxData {
    match &find_text_box_with_text(page, needle).kind {
        FixedElementKind::TextBox(text_box) => text_box,
        _ => unreachable!("find_text_box_with_text only matches text boxes"),
    }
}

/// The deck in issue #877 gives its footer placeholder a bare `<a:bodyPr/>`
/// on the slide while the layout placeholder declares `anchor="b"`. An
/// omitted attribute on a placeholder means "ask the layout", not "use the
/// built-in top anchor".
#[test]
fn test_placeholder_inherits_the_layout_body_pr_anchor() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(
        r#"type="ftr" sz="quarter" idx="10""#,
        None,
        "CONTOSO",
    )]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp_with_body_pr(
        r#"type="ftr" sz="quarter" idx="10""#,
        Some((795_528, 5_751_576, 4_956_048, 722_376)),
        r#"rtlCol="0" anchor="b""#,
        "Prompt",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    assert_eq!(
        text_box_of(page, "CONTOSO").vertical_align,
        TextBoxVerticalAlign::Bottom
    );
}

/// Triangulation for the test above: the same slide markup against a layout
/// that anchors to the centre must land on the centre, not on a fixed answer.
#[test]
fn test_placeholder_inherits_a_centre_anchor_too() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(r#"type="title""#, None, "Tittel")]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp_with_body_pr(
        r#"type="title""#,
        Some((7_955_280, 676_656, 3_666_744, 5_495_544)),
        r#"lIns="0" tIns="45720" rIns="0" bIns="45720" rtlCol="0" anchor="ctr""#,
        "Prompt",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    assert_eq!(
        text_box_of(page, "Tittel").vertical_align,
        TextBoxVerticalAlign::Center
    );
}

/// The slide's own `<a:bodyPr>` still wins where it states an attribute.
#[test]
fn test_a_slide_body_pr_anchor_overrides_the_layout() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp_with_body_pr(
        r#"type="title""#,
        None,
        r#"anchor="t""#,
        "Tittel",
    )]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp_with_body_pr(
        r#"type="title""#,
        Some((7_955_280, 676_656, 3_666_744, 5_495_544)),
        r#"rtlCol="0" anchor="ctr""#,
        "Prompt",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    assert_eq!(
        text_box_of(page, "Tittel").vertical_align,
        TextBoxVerticalAlign::Top
    );
}

/// Insets inherit on the same chain. The deck in issue #878 puts
/// `lIns="795528"` (62.64pt) on the layout title, where the built-in default
/// is 91440 EMU (7.2pt) — a 55.44pt difference in where the title starts.
#[test]
fn test_placeholder_inherits_the_layout_text_insets() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(r#"type="title""#, None, "Tittel")]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp_with_body_pr(
        r#"type="title""#,
        Some((0, 5_367_528, 12_188_952, 1_490_472)),
        r#"lIns="795528" tIns="338328" rtlCol="0""#,
        "Prompt",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let padding = text_box_of(page, "Tittel").padding;
    assert!(
        (padding.left - emu_to_pt(795_528)).abs() < 0.01,
        "left inset: got {}, want {}",
        padding.left,
        emu_to_pt(795_528)
    );
    assert!(
        (padding.top - emu_to_pt(338_328)).abs() < 0.01,
        "top inset: got {}, want {}",
        padding.top,
        emu_to_pt(338_328)
    );
    // `rIns`/`bIns` are absent from the layout too, so they keep the built-in
    // default rather than picking up the left/top values.
    assert!(
        (padding.right - emu_to_pt(91_440)).abs() < 0.01,
        "right inset: got {}, want the 91440 EMU default",
        padding.right
    );
}

/// A layout that states nothing passes the question on to the master.
#[test]
fn test_placeholder_body_pr_falls_back_to_the_master() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(
        r#"type="ftr" sz="quarter" idx="10""#,
        None,
        "CONTOSO",
    )]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp_with_body_pr(
        r#"type="ftr" sz="quarter" idx="10""#,
        Some((795_528, 5_751_576, 4_956_048, 722_376)),
        r#"rtlCol="0""#,
        "Prompt",
    )]);
    let master = make_master_with_shapes(&[make_placeholder_sp_with_body_pr(
        r#"type="ftr" sz="quarter" idx="3""#,
        Some((795_528, 5_751_576, 4_956_048, 722_376)),
        r#"rtlCol="0" anchor="ctr""#,
        "Master prompt",
    )]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    assert_eq!(
        text_box_of(page, "CONTOSO").vertical_align,
        TextBoxVerticalAlign::Center
    );
}

/// A plain text box is not a placeholder and inherits nothing: the deck in
/// issue #877 draws one on top of the footer placeholder, and it must keep
/// the anchor it states itself.
#[test]
fn test_a_non_placeholder_text_box_inherits_no_body_pr() {
    let text_box = r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="TextBox"/><p:cNvSpPr txBox="1"><a:spLocks/></p:cNvSpPr><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="796918" y="5749741"/><a:ext cx="4959308" cy="721732"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Plain box</a:t></a:r></a:p></p:txBody></p:sp>"#.to_string();
    let slide = make_slide_with_shapes(&[text_box]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp_with_body_pr(
        r#"type="ftr" sz="quarter" idx="10""#,
        Some((795_528, 5_751_576, 4_956_048, 722_376)),
        r#"rtlCol="0" anchor="b""#,
        "Prompt",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    assert_eq!(
        text_box_of(page, "Plain box").vertical_align,
        TextBoxVerticalAlign::Top
    );
}

// ── Slide → layout `<a:xfrm>` rotation inheritance ───────────────────

/// A placeholder `<p:sp>` whose `<a:xfrm>` carries the given extra attributes
/// (e.g. `rot="16200000"`).
fn make_placeholder_sp_with_xfrm_attrs(
    ph_attrs: &str,
    xfrm_emu: (i64, i64, i64, i64),
    xfrm_attrs: &str,
    text: &str,
) -> String {
    let (x, y, cx, cy) = xfrm_emu;
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Placeholder"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph {ph_attrs}/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm {xfrm_attrs}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

/// A slide placeholder that omits `<a:xfrm>` inherits the layout's rotation
/// along with its position and size (issue #881). The deck there rotates the
/// footer strip 270° on the layout, and the slide states no transform at all.
#[test]
fn test_placeholder_inherits_the_layout_rotation() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(
        r#"type="ftr" sz="quarter" idx="25""#,
        None,
        "CONTOSO",
    )]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp_with_xfrm_attrs(
        r#"type="ftr" sz="quarter" idx="25""#,
        (-3_049_519, 3_049_522, 6_857_999, 758_952),
        r#"rot="16200000""#,
        "Prompt",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    let rotation = text_box_of(page, "CONTOSO")
        .shape_rotation_deg
        .expect("an inherited placeholder must carry the layout's rotation");
    assert!(
        (rotation - 270.0).abs() < 0.01,
        "expected 270 degrees, got {rotation}"
    );
}

/// Triangulation: a different layout angle must come through as that angle,
/// and a layout that states none must leave the placeholder unrotated.
#[test]
fn test_placeholder_rotation_follows_the_layout_angle() {
    for (xfrm_attrs, expected) in [(r#"rot="5400000""#, Some(90.0_f64)), ("", None)] {
        let slide =
            make_slide_with_shapes(&[make_placeholder_sp(r#"type="title""#, None, "Tittel")]);
        let layout = make_layout_with_shapes(&[make_placeholder_sp_with_xfrm_attrs(
            r#"type="title""#,
            (886_968, 1_627_632, 4_416_552, 685_800),
            xfrm_attrs,
            "Prompt",
        )]);
        let master = make_master_with_shapes(&[]);
        let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

        let doc = parse_document(&data);
        let page = first_fixed_page(&doc);
        match (text_box_of(page, "Tittel").shape_rotation_deg, expected) {
            (None, None) => {}
            (Some(actual), Some(want)) => assert!(
                (actual - want).abs() < 0.01,
                "expected {want} degrees, got {actual}"
            ),
            (actual, want) => panic!("expected {want:?}, got {actual:?}"),
        }
    }
}

/// A slide placeholder that states its own `<a:xfrm>` keeps its own transform,
/// rotation included — the layout's is not merged into it.
#[test]
fn test_a_placeholder_with_its_own_xfrm_keeps_its_own_rotation() {
    let slide = make_slide_with_shapes(&[make_placeholder_sp(
        r#"type="ftr" sz="quarter" idx="25""#,
        Some((100_000, 200_000, 3_000_000, 500_000)),
        "CONTOSO",
    )]);
    let layout = make_layout_with_shapes(&[make_placeholder_sp_with_xfrm_attrs(
        r#"type="ftr" sz="quarter" idx="25""#,
        (-3_049_519, 3_049_522, 6_857_999, 758_952),
        r#"rot="16200000""#,
        "Prompt",
    )]);
    let master = make_master_with_shapes(&[]);
    let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layout, &master);

    let doc = parse_document(&data);
    let page = first_fixed_page(&doc);
    assert_eq!(text_box_of(page, "CONTOSO").shape_rotation_deg, None);
}

// ── Shapes without a place ───────────────────────────────────────────

const PLACE: (i64, i64, i64, i64) = (3_000_000, 2_000_000, 4_000_000, 900_000);

/// Where the text "Hello" of `shape` prints, if it does.
fn printed_at(shape: &str, layout: &[String], master: &[String], all: bool) -> Option<(f64, f64)> {
    let slide = make_slide_with_shapes(&[shape.to_string()]);
    let data = build_test_pptx_with_layout_master(
        SLIDE_CX,
        SLIDE_CY,
        &slide,
        &make_layout_with_shapes(layout),
        &make_master_with_shapes(master),
    );
    let options = ConvertOptions {
        include_hidden_objects: all,
        ..Default::default()
    };
    let (doc, _) = PptxParser.parse(&data, &options).unwrap();
    let page = first_fixed_page(&doc);
    assert!(page.elements.len() < 2);
    (!page.elements.is_empty()).then(|| {
        let element = find_text_box_with_text(page, "Hello");
        (element.x, element.y)
    })
}

/// The shape with `xfrm` for all its `<p:spPr>`.
fn with_xfrm(shape: &str, xfrm: &str) -> String {
    let from = shape.find("<p:spPr").unwrap();
    let to = shape.find("<p:txBody>").unwrap();
    format!("{}<p:spPr>{xfrm}</p:spPr>{}", &shape[..from], &shape[to..])
}

#[test]
fn a_shape_without_a_place_prints_only_when_asked() {
    let holder = |attributes: &str| make_placeholder_sp(attributes, None, "Hello");
    let kinds = [
        r#"type="title""#,
        r#"type="ctrTitle""#,
        r#"type="subTitle" idx="1""#,
        r#"type="body" idx="1""#,
        r#"idx="1""#,
        r#"type="pic" idx="15""#,
        "",
    ];
    let nought = r#"<a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></a:xfrm>"#;
    for kind in kinds {
        assert_eq!(printed_at(&holder(kind), &[], &[], false), None, "{kind}");
        for xfrm in ["", "<a:xfrm/>", nought] {
            let shape = with_xfrm(&holder(kind), xfrm);
            assert_eq!(printed_at(&shape, &[], &[], false), None, "{kind} {xfrm}");
            assert_eq!(printed_at(&shape, &[], &[], true), Some((0.0, 0.0)));
        }
        // Any one number is a place.
        for xfrm in [
            r#"<a:xfrm><a:off x="1" y="0"/><a:ext cx="0" cy="0"/></a:xfrm>"#,
            r#"<a:xfrm><a:ext cx="4000000" cy="900000"/></a:xfrm>"#,
        ] {
            let shape = with_xfrm(&holder(kind), xfrm);
            assert!(
                printed_at(&shape, &[], &[], false).is_some(),
                "{kind} {xfrm}"
            );
        }
    }
    // A date, a footer and a number print in the slide's corner.
    for kind in ["dt", "ftr", "sldNum"] {
        let shape = holder(&format!(r#"type="{kind}" idx="11""#));
        assert_eq!(
            printed_at(&shape, &[], &[], false),
            Some((0.0, 0.0)),
            "{kind}"
        );
    }
    // A text box is left out as well.
    let text_box = holder("").replace("<p:ph />", "").replace("<p:ph/>", "");
    assert!(!text_box.contains("p:ph"));
    let text_box = with_xfrm(&text_box, "");
    assert_eq!(printed_at(&text_box, &[], &[], false), None);
    assert_eq!(printed_at(&text_box, &[], &[], true), Some((0.0, 0.0)));
}

#[test]
fn a_placeholder_takes_the_place_of_the_one_its_layout_holds() {
    let holder = |kind: &str, place| make_placeholder_sp(kind, place, "Hello");
    let layer = |kind: &str, place| [make_placeholder_sp(kind, place, "Prompt")];
    let (body, body_two) = (r#"type="body" idx="1""#, r#"type="body" idx="2""#);
    let at = Some((emu_to_pt(PLACE.0), emu_to_pt(PLACE.1)));
    let place = |shape: &str, layout: &[String], master: &[String]| {
        printed_at(&holder(shape, None), layout, master, false)
    };
    assert_eq!(place(body, &layer(body, Some(PLACE)), &[]), at);
    assert_eq!(place(r#"idx="1""#, &layer(body, Some(PLACE)), &[]), at);
    assert_eq!(
        place(body, &layer(body, None), &layer(body, Some(PLACE))),
        at
    );
    // Neither one of its type nor the master's own is asked.
    assert_eq!(place(body_two, &layer(body, Some(PLACE)), &[]), None);
    assert_eq!(place(body, &[], &layer(body, Some(PLACE))), None);
    let shape = holder(body_two, None);
    assert_eq!(printed_at(&shape, &layer(body, Some(PLACE)), &[], true), at);
    // One that PowerPoint cut off from its layout goes by the master.
    let orphan = r#"type="body" idx="4294967295""#;
    let elsewhere = Some((1, 1, 4_000_000, 900_000));
    let layout = layer(body, elsewhere);
    assert_eq!(place(orphan, &layout, &layer(body, Some(PLACE))), at);
    // An empty position is one, of nought, in the slide or the layout.
    for xfrm in [
        "<a:xfrm/>",
        "<a:xfrm rot=\"5400000\"/>",
        "<a:xfrm></a:xfrm>",
    ] {
        let shape = with_xfrm(&holder(body, None), xfrm);
        assert_eq!(
            printed_at(&shape, &layer(body, Some(PLACE)), &[], false),
            None
        );
    }
    let empty = [with_xfrm(&layer(body, None)[0], "<a:xfrm/>")];
    assert_eq!(place(body, &empty, &layer(body, Some(PLACE))), None);
}

#[test]
fn nought_in_a_group_is_the_groups_corner() {
    let group = |xfrm: &str| {
        let shape = make_placeholder_sp("", None, "Hello").replace("<p:ph />", "");
        format!(
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5000000" cy="3000000"/><a:chOff x="0" y="0"/><a:chExt cx="5000000" cy="3000000"/></a:xfrm></p:grpSpPr>{}</p:grpSp>"#,
            with_xfrm(&shape, xfrm)
        )
    };
    let nought = r#"<a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></a:xfrm>"#;
    for xfrm in ["<a:xfrm/>", nought] {
        assert_eq!(
            printed_at(&group(xfrm), &[], &[], false),
            Some((100.0, 100.0)),
            "{xfrm}"
        );
    }
    assert_eq!(printed_at(&group(""), &[], &[], false), None);
}

/// `shapes` in a group whose corner is at 100pt, twice as wide as it says.
fn grouped(shapes: &str) -> String {
    format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5000000" cy="3000000"/><a:chOff x="0" y="0"/><a:chExt cx="2500000" cy="1500000"/></a:xfrm></p:grpSpPr>{shapes}</p:grpSp>"#
    )
}

#[test]
fn a_placeholder_in_a_group_stands_where_the_layout_says() {
    let layer = |place| {
        [make_placeholder_sp(
            r#"type="body" idx="1""#,
            place,
            "Prompt",
        )]
    };
    let shape = grouped(&make_placeholder_sp(
        r#"type="body" idx="1""#,
        None,
        "Hello",
    ));
    let at = Some((emu_to_pt(PLACE.0), emu_to_pt(PLACE.1)));
    // On the slide, not in the group's own coordinates.
    assert_eq!(printed_at(&shape, &layer(Some(PLACE)), &[], false), at);
    assert_eq!(
        printed_at(&shape, &layer(None), &layer(Some(PLACE)), false),
        at
    );
    assert_eq!(printed_at(&shape, &[], &layer(Some(PLACE)), false), None);
}

#[test]
fn a_placeholder_in_a_layouts_group_is_a_shape_of_the_layout() {
    let held = |text| {
        [grouped(&make_placeholder_sp(
            r#"type="body" idx="1""#,
            Some(PLACE),
            text,
        ))]
    };
    let shape = make_placeholder_sp(r#"type="body" idx="1""#, None, "Lost");
    // It prints itself, prompt and all, and gives the slide's no place.
    assert!(printed_at(&shape, &held("Hello"), &[], false).is_some());
}

#[test]
fn a_position_may_be_a_measure_or_a_decimal() {
    let shape = make_placeholder_sp("", None, "Hello").replace("<p:ph />", "");
    let at = |x: &str, y: &str| {
        let place = format!(r#"<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="0" cy="0"/></a:xfrm>"#);
        printed_at(&with_xfrm(&shape, &place), &[], &[], false)
    };
    assert_eq!(at("1in", "2.54cm"), Some((72.0, 72.0)));
    assert_eq!(at("36pt", "25.4mm"), Some((36.0, 72.0)));
    assert_eq!(at("914400.0", "9.144e5"), Some((72.0, 72.0)));
    // Nobody knows where, but somewhere.
    for odd in ["abc", "1 mile", "NaN", "inf", "1e999", "in"] {
        assert!(at(odd, "0").is_some(), "{odd}");
    }
    assert_eq!(at("0.0", "0in"), None);
    assert_eq!(at("", ""), None);
    // The same on the layout.
    let layout = with_xfrm(
        &make_placeholder_sp(r#"idx="1""#, None, "Prompt"),
        r#"<a:xfrm><a:off x="1in" y="914400.0"/><a:ext cx="4in" cy="1in"/></a:xfrm>"#,
    );
    let shape = make_placeholder_sp(r#"idx="1""#, None, "Hello");
    assert_eq!(
        printed_at(&shape, &[layout], &[], false),
        Some((72.0, 72.0))
    );
}

#[test]
fn text_left_out_for_want_of_a_place_is_reported() {
    let warnings = |text: &str, all: bool| {
        let shape = make_placeholder_sp(r#"type="body" idx="1""#, None, text);
        let slide = make_slide_with_shapes(&[shape.clone(), shape]);
        let layer = make_layout_with_shapes(&[make_placeholder_sp("idx=\"9\"", None, "Prompt")]);
        let master = make_master_with_shapes(&[]);
        let data = build_test_pptx_with_layout_master(SLIDE_CX, SLIDE_CY, &slide, &layer, &master);
        let options = ConvertOptions {
            include_hidden_objects: all,
            ..Default::default()
        };
        let (_, warnings) = PptxParser.parse(&data, &options).unwrap();
        let reasons = warnings.iter().map(ToString::to_string);
        reasons
            .filter(|reason| reason.contains("--include-hidden-objects"))
            .collect::<Vec<_>>()
    };
    let reasons = warnings("Private words", false);
    assert_eq!(reasons.len(), 1);
    assert!(!reasons[0].contains("Private"));
    assert!(warnings(" ", false).is_empty());
    assert!(warnings("Private words", true).is_empty());
}

fn make_table(placeholder: &str, width: i64, height: i64) -> String {
    let cell = r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Cell</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>"#;
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="T"/><p:cNvGraphicFramePr/><p:nvPr>{placeholder}</p:nvPr></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="{width}" cy="{height}"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/><a:tblGrid><a:gridCol w="{width}"/></a:tblGrid><a:tr h="{height}">{cell}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

fn page_of(slide: &str, layout: &str) -> String {
    let data = build_test_pptx_with_layout_master(
        SLIDE_CX,
        SLIDE_CY,
        &make_slide_with_shapes(&[slide.to_string()]),
        &make_layout_with_shapes(&[layout.to_string()]),
        &make_master_with_shapes(&[]),
    );
    format!("{:?}", first_fixed_page(&parse_document(&data)).elements)
}

#[test]
fn a_cell_without_a_size_keeps_its_text() {
    // Without it, the table would not be laid out by PowerPoint's rules.
    assert!(page_of(&make_table("", 0, 0), "").contains("PowerPointTableCell"));
    assert!(page_of(&make_table("", 3_000_000, 0), "").contains("PowerPointTableCell"));
}

#[test]
fn a_layouts_table_placeholder_neither_prints_nor_gives_a_place() {
    let table = make_table(r#"<p:ph type="tbl" idx="5"/>"#, 3_000_000, 400_000);
    let shape = make_placeholder_sp(r#"type="body" idx="5""#, None, "Hello");
    assert_eq!(page_of(&shape, &table), "[]");
    // A table that holds no place prints with its layout, and one on a slide.
    let plain = make_table("", 3_000_000, 400_000);
    assert!(page_of("", &plain).contains("Cell"));
    assert!(page_of(&table, "").contains("Cell"));
}

/// What a layout's placeholder states of its outline, line and effects.
const STATED_PAINT: &str = r#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 40000"/></a:avLst></a:prstGeom><a:solidFill><a:srgbClr val="FFDD99"/></a:solidFill><a:ln w="50800"><a:solidFill><a:srgbClr val="CC4422"/></a:solidFill></a:ln><a:effectLst><a:glow rad="63500"><a:srgbClr val="8844CC"/></a:glow></a:effectLst>"#;

/// The page of a slide whose picture stands in a placeholder that states
/// `STATED_PAINT` and itself says `own`.
fn picture_in_painted_placeholder(own: &str) -> Document {
    let layout = make_shaped_picture_placeholder_sp(
        r#"type="pic" idx="14""#,
        (0, 0, 2_000_000, 1_000_000),
        STATED_PAINT,
    )
    .replace(r#"<a:noFill/><a:ln w="387350"><a:noFill/></a:ln>"#, "");
    parse_document(&build_test_pptx_with_layout_master_and_image(
        &make_slide_with_shapes(&[make_placeholder_pic(r#"type="pic" idx="14""#, own)]),
        &make_layout_with_shapes(&[layout]),
        &make_master_with_shapes(&[]),
        "png",
        &make_opaque_png(),
    ))
}

#[test]
fn a_picture_takes_the_line_fill_and_effects_of_its_placeholder() {
    let doc = picture_in_painted_placeholder("");
    let FixedElementKind::Effected(shown) = &first_fixed_page(&doc).elements[0].kind else {
        panic!("a glowing picture");
    };
    assert!(shown.effects.glow.is_some());
    // The placeholder's colour lies behind the picture.
    assert_eq!(shown.body.len(), 2, "{:?}", shown.body);
    let picture = image_tests::get_image(&shown.body[1]);
    let line = picture.stroke.as_ref().expect("the placeholder's line");
    assert_eq!(
        (line.width, line.color),
        (4.0, Color::new(0xCC, 0x44, 0x22))
    );
    assert!(matches!(
        picture.clip_shape,
        Some(crate::ir::ImageClipShape::RoundedRect(share)) if (share - 0.4).abs() < 1e-9
    ));
}

#[test]
fn what_a_picture_says_itself_counts_before_its_placeholder() {
    let own = r#"<a:noFill/><a:ln w="12700"/><a:effectLst/>"#;
    let doc = picture_in_painted_placeholder(own);
    let page = first_fixed_page(&doc);
    assert_eq!(page.elements.len(), 1);
    let line = first_image(page).1.stroke.as_ref().unwrap();
    assert_eq!(
        (line.width, line.color),
        (1.0, Color::new(0xCC, 0x44, 0x22))
    );

    let unlined = picture_in_painted_placeholder("<a:ln><a:noFill/></a:ln><a:effectLst/>");
    let page = first_fixed_page(&unlined);
    assert!(first_image(page).1.stroke.is_none());
}

#[test]
fn text_takes_the_effects_and_adjustments_of_its_placeholder() {
    let page_with = |paint: &str, slide_style: &str| {
        let sp_pr = format!(
            r#"<p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2000000" cy="1000000"/></a:xfrm>{paint}</p:spPr>"#
        );
        let ph = r#"type="body" idx="1""#;
        let layout = make_placeholder_sp(ph, None, "Prompt").replace("<p:spPr/>", &sp_pr);
        let slide = make_placeholder_sp(ph, None, "Hello")
            .replace("<p:spPr/>", &format!("<p:spPr/>{slide_style}"));
        parse_document(&build_test_pptx_with_layout_master(
            SLIDE_CX,
            SLIDE_CY,
            &make_slide_with_shapes(&[slide]),
            &make_layout_with_shapes(&[layout]),
            &make_master_with_shapes(&[]),
        ))
    };
    let doc = page_with(STATED_PAINT, "");
    let FixedElementKind::Effected(shown) = &first_fixed_page(&doc).elements[0].kind else {
        panic!("a glowing shape");
    };
    assert!(shown.effects.glow.is_some());
    let FixedElementKind::Shape(shape) = &shown.body[0].kind else {
        panic!("the shape first, got {:?}", shown.body[0].kind);
    };
    assert!(matches!(
        shape.kind,
        ShapeKind::RoundedRectangle { radius_fraction } if (radius_fraction - 0.4).abs() < 1e-9
    ));

    // A style of the slide's own counts first, even one without an effect.
    let none = r#"<p:style><a:lnRef idx="0"/><a:fillRef idx="0"/><a:effectRef idx="0"><a:srgbClr val="000000"/></a:effectRef><a:fontRef idx="minor"/></p:style>"#;
    let doc = page_with(STATED_PAINT, none);
    let elements = &first_fixed_page(&doc).elements;
    assert!(
        !(elements.iter()).any(|it| matches!(it.kind, FixedElementKind::Effected(_))),
        "{elements:?}"
    );
}

/// PowerPoint keeps the text of an oval inside it, painted or not.
#[test]
fn text_stays_inside_an_outline_nobody_paints() {
    let room = |preset: &str| {
        let layout = make_placeholder_sp(r#"type="body" idx="1""#, None, "Prompt").replace(
            "<p:spPr/>",
            &format!(
                r#"<p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2000000" cy="1000000"/></a:xfrm><a:prstGeom prst="{preset}"><a:avLst/></a:prstGeom></p:spPr>"#
            ),
        );
        let doc = parse_document(&build_test_pptx_with_layout_master(
            SLIDE_CX,
            SLIDE_CY,
            &make_slide_with_shapes(&[make_placeholder_sp(
                r#"type="body" idx="1""#,
                None,
                "Hello",
            )]),
            &make_layout_with_shapes(&[layout]),
            &make_master_with_shapes(&[]),
        ));
        let element = find_text_box_with_text(first_fixed_page(&doc), "Hello");
        let FixedElementKind::TextBox(text) = &element.kind else {
            unreachable!()
        };
        element.width - text.padding.left - text.padding.right
    };
    assert!(room("ellipse") < room("rect") * 0.8);
}

/// A style of the slide's own counts before all the layout states, even one
/// that paints nothing; the layout's own style counts after that.
#[test]
fn a_style_of_its_own_counts_before_the_layouts_paint() {
    let theme = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fmtScheme name=""><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="38100"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;
    let style = |index: u32| {
        format!(
            r#"<p:style><a:lnRef idx="{index}"><a:srgbClr val="0000FF"/></a:lnRef><a:fillRef idx="{index}"><a:srgbClr val="00FF00"/></a:fillRef><a:effectRef idx="0"><a:srgbClr val="000000"/></a:effectRef><a:fontRef idx="minor"/></p:style>"#
        )
    };
    let (green, blue) = (Color::new(0, 255, 0), Color::new(0, 0, 255));
    let gradient = r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFF00"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill>"#;
    let box_of = |paint: &str| {
        format!(
            r#"<p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2000000" cy="1000000"/></a:xfrm><a:prstGeom prst="rect"/>{paint}</p:spPr>"#
        )
    };
    let solid = r#"<a:solidFill><a:srgbClr val="FFDD99"/></a:solidFill><a:ln w="50800"><a:solidFill><a:srgbClr val="CC4422"/></a:solidFill></a:ln>"#;

    // What is painted: the fills, whether there is a gradient, the lines.
    let painted = |page: &FixedPage| {
        let (mut fills, mut has_gradient, mut lines) = (Vec::new(), false, Vec::new());
        for element in &page.elements {
            let stroke = match &element.kind {
                FixedElementKind::Shape(shape) => {
                    fills.extend(shape.fill.filter(|_| shape.gradient_fill.is_none()));
                    has_gradient |= shape.gradient_fill.is_some();
                    shape.stroke.as_ref()
                }
                FixedElementKind::TextBox(text) => {
                    fills.extend(text.fill);
                    text.stroke.as_ref()
                }
                FixedElementKind::Image(image) => image.stroke.as_ref(),
                _ => None,
            };
            let seen = stroke.filter(|line| line.style != crate::ir::BorderLineStyle::None);
            lines.extend(seen.map(|line| line.color));
        }
        (fills, has_gradient, lines)
    };
    let pages = |layout_paint: &str, layout_style: &str, own_style: &str| {
        let pic = r#"type="pic" idx="14""#;
        let body = r#"type="body" idx="1""#;
        let layout = |ph: &str| {
            make_placeholder_sp(ph, None, "Prompt").replace(
                "<p:spPr/>",
                &format!("{}{layout_style}", box_of(layout_paint)),
            )
        };
        let picture =
            make_placeholder_pic(pic, "").replace("</p:pic>", &format!("{own_style}</p:pic>"));
        let shape = make_placeholder_sp(body, None, "Hello")
            .replace("<p:spPr/>", &format!("<p:spPr/>{own_style}"));
        [(pic, picture), (body, shape)].map(|(ph, own)| {
            let deck = build_test_pptx_with_layout_master_and_image(
                &make_slide_with_shapes(&[own]),
                &make_layout_with_shapes(&[layout(ph)]),
                &make_master_with_shapes(&[]),
                "png",
                &make_opaque_png(),
            );
            painted(first_fixed_page(&parse_document(&theme_tests::with_theme(
                &deck, theme,
            ))))
        })
    };
    for (fills, has_gradient, lines) in pages(solid, "", &style(1)) {
        assert_eq!(
            (fills, has_gradient, lines),
            (vec![green], false, vec![blue])
        );
    }
    for painted in pages(solid, &style(1), &style(0)) {
        assert_eq!(painted, (vec![], false, vec![]));
    }
    // The layout's gradient is not lost to the layout's own style.
    for (fills, has_gradient, _) in pages(gradient, &style(1), "") {
        assert_eq!((fills, has_gradient), (vec![], true));
    }
}

/// PowerPoint writes text on one line where the outline gives it no room, off
/// the slide if need be; `include_hidden_objects` keeps it in the box.
#[test]
fn text_without_room_is_wrapped_when_nothing_may_be_hidden() {
    for geometry in [
        r#"<a:prstGeom prst="line"/>"#,
        r#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="0"/></a:lnTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#,
    ] {
        let layout = make_placeholder_sp(r#"type="body" idx="1""#, None, "Prompt").replace(
            "<p:spPr/>",
            &format!(
                r#"<p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2540000" cy="1270000"/></a:xfrm>{geometry}</p:spPr>"#
            ),
        );
        let data = build_test_pptx_with_layout_master(
            SLIDE_CX,
            SLIDE_CY,
            &make_slide_with_shapes(&[make_placeholder_sp(
                r#"type="body" idx="1""#,
                None,
                "Hello",
            )]),
            &make_layout_with_shapes(&[layout]),
            &make_master_with_shapes(&[]),
        );
        let is_wrapped = |all: bool| {
            let options = ConvertOptions {
                include_hidden_objects: all,
                ..ConvertOptions::default()
            };
            let (doc, _) = PptxParser.parse(&data, &options).unwrap();
            let element = find_text_box_with_text(first_fixed_page(&doc), "Hello");
            let FixedElementKind::TextBox(text) = &element.kind else {
                unreachable!()
            };
            !text.no_wrap && element.width > 199.0
        };
        assert_eq!([false, true].map(is_wrapped), [false, true], "{geometry}");
    }
}

/// A shape turned away by its camera shows its text mirrored if nothing
/// stands before it, and else not at all, with a warning.
#[test]
fn text_that_a_camera_hides_is_told_of_and_may_be_kept() {
    let fill = r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
    let deep = r#"<a:sp3d extrusionH="127000"/>"#;
    // How the text is shown, and whether there is a warning.
    let shown_with = |turn: u32, paint: &str, solid: &str, all: bool, is_texts: bool| {
        let shape = make_placeholder_sp(r#"type="body" idx="1""#, None, "Hello").replace(
            "<p:spPr/>",
            &format!(
                r#"<p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2540000" cy="1270000"/></a:xfrm><a:prstGeom prst="rect"/>{paint}<a:scene3d><a:camera prst="orthographicFront"><a:rot lat="0" lon="{turn}" rev="0"/></a:camera><a:lightRig rig="threePt" dir="t"/></a:scene3d>{solid}</p:spPr>"#
            ),
        );
        // The same camera, looking at the text alone.
        let scene = shape.find("<a:scene3d>").unwrap()..shape.find("</p:spPr>").unwrap();
        let shape = if is_texts {
            let body = format!("<a:bodyPr>{}</a:bodyPr>", &shape[scene.clone()]);
            shape
                .replace(&shape[scene], "")
                .replace("<a:bodyPr/>", &body)
        } else {
            shape
        };
        let data = build_test_pptx_with_layout_master(
            SLIDE_CX,
            SLIDE_CY,
            &make_slide_with_shapes(&[shape]),
            &make_layout_with_shapes(&[]),
            &make_master_with_shapes(&[]),
        );
        let options = ConvertOptions {
            include_hidden_objects: all,
            ..ConvertOptions::default()
        };
        let (doc, warnings) = PptxParser.parse(&data, &options).unwrap();
        let has_words =
            |text: &crate::ir::TextBoxData| format!("{:?}", text.content).contains("Hello");
        let seen = (first_fixed_page(&doc).elements.iter()).find_map(|it| match &it.kind {
            FixedElementKind::TextBox(text) if has_words(text) => Some("flat"),
            FixedElementKind::Projected(turned) => match &turned.element.kind {
                FixedElementKind::TextBox(text) if has_words(text) => {
                    let [a, b, c, d] = turned.matrix;
                    Some(if a * d < b * c { "mirrored" } else { "turned" })
                }
                _ => None,
            },
            _ => None,
        });
        let is_told = (warnings.iter()).any(|it| it.to_string().contains("3-D view hides"));
        (seen, is_told)
    };
    let shown =
        |turn: u32, paint: &str, solid: &str, all: bool| shown_with(turn, paint, solid, all, false);
    let (behind, side) = (10_800_000, 5_400_000);
    assert_eq!(shown(2_400_000, fill, deep, false), (Some("turned"), false));
    assert_eq!(shown(behind, "", deep, false), (Some("mirrored"), false));
    assert_eq!(shown(behind, fill, "", false), (Some("mirrored"), false));
    for (turn, solid) in [(behind, deep), (side, ""), (side, deep)] {
        assert_eq!(shown(turn, fill, solid, false), (None, true));
        assert_eq!(shown(turn, fill, solid, true), (Some("flat"), false));
    }
    assert_eq!(shown_with(side, fill, "", false, true), (None, true));
    assert_eq!(
        shown_with(side, fill, "", true, true),
        (Some("flat"), false)
    );
}

#[test]
fn an_adjustment_far_out_of_range_keeps_the_shape() {
    for value in ["-1e300", "1e300", "-100000000", "2147483647"] {
        for preset in [
            "roundRect",
            "homePlate",
            "chevron",
            "triangle",
            "rightArrow",
            "star5",
        ] {
            let layout = make_placeholder_sp(r#"type="body" idx="1""#, None, "Prompt");
            let shape = make_placeholder_sp(r#"type="body" idx="1""#, None, "Hello").replace(
                "<p:spPr/>",
                &format!(
                    r#"<p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2540000" cy="1270000"/></a:xfrm><a:prstGeom prst="{preset}"><a:avLst><a:gd name="adj" fmla="val {value}"/><a:gd name="adj1" fmla="val {value}"/></a:avLst></a:prstGeom><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></p:spPr>"#
                ),
            );
            let doc = parse_document(&build_test_pptx_with_layout_master(
                SLIDE_CX,
                SLIDE_CY,
                &make_slide_with_shapes(&[shape]),
                &make_layout_with_shapes(&[layout]),
                &make_master_with_shapes(&[]),
            ));
            for element in &first_fixed_page(&doc).elements {
                let FixedElementKind::Shape(shape) = &element.kind else {
                    continue;
                };
                match &shape.kind {
                    ShapeKind::RoundedRectangle { radius_fraction } => {
                        assert!((0.0..=0.5).contains(radius_fraction), "{preset} {value}");
                    }
                    ShapeKind::Polygon { vertices } => assert!(
                        (vertices.iter()).all(|(x, y)| x.abs() <= 3.0 && y.abs() <= 3.0),
                        "{preset} {value}: {vertices:?}"
                    ),
                    _ => {}
                }
            }
        }
    }
}
