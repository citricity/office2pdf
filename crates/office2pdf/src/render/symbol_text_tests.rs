use super::*;

#[test]
fn only_the_codes_powerpoint_names_change() {
    let (text, offsets) = reading("Wingdings", "\u{F0A7}\u{F0A8} \u{F0E0}").unwrap();
    assert_eq!(text, "\u{25AA}\u{F0A8} \u{2192}");
    assert_eq!(offsets, [0, 0, 0, 3, 3, 3, 6, 7, 7, 7, 10]);
    // Typed text means the same glyphs.
    assert_eq!(
        reading("Wingdings", "\u{E0} a").unwrap().0,
        "\u{2192} \u{F061}"
    );
    // A bracket is one byte where its code was three.
    let (text, offsets) = reading("Symbol", "\u{F028}\u{F061}").unwrap();
    assert_eq!(text, "(\u{F061}");
    assert_eq!(offsets, [0, 0, 0, 1, 1, 1, 4]);
}

#[test]
fn other_fonts_and_codes_keep_their_text() {
    assert_eq!(reading("Wingdings 2", "\u{F0A7}"), None);
    assert_eq!(reading("Symbol", "\u{F061}"), None);
}
