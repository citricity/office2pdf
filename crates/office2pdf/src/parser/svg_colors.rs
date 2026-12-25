//! The colours an SVG picture paints in, changed as a blip's effects ask.

use super::drawingml::ImageColorChange;
use crate::ir::Color;

/// Attributes and style properties that hold a colour.
const PAINTS: [&str; 6] = [
    "fill",
    "stroke",
    "stop-color",
    "flood-color",
    "lighting-color",
    "color",
];

/// Give every colour a picture paints in the one `change` turns it into, in
/// attributes and in styles; none leaves the area unpainted. Words, comments
/// and the bitmaps inside it stay as they are.
pub(crate) fn map_colors(svg: &[u8], change: impl Fn(Color) -> Option<Color>) -> Option<Vec<u8>> {
    let text: &str = std::str::from_utf8(svg).ok()?;
    let bytes: &[u8] = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut copied, mut at) = (0_usize, 0_usize);
    let (mut in_tag, mut in_style) = (false, false);
    let mut quote: Option<u8> = None;
    let mut is_root_done: bool = false;
    while let Some(&byte) = bytes.get(at) {
        let rest: &[u8] = &bytes[at..];
        at += 1;
        if !in_tag && byte == b'<' {
            if rest.starts_with(b"<!--") {
                at = text[at..].find("-->").map_or(text.len(), |end| at + end);
                continue;
            }
            in_tag = !rest.starts_with(b"<![CDATA[");
            if rest.starts_with(b"<style") {
                in_style = true;
            } else if rest.starts_with(b"</style") {
                in_style = false;
            }
            if !is_root_done && rest.starts_with(b"<svg") {
                is_root_done = true;
                // What states no colour is black.
                let black = Color::black();
                let tag = &text[at..text[at..].find('>').map_or(text.len(), |end| at + end)];
                let instead = change(black);
                if instead != Some(black) && !(tag.contains("fill=") || tag.contains("fill:")) {
                    let end: usize = at + "svg".len();
                    out.push_str(&text[copied..end]);
                    out.push_str(&format!(" fill=\"{}\"", written(instead)));
                    copied = end;
                }
            }
            continue;
        }
        let states_value: bool = match (in_tag, quote) {
            (true, None) => byte == b'=',
            (true, Some(_)) => byte == b':',
            (false, _) => in_style && byte == b':',
        };
        if in_tag {
            match quote {
                Some(open) if byte == open => quote = None,
                None if matches!(byte, b'"' | b'\'') => quote = Some(byte),
                None if byte == b'>' => {
                    in_tag = false;
                    in_style &= bytes.get(at.wrapping_sub(2)) != Some(&b'/');
                }
                _ => {}
            }
        }
        if !states_value {
            continue;
        }
        let Some(property) = name_before(&bytes[..at - 1]) else {
            continue;
        };
        let start: usize = at
            + (bytes[at..].iter())
                .take_while(|byte| {
                    byte.is_ascii_whitespace()
                        || (in_tag && quote.is_none() && matches!(byte, b'"' | b'\''))
                })
                .count();
        let Some((color, length)) = color_at(&text[start..]) else {
            continue;
        };
        let instead: Option<Color> = change(color);
        if instead == Some(color) || instead.is_none() && !matches!(property, "fill" | "stroke") {
            continue;
        }
        out.push_str(&text[copied..start]);
        out.push_str(&written(instead));
        copied = start + length;
    }
    out.push_str(&text[copied..]);
    Some(out.into_bytes())
}

/// Apply a blip's `<a:clrChange>`: what paints in one colour paints in the
/// other, or not at all.
pub(crate) fn change_color(svg: &[u8], change: ImageColorChange) -> Option<Vec<u8>> {
    let to: Option<Color> = (change.to_alpha > 0).then_some(change.to);
    map_colors(svg, |color| {
        if color == change.from {
            to
        } else {
            Some(color)
        }
    })
}

/// The picture seen through, as `<a:alphaModFix>` asks.
pub(crate) fn with_opacity(svg: &[u8], opacity: f64) -> Option<Vec<u8>> {
    let text: &str = std::str::from_utf8(svg).ok()?;
    let root: usize = text.find("<svg")?;
    let mut quote: Option<char> = None;
    let open_end: usize =
        root + text[root..].find(|character: char| {
            match quote {
                Some(open) if character == open => quote = None,
                None if matches!(character, '"' | '\'') => quote = Some(character),
                _ => {}
            }
            quote.is_none() && character == '>'
        })? + 1;
    let close: usize = text.rfind("</svg>").filter(|close| *close >= open_end)?;
    let (head, body, tail) = (&text[..open_end], &text[open_end..close], &text[close..]);
    let opacity: f64 = opacity.clamp(0.0, 1.0);
    Some(format!("{head}<g opacity=\"{opacity}\">{body}</g>{tail}").into_bytes())
}

fn written(color: Option<Color>) -> String {
    color.map_or_else(
        || "none".to_string(),
        |color| format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b),
    )
}

/// The paint a text ends with the name of, before its `=` or `:`.
fn name_before(before: &[u8]) -> Option<&'static str> {
    let before: &[u8] = before.trim_ascii_end();
    PAINTS.into_iter().find(|paint| {
        before.strip_suffix(paint.as_bytes()).is_some_and(|rest| {
            !(rest.last())
                .is_some_and(|byte| byte.is_ascii_alphanumeric() || b"-_:.".contains(byte))
        })
    })
}

/// The opaque colour a text begins with, and how long it is written.
fn color_at(text: &str) -> Option<(Color, usize)> {
    if let Some(digits) = text.strip_prefix('#') {
        let digits: &str = &digits[..digits.bytes().take_while(u8::is_ascii_hexdigit).count()];
        let value = u32::from_str_radix(digits, 16).ok()?;
        let [_, r, g, b] = value.to_be_bytes();
        let color = match digits.len() {
            6 => Color::new(r, g, b),
            3 => Color::new((g & 15) * 17, (b >> 4) * 17, (b & 15) * 17),
            _ => return None,
        };
        return Some((color, digits.len() + 1));
    }
    if let Some(inner) = text.strip_prefix("rgb(") {
        let end: usize = inner.bytes().take(64).position(|byte| byte == b')')?;
        let mut channels = (inner.get(..end)?.split([',', ' ']))
            .filter(|part| !part.is_empty())
            .map(|part| {
                let (number, scale) = match part.strip_suffix('%') {
                    Some(number) => (number, 2.55),
                    None => (part, 1.0),
                };
                let number: f64 = number.parse().ok()?;
                Some((number * scale).round().clamp(0.0, 255.0) as u8)
            });
        let color = Color::new(channels.next()??, channels.next()??, channels.next()??);
        return (channels.next().is_none()).then_some((color, "rgb(".len() + end + 1));
    }
    let length: usize = text.bytes().take_while(u8::is_ascii_alphabetic).count();
    if length > 32 {
        return None;
    }
    let color = super::drawingml::preset_color(&text[..length].to_ascii_lowercase())?;
    Some((color, length))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swapped(svg: &str) -> String {
        let out = map_colors(svg.as_bytes(), |color| {
            Some(Color::new(color.b, color.g, color.r))
        });
        String::from_utf8(out.unwrap()).unwrap()
    }

    #[test]
    fn every_way_to_state_a_colour_is_read() {
        for (paint, expected) in [
            (r##"fill="#ff0000""##, r##"fill="#0000ff""##),
            (r##"fill = '#F00'"##, r##"fill = '#0000ff'"##),
            (r#"stroke="red""#, r##"stroke="#0000ff""##),
            (r#"fill="rgb(255, 0, 10%)""#, r##"fill="#1a00ff""##),
            (
                r##"style="fill:#ff0000;stroke : blue""##,
                r##"style="fill:#0000ff;stroke : #ff0000""##,
            ),
        ] {
            assert_eq!(
                swapped(&format!("<a {paint}/>")),
                format!("<a {expected}/>")
            );
        }
        assert_eq!(
            swapped("<style><![CDATA[.a>b{fill:red}]]></style><style/>fill:red"),
            "<style><![CDATA[.a>b{fill:#0000ff}]]></style><style/>fill:red"
        );
    }

    #[test]
    fn what_is_no_colour_stays() {
        for same in [
            r##"<a fill="none" b="#ff0000" xfill="red" fill="url(#red)" stroke="currentColor"/>"##,
            r##"<text>fill="red" stroke: blue</text><!-- <a fill="red"/> -->"##,
            r##"<a fill="#é" stroke="#ff000080" fill="rgba(255,0,0,.5)" fill="rgb(1,2" fill="##,
            "<a fill=",
            "<a style='fill:",
            "",
        ] {
            assert_eq!(swapped(same), same);
        }
    }

    #[test]
    fn what_states_no_colour_is_black() {
        let white = |svg: &str| {
            let out = map_colors(svg.as_bytes(), |_| Some(Color::white())).unwrap();
            String::from_utf8(out).unwrap()
        };
        assert_eq!(
            white("<svg><a/><svg/></svg>"),
            "<svg fill=\"#ffffff\"><a/><svg/></svg>"
        );
        assert_eq!(white("<svg fill='none'/>"), "<svg fill='none'/>");
    }

    #[test]
    fn a_colour_may_be_taken_out() {
        let change = ImageColorChange {
            from: Color::new(255, 0, 0),
            to: Color::white(),
            to_alpha: 0,
        };
        let svg = r##"<a fill="#FF0000" stroke="blue"/><stop stop-color="red"/>"##;
        assert_eq!(
            String::from_utf8(change_color(svg.as_bytes(), change).unwrap()).unwrap(),
            r##"<a fill="none" stroke="blue"/><stop stop-color="red"/>"##
        );
    }

    #[test]
    fn a_picture_is_seen_through() {
        let seen = |svg: &str| {
            with_opacity(svg.as_bytes(), 0.5).map(|out| String::from_utf8(out).unwrap())
        };
        assert_eq!(
            seen("<?xml?><svg a='>'><b/></svg>").unwrap(),
            "<?xml?><svg a='>'><g opacity=\"0.5\"><b/></g></svg>"
        );
        assert_eq!(seen("<svg/>"), None);
        assert_eq!(seen("</svg><svg>"), None);
    }
}
