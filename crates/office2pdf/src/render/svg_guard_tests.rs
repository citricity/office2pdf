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
        Placed::default(),
        &mut Room::default(),
        || None,
    )
}

fn mended_text(content: &str) -> String {
    match checked(content) {
        Checked::Mended(data, _) => String::from_utf8(data).unwrap(),
        other => panic!("{other:?}"),
    }
}

/// The whole way to a PDF, which aborts the tests if the guard lets too much
/// through.
fn draws(content: &str) {
    let svg = match checked(content) {
        Checked::Safe => picture(content).into_bytes(),
        Checked::Mended(data, _) => data,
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
        Placed::default(),
        &mut Room::default(),
        crate::render::pdf::any_text_face,
    );
    assert!(matches!(mended, Checked::Mended(..)), "{mended:?}");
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
        check(&packed, Placed::default(), &mut Room::default(), || None),
        Checked::Mended(..)
    ));
}

#[test]
fn what_cannot_be_read_or_mended_is_refused() {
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
        r#"<path d="M0 0L1e33 0L1e33 9e32z"/>"#.to_string(),
        // Filters that look at far more pixels than the picture has.
        r#"<filter id="f"><feMorphology radius="900"/></filter><rect width="250" height="190" filter="url(#f)"/>"#.to_string(),
        r#"<filter id="f"><feTurbulence numOctaves="99999999" baseFrequency=".1"/></filter><rect width="250" height="190" filter="url(#f)"/>"#.to_string(),
        // Bitmaps past holding.
        format!(r#"<filter id="f">{}</filter><rect width="250" height="190" filter="url(#f)"/>"#, "<feOffset/>".repeat(200)),
        // A circle of references, each written out twice.
        r#"<pattern id="a" width=".5" height=".5"><rect width="9" height="9" fill="url(#b)"/><rect width="9" height="9" fill="url(#b)"/></pattern><pattern id="b" width=".5" height=".5"><rect width="9" height="9" fill="url(#a)"/><rect width="9" height="9" fill="url(#a)"/></pattern><rect width="9" height="9" fill="url(#a)"/>"#.to_string(),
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
    let mut drawn = |uses: usize| {
        let placed = Placed {
            side: 900.0,
            uses,
            sizes: uses,
        };
        check(blurred.as_bytes(), placed, &mut room, || None)
    };
    assert_eq!(drawn(60), Checked::Safe);
    assert_eq!(drawn(100_000), Checked::Refused);
    assert_eq!(drawn(60), Checked::Safe);
    assert!((0..10_000).any(|_| drawn(1) == Checked::Refused));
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

const WORD: &str = r#"<text x="9" y="50">Word</text>"#;

/// Checks that the picture keeps everything but one element, and is drawn.
fn cuts(bad: &str) {
    let content = format!("{bad}{WORD}");
    let Checked::Mended(data, losses) = checked(&content) else {
        panic!("not mended: {bad}");
    };
    assert!(
        losses.has_cut_element && !losses.has_plain_gradient,
        "{bad}"
    );
    let text = String::from_utf8(data).unwrap();
    assert!(text.contains(WORD), "{text}");
    assert!(text.len() < picture(WORD).len() + 300, "{text}");
    draws(&content);
}

#[test]
fn a_link_or_a_damaged_picture_inside_is_cut_out() {
    // A PNG and a GIF that end too early.
    let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAB4AAAAeCAAAAAAeW/F+AAAAGklEQVR42mNg";
    let gif = "data:image/gif;base64,R0lGODlhEAAQAIAAAA==";
    for href in [
        r"C:\pictures\a.png",
        "https://example.com/a.png",
        "",
        "a.png",
        png,
        gif,
    ] {
        cuts(&format!(r#"<image width="9" height="9" href="{href}"/>"#));
    }
    cuts(
        r#"<filter id="f"><feImage href="a.png" result="a"/><feOffset in="a"/></filter><rect width="9" height="9" filter="url(#f)"/>"#,
    );
    // Not drawn, so it does no harm.
    let unused = format!(r#"<defs><image width="9" height="9" href="{png}"/></defs>{WORD}"#);
    assert_eq!(checked(&unused), Checked::Safe);
    draws(&unused);
}

#[test]
fn a_bad_picture_or_arc_inside_is_cut_out() {
    let quoted = |inner: &str| {
        (inner.replace('%', "%25").replace('#', "%23"))
            .replace('"', "'")
            .replace('<', "%3C")
    };
    let flat = repeating("g", FLAT) + r#"<rect width="9" height="9" fill="url(#g)"/>"#;
    // Arcs the reader would cut into pieces for ever.
    let arc = r#"<path d="M0 0a1e999 9 0 0 1 9 9"/>"#;
    cuts(arc);
    for inner in [flat.as_str(), arc] {
        let inner = quoted(&picture(inner));
        cuts(&format!(
            r#"<image width="9" height="9" href="data:image/svg+xml,{inner}"/>"#
        ));
    }
}

#[test]
fn any_encoding_is_read() {
    let text = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>{}"#,
        picture("<text>caf\u{e9}</text>")
    );
    let wide: Vec<u8> = (std::iter::once(0xFEFF).chain(text.encode_utf16()))
        .flat_map(u16::to_le_bytes)
        .collect();
    let narrow: Vec<u8> = text.chars().map(|character| character as u8).collect();
    for data in [wide, narrow, text.replace("caf", "\u{1}caf").into_bytes()] {
        let read = check(&data, Placed::default(), &mut Room::default(), || None);
        let Checked::Mended(data, losses) = read else {
            panic!("{read:?}");
        };
        assert_eq!(losses, Losses::default());
        assert!(String::from_utf8(data).unwrap().contains("caf\u{e9}"));
    }
}

#[test]
fn many_gradients_are_mended_at_once() {
    let content: String = (0..200)
        .map(|at| {
            let matrix = format!("matrix(1 1 1 1 {at} 0)");
            let own = format!(r#"<linearGradient id="g{at}" href="{}g{at}s" spreadMethod="repeat" gradientTransform="{matrix}"/><linearGradient id="g{at}s">{STOPS}</linearGradient>"#, '#');
            own + &format!(r#"<rect width="9" height="9" fill="url(#g{at})"/>"#)
        })
        .collect();
    let text = mended_text(&content);
    assert!(!text.contains("matrix"));
    assert_eq!(
        text.matches("stop-color:#0000ff;stop-opacity:0.5").count(),
        200
    );
    draws(&content);
}

#[test]
fn what_is_referred_to_stands_as_deep_as_what_refers_to_it() {
    // Each holds 90 groups, the innermost referring to the one before.
    let chain = |count: usize, element: &str, property: &str| {
        let own: String = (0..count)
            .map(|at| {
                let before = at.checked_sub(1).map_or(String::new(), |before| {
                    format!(r#"{property}="url(#e{before})""#)
                });
                format!(
                    r#"<{element} id="e{at}" width="300" height="200" patternUnits="userSpaceOnUse">{}<rect width="300" height="200" {before}/>{}</{element}>"#,
                    r#"<g opacity=".99">"#.repeat(90),
                    "</g>".repeat(90)
                )
            })
            .collect();
        format!(
            r#"{own}<rect width="9" height="9" {property}="url(#e{})"/>"#,
            count - 1
        )
    };
    for (element, property) in [("pattern", "fill"), ("mask", "mask")] {
        assert_eq!(checked(&chain(60, element, property)), Checked::Refused);
        let fits = chain(4, element, property);
        assert_eq!(checked(&fits), Checked::Safe, "{element}");
        draws(&fits);
    }
}

#[test]
fn the_bitmap_of_a_filter_is_kept_once_for_each_size() {
    let noisy = picture(
        r#"<filter id="f"><feTurbulence baseFrequency=".7"/></filter><rect width="290" height="190" filter="url(#f)"/>"#,
    );
    let shown = |uses: usize, sizes: usize| {
        let placed = Placed {
            side: 700.0,
            uses,
            sizes,
        };
        check(noisy.as_bytes(), placed, &mut Room::default(), || None)
    };
    assert_eq!(shown(90, 1), Checked::Safe);
    assert_eq!(shown(90, 90), Checked::Refused);
}

#[test]
fn what_is_drawn_again_for_each_use_is_weighed_for_each() {
    let marks: String = (0..20_000)
        .map(|at| format!(r##"<use href="#m" x="{}" y="{}"/>"##, at % 300, at % 199))
        .collect();
    let plot = picture(&format!(
        r#"<defs><path id="m" d="M0 3C.8 3 1.6 2.7 2.1 2.1C2.7 1.6 3 .8 3 0C3-.8 2.7-1.6 2.1-2.1z"/></defs>{marks}"#
    ));
    let shown = |uses: usize| {
        let placed = Placed {
            uses,
            ..Placed::default()
        };
        check(plot.as_bytes(), placed, &mut Room::default(), || None)
    };
    assert_eq!(shown(100), Checked::Safe);
    assert_eq!(shown(2_000), Checked::Refused);
}

#[test]
fn a_picture_past_the_time_left_is_refused_before_it_is_read() {
    let rules = |selectors: &str, count: usize, elements: usize| {
        let rects = r#"<rect class="b" width="5" height="5"/>"#.repeat(elements);
        format!("<style>{}</style>{rects}", selectors.repeat(count))
    };
    let start = std::time::Instant::now();
    // Each selector between commas makes a rule.
    let commas = format!(".a .b{}{{fill:red}}", ",.a .b".repeat(100_000));
    let commas = rules(&commas, 1, 30_000);
    assert_eq!(checked(&commas), Checked::Refused);
    // A picture inside takes its time too.
    let inside = usvg_quoted(&picture(&commas));
    let nested = format!(r#"<image width="9" height="9" href="data:image/svg+xml,{inside}"/>"#);
    assert_eq!(checked(&nested), Checked::Refused);
    assert!(start.elapsed().as_secs() < 60);
    // What reading took is gone for the pictures after it.
    let mut room = Room::default();
    let slow = picture(&rules(".a .b{fill:red}", 1_000, 1_000));
    let before = room.seconds;
    check(slow.as_bytes(), Placed::default(), &mut room, || None);
    assert!(room.seconds < before - 0.05, "{}", room.seconds);
}

fn usvg_quoted(inner: &str) -> String {
    (inner.replace('%', "%25").replace('#', "%23"))
        .replace('"', "'")
        .replace('<', "%3C")
}

#[test]
fn rules_are_weighed_by_selectors_and_declarations() {
    let sheet = |selectors: usize, declaration: &str, count: usize| {
        format!(
            r#"<style>{}.a{{{}}}</style><linearGradient id="g"/><rect width="9" height="9"/>"#,
            ".a,".repeat(selectors),
            declaration.repeat(count)
        )
    };
    let start = std::time::Instant::now();
    for declaration in ["fill:url(#g);", "fill:red;"] {
        let long = sheet(50_000, declaration, 20_000);
        assert_eq!(checked(&long), Checked::Refused, "{declaration}");
    }
    assert!(start.elapsed().as_secs() < 20);
    assert_eq!(checked(&sheet(50, "fill:url(#g);", 20)), Checked::Safe);
    // A bracket in a comment hides no reference.
    let mut hidden = String::from(r#"<style>.m{/*}*/mask:url(#m0)}</style>"#);
    for at in 0..40 {
        let own = format!(r#"mask="url(#m{})""#, at + 1);
        let group = format!(r#"<g {own}><rect width="9" height="9"/></g>"#);
        hidden += &format!(r#"<mask id="m{at}">{group}{group}</mask>"#);
    }
    hidden += r#"<mask id="m40"/><rect class="m" width="9" height="9"/>"#;
    assert_eq!(checked(&hidden), Checked::Refused);
}

#[test]
fn a_gradient_is_weighed_once_for_all_it_paints() {
    let stops: String = (0..30)
        .map(|at| {
            format!(
                r##"<stop offset="{}" stop-color="#1{at:02}"/>"##,
                at as f32 / 30.0
            )
        })
        .collect();
    let gradient = format!(r#"<linearGradient id="g">{stops}</linearGradient>"#);
    let users = gradient.clone() + &r#"<rect width="3" height="3" fill="url(#g)"/>"#.repeat(60_000);
    assert_eq!(checked(&users), Checked::Safe);
    let hovered = format!(
        r#"<style>.k:hover{{fill:url(#g)}}</style>{gradient}<g><g><g>{}</g></g></g>"#,
        r#"<rect width="3" height="3"/>"#.repeat(20_000)
    );
    assert_eq!(checked(&hovered), Checked::Safe);
}

#[test]
fn a_gradient_keeps_the_stops_it_takes_from_an_unsafe_one() {
    // `c` has them from `b`, which has them from `a`.
    let content = format!(
        r##"{}<linearGradient id="b" href="#a" gradientTransform="{FLAT}"/><linearGradient id="c" href="#b" spreadMethod="pad" gradientTransform="scale(1)"/><rect width="9" height="9" fill="url(#a)"/><rect width="9" height="9" fill="url(#b)"/><rect width="9" height="9" fill="url(#c)"/>"##,
        repeating("a", FLAT)
    );
    let text = mended_text(&content);
    let tree = usvg::Tree::from_str(&text, &usvg::Options::default()).unwrap();
    let stops: Vec<usize> = (tree.root().children().iter())
        .map(|node| match node {
            Node::Path(path) => match path.fill().unwrap().paint() {
                Paint::LinearGradient(gradient) => gradient.stops().len(),
                _ => 1,
            },
            _ => 0,
        })
        .collect();
    assert_eq!(stops, [1, 1, 2], "{text}");
    draws(&content);
}

#[test]
fn a_cut_leaves_the_rest_as_it_was() {
    let png = {
        let mut data = Vec::new();
        let gray = image::GrayImage::new(4, 4);
        let mut file = std::io::Cursor::new(&mut data);
        gray.write_to(&mut file, image::ImageFormat::Png).unwrap();
        (data.iter())
            .map(|byte| format!("%{byte:02x}"))
            .collect::<String>()
    };
    // The reader heeds the first link alone.
    let two = format!(
        r#"<g xmlns:x="http://www.w3.org/1999/xlink"><image width="9" height="9" x:href="data:image/png,{png}" href="b.png"/></g>"#
    );
    assert_eq!(checked(&two), Checked::Safe);
    draws(&two);
    // Nor does the second child become the first.
    let content = format!(
        r#"{two}<image width="9" height="9" href="b.png"/><rect id="r" width="9" height="9"/>"#
    );
    let text = mended_text(&content);
    assert!(text.contains(&png));
    let document = roxmltree::Document::parse(&text).unwrap();
    let rect = document
        .descendants()
        .find(|node| node.has_tag_name((SVG_NAMESPACE, "rect")));
    assert_eq!(rect.unwrap().prev_siblings().count(), 3);
}

#[test]
fn a_photograph_of_sixteen_bits_is_weighed_as_it_is_read() {
    let png = |side: u32, depth: png::BitDepth| {
        let mut data = Vec::new();
        let mut encoder = png::Encoder::new(&mut data, side, side);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(depth);
        let bytes = if depth == png::BitDepth::Sixteen {
            8
        } else {
            4
        };
        let length = side as usize * side as usize * bytes;
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&vec![7; length]).unwrap();
        writer.finish().unwrap();
        data
    };
    let weight = |depth| bytes_of_png(&png(100, depth)).unwrap();
    assert!((10_000..20_000).contains(&weight(png::BitDepth::Eight)));
    assert!((80_000..90_000).contains(&weight(png::BitDepth::Sixteen)));
    assert_eq!(bytes_of_png(b"\x89PNG"), None);
    // Both hold all their channels, twice, while they are packed.
    assert_eq!(unpacked_png(&png(100, png::BitDepth::Eight)), 80_000);
    assert_eq!(unpacked_png(&png(100, png::BitDepth::Sixteen)), 160_000);
}

#[test]
fn photographs_unpacked_at_one_time_have_a_limit() {
    let admitted = |bytes: usize, count: usize| {
        let mut unpacked = Unpacked::default();
        (0..count).take_while(|_| unpacked.admits(bytes)).count()
    };
    // Twelve thousand pixels a side with transparency, and a camera's.
    assert_eq!(admitted(12_200 * 12_200 * 8, 4), 2);
    assert_eq!(admitted(6000 * 4000 * 6, 500), 500);
    // Small ones between them take no room from the large.
    let mut unpacked = Unpacked::default();
    assert!((0..100).all(|_| unpacked.admits(1000)));
    assert!(unpacked.admits(2_000_000_000));
    assert!(!unpacked.admits(500_000_000));
    assert!(!unpacked.admits(usize::MAX));
}
