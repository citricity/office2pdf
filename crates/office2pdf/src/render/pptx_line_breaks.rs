//! Which characters PowerPoint keeps together at the edge of a line.
//!
//! Measured with some 1,300 one-line boxes exported by PowerPoint 16 for
//! Windows, one mark at a time after a line's worth of East Asian text:
//!
//! - A run's language decides: Korean, Japanese and the two Chinese scripts
//!   each have their own marks. In any other language there are none.
//! - `latinLnBrk` lets words break anywhere. In Korean text the words are the
//!   Hangul ones, which otherwise break only at spaces; in other text they are
//!   the Latin ones.
//! - `eaLnBrk` keeps closing marks off the start of a line and opening marks
//!   off its end, by moving a neighbour with them.
//! - `hangingPunct` lets a closing mark stand past the edge, unless another
//!   closing mark follows it.

use crate::ir::{LineBreakRules, LineLanguage};

/// The marks one language keeps from a line's edges.
struct Marks {
    /// Never first on a line.
    closing: &'static str,
    /// Never first on a line, and allowed past the end of one.
    hanging: &'static str,
    /// Never last on a line.
    opening: &'static str,
}

const SMALL_KANA: &str = "ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ";

fn marks(language: LineLanguage) -> Option<Marks> {
    const CHINESE_HANGING: &str = "!),.:;?]}、。，：；？！）〕］｝〉》」』】’”";
    Some(match language {
        LineLanguage::Korean => Marks {
            closing: "%>℃°％￠",
            hanging: "!),.:;?]}、。，．：；？！）〕］｝〉》」』】’”",
            opening: "$(<[\\{（〔［｛〈《「『【‘“￥＄",
        },
        LineLanguage::Japanese => Marks {
            closing: "!%):;?]}・：；？！）〕］｝〉》」』】’”゛゜ヽヾゝゞー々℃°′″％￠",
            hanging: ",.、。，．",
            opening: "$([\\{（〔［｛〈《「『【‘“￥＄",
        },
        LineLanguage::SimplifiedChinese => Marks {
            closing: "…—～々．·",
            hanging: CHINESE_HANGING,
            opening: "([{（〔［｛〈《「『【‘“．·",
        },
        LineLanguage::TraditionalChinese => Marks {
            closing: "．…‥—′–·",
            hanging: CHINESE_HANGING,
            opening: "([{（〔〈《「『【‘“",
        },
        LineLanguage::RightToLeft | LineLanguage::Other => return None,
    })
}

/// How a word sits against what is before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Join {
    /// The line may break between them.
    Free,
    /// They stay on one line.
    Kept,
    /// They stay on one line, past its end if need be.
    Hanging,
}

/// Reads a paragraph's words in order and says how each joins the last.
#[derive(Default)]
pub(super) struct LineBreaks {
    rules: LineBreakRules,
    /// Whether a word came before with nothing in between.
    follows_word: bool,
    after_opening: bool,
    after_whole_hangul: bool,
}

impl LineBreaks {
    pub(super) fn new(rules: LineBreakRules) -> Self {
        Self {
            rules,
            ..Self::default()
        }
    }

    /// Something between words: a space, a tab, a line break.
    pub(super) fn gap(&mut self) {
        (
            self.follows_word,
            self.after_opening,
            self.after_whole_hangul,
        ) = (false, false, false);
    }

    /// Whether a word that is too long for the rest of a line starts there
    /// all the same.
    pub(super) fn breaks_words(&self, language: LineLanguage) -> bool {
        self.rules.breaks_words == Some(true) && language != LineLanguage::Korean
    }

    /// How `word` joins the one before; `next` is the character after it.
    pub(super) fn join(&mut self, word: &str, language: LineLanguage, next: Option<char>) -> Join {
        let marks = marks(language);
        let one_of = |set: fn(&Marks) -> &'static str, character: Option<char>| {
            character.is_some_and(|character| {
                marks
                    .as_ref()
                    .is_some_and(|marks| set(marks).contains(character))
            })
        };
        let is_hanging = |character| one_of(|marks| marks.hanging, character);
        let is_closing = |character: Option<char>| {
            one_of(|marks| marks.closing, character)
                || is_hanging(character)
                || language == LineLanguage::Japanese
                    && character.is_some_and(|character| SMALL_KANA.contains(character))
        };

        // Marks in Hangul that breaks only at spaces are part of its words.
        let whole_words = language == LineLanguage::Korean && self.rules.breaks_words != Some(true);
        let keeps_marks = self.rules.keeps_marks != Some(false) && !whole_words;
        let hangs_marks = self.rules.hangs_marks != Some(false) && !whole_words;
        let is_whole_hangul = whole_words && word.chars().any(is_hangul);

        let first = word.chars().next();
        let join = if !self.follows_word {
            Join::Free
        } else if hangs_marks
            && word.chars().nth(1).is_none()
            && is_hanging(first)
            && !is_closing(next)
        {
            Join::Hanging
        } else if keeps_marks && is_closing(first)
            || self.after_opening
            || self.after_whole_hangul
            || is_whole_hangul
        {
            Join::Kept
        } else {
            Join::Free
        };
        self.follows_word = true;
        self.after_opening = keeps_marks && one_of(|marks| marks.opening, word.chars().next_back());
        self.after_whole_hangul = is_whole_hangul;
        join
    }
}

fn is_hangul(character: char) -> bool {
    matches!(
        character as u32,
        0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF
    )
}

#[cfg(test)]
#[path = "pptx_line_breaks_tests.rs"]
mod tests;
