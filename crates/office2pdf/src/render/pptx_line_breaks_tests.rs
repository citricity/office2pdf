use super::*;

const ALL: LineBreakRules = LineBreakRules {
    breaks_words: Some(true),
    keeps_marks: Some(true),
    hangs_marks: Some(true),
    justification: None,
};

/// How each character after the first joins the one before it.
fn joins(text: &str, language: LineLanguage, rules: LineBreakRules) -> Vec<Join> {
    let mut breaks = LineBreaks::new(rules);
    let characters: Vec<char> = text.chars().collect();
    let mut joins = Vec::new();
    for (index, character) in characters.iter().enumerate() {
        if *character == ' ' {
            breaks.gap();
            continue;
        }
        let next = characters.get(index + 1).copied();
        joins.push(breaks.join(&character.to_string(), language, next));
    }
    joins.remove(0);
    joins
}

#[test]
fn each_language_has_its_own_marks() {
    use Join::{Free, Hanging, Kept};
    for (language, character, expected) in [
        (LineLanguage::Korean, '가', [Hanging, Hanging, Kept, Free]),
        (LineLanguage::Japanese, 'あ', [Hanging, Kept, Kept, Free]),
        (
            LineLanguage::SimplifiedChinese,
            '一',
            [Hanging, Hanging, Free, Kept],
        ),
        (
            LineLanguage::TraditionalChinese,
            '一',
            [Hanging, Hanging, Free, Kept],
        ),
        (LineLanguage::Other, '가', [Free; 4]),
    ] {
        for (mark, expected) in ['.', '!', '%', '…'].into_iter().zip(expected) {
            let text = format!("{character}{mark}{character}");
            assert_eq!(
                joins(&text, language, ALL)[0],
                expected,
                "{language:?} {mark}"
            );
        }
    }
}

#[test]
fn an_opening_mark_takes_the_next_character_along() {
    for language in [
        LineLanguage::Korean,
        LineLanguage::Japanese,
        LineLanguage::SimplifiedChinese,
    ] {
        assert_eq!(joins("一(一", language, ALL), [Join::Free, Join::Kept]);
    }
}

#[test]
fn a_mark_before_another_does_not_hang() {
    let joined = joins("あ。」あ", LineLanguage::Japanese, ALL);
    assert_eq!(joined, [Join::Kept, Join::Kept, Join::Free]);
}

#[test]
fn the_paragraph_can_turn_each_rule_off() {
    let without = |change: fn(&mut LineBreakRules)| {
        let mut rules = ALL;
        change(&mut rules);
        rules
    };
    let japanese = |rules| joins("あ.あ", LineLanguage::Japanese, rules)[0];
    assert_eq!(
        japanese(without(|rules| rules.hangs_marks = Some(false))),
        Join::Kept
    );
    assert_eq!(
        japanese(without(|rules| rules.keeps_marks = Some(false))),
        Join::Hanging
    );
    assert_eq!(
        japanese(without(|rules| {
            rules.keeps_marks = Some(false);
            rules.hangs_marks = Some(false);
        })),
        Join::Free
    );
}

#[test]
fn hangul_breaks_at_spaces_unless_words_may_break() {
    let whole = LineBreakRules::default();
    assert_eq!(
        joins("가나 다라", LineLanguage::Korean, whole),
        [Join::Kept, Join::Free, Join::Kept]
    );
    assert_eq!(
        joins("가나 다라", LineLanguage::Korean, ALL),
        [Join::Free; 3]
    );
    assert_eq!(joins("あい", LineLanguage::Japanese, whole), [Join::Free]);
}

#[test]
fn a_language_is_read_from_its_tag() {
    for (tag, language) in [
        ("ko-KR", LineLanguage::Korean),
        ("ja", LineLanguage::Japanese),
        ("zh-CN", LineLanguage::SimplifiedChinese),
        ("zh-Hant-HK", LineLanguage::TraditionalChinese),
        ("en-US", LineLanguage::Other),
        ("", LineLanguage::Other),
    ] {
        assert_eq!(LineLanguage::of_tag(tag), language, "{tag}");
    }
}
