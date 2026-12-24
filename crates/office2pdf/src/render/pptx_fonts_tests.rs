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
        assert_eq!(printed_family("Garamond"), "Times New Roman");
        assert_eq!(printed_family("Segoe UI Semibold"), "Segoe UI");
        assert_eq!(printed_family("Wingdings"), "Wingdings");
        assert_eq!(printed_family("Helvetica Neue"), "Arial");
        assert_eq!(printed_family("맑은 고딕"), "맑은 고딕");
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
