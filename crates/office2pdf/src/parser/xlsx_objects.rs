//! Embedded OLE objects and ActiveX controls on a worksheet.
//!
//! Excel prints an OLE object or an ActiveX control as its preview picture,
//! usually an EMF whose text records hold the object's words. Since Office
//! 2010 the sheet names that picture itself: `<oleObject>` > `<objectPr r:id>`
//! and `<control>` > `<controlPr r:id>`, each with an `<anchor>` giving the
//! cells it covers. The worksheet drawing holds only a hidden, empty
//! placeholder shape for each one, so the drawing path finds nothing to print.

use super::*;

/// The preview picture an `<oleObject>` or `<control>` names.
pub(super) struct ObjectPreview {
    /// The `shapeId` the object shares with its legacy VML shape.
    pub(super) shape_id: Option<String>,
    /// Sheet relationship id of the preview picture.
    pub(super) rid: String,
    pub(super) geometry: ImageAnchorGeometry,
}

/// An object being read: what its start tag and `objectPr`/`controlPr` say.
#[derive(Default)]
struct Pending {
    shape_id: Option<String>,
    rid: Option<String>,
    prints: bool,
    from: Option<(u32, i64, u32, i64)>,
    to: Option<(u32, i64, u32, i64)>,
}

/// Read the preview pictures of a sheet's OLE objects and ActiveX controls.
///
/// Only an object carrying `objectPr`/`controlPr` with a picture relationship
/// and an anchor yields one. The `mc:Fallback` copy Excel writes beside each
/// is a self-closing element without either, so it is skipped by shape. An
/// object marked `print="0"` is not printed by Excel and is left out.
pub(super) fn parse_sheet_object_previews(sheet_xml: &str) -> Vec<ObjectPreview> {
    use quick_xml::events::Event;

    let mut result: Vec<ObjectPreview> = Vec::new();
    let mut reader = quick_xml::Reader::from_str(sheet_xml);
    let mut pending: Option<Pending> = None;
    let mut in_pr = false;
    // Some(true) inside `from`, Some(false) inside `to`.
    let mut corner: Option<bool> = None;
    let mut field: Option<&'static str> = None;
    let mut values: (u32, i64, u32, i64) = (0, 0, 0, 0);

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"oleObject" | b"control" => {
                    pending = Some(Pending {
                        shape_id: xml_util::get_attr_str(e, b"shapeId"),
                        prints: true,
                        ..Pending::default()
                    });
                }
                b"objectPr" | b"controlPr" if pending.is_some() => {
                    in_pr = true;
                    if let Some(pending) = pending.as_mut() {
                        read_pr_attributes(e, pending);
                    }
                }
                b"from" if in_pr => {
                    corner = Some(true);
                    values = (0, 0, 0, 0);
                }
                b"to" if in_pr => {
                    corner = Some(false);
                    values = (0, 0, 0, 0);
                }
                b"col" if corner.is_some() => field = Some("col"),
                b"colOff" if corner.is_some() => field = Some("colOff"),
                b"row" if corner.is_some() => field = Some("row"),
                b"rowOff" if corner.is_some() => field = Some("rowOff"),
                _ => {}
            },
            Ok(Event::Text(ref t)) => {
                if let (Some(_), Some(name)) = (corner, field)
                    && let Ok(text) = t.xml_content(OOXML_XML_VERSION)
                    && let Ok(number) = text.trim().parse::<i64>()
                {
                    match name {
                        "col" => values.0 = number.max(0) as u32,
                        "colOff" => values.1 = number,
                        "row" => values.2 = number.max(0) as u32,
                        "rowOff" => values.3 = number,
                        _ => {}
                    }
                }
            }
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"col" | b"colOff" | b"row" | b"rowOff" => field = None,
                b"from" | b"to" if corner.is_some() => {
                    if let Some(pending) = pending.as_mut() {
                        if corner == Some(true) {
                            pending.from = Some(values);
                        } else {
                            pending.to = Some(values);
                        }
                    }
                    corner = None;
                }
                b"objectPr" | b"controlPr" => in_pr = false,
                b"oleObject" | b"control" => {
                    if let Some(object) = pending.take()
                        && object.prints
                        && let (Some(rid), Some(from)) = (object.rid, object.from)
                    {
                        result.push(ObjectPreview {
                            shape_id: object.shape_id,
                            rid,
                            geometry: ImageAnchorGeometry {
                                from_col: from.0,
                                from_col_off_emu: from.1,
                                from_row: from.2,
                                from_row_off_emu: from.3,
                                to: object.to,
                                ext_emu: None,
                                absolute: false,
                            },
                        });
                    }
                    in_pr = false;
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    result
}

/// An anchorless, self-closing `objectPr`/`controlPr` gives no place to print
/// at, so only an element with children reaches here.
fn read_pr_attributes(e: &quick_xml::events::BytesStart<'_>, pending: &mut Pending) {
    for attr in e.attributes().flatten() {
        let Ok(value) = attr.normalized_value(OOXML_XML_VERSION) else {
            continue;
        };
        match attr.key.local_name().as_ref() {
            // `r:id`: the preview picture. No other attribute of
            // `objectPr`/`controlPr` has the local name `id`.
            b"id" => pending.rid = Some(value.to_string()),
            b"print" => pending.prints = !matches!(value.as_ref(), "0" | "false"),
            _ => {}
        }
    }
}

/// The preview pictures of a sheet's OLE objects and ActiveX controls, ready
/// to place like drawing pictures. Previews that cannot be decoded are
/// omitted with a warning, as drawing pictures are.
pub(super) fn object_preview_images(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    sheet_xml: &str,
    sheet_rels_xml: &str,
    sheet_dir: &str,
    warnings: &mut Vec<crate::error::ConvertWarning>,
) -> Vec<RawImageAnchor> {
    let previews = parse_sheet_object_previews(sheet_xml);
    let sheet_targets = parse_rels_targets(sheet_rels_xml);
    let mut result: Vec<RawImageAnchor> = Vec::new();
    let mut covered: HashSet<String> = HashSet::new();
    for preview in previews {
        if let Some(shape_id) = preview.shape_id {
            covered.insert(shape_id);
        }
        let Some(target) = sheet_targets.get(&preview.rid) else {
            continue;
        };
        let media_path = resolve_relative_xl_path(sheet_dir, target);
        if let Some(image) = preview_image(archive, &media_path, preview.geometry, warnings) {
            result.push(image);
        }
    }

    // Objects older than Office 2010 name their picture only in the VML
    // part; a shape an `objectPr`/`controlPr` already printed is skipped.
    if let Some(vml) = legacy_vml(archive, sheet_xml, &sheet_targets, sheet_dir) {
        for shape in parse_vml_shapes(&vml.xml) {
            let VmlShape {
                spid,
                kind: VmlKind::Picture { rid, .. },
                geometry,
                ..
            } = shape
            else {
                continue;
            };
            if spid.as_ref().is_some_and(|spid| covered.contains(spid)) {
                continue;
            }
            let Some(target) = vml.targets.get(&rid) else {
                continue;
            };
            let media_path = resolve_relative_xl_path(&vml.dir, target);
            if let Some(image) = preview_image(archive, &media_path, geometry, warnings) {
                result.push(image);
            }
        }
    }
    result
}

/// The labels of legacy form controls (check boxes, option buttons, group
/// boxes, buttons and labels) that exist only in the sheet's VML part.
///
/// Excel 2010 and later also write a drawing twin for each control, an
/// `xdr:sp` naming the VML shape in `a14:compatExt spid`, and the text-box
/// path prints the label from it. A control without that twin keeps its
/// label in the VML `<v:textbox>` alone, which Excel still prints. A check
/// box's or option button's label always comes from here, carrying its
/// `spid` so the caller drops the twin's.
pub(super) fn vml_control_label_text_boxes(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    sheet_xml: &str,
    sheet_rels_xml: &str,
    sheet_dir: &str,
) -> Vec<RawTextBoxAnchor> {
    let sheet_targets = parse_rels_targets(sheet_rels_xml);
    let Some(vml) = legacy_vml(archive, sheet_xml, &sheet_targets, sheet_dir) else {
        return Vec::new();
    };
    let drawings: Vec<String> = sheet_drawing_targets(sheet_xml, sheet_rels_xml)
        .iter()
        .map(|target| read_zip_entry_string(archive, &resolve_relative_xl_path(sheet_dir, target)))
        .collect();
    let has_twin = |spid: &str| {
        let marker = format!("spid=\"_x0000_s{spid}\"");
        drawings.iter().any(|xml| xml.contains(&marker))
    };
    let shapes: Vec<VmlShape> = parse_vml_shapes(&vml.xml);
    let dialog_sheet: bool = holds_a_dialog(&shapes);
    let mut result: Vec<RawTextBoxAnchor> = Vec::new();
    for shape in shapes {
        let (mut paragraphs, mark, button) = match shape.kind {
            VmlKind::ControlLabel {
                paragraphs,
                mark,
                button,
            } => (paragraphs, mark, button),
            VmlKind::Dialog { caption, height_pt } => {
                result.extend(dialog_boxes(&shape.geometry, caption, height_pt));
                continue;
            }
            _ => continue,
        };
        // A dialog sheet's push button prints its face under its label.
        let face: bool = button && dialog_sheet;
        // A check box's or option button's label prints after its mark,
        // placed by the control's own alignment, whether or not the control
        // has a drawing twin, whose box takes no account of the mark.
        if (mark.is_none() && shape.spid.as_deref().is_some_and(has_twin))
            || (paragraphs.is_empty() && !face)
        {
            continue;
        }
        for paragraph in &mut paragraphs {
            paragraph
                .style
                .alignment
                .get_or_insert(crate::ir::Alignment::Left);
        }
        result.push(RawTextBoxAnchor {
            geometry: shape.geometry,
            paragraphs,
            fill: face.then_some(crate::ir::Color::new(255, 255, 255)),
            border: face.then(|| black_stroke(BUTTON_FACE_EDGE_PT)),
            vertical_center: true,
            body: None,
            shape_geometry: face.then(|| ShapeGeometry {
                preset: "roundRect".to_string(),
                adjust: vec![BUTTON_FACE_CORNER_ADJUST],
                rotation_deg: 0.0,
                flip_h: false,
                flip_v: false,
            }),
            frame: None,
            // The label of a check box or option button starts after its
            // mark (Windows Excel).
            control_label_inset_pt: Some(if mark.is_some() {
                CONTROL_LABEL_AFTER_MARK_PT
            } else {
                0.0
            }),
            text_rotation_deg: None,
            control_spid: shape.spid.clone().filter(|_| mark.is_some()),
            diagram: None,
        });
    }
    result
}

/// How far in from a check box's or option button's left edge Windows Excel
/// draws its mark, the mark's side, and where the label starts, in points.
const CONTROL_MARK_LEFT_PT: f64 = 4.0;
const CONTROL_MARK_SIZE_PT: f64 = 7.7;
const CONTROL_LABEL_AFTER_MARK_PT: f64 = 15.5;

/// The marks of a sheet's legacy check boxes and option buttons, which
/// Excel draws itself: a square box, ticked when the control is checked, or
/// a round button with a dot. Every such control in the VML part has one,
/// whether or not a drawing twin carries its label.
pub(super) fn vml_control_marks(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    sheet_xml: &str,
    sheet_rels_xml: &str,
    sheet_dir: &str,
) -> Vec<RawLineAnchor> {
    let sheet_targets = parse_rels_targets(sheet_rels_xml);
    let Some(vml) = legacy_vml(archive, sheet_xml, &sheet_targets, sheet_dir) else {
        return Vec::new();
    };
    let ole_shapes: HashSet<String> = printed_ole_shape_ids(sheet_xml);
    // The frame goes round the preview where it prints: at the `objectPr`
    // anchor, which can differ from the VML shape's own.
    let preview_anchors: HashMap<String, ImageAnchorGeometry> =
        parse_sheet_object_previews(sheet_xml)
            .into_iter()
            .filter_map(|preview| Some((preview.shape_id?, preview.geometry)))
            .collect();
    let mut result: Vec<RawLineAnchor> = Vec::new();
    for shape in parse_vml_shapes(&vml.xml) {
        let mark = match shape.kind {
            VmlKind::ControlLabel {
                mark: Some(mark), ..
            } => mark,
            // An OLE object whose shape is stroked prints framed: Windows
            // Excel draws the 0.75pt black outline the shape asks for round
            // the preview, centred on the anchor's edge.
            VmlKind::Picture {
                stroke: Some(stroke),
                ..
            } if shape
                .spid
                .as_ref()
                .is_some_and(|spid| ole_shapes.contains(spid)) =>
            {
                let geometry = shape
                    .spid
                    .as_ref()
                    .and_then(|spid| preview_anchors.get(spid))
                    .cloned()
                    .unwrap_or_else(|| shape.geometry.clone());
                result.push(RawLineAnchor {
                    geometry,
                    stroke: stroke.clone(),
                    flip_h: false,
                    flip_v: false,
                    shape: Some(crate::ir::Shape {
                        kind: crate::ir::ShapeKind::Rectangle,
                        fill: None,
                        gradient_fill: None,
                        pattern_fill: None,
                        stroke: Some(stroke),
                        rotation_deg: None,
                        opacity: None,
                        stroke_opacity: None,
                        stroke_gradient: None,
                        shadow: None,
                    }),
                    control_mark: None,
                    diagram: None,
                });
                continue;
            }
            _ => continue,
        };
        for (shape_part, left_pt, size_pt) in control_mark_shapes(mark) {
            result.push(RawLineAnchor {
                geometry: shape.geometry.clone(),
                stroke: shape_part.stroke.clone().unwrap_or(crate::ir::BorderSide {
                    width: 0.0,
                    color: crate::ir::Color::new(0, 0, 0),
                    style: crate::ir::BorderLineStyle::None,
                    cap: crate::ir::LineCap::default(),
                    join: crate::ir::LineJoin::default(),
                }),
                flip_h: false,
                flip_v: false,
                shape: Some(shape_part),
                control_mark: Some(ControlMarkPlace { left_pt, size_pt }),
                diagram: None,
            });
        }
    }
    result
}

/// How far down a dialog's frame its title bar and the rule under it run,
/// in points of the dialog's own height: Windows Excel's export of a dialog
/// sheet paints the bar 11.3pt and the 0.96pt rule under it at a print
/// scale of 96%.
const DIALOG_TITLE_BAR_PT: f64 = 11.77;
const DIALOG_TITLE_RULE_PT: f64 = 1.0;
/// Where a dialog's caption starts in its title bar, and the inset every
/// sheet text box's text keeps from its box.
const DIALOG_CAPTION_INSET_PT: f64 = 1.3;
const SHEET_TEXT_BOX_INSET_PT: f64 = 4.0;
/// The black edge of a dialog's window.
const DIALOG_EDGE_PT: f64 = 0.96;
/// A dialog sheet's push button face: a hairline edge, and corners of 4.9pt
/// on a 15.1pt box (`roundRect`'s adjust, in 100000ths of the short side).
const BUTTON_FACE_EDGE_PT: f64 = 0.14;
const BUTTON_FACE_CORNER_ADJUST: f64 = 32_500.0;

/// Whether a VML part holds a dialog frame, which only a dialog sheet's does.
fn holds_a_dialog(shapes: &[VmlShape]) -> bool {
    shapes
        .iter()
        .any(|shape| matches!(shape.kind, VmlKind::Dialog { .. }))
}

fn black_stroke(width: f64) -> crate::ir::BorderSide {
    crate::ir::BorderSide {
        width,
        color: crate::ir::Color::new(0, 0, 0),
        style: crate::ir::BorderLineStyle::Solid,
        cap: crate::ir::LineCap::default(),
        join: crate::ir::LineJoin::default(),
    }
}

/// What Windows Excel prints for a dialog sheet's dialog, under its
/// controls: a light grey window framed in black, and across its top a
/// blue-grey title bar with the caption at its left and a black rule under
/// it (Excel's export of a dialog sheet). They are text boxes so that the
/// controls' labels print over them. The bar takes its share of the
/// dialog's height (`height_pt`, from the shape's style); without one only
/// the window prints.
fn dialog_boxes(
    geometry: &ImageAnchorGeometry,
    mut caption: Vec<crate::ir::Paragraph>,
    height_pt: Option<f64>,
) -> Vec<RawTextBoxAnchor> {
    for paragraph in &mut caption {
        paragraph.style.alignment = Some(crate::ir::Alignment::Left);
    }
    let plain = |fill: crate::ir::Color, frame: Option<(f64, f64, f64, f64)>| RawTextBoxAnchor {
        geometry: geometry.clone(),
        paragraphs: Vec::new(),
        fill: Some(fill),
        border: None,
        vertical_center: true,
        body: None,
        shape_geometry: None,
        frame,
        control_label_inset_pt: Some(0.0),
        text_rotation_deg: None,
        control_spid: None,
        diagram: None,
    };
    let mut boxes = vec![RawTextBoxAnchor {
        border: Some(black_stroke(DIALOG_EDGE_PT)),
        ..plain(crate::ir::Color::new(240, 240, 240), None)
    }];
    if let Some(height_pt) = height_pt.filter(|height| *height > DIALOG_TITLE_BAR_PT) {
        let bar: f64 = DIALOG_TITLE_BAR_PT / height_pt;
        let rule: f64 = DIALOG_TITLE_RULE_PT / height_pt;
        boxes.push(plain(
            crate::ir::Color::new(191, 205, 219),
            Some((0.0, 0.0, 1.0, bar)),
        ));
        boxes.push(plain(
            crate::ir::Color::new(0, 0, 0),
            Some((0.0, bar, 1.0, rule)),
        ));
        // The caption starts 1.3pt into the bar, inside a text box's 4pt
        // inset.
        boxes.push(RawTextBoxAnchor {
            paragraphs: caption,
            fill: None,
            control_label_inset_pt: Some(DIALOG_CAPTION_INSET_PT - SHEET_TEXT_BOX_INSET_PT),
            ..plain(crate::ir::Color::new(0, 0, 0), Some((0.0, 0.0, 1.0, bar)))
        });
    }
    boxes
}

/// The shapes of a control's mark, each with its square's left inset and
/// side in points.
fn control_mark_shapes(mark: ControlMark) -> Vec<(crate::ir::Shape, f64, f64)> {
    use crate::ir::{
        ArrowHead, BorderLineStyle, BorderSide, Color, LineCap, LineJoin, Shape, ShapeKind,
    };
    let outline = BorderSide {
        width: 0.5,
        color: Color::new(69, 69, 69),
        style: BorderLineStyle::Solid,
        cap: LineCap::default(),
        join: LineJoin::default(),
    };
    let shape = |kind: ShapeKind, fill: Option<Color>, stroke: Option<BorderSide>| Shape {
        kind,
        fill,
        gradient_fill: None,
        pattern_fill: None,
        stroke,
        rotation_deg: None,
        opacity: None,
        stroke_opacity: None,
        stroke_gradient: None,
        shadow: None,
    };
    let white = Some(Color::new(255, 255, 255));
    let (left, size) = (CONTROL_MARK_LEFT_PT, CONTROL_MARK_SIZE_PT);
    let mut parts = Vec::new();
    match mark {
        ControlMark::CheckBox { checked } => {
            parts.push((
                shape(ShapeKind::Rectangle, white, Some(outline.clone())),
                left,
                size,
            ));
            if checked {
                let tick: Vec<(f64, f64)> = [(0.25, 0.52), (0.42, 0.7), (0.76, 0.3)]
                    .iter()
                    .map(|(x, y)| (x * size, y * size))
                    .collect();
                parts.push((
                    shape(
                        ShapeKind::Polyline {
                            points: tick,
                            head_end: ArrowHead::None,
                            tail_end: ArrowHead::None,
                        },
                        None,
                        Some(BorderSide {
                            width: 0.6,
                            color: Color::new(0, 0, 0),
                            ..outline.clone()
                        }),
                    ),
                    left,
                    size,
                ));
            }
        }
        ControlMark::OptionButton { checked } => {
            parts.push((
                shape(ShapeKind::Ellipse, white, Some(outline.clone())),
                left,
                size,
            ));
            if checked {
                let dot = size * 0.45;
                parts.push((
                    shape(ShapeKind::Ellipse, Some(Color::new(0, 0, 0)), None),
                    left + (size - dot) / 2.0,
                    dot,
                ));
            }
        }
    }
    parts
}

/// A sheet's legacy VML part: its XML, folder and relationship targets.
struct LegacyVml {
    xml: String,
    dir: String,
    targets: HashMap<String, String>,
}

fn legacy_vml(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    sheet_xml: &str,
    sheet_targets: &HashMap<String, String>,
    sheet_dir: &str,
) -> Option<LegacyVml> {
    let rid = legacy_drawing_rid(sheet_xml)?;
    let path = resolve_relative_xl_path(sheet_dir, sheet_targets.get(&rid)?);
    let xml = read_zip_entry_string(archive, &path);
    if xml.is_empty() {
        return None;
    }
    let (dir, file) = path.rsplit_once('/').unwrap_or(("xl/drawings", &path));
    let rels = read_zip_entry_string(archive, &format!("{dir}/_rels/{file}.rels"));
    Some(LegacyVml {
        xml,
        dir: dir.to_string(),
        targets: parse_rels_targets(&rels),
    })
}

/// The relationship id of a sheet's `<legacyDrawing>` (not `legacyDrawingHF`,
/// the header/footer pictures).
fn legacy_drawing_rid(sheet_xml: &str) -> Option<String> {
    let mut reader = quick_xml::Reader::from_str(sheet_xml);
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(ref e))
            | Ok(quick_xml::events::Event::Empty(ref e))
                if e.local_name().as_ref() == b"legacyDrawing" =>
            {
                return xml_util::get_attr_str(e, b"id");
            }
            Ok(quick_xml::events::Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

const EMU_PER_PX: i64 = 9525;

/// A printable VML shape of a legacy drawing.
struct VmlShape {
    /// The number of `_x0000_sNNNN`, which an object's `shapeId` and a drawing
    /// twin's `a14:compatExt spid` refer to.
    spid: Option<String>,
    kind: VmlKind,
    geometry: ImageAnchorGeometry,
}

enum VmlKind {
    /// `ObjectType="Pict"`: an OLE object's or ActiveX control's preview.
    Picture {
        rid: String,
        /// The outline the shape says it is drawn with (`stroked="t"`), for
        /// the frame Excel prints round an OLE object.
        stroke: Option<crate::ir::BorderSide>,
    },
    /// `ObjectType="Dialog"`: a dialog sheet's dialog frame, with its caption.
    Dialog {
        caption: Vec<crate::ir::Paragraph>,
        /// The dialog's height in points, from the shape's style.
        height_pt: Option<f64>,
    },
    /// A form control with label text.
    ControlLabel {
        paragraphs: Vec<crate::ir::Paragraph>,
        /// A check box's or option button's mark, which its label follows.
        mark: Option<ControlMark>,
        /// `ObjectType="Button"`: a push button, whose face Excel draws on a
        /// dialog sheet.
        button: bool,
    },
}

/// The mark Excel draws for a check box or an option button.
#[derive(Debug, Clone, Copy, PartialEq)]
enum ControlMark {
    CheckBox { checked: bool },
    OptionButton { checked: bool },
}

/// Read the pictures and form-control labels of a legacy VML drawing.
///
/// Excel's VML is HTML-flavoured and not always well-formed XML (`<br>` is
/// left open inside text boxes), so the shapes are cut out by their tags
/// rather than with an XML reader. A shape marked `<x:PrintObject>False`,
/// one hidden by its style, and one without an `x:Anchor` are left out.
fn parse_vml_shapes(vml: &str) -> Vec<VmlShape> {
    let mut result: Vec<VmlShape> = Vec::new();
    let mut pos = 0;
    while let Some(found) = vml[pos..].find("<v:shape ") {
        let start = pos + found;
        let Some(end) = vml[start..].find("</v:shape>").map(|k| start + k) else {
            break;
        };
        pos = end + "</v:shape>".len();
        let block = &vml[start..end];
        let Some(tag_end) = block.find('>') else {
            continue;
        };
        let tag = &block[..tag_end];
        let Some(object_type) = attribute(block, "ObjectType") else {
            continue;
        };
        if element_text(block, "x:PrintObject")
            .is_some_and(|value| value.eq_ignore_ascii_case("false"))
            || attribute(tag, "style").is_some_and(|style| {
                style
                    .replace(' ', "")
                    .to_ascii_lowercase()
                    .contains("visibility:hidden")
            })
        {
            continue;
        }
        let Some(geometry) = element_text(block, "x:Anchor").and_then(|anchor| vml_anchor(&anchor))
        else {
            continue;
        };
        let spid = attribute(tag, "o:spid")
            .or_else(|| attribute(tag, "id"))
            .and_then(|id| id.rsplit_once("_s").map(|(_, number)| number.to_string()))
            .filter(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()));
        let kind = match object_type.as_str() {
            "Pict" => {
                let Some(rid) = block.find("<v:imagedata ").and_then(|i| {
                    let image_tag = &block[i..i + block[i..].find('>').unwrap_or(0)];
                    attribute(image_tag, "o:relid").or_else(|| attribute(image_tag, "r:id"))
                }) else {
                    continue;
                };
                VmlKind::Picture {
                    rid,
                    stroke: vml_stroke(tag, block),
                }
            }
            "Dialog" => VmlKind::Dialog {
                caption: textbox_paragraphs(block),
                height_pt: attribute(tag, "style").and_then(|style| {
                    style.split(';').find_map(|declaration| {
                        let (name, value) = declaration.split_once(':')?;
                        (name.trim() == "height").then(|| vml_length_pt(value))?
                    })
                }),
            },
            "Checkbox" | "Radio" | "Button" | "GBox" | "Label" => {
                // `x:Checked` is 1 when ticked (2 is a check box's mixed state).
                let checked = element_text(block, "x:Checked")
                    .is_some_and(|value| value != "0" && !value.is_empty());
                // `x:TextHAlign` places the label across the control.
                let alignment = match element_text(block, "x:TextHAlign").as_deref() {
                    Some("Center") => Some(crate::ir::Alignment::Center),
                    Some("Right") => Some(crate::ir::Alignment::Right),
                    Some("Justify" | "Distributed") => Some(crate::ir::Alignment::Justify),
                    _ => None,
                };
                let mut paragraphs = textbox_paragraphs(block);
                for paragraph in &mut paragraphs {
                    paragraph.style.alignment = alignment.or(paragraph.style.alignment);
                }
                VmlKind::ControlLabel {
                    paragraphs,
                    mark: match object_type.as_str() {
                        "Checkbox" => Some(ControlMark::CheckBox { checked }),
                        "Radio" => Some(ControlMark::OptionButton { checked }),
                        _ => None,
                    },
                    button: object_type == "Button",
                }
            }
            _ => continue,
        };
        result.push(VmlShape {
            spid,
            kind,
            geometry,
        });
    }
    result
}

/// The outline a VML shape is drawn with when it says it is stroked
/// (`stroked="t"`; a picture shape's type leaves it unstroked otherwise):
/// `strokeweight` or `<v:stroke weight>`, 0.75pt by default, in
/// `strokecolor` when that is a `#rrggbb` colour and black otherwise, as
/// the system `windowText` Excel writes prints.
fn vml_stroke(tag: &str, block: &str) -> Option<crate::ir::BorderSide> {
    if !attribute(tag, "stroked").is_some_and(|value| matches!(value.as_str(), "t" | "true")) {
        return None;
    }
    let stroke_tag: Option<&str> = block
        .find("<v:stroke ")
        .map(|i| &block[i..i + block[i..].find('>').unwrap_or(0)]);
    let width: f64 = attribute(tag, "strokeweight")
        .or_else(|| stroke_tag.and_then(|stroke| attribute(stroke, "weight")))
        .and_then(|weight| vml_length_pt(&weight))
        .filter(|weight| *weight > 0.0)
        .unwrap_or(0.75);
    let color: crate::ir::Color = attribute(tag, "strokecolor")
        .or_else(|| stroke_tag.and_then(|stroke| attribute(stroke, "color")))
        .and_then(|color| {
            let hex = color.trim().strip_prefix('#')?.get(..6)?;
            let value = u32::from_str_radix(hex, 16).ok()?;
            Some(crate::ir::Color::new(
                (value >> 16) as u8,
                (value >> 8) as u8,
                value as u8,
            ))
        })
        .unwrap_or(crate::ir::Color::new(0, 0, 0));
    Some(crate::ir::BorderSide {
        width,
        color,
        style: crate::ir::BorderLineStyle::Solid,
        cap: crate::ir::LineCap::default(),
        join: crate::ir::LineJoin::default(),
    })
}

/// A VML length in points: `pt`, `px` (0.75pt), `in`, or a bare number of
/// points.
fn vml_length_pt(value: &str) -> Option<f64> {
    let value = value.trim();
    let (number, factor) = if let Some(number) = value.strip_suffix("pt") {
        (number, 1.0)
    } else if let Some(number) = value.strip_suffix("px") {
        (number, 0.75)
    } else if let Some(number) = value.strip_suffix("in") {
        (number, 72.0)
    } else {
        (value, 1.0)
    };
    number.trim().parse::<f64>().ok().map(|n| n * factor)
}

/// The `shapeId`s of a sheet's OLE objects that print: every `<oleObject>`
/// but one whose `<objectPr print="0">` says it does not.
fn printed_ole_shape_ids(sheet_xml: &str) -> HashSet<String> {
    let (mut ids, unprinted) = ole_shape_ids(sheet_xml);
    ids.retain(|id| !unprinted.contains(id));
    ids
}

/// Drop the drawing twins of a sheet's OLE objects from its text boxes.
///
/// Excel 2010 and later write each OLE object a hidden `xdr:sp` twin in
/// the drawing, filled white and outlined, naming the object's VML shape in
/// `a14:compatExt spid`. The object prints as its preview picture, from
/// `objectPr`, and the twin never prints; kept as a form control's twin is,
/// its white box covered the preview.
pub(super) fn drop_ole_object_twins(sheet_xml: &str, boxes: &mut Vec<RawTextBoxAnchor>) {
    let (ids, _) = ole_shape_ids(sheet_xml);
    if ids.is_empty() {
        return;
    }
    boxes.retain(|text_box| {
        text_box
            .control_spid
            .as_ref()
            .is_none_or(|spid| !ids.contains(spid))
    });
}

/// Every `<oleObject>` `shapeId` of a sheet, and those an `<objectPr
/// print="0">` marks unprinted.
fn ole_shape_ids(sheet_xml: &str) -> (HashSet<String>, HashSet<String>) {
    use quick_xml::events::Event;
    let mut result: HashSet<String> = HashSet::new();
    let mut unprinted: HashSet<String> = HashSet::new();
    let mut current: Option<String> = None;
    let mut reader = quick_xml::Reader::from_str(sheet_xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"oleObject" => {
                    current = xml_util::get_attr_str(e, b"shapeId");
                    if let Some(id) = &current {
                        result.insert(id.clone());
                    }
                }
                b"objectPr"
                    if xml_util::get_attr_str(e, b"print")
                        .is_some_and(|value| matches!(value.as_str(), "0" | "false")) =>
                {
                    if let Some(id) = &current {
                        unprinted.insert(id.clone());
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    // The `mc:Fallback` copy of an object repeats its `shapeId` without the
    // `objectPr`, so an object marked unprinted stays so.
    (result, unprinted)
}

/// `x:Anchor`: left column, left offset, top row, top offset, right column,
/// right offset, bottom row, bottom offset, with offsets in pixels.
fn vml_anchor(anchor: &str) -> Option<ImageAnchorGeometry> {
    let n: Vec<i64> = anchor
        .split(',')
        .map(|value| value.trim().parse::<i64>())
        .collect::<Result<_, _>>()
        .ok()?;
    let [
        col,
        col_off,
        row,
        row_off,
        to_col,
        to_col_off,
        to_row,
        to_row_off,
    ] = n[..]
    else {
        return None;
    };
    let index = |value: i64| value.max(0) as u32;
    Some(ImageAnchorGeometry {
        from_col: index(col),
        from_col_off_emu: col_off * EMU_PER_PX,
        from_row: index(row),
        from_row_off_emu: row_off * EMU_PER_PX,
        to: Some((
            index(to_col),
            to_col_off * EMU_PER_PX,
            index(to_row),
            to_row_off * EMU_PER_PX,
        )),
        ext_emu: None,
        absolute: false,
    })
}

/// The value of the first `name="…"` (or `name='…'`) attribute in `text`.
fn attribute(text: &str, name: &str) -> Option<String> {
    let mut search = 0;
    while let Some(found) = text[search..].find(name) {
        let start = search + found;
        search = start + name.len();
        let preceded = start == 0
            || text[..start]
                .chars()
                .next_back()
                .is_some_and(char::is_whitespace);
        let rest = &text[search..];
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        if !preceded {
            continue;
        }
        let quote = rest.chars().next()?;
        if quote != '"' && quote != '\'' {
            continue;
        }
        let value = &rest[1..];
        let close = value.find(quote)?;
        return Some(decode_entities(&value[..close]));
    }
    None
}

/// The trimmed text of the first `<name>…</name>` element in `block`.
fn element_text(block: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let start = block.find(&open)? + open.len();
    let end = block[start..].find('<')? + start;
    Some(block[start..end].trim().to_string())
}

/// The lines of a VML `<v:textbox>`, one paragraph each, with the first
/// `<font>`'s face and size (in twentieths of a point).
fn textbox_paragraphs(block: &str) -> Vec<crate::ir::Paragraph> {
    let Some(open) = block.find("<v:textbox") else {
        return Vec::new();
    };
    let Some(body_start) = block[open..].find('>').map(|k| open + k + 1) else {
        return Vec::new();
    };
    let body_end = block[body_start..]
        .find("</v:textbox>")
        .map_or(block.len(), |k| body_start + k);
    let body = &block[body_start..body_end];

    let mut style = crate::ir::TextStyle::default();
    if let Some(font) = body.find("<font ") {
        let font_tag = &body[font..font + body[font..].find('>').unwrap_or(0)];
        style.font_family = attribute(font_tag, "face");
        style.font_size = attribute(font_tag, "size")
            .and_then(|size| size.parse::<f64>().ok())
            .filter(|size| *size > 0.0)
            .map(|size| size / 20.0);
    }

    // Excel writes the label's HTML across source lines: a line feed in the
    // text is white space, as in HTML, and only `<br>`, `<div>` and `<p>`
    // break the line.
    let push_text = |text: &mut String, source: &str| {
        text.extend(
            source
                .chars()
                .map(|c| if c.is_whitespace() { ' ' } else { c }),
        );
    };
    let mut text = String::new();
    let mut rest = body;
    while let Some(lt) = rest.find('<') {
        push_text(&mut text, &rest[..lt]);
        let Some(gt) = rest[lt..].find('>') else {
            rest = "";
            break;
        };
        let tag = rest[lt + 1..lt + gt]
            .trim_start_matches('/')
            .to_ascii_lowercase();
        let name = tag
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        if matches!(name, "br" | "div" | "p") {
            text.push('\n');
        }
        rest = &rest[lt + gt + 1..];
    }
    push_text(&mut text, rest);

    decode_entities(&text)
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .map(|line| crate::ir::Paragraph {
            style: crate::ir::ParagraphStyle::default(),
            runs: vec![crate::ir::Run {
                text: line,
                style: style.clone(),
                href: None,
                footnote: None,
                inline_box: None,
            }],
        })
        .collect()
}

fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let Some(semi) = rest.find(';').filter(|semi| *semi <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..semi];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn preview_image(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    media_path: &str,
    geometry: ImageAnchorGeometry,
    warnings: &mut Vec<crate::error::ConvertWarning>,
) -> Option<RawImageAnchor> {
    let bytes = read_zip_entry_bytes(archive, media_path)?;
    let Some((data, format)) = decode_media(media_path, bytes) else {
        warnings.push(crate::error::ConvertWarning::UnsupportedElement {
            format: "XLSX".to_string(),
            element: format!("object preview omitted: {media_path}"),
        });
        return None;
    };
    Some(RawImageAnchor {
        from_row: geometry.from_row,
        from_col: geometry.from_col,
        from_col_off_emu: geometry.from_col_off_emu,
        from_row_off_emu: geometry.from_row_off_emu,
        to: geometry.to,
        ext_emu: geometry.ext_emu,
        absolute: geometry.absolute,
        data: data.into(),
        format,
        turn: Default::default(),
        icon_pt: None,
        crop: None,
        fills_cell: false,
    })
}

#[cfg(test)]
#[path = "xlsx_objects_tests.rs"]
pub(super) mod tests;
