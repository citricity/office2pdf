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
    let drawing = draw(&data(&THREE, "", ""), &layout, None).unwrap();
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
    let three = draw(&data(&THREE, "", ""), &layout, None).unwrap();
    let two = draw(&data(&THREE[..2], "", ""), &layout, None).unwrap();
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
        draw(&data(&[("1", "doc", "One")], "", ""), &layout, None).expect("a drawing")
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
    assert!(back.contains("flipH=\"1\""), "{back}");
    let mirrored = adjustments(&back);
    assert!((mirrored[3] - 10_800_000).abs() < 100, "{back}");
    assert!(
        (mirrored[2] + mirrored[1] - 16_200_000).abs() < 100,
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
            .split("fmla=\"val ")
            .skip(1)
            .map(|rest| rest[..rest.find('"').unwrap()].parse().unwrap())
            .collect()
    };
    // 100 by 50 mm: half the width over the height, then the same of a half.
    assert_eq!(slants(&[("1", "doc", "One")]), [100_000]);
    assert_eq!(
        slants(&[("1", "doc", "One"), ("2", "doc", "Two")]),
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
