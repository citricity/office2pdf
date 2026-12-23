//! Header and footer pictures (`&G`).
//!
//! Excel keeps the picture a header or footer section prints in the sheet's
//! `<legacyDrawingHF>` VML part: one `v:shape` per section, named by its `id`
//! (`LH`, `CH`, `RH` for the header's left, centre and right section, `LF`,
//! `CF`, `RF` for the footer's, each followed by `FIRST` or `EVEN` for the
//! first-page and even-page variants), whose `v:imagedata o:relid` names the
//! picture and whose `style` gives its printed size.

use std::collections::HashMap;
use std::io::Cursor;

use super::xlsx_drawing::{
    decode_media, parse_rels_targets, parse_workbook_sheet_rids, read_zip_entry_bytes,
    read_zip_entry_string, resolve_relative_xl_path, sheet_part_dir, sheet_part_path,
    sheet_rels_path,
};
use crate::ir::ImageData;
use crate::parser::xml_util;

/// The pictures of one sheet's header and footer sections, by VML shape id
/// (`CH`, `LFFIRST`, …).
pub(super) type SheetHfPictures = HashMap<String, ImageData>;

/// Which header or footer story a section picture belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum HfStory {
    Header,
    Footer,
}

/// Which page variant a header or footer story serves.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum HfVariant {
    Odd,
    Even,
    First,
}

/// The left, centre and right pictures of one story.
pub(super) fn story_pictures(
    pictures: Option<&SheetHfPictures>,
    story: HfStory,
    variant: HfVariant,
) -> [Option<&ImageData>; 3] {
    let story_letter: char = match story {
        HfStory::Header => 'H',
        HfStory::Footer => 'F',
    };
    let suffix: &str = match variant {
        HfVariant::Odd => "",
        HfVariant::Even => "EVEN",
        HfVariant::First => "FIRST",
    };
    ['L', 'C', 'R'].map(|section| {
        pictures.and_then(|pictures| pictures.get(&format!("{section}{story_letter}{suffix}")))
    })
}

/// Every worksheet's header and footer pictures, by sheet name. Sheets with
/// none are left out.
pub(super) fn extract_header_footer_pictures(data: &[u8]) -> HashMap<String, SheetHfPictures> {
    let Ok(mut archive) = crate::parser::open_zip(data) else {
        return HashMap::new();
    };
    let workbook_xml = read_zip_entry_string(&mut archive, "xl/workbook.xml");
    let workbook_rels_xml = read_zip_entry_string(&mut archive, "xl/_rels/workbook.xml.rels");
    let rid_to_target = parse_rels_targets(&workbook_rels_xml);

    let mut result: HashMap<String, SheetHfPictures> = HashMap::new();
    for (sheet_name, sheet_rid) in parse_workbook_sheet_rids(&workbook_xml) {
        let Some(sheet_target) = rid_to_target.get(&sheet_rid) else {
            continue;
        };
        let sheet_xml = read_zip_entry_string(&mut archive, &sheet_part_path(sheet_target));
        let Some(vml_rid) = legacy_drawing_hf_rid(&sheet_xml) else {
            continue;
        };
        let sheet_rels = parse_rels_targets(&read_zip_entry_string(
            &mut archive,
            &sheet_rels_path(sheet_target),
        ));
        let Some(vml_target) = sheet_rels.get(&vml_rid) else {
            continue;
        };
        let vml_path = resolve_relative_xl_path(&sheet_part_dir(sheet_target), vml_target);
        let pictures = read_vml_pictures(&mut archive, &vml_path);
        if !pictures.is_empty() {
            result.insert(sheet_name, pictures);
        }
    }
    result
}

/// The relationship id of a sheet's `<legacyDrawingHF>`.
fn legacy_drawing_hf_rid(sheet_xml: &str) -> Option<String> {
    let mut reader = quick_xml::Reader::from_str(sheet_xml);
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(ref e))
            | Ok(quick_xml::events::Event::Empty(ref e))
                if e.local_name().as_ref() == b"legacyDrawingHF" =>
            {
                return xml_util::get_attr_str(e, b"id");
            }
            Ok(quick_xml::events::Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// The pictures of a header/footer VML part, by shape id.
fn read_vml_pictures(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    vml_path: &str,
) -> SheetHfPictures {
    let vml = read_zip_entry_string(archive, vml_path);
    let (vml_dir, vml_file) = vml_path.rsplit_once('/').unwrap_or(("", vml_path));
    let rels = parse_rels_targets(&read_zip_entry_string(
        archive,
        &format!("{vml_dir}/_rels/{vml_file}.rels"),
    ));

    let mut pictures = SheetHfPictures::new();
    for shape in parse_vml_picture_shapes(&vml) {
        let Some(target) = rels.get(&shape.rid) else {
            continue;
        };
        let media_path = resolve_relative_xl_path(vml_dir, target);
        let Some(bytes) = read_zip_entry_bytes(archive, &media_path) else {
            continue;
        };
        let Some((data, format)) = decode_media(&media_path, bytes) else {
            continue;
        };
        pictures.insert(
            shape.id,
            ImageData {
                rotation_deg: None,
                flip_h: false,
                flip_v: false,
                data: data.into(),
                format,
                width: shape.width_pt,
                height: shape.height_pt,
                crop: None,
                stroke: None,
                alignment: None,
                stroke_outline: None,
                clip_shape: None,
                fill_rect: None,
                shadow: None,
                paragraph_spacing: None,
                paragraph_indent: None,
            },
        );
    }
    pictures
}

/// One `v:shape` that carries a picture.
#[derive(Debug, PartialEq)]
struct VmlPictureShape {
    id: String,
    rid: String,
    width_pt: Option<f64>,
    height_pt: Option<f64>,
}

/// The `v:shape`s of a VML part that hold a `v:imagedata` picture.
fn parse_vml_picture_shapes(vml: &str) -> Vec<VmlPictureShape> {
    let mut reader = quick_xml::Reader::from_str(vml);
    // VML parts are not always well-formed (`<br>` in text boxes).
    reader.config_mut().check_end_names = false;
    let mut shapes: Vec<VmlPictureShape> = Vec::new();
    let mut open: Option<(String, Option<f64>, Option<f64>)> = None;
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(ref e)) if e.local_name().as_ref() == b"shape" => {
                open = xml_util::get_attr_str(e, b"id").map(|id| {
                    let style: String = xml_util::get_attr_str(e, b"style").unwrap_or_default();
                    (
                        id,
                        vml_style_length_pt(&style, "width"),
                        vml_style_length_pt(&style, "height"),
                    )
                });
            }
            Ok(quick_xml::events::Event::End(ref e)) if e.local_name().as_ref() == b"shape" => {
                open = None;
            }
            Ok(quick_xml::events::Event::Start(ref e))
            | Ok(quick_xml::events::Event::Empty(ref e))
                if e.local_name().as_ref() == b"imagedata" =>
            {
                if let (Some((id, width_pt, height_pt)), Some(rid)) =
                    (open.take(), xml_util::get_attr_str(e, b"relid"))
                {
                    shapes.push(VmlPictureShape {
                        id,
                        rid,
                        width_pt,
                        height_pt,
                    });
                }
            }
            Ok(quick_xml::events::Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    shapes
}

/// A length from a VML `style` attribute (`width:72pt;height:1in`), in points.
fn vml_style_length_pt(style: &str, property: &str) -> Option<f64> {
    let value: &str = style.split(';').find_map(|declaration| {
        let (name, value) = declaration.split_once(':')?;
        (name.trim().eq_ignore_ascii_case(property)).then_some(value.trim())
    })?;
    let unit_start: usize = value
        .find(|ch: char| ch.is_ascii_alphabetic())
        .unwrap_or(value.len());
    let number: f64 = value[..unit_start].trim().parse().ok()?;
    let points_per_unit: f64 = match &value[unit_start..] {
        "pt" => 1.0,
        "in" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "pc" => 12.0,
        "" | "px" => 0.75,
        _ => return None,
    };
    Some(number * points_per_unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_shapes_are_read_with_their_size() {
        let vml = r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout><v:shape id="CH" o:spid="_x0000_s1025" type="#_x0000_t75" style='position:absolute;margin-left:0;margin-top:0;width:36pt;height:0.5in;z-index:1'><v:imagedata o:relid="rId1" o:title="pic"/><o:lock v:ext="edit" rotation="t"/></v:shape><v:shape id="RFEVEN" style="width:20px;height:10px"><v:imagedata o:relid="rId2"/></v:shape><v:shape id="LH" style="width:1pt"></v:shape></xml>"##;
        assert_eq!(
            parse_vml_picture_shapes(vml),
            vec![
                VmlPictureShape {
                    id: "CH".to_string(),
                    rid: "rId1".to_string(),
                    width_pt: Some(36.0),
                    height_pt: Some(36.0),
                },
                VmlPictureShape {
                    id: "RFEVEN".to_string(),
                    rid: "rId2".to_string(),
                    width_pt: Some(15.0),
                    height_pt: Some(7.5),
                },
            ]
        );
    }
}
