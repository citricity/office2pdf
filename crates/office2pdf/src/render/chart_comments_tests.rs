use super::*;

/// What shows of `whole` when the PDF keeps these runs; `~` stands before each
/// letter that is clipped off.
fn seen(whole: &str, runs: &[&str]) -> (Visible, bool) {
    let drawn: Drawn = runs
        .iter()
        .map(|run| {
            let mut letters: Vec<(char, bool)> = Vec::new();
            let mut kept: bool = true;
            for letter in run.chars() {
                if letter == '~' {
                    kept = false;
                } else {
                    if is_letter(letter) {
                        letters.push((letter, kept));
                    }
                    kept = true;
                }
            }
            letters
        })
        .collect();
    match_letters(whole, drawn)
}

fn visible(ranges: &[(usize, usize)], text: &str, ellipsis: bool) -> Visible {
    Visible {
        ranges: Some(ranges.to_vec()),
        text: text.to_string(),
        ellipsis,
    }
}

#[test]
fn a_name_that_shows_whole_is_not_cut() {
    // White space at a line break or around the name is no loss.
    for runs in [
        vec!["North East"],
        vec!["North", "East"],
        vec!["No", "rth", " East "],
    ] {
        let (shown, is_cut) = seen("  North  East ", &runs);
        assert!(!is_cut, "{runs:?}");
        assert_eq!(shown.text, "North  East");
    }
}

#[test]
fn an_ellipsis_that_office_adds_is_kept_apart() {
    let (shown, is_cut) = seen("North East Region", &["North", "East\u{2026}"]);
    assert!(is_cut);
    assert_eq!(shown, visible(&[(0, 10)], "North East", true));
    // One at the end of the name itself belongs to it.
    let (shown, is_cut) = seen("And so on\u{2026}", &["And so on\u{2026}"]);
    assert!(!is_cut);
    assert_eq!(shown, visible(&[(0, 10)], "And so on\u{2026}", false));
    // One further on in a name that is cut there is an added one.
    let (shown, is_cut) = seen("Wait\u{2026} for it", &["Wait\u{2026}"]);
    assert!(is_cut);
    assert_eq!(shown, visible(&[(0, 4)], "Wait", true));
    // One of the name before an added one.
    let (shown, _) = seen("Wait\u{2026} for it", &["Wait\u{2026}\u{2026}"]);
    assert_eq!(shown, visible(&[(0, 5)], "Wait\u{2026}", true));
}

#[test]
fn letters_clipped_off_leave_their_ranges() {
    // The front of the second of two like words is off the page.
    let (shown, is_cut) = seen("aba aba", &["aba ~a~ba"]);
    assert!(is_cut);
    assert_eq!(shown, visible(&[(0, 3), (6, 7)], "abaa", false));
    let (shown, _) = seen("Guy Thomas", &["~G~u~y Thomas"]);
    assert_eq!(shown, visible(&[(4, 10)], "Thomas", false));
}

/// Offsets count characters, not bytes nor the units of UTF-16.
#[test]
fn ranges_count_code_points() {
    let (shown, _) = seen("é😀 Straße lang", &["é😀 Straße\u{2026}"]);
    assert_eq!(shown, visible(&[(0, 9)], "é😀 Straße", true));
}

#[test]
fn runs_out_of_the_names_order_are_found_where_only_one_place_fits() {
    let (shown, is_cut) = seen("one two three", &["three", "one"]);
    assert!(is_cut);
    assert_eq!(shown, visible(&[(0, 3), (8, 13)], "onethree", false));
    let (shown, is_cut) = seen("one two", &["other"]);
    assert!(is_cut);
    assert_eq!(shown.ranges, None);
}
