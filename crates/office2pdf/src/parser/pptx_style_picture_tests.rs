use std::io::{Cursor, Write};

use super::super::theme::{default_color_map, parse_theme_xml};
use super::*;

const THEME: &str = r#"<a:theme xmlns:a="a" xmlns:r="r"><a:themeElements><a:clrScheme name="T"><a:accent1><a:srgbClr val="336699"/></a:accent1></a:clrScheme><a:fmtScheme name="T"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:blipFill rotWithShape="0"><a:blip r:embed="rId7"><a:duotone><a:schemeClr val="phClr"/><a:prstClr val="white"/></a:duotone></a:blip><a:tile tx="0" ty="0" sx="50000" sy="50000" flip="none" algn="tl"/></a:blipFill></a:fillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;

#[test]
fn a_fill_style_can_be_a_picture_in_the_references_colour() {
    let theme = parse_theme_xml(THEME);
    let color = Color::new(10, 20, 30);
    let find = |index| style_picture(index, Some(color), &theme, &default_color_map());
    assert!(find(0).is_none());
    assert!(find(1).is_none());
    assert!(find(3).is_none());
    let picture = find(2).expect("the second style is a picture");
    assert_eq!(picture.embed, "theme:rId7");
    assert_eq!(picture.duotone, Some([color, Color::new(255, 255, 255)]));
    assert!(picture.tile.is_some());
    assert!(picture.keeps_to_page);
}

#[test]
fn the_themes_pictures_join_a_slides_own() {
    let mut file = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, data) in [
        (
            "ppt/theme/_rels/theme1.xml.rels",
            r#"<Relationships><Relationship Id="rId7" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/></Relationships>"#,
        ),
        ("ppt/media/image1.png", "any"),
    ] {
        file.start_file(name, options).unwrap();
        file.write_all(data.as_bytes()).unwrap();
    }
    let mut archive = ZipArchive::new(file.finish().unwrap()).unwrap();
    let mut theme = parse_theme_xml(THEME);
    let mut images = SlideImageMap::new();
    add_theme_pictures(&mut images, &theme, &mut archive);
    assert!(images.is_empty(), "the theme names no part");
    theme.part = "ppt/theme/theme1.xml".to_string();
    add_theme_pictures(&mut images, &theme, &mut archive);
    assert!(images.contains_key("theme:rId7"));
}
