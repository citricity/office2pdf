use quick_xml::events::Event;

use super::*;

/// What a reader makes of the content of one `w:pict`.
fn read(picture: &str) -> Vec<WordArt> {
    let mut word_art = WordArtReader::default();
    let mut reader = Reader::from_str(picture);
    loop {
        match reader.read_event().unwrap() {
            Event::Start(element) => word_art.start(&reader, &element, false),
            Event::Empty(element) => word_art.start(&reader, &element, true),
            Event::End(element) => word_art.end(element.local_name().as_ref()),
            Event::Eof => return word_art.finish_picture(),
            _ => {}
        }
    }
}

fn shape(style: &str, attributes: &str, text_path: &str, inner: &str) -> String {
    format!(
        r##"<v:shape type="#_x0000_t136" style="{style}" {attributes}>{inner}<v:textpath {text_path}/></v:shape>"##
    )
}

const SIZE: &str = "width:200pt;height:50pt";

/// The one shape in a picture and the style of its words.
fn only(picture: &str) -> (WarpedText, TextStyle) {
    let found = read(picture);
    let [art] = found.as_slice() else {
        panic!("{} shapes in {picture}", found.len());
    };
    let [element] = art.drawing.elements.as_slice() else {
        panic!("one element in {picture}");
    };
    let FixedElementKind::Warped(warped) = &element.kind else {
        panic!("a warped text in {picture}");
    };
    let style = runs_of(warped)[0].style.clone();
    (warped.as_ref().clone(), style)
}

fn runs_of(warped: &WarpedText) -> Vec<Run> {
    let FixedElementKind::TextBox(text_box) = &warped.element.kind else {
        panic!("a text box");
    };
    (text_box.content.iter())
        .flat_map(|block| match block {
            Block::Paragraph(paragraph) => paragraph.runs.clone(),
            _ => Vec::new(),
        })
        .collect()
}

#[test]
fn a_watermark_is_read_as_word_writes_it() {
    let picture = shape(
        "position:absolute;margin-left:0;margin-top:0;width:412.4pt;height:247.45pt;rotation:315;z-index:-251658752;mso-position-horizontal:center;mso-position-horizontal-relative:margin;mso-position-vertical:center;mso-position-vertical-relative:margin",
        r#"fillcolor="silver" stroked="f""#,
        r#"style="font-family:&quot;Calibri&quot;;font-size:1pt" string="SAMPLE""#,
        r#"<v:fill opacity=".5"/>"#,
    );
    let (warped, style) = only(&picture);
    assert_eq!(warped.preset, "textPlain");
    assert_eq!(warped.rotation_deg, 315.0);
    assert_eq!(
        (warped.element.width, warped.element.height),
        (412.4, 247.45)
    );
    assert_eq!(
        warped.word_art,
        Some(WordArtSetting {
            fit: WordFit::Lines,
            horizontal_align: Some(FrameAlign::Center),
            vertical_align: Some(FrameAlign::Center),
        })
    );
    assert_eq!(style.font_family.as_deref(), Some("Calibri"));
    assert_eq!(style.color, Some(Color::new(192, 192, 192)));
    assert_eq!(style.color_alpha, Some(0.5));
    assert!(style.glyph_outline.is_none() && style.glyph_fill.is_none());
    let anchor = read(&picture)[0].drawing.anchor.clone().unwrap();
    assert_eq!(anchor.wrap_mode, WrapMode::Behind);
    assert_eq!(anchor.horizontal_anchor, FrameAnchor::Margin);
    assert_eq!(anchor.vertical_anchor, FrameAnchor::Margin);
}

#[test]
fn a_shape_without_a_place_stands_on_the_line() {
    let found = read(&shape(SIZE, "", r#"string="Word""#, ""));
    assert!(found[0].drawing.anchor.is_none());
    let boxed = found[0].inline_box();
    assert_eq!((boxed.width, boxed.height), (200.0, 50.0));
}

/// An unset fill is white and an unset line black and 0.75 points wide.
#[test]
fn an_unset_fill_and_line_are_those_of_vml() {
    let (_, style) = only(&shape(SIZE, "", r#"string="Word""#, ""));
    assert_eq!(style.color, Some(Color::new(255, 255, 255)));
    let outline = style.glyph_outline.unwrap();
    assert_eq!((outline.width, outline.color), (0.75, Color::new(0, 0, 0)));
    assert_eq!(style.font_family.as_deref(), Some("Arial"));
}

#[test]
fn what_is_hidden_or_has_nothing_to_draw_is_left_out() {
    for picture in [
        shape(
            &format!("{SIZE};visibility:hidden"),
            "",
            r#"string="Word""#,
            "",
        ),
        shape(SIZE, r#"filled="f" stroked="f""#, r#"string="Word""#, ""),
        shape(SIZE, "", r#"string="  ""#, ""),
        shape("width:0;height:50pt", "", r#"string="Word""#, ""),
        shape("width:NaNpt;height:50pt", "", r#"string="Word""#, ""),
        shape("width:9e99pt;height:50pt", "", r#"string="Word""#, ""),
        shape("", "", r#"string="Word""#, ""),
        "<v:shape><v:textpath".to_string() + r#" string="Word"/></v:shape>"#,
        r#"<v:shape style="width:10pt;height:10pt"/>"#.to_string(),
    ] {
        assert!(read(&picture).is_empty(), "{picture}");
    }
}

#[test]
fn lines_break_and_blank_ones_stay() {
    let text = |string: &str| -> Vec<String> {
        let (warped, _) = only(&shape(SIZE, "", string, ""));
        runs_of(&warped).into_iter().map(|run| run.text).collect()
    };
    assert_eq!(text(r#"string="One&#10;&#10;Three""#), ["One", "", "Three"]);
    assert_eq!(text(r#"string="One&#13;Two""#), ["One", "Two"]);
    assert_eq!(text(r#"string="One&#13;&#10;Two""#), ["One", "Two"]);
}

#[test]
fn the_shape_type_states_what_the_shape_does_not() {
    let shape_type = |number: u32, attributes: &str| {
        format!(
            r##"<v:shapetype id="own" o:spt="{number}" {attributes}><v:textpath on="t"/></v:shapetype><v:shape type="#own" style="{SIZE}"><v:textpath string="Word" trim="t"/></v:shape>"##
        )
    };
    let (warped, style) = only(&shape_type(156, r#"adj="2809,10800" fillcolor="red""#));
    assert_eq!(warped.preset, "textWave1");
    assert_eq!(warped.word_art.unwrap().fit, WordFit::Ink);
    assert_eq!(style.color, Some(Color::new(255, 0, 0)));
    // The middle of a wave is upright.
    assert_eq!(warped.adjustments[1], ("adj2".to_string(), 0.0));
    for (number, preset) in [
        (24, "textPlain"),
        (25, "textStop"),
        (31, "textArchUp"),
        (136, "textPlain"),
        (144, "textArchUp"),
        (164, "vmlInflateTop"),
        (175, "textCanDown"),
        (202, "textPlain"),
        (999, "textPlain"),
    ] {
        assert_eq!(only(&shape_type(number, "")).0.preset, preset, "{number}");
    }
}

#[test]
fn every_shape_type_has_an_outline() {
    for number in 0..=200 {
        let (preset, _) = preset_of(Some(number));
        assert!(crate::render::is_known_warp(preset), "{preset}");
    }
}

#[test]
fn shapes_in_a_group_are_scaled_with_it() {
    let picture = format!(
        r#"<v:group style="position:absolute;margin-left:10pt;margin-top:20pt;width:300pt;height:100pt" coordorigin="1000,2000" coordsize="3000,1000">{}<v:rect style="left:1000;top:2000;width:10;height:10"/>{}</v:group>"#,
        shape(
            "position:absolute;left:1000;top:2000;width:1000;height:500",
            "",
            r#"string="One""#,
            ""
        ),
        shape(
            "position:absolute;left:2500;top:2500;width:1500;height:500",
            "",
            r#"string="Two""#,
            ""
        ),
    );
    let found = read(&picture);
    assert_eq!(found.len(), 1);
    let boxes: Vec<[f64; 4]> = (found[0].drawing.elements.iter())
        .map(|element| [element.x, element.y, element.width, element.height])
        .collect();
    assert_eq!(boxes, [[0.0, 0.0, 100.0, 50.0], [150.0, 50.0, 150.0, 50.0]]);
    let anchor = found[0].drawing.anchor.clone().unwrap();
    assert_eq!((anchor.offset_x, anchor.offset_y), (10.0, 20.0));
}

/// The words of a text box in a picture are text, not the shape's.
#[test]
fn a_text_box_inside_a_picture_is_not_looked_into() {
    let inner = shape(SIZE, "", r#"string="Inner""#, "");
    let picture = format!(
        r#"<v:shape style="{SIZE}"><v:textbox><w:txbxContent><v:textbox></v:textbox>{inner}</w:txbxContent></v:textbox></v:shape>"#
    );
    assert!(read(&picture).is_empty());
}

#[test]
fn deep_groups_end_cleanly() {
    let depth = 2_000;
    let open = r#"<v:group style="width:10pt;height:10pt" coordsize="10,10">"#;
    let picture = format!(
        "{}{}{}",
        open.repeat(depth),
        shape("width:5;height:5", "", r#"string="Word""#, ""),
        "</v:group>".repeat(depth)
    );
    assert!(read(&picture).len() <= 1);
}

#[test]
fn a_type_outlives_the_picture_that_defines_it() {
    let mut word_art = WordArtReader::default();
    let shape = shape(SIZE, "", r#"string="Word""#, "").replace("#_x0000_t136", "#own");
    let picture = format!(r#"<v:shapetype id="own" o:spt="144"></v:shapetype>{shape}"#);
    let mut presets: Vec<String> = Vec::new();
    for picture in [picture, shape] {
        let mut reader = Reader::from_str(&picture);
        loop {
            match reader.read_event().unwrap() {
                Event::Start(element) => word_art.start(&reader, &element, false),
                Event::Empty(element) => word_art.start(&reader, &element, true),
                Event::End(element) => word_art.end(element.local_name().as_ref()),
                Event::Eof => break,
                _ => {}
            }
        }
        for art in word_art.finish_picture() {
            if let FixedElementKind::Warped(warped) = &art.drawing.elements[0].kind {
                presets.push(warped.preset.clone());
            }
        }
    }
    assert_eq!(presets, ["textArchUp", "textArchUp"]);
}

#[test]
fn lengths_fractions_and_angles_have_the_units_of_vml() {
    for (length, points) in [
        ("72pt", 72.0),
        ("1in", 72.0),
        ("2.54cm", 72.0),
        ("25.4mm", 72.0),
        ("6pc", 72.0),
        ("72", 72.0),
        ("-3.5pt", -3.5),
    ] {
        let read = vml_length(length).unwrap();
        assert!((read - points).abs() < 0.01, "{length} is {read}");
    }
    assert_eq!(vml_length("wide"), None);
    assert_eq!(vml_fraction("32768f"), Some(0.5));
    assert_eq!(vml_fraction("50%"), Some(0.5));
    assert_eq!(vml_fraction(".5"), Some(0.5));
    assert_eq!(vml_angle("315"), Some(315.0));
    assert_eq!(vml_angle("2949120fd"), Some(45.0));
}

/// The colours of Word's own export: between red and blue, by default.
#[test]
fn a_gradient_is_blended_as_word_blends_it() {
    let stops = |fill: &str| -> Vec<GradientStop> {
        let inner = format!(r#"<v:fill color2="blue" {fill} type="gradient"/>"#);
        let (_, style) = only(&shape(
            SIZE,
            r#"fillcolor="red""#,
            r#"string="Word""#,
            &inner,
        ));
        match style.glyph_fill.as_deref() {
            Some(GlyphFill::Gradient(gradient)) => gradient.stops.clone(),
            fill => panic!("{fill:?}"),
        }
    };
    let blend = stops("");
    let middle = &blend[blend.len() / 2];
    assert_eq!(middle.position, 0.5);
    assert_eq!(middle.color, Color::new(186, 0, 186));
    assert_eq!(blend[0].color, Color::new(0, 0, 255));
    assert_eq!(blend.last().unwrap().color, Color::new(255, 0, 0));
    assert_eq!(stops(r#"method="none""#).len(), 2);
    let sigma = stops(r#"method="sigma""#);
    let middle = sigma[sigma.len() / 2].color;
    assert!(middle.r.abs_diff(middle.b) <= 1 && middle.r.abs_diff(128) <= 1);
    let focused = stops(r#"focus="50%" method="none""#);
    let colors: Vec<Color> = focused.iter().map(|stop| stop.color).collect();
    let (red, blue) = (Color::new(255, 0, 0), Color::new(0, 0, 255));
    assert_eq!(colors, [red, blue, red]);
    let listed = stops(r#"colors="0 red;.25 lime;1 blue""#);
    assert_eq!(listed[1].position, 0.75);
}

#[test]
fn a_shadow_is_cast_only_where_it_is_on() {
    let effects = |shadow: &str| {
        let (_, style) = only(&shape(SIZE, "", r#"string="Word""#, shadow));
        style.effects.and_then(|effects| effects.outer_shadow)
    };
    assert!(effects(r##"<v:shadow color="#868686"/>"##).is_none());
    let shadow = effects(r##"<v:shadow on="t" color="#868686" opacity=".5" offset="3pt,4pt"/>"##);
    let shadow = shadow.unwrap();
    assert_eq!((shadow.color, shadow.opacity), ([134, 134, 134], 0.5));
    assert!((shadow.pose.distance - 5.0).abs() < 1e-9);
}
