use super::{Losses, convert_to_svg, is_metafile};

// ── Building blocks ─────────────────────────────────────────────────────

fn i32s(values: &[i32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn i16s(values: &[i16]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn emr(kind: u32, body: &[u8]) -> Vec<u8> {
    let mut record = i32s(&[kind as i32, body.len() as i32 + 8]);
    record.extend(body);
    record
}

/// An EMF on a 1000 by 1000 pixel, 100 by 100 mm device, so that a pixel is
/// 0.1 mm, whose frame is `width` by `height` pixels.
fn emf(width: i32, height: i32, records: &[Vec<u8>]) -> Vec<u8> {
    let mut body = i32s(&[0, 0, width, height, 0, 0, width * 10, height * 10]);
    body.extend(b" EMF");
    body.extend(i32s(&[0x10000, 0, 0, 0, 0, 0, 0, 1000, 1000, 100, 100]));
    let mut data = emr(1, &body);
    for record in records {
        data.extend(record);
    }
    data.extend(emr(14, &i32s(&[0, 0, 20])));
    data
}

fn wmr(kind: u16, body: &[u8]) -> Vec<u8> {
    let mut record = i32s(&[(body.len() as i32 + 6) / 2]);
    record.extend(kind.to_le_bytes());
    record.extend(body);
    record
}

/// A WMF without the placeable header, on a window of `width` by `height`.
fn wmf(width: i16, height: i16, records: &[Vec<u8>]) -> Vec<u8> {
    let mut data = i16s(&[1, 9, 0x300, 0, 0, 0, 0, 0, 0]);
    data.extend(wmr(0x0103, &i16s(&[8])));
    data.extend(wmr(0x020B, &i16s(&[0, 0])));
    data.extend(wmr(0x020C, &i16s(&[height, width])));
    for record in records {
        data.extend(record);
    }
    data.extend(wmr(0, &[]));
    data
}

fn svg(data: &[u8]) -> String {
    String::from_utf8(convert_to_svg(data).expect("the metafile paints").svg).unwrap()
}

fn wmf_brush(colorref: u32) -> Vec<u8> {
    let mut body = i16s(&[0]);
    body.extend(colorref.to_le_bytes());
    body.extend(i16s(&[0]));
    wmr(0x02FC, &body)
}

fn wmf_select(index: i16) -> Vec<u8> {
    wmr(0x012D, &i16s(&[index]))
}

fn wmf_patblt(x: i16, y: i16, width: i16, height: i16) -> Vec<u8> {
    let mut body = 0x00F0_0021u32.to_le_bytes().to_vec();
    body.extend(i16s(&[height, width, y, x]));
    wmr(0x061D, &body)
}

fn wmf_font(height: i16, charset: u8, face: &str) -> Vec<u8> {
    let mut body = i16s(&[height, 0, 0, 0, 400]);
    body.extend([0, 0, 0, charset, 0, 0, 0, 0]);
    body.extend(face.as_bytes());
    body.push(0);
    if body.len() % 2 == 1 {
        body.push(0);
    }
    wmr(0x02FB, &body)
}

/// `EXTTEXTOUT` of `text` at `(x, y)` with every step `step`.
fn wmf_text(x: i16, y: i16, text: &[u8], step: i16) -> Vec<u8> {
    let mut body = i16s(&[y, x, text.len() as i16, 0]);
    body.extend(text);
    if text.len() % 2 == 1 {
        body.push(0);
    }
    body.extend(i16s(&vec![step; text.len()]));
    wmr(0x0A32, &body)
}

/// A `width` by one pixel DIB of `depth` bits with its colour table.
fn dib(width: i32, depth: i16, colors: &[[u8; 4]], bits: &[u8]) -> Vec<u8> {
    let mut data = i32s(&[40, width, 1]);
    data.extend(i16s(&[1, depth]));
    data.extend(i32s(&[0, bits.len() as i32, 0, 0, colors.len() as i32, 0]));
    data.extend(colors.iter().flatten());
    data.extend(bits);
    data
}

fn wmf_stretch_blt(rop: u32, dib: &[u8]) -> Vec<u8> {
    let mut body = rop.to_le_bytes().to_vec();
    body.extend(i16s(&[1, 2, 0, 0, 10, 20, 5, 6]));
    body.extend(dib);
    wmr(0x0B41, &body)
}

/// The single `<image>`'s pixels.
fn image_pixels(svg: &str) -> image::RgbaImage {
    let (_, rest) = svg.split_once("base64,").expect("an image");
    let (encoded, _) = rest.split_once('"').unwrap();
    let value = |byte: u8| match byte {
        b'A'..=b'Z' => byte - b'A',
        b'a'..=b'z' => byte - b'a' + 26,
        b'0'..=b'9' => byte - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let mut png = Vec::new();
    for chunk in encoded.trim_end_matches('=').as_bytes().chunks(4) {
        let bits = chunk
            .iter()
            .fold(0u32, |bits, &byte| bits << 6 | u32::from(value(byte)))
            << (6 * (4 - chunk.len()));
        png.extend(&bits.to_be_bytes()[1..chunk.len()]);
    }
    image::load_from_memory(&png).unwrap().into_rgba8()
}

fn attribute(svg: &str, element: &str, name: &str) -> Vec<f64> {
    let (_, rest) = svg.split_once(&format!("<{element} ")).expect(element);
    let (_, rest) = rest.split_once(&format!("{name}=\"")).expect(name);
    let (value, _) = rest.split_once('"').unwrap();
    value
        .split_whitespace()
        .map(|number| number.parse().unwrap())
        .collect()
}

// ── WMF ─────────────────────────────────────────────────────────────────

#[test]
fn a_control_previews_fills_cover_its_window() {
    let svg = svg(&wmf(
        200,
        120,
        &[
            wmf_brush(0x0000_FF00),
            wmf_select(0),
            wmf_patblt(0, 119, 200, 1),
        ],
    ));
    assert!(svg.contains("viewBox=\"0 0 200 120\""), "{svg}");
    assert!(svg.contains("M0 119 L200 119 L200 120 L0 120 Z"), "{svg}");
    assert!(svg.contains("fill=\"#00ff00\""), "{svg}");
}

#[test]
fn a_window_pointing_up_is_turned_over() {
    let polygon = wmr(0x0324, &i16s(&[3, 0, 0, 100, 0, 0, 50]));
    let mut data = i16s(&[1, 9, 0x300, 0, 0, 0, 0, 0, 0]);
    data.extend(wmr(0x020B, &i16s(&[100, 0])));
    data.extend(wmr(0x020C, &i16s(&[-100, 200])));
    data.extend(polygon);
    data.extend(wmr(0, &[]));
    let svg = svg(&data);
    assert!(svg.contains("M0 100 L100 100 L0 50 Z"), "{svg}");
}

#[test]
fn objects_take_the_first_free_slot_whatever_their_kind() {
    // The palette holds slot 0, so the brush is 1; a pen then takes the
    // palette's slot over.
    let records = [
        wmr(0x00F7, &i16s(&[0x300, 0])),
        wmf_brush(0x0000_00FF),
        wmr(0x01F0, &i16s(&[0])),
        wmr(0x02FA, &{
            let mut pen = i16s(&[0, 3, 0]);
            pen.extend(0x00FF_0000u32.to_le_bytes());
            pen
        }),
        wmf_select(0),
        wmf_select(1),
        wmr(0x041B, &i16s(&[50, 60, 10, 20])),
    ];
    let svg = svg(&wmf(100, 100, &records));
    assert!(svg.contains("fill=\"#ff0000\""), "{svg}");
    assert!(
        svg.contains("stroke=\"#0000ff\" stroke-width=\"3\""),
        "{svg}"
    );
    // GDI's rectangle stops short of its right and bottom edges.
    assert!(svg.contains("M20 10 L59 10 L59 49 L20 49 Z"), "{svg}");
}

#[test]
fn text_hangs_from_its_reference_and_keeps_the_records_steps() {
    let records = [
        wmf_font(-20, 0, "Arial"),
        wmf_select(0),
        wmr(0x0102, &i16s(&[1])),
        wmf_text(10, 30, b"AB", 40),
    ];
    let svg = svg(&wmf(200, 100, &records));
    assert_eq!(attribute(&svg, "text", "x"), [10.0, 50.0]);
    let baseline = attribute(&svg, "text", "y")[0];
    assert!((47.0..=50.0).contains(&baseline), "baseline {baseline}");
    assert_eq!(attribute(&svg, "text", "font-size"), [20.0]);
    assert!(svg.contains(">AB</text>"), "{svg}");
}

#[test]
fn centred_and_right_aligned_text_steps_back_by_its_width() {
    for (align, x) in [(0, 100.0), (2, 20.0), (6, 60.0)] {
        let records = [
            wmf_font(-20, 0, "Arial"),
            wmf_select(0),
            wmr(0x012E, &i16s(&[align])),
            wmf_text(100, 30, b"AB", 40),
        ];
        let svg = svg(&wmf(200, 100, &records));
        assert_eq!(attribute(&svg, "text", "x")[0], x, "alignment {align}");
    }
}

#[test]
fn text_that_updates_the_position_goes_on_from_there() {
    let records = [
        wmf_font(-20, 0, "Arial"),
        wmf_select(0),
        // TA_UPDATECP and TA_BASELINE.
        wmr(0x012E, &i16s(&[25])),
        wmr(0x0214, &i16s(&[50, 10])),
        wmf_text(0, 0, b"A", 40),
        wmf_text(0, 0, b"B", 40),
    ];
    let svg = svg(&wmf(200, 100, &records));
    assert!(svg.contains("<text x=\"10\" y=\"50\""), "{svg}");
    assert!(svg.contains("<text x=\"50\" y=\"50\""), "{svg}");
}

#[test]
fn symbol_and_central_european_bytes_become_their_characters() {
    let records = [
        wmf_font(-20, 2, "Symbol"),
        wmf_font(-20, 238, "Arial"),
        wmf_select(0),
        wmf_text(10, 10, b"a\xA5", 20),
        wmf_select(1),
        wmf_text(10, 50, b"\xE8\x9A", 20),
    ];
    let svg = svg(&wmf(200, 100, &records));
    assert!(svg.contains(">α∞</text>"), "{svg}");
    assert!(svg.contains(">čš</text>"), "{svg}");
}

#[test]
fn a_mask_and_its_picture_become_one_transparent_image() {
    const BLACK_AND_WHITE: [[u8; 4]; 2] = [[0, 0, 0, 0], [255, 255, 255, 0]];
    const SRCAND: u32 = 0x0088_00C6;
    // Left pixel black (drawn), right pixel white (see-through).
    let mask = dib(2, 1, &BLACK_AND_WHITE, &[0b0100_0000, 0, 0, 0]);
    let picture = dib(2, 24, &[], &[0, 0, 255, 0, 0, 0, 0, 0]);
    for rop in [0x00EE_0086, 0x0066_0046] {
        let records = [
            wmf_stretch_blt(SRCAND, &mask),
            wmf_stretch_blt(rop, &picture),
        ];
        let svg = svg(&wmf(100, 100, &records));
        assert_eq!(svg.matches("<image ").count(), 1, "{rop:x}");
        assert!(
            svg.contains("x=\"6\" y=\"5\" width=\"20\" height=\"10\""),
            "{svg}"
        );
        let pixels = image_pixels(&svg);
        assert_eq!(pixels.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(pixels.get_pixel(1, 0).0[3], 0);
    }
}

#[test]
fn a_mask_without_a_picture_paints_its_dark_part() {
    let mask = dib(
        2,
        1,
        &[[0, 0, 0, 0], [255, 255, 255, 0]],
        &[0b0100_0000, 0, 0, 0],
    );
    let svg = svg(&wmf(100, 100, &[wmf_stretch_blt(0x0088_00C6, &mask)]));
    let pixels = image_pixels(&svg);
    assert_eq!(pixels.get_pixel(0, 0).0, [0, 0, 0, 255]);
    assert_eq!(pixels.get_pixel(1, 0).0[3], 0);
}

#[test]
fn a_restored_state_brings_back_its_brush() {
    let records = [
        wmf_brush(0x0000_00FF),
        wmf_brush(0x0000_FF00),
        wmf_select(0),
        wmr(0x001E, &[]),
        wmf_select(1),
        wmr(0x0127, &i16s(&[-1])),
        wmf_patblt(0, 0, 10, 10),
    ];
    let svg = svg(&wmf(100, 100, &records));
    assert!(svg.contains("fill=\"#ff0000\""), "{svg}");
}

#[test]
fn a_restored_state_drops_the_pattern_selected_since() {
    // `DIBCREATEPATTERNBRUSH` of an 8 x 8 checkerboard.
    let mut pattern = i16s(&[3, 0]);
    pattern.extend(i32s(&[40, 8, 8]));
    pattern.extend(i16s(&[1, 1]));
    pattern.extend(i32s(&[0, 32, 0, 0, 2, 0]));
    pattern.extend([0, 0, 0, 0, 255, 255, 255, 0]);
    for row in 0..8 {
        pattern.extend([if row % 2 == 0 { 0xAA } else { 0x55 }, 0, 0, 0]);
    }
    let records = [
        wmf_brush(0x0000_00FF),
        wmr(0x0142, &pattern),
        wmf_select(0),
        wmr(0x001E, &[]),
        wmf_select(1),
        wmf_patblt(0, 0, 10, 10),
        wmr(0x0127, &i16s(&[-1])),
        wmf_patblt(20, 0, 10, 10),
    ];
    let svg = svg(&wmf(100, 100, &records));
    // Its black squares take the text colour, its white ones the background's.
    assert_eq!(svg.matches("fill=\"url(#mt").count(), 1, "{svg}");
    let pixels = image_pixels(&svg);
    assert_eq!(pixels.get_pixel(0, 0).0[..3], [0; 3]);
    assert_eq!(pixels.get_pixel(1, 0).0[..3], [255; 3]);
    assert_eq!(svg.matches("fill=\"#ff0000\"").count(), 1, "{svg}");
}

/// The device's size in micrometres, which a longer header adds, does not
/// count: PowerPoint sizes the frame by the whole millimetres.
#[test]
fn a_frame_is_sized_by_whole_millimetres() {
    let records = [
        emf_select(NULL_PEN),
        emf_select(BLACK_BRUSH),
        emf_polygon(&[0, 0, 100, 0, 100, 100, 0, 100]),
    ];
    let short: Vec<u8> = emf(300, 200, &records);
    let header: usize = u32::from_le_bytes(short[4..8].try_into().unwrap()) as usize;
    let mut long: Vec<u8> = short[..header].to_vec();
    long.resize(100, 0);
    long.extend(i32s(&[104_000, 104_000]));
    long[4..8].copy_from_slice(&108u32.to_le_bytes());
    long.extend(&short[header..]);
    assert_eq!(svg(&long), svg(&short));
}

#[test]
fn a_waiting_bitmap_keeps_the_clip_it_was_drawn_under() {
    let mask = dib(
        2,
        1,
        &[[0, 0, 0, 0], [255, 255, 255, 0]],
        &[0b0100_0000, 0, 0, 0],
    );
    // `STRETCHBLT`, its bitmap after the record's own 108 bytes.
    let mut stretch = i32s(&[0, 0, 0, 0, 5, 6, 20, 10, 0x0088_00C6, 0, 0]);
    stretch.extend(f32s(&[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
    let head = mask.len() as i32 - 4;
    stretch.extend(i32s(&[0, 0, 108, head, 108 + head, 4, 2, 1]));
    stretch.extend(&mask);
    let records = [
        emr(77, &stretch),
        emr(30, &i32s(&[0, 0, 8, 7])),
        emf_select(BLACK_BRUSH),
        emf_polygon(&[0, 0, 100, 0, 100, 100]),
    ];
    let svg = svg(&emf(100, 100, &records));
    let image = svg.find("<image ").expect("an image");
    let clip = svg.find("<g clip-path").expect("a clipped fill");
    assert!(image < clip, "{svg}");
}

#[test]
fn text_is_read_in_the_code_page_of_its_font() {
    let cases: [(u8, &[u8], &str); 5] = [
        (204, b"\xCF\xF0", "Пр"),
        (161, b"\xE1\xE2", "αβ"),
        (162, b"\xFE\xDD", "şİ"),
        // Two bytes a character, among single ones.
        (128, b"a\x93\xFA\x96\x7B", "a日本"),
        (134, b"\xD6\xD0b", "中b"),
    ];
    for (charset, bytes, expected) in cases {
        let font = super::text::Font {
            charset,
            ..Default::default()
        };
        let steps: Vec<f64> = vec![3.0; bytes.len()];
        let (text, steps) = font.decode(bytes, Some(steps));
        assert_eq!(text.iter().collect::<String>(), expected);
        let steps = steps.expect("a step for each character");
        assert_eq!(steps.len(), text.len());
        assert_eq!(steps.iter().sum::<f64>(), 3.0 * bytes.len() as f64);
    }
}

// ── EMF ─────────────────────────────────────────────────────────────────

fn emf_select(handle: u32) -> Vec<u8> {
    emr(37, &handle.to_le_bytes())
}

fn emf_polygon(points: &[i16]) -> Vec<u8> {
    let mut body = i32s(&[0, 0, 0, 0, points.len() as i32 / 2]);
    body.extend(i16s(points));
    emr(86, &body)
}

const BLACK_BRUSH: u32 = 0x8000_0004;
const NULL_PEN: u32 = 0x8000_0008;

#[test]
fn the_frame_fills_the_picture_and_each_figure_keeps_its_transform() {
    let world = |scale: f32| {
        let mut body: Vec<u8> = [scale, 0.0, 0.0, scale, 0.0, 0.0]
            .iter()
            .flat_map(|value: &f32| value.to_le_bytes())
            .collect();
        body.extend(4u32.to_le_bytes());
        emr(36, &body)
    };
    let square = [0, 0, 100, 0, 100, 100, 0, 100];
    let svg = svg(&emf(
        300,
        200,
        &[
            emf_select(BLACK_BRUSH),
            emf_select(NULL_PEN),
            world(0.5),
            emf_polygon(&square),
            world(2.0),
            emf_polygon(&square),
        ],
    ));
    assert!(svg.contains("viewBox=\"0 0 300 200\""), "{svg}");
    assert!(svg.contains("M0 0 L50 0 L50 50 L0 50 Z"), "{svg}");
    assert!(svg.contains("M0 0 L200 0 L200 200 L0 200 Z"), "{svg}");
}

#[test]
fn a_thin_pen_draws_one_screen_pixel_through_the_pixels_centres() {
    let pen = |width: i32| emr(38, &i32s(&[1, 0, width, 0, 0]));
    let line = [
        emf_select(1),
        emr(27, &i32s(&[0, 10])),
        emr(54, &i32s(&[90, 10])),
    ]
    .concat();
    // The device has ten pixels to the millimetre, 2.6458 to a 96th inch.
    for width in [0, 1, 2] {
        let svg = svg(&emf(100, 100, &[pen(width), line.clone()]));
        assert!(
            svg.contains("stroke-width=\"2.646\" transform=\"translate(1.323 1.323)\""),
            "width {width}: {svg}"
        );
    }
    let wide = svg(&emf(100, 100, &[pen(3), line.clone()]));
    assert!(wide.contains("stroke-width=\"3\" stroke-linecap"), "{wide}");

    // An EMF+ header's own resolution counts instead.
    let mut header = i32s(&[32]);
    header.extend(b"EMF+");
    header.extend(i16s(&[0x4001, 1]));
    header.extend(i32s(&[28, 16, 0, 1, 96, 96]));
    let screen = svg(&emf(100, 100, &[emr(70, &header), pen(0), line]));
    assert!(screen.contains("stroke-width=\"1\" transform"), "{screen}");
}

#[test]
fn a_clip_rectangle_cuts_only_what_crosses_it() {
    let svg = svg(&emf(
        300,
        300,
        &[
            emf_select(BLACK_BRUSH),
            emf_select(NULL_PEN),
            emr(30, &i32s(&[50, 50, 200, 200])),
            emf_polygon(&[60, 60, 70, 60, 70, 70]),
            emf_polygon(&[100, 100, 250, 100, 250, 250]),
            emf_polygon(&[210, 210, 250, 210, 250, 250]),
        ],
    ));
    assert_eq!(svg.matches("<g clip-path").count(), 1, "{svg}");
    assert_eq!(svg.matches("fill=").count(), 2, "{svg}");
}

#[test]
fn damaged_counts_neither_panic_nor_reserve_memory() {
    let huge = i32::MAX;
    let records: Vec<Vec<u8>> = (2..=118)
        .filter(|&kind| kind != 14)
        .flat_map(|kind| {
            [
                emr(kind, &[]),
                emr(kind, &i32s(&[huge; 30])),
                emr(kind, &i32s(&[-1; 30])),
                emr(kind, &i32s(&[0; 30])),
            ]
        })
        .collect();
    let _ = convert_to_svg(&emf(100, 100, &records));

    let kinds = [
        0x1E, 0x127, 0x104, 0x20B, 0x20C, 0x20F, 0x410, 0x214, 0x213, 0x324, 0x325, 0x538, 0x41B,
        0x418, 0x61C, 0x817, 0x81A, 0x830, 0x415, 0x416, 0x12C, 0x220, 0x41F, 0x2FA, 0x2FB, 0x2FC,
        0x142, 0xF7, 0x12D, 0x1F0, 0x61D, 0x521, 0xA32, 0x922, 0x940, 0xB23, 0xB41, 0xF43, 0xD33,
    ];
    let records: Vec<Vec<u8>> = kinds
        .into_iter()
        .flat_map(|kind| {
            [
                wmr(kind, &[]),
                wmr(kind, &i16s(&[i16::MAX; 40])),
                wmr(kind, &i16s(&[-1; 40])),
                wmr(kind, &i16s(&[0; 40])),
            ]
        })
        .collect();
    let _ = convert_to_svg(&wmf(100, 100, &records));
}

#[test]
fn other_data_is_no_metafile() {
    assert!(!is_metafile(b"\x89PNG\r\n\x1a\n"));
    assert!(!is_metafile(b""));
    assert!(convert_to_svg(b"not a metafile").is_none());
}

/// A pattern brush repeats its picture from the frame's corner, a screen
/// pixel to a pixel, and is written once however often it paints.
#[test]
fn a_pattern_brush_repeats_its_picture() {
    // `CREATEDIBPATTERNBRUSHPT`: a 2 x 1 bitmap, red and blue.
    let bitmap: Vec<u8> = dib(2, 24, &[], &[0, 0, 255, 255, 0, 0, 0, 0]);
    let mut brush: Vec<u8> = i32s(&[1, 0, 32, 40, 72, 8]);
    brush.extend(&bitmap);
    let square = [10, 10, 90, 10, 90, 90, 10, 90];
    let svg = svg(&emf(
        300,
        200,
        &[
            emr(94, &brush),
            emf_select(NULL_PEN),
            emf_select(1),
            emf_polygon(&square),
            emf_polygon(&square),
            emf_select(BLACK_BRUSH),
            emf_polygon(&square),
        ],
    ));
    assert_eq!(svg.matches("<pattern").count(), 1, "{svg}");
    assert_eq!(attribute(&svg, "pattern", "x"), [0.0]);
    let size = |name: &str| attribute(&svg, "pattern", name)[0];
    assert!((size("width") - 2.0 * size("height")).abs() < 0.01, "{svg}");
    let pixels = image_pixels(&svg);
    assert_eq!(pixels.get_pixel(0, 0).0, [255, 0, 0, 255]);
    assert_eq!(pixels.get_pixel(1, 0).0, [0, 0, 255, 255]);
    assert_eq!(svg.matches("fill=\"url(#mt").count(), 2, "{svg}");
    assert_eq!(svg.matches("fill=\"#000000\"").count(), 1, "{svg}");
}

/// A hatch brush draws its lines, over the background only where that is
/// opaque.
#[test]
fn a_hatch_brush_draws_its_lines() {
    let hatched = |mode: i32| {
        // `SETBKMODE`, then `CREATEBRUSHINDIRECT` with vertical red lines.
        image_pixels(&svg(&emf(
            300,
            200,
            &[
                emr(18, &i32s(&[mode])),
                emr(39, &i32s(&[1, 2, 0xFF, 1])),
                emf_select(NULL_PEN),
                emf_select(1),
                emf_polygon(&[10, 10, 90, 10, 90, 90, 10, 90]),
            ],
        )))
    };
    let (transparent, opaque) = (hatched(1), hatched(2));
    for row in 0..8 {
        assert_eq!(transparent.get_pixel(0, row).0, [255, 0, 0, 255]);
        assert_eq!(transparent.get_pixel(4, row).0[3], 0);
        assert_eq!(opaque.get_pixel(4, row).0, [255, 255, 255, 255]);
    }
}

/// In a picture that also holds EMF+ records, a line is an outline already as
/// wide as the line, with a hair round it that PowerPoint does not show.
#[test]
fn the_hair_round_a_widened_line_is_left_out() {
    let mut header = i32s(&[32]);
    header.extend(b"EMF+");
    header.extend(i16s(&[0x4001, 1]));
    header.extend(i32s(&[28, 16, 0, 1, 96, 96]));
    let header = emr(70, &header);
    let figure = |pen: i32| {
        [
            emr(38, &i32s(&[1, 0, 1, 0, pen])),
            emf_select(1),
            emr(39, &i32s(&[2, 0, 0xFF, 0])),
            emf_select(2),
            emr(59, &[]),
            emf_polygon(&[10, 10, 50, 10, 50, 50]),
            emr(60, &[]),
            emr(63, &i32s(&[0, 0, 100, 100])),
        ]
        .concat()
    };
    let strokes = |records: &[Vec<u8>]| svg(&emf(100, 100, records)).matches("stroke=").count();
    assert_eq!(strokes(&[header.clone(), figure(0xFF)]), 0);
    assert_eq!(strokes(&[header, figure(0xFF00)]), 1);
    assert_eq!(strokes(&[figure(0xFF)]), 1);
}

#[test]
fn every_paint_of_a_metafile_takes_its_new_colour() {
    let svg = r##"<svg fill="none"><path fill="#ff0000" stroke="#0000ff"/><stop stop-color="#ff0000"/><a fill="#abc" b="#010203"/></svg>"##;
    let swapped = super::map_colors(svg.as_bytes(), |color| {
        crate::ir::Color::new(color.b, color.g, color.r)
    });
    assert_eq!(
        String::from_utf8(swapped.unwrap()).unwrap(),
        r##"<svg fill="none"><path fill="#0000ff" stroke="#ff0000"/><stop stop-color="#0000ff"/><a fill="#abc" b="#010203"/></svg>"##
    );
    assert!(super::map_colors("fill=\"#é".as_bytes(), |color| color).is_some());
}

/// The search for one kind of paint must not run through the whole drawing
/// again at each of the others.
#[test]
fn a_metafile_of_many_paths_is_recoloured_in_one_pass() {
    let path = r##"<path d="M0 0L1 1" fill="#ff0000" stroke="#0000ff"/>"##;
    let svg = path.repeat(200_000);
    let started = std::time::Instant::now();
    let swapped = super::map_colors(svg.as_bytes(), |color| {
        crate::ir::Color::new(color.b, color.g, color.r)
    });
    // Some milliseconds; minutes when it starts over at each colour.
    assert!(started.elapsed().as_secs() < 10);
    let expected = r##"<path d="M0 0L1 1" fill="#0000ff" stroke="#ff0000"/>"##.repeat(200_000);
    assert!(swapped.unwrap() == expected.as_bytes());
}

// ── What PowerPoint makes of WMF ────────────────────────────────────────

#[test]
fn a_wmfs_clip_records_cut_nothing() {
    let clip = |kind: u16| wmr(kind, &i16s(&[20, 20, 10, 10]));
    let polygon = wmr(0x0324, &i16s(&[3, 0, 0, 90, 0, 90, 90]));
    let svg = svg(&wmf(100, 100, &[clip(0x0416), clip(0x0415), polygon]));
    assert!(!svg.contains("clip-path"), "{svg}");
}

/// GDI+ writes a see-through fill for GDI as an inversion, a mask of some of
/// the pixels, and an inversion back.
#[test]
fn an_inversion_masked_and_inverted_back_is_one_see_through_fill() {
    let invert = || {
        let mut body = 0x005A_0049u32.to_le_bytes().to_vec();
        body.extend(i16s(&[90, 90, 0, 0]));
        wmr(0x061D, &body)
    };
    // Every other pixel of the mask is black.
    let mut mask = i16s(&[5, 0]);
    let mut bitmap = i32s(&[40, 8, 8]);
    bitmap.extend(i16s(&[1, 1]));
    bitmap.extend(i32s(&[0, 32, 0, 0, 0, 0]));
    bitmap.extend([0, 0, 0, 0, 255, 255, 255, 0]);
    for row in 0..8 {
        bitmap.extend([if row % 2 == 0 { 0xAA } else { 0x55 }, 0, 0, 0]);
    }
    mask.extend(bitmap);
    let polygon = wmr(0x0324, &i16s(&[3, 0, 0, 90, 0, 90, 90]));
    let draw = |last: Vec<u8>| {
        svg(&wmf(
            100,
            100,
            &[
                wmf_brush(0x0000FF),
                wmf_select(0),
                invert(),
                wmr(0x0142, &mask),
                wmf_select(1),
                wmr(0x0104, &i16s(&[9])),
                polygon.clone(),
                wmf_select(0),
                wmr(0x0104, &i16s(&[13])),
                last,
                polygon.clone(),
            ],
        ))
    };
    let whole = draw(invert());
    assert_eq!(
        whole.matches("fill-opacity=\"0.502\"").count(),
        1,
        "{whole}"
    );
    assert!(whole.contains("fill=\"#ff0000\" fill-opacity"), "{whole}");
    // Without the step back the figure is still there, once.
    let stray = draw(Vec::new());
    assert_eq!(stray.matches("fill-opacity").count(), 1, "{stray}");
}

#[test]
fn opaque_text_stands_on_its_background() {
    // `TEXTOUT` records no steps.
    let mut text = i16s(&[2]);
    text.extend(b"AB");
    text.extend(i16s(&[30, 10]));
    let records = |mode: i16| {
        svg(&wmf(
            200,
            100,
            &[
                wmf_font(-20, 0, "Arial"),
                wmf_select(0),
                wmr(0x0102, &i16s(&[mode])),
                wmr(0x0201, &i32s(&[0x00FFFF])),
                wmr(0x0521, &text),
            ],
        ))
    };
    assert!(records(2).contains("fill=\"#ffff00\""));
    assert!(!records(1).contains("fill=\"#ffff00\""));
}

#[test]
fn a_quarter_turn_is_exact() {
    let mut font = i16s(&[-20, 0, 900, 900, 400]);
    font.extend([0; 8]);
    font.extend(b"Arial\0");
    let svg = svg(&wmf(
        200,
        100,
        &[
            wmr(0x02FB, &font),
            wmf_select(0),
            wmf_text(50, 80, b"AB", 14),
        ],
    ));
    assert!(svg.contains("transform=\"matrix(0 -1 1 0 "), "{svg}");
}

// ── EMF+ ────────────────────────────────────────────────────────────────

fn f32s(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn plus(kind: u16, flags: u16, body: &[u8]) -> Vec<u8> {
    let mut record = kind.to_le_bytes().to_vec();
    record.extend(flags.to_le_bytes());
    record.extend(i32s(&[body.len() as i32 + 12, body.len() as i32]));
    record.extend(body);
    record
}

/// An EMF comment of EMF+ records.
fn comment(records: &[Vec<u8>]) -> Vec<u8> {
    let data = records.concat();
    let mut body = i32s(&[data.len() as i32 + 4]);
    body.extend(b"EMF+");
    body.extend(data);
    emr(70, &body)
}

fn plus_header(is_dual: bool) -> Vec<u8> {
    plus(0x4001, u16::from(is_dual), &i32s(&[0, 1, 96, 96]))
}

/// `FillRects` of one rectangle in the colour `argb`.
fn plus_fill(argb: u32) -> Vec<u8> {
    let mut body = i32s(&[argb as i32, 1]);
    body.extend(f32s(&[10.0, 10.0, 50.0, 20.0]));
    plus(0x400A, 0x8000, &body)
}

const GET_DC: u16 = 0x4004;

#[test]
fn emf_plus_fills_and_leaves_its_stand_ins_out() {
    let gdi = emf_polygon(&[0, 0, 90, 0, 90, 90]);
    let svg = svg(&emf(
        100,
        100,
        &[
            comment(&[plus_header(true), plus_fill(0x80FF_0000)]),
            gdi.clone(),
            comment(&[plus(GET_DC, 0, &[])]),
            emf_select(BLACK_BRUSH),
            gdi.clone(),
            comment(&[plus_fill(0xFF00_00FF)]),
            gdi,
        ],
    ));
    assert_eq!(svg.matches("fill=\"#ff0000\"").count(), 1, "{svg}");
    assert!(svg.contains("fill-opacity=\"0.502\""), "{svg}");
    assert_eq!(svg.matches("fill=\"#000000\"").count(), 1, "{svg}");
    let order = ["#ff0000", "#000000", "#0000ff"].map(|color| svg.find(color).unwrap());
    assert!(order.is_sorted(), "{svg}");
}

#[test]
fn a_record_emf_plus_does_not_play_leaves_its_stand_ins() {
    let svg = svg(&emf(
        100,
        100,
        &[
            // `DrawString` in a file that has GDI records too.
            comment(&[plus_header(true), plus(0x401C, 0, &[0; 40])]),
            emf_select(BLACK_BRUSH),
            emf_polygon(&[0, 0, 90, 0, 90, 90]),
        ],
    ));
    assert!(svg.contains("fill=\"#000000\""), "{svg}");
}

#[test]
fn an_object_in_pieces_is_put_together() {
    // A solid brush: version, kind, colour.
    let brush = i32s(&[0xDBC0_1002u32 as i32, 0, 0xFF12_3456u32 as i32]);
    let piece = |data: &[u8]| {
        let mut body = i32s(&[12]);
        body.extend(data);
        plus(0x4008, 0x8100, &body)
    };
    let mut fill = i32s(&[0, 1]);
    fill.extend(f32s(&[0.0, 0.0, 50.0, 50.0]));
    let svg = svg(&emf(
        100,
        100,
        &[
            comment(&[plus_header(true), piece(&brush[..6])]),
            comment(&[piece(&brush[6..]), plus(0x400A, 0, &fill)]),
        ],
    ));
    assert!(svg.contains("fill=\"#123456\""), "{svg}");
}

#[test]
fn a_gamma_corrected_gradient_mixes_light() {
    let gradient = |flags: i32| {
        let mut brush = i32s(&[0xDBC0_1002u32 as i32, 4, flags, 0]);
        brush.extend(f32s(&[0.0, 0.0, 50.0, 50.0]));
        brush.extend(i32s(&[0xFF00_0000u32 as i32, -1, 0, 0]));
        let mut fill = i32s(&[0, 1]);
        fill.extend(f32s(&[0.0, 0.0, 50.0, 50.0]));
        svg(&emf(
            100,
            100,
            &[comment(&[
                plus_header(true),
                plus(0x4008, 0x100, &brush),
                plus(0x400A, 0, &fill),
            ])],
        ))
    };
    // Half the light of white is lighter than the middle grey.
    let (plain, corrected) = (gradient(0), gradient(0x80));
    assert!(plain.contains("Gradient"), "{plain}");
    assert!(!plain.contains("#bababa"), "{plain}");
    assert!(corrected.contains("#bababa"), "{corrected}");
}

/// A file of EMF+ records alone has nobody else to write its text.
#[test]
fn text_of_an_emf_plus_only_file_stays_text() {
    let utf16 =
        |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let mut font = i32s(&[0]);
    font.extend(f32s(&[20.0]));
    font.extend(i32s(&[2, 1, 0, 5]));
    font.extend(utf16("Arial"));
    font.extend([0; 2]);
    let draw = |width: f32| {
        let words = "Some words";
        let mut string = i32s(&[0xFF00_80FFu32 as i32, 9, words.len() as i32]);
        string.extend(f32s(&[10.0, 10.0, width, 0.0]));
        string.extend(utf16(words));
        svg(&emf(
            300,
            100,
            &[comment(&[
                plus_header(false),
                plus(0x4008, 0x601, &font),
                plus(0x401C, 0x8001, &string),
            ])],
        ))
    };
    let line = draw(0.0);
    assert!(line.contains(">Some words</text>"), "{line}");
    assert!(line.contains("fill=\"#0080ff\""), "{line}");
    assert!(line.contains("font-weight=\"700\""), "{line}");
    assert_eq!(attribute(&line, "text", "font-size"), [20.0]);
    let wrapped = draw(70.0);
    assert!(wrapped.contains(">Some</text>"), "{wrapped}");
    assert!(wrapped.contains(">words</text>"), "{wrapped}");
}

#[test]
fn damaged_emf_plus_records_end() {
    let bodies = [
        Vec::new(),
        vec![0; 200],
        vec![0xFF; 200],
        i32s(&[i32::MAX; 50]),
        i32s(&[1; 50]),
        f32s(&[f32::NAN; 50]),
        f32s(&[1e30; 50]),
        i32s(&[20_000; 50]),
    ];
    for is_dual in [false, true] {
        let mut records = vec![plus_header(is_dual)];
        // Objects of every kind in the places that the records ask for.
        for body in &bodies {
            for kind in 0..=9u16 {
                for place in [0, 1, 0xFF] {
                    let flags = kind << 8 | place;
                    records.push(plus(0x4008, flags | 0x8000, body));
                    records.push(plus(0x4008, flags, body));
                }
                for kind in 0x4001..=0x403A {
                    for flags in [0, 0x4000, 0x8000, 0xFFFF] {
                        records.push(plus(kind, flags, body));
                    }
                }
            }
        }
        let svg = convert_to_svg(&emf(100, 100, &[comment(&records)]));
        if let Some(picture) = svg {
            let svg = String::from_utf8(picture.svg).unwrap();
            for odd in ["NaN", "inf"] {
                let at = svg.find(odd).unwrap_or(0);
                assert_eq!(
                    at,
                    0,
                    "{}",
                    &svg[at.saturating_sub(300)..(at + 100).min(svg.len())]
                );
            }
        }
    }
    // A record that says it is longer than its comment.
    let mut long = plus_fill(0xFFFF_0000);
    long[4..12].fill(0xFF);
    let _ = convert_to_svg(&emf(100, 100, &[comment(&[plus_header(true), long])]));
}

// ── Files made to do harm, and what the review of EMF+ found ────────────

/// An EMF+ object record of `kind` for the place `place`.
fn plus_object(kind: u16, place: u16, body: &[u8]) -> Vec<u8> {
    let version = i32s(&[0xDBC0_1002u32 as i32]);
    plus(0x4008, kind << 8 | place, &[&version, body].concat())
}

fn plus_font(place: u16, face: &str) -> Vec<u8> {
    let mut font = f32s(&[20.0]);
    font.extend(i32s(&[2, 0, 0, face.encode_utf16().count() as i32]));
    font.extend(face.encode_utf16().flat_map(u16::to_le_bytes));
    font.resize(font.len().next_multiple_of(4), 0);
    plus_object(6, place, &font)
}

/// `DrawString` in the font at 1 and the layout at 2.
fn plus_string(text: &str, width: f32) -> Vec<u8> {
    let mut string = i32s(&[0xFF00_0000u32 as i32, 2, text.encode_utf16().count() as i32]);
    string.extend(f32s(&[10.0, 10.0, width, 50.0]));
    string.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    string.resize(string.len().next_multiple_of(4), 0);
    plus(0x401C, 0x8001, &string)
}

/// A linear brush at 1 across `rect`, under `matrix`.
fn plus_linear(rect: [f32; 4], matrix: [f32; 6]) -> Vec<u8> {
    let mut brush = i32s(&[4, 2, 0]);
    brush.extend(f32s(&rect));
    brush.extend(i32s(&[0xFFFF_0000u32 as i32, 0xFF00_00FFu32 as i32, 0, 0]));
    brush.extend(f32s(&matrix));
    plus_object(1, 1, &brush)
}

/// `FillRects` with the brush at 1.
fn plus_brush_fill(rect: [f32; 4]) -> Vec<u8> {
    let mut fill = i32s(&[1, 1]);
    fill.extend(f32s(&rect));
    plus(0x400A, 0, &fill)
}

fn plus_only(records: &[Vec<u8>]) -> String {
    let records = [&[plus_header(false)], records].concat();
    svg(&emf(300, 200, &[comment(&records)]))
}

/// What Typst reads an SVG with; an error there loses the whole deck.
fn assert_reads(svg: &str) {
    let options = resvg::usvg::Options::default();
    if let Err(error) = resvg::usvg::Tree::from_str(svg, &options) {
        panic!("{error}: {}", &svg[..svg.len().min(500)]);
    }
}

fn png_of(side: u32) -> Vec<u8> {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(side, side, image::Rgba([1, 2, 3, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let mut png = png.into_inner();
    png.resize(png.len().next_multiple_of(4), 0);
    png
}

fn plus_picture(place: u16, png: &[u8]) -> Vec<u8> {
    let body = [&i32s(&[1, 0, 0, 0, 0, 1]), png].concat();
    plus_object(5, place, &body)
}

fn plus_draw_picture(place: u16, source: [f32; 4], to: [f32; 4]) -> Vec<u8> {
    let mut draw = i32s(&[0, 2]);
    draw.extend(f32s(&source));
    draw.extend(f32s(&to));
    plus(0x401A, place, &draw)
}

#[test]
fn a_picture_drawn_from_nowhere_is_left_out() {
    let picture = plus_picture(3, &png_of(8));
    let nowhere = plus_draw_picture(3, [f32::NAN, 0.0, 8.0, 8.0], [0.0, 0.0, 90.0, 90.0]);
    let svg = plus_only(&[picture, nowhere, plus_fill(0xFFFF_0000)]);
    assert!(!svg.contains("<use"), "{svg}");
    assert!(svg.contains("#ff0000"), "{svg}");
}

#[test]
fn a_font_name_of_control_characters_is_still_xml() {
    for face in ["Arial\0", "Arial\0\u{1}", "Ar\u{1}ial"] {
        let svg = plus_only(&[plus_font(1, face), plus_string("Words", 0.0)]);
        assert_reads(&svg);
        assert!(svg.contains(">Words</text>"), "{svg}");
        assert!(svg.contains("font-family=\"'Arial'"), "{svg}");
    }
    let text = [wmf_font(-20, 0, "Ar\u{1}ial"), wmf_select(0)];
    let svg = svg(&wmf(
        200,
        100,
        &[&text[..], &[wmf_text(10, 10, b"AB", 12)]].concat(),
    ));
    assert_reads(&svg);
}

/// A path gradient of 64 sides and 256 colours at 1.
fn plus_round_brush() -> Vec<u8> {
    let mut brush = i32s(&[3, 4, 0, 0xFF11_2233u32 as i32]);
    brush.extend(f32s(&[150.0, 100.0]));
    brush.extend(i32s(&[1, 0xFF44_5566u32 as i32, 64]));
    for side in 0..64 {
        let (sin, cos) = (side as f32 / 64.0 * std::f32::consts::TAU).sin_cos();
        brush.extend(f32s(&[150.0 + 90.0 * cos, 100.0 + 90.0 * sin]));
    }
    brush.extend(i32s(&[256]));
    brush.extend((0..256).flat_map(|stop| f32s(&[stop as f32 / 255.0])));
    brush.extend((0..256).flat_map(|stop| i32s(&[0xFF00_0000u32 as i32 + stop * 999])));
    plus_object(1, 1, &brush)
}

#[test]
fn gradients_stay_below_what_the_svg_reader_takes() {
    let fill = plus_brush_fill([0.0, 0.0, 300.0, 200.0]);
    let few = plus_only(&[plus_round_brush(), fill.clone(), fill.clone()]);
    assert_eq!(few.matches("<stop ").count(), 256);
    assert_reads(&few);
    let many = plus_only(&[&[plus_round_brush()][..], &vec![fill; 2000]].concat());
    assert!(many.matches('<').count() < 1_000_000);
    assert_reads(&many);
}

/// The PDF writer ends the program over a transform it cannot turn back.
#[test]
fn a_gradient_past_telling_is_one_colour() {
    let turn = plus(0x402A, 0, &f32s(&[1.0, 0.1, -0.1, 1.0, 10.0, 10.0]));
    let fill = plus_brush_fill([0.0, 0.0, 200.0, 100.0]);
    let draw = |rect: [f32; 4], matrix: [f32; 6]| {
        let svg = plus_only(&[turn.clone(), plus_linear(rect, matrix), fill.clone()]);
        assert_reads(&svg);
        assert!(!svg.contains("gradientTransform"), "{svg}");
        assert!(svg.contains("<path"), "{svg}");
        svg
    };
    let square = [0.0, 0.0, 100.0, 100.0];
    let plain = draw(square, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    assert!(plain.contains("url(#mp"), "{plain}");
    for scale in [0.0, 1e-20, 1e-38] {
        let svg = draw(square, [scale, 0.0, 0.0, 1.0, 5.0, 5.0]);
        assert!(svg.contains("fill=\"#0000ff\""), "{svg}");
    }
    let wide = draw([0.0, 0.0, 1e38, 100.0], [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    assert!(wide.contains("fill=\"#0000ff\""), "{wide}");
}

/// The ends of a gradient that is turned and slanted, in device units.
#[test]
fn a_slanted_gradient_keeps_its_lines_of_one_colour() {
    let matrix = [2.0, 0.5, -1.0, 3.0, 7.0, 9.0];
    let [from, to] = super::dc::device_gradient((10.0, 20.0), (60.0, 20.0), &matrix).unwrap();
    let along = (to.0 - from.0, to.1 - from.1);
    let length = along.0 * along.0 + along.1 * along.1;
    for (x, y) in [(10.0, 20.0), (35.0, -4.0), (60.0, 80.0)] {
        let at = super::dc::apply(&matrix, (x, y));
        let share = ((at.0 - from.0) * along.0 + (at.1 - from.1) * along.1) / length;
        assert!((share - (x - 10.0) / 50.0).abs() < 1e-9, "{share}");
    }
}

#[test]
fn a_picture_is_written_once_and_decoded_when_drawn() {
    let whole = [0.0, 0.0, 64.0, 64.0];
    let mut records = vec![plus_picture(3, &png_of(64))];
    records.extend((0..200).map(|at| plus_draw_picture(3, whole, [at as f32, 0.0, 50.0, 50.0])));
    let svg = plus_only(&records);
    assert_eq!(svg.matches("base64").count(), 1);
    assert_eq!(svg.matches("<use ").count(), 200);
    assert_reads(&svg);
    // A large one is decoded for each use, so it is not drawn as often.
    records[0] = plus_picture(3, &png_of(4000));
    records[1..].fill(plus_draw_picture(
        3,
        [0.0, 0.0, 4e3, 4e3],
        [0.0, 0.0, 9.0, 9.0],
    ));
    assert!((1..10).contains(&plus_only(&records).matches("<use ").count()));
}

/// 200 pictures of 16 million pixels each, all in one small file.
#[test]
fn pictures_too_many_to_decode_are_left_out() {
    let png = png_of(4000);
    let whole = [0.0, 0.0, 4000.0, 4000.0];
    let started = std::time::Instant::now();
    let mut records = Vec::new();
    for _ in 0..200 {
        records.push(plus_picture(3, &png));
        records.push(plus_draw_picture(3, whole, [0.0, 0.0, 50.0, 50.0]));
    }
    records.push(plus_fill(0xFFFF_0000));
    let svg = plus_only(&records);
    assert!((1..10).contains(&svg.matches("<use ").count()));
    assert!(svg.contains("#ff0000"));
    assert!(started.elapsed().as_secs() < 100);
}

#[test]
fn a_path_filled_over_and_over_ends() {
    const POINTS: i32 = 50_000;
    let mut path = i32s(&[POINTS, 0x4000]);
    path.extend((0..POINTS).flat_map(|at| i16s(&[(at * 37 % 300) as i16, (at % 200) as i16])));
    path.push(0);
    path.extend(vec![1; POINTS as usize - 1]);
    let fill = plus(0x4014, 0x8001, &i32s(&[0xFFFF_0000u32 as i32]));
    // Hidden by the clip, so that nothing it draws fills the output.
    let clip = plus(0x4032, 0, &f32s(&[900.0, 900.0, 1.0, 1.0]));
    let started = std::time::Instant::now();
    let first = [plus_fill(0xFF00_FF00), plus_object(3, 1, &path)];
    let shown = plus_only(&[&first[..], std::slice::from_ref(&fill)].concat());
    assert!(shown.contains("#ff0000"));
    let hidden = plus_only(&[&first[..], &[clip], &vec![fill; 12_000]].concat());
    assert!(!hidden.contains("#ff0000"));
    assert!(started.elapsed().as_secs() < 60);
}

#[test]
fn a_comment_left_to_gdi_in_part_is_left_to_it() {
    let short = plus(0x400A, 0x8000, &i32s(&[0xFFFF_0000u32 as i32, 5, 0, 0]));
    let string = plus(0x401C, 0, &[0; 40]);
    for left in [string, short] {
        let svg = svg(&emf(
            100,
            100,
            &[
                comment(&[plus_header(true), left, plus_fill(0xFF00_FF00)]),
                emf_select(BLACK_BRUSH),
                emf_polygon(&[0, 0, 90, 0, 90, 90]),
                comment(&[plus_fill(0xFF00_00FF)]),
                emf_polygon(&[0, 0, 50, 0, 50, 90]),
            ],
        ));
        assert_eq!(svg.matches("fill=\"#000000\"").count(), 1, "{svg}");
        assert!(svg.contains("#00ff00"), "{svg}");
    }
}

/// An inversion that nothing undoes must not take the fills that follow.
#[test]
fn a_stray_inversion_swallows_no_fill() {
    let invert = |right: i16| {
        let mut body = 0x005A_0049u32.to_le_bytes().to_vec();
        body.extend(i16s(&[90, right, 0, 0]));
        wmr(0x061D, &body)
    };
    let hatch = {
        let mut brush = i16s(&[2]);
        brush.extend(i32s(&[0x00FF_0000]));
        brush.extend(i16s(&[5]));
        wmr(0x02FC, &brush)
    };
    let triangle = |to: i16| wmr(0x0324, &i16s(&[3, 0, 0, to, 0, to, to]));
    let draw = |first: Vec<Vec<u8>>| {
        let rest = [hatch.clone(), wmf_select(1), wmr(0x0104, &i16s(&[9]))];
        let records = [
            &[wmf_brush(0x0000FF), wmf_select(0)][..],
            &first,
            &rest,
            &[triangle(80)],
        ];
        svg(&wmf(100, 100, &records.concat()))
    };
    // Beyond the corners the fill is none of its business.
    let outside = draw(vec![invert(10)]);
    assert!(outside.contains("url(#mt"), "{outside}");
    // Nor is it once something else was drawn.
    let after = draw(vec![invert(90), triangle(20)]);
    assert!(after.contains("url(#mt"), "{after}");
}

#[test]
fn a_glyph_run_of_characters_stays_text() {
    let run = |options: i32, across: f32| {
        let text = "DRIVEN";
        let mut body = i32s(&[0xFF00_0000u32 as i32, options, 0, 6]);
        body.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        body.extend((0..6).flat_map(|at| f32s(&[50.0 + across * at as f32, 100.0])));
        let fill = plus_fill(0xFFFF_0000);
        plus_only(&[plus_font(1, "Arial"), plus(0x4036, 0x8001, &body), fill])
    };
    let svg = run(1, 30.0);
    assert!(svg.contains(">DRIVEN</text>"), "{svg}");
    let at = attribute(&svg, "text", "x");
    assert_eq!(at, [50.0, 80.0, 110.0, 140.0, 170.0, 200.0]);
    assert_eq!(attribute(&svg, "text", "y"), [100.0]);
    // Only the first point counts where the font's own steps are asked for.
    let own = run(5, 0.0);
    assert_eq!(attribute(&own, "text", "x"), [50.0]);
    // Numbers of glyphs are not characters.
    assert!(!run(0, 30.0).contains("<text"));
}

#[test]
fn a_pie_of_no_sweep_is_nothing() {
    let pie = |sweep: f32| {
        let mut body = i32s(&[0xFF00_00FFu32 as i32]);
        body.extend(f32s(&[0.0, sweep, 100.0, 100.0, 50.0, 50.0]));
        plus_only(&[plus(0x4010, 0x8000, &body), plus_fill(0xFFFF_0000)])
    };
    assert!(pie(90.0).contains("#0000ff"));
    assert!(!pie(0.0).contains("#0000ff"));
}

#[test]
fn a_transform_set_in_a_container_is_told_from_it() {
    let moved = plus(0x402A, 0, &f32s(&[1.0, 0.0, 0.0, 1.0, 100.0, 50.0]));
    let begin = plus(0x4028, 0, &i32s(&[1]));
    let end = plus(0x4029, 0, &i32s(&[1]));
    let more = plus(0x402D, 0x2000, &f32s(&[1.0, 2.0]));
    let fill = plus_fill(0xFFFF_0000);
    let svg = plus_only(&[
        moved,
        begin,
        plus(0x402B, 0, &[]),
        fill.clone(),
        plus(0x402A, 0, &f32s(&[2.0, 0.0, 0.0, 2.0, 0.0, 0.0])),
        more,
        fill.clone(),
        end,
        plus(0x402B, 0, &[]),
        fill,
    ]);
    let starts: Vec<&str> = (svg.split("<path d=\"").skip(1))
        .map(|path| path.split('L').next().unwrap().trim())
        .collect();
    assert_eq!(starts, ["M110 60", "M121 72", "M10 10"], "{svg}");
}

#[test]
fn a_string_told_not_to_wrap_stays_on_its_line() {
    let draw = |flags: i32| {
        let layout = plus_object(7, 2, &i32s(&[flags, 0, 0, 0, 0, 0, 0, 0, 0]));
        plus_only(&[
            plus_font(1, "Arial"),
            layout,
            plus_string("One two three", 60.0),
        ])
    };
    assert!(draw(0).matches("<text").count() > 1);
    let line = draw(0x1000);
    assert!(line.contains(">One two three</text>"), "{line}");
}

/// GDI looks a font's ascent up by its size, and rounds nothing.
#[test]
fn text_hangs_by_the_fonts_table_of_heights() {
    let baseline = |height: i16, charset: u8| {
        let svg = svg(&wmf(
            300,
            200,
            &[
                wmf_font(height, charset, "Arial"),
                wmf_select(0),
                wmf_text(10, 0, b"AB", 12),
            ],
        ));
        (
            attribute(&svg, "text", "y")[0],
            attribute(&svg, "text", "font-size")[0],
        )
    };
    // The share of 0.905 gives 18.1, 21.7 and 90.5.
    assert_eq!(baseline(-20, 0), (19.0, 20.0));
    assert_eq!(baseline(-24, 0), (21.0, 24.0));
    assert_eq!(baseline(-100, 0), (90.0, 100.0));
    // A cell of 23 holds 19 and 4, the size 20.
    assert_eq!(baseline(23, 0), (19.0, 20.0));
}

#[test]
fn what_a_picture_leaves_out_is_known() {
    let losses = |data: &[u8]| convert_to_svg(data).expect("it paints").losses;
    let paint = wmf_patblt(0, 0, 50, 50);
    let brush = [wmf_brush(0x0000FF), wmf_select(0), paint.clone()].concat();
    let small = dib(1, 24, &[], &[0, 0, 0, 0]);
    let mut huge = small.clone();
    huge[4..8].copy_from_slice(&20_000i32.to_le_bytes());
    huge[8..12].copy_from_slice(&20_000i32.to_le_bytes());
    let blit = |dib: &[u8]| {
        losses(&wmf(
            100,
            100,
            &[brush.clone(), wmf_stretch_blt(0x00CC_0020, dib)],
        ))
    };
    assert_eq!(blit(&small), Losses::default());
    assert!(blit(&huge).is_cut_short);
    // More than may be drawn, in few bytes each.
    let many = vec![paint; 400_001];
    assert!(losses(&wmf(100, 100, &[brush.clone(), many.concat()])).is_cut_short);
    // What is left is still little enough to be drawn.
    let words = vec![wmf_text(9, 50, &[b'a'; 30_000], 1); 30];
    let picture = convert_to_svg(&wmf(100, 100, &words)).expect("it paints");
    assert!(picture.losses.is_cut_short);
    let checked = crate::render::svg_guard::check(
        &picture.svg,
        Default::default(),
        &mut Default::default(),
        || None,
    );
    assert_eq!(checked, crate::render::svg_guard::Checked::Safe);

    let run = |options: i32| {
        let mut body = i32s(&[0xFF00_0000u32 as i32, options, 0, 1, 65]);
        body.truncate(18);
        body.extend(f32s(&[50.0, 100.0]));
        let records = [
            plus_header(false),
            plus_font(1, "Arial"),
            plus(0x4036, 0x8001, &body),
            plus_fill(0xFFFF_0000),
        ];
        losses(&emf(100, 100, &[comment(&records)]))
    };
    assert_eq!(run(1), Losses::default());
    assert!(run(0).has_glyph_numbers && !run(0).is_cut_short);
    assert!(run(3).has_glyph_numbers);
}
