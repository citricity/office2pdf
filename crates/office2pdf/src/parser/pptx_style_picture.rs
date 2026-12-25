//! Pictures the theme's fill styles paint shapes with (`a:fillRef` to a
//! `a:blipFill`), as the intense shape styles of Office's textured themes do.

use std::io::Read;

use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

use super::super::xml_util::get_attr_str;
use super::duotone::{PictureTones, read_duotone};
use super::package::load_slide_images;
use super::theme::{ColorMapData, ThemeData, keeps_to_page};
use super::tiled_fill::{PictureTile, read_tile};
use super::{SlideImageMap, parse_src_rect};
use crate::ir::{Color, ImageCrop};

/// The key of a theme's picture among those of a slide. No relationship id
/// holds a colon.
fn key(id: &str) -> String {
    format!("theme:{id}")
}

/// Put the pictures of the theme's fill styles among a part's own.
pub(super) fn add_theme_pictures<R: Read + std::io::Seek>(
    images: &mut SlideImageMap,
    theme: &ThemeData,
    archive: &mut ZipArchive<R>,
) {
    let has_pictures = |entry: &String| entry.contains("blipFill");
    if theme.part.is_empty() || !theme.fill_styles.iter().any(has_pictures) {
        return;
    }
    for (id, asset) in load_slide_images(&theme.part, archive) {
        images.insert(key(&id), asset);
    }
}

/// The picture of one of the theme's fill styles.
#[derive(Debug, Clone)]
pub(super) struct StylePicture {
    pub(super) embed: String,
    pub(super) alpha: Option<f64>,
    pub(super) grayscale: bool,
    pub(super) duotone: Option<[Color; 2]>,
    pub(super) tones: PictureTones,
    pub(super) crop: Option<ImageCrop>,
    pub(super) tile: Option<PictureTile>,
    pub(super) keeps_to_page: bool,
}

/// The picture of the 1-based fill style, coloured with the reference's own
/// colour, or `None` for a style of another kind.
pub(super) fn style_picture(
    style_index: usize,
    base_color: Option<Color>,
    theme: &ThemeData,
    color_map: &ColorMapData,
) -> Option<StylePicture> {
    let entry: &str = theme.fill_styles.get(style_index.checked_sub(1)?)?;
    if !entry.contains("blipFill") {
        return None;
    }
    let mut colored: ThemeData = theme.clone();
    if let Some(color) = base_color {
        colored.colors.insert("phClr".to_string(), color);
    }
    let mut picture = StylePicture {
        embed: String::new(),
        alpha: None,
        grayscale: false,
        duotone: None,
        tones: PictureTones::default(),
        crop: None,
        tile: Some(PictureTile::default()),
        keeps_to_page: false,
    };
    let mut reader = Reader::from_str(entry);
    loop {
        match reader.read_event().ok()? {
            Event::Start(ref e) | Event::Empty(ref e) => match e.local_name().as_ref() {
                b"blipFill" => picture.keeps_to_page = keeps_to_page(e),
                b"blip" => picture.embed = key(&get_attr_str(e, b"r:embed")?),
                b"duotone" => {
                    picture.duotone = read_duotone(&mut reader, &colored, color_map);
                }
                b"alphaModFix" => {
                    picture.alpha = crate::parser::drawingml::parse_alpha_mod_fix(e);
                }
                b"lum" | b"biLevel" => picture.tones.read(e),
                b"grayscl" => picture.grayscale = true,
                b"srcRect" => picture.crop = parse_src_rect(e),
                b"stretch" => picture.tile = None,
                b"tile" => picture.tile = Some(read_tile(e)),
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    (!picture.embed.is_empty()).then_some(picture)
}

#[cfg(test)]
#[path = "pptx_style_picture_tests.rs"]
mod tests;
