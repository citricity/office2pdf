use super::*;

#[test]
fn test_format_from_extension() {
    assert_eq!(Format::from_extension("docx"), Some(Format::Docx));
    assert_eq!(Format::from_extension("DOCX"), Some(Format::Docx));
    assert_eq!(Format::from_extension("pptx"), Some(Format::Pptx));
    assert_eq!(Format::from_extension("xlsx"), Some(Format::Xlsx));
    assert_eq!(Format::from_extension("pdf"), None);
    assert_eq!(Format::from_extension("txt"), None);
}

#[test]
fn test_slide_range_single() {
    let r = SlideRange::parse("3").unwrap();
    assert_eq!(r.start, 3);
    assert_eq!(r.end, 3);
    assert!(!r.contains(2));
    assert!(r.contains(3));
    assert!(!r.contains(4));
}

#[test]
fn test_slide_range_range() {
    let r = SlideRange::parse("2-5").unwrap();
    assert_eq!(r.start, 2);
    assert_eq!(r.end, 5);
    assert!(!r.contains(1));
    assert!(r.contains(2));
    assert!(r.contains(3));
    assert!(r.contains(5));
    assert!(!r.contains(6));
}

#[test]
fn test_slide_range_parse_errors() {
    assert!(SlideRange::parse("abc").is_err());
    assert!(SlideRange::parse("0").is_err());
    assert!(SlideRange::parse("5-2").is_err());
    assert!(SlideRange::parse("0-3").is_err());
    assert!(SlideRange::parse("a-b").is_err());
}

#[test]
fn test_convert_options_default() {
    let opts = ConvertOptions::default();
    assert!(opts.sheet_names.is_none());
    assert!(opts.slide_range.is_none());
    assert!(!opts.include_hidden_slides);
}

#[test]
fn test_convert_options_with_include_hidden_slides() {
    let opts = ConvertOptions {
        include_hidden_slides: true,
        ..Default::default()
    };
    assert!(opts.include_hidden_slides);
}

#[test]
fn test_convert_options_with_sheets() {
    let opts = ConvertOptions {
        sheet_names: Some(vec!["Sheet1".to_string(), "Data".to_string()]),
        ..Default::default()
    };
    assert_eq!(opts.sheet_names.as_ref().unwrap().len(), 2);
}

#[test]
fn test_convert_options_with_slide_range() {
    let opts = ConvertOptions {
        slide_range: Some(SlideRange::new(1, 3)),
        ..Default::default()
    };
    assert!(opts.slide_range.as_ref().unwrap().contains(2));
}

#[test]
fn test_pdf_standard_enum_exists() {
    let std = PdfStandard::PdfA2b;
    assert_eq!(format!("{std:?}"), "PdfA2b");
}

#[test]
fn test_pdf_standard_parse_accepts_every_level() {
    let names = [
        ("a-1b", PdfStandard::PdfA1b),
        ("a-1a", PdfStandard::PdfA1a),
        ("a-2b", PdfStandard::PdfA2b),
        ("a-2u", PdfStandard::PdfA2u),
        ("a-2a", PdfStandard::PdfA2a),
        ("a-3b", PdfStandard::PdfA3b),
        ("a-3u", PdfStandard::PdfA3u),
        ("a-3a", PdfStandard::PdfA3a),
        ("a-4", PdfStandard::PdfA4),
        ("a-4f", PdfStandard::PdfA4f),
        ("a-4e", PdfStandard::PdfA4e),
    ];
    for (name, level) in names {
        assert_eq!(PdfStandard::parse(name), Ok(level), "{name}");
        assert_eq!(
            PdfStandard::parse(&name.to_ascii_uppercase()),
            Ok(level),
            "{name} is case-insensitive"
        );
    }
}

#[test]
fn test_pdf_standard_parse_rejects_an_unknown_level() {
    for name in ["a-2", "a-4b", "pdf/a-2b", "ua-1", ""] {
        let error = PdfStandard::parse(name).unwrap_err();
        assert!(error.contains("a-3b"), "{name}: {error}");
    }
}

#[test]
fn test_convert_options_pdf_standard_default_none() {
    let opts = ConvertOptions::default();
    assert!(opts.pdf_standard.is_none());
}

#[test]
fn test_convert_options_with_pdf_standard() {
    let opts = ConvertOptions {
        pdf_standard: Some(PdfStandard::PdfA2b),
        ..Default::default()
    };
    assert_eq!(opts.pdf_standard, Some(PdfStandard::PdfA2b));
}

// --- PaperSize tests ---

#[test]
fn test_paper_size_a4_dimensions() {
    let (w, h) = PaperSize::A4.dimensions();
    assert!((w - 595.28).abs() < 0.01);
    assert!((h - 841.89).abs() < 0.01);
}

#[test]
fn test_paper_size_letter_dimensions() {
    let (w, h) = PaperSize::Letter.dimensions();
    assert!((w - 612.0).abs() < 0.01);
    assert!((h - 792.0).abs() < 0.01);
}

#[test]
fn test_paper_size_legal_dimensions() {
    let (w, h) = PaperSize::Legal.dimensions();
    assert!((w - 612.0).abs() < 0.01);
    assert!((h - 1008.0).abs() < 0.01);
}

#[test]
fn test_paper_size_custom_dimensions() {
    let ps = PaperSize::Custom {
        width: 400.0,
        height: 600.0,
    };
    assert_eq!(ps.dimensions(), (400.0, 600.0));
}

#[test]
fn test_paper_size_parse() {
    assert_eq!(PaperSize::parse("a4").unwrap(), PaperSize::A4);
    assert_eq!(PaperSize::parse("A4").unwrap(), PaperSize::A4);
    assert_eq!(PaperSize::parse("letter").unwrap(), PaperSize::Letter);
    assert_eq!(PaperSize::parse("LETTER").unwrap(), PaperSize::Letter);
    assert_eq!(PaperSize::parse("legal").unwrap(), PaperSize::Legal);
    assert!(PaperSize::parse("tabloid").is_err());
}

#[test]
fn test_convert_options_paper_size_default_none() {
    let opts = ConvertOptions::default();
    assert!(opts.paper_size.is_none());
}

#[test]
fn test_convert_options_font_paths_default_empty() {
    let opts = ConvertOptions::default();
    assert!(opts.font_paths.is_empty());
}

#[test]
fn test_convert_options_in_memory_fonts_default_empty() {
    let opts = ConvertOptions::default();
    assert!(opts.font_bytes.is_empty());
    assert!(opts.last_resort_font_family.is_none());
}

#[test]
fn test_convert_options_landscape_default_none() {
    let opts = ConvertOptions::default();
    assert!(opts.landscape.is_none());
}

#[test]
fn test_convert_options_with_paper_size() {
    let opts = ConvertOptions {
        paper_size: Some(PaperSize::Letter),
        ..Default::default()
    };
    assert_eq!(opts.paper_size, Some(PaperSize::Letter));
}

#[test]
fn test_convert_options_with_font_paths() {
    let opts = ConvertOptions {
        font_paths: vec![
            std::path::PathBuf::from("/usr/share/fonts"),
            std::path::PathBuf::from("/home/user/.fonts"),
        ],
        ..Default::default()
    };
    assert_eq!(opts.font_paths.len(), 2);
}

#[test]
fn test_convert_options_with_in_memory_font_and_last_resort() {
    let opts = ConvertOptions {
        font_bytes: vec![vec![0, 1, 2, 3]],
        last_resort_font_family: Some("Noto Sans SC".to_string()),
        ..Default::default()
    };
    assert_eq!(opts.font_bytes, vec![vec![0, 1, 2, 3]]);
    assert_eq!(
        opts.last_resort_font_family.as_deref(),
        Some("Noto Sans SC")
    );
}

#[test]
fn test_convert_options_with_landscape() {
    let opts = ConvertOptions {
        landscape: Some(true),
        ..Default::default()
    };
    assert_eq!(opts.landscape, Some(true));
}

#[test]
fn test_convert_options_tagged_default_false() {
    let opts = ConvertOptions::default();
    assert!(!opts.tagged);
}

#[test]
fn test_convert_options_pdf_ua_default_false() {
    let opts = ConvertOptions::default();
    assert!(!opts.pdf_ua);
}

#[test]
fn test_convert_options_with_tagged() {
    let opts = ConvertOptions {
        tagged: true,
        ..Default::default()
    };
    assert!(opts.tagged);
}

#[test]
fn test_convert_options_with_pdf_ua() {
    let opts = ConvertOptions {
        pdf_ua: true,
        ..Default::default()
    };
    assert!(opts.pdf_ua);
}

#[test]
fn test_convert_options_streaming_default_false() {
    let opts = ConvertOptions::default();
    assert!(!opts.streaming);
}

#[test]
fn test_convert_options_streaming_chunk_size_default_none() {
    let opts = ConvertOptions::default();
    assert!(opts.streaming_chunk_size.is_none());
}

#[test]
fn test_convert_options_with_streaming() {
    let opts = ConvertOptions {
        streaming: true,
        ..Default::default()
    };
    assert!(opts.streaming);
}

#[test]
fn test_convert_options_with_streaming_chunk_size() {
    let opts = ConvertOptions {
        streaming: true,
        streaming_chunk_size: Some(500),
        ..Default::default()
    };
    assert!(opts.streaming);
    assert_eq!(opts.streaming_chunk_size, Some(500));
}

#[test]
fn test_xlsx_ui_script_parse() {
    assert_eq!(XlsxUiScript::parse("latin").unwrap(), XlsxUiScript::Latin);
    assert_eq!(XlsxUiScript::parse("Latin").unwrap(), XlsxUiScript::Latin);
    assert_eq!(XlsxUiScript::parse("hangul").unwrap(), XlsxUiScript::Hangul);
    assert_eq!(XlsxUiScript::parse("HANGUL").unwrap(), XlsxUiScript::Hangul);
    let error: String = XlsxUiScript::parse("cyrillic").unwrap_err();
    assert!(error.contains("hangul, latin"), "{error}");
}

#[test]
fn test_layout_parse() {
    assert_eq!(Layout::parse("mac").unwrap(), Layout::Mac);
    assert_eq!(Layout::parse("Windows").unwrap(), Layout::Windows);
    let error: String = Layout::parse("auto").unwrap_err();
    assert!(error.contains("mac, windows"), "{error}");
}

#[test]
fn test_convert_options_layout_defaults_to_mac() {
    assert_eq!(ConvertOptions::default().layout, Layout::Mac);
}

#[test]
fn test_convert_options_xlsx_ui_script_defaults_to_hangul() {
    assert_eq!(
        ConvertOptions::default().xlsx_ui_script,
        XlsxUiScript::Hangul
    );
}

#[test]
fn test_max_page_columns_defaults_to_the_historical_cap() {
    let options = ConvertOptions::default();
    assert_eq!(options.max_page_columns, None);
    assert_eq!(options.page_column_cap(), Some(DEFAULT_MAX_PAGE_COLUMNS));
    assert_eq!(DEFAULT_MAX_PAGE_COLUMNS, 12);
}

#[test]
fn test_max_page_columns_zero_removes_the_cap() {
    let options = ConvertOptions {
        max_page_columns: Some(0),
        ..ConvertOptions::default()
    };
    assert_eq!(options.page_column_cap(), None);
}

#[test]
fn test_max_page_columns_sets_the_cap() {
    let options = ConvertOptions {
        max_page_columns: Some(40),
        ..ConvertOptions::default()
    };
    assert_eq!(options.page_column_cap(), Some(40));
}

#[test]
fn test_accessible_pdf_a_levels_keep_blank_sheet_pages() {
    // The accessible levels tag the PDF, as --tagged does.
    for standard in [
        PdfStandard::PdfA1a,
        PdfStandard::PdfA2a,
        PdfStandard::PdfA3a,
    ] {
        let options = ConvertOptions {
            skip_empty_pages: true,
            pdf_standard: Some(standard),
            ..ConvertOptions::default()
        };
        assert!(!options.drops_blank_sheet_pages(), "{standard:?}");
    }
    for standard in [PdfStandard::PdfA1b, PdfStandard::PdfA2u, PdfStandard::PdfA4] {
        let options = ConvertOptions {
            skip_empty_pages: true,
            pdf_standard: Some(standard),
            ..ConvertOptions::default()
        };
        assert!(options.drops_blank_sheet_pages(), "{standard:?}");
    }
}

#[test]
fn test_skip_options_default_off() {
    let options = ConvertOptions::default();
    assert!(!options.skip_empty_pages);
    assert!(!options.skip_empty_columns);
}

#[test]
fn test_hidden_rows_and_columns_are_left_out_by_default() {
    let options = ConvertOptions::default();
    assert!(!options.include_hidden_rows);
    assert!(!options.include_hidden_columns);
}

#[test]
fn test_unwrapped_cell_text_is_cut_as_excel_prints_by_default() {
    assert!(!ConvertOptions::default().print_full_cell_text);
}

/// UK Excel prints built-in 37 with a minus sign, but a code the file spells
/// out, with its parentheses escaped as Excel writes them, as it stands.
#[test]
fn test_negative_number_formats_follow_the_region_unless_the_file_states_them() {
    let builtin = "#,##0_);(#,##0)";
    assert_eq!(
        DateOrder::Dmy.negative_number_format(37, builtin),
        Some("#,##0;-#,##0")
    );
    assert_eq!(DateOrder::Mdy.negative_number_format(37, builtin), None);
    assert_eq!(DateOrder::Ymd.negative_number_format(37, builtin), None);
    assert_eq!(
        DateOrder::Dmy.negative_number_format(37, r"#,##0_);\(#,##0\)"),
        None
    );
}

#[test]
fn test_date_order_parse_and_short_date_formats() {
    assert_eq!(DateOrder::parse("dmy").unwrap(), DateOrder::Dmy);
    assert_eq!(DateOrder::parse("YMD").unwrap(), DateOrder::Ymd);
    assert_eq!(DateOrder::parse("mdy").unwrap(), DateOrder::Mdy);
    let error: String = DateOrder::parse("dym").unwrap_err();
    assert!(error.contains("mdy, dmy, ymd"), "{error}");
    assert_eq!(ConvertOptions::default().date_order, DateOrder::Mdy);
    assert_eq!(DateOrder::Dmy.short_date_format(14), Some("dd/mm/yyyy"));
    assert_eq!(
        DateOrder::Ymd.short_date_format(22),
        Some("yyyy-mm-dd hh:mm")
    );
    assert_eq!(DateOrder::Dmy.short_date_format(17), None);
    assert_eq!(DateOrder::Mdy.short_date_format(14), None);
}

#[test]
fn test_dmy_order_prints_the_uk_forms_of_built_ins_15_16_20_and_21() {
    // UK English Excel for Windows pads the day and the hour of these four.
    assert_eq!(DateOrder::Dmy.short_date_format(15), Some("dd-mmm-yy"));
    assert_eq!(DateOrder::Dmy.short_date_format(16), Some("dd-mmm"));
    assert_eq!(DateOrder::Dmy.short_date_format(20), Some("hh:mm"));
    assert_eq!(DateOrder::Dmy.short_date_format(21), Some("hh:mm:ss"));
    assert_eq!(DateOrder::Mdy.short_date_format(15), None);
    assert_eq!(DateOrder::Ymd.short_date_format(15), None);
}

#[test]
fn test_system_long_date_and_time_follow_the_regional_order() {
    assert_eq!(
        DateOrder::Dmy.system_format("[$-F800]dddd, mmmm dd, yyyy"),
        Some("dd mmmm yyyy")
    );
    assert_eq!(
        DateOrder::Mdy.system_format("[$-f800]dd mmmm yyyy"),
        Some("dddd, mmmm d, yyyy")
    );
    assert_eq!(
        DateOrder::Dmy.system_format("[$-F400]h:mm"),
        Some("hh:mm:ss")
    );
    assert_eq!(DateOrder::Ymd.system_format("[$-F800]dd mmmm yyyy"), None);
    assert_eq!(DateOrder::Dmy.system_format("[$-809]dd mmmm yyyy"), None);
    assert_eq!(DateOrder::Dmy.system_format("dd"), None);
}

#[test]
fn a_slide_date_is_read_from_its_words_or_a_moment() {
    assert_eq!(SlideDate::default(), SlideDate::Export);
    assert_eq!(SlideDate::parse("stored"), Ok(SlideDate::Stored));
    assert_eq!(SlideDate::parse("Export"), Ok(SlideDate::Export));
    let moment = SlideMoment {
        year: 2024,
        month: 2,
        day: 29,
        hour: 18,
        minute: 53,
        second: 7,
    };
    assert_eq!(
        SlideDate::parse("2024-02-29T18:53:07"),
        Ok(SlideDate::At(moment))
    );
    assert_eq!(SlideMoment::from_unix_seconds(1_709_232_787), moment);
    assert_eq!(
        SlideDate::parse("2024-02-29"),
        Ok(SlideDate::At(SlideMoment {
            hour: 0,
            minute: 0,
            second: 0,
            ..moment
        }))
    );
    for wrong in [
        "",
        "today",
        "2023-02-29",
        "2024-13-01",
        "2024-02-29T24:00",
        "24-02-29",
    ] {
        assert!(SlideDate::parse(wrong).is_err(), "{wrong}");
    }
}
