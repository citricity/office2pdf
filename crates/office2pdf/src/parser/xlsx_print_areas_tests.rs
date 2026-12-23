use super::*;
use crate::config::ConvertOptions;
use crate::ir::{Document, Page, SheetPage};
use crate::parser::Parser;
use crate::parser::xlsx::XlsxParser;

fn area(columns: Option<(u32, u32)>, rows: Option<(u32, u32)>) -> PrintArea {
    PrintArea { columns, rows }
}

#[test]
fn a_definition_names_its_areas_in_order() {
    assert_eq!(
        parse_print_areas(
            "'It''s, here'!$E$10:$G$14, Sheet1!$C$5:$A$1,Sheet1!#REF!,Sheet1!$B$2,Sheet1!$A:$C,Sheet1!$8:$9"
        ),
        [
            area(Some((5, 7)), Some((10, 14))),
            area(Some((1, 3)), Some((1, 5))),
            area(Some((2, 2)), Some((2, 2))),
            area(Some((1, 3)), None),
            area(None, Some((8, 9))),
        ]
    );
    for broken in [
        "",
        "#REF!",
        "Sheet1!$A$0:$B$2",
        "Sheet1!$0:$2",
        "A1:",
        "ABCDEFGH:B",
    ] {
        assert!(parse_print_areas(broken).is_empty(), "{broken}");
    }
    assert_eq!(
        parse_print_areas("A1:ZZZ4000000000"),
        [area(Some((1, LAST_COLUMN)), Some((1, LAST_ROW)))]
    );
    assert_eq!(parse_print_areas(&"A1,".repeat(100_000)).len(), MAX_AREAS);
}

#[test]
fn print_areas_are_read_from_the_workbook_part_by_sheet() {
    let xml = r#"<x:workbook xmlns:x="m"><x:sheets><x:sheet name="A &amp; B"/><x:sheet name="C"></x:sheet></x:sheets>
        <x:definedNames><x:definedName name="_xlnm.Print_Area" localSheetId="1">C!$A:$B,C!$E$1:$F$5</x:definedName>
        <x:definedName name="_xlnm.Print_Area" localSheetId="0">'A &amp; B'!$A$1</x:definedName>
        <x:definedName name="_xlnm.Print_Area" localSheetId="7">C!$A$1</x:definedName>
        <x:definedName name="Other" localSheetId="0">C!$A$9</x:definedName></x:definedNames></x:workbook>"#;
    let areas = print_areas_in_workbook(xml);
    assert_eq!(areas.len(), 2);
    assert_eq!(areas["C"], "C!$A:$B,C!$E$1:$F$5");
    assert_eq!(areas["A & B"], "'A & B'!$A$1");
}

/// A sheet of 30 rows and ten columns, each cell holding its own address,
/// with these print areas and titles.
fn workbook(
    print_area: &str,
    titles: Option<&str>,
    edit: impl FnOnce(&mut umya_spreadsheet::Worksheet),
) -> Vec<u8> {
    let mut book = umya_spreadsheet::new_file();
    let sheet = book.get_sheet_mut(&0).unwrap();
    for row in 1..=30_u32 {
        for column in 1..=10_u32 {
            let address = format!("{}{row}", char::from(b'@' + column as u8));
            sheet.get_cell_mut((column, row)).set_value(address);
        }
    }
    sheet
        .add_defined_name("_xlnm.Print_Area", print_area)
        .unwrap();
    if let Some(titles) = titles {
        sheet
            .add_defined_name("_xlnm.Print_Titles", titles)
            .unwrap();
    }
    edit(sheet);
    let mut cursor = std::io::Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
    cursor.into_inner()
}

fn sheet_pages(doc: Document) -> Vec<SheetPage> {
    doc.pages
        .into_iter()
        .map(|page| match page {
            Page::Sheet(page) => page,
            _ => panic!("a worksheet prints sheet pages"),
        })
        .collect()
}

/// The pages of `data`, the same whether it is read whole or streamed.
fn pages(data: &[u8]) -> Vec<SheetPage> {
    let options = ConvertOptions::default();
    let (doc, _) = XlsxParser.parse(data, &options).unwrap();
    let pages: Vec<SheetPage> = sheet_pages(doc);
    let (chunks, _) = XlsxParser.parse_streaming(data, &options, 1_000).unwrap();
    let streamed: Vec<SheetPage> = chunks.into_iter().flat_map(sheet_pages).collect();
    assert_eq!(corners(&streamed), corners(&pages));
    assert_eq!(scales(&streamed), scales(&pages));
    pages
}

fn cell_text(cell: &crate::ir::TableCell) -> String {
    cell.content
        .iter()
        .filter_map(|block| match block {
            crate::ir::Block::Paragraph(paragraph) => Some(paragraph),
            _ => None,
        })
        .flat_map(|paragraph| paragraph.runs.iter().map(|run| run.text.as_str()))
        .collect()
}

/// The first row's text and the last cell's, page by page.
fn corners(pages: &[SheetPage]) -> Vec<(String, String)> {
    pages
        .iter()
        .map(|page| {
            let rows = &page.table.rows;
            let first: Vec<String> = rows[0].cells.iter().map(cell_text).collect();
            let last = rows.last().and_then(|row| row.cells.last());
            (first.join(" "), last.map(cell_text).unwrap_or_default())
        })
        .collect()
}

fn scales(pages: &[SheetPage]) -> Vec<Option<f64>> {
    pages.iter().map(|page| page.table.print_scale).collect()
}

fn expect(pages: &[SheetPage], expected: &[(&str, &str)]) {
    let expected: Vec<(String, String)> = expected
        .iter()
        .map(|(first, last)| (first.to_string(), last.to_string()))
        .collect();
    assert_eq!(corners(pages), expected);
}

/// Windows Excel prints every area, in the order stated, from a new page.
/// Only the last one printed.
#[test]
fn every_print_area_prints_on_its_own_pages() {
    let data = workbook(
        "Sheet1!$E$10:$G$14,Sheet1!$A$1:$C$5,Sheet1!$B$20",
        None,
        |_| {},
    );
    expect(
        &pages(&data),
        &[("E10 F10 G10", "G14"), ("A1 B1 C1", "C5"), ("B20", "B20")],
    );
}

/// Whole columns print to the last used row, whole rows to the last used
/// column, and stated cells beside them still print.
#[test]
fn whole_columns_and_rows_print_as_far_as_the_sheet_is_used() {
    let data = workbook("Sheet1!$A$1:$B$2", None, |_| {});
    let data = with_print_area(&data, "Sheet1!$I:$J,Sheet1!$E$1:$F$5,Sheet1!$8:$9");
    expect(&pages(&data)[..2], &[("I1 J1", "J30"), ("E1 F1", "F5")]);
    let last = pages(&data).pop().unwrap();
    assert_eq!(corners(&[last])[0].1, "J9");
}

/// `data` with one part of its package rewritten.
fn edit_part(data: &[u8], name: &str, edit: impl Fn(&str) -> String) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).unwrap();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut part, &mut bytes).unwrap();
        let part_name = part.name().unwrap().into_owned();
        if part_name == name {
            bytes = edit(std::str::from_utf8(&bytes).unwrap()).into_bytes();
        }
        out.start_file(part_name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut out, &bytes).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// Swap the print area for one umya would not write whole.
fn with_print_area(data: &[u8], definition: &str) -> Vec<u8> {
    edit_part(data, "xl/workbook.xml", |xml| {
        let start = xml.find("_xlnm.Print_Area").unwrap();
        let text = start + xml[start..].find('>').unwrap() + 1;
        let end = text + xml[text..].find('<').unwrap();
        // Excel names the sheet by index, which umya leaves out.
        format!(
            r#"{} localSheetId="0">{definition}{}"#,
            &xml[..text - 1],
            &xml[end..]
        )
    })
}

/// The titles repeat above and to the left of an area that starts past them,
/// and not beside one that does not.
#[test]
fn titles_print_on_every_area_past_them() {
    let data = workbook(
        "Sheet1!$A$1:$C$5,Sheet1!$E$20:$F$24",
        Some("Sheet1!$A:$B,Sheet1!$2:$3"),
        |_| {},
    );
    let pages = pages(&data);
    expect(&pages, &[("A1 B1 C1", "C5"), ("A2 B2 E2 F2", "F24")]);
    let table = &pages[1].table;
    assert_eq!((table.rows.len(), table.header_row_count), (7, 2));
    assert_eq!(table.column_widths.len(), 4);
}

/// Titles that begin before an area and end in it print whole on every page.
#[test]
fn titles_reaching_into_an_area_print_whole() {
    let break_after = |row: u32| {
        move |sheet: &mut umya_spreadsheet::Worksheet| {
            let mut brk = umya_spreadsheet::Break::default();
            brk.set_id(row);
            brk.set_manual_page_break(true);
            sheet.get_row_breaks_mut().add_break_list(brk);
        }
    };
    let titles = Some("Sheet1!$B:$C,Sheet1!$7:$9");
    let whole = pages(&workbook("Sheet1!$C$8:$E$14", titles, |_| {}));
    expect(&whole, &[("B7 C7 D7 E7", "E14")]);
    assert_eq!(whole[0].table.rows.len(), 8);
    assert_eq!(whole[0].table.header_row_count, 3);

    let data = workbook("Sheet1!$C$8:$E$14", titles, break_after(11));
    let (doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let split = sheet_pages(doc);
    expect(&split, &[("B7 C7 D7 E7", "E11"), ("B7 C7 D7 E7", "E14")]);
    let row_counts: Vec<usize> = split.iter().map(|page| page.table.rows.len()).collect();
    assert_eq!(row_counts, [5, 6]);
}

/// Printed headings keep naming the titles' own rows and columns.
#[test]
fn headings_name_the_titles_rows_and_columns() {
    let data = workbook(
        "Sheet1!$E$20:$F$21",
        Some("Sheet1!$A:$A,Sheet1!$2:$2"),
        |sheet| {
            sheet.get_cell_mut("A2").set_value("title");
        },
    );
    let data = edit_part(&data, "xl/worksheets/sheet1.xml", |xml| {
        xml.replacen(
            "</sheetData>",
            r#"</sheetData><printOptions headings="1"/>"#,
            1,
        )
    });
    let pages = pages(&data);
    assert_eq!(corners(&pages)[0].0, " A E F");
    let numbers: Vec<String> = pages[0]
        .table
        .rows
        .iter()
        .map(|row| cell_text(&row.cells[0]))
        .collect();
    assert_eq!(numbers, ["", "2", "20", "21"]);
}

/// Windows Excel fits all of a sheet's areas at the smallest scale any of
/// them needs.
#[test]
fn a_fitted_sheets_areas_share_one_scale() {
    let data = workbook("Sheet1!$A$1:$B$5,Sheet1!$A$10:$J$12", None, |sheet| {
        for column in 1..=10_u32 {
            sheet
                .get_column_dimension_by_number_mut(&column)
                .set_width(20.0);
        }
    });
    let unfitted = pages(&data);
    assert!(scales(&unfitted).iter().all(Option::is_none));
    let fitted = pages(&fit_to_page(&data));
    let scales = scales(&fitted);
    assert_eq!(scales.len(), 2);
    assert!(scales[0].is_some_and(|scale| scale < 0.6), "{scales:?}");
    assert_eq!(scales[0], scales[1]);
}

fn fit_to_page(data: &[u8]) -> Vec<u8> {
    edit_part(data, "xl/worksheets/sheet1.xml", |xml| {
        let root = xml.find("<worksheet").unwrap();
        let body = root + xml[root..].find('>').unwrap() + 1;
        let rest = xml[body..].replacen("<sheetPr/>", "", 1);
        format!(
            r#"{}<sheetPr><pageSetUpPr fitToPage="1"/></sheetPr>{rest}"#,
            &xml[..body]
        )
    })
}

/// A manual break above an area must not hide the ones inside it.
#[test]
fn breaks_inside_an_area_split_it_whatever_lies_above() {
    let data = workbook(
        "Sheet1!$A$1:$C$8,Sheet1!$A$15:$C$25",
        Some("Sheet1!$2:$2"),
        |sheet| {
            for row in [4, 20] {
                let mut brk = umya_spreadsheet::Break::default();
                brk.set_id(row);
                brk.set_manual_page_break(true);
                sheet.get_row_breaks_mut().add_break_list(brk);
            }
        },
    );
    let (doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    expect(
        &sheet_pages(doc),
        &[
            ("A1 B1 C1", "C4"),
            ("A2 B2 C2", "C8"),
            ("A2 B2 C2", "C20"),
            ("A2 B2 C2", "C25"),
        ],
    );
}
