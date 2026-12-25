//! The faces PowerPoint for Windows prints text in.
//!
//! Measured on a deck naming 860 families: a font the machine lacks becomes
//! Calibri, whatever its panose, pitch, character set or the theme's own
//! fonts say. Only the names below lead elsewhere.

use crate::ir::TextStyle;
use crate::render::font_subst::{
    has_bold_face, has_named_substitutes, is_east_asian_family, is_primary_font_available,
    is_supplied_font,
};

const FALLBACK_FAMILY: &str = "Calibri";

/// The stand-ins PowerPoint takes for fonts Windows and Office lack, or bring
/// only to an East Asian Windows.
const STAND_INS: &[(&str, &[&str])] = &[
    (
        "Arial",
        &[
            "albany",
            "albany amt",
            "andalus",
            "arial unicode ms",
            "arial,sans-serif",
            "geneva",
            "helv",
            "helvetica",
            "helvetica 45 light",
            "helvetica condensed",
            "helvetica lt std",
            "helvetica neue",
            "helvetica neue lt pro 55 roman",
            "helvetica neue lt std",
            "helvetica neue medium",
            "helvetica world",
            "helveticaneuelt pro 45 lt",
            "helveticaneuelt std",
            "liberation sans",
            "liberation sans narrow",
            "roboto serif",
        ],
    ),
    ("Cambria", &["linux libertine"]),
    ("Comic Sans MS", &["chalkduster", "estrangelo edessa"]),
    (
        "Courier New",
        &["american typewriter", "courier", "courier std"],
    ),
    ("Garamond", &["adobe garamond pro"]),
    (
        "Leelawadee UI",
        &[
            "angsana new",
            "angsanaupc",
            "browallia new",
            "cordia new",
            "cordiaupc",
            "prompt",
            "sarabun",
            "th sarabun new",
            "th sarabunpsk",
        ],
    ),
    (
        "Malgun Gothic",
        &[
            "batang",
            "batangche",
            "dotum",
            "gulim",
            "gulimche",
            "gungsuh",
            "nanumgothic",
            "굴림",
            "나눔고딕",
            "나눔바른고딕",
            "돋움",
            "맑은 고딕",
            "바탕",
        ],
    ),
    (
        "Microsoft JhengHei",
        &["mingliu", "pmingliu", "微軟正黑體", "新細明體", "細明體"],
    ),
    ("Microsoft Sans Serif", &["ms sans serif"]),
    (
        "Microsoft YaHei",
        &[
            "dengxian",
            "dengxian light",
            "fangsong",
            "kaiti",
            "simhei",
            "stcaiyun",
            "stkaiti",
            "stxihei",
            "仿宋",
            "华文楷体",
            "华文细黑",
            "微软雅黑",
            "楷体",
            "等线",
            "等线 light",
            "黑体",
        ],
    ),
    ("MS Gothic", &["ｍｓ ゴシック"]),
    ("MS PGothic", &["ｍｓ ｐゴシック"]),
    (
        "Nirmala UI",
        &[
            "aparajita",
            "aptos serif",
            "biome",
            "biome light",
            "cavolini",
            "gautami",
            "hind",
            "hind siliguri",
            "kartika",
            "kokila",
            "latha",
            "mangal",
            "noto sans",
            "noto sans devanagari",
            "poppins",
            "poppins black",
            "poppins light",
            "poppins medium",
            "poppins semibold",
            "posterama",
            "quire sans",
            "raavi",
            "sabon next lt",
            "shruti",
            "tunga",
            "utsaah",
            "vani",
            "vrinda",
        ],
    ),
    ("Palatino Linotype", &["adobe caslon pro"]),
    (
        "Segoe UI",
        &[
            "droid sans",
            "droid sans fallback",
            "droid sans mono",
            "lato hairline",
            "lato heavy",
            "lucida grande",
            "myriad pro",
            "open sans 1",
            "open sans condensed",
            "segoe",
            "segoe ui variable",
            "segoe wp",
        ],
    ),
    ("Segoe UI Light", &["myriad pro light"]),
    ("SimSun", &["宋体", "宋體"]),
    (
        "Tahoma",
        &[
            "gotham narrow book",
            "proxima nova",
            "proxima nova lt",
            "proxima nova rg",
        ],
    ),
    (
        "Times New Roman",
        &[
            "liberation serif",
            "thorndale",
            "thorndale amt",
            "times",
            "times roman",
            "tms rmn",
        ],
    ),
    (
        "Verdana",
        &[
            "dejavu sans",
            "dejavu sans condensed",
            "dejavu sans mono",
            "skia",
        ],
    ),
    (
        "Yu Gothic",
        &[
            "hgpsoeikakugothicub",
            "hgp創英角ｺﾞｼｯｸub",
            "hgsoeikakugothicub",
            "meiryo",
            "meiryo ui",
            "ms mincho",
            "ms pmincho",
            "ud デジタル 教科書体 np-r",
            "yu mincho",
            "ｍｓ 明朝",
            "メイリオ",
            "游ゴシック",
            "游明朝",
        ],
    ),
];

/// Fonts that come with macOS, which PowerPoint for Windows prints in Calibri.
const APPLE_FONTS: &[&str] = &[
    "andale mono",
    "avenir",
    "avenir next",
    "baskerville",
    "chalkboard",
    "charter",
    "copperplate",
    "didot",
    "gill sans",
    "heiti sc",
    "helvetica light",
    "helvetica neue light",
    "hiragino sans",
    "hiragino sans gb",
    "hoefler text",
    "iowan old style",
    "marker felt",
    "menlo",
    "monaco",
    "optima",
    "phosphate",
    "pingfang sc",
    "pingfang tc",
    "pt mono",
    "pt sans",
    "pt serif",
    "savoye let",
    "seravek",
    "snell roundhand",
    "songti sc",
    "stheiti",
    "stsong",
    "superclarendon",
    "zapfino",
];

/// Fonts that come with Linux, which PowerPoint for Windows prints in Calibri.
const LINUX_FONTS: &[&str] = &[
    "caladea",
    "carlito",
    "dejavu serif",
    "liberation mono",
    "opensymbol",
];

/// Whether a font this machine may have is one that Windows lacks.
fn is_foreign(name: &str) -> bool {
    APPLE_FONTS.contains(&name) || LINUX_FONTS.contains(&name) || name.starts_with("noto ")
}

/// Fonts Windows or Office installs that have no substitutes of their own
/// here, with what to print where they are missing. The first ones are the
/// stand-ins made or bundled for slides, see `fonts/README.md`.
const INSTALLED: &[(&str, &str)] = &[
    ("calibri light", "Sarlite"),
    ("cambria", "Sarbria"),
    ("consolas", "Sarsolas"),
    ("franklin gothic medium", "Sarklin"),
    ("garamond", "Sarmond"),
    ("lucida sans unicode", "Sarcida"),
    ("segoe ui light", "Selawik Light"),
    ("segoe ui semibold", "Selawik Semibold"),
    ("segoe ui semilight", "Selawik Light"),
    ("symbol", "Wine Symbol"),
    ("wingdings", "Wine Wingdings"),
    ("book antiqua", "Times New Roman"),
    ("bookman old style", "Times New Roman"),
    ("cambria math", "Cambria"),
    ("century", "Times New Roman"),
    ("century schoolbook", "Times New Roman"),
    ("constantia", "Cambria"),
    ("lucida console", "DejaVu Sans Mono"),
    ("leelawadee ui", "Segoe UI"),
    ("microsoft sans serif", "Arial"),
    ("nirmala ui", "Segoe UI"),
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

/// The symbol font to draw `glyph` of `family` with: itself, or the bundled one
/// where it is missing.
pub(super) fn symbol_family<'a>(family: &'a str, glyph: &str) -> Option<&'a str> {
    let has = |family: &str| {
        is_primary_font_available(family)
            && crate::render::pdf::glyph_advances_em(family, false, glyph).is_some()
    };
    let bundled = match family.trim().to_lowercase().as_str() {
        "symbol" => Some("Wine Symbol"),
        "wingdings" => Some("Wine Wingdings"),
        _ => None,
    };
    [Some(family), bundled]
        .into_iter()
        .flatten()
        .find(|family| has(family))
}

/// `chart` with the fonts PowerPoint prints in place of those it names.
pub(super) fn chart_in_printed_fonts(chart: &crate::ir::Chart) -> crate::ir::Chart {
    let mut chart = chart.clone();
    let print = |family: &mut Option<String>| {
        if let Some(name) = family {
            *name = printed_family(name).to_string();
        }
    };
    print(&mut chart.text_font_family);
    crate::parser::drawingml::part_typefaces_mut(&mut chart).for_each(print);
    chart
}

/// The family PowerPoint prints Latin text naming `family` in.
pub(super) fn printed_family(family: &str) -> &str {
    let name = family.trim().to_lowercase();
    if is_supplied_font(family) {
        return family;
    }
    if let Some(stand_in) = stand_in(&name) {
        return missing_stand_in(stand_in).unwrap_or(stand_in);
    }
    if is_foreign(&name) {
        return FALLBACK_FAMILY;
    }
    if let Some(stand_in) = missing_stand_in(&name) {
        return stand_in;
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
        FALLBACK_FAMILY
    }
}

/// The fonts that may print in place of `family`, whichever this machine has.
pub(crate) fn slide_font_stand_ins(family: &str) -> Vec<&'static str> {
    let name = family.trim().to_lowercase();
    let listed = |name: &str| {
        let found = INSTALLED.iter().find(|(missing, _)| *missing == name);
        found.map(|(_, stand_in)| *stand_in)
    };
    let first = stand_in(&name);
    let second = listed(&first.map_or(name.clone(), str::to_lowercase));
    let third = second.and_then(|second| listed(&second.to_lowercase()));
    let base = name.starts_with("segoe ui ").then_some("Segoe UI");
    (first.into_iter().chain(second).chain(third).chain(base)).collect()
}

/// Whether `printed` is what stands in here for the font `asked`.
pub(super) fn is_stand_in(printed: &str, asked: &str) -> bool {
    missing_stand_in(asked.trim()) == Some(printed)
}

/// Whether PowerPoint prints `family` in some other font of its own choice.
pub(super) fn has_stand_in(family: &str) -> bool {
    stand_in(&family.trim().to_lowercase()).is_some()
}

/// The font PowerPoint prints the Korean syllables of `text` in where `named`,
/// the font it names for them, has none: Malgun Gothic.
pub(super) fn korean_family(named: &str, text: &str) -> Option<&'static str> {
    let is_korean = text.starts_with(|character| matches!(character, '\u{AC00}'..='\u{D7A3}'));
    let lacks_them = !is_east_asian_family(named) && !is_supplied_font(named);
    (is_korean && lacks_them && named.is_ascii()).then_some("Malgun Gothic")
}

/// What PowerPoint prints for a font called `name` that Windows lacks, where
/// that is not Calibri.
fn stand_in(name: &str) -> Option<&'static str> {
    if name.starts_with("futura") {
        return Some("Century Gothic");
    }
    STAND_INS
        .iter()
        .find(|(_, names)| names.contains(&name))
        .map(|(stand_in, _)| *stand_in)
}

/// What prints instead of a Windows font that this machine lacks and has no
/// substitutes for.
fn missing_stand_in(family: &str) -> Option<&'static str> {
    if is_primary_font_available(family) {
        return None;
    }
    INSTALLED
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(family))
        .map(|(_, stand_in)| missing_stand_in(stand_in).unwrap_or(stand_in))
}

/// The Hebrew letters bundled for fonts of Windows that a machine lacks: the
/// font and the family with its letters, see `fonts/README.md`.
const HEBREW_STAND_INS: &[(&str, &str)] = &[
    ("arial", "Sarvrit"),
    ("calibri", "Sarvrit Text"),
    ("times new roman", "Sarvrit Serif"),
];

/// The font to draw the Hebrew `text` naming `family` in, where this machine
/// lacks the one PowerPoint draws it in: Arial where `family` has no Hebrew.
pub(super) fn hebrew_stand_in(family: &str, text: &str) -> Option<&'static str> {
    let is_hebrew =
        |character| matches!(character, '\u{0590}'..='\u{05FF}' | '\u{FB1D}'..='\u{FB4F}');
    if !text.chars().any(is_hebrew) || is_primary_font_available(family) {
        return None;
    }
    let name = family.trim().to_lowercase();
    let listed = HEBREW_STAND_INS.iter().find(|(font, _)| *font == name);
    let (font, stand_in) = listed.unwrap_or(&HEBREW_STAND_INS[0]);
    (!is_primary_font_available(font) && is_primary_font_available(stand_in)).then_some(stand_in)
}

/// The fonts of Windows whose letters `o2p-ascii-advances` states, and which of
/// their faces set otherwise.
const ASCII_ADVANCES: &[(&str, Faces)] = &[
    ("malgun gothic", Faces::Bold),
    ("microsoft jhenghei", Faces::Bold),
    ("microsoft yahei", Faces::Bold),
    ("ms gothic", Faces::One),
    ("ms pgothic", Faces::One),
    ("segoe ui", Faces::BoldAndItalic),
    ("segoe ui light", Faces::Italic),
    ("segoe ui semibold", Faces::Italic),
    ("segoe ui semilight", Faces::Italic),
    ("palatino linotype", Faces::BoldAndItalic),
    ("simsun", Faces::One),
    ("verdana", Faces::BoldAndItalic),
    ("yu gothic", Faces::Bold),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Faces {
    One,
    Bold,
    Italic,
    BoldAndItalic,
}

/// The entry of `o2p-ascii-advances` for text of `style` naming `family`, if
/// that is one of them and this machine lacks it.
pub(super) fn missing_ascii_advances(family: &str, style: &TextStyle) -> Option<String> {
    let name = family.trim().to_lowercase();
    let (name, faces) = ASCII_ADVANCES.iter().find(|(font, _)| *font == name)?;
    let is_bold = matches!(faces, Faces::Bold | Faces::BoldAndItalic) && style.bold == Some(true);
    let is_italic =
        matches!(faces, Faces::Italic | Faces::BoldAndItalic) && style.italic == Some(true);
    let bold = if is_bold { " bold" } else { "" };
    let italic = if is_italic { " italic" } else { "" };
    (!is_primary_font_available(family)).then(|| format!("{name}{bold}{italic}"))
}

/// The share of its own advances that East Asian `text` naming `family` takes.
/// Malgun Gothic sets a syllable an em wide, the Noto font for it .92 em.
pub(super) fn east_asian_advance(family: &str, text: &str) -> f64 {
    let is_syllable = |character| matches!(character, '\u{AC00}'..='\u{D7A3}');
    if !text.starts_with(is_syllable) || is_primary_font_available(family) {
        return 1.0;
    }
    if family.trim().eq_ignore_ascii_case("Malgun Gothic") {
        1.0 / 0.92
    } else {
        1.0
    }
}

/// The family PowerPoint prints East Asian text naming `family` in: one that
/// it lacks and knows no stand-in for gives way to its usual one.
pub(super) fn printed_east_asian_family(family: &str) -> &str {
    let name = family.trim().to_lowercase();
    if is_supplied_font(family) {
        family
    } else if let Some(stand_in) = stand_in(&name) {
        stand_in
    } else if is_primary_font_available(family) && !is_foreign(&name)
        || !name.is_ascii()
        || is_east_asian_family(family)
    {
        family
    } else {
        "MS Gothic"
    }
}

/// The underlines of East Asian fonts a machine may lack: how far below the
/// baseline they start and how thick they are, in em.
const EAST_ASIAN_UNDERLINES: &[(&str, [f64; 2])] = &[
    ("ms gothic", [0.1, 0.05]),
    ("simsun", [0.0859, 0.0469]),
    ("malgun gothic", [0.0996, 0.0498]),
];

/// The underline of text naming the East Asian font `family`, as
/// [`EAST_ASIAN_UNDERLINES`] states them. A font that PowerPoint lacks counts
/// as the one it prints Latin text in for it. `rules_of` reads a font's rules.
pub(super) fn underline_em(family: &str, rules_of: impl Fn(&str) -> Option<[f64; 4]>) -> [f64; 2] {
    let printed = if is_east_asian_family(family) {
        family
    } else {
        printed_family(family)
    };
    let measured = |family: &str| {
        let name = family.trim().to_lowercase();
        EAST_ASIAN_UNDERLINES
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, underline)| *underline)
    };
    // A substitute's rules are its own, not those of the font it replaces.
    let known = measured(printed).filter(|_| !is_primary_font_available(printed));
    known
        .or_else(|| rules_of(printed).map(|[below, thickness, ..]| [below, thickness]))
        .or_else(|| measured(printed))
        .unwrap_or([0.1133, 0.0654])
}

/// The font PowerPoint draws `text` in when `family` has none of it, if this
/// machine has that one.
pub(super) fn family_for_missing_glyphs(family: &str, text: &str) -> Option<&'static str> {
    if SYMBOLS.contains(&family.trim().to_lowercase().as_str()) {
        return None;
    }
    let first = text.chars().next()?;
    let stand_in = match first as u32 {
        0x0590..=0x06FF | 0x0750..=0x077F | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFE => "Arial",
        0x0530..=0x058F | 0x10A0..=0x10FF => "Sylfaen",
        0x0900..=0x0DFF => "Nirmala UI",
        0x0E00..=0x0EFF | 0x1780..=0x17FF => "Leelawadee UI",
        0x25A0..=0x25FF if first != '\u{25C6}' => "Arial",
        0x2700..=0x27BF => "Segoe UI Symbol",
        0x2190..=0x23FF | 0x2460..=0x24FF | 0x25C6 | 0x2900..=0x2BFF => "Cambria Math",
        _ => return None,
    };
    let has = |family: &str, character: char| {
        crate::render::pdf::glyph_advances_em(family, false, character.encode_utf8(&mut [0; 4]))
            .is_some()
    };
    (!text.chars().any(|character| has(family, character))
        && is_primary_font_available(stand_in)
        && text.chars().all(|character| has(stand_in, character)))
    .then_some(stand_in)
}

/// The share of its regular advances that text made bold with an outline takes:
/// a light face sets narrower, measured on Calibri Light and Candara Light.
pub(super) fn synthetic_bold_advance(family: &str) -> f64 {
    let is_light = family == "Sarlite"
        || family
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
