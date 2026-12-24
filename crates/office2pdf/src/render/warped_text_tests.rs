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
    );
    let warp: Warp = parse_marker(&marker).unwrap();
    assert_eq!(warp.alignments, vec![0.5, 1.0]);
    assert!(matches!(warp.outline, WarpOutline::Bands(_)));
    assert!(parse_marker("o2p-warp|textWave1|x|y||").is_none());
}

/// PowerPoint keeps the text itself, unseen, for readers to select.
#[test]
fn warped_text_is_drawn_as_outlines_over_clear_text() {
    let marker: String = warp_marker("textArchUp", (200.0, 100.0), &[0.5], &[]);
    let source: String = format!(
        "#box(width: 200pt, height: 100pt, clip: true)[#place(top + left, metadata(\"{marker}\"))\
         #place(top + left)[Bent]]\n\nPlain"
    );
    let runs = crate::render::pdf::compiled_text_runs(&source, 0).unwrap();
    let alphas: Vec<(&str, u8)> = runs
        .iter()
        .map(|run| (run.text.as_str(), run.fill_rgba.unwrap()[3]))
        .collect();
    assert_eq!(alphas, vec![("Bent", 0), ("Plain", 255)]);
}
