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
    /// Sheet relationship id of the preview picture.
    pub(super) rid: String,
    pub(super) geometry: ImageAnchorGeometry,
}

/// An object being read: what its start tag and `objectPr`/`controlPr` say.
#[derive(Default)]
struct Pending {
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
                            rid,
                            geometry: ImageAnchorGeometry {
                                from_col: from.0,
                                from_col_off_emu: from.1,
                                from_row: from.2,
                                from_row_off_emu: from.3,
                                to: object.to,
                                ext_emu: None,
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
    if previews.is_empty() {
        return Vec::new();
    }
    let sheet_targets = parse_rels_targets(sheet_rels_xml);
    let mut result: Vec<RawImageAnchor> = Vec::new();
    for preview in previews {
        let Some(target) = sheet_targets.get(&preview.rid) else {
            continue;
        };
        let media_path = resolve_relative_xl_path(sheet_dir, target);
        if let Some(image) = preview_image(archive, &media_path, preview.geometry, warnings) {
            result.push(image);
        }
    }
    result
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
        data,
        format,
    })
}

#[cfg(test)]
#[path = "xlsx_objects_tests.rs"]
mod tests;
