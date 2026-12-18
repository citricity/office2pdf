use crate::render::pdf::compiled_text_runs;

const PAGE: &str = "#set page(width: 300pt, height: 200pt, margin: 20pt)\n#set text(size: 10pt)\n";

/// Every glyph's text the compiled first page still carries, in layout order.
fn page_text(body: &str) -> String {
    compiled_text_runs(&format!("{PAGE}{body}"), 0)
        .expect("the source should compile")
        .into_iter()
        .map(|run| run.text)
        .collect::<Vec<String>>()
        .join("|")
}

#[test]
fn text_clipped_wholly_out_of_sight_is_dropped() {
    let text = page_text(
        "Shown\n\n#box(width: 60pt, height: 20pt, clip: true)[#place(top + left, dx: -200pt)[#block(width: 200pt)[Hidden words]]]",
    );
    assert_eq!(text, "Shown");
}

#[test]
fn text_inside_its_clip_is_kept_as_placed() {
    let text = page_text("#box(width: 200pt, height: 20pt, clip: true)[Kept words]");
    assert_eq!(text, "Kept words");
}

#[test]
fn a_word_whose_start_shows_keeps_its_clipped_off_end() {
    // The box shows about the first 15pt: "Alpha" starts inside it and runs
    // past its right edge, "omega" starts well past it.
    let text = page_text(
        "#box(width: 15pt, height: 20pt, clip: true)[#place(top + left)[#block(width: 200pt)[Alpha omega]]]",
    );
    assert_eq!(text, "Alpha");
}

#[test]
fn a_page_that_shows_only_a_words_tail_keeps_just_the_glyphs_it_paints() {
    // The window opens 3pt before the end of "Alpha": its last glyph or two
    // show, its start does not, and "omega" shows in full.
    let source = "#context { let w = measure[Alpha].width; box(width: 80pt, height: 20pt, clip: true)[#place(top + left, dx: -(w - 3pt))[#block(width: 200pt)[Alpha omega]]] }";
    let text = page_text(source);
    assert!(text.ends_with("omega"), "{text}");
    assert!(!text.contains("Alp"), "{text}");
    assert!(
        !text.is_empty() && text.len() < "Alpha omega".len(),
        "{text}"
    );
}

#[test]
fn text_placed_off_the_page_is_dropped() {
    let text = page_text("Shown\n#place(top + left, dx: 400pt)[Off the page]");
    assert_eq!(text, "Shown");
}

#[test]
fn a_turned_group_is_clipped_where_it_paints() {
    // The rotated box's clip is measured after the turn: the run inside it
    // shows, the run pushed out of it does not.
    let text = page_text(
        "#rotate(90deg, reflow: true)[#box(width: 100pt, height: 20pt, clip: true)[In view#place(top + left, dx: 150pt)[#block(width: 200pt)[Out of view]]]]",
    );
    assert_eq!(text, "In view");
}

/// The text a plain content-stream reader (one that ignores clipping, as
/// most extractors do) reads off the compiled PDF's first page.
fn pdf_page_text(body: &str) -> String {
    let (pdf, _) = crate::render::pdf::compile_to_pdf_with_fonts_counted(
        &format!("{PAGE}{body}"),
        &[],
        None,
        &[],
        &[],
        false,
        false,
    )
    .expect("the source should compile");
    // The reader spaces out some glyph runs letter by letter.
    pdf_extract::extract_text_from_mem_by_pages(&pdf).expect("the PDF should read")[0]
        .split_whitespace()
        .collect()
}

#[test]
fn a_picture_wholly_out_of_sight_is_dropped_with_its_text() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="20"><text x="2" y="15" font-size="12">Picture</text></svg>"#;
    let picture = format!(
        "image(bytes(\"{}\"), format: \"svg\", width: 80pt)",
        svg.replace('"', "\\\"")
    );
    let shown = pdf_page_text(&format!(
        "#box(width: 100pt, height: 30pt, clip: true)[#{picture}]"
    ));
    let hidden = pdf_page_text(&format!(
        "#box(width: 100pt, height: 30pt, clip: true)[#place(top + left, dx: -150pt)[#{picture}]]"
    ));
    assert!(shown.contains("Picture"), "{shown:?}");
    assert!(!hidden.contains("Picture"), "{hidden:?}");
}
