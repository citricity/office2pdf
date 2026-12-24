use crate::parser::xml_util::OOXML_XML_VERSION;
use std::collections::{HashMap, HashSet};
use std::io::Read;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct RawCondFmtHint {
    pub(crate) min_length: Option<u32>,
    pub(crate) max_length: Option<u32>,
    pub(crate) icon_set_type: Option<String>,
    /// Icon-set `<cfvo>` thresholds as `(type, val)` pairs in document
    /// order. Parsed from the raw XML because umya-spreadsheet's IconSet
    /// reader drops cfvos written as start/end tag pairs (issue #406).
    pub(crate) icon_cfvos: Vec<IconThreshold>,
    /// `reverse="1"`: the set's icons in the opposite order.
    pub(crate) icons_reversed: bool,
    /// The rule's `<formula>` children, in document order. umya-spreadsheet
    /// models one formula per rule; an `expression` rule needs the text as
    /// written, entities and all, so it is read here (issue #852).
    pub(crate) formulas: Vec<String>,
    /// The rule's `aboveAverage` attribute, whose default is true; umya
    /// reports an absent one as false.
    pub(crate) above_average: Option<bool>,
    /// The data bar's Excel 2010 extension (`x14:dataBar`), joined to the
    /// rule by its `x14:id`.
    pub(crate) x14_bar: Option<X14DataBar>,
    /// `showValue="0"` on a data bar or icon set: only the bar or icon
    /// prints.
    pub(crate) hides_value: bool,
    /// A rule written only in the worksheet's Excel 2010 extension
    /// (`x14:conditionalFormatting`), which umya does not read. Excel writes
    /// a rule there when its formulas name another sheet or a cell rather
    /// than a constant; its priority shares the main rules' numbering.
    pub(crate) x14_rule: Option<X14Rule>,
    /// The rule's `dxfId`, and what that format states that umya drops.
    dxf_id: Option<usize>,
    pub(crate) dxf: Option<DxfStatement>,
}

/// Where a band of an icon set starts: a `<cfvo>`.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct IconThreshold {
    pub(crate) kind: String,
    pub(crate) operand: String,
    /// `gte="0"`: a value equal to the threshold falls in the band below.
    pub(crate) exclusive: bool,
}

/// An icon set only the Excel 2010 extension holds: one of the sets it added
/// or a mix of icons.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct X14IconSet {
    pub(crate) set_type: Option<String>,
    pub(crate) thresholds: Vec<IconThreshold>,
    /// With `custom="1"`, each band's icon: its set and place in that.
    pub(crate) custom: Vec<(String, usize)>,
    pub(crate) reversed: bool,
    pub(crate) hides_value: bool,
}

/// What a `<dxf>` says explicitly, where umya reads an absent attribute or
/// element and an empty one alike.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct DxfStatement {
    /// `patternType="none"`: it paints nothing, whatever its `bgColor`.
    /// Without the attribute the fill is solid.
    pub(crate) no_fill: bool,
    /// The border sides it states, drawn or empty. An empty one clears the
    /// cell's own.
    pub(crate) top: bool,
    pub(crate) bottom: bool,
    pub(crate) left: bool,
    pub(crate) right: bool,
    /// The font traits it states, on or off. One stated to be off takes the
    /// cell's own away.
    pub(crate) bold: Option<bool>,
    pub(crate) italic: Option<bool>,
    pub(crate) underline: Option<bool>,
    pub(crate) strikethrough: Option<bool>,
}

/// Every `<dxf>` of `styles.xml`, in order, so a `dxfId` indexes it.
fn parse_dxf_statements(styles_xml: &str) -> Vec<DxfStatement> {
    let mut reader = Reader::from_str(styles_xml);
    let mut dxfs: Vec<DxfStatement> = Vec::new();
    let (mut in_dxfs, mut in_border, mut in_font) = (false, false, false);
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) if element.local_name().as_ref() == b"dxfs" => {
                in_dxfs = true;
            }
            Ok(Event::Empty(element)) if element.local_name().as_ref() == b"dxfs" => break,
            Ok(Event::Start(element) | Event::Empty(element)) if in_dxfs => {
                let name = element.local_name();
                if name.as_ref() == b"dxf" {
                    dxfs.push(DxfStatement::default());
                }
                let Some(dxf) = dxfs.last_mut() else {
                    continue;
                };
                let value = || attr_value(&reader, &element, b"val");
                let on = || !matches!(value().as_deref(), Some("0" | "false"));
                match name.as_ref() {
                    b"font" => in_font = true,
                    b"b" if in_font => dxf.bold = Some(on()),
                    b"i" if in_font => dxf.italic = Some(on()),
                    b"strike" if in_font => dxf.strikethrough = Some(on()),
                    b"u" if in_font => dxf.underline = Some(value().as_deref() != Some("none")),
                    b"border" => in_border = true,
                    b"patternFill" => {
                        dxf.no_fill = attr_value(&reader, &element, b"patternType").as_deref()
                            == Some("none");
                    }
                    b"top" if in_border => dxf.top = true,
                    b"bottom" if in_border => dxf.bottom = true,
                    b"left" if in_border => dxf.left = true,
                    b"right" if in_border => dxf.right = true,
                    _ => {}
                }
            }
            Ok(Event::End(element)) => match element.local_name().as_ref() {
                b"border" => in_border = false,
                b"font" => in_font = false,
                b"dxfs" => break,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    dxfs
}

/// One `x14:cfRule` of a type that formats by a formula, with its range and
/// the differential format it carries inline (`x14:dxf`), or of an icon set.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct X14Rule {
    pub(crate) kind: String,
    pub(crate) operator: Option<String>,
    pub(crate) icon_set: Option<X14IconSet>,
    /// The rule's `xm:f` formulas, in document order, unescaped.
    pub(crate) formulas: Vec<String>,
    /// The `xm:sqref` the rule applies to.
    pub(crate) sqref: String,
    pub(crate) fill: Option<X14Color>,
    pub(crate) font_color: Option<X14Color>,
    pub(crate) bold: Option<bool>,
    pub(crate) italic: Option<bool>,
    pub(crate) underline: Option<bool>,
    pub(crate) strikethrough: Option<bool>,
    /// `stopIfTrue`: no rule below it formats a cell it matches.
    pub(crate) stops: bool,
}

/// A colour of an `x14:dxf`: an ARGB, or a theme slot with its tint.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum X14Color {
    Argb(String),
    Theme(u32, f64),
}

/// The rule types read from the extension: those Excel decides by formula,
/// and icon sets.
const X14_RULE_TYPES: &[&str] = &[
    "iconSet",
    "cellIs",
    "expression",
    "beginsWith",
    "endsWith",
    "containsText",
    "notContainsText",
];

fn x14_color(reader: &Reader<&[u8]>, element: &BytesStart<'_>) -> Option<X14Color> {
    if let Some(argb) = attr_value(reader, element, b"rgb") {
        return Some(X14Color::Argb(argb));
    }
    let theme: u32 = attr_value(reader, element, b"theme")?.parse().ok()?;
    let tint: f64 = attr_value(reader, element, b"tint")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0.0);
    Some(X14Color::Theme(theme, tint))
}

/// Every formula-decided rule and icon set of the worksheet's `x14:conditionalFormattings`
/// extension, keyed by priority.
fn parse_x14_rules(xml: &str) -> Vec<(i32, X14Rule)> {
    let mut rules: Vec<(i32, X14Rule)> = Vec::new();
    let Some(start) = xml.find("x14:conditionalFormattings") else {
        return rules;
    };
    let mut reader = Reader::from_str(&xml[start.saturating_sub(1)..]);
    // The rules of the `x14:conditionalFormatting` being read, which its
    // `xm:sqref`, written after them, completes.
    let mut pending: Vec<(i32, X14Rule)> = Vec::new();
    let mut current: Option<(i32, X14Rule)> = None;
    let mut in_font = false;
    let mut in_fill = false;
    let mut fill_fg: Option<X14Color> = None;
    let mut fill_bg: Option<X14Color> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) => match element.name().as_ref() {
                b"x14:cfRule" => {
                    let kind = attr_value(&reader, &element, b"type").unwrap_or_default();
                    let priority = attr_value(&reader, &element, b"priority")
                        .and_then(|value| value.parse::<i32>().ok());
                    current = priority
                        .filter(|_| X14_RULE_TYPES.contains(&kind.as_str()))
                        .map(|priority| {
                            (
                                priority,
                                X14Rule {
                                    kind,
                                    operator: attr_value(&reader, &element, b"operator"),
                                    stops: matches!(
                                        attr_value(&reader, &element, b"stopIfTrue").as_deref(),
                                        Some("1" | "true")
                                    ),
                                    ..X14Rule::default()
                                },
                            )
                        });
                }
                b"xm:f" => {
                    let name = element.name().to_owned();
                    if let Ok(raw) = reader.read_text(quick_xml::name::QName(name.as_ref()))
                        && let Ok(raw) = raw.decode()
                        && let Ok(formula) = quick_xml::escape::unescape(&raw)
                        && let Some((_, rule)) = current.as_mut()
                    {
                        match &mut rule.icon_set {
                            Some(set) => {
                                if let Some(threshold) = set.thresholds.last_mut() {
                                    threshold.operand = formula.into_owned();
                                }
                            }
                            None => rule.formulas.push(formula.into_owned()),
                        }
                    }
                }
                b"x14:iconSet" => {
                    if let Some((_, rule)) = current.as_mut() {
                        rule.icon_set = Some(X14IconSet {
                            set_type: attr_value(&reader, &element, b"iconSet"),
                            reversed: is_reversed(&reader, &element),
                            hides_value: hides_value(&reader, &element),
                            ..X14IconSet::default()
                        });
                    }
                }
                b"x14:cfvo" => {
                    if let Some(set) = current
                        .as_mut()
                        .and_then(|(_, rule)| rule.icon_set.as_mut())
                    {
                        set.thresholds.push(icon_threshold(&reader, &element));
                    }
                }
                b"xm:sqref" => {
                    let name = element.name().to_owned();
                    if let Ok(raw) = reader.read_text(quick_xml::name::QName(name.as_ref()))
                        && let Ok(raw) = raw.decode()
                    {
                        for (priority, mut rule) in pending.drain(..) {
                            rule.sqref = raw.trim().to_string();
                            rules.push((priority, rule));
                        }
                    }
                }
                b"font" => in_font = current.is_some(),
                b"fill" => {
                    in_fill = current.is_some();
                    (fill_fg, fill_bg) = (None, None);
                }
                _ => {}
            },
            Ok(Event::Empty(element)) => {
                let Some((_, rule)) = current.as_mut() else {
                    continue;
                };
                let trait_on = || {
                    Some(!matches!(
                        attr_value(&reader, &element, b"val").as_deref(),
                        Some("0" | "false" | "none")
                    ))
                };
                match element.local_name().as_ref() {
                    b"cfvo" => {
                        if let Some(set) = &mut rule.icon_set {
                            set.thresholds.push(icon_threshold(&reader, &element));
                        }
                    }
                    b"cfIcon" => {
                        if let Some(set) = &mut rule.icon_set {
                            let icon = attr_value(&reader, &element, b"iconId")
                                .and_then(|id| id.parse().ok())
                                .unwrap_or_default();
                            let of = attr_value(&reader, &element, b"iconSet");
                            set.custom.push((of.unwrap_or_default(), icon));
                        }
                    }
                    b"b" if in_font => rule.bold = trait_on(),
                    b"i" if in_font => rule.italic = trait_on(),
                    b"u" if in_font => rule.underline = trait_on(),
                    b"strike" if in_font => rule.strikethrough = trait_on(),
                    b"color" if in_font => rule.font_color = x14_color(&reader, &element),
                    b"fgColor" if in_fill => fill_fg = x14_color(&reader, &element),
                    b"bgColor" if in_fill => fill_bg = x14_color(&reader, &element),
                    _ => {}
                }
            }
            Ok(Event::End(element)) => match element.name().as_ref() {
                b"x14:cfRule" => {
                    if let Some(rule) = current.take() {
                        pending.push(rule);
                    }
                    in_font = false;
                    in_fill = false;
                }
                b"font" => in_font = false,
                b"fill" => {
                    if let Some((_, rule)) = current.as_mut() {
                        // A differential format states its fill in `bgColor`.
                        rule.fill = fill_bg.take().or(fill_fg.take());
                    }
                    in_fill = false;
                }
                b"x14:conditionalFormattings" => break,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    rules
}

/// What an `x14:cfRule type="dataBar"` adds to the rule that names its id.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct X14DataBar {
    /// `gradient="0"`: flat in its colour rather than fading.
    pub(crate) solid: bool,
    /// The outline's colour, with `border="1"`.
    pub(crate) border: Option<X14Color>,
    /// The colours of a negative bar where they differ from a positive one's.
    pub(crate) negative_fill: Option<X14Color>,
    pub(crate) negative_border: Option<X14Color>,
    pub(crate) axis_color: Option<X14Color>,
    pub(crate) axis: X14AxisPosition,
    /// `direction`: the way the bars grow; `None` leaves it to the sheet's.
    pub(crate) right_to_left: Option<bool>,
    pub(crate) min_length: Option<u32>,
    pub(crate) max_length: Option<u32>,
    /// The bounds' types and operands.
    pub(crate) cfvos: Vec<(String, String)>,
}

/// Where a data bar's axis stands: by the values' share either side of zero,
/// in the middle of the cell, or nowhere.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum X14AxisPosition {
    #[default]
    Automatic,
    Middle,
    None,
}

pub(crate) type RawCondFmtHints = HashMap<i32, RawCondFmtHint>;
pub(crate) type SheetCondFmtHints = HashMap<String, RawCondFmtHints>;

pub(super) fn attr_value(
    reader: &Reader<&[u8]>,
    element: &BytesStart<'_>,
    name: &[u8],
) -> Option<String> {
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

pub(super) fn read_zip_text(
    archive: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>,
    path: &str,
) -> Option<String> {
    let mut file = archive.by_name(path).ok()?;
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    Some(text)
}

pub(super) fn parse_relationships(xml: &str) -> HashMap<String, String> {
    crate::parser::xml_util::parse_rels_id_target(xml)
}

pub(super) fn parse_sheet_relationships(xml: &str) -> Vec<(String, String)> {
    let mut sheets = Vec::new();
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    loop {
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element))
                if element.local_name().as_ref() == b"sheet" =>
            {
                if let (Some(name), Some(relationship_id)) = (
                    attr_value(&reader, &element, b"name"),
                    attr_value(&reader, &element, b"id"),
                ) {
                    sheets.push((name, relationship_id));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    sheets
}

pub(super) fn worksheet_path(target: &str) -> String {
    let target = target.trim_start_matches('/');
    if target.starts_with("xl/") {
        target.to_string()
    } else {
        format!("xl/{target}")
    }
}

/// Whether `<worksheet>` has a direct child named one of `names`.
///
/// Only direct children count: saved custom views nest their own page setup,
/// and that view-local state must not read as the sheet's. `None` when the
/// part is malformed or has no `<worksheet>` root, so each caller can fail
/// closed to its established default instead of silently changing layout.
pub(super) fn worksheet_has_direct_child(worksheet_xml: &str, names: &[&[u8]]) -> Option<bool> {
    let mut reader = Reader::from_str(worksheet_xml);
    let mut depth: usize = 0;
    let mut saw_worksheet: bool = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref element)) => {
                if depth == 0 && element.local_name().as_ref() == b"worksheet" {
                    saw_worksheet = true;
                } else if depth == 1 && names.contains(&element.local_name().as_ref()) {
                    return Some(true);
                }
                depth += 1;
            }
            Ok(Event::Empty(ref element)) => {
                if depth == 1 && names.contains(&element.local_name().as_ref()) {
                    return Some(true);
                }
            }
            Ok(Event::End(_)) => depth = depth.saturating_sub(1),
            Ok(Event::Eof) => return saw_worksheet.then_some(false),
            Err(_) => return None,
            _ => {}
        }
    }
}

/// Names of the worksheets whose package part satisfies `predicate`.
pub(super) fn worksheets_where(data: &[u8], predicate: impl Fn(&str) -> bool) -> HashSet<String> {
    worksheets_map(data, |worksheet_xml| predicate(worksheet_xml).then_some(()))
        .into_keys()
        .collect()
}

/// Each worksheet name against whatever `extract` reads from its own part.
///
/// Walks `xl/workbook.xml` and its relationships so each sheet is matched to
/// its own part. A sheet whose part is missing, unreadable, or yields `None`
/// is left out of the map entirely, so the caller decides what an unreadable
/// package means rather than inheriting a silent default.
pub(super) fn worksheets_map<T>(
    data: &[u8],
    extract: impl Fn(&str) -> Option<T>,
) -> HashMap<String, T> {
    let mut extracted: HashMap<String, T> = HashMap::new();
    let Ok(mut archive) = crate::parser::open_zip(data) else {
        return extracted;
    };
    let Some(workbook_xml) = read_zip_text(&mut archive, "xl/workbook.xml") else {
        return extracted;
    };
    let Some(relationships_xml) = read_zip_text(&mut archive, "xl/_rels/workbook.xml.rels") else {
        return extracted;
    };

    let relationships = parse_relationships(&relationships_xml);
    for (sheet_name, relationship_id) in parse_sheet_relationships(&workbook_xml) {
        let Some(target) = relationships.get(&relationship_id) else {
            continue;
        };
        let Some(worksheet_xml) = read_zip_text(&mut archive, &worksheet_path(target)) else {
            continue;
        };
        if let Some(value) = extract(&worksheet_xml) {
            extracted.insert(sheet_name, value);
        }
    }
    extracted
}

fn is_reversed(reader: &Reader<&[u8]>, element: &BytesStart<'_>) -> bool {
    matches!(
        attr_value(reader, element, b"reverse").as_deref(),
        Some("1" | "true")
    )
}

fn icon_threshold(reader: &Reader<&[u8]>, element: &BytesStart<'_>) -> IconThreshold {
    let text = |name: &[u8]| attr_value(reader, element, name);
    IconThreshold {
        kind: text(b"type").unwrap_or_default(),
        operand: text(b"val").unwrap_or_default(),
        exclusive: matches!(text(b"gte").as_deref(), Some("0" | "false")),
    }
}

fn hides_value(reader: &Reader<&[u8]>, element: &BytesStart<'_>) -> bool {
    matches!(
        attr_value(reader, element, b"showValue").as_deref(),
        Some("0" | "false")
    )
}

fn record_rule_attributes(
    reader: &Reader<&[u8]>,
    element: &BytesStart<'_>,
    priority: Option<i32>,
    hints: &mut RawCondFmtHints,
) {
    if let (Some(priority), Some(value)) = (priority, attr_value(reader, element, b"aboveAverage"))
    {
        hints.entry(priority).or_default().above_average =
            Some(matches!(value.as_str(), "1" | "true"));
    }
    if let (Some(priority), Some(id)) = (priority, attr_value(reader, element, b"dxfId")) {
        hints.entry(priority).or_default().dxf_id = id.parse().ok();
    }
}

/// Which of the colours an `x14:dataBar` lists it uses.
#[derive(Default)]
struct X14BarFlags {
    border: bool,
    same_fill: bool,
    same_border: bool,
}

pub(crate) fn parse_worksheet_hints(xml: &str) -> RawCondFmtHints {
    let mut hints: RawCondFmtHints = HashMap::new();
    let mut current_priority = None;
    // A main rule's `x14:id`, by priority, and each x14 data bar by its id.
    let mut x14_ids: Vec<(i32, String)> = Vec::new();
    let mut x14_bars: HashMap<String, X14DataBar> = HashMap::new();
    let mut x14_rule_id: Option<String> = None;
    let mut bar_flags = X14BarFlags::default();

    // Only cfvos nested inside an <iconSet> belong to the icon-set hint;
    // dataBar/colorScale cfvos must not leak in (issue #406).
    let mut in_icon_set = false;
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) if element.local_name().as_ref() == b"cfRule" => {
                current_priority = attr_value(&reader, &element, b"priority")
                    .and_then(|value| value.parse::<i32>().ok());
                x14_rule_id = (element.name().prefix().is_some()
                    && attr_value(&reader, &element, b"type").as_deref() == Some("dataBar"))
                .then(|| attr_value(&reader, &element, b"id"))
                .flatten();
                record_rule_attributes(&reader, &element, current_priority, &mut hints);
            }
            Ok(Event::Empty(element)) if element.local_name().as_ref() == b"cfRule" => {
                let priority = attr_value(&reader, &element, b"priority")
                    .and_then(|value| value.parse::<i32>().ok());
                record_rule_attributes(&reader, &element, priority, &mut hints);
            }
            Ok(Event::Start(element)) if element.local_name().as_ref() == b"formula" => {
                let name = element.name().to_owned();
                if let (Some(priority), Ok(raw)) = (
                    current_priority,
                    reader.read_text(quick_xml::name::QName(name.as_ref())),
                ) && let Ok(raw) = raw.decode()
                    && let Ok(formula) = quick_xml::escape::unescape(&raw)
                {
                    hints
                        .entry(priority)
                        .or_default()
                        .formulas
                        .push(formula.into_owned());
                }
            }
            Ok(Event::Start(element)) if element.name().as_ref() == b"x14:id" => {
                let name = element.name().to_owned();
                if let (Some(priority), Ok(raw)) = (
                    current_priority,
                    reader.read_text(quick_xml::name::QName(name.as_ref())),
                ) && let Ok(raw) = raw.decode()
                {
                    x14_ids.push((priority, raw.trim().to_string()));
                }
            }
            Ok(Event::Start(element) | Event::Empty(element))
                if x14_rule_id.is_some() && element.local_name().as_ref() == b"dataBar" =>
            {
                if let Some(id) = x14_rule_id.clone() {
                    let text = |name: &[u8]| attr_value(&reader, &element, name);
                    let flag = |name: &[u8], default: bool| {
                        text(name).map_or(default, |value| matches!(value.as_str(), "1" | "true"))
                    };
                    let length = |name: &[u8]| text(name)?.parse::<u32>().ok();
                    bar_flags = X14BarFlags {
                        border: flag(b"border", false),
                        same_fill: flag(b"negativeBarColorSameAsPositive", false),
                        same_border: flag(b"negativeBarBorderColorSameAsPositive", true),
                    };
                    x14_bars.insert(
                        id,
                        X14DataBar {
                            solid: !flag(b"gradient", true),
                            axis: match text(b"axisPosition").as_deref() {
                                Some("middle") => X14AxisPosition::Middle,
                                Some("none") => X14AxisPosition::None,
                                _ => X14AxisPosition::Automatic,
                            },
                            right_to_left: match text(b"direction").as_deref() {
                                Some("rightToLeft") => Some(true),
                                Some("leftToRight") => Some(false),
                                _ => None,
                            },
                            min_length: length(b"minLength"),
                            max_length: length(b"maxLength"),
                            ..X14DataBar::default()
                        },
                    );
                }
            }
            Ok(Event::Start(element) | Event::Empty(element))
                if x14_rule_id.is_some()
                    && matches!(
                        element.local_name().as_ref(),
                        b"borderColor"
                            | b"negativeFillColor"
                            | b"negativeBorderColor"
                            | b"axisColor"
                            | b"cfvo"
                    ) =>
            {
                if let Some(bar) = x14_rule_id.as_ref().and_then(|id| x14_bars.get_mut(id)) {
                    let color = x14_color(&reader, &element);
                    match element.local_name().as_ref() {
                        b"borderColor" if bar_flags.border => bar.border = color,
                        b"negativeFillColor" if !bar_flags.same_fill => bar.negative_fill = color,
                        b"negativeBorderColor" if bar_flags.border && !bar_flags.same_border => {
                            bar.negative_border = color;
                        }
                        b"axisColor" => bar.axis_color = color,
                        b"cfvo" => {
                            let kind = attr_value(&reader, &element, b"type").unwrap_or_default();
                            bar.cfvos.push((kind, String::new()));
                        }
                        _ => {}
                    }
                }
            }
            // A bound's operand is a child element in the extension.
            Ok(Event::Start(element))
                if x14_rule_id.is_some() && element.name().as_ref() == b"xm:f" =>
            {
                let name = element.name().to_owned();
                if let Ok(raw) = reader.read_text(quick_xml::name::QName(name.as_ref()))
                    && let Ok(raw) = raw.decode()
                    && let Ok(formula) = quick_xml::escape::unescape(&raw)
                    && let Some((_, operand)) = x14_rule_id
                        .as_ref()
                        .and_then(|id| x14_bars.get_mut(id))
                        .and_then(|bar| bar.cfvos.last_mut())
                {
                    *operand = formula.into_owned();
                }
            }
            Ok(Event::Start(element) | Event::Empty(element))
                if element.local_name().as_ref() == b"dataBar" =>
            {
                if let Some(priority) = current_priority {
                    let hint = hints.entry(priority).or_default();
                    hint.hides_value = hides_value(&reader, &element);
                    hint.min_length = attr_value(&reader, &element, b"minLength")
                        .and_then(|value| value.parse::<u32>().ok());
                    hint.max_length = attr_value(&reader, &element, b"maxLength")
                        .and_then(|value| value.parse::<u32>().ok());
                }
            }
            Ok(Event::Start(element)) if element.local_name().as_ref() == b"iconSet" => {
                in_icon_set = true;
                if let Some(priority) = current_priority {
                    let hint = hints.entry(priority).or_default();
                    hint.hides_value = hides_value(&reader, &element);
                    hint.icon_set_type = attr_value(&reader, &element, b"iconSet");
                    hint.icons_reversed = is_reversed(&reader, &element);
                }
            }
            Ok(Event::Empty(element)) if element.local_name().as_ref() == b"iconSet" => {
                if let Some(priority) = current_priority {
                    let hint = hints.entry(priority).or_default();
                    hint.hides_value = hides_value(&reader, &element);
                    hint.icon_set_type = attr_value(&reader, &element, b"iconSet");
                    hint.icons_reversed = is_reversed(&reader, &element);
                }
            }
            Ok(Event::Start(element) | Event::Empty(element))
                if in_icon_set && element.local_name().as_ref() == b"cfvo" =>
            {
                if let Some(priority) = current_priority {
                    hints
                        .entry(priority)
                        .or_default()
                        .icon_cfvos
                        .push(icon_threshold(&reader, &element));
                }
            }
            Ok(Event::End(element)) if element.local_name().as_ref() == b"iconSet" => {
                in_icon_set = false;
            }
            Ok(Event::End(element)) if element.local_name().as_ref() == b"cfRule" => {
                current_priority = None;
                x14_rule_id = None;
                in_icon_set = false;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    for (priority, id) in x14_ids {
        if let Some(bar) = x14_bars.get(&id) {
            let hint = hints.entry(priority).or_default();
            hint.x14_bar = Some(bar.clone());
        }
    }
    for (priority, rule) in parse_x14_rules(xml) {
        hints.entry(priority).or_default().x14_rule = Some(rule);
    }

    hints
}

/// Preserve conditional-format attributes that umya-spreadsheet does not
/// expose in its registry release. The result is keyed by worksheet name and
/// rule priority so it can be joined with umya's parsed rule collection.
pub(crate) fn extract_cond_fmt_hints(data: &[u8]) -> SheetCondFmtHints {
    let Ok(mut archive) = crate::parser::open_zip(data) else {
        return HashMap::new();
    };
    let Some(workbook_xml) = read_zip_text(&mut archive, "xl/workbook.xml") else {
        return HashMap::new();
    };
    let Some(relationships_xml) = read_zip_text(&mut archive, "xl/_rels/workbook.xml.rels") else {
        return HashMap::new();
    };

    let dxfs: Vec<DxfStatement> = read_zip_text(&mut archive, "xl/styles.xml")
        .map(|styles_xml| parse_dxf_statements(&styles_xml))
        .unwrap_or_default();

    let relationships = parse_relationships(&relationships_xml);
    let mut result = HashMap::new();
    for (sheet_name, relationship_id) in parse_sheet_relationships(&workbook_xml) {
        let Some(target) = relationships.get(&relationship_id) else {
            continue;
        };
        let Some(worksheet_xml) = read_zip_text(&mut archive, &worksheet_path(target)) else {
            continue;
        };
        let mut hints = parse_worksheet_hints(&worksheet_xml);
        for hint in hints.values_mut() {
            hint.dxf = hint.dxf_id.and_then(|id| dxfs.get(id).copied());
        }
        if !hints.is_empty() {
            result.insert(sheet_name, hints);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dxfs_are_read_whatever_their_namespace_prefix() {
        let xml = r#"<x:styleSheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
            <x:fonts><x:font><x:b/></x:font></x:fonts>
            <x:dxfs count="1"><x:dxf><x:font><x:b val="0"/><x:u/></x:font><x:fill><x:patternFill patternType="none"/></x:fill>
            <x:border><x:top/></x:border></x:dxf></x:dxfs></x:styleSheet>"#;
        let expected = DxfStatement {
            no_fill: true,
            top: true,
            bold: Some(false),
            underline: Some(true),
            ..DxfStatement::default()
        };
        assert_eq!(parse_dxf_statements(xml), [expected]);
        let none = r#"<styleSheet><dxfs count="0"/><ext><dxfs><dxf/></dxfs></ext></styleSheet>"#;
        assert!(parse_dxf_statements(none).is_empty());
    }

    /// A data bar's Excel 2010 extension, joined to its rule by `x14:id`,
    /// says whether the bar is solid and what outlines it. Windows Excel
    /// prints a `gradient="0"` bar flat in its colour; office2pdf faded
    /// every bar to white.
    #[test]
    fn worksheet_hints_join_the_x14_data_bar_by_its_id() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main">
  <conditionalFormatting sqref="A1:A3">
    <cfRule type="dataBar" priority="1">
      <dataBar><cfvo type="min"/><cfvo type="max"/><color rgb="FF638EC6"/></dataBar>
      <extLst><ext uri="{B025F937-C7B1-47D3-B67F-A62EFF666E3E}"><x14:id>{AAAA}</x14:id></ext></extLst>
    </cfRule>
    <cfRule type="dataBar" priority="2">
      <dataBar><cfvo type="min"/><cfvo type="max"/><color rgb="FF63BE7B"/></dataBar>
      <extLst><ext uri="{B025F937-C7B1-47D3-B67F-A62EFF666E3E}"><x14:id>{BBBB}</x14:id></ext></extLst>
    </cfRule>
  </conditionalFormatting>
  <extLst><ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}"><x14:conditionalFormattings>
    <x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main">
      <x14:cfRule type="dataBar" id="{AAAA}"><x14:dataBar minLength="0" maxLength="100" gradient="0"><x14:cfvo type="autoMin"/><x14:cfvo type="autoMax"/><x14:negativeFillColor rgb="FFFF0000"/><x14:axisColor rgb="FF000000"/></x14:dataBar></x14:cfRule>
      <xm:sqref>A1:A3</xm:sqref>
    </x14:conditionalFormatting>
    <x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main">
      <x14:cfRule type="dataBar" id="{BBBB}"><x14:dataBar minLength="0" maxLength="100" border="1"><x14:cfvo type="autoMin"/><x14:cfvo type="autoMax"/><x14:borderColor rgb="FF123456"/></x14:dataBar></x14:cfRule>
      <xm:sqref>B1:B3</xm:sqref>
    </x14:conditionalFormatting>
  </x14:conditionalFormattings></ext></extLst>
</worksheet>"#;

        let hints = parse_worksheet_hints(xml);
        let solid = hints.get(&1).expect("rule 1");
        let solid = solid.x14_bar.as_ref().expect("the extension is joined");
        assert!(solid.solid);
        assert_eq!(solid.border, None);
        let argb = |argb: &str| Some(X14Color::Argb(argb.to_string()));
        assert_eq!(solid.negative_fill, argb("FFFF0000"));
        assert_eq!((solid.min_length, solid.max_length), (Some(0), Some(100)));
        assert_eq!(solid.cfvos[0].0, "autoMin");
        let outlined = hints.get(&2).expect("rule 2");
        let outlined = outlined.x14_bar.as_ref().expect("the extension is joined");
        assert!(!outlined.solid, "gradient defaults on");
        assert_eq!(outlined.border, argb("FF123456"));
    }

    #[test]
    fn worksheet_hints_preserve_data_bar_lengths_and_icon_set_type() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <conditionalFormatting sqref="A1:A3">
    <cfRule type="dataBar" priority="1">
      <dataBar minLength="15" maxLength="85"/>
    </cfRule>
    <cfRule type="iconSet" priority="2">
      <iconSet iconSet="3Arrows"/>
    </cfRule>
  </conditionalFormatting>
</worksheet>"#;

        let hints = parse_worksheet_hints(xml);
        assert_eq!(hints.get(&1).and_then(|hint| hint.min_length), Some(15));
        assert_eq!(hints.get(&1).and_then(|hint| hint.max_length), Some(85));
        assert_eq!(
            hints.get(&2).and_then(|hint| hint.icon_set_type.as_deref()),
            Some("3Arrows")
        );
    }

    #[test]
    fn worksheet_hints_collect_icon_set_cfvo_thresholds() {
        // Icon-set cfvos written as start/end tag pairs (openpyxl style) must
        // be captured with their type and value so the renderer can compute
        // the correct bands; umya's reader drops them (issue #406).
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <conditionalFormatting sqref="E4:E9">
    <cfRule type="iconSet" priority="3">
      <iconSet iconSet="3Arrows">
        <cfvo type="num" val="0"></cfvo>
        <cfvo type="num" val="0.9"></cfvo>
        <cfvo type="num" val="1"></cfvo>
      </iconSet>
    </cfRule>
  </conditionalFormatting>
</worksheet>"#;

        let hints = parse_worksheet_hints(xml);
        let cfvos = &hints.get(&3).expect("priority 3 hint").icon_cfvos;
        assert_eq!(
            cfvos
                .iter()
                .map(|cfvo| (cfvo.kind.clone(), cfvo.operand.clone()))
                .collect::<Vec<_>>(),
            vec![
                ("num".to_string(), "0".to_string()),
                ("num".to_string(), "0.9".to_string()),
                ("num".to_string(), "1".to_string()),
            ],
        );
    }

    #[test]
    fn worksheet_hints_do_not_confuse_databar_cfvo_with_icon_set() {
        // cfvos inside a dataBar rule must not leak into the icon-set hint.
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <conditionalFormatting sqref="H4:H8">
    <cfRule type="dataBar" priority="1">
      <dataBar><cfvo type="num" val="0"></cfvo><cfvo type="num" val="1400"></cfvo></dataBar>
    </cfRule>
  </conditionalFormatting>
</worksheet>"#;

        let hints = parse_worksheet_hints(xml);
        assert!(
            hints
                .get(&1)
                .map(|hint| hint.icon_cfvos.is_empty())
                .unwrap_or(true),
            "dataBar cfvos must not populate icon_cfvos"
        );
    }
}
