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
            r##"style="fill:#ff0000;stroke : blue""##,
            r##"style="fill:#0000ff;stroke :#ff0000""##,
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
    ] {
        assert_eq!(swapped(same), same);
    }
    for broken in [
        "",
        "<svg><a stroke='rgb(1e999,0,NaN)'/></svg>",
        "<svg><a fill='#é'/></svg>",
        "<svg",
        "<svg><a fill=",
        "<svg></a>",
        "<b/>",
    ] {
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
fn a_picture_whose_colours_may_show_or_hide_stays() {
    let deep = "data:image/svg+xml,%3Csvg/%3E";
    for content in [
        r#"<mask id="m"><rect width="9" height="9"/></mask>"#.to_string(),
        r#"<g mask="url(#m)"/>"#.to_string(),
        r#"<g style="mask:url(#m)"/>"#.to_string(),
        "<style>.a{mask:url(#m)}</style>".to_string(),
        r#"<g style="mix-blend-mode:multiply"/>"#.to_string(),
        r##"<filter id="f"><feImage href="#a"/></filter>"##.to_string(),
        format!(r#"<image href="{deep}"/>"#),
        r#"<filter id="f"><feColorMatrix type="luminanceToAlpha"/></filter>"#.to_string(),
        r#"<filter id="f"><feColorMatrix values="1 0 0 0 0 0 1 0 0 0 0 0 1 0 0 .33.33.33 0 0"/></filter>"#
            .to_string(),
        // What cannot be told for certain.
        r#"<g fill="inherit"/>"#.to_string(),
        r#"<g fill="rgb(1,2"/>"#.to_string(),
        r#"<g style="fill:red!important"/>"#.to_string(),
        r#"<style>g[class="a b"]{fill:red}</style>"#.to_string(),
    ] {
        let svg = format!(r#"<svg {NS}><a fill="red"/>{content}</svg>"#);
        assert_eq!(map_colors(svg.as_bytes(), |_| Some(Color::white())), None, "{content}");
    }
    // The shadow a drawing program makes looks at the opacity alone, and a
    // clip path at the outline.
    let same = r#"<filter id="f"><feColorMatrix values="0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0"/></filter><clipPath id="c"><path d="M0 0" fill="none"/></clipPath>"#;
    assert!(whitened(same).contains(same));
}

/// A sheet that tells elements apart by where they stand still does.
#[test]
fn a_picture_seen_through_keeps_its_sheets() {
    for (sheet, second) in [
        ("svg>rect", ""),
        ("svg>rect:first-child", r#"<rect fill="none"/>"#),
    ] {
        let svg = format!(
            r#"<!-- a --><svg {NS} x="9" width="100px" viewBox="0 0 200 100"><rect width="200" height="100" fill="blue"/>{second}<style>{sheet}{{fill:red}}svg{{opacity:1}}</style></svg>"#
        );
        let thin = with_opacity(svg.as_bytes(), 0.5).unwrap();
        // The height is that of the box; the drawing lies in the middle.
        let tree = resvg::usvg::Tree::from_data(&thin, &resvg::usvg::Options::default()).unwrap();
        assert_eq!((tree.size().width(), tree.size().height()), (100.0, 100.0));
        assert_eq!(
            seen(
                &svg.replace("width=\"100px\"", "width=\"100px\" height=\"50\"")
                    .into_bytes()
            ),
            [[255, 0, 0, 255]; 2]
        );
        let half = svg.replace("width=\"100px\"", "width=\"100px\" height=\"50\"");
        assert_eq!(
            seen(&with_opacity(half.as_bytes(), 0.5).unwrap()),
            [[255, 0, 0, 128]; 2]
        );
    }
}

#[test]
fn a_colour_may_be_taken_out() {
    let red = Color::new(255, 0, 0);
    let svg = r##"<svg fill="none"><a fill="#FF0000" stroke="blue" color="red"/><stop stop-color="red"/></svg>"##;
    assert_eq!(
        mapped(svg, |color| (color != red).then_some(color)),
        r##"<svg fill="none"><a fill="none" stroke="blue" color="rgba(0, 0, 0, 0)"/><stop stop-color="red"/></svg>"##
    );
}

#[test]
fn a_picture_without_a_box_has_its_size() {
    let sized = |root: &str| SvgText::parse(root).unwrap().size();
    assert_eq!(
        sized("<svg width='72pt' height='1in'/>"),
        Some((96.0, 96.0))
    );
    assert_eq!(sized("<svg viewBox=' 1,2 3 4 '/>"), Some((3.0, 4.0)));
    assert_eq!(
        sized("<svg viewBox='0 0 3 4' width='100%' height='8'/>"),
        Some((3.0, 8.0))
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

#[test]
fn words_in_a_picture_are_found() {
    for (content, holds) in [
        ("<rect/>", false),
        (r#"<image href="data:image/png;base64,AA"/>"#, false),
        ("<g><text>a</text></g>", true),
        (r#"<image href="data:image/svg+xml,a"/>"#, true),
        ("<broken", true),
    ] {
        let svg = format!("<svg {NS}>{content}</svg>");
        assert_eq!(may_hold_text(svg.as_bytes()), holds, "{content}");
    }
}
