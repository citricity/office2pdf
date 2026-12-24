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
}

#[derive(Default)]
struct Glyphs {
    height: f64,
    seen: Vec<Glyph>,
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
        _font_size: f64,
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
            });
        }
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
        let document = Document {
            metadata: crate::ir::Metadata::default(),
            pages: vec![page],
            styles: crate::ir::StyleSheet::default(),
        };
        let pdf = crate::render_document(&document).expect("the slide should render");
        let pdf = pdf_extract::Document::load_mem(&pdf).expect("the PDF should load");
        let mut glyphs = Glyphs::default();
        pdf_extract::output_doc_page(&pdf, &mut glyphs, 1).expect("the page should be readable");
        glyphs.seen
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
fn hostile_numbers_still_give_a_page() {
    for value in [f64::NAN, f64::INFINITY, -1e300, 1e300, 0.0] {
        let glyphs = Text::new(&["ab cd\tef", "mmmmmmmmmmmmmmmm"])
            .style(|style| {
                style.indent_left = Some(value);
                style.indent_first_line = Some(value);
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

#[test]
fn text_whose_breaks_need_a_dictionary_is_left_to_typst() {
    let text = Text::new(&["\u{E01}\u{E02}"]);
    let body = text
        .text_box
        .powerpoint
        .clone()
        .expect("a slide's text box");
    let mut out = String::new();
    assert!(!write_text_body(
        &mut out,
        &text.text_box,
        &body,
        100.0,
        100.0,
        &mut GenCtx::new(),
    ));
    assert!(out.is_empty());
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

#[test]
fn letter_spacing_is_rounded_to_an_eighth_of_a_point() {
    let next_x = |spacing: f64| {
        let mut spaced = run("aaaa", FACE, 20.0);
        spaced.style.letter_spacing = Some(spacing);
        let glyphs = Text::of(vec![vec![spaced, run("b", FACE, 20.0)]]).glyphs();
        let next = glyphs.iter().find(|glyph| glyph.character == "b");
        next.expect("printed").x - LEFT
    };
    assert_near(next_x(0.05), advance("aaaa", 20.0));
    assert_near(next_x(0.2), advance("aaaa", 20.0) + 4.0 * 0.25);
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
