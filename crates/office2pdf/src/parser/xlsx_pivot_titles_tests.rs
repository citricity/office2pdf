use super::*;
use crate::config::ConvertOptions;
use crate::ir::{Block, Page, TableCell};
use crate::parser::Parser;
use std::io::Cursor;

fn area_of(xml: &str) -> Option<PivotLabelArea> {
    parse_pivot_label_area(xml)
}

#[test]
fn a_pivot_repeating_its_labels_reads_its_data_rows_and_label_columns() {
    let area = area_of(
        r#"<pivotTableDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" itemPrintTitles="1" outline="1">
            <location ref="B3:H40" firstHeaderRow="1" firstDataRow="2" firstDataCol="3"/>
        </pivotTableDefinition>"#,
    );

    assert_eq!(
        area,
        Some(PivotLabelArea {
            first_row: 5,
            last_row: 40,
            first_col: 2,
            last_col: 4,
        })
    );
}

#[test]
fn a_pivot_not_repeating_its_labels_or_with_one_label_column_has_no_area() {
    assert_eq!(
        area_of(
            r#"<pivotTableDefinition><location ref="A1:H40" firstHeaderRow="1" firstDataRow="2" firstDataCol="3"/></pivotTableDefinition>"#
        ),
        None
    );
    assert_eq!(
        area_of(
            r#"<pivotTableDefinition itemPrintTitles="1"><location ref="A1:H40" firstHeaderRow="1" firstDataRow="2" firstDataCol="1"/></pivotTableDefinition>"#
        ),
        None
    );
}

#[test]
fn a_row_continues_the_last_labels_left_of_its_own() {
    // Outline form over A:C: A2 starts an item, B3 a nested one, C4..C6 the
    // innermost; A7 starts the next outer item and C9 sits under B8.
    let labelled = [
        (1, 2),
        (2, 3),
        (3, 4),
        (3, 5),
        (3, 6),
        (1, 7),
        (2, 8),
        (3, 9),
    ];
    let labels = page_top_labels(
        &[PivotLabelArea {
            first_row: 2,
            last_row: 9,
            first_col: 1,
            last_col: 3,
        }],
        (1, 9),
        (1, 3),
        |column, row| labelled.contains(&(column, row)),
    );

    // Table row 4 is sheet row 5: it continues A2 and B3.
    assert_eq!(labels.get(&4), Some(&vec![(0, 1), (1, 2)]));
    // Sheet row 8 starts B8 under A7: only A7 repeats.
    assert_eq!(labels.get(&7), Some(&vec![(0, 6)]));
    // Sheet row 9 continues A7 and B8, not the closed B3.
    assert_eq!(labels.get(&8), Some(&vec![(0, 6), (1, 7)]));
    // An outer item's own row repeats nothing.
    assert_eq!(labels.get(&6), None);
}

fn inline_cell(reference: &str, text: &str) -> String {
    format!(r#"<c r="{reference}" t="inlineStr"><is><t>{text}</t></is></c>"#)
}

/// A one-sheet workbook whose pivot table (outline form, labels in A:B, data
/// in C) holds one outer item on row 2 and 120 inner items under it, rows
/// 3-122, every row 15pt tall.
fn pivot_workbook(item_print_titles: bool) -> Vec<u8> {
    let mut rows: String = format!(
        r#"<row r="1">{}{}{}</row><row r="2">{}</row>"#,
        inline_cell("A1", "Outer"),
        inline_cell("B1", "Inner"),
        inline_cell("C1", "Sum"),
        inline_cell("A2", "Region North"),
    );
    for row in 3..=122 {
        rows.push_str(&format!(
            r#"<row r="{row}">{}<c r="C{row}"><v>{row}</v></c></row>"#,
            inline_cell(&format!("B{row}"), &format!("Item {row}")),
        ));
    }
    let flag: &str = if item_print_titles { "1" } else { "0" };
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let mut write = |path: &str, body: &str| {
        zip.start_file(path, options).unwrap();
        std::io::Write::write_all(&mut zip, body.as_bytes()).unwrap();
    };
    write(
        "[Content_Types].xml",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/pivotTables/pivotTable1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.pivotTable+xml"/>
</Types>"#,
    );
    write(
        "_rels/.rels",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#,
    );
    write(
        "xl/workbook.xml",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="Pivot" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#,
    );
    write(
        "xl/_rels/workbook.xml.rels",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#,
    );
    write(
        "xl/worksheets/_rels/sheet1.xml.rels",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/pivotTable" Target="../pivotTables/pivotTable1.xml"/>
</Relationships>"#,
    );
    write(
        "xl/pivotTables/pivotTable1.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<pivotTableDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" name="P" cacheId="1" itemPrintTitles="{flag}" outline="1" outlineData="1">
<location ref="A1:C122" firstHeaderRow="1" firstDataRow="1" firstDataCol="2"/>
</pivotTableDefinition>"#
        ),
    );
    write(
        "xl/worksheets/sheet1.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<sheetFormatPr defaultRowHeight="15" customHeight="1"/>
<sheetData>{rows}</sheetData>
<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>
</worksheet>"#
        ),
    );
    zip.finish().unwrap().into_inner()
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

/// The table rows whose column A reads `text`, by index.
fn rows_reading(data: &[u8], text: &str) -> (Vec<usize>, Vec<f64>) {
    let (doc, _) = super::super::XlsxParser
        .parse(data, &ConvertOptions::default())
        .unwrap();
    let Page::Sheet(page) = &doc.pages[0] else {
        panic!("a sheet page");
    };
    let rows: Vec<usize> = page
        .table
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            row.cells
                .first()
                .is_some_and(|cell| cell_text(cell) == text)
        })
        .map(|(index, _)| index)
        .collect();
    let heights: Vec<f64> = page
        .table
        .rows
        .iter()
        .filter_map(|row| row.height)
        .collect();
    let body_pt: f64 = page.size.height - page.margins.top - page.margins.bottom;
    (rows, vec![body_pt, heights.len() as f64, heights[0]])
}

#[test]
fn a_pivot_repeating_its_labels_prints_the_outer_label_atop_each_later_page() {
    let (rows, geometry) = rows_reading(&pivot_workbook(true), "Region North");
    let (body_pt, row_count, row_pt) = (geometry[0], geometry[1], geometry[2]);
    assert_eq!(row_count, 122.0, "every row has a fixed height");
    let per_page: usize = (body_pt / row_pt).floor() as usize;
    let expected: Vec<usize> = std::iter::once(1)
        .chain(
            (1..)
                .map(|page| page * per_page)
                .take_while(|row| *row < 122),
        )
        .collect();

    assert!(
        expected.len() >= 3,
        "the sheet runs over three pages at least"
    );
    assert_eq!(rows, expected);
}

#[test]
fn a_pivot_not_repeating_its_labels_prints_the_outer_label_once() {
    let (rows, _) = rows_reading(&pivot_workbook(false), "Region North");

    assert_eq!(rows, vec![1]);
}

/// The location comes from the file: rows past the sheet's last row (or a
/// `firstDataRow`/`firstDataCol` that would overflow) give no area instead
/// of overflowing.
#[test]
fn a_location_past_the_sheet_or_overflowing_has_no_area() {
    let with = |reference: &str, data_row: &str, data_col: &str| {
        area_of(&format!(
            r#"<pivotTableDefinition itemPrintTitles="1"><location ref="{reference}" firstHeaderRow="1" firstDataRow="{data_row}" firstDataCol="{data_col}"/></pivotTableDefinition>"#
        ))
    };
    assert_eq!(with("A4294967290:H4294967295", "2", "3"), None);
    assert_eq!(with("A1:H1048577", "2", "3"), None);
    assert_eq!(with("A1:H40", "4294967295", "3"), None);
    assert_eq!(
        with("B1:H40", "2", "4294967295"),
        Some(PivotLabelArea {
            first_row: 3,
            last_row: 40,
            first_col: 2,
            last_col: 8,
        })
    );
}

/// Rows of an area past the printed range repeat nothing anyone sees, so
/// they are not walked: a pivot reaching the sheet's last row costs no more
/// than the rows that print.
#[test]
fn rows_past_the_printed_range_are_not_walked() {
    let calls = std::cell::Cell::new(0usize);
    let labels = page_top_labels(
        &[PivotLabelArea {
            first_row: 2,
            last_row: 1_048_576,
            first_col: 1,
            last_col: 3,
        }],
        (1, 9),
        (1, 3),
        |column, row| {
            calls.set(calls.get() + 1);
            (column, row) == (1, 2) || (column, row) == (2, 5)
        },
    );
    assert_eq!(labels.get(&4), Some(&vec![(0, 1)]));
    assert!(calls.get() < 100, "{} label lookups", calls.get());
}

/// Streaming conversion repeats a pivot table's row labels at the page
/// breaks inside a chunk, as `parse` does.
#[test]
fn streaming_repeats_the_outer_label_at_page_breaks_inside_a_chunk() {
    let data: Vec<u8> = pivot_workbook(true);
    let (expected, _) = rows_reading(&data, "Region North");
    let (docs, _) = super::super::XlsxParser
        .parse_streaming(&data, &ConvertOptions::default(), 1_000)
        .unwrap();
    assert_eq!(docs.len(), 1, "one chunk");
    let Page::Sheet(page) = &docs[0].pages[0] else {
        panic!("a sheet page");
    };
    let rows: Vec<usize> = page
        .table
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            row.cells
                .first()
                .is_some_and(|cell| cell_text(cell) == "Region North")
        })
        .map(|(index, _)| index)
        .collect();
    assert!(expected.len() >= 3);
    assert_eq!(rows, expected);
}
