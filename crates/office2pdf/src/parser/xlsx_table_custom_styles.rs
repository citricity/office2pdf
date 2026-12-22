//! Custom table styles: the `<tableStyles>` a workbook's `styles.xml`
//! defines, each element (`wholeTable`, `headerRow`, `firstRowStripe`, ...)
//! naming a differential format (`<dxfs>`) by `dxfId`.
//!
//! A table naming one prints that style's paint and no built-in's: Excel
//! fills the header row, bands the body and rules the boundaries as the
//! style's formats say. Reading only the built-in names printed such a
//! table unpainted.

use std::collections::HashMap;
use std::str::FromStr;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::{HeaderPaint, RuleExtent, StylePalette, TableRule, TableStylePaint, tint};
use crate::ir::Color;
use crate::parser::xlsx::xlsx_style::{blend_color, pattern_ink_coverage};
use crate::parser::xml_util::get_attr_str;

/// The paint of every custom table style, by name.
pub(super) type CustomTableStyles = HashMap<String, TableStylePaint>;

/// One border side of a differential format: its width in points and colour.
type DxfSide = Option<(f64, Option<Color>)>;

/// What one differential format paints, as far as a table style uses it.
#[derive(Debug, Default, Clone, Copy)]
struct DxfPaint {
    fill: Option<Color>,
    bold: Option<bool>,
    font_color: Option<Color>,
    top: DxfSide,
    bottom: DxfSide,
    left: DxfSide,
    right: DxfSide,
    horizontal: DxfSide,
    vertical: DxfSide,
}

/// A colour element (`fgColor`, `bgColor`, `color`): `rgb`, or `theme`
/// with its `tint`. Indexed and automatic colours resolve to nothing.
fn dxf_color(element: &BytesStart<'_>, palette: &StylePalette) -> Option<Color> {
    if let Some(rgb) = get_attr_str(element, b"rgb") {
        let hex: &str = rgb.get(rgb.len().checked_sub(6)?..)?;
        let value: u32 = u32::from_str_radix(hex, 16).ok()?;
        return Some(Color::new(
            (value >> 16) as u8,
            (value >> 8) as u8,
            value as u8,
        ));
    }
    let theme: usize = get_attr_str(element, b"theme")?.parse().ok()?;
    // Theme colour indices swap the light and dark pairs: 0 is `lt1`.
    let base: Color = match theme {
        0 => palette.light,
        1 => palette.dark,
        2 => palette.light2?,
        3 => palette.dark2?,
        accent => *palette.accents.get(accent.checked_sub(4)?)?,
    };
    let amount: f64 = get_attr_str(element, b"tint")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0.0);
    Some(if amount == 0.0 {
        base
    } else {
        tint(base, amount)
    })
}

/// The printed width of a border `style`, as the built-in rules are drawn;
/// `None` for no border.
fn side_width(style: Option<&str>) -> Option<f64> {
    match style? {
        "none" => None,
        "medium" | "mediumDashed" | "mediumDashDot" | "mediumDashDotDot" | "slantDashDot" => {
            Some(2.0)
        }
        "thick" | "double" => Some(3.0),
        _ => Some(1.0),
    }
}

/// The colour a differential format's pattern fill paints, as Windows Excel
/// prints it: `none` paints nothing; a solid fill, or one that names no
/// pattern, paints `bgColor` and never `fgColor`; a hatch is `fgColor` ink
/// over `bgColor`, blended at the hatch's coverage.
fn dxf_fill(pattern: Option<&str>, fg: Option<Color>, bg: Option<Color>) -> Option<Color> {
    use umya_spreadsheet::PatternValues;
    let coverage: f64 = match pattern.map(PatternValues::from_str) {
        Some(Ok(PatternValues::None)) => return None,
        Some(Ok(hatch)) => pattern_ink_coverage(&hatch),
        Some(Err(_)) | None => 1.0,
    };
    match fg {
        Some(ink) if coverage < 1.0 => {
            Some(blend_color(bg.unwrap_or(Color::white()), ink, coverage))
        }
        _ => bg,
    }
}

/// Every `<dxf>` of `styles.xml`, in order, so a `dxfId` indexes it.
fn parse_dxfs(styles_xml: &str, palette: &StylePalette) -> Vec<DxfPaint> {
    #[derive(Clone, Copy, PartialEq)]
    enum Part {
        None,
        Font,
        Fill,
        Border,
    }
    let mut reader = Reader::from_str(styles_xml);
    let mut dxfs: Vec<DxfPaint> = Vec::new();
    let mut in_dxfs = false;
    let mut current: Option<DxfPaint> = None;
    let mut part = Part::None;
    // The fill's pattern and colours, for `dxf_fill`.
    let mut pattern: Option<String> = None;
    let mut fg: Option<Color> = None;
    let mut bg: Option<Color> = None;
    let mut side: Option<(Vec<u8>, Option<f64>)> = None;
    let mut buf: Vec<u8> = Vec::new();
    loop {
        let event = reader.read_event_into(&mut buf);
        let (element, empty) = match event {
            Ok(Event::Start(ref e)) => (e.clone().into_owned(), false),
            Ok(Event::Empty(ref e)) => (e.clone().into_owned(), true),
            Ok(Event::End(ref e)) => {
                match e.local_name().as_ref() {
                    b"dxfs" => in_dxfs = false,
                    b"dxf" => {
                        if let Some(paint) = current.take() {
                            dxfs.push(paint);
                        }
                    }
                    b"font" | b"border" => part = Part::None,
                    b"fill" => {
                        if let Some(paint) = current.as_mut() {
                            paint.fill = dxf_fill(pattern.as_deref(), fg, bg);
                        }
                        part = Part::None;
                    }
                    _ => {}
                }
                buf.clear();
                continue;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {
                buf.clear();
                continue;
            }
        };
        buf.clear();
        let name = element.local_name();
        match name.as_ref() {
            b"dxfs" if !empty => in_dxfs = true,
            b"dxf" if in_dxfs => {
                if empty {
                    dxfs.push(DxfPaint::default());
                } else {
                    current = Some(DxfPaint::default());
                }
            }
            _ if current.is_none() => {}
            b"font" if !empty => part = Part::Font,
            b"fill" if !empty => {
                part = Part::Fill;
                (pattern, fg, bg) = (None, None, None);
            }
            b"patternFill" if part == Part::Fill => {
                pattern = get_attr_str(&element, b"patternType");
            }
            b"border" if !empty => part = Part::Border,
            b"b" if part == Part::Font => {
                let bold = !matches!(
                    get_attr_str(&element, b"val").as_deref(),
                    Some("0" | "false")
                );
                if let Some(paint) = current.as_mut() {
                    paint.bold = Some(bold);
                }
            }
            b"fgColor" if part == Part::Fill => fg = dxf_color(&element, palette),
            b"bgColor" if part == Part::Fill => bg = dxf_color(&element, palette),
            b"left" | b"right" | b"top" | b"bottom" | b"horizontal" | b"vertical"
                if part == Part::Border =>
            {
                let width = side_width(get_attr_str(&element, b"style").as_deref());
                if empty {
                    set_side(current.as_mut(), name.as_ref(), width.map(|w| (w, None)));
                } else {
                    side = Some((name.as_ref().to_vec(), width));
                }
            }
            b"color" if part == Part::Font => {
                if let Some(paint) = current.as_mut() {
                    paint.font_color = dxf_color(&element, palette);
                }
            }
            b"color" if part == Part::Border => {
                if let Some((side_name, width)) = side.take() {
                    let color = dxf_color(&element, palette);
                    set_side(current.as_mut(), &side_name, width.map(|w| (w, color)));
                }
            }
            _ => {}
        }
    }
    dxfs
}

fn set_side(paint: Option<&mut DxfPaint>, side: &[u8], value: DxfSide) {
    let Some(paint) = paint else {
        return;
    };
    let slot: &mut DxfSide = match side {
        b"left" => &mut paint.left,
        b"right" => &mut paint.right,
        b"top" => &mut paint.top,
        b"bottom" => &mut paint.bottom,
        b"horizontal" => &mut paint.horizontal,
        _ => &mut paint.vertical,
    };
    *slot = value;
}

/// The paint one custom style lays over a table, from its elements' formats.
///
/// The whole-table format fills the body and rules the table: its outer
/// sides frame it, its `horizontal` and `vertical` sides rule between rows
/// and columns. The header row takes its own fill, font colour and weight,
/// the totals row its fill, the row stripes their fills. Column stripes and
/// first/last-column formats are not printed (unmeasured).
fn custom_style_paint(elements: &HashMap<String, DxfPaint>) -> TableStylePaint {
    let whole: DxfPaint = elements.get("wholeTable").copied().unwrap_or_default();
    let header: Option<DxfPaint> = elements.get("headerRow").copied();
    let width = |side: DxfSide| side.map(|(width, _)| width);
    let header_bottom: DxfSide = header.and_then(|header| header.bottom);
    let extent = RuleExtent {
        top: width(whole.top),
        under_header: width(header_bottom.or(whole.horizontal)),
        between_body: width(whole.horizontal),
        foot: width(whole.bottom),
        left_edge: width(whole.left),
        right_edge: width(whole.right),
        between_columns: width(whole.vertical),
    };
    // The built-in rules carry one colour; a style ruling in several takes
    // its frame's.
    let rule_color: Option<Color> = [
        whole.top,
        whole.bottom,
        whole.left,
        whole.right,
        whole.horizontal,
        whole.vertical,
        header_bottom,
    ]
    .into_iter()
    .flatten()
    .find_map(|(_, color)| color);
    let any_rule: bool = [
        extent.top,
        extent.under_header,
        extent.between_body,
        extent.foot,
        extent.left_edge,
        extent.right_edge,
        extent.between_columns,
    ]
    .iter()
    .any(Option::is_some);
    let fill_of = |name: &str| elements.get(name).and_then(|paint| paint.fill);
    TableStylePaint {
        body: whole.fill,
        stripe: fill_of("firstRowStripe"),
        second_stripe: fill_of("secondRowStripe"),
        total_row: fill_of("totalRow"),
        rule: any_rule.then(|| TableRule {
            color: rule_color.unwrap_or(Color::black()),
            extent,
        }),
        header: header.and_then(|header| {
            header.fill.map(|fill| HeaderPaint {
                fill,
                text: header
                    .font_color
                    .or(whole.font_color)
                    .unwrap_or(Color::black()),
            })
        }),
        header_bold: Some(
            header
                .and_then(|header| header.bold)
                .or(whole.bold)
                .unwrap_or(false),
        ),
    }
}

/// Every custom table style `styles.xml` defines, by name.
pub(super) fn custom_table_styles(styles_xml: &str, palette: &StylePalette) -> CustomTableStyles {
    if !styles_xml.contains("tableStyleElement") {
        return CustomTableStyles::new();
    }
    let dxfs: Vec<DxfPaint> = parse_dxfs(styles_xml, palette);
    let mut styles: CustomTableStyles = CustomTableStyles::new();
    let mut reader = Reader::from_str(styles_xml);
    let mut current: Option<(String, HashMap<String, DxfPaint>)> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.local_name().as_ref() == b"tableStyle" => {
                current = get_attr_str(&e, b"name").map(|name| (name, HashMap::new()));
            }
            Ok(Event::Empty(e)) if e.local_name().as_ref() == b"tableStyleElement" => {
                if let Some((_, elements)) = current.as_mut()
                    && let Some(kind) = get_attr_str(&e, b"type")
                {
                    let paint: DxfPaint = get_attr_str(&e, b"dxfId")
                        .and_then(|id| id.parse::<usize>().ok())
                        .and_then(|id| dxfs.get(id).copied())
                        .unwrap_or_default();
                    elements.insert(kind, paint);
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == b"tableStyle" => {
                if let Some((name, elements)) = current.take() {
                    styles.insert(name, custom_style_paint(&elements));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    styles
}
