//! The font PowerPoint sets each script of a run in.
//!
//! DrawingML names a Latin, an East Asian, a complex script and a symbol font
//! for a run, and a theme adds a font for each script. Which of them wins was
//! measured with a deck of thirty scripts in fifty kinds of run: a font the
//! run states, then the theme's font for the script of the run's language,
//! then the theme's own font for the slot, then a font of PowerPoint's
//! choosing.

use super::*;
use crate::ir::ScriptFonts;

/// The fonts a theme names beside its two Latin ones.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct ThemeScriptFonts {
    major: FontCollection,
    minor: FontCollection,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct FontCollection {
    east_asian: Option<String>,
    complex: Option<String>,
    scripts: HashMap<String, String>,
}

pub(super) fn parse_theme_script_fonts(xml: &str) -> ThemeScriptFonts {
    let mut fonts = ThemeScriptFonts::default();
    let mut reader = Reader::from_str(xml);
    let mut is_major = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"majorFont" => {
                is_major = Some(true);
            }
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"minorFont" => {
                is_major = Some(false);
            }
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => {
                let collection = match is_major {
                    Some(true) => &mut fonts.major,
                    Some(false) => &mut fonts.minor,
                    None => continue,
                };
                let Some(typeface) = get_attr_str(e, b"typeface")
                    .map(|typeface| typeface.trim().to_string())
                    .filter(|typeface| !typeface.is_empty())
                else {
                    continue;
                };
                match e.local_name().as_ref() {
                    b"ea" => collection.east_asian = Some(typeface),
                    b"cs" => collection.complex = Some(typeface),
                    b"font" => {
                        if let Some(script) = get_attr_str(e, b"script") {
                            collection.scripts.insert(script, typeface);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"majorFont" | b"minorFont" => is_major = None,
                // Some themes append hundreds of palettes.
                b"fontScheme" => break,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    fonts
}

/// The theme's name for the script a language is written in.
fn script_of_language(tag: &str) -> Option<&'static str> {
    let tag = tag.to_ascii_lowercase();
    let mut parts = tag.split(['-', '_']);
    Some(match parts.next()? {
        "ja" => "Jpan",
        "ko" => "Hang",
        "zh" if parts.any(|part| matches!(part, "tw" | "hk" | "mo" | "hant")) => "Hant",
        "zh" => "Hans",
        "he" | "iw" | "yi" => "Hebr",
        "ar" | "fa" | "ur" | "ps" | "sd" | "ug" | "prs" => "Arab",
        "hi" | "mr" | "ne" | "sa" | "kok" => "Deva",
        "bn" | "as" => "Beng",
        "ta" => "Taml",
        "te" => "Telu",
        "kn" => "Knda",
        "ml" => "Mlym",
        "gu" => "Gujr",
        "pa" => "Guru",
        "or" => "Orya",
        "si" => "Sinh",
        "th" => "Thai",
        "lo" => "Laoo",
        "km" => "Khmr",
        _ => return None,
    })
}

fn is_east_asian(script: &str) -> bool {
    matches!(script, "Jpan" | "Hang" | "Hans" | "Hant")
}

/// Which of a run's fonts a character takes.
#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Latin,
    /// Marks with an East Asian form, which stay Latin when no font is named.
    EastAsianMark,
    Quote,
    Digit,
    Han,
    Hangul,
    Complex(&'static str),
    Symbol,
}

fn slot(character: char) -> Slot {
    match character as u32 {
        0x30..=0x39 => Slot::Digit,
        0x0590..=0x05FF | 0xFB1D..=0xFB4F => Slot::Complex("Hebr"),
        0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFE => {
            Slot::Complex("Arab")
        }
        0x0900..=0x0DFF => Slot::Complex("Deva"),
        0x0E00..=0x0E7F => Slot::Complex("Thai"),
        0x0E80..=0x0EFF => Slot::Complex("Laoo"),
        0x1780..=0x17FF => Slot::Complex("Khmr"),
        0x2018 | 0x2019 | 0x201C | 0x201D => Slot::Quote,
        0x2460..=0x24FF
        | 0x25A0
        | 0x25A1
        | 0x25C6
        | 0x25C7
        | 0x25CB
        | 0x25CE
        | 0x25CF
        | 0x2605
        | 0x2606
        | 0x2700..=0x27BF => Slot::EastAsianMark,
        0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF => Slot::Hangul,
        0x2E80..=0x9FFF
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFFEF
        | 0x20000..=0x3FFFF => Slot::Han,
        0xF020..=0xF0FF => Slot::Symbol,
        _ => Slot::Latin,
    }
}

struct RunFonts<'a> {
    theme: &'a ThemeData,
    fonts: &'a ThemeScriptFonts,
    stated: ScriptFonts,
    latin: Option<String>,
    east_asian: Option<String>,
}

impl RunFonts<'_> {
    /// The font a slot's typeface stands for, for text of `language`.
    fn resolved(&self, typeface: &str, language: Option<&str>) -> Option<String> {
        let (collection, is_complex) = match typeface {
            "+mj-ea" => (&self.fonts.major, false),
            "+mn-ea" => (&self.fonts.minor, false),
            "+mj-cs" => (&self.fonts.major, true),
            "+mn-cs" => (&self.fonts.minor, true),
            other => return Some(resolve_theme_font(other, self.theme)),
        };
        language
            .and_then(|script| collection.scripts.get(script))
            .or(if is_complex {
                collection.complex.as_ref()
            } else {
                collection.east_asian.as_ref()
            })
            .cloned()
    }

    fn complex(&self, script: &str) -> String {
        let language = self.stated.language.filter(|script| !is_east_asian(script));
        let typeface = self.stated.complex.as_deref().unwrap_or("+mn-cs");
        self.resolved(typeface, language).unwrap_or_else(|| {
            match script {
                "Hebr" | "Arab" => "Arial",
                "Thai" | "Laoo" | "Khmr" => "Leelawadee UI",
                _ => "Nirmala UI",
            }
            .to_string()
        })
    }

    /// The East Asian font the run or its theme names.
    fn east_asian(&self) -> Option<String> {
        let language = [self.stated.language, self.stated.other_language]
            .into_iter()
            .flatten()
            .find(|script| is_east_asian(script));
        self.resolved(self.east_asian.as_deref().unwrap_or("+mn-ea"), language)
    }

    fn default_east_asian(&self, slot: Slot) -> String {
        let latin = self.latin.as_deref().unwrap_or_default();
        if crate::render::font_subst::is_east_asian_family(latin) {
            return latin.to_string();
        }
        if slot == Slot::Hangul {
            return "Malgun Gothic".to_string();
        }
        if crate::render::font_subst::family_is_serif(latin)
            || latin.eq_ignore_ascii_case("Courier New")
        {
            "Yu Gothic".to_string()
        } else {
            "MS Gothic".to_string()
        }
    }
}

/// Whether spaces and marks between `before` and `after`, the nearest letters
/// or digits of a run in `language`, take its complex script font.
fn marks_are_complex(language: &str, before: Option<Slot>, after: Option<Slot>) -> bool {
    let is_complex = |slot| matches!(slot, Some(Slot::Complex(_)));
    if matches!(language, "Hebr" | "Arab") {
        // All but those of a Latin passage.
        let is_inner = before.is_some() && after.is_some();
        let is_latin = [before, after].contains(&Some(Slot::Latin));
        !is_inner || !is_latin || is_complex(before) || is_complex(after)
    } else {
        is_complex(before) && is_complex(after)
    }
}

/// Split `run` where its text changes font, each part naming its own.
pub(super) fn split_by_script(mut run: Run, theme: &ThemeData) -> Vec<Run> {
    let stated = run.style.script_fonts.take();
    let Some(fonts) = theme.script_fonts.as_ref() else {
        return vec![run];
    };
    let mut fonts = RunFonts {
        theme,
        fonts,
        stated: stated.map(|stated| *stated).unwrap_or_default(),
        latin: run.style.font_family.clone(),
        east_asian: run.style.east_asian_font_family.clone(),
    };
    // Another slot's font named for Latin text.
    if let Some(typeface) = fonts.latin.take_if(|typeface| typeface.starts_with('+')) {
        fonts.latin = fonts.resolved(&typeface, None).or(theme.minor_font.clone());
        run.style.font_family.clone_from(&fonts.latin);
    }
    let language = fonts.stated.language;
    let named = fonts.east_asian();
    // The font change each character asks for; `None` leaves the run's own.
    let complex_language = language.filter(|script| !is_east_asian(script));
    let change = |character: char, marks_are_complex: bool| -> Option<(bool, String)> {
        let kind = slot(character);
        match kind {
            Slot::Latin | Slot::Quote if marks_are_complex && !character.is_alphanumeric() => {
                complex_language.map(|script| (true, fonts.complex(script)))
            }
            Slot::Complex(script) => Some((true, fonts.complex(script))),
            Slot::Digit => complex_language.map(|script| (true, fonts.complex(script))),
            Slot::Symbol => fonts
                .stated
                .symbol
                .as_ref()
                .map(|family| (true, resolve_theme_font(family, theme))),
            Slot::Han | Slot::Hangul => Some((
                false,
                named
                    .clone()
                    .unwrap_or_else(|| fonts.default_east_asian(kind)),
            )),
            Slot::EastAsianMark => named.clone().map(|family| (true, family)),
            Slot::Quote if language.is_some_and(is_east_asian) => {
                named.clone().map(|family| (true, family))
            }
            Slot::Quote | Slot::Latin => None,
        }
    };

    let mut parts: Vec<(Option<(bool, String)>, String)> = Vec::new();
    // The letter or digit nearest to each character, before and after it.
    let nearest = |last: &mut Option<Slot>, character: char| {
        if character.is_alphanumeric() {
            *last = Some(slot(character));
        }
        Some(*last)
    };
    let mut after: Vec<_> = run.text.chars().rev().scan(None, nearest).collect();
    after.reverse();
    let before = run.text.chars().scan(None, nearest);
    for ((character, before), after) in run.text.chars().zip(before).zip(after) {
        let marks_are_complex =
            complex_language.is_some_and(|language| marks_are_complex(language, before, after));
        let font = change(character, marks_are_complex);
        // Latin text can keep an East Asian font it does not use.
        let fits = |last: &Option<(bool, String)>| match (last, &font) {
            (Some((false, _)), None) | (None, Some((false, _))) => true,
            (last, font) => last == font,
        };
        match parts.last_mut() {
            Some((last, text)) if fits(last) => {
                *last = last.take().or(font);
                text.push(character);
            }
            _ => parts.push((font, character.to_string())),
        }
    }
    parts
        .into_iter()
        .map(|(font, text)| {
            let mut part = Run {
                text,
                style: run.style.clone(),
                href: run.href.clone(),
                footnote: None,
                inline_box: None,
            };
            if let Some((false, family)) = font {
                part.style.east_asian_font_family = Some(family);
                return part;
            }
            if let Some((_, family)) = font {
                part.style.font_family = Some(family);
            }
            // Its underline is the East Asian font's all the same.
            if part.style.underline == Some(true) {
                part.style.east_asian_font_family.clone_from(&named);
            }
            part
        })
        .collect()
}

pub(super) fn read_language(e: &BytesStart<'_>, style: &mut TextStyle) {
    let language = |name| get_attr_str(e, name).and_then(|tag| script_of_language(&tag));
    if get_attr_str(e, b"lang").is_none() {
        return;
    }
    let (stated, other) = (language(b"lang"), language(b"altLang"));
    if stated.is_none() && other.is_none() && style.script_fonts.is_none() {
        return;
    }
    let fonts = style.script_fonts.get_or_insert_default();
    fonts.language = stated;
    fonts.other_language = other;
}

#[cfg(test)]
#[path = "pptx_script_fonts_tests.rs"]
mod tests;
