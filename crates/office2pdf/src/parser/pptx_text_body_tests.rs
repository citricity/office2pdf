use super::*;

#[test]
fn auto_number_schemes_format_their_numbers() {
    let cases = [
        ("arabicPeriod", 3, "3."),
        ("arabicPlain", 3, "3"),
        ("arabicParenBoth", 12, "(12)"),
        ("alphaLcParenR", 3, "c)"),
        ("alphaLcPeriod", 27, "aa."),
        ("alphaUcPeriod", 28, "BB."),
        ("romanLcPeriod", 49, "xlix."),
        ("romanUcParenBoth", 3, "(III)"),
        ("circleNumDbPlain", 3, "\u{2462}"),
        ("arabicDbPeriod", 3, "\u{FF13}\u{FF0E}"),
        ("ea1ChsPeriod", 23, "\u{4E8C}\u{5341}\u{4E09}."),
        ("ea1JpnKorPlain", 3, "\u{4E09}"),
        ("ea1JpnChsDbPeriod", 3, "\u{4E09}\u{FF0E}"),
        ("arabicDbPlain", 12, "\u{FF11}\u{FF12}"),
        ("arabic1Minus", 3, "ت-"),
        ("arabic2Minus", 3, "ج-"),
        ("hebrew2Minus", 4, "ד-"),
        ("hebrew2Minus", 15, "טו-"),
        ("hebrew2Minus", 1_000_000, "1000000-"),
        ("thaiAlphaPeriod", 4, "ง."),
        ("thaiAlphaParenBoth", 1, "(ก)"),
        ("thaiNumParenR", 12, "๑๒)"),
        ("hindiAlphaPeriod", 2, "आ."),
        ("hindiAlpha1Period", 2, "ख."),
        ("hindiNumPeriod", 4, "४."),
        ("arabicPeriod", u32::MAX, "4294967295."),
    ];
    for (scheme, number, expected) in cases {
        assert_eq!(format_auto_number(scheme, number), expected, "{scheme}");
    }
    // Hostile start numbers stay bounded.
    assert!(format_auto_number("alphaLcPeriod", u32::MAX).len() < 2_000);
    assert!(format_auto_number("romanUcPeriod", u32::MAX).len() < 60);
}

#[test]
fn circled_numbers_of_wingdings_name_that_font_up_to_ten() {
    let marker = |scheme: &str, start_at| {
        let marker = PptxListMarker::Ordered {
            auto_numbering: PptxAutoNumbering {
                level: 0,
                scheme: scheme.to_string(),
                numbering_pattern: None,
                start_at: Some(start_at),
            },
            marker_style: None,
        };
        let marker = Numbering::default()
            .marker(&entry(0, Some(marker), "text"), false)
            .expect("a number");
        (marker.text, marker.style.font_family)
    };
    let wingdings = Some("Wingdings".to_string());
    assert_eq!(
        marker("circleNumWdWhitePlain", 2),
        ("\u{82}".to_string(), wingdings.clone())
    );
    assert_eq!(
        marker("circleNumWdBlackPlain", 10),
        ("\u{95}".to_string(), wingdings)
    );
    assert_eq!(marker("circleNumWdBlackPlain", 11).1, None);
    assert_eq!(
        marker("circleNumDbPlain", 2),
        ("\u{2461}".to_string(), None)
    );
}

fn entry(level: u32, marker: Option<PptxListMarker>, text: &str) -> PptxParagraphEntry {
    let runs = (!text.is_empty())
        .then(|| Run {
            text: text.to_string(),
            style: TextStyle::default(),
            href: None,
            footnote: None,
            inline_box: None,
        })
        .into_iter()
        .collect();
    PptxParagraphEntry {
        paragraph: Paragraph {
            style: ParagraphStyle::default(),
            runs,
        },
        list_marker: marker,
        level,
        paragraph_mark_font_size_pt: None,
        lines_start_together: false,
    }
}

fn numbered(level: u32, scheme: &str, start_at: Option<u32>) -> PptxParagraphEntry {
    let marker = PptxListMarker::Ordered {
        auto_numbering: PptxAutoNumbering {
            level,
            scheme: scheme.to_string(),
            numbering_pattern: None,
            start_at,
        },
        marker_style: None,
    };
    entry(level, Some(marker), "text")
}

fn bulleted(level: u32) -> PptxParagraphEntry {
    let marker = PptxListMarker::Unordered {
        picture: None,
        level,
        marker_text: "*".to_string(),
        marker_style: None,
    };
    entry(level, Some(marker), "text")
}

/// The sequence PowerPoint prints: deeper paragraphs do not interrupt a
/// level's count, anything else at the same level does.
#[test]
fn numbering_goes_on_over_deeper_paragraphs_only() {
    let period = "arabicPeriod";
    let entries = [
        numbered(0, period, None),
        numbered(0, period, None),
        bulleted(1),
        numbered(0, period, None),
        entry(0, None, "plain"),
        numbered(0, period, None),
        entry(1, None, "plain"),
        numbered(0, period, None),
        numbered(1, period, None),
        numbered(1, period, None),
        numbered(0, period, None),
        numbered(1, period, None),
        numbered(0, "alphaLcParenR", None),
        numbered(0, period, None),
        numbered(0, period, Some(5)),
        numbered(0, period, Some(5)),
        PptxParagraphEntry {
            paragraph: Paragraph {
                style: ParagraphStyle::default(),
                runs: Vec::new(),
            },
            ..numbered(0, period, Some(5))
        },
        numbered(0, period, Some(5)),
        entry(0, None, ""),
        numbered(0, period, Some(5)),
    ];
    let body = powerpoint_text_body(&entries, &text::PptxTextBoxSettings::default());
    let markers: Vec<&str> = body
        .paragraphs
        .iter()
        .map(|paragraph| paragraph.marker.as_ref().map_or("", |marker| &marker.text))
        .collect();
    assert_eq!(
        markers,
        [
            "1.", "2.", "*", "3.", "", "1.", "", "2.", "1.", "2.", "3.", "1.", "a)", "1.", "5.",
            "6.", "", "7.", "", "5."
        ]
    );
}

#[test]
fn text_without_size_or_font_takes_the_theme_default() {
    let mut entries = [entry(0, None, "text")];
    let theme = ThemeData {
        minor_font: Some("Calibri".to_string()),
        ..ThemeData::default()
    };
    resolve_default_text_styles(&mut entries, &theme);
    let style = &entries[0].paragraph.runs[0].style;
    assert_eq!(style.font_size, Some(18.0));
    assert_eq!(style.font_family.as_deref(), Some("Calibri"));
    assert_eq!(entries[0].paragraph_mark_font_size_pt, Some(18.0));
}
