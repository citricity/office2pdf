//! Decks no one would draw, which must still become a PDF.

use super::*;

/// The text of the one page a slide with these shapes prints as.
fn printed(shapes: &str) -> String {
    let slide = make_slide_xml(&[shapes.to_string()]);
    let deck = build_test_pptx(9_144_000, 6_858_000, &[slide]);
    let options = ConvertOptions::default();
    let result = crate::convert_bytes(&deck, crate::config::Format::Pptx, &options)
        .expect("the deck converts");
    pdf_extract::extract_text_from_mem(&result.pdf).expect("the PDF reads")
}

fn text_shape(properties: &str, body: &str, paragraphs: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="9000000" cy="6000000"/></a:xfrm>{properties}</p:spPr><p:txBody>{body}{paragraphs}</p:txBody></p:sp>"#
    )
}

#[test]
fn equations_nested_as_deep_as_is_allowed_compile() {
    let math = "http://schemas.openxmlformats.org/officeDocument/2006/math";
    for (open, close) in [
        ("<m:m><m:mr><m:e>", "</m:e></m:mr></m:m>"),
        ("<m:eqArr><m:e>", "</m:e></m:eqArr>"),
        ("<m:f><m:num>", "</m:num></m:f>"),
        ("<m:rad><m:e>", "</m:e></m:rad>"),
        ("<m:d><m:e>", "</m:e></m:d>"),
        ("<m:sSup><m:e>", "</m:e></m:sSup>"),
        ("<m:acc><m:e>", "</m:e></m:acc>"),
        ("<m:groupChr><m:e>", "</m:e></m:groupChr>"),
        ("<m:nary><m:e>", "</m:e></m:nary>"),
        ("<m:func><m:fName>", "</m:fName></m:func>"),
    ] {
        let equation = format!(
            r#"<a14:m xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><m:oMath xmlns:m="{math}">{}<m:r><m:rPr><m:sty m:val="b"/></m:rPr><m:t>ab</m:t></m:r>{}</m:oMath></a14:m>"#,
            open.repeat(50),
            close.repeat(50)
        );
        let body = r#"<a:bodyPr rot="600000" anchor="ctr"/>"#;
        // Hindi goes through the layout Typst has of its own.
        for beside in ["Beside", "\u{928}\u{92E}\u{938}\u{94D}\u{924}\u{947}"] {
            let paragraph = format!("<a:p><a:r><a:t>{beside}</a:t></a:r>{equation}</a:p>");
            let text = printed(&text_shape("", body, &paragraph));
            assert!(!text.trim().is_empty(), "{open}");
        }
    }
}

#[test]
fn a_paragraph_of_very_many_words_keeps_the_last() {
    let words = "w ".repeat(12_000);
    let paragraph = format!(r#"<a:p><a:r><a:rPr sz="100"/><a:t>{words}Finale</a:t></a:r></a:p>"#);
    let text = printed(&text_shape("", "<a:bodyPr/>", &paragraph));
    assert!(text.contains("Finale"));
}

#[test]
fn a_very_long_dotted_line_and_a_cut_of_very_many_lines_compile() {
    let dotted = r#"<a:p><a:pPr><a:tabLst><a:tab pos="900000000" algn="l"/></a:tabLst></a:pPr><a:r><a:rPr sz="100" u="dotted"/><a:t>Dots&#9;</a:t></a:r></a:p>"#;
    let text = printed(&text_shape("", r#"<a:bodyPr wrap="none"/>"#, dotted));
    assert!(text.contains("Dots"));

    let many = r#"<a:p><a:r><a:rPr sz="1800"/><a:t>Line</a:t></a:r></a:p>"#.repeat(12_000);
    let body = r#"<a:bodyPr vertOverflow="ellipsis"/>"#;
    assert!(printed(&text_shape("", body, &many)).contains("Line"));
}

#[test]
fn groups_with_effects_nested_many_times_compile() {
    let group = r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="3" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="9000000" cy="6000000"/><a:chOff x="0" y="0"/><a:chExt cx="9000000" cy="6000000"/></a:xfrm><a:effectLst><a:glow rad="63500"><a:srgbClr val="FF0000"/></a:glow></a:effectLst></p:grpSpPr>"#;
    let inner = text_shape(
        r#"<a:prstGeom prst="rect"/>"#,
        "<a:bodyPr/>",
        "<a:p><a:r><a:t>Inmost</a:t></a:r></a:p>",
    );
    let nested = format!("{}{inner}{}", group.repeat(20), "</p:grpSp>".repeat(20));
    assert!(printed(&nested).contains("Inmost"));
}

/// A soft edge replaces what it softens by a picture. Text on its own has
/// none, and text under one can still be found.
#[test]
fn text_with_a_soft_edge_is_still_text() {
    let paragraph = "<a:p><a:r><a:t>Heading</a:t></a:r></a:p>";
    for effect in [
        r#"<a:softEdge rad="63500"/>"#,
        // More than any bitmap could hold.
        r#"<a:softEdge rad="9000000000000000000"/>"#,
        r#"<a:innerShdw blurRad="9000000000000000000" dist="9000000000000000000"><a:srgbClr val="000000"/></a:innerShdw>"#,
    ] {
        for geometry in [
            "",
            r#"<a:solidFill><a:srgbClr val="FFFF00"/></a:solidFill>"#,
        ] {
            let properties = format!("{geometry}<a:effectLst>{effect}</a:effectLst>");
            let text = printed(&text_shape(&properties, "<a:bodyPr/>", paragraph));
            assert!(text.contains("Heading"), "{properties}");
        }
    }
}

/// A group's fill is copied into the shapes that take it, but not without end.
#[test]
fn a_large_fill_shared_by_very_many_shapes_is_not_copied_for_all() {
    let stops = r#"<a:gs pos="50000"><a:srgbClr val="FF0000"/></a:gs>"#.repeat(4_000);
    let shape = r#"<p:sp><p:nvSpPr><p:cNvPr id="4" name="S"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="90" cy="60"/></a:xfrm><a:prstGeom prst="rect"/><a:grpFill/></p:spPr></p:sp>"#;
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="3" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:gradFill><a:gsLst>{stops}</a:gsLst></a:gradFill></p:grpSpPr>{}</p:grpSp>"#,
        shape.repeat(2_000)
    );
    let slide = make_slide_xml(&[group]);
    let deck = build_test_pptx(9_144_000, 6_858_000, &[slide]);
    let started = std::time::Instant::now();
    PptxParser
        .parse(&deck, &ConvertOptions::default())
        .expect("the deck parses");
    assert!(started.elapsed().as_secs() < 60);
}

#[test]
fn compound_lines_and_turned_fills_of_odd_sizes_compile() {
    let clear = "<a:noFill/>";
    let gradient = r#"<a:gradFill rotWithShape="0"><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="99999999999" scaled="1"/></a:gradFill>"#;
    let pattern =
        r#"<a:pattFill prst="pct20"><a:fgClr><a:srgbClr val="FF0000"/></a:fgClr></a:pattFill>"#;
    let mut shapes = String::new();
    for (width, height) in [
        (0i64, 0i64),
        (0, 90_000),
        (1, 1),
        (900_000, 1),
        (9_000_000_000, 9),
    ] {
        for fill in [clear, gradient, pattern] {
            for (preset, line) in [
                ("rect", 1i64),
                ("star5", 20_116_800),
                ("roundRect", 99_999_999_999),
            ] {
                shapes += &format!(
                    r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="S"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm rot="1234567" flipH="1"><a:off x="0" y="0"/><a:ext cx="{width}" cy="{height}"/></a:xfrm><a:prstGeom prst="{preset}"><a:avLst><a:gd name="adj" fmla="val 99999999"/></a:avLst></a:prstGeom>{fill}<a:ln w="{line}" cmpd="tri"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:prstDash val="solid"/></a:ln></p:spPr></p:sp>"#
                );
            }
        }
    }
    let words = text_shape("", "<a:bodyPr/>", "<a:p><a:r><a:t>Words</a:t></a:r></a:p>");
    assert!(printed(&(shapes + &words)).contains("Words"));
}

#[test]
fn adjustments_that_are_no_numbers_compile() {
    let mut shapes = String::new();
    for value in ["NaN", "inf", "-1e999", "1e308", "", "x"] {
        for preset in ["roundRect", "snip1Rect", "rightArrow", "arc"] {
            shapes += &text_shape(
                &format!(
                    r#"<a:prstGeom prst="{preset}"><a:avLst><a:gd name="adj" fmla="val {value}"/><a:gd name="adj1" fmla="val {value}"/></a:avLst></a:prstGeom><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#
                ),
                "<a:bodyPr/>",
                "<a:p><a:r><a:t>Words</a:t></a:r></a:p>",
            );
        }
    }
    assert!(printed(&shapes).contains("Words"));
}
