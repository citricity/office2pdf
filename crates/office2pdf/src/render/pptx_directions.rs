//! Which way each character of a slide's paragraph runs.
//!
//! PowerPoint does not leave a run's marks and digits to what stands around
//! them, as Unicode does: its language decides. Measured with 58 short
//! paragraphs exported by PowerPoint 16 for Windows:
//!
//! - In a language written from left to right they run that way too. Only a
//!   space follows the letter before it.
//! - In one written from right to left they run that way, except between two
//!   letters that do not, or, for a separator such as a comma, right after
//!   one. After the last letter of the paragraph they follow the paragraph.
//!
//! The paragraph's own direction only orders the stretches this makes.

use crate::ir::{LineLanguage, Run};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Left,
    Right,
    Space,
    /// A comma, a full stop: `CS`, `ES` and `ET` of Unicode's classes.
    Separator,
    Digit,
    Other,
}

fn class(character: char) -> Class {
    match character as u32 {
        0x0660..=0x0669 | 0x06F0..=0x06F9 => Class::Digit,
        0x0590..=0x08FF
        | 0x200F
        | 0xFB1D..=0xFDFF
        | 0xFE70..=0xFEFE
        | 0x10800..=0x10FFF
        | 0x1E800..=0x1EFFF => Class::Right,
        0x200E => Class::Left,
        _ if character.is_ascii_digit() => Class::Digit,
        _ if character.is_whitespace() => Class::Space,
        _ if ",.:/+-#$%°€£¥\u{2212}\u{2030}".contains(character) => Class::Separator,
        _ if character.is_alphabetic() => Class::Left,
        _ => Class::Other,
    }
}

/// Whether each character of `runs` runs from right to left, one list for
/// each run; nothing where the whole paragraph runs from left to right.
pub(super) fn directions(runs: &[&Run], right_to_left: bool) -> Option<Vec<Vec<bool>>> {
    let characters: Vec<(Class, bool)> = runs
        .iter()
        .flat_map(|run| {
            let language = run.style.line_language == Some(LineLanguage::RightToLeft);
            run.text
                .chars()
                .map(move |character| (class(character), language))
        })
        .collect();
    if !right_to_left
        && characters
            .iter()
            .all(|(class, language)| *class != Class::Right && !language)
    {
        return None;
    }

    // The next letter or digit after each character.
    let mut following: Vec<Option<Class>> = vec![None; characters.len()];
    let mut next = None;
    for (index, (class, _)) in characters.iter().enumerate().rev() {
        following[index] = next;
        if matches!(class, Class::Left | Class::Right | Class::Digit) {
            next = Some(*class);
        }
    }

    let mut letter = None;
    let mut before: Option<bool> = None;
    let mut flat = Vec::with_capacity(characters.len());
    let mut run_starts = runs.iter().scan(0, |start, run| {
        let this = *start;
        *start += run.text.chars().count();
        Some(this)
    });
    let mut run_start = run_starts.next();
    for (index, (class, language)) in characters.iter().enumerate() {
        let starts_run = run_start == Some(index);
        while run_start.is_some_and(|start| start <= index) {
            run_start = run_starts.next();
        }
        let is_right = match class {
            Class::Left => false,
            Class::Right => true,
            Class::Space if !language => !starts_run && before == Some(true),
            _ if !language => false,
            Class::Digit => !(letter == Some(Class::Left) && before == Some(false)),
            _ if following[index].is_none() && letter == Some(Class::Left) => {
                right_to_left || before == Some(true)
            }
            Class::Separator if before == Some(false) => false,
            _ => !(letter == Some(Class::Left) && following[index] == Some(Class::Left)),
        };
        if matches!(class, Class::Left | Class::Right) {
            letter = Some(*class);
        }
        before = Some(is_right);
        flat.push(is_right);
    }

    let mut flat = flat.into_iter();
    Some(
        runs.iter()
            .map(|run| flat.by_ref().take(run.text.chars().count()).collect())
            .collect(),
    )
}

#[cfg(test)]
#[path = "pptx_directions_tests.rs"]
mod tests;
