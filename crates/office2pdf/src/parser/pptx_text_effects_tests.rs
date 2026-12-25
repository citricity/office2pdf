//! `ConvertOptions::disable_text_effects`: no picture or outline in the shape
//! of the words, and the words still there to be seen.

use super::*;
use crate::error::ConvertResult;

const RED_SHADOW: &str = r#"<a:outerShdw blurRad="50800" dist="101600" dir="2700000"><a:srgbClr val="CC0000"/></a:outerShdw>"#;
const EFFECTS: [&str; 7] = [
    RED_SHADOW,
    r#"<a:outerShdw dist="101600" dir="2700000"><a:srgbClr val="CC0000"/></a:outerShdw>"#,
    r#"<a:innerShdw blurRad="63500" dist="50800" dir="13500000"><a:srgbClr val="0000CC"/></a:innerShdw>"#,
    r#"<a:glow rad="139700"><a:srgbClr val="00AA00"/></a:glow>"#,
    r#"<a:reflection stA="55000" endA="300" endPos="45500" dir="5400000" sy="-100000" algn="bl"/>"#,
    r#"<a:prstShdw prst="shdw13" dist="101600" dir="2700000"><a:srgbClr val="CC0000"/></a:prstShdw>"#,
    r#"<a:softEdge rad="63500"/>"#,
];
const YELLOW: &str = r#"<a:solidFill><a:srgbClr val="FFDD88"/></a:solidFill>"#;
const BLUE: &str = r#"<a:solidFill><a:srgbClr val="224488"/></a:solidFill>"#;
const WHITE: &str = r#"<a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill>"#;

fn list(effects: &str) -> String {
    format!("<a:effectLst>{effects}</a:effectLst>")
}

/// A shape 500 points wide with one word in large letters.
fn shape(properties: &str, body: &str, run: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1000000" y="1000000"/><a:ext cx="6350000" cy="2000000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{properties}</p:spPr><p:txBody><a:bodyPr wrap="none">{body}</a:bodyPr><a:p><a:r><a:rPr lang="en-US" sz="6000">{run}</a:rPr><a:t>Gamma</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

fn group(effects: &str, shapes: &str) -> String {
    format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="1000000" y="1000000"/><a:ext cx="6350000" cy="2000000"/><a:chOff x="1000000" y="1000000"/><a:chExt cx="6350000" cy="2000000"/></a:xfrm>{effects}</p:grpSpPr>{shapes}</p:grpSp>"#
    )
}

fn convert(shapes: &str, plain: bool) -> ConvertResult {
    let slide = make_slide_xml(&[shapes.to_string()]);
    let deck = build_test_pptx(9_144_000, 6_858_000, &[slide]);
    let options = ConvertOptions {
        disable_text_effects: plain,
        ..ConvertOptions::default()
    };
    crate::convert_bytes(&deck, crate::config::Format::Pptx, &options).expect("the deck converts")
}

/// How many pictures a PDF holds, soft masks left out.
fn pictures(pdf: &[u8]) -> usize {
    let count = |needle: &[u8]| {
        pdf.windows(needle.len())
            .filter(|window| *window == needle)
            .count()
    };
    count(b"/Subtype/Image") + count(b"/Subtype /Image") - count(b"/SMask")
}

fn words(pdf: &[u8]) -> String {
    let text = pdf_extract::extract_text_from_mem(pdf).expect("the PDF reads");
    text.split_whitespace().collect()
}

fn unseen_warnings(result: &ConvertResult) -> usize {
    result
        .warnings
        .iter()
        .filter(|warning| warning.to_string().contains("cannot be seen"))
        .count()
}

#[test]
fn no_effect_copies_the_words_of_a_run_a_shape_or_a_group() {
    for effect in EFFECTS {
        let effect = list(effect);
        let lone = format!("{BLUE}{effect}");
        let filled = format!("{YELLOW}{effect}");
        for (case, shapes, stays) in [
            ("run", shape("", "", &lone), false),
            ("unfilled shape", shape(&effect, "", BLUE), false),
            ("filled shape", shape(&filled, "", BLUE), true),
            ("group", group(&effect, &shape("", "", BLUE)), false),
        ] {
            let result = convert(&shapes, true);
            let drawn: usize = pictures(&result.pdf);
            assert_eq!(words(&result.pdf), "Gamma", "{case} {effect}");
            assert_eq!(unseen_warnings(&result), 0, "{case} {effect}");
            if stays {
                let before: usize = pictures(&convert(&shapes, false).pdf);
                assert_eq!(drawn, before, "{case} {effect}");
            } else {
                assert_eq!(drawn, 0, "{case} {effect}");
            }
        }
    }
}

#[test]
fn raised_letters_are_plain_ones() {
    let scene = r#"<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d extrusionH="57150" contourW="12700"><a:bevelT w="38100" h="38100"/><a:contourClr><a:srgbClr val="00AA00"/></a:contourClr></a:sp3d>"#;
    let shapes = shape("", scene, BLUE);
    assert_eq!(pictures(&convert(&shapes, false).pdf), 1);
    let plain = convert(&shapes, true);
    assert_eq!(pictures(&plain.pdf), 0);
    assert_eq!(words(&plain.pdf), "Gamma");
}

#[test]
fn text_that_only_its_effect_showed_is_painted_or_reported() {
    let hollow = "<a:noFill/>";
    let clear =
        r#"<a:solidFill><a:srgbClr val="224488"><a:alpha val="0"/></a:srgbClr></a:solidFill>"#;
    let shadow = list(RED_SHADOW);
    let line = r#"<a:ln w="12700"><a:solidFill><a:srgbClr val="AA00AA"/></a:solidFill></a:ln>"#;
    for run in [
        format!("{hollow}{shadow}"),
        format!("{clear}{shadow}"),
        format!("{WHITE}{shadow}"),
        format!("{line}{hollow}"),
        format!("{line}{WHITE}"),
    ] {
        let result = convert(&shape("", "", &run), true);
        assert_eq!(unseen_warnings(&result), 0, "{run}");
        assert_eq!(words(&result.pdf), "Gamma", "{run}");
    }
    // A shape's own shadow took the form of its text.
    let result = convert(&shape(&shadow, "", hollow), true);
    assert_eq!(unseen_warnings(&result), 0);
    for run in [hollow, clear, WHITE] {
        let shapes = shape("", "", run);
        assert_eq!(unseen_warnings(&convert(&shapes, true)), 1, "{run}");
        assert_eq!(unseen_warnings(&convert(&shapes, false)), 0, "{run}");
    }
    // One without any fill is not in the PDF at all, as PowerPoint has it.
    assert_eq!(words(&convert(&shape("", "", clear), true).pdf), "");
    let dark = r#"<a:solidFill><a:srgbClr val="222222"/></a:solidFill>"#;
    assert_eq!(unseen_warnings(&convert(&shape(dark, "", WHITE), true)), 0);
}

#[test]
fn bent_wordart_is_set_in_real_letters() {
    let shadow = list(RED_SHADOW);
    for warp in ["textArchUp", "textWave1", "textButton", "textPlain"] {
        let body = format!(r#"<a:prstTxWarp prst="{warp}"><a:avLst/></a:prstTxWarp>"#);
        let shapes = shape("", &body, &format!("{BLUE}{shadow}"));
        let bent = convert(&shapes, false);
        let plain = convert(&shapes, true);
        assert_eq!(pictures(&plain.pdf), 0, "{warp}");
        assert_eq!(words(&plain.pdf), words(&bent.pdf), "{warp}");
        assert_eq!(unseen_warnings(&plain), 0, "{warp}");
        let hollow = shape("", &body, &format!("<a:noFill/>{shadow}"));
        assert_eq!(unseen_warnings(&convert(&hollow, true)), 0, "{warp}");
        let unseen = shape("", &body, "<a:noFill/>");
        assert_eq!(unseen_warnings(&convert(&unseen, true)), 1, "{warp}");
    }
}

#[test]
fn a_group_casts_no_shadow_of_an_underline() {
    let run = r#"sz="6000" u="sng" strike="sngStrike">"#;
    let shapes = shape("", "", BLUE).replace(r#"sz="6000">"#, run);
    assert!(shapes.contains("sngStrike"));
    let shapes = group(&list(RED_SHADOW), &shapes);
    assert_eq!(pictures(&convert(&shapes, false).pdf), 1);
    assert_eq!(pictures(&convert(&shapes, true).pdf), 0);
}

/// Two words, doubled letters and gaps, as programs that read the PDF find them.
#[test]
fn stretched_words_are_read_as_they_are() {
    let body = r#"<a:prstTxWarp prst="textPlain"><a:avLst/></a:prstTxWarp>"#;
    for (width, height) in [
        (1_500_000, 5_000_000),
        (3_000_000, 3_000_000),
        (7_000_000, 300_000),
    ] {
        let size = format!(r#"<a:ext cx="{width}" cy="{height}"/>"#);
        let shapes = shape("", body, BLUE)
            .replace("Gamma", "Anna Hammill")
            .replace(r#"<a:ext cx="6350000" cy="2000000"/>"#, &size);
        assert!(shapes.contains(&size));
        let pdf = convert(&shapes, true).pdf;
        let text = pdf_extract::extract_text_from_mem(&pdf).expect("the PDF reads");
        let words: Vec<&str> = text.split_whitespace().collect();
        assert_eq!(words, ["Anna", "Hammill"], "{width} by {height}");
        let scales = scales_of_text(&pdf);
        let (x, y) = scales;
        assert!((0.7..=1.81).contains(&(x / y)), "{scales:?}");
    }
}

/// How much the first text of a page is stretched along and across.
fn scales_of_text(pdf: &[u8]) -> (f64, f64) {
    let pdf = lopdf::Document::load_mem(pdf).expect("the PDF reads");
    let page = pdf.page_iter().next().expect("a page");
    let content = pdf.get_and_decode_page_content(page).expect("content");
    let mut scales: Vec<(f64, f64)> = vec![(1.0, 1.0)];
    for operation in &content.operations {
        let number = |index: usize| f64::from(operation.operands[index].as_float().unwrap());
        match operation.operator.as_str() {
            "q" => scales.push(*scales.last().unwrap()),
            "Q" => drop(scales.pop()),
            "cm" => {
                let scale = scales.last_mut().unwrap();
                *scale = (scale.0 * number(0).abs(), scale.1 * number(3).abs());
            }
            "Tj" | "TJ" => return *scales.last().unwrap(),
            _ => {}
        }
    }
    panic!("no text");
}

#[test]
fn text_under_something_is_reported() {
    let text = shape("", "", BLUE);
    let empty = |fill: &str| shape(fill, "", BLUE).replace("Gamma", "");
    let half = YELLOW.replace(r#""/>"#, r#""><a:alpha val="50000"/></a:srgbClr>"#);
    let small = r#"<a:ext cx="300000" cy="2000000"/>"#;
    let corner = empty(YELLOW).replace(r#"<a:ext cx="6350000" cy="2000000"/>"#, small);
    for (case, shapes, count) in [
        ("over it", format!("{text}{}", empty(YELLOW)), 1),
        ("under it", format!("{}{text}", empty(YELLOW)), 0),
        ("white on white", format!("{text}{}", empty(WHITE)), 1),
        ("half clear", format!("{text}{}", empty(&half)), 0),
        ("no fill", format!("{text}{}", empty("")), 0),
        ("a corner", format!("{text}{corner}"), 0),
    ] {
        assert_eq!(unseen_warnings(&convert(&shapes, true)), count, "{case}");
        assert_eq!(unseen_warnings(&convert(&shapes, false)), 0, "{case}");
    }
    // A fifth of it is a good part of a name.
    let more = corner.replace("300000", "900000");
    assert_eq!(unseen_warnings(&convert(&format!("{text}{more}"), true)), 1);
}

#[test]
fn lines_through_a_text_do_not_cover_it() {
    for rules in [
        r#"strike="sngStrike""#,
        r#"strike="dblStrike""#,
        r#"u="heavy" strike="dblStrike""#,
        r#"u="wavyDbl""#,
    ] {
        for size in ["1200", "12000"] {
            let run = format!(r#"sz="{size}" {rules}>"#);
            let shapes = shape("", "", BLUE).replace(r#"sz="6000">"#, &run);
            assert!(shapes.contains(rules));
            assert_eq!(unseen_warnings(&convert(&shapes, true)), 0, "{run}");
        }
    }
}

#[test]
fn text_barely_apart_from_its_ground_is_reported() {
    let run = |color: &str| shape("", "", &BLUE.replace("224488", color));
    assert_eq!(unseen_warnings(&convert(&run("E0E0E0"), true)), 1);
    assert_eq!(unseen_warnings(&convert(&run("C0C0C0"), true)), 0);
}
