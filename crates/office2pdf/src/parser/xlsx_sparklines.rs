use crate::parser::xml_util::OOXML_XML_VERSION;
use std::collections::HashMap;
use std::io::Read;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RawSparklineColor {
    pub(crate) rgb: Option<String>,
    pub(crate) theme: Option<u32>,
    pub(crate) tint: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawSparkline {
    pub(crate) formula: String,
    pub(crate) destination: String,
}

/// The points a sparkline may colour apart, the one that wins first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum PointMark {
    High,
    Low,
    First,
    Last,
    Negative,
    Every,
}

impl PointMark {
    /// Each with its switch on the group and its colour element.
    const ALL: [(Self, &'static [u8], &'static [u8]); 6] = [
        (Self::High, b"high", b"colorHigh"),
        (Self::Low, b"low", b"colorLow"),
        (Self::First, b"first", b"colorFirst"),
        (Self::Last, b"last", b"colorLast"),
        (Self::Negative, b"negative", b"colorNegative"),
        (Self::Every, b"markers", b"colorMarkers"),
    ];
}

/// An end of the vertical axis (`minAxisType`, `maxAxisType`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum AxisEnd {
    /// Each sparkline's own values.
    Individual,
    /// The values of the whole group.
    Group,
    Fixed(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RawSparklineGroup {
    pub(crate) kind: String,
    pub(crate) display_empty_cells_as: String,
    pub(crate) color: RawSparklineColor,
    /// The colour of the points each switch marks, for those switched on.
    pub(crate) marks: Vec<(PointMark, RawSparklineColor)>,
    /// `displayXAxis` with its `colorAxis`.
    pub(crate) axis: Option<RawSparklineColor>,
    pub(crate) line_weight_pt: Option<f64>,
    pub(crate) minimum: AxisEnd,
    pub(crate) maximum: AxisEnd,
    pub(crate) right_to_left: bool,
    pub(crate) sparklines: Vec<RawSparkline>,
}

pub(crate) type SheetSparklineGroups = HashMap<String, Vec<RawSparklineGroup>>;
pub(crate) type ResolvedSparklines =
    HashMap<String, HashMap<super::CellPos, crate::ir::SparklineInfo>>;

fn attr_value(reader: &Reader<&[u8]>, element: &BytesStart<'_>, name: &[u8]) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.local_name().as_ref() == name)
        .and_then(|attribute| {
            attribute
                .decoded_and_normalized_value(OOXML_XML_VERSION, reader.decoder())
                .ok()
                .map(|value| value.into_owned())
        })
}

fn raw_color(reader: &Reader<&[u8]>, element: &BytesStart<'_>) -> RawSparklineColor {
    RawSparklineColor {
        rgb: attr_value(reader, element, b"rgb"),
        theme: attr_value(reader, element, b"theme").and_then(|value| value.parse().ok()),
        tint: attr_value(reader, element, b"tint")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0.0),
    }
}

const NO_COLOR: RawSparklineColor = RawSparklineColor {
    rgb: None,
    theme: None,
    tint: 0.0,
};

fn raw_group(reader: &Reader<&[u8]>, element: &BytesStart<'_>) -> RawSparklineGroup {
    let value = |name: &[u8]| attr_value(reader, element, name);
    let is_on = |name: &[u8]| value(name).is_some_and(|on| on == "1" || on == "true");
    let number = |name: &[u8]| {
        value(name)
            .and_then(|number| number.parse::<f64>().ok())
            .filter(|number| number.is_finite())
    };
    let axis_end = |kind: &[u8], fixed: &[u8]| match value(kind).as_deref() {
        Some("group") => AxisEnd::Group,
        Some("custom") => number(fixed).map_or(AxisEnd::Individual, AxisEnd::Fixed),
        _ => AxisEnd::Individual,
    };
    RawSparklineGroup {
        kind: value(b"type").unwrap_or_else(|| "line".to_string()),
        display_empty_cells_as: value(b"displayEmptyCellsAs").unwrap_or_else(|| "zero".to_string()),
        color: NO_COLOR,
        marks: PointMark::ALL
            .iter()
            .filter(|(_, switch, _)| is_on(switch))
            .map(|(mark, _, _)| (*mark, NO_COLOR))
            .collect(),
        axis: is_on(b"displayXAxis").then_some(NO_COLOR),
        line_weight_pt: number(b"lineWeight"),
        minimum: axis_end(b"minAxisType", b"manualMin"),
        maximum: axis_end(b"maxAxisType", b"manualMax"),
        right_to_left: is_on(b"rightToLeft"),
        sparklines: Vec::new(),
    }
}

fn parse_worksheet_groups(xml: &str) -> Vec<RawSparklineGroup> {
    let mut groups = Vec::new();
    let mut group: Option<RawSparklineGroup> = None;
    let mut sparkline: Option<RawSparkline> = None;
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) if element.local_name().as_ref() == b"sparklineGroup" => {
                group = Some(raw_group(&reader, &element));
            }
            Ok(Event::Start(element) | Event::Empty(element))
                if element.local_name().as_ref() == b"colorAxis" && group.is_some() =>
            {
                if let Some(axis) = group.as_mut().and_then(|group| group.axis.as_mut()) {
                    *axis = raw_color(&reader, &element);
                }
            }
            Ok(Event::Start(element) | Event::Empty(element))
                if let Some((mark, _, _)) = PointMark::ALL
                    .iter()
                    .find(|(_, _, color)| element.local_name().as_ref() == *color)
                    && let Some(group) = group.as_mut() =>
            {
                for (switched, color) in &mut group.marks {
                    if switched == mark {
                        *color = raw_color(&reader, &element);
                    }
                }
            }
            Ok(Event::Start(element) | Event::Empty(element))
                if element.local_name().as_ref() == b"colorSeries" && group.is_some() =>
            {
                group.as_mut().expect("checked above").color = raw_color(&reader, &element);
            }
            Ok(Event::Start(element))
                if element.local_name().as_ref() == b"sparkline" && group.is_some() =>
            {
                sparkline = Some(RawSparkline {
                    formula: String::new(),
                    destination: String::new(),
                });
            }
            Ok(Event::Start(element))
                if matches!(element.local_name().as_ref(), b"f" | b"sqref")
                    && sparkline.is_some() =>
            {
                let local_name = element.local_name().as_ref().to_vec();
                let qualified_name = element.name().to_owned();
                if let Ok(raw) = reader.read_text(qualified_name)
                    && let Ok(raw) = raw.decode()
                    && let Ok(text) = quick_xml::escape::unescape(&raw)
                {
                    let sparkline = sparkline.as_mut().expect("checked above");
                    if local_name == b"f" {
                        sparkline.formula = text.into_owned();
                    } else {
                        sparkline.destination = text.into_owned();
                    }
                }
            }
            Ok(Event::End(element)) if element.local_name().as_ref() == b"sparkline" => {
                if let Some(sparkline) = sparkline.take()
                    && !sparkline.formula.is_empty()
                    && !sparkline.destination.is_empty()
                    && let Some(group) = group.as_mut()
                {
                    group.sparklines.push(sparkline);
                }
            }
            Ok(Event::End(element)) if element.local_name().as_ref() == b"sparklineGroup" => {
                if let Some(group) = group.take()
                    && !group.sparklines.is_empty()
                {
                    groups.push(group);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    groups
}

pub(crate) fn extract_sparkline_groups(data: &[u8]) -> SheetSparklineGroups {
    let mut archive = match zip::ZipArchive::new(std::io::Cursor::new(data)) {
        Ok(archive) => archive,
        Err(_) => return HashMap::new(),
    };
    let Some(workbook_xml) = super::cond_fmt_raw::read_zip_text(&mut archive, "xl/workbook.xml")
    else {
        return HashMap::new();
    };
    let Some(relationships_xml) =
        super::cond_fmt_raw::read_zip_text(&mut archive, "xl/_rels/workbook.xml.rels")
    else {
        return HashMap::new();
    };
    let relationships = super::cond_fmt_raw::parse_relationships(&relationships_xml);
    let mut result = HashMap::new();
    for (sheet_name, relationship_id) in
        super::cond_fmt_raw::parse_sheet_relationships(&workbook_xml)
    {
        let Some(target) = relationships.get(&relationship_id) else {
            continue;
        };
        let path = super::cond_fmt_raw::worksheet_path(target);
        let Ok(mut file) = archive.by_name(&path) else {
            continue;
        };
        let mut xml = String::new();
        if file.read_to_string(&mut xml).is_err() {
            continue;
        }
        let groups = parse_worksheet_groups(&xml);
        if !groups.is_empty() {
            result.insert(sheet_name, groups);
        }
    }
    result
}

fn formula_range(
    formula: &str,
    destination_sheet: &str,
) -> Option<(String, super::CellPos, super::CellPos)> {
    let formula = formula.trim().trim_start_matches('=');
    let (source_sheet, range) = match formula.rsplit_once('!') {
        Some((sheet, range)) => {
            let sheet = sheet.trim();
            let sheet = sheet
                .strip_prefix('\'')
                .and_then(|sheet| sheet.strip_suffix('\''))
                .unwrap_or(sheet)
                .replace("''", "'");
            (sheet, range)
        }
        None => (destination_sheet.to_string(), formula),
    };
    let (start, end) = range.split_once(':').unwrap_or((range, range));
    Some((
        source_sheet,
        super::parse_cell_ref(start)?,
        super::parse_cell_ref(end)?,
    ))
}

fn resolved_color(
    raw: &RawSparklineColor,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
) -> crate::ir::Color {
    let mut color = umya_spreadsheet::Color::default();
    if let Some(rgb) = raw.rgb.as_deref() {
        color.set_argb(rgb);
    } else {
        // Fall back to the workbook's first accent when the extension omits
        // the normally present `colorSeries` element.
        color.set_theme_index(raw.theme.unwrap_or(4));
    }
    color.set_tint(raw.tint);
    super::xlsx_style::resolve_style_color(&color, theme)
        .unwrap_or_else(|| crate::ir::Color::new(0x5B, 0x9B, 0xD5))
}

fn source_values(
    book: &umya_spreadsheet::Spreadsheet,
    source_sheet: &str,
    start: super::CellPos,
    end: super::CellPos,
    empty_mode: &str,
    budget: &mut usize,
) -> Option<Vec<Option<f64>>> {
    let sheet = book.get_sheet_by_name(source_sheet)?;
    let (start_col, end_col) = if start.0 <= end.0 {
        (start.0, end.0)
    } else {
        (end.0, start.0)
    };
    let (start_row, end_row) = if start.1 <= end.1 {
        (start.1, end.1)
    } else {
        (end.1, start.1)
    };
    // Excel takes a sparkline's values from one row or one column.
    if start_col != end_col && start_row != end_row {
        return None;
    }
    let count: usize = ((end_col - start_col) as usize + 1) * ((end_row - start_row) as usize + 1);
    *budget = budget.checked_sub(count)?;
    let mut values = Vec::new();
    for row in start_row..=end_row {
        for col in start_col..=end_col {
            values.push(
                sheet
                    .get_cell((col, row))
                    .and_then(|cell| cell.get_value_number()),
            );
        }
    }
    // "span", "gap" and unknown future spellings keep missing points.
    if empty_mode == "zero" {
        for value in &mut values {
            value.get_or_insert(0.0);
        }
    }
    Some(values)
}

/// The colour of each point a switch marks, by the first that does.
fn point_colors(
    values: &[Option<f64>],
    marks: &[(PointMark, crate::ir::Color)],
) -> Vec<Option<crate::ir::Color>> {
    let present = || values.iter().flatten().copied();
    let highest: f64 = present().fold(f64::NEG_INFINITY, f64::max);
    let lowest: f64 = present().fold(f64::INFINITY, f64::min);
    let first: Option<usize> = values.iter().position(Option::is_some);
    let last: Option<usize> = values.iter().rposition(Option::is_some);
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let value: f64 = (*value)?;
            marks
                .iter()
                .find(|(mark, _)| match mark {
                    PointMark::High => value == highest,
                    PointMark::Low => value == lowest,
                    PointMark::First => Some(index) == first,
                    PointMark::Last => Some(index) == last,
                    PointMark::Negative => value < 0.0,
                    PointMark::Every => true,
                })
                .map(|(_, color)| *color)
        })
        .collect()
}

pub(crate) fn resolve_sparklines(
    book: &umya_spreadsheet::Spreadsheet,
    groups_by_sheet: &SheetSparklineGroups,
) -> ResolvedSparklines {
    use crate::ir::SparklineKind;

    // The values all sparklines of a workbook may hold together; those past
    // it are left out.
    let mut budget: usize = 10_000_000;
    let mut result = HashMap::new();
    for (destination_sheet, groups) in groups_by_sheet {
        let mut sheet_sparklines = HashMap::new();
        for group in groups {
            let kind = match group.kind.as_str() {
                "line" => SparklineKind::Line,
                "column" => SparklineKind::Column,
                "stacked" => SparklineKind::WinLoss,
                _ => continue,
            };
            let color = |raw: &RawSparklineColor| resolved_color(raw, Some(book.get_theme()));
            let marks: Vec<(PointMark, crate::ir::Color)> = group
                .marks
                .iter()
                // A column has no markers.
                .filter(|(mark, _)| *mark != PointMark::Every || kind == SparklineKind::Line)
                .map(|(mark, raw)| (*mark, color(raw)))
                .collect();
            let members: Vec<(super::CellPos, Vec<Option<f64>>)> = group
                .sparklines
                .iter()
                .filter_map(|raw| {
                    let destination = super::parse_cell_ref(&raw.destination)?;
                    let (source_sheet, start, end) =
                        formula_range(&raw.formula, destination_sheet)?;
                    let mut values = source_values(
                        book,
                        &source_sheet,
                        start,
                        end,
                        &group.display_empty_cells_as,
                        &mut budget,
                    )?;
                    if group.right_to_left {
                        values.reverse();
                    }
                    Some((destination, values))
                })
                .collect();
            let axis_end = |end: AxisEnd, pick: fn(f64, f64) -> f64| match end {
                AxisEnd::Individual => None,
                AxisEnd::Fixed(value) => Some(value),
                AxisEnd::Group => members
                    .iter()
                    .flat_map(|(_, values)| values.iter().flatten().copied())
                    .reduce(pick),
            };
            let minimum: Option<f64> = axis_end(group.minimum, f64::min);
            let maximum: Option<f64> = axis_end(group.maximum, f64::max);
            for (destination, values) in members {
                if values.iter().all(Option::is_none) {
                    continue;
                }
                sheet_sparklines.insert(
                    destination,
                    crate::ir::SparklineInfo {
                        kind,
                        // "span" connects the values on either side of an
                        // empty cell, each in its own place.
                        spans_gaps: group.display_empty_cells_as == "span",
                        point_colors: point_colors(&values, &marks),
                        axis_color: group.axis.as_ref().map(color),
                        line_weight_pt: group.line_weight_pt.unwrap_or(DEFAULT_LINE_WEIGHT_PT),
                        minimum,
                        maximum,
                        ..crate::ir::SparklineInfo::line(values, color(&group.color))
                    },
                );
            }
        }
        if !sheet_sparklines.is_empty() {
            result.insert(destination_sheet.clone(), sheet_sparklines);
        }
    }
    result
}

/// `lineWeight`'s default.
const DEFAULT_LINE_WEIGHT_PT: f64 = 0.75;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reported_budget_fixture_exposes_all_ten_x14_sparklines() {
        let data = include_bytes!("../../../../tests/fixtures/xlsx/issue_1181_fit_to_height.xlsx");
        let sheets = extract_sparkline_groups(data);
        let groups = sheets
            .get("Monthly college budget")
            .expect("the worksheet x14 extension must be read");
        assert_eq!(groups.len(), 1);

        let group = &groups[0];
        assert_eq!(group.kind, "line");
        assert_eq!(group.display_empty_cells_as, "gap");
        assert_eq!(group.color.theme, Some(6));
        assert!((group.color.tint - -0.499_984_740_745_262).abs() < 1e-12);
        assert_eq!(group.sparklines.len(), 10);
        assert_eq!(
            group.sparklines[0].formula,
            "'Monthly college budget'!C72:N72"
        );
        assert_eq!(group.sparklines[0].destination, "Q72");
        assert!(
            group
                .sparklines
                .iter()
                .any(|sparkline| sparkline.formula.ends_with("C28:N28")
                    && sparkline.destination == "Q28")
        );
    }

    #[test]
    fn reported_budget_sparklines_resolve_cached_values_and_theme_tint() {
        let data = include_bytes!("../../../../tests/fixtures/xlsx/issue_1181_fit_to_height.xlsx");
        let book = umya_spreadsheet::reader::xlsx::read_reader(
            std::io::Cursor::new(data.as_slice()),
            true,
        )
        .unwrap();
        let raw = extract_sparkline_groups(data);
        let resolved = resolve_sparklines(&book, &raw);
        let sparkline = &resolved["Monthly college budget"][&(17, 28)];
        assert_eq!(
            sparkline.values,
            vec![
                Some(169.0),
                Some(69.0),
                Some(192.0),
                Some(199.0),
                Some(204.0),
                Some(-771.0),
                Some(124.0),
                Some(154.0),
                Some(-721.0),
                Some(109.0),
                Some(34.0),
                Some(-61.0),
            ]
        );
        assert_eq!(sparkline.color, crate::ir::Color::new(0x29, 0x74, 0x4F));
    }

    /// A group's switches colour its points apart, the high and low over the
    /// first and last, and those over the negative (Windows Excel); its axis
    /// ends may be its own, the group's or fixed. All but the series colour
    /// was dropped, and only lines were kept.
    #[test]
    fn a_groups_switches_colour_its_points_and_set_its_axis() {
        let color = |name: &str, rgb: &str| format!(r#"<x14:{name} rgb="FF{rgb}"/>"#);
        let xml = format!(
            r#"<x14:sparklineGroup type="column" high="1" first="1" negative="1" displayXAxis="1" minAxisType="group" maxAxisType="custom" manualMax="9" manualMin="1">{}{}{}{}{}<x14:sparklines><x14:sparkline><xm:f>S!A1:D1</xm:f><xm:sqref>F1</xm:sqref></x14:sparkline><x14:sparkline><xm:f>S!A2:D2</xm:f><xm:sqref>F2</xm:sqref></x14:sparkline></x14:sparklines></x14:sparklineGroup>"#,
            color("colorSeries", "000001"),
            color("colorNegative", "000002"),
            color("colorAxis", "000003"),
            color("colorFirst", "000004"),
            color("colorHigh", "000005"),
        );
        let mut book = umya_spreadsheet::new_file_empty_worksheet();
        let sheet = book.new_sheet("S").unwrap();
        for (row, values) in [(1, [-1.0, 4.0, -2.0, 4.0]), (2, [7.0, 1.0, -6.0, 2.0])] {
            for (col, value) in (1..).zip(values) {
                sheet.get_cell_mut((col, row)).set_value_number(value);
            }
        }
        let groups = HashMap::from([("S".to_string(), parse_worksheet_groups(&xml))]);
        let resolved = &resolve_sparklines(&book, &groups)["S"];
        let blue = |b: u8| Some(crate::ir::Color::new(0, 0, b));
        let first = &resolved[&(6, 1)];
        assert_eq!(first.kind, crate::ir::SparklineKind::Column);
        assert_eq!(first.point_colors, [blue(4), blue(5), blue(2), blue(5)]);
        assert_eq!(first.axis_color, blue(3));
        assert_eq!((first.minimum, first.maximum), (Some(-6.0), Some(9.0)));
        assert_eq!(
            resolved[&(6, 2)].point_colors,
            [blue(5), None, blue(2), None]
        );
    }

    /// A block of cells is no source for a sparkline (a whole sheet's would
    /// read billions of them), and an axis end or weight that is no finite
    /// number is as good as unstated.
    #[test]
    fn a_block_of_cells_and_an_endless_axis_are_not_followed() {
        let group = |range: &str| {
            parse_worksheet_groups(&format!(
                r#"<x14:sparklineGroup lineWeight="NaN" maxAxisType="custom" manualMax="inf"><x14:colorSeries rgb="FF000001"/><x14:sparklines><x14:sparkline><xm:f>S!{range}</xm:f><xm:sqref>F1</xm:sqref></x14:sparkline></x14:sparklines></x14:sparklineGroup>"#
            ))
        };
        let mut book = umya_spreadsheet::new_file_empty_worksheet();
        let sheet = book.new_sheet("S").unwrap();
        sheet.get_cell_mut((1, 1)).set_value_number(1.0);
        sheet.get_cell_mut((2, 1)).set_value_number(2.0);
        let resolve = |range: &str| {
            resolve_sparklines(&book, &HashMap::from([("S".to_string(), group(range))]))
        };
        assert!(resolve("A1:XFD1048576").is_empty());
        let row = &resolve("A1:B1")["S"][&(6, 1)];
        assert_eq!((row.maximum, row.line_weight_pt), (None, 0.75));
    }

    #[test]
    fn xlsx_parser_attaches_the_ten_sparklines_to_their_empty_q_cells() {
        use crate::config::ConvertOptions;
        use crate::ir::Page;
        use crate::parser::Parser;

        let data = include_bytes!("../../../../tests/fixtures/xlsx/issue_1181_fit_to_height.xlsx");
        let (document, _) = super::super::XlsxParser
            .parse(data, &ConvertOptions::default())
            .unwrap();
        let page = document
            .pages
            .iter()
            .find_map(|page| match page {
                Page::Sheet(sheet) if sheet.name == "Monthly college budget" => Some(sheet),
                _ => None,
            })
            .expect("the reported worksheet must print");
        let attached = page
            .table
            .rows
            .iter()
            .flat_map(|row| &row.cells)
            .filter(|cell| cell.sparkline.is_some())
            .count();
        assert_eq!(attached, 10);

        // The print area begins at A1, and this row has no merges before Q.
        let q28 = &page.table.rows[27].cells[16];
        assert!(
            q28.content.is_empty(),
            "the destination cell carries no text"
        );
        assert_eq!(q28.sparkline.as_ref().unwrap().values[5], Some(-771.0));
    }
}
