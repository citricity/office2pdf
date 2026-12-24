use super::*;

fn style(family: &str, bold: bool) -> TextStyle {
    TextStyle {
        font_family: Some(family.to_string()),
        font_size: Some(11.0),
        bold: Some(bold),
        ..TextStyle::default()
    }
}

/// A sheet run named Aptos Narrow but painted by a wider stand-in (Calibri's
/// advances for `Mm`, 1.4% and 26% wider than Aptos Narrow's) reserves
/// Aptos Narrow's rounded width, so it wraps and spills where Windows Excel
/// does (issue #2640).
#[test]
fn a_stand_in_painted_aptos_narrow_run_reserves_aptos_narrow_width() {
    let text = "Mm";
    let calibri_em: [f64; 2] = [1751.0 / 2048.0, 1636.0 / 2048.0];
    let reserved: Vec<f64> =
        stand_in_reserved_advances_em(&style("Aptos Narrow", false), text, &calibri_em);
    let aptos_narrow: Vec<f64> =
        crate::render::sheet_stand_in_advances::reference_advances_em("Aptos Narrow", false, text)
            .expect("Aptos Narrow covers Basic Latin");
    assert_eq!(reserved, aptos_narrow);

    let unit_pt: Option<f64> = Some(72.0 / 600.0);
    let tracking_pt: f64 = reservation_tracking_pt(&calibri_em, &reserved, 11.0, 1.0, unit_pt)
        .expect("the stand-in is wider, so the run is corrected");
    let reserved_first_gap_pt: f64 = sheet_glyph_advance_pt(aptos_narrow[0], 11.0, 1.0, unit_pt);
    assert!(
        (calibri_em[0] * 11.0 + tracking_pt - reserved_first_gap_pt).abs() < 1e-9,
        "the first origin step is Aptos Narrow's rounded advance"
    );
    assert!(tracking_pt < 0.0);
}

/// A face with no reference table, or text outside it, keeps the painted
/// advances: the reservation is then the grid rounding alone.
#[test]
fn a_run_without_reference_advances_reserves_its_painted_width() {
    let painted: [f64; 2] = [0.5, 0.25];
    for (family, text) in [("Calibri", "ab"), ("Aptos Narrow", "\u{4E00}\u{4E01}")] {
        assert_eq!(
            stand_in_reserved_advances_em(&style(family, false), text, &painted),
            painted.to_vec(),
            "{family}"
        );
    }
}
