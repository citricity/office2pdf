#![cfg(not(target_arch = "wasm32"))]
//! Content drawn across a page edge leaves no hidden copy in the text layer.
//!
//! A merged line, a spilled value, a text box or a chart that crosses a page
//! break or page-column edge is drawn on every page it touches, clipped to
//! that page. The clipped-away part paints nothing, but an extractor that
//! ignores clipping (as `pdf_extract` does, and most others) read its text on
//! every page until the clipped glyphs were left out of the PDF.

use std::io::{Cursor, Write};

use office2pdf::config::{ConvertOptions, Format, Layout};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";

/// Letter portrait, 0.7in side margins: four 20-character columns (A-D) fit
/// a page-column, so column E starts the second one; about 45 default rows
/// fit a page.
const PAGE: &str = r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="1" orientation="portrait"/>"#;
const COLS: &str = r#"<cols><col min="1" max="30" width="20" customWidth="1"/></cols>"#;

/// `count` distinct words `<prefix>aa`, `<prefix>bb`, ..., none a part of another.
fn words(prefix: &str, count: u8) -> Vec<String> {
    (0..count)
        .map(|index| {
            let letter = char::from(b'a' + index);
            format!("{prefix}{letter}{letter}")
        })
        .collect()
}

fn cell(reference: &str, text: &str) -> String {
    format!(r#"<c r="{reference}" t="inlineStr"><is><t>{text}</t></is></c>"#)
}

fn sheet(rows: &str, after_data: &str, drawing: bool) -> String {
    let drawing = if drawing {
        r#"<drawing r:id="rId1"/>"#
    } else {
        ""
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}" xmlns:r="{REL}">{COLS}<sheetData>{rows}</sheetData>{after_data}{PAGE}{drawing}</worksheet>"#
    )
}

/// A one-sheet workbook; `drawing` adds a drawing part and, when it names
/// one, its chart part.
fn workbook(sheet_xml: &str, drawing: Option<(&str, Option<&str>)>) -> Vec<u8> {
    workbook_styled(sheet_xml, drawing, None)
}

/// [`workbook`] with a styles part.
fn workbook_styled(
    sheet_xml: &str,
    drawing: Option<(&str, Option<&str>)>,
    styles_xml: Option<&str>,
) -> Vec<u8> {
    let mut overrides = String::from(
        r#"<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#,
    );
    let mut parts: Vec<(String, String)> = vec![
        (
            "_rels/.rels".into(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml".into(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels".into(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#
            ),
        ),
        ("xl/worksheets/sheet1.xml".into(), sheet_xml.to_string()),
    ];
    if let Some(styles_xml) = styles_xml {
        overrides.push_str(r#"<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#);
        parts.push(("xl/styles.xml".into(), styles_xml.to_string()));
        parts[2].1 = parts[2].1.replace(
            "</Relationships>",
            &format!(r#"<Relationship Id="rId2" Type="{REL}/styles" Target="styles.xml"/></Relationships>"#),
        );
    }
    if let Some((drawing_xml, chart_xml)) = drawing {
        overrides.push_str(r#"<Override PartName="/xl/drawings/drawing1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>"#);
        parts.push((
            "xl/worksheets/_rels/sheet1.xml.rels".into(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#
            ),
        ));
        parts.push(("xl/drawings/drawing1.xml".into(), drawing_xml.to_string()));
        if let Some(chart_xml) = chart_xml {
            overrides.push_str(r#"<Override PartName="/xl/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>"#);
            parts.push((
                "xl/drawings/_rels/drawing1.xml.rels".into(),
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL}/chart" Target="../charts/chart1.xml"/></Relationships>"#
                ),
            ));
            parts.push(("xl/charts/chart1.xml".into(), chart_xml.to_string()));
        }
    }
    parts.push((
        "[Content_Types].xml".into(),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{overrides}</Types>"#
        ),
    ));
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn two_cell_anchor(from: (u32, u32), to: (u32, u32), body: &str) -> String {
    format!(
        "<xdr:twoCellAnchor><xdr:from><xdr:col>{}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>{}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>{body}<xdr:clientData/></xdr:twoCellAnchor>",
        from.0, from.1, to.0, to.1
    )
}

fn drawing(anchor: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><xdr:wsDr xmlns:xdr="{XDR}" xmlns:a="{A}" xmlns:r="{REL}">{anchor}</xdr:wsDr>"#
    )
}

/// What a clip-blind extractor reads on each page, whitespace removed: the
/// reader spaces out some glyph runs letter by letter.
fn page_texts(xlsx: &[u8]) -> Vec<String> {
    let result = office2pdf::convert_bytes(xlsx, Format::Xlsx, &ConvertOptions::default())
        .expect("the workbook should convert");
    pdf_extract::extract_text_from_mem_by_pages(&result.pdf)
        .expect("the PDF should read")
        .into_iter()
        .map(|page| page.split_whitespace().collect())
        .collect()
}

/// The 1-based pages whose text holds `word`, once per copy.
fn pages_with(pages: &[String], word: &str) -> Vec<usize> {
    pages
        .iter()
        .enumerate()
        .flat_map(|(index, page)| std::iter::repeat_n(index + 1, page.matches(word).count()))
        .collect()
}

#[test]
fn a_merged_line_across_a_page_column_edge_reads_each_word_where_it_shows() {
    // C1:F1 spans the edge between page-columns 1 (A-D) and 2 (E-H).
    let line = words("Merge", 12);
    let rows = format!(
        r#"<row r="1">{}</row><row r="3">{}{}</row>"#,
        cell("C1", &line.join(" ")),
        cell("A3", "Anchor"),
        cell("H3", "Far")
    );
    let xlsx = workbook(
        &sheet(
            &rows,
            r#"<mergeCells count="1"><mergeCell ref="C1:F1"/></mergeCells>"#,
            false,
        ),
        None,
    );
    let pages = page_texts(&xlsx);
    assert_eq!(pages_with(&pages, "Anchor"), [1]);
    assert_eq!(pages_with(&pages, "Far"), [2]);
    assert_eq!(
        pages_with(&pages, &line[0]),
        [1],
        "the line's start prints on page 1 only"
    );
    assert_eq!(
        pages_with(&pages, &line[10]),
        [2],
        "its end prints on page 2 only"
    );
    for word in &line {
        assert!(
            pages_with(&pages, word).len() <= 1,
            "{word}: {:?}",
            pages_with(&pages, word)
        );
    }
}

#[test]
fn spilled_text_continued_onto_the_next_page_column_reads_each_word_where_it_shows() {
    // D1 is page-column 1's last column; its text spills on into E1 and on.
    let line = words("Spill", 12);
    let rows = format!(
        r#"<row r="1">{}</row><row r="3">{}{}</row>"#,
        cell("D1", &line.join(" ")),
        cell("A3", "Anchor"),
        cell("H3", "Far")
    );
    let pages = page_texts(&workbook(&sheet(&rows, "", false), None));
    assert_eq!(pages_with(&pages, &line[0]), [1]);
    assert_eq!(pages_with(&pages, &line[11]), [2]);
}

#[test]
fn a_text_box_across_a_page_column_edge_reads_each_word_where_it_shows() {
    // The insets keep every word clear of the edge: one cut by it reads on
    // both pages.
    let text = words("Boxw", 16);
    let shape = format!(
        r#"<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="4" name="TextBox 1"/><xdr:cNvSpPr txBox="1"/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr><xdr:txBody><a:bodyPr wrap="square" lIns="50800" rIns="50800"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1400"/><a:t>{}</a:t></a:r></a:p></xdr:txBody></xdr:sp>"#,
        text.join(" ")
    );
    // C2:F9 spans the edge between page-columns 1 and 2.
    let anchor = two_cell_anchor((2, 1), (6, 8), &shape);
    let rows = format!(
        r#"<row r="1">{}{}</row>"#,
        cell("A1", "Anchor"),
        cell("H1", "Far")
    );
    let pages = page_texts(&workbook(
        &sheet(&rows, "", true),
        Some((&drawing(&anchor), None)),
    ));
    assert_eq!(pages_with(&pages, &text[0]), [1]);
    assert_eq!(pages_with(&pages, &text[15]), [2]);
    for word in &text {
        assert!(
            pages_with(&pages, word).len() <= 1,
            "{word}: {:?}",
            pages_with(&pages, word)
        );
    }
}

#[test]
fn a_chart_across_a_page_break_reads_its_labels_on_the_page_they_print_on() {
    // Its data is in another workbook, so it prints from the cache.
    let chart = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><c:chartSpace xmlns:c="{C}" xmlns:a="{A}" xmlns:r="{REL}"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Charttitle</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:autoTitleDeleted val="0"/><c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:ser><c:idx val="0"/><c:order val="0"/><c:cat><c:strRef><c:f>[1]Sheet1!$A$1:$A$2</c:f><c:strCache><c:ptCount val="2"/><c:pt idx="0"><c:v>Catjan</c:v></c:pt><c:pt idx="1"><c:v>Catfeb</c:v></c:pt></c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>[1]Sheet1!$B$1:$B$2</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:crossAx val="1"/></c:valAx></c:plotArea><c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#
    );
    let frame = format!(
        r#"<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Chart 1"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="{C}"><c:chart xmlns:c="{C}" r:id="rId1"/></a:graphicData></a:graphic></xdr:graphicFrame>"#
    );
    // B37:D59: the title prints above the page break near row 45, the
    // category axis below it.
    let anchor = two_cell_anchor((1, 36), (3, 58), &frame);
    let rows: String = (1..70)
        .map(|row| format!(r#"<row r="{row}">{}</row>"#, cell(&format!("A{row}"), "x")))
        .collect();
    let pages = page_texts(&workbook(
        &sheet(&rows, "", true),
        Some((&drawing(&anchor), Some(&chart))),
    ));
    assert_eq!(pages_with(&pages, "Charttitle"), [1]);
    assert_eq!(pages_with(&pages, "Catjan"), [2]);
    assert_eq!(pages_with(&pages, "Catfeb"), [2]);
}

/// A line cut at both edges of its cell shows the letters Windows Excel's own
/// export shows: it cuts them half a gridline inside the cell. One unit
/// further out, a sliver of one more letter shows.
#[test]
fn windows_cuts_a_cells_line_half_a_gridline_inside_its_edges() {
    let alphabet = "abcdefghijklmnopqrstuvwxyz0123456789";
    // Excel's letters in the middle column, with the cells beside it filled.
    for (alignment, width, expected) in [
        ("right", "12.7109375", "xyz0123456789"),
        ("center", "8.43", "opqrstuvw"),
    ] {
        let rows = format!(
            r#"<row r="1">{}<c r="B1" s="1" t="inlineStr"><is><t>{alphabet}</t></is></c>{}</row>"#,
            cell("A1", "_"),
            cell("C1", "_")
        );
        let body = sheet(&rows, "", false).replace(
            COLS,
            &format!(r#"<cols><col min="2" max="2" width="{width}" customWidth="1"/></cols>"#),
        );
        let styles = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="{alignment}"/></xf></cellXfs></styleSheet>"#
        );
        let options = ConvertOptions {
            layout: Layout::Windows,
            ..ConvertOptions::default()
        };
        let result = office2pdf::convert_bytes(
            &workbook_styled(&body, None, Some(&styles)),
            Format::Xlsx,
            &options,
        )
        .expect("the workbook should convert");
        let text: String = pdf_extract::extract_text_from_mem(&result.pdf)
            .expect("the PDF should read")
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert_eq!(text, format!("_{expected}_"), "{alignment}");
    }
}
