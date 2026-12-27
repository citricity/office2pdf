//! What Office makes of the printer's colours in a photograph.
//!
//! PowerPoint, Word and Excel turn a CMYK photograph into RGB as they print
//! it, always by the same profile, whatever the photograph's own. Here it
//! stays as it is stored, beside a profile that gives those colours: a viewer
//! would otherwise mix them by one of its own.

use std::sync::LazyLock;

/// PowerPoint's red, green and blue for nine steps of each ink, 0 to 100 %:
/// cyan changes slowest, black fastest. Read from its PDF of such a chart.
const GRID: &[u8; 9 * 9 * 9 * 9 * 3] = include_bytes!("cmyk_grid.bin");

/// What Office makes of four inks, 0 to 255 each: the grid's colours, mixed
/// by how near they are.
pub(super) fn office_color(inks: [u8; 4]) -> [u8; 3] {
    // Eight steps of 255 to each ink.
    let steps = inks.map(|ink| u32::from(ink) * 8);
    let mut sum = [0.0_f32; 3];
    for corner in 0..16_usize {
        let (mut share, mut at) = (1.0_f32, 0);
        for (ink, step) in steps.iter().enumerate() {
            let is_next = corner >> ink & 1 == 1;
            let past = (step % 255) as f32 / 255.0;
            share *= if is_next { past } else { 1.0 - past };
            at = at * 9 + (step / 255) as usize + usize::from(is_next);
        }
        // Nothing lies past the last step.
        if share > 0.0 {
            for (sum, value) in sum.iter_mut().zip(&GRID[at * 3..at * 3 + 3]) {
                *sum += share * f32::from(*value);
            }
        }
    }
    sum.map(|value| value.round() as u8)
}

/// An input profile from CMYK to Lab, of the one table.
pub(super) fn office_profile() -> &'static [u8] {
    static PROFILE: LazyLock<Vec<u8>> = LazyLock::new(build);
    &PROFILE
}

fn build() -> Vec<u8> {
    const HEADER: usize = 128;
    let text = b"office2pdf CMYK";
    let mut description = b"desc\0\0\0\0".to_vec();
    description.extend((text.len() as u32 + 1).to_be_bytes());
    description.extend(text);
    // The end of the name, then no name in Unicode nor for a Macintosh.
    description.extend([0; 1 + 8 + 3 + 67]);
    let copyright = b"text\0\0\0\0Public domain\0".to_vec();
    let mut white = b"XYZ \0\0\0\0".to_vec();
    white.extend(D50_FIXED.iter().flat_map(|value| value.to_be_bytes()));

    let tags = [
        (b"desc", description),
        (b"cprt", copyright),
        (b"wtpt", white),
        (b"A2B0", table()),
    ];
    let mut directory = (tags.len() as u32).to_be_bytes().to_vec();
    let mut bodies: Vec<u8> = Vec::new();
    let start = HEADER + 4 + tags.len() * 12;
    for (name, body) in &tags {
        directory.extend(*name);
        directory.extend(((start + bodies.len()) as u32).to_be_bytes());
        directory.extend((body.len() as u32).to_be_bytes());
        bodies.extend(body);
        bodies.resize(bodies.len().next_multiple_of(4), 0);
    }

    let mut profile = ((start + bodies.len()) as u32).to_be_bytes().to_vec();
    profile.extend([0; 4]);
    profile.extend([2, 0x10, 0, 0]);
    profile.extend(b"scnrCMYKLab ");
    // A date, as the format asks for one.
    for part in [2026u16, 1, 1, 0, 0, 0] {
        profile.extend(part.to_be_bytes());
    }
    profile.extend(b"acsp");
    profile.resize(68, 0);
    profile.extend(D50_FIXED.iter().flat_map(|value| value.to_be_bytes()));
    profile.resize(HEADER, 0);
    profile.extend(directory);
    profile.extend(bodies);
    profile
}

/// The light Lab is told under, in 65536ths.
const D50_FIXED: [u32; 3] = [0xF6D6, 0x1_0000, 0xD32D];

/// `lut16Type`: the grid between straight curves.
fn table() -> Vec<u8> {
    const INPUTS: u8 = 4;
    const OUTPUTS: u8 = 3;
    let mut table = b"mft2\0\0\0\0".to_vec();
    table.extend([INPUTS, OUTPUTS, 9, 0]);
    for index in 0..9 {
        let one: u32 = if index % 4 == 0 { 0x1_0000 } else { 0 };
        table.extend(one.to_be_bytes());
    }
    // Two entries to every curve.
    table.extend([0, 2, 0, 2]);
    table.extend([0u8, 0, 0xFF, 0xFF].repeat(INPUTS.into()));
    for color in GRID.as_chunks::<3>().0 {
        let [lightness, a, b] = lab(*color);
        for value in [lightness * 652.8, (a + 128.0) * 256.0, (b + 128.0) * 256.0] {
            table.extend((value.round() as u16).to_be_bytes());
        }
    }
    table.extend([0u8, 0, 0xFF, 0xFF].repeat(OUTPUTS.into()));
    table
}

/// An sRGB colour in Lab under D50.
fn lab(color: [u8; 3]) -> [f64; 3] {
    let [red, green, blue] = color.map(|value| {
        let value = f64::from(value) / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    });
    let sum = |of: [f64; 3], white: f64| {
        let share = (of[0] * red + of[1] * green + of[2] * blue) / white;
        if share > 216.0 / 24389.0 {
            share.cbrt()
        } else {
            (24389.0 / 27.0 * share + 16.0) / 116.0
        }
    };
    let x = sum([0.436_074_7, 0.385_064_9, 0.143_080_4], 0.964_22);
    let y = sum([0.222_504_5, 0.716_878_6, 0.060_616_9], 1.0);
    let z = sum([0.013_932_2, 0.097_104_5, 0.714_173_3], 0.825_21);
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_holds_what_it_says() {
        let profile = office_profile();
        let word = |at: usize| u32::from_be_bytes(profile[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(word(0), profile.len());
        assert_eq!(&profile[12..24], b"scnrCMYKLab ");
        assert_eq!(&profile[36..40], b"acsp");
        for tag in 0..word(128) {
            let (at, length) = (word(136 + tag * 12), word(140 + tag * 12));
            assert!(at % 4 == 0 && at + length <= profile.len());
        }
        assert_eq!(table().len(), 52 + 4 * 4 + 9 * 9 * 9 * 9 * 6 + 3 * 4);
    }

    #[test]
    fn inks_between_the_steps_are_mixed() {
        assert_eq!(office_color([0; 4]), GRID[..3]);
        assert_eq!(office_color([0, 0, 0, 255]), GRID[24..27]);
        assert_eq!(office_color([255; 4]), GRID[GRID.len() - 3..]);
        let half = office_color([0, 0, 0, 16]);
        assert!(half[0] < GRID[0] && half[0] > GRID[3], "{half:?}");
    }

    #[test]
    fn white_and_black_are_powerpoints() {
        assert_eq!(GRID[..3], [255, 255, 253]);
        assert_eq!(GRID[8 * 3..9 * 3], [23, 23, 23]);
        let [lightness, a, b] = lab([255; 3]);
        assert!((lightness - 100.0).abs() < 0.01 && a.abs() < 0.02 && b.abs() < 0.02);
        assert!((lab([0; 3])[0]).abs() < 1e-9);
    }
}
