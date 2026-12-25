//! Writing solved shapes as the drawing part PowerPoint would have cached, so
//! that they take the same path as a saved drawing.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::connect::{Connector, connector};
use super::constraints::Kind;
use super::dom::Element;
use super::model::PointKind;
use super::solve::Solver;
use super::style::Styles;
use super::tree::Node;
use crate::parser::pptx::cached_presets::preset_text_rectangle;

const EMU_PER_MM: f64 = 36_000.0;
const EMU_PER_POINT: f64 = 12_700.0;
/// Breadth given to a straight upright or level line, which has none.
const LINE_BREADTH_MM: f64 = 2.54;

fn emu(millimetres: f64) -> i64 {
    (millimetres * EMU_PER_MM).round().clamp(-1.0e12, 1.0e12) as i64
}

/// Adjust values as DrawingML counts them. Layouts give fractions, and
/// degrees for the shapes whose adjustments are angles.
fn adjustments(node: &Node<'_>) -> Vec<Option<f64>> {
    let [width, height] = node.solve.size;
    if let Some(sides) = node.solve.slant
        && width.min(height) > 0.0
    {
        let sides = sides.map(|side| Some((side / width.min(height) * 100_000.0).round()));
        match node.outline() {
            Some("trapezoid") => return sides[..1].to_vec(),
            Some("nonIsoscelesTrapezoid") => return sides.to_vec(),
            _ => {}
        }
    }
    let Some(list) = node.shape.and_then(|shape| shape.child("adjLst")) else {
        return Vec::new();
    };
    let angular = matches!(node.outline(), Some("pie" | "arc" | "chord" | "blockArc"));
    let mut out = Vec::new();
    for entry in list.children_named("adj") {
        let (Some(index), Some(value)) = (
            entry
                .attr("idx")
                .and_then(|value| value.parse::<usize>().ok()),
            entry
                .attr("val")
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite()),
        ) else {
            continue;
        };
        if !(1..=8).contains(&index) {
            continue;
        }
        if out.len() < index {
            out.resize(index, None);
        }
        let unit = if angular { 60_000.0 } else { 100_000.0 };
        out[index - 1] = Some((value * unit).round());
    }
    out
}

fn is_sideways(node: &Node<'_>) -> bool {
    let rotation = node.rotation_deg();
    (rotation - 90.0).abs() < 1.0 || (rotation - 270.0).abs() < 1.0
}

/// How many quarter turns back bring text turned by `angle` closest to
/// upright.
pub(super) fn upright_turns(angle: f64) -> i64 {
    ((angle / 90.0).round() as i64).rem_euclid(4)
}

/// The box a shape's text gets inside its constrained one, in millimetres.
pub(super) fn text_area(node: &Node<'_>, size: [f64; 2]) -> [f64; 4] {
    let whole = [0.0, 0.0, size[0], size[1]];
    let Some(preset) = node.outline().filter(|_| !node.hides_geometry()) else {
        return whole;
    };
    if preset == "rect" || preset == "conn" || size[0] <= 0.0 || size[1] <= 0.0 {
        return whole;
    }
    let sideways = is_sideways(node);
    let (width, height) = if sideways {
        (size[1], size[0])
    } else {
        (size[0], size[1])
    };
    let Some([left, top, inner_width, inner_height]) =
        preset_text_rectangle(preset, &adjustments(node), width, height)
    else {
        return whole;
    };
    let (right, bottom) = (width - left - inner_width, height - top - inner_height);
    match node.rotation_deg().round() as i64 {
        90 => [bottom, left, inner_height, inner_width],
        180 => [right, bottom, inner_width, inner_height],
        270 => [top, right, inner_height, inner_width],
        _ => [left, top, inner_width, inner_height],
    }
}

/// Which of the shapes sharing a style label each node is, and of how many.
fn label_positions(solver: &Solver<'_, '_>) -> Vec<(String, usize, usize)> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<(String, usize, usize)> = Vec::new();
    for node in &solver.nodes {
        let saved = node
            .saved
            .map(|saved| &solver.model.points[saved])
            .and_then(|point| point.property("presStyleLbl"));
        let name = saved
            .or(node.style_label)
            .unwrap_or(if !node.is_connector() {
                "node1"
            } else if node.algorithm.parameter("dim") != Some("1D") {
                "sibTrans2D1"
            } else if solver.model.points[node.point].kind == PointKind::ParentTransition {
                "parChTrans1D1"
            } else {
                "sibTrans1D1"
            });
        if node.outline().is_none() {
            out.push((String::new(), 0, 1));
            continue;
        }
        let next = seen.entry(name.to_string()).or_default();
        if node.hides_geometry() {
            // Text laid over a shape goes by that shape's place in the list.
            out.push((name.to_string(), next.saturating_sub(1), 0));
        } else {
            out.push((name.to_string(), *next, 0));
            *next += 1;
        }
    }
    for entry in &mut out {
        entry.2 = seen.get(&entry.0).copied().unwrap_or(1).max(1);
    }
    out
}

/// Shapes back to front: definition order, `chOrder="t"` turning one level
/// round, and `zOrderOff` moving a shape by that many places.
fn paint_order(nodes: &[Node<'_>]) -> Vec<usize> {
    fn visit(nodes: &[Node<'_>], index: usize, reversed: bool, out: &mut Vec<usize>) {
        out.push(index);
        let children = &nodes[index].children;
        // The order holds for everything below, until something else is said.
        let reversed = nodes[index].reverse_order.unwrap_or(reversed);
        if reversed {
            for child in children.iter().rev() {
                visit(nodes, *child, reversed, out);
            }
        } else {
            for child in children {
                visit(nodes, *child, reversed, out);
            }
        }
    }
    let offset_of = |index: usize| {
        nodes[index]
            .shape
            .and_then(|shape| shape.attr("zOrderOff"))
            .and_then(|value| value.parse::<i32>().ok())
            .map_or(0, i64::from)
    };
    let mut order = Vec::new();
    visit(nodes, 0, false, &mut order);
    // Shapes are stacked one by one; an offset moves one down past those
    // already there, or keeps it back until more have been added.
    let mut stack: Vec<usize> = Vec::with_capacity(order.len());
    let mut waiting: Vec<(i64, usize)> = Vec::new();
    for index in order {
        // A container counts even where its shape draws nothing, but not
        // where the definition gives it none.
        if nodes[index].shape.is_none() {
            continue;
        }
        let offset = offset_of(index);
        if offset > 0 {
            waiting.push((offset, index));
            continue;
        }
        let mut place = (stack.len() as i64 + offset).max(0) as usize;
        // Text without an outline does not go under the shape it lies on, a
        // sibling moved down just as far.
        let is_bare = |index: usize| {
            nodes[index]
                .shape
                .and_then(|shape| shape.attr("hideGeom"))
                .is_some_and(|value| matches!(value, "1" | "true"))
        };
        if offset < 0
            && is_bare(index)
            && let Some(under) = stack[place..].iter().rposition(|other| {
                nodes[*other].parent == nodes[index].parent && offset_of(*other) == offset
            })
        {
            place += under + 1;
        }
        stack.insert(place, index);
        for (left, _) in &mut waiting {
            *left -= 1;
        }
        waiting.retain(|(left, index)| {
            if *left <= 0 {
                stack.push(*index);
            }
            *left > 0
        });
    }
    stack.extend(waiting.into_iter().map(|(_, index)| index));
    stack
}

pub(super) fn drawing(solver: &Solver<'_, '_>, styles: &Styles<'_>, data_xml: &str) -> String {
    let positions = label_positions(solver);
    let mut out = String::from(
        "<dsp:drawing xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" \
         xmlns:dsp=\"http://schemas.microsoft.com/office/drawing/2008/diagram\" \
         xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
         <dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvGrpSpPr/>\
         </dsp:nvGrpSpPr><dsp:grpSpPr/>",
    );
    for index in paint_order(&solver.nodes) {
        write_shape(solver, styles, data_xml, index, &positions[index], &mut out);
    }
    out.push_str("</dsp:spTree></dsp:drawing>");
    out
}

/// Formatting the user gave a shape: on the shape itself, else on the point
/// it stands for when it is the one that shows that point's text.
fn overrides<'a>(solver: &Solver<'a, '_>, index: usize) -> Vec<&'a Element> {
    let node = &solver.nodes[index];
    let points = &solver.model.points;
    [
        node.saved.and_then(|saved| points[saved].shape),
        node.text.first().and_then(|point| points[*point].shape),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn picked_style<'a>(solver: &Solver<'a, '_>, index: usize) -> Option<&'a Element> {
    let node = &solver.nodes[index];
    let points = &solver.model.points;
    node.saved
        .and_then(|saved| points[saved].style)
        .or_else(|| points[*node.text.first()?].style)
}

fn write_shape(
    solver: &Solver<'_, '_>,
    styles: &Styles<'_>,
    data_xml: &str,
    index: usize,
    (label, position, count): &(String, usize, usize),
    out: &mut String,
) {
    let node = &solver.nodes[index];
    let Some(preset) = node.outline() else {
        return;
    };
    let visible = !node.hides_geometry();
    let [x, y] = node.solve.at;
    let [width, height] = node.solve.size;
    let overrides = overrides(solver, index);
    let chosen = |names: &[&str]| {
        overrides
            .iter()
            .flat_map(|element| &element.children)
            .find(|element| names.contains(&element.name.as_str()))
    };
    let mut geometry = String::new();
    // Outline rectangle before its own turn, and that turn.
    let mut outline = [x, y, width, height];
    let mut turn = turn_deg(node);
    let mut is_line = false;
    if node.is_connector() {
        match connector(solver, index) {
            Some(Connector::Arrow {
                preset,
                centre,
                length,
                breadth,
                angle_deg,
            }) => {
                outline = [
                    centre[0] - length / 2.0,
                    centre[1] - breadth / 2.0,
                    length,
                    breadth,
                ];
                turn = angle_deg;
                let _ = write!(
                    geometry,
                    "<a:prstGeom prst=\"{preset}\"><a:avLst>\
                     <a:gd name=\"adj1\" fmla=\"val 60000\"/><a:gd name=\"adj2\" fmla=\"val 50000\"/>\
                     </a:avLst></a:prstGeom>"
                );
            }
            Some(Connector::Arc {
                preset,
                frame,
                adjustments,
            }) => {
                outline = frame;
                turn = 0.0;
                let _ = write!(geometry, "<a:prstGeom prst=\"{preset}\"><a:avLst>");
                for (index, value) in adjustments.into_iter().enumerate() {
                    let _ = write!(
                        geometry,
                        "<a:gd name=\"adj{}\" fmla=\"val {value}\"/>",
                        index + 1
                    );
                }
                geometry.push_str("</a:avLst></a:prstGeom>");
            }
            Some(Connector::Curve {
                middle,
                radius,
                start_deg,
                sweep_deg,
            }) => {
                turn = 0.0;
                is_line = true;
                outline = [
                    middle[0] - radius,
                    middle[1] - radius,
                    2.0 * radius,
                    2.0 * radius,
                ];
                let (sin, cos) = start_deg.to_radians().sin_cos();
                let _ = write!(
                    geometry,
                    "<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/>\
                     <a:rect l=\"0\" t=\"0\" r=\"0\" b=\"0\"/><a:pathLst>\
                     <a:path w=\"{side}\" h=\"{side}\" fill=\"none\"><a:moveTo>\
                     <a:pt x=\"{}\" y=\"{}\"/></a:moveTo><a:arcTo wR=\"{radius}\" \
                     hR=\"{radius}\" stAng=\"{}\" swAng=\"{}\"/></a:path></a:pathLst></a:custGeom>",
                    emu(radius * (1.0 + cos)),
                    emu(radius * (1.0 + sin)),
                    (start_deg.rem_euclid(360.0) * 60_000.0).round() as i64,
                    (sweep_deg * 60_000.0).round() as i64,
                    side = emu(2.0 * radius),
                    radius = emu(radius),
                );
            }
            Some(Connector::Path(points)) => {
                turn = 0.0;
                is_line = true;
                outline = path_geometry(&points, &mut geometry);
            }
            None => return,
        }
    } else if preset == "conn" {
        return;
    } else if let Some(replaced) = chosen(&["prstGeom", "custGeom"]) {
        geometry.push_str(replaced.raw(data_xml));
    } else {
        let _ = write!(
            geometry,
            "<a:prstGeom prst=\"{}\"><a:avLst>",
            quick_xml::escape::escape(preset)
        );
        let values = adjustments(node);
        let single = values.len() == 1;
        for (index, value) in values.iter().enumerate() {
            if let Some(value) = value {
                // Which of the two names a preset with one of them stated
                // goes by depends on how many it has.
                if single {
                    let _ = write!(geometry, "<a:gd name=\"adj\" fmla=\"val {value}\"/>");
                }
                let _ = write!(
                    geometry,
                    "<a:gd name=\"adj{}\" fmla=\"val {value}\"/>",
                    index + 1
                );
            }
        }
        geometry.push_str("</a:avLst></a:prstGeom>");
    }
    if outline.iter().any(|value| !value.is_finite()) || outline[2] < 0.0 || outline[3] < 0.0 {
        return;
    }
    let text = (!node.is_connector())
        .then(|| solver.texts[index].as_ref())
        .flatten()
        .filter(|text| !text.is_prompt);
    if !visible && text.is_none() {
        return;
    }
    if !node.is_connector() && is_sideways(node) {
        let centre = [outline[0] + width / 2.0, outline[1] + height / 2.0];
        outline = [
            centre[0] - height / 2.0,
            centre[1] - width / 2.0,
            height,
            width,
        ];
    }
    turn = turn.rem_euclid(360.0);

    let model_id = node.saved.map_or("", |saved| solver.model.points[saved].id);
    let _ = write!(
        out,
        "<dsp:sp modelId=\"{}\"><dsp:nvSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvSpPr/>\
         </dsp:nvSpPr><dsp:spPr><a:xfrm rot=\"{}\"><a:off x=\"{}\" y=\"{}\"/>\
         <a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>{geometry}",
        quick_xml::escape::escape(model_id),
        (turn * 60_000.0).round() as i64,
        emu(outline[0]),
        emu(outline[1]),
        emu(outline[2]),
        emu(outline[3]),
    );
    // A connector drawn as a line ends in an arrow unless it says not to.
    let mut heads = String::new();
    if is_line {
        for (name, default, element) in
            [("begSty", "noArr", "headEnd"), ("endSty", "arr", "tailEnd")]
        {
            if node.algorithm.parameter(name).unwrap_or(default) == "arr" {
                let _ = write!(heads, "<a:{element} type=\"arrow\"/>");
            }
        }
    }
    const FILLS: [&str; 5] = ["noFill", "solidFill", "gradFill", "blipFill", "pattFill"];
    if visible {
        for names in [&FILLS[..], &["ln"], &["effectLst"]] {
            let element = chosen(names).map(|element| element.raw(data_xml));
            if names[0] == "ln" && !heads.is_empty() {
                // A line that has its own ends, or is closed at once, keeps them.
                match element {
                    None => {
                        let _ = write!(out, "<a:ln>{heads}</a:ln>");
                    }
                    Some(own) => match own.strip_suffix("</a:ln>") {
                        Some(open) if !own.contains("End") => {
                            let _ = write!(out, "{open}{heads}</a:ln>");
                        }
                        _ => out.push_str(own),
                    },
                }
            } else if let Some(own) = element {
                out.push_str(own);
            }
        }
        out.push_str("</dsp:spPr>");
        out.push_str(&styles.references(
            label,
            *position,
            *count,
            false,
            picked_style(solver, index).map(|style| (style, data_xml)),
        ));
    } else {
        out.push_str("<a:noFill/><a:ln><a:noFill/></a:ln></dsp:spPr>");
        out.push_str(&styles.references(label, *position, *count, true, None));
    }
    if let Some(text) = text {
        write_text(solver, index, text, turn, out);
    }
    out.push_str("</dsp:sp>");
}

/// Where text stands in the height of its shape: `t`, `ctr` or `b`.
pub(super) fn anchor<'a>(
    solver: &Solver<'a, '_>,
    index: usize,
    text: &super::text::TextBlock,
) -> &'a str {
    let node = &solver.nodes[index];
    let own = solver.model.points[node.text[0]]
        .text
        .and_then(|text| text.child("bodyPr"));
    let with_children = text.has_children || text.starts_with_bullet();
    own.and_then(|body| body.attr("anchor")).unwrap_or(
        match (node.algorithm)
            .parameter(if with_children {
                "txAnchorVertCh"
            } else {
                "txAnchorVert"
            })
            .unwrap_or(if with_children { "t" } else { "mid" })
        {
            "t" => "t",
            "b" => "b",
            _ => "ctr",
        },
    )
}

fn write_text(
    solver: &Solver<'_, '_>,
    index: usize,
    text: &super::text::TextBlock,
    turn: f64,
    out: &mut String,
) {
    let node = &solver.nodes[index];
    let algorithm = &node.algorithm;
    let (primary, secondary) = solver.fonts(index);
    let margins = solver.margins(index);
    let own = solver.model.points[node.text[0]]
        .text
        .and_then(|text| text.child("bodyPr"));
    let with_children = text.has_children || text.starts_with_bullet();
    let anchor = anchor(solver, index, text);
    let centred = algorithm.parameter(if with_children {
        "txAnchorHorzCh"
    } else {
        "txAnchorHorz"
    }) == Some("ctr");
    out.push_str("<dsp:txBody><a:bodyPr spcFirstLastPara=\"0\" wrap=\"square\"");
    for (slot, name) in ["lIns", "tIns", "rIns", "bIns"].into_iter().enumerate() {
        let stated = own
            .and_then(|body| body.attr(name))
            .and_then(|value| value.parse::<i64>().ok());
        let _ = write!(
            out,
            " {name}=\"{}\"",
            stated.unwrap_or((margins[slot] * EMU_PER_POINT).round() as i64)
        );
    }
    let vertical = own.and_then(|body| body.attr("vert")).unwrap_or("horz");
    let _ = write!(
        out,
        " vert=\"{}\" anchor=\"{}\" anchorCtr=\"{}\"><a:noAutofit/></a:bodyPr><a:lstStyle/>",
        quick_xml::escape::escape(vertical),
        quick_xml::escape::escape(anchor),
        u8::from(centred)
    );
    let label = algorithm.parameter("parTxLTRAlign").unwrap_or("ctr");
    // Labels keep to the centre until bullets join them.
    let label = if text.has_children && algorithm.parameter("parTxLTRAlign").is_none() {
        "l"
    } else {
        label
    };
    let bullets = algorithm.parameter("shpTxLTRAlignCh").unwrap_or("l");
    out.push_str(&text.markup(primary, secondary, label, bullets, None));
    out.push_str("</dsp:txBody>");

    let (area, text_turn) = text_place(node, turn);
    let _ = write!(
        out,
        "<dsp:txXfrm rot=\"{}\"><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></dsp:txXfrm>",
        ((text_turn - turn) * 60_000.0).round() as i64,
        emu(area[0]),
        emu(area[1]),
        emu(area[2]),
        emu(area[3]),
    );
}

/// How far a shape is turned in all, before anything replaces that.
pub(super) fn turn_deg(node: &Node<'_>) -> f64 {
    (node.rotation_deg() + node.solve.angle_deg + node.custom.angle_deg).rem_euclid(360.0)
}

/// The box of the text of a shape turned by `turn`, before a turn of the
/// text's own, and that turn.
pub(super) fn text_place(node: &Node<'_>, turn: f64) -> ([f64; 4], f64) {
    let algorithm = &node.algorithm;
    let [x, y] = node.solve.at;
    let [width, height] = node.solve.size;
    let mut area = text_area(node, [width, height]);
    area[0] += x;
    area[1] += y;
    let text_turn = match algorithm.parameter("autoTxRot") {
        Some("none") => turn,
        Some("grav") => {
            // Turned with the shape, but never upside down.
            if turn > 90.0 + 0.01 && turn < 270.0 - 0.01 {
                (turn + 180.0).rem_euclid(360.0)
            } else {
                turn
            }
        }
        // As near to upright as quarter turns of the shape's own bring it.
        _ => {
            let own = turn - node.custom.angle_deg;
            (turn - upright_turns(own) as f64 * 90.0).rem_euclid(360.0)
        }
    };
    let quarter = |angle: f64| ((angle / 90.0).round() as i64).rem_euclid(2) == 1;
    if is_sideways(node) && quarter(text_turn) {
        let centre = [area[0] + area[2] / 2.0, area[1] + area[3] / 2.0];
        area = [
            centre[0] - area[3] / 2.0,
            centre[1] - area[2] / 2.0,
            area[3],
            area[2],
        ];
    }
    if node.solve.angle_deg != 0.0
        && algorithm
            .parameter("autoTxRot")
            .is_none_or(|way| way == "upr")
    {
        // The text goes round with a shape that a ring turned.
        let (sin, cos) = node.solve.angle_deg.to_radians().sin_cos();
        let off = [
            area[0] + area[2] / 2.0 - x - width / 2.0,
            area[1] + area[3] / 2.0 - y - height / 2.0,
        ];
        if upright_turns(node.solve.angle_deg) % 2 == 1 {
            area = [area[0], area[1], area[3], area[2]];
        }
        area[0] = x + width / 2.0 + off[0] * cos - off[1] * sin - area[2] / 2.0;
        area[1] = y + height / 2.0 + off[0] * sin + off[1] * cos - area[3] / 2.0;
    }
    (area, text_turn)
}

/// A run of straight segments as custom geometry; returns its box.
fn path_geometry(points: &[[f64; 2]], out: &mut String) -> [f64; 4] {
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for point in points {
        for axis in 0..2 {
            bounds[axis] = bounds[axis].min(point[axis]);
            bounds[axis + 2] = bounds[axis + 2].max(point[axis]);
        }
    }
    for axis in 0..2 {
        if bounds[axis + 2] - bounds[axis] < 1.0e-3 {
            bounds[axis] -= LINE_BREADTH_MM / 2.0;
            bounds[axis + 2] += LINE_BREADTH_MM / 2.0;
        }
    }
    let size = [bounds[2] - bounds[0], bounds[3] - bounds[1]];
    let _ = write!(
        out,
        "<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/>\
         <a:rect l=\"0\" t=\"0\" r=\"0\" b=\"0\"/><a:pathLst><a:path w=\"{}\" h=\"{}\" fill=\"none\">",
        emu(size[0]),
        emu(size[1])
    );
    for (index, point) in points.iter().enumerate() {
        let tag = if index == 0 { "moveTo" } else { "lnTo" };
        let _ = write!(
            out,
            "<a:{tag}><a:pt x=\"{}\" y=\"{}\"/></a:{tag}>",
            emu(point[0] - bounds[0]),
            emu(point[1] - bounds[1])
        );
    }
    out.push_str("</a:path></a:pathLst></a:custGeom>");
    [bounds[0], bounds[1], size[0], size[1]]
}

/// The two paddings a connector leaves at its ends, as constrained.
pub(super) fn paddings(node: &Node<'_>, distance: f64) -> [f64; 2] {
    let value = |kind: Kind, share: f64| {
        node.values[kind as usize].unwrap_or(if node.algorithm.parameter("dim") == Some("1D") {
            0.0
        } else {
            distance * share
        })
    };
    [value(Kind::BegPad, 0.22), value(Kind::EndPad, 0.25)]
}
