use super::*;

const NS: &str = r#"xmlns="http://www.w3.org/2000/svg""#;

fn mapped(svg: &str, change: impl Fn(Color) -> Option<Color>) -> String {
    String::from_utf8(map_colors(svg.as_bytes(), change).unwrap()).unwrap()
}

fn swapped(svg: &str) -> String {
    mapped(svg, |color| Some(Color::new(color.b, color.g, color.r)))
}

fn whitened(content: &str) -> String {
    mapped(&format!("<svg {NS}>{content}</svg>"), |_| {
        Some(Color::white())
    })
}

/// How a picture of 100 by 50 is drawn, at (25, 25) and (75, 25).
fn seen(svg: &[u8]) -> [[u8; 4]; 2] {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).unwrap();
    let mut pixels = tiny_skia::Pixmap::new(100, 50).unwrap();
    resvg::render(&tree, usvg::Transform::default(), &mut pixels.as_mut());
    [25, 75].map(|x| {
        let color = pixels.pixel(x, 25).unwrap().demultiply();
        [color.red(), color.green(), color.blue(), color.alpha()]
    })
}

const NOTHING: [u8; 4] = [0; 4];
const WHITE: [u8; 4] = [255; 4];

#[test]
fn every_way_to_state_a_colour_is_read() {
    for (paint, expected) in [
        (r##"fill="#ff0000""##, r##"fill="#0000ff""##),
        (r##"fill = '#F00'"##, r##"fill = '#0000ff'"##),
        (r#"stroke="Red""#, r##"stroke="#0000ff""##),
        (r#"fill="rgb(255, 0, 10%)""#, r##"fill="#1a00ff""##),
        (
            r#"fill="rgba(255,0,0,.5)""#,
            r#"fill="rgba(0, 0, 255, 0.5)""#,
        ),
        (r##"fill="#ff000033""##, r#"fill="rgba(0, 0, 255, 0.2)""#),
        (r##"fill="#f003""##, r#"fill="rgba(0, 0, 255, 0.2)""#),
        (r#"fill="hsl(0, 100%, 50%)""#, r##"fill="#0000ff""##),
        (
            r#"fill="hsla(240deg 100% 25% / 1)""#,
            r#"fill="rgba(128, 0, 0, 1)""#,
        ),
        (r##"fill="url(#g) red""##, r##"fill="url(#g) #0000ff""##),
        (
            r##"style="fill:#ff0000!important;stroke : blue""##,
            r##"style="fill:#0000ff!important;stroke : #ff0000""##,
        ),
    ] {
        assert_eq!(
            swapped(&format!("<svg {NS}><a {paint}/></svg>")),
            format!("<svg {NS}><a {expected}/></svg>")
        );
    }
    assert_eq!(
        swapped("<svg><style><![CDATA[.a>b{fill:red}]]></style><style/>fill:red</svg>"),
        "<svg><style>.a&gt;b{fill:#0000ff}</style><style/>fill:red</svg>"
    );
}

#[test]
fn what_is_no_colour_stays() {
    for same in [
        r##"<svg><a fill="none" b="#ff0000" xfill="red" stroke="currentColor"/></svg>"##,
        r##"<svg><a fill="url(#red)"/><text>fill="red" stroke: blue</text></svg>"##,
        r##"<!-- <svg fill="red"> --><svg><!-- <a fill="red"/> --></svg><!-- </svg> -->"##,
        r##"<svg><a fill="#é" stroke="rgb(1,2" color="hsl()"/></svg>"##,
        r##"<svg><a stroke="rgb(1e999,0,NaN)" fill="url("/></svg>"##,
    ] {
        assert_eq!(swapped(same), same);
    }
    for broken in ["", "<svg", "<svg><a fill=", "<svg></a>", "<b/>"] {
        assert_eq!(map_colors(broken.as_bytes(), Some), None);
        assert_eq!(with_opacity(broken.as_bytes(), 0.5), None);
    }
}

#[test]
fn what_states_no_colour_is_black() {
    let content = r#"<stop offset="0"/><stop style="stop-color:red"/><feFlood/><svg/>"#;
    let expected = format!(
        r##"<svg color="#ffffff" fill="#ffffff" {NS}><stop stop-color="#ffffff" offset="0"/><stop style="stop-color:#ffffff"/><feFlood flood-color="#ffffff"/><svg/></svg>"##
    )
    .replace(
        r##"color="#ffffff" fill="#ffffff""##,
        r##"fill="#ffffff" color="#ffffff""##,
    );
    assert_eq!(whitened(content), expected);
    // Blanks around the `=` hide nothing.
    let stated = r##"<svg fill = "none" color='#ffffff'/>"##;
    assert_eq!(mapped(stated, |_| Some(Color::white())), stated);
    let current = format!(
        r#"<svg {NS} viewBox="0 0 100 50"><rect width="100" height="50" fill="currentColor"/></svg>"#
    );
    let white = mapped(&current, |_| Some(Color::white()));
    assert_eq!(seen(white.as_bytes()), [WHITE; 2]);
}

#[test]
fn a_root_with_a_prefix_or_a_comment_before_it_is_read() {
    let red = r#"rect width="100" height="50" fill="red"/>"#;
    for svg in [
        format!(
            r#"<s:svg xmlns:s="http://www.w3.org/2000/svg" viewBox="0 0 100 50"><s:{red}</s:svg>"#
        ),
        format!(
            r#"<!-- <svg> old --><svg a=">" {NS} viewBox="0 0 100 50"><{red}</svg ><!-- </svg> -->"#
        ),
        format!(r#"<?xml version="1.0"?><svg {NS} width="100" height="50"><{red}</svg>"#),
    ] {
        let white = mapped(&svg, |_| Some(Color::white()));
        assert_eq!(seen(white.as_bytes()), [WHITE; 2], "{svg}");
        let thin = with_opacity(svg.as_bytes(), 0.5).unwrap();
        assert_eq!(seen(&thin), [[255, 0, 0, 128]; 2], "{svg}");
    }
    assert_eq!(with_opacity(b"<svg/>", 0.5), None);
}

#[test]
fn a_mask_hides_what_it_hid() {
    // The left half is hidden by black, stated or not, and by class.
    let shape = r#"<rect width="100" height="50" fill="red" mask="url(#m)"/>"#;
    let all = r#"<rect width="100" height="50" fill="white"/>"#;
    let half = r#"width="50" height="50""#;
    for content in [
        format!(r#"<mask id="m">{all}<rect {half}/></mask>{shape}"#),
        format!(r##"<mask id="m">{all}<rect {half} fill="#000"/></mask>{shape}"##),
        format!(r#"<g fill="black"><mask id="m">{all}<rect {half}/></mask></g>{shape}"#),
        format!(r#"<mask id="m">{all}<rect {half} fill="currentColor"/></mask>{shape}"#),
        format!(
            r##"<defs><rect id="r" {half} fill="black"/></defs><mask id="m">{all}<use href="#r"/></mask>{shape}"##
        ),
        format!(
            r##"<linearGradient id="g"><stop offset="1"/></linearGradient><mask id="m">{all}<rect {half} fill="url(#g)"/></mask>{shape}"##
        ),
        format!(
            r#"<style>.a,.b{{fill:black}}rect:first-child{{fill:white}}</style><mask id="m">{all}<rect {half} class="a"/></mask>{shape}"#
        ),
        format!(
            r##"<filter id="f"><feFlood flood-color="#000"/></filter><mask id="m">{all}<rect {half} filter="url(#f)"/></mask>{shape}"##
        ),
    ] {
        let svg = format!(r#"<svg {NS} viewBox="0 0 100 50">{content}</svg>"#);
        assert_eq!(seen(svg.as_bytes())[0], NOTHING, "{content}");
        let white = mapped(&svg, |_| Some(Color::white()));
        assert_eq!(seen(white.as_bytes()), [NOTHING, WHITE], "{white}");
    }
    // Nor does darkening hide what a white mask shows.
    let svg = format!(
        r#"<svg {NS} viewBox="0 0 100 50"><mask id="m" fill="white"><rect width="100" height="50"/></mask>{shape}</svg>"#
    );
    let black = mapped(&svg, |_| Some(Color::black()));
    assert_eq!(seen(black.as_bytes()), [[0, 0, 0, 255]; 2]);
}

#[test]
fn a_picture_whose_masks_cannot_be_followed_stays() {
    let mask = r#"<mask id="m"><rect width="9" height="9"/></mask>"#;
    for content in [
        format!(r#"<style>.a{{fill:white}}</style><g class="a">{mask}</g>"#),
        format!(r#"<style>g.a b,svg *{{color:white}}</style><g>{mask}</g>"#),
        r#"<filter id="f"><feColorMatrix type="luminanceToAlpha"/></filter>"#.to_string(),
        r#"<filter id="f"><feColorMatrix values="1 0 0 0 0 0 1 0 0 0 0 0 1 0 0 .2 0 0 0 0"/></filter>"#
            .to_string(),
    ] {
        let svg = format!("<svg {NS}>{content}</svg>");
        assert_eq!(map_colors(svg.as_bytes(), |_| Some(Color::white())), None);
    }
    // The shadow a drawing program makes looks at the opacity alone.
    let shadow = r#"<filter id="f"><feColorMatrix values="0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0"/></filter>"#;
    assert!(whitened(shadow).contains("127 0"));
    // Masks in masks in masks, each referring to the next.
    let many: String = (0..20_000)
        .map(|at| format!(r##"<mask id="m{at}"><use href="#m{}"/></mask>"##, at + 1))
        .collect();
    assert!(whitened(&many).contains("m19999"));
    // Long lists of rules, asked at each of many masks, take too long.
    let sheet = format!("<style>{}b{{fill:red}}</style>", "a,".repeat(100_000));
    let started = std::time::Instant::now();
    let svg = format!("<svg {NS}>{sheet}{many}</svg>");
    assert_eq!(map_colors(svg.as_bytes(), |_| Some(Color::white())), None);
    assert!(started.elapsed().as_secs() < 30);
}

#[test]
fn a_colour_may_be_taken_out() {
    let change = ImageColorChange {
        from: Color::new(255, 0, 0),
        to: Color::white(),
        to_alpha: 0,
    };
    let svg = r##"<svg><a fill="#FF0000" stroke="blue"/><stop stop-color="red"/></svg>"##;
    assert_eq!(
        String::from_utf8(change_color(svg.as_bytes(), change).unwrap()).unwrap(),
        r##"<svg><a fill="none" stroke="blue"/><stop stop-color="red"/></svg>"##
    );
}

#[test]
fn a_picture_without_a_box_has_its_size() {
    let sized = |root: &str| SvgText::parse(root).unwrap().view_box();
    assert_eq!(
        sized("<svg width='72pt' height='1in'/>"),
        Some([0.0, 0.0, 96.0, 96.0])
    );
    assert_eq!(
        sized("<svg viewBox=' 1,2 3 4 '/>"),
        Some([1.0, 2.0, 3.0, 4.0])
    );
    for none in [
        "<svg/>",
        "<svg width='100%' height='9'/>",
        "<svg viewBox='0 0 0 9'/>",
        "<svg viewBox='0 0 NaN 9'/>",
        "<svg width='é' height='9'/>",
    ] {
        assert_eq!(sized(none), None);
    }
}
