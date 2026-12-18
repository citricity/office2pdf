//! Worksheet drawings Excel prints where office2pdf used to lose them:
//! absolute anchors, picture-filled shapes, drawings past the first
//! page-column, and drawings past the last printed cell.

use super::*;
use crate::ir::*;

const EMU_PER_PT: f64 = 12_700.0;

const DRAWING_NS: &str = r#"xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

fn one_pixel_png() -> Vec<u8> {
    let image = image::DynamicImage::new_rgba8(1, 1);
    let mut encoded = Cursor::new(Vec::new());
    image
        .write_to(&mut encoded, image::ImageFormat::Png)
        .expect("1x1 PNG encodes");
    encoded.into_inner()
}

/// A workbook whose first sheet `edit` fills, written by umya.
fn workbook(edit: impl FnOnce(&mut umya_spreadsheet::Worksheet)) -> Vec<u8> {
    let mut book = umya_spreadsheet::new_file();
    edit(book.get_sheet_mut(&0).unwrap());
    let mut cursor = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
    cursor.into_inner()
}

/// Splice a drawing holding `anchors` (the children of `xdr:wsDr`) into the
/// workbook's first sheet. `rId1` in the drawing names a 1x1 PNG.
fn with_drawing(data: &[u8], anchors: &str) -> Vec<u8> {
    let drawing_xml: String = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><xdr:wsDr {DRAWING_NS}>{anchors}</xdr:wsDr>"#
    );
    const DRAWING_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/></Relationships>"#;
    const SHEET_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdDrawing1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#;
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).expect("readable zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut has_sheet_rels = false;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).expect("readable entry");
        let name = entry.name().expect("entry name should decode").into_owned();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).expect("readable entry body");
        let text = || String::from_utf8(bytes.clone()).expect("part is utf-8");
        match name.as_str() {
            "xl/worksheets/sheet1.xml" => {
                bytes = text()
                    .replace(
                        "</worksheet>",
                        r#"<drawing r:id="rIdDrawing1"/></worksheet>"#,
                    )
                    .into_bytes();
            }
            "xl/worksheets/_rels/sheet1.xml.rels" => {
                has_sheet_rels = true;
                bytes = text()
                    .replace(
                        "</Relationships>",
                        r#"<Relationship Id="rIdDrawing1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#,
                    )
                    .into_bytes();
            }
            "[Content_Types].xml" => {
                bytes = text()
                    .replace(
                        "</Types>",
                        r#"<Default Extension="png" ContentType="image/png"/><Override PartName="/xl/drawings/drawing1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/></Types>"#,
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
        std::io::Write::write_all(&mut out, SHEET_RELS.as_bytes()).expect("writable sheet rels");
    }
    let png: Vec<u8> = one_pixel_png();
    for (path, body) in [
        ("xl/drawings/drawing1.xml", drawing_xml.as_bytes()),
        (
            "xl/drawings/_rels/drawing1.xml.rels",
            DRAWING_RELS.as_bytes(),
        ),
        ("xl/media/image1.png", png.as_slice()),
    ] {
        out.start_file(path, zip::write::SimpleFileOptions::default())
            .expect("writable drawing part");
        std::io::Write::write_all(&mut out, body).expect("writable drawing part body");
    }
    out.finish().expect("finished zip").into_inner()
}

fn emu(pt: f64) -> i64 {
    (pt * EMU_PER_PT).round() as i64
}

fn from_cell(col: u32, row: u32) -> String {
    format!(
        "<xdr:from><xdr:col>{col}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>"
    )
}

fn to_cell(col: u32, row: u32) -> String {
    format!(
        "<xdr:to><xdr:col>{col}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>"
    )
}

/// A picture element (`xdr:pic`) embedding `rId1`.
const PICTURE: &str = r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="2" name="Picture 1"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic>"#;

/// A text box shape holding `text`.
fn text_box(text: &str) -> String {
    format!(
        r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="3" name="TextBox 1"/><xdr:cNvSpPr txBox="1"/></xdr:nvSpPr><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr><xdr:txBody><a:bodyPr/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></xdr:txBody></xdr:sp>"#
    )
}

fn sheet_pages(doc: &Document) -> Vec<&SheetPage> {
    doc.pages
        .iter()
        .map(|page| match page {
            Page::Sheet(sheet) => sheet,
            _ => panic!("expected sheet pages"),
        })
        .collect()
}

fn parse(data: &[u8]) -> Document {
    XlsxParser
        .parse(data, &ConvertOptions::default())
        .expect("workbook parses")
        .0
}

fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 0.01
}

// ----- absoluteAnchor (round 1, #21) -----

/// An `xdr:absoluteAnchor` places its drawing at `xdr:pos` from the sheet
/// origin. Reading only `from` cells drew the picture and the text box at A1.
#[test]
fn absolute_anchor_places_picture_and_text_box_at_their_position() {
    let pos = |x: f64, y: f64| format!(r#"<xdr:pos x="{}" y="{}"/>"#, emu(x), emu(y));
    let ext = |cx: f64, cy: f64| format!(r#"<xdr:ext cx="{}" cy="{}"/>"#, emu(cx), emu(cy));
    let anchors: String = format!(
        "<xdr:absoluteAnchor>{}{}{PICTURE}<xdr:clientData/></xdr:absoluteAnchor>\
         <xdr:absoluteAnchor>{}{}{}<xdr:clientData/></xdr:absoluteAnchor>",
        pos(150.0, 80.0),
        ext(120.0, 60.0),
        pos(40.0, 200.0),
        ext(90.0, 30.0),
        text_box("Note"),
    );
    let data = with_drawing(
        &workbook(|sheet| {
            sheet.get_cell_mut("A1").set_value("Data");
        }),
        &anchors,
    );
    let doc = parse(&data);
    let page = sheet_pages(&doc)[0];

    let image = &page.images[0];
    assert!(close(image.x_offset_pt, 150.0), "x {}", image.x_offset_pt);
    assert!(close(image.y_offset_pt, 80.0), "y {}", image.y_offset_pt);
    assert!(close(image.image.width.unwrap(), 120.0));
    assert!(close(image.image.height.unwrap(), 60.0));

    let text_box = &page.text_boxes[0];
    assert!(
        close(text_box.x_offset_pt, 40.0),
        "x {}",
        text_box.x_offset_pt
    );
    assert!(
        close(text_box.y_offset_pt, 200.0),
        "y {}",
        text_box.y_offset_pt
    );
}

// ----- Picture-filled shapes (round 1, #21) -----

/// A shape whose `spPr` fills it with a picture (`a:blipFill`) prints the
/// picture over its anchor, as Excel does. The picture reader took only
/// `xdr:pic`, so the shape printed nothing.
#[test]
fn picture_filled_shape_prints_its_picture() {
    let shape: &str = r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="4" name="Rectangle 1"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></a:blipFill></xdr:spPr></xdr:sp>"#;
    // The same anchor holding an `xdr:pic` is the reference placement.
    let placed = |element: &str| {
        let anchors: String = format!(
            "<xdr:twoCellAnchor>{}{}{element}<xdr:clientData/></xdr:twoCellAnchor>",
            from_cell(1, 1),
            to_cell(3, 5),
        );
        let data = with_drawing(
            &workbook(|sheet| {
                sheet.get_cell_mut("A1").set_value("Data");
            }),
            &anchors,
        );
        sheet_pages(&parse(&data))[0].images.clone()
    };
    let images = placed(shape);
    assert_eq!(images.len(), 1, "the shape's picture fill prints");
    let reference = &placed(PICTURE)[0];
    let image = &images[0];
    assert!(image.x_offset_pt > 0.0, "placed at B, not at A1");
    assert!(close(image.x_offset_pt, reference.x_offset_pt));
    assert!(close(image.y_offset_pt, reference.y_offset_pt));
    assert_eq!(image.image.width, reference.image.width);
    assert_eq!(image.image.height, reference.image.height);
}

/// A shape with a solid fill has no picture to print.
#[test]
fn solid_filled_shape_prints_no_picture() {
    let shape: &str = r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="4" name="Rectangle 1"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></xdr:spPr></xdr:sp>"#;
    let anchors: String = format!(
        "<xdr:twoCellAnchor>{}{}{shape}<xdr:clientData/></xdr:twoCellAnchor>",
        from_cell(1, 1),
        to_cell(3, 5),
    );
    let data = with_drawing(
        &workbook(|sheet| {
            sheet.get_cell_mut("A1").set_value("Data");
        }),
        &anchors,
    );
    assert!(sheet_pages(&parse(&data))[0].images.is_empty());
}
