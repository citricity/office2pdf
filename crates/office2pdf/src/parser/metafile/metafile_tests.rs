use super::{convert_to_svg, is_metafile};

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
    String::from_utf8(convert_to_svg(data).expect("the metafile paints")).unwrap()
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
    let records = [
        wmf_stretch_blt(0x0088_00C6, &mask),
        // `INTERSECTCLIPRECT`, bottom first.
        wmr(0x0416, &i16s(&[7, 8, 0, 0])),
        wmf_patblt(0, 0, 100, 100),
    ];
    let svg = svg(&wmf(100, 100, &records));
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
        assert_eq!(transparent.get_pixel(4, row).0, [255, 0, 0, 255]);
        assert_eq!(transparent.get_pixel(0, row).0[3], 0);
        assert_eq!(opaque.get_pixel(0, row).0, [255, 255, 255, 255]);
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
