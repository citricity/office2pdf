use super::*;

/// Fill a differential format as Excel writes one: the colour is `bgColor`.
/// (umya's `set_background_color` states only `fgColor`, as a cell's style
/// does, and Windows Excel prints nothing for that in a `dxf`.)
fn set_dxf_fill(style: &mut umya_spreadsheet::Style, argb: &str) {
    // Unset, umya writes `patternType="none"`, which paints nothing.
    style
        .get_fill_mut()
        .get_pattern_fill_mut()
        .set_pattern_type(umya_spreadsheet::PatternValues::Solid)
        .get_background_color_mut()
        .set_argb(argb);
}

/// A rule whose fill states only its `fgColor` paints nothing, solid or not,
/// as Windows Excel prints it.
#[test]
fn test_cond_fmt_fill_with_only_a_foreground_paints_nothing() {
    let mut style = umya_spreadsheet::Style::default();
    style.set_background_color("FFFF0000");
    assert_eq!(crate::parser::cond_fmt::dxf_fill_color(&style, None), None);
}

fn build_xlsx_with_cond_fmt(setup: impl FnOnce(&mut umya_spreadsheet::Worksheet)) -> Vec<u8> {
    let mut book = umya_spreadsheet::new_file();
    {
        let sheet = book.get_sheet_mut(&0).unwrap();
        sheet.set_name("Sheet1");
        setup(sheet);
    }
    let mut cursor = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
    cursor.into_inner()
}

#[test]
fn test_cond_fmt_greater_than_background() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(10.0);
        sheet.get_cell_mut("A2").set_value_number(60.0);
        sheet.get_cell_mut("A3").set_value_number(50.0);

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::CellIs);
        rule.set_operator(umya_spreadsheet::ConditionalFormattingOperatorValues::GreaterThan);
        rule.set_priority(1);
        let mut style = umya_spreadsheet::Style::default();
        set_dxf_fill(&mut style, "FFFF0000");
        rule.set_style(style);
        let mut formula = umya_spreadsheet::Formula::default();
        formula.set_string_value("50");
        rule.set_formula(formula);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A3");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    assert!(
        tp.table.rows[0].cells[0].background.is_none(),
        "A1 (10) should NOT match >50"
    );
    assert_eq!(
        tp.table.rows[1].cells[0].background,
        Some(Color::new(255, 0, 0)),
        "A2 (60) should match >50 and get red bg"
    );
    assert!(
        tp.table.rows[2].cells[0].background.is_none(),
        "A3 (50) should NOT match >50"
    );
}

#[test]
fn test_cond_fmt_less_than_font_color() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(15.0);
        sheet.get_cell_mut("A2").set_value_number(25.0);

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::CellIs);
        rule.set_operator(umya_spreadsheet::ConditionalFormattingOperatorValues::LessThan);
        rule.set_priority(1);
        let mut style = umya_spreadsheet::Style::default();
        style.get_font_mut().get_color_mut().set_argb("FF0000FF");
        rule.set_style(style);
        let mut formula = umya_spreadsheet::Formula::default();
        formula.set_string_value("20");
        rule.set_formula(formula);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A2");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    let style_a1 = first_run_style(&tp.table.rows[0].cells[0]);
    assert_eq!(
        style_a1.color,
        Some(Color::new(0, 0, 255)),
        "A1 (15) should match <20 and get blue color"
    );
    let style_a2 = first_run_style(&tp.table.rows[1].cells[0]);
    assert!(style_a2.color.is_none(), "A2 (25) should NOT match <20");
}

#[test]
fn test_cond_fmt_equal_bold() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(100.0);
        sheet.get_cell_mut("A2").set_value_number(99.0);

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::CellIs);
        rule.set_operator(umya_spreadsheet::ConditionalFormattingOperatorValues::Equal);
        rule.set_priority(1);
        let mut style = umya_spreadsheet::Style::default();
        style.get_font_mut().set_bold(true);
        rule.set_style(style);
        let mut formula = umya_spreadsheet::Formula::default();
        formula.set_string_value("100");
        rule.set_formula(formula);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A2");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    let style_a1 = first_run_style(&tp.table.rows[0].cells[0]);
    assert_eq!(style_a1.bold, Some(true), "A1 (100) should be bold");
    let style_a2 = first_run_style(&tp.table.rows[1].cells[0]);
    assert!(
        style_a2.bold.is_none() || style_a2.bold == Some(false),
        "A2 (99) should NOT be bold"
    );
}

#[test]
fn test_cond_fmt_between() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(5.0);
        sheet.get_cell_mut("A2").set_value_number(20.0);
        sheet.get_cell_mut("A3").set_value_number(35.0);
        sheet.get_cell_mut("A4").set_value_number(10.0);

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::CellIs);
        rule.set_operator(umya_spreadsheet::ConditionalFormattingOperatorValues::Between);
        rule.set_priority(1);
        let mut style = umya_spreadsheet::Style::default();
        set_dxf_fill(&mut style, "FF00FF00");
        rule.set_style(style);
        let mut formula = umya_spreadsheet::Formula::default();
        formula.set_string_value("10");
        rule.set_formula(formula);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A4");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    // umya writes one formula a rule; Excel writes both bounds.
    let data = edit_sheet1_xml(&data, |xml| {
        xml.replace(
            "<formula>10</formula>",
            "<formula>10</formula><formula>30</formula>",
        )
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    assert!(tp.table.rows[0].cells[0].background.is_none());
    assert_eq!(
        tp.table.rows[1].cells[0].background,
        Some(Color::new(0, 255, 0))
    );
    assert!(tp.table.rows[2].cells[0].background.is_none(), "35 > 30");
    assert_eq!(
        tp.table.rows[3].cells[0].background,
        Some(Color::new(0, 255, 0))
    );
}

#[test]
fn test_cond_fmt_color_scale_two_color() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(0.0);
        sheet.get_cell_mut("A2").set_value_number(50.0);
        sheet.get_cell_mut("A3").set_value_number(100.0);

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::ColorScale);
        rule.set_priority(1);

        let mut cs = umya_spreadsheet::ColorScale::default();

        let mut cfvo_min = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo_min.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Min);
        cs.add_cfvo_collection(cfvo_min);

        let mut cfvo_max = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo_max.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Max);
        cs.add_cfvo_collection(cfvo_max);

        let mut color_min = umya_spreadsheet::Color::default();
        color_min.set_argb("FFFFFFFF");
        cs.add_color_collection(color_min);

        let mut color_max = umya_spreadsheet::Color::default();
        color_max.set_argb("FFFF0000");
        cs.add_color_collection(color_max);

        rule.set_color_scale(cs);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A3");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    let bg_a1 = tp.table.rows[0].cells[0]
        .background
        .expect("A1 should have color scale bg");
    assert_eq!(bg_a1, Color::new(255, 255, 255));

    let bg_a3 = tp.table.rows[2].cells[0]
        .background
        .expect("A3 should have color scale bg");
    assert_eq!(bg_a3, Color::new(255, 0, 0));

    let bg_a2 = tp.table.rows[1].cells[0]
        .background
        .expect("A2 should have color scale bg");
    assert_eq!(bg_a2.r, 255);
    assert!(
        bg_a2.g > 100 && bg_a2.g < 150,
        "Expected ~128, got {}",
        bg_a2.g
    );
    assert!(
        bg_a2.b > 100 && bg_a2.b < 150,
        "Expected ~128, got {}",
        bg_a2.b
    );
}

#[test]
fn test_cond_fmt_no_rules_unchanged() {
    let data = build_xlsx_bytes("Sheet1", &[("A1", "42")]);
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    assert!(tp.table.rows[0].cells[0].background.is_none());
}

#[test]
fn test_cond_fmt_text_is_greater_than_any_number() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value("hello");
        sheet.get_cell_mut("A2").set_value_number(60.0);

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::CellIs);
        rule.set_operator(umya_spreadsheet::ConditionalFormattingOperatorValues::GreaterThan);
        rule.set_priority(1);
        let mut style = umya_spreadsheet::Style::default();
        set_dxf_fill(&mut style, "FFFF0000");
        rule.set_style(style);
        let mut formula = umya_spreadsheet::Formula::default();
        formula.set_string_value("50");
        rule.set_formula(formula);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A2");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    assert_eq!(
        tp.table.rows[0].cells[0].background,
        Some(Color::new(255, 0, 0))
    );
    assert_eq!(
        tp.table.rows[1].cells[0].background,
        Some(Color::new(255, 0, 0))
    );
}

#[test]
fn test_cond_fmt_data_bar() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(10.0);
        sheet.get_cell_mut("A2").set_value_number(50.0);
        sheet.get_cell_mut("A3").set_value_number(100.0);

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::DataBar);
        rule.set_priority(1);

        let mut db = umya_spreadsheet::DataBar::default();
        let mut cfvo_min = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo_min.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Min);
        let mut cfvo_max = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo_max.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Max);
        db.add_cfvo_collection(cfvo_min);
        db.add_cfvo_collection(cfvo_max);
        let mut bar_color = umya_spreadsheet::Color::default();
        bar_color.set_argb("FF638EC6");
        db.add_color_collection(bar_color);
        rule.set_data_bar(db);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A3");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    // Excel maps the cfvo range onto [minLength, maxLength] percent of the
    // cell width — spec defaults 10 and 90 — so the minimum value still shows
    // a short bar, exactly as Excel prints it.
    let db1 = tp.table.rows[0].cells[0]
        .data_bar
        .as_ref()
        .expect("A1 should have data_bar");
    assert!(
        (db1.fill_pct - 10.0).abs() < 0.01,
        "Min value should fill minLength (10%), got {}",
        db1.fill_pct
    );

    let db2 = tp.table.rows[1].cells[0]
        .data_bar
        .as_ref()
        .expect("A2 should have data_bar");
    let expected_mid: f64 = 10.0 + 80.0 * (50.0 - 10.0) / (100.0 - 10.0);
    assert!(
        (db2.fill_pct - expected_mid).abs() < 1.0,
        "Mid value should fill ~{expected_mid}%, got {}",
        db2.fill_pct
    );

    let db3 = tp.table.rows[2].cells[0]
        .data_bar
        .as_ref()
        .expect("A3 should have data_bar");
    assert!(
        (db3.fill_pct - 90.0).abs() < 0.01,
        "Max value should fill maxLength (90%), got {}",
        db3.fill_pct
    );

    assert_eq!(db1.color, Color::new(0x63, 0x8E, 0xC6));
}

#[test]
fn test_cond_fmt_data_bar_fixed_num_cfvos_and_lengths() {
    // Mirrors the classified workbook: explicit num cfvos 0..140000 with
    // minLength=10 maxLength=90 — values scale against the fixed axis, not
    // the observed min/max of the range.
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(103125.0);
        sheet.get_cell_mut("A2").set_value_number(129600.0);
        sheet.get_cell_mut("A3").set_value_number(17850.0);

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::DataBar);
        rule.set_priority(1);

        let mut db = umya_spreadsheet::DataBar::default();
        db.set_min_length(10);
        db.set_max_length(90);
        let mut cfvo_min = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo_min.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Number);
        cfvo_min.set_val("0");
        let mut cfvo_max = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo_max.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Number);
        cfvo_max.set_val("140000");
        db.add_cfvo_collection(cfvo_min);
        db.add_cfvo_collection(cfvo_max);
        let mut bar_color = umya_spreadsheet::Color::default();
        bar_color.set_argb("FF638EC6");
        db.add_color_collection(bar_color);
        rule.set_data_bar(db);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A3");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    let pct = |row: usize| {
        tp.table.rows[row].cells[0]
            .data_bar
            .as_ref()
            .expect("cell should have data_bar")
            .fill_pct
    };
    assert!((pct(0) - (10.0 + 80.0 * 103125.0 / 140000.0)).abs() < 0.5);
    assert!((pct(1) - (10.0 + 80.0 * 129600.0 / 140000.0)).abs() < 0.5);
    assert!((pct(2) - (10.0 + 80.0 * 17850.0 / 140000.0)).abs() < 0.5);
}

#[test]
fn test_cond_fmt_icon_set() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(10.0);
        sheet.get_cell_mut("A2").set_value_number(50.0);
        sheet.get_cell_mut("A3").set_value_number(90.0);

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::IconSet);
        rule.set_priority(1);

        let mut is = umya_spreadsheet::IconSet::default();
        let mut cfvo0 = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo0.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Percent);
        cfvo0.set_val("0");
        let mut cfvo1 = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo1.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Percent);
        cfvo1.set_val("33");
        let mut cfvo2 = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo2.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Percent);
        cfvo2.set_val("67");
        is.add_cfvo_collection(cfvo0);
        is.add_cfvo_collection(cfvo1);
        is.add_cfvo_collection(cfvo2);
        rule.set_icon_set(is);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A3");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    // No iconSet attribute → OOXML default is 3TrafficLights1 (colored circles),
    // not arrows.
    let cell1 = &tp.table.rows[0].cells[0];
    assert_eq!(
        cell1.icon_text.as_deref(),
        Some("●"),
        "Low value should get a circle icon"
    );
    assert_eq!(
        cell1.icon_color,
        Some(Color::new(214, 85, 50)),
        "Low value circle should be red"
    );

    let cell2 = &tp.table.rows[1].cells[0];
    assert_eq!(cell2.icon_text.as_deref(), Some("●"));
    assert_eq!(
        cell2.icon_color,
        Some(Color::new(234, 194, 130)),
        "Mid value circle should be yellow"
    );

    let cell3 = &tp.table.rows[2].cells[0];
    assert_eq!(cell3.icon_text.as_deref(), Some("●"));
    assert_eq!(
        cell3.icon_color,
        Some(Color::new(104, 164, 144)),
        "High value circle should be green"
    );

    // The icon is drawn out of layout, so its advance has to be reserved as
    // padding or the value aligns in the whole cell instead of the space to
    // the icon's right (issue #652).
    let icon_padding = cell1
        .padding
        .expect("an icon-set cell reserves the icon's advance");
    assert!(
        icon_padding.left > XLSX_CELL_PADDING.left,
        "the icon cell's left inset must exceed the plain one, got {} against {}",
        icon_padding.left,
        XLSX_CELL_PADDING.left
    );
    assert_eq!(
        icon_padding.right, XLSX_CELL_PADDING.right,
        "only the left inset is reserved; the right is unchanged"
    );
}

/// Helper: build a 3-band percent icon set rule over A1:A3 with the given type.
fn build_icon_set_fixture(icon_set_type: Option<&str>) -> Vec<u8> {
    build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(10.0);
        sheet.get_cell_mut("A2").set_value_number(50.0);
        sheet.get_cell_mut("A3").set_value_number(90.0);

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::IconSet);
        rule.set_priority(1);

        let mut is = umya_spreadsheet::IconSet::default();
        if let Some(set_type) = icon_set_type {
            is.set_icon_set_type(set_type);
        }
        for pct in ["0", "33", "67"] {
            let mut cfvo = umya_spreadsheet::ConditionalFormatValueObject::default();
            cfvo.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Percent);
            cfvo.set_val(pct);
            is.add_cfvo_collection(cfvo);
        }
        rule.set_icon_set(is);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A3");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    })
}

#[test]
fn test_cond_fmt_icon_set_traffic_lights_explicit() {
    let data = build_icon_set_fixture(Some("3TrafficLights1"));
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    let cell3 = &tp.table.rows[2].cells[0];
    assert_eq!(cell3.icon_text.as_deref(), Some("●"));
    assert_eq!(cell3.icon_color, Some(Color::new(104, 164, 144)));
}

#[test]
fn test_cond_fmt_icon_set_arrows_explicit() {
    let data = build_icon_set_fixture(Some("3Arrows"));
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    let cell1 = &tp.table.rows[0].cells[0];
    assert_eq!(
        cell1.icon_text.as_deref(),
        Some("\u{25BC}"),
        "3Arrows uses a solid down-triangle for the low band (issue #377)"
    );
    assert_eq!(cell1.icon_color, Some(Color::new(214, 85, 50)));

    let cell3 = &tp.table.rows[2].cells[0];
    assert_eq!(
        cell3.icon_text.as_deref(),
        Some("\u{25B2}"),
        "3Arrows uses a solid up-triangle for the high band (issue #377)"
    );
    assert_eq!(cell3.icon_color, Some(Color::new(104, 164, 144)));
}

/// Windows Excel prints its arrows and discs flat in the band's colour under
/// a darker outline of its own, read off a Windows export's sprites.
#[test]
fn test_cond_fmt_icons_carry_windows_excels_paint() {
    for set_type in ["3Arrows", "3TrafficLights1"] {
        let data = build_icon_set_fixture(Some(set_type));
        let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
        let tp = get_sheet_page(&doc, 0);
        let bands: [(Color, Color); 3] = [
            (Color::new(0xD6, 0x55, 0x32), Color::new(0x9E, 0x38, 0x1C)),
            (Color::new(0xEA, 0xC2, 0x82), Color::new(0xA4, 0x80, 0x2B)),
            (Color::new(0x68, 0xA4, 0x90), Color::new(0x32, 0x6F, 0x5B)),
        ];
        for (row, (fill, outline)) in bands.into_iter().enumerate() {
            assert_eq!(
                tp.table.rows[row].cells[0].icon_shading,
                Some(crate::ir::IconShading {
                    fill_start: fill,
                    fill_end: fill,
                    outline,
                }),
                "{set_type} band {row}"
            );
        }
    }
}

#[test]
fn test_cond_fmt_icon_set_symbols_explicit() {
    let data = build_icon_set_fixture(Some("3Symbols"));
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    let cell1 = &tp.table.rows[0].cells[0];
    assert_eq!(cell1.icon_text.as_deref(), Some(crate::ir::ICON_CROSS_DISC));
    let cell3 = &tp.table.rows[2].cells[0];
    assert_eq!(cell3.icon_text.as_deref(), Some(crate::ir::ICON_CHECK_DISC));
}

#[test]
fn test_cond_fmt_contains_text_background() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("B1").set_value("Whole Grain Bread");
        sheet.get_cell_mut("B2").set_value("Rice");

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::ContainsText);
        rule.set_text("Grain");
        rule.set_priority(1);
        let mut style = umya_spreadsheet::Style::default();
        set_dxf_fill(&mut style, "FFFFE699");
        rule.set_style(style);

        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        let mut sqref = umya_spreadsheet::SequenceOfReferences::default();
        sqref.set_sqref("B1:B2");
        cf.set_sequence_of_references(sqref);
        cf.set_conditional_collection(vec![rule]);
        sheet.add_conditional_formatting_collection(cf);
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);
    assert!(
        tp.table.rows[0].cells[1].background.is_some(),
        "matching cell must gain the rule fill"
    );
    assert!(
        tp.table.rows[1].cells[1].background.is_none(),
        "non-matching cell must stay unfilled"
    );
}

/// Rewrites self-closing `<cfvo .../>` and `<color .../>` children of
/// `<dataBar>` into start/end pairs (`<color ...></color>`), the form
/// produced by writers such as openpyxl.
fn rewrite_data_bar_children_as_start_end_tags(xlsx_bytes: &[u8]) -> Vec<u8> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(xlsx_bytes.to_vec())).expect("read zip");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).expect("zip entry");
        let name: String = file.name().expect("entry name should decode").into_owned();
        let mut content: Vec<u8> = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut content).expect("read entry");
        if name.starts_with("xl/worksheets/") {
            let xml = String::from_utf8(content).expect("part xml utf8");
            let rewritten = regex_like_expand_self_closing(&xml);
            content = rewritten.into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("start entry");
        std::io::Write::write_all(&mut out, &content).expect("write entry");
    }
    out.finish().expect("finish zip").into_inner()
}

/// Expands every self-closing `<cfvo .../>` and `<color .../>` into
/// `<cfvo ...></cfvo>` / `<color ...></color>` without a regex dependency.
fn regex_like_expand_self_closing(xml: &str) -> String {
    let mut result = xml.to_string();
    for tag in ["cfvo", "color"] {
        let open = format!("<{tag} ");
        let mut rewritten = String::with_capacity(result.len());
        let mut rest: &str = &result;
        while let Some(start) = rest.find(&open) {
            let after_start = &rest[start..];
            let end = after_start.find("/>").expect("self-closing tag");
            rewritten.push_str(&rest[..start]);
            rewritten.push_str(&after_start[..end]);
            rewritten.push_str(&format!("></{tag}>"));
            rest = &after_start[end + 2..];
        }
        rewritten.push_str(rest);
        result = rewritten;
    }
    result
}

#[test]
fn test_cond_fmt_data_bar_color_from_start_end_tag_children() {
    // Real-world dashboards (openpyxl output) write the dataBar rule color
    // as <color rgb="FF1E2761"></color>; the bar must render that navy, not
    // the default steel blue (issue #371).
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(0.0);
        sheet.get_cell_mut("A2").set_value_number(700.0);
        sheet.get_cell_mut("A3").set_value_number(1400.0);

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::DataBar);
        rule.set_priority(1);

        let mut db = umya_spreadsheet::DataBar::default();
        let mut cfvo_min = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo_min.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Number);
        cfvo_min.set_val("0");
        let mut cfvo_max = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo_max.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Number);
        cfvo_max.set_val("1400");
        db.add_cfvo_collection(cfvo_min);
        db.add_cfvo_collection(cfvo_max);
        let mut bar_color = umya_spreadsheet::Color::default();
        bar_color.set_argb("FF1E2761");
        db.add_color_collection(bar_color);
        rule.set_data_bar(db);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A3");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });
    let data = rewrite_data_bar_children_as_start_end_tags(&data);

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    let db3 = tp.table.rows[2].cells[0]
        .data_bar
        .as_ref()
        .expect("A3 should have data_bar");
    assert_eq!(
        db3.color,
        Color::new(0x1E, 0x27, 0x61),
        "bar must use the rule color, not the default blue"
    );
    assert!(
        (db3.fill_pct - 90.0).abs() < 0.01,
        "max value should fill maxLength (90%), got {}",
        db3.fill_pct
    );
}

#[test]
fn test_cond_fmt_icon_set_num_thresholds_from_start_end_cfvos() {
    // openpyxl writes iconSet cfvos as <cfvo ...></cfvo> pairs; umya drops
    // them and office2pdf fell back to equal-thirds, mis-banding cells. With
    // the raw-XML cfvo (type=num) thresholds [0, 0.9, 1.0], 0.84 is red-down,
    // 0.93 yellow-side, 1.07 green-up (issue #406).
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(0.84);
        sheet.get_cell_mut("A2").set_value_number(0.93);
        sheet.get_cell_mut("A3").set_value_number(1.07);

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::IconSet);
        rule.set_priority(1);

        let mut is = umya_spreadsheet::IconSet::default();
        is.set_icon_set_type("3Arrows");
        for val in ["0", "0.9", "1"] {
            let mut cfvo = umya_spreadsheet::ConditionalFormatValueObject::default();
            cfvo.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Number);
            cfvo.set_val(val);
            is.add_cfvo_collection(cfvo);
        }
        rule.set_icon_set(is);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A3");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });
    let data = rewrite_data_bar_children_as_start_end_tags(&data);

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    // 0.84 < 0.9 -> low band (red down)
    assert_eq!(
        tp.table.rows[0].cells[0].icon_color,
        Some(Color::new(214, 85, 50))
    );
    // 0.93 in [0.9, 1.0) -> middle band (yellow)
    assert_eq!(
        tp.table.rows[1].cells[0].icon_color,
        Some(Color::new(234, 194, 130))
    );
    // 1.07 >= 1.0 -> high band (green up)
    assert_eq!(
        tp.table.rows[2].cells[0].icon_color,
        Some(Color::new(104, 164, 144))
    );
}

/// Excel inventory sheets flag restock rows with `cellIs equal "REORDER"`, whose
/// operand is a quoted string rather than a number.
#[test]
fn test_cond_fmt_cell_is_equal_text_applies_differential_style() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_string("REORDER");
        sheet.get_cell_mut("A2").set_value_string("OK");
        sheet.get_cell_mut("A3").set_value_string("REORDER");

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::CellIs);
        rule.set_operator(umya_spreadsheet::ConditionalFormattingOperatorValues::Equal);
        rule.set_priority(1);
        let mut style = umya_spreadsheet::Style::default();
        set_dxf_fill(&mut style, "FFFFC7CE");
        style.get_font_mut().set_bold(true);
        style.get_font_mut().get_color_mut().set_argb("FF9C0006");
        rule.set_style(style);
        let mut formula = umya_spreadsheet::Formula::default();
        formula.set_string_value("\"REORDER\"");
        rule.set_formula(formula);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A3");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    assert_eq!(
        tp.table.rows[0].cells[0].background,
        Some(Color::new(255, 199, 206)),
        "A1 (REORDER) should get the differential fill"
    );
    let style_a1 = first_run_style(&tp.table.rows[0].cells[0]);
    assert_eq!(
        style_a1.color,
        Some(Color::new(156, 0, 6)),
        "A1 (REORDER) should get the differential font color"
    );
    assert_eq!(style_a1.bold, Some(true), "A1 (REORDER) should be bold");
    assert!(
        tp.table.rows[1].cells[0].background.is_none(),
        "A2 (OK) must not match"
    );
    assert_eq!(
        tp.table.rows[2].cells[0].background,
        Some(Color::new(255, 199, 206)),
        "A3 (REORDER) should get the differential fill"
    );
}

/// Excel string comparison is case-insensitive, so `equal "reorder"` must also
/// match a cell holding `REORDER`.
#[test]
fn test_cond_fmt_cell_is_text_equality_is_case_insensitive() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_string("REORDER");
        sheet.get_cell_mut("A2").set_value_string("Backorder");

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::CellIs);
        rule.set_operator(umya_spreadsheet::ConditionalFormattingOperatorValues::Equal);
        rule.set_priority(1);
        let mut style = umya_spreadsheet::Style::default();
        set_dxf_fill(&mut style, "FF00FF00");
        rule.set_style(style);
        let mut formula = umya_spreadsheet::Formula::default();
        formula.set_string_value("\"reorder\"");
        rule.set_formula(formula);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A2");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    assert_eq!(
        tp.table.rows[0].cells[0].background,
        Some(Color::new(0, 255, 0)),
        "case-insensitive match expected"
    );
    assert!(tp.table.rows[1].cells[0].background.is_none());
}

/// `notEqual` against a quoted string must style every non-matching cell.
#[test]
fn test_cond_fmt_cell_is_not_equal_text() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_string("OK");
        sheet.get_cell_mut("A2").set_value_string("REORDER");

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::CellIs);
        rule.set_operator(umya_spreadsheet::ConditionalFormattingOperatorValues::NotEqual);
        rule.set_priority(1);
        let mut style = umya_spreadsheet::Style::default();
        set_dxf_fill(&mut style, "FF0000FF");
        rule.set_style(style);
        let mut formula = umya_spreadsheet::Formula::default();
        formula.set_string_value("\"OK\"");
        rule.set_formula(formula);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A2");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    assert!(
        tp.table.rows[0].cells[0].background.is_none(),
        "A1 (OK) equals the operand, so notEqual must not match"
    );
    assert_eq!(
        tp.table.rows[1].cells[0].background,
        Some(Color::new(0, 0, 255)),
        "A2 (REORDER) differs from the operand"
    );
}

/// A numeric operand must never match a text cell that merely looks similar,
/// and a quoted operand must not hijack numeric rules.
#[test]
fn test_cond_fmt_cell_is_text_operand_does_not_affect_numeric_cells() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(5.0);
        sheet.get_cell_mut("A2").set_value_string("5");

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::CellIs);
        rule.set_operator(umya_spreadsheet::ConditionalFormattingOperatorValues::Equal);
        rule.set_priority(1);
        let mut style = umya_spreadsheet::Style::default();
        set_dxf_fill(&mut style, "FFFF00FF");
        rule.set_style(style);
        let mut formula = umya_spreadsheet::Formula::default();
        formula.set_string_value("\"5\"");
        rule.set_formula(formula);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A2");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);

    assert!(
        tp.table.rows[0].cells[0].background.is_none(),
        "numeric 5 must not match the text operand \"5\""
    );
    assert_eq!(
        tp.table.rows[1].cells[0].background,
        Some(Color::new(255, 0, 255)),
        "text \"5\" must match the text operand"
    );
}

/// Build a 3-colour scale over `values` whose middle stop is the given cfvo.
///
/// White at the minimum, green in the middle, red at the maximum, so the
/// colour a cell gets names its anchor unambiguously.
fn color_scale_with_middle_cfvo(
    values: &[f64],
    middle: umya_spreadsheet::ConditionalFormatValueObjectValues,
    middle_val: &str,
) -> Vec<u8> {
    let values: Vec<f64> = values.to_vec();
    build_xlsx_with_cond_fmt(move |sheet| {
        for (index, value) in values.iter().enumerate() {
            sheet
                .get_cell_mut(format!("A{}", index + 1).as_str())
                .set_value_number(*value);
        }

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::ColorScale);
        rule.set_priority(1);

        let mut cs = umya_spreadsheet::ColorScale::default();

        let mut cfvo_min = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo_min.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Min);
        cs.add_cfvo_collection(cfvo_min);

        let mut cfvo_mid = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo_mid.set_type(middle.clone());
        cfvo_mid.set_val(middle_val);
        cs.add_cfvo_collection(cfvo_mid);

        let mut cfvo_max = umya_spreadsheet::ConditionalFormatValueObject::default();
        cfvo_max.set_type(umya_spreadsheet::ConditionalFormatValueObjectValues::Max);
        cs.add_cfvo_collection(cfvo_max);

        for argb in ["FFFFFFFF", "FF00FF00", "FFFF0000"] {
            let mut color = umya_spreadsheet::Color::default();
            color.set_argb(argb);
            cs.add_color_collection(color);
        }

        rule.set_color_scale(cs);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref(format!("A1:A{}", values.len()).as_str());
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    })
}

fn cell_background(data: &[u8], row_index: usize) -> Color {
    let parser = XlsxParser;
    let (doc, _warnings) = parser.parse(data, &ConvertOptions::default()).unwrap();
    get_sheet_page(&doc, 0).table.rows[row_index].cells[0]
        .background
        .expect("cell should have a color scale background")
}

#[test]
fn test_color_scale_percentile_cfvo_anchors_on_the_data_not_the_midpoint() {
    // Skewed on purpose: [0, 1, 2, 3, 100] has median 2 but a midpoint of 50.
    // The 50th percentile IS the value 2, so that cell must land exactly on
    // the middle colour. Treating the cfvo as a linear position instead puts
    // the middle stop at 50 and renders the cell almost white (issue #653).
    let data = color_scale_with_middle_cfvo(
        &[0.0, 1.0, 2.0, 3.0, 100.0],
        umya_spreadsheet::ConditionalFormatValueObjectValues::Percentile,
        "50",
    );

    assert_eq!(
        cell_background(&data, 2),
        Color::new(0, 255, 0),
        "the 50th percentile of the data is 2, so A3 sits on the middle stop"
    );
    assert_eq!(
        cell_background(&data, 0),
        Color::new(255, 255, 255),
        "the minimum keeps the first stop"
    );
    assert_eq!(
        cell_background(&data, 4),
        Color::new(255, 0, 0),
        "the maximum keeps the last stop"
    );
}

#[test]
fn test_color_scale_percent_cfvo_stays_a_linear_position() {
    // Triangulation: `percent` is a fraction of the range, not of the data, so
    // on the same skewed values the middle stop stays at 50 — which is the
    // value in A6 here, not the median.
    let data = color_scale_with_middle_cfvo(
        &[0.0, 1.0, 2.0, 3.0, 100.0, 50.0],
        umya_spreadsheet::ConditionalFormatValueObjectValues::Percent,
        "50",
    );

    assert_eq!(
        cell_background(&data, 5),
        Color::new(0, 255, 0),
        "50% of the 0..100 range is 50, so A6 sits on the middle stop"
    );
}

/// A matching rule's dxf number format replaces the cell's own: Excel shows
/// -2000 under a `<0` rule with `0.00E+00` as `-2.00E+03`, and a value the
/// rule does not match keeps the cell's format (issue #2563).
#[test]
fn test_cond_fmt_number_format_replaces_the_cells() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_column_dimension_mut("A").set_width(20.0);
        for (coordinate, value) in [("A1", -2000.0), ("A2", 2000.0)] {
            let cell = sheet.get_cell_mut(coordinate);
            cell.set_value_number(value);
            cell.get_style_mut()
                .get_number_format_mut()
                .set_format_code("#,##0");
        }

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::CellIs);
        rule.set_operator(umya_spreadsheet::ConditionalFormattingOperatorValues::LessThan);
        rule.set_priority(1);
        let mut style = umya_spreadsheet::Style::default();
        style.get_number_format_mut().set_format_code("0.00E+00");
        rule.set_style(style);
        let mut formula = umya_spreadsheet::Formula::default();
        formula.set_string_value("0");
        rule.set_formula(formula);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A2");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);
    assert_eq!(cell_text(&tp.table.rows[0].cells[0]), "-2.00E+03");
    assert_eq!(cell_text(&tp.table.rows[1].cells[0]), "2,000");
}

/// Rules that rank a cell within its range (top/bottom N or N %, above or
/// below the average, duplicate and unique values) were never applied. A
/// Windows Excel export of the same rules over 1..=21 marks the top 5
/// (17..21), the top 10 % (20, 21: the count is floored), the values above
/// the average 11 (12..21), those at least 1 population standard deviation
/// above it, and the duplicates.
#[test]
fn test_cond_fmt_range_rules_mark_the_cells_excel_marks() {
    use umya_spreadsheet::ConditionalFormatValues as Kind;
    let rule = |kind: Kind,
                priority: i32,
                edit: &dyn Fn(&mut umya_spreadsheet::ConditionalFormattingRule)| {
        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(kind);
        rule.set_priority(priority);
        let mut style = umya_spreadsheet::Style::default();
        style.get_number_format_mut().set_format_code("0.00");
        rule.set_style(style);
        edit(&mut rule);
        rule
    };
    let data = build_xlsx_with_cond_fmt(|sheet| {
        for row in 1..=21u32 {
            for col in 1..=3u32 {
                sheet
                    .get_cell_mut((col, row))
                    .set_value_number(f64::from(row));
            }
        }
        for (row, value) in [0.0, 8.0, 19.0, 5.0, 10.0, 17.0].into_iter().enumerate() {
            sheet
                .get_cell_mut((4, row as u32 + 1))
                .set_value_number(value);
        }
        for (row, value) in [1.0, 2.0, 2.0, 3.0].into_iter().enumerate() {
            sheet
                .get_cell_mut((5, row as u32 + 1))
                .set_value_number(value);
        }
        let rules = [
            (
                "A1:A21",
                rule(Kind::Top10, 1, &|r| {
                    r.set_rank(5);
                }),
            ),
            (
                "B1:B21",
                rule(Kind::Top10, 2, &|r| {
                    r.set_rank(10).set_percent(true);
                }),
            ),
            ("C1:C21", rule(Kind::AboveAverage, 3, &|_| {})),
            (
                "D1:D6",
                rule(Kind::AboveAverage, 4, &|r| {
                    r.set_std_dev(1);
                }),
            ),
            ("E1:E4", rule(Kind::DuplicateValues, 5, &|_| {})),
        ];
        let collection: Vec<umya_spreadsheet::ConditionalFormatting> = rules
            .into_iter()
            .map(|(sqref, rule)| {
                let mut seq = umya_spreadsheet::SequenceOfReferences::default();
                seq.set_sqref(sqref);
                let mut cf = umya_spreadsheet::ConditionalFormatting::default();
                cf.set_sequence_of_references(seq);
                cf.add_conditional_collection(rule);
                cf
            })
            .collect();
        sheet.set_conditional_formatting_collection(collection);
    });

    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);
    let marked = |col: usize| -> Vec<String> {
        tp.table
            .rows
            .iter()
            .filter_map(|row| row.cells.get(col).map(cell_text))
            .filter(|text| text.contains('.'))
            .collect()
    };
    assert_eq!(marked(0), ["17.00", "18.00", "19.00", "20.00", "21.00"]);
    assert_eq!(marked(1), ["20.00", "21.00"]);
    assert_eq!(marked(2).len(), 10, "12..=21 are above the average 11");
    assert_eq!(marked(2)[0], "12.00");
    assert_eq!(marked(3), ["19.00", "17.00"]);
    assert_eq!(marked(4), ["2.00", "2.00"]);
}

/// Excel compares a blank cell as 0 in a `cellIs` rule with a numeric
/// operand: `equal 0` paints the blank, formatted cells of its range, as a
/// Windows Excel export of a checklist column prints them. office2pdf found
/// no number in a blank cell and left it unpainted. A formula's empty text is
/// text, not a blank.
#[test]
fn test_cond_fmt_cell_is_compares_a_blank_cell_as_zero() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(1.0);
        // A blank cell that carries a format, so the sheet stores it.
        sheet
            .get_cell_mut("A2")
            .get_style_mut()
            .get_font_mut()
            .set_bold(true);
        sheet.get_cell_mut("A3").set_value_number(0.0);
        sheet.get_cell_mut("A4").set_value("placeholder");
        sheet.get_cell_mut("A5").set_value_number(2.0);

        let mut rule = umya_spreadsheet::ConditionalFormattingRule::default();
        rule.set_type(umya_spreadsheet::ConditionalFormatValues::CellIs);
        rule.set_operator(umya_spreadsheet::ConditionalFormattingOperatorValues::Equal);
        rule.set_priority(1);
        let mut style = umya_spreadsheet::Style::default();
        set_dxf_fill(&mut style, "FFFF0000");
        rule.set_style(style);
        let mut formula = umya_spreadsheet::Formula::default();
        formula.set_string_value("0");
        rule.set_formula(formula);

        let mut seq = umya_spreadsheet::SequenceOfReferences::default();
        seq.set_sqref("A1:A5");
        let mut cf = umya_spreadsheet::ConditionalFormatting::default();
        cf.set_sequence_of_references(seq);
        cf.add_conditional_collection(rule);
        sheet.set_conditional_formatting_collection(vec![cf]);
    });

    let data = edit_sheet1_xml(&data, |xml| {
        let start = xml.find(r#"<c r="A4""#).expect("A4");
        let end = start + xml[start..].find("</c>").expect("A4 ends") + "</c>".len();
        format!(
            r#"{}<c r="A4" t="str"><f>""</f><v></v></c>{}"#,
            &xml[..start],
            &xml[end..]
        )
    });
    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);
    let red = Some(Color::new(255, 0, 0));
    assert!(tp.table.rows[0].cells[0].background.is_none(), "1 is not 0");
    assert_eq!(tp.table.rows[1].cells[0].background, red, "blank is 0");
    assert_eq!(tp.table.rows[2].cells[0].background, red, "0 is 0");
    assert!(
        tp.table.rows[3].cells[0].background.is_none(),
        "an empty string is text, not a blank"
    );
}

/// Rewrite `xl/worksheets/sheet1.xml` with `edit`.
fn edit_sheet1_xml(xlsx_bytes: &[u8], edit: impl Fn(&str) -> String) -> Vec<u8> {
    edit_part(xlsx_bytes, "xl/worksheets/sheet1.xml", edit)
}

/// Rewrite the part `path` with `edit`.
fn edit_part(xlsx_bytes: &[u8], path: &str, edit: impl Fn(&str) -> String) -> Vec<u8> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(xlsx_bytes.to_vec())).expect("read zip");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).expect("zip entry");
        let name: String = file.name().expect("entry name should decode").into_owned();
        let mut content: Vec<u8> = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut content).expect("read entry");
        if name == path {
            content = edit(&String::from_utf8(content).expect("part xml utf8")).into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("start entry");
        std::io::Write::write_all(&mut out, &content).expect("write entry");
    }
    out.finish().expect("finish zip").into_inner()
}

/// Rules Excel writes only in the worksheet's Excel 2010 extension
/// (`x14:conditionalFormatting`, with the format inline in `x14:dxf`) print
/// as the main rules do: a `beginsWith` on a quoted text and a `cellIs`
/// comparing with another cell of the sheet. umya reads none of the
/// extension, so office2pdf printed neither fill.
#[test]
fn test_cond_fmt_rules_in_the_x14_extension_apply() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value("apple pie");
        sheet.get_cell_mut("A2").set_value("banana");
        sheet.get_cell_mut("B1").set_value_number(5.0);
        sheet.get_cell_mut("B2").set_value_number(7.0);
        sheet.get_cell_mut("C1").set_value_number(7.0);
    });
    let extension: &str = r#"<extLst><ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:conditionalFormattings>
<x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:cfRule type="beginsWith" priority="2" operator="beginsWith" id="{00000000-0000-0000-0000-000000000001}"><xm:f>LEFT(A1,LEN("app"))="app"</xm:f><xm:f>"app"</xm:f><x14:dxf><fill><patternFill><bgColor rgb="FFFF0000"/></patternFill></fill></x14:dxf></x14:cfRule><xm:sqref>A1:A2</xm:sqref></x14:conditionalFormatting>
<x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:cfRule type="cellIs" priority="1" operator="equal" id="{00000000-0000-0000-0000-000000000002}"><xm:f>$C$1</xm:f><x14:dxf><font><b/><color rgb="FF0000FF"/></font></x14:dxf></x14:cfRule><xm:sqref>B1:B2</xm:sqref></x14:conditionalFormatting>
</x14:conditionalFormattings></ext></extLst></worksheet>"#;
    let data = edit_sheet1_xml(&data, |xml| xml.replace("</worksheet>", extension));

    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let tp = get_sheet_page(&doc, 0);
    assert_eq!(
        tp.table.rows[0].cells[0].background,
        Some(Color::new(255, 0, 0)),
        "A1 begins with the text"
    );
    assert!(tp.table.rows[1].cells[0].background.is_none());
    let run_color = |row: usize| match &tp.table.rows[row].cells[1].content[0] {
        Block::Paragraph(paragraph) => paragraph.runs[0].style.color,
        _ => None,
    };
    assert_eq!(run_color(0), None, "5 is not C1");
    assert_eq!(run_color(1), Some(Color::new(0, 0, 255)), "7 equals C1");
}

/// A rule's operands and formulas read other cells and other sheets, as any
/// formula does: Excel paints by them, whether the sheet name is quoted or
/// not.
#[test]
fn test_cond_fmt_formulas_read_other_cells_and_sheets() {
    let mut book = umya_spreadsheet::new_file();
    let limits = book.new_sheet("Limit values").unwrap();
    limits.get_cell_mut("B1").set_value_number(2.0);
    limits.get_cell_mut("B2").set_value_number(3.0);
    let sheet = book.get_sheet_mut(&0).unwrap();
    for row in 1..=3 {
        for column in 1..=4 {
            sheet
                .get_cell_mut((column, row))
                .set_value_number(f64::from(row));
        }
    }
    sheet.get_cell_mut("F1").set_value_number(2.0);
    let mut cursor = Cursor::new(Vec::new());
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut cursor).unwrap();
    let rules: &str = r#"<conditionalFormatting sqref="A1:A3"><cfRule type="cellIs" dxfId="0" priority="1" operator="greaterThan"><formula>$F$1</formula></cfRule></conditionalFormatting>
<conditionalFormatting sqref="B1:B3"><cfRule type="cellIs" dxfId="0" priority="2" operator="between"><formula>'Limit values'!$B$1</formula><formula>'Limit values'!$B$2</formula></cfRule></conditionalFormatting>
<conditionalFormatting sqref="C1:C3"><cfRule type="expression" dxfId="0" priority="3"><formula>COUNTIF('Limit values'!$B$1:$B$2,C1)=0</formula></cfRule></conditionalFormatting>
<conditionalFormatting sqref="D1:D3"><cfRule type="cellIs" dxfId="0" priority="4" operator="notBetween"><formula>'Limit values'!$B1</formula><formula>2</formula></cfRule></conditionalFormatting>"#;
    let data = edit_sheet1_xml(cursor.get_ref(), |xml| {
        xml.replacen("</sheetData>", &format!("</sheetData>{rules}"), 1)
    });
    let data = with_dxfs(&data, RED_FILL_DXF);

    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let rows = &get_sheet_page(&doc, 0).table.rows;
    let painted = |column: usize| -> Vec<bool> {
        rows[..3]
            .iter()
            .map(|row| row.cells[column].background.is_some())
            .collect()
    };
    assert_eq!(painted(0), [false, false, true], "above F1");
    assert_eq!(painted(1), [false, true, true], "between two cells");
    assert_eq!(painted(2), [true, false, false], "not in the other list");
    // D1: outside 2..2; D2: outside 3..2, which Excel reads as 2..3; D3:
    // outside blank..2.
    assert_eq!(painted(3), [true, false, true], "a relative bound");
}

/// A dxf with a red fill, for rules added as XML.
const RED_FILL_DXF: &str =
    r#"<dxf><fill><patternFill><bgColor rgb="FFFF0000"/></patternFill></fill></dxf>"#;

/// Which of the first sheet's cells have a background, as `(column, row)`.
fn painted_cells(data: &[u8]) -> Vec<(usize, usize)> {
    let (doc, _warnings) = XlsxParser.parse(data, &ConvertOptions::default()).unwrap();
    let rows = &get_sheet_page(&doc, 0).table.rows;
    rows.iter()
        .enumerate()
        .flat_map(|(row, cells)| {
            cells
                .cells
                .iter()
                .enumerate()
                .filter(|(_, cell)| cell.background.is_some())
                .map(move |(column, _)| (column + 1, row + 1))
        })
        .collect()
}

/// A rule over several ranges writes its relative references for the
/// top-left corner of them all, however they are listed: Windows Excel
/// paints A1, not C5, for `A1=1` over `C5:C6 A1:A2`.
#[test]
fn test_cond_fmt_formula_starts_at_the_corner_of_all_its_ranges() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        for row in 1..=6 {
            for column in 1..=4 {
                sheet.get_cell_mut((column, row)).set_value_number(0.0);
            }
        }
        sheet.get_cell_mut("A1").set_value_number(1.0);
        sheet.get_cell_mut("C5").set_value_number(2.0);
    });
    let data = edit_sheet1_xml(&data, |xml| {
        xml.replacen("</sheetData>", r#"</sheetData><conditionalFormatting sqref="C5:C6 A1:A2"><cfRule type="expression" dxfId="0" priority="1"><formula>A1=1</formula></cfRule></conditionalFormatting>"#, 1)
    });
    assert_eq!(painted_cells(&with_dxfs(&data, RED_FILL_DXF)), [(1, 1)]);
}

/// Windows Excel tests a text rule by its formula, without regard to case,
/// and "does not contain" holds for a blank cell.
#[test]
fn test_cond_fmt_text_rules_ignore_case() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        for column in 1..=4 {
            for (row, text) in [(1, "APPLE"), (2, "Pineapple"), (3, "x")] {
                sheet.get_cell_mut((column, row)).set_value(text);
            }
        }
        sheet.get_cell_mut("E4").set_value("end");
    });
    let rules: &str = r#"<conditionalFormatting sqref="A1:A4"><cfRule type="containsText" dxfId="0" priority="1" operator="containsText" text="apple"><formula>NOT(ISERROR(SEARCH("apple",A1)))</formula></cfRule></conditionalFormatting>
<conditionalFormatting sqref="B1:B4"><cfRule type="notContainsText" dxfId="0" priority="2" operator="notContains" text="apple"><formula>ISERROR(SEARCH("apple",B1))</formula></cfRule></conditionalFormatting>
<conditionalFormatting sqref="C1:C4"><cfRule type="beginsWith" dxfId="0" priority="3" operator="beginsWith" text="apple"><formula>LEFT(C1,LEN("apple"))="apple"</formula></cfRule></conditionalFormatting>
<conditionalFormatting sqref="D1:D4"><cfRule type="endsWith" dxfId="0" priority="4" operator="endsWith" text="apple"/></conditionalFormatting>"#;
    let data = edit_sheet1_xml(&data, |xml| {
        xml.replacen("</sheetData>", &format!("</sheetData>{rules}"), 1)
    });
    let mut painted = painted_cells(&with_dxfs(&data, RED_FILL_DXF));
    painted.sort_unstable();
    assert_eq!(
        painted,
        [(1, 1), (1, 2), (2, 3), (2, 4), (3, 1), (4, 1), (4, 2)]
    );
}

/// `stopIfTrue` keeps every lower rule off a cell it matches, colour scales
/// included; without it a lower rule still adds what the higher one leaves
/// open. Windows Excel prints 3 plain red here in A and red on a blue-bold
/// run in B.
#[test]
fn test_cond_fmt_stop_if_true_keeps_lower_rules_off() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        for row in 1..=3 {
            for column in 1..=3 {
                sheet
                    .get_cell_mut((column, row))
                    .set_value_number(f64::from(row));
            }
        }
    });
    let above = |priority: u32, dxf: u32, floor: u32, extra: &str| {
        format!(
            r#"<cfRule type="cellIs" dxfId="{dxf}" priority="{priority}" operator="greaterThan"{extra}><formula>{floor}</formula></cfRule>"#
        )
    };
    let stop: &str = r#" stopIfTrue="1""#;
    let scale: &str = r#"<cfRule type="colorScale" priority="6"><colorScale><cfvo type="min"/><cfvo type="max"/><color rgb="FF00FF00"/><color rgb="FF0000FF"/></colorScale></cfRule>"#;
    let rules: String = [
        ("A1:A3", above(1, 0, 2, stop) + &above(2, 1, 1, "")),
        ("B1:B3", above(3, 0, 2, "") + &above(4, 1, 1, "")),
        ("C1:C3", above(5, 1, 2, stop) + scale),
    ]
    .iter()
    .map(|(range, rules)| {
        format!(r#"<conditionalFormatting sqref="{range}">{rules}</conditionalFormatting>"#)
    })
    .collect();
    let data = edit_sheet1_xml(&data, |xml| {
        xml.replacen("</sheetData>", &format!("</sheetData>{rules}"), 1)
    });
    let traits: &str = r#"<dxf><font><b/><i/><u/><strike/></font></dxf>"#;
    let data = with_dxfs(&data, &format!("{RED_FILL_DXF}{traits}"));

    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let rows = &get_sheet_page(&doc, 0).table.rows;
    let style = |column: usize, row: usize| first_run_style(&rows[row - 1].cells[column - 1]);
    let bold = |column: usize, row: usize| style(column, row).bold == Some(true);
    assert_eq!([1, 2, 3].map(|row| bold(1, row)), [false, true, false]);
    assert_eq!([1, 2, 3].map(|row| bold(2, row)), [false, true, true]);
    let dressed = style(2, 3);
    assert_eq!(dressed.italic, Some(true));
    assert_eq!(dressed.underline, Some(true));
    assert_eq!(dressed.strikethrough, Some(true));
    let scaled = [1, 2, 3].map(|row| rows[row - 1].cells[2].background.is_some());
    assert_eq!(scaled, [true, true, false]);
}

/// Windows Excel scales a plain data bar rule backwards where its bounds are
/// given backwards.
#[test]
fn test_cond_fmt_data_bar_bounds_can_run_backwards() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        for (row, value) in (1..).zip([1.0, 5.0]) {
            sheet.get_cell_mut((1, row)).set_value_number(value);
        }
    });
    let data = edit_sheet1_xml(&data, |xml| {
        xml.replacen("</sheetData>", r#"</sheetData><conditionalFormatting sqref="A1:A2"><cfRule type="dataBar" priority="1"><dataBar><cfvo type="num" val="5"/><cfvo type="num" val="0"/><color rgb="FF638EC6"/></dataBar></cfRule></conditionalFormatting>"#, 1)
    });
    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let lengths: Vec<f64> = get_sheet_page(&doc, 0)
        .table
        .rows
        .iter()
        .filter_map(|row| Some(row.cells[0].data_bar.as_ref()?.fill_pct.round()))
        .collect();
    assert_eq!(lengths, [74.0, 10.0]);
}

/// With the Excel 2010 extension beside it a data bar rule draws negative
/// values leftwards from a dashed axis at zero, in their own colour, and
/// automatic bounds take in zero; `showValue="0"` prints the bar alone.
/// Lengths and places are Windows Excel's for -10, -5, 0, 5, 20.
#[test]
fn test_cond_fmt_data_bar_grows_both_ways_from_its_axis() {
    let bars = |x14_attributes: &str| {
        let data = build_xlsx_with_cond_fmt(|sheet| {
            for (row, value) in (1..).zip([-10.0, -5.0, 0.0, 5.0, 20.0]) {
                sheet.get_cell_mut((1, row)).set_value_number(value);
            }
        });
        let main: &str = r#"</sheetData><conditionalFormatting sqref="A1:A5"><cfRule type="dataBar" priority="1"><dataBar showValue="0"><cfvo type="min"/><cfvo type="max"/><color rgb="FF638EC6"/></dataBar><extLst><ext uri="{B025F937-C7B1-47D3-B67F-A62EFF666E3E}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:id>{A}</x14:id></ext></extLst></cfRule></conditionalFormatting>"#;
        let extension = format!(
            r#"<extLst><ext uri="{{78C0D931-6437-407d-A8EE-F0AAD7539E65}}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:conditionalFormattings><x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:cfRule type="dataBar" id="{{A}}"><x14:dataBar minLength="0" maxLength="100" gradient="0"{x14_attributes}><x14:cfvo type="autoMin"/><x14:cfvo type="autoMax"/><x14:negativeFillColor rgb="FFFF0000"/><x14:axisColor rgb="FF000000"/></x14:dataBar></x14:cfRule><xm:sqref>A1:A5</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext></extLst></worksheet>"#
        );
        let data = edit_sheet1_xml(&data, |xml| {
            xml.replacen("</sheetData>", main, 1)
                .replacen("</worksheet>", &extension, 1)
        });
        let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
        let rows = &get_sheet_page(&doc, 0).table.rows;
        assert!(rows[4].cells[0].content.iter().all(|block| match block {
            Block::Paragraph(paragraph) => paragraph.runs.iter().all(|run| run.text.is_empty()),
            _ => true,
        }));
        rows.iter()
            .map(|row| row.cells[0].data_bar.clone().expect("a bar"))
            .collect::<Vec<_>>()
    };
    let places = |bars: &[crate::ir::DataBarInfo]| -> Vec<(i64, i64, bool)> {
        bars.iter()
            .map(|bar| {
                (
                    bar.start_pct.round() as i64,
                    bar.fill_pct.round() as i64,
                    bar.leftwards,
                )
            })
            .collect()
    };

    let automatic = bars("");
    assert_eq!(
        places(&automatic)[..2],
        [(0, 33, true), (17, 17, true)],
        "negative bars end at the axis"
    );
    assert_eq!(places(&automatic)[3..], [(33, 17, false), (33, 67, false)]);
    assert_eq!(automatic[2].fill_pct, 0.0, "zero draws no bar");
    assert_eq!(automatic[0].color, Color::new(255, 0, 0));
    assert_eq!(automatic[4].color, Color::new(0x63, 0x8E, 0xC6));
    let axis = automatic[2].axis.expect("the axis crosses every row");
    assert!((axis.position_pct - 100.0 / 3.0).abs() < 1e-9);

    let middle = bars(r#" axisPosition="middle""#);
    assert_eq!(places(&middle)[0], (25, 25, true));
    assert_eq!(places(&middle)[4], (50, 50, false));

    let edge = bars(r#" axisPosition="none""#);
    assert_eq!(places(&edge)[1], (0, 17, false));
    assert_eq!(edge[1].axis, None);

    let mirrored = bars(r#" direction="rightToLeft""#);
    assert_eq!(places(&mirrored)[0], (67, 33, false));
    assert_eq!(places(&mirrored)[4], (0, 67, true));
}

/// A dxf's `patternType="none"` paints nothing whatever its `bgColor`, where
/// one naming no pattern is solid.
#[test]
fn test_cond_fmt_pattern_none_paints_nothing() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        sheet.get_cell_mut("A1").set_value_number(1.0);
        sheet.get_cell_mut("B1").set_value_number(1.0);
    });
    let rules: &str = r#"<conditionalFormatting sqref="A1"><cfRule type="cellIs" dxfId="0" priority="1" operator="equal"><formula>1</formula></cfRule></conditionalFormatting><conditionalFormatting sqref="B1"><cfRule type="cellIs" dxfId="1" priority="2" operator="equal"><formula>1</formula></cfRule></conditionalFormatting>"#;
    let data = edit_sheet1_xml(&data, |xml| {
        xml.replacen("</sheetData>", &format!("</sheetData>{rules}"), 1)
    });
    let none = RED_FILL_DXF.replace("<patternFill>", r#"<patternFill patternType="none">"#);
    let data = with_dxfs(&data, &format!("{none}{RED_FILL_DXF}"));
    assert_eq!(painted_cells(&data), [(2, 1)]);
}

/// A rule's border takes the place of the cell's own on each side its dxf
/// states, an empty side clearing it, and governs the edge shared with the
/// cell below, as Windows Excel prints it.
#[test]
fn test_cond_fmt_borders_replace_the_cells_own() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        for cell in ["A1", "A2", "C1", "C2"] {
            sheet.get_cell_mut(cell).set_value_number(1.0);
            let borders = sheet.get_style_mut(cell).get_borders_mut();
            borders
                .get_top_mut()
                .set_border_style(umya_spreadsheet::Border::BORDER_MEDIUM);
            borders
                .get_left_mut()
                .set_border_style(umya_spreadsheet::Border::BORDER_MEDIUM);
        }
    });
    let rules: &str = r#"<conditionalFormatting sqref="A1"><cfRule type="cellIs" dxfId="0" priority="1" operator="equal"><formula>1</formula></cfRule></conditionalFormatting><conditionalFormatting sqref="C1"><cfRule type="cellIs" dxfId="1" priority="2" operator="equal"><formula>1</formula></cfRule></conditionalFormatting>"#;
    let data = edit_sheet1_xml(&data, |xml| {
        xml.replacen("</sheetData>", &format!("</sheetData>{rules}"), 1)
    });
    let data = with_dxfs(
        &data,
        r#"<dxf><border><bottom style="thin"><color rgb="FFFF0000"/></bottom></border></dxf><dxf><border><left/><right/><top/><bottom/></border></dxf>"#,
    );

    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let rows = &get_sheet_page(&doc, 0).table.rows;
    let border = |column: usize, row: usize| {
        let border = rows[row].cells[column].border.clone().unwrap_or_default();
        [border.top, border.bottom, border.left, border.right]
            .map(|side| side.map(|side| side.color))
    };
    let (black, red) = (Some(Color::black()), Some(Color::new(255, 0, 0)));
    assert_eq!(border(0, 0), [black, red, black, None], "A1");
    assert_eq!(border(0, 1), [red, None, black, None], "A2 below it");
    assert_eq!(border(2, 0), [None; 4], "C1 is cleared");
    assert_eq!(border(2, 1), [None, None, black, None], "C2 below it");
}

/// Colour scales as Windows Excel paints them: a range of equal values, or
/// one whose median is its maximum, takes the last colour; a bound may be a
/// cell or a formula; bounds given high to low read low to high; and a
/// colour may be a theme colour.
#[test]
fn test_color_scale_ties_references_and_theme_colours() {
    let red = Color::new(0xFF, 0, 0);
    let yellow = Color::new(0xFF, 0xFF, 0);
    let green = Color::new(0, 0xFF, 0);
    const THREE: &str = r#"<cfvo type="min"/><cfvo type="percentile" val="50"/><cfvo type="max"/>"#;
    let ryg: &str = r#"<color rgb="FFFF0000"/><color rgb="FFFFFF00"/><color rgb="FF00FF00"/>"#;
    let cases: [([f64; 3], &str, &str, [Color; 3]); 6] = [
        ([1.0, 2.0, 2.0], THREE, ryg, [red, green, green]),
        ([1.0, 1.0, 2.0], THREE, ryg, [red, red, green]),
        ([4.0, 4.0, 4.0], THREE, ryg, [green, green, green]),
        (
            [1.0, 3.0, 8.0],
            r#"<cfvo type="formula" val="$H$1-1"/><cfvo type="num" val="$H$1"/><cfvo type="num" val="$H$2"/>"#,
            ryg,
            [red, yellow, green],
        ),
        (
            [9.0, 1.0, 1.0],
            r#"<cfvo type="num" val="9"/><cfvo type="num" val="1"/>"#,
            r#"<color rgb="FFFF0000"/><color rgb="FFFFFF00"/>"#,
            [yellow, red, red],
        ),
        (
            [1.0, 2.0, 2.0],
            r#"<cfvo type="min"/><cfvo type="max"/>"#,
            r#"<color rgb="FFFF0000"/><color theme="4"/>"#,
            [
                red,
                Color::new(0x44, 0x72, 0xC4),
                Color::new(0x44, 0x72, 0xC4),
            ],
        ),
    ];
    let data = build_xlsx_with_cond_fmt(|sheet| {
        for (column, (values, ..)) in (1..).zip(&cases) {
            for (row, value) in (1..).zip(values) {
                sheet.get_cell_mut((column, row)).set_value_number(*value);
            }
        }
        sheet.get_cell_mut("H1").set_value_number(3.0);
        sheet.get_cell_mut("H2").set_value_number(8.0);
    });
    let rules: String = ('A'..)
        .zip(1..)
        .zip(&cases)
        .map(|((column, priority), (_, cfvos, colors, _))| {
            format!(
                r#"<conditionalFormatting sqref="{column}1:{column}3"><cfRule type="colorScale" priority="{priority}"><colorScale>{cfvos}{colors}</colorScale></cfRule></conditionalFormatting>"#
            )
        })
        .collect();
    let data = edit_sheet1_xml(&data, |xml| {
        xml.replacen("</sheetData>", &format!("</sheetData>{rules}"), 1)
    });

    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let rows = &get_sheet_page(&doc, 0).table.rows;
    for (column, (values, _, _, expected)) in cases.iter().enumerate() {
        let painted = [0, 1, 2].map(|row: usize| rows[row].cells[column].background);
        assert_eq!(painted, expected.map(Some), "column {column}: {values:?}");
    }
}

/// The style of a cell's first run.
fn first_run_style(cell: &TableCell) -> TextStyle {
    match &cell.content[0] {
        Block::Paragraph(paragraph) => paragraph.runs[0].style.clone(),
        other => panic!("expected a paragraph, got {other:?}"),
    }
}

/// A Gantt chart's bars are `expression` rules naming the workbook's defined
/// names, whose relative references move with the cell and which name one
/// another (issue #852).
#[test]
fn test_cond_fmt_expressions_resolve_nested_defined_names() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        // A task from period 2 for 3 periods; the periods 1 to 6 from D1.
        sheet.get_cell_mut("A2").set_value_number(2.0);
        sheet.get_cell_mut("B2").set_value_number(3.0);
        for period in 1..=6 {
            let column: u32 = period + 3;
            sheet
                .get_cell_mut((column, 1))
                .set_value_number(f64::from(period));
            sheet.get_cell_mut((column, 2)).set_value("x");
        }
    });
    let data = edit_sheet1_xml(&data, |xml| {
        xml.replacen("</sheetData>", r#"</sheetData><conditionalFormatting sqref="D2:I2"><cfRule type="expression" dxfId="0" priority="1"><formula>Planned</formula></cfRule></conditionalFormatting>"#, 1)
    });
    let data = edit_part(&data, "xl/workbook.xml", |xml| {
        // Written for A1, as a relative name is.
        xml.replacen("</sheets>", "</sheets><definedNames><definedName name=\"InPlan\">Sheet1!A$1=MEDIAN(Sheet1!A$1,Sheet1!$A1,Sheet1!$A1+Sheet1!$B1-1)</definedName><definedName name=\"Planned\">InPlan*(Sheet1!$A1&gt;0)</definedName></definedNames>", 1)
    });
    let data = with_dxfs(&data, RED_FILL_DXF);

    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let cells = &get_sheet_page(&doc, 0).table.rows[1].cells;
    let painted: Vec<bool> = cells[3..9]
        .iter()
        .map(|cell| cell.background.is_some())
        .collect();
    assert_eq!(painted, [false, true, true, true, false, false]);
}

/// `data` with `dxfs` as its differential formats.
fn with_dxfs(data: &[u8], dxfs: &str) -> Vec<u8> {
    edit_part(data, "xl/styles.xml", |xml| {
        assert!(!xml.contains("<dxfs"), "umya writes none without rules");
        let count: usize = dxfs.matches("<dxf>").count();
        let list = format!(r#"<dxfs count="{count}">{dxfs}</dxfs></styleSheet>"#);
        xml.replacen("</styleSheet>", &list, 1)
    })
}

/// A conditional format that states a trait to be off takes the cell's own
/// away; one that says nothing of it leaves it. Windows Excel prints the
/// first cell plain and the second as it was.
#[test]
fn test_cond_fmt_turns_off_the_traits_it_states_to_be_off() {
    let data = build_xlsx_with_cond_fmt(|sheet| {
        for row in 1..=2 {
            let cell = sheet.get_cell_mut((1, row));
            cell.set_value("x");
            let font = cell.get_style_mut().get_font_mut();
            font.set_bold(true).set_italic(true).set_strikethrough(true);
            font.set_underline("single");
        }
    });
    let rule = |row: u32| {
        format!(
            r#"<conditionalFormatting sqref="A{row}"><cfRule type="expression" dxfId="{}" priority="{row}"><formula>TRUE</formula></cfRule></conditionalFormatting>"#,
            row - 1
        )
    };
    let data = edit_sheet1_xml(&data, |xml| {
        xml.replacen(
            "</sheetData>",
            &format!("</sheetData>{}{}", rule(1), rule(2)),
            1,
        )
    });
    let color = r#"<color rgb="FF0000FF"/>"#;
    let data = with_dxfs(
        &data,
        &format!(
            r#"<dxf><font><b val="0"/><i val="0"/><strike val="0"/><u val="none"/>{color}</font></dxf><dxf><font>{color}</font></dxf>"#
        ),
    );
    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    let rows = &get_sheet_page(&doc, 0).table.rows;
    let traits = |row: usize| {
        let style = first_run_style(&rows[row].cells[0]);
        [
            style.bold,
            style.italic,
            style.strikethrough,
            style.underline,
        ]
        .map(|on| on == Some(true))
    };
    assert_eq!(traits(0), [false; 4]);
    assert_eq!(traits(1), [true; 4]);
}

/// The icons of the numbers 1 to 5 in A1:A5 under the conditional formats of
/// `xml` (main part) and `x14` (extension).
fn icons_of_one_to_five(xml: &str, x14: &str) -> Vec<Option<String>> {
    let rows: String = (1..=5)
        .map(|n| format!(r#"<row r="{n}"><c r="A{n}"><v>{n}</v></c></row>"#))
        .collect();
    let ext = format!(
        r#"<extLst><ext xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" uri="{{78C0D931-6437-407d-A8EE-F0AAD7539E65}}"><x14:conditionalFormattings>{x14}</x14:conditionalFormattings></ext></extLst>"#
    );
    let data = crate::parser::xlsx::sheet_layout_tests::sheet_xlsx(
        &format!("<sheetData>{rows}</sheetData>{xml}{ext}"),
        "",
    );
    let (doc, _warnings) = XlsxParser.parse(&data, &ConvertOptions::default()).unwrap();
    get_sheet_page(&doc, 0)
        .table
        .rows
        .iter()
        .map(|row| row.cells[0].icon_text.clone())
        .collect()
}

fn x14_icon_rule(set: &str, inner: &str) -> String {
    format!(
        r#"<x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:cfRule type="iconSet" priority="1" id="{{1}}"><x14:iconSet {set}>{inner}</x14:iconSet></x14:cfRule><xm:sqref>A1:A5</xm:sqref></x14:conditionalFormatting>"#
    )
}

fn x14_starts(starts: &[u32]) -> String {
    starts
        .iter()
        .map(|start| format!(r#"<x14:cfvo type="num"><xm:f>{start}</xm:f></x14:cfvo>"#))
        .collect()
}

#[test]
fn an_icon_set_of_the_extension_prints_its_own_icons() {
    use crate::ir::{ICON_BOXES, ICON_STAR, ICON_STAR_EMPTY, ICON_STAR_HALF};
    let boxes = x14_icon_rule(r#"iconSet="5Boxes""#, &x14_starts(&[1, 2, 3, 4, 5]));
    assert_eq!(
        icons_of_one_to_five("", &boxes),
        ICON_BOXES.map(|icon| Some(icon.to_string()))
    );
    let stars = x14_icon_rule(r#"iconSet="3Stars""#, &x14_starts(&[0, 2, 4]));
    assert_eq!(
        icons_of_one_to_five("", &stars),
        [
            ICON_STAR_EMPTY,
            ICON_STAR_HALF,
            ICON_STAR_HALF,
            ICON_STAR,
            ICON_STAR
        ]
        .map(|icon| Some(icon.to_string()))
    );
}

#[test]
fn a_custom_icon_set_mixes_icons_and_none() {
    use crate::ir::{ICON_BARS, ICON_FLAG};
    let custom = x14_icon_rule(
        r#"iconSet="3Arrows" custom="1""#,
        &format!(
            r#"{}<x14:cfIcon iconSet="4Rating" iconId="0"/><x14:cfIcon iconSet="NoIcons" iconId="0"/><x14:cfIcon iconSet="3Flags" iconId="2"/>"#,
            x14_starts(&[0, 2, 4])
        ),
    );
    let (bar, flag) = (Some(ICON_BARS[1].to_string()), Some(ICON_FLAG.to_string()));
    assert_eq!(
        icons_of_one_to_five("", &custom),
        [bar, None, None, flag.clone(), flag]
    );
}

#[test]
fn icon_bands_can_reverse_and_exclude_their_threshold() {
    use crate::ir::{ICON_ARROW_DOWN, ICON_ARROW_RIGHT, ICON_ARROW_UP};
    let rule = r#"<conditionalFormatting sqref="A1:A5"><cfRule type="iconSet" priority="1"><iconSet iconSet="3Arrows" reverse="1"><cfvo type="num" val="0"/><cfvo type="num" val="2" gte="0"/><cfvo type="num" val="4"/></iconSet></cfRule></conditionalFormatting>"#;
    assert_eq!(
        icons_of_one_to_five(rule, ""),
        [
            ICON_ARROW_UP,
            ICON_ARROW_UP,
            ICON_ARROW_RIGHT,
            ICON_ARROW_DOWN,
            ICON_ARROW_DOWN
        ]
        .map(|icon| Some(icon.to_string()))
    );
}
