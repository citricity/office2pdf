//! Old-style WordArt and watermarks (`v:shape` with `v:textpath`) in whole
//! documents: their words are in the PDF, where Word draws them.

use super::hidden_drawing_tests::build_package;
use crate::config::{ConvertOptions, Format};
use crate::render::pdf::{PlacedTextRun, compiled_text_runs};

const WATERMARK_STYLE: &str = "position:absolute;margin-left:0;margin-top:0;width:300pt;height:100pt;rotation:315;z-index:-251658752;mso-position-horizontal:center;mso-position-horizontal-relative:margin;mso-position-vertical:center;mso-position-vertical-relative:margin";

fn word_art(style: &str, text: &str) -> String {
    format!(
        r##"<w:r><w:pict><v:shape type="#_x0000_t136" style="{style}" fillcolor="#c04020" stroked="f"><v:fill opacity=".5"/><v:textpath style="font-family:&quot;Libertinus Serif&quot;" string="{text}"/></v:shape></w:pict></w:r>"##
    )
}

fn paragraph(runs: &str) -> String {
    format!("<w:p>{runs}</w:p>")
}

fn text(text: &str) -> String {
    format!("<w:r><w:t>{text}</w:t></w:r>")
}

const PAGE_BREAK: &str = r#"<w:r><w:br w:type="page"/></w:r>"#;

fn pdf(package: &[u8], plain: bool) -> Vec<u8> {
    let options = ConvertOptions {
        disable_text_effects: plain,
        ..ConvertOptions::default()
    };
    let result = crate::convert_bytes(package, Format::Docx, &options);
    result.expect("the document converts").pdf
}

/// The words of a PDF in the order they are drawn, without the spaces.
fn words(pdf: &[u8]) -> String {
    let text = pdf_extract::extract_text_from_mem(pdf).expect("the PDF reads");
    text.split_whitespace().collect()
}

/// The runs of a page as they are laid out, before WordArt is stretched.
fn runs(package: &[u8], page: usize) -> Vec<PlacedTextRun> {
    use crate::parser::Parser;
    let (document, _) = crate::parser::docx::DocxParser
        .parse(package, &ConvertOptions::default())
        .unwrap();
    let source = crate::render::typst_gen::generate_typst(&document).unwrap();
    compiled_text_runs(&source.source, page).unwrap()
}

/// How many paths the pages fill or stroke.
fn painted_paths(pdf: &[u8]) -> usize {
    let pdf = lopdf::Document::load_mem(pdf).expect("the PDF reads");
    let paints = |content: &lopdf::content::Content| {
        let painted = |operation: &&lopdf::content::Operation| {
            matches!(operation.operator.as_str(), "f" | "f*" | "S" | "B" | "B*")
        };
        content.operations.iter().filter(painted).count()
    };
    let pages = pdf.get_pages().into_values();
    let on_pages = pages.map(|page| {
        let content = pdf.get_page_content(page);
        paints(&lopdf::content::Content::decode(&content).unwrap())
    });
    let in_forms = pdf.objects.values().filter_map(|object| {
        let stream = object.as_stream().ok()?;
        let subtype = stream.dict.get(b"Subtype").ok()?.as_name().ok()?;
        let content = stream.get_plain_content().ok()?;
        (subtype == b"Form").then(|| paints(&lopdf::content::Content::decode(&content).unwrap()))
    });
    on_pages.sum::<usize>() + in_forms.sum::<usize>()
}

#[test]
fn a_header_watermark_is_on_every_page() {
    let body = paragraph(&format!(
        "{}{PAGE_BREAK}{}{PAGE_BREAK}{}",
        text("First"),
        text("Second"),
        text("Third")
    ));
    let header = paragraph(&word_art(WATERMARK_STYLE, "Sample"));
    let package = build_package(&body, Some(&header));
    for plain in [false, true] {
        let words = words(&pdf(&package, plain));
        assert_eq!(words.matches("Sample").count(), 3, "{words}");
    }
    // It is behind the text, so drawn before it.
    for (page, body) in ["First", "Second", "Third"].into_iter().enumerate() {
        let runs = runs(&package, page);
        let at = |text: &str| runs.iter().position(|run| run.text == text);
        assert!(at("S").or(at("Sample")).unwrap() < at(body).unwrap());
    }
}

/// Word keeps a watermark in a content control of its gallery.
#[test]
fn a_watermark_in_a_content_control_is_read() {
    let header = format!(
        r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Watermarks"/></w:docPartObj></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#,
        paragraph(&word_art(WATERMARK_STYLE, "Sample"))
    );
    let package = build_package(&paragraph(&text("Body")), Some(&header));
    assert!(words(&pdf(&package, false)).contains("Sample"));
}

/// Its letters are outlines over the text by default, and real letters alone
/// where effects are off.
#[test]
fn plain_word_art_draws_no_outline() {
    let body = paragraph(&word_art("width:300pt;height:60pt", "Sample"));
    let package = build_package(&body, None);
    let (drawn, plain) = (pdf(&package, false), pdf(&package, true));
    assert!(painted_paths(&drawn) > 0);
    assert_eq!(painted_paths(&plain), 0);
    assert_eq!(words(&drawn), "Sample");
    assert_eq!(words(&plain), "Sample");
}

/// White letters with a black outline, as VML has them where nothing is said,
/// are to be seen without the outline too.
#[test]
fn plain_word_art_can_be_seen() {
    let art = word_art("width:300pt;height:60pt", "Sample")
        .replace(r##"fillcolor="#c04020" stroked="f""##, "")
        .replace(r#"<v:fill opacity=".5"/>"#, "");
    let package = build_package(&paragraph(&art), None);
    let options = ConvertOptions {
        disable_text_effects: true,
        ..ConvertOptions::default()
    };
    let result = crate::convert_bytes(&package, Format::Docx, &options).unwrap();
    assert_eq!(words(&result.pdf), "Sample");
    let warnings: Vec<String> = result.warnings.iter().map(ToString::to_string).collect();
    assert!(
        warnings
            .iter()
            .all(|warning| !warning.contains("cannot be seen")),
        "{warnings:?}"
    );
}

#[test]
fn word_art_is_read_wherever_it_stands() {
    let art = word_art("width:100pt;height:30pt", "Sample");
    let placed = word_art(
        "position:absolute;margin-left:20pt;margin-top:10pt;width:100pt;height:30pt",
        "Sample",
    );
    let drawing_box = format!(
        r#"<w:p><w:r><w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="page"><wp:posOffset>1270000</wp:posOffset></wp:positionH><wp:positionV relativeFrom="page"><wp:posOffset>1270000</wp:posOffset></wp:positionV><wp:extent cx="2540000" cy="1270000"/><wp:wrapNone/><wp:docPr id="1" name="B"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr txBox="1"/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2540000" cy="1270000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:txbx><w:txbxContent>{}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r></w:p>"#,
        paragraph(&art)
    );
    let vml_box = paragraph(&format!(
        r#"<w:r><w:pict><v:shape style="position:absolute;margin-left:10pt;margin-top:10pt;width:200pt;height:80pt"><v:textbox><w:txbxContent>{}</w:txbxContent></v:textbox></v:shape></w:pict></w:r>"#,
        paragraph(&art)
    ));
    let table = |content: &str| {
        format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:tcPr/>{}</w:tc></w:tr></w:tbl><w:p/>"#,
            paragraph(content)
        )
    };
    for (case, body) in [
        ("on a line", paragraph(&art)),
        ("placed", paragraph(&placed)),
        ("table cell", table(&art)),
        ("placed in a table cell", table(&placed)),
        (
            "hyperlink",
            paragraph(&format!(r#"<w:hyperlink w:anchor="x">{art}</w:hyperlink>"#)),
        ),
        (
            "placed in a hyperlink",
            paragraph(&format!(
                r#"<w:hyperlink w:anchor="x">{placed}</w:hyperlink>"#
            )),
        ),
        ("text box", drawing_box),
        ("old text box", vml_box),
    ] {
        let package = build_package(&body, None);
        for plain in [false, true] {
            let words = words(&pdf(&package, plain));
            assert_eq!(words, "Sample", "{case}, plain {plain}");
        }
    }
}

#[test]
fn hidden_and_deleted_word_art_is_not_drawn() {
    let art = word_art("width:100pt;height:30pt", "Sample");
    for body in [
        art.replace("<w:r>", "<w:r><w:rPr><w:vanish/></w:rPr>"),
        format!(r#"<w:del w:id="1" w:author="A">{art}</w:del>"#),
        word_art("width:100pt;height:30pt;visibility:hidden", "Sample"),
    ] {
        let package = build_package(&paragraph(&format!("{body}{}", text("Body"))), None);
        assert_eq!(words(&pdf(&package, false)), "Body");
    }
}

/// WordArt that states a place takes no room among the lines, and WordArt on a
/// line takes its height.
#[test]
fn only_word_art_on_a_line_moves_the_text() {
    let baseline = |art: &str| {
        let body = format!("{}{}", paragraph(art), paragraph(&text("Below")));
        let runs = runs(&build_package(&body, None), 0);
        let below = runs.iter().find(|run| run.text == "Below");
        below.unwrap().baseline_pt
    };
    let bare = baseline("");
    let placed = baseline(&word_art(
        "position:absolute;margin-left:20pt;margin-top:10pt;width:100pt;height:80pt",
        "Sample",
    ));
    assert!((placed - bare).abs() < 0.1, "{placed} and {bare}");
    let on_line = baseline(&word_art("width:100pt;height:80pt", "Sample"));
    assert!(on_line - bare > 60.0, "{on_line} and {bare}");
}

/// Values no document should have end in a page, not in a panic.
#[test]
fn absurd_measures_still_convert() {
    for style in [
        "width:NaN;height:infpt",
        "width:1e300pt;height:1pt",
        "width:-5pt;height:-5pt",
        "width:0.0001pt;height:0.0001pt",
        "position:absolute;margin-left:1e300pt;margin-top:NaN;width:10pt;height:10pt;rotation:1e300",
        "position:absolute;width:10pt;height:10pt;rotation:NaN;mso-position-horizontal:center",
    ] {
        let body = paragraph(&format!("{}{}", word_art(style, "Sample"), text("Body")));
        let package = build_package(&body, Some(&paragraph(&word_art(style, "Sample"))));
        for plain in [false, true] {
            assert!(words(&pdf(&package, plain)).contains("Body"), "{style}");
        }
    }
}

const RED: &str =
    "position:absolute;margin-left:200pt;margin-top:5pt;width:80pt;height:30pt;z-index:1";

/// Where the first run that starts with `text` is on a page.
fn place(package: &[u8], page: usize, text: &str) -> (f64, f64) {
    let runs = runs(package, page);
    let run = runs.iter().find(|run| run.text.starts_with(text));
    let run = run.unwrap_or_else(|| panic!("no {text:?} on page {page}"));
    (run.left_pt, run.baseline_pt)
}

fn assert_near(found: (f64, f64), wanted: (f64, f64)) {
    let is_near = (found.0 - wanted.0).abs() < 0.1 && (found.1 - wanted.1).abs() < 0.1;
    assert!(is_near, "{found:?} is not {wanted:?}");
}

/// WordArt that text keeps clear of.
fn wrapped(art: &str, kind: &str) -> String {
    let wrap = format!(
        r#"<w10:wrap xmlns:w10="urn:schemas-microsoft-com:office:word" type="{kind}"/><v:fill"#
    );
    art.replace("<v:fill", &wrap)
}

fn styled(properties: &str, runs: &str) -> String {
    format!("<w:p><w:pPr>{properties}</w:pPr>{runs}</w:p>")
}

/// Word's exports: WordArt anchored to a paragraph leaves all text where it is.
#[test]
fn anchored_word_art_moves_no_text() {
    let spaced = r#"<w:spacing w:before="240" w:after="200"/>"#;
    let side = |side: &str| format!(r#"<w:{side} w:val="single" w:sz="8" w:space="4"/>"#);
    let bordered = format!("<w:pBdr>{}{}</w:pBdr>", side("top"), side("bottom"));
    let art = word_art(RED, "Art");
    let wrapped = wrapped(&art, "square");
    for art in [&art, &wrapped] {
        for (properties, with_art) in [(spaced, 0), (spaced, 1), (bordered.as_str(), 1)] {
            let body = |art: &str| {
                let art = |at: usize| if at == with_art { art } else { "" };
                let paragraph = |at: usize, words: &str| {
                    styled(properties, &format!("{}{}", art(at), text(words)))
                };
                format!("{}{}", paragraph(0, "First"), paragraph(1, "Second"))
            };
            let plain = build_package(&body(""), None);
            let package = build_package(&body(art), None);
            for words in ["First", "Second"] {
                assert_near(place(&package, 0, words), place(&plain, 0, words));
            }
        }
    }
}

/// Word hangs a drawing from the end of the gap after the paragraph before,
/// however large its own paragraph's gap is.
#[test]
fn anchored_word_art_hangs_above_its_paragraphs_gap() {
    let body = |before: u32| {
        let after = r#"<w:spacing w:before="0" w:after="160"/>"#;
        let gap = format!(r#"<w:spacing w:before="{before}"/>"#);
        let runs = format!("{}{}", word_art(RED, "Art"), text("Second"));
        let package = format!("{}{}", styled(after, &text("First")), styled(&gap, &runs));
        build_package(&package, None)
    };
    assert_near(place(&body(600), 0, "A"), place(&body(0), 0, "A"));
}

/// A paragraph that goes to the next page takes its WordArt along.
#[test]
fn anchored_word_art_stays_with_its_paragraph() {
    let on_page = "position:absolute;margin-left:300pt;margin-top:300pt;width:80pt;height:30pt;z-index:1;mso-position-horizontal-relative:page;mso-position-vertical-relative:page";
    let free = [RED, on_page].map(|style| word_art(style, "Art"));
    let wrapped = wrapped(&free[0], "square");
    for art in [&free[0], &free[1], &wrapped] {
        let mut body: String = paragraph(&text("Line")).repeat(20);
        body += &styled(
            r#"<w:spacing w:before="12000"/>"#,
            &format!("{art}{}", text("Second")),
        );
        let package = build_package(&body, None);
        place(&package, 1, "Second");
        // There is no gap to hang above at the top of a page.
        assert!(place(&package, 1, "A").1 > 72.0);
    }
}

fn two_cells(second: &str) -> String {
    let cell = |content: &str| {
        format!(r#"<w:tc><w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr>{content}</w:tc>"#)
    };
    format!(
        r#"<w:tbl><w:tblPr><w:tblLayout w:type="fixed"/></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid><w:tr>{}{}</w:tr></w:tbl>"#,
        cell(&paragraph(&text("Left"))),
        cell(second)
    )
}

#[test]
fn word_art_is_aligned_in_its_cell() {
    let at = |alignment: &str| {
        let style = format!("{RED};mso-position-horizontal:{alignment}");
        let runs = format!("{}{}", word_art(&style, "Art"), text("Right"));
        let package = build_package(&two_cells(&paragraph(&runs)), None);
        (place(&package, 0, "A").0, place(&package, 0, "Right").0)
    };
    let ((left, cell), (centre, _), (right, _)) = (at("left"), at("center"), at("right"));
    assert!((left - cell).abs() < 3.0, "{left} {cell}");
    // The cell has 200pt, the drawing 80.
    assert!((centre - left - 60.0).abs() < 1.0, "{centre} {left}");
    assert!((right - left - 120.0).abs() < 1.0, "{right} {left}");
}

/// Text keeps clear of it below, as Word has it where there is no room beside.
#[test]
fn wrapped_word_art_in_a_cell_keeps_its_offset() {
    let style = RED.replace("margin-left:200pt", "margin-left:10pt");
    let art = word_art(&style, "Art");
    let wrapped = wrapped(&art, "topAndBottom");
    let package = |art: &str| {
        let runs = format!("{art}{}", text("Right"));
        build_package(&two_cells(&paragraph(&runs)), None)
    };
    let (free, wrapped, bare) = (package(&art), package(&wrapped), package(""));
    assert_near(place(&wrapped, 0, "A"), place(&free, 0, "A"));
    let (x, y) = place(&bare, 0, "Right");
    assert_near(place(&wrapped, 0, "Right"), (x, y + 35.0));
}

/// Hidden text says so with `w:vanish`, which can also be switched off.
#[test]
fn a_watermark_of_text_that_is_not_hidden_is_read() {
    for (value, is_shown) in [
        ("", false),
        (r#" w:val="0""#, true),
        (r#" w:val="1""#, false),
    ] {
        let properties = format!("<w:r><w:rPr><w:vanish{value}/></w:rPr>");
        let header = paragraph(&word_art(WATERMARK_STYLE, "Sample").replace("<w:r>", &properties));
        let package = build_package(&paragraph(&text("Body")), Some(&header));
        let words = words(&pdf(&package, false));
        assert_eq!(words.contains("Sample"), is_shown, "{value}: {words}");
    }
}

/// WordArt in a text box of a header is where the box is.
#[test]
fn word_art_in_a_header_text_box_is_drawn_in_the_box() {
    let art = word_art("width:80pt;height:30pt", "Art");
    let content = format!("<w:txbxContent>{}</w:txbxContent>", paragraph(&art));
    let vml = |style: &str| {
        format!(
            r#"<w:r><w:pict><v:shape style="{style}"><v:textbox>{content}</v:textbox></v:shape></w:pict></w:r>"#
        )
    };
    let drawing = |hidden: &str| {
        format!(
            r#"<w:r><w:drawing><wp:anchor behindDoc="0"><wp:positionH relativeFrom="page"><wp:posOffset>1270000</wp:posOffset></wp:positionH><wp:positionV relativeFrom="page"><wp:posOffset>381000</wp:posOffset></wp:positionV><wp:extent cx="2540000" cy="1270000"/><wp:docPr id="1" name="Box"{hidden}/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:spPr/><wps:txbx>{content}</wps:txbx><wps:bodyPr lIns="91440" tIns="45720"/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#
        )
    };
    let placed = "position:absolute;margin-left:100pt;margin-top:30pt;width:200pt;height:100pt;mso-position-horizontal-relative:page;mso-position-vertical-relative:page";
    let package = |header: &str| {
        let header = paragraph(header);
        build_package(&paragraph(&text("Body")), Some(&header))
    };
    let shapes = [package(&vml(placed)), package(&drawing(""))];
    for package in &shapes {
        let (x, y) = place(package, 0, "A");
        // The box is at (100, 30) and its text 7.2 and 3.6 further in.
        assert!((x - 107.2).abs() < 3.0, "{x}");
        assert!((33.6..64.0).contains(&y), "{y}");
    }
    for hidden in [
        package(&vml(&format!("{placed};visibility:hidden"))),
        package(&drawing(r#" hidden="1""#)),
    ] {
        assert!(!words(&pdf(&hidden, false)).contains("Art"));
    }
}
