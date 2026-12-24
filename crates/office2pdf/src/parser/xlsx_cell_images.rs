//! Pictures placed in cells (Excel's "Place in Cell").
//!
//! Such a cell is stored as a `#VALUE!` error with a `vm` attribute, which
//! leads to its picture through `xl/metadata.xml`, the rich value parts and
//! their relationships. Excel prints the picture, never the error.

use std::collections::HashMap;
use std::io::Cursor;

use quick_xml::events::{BytesStart, Event};

use super::xlsx_drawing::{
    RawImageAnchor, decode_media, parse_rels_targets, parse_workbook_sheet_rids,
    read_zip_entry_bytes, read_zip_entry_string, resolve_relative_xl_path, sheet_part_path,
};
use crate::parser::xml_util::get_attr_str;

const RICH_DATA_DIR: &str = "xl/richData";
/// The key naming a stored picture in a rich value's structure.
const LOCAL_IMAGE_KEY: &str = "_rvRel:LocalImageIdentifier";

type Package<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

/// Call `visit` with each element opened in `xml`, under its local name.
fn each_element(xml: &str, mut visit: impl FnMut(&[u8], &BytesStart<'_>)) {
    let mut reader = quick_xml::Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => visit(e.local_name().as_ref(), e),
            Ok(Event::Eof) | Err(_) => return,
            _ => {}
        }
    }
}

fn number(element: &BytesStart<'_>, name: &[u8]) -> Option<usize> {
    get_attr_str(element, name)?.parse().ok()
}

/// The rich value each `vm` number stands for, from `xl/metadata.xml`; `vm`
/// counts from 1.
fn rich_value_indices(metadata_xml: &str) -> Vec<Option<usize>> {
    let mut rich_type: Option<usize> = None;
    let mut types: usize = 0;
    let mut in_rich_future = false;
    let mut in_values = false;
    let mut rich_blocks: Vec<usize> = Vec::new();
    let mut values: Vec<Option<(usize, usize)>> = Vec::new();
    each_element(metadata_xml, |name, e| match name {
        b"metadataType" => {
            types += 1;
            if get_attr_str(e, b"name").as_deref() == Some("XLRICHVALUE") {
                rich_type = Some(types);
            }
        }
        b"futureMetadata" => {
            in_rich_future = get_attr_str(e, b"name").as_deref() == Some("XLRICHVALUE");
        }
        b"cellMetadata" => in_values = false,
        b"valueMetadata" => in_values = true,
        b"rvb" if in_rich_future => rich_blocks.extend(number(e, b"i")),
        b"bk" if in_values => values.push(None),
        b"rc" if in_values => {
            if let Some(last) = values.last_mut() {
                *last = number(e, b"t").zip(number(e, b"v"));
            }
        }
        _ => {}
    });
    values
        .into_iter()
        .map(|value| {
            let (kind, block) = value?;
            (Some(kind) == rich_type)
                .then(|| rich_blocks.get(block).copied())
                .flatten()
        })
        .collect()
}

/// The relationship index of each rich value holding a stored picture.
fn picture_relations(values_xml: &str, structures_xml: &str) -> Vec<Option<usize>> {
    // Where each structure keeps its picture among a value's `<v>`s.
    let mut structures: Vec<(usize, Option<usize>)> = Vec::new();
    each_element(structures_xml, |name, e| match name {
        b"s" => structures.push((0, None)),
        b"k" => {
            if let Some((keys, picture)) = structures.last_mut() {
                if get_attr_str(e, b"n").as_deref() == Some(LOCAL_IMAGE_KEY) {
                    *picture = Some(*keys);
                }
                *keys += 1;
            }
        }
        _ => {}
    });

    let mut relations: Vec<Option<usize>> = Vec::new();
    let mut picture_at: Option<usize> = None;
    let mut values: usize = 0;
    let mut in_value = false;
    let mut reader = quick_xml::Reader::from_str(values_xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"rv" => {
                    relations.push(None);
                    values = 0;
                    picture_at = number(e, b"s")
                        .and_then(|structure| structures.get(structure))
                        .and_then(|(_, picture)| *picture);
                }
                b"v" => in_value = true,
                _ => {}
            },
            Ok(Event::Text(ref text)) if in_value && picture_at == Some(values) => {
                if let Some(last) = relations.last_mut() {
                    *last = std::str::from_utf8(text)
                        .ok()
                        .and_then(|value| value.trim().parse().ok());
                }
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"v" => {
                in_value = false;
                values += 1;
            }
            Ok(Event::Eof) | Err(_) => return relations,
            _ => {}
        }
    }
}

/// The picture part each `vm` number stands for, or `None` for a rich value
/// of another kind.
fn pictures_by_value_metadata(archive: &mut Package<'_>) -> Vec<Option<String>> {
    let relation_order_xml =
        read_zip_entry_string(archive, &format!("{RICH_DATA_DIR}/richValueRel.xml"));
    if relation_order_xml.is_empty() {
        return Vec::new();
    }
    let targets = parse_rels_targets(&read_zip_entry_string(
        archive,
        &format!("{RICH_DATA_DIR}/_rels/richValueRel.xml.rels"),
    ));
    let mut media: Vec<Option<String>> = Vec::new();
    each_element(&relation_order_xml, |name, e| {
        if name == b"rel" {
            media.push(
                get_attr_str(e, b"r:id")
                    .and_then(|id| targets.get(&id))
                    .map(|target| resolve_relative_xl_path(RICH_DATA_DIR, target)),
            );
        }
    });
    let relations = picture_relations(
        &read_zip_entry_string(archive, &format!("{RICH_DATA_DIR}/rdrichvalue.xml")),
        &read_zip_entry_string(
            archive,
            &format!("{RICH_DATA_DIR}/rdrichvaluestructure.xml"),
        ),
    );
    rich_value_indices(&read_zip_entry_string(archive, "xl/metadata.xml"))
        .into_iter()
        .map(|value| {
            let relation: usize = (*relations.get(value?)?)?;
            media.get(relation)?.clone()
        })
        .collect()
}

/// A cell holding a picture: its 1-based column and row, and the picture's
/// part.
struct PictureCell {
    col: u32,
    row: u32,
    media_path: String,
}

fn picture_cells(sheet_xml: &str, pictures: &[Option<String>]) -> Vec<PictureCell> {
    let mut cells: Vec<PictureCell> = Vec::new();
    each_element(sheet_xml, |name, e| {
        if name == b"c"
            && let Some(index) = number(e, b"vm").and_then(|vm| vm.checked_sub(1))
            && let Some(Some(media_path)) = pictures.get(index)
            && let Some((col, row)) =
                get_attr_str(e, b"r").and_then(|at| super::xlsx_cells::parse_cell_ref(&at))
            && col > 0
            && row > 0
        {
            cells.push(PictureCell {
                col,
                row,
                media_path: media_path.clone(),
            });
        }
    });
    cells
}

/// The picture cells of every sheet that has any, by sheet name.
fn picture_cells_by_sheet(archive: &mut Package<'_>) -> Vec<(String, Vec<PictureCell>)> {
    let pictures = pictures_by_value_metadata(archive);
    if pictures.iter().all(Option::is_none) {
        return Vec::new();
    }
    let sheets = parse_workbook_sheet_rids(&read_zip_entry_string(archive, "xl/workbook.xml"));
    let targets = parse_rels_targets(&read_zip_entry_string(
        archive,
        "xl/_rels/workbook.xml.rels",
    ));
    sheets
        .into_iter()
        .filter_map(|(name, rid)| {
            let sheet_xml = read_zip_entry_string(archive, &sheet_part_path(targets.get(&rid)?));
            let cells = picture_cells(&sheet_xml, &pictures);
            (!cells.is_empty()).then_some((name, cells))
        })
        .collect()
}

/// Empty the cells holding pictures of the error stored in them.
pub(super) fn clear_picture_cells(book: &mut umya_spreadsheet::Spreadsheet, data: &[u8]) {
    let Ok(mut archive) = crate::parser::open_zip(data) else {
        return;
    };
    for (name, cells) in picture_cells_by_sheet(&mut archive) {
        if let Some(sheet) = book.get_sheet_by_name_mut(&name) {
            for cell in cells {
                sheet.get_cell_mut((cell.col, cell.row)).set_blank();
            }
        }
    }
}

/// Add each cell's picture to its sheet's anchored images.
pub(super) fn add_cell_pictures(
    archive: &mut Package<'_>,
    images: &mut HashMap<String, Vec<RawImageAnchor>>,
    warnings: &mut Vec<crate::error::ConvertWarning>,
) {
    // One picture is often placed in many cells: read and decode it once.
    let mut decoded: HashMap<String, Option<(crate::ir::ImageBytes, crate::ir::ImageFormat)>> =
        HashMap::new();
    for (name, cells) in picture_cells_by_sheet(archive) {
        for cell in cells {
            let picture = decoded.entry(cell.media_path.clone()).or_insert_with(|| {
                let bytes = read_zip_entry_bytes(archive, &cell.media_path)?;
                let picture = decode_media(&cell.media_path, bytes);
                if picture.is_none() {
                    warnings.push(crate::error::ConvertWarning::UnsupportedElement {
                        format: "XLSX".to_string(),
                        element: format!("image omitted: {}", cell.media_path),
                    });
                }
                picture.map(|(data, format)| (data.into(), format))
            });
            let Some((data, format)) = picture.clone() else {
                continue;
            };
            images
                .entry(name.clone())
                .or_default()
                .push(RawImageAnchor {
                    from_row: cell.row - 1,
                    from_col: cell.col - 1,
                    from_col_off_emu: 0,
                    from_row_off_emu: 0,
                    to: None,
                    ext_emu: Some((0, 0)),
                    data,
                    format,
                    absolute: false,
                    turn: Default::default(),
                    icon_pt: None,
                    crop: None,
                    fills_cell: true,
                });
        }
    }
}

/// How far inside its cell's left and top edges a picture's room starts:
/// one device unit, for the gridline (Windows Excel).
const CELL_EDGE_PT: f64 = 0.12;

/// Where Excel prints a picture of `size` in a cell of `room`, both as
/// `(width, height)`, as `(x, y, width, height)` from the cell's corner: as
/// large as fits at its own shape, smaller or larger than it is, and seated
/// by the cell's alignment, at the bottom left unless that says otherwise.
pub(super) fn placement_in_cell(
    room: (f64, f64),
    size: Option<(u32, u32)>,
    alignment: Option<&umya_spreadsheet::Alignment>,
) -> (f64, f64, f64, f64) {
    use umya_spreadsheet::{HorizontalAlignmentValues as Across, VerticalAlignmentValues as Down};

    let room: (f64, f64) = (
        (room.0 - CELL_EDGE_PT).max(1.0),
        (room.1 - CELL_EDGE_PT).max(1.0),
    );
    let (width, height): (f64, f64) = match size {
        Some((width, height)) if width > 0 && height > 0 => {
            let (width, height) = (f64::from(width), f64::from(height));
            let scale = (room.0 / width).min(room.1 / height);
            (width * scale, height * scale)
        }
        _ => room,
    };
    let across: f64 = match alignment.map(|alignment| alignment.get_horizontal()) {
        Some(Across::Center | Across::CenterContinuous) => 0.5,
        Some(Across::Right) => 1.0,
        _ => 0.0,
    };
    let down: f64 = match alignment.map(|alignment| alignment.get_vertical()) {
        Some(Down::Center) => 0.5,
        Some(Down::Top) => 0.0,
        _ => 1.0,
    };
    (
        CELL_EDGE_PT + (room.0 - width) * across,
        CELL_EDGE_PT + (room.1 - height) * down,
        width,
        height,
    )
}
