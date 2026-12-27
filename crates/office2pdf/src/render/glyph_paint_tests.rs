use typst::layout::{Frame, FrameItem, Point};
use typst::visualize::Paint;

use super::fit_text_gradients;

/// Each gradient text item with the size of the container its gradient spans,
/// and where it stands on the page.
fn spans(frame: &Frame, at: Point, found: &mut Vec<(f64, f64, Point)>) {
    for (position, item) in frame.items() {
        match item {
            FrameItem::Group(group) => spans(&group.frame, at + *position, found),
            FrameItem::Text(text) if matches!(text.fill, Paint::Gradient(_)) => found.push((
                frame.width().to_pt(),
                frame.height().to_pt(),
                at + *position,
            )),
            _ => {}
        }
    }
}

#[test]
fn a_text_gradient_runs_over_each_line_of_its_run() {
    let source = r##"#set page(width: 300pt, height: 200pt, margin: 0pt)
#let ramp = gradient.linear((red, 0%), (blue, 100%), relative: "parent")
#block(width: 100pt)[#text(size: 20pt, fill: ramp)[HHHHHH HHH]]"##;
    let world = crate::render::pdf::MinimalWorld::new(source, &[], &[]);
    let document = typst::compile::<typst_layout::PagedDocument>(&world)
        .output
        .expect("compiles");
    let mut before = Vec::new();
    spans(&document.pages()[0].frame, Point::zero(), &mut before);
    let mut pages = document.pages().to_vec();
    fit_text_gradients(&mut pages);
    let mut after = Vec::new();
    spans(&pages[0].frame, Point::zero(), &mut after);
    assert_eq!(after.len(), 2, "one share to a line");
    // The ramp of the longer line is longer, and neither is the block's.
    assert!(after[0].0 > after[1].0 * 1.5);
    assert!(
        after
            .iter()
            .all(|share| share.0 < 100.0 && (share.1 - 24.0).abs() < 0.1)
    );
    // Each spans the 1.2em line.
    for (before, after) in before.iter().zip(&after) {
        assert!((before.2.x - after.2.x).to_pt().abs() < 1e-6);
        assert!((before.2.y - after.2.y).to_pt().abs() < 1e-6);
    }
}
