use super::custom_geometry::append_sampled_arc;
use super::effects::{read_effects, wrap_group_in_effects};
use super::group_frame::GroupFrame;
use super::placeholders::PlaceholderGeometryMap;
use super::*;
use crate::ir::{Effects, LineEnd, LineEndKind, Subpath};

/// Map an `a:prstDash` preset to `BorderLineStyle`, one variant per preset.
///
/// The mapping is injective on purpose. It used to bucket presets by rough
/// appearance, which merged rhythms that differ by more than a factor of two
/// (`lgDash` 8w on against `sysDash` 3w on) and put `lgDashDot` — a
/// long-dash-dot — into the dot bucket, so it rendered as dots (issue #758).
pub(in crate::parser) fn pptx_dash_to_border_style(val: &str) -> BorderLineStyle {
    match val {
        "dot" => BorderLineStyle::Dotted,
        "sysDot" => BorderLineStyle::SystemDot,
        "dash" => BorderLineStyle::Dashed,
        "sysDash" => BorderLineStyle::SystemDash,
        "lgDash" => BorderLineStyle::LargeDash,
        "dashDot" => BorderLineStyle::DashDot,
        "sysDashDot" => BorderLineStyle::SystemDashDot,
        "lgDashDot" => BorderLineStyle::LargeDashDot,
        "sysDashDotDot" => BorderLineStyle::SystemDashDotDot,
        "lgDashDotDot" => BorderLineStyle::LargeDashDotDot,
        "solid" => BorderLineStyle::Solid,
        _ => BorderLineStyle::Solid,
    }
}

/// Add one `<a:ds>` of an `<a:custDash>` to a line's style.
pub(super) fn with_custom_dash(style: BorderLineStyle, dash: &BytesStart<'_>) -> BorderLineStyle {
    let mut stated: [u16; 8] = match style {
        BorderLineStyle::Custom(stated) => stated,
        _ => [0; 8],
    };
    // Lengths are shares of the line's width: thousandths of a per cent, or in
    // strict files a number with its per cent sign.
    let length = |name: &[u8]| {
        let stated: String = get_attr_str(dash, name).unwrap_or_default();
        let share: f64 = match stated.strip_suffix('%') {
            Some(percent) => percent.parse().unwrap_or(0.0),
            None => stated.parse().unwrap_or(0.0) / 1_000.0,
        };
        share.clamp(0.0, f64::from(u16::MAX)) as u16
    };
    if let Some(slot) = stated.chunks_mut(2).find(|pair| *pair == [0, 0]) {
        slot.copy_from_slice(&[length(b"d"), length(b"sp")]);
    }
    BorderLineStyle::Custom(stated)
}

fn is_own_fill(name: &[u8]) -> bool {
    matches!(
        name,
        b"solidFill" | b"gradFill" | b"pattFill" | b"blipFill" | b"noFill"
    )
}

/// Parse a `<p:grpSp>` group shape from the reader.
///
/// Called right after the `<p:grpSp>` start tag has been consumed.
/// Reads through the group's header sections (`nvGrpSpPr`, `grpSpPr`),
/// extracts the coordinate transform, then slices the original XML to
/// get the child shapes, and recursively parses their already-selected XML.
pub(super) fn parse_group_shape<'a>(
    reader: &mut Reader<&[u8]>,
    xml: &str,
    ctx: &SlideParseContext<'a>,
    placeholder_geometry: Option<&PlaceholderGeometryMap>,
) -> Result<(Vec<FixedElement>, Vec<ConvertWarning>), ConvertError> {
    let mut frame = GroupFrame::default();
    let mut hidden: bool = false;
    let mut effects = Effects::default();
    let mut in_xfrm = false;
    let mut header_depth: usize = 0;
    let mut children_start = reader.buffer_position() as usize;
    // The group's own fill, which its shapes may ask for (`a:grpFill`).
    let mut fill: Option<&str> = None;
    let mut fill_from: usize = 0;

    // Phase 1: Read nvGrpSpPr and grpSpPr sections, extracting the transform.
    loop {
        let position = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                name if header_depth == 1 && is_own_fill(name) => {
                    fill_from = position;
                    header_depth += 1;
                }
                b"nvGrpSpPr" if header_depth == 0 => header_depth = 1,
                b"grpSpPr" if header_depth == 0 => header_depth = 1,
                b"xfrm" if header_depth == 1 => {
                    in_xfrm = true;
                    frame.read_transform(e);
                }
                b"cNvPr" if header_depth == 1 => {
                    hidden = is_hidden_drawing(e);
                    header_depth += 1;
                }
                // Reads the list's end too.
                b"effectLst" if header_depth == 1 => {
                    effects = read_effects(reader, ctx.theme, ctx.color_map);
                }
                _ if header_depth > 0 => header_depth += 1,
                _ => break,
            },
            Ok(Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"grpSpPr" if header_depth == 0 => {
                    children_start = reader.buffer_position() as usize;
                    break;
                }
                b"cNvPr" if header_depth == 1 => hidden = is_hidden_drawing(e),
                b"off" if in_xfrm => {
                    frame.off = emu_pair(e, b"x", b"y");
                }
                b"ext" if in_xfrm => {
                    frame.ext = emu_pair(e, b"cx", b"cy");
                }
                b"chOff" if in_xfrm => {
                    frame.child_off = emu_pair(e, b"x", b"y");
                }
                b"chExt" if in_xfrm => {
                    frame.child_ext = emu_pair(e, b"cx", b"cy");
                }
                _ => {}
            },
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"xfrm" if in_xfrm => in_xfrm = false,
                b"grpSpPr" if header_depth == 1 => {
                    children_start = reader.buffer_position() as usize;
                    break;
                }
                b"nvGrpSpPr" if header_depth == 1 => header_depth = 0,
                name if header_depth == 2 && is_own_fill(name) => {
                    fill = xml.get(fill_from..reader.buffer_position() as usize);
                    header_depth -= 1;
                }
                _ if header_depth > 1 => header_depth -= 1,
                b"grpSp" => return Ok((Vec::new(), Vec::new())),
                _ => {}
            },
            Ok(Event::Eof) => return Ok((Vec::new(), Vec::new())),
            Err(error) => {
                return Err(crate::parser::parse_err(format!(
                    "XML error in group shape: {error}"
                )));
            }
            _ => {}
        }
    }

    // Phase 2: Skip to </p:grpSp>, recording where the children end and which
    // of them, groups included, take this group's fill.
    let mut group_depth: usize = 1;
    let mut in_inner_header: bool = false;
    let mut states_fill: bool = false;
    let mut children_xml = String::new();
    // What the copies of the fill may add, however many shapes take it.
    const MAX_COPIED_FILLS: usize = 4 << 20;
    let mut fill_room: usize = MAX_COPIED_FILLS;
    let mut take_room = |fill: &&str| {
        let left: Option<usize> = fill_room.checked_sub(fill.len());
        fill_room = left.unwrap_or(fill_room);
        left.is_some()
    };
    let mut copied: usize = children_start;
    loop {
        let position = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"grpSp" => {
                group_depth += 1;
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"grpSpPr" => {
                in_inner_header = group_depth == 2;
                states_fill = false;
            }
            Ok(Event::Start(ref e) | Event::Empty(ref e))
                if in_inner_header && is_own_fill(e.local_name().as_ref()) =>
            {
                states_fill = true;
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"grpSpPr" => {
                // A group that says nothing hands on the fill around it.
                if in_inner_header
                    && !states_fill
                    && let Some(fill) = fill.filter(&mut take_room)
                {
                    children_xml.push_str(&xml[copied..position]);
                    children_xml.push_str(fill);
                    copied = position;
                }
                in_inner_header = false;
            }
            Ok(Event::Empty(ref e))
                if e.local_name().as_ref() == b"grpFill"
                    && (group_depth == 1 || in_inner_header) =>
            {
                states_fill = true;
                if let Some(fill) = fill.filter(&mut take_room) {
                    children_xml.push_str(&xml[copied..position]);
                    children_xml.push_str(fill);
                    copied = reader.buffer_position() as usize;
                }
            }
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"grpSp" => {
                group_depth -= 1;
                if group_depth == 0 {
                    children_xml.push_str(&xml[copied..position]);
                    if hidden || children_xml.trim().is_empty() {
                        return Ok((Vec::new(), Vec::new()));
                    }

                    let wrapped = format!(
                        r#"<r xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">{children_xml}</r>"#
                    );

                    // TODO(#2482): the children's own click actions are dropped here;
                    // carry their link areas out through the group transform.
                    let mut groups: Vec<GroupFrame> = ctx.groups.to_vec();
                    groups.push(frame);
                    let child_ctx = SlideParseContext {
                        groups: &groups,
                        ..*ctx
                    };
                    // Placeholders in a layout's group are shapes to PowerPoint,
                    // which prints them with their prompts.
                    let parsed = super::slides::parse_slide_xml_inner(
                        &wrapped,
                        &child_ctx,
                        false,
                        placeholder_geometry,
                    )?;
                    let elements: Vec<FixedElement> = if ctx.choices.not_powerpoint {
                        parsed.elements
                    } else {
                        wrap_group_in_effects(parsed.elements, effects, &groups)
                    };
                    return Ok((elements, parsed.warnings));
                }
            }
            Ok(Event::Eof) => return Ok((Vec::new(), Vec::new())),
            Err(error) => {
                return Err(crate::parser::parse_err(format!(
                    "XML error in group shape: {error}"
                )));
            }
            _ => {}
        }
    }
}

/// A group's position or extent. A length beyond DrawingML's own range would
/// only lose its precision on the way back to EMU.
fn emu_pair(element: &quick_xml::events::BytesStart, first: &[u8], second: &[u8]) -> (f64, f64) {
    const LIMIT: i64 = 1 << 40;
    let read = |key: &[u8]| get_attr_emu(element, key).unwrap_or(0).clamp(-LIMIT, LIMIT) as f64;
    (read(first), read(second))
}

/// `<p:cNvPr hidden="1">`: PowerPoint leaves the object, and everything a
/// hidden group holds, out of the page.
pub(super) fn is_hidden_drawing(element: &quick_xml::events::BytesStart) -> bool {
    get_attr_str(element, b"hidden").is_some_and(|value| value == "1" || value == "true")
}

/// The same part with nothing in it hidden.
pub(super) fn show_hidden_drawings(xml: &str) -> String {
    let mut reader = Reader::from_str(xml);
    let mut shown = String::with_capacity(xml.len());
    let mut copied: usize = 0;
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(ref e) | Event::Empty(ref e))
                if e.local_name().as_ref() == b"cNvPr" && is_hidden_drawing(e) =>
            {
                let end = reader.buffer_position() as usize;
                // The attribute's own bytes, with the space before them.
                let tag: &str = &xml[start..end];
                let attribute = e.attributes().flatten().find_map(|attribute| {
                    let name = std::str::from_utf8(attribute.key.into_inner()).ok()?;
                    (attribute.key.local_name().as_ref() == b"hidden")
                        .then(|| attribute_span(tag, name))
                        .flatten()
                });
                if let Some(span) = attribute {
                    shown.push_str(&xml[copied..start + span.start]);
                    copied = start + span.end;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    shown.push_str(&xml[copied..]);
    shown
}

/// Where a start tag states an attribute, from the space before its name to
/// its closing quote.
fn attribute_span(tag: &str, name: &str) -> Option<std::ops::Range<usize>> {
    let bytes = tag.as_bytes();
    let mut quote: Option<u8> = None;
    for (at, &byte) in bytes.iter().enumerate() {
        match quote {
            Some(open) if byte == open => quote = None,
            Some(_) => {}
            None if byte == b'"' || byte == b'\'' => quote = Some(byte),
            None if byte.is_ascii_whitespace() => {
                let Some(rest) = tag[at + 1..].strip_prefix(name) else {
                    continue;
                };
                let value = rest.trim_start().strip_prefix('=').map(str::trim_start);
                if let Some(value) = value
                    && let Some(open) = value.chars().next().filter(|c| matches!(c, '"' | '\''))
                    && let Some(length) = value[1..].find(open)
                {
                    return Some(at..tag.len() - value.len() + length + 2);
                }
            }
            None => {}
        }
    }
    None
}

fn parse_crop_fraction(e: &quick_xml::events::BytesStart, key: &[u8]) -> f64 {
    get_attr_i64(e, key)
        .map(|value| (value as f64 / 100_000.0).clamp(0.0, 1.0))
        .unwrap_or(0.0)
}

pub(in crate::parser) fn parse_src_rect(e: &quick_xml::events::BytesStart) -> Option<ImageCrop> {
    let crop = ImageCrop {
        left: parse_crop_fraction(e, b"l"),
        top: parse_crop_fraction(e, b"t"),
        right: parse_crop_fraction(e, b"r"),
        bottom: parse_crop_fraction(e, b"b"),
    };
    (!crop.is_empty()).then_some(crop)
}

/// What a shape without any width is divided by: a corner that is no number
/// would lose the whole document.
const LEAST_EXTENT_PT: f64 = 1.0e-6;

/// Map a PPTX preset geometry name to an IR ShapeKind.
///
/// `flip_h`/`flip_v` from `<a:xfrm>` reverse the line endpoint direction,
/// which matters for connectors drawn right-to-left or bottom-to-top.
#[allow(clippy::too_many_arguments)]
pub(crate) fn prst_to_shape_kind(
    prst: &str,
    width: f64,
    height: f64,
    flip_h: bool,
    flip_v: bool,
    head_end: ArrowHead,
    tail_end: ArrowHead,
    adj_values: &[f64],
) -> ShapeKind {
    match prst {
        "ellipse" => ShapeKind::Ellipse,
        "bracePair" => brace_pair(width, height, adj_values).unwrap_or(ShapeKind::Rectangle),
        "line" | "straightConnector1" => {
            let (x1, y1, x2, y2) = line_endpoints(width, height, flip_h, flip_v);
            ShapeKind::Line {
                x1,
                y1,
                x2,
                y2,
                head_end,
                tail_end,
            }
        }
        // Bent connectors: L-shaped or Z-shaped paths
        "bentConnector2" => {
            let points: Vec<(f64, f64)> = bent_connector2_points(width, height, flip_h, flip_v);
            ShapeKind::Polyline {
                points,
                head_end,
                tail_end,
            }
        }
        "bentConnector3" => {
            let adj: f64 = adj_values.first().copied().unwrap_or(50_000.0) / 100_000.0;
            let points: Vec<(f64, f64)> =
                bent_connector3_points(width, height, flip_h, flip_v, adj);
            ShapeKind::Polyline {
                points,
                head_end,
                tail_end,
            }
        }
        "bentConnector4" | "bentConnector5" => {
            let adj1: f64 = adj_values.first().copied().unwrap_or(50_000.0) / 100_000.0;
            let adj2: f64 = adj_values.get(1).copied().unwrap_or(50_000.0) / 100_000.0;
            let points: Vec<(f64, f64)> =
                bent_connector4_points(width, height, flip_h, flip_v, adj1, adj2);
            ShapeKind::Polyline {
                points,
                head_end,
                tail_end,
            }
        }
        // Curved connectors: approximated as bent for now
        "curvedConnector2" | "curvedConnector3" | "curvedConnector4" | "curvedConnector5" => {
            let (x1, y1, x2, y2) = line_endpoints(width, height, flip_h, flip_v);
            ShapeKind::Line {
                x1,
                y1,
                x2,
                y2,
                head_end,
                tail_end,
            }
        }
        // roundRect: the corner radius is the adj value as a fraction of the
        // short side (100k units, OOXML default 16667); it was hardcoded to
        // 0.1, over-rounding nearly-square cards (issue #361).
        "roundRect" => ShapeKind::RoundedRectangle {
            radius_fraction: (adj_values.first().copied().unwrap_or(16_667.0) / 100_000.0)
                .clamp(0.0, 0.5),
        },
        "pie" => pie_sector(width, height, adj_values).unwrap_or(ShapeKind::Rectangle),
        "wedgeRectCallout" => wedge_rect_callout(width, height, adj_values),
        "wedgeRoundRectCallout" => {
            wedge_round_rect_callout(width, height, adj_values).unwrap_or(ShapeKind::Rectangle)
        }
        // homePlate: pentagon arrow tab (rect with pointed right edge)
        "homePlate" => {
            let adj: f64 = adj_values.first().copied().unwrap_or(50_000.0);
            let ss: f64 = width.min(height);
            let dx: f64 = (adj / 100_000.0 * ss).clamp(0.0, width.max(0.0));
            let notch_x: f64 = (width - dx) / width.max(LEAST_EXTENT_PT);
            ShapeKind::Polygon {
                vertices: vec![
                    (0.0, 0.0),
                    (notch_x, 0.0),
                    (1.0, 0.5),
                    (notch_x, 1.0),
                    (0.0, 1.0),
                ],
            }
        }
        // chevron: arrow band with a pointed right edge and a matching notch
        // cut into the left edge (timeline steps); rendered as a plain
        // rectangle before (issue #358).
        "chevron" => {
            let adj: f64 = adj_values.first().copied().unwrap_or(50_000.0);
            let ss: f64 = width.min(height);
            let dx: f64 = (adj / 100_000.0 * ss).clamp(0.0, width.max(0.0));
            let notch_x: f64 = dx / width.max(LEAST_EXTENT_PT);
            let shoulder_x: f64 = ((width - dx) / width.max(LEAST_EXTENT_PT)).max(0.0);
            ShapeKind::Polygon {
                vertices: vec![
                    (0.0, 0.0),
                    (shoulder_x, 0.0),
                    (1.0, 0.5),
                    (shoulder_x, 1.0),
                    (0.0, 1.0),
                    (notch_x, 0.5),
                ],
            }
        }
        "triangle" => {
            let apex: f64 = adj_values.first().copied().unwrap_or(50_000.0) / 100_000.0;
            ShapeKind::Polygon {
                vertices: vec![(apex.clamp(0.0, 1.0), 0.0), (1.0, 1.0), (0.0, 1.0)],
            }
        }
        "rtTriangle" => ShapeKind::Polygon {
            vertices: vec![(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
        },
        "diamond" => ShapeKind::Polygon {
            vertices: vec![(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)],
        },
        "pentagon" => ShapeKind::Polygon {
            vertices: regular_polygon_vertices(5),
        },
        "hexagon" => ShapeKind::Polygon {
            vertices: regular_polygon_vertices(6),
        },
        "octagon" => ShapeKind::Polygon {
            vertices: regular_polygon_vertices(8),
        },
        "rightArrow" | "arrow" => ShapeKind::Polygon {
            vertices: arrow_vertices(ArrowDir::Right, width, height, adj_values),
        },
        "leftArrow" => ShapeKind::Polygon {
            vertices: arrow_vertices(ArrowDir::Left, width, height, adj_values),
        },
        "upArrow" => ShapeKind::Polygon {
            vertices: arrow_vertices(ArrowDir::Up, width, height, adj_values),
        },
        "downArrow" => ShapeKind::Polygon {
            vertices: arrow_vertices(ArrowDir::Down, width, height, adj_values),
        },
        "star4" => ShapeKind::Polygon {
            vertices: star4_vertices(adj_values),
        },
        "star5" => ShapeKind::Polygon {
            vertices: star5_vertices(adj_values),
        },
        "star6" => ShapeKind::Polygon {
            vertices: star6_vertices(adj_values),
        },
        _ => ShapeKind::Rectangle,
    }
}

/// Build the ECMA-376 `pie` preset from its two polar adjustment angles.
///
/// DrawingML measures an ellipse angle along a ray from its centre. The
/// parametric angle used to sample that ellipse differs when width and height
/// do, so a direct `(rx * cos(angle), ry * sin(angle))` distorts non-square
/// sectors. The preset's `cat2`/`sat2` guides perform this same conversion.
fn pie_sector(width: f64, height: f64, adj_values: &[f64]) -> Option<ShapeKind> {
    if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
        return None;
    }

    const FULL_CIRCLE_UNITS: f64 = 21_600_000.0;
    const MAX_ANGLE_UNITS: f64 = FULL_CIRCLE_UNITS - 1.0;
    const UNITS_PER_DEGREE: f64 = 60_000.0;

    let adjustment = |index: usize, default: f64| -> f64 {
        adj_values
            .get(index)
            .copied()
            .filter(|value| value.is_finite())
            .unwrap_or(default)
            .clamp(0.0, MAX_ANGLE_UNITS)
    };
    let start_angle_units: f64 = adjustment(0, 0.0);
    let end_angle_units: f64 = adjustment(1, 16_200_000.0);
    let raw_swing_units: f64 = end_angle_units - start_angle_units;
    let swing_units: f64 = if raw_swing_units > 0.0 {
        raw_swing_units
    } else {
        raw_swing_units + FULL_CIRCLE_UNITS
    };

    let radius_x: f64 = width / 2.0;
    let radius_y: f64 = height / 2.0;
    let ray_to_parametric = |angle_units: f64| -> f64 {
        let ray_angle: f64 = (angle_units / UNITS_PER_DEGREE).to_radians();
        (radius_x * ray_angle.sin())
            .atan2(radius_y * ray_angle.cos())
            .rem_euclid(std::f64::consts::TAU)
    };

    let start_parametric: f64 = ray_to_parametric(start_angle_units);
    let end_parametric: f64 = ray_to_parametric(start_angle_units + swing_units);
    let mut parametric_swing: f64 =
        (end_parametric - start_parametric).rem_euclid(std::f64::consts::TAU);
    if swing_units == FULL_CIRCLE_UNITS {
        parametric_swing = std::f64::consts::TAU;
    }

    let centre: (f64, f64) = (radius_x, radius_y);
    let mut vertices: Vec<(f64, f64)> = vec![(
        centre.0 + radius_x * start_parametric.cos(),
        centre.1 + radius_y * start_parametric.sin(),
    )];
    append_sampled_arc(
        &mut vertices,
        radius_x,
        radius_y,
        start_parametric.to_degrees() * UNITS_PER_DEGREE,
        parametric_swing.to_degrees() * UNITS_PER_DEGREE,
    );
    vertices.push(centre);

    Some(ShapeKind::Path {
        subpaths: vec![Subpath::closed_outline(
            vertices
                .into_iter()
                .map(|(x, y)| (x / width, y / height))
                .collect(),
        )],
    })
}

/// Annex D bracePair uses four quarter circles per side. Its radius follows
/// the short side, not the bounding box's aspect ratio.
fn brace_pair(width: f64, height: f64, adjustments: &[f64]) -> Option<ShapeKind> {
    if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
        return None;
    }
    let adjustment = adjustments
        .first()
        .copied()
        .filter(|value| value.is_finite())
        .unwrap_or(8333.0)
        .clamp(0.0, 25000.0);
    let radius = width.min(height) * adjustment / 100000.0;
    let mut left = vec![(2.0 * radius, height)];
    append_sampled_arc(&mut left, radius, radius, 5400000.0, 5400000.0);
    left.push((radius, height / 2.0 + radius));
    append_sampled_arc(&mut left, radius, radius, 0.0, -5400000.0);
    append_sampled_arc(&mut left, radius, radius, 5400000.0, -5400000.0);
    left.push((radius, radius));
    append_sampled_arc(&mut left, radius, radius, 10800000.0, 5400000.0);
    let left: Vec<(f64, f64)> = left
        .into_iter()
        .map(|(x, y)| (x / width, y / height))
        .collect();
    let right = left.iter().rev().map(|&(x, y)| (1.0 - x, y)).collect();
    Some(ShapeKind::Path {
        subpaths: vec![Subpath::open_outline(left), Subpath::open_outline(right)],
    })
}

/// The brace preset's fill joins the two sides, but its stroke must not draw
/// the joining top/bottom edges. Separate paint elements preserve both paths.
pub(super) fn separate_brace_pair_fill(elements: &mut Vec<FixedElement>) {
    let Some(element) = elements.first() else {
        return;
    };
    let FixedElementKind::Shape(shape) = &element.kind else {
        return;
    };
    let ShapeKind::Path { subpaths } = &shape.kind else {
        return;
    };
    if shape.fill.is_none() && shape.gradient_fill.is_none() && shape.pattern_fill.is_none() {
        return;
    }
    let vertices = subpaths
        .iter()
        .flat_map(|path| path.vertices.iter().copied())
        .collect();
    let mut fill_element = element.clone();
    if let FixedElementKind::Shape(fill) = &mut fill_element.kind {
        fill.kind = ShapeKind::Path {
            subpaths: vec![Subpath::closed_outline(vertices)],
        };
        fill.stroke = None;
    }
    if let FixedElementKind::Shape(outline) = &mut elements[0].kind {
        outline.fill = None;
        outline.gradient_fill = None;
        outline.pattern_fill = None;
        outline.shadow = None;
    }
    elements.insert(0, fill_element);
}

/// The ECMA-376 `wedgeRectCallout` preset outline: a rectangle whose nearest
/// side runs out to the tip `adj1` and `adj2` place from its middle.
fn wedge_rect_callout(width: f64, height: f64, adj_values: &[f64]) -> ShapeKind {
    let adjust = |index: usize, otherwise: f64| {
        adj_values.get(index).copied().unwrap_or(otherwise) / 100_000.0
    };
    let (dx, dy): (f64, f64) = (adjust(0, -20_833.0), adjust(1, 62_500.0));
    let tip: (f64, f64) = (0.5 + dx, 0.5 + dy);
    let root = |ahead: bool| {
        if ahead {
            (7.0 / 12.0, 10.0 / 12.0)
        } else {
            (2.0 / 12.0, 5.0 / 12.0)
        }
    };
    let ((x1, x2), (y1, y2)) = (root(dx > 0.0), root(dy > 0.0));
    let on_level: bool = width > 0.0 && height > 0.0 && dy.abs() > dx.abs();
    let mut vertices: Vec<(f64, f64)> = vec![(0.0, 0.0)];
    if on_level && dy <= 0.0 {
        vertices.extend([(x1, 0.0), tip, (x2, 0.0)]);
    }
    vertices.push((1.0, 0.0));
    if !on_level && dx > 0.0 {
        vertices.extend([(1.0, y1), tip, (1.0, y2)]);
    }
    vertices.push((1.0, 1.0));
    if on_level && dy > 0.0 {
        vertices.extend([(x2, 1.0), tip, (x1, 1.0)]);
    }
    vertices.push((0.0, 1.0));
    if !on_level && dx <= 0.0 {
        vertices.extend([(0.0, y2), tip, (0.0, y1)]);
    }
    ShapeKind::Polygon { vertices }
}

/// Build the ECMA-376 `wedgeRoundRectCallout` preset outline.
///
/// The preset carries candidate wedge points on all four sides. Its `dz`
/// guide compares the vertical tip distance with the aspect-ratio-adjusted
/// horizontal distance to choose which edge receives the adjustable wedge;
/// degenerate adjustments may leave that wedge on or inside the body.
fn wedge_round_rect_callout(width: f64, height: f64, adj_values: &[f64]) -> Option<ShapeKind> {
    if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
        return None;
    }

    let adjustment = |index: usize, default: f64| -> f64 {
        adj_values
            .get(index)
            .copied()
            .filter(|value| value.is_finite())
            .unwrap_or(default)
    };
    let choose = |condition: f64, positive: f64, non_positive: f64| -> f64 {
        if condition > 0.0 {
            positive
        } else {
            non_positive
        }
    };

    let dx_pos: f64 = width * adjustment(0, -20_833.0) / 100_000.0;
    let dy_pos: f64 = height * adjustment(1, 62_500.0) / 100_000.0;
    let x_pos: f64 = width / 2.0 + dx_pos;
    let y_pos: f64 = height / 2.0 + dy_pos;
    let diagonal_x: f64 = dx_pos * height / width;
    let distance_difference: f64 = dy_pos.abs() - diagonal_x.abs();

    let x1: f64 = width * choose(dx_pos, 7.0, 2.0) / 12.0;
    let x2: f64 = width * choose(dx_pos, 10.0, 5.0) / 12.0;
    let y1: f64 = height * choose(dy_pos, 7.0, 2.0) / 12.0;
    let y2: f64 = height * choose(dy_pos, 10.0, 5.0) / 12.0;

    let left_wedge_x: f64 = choose(distance_difference, 0.0, choose(dx_pos, 0.0, x_pos));
    let top_wedge_x: f64 = choose(distance_difference, choose(dy_pos, x1, x_pos), x1);
    let right_wedge_x: f64 = choose(distance_difference, width, choose(dx_pos, x_pos, width));
    let bottom_wedge_x: f64 = choose(distance_difference, choose(dy_pos, x_pos, x1), x1);
    let left_wedge_y: f64 = choose(distance_difference, y1, choose(dx_pos, y1, y_pos));
    let top_wedge_y: f64 = choose(distance_difference, choose(dy_pos, 0.0, y_pos), 0.0);
    let right_wedge_y: f64 = choose(distance_difference, y1, choose(dx_pos, y_pos, y1));
    let bottom_wedge_y: f64 = choose(distance_difference, choose(dy_pos, y_pos, height), height);

    let radius: f64 = width.min(height) * adjustment(2, 16_667.0).max(0.0) / 100_000.0;
    let mut vertices: Vec<(f64, f64)> = Vec::with_capacity(80);
    vertices.push((0.0, radius));
    append_sampled_arc(&mut vertices, radius, radius, 10_800_000.0, 5_400_000.0);
    vertices.extend([
        (x1, 0.0),
        (top_wedge_x, top_wedge_y),
        (x2, 0.0),
        (width - radius, 0.0),
    ]);
    append_sampled_arc(&mut vertices, radius, radius, 16_200_000.0, 5_400_000.0);
    vertices.extend([
        (width, y1),
        (right_wedge_x, right_wedge_y),
        (width, y2),
        (width, height - radius),
    ]);
    append_sampled_arc(&mut vertices, radius, radius, 0.0, 5_400_000.0);
    vertices.extend([
        (x2, height),
        (bottom_wedge_x, bottom_wedge_y),
        (x1, height),
        (radius, height),
    ]);
    append_sampled_arc(&mut vertices, radius, radius, 5_400_000.0, 5_400_000.0);
    vertices.extend([(0.0, y2), (left_wedge_x, left_wedge_y), (0.0, y1)]);

    Some(ShapeKind::Path {
        subpaths: vec![Subpath::closed_outline(
            vertices
                .into_iter()
                .map(|(x, y)| (x / width, y / height))
                .collect(),
        )],
    })
}

/// Return the edge insets of a preset geometry's DrawingML text rectangle,
/// in points relative to the shape box.
///
/// The caller uses this rectangle for the text overlay and still applies the
/// margins from `<a:bodyPr>` inside it. Preset text rectangles are
/// shape-specific guide formulas; keep each supported preset tied to that
/// formula rather than approximating it from the rendered path.
pub(crate) fn preset_text_rect_insets(
    prst: &str,
    width: f64,
    height: f64,
    adj_values: &[f64],
) -> Option<Insets> {
    match prst {
        // ECMA-376 presetShapeDefinitions.xml defines pentagon's text rect as
        // l=x2, t=it, r=x3, b=y2. Evaluate the same guide formulas here so
        // vertical anchors act inside the pentagon instead of on its sloped
        // boundary (issues #286 and #676).
        "pentagon" => {
            let swd2 = width / 2.0 * 1.051_46;
            let shd2 = height / 2.0 * 1.105_57;
            let svc = height / 2.0 * 1.105_57;
            let dx1 = swd2 * 18.0_f64.to_radians().cos();
            let dx2 = swd2 * 306.0_f64.to_radians().cos();
            let dy1 = shd2 * 18.0_f64.to_radians().sin();
            let dy2 = shd2 * 306.0_f64.to_radians().sin();
            let x2 = width / 2.0 - dx2;
            let x3 = width / 2.0 + dx2;
            let y1 = svc - dy1;
            let y2 = svc - dy2;
            let inset_top = if dx1.abs() > f64::EPSILON {
                y1 * dx2 / dx1
            } else {
                0.0
            };

            Some(Insets {
                left: x2.max(0.0),
                top: inset_top.max(0.0),
                right: (width - x3).max(0.0),
                bottom: (height - y2).max(0.0),
            })
        }
        // ECMA-376 presetShapeDefinitions.xml defines the rounded callout's
        // corner radius as `ss * adj3 / 100000`, then its text rectangle as
        // l=t=radius*29289/100000 and r/b inset by the same amount. The
        // callout tail adjustments (adj1/adj2) do not affect that rectangle
        // (issue #1304).
        "wedgeRoundRectCallout" => {
            let radius = width.min(height)
                * adj_values.get(2).copied().unwrap_or(16_667.0).max(0.0)
                / 100_000.0;
            let inset = radius * 29_289.0 / 100_000.0;
            Some(Insets {
                left: inset,
                top: inset,
                right: inset,
                bottom: inset,
            })
        }
        _ => None,
    }
}

enum ArrowDir {
    Right,
    Left,
    Up,
    Down,
}

/// Generate vertices for a regular polygon inscribed in the unit square (0–1).
fn regular_polygon_vertices(n: usize) -> Vec<(f64, f64)> {
    let mut vertices = Vec::with_capacity(n);
    for i in 0..n {
        let angle = -std::f64::consts::FRAC_PI_2 + 2.0 * std::f64::consts::PI * i as f64 / n as f64;
        let x = 0.5 + 0.5 * angle.cos();
        let y = 0.5 + 0.5 * angle.sin();
        vertices.push((x, y));
    }
    // Preset geometries fill the whole shape box; the inscribed-circle
    // vertices leave slack on the flat sides (a pentagon only reaches ~90%
    // height), printing the shape smaller than PowerPoint (issue #319).
    let min_x = vertices.iter().map(|v| v.0).fold(f64::MAX, f64::min);
    let max_x = vertices.iter().map(|v| v.0).fold(f64::MIN, f64::max);
    let min_y = vertices.iter().map(|v| v.1).fold(f64::MAX, f64::min);
    let max_y = vertices.iter().map(|v| v.1).fold(f64::MIN, f64::max);
    let span_x = (max_x - min_x).max(f64::EPSILON);
    let span_y = (max_y - min_y).max(f64::EPSILON);
    vertices
        .into_iter()
        .map(|(x, y)| ((x - min_x) / span_x, (y - min_y) / span_y))
        .collect()
}

/// Generate arrow polygon vertices (7-point arrow) in normalized coordinates.
fn arrow_vertices(dir: ArrowDir, width: f64, height: f64, adj_values: &[f64]) -> Vec<(f64, f64)> {
    let width = width.max(0.0);
    let height = height.max(0.0);
    let short_side = width.min(height);
    let (length, cross) = match dir {
        ArrowDir::Right | ArrowDir::Left => (width, height),
        ArrowDir::Up | ArrowDir::Down => (height, width),
    };
    // The shaft is a share of the arrow's breadth, the head one of its short side.
    let shaft_thickness =
        (adj_values.first().copied().unwrap_or(50_000.0) * cross / 100_000.0).clamp(0.0, cross);
    let head_length = (adj_values.get(1).copied().unwrap_or(50_000.0) * short_side / 100_000.0)
        .clamp(0.0, length);
    let shaft_half = if cross > f64::EPSILON {
        shaft_thickness / (2.0 * cross)
    } else {
        0.0
    };
    let shoulder = if length > f64::EPSILON {
        (length - head_length) / length
    } else {
        0.0
    };
    let right: Vec<(f64, f64)> = vec![
        (0.0, 0.5 - shaft_half),
        (shoulder, 0.5 - shaft_half),
        (shoulder, 0.0),
        (1.0, 0.5),
        (shoulder, 1.0),
        (shoulder, 0.5 + shaft_half),
        (0.0, 0.5 + shaft_half),
    ];
    match dir {
        ArrowDir::Right => right,
        ArrowDir::Left => right.into_iter().map(|(x, y)| (1.0 - x, y)).collect(),
        ArrowDir::Up => right.into_iter().map(|(x, y)| (y, 1.0 - x)).collect(),
        ArrowDir::Down => right.into_iter().map(|(x, y)| (1.0 - y, x)).collect(),
    }
}

fn star_adjustment(adj_values: &[f64], default: f64) -> f64 {
    adj_values
        .first()
        .copied()
        .unwrap_or(default)
        .clamp(0.0, 50_000.0)
}

/// Evaluate the DrawingML `star4` preset guides in normalized coordinates.
fn star4_vertices(adj_values: &[f64]) -> Vec<(f64, f64)> {
    let a = star_adjustment(adj_values, 12_500.0);
    let iwd2 = 0.5 * a / 50_000.0;
    let ihd2 = 0.5 * a / 50_000.0;
    let sdx = iwd2 * 45.0_f64.to_radians().cos();
    let sdy = ihd2 * 45.0_f64.to_radians().sin();

    vec![
        (0.0, 0.5),
        (0.5 - sdx, 0.5 - sdy),
        (0.5, 0.0),
        (0.5 + sdx, 0.5 - sdy),
        (1.0, 0.5),
        (0.5 + sdx, 0.5 + sdy),
        (0.5, 1.0),
        (0.5 - sdx, 0.5 + sdy),
    ]
}

/// Evaluate the DrawingML `star5` preset guides in normalized coordinates.
fn star5_vertices(adj_values: &[f64]) -> Vec<(f64, f64)> {
    let a = star_adjustment(adj_values, 19_098.0);
    let swd2 = 0.5 * 1.051_46;
    let shd2 = 0.5 * 1.105_57;
    let svc = 0.5 * 1.105_57;

    let dx1 = swd2 * 18.0_f64.to_radians().cos();
    let dx2 = swd2 * 306.0_f64.to_radians().cos();
    let dy1 = shd2 * 18.0_f64.to_radians().sin();
    let dy2 = shd2 * 306.0_f64.to_radians().sin();
    let x1 = 0.5 - dx1;
    let x2 = 0.5 - dx2;
    let x3 = 0.5 + dx2;
    let x4 = 0.5 + dx1;
    let y1 = svc - dy1;
    let y2 = svc - dy2;

    let iwd2 = swd2 * a / 50_000.0;
    let ihd2 = shd2 * a / 50_000.0;
    let sdx1 = iwd2 * 342.0_f64.to_radians().cos();
    let sdx2 = iwd2 * 54.0_f64.to_radians().cos();
    let sdy1 = ihd2 * 54.0_f64.to_radians().sin();
    let sdy2 = ihd2 * 342.0_f64.to_radians().sin();
    let sx1 = 0.5 - sdx1;
    let sx2 = 0.5 - sdx2;
    let sx3 = 0.5 + sdx2;
    let sx4 = 0.5 + sdx1;
    let sy1 = svc - sdy1;
    let sy2 = svc - sdy2;
    let sy3 = svc + ihd2;

    vec![
        (x1, y1),
        (sx2, sy1),
        (0.5, 0.0),
        (sx3, sy1),
        (x4, y1),
        (sx4, sy2),
        (x3, y2),
        (0.5, sy3),
        (x2, y2),
        (sx1, sy2),
    ]
}

/// Evaluate the DrawingML `star6` preset guides in normalized coordinates.
fn star6_vertices(adj_values: &[f64]) -> Vec<(f64, f64)> {
    let a = star_adjustment(adj_values, 28_868.0);
    let swd2 = 0.5 * 1.154_70;
    let dx1 = swd2 * 30.0_f64.to_radians().cos();
    let x1 = 0.5 - dx1;
    let x2 = 0.5 + dx1;

    let iwd2 = swd2 * a / 50_000.0;
    let ihd2 = 0.5 * a / 50_000.0;
    let sdx2 = iwd2 / 2.0;
    let sx1 = 0.5 - iwd2;
    let sx2 = 0.5 - sdx2;
    let sx3 = 0.5 + sdx2;
    let sx4 = 0.5 + iwd2;
    let sdy1 = ihd2 * 60.0_f64.to_radians().sin();
    let sy1 = 0.5 - sdy1;
    let sy2 = 0.5 + sdy1;

    vec![
        (x1, 0.25),
        (sx2, sy1),
        (0.5, 0.0),
        (sx3, sy1),
        (x2, 0.25),
        (sx4, 0.5),
        (x2, 0.75),
        (sx3, sy2),
        (0.5, 1.0),
        (sx2, sy2),
        (x1, 0.75),
        (sx1, 0.5),
    ]
}

// ── Connector geometry helpers ──────────────────────────────────────

/// Compute line start/end points within the bounding box, accounting for flips.
///
/// Without flip: (0,0) → (w,h).  With flipH: (w,0) → (0,h).
/// With flipV: (0,h) → (w,0).  Both: (w,h) → (0,0).
fn line_endpoints(width: f64, height: f64, flip_h: bool, flip_v: bool) -> (f64, f64, f64, f64) {
    let (x1, x2): (f64, f64) = if flip_h { (width, 0.0) } else { (0.0, width) };
    let (y1, y2): (f64, f64) = if flip_v { (height, 0.0) } else { (0.0, height) };
    (x1, y1, x2, y2)
}

/// bentConnector2: simple L-shape (one bend).
///
/// Without flip: right then down → (0,0) → (w,0) → (w,h).
fn bent_connector2_points(width: f64, height: f64, flip_h: bool, flip_v: bool) -> Vec<(f64, f64)> {
    let (x1, y1, x2, y2) = line_endpoints(width, height, flip_h, flip_v);
    vec![(x1, y1), (x2, y1), (x2, y2)]
}

/// bentConnector3: Z-shape with one adjustable midpoint.
///
/// `adj` is the fraction (0.0–1.0) along the primary axis where the bend occurs.
/// Without flip: right to adj%, then vertical, then right to end.
fn bent_connector3_points(
    width: f64,
    height: f64,
    flip_h: bool,
    flip_v: bool,
    adj: f64,
) -> Vec<(f64, f64)> {
    let (x1, y1, x2, y2) = line_endpoints(width, height, flip_h, flip_v);
    let mid_x: f64 = x1 + (x2 - x1) * adj;
    vec![(x1, y1), (mid_x, y1), (mid_x, y2), (x2, y2)]
}

/// bentConnector4: S-shape with two adjustable midpoints.
fn bent_connector4_points(
    width: f64,
    height: f64,
    flip_h: bool,
    flip_v: bool,
    adj1: f64,
    adj2: f64,
) -> Vec<(f64, f64)> {
    let (x1, y1, x2, y2) = line_endpoints(width, height, flip_h, flip_v);
    let mid_x: f64 = x1 + (x2 - x1) * adj1;
    let mid_y: f64 = y1 + (y2 - y1) * adj2;
    vec![(x1, y1), (mid_x, y1), (mid_x, mid_y), (x2, mid_y), (x2, y2)]
}

/// Read an `<a:headEnd>` or `<a:tailEnd>`.
///
/// A small, medium or large end is 2, 3 or 5 line widths across or long.
pub(super) fn parse_line_end(element: &quick_xml::events::BytesStart) -> ArrowHead {
    let kind: LineEndKind = match get_attr_str(element, b"type").as_deref() {
        Some("triangle") => LineEndKind::Triangle,
        Some("stealth") => LineEndKind::Stealth,
        Some("diamond") => LineEndKind::Diamond,
        Some("oval") => LineEndKind::Oval,
        Some("arrow") => LineEndKind::Arrow,
        _ => return ArrowHead::None,
    };
    let size = |key: &[u8]| match get_attr_str(element, key).as_deref() {
        Some("sm") => 2,
        Some("lg") => 5,
        _ => 3,
    };
    ArrowHead::Sized(LineEnd {
        kind,
        width: size(b"w"),
        length: size(b"len"),
    })
}
