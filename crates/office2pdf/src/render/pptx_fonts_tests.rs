use super::*;

#[test]
fn a_font_nobody_has_prints_in_calibri() {
    let context = crate::render::font_context::FontSearchContext::for_test(
        Vec::new(),
        &["Arial", "Calibri"],
        &[],
        &[],
    );
    crate::render::font_subst::with_font_search_context(Some(&context), || {
        assert_eq!(printed_family("Nobody Has This"), "Calibri");
        assert_eq!(printed_family("Lato"), "Calibri");
        assert_eq!(printed_family("Arial"), "Arial");
        // Missing here, but a Windows font: its own substitutes stand in.
        assert_eq!(printed_family("Cambria"), "Sarbria");
        assert_eq!(printed_family("Cambria Math"), "Sarbria Math");
        assert_eq!(printed_family("Constantia"), "Sarstantia");
        assert_eq!(printed_family("Garamond"), "Sarmond");
        assert_eq!(printed_family("Georgia"), "Sarorgia");
        assert_eq!(printed_family("Arial Narrow"), "Sarrow");
        assert_eq!(printed_family("Palatino"), "Sarlatino");
        assert_eq!(printed_family("Segoe UI Semibold"), "Selawik Semibold");
        assert_eq!(printed_family("Segoe UI Heavy"), "Sargoe");
        assert!(is_stand_in("Selawik Light", "Segoe UI Semilight"));
        assert!(!is_stand_in("Selawik Light", "Segoe UI"));
        assert_eq!(printed_family("Wingdings 2"), "Wingdings 2");
        assert_eq!(printed_family("Helvetica Neue"), "Arial");
        assert_eq!(printed_family("맑은 고딕"), "Malgun Gothic");
        assert_eq!(printed_family("Futura Medium"), "Century Gothic");
        assert_eq!(printed_family("Monaco"), "Calibri");
        assert_eq!(printed_family("DejaVu Sans"), "Verdana");
    });
}

#[test]
fn an_indic_font_nobody_has_prints_as_near_as_the_machine_can() {
    let printed = |fonts: &[&str]| {
        let context =
            crate::render::font_context::FontSearchContext::for_test(Vec::new(), fonts, &[], &[]);
        crate::render::font_subst::with_font_search_context(Some(&context), || {
            printed_family("Poppins").to_string()
        })
    };
    assert_eq!(printed(&["Nirmala UI"]), "Nirmala UI");
    assert_eq!(printed(&["Calibri"]), "Sargoe");
}

#[test]
fn an_east_asian_font_nobody_has_prints_in_powerpoints_usual_one() {
    let context = crate::render::font_context::FontSearchContext::for_test(
        Vec::new(),
        &["Arial", "SimSun"],
        &[],
        &[],
    );
    crate::render::font_subst::with_font_search_context(Some(&context), || {
        assert_eq!(printed_east_asian_family("Nobody Has This"), "MS Gothic");
        assert_eq!(printed_east_asian_family("MS Mincho"), "Yu Gothic");
        assert_eq!(printed_east_asian_family("SimSun"), "SimSun");
        assert_eq!(printed_east_asian_family("新細明體"), "Microsoft JhengHei");
    });
}

#[test]
fn a_light_font_is_made_bold_by_an_outline() {
    let style = |family: &str, bold| TextStyle {
        font_family: Some(family.to_string()),
        bold: Some(bold),
        ..TextStyle::default()
    };
    assert_eq!(
        synthetic_bold_pt(&style("Calibri Light", true), 35.0),
        Some(1.0)
    );
    assert_eq!(
        synthetic_bold_pt(&style("Calibri Light", false), 35.0),
        None
    );
    assert_eq!(synthetic_bold_pt(&style("Calibri", true), 35.0), None);
}

#[test]
fn a_light_face_made_bold_sets_narrower() {
    assert_eq!(synthetic_bold_advance("Calibri Light"), 0.982);
    assert_eq!(synthetic_bold_advance("Arial Black"), 1.0);
}

#[test]
fn the_underline_of_a_missing_east_asian_font_is_its_stand_ins() {
    let rules = |family: &str| match family {
        "Verdana" => Some([0.0879, 0.0586, 0.3, 0.1]),
        "Yu Gothic" => Some([0.2, 0.06, 0.3, 0.1]),
        _ => None,
    };
    assert_eq!(underline_em("DejaVu Sans", rules), [0.0879, 0.0586]);
    assert_eq!(underline_em("Yu Gothic", rules), [0.2, 0.06]);
    // Measured, for a machine without the font.
    assert_eq!(underline_em("SimSun", rules), [0.0859, 0.0469]);
    assert_eq!(underline_em("No Such Font", rules), [0.1133, 0.0654]);
}

/// A font that stands in for one this machine lacks has rules of its own.
#[test]
fn a_measured_underline_comes_before_a_substitutes() {
    let context = crate::render::font_context::FontSearchContext::for_test(
        Vec::new(),
        &["NSimSun"],
        &[],
        &[],
    );
    crate::render::font_subst::with_font_search_context(Some(&context), || {
        let substitutes = |_: &str| Some([0.3, 0.2, 0.3, 0.1]);
        assert_eq!(underline_em("SimSun", substitutes), [0.0859, 0.0469]);
        assert_eq!(underline_em("NSimSun", substitutes), [0.3, 0.2]);
    });
}

#[test]
fn a_font_of_linux_prints_as_on_windows_even_where_it_is_installed() {
    let installed = ["Calibri", "Noto Serif Hebrew", "Carlito", "OpenSymbol"];
    let printed = |supplied: &[&str]| {
        let context = crate::render::font_context::FontSearchContext::for_test(
            Vec::new(),
            &installed,
            &[],
            supplied,
        );
        crate::render::font_subst::with_font_search_context(Some(&context), || {
            installed.map(|family| printed_family(family).to_string())
        })
    };
    assert_eq!(printed(&[]), ["Calibri"; 4]);
    assert_eq!(printed(&["Noto Serif Hebrew"])[1], "Noto Serif Hebrew");
}

#[test]
fn hebrew_takes_the_letters_made_for_a_font_that_is_missing() {
    let stand_ins = ["Sarvrit", "Sarvrit Text", "Sarvrit Serif"];
    let drawn = |installed: &[&str], family: &str, text: &str| {
        let fonts = [&stand_ins, installed].concat();
        let context =
            crate::render::font_context::FontSearchContext::for_test(Vec::new(), &fonts, &[], &[]);
        crate::render::font_subst::with_font_search_context(Some(&context), || {
            hebrew_stand_in(family, text)
        })
    };
    let shalom = "\u{05E9}\u{05DC}\u{05D5}\u{05DD}";
    assert_eq!(drawn(&[], "Calibri", shalom), Some("Sarvrit Text"));
    assert_eq!(drawn(&[], "Times New Roman", shalom), Some("Sarvrit Serif"));
    assert_eq!(drawn(&[], "Garamond", shalom), Some("Sarvrit"));
    assert_eq!(drawn(&[], "Calibri", "Hello"), None);
    assert_eq!(drawn(&["Calibri"], "Calibri", shalom), None);
    assert_eq!(drawn(&["Arial"], "Garamond", shalom), None);
}

#[test]
fn a_missing_east_asian_font_keeps_its_widths() {
    let of = |installed: &[&str], family: &str, bold| {
        let style = TextStyle {
            bold: Some(bold),
            italic: Some(true),
            ..TextStyle::default()
        };
        let context = crate::render::font_context::FontSearchContext::for_test(
            Vec::new(),
            installed,
            &[],
            &[],
        );
        crate::render::font_subst::with_font_search_context(Some(&context), || {
            let widened = east_asian_advance(family, "\u{D55C}") > 1.0;
            (missing_ascii_advances(family, &style), widened)
        })
    };
    let table = |name: &str| Some(name.to_string());
    assert_eq!(
        of(&[], "Malgun Gothic", true),
        (table("malgun gothic bold"), true)
    );
    assert_eq!(of(&["Malgun Gothic"], "Malgun Gothic", true), (None, false));
    assert_eq!(of(&[], "SimSun", true), (table("simsun"), false));
    assert_eq!(
        of(&[], "Verdana", true),
        (table("verdana bold italic"), false)
    );
    assert_eq!(of(&[], "Calibri", false), (None, false));
    // A family of one weight has an italic, but no bold of its own.
    assert_eq!(
        of(&[], "Segoe UI Semibold", true),
        (table("segoe ui semibold italic"), false)
    );
}

#[test]
fn a_bundled_symbol_font_draws_its_own_codes() {
    for (family, code) in [("Wine Wingdings", '\u{F0A7}'), ("Wine Symbol", '\u{F0B7}')] {
        let stand_ins = &crate::bundled_fonts::SLIDE_STAND_INS;
        let stand_in = stand_ins.iter().find(|font| font.family == family);
        let font = &stand_in.expect("a bundled stand-in").fonts()[0];
        let instance = crate::render::pdf::measured_instance(font);
        assert!(instance.ttf().glyph_index(code).is_some(), "{family}");
    }
}

/// The layout would fail on a name that its table lacks.
#[test]
fn every_listed_font_has_its_letters_in_the_layout() {
    let layout = include_str!("pptx_text_layout.typ");
    for (name, faces) in ASCII_ADVANCES {
        let suffixes: &[&str] = match faces {
            Faces::One => &[""],
            Faces::Italic => &["", " italic"],
            Faces::Bold => &["", " bold"],
            Faces::BoldAndItalic => &["", " bold", " italic", " bold italic"],
        };
        for suffix in suffixes {
            let entry = format!("\n  \"{name}{suffix}\": (");
            assert_eq!(layout.matches(&entry).count(), 1, "{name}{suffix}");
        }
    }
}

#[test]
fn korean_text_that_names_a_font_without_it_prints_in_malgun_gothic() {
    let printed = |named| korean_family(named, "\u{D55C}\u{AE00}");
    assert_eq!(printed("Cambria"), Some("Malgun Gothic"));
    assert_eq!(printed("Batang"), None);
    let mixed = korean_family("Cambria", "\u{97D3}\u{D55C}");
    assert_eq!(mixed, Some("Malgun Gothic"));
    assert_eq!(korean_family("Cambria", "Hello"), None);
}

#[test]
fn a_script_of_a_missing_font_is_drawn_in_noto_at_the_windows_fonts_width() {
    let context = |fonts: &[&str]| {
        crate::render::font_context::FontSearchContext::for_test(Vec::new(), fonts, &[], &[])
    };
    let stand_in = |family: &str, text: &str| {
        script_stand_in(family, text).map(|font| (font.family, font.windows, font.scale))
    };
    let noto = [
        "Noto Naskh Arabic",
        "Noto Sans Arabic",
        "Noto Sans Thai",
        "Noto Sans Devanagari",
        "Noto Sans Hebrew",
    ];
    crate::render::font_subst::with_font_search_context(Some(&context(&noto)), || {
        let arabic = "\u{645}\u{631}";
        assert_eq!(
            stand_in("Calibri", arabic),
            Some(("Noto Naskh Arabic", "Calibri", [0.912, 0.907]))
        );
        // Times New Roman and any other font print Arabic as Arial does.
        for family in ["Arial", "Times New Roman", "", "Nobody Has This"] {
            assert_eq!(
                stand_in(family, arabic).map(|font| font.1),
                Some("Arial"),
                "{family}"
            );
        }
        assert_eq!(
            stand_in("Tahoma", "\u{0E01}").map(|font| font.0),
            Some("Noto Sans Thai")
        );
        assert_eq!(
            stand_in("Arial", "\u{0E01}").map(|font| font.1),
            Some("Leelawadee UI")
        );
        assert_eq!(
            stand_in("Arial", "\u{0915}").map(|font| font.1),
            Some("Nirmala UI")
        );
        // Hebrew letters are made for Arial; Tahoma's are not.
        assert_eq!(stand_in("Arial", "\u{05D0}"), None);
        assert!(stand_in("Tahoma", "\u{05D0}").is_some());
        // Bengali has no font here, and Latin needs none.
        assert_eq!(stand_in("Arial", "\u{0995}"), None);
        assert_eq!(stand_in("Arial", "abc"), None);
        assert_eq!(stand_in("Arial", ""), None);
    });
    let windows = [&noto[..], &["Arial", "Leelawadee UI", "Nirmala UI"]].concat();
    crate::render::font_subst::with_font_search_context(Some(&context(&windows)), || {
        assert_eq!(stand_in("Arial", "\u{645}"), None);
        assert_eq!(stand_in("Arial", "\u{0E01}"), None);
        assert_eq!(stand_in("Arial", "\u{0915}"), None);
    });
}

#[test]
fn the_name_of_a_face_prints_its_family() {
    let context = crate::render::font_context::FontSearchContext::for_test(
        Vec::new(),
        &["Arial", "Calibri", "Verdana", "Georgia"],
        &[],
        &[],
    );
    crate::render::font_subst::with_font_search_context(Some(&context), || {
        for (name, printed) in [
            ("Arial MT", "Arial"),
            ("ArialMT", "Arial"),
            ("Arial-BoldMT", "Arial"),
            ("Arial,Bold", "Arial"),
            ("Arial, sans-serif", "Arial"),
            ("ArialNarrow", "Arial"),
            ("HelveticaNeue-Light", "Arial"),
            ("Helvetica-Bold", "Arial"),
            ("TimesNewRomanPS-BoldMT", "Times New Roman"),
            ("Times New Roman,Bold", "Times New Roman"),
            ("Times-Roman", "Times New Roman"),
            ("CourierNewPSMT", "Courier New"),
            ("Verdana-Bold", "Verdana"),
            ("Georgia-Bold", "Georgia"),
            ("Calibri-Light", "Calibri"),
            // Of these PowerPoint knows nothing.
            ("TrebuchetMS-Bold", "Calibri"),
            ("CenturyGothic", "Calibri"),
            ("OpenSans-Regular", "Calibri"),
            ("-", "Calibri"),
            (",", "Calibri"),
            ("", "Calibri"),
        ] {
            assert_eq!(printed_family(name), printed, "{name}");
        }
        for (name, printed, is_bold) in [
            ("Arial Bold", "Arial", true),
            ("Verdana Bold", "Verdana", true),
            ("Helvetica Neue Bold", "Arial", false),
            ("Lato Bold", "Calibri", false),
            (" bold", "Calibri", false),
        ] {
            assert_eq!(printed_family(name), printed, "{name}");
            assert_eq!(is_missing_bold_face(name), is_bold, "{name}");
        }
        // Families of their own.
        for name in ["Arial Black", "Arial Narrow"] {
            assert_ne!(printed_family(name), "Arial", "{name}");
        }
    });
}

#[test]
fn an_unknown_segoe_ui_prints_in_what_stands_in_for_segoe_ui() {
    let context = |families: &[&str]| {
        crate::render::font_context::FontSearchContext::for_test(Vec::new(), families, &[], &[])
    };
    let (server, windows) = (context(&["Calibri"]), context(&["Calibri", "Segoe UI"]));
    crate::render::font_subst::with_font_search_context(Some(&server), || {
        assert_eq!(printed_family("Segoe UI Black"), "Sargoe");
        assert_eq!(printed_family("Segoe UI Nobody Has"), "Sargoe");
    });
    crate::render::font_subst::with_font_search_context(Some(&windows), || {
        assert_eq!(printed_family("Segoe UI Black"), "Segoe UI");
    });
}
