//! SmartArt on a slide: the shapes cached in the package, or the ones a
//! layout run generates when there is no usable cache.

use std::collections::{HashMap, HashSet};
use std::io::Read;

use quick_xml::events::Event;
use zip::ZipArchive;

use super::package::{load_slide_images, parse_rels_xml, rels_path_for, resolve_relative_path};
use super::scene3d::DiagramView;
use super::slides::{SlideChoices, parse_smartart_drawing};
use super::style_picture::add_theme_pictures;
use super::{ColorMapData, ThemeData, emu_to_pt, read_zip_entry};
use crate::ir::{
    Block, FixedElement, FixedElementKind, PageSize, Paragraph, SmartArt, SmartArtNode,
};
use crate::parser::smartart::SmartArtRef;
use crate::parser::smartart_layout::{
    DiagramParts, DiagramTheme, complete_drawing, generate_drawing,
};

/// The least room beside a diagram, in points, worth a list of its own.
const LEAST_LIST_SIDE: f64 = 50.0;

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
    let size = (emu_to_pt(diagram.cx), emu_to_pt(diagram.cy));
    let view: Option<DiagramView> = quick_style
        .as_deref()
        .and_then(|style| DiagramView::read(style, size));
    let origin = (emu_to_pt(diagram.x), emu_to_pt(diagram.y));

    let shows_lost_text: bool = cached
        .as_deref()
        .is_some_and(|cached| holds_text(cached) && !holds_text(&data));
    // Its text is lost for PowerPoint too, but that beats no diagram at all.
    let generated: Option<String> = shows_lost_text
        .then(|| generate_drawing(&parts, &diagram_theme, frame_emu))
        .flatten();
    if generated.is_none()
        && let (Some(cached), Some(path)) = (cached, drawing_path)
    {
        let completed = complete_drawing(&cached, &parts, &diagram_theme, frame_emu);
        let mut images = load_slide_images(&path, archive);
        add_theme_pictures(&mut images, theme, archive);
        let drawing = completed.as_deref().unwrap_or(&cached);
        let elements = parse_smartart_drawing(
            drawing,
            theme,
            color_map,
            &images,
            origin,
            view.as_ref(),
            choices,
        );
        if !elements.is_empty() {
            return elements;
        }
    }
    let Some(drawing) = generated.or_else(|| generate_drawing(&parts, &diagram_theme, frame_emu))
    else {
        return Vec::new();
    };
    // Pictures a user put in a shape belong to the data part.
    let mut images = data_path
        .map(|path| load_slide_images(&path, archive))
        .unwrap_or_default();
    add_theme_pictures(&mut images, theme, archive);
    parse_smartart_drawing(
        &drawing,
        theme,
        color_map,
        &images,
        origin,
        view.as_ref(),
        choices,
    )
}

/// The items of a diagram none of its shapes shows: a layout may have room for
/// one or four only, and PowerPoint leaves the others out without a word.
pub(super) fn items_left_out(shapes: &[FixedElement], items: &[SmartArtNode]) -> Vec<SmartArtNode> {
    let mut printed: HashSet<String> = HashSet::new();
    for shape in shapes {
        collect_text(shape, &mut printed);
    }
    let is_printed = |line: &str| {
        let line = comparable(line);
        line.is_empty() || printed.contains(&line)
    };
    items
        .iter()
        .filter(|item| !item.text.split('\n').all(is_printed))
        .cloned()
        .collect()
}

/// Text without its blanks and case, which a shape may show differently.
fn comparable(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn collect_text(element: &FixedElement, out: &mut HashSet<String>) {
    let mut add = |paragraph: &Paragraph| {
        let text: String = paragraph.runs.iter().map(|run| run.text.as_str()).collect();
        out.insert(comparable(&text));
    };
    match &element.kind {
        FixedElementKind::TextBox(text_box) => {
            for block in &text_box.content {
                match block {
                    Block::Paragraph(paragraph) => add(paragraph),
                    Block::List(list) => list
                        .items
                        .iter()
                        .flat_map(|item| &item.content)
                        .for_each(&mut add),
                    _ => {}
                }
            }
        }
        FixedElementKind::Projected(projected) => collect_text(&projected.element, out),
        FixedElementKind::Warped(warped) => collect_text(&warped.element, out),
        FixedElementKind::Effected(effected) => {
            for part in effected.body.iter().chain(&effected.text) {
                collect_text(part, out);
            }
        }
        _ => {}
    }
}

/// A plain list of items under or beside a diagram, wherever the slide has the
/// most room; over it where the diagram fills the slide.
pub(super) fn list_beside(
    diagram: &SmartArtRef,
    slide: PageSize,
    items: Vec<SmartArtNode>,
) -> FixedElement {
    let [x, y, width, height] = [diagram.x, diagram.y, diagram.cx, diagram.cy].map(emu_to_pt);
    let (right, bottom) = (x + width, y + height);
    let (from, to) = (x.max(0.0), right.min(slide.width));
    let (top, low) = (y.max(0.0), bottom.min(slide.height));
    let [x, y, width, height] = [
        [from, bottom, to - from, slide.height - bottom],
        [right, top, slide.width - right, low - top],
        [0.0, top, x, low - top],
        [from, 0.0, to - from, y],
    ]
    .into_iter()
    .filter(|place| {
        place[0] >= 0.0
            && place[1] >= 0.0
            && place[2] >= LEAST_LIST_SIDE
            && place[3] >= LEAST_LIST_SIDE
    })
    .max_by(|one, other| (one[2] * one[3]).total_cmp(&(other[2] * other[3])))
    .unwrap_or([0.0, 0.0, slide.width, slide.height]);
    FixedElement {
        x,
        y,
        width,
        height,
        kind: FixedElementKind::SmartArt(SmartArt { items }),
    }
}

/// Whether a drawing or a diagram's data holds text in an `<a:t>`, whatever its
/// prefix. Another program that rewrites the package may drop that of the data.
fn holds_text(xml: &str) -> bool {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut in_text: bool = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref element)) => in_text = element.local_name().as_ref() == b"t",
            Ok(Event::Text(_) | Event::GeneralRef(_) | Event::CData(_)) if in_text => return true,
            Ok(Event::End(_)) => in_text = false,
            Ok(Event::Eof) | Err(_) => return false,
            _ => {}
        }
    }
}
