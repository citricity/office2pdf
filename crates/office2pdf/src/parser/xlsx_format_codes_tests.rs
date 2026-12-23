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
            number_text(value, format).as_deref(),
            Some(expected),
            "{value} {format}"
        );
    }
}

#[test]
fn a_grouped_or_padded_percentage_keeps_its_integer_pattern() {
    assert_eq!(number_text(0.1234, "0,00%").as_deref(), Some("012%"));
    assert_eq!(number_text(0.5, "0,00%").as_deref(), Some("050%"));
    assert_eq!(number_text(12.3456, "0,00%").as_deref(), Some("1,235%"));
    assert_eq!(
        number_text(12.3456, "#,##0.0%").as_deref(),
        Some("1,234.6%")
    );
    assert_eq!(number_text(1.065, "000%").as_deref(), Some("107%"));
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

/// Printed by Windows Excel for Microsoft 365 (trailing spaces aside).
#[test]
fn digits_fall_into_their_placeholders_around_literals_and_currency_symbols() {
    let cases: &[(f64, &str, &str)] = &[
        (
            1234567.891234,
            r####"#,##0.000" "###" "###"####,
            "1,234,567.891 234",
        ),
        (1234.5, r"#,##0.00\ [$USD]", "1,234.50 USD"),
        (-1234.5, r"#,##0.00\ [$USD]", "-1,234.50 USD"),
        (1234.5, "[$HKD $]#,##0", "HKD $1,235"),
        (-5.0, "[$HKD $]#,##0", "-HKD $5"),
        (
            4.0,
            r####"#,##0.00" "[$€-40C];[Red]"-"#,##0.00" "[$€-40C]"####,
            "4.00 €",
        ),
        (
            -4.0,
            r####"#,##0.00" "[$€-40C];[Red]"-"#,##0.00" "[$€-40C]"####,
            "-4.00 €",
        ),
        (
            12.34,
            r#"0\ "dollars and"\ .00\ "cents""#,
            "12 dollars and .34 cents",
        ),
        (
            0.5,
            r#"0\ "dollars and"\ .00\ "cents""#,
            "0 dollars and .50 cents",
        ),
        (1234.0, r"(###)\ ###\-####", "() -1234"),
        (5551234.0, r"(###)\ ###\-####", "() 555-1234"),
        (2125551234.0, r"(###)\ ###\-####", "(212) 555-1234"),
        (1234.0, r"000\-00\-0000", "000-00-1234"),
        (123456789012.0, r"000\-00\-0000", "123456-78-9012"),
        (1.25, r#"0.0"x"0"#, "1.2x5"),
        (1234567.0, r####"#,##0,"k""####, "1,235k"),
        (400.0, r####"#,##0,"k""####, "0k"),
        (1234567.0, r#"0.00,,"M""#, "1.23M"),
        (0.12345, "#,##0.0#%", "12.35%"),
        (12.5, "#,##0.0#%", "1,250.0%"),
        (0.5, r#"0"%"0%"#, "5%0%"),
        (1234567.0, "# ##0", "1234 567"),
        (123.0, "0-0", "12-3"),
        (-5.0, "-0", "--5"),
        (-5.0, "(0)", "-(5)"),
        (0.0, "#.##", "."),
        (3.0, "#.##", "3."),
        (1.234, ".00", "1.23"),
        (-0.2, "#,##0;(#,##0)", "(0)"),
        (-0.01, "0.0;-0.0", "-0.0"),
        (-0.2, "0", "0"),
        (-0.004, "0.00", "0.00"),
        (1.005, "0.00", "1.01"),
        (-0.5, r"0.0%;\(0.0%\)", "(50.0%)"),
        (-5.0, r"[$€-407]\ #,##0.00", "-€ 5.00"),
    ];
    for (value, format, expected) in cases {
        assert_eq!(
            number_text(*value, format).as_deref(),
            Some(*expected),
            "{value} {format}"
        );
    }
    for format in [
        "General",
        "d/m/yy",
        "# ?/?",
        "0.0E+00",
        "@",
        "[>5]0;0.0",
        "[h]:mm",
    ] {
        assert_eq!(number_text(1.5, format), None, "{format}");
    }
}

#[test]
fn a_numeral_system_prefix_writes_the_digits_in_its_script() {
    let print =
        |format: &str, text: &str| native_zero(format).map(|zero| in_native_digits(text, zero));
    assert_eq!(print("[$-3000401]0.0", "123.4").as_deref(), Some("۱۲۳.۴"));
    assert_eq!(print("[$-2000000]#,##0", "1,234").as_deref(), Some("١,٢٣٤"));
    assert_eq!(print("[$-4000439]0", "123").as_deref(), Some("१२३"));
    assert_eq!(print("[$-D00041E]0", "123").as_deref(), Some("๑๒๓"));
    assert_eq!(print("[$-1000401]0", "123"), None);
    assert_eq!(print("[$-401]0", "123"), None);
}

#[test]
fn japanese_era_codes_print_the_era_and_its_year() {
    let print = |value: f64, format: &str| {
        super::super::xlsx_cells::format_number_with_code(value, format, false)
    };
    let long: &str = r#"[$-411]ggge"年"m"月"d"日""#;
    assert_eq!(print(45300.0, long), "令和6年1月9日");
    assert_eq!(print(43600.0, long), "令和1年5月15日");
    assert_eq!(
        print(43700.0, r#"[$-ja-JP-x-gannen]ggge"年"m"月"d"日";@"#),
        "令和元年8月23日"
    );
    assert_eq!(print(30000.0, "[$-411]ge.m.d"), "S57.2.18");
    assert_eq!(print(45300.0, r"[$-411]ggee\.mm"), "令06.01");
    // Neither `General`'s letters nor an exponent's are era codes.
    assert_eq!(print(5.0, "[$-411]General"), "5");
    assert_eq!(
        print(12345.0, "[$-411]0.00E+00;-0.00E+00"),
        print(12345.0, "0.00E+00;-0.00E+00")
    );
    // Without a Japanese locale there are no eras: `e` is the year.
    assert_eq!(print(45300.0, "[$-404]e/m/d"), "2024/1/9");
    assert_eq!(print(45300.0, r#"[$]ggge"年"m"月"d"日";@"#), "2024年1月9日");
}
