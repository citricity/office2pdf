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
        assert_eq!(printed_family("Cambria"), "Cambria");
        assert_eq!(printed_family("Garamond"), "Sarmond");
        assert_eq!(printed_family("Segoe UI Semibold"), "Segoe UI");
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
    assert_eq!(printed(&["Calibri"]), "Segoe UI");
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
