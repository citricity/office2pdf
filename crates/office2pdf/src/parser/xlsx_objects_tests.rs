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

const VML_NS: &str = r#"xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel""#;

fn vml_shape(spid: u32, object_type: &str, inner: &str, client_data: &str) -> String {
    format!(
        r##"<v:shape id="_x0000_s{spid}" type="#_x0000_t75" style="position:absolute;margin-left:0;margin-top:0;width:100pt;height:20pt;z-index:1">{inner}<x:ClientData ObjectType="{object_type}">{client_data}</x:ClientData></v:shape>"##
    )
}

fn label_textbox(text: &str) -> String {
    format!(
        r#"<v:textbox style="mso-direction-alt:auto"><div style="text-align:left"><font face="Segoe UI" size="160" color="auto">{text}</font></div></v:textbox>"#
    )
}

/// A sheet with a legacy (pre-2010) OLE object, a legacy ActiveX control
/// already covered by a modern `controlPr`, and legacy form controls: one
/// label with a drawing twin, one without, one not printed, and a comment.
fn workbook_with_legacy_vml() -> Vec<u8> {
    let png = one_pixel_png();
    let shapes = [
        vml_shape(
            1025,
            "Pict",
            r#"<v:imagedata o:relid="rId1" o:title=""/>"#,
            "<x:Anchor>1, 0, 2, 0, 4, 0, 8, 0</x:Anchor><x:CF>Pict</x:CF>",
        ),
        vml_shape(
            1026,
            "Pict",
            r#"<v:imagedata o:relid="rId2" o:title=""/>"#,
            "<x:Anchor>5, 0, 10, 0, 7, 0, 12, 0</x:Anchor><x:CF>Pict</x:CF>",
        ),
        vml_shape(
            1027,
            "Checkbox",
            &label_textbox("Only in VML &amp; printed"),
            "<x:Anchor>1, 0, 14, 0, 4, 0, 15, 0</x:Anchor><x:AutoFill>False</x:AutoFill>",
        ),
        vml_shape(
            1028,
            "Button",
            &label_textbox("Twin label"),
            "<x:Anchor>1, 0, 16, 0, 3, 0, 17, 0</x:Anchor>",
        ),
        vml_shape(
            1029,
            "Button",
            &label_textbox("Not printed"),
            "<x:Anchor>1, 0, 18, 0, 3, 0, 19, 0</x:Anchor><x:PrintObject>False</x:PrintObject>",
        ),
    ]
    .concat();
    let vml = format!(r#"<xml {VML_NS}>{shapes}</xml>"#);
    let vml_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image2.png"/></Relationships>"#;
    // The drawing twin of shape 1028, as Excel 2010+ writes it.
    let drawing = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><mc:AlternateContent><mc:Choice Requires="a14"><xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>16</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>17</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:sp><xdr:nvSpPr><xdr:cNvPr id="1028" name="Button 4"><a:extLst><a:ext uri="{63B3BB69-23CF-44E3-9099-C40C66FF867C}"><a14:compatExt spid="_x0000_s1028"/></a:ext></a:extLst></xdr:cNvPr><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr><xdr:txBody><a:bodyPr/><a:p><a:r><a:t>Twin label</a:t></a:r></a:p></xdr:txBody></xdr:sp><xdr:clientData/></xdr:twoCellAnchor></mc:Choice></mc:AlternateContent></xdr:wsDr>"#;
    let mc = "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\"";
    let sheet_markup = format!(
        concat!(
            "<drawing r:id=\"rIdDr\"/><legacyDrawing r:id=\"rIdVml\"/>",
            "<oleObjects><oleObject progId=\"Document\" shapeId=\"1025\" r:id=\"rIdObj\"/></oleObjects>",
            "<controls><mc:AlternateContent {mc}><mc:Choice Requires=\"x14\">",
            "<control shapeId=\"1026\" r:id=\"rIdCtl\" name=\"Control1\">",
            "<controlPr defaultSize=\"0\" r:id=\"rIdPic2\">{a2}</controlPr>",
            "</control></mc:Choice><mc:Fallback>",
            "<control shapeId=\"1026\" r:id=\"rIdCtl\" name=\"Control1\"/>",
            "</mc:Fallback></mc:AlternateContent></controls>",
        ),
        mc = mc,
        a2 = anchor((5, 10), (7, 12)),
    );
    splice_sheet_parts(
        &one_cell_workbook(),
        &sheet_markup,
        &[
            ("rIdDr", "drawing", "../drawings/drawing1.xml"),
            ("rIdVml", "vmlDrawing", "../drawings/vmlDrawing1.vml"),
            ("rIdObj", "oleObject", "../embeddings/oleObject1.bin"),
            ("rIdCtl", "control", "../activeX/activeX1.xml"),
            ("rIdPic2", "image", "../media/image2.png"),
        ],
        &[
            ("xl/drawings/drawing1.xml", drawing.as_bytes()),
            ("xl/drawings/vmlDrawing1.vml", vml.as_bytes()),
            (
                "xl/drawings/_rels/vmlDrawing1.vml.rels",
                vml_rels.as_bytes(),
            ),
            ("xl/embeddings/oleObject1.bin", b"synthetic"),
            ("xl/activeX/activeX1.xml", ACTIVEX_XML.as_bytes()),
            ("xl/media/image1.png", &png),
            ("xl/media/image2.png", &png),
        ],
    )
}

#[test]
fn legacy_vml_object_previews_print_once_each() {
    let (doc, _) = XlsxParser
        .parse(&workbook_with_legacy_vml(), &ConvertOptions::default())
        .unwrap();
    let mut rows: Vec<u32> = first_sheet(&doc)
        .images
        .iter()
        .map(|image| image.anchor_row)
        .collect();
    rows.sort_unstable();
    // The legacy object prints from its VML shape; the control prints from
    // its controlPr only, not again from the VML shape it shares an id with.
    assert_eq!(rows, vec![3, 11]);
}

#[test]
fn vml_only_form_control_labels_print_and_twinned_ones_print_once() {
    let (doc, _) = XlsxParser
        .parse(&workbook_with_legacy_vml(), &ConvertOptions::default())
        .unwrap();
    let texts: Vec<String> = first_sheet(&doc)
        .text_boxes
        .iter()
        .map(|text_box| {
            text_box
                .paragraphs
                .iter()
                .flat_map(|paragraph| paragraph.runs.iter().map(|run| run.text.as_str()))
                .collect::<String>()
        })
        .collect();
    assert_eq!(
        texts
            .iter()
            .filter(|t| *t == "Only in VML & printed")
            .count(),
        1,
        "{texts:?}"
    );
    assert_eq!(
        texts.iter().filter(|t| *t == "Twin label").count(),
        1,
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t == "Not printed"), "{texts:?}");
    let label = first_sheet(&doc)
        .text_boxes
        .iter()
        .find(|text_box| text_box.anchor_row == 15)
        .expect("the VML-only label sits at its anchor row");
    assert_eq!(label.paragraphs[0].runs[0].style.font_size, Some(8.0));
}

/// A sheet holding only legacy VML form controls, one per `shapes` entry.
fn workbook_with_vml_controls(shapes: &[String]) -> Vec<u8> {
    let vml = format!(r#"<xml {VML_NS}>{}</xml>"#, shapes.concat());
    splice_sheet_parts(
        &one_cell_workbook(),
        "<legacyDrawing r:id=\"rIdVml\"/>",
        &[("rIdVml", "vmlDrawing", "../drawings/vmlDrawing1.vml")],
        &[("xl/drawings/vmlDrawing1.vml", vml.as_bytes())],
    )
}

fn parse_first_sheet(data: &[u8]) -> SheetPage {
    let (doc, _) = XlsxParser.parse(data, &ConvertOptions::default()).unwrap();
    first_sheet(&doc).clone()
}

/// Excel draws a check box's square and an option button's circle (with a
/// tick or a dot when checked) 4pt in from the control's left edge, 7.7pt
/// across and centred down the control, and starts the label after it
/// (Windows Excel). They printed as bare labels.
#[test]
fn check_boxes_and_option_buttons_print_their_marks() {
    let shapes = [
        vml_shape(
            1025,
            "Checkbox",
            &label_textbox("Plain box"),
            "<x:Anchor>1, 0, 2, 0, 4, 0, 4, 0</x:Anchor>",
        ),
        vml_shape(
            1026,
            "Checkbox",
            &label_textbox("Ticked box"),
            "<x:Anchor>1, 0, 6, 0, 4, 0, 8, 0</x:Anchor><x:Checked>1</x:Checked>",
        ),
        vml_shape(
            1027,
            "Radio",
            &label_textbox("Plain option"),
            "<x:Anchor>1, 0, 10, 0, 4, 0, 12, 0</x:Anchor>",
        ),
        vml_shape(
            1028,
            "Radio",
            &label_textbox("Chosen option"),
            "<x:Anchor>1, 0, 14, 0, 4, 0, 16, 0</x:Anchor><x:Checked>1</x:Checked>",
        ),
        vml_shape(
            1029,
            "Button",
            &label_textbox("A button"),
            "<x:Anchor>1, 0, 18, 0, 4, 0, 20, 0</x:Anchor>",
        ),
    ];
    let page = parse_first_sheet(&workbook_with_vml_controls(&shapes));
    use crate::ir::ShapeKind;
    let kinds: Vec<(u32, &str)> = page
        .shapes
        .iter()
        .map(|shape| {
            (
                shape.anchor_row,
                match shape.shape.kind {
                    ShapeKind::Rectangle => "box",
                    ShapeKind::Polyline { .. } => "tick",
                    ShapeKind::Ellipse
                        if shape.shape.fill == Some(crate::ir::Color::new(0, 0, 0)) =>
                    {
                        "dot"
                    }
                    ShapeKind::Ellipse => "circle",
                    _ => "other",
                },
            )
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            (3, "box"),
            (7, "box"),
            (7, "tick"),
            (11, "circle"),
            (15, "circle"),
            (15, "dot")
        ],
        "a button has no mark"
    );
    let label = page
        .text_boxes
        .iter()
        .find(|text_box| text_box.anchor_row == 3)
        .expect("the check box's label prints");
    let mark = &page.shapes[0];
    assert!((mark.width - 7.7).abs() < 1e-9 && (mark.height - 7.7).abs() < 1e-9);
    assert!((mark.x_offset_pt - (label.x_offset_pt - 15.5 + 4.0)).abs() < 1e-6);
    let control_centre = label.y_offset_pt + label.height / 2.0;
    assert!((mark.y_offset_pt + 3.85 - control_centre).abs() < 1e-6);
    let button = page
        .text_boxes
        .iter()
        .find(|text_box| text_box.anchor_row == 19)
        .expect("the button's label prints");
    assert!(
        (label.x_offset_pt - 15.5 - button.x_offset_pt).abs() < 1e-6,
        "a button's label starts at its left edge, a check box's 15.5pt in"
    );
}

/// An `x:Anchor` offset larger than its row stops at the row's far edge in
/// Excel: a control from row 2 offset 904 px down to row 4 prints from the
/// top of row 3 (Windows Excel). Taken as written, it printed some 680pt
/// lower, far below its cells.
#[test]
fn a_form_control_offset_past_its_row_stops_at_the_rows_edge() {
    let far = parse_first_sheet(&workbook_with_vml_controls(&[vml_shape(
        1025,
        "Checkbox",
        &label_textbox("Far box"),
        "<x:Anchor>1, 11, 1, 904, 3, 41, 3, 1</x:Anchor>",
    )]));
    let near = parse_first_sheet(&workbook_with_vml_controls(&[vml_shape(
        1025,
        "Checkbox",
        &label_textbox("Near box"),
        "<x:Anchor>1, 11, 2, 0, 3, 41, 3, 1</x:Anchor>",
    )]));
    let (far, near) = (&far.text_boxes[0], &near.text_boxes[0]);
    assert!(
        (far.y_offset_pt - near.y_offset_pt).abs() < 1e-6,
        "the clamped top is row 3's top: {} vs {}",
        far.y_offset_pt,
        near.y_offset_pt
    );
    assert!((far.height - near.height).abs() < 1e-6);
}

/// A check box's label prints after its mark, placed by the control's
/// `x:TextHAlign`, whether or not it has a drawing twin; the twin's box
/// takes no account of the mark. The twin's text printed instead, over
/// the mark.
#[test]
fn a_twinned_check_boxs_label_prints_after_its_mark() {
    let shapes = vml_shape(
        1025,
        "Checkbox",
        &label_textbox("Twin box"),
        "<x:Anchor>1, 0, 2, 0, 4, 0, 4, 0</x:Anchor><x:TextHAlign>Right</x:TextHAlign>",
    );
    let vml = format!(r#"<xml {VML_NS}>{shapes}</xml>"#);
    let drawing = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><xdr:twoCellAnchor editAs="oneCell"><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="1025" name="Check Box 1" hidden="1"><a:extLst><a:ext uri="{63B3BB69-23CF-44E3-9099-C40C66FF867C}"><a14:compatExt spid="_x0000_s1025"/></a:ext></a:extLst></xdr:cNvPr><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></xdr:spPr><xdr:txBody><a:bodyPr lIns="0" tIns="0" anchor="b"/><a:p><a:pPr algn="r"/><a:r><a:t>Twin box</a:t></a:r></a:p></xdr:txBody></xdr:sp><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>"#;
    let data = splice_sheet_parts(
        &one_cell_workbook(),
        "<drawing r:id=\"rIdDr\"/><legacyDrawing r:id=\"rIdVml\"/>",
        &[
            ("rIdDr", "drawing", "../drawings/drawing1.xml"),
            ("rIdVml", "vmlDrawing", "../drawings/vmlDrawing1.vml"),
        ],
        &[
            ("xl/drawings/drawing1.xml", drawing.as_bytes()),
            ("xl/drawings/vmlDrawing1.vml", vml.as_bytes()),
        ],
    );
    let page = parse_first_sheet(&data);
    assert_eq!(page.text_boxes.len(), 1, "the label prints once");
    let label = &page.text_boxes[0];
    assert!(label.vertical_center, "centred down the control");
    let alignment = label.paragraphs[0].style.alignment;
    assert_eq!(alignment, Some(crate::ir::Alignment::Right));
    assert!(
        label.x_offset_pt > 15.0,
        "the label starts after the mark, at {}pt",
        label.x_offset_pt
    );
}

/// Excel writes a VML label's HTML across source lines, so a line feed can
/// fall between two words of one label. In HTML that is a space: Windows
/// Excel prints such a check box's label on one line. Taking it for a line
/// break printed the label as two paragraphs, wrapped under each other.
#[test]
fn a_line_feed_in_a_vml_labels_source_is_a_space() {
    let shapes = vml_shape(
        1025,
        "Checkbox",
        &label_textbox("Check\n   Box 1"),
        "<x:Anchor>1, 0, 2, 0, 4, 0, 4, 0</x:Anchor>",
    );
    let page = parse_first_sheet(&workbook_with_vml_controls(&[shapes]));
    assert_eq!(page.text_boxes.len(), 1);
    let paragraphs = &page.text_boxes[0].paragraphs;
    assert_eq!(paragraphs.len(), 1, "one line, as Excel prints it");
    assert_eq!(paragraphs[0].runs[0].text, "Check Box 1");
}

/// A `<br>` or a new `<div>` still starts a line of its own.
#[test]
fn a_br_in_a_vml_label_still_breaks_the_line() {
    let shapes = vml_shape(
        1025,
        "Checkbox",
        &label_textbox("First\n line<br>\nSecond line"),
        "<x:Anchor>1, 0, 2, 0, 4, 0, 4, 0</x:Anchor>",
    );
    let page = parse_first_sheet(&workbook_with_vml_controls(&[shapes]));
    let texts: Vec<&str> = page.text_boxes[0]
        .paragraphs
        .iter()
        .map(|paragraph| paragraph.runs[0].text.as_str())
        .collect();
    assert_eq!(texts, ["First line", "Second line"]);
}

/// A dialog sheet's dialog prints as Windows Excel draws it: a light grey
/// window framed in black, a blue-grey title bar holding the caption at its
/// left, a black rule under the bar, and white rounded faces under the
/// dialog's push buttons, all under the controls' labels. Only the button
/// labels printed before.
#[test]
fn a_dialog_sheets_dialog_prints_its_frame_title_bar_and_button_faces() {
    let shapes = [
        vml_shape(
            1025,
            "Dialog",
            &label_textbox("Caption"),
            "<x:Anchor>1, 0, 2, 0, 8, 0, 20, 0</x:Anchor>",
        ),
        vml_shape(
            1026,
            "Button",
            &label_textbox("Go"),
            "<x:Anchor>5, 0, 6, 0, 7, 0, 8, 0</x:Anchor>",
        ),
    ];
    let page = parse_first_sheet(&workbook_with_vml_controls(&shapes));
    use crate::ir::{Color, ShapeKind};
    let boxes = &page.text_boxes;
    assert_eq!(
        boxes.len(),
        5,
        "window, title bar, rule, caption and button, in that order"
    );
    let (frame, bar, rule, caption, button) =
        (&boxes[0], &boxes[1], &boxes[2], &boxes[3], &boxes[4]);
    assert_eq!(frame.fill, Some(Color::new(240, 240, 240)));
    assert_eq!(frame.border.as_ref().map(|edge| edge.width), Some(0.96));
    assert!(frame.paragraphs.is_empty());
    assert_eq!(bar.fill, Some(Color::new(191, 205, 219)));
    assert!(bar.paragraphs.is_empty());
    assert_eq!(caption.paragraphs[0].runs[0].text, "Caption");
    assert!(caption.fill.is_none());
    assert!((caption.x_offset_pt - (frame.x_offset_pt - 2.7)).abs() < 1e-6);
    assert!((caption.y_offset_pt - bar.y_offset_pt).abs() < 1e-6);
    assert!((bar.x_offset_pt - frame.x_offset_pt).abs() < 1e-6);
    assert!((bar.y_offset_pt - frame.y_offset_pt).abs() < 1e-6);
    assert!((bar.width - frame.width).abs() < 1e-6);
    // The shape's style makes the dialog 20pt tall.
    let share = frame.height / 20.0;
    assert!(
        (bar.height - 11.77 * share).abs() < 1e-6,
        "bar {}pt tall",
        bar.height
    );
    assert_eq!(rule.fill, Some(Color::new(0, 0, 0)));
    assert!((rule.y_offset_pt - (bar.y_offset_pt + bar.height)).abs() < 1e-6);
    assert!((rule.height - share).abs() < 1e-6 && (rule.width - frame.width).abs() < 1e-6);
    let face = button.shape.as_ref().expect("the button prints its face");
    assert!(matches!(face.kind, ShapeKind::RoundedRectangle { .. }));
    assert_eq!(face.fill, Some(Color::new(255, 255, 255)));
    assert_eq!(button.paragraphs[0].runs[0].text, "Go");
}

/// A push button on a worksheet keeps printing as its label alone: only a
/// dialog sheet's buttons were seen printing a face.
#[test]
fn a_worksheet_button_prints_no_face() {
    let shapes = [vml_shape(
        1025,
        "Button",
        &label_textbox("Go"),
        "<x:Anchor>5, 0, 6, 0, 7, 0, 8, 0</x:Anchor>",
    )];
    let page = parse_first_sheet(&workbook_with_vml_controls(&shapes));
    assert!(page.shapes.is_empty());
    assert!(
        page.text_boxes
            .iter()
            .all(|text_box| text_box.shape.is_none() && text_box.fill.is_none())
    );
}

/// The objects of [`objects_markup`] with their legacy VML shapes, both
/// `stroked="t"` as Excel writes a framed object: `object_pr_attributes` go
/// on the OLE object's `objectPr`.
fn workbook_with_stroked_objects(object_pr_attributes: &str) -> Vec<u8> {
    let png = one_pixel_png();
    let stroked = |spid: u32, anchor: &str| {
        format!(
            r##"<v:shape id="_x0000_s{spid}" type="#_x0000_t75" style="position:absolute;width:100pt;height:20pt" filled="t" fillcolor="window [65]" stroked="t" strokecolor="windowText [64]"><v:imagedata o:relid="rId1" o:title=""/><x:ClientData ObjectType="Pict"><x:Anchor>{anchor}</x:Anchor><x:CF>Pict</x:CF></x:ClientData></v:shape>"##
        )
    };
    let vml = format!(
        r#"<xml {VML_NS}>{}{}</xml>"#,
        // The VML anchor reaches past the `objectPr` one, as Excel can
        // leave it.
        stroked(1025, "1, 0, 2, 0, 5, 0, 9, 0"),
        stroked(1026, "5, 0, 10, 0, 7, 0, 12, 0"),
    );
    let vml_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/></Relationships>"#;
    splice_sheet_parts(
        &one_cell_workbook(),
        &format!(
            "<legacyDrawing r:id=\"rIdVml\"/>{}",
            objects_markup(object_pr_attributes, "")
        ),
        &[
            ("rIdVml", "vmlDrawing", "../drawings/vmlDrawing1.vml"),
            ("rIdObj", "oleObject", "../embeddings/oleObject1.bin"),
            ("rIdCtl", "control", "../activeX/activeX1.xml"),
            ("rIdPic1", "image", "../media/image1.png"),
            ("rIdPic2", "image", "../media/image2.png"),
        ],
        &[
            ("xl/drawings/vmlDrawing1.vml", vml.as_bytes()),
            (
                "xl/drawings/_rels/vmlDrawing1.vml.rels",
                vml_rels.as_bytes(),
            ),
            ("xl/embeddings/oleObject1.bin", b"synthetic"),
            ("xl/activeX/activeX1.xml", ACTIVEX_XML.as_bytes()),
            ("xl/media/image1.png", &png),
            ("xl/media/image2.png", &png),
        ],
    )
}

/// An OLE object whose VML shape is stroked prints inside a 0.75pt black
/// frame on its preview's anchor (`objectPr`'s, not the VML shape's), as
/// Windows Excel's exports of every such object show; it printed as its
/// bare preview. An ActiveX control's shape gets no frame from this.
#[test]
fn a_stroked_ole_object_prints_framed() {
    let page = parse_first_sheet(&workbook_with_stroked_objects(""));
    let preview = page
        .images
        .iter()
        .find(|image| image.anchor_row == 3)
        .expect("the object's preview prints");
    assert_eq!(page.shapes.len(), 1, "only the OLE object is framed");
    let frame = &page.shapes[0];
    assert!(matches!(frame.shape.kind, crate::ir::ShapeKind::Rectangle));
    assert!(
        frame.shape.fill.is_none(),
        "the frame leaves the preview showing"
    );
    let stroke = frame.shape.stroke.as_ref().expect("the frame is stroked");
    assert_eq!(stroke.width, 0.75);
    assert_eq!(stroke.color, crate::ir::Color::new(0, 0, 0));
    assert!((frame.x_offset_pt - preview.x_offset_pt).abs() < 1e-6);
    assert!((frame.y_offset_pt - preview.y_offset_pt).abs() < 1e-6);
    assert!((frame.width - preview.image.width.unwrap()).abs() < 1e-6);
    assert!((frame.height - preview.image.height.unwrap()).abs() < 1e-6);
}

/// An object marked not to print loses its frame with its preview.
#[test]
fn an_unprinted_ole_object_prints_no_frame() {
    let page = parse_first_sheet(&workbook_with_stroked_objects("print=\"0\""));
    assert!(page.shapes.is_empty());
}

/// Excel writes each OLE object a hidden drawing twin, a white outlined box
/// naming the object's VML shape. Windows Excel prints the object's preview
/// and never the twin, whose white box covered the preview when printed.
#[test]
fn an_ole_objects_hidden_drawing_twin_does_not_print() {
    let png = one_pixel_png();
    let twin = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><mc:AlternateContent><mc:Choice Requires="a14"><xdr:twoCellAnchor editAs="oneCell"><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>8</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="1025" name="Object 1" hidden="1"><a:extLst><a:ext uri="{63B3BB69-23CF-44E3-9099-C40C66FF867C}"><a14:compatExt spid="_x0000_s1025"/></a:ext></a:extLst></xdr:cNvPr><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:ln w="9525"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></xdr:spPr></xdr:sp><xdr:clientData/></xdr:twoCellAnchor></mc:Choice><mc:Fallback/></mc:AlternateContent></xdr:wsDr>"#;
    let data = splice_sheet_parts(
        &one_cell_workbook(),
        &format!("<drawing r:id=\"rIdDr\"/>{}", objects_markup("", "")),
        &[
            ("rIdDr", "drawing", "../drawings/drawing1.xml"),
            ("rIdObj", "oleObject", "../embeddings/oleObject1.bin"),
            ("rIdCtl", "control", "../activeX/activeX1.xml"),
            ("rIdPic1", "image", "../media/image1.png"),
            ("rIdPic2", "image", "../media/image2.png"),
        ],
        &[
            ("xl/drawings/drawing1.xml", twin.as_bytes()),
            ("xl/embeddings/oleObject1.bin", b"synthetic"),
            ("xl/activeX/activeX1.xml", ACTIVEX_XML.as_bytes()),
            ("xl/media/image1.png", &png),
            ("xl/media/image2.png", &png),
        ],
    );
    let page = parse_first_sheet(&data);
    assert!(
        page.images.iter().any(|image| image.anchor_row == 3),
        "the object's preview prints"
    );
    assert!(page.text_boxes.is_empty(), "{:?}", page.text_boxes.len());
}
