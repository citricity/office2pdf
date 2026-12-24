//! SmartArt graphic frames on a worksheet.
//!
//! A worksheet drawing names a SmartArt diagram with a `graphicFrame` whose
//! `graphicData uri` is the DrawingML diagram namespace. Excel prints the
//! diagram's cached drawing (`xl/diagrams/drawingN.xml`, `dsp:` shapes), which
//! the data part names through `dsp:dataModelExt relId`. The PPTX and DOCX
//! readers already turn that cache into positioned shapes and text; this reads
//! it the same way and places the result at the frame's anchor.

use super::*;
use crate::ir::{Block, FixedElementKind, Shape, ShapeKind, TextBoxVerticalAlign};

/// A SmartArt diagram's shapes and text, in raw drawing coordinates.
#[derive(Default)]
pub(super) struct SmartArtAnchors {
    pub(super) text_boxes: Vec<RawTextBoxAnchor>,
    pub(super) shapes: Vec<RawLineAnchor>,
}

/// The theme part of a workbook, as XML, for resolving the diagram's scheme
/// colours and fonts.
pub(super) fn workbook_theme_xml(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    workbook_rels_xml: &str,
) -> String {
    let theme_path = parse_rels_by_type(workbook_rels_xml, "theme")
        .first()
        .map(|target| resolve_relative_xl_path("xl", target))
        .unwrap_or_else(|| "xl/theme/theme1.xml".to_string());
    read_zip_entry_string(archive, &theme_path)
}

/// Read every SmartArt diagram of one worksheet drawing part.
pub(super) fn drawing_smartart(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    drawing_path: &str,
    drawing_xml: &str,
    theme_xml: &str,
) -> SmartArtAnchors {
    let frames = parse_diagram_frames(drawing_xml);
    let mut result = SmartArtAnchors::default();
    if frames.is_empty() {
        return result;
    }
    let (drawing_dir, drawing_file) = drawing_path
        .rsplit_once('/')
        .unwrap_or(("xl/drawings", drawing_path));
    let rels = read_zip_entry_string(archive, &format!("{drawing_dir}/_rels/{drawing_file}.rels"));
    let targets = parse_rels_targets(&rels);
    let theme = (!theme_xml.is_empty()).then_some(theme_xml);

    for (geometry, data_rid) in frames {
        let Some(data_target) = targets.get(&data_rid) else {
            continue;
        };
        let data_xml =
            read_zip_entry_string(archive, &resolve_relative_xl_path(drawing_dir, data_target));
        let Some(cache_target) = cached_drawing_rid(&data_xml).and_then(|rid| targets.get(&rid))
        else {
            continue;
        };
        let cache_path = resolve_relative_xl_path(drawing_dir, cache_target);
        let Ok((elements, _)) =
            crate::parser::pptx::parse_cached_drawing_part(archive, &cache_path, theme)
        else {
            continue;
        };
        // The cache was drawn for the frame at the size its writer gave it,
        // which the cache does not state: take the shapes' extent with the
        // margin they leave at the top-left repeated at the bottom-right.
        let (min_x, min_y, max_x, max_y) = elements.iter().fold(
            (f64::MAX, f64::MAX, 0.0_f64, 0.0_f64),
            |(min_x, min_y, max_x, max_y), e| {
                (
                    min_x.min(e.x),
                    min_y.min(e.y),
                    max_x.max(e.x + e.width),
                    max_y.max(e.y + e.height),
                )
            },
        );
        let cache_size = (
            max_x + min_x.clamp(0.0, max_x),
            max_y + min_y.clamp(0.0, max_y),
        );
        for element in elements {
            place_element(element, &geometry, cache_size, &mut result);
        }
    }
    result
}

/// Map one cached-drawing element onto the worksheet's drawing kinds: a
/// shape's outline and fill become a sheet shape, its text a text box over it.
fn place_element(
    element: crate::ir::FixedElement,
    frame: &ImageAnchorGeometry,
    (cache_width, cache_height): (f64, f64),
    out: &mut SmartArtAnchors,
) {
    let geometry = || frame.clone();
    let part = DiagramPart {
        cache_width,
        cache_height,
        x: element.x,
        y: element.y,
        width: element.width,
        height: element.height,
    };
    match element.kind {
        FixedElementKind::Shape(shape) => out.shapes.push(shape_anchor(geometry(), shape, part)),
        FixedElementKind::TextBox(text_box) => {
            if text_box.fill.is_some() || text_box.stroke.is_some() {
                let shape = Shape {
                    kind: text_box.shape_kind.clone().unwrap_or(ShapeKind::Rectangle),
                    fill: text_box.fill,
                    gradient_fill: None,
                    pattern_fill: None,
                    stroke: text_box.stroke.clone(),
                    rotation_deg: text_box.shape_rotation_deg,
                    opacity: text_box.opacity,
                    stroke_opacity: None,
                    stroke_gradient: None,
                    shadow: None,
                };
                out.shapes.push(shape_anchor(geometry(), shape, part));
            }
            let paragraphs: Vec<crate::ir::Paragraph> = text_box
                .content
                .into_iter()
                .filter_map(|block| match block {
                    Block::Paragraph(paragraph) => Some(paragraph),
                    _ => None,
                })
                .filter(|paragraph| paragraph.runs.iter().any(|run| !run.text.trim().is_empty()))
                .collect();
            if !paragraphs.is_empty() {
                out.text_boxes.push(RawTextBoxAnchor {
                    geometry: geometry(),
                    paragraphs,
                    fill: None,
                    border: None,
                    vertical_center: matches!(
                        text_box.vertical_align,
                        TextBoxVerticalAlign::Center
                    ),
                    body: None,
                    shape_geometry: None,
                    frame: None,
                    control_label_inset_pt: None,
                    text_rotation_deg: None,
                    control_spid: None,
                    diagram: Some(part),
                });
            }
        }
        _ => {}
    }
}

fn shape_anchor(geometry: ImageAnchorGeometry, shape: Shape, part: DiagramPart) -> RawLineAnchor {
    RawLineAnchor {
        geometry,
        stroke: shape.stroke.clone().unwrap_or(crate::ir::BorderSide {
            width: 0.0,
            color: crate::ir::Color::new(0, 0, 0),
            style: crate::ir::BorderLineStyle::None,
            cap: LineCap::default(),
            join: crate::ir::LineJoin::default(),
        }),
        flip_h: false,
        flip_v: false,
        shape: Some(shape),
        control_mark: None,
        diagram: Some(part),
    }
}

/// The `relId` of the data part's `dsp:dataModelExt`: the cached drawing,
/// resolved against the worksheet drawing's relationships.
fn cached_drawing_rid(data_xml: &str) -> Option<String> {
    let mut reader = quick_xml::Reader::from_str(data_xml);
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(ref e))
            | Ok(quick_xml::events::Event::Empty(ref e))
                if e.local_name().as_ref() == b"dataModelExt" =>
            {
                return xml_util::get_attr_str(e, b"relId");
            }
            Ok(quick_xml::events::Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// The anchors of a drawing's SmartArt graphic frames, with the relationship
/// id of each diagram's data part (`dgm:relIds r:dm`).
fn parse_diagram_frames(xml: &str) -> Vec<(ImageAnchorGeometry, String)> {
    use quick_xml::events::Event;

    let mut result: Vec<(ImageAnchorGeometry, String)> = Vec::new();
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut in_anchor = false;
    let mut in_frame = false;
    // Some(true) inside `from`, Some(false) inside `to`.
    let mut corner: Option<bool> = None;
    let mut field: Option<&'static str> = None;
    let mut from: (u32, i64, u32, i64) = (0, 0, 0, 0);
    let mut to: Option<(u32, i64, u32, i64)> = None;
    let mut absolute = false;
    let mut ext: Option<(i64, i64)> = None;
    let mut data_rid: Option<String> = None;

    let number = |e: &quick_xml::events::BytesStart<'_>, name: &[u8]| -> i64 {
        xml_util::get_attr_str(e, name)
            .and_then(|value| value.parse().ok())
            .unwrap_or(0)
    };

    loop {
        let event = reader.read_event();
        let (start, empty) = match &event {
            Ok(Event::Start(e)) => (Some(e.clone()), false),
            Ok(Event::Empty(e)) => (Some(e.clone()), true),
            _ => (None, false),
        };
        if let Some(e) = start {
            match e.local_name().as_ref() {
                b"twoCellAnchor" | b"oneCellAnchor" | b"absoluteAnchor" if !empty => {
                    in_anchor = true;
                    in_frame = false;
                    absolute = false;
                    from = (0, 0, 0, 0);
                    to = None;
                    ext = None;
                    data_rid = None;
                }
                b"from" if in_anchor && !empty => corner = Some(true),
                b"to" if in_anchor && !empty => {
                    corner = Some(false);
                    to = Some((0, 0, 0, 0));
                }
                b"col" if corner.is_some() => field = Some("col"),
                b"colOff" if corner.is_some() => field = Some("colOff"),
                b"row" if corner.is_some() => field = Some("row"),
                b"rowOff" if corner.is_some() => field = Some("rowOff"),
                b"graphicFrame" if in_anchor && !empty => in_frame = true,
                // The anchor's own extent and position (oneCellAnchor,
                // absoluteAnchor); the frame's `a:ext` sits inside it.
                b"ext" if in_anchor && !in_frame && to.is_none() => {
                    ext = Some((number(&e, b"cx"), number(&e, b"cy")));
                }
                b"pos" if in_anchor && !in_frame => {
                    absolute = true;
                    from.1 = number(&e, b"x");
                    from.3 = number(&e, b"y");
                }
                b"relIds" if in_frame => {
                    data_rid = xml_util::get_attr_str(&e, b"dm");
                }
                _ => {}
            }
            continue;
        }
        match event {
            Ok(Event::Text(ref t)) => {
                if let (Some(is_from), Some(name)) = (corner, field)
                    && let Ok(text) = t.xml_content(OOXML_XML_VERSION)
                    && let Ok(value) = text.trim().parse::<i64>()
                {
                    let target = if is_from {
                        &mut from
                    } else {
                        to.get_or_insert((0, 0, 0, 0))
                    };
                    match name {
                        "col" => target.0 = value.max(0) as u32,
                        "colOff" => target.1 = value,
                        "row" => target.2 = value.max(0) as u32,
                        "rowOff" => target.3 = value,
                        _ => {}
                    }
                }
            }
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"col" | b"colOff" | b"row" | b"rowOff" => field = None,
                b"from" | b"to" => corner = None,
                b"graphicFrame" => in_frame = false,
                b"twoCellAnchor" | b"oneCellAnchor" | b"absoluteAnchor" => {
                    if let Some(rid) = data_rid.take() {
                        result.push((
                            ImageAnchorGeometry {
                                from_col: from.0,
                                from_col_off_emu: from.1,
                                from_row: from.2,
                                from_row_off_emu: from.3,
                                to,
                                ext_emu: ext,
                                absolute,
                            },
                            rid,
                        ));
                    }
                    in_anchor = false;
                    in_frame = false;
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    result
}

#[cfg(test)]
#[path = "xlsx_smartart_tests.rs"]
mod tests;
