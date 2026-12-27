//! Glyphs painted with a gradient or an outline, as PowerPoint paints them.
//!
//! PowerPoint runs a text gradient over each line's share of the run: from the
//! first glyph's left to the last one's right, and over the 1.2em line that it
//! gives the font, whatever the spacing of the lines. Typst can only relate a text gradient to the container, so once
//! the lines are known each share is put into a container of its own size.

use std::fmt::Write as _;

use typst::layout::{Abs, Frame, FrameItem, Point, Size};
use typst::visualize::{Geometry, Gradient, Paint};
use typst_layout::Page;

use super::pptx_text_layout::line_shares;
use super::shapes::write_gradient_fill;
use super::{format_f64, rgb, rgb_with_alpha};
use crate::ir::{GlyphFill, GradientFill, TextStyle};

/// The Typst gradient for letters and lines, which are no shape that a path
/// gradient's bands could fill: it spreads as a circle instead, and from a
/// focus off the middle as an ellipse that reaches the farthest sides.
pub(super) fn spreading_gradient(gradient: &GradientFill) -> String {
    let mut fill = String::new();
    write_gradient_fill(&mut fill, gradient, None);
    if let Some(path) = &gradient.path {
        fill = fill.replacen("gradient.linear(", "gradient.radial(", 1);
        if let Some(angle) = fill.find(", angle:")
            && let Some(end) = fill[angle..].find("deg")
        {
            fill.replace_range(angle..angle + end + 3, "");
        }
        let [left, top, right, bottom] = path.focus;
        let (x, y) = ((left + 1.0 - right) / 2.0, (top + 1.0 - bottom) / 2.0);
        if ((x - 0.5).abs() > 1e-6 || (y - 0.5).abs() > 1e-6)
            && (0.0..=1.0).contains(&x)
            && (0.0..=1.0).contains(&y)
        {
            fill.truncate(fill.len() - 1);
            let _ = write!(
                fill,
                ", center: ({}%, {}%), radius: {}%)",
                format_f64(x * 100.0),
                format_f64(y * 100.0),
                format_f64(x.max(1.0 - x).max(y).max(1.0 - y) * 100.0)
            );
        }
    }
    fill
}

/// The `fill` of a run whose glyphs are not in one plain colour.
pub(super) fn glyph_fill_param(style: &TextStyle) -> Option<String> {
    let mut param = String::from("fill: ");
    match style.glyph_fill.as_deref()? {
        GlyphFill::Hollow => param.push_str("rgb(0, 0, 0, 0)"),
        GlyphFill::Gradient(gradient) if gradient.stops.len() < 2 => return None,
        GlyphFill::Gradient(gradient) => {
            param.push_str(&line_gradient(gradient));
        }
    }
    Some(param)
}

/// A gradient that runs over the text's line, not over each glyph.
fn line_gradient(gradient: &GradientFill) -> String {
    let mut paint: String = spreading_gradient(gradient);
    paint.truncate(paint.len() - 1);
    paint.push_str(", relative: \"parent\")");
    paint
}

/// The `stroke` of a run whose glyphs are outlined.
pub(super) fn glyph_outline_param(style: &TextStyle) -> Option<String> {
    let outline = style.glyph_outline.as_ref()?;
    if outline.width <= 0.0 || !outline.width.is_finite() {
        return None;
    }
    let paint: String = match (&outline.gradient, outline.alpha) {
        (Some(gradient), _) if gradient.stops.len() >= 2 => line_gradient(gradient),
        (_, Some(alpha)) => rgb_with_alpha(
            &outline.color,
            (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
        ),
        (_, None) => rgb(&outline.color),
    };
    let mut param = String::new();
    let _ = write!(
        param,
        "stroke: (paint: {paint}, thickness: {}pt, join: \"round\")",
        format_f64(outline.width)
    );
    Some(param)
}

/// The gradient of a text item's own fill, or else of its outline, which are
/// stated over its container.
fn text_gradient(item: &FrameItem) -> Option<&Gradient> {
    let FrameItem::Text(text) = item else {
        return None;
    };
    let outline = text.stroke.as_ref().map(|stroke| &stroke.paint);
    [Some(&text.fill), outline]
        .into_iter()
        .flatten()
        .find_map(|paint| match paint {
            Paint::Gradient(gradient) => Some(gradient),
            _ => None,
        })
}

/// One line's share of a gradient.
struct Share {
    gradient: Gradient,
    baseline: Abs,
    min: Point,
    max: Point,
    frame: Frame,
}

impl Share {
    fn covers(&self, gradient: &Gradient, baseline: Abs) -> bool {
        (self.baseline - baseline).abs() < Abs::pt(0.01) && self.gradient == *gradient
    }
}

pub(in crate::render) fn fit_text_gradients(pages: &mut [Page]) {
    for page in pages.iter_mut() {
        if holds_text_gradient(&page.frame) {
            fit_frame(&mut page.frame);
        }
    }
}

fn holds_text_gradient(frame: &Frame) -> bool {
    frame.items().any(|(_, item)| match item {
        FrameItem::Group(group) => holds_text_gradient(&group.frame),
        item => text_gradient(item).is_some(),
    })
}

fn fit_frame(frame: &mut Frame) {
    enum Slot {
        Item(Point, FrameItem),
        Share(usize),
    }
    let mut slots: Vec<Slot> = Vec::new();
    let mut shares: Vec<Share> = Vec::new();
    for (position, item) in frame.items() {
        let position: Point = *position;
        if let FrameItem::Group(group) = item {
            let mut group = group.clone();
            if holds_text_gradient(&group.frame) {
                fit_frame(&mut group.frame);
            }
            slots.push(Slot::Item(position, FrameItem::Group(group)));
            continue;
        }
        if let FrameItem::Text(text) = item
            && let Some(gradient) = text_gradient(item)
        {
            let (above, below) = line_shares(&text.font.info().family);
            let min = Point::new(position.x, position.y - text.size * above);
            let max = Point::new(position.x + text.width(), position.y + text.size * below);
            match shares.last_mut() {
                Some(share) if share.covers(gradient, position.y) => {
                    share.min = share.min.min(min);
                    share.max = share.max.max(max);
                    share.frame.push(position, item.clone());
                }
                _ => {
                    let mut own = Frame::hard(Size::zero());
                    own.push(position, item.clone());
                    slots.push(Slot::Share(shares.len()));
                    shares.push(Share {
                        gradient: gradient.clone(),
                        baseline: position.y,
                        min,
                        max,
                        frame: own,
                    });
                }
            }
            continue;
        }
        // An underline or a strike carries its text's paint.
        if let FrameItem::Shape(shape, _) = item
            && matches!(shape.geometry, Geometry::Line(_))
            && let Some(Paint::Gradient(gradient)) = shape.stroke.as_ref().map(|s| &s.paint)
            && let Some(share) = shares.last_mut()
            && share.gradient == *gradient
        {
            share.frame.push(position, item.clone());
            continue;
        }
        slots.push(Slot::Item(position, item.clone()));
    }
    let mut shares: Vec<Option<Share>> = shares.into_iter().map(Some).collect();
    frame.clear();
    for slot in slots {
        match slot {
            Slot::Item(position, item) => frame.push(position, item),
            Slot::Share(index) => {
                let Some(mut share) = shares[index].take() else {
                    continue;
                };
                share
                    .frame
                    .translate(Point::new(-share.min.x, -share.min.y));
                share.frame.set_size(Size::new(
                    share.max.x - share.min.x,
                    share.max.y - share.min.y,
                ));
                frame.push_frame(share.min, share.frame);
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "glyph_paint_tests.rs"]
mod tests;
