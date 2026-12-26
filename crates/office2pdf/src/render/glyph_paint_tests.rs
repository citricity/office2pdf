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

/// WordArt may leave the letters plain and paint only their edges with one.
#[test]
fn a_gradient_outline_runs_over_the_line_too() {
    let color = |r: u8, b: u8| crate::ir::Color::new(r, 0, b);
    let stop = |position: f64, color: crate::ir::Color| crate::ir::GradientStop {
        position,
        color,
        alpha: None,
    };
    let style = crate::ir::TextStyle {
        glyph_outline: Some(crate::ir::GlyphOutline {
            width: 2.0,
            color: color(255, 0),
            alpha: None,
            gradient: Some(Box::new(crate::ir::GradientFill {
                stops: vec![stop(0.0, color(255, 0)), stop(1.0, color(0, 255))],
                ..Default::default()
            })),
        }),
        ..Default::default()
    };
    let stroke = super::glyph_outline_param(&style).expect("an outline");
    let source = format!(
        "#set page(width: 300pt, height: 200pt, margin: 0pt)\n#text(size: 20pt, {stroke})[HHH]"
    );
    let world = crate::render::pdf::MinimalWorld::new(&source, &[], &[]);
    let document = typst::compile::<typst_layout::PagedDocument>(&world)
        .output
        .expect("compiles");
    let mut pages = document.pages().to_vec();
    fit_text_gradients(&mut pages);
    fn share(frame: &Frame) -> Option<f64> {
        frame.items().find_map(|(_, item)| match item {
            FrameItem::Group(group) => share(&group.frame),
            FrameItem::Text(_) => Some(frame.width().to_pt()),
            _ => None,
        })
    }
    let width = share(&pages[0].frame).expect("the letters");
    assert!(width > 20.0 && width < 80.0, "{width}");
}

/// A gradient of one stop is no gradient, and the outline's colour stands.
#[test]
fn an_outline_with_a_single_stop_is_plain() {
    let red = crate::ir::Color::new(255, 0, 0);
    let style = crate::ir::TextStyle {
        glyph_outline: Some(crate::ir::GlyphOutline {
            width: 2.0,
            color: red,
            alpha: None,
            gradient: Some(Box::new(crate::ir::GradientFill {
                stops: vec![crate::ir::GradientStop {
                    position: 0.0,
                    color: red,
                    alpha: None,
                }],
                ..Default::default()
            })),
        }),
        ..Default::default()
    };
    let stroke = super::glyph_outline_param(&style).expect("an outline");
    assert_eq!(
        stroke,
        "stroke: (paint: rgb(255, 0, 0), thickness: 2pt, join: \"round\")"
    );
}
