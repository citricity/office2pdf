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
    // `mm` after the elapsed minutes is the month.
    assert_eq!(
        time_text(time, r#"[m]" [min, "mm"]""#, false),
        Some(Some("123 [min, 01]".to_string()))
    );
}

#[test]
fn time_codes_beside_elapsed_ones_read_as_windows_excel_reads_them() {
    // 2:03:07.2 and 1234 days 13:37:37.92, probed with `TEXT` in Windows
    // Excel for Microsoft 365 in both date systems.
    let short: f64 = 0.0855;
    let long: f64 = 1234.5678;
    let text = |value: f64, format: &str, date1904: bool| {
        time_text(value, format, date1904).map(|text| text.unwrap_or_else(|| "#VALUE!".into()))
    };
    for date1904 in [false, true] {
        // A plain `m` or `mm` after the elapsed minutes, or before elapsed
        // seconds, is the month; the elapsed count ignores the 1904 offset.
        assert_eq!(text(short, "[m]:mm", date1904).as_deref(), Some("123:01"));
        assert_eq!(
            text(long, "[m]:mm", date1904).as_deref(),
            Some("1777777:05")
        );
        assert_eq!(
            text(short, "[m]:mm.0", date1904).as_deref(),
            Some("123:01.2")
        );
        assert_eq!(
            text(long, "[h]:mm\" \"yyyy", date1904).as_deref(),
            Some(if date1904 {
                "29629:37 1907"
            } else {
                "29629:37 1903"
            })
        );
        // An elapsed code after a plain second, minute or month code reads
        // half a day plus the seconds digits as days.
        assert_eq!(text(short, "s:[h]", date1904).as_deref(), Some("7:184"));
        assert_eq!(text(long, "m:[ss]", date1904).as_deref(), Some("5:3319488"));
        assert_eq!(
            text(short, "s:m\" @ \"[hh]", date1904).as_deref(),
            Some("7:3 @ 184")
        );
        assert_eq!(text(0.5, "m\" \"[m]", date1904).as_deref(), Some("1 720"));
        // Elapsed minutes after an hour, elapsed seconds after a minute.
        assert_eq!(text(short, "h:[mm]", date1904).as_deref(), Some("#VALUE!"));
        assert_eq!(
            text(short, "s:m\" \"[s]", date1904).as_deref(),
            Some("#VALUE!")
        );
    }
    assert_eq!(text(-0.25, "[m]:mm", true).as_deref(), Some("-360:01"));
    assert_eq!(text(-0.25, "[m]:mm", false).as_deref(), Some("#VALUE!"));
}
