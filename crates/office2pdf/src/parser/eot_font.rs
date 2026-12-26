//! The fonts PowerPoint embeds (`ppt/fonts/*.fntdata`): Embedded OpenType
//! files, mostly packed with MicroType Express.
//!
//! Written from the W3C member submissions on both formats
//! (<https://www.w3.org/submissions/EOT/>, <https://www.w3.org/submissions/MTX/>).
//! Hinting is left out, since a PDF viewer needs none.

#[cfg(test)]
#[path = "eot_font_tests.rs"]
mod tests;

const COMPRESSED: u32 = 0x4;
const ENCRYPTED: u32 = 0x1000_0000;
const ENCRYPTION_KEY: u8 = 0x50;

/// What the decompressor presumes was already written.
const PRELOAD_LEN: usize = 2 * 32 * 96 + 4 * 256;
/// Far above any real font, so that a broken one cannot fill the memory.
const MAX_OUTPUT_LEN: usize = 64 << 20;

/// The TrueType or OpenType font in an `.fntdata` part, or `None` when it is
/// not one this can read.
pub(super) fn font_from_eot(eot: &[u8]) -> Option<Vec<u8>> {
    let word = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(eot.get(at..at + 4)?.try_into().ok()?))
    };
    if eot.get(34..36)? != b"LP" {
        return None;
    }
    let (size, font_size, flags) = (word(0)? as usize, word(4)? as usize, word(12)?);
    // The font comes last, after names of varying length.
    let mut font = eot.get(size.checked_sub(font_size)?..size)?.to_vec();
    if flags & ENCRYPTED != 0 {
        font.iter_mut().for_each(|byte| *byte ^= ENCRYPTION_KEY);
    }
    if flags & COMPRESSED != 0 {
        unpack_font(&font)
    } else {
        Some(font)
    }
}

/// Unpack a MicroType Express font: three blocks, of which the second and
/// third hold only hinting.
fn unpack_font(packed: &[u8]) -> Option<Vec<u8>> {
    let version = *packed.first()?;
    let second_block = packed.get(4..7)?;
    let end = second_block
        .iter()
        .fold(0, |end, byte| end << 8 | usize::from(*byte));
    let tables = decompress(packed.get(10..end)?, version)?;
    rebuild_font(&tables)
}

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn next(&mut self) -> Option<bool> {
        let byte = self.bytes.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(bit == 1)
    }
}

#[derive(Clone, Copy, Default)]
struct Node {
    up: usize,
    /// The left child; the right one follows it. Swaps move whole subtrees, so
    /// each is kept.
    children: [usize; 2],
    symbol: Option<usize>,
    weight: u32,
}

/// An adaptive Huffman code. Nodes stand in order of falling weight from the
/// root, which has index 1.
struct AdaptiveCode {
    nodes: Vec<Node>,
    /// The node of each symbol.
    leaves: Vec<usize>,
}

impl AdaptiveCode {
    fn new(symbols: usize) -> Self {
        let mut nodes = vec![Node::default(); 2 * symbols];
        for at in (1..2 * symbols).rev() {
            nodes[at] = if at < symbols {
                Node {
                    up: at / 2,
                    children: [2 * at, 2 * at + 1],
                    symbol: None,
                    weight: nodes[2 * at].weight + nodes[2 * at + 1].weight,
                }
            } else {
                Node {
                    up: at / 2,
                    children: [0, 0],
                    symbol: Some(at - symbols),
                    weight: 1,
                }
            };
        }
        let mut code = Self {
            nodes,
            leaves: (symbols..2 * symbols).collect(),
        };
        if (257..512).contains(&symbols) {
            // The main code expects short copies.
            for (symbol, times) in [(256, 1), (257, 1), (symbols - 3, 12), (symbols - 2, 6)] {
                (0..times).for_each(|_| code.count(symbol));
            }
        } else {
            (0..2 * symbols).for_each(|at| code.count(at % symbols));
        }
        code
    }

    fn read(&mut self, bits: &mut Bits) -> Option<usize> {
        let mut at = 1;
        loop {
            at = self.nodes[at].children[usize::from(bits.next()?)];
            if let Some(symbol) = self.nodes[at].symbol {
                self.count(symbol);
                return Some(symbol);
            }
        }
    }

    /// Give `symbol` one more in weight, moving it up past its equals.
    fn count(&mut self, symbol: usize) {
        let mut at = self.leaves[symbol];
        while at != 1 {
            let weight = self.nodes[at].weight;
            let mut first = at;
            while first > 2 && self.nodes[first - 1].weight == weight {
                first -= 1;
            }
            if first != at {
                self.swap(at, first);
                at = first;
            }
            self.nodes[at].weight += 1;
            at = self.nodes[at].up;
        }
        self.nodes[1].weight += 1;
    }

    fn swap(&mut self, a: usize, b: usize) {
        self.nodes.swap(a, b);
        let up = self.nodes[a].up;
        self.nodes[a].up = self.nodes[b].up;
        self.nodes[b].up = up;
        for at in [a, b] {
            match self.nodes[at].symbol {
                Some(symbol) => self.leaves[symbol] = at,
                None => {
                    for child in self.nodes[at].children {
                        self.nodes[child].up = at;
                    }
                }
            }
        }
    }
}

/// Undo LZCOMP: copies of earlier bytes and single bytes, in adaptive Huffman
/// codes.
fn decompress(packed: &[u8], version: u8) -> Option<Vec<u8>> {
    let mut bits = Bits {
        bytes: packed,
        at: 0,
    };
    let has_runs = version != 1 && bits.next()?;
    let mut distances = AdaptiveCode::new(8);
    let mut lengths = AdaptiveCode::new(8);
    let mut len = 0usize;
    for _ in 0..24 {
        len = len << 1 | usize::from(bits.next()?);
    }
    let mut distance_symbols = 1;
    while 1usize << (3 * distance_symbols) < len {
        distance_symbols += 1;
    }
    // Copies of the byte 2, 4 and 6 back come after the general ones.
    let near_copies = 256 + 8 * distance_symbols;
    let mut symbols = AdaptiveCode::new(near_copies + 3);

    let mut data: Vec<u8> = Vec::new();
    for high in 0..32 {
        data.extend((0..96).flat_map(|low| [high, low]));
    }
    data.extend((0..=255u8).flat_map(|byte| [byte; 4]));
    debug_assert_eq!(data.len(), PRELOAD_LEN);
    let end = PRELOAD_LEN + len;
    while data.len() < end {
        let symbol = symbols.read(&mut bits)?;
        if let Ok(byte) = u8::try_from(symbol) {
            data.push(byte);
            continue;
        }
        if symbol >= near_copies {
            data.push(data[data.len() - 2 * (symbol - near_copies + 1)]);
            continue;
        }
        let mut part = (symbol - 256) % 8;
        let mut copied = part & 3;
        while part & 4 != 0 {
            part = lengths.read(&mut bits)?;
            copied = copied << 2 | part & 3;
            if copied > MAX_OUTPUT_LEN {
                return None;
            }
        }
        let mut distance = 0;
        for _ in 0..(symbol - 256) / 8 + 1 {
            distance = distance << 3 | distances.read(&mut bits)?;
        }
        distance += 1;
        copied += if distance >= 512 { 3 } else { 2 };
        let start = data.len().checked_sub(distance + copied - 1)?;
        for at in start..start + copied {
            data.push(data[at]);
        }
    }
    let data = &data[PRELOAD_LEN..end];
    if has_runs {
        expand_runs(data)
    } else {
        Some(data.to_vec())
    }
}

/// The first byte is an escape: it goes before a count and the byte to repeat,
/// or before 0 where it stands for itself.
fn expand_runs(data: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = data.iter().copied();
    let escape = bytes.next()?;
    let mut out = Vec::new();
    while let Some(byte) = bytes.next() {
        if byte != escape {
            out.push(byte);
            continue;
        }
        match bytes.next()? {
            0 => out.push(escape),
            count => {
                let byte = bytes.next()?;
                out.extend(std::iter::repeat_n(byte, usize::from(count)));
            }
        }
        if out.len() > MAX_OUTPUT_LEN {
            return None;
        }
    }
    Some(out)
}

struct Input<'a> {
    bytes: &'a [u8],
}

impl<'a> Input<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.bytes.split_at_checked(len)?;
        self.bytes = rest;
        Some(taken)
    }

    fn byte(&mut self) -> Option<usize> {
        Some(usize::from(self.take(1)?[0]))
    }

    fn short(&mut self) -> Option<i16> {
        Some(i16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }

    /// The format's `255USHORT`.
    fn packed_short(&mut self) -> Option<usize> {
        Some(match self.byte()? {
            253 => self.byte()? << 8 | self.byte()?,
            254 => self.byte()? + 506,
            255 => self.byte()? + 253,
            value => value,
        })
    }
}

/// The font with a normal glyph table and without its hinting.
fn rebuild_font(packed: &[u8]) -> Option<Vec<u8>> {
    let word = |at: usize| -> Option<usize> {
        Some(u32::from_be_bytes(packed.get(at..at + 4)?.try_into().ok()?) as usize)
    };
    let count = usize::from(u16::from_be_bytes(packed.get(4..6)?.try_into().ok()?));
    // Entries may overlap, so what they add up to needs a limit of its own.
    const MAX_TABLES: usize = 128;
    let mut room: usize = MAX_OUTPUT_LEN;
    let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    if count > MAX_TABLES {
        return None;
    }
    for entry in (0..count).map(|at| 12 + 16 * at) {
        let tag: [u8; 4] = packed.get(entry..entry + 4)?.try_into().ok()?;
        if matches!(
            &tag,
            b"cvt " | b"fpgm" | b"prep" | b"hdmx" | b"VDMX" | b"loca" | b"DSIG"
        ) {
            continue;
        }
        let (offset, len) = (word(entry + 8)?, word(entry + 12)?);
        // The packed glyphs are shorter than the length that is stated.
        let table = if &tag == b"glyf" {
            packed.get(offset..)?
        } else {
            packed.get(offset..offset.checked_add(len)?)?
        };
        room = room.checked_sub(table.len())?;
        tables.push((tag, table.to_vec()));
    }
    let glyphs = tables.iter().position(|(tag, _)| tag == b"glyf");
    if let Some(at) = glyphs {
        let maxp = tables.iter().find(|(tag, _)| tag == b"maxp")?;
        let glyph_count = u16::from_be_bytes(maxp.1.get(4..6)?.try_into().ok()?);
        let (glyf, loca) = unpack_glyphs(&tables[at].1, glyph_count)?;
        tables[at].1 = glyf;
        tables.push((*b"loca", loca));
        let head = tables.iter_mut().find(|(tag, _)| tag == b"head")?;
        // Long glyph offsets.
        head.1.get_mut(50..52)?.copy_from_slice(&[0, 1]);
    }
    tables.sort();
    let mut font = packed.get(..4)?.to_vec();
    let search = 16usize << tables.len().checked_ilog2()?;
    for value in [
        tables.len(),
        search,
        (search / 16).ilog2() as usize,
        16 * tables.len() - search,
    ] {
        font.extend((value as u16).to_be_bytes());
    }
    let mut offset = 12 + 16 * tables.len();
    for (tag, table) in &tables {
        font.extend(tag);
        for value in [checksum(table), offset as u32, table.len() as u32] {
            font.extend(value.to_be_bytes());
        }
        offset += table.len().next_multiple_of(4);
    }
    for (_, table) in &tables {
        font.extend(table);
        font.resize(font.len().next_multiple_of(4), 0);
    }
    Some(font)
}

fn checksum(table: &[u8]) -> u32 {
    table.chunks(4).fold(0, |sum: u32, chunk| {
        let mut word = [0; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

/// The `glyf` table and its `loca`, with long offsets.
fn unpack_glyphs(packed: &[u8], count: u16) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut input = Input { bytes: packed };
    let (mut glyf, mut loca) = (Vec::new(), vec![0; 4]);
    for _ in 0..count {
        unpack_glyph(&mut input, &mut glyf)?;
        glyf.resize(glyf.len().next_multiple_of(4), 0);
        loca.extend((glyf.len() as u32).to_be_bytes());
    }
    Some((glyf, loca))
}

fn unpack_glyph(input: &mut Input, glyf: &mut Vec<u8>) -> Option<()> {
    const BOX_IS_STATED: i16 = 0x7FFF;
    let mut contours = input.short()?;
    if contours < 0 {
        glyf.extend(contours.to_be_bytes());
        glyf.extend(input.take(8)?);
        return unpack_components(input, glyf);
    }
    let mut bounds = None;
    if contours == BOX_IS_STATED {
        contours = input.short()?;
        bounds = Some(input.take(8)?);
    }
    if contours == 0 {
        return Some(());
    }
    let mut ends: Vec<usize> = Vec::new();
    for _ in 0..contours {
        let points = input.packed_short()?;
        ends.push(ends.last().map_or(points, |end| end + points));
    }
    let flags = input.take(ends.last()? + 1)?;
    let mut points: Vec<(i16, i16)> = Vec::with_capacity(flags.len());
    let mut at = (0i16, 0i16);
    for flag in flags {
        let (x, y) = read_step(input, usize::from(flag & 0x7F))?;
        at = (at.0.wrapping_add(x), at.1.wrapping_add(y));
        points.push(at);
    }
    // How much hinting the other blocks hold for the glyph.
    input.packed_short()?;
    input.packed_short()?;

    glyf.extend(contours.to_be_bytes());
    match bounds {
        Some(bounds) => glyf.extend(bounds),
        None => {
            let xs = points.iter().map(|point| point.0);
            let ys = points.iter().map(|point| point.1);
            for value in [xs.clone().min()?, ys.clone().min()?, xs.max()?, ys.max()?] {
                glyf.extend(value.to_be_bytes());
            }
        }
    }
    for end in ends {
        glyf.extend(u16::try_from(end).ok()?.to_be_bytes());
    }
    glyf.extend([0, 0]);
    // The high bit marks a control point here, the low bit a point on the curve
    // there. Steps are written in full.
    glyf.extend(flags.iter().map(|flag| u8::from(flag & 0x80 == 0)));
    for axis in [|point: &(i16, i16)| point.0, |point: &(i16, i16)| point.1] {
        let mut last = 0i16;
        for value in points.iter().map(axis) {
            glyf.extend(value.wrapping_sub(last).to_be_bytes());
            last = value;
        }
    }
    Some(())
}

/// The step from one point to the next. `code` says how many bytes hold it and
/// what to add; an odd code goes right and an odd half of it goes up.
fn read_step(input: &mut Input, code: usize) -> Option<(i16, i16)> {
    let up = code >> 1;
    let (x, y, up) = match code {
        0..10 => (0, ((code & 14) << 7) + input.byte()?, code),
        10..20 => ((((code - 10) & 14) << 7) + input.byte()?, 0, code),
        20..84 => {
            let (base, byte) = (code - 20, input.byte()?);
            (
                1 + (base & 0x30) + (byte >> 4),
                1 + ((base & 0x0C) << 2) + (byte & 0x0F),
                up,
            )
        }
        84..120 => {
            let base = code - 84;
            (
                1 + ((base / 12) << 8) + input.byte()?,
                1 + (((base % 12) >> 2) << 8) + input.byte()?,
                up,
            )
        }
        120..124 => {
            let (first, second, third) = (input.byte()?, input.byte()?, input.byte()?);
            (first << 4 | second >> 4, (second & 0x0F) << 8 | third, up)
        }
        _ => (
            input.byte()? << 8 | input.byte()?,
            input.byte()? << 8 | input.byte()?,
            up,
        ),
    };
    let signed = |value: usize, positive: usize| {
        let value = value as u16 as i16;
        if positive & 1 == 1 {
            value
        } else {
            value.wrapping_neg()
        }
    };
    Some((signed(x, code), signed(y, up)))
}

/// The parts of a composite glyph, which are stored as they are.
fn unpack_components(input: &mut Input, glyf: &mut Vec<u8>) -> Option<()> {
    const WORD_ARGUMENTS: u16 = 0x1;
    const SCALE: u16 = 0x8;
    const MORE_COMPONENTS: u16 = 0x20;
    const TWO_SCALES: u16 = 0x40;
    const MATRIX: u16 = 0x80;
    const INSTRUCTIONS: u16 = 0x100;
    let mut has_instructions = false;
    loop {
        let flags = input.short()? as u16;
        has_instructions |= flags & INSTRUCTIONS != 0;
        let mut len = if flags & WORD_ARGUMENTS != 0 { 6 } else { 4 };
        len += match flags {
            _ if flags & SCALE != 0 => 2,
            _ if flags & TWO_SCALES != 0 => 4,
            _ if flags & MATRIX != 0 => 8,
            _ => 0,
        };
        glyf.extend((flags & !INSTRUCTIONS).to_be_bytes());
        glyf.extend(input.take(len)?);
        if flags & MORE_COMPONENTS == 0 {
            break;
        }
    }
    if has_instructions {
        input.packed_short()?;
        input.packed_short()?;
    }
    Some(())
}
