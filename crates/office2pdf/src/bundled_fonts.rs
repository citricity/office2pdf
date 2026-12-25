//! Reproducible fallback faces shipped with the converter.

use std::sync::OnceLock;

use typst::text::Font;

pub(crate) const NOTO_SERIF_FAMILY: &str = "Noto Serif";
pub(crate) const NOTO_SANS_FAMILY: &str = "Noto Sans";
pub(crate) const SELAWIK_FAMILY: &str = "Selawik";

const NOTO_SERIF_REGULAR_BYTES: &[u8] = include_bytes!("../fonts/NotoSerif-Regular.ttf");
const NOTO_SERIF_BOLD_BYTES: &[u8] = include_bytes!("../fonts/NotoSerif-Bold.ttf");
const NOTO_SANS_REGULAR_BYTES: &[u8] = include_bytes!("../fonts/NotoSans-Regular.ttf");
const SELAWIK_REGULAR_BYTES: &[u8] = include_bytes!("../fonts/Selawik-Regular.ttf");
const SELAWIK_BOLD_BYTES: &[u8] = include_bytes!("../fonts/Selawik-Bold.ttf");

static NOTO_SERIF_FONTS: OnceLock<Vec<Font>> = OnceLock::new();
static NOTO_SANS_FONTS: OnceLock<Vec<Font>> = OnceLock::new();
static SELAWIK_FONTS: OnceLock<Vec<Font>> = OnceLock::new();

/// Noto Serif 2.015 Regular and Bold, parsed once for deterministic Office
/// poster fallbacks on native and WASM builds (issue #1458).
pub(crate) fn noto_serif_fonts() -> &'static [Font] {
    NOTO_SERIF_FONTS.get_or_init(|| {
        let fonts = crate::render::pdf::load_fonts_from_bytes([
            NOTO_SERIF_REGULAR_BYTES,
            NOTO_SERIF_BOLD_BYTES,
        ]);
        assert_eq!(
            fonts.len(),
            2,
            "the bundled Noto Serif assets must contain two usable faces"
        );
        fonts
    })
}

/// Noto Sans 2.015 Regular, parsed once for deterministic unembedded Aptos
/// fallback on native and WASM builds (issue #1463).
pub(crate) fn noto_sans_fonts() -> &'static [Font] {
    NOTO_SANS_FONTS.get_or_init(|| {
        let fonts = crate::render::pdf::load_fonts_from_bytes([NOTO_SANS_REGULAR_BYTES]);
        assert_eq!(
            fonts.len(),
            1,
            "the bundled Noto Sans asset must contain one usable face"
        );
        fonts
    })
}

/// Selawik 1.01 Regular and Bold, Microsoft's OFL Segoe UI fallbacks, parsed
/// once for deterministic native and WASM fallback (issue #1472). The regular
/// face shares tested Basic Latin advances, but not source line metrics (#1603).
pub(crate) fn selawik_fonts() -> &'static [Font] {
    SELAWIK_FONTS.get_or_init(|| {
        let fonts =
            crate::render::pdf::load_fonts_from_bytes([SELAWIK_REGULAR_BYTES, SELAWIK_BOLD_BYTES]);
        assert_eq!(
            fonts.len(),
            2,
            "the bundled Selawik assets must contain two usable faces"
        );
        fonts
    })
}

/// The face of the bundled stand-in family `family` nearest to `variant`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn office_stand_in_face(
    family: &str,
    variant: typst::text::FontVariant,
) -> Option<Font> {
    let faces: Vec<&Font> = OFFICE_STAND_INS
        .iter()
        .chain(&SLIDE_STAND_INS)
        .filter(|stand_in| stand_in.family.eq_ignore_ascii_case(family))
        .flat_map(|stand_in| stand_in.fonts())
        .collect();
    let book = typst::text::FontBook::from_fonts(faces.iter().copied());
    let index = book.select(&family.to_lowercase(), variant)?;
    faces.get(index).map(|face| (*face).clone())
}

/// A free family that stands in for one Office family on a host without it.
///
/// Each was kept because it lands Windows Excel's sheets closer to Excel's own
/// PDFs than the faces the chain reached before; see `fonts/README.md`. Its name
/// is its own: a face loaded for one conversion leads the host's, so one named
/// `DejaVu Sans` would also lead for every other family whose chain lists that.
pub(crate) struct OfficeStandIn {
    /// The Office family it stands in for, as a font lookup spells it.
    pub(crate) requested: &'static str,
    /// The bundled family's own name, which leads the Office family's chain.
    pub(crate) family: &'static str,
    /// The regular and the bold face, or the only one.
    faces: &'static [&'static [u8]],
    parsed: OnceLock<Vec<Font>>,
}

impl OfficeStandIn {
    const fn new(
        requested: &'static str,
        family: &'static str,
        faces: &'static [&'static [u8]],
    ) -> Self {
        Self {
            requested,
            family,
            faces,
            parsed: OnceLock::new(),
        }
    }

    /// The family's faces, parsed once.
    pub(crate) fn fonts(&self) -> &[Font] {
        self.parsed
            .get_or_init(|| crate::render::pdf::load_fonts_from_bytes(self.faces.iter().copied()))
    }
}

/// More of them, for slides alone: the ones a sheet or a letter takes are
/// left as they are until they are measured there.
pub(crate) static SLIDE_STAND_INS: [OfficeStandIn; 28] = [
    OfficeStandIn::new(
        "cambria",
        "Sarbria",
        &[
            include_bytes!("../fonts/Sarbria-Regular.ttf"),
            include_bytes!("../fonts/Sarbria-Bold.ttf"),
            include_bytes!("../fonts/Sarbria-Italic.ttf"),
            include_bytes!("../fonts/Sarbria-BoldItalic.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "consolas",
        "Sarsolas",
        &[
            include_bytes!("../fonts/Sarsolas-Regular.ttf"),
            include_bytes!("../fonts/Sarsolas-Bold.ttf"),
        ],
    ),
    // The Hebrew letters of three fonts whose Latin ones have stand-ins.
    OfficeStandIn::new(
        "arial",
        "Sarvrit",
        &[
            include_bytes!("../fonts/Sarvrit-Regular.ttf"),
            include_bytes!("../fonts/Sarvrit-Bold.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "calibri",
        "Sarvrit Text",
        &[
            include_bytes!("../fonts/SarvritText-Regular.ttf"),
            include_bytes!("../fonts/SarvritText-Bold.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "times new roman",
        "Sarvrit Serif",
        &[
            include_bytes!("../fonts/SarvritSerif-Regular.ttf"),
            include_bytes!("../fonts/SarvritSerif-Bold.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "calibri light",
        "Sarlite",
        &[include_bytes!("../fonts/Sarlite-Regular.ttf")],
    ),
    OfficeStandIn::new(
        "garamond",
        "Sarmond",
        &[
            include_bytes!("../fonts/Sarmond-Regular.ttf"),
            include_bytes!("../fonts/Sarmond-Bold.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "franklin gothic medium",
        "Sarklin",
        &[include_bytes!("../fonts/Sarklin-Regular.ttf")],
    ),
    OfficeStandIn::new(
        "lucida sans unicode",
        "Sarcida",
        &[include_bytes!("../fonts/Sarcida-Regular.ttf")],
    ),
    OfficeStandIn::new(
        "georgia",
        "Sarorgia",
        &[
            include_bytes!("../fonts/Sarorgia-Regular.ttf"),
            include_bytes!("../fonts/Sarorgia-Bold.ttf"),
            include_bytes!("../fonts/Sarorgia-Italic.ttf"),
            include_bytes!("../fonts/Sarorgia-BoldItalic.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "arial narrow",
        "Sarrow",
        &[
            include_bytes!("../fonts/Sarrow-Regular.ttf"),
            include_bytes!("../fonts/Sarrow-Bold.ttf"),
            include_bytes!("../fonts/Sarrow-Italic.ttf"),
            include_bytes!("../fonts/Sarrow-BoldItalic.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "book antiqua",
        "Sarqua",
        &[
            include_bytes!("../fonts/Sarqua-Regular.ttf"),
            include_bytes!("../fonts/Sarqua-Bold.ttf"),
            include_bytes!("../fonts/Sarqua-Italic.ttf"),
            include_bytes!("../fonts/Sarqua-BoldItalic.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "palatino linotype",
        "Sarlatino",
        &[
            include_bytes!("../fonts/Sarlatino-Regular.ttf"),
            include_bytes!("../fonts/Sarlatino-Bold.ttf"),
            include_bytes!("../fonts/Sarlatino-Italic.ttf"),
            include_bytes!("../fonts/Sarlatino-BoldItalic.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "bookman old style",
        "Sarokman",
        &[
            include_bytes!("../fonts/Sarokman-Regular.ttf"),
            include_bytes!("../fonts/Sarokman-Bold.ttf"),
            include_bytes!("../fonts/Sarokman-Italic.ttf"),
            include_bytes!("../fonts/Sarokman-BoldItalic.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "constantia",
        "Sarstantia",
        &[
            include_bytes!("../fonts/Sarstantia-Regular.ttf"),
            include_bytes!("../fonts/Sarstantia-Bold.ttf"),
            include_bytes!("../fonts/Sarstantia-Italic.ttf"),
            include_bytes!("../fonts/Sarstantia-BoldItalic.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "candara",
        "Sarndara",
        &[
            include_bytes!("../fonts/Sarndara-Regular.ttf"),
            include_bytes!("../fonts/Sarndara-Bold.ttf"),
            include_bytes!("../fonts/Sarndara-Italic.ttf"),
            include_bytes!("../fonts/Sarndara-BoldItalic.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "corbel",
        "Sarbel",
        &[
            include_bytes!("../fonts/Sarbel-Regular.ttf"),
            include_bytes!("../fonts/Sarbel-Bold.ttf"),
            include_bytes!("../fonts/Sarbel-Italic.ttf"),
            include_bytes!("../fonts/Sarbel-BoldItalic.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "segoe ui",
        "Sargoe",
        &[
            include_bytes!("../fonts/Sargoe-Regular.ttf"),
            include_bytes!("../fonts/Sargoe-Bold.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "century",
        "Sarentury",
        &[include_bytes!("../fonts/Sarentury-Regular.ttf")],
    ),
    OfficeStandIn::new(
        "microsoft sans serif",
        "Sarsans",
        &[include_bytes!("../fonts/Sarsans-Regular.ttf")],
    ),
    OfficeStandIn::new(
        "impact",
        "Sarpact",
        &[include_bytes!("../fonts/Sarpact-Regular.ttf")],
    ),
    OfficeStandIn::new(
        "haettenschweiler",
        "Sarschweiler",
        &[include_bytes!("../fonts/Sarschweiler-Regular.ttf")],
    ),
    OfficeStandIn::new(
        "cambria math",
        "Sarbria Math",
        &[include_bytes!("../fonts/SarbriaMath-Regular.ttf")],
    ),
    // Filed as `Selawik` at weight 300, beside the regular and the bold.
    OfficeStandIn::new(
        "segoe ui light",
        "Selawik",
        &[include_bytes!("../fonts/Selawik-Light.ttf")],
    ),
    OfficeStandIn::new(
        "segoe ui semilight",
        "Selawik",
        &[include_bytes!("../fonts/Selawik-Light.ttf")],
    ),
    OfficeStandIn::new(
        "segoe ui semibold",
        "Selawik",
        &[include_bytes!("../fonts/Selawik-Semibold.ttf")],
    ),
    OfficeStandIn::new(
        "symbol",
        "Wine Symbol",
        &[include_bytes!("../fonts/WineSymbol.ttf")],
    ),
    OfficeStandIn::new(
        "wingdings",
        "Wine Wingdings",
        &[include_bytes!("../fonts/WineWingdings.ttf")],
    ),
];

pub(crate) static OFFICE_STAND_INS: [OfficeStandIn; 8] = [
    OfficeStandIn::new(
        "tahoma",
        "Wine Tahoma",
        &[
            include_bytes!("../fonts/WineTahoma.ttf"),
            include_bytes!("../fonts/WineTahoma-Bold.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "verdana",
        "DejaVu Sans Office",
        &[
            include_bytes!("../fonts/DejaVuSansOffice.ttf"),
            include_bytes!("../fonts/DejaVuSansOffice-Bold.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "comic sans ms",
        "Comic Relief",
        &[
            include_bytes!("../fonts/ComicRelief-Regular.ttf"),
            include_bytes!("../fonts/ComicRelief-Bold.ttf"),
        ],
    ),
    // Sartos Narrow, which Typst's book files as `Sartos` at a condensed
    // stretch. No host has a family called `Aptos Narrow` either, for the same
    // reason, and a host's own copy is not painted (issue #1463), so this one
    // loads wherever the family is asked for. A copy the caller or the
    // document supplies still leads the chain. The same goes for Aptos.
    OfficeStandIn::new(
        "aptos narrow",
        "Sartos",
        &[
            include_bytes!("../fonts/SartosNarrow-Regular.ttf"),
            include_bytes!("../fonts/SartosNarrow-Bold.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "aptos",
        "Sartos",
        &[
            include_bytes!("../fonts/Sartos-Regular.ttf"),
            include_bytes!("../fonts/Sartos-Bold.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "trebuchet ms",
        "Sarchet",
        &[
            include_bytes!("../fonts/Sarchet-Regular.ttf"),
            include_bytes!("../fonts/Sarchet-Bold.ttf"),
        ],
    ),
    OfficeStandIn::new(
        "century gothic",
        "Sartury Emo",
        &[
            include_bytes!("../fonts/SarturyEmo-Regular.ttf"),
            include_bytes!("../fonts/SarturyEmo-Bold.ttf"),
        ],
    ),
    // Filed as `Sarero` at weight 900, as Arial Black is filed under `Arial`.
    OfficeStandIn::new(
        "arial black",
        "Sarero",
        &[include_bytes!("../fonts/SareroBlack-Regular.ttf")],
    ),
];

#[cfg(all(feature = "wasm-cjk-font", any(target_arch = "wasm32", test)))]
pub(crate) const CJK_LAST_RESORT_FAMILY: &str = "Noto Sans CJK SC";

#[cfg(all(feature = "wasm-cjk-font", any(target_arch = "wasm32", test)))]
const CJK_FONT_BYTES: &[u8] = include_bytes!("../fonts/NotoSansCJKsc-GB2312.otf");

#[cfg(all(feature = "wasm-cjk-font", any(target_arch = "wasm32", test)))]
static CJK_FONTS: OnceLock<Vec<Font>> = OnceLock::new();

/// Parsed bundled faces, cached because the 3.3 MiB subset is immutable.
#[cfg(all(feature = "wasm-cjk-font", any(target_arch = "wasm32", test)))]
pub(crate) fn cjk_fonts() -> &'static [Font] {
    CJK_FONTS.get_or_init(|| {
        let fonts = crate::render::pdf::load_fonts_from_bytes([CJK_FONT_BYTES]);
        assert!(
            !fonts.is_empty(),
            "the bundled CJK asset must contain a usable font face"
        );
        fonts
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAHOMA_ADVANCES: [[u16; 5]; 2] =
        [[1075, 1078, 1578, 1118, 640], [1226, 1216, 1829, 1304, 600]];
    const COMIC_SANS_ADVANCES: [[u16; 5]; 2] =
        [[1048, 1122, 1808, 1250, 612], [1138, 1145, 1808, 1250, 888]];

    #[test]
    fn bundled_noto_serif_has_regular_and_bold_faces() {
        let fonts = noto_serif_fonts();
        assert_eq!(fonts.len(), 2);
        assert!(
            fonts
                .iter()
                .all(|font| font.info().family == NOTO_SERIF_FAMILY)
        );

        let mut weights: Vec<u16> = fonts
            .iter()
            .map(|font| font.info().variant.weight.to_number())
            .collect();
        weights.sort_unstable();
        assert_eq!(weights, vec![400, 700]);

        for character in ['A', 'É', 'Ω', 'Ж'] {
            assert!(
                fonts
                    .iter()
                    .all(|font| font.info().coverage.contains(character as u32)),
                "both bundled Noto Serif faces should cover {character:?}"
            );
        }
    }

    #[test]
    fn bundled_noto_serif_assets_stay_within_the_documented_size_envelope() {
        for bytes in [NOTO_SERIF_REGULAR_BYTES, NOTO_SERIF_BOLD_BYTES] {
            assert!(bytes.len() >= 450_000);
            assert!(bytes.len() <= 500_000);
        }
    }

    #[test]
    fn bundled_noto_sans_has_the_reference_regular_face() {
        let fonts = noto_sans_fonts();
        assert_eq!(fonts.len(), 1);
        let info = fonts[0].info();
        assert_eq!(info.family, NOTO_SANS_FAMILY);
        assert_eq!(info.variant.weight.to_number(), 400);

        for character in ['A', 'É', 'Ω', 'Ж'] {
            assert!(
                info.coverage.contains(character as u32),
                "the bundled Noto Sans face should cover {character:?}"
            );
        }
    }

    #[test]
    fn bundled_noto_sans_asset_stays_within_the_documented_size_envelope() {
        assert!(NOTO_SANS_REGULAR_BYTES.len() >= 400_000);
        assert!(NOTO_SANS_REGULAR_BYTES.len() <= 450_000);
    }

    #[test]
    fn every_office_stand_in_has_its_faces_and_leads_its_chain() {
        for stand_in in &OFFICE_STAND_INS {
            let fonts = stand_in.fonts();
            let mut weights: Vec<u16> = fonts
                .iter()
                .map(|font| font.info().variant.weight.to_number())
                .collect();
            weights.sort_unstable();
            // Arial Black is one face, and has no bold.
            let expected: &[u16] = if stand_in.requested == "arial black" {
                &[900]
            } else {
                &[400, 700]
            };
            assert_eq!(weights, expected, "{}", stand_in.family);
            for font in fonts {
                assert_eq!(font.info().family, stand_in.family);
                for character in ['A', 'z', '0', 'É', '€'] {
                    assert!(font.info().coverage.contains(character as u32));
                }
            }
            assert_eq!(
                crate::render::font_subst::substitutes(stand_in.requested)
                    .and_then(|families| families.first()),
                Some(&stand_in.family),
            );
        }
    }

    #[test]
    fn every_slide_stand_in_has_the_faces_it_names() {
        for (family, weights) in [
            ("Sarlite", &[400][..]),
            ("Sarmond", &[400, 700]),
            ("Sarklin", &[400]),
            ("Sarcida", &[400]),
            ("Sarorgia", &[400, 700, 400, 700]),
            ("Sarrow", &[400, 700, 400, 700]),
            ("Sarqua", &[400, 700, 400, 700]),
            ("Sarlatino", &[400, 700, 400, 700]),
            ("Sarokman", &[400, 700, 400, 700]),
            ("Sarstantia", &[400, 700, 400, 700]),
            ("Sarndara", &[400, 700, 400, 700]),
            ("Sarbel", &[400, 700, 400, 700]),
            ("Sargoe", &[400, 700]),
            ("Sarentury", &[400]),
            ("Sarsans", &[400]),
            ("Sarpact", &[400]),
            ("Sarschweiler", &[400]),
            ("Selawik", &[300]),
            ("Selawik", &[600]),
            ("Sarbria", &[400, 700, 400, 700]),
            ("Sarsolas", &[400, 700]),
            ("Sarvrit", &[400, 700]),
            ("Sarvrit Text", &[400, 700]),
            ("Sarvrit Serif", &[400, 700]),
            ("Sarbria Math", &[400]),
            ("Wine Symbol", &[400]),
            ("Wine Wingdings", &[400]),
        ] {
            let found: Vec<Vec<u16>> = SLIDE_STAND_INS
                .iter()
                .filter(|stand_in| stand_in.family == family)
                .map(|stand_in| {
                    let fonts = stand_in.fonts().iter();
                    fonts
                        .inspect(|font| assert_eq!(font.info().family, family))
                        .map(|font| font.info().variant.weight.to_number())
                        .collect()
                })
                .collect();
            assert!(found.contains(&weights.to_vec()), "{family}: {found:?}");
        }
    }

    /// The widths decide where a sheet's text wraps, spills and is cut, so the
    /// two metric twins must keep the originals' advances, to the unit their
    /// rounding leaves (2048 units per em, read from the Office faces).
    #[test]
    fn the_metric_twins_keep_the_originals_advances() {
        for (requested, expected) in [
            ("tahoma", TAHOMA_ADVANCES),
            ("comic sans ms", COMIC_SANS_ADVANCES),
        ] {
            let stand_in = OFFICE_STAND_INS
                .iter()
                .find(|stand_in| stand_in.requested == requested)
                .expect("a bundled stand-in");
            for (font, expected) in stand_in.fonts().iter().zip(expected) {
                let instance = crate::render::pdf::measured_instance(font);
                let ttf = instance.ttf();
                let advances = ['a', 'e', 'M', '0', ' '].map(|character| {
                    let glyph = ttf.glyph_index(character).expect("a glyph");
                    let units = ttf.glyph_hor_advance(glyph).expect("an advance");
                    (f64::from(units) * 2048.0 / f64::from(ttf.units_per_em())).round() as u16
                });
                assert!(
                    advances
                        .iter()
                        .zip(expected)
                        .all(|(advance, original)| advance.abs_diff(original) <= 1),
                    "{requested}: {advances:?} against {expected:?}"
                );
            }
        }
    }

    /// Every character the advance tables hold keeps Aptos Narrow's width.
    #[test]
    fn sartos_narrow_has_aptos_narrows_advances() {
        let stand_in = OFFICE_STAND_INS
            .iter()
            .find(|stand_in| stand_in.requested == "aptos narrow")
            .expect("a bundled stand-in");
        for (font, bold) in stand_in.fonts().iter().zip([false, true]) {
            let instance = crate::render::pdf::measured_instance(font);
            let ttf = instance.ttf();
            assert_eq!((ttf.ascender(), ttf.descender()), (1923, -577));
            let mut checked = 0;
            for character in (' '..='\u{FFFF}').filter(|character| !character.is_control()) {
                let (Some(glyph), Some(expected)) = (
                    ttf.glyph_index(character),
                    crate::render::sheet_stand_in_advances::reference_advances_em(
                        "Aptos Narrow",
                        bold,
                        character.encode_utf8(&mut [0; 4]),
                    ),
                ) else {
                    continue;
                };
                let units = ttf.glyph_hor_advance(glyph).expect("an advance");
                assert_eq!(f64::from(units) / 2048.0, expected[0], "{character:?}");
                checked += 1;
            }
            assert_eq!(checked, 743, "every character of the face is checked");
        }
    }

    /// Every character of the made stand-ins keeps the Office font's width.
    #[test]
    fn the_made_stand_ins_have_the_office_fonts_metrics() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scripts/stand_in_targets.json"
        );
        let text = std::fs::read_to_string(path).expect("the numbers they are made from");
        let targets: serde_json::Value = serde_json::from_str(&text).expect("JSON");
        for (requested, styles, characters) in [
            ("aptos", &["aptos-regular", "aptos-bold"][..], 989),
            (
                "trebuchet ms",
                &["trebuchet-ms-regular", "trebuchet-ms-bold"],
                556,
            ),
            (
                "century gothic",
                &["century-gothic-regular", "century-gothic-bold"],
                328,
            ),
            ("arial black", &["arial-black-regular"], 418),
            ("calibri light", &["calibri-light-regular"], 1544),
            ("garamond", &["garamond-regular", "garamond-bold"], 661),
            (
                "franklin gothic medium",
                &["franklin-gothic-medium-regular"],
                491,
            ),
            ("lucida sans unicode", &["lucida-sans-unicode-regular"], 996),
            (
                "cambria",
                &[
                    "cambria-regular",
                    "cambria-bold",
                    "cambria-italic",
                    "cambria-bold-italic",
                ],
                733,
            ),
            (
                "georgia",
                &[
                    "georgia-regular",
                    "georgia-bold",
                    "georgia-italic",
                    "georgia-bold-italic",
                ],
                509,
            ),
            (
                "arial narrow",
                &[
                    "arial-narrow-regular",
                    "arial-narrow-bold",
                    "arial-narrow-italic",
                    "arial-narrow-bold-italic",
                ],
                563,
            ),
            (
                "book antiqua",
                &[
                    "book-antiqua-regular",
                    "book-antiqua-bold",
                    "book-antiqua-italic",
                    "book-antiqua-bold-italic",
                ],
                547,
            ),
            (
                "palatino linotype",
                &[
                    "palatino-linotype-regular",
                    "palatino-linotype-bold",
                    "palatino-linotype-italic",
                    "palatino-linotype-bold-italic",
                ],
                674,
            ),
            (
                "bookman old style",
                &[
                    "bookman-old-style-regular",
                    "bookman-old-style-bold",
                    "bookman-old-style-italic",
                    "bookman-old-style-bold-italic",
                ],
                372,
            ),
            (
                "constantia",
                &[
                    "constantia-regular",
                    "constantia-bold",
                    "constantia-italic",
                    "constantia-bold-italic",
                ],
                454,
            ),
            (
                "candara",
                &[
                    "candara-regular",
                    "candara-bold",
                    "candara-italic",
                    "candara-bold-italic",
                ],
                668,
            ),
            (
                "corbel",
                &[
                    "corbel-regular",
                    "corbel-bold",
                    "corbel-italic",
                    "corbel-bold-italic",
                ],
                650,
            ),
            ("segoe ui", &["segoe-ui-regular", "segoe-ui-bold"], 332),
            ("century", &["century-regular"], 372),
            (
                "microsoft sans serif",
                &["microsoft-sans-serif-regular"],
                726,
            ),
            ("impact", &["impact-regular"], 393),
            ("haettenschweiler", &["haettenschweiler-regular"], 239),
            ("consolas", &["consolas-regular", "consolas-bold"], 746),
            ("arial", &["arial-hebrew-regular", "arial-hebrew-bold"], 58),
            (
                "calibri",
                &["calibri-hebrew-regular", "calibri-hebrew-bold"],
                58,
            ),
            (
                "times new roman",
                &["times-hebrew-regular", "times-hebrew-bold"],
                79,
            ),
        ] {
            let stand_in = OFFICE_STAND_INS
                .iter()
                .chain(&SLIDE_STAND_INS)
                .find(|stand_in| stand_in.requested == requested)
                .expect("a bundled stand-in");
            assert_eq!(stand_in.fonts().len(), styles.len());
            // Some faces have a few more than the least complete one.
            let mut fewest = usize::MAX;
            for (font, style) in stand_in.fonts().iter().zip(styles) {
                let target = &targets[*style];
                let instance = crate::render::pdf::measured_instance(font);
                let ttf = instance.ttf();
                assert_eq!(Some(i64::from(ttf.ascender())), target["ascent"].as_i64());
                assert_eq!(Some(i64::from(ttf.descender())), target["descent"].as_i64());
                let advances = target["advances"].as_array().expect("advances");
                let mut checked = 0;
                for (character, advance) in target["characters"]
                    .as_str()
                    .expect("characters")
                    .chars()
                    .zip(advances)
                {
                    let Some(glyph) = ttf.glyph_index(character) else {
                        continue;
                    };
                    let units = ttf.glyph_hor_advance(glyph).map(u64::from);
                    assert_eq!(units, advance.as_u64(), "{style} {character:?}");
                    checked += 1;
                }
                fewest = fewest.min(checked);
            }
            assert_eq!(fewest, characters, "{requested}");
        }
    }

    #[test]
    fn bundled_selawik_has_regular_and_bold_faces() {
        let fonts = selawik_fonts();
        assert_eq!(fonts.len(), 2);
        assert!(
            fonts
                .iter()
                .all(|font| font.info().family == SELAWIK_FAMILY)
        );

        let mut weights: Vec<u16> = fonts
            .iter()
            .map(|font| font.info().variant.weight.to_number())
            .collect();
        weights.sort_unstable();
        assert_eq!(weights, vec![400, 700]);

        for character in ['A', 'z', '0', '$'] {
            assert!(
                fonts
                    .iter()
                    .all(|font| font.info().coverage.contains(character as u32)),
                "both bundled Selawik faces should cover {character:?}"
            );
        }
    }

    #[test]
    fn bundled_selawik_assets_stay_within_the_documented_size_envelope() {
        for bytes in [SELAWIK_REGULAR_BYTES, SELAWIK_BOLD_BYTES] {
            assert!(bytes.len() >= 40_000);
            assert!(bytes.len() <= 50_000);
        }
    }

    #[cfg(feature = "wasm-cjk-font")]
    #[test]
    fn bundled_face_has_declared_family_and_gb2312_samples() {
        let fonts = cjk_fonts();
        assert_eq!(fonts.len(), 1);
        let info = fonts[0].info();
        assert_eq!(info.family, CJK_LAST_RESORT_FAMILY);

        for character in [
            'A', '中', '文', '测', '试', '国', '龟', '啊', '凹', '座', '￥', '。',
        ] {
            assert!(
                info.coverage.contains(character as u32),
                "bundled face should cover {character:?}"
            );
        }
        for character in ['龍', '가'] {
            assert!(
                !info.coverage.contains(character as u32),
                "coverage must not be described as pan-CJK: {character:?} is absent"
            );
        }
    }

    #[cfg(feature = "wasm-cjk-font")]
    #[test]
    fn bundled_face_is_indexed_as_simplified_chinese_coverage() {
        let context =
            crate::render::font_context::resolve_font_search_context_from_fonts(cjk_fonts());
        assert!(context.covers_script(
            CJK_LAST_RESORT_FAMILY,
            crate::render::font_subst::TextScript::Chinese
        ));
    }

    #[cfg(feature = "wasm-cjk-font")]
    #[test]
    fn bundled_face_stays_within_the_documented_size_envelope() {
        assert!(CJK_FONT_BYTES.len() >= 2_000_000);
        assert!(CJK_FONT_BYTES.len() <= 4_000_000);
    }
}
