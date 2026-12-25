//! Enhanced metafile records (MS-EMF).

use std::collections::HashMap;

use super::dc::{DeviceContext, Matrix, Pen, Point, Rgb, Tile, compose};
use super::plus::{self, Plus};
use super::shapes::{ArcClosing, Path};
use super::text::{ETO_GLYPH_INDEX, Font, TextRecord};
use super::{read_f32, read_i16, read_i32, read_u16, read_u32, text};
use crate::parser::emf::bitmap::DibSource;

const ROP_SRCCOPY: u32 = 0x00CC_0020;
const STOCK_OBJECT: u32 = 0x8000_0000;
const RGN_AND: u32 = 1;
const RGN_COPY: u32 = 5;
const AC_SRC_ALPHA: u8 = 1;
const ETO_NO_RECT: u32 = 0x100;
const ETO_SMALL_CHARS: u32 = 0x200;

#[derive(Clone)]
enum Object {
    Brush(Option<Rgb>, Option<Tile>),
    Pen(Option<Pen>),
    Font(Font),
}

pub(super) fn is_emf(data: &[u8]) -> bool {
    read_u32(data, 0) == Some(1) && data.get(40..44) == Some(b" EMF")
}

pub(super) fn play(data: &[u8]) -> Option<super::Picture> {
    let mut player = Player {
        dc: DeviceContext::new(),
        objects: HashMap::new(),
        plus: None,
    };
    player.read_header(data)?;
    if plus::draws(
        records(data)
            .filter_map(|(kind, record)| plus_comment(kind, record))
            .flat_map(plus::records)
            .map(|(kind, _, _)| kind),
    ) {
        player.plus = Some(Plus::new(&player.dc));
    }
    for (kind, record) in records(data) {
        if player.dc.is_full() {
            break;
        }
        // A record too short for its own fields is left out.
        let _ = player.record(kind, record);
    }
    player.dc.finish()
}

/// The records up to the one that ends the file, each whole.
fn records(data: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    const EMR_EOF: u32 = 14;
    let mut offset = 0usize;
    std::iter::from_fn(move || {
        let kind = read_u32(data, offset)?;
        let size = read_u32(data, offset + 4)? as usize;
        let record = data.get(offset..offset.checked_add(size)?)?;
        if size < 8 || kind == EMR_EOF {
            return None;
        }
        offset += size;
        Some((kind, record))
    })
}

/// The EMF+ records in a comment that holds some.
fn plus_comment(kind: u32, record: &[u8]) -> Option<&[u8]> {
    const EMR_GDICOMMENT: u32 = 70;
    if kind != EMR_GDICOMMENT || record.get(12..16) != Some(b"EMF+") {
        return None;
    }
    let size = read_u32(record, 8)? as usize;
    record.get(16..12usize.checked_add(size)?.min(record.len()))
}

struct Player {
    dc: DeviceContext,
    objects: HashMap<u32, Object>,
    /// The EMF+ side of a file that has one.
    plus: Option<Plus>,
}

impl Player {
    fn read_header(&mut self, data: &[u8]) -> Option<()> {
        let pixels = pair(data, 72)?;
        let millimeters = pair(data, 80)?;
        // PowerPoint goes by the whole millimetres, not by the micrometres a
        // longer header adds.
        if pixels.0 > 0.0 && pixels.1 > 0.0 && millimeters.0 > 0.0 && millimeters.1 > 0.0 {
            self.dc.pixels_per_mm = (pixels.0 / millimeters.0, pixels.1 / millimeters.1);
        }
        let (per_mm_x, per_mm_y) = self.dc.pixels_per_mm;
        self.set_dpi((per_mm_x * 25.4, per_mm_y * 25.4));
        // `rclFrame` counts hundredths of a millimetre.
        let [left, top, right, bottom] = rect(data, 24)?;
        if right > left && bottom > top {
            self.dc.frame = Some([
                left / 100.0 * per_mm_x,
                top / 100.0 * per_mm_y,
                right / 100.0 * per_mm_x,
                bottom / 100.0 * per_mm_y,
            ]);
        }
        Some(())
    }

    fn set_dpi(&mut self, (x, y): Point) {
        let pixel = (x * y).sqrt() / 96.0;
        if pixel.is_finite() && pixel > 0.0 {
            self.dc.screen_pixel = pixel;
            self.dc.hairline = pixel;
            self.dc.hatch_pixel = pixel * 4.0 / 3.0;
        }
    }

    /// Play one record; offsets count from its start, header included.
    fn record(&mut self, kind: u32, record: &[u8]) -> Option<()> {
        if let Some(comment) = plus_comment(kind, record)
            && let Some(plus) = self.plus.as_mut()
        {
            let gdi_draws = plus.play(&mut self.dc, comment);
            self.dc.set_muted(!gdi_draws);
        }
        let value = || read_u32(record, 8);
        match kind {
            2..=6 | 85..=89 => self.points_record(kind, record)?,
            7 | 8 | 90 | 91 => self.poly_poly_record(kind, record)?,
            9 => self.dc.state.mapping.window_extent = pair(record, 8)?,
            10 => self.dc.state.mapping.window_origin = pair(record, 8)?,
            11 => self.dc.state.mapping.viewport_extent = pair(record, 8)?,
            12 => self.dc.state.mapping.viewport_origin = pair(record, 8)?,
            // The resolution an EMF+ header states overrides the device's.
            70 if record.get(12..18) == Some(b"EMF+\x01\x40") => {
                self.dc.widened_lines = true;
                self.set_dpi(pair(record, 36)?);
            }
            15 => {
                // SETPIXELV
                let (x, y) = pair(record, 8)?;
                let color = Rgb::from_colorref(read_u32(record, 16)?);
                let pixel = Path::rectangle((x, y), (x + 1.0, y + 1.0), &self.dc.transform());
                self.dc.fill_figure(&pixel, color);
            }
            17 => self.dc.state.mapping.mode = value()?,
            18 => self.dc.state.opaque_background = value()? == 2,
            19 => self.dc.state.even_odd = value()? == 1,
            20 => self.dc.state.rop2 = value()?,
            22 => self.dc.state.text_align = value()?,
            24 => self.dc.state.text_color = Rgb::from_colorref(value()?),
            25 => self.dc.state.background = Rgb::from_colorref(value()?),
            26 => self.dc.offset_clip(pair(record, 8)?),
            27 => self.dc.move_to(pair(record, 8)?),
            28 => self.dc.set_meta_region(),
            29 | 30 => {
                let [left, top, right, bottom] = rect(record, 8)?;
                let corners = [(left, top), (right, bottom)];
                if kind == 30 {
                    self.dc.intersect_clip_rect(corners);
                } else {
                    self.dc.exclude_clip_rect(corners);
                }
            }
            31 | 32 => {
                // SCALEVIEWPORTEXTEX, SCALEWINDOWEXTEX
                let (x_num, x_denom) = pair(record, 8)?;
                let (y_num, y_denom) = pair(record, 16)?;
                if x_denom != 0.0 && y_denom != 0.0 {
                    let mapping = &mut self.dc.state.mapping;
                    let extent = if kind == 31 {
                        &mut mapping.viewport_extent
                    } else {
                        &mut mapping.window_extent
                    };
                    *extent = (extent.0 * x_num / x_denom, extent.1 * y_num / y_denom);
                }
            }
            33 => self.dc.save(),
            34 => self.dc.restore(read_i32(record, 8)?),
            35 => self.dc.state.world = xform(record, 8)?,
            36 => {
                let matrix = xform(record, 8)?;
                let world = self.dc.state.world;
                self.dc.state.world = match read_u32(record, 32)? {
                    1 => super::dc::IDENTITY,
                    2 => compose(matrix, world),
                    3 => compose(world, matrix),
                    4 => matrix,
                    _ => world,
                };
            }
            37 => self.select(value()?),
            38 => {
                // CREATEPEN
                let pen = Pen::new(
                    read_u32(record, 12)?,
                    f64::from(read_i32(record, 16)?),
                    Rgb::from_colorref(read_u32(record, 24)?),
                );
                self.objects.insert(value()?, Object::Pen(pen));
            }
            39 => {
                // CREATEBRUSHINDIRECT
                let style = read_u32(record, 12)?;
                let color = Rgb::from_colorref(read_u32(record, 16)?);
                let tile = read_u32(record, 20).and_then(|hatch| Tile::hatch(style, hatch));
                self.objects
                    .insert(value()?, Object::Brush((style != 1).then_some(color), tile));
            }
            40 => {
                self.objects.remove(&value()?);
            }
            42 | 43 => {
                let [left, top, right, bottom] = rect(record, 8)?;
                let matrix = self.dc.transform();
                let figure = if kind == 42 {
                    Path::ellipse([left, top, right, bottom], &matrix)
                } else {
                    box_figure([left, top, right, bottom], &matrix)
                };
                self.dc.figure(figure, true, true);
            }
            44 => {
                let figure = Path::round_rectangle(
                    rect(record, 8)?,
                    pair(record, 24)?,
                    &self.dc.transform(),
                );
                self.dc.figure(figure, true, true);
            }
            45..=47 => {
                let closing = match kind {
                    46 => ArcClosing::Chord,
                    47 => ArcClosing::Pie,
                    _ => ArcClosing::Open,
                };
                let figure = Path::ellipse_part(
                    rect(record, 8)?,
                    pair(record, 24)?,
                    pair(record, 32)?,
                    self.dc.state.clockwise_arcs,
                    closing,
                    &self.dc.transform(),
                );
                self.dc.figure(figure, closing != ArcClosing::Open, true);
            }
            54 => self.dc.draw_to(&[pair(record, 8)?], false),
            57 => self.dc.state.clockwise_arcs = value()? == 2,
            59 => self.dc.begin_path(),
            60 => self.dc.end_path(),
            61 => self.dc.close_figure(),
            62 => self.dc.paint_ended_path(true, false),
            63 => self.dc.paint_ended_path(true, true),
            64 => self.dc.paint_ended_path(false, true),
            67 => self.dc.select_clip_path(value()? == RGN_COPY),
            68 => self.dc.abort_path(),
            71 => {
                // FILLRGN
                if let Some(Object::Brush(brush, tile)) = self.object(read_u32(record, 28)?) {
                    let rects = region(record, 32)?;
                    self.dc.fill_with(&Path::rectangles(&rects), brush, tile);
                }
            }
            74 => {
                // PAINTRGN
                let rects = region(record, 28)?;
                self.dc.figure(Path::rectangles(&rects), true, false);
            }
            75 => {
                // EXTSELECTCLIPRGN
                let mode = read_u32(record, 12)?;
                let rects = if value()? == 0 {
                    Vec::new()
                } else {
                    region(record, 16)?
                };
                match mode {
                    RGN_AND if rects.is_empty() => {}
                    RGN_AND => self.dc.select_clip_region(&rects, true),
                    RGN_COPY => self.dc.select_clip_region(&rects, false),
                    // Unions and differences: keep the clip as it is.
                    _ => {}
                }
            }
            76 | 77 | 78 | 114 | 116 => self.blit_record(kind, record)?,
            80 | 81 => self.stretch_dibits_record(kind, record)?,
            82 => {
                let font = read_font(record)?;
                self.objects.insert(value()?, Object::Font(font));
            }
            83 | 84 => self.text_record(kind, record)?,
            93 | 94 => {
                // CREATEMONOBRUSH, CREATEDIBPATTERNBRUSHPT
                let image = self.dib(record, 16, None);
                let brush = image.as_ref().map(average);
                self.objects.insert(
                    value()?,
                    Object::Brush(brush, image.and_then(Tile::picture)),
                );
            }
            95 => {
                // EXTCREATEPEN
                let style = read_u32(record, 28)?;
                const PS_GEOMETRIC: u32 = 0x1_0000;
                let width = if style & PS_GEOMETRIC != 0 {
                    f64::from(read_i32(record, 32)?)
                } else {
                    0.0
                };
                let hollow = read_u32(record, 36)? == 1;
                let color = Rgb::from_colorref(read_u32(record, 40)?);
                let pen = Pen::new(style, width, color).filter(|_| !hollow);
                self.objects.insert(value()?, Object::Pen(pen));
            }
            108 => self.small_text_record(record)?,
            118 => self.gradient_record(record)?,
            _ => {}
        }
        Some(())
    }

    fn object(&self, handle: u32) -> Option<Object> {
        if handle & STOCK_OBJECT == 0 {
            return self.objects.get(&handle).cloned();
        }
        let gray = |level: u8| Some(Object::Brush(Some(Rgb(level, level, level)), None));
        match handle & !STOCK_OBJECT {
            0 => gray(255),
            1 => gray(192),
            2 => gray(128),
            3 => gray(64),
            4 => gray(0),
            5 => Some(Object::Brush(None, None)),
            6 => Some(Object::Pen(Pen::new(0, 0.0, Rgb::WHITE))),
            7 => Some(Object::Pen(Pen::new(0, 0.0, Rgb::BLACK))),
            8 => Some(Object::Pen(None)),
            10..=17 => Some(Object::Font(Font::default())),
            _ => None,
        }
    }

    fn select(&mut self, handle: u32) {
        match self.object(handle) {
            Some(Object::Brush(brush, tile)) => {
                self.dc.state.brush = brush;
                self.dc.state.tile = tile;
            }
            Some(Object::Pen(pen)) => self.dc.state.pen = pen,
            Some(Object::Font(font)) => self.dc.state.font = font,
            None => {}
        }
    }

    /// `POLYBEZIER`, `POLYGON`, `POLYLINE` and the `TO` forms, in 32 or 16
    /// bits.
    fn points_record(&mut self, kind: u32, record: &[u8]) -> Option<()> {
        let small = kind >= 85;
        let count = read_u32(record, 24)? as usize;
        let points = read_points(record, 28, count, small)?;
        let (curves, closed, continues) = match if small { kind - 83 } else { kind } {
            2 => (true, false, false),
            3 => (false, true, false),
            4 => (false, false, false),
            5 => (true, false, true),
            _ => (false, false, true),
        };
        if continues {
            self.dc.draw_to(&points, curves);
            return Some(());
        }
        let mut figure = Path::default();
        figure.polyline(&points, curves, &self.dc.transform());
        if closed {
            figure.close();
        }
        self.dc.figure(figure, closed, true);
        Some(())
    }

    fn poly_poly_record(&mut self, kind: u32, record: &[u8]) -> Option<()> {
        let small = kind >= 90;
        let closed = matches!(kind, 8 | 91);
        let figures = read_u32(record, 24)? as usize;
        let count = read_u32(record, 28)? as usize;
        let points_at = 32usize.checked_add(figures.checked_mul(4)?)?;
        let points = read_points(record, points_at, count, small)?;
        let matrix = self.dc.transform();
        let mut figure = Path::default();
        let mut rest = points.as_slice();
        for index in 0..figures {
            let size = read_u32(record, 32 + index * 4)? as usize;
            let (part, tail) = rest.split_at_checked(size)?;
            rest = tail;
            if closed {
                figure.polygon(part, &matrix);
            } else {
                figure.polyline(part, false, &matrix);
            }
        }
        self.dc.figure(figure, closed, true);
        Some(())
    }

    /// The bitmap whose place the record gives at `fields`: offset and size
    /// of its header, then of its bits.
    fn dib(
        &mut self,
        record: &[u8],
        fields: usize,
        source: Option<(i32, i32, i32, i32)>,
    ) -> Option<image::RgbaImage> {
        self.dc.decode_dib(
            record,
            &DibSource {
                bmi_offset: read_u32(record, fields)? as usize,
                bmi_size: read_u32(record, fields + 4)? as usize,
                bits_offset: read_u32(record, fields + 8)? as usize,
                bits_size: read_u32(record, fields + 12)? as usize,
                source,
                per_pixel_alpha: false,
                constant_alpha: 255,
            },
        )
    }

    /// `BITBLT`, `STRETCHBLT`, `MASKBLT`, `ALPHABLEND`, `TRANSPARENTBLT`.
    fn blit_record(&mut self, kind: u32, record: &[u8]) -> Option<()> {
        let (x, y) = pair(record, 24)?;
        let (width, height) = pair(record, 32)?;
        let rop = read_u32(record, 40)?;
        if read_u32(record, 88).unwrap_or(0) == 0 {
            self.dc.pattern_blit([x, y, width, height], rop);
            return Some(());
        }
        if self.dc.muted {
            return Some(());
        }
        let source_at = (read_i32(record, 44)?, read_i32(record, 48)?);
        let source_size = if matches!(kind, 76 | 78) {
            (read_i32(record, 32)?, read_i32(record, 36)?)
        } else {
            (read_i32(record, 100)?, read_i32(record, 104)?)
        };
        let blend = rop.to_le_bytes();
        let mut image = self.dc.decode_dib(
            record,
            &DibSource {
                bmi_offset: read_u32(record, 84)? as usize,
                bmi_size: read_u32(record, 88)? as usize,
                bits_offset: read_u32(record, 92)? as usize,
                bits_size: read_u32(record, 96)? as usize,
                source: Some((source_at.0, source_at.1, source_size.0, source_size.1)),
                per_pixel_alpha: kind == 114 && blend[3] & AC_SRC_ALPHA != 0,
                constant_alpha: if kind == 114 { blend[2] } else { 255 },
            },
        )?;
        if kind == 116 {
            // TRANSPARENTBLT's fourth field is the see-through colour.
            let key = Rgb::from_colorref(rop);
            for pixel in image.pixels_mut() {
                if pixel.0[..3] == [key.0, key.1, key.2] {
                    pixel.0[3] = 0;
                }
            }
        }
        let rop = if matches!(kind, 114 | 116) {
            ROP_SRCCOPY
        } else {
            rop
        };
        self.dc.blit([x, y, width, height], image, rop);
        Some(())
    }

    /// `STRETCHDIBITS` and `SETDIBITSTODEVICE`, whose source rectangle
    /// counts up from the bottom row of a bottom-up bitmap.
    fn stretch_dibits_record(&mut self, kind: u32, record: &[u8]) -> Option<()> {
        let (x, y) = pair(record, 24)?;
        let source: Vec<i32> = (0..4)
            .map(|index| read_i32(record, 32 + index * 4))
            .collect::<Option<_>>()?;
        let (rop, (width, height)) = if kind == 81 {
            (read_u32(record, 68)?, pair(record, 72)?)
        } else {
            (ROP_SRCCOPY, pair(record, 40)?)
        };
        let rows = read_i32(record, (read_u32(record, 48)? as usize).checked_add(8)?)?;
        let top = if rows > 0 {
            rows.saturating_sub(source[1]).saturating_sub(source[3])
        } else {
            source[1]
        };
        if self.dc.muted {
            return Some(());
        }
        let image = self.dib(record, 48, Some((source[0], top, source[2], source[3])))?;
        self.dc.blit([x, y, width, height], image, rop);
        Some(())
    }

    fn text_record(&mut self, kind: u32, record: &[u8]) -> Option<()> {
        let wide = kind == 84;
        let count = read_u32(record, 44)? as usize;
        let start = read_u32(record, 48)? as usize;
        let options = read_u32(record, 52)?;
        let steps_at = read_u32(record, 72)? as usize;
        // ETO_PDY: two numbers a character, the second down the page.
        let stride = if options & 0x2000 != 0 { 8 } else { 4 };
        let steps = (steps_at != 0 && record.len() / stride >= count)
            .then(|| {
                (0..count)
                    .map(|index| {
                        read_u32(record, steps_at.checked_add(index * stride)?).map(f64::from)
                    })
                    .collect::<Option<Vec<f64>>>()
            })
            .flatten();
        self.paint_text(
            record,
            pair(record, 36)?,
            options,
            rect(record, 56)?,
            (start, count, wide),
            steps,
        )
    }

    /// `SMALLTEXTOUT`: no steps, and the rectangle only when flagged.
    fn small_text_record(&mut self, record: &[u8]) -> Option<()> {
        let count = read_u32(record, 16)? as usize;
        let options = read_u32(record, 20)?;
        let (rectangle, start) = if options & ETO_NO_RECT != 0 {
            ([0.0; 4], 36)
        } else {
            (rect(record, 36)?, 52)
        };
        let wide = options & ETO_SMALL_CHARS == 0;
        self.paint_text(
            record,
            pair(record, 8)?,
            options,
            rectangle,
            (start, count, wide),
            None,
        )
    }

    fn paint_text(
        &mut self,
        record: &[u8],
        reference: Point,
        options: u32,
        rectangle: [f64; 4],
        (start, count, wide): (usize, usize, bool),
        steps: Option<Vec<f64>>,
    ) -> Option<()> {
        let size = count.checked_mul(if wide { 2 } else { 1 })?;
        let bytes = record.get(start..start.checked_add(size)?)?;
        let (text, steps) = if wide {
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&unit| u16::from_le_bytes(unit))
                .collect();
            TextRecord::from_utf16(&units, steps)
        } else {
            self.dc.state.font.decode(bytes, steps)
        };
        text::paint(
            &mut self.dc,
            TextRecord {
                reference,
                options: options & (ETO_GLYPH_INDEX | 0x6),
                rectangle,
                text,
                steps,
            },
        );
        Some(())
    }

    /// `GRADIENTFILL`: rectangles as linear gradients, triangles in the
    /// average of their corners.
    fn gradient_record(&mut self, record: &[u8]) -> Option<()> {
        let vertices = read_u32(record, 24)? as usize;
        let count = read_u32(record, 28)? as usize;
        let mode = read_u32(record, 32)?;
        let indices_at = 36usize.checked_add(vertices.checked_mul(16)?)?;
        let corners = if mode == 2 { 3 } else { 2 };
        if record.len().saturating_sub(indices_at) / (4 * corners) < count {
            return None;
        }
        let matrix = self.dc.transform();
        let vertex = |index: usize| {
            let index = read_u32(record, index)? as usize;
            let at = 36 + index.checked_mul(16).filter(|_| index < vertices)?;
            let channel = |offset: usize| Some((read_u16(record, at + offset)? >> 8) as u8);
            Some((
                pair(record, at)?,
                Rgb(channel(8)?, channel(10)?, channel(12)?),
            ))
        };
        for index in 0..count {
            let at = indices_at + index * 4 * corners;
            let (first, first_color) = vertex(at)?;
            let (second, second_color) = vertex(at + 4)?;
            if mode == 2 {
                let (third, third_color) = vertex(at + 8)?;
                let mean =
                    |a: u8, b: u8, c: u8| ((u16::from(a) + u16::from(b) + u16::from(c)) / 3) as u8;
                let mut triangle = Path::default();
                triangle.polygon(&[first, second, third], &matrix);
                self.dc.fill_figure(
                    &triangle,
                    Rgb(
                        mean(first_color.0, second_color.0, third_color.0),
                        mean(first_color.1, second_color.1, third_color.1),
                        mean(first_color.2, second_color.2, third_color.2),
                    ),
                );
                continue;
            }
            let path = Path::rectangle(first, second, &matrix);
            let Some(bounds) = path.bounds() else {
                continue;
            };
            let from = super::dc::apply(&matrix, first);
            let to = super::dc::apply(
                &matrix,
                if mode == 0 {
                    (second.0, first.1)
                } else {
                    (first.0, second.1)
                },
            );
            self.dc.emit_with_id(bounds, |id| {
                format!(
                    "<linearGradient id=\"mg{id}\" gradientUnits=\"userSpaceOnUse\" \
                     x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"><stop offset=\"0\" \
                     stop-color=\"{}\"/><stop offset=\"1\" stop-color=\"{}\"/>\
                     </linearGradient><path d=\"{}\" fill=\"url(#mg{id})\"/>",
                    from.0,
                    from.1,
                    to.0,
                    to.1,
                    first_color.hex(),
                    second_color.hex(),
                    path.data()
                )
            });
        }
        Some(())
    }
}

/// GDI's `Rectangle` leaves out its right and bottom edges.
pub(super) fn box_figure([left, top, right, bottom]: [f64; 4], matrix: &Matrix) -> Path {
    let (left, right) = (left.min(right), left.max(right));
    let (top, bottom) = (top.min(bottom), top.max(bottom));
    Path::rectangle(
        (left, top),
        ((right - 1.0).max(left), (bottom - 1.0).max(top)),
        matrix,
    )
}

pub(super) fn average(image: &image::RgbaImage) -> Rgb {
    let mut sums = [0u64; 3];
    for pixel in image.pixels() {
        for (sum, value) in sums.iter_mut().zip(pixel.0) {
            *sum += u64::from(value);
        }
    }
    let count = (u64::from(image.width()) * u64::from(image.height())).max(1);
    let [red, green, blue] = sums.map(|sum| (sum / count) as u8);
    Rgb(red, green, blue)
}

fn read_font(record: &[u8]) -> Option<Font> {
    let face: Vec<u16> = record
        .get(40..104)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&unit| u16::from_le_bytes(unit))
        .take_while(|&unit| unit != 0)
        .collect();
    Some(Font {
        height: read_i32(record, 12)?,
        escapement: read_i32(record, 20)?,
        weight: read_i32(record, 28)?,
        italic: record[32] != 0,
        underline: record[33] != 0,
        strikeout: record[34] != 0,
        charset: record[35],
        pitch_and_family: record[39],
        face: String::from_utf16_lossy(&face),
    })
}

/// A `RGNDATA`'s rectangles, in device units.
fn region(record: &[u8], offset: usize) -> Option<Vec<[f64; 4]>> {
    let header = read_u32(record, offset)? as usize;
    let count = read_u32(record, offset + 8)? as usize;
    let start = offset.checked_add(header)?;
    if record.len().saturating_sub(start) / 16 < count {
        return None;
    }
    (0..count)
        .map(|index| rect(record, start + index * 16))
        .collect()
}

fn read_points(record: &[u8], offset: usize, count: usize, small: bool) -> Option<Vec<Point>> {
    let size = if small { 4 } else { 8 };
    if record.len().saturating_sub(offset) / size < count {
        return None;
    }
    (0..count)
        .map(|index| {
            let at = offset + index * size;
            if small {
                Some((
                    f64::from(read_i16(record, at)?),
                    f64::from(read_i16(record, at + 2)?),
                ))
            } else {
                pair(record, at)
            }
        })
        .collect()
}

fn pair(record: &[u8], offset: usize) -> Option<Point> {
    Some((
        f64::from(read_i32(record, offset)?),
        f64::from(read_i32(record, offset + 4)?),
    ))
}

fn rect(record: &[u8], offset: usize) -> Option<[f64; 4]> {
    let (left, top) = pair(record, offset)?;
    let (right, bottom) = pair(record, offset + 8)?;
    Some([left, top, right, bottom])
}

fn xform(record: &[u8], offset: usize) -> Option<Matrix> {
    let mut matrix = [0.0; 6];
    for (index, value) in matrix.iter_mut().enumerate() {
        *value = read_f32(record, offset + index * 4)?;
    }
    Some(matrix)
}
