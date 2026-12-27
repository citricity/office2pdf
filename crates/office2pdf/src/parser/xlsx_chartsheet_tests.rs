use super::*;

/// A chartsheet part with whatever print settings the caller wants, in the
/// element order `CT_Chartsheet` fixes.
fn chartsheet_xml(print_settings: &str) -> String {
    format!(
        r#"<chartsheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheetPr/>
  <sheetViews><sheetView zoomScale="88" workbookViewId="0" zoomToFit="1"/></sheetViews>
  {print_settings}
  <drawing r:id="rId1"/>
</chartsheet>"#
    )
}

#[test]
fn a_chartsheet_stating_nothing_prints_letter_landscape() {
    // `paperSize` unstated means the schema's default of 1, US Letter (issue
    // #717); `orientation` unstated means landscape for a chartsheet.
    let setup = parse_chartsheet_print_setup(&chartsheet_xml(""));
    assert_eq!((setup.size.width, setup.size.height), (792.0, 612.0));
}

#[test]
fn an_explicit_default_orientation_still_prints_landscape() {
    // "default" is the schema's own value for the attribute, so it has to read
    // the same as an absent one.
    let setup =
        parse_chartsheet_print_setup(&chartsheet_xml(r#"<pageSetup orientation="default"/>"#));
    assert_eq!((setup.size.width, setup.size.height), (792.0, 612.0));
}

#[test]
fn a_chartsheet_asking_for_portrait_gets_it() {
    let setup = parse_chartsheet_print_setup(&chartsheet_xml(
        r#"<pageSetup paperSize="9" orientation="portrait"/>"#,
    ));
    assert_eq!((setup.size.width, setup.size.height), (595.0, 842.0));
}

#[test]
fn a_declared_paper_size_turns_on_its_side_with_the_chartsheet() {
    // A5 (code 11) is 420 x 595 upright.
    let setup = parse_chartsheet_print_setup(&chartsheet_xml(r#"<pageSetup paperSize="11"/>"#));
    assert_eq!((setup.size.width, setup.size.height), (595.0, 420.0));
}

#[test]
fn declared_margins_are_read_in_inches() {
    let setup = parse_chartsheet_print_setup(&chartsheet_xml(
        r#"<pageMargins left="1.5" right="0.5" top="1" bottom="0.25" header="0.3" footer="0.3"/>"#,
    ));
    assert_eq!(
        (
            setup.margins.left,
            setup.margins.right,
            setup.margins.top,
            setup.margins.bottom
        ),
        (108.0, 36.0, 72.0, 18.0)
    );
}

#[test]
fn absent_margins_fall_back_to_excels_defaults() {
    let setup = parse_chartsheet_print_setup(&chartsheet_xml(""));
    assert_eq!(
        (
            setup.margins.left,
            setup.margins.right,
            setup.margins.top,
            setup.margins.bottom
        ),
        (50.4, 50.4, 54.0, 54.0)
    );
}

#[test]
fn only_the_chartsheets_of_a_workbook_are_reported() {
    // `chart_sheet.xlsx` declares Sheet1, Sheet2, Chart1 and Sheet3, of which
    // only Chart1 resolves through a `chartsheet` relationship.
    let data = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/xlsx/chart_sheet.xlsx"),
    )
    .expect("fixture should exist");
    let setups = chartsheet_print_setups(&data);
    assert_eq!(setups.keys().collect::<Vec<&String>>(), vec!["Chart1"]);
}

// ----- Where the chart prints inside the page (issue #1147) -----

/// One measured export's print setup, built from its paper and margins rather
/// than from a part, so a case reads as the table row it is.
fn print_setup(page: (f64, f64), margins: (f64, f64, f64, f64)) -> ChartsheetPrintSetup {
    let (width, height) = page;
    let (left, right, top, bottom) = margins;
    ChartsheetPrintSetup {
        size: PageSize { width, height },
        margins: Margins {
            left,
            right,
            top,
            bottom,
        },
        header: None,
        footer: None,
        header_margin_pt: 21.6,
        footer_margin_pt: 21.6,
    }
}

/// The chart box in page coordinates, which is what `mutool draw -F trace`
/// reads off a native export.
fn printed_box(page: (f64, f64), margins: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    let setup: ChartsheetPrintSetup = print_setup(page, margins);
    let placement: ChartsheetChartBox = printed_chart_box(&setup);
    (
        setup.margins.left + placement.x_offset_pt,
        setup.margins.top + placement.y_offset_pt,
        placement.width,
        placement.height,
    )
}

/// Excel seats the chart 4pt inside the margin, on the whole point, rather
/// than starting it at the margin.
///
/// Measured on Excel for Mac 16.100 exports of the `Chart` sheet of
/// `tests/fixtures/xlsx/any_sheets.xlsx`, reading the chart area's `fill_path`
/// out of `mutool draw -F trace`: 58 exports over four papers, both
/// orientations and each margin swept in 0.01in steps put the box origin at
/// `floor(margin) + 4` without exception (issue #1147).
#[test]
fn the_chart_starts_four_points_inside_the_margin() {
    let (x, y, _, _) = printed_box((842.0, 595.0), (50.4, 50.4, 54.0, 54.0));
    assert_eq!((x, y), (54.0, 58.0));
}

/// The margin snaps down to a whole point before the 4pt is added, the way a
/// worksheet's does (issue #1191), so its fraction never reaches the chart.
///
/// Triangulation against the sweeps: left margins of 0.71in (51.12pt) and
/// 0.72in (51.84pt) both export at x 55 and 0.73in (52.56pt) at x 56, which
/// rounding cannot produce — 51.12 rounds to 51 and 51.84 to 52.
#[test]
fn a_fractional_margin_snaps_down_before_the_inset() {
    assert_eq!(
        printed_box((842.0, 595.0), (51.12, 50.4, 54.0, 54.0)).0,
        55.0
    );
    assert_eq!(
        printed_box((842.0, 595.0), (51.84, 50.4, 54.0, 54.0)).0,
        55.0
    );
    assert_eq!(
        printed_box((842.0, 595.0), (52.56, 50.4, 54.0, 54.0)).0,
        56.0
    );
    // The top margin behaves the same: 0.77in (55.44pt) exports at y 59.
    assert_eq!(
        printed_box((842.0, 595.0), (50.4, 50.4, 55.44, 54.0)).1,
        59.0
    );
}

/// The far edges stop short of the printable area's too, so the chart is
/// narrower and shorter than it rather than exactly as wide.
///
/// Excel's own box on this page measures 732.61 x 478.26 inside a 741.2 x 487
/// printable area.
#[test]
fn the_chart_stops_short_of_the_far_margin() {
    let (_, _, width, height) = printed_box((842.0, 595.0), (50.4, 50.4, 54.0, 54.0));
    assert_eq!((width, height), (733.0, 479.0));
}

/// The box follows the paper and every margin, not a constant.
///
/// Each row is one measured export; the expectation is this model's box and
/// the comment beside it is Excel's own, which the model meets to within the
/// internal-grid error term documented on `printed_chart_box`.
#[test]
fn the_box_tracks_the_paper_and_the_margins() {
    // Letter landscape: Excel draws 681.82 x 493.18 at (54, 58).
    assert_eq!(
        printed_box((792.0, 612.0), (50.4, 50.4, 54.0, 54.0)),
        (54.0, 58.0, 683.0, 496.0)
    );
    // A4 portrait: 487.10 x 725.81 at (54, 58).
    assert_eq!(
        printed_box((595.0, 842.0), (50.4, 50.4, 54.0, 54.0)),
        (54.0, 58.0, 486.0, 726.0)
    );
    // A3 landscape: 1083.87 x 725.81 at (54, 58).
    assert_eq!(
        printed_box((1191.0, 842.0), (50.4, 50.4, 54.0, 54.0)),
        (54.0, 58.0, 1082.0, 726.0)
    );
    // A 1.5in left margin: 673.91 x 478.26 at (112, 58).
    assert_eq!(
        printed_box((842.0, 595.0), (108.0, 50.4, 54.0, 54.0)),
        (112.0, 58.0, 675.0, 479.0)
    );
    // The same width of paper spent on the right instead: 673.91 x 478.26 at
    // (54, 58). A right margin moves the far edge, never the origin.
    assert_eq!(
        printed_box((842.0, 595.0), (50.4, 108.0, 54.0, 54.0)),
        (54.0, 58.0, 676.0, 479.0)
    );
    // A 1.5in top margin: 732.69 x 425.00 at (54, 112).
    assert_eq!(
        printed_box((842.0, 595.0), (50.4, 50.4, 108.0, 54.0)),
        (54.0, 112.0, 733.0, 425.0)
    );
    // 1in on every side: 690.00 x 442.00 at (76, 76).
    assert_eq!(
        printed_box((842.0, 595.0), (72.0, 72.0, 72.0, 72.0)),
        (76.0, 76.0, 690.0, 443.0)
    );
    // 2in on every side: 545.21 x 297.26 at (148, 148).
    assert_eq!(
        printed_box((842.0, 595.0), (144.0, 144.0, 144.0, 144.0)),
        (148.0, 148.0, 546.0, 299.0)
    );
}

/// The two exports the far inset misses by the most, kept as the model's
/// stated error rather than left out of the table.
///
/// Half an inch of margin leaves 10.19pt of width unused where Letter portrait
/// leaves 1.54pt in the recorded sweep. This page-only model keeps the
/// difference as its explicit error term rather than fitting one far-edge
/// constant to that sweep (issue #1221).
#[test]
fn the_far_inset_is_the_models_error_term() {
    // A4 landscape, 0.5in margins: Excel draws 755.81 x 511.63 at (40, 40),
    // 6.19pt narrower and 3.37pt shorter than this box.
    assert_eq!(
        printed_box((842.0, 595.0), (36.0, 36.0, 36.0, 36.0)),
        (40.0, 40.0, 762.0, 515.0)
    );
    // Letter portrait: Excel draws 506.06 x 675.76 at (54, 58) — 3.06pt wider
    // than this box, the one direction the model misses the other way.
    assert_eq!(
        printed_box((612.0, 792.0), (50.4, 50.4, 54.0, 54.0)),
        (54.0, 58.0, 503.0, 676.0)
    );
}

/// Margins that leave no paper give an empty box rather than a negative one,
/// which would reach the renderer as a chart drawn backwards.
#[test]
fn margins_wider_than_the_paper_leave_no_chart_box() {
    let (_, _, width, height) = printed_box((842.0, 595.0), (500.0, 500.0, 400.0, 400.0));
    assert_eq!((width, height), (0.0, 0.0));
}

// ----- The chartsheet's header and footer (issue #2636) -----

#[test]
fn the_odd_header_and_footer_and_their_margins_are_read() {
    let setup = parse_chartsheet_print_setup(&chartsheet_xml(
        r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.5" footer="0.25"/><headerFooter><oddHeader>&amp;CNorth &amp;A</oddHeader><oddFooter>&amp;RPage &amp;P</oddFooter></headerFooter>"#,
    ));
    assert_eq!(setup.header.as_deref(), Some("&CNorth &A"));
    assert_eq!(setup.footer.as_deref(), Some("&RPage &P"));
    assert_eq!(
        (setup.header_margin_pt, setup.footer_margin_pt),
        (36.0, 18.0)
    );
}

#[test]
fn a_different_first_page_prints_the_first_page_pair() {
    // A chartsheet prints a single page, and that page is its first.
    let setup = parse_chartsheet_print_setup(&chartsheet_xml(
        r#"<headerFooter differentFirst="1"><oddHeader>&amp;COdd</oddHeader><firstHeader>&amp;CFirst</firstHeader></headerFooter>"#,
    ));
    assert_eq!(setup.header.as_deref(), Some("&CFirst"));
    assert_eq!(setup.footer, None);
}

#[test]
fn absent_header_margins_fall_back_to_excels_defaults() {
    let setup = parse_chartsheet_print_setup(&chartsheet_xml(""));
    assert_eq!((setup.header, setup.footer), (None, None));
    assert_eq!(
        (setup.header_margin_pt, setup.footer_margin_pt),
        (21.6, 21.6)
    );
}

/// A workbook of one chartsheet, named `Chart1`, carrying `print_settings`.
fn chartsheet_workbook(print_settings: &str) -> Vec<u8> {
    use std::io::Write;
    const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PKG_REL_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    let parts: Vec<(&str, String)> = vec![
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/chartsheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml"/><Override PartName="/xl/drawings/drawing1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/><Override PartName="/xl/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/></Types>"#.to_string(),
        ),
        (
            "_rels/.rels",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#),
        ),
        (
            "xl/workbook.xml",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{MAIN_NS}" xmlns:r="{REL_NS}"><sheets><sheet name="Chart1" sheetId="1" r:id="rId1"/></sheets></workbook>"#),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/chartsheet" Target="chartsheets/sheet1.xml"/></Relationships>"#),
        ),
        (
            "xl/chartsheets/sheet1.xml",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><chartsheet xmlns="{MAIN_NS}" xmlns:r="{REL_NS}"><sheetPr/><sheetViews><sheetView workbookViewId="0"/></sheetViews>{print_settings}<drawing r:id="rId1"/></chartsheet>"#),
        ),
        (
            "xl/chartsheets/_rels/sheet1.xml.rels",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#),
        ),
        (
            "xl/drawings/drawing1.xml",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{REL_NS}"><xdr:absoluteAnchor><xdr:pos x="0" y="0"/><xdr:ext cx="8666667" cy="6299200"/><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Chart 1"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId1"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:absoluteAnchor></xdr:wsDr>"#),
        ),
        (
            "xl/drawings/_rels/drawing1.xml.rels",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS}/chart" Target="../charts/chart1.xml"/></Relationships>"#),
        ),
        (
            "xl/charts/chart1.xml",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea><c:layout/><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numLit><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numLit></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:axPos val="b"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:axPos val="l"/><c:crossAx val="1"/></c:valAx></c:plotArea></c:chart></c:chartSpace>"#.to_string(),
        ),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, body) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("writable entry");
        zip.write_all(body.as_bytes()).expect("writable entry body");
    }
    zip.finish().expect("finished zip").into_inner()
}

/// Windows Excel prints a chartsheet's chart at its drawing anchor's own
/// position and size, from the margins' corner; the default layout fills the
/// printable area as Excel for Mac does. So does a chart whose names print
/// whole, which a stated size could take past the page.
#[test]
fn a_windows_chartsheet_prints_its_chart_at_its_anchor() {
    use crate::parser::Parser;
    let data = chartsheet_workbook("");
    let placement = |layout: crate::config::Layout, print_full_chart_text: bool| {
        let options = crate::config::ConvertOptions {
            layout,
            print_full_chart_text,
            ..Default::default()
        };
        let (doc, _warnings) = super::super::XlsxParser
            .parse(&data, &options)
            .expect("workbook parses");
        let crate::ir::Page::Sheet(page) = &doc.pages[0] else {
            panic!("expected a sheet page");
        };
        let placed = page.charts[0].placement.as_ref().expect("a placed chart");
        (
            placed.x_offset_pt,
            placed.y_offset_pt,
            placed.width,
            placed.height,
        )
    };
    let (x, y, width, height) = placement(crate::config::Layout::Windows, false);
    assert_eq!((x, y), (0.0, 0.0));
    assert!((width - 8_666_667.0 / 12_700.0).abs() < 1e-6, "{width}");
    assert!((height - 496.0).abs() < 1e-6, "{height}");
    let usual = placement(crate::config::Layout::default(), false);
    assert!(usual.0 > 0.0, "{usual:?}");
    for layout in [crate::config::Layout::Windows, crate::config::Layout::Mac] {
        assert_eq!(placement(layout, true), usual);
    }
}

/// The text of a header or footer story, page fields shown as `#`.
fn story_text(story: Option<&crate::ir::HeaderFooter>) -> String {
    story
        .map(|story| {
            story
                .paragraphs
                .iter()
                .flat_map(|paragraph| paragraph.elements.iter())
                .map(|element| match element {
                    crate::ir::HFInline::Run(run) => run.text.clone(),
                    crate::ir::HFInline::PageNumber(_) | crate::ir::HFInline::TotalPages(_) => {
                        "#".to_string()
                    }
                    _ => String::new(),
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_chartsheet_prints_its_header_and_footer() {
    // Windows Excel prints a chartsheet's header and footer, sheet-name field
    // included, on its one page.
    let data = chartsheet_workbook(
        r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><headerFooter><oddHeader>&amp;CNorth &amp;A</oddHeader><oddFooter>&amp;RPage &amp;P</oddFooter></headerFooter>"#,
    );
    use crate::parser::Parser;
    let (doc, _warnings) = super::super::XlsxParser
        .parse(&data, &crate::config::ConvertOptions::default())
        .expect("workbook parses");
    let crate::ir::Page::Sheet(page) = &doc.pages[0] else {
        panic!("expected a sheet page");
    };
    assert_eq!(page.charts.len(), 1);
    assert_eq!(story_text(page.header.as_ref()), "North Chart1");
    assert_eq!(story_text(page.footer.as_ref()), "Page #");
    let header_distance = page
        .header
        .as_ref()
        .and_then(|header| header.distance_from_edge);
    assert!(header_distance.is_some_and(|distance| (distance - 21.6).abs() < 1e-9));
}
