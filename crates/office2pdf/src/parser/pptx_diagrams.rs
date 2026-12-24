//! SmartArt on a slide: the shapes cached in the package, or the ones a
//! layout run generates when there is no usable cache.

use std::collections::HashMap;
use std::io::Read;

use zip::ZipArchive;

use super::package::{load_slide_images, parse_rels_xml, rels_path_for, resolve_relative_path};
use super::slides::{SlideChoices, parse_smartart_drawing};
use super::{ColorMapData, ThemeData, emu_to_pt, read_zip_entry};
use crate::ir::FixedElement;
use crate::parser::smartart::SmartArtRef;
use crate::parser::smartart_layout::{
    DiagramParts, DiagramTheme, complete_drawing, generate_drawing,
};

/// The shapes of one diagram, or none when it can neither be read from the
/// package nor laid out.
///
/// PowerPoint caches a diagram's shapes in a drawing part. Without one, with
/// an empty one or with one that no longer shows the diagram's data, it lays
/// the diagram out again, and so do we.
pub(super) fn diagram_elements<R: Read + std::io::Seek>(
    slide_path: &str,
    archive: &mut ZipArchive<R>,
    diagram: &SmartArtRef,
    theme: &ThemeData,
    color_map: &ColorMapData,
    choices: SlideChoices,
) -> Vec<FixedElement> {
    let Ok(rels_xml) = read_zip_entry(archive, &rels_path_for(slide_path)) else {
        return Vec::new();
    };
    let rels: HashMap<String, String> = parse_rels_xml(&rels_xml);
    let slide_dir: &str = slide_path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let path_of = |rid: Option<&str>| -> Option<String> {
        let target: &str = rels.get(rid?)?;
        Some(match target.strip_prefix('/') {
            Some(stripped) => stripped.to_string(),
            None => resolve_relative_path(slide_dir, target),
        })
    };
    let mut read =
        |path: Option<String>| -> Option<String> { read_zip_entry(archive, &path?).ok() };
    let data_path = path_of(Some(&diagram.data_rid));
    let Some(data) = read(data_path.clone()) else {
        return Vec::new();
    };
    // The data part names the drawing by a relationship of the slide's.
    let drawing_path = path_of(super::slides::extract_data_model_ext_rel_id(&data).as_deref());
    let cached = read(drawing_path.clone());
    let layout = read(path_of(diagram.layout_rid.as_deref()));
    let colors = read(path_of(diagram.colors_rid.as_deref()));
    let quick_style = read(path_of(diagram.quick_style_rid.as_deref()));

    let parts = DiagramParts {
        data: &data,
        layout: layout.as_deref().unwrap_or(""),
        colors: colors.as_deref(),
        quick_style: quick_style.as_deref(),
    };
    let minor_font: &str = theme.minor_font.as_deref().unwrap_or("Calibri");
    let diagram_theme = DiagramTheme {
        minor_font,
        major_font: theme.major_font.as_deref().unwrap_or(minor_font),
        colors: theme
            .colors
            .iter()
            .map(|(name, color)| (name.clone(), [color.r, color.g, color.b]))
            .collect(),
    };
    let frame_emu = (diagram.cx, diagram.cy);
    let origin = (emu_to_pt(diagram.x), emu_to_pt(diagram.y));

    let cached = cached.filter(|cached| !shows_lost_text(cached, &data));
    if let (Some(cached), Some(path)) = (cached, drawing_path) {
        let completed = complete_drawing(&cached, &parts, &diagram_theme, frame_emu);
        let images = load_slide_images(&path, archive);
        let drawing = completed.as_deref().unwrap_or(&cached);
        let elements = parse_smartart_drawing(drawing, theme, color_map, &images, origin, choices);
        if !elements.is_empty() {
            return elements;
        }
    }
    let Some(drawing) = generate_drawing(&parts, &diagram_theme, frame_emu) else {
        return Vec::new();
    };
    // Pictures a user put in a shape belong to the data part.
    let images = data_path
        .map(|path| load_slide_images(&path, archive))
        .unwrap_or_default();
    parse_smartart_drawing(&drawing, theme, color_map, &images, origin, choices)
}

/// Whether a cached drawing shows text and the diagram's data holds none, as
/// where another program rewrote the package and dropped it.
fn shows_lost_text(drawing: &str, data: &str) -> bool {
    let holds_text = |xml: &str| {
        xml.split("<a:t>")
            .skip(1)
            .any(|rest| !rest.starts_with("</a:t>"))
    };
    holds_text(drawing) && !holds_text(data)
}
