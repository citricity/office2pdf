//! Text without effects, for `ConvertOptions::disable_text_effects`.
//!
//! The effects of text are pictures in the shape of its words. A search does
//! not find them, and a box drawn over the letters may leave them readable.
//! While [`enter`]'s guard lives, the passes over the finished pages draw no
//! such copy: [`super::effects`] leaves the text out of all it draws, and
//! [`super::warped_text`] sets real letters where it would draw their outlines.
//!
//! Without its effects a text may be unseen, like hollow WordArt that only
//! its glow showed. [`show`] compares each text with what is painted behind it
//! and paints one that nobody could tell from that in the colour of its
//! outline or of its effects. What stays unseen is counted for a warning.

use std::cell::{Cell, RefCell};

use resvg::tiny_skia::{self, Mask, Pixmap};
use typst::layout::{Frame, FrameItem, GroupItem, Point, Transform};
use typst::text::TextItem;
use typst::visualize::{Color, Paint};
use typst_layout::Page;

use super::effects::{EFFECTS_TEXT_MARKER, TEXT_EFFECTS_MARKER, effects_in_note, marker};
use super::frame_raster::{
    Bounds, Grid, clip_bounds, clip_within, draw_item, fill_page, ink_bounds, meet, skia,
};
use crate::ir::Effects;

/// The metadata after a text without any fill, which is not printed; with a
/// `|` at its end, the one before it.
pub(super) const HIDDEN_TEXT_MARKER: &str = "o2p-hidden-text";

/// The numbers of the pages with text that nobody can see.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Unseen {
    pages: Vec<usize>,
}

impl Unseen {
    /// What a warning says of it.
    pub(crate) fn detail(&self) -> Option<String> {
        /// The pages a warning names.
        const NAMED: usize = 20;
        if self.pages.is_empty() {
            return None;
        }
        let pages: Vec<String> = (self.pages.iter().take(NAMED))
            .map(usize::to_string)
            .collect();
        let more: &str = if self.pages.len() > NAMED {
            " and more"
        } else {
            ""
        };
        Some(format!(
            "text on {} {}{more} cannot be seen: it is transparent, or its colour is as good as \
             that of what is behind it",
            if pages.len() == 1 { "page" } else { "pages" },
            pages.join(", "),
        ))
    }
}

thread_local! {
    static PLAIN: Cell<bool> = const { Cell::new(false) };
    static PAGES_SHOWN: Cell<usize> = const { Cell::new(0) };
    static UNSEEN: RefCell<Unseen> = RefCell::default();
}

/// Ends what [`enter`] began, also where the conversion panics.
pub(crate) struct Plain {
    before: bool,
}

/// Convert without the effects of text, if `plain`, until the guard is dropped.
pub(crate) fn enter(plain: bool) -> Plain {
    PAGES_SHOWN.set(0);
    UNSEEN.take();
    Plain {
        before: PLAIN.replace(plain),
    }
}

impl Plain {
    pub(crate) fn unseen(&self) -> Unseen {
        UNSEEN.take()
    }
}

impl Drop for Plain {
    fn drop(&mut self) {
        PLAIN.set(self.before);
    }
}

pub(super) fn is_on() -> bool {
    PLAIN.get()
}

/// Whether a group is the box of a text, with the lines under and through it.
/// Codegen clips it, so that this looks no further than its own marker.
fn is_text_box(group: &GroupItem) -> bool {
    fn is_marked(frame: &Frame) -> bool {
        frame.items().any(|(_, item)| match item {
            FrameItem::Group(group) => group.clip.is_none() && is_marked(&group.frame),
            item => marker(item) == Some(EFFECTS_TEXT_MARKER),
        })
    }
    group.clip.is_some() && is_marked(&group.frame)
}

/// Take the clip off the boxes of text, which may reach beyond them.
pub(super) fn unclip_text(frame: &mut Frame) {
    let mut items: Vec<(Point, FrameItem)> = frame.items().cloned().collect();
    for (_, item) in &mut items {
        if let FrameItem::Group(group) = item {
            if is_text_box(group) {
                group.clip = None;
            } else {
                unclip_text(&mut group.frame);
            }
        }
    }
    frame.clear();
    frame.push_multiple(items);
}

/// `frame` without its text.
pub(super) fn without_text(frame: &Frame) -> Frame {
    let mut rest: Frame = frame.clone();
    rest.clear();
    for (position, item) in frame.items() {
        let kept: FrameItem = match item {
            FrameItem::Text(_) => continue,
            FrameItem::Group(group) if is_text_box(group) => continue,
            FrameItem::Group(group) => {
                let mut group = group.clone();
                group.frame = without_text(&group.frame);
                FrameItem::Group(group)
            }
            item => item.clone(),
        };
        rest.push(*position, kept);
    }
    rest
}

/// The most samples along a page. What is behind a text need not be fine.
const PAGE_SIDE: f64 = 600.0;
/// How far a colour must be from what is behind it, of 255 in any channel.
const TOLD_APART: f64 = 20.0;
/// A text is seen where this share of it can be told from what is behind.
const SEEN_SHARE: f64 = 0.1;
/// Places looked at along and down a text.
const LOOKS: (usize, usize) = (24, 5);

/// Paint what the loss of its effects left unseen, and note what still is.
pub(super) fn show(pages: &mut [Page]) {
    for page in pages.iter_mut() {
        let number: usize = PAGES_SHOWN.get() + 1;
        PAGES_SHOWN.set(number);
        if !holds_text(&page.frame) {
            continue;
        }
        let size = page.frame.size();
        let bounds: Bounds = [0.0, 0.0, size.x.to_pt(), size.y.to_pt()];
        let side: f64 = bounds[2].max(bounds[3]);
        if !side.is_finite() || side <= 0.0 {
            continue;
        }
        let Some(grid) = Grid::over(bounds, 0.0, (PAGE_SIDE / side).min(1.0)) else {
            continue;
        };
        let Some(mut behind) = Pixmap::new(grid.width, grid.height) else {
            continue;
        };
        behind.fill(tiny_skia::Color::WHITE);
        if let Some(fill) = page.fill_or_transparent() {
            fill_page(&mut behind, &fill, bounds, grid);
        }
        let mut look = Look {
            behind,
            grid,
            run: None,
            is_hidden: false,
            has_unseen: false,
        };
        let at = Place {
            transform: Transform::identity(),
            bounds,
        };
        look.over(&mut page.frame, at, None, None);
        if look.has_unseen {
            UNSEEN.with_borrow_mut(|unseen| unseen.pages.push(number));
        }
    }
}

fn holds_text(frame: &Frame) -> bool {
    frame.items().any(|(_, item)| match item {
        FrameItem::Group(group) => holds_text(&group.frame),
        item => matches!(item, FrameItem::Text(_)),
    })
}

/// Where a frame lies on the page, and what of the page it may paint on.
#[derive(Clone, Copy)]
struct Place {
    transform: Transform,
    bounds: Bounds,
}

/// A page as far as it is painted, without its text.
struct Look {
    behind: Pixmap,
    grid: Grid,
    /// The effects of the run that is open.
    run: Option<Effects>,
    /// Whether that is one without any fill, which is not to be printed.
    is_hidden: bool,
    has_unseen: bool,
}

impl Look {
    fn over(&mut self, frame: &mut Frame, at: Place, clip: Option<&Mask>, shape: Option<&Effects>) {
        let mut items: Vec<(Point, FrameItem)> = frame.items().cloned().collect();
        let mut own: Option<Effects> = None;
        let mut changed: bool = false;
        for (position, item) in &mut items {
            if let Some(text) = marker(item) {
                if let Some(effects) = text.strip_prefix(TEXT_EFFECTS_MARKER) {
                    self.run = serde_json::from_str(effects).ok();
                } else if let Some(end) = text.strip_prefix(HIDDEN_TEXT_MARKER) {
                    self.is_hidden = !end.is_empty();
                }
                continue;
            }
            if let Some(effects) = effects_in_note(item) {
                own = Some(effects);
                continue;
            }
            let here: Transform =
                (at.transform).pre_concat(Transform::translate(position.x, position.y));
            match item {
                // An item without text is only painted; the text is not.
                FrameItem::Group(group) if holds_text(&group.frame) => {
                    let transform: Transform = here.pre_concat(group.transform);
                    let shape: Option<Effects> = own.clone().or_else(|| shape.cloned());
                    let Some(curve) = &group.clip else {
                        let at = Place { transform, ..at };
                        self.over(&mut group.frame, at, clip, shape.as_ref());
                        changed = true;
                        continue;
                    };
                    let inner = skia(transform).post_concat(self.grid.to_samples());
                    let Some(bounds) =
                        clip_bounds(curve, transform).and_then(|own| meet(own, at.bounds))
                    else {
                        continue;
                    };
                    let mask = clip_within(&self.behind, clip, curve, inner);
                    let at = Place { transform, bounds };
                    self.over(&mut group.frame, at, mask.as_ref(), shape.as_ref());
                    changed = true;
                }
                FrameItem::Text(text) => {
                    changed |= self.see(
                        text,
                        Place {
                            transform: here,
                            ..at
                        },
                        own.as_ref().or(shape),
                    );
                }
                item => {
                    let on = skia(at.transform).post_concat(self.grid.to_samples());
                    draw_item(&mut self.behind, *position, item, on, clip);
                }
            }
        }
        if changed || own.is_some() {
            items.retain(|(_, item)| {
                effects_in_note(item).is_none()
                    && !matches!(item, FrameItem::Text(text) if text.glyphs.is_empty())
            });
            frame.clear();
            frame.push_multiple(items);
        }
    }

    /// Paint a text that cannot be seen in a colour that can. Returns whether
    /// it did.
    fn see(&mut self, text: &mut TextItem, at: Place, shape: Option<&Effects>) -> bool {
        if text.text.chars().all(char::is_whitespace) {
            return false;
        }
        let mut lone = Frame::hard(typst::layout::Size::zero());
        lone.push(Point::zero(), FrameItem::Text(text.clone()));
        let Some(bounds) = ink_bounds(&lone, at.transform) else {
            return false;
        };
        // What a clip or the page's edge cuts off is dropped elsewhere.
        let Some(bounds) = meet(bounds, at.bounds) else {
            return false;
        };
        let behind: Vec<[f64; 3]> = self.behind(bounds);
        let share = |paint: &Paint| seen_share(paint, &behind);
        if share(&text.fill) >= SEEN_SHARE {
            return false;
        }
        let outline = text
            .stroke
            .as_ref()
            .filter(|line| line.thickness.to_pt() > 0.0);
        // White letters with a dark line around them are seen as they are.
        if let Some(line) = outline
            && !is_clear(&text.fill)
            && share(&line.paint) >= SEEN_SHARE
        {
            return false;
        }
        let candidates = outline
            .map(|line| line.paint.clone())
            .into_iter()
            .chain(self.run.iter().chain(shape).flat_map(colors));
        let best = candidates
            .map(|paint| (share(&paint), paint))
            .filter(|(share, _)| *share >= SEEN_SHARE)
            // The first of those that are seen as well.
            .reduce(|best, next| if next.0 > best.0 + 0.25 { next } else { best });
        let Some((_, paint)) = best else {
            self.has_unseen = true;
            if self.is_hidden {
                text.glyphs.clear();
            }
            return self.is_hidden;
        };
        text.fill = paint;
        text.stroke = None;
        true
    }

    /// The colours at some places in a box of the page.
    fn behind(&self, [left, top, right, bottom]: Bounds) -> Vec<[f64; 3]> {
        let place = |from: f64, to: f64, step: usize, steps: usize| {
            from + (to - from) * (step as f64 + 0.5) / steps as f64
        };
        let sample = |at: f64, from: f64, count: u32| {
            (((at - from) * self.grid.scale).max(0.0) as u32).min(count - 1)
        };
        let mut colors: Vec<[f64; 3]> = Vec::with_capacity(LOOKS.0 * LOOKS.1);
        for row in 0..LOOKS.1 {
            let y = sample(
                place(top, bottom, row, LOOKS.1),
                self.grid.top,
                self.grid.height,
            );
            for column in 0..LOOKS.0 {
                let x = sample(
                    place(left, right, column, LOOKS.0),
                    self.grid.left,
                    self.grid.width,
                );
                if let Some(pixel) = self.behind.pixel(x, y) {
                    colors.push([pixel.red(), pixel.green(), pixel.blue()].map(f64::from));
                }
            }
        }
        colors
    }
}

fn is_clear(paint: &Paint) -> bool {
    matches!(paint, Paint::Solid(color) if color.to_vec4_u8()[3] == 0)
}

/// The share of the places where `paint` differs from the colour there.
fn seen_share(paint: &Paint, behind: &[[f64; 3]]) -> f64 {
    let differs = |color: &Color, behind: &[f64; 3]| {
        let [r, g, b, a] = color.to_vec4_u8().map(f64::from);
        [r, g, b]
            .iter()
            .zip(behind)
            .any(|(own, behind)| (own - behind).abs() * a / 255.0 >= TOLD_APART)
    };
    let count = |color: &Color| behind.iter().filter(|place| differs(color, place)).count() as f64;
    let seen: f64 = match paint {
        Paint::Solid(color) => count(color),
        Paint::Gradient(gradient) => {
            // Which part of the gradient lies where matters little here.
            let stops = gradient.stops_ref();
            stops.iter().map(|(color, _)| count(color)).sum::<f64>() / stops.len().max(1) as f64
        }
        Paint::Tiling(_) => behind.len() as f64,
    };
    seen / behind.len().max(1) as f64
}

/// The colours of effects, the ones that show most of a text's shape first.
fn colors(effects: &Effects) -> Vec<Paint> {
    let relief = effects.relief.as_ref();
    [
        effects.outer_shadow.map(|shadow| shadow.color),
        effects.glow.map(|glow| glow.color),
        effects.inner_shadow.map(|shadow| shadow.color),
        relief
            .and_then(|relief| relief.contour)
            .map(|(_, color)| color),
        relief.and_then(|relief| relief.depth?.color),
    ]
    .into_iter()
    .flatten()
    .map(|[r, g, b]| Paint::Solid(Color::from_u8(r, g, b, 255)))
    .collect()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "plain_text_tests.rs"]
mod tests;
