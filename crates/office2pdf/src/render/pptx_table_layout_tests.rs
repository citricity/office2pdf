use super::*;
use crate::ir::{PowerPointParagraph, PowerPointTextBody};

const FACE: &str = "Libertinus Serif";

fn text(lines: usize, size: f64) -> TextBoxData {
    TextBoxData {
        content: (0..lines)
            .map(|_| {
                Block::Paragraph(Paragraph {
                    style: ParagraphStyle::default(),
                    runs: vec![Run {
                        text: "x".to_string(),
                        style: TextStyle {
                            font_family: Some(FACE.to_string()),
                            font_size: Some(size),
                            ..TextStyle::default()
                        },
                        href: None,
                        footnote: None,
                        inline_box: None,
                    }],
                })
            })
            .collect(),
        padding: Insets {
            top: 3.0,
            right: 5.0,
            bottom: 4.0,
            left: 5.0,
        },
        vertical_align: TextBoxVerticalAlign::Bottom,
        fill: None,
        opacity: None,
        stroke: None,
        shape_kind: None,
        no_wrap: false,
        auto_fit: false,
        text_rotation_deg: None,
        shape_rotation_deg: None,
        powerpoint: Some(Box::new(PowerPointTextBody {
            paragraphs: vec![
                PowerPointParagraph {
                    mark_font_size_pt: size,
                    ..PowerPointParagraph::default()
                };
                lines
            ],
            columns: 1,
            ..PowerPointTextBody::default()
        })),
    }
}

fn cell(row: usize, column: usize, row_span: usize, text: TextBoxData) -> PowerPointTableCell {
    PowerPointTableCell {
        row,
        column,
        row_span,
        column_span: 1,
        text,
        fill: PowerPointTableFill::default(),
        diagonals: [None, None],
    }
}

/// The baselines of the table's texts from its top, in cell order.
fn baselines(cells: Vec<PowerPointTableCell>, rows: usize) -> Vec<f64> {
    let pdf = printed(PowerPointTable {
        column_widths: vec![60.0, 60.0],
        row_heights: vec![10.0; rows],
        cells,
        ..PowerPointTable::default()
    });
    super::super::pptx_text_layout::tests::glyph_positions(&pdf)
        .into_iter()
        .map(|(_, y)| y)
        .collect()
}

/// The PDF of a page with the table at its top left corner.
fn printed(table: PowerPointTable) -> Vec<u8> {
    crate::render_document(&slide(table)).expect("the slide should render")
}

fn slide(table: PowerPointTable) -> Document {
    let page = Page::Fixed(FixedPage {
        size: PageSize {
            width: 400.0,
            height: 400.0,
        },
        elements: vec![FixedElement {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
            kind: FixedElementKind::Table(Table {
                powerpoint: Some(Box::new(table)),
                ..Table::default()
            }),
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

#[track_caller]
fn assert_near(actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len(), "{actual:?}");
    for (actual, expected) in actual.iter().zip(expected) {
        assert!(
            (actual - expected).abs() < 0.1,
            "{actual} is not {expected}"
        );
    }
}

fn descent(size: f64) -> f64 {
    crate::render::pdf::powerpoint_line_box_em(FACE)
        .expect("the embedded face measures")
        .1
        * size
}

#[test]
fn a_row_grows_to_its_highest_text_and_margins() {
    // 2 lines of 20pt are 48pt high, with the margins 55pt.
    let actual = baselines(
        vec![
            cell(0, 0, 1, text(2, 20.0)),
            cell(0, 1, 1, text(1, 10.0)),
            cell(1, 0, 1, text(1, 10.0)),
        ],
        2,
    );
    let first = 51.0 - descent(20.0);
    assert_near(
        &actual,
        &[
            first - 24.0,
            first,
            51.0 - descent(10.0),
            55.0 + 15.0 - descent(10.0),
        ],
    );
}

#[test]
fn a_spanning_cell_grows_the_last_row_it_covers() {
    // The first row is 19pt high; the 55pt the span needs make the second 36.
    let actual = baselines(
        vec![
            cell(0, 0, 2, text(2, 20.0)),
            cell(0, 1, 1, text(1, 10.0)),
            cell(1, 1, 1, text(1, 10.0)),
        ],
        2,
    );
    assert_near(&actual[2..], &[15.0 - descent(10.0), 51.0 - descent(10.0)]);
}

#[test]
fn turned_text_does_not_grow_its_row() {
    let mut turned = text(1, 20.0);
    turned.text_rotation_deg = Some(90.0);
    let actual = baselines(vec![cell(0, 0, 1, turned), cell(1, 0, 1, text(1, 10.0))], 2);
    assert_near(&actual[1..], &[10.0 + 15.0 - descent(10.0)]);
}

/// A cell's picture is stretched over the height its row grew to, and a
/// pattern is painted like a shape's.
#[test]
fn a_picture_and_a_pattern_fill_their_cells() {
    let mut data = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 2)
        .write_to(&mut data, image::ImageFormat::Png)
        .unwrap();
    let mut picture = ImageData::plain(data.into_inner().into(), ImageFormat::Png);
    picture.fill_rect = Some(crate::ir::ImageFillRect {
        left: 0.25,
        ..Default::default()
    });
    let mut pictured = cell(0, 0, 1, text(4, 12.0));
    pictured.fill.picture = Some(Box::new(picture));
    let mut patterned = cell(0, 1, 1, text(1, 12.0));
    patterned.fill.pattern = Some(PatternFill {
        preset: crate::ir::PatternPreset::Percent50,
        foreground: Color::new(255, 0, 0),
        background: Color::new(0, 255, 0),
        page_origin: None,
    });
    let table = PowerPointTable {
        column_widths: vec![60.0, 60.0],
        row_heights: vec![10.0],
        cells: vec![pictured.clone(), patterned.clone()],
        ..PowerPointTable::default()
    };
    let mut ctx = GenCtx::new();
    let mut out = String::new();
    assert!(write_table(&mut out, &table, &mut ctx));
    assert!(out.contains("x: 25%, y: 0%, w: 75%, h: 100%"), "{out}");
    assert!(out.contains("fill: tiling("), "{out}");
    // Both kinds compile.
    assert_eq!(baselines(vec![pictured, patterned], 1).len(), 5);
}

/// A shadow of plain shapes is drawn as such, one that is blurred or shows
/// what is under it as a bitmap.
#[test]
fn fills_and_lines_cast_the_tables_shadow() {
    let shadowed = |blur_radius: f64, opacity: f64| {
        let mut filled = cell(0, 0, 1, text(0, 10.0));
        filled.fill.color = Some(Color::new(255, 255, 0));
        printed(PowerPointTable {
            column_widths: vec![60.0],
            row_heights: vec![30.0],
            shadow: Some(PowerPointTableShadow {
                picture_color: Color::new(255, 0, 0),
                shadow: crate::ir::Shadow {
                    blur_radius,
                    distance: 10.0,
                    direction: 90.0,
                    color: Color::new(255, 0, 0),
                    opacity,
                },
                scale: (2.0, 1.0),
                anchor: (0.0, 0.0),
            }),
            cells: vec![filled],
            lines: vec![PowerPointTableLine {
                vertical: false,
                index: 1,
                from: 0,
                to: 1,
                extends_before_pt: 0.0,
                extends_after_pt: 0.0,
                side: BorderSide {
                    width: 2.0,
                    color: Color::black(),
                    style: BorderLineStyle::Dashed,
                    join: LineJoin::Round,
                    cap: LineCap::Flat,
                },
                alpha: None,
            }],
            ..PowerPointTable::default()
        })
    };
    let has_bitmap = |pdf: &[u8]| {
        let pdf = String::from_utf8_lossy(pdf).replace(' ', "");
        pdf.contains("/Subtype/Image")
    };
    assert!(!has_bitmap(&shadowed(0.0, 1.0)));
    assert!(has_bitmap(&shadowed(6.0, 1.0)));
    // Transparent shapes need no bitmap of ours, only one opacity for all.
    assert!(!has_bitmap(&shadowed(0.0, 0.5)));

    let shadow = shadow_source(&PowerPointTableShadow {
        picture_color: Color::new(1, 0, 255),
        shadow: crate::ir::Shadow {
            blur_radius: 0.0,
            distance: 10.0,
            direction: 0.0,
            color: Color::new(255, 0, 1),
            opacity: 0.5,
        },
        scale: (1.0, 1.0),
        anchor: (0.0, 0.0),
    });
    assert!(shadow.contains(r##"soft: "#0100ff""##), "{shadow}");
}

#[test]
fn a_cell_shows_its_diagonals_and_a_line_its_round_dots() {
    let side = BorderSide {
        width: 2.0,
        color: Color::new(255, 0, 0),
        style: BorderLineStyle::Dotted,
        join: Default::default(),
        cap: LineCap::Round,
    };
    // The cap's two halves lie within the dot, so the dash itself has no length.
    let stroke = stroke_source(&side, None);
    assert!(
        stroke.contains("dash: (0pt,8pt,), cap: \"round\""),
        "{stroke}"
    );

    // PowerPoint's solid lines reach half their width past a corner as well.
    let solid = BorderSide {
        style: BorderLineStyle::Solid,
        ..side.clone()
    };
    assert!(stroke_source(&solid, None).contains("dash: none, cap: \"round\""));

    let mut crossed = cell(0, 0, 1, text(1, 12.0));
    crossed.diagonals = [Some((side.clone(), None)), Some((side, Some(0.5)))];
    let table = PowerPointTable {
        column_widths: vec![60.0],
        row_heights: vec![40.0],
        cells: vec![crossed],
        ..PowerPointTable::default()
    };
    let mut source = String::new();
    assert!(write_table(&mut source, &table, &mut GenCtx::new()));
    assert!(source.contains("diagonals: ((false, (paint"), "{source}");
    assert!(source.contains("(true, (paint"), "{source}");
    printed(table);
}

/// A round or square dot is a dash of no length: without its cap a shadow of
/// it would be nothing.
#[test]
fn the_shadow_of_dots_keeps_their_caps() {
    use typst::layout::{Frame, FrameItem};
    use typst::visualize::{Geometry, ImageKind, LineCap as TypstCap};

    fn round_lines(frame: &Frame) -> usize {
        frame
            .items()
            .map(|(_, item)| match item {
                FrameItem::Group(group) => round_lines(&group.frame),
                FrameItem::Shape(shape, _) => usize::from(
                    matches!(shape.geometry, Geometry::Line(_))
                        && (shape.stroke.as_ref())
                            .is_some_and(|stroke| stroke.cap == TypstCap::Round),
                ),
                FrameItem::Image(image, ..) => match image.kind() {
                    ImageKind::Svg(svg) => usize::from(
                        String::from_utf8_lossy(svg.data()).contains("stroke-linecap='round'"),
                    ),
                    _ => 0,
                },
                _ => 0,
            })
            .sum()
    }
    for blur_radius in [0.0, 6.0] {
        let table = PowerPointTable {
            column_widths: vec![60.0],
            row_heights: vec![30.0],
            shadow: Some(PowerPointTableShadow {
                picture_color: Color::new(255, 0, 0),
                shadow: crate::ir::Shadow {
                    blur_radius,
                    distance: 10.0,
                    direction: 90.0,
                    color: Color::new(255, 0, 0),
                    opacity: 1.0,
                },
                scale: (1.0, 1.0),
                anchor: (0.0, 0.0),
            }),
            cells: vec![cell(0, 0, 1, text(0, 10.0))],
            lines: vec![PowerPointTableLine {
                vertical: false,
                index: 1,
                from: 0,
                to: 1,
                extends_before_pt: 0.0,
                extends_after_pt: 0.0,
                side: BorderSide {
                    width: 4.0,
                    color: Color::black(),
                    style: BorderLineStyle::Dotted,
                    join: Default::default(),
                    cap: LineCap::Round,
                },
                alpha: None,
            }],
            ..PowerPointTable::default()
        };
        let source = crate::render::typst_gen::generate_typst(&slide(table))
            .expect("Typst source")
            .source;
        let world = crate::render::pdf::MinimalWorld::new(&source, &[], &[]);
        let document = typst::compile::<typst_layout::PagedDocument>(&world)
            .output
            .expect("compiles");
        // The line and its shadow.
        assert_eq!(round_lines(&document.pages()[0].frame), 2, "{blur_radius}");
    }
}
