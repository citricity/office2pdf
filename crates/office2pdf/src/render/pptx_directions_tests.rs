use super::*;
use crate::ir::TextStyle;

fn run(text: &str, language: LineLanguage) -> Run {
    Run {
        text: text.to_string(),
        style: TextStyle {
            line_language: Some(language),
            ..TextStyle::default()
        },
        href: None,
        footnote: None,
        inline_box: None,
    }
}

/// `<` for each character that runs from right to left, `>` for the others.
fn drawn(runs: &[(&str, LineLanguage)], right_to_left: bool) -> String {
    let runs: Vec<Run> = runs
        .iter()
        .map(|(text, language)| run(text, *language))
        .collect();
    let runs: Vec<&Run> = runs.iter().collect();
    directions(&runs, right_to_left).map_or("plain".to_string(), |directions| {
        directions
            .iter()
            .flatten()
            .map(|back| if *back { '<' } else { '>' })
            .collect()
    })
}

const LEFT: LineLanguage = LineLanguage::Other;
const RIGHT: LineLanguage = LineLanguage::RightToLeft;

#[test]
fn text_from_left_to_right_needs_no_directions() {
    assert_eq!(drawn(&[("abc, 12 (d)", LEFT)], false), "plain");
    assert_eq!(drawn(&[("abc, 12", LEFT)], true), ">>>>>>>");
}

#[test]
fn marks_and_digits_of_a_language_from_left_to_right_run_that_way() {
    assert_eq!(drawn(&[("אב גד abc.", LEFT)], false), "<<<<<<>>>>");
    assert_eq!(
        drawn(&[("\"abc\" אב 12.5%", LEFT)], false),
        ">>>>>><<<>>>>>"
    );
    assert_eq!(drawn(&[("אב, גד", LEFT)], false), "<<>><<");
}

#[test]
fn marks_and_digits_of_a_language_from_right_to_left_run_that_way() {
    assert_eq!(drawn(&[("abc אב", RIGHT)], false), ">>><<<");
    assert_eq!(drawn(&[("123 אב", RIGHT)], false), "<<<<<<");
    assert_eq!(drawn(&[("12 - 34", RIGHT)], false), "<<<<<<<");
    assert_eq!(
        drawn(&[("\"abc\" אב 12.5%", RIGHT)], false),
        "<>>><<<<<<<<<<"
    );
    // Between letters from left to right they do not, nor does a comma that
    // follows one.
    assert_eq!(drawn(&[("abc, def. (g)", RIGHT)], false), ">>>>>>>>>>>>>");
    assert_eq!(drawn(&[("אב abc, 12. ג", RIGHT)], false), "<<<>>>><<<<<<");
}

#[test]
fn the_last_marks_after_a_word_follow_the_paragraph() {
    assert_eq!(drawn(&[("אב (abc)", RIGHT)], false), "<<<<>>>>");
    assert_eq!(drawn(&[("אב abc.", RIGHT)], true), "<<<>>><");
}

#[test]
fn a_run_starts_over_with_its_own_language() {
    assert_eq!(
        drawn(&[("אב", RIGHT), (" 12 ", LEFT), ("גד", RIGHT)], true),
        "<<>>>><<"
    );
    assert_eq!(
        drawn(&[("אב. ", RIGHT), ("abc", LEFT), (" (12)", RIGHT)], true),
        "<<<<>>><<<<<"
    );
}

#[test]
fn an_empty_run_does_not_shift_the_others() {
    assert_eq!(
        drawn(&[("אב", LEFT), ("", LEFT), (" c", LEFT)], false),
        "<<>>"
    );
}
