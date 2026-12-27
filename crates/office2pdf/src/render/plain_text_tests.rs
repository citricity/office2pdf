use super::*;

fn solid(r: u8, g: u8, b: u8, a: u8) -> Paint {
    Paint::Solid(Color::from_u8(r, g, b, a))
}

#[test]
fn a_colour_is_seen_where_it_differs_from_what_is_behind() {
    let half = [[255.0; 3], [0.0; 3]];
    assert_eq!(seen_share(&solid(255, 255, 255, 255), &half), 0.5);
    assert_eq!(seen_share(&solid(250, 250, 250, 255), &half[..1]), 0.0);
    assert_eq!(seen_share(&solid(0, 0, 0, 0), &half), 0.0);
    // Yellow on white differs in blue alone.
    assert_eq!(seen_share(&solid(255, 255, 0, 255), &half[..1]), 1.0);
    // As good as transparent.
    assert_eq!(seen_share(&solid(0, 0, 0, 5), &half[..1]), 0.0);
    assert_eq!(seen_share(&solid(0, 0, 0, 255), &[]), 0.0);
}

#[test]
fn a_warning_names_the_pages_with_unseen_text() {
    assert_eq!(Unseen::default().detail(), None);
    let some = Unseen { pages: vec![2, 5] };
    let detail = some.detail().unwrap();
    assert!(detail.starts_with("text on pages 2, 5 cannot"), "{detail}");
    let many = Unseen {
        pages: (1..100).collect(),
    };
    let detail = many.detail().unwrap();
    assert!(detail.contains(" 19, 20 and more cannot"), "{detail}");
}

#[test]
fn the_guard_ends_the_plain_mode() {
    assert!(!is_on());
    {
        let _plain = enter(true);
        assert!(is_on());
    }
    assert!(!is_on());
}

/// The PDF writer would draw these outlines as paths of their own.
#[test]
fn an_outline_stays_part_of_its_text() {
    let source = |fill: &str, line: &str| {
        format!("#text(fill: {fill}, stroke: 1pt + {line})[Word]\n\n#rect(fill: red)")
    };
    let (clear, faded) = (
        "gradient.linear(rgb(0, 0, 0, 0), blue)",
        "rgb(255, 0, 0, 50%)",
    );
    for (fill, line) in [
        (clear, "red"),
        ("blue", clear),
        ("blue", faded),
        (clear, faded),
    ] {
        let paths = |plain: bool| {
            let _plain = enter(plain);
            let pdf = crate::render::pdf::compile_to_pdf(
                &source(fill, line),
                &[],
                None,
                &[],
                false,
                false,
            )
            .unwrap();
            let pdf = lopdf::Document::load_mem(&pdf).unwrap();
            let page = pdf.page_iter().next().unwrap();
            let content = pdf.get_and_decode_page_content(page).unwrap();
            let operators = content.operations.iter();
            operators
                .filter(|operation| operation.operator == "c")
                .count()
        };
        assert!(paths(false) > 0, "{fill} {line}");
        assert_eq!(paths(true), 0, "{fill} {line}");
    }
}
