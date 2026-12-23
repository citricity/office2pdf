//! How a sheet's own settings lay its grid out on paper: default row heights,
//! page breaks across, page order and sheet direction. Every expectation was
//! read off a Windows Excel export of the same synthetic sheet.

use std::io::Cursor;

use super::XlsxParser;
use crate::config::{ConvertOptions, Layout, PaperSize};
use crate::ir::{Block, Document, Page, SheetPage, TableCell};
use crate::parser::Parser;

/// A one-sheet workbook around `worksheet_xml`, the worksheet's children.
fn sheet_xlsx(worksheet_xml: &str, defined_names: &str) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut write = |path: &str, body: &str| {
        zip.start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, body.as_bytes()).unwrap();
    };
    write(
        "[Content_Types].xml",
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
    );
    write(
        "_rels/.rels",
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
    );
    write(
        "xl/workbook.xml",
        &format!(
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets>{defined_names}</workbook>"#
        ),
    );
    write(
        "xl/_rels/workbook.xml.rels",
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#,
    );
    // Styles 1 to 5: wrapped, 20pt, left, right, and thick left border.
    write(
        "xl/styles.xml",
        r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><sz val="20"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="2"><border/><border><left style="thick"><color rgb="FFFF0000"/></left><right/><top/><bottom/></border></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="6"><xf xfId="0"/><xf xfId="0" applyAlignment="1"><alignment wrapText="1"/></xf><xf xfId="0" fontId="1" applyFont="1"/><xf xfId="0" applyAlignment="1"><alignment horizontal="left"/></xf><xf xfId="0" applyAlignment="1"><alignment horizontal="right"/></xf><xf xfId="0" borderId="1" applyBorder="1"/></cellXfs></styleSheet>"#,
    );
    write(
        "xl/worksheets/sheet1.xml",
        &format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{worksheet_xml}</worksheet>"#
        ),
    );
    zip.finish().unwrap().into_inner()
}

const MARGINS: &str =
    r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>"#;

fn text_cell(reference: &str, style: u32, text: &str) -> String {
    format!(r#"<c r="{reference}" s="{style}" t="inlineStr"><is><t>{text}</t></is></c>"#)
}

fn row(number: u32, cells: &str) -> String {
    format!(r#"<row r="{number}">{cells}</row>"#)
}

fn windows_letter() -> ConvertOptions {
    ConvertOptions {
        layout: Layout::Windows,
        default_paper_size: Some(PaperSize::Letter),
        ..ConvertOptions::default()
    }
}

fn sheet_pages(documents: Vec<Document>) -> Vec<SheetPage> {
    documents
        .into_iter()
        .flat_map(|document| document.pages)
        .map(|page| match page {
            Page::Sheet(page) => page,
            _ => panic!("an XLSX page is a sheet page"),
        })
        .collect()
}

/// The pages `parse` gives, after checking that `parse_streaming` in one
/// chunk gives the same grids.
fn printed_pages(data: &[u8]) -> Vec<SheetPage> {
    let options = windows_letter();
    let (document, _) = XlsxParser.parse(data, &options).unwrap();
    let pages = sheet_pages(vec![document]);
    let (chunks, _) = XlsxParser.parse_streaming(data, &options, 100_000).unwrap();
    let streamed = sheet_pages(chunks);
    assert_eq!(page_texts(&streamed), page_texts(&pages), "streamed pages");
    pages
}

fn cell_text(cell: &TableCell) -> String {
    cell.content
        .iter()
        .filter_map(|block| match block {
            Block::Paragraph(paragraph) => Some(
                paragraph
                    .runs
                    .iter()
                    .map(|run| run.text.as_str())
                    .collect::<String>(),
            ),
            _ => None,
        })
        .collect()
}

fn row_texts(page: &SheetPage, row: usize) -> Vec<String> {
    page.table.rows[row].cells.iter().map(cell_text).collect()
}

fn page_texts(pages: &[SheetPage]) -> Vec<Vec<Vec<String>>> {
    pages
        .iter()
        .map(|page| {
            (0..page.table.rows.len())
                .map(|row| row_texts(page, row))
                .collect()
        })
        .collect()
}

/// Row heights of a sheet with a 20pt default: a plain row, one of four
/// wrapped lines, one in a 20pt font, one the sheet does not write, and a
/// last one carrying `last_row_attributes`.
fn default_height_rows(format: &str, last_row_attributes: &str) -> Vec<Option<f64>> {
    let rows: String = [
        row(1, &text_cell("A1", 0, "plain")),
        row(2, &text_cell("A2", 1, "one two three four five six seven")),
        row(3, &text_cell("A3", 2, "tall")),
        format!(r#"<row r="5"{last_row_attributes}><c r="A5"><v>1</v></c></row>"#),
    ]
    .concat();
    let pages = printed_pages(&sheet_xlsx(
        &format!(
            r#"<sheetFormatPr defaultRowHeight="20"{format}/><sheetData>{rows}</sheetData>{MARGINS}"#
        ),
        "",
    ));
    pages[0]
        .table
        .rows
        .iter()
        .map(|row| row.height.or(row.minimum_height))
        .collect()
}

#[test]
fn a_custom_default_row_height_sizes_every_row_while_none_stores_another() {
    const DEFAULT: Option<f64> = Some(19.32);
    for stored in ["", r#" ht="20""#, r#" ht="20" customHeight="1""#] {
        let heights = default_height_rows(r#" customHeight="1""#, stored);
        assert_eq!(heights, [DEFAULT; 5], "stored {stored:?}");
    }
}

#[test]
fn a_row_storing_another_height_makes_written_rows_fit_their_text() {
    let custom = r#" customHeight="1""#;
    let auto = default_height_rows("", "");
    for (stored, last) in [
        (r#" ht="14.5""#, auto[0]),
        (r#" ht="30" customHeight="1""#, Some(29.04)),
    ] {
        let heights = default_height_rows(custom, stored);
        assert_eq!(heights[..3], auto[..3], "written rows, stored {stored:?}");
        assert_eq!(heights[3], Some(19.32), "the unwritten row, {stored:?}");
        assert_eq!(heights[4], last, "the row storing {stored:?}");
    }
}

#[test]
fn zero_height_hides_the_rows_a_sheet_does_not_write() {
    let rows: String = [1, 2, 9]
        .map(|number| row(number, &text_cell(&format!("A{number}"), 0, "shown")))
        .concat();
    let data = sheet_xlsx(
        &format!(
            r#"<sheetFormatPr defaultRowHeight="15" zeroHeight="1"/><sheetData>{rows}</sheetData>{MARGINS}"#
        ),
        "",
    );
    let pages = printed_pages(&data);
    let shown: Vec<bool> = pages[0]
        .table
        .rows
        .iter()
        .map(|row| row.height != Some(0.0))
        .collect();
    assert_eq!(
        shown,
        [true, true, false, false, false, false, false, false, true]
    );
    let everything = ConvertOptions {
        include_hidden_rows: true,
        ..windows_letter()
    };
    let (document, _) = XlsxParser.parse(&data, &everything).unwrap();
    let pages = sheet_pages(vec![document]);
    assert!(
        pages[0]
            .table
            .rows
            .iter()
            .all(|row| row.height != Some(0.0))
    );
}

#[test]
fn a_printer_form_code_prints_on_its_size_and_an_unknown_one_on_the_application_paper() {
    let size = |code: u32| -> (f64, f64) {
        let data = sheet_xlsx(
            &format!(
                r#"<sheetData>{}</sheetData>{MARGINS}<pageSetup paperSize="{code}"/>"#,
                row(1, &text_cell("A1", 0, "paper"))
            ),
            "",
        );
        let page = &printed_pages(&data)[0];
        (page.size.width, page.size.height)
    };
    // The PDF export's page boxes, rounded to 0.12pt device units.
    for (code, expected) in [
        (55, (595.32, 841.92)),
        (62, (515.88, 728.52)),
        (119, (2016.0, 2880.0)),
        (126, (144.0, 252.0)),
        (165, (2004.12, 2834.64)),
        (174, (576.0, 720.0)),
        (75, (612.0, 792.0)),
        (118, (612.0, 792.0)),
        (185, (612.0, 792.0)),
        (1000, (612.0, 792.0)),
    ] {
        let printed = size(code);
        assert!(
            (printed.0 - expected.0).abs() < 0.01 && (printed.1 - expected.1).abs() < 0.01,
            "code {code}: {printed:?}"
        );
    }
}
