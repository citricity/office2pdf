//! Windows metafile records (MS-WMF), with or without the placeable header.

use super::dc::{DeviceContext, MM_ANISOTROPIC, Pen, Point, Rgb, Tile};
use super::emf::{average, box_figure};
use super::shapes::{ArcClosing, Path};
use super::text::{Font, TextRecord, decode_ansi, paint};
use super::{read_i16, read_u16, read_u32};
use crate::parser::emf::bitmap::DibSource;

const PLACEABLE_KEY: u32 = 0x9AC6_CDD7;
const PLACEABLE_SIZE: usize = 22;
/// How wide PowerPoint prints a WMF pen of no width, at the picture's own size.
const HAIRLINE_PT: f64 = 0.14;
const MAX_OBJECTS: usize = 1 << 16;

#[derive(Clone)]
enum Object {
    Brush(Option<Rgb>, Option<Tile>),
    /// A monochrome pattern takes the text and background colours that hold
    /// when it paints; `share` is the part of it in the background's.
    MonochromePattern {
        share: f64,
        tile: Option<Tile>,
    },
    Pen(Option<Pen>),
    Font(Font),
    /// Palettes and regions, which only take their place in the table.
    Other,
}

pub(super) fn is_wmf(data: &[u8]) -> bool {
    header_offset(data).is_some()
}

/// Where the `META_HEADER` starts, checked by its fixed fields.
fn header_offset(data: &[u8]) -> Option<usize> {
    let offset = if read_u32(data, 0)? == PLACEABLE_KEY {
        PLACEABLE_SIZE
    } else {
        0
    };
    let memory_or_disk = matches!(read_u16(data, offset)?, 1 | 2);
    (memory_or_disk && read_u16(data, offset + 2)? == 9).then_some(offset)
}

pub(super) fn play(data: &[u8]) -> Option<super::Picture> {
    let header = header_offset(data)?;
    let mut player = Player {
        dc: DeviceContext::new(),
        objects: Vec::new(),
    };
    player.dc.state.mapping.mode = MM_ANISOTROPIC;
    player.set_units_per_inch(96.0);
    if header > 0 {
        // The placeable header's box is the window until a record sets one.
        let side = |offset: usize| read_i16(data, offset).map(f64::from);
        let (left, top, right, bottom) = (side(6)?, side(8)?, side(10)?, side(12)?);
        player.dc.state.mapping.window_origin = (left, top);
        player.set_window_extent((right - left, bottom - top));
        if let Some(per_inch) = read_u16(data, 14).filter(|units| *units > 0) {
            player.set_units_per_inch(f64::from(per_inch));
        }
    }
    let mut offset = header + 18;
    while let (Some(words), Some(kind)) = (read_u32(data, offset), read_u16(data, offset + 4)) {
        let size = (words as usize).saturating_mul(2);
        // The last record of a truncated file is still played.
        let end = offset.saturating_add(size).min(data.len());
        if size < 6 || kind == 0 || player.dc.is_full() {
            break;
        }
        let _ = player.record(kind, data.get(offset + 6..end)?);
        offset = offset.saturating_add(size);
    }
    player.dc.finish()
}

struct Player {
    dc: DeviceContext,
    objects: Vec<Option<Object>>,
}

impl Player {
    fn set_units_per_inch(&mut self, units: f64) {
        self.dc.screen_pixel = units / 96.0;
        self.dc.hatch_pixel = units / 72.0;
        self.dc.hairline = units * HAIRLINE_PT / 72.0;
    }

    /// The picture shows the first window whole; a later one maps onto the
    /// same viewport.
    fn set_window_extent(&mut self, extent: Point) {
        let is_first = !self.dc.has_painted();
        let mapping = &mut self.dc.state.mapping;
        mapping.window_extent = extent;
        if is_first && extent.0 != 0.0 && extent.1 != 0.0 {
            mapping.viewport_extent = (extent.0.abs(), extent.1.abs());
            self.dc.frame = Some([0.0, 0.0, extent.0.abs(), extent.1.abs()]);
        }
    }

    fn insert(&mut self, object: Object) {
        if let Some(slot) = self.objects.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(object);
        } else if self.objects.len() < MAX_OBJECTS {
            self.objects.push(Some(object));
        }
    }

    fn select(&mut self, index: usize) {
        match self.objects.get(index).cloned().flatten() {
            Some(Object::Brush(brush, tile)) => {
                self.dc.state.brush = brush;
                self.dc.state.tile = tile;
                self.dc.state.brush_pattern = None;
            }
            Some(Object::MonochromePattern { share, tile }) => {
                self.dc.state.tile = tile;
                self.dc.state.brush_pattern = Some(share);
            }
            Some(Object::Pen(pen)) => self.dc.state.pen = pen,
            Some(Object::Font(font)) => self.dc.state.font = font,
            Some(Object::Other) | None => {}
        }
    }

    /// Give a selected monochrome pattern the colours of the moment.
    fn mix_pattern(&mut self) {
        if let Some(share) = self.dc.state.brush_pattern {
            let (text, background) = (self.dc.state.text_color, self.dc.state.background);
            let mix =
                |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * share).round() as u8;
            self.dc.state.brush = Some(Rgb(
                mix(text.0, background.0),
                mix(text.1, background.1),
                mix(text.2, background.2),
            ));
        }
    }

    /// Play one record from its parameters, which list a call's arguments
    /// last to first.
    fn record(&mut self, kind: u16, body: &[u8]) -> Option<()> {
        let word = |index: usize| read_i16(body, index * 2).map(f64::from);
        let color = |offset: usize| read_u32(body, offset).map(Rgb::from_colorref);
        // `(x, y)` of a pair stored y first.
        let point = |index: usize| Some((word(index + 1)?, word(index)?));
        // `[left, top, right, bottom]` stored bottom first.
        let sides = |index: usize| {
            Some([
                word(index + 3)?,
                word(index + 2)?,
                word(index + 1)?,
                word(index)?,
            ])
        };
        self.mix_pattern();
        match kind {
            0x001E => self.dc.save(),
            0x0127 => self.dc.restore(i32::from(read_i16(body, 0)?)),
            0x0102 => self.dc.state.opaque_background = read_u16(body, 0)? == 2,
            0x0104 => self.dc.state.rop2 = u32::from(read_u16(body, 0)?),
            0x0106 => self.dc.state.even_odd = read_u16(body, 0)? != 2,
            0x012E => self.dc.state.text_align = u32::from(read_u16(body, 0)?),
            0x0209 => self.dc.state.text_color = color(0)?,
            0x0201 => self.dc.state.background = color(0)?,
            0x020B => self.dc.state.mapping.window_origin = point(0)?,
            0x020C => self.set_window_extent(point(0)?),
            0x020F => {
                let (x, y) = point(0)?;
                let origin = &mut self.dc.state.mapping.window_origin;
                *origin = (origin.0 + x, origin.1 + y);
            }
            0x0410 => {
                // SCALEWINDOWEXT: the divisor and factor of y, then of x.
                let (y_denom, y_num, x_denom, x_num) = (word(0)?, word(1)?, word(2)?, word(3)?);
                if x_denom != 0.0 && y_denom != 0.0 {
                    let extent = &mut self.dc.state.mapping.window_extent;
                    *extent = (extent.0 * x_num / x_denom, extent.1 * y_num / y_denom);
                }
            }
            0x0214 => self.dc.move_to(point(0)?),
            0x0213 => self.dc.draw_to(&[point(0)?], false),
            0x0324 | 0x0325 => {
                let count = usize::from(read_u16(body, 0)?);
                let points = read_points(body, 2, count)?;
                let mut figure = Path::default();
                figure.polyline(&points, false, &self.dc.transform());
                let closed = kind == 0x0324;
                if closed {
                    figure.close();
                }
                self.dc.figure(figure, closed, true);
            }
            0x0538 => {
                let figures = usize::from(read_u16(body, 0)?);
                let matrix = self.dc.transform();
                let mut figure = Path::default();
                let mut at = 2 + figures * 2;
                for index in 0..figures {
                    let count = usize::from(read_u16(body, 2 + index * 2)?);
                    figure.polygon(&read_points(body, at, count)?, &matrix);
                    at += count * 4;
                }
                self.dc.figure(figure, true, true);
            }
            0x041B => {
                let figure = box_figure(sides(0)?, &self.dc.transform());
                self.dc.figure(figure, true, true);
            }
            0x0418 => {
                let figure = Path::ellipse(sides(0)?, &self.dc.transform());
                self.dc.figure(figure, true, true);
            }
            0x061C => {
                let figure = Path::round_rectangle(sides(2)?, point(0)?, &self.dc.transform());
                self.dc.figure(figure, true, true);
            }
            0x0817 | 0x081A | 0x0830 => {
                let closing = match kind {
                    0x081A => ArcClosing::Pie,
                    0x0830 => ArcClosing::Chord,
                    _ => ArcClosing::Open,
                };
                let figure = Path::ellipse_part(
                    sides(4)?,
                    point(2)?,
                    point(0)?,
                    false,
                    closing,
                    &self.dc.transform(),
                );
                self.dc.figure(figure, closing != ArcClosing::Open, true);
            }
            // INTERSECTCLIPRECT and EXCLUDECLIPRECT are left out: PowerPoint
            // plays a WMF without its clip.
            // SELECTCLIPREGION: only the region that clears the clip is read.
            0x012C if read_u16(body, 0)? == 0 => self.dc.select_clip_region(&[], false),
            0x0220 => self.dc.offset_clip(point(0)?),
            0x041F => {
                let (x, y) = point(2)?;
                let pixel = Path::rectangle((x, y), (x + 1.0, y + 1.0), &self.dc.transform());
                self.dc.fill_figure(&pixel, color(0)?);
            }
            0x02FA => {
                let pen =
                    Pen::new(u32::from(read_u16(body, 0)?), word(1)?, color(6)?).map(|pen| Pen {
                        join: "miter",
                        ..pen
                    });
                self.insert(Object::Pen(pen));
            }
            0x02FB => self.insert(Object::Font(read_font(body)?)),
            0x02FC => {
                let style = read_u16(body, 0)?;
                let color = color(2)?;
                let tile = read_u16(body, 6)
                    .and_then(|hatch| Tile::hatch(u32::from(style), u32::from(hatch)));
                self.insert(Object::Brush((style != 1).then_some(color), tile));
            }
            0x0142 => {
                let dib = body.get(4..)?;
                let image = packed_dib(&mut self.dc, dib, None);
                // `BS_DIBPATTERN` keeps to the bitmap's own two colours.
                const BS_DIBPATTERN: u16 = 5;
                let monochrome = read_u16(dib, 14)? == 1 && read_u16(body, 0)? != BS_DIBPATTERN;
                self.insert(match image {
                    Some(image) if monochrome => Object::MonochromePattern {
                        share: f64::from(average(&image).0) / 255.0,
                        tile: Tile::monochrome(image),
                    },
                    image => {
                        let brush = image.as_ref().map(average);
                        Object::Brush(brush, image.and_then(Tile::picture))
                    }
                });
            }
            0x00F7 | 0x01F9 | 0x06FF => self.insert(Object::Other),
            0x012D => self.select(usize::from(read_u16(body, 0)?)),
            0x01F0 => {
                if let Some(slot) = self.objects.get_mut(usize::from(read_u16(body, 0)?)) {
                    *slot = None;
                }
            }
            0x061D => {
                let (width, height) = point(2)?;
                let (x, y) = point(4)?;
                self.dc
                    .pattern_blit([x, y, width, height], read_u32(body, 0)?);
            }
            0x0521 => {
                let count = usize::from(read_u16(body, 0)?);
                let text = body.get(2..2usize.checked_add(count)?)?;
                let reference = point(1 + count.div_ceil(2))?;
                let (text, _) = self.dc.state.font.decode(text, None);
                paint(
                    &mut self.dc,
                    TextRecord {
                        reference,
                        options: 0,
                        rectangle: [0.0; 4],
                        text,
                        steps: None,
                    },
                );
            }
            0x0A32 => self.text_record(body)?,
            0x0922 | 0x0940 | 0x0B23 | 0x0B41 | 0x0F43 | 0x0D33 => self.blit_record(kind, body)?,
            _ => {}
        }
        Some(())
    }

    /// `EXTTEXTOUT`.
    fn text_record(&mut self, body: &[u8]) -> Option<()> {
        const RECTANGLE_OPTIONS: u16 = 0x6;
        let side = |index: usize| read_i16(body, index * 2).map(f64::from);
        let count = usize::from(read_u16(body, 4)?);
        let options = read_u16(body, 6)?;
        let (rectangle, start): (_, usize) = if options & RECTANGLE_OPTIONS != 0 {
            ([side(4)?, side(5)?, side(6)?, side(7)?], 16)
        } else {
            ([0.0; 4], 8)
        };
        let bytes = body.get(start..start.checked_add(count)?)?;
        let steps_at = start + count.next_multiple_of(2);
        let steps: Option<Vec<f64>> = (0..count)
            .map(|index| read_i16(body, steps_at + index * 2).map(f64::from))
            .collect();
        let (text, steps) = self.dc.state.font.decode(bytes, steps);
        paint(
            &mut self.dc,
            TextRecord {
                reference: (side(1)?, side(0)?),
                options: u32::from(options),
                rectangle,
                text,
                steps,
            },
        );
        Some(())
    }

    /// The bitmap blits. Each lists its raster operation, its source and its
    /// destination, then the bitmap; one without a bitmap has a filler word
    /// between the source and the destination.
    fn blit_record(&mut self, kind: u16, body: &[u8]) -> Option<()> {
        let word = |index: usize| read_i16(body, index * 2);
        let size = |index: usize| {
            Some([
                f64::from(word(index + 3)?),
                f64::from(word(index + 2)?),
                f64::from(word(index + 1)?),
                f64::from(word(index)?),
            ])
        };
        let rop = read_u32(body, 0)?;
        // The source's `(x, y, width, height)`, then the destination's.
        let (source, from_bottom, destination, bitmap_at) = match kind {
            0x0940 | 0x0922 => {
                // DIBBITBLT, BITBLT: the source is the destination's size.
                let source = (word(3)?, word(2)?, word(5)?, word(4)?);
                (source, false, size(4)?, 8)
            }
            0x0B41 | 0x0B23 => {
                let source = (word(5)?, word(4)?, word(3)?, word(2)?);
                (source, false, size(6)?, 10)
            }
            0x0F43 => {
                let source = (word(6)?, word(5)?, word(4)?, word(3)?);
                (source, true, size(7)?, 11)
            }
            _ => {
                // SETDIBTODEV: no raster operation; scan lines first.
                let source = (word(4)?, word(3)?, word(6)?, word(5)?);
                let destination = size(5)?;
                return self.paint_dib(body.get(18..)?, source, true, destination, 0x00CC_0020);
            }
        };
        // The record's own size says whether a bitmap follows.
        if body.len() < bitmap_at * 2 + 12 {
            let shifted = size(if matches!(kind, 0x0940 | 0x0922) {
                5
            } else {
                7
            })?;
            self.dc.pattern_blit(shifted, rop);
            return Some(());
        }
        if matches!(kind, 0x0922 | 0x0B23) {
            // A device-dependent bitmap.
            return None;
        }
        self.paint_dib(
            body.get(bitmap_at * 2..)?,
            source,
            from_bottom,
            destination,
            rop,
        )
    }

    fn paint_dib(
        &mut self,
        dib: &[u8],
        (x, y, width, height): (i16, i16, i16, i16),
        from_bottom: bool,
        destination: [f64; 4],
        rop: u32,
    ) -> Option<()> {
        let rows = super::read_i32(dib, 8)?;
        let (x, mut y) = (i32::from(x), i32::from(y));
        let (width, height) = (i32::from(width), i32::from(height));
        if from_bottom && rows > 0 {
            y = rows.saturating_sub(y).saturating_sub(height);
        }
        let image = packed_dib(&mut self.dc, dib, Some((x, y, width, height)))?;
        self.dc.blit(destination, image, rop);
        Some(())
    }
}

/// A bitmap whose bits follow its header and colour table directly.
fn packed_dib(
    dc: &mut DeviceContext,
    dib: &[u8],
    source: Option<(i32, i32, i32, i32)>,
) -> Option<image::RgbaImage> {
    const BI_BITFIELDS: u32 = 3;
    let header = read_u32(dib, 0)? as usize;
    let depth = read_u16(dib, 14)?;
    let used = read_u32(dib, 32)? as usize;
    let colors = match depth {
        1 | 4 | 8 if used == 0 => 1usize << depth,
        1 | 4 | 8 => used.min(1 << depth),
        _ => used.min(256),
    };
    let masks = if header == 40 && read_u32(dib, 16)? == BI_BITFIELDS {
        12
    } else {
        0
    };
    let bits = header.checked_add(masks)?.checked_add(colors * 4)?;
    dc.decode_dib(
        dib,
        &DibSource {
            bmi_offset: 0,
            bmi_size: bits,
            bits_offset: bits,
            bits_size: dib.len().checked_sub(bits)?,
            source,
            per_pixel_alpha: false,
            constant_alpha: 255,
        },
    )
}

fn read_font(body: &[u8]) -> Option<Font> {
    let face: Vec<u8> = body
        .get(18..)?
        .iter()
        .copied()
        .take(32)
        .take_while(|&byte| byte != 0)
        .collect();
    Some(Font {
        height: i32::from(read_i16(body, 0)?),
        escapement: i32::from(read_i16(body, 4)?),
        weight: i32::from(read_i16(body, 8)?),
        italic: body[10] != 0,
        underline: body[11] != 0,
        strikeout: body[12] != 0,
        charset: body[13],
        pitch_and_family: body[17],
        face: decode_ansi(&face, 0).into_iter().collect(),
    })
}

fn read_points(body: &[u8], offset: usize, count: usize) -> Option<Vec<Point>> {
    (0..count)
        .map(|index| {
            let at = offset + index * 4;
            Some((
                f64::from(read_i16(body, at)?),
                f64::from(read_i16(body, at + 2)?),
            ))
        })
        .collect()
}
