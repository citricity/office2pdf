use std::io::Cursor;

use crate::config::ConvertOptions;
use crate::ir::{Document, Page, SheetPage};
use crate::parser::Parser;
use crate::parser::xlsx::XlsxParser;

const RELS_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A one-cell workbook from umya, as bytes.
pub(in crate::parser) fn one_cell_workbook() -> Vec<u8> {
    let mut book = umya_spreadsheet::new_file();
    book.get_sheet_mut(&0)
        .unwrap()
        .get_cell_mut("A1")
        .set_value("cell");
    let mut cursor = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
    cursor.into_inner()
}

/// Splice parts into a workbook zip: `sheet_markup` goes at the end of the
/// first worksheet's body, `sheet_rels` (id, type suffix, target) into its
/// relationships, and `parts` (path, body) into the package. umya cannot
/// author these parts, so they are written into the zip it produced.
pub(in crate::parser) fn splice_sheet_parts(
    data: &[u8],
    sheet_markup: &str,
    sheet_rels: &[(&str, &str, &str)],
    parts: &[(&str, &[u8])],
) -> Vec<u8> {
    let relationships: String = sheet_rels
        .iter()
        .map(|(id, kind, target)| {
            format!(r#"<Relationship Id="{id}" Type="{RELS_NS}/{kind}" Target="{target}"/>"#)
        })
        .collect();
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).expect("readable zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut has_sheet_rels = false;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).expect("readable entry");
        let name = entry.name().expect("entry name").into_owned();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).expect("readable entry body");
        match name.as_str() {
            "xl/worksheets/sheet1.xml" => {
                let xml = String::from_utf8(bytes).expect("utf-8 sheet");
                let xml = if xml.contains("xmlns:r=") {
                    xml
                } else {
                    xml.replacen(
                        "<worksheet ",
                        &format!(r#"<worksheet xmlns:r="{RELS_NS}" "#),
                        1,
                    )
                };
                bytes = xml
                    .replace("</worksheet>", &format!("{sheet_markup}</worksheet>"))
                    .into_bytes();
            }
            "xl/worksheets/_rels/sheet1.xml.rels" => {
                has_sheet_rels = true;
                let xml = String::from_utf8(bytes).expect("utf-8 rels");
                bytes = xml
                    .replace(
                        "</Relationships>",
                        &format!("{relationships}</Relationships>"),
                    )
                    .into_bytes();
            }
            "[Content_Types].xml" => {
                let xml = String::from_utf8(bytes).expect("utf-8 content types");
                bytes = xml
                    .replace(
                        "</Types>",
                        r#"<Default Extension="png" ContentType="image/png"/><Default Extension="vml" ContentType="application/vnd.openxmlformats-officedocument.vmlDrawing"/></Types>"#,
                    )
                    .into_bytes();
            }
            _ => {}
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("writable entry");
        std::io::Write::write_all(&mut out, &bytes).expect("writable entry body");
    }
    if !has_sheet_rels {
        out.start_file(
            "xl/worksheets/_rels/sheet1.xml.rels",
            zip::write::SimpleFileOptions::default(),
        )
        .expect("writable sheet rels");
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{relationships}</Relationships>"#
        );
        std::io::Write::write_all(&mut out, xml.as_bytes()).expect("writable sheet rels");
    }
    for (path, body) in parts {
        out.start_file(*path, zip::write::SimpleFileOptions::default())
            .expect("writable part");
        std::io::Write::write_all(&mut out, body).expect("writable part body");
    }
    out.finish().expect("finished zip").into_inner()
}

pub(in crate::parser) fn one_pixel_png() -> Vec<u8> {
    let image = image::DynamicImage::new_rgba8(1, 1);
    let mut encoded = Cursor::new(Vec::new());
    image
        .write_to(&mut encoded, image::ImageFormat::Png)
        .expect("1x1 PNG encodes");
    encoded.into_inner()
}

pub(in crate::parser) fn first_sheet(doc: &Document) -> &SheetPage {
    match &doc.pages[0] {
        Page::Sheet(page) => page,
        _ => panic!("expected a sheet page"),
    }
}

fn anchor(from: (u32, u32), to: (u32, u32)) -> String {
    format!(
        "<anchor moveWithCells=\"1\"><from><xdr:col>{}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></from><to><xdr:col>{}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></to></anchor>",
        from.0, from.1, to.0, to.1
    )
}

/// The `oleObjects` and `controls` markup Excel writes: the modern object in
/// `mc:Choice`, a bare self-closing copy in `mc:Fallback`.
fn objects_markup(object_pr_attributes: &str, control_pr_attributes: &str) -> String {
    let mc = "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\"";
    format!(
        concat!(
            "<oleObjects><mc:AlternateContent {mc}><mc:Choice Requires=\"x14\">",
            "<oleObject progId=\"Document\" shapeId=\"1025\" r:id=\"rIdObj\">",
            "<objectPr defaultSize=\"0\" autoPict=\"0\" r:id=\"rIdPic1\" {obj}>{a1}</objectPr>",
            "</oleObject></mc:Choice><mc:Fallback>",
            "<oleObject progId=\"Document\" shapeId=\"1025\" r:id=\"rIdObj\"/>",
            "</mc:Fallback></mc:AlternateContent></oleObjects>",
            "<controls><mc:AlternateContent {mc}><mc:Choice Requires=\"x14\">",
            "<control shapeId=\"1026\" r:id=\"rIdCtl\" name=\"Control1\">",
            "<controlPr defaultSize=\"0\" r:id=\"rIdPic2\" {ctl}>{a2}</controlPr>",
            "</control></mc:Choice><mc:Fallback>",
            "<control shapeId=\"1026\" r:id=\"rIdCtl\" name=\"Control1\"/>",
            "</mc:Fallback></mc:AlternateContent></controls>",
        ),
        mc = mc,
        obj = object_pr_attributes,
        ctl = control_pr_attributes,
        a1 = anchor((1, 2), (4, 8)),
        a2 = anchor((5, 10), (7, 12)),
    )
}

const ACTIVEX_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?><ax:ocx xmlns:ax="http://schemas.microsoft.com/office/2006/activeX" ax:classid="{D7053240-CE69-11CD-A777-00DD01143C57}" ax:persistence="persistStorage"/>"#;

fn workbook_with_objects(object_pr_attributes: &str, control_pr_attributes: &str) -> Vec<u8> {
    let png = one_pixel_png();
    splice_sheet_parts(
        &one_cell_workbook(),
        &objects_markup(object_pr_attributes, control_pr_attributes),
        &[
            ("rIdObj", "oleObject", "../embeddings/oleObject1.bin"),
            ("rIdCtl", "control", "../activeX/activeX1.xml"),
            ("rIdPic1", "image", "../media/image1.png"),
            ("rIdPic2", "image", "../media/image2.png"),
        ],
        &[
            ("xl/embeddings/oleObject1.bin", b"synthetic"),
            ("xl/activeX/activeX1.xml", ACTIVEX_XML.as_bytes()),
            ("xl/media/image1.png", &png),
            ("xl/media/image2.png", &png),
        ],
    )
}

#[test]
fn ole_object_and_activex_control_print_their_preview_pictures_at_their_anchors() {
    let data = workbook_with_objects("", "");
    let (doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let page = first_sheet(&doc);
    assert_eq!(
        page.images.len(),
        2,
        "one preview per object, no fallback copy"
    );

    let mut rows: Vec<u32> = page.images.iter().map(|image| image.anchor_row).collect();
    rows.sort_unstable();
    assert_eq!(
        rows,
        vec![3, 11],
        "previews sit at their anchors' first rows"
    );
    let ole = page
        .images
        .iter()
        .find(|image| image.anchor_row == 3)
        .unwrap();
    let control = page
        .images
        .iter()
        .find(|image| image.anchor_row == 11)
        .unwrap();
    assert!(ole.x_offset_pt > 0.0 && control.x_offset_pt > ole.x_offset_pt);
    // The OLE anchor spans three columns and six rows, the control's two and two.
    assert!(ole.image.width.unwrap() > control.image.width.unwrap());
    assert!(ole.image.height.unwrap() > control.image.height.unwrap());
}

#[test]
fn objects_marked_not_to_print_are_left_out() {
    let data = workbook_with_objects("print=\"0\"", "print=\"false\"");
    let (doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    assert!(first_sheet(&doc).images.is_empty());
}
