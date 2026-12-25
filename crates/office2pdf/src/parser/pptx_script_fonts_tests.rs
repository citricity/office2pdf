use super::*;

const THEME: &str = r#"<a:theme xmlns:a="a"><a:themeElements><a:fontScheme name="">
<a:majorFont><a:latin typeface="Georgia"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Hebr" typeface="Times New Roman"/></a:majorFont>
<a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface="Tahoma"/><a:font script="Jpan" typeface="Yu Gothic"/><a:font script="Hang" typeface="Malgun Gothic"/></a:minorFont>
</a:fontScheme></a:themeElements></a:theme>"#;

/// The text and font of each part a run with the given properties splits into.
fn parts(properties: &str, text: &str) -> Vec<(String, String)> {
    let theme = ThemeData {
        script_fonts: Some(parse_theme_script_fonts(THEME)),
        ..parse_theme_xml(THEME)
    };
    let mut style = TextStyle::default();
    let mut typefaces = PptxRunPropertyTypefaces::default();
    let mut reader = Reader::from_str(properties);
    while let Ok(Event::Start(e) | Event::Empty(e)) = reader.read_event() {
        if e.local_name().as_ref() == b"rPr" {
            extract_rpr_attributes(&e, &mut style);
        } else {
            typefaces.apply_typeface(&e, &mut style, &theme);
        }
    }
    style.font_family.get_or_insert("Calibri".to_string());
    let mut runs = Vec::new();
    let run = Run {
        text: text.to_string(),
        style,
        href: None,
        footnote: None,
        inline_box: None,
    };
    push_pptx_run_by_script(&mut runs, run, &theme);
    runs.into_iter()
        .map(|run| {
            assert_eq!(run.style.script_fonts, None);
            let style = run.style;
            let is_east_asian = run
                .text
                .chars()
                .any(|c| matches!(slot(c), Slot::Han | Slot::Hangul));
            let family = if is_east_asian {
                style.east_asian_font_family
            } else {
                style.font_family
            };
            (run.text, family.unwrap_or_default())
        })
        .collect()
}

fn part(text: &str, family: &str) -> (String, String) {
    (text.to_string(), family.to_string())
}

#[test]
fn complex_text_takes_the_stated_font_then_the_themes() {
    let hebrew = "\u{5D0}\u{5D1}";
    assert_eq!(
        parts(r#"<a:rPr lang="he-IL"><a:cs typeface="David"/>"#, hebrew),
        [part(hebrew, "David")]
    );
    // The heading's list has a font for Hebrew, the body's only its own.
    assert_eq!(
        parts(r#"<a:rPr lang="he-IL"><a:cs typeface="+mj-cs"/>"#, hebrew),
        [part(hebrew, "Times New Roman")]
    );
    assert_eq!(
        parts(r#"<a:rPr lang="he-IL">"#, hebrew),
        [part(hebrew, "Tahoma")]
    );
    // The list goes by the run's language, not by its text.
    assert_eq!(
        parts(r#"<a:rPr lang="en-US"><a:cs typeface="+mj-cs"/>"#, hebrew),
        [part(hebrew, "Arial")]
    );
    let thai = "\u{E01}";
    assert_eq!(
        parts(r#"<a:rPr lang="en-US"><a:cs typeface="+mj-cs"/>"#, thai),
        [part(thai, "Leelawadee UI")]
    );
}

#[test]
fn digits_follow_a_complex_language_and_letters_do_not() {
    assert_eq!(
        parts(r#"<a:rPr lang="ar-SA">"#, "ab 12"),
        [part("ab ", "Calibri"), part("12", "Tahoma")]
    );
    assert_eq!(
        parts(r#"<a:rPr lang="en-US">"#, "ab 12"),
        [part("ab 12", "Calibri")]
    );
}

#[test]
fn marks_of_a_right_to_left_language_take_its_font_outside_latin_text() {
    let properties = r#"<a:rPr lang="he-IL"><a:cs typeface="David"/>"#;
    assert_eq!(
        parts(properties, "(\u{5D0}), \u{5D1} ab, cd."),
        [
            part("(\u{5D0}), \u{5D1} ", "David"),
            part("ab, cd", "Calibri"),
            part(".", "David")
        ]
    );
    let hindi = r#"<a:rPr lang="hi-IN"><a:cs typeface="Mangal"/>"#;
    assert_eq!(
        parts(hindi, "\u{915}, \u{916} ab."),
        [part("\u{915}, \u{916}", "Mangal"), part(" ab.", "Calibri")]
    );
}

#[test]
fn east_asian_text_takes_the_font_of_its_language() {
    let (kana, hangul) = ("\u{3042}", "\u{D55C}");
    let english_beside_japanese = r#"<a:rPr lang="en-US" altLang="ja-JP">"#;
    assert_eq!(
        parts(english_beside_japanese, &format!("ab{kana}")),
        [part(&format!("ab{kana}"), "Yu Gothic")]
    );
    assert_eq!(
        parts(r#"<a:rPr lang="ja-JP"><a:ea typeface="SimSun"/>"#, kana),
        [part(kana, "SimSun")]
    );
    // Without a font for the language, PowerPoint goes by the Latin font.
    let english = r#"<a:rPr lang="en-US">"#;
    assert_eq!(parts(english, kana), [part(kana, "MS Gothic")]);
    assert_eq!(parts(english, hangul), [part(hangul, "Malgun Gothic")]);
    let serif = r#"<a:rPr lang="en-US"><a:latin typeface="Times New Roman"/>"#;
    assert_eq!(parts(serif, kana), [part(kana, "Yu Gothic")]);
}

#[test]
fn a_symbol_fonts_codes_take_the_symbol_font() {
    assert_eq!(
        parts(
            r#"<a:rPr lang="en-US"><a:sym typeface="Wingdings"/>"#,
            "a \u{F0E0}"
        ),
        [part("a ", "Calibri"), part("\u{F0E0}", "Wingdings")]
    );
}

#[test]
fn outside_powerpoint_a_run_stays_whole() {
    let run = Run {
        text: "a\u{5D0}".to_string(),
        style: TextStyle::default(),
        href: None,
        footnote: None,
        inline_box: None,
    };
    assert_eq!(split_by_script(run, &parse_theme_xml(THEME)).len(), 1);
}

#[test]
fn underlined_latin_text_names_the_themes_east_asian_font() {
    let theme = THEME.replace(
        r#"<a:ea typeface=""/>"#,
        r#"<a:ea typeface="DejaVu Sans"/>"#,
    );
    let theme = ThemeData {
        script_fonts: Some(parse_theme_script_fonts(&theme)),
        ..parse_theme_xml(&theme)
    };
    let named = |text: &str, underline| {
        let run = Run {
            text: text.to_string(),
            style: TextStyle {
                font_family: Some("Calibri".to_string()),
                underline,
                script_fonts: Some(Box::default()),
                ..TextStyle::default()
            },
            href: None,
            footnote: None,
            inline_box: None,
        };
        split_by_script(run, &theme)[0]
            .style
            .east_asian_font_family
            .clone()
    };
    for text in ["ab", "\u{5D0}\u{5D1}", "\u{2192}"] {
        assert_eq!(named(text, Some(true)).as_deref(), Some("DejaVu Sans"));
    }
    assert_eq!(named("ab", None), None);
}

/// A word whose letters state different languages is one run, or it would lose
/// its kerning where they meet; only a tab goes by its language.
#[test]
fn a_word_in_two_languages_stays_whole() {
    let joined = |parts: &[(&str, &str)]| {
        let mut runs: Vec<Run> = Vec::new();
        for (language, text) in parts {
            let mut start = quick_xml::events::BytesStart::new("a:rPr");
            start.push_attribute(("lang", *language));
            let mut style = TextStyle::default();
            extract_rpr_attributes(&start, &mut style);
            let run = Run {
                text: text.to_string(),
                style,
                href: None,
                footnote: None,
                inline_box: None,
            };
            push_pptx_run(&mut runs, run);
        }
        runs.into_iter()
            .map(|run| (run.text, run.style.number_marks))
            .collect::<Vec<_>>()
    };
    let words = joined(&[("fr-FR", "l"), ("en-US", "\u{2019}"), ("fr-FR", "eau")]);
    assert_eq!(words.len(), 1);
    let comma = joined(&[("en-US", "a"), ("fr-FR", "b\t1,5"), ("en-US", "0")]);
    assert_eq!(comma, [("ab\t1,50".to_string(), Some((',', '\u{202F}')))]);
    let both = joined(&[("en-US", "\t1.5"), ("fr-FR", "\t1,5")]);
    assert_eq!(both.len(), 2);
}
