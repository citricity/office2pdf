use crate::parser::xml_util::OOXML_XML_VERSION;
use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use crate::ir::Chart;
use crate::ir::LineCap;
use crate::parser::chart_style::parse_chart_with_style;
use crate::parser::drawingml::ThemeFontScheme;
use crate::parser::xml_util;

#[path = "xlsx_chart_cache.rs"]
mod chart_cache;
#[path = "xlsx_chartex.rs"]
mod chartex;

/// A chart from a worksheet drawing, in raw drawing coordinates.
#[derive(Clone)]
pub(super) struct RawChartAnchor {
    /// The anchor's geometry, or `None` for a chart no drawing references —
    /// which flows after the sheet's rows instead of overlaying them.
    pub(super) geometry: Option<ImageAnchorGeometry>,
    pub(super) chart: Chart,
}

/// Extract charts from the XLSX ZIP with their anchor geometry per sheet.
///
/// Returns a map from sheet name → list of charts. A chart a drawing anchors
/// carries that anchor's geometry, so it can be overlaid on the grid at
/// absolute worksheet coordinates the way pictures are (issue #982). A chart
/// no drawing references carries none and is placed after the sheet's rows.
///
/// A series reference with no cache is filled from `book`'s cells first, as
/// Excel reads such a chart's data from the cells.
pub(super) fn extract_charts_with_anchors(
    data: &[u8],
    book: &umya_spreadsheet::Spreadsheet,
) -> HashMap<String, Vec<RawChartAnchor>> {
    let Ok(mut archive) = crate::parser::open_zip(data) else {
        return HashMap::new();
    };

    // Step 1: Read workbook.xml to get sheet name → rId mapping
    let workbook_xml = read_zip_entry_string(&mut archive, "xl/workbook.xml");
    let sheet_rids = parse_workbook_sheet_rids(&workbook_xml);

    // Step 2: Read workbook rels to get rId → sheet file path
    let workbook_rels_xml = read_zip_entry_string(&mut archive, "xl/_rels/workbook.xml.rels");
    let rid_to_target = parse_rels_targets(&workbook_rels_xml);

    // A series that names no fill takes its colour from the workbook's theme,
    // not from the renderer's built-in palette (issue #670).
    // The same part settles chart text's face: a chart naming no `a:latin`
    // takes the theme's minor font rather than the engine's default (#668).
    let (theme_colors, theme_fonts, theme_line_styles) =
        workbook_theme(&mut archive, &workbook_rels_xml);
    let theme_accents: Vec<crate::ir::Color> =
        crate::parser::drawingml::theme_accent_palette(&theme_colors);
    // A series that names its fill through `<a:schemeClr>` resolves it against
    // the same workbook theme (issue #876).
    let no_aliases: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let scheme = crate::parser::drawingml::SchemeColors {
        colors: &theme_colors,
        aliases: &no_aliases,
    };
    // A chart's `<c:userShapes>` part is an ordinary drawing, so its
    // `<a:schemeClr>` resolves the way a worksheet drawing's does — through
    // the background/text aliases a spreadsheet has no `<clrMap>` to state
    // (issue #1186).
    let drawing_aliases: HashMap<String, String> = xlsx_scheme_aliases();
    let drawing_scheme = crate::parser::drawingml::SchemeColors {
        colors: &theme_colors,
        aliases: &drawing_aliases,
    };

    // Step 3: For each sheet, find its drawing and extract chart anchors
    let mut result: HashMap<String, Vec<RawChartAnchor>> = HashMap::new();
    let mut cache_budget = chart_cache::CacheBudget::default();

    for (sheet_name, sheet_rid) in &sheet_rids {
        let Some(sheet_target) = rid_to_target.get(sheet_rid) else {
            continue;
        };
        // Sheet target is relative to xl/ (e.g., "worksheets/sheet1.xml")
        let sheet_dir: String = sheet_part_dir(sheet_target);
        let sheet_xml = read_zip_entry_string(&mut archive, &sheet_part_path(sheet_target));
        let sheet_rels_xml = read_zip_entry_string(&mut archive, &sheet_rels_path(sheet_target));
        if sheet_rels_xml.is_empty() {
            continue;
        }

        // Find the drawings the sheet body names
        let drawing_targets = sheet_drawing_targets(&sheet_xml, &sheet_rels_xml);
        for drawing_target in &drawing_targets {
            // Resolve the drawing relative to the sheet's own directory
            let drawing_path = resolve_relative_xl_path(&sheet_dir, drawing_target);
            // A chart set not to print is left out; the chartEx Choice stays.
            let drawing_xml =
                drop_unprinted_anchors(read_zip_entry_string(&mut archive, &drawing_path));
            if drawing_xml.is_empty() {
                continue;
            }

            // Parse drawing for chart anchor positions
            let anchors = parse_drawing_chart_anchors(&drawing_xml);

            // Find drawing rels for chart rId resolution
            let drawing_filename = drawing_path.rsplit('/').next().unwrap_or(&drawing_path);
            let drawing_dir = drawing_path
                .rsplit_once('/')
                .map(|(d, _)| d)
                .unwrap_or("xl/drawings");
            let drawing_rels_path = format!("{drawing_dir}/_rels/{drawing_filename}.rels");
            let drawing_rels_xml = read_zip_entry_string(&mut archive, &drawing_rels_path);
            let drawing_rid_targets = parse_rels_targets(&drawing_rels_xml);

            for (geometry, chart_rid, frame_name) in anchors {
                let Some(chart_target) = drawing_rid_targets.get(&chart_rid) else {
                    continue;
                };
                let chart_path = resolve_relative_xl_path(drawing_dir, chart_target);
                let mut chart_xml = read_zip_entry_string(&mut archive, &chart_path);
                if let Some(refreshed) =
                    chart_cache::refresh_chart_caches(&chart_xml, book, &mut cache_budget)
                {
                    chart_xml = refreshed;
                }
                // A chartEx part (waterfall, funnel, histogram, pareto) is
                // read as the classic chart it draws as; a box-and-whisker,
                // treemap, sunburst or region map as a shell around a plot
                // only the renderer's chartEx support draws.
                let mut ex_plot: Option<crate::ir::ChartExPlot> = None;
                if chart_xml.contains("schemas.microsoft.com/office/drawing/2014/chartex") {
                    if let Some((translated, classic)) =
                        chartex::chartex_as_chart_xml(&chart_xml, book)
                    {
                        chart_xml = translated;
                        // Nothing to draw over the classic plot, but the
                        // renderer lays it out as Excel lays out a chartEx.
                        ex_plot = Some(crate::ir::ChartExPlot::Classic(classic));
                    } else if let Some((shell, plot)) = chartex::chartex_ex_plot(&chart_xml, book) {
                        chart_xml = shell;
                        ex_plot = Some(plot);
                    } else {
                        continue;
                    }
                }
                if let Some(mut chart) =
                    parse_chart_with_style(&mut archive, &chart_path, &chart_xml, &scheme)
                {
                    chart.theme_accent_colors = theme_accents.clone();
                    chart.host = crate::ir::ChartHost::Spreadsheet;
                    chart.ex_plot = ex_plot;
                    if let Some(title) = chart.pivot_placeholder_title.as_mut() {
                        *title = frame_name;
                    }
                    theme_fonts.resolve_chart_text_fonts(&mut chart);
                    chart.user_shapes = crate::parser::chart_drawing::load_chart_user_shapes(
                        &mut archive,
                        &chart_path,
                        &chart_xml,
                        &drawing_scheme,
                        &theme_fonts,
                        &theme_line_styles,
                    );
                    result
                        .entry(sheet_name.clone())
                        .or_default()
                        .push(RawChartAnchor {
                            geometry: Some(geometry),
                            chart,
                        });
                }
            }
        }
    }

    // Step 4: Find any charts not associated with drawings (orphaned charts)
    // and assign them to the first sheet with u32::MAX sentinel
    let all_positioned_chart_paths: HashSet<String> = result
        .values()
        .flatten()
        .filter_map(|_| None::<String>) // We don't track paths, just check coverage below
        .collect();
    let _ = all_positioned_chart_paths; // consumed

    // Scan for chart XML files and check if they were captured by drawing anchors
    let chart_paths: Vec<String> = (0..archive.len())
        .filter_map(|i| {
            let entry = archive.by_index(i).ok()?;
            let name = entry.name().ok()?.into_owned();
            if name.starts_with("xl/charts/chart") && name.ends_with(".xml") {
                Some(name)
            } else {
                None
            }
        })
        .collect();

    // Count total positioned charts
    let positioned_count: usize = result.values().map(|v| v.len()).sum();

    if chart_paths.len() > positioned_count {
        // Some charts weren't found via drawing anchors — parse them as unanchored
        let positioned_charts: HashSet<String> = collect_drawing_reachable_chart_paths(data);

        let first_sheet = sheet_rids
            .first()
            .map(|(name, _)| name.clone())
            .unwrap_or_else(|| "Sheet1".to_string());

        for path in &chart_paths {
            if positioned_charts.contains(path) {
                continue;
            }
            let chart_xml = read_zip_entry_string(&mut archive, path);
            if let Some(mut chart) = parse_chart_with_style(&mut archive, path, &chart_xml, &scheme)
            {
                chart.theme_accent_colors = theme_accents.clone();
                chart.host = crate::ir::ChartHost::Spreadsheet;
                theme_fonts.resolve_chart_text_fonts(&mut chart);
                chart.user_shapes = crate::parser::chart_drawing::load_chart_user_shapes(
                    &mut archive,
                    path,
                    &chart_xml,
                    &drawing_scheme,
                    &theme_fonts,
                    &theme_line_styles,
                );
                result
                    .entry(first_sheet.clone())
                    .or_default()
                    .push(RawChartAnchor {
                        geometry: None,
                        chart,
                    });
            }
        }
    }

    let absent_is_true: bool =
        !written_before_excel_2010(&read_zip_entry_string(&mut archive, "docProps/app.xml"));
    for anchor in result.values_mut().flatten() {
        anchor.chart.axis_details.absent_is_true = absent_is_true;
    }
    result
}

/// Whether `docProps/app.xml` names a version before Excel 2010 (14.0) as the
/// workbook's writer. Those left out boolean chart elements that are false,
/// which the schema reads as true, and Excel still reads their files so; a
/// file that names no version gets the schema's reading.
fn written_before_excel_2010(app_xml: &str) -> bool {
    app_xml
        .split_once("<AppVersion>")
        .and_then(|(_, rest)| rest.split(['.', '<']).next())
        .and_then(|major| major.trim().parse::<u32>().ok())
        .is_some_and(|major| major < 14)
}

/// Every chart XML path a sheet's drawing part reaches, whether or not the
/// sheet prints that drawing.
///
/// The unanchored fallback above exists for a chart part no drawing reaches at
/// all. A chart behind a drawing whose relationship the sheet body never names
/// is a different case: Excel prints nothing for it (issue #1158), so it must
/// count as reached here rather than reappear after the grid.
pub(super) fn collect_drawing_reachable_chart_paths(data: &[u8]) -> HashSet<String> {
    // Re-trace the drawing → chart resolution to find which chart paths are covered.
    // This is intentionally conservative — if we can't determine the path, we skip.
    let Ok(mut archive) = crate::parser::open_zip(data) else {
        return HashSet::new();
    };
    let mut positioned = HashSet::new();

    let workbook_xml = read_zip_entry_string(&mut archive, "xl/workbook.xml");
    let sheet_rids = parse_workbook_sheet_rids(&workbook_xml);
    let workbook_rels_xml = read_zip_entry_string(&mut archive, "xl/_rels/workbook.xml.rels");
    let rid_to_target = parse_rels_targets(&workbook_rels_xml);

    for (_, sheet_rid) in &sheet_rids {
        let Some(sheet_target) = rid_to_target.get(sheet_rid) else {
            continue;
        };
        let sheet_dir: String = sheet_part_dir(sheet_target);
        let sheet_rels_xml = read_zip_entry_string(&mut archive, &sheet_rels_path(sheet_target));
        let drawing_targets = parse_rels_by_type(&sheet_rels_xml, "drawing");

        for drawing_target in &drawing_targets {
            let drawing_path = resolve_relative_xl_path(&sheet_dir, drawing_target);
            let drawing_xml = read_zip_entry_string(&mut archive, &drawing_path);
            let anchors = parse_drawing_chart_anchors(&drawing_xml);
            let drawing_filename = drawing_path.rsplit('/').next().unwrap_or(&drawing_path);
            let drawing_dir = drawing_path
                .rsplit_once('/')
                .map(|(d, _)| d)
                .unwrap_or("xl/drawings");
            let drawing_rels_path = format!("{drawing_dir}/_rels/{drawing_filename}.rels");
            let drawing_rels_xml = read_zip_entry_string(&mut archive, &drawing_rels_path);
            let drawing_rid_targets = parse_rels_targets(&drawing_rels_xml);

            for (_geometry, chart_rid, _name) in &anchors {
                if let Some(chart_target) = drawing_rid_targets.get(chart_rid) {
                    positioned.insert(resolve_relative_xl_path(drawing_dir, chart_target));
                }
            }
        }
    }

    positioned
}

/// Read a worksheet drawing part for its pictures, text boxes and shapes.
///
/// An Office 2016 chartEx chart (waterfall, funnel, histogram, pareto,
/// box-and-whisker, treemap, sunburst, region map) is written as an
/// `mc:AlternateContent` whose `mc:Choice` holds the chart frame and whose
/// `mc:Fallback` holds a text box saying the chart isn't available in this
/// version of Excel. Excel prints the chart, never that text box, so the
/// Fallback is dropped here; the chart itself is read from the Choice.
///
/// Objects the user set not to print are dropped too ([`drop_unprinted_anchors`]).
fn read_drawing_part(archive: &mut zip::ZipArchive<Cursor<&[u8]>>, path: &str) -> String {
    drop_unprinted_anchors(drop_chartex_fallbacks(read_zip_entry_string(archive, path)))
}

/// Remove each anchor whose `<xdr:clientData fPrintsWithSheet="0"/>` says
/// its object does not print: Excel's "Print object" box unticked. Excel
/// shows the object on screen and leaves it out of every printout and PDF
/// export, whatever it holds (a shape, text box, picture, chart or group).
pub(super) fn drop_unprinted_anchors(xml: String) -> String {
    use quick_xml::events::Event;
    if !xml.contains("fPrintsWithSheet") {
        return xml;
    }
    let is_anchor = |name: &[u8]| {
        matches!(
            name,
            b"twoCellAnchor" | b"oneCellAnchor" | b"absoluteAnchor"
        )
    };
    let mut reader = quick_xml::Reader::from_str(&xml);
    // The open anchor: where it starts, and whether its client data
    // declines printing. Anchors don't nest.
    let mut anchor: Option<(usize, bool)> = None;
    let mut removed: Vec<(usize, usize)> = Vec::new();
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(ref e)) if is_anchor(e.local_name().as_ref()) => {
                anchor = Some((start, false));
            }
            Ok(Event::Start(ref e) | Event::Empty(ref e))
                if e.local_name().as_ref() == b"clientData" =>
            {
                let unprinted: bool = xml_util::get_attr_str(e, b"fPrintsWithSheet")
                    .is_some_and(|value| value == "0" || value.eq_ignore_ascii_case("false"));
                if let Some((_, declines)) = anchor.as_mut() {
                    *declines |= unprinted;
                }
            }
            Ok(Event::End(ref e)) if is_anchor(e.local_name().as_ref()) => {
                if let Some((anchor_start, true)) = anchor.take() {
                    removed.push((anchor_start, reader.buffer_position() as usize));
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return xml,
            _ => {}
        }
    }
    if removed.is_empty() {
        return xml;
    }
    let mut kept = String::with_capacity(xml.len());
    let mut from = 0usize;
    for (start, end) in removed {
        kept.push_str(&xml[from..start]);
        from = end;
    }
    kept.push_str(&xml[from..]);
    kept
}

/// Remove the `mc:Fallback` of each `mc:AlternateContent` whose `mc:Choice`
/// holds a chartEx graphic frame. Other alternate content is left alone.
pub(super) fn drop_chartex_fallbacks(xml: String) -> String {
    use quick_xml::events::Event;
    if !xml.contains("chartex") || !xml.contains("AlternateContent") {
        return xml;
    }
    #[derive(Default)]
    struct Scope {
        in_choice: bool,
        choice_is_chartex: bool,
        fallback_start: Option<usize>,
    }
    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut scopes: Vec<Scope> = Vec::new();
    let mut removed: Vec<(usize, usize)> = Vec::new();
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"AlternateContent" => scopes.push(Scope::default()),
                b"Choice" => {
                    if let Some(scope) = scopes.last_mut() {
                        scope.in_choice = true;
                    }
                }
                b"Fallback" => {
                    if let Some(scope) = scopes.last_mut()
                        && scope.choice_is_chartex
                        && scope.fallback_start.is_none()
                    {
                        scope.fallback_start = Some(start);
                    }
                }
                b"graphicData" => {
                    if xml_util::get_attr_str(e, b"uri").is_some_and(|uri| uri.contains("chartex"))
                        && let Some(scope) = scopes.last_mut()
                        && scope.in_choice
                    {
                        scope.choice_is_chartex = true;
                    }
                }
                _ => {}
            },
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"AlternateContent" => {
                    scopes.pop();
                }
                b"Choice" => {
                    if let Some(scope) = scopes.last_mut() {
                        scope.in_choice = false;
                    }
                }
                b"Fallback" => {
                    if let Some(scope) = scopes.last_mut()
                        && let Some(fallback_start) = scope.fallback_start.take()
                    {
                        removed.push((fallback_start, reader.buffer_position() as usize));
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(_) => return xml,
            _ => {}
        }
    }
    if removed.is_empty() {
        return xml;
    }
    let mut kept = String::with_capacity(xml.len());
    let mut from = 0usize;
    for (start, end) in removed {
        kept.push_str(&xml[from..start]);
        from = end;
    }
    kept.push_str(&xml[from..]);
    kept
}

/// Read a ZIP entry as a string. Returns empty string if not found.
pub(super) fn read_zip_entry_string(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    path: &str,
) -> String {
    let Some(index) = part_index(archive, path) else {
        return String::new();
    };
    let Ok(mut entry) = archive.by_index(index) else {
        return String::new();
    };
    let mut xml = String::new();
    let _ = std::io::Read::read_to_string(&mut entry, &mut xml);
    // The XML reader skips a byte order mark without counting it, which would
    // put every offset it gives into the part out.
    if xml.starts_with('\u{feff}') {
        xml.drain(..'\u{feff}'.len_utf8());
    }
    xml
}

/// Parse workbook.xml to extract sheet name → rId pairs (preserving order).
pub(super) fn parse_workbook_sheet_rids(xml: &str) -> Vec<(String, String)> {
    let mut result = Vec::new();
    let mut reader = quick_xml::Reader::from_str(xml);

    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(ref e))
            | Ok(quick_xml::events::Event::Empty(ref e)) => {
                if e.local_name().as_ref() == b"sheet" {
                    let mut name = None;
                    let mut rid = None;
                    for attr in e.attributes().flatten() {
                        match attr.key.local_name().as_ref() {
                            b"name" => {
                                if let Ok(v) = attr.normalized_value(OOXML_XML_VERSION) {
                                    name = Some(v.to_string());
                                }
                            }
                            b"id" => {
                                if let Ok(v) = attr.normalized_value(OOXML_XML_VERSION) {
                                    rid = Some(v.to_string());
                                }
                            }
                            _ => {}
                        }
                    }
                    if let (Some(n), Some(r)) = (name, rid) {
                        result.push((n, r));
                    }
                }
            }
            Ok(quick_xml::events::Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    result
}

/// Parse a .rels file to get Id → Target mapping.
pub(in crate::parser) fn parse_rels_targets(xml: &str) -> HashMap<String, String> {
    xml_util::parse_rels_id_target(xml)
}

/// Parse a .rels file and return targets whose Type contains the given substring.
pub(super) fn parse_rels_by_type(xml: &str, type_substring: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut reader = quick_xml::Reader::from_str(xml);

    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(ref e))
            | Ok(quick_xml::events::Event::Empty(ref e)) => {
                if e.local_name().as_ref() == b"Relationship" {
                    let mut target = None;
                    let mut matches_type = false;
                    for attr in e.attributes().flatten() {
                        match attr.key.local_name().as_ref() {
                            b"Target" => {
                                if let Ok(v) = attr.normalized_value(OOXML_XML_VERSION) {
                                    target = Some(v.to_string());
                                }
                            }
                            b"Type" => {
                                if let Ok(v) = attr.normalized_value(OOXML_XML_VERSION)
                                    && v.contains(type_substring)
                                {
                                    matches_type = true;
                                }
                            }
                            _ => {}
                        }
                    }
                    if matches_type && let Some(t) = target {
                        targets.push(t);
                    }
                }
            }
            Ok(quick_xml::events::Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    targets
}

/// Resolve a relative path (like `../drawings/drawing1.xml`) against a base directory.
pub(super) fn resolve_relative_xl_path(base_dir: &str, relative: &str) -> String {
    xml_util::resolve_relative_path(base_dir, relative)
}

/// The directory holding a sheet part, given the target `xl/workbook.xml.rels`
/// declares for it. Drawing relationships are relative to this, not to
/// `xl/worksheets`.
///
/// Not every sheet is a worksheet: a chartsheet's part lives under
/// `xl/chartsheets/`, and assuming the worksheet directory both missed its
/// drawing outright and — where a worksheet part shares its filename, which
/// Excel's `sheet1.xml` numbering makes the common case — resolved it to the
/// *worksheet's* rels, so the chartsheet drew a second copy of the worksheet's
/// chart (issue #1099).
pub(super) fn sheet_part_dir(sheet_target: &str) -> String {
    let full_path: String = resolve_relative_xl_path("xl", sheet_target);
    full_path
        .rsplit_once('/')
        .map(|(dir, _)| dir.to_string())
        .unwrap_or_else(|| "xl".to_string())
}

/// The `_rels` part accompanying a sheet part, in the sheet's own directory.
pub(super) fn sheet_rels_path(sheet_target: &str) -> String {
    let full_path: String = resolve_relative_xl_path("xl", sheet_target);
    let filename: &str = full_path.rsplit('/').next().unwrap_or(&full_path);
    format!("{}/_rels/{filename}.rels", sheet_part_dir(sheet_target))
}

/// The sheet part itself, given the target `xl/workbook.xml.rels` declares.
pub(super) fn sheet_part_path(sheet_target: &str) -> String {
    resolve_relative_xl_path("xl", sheet_target)
}

/// The drawing parts one sheet prints, as relationship targets in the order
/// its body names them.
///
/// A drawing is attached to a sheet by its `<drawing r:id="...">` element; the
/// relationship on its own attaches nothing.
/// `tests/fixtures/xlsx/issue_1158_unreferenced_drawing_rel.xlsx` is
/// `issue_1066_blip_effect_picture.xlsx` with that one element removed and the
/// relationship, `xl/drawings/drawing1.xml`, `xl/media/image1.png` and the
/// content types all left in place: Excel for Mac prints it as the grid alone,
/// where reading the relationships instead still drew the picture (issue
/// #1158).
///
/// Going through the element also stops `drawingHF` coming through, whose
/// relationship type contains `drawing` as a substring: a header/footer
/// drawing is named by its own `<drawingHF>` element and is not part of the
/// grid.
pub(super) fn sheet_drawing_targets(sheet_xml: &str, sheet_rels_xml: &str) -> Vec<String> {
    let rid_to_target: HashMap<String, String> = parse_rels_targets(sheet_rels_xml);
    parse_sheet_drawing_rids(sheet_xml)
        .into_iter()
        .filter_map(|rid| rid_to_target.get(&rid).cloned())
        .collect()
}

/// The relationship ids a sheet body's `<drawing>` elements name, in order.
///
/// `CT_Worksheet` and `CT_Chartsheet` both carry the element, so a worksheet
/// and a chartsheet resolve their drawings the same way.
fn parse_sheet_drawing_rids(sheet_xml: &str) -> Vec<String> {
    let mut rids: Vec<String> = Vec::new();
    let mut reader = quick_xml::Reader::from_str(sheet_xml);

    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(ref e))
            | Ok(quick_xml::events::Event::Empty(ref e)) => {
                // `legacyDrawing`, `legacyDrawingHF` and `drawingHF` are
                // elements of their own, so the local name has to match
                // exactly rather than by prefix.
                if e.local_name().as_ref() == b"drawing"
                    && let Some(rid) = xml_util::get_attr_str(e, b"id")
                {
                    rids.push(rid);
                }
            }
            Ok(quick_xml::events::Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    rids
}

/// Parse `<xdr:graphicFrame>` chart anchors from a worksheet drawing: the
/// anchor's geometry plus the chart relationship id.
///
/// The whole `from`/`to` span is read, not just the anchor row: Excel floats
/// the chart over the cells at those coordinates and sizes it to them, so the
/// renderer needs the same geometry a picture anchor already carries (issue
/// #982).
pub(super) fn parse_drawing_chart_anchors(xml: &str) -> Vec<(ImageAnchorGeometry, String, String)> {
    #[derive(Default, Clone, Copy)]
    struct Corner {
        col: u32,
        col_off: i64,
        row: u32,
        row_off: i64,
        absolute: bool,
    }

    let mut result: Vec<(ImageAnchorGeometry, String, String)> = Vec::new();
    let mut reader = quick_xml::Reader::from_str(xml);
    // The frame's `xdr:cNvPr@name`, which titles an empty PivotChart.
    let mut frame_name: String = String::new();

    let mut in_anchor = false;
    let mut in_graphic_frame = false;
    let mut in_chart_graphic_data = false;
    let mut corner_target: Option<bool> = None; // Some(true)=from, Some(false)=to
    let mut current_field: Option<&'static str> = None;
    let mut from = Corner::default();
    let mut to: Option<Corner> = None;
    let mut ext_emu: Option<(i64, i64)> = None;
    let mut chart_rid: Option<String> = None;

    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(ref e)) => match e.local_name().as_ref() {
                b"twoCellAnchor" | b"oneCellAnchor" | b"absoluteAnchor" => {
                    in_anchor = true;
                    in_graphic_frame = false;
                    in_chart_graphic_data = false;
                    from = Corner::default();
                    to = None;
                    ext_emu = None;
                    chart_rid = None;
                    frame_name.clear();
                }
                b"from" if in_anchor => corner_target = Some(true),
                b"to" if in_anchor => {
                    corner_target = Some(false);
                    to = Some(Corner::default());
                }
                b"col" if corner_target.is_some() => current_field = Some("col"),
                b"colOff" if corner_target.is_some() => current_field = Some("colOff"),
                b"row" if corner_target.is_some() => current_field = Some("row"),
                b"rowOff" if corner_target.is_some() => current_field = Some("rowOff"),
                b"graphicFrame" if in_anchor => in_graphic_frame = true,
                b"cNvPr" if in_graphic_frame => {
                    frame_name = xml_util::get_attr_str(e, b"name").unwrap_or_default();
                }
                b"graphicData" if in_graphic_frame => {
                    for attr in e.attributes().flatten() {
                        if attr.key.local_name().as_ref() == b"uri"
                            && let Ok(val) = attr.normalized_value(OOXML_XML_VERSION)
                            && val.contains("chart")
                        {
                            in_chart_graphic_data = true;
                        }
                    }
                }
                _ => {}
            },
            Ok(quick_xml::events::Event::Empty(ref e)) => {
                let local = e.local_name();
                if in_anchor && local.as_ref() == b"ext" && !in_graphic_frame && to.is_none() {
                    // The anchor's own extent (a oneCellAnchor's or an
                    // absoluteAnchor's). The frame's `a:ext` lives inside
                    // `xdr:xfrm`, which `!in_graphic_frame` excludes.
                    let mut cx: i64 = 0;
                    let mut cy: i64 = 0;
                    for attr in e.attributes().flatten() {
                        let value: i64 = attr
                            .normalized_value(OOXML_XML_VERSION)
                            .ok()
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                        match attr.key.local_name().as_ref() {
                            b"cx" => cx = value,
                            b"cy" => cy = value,
                            _ => {}
                        }
                    }
                    ext_emu = Some((cx, cy));
                }
                if in_graphic_frame && local.as_ref() == b"cNvPr" {
                    frame_name = xml_util::get_attr_str(e, b"name").unwrap_or_default();
                }
                if in_anchor && local.as_ref() == b"pos" && !in_graphic_frame {
                    (from.col_off, from.row_off) = absolute_anchor_pos(e);
                    from.absolute = true;
                }
                if in_chart_graphic_data && local.as_ref() == b"chart" {
                    for attr in e.attributes().flatten() {
                        if (attr.key.as_ref() == b"r:id" || attr.key.local_name().as_ref() == b"id")
                            && let Ok(val) = attr.normalized_value(OOXML_XML_VERSION)
                        {
                            chart_rid = Some(val.to_string());
                        }
                    }
                }
            }
            Ok(quick_xml::events::Event::Text(ref t)) => {
                if let (Some(is_from), Some(field)) = (corner_target, current_field)
                    && let Ok(text) = t.xml_content(OOXML_XML_VERSION)
                    && let Ok(number) = text.trim().parse::<i64>()
                {
                    let corner: &mut Corner = if is_from {
                        &mut from
                    } else {
                        to.as_mut().expect("to corner initialized on <to>")
                    };
                    match field {
                        "col" => corner.col = number as u32,
                        "colOff" => corner.col_off = number,
                        "row" => corner.row = number as u32,
                        "rowOff" => corner.row_off = number,
                        _ => {}
                    }
                }
            }
            Ok(quick_xml::events::Event::End(ref e)) => match e.local_name().as_ref() {
                b"twoCellAnchor" | b"oneCellAnchor" | b"absoluteAnchor" => {
                    if let Some(rid) = chart_rid.take() {
                        result.push((
                            ImageAnchorGeometry {
                                from_row: from.row,
                                from_col: from.col,
                                from_col_off_emu: from.col_off,
                                from_row_off_emu: from.row_off,
                                absolute: from.absolute,
                                to: to.map(|c| (c.col, c.col_off, c.row, c.row_off)),
                                ext_emu,
                            },
                            rid,
                            std::mem::take(&mut frame_name),
                        ));
                    }
                    in_anchor = false;
                    in_graphic_frame = false;
                    in_chart_graphic_data = false;
                    corner_target = None;
                }
                b"from" | b"to" => corner_target = None,
                b"col" | b"colOff" | b"row" | b"rowOff" => current_field = None,
                b"graphicFrame" => in_graphic_frame = false,
                b"graphicData" => in_chart_graphic_data = false,
                _ => {}
            },
            Ok(quick_xml::events::Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    result
}

// ── Drawing images ──────────────────────────────────────────────────────

/// A picture anchor from a worksheet drawing, in raw drawing coordinates.
/// Rows/columns are 0-indexed as in the XML; offsets and extents are EMU.
#[derive(Clone)]
pub(super) struct RawImageAnchor {
    pub(super) from_row: u32,
    pub(super) from_col: u32,
    pub(super) from_col_off_emu: i64,
    pub(super) from_row_off_emu: i64,
    /// twoCellAnchor bottom-right corner: (col, col_off, row, row_off).
    pub(super) to: Option<(u32, i64, u32, i64)>,
    /// oneCellAnchor extent (cx, cy).
    pub(super) ext_emu: Option<(i64, i64)>,
    pub(super) data: crate::ir::ImageBytes,
    pub(super) format: crate::ir::ImageFormat,
    /// See [`ImageAnchorGeometry::absolute`].
    pub(super) absolute: bool,
    /// The picture's `a:xfrm` rotation and flips.
    pub(super) turn: PictureTurn,
    /// Print the picture as a square icon this many points wide at the
    /// centre of its anchor box, as Excel prints an Office add-in frame.
    pub(super) icon_pt: Option<f64>,
    /// The part of the picture cut off each side (`a:srcRect`).
    pub(super) crop: Option<crate::ir::ImageCrop>,
    /// A picture held by the `from` cell itself, or the area merged there:
    /// fitted to it, whatever the extent says.
    pub(super) fills_cell: bool,
}

/// The side of the icon Windows Excel prints at the centre of an Office
/// add-in (web extension) frame, in points, in place of the add-in.
pub(super) const WEB_EXTENSION_ICON_PT: f64 = 11.52;

/// A picture's `a:xfrm` rotation (degrees clockwise, about its centre) and
/// flips. Excel draws the picture turned inside its anchor box.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct PictureTurn {
    pub(super) rotation_deg: f64,
    pub(super) flip_h: bool,
    pub(super) flip_v: bool,
}

impl PictureTurn {
    /// Whether the anchor holds the picture's box turned a quarter: Office
    /// anchors a shape turned 45 to 135 degrees (or 225 to 315) by the box
    /// it fills once turned, with its width and height swapped.
    pub(super) fn swaps_anchor_box(&self) -> bool {
        turn_swaps_anchor_box(self.rotation_deg)
    }
}

/// The quarter turn that keeps an upright (`a:bodyPr upright="1"`) shape's
/// text level while the shape turns a quarter: Excel prints the text
/// unturned, laid out across the box the turned shape fills, so it is laid
/// along the unturned box's height and turned back by the shape's turn.
/// `None` for a shape that is not upright or not turned a quarter; a shape
/// turned by another angle keeps its text turned with it.
fn upright_counter_turn_deg(upright: bool, rotation_deg: f64) -> Option<f64> {
    (upright && turn_swaps_anchor_box(rotation_deg)).then(|| {
        if rotation_deg.rem_euclid(360.0) < 180.0 {
            -90.0
        } else {
            90.0
        }
    })
}

/// Whether a drawing object turned `rotation_deg` clockwise is anchored by
/// its box turned a quarter: Office anchors an object turned 45 to 135
/// degrees (or 225 to 315) by the box it fills once turned, with its width
/// and height swapped about the box's centre.
pub(crate) fn turn_swaps_anchor_box(rotation_deg: f64) -> bool {
    let degrees = rotation_deg.rem_euclid(180.0);
    (45.0..135.0).contains(&degrees)
}

/// Extract anchored pictures per sheet from worksheet drawings.
/// Raster parts are sniffed and fully decoded; invalid rasters and unknown
/// formats are omitted with an unsupported-element warning. Metafiles
/// (EMF/WMF) are converted to SVG, with conversion failures omitted likewise.
pub(super) fn extract_images_with_anchors(
    data: &[u8],
    warnings: &mut Vec<crate::error::ConvertWarning>,
) -> HashMap<String, Vec<RawImageAnchor>> {
    let Ok(mut archive) = crate::parser::open_zip(data) else {
        return HashMap::new();
    };

    let workbook_xml = read_zip_entry_string(&mut archive, "xl/workbook.xml");
    let sheet_rids = parse_workbook_sheet_rids(&workbook_xml);
    let workbook_rels_xml = read_zip_entry_string(&mut archive, "xl/_rels/workbook.xml.rels");
    let rid_to_target = parse_rels_targets(&workbook_rels_xml);

    let mut result: HashMap<String, Vec<RawImageAnchor>> = HashMap::new();

    for (sheet_name, sheet_rid) in &sheet_rids {
        let Some(sheet_target) = rid_to_target.get(sheet_rid) else {
            continue;
        };
        let sheet_dir: String = sheet_part_dir(sheet_target);
        let sheet_xml = read_zip_entry_string(&mut archive, &sheet_part_path(sheet_target));
        let sheet_rels_xml = read_zip_entry_string(&mut archive, &sheet_rels_path(sheet_target));
        if sheet_rels_xml.is_empty() {
            continue;
        }

        // OLE objects and ActiveX controls print as their preview pictures,
        // which no `<xdr:pic>` carries.
        let previews = objects::object_preview_images(
            &mut archive,
            &sheet_xml,
            &sheet_rels_xml,
            &sheet_dir,
            warnings,
        );
        if !previews.is_empty() {
            result
                .entry(sheet_name.clone())
                .or_default()
                .extend(previews);
        }

        for drawing_target in &sheet_drawing_targets(&sheet_xml, &sheet_rels_xml) {
            let drawing_path = resolve_relative_xl_path(&sheet_dir, drawing_target);
            let drawing_xml = read_drawing_part(&mut archive, &drawing_path);
            if drawing_xml.is_empty() {
                continue;
            }

            let anchors = parse_drawing_image_anchors(&drawing_xml);
            if anchors.is_empty() {
                continue;
            }

            let drawing_filename = drawing_path.rsplit('/').next().unwrap_or(&drawing_path);
            let drawing_dir = drawing_path
                .rsplit_once('/')
                .map(|(dir, _)| dir)
                .unwrap_or("xl/drawings");
            let drawing_rels_path = format!("{drawing_dir}/_rels/{drawing_filename}.rels");
            let drawing_rels_xml = read_zip_entry_string(&mut archive, &drawing_rels_path);
            let rid_to_media = parse_rels_targets(&drawing_rels_xml);

            for (geometry, blip) in anchors {
                let Some(media_target) = rid_to_media.get(&blip.rid) else {
                    continue;
                };
                let media_path = resolve_relative_xl_path(drawing_dir, media_target);
                let Some(bytes) = read_zip_entry_bytes(&mut archive, &media_path) else {
                    continue;
                };
                let Some((data, format)) = decode_media(&media_path, bytes) else {
                    warnings.push(crate::error::ConvertWarning::UnsupportedElement {
                        format: "XLSX".to_string(),
                        element: format!("image omitted: {media_path}"),
                    });
                    continue;
                };
                // Excel composites a picture carrying `<a:alphaModFix>` onto
                // the worksheet at that strength. Typst has no per-image
                // opacity, so the factor is baked into the pixels the way the
                // pptx picture path already bakes it (issue #1103).
                // `<a:clrChange>` (Office's "set transparent colour") draws
                // one colour of the picture as another, usually clear.
                let (data, format) = match blip.color_change {
                    Some(change) => {
                        crate::parser::drawingml::apply_image_color_change(&data, change)
                            .unwrap_or((data, format))
                    }
                    None => (data, format),
                };
                let (data, format) = match blip.alpha {
                    Some(alpha) if alpha < 1.0 => {
                        crate::parser::drawingml::apply_image_alpha(&data, alpha)
                            .unwrap_or((data, format))
                    }
                    _ => (data, format),
                };
                result
                    .entry(sheet_name.clone())
                    .or_default()
                    .push(RawImageAnchor {
                        from_row: geometry.from_row,
                        from_col: geometry.from_col,
                        from_col_off_emu: geometry.from_col_off_emu,
                        from_row_off_emu: geometry.from_row_off_emu,
                        to: geometry.to,
                        ext_emu: geometry.ext_emu,
                        absolute: geometry.absolute,
                        data: data.into(),
                        format,
                        turn: blip.turn,
                        icon_pt: blip.web_extension.then_some(WEB_EXTENSION_ICON_PT),
                        crop: blip.crop,
                        fills_cell: false,
                    });
            }
        }
    }

    super::cell_images::add_cell_pictures(&mut archive, &mut result, warnings);
    result
}

/// The archive index of the part named `path`.
///
/// OPC part names compare case-insensitively (ECMA-376 Part 2, 9.1.1.1.2),
/// and Excel opens a package whose relationship names `Sheet1.xml` while
/// its relationships part is stored as `sheet1.xml.rels`. An exact match is
/// tried first; only a miss scans for the name in another case
/// (issue #2654).
pub(super) fn part_index<R: std::io::Read + std::io::Seek>(
    archive: &zip::ZipArchive<R>,
    path: &str,
) -> Option<usize> {
    archive.index_for_name(path).or_else(|| {
        let name: String = archive
            .file_names()
            .flatten()
            .find(|name| name.eq_ignore_ascii_case(path))?
            .into_owned();
        archive.index_for_name(&name)
    })
}

pub(super) fn read_zip_entry_bytes<R: std::io::Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    path: &str,
) -> Option<Vec<u8>> {
    use std::io::Read;
    let index: usize = part_index(archive, path)?;
    let mut file = archive.by_index(index).ok()?;
    let mut buffer = Vec::new();
    file.read_to_end(&mut buffer).ok()?;
    Some(buffer)
}

/// Map media bytes to a renderable (data, format) pair; metafiles are
/// converted to SVG.
pub(in crate::parser) fn decode_media(
    path: &str,
    bytes: Vec<u8>,
) -> Option<(Vec<u8>, crate::ir::ImageFormat)> {
    use crate::ir::ImageFormat;
    let extension: String = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "tif" | "tiff" => {
            crate::parser::drawingml::validated_raster_format(&bytes).map(|format| (bytes, format))
        }
        "svg" => Some((bytes, ImageFormat::Svg)),
        "emf" => crate::parser::emf::convert_emf_to_svg(&bytes).map(|svg| (svg, ImageFormat::Svg)),
        "wmf" => crate::parser::wmf::convert_wmf_to_svg(&bytes).map(|svg| (svg, ImageFormat::Svg)),
        _ => None,
    }
}

/// An `xdr:absoluteAnchor`'s `<xdr:pos x y>` in EMUs from the sheet origin.
///
/// Such an anchor has no `from` cell, so it is recorded as column 0 / row 0
/// with the position as the offsets, and every reader that resolves a `from`
/// corner places it where Excel does. Ignoring `pos` drew an absolutely
/// anchored picture at A1.
fn absolute_anchor_pos(element: &quick_xml::events::BytesStart<'_>) -> (i64, i64) {
    let (mut x, mut y): (i64, i64) = (0, 0);
    for attr in element.attributes().flatten() {
        let value: i64 = attr
            .normalized_value(OOXML_XML_VERSION)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        match attr.key.local_name().as_ref() {
            b"x" => x = value,
            b"y" => y = value,
            _ => {}
        }
    }
    (x, y)
}

/// Geometry captured from a single pic anchor before media resolution.
#[derive(Clone)]
pub(super) struct ImageAnchorGeometry {
    pub(super) from_row: u32,
    pub(super) from_col: u32,
    pub(super) from_col_off_emu: i64,
    pub(super) from_row_off_emu: i64,
    pub(super) to: Option<(u32, i64, u32, i64)>,
    pub(super) ext_emu: Option<(i64, i64)>,
    /// An `xdr:absoluteAnchor`: the offsets are points on the page from the
    /// sheet's corner, not offsets into a cell.
    pub(super) absolute: bool,
}

/// A `<xdr:pic>`'s `<a:blip>`: the media it embeds and how solidly Excel
/// draws it.
pub(super) struct PictureBlip {
    /// The `r:embed` relationship id naming the media part.
    pub(super) rid: String,
    /// `<a:alphaModFix amt>` as a 0.0-1.0 factor, when the picture carries a
    /// transparency effect.
    pub(super) alpha: Option<f64>,
    /// `<a:clrChange>`: a colour Excel draws as another, usually transparent.
    pub(super) color_change: Option<crate::parser::drawingml::ImageColorChange>,
    /// The picture's `a:xfrm` rotation and flips.
    pub(super) turn: PictureTurn,
    /// The picture is the `mc:Fallback` of an Office add-in (web extension)
    /// frame, which Excel prints as a small icon.
    pub(super) web_extension: bool,
    /// `<a:srcRect>`: the part of the picture cut off each side. Excel
    /// stretches what is left over the anchor.
    pub(super) crop: Option<crate::ir::ImageCrop>,
}

/// Relationship id in an `<a:blip>`'s `r:embed`, if it carries one.
///
/// Read from the `a:blip` element itself and never from a descendant: the
/// `a14:imgProps` extension Excel nests inside an effect-bearing blip declares
/// its own `r:embed` for the high-definition layer, which is not the picture
/// Excel draws.
fn blip_embed_rid(element: &quick_xml::events::BytesStart<'_>) -> Option<String> {
    element.attributes().flatten().find_map(|attr| {
        if attr.key.local_name().as_ref() == b"embed" {
            attr.normalized_value(OOXML_XML_VERSION)
                .ok()
                .map(|value| value.to_string())
        } else {
            None
        }
    })
}

/// Record a colour, or the `a:alpha` of the target colour, met inside an
/// `a:clrChange`'s `a:clrFrom` (`slot` true) or `a:clrTo`.
fn read_clr_change_color(
    e: &quick_xml::events::BytesStart<'_>,
    slot: Option<bool>,
    from: &mut Option<crate::ir::Color>,
    to: &mut Option<(crate::ir::Color, u8)>,
) {
    if e.local_name().as_ref() == b"alpha" {
        if slot == Some(false)
            && let Some((_, alpha)) = to.as_mut()
            && let Some(amount) = xml_util::get_attr_i64(e, b"val")
        {
            *alpha = (amount as f64 / 100_000.0 * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
        return;
    }
    let Some(color) = crate::parser::drawingml::plain_color_element(e) else {
        return;
    };
    match slot {
        Some(true) => *from = Some(color),
        Some(false) => *to = Some((color, 255)),
        None => {}
    }
}

/// Whether a drawing object's `cNvPr` hides it (`hidden="1"`): Excel prints
/// nothing for it and lets it take no page.
fn names_hidden_object(e: &quick_xml::events::BytesStart<'_>) -> bool {
    xml_util::get_attr_str(e, b"hidden").is_some_and(|value| matches!(value.as_str(), "1" | "true"))
}

/// Whose hidden flag a `cNvPr` sets: the group's, inside its own `nvGrpSpPr`,
/// else the object's.
fn named_object<'a>(
    in_group_names: bool,
    groups: &'a mut [bool],
    object: &'a mut bool,
) -> Option<&'a mut bool> {
    if in_group_names {
        groups.last_mut()
    } else {
        Some(object)
    }
}

/// Parse `<xdr:pic>` anchors, and shapes filled with a picture, from a
/// worksheet drawing: anchor geometry plus the picture's blip.
pub(super) fn parse_drawing_image_anchors(xml: &str) -> Vec<(ImageAnchorGeometry, PictureBlip)> {
    #[derive(Default, Clone, Copy)]
    struct Corner {
        col: u32,
        col_off: i64,
        row: u32,
        row_off: i64,
        absolute: bool,
    }

    let mut result: Vec<(ImageAnchorGeometry, PictureBlip)> = Vec::new();
    let mut reader = quick_xml::Reader::from_str(xml);

    let mut in_anchor = false;
    let mut in_pic = false;
    let mut corner_target: Option<bool> = None; // Some(true)=from, Some(false)=to
    let mut current_field: Option<&'static str> = None;
    let mut from = Corner::default();
    let mut to: Option<Corner> = None;
    let mut ext_emu: Option<(i64, i64)> = None;
    let mut blip_rid: Option<String> = None;
    let mut blip_alpha: Option<f64> = None;
    // `<a:alphaModFix>` counts only as the blip's own child. The `a:extLst`
    // Excel nests inside an effect-bearing blip describes the high-definition
    // layer, whose effects are not the ones applied to the picture — the same
    // rule `blip_embed_rid` follows for `r:embed`.
    let mut in_blip = false;
    let mut ext_lst_depth: u32 = 0;
    // `<a:clrChange>`: which side is open (true = `clrFrom`), and the colours
    // and target alpha read so far.
    let mut clr_slot: Option<bool> = None;
    let mut clr_from: Option<crate::ir::Color> = None;
    let mut clr_to: Option<(crate::ir::Color, u8)> = None;
    let mut color_change: Option<crate::parser::drawingml::ImageColorChange> = None;
    let mut turn = PictureTurn::default();
    let mut web_extension = false;
    let mut crop: Option<crate::ir::ImageCrop> = None;
    // `hidden="1"` on the `cNvPr` of the picture, or of each group round it,
    // outermost first.
    let mut hidden_object = false;
    let mut hidden_groups: Vec<bool> = Vec::new();
    let mut in_group_names = false;

    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(ref e)) => match e.local_name().as_ref() {
                b"twoCellAnchor" | b"oneCellAnchor" | b"absoluteAnchor" => {
                    in_anchor = true;
                    in_pic = false;
                    from = Corner::default();
                    to = None;
                    ext_emu = None;
                    blip_rid = None;
                    blip_alpha = None;
                    color_change = None;
                    turn = PictureTurn::default();
                    web_extension = false;
                    crop = None;
                    hidden_object = false;
                    hidden_groups.clear();
                    in_group_names = false;
                }
                b"from" if in_anchor => corner_target = Some(true),
                b"to" if in_anchor => {
                    corner_target = Some(false);
                    to = Some(Corner::default());
                }
                b"col" if corner_target.is_some() => current_field = Some("col"),
                b"colOff" if corner_target.is_some() => current_field = Some("colOff"),
                b"row" if corner_target.is_some() => current_field = Some("row"),
                b"rowOff" if corner_target.is_some() => current_field = Some("rowOff"),
                // A shape filled with a picture (`xdr:sp` whose `spPr` holds
                // an `a:blipFill`) prints that picture over its anchor, as a
                // `xdr:pic` does; one with any other fill carries no blip and
                // is left to the text-box and line readers.
                b"pic" | b"sp" if in_anchor => {
                    in_pic = true;
                    hidden_object = false;
                }
                b"grpSp" if in_anchor => hidden_groups.push(false),
                b"nvGrpSpPr" if in_anchor => in_group_names = true,
                b"cNvPr" if in_anchor => {
                    if let Some(hidden) =
                        named_object(in_group_names, &mut hidden_groups, &mut hidden_object)
                    {
                        *hidden = names_hidden_object(e);
                    }
                }
                // A picture carrying an alpha or recolour effect spells its
                // blip as a start element with children (issue #1066).
                b"blip" if in_pic => {
                    in_blip = true;
                    if !(hidden_object || hidden_groups.contains(&true))
                        && let Some(rid) = blip_embed_rid(e)
                    {
                        blip_rid = Some(rid);
                        crop = None;
                    }
                }
                b"srcRect" if in_pic && !(hidden_object || hidden_groups.contains(&true)) => {
                    crop = crate::parser::pptx::shapes::parse_src_rect(e);
                }
                b"extLst" if in_blip => ext_lst_depth += 1,
                // `a:alphaModFix` holds nothing but attributes, so it reaches
                // the reader as a start/end pair whenever a writer spells its
                // end tag out.
                b"alphaModFix" if in_blip && ext_lst_depth == 0 => {
                    if let Some(alpha) = crate::parser::drawingml::parse_alpha_mod_fix(e) {
                        blip_alpha = Some(alpha);
                    }
                }
                // The picture's own `a:xfrm` (in its `spPr`): Excel turns the
                // picture about its centre inside the anchor box.
                b"xfrm" if in_pic => {
                    let (rotation_deg, flip_h, flip_v) = xfrm_rotation_and_flips(e);
                    turn = PictureTurn {
                        rotation_deg,
                        flip_h,
                        flip_v,
                    };
                }
                b"clrChange" if in_blip && ext_lst_depth == 0 => {
                    clr_from = None;
                    clr_to = None;
                }
                // An Office add-in frame (`mc:Choice Requires="we"`): Excel
                // prints its own small add-in icon at the frame's centre, not
                // the `mc:Fallback` picture over the whole frame.
                b"graphicData" if in_anchor => {
                    if xml_util::get_attr_str(e, b"uri")
                        .is_some_and(|uri| uri.contains("/webextensions/"))
                    {
                        web_extension = true;
                    }
                }
                b"clrFrom" if in_blip && ext_lst_depth == 0 => clr_slot = Some(true),
                b"clrTo" if in_blip && ext_lst_depth == 0 => clr_slot = Some(false),
                _ if clr_slot.is_some() => {
                    read_clr_change_color(e, clr_slot, &mut clr_from, &mut clr_to)
                }
                _ => {}
            },
            Ok(quick_xml::events::Event::Empty(ref e)) => {
                let local = e.local_name();
                if in_anchor && local.as_ref() == b"ext" && !in_pic && to.is_none() {
                    // oneCellAnchor extent (the pic's own a:ext lives inside
                    // xfrm, which we ignore by requiring !in_pic).
                    let mut cx: i64 = 0;
                    let mut cy: i64 = 0;
                    for attr in e.attributes().flatten() {
                        let value: i64 = attr
                            .normalized_value(OOXML_XML_VERSION)
                            .ok()
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                        match attr.key.local_name().as_ref() {
                            b"cx" => cx = value,
                            b"cy" => cy = value,
                            _ => {}
                        }
                    }
                    ext_emu = Some((cx, cy));
                }
                if in_anchor && local.as_ref() == b"pos" && !in_pic {
                    (from.col_off, from.row_off) = absolute_anchor_pos(e);
                    from.absolute = true;
                }
                if in_anchor
                    && local.as_ref() == b"cNvPr"
                    && let Some(hidden) =
                        named_object(in_group_names, &mut hidden_groups, &mut hidden_object)
                {
                    *hidden = names_hidden_object(e);
                }
                if in_pic
                    && !(hidden_object || hidden_groups.contains(&true))
                    && local.as_ref() == b"blip"
                    && let Some(rid) = blip_embed_rid(e)
                {
                    blip_rid = Some(rid);
                    crop = None;
                }
                if in_pic
                    && !(hidden_object || hidden_groups.contains(&true))
                    && local.as_ref() == b"srcRect"
                {
                    crop = crate::parser::pptx::shapes::parse_src_rect(e);
                }
                // Excel honours the transparency an `<a:alphaModFix>` declares
                // by drawing the picture through a soft mask (issue #1103).
                if in_blip
                    && ext_lst_depth == 0
                    && local.as_ref() == b"alphaModFix"
                    && let Some(alpha) = crate::parser::drawingml::parse_alpha_mod_fix(e)
                {
                    blip_alpha = Some(alpha);
                }
                if clr_slot.is_some() {
                    read_clr_change_color(e, clr_slot, &mut clr_from, &mut clr_to);
                }
            }
            Ok(quick_xml::events::Event::Text(ref t)) => {
                if let (Some(is_from), Some(field)) = (corner_target, current_field)
                    && let Ok(text) = t.xml_content(OOXML_XML_VERSION)
                    && let Ok(number) = text.trim().parse::<i64>()
                {
                    let corner: &mut Corner = if is_from {
                        &mut from
                    } else {
                        to.as_mut().expect("to corner initialized on <to>")
                    };
                    match field {
                        "col" => corner.col = number as u32,
                        "colOff" => corner.col_off = number,
                        "row" => corner.row = number as u32,
                        "rowOff" => corner.row_off = number,
                        _ => {}
                    }
                }
            }
            Ok(quick_xml::events::Event::End(ref e)) => match e.local_name().as_ref() {
                b"twoCellAnchor" | b"oneCellAnchor" | b"absoluteAnchor" => {
                    if in_pic && let Some(rid) = blip_rid.take() {
                        result.push((
                            ImageAnchorGeometry {
                                from_row: from.row,
                                from_col: from.col,
                                from_col_off_emu: from.col_off,
                                from_row_off_emu: from.row_off,
                                absolute: from.absolute,
                                to: to.map(|c| (c.col, c.col_off, c.row, c.row_off)),
                                ext_emu,
                            },
                            PictureBlip {
                                rid,
                                alpha: blip_alpha.take(),
                                color_change: color_change.take(),
                                turn,
                                web_extension,
                                crop: crop.take(),
                            },
                        ));
                    }
                    in_anchor = false;
                    in_pic = false;
                    corner_target = None;
                }
                b"grpSp" => {
                    hidden_groups.pop();
                }
                b"nvGrpSpPr" => in_group_names = false,
                b"blip" => in_blip = false,
                b"clrFrom" | b"clrTo" => clr_slot = None,
                b"clrChange" if in_blip => {
                    if let (Some(from), Some((to, to_alpha))) = (clr_from.take(), clr_to.take()) {
                        color_change =
                            Some(crate::parser::drawingml::ImageColorChange { from, to, to_alpha });
                    }
                }
                b"extLst" if ext_lst_depth > 0 => ext_lst_depth -= 1,
                b"from" | b"to" => corner_target = None,
                b"col" | b"colOff" | b"row" | b"rowOff" => current_field = None,
                _ => {}
            },
            Ok(quick_xml::events::Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    result
}

// ── Drawing text boxes ──────────────────────────────────────────────────

/// The renderer's mark for a line broken inside a paragraph.
const SOFT_LINE_BREAK: char = '\u{000B}';

/// A text-box shape from a worksheet drawing, in raw drawing coordinates.
#[derive(Clone)]
pub(super) struct RawTextBoxAnchor {
    pub(super) geometry: ImageAnchorGeometry,
    pub(super) paragraphs: Vec<crate::ir::Paragraph>,
    pub(super) fill: Option<crate::ir::Color>,
    pub(super) border: Option<crate::ir::BorderSide>,
    pub(super) vertical_center: bool,
    /// The shape's `a:bodyPr`, its insets those within the text rectangle;
    /// `None` for a legacy control's label or a diagram's piece.
    pub(super) body: Option<crate::ir::SheetTextBody>,
    /// The preset outline, rotation and flips of a shape that is not a
    /// plain upright rectangle; `None` draws the box (issue #2580).
    pub(super) shape_geometry: Option<ShapeGeometry>,
    /// The part of the anchor's box the shape takes, as fractions
    /// `(x, y, width, height)`, for a shape inside a group; `None` for the
    /// whole box.
    pub(super) frame: Option<(f64, f64, f64, f64)>,
    /// The label of a legacy (VML) form control: Excel keeps its anchor's
    /// offsets inside their cells, and starts the label this many points in,
    /// after a check box's or option button's mark.
    pub(super) control_label_inset_pt: Option<f64>,
    /// A piece of a SmartArt diagram's cached drawing, placed in the
    /// diagram frame that `geometry` anchors.
    pub(super) diagram: Option<DiagramPart>,
    /// The text turned a quarter by `a:bodyPr vert` (90 clockwise, -90
    /// anticlockwise), within the upright box.
    pub(super) text_rotation_deg: Option<f64>,
    /// The VML shape number of the legacy form control this box stands for
    /// (a drawing twin's `a14:compatExt spid`, or the VML label's own).
    pub(super) control_spid: Option<String>,
}

/// How far inside a `width` by `height` shape its text rectangle lies, at
/// the sides and above and below: past an ellipse's bulge or a rounded
/// rectangle's corners, as their preset definitions state. The body's own
/// insets apply within it. Other outlines keep the whole box.
pub(super) fn text_rectangle_inset(
    geometry: &ShapeGeometry,
    width: f64,
    height: f64,
) -> (f64, f64) {
    // 1 - cos(45 degrees): how deep a quarter arc cuts at its middle.
    let arc_depth: f64 = 1.0 - std::f64::consts::FRAC_1_SQRT_2;
    match geometry.preset.as_str() {
        "ellipse" => (width / 2.0 * arc_depth, height / 2.0 * arc_depth),
        "roundRect" => {
            let corner = geometry.adjust.first().copied().unwrap_or(16_667.0);
            let radius = width.min(height) * corner.clamp(0.0, 50_000.0) / 100_000.0;
            (radius * arc_depth, radius * arc_depth)
        }
        _ => (0.0, 0.0),
    }
}

/// A piece of a SmartArt diagram's cached drawing: its box within the
/// cache, and the size the cache was drawn for, in points. Excel fits the
/// diagram to its frame: scaled alike both ways, text included, and centred.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct DiagramPart {
    pub(super) cache_width: f64,
    pub(super) cache_height: f64,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) width: f64,
    pub(super) height: f64,
}

impl DiagramPart {
    /// The piece's box `(x, y, width, height)` in a frame at `frame`, and the
    /// scale the diagram is drawn at.
    pub(super) fn place(&self, frame: (f64, f64, f64, f64)) -> ((f64, f64, f64, f64), f64) {
        let (frame_x, frame_y, frame_w, frame_h) = frame;
        let scale = if self.cache_width > 0.0 && self.cache_height > 0.0 {
            (frame_w / self.cache_width).min(frame_h / self.cache_height)
        } else {
            1.0
        };
        let left = frame_x + (frame_w - self.cache_width * scale) / 2.0;
        let top = frame_y + (frame_h - self.cache_height * scale) / 2.0;
        (
            (
                left + self.x * scale,
                top + self.y * scale,
                self.width * scale,
                self.height * scale,
            ),
            scale,
        )
    }
}

/// A worksheet shape's `a:prstGeom` and `a:xfrm` transform.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ShapeGeometry {
    pub(super) preset: String,
    pub(super) adjust: Vec<f64>,
    pub(super) rotation_deg: f64,
    pub(super) flip_h: bool,
    pub(super) flip_v: bool,
}

/// An `a:xfrm` frame in EMU: a group's own `off`/`ext` and the child
/// coordinate space (`chOff`/`chExt`) its shapes are placed in.
#[derive(Debug, Clone, Copy, Default)]
struct GroupFrame {
    hidden: bool,
    off: (i64, i64),
    ext: (i64, i64),
    child_off: (i64, i64),
    child_ext: (i64, i64),
}

/// `a:xfrm`'s rotation in degrees (clockwise) and its flips.
fn xfrm_rotation_and_flips(e: &quick_xml::events::BytesStart) -> (f64, bool, bool) {
    let rotation: f64 = xml_util::get_attr_str(e, b"rot")
        .and_then(|value| value.parse::<f64>().ok())
        .map_or(0.0, |rot| rot / 60_000.0);
    let flag = |name: &[u8]| {
        xml_util::get_attr_str(e, name).is_some_and(|value| value == "1" || value == "true")
    };
    (rotation, flag(b"flipH"), flag(b"flipV"))
}

/// The `(x, y)` or `(cx, cy)` pair of an `a:off`, `a:ext`, `a:chOff` or
/// `a:chExt` element.
fn emu_pair(e: &quick_xml::events::BytesStart, local: &[u8]) -> (i64, i64) {
    let (first, second): (&[u8], &[u8]) = if matches!(local, b"ext" | b"chExt") {
        (b"cx", b"cy")
    } else {
        (b"x", b"y")
    };
    let read = |name: &[u8]| {
        xml_util::get_attr_str(e, name)
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(0)
    };
    (read(first), read(second))
}

/// Where a grouped shape sits in its anchor's box, as fractions of it: its
/// frame mapped through each enclosing group's child space, innermost
/// first, onto the outermost group's frame, which the anchor spans. `None`
/// for a shape in no group, or a group frame too degenerate to map.
fn group_relative_frame(groups: &[GroupFrame], shape: &GroupFrame) -> Option<(f64, f64, f64, f64)> {
    let outermost: &GroupFrame = groups.first()?;
    let (mut x, mut y) = (shape.off.0 as f64, shape.off.1 as f64);
    let (mut cx, mut cy) = (shape.ext.0 as f64, shape.ext.1 as f64);
    for group in groups.iter().rev() {
        if group.child_ext.0 <= 0 || group.child_ext.1 <= 0 {
            return None;
        }
        let sx: f64 = group.ext.0 as f64 / group.child_ext.0 as f64;
        let sy: f64 = group.ext.1 as f64 / group.child_ext.1 as f64;
        x = group.off.0 as f64 + (x - group.child_off.0 as f64) * sx;
        y = group.off.1 as f64 + (y - group.child_off.1 as f64) * sy;
        cx *= sx;
        cy *= sy;
    }
    let (width, height) = (outermost.ext.0 as f64, outermost.ext.1 as f64);
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    Some((
        (x - outermost.off.0 as f64) / width,
        (y - outermost.off.1 as f64) / height,
        cx / width,
        cy / height,
    ))
}

/// Extract anchored text boxes per sheet from worksheet drawings.
pub(super) fn extract_text_boxes_with_anchors(
    data: &[u8],
) -> HashMap<String, Vec<RawTextBoxAnchor>> {
    let Ok(mut archive) = crate::parser::open_zip(data) else {
        return HashMap::new();
    };

    let workbook_xml = read_zip_entry_string(&mut archive, "xl/workbook.xml");
    let sheet_rids = parse_workbook_sheet_rids(&workbook_xml);
    let workbook_rels_xml = read_zip_entry_string(&mut archive, "xl/_rels/workbook.xml.rels");
    let rid_to_target = parse_rels_targets(&workbook_rels_xml);
    let (theme_colors, theme_fonts, theme_line_styles) =
        workbook_theme(&mut archive, &workbook_rels_xml);
    let theme_xml = smartart::workbook_theme_xml(&mut archive, &workbook_rels_xml);

    let mut result: HashMap<String, Vec<RawTextBoxAnchor>> = HashMap::new();

    for (sheet_name, sheet_rid) in &sheet_rids {
        let Some(sheet_target) = rid_to_target.get(sheet_rid) else {
            continue;
        };
        let sheet_dir: String = sheet_part_dir(sheet_target);
        let sheet_xml = read_zip_entry_string(&mut archive, &sheet_part_path(sheet_target));
        let sheet_rels_xml = read_zip_entry_string(&mut archive, &sheet_rels_path(sheet_target));
        if sheet_rels_xml.is_empty() {
            continue;
        }

        for drawing_target in &sheet_drawing_targets(&sheet_xml, &sheet_rels_xml) {
            let drawing_path = resolve_relative_xl_path(&sheet_dir, drawing_target);
            let drawing_xml = read_drawing_part(&mut archive, &drawing_path);
            if drawing_xml.is_empty() {
                continue;
            }
            let mut boxes = parse_drawing_text_boxes_with_theme_lines(
                &drawing_xml,
                &theme_colors,
                &theme_fonts,
                &theme_line_styles,
            );
            objects::drop_ole_object_twins(&sheet_xml, &mut boxes);
            if !boxes.is_empty() {
                result.entry(sheet_name.clone()).or_default().extend(boxes);
            }
            let diagram_text =
                smartart::drawing_smartart(&mut archive, &drawing_path, &drawing_xml, &theme_xml)
                    .text_boxes;
            if !diagram_text.is_empty() {
                result
                    .entry(sheet_name.clone())
                    .or_default()
                    .extend(diagram_text);
            }
        }

        // Legacy form controls whose label only the VML part holds, and
        // the check boxes' and option buttons' labels, which Excel prints
        // from the control itself whatever their drawing twin says.
        let labels = objects::vml_control_label_text_boxes(
            &mut archive,
            &sheet_xml,
            &sheet_rels_xml,
            &sheet_dir,
        );
        if !labels.is_empty() {
            let boxes = result.entry(sheet_name.clone()).or_default();
            boxes.retain(|text_box| {
                text_box.control_spid.as_ref().is_none_or(|spid| {
                    !labels
                        .iter()
                        .any(|label| label.control_spid.as_ref() == Some(spid))
                })
            });
            boxes.extend(labels);
        }
    }

    result
}

/// Spreadsheets have no `<clrMap>` part; background/text scheme names map
/// onto the light/dark theme slots directly.
fn xlsx_scheme_aliases() -> HashMap<String, String> {
    [
        ("bg1", "lt1"),
        ("tx1", "dk1"),
        ("bg2", "lt2"),
        ("tx2", "dk2"),
    ]
    .into_iter()
    .map(|(from, to)| (from.to_string(), to.to_string()))
    .collect()
}

/// Historical fallback for workbooks without a readable theme part: light
/// slots render white, dark slots black, everything else is dropped.
fn legacy_scheme_fallback(val: &str) -> Option<crate::ir::Color> {
    use crate::ir::Color;
    match val {
        "lt1" | "bg1" | "lt2" | "bg2" => Some(Color::new(0xFF, 0xFF, 0xFF)),
        "dk1" | "tx1" | "dk2" | "tx2" => Some(Color::new(0, 0, 0)),
        _ => None,
    }
}

/// Resolve a parsed drawing color, falling back to the legacy light/dark
/// mapping for scheme colors the theme could not resolve.
pub(in crate::parser) fn resolved_or_legacy(
    parsed: Option<crate::ir::Color>,
    element_name: &[u8],
    e: &quick_xml::events::BytesStart<'_>,
) -> Option<crate::ir::Color> {
    parsed.or_else(|| {
        if element_name == b"schemeClr" {
            crate::parser::xml_util::get_attr_str(e, b"val")
                .and_then(|val| legacy_scheme_fallback(&val))
        } else {
            None
        }
    })
}

/// Apply an `<a:rPr>` element's size and emphasis attributes to a run
/// style. Called from both the `Start` and `Empty` arms of the drawing
/// reader: Excel writes shape-label run properties as a self-closing
/// element, which quick-xml reports as `Empty`, and reading them on `Start`
/// alone dropped every attribute (issue #466).
pub(in crate::parser) fn apply_run_properties(
    style: &mut crate::ir::TextStyle,
    element: &quick_xml::events::BytesStart<'_>,
) {
    for attr in element.attributes().flatten() {
        match attr.key.local_name().as_ref() {
            b"sz" => {
                if let Ok(value) = attr.normalized_value(OOXML_XML_VERSION)
                    && let Ok(hundredths_pt) = value.parse::<f64>()
                {
                    style.font_size = Some(hundredths_pt / 100.0);
                }
            }
            b"b" if attr.normalized_value(OOXML_XML_VERSION).ok().as_deref() == Some("1") => {
                style.bold = Some(true);
            }
            b"i" if attr.normalized_value(OOXML_XML_VERSION).ok().as_deref() == Some("1") => {
                style.italic = Some(true);
            }
            _ => {}
        }
    }
}

/// Parse `<xdr:sp>` text boxes from a worksheet drawing, resolving scheme
/// colors against the workbook theme palette and run typefaces against its
/// font scheme.
#[cfg(test)]
pub(super) fn parse_drawing_text_boxes(
    xml: &str,
    theme_colors: &HashMap<String, crate::ir::Color>,
    theme_fonts: &ThemeFontScheme,
) -> Vec<RawTextBoxAnchor> {
    parse_drawing_text_boxes_with_theme_lines(xml, theme_colors, theme_fonts, &[])
}

/// End the line at an `a:br`.
fn push_line_break(paragraph: &mut crate::ir::Paragraph, style: crate::ir::TextStyle) {
    paragraph.runs.push(crate::ir::Run {
        text: SOFT_LINE_BREAK.to_string(),
        style,
        href: None,
        footnote: None,
        inline_box: None,
    });
}

/// Size a paragraph without text by its `a:endParaRPr`.
fn mark_paragraph_end(
    paragraph: &mut Option<crate::ir::Paragraph>,
    style: &crate::ir::TextStyle,
    theme_fonts: &ThemeFontScheme,
) {
    if let Some(paragraph) = paragraph.as_mut()
        && paragraph.runs.is_empty()
    {
        let mut style = style.clone();
        if style.font_family.is_none() {
            style.font_family = theme_fonts.minor_latin.clone();
        }
        paragraph.style.paragraph_mark_text_style = Some(Box::new(style));
    }
}

/// What `a:bodyPr` says of a shape's text: how it is seated, whether it is
/// centred down the box, its quarter turn, and whether it stays upright.
fn body_properties(
    element: &quick_xml::events::BytesStart<'_>,
) -> (crate::ir::SheetTextBody, bool, Option<f64>, bool) {
    let attribute = |name: &[u8]| xml_util::get_attr_str(element, name);
    let anchor = attribute(b"anchor");
    let mut body = crate::ir::SheetTextBody {
        seats_at_bottom: anchor.as_deref() == Some("b"),
        keeps_lines_whole: attribute(b"wrap").as_deref() == Some("none"),
        drops_lines_past_bottom: attribute(b"vertOverflow").as_deref() == Some("clip"),
        ..Default::default()
    };
    for (name, inset) in [
        (b"lIns", &mut body.insets.left),
        (b"tIns", &mut body.insets.top),
        (b"rIns", &mut body.insets.right),
        (b"bIns", &mut body.insets.bottom),
    ] {
        if let Some(emu) = attribute(name)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|emu| emu.is_finite())
        {
            *inset = emu / 12_700.0;
        }
    }
    let text_rotation_deg = match attribute(b"vert").as_deref() {
        Some("vert" | "eaVert") => Some(90.0),
        Some("vert270") => Some(-90.0),
        _ => None,
    };
    let upright = attribute(b"upright").is_some_and(|value| value == "1" || value == "true");
    (
        body,
        anchor.as_deref() == Some("ctr"),
        text_rotation_deg,
        upright,
    )
}

/// A shape anchored in a chart's own drawing part: the paint its properties
/// or its style give it, and its outline.
pub(in crate::parser) struct ChartDrawingShape {
    pub(in crate::parser) fill: Option<crate::ir::Color>,
    pub(in crate::parser) border: Option<crate::ir::BorderSide>,
    pub(in crate::parser) outline: Option<crate::ir::ChartUserShapeOutline>,
}

/// Read the one shape within a chart drawing's anchor, whose contents are
/// `anchored`, as a worksheet drawing's is read.
pub(in crate::parser) fn parse_chart_drawing_shape(
    anchored: &str,
    theme_colors: &HashMap<String, crate::ir::Color>,
    theme_fonts: &ThemeFontScheme,
    theme_line_styles: &[crate::parser::pptx::ThemeLineStyle],
) -> Option<ChartDrawingShape> {
    let xml: String = format!("<twoCellAnchor>{anchored}</twoCellAnchor>");
    let mut shapes: Vec<RawTextBoxAnchor> = parse_drawing_text_boxes_with_theme_lines(
        &xml,
        theme_colors,
        theme_fonts,
        theme_line_styles,
    );
    // The shapes of a group share the anchor's box, which is not read.
    let shape: RawTextBoxAnchor = shapes.pop().filter(|_| shapes.is_empty())?;
    Some(ChartDrawingShape {
        fill: shape.fill,
        border: shape.border,
        outline: shape
            .shape_geometry
            .map(|geometry| crate::ir::ChartUserShapeOutline {
                preset: geometry.preset,
                adjust: geometry.adjust,
                rotation_deg: geometry.rotation_deg,
                flip_h: geometry.flip_h,
                flip_v: geometry.flip_v,
            }),
    })
}

/// The picture within a chart drawing's anchor: its relationship and turn.
pub(in crate::parser) fn chart_drawing_picture(anchored: &str) -> Option<(String, f64)> {
    let xml: String = format!("<twoCellAnchor>{anchored}</twoCellAnchor>");
    let (_, blip) = parse_drawing_image_anchors(&xml).pop()?;
    Some((blip.rid, blip.turn.rotation_deg))
}

fn parse_drawing_text_boxes_with_theme_lines(
    xml: &str,
    theme_colors: &HashMap<String, crate::ir::Color>,
    theme_fonts: &ThemeFontScheme,
    theme_line_styles: &[crate::parser::pptx::ThemeLineStyle],
) -> Vec<RawTextBoxAnchor> {
    use crate::ir::{
        BorderLineStyle, BorderSide, LineJoin, Paragraph, ParagraphStyle, Run, TextStyle,
    };
    use crate::parser::drawingml::{self, SchemeColors};

    let aliases = xlsx_scheme_aliases();
    let scheme = SchemeColors {
        colors: theme_colors,
        aliases: &aliases,
    };

    #[derive(Default, Clone, Copy)]
    struct Corner {
        col: u32,
        col_off: i64,
        row: u32,
        row_off: i64,
        absolute: bool,
    }

    let mut result: Vec<RawTextBoxAnchor> = Vec::new();
    let mut reader = quick_xml::Reader::from_str(xml);

    let mut in_anchor = false;
    let mut in_sp = false;
    let mut in_tx_body = false;
    let mut in_sp_fill = false;
    let mut in_line = false;
    let mut corner_target: Option<bool> = None;
    let mut current_field: Option<&'static str> = None;
    let mut from = Corner::default();
    let mut to: Option<Corner> = None;
    let mut ext_emu: Option<(i64, i64)> = None;

    let mut paragraphs: Vec<Paragraph> = Vec::new();
    let mut current_para: Option<Paragraph> = None;
    let mut current_style = TextStyle::default();
    let mut in_run = false;
    // Whether the run's colour is its own rather than the style's.
    let mut states_run_color = false;
    // `a:br` holding its own `a:rPr`.
    let mut in_break = false;
    let mut in_text = false;
    let mut in_end_properties = false;
    // `xdr:style`'s `a:fontRef` colour: the text's own default.
    let mut in_font_reference = false;
    let mut style_text_color: Option<crate::ir::Color> = None;
    let mut fill: Option<crate::ir::Color> = None;
    let mut border_color: Option<crate::ir::Color> = None;
    let mut border_width: f64 = 0.75;
    let mut border_cap: Option<LineCap> = None;
    let mut border_join: Option<LineJoin> = None;
    let mut line_reference_index: Option<usize> = None;
    // The shape's own `a:spPr` fill and `a:ln` fill, when it states one
    // (`a:noFill` included): only without them does `xdr:style` stand in.
    let mut states_shape_fill = false;
    let mut line_states_no_fill = false;
    let mut line_states_width = false;
    let mut in_fill_reference = false;
    let mut in_line_reference = false;
    let mut style_fill: Option<crate::ir::Color> = None;
    let mut style_line_color: Option<crate::ir::Color> = None;
    let mut vertical_center = false;
    let mut body = crate::ir::SheetTextBody::default();
    // `a:bodyPr vert`: text turned a quarter clockwise (`vert`, `eaVert`)
    // or anticlockwise (`vert270`).
    let mut text_rotation_deg: Option<f64> = None;
    // `a:bodyPr upright`: the text stays upright while the shape turns.
    let mut upright = false;
    // The shape's own geometry: `a:prstGeom`, its adjust values, and
    // `a:xfrm`'s rotation, flips and frame (issue #2580).
    let mut preset: Option<String> = None;
    let mut adjust: Vec<f64> = Vec::new();
    let mut in_preset = false;
    let mut rotation_deg: f64 = 0.0;
    let mut flip_h = false;
    let mut flip_v = false;
    let mut in_sp_xfrm = false;
    let mut sp_frame = GroupFrame::default();
    // The `xdr:grpSp`s around the shape, outermost first, each mapping its
    // children's coordinates onto its own frame.
    let mut groups: Vec<GroupFrame> = Vec::new();
    let mut in_group_xfrm = false;
    let mut in_group_properties = false;
    // `cNvPr hidden="1"` on the shape, or on any group around it: Excel
    // does not print it.
    let mut sp_hidden = false;
    // `a14:compatExt`: the shape stands for a legacy form control, which
    // Excel prints though the shape itself is marked hidden.
    let mut sp_control = false;
    // The VML shape number the control twin names (`spid="_x0000_s1025"`).
    let mut sp_control_spid: Option<String> = None;
    let mut hidden_groups: usize = 0;
    let mut in_group_names = false;
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(ref e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"twoCellAnchor" | b"oneCellAnchor" | b"absoluteAnchor" => {
                        in_anchor = true;
                        in_sp = false;
                        from = Corner::default();
                        to = None;
                        ext_emu = None;
                        paragraphs.clear();
                        fill = None;
                        border_color = None;
                        border_width = 0.75;
                        border_cap = None;
                        border_join = None;
                        line_reference_index = None;
                        states_shape_fill = false;
                        line_states_no_fill = false;
                        line_states_width = false;
                        in_fill_reference = false;
                        in_line_reference = false;
                        style_fill = None;
                        style_line_color = None;
                        vertical_center = false;
                        text_rotation_deg = None;
                        upright = false;
                    }
                    b"from" if in_anchor => corner_target = Some(true),
                    b"to" if in_anchor => {
                        corner_target = Some(false);
                        to = Some(Corner::default());
                    }
                    b"col" if corner_target.is_some() => current_field = Some("col"),
                    b"colOff" if corner_target.is_some() => current_field = Some("colOff"),
                    b"row" if corner_target.is_some() => current_field = Some("row"),
                    b"rowOff" if corner_target.is_some() => current_field = Some("rowOff"),
                    b"sp" if in_anchor => {
                        // A group holds several shapes in one anchor; each
                        // starts with no paint, text or geometry of its own.
                        in_sp = true;
                        paragraphs.clear();
                        fill = None;
                        border_color = None;
                        border_width = 0.75;
                        border_cap = None;
                        border_join = None;
                        line_reference_index = None;
                        states_shape_fill = false;
                        line_states_no_fill = false;
                        line_states_width = false;
                        in_fill_reference = false;
                        in_line_reference = false;
                        style_fill = None;
                        style_line_color = None;
                        in_font_reference = false;
                        style_text_color = None;
                        vertical_center = false;
                        body = crate::ir::SheetTextBody::default();
                        text_rotation_deg = None;
                        upright = false;
                        preset = None;
                        adjust.clear();
                        rotation_deg = 0.0;
                        flip_h = false;
                        flip_v = false;
                        sp_frame = GroupFrame::default();
                        sp_hidden = false;
                        sp_control = false;
                        sp_control_spid = None;
                    }
                    b"grpSp" if in_anchor && !in_sp => groups.push(GroupFrame::default()),
                    b"grpSpPr" if in_anchor && !in_sp => in_group_properties = true,
                    b"nvGrpSpPr" if in_anchor && !in_sp => in_group_names = true,
                    b"cNvPr" if in_sp => {
                        sp_hidden = xml_util::get_attr_str(e, b"hidden")
                            .is_some_and(|value| value == "1" || value == "true");
                    }
                    b"cNvPr" if in_group_names => {
                        if xml_util::get_attr_str(e, b"hidden")
                            .is_some_and(|value| value == "1" || value == "true")
                            && let Some(group) = groups.last_mut()
                            && !group.hidden
                        {
                            group.hidden = true;
                            hidden_groups += 1;
                        }
                    }
                    b"xfrm" if in_group_properties => in_group_xfrm = true,
                    b"xfrm" if in_sp && !in_tx_body => {
                        in_sp_xfrm = true;
                        (rotation_deg, flip_h, flip_v) = xfrm_rotation_and_flips(e);
                    }
                    b"prstGeom" if in_sp && !in_tx_body => {
                        in_preset = true;
                        preset = xml_util::get_attr_str(e, b"prst");
                    }
                    b"txBody" if in_sp => in_tx_body = true,
                    b"bodyPr" if in_tx_body => {
                        (body, vertical_center, text_rotation_deg, upright) = body_properties(e);
                    }
                    // Excel sized the shape to its text, so all of it fits.
                    b"spAutoFit" if in_tx_body => body.drops_lines_past_bottom = false,
                    b"solidFill" if in_sp && !in_tx_body && !in_line => {
                        in_sp_fill = true;
                        states_shape_fill = true;
                    }
                    b"gradFill" | b"pattFill" | b"blipFill" if in_sp && !in_tx_body && !in_line => {
                        states_shape_fill = true;
                    }
                    b"fillRef" if in_sp && !in_tx_body => {
                        in_fill_reference = xml_util::get_attr_str(e, b"idx")
                            .and_then(|value| value.parse::<usize>().ok())
                            .is_some_and(|index| index > 0);
                    }
                    b"ln" if in_sp && !in_tx_body => {
                        in_line = true;
                        border_cap = drawingml::line_cap(e).or(border_cap);
                        for attr in e.attributes().flatten() {
                            if attr.key.local_name().as_ref() == b"w"
                                && let Ok(v) = attr.normalized_value(OOXML_XML_VERSION)
                                && let Ok(w) = v.parse::<f64>()
                            {
                                border_width = w / 12_700.0;
                                line_states_width = true;
                            }
                        }
                    }
                    b"lnRef" if in_sp && !in_tx_body => {
                        line_reference_index = xml_util::get_attr_str(e, b"idx")
                            .and_then(|value| value.parse::<usize>().ok())
                            .filter(|index| *index > 0);
                        in_line_reference = line_reference_index.is_some();
                    }
                    b"round" | b"bevel" | b"miter" if in_line => {
                        border_join = crate::parser::pptx::drawingml_line_join(local.as_ref())
                            .or(border_join);
                    }
                    b"p" if in_tx_body => {
                        current_para = Some(Paragraph {
                            // A worksheet text box's paragraphs stack with no
                            // gap of their own unless the body asks for one.
                            // This parser reads no `a:spcBef`/`a:spcAft`, and
                            // leaving the fields unset let the renderer's
                            // default block spacing in on top of the line
                            // height, roughly doubling the pitch (issue #656).
                            style: ParagraphStyle {
                                space_before: Some(0.0),
                                space_after: Some(0.0),
                                ..ParagraphStyle::default()
                            },
                            runs: Vec::new(),
                        });
                    }
                    b"fontRef" if in_sp && !in_tx_body => in_font_reference = true,
                    // A field prints the text it last held.
                    b"r" | b"fld" if current_para.is_some() => {
                        in_run = true;
                        current_style = TextStyle {
                            color: style_text_color,
                            ..TextStyle::default()
                        };
                        states_run_color = false;
                    }
                    b"br" if current_para.is_some() => {
                        in_run = true;
                        in_break = true;
                        current_style = TextStyle::default();
                    }
                    // An empty paragraph's line is as high as its mark.
                    b"pPr" => {
                        if let Some(para) = current_para.as_mut() {
                            read_paragraph_alignment(e, &mut para.style);
                        }
                    }
                    b"endParaRPr" if current_para.is_some() => {
                        in_end_properties = true;
                        current_style = TextStyle::default();
                        apply_run_properties(&mut current_style, e);
                    }
                    b"rPr" if in_run => apply_run_properties(&mut current_style, e),
                    b"t" if in_run => in_text = true,
                    b"srgbClr" | b"schemeClr" => {
                        let parsed =
                            drawingml::parse_color_from_start(&mut reader, e, &scheme).color;
                        let color = resolved_or_legacy(parsed, local.as_ref(), e);
                        if in_run {
                            if !states_run_color {
                                current_style.color = color.or(current_style.color);
                                states_run_color = true;
                            }
                        } else if in_font_reference {
                            style_text_color = style_text_color.or(color);
                        } else if in_line {
                            if border_color.is_none() {
                                border_color = color;
                            }
                        } else if in_fill_reference {
                            style_fill = style_fill.or(color);
                        } else if in_line_reference {
                            style_line_color = style_line_color.or(color);
                        } else if in_sp_fill && fill.is_none() {
                            fill = color;
                        }
                    }
                    _ => {}
                }
            }
            Ok(quick_xml::events::Event::Empty(ref e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"prstGeom" if in_sp && !in_tx_body => {
                        preset = xml_util::get_attr_str(e, b"prst");
                    }
                    b"cNvPr" if in_sp => {
                        sp_hidden = xml_util::get_attr_str(e, b"hidden")
                            .is_some_and(|value| value == "1" || value == "true");
                    }
                    b"cNvPr" if in_group_names => {
                        if xml_util::get_attr_str(e, b"hidden")
                            .is_some_and(|value| value == "1" || value == "true")
                            && let Some(group) = groups.last_mut()
                            && !group.hidden
                        {
                            group.hidden = true;
                            hidden_groups += 1;
                        }
                    }
                    b"compatExt" if in_sp => {
                        sp_control = true;
                        sp_control_spid = xml_util::get_attr_str(e, b"spid")
                            .and_then(|spid| spid.strip_prefix("_x0000_s").map(str::to_string));
                    }
                    b"gd" if in_preset => {
                        if let Some(value) = xml_util::get_attr_str(e, b"fmla")
                            .and_then(|formula| formula.strip_prefix("val ")?.trim().parse().ok())
                        {
                            adjust.push(value);
                        }
                    }
                    b"xfrm" if in_sp && !in_tx_body => {
                        (rotation_deg, flip_h, flip_v) = xfrm_rotation_and_flips(e);
                    }
                    b"off" | b"ext" | b"chOff" | b"chExt" if in_sp_xfrm || in_group_xfrm => {
                        let pair = emu_pair(e, local.as_ref());
                        let frame: &mut GroupFrame = if in_sp_xfrm {
                            &mut sp_frame
                        } else {
                            groups.last_mut().expect("a group frame on grpSp")
                        };
                        match local.as_ref() {
                            b"off" => frame.off = pair,
                            b"ext" => frame.ext = pair,
                            b"chOff" => frame.child_off = pair,
                            _ => frame.child_ext = pair,
                        }
                    }
                    b"noFill" if in_sp && !in_tx_body && in_line => line_states_no_fill = true,
                    b"noFill" if in_sp && !in_tx_body && !in_fill_reference => {
                        states_shape_fill = true;
                    }
                    b"bodyPr" if in_tx_body || in_sp => {
                        (body, vertical_center, text_rotation_deg, upright) = body_properties(e);
                    }
                    b"spAutoFit" if in_tx_body => body.drops_lines_past_bottom = false,
                    b"br" if let Some(para) = current_para.as_mut() => {
                        let style = para.runs.last().map(|run| run.style.clone());
                        push_line_break(para, style.unwrap_or_default());
                    }
                    b"endParaRPr" if current_para.is_some() => {
                        current_style = TextStyle::default();
                        apply_run_properties(&mut current_style, e);
                        mark_paragraph_end(&mut current_para, &current_style, theme_fonts);
                    }
                    b"latin" if in_run || in_end_properties => {
                        if let Some(typeface) = xml_util::get_attr_str(e, b"typeface")
                            && let Some(family) = theme_fonts.resolve_typeface(&typeface)
                        {
                            current_style.font_family = Some(family);
                        }
                    }
                    b"rPr" if in_run => apply_run_properties(&mut current_style, e),
                    b"ln" if in_sp && !in_tx_body => {
                        border_cap = drawingml::line_cap(e).or(border_cap);
                        if let Some(width) = xml_util::get_attr_str(e, b"w")
                            && let Ok(emu) = width.parse::<f64>()
                        {
                            border_width = emu / 12_700.0;
                            line_states_width = true;
                        }
                    }
                    b"lnRef" if in_sp && !in_tx_body => {
                        line_reference_index = xml_util::get_attr_str(e, b"idx")
                            .and_then(|value| value.parse::<usize>().ok())
                            .filter(|index| *index > 0);
                    }
                    b"round" | b"bevel" | b"miter" if in_line => {
                        border_join = crate::parser::pptx::drawingml_line_join(local.as_ref())
                            .or(border_join);
                    }
                    b"pPr" => {
                        if let Some(para) = current_para.as_mut() {
                            read_paragraph_alignment(e, &mut para.style);
                        }
                    }
                    b"srgbClr" | b"schemeClr" => {
                        let parsed = drawingml::parse_color_from_empty(e, &scheme).color;
                        let color = resolved_or_legacy(parsed, local.as_ref(), e);
                        if in_run {
                            if !states_run_color {
                                current_style.color = color.or(current_style.color);
                                states_run_color = true;
                            }
                        } else if in_font_reference {
                            style_text_color = style_text_color.or(color);
                        } else if in_line {
                            if border_color.is_none() {
                                border_color = color;
                            }
                        } else if in_fill_reference {
                            style_fill = style_fill.or(color);
                        } else if in_line_reference {
                            style_line_color = style_line_color.or(color);
                        } else if in_sp_fill && fill.is_none() {
                            fill = color;
                        }
                    }
                    b"pos" if in_anchor && !in_sp => {
                        (from.col_off, from.row_off) = absolute_anchor_pos(e);
                        from.absolute = true;
                    }
                    b"ext" if in_anchor && !in_sp && !in_group_xfrm && to.is_none() => {
                        let mut cx: i64 = 0;
                        let mut cy: i64 = 0;
                        for attr in e.attributes().flatten() {
                            let value: i64 = attr
                                .normalized_value(OOXML_XML_VERSION)
                                .ok()
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(0);
                            match attr.key.local_name().as_ref() {
                                b"cx" => cx = value,
                                b"cy" => cy = value,
                                _ => {}
                            }
                        }
                        ext_emu = Some((cx, cy));
                    }
                    _ => {}
                }
            }
            Ok(quick_xml::events::Event::Text(ref t)) => {
                if in_text && let Ok(text) = t.xml_content(OOXML_XML_VERSION) {
                    if let Some(para) = current_para.as_mut() {
                        let mut style = current_style.clone();
                        // An `<a:rPr>` without `<a:latin>` - how Excel writes
                        // plain shape labels - resolves to the theme's minor
                        // Latin font in DrawingML, not to a renderer default
                        // (issue #461).
                        if style.font_family.is_none() {
                            style.font_family = theme_fonts.minor_latin.clone();
                        }
                        para.runs.push(Run {
                            text: text.to_string(),
                            style,
                            href: None,
                            footnote: None,
                            inline_box: None,
                        });
                    }
                } else if let (Some(is_from), Some(field)) = (corner_target, current_field)
                    && let Ok(text) = t.xml_content(OOXML_XML_VERSION)
                    && let Ok(number) = text.trim().parse::<i64>()
                {
                    let corner: &mut Corner = if is_from {
                        &mut from
                    } else {
                        to.as_mut().expect("to corner initialized on <to>")
                    };
                    match field {
                        "col" => corner.col = number as u32,
                        "colOff" => corner.col_off = number,
                        "row" => corner.row = number as u32,
                        "rowOff" => corner.row_off = number,
                        _ => {}
                    }
                }
            }
            Ok(quick_xml::events::Event::End(ref e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"sp" if in_sp => {
                        let geometric: bool = preset
                            .as_deref()
                            .is_some_and(|preset| preset != "rect" && !is_line_preset(preset))
                            || rotation_deg != 0.0;
                        // A shape that states no fill or line of its own
                        // takes them from its `xdr:style` references, as
                        // Excel draws a shape inserted with the default
                        // style: `a:fillRef`'s colour, and `a:lnRef`'s at
                        // the theme line's width.
                        if !states_shape_fill {
                            fill = fill.or(style_fill);
                        }
                        if border_color.is_none() && !line_states_no_fill {
                            border_color = style_line_color;
                            if !line_states_width
                                && let Some(style) = line_reference_index
                                    .and_then(|index| index.checked_sub(1))
                                    .and_then(|index| theme_line_styles.get(index))
                                && style.width_emu > 0
                            {
                                border_width = style.width_emu as f64 / 12_700.0;
                            }
                        }
                        // A shape with no text still prints its paint; a
                        // straight line is the line parser's.
                        let paints: bool = !preset.as_deref().is_some_and(is_line_preset)
                            && (fill.is_some() || border_color.is_some());
                        let hidden: bool = (sp_hidden && !sp_control) || hidden_groups > 0;
                        if !hidden && (!paragraphs.is_empty() || paints) {
                            result.push(RawTextBoxAnchor {
                                geometry: ImageAnchorGeometry {
                                    from_row: from.row,
                                    from_col: from.col,
                                    from_col_off_emu: from.col_off,
                                    from_row_off_emu: from.row_off,
                                    absolute: from.absolute,
                                    to: to.map(|c| (c.col, c.col_off, c.row, c.row_off)),
                                    ext_emu,
                                },
                                paragraphs: std::mem::take(&mut paragraphs),
                                fill,
                                border: border_color.map(|color| BorderSide {
                                    width: border_width,
                                    color,
                                    style: BorderLineStyle::Solid,
                                    join: border_join
                                        .or_else(|| {
                                            line_reference_index
                                                .and_then(|index| index.checked_sub(1))
                                                .and_then(|index| theme_line_styles.get(index))
                                                .and_then(|style| style.join)
                                        })
                                        .unwrap_or(LineJoin::Round),
                                    cap: border_cap
                                        .or_else(|| {
                                            line_reference_index
                                                .and_then(|index| index.checked_sub(1))
                                                .and_then(|index| theme_line_styles.get(index))
                                                .and_then(|style| style.cap)
                                        })
                                        .unwrap_or(LineCap::Flat),
                                }),
                                vertical_center,
                                body: Some(body),
                                shape_geometry: geometric.then(|| ShapeGeometry {
                                    preset: preset.clone().unwrap_or_else(|| "rect".to_string()),
                                    adjust: adjust.clone(),
                                    rotation_deg,
                                    flip_h,
                                    flip_v,
                                }),
                                frame: group_relative_frame(&groups, &sp_frame),
                                control_label_inset_pt: None,
                                diagram: None,
                                text_rotation_deg: text_rotation_deg
                                    .or_else(|| upright_counter_turn_deg(upright, rotation_deg)),
                                control_spid: sp_control_spid.clone(),
                            });
                        }
                        in_sp = false;
                    }
                    b"prstGeom" => in_preset = false,
                    b"xfrm" => {
                        in_sp_xfrm = false;
                        in_group_xfrm = false;
                    }
                    b"grpSp" => {
                        if groups.pop().is_some_and(|group| group.hidden) {
                            hidden_groups -= 1;
                        }
                    }
                    b"grpSpPr" => in_group_properties = false,
                    b"nvGrpSpPr" => in_group_names = false,
                    b"twoCellAnchor" | b"oneCellAnchor" | b"absoluteAnchor" => {
                        in_anchor = false;
                        in_sp = false;
                        groups.clear();
                        corner_target = None;
                    }
                    b"from" | b"to" => corner_target = None,
                    b"col" | b"colOff" | b"row" | b"rowOff" => current_field = None,
                    b"txBody" => in_tx_body = false,
                    b"solidFill" => in_sp_fill = false,
                    b"ln" => in_line = false,
                    b"fillRef" => in_fill_reference = false,
                    b"lnRef" => in_line_reference = false,
                    b"p" => {
                        if let Some(para) = current_para.take() {
                            paragraphs.push(para);
                        }
                    }
                    b"br" if in_break => {
                        in_run = false;
                        in_break = false;
                        if let Some(para) = current_para.as_mut() {
                            let mut style = current_style.clone();
                            if style.font_family.is_none() {
                                style.font_family = theme_fonts.minor_latin.clone();
                            }
                            push_line_break(para, style);
                        }
                    }
                    b"r" | b"fld" => in_run = false,
                    b"endParaRPr" if in_end_properties => {
                        in_end_properties = false;
                        mark_paragraph_end(&mut current_para, &current_style, theme_fonts);
                    }
                    b"fontRef" => in_font_reference = false,
                    b"t" => in_text = false,
                    _ => {}
                }
            }
            Ok(quick_xml::events::Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    result
}

// ── Drawing line shapes ─────────────────────────────────────────────────

/// A line-geometry shape from a worksheet drawing, in raw drawing
/// coordinates: an `xdr:cxnSp` connector or an `xdr:sp` whose preset is a
/// line. Its extent comes from the anchor once the sheet's printed grid is
/// known, so only the direction is recorded here (issue #1566).
#[derive(Clone)]
pub(super) struct RawLineAnchor {
    pub(super) geometry: ImageAnchorGeometry,
    pub(super) stroke: crate::ir::BorderSide,
    /// `a:xfrm flipH`: the line runs from the anchor's right edge to its left.
    pub(super) flip_h: bool,
    /// `a:xfrm flipV`: the line runs from the anchor's bottom edge to its top.
    pub(super) flip_v: bool,
    /// A finished shape drawn over the anchor's box instead of the line, for
    /// the outlines of a SmartArt diagram's cached drawing.
    pub(super) shape: Option<crate::ir::Shape>,
    /// Draw `shape` in a square at the left of a legacy form control's box
    /// instead of over the whole box: its mark (check box or option button).
    pub(super) control_mark: Option<ControlMarkPlace>,
    /// A piece of a SmartArt diagram, placed in the frame `geometry` anchors.
    pub(super) diagram: Option<DiagramPart>,
}

/// Where a legacy form control's mark sits in its box: a `size_pt` square
/// `left_pt` in from the box's left edge, centred down the box. Excel keeps
/// the control's anchor offsets inside their cells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ControlMarkPlace {
    pub(super) left_pt: f64,
    pub(super) size_pt: f64,
}

/// Extract anchored line shapes per sheet from worksheet drawings.
pub(super) fn extract_line_shapes_with_anchors(data: &[u8]) -> HashMap<String, Vec<RawLineAnchor>> {
    let Ok(mut archive) = crate::parser::open_zip(data) else {
        return HashMap::new();
    };

    let workbook_xml = read_zip_entry_string(&mut archive, "xl/workbook.xml");
    let sheet_rids = parse_workbook_sheet_rids(&workbook_xml);
    let workbook_rels_xml = read_zip_entry_string(&mut archive, "xl/_rels/workbook.xml.rels");
    let rid_to_target = parse_rels_targets(&workbook_rels_xml);
    let (theme_colors, _theme_fonts, theme_line_styles) =
        workbook_theme(&mut archive, &workbook_rels_xml);
    let theme_xml = smartart::workbook_theme_xml(&mut archive, &workbook_rels_xml);

    let mut result: HashMap<String, Vec<RawLineAnchor>> = HashMap::new();

    for (sheet_name, sheet_rid) in &sheet_rids {
        let Some(sheet_target) = rid_to_target.get(sheet_rid) else {
            continue;
        };
        let sheet_dir: String = sheet_part_dir(sheet_target);
        let sheet_xml = read_zip_entry_string(&mut archive, &sheet_part_path(sheet_target));
        let sheet_rels_xml = read_zip_entry_string(&mut archive, &sheet_rels_path(sheet_target));
        if sheet_rels_xml.is_empty() {
            continue;
        }

        for drawing_target in &sheet_drawing_targets(&sheet_xml, &sheet_rels_xml) {
            let drawing_path = resolve_relative_xl_path(&sheet_dir, drawing_target);
            let drawing_xml = read_drawing_part(&mut archive, &drawing_path);
            if drawing_xml.is_empty() {
                continue;
            }
            let lines = parse_drawing_line_shapes_with_theme_lines(
                &drawing_xml,
                &theme_colors,
                &theme_line_styles,
            );
            if !lines.is_empty() {
                result.entry(sheet_name.clone()).or_default().extend(lines);
            }
            let diagram_shapes =
                smartart::drawing_smartart(&mut archive, &drawing_path, &drawing_xml, &theme_xml)
                    .shapes;
            if !diagram_shapes.is_empty() {
                result
                    .entry(sheet_name.clone())
                    .or_default()
                    .extend(diagram_shapes);
            }
        }
        let marks =
            objects::vml_control_marks(&mut archive, &sheet_xml, &sheet_rels_xml, &sheet_dir);
        if !marks.is_empty() {
            result.entry(sheet_name.clone()).or_default().extend(marks);
        }
    }

    result
}

/// Whether a DrawingML preset geometry is a straight line.
fn is_line_preset(preset: &str) -> bool {
    matches!(preset, "line" | "straightConnector1")
}

/// Parse the line shapes of one worksheet drawing: every `xdr:cxnSp` or
/// `xdr:sp` whose `a:prstGeom` is a straight line and whose outline paints.
///
/// The outline is the shape's own `a:ln`; when that names no fill, the
/// `xdr:style`'s `a:lnRef` colour stands in, as it does for a slide's
/// connector. `a:noFill` inside `a:ln`, a hidden shape (`cNvPr hidden="1"`),
/// and a shape with no colour at all draw nothing. Excel prints the budget
/// workbook's two `a:ln w="12700"` "Chart border" connectors as 0.78pt
/// #D9D9D9 lines on its fitted page (issue #1566).
#[cfg(test)]
pub(super) fn parse_drawing_line_shapes(
    xml: &str,
    theme_colors: &HashMap<String, crate::ir::Color>,
) -> Vec<RawLineAnchor> {
    parse_drawing_line_shapes_with_theme_lines(xml, theme_colors, &[])
}

fn parse_drawing_line_shapes_with_theme_lines(
    xml: &str,
    theme_colors: &HashMap<String, crate::ir::Color>,
    theme_line_styles: &[crate::parser::pptx::ThemeLineStyle],
) -> Vec<RawLineAnchor> {
    use crate::ir::{BorderLineStyle, BorderSide, LineJoin};
    use crate::parser::drawingml::{self, SchemeColors};

    let aliases = xlsx_scheme_aliases();
    let scheme = SchemeColors {
        colors: theme_colors,
        aliases: &aliases,
    };

    #[derive(Default, Clone, Copy)]
    struct Corner {
        col: u32,
        col_off: i64,
        row: u32,
        row_off: i64,
        absolute: bool,
    }

    /// DrawingML's default outline width when `a:ln` names none.
    const DEFAULT_LINE_WIDTH_PT: f64 = 0.75;

    /// What the current anchor's shape has declared so far.
    struct PendingLine {
        is_line_geometry: bool,
        is_hidden: bool,
        flip_h: bool,
        flip_v: bool,
        width_pt: f64,
        /// The `a:ln` fill colour.
        color: Option<crate::ir::Color>,
        /// The `xdr:style`/`a:lnRef` colour, used when `a:ln` names none.
        style_color: Option<crate::ir::Color>,
        cap: Option<LineCap>,
        join: Option<LineJoin>,
        line_reference_index: Option<usize>,
        has_no_fill: bool,
    }

    impl Default for PendingLine {
        fn default() -> Self {
            Self {
                is_line_geometry: false,
                is_hidden: false,
                flip_h: false,
                flip_v: false,
                width_pt: DEFAULT_LINE_WIDTH_PT,
                color: None,
                style_color: None,
                cap: None,
                join: None,
                line_reference_index: None,
                has_no_fill: false,
            }
        }
    }

    fn is_true(value: Option<String>) -> bool {
        value.is_some_and(|value| value == "1" || value == "true")
    }

    let mut result: Vec<RawLineAnchor> = Vec::new();
    let mut reader = quick_xml::Reader::from_str(xml);

    let mut in_anchor = false;
    let mut in_shape = false;
    let mut in_shape_properties = false;
    let mut in_line = false;
    let mut in_style_line_ref = false;
    let mut corner_target: Option<bool> = None;
    let mut current_field: Option<&'static str> = None;
    let mut from = Corner::default();
    let mut to: Option<Corner> = None;
    let mut ext_emu: Option<(i64, i64)> = None;
    let mut pending = PendingLine::default();

    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(ref e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"twoCellAnchor" | b"oneCellAnchor" | b"absoluteAnchor" => {
                        in_anchor = true;
                        in_shape = false;
                        from = Corner::default();
                        to = None;
                        ext_emu = None;
                        pending = PendingLine::default();
                    }
                    b"from" if in_anchor => corner_target = Some(true),
                    b"to" if in_anchor => {
                        corner_target = Some(false);
                        to = Some(Corner::default());
                    }
                    b"col" if corner_target.is_some() => current_field = Some("col"),
                    b"colOff" if corner_target.is_some() => current_field = Some("colOff"),
                    b"row" if corner_target.is_some() => current_field = Some("row"),
                    b"rowOff" if corner_target.is_some() => current_field = Some("rowOff"),
                    b"sp" | b"cxnSp" if in_anchor => in_shape = true,
                    b"cNvPr" if in_shape => {
                        pending.is_hidden = is_true(xml_util::get_attr_str(e, b"hidden"));
                    }
                    b"spPr" if in_shape => in_shape_properties = true,
                    b"xfrm" if in_shape_properties => {
                        pending.flip_h = is_true(xml_util::get_attr_str(e, b"flipH"));
                        pending.flip_v = is_true(xml_util::get_attr_str(e, b"flipV"));
                    }
                    b"prstGeom" if in_shape_properties => {
                        pending.is_line_geometry = xml_util::get_attr_str(e, b"prst")
                            .is_some_and(|preset| is_line_preset(&preset));
                    }
                    b"ln" if in_shape_properties => {
                        in_line = true;
                        pending.cap = drawingml::line_cap(e).or(pending.cap);
                        if let Some(width) = xml_util::get_attr_str(e, b"w")
                            && let Ok(emu) = width.parse::<f64>()
                        {
                            pending.width_pt = emu / 12_700.0;
                        }
                    }
                    b"lnRef" if in_shape && !in_shape_properties => {
                        in_style_line_ref = true;
                        pending.line_reference_index = xml_util::get_attr_str(e, b"idx")
                            .and_then(|value| value.parse::<usize>().ok())
                            .filter(|index| *index > 0);
                    }
                    b"round" | b"bevel" | b"miter" if in_line => {
                        pending.join = crate::parser::pptx::drawingml_line_join(local.as_ref())
                            .or(pending.join);
                    }
                    b"srgbClr" | b"schemeClr" | b"sysClr" if in_line || in_style_line_ref => {
                        let parsed =
                            drawingml::parse_color_from_start(&mut reader, e, &scheme).color;
                        let color = resolved_or_legacy(parsed, local.as_ref(), e);
                        if in_line {
                            if pending.color.is_none() {
                                pending.color = color;
                            }
                        } else if pending.style_color.is_none() {
                            pending.style_color = color;
                        }
                    }
                    _ => {}
                }
            }
            Ok(quick_xml::events::Event::Empty(ref e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"cNvPr" if in_shape => {
                        pending.is_hidden = is_true(xml_util::get_attr_str(e, b"hidden"));
                    }
                    b"xfrm" if in_shape_properties => {
                        pending.flip_h = is_true(xml_util::get_attr_str(e, b"flipH"));
                        pending.flip_v = is_true(xml_util::get_attr_str(e, b"flipV"));
                    }
                    b"prstGeom" if in_shape_properties => {
                        pending.is_line_geometry = xml_util::get_attr_str(e, b"prst")
                            .is_some_and(|preset| is_line_preset(&preset));
                    }
                    b"ln" if in_shape_properties => {
                        // An empty `<a:ln/>` still carries a width; its colour
                        // falls to the style reference.
                        if let Some(width) = xml_util::get_attr_str(e, b"w")
                            && let Ok(emu) = width.parse::<f64>()
                        {
                            pending.width_pt = emu / 12_700.0;
                        }
                        pending.cap = drawingml::line_cap(e).or(pending.cap);
                    }
                    b"lnRef" if in_shape && !in_shape_properties => {
                        pending.line_reference_index = xml_util::get_attr_str(e, b"idx")
                            .and_then(|value| value.parse::<usize>().ok())
                            .filter(|index| *index > 0);
                    }
                    b"round" | b"bevel" | b"miter" if in_line => {
                        pending.join = crate::parser::pptx::drawingml_line_join(local.as_ref())
                            .or(pending.join);
                    }
                    b"noFill" if in_line => pending.has_no_fill = true,
                    b"srgbClr" | b"schemeClr" | b"sysClr" if in_line || in_style_line_ref => {
                        let parsed = drawingml::parse_color_from_empty(e, &scheme).color;
                        let color = resolved_or_legacy(parsed, local.as_ref(), e);
                        if in_line {
                            if pending.color.is_none() {
                                pending.color = color;
                            }
                        } else if pending.style_color.is_none() {
                            pending.style_color = color;
                        }
                    }
                    b"pos" if in_anchor && !in_shape => {
                        (from.col_off, from.row_off) = absolute_anchor_pos(e);
                        from.absolute = true;
                    }
                    b"ext" if in_anchor && !in_shape && to.is_none() => {
                        let mut cx: i64 = 0;
                        let mut cy: i64 = 0;
                        for attr in e.attributes().flatten() {
                            let value: i64 = attr
                                .normalized_value(OOXML_XML_VERSION)
                                .ok()
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(0);
                            match attr.key.local_name().as_ref() {
                                b"cx" => cx = value,
                                b"cy" => cy = value,
                                _ => {}
                            }
                        }
                        ext_emu = Some((cx, cy));
                    }
                    _ => {}
                }
            }
            Ok(quick_xml::events::Event::Text(ref t)) => {
                if let (Some(is_from), Some(field)) = (corner_target, current_field)
                    && let Ok(text) = t.xml_content(OOXML_XML_VERSION)
                    && let Ok(number) = text.trim().parse::<i64>()
                {
                    let corner: &mut Corner = if is_from {
                        &mut from
                    } else {
                        to.as_mut().expect("to corner initialized on <to>")
                    };
                    match field {
                        "col" => corner.col = number as u32,
                        "colOff" => corner.col_off = number,
                        "row" => corner.row = number as u32,
                        "rowOff" => corner.row_off = number,
                        _ => {}
                    }
                }
            }
            Ok(quick_xml::events::Event::End(ref e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"twoCellAnchor" | b"oneCellAnchor" | b"absoluteAnchor" => {
                        let color: Option<crate::ir::Color> = if pending.has_no_fill {
                            None
                        } else {
                            pending.color.or(pending.style_color)
                        };
                        if in_shape
                            && pending.is_line_geometry
                            && !pending.is_hidden
                            && let Some(color) = color
                        {
                            result.push(RawLineAnchor {
                                geometry: ImageAnchorGeometry {
                                    from_row: from.row,
                                    from_col: from.col,
                                    from_col_off_emu: from.col_off,
                                    from_row_off_emu: from.row_off,
                                    absolute: from.absolute,
                                    to: to.map(|c| (c.col, c.col_off, c.row, c.row_off)),
                                    ext_emu,
                                },
                                stroke: BorderSide {
                                    width: pending.width_pt,
                                    color,
                                    style: BorderLineStyle::Solid,
                                    join: pending
                                        .join
                                        .or_else(|| {
                                            pending
                                                .line_reference_index
                                                .and_then(|index| index.checked_sub(1))
                                                .and_then(|index| theme_line_styles.get(index))
                                                .and_then(|style| style.join)
                                        })
                                        .unwrap_or(LineJoin::Round),
                                    cap: pending
                                        .cap
                                        .or_else(|| {
                                            pending
                                                .line_reference_index
                                                .and_then(|index| index.checked_sub(1))
                                                .and_then(|index| theme_line_styles.get(index))
                                                .and_then(|style| style.cap)
                                        })
                                        .unwrap_or(LineCap::Flat),
                                },
                                flip_h: pending.flip_h,
                                flip_v: pending.flip_v,
                                shape: None,
                                control_mark: None,
                                diagram: None,
                            });
                        }
                        in_anchor = false;
                        in_shape = false;
                        corner_target = None;
                    }
                    b"from" | b"to" => corner_target = None,
                    b"col" | b"colOff" | b"row" | b"rowOff" => current_field = None,
                    b"spPr" => in_shape_properties = false,
                    b"ln" => in_line = false,
                    b"lnRef" => in_style_line_ref = false,
                    _ => {}
                }
            }
            Ok(quick_xml::events::Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    result
}

/// The palette of the theme Excel for Microsoft 365 gives a workbook that has
/// none.
const NEW_WORKBOOK_THEME: [(&str, (u8, u8, u8)); 12] = [
    ("dk1", (0x00, 0x00, 0x00)),
    ("lt1", (0xFF, 0xFF, 0xFF)),
    ("dk2", (0x0E, 0x28, 0x41)),
    ("lt2", (0xE8, 0xE8, 0xE8)),
    ("accent1", (0x15, 0x60, 0x82)),
    ("accent2", (0xE9, 0x71, 0x32)),
    ("accent3", (0x19, 0x6B, 0x24)),
    ("accent4", (0x0F, 0x9E, 0xD5)),
    ("accent5", (0xA0, 0x2B, 0x93)),
    ("accent6", (0x4E, 0xA7, 0x2E)),
    ("hlink", (0x46, 0x78, 0x86)),
    ("folHlink", (0x96, 0x60, 0x7D)),
];

/// Read the workbook theme's color palette and Latin font scheme
/// (`xl/theme/theme1.xml`, or the rels-declared target). A workbook without a
/// theme part takes the one Excel gives a new workbook, as its cells do. An
/// unreadable theme yields an empty palette, which downgrades scheme
/// resolution to the legacy light/dark fallback, and an empty font scheme,
/// which leaves font selection to the renderer.
fn workbook_theme(
    archive: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>,
    workbook_rels_xml: &str,
) -> (
    HashMap<String, crate::ir::Color>,
    ThemeFontScheme,
    Vec<crate::parser::pptx::ThemeLineStyle>,
) {
    let theme_path = parse_rels_by_type(workbook_rels_xml, "theme")
        .first()
        .map(|target| resolve_relative_xl_path("xl", target))
        .unwrap_or_else(|| "xl/theme/theme1.xml".to_string());
    let theme_xml = read_zip_entry_string(archive, &theme_path);
    if theme_xml.is_empty() {
        let colors = NEW_WORKBOOK_THEME
            .iter()
            .map(|(slot, (r, g, b))| (slot.to_string(), crate::ir::Color::new(*r, *g, *b)))
            .collect();
        let fonts = ThemeFontScheme {
            major_latin: Some("Aptos Display".to_string()),
            minor_latin: Some("Aptos Narrow".to_string()),
        };
        return (colors, fonts, Vec::new());
    }
    let line_styles: Vec<crate::parser::pptx::ThemeLineStyle> =
        crate::parser::pptx::parse_theme_line_styles(&theme_xml);
    (
        crate::parser::drawingml::parse_theme_color_scheme(&theme_xml),
        crate::parser::drawingml::parse_theme_font_scheme(&theme_xml),
        line_styles,
    )
}

#[path = "xlsx_objects.rs"]
mod objects;
#[path = "xlsx_smartart.rs"]
mod smartart;

/// Take the alignment `a:pPr` states. The element can hold children, such as
/// the `a:defRPr` Excel writes into converted text boxes.
fn read_paragraph_alignment(
    e: &quick_xml::events::BytesStart,
    style: &mut crate::ir::ParagraphStyle,
) {
    use crate::ir::Alignment;
    for attr in e.attributes().flatten() {
        if attr.key.local_name().as_ref() == b"algn"
            && let Ok(v) = attr.normalized_value(OOXML_XML_VERSION)
        {
            style.alignment = match v.as_ref() {
                "ctr" => Some(Alignment::Center),
                "r" => Some(Alignment::Right),
                "just" => Some(Alignment::Justify),
                _ => None,
            };
        }
    }
}

#[cfg(test)]
#[path = "xlsx_drawing_tests.rs"]
mod tests;

/// The pattern a chart prints a short-date format code with under
/// `date_order`, or `None` to keep `code`.
///
/// A chart's caches and axes carry built-in format 14 (the short date) and
/// 22 (short date and time) as the code Excel writes for them, `m/d/yyyy`
/// or `m/d/yy` (and the schema's `mm-dd-yy`), not as a format id. Excel
/// prints them in the machine's short-date order, as it does the cells
/// themselves: UK Excel prints a `m/d/yy` axis as `dd/mm/yyyy`
/// (issue #2645).
fn localized_chart_date_format(
    code: &str,
    date_order: crate::config::DateOrder,
) -> Option<&'static str> {
    let id: u32 = match code.trim() {
        "m/d/yyyy" | "m/d/yy" | "mm-dd-yy" => 14,
        "m/d/yyyy h:mm" | "m/d/yy h:mm" => 22,
        _ => return None,
    };
    date_order.short_date_format(id)
}

/// Print every short-date format code `chart` carries in `date_order`; see
/// [`localized_chart_date_format`].
pub(super) fn localize_chart_date_formats(chart: &mut Chart, date_order: crate::config::DateOrder) {
    let localize = |format: &mut Option<String>| {
        if let Some(localized) = format
            .as_deref()
            .and_then(|code| localized_chart_date_format(code, date_order))
        {
            *format = Some(localized.to_string());
        }
    };
    localize(&mut chart.category_axis_number_format);
    localize(&mut chart.value_axis_number_format);
    for series in &mut chart.series {
        localize(&mut series.number_format);
        localize(&mut series.data_labels.number_format);
    }
}
