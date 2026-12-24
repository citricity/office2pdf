//! The colours DrawingML names (`a:prstClr`) or states as numbers
//! (`a:scrgbClr`, `a:hslClr`).

use quick_xml::events::BytesStart;

use super::{hsl_to_rgb, linear_to_srgb_channel};
use crate::ir::Color;
use crate::parser::xml_util::get_attr_str;

/// Whether an element states a colour.
pub(crate) fn is_color(name: &[u8]) -> bool {
    matches!(
        name,
        b"srgbClr" | b"schemeClr" | b"sysClr" | b"scrgbClr" | b"prstClr" | b"hslClr"
    )
}

/// `ST_PresetColorVal`, whose values are the CSS colours.
const PRESETS: &[(&str, u32)] = &[
    ("aliceblue", 0x00F0_F8FF),
    ("antiquewhite", 0x00FA_EBD7),
    ("aqua", 0x0000_FFFF),
    ("aquamarine", 0x007F_FFD4),
    ("azure", 0x00F0_FFFF),
    ("beige", 0x00F5_F5DC),
    ("bisque", 0x00FF_E4C4),
    ("black", 0x0000_0000),
    ("blanchedalmond", 0x00FF_EBCD),
    ("blue", 0x0000_00FF),
    ("blueviolet", 0x008A_2BE2),
    ("brown", 0x00A5_2A2A),
    ("burlywood", 0x00DE_B887),
    ("cadetblue", 0x005F_9EA0),
    ("chartreuse", 0x007F_FF00),
    ("chocolate", 0x00D2_691E),
    ("coral", 0x00FF_7F50),
    ("cornflowerblue", 0x0064_95ED),
    ("cornsilk", 0x00FF_F8DC),
    ("crimson", 0x00DC_143C),
    ("cyan", 0x0000_FFFF),
    ("darkblue", 0x0000_008B),
    ("darkcyan", 0x0000_8B8B),
    ("darkgoldenrod", 0x00B8_860B),
    ("darkgray", 0x00A9_A9A9),
    ("darkgreen", 0x0000_6400),
    ("darkkhaki", 0x00BD_B76B),
    ("darkmagenta", 0x008B_008B),
    ("darkolivegreen", 0x0055_6B2F),
    ("darkorange", 0x00FF_8C00),
    ("darkorchid", 0x0099_32CC),
    ("darkred", 0x008B_0000),
    ("darksalmon", 0x00E9_967A),
    ("darkseagreen", 0x008F_BC8F),
    ("darkslateblue", 0x0048_3D8B),
    ("darkslategray", 0x002F_4F4F),
    ("darkturquoise", 0x0000_CED1),
    ("darkviolet", 0x0094_00D3),
    ("deeppink", 0x00FF_1493),
    ("deepskyblue", 0x0000_BFFF),
    ("dimgray", 0x0069_6969),
    ("dodgerblue", 0x001E_90FF),
    ("firebrick", 0x00B2_2222),
    ("floralwhite", 0x00FF_FAF0),
    ("forestgreen", 0x0022_8B22),
    ("fuchsia", 0x00FF_00FF),
    ("gainsboro", 0x00DC_DCDC),
    ("ghostwhite", 0x00F8_F8FF),
    ("gold", 0x00FF_D700),
    ("goldenrod", 0x00DA_A520),
    ("gray", 0x0080_8080),
    ("green", 0x0000_8000),
    ("greenyellow", 0x00AD_FF2F),
    ("honeydew", 0x00F0_FFF0),
    ("hotpink", 0x00FF_69B4),
    ("indianred", 0x00CD_5C5C),
    ("indigo", 0x004B_0082),
    ("ivory", 0x00FF_FFF0),
    ("khaki", 0x00F0_E68C),
    ("lavender", 0x00E6_E6FA),
    ("lavenderblush", 0x00FF_F0F5),
    ("lawngreen", 0x007C_FC00),
    ("lemonchiffon", 0x00FF_FACD),
    ("lightblue", 0x00AD_D8E6),
    ("lightcoral", 0x00F0_8080),
    ("lightcyan", 0x00E0_FFFF),
    ("lightgoldenrodyellow", 0x00FA_FAD2),
    ("lightgray", 0x00D3_D3D3),
    ("lightgreen", 0x0090_EE90),
    ("lightpink", 0x00FF_B6C1),
    ("lightsalmon", 0x00FF_A07A),
    ("lightseagreen", 0x0020_B2AA),
    ("lightskyblue", 0x0087_CEFA),
    ("lightslategray", 0x0077_8899),
    ("lightsteelblue", 0x00B0_C4DE),
    ("lightyellow", 0x00FF_FFE0),
    ("lime", 0x0000_FF00),
    ("limegreen", 0x0032_CD32),
    ("linen", 0x00FA_F0E6),
    ("magenta", 0x00FF_00FF),
    ("maroon", 0x0080_0000),
    ("mediumaquamarine", 0x0066_CDAA),
    ("mediumblue", 0x0000_00CD),
    ("mediumorchid", 0x00BA_55D3),
    ("mediumpurple", 0x0093_70DB),
    ("mediumseagreen", 0x003C_B371),
    ("mediumslateblue", 0x007B_68EE),
    ("mediumspringgreen", 0x0000_FA9A),
    ("mediumturquoise", 0x0048_D1CC),
    ("mediumvioletred", 0x00C7_1585),
    ("midnightblue", 0x0019_1970),
    ("mintcream", 0x00F5_FFFA),
    ("mistyrose", 0x00FF_E4E1),
    ("moccasin", 0x00FF_E4B5),
    ("navajowhite", 0x00FF_DEAD),
    ("navy", 0x0000_0080),
    ("oldlace", 0x00FD_F5E6),
    ("olive", 0x0080_8000),
    ("olivedrab", 0x006B_8E23),
    ("orange", 0x00FF_A500),
    ("orangered", 0x00FF_4500),
    ("orchid", 0x00DA_70D6),
    ("palegoldenrod", 0x00EE_E8AA),
    ("palegreen", 0x0098_FB98),
    ("paleturquoise", 0x00AF_EEEE),
    ("palevioletred", 0x00DB_7093),
    ("papayawhip", 0x00FF_EFD5),
    ("peachpuff", 0x00FF_DAB9),
    ("peru", 0x00CD_853F),
    ("pink", 0x00FF_C0CB),
    ("plum", 0x00DD_A0DD),
    ("powderblue", 0x00B0_E0E6),
    ("purple", 0x0080_0080),
    ("red", 0x00FF_0000),
    ("rosybrown", 0x00BC_8F8F),
    ("royalblue", 0x0041_69E1),
    ("saddlebrown", 0x008B_4513),
    ("salmon", 0x00FA_8072),
    ("sandybrown", 0x00F4_A460),
    ("seagreen", 0x002E_8B57),
    ("seashell", 0x00FF_F5EE),
    ("sienna", 0x00A0_522D),
    ("silver", 0x00C0_C0C0),
    ("skyblue", 0x0087_CEEB),
    ("slateblue", 0x006A_5ACD),
    ("slategray", 0x0070_8090),
    ("snow", 0x00FF_FAFA),
    ("springgreen", 0x0000_FF7F),
    ("steelblue", 0x0046_82B4),
    ("tan", 0x00D2_B48C),
    ("teal", 0x0000_8080),
    ("thistle", 0x00D8_BFD8),
    ("tomato", 0x00FF_6347),
    ("turquoise", 0x0040_E0D0),
    ("violet", 0x00EE_82EE),
    ("wheat", 0x00F5_DEB3),
    ("white", 0x00FF_FFFF),
    ("whitesmoke", 0x00F5_F5F5),
    ("yellow", 0x00FF_FF00),
    ("yellowgreen", 0x009A_CD32),
];

/// The colour of a preset name, which may abbreviate `dark`, `light` and
/// `medium` and spell `gray` either way.
pub(super) fn preset(name: &str) -> Option<Color> {
    let mut name = name.to_ascii_lowercase().replace("grey", "gray");
    for (short, long) in [("dk", "dark"), ("lt", "light"), ("med", "medium")] {
        if let Some(rest) = name.strip_prefix(short)
            && !name.starts_with(long)
        {
            name = format!("{long}{rest}");
            break;
        }
    }
    let index = PRESETS
        .binary_search_by(|(known, _)| (*known).cmp(name.as_str()))
        .ok()?;
    let [_, red, green, blue] = PRESETS[index].1.to_be_bytes();
    Some(Color::new(red, green, blue))
}

/// A share in thousandths of a percent, or as `50%`.
fn share(element: &BytesStart<'_>, name: &[u8]) -> Option<f64> {
    let value = get_attr_str(element, name)?;
    let share = match value.trim().strip_suffix('%') {
        Some(percent) => percent.parse::<f64>().ok()? / 100.0,
        None => value.trim().parse::<f64>().ok()? / 100_000.0,
    };
    share.is_finite().then(|| share.clamp(0.0, 1.0))
}

/// `a:scrgbClr`: shares of linear light.
pub(super) fn linear(element: &BytesStart<'_>) -> Option<Color> {
    let channel = |name: &[u8]| {
        let share = share(element, name)?;
        Some(linear_to_srgb_channel(share).round().clamp(0.0, 255.0) as u8)
    };
    Some(Color::new(channel(b"r")?, channel(b"g")?, channel(b"b")?))
}

/// `a:hslClr`: the hue in 60,000ths of a degree.
pub(super) fn hsl(element: &BytesStart<'_>) -> Option<Color> {
    let hue: f64 = get_attr_str(element, b"hue")?.trim().parse().ok()?;
    if !hue.is_finite() {
        return None;
    }
    Some(hsl_to_rgb(
        (hue / 60_000.0).rem_euclid(360.0),
        share(element, b"sat")?,
        share(element, b"lum")?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pptx_preset_names_are_sorted_and_may_be_abbreviated() {
        assert!(PRESETS.is_sorted_by_key(|(name, _)| *name));
        assert_eq!(preset("dkOrange"), Some(Color::new(255, 140, 0)));
        assert_eq!(preset("ltGray"), preset("lightGrey"));
        assert_eq!(preset("medAquamarine"), preset("mediumAquamarine"));
        assert_eq!(preset("magenta"), preset("fuchsia"));
        assert_eq!(preset("nothing"), None);
    }

    #[test]
    fn pptx_colors_stated_as_linear_light_or_hue() {
        let element = |text: &'static str| BytesStart::from_content(text, 8);
        let half = r#"scrgbClr r="50000" g="100%" b="0""#;
        assert_eq!(linear(&element(half)), Some(Color::new(188, 255, 0)));
        let element = |text: &'static str| BytesStart::from_content(text, 6);
        let green = r#"hslClr hue="7200000" sat="100000" lum="50000""#;
        assert_eq!(hsl(&element(green)), Some(Color::new(0, 255, 0)));
        assert_eq!(hsl(&element(r#"hslClr hue="NaN" sat="1" lum="1""#)), None);
    }
}
