use super::*;

const STOPS: &str = r##"<stop offset="0" stop-color="#ff0000"/><stop offset="1" stop-color="#0000ff" stop-opacity=".5"/>"##;
/// Has no inverse in the writer.
const FLAT: &str = "matrix(1e-20 1e-21 -.1 1 5 5)";

fn picture(content: &str) -> String {
    format!(r#"<svg xmlns="{SVG_NAMESPACE}" viewBox="0 0 300 200">{content}</svg>"#)
}

fn repeating(id: &str, matrix: &str) -> String {
    format!(
        r#"<linearGradient id="{id}" gradientUnits="userSpaceOnUse" x2="100" spreadMethod="repeat" gradientTransform="{matrix}">{STOPS}</linearGradient>"#
    )
}

fn checked(content: &str) -> Checked {
    check(
        picture(content).as_bytes(),
        &mut Room::default(),
        || 1,
        || None,
    )
}

fn mended_text(content: &str) -> String {
    match checked(content) {
        Checked::Mended(data) => String::from_utf8(data).unwrap(),
        other => panic!("{other:?}"),
    }
}

/// The whole way to a PDF, which aborts the tests if the guard lets too much
/// through.
fn draws(content: &str) {
    let svg = match checked(content) {
        Checked::Safe => picture(content).into_bytes(),
        Checked::Mended(data) => data,
        Checked::Refused => panic!("refused"),
    };
    let image = crate::render::typst_gen::ImageAsset {
        path: "a.svg".to_string(),
        data: svg,
    };
    let source = "#set page(width: 300pt, height: 200pt, margin: 0pt)\n#image(\"a.svg\")";
    crate::render::pdf::compile_to_pdf(source, &[image], None, &[], false, false).unwrap();
}

#[test]
fn a_harmless_picture_is_left_as_it_is() {
    for content in [
        r#"<rect width="9" height="9"/>"#.to_string(),
        repeating("g", "rotate(30) scale(.01)") + r#"<rect width="9" height="9" fill="url(#g)"/>"#,
        format!(
            r#"<linearGradient id="g" spreadMethod="reflect" x2=".1">{STOPS}</linearGradient><ellipse cx="9" cy="9" rx="8" ry=".5" fill="url(#g)"/>"#
        ),
        r#"<path d="M5-20A5.5.3-4 010-.1a2e1.5 0 0 1 3 3"/>"#.to_string(),
        r#"<filter id="f"><feMorphology radius="1"/><feGaussianBlur stdDeviation="3"/></filter><rect width="250" height="190" filter="url(#f)"/>"#.to_string(),
        r#"<filter id="f"><feMorphology radius="1"/><feGaussianBlur stdDeviation="3"/></filter><rect width="250" height="190" filter="url(#f)"/>"#.to_string(),
        // Style sheets as drawing programs write them.
        r#"<style>.a{clip-path:url(#c)}.bg,.b{fill:#fff}</style><clipPath id="c"><rect class="b" width="9" height="9"/></clipPath><g class="a"><g class="bg"><rect width="9" height="9"/></g></g>"#.to_string(),
        // Unsafe, but not used.
        repeating("g", FLAT) + r#"<rect width="9" height="9"/>"#,
    ] {
        assert_eq!(checked(&content), Checked::Safe, "{content}");
        draws(&content);
    }
}

#[test]
fn a_gradient_without_an_inverse_becomes_its_last_color() {
    let content = repeating("bad", FLAT)
        + &repeating("good", "scale(.1)")
        + r#"<rect width="300" height="100" fill="url(#bad)"/><rect y="100" width="300" height="100" fill="url(#good)"/>"#;
    let text = mended_text(&content);
    assert!(text.contains("stop-color:#0000ff;stop-opacity:0.5"));
    assert!(!text.contains("1e-20"));
    assert!(text.contains(&repeating("good", "scale(.1)")));
    draws(&content);
}

#[test]
fn gradients_that_are_alike_are_all_mended() {
    let one = |id: &str| {
        repeating(id, FLAT) + &format!(r#"<rect width="9" height="9" fill="url(#{id})"/>"#)
    };
    let text = mended_text(&(one("a") + &one("b") + &one("c")));
    assert!(!text.contains("1e-20"));
}

#[test]
fn an_unsafe_gradient_is_found_wherever_it_paints() {
    let bad = repeating("g", FLAT);
    let rect = r#"<rect width="50" height="50" fill="url(#g)"/>"#;
    let shape = r#"<rect width="50" height="50" "#;
    for content in [
        r#"<path d="M0 0L90 90" stroke-width="5" stroke="url(#g)"/>"#.to_string(),
        format!(
            r#"<pattern id="p" width=".1" height=".1">{rect}</pattern>{shape}fill="url(#p)"/>"#
        ),
        format!(r#"<mask id="m">{rect}</mask>{shape}mask="url(#m)"/>"#),
        format!(r##"<g id="u">{rect}</g><use href="#u" x="60"/>"##),
        format!(r#"<g filter="url(#f)">{rect}</g><filter id="f"><feOffset dx="1"/></filter>"#),
    ] {
        let content = format!("{bad}{content}");
        assert!(!mended_text(&content).contains("1e-20"), "{content}");
        draws(&content);
    }
}

#[test]
fn a_shape_too_flat_for_its_own_gradient_is_mended() {
    // The box is the gradient's unit square.
    let content = format!(
        r#"<linearGradient id="g" x2="1" y2="1" spreadMethod="repeat" gradientTransform="rotate(9)">{STOPS}</linearGradient><rect width="1e-9" height="1e-9" fill="url(#g)"/>"#
    );
    mended_text(&content);
    draws(&content);
}

#[test]
fn text_in_an_unsafe_gradient_is_found() {
    let content =
        repeating("g", FLAT) + r#"<text x="9" y="50" font-size="40" fill="url(#g)">Word</text>"#;
    let svg = picture(&content);
    let mended = check(
        svg.as_bytes(),
        &mut Room::default(),
        || 1,
        crate::render::pdf::any_text_face,
    );
    assert!(matches!(mended, Checked::Mended(_)), "{mended:?}");
}

#[test]
fn a_compressed_picture_is_read() {
    let content = repeating("g", FLAT) + r#"<rect width="9" height="9" fill="url(#g)"/>"#;
    let text = picture(&content);
    // One block, stored as it is.
    let length = text.len() as u16;
    let mut packed = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0, 1];
    packed.extend(length.to_le_bytes());
    packed.extend((!length).to_le_bytes());
    packed.extend(text.bytes());
    let sum = text.bytes().fold(u32::MAX, |sum, byte| {
        (0..8).fold(sum ^ u32::from(byte), |sum, _| {
            (sum >> 1) ^ (0xedb8_8320 & (sum & 1).wrapping_neg())
        })
    });
    packed.extend((!sum).to_le_bytes());
    packed.extend((text.len() as u32).to_le_bytes());
    assert!(matches!(
        check(&packed, &mut Room::default(), || 1, || None),
        Checked::Mended(_)
    ));
}

#[test]
fn what_cannot_be_read_or_mended_is_refused() {
    let inner = picture(&(repeating("g", FLAT) + r#"<rect width="9" height="9" fill="url(#g)"/>"#));
    let inner = inner
        .replace('%', "%25")
        .replace('#', "%23")
        .replace('"', "'");
    let mut nested =
        r#"<pattern id="p0" width=".5" height=".5"><rect width="9" height="9"/></pattern>"#
            .to_string();
    for level in 1..24 {
        let below = level - 1;
        nested += &format!(
            r#"<pattern id="p{level}" patternUnits="userSpaceOnUse" width="5" height="5"><rect width="9" height="9" fill="url(#p{below})"/><rect width="8" height="8" fill="url(#p{below})"/></pattern>"#
        );
    }
    for content in [
        "<rect>".to_string(),
        r#"<image width="9" height="9" href="other.png"/>"#.to_string(),
        r#"<path d="M0 0L1e33 0L1e33 9e32z"/>"#.to_string(),
        format!(r#"<image width="9" height="9" href="data:image/svg+xml,{inner}"/>"#),
        // Filters that read far more pixels than the picture has.
        r#"<filter id="f"><feMorphology radius="90"/></filter><rect width="250" height="190" filter="url(#f)"/>"#.to_string(),
        r#"<filter id="f"><feTurbulence numOctaves="99999999" baseFrequency=".1"/></filter><rect width="250" height="190" filter="url(#f)"/>"#.to_string(),
        // Filters that read far more pixels than the picture has.
        r#"<filter id="f"><feMorphology radius="90"/></filter><rect width="250" height="190" filter="url(#f)"/>"#.to_string(),
        r#"<filter id="f"><feTurbulence numOctaves="99999999" baseFrequency=".1"/></filter><rect width="250" height="190" filter="url(#f)"/>"#.to_string(),
        // Bitmaps past counting.
        format!(r#"<filter id="f">{}</filter><rect width="250" height="190" filter="url(#f)"/>"#, "<feOffset/>".repeat(200)),
        format!(r#"<filter id="f"><feOffset/></filter>{}"#, r#"<rect width="250" height="190" filter="url(#f)"/>"#.repeat(200)),
        // Arcs the reader would cut into pieces for ever.
        r#"<path d="M0 0a1e999 9 0 0 1 9 9"/>"#.to_string(),
        r#"<image width="9" height="9" href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'%3E%3Cellipse rx='1e999' ry='3'/%3E%3C/svg%3E"/>"#.to_string(),
        nested + r#"<rect width="9" height="9" fill="url(#p23)"/>"#,
    ] {
        assert_eq!(checked(&content), Checked::Refused, "{content}");
    }
}

#[test]
fn the_pictures_of_a_document_share_the_room() {
    let blurred = picture(
        r#"<filter id="f"><feOffset/></filter><rect width="250" height="190" filter="url(#f)"/>"#,
    );
    let mut room = Room::default();
    let mut drawn = |uses: usize| check(blurred.as_bytes(), &mut room, || uses, || None);
    assert_eq!(drawn(1), Checked::Safe);
    assert_eq!(drawn(1000), Checked::Refused);
    assert!((0..1000).any(|_| drawn(1) == Checked::Refused));
}

#[test]
fn a_chain_of_references_is_weighed_by_what_it_writes_out() {
    // Each refers twice to the one before.
    let doubled = |count: usize, element: &str, property: &str| {
        let mut content = String::new();
        for at in 0..count {
            let before = at.checked_sub(1).map_or(String::new(), |before| {
                format!(r#"{property}="url(#e{before})""#)
            });
            let rect = format!(r#"<g {before}><rect width="9" height="9"/></g>"#);
            content += &format!(r#"<{element} id="e{at}">{rect}{rect}</{element}>"#);
        }
        content
            + &format!(
                r#"<g {property}="url(#e{})"><rect width="9" height="9"/></g>"#,
                count - 1
            )
    };
    for (element, property) in [
        ("mask", "mask"),
        ("pattern", "fill"),
        ("marker", "marker-end"),
    ] {
        let long = doubled(40, element, property);
        assert_eq!(checked(&long), Checked::Refused, "{element}");
        assert_eq!(
            checked(&doubled(4, element, property)),
            Checked::Safe,
            "{element}"
        );
    }
    let sheet = |count: usize| {
        let rules: String = (1..count)
            .map(|at| format!(".c{at}{{mask:url(#m{})}}", at - 1))
            .collect();
        let masks: String = (0..count)
            .map(|at| format!(r#"<mask id="m{at}"><g class="c{at}"><rect width="9" height="9"/></g><g class="c{at}"/></mask>"#))
            .collect();
        format!(
            r#"<style>{rules}</style>{masks}<rect width="9" height="9" mask="url(#m{})"/>"#,
            count - 1
        )
    };
    assert_eq!(checked(&sheet(40)), Checked::Refused);
    assert_eq!(checked(&sheet(4)), Checked::Safe);
}
