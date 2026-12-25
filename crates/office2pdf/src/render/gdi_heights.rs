//! The heights GDI gives a font at each whole size.
//!
//! GDI does not round a font's ascent and descent: it looks them up in the
//! font's `VDMX` table, which holds what its hinted glyphs reach. The stand-ins
//! for the Windows fonts have no such table, so the usual ones' are here.

use super::font_subst::family_candidates;

/// The largest ascent and descent at one size, in pixels to the em.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Height {
    pub(crate) size: u16,
    pub(crate) ascent: i16,
    pub(crate) descent: i16,
}

const SIZES: std::ops::RangeInclusive<u16> = 8..=255;
const FAMILIES: [&str; 5] = [
    "Arial",
    "Times New Roman",
    "Courier New",
    "Verdana",
    "Tahoma",
];
/// For each family, regular then bold, and each size: how far the ascent goes
/// past the size, and the descent.
const KNOWN: &[u8] = include_bytes!("gdi_heights.bin");

/// The `VDMX` heights of `face` for square pixels, by size, or those of the
/// Windows font of the same use as `family`.
pub(super) fn heights(face: &ttf_parser::Face, family: &str, bold: bool) -> Vec<Height> {
    let table = face
        .raw_face()
        .table(ttf_parser::Tag::from_bytes(b"VDMX"))
        .and_then(read_table)
        .filter(|heights| !heights.is_empty());
    table
        .or_else(|| {
            (family_candidates(family).iter()).find_map(|name| known_heights(name.as_ref(), bold))
        })
        .unwrap_or_default()
}

fn known_heights(family: &str, bold: bool) -> Option<Vec<Height>> {
    let index = (FAMILIES.iter()).position(|known| known.eq_ignore_ascii_case(family))?;
    let faces = KNOWN.chunks(SIZES.len() * 2);
    let own = faces.into_iter().nth(index * 2 + usize::from(bold))?;
    Some(
        SIZES
            .zip(own.as_chunks::<2>().0)
            .map(|(size, [over, descent])| Height {
                size,
                ascent: size as i16 + i16::from(*over as i8),
                descent: i16::from(*descent),
            })
            .collect(),
    )
}

fn read_table(table: &[u8]) -> Option<Vec<Height>> {
    let word = |at: usize| Some(u16::from_be_bytes([*table.get(at)?, *table.get(at + 1)?]));
    let ratios = usize::from(word(4)?);
    let group = (0..ratios).find(|index| {
        // The aspect ratio: one of width, and a range of heights.
        let ratio = table.get(6 + index * 4 + 1..6 + index * 4 + 4);
        match ratio {
            Some(&[across, least, most]) => across == 0 || (across == 1 && least <= 1 && most >= 1),
            _ => false,
        }
    })?;
    let group = usize::from(word(6 + ratios * 4 + group * 2)?);
    let count = usize::from(word(group)?);
    let mut heights: Vec<Height> = (0..count)
        .map_while(|index| {
            let at = group + 4 + index * 6;
            Some(Height {
                size: word(at)?,
                ascent: word(at + 2)? as i16,
                descent: (word(at + 4)? as i16).saturating_neg(),
            })
        })
        .collect();
    // A damaged table holds sizes and heights of nothing.
    heights.retain(|height| height.size > 0 && height.ascent.saturating_add(height.descent) > 0);
    heights.sort_by_key(|height| height.size);
    (!heights.is_empty()).then_some(heights)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_known_fonts_have_their_heights() {
        assert_eq!(KNOWN.len(), FAMILIES.len() * 2 * SIZES.len() * 2);
        let at = |family: &str, bold: bool, size: usize| {
            let height = known_heights(family, bold).unwrap()[size - 8];
            assert_eq!(usize::from(height.size), size);
            (height.ascent, height.descent)
        };
        assert_eq!(at("Arial", false, 20), (19, 4));
        assert_eq!(at("arial", true, 20), (19, 5));
        assert_eq!(at("Times New Roman", false, 33), (29, 8));
        assert_eq!(at("Tahoma", false, 100), (103, 21));
        assert!(known_heights("Calibri", false).is_none());
    }

    #[test]
    fn a_vdmx_table_is_read_for_square_pixels() {
        let word = |value: i16| value.to_be_bytes();
        let mut table = [word(0), word(2), word(2)].concat();
        table.extend([1, 2, 1, 1, 1, 1, 1, 1]);
        table.extend([word(18), word(28)].concat());
        table.extend([word(1), [8, 8], word(8), word(1), word(-1)].concat());
        let own = [word(2), [8, 9], word(8), word(7), word(-2)].concat();
        table.extend(own);
        table.extend([word(9), word(9), word(-2)].concat());
        let height = |size, ascent, descent| Height {
            size,
            ascent,
            descent,
        };
        let expected = vec![height(8, 7, 2), height(9, 9, 2)];
        assert_eq!(read_table(&table), Some(expected.clone()));
        // Cut short, it gives what it has.
        assert_eq!(
            read_table(&table[..table.len() - 1]),
            Some(expected[..1].to_vec())
        );
        assert_eq!(read_table(&table[..20]), None);
        // Rows of no size or no height are passed over.
        let last = table.len() - 6;
        for damaged in [[0, 9, -2], [9, 0, 0], [9, 2, 2], [9, -5, 1]] {
            table[last..].copy_from_slice(&damaged.map(i16::to_be_bytes).concat());
            assert_eq!(read_table(&table), Some(expected[..1].to_vec()));
        }
    }
}
