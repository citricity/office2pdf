//! Excel's conditional-format icons other than its arrows and plain discs.
//!
//! Windows Excel prints each as a 24 x 24px sprite. The shapes here are read
//! off those sprites, in sprite pixels.

use super::tables::format_geometry;
use super::*;
use crate::ir::{
    ICON_BARS, ICON_BOXES, ICON_CHECK, ICON_CHECK_DISC, ICON_CROSS, ICON_CROSS_DISC, ICON_DASH,
    ICON_DIAMOND, ICON_EXCLAMATION, ICON_EXCLAMATION_DISC, ICON_FLAG, ICON_FRAMED_LIGHT,
    ICON_QUARTERS, ICON_STAR, ICON_STAR_EMPTY, ICON_STAR_HALF, ICON_TRIANGLE_DOWN,
    ICON_TRIANGLE_UP, ICON_WARNING,
};

/// The side of a sprite, in its own pixels.
const SPRITE_PX: f64 = 24.0;
/// The paint of the parts an icon's band does not colour.
const OUTLINE_GRAY: Color = Color::new(114, 114, 114);
const EMPTY_GRAY: Color = Color::new(179, 179, 179);
const FULL_BLUE: Color = Color::new(74, 125, 177);
const FULL_BLUE_OUTLINE: Color = Color::new(51, 95, 140);
const FRAME: Color = Color::new(80, 80, 80);
const FRAME_OUTLINE: Color = Color::new(48, 48, 48);

type Px = (f64, f64);

/// A star's outline, clockwise from its top.
const STAR: [Px; 10] = [
    (12.0, 1.3),
    (14.4, 9.8),
    (22.5, 9.8),
    (16.2, 14.2),
    (18.9, 22.5),
    (12.0, 17.2),
    (5.1, 22.5),
    (7.8, 14.2),
    (1.5, 9.8),
    (9.6, 9.8),
];

/// Windows Excel's down arrow, whose head is a chevron.
const ARROW_DOWN: [Px; 9] = [
    (9.5, 1.5),
    (14.5, 1.5),
    (14.5, 13.8),
    (20.6, 7.7),
    (20.6, 13.8),
    (12.0, 22.4),
    (3.4, 13.8),
    (3.4, 7.7),
    (9.5, 13.8),
];
/// The same pointing down and right.
const ARROW_DOWN_RIGHT: [Px; 9] = [
    (3.4, 6.5),
    (6.5, 3.4),
    (16.9, 13.8),
    (16.9, 4.8),
    (20.6, 8.5),
    (20.6, 20.6),
    (8.5, 20.6),
    (4.8, 16.9),
    (13.8, 16.9),
];

/// Windows Excel's arrow, or `None` for any other icon. Excel for Mac's has a
/// solid head.
pub(super) fn windows_arrow_sprite(
    glyph: &str,
    paint: Option<IconShading>,
    side: f64,
) -> Option<String> {
    let paint = paint?;
    let turned = |points: [Px; 9], turn: fn(Px) -> Px| points.map(turn);
    let points: [Px; 9] = match glyph {
        crate::ir::ICON_ARROW_DOWN => ARROW_DOWN,
        crate::ir::ICON_ARROW_UP => turned(ARROW_DOWN, |(x, y)| (x, SPRITE_PX - y)),
        crate::ir::ICON_ARROW_RIGHT => turned(ARROW_DOWN, |(x, y)| (y, x)),
        crate::ir::ICON_ARROW_DOWN_RIGHT => ARROW_DOWN_RIGHT,
        crate::ir::ICON_ARROW_UP_RIGHT => turned(ARROW_DOWN_RIGHT, |(x, y)| (x, SPRITE_PX - y)),
        _ => return None,
    };
    let mut sprite = Sprite::new(side);
    sprite.polygon(&points, Some(paint.fill_start), Some(paint.outline));
    Some(sprite.finish())
}

/// Draws parts in sprite pixels onto a square of `side` points.
struct Sprite {
    side: f64,
    parts: String,
}

impl Sprite {
    fn new(side: f64) -> Self {
        Self {
            side,
            parts: String::new(),
        }
    }

    fn pt(&self, px: f64) -> String {
        format!("{}pt", format_geometry(px * self.side / SPRITE_PX))
    }

    fn place(&mut self, x: f64, y: f64, shape: &str) {
        let (dx, dy) = (self.pt(x), self.pt(y));
        let _ = write!(
            self.parts,
            "#place(top + left, dx: {dx}, dy: {dy}, {shape})"
        );
    }

    /// One sprite pixel of outline.
    fn outline(&self, color: Color) -> String {
        format!("{} + {}", self.pt(1.0), rgb(&color))
    }

    /// A polygon whose vertices run along the middle of its outline.
    fn polygon(&mut self, points: &[Px], fill: Option<Color>, outline: Option<Color>) {
        let vertices: Vec<String> = points
            .iter()
            .map(|(x, y)| format!("({}, {})", self.pt(*x), self.pt(*y)))
            .collect();
        let fill = fill.map_or("none".to_string(), |color| rgb(&color));
        let stroke = outline.map_or("none".to_string(), |color| self.outline(color));
        self.place(
            0.0,
            0.0,
            &format!(
                "polygon(fill: {fill}, stroke: {stroke}, {})",
                vertices.join(", ")
            ),
        );
    }

    fn rect(&mut self, (x0, y0): Px, (x1, y1): Px, radius: f64, fill: Color, outline: Color) {
        let shape = format!(
            "rect(width: {}, height: {}, radius: {}, fill: {}, stroke: {})",
            self.pt(x1 - x0),
            self.pt(y1 - y0),
            self.pt(radius),
            rgb(&fill),
            self.outline(outline)
        );
        self.place(x0, y0, &shape);
    }

    fn circle(&mut self, (x, y): Px, radius: f64, fill: Color, outline: Option<Color>) {
        let stroke = outline.map_or("none".to_string(), |color| self.outline(color));
        let shape = format!(
            "circle(radius: {}, fill: {}, stroke: {stroke})",
            self.pt(radius),
            rgb(&fill)
        );
        self.place(x - radius, y - radius, &shape);
    }

    /// The disc Excel draws its icons on: 22 of the 24 pixels.
    fn disc(&mut self, paint: IconShading) {
        self.circle((12.0, 12.0), 10.5, paint.fill_start, Some(paint.outline));
    }

    /// White strokes across a disc.
    fn mark(&mut self, points: &[Px]) {
        for ends in points.windows(2) {
            let shape = format!(
                "line(start: ({}, {}), end: ({}, {}), stroke: (paint: white, thickness: {}, cap: \"square\"))",
                self.pt(ends[0].0),
                self.pt(ends[0].1),
                self.pt(ends[1].0),
                self.pt(ends[1].1),
                self.pt(2.4)
            );
            self.place(0.0, 0.0, &shape);
        }
    }

    fn finish(self) -> String {
        let side = format_geometry(self.side);
        format!("box(width: {side}pt, height: {side}pt)[{}]", self.parts)
    }
}

/// The drawn sprite of an icon, or `None` for the arrows, the plain disc and
/// characters no icon set uses. `paint` is its band's.
pub(super) fn icon_sprite(glyph: &str, paint: Option<IconShading>, side: f64) -> Option<String> {
    let paint = paint.unwrap_or(IconShading {
        fill_start: FRAME,
        fill_end: FRAME,
        outline: FRAME_OUTLINE,
    });
    let (fill, outline) = (Some(paint.fill_start), Some(paint.outline));
    let mut sprite = Sprite::new(side);
    let level = |set: &[&str]| set.iter().position(|icon| *icon == glyph);
    match glyph {
        ICON_FLAG => {
            sprite.polygon(
                &[(5.0, 1.0), (7.0, 1.0), (7.0, 23.0), (5.0, 23.0)],
                Some(OUTLINE_GRAY),
                None,
            );
            sprite.polygon(&[(8.5, 1.8), (20.0, 7.5), (8.5, 13.2)], fill, outline);
        }
        ICON_FRAMED_LIGHT => {
            sprite.rect((1.5, 1.5), (22.5, 22.5), 1.0, FRAME, FRAME_OUTLINE);
            sprite.circle((12.0, 12.0), 7.0, paint.fill_start, None);
        }
        ICON_DIAMOND => sprite.polygon(
            &[(12.0, 1.7), (22.3, 12.0), (12.0, 22.3), (1.7, 12.0)],
            fill,
            outline,
        ),
        ICON_WARNING => {
            sprite.polygon(&[(12.0, 2.8), (22.3, 20.5), (1.7, 20.5)], fill, outline);
        }
        ICON_CROSS_DISC => {
            sprite.disc(paint);
            sprite.mark(&[(7.5, 7.5), (16.5, 16.5)]);
            sprite.mark(&[(16.5, 7.5), (7.5, 16.5)]);
        }
        ICON_EXCLAMATION_DISC => {
            sprite.disc(paint);
            let white = Some(Color::new(255, 255, 255));
            sprite.polygon(
                &[(10.0, 3.8), (14.0, 3.8), (13.4, 15.4), (10.6, 15.4)],
                white,
                None,
            );
            sprite.circle((12.0, 19.0), 1.4, Color::new(255, 255, 255), None);
        }
        ICON_CHECK_DISC => {
            sprite.disc(paint);
            sprite.mark(&[(6.8, 13.2), (10.2, 16.4), (16.6, 7.6)]);
        }
        ICON_CROSS => sprite.polygon(
            &[
                (5.0, 1.7),
                (12.0, 8.7),
                (19.0, 1.7),
                (22.3, 5.0),
                (15.3, 12.0),
                (22.3, 19.0),
                (19.0, 22.3),
                (12.0, 15.3),
                (5.0, 22.3),
                (1.7, 19.0),
                (8.7, 12.0),
                (1.7, 5.0),
            ],
            fill,
            outline,
        ),
        ICON_EXCLAMATION => {
            sprite.polygon(
                &[(8.6, 1.5), (14.8, 1.5), (13.6, 15.5), (9.8, 15.5)],
                fill,
                outline,
            );
            sprite.circle((11.7, 20.1), 2.4, paint.fill_start, outline);
        }
        ICON_CHECK => sprite.polygon(
            &[
                (19.9, 2.4),
                (22.5, 4.8),
                (9.6, 21.3),
                (1.7, 12.5),
                (4.6, 10.0),
                (9.5, 15.0),
            ],
            fill,
            outline,
        ),
        ICON_STAR_EMPTY => {
            sprite.polygon(&STAR, Some(Color::new(255, 255, 255)), Some(OUTLINE_GRAY));
        }
        ICON_STAR => sprite.polygon(&STAR, fill, outline),
        ICON_STAR_HALF => {
            sprite.polygon(&STAR, Some(Color::new(255, 255, 255)), Some(OUTLINE_GRAY));
            let left: [Px; 6] = [STAR[0], STAR[5], STAR[6], STAR[7], STAR[8], STAR[9]];
            sprite.polygon(&left, fill, None);
            for ends in [5, 6, 7, 8, 9] {
                sprite.polygon(&[STAR[ends], STAR[(ends + 1) % 10]], None, outline);
            }
        }
        ICON_TRIANGLE_DOWN => {
            sprite.polygon(&[(1.9, 5.5), (22.1, 5.5), (12.0, 17.2)], fill, outline);
        }
        ICON_TRIANGLE_UP => {
            sprite.polygon(&[(12.0, 5.8), (22.1, 17.5), (1.9, 17.5)], fill, outline);
        }
        ICON_DASH => sprite.rect(
            (1.5, 8.5),
            (22.5, 15.5),
            0.0,
            paint.fill_start,
            paint.outline,
        ),
        _ => {
            if let Some(full) = level(&ICON_BARS) {
                // The empty bars first: a full one's outline covers the edge
                // it shares.
                for bar in (0..4).rev() {
                    let x = 1.5 + 5.2 * bar as f64;
                    let (fill, outline) = level_paint(bar < full);
                    let top = 13.5 - 4.0 * bar as f64;
                    sprite.rect((x, top), (x + 5.2, 22.5), 0.0, fill, outline);
                }
            } else if let Some(full) = level(&ICON_BOXES) {
                for (order, (x, y)) in [(0.5, 11.5), (11.5, 11.5), (0.5, 0.5), (11.5, 0.5)]
                    .into_iter()
                    .enumerate()
                    .rev()
                {
                    let (fill, outline) = level_paint(order < full);
                    sprite.rect((x, y), (x + 11.0, y + 11.0), 1.0, fill, outline);
                }
            } else {
                let quarters = level(&ICON_QUARTERS)?;
                sprite.circle((12.0, 12.0), 10.5, Color::new(255, 255, 255), None);
                let radius = sprite.pt(10.5);
                let disc = format!("circle(radius: {radius}, fill: {})", rgb(&FRAME));
                // Each quarter is its corner of the disc, clockwise from the
                // upper right one.
                for (corner, (x, y)) in [
                    ("top + right", (12.0, 1.5)),
                    ("bottom + right", (12.0, 12.0)),
                    ("bottom + left", (1.5, 12.0)),
                    ("top + left", (1.5, 1.5)),
                ]
                .into_iter()
                .take(quarters)
                {
                    let shape = format!(
                        "box(width: {radius}, height: {radius}, clip: true)[#place({corner}, {disc})]"
                    );
                    sprite.place(x, y, &shape);
                }
                let ring = format!(
                    "circle(radius: {}, stroke: {})",
                    sprite.pt(10.5),
                    sprite.outline(FRAME)
                );
                sprite.place(1.5, 1.5, &ring);
            }
        }
    }
    Some(sprite.finish())
}

/// The fill and outline of one step of a rating, full or empty.
fn level_paint(full: bool) -> (Color, Color) {
    if full {
        (FULL_BLUE, FULL_BLUE_OUTLINE)
    } else {
        (EMPTY_GRAY, OUTLINE_GRAY)
    }
}
