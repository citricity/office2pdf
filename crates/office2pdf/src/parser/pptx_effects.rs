//! `a:effectLst`, the shadows, glows and reflections of a shape, a picture or
//! a run, and how they wrap a shape's finished elements.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::super::xml_util::{get_attr_i64, get_attr_str};
use super::group_frame::{GroupFrame, Placement, place_in_groups};
use super::theme::{
    ColorMapData, ParsedColor, ThemeData, parse_color_from_empty, parse_shape_gradient_fill,
};
use crate::ir::{
    EffectPose, EffectShadow, EffectedElement, Effects, FixedElement, FixedElementKind, Glow,
    GradientFill, Reflection,
};
use crate::parser::units::emu_to_pt;

fn points(e: &BytesStart<'_>, name: &[u8]) -> f64 {
    emu_to_pt(get_attr_i64(e, name).unwrap_or(0))
}

/// How far an effect reaches. PowerPoint offers at most 150 points; the format
/// allows a radius no bitmap could hold.
fn radius(e: &BytesStart<'_>, name: &[u8]) -> f64 {
    points(e, name).clamp(0.0, 1_000.0)
}

/// A `ST_PositiveFixedPercentage` or the like, as a share of one.
fn share(e: &BytesStart<'_>, name: &[u8], default: f64) -> f64 {
    get_attr_i64(e, name).map_or(default, |value| value as f64 / 100_000.0)
}

fn degrees(e: &BytesStart<'_>, name: &[u8]) -> f64 {
    get_attr_i64(e, name).unwrap_or(0) as f64 / 60_000.0
}

fn pose(e: &BytesStart<'_>) -> EffectPose {
    let anchor: (f64, f64) = match get_attr_str(e, b"algn").as_deref() {
        Some("tl") => (0.0, 0.0),
        Some("t") => (0.5, 0.0),
        Some("tr") => (1.0, 0.0),
        Some("l") => (0.0, 0.5),
        Some("ctr") => (0.5, 0.5),
        Some("r") => (1.0, 0.5),
        Some("bl") => (0.0, 1.0),
        Some("br") => (1.0, 1.0),
        _ => (0.5, 1.0),
    };
    // PowerPoint itself writes nothing steeper; near a right angle the tangent
    // would throw the shadow off any page.
    let skew = |name: &[u8]| degrees(e, name).clamp(-89.0, 89.0);
    let scale = |name: &[u8]| share(e, name, 1.0).clamp(-20.0, 20.0);
    EffectPose {
        distance: points(e, b"dist"),
        direction_deg: degrees(e, b"dir"),
        scale: (scale(b"sx"), scale(b"sy")),
        skew_deg: (skew(b"kx"), skew(b"ky")),
        anchor,
        turns_with_shape: get_attr_str(e, b"rotWithShape")
            .is_none_or(|value| value != "0" && value != "false"),
    }
}

/// Read an `a:effectLst` whose start was just read, to its end.
pub(super) fn read_effects(
    reader: &mut Reader<&[u8]>,
    theme: &ThemeData,
    color_map: &ColorMapData,
) -> Effects {
    read_effects_and_overlay(reader, theme, color_map).0
}

/// [`read_effects`], and the gradient that an `a:fillOverlay` multiplies the
/// shape's fill by.
pub(super) fn read_effects_and_overlay(
    reader: &mut Reader<&[u8]>,
    theme: &ThemeData,
    color_map: &ColorMapData,
) -> (Effects, Option<GradientFill>) {
    let mut effects = Effects::default();
    let mut overlay: Option<GradientFill> = None;
    let mut multiplies: bool = false;
    let mut depth: usize = 1;
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(ref e) => match e.local_name().as_ref() {
                b"outerShdw" | b"innerShdw" | b"prstShdw" | b"glow" => {
                    let start: BytesStart<'_> = e.to_owned();
                    let color: Option<ParsedColor> = read_color(reader, theme, color_map);
                    take_colored(&mut effects, &start, color, theme);
                }
                // Reads the gradient's end too.
                b"gradFill" if multiplies => {
                    overlay = parse_shape_gradient_fill(reader, theme, color_map);
                }
                name => {
                    depth += 1;
                    match name {
                        b"fillOverlay" => {
                            multiplies = get_attr_str(e, b"blend").as_deref() == Some("mult");
                        }
                        b"reflection" => effects.reflection = Some(reflection(e)),
                        b"softEdge" => effects.soft_edge = soft_edge(e),
                        _ => {}
                    }
                }
            },
            Event::Empty(ref e) => match e.local_name().as_ref() {
                b"outerShdw" | b"innerShdw" | b"prstShdw" | b"glow" => {
                    let black = ParsedColor {
                        color: Some(crate::ir::Color::black()),
                        ..ParsedColor::default()
                    };
                    take_colored(&mut effects, e, Some(black), theme);
                }
                b"reflection" => effects.reflection = Some(reflection(e)),
                b"softEdge" => effects.soft_edge = soft_edge(e),
                _ => {}
            },
            Event::End(_) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    (effects, overlay)
}

/// The colour in an effect whose start was just read, to that effect's end.
fn read_color(
    reader: &mut Reader<&[u8]>,
    theme: &ThemeData,
    color_map: &ColorMapData,
) -> Option<ParsedColor> {
    let mut color: Option<ParsedColor> = None;
    let mut depth: usize = 1;
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(ref e) if crate::parser::drawingml::is_color(e.local_name().as_ref()) => {
                // Reads the colour's end too.
                color = Some(super::theme::parse_color_from_start(
                    reader, e, theme, color_map,
                ));
            }
            Event::Start(_) => depth += 1,
            Event::Empty(ref e) if crate::parser::drawingml::is_color(e.local_name().as_ref()) => {
                color = Some(parse_color_from_empty(e, theme, color_map));
            }
            Event::End(_) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    color
}

/// The colour of an outer shadow or a glow in PowerPoint's PDF, which writes
/// the pictures it prints them as with red and blue exchanged. A sharp opaque
/// shadow is drawn as a path, in its own colour, and an inner shadow keeps its
/// own too.
fn printed_color([red, green, blue]: [u8; 3], is_picture: bool, theme: &ThemeData) -> [u8; 3] {
    if is_picture && theme.swaps_effect_colors {
        [blue, green, red]
    } else {
        [red, green, blue]
    }
}

fn take_colored(
    effects: &mut Effects,
    e: &BytesStart<'_>,
    color: Option<ParsedColor>,
    theme: &ThemeData,
) {
    let Some(parsed) = color else { return };
    let Some(paint) = parsed.color else { return };
    let color: [u8; 3] = [paint.r, paint.g, paint.b];
    let opacity: f64 = parsed.alpha.unwrap_or(1.0).clamp(0.0, 1.0);
    let shadow = || EffectShadow {
        blur_radius: radius(e, b"blurRad"),
        color,
        opacity,
        pose: pose(e),
    };
    let outer_shadow = || {
        let mut shadow: EffectShadow = shadow();
        let is_picture: bool = shadow.blur_radius > 0.0 || opacity < 1.0;
        shadow.color = printed_color(color, is_picture, theme);
        shadow
    };
    match e.local_name().as_ref() {
        b"outerShdw" => effects.outer_shadow = Some(outer_shadow()),
        b"innerShdw" => effects.inner_shadow = Some(shadow()),
        b"prstShdw" => {
            let preset: String = get_attr_str(e, b"prst").unwrap_or_default();
            effects.outer_shadow = effects.outer_shadow.or_else(|| {
                let mut shadow: EffectShadow = outer_shadow();
                shadow.pose = preset_pose(&preset, shadow.pose)?;
                Some(shadow)
            });
        }
        _ => {
            effects.glow = Some(Glow {
                radius: radius(e, b"rad"),
                color: printed_color(color, true, theme),
                opacity,
            })
            .filter(|glow| glow.radius > 0.0);
        }
    }
}

/// How an `a:prstShdw` lies, measured on PowerPoint's own. The fainter second shadow of `shdw13`,
/// `shdw17` and `shdw18` is left out.
fn preset_pose(preset: &str, stated: EffectPose) -> Option<EffectPose> {
    const SLANT_DEG: f64 = 41.4;
    const BOTTOM: (f64, f64) = (0.5, 1.0);
    let (scale, slant_deg, anchor) = match preset {
        "shdw1" | "shdw2" | "shdw5" | "shdw6" | "shdw13" | "shdw14" | "shdw17" | "shdw18" => {
            ((1.0, 1.0), 0.0, BOTTOM)
        }
        "shdw3" | "shdw11" => ((1.0, 0.5), SLANT_DEG, BOTTOM),
        "shdw4" | "shdw12" => ((1.0, 0.5), -SLANT_DEG, BOTTOM),
        "shdw7" | "shdw15" => ((1.0, -0.5), SLANT_DEG, BOTTOM),
        "shdw8" | "shdw16" => ((1.0, -0.5), -SLANT_DEG, BOTTOM),
        "shdw9" => ((0.75, 0.75), 0.0, (0.0, 0.0)),
        "shdw10" => ((1.25, 1.25), 0.0, (1.0, 1.0)),
        "shdw19" => ((1.0, 0.5), 0.0, BOTTOM),
        "shdw20" => ((1.0, -1.0), 0.0, BOTTOM),
        _ => return None,
    };
    Some(EffectPose {
        scale,
        skew_deg: (slant_deg, 0.0),
        anchor,
        ..stated
    })
}

fn soft_edge(e: &BytesStart<'_>) -> Option<f64> {
    Some(radius(e, b"rad")).filter(|radius| *radius > 0.0)
}

fn reflection(e: &BytesStart<'_>) -> Reflection {
    Reflection {
        blur_radius: radius(e, b"blurRad"),
        start: (share(e, b"stA", 1.0), share(e, b"stPos", 0.0)),
        end: (share(e, b"endA", 0.0), share(e, b"endPos", 1.0)),
        pose: pose(e),
    }
}

/// Whether an element is text, on its own or shown by a camera.
pub(crate) fn is_text(kind: &FixedElementKind) -> bool {
    match kind {
        FixedElementKind::TextBox(text_box) => {
            text_box.fill.is_none()
                && text_box
                    .stroke
                    .as_ref()
                    .is_none_or(|line| line.style == crate::ir::BorderLineStyle::None)
        }
        FixedElementKind::Warped(_) => true,
        FixedElementKind::Projected(projected) => is_text(&projected.element.kind),
        _ => false,
    }
}

/// Whether elements hold as many effects inside one another as the layout can
/// take; those around them are then left out.
fn is_full(elements: &[FixedElement]) -> bool {
    const MAX_NESTED: usize = 4;
    fn depth(elements: &[FixedElement]) -> usize {
        let inside = elements.iter().map(|element| match &element.kind {
            FixedElementKind::Effected(effected) => {
                1 + depth(&effected.body).max(depth(&effected.text))
            }
            _ => 0,
        });
        inside.max().unwrap_or(0)
    }
    depth(elements) >= MAX_NESTED
}

/// Wrap a shape's or picture's finished elements in its effects.
pub(super) fn wrap_in_effects(
    elements: Vec<FixedElement>,
    effects: Effects,
    (x, y, width, height): (f64, f64, f64, f64),
    rotation_deg: f64,
    is_filled: bool,
) -> Vec<FixedElement> {
    if effects.is_empty() || elements.is_empty() || is_full(&elements) {
        return elements;
    }
    let (mut text, mut body): (Vec<FixedElement>, Vec<FixedElement>) = elements
        .into_iter()
        .partition(|element| is_text(&element.kind));
    for element in text.iter_mut().chain(&mut body) {
        element.x -= x;
        element.y -= y;
    }
    vec![FixedElement {
        x,
        y,
        width,
        height,
        kind: FixedElementKind::Effected(Box::new(EffectedElement {
            body,
            text,
            text_casts: !is_filled,
            effects,
            rotation_deg,
        })),
    }]
}

/// Turn over what a flipped shape's shadows and reflection take along
/// (`rotWithShape`): a flip mirrors them with the shape, as PowerPoint prints.
pub(super) fn mirror_effects(effects: &mut Effects, flip_h: bool, flip_v: bool) {
    let shadows = [&mut effects.outer_shadow, &mut effects.inner_shadow];
    let poses = (shadows.into_iter().flatten().map(|shadow| &mut shadow.pose))
        .chain(effects.reflection.as_mut().map(|it| &mut it.pose));
    for pose in poses.filter(|pose| pose.turns_with_shape) {
        if flip_h {
            pose.direction_deg = 180.0 - pose.direction_deg;
            pose.anchor.0 = 1.0 - pose.anchor.0;
        }
        if flip_v {
            pose.direction_deg = -pose.direction_deg;
            pose.anchor.1 = 1.0 - pose.anchor.1;
        }
        if flip_h != flip_v {
            pose.skew_deg = (-pose.skew_deg.0, -pose.skew_deg.1);
        }
    }
}

/// Wrap what a group holds in the effects of the group, which it has as one.
pub(super) fn wrap_group_in_effects(
    mut elements: Vec<FixedElement>,
    effects: Effects,
    groups: &[GroupFrame],
) -> Vec<FixedElement> {
    let Some((group, outer)) = groups.split_last() else {
        return elements;
    };
    if effects.is_empty() || elements.is_empty() || is_full(&elements) {
        return elements;
    }
    let placed = place_in_groups(
        outer,
        Placement {
            x: group.off.0 as i64,
            y: group.off.1 as i64,
            cx: group.ext.0 as i64,
            cy: group.ext.1 as i64,
            rotation_deg: Some(group.rotation_deg),
            ..Placement::default()
        },
    );
    let (x, y) = (emu_to_pt(placed.x), emu_to_pt(placed.y));
    for element in &mut elements {
        element.x -= x;
        element.y -= y;
    }
    vec![FixedElement {
        x,
        y,
        width: emu_to_pt(placed.cx),
        height: emu_to_pt(placed.cy),
        kind: FixedElementKind::Effected(Box::new(EffectedElement {
            body: elements,
            text: Vec::new(),
            text_casts: false,
            effects,
            rotation_deg: placed.rotation_deg.unwrap_or(0.0),
        })),
    }]
}
