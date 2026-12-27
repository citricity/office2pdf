//! What a picture takes from its `<p:style>`, and what stands in for a
//! picture the file does not hold.

use std::fmt::Write;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::super::xml_util::get_attr_i64;
use super::theme::{
    ColorMapData, ParsedColor, ThemeData, parse_color_from_empty, parse_color_from_start,
};

/// A place in one of the theme's style lists, and the colour it is given.
#[derive(Debug, Clone, Default)]
pub(super) struct StyleReference {
    pub(super) index: usize,
    pub(super) color: Option<ParsedColor>,
}

/// The references of a `<p:style>`; an index of 0 asks for nothing.
#[derive(Debug, Clone, Default)]
pub(super) struct PictureStyle {
    pub(super) line: StyleReference,
    pub(super) fill: StyleReference,
    pub(super) effect: StyleReference,
}

/// Read the `<p:style>` whose start was just read, to its end.
pub(super) fn read_picture_style(
    reader: &mut Reader<&[u8]>,
    theme: &ThemeData,
    color_map: &ColorMapData,
) -> PictureStyle {
    let mut style = PictureStyle::default();
    // The last is the font's, which no picture uses.
    let mut unused = StyleReference::default();
    let mut open: Option<Vec<u8>> = None;
    let index = |element: &BytesStart<'_>| {
        get_attr_i64(element, b"idx")
            .and_then(|index| usize::try_from(index).ok())
            .unwrap_or(0)
    };
    while let Ok(event) = reader.read_event() {
        let slot = match open.as_deref() {
            Some(b"lnRef") => &mut style.line,
            Some(b"fillRef") => &mut style.fill,
            Some(b"effectRef") => &mut style.effect,
            _ => &mut unused,
        };
        match event {
            Event::Start(ref element) if open.is_some() => {
                slot.color = Some(parse_color_from_start(reader, element, theme, color_map));
            }
            Event::Empty(ref element) if open.is_some() => {
                slot.color = Some(parse_color_from_empty(element, theme, color_map));
            }
            Event::Start(ref element) | Event::Empty(ref element) => {
                let index: usize = index(element);
                match element.local_name().as_ref() {
                    b"lnRef" => style.line.index = index,
                    b"fillRef" => style.fill.index = index,
                    b"effectRef" => style.effect.index = index,
                    _ => {}
                }
                if matches!(event, Event::Start(_)) {
                    open = Some(element.local_name().as_ref().to_vec());
                }
            }
            Event::End(ref element) => {
                if element.local_name().as_ref() == b"style" {
                    break;
                }
                open = None;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    style
}

/// The box PowerPoint shows for a picture it lacks, as an SVG a point to the
/// unit: white, with a line of one device pixel just inside its edge, the
/// corner of a picture with a red cross, and a line of text of 1.2 points.
/// Nobody can read that, so its words are only bars as grey as they look.
pub(super) fn blank_picture(width: f64, height: f64) -> Vec<u8> {
    /// Where each word starts and how long it is.
    const WORDS: [(f64, f64); 5] = [
        (0.0, 2.03),
        (2.49, 3.67),
        (6.59, 2.58),
        (9.58, 1.25),
        (11.28, 5.38),
    ];
    const MARGIN: f64 = 0.84;
    const TEXT_LEFT: f64 = 3.44;
    const LINE_HEIGHT: f64 = 1.45;
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><path fill="#fff" d="M0 0H{width}V{height}H0Z"/>"##
    );
    if width > TEXT_LEFT && height > 2.0 * MARGIN + 1.92 {
        svg.push_str(concat!(
            r##"<path fill="#808080" d="M.84 .84h1.68v.384h-1.26v1.536h-.42Z"/>"##,
            r##"<path fill="#f00" d="M1.68 1.608h.42v.384h-.42Z"/>"##,
            r##"<path fill="#fcc" d="M1.26 1.992h.42v.384h-.42Z"/>"##,
        ));
        let (mut line, mut line_start) = (0.0, 0.0);
        for (start, length) in WORDS {
            if TEXT_LEFT + start + length - line_start > width - MARGIN && start > line_start {
                line += 1.0;
                line_start = start;
            }
            let (left, top) = (TEXT_LEFT + start - line_start, 1.27 + line * LINE_HEIGHT);
            if left + length > width - MARGIN || top + 0.75 > height - MARGIN {
                break;
            }
            let _ = write!(
                svg,
                r##"<path fill="#8c8c8c" d="M{left:.2} {top:.2}h{length}v.75h-{length}Z"/>"##
            );
        }
    }
    let _ = write!(
        svg,
        r##"<path fill="none" stroke="#000" stroke-width=".14" d="M.06 .06H{:.3}V{:.3}H.06Z"/></svg>"##,
        width - 0.06,
        height - 0.06
    );
    svg.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_picture_breaks_its_words_and_drops_those_without_room() {
        let words = |width: f64, height: f64| {
            let svg = String::from_utf8(blank_picture(width, height)).unwrap();
            svg.matches("#8c8c8c").count()
        };
        assert_eq!(words(300.0, 200.0), 5);
        assert_eq!(words(20.0, 20.0), 5);
        assert_eq!(words(20.0, 4.0), 4);
        assert_eq!(words(2.0, 2.0), 0);
    }

    #[test]
    fn a_style_names_its_references() {
        let xml = r#"<a:lnRef idx="2"><a:srgbClr val="FF0000"/></a:lnRef><a:fillRef idx="1"><a:srgbClr val="00FF00"><a:shade val="50000"/></a:srgbClr></a:fillRef><a:effectRef idx="0"/><a:fontRef idx="minor"><a:srgbClr val="0000FF"/></a:fontRef></p:style><p:next/>"#;
        let mut reader = Reader::from_str(xml);
        reader.config_mut().check_end_names = false;
        let style =
            read_picture_style(&mut reader, &ThemeData::default(), &ColorMapData::default());
        let color = |reference: &StyleReference| {
            let color = reference.color.as_ref()?.color?;
            Some((color.r, color.g, color.b))
        };
        assert_eq!((style.line.index, style.fill.index), (2, 1));
        assert_eq!(color(&style.line), Some((255, 0, 0)));
        assert!(color(&style.fill).is_some_and(|(r, g, _)| r == 0 && g > 0));
        assert_eq!((style.effect.index, color(&style.effect)), (0, None));
        assert!(matches!(reader.read_event(), Ok(Event::Empty(_))));
    }
}
