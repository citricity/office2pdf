//! Behaviour of the EMF-to-SVG converter on the records a spreadsheet range
//! pasted as a picture is made of: text, pattern blits and painted lines
//! (issue #2497). Expected seats come from native PowerPoint for Mac 16.115
//! exports of one-factor EMF probes; see the module docs of `pptx_emf_text.rs`.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::Event;

use super::{FaceMetrics, convert_emf_to_svg_with_metrics};
use crate::parser::xml_util::{OOXML_XML_VERSION, decode_general_ref};

const TA_RIGHT: u32 = 2;
const TA_CENTER: u32 = 6;
const TA_BOTTOM: u32 = 8;
const TA_BASELINE: u32 = 24;
const ETO_OPAQUE: u32 = 0x2;
const ETO_CLIPPED: u32 = 0x4;
const ETO_GLYPH_INDEX: u32 = 0x10;
const PATCOPY: u32 = 0x00F0_0021;
const BLACKNESS: u32 = 0x0000_0042;
const WHITENESS: u32 = 0x00FF_0062;
const SRCCOPY: u32 = 0x00CC_0020;

/// hhea ascender + line gap and line gap of the faces the probes measured,
/// in em (font units / unitsPerEm), so expectations do not depend on which
/// fonts the test host has installed.
fn probe_metrics(family: &str) -> Option<FaceMetrics> {
    let (ascender, line_gap) = match family {
        "Arial" => (1854.0, 67.0),
        "Calibri" => (1950.0, 0.0),
        "Malgun Gothic" => (2229.0, 0.0),
        _ => return None,
    };
    Some(FaceMetrics {
        ascent_with_gap_em: (ascender + line_gap) / 2048.0,
        line_gap_em: line_gap / 2048.0,
    })
}

struct EmfBuilder {
    records: Vec<u8>,
    count: u32,
    /// Header `rclFrame` (0.01 mm), `szlDevice` and `szlMillimeters`: the
    /// reporter's 600 x 160 px table at 1024 x 768 px per 271 x 203 mm.
    frame: [i32; 4],
    device: [i32; 2],
    millimeters: [i32; 2],
    micrometers: [i32; 2],
}

impl Default for EmfBuilder {
    fn default() -> Self {
        Self {
            records: Vec::new(),
            count: 0,
            frame: [0, 0, 15876, 4233],
            device: [1024, 768],
            millimeters: [271, 203],
            micrometers: [271_000, 203_000],
        }
    }
}

impl EmfBuilder {
    fn new() -> Self {
        let mut builder = Self::default();
        builder.record(17, &1u32.to_le_bytes()); // EMR_SETMAPMODE MM_TEXT
        builder.record(18, &1u32.to_le_bytes()); // EMR_SETBKMODE TRANSPARENT
        builder
    }

    fn record(&mut self, kind: u32, body: &[u8]) -> &mut Self {
        self.records.extend_from_slice(&kind.to_le_bytes());
        self.records
            .extend_from_slice(&(body.len() as u32 + 8).to_le_bytes());
        self.records.extend_from_slice(body);
        self.count += 1;
        self
    }

    fn u32s(values: &[u32]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    }

    fn i32s(values: &[i32]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    }

    /// The table frame the repro draws: four columns by four rows of painted
    /// gridlines, which give the picture its bounds.
    fn grid(&mut self) -> &mut Self {
        self.pen(90, 0, 1, 0x0080_8080).select(90);
        for x in [0, 150, 300, 450, 600] {
            self.move_to(x, 0).line_to(x, 160);
        }
        for y in [0, 40, 80, 120, 160] {
            self.move_to(0, y).line_to(600, y);
        }
        self
    }

    fn select(&mut self, handle: u32) -> &mut Self {
        self.record(37, &Self::u32s(&[handle]))
    }

    fn pen(&mut self, handle: u32, style: u32, width: i32, colorref: u32) -> &mut Self {
        let mut body = Self::u32s(&[handle, style]);
        body.extend(Self::i32s(&[width, 0]));
        body.extend(Self::u32s(&[colorref]));
        self.record(38, &body)
    }

    fn brush(&mut self, handle: u32, colorref: u32) -> &mut Self {
        self.record(39, &Self::u32s(&[handle, 0, colorref, 0]))
    }

    fn move_to(&mut self, x: i32, y: i32) -> &mut Self {
        self.record(27, &Self::i32s(&[x, y]))
    }

    fn line_to(&mut self, x: i32, y: i32) -> &mut Self {
        self.record(54, &Self::i32s(&[x, y]))
    }

    fn text_align(&mut self, align: u32) -> &mut Self {
        self.record(22, &Self::u32s(&[align]))
    }

    fn text_color(&mut self, colorref: u32) -> &mut Self {
        self.record(24, &Self::u32s(&[colorref]))
    }

    fn background_color(&mut self, colorref: u32) -> &mut Self {
        self.record(25, &Self::u32s(&[colorref]))
    }

    #[allow(clippy::too_many_arguments)]
    fn styled_font(
        &mut self,
        handle: u32,
        height: i32,
        face: &str,
        weight: i32,
        italic: bool,
        underline: bool,
        strikeout: bool,
        escapement: i32,
    ) -> &mut Self {
        let mut body = Self::u32s(&[handle]);
        body.extend(Self::i32s(&[height, 0, escapement, escapement, weight]));
        body.extend([
            italic as u8,
            underline as u8,
            strikeout as u8,
            0,
            0,
            0,
            0,
            0,
        ]);
        let mut name: Vec<u8> = face.encode_utf16().flat_map(u16::to_le_bytes).collect();
        name.resize(64, 0);
        body.extend(name);
        self.record(82, &body)
    }

    fn font(&mut self, handle: u32, height: i32, face: &str) -> &mut Self {
        self.styled_font(handle, height, face, 400, false, false, false, 0)
            .select(handle)
    }

    fn text_with(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        options: u32,
        rectangle: [i32; 4],
        advances: Option<&[i32]>,
    ) -> &mut Self {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut string: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        string.resize(string.len().div_ceil(4) * 4, 0);
        // offString and offDx count from the start of the record, header included.
        let string_offset: u32 = 76;
        let dx_offset: u32 = advances.map_or(0, |_| string_offset + string.len() as u32);
        let mut body = Self::i32s(&[0, 0, -1, -1]);
        body.extend(Self::u32s(&[1, 0, 0]));
        body.extend(Self::i32s(&[x, y]));
        body.extend(Self::u32s(&[units.len() as u32, string_offset, options]));
        body.extend(Self::i32s(&rectangle));
        body.extend(Self::u32s(&[dx_offset]));
        body.extend(string);
        if let Some(advances) = advances {
            body.extend(Self::i32s(advances));
        }
        self.record(84, &body)
    }

    fn text(&mut self, x: i32, y: i32, text: &str) -> &mut Self {
        let advances: Vec<i32> = vec![9; text.encode_utf16().count()];
        self.text_with(x, y, text, 0, [0, 0, -1, -1], Some(&advances))
    }

    fn blit(&mut self, rect: [i32; 4], rop: u32, bitmap: bool) -> &mut Self {
        let [left, top, right, bottom] = rect;
        let mut body = Self::i32s(&[
            left,
            top,
            right,
            bottom,
            left,
            top,
            right - left,
            bottom - top,
        ]);
        body.extend(Self::u32s(&[rop]));
        body.extend(Self::i32s(&[0, 0]));
        for value in [1.0f32, 0.0, 0.0, 1.0, 0.0, 0.0] {
            body.extend(value.to_le_bytes());
        }
        body.extend(Self::u32s(&[0, 0]));
        if bitmap {
            // A 1x1 24-bit DIB right after the fixed part of the record.
            let header_offset: u32 = 8 + body.len() as u32 + 16;
            body.extend(Self::u32s(&[header_offset, 40, header_offset + 40, 4]));
            body.extend(Self::u32s(&[40, 1, 1]));
            body.extend([1, 0, 24, 0]);
            body.extend(Self::u32s(&[0, 4, 0, 0, 0, 0]));
            body.extend([0, 0, 0xFF, 0]);
        } else {
            body.extend(Self::u32s(&[0, 0, 0, 0]));
        }
        self.record(76, &body)
    }

    /// A 2x1 24-bit bottom-up DIB, red then blue, as `BITMAPINFOHEADER`
    /// and bits.
    fn two_pixel_dib() -> (Vec<u8>, Vec<u8>) {
        let mut header = Self::u32s(&[40, 2, 1]);
        header.extend([1, 0, 24, 0]);
        header.extend(Self::u32s(&[0, 8, 0, 0, 0, 0]));
        (header, vec![0, 0, 0xFF, 0xFF, 0, 0, 0, 0])
    }

    /// `EMR_STRETCHDIBITS` of [`Self::two_pixel_dib`] onto `rect`.
    fn stretch_dibits(&mut self, rect: [i32; 4], rop: u32) -> &mut Self {
        let [left, top, right, bottom] = rect;
        self.stretch_dibits_from([left, top, right - left, bottom - top], [0, 0, 2, 1], rop)
    }

    /// `EMR_STRETCHDIBITS` of [`Self::two_pixel_dib`]'s `source`
    /// rectangle (`[x, y, width, height]`) onto `destination`, given as
    /// the record's own fields, unchecked.
    fn stretch_dibits_from(
        &mut self,
        destination: [i32; 4],
        source: [i32; 4],
        rop: u32,
    ) -> &mut Self {
        let [left, top, width, height] = destination;
        let [source_x, source_y, source_width, source_height] = source;
        let (header, bits) = Self::two_pixel_dib();
        let mut body = Self::i32s(&[
            0,
            0,
            0,
            0,
            left,
            top,
            source_x,
            source_y,
            source_width,
            source_height,
        ]);
        let header_offset: u32 = 8 + body.len() as u32 + 32;
        body.extend(Self::u32s(&[
            header_offset,
            header.len() as u32,
            header_offset + header.len() as u32,
            bits.len() as u32,
            0,
            rop,
        ]));
        body.extend(Self::i32s(&[width, height]));
        body.extend(header);
        body.extend(bits);
        self.record(81, &body)
    }

    /// `EMR_ALPHABLEND` of a 1x1 32-bit DIB with premultiplied alpha 0x80
    /// (white at half strength) onto `rect`.
    fn alpha_blend(&mut self, rect: [i32; 4]) -> &mut Self {
        let [left, top, right, bottom] = rect;
        let mut body = Self::i32s(&[
            left,
            top,
            right,
            bottom,
            left,
            top,
            right - left,
            bottom - top,
        ]);
        // AC_SRC_OVER, no flags, constant alpha 255, AC_SRC_ALPHA.
        body.extend([0, 0, 0xFF, 0x01]);
        body.extend(Self::i32s(&[0, 0]));
        for value in [1.0f32, 0.0, 0.0, 1.0, 0.0, 0.0] {
            body.extend(value.to_le_bytes());
        }
        body.extend(Self::u32s(&[0, 0]));
        let header_offset: u32 = 8 + body.len() as u32 + 24;
        body.extend(Self::u32s(&[header_offset, 40, header_offset + 40, 4]));
        body.extend(Self::i32s(&[1, 1]));
        body.extend(Self::u32s(&[40, 1, 1]));
        body.extend([1, 0, 32, 0]);
        body.extend(Self::u32s(&[0, 4, 0, 0, 0, 0]));
        body.extend([0x80, 0x80, 0x80, 0x80]);
        self.record(114, &body)
    }

    fn rectangle(&mut self, rect: [i32; 4]) -> &mut Self {
        self.record(43, &Self::i32s(&rect))
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut eof = self.records.clone();
        eof.extend_from_slice(&14u32.to_le_bytes());
        eof.extend_from_slice(&20u32.to_le_bytes());
        eof.extend(Self::u32s(&[0, 16, 20]));
        let header_size: u32 = 108;
        out.extend(Self::u32s(&[1, header_size]));
        out.extend(Self::i32s(&[0, 0, 599, 159]));
        out.extend(Self::i32s(&self.frame));
        out.extend(Self::u32s(&[
            0x464D_4520,
            0x10000,
            header_size + eof.len() as u32,
            self.count + 2,
        ]));
        out.extend([64, 0, 0, 0]);
        out.extend(Self::u32s(&[0, 0, 0]));
        out.extend(Self::i32s(&self.device));
        out.extend(Self::i32s(&self.millimeters));
        out.extend(Self::u32s(&[0, 0, 0]));
        out.extend(Self::i32s(&self.micrometers));
        assert_eq!(out.len(), header_size as usize);
        out.extend(eof);
        out
    }

    fn svg(&self) -> String {
        let svg = convert_emf_to_svg_with_metrics(&self.bytes(), probe_metrics)
            .expect("EMF should convert");
        String::from_utf8(svg).expect("SVG is UTF-8")
    }
}

#[derive(Debug)]
struct Node {
    name: String,
    attributes: HashMap<String, String>,
    text: String,
}

impl Node {
    fn attr(&self, name: &str) -> &str {
        self.attributes
            .get(name)
            .map(String::as_str)
            .unwrap_or_else(|| panic!("{} has no {name}: {self:?}", self.name))
    }

    fn number(&self, name: &str) -> f64 {
        self.attr(name).parse().expect("numeric attribute")
    }
}

fn nodes(svg: &str) -> Vec<Node> {
    let mut reader = Reader::from_str(svg);
    let mut out: Vec<Node> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    loop {
        match reader.read_event().expect("well-formed SVG") {
            Event::Start(element) => {
                out.push(node(&element));
                open.push(out.len() - 1);
            }
            Event::Empty(element) => out.push(node(&element)),
            Event::End(_) => {
                open.pop();
            }
            Event::Text(text) => {
                if let Some(&index) = open.last() {
                    let content = text.xml_content(OOXML_XML_VERSION).expect("text");
                    out[index].text.push_str(&content);
                }
            }
            Event::GeneralRef(reference) => {
                if let Some(&index) = open.last() {
                    let resolved = decode_general_ref(&reference).expect("entity");
                    out[index].text.push_str(&resolved);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    out
}

fn node(element: &quick_xml::events::BytesStart<'_>) -> Node {
    let attributes = element
        .attributes()
        .map(|attribute| {
            let attribute = attribute.expect("attribute");
            (
                String::from_utf8_lossy(attribute.key.as_ref()).to_string(),
                attribute
                    .normalized_value(OOXML_XML_VERSION)
                    .expect("attribute value")
                    .to_string(),
            )
        })
        .collect();
    Node {
        name: String::from_utf8_lossy(element.name().as_ref()).to_string(),
        attributes,
        text: String::new(),
    }
}

fn texts(svg: &str) -> Vec<Node> {
    nodes(svg)
        .into_iter()
        .filter(|node| node.name == "text")
        .collect()
}

fn text_named<'a>(texts: &'a [Node], content: &str) -> &'a Node {
    texts
        .iter()
        .find(|node| node.text == content)
        .unwrap_or_else(|| panic!("no text {content:?} in {texts:?}"))
}

fn paths(svg: &str) -> Vec<Node> {
    nodes(svg)
        .into_iter()
        .filter(|node| node.name == "path")
        .collect()
}

#[test]
fn text_records_paint_their_strings_at_the_top_aligned_seat() {
    let mut emf = EmfBuilder::new();
    emf.grid().text_color(0).font(3, -16, "Arial");
    emf.text(8, 12, "Supplier");
    emf.font(4, -37, "Arial").text(158, 52, "Spend");
    emf.font(5, -29, "Calibri").text(308, 92, "Rebate");
    let svg = emf.svg();
    let texts = texts(&svg);

    assert_eq!(texts.len(), 3, "{svg}");
    let supplier = text_named(&texts, "Supplier");
    assert_eq!(supplier.number("x"), 8.0);
    // round(16 * (1854 + 67) / 2048) = 15: the hhea ascender plus line gap.
    assert_eq!(supplier.number("y"), 27.0);
    assert_eq!(supplier.number("font-size"), 16.0);
    assert_eq!(supplier.attr("fill"), "#000000");
    assert!(supplier.attr("font-family").starts_with("'Arial'"), "{svg}");
    // round(37 * 0.938) = 35 and round(29 * 0.952) = 28, as native measured.
    assert_eq!(text_named(&texts, "Spend").number("y"), 52.0 + 35.0);
    assert_eq!(text_named(&texts, "Rebate").number("y"), 92.0 + 28.0);
}

#[test]
fn a_positive_cell_height_sizes_text_like_a_character_height() {
    let mut emf = EmfBuilder::new();
    emf.grid().font(3, 16, "Arial").text(8, 12, "Positive");
    let svg = emf.svg();
    let text = text_named(&texts(&svg), "Positive").number("font-size");

    assert_eq!(text, 16.0);
    assert_eq!(text_named(&texts(&svg), "Positive").number("y"), 27.0);
}

#[test]
fn baseline_and_bottom_alignment_seat_from_the_line_gap_and_em() {
    let mut emf = EmfBuilder::new();
    emf.grid().text_align(TA_BASELINE);
    emf.font(3, -16, "Arial").text(20, 100, "Base16");
    emf.font(4, -13, "Arial").text(20, 140, "Base13");
    emf.font(5, -50, "Arial").text(20, 150, "Base50");
    emf.text_align(TA_BOTTOM);
    emf.font(6, -16, "Arial").text(200, 100, "Bottom16");
    emf.font(7, -21, "Malgun Gothic").text(200, 140, "Bottom21");
    let svg = emf.svg();
    let texts = texts(&svg);

    // Baseline: y + round(size * line gap) — 0.52 rounds up, 0.43 down, 1.64 to 2.
    assert_eq!(text_named(&texts, "Base16").number("y"), 101.0);
    assert_eq!(text_named(&texts, "Base13").number("y"), 140.0);
    assert_eq!(text_named(&texts, "Base50").number("y"), 152.0);
    // Bottom: the em box ends at y, so y - size + round(size * (ascender + gap)).
    assert_eq!(
        text_named(&texts, "Bottom16").number("y"),
        100.0 - 16.0 + 15.0
    );
    assert_eq!(
        text_named(&texts, "Bottom21").number("y"),
        140.0 - 21.0 + 23.0
    );
}

#[test]
fn right_and_centre_alignment_step_back_a_fixed_width_per_character() {
    let mut emf = EmfBuilder::new();
    emf.grid().text_align(TA_RIGHT);
    emf.font(3, -16, "Arial").text(380, 20, "WWWW");
    emf.text(380, 60, "iiii");
    emf.font(4, -21, "Arial").text(380, 100, "Abcd");
    emf.text_align(TA_CENTER);
    emf.font(5, -16, "Arial").text(500, 20, "Ab");
    emf.font(6, -15, "Calibri").text(500, 60, "Abcdefg");
    let svg = emf.svg();
    let texts = texts(&svg);

    // round(0.6 * size) per character, whatever the glyphs or advances are.
    assert_eq!(text_named(&texts, "WWWW").number("x"), 380.0 - 40.0);
    assert_eq!(text_named(&texts, "iiii").number("x"), 380.0 - 40.0);
    assert_eq!(text_named(&texts, "Abcd").number("x"), 380.0 - 52.0);
    assert_eq!(text_named(&texts, "Ab").number("x"), 500.0 - 10.0);
    assert_eq!(text_named(&texts, "Abcdefg").number("x"), 500.0 - 31.5);
}

#[test]
fn the_advance_array_does_not_space_the_glyphs() {
    let mut emf = EmfBuilder::new();
    emf.grid().font(3, -16, "Arial");
    emf.text_with(20, 20, "Widedx", 0, [0, 0, -1, -1], Some(&[20; 6]));
    let svg = emf.svg();
    let text = text_named(&texts(&svg), "Widedx").attr("x").to_string();

    // One start position: the glyphs keep the face's own advances.
    assert_eq!(text, "20");
}

#[test]
fn text_colour_and_font_style_reach_the_text() {
    let mut emf = EmfBuilder::new();
    emf.grid().text_color(0x0000_00FF);
    emf.styled_font(3, -16, "Arial", 700, true, true, true, 0)
        .select(3)
        .text(20, 20, "Styled");
    let svg = emf.svg();
    let texts = texts(&svg);
    let text = text_named(&texts, "Styled");

    assert_eq!(text.attr("fill"), "#ff0000");
    assert_eq!(text.attr("font-weight"), "700");
    assert_eq!(text.attr("font-style"), "italic");
    assert_eq!(text.attr("text-decoration"), "underline line-through");
}

#[test]
fn escapement_turns_text_about_its_reference_point() {
    let mut emf = EmfBuilder::new();
    emf.grid()
        .styled_font(3, -16, "Arial", 400, false, false, false, 900)
        .select(3)
        .text(40, 150, "Up");
    let svg = emf.svg();
    let texts = texts(&svg);
    let text = text_named(&texts, "Up");

    assert_eq!(text.attr("transform"), "rotate(-90 40 150)");
    assert_eq!(text.number("y"), 165.0);
}

#[test]
fn clipped_text_is_clipped_to_its_rectangle() {
    let mut emf = EmfBuilder::new();
    emf.grid().font(3, -16, "Arial");
    emf.text_with(
        420,
        100,
        "ClippedTextLong",
        ETO_CLIPPED,
        [420, 100, 460, 130],
        None,
    );
    let svg = emf.svg();
    let all = nodes(&svg);
    let text = text_named(&texts(&svg), "ClippedTextLong")
        .attr("clip-path")
        .to_string();
    let id = text
        .strip_prefix("url(#")
        .and_then(|rest| rest.strip_suffix(')'))
        .expect("clip-path references an id");
    let clip_index = all
        .iter()
        .position(|node| node.name == "clipPath" && node.attr("id") == id)
        .expect("clipPath is defined");
    let rect = &all[clip_index + 1];

    assert_eq!(rect.name, "rect");
    assert_eq!(
        [
            rect.number("x"),
            rect.number("y"),
            rect.number("width"),
            rect.number("height")
        ],
        [420.0, 100.0, 40.0, 30.0]
    );
}

#[test]
fn opaque_text_fills_its_rectangle_with_the_background_colour_first() {
    let mut emf = EmfBuilder::new();
    emf.grid()
        .font(3, -16, "Arial")
        .background_color(0x00FF_FF00);
    emf.text_with(420, 60, "EtoOpaque", ETO_OPAQUE, [420, 60, 600, 90], None);
    let svg = emf.svg();
    let order: Vec<Node> = nodes(&svg)
        .into_iter()
        .filter(|node| {
            node.name == "text"
                || node
                    .attributes
                    .get("fill")
                    .is_some_and(|fill| fill == "#00ffff")
        })
        .collect();

    assert_eq!(order.len(), 2, "{svg}");
    assert_eq!(order[0].attr("d"), "M 420 60 L 600 60 L 600 90 L 420 90 Z");
    assert_eq!(order[1].text, "EtoOpaque");
}

#[test]
fn glyph_index_text_is_not_painted_but_the_drawing_still_is() {
    let mut emf = EmfBuilder::new();
    emf.grid().font(3, -16, "Arial");
    emf.text_with(
        20,
        20,
        "\u{0024}\u{0025}",
        ETO_GLYPH_INDEX,
        [0, 0, -1, -1],
        None,
    );
    let svg = emf.svg();

    assert!(texts(&svg).is_empty(), "{svg}");
    assert!(!paths(&svg).is_empty());
}

#[test]
fn markup_characters_in_text_survive_as_text() {
    let mut emf = EmfBuilder::new();
    emf.grid().font(3, -16, "Arial").text(20, 20, "<A & B>");
    let svg = emf.svg();

    assert_eq!(text_named(&texts(&svg), "<A & B>").number("x"), 20.0);
}

fn view_box(svg: &str) -> Vec<f64> {
    let root = nodes(svg).into_iter().next().expect("root element");
    root.attr("viewBox")
        .split(' ')
        .map(|value| value.parse().expect("number"))
        .collect()
}

fn assert_close(actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len(), "{actual:?} vs {expected:?}");
    for (actual_value, expected_value) in actual.iter().zip(expected) {
        assert!(
            (actual_value - expected_value).abs() < 0.001,
            "{actual:?} vs {expected:?}"
        );
    }
}

#[test]
fn a_picture_with_text_is_placed_by_its_header_frame() {
    let mut emf = EmfBuilder::new();
    emf.grid().font(3, -16, "Arial").text(8, 12, "Supplier");
    let svg = emf.svg();

    // 15876 x 1024 / 27100 + 1 and 4233 x 768 / 20300 + 1 device units: native
    // maps 600.89 x 161.14 units onto the picture, not the 600 x 160 drawn.
    assert_close(
        &view_box(&svg),
        &[
            0.0,
            0.0,
            15876.0 * 1024.0 / 27100.0 + 1.0,
            4233.0 * 768.0 / 20300.0 + 1.0,
        ],
    );
}

#[test]
fn the_frame_takes_the_device_size_from_its_micrometres() {
    // A MathType EMF: 41 x 38 px per 10 x 9 mm but 10880 x 9980 um, 2540
    // logical units per 96 px. Native maps 1110.3 x 1030.9 units, which only
    // the micrometres give.
    let mut emf = EmfBuilder::new();
    emf.frame = [0, 0, 1087, 997];
    emf.device = [41, 38];
    emf.millimeters = [10, 9];
    emf.micrometers = [10880, 9980];
    emf.record(17, &EmfBuilder::u32s(&[8])); // MM_ANISOTROPIC
    emf.record(11, &EmfBuilder::i32s(&[96, 96])); // viewport extent
    emf.record(9, &EmfBuilder::i32s(&[2540, 2540])); // window extent
    emf.brush(1, 0).select(1).rectangle([688, 476, 954, 496]);
    emf.font(2, -422, "Arial")
        .text_align(TA_BASELINE)
        .text(106, 609, "a");
    let svg = emf.svg();

    let width = (1087.0 * 41.0 / 1088.0 + 1.0) * 2540.0 / 96.0;
    let height = (997.0 * 38.0 / 998.0 + 1.0) * 2540.0 / 96.0;
    assert_close(&view_box(&svg), &[0.0, 0.0, width, height]);
}

#[test]
fn a_header_without_micrometres_falls_back_to_its_millimetres() {
    let mut emf = EmfBuilder::new();
    emf.micrometers = [0, 0];
    emf.grid().font(3, -16, "Arial").text(8, 12, "Supplier");
    let svg = emf.svg();

    assert_close(
        &view_box(&svg),
        &[
            0.0,
            0.0,
            15876.0 * 1024.0 / 27100.0 + 1.0,
            4233.0 * 768.0 / 20300.0 + 1.0,
        ],
    );
}

#[test]
fn a_drawing_without_text_keeps_its_drawn_bounds() {
    let mut emf = EmfBuilder::new();
    emf.grid();
    let svg = emf.svg();

    assert_close(&view_box(&svg), &[0.0, 0.0, 600.0, 160.0]);
}

#[test]
fn text_alone_is_placed_by_the_header_frame() {
    let mut emf = EmfBuilder::new();
    emf.font(3, -16, "Arial").text(20, 20, "Only text");
    let svg = emf.svg();

    assert_eq!(text_named(&texts(&svg), "Only text").number("x"), 20.0);
    assert_eq!(view_box(&svg)[0], 0.0);
}

#[test]
fn an_anisotropic_mapping_carries_the_frame_into_logical_units() {
    let mut emf = EmfBuilder::new();
    // 400 x 200 px of frame at 1024 x 768 px per 271 x 203 mm.
    emf.frame = [0, 0, 10586, 5286];
    emf.record(17, &EmfBuilder::u32s(&[8])); // MM_ANISOTROPIC
    emf.record(10, &EmfBuilder::i32s(&[100, 50])); // window origin
    emf.record(9, &EmfBuilder::i32s(&[2000, 1000])); // window extent
    emf.record(11, &EmfBuilder::i32s(&[400, 200])); // viewport extent
    emf.brush(1, 0x0000_00FF).select(1);
    emf.blit([100, 50, 200, 150], PATCOPY, false);
    emf.font(2, -100, "Arial").text(600, 400, "Aniso");
    let svg = emf.svg();

    let right = 10586.0 * 1024.0 / 27100.0 + 1.0;
    let bottom = 5286.0 * 768.0 / 20300.0 + 1.0;
    assert_close(&view_box(&svg), &[100.0, 50.0, right * 5.0, bottom * 5.0]);
}

#[test]
fn the_frame_follows_the_mapping_the_picture_was_painted_under() {
    let mut emf = EmfBuilder::new();
    emf.record(10, &EmfBuilder::i32s(&[100, 50])); // MM_TEXT window origin
    emf.record(33, &[]); // EMR_SAVEDC
    emf.grid().font(3, -16, "Arial").text(108, 62, "Shifted");
    emf.record(34, &EmfBuilder::i32s(&[-1])); // EMR_RESTOREDC restores nothing new
    emf.record(10, &EmfBuilder::i32s(&[0, 0])); // reset after painting
    let svg = emf.svg();

    assert_eq!(view_box(&svg)[..2], [100.0, 50.0]);
}

#[test]
fn text_under_an_unmeasured_mapping_is_left_out_and_the_drawing_kept() {
    let mut emf = EmfBuilder::new();
    // MM_LOMETRIC: logical units grow upwards.
    emf.record(17, &EmfBuilder::u32s(&[2]));
    emf.grid().font(3, -16, "Arial").text(8, 12, "Unmeasured");
    let svg = emf.svg();

    assert!(texts(&svg).is_empty(), "{svg}");
    assert_close(&view_box(&svg), &[0.0, 0.0, 600.0, 160.0]);
}

fn xform(values: [f32; 6]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// The header frame in device units, as the default builder writes it.
const DEVICE_FRAME: [f64; 4] = [
    0.0,
    0.0,
    15876.0 * 1024.0 / 27100.0 + 1.0,
    4233.0 * 768.0 / 20300.0 + 1.0,
];

#[test]
fn text_under_a_world_transform_is_drawn_through_it_in_the_device_frame() {
    // GDI maps world coordinates through the world transform before the
    // window-to-viewport mapping, and Excel prints the text where that puts
    // it (issue #2504).
    let mut emf = EmfBuilder::new();
    emf.record(35, &xform([2.0, 0.0, 0.0, 2.0, 0.0, 0.0])); // EMR_SETWORLDTRANSFORM
    emf.grid().font(3, -16, "Arial").text(8, 12, "Scaled");
    let svg = emf.svg();

    assert_eq!(texts(&svg).len(), 1, "{svg}");
    assert_eq!(text_named(&texts(&svg), "Scaled").number("x"), 8.0);
    assert!(
        svg.contains("<g transform=\"matrix(2 0 0 2 0 0)\">\n  <text"),
        "{svg}"
    );
    assert_close(&view_box(&svg), &DEVICE_FRAME);
}

#[test]
fn modifying_the_world_transform_composes_it_the_way_gdi_does() {
    let mut emf = EmfBuilder::new();
    emf.record(35, &xform([1.0, 0.0, 0.0, 1.0, 10.0, 0.0])); // translate by 10
    // EMR_MODIFYWORLDTRANSFORM MWT_LEFTMULTIPLY: the new transform applies
    // first, then the old one.
    let mut body = xform([2.0, 0.0, 0.0, 2.0, 0.0, 0.0]);
    body.extend(2u32.to_le_bytes());
    emf.record(36, &body);
    emf.font(3, -16, "Arial").text(8, 12, "Left");
    // MWT_RIGHTMULTIPLY: the old transform first, then the new one.
    let mut body = xform([1.0, 0.0, 0.0, 1.0, 0.0, 5.0]);
    body.extend(3u32.to_le_bytes());
    emf.record(36, &body);
    emf.text(8, 12, "Right");
    let svg = emf.svg();

    assert!(
        svg.contains("<g transform=\"matrix(2 0 0 2 10 0)\">"),
        "{svg}"
    );
    assert!(
        svg.contains("<g transform=\"matrix(2 0 0 2 10 5)\">"),
        "{svg}"
    );
    assert_eq!(texts(&svg).len(), 2, "{svg}");
}

#[test]
fn text_painted_under_a_second_mapping_keeps_its_place_in_the_device_frame() {
    let mut emf = EmfBuilder::new();
    emf.grid();
    emf.record(10, &EmfBuilder::i32s(&[100, 50])); // MM_TEXT window origin
    emf.font(3, -16, "Arial").text(108, 62, "Moved");
    let svg = emf.svg();

    // The grid keeps the identity mapping; the text goes through its own.
    assert!(
        svg.contains("<g transform=\"matrix(1 0 0 1 -100 -50)\">"),
        "{svg}"
    );
    assert_eq!(texts(&svg).len(), 1, "{svg}");
    assert_close(&view_box(&svg), &DEVICE_FRAME);
}

#[test]
fn restoring_a_saved_state_brings_back_brush_pen_font_alignment_and_position_not_text_colour() {
    let mut emf = EmfBuilder::new();
    emf.grid().brush(1, 0x0000_00FF).select(1);
    emf.pen(2, 0, 1, 0x00FF_0000).select(2);
    emf.font(3, -16, "Arial").text_color(0);
    emf.move_to(300, 80);
    emf.record(33, &[]); // EMR_SAVEDC
    emf.brush(4, 0x0000_FF00).select(4);
    emf.select(0x8000_0008); // NULL_PEN
    emf.font(5, -40, "Arial")
        .text_align(TA_RIGHT)
        .text_color(0x0000_00FF);
    emf.move_to(500, 150);
    emf.record(34, &EmfBuilder::i32s(&[-1])); // EMR_RESTOREDC
    emf.blit([20, 20, 120, 60], PATCOPY, false);
    emf.line_to(700, 150);
    emf.text(400, 100, "After");
    let svg = emf.svg();
    let paths = paths(&svg);
    let fill = paths
        .iter()
        .find(|path| path.attr("d") == "M 20 20 L 120 20 L 120 60 L 20 60 Z")
        .expect("blit painted");
    let line = paths
        .iter()
        .find(|path| path.attr("d") == "M 300 80 L 700 150")
        .expect("the line starts from the restored position");
    let texts = texts(&svg);
    let after = text_named(&texts, "After");

    assert_eq!(fill.attr("fill"), "#ff0000");
    assert_eq!(line.attr("stroke"), "#0000ff");
    assert_eq!(after.number("font-size"), 16.0);
    assert_eq!(after.number("x"), 400.0);
    assert_eq!(after.attr("fill"), "#ff0000");
}

#[test]
fn restoring_two_levels_back_drops_the_level_between() {
    let mut emf = EmfBuilder::new();
    emf.brush(1, 0x0000_00FF).select(1);
    emf.record(33, &[]).brush(2, 0x0000_FF00).select(2);
    emf.record(33, &[]).brush(3, 0x00FF_0000).select(3);
    emf.record(34, &EmfBuilder::i32s(&[-2]));
    emf.blit([0, 0, 50, 50], PATCOPY, false);
    emf.record(34, &EmfBuilder::i32s(&[-1])); // nothing left to restore
    emf.blit([50, 0, 100, 50], PATCOPY, false);
    let svg = emf.svg();
    let fills: Vec<String> = paths(&svg)
        .iter()
        .map(|path| path.attr("fill").to_string())
        .collect();

    assert_eq!(fills, ["#ff0000", "#ff0000"]);
}

#[test]
fn a_path_opened_without_a_move_starts_at_the_current_position() {
    let mut emf = EmfBuilder::new();
    emf.brush(1, 0x0000_FF00).select(1);
    emf.move_to(10, 10);
    emf.record(59, &[]); // EMR_BEGINPATH
    emf.line_to(100, 10).line_to(100, 50);
    emf.record(61, &[]).record(60, &[]); // CLOSEFIGURE, ENDPATH
    emf.record(62, &EmfBuilder::i32s(&[0, 0, 100, 50])); // FILLPATH
    let svg = emf.svg();

    assert_eq!(paths(&svg)[0].attr("d"), "M 10 10 L 100 10 L 100 50 Z");
}

#[test]
fn a_face_without_metrics_seats_text_on_its_em_box() {
    let mut emf = EmfBuilder::new();
    emf.grid()
        .font(3, -16, "Unmeasured Face")
        .text(20, 20, "Fallback");
    let svg = emf.svg();

    assert_eq!(text_named(&texts(&svg), "Fallback").number("y"), 36.0);
}

#[test]
fn pattern_blits_fill_their_rectangles_and_bitmap_blits_paint_their_bitmaps() {
    let mut emf = EmfBuilder::new();
    emf.brush(1, 0x00F0_B080).select(1);
    emf.blit([0, 0, 600, 40], PATCOPY, false);
    emf.blit([0, 40, 100, 80], BLACKNESS, false);
    emf.blit([100, 40, 200, 80], WHITENESS, false);
    emf.blit([200, 40, 300, 80], SRCCOPY, true);
    let svg = emf.svg();
    let fills: Vec<(String, String)> = paths(&svg)
        .into_iter()
        .map(|path| (path.attr("d").to_string(), path.attr("fill").to_string()))
        .collect();

    assert_eq!(
        fills,
        [
            (
                "M 0 0 L 600 0 L 600 40 L 0 40 Z".to_string(),
                "#80b0f0".to_string()
            ),
            (
                "M 0 40 L 100 40 L 100 80 L 0 80 Z".to_string(),
                "#000000".to_string()
            ),
            (
                "M 100 40 L 200 40 L 200 80 L 100 80 Z".to_string(),
                "#ffffff".to_string()
            ),
        ]
    );
    let image = images(&svg)
        .pop()
        .expect("the bitmap blit paints its bitmap");
    assert_eq!(
        ["x", "y", "width", "height"].map(|name| image.number(name)),
        [200.0, 40.0, 100.0, 40.0]
    );
}

fn images(svg: &str) -> Vec<Node> {
    nodes(svg)
        .into_iter()
        .filter(|node| node.name == "image")
        .collect()
}

/// The pixels of an `<image>`'s PNG data URI.
fn image_pixels(image: &Node) -> image::RgbaImage {
    let uri = image.attr("href");
    let encoded = uri
        .strip_prefix("data:image/png;base64,")
        .expect("a PNG data URI");
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes: Vec<u8> = Vec::new();
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for c in encoded.bytes().filter(|c| *c != b'=') {
        let value = alphabet.iter().position(|a| *a == c).expect("base64") as u32;
        acc = (acc << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((acc >> bits) as u8);
        }
    }
    image::load_from_memory(&bytes).expect("PNG").to_rgba8()
}

/// A bitmap a metafile stretches onto a rectangle (a pasted picture, a
/// signature, an OLE object's preview) paints there, left to right as its
/// bottom-up rows say; it was dropped (issue #2364). A copy with another
/// raster operation is still left out.
#[test]
fn stretched_bitmaps_paint_their_destination() {
    let mut emf = EmfBuilder::new();
    emf.stretch_dibits([10, 20, 110, 70], SRCCOPY);
    emf.stretch_dibits([0, 0, 10, 10], 0x0088_00C6);
    let svg = emf.svg();
    let painted = images(&svg);
    assert_eq!(painted.len(), 1, "only the plain copy paints");
    assert_eq!(
        ["x", "y", "width", "height"].map(|name| painted[0].number(name)),
        [10.0, 20.0, 100.0, 50.0]
    );
    let pixels = image_pixels(&painted[0]);
    assert_eq!(pixels.dimensions(), (2, 1));
    assert_eq!(pixels.get_pixel(0, 0).0, [255, 0, 0, 255]);
    assert_eq!(pixels.get_pixel(1, 0).0, [0, 0, 255, 255]);
}

/// An alpha blend paints its bitmap with the bitmap's own alpha, the
/// premultiplied colour undone.
#[test]
fn alpha_blends_keep_their_bitmaps_alpha() {
    let mut emf = EmfBuilder::new();
    emf.alpha_blend([0, 0, 40, 40]);
    let painted = images(&emf.svg());
    assert_eq!(painted.len(), 1);
    assert_eq!(
        image_pixels(&painted[0]).get_pixel(0, 0).0,
        [255, 255, 255, 128]
    );
}

#[test]
fn stock_brushes_paint_pattern_blits() {
    let mut emf = EmfBuilder::new();
    emf.select(0x8000_0004).blit([0, 0, 50, 50], PATCOPY, false);
    emf.select(0x8000_0001)
        .blit([50, 0, 100, 50], PATCOPY, false);
    let svg = emf.svg();
    let fills: Vec<String> = paths(&svg)
        .iter()
        .map(|path| path.attr("fill").to_string())
        .collect();

    assert_eq!(fills, ["#000000", "#c0c0c0"]);
}

#[test]
fn line_to_outside_a_path_strokes_from_the_current_position() {
    let mut emf = EmfBuilder::new();
    emf.pen(1, 0, 1, 0x0080_8080).select(1);
    emf.move_to(0, 0).line_to(600, 0).line_to(600, 160);
    let svg = emf.svg();
    let strokes: Vec<(String, String)> = paths(&svg)
        .into_iter()
        .map(|path| (path.attr("d").to_string(), path.attr("stroke").to_string()))
        .collect();

    assert_eq!(
        strokes,
        [
            ("M 0 0 L 600 0".to_string(), "#808080".to_string()),
            ("M 600 0 L 600 160".to_string(), "#808080".to_string()),
        ]
    );
}

#[test]
fn line_to_inside_a_path_extends_the_path_instead_of_painting() {
    let mut emf = EmfBuilder::new();
    emf.brush(1, 0x0000_FF00).select(1);
    emf.pen(2, 0, 1, 0).select(2);
    emf.record(59, &[]); // EMR_BEGINPATH
    emf.move_to(0, 0)
        .line_to(100, 0)
        .line_to(100, 50)
        .line_to(0, 50);
    emf.record(61, &[]); // EMR_CLOSEFIGURE
    emf.record(60, &[]); // EMR_ENDPATH
    emf.record(62, &EmfBuilder::i32s(&[0, 0, 100, 50])); // EMR_FILLPATH
    let svg = emf.svg();
    let paths = paths(&svg);

    assert_eq!(paths.len(), 1, "{svg}");
    assert_eq!(paths[0].attr("d"), "M 0 0 L 100 0 L 100 50 L 0 50 Z");
    assert_eq!(paths[0].attr("fill"), "#00ff00");
}

/// `EMR_POLYLINETO16` draws several lines on from the current position, as
/// PDF-to-EMF writers put every rule and box of a page.
#[test]
fn polyline_to_inside_a_path_extends_it_through_every_point() {
    let mut emf = EmfBuilder::new();
    emf.brush(1, 0x0000_FF00).select(1);
    emf.record(59, &[]); // EMR_BEGINPATH
    emf.move_to(0, 0);
    let mut body: Vec<u8> = EmfBuilder::i32s(&[0, 0, 100, 50, 3]);
    for value in [100_i16, 0, 100, 50, 0, 50] {
        body.extend_from_slice(&value.to_le_bytes());
    }
    emf.record(89, &body); // EMR_POLYLINETO16
    emf.record(61, &[]); // EMR_CLOSEFIGURE
    emf.record(60, &[]); // EMR_ENDPATH
    emf.record(62, &EmfBuilder::i32s(&[0, 0, 100, 50])); // EMR_FILLPATH
    let svg = emf.svg();
    let paths = paths(&svg);

    assert_eq!(paths.len(), 1, "{svg}");
    assert_eq!(paths[0].attr("d"), "M 0 0 L 100 0 L 100 50 L 0 50 Z");
}

#[test]
fn cosmetic_pens_draw_one_unit_and_geometric_pens_their_width() {
    let mut emf = EmfBuilder::new();
    emf.pen(1, 0, 5, 0).select(1).move_to(0, 0).line_to(100, 0);
    emf.pen(2, 0x0001_0000, 6, 0)
        .select(2)
        .move_to(0, 20)
        .line_to(100, 20);
    emf.pen(3, 5, 1, 0)
        .select(3)
        .move_to(0, 40)
        .line_to(100, 40);
    let svg = emf.svg();
    let widths: Vec<String> = paths(&svg)
        .iter()
        .map(|path| path.attr("stroke-width").to_string())
        .collect();

    // TODO(#2499): native paints cosmetic pens as a 0.24pt hairline at
    // any scale, which an SVG stroke in picture units cannot express.
    assert_eq!(widths, ["1", "6"]);
}

#[test]
fn rectangle_records_fill_with_the_brush_and_stroke_with_the_pen() {
    let mut emf = EmfBuilder::new();
    emf.brush(1, 0x0000_FF00).select(1);
    emf.pen(2, 0, 1, 0x00FF_0000).select(2);
    emf.rectangle([420, 220, 520, 260]);
    let svg = emf.svg();
    let paths = paths(&svg);

    assert_eq!(paths.len(), 1, "{svg}");
    assert_eq!(
        paths[0].attr("d"),
        "M 420 220 L 520 220 L 520 260 L 420 260 Z"
    );
    assert_eq!(paths[0].attr("fill"), "#00ff00");
    assert_eq!(paths[0].attr("stroke"), "#0000ff");
}

#[test]
fn system_metrics_put_arial_on_its_hhea_ascender_plus_gap() {
    // The production lookup must hand the text seat the same split Word's
    // line box uses; on a host with no Arial-compatible face it seats on the em.
    let Some((above, _, _)) = crate::render::pdf::font_line_metrics_em("Arial") else {
        return;
    };
    let mut emf = EmfBuilder::new();
    emf.grid().font(3, -16, "Arial").text(8, 12, "Supplier");
    let svg = String::from_utf8(super::convert_emf_to_svg(&emf.bytes()).expect("converts"))
        .expect("UTF-8");

    assert_eq!(
        text_named(&texts(&svg), "Supplier").number("y"),
        12.0 + (16.0 * above).round()
    );
}

/// A stretched bitmap's fields come from the file: a source rectangle or a
/// mirrored destination at the edge of the 32-bit range paints or is
/// skipped, never overflows.
#[test]
fn stretched_bitmaps_at_the_edge_of_the_coordinate_range_do_not_overflow() {
    let mut emf = EmfBuilder::new();
    emf.stretch_dibits_from([0, 0, 10, 10], [0, i32::MIN, 2, 1], SRCCOPY);
    emf.stretch_dibits_from([0, 0, 10, 10], [0, 0, 2, i32::MIN], SRCCOPY);
    emf.stretch_dibits_from(
        [i32::MAX - 5, i32::MAX - 5, -10, -10],
        [0, 0, 2, 1],
        SRCCOPY,
    );
    let painted = images(&emf.svg());
    let mirrored = painted
        .iter()
        .find(|image| image.number("x") == f64::from(i32::MAX - 15))
        .expect("the mirrored bitmap paints");
    assert_eq!(mirrored.number("width"), 10.0);
}

/// A record stating more points than it holds is refused before room is set
/// aside for them: 4 billion points are 34 GB, and running out aborts.
#[test]
fn a_record_stating_more_points_than_it_holds_is_refused() {
    let mut body = EmfBuilder::u32s(&[0, 0, 0, 0, u32::MAX]);
    body.extend([0; 8]);
    let points = |count: usize| super::parse_points16(&body, 20, count).map(|points| points.len());
    assert_eq!(points(u32::MAX as usize), None);
    assert_eq!(points(3), None);
    assert_eq!(points(2), Some(2));
}

/// GDI paints a transparent bitmap as a mask and a picture on one rectangle.
/// Office's EMF previews OR the mask on (white where the picture shows) and
/// AND the picture on; the other order ANDs a black mask first. Both blits
/// were skipped, and the picture never printed.
#[test]
fn a_mask_and_picture_blit_pair_paints_one_transparent_bitmap() {
    const SRCPAINT: u32 = 0x00EE_0086;
    const SRCAND: u32 = 0x0088_00C6;
    let alphas = |first: u32, second: u32| {
        let mut emf = EmfBuilder::new();
        // One bitmap stands for both halves; as a mask, its pure red and
        // pure blue are a third of white.
        emf.stretch_dibits([10, 20, 110, 70], first);
        emf.stretch_dibits([10, 20, 110, 70], second);
        let svg = emf.svg();
        let images = images(&svg);
        assert_eq!(images.len(), 1, "one picture for the pair");
        let pixels = image_pixels(&images[0]);
        [pixels.get_pixel(0, 0).0[3], pixels.get_pixel(1, 0).0[3]]
    };
    assert_eq!(alphas(SRCPAINT, SRCAND), [85, 85], "white shows");
    assert_eq!(alphas(SRCAND, SRCPAINT), [170, 170], "black shows");

    // Blits onto different rectangles are no pair.
    let mut apart = EmfBuilder::new();
    apart.stretch_dibits([10, 20, 110, 70], SRCPAINT);
    apart.stretch_dibits([0, 0, 10, 10], SRCAND);
    apart.stretch_dibits([0, 0, 10, 10], 0x00CC_0020);
    assert_eq!(images(&apart.svg()).len(), 1);
}
