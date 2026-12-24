//! The font Windows Excel prints with where a workbook names one that machine
//! does not have.
//!
//! One rule for the sheet's grid (the Normal font's column and row metrics)
//! and for its cell text, so the two never resolve to different faces.
//!
//! Measured on Windows Excel (Microsoft 365) exports of synthetic workbooks
//! naming each family below as a cell font, and several as the Normal font,
//! with each `<family>` class and several charsets, with and without a theme
//! (issue #2721). The cell text and the grid always took the same face.

use super::xlsx_cells::ThemeFontSlot;

/// Families that machine does not have and Windows picks a stand-in for by
/// the font's `<family>` class, lower-cased.
///
/// This is about the machine Excel runs on, never the one converting: a font
/// installed here says nothing about Excel's. Every entry was seen printed in
/// another face. A family in neither list is not known to be missing and
/// keeps its present handling, though an invented name follows this rule too.
const ABSENT: &[&str] = &[
    "\"google sans\"",
    "andale wt",
    "arial ce",
    "arial cyr",
    "arial unicode ms",
    "calibri (corps)",
    "calibri (corps)_x0000_",
    "carlito",
    "clear sans",
    "comic sans ms1",
    "compasse",
    "compasse light",
    "cooper blk bt",
    "courier",
    "courier new ce",
    "czcionka tekstu podstawowego",
    "dejavu sans",
    "freesans",
    "frutiger 45 light",
    "futura lt bt",
    "ge inspira sans",
    "geneva",
    "helv",
    "helvetica neue",
    "helveticaneue lightext",
    "inter",
    "liberation mono",
    "liberation sans",
    "liberation serif",
    "linux biolinum g",
    "lohit devanagari",
    "lucida sans regular",
    "ms sans serif",
    "noto sans cjk sc",
    "noto sans display",
    "noto sans sc regular",
    "ntharmonica",
    "optima",
    "pt taj mahal",
    "technika",
    "times new roman ce",
    "tms rmn",
];

/// Families Office knows but has not downloaded on that machine, lower-cased.
/// Excel prints them in Calibri whatever their class.
const NOT_DOWNLOADED: &[&str] = &[
    "algerian",
    "arial rounded mt bold",
    "britannic bold",
    "cooper black",
    "franklin gothic book",
    "lato",
    "lucida sans typewriter",
    "montserrat",
    "noto serif",
    "open sans",
    "oxygen",
    "roboto",
    "selawik",
    "source sans pro",
    "ubuntu",
];

const CALIBRI: &str = "Calibri";

/// Of [`ABSENT`], the families Windows maps to Times New Roman where the font
/// states no class.
const ROMAN_WITHOUT_A_CLASS: &[&str] = &["times new roman ce", "tms rmn"];

/// The parts of a SpreadsheetML `<font>` that decide its substitute.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct DeclaredFont<'a> {
    /// `<name>`.
    pub(super) name: &'a str,
    /// `<family>`: 1 Roman, 2 Swiss, 3 Modern.
    pub(super) class: Option<u8>,
    /// `<charset>`.
    pub(super) charset: Option<u8>,
    /// `<scheme>`.
    pub(super) scheme: Option<ThemeFontSlot>,
}

/// The family Windows Excel prints `font` with in place of a missing one, or
/// `None` where its face is not known to be missing.
///
/// `theme_face` is the face the workbook's theme gives the font's scheme,
/// Excel's built-in theme included. A font with a scheme prints in that face,
/// so that is the one looked up. Its class still picks the stand-in. A scheme
/// with no theme face to take falls to Calibri.
///
/// East Asian charsets are left alone: Windows picks an East Asian face for
/// those, which these measurements do not cover.
pub(super) fn windows_substitute_family(
    font: DeclaredFont,
    theme_face: Option<&str>,
) -> Option<&'static str> {
    if matches!(font.charset, Some(128..=130 | 134 | 136)) {
        return None;
    }
    let theme_face: Option<&str> = font.scheme.and(theme_face);
    let face: String = theme_face.unwrap_or(font.name).trim().to_ascii_lowercase();
    let is_in = |families: &[&str]| families.contains(&face.as_str());
    if is_in(NOT_DOWNLOADED) {
        return Some(CALIBRI);
    }
    if !is_in(ABSENT) {
        return None;
    }
    if font.scheme.is_some() && theme_face.is_none() {
        return Some(CALIBRI);
    }
    Some(match font.class {
        Some(1) => "Times New Roman",
        Some(3) => "Courier New",
        None if is_in(ROMAN_WITHOUT_A_CLASS) => "Times New Roman",
        _ => "Arial",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font(name: &str, class: Option<u8>) -> DeclaredFont<'_> {
        DeclaredFont {
            name,
            class,
            ..DeclaredFont::default()
        }
    }

    #[test]
    fn the_class_picks_an_absent_fonts_stand_in() {
        for (class, expected) in [
            (None, "Arial"),
            (Some(1), "Times New Roman"),
            (Some(2), "Arial"),
            (Some(3), "Courier New"),
            (Some(4), "Arial"),
        ] {
            for name in ["Carlito", "Arial CE", "liberation serif"] {
                assert_eq!(
                    windows_substitute_family(font(name, class), Some("Cambria")),
                    Some(expected),
                    "{name} {class:?}"
                );
            }
        }
        assert_eq!(
            windows_substitute_family(font("Tms Rmn", None), None),
            Some("Times New Roman")
        );
    }

    #[test]
    fn a_noto_face_under_its_file_name_prints_in_arial() {
        // Windows Excel sizes the grid of a "Noto Sans SC Regular" 11 Normal
        // font on Arial 11: rows of 114 units, 9.3-character columns of 472.
        let normal = DeclaredFont {
            charset: Some(1),
            ..font("Noto Sans SC Regular", None)
        };
        assert_eq!(windows_substitute_family(normal, None), Some("Arial"));
        assert_eq!(
            windows_substitute_family(font("Courier", Some(3)), None),
            Some("Courier New")
        );
    }

    #[test]
    fn a_font_office_has_not_downloaded_prints_in_calibri() {
        for class in [None, Some(1), Some(2), Some(3)] {
            assert_eq!(
                windows_substitute_family(font("Roboto", class), None),
                Some("Calibri")
            );
        }
    }

    #[test]
    fn a_scheme_font_takes_the_theme_faces_stand_in() {
        let minor = |class| DeclaredFont {
            scheme: Some(ThemeFontSlot::Minor),
            ..font("Carlito", class)
        };
        let substitute = |class, face| windows_substitute_family(minor(class), face);
        // The theme's face decides, not the name the font also carries.
        assert_eq!(substitute(Some(2), Some("Georgia")), None);
        assert_eq!(
            substitute(Some(1), Some("Clear Sans")),
            Some("Times New Roman")
        );
        assert_eq!(substitute(Some(1), Some("Roboto")), Some("Calibri"));
        assert_eq!(substitute(Some(1), None), Some("Calibri"));
    }

    #[test]
    fn a_font_not_known_to_be_missing_keeps_its_name() {
        for name in ["Calibri", "Arial", "Some Unlisted Face"] {
            assert_eq!(windows_substitute_family(font(name, Some(2)), None), None);
        }
        let east_asian = DeclaredFont {
            charset: Some(129),
            ..font("Carlito", None)
        };
        assert_eq!(windows_substitute_family(east_asian, None), None);
    }
}
