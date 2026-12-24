use super::*;

const PRINTED: SlideMoment = SlideMoment {
    year: 2026,
    month: 12,
    day: 24,
    hour: 18,
    minute: 1,
    second: 3,
};

/// Read from PowerPoint's own export of a deck with every field type; `-`
/// where the format has no rule here and the stored text stays.
#[test]
fn fields_print_the_moment_in_the_format_of_their_language() {
    let printed: &[(&str, [&str; 13])] = &[
        (
            "en-US",
            [
                "12/24/2026",
                "Thursday, December 24, 2026",
                "24 December 2026",
                "December 24, 2026",
                "24-Dec-26",
                "December 26",
                "Dec-26",
                "12/24/2026 6:01 PM",
                "12/24/2026 6:01:03 PM",
                "18:01",
                "18:01:03",
                "6:01 PM",
                "6:01:03 PM",
            ],
        ),
        (
            "en-GB",
            [
                "24/12/2026",
                "Thursday, 24 December 2026",
                "24 December, 2026",
                "24 December 2026",
                "24-Dec-26",
                "December 26",
                "Dec-26",
                "24/12/2026 18:01",
                "24/12/2026 18:01:03",
                "18:01",
                "18:01:03",
                "6:01 PM",
                "6:01:03 PM",
            ],
        ),
        (
            "de-DE",
            [
                "24.12.2026",
                "Donnerstag, 24. Dezember 2026",
                "24/12/26",
                "24. Dezember 2026",
                "26-12-24",
                "Dezember 26",
                "Dez-26",
                "24.12.2026 18:01",
                "24.12.2026 18:01:03",
                "18:01",
                "18:01:03",
                "6:01",
                "6:01:03",
            ],
        ),
        (
            "fr-FR",
            [
                "24/12/2026",
                "jeudi 24 décembre 2026",
                "24.12.26",
                "24 décembre 2026",
                "24-déc.-26",
                "décembre 26",
                "déc.-26",
                "24/12/2026 18:01",
                "24/12/2026 18:01:03",
                "18:01",
                "18:01:03",
                "6:01",
                "6:01:03",
            ],
        ),
        (
            "nl-NL",
            [
                "24-12-2026",
                "donderdag 24 december 2026",
                "24/12/26",
                "24 december 2026",
                "24-dec-26",
                "december ’26",
                "dec-26",
                "24-12-2026 18:01",
                "24-12-2026 18:01:03",
                "18:01",
                "18:01:03",
                "6:01",
                "6:01:03",
            ],
        ),
        (
            "es-ES",
            [
                "24/12/2026",
                "jueves, 24 de diciembre de 2026",
                "24.12.26",
                "24 de diciembre de 2026",
                "24-dic.-26",
                "diciembre de 2026",
                "dic.-26",
                "24/12/2026 18:01",
                "24/12/2026 18:01:03",
                "18:01",
                "18:01:03",
                "6:01",
                "6:01:03",
            ],
        ),
        (
            "sv-SE",
            [
                "2026-12-24",
                "torsdag den 24 december 2026",
                "26-12-24",
                "24 december 2026",
                "24 dec -26",
                "december 2026",
                "den 24 december 2026",
                "2026-12-24 18:01",
                "26-12-24 06:01",
                "18:01",
                "18:01:03",
                "6.01",
                "6.01",
            ],
        ),
        (
            "pl-PL",
            [
                "24.12.2026",
                "czwartek, 24 grudnia 2026",
                "24/12/26",
                "24 grudnia 2026",
                "24-gru-26",
                "grudzień 26",
                "gru-26",
                "24.12.2026 18:01",
                "24.12.2026 18:01:03",
                "18:01",
                "18:01:03",
                "6:01 PM",
                "6:01:03 PM",
            ],
        ),
        (
            "ru-RU",
            [
                "24.12.2026",
                "четверг, 24 декабря 2026 г.",
                "24/12/26",
                "24 декабря 2026 г.",
                "24-дек-26",
                "декабрь 26",
                "дек-26",
                "24.12.2026 18:01",
                "24.12.2026 18:01:03",
                "18:01",
                "18:01:03",
                "6:01",
                "6:01:03",
            ],
        ),
        (
            "hu-HU",
            [
                "2026. 12. 24.",
                "2026. december 24., csütörtök",
                "’26 dec.",
                "2026. december 24.",
                "26-dec.-24",
                "’26 december",
                "dec.-26",
                "2026. 12. 24. 18:01",
                "2026. 12. 24. 18:01:03",
                "18:01",
                "18:01:03",
                "du. 6:01",
                "du. 6:01:03",
            ],
        ),
        (
            "fi-FI",
            [
                "24.12.2026",
                "torstai 24. joulukuu 2026",
                "24/12/26",
                "24. joulukuu 2026",
                "24-jouluk-26",
                "joulukuu 26",
                "jouluk-26",
                "24.12.2026 18.01",
                "24.12.2026 18.01.03",
                "18.01",
                "18.01.03",
                "6.01 ip.",
                "6.01.03 ip.",
            ],
        ),
        (
            "zh-CN",
            [
                "12/24/2026",
                "2026年12月24日",
                "2026年12月24日星期四",
                "2026年12月24日星期四",
                "24-Dec-26",
                "2026年12月",
                "Dec-26",
                "2026年12月24日6时1分",
                "2026年12月24日星期四6时1分3秒",
                "18:01",
                "18:01:03",
                "下午6时1分",
                "下午6时1分3秒",
            ],
        ),
        (
            "ko-KR",
            [
                "12/24/2026",
                "2026년12월24일목요일",
                "-",
                "2026년12월24일",
                "24-Dec-26",
                "2026년12월",
                "-",
                "12/24/2026 6:01 PM",
                "12/24/2026 6:01:03 PM",
                "18:01",
                "18:01:03",
                "오후6시1분",
                "오후6시1분3초",
            ],
        ),
        (
            "ja-JP",
            [
                "12/24/2026",
                "Thursday, December 24, 2026",
                "-",
                "2026年12月24日",
                "24-Dec-26",
                "-",
                "-",
                "26/12/24 18時1分",
                "26/12/24 18時1分3秒",
                "18:01",
                "18:01:03",
                "18時1分",
                "18時1分3秒",
            ],
        ),
        (
            "it-IT",
            [
                "24/12/2026",
                "giovedì 24 dicembre 2026",
                "dic. ’26",
                "24 dicembre 2026",
                "24-12.-26",
                "dicembre ’26",
                "dic-26",
                "24/12/2026 18:01",
                "24/12/2026 18:01:03",
                "18:01",
                "18:01:03",
                "6:01",
                "6:01:03",
            ],
        ),
    ];
    for (language, texts) in printed {
        for (index, expected) in texts.iter().enumerate() {
            let field_type = format!("datetime{}", index + 1);
            let text = field_text(&field_type, Some(language), PRINTED);
            assert_eq!(
                text.as_deref().unwrap_or("-"),
                expected.trim_end(),
                "{field_type} in {language}"
            );
        }
        let short = field_text("datetime1", Some(language), PRINTED);
        assert_eq!(field_text("datetime", Some(language), PRINTED), short);
        assert_eq!(
            field_text("datetimeFigureOut", Some(language), PRINTED),
            short
        );
    }
}

#[test]
fn single_digits_are_padded_only_where_the_language_pads_them() {
    let early = SlideMoment {
        year: 2027,
        month: 3,
        day: 5,
        hour: 0,
        minute: 7,
        second: 9,
    };
    let text = |field_type: &str, language: &str| field_text(field_type, Some(language), early);
    assert_eq!(text("datetime1", "en-US").as_deref(), Some("3/5/2027"));
    assert_eq!(text("datetime1", "en-GB").as_deref(), Some("05/03/2027"));
    assert_eq!(text("datetime1", "nl-NL").as_deref(), Some("5-3-2027"));
    assert_eq!(text("datetime13", "en-US").as_deref(), Some("12:07:09 AM"));
    assert_eq!(
        text("datetime2", "en-US").as_deref(),
        Some("Friday, March 5, 2027")
    );
    assert_eq!(text("datetime7", "de-DE").as_deref(), Some("Mrz-27"));
}

#[test]
fn a_language_without_formats_borrows_from_its_nearest_relative() {
    let text = |language: Option<&str>| field_text("datetime1", language, PRINTED);
    assert_eq!(text(None).as_deref(), Some("12/24/2026"));
    assert_eq!(text(Some("en-UA")).as_deref(), Some("24/12/2026"));
    assert_eq!(text(Some("es-ES_tradnl")).as_deref(), Some("24/12/2026"));
    assert_eq!(text(Some("ar-SA")), None);
    assert_eq!(field_text("slidenum", Some("en-US"), PRINTED), None);
    assert_eq!(field_text("datetime14", Some("en-US"), PRINTED), None);
}

#[test]
fn every_row_of_the_table_is_complete() {
    for line in FORMATS.lines().filter(|line| !line.starts_with('#')) {
        let row: Vec<&str> = line.split('\t').collect();
        assert_eq!(row.len(), NAME_COLUMNS + 13, "{}", row[0]);
        assert_eq!(row[5].split('/').count(), 7, "{}", row[0]);
        for months in row[1..5].iter().filter(|months| !months.is_empty()) {
            assert_eq!(months.split('/').count(), 12, "{}", row[0]);
        }
    }
}
