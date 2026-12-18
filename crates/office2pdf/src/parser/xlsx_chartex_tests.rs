//! Worksheet drawings holding Office 2016 "chartEx" charts (waterfall,
//! funnel, histogram, pareto, box-and-whisker, treemap, sunburst, region map)
//! inside `mc:AlternateContent`.
use super::*;

const CHARTEX_URI: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";

/// A workbook whose first sheet holds `cells` and a drawing with the given
/// anchors (the children of `xdr:wsDr`). Each `(rId, target, xml)` in
/// `parts` is written at `xl/charts/<target>` and related from the drawing.
pub(super) fn build_xlsx_with_drawing(
    cells: &[(&str, &str)],
    anchors: &str,
    parts: &[(&str, &str, &str)],
) -> Vec<u8> {
    use std::io::Write;
    let base = build_xlsx_bytes("Sheet1", cells);
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&base)).unwrap();
    let mut out = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(&mut out));
        let options = zip::write::SimpleFileOptions::default();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).unwrap();
            let name = entry.name().expect("entry name").into_owned();
            writer.start_file(&name, options).unwrap();
            if name == "xl/worksheets/sheet1.xml" {
                let mut xml = String::new();
                std::io::Read::read_to_string(&mut entry, &mut xml).unwrap();
                writer
                    .write_all(
                        xml.replace("</worksheet>", r#"<drawing r:id="rId1"/></worksheet>"#)
                            .as_bytes(),
                    )
                    .unwrap();
            } else {
                std::io::copy(&mut entry, &mut writer).unwrap();
            }
        }
        writer
            .start_file("xl/worksheets/_rels/sheet1.xml.rels", options)
            .unwrap();
        writer
            .write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/>
</Relationships>"#,
            )
            .unwrap();
        writer
            .start_file("xl/drawings/drawing1.xml", options)
            .unwrap();
        writer
            .write_all(
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"
          xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
          xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{anchors}</xdr:wsDr>"#
                )
                .as_bytes(),
            )
            .unwrap();
        writer
            .start_file("xl/drawings/_rels/drawing1.xml.rels", options)
            .unwrap();
        let mut rels = String::from(
            r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
        );
        for (rid, target, _) in parts {
            let rel_type = if target.starts_with("chartEx") {
                "http://schemas.microsoft.com/office/2014/relationships/chartEx"
            } else {
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart"
            };
            rels.push_str(&format!(
                r#"<Relationship Id="{rid}" Type="{rel_type}" Target="../charts/{target}"/>"#
            ));
        }
        rels.push_str("</Relationships>");
        writer.write_all(rels.as_bytes()).unwrap();
        for (_, target, xml) in parts {
            writer
                .start_file(format!("xl/charts/{target}"), options)
                .unwrap();
            writer.write_all(xml.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
    }
    out
}

/// A two-cell anchor holding a chartEx frame for `rid`, with the
/// "This chart isn't available in your version of Excel" text box Excel
/// writes as its `mc:Fallback`.
fn chartex_anchor_with_fallback(rid: &str, fallback_text: &str) -> String {
    format!(
        r#"<xdr:twoCellAnchor>
  <xdr:from><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
  <xdr:to><xdr:col>9</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>20</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>
  <mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">
    <mc:Choice xmlns:cx1="http://schemas.microsoft.com/office/drawing/2015/9/8/chartex" Requires="cx1">
      <xdr:graphicFrame macro="">
        <xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Chart 1"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>
        <xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm>
        <a:graphic><a:graphicData uri="{CHARTEX_URI}"><cx:chart xmlns:cx="{CHARTEX_URI}" r:id="{rid}"/></a:graphicData></a:graphic>
      </xdr:graphicFrame>
    </mc:Choice>
    <mc:Fallback>
      <xdr:sp macro="" textlink="">
        <xdr:nvSpPr><xdr:cNvPr id="2" name="Chart 1"/><xdr:cNvSpPr><a:spLocks noTextEdit="1"/></xdr:cNvSpPr></xdr:nvSpPr>
        <xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1" cy="1"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
          <a:ln w="9525"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></xdr:spPr>
        <xdr:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{fallback_text}</a:t></a:r></a:p></xdr:txBody>
      </xdr:sp>
    </mc:Fallback>
  </mc:AlternateContent>
  <xdr:clientData/>
</xdr:twoCellAnchor>"#
    )
}

fn sheet_text_box_text(page: &SheetPage) -> String {
    let mut text = String::new();
    for text_box in &page.text_boxes {
        text.push_str(&format!("{:?}", text_box));
    }
    text
}

/// Excel draws the chartEx chart named by `mc:Choice`; the `mc:Fallback`
/// text box is only for readers without chartEx support, so it never
/// prints. Its words used to print in the chart's place.
#[test]
fn chartex_fallback_text_box_is_not_printed() {
    let data = build_xlsx_with_drawing(
        &[("A1", "x")],
        &chartex_anchor_with_fallback("rId1", "fallbackplaceholder"),
        &[("rId1", "chartEx1.xml", "<cx:chartSpace/>")],
    );
    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let page = get_sheet_page(&doc, 0);
    assert!(
        !sheet_text_box_text(page).contains("fallbackplaceholder"),
        "the mc:Fallback text box must not be drawn"
    );
    assert!(page.shapes.is_empty(), "nor its outline");
}

/// A text box under an `mc:AlternateContent` whose Choice is not a chartEx
/// frame is unaffected.
#[test]
fn text_box_outside_chartex_alternate_content_is_kept() {
    let anchor = r#"<xdr:twoCellAnchor>
  <xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
  <xdr:to><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>
  <xdr:sp><xdr:spPr/><xdr:txBody><a:bodyPr/><a:p><a:r><a:t>plainbox</a:t></a:r></a:p></xdr:txBody></xdr:sp>
  <xdr:clientData/>
</xdr:twoCellAnchor>"#;
    let data = build_xlsx_with_drawing(&[("A1", "x")], anchor, &[]);
    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    assert!(sheet_text_box_text(get_sheet_page(&doc, 0)).contains("plainbox"));
}
