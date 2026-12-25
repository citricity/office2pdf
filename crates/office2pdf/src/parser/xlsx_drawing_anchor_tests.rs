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

// ----- The printed range reaches the drawings (issue #2519) -----

/// Cells A1:B3, like the issue's repro workbooks.
fn three_row_sheet(sheet: &mut umya_spreadsheet::Worksheet) {
    for (cell, value) in [
        ("A1", "Item"),
        ("B1", "Count"),
        ("A2", "First"),
        ("B2", "1"),
        ("A3", "Second"),
        ("B3", "2"),
    ] {
        sheet.get_cell_mut(cell).set_value(value);
    }
}

/// `data` with printed gridlines, so every page-column of the printed range
/// prints even where it holds no cell ink.
fn with_gridlines(data: &[u8]) -> Vec<u8> {
    with_print_option(data, "gridLines")
}

/// `data` with the switch `option` of its sheet's print options on.
fn with_print_option(data: &[u8], option: &str) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).expect("readable zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).expect("readable entry");
        let name = entry.name().expect("entry name should decode").into_owned();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).expect("readable entry body");
        if name == "xl/worksheets/sheet1.xml" {
            bytes = String::from_utf8(bytes)
                .expect("sheet is utf-8")
                .replace(
                    "<pageMargins",
                    &format!(r#"<printOptions {option}="1"/><pageMargins"#),
                )
                .into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("writable entry");
        std::io::Write::write_all(&mut out, &bytes).expect("writable entry body");
    }
    out.finish().expect("finished zip").into_inner()
}

/// Every printed column of the first page-row, across its page-columns.
fn printed_column_widths(doc: &Document) -> Vec<f64> {
    let pages = sheet_pages(doc);
    pages
        .iter()
        .flat_map(|page| page.table.column_widths.iter().copied())
        .collect()
}

fn two_cell_picture(from: (u32, u32), to: (u32, u32)) -> String {
    format!(
        "<xdr:twoCellAnchor>{}{}{PICTURE}<xdr:clientData/></xdr:twoCellAnchor>",
        from_cell(from.0, from.1),
        to_cell(to.0, to.1),
    )
}

/// A picture anchored M3:P13, right of the last printed column B: Excel
/// prints columns A:P, so the picture gets the page-columns it needs.
#[test]
fn printed_columns_reach_a_two_cell_picture_right_of_the_cells() {
    let data = with_drawing(
        &workbook(three_row_sheet),
        &two_cell_picture((12, 2), (15, 12)),
    );
    let doc = parse(&with_gridlines(&data));
    assert_eq!(printed_column_widths(&doc).len(), 16, "A:P print");
    assert!(sheet_pages(&doc).len() > 1);
}

/// A one-cell anchor reaches the column its extent ends in, measured on the
/// printed columns from its `from` corner.
#[test]
fn printed_columns_reach_a_one_cell_picture_by_its_extent() {
    let extent_pt: f64 = 4.8 * 72.0;
    let anchors: String = format!(
        r#"<xdr:oneCellAnchor>{}<xdr:ext cx="{}" cy="{}"/>{PICTURE}<xdr:clientData/></xdr:oneCellAnchor>"#,
        from_cell(11, 0),
        emu(extent_pt),
        emu(2.9 * 72.0),
    );
    let doc = parse(&with_gridlines(&with_drawing(
        &workbook(three_row_sheet),
        &anchors,
    )));
    let widths: Vec<f64> = printed_column_widths(&doc);
    let right_pt: f64 = widths[..11].iter().sum::<f64>() + extent_pt;
    let mut edge_pt: f64 = 0.0;
    let holding: usize = widths
        .iter()
        .position(|width| {
            edge_pt += width;
            edge_pt > right_pt
        })
        .expect("the printed columns reach the picture's right edge")
        + 1;
    assert_eq!(widths.len(), holding, "the range ends at that column");
    assert!(widths.len() > 12);
}

/// A text box anchored B61:F65, below the last printed row 3: Excel prints
/// rows 1:66.
#[test]
fn printed_rows_reach_a_text_box_below_the_cells() {
    let anchors: String = format!(
        "<xdr:twoCellAnchor>{}{}{}<xdr:clientData/></xdr:twoCellAnchor>",
        from_cell(1, 60),
        to_cell(5, 65),
        text_box("Below"),
    );
    let doc = parse(&with_drawing(&workbook(three_row_sheet), &anchors));
    assert_eq!(sheet_pages(&doc)[0].table.rows.len(), 66);
}

/// A print area bounds what prints, drawings included.
#[test]
fn a_print_area_keeps_its_range_with_a_drawing_outside_it() {
    let data = with_drawing(
        &workbook(|sheet| {
            three_row_sheet(sheet);
            sheet
                .add_defined_name("_xlnm.Print_Area", "Sheet1!$A$1:$B$3")
                .unwrap();
        }),
        &two_cell_picture((12, 40), (15, 50)),
    );
    let doc = parse(&data);
    assert_eq!(printed_column_widths(&doc).len(), 2);
    assert_eq!(sheet_pages(&doc)[0].table.rows.len(), 3);
}

/// Each print area prints the drawings that reach into it, placed from its
/// own corner, and no others. They were placed from A1 and all printed.
#[test]
fn a_print_area_places_its_drawings_from_its_own_corner() {
    let data = with_drawing(
        &workbook(|sheet| {
            for row in 1..=30 {
                sheet.get_cell_mut((1, row)).set_value("x");
            }
            sheet.get_column_dimension_mut("B").set_width(30.0);
            sheet
                .add_defined_name(
                    "_xlnm.Print_Area",
                    "Sheet1!$C$11:$E$15,Sheet1!$A$1:$B$3,Sheet1!$D$12:$E$15",
                )
                .unwrap();
        }),
        &two_cell_picture((2, 12), (4, 14)),
    );
    let doc = parse(&data);
    let pages = sheet_pages(&doc);
    assert_eq!(pages.len(), 3);
    let row_pt: f64 = pages[0].table.rows[0].height.expect("a fixed row");
    let column_pt: f64 = pages[0].table.column_widths[0];
    let whole = &pages[0].images[0];
    assert!(whole.x_offset_pt.abs() < 0.01, "{}", whole.x_offset_pt);
    assert!((whole.y_offset_pt - 2.0 * row_pt).abs() < 0.01);
    assert!(whole.clip_window.is_none());
    assert!(pages[1].images.is_empty());
    let cut = &pages[2].images[0];
    assert!((cut.x_offset_pt + column_pt).abs() < 0.01);
    assert!((cut.y_offset_pt - row_pt).abs() < 0.01);
    assert!(cut.clip_window.is_some_and(|window| window.left_pt == 0.0));
}

/// A sheet holding only a picture far below the first page prints it on
/// the page-row it reaches, measured from that page's top, as Excel pages a
/// drawing-only sheet down its rows.
#[test]
fn drawing_only_sheet_pages_down_to_its_drawings() {
    let doc = parse(&with_drawing(
        &workbook(|_| {}),
        &two_cell_picture((1, 100), (3, 104)),
    ));
    let pages = sheet_pages(&doc);
    assert!(pages.len() > 1, "the picture's page-row prints");
    let with_picture: Vec<&&SheetPage> = pages.iter().filter(|p| !p.images.is_empty()).collect();
    assert_eq!(with_picture.len(), 1);
    let page = with_picture[0];
    let printable_pt: f64 = page.size.height - page.margins.top - page.margins.bottom;
    let image = &page.images[0];
    assert!(
        image.y_offset_pt >= 0.0 && image.y_offset_pt < printable_pt,
        "y {} on a {printable_pt}pt page",
        image.y_offset_pt
    );
}

/// A drawing crossing a page-row's bottom edge prints on both page-rows.
#[test]
fn drawing_only_sheet_continues_a_drawing_across_a_page_row() {
    let doc = parse(&with_drawing(
        &workbook(|_| {}),
        &two_cell_picture((1, 30), (3, 70)),
    ));
    let pages = sheet_pages(&doc);
    assert_eq!(pages.len(), 2);
    assert!(pages.iter().all(|page| page.images.len() == 1));
    assert!(pages[1].images[0].y_offset_pt < 0.0, "continued from above");
}

// ----- Drawings past the first page-column -----

/// Numbers in A1:J20, wide enough to print over two page-columns.
fn two_page_column_sheet(sheet: &mut umya_spreadsheet::Worksheet) {
    for row in 1..=20u32 {
        for col in 1..=10u32 {
            sheet
                .get_cell_mut((col, row))
                .set_value_number(f64::from(row * 10 + col));
        }
    }
}

/// A picture wholly in the second page-column prints there, and a text box
/// crossing the page-column edge prints on both, clipped to each window, as
/// Excel prints them. Every picture, text box and shape stayed on the first
/// page-column, painted past its right edge.
#[test]
fn drawings_print_on_the_page_columns_they_reach() {
    let anchors: String = format!(
        "{}<xdr:twoCellAnchor>{}{}{}<xdr:clientData/></xdr:twoCellAnchor>",
        two_cell_picture((11, 4), (16, 21)),
        from_cell(5, 24),
        to_cell(12, 30),
        text_box("Crossing"),
    );
    let doc = parse(&with_drawing(&workbook(two_page_column_sheet), &anchors));
    let pages = sheet_pages(&doc);
    assert_eq!(pages.len(), 2);
    let first_width: f64 = pages[0].table.column_widths.iter().sum();

    assert!(pages[0].images.is_empty(), "the picture is not on page 1");
    assert_eq!(pages[1].images.len(), 1, "the picture prints on page 2");
    let image = &pages[1].images[0];
    assert!(image.x_offset_pt >= 0.0);
    assert!(image.clip_window.is_none(), "it fits its page-column");

    let on_first = &pages[0].text_boxes[0];
    let continued = &pages[1].text_boxes[0];
    assert!(on_first.x_offset_pt + on_first.width > first_width);
    assert!(on_first.clip_window.is_some());
    assert!(
        close(continued.x_offset_pt, on_first.x_offset_pt - first_width),
        "continued shifted left by the first page-column's width"
    );
    assert!(continued.clip_window.is_some());
}

/// A page-column holding only a picture still prints.
#[test]
fn a_last_page_column_holding_only_a_picture_prints() {
    let data = with_drawing(
        &workbook(three_row_sheet),
        &two_cell_picture((12, 2), (15, 12)),
    );
    let pages_doc = parse(&data);
    let pages = sheet_pages(&pages_doc);
    assert!(pages.len() > 1);
    assert!(!pages.last().unwrap().images.is_empty());
}

/// Windows Excel ends a last page-column that holds drawings and no cells at
/// the lowest page-row they reach: a picture, shape or chart in the first
/// rows of a three-page sheet prints one page of it, one down to row 60 two.
/// A drawing that ends on the page-column's own edge counts alike. We printed
/// the page-column on every page-row.
#[test]
fn a_last_page_column_ends_at_its_drawings_on_windows() {
    // Nine default columns of 51.6pt fit the page.
    let edge: u32 = 9;
    let pages_with = |(from_row, to_col, to_row): (u32, u32, u32)| {
        let data = with_drawing(
            &workbook(|sheet| {
                for row in 1..=120u32 {
                    sheet.get_cell_mut((1, row)).set_value("x");
                }
            }),
            &two_cell_picture((1, from_row), (to_col, to_row)),
        );
        crate::convert_bytes(&data, crate::config::Format::Xlsx, &{
            let mut options = windows_options();
            options.max_page_columns = None;
            options
        })
        .expect("workbook converts")
        .metrics
        .expect("a conversion reports its metrics")
        .page_count
    };
    assert_eq!(
        pages_with((1, edge - 1, 5)),
        3,
        "the first page-column alone"
    );
    assert_eq!(pages_with((1, edge + 1, 5)), 4);
    assert_eq!(pages_with((1, edge, 5)), 4);
    assert_eq!(pages_with((1, edge + 1, 60)), 5);
}

// ----- Drawings below the first page of a sheet with cells -----

/// The text of each page `data` converts to.
fn page_texts(data: &[u8]) -> Vec<String> {
    let result = crate::convert_bytes(
        data,
        crate::config::Format::Xlsx,
        &ConvertOptions::default(),
    )
    .expect("workbook converts");
    pdf_extract::extract_text_from_mem_by_pages(&result.pdf).expect("PDF text extracts")
}

/// A text box anchored B61:F65, below the rows the first page holds, prints
/// on the page that holds those rows, as Excel prints it. The drawing layer
/// painted every drawing on the sheet's first page only, so it fell off
/// that page's bottom edge and the page added for its rows came out blank.
#[test]
fn a_drawing_below_the_first_page_prints_on_the_page_holding_its_rows() {
    let anchors: String = format!(
        "<xdr:twoCellAnchor>{}{}{}<xdr:clientData/></xdr:twoCellAnchor>",
        from_cell(1, 60),
        to_cell(5, 65),
        text_box("Lowermost"),
    );
    let pages = page_texts(&with_drawing(&workbook(three_row_sheet), &anchors));
    assert_eq!(pages.len(), 2);
    assert!(!pages[0].contains("Lowermost"));
    assert!(pages[1].contains("Lowermost"), "page 2: {:?}", pages[1]);
}

/// A drawing crossing a page break prints on both pages, clipped at the
/// break and continued below it.
#[test]
fn a_drawing_crossing_a_page_break_continues_on_the_next_page() {
    // Rows 30 to 70 cross the first page's bottom whatever the row pitch.
    let anchors: String = format!(
        "<xdr:twoCellAnchor>{}{}{}<xdr:clientData/></xdr:twoCellAnchor>",
        from_cell(1, 29),
        to_cell(5, 70),
        text_box("Spanning"),
    );
    let data = with_drawing(&workbook(three_row_sheet), &anchors);
    let doc = parse(&data);
    let page = sheet_pages(&doc)[0];
    let printable_pt: f64 = page.size.height - page.margins.top - page.margins.bottom;
    let text_box = &page.text_boxes[0];
    assert!(text_box.y_offset_pt < printable_pt);
    assert!(text_box.y_offset_pt + text_box.height > printable_pt);

    let typst = crate::render::typst_gen::generate_typst(&doc)
        .expect("typst generates")
        .source;
    assert!(typst.contains("-rows-t>"), "the grid's rows carry markers");
    assert!(typst.contains("-rows-b>"));
    let pages = page_texts(&data);
    assert_eq!(pages.len(), 2);
    assert!(
        pages[0].contains("Spanning"),
        "the box's text sits on page 1"
    );
}

// ----- turned pictures (round 3) -----

/// A picture whose `a:xfrm` turns it by `rot` sixty-thousandths of a degree.
fn turned_picture(from: (u32, u32), to: (u32, u32), rot: i64) -> String {
    format!(
        r#"<xdr:twoCellAnchor editAs="oneCell">{}{}<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="2" name="Picture 1"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm rot="{rot}"><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic><xdr:clientData/></xdr:twoCellAnchor>"#,
        from_cell(from.0, from.1),
        to_cell(to.0, to.1),
    )
}

/// Excel turns a picture by its `a:xfrm rot` about the anchor box's centre
/// (Windows Excel, a 30 degree picture). It printed upright.
#[test]
fn a_turned_picture_prints_turned_in_its_anchor_box() {
    let upright = with_drawing(
        &workbook(three_row_sheet),
        &two_cell_picture((3, 2), (6, 8)),
    );
    let turned = with_drawing(
        &workbook(three_row_sheet),
        &turned_picture((3, 2), (6, 8), 30 * 60_000),
    );
    let upright_image = sheet_pages(&parse(&upright))[0].images[0].clone();
    let image = sheet_pages(&parse(&turned))[0].images[0].clone();
    assert_eq!(image.image.rotation_deg, Some(30.0));
    assert!(close(
        image.image.width.unwrap(),
        upright_image.image.width.unwrap()
    ));
    assert!(close(
        image.image.height.unwrap(),
        upright_image.image.height.unwrap()
    ));
    assert!(close(image.x_offset_pt, upright_image.x_offset_pt));
    assert!(close(image.y_offset_pt, upright_image.y_offset_pt));
}

/// A picture turned 90 degrees is anchored by the box it fills once turned:
/// Excel lays it out with the anchor's sides swapped about the anchor's
/// centre and then turns it, so it fills the anchor (Windows Excel).
#[test]
fn a_quarter_turned_picture_fills_its_anchor_with_its_sides_swapped() {
    let upright = with_drawing(
        &workbook(three_row_sheet),
        &two_cell_picture((3, 2), (5, 12)),
    );
    let turned = with_drawing(
        &workbook(three_row_sheet),
        &turned_picture((3, 2), (5, 12), 90 * 60_000),
    );
    let box_image = sheet_pages(&parse(&upright))[0].images[0].clone();
    let image = sheet_pages(&parse(&turned))[0].images[0].clone();
    let (w, h) = (
        box_image.image.width.unwrap(),
        box_image.image.height.unwrap(),
    );
    assert!(h > w, "the anchor box is tall");
    assert!(
        close(image.image.width.unwrap(), h),
        "laid out as wide as the box is tall"
    );
    assert!(close(image.image.height.unwrap(), w));
    let centre_x = image.x_offset_pt + image.image.width.unwrap() / 2.0;
    let centre_y = image.y_offset_pt + image.image.height.unwrap() / 2.0;
    assert!(close(centre_x, box_image.x_offset_pt + w / 2.0));
    assert!(close(centre_y, box_image.y_offset_pt + h / 2.0));
}

/// Excel's printed range reaches the corners of a turned picture, not just
/// its anchor box (Windows Excel prints the extra page-column): a tall
/// picture over D3:E20 turned 40 degrees reaches past column F.
#[test]
fn printed_columns_reach_a_turned_pictures_corners() {
    let upright = with_drawing(
        &workbook(three_row_sheet),
        &two_cell_picture((3, 2), (5, 20)),
    );
    let turned = with_drawing(
        &workbook(three_row_sheet),
        &turned_picture((3, 2), (5, 20), 40 * 60_000),
    );
    let upright_cols = printed_column_widths(&parse(&with_gridlines(&upright))).len();
    let turned_cols = printed_column_widths(&parse(&with_gridlines(&turned))).len();
    assert_eq!(upright_cols, 6, "A:F hold the anchor box");
    assert!(
        turned_cols > upright_cols,
        "the turned corners reach past F ({turned_cols} columns)"
    );
}

// ----- Office add-in frames (round 3) -----

/// An Office add-in frame: an `mc:Choice Requires="we"` graphic frame with
/// a picture in its `mc:Fallback`.
fn add_in_frame(from: (u32, u32), to: (u32, u32)) -> String {
    format!(
        r#"<xdr:twoCellAnchor>{}{}<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:we="http://schemas.microsoft.com/office/webextensions/webextension/2010/11" Requires="we"><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="WebExtension 1"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/webextensions/webextension/2010/11"><we:webextensionref r:id="rId9"/></a:graphicData></a:graphic></xdr:graphicFrame></mc:Choice><mc:Fallback><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="2" name="WebExtension 1"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic></mc:Fallback></mc:AlternateContent><xdr:clientData/></xdr:twoCellAnchor>"#,
        from_cell(from.0, from.1),
        to_cell(to.0, to.1),
    )
}

/// Windows Excel prints an Office add-in frame as an 11.52pt icon at the
/// frame's centre, whatever the frame's size, not its fallback picture
/// stretched over the frame. The frame still reaches its cells.
#[test]
fn an_add_in_frame_prints_a_small_icon_at_its_centre() {
    let frame = with_drawing(
        &workbook(three_row_sheet),
        &two_cell_picture((1, 10), (8, 40)),
    );
    let add_in = with_drawing(&workbook(three_row_sheet), &add_in_frame((1, 10), (8, 40)));
    let frame_image = sheet_pages(&parse(&frame))[0].images[0].clone();
    let image = sheet_pages(&parse(&add_in))[0].images[0].clone();
    assert!(close(image.image.width.unwrap(), 11.52));
    assert!(close(image.image.height.unwrap(), 11.52));
    let frame_centre_x = frame_image.x_offset_pt + frame_image.image.width.unwrap() / 2.0;
    let frame_centre_y = frame_image.y_offset_pt + frame_image.image.height.unwrap() / 2.0;
    assert!(close(image.x_offset_pt + 5.76, frame_centre_x));
    assert!(close(image.y_offset_pt + 5.76, frame_centre_y));
    assert_eq!(
        printed_column_widths(&parse(&with_gridlines(&add_in))).len(),
        printed_column_widths(&parse(&with_gridlines(&frame))).len(),
        "the frame's columns print as a picture's would"
    );
}

// ----- Vertical text in text boxes (round 3) -----

/// A text box's `a:bodyPr vert` turns its text a quarter: `vert` and
/// `eaVert` read down, `vert270` up. It was not read, so the text printed
/// upright.
#[test]
fn a_text_boxs_vertical_text_is_read() {
    let anchors: String = ["vert", "eaVert", "vert270", "horz"]
        .iter()
        .enumerate()
        .map(|(index, vert)| {
            let col = 1 + 2 * index as u32;
            format!(
                "<xdr:twoCellAnchor>{}{}{}<xdr:clientData/></xdr:twoCellAnchor>",
                from_cell(col, 1),
                to_cell(col + 1, 8),
                text_box("Note").replace("<a:bodyPr/>", &format!(r#"<a:bodyPr vert="{vert}"/>"#)),
            )
        })
        .collect();
    let data = with_drawing(
        &workbook(|sheet| {
            sheet.get_cell_mut("A1").set_value("Data");
        }),
        &anchors,
    );
    let doc = parse(&data);
    let turns: Vec<Option<f64>> = sheet_pages(&doc)[0]
        .text_boxes
        .iter()
        .map(|text_box| text_box.text_rotation_deg)
        .collect();
    assert_eq!(turns, vec![Some(90.0), Some(90.0), Some(-90.0), None]);
}

// ----- Turned shapes (round 4) -----

/// A filled preset shape whose `a:xfrm` turns it by `rot` sixty-thousandths
/// of a degree, with an empty `a:ext` as Excel sometimes saves it.
fn turned_shape(from: (u32, u32), to: (u32, u32), rot: i64) -> String {
    format!(
        r#"<xdr:twoCellAnchor>{}{}<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="4" name="Arrow 1"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:xfrm rot="{rot}"><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></a:xfrm><a:prstGeom prst="downArrow"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill></xdr:spPr></xdr:sp><xdr:clientData/></xdr:twoCellAnchor>"#,
        from_cell(from.0, from.1),
        to_cell(to.0, to.1),
    )
}

/// A shape turned 45 to 135 degrees (or 225 to 315) is anchored by the box
/// it fills once turned, as a picture is: Excel lays the shape out with the
/// anchor's sides swapped about the anchor's centre, then turns it (Windows
/// Excel: a down arrow turned 270 degrees over a wide anchor prints as a
/// right arrow filling it). The shape was laid out in the anchor box itself,
/// so it printed turned across it, tall and narrow.
#[test]
fn a_quarter_turned_shape_fills_its_anchor_with_its_sides_swapped() {
    let anchors: String = [0, 270, 30, 100]
        .into_iter()
        .map(|degrees| turned_shape((1, 1), (9, 4), degrees * 60_000))
        .collect();
    let data = with_drawing(
        &workbook(|sheet| {
            sheet.get_cell_mut("A1").set_value("Data");
        }),
        &anchors,
    );
    let doc = parse(&data);
    let boxes = &sheet_pages(&doc)[0].text_boxes;
    assert_eq!(boxes.len(), 4);
    let upright = &boxes[0];
    let (w, h) = (upright.width, upright.height);
    assert!(w > h, "the anchor box is wide");
    for (index, swapped) in [(1, true), (2, false), (3, true)] {
        let turned = &boxes[index];
        let (tw, th) = if swapped { (h, w) } else { (w, h) };
        assert!(
            close(turned.width, tw) && close(turned.height, th),
            "box {index}: {} x {}",
            turned.width,
            turned.height
        );
        let centre_x = turned.x_offset_pt + turned.width / 2.0;
        let centre_y = turned.y_offset_pt + turned.height / 2.0;
        assert!(
            close(centre_x, upright.x_offset_pt + w / 2.0),
            "box {index}"
        );
        assert!(
            close(centre_y, upright.y_offset_pt + h / 2.0),
            "box {index}"
        );
    }
}

// ----- Text boxes on a scaled sheet (round 4) -----

/// Excel prints a sheet's drawings at the sheet's print scale, text boxes
/// and shapes as well as pictures and charts: on a sheet printed at 50% a
/// text box comes down to half its size, half its distance from the sheet's
/// corner, and its text to half its size (Windows Excel). The text box
/// printed at full size where the full-size sheet would put it.
#[test]
fn a_text_box_shrinks_with_its_scaled_sheet() {
    let anchors: String = format!(
        "<xdr:twoCellAnchor>{}{}{}<xdr:clientData/></xdr:twoCellAnchor>",
        from_cell(2, 4),
        to_cell(5, 10),
        text_box("Note").replace("<a:r>", r#"<a:r><a:rPr sz="1200"/>"#),
    );
    let placed = |scale: u32| {
        let data = with_drawing(
            &workbook(|sheet| {
                sheet.get_cell_mut("A1").set_value("Data");
                sheet.get_page_setup_mut().set_scale(scale);
            }),
            &anchors,
        );
        let doc = parse(&data);
        sheet_pages(&doc)[0].text_boxes[0].clone()
    };
    let full = placed(100);
    let half = placed(50);
    assert!(
        close(half.x_offset_pt, full.x_offset_pt / 2.0),
        "{}",
        half.x_offset_pt
    );
    assert!(
        close(half.y_offset_pt, full.y_offset_pt / 2.0),
        "{}",
        half.y_offset_pt
    );
    assert!(close(half.width, full.width / 2.0), "{}", half.width);
    assert!(close(half.height, full.height / 2.0), "{}", half.height);
    let size = |text_box: &crate::ir::SheetTextBox| text_box.paragraphs[0].runs[0].style.font_size;
    assert_eq!(size(&full), Some(12.0));
    assert_eq!(size(&half), Some(6.0));
}

/// What a paragraph states in points comes down with its scaled sheet too.
#[test]
fn a_text_boxes_indents_and_gaps_shrink_with_its_scaled_sheet() {
    let anchors: String = format!(
        "<xdr:twoCellAnchor>{}{}{}<xdr:clientData/></xdr:twoCellAnchor>",
        from_cell(2, 4),
        to_cell(5, 10),
        text_box("Note").replace(
            "<a:r>",
            r#"<a:r><a:t>First</a:t></a:r></a:p><a:p><a:pPr marL="457200" indent="-228600"><a:lnSpc><a:spcPts val="1400"/></a:lnSpc><a:spcBef><a:spcPts val="600"/></a:spcBef><a:tabLst><a:tab pos="914400" algn="l"/></a:tabLst></a:pPr><a:r>"#
        ),
    );
    let style = |scale: u32| {
        let data = with_drawing(
            &workbook(|sheet| {
                sheet.get_cell_mut("A1").set_value("Data");
                sheet.get_page_setup_mut().set_scale(scale);
            }),
            &anchors,
        );
        let doc = parse(&data);
        sheet_pages(&doc)[0].text_boxes[0].paragraphs[1]
            .style
            .clone()
    };
    for (scale, share) in [(100, 1.0), (50, 0.5)] {
        let style = style(scale);
        assert_eq!(style.indent_left, Some(36.0 * share));
        assert_eq!(style.indent_first_line, Some(-18.0 * share));
        assert_eq!(style.space_before, Some(6.0 * share));
        assert!(
            matches!(style.line_spacing, Some(crate::ir::LineSpacing::Exact(points)) if close(points, 14.0 * share)),
            "{:?}",
            style.line_spacing
        );
    }
}

/// Windows Excel pages a sheet holding only an Office add-in frame by the
/// frame's cells, as it would a picture there, though it prints only the
/// small icon: a frame reaching past the first page-column prints a second,
/// blank page. Paging by the icon alone printed one page.
#[test]
fn an_add_in_frame_on_a_drawing_only_sheet_pages_by_its_frame() {
    let picture = parse(&with_drawing(
        &workbook(|_| {}),
        &two_cell_picture((3, 5), (12, 33)),
    ));
    let add_in = parse(&with_drawing(
        &workbook(|_| {}),
        &add_in_frame((3, 5), (12, 33)),
    ));
    assert_eq!(sheet_pages(&picture).len(), 2, "the frame spans two pages");
    assert_eq!(sheet_pages(&add_in).len(), sheet_pages(&picture).len());
    let icons: usize = sheet_pages(&add_in)
        .iter()
        .map(|page| page.images.len())
        .sum();
    assert_eq!(icons, 1, "only the icon prints");
}

// ----- A drawing crossing the last column that fits the page -----

/// A picture from column B, the default column width it starts at, and how
/// many default columns fit the printable width.
fn default_column_pitch() -> (f64, usize, f64) {
    let doc = parse(&with_drawing(
        &workbook(|_| {}),
        &two_cell_picture((1, 1), (2, 2)),
    ));
    let page = sheet_pages(&doc)[0];
    let column_pt: f64 = page.images[0].x_offset_pt;
    let printable_pt: f64 = page.size.width - page.margins.left - page.margins.right;
    let fitting: usize = (printable_pt / column_pt).floor() as usize;
    (column_pt, fitting, printable_pt)
}

/// A picture ending inside the first column that no longer fits the page,
/// though short of the printable width, as two-cell anchor XML.
fn picture_past_last_fitting_column(from_row: u32, to_row: u32) -> String {
    let (column_pt, fitting, printable_pt) = default_column_pitch();
    let overhang_pt: f64 = (printable_pt - fitting as f64 * column_pt) / 2.0;
    assert!(
        overhang_pt > 1.0,
        "room between the last column and the edge"
    );
    format!(
        "<xdr:twoCellAnchor>{}<xdr:to><xdr:col>{fitting}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{to_row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>{PICTURE}<xdr:clientData/></xdr:twoCellAnchor>",
        from_cell(fitting as u32 - 3, from_row),
        emu(overhang_pt),
    )
}

/// A drawing-only sheet whose picture ends in the column past the last one
/// that fits the page prints a second page-column for that part, even
/// though the picture ends within the printable width: Excel ends a
/// page-column at the last column that fits, and the drawing reaches the
/// next. office2pdf compared the drawing with the printable width alone.
#[test]
fn drawing_only_sheet_pages_a_drawing_past_the_last_fitting_column() {
    let doc = parse(&with_drawing(
        &workbook(|_| {}),
        &picture_past_last_fitting_column(2, 8),
    ));
    let pages = sheet_pages(&doc);
    assert_eq!(pages.len(), 2, "the overhang gets a page-column");
    assert!(pages.iter().all(|page| page.images.len() == 1));
    assert!(
        pages[1].images[0].x_offset_pt < 0.0,
        "continued from the left"
    );
}

/// The same on a sheet with cells: the printed range reaches the picture's
/// last column, so that column prints on a second page-column.
#[test]
fn sheet_with_cells_pages_a_drawing_past_the_last_fitting_column() {
    let doc = parse(&with_drawing(
        &workbook(three_row_sheet),
        &picture_past_last_fitting_column(2, 8),
    ));
    let pages = sheet_pages(&doc);
    assert_eq!(pages.len(), 2, "the overhang gets a page-column");
    assert!(pages.iter().all(|page| page.images.len() == 1));
}

/// A text box turned a quarter, its anchor box ending past the last column
/// that fits the page, pages by its anchor box as a picture does: Excel's
/// printed range reaches the anchor's last column.
#[test]
fn drawing_only_sheet_pages_a_turned_text_box_by_its_anchor_box() {
    let (column_pt, fitting, printable_pt) = default_column_pitch();
    let overhang_pt: f64 = (printable_pt - fitting as f64 * column_pt) / 2.0;
    let from_col: u32 = fitting as u32 - 2;
    // The box turned back upright: as tall as the anchor is wide, centred on it.
    let anchor_left_pt: f64 = f64::from(from_col) * column_pt;
    let anchor_width_pt: f64 = 2.0 * column_pt + overhang_pt;
    let anchor_height_pt: f64 = 30.0;
    let centre_pt: f64 = anchor_left_pt + anchor_width_pt / 2.0;
    let turned_box: String = format!(
        r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="3" name="TextBox 1"/><xdr:cNvSpPr txBox="1"/></xdr:nvSpPr><xdr:spPr><a:xfrm rot="5400000"><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="C0E0C0"/></a:solidFill></xdr:spPr><xdr:txBody><a:bodyPr upright="1" anchor="ctr"/><a:p><a:r><a:t>Turned</a:t></a:r></a:p></xdr:txBody></xdr:sp>"#,
        emu(centre_pt - anchor_height_pt / 2.0),
        emu(40.0 - anchor_width_pt / 2.0 + anchor_height_pt / 2.0),
        emu(anchor_height_pt),
        emu(anchor_width_pt),
    );
    let anchors: String = format!(
        "<xdr:twoCellAnchor>{}<xdr:to><xdr:col>{fitting}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>{turned_box}<xdr:clientData/></xdr:twoCellAnchor>",
        from_cell(from_col, 2),
        emu(overhang_pt),
    );
    let doc = parse(&with_drawing(&workbook(|_| {}), &anchors));
    let pages = sheet_pages(&doc);
    assert_eq!(pages.len(), 2, "the overhang gets a page-column");
    assert!(pages.iter().all(|page| page.text_boxes.len() == 1));
}

// ----- Cell offsets on Windows Excel's printed grid -----

fn windows_options() -> ConvertOptions {
    ConvertOptions {
        layout: crate::config::Layout::Windows,
        xlsx_ui_script: crate::config::XlsxUiScript::Latin,
        ..ConvertOptions::default()
    }
}

fn parse_windows(data: &[u8]) -> Document {
    XlsxParser.parse(data, &windows_options()).expect("parse").0
}

/// A picture anchored 36.75pt x 7.5pt into C3 and ending 29.25pt x 6pt into
/// F9. Excel on Windows prints a Calibri 11 column 51.6pt wide (48pt on the
/// worksheet) and a row 14.52pt tall (15pt), and stretches the offsets the
/// same way: its export starts 39.5pt into the printed column. The offsets
/// were added as stated, so every picture came out narrower than Excel's.
#[test]
fn windows_cell_offsets_stretch_with_the_printed_grid() {
    let cell = |tag: &str, col: u32, x_pt: f64, row: u32, y_pt: f64| {
        format!(
            "<xdr:{tag}><xdr:col>{col}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:{tag}>",
            emu(x_pt),
            emu(y_pt)
        )
    };
    let anchors: String = format!(
        "<xdr:twoCellAnchor>{}{}{PICTURE}<xdr:clientData/></xdr:twoCellAnchor>",
        cell("from", 2, 36.75, 2, 7.5),
        cell("to", 5, 29.25, 8, 6.0),
    );
    let doc = parse_windows(&with_drawing(&workbook(|_| {}), &anchors));
    let picture = &sheet_pages(&doc)[0].images[0];
    let (across, down): (f64, f64) = (51.6 / 48.0, 14.52 / 15.0);
    let (left, right) = (2.0 * 51.6 + 36.75 * across, 5.0 * 51.6 + 29.25 * across);
    let (top, bottom) = (2.0 * 14.52 + 7.5 * down, 8.0 * 14.52 + 6.0 * down);
    let near = |actual: f64, expected: f64| (actual - expected).abs() < 0.06;
    assert!(near(picture.x_offset_pt, left), "{}", picture.x_offset_pt);
    assert!(near(picture.y_offset_pt, top), "{}", picture.y_offset_pt);
    assert!(near(picture.image.width.unwrap(), right - left));
    assert!(near(picture.image.height.unwrap(), bottom - top));
}

/// An extent stated outright does not stretch: Excel on Windows prints a
/// 177.75pt text box 177.75pt wide.
#[test]
fn windows_one_cell_extents_print_as_stated() {
    let anchors: String = format!(
        r#"<xdr:oneCellAnchor>{}<xdr:ext cx="{}" cy="{}"/>{PICTURE}<xdr:clientData/></xdr:oneCellAnchor>"#,
        from_cell(1, 1),
        emu(177.75),
        emu(20.75),
    );
    let doc = parse_windows(&with_drawing(&workbook(|_| {}), &anchors));
    let picture = &sheet_pages(&doc)[0].images[0];
    assert!(close(picture.image.width.unwrap(), 177.75));
    assert!(close(picture.image.height.unwrap(), 20.75));
}

/// A drawing ending on the left edge of the first column past the page names
/// that column as its last, and Excel prints it: a page-column with nothing
/// on it, as its export shows.
#[test]
fn a_drawing_ending_on_a_page_edge_prints_the_column_it_names() {
    let (_, fitting, _) = default_column_pitch();
    let drawing =
        |to_col: u32| with_drawing(&workbook(|_| {}), &two_cell_picture((0, 0), (to_col, 3)));
    assert_eq!(sheet_pages(&parse(&drawing(fitting as u32 - 1))).len(), 1);
    assert_eq!(sheet_pages(&parse(&drawing(fitting as u32))).len(), 2);
}

// ----- Drawings and manual page breaks -----

/// Excel prints a drawing on the pages of the rows it lies over, also where
/// manual breaks end those pages: every drawing of the sheet used to go on
/// the rows before the first break.
#[test]
fn drawings_go_with_their_rows_across_a_manual_break() {
    let data = with_drawing(
        &workbook(|sheet| {
            for row in 1..=30 {
                sheet.get_cell_mut((1, row)).set_value("x");
            }
            let mut page_break = umya_spreadsheet::Break::default();
            page_break.set_id(10).set_manual_page_break(true);
            sheet.get_row_breaks_mut().add_break_list(page_break);
        }),
        &[
            two_cell_picture((2, 2), (4, 5)),
            two_cell_picture((2, 7), (4, 13)),
            two_cell_picture((2, 15), (4, 18)),
        ]
        .concat(),
    );
    let doc = parse_windows(&data);
    let pages = sheet_pages(&doc);
    assert_eq!(pages.len(), 2);
    let tops = |page: &SheetPage| -> Vec<f64> {
        page.images
            .iter()
            .map(|image| (image.y_offset_pt / 14.52 * 10.0).round() / 10.0)
            .collect()
    };
    // In rows from the top of each page: the crossing picture prints on both.
    assert_eq!(tops(pages[0]), [2.0, 7.0]);
    assert_eq!(tops(pages[1]), [-3.0, 5.0]);
}

/// Excel prints nothing for a hidden picture and lets it take no page.
#[test]
fn a_hidden_picture_prints_nothing_and_takes_no_page() {
    let hidden =
        two_cell_picture((12, 2), (15, 12)).replacen("<xdr:cNvPr ", r#"<xdr:cNvPr hidden="1" "#, 1);
    assert!(hidden.contains("hidden"));
    let shown = two_cell_picture((0, 0), (1, 1));
    let data = with_drawing(&workbook(three_row_sheet), &[shown, hidden].concat());
    let doc = parse(&data);
    let pages = sheet_pages(&doc);
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].images.len(), 1);
}

/// Windows Excel centres each printed page by its own rows, so a sheet
/// centred vertically hands over one page per printed page, each with the
/// drawings over its rows.
#[test]
fn a_vertically_centred_sheet_pages_by_its_own_rows() {
    let data = with_drawing(
        &workbook(|sheet| {
            for row in 1..=60 {
                sheet.get_cell_mut((1, row)).set_value("x");
            }
            sheet.get_print_options_mut().set_vertical_centered(true);
        }),
        &two_cell_picture((2, 52), (4, 55)),
    );
    let doc = parse_windows(&data);
    let pages = sheet_pages(&doc);
    assert_eq!(pages.len(), 2);
    let rows: Vec<usize> = pages.iter().map(|page| page.table.rows.len()).collect();
    assert_eq!(rows.iter().sum::<usize>(), 60);
    assert!(rows[0] > rows[1]);
    assert!(pages[0].images.is_empty());
    let expected_pt: f64 = (52 - rows[0]) as f64 * 14.52;
    assert!((pages[1].images[0].y_offset_pt - expected_pt).abs() < 0.1);
}

/// A turned shape reaches the box around its turned outline: Excel prints
/// one page across for a 270pt by 32pt shape anchored E2:J4 whose turned
/// outline ends in column I, the last that fits.
#[test]
fn a_turned_shape_reaches_its_turned_outline_not_its_anchor() {
    let cell = |tag: &str, col: u32, x_pt: f64, row: u32, y_pt: f64| {
        format!(
            "<xdr:{tag}><xdr:col>{col}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:{tag}>",
            emu(x_pt),
            emu(y_pt)
        )
    };
    let pages_with = |rotation: &str| {
        let anchors: String = format!(
            "<xdr:twoCellAnchor>{}{}{}<xdr:clientData/></xdr:twoCellAnchor>",
            cell("from", 4, 2.6, 14, 7.1),
            cell("to", 9, 13.9, 16, 10.1),
            text_box("x").replacen("<a:xfrm>", &format!("<a:xfrm{rotation}>"), 1),
        );
        let doc = parse_windows(&with_drawing(&workbook(|_| {}), &anchors));
        sheet_pages(&doc).len()
    };
    assert_eq!(pages_with(""), 2, "upright, it reaches J");
    assert_eq!(pages_with(r#" rot="8160000""#), 1);
}

/// The drawings of a sheet paged by its rows lie in a box of the page's own
/// size inside the band's clip. Laid out against a band shorter than
/// themselves, turned shapes moved up to fit it.
#[test]
fn drawings_clipped_to_a_short_band_keep_a_page_sized_box() {
    let data = with_drawing(
        &workbook(three_row_sheet),
        &two_cell_picture((0, 1), (1, 12)),
    );
    let mut doc = parse_windows(&data);
    let page = doc.pages.iter_mut().find_map(|page| match page {
        Page::Sheet(sheet) => Some(sheet),
        _ => None,
    });
    let page = page.expect("a sheet page");
    page.table.rows.truncate(3);
    let (width, height) = (page.size.width, page.size.height);
    let source = crate::render::typst_gen::generate_typst(&doc)
        .expect("typst")
        .source;
    let boxed = format!("[#box(width: {width}pt, height: {height}pt)[");
    assert!(source.contains("clip: true"));
    assert!(source.contains(&boxed), "{boxed}");
}

/// A column the printed range only reaches for a drawing prints as wide as
/// one holding a cell: Windows Excel prices both on the printed grid.
#[test]
fn columns_added_for_a_drawing_print_as_wide_as_the_cells_columns() {
    let data = with_drawing(
        &workbook(|sheet| {
            sheet.get_cell_mut((1, 1)).set_value("x");
            for column in 1..=6 {
                sheet
                    .get_column_dimension_by_number_mut(&column)
                    .set_width(9.140625);
            }
        }),
        &two_cell_picture((2, 2), (5, 5)),
    );
    let widths = printed_column_widths(&parse_windows(&data));
    assert_eq!(widths.len(), 6);
    assert!(
        widths.iter().all(|width| close(*width, widths[0])),
        "{widths:?}"
    );
}

/// A drawing whose start offset passes its cell starts on the cell's far
/// edge: Windows Excel's export of a shape stated two column widths and two
/// row heights into C3 starts it at D4's corner.
#[test]
fn windows_start_offsets_stop_at_their_cells_far_edge() {
    let place = |from: String| {
        let drawing = format!(
            "<xdr:twoCellAnchor>{from}{}{PICTURE}<xdr:clientData/></xdr:twoCellAnchor>",
            to_cell(5, 8)
        );
        let doc = parse_windows(&with_drawing(
            &workbook(|sheet| {
                sheet.get_cell_mut((1, 1)).set_value("x");
            }),
            &drawing,
        ));
        let image = &sheet_pages(&doc)[0].images[0];
        (
            image.x_offset_pt,
            image.y_offset_pt,
            image.image.width,
            image.image.height,
        )
    };
    let past = "<xdr:from><xdr:col>2</xdr:col><xdr:colOff>1219200</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>381000</xdr:rowOff></xdr:from>";
    assert_eq!(place(past.to_string()), place(from_cell(3, 3)));
}

/// A picture over the rows of several pages is placed on each of them, but
/// its bytes are held once.
#[test]
fn a_picture_over_several_pages_is_held_once() {
    let data = with_drawing(
        &workbook(|sheet| {
            for row in 1..=30 {
                sheet.get_cell_mut((1, row)).set_value("x");
            }
            for row in [10, 20] {
                let mut page_break = umya_spreadsheet::Break::default();
                page_break.set_id(row).set_manual_page_break(true);
                sheet.get_row_breaks_mut().add_break_list(page_break);
            }
        }),
        &two_cell_picture((0, 0), (1, 29)),
    );
    let doc = parse_windows(&data);
    let pages = sheet_pages(&doc);
    assert_eq!(pages.len(), 3);
    let first = &pages[0].images[0].image.data;
    assert!(
        pages
            .iter()
            .all(|page| page.images[0].image.data.is_same(first))
    );
    let output = crate::render::typst_gen::generate_typst(&doc).expect("typst source");
    assert_eq!(output.images.len(), 1);
}

/// A hidden group hides the pictures inside it and no others.
#[test]
fn a_hidden_group_hides_only_its_own_pictures() {
    let group = |hidden: &str, content: &str| {
        format!(
            r#"<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id="9" name="g"{hidden}/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr/>{content}</xdr:grpSp>"#
        )
    };
    let images_of = |content: &str| {
        let anchor = format!(
            "<xdr:twoCellAnchor>{}{}{content}<xdr:clientData/></xdr:twoCellAnchor>",
            from_cell(0, 0),
            to_cell(1, 1),
        );
        crate::parser::xlsx::xlsx_drawing::parse_drawing_image_anchors(&format!(
            "<xdr:wsDr {DRAWING_NS}>{anchor}</xdr:wsDr>"
        ))
        .into_iter()
        .map(|(_, blip)| blip.rid)
        .collect::<Vec<String>>()
    };
    let hidden = group(r#" hidden="1""#, &PICTURE.replace("rId1", "rIdHidden"));
    assert_eq!(
        images_of(&group("", &format!("{hidden}{PICTURE}"))),
        ["rId1"]
    );
    assert_eq!(
        images_of(&group("", &format!("{PICTURE}{hidden}"))),
        ["rId1"]
    );
    assert!(images_of(&group(r#" hidden="1""#, &group("", PICTURE))).is_empty());
}

/// A cropped picture (`a:srcRect`) prints only the part the crop keeps,
/// stretched over its anchor, whether the element is self-closing or not. The
/// reader ignored the crop and squeezed the whole picture in.
#[test]
fn a_cropped_picture_keeps_only_its_source_rectangle() {
    let crop_of = |src_rect: &str| {
        let picture = PICTURE.replace("<a:stretch>", &format!("{src_rect}<a:stretch>"));
        assert!(picture.contains(src_rect), "the crop is spliced in");
        let anchors: String = format!(
            "<xdr:twoCellAnchor>{}{}{picture}<xdr:clientData/></xdr:twoCellAnchor>",
            from_cell(1, 1),
            to_cell(3, 5),
        );
        let data = with_drawing(
            &workbook(|sheet| {
                sheet.get_cell_mut("A1").set_value("Data");
            }),
            &anchors,
        );
        sheet_pages(&parse(&data))[0].images[0].image.crop
    };
    let expected = Some(ImageCrop {
        left: 0.25,
        top: 0.1,
        right: 0.05,
        bottom: 0.2,
    });
    const SIDES: &str = r#"l="25000" t="10000" r="5000" b="20000""#;
    assert_eq!(crop_of(&format!("<a:srcRect {SIDES}/>")), expected);
    assert_eq!(
        crop_of(&format!("<a:srcRect {SIDES}></a:srcRect>")),
        expected
    );
    assert_eq!(crop_of("<a:srcRect/>"), None);
}

/// Excel on Windows prints an absolute anchor at the page position it
/// states: 160pt across and 60pt down stay so, where an offset into a cell
/// stretches with the printed grid. Both used to stretch.
#[test]
fn windows_absolute_anchors_print_where_they_state() {
    let anchors: String = format!(
        r#"<xdr:absoluteAnchor><xdr:pos x="{}" y="{}"/><xdr:ext cx="{}" cy="{}"/>{PICTURE}<xdr:clientData/></xdr:absoluteAnchor>"#,
        emu(160.0),
        emu(60.0),
        emu(120.0),
        emu(40.0),
    );
    let doc = parse_windows(&with_drawing(&workbook(|_| {}), &anchors));
    let picture = &sheet_pages(&doc)[0].images[0];
    assert!(close(picture.x_offset_pt, 160.0), "{}", picture.x_offset_pt);
    assert!(close(picture.y_offset_pt, 60.0), "{}", picture.y_offset_pt);
}

/// The column a drawing ends on the edge of prints beside cells too: the
/// sheet's cells fill one page-column, the picture the second and ends where
/// the third begins, and Excel prints that third page empty. The page was
/// dropped for having nothing on it.
#[test]
fn a_drawing_ending_on_a_page_edge_prints_its_column_beside_cells() {
    let (_, fitting, _) = default_column_pitch();
    let fitting = fitting as u32;
    let pages_to = |to_col: u32| {
        let data = with_drawing(
            &workbook(|sheet| {
                sheet.get_cell_mut("A1").set_value("Data");
            }),
            &two_cell_picture((fitting, 1), (to_col, 3)),
        );
        sheet_pages(&parse(&data)).len()
    };
    assert_eq!(pages_to(2 * fitting - 1), 2);
    assert_eq!(pages_to(2 * fitting), 3);
}

/// Excel places a drawing on the rows it prints: under a row that wrapped
/// text makes three lines tall, a picture starts below all three. The row
/// counted as one line, so the picture lay over the text above it. Read in
/// chunks, the sheet places it alike.
#[test]
fn a_picture_under_a_wrapped_row_starts_below_its_lines() {
    let top_under = |text: &str| {
        let data = with_drawing(
            &workbook(|sheet| {
                let cell = sheet.get_cell_mut("A1");
                cell.set_value(text);
                cell.get_style_mut().get_alignment_mut().set_wrap_text(true);
            }),
            &two_cell_picture((0, 1), (1, 3)),
        );
        let top_pt: f64 = sheet_pages(&parse_windows(&data))[0].images[0].y_offset_pt;
        let (chunks, _) = XlsxParser
            .parse_streaming(&data, &windows_options(), 1)
            .unwrap();
        let streamed_pt: f64 = sheet_pages(&chunks[0])[0].images[0].y_offset_pt;
        assert!(close(streamed_pt, top_pt), "{streamed_pt} for {top_pt}");
        top_pt
    };
    let line_pt: f64 = top_under("one");
    let three_pt: f64 = top_under("one\ntwo\nthree");
    assert!(close(three_pt, 3.0 * line_pt), "{three_pt} on {line_pt}");
}

// ----- How a shape seats its text -----

/// A 120pt by `height` rectangle at 100pt, 100pt holding `paragraphs` under
/// `<a:bodyPr {body}/>`, as Excel on Windows prints it.
fn printed_shape(height: f64, preset: &str, body: &str, paragraphs: &str) -> String {
    let anchors: String = format!(
        r#"<xdr:absoluteAnchor><xdr:pos x="{at}" y="{at}"/><xdr:ext cx="{}" cy="{}"/><xdr:sp><xdr:nvSpPr><xdr:cNvPr id="3" name="Shape 1"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="{preset}"><a:avLst/></a:prstGeom></xdr:spPr><xdr:txBody><a:bodyPr {body}/>{paragraphs}</xdr:txBody></xdr:sp><xdr:clientData/></xdr:absoluteAnchor>"#,
        emu(120.0),
        emu(height),
        at = emu(100.0),
    );
    let doc = parse_windows(&with_drawing(&workbook(|_| {}), &anchors));
    crate::render::typst_gen::generate_typst(&doc)
        .expect("markup")
        .source
}

/// The text runs a shape prints, each with its left edge and baseline, in
/// points from the shape's top left corner.
fn printed_text(source: &str) -> Vec<(String, f64, f64)> {
    crate::render::pdf::compiled_glyph_runs(source, 0, true)
        .expect("markup compiles")
        .into_iter()
        .map(|run| {
            // The stated margins: 0.7in and 0.75in.
            (run.text, run.left_pt - 150.4, run.baseline_pt - 154.0)
        })
        .collect()
}

fn text_paragraph(text: &str) -> String {
    format!(r#"<a:p><a:r><a:rPr sz="1100"/><a:t>{text}</a:t></a:r></a:p>"#)
}

/// Whether `runs` holds `text` at `(left, baseline)`, within a tenth of a
/// point.
fn prints_at(runs: &[(String, f64, f64)], text: &str, left: f64, baseline: f64) -> bool {
    runs.iter().any(|(run, x, y)| {
        run.trim() == text && (x - left).abs() < 0.1 && (y - baseline).abs() < 0.1
    })
}

/// Calibri 11's ascent and line, as Excel on Windows prints them.
const ASCENT_PT: f64 = 10.47;
const LINE_PT: f64 = 13.43;

/// A shape's text starts 7.2pt in and 3.6pt down when `a:bodyPr` states no
/// insets, at the insets it states otherwise (none, or an attribute alone),
/// and within an ellipse's or rounded rectangle's own text rectangle
/// (Windows Excel). It started 4pt in and down everywhere.
#[test]
fn a_shapes_text_starts_at_its_stated_insets() {
    let first_line = |preset: &str, body: &str| {
        let runs = printed_text(&printed_shape(60.0, preset, body, &text_paragraph("Text")));
        assert_eq!(runs.len(), 1);
        (runs[0].1, runs[0].2 - ASCENT_PT)
    };
    let near = |(left, top): (f64, f64), expected: (f64, f64)| {
        assert!(
            (left - expected.0).abs() < 0.1 && (top - expected.1).abs() < 0.1,
            "{left}, {top} against {expected:?}"
        );
    };
    near(first_line("rect", ""), (7.2, 3.6));
    near(
        first_line("rect", r#"lIns="0" tIns="0" rIns="0" bIns="0""#),
        (0.0, 0.0),
    );
    near(first_line("rect", r#"tIns="127000""#), (7.2, 10.0));
    near(first_line("ellipse", ""), (24.77, 12.39));
    near(first_line("roundRect", ""), (10.13, 6.53));
}

/// `anchor="b"` rests the last line on the bottom inset; it was read as the
/// top. `a:bodyPr` counts the same when it holds `a:spAutoFit`.
#[test]
fn a_shapes_text_seats_at_the_edge_it_is_anchored_to() {
    let baseline =
        |body: &str| printed_text(&printed_shape(60.0, "rect", body, &text_paragraph("Text")))[0].2;
    let bottom = 60.0 - 3.6 - LINE_PT + ASCENT_PT;
    assert!((baseline(r#"anchor="b""#) - bottom).abs() < 0.1);
    let centre = (60.0 - LINE_PT) / 2.0 + ASCENT_PT;
    assert!((baseline(r#"anchor="ctr""#) - centre).abs() < 0.1);
    let anchors = r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="3" name="S"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr/><xdr:txBody><a:bodyPr anchor="ctr"><a:spAutoFit/></a:bodyPr><a:p><a:r><a:t>T</a:t></a:r></a:p></xdr:txBody></xdr:sp>"#;
    let anchors = format!(
        "<xdr:twoCellAnchor>{}{}{anchors}<xdr:clientData/></xdr:twoCellAnchor>",
        from_cell(0, 0),
        to_cell(3, 3)
    );
    let doc = parse_windows(&with_drawing(&workbook(|_| {}), &anchors));
    assert!(sheet_pages(&doc)[0].text_boxes[0].vertical_center);
}

/// `vertOverflow="clip"` prints only the lines that fit whole inside the
/// insets, always the first, and seats those as if the rest did not exist.
/// Three 13.43pt lines need 47.5pt of box and two 34.1pt: at 34pt one
/// prints, at 36pt two, at 48pt all three (Windows Excel). Without it every
/// line prints.
#[test]
fn a_clipping_shape_prints_only_the_lines_that_fit_whole() {
    let paragraphs = ["one", "two", "three"].map(text_paragraph).concat();
    let printed =
        |height: f64, body: &str| printed_text(&printed_shape(height, "rect", body, &paragraphs));
    let clip = r#"vertOverflow="clip""#;
    for (height, lines) in [(10.0, 1), (34.0, 1), (36.0, 2), (46.0, 2), (48.0, 3)] {
        assert_eq!(printed(height, clip).len(), lines, "{height}pt high");
    }
    assert_eq!(printed(34.0, r#"vertOverflow="overflow""#).len(), 3);

    // The gaps between paragraphs take room as well: 12pt above each.
    let spaced = paragraphs.replace(
        "<a:p>",
        r#"<a:p><a:pPr><a:spcBef><a:spcPts val="1200"/></a:spcBef></a:pPr>"#,
    );
    for (height, lines) in [(36.0, 1), (45.0, 1), (48.0, 2), (70.0, 2), (73.0, 3)] {
        assert_eq!(
            printed_text(&printed_shape(height, "rect", clip, &spaced)).len(),
            lines,
            "{height}pt high with gaps"
        );
    }

    let centred = printed(40.0, r#"vertOverflow="clip" anchor="ctr""#);
    let top = (40.0 - 2.0 * LINE_PT) / 2.0 + ASCENT_PT;
    assert!(prints_at(&centred, "one", 7.2, top), "{centred:?}");
    assert!(prints_at(&centred, "two", 7.2, top + LINE_PT));

    // The lines of one wrapped paragraph count alike.
    let wrapped = printed_shape(
        40.0,
        "rect",
        r#"vertOverflow="clip" anchor="ctr""#,
        &text_paragraph(&"word ".repeat(40)),
    );
    assert!(
        (printed_text(&wrapped)[0].2 - top).abs() < 0.1,
        "seated as two lines"
    );
}

/// The lines `a:br` makes of a paragraph count one by one: the first of two
/// paragraphs keeps the lines that fit, and so does a second broken one.
#[test]
fn a_clipping_shape_counts_the_lines_of_a_broken_paragraph() {
    let broken = r#"<a:p><a:r><a:rPr sz="1100"/><a:t>one</a:t></a:r><a:br><a:rPr sz="1100"/></a:br><a:r><a:rPr sz="1100"/><a:t>two</a:t></a:r><a:br><a:rPr sz="1100"/></a:br><a:r><a:rPr sz="1100"/><a:t>three</a:t></a:r></a:p>"#;
    let seat = |height: f64, paragraphs: &str| {
        let body = r#"vertOverflow="clip" anchor="b""#;
        printed_text(&printed_shape(height, "rect", body, paragraphs))[0].2 - ASCENT_PT
    };
    // Two lines of the three are kept, and stand on the bottom inset.
    assert!((seat(40.0, broken) - (40.0 - 3.6 - 2.0 * LINE_PT)).abs() < 0.1);
    let second = format!("{}{broken}", text_paragraph("zero"));
    assert!((seat(40.0, &second) - (40.0 - 3.6 - 2.0 * LINE_PT)).abs() < 0.1);
}

/// A picture without a crop of its own does not take the one before it.
#[test]
fn a_crop_stays_with_its_own_picture() {
    let cropped = PICTURE.replace("<a:stretch>", r#"<a:srcRect l="50000"/><a:stretch>"#);
    let anchor = format!(
        "<xdr:wsDr {DRAWING_NS}><xdr:twoCellAnchor>{}{}<xdr:grpSp>{cropped}{PICTURE}</xdr:grpSp><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>",
        from_cell(0, 0),
        to_cell(1, 1),
    );
    let read = crate::parser::xlsx::xlsx_drawing::parse_drawing_image_anchors(&anchor);
    assert_eq!(read.len(), 1);
    assert!(read[0].1.crop.is_none());
}

/// `wrap="none"` keeps a paragraph on one line however wide: it runs past
/// the shape on the right, or on both sides when centred.
#[test]
fn a_shape_that_does_not_wrap_keeps_its_line_whole() {
    let long = "a line of text much wider than its shape";
    let runs = |body: &str, properties: &str| {
        let paragraph =
            format!(r#"<a:p>{properties}<a:r><a:rPr sz="1100"/><a:t>{long}</a:t></a:r></a:p>"#);
        printed_text(&printed_shape(60.0, "rect", body, &paragraph))
    };
    assert!(runs("", "").len() > 1, "wraps by default");
    let left = runs(r#"wrap="none""#, "");
    assert_eq!(left.len(), 1);
    assert!((left[0].1 - 7.2).abs() < 0.1);
    let centred = runs(r#"wrap="none""#, r#"<a:pPr algn="ctr"/>"#);
    assert_eq!(centred.len(), 1);
    assert!(centred[0].1 < 0.0, "past the left edge: {}", centred[0].1);
}

/// `a:br` ends a shape's line, an `a:fld` prints the text it last held, and
/// a paragraph without text keeps the line its `a:endParaRPr` sizes. None
/// was read, which joined lines and left the empty one at a default size.
#[test]
fn a_shapes_breaks_fields_and_empty_paragraphs_keep_their_lines() {
    let paragraphs = format!(
        r#"<a:p><a:r><a:rPr sz="1100"/><a:t>one</a:t></a:r><a:br><a:rPr sz="1100"/></a:br><a:r><a:rPr sz="1100"/><a:t>two</a:t></a:r></a:p><a:p><a:endParaRPr sz="1100"/></a:p><a:p><a:fld id="{{0}}" type="TxLink"><a:rPr sz="1100"/><a:pPr/><a:t>field</a:t></a:fld></a:p>{}"#,
        text_paragraph("last")
    );
    let runs = printed_text(&printed_shape(120.0, "rect", "", &paragraphs));
    for (line, text) in [(0.0, "one"), (1.0, "two"), (3.0, "field"), (4.0, "last")] {
        assert!(
            prints_at(&runs, text, 7.2, 3.6 + ASCENT_PT + line * LINE_PT),
            "{text}: {runs:?}"
        );
    }
}

/// `a:pPr` aligns its paragraph whether or not it holds an element, as in the
/// text boxes Excel converts from older files; one with a child was skipped
/// and its text stood at the left.
#[test]
fn a_shapes_paragraph_alignment_is_read_beside_child_elements() {
    let shape = r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="3" name="S"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr/><xdr:txBody><a:bodyPr/><a:p><a:pPr algn="ctr" rtl="0"><a:defRPr sz="1000"/></a:pPr><a:r><a:t>one</a:t></a:r></a:p><a:p><a:pPr algn="r"/><a:r><a:t>two</a:t></a:r></a:p></xdr:txBody></xdr:sp>"#;
    let anchors = format!(
        "<xdr:twoCellAnchor>{}{}{shape}<xdr:clientData/></xdr:twoCellAnchor>",
        from_cell(0, 0),
        to_cell(3, 3)
    );
    let doc = parse(&with_drawing(&workbook(|_| {}), &anchors));
    let alignments: Vec<Option<Alignment>> = sheet_pages(&doc)[0].text_boxes[0]
        .paragraphs
        .iter()
        .map(|paragraph| paragraph.style.alignment)
        .collect();
    assert_eq!(
        alignments,
        [Some(Alignment::Center), Some(Alignment::Right)]
    );
}

/// A run that states no colour takes `xdr:style`'s `a:fontRef` colour, the
/// white of Excel's default shape; it printed black. Its own colour wins.
#[test]
fn a_styled_shapes_text_takes_the_font_reference_colour() {
    let shape = r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="3" name="S"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr/><xdr:style><a:lnRef idx="0"><a:srgbClr val="111111"/></a:lnRef><a:fillRef idx="0"><a:srgbClr val="222222"/></a:fillRef><a:effectRef idx="0"><a:srgbClr val="333333"/></a:effectRef><a:fontRef idx="minor"><a:srgbClr val="FEDCBA"/></a:fontRef></xdr:style><xdr:txBody><a:bodyPr/><a:p><a:r><a:rPr/><a:t>styled</a:t></a:r><a:r><a:rPr><a:solidFill><a:srgbClr val="010203"/></a:solidFill></a:rPr><a:t>own</a:t></a:r></a:p></xdr:txBody></xdr:sp>"#;
    let anchors = format!(
        "<xdr:twoCellAnchor>{}{}{shape}<xdr:clientData/></xdr:twoCellAnchor>",
        from_cell(0, 0),
        to_cell(3, 3)
    );
    let doc = parse(&with_drawing(&workbook(|_| {}), &anchors));
    let runs = &sheet_pages(&doc)[0].text_boxes[0].paragraphs[0].runs;
    let colours: Vec<Option<Color>> = runs.iter().map(|run| run.style.color).collect();
    assert_eq!(
        colours,
        [
            Some(Color::new(0xFE, 0xDC, 0xBA)),
            Some(Color::new(1, 2, 3))
        ]
    );
}

// ----- Pictures placed in cells -----

/// A `width` by `height` picture placed in B2 of a workbook, `cell` its
/// style and merge.
fn with_picture_in_cell(
    width: u32,
    height: u32,
    cell: impl FnOnce(&mut umya_spreadsheet::Worksheet),
) -> Vec<u8> {
    const RICH: &str = "http://schemas.microsoft.com/office/spreadsheetml/2017/richdata";
    let data = workbook(|sheet| {
        sheet.get_cell_mut("B2").set_error("#VALUE!");
        sheet.get_cell_mut("A9").set_value("end");
        cell(sheet);
    });
    let mut png = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).unwrap();
        let name = part.name().unwrap().to_string();
        let mut body = Vec::new();
        std::io::Read::read_to_end(&mut part, &mut body).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            let xml = String::from_utf8(body).unwrap();
            assert!(xml.contains(r#"<c r="B2""#));
            body = xml
                .replace(r#"<c r="B2""#, r#"<c vm="2" r="B2""#)
                .into_bytes();
        }
        out.start_file(name, options).unwrap();
        std::io::Write::write_all(&mut out, &body).unwrap();
    }
    // The first value is an error rich value, which holds no picture.
    for (name, body) in [
        (
            "xl/metadata.xml",
            format!(
                r#"<metadata xmlns:xlrd="{RICH}"><metadataTypes><metadataType name="XLDAPR"/><metadataType name="XLRICHVALUE"/></metadataTypes><futureMetadata name="XLRICHVALUE"><bk><extLst><ext><xlrd:rvb i="0"/></ext></extLst></bk><bk><extLst><ext><xlrd:rvb i="1"/></ext></extLst></bk></futureMetadata><valueMetadata><bk><rc t="2" v="0"/></bk><bk><rc t="2" v="1"/></bk></valueMetadata></metadata>"#
            ),
        ),
        (
            "xl/richData/rdrichvaluestructure.xml",
            r#"<rvStructures><s t="_error"><k n="errorType" t="i"/></s><s t="_localImage"><k n="CalcOrigin" t="i"/><k n="_rvRel:LocalImageIdentifier" t="i"/></s></rvStructures>"#.to_string(),
        ),
        (
            "xl/richData/rdrichvalue.xml",
            r#"<rvData><rv s="0"><v>8</v></rv><rv s="1"><v>5</v><v>0</v></rv></rvData>"#.to_string(),
        ),
        (
            "xl/richData/richValueRel.xml",
            r#"<richValueRels xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><rel r:id="rId7"/></richValueRels>"#.to_string(),
        ),
        (
            "xl/richData/_rels/richValueRel.xml.rels",
            r#"<Relationships><Relationship Id="rId7" Target="../media/cell.png"/></Relationships>"#.to_string(),
        ),
    ] {
        out.start_file(name, options).unwrap();
        std::io::Write::write_all(&mut out, body.as_bytes()).unwrap();
    }
    out.start_file("xl/media/cell.png", options).unwrap();
    std::io::Write::write_all(&mut out, png.get_ref()).unwrap();
    out.finish().unwrap().into_inner()
}

/// A picture placed in a cell prints as large as its cell takes at the
/// picture's own shape, scaled up too, at the cell's bottom left unless its
/// alignment says otherwise, and over a whole merged area. The cell's
/// stored `#VALUE!` does not print; it used to, without the picture
/// (Windows Excel).
#[test]
fn a_picture_placed_in_a_cell_prints_fitted_to_it() {
    // Columns 47.52pt wide and rows 14.52pt high, less a device unit.
    let (across, down) = (47.4, 14.4);
    let printed = |size: (u32, u32), cell: fn(&mut umya_spreadsheet::Worksheet)| {
        let doc = parse_windows(&with_picture_in_cell(size.0, size.1, cell));
        let page = sheet_pages(&doc)[0].clone();
        let texts = page
            .table
            .rows
            .iter()
            .flat_map(|row| &row.cells)
            .filter(|cell| !cell.content.is_empty())
            .count();
        assert_eq!(texts, 1, "only A9 prints text");
        let image = &page.images[0];
        assert!(close(page.table.column_widths[0], 47.52));
        [
            image.x_offset_pt - 47.52 - 0.12,
            image.y_offset_pt - 14.52 - 0.12,
            image.image.width.unwrap(),
            image.image.height.unwrap(),
        ]
    };
    let near = |actual: [f64; 4], expected: [f64; 4]| {
        for (actual, expected) in actual.iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 0.05,
                "{actual} against {expected}"
            );
        }
    };
    // Twice as wide as high: the row's height decides.
    near(printed((8, 4), |_| {}), [0.0, 0.0, 2.0 * down, down]);
    near(
        printed((8, 4), |sheet| {
            sheet
                .get_style_mut("B2")
                .get_alignment_mut()
                .set_horizontal(umya_spreadsheet::HorizontalAlignmentValues::Right);
        }),
        [across - 2.0 * down, 0.0, 2.0 * down, down],
    );
    // Ten times as wide: the column does, and it rests on the bottom.
    let height = across / 10.0;
    near(
        printed((40, 4), |_| {}),
        [0.0, down - height, across, height],
    );
    near(
        printed((40, 4), |sheet| {
            sheet
                .get_style_mut("B2")
                .get_alignment_mut()
                .set_vertical(umya_spreadsheet::VerticalAlignmentValues::Top);
        }),
        [0.0, 0.0, across, height],
    );
    let merged = 4.0 * 14.52 - 0.12;
    near(
        printed((4, 4), |sheet| {
            sheet.add_merge_cells("B2:D5");
        }),
        [0.0, 0.0, merged, merged],
    );
}

/// A picture placed in a cell goes with it: a hidden row or column hides both.
#[test]
fn a_picture_in_a_hidden_cell_prints_nothing() {
    let pictures = |cell: fn(&mut umya_spreadsheet::Worksheet)| {
        let doc = parse_windows(&with_picture_in_cell(8, 4, cell));
        sheet_pages(&doc)
            .iter()
            .map(|page| page.images.len())
            .sum::<usize>()
    };
    assert_eq!(pictures(|_| {}), 1);
    assert_eq!(
        pictures(|sheet| {
            sheet.get_row_dimension_mut(&2).set_hidden(true);
        }),
        0
    );
    assert_eq!(
        pictures(|sheet| {
            sheet.get_column_dimension_mut("B").set_hidden(true);
        }),
        0
    );
}

/// Under printed column letters, a drawing begun above the print area is cut
/// at the area's first row (Windows Excel): it covered the letters.
#[test]
fn a_drawing_begun_above_the_print_area_stops_under_the_column_letters() {
    let data = {
        let shape = format!(
            r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="3" name="S"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr/><xdr:txBody><a:bodyPr tIns="{}"/>{}{}</xdr:txBody></xdr:sp>"#,
            // The box begins two rows above the area: 29.04pt. Its first
            // line lies over the letters, its second over the rows.
            emu(16.0),
            text_paragraph("above"),
            text_paragraph("within"),
        );
        let anchors = format!(
            "<xdr:twoCellAnchor>{}{}{shape}<xdr:clientData/></xdr:twoCellAnchor>",
            from_cell(0, 2),
            to_cell(3, 9)
        );
        with_drawing(
            &workbook(|sheet| {
                for row in 1..=12 {
                    sheet.get_cell_mut((1, row)).set_value_number(row);
                }
                sheet
                    .add_defined_name("_xlnm.Print_Area", "Sheet1!$A$5:$D$12")
                    .unwrap();
            }),
            &anchors,
        )
    };
    let printed = |data: &[u8]| -> Vec<String> {
        let source = crate::render::typst_gen::generate_typst(&parse_windows(data))
            .unwrap()
            .source;
        crate::render::pdf::compiled_text_runs(&source, 0)
            .unwrap()
            .into_iter()
            .map(|run| run.text)
            .collect()
    };
    let shows = |runs: &[String], text: &str| runs.iter().any(|run| run.contains(text));
    let with_letters = printed(&with_print_option(&data, "headings"));
    assert!(shows(&with_letters, "within"), "{with_letters:?}");
    assert!(!shows(&with_letters, "above"), "{with_letters:?}");
}

/// Windows Excel counts an end on or past its cell's far edge in the next
/// cell, so a chart ending there takes a page more, and stops a row offset at
/// its row.
#[test]
fn a_windows_drawing_ending_past_its_cell_reaches_the_next() {
    let ending = |(col, x_pt): (u32, f64), (row, y_pt): (u32, f64)| {
        let anchors: String = format!(
            "<xdr:twoCellAnchor>{}<xdr:to><xdr:col>{col}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:to>{PICTURE}<xdr:clientData/></xdr:twoCellAnchor>",
            from_cell(1, 1),
            emu(x_pt),
            emu(y_pt)
        );
        parse_windows(&with_drawing(&workbook(|_| {}), &anchors))
    };
    // Nine 51.6pt columns fit across the page.
    let fitting = (1..)
        .find(|col| sheet_pages(&ending((*col, 40.0), (3, 0.0))).len() > 1)
        .expect("a page's last column");
    let pages = |x_pt: f64| sheet_pages(&ending((fitting - 1, x_pt), (3, 0.0))).len();
    assert_eq!([pages(40.0), pages(48.0), pages(60.0)], [1, 2, 2]);
    let height = |y_pt: f64| {
        let doc = ending((3, 0.0), (4, y_pt));
        sheet_pages(&doc)[0].images[0].image.height.unwrap()
    };
    assert!(close(height(15.0), height(60.0)));
}

/// Rust reads "NaN" and "1e999" as numbers, and a side of no size loses the
/// whole workbook.
#[test]
fn an_adjustment_that_is_no_number_leaves_the_shape_as_it_is() {
    for preset in ["roundRect", "downArrow", "chevron"] {
        for value in ["NaN", "inf", "1e999"] {
            let shape = turned_shape((1, 1), (9, 4), 0)
                .replace("downArrow", preset)
                .replace(
                    "<a:avLst/>",
                    &format!(r#"<a:avLst><a:gd name="adj" fmla="val {value}"/></a:avLst>"#),
                );
            let data = with_drawing(
                &workbook(|sheet| {
                    sheet.get_cell_mut("A1").set_value("Data");
                }),
                &shape,
            );
            let options = crate::config::ConvertOptions::default();
            let made = crate::convert_bytes(&data, crate::config::Format::Xlsx, &options);
            assert!(made.is_ok(), "{preset} {value}: {:?}", made.err());
        }
    }
}
