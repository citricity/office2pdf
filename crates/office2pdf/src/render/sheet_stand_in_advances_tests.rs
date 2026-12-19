use super::*;

#[test]
fn the_covered_characters_are_sorted_and_every_advance_is_set() {
    assert!(COVERED.windows(2).all(|pair| pair[0] < pair[1]));
    for table in [
        &APTOS_NARROW_REGULAR,
        &APTOS_NARROW_BOLD,
        &APTOS_REGULAR,
        &APTOS_BOLD,
    ] {
        assert!(table.iter().all(|advance| *advance > 0));
    }
}

/// Aptos Narrow and Calibri share the 1038-unit digit Excel prices columns
/// on; Aptos's own digits are wider (issue #2640).
#[test]
fn reference_advances_cover_aptos_and_aptos_narrow_only() {
    let digit = |family: &str| reference_advances_em(family, false, "0").expect("a digit")[0];
    assert!((digit("Aptos Narrow") - 1038.0 / 2048.0).abs() < 1e-9);
    assert!(digit("Aptos") > digit("Aptos Narrow"));
    assert!(
        reference_advances_em("Aptos Narrow", true, "Total")
            .is_some_and(|advances| advances.len() == 5)
    );
    assert_eq!(reference_advances_em("Calibri", false, "x"), None);
    assert_eq!(
        reference_advances_em("Aptos Narrow", false, "\u{4E00}"),
        None
    );
}
