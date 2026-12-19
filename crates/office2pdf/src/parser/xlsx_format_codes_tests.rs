use super::*;

#[test]
fn weekday_and_year_codes_are_written_as_known_ones() {
    assert_eq!(with_known_date_codes("aaa"), "ddd");
    assert_eq!(with_known_date_codes("aaaa"), "dddd");
    assert_eq!(with_known_date_codes("ddd aaa"), "ddd ddd");
    assert_eq!(with_known_date_codes("e"), "yyyy");
    assert_eq!(with_known_date_codes("ee"), "yyyy");
    // Quoted text, AM/PM, General and an exponent stay as they are.
    assert_eq!(
        with_known_date_codes(r#"h AM/PM "aaa""#),
        r#"h AM/PM "aaa""#
    );
    assert_eq!(with_known_date_codes("General"), "General");
    assert_eq!(with_known_date_codes("0.0E+00"), "0.0E+00");
}

#[test]
fn irregular_decimals_print_their_significant_digits_then_the_zeros_past_them() {
    let cases: [(f64, &str, &str); 12] = [
        (1234.5, "#.##0", "1234.50"),
        (0.5, "#.##0", ".50"),
        (1234567.891, "#.##0", "1234567.891"),
        (12.0, "#.##0", "12.0"),
        (0.0, "#.##0", ".0"),
        (0.5, "0.#00", "0.500"),
        (12.0, "#.0#0", "12.00"),
        (1.25, "0.#0#", "1.25"),
        (1.125, "0.###0", "1.1250"),
        (1.125, "#.#0", "1.13"),
        (0.5, "#.#0", ".50"),
        (1234.56, "#,###.00", "1,234.56"),
    ];
    for (value, format, expected) in cases {
        assert_eq!(
            irregular_decimal_text(value, format).as_deref(),
            Some(expected),
            "{value} {format}"
        );
    }
    // Plain decimals stay with the dependency.
    assert_eq!(irregular_decimal_text(1.5, "0.00"), None);
    assert_eq!(irregular_decimal_text(1.5, "0.0#"), None);
}

#[test]
fn a_grouped_or_padded_percentage_keeps_its_integer_pattern() {
    assert_eq!(
        grouped_percent_text(0.1234, "0,00%").as_deref(),
        Some("012%")
    );
    assert_eq!(grouped_percent_text(0.5, "0,00%").as_deref(), Some("050%"));
    assert_eq!(
        grouped_percent_text(12.3456, "0,00%").as_deref(),
        Some("1,235%")
    );
    assert_eq!(
        grouped_percent_text(12.3456, "#,##0.0%").as_deref(),
        Some("1,234.6%")
    );
    assert_eq!(grouped_percent_text(1.065, "000%").as_deref(), Some("107%"));
    assert_eq!(grouped_percent_text(0.25, "0%"), None);
    assert_eq!(grouped_percent_text(0.25, "0.0%"), None);
}

#[test]
fn a_proper_fraction_keeps_the_space_after_a_blank_integer() {
    assert!(keeps_blank_integer_space(0.25, "# ?/?"));
    assert!(!keeps_blank_integer_space(3.25, "# ?/?"));
    assert!(!keeps_blank_integer_space(0.25, "?/?"));
}

#[test]
fn a_negative_time_prints_signed_in_the_1904_date_system() {
    let time: f64 = 2.0 / 24.0 + 3.0 / 1440.0 + 4.0 / 86_400.0;
    assert_eq!(
        time_text(-time, "[h]:mm:ss.000", true),
        Some(Some("-2:03:04.000".to_string()))
    );
    assert_eq!(
        time_text(-time, "mm:ss", true),
        Some(Some("-03:04".to_string()))
    );
    assert_eq!(time_text(-time, "[h]:mm:ss.000", false), Some(None));
    // `mm` after the elapsed minutes is the month: left to the formatter.
    assert_eq!(time_text(time, r#"[m]" [min, "mm"]""#, false), None);
}
