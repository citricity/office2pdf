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
