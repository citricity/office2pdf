use super::*;

fn contents(parts: Vec<MathEquation>) -> Vec<String> {
    parts.into_iter().map(|part| part.content).collect()
}

/// The parts of an equation in a line of text.
fn inline(xml: &str) -> Vec<String> {
    contents(typst_math(xml, false))
}

fn display(xml: &str) -> String {
    contents(typst_math(xml, true)).concat()
}

fn run(text: &str) -> String {
    format!(r#"<m:r><a:rPr lang="en-US"/><m:t>{text}</m:t></m:r>"#)
}

fn element(name: &str, parts: &[(&str, &str)]) -> String {
    let parts: String = parts
        .iter()
        .map(|(part, text)| format!("<m:{part}>{}</m:{part}>", run(text)))
        .collect();
    format!("<m:{name}>{parts}</m:{name}>")
}

#[test]
fn no_text_of_an_equation_is_read_as_typst() {
    let text = "#x$_^\"\\";
    let written: String = text
        .chars()
        .map(|character| format!("\\u{{{:x}}}", u32::from(character)))
        .collect();
    assert_eq!(inline(&run(text)), [written]);
    assert_eq!(
        display(r#"<m:r><m:rPr><m:nor/></m:rPr><m:t>a"b</m:t></m:r>"#),
        r##"#"\u{61}\u{22}\u{62}";"##
    );
    // An accent and an operator are values, not text.
    let accent = r##"<m:acc><m:accPr><m:chr m:val="&quot;"/></m:accPr><m:e/></m:acc>"##;
    assert_eq!(display(accent), r##"#math.accent($$, "\u{22}")"##);
}

#[test]
fn a_line_may_end_at_an_operator_between_two_terms() {
    // On lines of its own an equation breaks before the operator.
    let empty = r##"#math.class("normal", box())"##;
    assert_eq!(
        contents(typst_math(&run("x=\u{2212}y+z"), true)),
        [
            r"\u{78}".to_string(),
            format!(r"{empty}\u{{3d}}\u{{2212}}\u{{79}}"),
            format!(r"{empty}\u{{2b}}\u{{7a}}"),
        ]
    );
    // Within text it breaks after it, and the next line starts without the
    // room that follows the operator.
    assert_eq!(
        inline(&run("x=\u{2212}y+z")),
        [
            r"\u{78}\u{3d}",
            r"#h(5em / 18)\u{2212}\u{79}\u{2b}",
            r"#h(4em / 18)\u{7a}",
        ]
    );
    // None starts at the sign of a number, or within a structure.
    assert_eq!(inline(&run("-(+x)")).len(), 1);
    assert_eq!(
        inline(&element("sSup", &[("e", "x"), ("sup", "a+b")])).len(),
        1
    );
}

#[test]
fn letters_slant_and_stand_close_and_numbers_stay_whole() {
    assert_eq!(inline(&run("ha")), [r##"#"\u{210e}";\u{61}"##.to_string()]);
    assert_eq!(
        inline(&run("1,234.")),
        [r##"#"\u{31}\u{2c}\u{32}\u{33}\u{34}";\u{2e}"##.to_string()]
    );
    assert_eq!(inline(&run("x y")), [r"\u{78}#h(0.25em)\u{79}"]);
}

#[test]
fn capital_greek_slants_and_a_colon_stands_against_what_is_before_it() {
    assert_eq!(inline(&run("\u{393}")), [r"\u{1d6e4}"]);
    assert_eq!(
        inline(&run("f:A")),
        [r##"\u{66}#math.class("punctuation", $\u{3a}$)\u{41}"##]
    );
}

#[test]
fn a_fraction_is_at_full_size_anywhere_but_in_a_script() {
    let fraction = element("f", &[("num", "a"), ("den", "b")]);
    let nested = |outer: &str, part: &str| {
        display(&format!(
            "<m:{outer}><m:{part}>{fraction}</m:{part}></m:{outer}>"
        ))
    };
    assert!(nested("f", "den").contains("math.display"));
    assert!(!nested("sSup", "sup").contains("math.display"));
    assert!(nested("borderBox", "e").contains("frame($#math.display("));
    // In a line of text every fraction is small.
    let inside = format!("<m:f><m:den>{fraction}</m:den></m:f>");
    assert!(!inline(&inside).concat().contains("math.display"));
}

#[test]
fn each_structure_becomes_its_own() {
    let (a, b, n) = (r"$\u{61}$", r"$\u{62}$", r"$\u{6e}$");
    let cases = [
        (
            element("sSup", &[("e", "a"), ("sup", "b")]),
            format!("#math.attach({a}, tr: {b})"),
        ),
        (
            element("sSub", &[("e", "a"), ("sub", "b")]),
            format!("#math.attach({a}, br: {b})"),
        ),
        (
            element("sSubSup", &[("e", "a"), ("sub", "b"), ("sup", "n")]),
            format!("#math.attach({a}, tr: {n}, br: {b})"),
        ),
        (
            element("sPre", &[("sub", "b"), ("sup", "n"), ("e", "a")]),
            format!("#math.attach({a}, tl: {n}, bl: {b})"),
        ),
        (
            element("rad", &[("deg", "n"), ("e", "a")]),
            format!("#math.root({n}, {a})"),
        ),
        (
            element("func", &[("fName", "n"), ("e", "a")]),
            format!(r"#math.op({n})\u{{61}}"),
        ),
        (
            element("limLow", &[("e", "a"), ("lim", "n")]),
            format!("#math.attach(math.limits({a}), b: {n})"),
        ),
        (
            element("bar", &[("e", "a")]),
            format!("#math.underline({a})"),
        ),
        (
            element("groupChr", &[("e", "a")]),
            format!("#math.underbrace({a})"),
        ),
    ];
    for (xml, expected) in cases {
        assert_eq!(display(&xml), expected, "{xml}");
    }
    let square = format!(
        r#"<m:rad><m:radPr><m:degHide m:val="1"/></m:radPr><m:deg/><m:e>{}</m:e></m:rad>"#,
        run("a")
    );
    assert_eq!(display(&square), format!("#math.sqrt({a})"));
}

#[test]
fn limits_stand_above_and_below_only_on_a_line_of_their_own() {
    let sum = |place: &str| {
        format!(
            r#"<m:nary><m:naryPr><m:chr m:val="∑"/><m:limLoc m:val="{place}"/><m:supHide m:val="1"/></m:naryPr><m:sub>{}</m:sub><m:sup/><m:e>{}</m:e></m:nary>"#,
            run("n"),
            run("a")
        )
    };
    assert_eq!(
        display(&sum("undOvr")),
        r"#math.attach(math.limits($\u{2211}$), b: $\u{6e}$)\u{61}"
    );
    assert_eq!(
        inline(&sum("undOvr")).concat(),
        r"#math.attach(math.scripts($\u{2211}$), br: $\u{6e}$)\u{61}"
    );
    assert!(display(&sum("subSup")).contains("scripts"));
    // Without a sign of its own it is an integral, whose limits stand beside it.
    let integral = element("nary", &[("sub", "a"), ("sup", "b"), ("e", "n")]);
    assert!(display(&integral).starts_with(r"#math.attach(math.scripts($\u{222b}$), tr:"));
}

#[test]
fn brackets_and_matrices_keep_their_parts() {
    let list = format!(
        r#"<m:d><m:dPr><m:begChr m:val="["/><m:sepChr m:val=";"/><m:endChr m:val=""/></m:dPr><m:e>{}</m:e><m:e>{}</m:e></m:d>"#,
        run("a"),
        run("b")
    );
    assert_eq!(
        display(&list),
        r##"#math.lr($\u{5b}\u{61}#math.class("punctuation", math.mid($\u{3b}$))\u{62}$)"##
    );
    let choose = format!(
        r#"<m:d><m:e><m:f><m:fPr><m:type m:val="noBar"/></m:fPr><m:num>{}</m:num><m:den>{}</m:den></m:f></m:e></m:d>"#,
        run("n"),
        run("b")
    );
    assert_eq!(display(&choose), r"#math.binom($\u{6e}$, $\u{62}$)");
    let row = element("mr", &[("e", "a"), ("e", "b")]);
    assert_eq!(
        display(&format!("<m:m>{row}{row}</m:m>")),
        r"#o2p-math-grid((($\u{61}$,$\u{62}$,),($\u{61}$,$\u{62}$,),))"
    );
    let rows = element("eqArr", &[("e", "a&amp;=b"), ("e", "n")]);
    assert_eq!(
        display(&rows),
        r"#o2p-math-grid(align: left, (($\u{61}$,$\u{3d}\u{62}$,),($\u{6e}$,),))"
    );
}

#[test]
fn hostile_nesting_ends_in_plain_text() {
    let deep = format!(
        "{}{}{}",
        "<m:box><m:e>".repeat(50_000),
        run("a"),
        "</m:e></m:box>".repeat(50_000)
    );
    assert!(display(&deep).len() < 100);
    let nested = format!(
        "{}{}{}",
        "<m:sSup><m:e>".repeat(60),
        run("a"),
        "</m:e></m:sSup>".repeat(60)
    );
    let written = display(&nested);
    assert!(written.contains(r"\u{61}"));
    assert!(written.matches("attach").count() <= MAX_DEPTH);
    // XML that ends early still prints what it held.
    assert_eq!(display("<m:box><m:r><m:t>a"), r"\u{61}");
}
