//! What PowerPoint does not take from a diagram's cached drawing: it draws
//! the diagram's own background, and colours text from the colour part.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::dom::{self, Element};
use super::style::Styles;

/// Copy `drawing` with the diagram's background behind its shapes and, for a
/// drawing PowerPoint wrote (`recolor`), the text colours it would use now.
pub(super) fn complete(
    drawing: &str,
    data: (&Element, &str),
    styles: &Styles<'_>,
    frame_emu: (i64, i64),
    recolor: bool,
) -> Option<String> {
    let root = dom::parse(drawing)?;
    let tree = root.child("spTree")?;
    let shapes: Vec<&Element> = tree.children_named("sp").collect();
    let mut edits: Vec<((usize, usize), String)> = Vec::new();
    if let Some(first) = shapes.first()
        && let Some(background) = background(data, frame_emu)
    {
        edits.push(((first.span.0, first.span.0), background));
    }
    if recolor {
        let labels = labels(data.0);
        let label_of =
            |shape: &Element| shape.attr("modelId").and_then(|id| labels.get(id)).copied();
        for shape in &shapes {
            let Some(label) = label_of(shape) else {
                continue;
            };
            let (Some(style), Some(properties)) = (shape.child("style"), shape.child("spPr"))
            else {
                continue;
            };
            // Lines and fills are normally stated on the shape itself. The
            // reference beside them is a black placeholder until coloured.
            const FILLS: [&str; 6] = [
                "noFill",
                "solidFill",
                "gradFill",
                "blipFill",
                "pattFill",
                "grpFill",
            ];
            let is_stated = |names: &[&str]| {
                properties
                    .children
                    .iter()
                    .any(|part| names.contains(&part.name.as_str()))
            };
            for (name, list, applies) in [
                ("lnRef", "linClrLst", !is_stated(&["ln"])),
                ("fillRef", "fillClrLst", !is_stated(&FILLS)),
                ("fontRef", "txFillClrLst", !label.has_own_text_color),
            ] {
                let Some(reference) = style.child(name).filter(|_| applies) else {
                    continue;
                };
                let is_placeholder = reference
                    .children
                    .first()
                    .is_none_or(|color| color.name == "scrgbClr");
                if name != "fontRef" && !is_placeholder {
                    continue;
                }
                let Some(color) = styles.color(label.name, list, label.index, label.count) else {
                    continue;
                };
                let number = reference.attr("idx").unwrap_or("0");
                edits.push((
                    reference.span,
                    format!(
                        "<a:{name} idx=\"{}\">{color}</a:{name}>",
                        quick_xml::escape::escape(number)
                    ),
                ));
            }
        }
    }
    edits.sort_by_key(|(span, _)| span.0);
    if edits.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(drawing.len() + 1024);
    let mut from = 0;
    for ((start, end), text) in edits {
        out.push_str(drawing.get(from..start)?);
        out.push_str(&text);
        from = end;
    }
    out.push_str(drawing.get(from..)?);
    Some(out)
}

#[derive(Clone, Copy)]
struct Label<'a> {
    name: &'a str,
    /// Which of the shapes sharing the label this is, and of how many.
    index: usize,
    count: usize,
    /// The user picked the text's style: the cached reference holds that.
    has_own_text_color: bool,
}

/// Style labels by presentation point.
fn labels(data: &Element) -> HashMap<&str, Label<'_>> {
    let Some(points) = data.child("ptLst") else {
        return HashMap::new();
    };
    let by_id: HashMap<&str, &Element> = points
        .children_named("pt")
        .filter_map(|point| Some((point.attr("modelId")?, point)))
        .collect();
    points
        .children_named("pt")
        .filter(|point| point.attr("type") == Some("pres"))
        .filter_map(|point| {
            let properties = point.child("prSet")?;
            let shown = properties
                .attr("presAssocID")
                .and_then(|id| by_id.get(id).copied());
            let has_own_text_color = [Some(point), shown].into_iter().flatten().any(|point| {
                point
                    .child("style")
                    .and_then(|style| style.child("fontRef"))
                    .and_then(|reference| reference.children.first())
                    .is_some_and(|color| color.name != "scrgbClr")
            });
            let number = |name: &str| properties.attr(name)?.parse::<usize>().ok();
            let label = Label {
                name: properties.attr("presStyleLbl")?,
                index: number("presStyleIdx").unwrap_or(0),
                count: number("presStyleCnt").unwrap_or(1),
                has_own_text_color,
            };
            Some((point.attr("modelId")?, label))
        })
        .collect()
}

/// The diagram's own fill, outline and shadow, as a shape the frame's size.
fn background((data, source): (&Element, &str), frame_emu: (i64, i64)) -> Option<String> {
    let fill = data.child("bg").into_iter().flat_map(|bg| &bg.children);
    let line = data
        .child("whole")
        .into_iter()
        .flat_map(|whole| &whole.children);
    // A picture would need the data part's relationships.
    let parts: Vec<&Element> = fill
        .chain(line)
        .filter(|part| part.name != "blipFill")
        .collect();
    let shows = |part: &&Element| match part.name.as_str() {
        "solidFill" | "gradFill" | "pattFill" => true,
        "ln" => !part.children.is_empty() && part.child("noFill").is_none(),
        _ => false,
    };
    if !parts.iter().any(shows) {
        return None;
    }
    let mut out = format!(
        "<dsp:sp modelId=\"\"><dsp:nvSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvSpPr/>\
         </dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/>\
         <a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>\
         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>",
        frame_emu.0, frame_emu.1
    );
    for names in [
        &["noFill", "solidFill", "gradFill", "pattFill"][..],
        &["ln"],
        &["effectLst"],
    ] {
        if let Some(part) = parts
            .iter()
            .find(|part| names.contains(&part.name.as_str()))
        {
            out.push_str(part.raw(source));
        }
    }
    let _ = write!(out, "</dsp:spPr></dsp:sp>");
    Some(out)
}
