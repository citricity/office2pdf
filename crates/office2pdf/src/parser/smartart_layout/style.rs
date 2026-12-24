//! Colours and theme style references for generated shapes: a style label
//! names an entry in the diagram's colour and quick-style parts.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::dom::Element;

/// The parts a style label is looked up in, with their own markup.
pub(super) struct Styles<'a> {
    pub(super) colors: Option<(&'a Element, &'a str)>,
    pub(super) quick_style: Option<(&'a Element, &'a str)>,
    /// Theme colours by scheme name, as red, green and blue in 0-255.
    pub(super) theme: HashMap<String, [u8; 3]>,
}

fn label<'a>(part: Option<(&'a Element, &'a str)>, name: &str) -> Option<(&'a Element, &'a str)> {
    let (root, source) = part?;
    root.children_named("styleLbl")
        .find(|element| element.attr("name") == Some(name))
        .map(|element| (element, source))
}

impl Styles<'_> {
    /// The colour a list gives to the `index`th of `count` shapes that share
    /// a label, as markup.
    pub(super) fn color(
        &self,
        name: &str,
        list: &str,
        index: usize,
        count: usize,
    ) -> Option<String> {
        let (entry, source) = label(self.colors, name)?;
        let list = entry.child(list)?;
        let colors = &list.children;
        let length = colors.len();
        if length == 0 {
            return None;
        }
        let method = list.attr("meth").unwrap_or("span");
        if length == 1 || method == "repeat" {
            return Some(colors[index % length].raw(source).to_string());
        }
        // A span runs through the list once; a cycle goes there and back.
        let share = if method == "cycle" {
            let half = count as f64 / 2.0;
            let at = index as f64;
            if half <= 0.0 {
                0.0
            } else if at <= half {
                at / half
            } else {
                (count as f64 - at) / half
            }
        } else if count > 1 {
            index as f64 / (count - 1) as f64
        } else {
            0.0
        };
        let along = share.clamp(0.0, 1.0) * (length - 1) as f64;
        let from = (along.floor() as usize).min(length - 2);
        let mix = along - from as f64;
        let (first, second) = (&colors[from], &colors[from + 1]);
        let (Some(start), Some(end)) = (self.hsl(first), self.hsl(second)) else {
            let nearest = if mix < 0.5 { first } else { second };
            return Some(nearest.raw(source).to_string());
        };
        let offset = |part: usize| (end[part] - start[part]) * mix;
        let mut out = String::new();
        let _ = write!(
            out,
            "<a:{0} val=\"{1}\">",
            first.name,
            quick_xml::escape::escape(first.attr("val")?)
        );
        for adjustment in &first.children {
            out.push_str(adjustment.raw(source));
        }
        let _ = write!(
            out,
            "<a:hueOff val=\"{}\"/><a:satOff val=\"{}\"/><a:lumOff val=\"{}\"/></a:{}>",
            (offset(0) * 60_000.0).round() as i64,
            (offset(1) * 100_000.0).round() as i64,
            (offset(2) * 100_000.0).round() as i64,
            first.name
        );
        Some(out)
    }

    /// Hue in degrees, saturation and luminance of a plain colour.
    fn hsl(&self, color: &Element) -> Option<[f64; 3]> {
        let value = color.attr("val")?;
        let rgb = match color.name.as_str() {
            "schemeClr" => *self.theme.get(match value {
                "tx1" => "dk1",
                "bg1" => "lt1",
                "tx2" => "dk2",
                "bg2" => "lt2",
                value => value,
            })?,
            "srgbClr" if value.len() == 6 => {
                let number = u32::from_str_radix(value, 16).ok()?;
                [(number >> 16) as u8, (number >> 8) as u8, number as u8]
            }
            _ => return None,
        }
        .map(|channel| f64::from(channel) / 255.0);
        let high = rgb.iter().copied().fold(0.0_f64, f64::max);
        let low = rgb.iter().copied().fold(1.0_f64, f64::min);
        let (sum, spread) = (high + low, high - low);
        let luminance = sum / 2.0;
        if spread <= 0.0 {
            return Some([0.0, 0.0, luminance]);
        }
        let saturation = if luminance <= 0.5 {
            spread / sum
        } else {
            spread / (2.0 - sum)
        };
        let [red, green, blue] = rgb;
        let sector = if high == red {
            (green - blue) / spread
        } else if high == green {
            2.0 + (blue - red) / spread
        } else {
            4.0 + (red - green) / spread
        };
        Some([(sector * 60.0).rem_euclid(360.0), saturation, luminance])
    }

    /// The `<dsp:style>` of a shape: the label's theme style numbers, each
    /// coloured from the colour part. A style the user picked for the shape
    /// itself takes the label's place.
    pub(super) fn references(
        &self,
        name: &str,
        index: usize,
        count: usize,
        is_text_only: bool,
        picked: Option<(&Element, &str)>,
    ) -> String {
        let preset = label(self.quick_style, name)
            .and_then(|(entry, source)| Some((entry.child("style")?, source)));
        let mut out = String::from("<dsp:style>");
        for (reference, list) in [
            ("lnRef", "linClrLst"),
            ("fillRef", "fillClrLst"),
            ("effectRef", "effectClrLst"),
            ("fontRef", "txFillClrLst"),
        ] {
            if is_text_only && reference != "fontRef" {
                let _ = write!(out, "<a:{reference} idx=\"0\"/>");
                continue;
            }
            let own = picked.and_then(|(style, source)| Some((style.child(reference)?, source)));
            let element = own.or_else(|| {
                preset.and_then(|(style, source)| Some((style.child(reference)?, source)))
            });
            let default = if reference == "fontRef" { "minor" } else { "0" };
            let number = element
                .and_then(|(element, _)| element.attr("idx"))
                .unwrap_or(default);
            // The parts write an all-black placeholder where the colour part
            // is to fill the colour in.
            let stated = element
                .and_then(|(element, source)| Some((element.children.first()?, source)))
                .filter(|(color, _)| color.name != "scrgbClr")
                .map(|(color, source)| color.raw(source).to_string());
            let listed = self.color(name, list, index, count);
            let color = if own.is_some() {
                stated.or(listed)
            } else {
                listed.or(stated)
            }
            .unwrap_or_default();
            let _ = write!(
                out,
                "<a:{reference} idx=\"{}\">{color}</a:{reference}>",
                quick_xml::escape::escape(number)
            );
        }
        out.push_str("</dsp:style>");
        out
    }
}
