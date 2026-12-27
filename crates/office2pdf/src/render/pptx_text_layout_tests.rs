//! Each test renders one text box and reads the glyphs back from the PDF. The
//! expected positions are the rules PowerPoint for Windows was measured to
//! follow, applied to Typst's own embedded faces.

use super::*;
use crate::ir::{PowerPointMarker, PowerPointParagraph};

const FACE: &str = "Libertinus Serif";
const OTHER: &str = "New Computer Modern";
/// Where every test puts its box on the 900 x 500 slide.
const LEFT: f64 = 300.0;
const TOP: f64 = 50.0;

#[derive(Debug, Clone)]
struct Glyph {
    character: String,
    x: f64,
    /// From the top of the slide.
    y: f64,
    /// The direction the text runs in, in degrees clockwise.
    angle: f64,
    size: f64,
}

#[derive(Default)]
struct Glyphs {
    height: f64,
    seen: Vec<Glyph>,
    /// The boxes of the filled paths: left, top, right and bottom.
    fills: Vec<[f64; 4]>,
}

impl pdf_extract::OutputDev for Glyphs {
    fn begin_page(
        &mut self,
        _page: u32,
        media_box: &pdf_extract::MediaBox,
        _art_box: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), pdf_extract::OutputError> {
        self.height = media_box.ury - media_box.lly;
        Ok(())
    }
    fn end_page(&mut self) -> Result<(), pdf_extract::OutputError> {
        Ok(())
    }
    fn output_character(
        &mut self,
        transform: &pdf_extract::Transform,
        _width: f64,
        _spacing: f64,
        font_size: f64,
        character: &str,
    ) -> Result<(), pdf_extract::OutputError> {
        if !character.trim().is_empty() {
            self.seen.push(Glyph {
                character: character.to_string(),
                x: transform.m31,
                y: self.height - transform.m32,
                angle: (-transform.m12)
                    .atan2(transform.m11)
                    .to_degrees()
                    .rem_euclid(360.0),
                size: font_size * transform.m11.hypot(transform.m12),
            });
        }
        Ok(())
    }
    fn fill(
        &mut self,
        transform: &pdf_extract::Transform,
        _color_space: &pdf_extract::ColorSpace,
        _color: &[f64],
        path: &pdf_extract::Path,
    ) -> Result<(), pdf_extract::OutputError> {
        let mut points = Vec::new();
        for op in &path.ops {
            match *op {
                pdf_extract::PathOp::MoveTo(x, y) | pdf_extract::PathOp::LineTo(x, y) => {
                    points.push((x, y));
                }
                pdf_extract::PathOp::Rect(x, y, width, height) => {
                    points.extend([(x, y), (x + width, y + height)]);
                }
                _ => {}
            }
        }
        let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for (x, y) in points {
            let at_x = transform.m11 * x + transform.m21 * y + transform.m31;
            let at_y = self.height - (transform.m12 * x + transform.m22 * y + transform.m32);
            bounds = [
                bounds[0].min(at_x),
                bounds[1].min(at_y),
                bounds[2].max(at_x),
                bounds[3].max(at_y),
            ];
        }
        self.fills.push(bounds);
        Ok(())
    }
    fn begin_word(&mut self) -> Result<(), pdf_extract::OutputError> {
        Ok(())
    }
    fn end_word(&mut self) -> Result<(), pdf_extract::OutputError> {
        Ok(())
    }
    fn end_line(&mut self) -> Result<(), pdf_extract::OutputError> {
        Ok(())
    }
}

/// Where the first page prints each glyph, from its top left corner.
pub(in crate::render::typst_gen) fn glyph_positions(pdf: &[u8]) -> Vec<(f64, f64)> {
    let pdf = pdf_extract::Document::load_mem(pdf).expect("the PDF should load");
    let mut glyphs = Glyphs::default();
    pdf_extract::output_doc_page(&pdf, &mut glyphs, 1).expect("the page should be readable");
    glyphs.seen.iter().map(|glyph| (glyph.x, glyph.y)).collect()
}

fn run(text: &str, face: &str, size: f64) -> Run {
    Run {
        text: text.to_string(),
        style: TextStyle {
            font_family: Some(face.to_string()),
            font_size: Some(size),
            ..TextStyle::default()
        },
        href: None,
        footnote: None,
        inline_box: None,
    }
}

struct Text {
    text_box: TextBoxData,
    width: f64,
    height: f64,
}

impl Text {
    /// A box without insets holding one 20pt paragraph per string.
    fn new(paragraphs: &[&str]) -> Self {
        Self::of(
            paragraphs
                .iter()
                .map(|text| vec![run(text, FACE, 20.0)])
                .collect(),
        )
    }

    fn of(paragraphs: Vec<Vec<Run>>) -> Self {
        let body = PowerPointTextBody {
            paragraphs: paragraphs
                .iter()
                .map(|_| PowerPointParagraph {
                    mark_font_size_pt: 20.0,
                    ..PowerPointParagraph::default()
                })
                .collect(),
            columns: 1,
            ..PowerPointTextBody::default()
        };
        Self {
            text_box: TextBoxData {
                content: paragraphs
                    .into_iter()
                    .map(|runs| {
                        Block::Paragraph(Paragraph {
                            style: ParagraphStyle::default(),
                            runs,
                        })
                    })
                    .collect(),
                padding: Insets::default(),
                vertical_align: TextBoxVerticalAlign::Top,
                fill: None,
                opacity: None,
                stroke: None,
                shape_kind: None,
                no_wrap: false,
                auto_fit: false,
                text_rotation_deg: None,
                shape_rotation_deg: None,
                powerpoint: Some(Box::new(body)),
            },
            width: 300.0,
            height: 200.0,
        }
    }

    fn style(mut self, change: impl Fn(&mut ParagraphStyle)) -> Self {
        for block in &mut self.text_box.content {
            if let Block::Paragraph(paragraph) = block {
                change(&mut paragraph.style);
            }
        }
        self
    }

    fn body(mut self, change: impl FnOnce(&mut PowerPointTextBody)) -> Self {
        change(
            self.text_box
                .powerpoint
                .as_mut()
                .expect("a slide's text box"),
        );
        self
    }

    fn boxed(mut self, change: impl FnOnce(&mut TextBoxData)) -> Self {
        change(&mut self.text_box);
        self
    }

    fn size(mut self, width: f64, height: f64) -> Self {
        (self.width, self.height) = (width, height);
        self
    }

    fn glyphs(self) -> Vec<Glyph> {
        self.printed().seen
    }

    /// The rules drawn, from the box's corner: left, top, right and bottom.
    fn rules(self) -> Vec<[f64; 4]> {
        let fills = self.printed().fills.into_iter();
        fills
            .filter(|bounds| bounds[2] - bounds[0] < 800.0)
            .map(|[left, top, right, bottom]| [left - LEFT, top - TOP, right - LEFT, bottom - TOP])
            .collect()
    }

    fn document(self) -> Document {
        let page = Page::Fixed(FixedPage {
            size: PageSize {
                width: 900.0,
                height: 500.0,
            },
            elements: vec![FixedElement {
                x: LEFT,
                y: TOP,
                width: self.width,
                height: self.height,
                kind: FixedElementKind::TextBox(self.text_box),
            }],
            background_color: None,
            background_gradient: None,
            links: Vec::new(),
        });
        Document {
            metadata: crate::ir::Metadata::default(),
            pages: vec![page],
            styles: crate::ir::StyleSheet::default(),
        }
    }

    fn printed(self) -> Glyphs {
        let pdf = crate::render_document(&self.document()).expect("the slide should render");
        let pdf = pdf_extract::Document::load_mem(&pdf).expect("the PDF should load");
        let mut glyphs = Glyphs::default();
        pdf_extract::output_doc_page(&pdf, &mut glyphs, 1).expect("the page should be readable");
        glyphs
    }

    /// The lines as printed: `(text, x, y)` in points from the box's corner.
    fn lines(self) -> Vec<(String, f64, f64)> {
        let mut lines: Vec<(String, f64, f64)> = Vec::new();
        for glyph in self.glyphs() {
            let (x, y) = (glyph.x - LEFT, glyph.y - TOP);
            match lines.iter_mut().find(|line| (line.2 - y).abs() < 0.05) {
                Some(line) => line.0.push_str(&glyph.character),
                None => lines.push((glyph.character, x, y)),
            }
        }
        lines
    }
}

fn ascent(face: &str, size: f64) -> f64 {
    line_shares(face).0 * size
}

fn descent(face: &str, size: f64) -> f64 {
    line_shares(face).1 * size
}

fn advance(text: &str, size: f64) -> f64 {
    crate::render::pdf::glyph_advances_em(FACE, false, text)
        .expect("the embedded face measures")
        .iter()
        .map(|em| (em * size * 8.0).round() / 8.0)
        .sum()
}

#[track_caller]
fn assert_near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 0.12,
        "expected {expected}, got {actual}"
    );
}

#[track_caller]
fn assert_baselines(lines: &[(String, f64, f64)], expected: &[f64]) {
    assert_eq!(lines.len(), expected.len(), "{lines:?}");
    for (line, expected) in lines.iter().zip(expected) {
        assert_near(line.2, *expected);
    }
}

#[test]
fn a_symbol_font_bullet_prints_its_glyph_and_reads_as_powerpoints() {
    // No other font is asked for, and a machine may lack this one.
    for (family, code, look_alike) in [
        ("Symbol", "\u{F02D}", "\u{2212}"),
        ("Wingdings", "\u{A7}", "\u{25AA}"),
    ] {
        let text = Text::new(&["ab"]).body(|body| {
            body.paragraphs[0].marker = Some(PowerPointMarker {
                text: code.to_string(),
                style: run("", family, 20.0).style,
                picture: None,
            });
        });
        let read: String = text.glyphs().into_iter().map(|g| g.character).collect();
        assert_eq!(read, format!("{look_alike}ab"));
    }
}

#[test]
fn lines_advance_by_a_fifth_more_than_their_size_from_an_unrounded_seat() {
    let mut text = Text::new(&["ab", "cd", "ef"]);
    for block in &mut text.text_box.content {
        if let Block::Paragraph(paragraph) = block {
            paragraph.runs[0].style.font_size = Some(10.7);
        }
    }
    let first = ascent(FACE, 10.7);
    assert_baselines(&text.lines(), &[first, first + 12.84, first + 25.68]);
}

#[test]
fn a_space_is_kerned_with_the_letters_beside_it() {
    // None of the bundled faces kerns a space.
    let face = "Times New Roman";
    if !font_subst::is_primary_font_available(face) {
        return;
    }
    let width = |kerning, text: &str| {
        let mut run = run(text, face, 100.0);
        run.style.pair_kerning = Some(kerning);
        let glyphs = Text::of(vec![vec![run]]).size(800.0, 200.0).glyphs();
        glyphs.last().expect("printed").x - LEFT
    };
    let kerned =
        |text| width(PairKerning::Never, text) - width(PairKerning::AtOrAbovePt(1.0), text);
    assert!(kerned("A V") > 5.0, "{}", kerned("A V"));
    assert_near(kerned("n n"), 0.0);
}

#[test]
fn a_space_between_letters_drawn_into_one_another_does_not_push_them_apart() {
    let mut tight = run("ab cd ef", FACE, 18.0);
    tight.style.letter_spacing = Some(-4000.0);
    let glyphs = Text::of(vec![vec![tight, run("end", FACE, 18.0)]]).glyphs();
    let far = glyphs
        .iter()
        .map(|glyph| glyph.x - LEFT)
        .fold(0.0, f64::max);
    assert!(far < 40.0, "{far}");
    assert!(
        glyphs
            .iter()
            .all(|glyph| (glyph.y - glyphs[0].y).abs() < 0.1)
    );
}

#[test]
fn a_stand_in_keeps_the_seat_of_the_font_it_replaces() {
    for (family, seat) in [("Aptos", 0.923), ("Arial Black", 0.9366)] {
        let line = Text::of(vec![vec![run("H", family, 100.0)]])
            .lines()
            .remove(0);
        assert!((line.2 - seat * 100.0).abs() < 0.2, "{family}: {line:?}");
    }
}

#[test]
fn an_equation_keeps_the_seat_of_cambria_math() {
    let lines = Text::of(vec![vec![run("H", "Cambria Math", 100.0)]]).lines();
    // Its ascent, and above it what its line lacks of 1.2 em.
    let (ascent, descent) = line_shares("Cambria Math");
    let seat = (1.2 - descent) * 100.0;
    assert!(
        seat > ascent * 100.0 && (lines[0].2 - seat).abs() < 0.2,
        "{lines:?}"
    );
}

#[test]
fn letters_keep_the_widths_of_the_east_asian_font_they_name() {
    // Half an em each, whether or not this machine has the font.
    let runs = vec![run("iMi", "SimSun", 40.0), run("H", FACE, 40.0)];
    let glyphs = Text::of(vec![runs]).glyphs();
    assert_near(glyphs[3].x, LEFT + 60.0);
}

#[test]
fn the_spaces_that_end_a_line_count_where_text_does_not_wrap() {
    let start = |text: &str, no_wrap| {
        Text::of(vec![vec![run(text, FACE, 40.0)]])
            .boxed(|text_box| text_box.no_wrap = no_wrap)
            .style(|style| style.alignment = Some(Alignment::Right))
            .lines()
            .remove(0)
            .1
    };
    assert!(start("ab", true) - start("ab  ", true) > 10.0);
    assert_near(start("ab", false), start("ab  ", false));
}

#[test]
fn a_line_feed_in_the_text_counts_for_its_line_and_a_break_does_not() {
    let baselines = |end: &str| {
        let runs =
            ["a", end, "b"].map(|text| run(text, FACE, if text == end { 40.0 } else { 20.0 }));
        Text::of(vec![runs.to_vec()]).lines()
    };
    let small = ascent(FACE, 20.0);
    assert_baselines(&baselines("\u{B}"), &[small, small + 24.0]);
    assert_baselines(&baselines("\n"), &[ascent(FACE, 40.0), 48.0 + small]);
}

#[test]
fn a_space_between_east_asian_marks_keeps_its_width() {
    let width = |kerning| {
        let mut run = run("」 「", "Noto Sans CJK SC", 40.0);
        run.style.pair_kerning = Some(kerning);
        let glyphs = Text::of(vec![vec![run, run_after()]]).glyphs();
        glyphs.last().expect("printed").x - LEFT
    };
    fn run_after() -> Run {
        run("n", FACE, 40.0)
    }
    assert_near(
        width(PairKerning::Never),
        width(PairKerning::AtOrAbovePt(1.0)),
    );
    // The two marks are an em wide at the most, and the space between them half.
    assert!(width(PairKerning::Never) <= 2.5 * 40.0 + 0.2);
}

#[test]
fn east_asian_text_does_not_take_the_seat_of_the_latin_font() {
    let seat = |latin: &str| {
        let mut han = run("\u{4E2D}", latin, 100.0);
        han.style.east_asian_font_family = Some("Noto Sans CJK SC".to_string());
        Text::of(vec![vec![han]]).lines().remove(0).2
    };
    assert_near(seat("Aptos"), seat("Arial"));
}

#[test]
fn a_theme_font_no_one_named_sets_no_underline() {
    let bar = |east_asian: Option<&str>| {
        let mut run = ruled("aa", 40.0, UnderlinePattern::Solid, false);
        run.style.east_asian_font_family = east_asian.map(str::to_string);
        Text::of(vec![vec![run]]).rules()[0]
    };
    assert_eq!(bar(Some("+mn-ea")), bar(None));
}

#[test]
fn an_empty_last_line_of_smartart_has_a_height() {
    let lines = Text::of(vec![vec![run("", FACE, 20.0)], vec![run("b", FACE, 20.0)]])
        .body(|body| body.natural_lines = true)
        .lines();
    // The mark is of 20pt, in a font that is not known.
    assert_baselines(&lines, &[24.0 + natural_line_shares(FACE).0 * 20.0]);
}

#[test]
fn a_line_of_the_maths_font_in_smartart_is_as_high_as_cambrias() {
    // As PowerPoint printed three lines of 29.04pt at 90%, 30.6pt apart.
    let (above, below) = natural_line_shares("Cambria Math");
    assert_eq!(natural_line_shares(" cambria math"), (above, below));
    assert!((0.9 * 29.04 * (above + below) - 30.6).abs() < 0.12);
}

#[test]
fn text_drifts_down_the_page_whichever_way_it_runs() {
    let at = |turn: Option<f64>, top: f64| {
        let text = Text::of(vec![vec![run("a", FACE, 20.0)]])
            .size(100.0, 100.0)
            .boxed(|text_box| text_box.shape_rotation_deg = turn);
        let mut document = text.document();
        let Page::Fixed(page) = &mut document.pages[0] else {
            unreachable!()
        };
        page.elements[0].y = top;
        let pdf = crate::render_document(&document).expect("the slide should render");
        let (x, y) = glyph_positions(&pdf)[0];
        (x, y - top)
    };
    for turn in [None, Some(90.0), Some(180.0), Some(270.0)] {
        let (high, low) = (at(turn, 0.0), at(turn, 390.0));
        assert!((low.0 - high.0).abs() < 0.01, "{turn:?}: {high:?} {low:?}");
        let drift = low.1 - high.1;
        assert!((drift - 0.078).abs() < 0.01, "{turn:?}: {drift}");
    }
}

#[test]
fn text_with_effects_drifts_as_far_as_text_without() {
    let plain = || Text::of(vec![vec![run("a", FACE, 20.0)]]);
    let mut document = plain().document();
    let Page::Fixed(page) = &mut document.pages[0] else {
        unreachable!()
    };
    let element = &mut page.elements[0];
    let mut text = element.clone();
    (text.x, text.y) = (0.0, 0.0);
    element.y = 300.0;
    element.kind = FixedElementKind::Effected(Box::new(crate::ir::EffectedElement {
        body: Vec::new(),
        text: vec![text],
        text_casts: false,
        effects: Default::default(),
        rotation_deg: 0.0,
    }));
    let pdf = crate::render_document(&document).expect("the slide should render");
    let y = glyph_positions(&pdf)[0].1 - 300.0;
    let expected = plain().glyphs()[0].y - TOP + 0.0002 * (300.0 - TOP);
    assert!((y - expected).abs() < 0.01, "{y}, not {expected}");
}

#[test]
fn a_line_of_smartart_is_as_high_as_its_font() {
    let (above, below) = natural_line_shares(FACE);
    let height = (above + below) * 40.0;
    assert!((height - 48.0).abs() > 1.0, "tells the two rules apart");
    let lines = |spacing| {
        Text::of(vec![vec![run("ab\ncd", FACE, 40.0)]])
            .body(|body| {
                body.natural_lines = true;
                body.paragraphs[0].mark_font_family = Some(OTHER.to_string());
            })
            .style(|style| style.line_spacing = Some(LineSpacing::Proportional(spacing)))
            .lines()
    };
    let tight = 0.9 * height;
    let seat = tight - below * 40.0;
    assert_baselines(&lines(0.9), &[seat, seat + tight]);
    let wide = 1.5 * height;
    assert_baselines(&lines(1.5), &[0.75 * wide, 1.75 * wide]);
}

#[test]
fn line_spacing_keeps_the_descent_down_to_three_quarters_of_the_advance() {
    let plain = 24.0;
    let descent = descent(FACE, 20.0);
    for (spacing, advance, seat) in [
        (LineSpacing::Proportional(0.9), 21.6, 21.6 - descent),
        (LineSpacing::Proportional(0.5), 12.0, 9.0),
        (LineSpacing::Proportional(1.5), 36.0, 27.0),
        (LineSpacing::Exact(22.0), 22.0, 22.0 - descent),
        (LineSpacing::Exact(40.0), 40.0, 30.0),
    ] {
        let seat = if advance < plain {
            f64::max(seat, 0.75 * advance)
        } else {
            seat
        };
        let lines = Text::new(&["ab", "cd"])
            .style(|style| style.line_spacing = Some(spacing))
            .lines();
        assert_baselines(&lines, &[seat, seat + advance]);
    }
}

/// Measured with Lucida Sans Unicode, whose ascent is .7137 of its height, at
/// ten spacings from 50% to 200%.
#[test]
fn a_font_with_a_low_ascent_sits_as_much_higher_at_every_spacing() {
    // Typst's own fonts all reach three quarters; its shares go in by hand.
    let (above, short) = (0.7137 * 24.0, (0.75 - 0.7137) * 24.0);
    let shares = |above: f64, below: f64| format!("a: {above}, d: {below}");
    for spacing in [0.5, 0.8, 1.0, 1.5] {
        let document = Text::new(&["ab"])
            .style(|style| style.line_spacing = Some(LineSpacing::Proportional(spacing)))
            .document();
        let source = crate::render::typst_gen::generate_typst(&document)
            .expect("the slide should be written")
            .source;
        let own = shares(ascent(FACE, 20.0), descent(FACE, 20.0));
        assert_eq!(source.matches(&own).count(), 1, "{own}");
        let source = source.replace(&own, &shares(above, 24.0 - above));
        let pdf = crate::render::pdf::compile_to_pdf(&source, &[], None, &[], false, false)
            .expect("the slide should compile");
        let seat = glyph_positions(&pdf)[0].1 - TOP;
        assert_near(seat, 0.75 * 24.0 * spacing - short);
    }
}

#[test]
fn space_before_the_first_and_after_the_last_paragraph_is_dropped() {
    let text = || {
        Text::new(&["ab", "cd"]).style(|style| {
            style.space_before = Some(7.0);
            style.space_after = Some(5.0);
        })
    };
    let first = ascent(FACE, 20.0);
    assert_baselines(&text().lines(), &[first, first + 24.0 + 12.0]);
    let bottom = text()
        .boxed(|text_box| text_box.vertical_align = TextBoxVerticalAlign::Bottom)
        .lines();
    let last = 200.0 - descent(FACE, 20.0);
    assert_baselines(&bottom, &[last - 36.0, last]);

    // Unless the body asks for both.
    let kept = |align: TextBoxVerticalAlign| {
        text()
            .boxed(|text_box| {
                text_box.vertical_align = align;
                text_box.powerpoint.as_mut().unwrap().keeps_outer_spacing = true;
            })
            .lines()
    };
    let top = first + 7.0;
    assert_baselines(&kept(TextBoxVerticalAlign::Top), &[top, top + 36.0]);
    let last = last - 5.0;
    assert_baselines(&kept(TextBoxVerticalAlign::Bottom), &[last - 36.0, last]);
}

#[test]
fn a_line_is_as_high_as_its_own_largest_run_and_shares_its_fonts_boxes() {
    let lines = Text::of(vec![
        vec![run("ab ", FACE, 12.0), run("cd", OTHER, 30.0)],
        vec![run("ef", FACE, 12.0)],
    ])
    .lines();
    let above = ascent(FACE, 12.0).max(ascent(OTHER, 30.0));
    let below = descent(FACE, 12.0).max(descent(OTHER, 30.0));
    let first = 36.0 * above / (above + below);
    assert_baselines(&lines, &[first, 36.0 + ascent(FACE, 12.0)]);
}

#[test]
fn overflowing_text_keeps_its_anchor() {
    let height = 24.0 * 2.0 + ascent(FACE, 20.0) + descent(FACE, 20.0);
    for (anchor, top) in [
        (TextBoxVerticalAlign::Top, 0.0),
        (TextBoxVerticalAlign::Center, (30.0 - height) / 2.0),
        (TextBoxVerticalAlign::Bottom, 30.0 - height),
    ] {
        let lines = Text::new(&["ab", "cd", "ef"])
            .size(300.0, 30.0)
            .boxed(|text_box| text_box.vertical_align = anchor)
            .lines();
        let first = top + ascent(FACE, 20.0);
        assert_baselines(&lines, &[first, first + 24.0, first + 48.0]);
    }
}

fn texts(lines: Vec<(String, f64, f64)>) -> Vec<String> {
    lines.into_iter().map(|line| line.0).collect()
}

#[test]
fn a_word_breaks_only_when_no_line_can_hold_it() {
    let width = advance("mmmmm", 20.0) + 1.0;
    let lines = |text: &str| texts(Text::new(&[text]).size(width, 200.0).lines());
    assert_eq!(lines("mm mmm mm"), ["mm", "mmm", "mm"]);
    assert_eq!(lines("m mmmmmmmmmmmm m"), ["m", "mmmmm", "mmmmm", "mmm"]);
    assert_eq!(lines("mmm-mm mm"), ["mmm-", "mmmm"]);
    assert_eq!(lines("mmm/mm"), ["mmm/m", "m"]);
}

#[test]
fn a_word_of_several_runs_moves_as_one() {
    let width = advance("mmmmm", 20.0) + 1.0;
    let lines = Text::of(vec![vec![run("mm mm", FACE, 20.0), run("mm", FACE, 20.0)]])
        .size(width, 200.0)
        .lines();
    assert_eq!(texts(lines), ["mm", "mmmm"]);
}

#[test]
fn text_without_wrapping_stays_on_one_line_around_its_box() {
    let text = "mmmm mmmm mmmm";
    let width = advance(text, 20.0);
    for (alignment, x) in [
        (Alignment::Left, 0.0),
        (Alignment::Center, (50.0 - width) / 2.0),
        (Alignment::Right, 50.0 - width),
    ] {
        let lines = Text::new(&[text])
            .size(50.0, 40.0)
            .boxed(|text_box| text_box.no_wrap = true)
            .style(|style| style.alignment = Some(alignment))
            .lines();
        assert_eq!(lines.len(), 1);
        assert_near(lines[0].1, x);
    }
}

#[test]
fn justified_lines_reach_the_edge_but_the_last_does_not() {
    let width = advance("m m m", 20.0) + 6.0;
    let glyphs = Text::new(&["m m m m m"])
        .size(width, 100.0)
        .style(|style| style.alignment = Some(Alignment::Justify))
        .glyphs();
    let step = advance("m ", 20.0);
    assert_near(glyphs[1].x - LEFT, step + 3.0);
    assert_near(glyphs[2].x - LEFT, 2.0 * (step + 3.0));
    assert_near(glyphs[4].x - LEFT, step);
}

#[test]
fn a_justified_line_of_one_word_stays_where_it_starts() {
    let lines = Text::new(&["m mmmmmmmm mm mm"])
        .size(advance("mmmmmmmm", 20.0) + 1.0, 200.0)
        .style(|style| style.alignment = Some(Alignment::Justify))
        .lines();
    assert_near(lines[0].1, 0.0);
    assert_near(lines[1].1, 0.0);
}

#[test]
fn the_first_line_of_every_justified_bullet_reaches_the_edge() {
    let width = 30.0 + advance("m m m", 20.0) + 6.0;
    let glyphs = Text::new(&["m m m m", "m m m m"])
        .size(width, 200.0)
        .style(|style| {
            style.alignment = Some(Alignment::Justify);
            style.indent_left = Some(30.0);
            style.indent_first_line = Some(-30.0);
        })
        .body(|body| {
            for paragraph in &mut body.paragraphs {
                paragraph.marker = Some(PowerPointMarker {
                    text: "-".to_string(),
                    style: run("", FACE, 20.0).style,
                    picture: None,
                });
            }
        })
        .glyphs();
    let step = advance("m ", 20.0) + 3.0;
    assert_near(glyphs[3].x - LEFT, 30.0 + 2.0 * step);
    assert_near(glyphs[8].x - LEFT, 30.0 + 2.0 * step);
}

#[test]
fn text_follows_a_marker_wider_than_its_hanging_indent() {
    let marked = |indent: f64, marker: &str| {
        Text::new(&["ab"])
            .style(|style| {
                style.indent_left = Some(30.0);
                style.indent_first_line = Some(indent);
            })
            .body(|body| {
                body.paragraphs[0].marker = Some(PowerPointMarker {
                    text: marker.to_string(),
                    style: run("", FACE, 20.0).style,
                    picture: None,
                });
            })
            .glyphs()
    };
    let hanging = marked(-30.0, "1.");
    assert_near(hanging[0].x - LEFT, 0.0);
    assert_near(hanging[2].x - LEFT, 30.0);
    // The margin holds 30 of the 40 points, but the text still hangs by 40.
    let wide = marked(-40.0, "1.");
    assert_near(wide[0].x - LEFT, 0.0);
    assert_near(wide[2].x - LEFT, 40.0);
    let narrow = marked(-5.0, "1.");
    assert_near(narrow[0].x - LEFT, 25.0);
    assert_near(narrow[2].x - LEFT, 25.0 + advance("1.", 20.0));
}

#[test]
fn an_indent_wider_than_its_margin_starts_at_the_edge() {
    let glyphs = Text::new(&["ab"])
        .style(|style| {
            style.indent_left = Some(20.0);
            style.indent_first_line = Some(-4_000.0);
        })
        .glyphs();
    assert_near(glyphs[0].x - LEFT, 0.0);
}

#[test]
fn text_continues_in_the_next_column() {
    let lines = Text::new(&["a", "b", "c"])
        .size(210.0, 55.0)
        .body(|body| {
            body.columns = 2;
            body.column_gap_pt = 10.0;
        })
        .glyphs();
    assert_near(lines[1].x - LEFT, 0.0);
    assert_near(lines[2].x - LEFT, 110.0);
    assert_near(lines[2].y, lines[0].y);
}

/// As many lines as PowerPoint put into each column of boxes too low for them.
#[test]
fn columns_too_low_for_their_text_grow_until_they_hold_it() {
    let columns = |count: u8, height: f64, sizes: &[f64]| {
        let paragraphs = sizes.iter().map(|size| vec![run("x", FACE, *size)]);
        let glyphs = Text::of(paragraphs.collect())
            .size(300.0, height)
            .body(|body| body.columns = count.into())
            .glyphs();
        let mut lines = vec![0; usize::from(count)];
        for glyph in glyphs {
            lines[((glyph.x - LEFT) / 300.0 * f64::from(count)).round() as usize] += 1;
        }
        lines
    };
    assert_eq!(columns(2, 60.0, &[12.0; 11]), [6, 5]);
    let sizes = [
        18.0, 28.0, 12.0, 12.0, 8.0, 12.0, 12.0, 12.0, 12.0, 18.0, 12.0, 12.0, 8.0, 8.0, 28.0,
    ];
    assert_eq!(columns(3, 40.0, &sizes), [5, 6, 4]);
    assert_eq!(columns(2, 40.0, &[12.0, 12.0, 12.0, 12.0, 60.0]), [4, 1]);
    // One line far higher than the rest still ends.
    let mut sizes = vec![1.0; 300];
    sizes.extend([90.0, 90.0, 90.0]);
    assert_eq!(columns(3, 1.0, &sizes).iter().sum::<usize>(), 303);
}

#[test]
fn vertical_text_reads_down_from_the_right_edge() {
    let glyphs = Text::new(&["ab", "cd"])
        .size(100.0, 200.0)
        .boxed(|text_box| {
            text_box.text_rotation_deg = Some(90.0);
            text_box.padding = Insets {
                top: 3.0,
                right: 5.0,
                bottom: 7.0,
                left: 11.0,
            };
        })
        .glyphs();
    assert_near(glyphs[0].angle, 90.0);
    assert_near(glyphs[0].x - LEFT, 95.0 - ascent(FACE, 20.0));
    assert_near(glyphs[0].y - TOP, 3.0);
    assert_near(glyphs[2].x, glyphs[0].x - 24.0);
}

#[test]
fn a_tab_goes_to_the_margin_then_to_the_stops() {
    let glyphs = Text::new(&["a\tb\tc"])
        .style(|style| {
            style.indent_left = Some(40.0);
            style.indent_first_line = Some(-40.0);
            style.tab_stops = Some(vec![TabStop {
                position: 120.0,
                alignment: TabAlignment::Right,
                leader: crate::ir::TabLeader::None,
            }]);
        })
        .glyphs();
    assert_near(glyphs[1].x - LEFT, 40.0);
    assert_near(glyphs[2].x - LEFT, 120.0 - advance("c", 20.0));
}

#[test]
fn small_capitals_are_kerned_by_the_size_of_their_run_and_shrink_only_once() {
    let last = |change: &dyn Fn(&mut TextStyle)| {
        let mut run = run("avavav", FACE, 12.0);
        run.style.small_caps = Some(true);
        change(&mut run.style);
        let glyphs = Text::of(vec![vec![run]]).glyphs();
        (glyphs[5].x - LEFT, glyphs[5].size)
    };
    let kerned_from = |points| {
        last(&|style: &mut TextStyle| {
            style.pair_kerning = Some(PairKerning::AtOrAbovePt(points));
        })
        .0
    };
    assert!(kerned_from(12.0) < kerned_from(12.5) - 1.0);
    let raised = last(&|style: &mut TextStyle| {
        style.baseline_shift = Some(crate::ir::BaselineShiftEm(0.3));
    });
    assert_near(raised.1, 12.0);
}

#[test]
fn a_line_of_small_letters_is_as_high_as_its_capitals_would_be() {
    let mut run = run("no capital", FACE, 20.0);
    run.style.small_caps = Some(true);
    let lines = Text::of(vec![vec![run.clone()], vec![run]]).lines();
    let first = ascent(FACE, 20.0);
    assert_baselines(&lines, &[first, first + 24.0]);
}

#[test]
fn a_word_broken_between_letters_is_kerned() {
    let first_line = |kerning| {
        let mut run = run(&"AV".repeat(30), FACE, 20.0);
        run.style.pair_kerning = Some(kerning);
        let lines = Text::of(vec![vec![run]]).lines();
        lines[0].0.len()
    };
    let kerned = first_line(PairKerning::AtOrAbovePt(1.0));
    assert!(kerned > first_line(PairKerning::Never));
}

#[test]
fn a_decimal_tab_lines_up_the_point_or_the_end_of_the_number() {
    // Where the text after the tab starts, before the stop at 150.
    let before = |runs: &[&str], language: &str| {
        let first = runs[0].find('\t').unwrap();
        let mut runs: Vec<Run> = runs.iter().map(|text| run(text, FACE, 20.0)).collect();
        for run in &mut runs {
            run.style.number_marks = Some(crate::ir::number_marks(language));
        }
        let glyphs = Text::of(vec![runs])
            .style(|style| {
                style.tab_stops = Some(vec![TabStop {
                    position: 150.0,
                    alignment: TabAlignment::Decimal,
                    leader: crate::ir::TabLeader::None,
                }]);
            })
            .glyphs();
        150.0 - (glyphs[first].x - LEFT)
    };
    for (text, part) in [
        ("12.75", "12"),
        ("1,284.50", "1,284"),
        ("310", "310"),
        ("10%", "10"),
        ("no. 5", "no"),
        ("abc", "abc"),
        ("5,5 m", "5,5"),
    ] {
        assert_near(
            before(&[&format!("a\t{text}")], "en-US"),
            advance(part, 20.0),
        );
    }
    assert_near(before(&["a\t1.234,75"], "de-DE"), advance("1.234", 20.0));
    // Only the grouping sign of the language stands within a number.
    for (text, part, language) in [
        ("1.234,75", "1", "fr-FR"),
        ("1\u{202F}234,75", "1\u{202F}234", "fr-FR"),
        ("1\u{A0}234,75", "1", "fr-FR"),
        ("1\u{A0}234,75", "1\u{A0}234", "sv-SE"),
        ("1 234,75", "1 234", "sv-SE"),
        ("1 234.75", "1", "en-US"),
    ] {
        let width = part.chars().map(|c| advance(&c.to_string(), 20.0));
        assert_near(before(&[&format!("a\t{text}")], language), width.sum());
    }
    // The number may go on in another run, and ends at the next tab.
    assert_near(before(&["a\t12", "34.5"], "en-US"), advance("1234", 20.0));
    assert_near(before(&["a\t12\t3.5"], "en-US"), advance("12", 20.0));
    // The text before leaves no room for all of it.
    assert_near(
        before(&["mmmmmmmmm\t1234567890.5"], "en-US"),
        150.0 - advance("mmmmmmmmm", 20.0),
    );
}

#[test]
fn text_after_a_tab_moves_back_from_the_edge_until_it_fits() {
    let lines = |alignment: TabAlignment, text: &str| {
        Text::new(&[text])
            .style(|style| {
                style.tab_stops = Some(vec![TabStop {
                    position: 280.0,
                    alignment,
                    leader: crate::ir::TabLeader::None,
                }]);
            })
            .lines()
    };
    for alignment in [TabAlignment::Decimal, TabAlignment::Center] {
        let printed = lines(alignment, "a\t12 apples and pears");
        assert_eq!(texts(printed.clone()), ["a12applesandpears"]);
        let glyphs = Text::new(&["a\t12 apples and pears"])
            .style(|style| {
                style.tab_stops = Some(vec![TabStop {
                    position: 280.0,
                    alignment,
                    leader: crate::ir::TabLeader::None,
                }]);
            })
            .glyphs();
        let first = glyphs.iter().find(|glyph| glyph.character == "1");
        let width = advance("12", 20.0)
            + ["apples", "and", "pears"]
                .map(|word| advance(" ", 20.0) + advance(word, 20.0))
                .iter()
                .sum::<f64>();
        let end = first.expect("printed").x - LEFT + width;
        assert!((299.8..=300.05).contains(&end), "{end}");
    }
    // Only what is wider than all the room after the text before it wraps.
    let long = lines(
        TabAlignment::Decimal,
        "aaaa\t12 apples and pears and lemons and plums",
    );
    assert_eq!(long.len(), 2);
}

/// Measured in PowerPoint: a number runs from left to right in a paragraph
/// that does not, and its point stands at the stop all the same.
#[test]
fn a_decimal_tab_lines_up_numbers_from_right_to_left_too() {
    let glyphs = |text: &str| {
        Text::new(&[text])
            .style(|style| {
                style.direction = Some(crate::ir::TextDirection::Rtl);
                style.alignment = Some(Alignment::Right);
                style.tab_stops = Some(vec![TabStop {
                    position: 150.0,
                    alignment: TabAlignment::Decimal,
                    leader: crate::ir::TabLeader::None,
                }]);
            })
            .glyphs()
    };
    let x_of = |text: &str, character: &str| {
        let glyphs = glyphs(text);
        let glyph = glyphs.iter().find(|glyph| glyph.character == character);
        glyph.expect("printed").x - LEFT
    };
    // What comes before the point ends at the stop.
    for (text, before) in [("\t1.5", "1"), ("\t1.2345", "1"), ("\t1234.5", "1234")] {
        assert_near(x_of(text, "1"), 150.0 - advance(before, 20.0));
    }
    // A number without one ends there.
    assert_near(x_of("\t12", "1"), 150.0 - advance("12", 20.0));
}

/// Letters drawn one by one are not kerned, so nor is what they measure.
#[test]
fn a_tightly_spaced_word_broken_between_letters_stays_in_its_line() {
    let mut tight = run(&"AVAVAVilVAVATo".repeat(5), FACE, 20.0);
    tight.style.pair_kerning = Some(PairKerning::AtOrAbovePt(1.0));
    tight.style.letter_spacing = Some(-6.0);
    let glyphs = Text::of(vec![vec![tight]]).size(80.0, 400.0).glyphs();
    for glyph in &glyphs {
        let packed = (advance(&glyph.character, 20.0) - 6.0).max(0.0);
        assert!(glyph.x - LEFT + packed <= 80.05, "{}", glyph.x - LEFT);
    }
}

#[test]
fn a_lines_room_ends_on_an_eighth_of_a_point() {
    let width = advance("mm", 20.0) + advance(" ", 20.0) + advance("mm", 20.0);
    let count = |more: f64, margin: f64| {
        Text::new(&["mm mm"])
            .style(|style| style.indent_left = Some(margin))
            .size(width + margin + more, 200.0)
            .lines()
            .len()
    };
    assert_eq!(count(0.0, 0.0), 1);
    assert_eq!(count(-0.015, 0.0), 2);
    // 7.2 more reach an eighth .05 further on.
    assert_eq!(count(0.03, 7.2), 2);
    assert_eq!(count(0.06, 7.2), 1);
}

#[test]
fn hostile_numbers_still_give_a_page() {
    for value in [f64::NAN, f64::INFINITY, -1e300, 1e300, 0.0] {
        let glyphs = Text::new(&["ab cd\tef", "mmmmmmmmmmmmmmmm"])
            .style(|style| {
                style.indent_left = Some(value);
                style.indent_first_line = Some(value);
                style.indent_right = Some(value);
                style.space_before = Some(value);
                style.line_spacing = Some(LineSpacing::Proportional(value));
                style.default_tab_stop_pt = Some(value);
            })
            .body(|body| {
                body.columns = 16;
                body.column_gap_pt = value;
                body.paragraphs[0].mark_font_size_pt = value;
            })
            .glyphs();
        // Reaching here is the point: the layout ended.
        assert!(glyphs.len() <= 22);
    }
}

fn is_laid_out(content: &str) -> bool {
    let text = Text::new(&[content]);
    let body = text
        .text_box
        .powerpoint
        .clone()
        .expect("a slide's text box");
    let mut out = String::new();
    let is_laid_out = write_text_body(
        &mut out,
        &text.text_box,
        &body,
        100.0,
        100.0,
        &mut GenCtx::new(),
    );
    assert_eq!(out.is_empty(), !is_laid_out);
    is_laid_out
}

#[test]
fn text_whose_breaks_need_a_dictionary_is_left_to_typst() {
    // Tibetan, and Thai too long to be a word or two.
    assert!(!is_laid_out("\u{F40}\u{F41}"));
    assert!(!is_laid_out(&"\u{E01}".repeat(17)));
    assert!(!is_laid_out(&"\u{E01}".repeat(20_000)));
}

#[test]
fn a_few_words_of_another_script_leave_the_text_to_powerpoints_rules() {
    assert!(is_laid_out(
        "abc \u{E01}\u{E02}\u{E49} \u{939}\u{93F}\u{928}\u{94D}\u{926}\u{940} \u{1780}"
    ));
    assert!(is_laid_out("\u{E01}\u{E02}\u{E49}\u{E01} \u{E01}\u{E02}"));
    // The scripts of India break at spaces.
    assert!(is_laid_out(&"\u{915}\u{93F} ".repeat(500)));
}

/// How many styles the layout function is given for `runs`.
fn count_styles(runs: Vec<Run>) -> usize {
    let text = Text::of(vec![runs]);
    let body = text.text_box.powerpoint.clone().expect("a text box");
    let mut out = String::new();
    let mut context = GenCtx::new();
    assert!(write_text_body(
        &mut out,
        &text.text_box,
        &body,
        400.0,
        100.0,
        &mut context
    ));
    out.matches("(i: it =>").count()
}

#[test]
fn a_character_the_font_lacks_does_not_choose_the_font_of_the_run() {
    let styles = |content: &str| count_styles(vec![run(content, FACE, 20.0)]);
    // No font has the second one, a private use character.
    assert_eq!(styles("aa bb"), 1);
    assert_eq!(styles("\u{E000} \u{6F22}\u{E000}"), 2);
    // Arrows and shapes have fonts of their own before the run's.
    assert_eq!(styles("\u{25CF} bb"), 2);
}

#[test]
fn runs_share_a_style_only_where_they_print_alike() {
    let context = crate::render::font_context::FontSearchContext::for_test(
        Vec::new(),
        &["Arial", "Noto Sans Thai"],
        &[],
        &[],
    );
    crate::render::font_subst::with_font_search_context(Some(&context), || {
        let styles = |text: &str, first: &str, second: &str| {
            count_styles(vec![run(text, first, 20.0), run(text, second, 20.0)])
        };
        assert_eq!(styles("aa", "Arial", "Arial"), 1);
        // Both print in Arial, the second in its bold face.
        assert_eq!(styles("aa", "Arial", "Arial Bold"), 2);
        // Both print in Noto Sans Thai, each as wide as its own font.
        assert_eq!(styles("\u{E01}", "Tahoma", "Leelawadee UI"), 2);
    });
}

#[test]
fn thousands_of_styles_are_told_apart_quickly() {
    let runs = (0..20_000)
        .map(|n| run("a", FACE, 10.0 + f64::from(n) / 1_000.0))
        .collect();
    let started = std::time::Instant::now();
    assert_eq!(count_styles(runs), 20_000);
    // Comparing each with every other took minutes.
    assert!(started.elapsed().as_secs() < 30);
}

#[test]
fn text_that_a_dictionary_breaks_is_left_to_typst() {
    let thai = |count: usize| "\u{E01}".repeat(count);
    // The box is 100pt wide and the text 20pt high.
    assert!(is_laid_out(&thai(5)));
    assert!(!is_laid_out(&thai(12)), "wider than its line");
    let is_laid_out = |runs: Vec<Run>, no_wrap: bool| {
        let mut text = Text::of(vec![runs]);
        text.text_box.no_wrap = no_wrap;
        let body = text.text_box.powerpoint.clone().expect("a text box");
        let (mut out, mut context) = (String::new(), GenCtx::new());
        write_text_body(&mut out, &text.text_box, &body, 400.0, 100.0, &mut context)
    };
    let parts = |parts: &[String]| parts.iter().map(|part| run(part, FACE, 10.0)).collect();
    assert!(is_laid_out(parts(&[thai(16)]), false));
    assert!(!is_laid_out(parts(&[thai(9), thai(9)]), false));
    assert!(is_laid_out(
        parts(&[thai(9), " ".to_string(), thai(9)]),
        false
    ));
    // PowerPoint does not break at a zero width space.
    for joint in ["\u{200B}", "\u{200C}", "\u{200D}"] {
        let marked = [thai(9), thai(9)].join(joint);
        assert!(!is_laid_out(parts(&[marked]), false), "{joint:?}");
    }
    let mut large = run(&thai(14), FACE, 60.0);
    assert!(!is_laid_out(vec![large.clone()], false));
    assert!(is_laid_out(vec![large.clone()], true));
    large.style.font_size = Some(f64::NAN);
    is_laid_out(vec![large], false);
}

#[test]
fn a_row_of_stacked_text_holds_a_letter_with_its_marks() {
    let rows = |text: &str| {
        let mut from = 0;
        row_ends(text)
            .into_iter()
            .map(|end| std::mem::replace(&mut from, end)..end)
            .map(|row| text[row].to_string())
            .collect::<Vec<_>>()
    };
    // As PowerPoint parts them.
    assert_eq!(rows("ab"), ["a", "b"]);
    assert_eq!(rows("e\u{301}x"), ["e\u{301}", "x"]);
    assert_eq!(rows("नमस्ते"), ["न", "म", "स्ते"]);
    assert_eq!(rows("ಸ್ವಾತಂತ್ರ್ಯ"), ["ಸ್ವಾ", "ತಂ", "ತ್ರ್ಯ"]);
    assert_eq!(rows("ខ្មែរ"), ["ខ្មែ", "រ"]);
    assert_eq!(rows("ที่นี่"), ["ที่", "นี่"]);
    assert_eq!(rows("ශ්\u{200D}රී"), ["ශ්\u{200D}", "රී"]);
    assert_eq!(rows(""), [""; 0]);
    let text = Text::new(&["e\u{301}ab"]).body(|body| body.upright = UprightCharacters::All);
    let body = text.text_box.powerpoint.clone().expect("a text box");
    let (mut out, mut context) = (String::new(), GenCtx::new());
    write_text_body(&mut out, &text.text_box, &body, 400.0, 100.0, &mut context);
    assert!(out.contains("\"e\u{301}\""), "{out}");
}

#[test]
fn what_runs_from_right_to_left_keeps_its_order_without_kerning() {
    // Typst mixes the glyphs up where kerning is off, even spaces and dashes.
    for text in ["  ", "   ", "--", "- ", "ab \u{2014}  cd", "\u{202E}abc"] {
        // It depends on the font: Arial's glyphs trade places, FACE's do not.
        for (size, font) in [(6.0, "Arial"), (20.0, "Arial"), (8.0, FACE)] {
            let mut run = run(text, font, size);
            run.style.pair_kerning = Some(PairKerning::Never);
            let glyphs = Text::of(vec![vec![run]])
                .style(|style| style.direction = Some(TextDirection::Rtl))
                .glyphs();
            let letters = text.chars().filter(|letter| letter.is_alphabetic()).count();
            assert!(glyphs.len() >= letters, "{text:?} at {size}");
        }
    }
}

#[test]
fn a_run_has_another_style_where_it_stands_upright() {
    let mut context = GenCtx::new();
    let mut styles = Styles::new(&mut context);
    let mut index = |text: &str, upright| styles.index(&run(text, FACE, 20.0), text, upright);
    let (none, all, east) = (
        UprightCharacters::None,
        UprightCharacters::All,
        UprightCharacters::EastAsian,
    );
    let plain = index("ab", none);
    assert_eq!(index("cd", none), plain);
    assert_ne!(index("ab", all), plain);
    assert_eq!(index("ab", east), plain);
    let square = index("\u{6F22}", none);
    assert_ne!(square, plain);
    assert_ne!(index("\u{6F22}", east), square);
}

#[test]
fn stacked_letters_take_a_row_each_however_they_would_join() {
    let mut context = GenCtx::new();
    let mut styles = Styles::new(&mut context);
    styles.index(
        &run("\u{915}", FACE, 20.0),
        "\u{915}",
        UprightCharacters::All,
    );
    assert!(styles.source.contains("u: true"));
    assert!(styles.source.contains("c: false"));
    let stacked = "let st = style(0) + (u: true, c: false, r: 30)\n";
    let checks = |checks: &str| check_layout(&format!("{stacked}{checks}"));
    checks(
        "let line = o2p-pptx-lines((st,), 400, (para(word(\"ಕನತ್ರ್ಯ\")),), true).first()
         near(line.end, 3 * 30)",
    );
    // Two rows a line, and none is parted.
    checks(
        "let lines = o2p-pptx-lines((st,), 70, (para(word(\"ಕನತ್ರ್ಯ\")),), true)
         assert.eq(lines.map(l => l.segs.last().at(1).map(f => f.at(1)).join()), (\"ಕನ\", \"ತ್ರ್ಯ\"))
         near(lines.last().end, 30)",
    );
    checks(
        "let whole = o2p-pptx-lines((st,), 400, (para(word(\"ಕನತ್ರ್ಯ\")), para(word(\"x\"))), true)
         let lines = whole.map(l => l + (limit: 80 + measure((st.i)(\"…\")).width / 1pt))
         let cut = o2p-pptx-cut((st,), 24, lines, true).last().segs.last().at(1)
         assert.eq(cut.map(f => f.at(1)), (\"ಕ\", \"ನ\", \"…\"))",
    );
    // Rows, not letters, share what fills the line.
    checks("assert.eq(o2p-pptx-count((0, \"ತ್ರ್ಯ\", (30, 0), false, false), (\"0\": st)), 1)");
}

#[test]
fn long_thai_that_no_line_ends_in_is_laid_out_here() {
    let text = "\u{E01}".repeat(40);
    let is_laid_out = |text: Text| {
        let body = text.text_box.powerpoint.clone().expect("a text box");
        let (mut out, mut context) = (String::new(), GenCtx::new());
        write_text_body(&mut out, &text.text_box, &body, 100.0, 100.0, &mut context)
    };
    assert!(!is_laid_out(Text::new(&[&text])));
    assert!(is_laid_out(
        Text::new(&[&text]).boxed(|text_box| text_box.no_wrap = true)
    ));
    assert!(is_laid_out(
        Text::new(&[&text]).body(|body| body.upright = UprightCharacters::All)
    ));
}

/// Run `checks`, in Typst, on the layout function; `joined` is a style whose
/// letters join, spaced by 3pt, and `word` an item of it.
fn check_layout(checks: &str) {
    let source = format!(
        "{LAYOUT_FUNCTION}\n\
         #let style(spaced) = (i: it => text(font: \"{FACE}\", size: 20pt, tracking: spaced * 1pt, it), o: it => it, \
           z: 20, a: 18, d: 6, t: spaced, k: false, u: false, r: 0, b: 0, x: 0, c: true, e: false, w: 1, \
           v: none, ru: none, rs: none, l: 20)\n\
         #let word(t) = (0, 0, t, 0, true, false)\n\
         #let para(..items) = (al: 0, fi: 0, rtl: false, ml: 0, ind: 0, mr: 0, bef: 0, aft: 0, outer: false, \
           sp: (0, 1), dtab: 72, tabs: (), mz: 20, ma: 0.9, md: 0.3, items: items.pos())\n\
         #let width(st, t) = measure((st.i)(t)).width / 1pt\n\
         #let near(a, b) = assert(calc.abs(a - b) < 0.01, message: repr((a, b)))\n\
         #context {{ {checks} }}"
    );
    crate::render::pdf::compile_to_pdf(&source, &[], None, &[], false, false)
        .expect("the checks should hold");
}

#[test]
fn letter_spacing_counts_once_in_a_joined_word() {
    check_layout(
        "let st = style(3)
         let line = o2p-pptx-lines((st,), 400, (para(word(\"nnnn\")),), true).first()
         near(line.end, width(style(0), \"nnnn\") + 4 * 3)",
    );
}

#[test]
fn a_broken_joined_word_is_measured_part_by_part() {
    // Letters that are narrower side by side than each alone.
    check_layout(
        "let st = style(0)
         let t = \"AVAVAVAVAVAVAVAVAVAV\"
         let lines = o2p-pptx-lines((st,), 100, (para(word(t)),), true)
         assert(lines.len() > 2)
         for l in lines {
           let part = l.segs.last().at(1).map(f => f.at(1)).join()
           near(l.end, width(st, part))
           assert(l.end <= 100.03)
         }",
    );
    // One of many lines stays quick.
    check_layout(
        "let st = style(0)
         let lines = o2p-pptx-lines((st,), 100, (para(word(\"AV\" * 10000)),), true)
         assert(lines.len() > 1000)",
    );
}

#[test]
fn an_ellipsis_cuts_only_the_joined_word_at_the_edge() {
    check_layout(
        "let st = style(0)
         let space = (1, 0, \" \", 0, false, false)
         let paras = (para(word(\"AVAV\"), space, word(\"AVAV\")), para(word(\"x\")))
         let whole = o2p-pptx-lines((st,), 400, paras, true)
         let fits = o2p-pptx-cut((st,), 24, whole, true).last().segs.last().at(1)
         assert.eq(fits.map(f => f.at(1)), (\"AVAV\", \" \", \"AVAV\", \"…\"))
         let edge = whole.first().end + width(st, \"…\") - 20
         let lines = whole.map(l => l + (limit: edge))
         let cut = o2p-pptx-cut((st,), 24, lines, true).last()
         let kept = cut.segs.last().at(1)
         assert.eq(kept.first().at(1), \"AVAV\")
         assert(kept.at(2).at(1) in (\"AVA\", \"AV\"), message: repr(kept))
         near(kept.at(2).at(2).at(0), width(st, kept.at(2).at(1)))
         assert(cut.end <= edge + 0.03)",
    );
    check_layout(
        "assert.eq(o2p-joined-clusters(\"ತ್ರ್ಯಾ\u{200C}ಕ\").len(), 2)
         assert.eq(o2p-joined-clusters(\"ab\"), (\"a\", \"b\"))
         assert.eq(o2p-joined-clusters(\"\"), ())",
    );
}

#[test]
fn a_bullet_of_a_missing_symbol_font_is_drawn() {
    let context =
        crate::render::font_context::FontSearchContext::for_test(Vec::new(), &["Arial"], &[], &[]);
    crate::render::font_subst::with_font_search_context(Some(&context), || {
        let square = drawn_bullet("Wingdings 2", "\u{F0A0}").expect("a square");
        assert!((square.width - 0.194).abs() < 1e-9 && (square.bottom - 0.266).abs() < 1e-9);
        for (family, text) in [
            ("Wingdings 2", "\u{F096}"),
            ("wingdings 2", "\u{2013}"),
            ("Wingdings 2", "\u{F09B}"),
            ("Wingdings 2", "\u{F09E}"),
            ("Wingdings 2", "\u{F0A4}"),
            ("Wingdings 2", "\u{F0AE}"),
            ("Wingdings 2", "\u{F0C9}"),
            ("Wingdings 3", "\u{F075}"),
            ("Webdings", "4"),
        ] {
            let bullet = drawn_bullet(family, text).expect(text);
            // Huge and tiny text give Typst nothing it stops at.
            for size in [0.1, 18.0, 4000.0] {
                let drawn = format!(
                    "#set page(width: auto, height: auto)\n#({})",
                    bullet.typst(size, "black")
                );
                crate::render::pdf::compile_to_pdf(&drawn, &[], None, &[], false, false)
                    .expect("a drawing");
            }
        }
        // The disc stands in the middle of its ring.
        let target = drawn_bullet("Wingdings 2", "\u{F09E}").expect("a ring");
        let drawn = target.typst(100.0, "black");
        assert!(drawn.starts_with(&format!(
            "box(width: {}pt, height: {}pt, {{ place(top + left, ",
            number(target.width * 100.0),
            number(target.height * 100.0)
        )));
        assert!(drawn.contains("place(center + horizon, circle"));
        assert!(drawn_bullet("Wingdings", "\u{F06C}").is_none());
        assert!(drawn_bullet("Wingdings 2", "").is_none());
        assert!(drawn_bullet("Wingdings 2", "ab").is_none());
        assert!(drawn_bullet("Wingdings 2", "\u{F021}").is_none());
    });
    let context = crate::render::font_context::FontSearchContext::for_test(
        Vec::new(),
        &["Wingdings 2"],
        &[],
        &[],
    );
    crate::render::font_subst::with_font_search_context(Some(&context), || {
        assert!(drawn_bullet("Wingdings 2", "\u{F0A0}").is_none());
    });
}

#[test]
fn a_right_to_left_paragraph_starts_at_the_right_edge() {
    let text = Text::new(&["aa\tbb"]).style(|style| {
        style.direction = Some(crate::ir::TextDirection::Rtl);
        style.alignment = Some(Alignment::Right);
        style.indent_left = Some(30.0);
        style.indent_first_line = Some(0.0);
    });
    let glyphs = text.glyphs();
    let x_of = |character: &str| {
        let glyph = glyphs.iter().find(|glyph| glyph.character == character);
        glyph.expect("printed").x - LEFT
    };
    assert_near(x_of("a"), 300.0 - 30.0 - advance("aa", 20.0));
    // The tab stop is measured from the right too.
    assert_near(x_of("b"), 300.0 - 72.0 - advance("bb", 20.0));
}

#[test]
fn a_soft_hyphen_prints_only_where_the_line_breaks() {
    let word = "aaaa\u{AD}bbbb";
    assert_eq!(texts(Text::new(&[word]).lines()), ["aaaabbbb"]);
    let narrow = Text::new(&[word]).size(advance("aaaa-", 20.0) + 2.0, 200.0);
    assert_eq!(texts(narrow.lines()), ["aaaa-", "bbbb"]);
}

/// A length in whole dots of a printer with 600 an inch.
fn dots(length: f64) -> f64 {
    (length / 0.12).round() * 0.12
}

#[test]
fn letter_spacing_adds_to_the_grid_of_the_letters_as_it_is() {
    let next_x = |spacing: f64| {
        let mut spaced = run("aaaa", FACE, 20.0);
        spaced.style.letter_spacing = Some(spacing);
        let glyphs = Text::of(vec![vec![spaced, run("b", FACE, 20.0)]]).glyphs();
        let next = glyphs.iter().find(|glyph| glyph.character == "b");
        next.expect("printed").x - LEFT
    };
    assert_near(next_x(0.05), advance("aaaa", 20.0) + 0.2);
    assert_near(next_x(0.2), advance("aaaa", 20.0) + 0.8);
    assert_near(next_x(-0.55), advance("aaaa", 20.0) - 2.2);
}

#[test]
fn no_spacing_takes_a_letter_back_past_the_one_before() {
    let mut tight = run("mi", FACE, 20.0);
    tight.style.letter_spacing = Some(-10.0);
    let glyphs = Text::of(vec![vec![tight, run("b", FACE, 20.0)]]).glyphs();
    let after_m = advance("m", 20.0) - 10.0;
    assert!(after_m > 0.0 && advance("i", 20.0) < 10.0);
    assert_near(glyphs[1].x - LEFT, after_m);
    assert_near(glyphs[2].x - LEFT, after_m);
}

/// One run for each character of `text`, in colours of their own, so that the
/// PDF states where each one stands.
fn letters(text: &str) -> Vec<Run> {
    text.chars()
        .zip(0..)
        .map(|(character, shade)| {
            let mut run = run(&character.to_string(), FACE, 20.0);
            run.style.color = Some(Color::new(shade, 0, 0));
            run
        })
        .collect()
}

/// The x of each letter on the only line of `text`, in a box of 300pt.
fn spread(text: &str, justification: Justification) -> Vec<f64> {
    let glyphs = Text::of(vec![letters(text)])
        .style(|style| {
            style.alignment = Some(Alignment::Justify);
            style.line_break_rules.justification = Some(justification);
        })
        .glyphs();
    glyphs.iter().map(|glyph| glyph.x - LEFT).collect()
}

#[test]
fn distributed_letters_fill_even_the_last_line() {
    let step = advance("a", 20.0) + (300.0 - 4.0 * advance("a", 20.0)) / 3.0;
    let letters = spread("aaaa", Justification::Letters);
    for (index, x) in letters.iter().enumerate() {
        assert_near(*x, index as f64 * step);
    }
    // A letter on its own stands in the middle.
    let alone = spread("a", Justification::Letters);
    assert_near(alone[0], (300.0 - advance("a", 20.0)) / 2.0);
    // Any other justified line only fills when another follows it.
    assert_near(spread("aaaa", Justification::Usual)[1], advance("a", 20.0));
}

#[test]
fn a_distributed_space_first_grows_to_half_its_size() {
    let glyphs = spread("a a", Justification::Letters);
    let room = 300.0 - 2.0 * advance("a", 20.0) - 10.0;
    assert_near(glyphs[1], 300.0 - advance("a", 20.0));
    assert!(room > 0.0);
    let four = spread("ab cd", Justification::Letters);
    let gap = (300.0 - advance("abcd", 20.0) - 10.0) / 4.0;
    assert_near(four[1], advance("a", 20.0) + gap);
    assert_near(four[2], advance("ab", 20.0) + 10.0 + 3.0 * gap);
}

fn ruled(text: &str, size: f64, pattern: UnderlinePattern, heavy: bool) -> Run {
    let mut run = run(text, FACE, size);
    run.style.underline = Some(true);
    run.style.underline_style = Some(UnderlineStyle { pattern, heavy });
    run
}

#[track_caller]
fn assert_rules(rules: &[[f64; 4]], expected: &[[f64; 4]]) {
    assert_eq!(rules.len(), expected.len(), "{rules:?}");
    for (rule, expected) in rules.iter().zip(expected) {
        for (actual, expected) in rule.iter().zip(expected) {
            assert_near(*actual, *expected);
        }
    }
}

#[test]
fn a_rule_hangs_from_the_height_its_font_states() {
    let [below, thickness, above, struck] =
        crate::render::pdf::font_rules_em(FACE, None, false).expect("the embedded face");
    let (top, t) = (
        dots(ascent(FACE, 20.0)) + dots(below * 20.0),
        dots(thickness * 20.0),
    );
    let width = advance("aa", 20.0);
    let rules = |pattern, heavy| Text::of(vec![vec![ruled("aa", 20.0, pattern, heavy)]]).rules();
    assert_rules(
        &rules(UnderlinePattern::Solid, false),
        &[[0.0, top, width, top + t]],
    );
    assert_rules(
        &rules(UnderlinePattern::Solid, true),
        &[[0.0, top - t, width, top + t / 2.0]],
    );
    assert_rules(
        &rules(UnderlinePattern::Double, false),
        &[
            [0.0, top - t, width, top - t / 2.0],
            [0.0, top + t / 2.0, width, top + t],
        ],
    );
    let waves = rules(UnderlinePattern::DoubleWave, false);
    assert_eq!(waves.len(), 2);
    assert_near(waves[0][1], top - t);
    assert_near(waves[1][3], top + t);

    let mut twice = run("aa", FACE, 20.0);
    twice.style.strikethrough = Some(true);
    twice.style.double_strikethrough = Some(true);
    let (top, t) = (
        dots(ascent(FACE, 20.0)) - dots(above * 20.0),
        dots(struck * 20.0),
    );
    assert_rules(
        &Text::of(vec![vec![twice]]).rules(),
        &[
            [0.0, top - t, width, top],
            [0.0, top + t, width, top + 2.0 * t],
        ],
    );
}

#[test]
fn baselines_and_rules_keep_to_the_printers_dots() {
    let [below, thickness, ..] =
        crate::render::pdf::font_rules_em(FACE, None, false).expect("the embedded face");
    for size in [11.0, 13.0, 17.0, 23.0] {
        let text = || Text::of(vec![vec![ruled("a", size, UnderlinePattern::Solid, false)]]);
        let drift = page_drift(TOP + 100.0);
        let baseline = dots(ascent(FACE, size)) + drift;
        let glyph = text().glyphs().remove(0);
        assert!((glyph.y - TOP - baseline).abs() < 0.02, "{size}: {glyph:?}");
        let [_, top, _, bottom] = text().rules()[0];
        let seat = baseline + dots(below * size);
        assert!((top - seat).abs() < 0.02, "{size}: {top}, not {seat}");
        assert!((bottom - top - dots(thickness * size)).abs() < 0.02);
    }
}

#[test]
fn an_east_asian_font_sets_the_underline_of_all_text() {
    let mut latin = ruled("aa", 40.0, UnderlinePattern::Solid, false);
    latin.style.east_asian_font_family = Some("SimSun-like, and missing".to_string());
    let [_, top, _, bottom] = Text::of(vec![vec![latin]]).rules()[0];
    // As Calibri states them, which is what PowerPoint prints for the font.
    assert_near(top, ascent(FACE, 40.0) + 0.1133 * 40.0);
    assert_near(bottom - top, 0.0654 * 40.0);
}

#[test]
fn dashes_alternate_with_gaps_up_to_the_end_of_the_text() {
    let thickness =
        crate::render::pdf::font_rules_em(FACE, None, false).expect("the embedded face")[1];
    let t = dots(20.0 * thickness);
    let run = ruled("aaaa", 20.0, UnderlinePattern::DotDash, false);
    let rules = Text::of(vec![vec![run]]).rules();
    assert_near(rules[0][2], 3.0 * t);
    assert_near(rules[1][0], 5.0 * t);
    assert_near(rules[1][2], 6.0 * t);
    assert_near(rules[2][0], 8.0 * t);
    assert!(rules.last().expect("dashes")[2] <= advance("aaaa", 20.0) + 0.12);
}

#[test]
fn neighbours_share_one_rule_and_lowered_text_has_its_own() {
    let solid = |text, size| ruled(text, size, UnderlinePattern::Solid, false);
    let shifted = |shift| {
        let mut run = solid("a", 10.0);
        run.style.baseline_shift = Some(BaselineShiftEm(shift));
        run
    };
    let below = crate::render::pdf::font_rules_em(FACE, None, false).expect("the face")[0];
    // Two sizes average by width, a tab is underlined and the last space not.
    let rules = Text::of(vec![vec![solid("a", 20.0), solid("a\ta ", 40.0)]]).rules();
    assert_eq!(rules.len(), 1, "{rules:?}");
    assert_near(rules[0][2], 72.0 + advance("a", 40.0));
    let small = advance("a", 20.0) / rules[0][2];
    let mean = 20.0 * small + 40.0 * (1.0 - small);
    assert_near(rules[0][1], ascent(FACE, 40.0) + below * mean);

    let rules = Text::of(vec![vec![solid("a", 20.0), shifted(0.6), shifted(-0.4)]]).rules();
    assert_eq!(rules.len(), 2, "{rules:?}");
    assert_near(rules[0][1], ascent(FACE, 20.0) + below * 20.0);
    assert_near(rules[0][2], advance("a", 20.0) + advance("a", 10.0));
    assert_near(rules[1][1], ascent(FACE, 20.0) + 4.0 + below * 10.0);
}

#[test]
fn a_right_to_left_language_turns_its_marks_and_digits() {
    let hebrew = |text: &str, language| {
        let mut runs = letters(text);
        for run in &mut runs {
            run.style.line_language = Some(language);
        }
        Text::of(vec![runs]).glyphs()
    };
    let x_of = |glyphs: &[Glyph], character: &str| {
        let glyph = glyphs.iter().find(|glyph| glyph.character == character);
        glyph.expect("printed").x - LEFT
    };
    let turned = hebrew("1 2\u{5D0}", LineLanguage::RightToLeft);
    assert_near(x_of(&turned, "\u{5D0}"), 0.0);
    assert!(x_of(&turned, "1") > x_of(&turned, "2"));
    let kept = hebrew("1 2\u{5D0}", LineLanguage::Other);
    assert_near(x_of(&kept, "1"), 0.0);
    assert!(x_of(&kept, "\u{5D0}") > x_of(&kept, "2"));
}

/// A run holding `parts` of an equation.
fn equation(parts: &[&str], display: bool) -> Run {
    let mut run = run("x", FACE, 20.0);
    run.inline_box = Some(Box::new(crate::ir::InlineTextBox {
        content: parts
            .iter()
            .map(|part| {
                Block::MathEquation(MathEquation {
                    content: (*part).to_string(),
                    display,
                    opens_with: EquationOperator::None,
                })
            })
            .collect(),
        width: 0.0,
        height: 0.0,
        padding: Insets::default(),
        stroke: None,
        fill: None,
    }));
    run
}

#[test]
fn an_equation_stands_on_the_line_and_makes_room_for_itself() {
    let around = |parts: &[&str]| {
        let glyphs = Text::of(vec![
            vec![
                run("a", FACE, 20.0),
                equation(parts, true),
                run("b", FACE, 20.0),
            ],
            vec![run("c", FACE, 20.0)],
        ])
        .glyphs();
        let at = |character: &str| {
            let glyph = glyphs.iter().find(|glyph| glyph.character == character);
            let glyph = glyph.expect("printed");
            (glyph.x - LEFT, glyph.y - TOP)
        };
        (at("a"), at("b"), at("c"))
    };
    let (a, b, c) = around(&["\\u{3d}"]);
    assert_near(a.1, b.1);
    assert!(b.0 > a.0 + advance("a", 20.0) + 5.0);
    // A plain one is as high as its text.
    assert!((c.1 - a.1 - 24.0).abs() < 0.3, "{a:?} {c:?}");

    let fraction = "#math.frac($\\u{3d}$, $\\u{3d}$)";
    let (tall, _, below) = around(&[fraction]);
    assert!(tall.1 > a.1 + 5.0, "{tall:?}");
    assert!(below.1 - tall.1 > 24.0 + 5.0, "{below:?}");
}

/// The frame has a fifth of an em of room, and what is in it keeps its line.
#[test]
fn a_framed_part_of_an_equation_stays_on_the_line() {
    let glyphs = Text::of(vec![vec![equation(
        &["\\u{78}#o2p-math-frame($\\u{79}$)\\u{7a}"],
        false,
    )]])
    .glyphs();
    let bare = Text::of(vec![vec![equation(&["\\u{78}\\u{79}\\u{7a}"], false)]]).glyphs();
    assert_eq!((glyphs.len(), bare.len()), (3, 3));
    assert_near(glyphs[0].y, glyphs[1].y);
    assert_near(glyphs[1].y, glyphs[2].y);
    assert!((glyphs[1].x - bare[1].x - 0.2 * 20.0).abs() < 0.8);
}

/// Measured with six wrapped equations, each at five alignments.
#[test]
fn a_long_equation_breaks_at_its_relations_and_its_lines_start_together() {
    // Terms 40pt wide, each after an operator but the first.
    let term = |opens_with| {
        let space = match opens_with {
            EquationOperator::None => "",
            _ => "#math.class(\"normal\", box())",
        };
        let sign = match opens_with {
            EquationOperator::None => "",
            EquationOperator::Binary => "\\u{2b}",
            EquationOperator::Relation => "\\u{3d}",
        };
        Block::MathEquation(MathEquation {
            content: format!("{space}{sign}#h(40pt)\\u{{2e}}"),
            display: true,
            opens_with,
        })
    };
    use EquationOperator::{Binary, None, Relation};
    let lines = |terms: &[EquationOperator], together: bool| {
        let mut run = equation(&["x"], true);
        let held = run.inline_box.as_mut().expect("an equation");
        held.content = terms.iter().map(|opens_with| term(*opens_with)).collect();
        Text::of(vec![vec![run]])
            .size(210.0, 200.0)
            .style(|style| style.alignment = Some(Alignment::Center))
            .body(|body| body.paragraphs[0].lines_start_together = together)
            .lines()
    };
    let signs = |lines: &[(String, f64, f64)]| -> Vec<String> {
        lines.iter().map(|line| line.0.clone()).collect()
    };

    // The equals sign goes down although it and its term would fit.
    let wrapped = lines(&[None, Binary, Relation, Binary, Binary], true);
    assert_eq!(signs(&wrapped), [".+.", "=.+.+."]);
    // Without one, the line ends where it is full.
    let sum = lines(&[None, Binary, Binary, Binary, Binary], true);
    assert_eq!(signs(&sum), [".+.+.", "+.+."]);

    // The first starts with 40pt of nothing, the second with its sign: the
    // room before an operator is dropped at the start of a line.
    assert_near(wrapped[0].1 - 40.0, wrapped[1].1);
    let apart = lines(&[None, Binary, Relation, Binary, Binary], false);
    assert!(apart[0].1 - 40.0 > apart[1].1 + 10.0, "{apart:?}");
    assert_near(apart[1].1, wrapped[1].1);

    // Only the last line has the paragraph mark to make room for.
    assert_near(sum[0].2, 0.95 * 20.0);
}

/// `vert="wordArtVert"`: every character has a row of its font's line and a
/// sixth, and the columns follow one another from the left.
#[test]
fn stacked_letters_stand_upright_in_columns() {
    let (up, down) =
        crate::render::pdf::font_windows_metrics_em(FACE).expect("the embedded face measures");
    let row: f64 = (up + down) * 7.0 / 6.0 * 20.0;
    let first: f64 = (up + (up + down) / 6.0) * 20.0;
    let stacked = |from_left: bool| {
        Text::new(&["ab cd"])
            .body(|body| {
                body.upright = UprightCharacters::All;
                body.lines_from_left = from_left;
            })
            .boxed(|text_box| text_box.text_rotation_deg = Some(90.0))
            .size(300.0, 4.5 * row)
            .glyphs()
    };
    let glyphs = stacked(true);
    let text: String = glyphs
        .iter()
        .map(|glyph| glyph.character.as_str())
        .collect();
    assert_eq!(text, "abcd");
    assert!(glyphs.iter().all(|glyph| glyph.angle.abs() < 0.01));
    // The space keeps its row, and leaves one: too few for the second word.
    for (glyph, rows) in glyphs.iter().zip([0.0, 1.0, 0.0, 1.0]) {
        assert_near(glyph.y - TOP, first + rows * row);
    }
    let middle = |glyph: &Glyph| glyph.x - LEFT + advance(&glyph.character, 20.0) / 2.0;
    assert!((middle(&glyphs[0]) - row / 2.0).abs() < 0.3);
    assert!((middle(&glyphs[2]) - row * 1.5).abs() < 0.3);
    assert!((middle(&glyphs[3]) - row * 1.5).abs() < 0.3);

    let from_right = stacked(false);
    assert!((middle(&from_right[0]) - (300.0 - row / 2.0)).abs() < 0.3);
    assert!((middle(&from_right[3]) - (300.0 - row * 1.5)).abs() < 0.3);
}

/// A word longer than a column goes on in the next, and so does any word where
/// the deck breaks words between letters.
#[test]
fn stacked_words_break_where_they_must_or_may() {
    let columns = |text: &str, breaks_words: Option<bool>| {
        let mut paragraph = vec![run(text, FACE, 20.0)];
        paragraph[0].style.line_language = Some(LineLanguage::Other);
        let glyphs = Text::of(vec![paragraph])
            .body(|body| {
                body.upright = UprightCharacters::All;
                body.lines_from_left = true;
            })
            .boxed(|text_box| text_box.text_rotation_deg = Some(90.0))
            .style(|style| style.line_break_rules.breaks_words = breaks_words)
            .size(300.0, 120.0)
            .glyphs();
        let mut columns: Vec<String> = Vec::new();
        let mut last: f64 = f64::MAX;
        for glyph in glyphs {
            if glyph.y <= last {
                columns.push(String::new());
            }
            last = glyph.y;
            columns.last_mut().unwrap().push_str(&glyph.character);
        }
        columns
    };
    assert_eq!(columns("abcdef", None), ["abcd", "ef"]);
    assert_eq!(columns("ab cd", None), ["ab", "cd"]);
    assert_eq!(columns("ab cd", Some(true)), ["abc", "d"]);
}

#[test]
fn lines_past_the_end_are_left_out_when_the_box_says_so() {
    let printed = |overflow: TextOverflow, height: f64| -> String {
        Text::new(&["abcd bcda cdab"])
            .body(|body| body.overflow = overflow)
            .size(advance("abcd", 20.0) + 2.0, height)
            .glyphs()
            .iter()
            .map(|glyph| glyph.character.as_str())
            .collect::<String>()
    };
    assert_eq!(printed(TextOverflow::Shown, 50.0), "abcdbcdacdab");
    assert_eq!(printed(TextOverflow::Cut, 50.0), "abcdbcda");
    assert_eq!(printed(TextOverflow::Cut, 80.0), "abcdbcdacdab");
    // One line is printed however low the box.
    assert_eq!(printed(TextOverflow::Cut, 5.0), "abcd");
    let cut = printed(TextOverflow::Ellipsis, 50.0);
    assert!(
        cut.starts_with("abcdb") && cut.ends_with('\u{2026}'),
        "{cut}"
    );
    assert!(!cut.contains("bcda"));
}

/// `vert="eaVert"`: an East Asian character stands in the middle of its turned
/// line, directly after what comes before it.
#[test]
fn upright_east_asian_characters_stay_in_their_line() {
    let glyphs = Text::new(&["a\u{65E5}\u{672C}"])
        .body(|body| body.upright = UprightCharacters::EastAsian)
        .boxed(|text_box| text_box.text_rotation_deg = Some(90.0))
        .glyphs();
    let start: f64 = TOP + advance("a", 20.0);
    let upright: Vec<&Glyph> = glyphs
        .iter()
        .filter(|glyph| glyph.angle.abs() < 0.01)
        .collect();
    // No host needs an East Asian font to run the rest.
    for (index, glyph) in upright.iter().enumerate() {
        assert_near(glyph.y, start + index as f64 * 20.0 + 0.859 * 20.0);
        assert!(glyph.x > LEFT + 300.0 - 1.2 * 20.0 && glyph.x + 20.0 < LEFT + 300.0 + 0.1);
    }
}

/// MuPDF's viewers garble some fonts turned by exactly 45 degrees.
#[test]
fn turned_text_keeps_off_the_exact_diagonal() {
    let angle = |turn: f64| {
        let glyphs = Text::new(&["a"])
            .size(60.0, 60.0)
            .boxed(|text_box| text_box.shape_rotation_deg = Some(turn))
            .glyphs();
        glyphs[0].angle
    };
    // To the steeper side: the flatter one goes wrong for a whole degree.
    for (turn, steeper) in [(45.0, 0.1), (135.0, -0.1), (225.0, 0.1), (315.0, -0.1)] {
        let off: f64 = angle(turn) - turn;
        assert!((off - steeper).abs() < 0.02, "{turn}: {off}");
    }
    assert!((angle(30.0) - 30.0).abs() < 0.005);
    // Vertical writing turns the text once more.
    let vertical = Text::new(&["a"])
        .size(60.0, 60.0)
        .boxed(|text_box| {
            text_box.shape_rotation_deg = Some(45.0);
            text_box.text_rotation_deg = Some(90.0);
        })
        .glyphs();
    assert!((vertical[0].angle - 134.9).abs() < 0.02);
}

/// The widths of a font this machine lacks are those of level letters.
#[test]
fn stacked_letters_of_a_missing_font_are_a_row_high() {
    let context =
        crate::render::font_context::FontSearchContext::for_test(Vec::new(), &[], &[], &[]);
    let source = |upright: UprightCharacters| {
        let mut ctx = GenCtx::new();
        let mut styles = Styles::new(&mut ctx);
        crate::render::font_subst::with_font_search_context(Some(&context), || {
            styles.index(&run("ab", "Verdana", 20.0), "ab", upright);
        });
        styles.source
    };
    assert!(source(UprightCharacters::None).contains("v: \"verdana\""));
    assert!(source(UprightCharacters::All).contains("v: none"));
}

#[test]
fn a_dash_is_kerned_with_the_letter_after_it_and_not_with_the_one_before() {
    // PowerPoint's own output: `T-` and `T;` stand apart, `-T` close up.
    let second = |text: &str, kerning| {
        let mut run = run(text, FACE, 100.0);
        run.style.pair_kerning = Some(kerning);
        Text::of(vec![vec![run]]).glyphs()[1].x - LEFT
    };
    let kerned = PairKerning::AtOrAbovePt(1.0);
    for apart in ["T-", "T;", "T-T"] {
        assert_near(second(apart, kerned), advance("T", 100.0));
    }
    for close in ["-T", "\u{2013}T"] {
        let dash: String = close.chars().take(1).collect();
        assert_near(second(close, PairKerning::Never), advance(&dash, 100.0));
        assert!(
            second(close, kerned) < advance(&dash, 100.0) - 1.0,
            "{close}"
        );
    }
}

#[test]
fn an_emoji_is_a_part_of_its_own_with_all_that_changes_it() {
    let length = |text: &str| emoji_end(text).map(|end| text[..end].chars().count());
    assert_eq!(length("\u{1F600}a"), Some(1));
    assert_eq!(length("\u{2705}\u{2705}"), Some(1));
    // A heart is text unless a selector follows it, and an emoji is not if one does.
    assert_eq!(length("\u{2764}"), None);
    assert_eq!(length("\u{2764}\u{FE0F}b"), Some(2));
    assert_eq!(length("\u{2B50}\u{FE0E}"), None);
    assert_eq!(length("\u{1F44D}\u{1F3FD} "), Some(2));
    assert_eq!(length("\u{1F468}\u{200D}\u{1F469}\u{200D}"), Some(4));
    assert_eq!(length("a\u{1F600}"), None);
    // Only a character with an emoji form can be asked for as one.
    for text in [
        "a\u{FE0F}",
        " \u{FE0F}",
        "\t\u{FE0F}",
        "\n\u{FE0F}",
        "1\u{FE0F}",
    ] {
        assert_eq!(length(text), None, "{text:?}");
    }
    assert_eq!(length("1\u{FE0F}\u{20E3}2"), Some(3));
    // A joiner joins only pictures.
    assert_eq!(length("\u{1F600}\u{200D} a"), Some(2));
    assert_eq!(length("\u{1F600}\u{200D}\nb"), Some(2));
    assert_eq!(
        length("\u{1F468}\u{200D}\u{2764}\u{FE0F}\u{200D}\u{1F468}"),
        Some(6)
    );
    assert_eq!(length(""), None);
}

#[test]
fn an_emoji_takes_the_room_of_the_windows_font() {
    let width = |text: &str| {
        let runs = vec![run(text, FACE, 40.0)];
        let glyphs = Text::of(vec![runs]).glyphs();
        let after = glyphs.iter().find(|glyph| glyph.character == "n");
        after.expect("printed").x - LEFT
    };
    let room = width("\u{1F600}n");
    let with_two = width("\u{1F600}\u{2764}\u{FE0F}n");
    // A machine without a font for it has nothing to print it with.
    if emoji_family().is_some() {
        assert_near(room, 54.875);
        assert_near(with_two, 2.0 * 54.875);
    }
}

#[test]
fn an_emoji_in_a_justified_line_prints() {
    let glyphs = Text::new(&["\u{1F600} aa aa aa aa aa aa aa aa aa aa"])
        .style(|style| style.alignment = Some(Alignment::Justify))
        .size(120.0, 200.0)
        .glyphs();
    assert!(glyphs.iter().filter(|glyph| glyph.character == "a").count() == 20);
}

#[test]
fn an_emoji_keeps_its_size_in_a_stretched_line() {
    let emoji = |alignment, spacing: f64| {
        let mut run = run("\u{1F600}n n\u{1F600}n", FACE, 20.0);
        run.style.letter_spacing = Some(spacing);
        Text::of(vec![vec![run]])
            .size(400.0, 100.0)
            .style(|style| {
                style.alignment = Some(Alignment::Justify);
                style.line_break_rules.justification = alignment;
            })
            .glyphs()
    };
    let plain = emoji(None, 0.0);
    let stretched = emoji(Some(Justification::Letters), 0.0);
    let spaced = emoji(None, 6.0);
    if emoji_family().is_none() {
        return;
    }
    let last = |glyphs: &[Glyph]| glyphs.last().expect("printed").x - LEFT;
    // The line is filled, and yet the pictures are as large as before.
    assert!(last(&stretched) > 380.0 && last(&plain) < 150.0);
    for glyphs in [&stretched, &spaced] {
        for (glyph, before) in glyphs.iter().zip(&plain) {
            assert_near(glyph.size, before.size);
        }
    }
}

#[test]
fn a_word_of_many_lines_loses_no_letter() {
    // More letters on a line than are looked at together.
    let word: String = ('a'..='z').cycle().take(3_000).collect();
    let mut long = run(&word, FACE, 1.0);
    long.style.pair_kerning = None;
    let lines = Text::of(vec![vec![long]]).size(350.0, 100.0).lines();
    assert!(lines.len() > 2 && lines[0].0.len() > 500, "{}", lines.len());
    let read: String = lines.iter().map(|line| line.0.as_str()).collect();
    assert_eq!(read, word);
}

#[test]
fn an_ellipsis_after_an_emoji_is_as_large_as_the_letters() {
    let glyphs = Text::new(&["aaaa \u{1F600}\u{B}aaaa"])
        .body(|body| body.overflow = TextOverflow::Ellipsis)
        .size(95.0, 24.0)
        .glyphs();
    // Room for the letters, the emoji and an ellipsis of 20pt text, not for
    // one of the emoji's size.
    if emoji_family().is_some() {
        let mark = glyphs.iter().find(|glyph| glyph.character == "\u{2026}");
        let filled = advance("aaaa ", 20.0) + 27.5;
        assert_near(mark.expect("the ellipsis").x - LEFT, filled);
    }
}

#[test]
fn a_chain_of_thousands_of_joined_parts_converts() {
    // Kerned text is cut before each semicolon, and none of the parts may
    // start a line.
    let kerned = |width: f64, wraps: bool| {
        let mut run = run(&"a;".repeat(11_000), FACE, 4.0);
        run.style.pair_kerning = Some(PairKerning::AtOrAbovePt(0.0));
        let mut text = Text::of(vec![vec![run]]).size(width, 400.0);
        text.text_box.no_wrap = !wraps;
        text.glyphs().len()
    };
    assert!(kerned(400.0, true) > 2_000);
    assert!(kerned(400.0, false) > 100);
}

#[test]
fn a_latin_font_does_not_say_how_heavy_east_asian_text_is() {
    let source = |east_asian: Option<&str>, bold: bool| {
        let mut run = run("\u{4E2D}", "Segoe UI Semibold", 20.0);
        run.style.bold = Some(bold);
        run.style.east_asian_font_family = east_asian.map(str::to_string);
        let mut context = GenCtx::new();
        let mut styles = Styles::new(&mut context);
        styles.index(&run, "\u{4E2D}", UprightCharacters::None);
        styles.source
    };
    for family in [Some("Microsoft YaHei"), None] {
        assert!(!source(family, false).contains("weight:"));
        assert!(source(family, true).contains("weight: \"bold\""));
    }
}

/// As PowerPoint printed a list of such bullets.
#[test]
fn a_symbol_bullet_may_be_named_by_its_windows_character() {
    for (character, code) in [
        ('\u{8C}', 0x8C),
        ('\u{F08C}', 0x8C),
        ('\u{152}', 0x8C),
        ('\u{201A}', 0x82),
        ('\u{17D}', 0x8E),
        ('\u{2022}', 0x95),
        ('\u{20AC}', 0x80),
        ('\u{178}', 0x9F),
        ('\u{FC}', 0xFC),
        ('\u{2794}', 0x94),
        ('\0', 0),
    ] {
        assert_eq!(symbol_code(character), code, "{character:?}");
    }
}

#[test]
fn a_circled_number_has_a_look_alike() {
    let look_alike = |code| wingdings_look_alike("Wingdings", code);
    assert_eq!(look_alike(0x81), Some("\u{2460}"));
    assert_eq!(look_alike(0x8A), Some("\u{2469}"));
    assert_eq!(look_alike(0x8B), None);
    assert_eq!(look_alike(0x8C), Some("\u{2776}"));
    assert_eq!(look_alike(0x95), Some("\u{277F}"));
}

#[test]
fn east_asian_marks_count_with_the_whole_of_their_width_at_a_line_end() {
    // Typst sets a mark that starts or ends a line at half its width, and
    // measures it so; PowerPoint does not.
    let japanese = |text: &str| {
        let mut run = run(text, "Noto Sans CJK SC", 20.0);
        run.style.line_language = Some(LineLanguage::Japanese);
        Text::of(vec![vec![run]]).size(201.0, 200.0).lines()
    };
    let marks = japanese("「あい」「う」「」あいうえお");
    let letters = japanese(&"あ".repeat(15));
    if letters[0].0.chars().count() == 10 {
        assert_eq!(marks[0].0.chars().count(), 10);
    }
}

#[test]
fn a_number_before_right_to_left_text_runs_with_its_alignment() {
    let marker = |alignment| {
        let text = Text::new(&["\u{5E9}"])
            .style(|style| {
                style.direction = Some(crate::ir::TextDirection::Rtl);
                style.indent_left = Some(60.0);
                style.indent_first_line = Some(-60.0);
                style.alignment = alignment;
            })
            .body(|body| {
                body.paragraphs[0].marker = Some(PowerPointMarker {
                    text: "1.".to_string(),
                    style: run("", FACE, 20.0).style,
                    picture: None,
                });
            });
        let glyphs = text.glyphs();
        let at = |wanted: &str| {
            let glyph = glyphs.iter().find(|glyph| glyph.character == wanted);
            glyph.expect("the number").x
        };
        // The reader of the PDF takes a lone digit for one without a width.
        at("1") < at(".") + 1.0
    };
    assert!(marker(None));
    assert!(marker(Some(Alignment::Right)));
    assert!(!marker(Some(Alignment::Center)));
    assert!(!marker(Some(Alignment::Justify)));
}

#[test]
fn heavy_families_are_slanted_and_thickened_as_windows_does() {
    let source = |family: &str, bold: bool, italic: bool| {
        let mut run = run("a", family, 20.0);
        (run.style.bold, run.style.italic) = (Some(bold), Some(italic));
        let mut context = GenCtx::new();
        let mut styles = Styles::new(&mut context);
        styles.index(&run, "a", UprightCharacters::None);
        styles.source
    };
    // Arial Black has neither a bold nor an italic of its own.
    assert!(source("Arial Black", false, true).contains("k: true"));
    assert!(source("Arial Black", true, false).contains("stroke:"));
    // Segoe UI Semibold is its own bold.
    let plain = source("Segoe UI Semibold", false, false);
    assert_eq!(source("Segoe UI Semibold", true, false), plain);
    assert!(!plain.contains("stroke:"));
}
