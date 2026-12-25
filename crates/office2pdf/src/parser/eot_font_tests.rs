use super::*;

/// Writes the codes that [`decompress`] reads.
struct Writer {
    bits: Vec<bool>,
    symbols: AdaptiveCode,
    lengths: AdaptiveCode,
    distances: AdaptiveCode,
}

impl Writer {
    /// For `len` bytes, of up to 512.
    fn new(len: usize, has_runs: bool) -> Self {
        let mut bits = vec![has_runs];
        bits.extend((0..24).rev().map(|at| len >> at & 1 == 1));
        Self {
            bits,
            symbols: AdaptiveCode::new(256 + 8 * 3 + 3),
            lengths: AdaptiveCode::new(8),
            distances: AdaptiveCode::new(8),
        }
    }

    fn write(code: &mut AdaptiveCode, bits: &mut Vec<bool>, symbol: usize) {
        let mut path = Vec::new();
        let mut at = code.leaves[symbol];
        while at != 1 {
            let up = code.nodes[at].up;
            path.push(code.nodes[up].children[1] == at);
            at = up;
        }
        bits.extend(path.iter().rev());
        code.count(symbol);
    }

    fn symbol(&mut self, symbol: usize) {
        Self::write(&mut self.symbols, &mut self.bits, symbol);
    }

    /// Repeat the `len` bytes that end `distance - 1` bytes back.
    fn copy(&mut self, len: usize, distance: usize) {
        let len = len - 2;
        self.symbol(256 + 8 + (4 | len >> 2));
        Self::write(&mut self.lengths, &mut self.bits, len & 3);
        for part in [(distance - 1) >> 3, (distance - 1) & 7] {
            Self::write(&mut self.distances, &mut self.bits, part);
        }
    }

    fn finish(self) -> Vec<u8> {
        self.bits
            .chunks(8)
            .map(|bits| {
                (0..8).fold(0, |byte, at| {
                    byte << 1 | u8::from(bits.get(at) == Some(&true))
                })
            })
            .collect()
    }
}

fn compressed(data: &[u8]) -> Vec<u8> {
    assert!((65..=512).contains(&data.len()), "three distance symbols");
    let mut writer = Writer::new(data.len(), false);
    data.iter()
        .for_each(|byte| writer.symbol(usize::from(*byte)));
    writer.finish()
}

#[test]
fn copies_and_runs_are_expanded() {
    let text = b"abcdefgh";
    let mut writer = Writer::new(100, false);
    text.iter()
        .for_each(|byte| writer.symbol(usize::from(*byte)));
    // The byte two back, then the first eight again, then as many as are left.
    writer.symbol(256 + 8 * 3);
    writer.copy(8, 2);
    (0..83).for_each(|_| writer.symbol(usize::from(b'z')));
    let expected = [&b"abcdefghgabcdefgh"[..], &[b'z'; 83]].concat();
    assert_eq!(decompress(&writer.finish(), 3).unwrap(), expected);

    let runs: Vec<u8> = [&[9u8, 1, 9, 5, 7, 9, 0][..], &[2; 93]].concat();
    let mut writer = Writer::new(100, true);
    runs.iter()
        .for_each(|byte| writer.symbol(usize::from(*byte)));
    let expected = [&[1, 7, 7, 7, 7, 7, 9][..], &[2; 93]].concat();
    assert_eq!(decompress(&writer.finish(), 3).unwrap(), expected);
}

/// A font of an empty glyph, a triangle and a glyph made of the triangle.
fn packed_font() -> Vec<u8> {
    let glyphs: Vec<u8> = [
        &[0, 0][..],
        // One contour of three points: to (100, 0), (200, 300) and (0, 0).
        &[0, 1, 2, 11, 91, 0x80 | 88],
        &[100, 99, 43, 199, 43],
        // No hinting.
        &[0, 0],
        // A composite with its box: glyph 1, moved, with hinting to skip.
        &[255, 255, 0, 10, 0, 0, 0, 210, 1, 44],
        &[1, 2, 0, 1, 10, 0, 3, 4],
    ]
    .concat();
    let mut head = vec![0; 54];
    head[18..20].copy_from_slice(&1000u16.to_be_bytes());
    let tables: [(&[u8; 4], Vec<u8>); 5] = [
        (b"cvt ", vec![7; 6]),
        (b"glyf", glyphs),
        (b"head", head),
        (b"loca", Vec::new()),
        (b"maxp", vec![0, 1, 0, 0, 0, 3]),
    ];
    let mut font = vec![0, 1, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0];
    let mut offset = 12 + 16 * tables.len();
    for (tag, table) in &tables {
        font.extend(*tag);
        for value in [0, offset as u32, table.len() as u32] {
            font.extend(value.to_be_bytes());
        }
        offset += table.len();
    }
    tables.iter().for_each(|(_, table)| font.extend(table));
    font
}

fn eot(font: &[u8], flags: u32) -> Vec<u8> {
    let mut eot = vec![0; 120];
    let size = (eot.len() + font.len()) as u32;
    eot[0..4].copy_from_slice(&size.to_le_bytes());
    eot[4..8].copy_from_slice(&(font.len() as u32).to_le_bytes());
    eot[12..16].copy_from_slice(&flags.to_le_bytes());
    eot[34..36].copy_from_slice(b"LP");
    eot.extend(font);
    eot
}

fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let word = |at: usize| u32::from_be_bytes(font[at..at + 4].try_into().unwrap()) as usize;
    let count = usize::from(font[5]);
    let entry = (0..count)
        .map(|at| 12 + 16 * at)
        .find(|at| &font[*at..at + 4] == tag)?;
    Some(&font[word(entry + 8)..][..word(entry + 12)])
}

#[test]
fn a_packed_font_gets_its_glyph_tables_back() {
    let block = compressed(&packed_font());
    let end = 10 + block.len();
    let header = [3, 0, 0, 0, 0, (end >> 8) as u8, end as u8, 0, 0, 0];
    let mut packed = [&header[..], &block].concat();
    packed.iter_mut().for_each(|byte| *byte ^= ENCRYPTION_KEY);
    let font = font_from_eot(&eot(&packed, COMPRESSED | ENCRYPTED)).expect("a font");

    assert_eq!(table(&font, b"cvt "), None);
    assert_eq!(table(&font, b"head").unwrap()[50..52], [0, 1]);
    let word = |bytes: &[u8]| u32::from_be_bytes(bytes.try_into().unwrap()) as usize;
    let loca: Vec<usize> = table(&font, b"loca").unwrap().chunks(4).map(word).collect();
    let glyf = table(&font, b"glyf").unwrap();
    assert_eq!(loca[..2], [0, 0]);
    let shorts = |bytes: &[u8]| -> Vec<i16> {
        let (pairs, _) = bytes.as_chunks::<2>();
        pairs.iter().map(|pair| i16::from_be_bytes(*pair)).collect()
    };
    let triangle = &glyf[loca[1]..loca[2]];
    assert_eq!(shorts(&triangle[..14]), [1, 0, 0, 200, 300, 2, 0]);
    assert_eq!(triangle[14..17], [1, 1, 0]);
    assert_eq!(shorts(&triangle[17..29]), [100, 100, -200, 0, 300, -300]);
    let composite = &glyf[loca[2]..loca[3]];
    assert_eq!(composite[..10], [255, 255, 0, 10, 0, 0, 0, 210, 1, 44]);
    assert_eq!(composite[10..16], [0, 2, 0, 1, 10, 0]);
}

#[test]
fn a_plain_font_is_taken_as_it_is_and_a_broken_one_not_at_all() {
    assert_eq!(font_from_eot(&eot(b"font", 0)).unwrap(), b"font");
    assert!(font_from_eot(b"\0\x01\0\0 not an EOT file, but long enough for one").is_none());
    assert!(font_from_eot(&eot(&[3; 40], COMPRESSED)).is_none());
}

/// Tables that share their bytes must not add up to more than memory holds.
#[test]
fn a_font_of_very_many_overlapping_tables_is_refused() {
    let font = |count: u16, len: usize| {
        let mut font: Vec<u8> = vec![0, 1, 0, 0];
        font.extend(count.to_be_bytes());
        font.extend([0; 6]);
        for at in 0..count {
            font.extend([b't', b'x', at.to_be_bytes()[0], at.to_be_bytes()[1]]);
            font.extend([0; 8]);
            font.extend((len as u32).to_be_bytes());
        }
        font.resize(font.len().max(len), 0);
        font
    };
    assert!(rebuild_font(&font(4, 100)).is_some());
    assert!(rebuild_font(&font(5_000, 100)).is_none());
    assert!(rebuild_font(&font(100, 1 << 20)).is_none());
}
