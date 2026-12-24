//! What a slide's text takes from the presentation, its master and its theme.

use super::*;
use crate::ir::{PowerPointMarker, TextBoxData};

const NAMESPACES: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const COLOR_MAP: &str = r#"bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink""#;
/// One red pixel.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 2, 0, 0, 0, 0x90, 0x77, 0x53, 0xDE, 0, 0, 0, 0x0C, 0x49, 0x44, 0x41, 0x54,
    0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0, 0, 3, 1, 1, 0, 0xC9, 0xFE, 0x92, 0xEF, 0, 0, 0, 0, 0x49,
    0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// A deck of one slide. The presentation names a first master the slide does
/// not use; the slide's own is the second, with a theme of its own.
struct Deck {
    default_text_style: &'static str,
    text_styles: &'static str,
    layout_color_map: &'static str,
    layout_shapes: String,
    master_shapes: String,
    shapes: String,
}

impl Deck {
    fn of(shapes: impl Into<String>) -> Self {
        Self {
            default_text_style: "",
            text_styles: "",
            layout_color_map: "<a:masterClrMapping/>",
            layout_shapes: String::new(),
            master_shapes: String::new(),
            shapes: shapes.into(),
        }
    }

    fn text_boxes(&self) -> Vec<TextBoxData> {
        let relationships = |entries: &[(&str, &str)]| {
            let entries: String = entries
                .iter()
                .enumerate()
                .map(|(index, (kind, target))| {
                    format!(
                        r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="{target}"/>"#,
                        index + 1
                    )
                })
                .collect();
            format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{entries}</Relationships>"#
            )
        };
        let tree = |shapes: &str| {
            format!("<p:cSld><p:spTree><p:nvGrpSpPr/><p:grpSpPr/>{shapes}</p:spTree></p:cSld>")
        };
        let theme = |major: &str, minor: &str| {
            theme_tests::make_theme_xml(&theme_tests::standard_theme_colors(), major, minor)
        };
        let parts: Vec<(&str, String)> = vec![
            ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#.to_string()),
            ("_rels/.rels", relationships(&[("officeDocument", "ppt/presentation.xml")])),
            ("ppt/presentation.xml", format!(
                r#"<p:presentation {NAMESPACES}><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst><p:sldSz cx="9144000" cy="6858000"/>{}</p:presentation>"#,
                self.default_text_style
            )),
            ("ppt/_rels/presentation.xml.rels", relationships(&[("slide", "slides/slide1.xml"), ("theme", "theme/theme1.xml")])),
            ("ppt/theme/theme1.xml", theme("First Major", "First Minor")),
            ("ppt/theme/theme2.xml", theme("Second Major", "Second Minor")),
            ("ppt/slides/slide1.xml", format!(
                r#"<p:sld {NAMESPACES}>{}</p:sld>"#, tree(&self.shapes)
            )),
            ("ppt/slides/_rels/slide1.xml.rels", relationships(&[("slideLayout", "../slideLayouts/slideLayout2.xml")])),
            ("ppt/slideLayouts/slideLayout2.xml", format!(
                r#"<p:sldLayout {NAMESPACES}>{}<p:clrMapOvr>{}</p:clrMapOvr></p:sldLayout>"#, tree(&self.layout_shapes), self.layout_color_map
            )),
            ("ppt/slideLayouts/_rels/slideLayout2.xml.rels", relationships(&[("slideMaster", "../slideMasters/slideMaster2.xml")])),
            ("ppt/slideMasters/slideMaster2.xml", format!(
                r#"<p:sldMaster {NAMESPACES}>{}<p:clrMap {COLOR_MAP}/>{}</p:sldMaster>"#, tree(&self.master_shapes), self.text_styles
            )),
            ("ppt/slideMasters/_rels/slideMaster2.xml.rels", relationships(&[("theme", "../theme/theme2.xml"), ("image", "../media/dot.png")])),
        ];
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (path, xml) in parts {
            zip.start_file(path, options).expect("a part should start");
            zip.write_all(xml.as_bytes())
                .expect("a part should be written");
        }
        zip.start_file("ppt/media/dot.png", options)
            .expect("a part should start");
        zip.write_all(PNG).expect("a part should be written");
        let data = zip.finish().expect("the deck should close").into_inner();

        let (document, _) = PptxParser
            .parse(&data, &ConvertOptions::default())
            .expect("the synthetic deck should parse");
        first_fixed_page(&document)
            .elements
            .iter()
            .filter_map(|element| match &element.kind {
                FixedElementKind::TextBox(text_box) => Some(text_box.clone()),
                _ => None,
            })
            .collect()
    }

    fn first_run(&self) -> TextStyle {
        let boxes = self.text_boxes();
        let text = boxes.first().expect("a text box");
        match text.content.first() {
            Some(Block::Paragraph(paragraph)) => paragraph.runs[0].style.clone(),
            Some(Block::List(list)) => list.items[0].content[0].runs[0].style.clone(),
            other => panic!("expected a paragraph, got {other:?}"),
        }
    }

    fn first_marker(&self) -> Option<PowerPointMarker> {
        let boxes = self.text_boxes();
        let body = boxes.first()?.powerpoint.as_deref()?;
        body.paragraphs.first()?.marker.clone()
    }
}

/// A shape holding `text`, a run's properties and nothing else.
fn shape(placeholder: &str, run_properties: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name=""/><p:cNvSpPr/><p:nvPr>{placeholder}</p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="3000000" cy="1000000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:p><a:r>{run_properties}<a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

#[test]
fn theme_fonts_come_from_the_slides_own_master() {
    let style = Deck::of(shape("", r#"<a:rPr><a:latin typeface="+mj-lt"/></a:rPr>"#)).first_run();
    assert_eq!(style.font_family.as_deref(), Some("Second Major"));
}

#[test]
fn a_text_box_follows_the_presentation_and_not_the_masters_other_style() {
    let other = r#"<p:txStyles><p:otherStyle><a:lvl1pPr><a:defRPr sz="3000"><a:latin typeface="Other"/></a:defRPr></a:lvl1pPr></p:otherStyle></p:txStyles>"#;
    let mut deck = Deck::of(shape("", ""));
    deck.text_styles = other;
    let style = deck.first_run();
    assert_eq!(style.font_size, Some(18.0));
    assert_eq!(style.font_family.as_deref(), Some("Second Minor"));

    deck.default_text_style = r#"<p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="1400"><a:latin typeface="Stated"/></a:defRPr></a:lvl1pPr></p:defaultTextStyle>"#;
    let style = deck.first_run();
    assert_eq!(style.font_size, Some(14.0));
    assert_eq!(style.font_family.as_deref(), Some("Stated"));
}

#[test]
fn text_is_kerned_by_default_only_where_the_file_has_no_list_style() {
    let built_in = Some(PairKerning::AtOrAbovePt(12.0));
    let mut text = Deck::of(shape("", ""));
    assert_eq!(text.first_run().pair_kerning, built_in);
    text.default_text_style = "<p:defaultTextStyle/>";
    assert_eq!(text.first_run().pair_kerning, None);

    for placeholder in [r#"<p:ph type="title"/>"#, r#"<p:ph idx="1"/>"#] {
        let mut deck = Deck::of(shape(placeholder, ""));
        assert_eq!(deck.first_run().pair_kerning, built_in);
        deck.text_styles = "<p:txStyles><p:titleStyle/><p:bodyStyle/></p:txStyles>";
        assert_eq!(deck.first_run().pair_kerning, None);
    }

    for (styles, table) in [
        ("<p:txStyles/>", built_in),
        ("<p:txStyles><p:otherStyle/></p:txStyles>", None),
        (
            "<p:txStyles><p:otherStyle></p:otherStyle></p:txStyles>",
            None,
        ),
    ] {
        let theme = ThemeData::default();
        let parsed = parse_master_text_styles(styles, &theme, &ColorMapData::default());
        assert_eq!(parsed.table.default_run.pair_kerning, table, "{styles}");
    }

    let stated = Deck::of(shape("", r#"<a:rPr kern="0"/>"#)).first_run();
    assert_eq!(stated.pair_kerning, Some(PairKerning::Never));
}

#[test]
fn placeholders_of_a_master_without_text_styles_keep_powerpoints_sizes() {
    let title = Deck::of(shape(r#"<p:ph type="title"/>"#, "")).first_run();
    assert_eq!(title.font_size, Some(44.0));
    assert_eq!(title.font_family.as_deref(), Some("Second Major"));

    let body = Deck::of(shape(r#"<p:ph idx="1"/>"#, ""));
    assert_eq!(body.first_run().font_size, Some(28.0));
    assert_eq!(body.first_marker().expect("a bullet").text, "\u{2022}");

    let subtitle = Deck::of(shape(r#"<p:ph type="subTitle" idx="1"/>"#, ""));
    assert_eq!(subtitle.first_run().font_size, Some(44.0));
    assert!(subtitle.first_marker().is_none());

    let mut empty = Deck::of(shape(r#"<p:ph type="title"/>"#, ""));
    empty.text_styles = "<p:txStyles><p:titleStyle/><p:bodyStyle/><p:otherStyle/></p:txStyles>";
    let title = empty.first_run();
    assert_eq!(title.font_size, Some(18.0));
    assert_eq!(title.font_family.as_deref(), Some("Arial"));
}

#[test]
fn a_slide_follows_its_layouts_color_map() {
    let mut deck = Deck::of(shape(
        "",
        r#"<a:rPr><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:rPr>"#,
    ));
    assert_eq!(deck.first_run().color, Some(Color::new(0, 0, 0)));
    deck.layout_color_map = r#"<a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>"#;
    assert_eq!(deck.first_run().color, Some(Color::new(255, 255, 255)));
}

#[test]
fn a_bullets_picture_is_looked_up_in_the_part_that_states_it() {
    let mut deck = Deck::of(shape(r#"<p:ph idx="1"/>"#, ""));
    deck.text_styles = r#"<p:txStyles><p:bodyStyle><a:lvl1pPr marL="100000" indent="-100000"><a:buBlip><a:blip r:embed="rId2"/></a:buBlip><a:defRPr sz="2000"/></a:lvl1pPr></p:bodyStyle></p:txStyles>"#;
    let picture = deck.first_marker().and_then(|marker| marker.picture);
    assert_eq!(&*picture.expect("a picture").data, PNG);
}

#[test]
fn the_paint_of_an_underline_or_an_outline_is_not_the_texts() {
    const RED: &str = r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
    let color = |properties: &str| Deck::of(shape("", properties)).first_run().color;
    let red = Some(Color::new(255, 0, 0));
    assert_ne!(
        color(&format!("<a:rPr><a:uFill>{RED}</a:uFill></a:rPr>")),
        red
    );
    assert_eq!(color(&format!("<a:rPr><a:ln/>{RED}</a:rPr>")), red);
}

#[test]
fn text_without_a_fill_is_transparent() {
    let style = Deck::of(shape("", "<a:rPr><a:noFill/></a:rPr>")).first_run();
    assert!(matches!(
        style.glyph_fill.as_deref(),
        Some(crate::ir::GlyphFill::Hollow)
    ));
}

#[test]
fn a_placeholder_without_type_or_index_is_set_as_the_layouts_title() {
    let mut deck = Deck::of(shape("<p:ph/>", ""));
    assert_eq!(deck.first_run().font_size, Some(28.0));
    deck.layout_shapes = shape(r#"<p:ph type="title"/>"#, "");
    assert_eq!(deck.first_run().font_size, Some(44.0));
    assert!(deck.first_marker().is_none());
}

#[test]
fn a_space_is_text_enough_for_a_bullet() {
    let bullet = r#"<a:pPr marL="100000" indent="-100000"><a:buChar char="*"/></a:pPr>"#;
    let marker = |text: &str| {
        Deck::of(shape("", "").replace(
            "<a:r><a:t>x</a:t></a:r>",
            &format!("{bullet}<a:r><a:t>{text}</a:t></a:r>"),
        ))
        .first_marker()
    };
    assert!(marker(" ").is_some());
    assert!(marker("").is_none());
}

#[test]
fn a_placeholder_without_a_layouts_still_follows_the_master() {
    let mut deck = Deck::of(shape(r#"<p:ph type="body" idx="4294967295"/>"#, ""));
    deck.master_shapes = shape(r#"<p:ph type="body" idx="1"/>"#, "").replace(
        "<a:bodyPr/>",
        r#"<a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr sz="1100"/></a:lvl1pPr></a:lstStyle>"#,
    );
    assert_eq!(deck.first_run().font_size, Some(11.0));
    // With an index the layout does not have, it does not.
    deck.shapes = shape(r#"<p:ph type="body" idx="7"/>"#, "");
    assert_eq!(deck.first_run().font_size, Some(28.0));
}

#[test]
fn text_in_a_shape_of_no_width_and_geometry_does_not_wrap() {
    let narrow = shape("", "").replace(r#"cx="3000000""#, r#"cx="0""#);
    let geometry = r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#;
    assert!(!Deck::of(narrow.clone()).text_boxes()[0].no_wrap);
    assert!(Deck::of(narrow.replace(geometry, "")).text_boxes()[0].no_wrap);
}

#[test]
fn a_line_break_keeps_its_own_size() {
    let text = shape("", "").replace(
        "</a:r>",
        r#"</a:r><a:br><a:rPr sz="4000"/></a:br><a:br/><a:r><a:rPr sz="900"/><a:t>y</a:t></a:r>"#,
    );
    let boxes = Deck::of(text).text_boxes();
    let Some(Block::Paragraph(paragraph)) = boxes[0].content.first() else {
        panic!("expected a paragraph");
    };
    let sizes: Vec<_> = paragraph
        .runs
        .iter()
        .map(|run| run.style.font_size)
        .collect();
    assert_eq!(sizes, [18.0, 40.0, 18.0, 9.0].map(Some));
}

#[test]
fn text_takes_a_named_color() {
    let text = shape("", "").replace(
        "<a:r>",
        r#"<a:r><a:rPr><a:solidFill><a:prstClr val="dkOrange"/></a:solidFill></a:rPr>"#,
    );
    let run = Deck::of(text).first_run();
    assert_eq!(run.color, Some(Color::new(255, 140, 0)));
}

#[test]
fn spacing_in_points_is_whole() {
    let text = shape("", "").replace(
        "<a:r>",
        r#"<a:pPr><a:lnSpc><a:spcPts val="2450"/></a:lnSpc><a:spcBef><a:spcPts val="749"/></a:spcBef><a:spcAft><a:spcPts val="375"/></a:spcAft></a:pPr><a:r>"#,
    );
    let boxes = Deck::of(text).text_boxes();
    let Some(Block::Paragraph(paragraph)) = boxes[0].content.first() else {
        panic!("expected a paragraph");
    };
    let style = &paragraph.style;
    assert!(
        matches!(style.line_spacing, Some(crate::ir::LineSpacing::Exact(points)) if points == 25.0)
    );
    assert_eq!(
        (style.space_before, style.space_after),
        (Some(7.0), Some(4.0))
    );
}

#[test]
fn a_line_ending_inside_a_run_is_one_character() {
    let text = |ending: &str| {
        let xml = shape("", "").replace("<a:t>x</a:t>", &format!("<a:t>a{ending}b</a:t>"));
        let boxes = Deck::of(xml).text_boxes();
        let Block::Paragraph(paragraph) = &boxes[0].content[0] else {
            panic!("expected a paragraph");
        };
        paragraph.runs[0].text.chars().count()
    };
    assert_eq!(text("\n"), 3);
    assert_eq!(text("\r\n"), 3);
}
