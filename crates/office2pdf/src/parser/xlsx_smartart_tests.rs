use crate::config::ConvertOptions;
use crate::parser::Parser;
use crate::parser::xlsx::XlsxParser;

use super::super::objects::tests::{first_sheet, one_cell_workbook, splice_sheet_parts};

const DRAWING: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>7</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>12</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Diagram 1"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram"><dgm:relIds xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:dm="rId1" r:lo="rId2" r:qs="rId3" r:cs="rId4"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>"#;

const DRAWING_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramData" Target="../diagrams/data1.xml"/><Relationship Id="rId5" Type="http://schemas.microsoft.com/office/2007/relationships/diagramDrawing" Target="../diagrams/drawing1.xml"/></Relationships>"#;

const DATA: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><dgm:dataModel xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dgm:ptLst><dgm:pt modelId="{0}" type="doc"/><dgm:pt modelId="{1}"><dgm:t><a:bodyPr/><a:p><a:r><a:t>Alpha</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="{2}"><dgm:t><a:bodyPr/><a:p><a:r><a:t>Beta</a:t></a:r></a:p></dgm:t></dgm:pt></dgm:ptLst><dgm:cxnLst/><dgm:extLst><a:ext uri="http://schemas.microsoft.com/office/drawing/2008/diagram"><dsp:dataModelExt xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" relId="rId5" minVer="http://schemas.openxmlformats.org/drawingml/2006/diagram"/></a:ext></dgm:extLst></dgm:dataModel>"#;

fn cached_shape(x_emu: i64, text: &str) -> String {
    format!(
        r#"<dsp:sp modelId="{{{text}}}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="{x_emu}" y="127000"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill><a:ln><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:ln></dsp:spPr><dsp:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="1800"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:rPr><a:t>{text}</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm><a:off x="{x_emu}" y="127000"/><a:ext cx="1270000" cy="635000"/></dsp:txXfrm></dsp:sp>"#
    )
}

fn cached_drawing() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><dsp:drawing xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>{}{}</dsp:spTree></dsp:drawing>"#,
        cached_shape(0, "Alpha"),
        cached_shape(2_540_000, "Beta"),
    )
}

fn workbook_with_smartart(base: &[u8]) -> Vec<u8> {
    let cache = cached_drawing();
    splice_sheet_parts(
        base,
        r#"<drawing r:id="rIdDr"/>"#,
        &[("rIdDr", "drawing", "../drawings/drawing1.xml")],
        &[
            ("xl/drawings/drawing1.xml", DRAWING.as_bytes()),
            (
                "xl/drawings/_rels/drawing1.xml.rels",
                DRAWING_RELS.as_bytes(),
            ),
            ("xl/diagrams/data1.xml", DATA.as_bytes()),
            ("xl/diagrams/drawing1.xml", cache.as_bytes()),
        ],
    )
}

fn texts(page: &crate::ir::SheetPage) -> Vec<(String, f64, f64)> {
    page.text_boxes
        .iter()
        .map(|text_box| {
            let text: String = text_box
                .paragraphs
                .iter()
                .flat_map(|paragraph| paragraph.runs.iter().map(|run| run.text.as_str()))
                .collect();
            (text, text_box.x_offset_pt, text_box.y_offset_pt)
        })
        .collect()
}

#[test]
fn worksheet_smartart_prints_its_cached_shapes_and_text_at_the_frame_anchor() {
    let (doc, _) = XlsxParser
        .parse(
            &workbook_with_smartart(&one_cell_workbook()),
            &ConvertOptions::default(),
        )
        .unwrap();
    let page = first_sheet(&doc);
    let texts = texts(page);
    let alpha = texts
        .iter()
        .find(|(text, ..)| text == "Alpha")
        .expect("Alpha");
    let beta = texts
        .iter()
        .find(|(text, ..)| text == "Beta")
        .expect("Beta");

    let outlines: Vec<_> = page
        .shapes
        .iter()
        .filter(|shape| shape.shape.fill.is_some())
        .collect();
    assert_eq!(outlines.len(), 2, "one filled outline per diagram shape");
    // The cache draws two 100x50pt shapes 200pt apart; the diagram is fitted
    // to its frame alike both ways, so the proportions hold.
    let width = outlines[0].width;
    for outline in &outlines {
        assert!((outline.width - width).abs() < 0.01);
        assert!((outline.width - 2.0 * outline.height).abs() < 0.01);
    }
    assert!((beta.1 - alpha.1 - 2.0 * width).abs() < 0.5, "{texts:?}");
    assert!((beta.2 - alpha.2).abs() < 0.01);
    assert!(alpha.1 > 0.0 && alpha.2 > 0.0, "{texts:?}");
}

/// Excel fits a SmartArt diagram to its frame: a cache drawn 300pt wide in
/// a frame about half as wide prints at half size, its text too, centred in
/// the frame (Windows Excel prints a cache drawn for a wider frame at 0.83
/// of its size, 36pt text at 30pt). The cache printed at its own size,
/// spilling out of the frame, and its text did not fit its shapes.
#[test]
fn worksheet_smartart_is_fitted_to_its_frame() {
    let narrow = DRAWING.replace(
        "<xdr:col>7</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>12</xdr:row>",
        "<xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>12</xdr:row>",
    );
    let cache = cached_drawing();
    let data = splice_sheet_parts(
        &one_cell_workbook(),
        r#"<drawing r:id="rIdDr"/>"#,
        &[("rIdDr", "drawing", "../drawings/drawing1.xml")],
        &[
            ("xl/drawings/drawing1.xml", narrow.as_bytes()),
            (
                "xl/drawings/_rels/drawing1.xml.rels",
                DRAWING_RELS.as_bytes(),
            ),
            ("xl/diagrams/data1.xml", DATA.as_bytes()),
            ("xl/diagrams/drawing1.xml", cache.as_bytes()),
        ],
    );
    let (doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let page = first_sheet(&doc);
    let outlines: Vec<_> = page
        .shapes
        .iter()
        .filter(|shape| shape.shape.fill.is_some())
        .collect();
    let scale = outlines[0].width / 100.0;
    assert!(scale < 0.75, "the diagram shrinks to its frame: {scale}");
    let right = outlines
        .iter()
        .map(|outline| outline.x_offset_pt + outline.width)
        .fold(0.0_f64, f64::max);
    let left = outlines
        .iter()
        .map(|outline| outline.x_offset_pt)
        .fold(f64::MAX, f64::min);
    // Three columns from B: the fitted 300pt-wide cache spans the frame.
    assert!(
        (right - left - 300.0 * scale).abs() < 0.5,
        "{left} to {right} at {scale}"
    );
    let size = page.text_boxes[0].paragraphs[0].runs[0]
        .style
        .font_size
        .expect("the cache states its text size");
    assert!(
        (size - 18.0 * scale).abs() < 0.01,
        "18pt text at {scale}: {size}"
    );
}

#[test]
fn smartart_on_a_sheet_without_cells_prints() {
    let book = umya_spreadsheet::new_file();
    let mut cursor = std::io::Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
    let (doc, _) = XlsxParser
        .parse(
            &workbook_with_smartart(&cursor.into_inner()),
            &ConvertOptions::default(),
        )
        .unwrap();
    let texts = texts(first_sheet(&doc));
    assert!(texts.iter().any(|(text, ..)| text == "Alpha"), "{texts:?}");
    assert!(texts.iter().any(|(text, ..)| text == "Beta"), "{texts:?}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn worksheet_smartart_text_reaches_the_pdf() {
    let result = crate::convert_bytes(
        &workbook_with_smartart(&one_cell_workbook()),
        crate::Format::Xlsx,
        &ConvertOptions::default(),
    )
    .unwrap();
    let text = pdf_extract::extract_text_from_mem(&result.pdf).unwrap();
    assert!(text.contains("Alpha") && text.contains("Beta"), "{text}");
}

/// The warp and the camera are drawn on slides only; here they must not take
/// the text or the shape away.
#[test]
fn warped_and_turned_parts_print_plainly() {
    const CAMERA: &str = r#"<a:scene3d><a:camera prst="isometricLeftDown"/><a:lightRig rig="threePt" dir="t"/></a:scene3d>"#;
    let plain = cached_drawing();
    let warped = plain.replace(
        r#"<a:bodyPr anchor="ctr"/>"#,
        &format!(r#"<a:bodyPr anchor="ctr"><a:prstTxWarp prst="textArchUp"/>{CAMERA}</a:bodyPr>"#),
    );
    let turned = plain
        .replace("</dsp:spPr>", &format!("{CAMERA}</dsp:spPr>"))
        .replace("dsp:txXfrm", "dsp:unknown");
    let check = |cache: &str| {
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        archive
            .start_file("d.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut archive, cache.as_bytes()).unwrap();
        let bytes = archive.finish().unwrap().into_inner();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes.as_slice())).unwrap();
        let (elements, _) =
            crate::parser::pptx::parse_cached_drawing_part(&mut archive, "d.xml", None).unwrap();
        for element in elements {
            assert!(
                matches!(
                    element.kind,
                    crate::ir::FixedElementKind::Shape(_) | crate::ir::FixedElementKind::TextBox(_)
                ),
                "{:?}",
                element.kind
            );
        }
    };
    check(&plain);
    check(&warped);
    check(&turned);
}
