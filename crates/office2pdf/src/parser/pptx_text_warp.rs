//! Text turned (`a:bodyPr/@rot`) or bent (`a:prstTxWarp`) within its shape.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::scene3d::split_text_boxes;
use crate::ir::{FixedElement, FixedElementKind, WarpedText};
use crate::parser::xml_util::get_attr_str;

/// A stated warp. `textNoShape`, and a warp with no name, are none.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct TextWarp {
    preset: String,
    adjustments: Vec<(String, f64)>,
}

/// No warp preset has more than two.
const MOST_ADJUSTMENTS: usize = 8;

impl TextWarp {
    /// Read a `<a:prstTxWarp>`. `reader` is given for a start tag, whose
    /// contents are then read to the end.
    pub(super) fn read(element: &BytesStart, reader: Option<&mut Reader<&[u8]>>) -> Option<Self> {
        let mut warp = Self {
            preset: get_attr_str(element, b"prst").unwrap_or_default(),
            adjustments: Vec::new(),
        };
        if let Some(reader) = reader {
            warp.read_adjustments(reader);
        }
        (!warp.preset.is_empty() && warp.preset != "textNoShape").then_some(warp)
    }

    fn read_adjustments(&mut self, reader: &mut Reader<&[u8]>) {
        loop {
            match reader.read_event() {
                Ok(Event::Start(ref e) | Event::Empty(ref e))
                    if e.local_name().as_ref() == b"gd" =>
                {
                    let value: Option<f64> = get_attr_str(e, b"fmla").and_then(|formula| {
                        formula
                            .trim()
                            .strip_prefix("val")?
                            .trim()
                            .parse::<f64>()
                            .ok()
                            .filter(|value| value.is_finite())
                    });
                    if let (Some(name), Some(value)) = (get_attr_str(e, b"name"), value)
                        && self.adjustments.len() < MOST_ADJUSTMENTS
                    {
                        self.adjustments.push((name, value));
                    }
                }
                Ok(Event::End(ref e)) if e.local_name().as_ref() == b"prstTxWarp" => return,
                Ok(Event::Eof) | Err(_) => return,
                _ => {}
            }
        }
    }
}

/// Fit the text of a shape's finished elements to its warp; `fills_track` is
/// `a:bodyPr/@fromWordArt`.
pub(super) fn warp_text(
    elements: Vec<FixedElement>,
    warp: &TextWarp,
    fills_track: bool,
) -> Vec<FixedElement> {
    split_text_boxes(elements)
        .into_iter()
        .map(|mut element| {
            let FixedElementKind::TextBox(text_box) = &mut element.kind else {
                return element;
            };
            if text_box.content.is_empty() {
                return element;
            }
            let rotation_deg: f64 = text_box.shape_rotation_deg.take().unwrap_or(0.0);
            FixedElement {
                x: element.x,
                y: element.y,
                width: element.width,
                height: element.height,
                kind: FixedElementKind::Warped(Box::new(WarpedText {
                    element,
                    preset: warp.preset.clone(),
                    adjustments: warp.adjustments.clone(),
                    fills_track,
                    rotation_deg,
                    camera: None,
                    word_art: None,
                })),
            }
        })
        .collect()
}

/// Turn the text of a shape's finished elements about its own rectangle's
/// centre, the shape staying as it is.
pub(super) fn turn_text(elements: Vec<FixedElement>, turn_deg: f64) -> Vec<FixedElement> {
    let mut elements: Vec<FixedElement> = split_text_boxes(elements);
    for element in &mut elements {
        if let FixedElementKind::TextBox(text_box) = &mut element.kind {
            let turn: f64 = text_box.shape_rotation_deg.unwrap_or(0.0) + turn_deg;
            text_box.shape_rotation_deg = Some(turn.rem_euclid(360.0));
        }
    }
    elements
}
