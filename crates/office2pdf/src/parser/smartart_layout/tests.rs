use std::collections::HashMap;

use super::*;

const NAMESPACES: &str = "xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" \
     xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"";
/// A 100 x 50 mm frame.
const FRAME: (i64, i64) = (3_600_000, 1_800_000);

/// A data model from (id, parent, text) rows, plus presentation points.
fn data(points: &[(&str, &str, &str)], extra: &str, background: &str) -> String {
    let mut list = String::from("<dgm:pt modelId=\"doc\" type=\"doc\"/>");
    let mut links = String::new();
    for (order, (id, parent, text)) in points.iter().enumerate() {
        list.push_str(&format!(
            "<dgm:pt modelId=\"{id}\"><dgm:t><a:bodyPr/><a:p><a:r><a:t>{text}</a:t></a:r></a:p>\
             </dgm:t></dgm:pt><dgm:pt modelId=\"p{id}\" type=\"parTrans\"/>\
             <dgm:pt modelId=\"s{id}\" type=\"sibTrans\"/>"
        ));
        links.push_str(&format!(
            "<dgm:cxn modelId=\"c{id}\" srcId=\"{parent}\" destId=\"{id}\" srcOrd=\"{order}\" \
             parTransId=\"p{id}\" sibTransId=\"s{id}\"/>"
        ));
    }
    format!(
        "<dgm:dataModel {NAMESPACES}><dgm:ptLst>{list}{extra}</dgm:ptLst>\
         <dgm:cxnLst>{links}</dgm:cxnLst>{background}</dgm:dataModel>"
    )
}

fn definition(body: &str) -> String {
    format!(
        "<dgm:layoutDef {NAMESPACES}><dgm:layoutNode name=\"root\">{body}</dgm:layoutNode>\
         </dgm:layoutDef>"
    )
}

/// A node box for each point, in a container laid out by `algorithm`.
fn boxes(algorithm: &str, constraints: &str, between: &str) -> String {
    definition(&format!(
        "{algorithm}<dgm:shape/><dgm:constrLst>{constraints}</dgm:constrLst>\
         <dgm:forEach axis=\"ch\" ptType=\"node\"><dgm:layoutNode name=\"node\" \
         styleLbl=\"node1\"><dgm:alg type=\"tx\"/><dgm:shape type=\"rect\"/>\
         <dgm:presOf axis=\"desOrSelf\" ptType=\"node\"/><dgm:ruleLst>\
         <dgm:rule type=\"primFontSz\" val=\"5\" fact=\"NaN\" max=\"NaN\"/></dgm:ruleLst>\
         </dgm:layoutNode>{between}</dgm:forEach>"
    ))
}

const SPACE: &str = "<dgm:forEach axis=\"followSib\" ptType=\"sibTrans\" cnt=\"1\">\
     <dgm:layoutNode name=\"space\"><dgm:alg type=\"sp\"/><dgm:shape/></dgm:layoutNode>\
     </dgm:forEach>";

fn draw(data: &str, layout: &str, colors: Option<&str>) -> Option<String> {
    generate_drawing(
        &DiagramParts {
            data,
            layout,
            colors,
            quick_style: None,
        },
        &DiagramTheme {
            minor_font: "Calibri",
            major_font: "Calibri",
            colors: HashMap::from([
                ("accent1".to_string(), [0, 0, 255]),
                ("accent2".to_string(), [255, 0, 0]),
            ]),
        },
        FRAME,
    )
}

#[derive(Debug)]
struct Shape {
    /// Left, top, width and height in mm.
    at: [f64; 4],
    text: String,
    font: Option<f64>,
    fill: String,
}

fn shapes(drawing: &str) -> Vec<Shape> {
    let root = dom::parse(drawing).expect("a well-formed drawing");
    let tree = root.child("spTree").expect("a shape tree");
    tree.children_named("sp")
        .map(|shape| {
            let transform = shape.child("spPr").unwrap().child("xfrm").unwrap();
            let read = |name: &str, attribute: &str| {
                let value = transform.child(name).unwrap().attr(attribute).unwrap();
                value.parse::<f64>().unwrap() / EMU_PER_MM
            };
            let body = shape.child("txBody").map_or("", |body| body.raw(drawing));
            let text = body
                .split("<a:t>")
                .skip(1)
                .filter_map(|part| part.split("</a:t>").next())
                .collect();
            let font = body.split("sz=\"").nth(1).and_then(|part| {
                part.split('"')
                    .next()?
                    .parse::<f64>()
                    .ok()
                    .map(|size| size / 100.0)
            });
            let fill = shape
                .child("style")
                .and_then(|style| style.child("fillRef"))
                .map_or("", |fill| fill.raw(drawing));
            Shape {
                at: [
                    read("off", "x"),
                    read("off", "y"),
                    read("ext", "cx"),
                    read("ext", "cy"),
                ],
                text,
                font,
                fill: fill.to_string(),
            }
        })
        .collect()
}

#[track_caller]
fn assert_at(shape: &Shape, expected: [f64; 4]) {
    for (actual, expected) in shape.at.iter().zip(expected) {
        assert!(
            (actual - expected).abs() < 0.05,
            "{shape:?}, not {expected}"
        );
    }
}

const THREE: [(&str, &str, &str); 3] = [("a", "doc", "A"), ("b", "doc", "B"), ("c", "doc", "C")];
/// The same without a word, for layouts that show none.
const BLANK: [(&str, &str, &str); 3] = [("a", "doc", ""), ("b", "doc", ""), ("c", "doc", "")];
const SIZES: &str = "<dgm:constr type=\"w\" for=\"ch\" forName=\"node\" refType=\"w\"/>\
     <dgm:constr type=\"h\" for=\"ch\" forName=\"node\" refType=\"w\" refFor=\"ch\" \
     refForName=\"node\" fact=\"0.5\"/>\
     <dgm:constr type=\"w\" for=\"ch\" forName=\"space\" refType=\"w\" refFor=\"ch\" \
     refForName=\"node\" fact=\"0.25\"/>";
const TIED: &str =
    "<dgm:constr type=\"primFontSz\" for=\"ch\" forName=\"node\" op=\"equ\" val=\"65\"/>";

#[test]
fn a_row_scales_down_to_its_frame_and_is_centred() {
    let layout = boxes("<dgm:alg type=\"lin\"/>", SIZES, SPACE);
    let drawn = shapes(&draw(&data(&THREE, "", ""), &layout, None).unwrap());

    // Three widths and two quarter-width gaps fill the 100 mm.
    let width = 100.0 / 3.5;
    let top = (50.0 - width / 2.0) / 2.0;
    assert_eq!(drawn.len(), 3);
    for (index, shape) in drawn.iter().enumerate() {
        assert_at(
            shape,
            [index as f64 * width * 1.25, top, width, width / 2.0],
        );
    }
    assert_eq!(drawn[2].text, "C");
}

#[test]
fn a_column_runs_from_the_top() {
    let layout = boxes(
        "<dgm:alg type=\"lin\"><dgm:param type=\"linDir\" val=\"fromT\"/></dgm:alg>",
        "<dgm:constr type=\"w\" for=\"ch\" forName=\"node\" refType=\"w\"/>\
         <dgm:constr type=\"h\" for=\"ch\" forName=\"node\" refType=\"h\"/>",
        "",
    );
    let drawn = shapes(&draw(&data(&THREE, "", ""), &layout, None).unwrap());
    for (index, shape) in drawn.iter().enumerate() {
        let height = 50.0 / 3.0;
        assert_at(shape, [0.0, index as f64 * height, 100.0, height]);
    }
}

#[test]
fn a_grid_wraps_where_its_boxes_come_out_largest() {
    let layout = boxes(
        "<dgm:alg type=\"snake\"/>",
        &format!(
            "{SIZES}<dgm:constr type=\"sp\" refType=\"w\" refFor=\"ch\" refForName=\"node\" \
             fact=\"0.25\"/>"
        ),
        SPACE,
    );
    let drawn = shapes(&draw(&data(&THREE, "", ""), &layout, None).unwrap());
    // Two rows: 2.25 widths across, 1.25 widths down. The height binds.
    let width = 50.0 / 1.25;
    let left = (100.0 - 2.25 * width) / 2.0;
    assert_at(&drawn[0], [left, 0.0, width, width / 2.0]);
    assert_at(&drawn[1], [left + 1.25 * width, 0.0, width, width / 2.0]);
    assert_at(&drawn[2], [left, 0.75 * width, width, width / 2.0]);
}

#[test]
fn a_cycle_puts_its_shapes_round_a_ring() {
    let layout = boxes(
        "<dgm:alg type=\"cycle\"/>",
        "<dgm:constr type=\"w\" for=\"ch\" forName=\"node\" val=\"10\"/>\
         <dgm:constr type=\"h\" for=\"ch\" forName=\"node\" val=\"10\"/>\
         <dgm:constr type=\"diam\" val=\"30\"/>",
        "",
    );
    let points: Vec<_> = ["a", "b", "c", "d"].map(|id| (id, "doc", "X")).into();
    let drawn = shapes(&draw(&data(&points, "", ""), &layout, None).unwrap());
    let centre = |shape: &Shape| {
        [
            shape.at[0] + shape.at[2] / 2.0,
            shape.at[1] + shape.at[3] / 2.0,
        ]
    };
    let [top, right, bottom, left] = [0, 1, 2, 3].map(|index| centre(&drawn[index]));
    assert!((top[0] - bottom[0]).abs() < 0.05 && top[1] < bottom[1]);
    assert!((left[1] - right[1]).abs() < 0.05 && left[0] < right[0]);
    assert!(((bottom[1] - top[1]) - (right[0] - left[0])).abs() < 0.05);
}

#[test]
fn shapes_that_turn_with_the_ring_are_spaced_as_if_upright() {
    let layout = boxes(
        "<dgm:alg type=\"cycle\"><dgm:param type=\"rotPath\" val=\"alongPath\"/></dgm:alg>",
        "<dgm:constr type=\"w\" for=\"ch\" forName=\"node\" refType=\"w\"/>\
         <dgm:constr type=\"h\" for=\"ch\" forName=\"node\" refType=\"w\" refFor=\"ch\" \
         refForName=\"node\"/><dgm:constr type=\"sibSp\" refType=\"w\" refFor=\"ch\" \
         refForName=\"node\" fact=\"-0.35\"/>",
        "",
    );
    // PowerPoint 365, as a share of the frame's height.
    for (count, share, radius) in [(3, 0.4995, 0.3334), (4, 0.3984, 0.3006)] {
        let points: Vec<_> = ["a", "b", "c", "d"][..count]
            .iter()
            .map(|id| (*id, "doc", "X"))
            .collect();
        let drawn = shapes(&draw(&data(&points, "", ""), &layout, None).unwrap());
        let [_, top, side, _] = drawn[0].at;
        assert!((side / 50.0 - share).abs() < 0.003, "{count}: {drawn:?}");
        let middle = top + side / 2.0;
        let lowest = drawn
            .iter()
            .map(|shape| shape.at[1] + shape.at[3] / 2.0)
            .fold(0.0, f64::max);
        let depth = if count == 3 { 1.5 } else { 2.0 };
        assert!(((lowest - middle) / depth / 50.0 - radius).abs() < 0.003);
    }
}

#[test]
fn parts_of_a_composite_take_their_stated_places() {
    let layout = definition(
        "<dgm:alg type=\"composite\"/><dgm:shape/><dgm:constrLst>\
         <dgm:constr type=\"l\" for=\"ch\" forName=\"part\" refType=\"w\" fact=\"0.25\"/>\
         <dgm:constr type=\"t\" for=\"ch\" forName=\"part\" refType=\"h\" fact=\"0.1\"/>\
         <dgm:constr type=\"w\" for=\"ch\" forName=\"part\" refType=\"w\" fact=\"0.5\"/>\
         <dgm:constr type=\"h\" for=\"ch\" forName=\"part\" refType=\"h\" fact=\"0.8\"/>\
         </dgm:constrLst><dgm:layoutNode name=\"part\"><dgm:alg type=\"sp\"/>\
         <dgm:shape type=\"ellipse\"/></dgm:layoutNode>",
    );
    let drawing = draw(&data(&BLANK, "", ""), &layout, None).unwrap();
    assert!(drawing.contains("prst=\"ellipse\""));
    assert_at(&shapes(&drawing)[0], [25.0, 5.0, 50.0, 40.0]);
}

#[test]
fn a_choice_follows_the_number_of_points() {
    let shape = |name: &str| {
        format!(
            "<dgm:layoutNode name=\"x\"><dgm:alg type=\"sp\"/><dgm:shape type=\"{name}\"/>\
             </dgm:layoutNode>"
        )
    };
    let layout = definition(&format!(
        "<dgm:alg type=\"composite\"/><dgm:shape/><dgm:choose name=\"c\">\
         <dgm:if name=\"i\" axis=\"ch\" ptType=\"node\" func=\"cnt\" op=\"gte\" val=\"3\">{}</dgm:if>\
         <dgm:else name=\"e\">{}</dgm:else></dgm:choose>",
        shape("star5"),
        shape("heart")
    ));
    let three = draw(&data(&BLANK, "", ""), &layout, None).unwrap();
    let two = draw(&data(&BLANK[..2], "", ""), &layout, None).unwrap();
    assert!(three.contains("star5") && !three.contains("heart"));
    assert!(two.contains("heart") && !two.contains("star5"));
}

#[test]
fn shapes_with_equal_fonts_all_take_the_size_the_longest_text_needs() {
    let long = "Several words that need a good deal of room";
    let points = [("a", "doc", "A"), ("b", "doc", long)];
    let tied = boxes("<dgm:alg type=\"lin\"/>", &format!("{SIZES}{TIED}"), SPACE);
    let drawn = shapes(&draw(&data(&points, "", ""), &tied, None).unwrap());
    assert!(drawn[0].font.unwrap() < 65.0);
    assert_eq!(drawn[0].font, drawn[1].font);

    let free = boxes("<dgm:alg type=\"lin\"/>", SIZES, SPACE);
    let drawn = shapes(&draw(&data(&points, "", ""), &free, None).unwrap());
    assert!(drawn[0].font > drawn[1].font);
}

#[test]
fn colours_run_through_the_list_of_the_shapes_label() {
    let colors = format!(
        "<dgm:colorsDef {NAMESPACES}><dgm:styleLbl name=\"node1\">\
         <dgm:fillClrLst meth=\"repeat\"><a:schemeClr val=\"accent1\"/>\
         <a:schemeClr val=\"accent2\"/></dgm:fillClrLst></dgm:styleLbl></dgm:colorsDef>"
    );
    let layout = boxes("<dgm:alg type=\"lin\"/>", SIZES, SPACE);
    let drawn = shapes(&draw(&data(&THREE, "", ""), &layout, Some(&colors)).unwrap());
    let accents: Vec<bool> = drawn
        .iter()
        .map(|shape| shape.fill.contains("accent1"))
        .collect();
    assert_eq!(accents, [true, false, true]);
}

#[test]
fn text_laid_over_a_shape_does_not_take_the_next_colour() {
    let colors = format!(
        "<dgm:colorsDef {NAMESPACES}><dgm:styleLbl name=\"node1\">\
         <dgm:fillClrLst meth=\"repeat\"><a:schemeClr val=\"accent1\"/>\
         <a:schemeClr val=\"accent2\"/></dgm:fillClrLst></dgm:styleLbl></dgm:colorsDef>"
    );
    let layout = definition(
        "<dgm:alg type=\"lin\"/><dgm:shape/><dgm:forEach axis=\"ch\" ptType=\"node\">\
         <dgm:layoutNode name=\"pair\"><dgm:alg type=\"composite\"/><dgm:shape/>\
         <dgm:layoutNode name=\"box\" styleLbl=\"node1\"><dgm:alg type=\"sp\"/>\
         <dgm:shape type=\"rect\"/></dgm:layoutNode>\
         <dgm:layoutNode name=\"text\" styleLbl=\"node1\"><dgm:alg type=\"tx\"/>\
         <dgm:shape type=\"rect\" hideGeom=\"1\"/></dgm:layoutNode>\
         </dgm:layoutNode></dgm:forEach>",
    );
    let drawn = shapes(&draw(&data(&THREE, "", ""), &layout, Some(&colors)).unwrap());
    let accents: Vec<bool> = drawn
        .iter()
        .filter(|shape| shape.text.is_empty())
        .map(|shape| shape.fill.contains("accent1"))
        .collect();
    assert_eq!(accents, [true, false, true]);
    // Neither text shape says what it presents, so each shows its own point.
    let texts: String = drawn.iter().map(|shape| shape.text.as_str()).collect();
    assert_eq!(texts, "ABC");
}

#[test]
fn a_size_the_user_dragged_scales_the_shape() {
    let picked = "<dgm:pt modelId=\"pres\" type=\"pres\"><dgm:prSet presAssocID=\"a\" \
         presName=\"node\" custScaleY=\"50000\"/></dgm:pt>";
    let mut model = data(&THREE, picked, "");
    model = model.replace(
        "</dgm:cxnLst>",
        "<dgm:cxn modelId=\"o\" type=\"presOf\" srcId=\"a\" destId=\"pres\"/></dgm:cxnLst>",
    );
    let layout = boxes("<dgm:alg type=\"lin\"/>", SIZES, SPACE);
    let drawn = shapes(&draw(&model, &layout, None).unwrap());
    assert!(
        (drawn[0].at[3] * 2.0 - drawn[1].at[3]).abs() < 0.05,
        "{drawn:?}"
    );
    assert!((drawn[0].at[2] - drawn[1].at[2]).abs() < 0.05);
}

#[test]
fn the_diagrams_background_is_the_size_of_its_frame() {
    let fill = "<dgm:bg><a:solidFill><a:srgbClr val=\"123456\"/></a:solidFill></dgm:bg>\
         <dgm:whole/>";
    let layout = boxes("<dgm:alg type=\"lin\"/>", SIZES, SPACE);
    let drawing = draw(&data(&THREE, "", fill), &layout, None).unwrap();
    let drawn = shapes(&drawing);
    assert_eq!(drawn.len(), 4);
    assert_at(&drawn[0], [0.0, 0.0, 100.0, 50.0]);
    let plain = draw(&data(&THREE, "", "<dgm:bg/><dgm:whole/>"), &layout, None).unwrap();
    assert_eq!(shapes(&plain).len(), 3);
}

#[test]
fn a_cached_shape_takes_its_label_colour_unless_it_states_one() {
    let model = data(
        &THREE[..1],
        "<dgm:pt modelId=\"pres\" type=\"pres\"><dgm:prSet presAssocID=\"a\" \
         presName=\"node\" presStyleLbl=\"node1\"/></dgm:pt>",
        "",
    );
    let colors = format!(
        "<dgm:colorsDef {NAMESPACES}><dgm:styleLbl name=\"node1\">\
         <dgm:fillClrLst><a:schemeClr val=\"accent1\"/></dgm:fillClrLst>\
         <dgm:txFillClrLst><a:schemeClr val=\"dk1\"/></dgm:txFillClrLst>\
         </dgm:styleLbl></dgm:colorsDef>"
    );
    let cached = |fill: &str| {
        format!(
            "<dsp:drawing xmlns:dsp=\"d\" xmlns:a=\"a\"><dsp:spTree><dsp:sp modelId=\"pres\">\
             <dsp:spPr>{fill}</dsp:spPr><dsp:style><a:lnRef idx=\"0\"/><a:fillRef idx=\"1\">\
             <a:scrgbClr r=\"0\" g=\"0\" b=\"0\"/></a:fillRef><a:effectRef idx=\"0\"/>\
             <a:fontRef idx=\"minor\"><a:schemeClr val=\"lt1\"/></a:fontRef></dsp:style>\
             </dsp:sp></dsp:spTree></dsp:drawing>"
        )
    };
    let complete = |drawing: &str| {
        complete_drawing(
            drawing,
            &DiagramParts {
                data: &model,
                layout: "",
                colors: Some(&colors),
                quick_style: None,
            },
            &DiagramTheme {
                minor_font: "Calibri",
                major_font: "Calibri",
                colors: HashMap::new(),
            },
            FRAME,
        )
        .unwrap()
    };
    let unstated = complete(&cached(""));
    assert!(unstated.contains("<a:fillRef idx=\"1\"><a:schemeClr val=\"accent1\"/>"));
    assert!(unstated.contains("<a:fontRef idx=\"minor\"><a:schemeClr val=\"dk1\"/>"));
    let stated = complete(&cached("<a:solidFill/>"));
    assert!(stated.contains("<a:fillRef idx=\"1\"><a:scrgbClr"));
}

#[test]
fn hostile_parts_end_rather_than_hang() {
    // A loop in the connections, a count and a size beyond reason, and
    // definitions that nest and repeat themselves.
    let looped = data(&[("a", "b", "A"), ("b", "a", "B")], "", "");
    let layout = boxes(
        "<dgm:alg type=\"snake\"/>",
        "<dgm:constr type=\"w\" for=\"ch\" forName=\"node\" val=\"1e308\"/>\
         <dgm:constr type=\"h\" for=\"ch\" forName=\"node\" val=\"-1e308\"/>\
         <dgm:constr type=\"sp\" val=\"NaN\"/>",
        SPACE,
    );
    let _ = draw(&looped, &layout, None);
    let drawing = draw(&data(&THREE, "", ""), &layout, None);
    if let Some(drawing) = drawing {
        assert!(!drawing.contains("NaN") && !drawing.contains("inf"));
    }

    let recursive = definition(
        "<dgm:alg type=\"lin\"/><dgm:forEach name=\"again\" axis=\"self\" cnt=\"2147483647\" \
         step=\"-2147483648\"><dgm:layoutNode name=\"n\"><dgm:alg type=\"lin\"/>\
         <dgm:forEach ref=\"again\"/><dgm:forEach ref=\"again\"/></dgm:layoutNode></dgm:forEach>",
    );
    let _ = draw(&data(&THREE, "", ""), &recursive, None);
    assert!(draw("<dgm:dataModel>", &layout, None).is_none());
    assert!(draw(&"<a>".repeat(100_000), &layout, None).is_none());
}

#[test]
fn a_walk_over_all_siblings_for_each_of_them_is_cut_short() {
    let ids: Vec<String> = (0..6_000).map(|index| format!("n{index}")).collect();
    let points: Vec<(&str, &str, &str)> = ids.iter().map(|id| (id.as_str(), "doc", "")).collect();
    let layout = definition(
        "<dgm:alg type=\"lin\"/><dgm:forEach axis=\"ch\"><dgm:forEach axis=\"followSib\" \
         ptType=\"asst\"><dgm:layoutNode name=\"n\"/></dgm:forEach></dgm:forEach>",
    );
    assert!(draw(&data(&points, "", ""), &layout, None).is_none());
}

/// A curved connector is an arrow round the circle of its stated diameter,
/// with the adjustments PowerPoint saves for a segmented cycle.
#[test]
fn a_curved_connector_is_an_arrow_round_its_circle() {
    let drawn = |ends: &str| {
        let constraint = |kind: &str, name: &str, from: &str, share: f64| {
            format!(
                "<dgm:constr type=\"{kind}\" for=\"ch\" forName=\"{name}\" \
                 refType=\"{from}\" fact=\"{share}\"/>"
            )
        };
        let constraints = [
            constraint("l", "a", "w", 0.5),
            constraint("t", "a", "h", 0.08),
            constraint("l", "b", "w", 0.92),
            constraint("t", "b", "h", 0.5),
            constraint("h", "arrow", "w", 0.08),
            constraint("diam", "arrow", "w", 0.84),
        ]
        .concat();
        let place = |name: &str| {
            format!(
                "<dgm:layoutNode name=\"{name}\"><dgm:alg type=\"sp\"/><dgm:shape/>\
                 </dgm:layoutNode>"
            )
        };
        let layout = definition(&format!(
            "<dgm:alg type=\"composite\"><dgm:param type=\"ar\" val=\"1\"/></dgm:alg><dgm:shape/>\
             <dgm:constrLst>{constraints}</dgm:constrLst>{}{}\
             <dgm:layoutNode name=\"arrow\" styleLbl=\"sibTrans2D1\"><dgm:alg type=\"conn\">\
             <dgm:param type=\"connRout\" val=\"curve\"/>\
             <dgm:param type=\"srcNode\" val=\"a\"/><dgm:param type=\"dstNode\" val=\"b\"/>\
             <dgm:param type=\"begPts\" val=\"tL\"/><dgm:param type=\"endPts\" val=\"tL\"/>{ends}\
             </dgm:alg><dgm:shape type=\"conn\"/></dgm:layoutNode>",
            place("a"),
            place("b"),
        ));
        draw(&data(&[("1", "doc", "")], "", ""), &layout, None).expect("a drawing")
    };
    let adjustments = |drawing: &str| -> Vec<i64> {
        drawing
            .split("fmla=\"val ")
            .skip(1)
            .map(|rest| rest[..rest.find('"').unwrap()].parse().unwrap())
            .collect()
    };
    let forward = drawn("");
    assert!(forward.contains("prst=\"circularArrow\""), "{forward}");
    let [shaft, head, tip, start, wing] = adjustments(&forward)[..] else {
        panic!("{forward}")
    };
    assert_eq!((shaft, wing), (5085, 5932));
    // Half the breadth along the circle; the tip itself stands due east.
    assert!((head - 327_400).abs() < 100, "{head}");
    assert!((tip + head).rem_euclid(21_600_000) < 100, "{tip}");
    assert!((start - 16_200_000).abs() < 100, "{start}");

    let back =
        drawn("<dgm:param type=\"begSty\" val=\"arr\"/><dgm:param type=\"endSty\" val=\"noArr\"/>");
    // The same way round the circle, with the tip where it began.
    assert!(back.contains("prst=\"leftCircularArrow\""), "{back}");
    let mirrored = adjustments(&back);
    assert!(mirrored[3].rem_euclid(21_600_000) < 100, "{back}");
    assert!(
        (mirrored[2] - mirrored[1] - 16_200_000).abs() < 100,
        "{back}"
    );
}

/// The levels of a pyramid are cut from one triangle: a lone level is all of
/// it, as PowerPoint draws it, and the lower of two starts where the upper ends.
#[test]
fn a_pyramids_levels_have_the_sides_of_one_triangle() {
    let layout = definition(
        "<dgm:alg type=\"pyra\"><dgm:param type=\"linDir\" val=\"fromB\"/></dgm:alg><dgm:shape/>\
         <dgm:forEach axis=\"ch\" ptType=\"node\"><dgm:layoutNode name=\"slice\">\
         <dgm:alg type=\"composite\"/><dgm:shape/><dgm:layoutNode name=\"level\" \
         styleLbl=\"node1\"><dgm:alg type=\"sp\"/><dgm:shape type=\"trapezoid\"/>\
         </dgm:layoutNode></dgm:layoutNode></dgm:forEach>",
    );
    let slants = |points: &[(&str, &str, &str)]| -> Vec<i64> {
        draw(&data(points, "", ""), &layout, None)
            .expect("a drawing")
            .split("name=\"adj\" fmla=\"val ")
            .skip(1)
            .map(|rest| rest[..rest.find('"').unwrap()].parse().unwrap())
            .collect()
    };
    // 100 by 50 mm: half the width over the height, then the same of a half.
    assert_eq!(slants(&[("1", "doc", "")]), [100_000]);
    assert_eq!(
        slants(&[("1", "doc", ""), ("2", "doc", "")]),
        [100_000, 100_000]
    );
}

/// A gap that states its own size gives way with the boxes it is between.
#[test]
fn a_line_scales_its_fixed_gaps_as_well() {
    let layout = boxes(
        "<dgm:alg type=\"lin\"/>",
        "<dgm:constr type=\"w\" for=\"ch\" forName=\"node\" refType=\"w\"/>\
         <dgm:constr type=\"h\" for=\"ch\" forName=\"node\" refType=\"h\"/>\
         <dgm:constr type=\"w\" for=\"ch\" forName=\"space\" val=\"50\"/>",
        SPACE,
    );
    let drawn = shapes(&draw(&data(&THREE, "", ""), &layout, None).unwrap());
    // Three boxes of 100 mm and two gaps of 50 mm share the 100 mm.
    for (index, shape) in drawn.iter().enumerate() {
        assert_at(shape, [index as f64 * 37.5, 0.0, 25.0, 50.0]);
    }
}

/// A shape whose margins are a share of its height grows until its text fits
/// between them, and the font stays as large as the column has room for.
#[test]
fn a_shape_grows_for_its_text_and_its_margins() {
    let margins: String = ["tMarg", "bMarg"]
        .map(|kind| {
            format!(
                "<dgm:constr type=\"{kind}\" for=\"ch\" forName=\"node\" refType=\"h\" \
                 refFor=\"ch\" refForName=\"node\" fact=\"0.6\"/>"
            )
        })
        .concat();
    let layout = boxes(
        "<dgm:alg type=\"lin\"><dgm:param type=\"linDir\" val=\"fromT\"/></dgm:alg>",
        &format!(
            "<dgm:constr type=\"w\" for=\"ch\" forName=\"node\" refType=\"w\"/>\
             <dgm:constr type=\"primFontSz\" for=\"ch\" forName=\"node\" op=\"equ\" val=\"30\"/>\
             <dgm:constr type=\"h\" for=\"ch\" forName=\"node\" refType=\"primFontSz\" \
             refFor=\"ch\" refForName=\"node\" fact=\"0.1\"/>{margins}"
        ),
        "",
    )
    .replace(
        "<dgm:rule type=\"primFontSz\" val=\"5\" fact=\"NaN\" max=\"NaN\"/></dgm:ruleLst>\
         </dgm:layoutNode></dgm:forEach>",
        "<dgm:rule type=\"h\" val=\"INF\" fact=\"NaN\" max=\"NaN\"/></dgm:ruleLst>\
         </dgm:layoutNode></dgm:forEach><dgm:ruleLst><dgm:rule type=\"primFontSz\" for=\"ch\" \
         forName=\"node\" val=\"5\" fact=\"NaN\" max=\"NaN\"/></dgm:ruleLst>",
    );
    assert!(layout.contains("INF"));
    let drawn = shapes(&draw(&data(&THREE, "", ""), &layout, None).unwrap());
    let font: f64 = drawn[0].font.unwrap();
    assert!(font > 20.0, "{drawn:?}");
}

/// A constraint of one shape's `kind` from another's, `fact` of it.
fn tied(kind: &str, name: &str, of: &str, source: &str, fact: f64) -> String {
    let source = if source.is_empty() {
        String::new()
    } else {
        format!("refFor=\"ch\" refForName=\"{source}\"")
    };
    let target = if name.is_empty() {
        String::new()
    } else {
        format!("for=\"ch\" forName=\"{name}\"")
    };
    format!("<dgm:constr type=\"{kind}\" {target} refType=\"{of}\" {source} fact=\"{fact}\"/>")
}

/// [`boxes`] whose nodes follow `rules` and are drawn as `preset`.
fn ruled(algorithm: &str, constraints: &str, between: &str, preset: &str, rules: &str) -> String {
    boxes(algorithm, constraints, between)
        .replace(
            "<dgm:shape type=\"rect\"/>",
            &format!("<dgm:shape type=\"{preset}\"/>"),
        )
        .replace(
            "<dgm:rule type=\"primFontSz\" val=\"5\" fact=\"NaN\" max=\"NaN\"/>",
            rules,
        )
}

/// An upside-down pyramid starts with its widest level at the top, and what
/// goes with a level stands beside it, over the share kept for it.
#[test]
fn a_pyramid_that_points_down_keeps_the_order_of_its_levels() {
    let layout = definition(
        "<dgm:alg type=\"pyra\"><dgm:param type=\"linDir\" val=\"fromT\"/>\
         <dgm:param type=\"pyraLvlNode\" val=\"level\"/>\
         <dgm:param type=\"pyraAcctTxNode\" val=\"note\"/></dgm:alg><dgm:shape/><dgm:constrLst>\
         <dgm:constr type=\"pyraAcctRatio\" val=\"0.4\"/></dgm:constrLst>\
         <dgm:forEach axis=\"ch\" ptType=\"node\"><dgm:layoutNode name=\"slice\">\
         <dgm:alg type=\"composite\"/><dgm:shape/>\
         <dgm:layoutNode name=\"note\"><dgm:alg type=\"sp\"/><dgm:shape type=\"rect\"/>\
         </dgm:layoutNode><dgm:layoutNode name=\"level\" styleLbl=\"node1\">\
         <dgm:alg type=\"tx\"/><dgm:shape type=\"trapezoid\"/>\
         <dgm:presOf axis=\"self\"/></dgm:layoutNode></dgm:layoutNode></dgm:forEach>",
    );
    let points = [("1", "doc", "One"), ("2", "doc", "Two")];
    let drawing = draw(&data(&points, "", ""), &layout, None).unwrap();
    let drawn = shapes(&drawing);
    let [note, first, lower_note, second] = &drawn[..] else {
        panic!("{drawn:?}")
    };
    assert_eq!((first.text.as_str(), second.text.as_str()), ("One", "Two"));
    assert_at(first, [0.0, 0.0, 60.0, 25.0]);
    assert_at(note, [60.0, 0.0, 40.0, 25.0]);
    assert_at(second, [15.0, 25.0, 30.0, 25.0]);
    assert_at(lower_note, [45.0, 25.0, 55.0, 25.0]);
    assert_eq!(drawing.matches("rot=\"10800000\"").count(), 2, "{drawing}");
}

/// Where a shape's rule widens it, the widths tied to it follow the widest,
/// and a row they overfill is made smaller as a whole.
#[test]
fn boxes_widen_for_their_text_and_stay_alike() {
    let constraints = |width: f64| {
        format!(
            "{}{}<dgm:constr type=\"w\" for=\"ch\" ptType=\"node\" op=\"equ\"/>\
             <dgm:constr type=\"primFontSz\" for=\"ch\" ptType=\"node\" op=\"equ\" val=\"14\"/>",
            tied("h", "node", "h", "", 0.3),
            tied("w", "node", "w", "", width),
        )
    };
    let widened = |points: &[(&str, &str, &str)]| {
        let layout = ruled(
            "<dgm:alg type=\"lin\"/>",
            &constraints(0.1),
            "",
            "rect",
            "<dgm:rule type=\"w\" val=\"NaN\" fact=\"9\" max=\"NaN\"/>\
             <dgm:rule type=\"primFontSz\" val=\"5\" fact=\"NaN\" max=\"NaN\"/>",
        );
        shapes(&draw(&data(points, "", ""), &layout, None).unwrap())
    };
    let two = widened(&[("1", "doc", "Up"), ("2", "doc", "Turnover up")]);
    assert_eq!(two[0].font, Some(14.0), "{two:?}");
    assert!((two[0].at[2] - two[1].at[2]).abs() < 0.05, "{two:?}");
    assert!((20.0..49.0).contains(&two[0].at[2]), "{two:?}");
    let many: Vec<(String, String)> = (0..5)
        .map(|at| (format!("n{at}"), "Turnover up".to_string()))
        .collect();
    let many: Vec<(&str, &str, &str)> = many
        .iter()
        .map(|(id, text)| (id.as_str(), "doc", text.as_str()))
        .collect();
    let many = widened(&many);
    let last = many.last().unwrap();
    assert!((last.at[0] + last.at[2] - 100.0).abs() < 0.1, "{many:?}");
    assert!(many[0].font < Some(14.0), "{many:?}");
}

/// Every rule is tried on all shapes before the next: the second shape grows
/// before the font goes below what the first rule allows.
#[test]
fn a_rule_has_its_turn_on_every_shape() {
    let layout = ruled(
        "<dgm:alg type=\"lin\"/>",
        &format!(
            "{}{}<dgm:constr type=\"primFontSz\" for=\"ch\" ptType=\"node\" op=\"equ\" \
             val=\"40\"/>",
            tied("w", "node", "w", "", 0.5),
            tied("h", "node", "h", "", 0.2),
        ),
        "",
        "rect",
        "<dgm:rule type=\"primFontSz\" val=\"18\" fact=\"NaN\" max=\"NaN\"/>\
         <dgm:rule type=\"h\" val=\"INF\" fact=\"NaN\" max=\"NaN\"/>\
         <dgm:rule type=\"primFontSz\" val=\"5\" fact=\"NaN\" max=\"NaN\"/>",
    );
    let long = "Many more words than one line has room for here";
    let points = [("1", "doc", "Short"), ("2", "doc", long)];
    let drawn = shapes(&draw(&data(&points, "", ""), &layout, None).unwrap());
    assert_eq!(drawn[1].font, Some(18.0), "{drawn:?}");
    assert!(drawn[1].at[3] > 11.0, "{drawn:?}");
}

/// Circles on a ring keep their distance along the line between centres, and
/// a stated gap shrinks with them.
#[test]
fn circles_on_a_ring_keep_the_gap_between_them() {
    let layout = ruled(
        "<dgm:alg type=\"cycle\"/>",
        &format!(
            "{}{}<dgm:constr type=\"sibSp\" val=\"20\"/>",
            tied("w", "node", "w", "", 1.0),
            tied("h", "node", "w", "node", 1.0),
        ),
        "",
        "ellipse",
        "",
    );
    let drawn = shapes(&draw(&data(&THREE, "", ""), &layout, None).unwrap());
    let middle = |shape: &Shape| {
        [
            shape.at[0] + shape.at[2] / 2.0,
            shape.at[1] + shape.at[3] / 2.0,
        ]
    };
    let (from, to) = (middle(&drawn[0]), middle(&drawn[1]));
    let size = drawn[0].at[2];
    let gap = (from[0] - to[0]).hypot(from[1] - to[1]) - size;
    // 20 mm for circles of 100 mm.
    assert!((gap / size - 0.2).abs() < 0.01, "{gap} {drawn:?}");
}

/// A rule that states another share puts it in the place of the constraint's
/// before a ring is scaled down.
#[test]
fn a_rule_takes_the_place_of_a_constraints_share() {
    let layout = ruled(
        "<dgm:alg type=\"cycle\"><dgm:param type=\"ctrShpMap\" val=\"fNode\"/></dgm:alg>",
        &format!(
            "{}{}{}",
            tied("w", "node", "w", "", 1.0),
            tied("h", "node", "h", "", 2.0),
            "<dgm:constr type=\"sp\" val=\"1\"/>"
        ),
        "",
        "rect",
        "",
    )
    .replace(
        "<dgm:forEach",
        "<dgm:ruleLst><dgm:rule type=\"w\" for=\"ch\" forName=\"node\" val=\"NaN\" \
         fact=\"0.5\" max=\"NaN\"/></dgm:ruleLst><dgm:forEach",
    );
    let drawn = shapes(&draw(&data(&THREE, "", ""), &layout, None).unwrap());
    let [_, _, width, height] = drawn[0].at;
    // 50 by 100 mm, scaled alike.
    assert!((width / height - 0.5).abs() < 0.01, "{drawn:?}");
}

/// Text in a shape that a ring turned stands as near to upright as quarter
/// turns bring it, across the shape.
#[test]
fn text_in_a_shape_turned_by_a_ring_stays_upright() {
    let layout = ruled(
        "<dgm:alg type=\"cycle\"><dgm:param type=\"rotPath\" val=\"alongPath\"/></dgm:alg>",
        &format!(
            "{}{}",
            tied("w", "node", "w", "", 0.2),
            tied("h", "node", "w", "", 0.1)
        ),
        "",
        "rect",
        "",
    );
    let drawing = draw(&data(&THREE, "", ""), &layout, None).unwrap();
    for turned in ["rot=\"-5400000\"", "rot=\"5400000\""] {
        let at = drawing
            .find(&format!("<dsp:txXfrm {turned}"))
            .expect(turned);
        let size = drawing[at..].split("<a:ext ").nth(1).unwrap();
        // 20 by 10 mm, across.
        assert!(size.starts_with("cx=\"360000\" cy=\"720000\""), "{size}");
    }
}

/// Shapes that a composite further out sizes give way when the row they stand
/// in has no room for them, and the row is centred by what it holds.
#[test]
fn shapes_sized_from_outside_shrink_to_fit_the_row() {
    let layout = definition(
        "<dgm:alg type=\"composite\"/><dgm:shape/><dgm:constrLst>\
         <dgm:constr type=\"w\" for=\"ch\" forName=\"row\" refType=\"w\"/>\
         <dgm:constr type=\"h\" for=\"ch\" forName=\"row\" refType=\"h\"/>\
         <dgm:constr type=\"h\" for=\"des\" forName=\"node\" refType=\"h\"/>\
         <dgm:constr type=\"w\" for=\"des\" forName=\"node\" refType=\"h\" refFor=\"des\" \
         refForName=\"node\" fact=\"3\"/></dgm:constrLst>\
         <dgm:layoutNode name=\"row\"><dgm:alg type=\"lin\">\
         <dgm:param type=\"linDir\" val=\"fromT\"/><dgm:param type=\"horzAlign\" val=\"l\"/>\
         </dgm:alg><dgm:shape/><dgm:forEach axis=\"ch\" ptType=\"node\">\
         <dgm:layoutNode name=\"family\"><dgm:alg type=\"lin\"/><dgm:shape/>\
         <dgm:layoutNode name=\"node\" styleLbl=\"node1\"><dgm:alg type=\"sp\"/>\
         <dgm:shape type=\"rect\"/></dgm:layoutNode></dgm:layoutNode></dgm:forEach>\
         </dgm:layoutNode>",
    );
    let points = [("1", "doc", ""), ("2", "doc", "")];
    let drawn = shapes(&draw(&data(&points, "", ""), &layout, None).unwrap());
    assert_at(&drawn[0], [12.5, 0.0, 75.0, 25.0]);
    assert_at(&drawn[1], [12.5, 25.0, 75.0, 25.0]);
}

/// A curved connector that names the shape it leads to runs there, also where
/// that is the one it comes from: right round the ring.
#[test]
fn a_rings_one_arrow_leads_round_to_the_shape_it_names() {
    let shape = |name: &str| {
        format!(
            "<dgm:layoutNode name=\"{name}\" styleLbl=\"node1\"><dgm:alg type=\"sp\"/>\
             <dgm:shape type=\"rect\"/></dgm:layoutNode>"
        )
    };
    let layout = definition(&format!(
        "<dgm:alg type=\"cycle\"/><dgm:shape/><dgm:constrLst>{}{}\
         <dgm:constr type=\"diam\" val=\"30\"/>{}</dgm:constrLst>\
         <dgm:forEach axis=\"ch\" ptType=\"node\" cnt=\"1\">{}\
         <dgm:forEach axis=\"followSib\" ptType=\"sibTrans\" cnt=\"1\">\
         <dgm:layoutNode name=\"ring\"><dgm:alg type=\"conn\">\
         <dgm:param type=\"connRout\" val=\"longCurve\"/>\
         <dgm:param type=\"begPts\" val=\"midR\"/><dgm:param type=\"endPts\" val=\"midL\"/>\
         <dgm:param type=\"dstNode\" val=\"only\"/></dgm:alg><dgm:shape type=\"conn\"/>\
         <dgm:constrLst><dgm:constr type=\"h\" val=\"2\"/></dgm:constrLst>\
         </dgm:layoutNode></dgm:forEach></dgm:forEach>\
         <dgm:forEach axis=\"ch\" ptType=\"node\" st=\"2\">{}</dgm:forEach>",
        "<dgm:constr type=\"w\" for=\"ch\" ptType=\"node\" val=\"10\"/>",
        "<dgm:constr type=\"h\" for=\"ch\" ptType=\"node\" val=\"10\"/>",
        tied("diam", "ring", "diam", "", -1.0),
        shape("only"),
        shape("other"),
    ));
    let drawing = draw(&data(&BLANK, "", ""), &layout, None).unwrap();
    assert!(drawing.contains("prst=\"circularArrow\""), "{drawing}");
}

/// An entry of a list that fills its frame does not grow into its neighbours.
#[test]
fn entries_of_a_full_list_stay_in_the_frame() {
    let layout = definition(
        "<dgm:alg type=\"lin\"><dgm:param type=\"linDir\" val=\"fromT\"/></dgm:alg><dgm:shape/>\
         <dgm:constrLst><dgm:constr type=\"w\" for=\"ch\" forName=\"entry\" refType=\"w\"/>\
         <dgm:constr type=\"h\" for=\"ch\" forName=\"entry\" refType=\"h\"/></dgm:constrLst>\
         <dgm:forEach axis=\"ch\" ptType=\"node\"><dgm:layoutNode name=\"entry\">\
         <dgm:alg type=\"composite\"/><dgm:shape/><dgm:constrLst>\
         <dgm:constr type=\"w\" for=\"ch\" forName=\"part\" refType=\"w\" fact=\"0.2\"/>\
         <dgm:constr type=\"h\" for=\"ch\" forName=\"part\" refType=\"h\"/></dgm:constrLst>\
         <dgm:layoutNode name=\"part\" styleLbl=\"node1\"><dgm:alg type=\"tx\"/>\
         <dgm:shape type=\"rect\"/><dgm:presOf axis=\"self\"/><dgm:ruleLst>\
         <dgm:rule type=\"h\" val=\"100\" fact=\"NaN\" max=\"NaN\"/>\
         <dgm:rule type=\"primFontSz\" val=\"5\" fact=\"NaN\" max=\"NaN\"/></dgm:ruleLst>\
         </dgm:layoutNode></dgm:layoutNode></dgm:forEach>",
    );
    let long = "Some words that take a few lines";
    let points = [("1", "doc", long), ("2", "doc", long), ("3", "doc", long)];
    let drawn = shapes(&draw(&data(&points, "", ""), &layout, None).unwrap());
    for shape in &drawn {
        assert!(shape.at[1] > -0.05, "{drawn:?}");
        assert!(shape.at[1] + shape.at[3] < 50.05, "{drawn:?}");
    }
}

/// A line between entries takes no room where its height is only named.
#[test]
fn a_rule_between_entries_is_flat() {
    let layout = boxes(
        "<dgm:alg type=\"lin\"><dgm:param type=\"linDir\" val=\"fromT\"/></dgm:alg>",
        "<dgm:constr type=\"h\" for=\"ch\" ptType=\"node\" refType=\"h\"/>\
         <dgm:constr type=\"h\" for=\"ch\" forName=\"rule\" refType=\"h\"/>\
         <dgm:constr type=\"h\" for=\"ch\" forName=\"rule\"/>",
        "<dgm:layoutNode name=\"rule\" styleLbl=\"node1\"><dgm:alg type=\"sp\"/>\
         <dgm:shape type=\"line\"/></dgm:layoutNode>",
    );
    let points = [("1", "doc", "One"), ("2", "doc", "Two")];
    let drawn = shapes(&draw(&data(&points, "", ""), &layout, None).unwrap());
    assert_at(&drawn[0], [0.0, 0.0, 100.0, 25.0]);
    assert_at(&drawn[1], [0.0, 25.0, 100.0, 0.0]);
    assert_at(&drawn[2], [0.0, 25.0, 100.0, 25.0]);
}

/// A chart of people whose boxes and gaps are stated as lengths is reduced as
/// a whole to its frame, its text with it.
#[test]
fn a_tree_of_stated_lengths_is_reduced_as_a_whole() {
    let layout = definition(
        "<dgm:alg type=\"hierChild\"/><dgm:shape/><dgm:constrLst>\
         <dgm:constr type=\"sibSp\" val=\"30\"/></dgm:constrLst>\
         <dgm:forEach axis=\"ch\" ptType=\"node\"><dgm:layoutNode name=\"root\">\
         <dgm:alg type=\"hierRoot\"/><dgm:shape/>\
         <dgm:layoutNode name=\"node\" styleLbl=\"node1\"><dgm:alg type=\"tx\"/>\
         <dgm:shape type=\"rect\"/><dgm:presOf axis=\"self\"/><dgm:constrLst>\
         <dgm:constr type=\"w\" val=\"60\"/><dgm:constr type=\"h\" val=\"30\"/>\
         <dgm:constr type=\"primFontSz\" val=\"30\"/></dgm:constrLst>\
         </dgm:layoutNode></dgm:layoutNode></dgm:forEach>",
    );
    let points = [("1", "doc", "One"), ("2", "doc", "Two")];
    let drawing = draw(&data(&points, "", ""), &layout, None).unwrap();
    let drawn = shapes(&drawing);
    assert_at(&drawn[0], [0.0, 15.0, 40.0, 20.0]);
    assert_at(&drawn[1], [60.0, 15.0, 40.0, 20.0]);
    assert!(drawing.contains("sz=\"2000\""), "{drawing}");
}

/// A composite of one text box per point, each at its own stated place.
fn placed(constraints: &str, rules: &str) -> String {
    definition(&format!(
        "<dgm:alg type=\"composite\"><dgm:param type=\"horzAlign\" val=\"none\"/>\
         <dgm:param type=\"vertAlign\" val=\"none\"/></dgm:alg><dgm:shape/>\
         <dgm:constrLst>{constraints}</dgm:constrLst>\
         <dgm:layoutNode name=\"one\"><dgm:alg type=\"tx\"/><dgm:shape type=\"rect\"/>\
         <dgm:presOf axis=\"ch\" ptType=\"node\" cnt=\"1\"/><dgm:ruleLst>{rules}</dgm:ruleLst>\
         </dgm:layoutNode>\
         <dgm:layoutNode name=\"two\"><dgm:alg type=\"tx\"/><dgm:shape type=\"rect\"/>\
         <dgm:presOf axis=\"ch\" ptType=\"node\" st=\"2\" cnt=\"1\"/></dgm:layoutNode>"
    ))
}

/// The constraint `kind` of a child of the root, as a share of the root's
/// `of`.
fn child(name: &str, kind: &str, of: &str, fact: f64) -> String {
    format!(
        "<dgm:constr type=\"{kind}\" for=\"ch\" forName=\"{name}\" refType=\"{of}\" fact=\"{fact}\"/>"
    )
}

fn place(name: &str, [left, top, width, height]: [f64; 4]) -> String {
    [
        ("l", "w", left),
        ("t", "h", top),
        ("w", "w", width),
        ("h", "h", height),
    ]
    .map(|(kind, of, fact)| child(name, kind, of, fact))
    .concat()
}

/// Text that would stand off the slide does not print, so the diagram moves
/// back into its frame, smaller where it is larger than that.
#[test]
fn text_outside_the_frame_brings_the_diagram_back_in() {
    let drawn = |second: [f64; 4]| {
        let places = place("one", [0.0, 0.0, 0.4, 0.5])
            + &place("two", second)
            + "<dgm:constr type=\"primFontSz\" for=\"ch\" val=\"10\"/>";
        shapes(&draw(&data(&THREE[..2], "", ""), &placed(&places, ""), None).unwrap())
    };
    // Within the frame, or by a hair not, all stays as stated.
    assert_at(&drawn([0.61, 0.5, 0.4, 0.5])[1], [61.0, 25.0, 40.0, 25.0]);
    // 160 mm by 50 mm do not fit; 62.5 % of that do.
    let shapes = drawn([1.2, 0.5, 0.4, 0.5]);
    assert_at(&shapes[0], [0.0, 0.0, 25.0, 15.625]);
    assert_at(&shapes[1], [75.0, 15.625, 25.0, 15.625]);
    // Small enough, but above the frame.
    let shapes = drawn([0.5, -0.6, 0.4, 0.5]);
    assert_at(&shapes[0], [0.0, 30.0 / 1.1, 40.0 / 1.1, 25.0 / 1.1]);
    assert_at(&shapes[1], [50.0 / 1.1, 0.0, 40.0 / 1.1, 25.0 / 1.1]);
}

/// What is left of text at a size nobody can read, or of words a letter wide,
/// is worth less than a plain list.
#[test]
fn a_diagram_without_room_for_its_text_is_not_drawn() {
    let drawn = |width: f64, text: &str| {
        let places = place("one", [0.0, 0.0, width, 0.5]) + &place("two", [0.5, 0.5, 0.4, 0.5]);
        let rows = [("a", "doc", text), ("b", "doc", "B")];
        draw(&data(&rows, "", ""), &placed(&places, ""), None)
    };
    assert!(drawn(0.4, "Registration").is_some());
    assert!(drawn(0.03, "Registration").is_none());
    let many: String = "Registration ".repeat(400);
    assert!(drawn(0.4, &many).is_none());
}

/// A rule widens a shape for its text up to the edge of the frame.
#[test]
fn a_shape_widens_no_further_than_the_frame() {
    let places = place("one", [0.6, 0.0, 0.1, 0.5])
        + &place("two", [0.0, 0.5, 0.4, 0.5])
        + "<dgm:constr type=\"primFontSz\" for=\"ch\" forName=\"one\" val=\"30\"/>";
    let rules = "<dgm:rule type=\"w\" val=\"INF\" fact=\"NaN\" max=\"NaN\"/>\
         <dgm:rule type=\"primFontSz\" val=\"5\" fact=\"NaN\" max=\"NaN\"/>";
    let rows = [
        ("a", "doc", "Registrations of partnerships"),
        ("b", "doc", "B"),
    ];
    let shapes = shapes(&draw(&data(&rows, "", ""), &placed(&places, rules), None).unwrap());
    let [left, _, width, _] = shapes[0].at;
    assert!(
        (left - 60.0).abs() < 0.1 && (width - 40.0).abs() < 0.1,
        "{shapes:?}"
    );
}

/// A diagram too large to be laid out whole is not laid out in part.
#[test]
fn a_diagram_that_is_cut_is_not_drawn() {
    let layout = boxes("<dgm:alg type=\"lin\"/>", SIZES, SPACE);
    let ids: Vec<String> = (0..1_600).map(|index| format!("n{index}")).collect();
    let flat: Vec<(&str, &str, &str)> = ids.iter().map(|id| (id.as_str(), "doc", "A")).collect();
    assert!(draw(&data(&flat, "", ""), &layout, None).is_none());
    // As one chain it is deeper than any walk goes.
    let chain = |length: usize| {
        let rows: Vec<(&str, &str, &str)> = (0..length)
            .map(|index| {
                let parent = index
                    .checked_sub(1)
                    .map_or("doc", |index| ids[index].as_str());
                (ids[index].as_str(), parent, "A")
            })
            .collect();
        draw(&data(&rows, "", ""), &layout, None)
    };
    assert!(chain(20).is_some());
    assert!(chain(70).is_none());
}

/// A definition that draws shapes but gives none a text algorithm would print
/// nothing of what the diagram says.
#[test]
fn a_layout_without_text_is_not_drawn() {
    let layout = boxes("<dgm:alg type=\"lin\"/>", SIZES, "").replace("type=\"tx\"", "type=\"sp\"");
    assert!(draw(&data(&THREE, "", ""), &layout, None).is_none());
    let wordless = [("a", "doc", ""), ("b", "doc", " ")];
    assert!(draw(&data(&wordless, "", ""), &layout, None).is_some());
}

/// Parts that state their own size, not a share of their composite's, are all
/// the room it takes of a row, however wide it says it is.
#[test]
fn a_composite_in_a_row_takes_the_room_of_its_parts() {
    let drawn = |part: &str| {
        let layout = definition(&format!(
            "<dgm:alg type=\"lin\"/><dgm:shape/><dgm:constrLst>\
             <dgm:constr type=\"w\" for=\"ch\" forName=\"pair\" refType=\"w\"/>\
             <dgm:constr type=\"h\" for=\"ch\" forName=\"pair\" refType=\"h\"/></dgm:constrLst>\
             <dgm:forEach axis=\"ch\" ptType=\"node\"><dgm:layoutNode name=\"pair\">\
             <dgm:alg type=\"composite\"/><dgm:shape/><dgm:constrLst>\
             <dgm:constr type=\"w\" for=\"ch\" forName=\"part\" {part}/></dgm:constrLst>\
             <dgm:layoutNode name=\"part\"><dgm:alg type=\"tx\"/><dgm:shape type=\"rect\"/>\
             <dgm:presOf axis=\"self\"/></dgm:layoutNode></dgm:layoutNode></dgm:forEach>"
        ));
        shapes(&draw(&data(&THREE, "", ""), &layout, None).unwrap())
    };
    let stated = drawn("val=\"20\"");
    assert_at(&stated[0], [20.0, 0.0, 20.0, 50.0]);
    assert_at(&stated[2], [60.0, 0.0, 20.0, 50.0]);
    let shared = drawn("refType=\"w\" fact=\"0.5\"");
    assert!((shared[1].at[2] - 50.0 / 3.0).abs() < 0.1, "{shared:?}");
}

/// `zOrderOff` takes a box behind all else, and the text on it no further
/// than the box.
#[test]
fn text_moved_down_with_its_box_stays_in_front_of_it() {
    let layout = definition(
        "<dgm:alg type=\"lin\"/><dgm:shape/><dgm:forEach axis=\"ch\" ptType=\"node\">\
         <dgm:layoutNode name=\"pair\"><dgm:alg type=\"composite\"/><dgm:shape/>\
         <dgm:layoutNode name=\"box\"><dgm:alg type=\"sp\"/>\
         <dgm:shape type=\"rect\" zOrderOff=\"-999\"/></dgm:layoutNode>\
         <dgm:layoutNode name=\"text\"><dgm:alg type=\"tx\"/>\
         <dgm:shape type=\"rect\" hideGeom=\"1\" zOrderOff=\"-999\"/><dgm:presOf axis=\"self\"/>\
         </dgm:layoutNode></dgm:layoutNode></dgm:forEach>",
    );
    let drawn = shapes(&draw(&data(&THREE, "", ""), &layout, None).unwrap());
    let is_text: Vec<bool> = drawn.iter().map(|shape| !shape.text.is_empty()).collect();
    assert_eq!(is_text, [false, true, false, true, false, true]);
}
