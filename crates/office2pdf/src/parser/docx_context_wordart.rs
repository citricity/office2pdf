//! Old-style WordArt: a VML shape whose `v:textpath` holds its words, which is
//! also how Word writes a text watermark into a header.
//!
//! docx-rs keeps neither the words nor the shape type, so both the body's run
//! scan and a header's or footer's story read them from the raw `w:pict`. A
//! shape becomes the same warped text box a slide's WordArt does. What its text
//! is fitted to was measured in Word's own exports; see [`WordFit`].

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::BytesStart;

use super::super::media::extract_vml_style_value;
use super::paragraph_cursor::attribute_value;
use super::vml::vml_color;
use super::wrap::extract_vml_wrap_mode_from_element;
use crate::ir::{
    Alignment, Block, Color, DrawingGroup, DrawingGroupAnchor, EffectPose, EffectShadow, Effects,
    FixedElement, FixedElementKind, FrameAlign, FrameAnchor, GlyphFill, GlyphOutline, GradientFill,
    GradientStop, InlineTextBox, Insets, Ligatures, PairKerning, Paragraph, ParagraphStyle, Run,
    TextBoxData, TextBoxVerticalAlign, TextStyle, WarpedText, WordArtSetting, WordFit, WrapMode,
};

/// Word's own drawings hold a handful of nested groups; past this many the
/// shapes inside take the place of the group that far out.
const MOST_GROUPS: usize = 32;
/// More than any page is wide, in points; a longer side is not drawn.
const LONGEST_SIDE_PT: f64 = 20_000.0;
/// Room the renderer gives a line that does not wrap, less some to spare.
const LINE_ROOM_PT: f64 = 14_000.0;

/// The WordArt of one `w:pict`: a shape, or all those in one group.
#[derive(Debug, Clone)]
pub(in super::super) struct WordArt {
    /// Anchored where the shape states a place, else for the text's line.
    pub(in super::super) drawing: DrawingGroup,
    /// The `style` of the shape or the group, as written.
    pub(in super::super) style: String,
}

impl WordArt {
    /// The WordArt standing on a line, whatever place it states.
    pub(in super::super) fn inline_box(&self) -> InlineTextBox {
        let drawing = DrawingGroup {
            anchor: None,
            ..self.drawing.clone()
        };
        InlineTextBox {
            width: drawing.width,
            height: drawing.height,
            content: vec![Block::DrawingGroup(Box::new(drawing))],
            padding: Insets::default(),
            stroke: None,
            fill: None,
        }
    }
}

/// A text box that WordArt stands in: its size, and how far inside it text
/// starts at the left, the top and the right.
#[derive(Debug, Clone, Copy)]
pub(in super::super) struct ArtHost {
    pub(in super::super) size: (f64, f64),
    pub(in super::super) insets: [f64; 3],
}

impl WordArt {
    /// The VML text box with this `style`, drawn as this WordArt alone. It is
    /// `down` the text of the box, on a line aligned as given.
    pub(in super::super) fn in_vml_text_box(
        &self,
        style: &str,
        align: Option<FrameAlign>,
        down: f64,
    ) -> Option<WordArt> {
        if is_hidden(style) {
            return None;
        }
        // TODO(v:textbox/@inset in headers): Word's defaults stand in for it.
        let host = ArtHost {
            size: size_of(style)?,
            insets: [7.2, 3.6, 7.2],
        };
        Some(anchored(self.in_host(host, align, down), style, None))
    }

    /// The drawing of a text box that shows nothing but this WordArt.
    pub(in super::super) fn in_host(
        &self,
        host: ArtHost,
        align: Option<FrameAlign>,
        down: f64,
    ) -> DrawingGroup {
        let (width, height) = host.size;
        let [left, top, right] = host.insets;
        let free: f64 = (width - left - right - self.drawing.width).max(0.0);
        let share: f64 = match align {
            None | Some(FrameAlign::Start) => 0.0,
            Some(FrameAlign::Center) => 0.5,
            Some(FrameAlign::End) => 1.0,
        };
        let own = |of: fn(&DrawingGroupAnchor) -> f64| self.drawing.anchor.as_ref().map(of);
        let x: f64 = left + own(|anchor| anchor.offset_x).unwrap_or(free * share);
        let y: f64 = top + down + own(|anchor| anchor.offset_y).unwrap_or_default();
        let mut elements: Vec<FixedElement> = self.drawing.elements.clone();
        for element in &mut elements {
            element.x += x;
            element.y += y;
        }
        unanchored(width, height, elements)
    }
}

impl PartialEq for WordArt {
    fn eq(&self, other: &Self) -> bool {
        // Only scans with none are compared, in tests.
        format!("{self:?}") == format!("{other:?}")
    }
}

/// What a `v:shapetype` hands down to the shapes that name it.
#[derive(Debug, Clone, Default)]
struct ShapeType {
    number: Option<u32>,
    attributes: Attributes,
}

/// The attributes of a shape that its type may state instead.
#[derive(Debug, Clone, Default)]
struct Attributes {
    adjustments: Option<String>,
    fill_color: Option<String>,
    is_filled: Option<bool>,
    stroke_color: Option<String>,
    stroke_weight: Option<String>,
    is_stroked: Option<bool>,
}

impl Attributes {
    fn read(reader: &Reader<&[u8]>, element: &BytesStart<'_>) -> Self {
        let value = |name: &[u8]| attribute_value(reader, element, name);
        Self {
            adjustments: value(b"adj"),
            fill_color: value(b"fillcolor"),
            is_filled: value(b"filled").as_deref().and_then(vml_bool),
            stroke_color: value(b"strokecolor"),
            stroke_weight: value(b"strokeweight"),
            is_stroked: value(b"stroked").as_deref().and_then(vml_bool),
        }
    }

    fn or(self, other: &Self) -> Self {
        Self {
            adjustments: self.adjustments.or_else(|| other.adjustments.clone()),
            fill_color: self.fill_color.or_else(|| other.fill_color.clone()),
            is_filled: self.is_filled.or(other.is_filled),
            stroke_color: self.stroke_color.or_else(|| other.stroke_color.clone()),
            stroke_weight: self.stroke_weight.or_else(|| other.stroke_weight.clone()),
            is_stroked: self.is_stroked.or(other.is_stroked),
        }
    }
}

/// How the coordinates inside a group map to points from its top-left corner.
#[derive(Debug, Clone, Copy)]
struct GroupSpace {
    origin: (f64, f64),
    scale: (f64, f64),
    at: (f64, f64),
}

impl GroupSpace {
    /// The box a style states inside this group, in points from the outermost.
    fn place(&self, style: &str) -> Option<[f64; 4]> {
        let value = |key: &str| {
            extract_vml_style_value(style, key)
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite())
        };
        let (width, height) = (value("width")?, value("height")?);
        let (left, top) = (
            value("left").unwrap_or_default(),
            value("top").unwrap_or_default(),
        );
        Some([
            self.at.0 + (left - self.origin.0) * self.scale.0,
            self.at.1 + (top - self.origin.1) * self.scale.1,
            width * self.scale.0,
            height * self.scale.1,
        ])
    }
}

/// A shape being read.
#[derive(Debug, Default)]
struct OpenShape {
    style: String,
    shape_type: Option<String>,
    number: Option<u32>,
    attributes: Attributes,
    text: Option<TextPath>,
    fill: Fill,
    stroke_is_on: Option<bool>,
    stroke_color: Option<String>,
    stroke_weight: Option<String>,
    stroke_opacity: Option<f64>,
    shadow: Option<ShadowNote>,
}

#[derive(Debug, Default)]
struct TextPath {
    text: String,
    style: String,
    trims: bool,
}

#[derive(Debug, Default)]
struct Fill {
    is_on: Option<bool>,
    kind: Option<String>,
    color: Option<String>,
    color2: Option<String>,
    opacity: Option<f64>,
    opacity2: Option<f64>,
    angle: f64,
    focus: f64,
    colors: Option<String>,
    method: Option<String>,
}

#[derive(Debug)]
struct ShadowNote {
    color: Option<String>,
    opacity: Option<f64>,
    offset: Option<String>,
    origin: Option<String>,
    matrix: Option<String>,
}

/// Reads the elements of one `w:pict` after another.
#[derive(Debug, Default)]
pub(in super::super) struct WordArtReader {
    types: HashMap<String, ShapeType>,
    open_type: Option<String>,
    groups: Vec<GroupSpace>,
    /// Groups that are open but were too deep, or without a size, to map.
    unmapped_groups: usize,
    /// The style of the outermost group.
    group_style: String,
    is_group_hidden: bool,
    group_elements: Vec<FixedElement>,
    /// Depth of open `v:textbox` elements, whose content is text of its own.
    text_boxes: usize,
    shape: Option<OpenShape>,
    /// What each finished top-level shape or group drew, with its style.
    finished: Vec<(DrawingGroup, String)>,
    wrap: Option<WrapMode>,
}

impl WordArtReader {
    /// Read a start tag, or one that is its own end.
    pub(in super::super) fn start(
        &mut self,
        reader: &Reader<&[u8]>,
        element: &BytesStart<'_>,
        is_empty: bool,
    ) {
        let name = element.local_name();
        if self.text_boxes > 0 {
            self.text_boxes += usize::from(name.as_ref() == b"textbox" && !is_empty);
            return;
        }
        let value = |name: &[u8]| attribute_value(reader, element, name);
        match name.as_ref() {
            b"textbox" if !is_empty => self.text_boxes = 1,
            b"shapetype" => {
                let shape_type = ShapeType {
                    number: value(b"spt").and_then(|number| number.trim().parse().ok()),
                    attributes: Attributes::read(reader, element),
                };
                if let Some(id) = value(b"id") {
                    self.open_type = (!is_empty).then(|| id.clone());
                    self.types.insert(id, shape_type);
                }
            }
            b"group" if !is_empty => self.open_group(
                value(b"style").unwrap_or_default(),
                value(b"coordorigin"),
                value(b"coordsize"),
            ),
            b"shape" | b"rect" | b"roundrect" | b"oval"
                if !is_empty && self.open_type.is_none() =>
            {
                self.shape = Some(OpenShape {
                    style: value(b"style").unwrap_or_default(),
                    shape_type: value(b"type").map(|id| id.trim_start_matches('#').to_string()),
                    number: value(b"spt").and_then(|number| number.trim().parse().ok()),
                    attributes: Attributes::read(reader, element),
                    ..OpenShape::default()
                });
            }
            b"wrap" => self.wrap = extract_vml_wrap_mode_from_element(element),
            _ => {}
        }
        let Some(shape) = &mut self.shape else {
            return;
        };
        match name.as_ref() {
            b"textpath" => {
                shape.text = Some(TextPath {
                    text: value(b"string").unwrap_or_default(),
                    style: value(b"style").unwrap_or_default(),
                    trims: value(b"trim").as_deref().and_then(vml_bool) == Some(true),
                });
            }
            b"fill" => {
                let number = |name: &[u8]| {
                    value(name)
                        .and_then(|value| vml_fraction(&value))
                        .unwrap_or_default()
                };
                shape.fill = Fill {
                    is_on: value(b"on").as_deref().and_then(vml_bool),
                    kind: value(b"type"),
                    color: value(b"color"),
                    color2: value(b"color2"),
                    opacity: value(b"opacity").and_then(|value| vml_fraction(&value)),
                    opacity2: value(b"opacity2").and_then(|value| vml_fraction(&value)),
                    angle: value(b"angle")
                        .and_then(|value| vml_angle(&value))
                        .unwrap_or_default(),
                    focus: number(b"focus").clamp(-1.0, 1.0),
                    colors: value(b"colors"),
                    method: value(b"method"),
                };
            }
            b"stroke" => {
                shape.stroke_is_on = value(b"on").as_deref().and_then(vml_bool);
                shape.stroke_color = value(b"color");
                shape.stroke_weight = value(b"weight");
                shape.stroke_opacity = value(b"opacity").and_then(|value| vml_fraction(&value));
            }
            b"shadow" if value(b"on").as_deref().and_then(vml_bool) == Some(true) => {
                shape.shadow = Some(ShadowNote {
                    color: value(b"color"),
                    opacity: value(b"opacity").and_then(|value| vml_fraction(&value)),
                    offset: value(b"offset"),
                    origin: value(b"origin"),
                    matrix: value(b"matrix"),
                });
            }
            _ => {}
        }
    }

    /// Read an end tag.
    pub(in super::super) fn end(&mut self, name: &[u8]) {
        if self.text_boxes > 0 {
            self.text_boxes -= usize::from(name == b"textbox");
            return;
        }
        match name {
            b"shapetype" => self.open_type = None,
            b"shape" | b"rect" | b"roundrect" | b"oval" => self.finish_shape(),
            b"group" => self.close_group(),
            _ => {}
        }
    }

    /// Everything the `w:pict` that just ended draws. The shape types stay,
    /// for later ones to name.
    pub(in super::super) fn finish_picture(&mut self) -> Vec<WordArt> {
        while !self.groups.is_empty() {
            self.close_group();
        }
        let wrap: Option<WrapMode> = self.wrap.take();
        let finished = std::mem::take(&mut self.finished);
        *self = Self {
            types: std::mem::take(&mut self.types),
            ..Self::default()
        };
        finished
            .into_iter()
            .map(|(drawing, style)| anchored(drawing, &style, wrap))
            .collect()
    }

    fn open_group(&mut self, style: String, origin: Option<String>, size: Option<String>) {
        if self.unmapped_groups > 0 || self.groups.len() >= MOST_GROUPS {
            self.unmapped_groups += 1;
            return;
        }
        let place: Option<[f64; 4]> = match self.groups.last() {
            Some(outer) => outer.place(&style),
            None => size_of(&style).map(|(width, height)| [0.0, 0.0, width, height]),
        };
        let Some([left, top, width, height]) = place else {
            self.unmapped_groups += 1;
            return;
        };
        let origin: (f64, f64) = origin
            .and_then(|value| number_pair(&value))
            .unwrap_or_default();
        let size: (f64, f64) = size
            .and_then(|value| number_pair(&value))
            .filter(|size| size.0 > 0.0 && size.1 > 0.0)
            .unwrap_or((1_000.0, 1_000.0));
        if self.groups.is_empty() {
            self.is_group_hidden = is_hidden(&style);
            self.group_style = style;
        }
        self.groups.push(GroupSpace {
            origin,
            scale: (width / size.0, height / size.1),
            at: (left, top),
        });
    }

    fn close_group(&mut self) {
        if self.unmapped_groups > 0 {
            self.unmapped_groups -= 1;
            return;
        }
        if self.groups.pop().is_none() || !self.groups.is_empty() {
            return;
        }
        let style: String = std::mem::take(&mut self.group_style);
        let elements: Vec<FixedElement> = std::mem::take(&mut self.group_elements);
        if elements.is_empty() || self.is_group_hidden {
            return;
        }
        let Some((width, height)) = size_of(&style) else {
            return;
        };
        self.finished
            .push((unanchored(width, height, elements), style));
    }

    fn finish_shape(&mut self) {
        let Some(mut shape) = self.shape.take() else {
            return;
        };
        if is_hidden(&shape.style) {
            return;
        }
        let Some(text) = shape
            .text
            .take()
            .filter(|text| !text.text.trim().is_empty())
        else {
            return;
        };
        let place: Option<[f64; 4]> = match self.groups.last() {
            Some(group) => group.place(&shape.style),
            None => size_of(&shape.style).map(|(width, height)| [0.0, 0.0, width, height]),
        };
        let is_drawable = |[left, top, width, height]: &[f64; 4]| {
            [width, height]
                .iter()
                .all(|side| **side > 0.0 && **side <= LONGEST_SIDE_PT)
                && left.abs() <= LONGEST_SIDE_PT
                && top.abs() <= LONGEST_SIDE_PT
        };
        let Some([left, top, width, height]) = place.filter(is_drawable) else {
            tracing::debug!("WordArt without a usable size; drawing none");
            return;
        };
        let shape_type: ShapeType = shape
            .shape_type
            .as_ref()
            .and_then(|id| self.types.get(id))
            .cloned()
            .unwrap_or_default();
        let number: Option<u32> = shape
            .number
            .or(shape_type.number)
            .or_else(|| type_number(shape.shape_type.as_deref()?));
        shape.attributes = std::mem::take(&mut shape.attributes).or(&shape_type.attributes);
        let Some(element) = warped(
            &shape,
            &text,
            number,
            (width, height),
            self.groups.is_empty(),
        ) else {
            return;
        };
        if self.groups.is_empty() {
            let (across, down) = aligned_extent(&shape.style, (width, height));
            let element = FixedElement {
                x: (across - width) / 2.0,
                y: (down - height) / 2.0,
                ..element
            };
            self.finished
                .push((unanchored(across, down, vec![element]), shape.style));
        } else {
            self.group_elements.push(FixedElement {
                x: left,
                y: top,
                ..element
            });
        }
    }
}

fn unanchored(width: f64, height: f64, elements: Vec<FixedElement>) -> DrawingGroup {
    DrawingGroup {
        width,
        height,
        effect_extent: Insets::default(),
        elements,
        anchor: None,
    }
}

/// The room a shape takes where Word aligns it: one turned nearer to upright
/// than to level is as wide as it was high.
fn aligned_extent(style: &str, (width, height): (f64, f64)) -> (f64, f64) {
    let turn: f64 = rotation_of(style).rem_euclid(180.0);
    let is_upright: bool = (45.0..135.0).contains(&turn);
    let extent = |axis: &str, along: f64, across: f64| {
        if is_upright && stated_align(style, axis).is_some() {
            across
        } else {
            along
        }
    };
    (
        extent("horizontal", width, height),
        extent("vertical", height, width),
    )
}

fn stated_align(style: &str, axis: &str) -> Option<FrameAlign> {
    match extract_vml_style_value(style, &format!("mso-position-{axis}"))?.as_str() {
        "left" | "top" | "inside" => Some(FrameAlign::Start),
        "center" => Some(FrameAlign::Center),
        "right" | "bottom" | "outside" => Some(FrameAlign::End),
        _ => None,
    }
}

/// Place a drawing where the style of its shape or group says, if it does.
fn anchored(mut drawing: DrawingGroup, style: &str, wrap: Option<WrapMode>) -> WordArt {
    let value = |key: &str| extract_vml_style_value(style, key);
    let length = |key: &str| value(key).and_then(|value| vml_length(&value));
    let is_positioned: bool = value("position")
        .is_some_and(|position| matches!(position.as_str(), "absolute" | "relative"))
        || length("margin-left").is_some()
        || length("margin-top").is_some();
    let word_art = |drawing: DrawingGroup| WordArt {
        drawing,
        style: style.to_string(),
    };
    if !is_positioned {
        return word_art(drawing);
    }
    let is_behind: bool = value("z-index")
        .and_then(|order| order.parse::<f64>().ok())
        .is_some_and(|order| order < 0.0);
    let offset = |keys: [&str; 2]| -> f64 {
        let sum: f64 = keys.iter().filter_map(|key| length(key)).sum();
        sum.clamp(-LONGEST_SIDE_PT, LONGEST_SIDE_PT)
    };
    let relative = |axis: &str| value(&format!("mso-position-{axis}-relative"));
    drawing.anchor = Some(DrawingGroupAnchor {
        offset_x: offset(["margin-left", "left"]),
        offset_y: offset(["margin-top", "top"]),
        horizontal_align: stated_align(style, "horizontal"),
        vertical_align: stated_align(style, "vertical"),
        horizontal_anchor: match relative("horizontal").as_deref() {
            Some("page" | "left-margin-area") => FrameAnchor::Page,
            Some("margin" | "right-margin-area") => FrameAnchor::Margin,
            _ => FrameAnchor::Text,
        },
        vertical_anchor: match relative("vertical").as_deref() {
            Some("page" | "top-margin-area") => FrameAnchor::Page,
            Some("margin" | "bottom-margin-area") => FrameAnchor::Margin,
            _ => FrameAnchor::Text,
        },
        wrap_mode: match wrap {
            Some(mode @ (WrapMode::Square | WrapMode::Tight | WrapMode::TopAndBottom)) => mode,
            _ if is_behind => WrapMode::Behind,
            _ => WrapMode::InFront,
        },
    });
    word_art(drawing)
}

fn is_hidden(style: &str) -> bool {
    extract_vml_style_value(style, "visibility").as_deref() == Some("hidden")
}

fn size_of(style: &str) -> Option<(f64, f64)> {
    let side = |key: &str| {
        extract_vml_style_value(style, key)
            .and_then(|value| vml_length(&value))
            .filter(|side| *side > 0.0)
    };
    Some((side("width")?, side("height")?))
}

fn rotation_of(style: &str) -> f64 {
    extract_vml_style_value(style, "rotation")
        .and_then(|value| vml_angle(&value))
        .unwrap_or_default()
        .rem_euclid(360.0)
}

/// The text of a shape, fitted to it. A shape in a group has its place from
/// that.
fn warped(
    shape: &OpenShape,
    text: &TextPath,
    number: Option<u32>,
    (width, height): (f64, f64),
    is_placed_itself: bool,
) -> Option<FixedElement> {
    let (preset, fills_track) = preset_of(number);
    let written: String = text.text.replace("\r\n", "\n");
    let lines: Vec<&str> = written.split(['\r', '\n']).collect();
    let longest: usize = lines.iter().map(|line| line.chars().count()).max()?;
    // The size is only that of the layout: the text is stretched to its shape.
    let size: f64 = (height / lines.len() as f64)
        .min(LINE_ROOM_PT / (longest.max(1) as f64 * 1.5))
        .clamp(1.0, 400.0);
    let style: TextStyle = text_style(shape, text, size)?;
    let align: Alignment = match extract_vml_style_value(&text.style, "v-text-align").as_deref() {
        Some("left") => Alignment::Left,
        Some("right") => Alignment::Right,
        _ => Alignment::Center,
    };
    let content: Vec<Block> = lines
        .iter()
        .map(|line| {
            Block::Paragraph(Paragraph {
                style: ParagraphStyle {
                    alignment: Some(align),
                    space_before: Some(0.0),
                    space_after: Some(0.0),
                    ..ParagraphStyle::default()
                },
                runs: vec![Run {
                    text: (*line).to_string(),
                    style: style.clone(),
                    href: None,
                    footnote: None,
                    inline_box: None,
                }],
            })
        })
        .collect();
    let aligns = |axis: &str| {
        is_placed_itself
            .then(|| stated_align(&shape.style, axis))
            .flatten()
    };
    let element = FixedElement {
        x: 0.0,
        y: 0.0,
        width,
        height,
        kind: FixedElementKind::TextBox(TextBoxData {
            content,
            padding: Insets::default(),
            vertical_align: TextBoxVerticalAlign::Top,
            fill: None,
            opacity: None,
            stroke: None,
            shape_kind: None,
            no_wrap: true,
            auto_fit: false,
            text_rotation_deg: None,
            shape_rotation_deg: None,
            powerpoint: None,
        }),
    };
    Some(FixedElement {
        kind: FixedElementKind::Warped(Box::new(WarpedText {
            element: element.clone(),
            preset: preset.to_string(),
            adjustments: adjustments(preset, shape.attributes.adjustments.as_deref()),
            fills_track,
            rotation_deg: rotation_of(&shape.style),
            camera: None,
            word_art: Some(WordArtSetting {
                fit: if text.trims {
                    WordFit::Ink
                } else {
                    WordFit::Lines
                },
                horizontal_align: aligns("horizontal"),
                vertical_align: aligns("vertical"),
            }),
        })),
        ..element
    })
}

/// The style of the words, or `None` where neither fill nor line draws them.
fn text_style(shape: &OpenShape, text: &TextPath, size: f64) -> Option<TextStyle> {
    let value = |key: &str| extract_vml_style_value(&text.style, key);
    let fill: Color = shape
        .fill
        .color
        .as_deref()
        .or(shape.attributes.fill_color.as_deref())
        .map_or(Color::new(255, 255, 255), |color| {
            vml_paint(color, Color::new(255, 255, 255))
        });
    let is_filled: bool = shape
        .fill
        .is_on
        .or(shape.attributes.is_filled)
        .unwrap_or(true);
    let is_stroked: bool = shape
        .stroke_is_on
        .or(shape.attributes.is_stroked)
        .unwrap_or(true);
    let stroke: Color = shape
        .stroke_color
        .as_deref()
        .or(shape.attributes.stroke_color.as_deref())
        .map_or(Color::new(0, 0, 0), |color| vml_paint(color, fill));
    let weight: f64 = shape
        .stroke_weight
        .as_deref()
        .or(shape.attributes.stroke_weight.as_deref())
        .and_then(vml_length)
        .unwrap_or(DEFAULT_STROKE_PT);
    let glyph_outline = (is_stroked && weight > 0.0).then_some(GlyphOutline {
        width: weight.min(100.0),
        color: stroke,
        alpha: shape.stroke_opacity,
        gradient: None,
    });
    if !is_filled && glyph_outline.is_none() {
        return None;
    }
    let opacity: Option<f64> = shape.fill.opacity;
    let glyph_fill: Option<GlyphFill> = if is_filled {
        gradient(&shape.fill, fill).map(GlyphFill::Gradient)
    } else {
        Some(GlyphFill::Hollow)
    };
    let family: String = value("font-family")
        .and_then(|families| {
            let first: &str = families.split(',').next()?;
            let family: &str = first.trim().trim_matches(['"', '\'']).trim();
            (!family.is_empty()).then(|| family.to_string())
        })
        .unwrap_or_else(|| "Arial".to_string());
    let line_or_fill: Color = if is_stroked { stroke } else { fill };
    Some(TextStyle {
        east_asian_font_family: Some(family.clone()),
        font_family: Some(family),
        font_size: Some(size),
        bold: value("font-weight")
            .is_some_and(|weight| {
                weight == "bold" || weight.parse::<u32>().is_ok_and(|weight| weight >= 600)
            })
            .then_some(true),
        italic: value("font-style")
            .is_some_and(|style| matches!(style.as_str(), "italic" | "oblique"))
            .then_some(true),
        color: Some(fill),
        color_alpha: opacity.filter(|opacity| *opacity < 1.0),
        glyph_fill: glyph_fill.map(Box::new),
        glyph_outline,
        effects: shape
            .shadow
            .as_ref()
            .and_then(|shadow| cast_shadow(shadow, line_or_fill))
            .map(|shadow| {
                Box::new(Effects {
                    outer_shadow: Some(shadow),
                    ..Effects::default()
                })
            }),
        // Word sets the letters apart by their advances alone unless told to
        // kern them, and never joins them.
        pair_kerning: Some(
            if value("v-text-kern").as_deref().and_then(vml_bool) == Some(true) {
                PairKerning::AtOrAbovePt(0.0)
            } else {
                PairKerning::Never
            },
        ),
        ligatures: Some(Ligatures::NONE),
        ..TextStyle::default()
    })
}

/// VML's `strokeweight` where a shape states none.
const DEFAULT_STROKE_PT: f64 = 0.75;

/// A gradient fill. Word lays its first colour at the bottom and its second at
/// the top; `focus` moves the second one down, both ends then having the first,
/// and a negative one swaps the two.
fn gradient(fill: &Fill, color: Color) -> Option<GradientFill> {
    if !fill.kind.as_deref()?.starts_with("gradient") {
        return None;
    }
    let opaque = |alpha: Option<f64>| alpha.filter(|alpha| *alpha < 1.0);
    let second: Color =
        (fill.color2.as_deref()).map_or(Color::new(255, 255, 255), |value| vml_paint(value, color));
    let stop = |position: f64, color: Color, alpha: Option<f64>| GradientStop {
        position,
        color,
        alpha: opaque(alpha),
    };
    let listed: Vec<GradientStop> = fill
        .colors
        .as_deref()
        .map(|colors| listed_stops(colors, color, fill.opacity))
        .unwrap_or_default();
    let stops: Vec<GradientStop> = if listed.len() >= 2 {
        listed
    } else {
        let first = (color, fill.opacity);
        let second = (second, fill.opacity2.or(fill.opacity));
        let (ends, middle) = if fill.focus < 0.0 {
            (second, first)
        } else {
            (first, second)
        };
        let at: f64 = fill.focus.abs();
        let mut stops = vec![stop(at, middle.0, middle.1)];
        if at > 0.0 {
            stops.insert(0, stop(0.0, ends.0, ends.1));
        }
        if at < 1.0 {
            stops.push(stop(1.0, ends.0, ends.1));
        }
        blended(stops, fill.method.as_deref())
    };
    Some(GradientFill {
        stops,
        angle: (90.0 + fill.angle).rem_euclid(360.0),
        ..GradientFill::default()
    })
}

/// Two colours blended as Word does it, which is not along a straight line
/// unless told so (`v:fill/@method`): slowly at either end and, but for a plain
/// `sigma`, in light rather than in stated values.
fn blended(stops: Vec<GradientStop>, method: Option<&str>) -> Vec<GradientStop> {
    const STEPS: usize = 12;
    const GAMMA: f64 = 2.2;
    let gamma: f64 = match method {
        Some("none" | "linear") => return stops,
        Some("sigma") => 1.0,
        _ => GAMMA,
    };
    let mut blend: Vec<GradientStop> = Vec::new();
    for pair in stops.windows(2) {
        let [from, to] = pair else { continue };
        blend.push(from.clone());
        for step in 1..STEPS {
            let along: f64 = step as f64 / STEPS as f64;
            let share: f64 = (1.0 - (std::f64::consts::PI * along).cos()) / 2.0;
            let mix = |from: u8, to: u8| -> u8 {
                let light = |value: u8| (f64::from(value) / 255.0).powf(gamma);
                let mixed: f64 = light(from) * (1.0 - share) + light(to) * share;
                (mixed.powf(gamma.recip()) * 255.0).round() as u8
            };
            let alpha = |stop: &GradientStop| stop.alpha.unwrap_or(1.0);
            blend.push(GradientStop {
                position: from.position + (to.position - from.position) * along,
                color: Color::new(
                    mix(from.color.r, to.color.r),
                    mix(from.color.g, to.color.g),
                    mix(from.color.b, to.color.b),
                ),
                alpha: Some(alpha(from) * (1.0 - along) + alpha(to) * along)
                    .filter(|alpha| *alpha < 1.0),
            });
        }
    }
    blend.extend(stops.last().cloned());
    blend
}

/// More stops than Word's own gradients have.
const MOST_STOPS: usize = 64;

/// `v:fill/@colors`, whose places count from the first colour.
fn listed_stops(colors: &str, base: Color, alpha: Option<f64>) -> Vec<GradientStop> {
    let mut stops: Vec<GradientStop> = colors
        .split(';')
        .take(MOST_STOPS)
        .filter_map(|entry| {
            let (place, color) = entry.trim().split_once(char::is_whitespace)?;
            Some(GradientStop {
                position: 1.0 - vml_fraction(place)?.clamp(0.0, 1.0),
                color: vml_paint(color.trim(), base),
                alpha: alpha.filter(|alpha| *alpha < 1.0),
            })
        })
        .collect();
    stops.sort_by(|a, b| a.position.total_cmp(&b.position));
    stops
}

/// A shadow, moved and, where it has a matrix, scaled and slanted about a point
/// of the shape.
fn cast_shadow(shadow: &ShadowNote, line_or_fill: Color) -> Option<EffectShadow> {
    let list = |value: &Option<String>| -> Vec<Option<String>> {
        value
            .as_deref()
            .unwrap_or_default()
            .split(',')
            .map(|part| Some(part.trim().to_string()).filter(|part| !part.is_empty()))
            .collect()
    };
    let offsets = list(&shadow.offset);
    let offset = |index: usize| -> f64 {
        match offsets.get(index).cloned().flatten() {
            Some(value) => vml_length(&value).unwrap_or_default().clamp(-1e3, 1e3),
            None => 2.0,
        }
    };
    let (x, y) = (offset(0), offset(1));
    let matrix = list(&shadow.matrix);
    let cell = |index: usize, default: f64| -> f64 {
        matrix
            .get(index)
            .cloned()
            .flatten()
            .and_then(|value| vml_fraction(&value))
            .unwrap_or(default)
            .clamp(-10.0, 10.0)
    };
    let scale: (f64, f64) = (cell(0, 1.0), cell(3, 1.0));
    if scale.0 == 0.0 || scale.1 == 0.0 {
        return None;
    }
    let origin = list(&shadow.origin);
    let anchor = |index: usize| -> f64 {
        origin
            .get(index)
            .cloned()
            .flatten()
            .and_then(|value| vml_fraction(&value))
            .unwrap_or_default()
            .clamp(-1.0, 1.0)
            + 0.5
    };
    let color: Color = shadow
        .color
        .as_deref()
        .map_or(Color::new(128, 128, 128), |color| {
            vml_paint(color, line_or_fill)
        });
    Some(EffectShadow {
        blur_radius: 0.0,
        color: [color.r, color.g, color.b],
        opacity: shadow.opacity.unwrap_or(1.0),
        pose: EffectPose {
            distance: x.hypot(y),
            direction_deg: y.atan2(x).to_degrees().rem_euclid(360.0),
            scale,
            skew_deg: ((cell(1, 0.0) / scale.1).atan().to_degrees(), 0.0),
            anchor: (anchor(0), anchor(1)),
            turns_with_shape: true,
        },
    })
}

/// The number in Word's names for its shape types, such as `_x0000_t136`, and
/// in LibreOffice's, such as `shapetype_136`.
fn type_number(id: &str) -> Option<u32> {
    id.rsplit_once("_t")
        .or_else(|| id.rsplit_once('_'))?
        .1
        .parse()
        .ok()
}

/// The DrawingML warp an MSO shape type is, and whether its text runs along a
/// line. The eight text shapes of Office 95 have the outlines of later ones.
fn preset_of(number: Option<u32>) -> (&'static str, bool) {
    const PRESETS: [&str; 40] = [
        "textPlain",
        "textStop",
        "textTriangle",
        "textTriangleInverted",
        "textChevron",
        "textChevronInverted",
        "textRingInside",
        "textRingOutside",
        "textArchUp",
        "textArchDown",
        "textCircle",
        "textButton",
        "textArchUpPour",
        "textArchDownPour",
        "textCirclePour",
        // TODO(textButtonPour): the outline of its three bands is not known
        // here, so its lines run along a button's tracks.
        "textButton",
        "textCurveUp",
        "textCurveDown",
        "textCascadeUp",
        "textCascadeDown",
        "textWave1",
        "textWave2",
        "textDoubleWave1",
        "textWave4",
        "textInflate",
        "textDeflate",
        "vmlInflateBottom",
        "textDeflateBottom",
        "vmlInflateTop",
        "textDeflateTop",
        "textDeflateInflate",
        "textDeflateInflateDeflate",
        "textFadeRight",
        "textFadeLeft",
        "textFadeUp",
        "textFadeDown",
        "textSlantUp",
        "textSlantDown",
        "textCanUp",
        "textCanDown",
    ];
    let number: Option<u32> = number.map(|number| match number {
        24 => 136,
        25 => 137,
        26 => 138,
        27 | 30 => 175,
        28 => 156,
        29 => 148,
        31 => 144,
        number => number,
    });
    let preset: &'static str = number
        .and_then(|number| number.checked_sub(136))
        .and_then(|index| PRESETS.get(usize::try_from(index).ok()?))
        .copied()
        .unwrap_or("textPlain");
    let runs_along: bool = matches!(
        preset,
        "textArchUp" | "textArchDown" | "textCircle" | "textButton"
    );
    (preset, runs_along)
}

/// `adj`, in 21600ths of the shape or in degrees with 16 bits behind the point,
/// as the warp has it.
fn adjustments(preset: &str, stated: Option<&str>) -> Vec<(String, f64)> {
    let Some(stated) = stated else {
        return Vec::new();
    };
    let is_angle: bool = matches!(
        preset,
        "textArchUp"
            | "textArchDown"
            | "textCircle"
            | "textButton"
            | "textArchUpPour"
            | "textArchDownPour"
            | "textCirclePour"
    );
    stated
        .split(',')
        .take(2)
        .enumerate()
        .filter_map(|(index, value)| {
            let value: f64 = value.trim().parse::<f64>().ok()?;
            let value: f64 = match index {
                0 if is_angle => (value / 65_536.0).rem_euclid(360.0) * 60_000.0,
                // The inner circle, out of the outer one's radius.
                1 if is_angle => value / 10_800.0 * 100_000.0,
                // How far a wave leans, from the middle.
                1 => (value - 10_800.0) / 21_600.0 * 100_000.0,
                _ => value / 21_600.0 * 100_000.0,
            };
            let name: &str = if index == 0 { "adj1" } else { "adj2" };
            value.is_finite().then(|| (name.to_string(), value))
        })
        .collect()
}

fn vml_bool(value: &str) -> Option<bool> {
    match value.trim() {
        "t" | "true" | "1" | "yes" | "on" => Some(true),
        "f" | "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// A CSS length in points; a bare number counts as points.
fn vml_length(value: &str) -> Option<f64> {
    let value: &str = value.trim();
    let digits: usize = value
        .find(|character: char| !matches!(character, '0'..='9' | '.' | '-' | '+'))
        .unwrap_or(value.len());
    let (number, unit) = value.split_at(digits);
    let scale: f64 = match unit.trim() {
        "" | "pt" => 1.0,
        "in" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "pc" | "pi" => 12.0,
        "px" => 0.75,
        "emu" => 1.0 / 12_700.0,
        _ => return None,
    };
    let length: f64 = number.parse::<f64>().ok()? * scale;
    length.is_finite().then_some(length)
}

/// `.5`, `50%` and `32768f` all are one half.
fn vml_fraction(value: &str) -> Option<f64> {
    let value: &str = value.trim();
    let (number, scale) = if let Some(number) = value.strip_suffix('f') {
        (number, 1.0 / 65_536.0)
    } else if let Some(number) = value.strip_suffix('%') {
        (number, 0.01)
    } else {
        (value, 1.0)
    };
    let fraction: f64 = number.parse::<f64>().ok()? * scale;
    fraction.is_finite().then_some(fraction)
}

/// Degrees, or 65536ths of one with `fd` behind it.
fn vml_angle(value: &str) -> Option<f64> {
    let value: &str = value.trim();
    let (number, scale) = match value.strip_suffix("fd") {
        Some(number) => (number, 1.0 / 65_536.0),
        None => (value.strip_suffix("deg").unwrap_or(value), 1.0),
    };
    let angle: f64 = number.parse::<f64>().ok()? * scale;
    angle.is_finite().then_some(angle)
}

fn number_pair(value: &str) -> Option<(f64, f64)> {
    let (first, second) = value.split_once(',')?;
    let number = |value: &str| -> Option<f64> {
        let value: &str = value.trim();
        if value.is_empty() {
            return Some(0.0);
        }
        value.parse::<f64>().ok().filter(|value| value.is_finite())
    };
    Some((number(first)?, number(second)?))
}

/// A colour that may be another one made darker or lighter, such as
/// `fill darken(128)`. One that is not known is black, so that it is seen.
fn vml_paint(value: &str, base: Color) -> Color {
    let mut words = value.split_whitespace();
    let first: &str = words.next().unwrap_or_default();
    let color: Color = match first {
        "fill" | "line" | "lineOrFill" | "shadow" | "this" => base,
        first => vml_color(first).unwrap_or(Color::new(0, 0, 0)),
    };
    let Some((change, amount)) = words
        .last()
        .and_then(|word| word.strip_suffix(')')?.split_once('('))
    else {
        return color;
    };
    let Some(amount) = amount.parse::<f64>().ok().map(|n| n.clamp(0.0, 255.0)) else {
        return color;
    };
    let share: f64 = amount / 255.0;
    let changed = |channel: u8| -> u8 {
        let channel: f64 = f64::from(channel);
        let changed: f64 = match change {
            "darken" => channel * share,
            "lighten" => 255.0 - (255.0 - channel) * share,
            "add" => channel + amount,
            "subtract" => channel - amount,
            _ => channel,
        };
        changed.round().clamp(0.0, 255.0) as u8
    };
    Color::new(changed(color.r), changed(color.g), changed(color.b))
}

#[cfg(test)]
#[path = "docx_context_wordart_tests.rs"]
mod tests;
