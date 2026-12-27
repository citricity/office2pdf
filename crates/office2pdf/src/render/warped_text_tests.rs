use super::*;

#[test]
fn lines_are_shared_as_powerpoint_shares_them() {
    // Four lines on a button: two over the top, one across, one below.
    assert_eq!(shares(4, 3), vec![0..2, 2..3, 3..4]);
    assert_eq!(shares(7, 3), vec![0..3, 3..5, 5..7]);
    assert_eq!(shares(2, 3), vec![0..1, 1..2, 2..2]);
}

#[test]
fn a_track_crosses_a_line_a_little_above_its_baseline() {
    // Ascent and descent of Arial, Courier New and Verdana, and how far below
    // the track PowerPoint puts their baselines.
    for (ascent, descent, drop) in [
        (1854.0, -434.0, 0.193),
        (1705.0, -615.0, 0.103),
        (2059.0, -430.0, 0.213),
    ] {
        assert!((track_rise(ascent, descent) + drop).abs() < 0.002);
    }
    assert!(track_rise(0.0, 0.0).is_finite());
}

#[test]
fn a_marker_reads_back() {
    let marker: String = warp_marker(
        "textWave1",
        (400.0, 200.0),
        &[0.5, 1.0],
        &[("adj1".to_string(), 12_500.0)],
        Fit {
            wraps: true,
            fills_track: false,
        },
        Some([0.0, -1.0, 1.0, 0.0]),
        None,
    );
    let warp: Warp = parse_marker(&marker).unwrap();
    assert_eq!(warp.alignments, vec![0.5, 1.0]);
    assert!(warp.fit.wraps && !warp.fit.fills_track);
    assert!(matches!(warp.outline, WarpOutline::Bands(_)));
    assert_eq!(warp.camera, Some([0.0, -1.0, 1.0, 0.0]));
    assert!(parse_marker("o2p-warp|textWave1|x|y||").is_none());
}

/// The text runs of a page with this text in a warped box of 200 by 100 points.
fn warped(preset: &str, fit: Fit, text: &str) -> Vec<crate::render::pdf::PlacedTextRun> {
    let marker: String = warp_marker(preset, (200.0, 100.0), &[0.5], &[], fit, None, None);
    let source: String = format!(
        "#set text(font: \"Libertinus Serif\", size: 20pt)\n\
         #box(width: 200pt, height: 100pt, clip: true)[#place(top + left, metadata(\"{marker}\"))\
         #place(top + left)[{text}]]\n\nPlain"
    );
    crate::render::pdf::compiled_text_runs(&source, 0).unwrap()
}

fn texts(runs: &[crate::render::pdf::PlacedTextRun]) -> Vec<(&str, u8)> {
    runs.iter()
        .map(|run| (run.text.as_str(), run.fill_rgba.unwrap()[3]))
        .collect()
}

/// PowerPoint keeps the text itself, unseen, for readers to select.
#[test]
fn stretched_text_is_drawn_as_outlines_over_clear_text() {
    let runs = warped("textPlain", Fit::default(), "Bent");
    assert_eq!(texts(&runs), vec![("Bent", 0), ("Plain", 255)]);
}

/// Along a track each clear letter stands where its outline is drawn.
#[test]
fn text_on_a_track_is_read_letter_by_letter() {
    let runs = warped("textArchUp", Fit::default(), "Bent");
    assert_eq!(
        texts(&runs),
        vec![("B", 0), ("e", 0), ("n", 0), ("t", 0), ("Plain", 255)]
    );
}

/// An accent that is a glyph of its own is read with its letter, once.
#[test]
fn characters_of_several_glyphs_are_read_once() {
    let runs = warped("textArchUp", Fit::default(), "q\u{301}y");
    assert_eq!(
        texts(&runs),
        vec![("q\u{301}", 0), ("y", 0), ("Plain", 255)]
    );
}

/// Where the letters themselves are drawn, an accent is drawn with its own,
/// also one that is laid out as an item apart, being raised.
#[test]
fn accents_are_drawn_with_the_real_letters_on_a_track() {
    fn glyphs(frame: &Frame) -> Vec<usize> {
        (frame.items())
            .flat_map(|(_, item)| match item {
                FrameItem::Group(group) => glyphs(&group.frame),
                FrameItem::Text(text) => vec![text.glyphs.len()],
                _ => Vec::new(),
            })
            .collect()
    }
    let marker: String = warp_marker(
        "textArchUp",
        (200.0, 100.0),
        &[0.5],
        &[],
        Fit::default(),
        None,
        None,
    );
    let source: String = format!(
        "#set text(font: \"Libertinus Serif\", size: 20pt)\n\
         #box(width: 200pt, height: 100pt, clip: true)[#place(top + left, metadata(\"{marker}\"))\
         #place(top + left)[T\u{301}q\u{301}y]]"
    );
    let world = crate::render::pdf::MinimalWorld::new(&source, &[], &[]);
    let document = typst::compile::<typst_layout::PagedDocument>(&world)
        .output
        .expect("compiles");
    let mut pages = document.pages().to_vec();
    let _plain = plain_text::enter(true);
    warp_marked_text(&mut pages);
    assert_eq!(glyphs(&pages[0].frame), [2, 2, 1]);
}

/// A tagged PDF takes a link only between the tags of its element.
#[test]
fn a_link_on_a_track_is_in_a_tagged_pdf() {
    for text in [
        "#link(\"https://example.com\")[Bent]",
        "A #link(\"https://example.com\")[Bent] #link(\"https://example.org\")[word]",
    ] {
        for plain in [false, true] {
            let _plain = plain_text::enter(plain);
            let marker: String = warp_marker(
                "textArchUp",
                (200.0, 100.0),
                &[0.5],
                &[],
                Fit::default(),
                None,
                None,
            );
            let source: String = format!(
                "#box(width: 200pt, height: 100pt, clip: true)[\
                 #place(top + left, metadata(\"{marker}\"))#place(top + left)[{text}]]"
            );
            let pdf = crate::render::pdf::compile_to_pdf(&source, &[], None, &[], true, false);
            let pdf = pdf.unwrap_or_else(|error| panic!("{error}"));
            assert!(String::from_utf8_lossy(&pdf).contains("https://example.com"));
        }
    }
}

/// Readers tell words by the gap between them against the height of the type.
#[test]
fn stretched_letters_keep_their_words_apart() {
    let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() + (a.1 - b.1).abs() < 1e-9;
    assert!(near(kept_apart(1.0, 1.2, 0.35), (1.0, 1.2)));
    assert!(near(kept_apart(1.0, 8.0, 0.26), (1.0, 1.0)));
    assert!(near(kept_apart(1.8, 8.0, 0.13), (1.8, 1.0)));
    assert!(near(kept_apart(1.0, 8.0, f64::INFINITY), (1.0, 1.0 / 0.7)));
    assert!(near(kept_apart(9.0, 1.0, f64::INFINITY), (1.8, 1.0)));
}

fn line(text: &str, wraps: bool) -> (Option<f64>, Option<f64>) {
    let letters: Vec<Reach> = text
        .chars()
        .enumerate()
        .map(|(index, character)| Reach {
            left: index as f64,
            right: index as f64 + 1.0,
            is_space: character == ' ',
        })
        .collect();
    spaced_ends(&letters, wraps).unwrap_or_default()
}

/// Spaces make the ink PowerPoint stretches wider: whole before the text and
/// after a line that does not wrap.
#[test]
fn spaces_at_the_ends_of_a_line_count() {
    assert_eq!(line("ab", true), (None, None));
    assert_eq!(line(" ab", true), (Some(0.0), None));
    assert_eq!(line("ab  ", true), (None, Some(2.0)));
    assert_eq!(line("ab  ", false), (None, Some(4.0)));
    assert_eq!(line("  ", false), (None, None));
}

/// A camera's map leaves the middle of the drawn letters in place.
#[test]
fn a_camera_turns_the_letters_about_their_middle() {
    let transform = shown_about([0.0, -1.0, 1.0, 0.0], [10.0, 20.0, 50.0, 40.0]);
    let at = |x: f64, y: f64| dot(Point::new(Abs::pt(x), Abs::pt(y)).transform(transform));
    let near = |a: Dot, b: Dot| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9;
    assert!(near(at(30.0, 30.0), (30.0, 30.0)));
    assert!(near(at(50.0, 30.0), (30.0, 50.0)));
}

/// PowerPoint gave the letters of a WordArt a linear gradient over the box
/// round them, and a circular one a radius of half that box's diagonal.
#[test]
fn a_gradient_spans_the_letters_drawn() {
    fn containers(frame: &Frame, found: &mut Vec<Size>) {
        for (_, item) in frame.items() {
            match item {
                FrameItem::Group(group) => containers(&group.frame, found),
                FrameItem::Shape(shape, _) if matches!(shape.fill, Some(Paint::Gradient(_))) => {
                    found.push(frame.size());
                }
                _ => {}
            }
        }
    }
    let marker: String = warp_marker(
        "textInflate",
        (200.0, 100.0),
        &[0.5],
        &[],
        Fit::default(),
        None,
        None,
    );
    let spans = |kind: &str| {
        let source: String = format!(
            "#set text(font: \"Libertinus Serif\", size: 20pt, \
             fill: gradient.{kind}(red, blue, relative: \"parent\"))\n\
             #box(width: 200pt, height: 100pt, clip: true)[\
             #place(top + left, metadata(\"{marker}\"))#place(top + left)[HEH]]"
        );
        let world = crate::render::pdf::MinimalWorld::new(&source, &[], &[]);
        let document = typst::compile::<typst_layout::PagedDocument>(&world)
            .output
            .expect("compiles");
        let mut pages = document.pages().to_vec();
        warp_marked_text(&mut pages);
        let mut found = Vec::new();
        containers(&pages[0].frame, &mut found);
        assert_eq!(found.len(), 1, "one shape for all the letters");
        (found[0].x.to_pt(), found[0].y.to_pt())
    };
    let (width, height) = spans("linear");
    assert!(
        (width - 200.0).abs() < 1.0 && height < 100.5,
        "{width} {height}"
    );
    let (across, down) = spans("radial");
    assert!((across - width.hypot(height)).abs() < 1e-6 && across == down);
}

fn word_lines(fit: WordFit) -> WordLines {
    WordLines {
        fit,
        count: 3,
        written: vec![0, 2],
        rotation_deg: 315.0,
        aligns: [Some(FrameAlign::Center), Some(FrameAlign::End)],
    }
}

#[test]
fn the_lines_of_old_word_art_read_back() {
    for fit in [WordFit::Lines, WordFit::Ink] {
        let lines = word_lines(fit);
        assert_eq!(WordLines::parse(&lines.to_marker()), Some(lines));
    }
    let bare = WordLines {
        written: Vec::new(),
        aligns: [None, Some(FrameAlign::Start)],
        ..word_lines(WordFit::Ink)
    };
    assert_eq!(WordLines::parse(&bare.to_marker()), Some(bare));
    for broken in [
        "",
        "lines",
        "lines:x:0:0:--",
        "words:1:0:0:--",
        "ink:1:0:0:-",
    ] {
        assert_eq!(WordLines::parse(broken), None, "{broken}");
    }
}

/// A rectangle as the ink of a shape of 200 by 100 points.
fn ink(from: (f64, f64), to: (f64, f64)) -> Frame {
    let mut frame = Frame::hard(Size::new(Abs::pt(200.0), Abs::pt(100.0)));
    let size = Size::new(Abs::pt(to.0 - from.0), Abs::pt(to.1 - from.1));
    let shape = typst::visualize::Geometry::Rect(size).filled(Color::BLACK);
    let at = Point::new(Abs::pt(from.0), Abs::pt(from.1));
    frame.push(at, FrameItem::Shape(shape, Span::detached()));
    frame
}

/// Word aligns the ink that sticks out of a turned shape along with it.
#[test]
fn an_aligned_shape_moves_for_ink_outside_its_box() {
    let moved = |rotation_deg: f64, ink: &Frame, align| {
        let lines = WordLines {
            rotation_deg,
            aligns: [Some(align), Some(align)],
            ..word_lines(WordFit::Ink)
        };
        let by = lines.moved_for_ink(ink, (200.0, 100.0));
        (by.tx.to_pt(), by.ty.to_pt())
    };
    let near = |got: (f64, f64), want: (f64, f64)| {
        let is_near = (got.0 - want.0).abs() < 1e-6 && (got.1 - want.1).abs() < 1e-6;
        assert!(is_near, "{got:?} is not {want:?}");
    };
    let whole = ink((0.0, 0.0), (200.0, 100.0));
    near(moved(0.0, &whole, FrameAlign::Center), (0.0, 0.0));
    near(moved(90.0, &whole, FrameAlign::Start), (0.0, 0.0));
    // Even all round, a centred one stays, and another stops at its edge.
    let half: f64 = 300.0 * std::f64::consts::FRAC_1_SQRT_2 / 2.0;
    near(moved(45.0, &whole, FrameAlign::Center), (0.0, 0.0));
    let (x, y) = moved(45.0, &whole, FrameAlign::Start);
    let on_page = ((x - y) / 2.0_f64.sqrt(), (x + y) / 2.0_f64.sqrt());
    near(on_page, (half - 50.0, half - 100.0));
    // Ink ten points past the bottom moves a centred shape up by five.
    let low = ink((0.0, 0.0), (200.0, 110.0));
    near(moved(0.0, &low, FrameAlign::Center), (0.0, -5.0));
    near(moved(0.0, &low, FrameAlign::End), (0.0, -10.0));
    near(moved(0.0, &low, FrameAlign::Start), (0.0, 0.0));
}

/// Word stretches one em less the descent above the first baseline, to the
/// descent below the last.
#[test]
fn old_word_art_is_fitted_by_its_lines() {
    let line = |baseline: f64, left: f64, right: f64| Line {
        baseline,
        left,
        right,
        size: 10.0,
        ascent: 9.0,
        descent: 2.0,
        rise: 0.0,
        pieces: Vec::new(),
        letters: Vec::new(),
        marks: Vec::new(),
    };
    let mut lines = vec![line(8.0, 5.0, 50.0), line(20.0, 0.0, 40.0)];
    let fitted = set_as_word(&mut lines, &word_lines(WordFit::Lines));
    assert_eq!(fitted, Some([0.0, -8.0, 50.0, 24.0]));
    // The blank line between them keeps its room.
    let baselines: Vec<f64> = lines.iter().map(|line| line.baseline).collect();
    assert_eq!(baselines, [0.0, 22.0]);
    assert_eq!(set_as_word(&mut lines, &word_lines(WordFit::Ink)), None);
}
