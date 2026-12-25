use super::*;

// ----- US-029: Sheet selection tests -----

#[test]
fn test_sheet_filter_single_sheet() {
    let data = build_xlsx_multi_sheet(&[
        ("Sales", &[("A1", "Revenue")]),
        ("Expenses", &[("A1", "Cost")]),
        ("Summary", &[("A1", "Total")]),
    ]);
    let parser = XlsxParser;
    let opts = ConvertOptions {
        sheet_names: Some(vec!["Expenses".to_string()]),
        ..Default::default()
    };
    let (doc, _warnings) = parser.parse(&data, &opts).unwrap();

    assert_eq!(doc.pages.len(), 1, "Should only include 1 sheet");
    let tp = get_sheet_page(&doc, 0);
    assert_eq!(tp.name, "Expenses");
    assert_eq!(cell_text(&tp.table.rows[0].cells[0]), "Cost");
}

#[test]
fn test_sheet_filter_multiple_sheets() {
    let data = build_xlsx_multi_sheet(&[
        ("Sales", &[("A1", "Revenue")]),
        ("Expenses", &[("A1", "Cost")]),
        ("Summary", &[("A1", "Total")]),
    ]);
    let parser = XlsxParser;
    let opts = ConvertOptions {
        sheet_names: Some(vec!["Sales".to_string(), "Summary".to_string()]),
        ..Default::default()
    };
    let (doc, _warnings) = parser.parse(&data, &opts).unwrap();

    assert_eq!(doc.pages.len(), 2, "Should include 2 sheets");
    let tp0 = get_sheet_page(&doc, 0);
    let tp1 = get_sheet_page(&doc, 1);
    assert_eq!(tp0.name, "Sales");
    assert_eq!(tp1.name, "Summary");
}

#[test]
fn test_sheet_filter_none_includes_all() {
    let data = build_xlsx_multi_sheet(&[("Sheet1", &[("A1", "A")]), ("Sheet2", &[("A1", "B")])]);
    let parser = XlsxParser;
    let opts = ConvertOptions {
        sheet_names: None,
        ..Default::default()
    };
    let (doc, _warnings) = parser.parse(&data, &opts).unwrap();

    assert_eq!(doc.pages.len(), 2, "None should include all sheets");
}

#[test]
fn test_sheet_filter_nonexistent_name() {
    let data = build_xlsx_multi_sheet(&[("Sheet1", &[("A1", "A")]), ("Sheet2", &[("A1", "B")])]);
    let parser = XlsxParser;
    let opts = ConvertOptions {
        sheet_names: Some(vec!["DoesNotExist".to_string()]),
        ..Default::default()
    };
    let (doc, _warnings) = parser.parse(&data, &opts).unwrap();

    assert_eq!(
        doc.pages.len(),
        0,
        "No matching sheets should produce empty document"
    );
}

// ----- Hidden worksheet tests (issue #1065) -----

/// A workbook that hides its lookup sheet prints only the two visible ones.
///
/// Modelled on the audited gift-budget workbook of issue #982: two visible
/// sheets in front of a `state="hidden"` data sheet. Excel and LibreOffice
/// both export two pages from it; office2pdf paged the hidden sheet too.
#[test]
fn test_hidden_sheet_is_not_printed() {
    let data = build_xlsx_multi_sheet_with_states(&[
        (
            "Start",
            umya_spreadsheet::SheetStateValues::Visible,
            &[("A1", "Welcome")],
        ),
        (
            "Gift budget and tracker",
            umya_spreadsheet::SheetStateValues::Visible,
            &[("A1", "Gift"), ("B1", "Budget")],
        ),
        (
            "Data",
            umya_spreadsheet::SheetStateValues::Hidden,
            &[("A1", "Lookup")],
        ),
    ]);
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    let names: Vec<&str> = doc
        .pages
        .iter()
        .map(|page| match page {
            Page::Sheet(sheet) => sheet.name.as_str(),
            _ => panic!("expected a sheet page"),
        })
        .collect();
    assert_eq!(names, vec!["Start", "Gift budget and tracker"]);
}

/// `veryHidden` is the state a sheet hidden from the unhide dialog carries;
/// Excel prints it no more than a plain hidden one.
#[test]
fn test_very_hidden_sheet_is_not_printed() {
    let data = build_xlsx_multi_sheet_with_states(&[
        (
            "Report",
            umya_spreadsheet::SheetStateValues::Visible,
            &[("A1", "Quarterly revenue")],
        ),
        (
            "Config",
            umya_spreadsheet::SheetStateValues::VeryHidden,
            &[("A1", "Region codes")],
        ),
    ]);
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    assert_eq!(doc.pages.len(), 1);
    assert_eq!(get_sheet_page(&doc, 0).name, "Report");
}

/// `--sheets Data` asks for the hidden sheet by name, which is the one way to
/// print it: the caller has overridden the workbook's own visibility.
#[test]
fn test_hidden_sheet_prints_when_named_explicitly() {
    let data = build_xlsx_multi_sheet_with_states(&[
        (
            "Start",
            umya_spreadsheet::SheetStateValues::Visible,
            &[("A1", "Welcome")],
        ),
        (
            "Data",
            umya_spreadsheet::SheetStateValues::Hidden,
            &[("A1", "Lookup")],
        ),
    ]);
    let parser = XlsxParser;
    let opts = ConvertOptions {
        sheet_names: Some(vec!["Data".to_string()]),
        ..Default::default()
    };
    let (doc, _warnings) = parser.parse(&data, &opts).unwrap();

    assert_eq!(doc.pages.len(), 1);
    let page = get_sheet_page(&doc, 0);
    assert_eq!(page.name, "Data");
    assert_eq!(cell_text(&page.table.rows[0].cells[0]), "Lookup");
}

/// The blank page a workbook with no used cells prints comes from the first
/// sheet that would actually print, not from a hidden one preceding it.
#[test]
fn test_empty_workbook_page_skips_a_hidden_first_sheet() {
    let data = build_xlsx_multi_sheet_with_states(&[
        ("Macros", umya_spreadsheet::SheetStateValues::Hidden, &[]),
        ("Blank", umya_spreadsheet::SheetStateValues::Visible, &[]),
    ]);
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    assert_eq!(doc.pages.len(), 1);
    assert_eq!(get_sheet_page(&doc, 0).name, "Blank");
}

// ----- US-035: Print area and page breaks tests -----

/// Helper: build XLSX with a print area defined name.
fn build_xlsx_with_print_area(cells: &[(&str, &str)], print_area: &str) -> Vec<u8> {
    let mut book = umya_spreadsheet::new_file();
    {
        let sheet = book.get_sheet_mut(&0).unwrap();
        sheet.set_name("Sheet1");
        for &(coord, value) in cells {
            sheet.get_cell_mut(coord).set_value(value);
        }
        sheet
            .add_defined_name("_xlnm.Print_Area", print_area)
            .unwrap();
    }
    let mut cursor = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
    cursor.into_inner()
}

/// Helper: build XLSX with row page breaks.
fn build_xlsx_with_row_breaks(cells: &[(&str, &str)], break_rows: &[u32]) -> Vec<u8> {
    let mut book = umya_spreadsheet::new_file();
    {
        let sheet = book.get_sheet_mut(&0).unwrap();
        sheet.set_name("Sheet1");
        for &(coord, value) in cells {
            sheet.get_cell_mut(coord).set_value(value);
        }
        for &row in break_rows {
            let mut brk = umya_spreadsheet::Break::default();
            brk.set_id(row);
            brk.set_manual_page_break(true);
            sheet.get_row_breaks_mut().add_break_list(brk);
        }
    }
    let mut cursor = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
    cursor.into_inner()
}

/// Build a single-sheet workbook from raw XML fragments, so a test controls
/// exactly what umya reads: indentation inside a `definedName` and escaped
/// characters, which quick-xml reports as separate entity events.
fn build_xlsx_from_raw_parts(
    sheet_name_xml: &str,
    defined_names_xml: &str,
    shared_strings_xml: &str,
    sheet_data_xml: &str,
) -> Vec<u8> {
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
<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>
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
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="{sheet_name_xml}" sheetId="1" r:id="rId1"/></sheets>
{defined_names_xml}
</workbook>"#
        ),
    );
    write(
        "xl/_rels/workbook.xml.rels",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>
</Relationships>"#,
    );
    write(
        "xl/sharedStrings.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{shared_strings_xml}</sst>"#
        ),
    );
    write(
        "xl/worksheets/sheet1.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<sheetData>{sheet_data_xml}</sheetData>
</worksheet>"#
        ),
    );

    zip.finish().unwrap().into_inner()
}

#[test]
fn test_indented_print_area_still_limits_output() {
    // Pretty-printed workbooks indent a definedName's text. It must still
    // parse as an address, or the whole used range prints instead.
    let data = build_xlsx_from_raw_parts(
        "Budget",
        "<definedNames>\n  <definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">\n    Budget!$A$1:$B$2\n  </definedName>\n</definedNames>",
        "",
        r#"<row r="1"><c r="A1" t="inlineStr"><is><t>In</t></is></c><c r="B1" t="inlineStr"><is><t>In</t></is></c><c r="C1" t="inlineStr"><is><t>Out</t></is></c></row>
<row r="2"><c r="A2" t="inlineStr"><is><t>In</t></is></c><c r="B2" t="inlineStr"><is><t>In</t></is></c></row>
<row r="3"><c r="A3" t="inlineStr"><is><t>Out</t></is></c></row>"#,
    );
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    let tp = get_sheet_page(&doc, 0);
    assert_eq!(tp.table.rows.len(), 2, "Should have 2 rows from print area");
    assert_eq!(
        tp.table.rows[0].cells.len(),
        2,
        "Should have 2 columns from print area"
    );
}

#[test]
fn test_escaped_characters_in_cell_text_read_whole() {
    // quick-xml reports `&amp;` and its kin as separate entity events. Each
    // string must still read whole, not just the text after the last entity.
    let data = build_xlsx_from_raw_parts(
        "R&amp;D",
        "",
        r#"<si><t>R&amp;D budget</t></si><si><r><t>Q1 &lt;draft&gt;</t></r><r><rPr><b/></rPr><t xml:space="preserve"> &amp; notes</t></r></si>"#,
        r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="inlineStr"><is><t>Tom &amp; Jerry</t></is></c></row>"#,
    );
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    let tp = get_sheet_page(&doc, 0);
    assert_eq!(tp.name, "R&D");
    assert_eq!(cell_text(&tp.table.rows[0].cells[0]), "R&D budget");
    assert_eq!(cell_text(&tp.table.rows[0].cells[1]), "Q1 <draft> & notes");
    assert_eq!(cell_text(&tp.table.rows[0].cells[2]), "Tom & Jerry");
}

#[test]
fn test_print_area_limits_output() {
    let data = build_xlsx_with_print_area(
        &[
            ("A1", "In"),
            ("B1", "In"),
            ("C1", "Out"),
            ("D1", "Out"),
            ("A2", "In"),
            ("B2", "In"),
            ("C2", "Out"),
            ("A3", "Out"),
            ("B3", "Out"),
            ("A4", "Out"),
        ],
        "Sheet1!$A$1:$B$2",
    );
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    assert_eq!(doc.pages.len(), 1);
    let tp = get_sheet_page(&doc, 0);
    assert_eq!(tp.table.rows.len(), 2, "Should have 2 rows from print area");
    assert_eq!(
        tp.table.rows[0].cells.len(),
        2,
        "Should have 2 columns from print area"
    );
    assert_eq!(cell_text(&tp.table.rows[0].cells[0]), "In");
    assert_eq!(cell_text(&tp.table.rows[0].cells[1]), "In");
    assert_eq!(cell_text(&tp.table.rows[1].cells[0]), "In");
    assert_eq!(cell_text(&tp.table.rows[1].cells[1]), "In");
    assert_eq!(tp.table.column_widths.len(), 2);
}

#[test]
fn test_print_area_without_dollar_signs() {
    let data = build_xlsx_with_print_area(
        &[("A1", "X"), ("B1", "Y"), ("A2", "Z"), ("B2", "W")],
        "Sheet1!A1:A2",
    );
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    let tp = get_sheet_page(&doc, 0);
    assert_eq!(tp.table.rows.len(), 2);
    assert_eq!(tp.table.rows[0].cells.len(), 1, "Only column A");
    assert_eq!(cell_text(&tp.table.rows[0].cells[0]), "X");
    assert_eq!(cell_text(&tp.table.rows[1].cells[0]), "Z");
}

#[test]
fn test_no_print_area_includes_all() {
    let data = build_xlsx_bytes("Sheet1", &[("A1", "All"), ("C3", "Data")]);
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    let tp = get_sheet_page(&doc, 0);
    assert_eq!(tp.table.rows.len(), 3);
    assert_eq!(tp.table.rows[0].cells.len(), 3);
}

#[test]
fn test_row_page_breaks_split_into_pages() {
    let data = build_xlsx_with_row_breaks(
        &[
            ("A1", "R1"),
            ("A2", "R2"),
            ("A3", "R3"),
            ("A4", "R4"),
            ("A5", "R5"),
        ],
        &[2],
    );
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    assert_eq!(doc.pages.len(), 2, "Break should split into 2 pages");
    let tp0 = get_sheet_page(&doc, 0);
    let tp1 = get_sheet_page(&doc, 1);

    assert_eq!(tp0.table.rows.len(), 2, "First page: rows 1-2");
    assert_eq!(cell_text(&tp0.table.rows[0].cells[0]), "R1");
    assert_eq!(cell_text(&tp0.table.rows[1].cells[0]), "R2");

    assert_eq!(tp1.table.rows.len(), 3, "Second page: rows 3-5");
    assert_eq!(cell_text(&tp1.table.rows[0].cells[0]), "R3");
    assert_eq!(cell_text(&tp1.table.rows[1].cells[0]), "R4");
    assert_eq!(cell_text(&tp1.table.rows[2].cells[0]), "R5");
}

/// Every cell text of each page, in printing order.
fn page_texts(doc: &Document) -> Vec<Vec<String>> {
    (0..doc.pages.len())
        .map(|index| {
            get_sheet_page(doc, index)
                .table
                .rows
                .iter()
                .flat_map(|row| row.cells.iter().map(cell_text))
                .filter(|text| !text.is_empty())
                .collect()
        })
        .collect()
}

/// Excel prints down, then over: the rows below a manual break come before
/// the second page-column of the rows above it.
#[test]
fn rows_below_a_manual_break_print_before_the_next_page_column() {
    let data = build_xlsx_with_row_breaks(
        &[
            ("A1", "top left"),
            ("T1", "top right"),
            ("A3", "bottom left"),
            ("T3", "bottom right"),
        ],
        &[2],
    );
    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();

    let order: Vec<Vec<String>> = page_texts(&doc);
    let position = |text: &str| {
        order
            .iter()
            .position(|page| page.iter().any(|cell| cell == text))
            .unwrap_or_else(|| panic!("{text} did not print: {order:?}"))
    };
    assert_eq!(position("top left"), 0);
    assert_eq!(position("bottom left"), 1);
    assert_eq!(position("bottom right"), position("top right") + 1);
}

/// Only the sheet's last page-column ends at its last row with ink, so a
/// break's rows that are blank there still print a page when later ones are
/// not, and none when nothing follows.
#[test]
fn blank_rows_between_breaks_end_only_the_last_page_column() {
    let pages_with_right_cell_at = |right: &str| {
        let data = build_xlsx_with_row_breaks(
            &[("A1", "a"), ("A3", "b"), ("A5", "c"), (right, "right")],
            &[2, 4],
        );
        let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
        page_texts(&doc)
    };
    let last: Vec<Vec<String>> = pages_with_right_cell_at("T5");
    let first: Vec<Vec<String>> = pages_with_right_cell_at("T1");
    assert_eq!(last.last(), Some(&vec!["right".to_string()]));
    assert_eq!(first.last(), Some(&vec!["right".to_string()]));
    assert_eq!(last.len(), first.len() + 2);
}

#[test]
fn test_multiple_row_page_breaks() {
    let data = build_xlsx_with_row_breaks(
        &[
            ("A1", "R1"),
            ("A2", "R2"),
            ("A3", "R3"),
            ("A4", "R4"),
            ("A5", "R5"),
            ("A6", "R6"),
        ],
        &[2, 4],
    );
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    assert_eq!(doc.pages.len(), 3, "Two breaks should produce 3 pages");
    let tp0 = get_sheet_page(&doc, 0);
    let tp1 = get_sheet_page(&doc, 1);
    let tp2 = get_sheet_page(&doc, 2);

    assert_eq!(tp0.table.rows.len(), 2);
    assert_eq!(tp1.table.rows.len(), 2);
    assert_eq!(tp2.table.rows.len(), 2);

    assert_eq!(cell_text(&tp0.table.rows[0].cells[0]), "R1");
    assert_eq!(cell_text(&tp1.table.rows[0].cells[0]), "R3");
    assert_eq!(cell_text(&tp2.table.rows[0].cells[0]), "R5");
}

#[test]
fn test_no_page_breaks_single_page() {
    let data = build_xlsx_bytes("Sheet1", &[("A1", "R1"), ("A2", "R2"), ("A3", "R3")]);
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    assert_eq!(doc.pages.len(), 1);
    let tp = get_sheet_page(&doc, 0);
    assert_eq!(tp.table.rows.len(), 3);
}

#[test]
fn test_page_break_column_widths_preserved() {
    let data = build_xlsx_with_row_breaks(
        &[("A1", "R1"), ("B1", "R1B"), ("A2", "R2"), ("B2", "R2B")],
        &[1],
    );
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    assert_eq!(doc.pages.len(), 2);
    let tp0 = get_sheet_page(&doc, 0);
    let tp1 = get_sheet_page(&doc, 1);
    assert_eq!(tp0.table.column_widths.len(), 2);
    assert_eq!(tp1.table.column_widths.len(), 2);
    assert_eq!(tp0.table.column_widths, tp1.table.column_widths);
}

// --- US-036: Sheet headers and footers ---

/// Parse a header/footer string against a fixed sheet name, discarding
/// warnings. Tests that care about either pass them explicitly instead.
fn parse_hf(format_str: &str) -> Option<HeaderFooter> {
    parse_hf_format_string(format_str, "Sheet1", None, &mut Vec::new())
}

/// The concatenated text of every section, in left/center/right order.
fn hf_section_texts(hf: &HeaderFooter) -> Vec<String> {
    hf.paragraphs
        .iter()
        .map(|p| {
            p.elements
                .iter()
                .filter_map(|e| match e {
                    HFInline::Run(run) => Some(run.text.clone()),
                    _ => None,
                })
                .collect::<String>()
        })
        .collect()
}

/// `&A` prints the worksheet name (issue #690).
///
/// This is the exact `<oddHeader>` of
/// `tests/fixtures/xlsx/libreoffice/page_scale.xlsx`. `&A` was its only
/// content, so the catch-all arm left the section empty and the header
/// paragraph was dropped entirely — Excel prints "Sheet1".
#[test]
fn test_sheet_name_code_resolves_to_the_worksheet_name() {
    let hf = parse_hf_format_string(
        r#"&C&"Times New Roman,Regular"&12&A"#,
        "Sheet1",
        None,
        &mut Vec::new(),
    )
    .expect("a header whose only content is &A still produces a paragraph");

    assert_eq!(hf_section_texts(&hf), vec!["Sheet1"]);
    assert_eq!(hf.paragraphs[0].style.alignment, Some(Alignment::Center));
}

/// Triangulation: the name comes from the sheet, not from a constant.
#[test]
fn test_sheet_name_code_uses_the_actual_sheet_name() {
    let hf =
        parse_hf_format_string("&C&A", "Q3 Budget", None, &mut Vec::new()).expect("header parsed");

    assert_eq!(hf_section_texts(&hf), vec!["Q3 Budget"]);
}

/// `&A` composes with surrounding literal text and with other field codes,
/// in whichever section it appears.
#[test]
fn test_sheet_name_code_composes_with_text_and_other_fields() {
    let hf = parse_hf_format_string("&LSheet: &A&RPage &P", "Summary", None, &mut Vec::new())
        .expect("header parsed");

    assert_eq!(hf_section_texts(&hf), vec!["Sheet: Summary", "Page "]);
    assert_eq!(hf.paragraphs[0].style.alignment, Some(Alignment::Left));
    assert_eq!(hf.paragraphs[1].style.alignment, Some(Alignment::Right));
    assert!(
        hf.paragraphs[1]
            .elements
            .iter()
            .any(|e| matches!(e, HFInline::PageNumber(_))),
        "&P must still resolve alongside &A"
    );
}

/// Codes naming data the parser does not hold are reported rather than
/// silently discarded by a catch-all (issue #690).
///
/// Without a source path, print date and time or a section picture, `&F`,
/// `&Z`, `&D`, `&T` and `&G` have nothing to print.
#[test]
fn test_unresolvable_field_codes_warn_instead_of_vanishing() {
    for (code, description) in [
        ("&F", "&F (file name)"),
        ("&Z", "&Z (file path)"),
        ("&D", "&D (print date)"),
        ("&T", "&T (print time)"),
        ("&G", "&G (picture)"),
    ] {
        let mut warnings: Vec<ConvertWarning> = Vec::new();
        parse_hf_format_string(&format!("&C{code}"), "Sheet1", None, &mut warnings);

        assert!(
            warnings.iter().any(|w| matches!(
                w,
                ConvertWarning::UnsupportedElement { format, element }
                    if format == "XLSX" && element.contains(description)
            )),
            "{code} must be reported, got {warnings:?}"
        );
    }
}

/// A code that resolves must not also warn.
#[test]
fn test_resolved_field_codes_do_not_warn() {
    let mut warnings: Vec<ConvertWarning> = Vec::new();
    parse_hf_format_string("&C&A &P of &N", "Sheet1", None, &mut warnings);

    assert!(
        warnings.is_empty(),
        "expected no warnings, got {warnings:?}"
    );
}

#[test]
fn test_parse_hf_format_string_empty() {
    assert!(parse_hf("").is_none());
    assert!(parse_hf("   ").is_none());
}

#[test]
fn test_parse_hf_format_string_center_only() {
    let hf = parse_hf("My Report").unwrap();
    assert_eq!(hf.paragraphs.len(), 1);
    assert_eq!(hf.paragraphs[0].style.alignment, Some(Alignment::Center));
    assert_eq!(hf.paragraphs[0].elements.len(), 1);
    match &hf.paragraphs[0].elements[0] {
        HFInline::Run(r) => assert_eq!(r.text, "My Report"),
        _ => panic!("Expected Run"),
    }
}

#[test]
fn test_parse_hf_format_string_left_center_right() {
    let hf = parse_hf("&LLeft Text&CCenter Text&RRight Text").unwrap();
    assert_eq!(hf.paragraphs.len(), 3);

    assert_eq!(hf.paragraphs[0].style.alignment, Some(Alignment::Left));
    match &hf.paragraphs[0].elements[0] {
        HFInline::Run(r) => assert_eq!(r.text, "Left Text"),
        _ => panic!("Expected Run"),
    }

    assert_eq!(hf.paragraphs[1].style.alignment, Some(Alignment::Center));
    match &hf.paragraphs[1].elements[0] {
        HFInline::Run(r) => assert_eq!(r.text, "Center Text"),
        _ => panic!("Expected Run"),
    }

    assert_eq!(hf.paragraphs[2].style.alignment, Some(Alignment::Right));
    match &hf.paragraphs[2].elements[0] {
        HFInline::Run(r) => assert_eq!(r.text, "Right Text"),
        _ => panic!("Expected Run"),
    }
}

#[test]
fn test_parse_hf_format_string_page_numbers() {
    let hf = parse_hf("&CPage &P of &N").unwrap();
    assert_eq!(hf.paragraphs.len(), 1);
    let elems = &hf.paragraphs[0].elements;
    assert_eq!(elems.len(), 4);
    match &elems[0] {
        HFInline::Run(r) => assert_eq!(r.text, "Page "),
        _ => panic!("Expected Run"),
    }
    assert!(matches!(elems[1], HFInline::PageNumber(_)));
    match &elems[2] {
        HFInline::Run(r) => assert_eq!(r.text, " of "),
        _ => panic!("Expected Run"),
    }
    assert!(matches!(elems[3], HFInline::TotalPages(_)));
}

#[test]
fn test_parse_hf_format_string_escaped_ampersand() {
    let hf = parse_hf("&CA && B").unwrap();
    assert_eq!(hf.paragraphs.len(), 1);
    match &hf.paragraphs[0].elements[0] {
        HFInline::Run(r) => assert_eq!(r.text, "A & B"),
        _ => panic!("Expected Run"),
    }
}

#[test]
fn test_parse_hf_format_string_font_codes_skipped() {
    let hf = parse_hf(r#"&C&"Arial"&12Hello"#).unwrap();
    assert_eq!(hf.paragraphs.len(), 1);
    match &hf.paragraphs[0].elements[0] {
        HFInline::Run(r) => assert_eq!(r.text, "Hello"),
        _ => panic!("Expected Run"),
    }
}

/// Helper: build an XLSX with a custom header on the sheet.
fn build_xlsx_with_header(header_str: &str) -> Vec<u8> {
    let mut book = umya_spreadsheet::new_file();
    {
        let sheet = book.get_sheet_mut(&0).unwrap();
        sheet.get_cell_mut("A1").set_value("Data");
        sheet
            .get_header_footer_mut()
            .get_odd_header_mut()
            .set_value(header_str);
    }
    let mut buf = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut buf).unwrap();
    buf.into_inner()
}

/// Helper: build an XLSX with a custom footer on the sheet.
fn build_xlsx_with_footer(footer_str: &str) -> Vec<u8> {
    let mut book = umya_spreadsheet::new_file();
    {
        let sheet = book.get_sheet_mut(&0).unwrap();
        sheet.get_cell_mut("A1").set_value("Data");
        sheet
            .get_header_footer_mut()
            .get_odd_footer_mut()
            .set_value(footer_str);
    }
    let mut buf = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut buf).unwrap();
    buf.into_inner()
}

#[test]
fn cdata_header_footer_text_preserves_text_and_bold_in_both_parser_paths() {
    for is_header in [true, false] {
        let original = if is_header {
            build_xlsx_with_header("CDATA_PLACEHOLDER")
        } else {
            build_xlsx_with_footer("CDATA_PLACEHOLDER")
        };
        let data = rewrite_zip_parts(
            &original,
            |name| name == "xl/worksheets/sheet1.xml",
            |xml| {
                xml.replace(
                    "CDATA_PLACEHOLDER",
                    r#"<![CDATA[&C&"-,Bold"Research && Development]]>"#,
                )
            },
        );
        let (document, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
        let (chunks, _) = XlsxParser
            .parse_streaming(&data, &ConvertOptions::default(), 100)
            .unwrap();
        for parsed in std::iter::once(&document).chain(chunks.iter()) {
            let sheet = get_sheet_page(parsed, 0);
            let section = if is_header {
                &sheet.header
            } else {
                &sheet.footer
            };
            let section = section.as_ref().expect("header/footer parsed");
            assert_eq!(hf_section_texts(section), vec!["Research & Development"]);
            let HFInline::Run(run) = &section.paragraphs[0].elements[0] else {
                panic!("expected text run");
            };
            assert_eq!(run.style.bold, Some(true));
        }
    }
}

#[test]
fn normal_font_color_precedence_is_independent_of_xml_attribute_order() {
    let cases: &[(&str, Color)] = &[
        (r#"theme="1" rgb="FFFFFF""#, Color::black()),
        (r#"rgb="FFFFFF" theme="1""#, Color::black()),
        (r#"theme="0" rgb="000000""#, Color::new(255, 255, 255)),
        (r#"rgb="000000" theme="0""#, Color::new(255, 255, 255)),
        (
            r#"indexed="2" theme="1" rgb="FFFFFF""#,
            Color::new(255, 0, 0),
        ),
        (
            r#"rgb="FFFFFF" theme="1" indexed="2""#,
            Color::new(255, 0, 0),
        ),
        (
            r#"tint="1" theme="1" rgb="000000""#,
            Color::new(255, 255, 255),
        ),
        (
            r#"rgb="000000" theme="1" tint="1""#,
            Color::new(255, 255, 255),
        ),
        (r#"rgb="FF123456""#, Color::new(0x12, 0x34, 0x56)),
    ];
    for is_header in [true, false] {
        let original = if is_header {
            build_xlsx_with_header("&CReport title")
        } else {
            build_xlsx_with_footer("&CReport footer")
        };
        for &(attributes, expected) in cases {
            let data = rewrite_zip_parts(
                &original,
                |name| name == "xl/styles.xml",
                |xml| {
                    let start = xml.find("<color ").expect("Normal font color");
                    let end = start + xml[start..].find("/>").unwrap() + 2;
                    format!("{}<color {attributes}/>{}", &xml[..start], &xml[end..])
                },
            );
            let (document, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
            let (chunks, _) = XlsxParser
                .parse_streaming(&data, &ConvertOptions::default(), 100)
                .unwrap();
            for parsed in std::iter::once(&document).chain(chunks.iter()) {
                let sheet = get_sheet_page(parsed, 0);
                let section = if is_header {
                    &sheet.header
                } else {
                    &sheet.footer
                };
                let HFInline::Run(run) = &section.as_ref().unwrap().paragraphs[0].elements[0]
                else {
                    panic!("expected header/footer text");
                };
                assert_eq!(
                    run.style.color,
                    Some(expected),
                    "color attributes: {attributes}"
                );
            }
        }
    }
}

/// Helper: build an XLSX whose sheet states `<pageMargins>` alongside a footer.
fn build_xlsx_with_footer_margins(footer_str: &str, footer_in: f64, bottom_in: f64) -> Vec<u8> {
    let mut book = umya_spreadsheet::new_file();
    {
        let sheet = book.get_sheet_mut(&0).unwrap();
        sheet.get_cell_mut("A1").set_value("Data");
        sheet
            .get_header_footer_mut()
            .get_odd_footer_mut()
            .set_value(footer_str);
        let margins = sheet.get_page_margins_mut();
        margins.set_footer(footer_in);
        margins.set_bottom(bottom_in);
    }
    let mut buf = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut buf).unwrap();
    buf.into_inner()
}

/// Excel measures a printed footer up from the page's bottom edge, through
/// `<pageMargins>/@footer` (issue #1142).
///
/// The story carries the margin as the source states it, in paper points. The
/// whole-point floor, the 2pt band inset and the seat itself are the
/// renderer's: a fitted sheet floors the margin in sheet points, which cannot
/// be recovered from a value floored on paper (issue #1552).
#[test]
fn a_sheet_footer_is_seated_from_the_page_bottom_edge() {
    let data = build_xlsx_with_footer_margins("&LSensitivity: Internal", 0.3, 0.75);
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    let footer = get_sheet_page(&doc, 0)
        .footer
        .as_ref()
        .expect("the sheet states a footer");
    assert!(
        (footer
            .distance_from_edge
            .expect("the footer margin is stated")
            - 21.6)
            .abs()
            < 1e-9,
        "0.3in is 21.6pt of footer margin, carried unrounded: {:?}",
        footer.distance_from_edge
    );
}

/// Excel clamps a declared footer margin to 0.25in before seating it on the
/// paper edge. A sheet with no `<pageMargins>` takes Excel's 0.3in default
/// (issue #1931).
#[test]
fn a_declared_footer_margin_uses_excels_quarter_inch_floor() {
    let parser = XlsxParser;
    for (footer_in, expected_pt) in [(0.0, 18.0), (0.1, 18.0), (0.26, 18.72), (0.3, 21.6)] {
        let original = build_xlsx_with_footer_margins("&LSensitivity: Internal", 0.3, 0.75);
        let data = rewrite_zip_parts(
            &original,
            |name| name == "xl/worksheets/sheet1.xml",
            |xml| {
                let needle: &str = "footer=\"0.3\"";
                assert!(xml.contains(needle), "writer emitted {needle}");
                xml.replace(needle, &format!("footer=\"{footer_in}\""))
            },
        );

        let (document, _) = parser.parse(&data, &ConvertOptions::default()).unwrap();
        let footer = get_sheet_page(&document, 0)
            .footer
            .as_ref()
            .expect("the sheet states a footer");
        assert!(
            (footer.distance_from_edge.expect("margin was parsed") - expected_pt).abs() < 1e-9,
            "declared footer={footer_in}in"
        );

        let (chunks, _) = parser
            .parse_streaming(&data, &ConvertOptions::default(), 100)
            .unwrap();
        let footer = get_sheet_page(&chunks[0], 0)
            .footer
            .as_ref()
            .expect("the streaming sheet states a footer");
        assert!(
            (footer
                .distance_from_edge
                .expect("streaming margin was parsed")
                - expected_pt)
                .abs()
                < 1e-9,
            "streaming declared footer={footer_in}in"
        );
    }
}

/// Excel on Windows prints a declared footer margin as stated, down to 0:
/// one-factor probes at 0, 0.1 and 0.25in put the footer's baseline that
/// much closer to the paper's edge each time. The Mac quarter-inch floor
/// held it at 0.25in.
#[test]
fn a_windows_layout_footer_margin_has_no_quarter_inch_floor() {
    let parser = XlsxParser;
    let options = ConvertOptions {
        layout: crate::config::Layout::Windows,
        ..ConvertOptions::default()
    };
    for (footer_in, expected_pt) in [(0.0, 0.0), (0.1, 7.2), (0.3, 21.6)] {
        let original = build_xlsx_with_footer_margins("&LSensitivity: Internal", 0.3, 0.75);
        let data = rewrite_zip_parts(
            &original,
            |name| name == "xl/worksheets/sheet1.xml",
            |xml| xml.replace("footer=\"0.3\"", &format!("footer=\"{footer_in}\"")),
        );
        let (document, _) = parser.parse(&data, &options).unwrap();
        let footer = get_sheet_page(&document, 0)
            .footer
            .as_ref()
            .expect("the sheet states a footer");
        assert!(
            (footer.distance_from_edge.expect("margin was parsed") - expected_pt).abs() < 1e-9,
            "declared footer={footer_in}in: {:?}",
            footer.distance_from_edge
        );
    }
}

/// Triangulation for the seat: it tracks `@footer`, and nothing else on the
/// page moves it (issue #1142).
#[test]
fn a_sheet_footer_seat_follows_its_own_margin_not_the_bottom_one() {
    let parser = XlsxParser;
    let seat_of = |footer_in: f64, bottom_in: f64| -> Option<f64> {
        let data = build_xlsx_with_footer_margins("&LSensitivity: Internal", footer_in, bottom_in);
        let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
        get_sheet_page(&doc, 0)
            .footer
            .as_ref()
            .expect("the sheet states a footer")
            .distance_from_edge
    };

    assert_eq!(seat_of(0.5, 0.75), Some(36.0), "0.5in is 36pt");
    assert_eq!(
        seat_of(0.5, 1.5),
        Some(36.0),
        "doubling the bottom margin must not move the footer"
    );
    assert_eq!(seat_of(1.0, 1.5), Some(72.0), "1.0in is 72pt");
}

/// A sheet that states no `<pageMargins>` takes Excel's own 0.3in default.
///
/// The element is stripped from the written package rather than simply left
/// unset: umya writes Excel's own `footer="0.3"` for a margin the workbook
/// never set, which would reach the same 21.6pt down the declared branch and
/// leave this fallback untested (issue #1812).
#[test]
fn a_sheet_footer_without_page_margins_takes_excels_default() {
    let data = remove_page_margins(&build_xlsx_with_footer("&LSensitivity: Internal"));
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    let footer = get_sheet_page(&doc, 0)
        .footer
        .as_ref()
        .expect("the sheet states a footer");
    assert!(
        (footer
            .distance_from_edge
            .expect("the default margin is stated")
            - 21.6)
            .abs()
            < 1e-9,
        "Excel's default footer margin is 0.3in = 21.6pt: {:?}",
        footer.distance_from_edge
    );
}

/// Whether each section of a parsed footer takes Excel's rich-text drop, in
/// paragraph order.
fn hf_section_richness(hf: &HeaderFooter) -> Vec<bool> {
    hf.paragraphs
        .iter()
        .map(|paragraph| paragraph.sheet_section_is_rich)
        .collect()
}

/// A section whose text is one uniform run is drawn through Excel's plain
/// path, and a face, size or colour code ahead of all of its text does not
/// change that (issue #1552).
///
/// Native Excel-for-Mac exports of one-factor variants of
/// `tests/fixtures/xlsx/issue_1181_fit_to_height.xlsx` seat
/// `&L&"Aptos"&8&K000000 Sensitivity: Internal`, its `&KFF0000` twin and the
/// codeless `&L&8 Sensitivity: Internal` all on the same whole point, one
/// point above every form that splits the text.
#[test]
fn a_sheet_footer_section_of_one_uniform_run_is_plain() {
    for format_str in [
        r#"&L&"Aptos"&8&K000000 Sensitivity: Internal"#,
        r#"&L&"Aptos"&8&KFF0000 Sensitivity: Internal"#,
        "&L&8 Sensitivity: Internal",
        "&CPage &P of &N",
    ] {
        let hf = parse_hf(format_str).expect("the section has text");
        assert_eq!(
            hf_section_richness(&hf),
            vec![false],
            "{format_str:?} is one uniform run and must stay plain"
        );
    }
}

/// A section that changes face or size partway through its text is drawn
/// through Excel's rich-text path, which seats it one point lower and one
/// point further left (issue #1552).
///
/// The Sensitivity label Excel writes — a 1pt `#` marker run in the Normal
/// font ahead of the 8pt Aptos text — is the reported case; a switch in the
/// middle of the words is the same path.
#[test]
fn a_second_run_marks_a_sheet_footer_section_rich() {
    for format_str in [
        r#"&L_x000D_&1#&"Aptos"&8&K000000 Sensitivity: Internal"#,
        r#"&L&1#&"Aptos"&8 Sensitivity: Internal"#,
        r#"&L&"Aptos"&8 Sensitivity: &"Arial"&8Internal"#,
    ] {
        let hf = parse_hf(format_str).expect("the section has text");
        assert_eq!(
            hf_section_richness(&hf),
            vec![true],
            "{format_str:?} changes formatting inside its text and must be rich"
        );
    }
}

/// A line break alone puts a section on the rich-text path, even when the
/// broken-off line carries no ink and is not materialised (issue #1552).
///
/// `&L_x000D_&"Aptos"&8 Sensitivity: Internal` is one uniform run after a
/// carriage return; native Excel seats it with the two-run forms, a point
/// below the same string without the return.
#[test]
fn a_line_break_marks_a_sheet_footer_section_rich() {
    let hf =
        parse_hf(r#"&L_x000D_&"Aptos"&8 Sensitivity: Internal"#).expect("the section has text");
    assert_eq!(
        hf_section_texts(&hf),
        vec![" Sensitivity: Internal"],
        "the blank leading line is still not materialised"
    );
    assert_eq!(hf_section_richness(&hf), vec![true]);

    let two_lines = parse_hf(
        r#"&L&"Aptos"&8Line one
Sensitivity: Internal"#,
    )
    .expect("the section has text");
    assert_eq!(
        hf_section_richness(&two_lines),
        vec![true, true],
        "every line of a broken section shares the section's path"
    );
}

/// The path is decided per section: Excel seats a rich left section and a
/// plain right section of the same footer one point apart (issue #1552).
#[test]
fn sheet_footer_sections_take_their_own_richness() {
    let hf = parse_hf(r#"&L_x000D_&1#&"Aptos"&8&K000000 Sensitivity: Internal&R&"Aptos"&8Page"#)
        .expect("both sections have text");
    assert_eq!(
        hf_section_texts(&hf),
        vec!["# Sensitivity: Internal", "Page"]
    );
    assert_eq!(hf_section_richness(&hf), vec![true, false]);
}

#[test]
fn test_xlsx_sheet_with_custom_header() {
    let data = build_xlsx_with_header("&CMonthly Report");
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    let tp = get_sheet_page(&doc, 0);
    let header = tp.header.as_ref().expect("Expected header");
    assert_eq!(header.paragraphs.len(), 1);
    assert_eq!(
        header.paragraphs[0].style.alignment,
        Some(Alignment::Center)
    );
    match &header.paragraphs[0].elements[0] {
        HFInline::Run(r) => assert_eq!(r.text, "Monthly Report"),
        _ => panic!("Expected Run"),
    }
}

#[test]
fn test_xlsx_sheet_with_page_number_footer() {
    let data = build_xlsx_with_footer("&CPage &P of &N");
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    let tp = get_sheet_page(&doc, 0);
    let footer = tp.footer.as_ref().expect("Expected footer");
    assert_eq!(footer.paragraphs.len(), 1);
    let elems = &footer.paragraphs[0].elements;
    assert_eq!(elems.len(), 4);
    assert!(matches!(elems[1], HFInline::PageNumber(_)));
    assert!(matches!(elems[3], HFInline::TotalPages(_)));
}

// ── Metadata extraction tests ──────────────────────────────────────

#[test]
fn test_parse_xlsx_extracts_metadata() {
    let mut book = umya_spreadsheet::new_file();
    {
        let props = book.get_properties_mut();
        props.set_title("My XLSX Title");
        props.set_creator("XLSX Author");
        props.set_subject("XLSX Subject");
        props.set_description("XLSX description text");
        props.set_created("2024-01-10T07:00:00Z");
        props.set_modified("2024-02-20T15:45:00Z");
    }
    {
        let sheet = book.get_sheet_mut(&0).unwrap();
        sheet.set_name("Sheet1");
        sheet.get_cell_mut("A1").set_value("Hello");
    }

    let mut buf = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut buf).unwrap();
    let data = buf.into_inner();

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    assert_eq!(doc.metadata.title.as_deref(), Some("My XLSX Title"));
    assert_eq!(doc.metadata.author.as_deref(), Some("XLSX Author"));
    assert_eq!(doc.metadata.subject.as_deref(), Some("XLSX Subject"));
    assert_eq!(
        doc.metadata.description.as_deref(),
        Some("XLSX description text")
    );
    assert_eq!(
        doc.metadata.created.as_deref(),
        Some("2024-01-10T07:00:00Z")
    );
    assert_eq!(
        doc.metadata.modified.as_deref(),
        Some("2024-02-20T15:45:00Z")
    );
}

#[test]
fn test_parse_xlsx_without_metadata_no_crash() {
    let data = build_xlsx_bytes("Sheet1", &[("A1", "test")]);
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();

    let _ = doc.metadata;
}

#[test]
fn test_hf_font_color_code_is_stripped() {
    // Excel emits &KRRGGBB for header colors; the six hex digits must not
    // leak into the text ("000000top center").
    let hf = parse_hf(
        r#"&L&"Calibri,Regular"&K000000top left&C&"Calibri,Regular"&K000000top center&R&"Calibri,Regular"&K000000top right"#,
    )
    .expect("header parsed");
    let texts: Vec<String> = hf
        .paragraphs
        .iter()
        .map(|p| {
            p.elements
                .iter()
                .filter_map(|e| match e {
                    HFInline::Run(run) => Some(run.text.clone()),
                    _ => None,
                })
                .collect::<String>()
        })
        .collect();
    assert_eq!(texts, vec!["top left", "top center", "top right"]);
}

/// The runs of a header, as text and style.
fn hf_runs(hf: &HeaderFooter) -> Vec<(String, TextStyle)> {
    hf.paragraphs
        .iter()
        .flat_map(|paragraph| paragraph.elements.iter())
        .filter_map(|element| match element {
            HFInline::Run(run) => Some((run.text.clone(), run.style.clone())),
            _ => None,
        })
        .collect()
}

/// Excel writes a theme colour as `&KTTSNNN`: a theme slot and a percentage
/// of tint, resolved as a cell's `theme`/`tint` pair is. The sign and digits
/// used to print as text.
/// Excel sets these letter by letter at their fonts' own widths, as its PDFs
/// show, so the pairs of a stand-in must not draw them together.
#[test]
fn no_header_text_is_kerned() {
    let data = build_xlsx_with_header(r#"&L&"Aptos,Regular"&14AV To&"Trebuchet MS,Bold" Ty"#);
    let (document, _) = XlsxParser
        .parse(&data, &ConvertOptions::default())
        .expect("the workbook should parse");
    let source = crate::render::typst_gen::generate_typst(&document)
        .expect("the sheet should generate")
        .source;
    for text in ["AV To", " Ty"] {
        let line = source.lines().find(|line| line.contains(text));
        let line = line.expect("the header is written");
        let (before, _) = line.split_once(text).expect("found above");
        let own = before.rsplit("#text(").next().unwrap_or_default();
        assert!(own.contains("kerning: false"), "{own}");
    }
}

#[test]
fn a_header_theme_color_code_colors_the_runs_after_it() {
    let mut book = umya_spreadsheet::new_file();
    let sheet = book.get_sheet_mut(&0).expect("a sheet");
    sheet.get_cell_mut("A1").set_value("x");
    sheet
        .get_header_footer_mut()
        .get_odd_header_mut()
        .set_value("&L&K04+000one&C&K04+080two&R&K01-000three");
    let mut data = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut data).unwrap();

    let (doc, _warnings) = XlsxParser
        .parse(&data.into_inner(), &ConvertOptions::default())
        .unwrap();
    let header = get_sheet_page(&doc, 0).header.as_ref().expect("a header");
    let runs: Vec<(String, Option<Color>)> = hf_runs(header)
        .into_iter()
        .map(|(text, style)| (text, style.color))
        .collect();
    assert_eq!(
        runs,
        [
            ("one".to_string(), Some(Color::new(0x44, 0x72, 0xC4))),
            ("two".to_string(), Some(Color::new(0xD9, 0xE1, 0xF2))),
            ("three".to_string(), Some(Color::new(0, 0, 0))),
        ]
    );
}

/// Windows Excel drops the `&K` of a colour code it cannot read and prints
/// what follows it.
#[test]
fn a_malformed_header_color_code_prints_the_text_after_it() {
    let hf = parse_hf("&L&K04mm&C&K07-01ab").expect("header parsed");
    assert_eq!(hf_section_texts(&hf), ["04mm", "07-01ab"]);
}

/// `&I`, `&U`, `&E`, `&S`, `&X` and `&Y` each turn a format on and off again.
#[test]
fn header_format_codes_toggle_their_formats() {
    for (code, is_on) in [
        (
            "I",
            (|style| style.italic == Some(true)) as fn(&TextStyle) -> bool,
        ),
        ("U", |style| style.underline == Some(true)),
        ("E", |style| style.underline == Some(true)),
        ("S", |style| style.strikethrough == Some(true)),
        ("X", |style| {
            style.vertical_align == Some(crate::ir::VerticalTextAlign::Superscript)
        }),
        ("Y", |style| {
            style.vertical_align == Some(crate::ir::VerticalTextAlign::Subscript)
        }),
    ] {
        let hf = parse_hf(&format!("&L&{code}on&{code}off")).expect("header parsed");
        let runs: Vec<(String, bool)> = hf_runs(&hf)
            .into_iter()
            .map(|(text, style)| (text, is_on(&style)))
            .collect();
        assert_eq!(
            runs,
            [("on".to_string(), true), ("off".to_string(), false)],
            "&{code}"
        );
    }
}

/// `+` and `-` name the theme's headings and body faces.
#[test]
fn a_header_theme_font_code_takes_the_theme_face() {
    let normal_font = NormalFont {
        family: "Arial".to_string(),
        size_pt: 10.0,
        color: None,
        theme_scheme: None,
        layout: crate::config::Layout::Windows,
        chartsheet_print_grid: false,
        windows_stand_in: None,
        theme_ui_script_faces: ThemeUiScriptFaces {
            minor: Some("Tahoma".to_string()),
            major: Some("Georgia".to_string()),
        },
    };
    let hf = parse_hf_format_string(
        r#"&L&"Verdana,Bold"a&"-,Regular"b&"+,Italic"c"#,
        "Sheet1",
        Some(&normal_font),
        &mut Vec::new(),
    )
    .expect("header parsed");
    let families: Vec<Option<String>> = hf_runs(&hf)
        .into_iter()
        .map(|(_, style)| style.font_family)
        .collect();
    assert_eq!(
        families,
        ["Verdana", "Tahoma", "Georgia"].map(|face| Some(face.to_string()))
    );
}

// --- Header/footer font and size codes (issue #633) ---

/// The style of the first run of the first section.
fn hf_first_style(hf: &HeaderFooter) -> TextStyle {
    hf.paragraphs
        .iter()
        .flat_map(|p| p.elements.iter())
        .find_map(|element| match element {
            HFInline::Run(run) => Some(run.style.clone()),
            _ => None,
        })
        .expect("a run in the header")
}

/// `&"Font,Style"` selects the face for the runs after it, and `&<n>` the size.
/// Both used to be parsed and discarded, so every header printed in the
/// fallback face at the document default size.
#[test]
fn test_hf_font_and_size_codes_reach_the_runs() {
    let hf = parse_hf("&L&\"Calibri,Bold\"&12left").expect("header parsed");
    let style = hf_first_style(&hf);

    assert_eq!(style.font_family.as_deref(), Some("Calibri"));
    assert_eq!(style.east_asian_font_family.as_deref(), Some("Calibri"));
    assert_eq!(style.font_size, Some(12.0));
    assert_eq!(style.bold, Some(true));
    assert_eq!(
        style.italic, None,
        "no italic word, so the default survives"
    );
}

/// A section with no codes keeps every field unset, so the renderer's own
/// defaults apply rather than being pinned by the parser.
#[test]
fn test_hf_without_codes_carries_no_style() {
    let style = hf_first_style(&parse_hf("&Lplain").expect("header parsed"));

    assert_eq!(style.font_family, None);
    assert_eq!(style.font_size, None);
    assert_eq!(style.bold, None);
    assert_eq!(style.italic, None);
}

/// Excel writes `&"-,Bold"` to change the style while keeping the face, and
/// `Regular` to turn the flags back off.
#[test]
fn test_hf_font_code_dash_keeps_the_face_and_regular_clears_the_style() {
    let hf = parse_hf("&L&\"Calibri,Bold\"bold&\"-,Regular\"plain").expect("header parsed");
    let styles: Vec<TextStyle> = hf
        .paragraphs
        .iter()
        .flat_map(|p| p.elements.iter())
        .filter_map(|element| match element {
            HFInline::Run(run) => Some(run.style.clone()),
            _ => None,
        })
        .collect();

    assert_eq!(styles.len(), 2, "one run per style change, got {styles:?}");
    assert_eq!(styles[0].bold, Some(true));
    assert_eq!(styles[1].bold, None, "Regular turns bold back off");
    assert_eq!(
        styles[1].font_family.as_deref(),
        Some("Calibri"),
        "`-` keeps the face the previous code set"
    );
}

/// A code partway through a section applies only from that point on, so the
/// text before it keeps the earlier face.
#[test]
fn test_hf_code_midway_splits_the_section() {
    let hf = parse_hf("&Lplain&\"Calibri,Regular\"styled").expect("header parsed");
    let texts: Vec<(String, Option<String>)> = hf
        .paragraphs
        .iter()
        .flat_map(|p| p.elements.iter())
        .filter_map(|element| match element {
            HFInline::Run(run) => Some((run.text.clone(), run.style.font_family.clone())),
            _ => None,
        })
        .collect();

    assert_eq!(
        texts,
        vec![
            ("plain".to_string(), None),
            ("styled".to_string(), Some("Calibri".to_string())),
        ]
    );
}

/// A header/footer run before the format string's first `&"Font"` code takes
/// the workbook's Normal font, as an unstyled cell does. Leaving it unset sent
/// it to the renderer's ambient default — a serif — so the Gantt template of
/// issue #841 printed the run ahead of its `&"Aptos"` code in a serif nothing
/// else on the sheet used (issue #951).
///
/// `_x005F_x000D_` decodes to the literal text `_x000D_`, exactly as it does
/// in the pinned native Excel probe from `Gift Budget and Tracker1.xlsx`.
/// A run ahead of any font code takes the face the Normal font resolves to
/// through the theme, not the name it declares: Excel seeds the header and
/// footer with the Normal style, and a theme-scheme Normal font paints in
/// the theme's UI-script face everywhere else on the sheet (issue #1380).
#[test]
fn a_header_footer_run_before_any_font_code_takes_the_resolved_normal_face() {
    let normal_font = NormalFont {
        family: "Calibri".to_string(),
        size_pt: 12.0,
        color: None,
        theme_scheme: Some(ThemeFontSlot::Minor),
        layout: crate::config::Layout::Mac,
        chartsheet_print_grid: false,
        windows_stand_in: None,
        theme_ui_script_faces: ThemeUiScriptFaces {
            minor: Some("맑은 고딕".to_string()),
            major: None,
        },
    };
    let hf = parse_hf_format_string("&CPage &P", "Sheet1", Some(&normal_font), &mut Vec::new())
        .expect("header parsed");
    let families: Vec<Option<String>> = hf.paragraphs[0]
        .elements
        .iter()
        .filter_map(|element| match element {
            HFInline::Run(run) => Some(run.style.font_family.clone()),
            _ => None,
        })
        .collect();
    assert!(!families.is_empty(), "the header keeps its run");
    assert!(
        families
            .iter()
            .all(|family| family.as_deref() == Some("맑은 고딕")),
        "every seeded run paints in the resolved face, got {families:?}"
    );
}

#[test]
fn a_header_footer_run_before_any_font_code_takes_the_normal_font() {
    let normal_font = NormalFont {
        family: "Corbel".to_string(),
        size_pt: 11.0,
        color: Some(Color::new(0x44, 0x54, 0x6A)),
        theme_scheme: None,
        layout: crate::config::Layout::Mac,
        chartsheet_print_grid: false,
        windows_stand_in: None,
        theme_ui_script_faces: ThemeUiScriptFaces::default(),
    };
    let hf = parse_hf_format_string(
        r#"&L_x005F_x000D_&1#&"Aptos"&8&K000000 Sensitivity: Internal"#,
        "Sheet1",
        Some(&normal_font),
        &mut Vec::new(),
    )
    .expect("footer parsed");
    let styles: Vec<(Option<String>, Option<f64>, Option<Color>)> = hf.paragraphs[0]
        .elements
        .iter()
        .filter_map(|element| match element {
            HFInline::Run(run) => Some((
                run.style.font_family.clone(),
                run.style.font_size,
                run.style.color,
            )),
            _ => None,
        })
        .collect();

    assert_eq!(
        styles,
        vec![
            (
                Some("Corbel".to_string()),
                Some(11.0),
                Some(Color::new(0x44, 0x54, 0x6A)),
            ),
            (
                Some("Corbel".to_string()),
                Some(1.0),
                Some(Color::new(0x44, 0x54, 0x6A)),
            ),
            (Some("Aptos".to_string()), Some(8.0), Some(Color::black()),),
        ],
        "the run before the code takes the whole Normal font; later codes keep their own sizes"
    );
}

/// A workbook whose Normal font could not be read leaves the family unstated,
/// exactly as before, rather than inventing one (issue #951).
#[test]
fn a_header_footer_without_a_normal_font_states_no_family() {
    let hf =
        parse_hf_format_string("&LPlain", "Sheet1", None, &mut Vec::new()).expect("footer parsed");
    let HFInline::Run(run) = &hf.paragraphs[0].elements[0] else {
        panic!("expected a run");
    };
    assert_eq!(run.style.font_family, None);
}

/// `_xHHHH_` is ECMA-376's escape for a character a spreadsheet string cannot
/// carry directly (§22.9.2.19, `ST_Xstring`). Excel writes a footer's line
/// break as `_x000D_`; we printed the seven characters (issue #929).
#[test]
fn a_header_footer_decodes_xstring_escapes() {
    let hf = parse_hf_format_string(
        r#"&L_x000D_&1#&"Aptos"&8&K000000 Sensitivity: Internal"#,
        "Sheet1",
        None,
        &mut Vec::new(),
    )
    .expect("footer parsed");
    let text: String = hf_section_texts(&hf).join("");
    assert!(
        !text.contains("_x000D_") && !text.contains("x000D"),
        "the escape is decoded, not printed: {text:?}"
    );
    assert_eq!(text, "# Sensitivity: Internal");
}

/// The escape is case-insensitive per the schema, and `_x005F_` is the way a
/// literal underscore is written — decoding it first is what lets a genuine
/// `_x000D_` in the *text* survive as seven characters (issue #929).
#[test]
fn a_header_footer_escape_is_case_insensitive_and_underscore_safe() {
    let upper = parse_hf_format_string("&Ca_x0062_c", "Sheet1", None, &mut Vec::new())
        .expect("header parsed");
    assert_eq!(hf_section_texts(&upper), vec!["abc"]);

    // `_x005F_x000D_` is a literal `_` followed by `x000D_`, not a carriage
    // return: the underscore escape is consumed and its output not rescanned.
    let literal = parse_hf_format_string("&C_x005F_x000D_", "Sheet1", None, &mut Vec::new())
        .expect("header parsed");
    assert_eq!(hf_section_texts(&literal), vec!["_x000D_"]);
}

/// A decoded carriage return breaks the section into lines rather than
/// vanishing: text after it starts a new footer line (issue #929).
#[test]
fn a_decoded_carriage_return_breaks_the_section_into_lines() {
    let hf = parse_hf_format_string("&Ltop_x000D_bottom", "Sheet1", None, &mut Vec::new())
        .expect("footer parsed");
    assert_eq!(hf_section_texts(&hf), vec!["top", "bottom"]);
    for paragraph in &hf.paragraphs {
        assert_eq!(paragraph.style.alignment, Some(Alignment::Left));
    }
}

/// A character the escape names but that no text can carry — a control code
/// other than the line break — is dropped rather than emitted raw, so it
/// cannot reach the renderer as an unprintable glyph (issue #929).
#[test]
fn a_header_footer_drops_a_decoded_control_character() {
    let hf = parse_hf_format_string("&Ca_x0007_b", "Sheet1", None, &mut Vec::new())
        .expect("header parsed");
    assert_eq!(hf_section_texts(&hf), vec!["ab"]);
}

#[test]
fn xlsx_excel_grid_boundary_remains_valid_with_bounded_print_area() {
    let data = build_xlsx_with_print_area(
        &[("A1", "Report"), ("XFD1048576", "Last valid cell")],
        "Sheet1!$A$1:$A$1",
    );
    let (document, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let sheet = get_sheet_page(&document, 0);
    assert_eq!(sheet.table.rows.len(), 1);
    assert_eq!(cell_text(&sheet.table.rows[0].cells[0]), "Report");
    let (chunks, _) = XlsxParser
        .parse_streaming(&data, &ConvertOptions::default(), 100)
        .unwrap();
    assert_eq!(chunks.len(), 1);
    assert_eq!(
        cell_text(&get_sheet_page(&chunks[0], 0).table.rows[0].cells[0]),
        "Report"
    );
}

#[test]
fn header_footer_bold_toggle_preserves_surrounding_text_and_font_styles() {
    let cases = [
        (
            r#"&C&"Arial,Regular"&BBold heading&B Regular label"#,
            vec![("Bold heading", true), (" Regular label", false)],
        ),
        (
            r#"&C&"Arial,Bold"&BRegular&B Bold again"#,
            vec![("Regular", false), (" Bold again", true)],
        ),
        (
            r#"&C&"Arial,Regular"&B&BRegular &&B literal"#,
            vec![("Regular &B literal", false)],
        ),
        (
            r#"&L&BLeft&CPlain&L continued"#,
            vec![("Left continued", true), ("Plain", false)],
        ),
    ];
    for (format, expected) in cases {
        let header = parse_hf(format).expect("header parsed");
        let actual: Vec<(&str, bool)> = header
            .paragraphs
            .iter()
            .flat_map(|paragraph| paragraph.elements.iter())
            .filter_map(|element| match element {
                HFInline::Run(run) => Some((run.text.as_str(), run.style.bold.unwrap_or(false))),
                _ => None,
            })
            .collect();
        assert_eq!(actual, expected, "{format}");
    }
}

/// Rebinds the `SpreadsheetML` namespace of the worksheet part to `prefix` and
/// prefixes every element in it (`part_with_namespace_prefix`).
fn worksheet_with_namespace_prefix(package: &[u8], prefix: &str) -> Vec<u8> {
    part_with_namespace_prefix(package, "xl/worksheets/sheet1.xml", prefix)
}

/// Rebinds the `SpreadsheetML` namespace of one `SpreadsheetML` part to
/// `prefix` and prefixes every element in it. Expanded element names,
/// attributes and text stay identical, so the package remains equivalent to
/// its default-namespace original and only the serialization differs. The part
/// is machine-written with only `SpreadsheetML` elements and no `<` inside an
/// attribute value or text node, which keeps the single-pass substitution
/// exact.
fn part_with_namespace_prefix(package: &[u8], part_name: &str, prefix: &str) -> Vec<u8> {
    use std::io::{Read, Write};

    const SHEET_MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let mut archive = zip::ZipArchive::new(Cursor::new(package)).unwrap();
    let mut rewritten = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).unwrap();
        let name: String = part.name().expect("entry name should decode").into_owned();
        let mut contents: Vec<u8> = Vec::new();
        part.read_to_end(&mut contents).unwrap();
        rewritten
            .start_file(&name, zip::write::SimpleFileOptions::default())
            .unwrap();
        if name != part_name {
            rewritten.write_all(&contents).unwrap();
            continue;
        }
        let xml: String = String::from_utf8(contents).unwrap();
        let split: usize = xml.find("?>").expect("XML declaration") + "?>".len();
        let (declaration, body) = xml.split_at(split);
        let mut prefixed: String = declaration.to_string();
        let mut characters = body.chars().peekable();
        while let Some(character) = characters.next() {
            if character != '<' {
                prefixed.push(character);
                continue;
            }
            prefixed.push('<');
            if characters.peek() == Some(&'/') {
                prefixed.push(characters.next().expect("peeked closing slash"));
            }
            prefixed.push_str(prefix);
            prefixed.push(':');
        }
        let prefixed: String = prefixed.replace(
            &format!("xmlns=\"{SHEET_MAIN_NS}\""),
            &format!("xmlns:{prefix}=\"{SHEET_MAIN_NS}\""),
        );
        rewritten.write_all(prefixed.as_bytes()).unwrap();
    }
    rewritten.finish().unwrap().into_inner()
}

/// Excel accepts a worksheet serialized with a namespace prefix as readily as
/// one using the default namespace, so an equivalent package must convert to
/// the same content. The reader used to match literal `row` and `headerFooter`
/// spellings and silently produced a blank page for the prefixed form (#1803).
#[test]
fn worksheet_namespace_prefixes_preserve_body_and_header_footer() {
    const CONTROL: &[u8] =
        include_bytes!("../../../../tests/visual_audits/issue-1803/control.xlsx");
    const PREFIXED: &[u8] =
        include_bytes!("../../../../tests/visual_audits/issue-1803/prefixed.xlsx");
    // Any prefix spelling must work, so the committed `s:` pair is joined by
    // prefixes generated from the control package. A prefix that is itself a
    // worksheet element name would expose a substring-matching reader.
    let generated: Vec<Vec<u8>> = ["x", "ns0", "spreadsheetml", "row"]
        .iter()
        .map(|prefix| worksheet_with_namespace_prefix(CONTROL, prefix))
        .collect();
    let mut packages: Vec<(String, &[u8])> = vec![
        ("default namespace".to_string(), CONTROL),
        ("s: prefix".to_string(), PREFIXED),
    ];
    packages.extend(
        ["x", "ns0", "spreadsheetml", "row"]
            .iter()
            .zip(generated.iter())
            .map(|(prefix, bytes)| (format!("{prefix}: prefix"), bytes.as_slice())),
    );

    for (label, bytes) in packages {
        let (document, _) = XlsxParser.parse(bytes, &ConvertOptions::default()).unwrap();
        let (chunks, _) = XlsxParser
            .parse_streaming(bytes, &ConvertOptions::default(), 100)
            .unwrap();
        assert_eq!(chunks.len(), 1, "{label}");
        for parsed in std::iter::once(&document).chain(chunks.iter()) {
            let sheet = get_sheet_page(parsed, 0);
            let body: Vec<String> = sheet
                .table
                .rows
                .iter()
                .flat_map(|row| row.cells.iter())
                .map(cell_text)
                .filter(|text| !text.is_empty())
                .collect();
            assert_eq!(
                body,
                ["Quarterly summary", "Research", "120", "Development", "240"],
                "{label}"
            );
            assert_eq!(
                hf_section_texts(sheet.header.as_ref().expect("header preserved")),
                ["Quarterly report"],
                "{label}"
            );
            let footer = sheet.footer.as_ref().expect("footer preserved");
            let footer_text: String = hf_section_texts(footer).join("");
            assert!(footer_text.contains("Internal"), "{label}: {footer_text}");
            assert!(
                footer_text.contains("Generated by Example Reporting System"),
                "{label}: {footer_text}"
            );
            assert!(
                footer
                    .paragraphs
                    .iter()
                    .flat_map(|paragraph| &paragraph.elements)
                    .any(|element| matches!(element, HFInline::PageNumber(_))),
                "{label}"
            );
            assert!(
                footer
                    .paragraphs
                    .iter()
                    .flat_map(|paragraph| &paragraph.elements)
                    .any(|element| matches!(element, HFInline::TotalPages(_))),
                "{label}"
            );
        }
    }
}

/// Excel reads a workbook or shared-string part serialized with a namespace
/// prefix as readily as one using the default namespace, as it does a
/// worksheet (#1803). The dependency reader matched literal `sheet` and `sst`
/// spellings, so a prefixed workbook part lost every sheet (a blank page) and a
/// prefixed shared-string part lost every string, while reporting success
/// (#2518).
#[test]
fn workbook_and_shared_string_namespace_prefixes_preserve_content() {
    const CONTROL: &[u8] =
        include_bytes!("../../../../tests/visual_audits/issue-2518/control.xlsx");
    const PREFIXED_WORKBOOK: &[u8] =
        include_bytes!("../../../../tests/visual_audits/issue-2518/prefixed-workbook.xlsx");
    const PREFIXED_SHARED_STRINGS: &[u8] =
        include_bytes!("../../../../tests/visual_audits/issue-2518/prefixed-shared-strings.xlsx");
    const WORKBOOK: &str = "xl/workbook.xml";
    const SHARED_STRINGS: &str = "xl/sharedStrings.xml";
    let both: Vec<u8> = part_with_namespace_prefix(
        &part_with_namespace_prefix(CONTROL, WORKBOOK, "ns0"),
        SHARED_STRINGS,
        "ns0",
    );
    // A prefix spelled like an element of the part would expose a
    // substring-matching reader.
    let generated: Vec<(String, Vec<u8>)> = ["sheet", "sst", "spreadsheetml"]
        .iter()
        .flat_map(|prefix| {
            [WORKBOOK, SHARED_STRINGS].map(|part| {
                (
                    format!("{part} with {prefix}: prefix"),
                    part_with_namespace_prefix(CONTROL, part, prefix),
                )
            })
        })
        .collect();
    let mut packages: Vec<(String, &[u8])> = vec![
        ("default namespace".to_string(), CONTROL),
        ("x: workbook".to_string(), PREFIXED_WORKBOOK),
        ("x: shared strings".to_string(), PREFIXED_SHARED_STRINGS),
        (
            "ns0: workbook and shared strings".to_string(),
            both.as_slice(),
        ),
    ];
    packages.extend(
        generated
            .iter()
            .map(|(label, bytes)| (label.clone(), bytes.as_slice())),
    );

    for (label, bytes) in packages {
        let (document, _) = XlsxParser.parse(bytes, &ConvertOptions::default()).unwrap();
        let (chunks, _) = XlsxParser
            .parse_streaming(bytes, &ConvertOptions::default(), 100)
            .unwrap();
        assert_eq!(chunks.len(), 1, "{label}");
        for parsed in std::iter::once(&document).chain(chunks.iter()) {
            let sheet = get_sheet_page(parsed, 0);
            let body: Vec<String> = sheet
                .table
                .rows
                .iter()
                .flat_map(|row| row.cells.iter())
                .map(cell_text)
                .filter(|text| !text.is_empty())
                .collect();
            assert_eq!(
                body,
                ["Row 1 text", "10", "Row 2 text", "20", "Row 3 text", "30"],
                "{label}"
            );
        }
    }

    // The #1803 control carries a print area (`A1:D8`) in the workbook part,
    // which a prefixed workbook part must keep along with its sheet. A cell
    // outside it shows whether the print area still applies.
    const PRINT_AREA_CONTROL: &[u8] =
        include_bytes!("../../../../tests/visual_audits/issue-1803/control.xlsx");
    let with_outside_cell = rewrite_part(PRINT_AREA_CONTROL, "xl/worksheets/sheet1.xml", |xml| {
        xml.replace(
            "</sheetData>",
            r#"<row r="12"><c r="F12" t="inlineStr"><is><t>Outside</t></is></c></row></sheetData>"#,
        )
    });
    let without_print_area = rewrite_part(&with_outside_cell, WORKBOOK, |xml| {
        let start = xml.find("<definedNames>").expect("defined names");
        let end = xml.find("</definedNames>").expect("defined names end") + "</definedNames>".len();
        format!("{}{}", &xml[..start], &xml[end..])
    });
    let print_area = |bytes: &[u8]| -> Vec<String> {
        let (document, _) = XlsxParser.parse(bytes, &ConvertOptions::default()).unwrap();
        (0..document.pages.len())
            .flat_map(|page| get_sheet_page(&document, page).table.rows.iter())
            .flat_map(|row| row.cells.iter())
            .map(cell_text)
            .filter(|text| !text.is_empty())
            .collect()
    };
    let printed = print_area(&with_outside_cell);
    assert!(!printed.iter().any(|text| text == "Outside"), "{printed:?}");
    assert!(
        print_area(&without_print_area)
            .iter()
            .any(|text| text == "Outside"),
        "without its print area the sheet prints the outside cell"
    );
    assert_eq!(
        print_area(&part_with_namespace_prefix(
            &with_outside_cell,
            WORKBOOK,
            "x"
        )),
        printed,
    );
}

/// `package` with `part_name`'s XML passed through `edit`.
fn rewrite_part(package: &[u8], part_name: &str, edit: impl Fn(String) -> String) -> Vec<u8> {
    use std::io::{Read, Write};

    let mut archive = zip::ZipArchive::new(Cursor::new(package)).unwrap();
    let mut rewritten = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut found = false;
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).unwrap();
        let name: String = part.name().expect("entry name should decode").into_owned();
        let mut contents: Vec<u8> = Vec::new();
        part.read_to_end(&mut contents).unwrap();
        rewritten
            .start_file(&name, zip::write::SimpleFileOptions::default())
            .unwrap();
        if name == part_name {
            found = true;
            contents = edit(String::from_utf8(contents).unwrap()).into_bytes();
        }
        rewritten.write_all(&contents).unwrap();
    }
    assert!(found, "{part_name} is not in the package");
    rewritten.finish().unwrap().into_inner()
}

/// A scaled sheet longer than one page keeps every row (issue #2472).
#[cfg(not(target_arch = "wasm32"))]
mod scaled_sheet_pagination {
    use super::*;

    /// The issue's row count.
    const ROWS: u32 = 400;
    /// US Letter portrait with the 1in top and bottom margins written below.
    const PAGE_HEIGHT_PT: f64 = 792.0;
    const BOTTOM_MARGIN_PT: f64 = 72.0;

    /// The issue's workbook shape: `rows` rows of three 20-character columns,
    /// `row N colA`..`row N colC`, under the given print scaling. It carries
    /// the styles part every Excel or openpyxl workbook writes, so the cells
    /// take the declared 11pt Normal font.
    fn build_scaled_sheet(rows: u32, fit: Option<(u32, u32)>, scale: Option<u32>) -> Vec<u8> {
        let row_count: u32 = rows;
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
<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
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
<sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#,
        );
        write(
            "xl/_rels/workbook.xml.rels",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#,
        );
        write(
            "xl/styles.xml",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<fonts count="1"><font><sz val="11"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font></fonts>
<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>
<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>
<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>
<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>
<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>
</styleSheet>"#,
        );
        let rows: String = (1..=row_count)
            .map(|row| {
                let cells: String = ["A", "B", "C"]
                    .iter()
                    .map(|column| {
                        format!(
                            r#"<c r="{column}{row}" t="inlineStr"><is><t>row {row} col{column}</t></is></c>"#
                        )
                    })
                    .collect();
                format!(r#"<row r="{row}">{cells}</row>"#)
            })
            .collect();
        let sheet_pr: &str = if fit.is_some() {
            r#"<sheetPr><pageSetUpPr fitToPage="1"/></sheetPr>"#
        } else {
            ""
        };
        let mut page_setup_attributes: Vec<String> = Vec::new();
        if let Some(scale) = scale {
            page_setup_attributes.push(format!(r#"scale="{scale}""#));
        }
        if let Some((wide, tall)) = fit {
            page_setup_attributes.push(format!(r#"fitToWidth="{wide}" fitToHeight="{tall}""#));
        }
        write(
            "xl/worksheets/sheet1.xml",
            &format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
{sheet_pr}<cols><col min="1" max="3" width="20" customWidth="1"/></cols>
<sheetData>{rows}</sheetData>
<pageMargins left="0.75" right="0.75" top="1" bottom="1" header="0.5" footer="0.5"/>
<pageSetup paperSize="1" {}/>
</worksheet>"#,
                page_setup_attributes.join(" ")
            ),
        );
        zip.finish().unwrap().into_inner()
    }

    /// The rows each compiled page prints inside its bottom margin, page by
    /// page. A row label placed below the printable area is not printed: the
    /// PDF clips it at the paper edge, or it sits in the footer band.
    fn printed_rows_per_page(data: &[u8]) -> Vec<Vec<u32>> {
        let (document, _warnings) = XlsxParser.parse(data, &ConvertOptions::default()).unwrap();
        let output = crate::render::typst_gen::generate_typst(&document).unwrap();
        let mut pages: Vec<Vec<u32>> = Vec::new();
        while let Ok(runs) = crate::render::pdf::compiled_text_runs(&output.source, pages.len()) {
            let mut rows: Vec<u32> = runs
                .iter()
                .filter(|run| run.baseline_pt <= PAGE_HEIGHT_PT - BOTTOM_MARGIN_PT + 1.0)
                .filter_map(|run| {
                    let label = run
                        .text
                        .trim()
                        .strip_prefix("row ")?
                        .strip_suffix(" colA")?;
                    label.parse::<u32>().ok()
                })
                .collect();
            rows.sort_unstable();
            pages.push(rows);
        }
        pages
    }

    fn assert_prints_every_row_once(case: &str, rows: u32, pages: &[Vec<u32>]) {
        let printed: Vec<u32> = pages.iter().flatten().copied().collect();
        let expected: Vec<u32> = (1..=rows).collect();
        assert_eq!(
            printed,
            expected,
            "{case}: every row must print once, in order, inside the printable area; \
             got {} pages holding {} rows",
            pages.len(),
            printed.len()
        );
    }

    /// `scale="50"` shrinks the sheet; it does not bound the page count. Half
    /// the row pitch fits about twice the rows per page, so 400 rows still
    /// span several pages. Rendering it on one page ran rows 77-85 into the
    /// bottom margin and off the paper edge, and lost rows 86-400.
    #[test]
    fn an_explicit_percentage_below_100_paginates_down_the_sheet() {
        let pages = printed_rows_per_page(&build_scaled_sheet(ROWS, None, Some(50)));
        assert!(pages.len() > 1, "400 rows at 50% need more than one page");
        assert_prints_every_row_once("scale=50", ROWS, &pages);
    }

    /// `fitToHeight="2"` asks for the sheet on exactly two pages, not one.
    #[test]
    fn a_two_page_tall_fit_prints_on_two_pages() {
        let pages = printed_rows_per_page(&build_scaled_sheet(ROWS, Some((1, 2)), None));
        assert_eq!(pages.len(), 2, "fitToHeight=2 prints two pages");
        assert_prints_every_row_once("fit 1x2", ROWS, &pages);
    }

    /// The control: a sheet that fits one page tall above Excel's 10% floor
    /// keeps the single page. 300 rows of a 15-20pt Normal row need 11-14%.
    #[test]
    fn a_one_page_fit_above_the_floor_stays_on_one_page() {
        let rows: u32 = 300;
        let pages = printed_rows_per_page(&build_scaled_sheet(rows, Some((1, 1)), None));
        assert_eq!(pages.len(), 1, "fitToHeight=1 prints one page");
        assert_prints_every_row_once("fit 1x1, 300 rows", rows, &pages);
    }

    /// Below Excel's 10% floor a one-page fit runs onto further pages instead
    /// of shrinking further: 1000 rows would need under 5%, so the sheet
    /// prints at 10% and continues (issue #2474). Excel's export of the
    /// issue's 400-row `fit1x1` prints 381 and 19 rows on two pages.
    #[test]
    fn a_fit_below_the_ten_percent_floor_continues_onto_more_pages() {
        let rows: u32 = 1000;
        let pages = printed_rows_per_page(&build_scaled_sheet(rows, Some((1, 1)), None));
        assert!(
            pages.len() > 1,
            "1000 rows at 10% cannot fit one page; got {} page(s)",
            pages.len()
        );
        assert_prints_every_row_once("fit 1x1, 1000 rows", rows, &pages);
    }
}

// ----- Page-column cap (issue #2520) -----

/// One row across `columns` columns, each wide enough to print on its own
/// page: a sheet `columns` pages wide.
fn build_xlsx_one_column_per_page(columns: u32) -> Vec<u8> {
    let mut book = umya_spreadsheet::new_file();
    {
        let sheet = book.get_sheet_mut(&0).unwrap();
        sheet.set_name("Wide");
        for column in 1..=columns {
            sheet
                .get_cell_mut((column, 1))
                .set_value(format!("Column{column}"));
            let letter = umya_spreadsheet::helper::coordinate::string_from_column_index(&column);
            sheet.get_column_dimension_mut(&letter).set_width(60.0);
        }
    }
    let mut cursor = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
    cursor.into_inner()
}

fn last_page_texts(doc: &Document) -> Vec<String> {
    let page = get_sheet_page(doc, doc.pages.len() - 1);
    page.table.rows[0].cells.iter().map(cell_text).collect()
}

#[test]
fn test_a_sheet_wider_than_the_default_cap_clips_and_warns() {
    let data = build_xlsx_one_column_per_page(14);
    let (doc, warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();

    assert_eq!(doc.pages.len(), crate::config::DEFAULT_MAX_PAGE_COLUMNS);
    // Columns 12-14 share the last page-column, clipped at its edge.
    assert_eq!(
        last_page_texts(&doc),
        vec!["Column12", "Column13", "Column14"]
    );
    let clipped: Vec<&ConvertWarning> = warnings
        .iter()
        .filter(|warning| {
            matches!(warning, ConvertWarning::PartialElement { element, .. } if element.contains("Wide"))
        })
        .collect();
    assert_eq!(clipped.len(), 1, "{warnings:?}");
}

#[test]
fn test_max_page_columns_zero_prints_every_column() {
    let data = build_xlsx_one_column_per_page(14);
    let options = ConvertOptions {
        max_page_columns: Some(0),
        ..ConvertOptions::default()
    };
    let (doc, warnings) = XlsxParser.parse(&data, &options).unwrap();

    assert_eq!(doc.pages.len(), 14);
    assert_eq!(last_page_texts(&doc), vec!["Column14"]);
    assert!(
        !warnings
            .iter()
            .any(|warning| matches!(warning, ConvertWarning::PartialElement { .. })),
        "{warnings:?}"
    );
}

#[test]
fn test_max_page_columns_sets_the_cap() {
    let data = build_xlsx_one_column_per_page(14);
    let options = ConvertOptions {
        max_page_columns: Some(13),
        ..ConvertOptions::default()
    };
    let (doc, _warnings) = XlsxParser.parse(&data, &options).unwrap();
    assert_eq!(doc.pages.len(), 13);
    assert_eq!(last_page_texts(&doc), vec!["Column13", "Column14"]);
}

// ----- Empty column runs (issue #2524) -----

/// `A1` and `AZ1` hold text; `edit` adds to the sheet before it is written.
fn build_far_cell_xlsx(edit: impl FnOnce(&mut umya_spreadsheet::Worksheet)) -> Vec<u8> {
    let mut book = umya_spreadsheet::new_file();
    {
        let sheet = book.get_sheet_mut(&0).unwrap();
        sheet.get_cell_mut("A1").set_value("Left");
        sheet.get_cell_mut("AZ1").set_value("Far");
        edit(sheet);
    }
    let mut cursor = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
    cursor.into_inner()
}

fn skipping_empty_columns() -> ConvertOptions {
    ConvertOptions {
        skip_empty_columns: true,
        ..ConvertOptions::default()
    }
}

/// Printed widths of the sheet's columns, across its page-columns.
fn printed_widths(doc: &Document) -> Vec<f64> {
    (0..doc.pages.len())
        .flat_map(|index| get_sheet_page(doc, index).table.column_widths.clone())
        .collect()
}

#[test]
fn test_an_empty_run_of_columns_wider_than_a_page_collapses() {
    let data = build_far_cell_xlsx(|_| {});
    let (default_doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    assert!(default_doc.pages.len() > 1, "A1 and AZ1 span page-columns");

    let (doc, _) = XlsxParser.parse(&data, &skipping_empty_columns()).unwrap();
    assert_eq!(doc.pages.len(), 1);
    let page = get_sheet_page(&doc, 0);
    let widths = &page.table.column_widths;
    assert_eq!(widths.len(), 52, "A:AZ still print, B:AY at zero width");
    assert!(widths[0] > 0.0 && widths[51] > 0.0);
    assert!(
        widths[1..51].iter().all(|width| *width == 0.0),
        "{widths:?}"
    );
    let texts: Vec<String> = page.table.rows[0].cells.iter().map(cell_text).collect();
    assert_eq!(texts.first().map(String::as_str), Some("Left"));
    assert_eq!(texts.last().map(String::as_str), Some("Far"));
}

#[test]
fn test_skip_empty_columns_is_off_by_default() {
    let data = build_far_cell_xlsx(|_| {});
    let (doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    assert!(printed_widths(&doc).iter().all(|width| *width > 0.0));
}

#[test]
fn test_a_gap_narrower_than_a_page_is_kept() {
    let mut book = umya_spreadsheet::new_file();
    {
        let sheet = book.get_sheet_mut(&0).unwrap();
        sheet.get_cell_mut("A1").set_value("Left");
        sheet.get_cell_mut("E1").set_value("Near");
    }
    let mut cursor = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
    let (doc, _) = XlsxParser
        .parse(&cursor.into_inner(), &skipping_empty_columns())
        .unwrap();
    assert!(printed_widths(&doc).iter().all(|width| *width > 0.0));
}

#[test]
fn test_a_filled_cell_keeps_its_column_and_splits_the_run() {
    let data = build_far_cell_xlsx(|sheet| {
        sheet.get_style_mut("P5").set_background_color("FFFFFF00");
    });
    let (doc, _) = XlsxParser.parse(&data, &skipping_empty_columns()).unwrap();
    let widths = printed_widths(&doc);
    // A, P and AZ print; B:O and Q:AY are each wider than a page.
    let printed: Vec<usize> = (0..widths.len()).filter(|i| widths[*i] > 0.0).collect();
    assert_eq!(printed, vec![0, 15, 51], "{widths:?}");
}

#[test]
fn test_text_spilling_into_a_run_keeps_the_columns_it_reaches() {
    let data = build_far_cell_xlsx(|sheet| {
        sheet
            .get_cell_mut("A1")
            .set_value("Left, with a line long enough to spill over several empty columns");
    });
    let (doc, _) = XlsxParser.parse(&data, &skipping_empty_columns()).unwrap();
    let widths = printed_widths(&doc);
    assert!(widths[1] > 0.0 && widths[2] > 0.0, "{widths:?}");
    assert!(widths[40] == 0.0, "{widths:?}");
}

#[test]
fn test_a_merge_across_the_gap_keeps_its_columns() {
    let data = build_far_cell_xlsx(|sheet| {
        sheet.add_merge_cells("B3:AY3");
    });
    let (doc, _) = XlsxParser.parse(&data, &skipping_empty_columns()).unwrap();
    assert!(printed_widths(&doc).iter().all(|width| *width > 0.0));
}

#[test]
fn test_a_sheet_printing_headings_keeps_every_column() {
    let data = rewrite_part(
        &build_far_cell_xlsx(|_| {}),
        "xl/worksheets/sheet1.xml",
        |xml| {
            xml.replace(
                "<pageMargins",
                r#"<printOptions headings="1"/><pageMargins"#,
            )
        },
    );
    let (doc, _) = XlsxParser.parse(&data, &skipping_empty_columns()).unwrap();
    assert!(doc.pages.len() > 1);
}

#[test]
fn test_a_picture_right_of_a_collapsed_run_moves_with_its_columns() {
    // The spliced picture spans C:E (zero-based columns 2 to 5); move it to
    // BI:BK, past the far cell, so the B:AY run lies to its left.
    let base = super::splice_picture_drawing(&build_far_cell_xlsx(|_| {}), &super::one_pixel_png());
    let data = rewrite_part(&base, "xl/drawings/drawing1.xml", |xml| {
        xml.replace("<xdr:col>2</xdr:col>", "<xdr:col>60</xdr:col>")
            .replace("<xdr:col>5</xdr:col>", "<xdr:col>63</xdr:col>")
    });
    // The picture's sheet x: its offset on the page-column that prints its
    // left edge, plus the width of the page-columns before that one.
    let picture_x = |options: &ConvertOptions| -> f64 {
        let (doc, _) = XlsxParser.parse(&data, options).unwrap();
        let mut window_left_pt: f64 = 0.0;
        for index in 0..doc.pages.len() {
            let page = get_sheet_page(&doc, index);
            if let Some(image) = page.images.iter().find(|image| image.x_offset_pt >= 0.0) {
                return window_left_pt + image.x_offset_pt;
            }
            window_left_pt += page.table.column_widths.iter().sum::<f64>();
        }
        panic!("the picture is placed");
    };
    let collapsed_width: f64 = {
        let (doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
        printed_widths(&doc)[1..51].iter().sum()
    };
    let moved: f64 = picture_x(&ConvertOptions::default()) - picture_x(&skipping_empty_columns());
    assert!(
        (moved - collapsed_width).abs() < 0.01,
        "moved {moved}pt for {collapsed_width}pt collapsed"
    );
}

#[test]
fn test_a_picture_over_the_gap_keeps_the_columns_under_it() {
    // The spliced picture spans C:E, inside the B:AY gap.
    let data = super::splice_picture_drawing(&build_far_cell_xlsx(|_| {}), &super::one_pixel_png());
    let (doc, _) = XlsxParser.parse(&data, &skipping_empty_columns()).unwrap();
    let widths = printed_widths(&doc);
    assert!(
        widths[2] > 0.0 && widths[3] > 0.0 && widths[4] > 0.0 && widths[5] > 0.0,
        "{widths:?}"
    );
}

/// Rich text is priced run by run: a large run spills much further than the
/// cell's own font size suggests, and the columns it reaches stay.
#[test]
fn test_rich_text_spill_keeps_the_columns_its_large_run_reaches() {
    let data = build_far_cell_xlsx(|sheet| {
        let mut rich = umya_spreadsheet::RichText::default();
        let mut small = umya_spreadsheet::TextElement::default();
        small.set_text("a ");
        rich.add_rich_text_elements(small);
        let mut large = umya_spreadsheet::TextElement::default();
        large.set_text("LARGE RICH RUN");
        large.get_run_properties_mut().set_size(48.0);
        rich.add_rich_text_elements(large);
        sheet
            .get_cell_mut("A1")
            .get_cell_value_mut()
            .set_rich_text(rich);
    });
    let (doc, _) = XlsxParser.parse(&data, &skipping_empty_columns()).unwrap();
    let widths = printed_widths(&doc);
    // The 48pt run is several hundred points wide: well past B:D, which the
    // cell's 11pt size alone would cover.
    assert!(widths[1..8].iter().all(|width| *width > 0.0), "{widths:?}");
}

/// A line of rich text runs across run boundaries: the second line here ends
/// the first run and goes on through the second, so it keeps as many
/// columns as the same text in a single run.
#[test]
fn test_rich_text_line_across_runs_keeps_the_columns_it_reaches() {
    const HEAD: &str = "a\nthe second line starts in the first run";
    const TAIL: &str = " and carries on through the second run of the cell";
    let kept = |edit: &dyn Fn(&mut umya_spreadsheet::Worksheet)| -> usize {
        let data = build_far_cell_xlsx(edit);
        let (doc, _) = XlsxParser.parse(&data, &skipping_empty_columns()).unwrap();
        printed_widths(&doc).iter().filter(|w| **w > 0.0).count()
    };
    let plain = kept(&|sheet| {
        sheet.get_cell_mut("A1").set_value(format!("{HEAD}{TAIL}"));
    });
    let rich = kept(&|sheet| {
        let mut text = umya_spreadsheet::RichText::default();
        for piece in [HEAD, TAIL] {
            let mut run = umya_spreadsheet::TextElement::default();
            run.set_text(piece);
            text.add_rich_text_elements(run);
        }
        sheet
            .get_cell_mut("A1")
            .get_cell_value_mut()
            .set_rich_text(text);
    });
    assert!(plain > 8, "the joined line spills well past A: {plain}");
    assert_eq!(rich, plain);
}

/// A sheet printing at 50% fits twice the columns on a page, so a gap needs
/// twice the width before it is a blank page's worth.
#[test]
fn test_a_print_percentage_scales_the_collapse_threshold() {
    let build = |scale: Option<u32>| {
        let mut book = umya_spreadsheet::new_file();
        {
            let sheet = book.get_sheet_mut(&0).unwrap();
            sheet.get_cell_mut("A1").set_value("Left");
            // B:M, twelve default columns: wider than a Letter page's
            // printable width at 100%, narrower than two.
            sheet.get_cell_mut("N1").set_value("Far");
            if let Some(scale) = scale {
                sheet.get_page_setup_mut().set_scale(scale);
            }
        }
        let mut cursor = Cursor::new(Vec::new());
        umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
        cursor.into_inner()
    };
    let collapsed = |data: &[u8]| {
        let (doc, _) = XlsxParser.parse(data, &skipping_empty_columns()).unwrap();
        printed_widths(&doc).iter().filter(|w| **w == 0.0).count()
    };
    assert_eq!(collapsed(&build(None)), 12);
    assert_eq!(collapsed(&build(Some(50))), 0);
}

// ----- Hidden rows and columns (issue #2527) -----

/// `A1:C3` hold text; `edit` hides tracks before the sheet is written.
fn build_hidden_tracks_xlsx(edit: impl FnOnce(&mut umya_spreadsheet::Worksheet)) -> Vec<u8> {
    let mut book = umya_spreadsheet::new_file();
    {
        let sheet = book.get_sheet_mut(&0).unwrap();
        for row in 1..=3u32 {
            for (col, letter) in ["A", "B", "C"].iter().enumerate() {
                sheet
                    .get_cell_mut(format!("{letter}{row}").as_str())
                    .set_value(format!("R{row}C{}", col + 1));
            }
        }
        edit(sheet);
    }
    let mut cursor = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
    cursor.into_inner()
}

fn row_texts(page: &SheetPage, row: usize) -> Vec<String> {
    page.table.rows[row].cells.iter().map(cell_text).collect()
}

/// One printed row: its cell texts and its height.
type PrintedRow = (Vec<String>, Option<f64>);

/// Every printed row of every page, plus each page's column widths.
fn printed_grid(docs: &[Document]) -> (Vec<PrintedRow>, Vec<Vec<f64>>) {
    let pages: Vec<&SheetPage> = docs
        .iter()
        .flat_map(|doc| (0..doc.pages.len()).map(move |index| get_sheet_page(doc, index)))
        .collect();
    let rows = pages
        .iter()
        .flat_map(|page| {
            (0..page.table.rows.len())
                .map(move |row| (row_texts(page, row), page.table.rows[row].height))
        })
        .collect();
    let widths = pages
        .iter()
        .map(|page| page.table.column_widths.clone())
        .collect();
    (rows, widths)
}

#[test]
fn test_streaming_leaves_out_hidden_rows_and_columns_like_batch() {
    // Ten rows; rows 3 and 4 are hidden across the boundary of three-row
    // chunks, and column B is hidden.
    let mut book = umya_spreadsheet::new_file();
    {
        let sheet = book.get_sheet_mut(&0).unwrap();
        for row in 1..=10u32 {
            for (col, letter) in ["A", "B", "C"].iter().enumerate() {
                sheet
                    .get_cell_mut(format!("{letter}{row}").as_str())
                    .set_value(format!("R{row}C{}", col + 1));
            }
        }
        sheet.get_row_dimension_mut(&3).set_hidden(true);
        sheet.get_row_dimension_mut(&4).set_hidden(true);
        sheet.get_column_dimension_mut("B").set_hidden(true);
    }
    let mut cursor = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
    let data = cursor.into_inner();

    for (include_hidden_rows, include_hidden_columns) in
        [(false, false), (true, false), (false, true), (true, true)]
    {
        let options = ConvertOptions {
            include_hidden_rows,
            include_hidden_columns,
            ..ConvertOptions::default()
        };
        let (batch, _) = XlsxParser.parse(&data, &options).unwrap();
        let (chunks, _) = XlsxParser.parse_streaming(&data, &options, 3).unwrap();
        assert!(chunks.len() > 1, "three-row chunks split the sheet");
        let case = format!("rows {include_hidden_rows}, columns {include_hidden_columns}");
        let (batch_rows, batch_widths) = printed_grid(std::slice::from_ref(&batch));
        let (streamed_rows, streamed_widths) = printed_grid(&chunks);
        assert_eq!(streamed_rows, batch_rows, "{case}");
        for widths in &streamed_widths {
            assert_eq!(widths, &batch_widths[0], "{case}");
        }

        for row in [2usize, 3] {
            let (texts, height) = &streamed_rows[row];
            if include_hidden_rows {
                assert_ne!(*height, Some(0.0), "{case}: row {}", row + 1);
            } else {
                assert_eq!(*height, Some(0.0), "{case}: row {}", row + 1);
                assert!(texts.iter().all(String::is_empty), "{case}: {texts:?}");
            }
        }
        let column_b_shows: bool = streamed_widths[0][1] > 0.0;
        assert_eq!(column_b_shows, include_hidden_columns, "{case}");
        assert_eq!(
            streamed_rows[0].0[1].is_empty(),
            !include_hidden_columns,
            "{case}: {:?}",
            streamed_rows[0].0
        );
    }
}

#[test]
fn test_a_hidden_row_prints_at_zero_height_with_nothing_in_it() {
    let data = build_hidden_tracks_xlsx(|sheet| {
        sheet.get_row_dimension_mut(&2).set_hidden(true);
    });
    let (doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let page = get_sheet_page(&doc, 0);

    assert_eq!(page.table.rows.len(), 3, "the hidden row keeps its track");
    assert_eq!(page.table.rows[1].height, Some(0.0));
    assert!(
        row_texts(page, 1).iter().all(String::is_empty),
        "{:?}",
        row_texts(page, 1)
    );
    assert_eq!(row_texts(page, 0), vec!["R1C1", "R1C2", "R1C3"]);
    assert_eq!(row_texts(page, 2), vec!["R3C1", "R3C2", "R3C3"]);
}

#[test]
fn test_include_hidden_rows_prints_a_hidden_row() {
    let data = build_hidden_tracks_xlsx(|sheet| {
        sheet.get_row_dimension_mut(&2).set_hidden(true);
    });
    let options = ConvertOptions {
        include_hidden_rows: true,
        ..ConvertOptions::default()
    };
    let (doc, _) = XlsxParser.parse(&data, &options).unwrap();
    let page = get_sheet_page(&doc, 0);

    assert_eq!(row_texts(page, 1), vec!["R2C1", "R2C2", "R2C3"]);
    assert_ne!(page.table.rows[1].height, Some(0.0));
}

#[test]
fn test_a_hidden_column_prints_at_zero_width_with_nothing_in_it() {
    let data = build_hidden_tracks_xlsx(|sheet| {
        sheet.get_column_dimension_mut("B").set_hidden(true);
    });
    let (doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let page = get_sheet_page(&doc, 0);

    let widths = &page.table.column_widths;
    assert_eq!(widths.len(), 3, "the hidden column keeps its track");
    assert_eq!(widths[1], 0.0);
    assert!(widths[0] > 0.0 && widths[2] > 0.0, "{widths:?}");
    for row in 0..3 {
        assert_eq!(row_texts(page, row)[1], "", "row {row}");
    }
    assert_eq!(row_texts(page, 0)[2], "R1C3");
}

#[test]
fn test_include_hidden_columns_prints_a_hidden_column() {
    let data = build_hidden_tracks_xlsx(|sheet| {
        sheet.get_column_dimension_mut("B").set_hidden(true);
    });
    let options = ConvertOptions {
        include_hidden_columns: true,
        ..ConvertOptions::default()
    };
    let (doc, _) = XlsxParser.parse(&data, &options).unwrap();
    let page = get_sheet_page(&doc, 0);

    assert!(page.table.column_widths[1] > 0.0);
    assert_eq!(row_texts(page, 0)[1], "R1C2");
}

/// The two options are separate: printing hidden rows still leaves hidden
/// columns out.
#[test]
fn test_include_hidden_rows_leaves_hidden_columns_out() {
    let data = build_hidden_tracks_xlsx(|sheet| {
        sheet.get_row_dimension_mut(&2).set_hidden(true);
        sheet.get_column_dimension_mut("B").set_hidden(true);
    });
    let options = ConvertOptions {
        include_hidden_rows: true,
        ..ConvertOptions::default()
    };
    let (doc, _) = XlsxParser.parse(&data, &options).unwrap();
    let page = get_sheet_page(&doc, 0);

    assert_eq!(row_texts(page, 1), vec!["R2C1", "", "R2C3"]);
    assert_eq!(page.table.column_widths[1], 0.0);
}

/// A merge that reaches a visible row still prints its text, in the part of
/// it that shows.
#[test]
fn test_a_merge_reaching_a_visible_row_keeps_its_text() {
    let data = build_hidden_tracks_xlsx(|sheet| {
        sheet.add_merge_cells("A1:A2");
        sheet.get_row_dimension_mut(&1).set_hidden(true);
    });
    let (doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let page = get_sheet_page(&doc, 0);

    assert_eq!(page.table.rows[0].height, Some(0.0));
    assert_eq!(row_texts(page, 0), vec!["R1C1", "", ""]);
    assert_eq!(page.table.rows[0].cells[0].row_span, 2);
}

/// Long text in a row left out spills nowhere, so it adds no columns or
/// pages to the printed range.
#[test]
fn test_long_text_in_a_hidden_row_does_not_widen_the_range() {
    let data = build_hidden_tracks_xlsx(|sheet| {
        sheet.get_cell_mut("C2").set_value("long ".repeat(200));
        sheet.get_row_dimension_mut(&2).set_hidden(true);
    });
    let (doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    assert_eq!(doc.pages.len(), 1);
    assert_eq!(get_sheet_page(&doc, 0).table.column_widths.len(), 3);
}

/// Nor does long text in a column left out.
#[test]
fn test_long_text_in_a_hidden_column_does_not_widen_the_range() {
    let data = build_hidden_tracks_xlsx(|sheet| {
        sheet.get_cell_mut("C2").set_value("long ".repeat(200));
        sheet.get_column_dimension_mut("C").set_hidden(true);
    });
    let (doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    assert_eq!(doc.pages.len(), 1);
    assert_eq!(get_sheet_page(&doc, 0).table.column_widths.len(), 3);
}

/// Manual breaks before and after a group of hidden rows print no page for
/// the group: a break per group, then a filter.
#[test]
fn test_a_page_break_segment_of_hidden_rows_prints_no_page() {
    let cells: Vec<(String, String)> = (1..=30)
        .map(|row| (format!("A{row}"), format!("Row{row}")))
        .collect();
    let cell_refs: Vec<(&str, &str)> = cells
        .iter()
        .map(|(coord, value)| (coord.as_str(), value.as_str()))
        .collect();
    let data = build_xlsx_with_row_breaks(&cell_refs, &[10, 20]);
    let data = rewrite_part(&data, "xl/worksheets/sheet1.xml", |xml| {
        (11..=20).fold(xml, |xml, row| {
            xml.replace(
                &format!("<row r=\"{row}\""),
                &format!("<row r=\"{row}\" hidden=\"1\""),
            )
        })
    });
    let (doc, _) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let firsts: Vec<String> = doc
        .pages
        .iter()
        .enumerate()
        .map(|(index, _)| cell_text(&get_sheet_page(&doc, index).table.rows[0].cells[0]))
        .collect();
    assert_eq!(firsts, vec!["Row1", "Row21"]);

    let options = ConvertOptions {
        include_hidden_rows: true,
        ..ConvertOptions::default()
    };
    let (all, _) = XlsxParser.parse(&data, &options).unwrap();
    assert_eq!(all.pages.len(), 3);
}

// ----- First-page and even-page headers and footers -----

/// A one-sheet workbook of `rows` rows (`row1`, `row2`, …) whose header and
/// footer `edit` sets.
fn build_xlsx_with_header_footer(
    rows: u32,
    edit: impl FnOnce(&mut umya_spreadsheet::HeaderFooter),
) -> Vec<u8> {
    let mut book = umya_spreadsheet::new_file();
    {
        let sheet = book.get_sheet_mut(&0).unwrap();
        for row in 1..=rows {
            sheet
                .get_cell_mut(format!("A{row}"))
                .set_value(format!("row{row}"));
        }
        edit(sheet.get_header_footer_mut());
    }
    let mut buf = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut buf).unwrap();
    buf.into_inner()
}

/// The marginal words each of the first `pages` compiled pages prints: every
/// run whose text ends in `HDR` or `FTR`, in page order.
#[cfg(not(target_arch = "wasm32"))]
fn marginal_words_by_page(data: &[u8], pages: usize) -> Vec<Vec<String>> {
    let (doc, _warnings) = XlsxParser.parse(data, &ConvertOptions::default()).unwrap();
    let output = crate::render::typst_gen::generate_typst(&doc).unwrap();
    (0..pages)
        .map(|page_index| {
            crate::render::pdf::compiled_text_runs(&output.source, page_index)
                .unwrap_or_else(|error| panic!("compile failed: {error}"))
                .into_iter()
                .flat_map(|run| {
                    run.text
                        .split_whitespace()
                        .filter(|word| word.ends_with("HDR") || word.ends_with("FTR"))
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .collect()
        })
        .collect()
}

/// With `differentFirst` and `differentOddEven`, Windows Excel prints the
/// first header and footer on page 1, the even ones on page 2 and the odd ones
/// on page 3. umya read only the odd pair, so every page printed it.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn first_and_even_headers_and_footers_print_on_their_pages() {
    let data = build_xlsx_with_header_footer(130, |header_footer| {
        header_footer.set_different_first(true);
        header_footer.set_different_odd_even(true);
        header_footer.get_odd_header_mut().set_value("&CODDHDR");
        header_footer.get_odd_footer_mut().set_value("&CODDFTR");
        header_footer.get_even_header_mut().set_value("&CEVENHDR");
        header_footer.get_even_footer_mut().set_value("&CEVENFTR");
        header_footer.get_first_header_mut().set_value("&CFIRSTHDR");
        header_footer.get_first_footer_mut().set_value("&CFIRSTFTR");
    });
    let words = marginal_words_by_page(&data, 3);
    assert_eq!(words[0], ["FIRSTHDR", "FIRSTFTR"]);
    assert_eq!(words[1], ["EVENHDR", "EVENFTR"]);
    assert_eq!(words[2], ["ODDHDR", "ODDFTR"]);
}

/// A flag whose variant is empty leaves those pages without a header or
/// footer: Windows Excel printed no footer on page 1 of a `differentFirst`
/// sheet with only a first header, and the odd header on the other pages.
/// Variants the flags don't select are ignored.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn an_empty_selected_variant_prints_nothing_and_unselected_ones_are_ignored() {
    let data = build_xlsx_with_header_footer(130, |header_footer| {
        header_footer.set_different_first(true);
        header_footer.get_odd_header_mut().set_value("&CODDHDR");
        header_footer.get_odd_footer_mut().set_value("&CODDFTR");
        header_footer.get_first_header_mut().set_value("&CFIRSTHDR");
        header_footer.get_even_header_mut().set_value("&CEVENHDR");
    });
    let words = marginal_words_by_page(&data, 3);
    assert_eq!(words[0], ["FIRSTHDR"]);
    assert_eq!(words[1], ["ODDHDR", "ODDFTR"]);
    assert_eq!(words[2], ["ODDHDR", "ODDFTR"]);
}

// ----- Header/footer fields &F, &Z, &D, &T and &G -----

/// Windows Excel printed `F=in Z=C:\…\office-export\ D=18/12/2026 T=13:13`
/// for `&LF=&F &CZ=&Z &RD=&D T=&T` on a workbook named `in.xlsx`: the file
/// name without its extension, the folder with a trailing separator, and the
/// print date and time. They used to print nothing.
#[test]
fn file_name_folder_date_and_time_fields_print_from_the_options() {
    let data = build_xlsx_with_header("&LF=&F &CZ=&Z &RD=&D T=&T");
    let folder = std::env::temp_dir().join("o2p-hf-fields");
    let options = ConvertOptions {
        source_path: Some(folder.join("Report.v2.xlsx")),
        allow_folder_printing: true,
        xlsx_print_date: Some("18/12/2026".to_string()),
        xlsx_print_time: Some("13:13".to_string()),
        ..ConvertOptions::default()
    };
    let (doc, warnings) = XlsxParser.parse(&data, &options).unwrap();
    let header = get_sheet_page(&doc, 0).header.as_ref().expect("header");
    let mut expected_folder = folder.to_string_lossy().into_owned();
    expected_folder.push(std::path::MAIN_SEPARATOR);
    assert_eq!(
        hf_section_texts(header),
        [
            "F=Report.v2 ".to_string(),
            format!("Z={expected_folder} "),
            "D=18/12/2026 T=13:13".to_string(),
        ]
    );
    assert!(
        !warnings
            .iter()
            .any(|warning| format!("{warning:?}").contains("header/footer field code")),
        "resolved fields must not warn: {warnings:?}"
    );
}

#[test]
fn the_folder_field_prints_nothing_unless_allowed() {
    let data = build_xlsx_with_header("&LF=&F &CZ=&Z");
    let options = ConvertOptions {
        source_path: Some(std::env::temp_dir().join("o2p-hf-folder").join("Book.xlsx")),
        ..ConvertOptions::default()
    };
    let (doc, _) = XlsxParser.parse(&data, &options).unwrap();
    let header = get_sheet_page(&doc, 0).header.as_ref().expect("header");
    assert_eq!(
        hf_section_texts(header),
        ["F=Book ".to_string(), "Z=".to_string()]
    );
}

/// Splice a header/footer VML part holding one picture, shape `shape_id`,
/// 36pt x 18pt, into a workbook's first sheet.
fn splice_header_footer_picture(data: &[u8], shape_id: &str) -> Vec<u8> {
    let vml: String = format!(
        r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"><v:shape id="{shape_id}" o:spid="_x0000_s1025" type="#_x0000_t75" style='position:absolute;margin-left:0;margin-top:0;width:36pt;height:18pt;z-index:1'><v:imagedata o:relid="rId1" o:title="pic"/></v:shape></xml>"##
    );
    const VML_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/hfimage1.png"/></Relationships>"#;
    const SHEET_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdHf1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing" Target="../drawings/vmlDrawingHF1.vml"/></Relationships>"#;
    let png: Vec<u8> = {
        let image = image::DynamicImage::new_rgba8(2, 1);
        let mut encoded = Cursor::new(Vec::new());
        image
            .write_to(&mut encoded, image::ImageFormat::Png)
            .expect("PNG encodes");
        encoded.into_inner()
    };
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).expect("readable zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).expect("readable entry");
        let name = entry.name().expect("entry name").into_owned();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).expect("readable entry body");
        if name == "xl/worksheets/sheet1.xml" {
            let xml = String::from_utf8(bytes).expect("sheet1.xml is utf-8");
            bytes = xml
                .replace(
                    "</worksheet>",
                    r#"<legacyDrawingHF r:id="rIdHf1"/></worksheet>"#,
                )
                .into_bytes();
        }
        assert_ne!(name, "xl/worksheets/_rels/sheet1.xml.rels");
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("writable entry");
        std::io::Write::write_all(&mut out, &bytes).expect("writable entry body");
    }
    for (path, body) in [
        ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_RELS.as_bytes()),
        ("xl/drawings/vmlDrawingHF1.vml", vml.as_bytes()),
        (
            "xl/drawings/_rels/vmlDrawingHF1.vml.rels",
            VML_RELS.as_bytes(),
        ),
        ("xl/media/hfimage1.png", png.as_slice()),
    ] {
        out.start_file(path, zip::write::SimpleFileOptions::default())
            .expect("writable part");
        std::io::Write::write_all(&mut out, body).expect("writable part body");
    }
    out.finish().expect("finished zip").into_inner()
}

/// `&G` prints the picture the sheet's header/footer VML holds for that
/// section (shape `CH` for the header's centre section), at the VML size.
#[test]
fn a_picture_field_prints_the_section_picture() {
    let data = splice_header_footer_picture(&build_xlsx_with_header("&LLeft&CLogo &G"), "CH");
    let (doc, warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let header = get_sheet_page(&doc, 0).header.as_ref().expect("header");
    let center = header
        .paragraphs
        .iter()
        .find(|paragraph| paragraph.style.alignment == Some(Alignment::Center))
        .expect("centre section");
    let pictures: Vec<&ImageData> = center
        .elements
        .iter()
        .filter_map(|element| match element {
            HFInline::Image(image) => Some(image),
            _ => None,
        })
        .collect();
    assert_eq!(pictures.len(), 1, "{:?}", center.elements);
    assert_eq!(pictures[0].width, Some(36.0));
    assert_eq!(pictures[0].height, Some(18.0));
    assert!(
        !warnings
            .iter()
            .any(|warning| format!("{warning:?}").contains("&G")),
        "{warnings:?}"
    );
}

/// A picture belongs to one section and one story: the footer's `&G` finds
/// nothing in a header picture, and warns.
#[test]
fn a_picture_field_ignores_another_sections_picture() {
    let data = splice_header_footer_picture(&build_xlsx_with_footer("&C&G"), "CH");
    let (doc, warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let page = get_sheet_page(&doc, 0);
    assert!(page.footer.is_none(), "{:?}", page.footer);
    assert!(
        warnings
            .iter()
            .any(|warning| format!("{warning:?}").contains("&G (picture)")),
        "{warnings:?}"
    );
}
