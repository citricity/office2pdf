//! Fills as PowerPoint paints them: backgrounds, groups, gradients and what a
//! placeholder takes from its layout.

use super::*;

fn page_of(slide: &str, layout: &str, master: &str) -> FixedPage {
    parse_first_page(&build_test_pptx_with_bg_layers(slide, layout, master))
}

fn shape_xml(attributes: &str, properties: &str) -> String {
    format!(
        r#"<p:sp{attributes}><p:nvSpPr><p:cNvPr id="2" name=""/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="2540000" cy="1270000"/></a:xfrm><a:prstGeom prst="rect"/>{properties}</p:spPr></p:sp>"#
    )
}

fn shapes(page: &FixedPage) -> Vec<&Shape> {
    page.elements
        .iter()
        .filter_map(|element| match &element.kind {
            FixedElementKind::Shape(shape) => Some(shape),
            _ => None,
        })
        .collect()
}

fn image(element: &FixedElement) -> &ImageData {
    let FixedElementKind::Image(image) = &element.kind else {
        panic!("{:?}", element.kind);
    };
    image
}

const INSET_PICTURE: &str = r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId9"><a:alphaModFix amt="50000"/></a:blip><a:srcRect l="25000"/><a:stretch><a:fillRect t="10000" b="-10000"/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>"#;

#[test]
fn a_background_picture_keeps_its_place_crop_and_opacity() {
    let page = page_of(
        &make_slide_xml(INSET_PICTURE, ""),
        &make_layout_xml(""),
        &make_master_xml(""),
    );
    let picture = image(&page.elements[0]);
    let rect = picture.fill_rect.expect("an inset");
    assert_eq!((rect.top, rect.bottom), (0.1, -0.1));
    assert_eq!(picture.crop.map(|crop| crop.left), Some(0.25));
    let pixels = image::load_from_memory(&picture.data).unwrap().into_rgba8();
    assert!(pixels.get_pixel(0, 0).0[3].abs_diff(128) <= 1);
}

#[test]
fn a_shape_showing_the_background_repeats_its_picture_in_place() {
    let page = page_of(
        &make_slide_xml(
            &make_picture_fill_bg(),
            &shape_xml(r#" useBgFill="1""#, "<a:ln><a:noFill/></a:ln>"),
        ),
        &make_layout_xml(""),
        &make_master_xml(""),
    );
    let element = &page.elements[1];
    let rect = image(element).fill_rect.expect("the page around the shape");
    let left = element.x + rect.left * element.width;
    let right = element.x + (1.0 - rect.right) * element.width;
    let bottom = element.y + (1.0 - rect.bottom) * element.height;
    assert!(left.abs() < 1e-6);
    assert!((right - page.size.width).abs() < 1e-6);
    assert!((bottom - page.size.height).abs() < 1e-6);
}

#[test]
fn a_mirrored_shape_shows_the_backgrounds_gradient_as_it_lies() {
    let background = r#"<p:bg><p:bgPr><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill></p:bgPr></p:bg>"#;
    let shape = shape_xml(r#" useBgFill="1""#, "").replace("<a:xfrm>", r#"<a:xfrm flipH="1">"#);
    let page = page_of(
        &make_slide_xml(background, &shape),
        &make_layout_xml(""),
        &make_master_xml(""),
    );
    let gradient = shapes(&page)[0].gradient_fill.as_ref().expect("a gradient");
    assert_eq!(gradient.angle, 0.0);
}

#[test]
fn a_page_without_a_background_takes_the_first_background_colour() {
    // A layout may turn the colours round for its slides.
    let layout = make_layout_xml("").replace(
        "</p:sldLayout>",
        r#"<p:clrMapOvr><a:overrideClrMapping bg1="accent1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:clrMapOvr></p:sldLayout>"#,
    );
    let theme = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:clrScheme name=""><a:accent1><a:srgbClr val="102030"/></a:accent1></a:clrScheme></a:themeElements></a:theme>"#;
    let data = with_theme(
        &build_test_pptx_with_bg_layers(&make_slide_xml("", ""), &layout, &make_master_xml("")),
        theme,
    );
    assert_eq!(
        parse_first_page(&data).background_color,
        Some(Color::new(0x10, 0x20, 0x30))
    );
}

/// The deck with a theme for its presentation.
fn with_theme(deck: &[u8], theme: &str) -> Vec<u8> {
    use std::io::Read;
    let mut from = zip::ZipArchive::new(Cursor::new(deck)).unwrap();
    let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = FileOptions::default();
    for index in 0..from.len() {
        let mut part = from.by_index(index).unwrap();
        let mut data = Vec::new();
        part.read_to_end(&mut data).unwrap();
        if part.name().unwrap() == "ppt/_rels/presentation.xml.rels" {
            let relationships = String::from_utf8(data).unwrap();
            data = relationships.replace("</Relationships>", r#"<Relationship Id="rId8" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/></Relationships>"#).into_bytes();
        }
        to.start_file(part.name().unwrap(), options).unwrap();
        to.write_all(&data).unwrap();
    }
    to.start_file("ppt/theme/theme1.xml", options).unwrap();
    to.write_all(theme.as_bytes()).unwrap();
    to.finish().unwrap().into_inner()
}

fn group(fill: &str, children: &str) -> String {
    format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="3" name=""/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/><a:chOff x="0" y="0"/><a:chExt cx="100" cy="100"/></a:xfrm>{fill}</p:grpSpPr>{children}</p:grpSp>"#
    )
}

fn fills_in(group: &str) -> Vec<Option<Color>> {
    let page = page_of(
        &make_slide_xml("", group),
        &make_layout_xml(""),
        &make_master_xml(""),
    );
    shapes(&page).iter().map(|shape| shape.fill).collect()
}

#[test]
fn shapes_take_the_fill_of_the_group_they_ask() {
    let red = r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
    let blue = r#"<a:solidFill><a:srgbClr val="0000FF"><a:lumMod val="100000"/></a:srgbClr></a:solidFill>"#;
    let asks = shape_xml("", "<a:grpFill/>");
    let (is_red, is_blue) = (Some(Color::new(255, 0, 0)), Some(Color::new(0, 0, 255)));
    assert_eq!(fills_in(&group(red, &asks)), [is_red]);
    // A group within asks the one around it, or has a fill of its own.
    let nested = [
        group("<a:grpFill/>", &asks),
        group("", &asks),
        group(blue, &asks),
    ]
    .concat();
    assert_eq!(fills_in(&group(red, &nested)), [is_red, is_red, is_blue]);
    assert_eq!(fills_in(&group("", &asks)), [None]);
}

#[test]
fn a_gradient_stop_keeps_its_opacity() {
    let fill = r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"><a:alpha val="25000"/></a:srgbClr></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill>"#;
    let page = page_of(
        &make_slide_xml("", &shape_xml("", fill)),
        &make_layout_xml(""),
        &make_master_xml(""),
    );
    let gradient = shapes(&page)[0].gradient_fill.as_ref().expect("a gradient");
    let alphas: Vec<Option<f64>> = gradient.stops.iter().map(|stop| stop.alpha).collect();
    assert_eq!(alphas, [Some(0.25), None]);
}

#[test]
fn a_placeholder_takes_its_layouts_outline() {
    let placeholder = |properties: &str| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="4" name=""/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="7"/></p:nvPr></p:nvSpPr><p:spPr>{properties}</p:spPr></p:sp>"#
        )
    };
    let layout = make_layout_xml("").replace(
        "</p:spTree>",
        &(placeholder(r#"<a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="ellipse"/><a:ln w="25400"><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#) + "</p:spTree>"),
    );
    let outline = |properties: &str| {
        let page = page_of(
            &make_slide_xml("", &placeholder(properties)),
            &layout,
            &make_master_xml(""),
        );
        shapes(&page)
            .first()
            .and_then(|shape| shape.stroke.clone())
            .filter(|stroke| stroke.style != BorderLineStyle::None)
            .map(|stroke| (stroke.width, stroke.color))
    };
    assert_eq!(outline(""), Some((2.0, Color::new(0, 255, 0))));
    assert_eq!(outline("<a:ln><a:noFill/></a:ln>"), None);
    assert_eq!(
        outline(r#"<a:ln><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:ln>"#),
        Some((2.0, Color::new(0, 0, 255)))
    );
    let styled = placeholder("").replace(
        "</p:sp>",
        r#"<p:style><a:lnRef idx="1"><a:srgbClr val="FF0000"/></a:lnRef></p:style></p:sp>"#,
    );
    let page = page_of(&make_slide_xml("", &styled), &layout, &make_master_xml(""));
    let stroke = shapes(&page)[0].stroke.clone().unwrap();
    assert_eq!(stroke.color, Color::new(255, 0, 0));
}

#[test]
fn a_picture_fill_that_says_no_mode_is_repeated() {
    let repeats = |mode: &str| {
        let fill = format!(r#"<a:blipFill><a:blip r:embed="rId9"/>{mode}</a:blipFill>"#);
        let page = page_of(
            &make_slide_xml("", &shape_xml("", &fill)),
            &make_layout_xml(""),
            &make_master_xml(""),
        );
        image(&page.elements[0]).format == ImageFormat::Png
    };
    assert!(repeats(""));
    assert!(repeats("<a:tile/>"));
    assert!(!repeats("<a:stretch/>"));
}

/// The overlay darkens the picture once that is recoloured, and is not
/// recoloured itself.
#[test]
fn an_overlay_lies_on_the_recoloured_picture() {
    let overlay = r#"<a:effectLst><a:fillOverlay blend="mult"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FF0000"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill></a:fillOverlay></a:effectLst>"#;
    let grey = r#"<a:blip r:embed="rId9"><a:grayscl/></a:blip><a:stretch/>"#;
    let filled = shape_xml("", &format!("<a:blipFill>{grey}</a:blipFill>{overlay}"));
    let picture = format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="5" name=""/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill>{grey}</p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm>{overlay}</p:spPr></p:pic>"#
    );
    for object in [filled, picture] {
        let page = page_of(
            &make_slide_xml("", &object),
            &make_layout_xml(""),
            &make_master_xml(""),
        );
        let shown = image::load_from_memory(&image(&page.elements[0]).data)
            .unwrap()
            .into_rgb8();
        let [red, green, blue] = shown.get_pixel(0, 0).0;
        assert!(red > 0 && green == 0 && blue == 0, "{red} {green} {blue}");
    }
}

const GRADIENT_LINE: &str = r#"<a:ln w="63500"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"><a:alpha val="0"/></a:srgbClr></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill></a:ln>"#;

/// Neither an image nor a text box can have a gradient for its line, so a
/// shape beside it does.
#[test]
fn a_gradient_line_goes_round_pictures_and_text() {
    let page = |shape: String| {
        page_of(
            &make_slide_xml("", &shape),
            &make_layout_xml(""),
            &make_master_xml(""),
        )
    };
    let filled = page(shape_xml(
        "",
        &format!(r#"<a:blipFill><a:blip r:embed="rId9"/><a:stretch/></a:blipFill>{GRADIENT_LINE}"#),
    ));
    assert!(image(&filled.elements[0]).stroke.is_none());
    let outline = &shapes(&filled)[0];
    assert_eq!(outline.stroke_gradient.as_ref().unwrap().stops.len(), 2);
    assert_eq!(outline.stroke_opacity, Some(0.0));

    let written = page(shape_xml("", GRADIENT_LINE).replace(
        "</p:sp>",
        "<p:txBody><a:bodyPr/><a:p><a:r><a:t>Word</a:t></a:r></a:p></p:txBody></p:sp>",
    ));
    assert!(shapes(&written)[0].stroke_gradient.is_some());
}

#[test]
fn a_picture_takes_what_its_style_says() {
    let picture = |properties: &str, blip: &str| {
        format!(
            r#"<p:pic><p:nvPicPr><p:cNvPr id="5" name=""/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill>{blip}</p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm>{properties}</p:spPr><p:style><a:lnRef idx="1"><a:srgbClr val="FF0000"/></a:lnRef><a:fillRef idx="1"><a:srgbClr val="00FF00"/></a:fillRef><a:effectRef idx="0"/></p:style></p:pic>"#
        )
    };
    let theme = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fmtScheme name=""><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="38100"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;
    let elements = |picture: String| {
        let deck = build_test_pptx_with_bg_layers(
            &make_slide_xml("", &picture),
            &make_layout_xml(""),
            &make_master_xml(""),
        );
        parse_first_page(&with_theme(&deck, theme)).elements
    };
    let line = |element: &FixedElement| {
        let stroke = image(element).stroke.as_ref()?;
        Some((stroke.width, stroke.color))
    };
    let red = Some((3.0, Color::new(255, 0, 0)));
    let embedded = r#"<a:blip r:embed="rId9"/>"#;
    let styled = elements(picture("", embedded));
    assert_eq!(styled.len(), 2);
    let FixedElementKind::Shape(behind) = &styled[0].kind else {
        panic!("{:?}", styled[0].kind);
    };
    assert_eq!(behind.fill, Some(Color::new(0, 255, 0)));
    assert_eq!(line(&styled[1]), red);
    let plain = elements(picture("<a:noFill/><a:ln><a:noFill/></a:ln>", embedded));
    assert_eq!((plain.len(), line(&plain[0])), (1, None));
    // One without an image keeps its line round the empty box.
    let missing = elements(picture("", ""));
    assert_eq!((missing.len(), line(&missing[0])), (1, red));
}

#[test]
fn a_custom_dash_keeps_its_lengths() {
    let line = r#"<a:ln w="25400"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:custDash><a:ds d="300000" sp="100000"/><a:ds d="50000" sp="200000"/></a:custDash></a:ln>"#;
    let page = page_of(
        &make_slide_xml("", &shape_xml("", line)),
        &make_layout_xml(""),
        &make_master_xml(""),
    );
    let stroke = shapes(&page)[0].stroke.clone().unwrap();
    assert_eq!(
        stroke.style,
        BorderLineStyle::Custom([300, 100, 50, 200, 0, 0, 0, 0])
    );
}

#[test]
fn a_placeholder_takes_its_layouts_paths_and_draws_no_line_of_its_own() {
    let placeholder = |properties: &str| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="4" name=""/><p:cNvSpPr/><p:nvPr><p:ph type="pic" idx="7"/></p:nvPr></p:nvSpPr><p:spPr>{properties}</p:spPr></p:sp>"#
        )
    };
    let paths = r#"<a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:custGeom><a:pathLst><a:path w="4" h="4"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="1" y="0"/></a:lnTo><a:lnTo><a:pt x="1" y="4"/></a:lnTo><a:close/></a:path><a:path w="4" h="4" fill="none"><a:moveTo><a:pt x="3" y="0"/></a:moveTo><a:lnTo><a:pt x="4" y="0"/></a:lnTo><a:lnTo><a:pt x="4" y="4"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
    let shapes_of = |layout: &str, slide: &str| {
        let layout =
            make_layout_xml("").replace("</p:spTree>", &(placeholder(layout) + "</p:spTree>"));
        let page = page_of(
            &make_slide_xml("", &placeholder(slide)),
            &layout,
            &make_master_xml(""),
        );
        shapes(&page).into_iter().cloned().collect::<Vec<_>>()
    };
    let inherited = shapes_of(paths, "");
    let filled: Vec<&Shape> = inherited.iter().filter(|it| it.fill.is_some()).collect();
    assert_eq!(filled.len(), 1);
    let ShapeKind::Path { subpaths, .. } = &filled[0].kind else {
        panic!("{:?}", filled[0].kind);
    };
    assert_eq!(subpaths.len(), 1);

    let own = r#"<a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="chevron"/>"#;
    assert!(shapes_of("", own).iter().all(|shape| {
        shape.stroke.as_ref().map(|stroke| stroke.style) == Some(BorderLineStyle::None)
    }));
}

#[test]
fn a_layouts_fill_counts_before_its_masters_none() {
    let title = |properties: &str| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name=""/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr>{properties}</p:spPr></p:sp>"#
        )
    };
    let place = r#"<a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm>"#;
    let within = |xml: String, shape: String| xml.replace("</p:spTree>", &(shape + "</p:spTree>"));
    let green = r#"<a:solidFill><a:srgbClr val="00CC99"/></a:solidFill>"#;
    let page = page_of(
        &make_slide_xml("", &title("")),
        &within(make_layout_xml(""), title(&format!("{place}{green}"))),
        &within(
            make_master_xml(""),
            title(&format!(
                r#"{place}<a:prstGeom prst="rect"/><a:noFill/><a:ln><a:noFill/></a:ln>"#
            )),
        ),
    );
    let fills: Vec<Option<Color>> = shapes(&page).iter().map(|shape| shape.fill).collect();
    assert_eq!(fills, [Some(Color::new(0, 0xCC, 0x99))]);
}
