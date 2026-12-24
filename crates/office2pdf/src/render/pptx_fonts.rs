//! The faces PowerPoint for Windows prints text in.
//!
//! Measured on a deck naming 100 families: a font the machine lacks becomes
//! Calibri, whatever its panose, pitch, character set or the theme's own
//! fonts say. Only the names below lead elsewhere.

use crate::ir::TextStyle;
use crate::render::font_subst::{
    has_bold_face, has_named_substitutes, is_primary_font_available, is_supplied_font,
};

const FALLBACK_FAMILY: &str = "Calibri";

/// Fonts Windows has no file for but knows a stand-in for.
const STAND_INS: &[(&str, &str)] = &[
    ("albany", "Arial"),
    ("arial unicode ms", "Arial"),
    ("geneva", "Arial"),
    ("helvetica", "Arial"),
    ("helvetica neue", "Arial"),
    ("liberation sans", "Arial"),
    ("liberation serif", "Times New Roman"),
    ("thorndale", "Times New Roman"),
    ("times", "Times New Roman"),
    ("times roman", "Times New Roman"),
    ("courier", "Courier New"),
    ("dejavu sans", "Verdana"),
    ("dejavu sans mono", "Verdana"),
    ("lucida grande", "Segoe UI"),
    ("myriad pro", "Segoe UI"),
];

/// Fonts Windows or Office installs that have no substitutes of their own
/// here, with what to print where they are missing.
const INSTALLED: &[(&str, &str)] = &[
    ("book antiqua", "Times New Roman"),
    ("bookman old style", "Times New Roman"),
    ("cambria math", "Cambria"),
    ("century", "Times New Roman"),
    ("century schoolbook", "Times New Roman"),
    ("constantia", "Cambria"),
    ("franklin gothic medium", "Arial"),
    ("garamond", "Times New Roman"),
    ("lucida console", "Consolas"),
    ("lucida sans unicode", "Verdana"),
    ("microsoft sans serif", "Arial"),
    ("ms sans serif", "Arial"),
    ("palatino", "Times New Roman"),
    ("palatino linotype", "Times New Roman"),
    ("segoe print", "Comic Sans MS"),
    ("segoe script", "Comic Sans MS"),
    ("sylfaen", "Times New Roman"),
];

/// Pictographs, which the layout looks after itself.
const SYMBOLS: &[&str] = &[
    "symbol",
    "webdings",
    "wingdings",
    "wingdings 2",
    "wingdings 3",
];

/// Substituted here, but not Windows fonts.
const SUBSTITUTED_ELSEWHERE: &[&str] = &["lato", "raleway", "pretendard"];

/// The family PowerPoint prints Latin text naming `family` in.
pub(super) fn printed_family(family: &str) -> &str {
    let name = family.trim().to_lowercase();
    if is_supplied_font(family) {
        return family;
    }
    let paired = |fonts: &'static [(&'static str, &'static str)]| {
        fonts
            .iter()
            .find(|(stated, _)| *stated == name)
            .map(|(_, stand_in)| *stand_in)
    };
    if let Some(stand_in) = paired(STAND_INS) {
        return stand_in;
    }
    if name.starts_with("futura") {
        return "Century Gothic";
    }
    let is_known = is_primary_font_available(family)
        || SYMBOLS.contains(&name.as_str())
        // A name in another script is an East Asian font's own.
        || !name.is_ascii()
        || has_named_substitutes(family) && !SUBSTITUTED_ELSEWHERE.contains(&name.as_str());
    if is_known {
        family
    } else if name.starts_with("segoe ui ") {
        "Segoe UI"
    } else {
        paired(INSTALLED).unwrap_or(FALLBACK_FAMILY)
    }
}

/// The share of its regular advances that text made bold with an outline takes:
/// a light face sets narrower, measured on Calibri Light and Candara Light.
pub(super) fn synthetic_bold_advance(family: &str) -> f64 {
    let is_light = family
        .to_lowercase()
        .split_whitespace()
        .any(|word| word == "light");
    if is_light { 0.982 } else { 1.0 }
}

/// The width of the outline that makes a font without a bold face bold, if
/// `style` needs it. The text keeps the regular face's advances.
pub(super) fn synthetic_bold_pt(style: &TextStyle, size_pt: f64) -> Option<f64> {
    let family = style.font_family.as_deref()?;
    (style.bold == Some(true) && !has_bold_face(family)).then_some(size_pt / 35.0)
}

#[cfg(test)]
#[path = "pptx_fonts_tests.rs"]
mod tests;
