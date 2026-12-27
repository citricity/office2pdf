use crate::parser::chart_style::parse_chart_with_style;

use super::*;
use crate::parser::metafile::{self, Losses};
use crate::parser::xml_util::OpenGroups;

/// Build the .rels path for a given file path.
///
/// e.g., `ppt/slides/slide1.xml` -> `ppt/slides/_rels/slide1.xml.rels`
pub(super) fn rels_path_for(path: &str) -> String {
    if let Some((dir, filename)) = path.rsplit_once('/') {
        format!("{dir}/_rels/{filename}.rels")
    } else {
        format!("_rels/{path}.rels")
    }
}

/// Resolve the layout and master file paths from a slide's .rels.
pub(super) fn resolve_layout_master_paths<R: Read + std::io::Seek>(
    slide_path: &str,
    archive: &mut ZipArchive<R>,
) -> (Option<String>, Option<String>) {
    let slide_dir: &str = slide_path
        .rsplit_once('/')
        .map(|(dir, _)| dir)
        .unwrap_or("");

    let Ok(rels_xml) = read_zip_entry(archive, &rels_path_for(slide_path)) else {
        return (None, None);
    };
    let rels: HashMap<String, String> = parse_rels_xml(&rels_xml);

    let layout_path: Option<String> = rels
        .values()
        .find(|target| target.contains("slideLayout") || target.contains("slideLayouts"))
        .map(|target| resolve_relative_path(slide_dir, target));

    let Some(layout_path_ref) = layout_path.as_ref() else {
        return (None, None);
    };

    let layout_dir: &str = layout_path_ref
        .rsplit_once('/')
        .map(|(dir, _)| dir)
        .unwrap_or("");
    let master_path: Option<String> = read_zip_entry(archive, &rels_path_for(layout_path_ref))
        .ok()
        .and_then(|layout_rels_xml| {
            let layout_rels: HashMap<String, String> = parse_rels_xml(&layout_rels_xml);
            layout_rels
                .values()
                .find(|target| target.contains("slideMaster") || target.contains("slideMasters"))
                .map(|target| resolve_relative_path(layout_dir, target))
        });

    (layout_path, master_path)
}

/// Read a file from the ZIP archive as a UTF-8 string.
pub(super) fn read_zip_entry<R: Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
    path: &str,
) -> Result<String, ConvertError> {
    let mut file = archive
        .by_name(path)
        .map_err(|error| crate::parser::parse_err(format!("Missing {path} in PPTX: {error}")))?;
    let mut content = String::new();
    file.read_to_string(&mut content)
        .map_err(|error| crate::parser::parse_err(format!("Failed to read {path}: {error}")))?;
    // Some writers mark every part's encoding. Offsets into a part are taken
    // after the mark, which the XML reader skips.
    if content.starts_with('\u{feff}') {
        content.drain(..'\u{feff}'.len_utf8());
    }
    Ok(content)
}

/// Load images referenced by a slide from its .rels file and the ZIP archive.
pub(super) fn load_slide_images<R: Read + std::io::Seek>(
    slide_path: &str,
    archive: &mut ZipArchive<R>,
) -> SlideImageMap {
    let mut images = SlideImageMap::new();
    let Ok(rels_xml) = read_zip_entry(archive, &rels_path_for(slide_path)) else {
        return images;
    };
    for (id, rel) in parse_relationships_xml(&rels_xml) {
        if !is_image_relationship(rel.rel_type.as_deref(), &rel.target) {
            continue;
        }
        if let Some(asset) = load_image_asset(slide_path, &rel.target, archive) {
            images.insert(id, asset);
        }
    }

    // The pictures only the legacy drawing names, by shape id.
    for (part, xml) in vml_parts(slide_path, archive) {
        let shapes = super::vml::parse_shapes(&xml);
        if shapes.iter().all(|shape| shape.image.is_none()) {
            continue;
        }
        let rels = read_zip_entry(archive, &rels_path_for(&part))
            .map(|xml| parse_rels_xml(&xml))
            .unwrap_or_default();
        for shape in shapes {
            let Some(target) = shape.image.as_ref().and_then(|id| rels.get(id)) else {
                continue;
            };
            if let Some(mut asset) = load_image_asset(&part, target, archive) {
                asset.vml = Some(shape.frame());
                images.insert(shape.key, asset);
            }
        }
    }

    images
}

/// The part `target` names in a relationship of `part`.
fn target_path(part: &str, target: &str) -> String {
    match target.strip_prefix('/') {
        Some(absolute) => absolute.to_string(),
        None => resolve_relative_path(part.rsplit_once('/').map_or("", |(dir, _)| dir), target),
    }
}

fn load_image_asset<R: Read + std::io::Seek>(
    part: &str,
    target: &str,
    archive: &mut ZipArchive<R>,
) -> Option<SlideImageAsset> {
    let path = target_path(part, target);
    let mut data = Vec::new();
    archive.by_name(&path).ok()?.read_to_end(&mut data).ok()?;
    let mut losses = Losses::default();
    // By content: decks carry EMF data in a `.wmf` part and PNG data in an
    // `.emf` part, and PowerPoint draws both.
    let (data, source) = if metafile::is_metafile(&data) {
        match metafile::convert_to_svg(&data) {
            Some(picture) => {
                losses = picture.losses;
                (picture.svg, SlideImageSource::Supported(ImageFormat::Svg))
            }
            None => (data, SlideImageSource::Unsupported),
        }
    } else {
        normalize_slide_image_asset(target, data)
    };
    Some(SlideImageAsset {
        losses,
        path,
        data: data.into(),
        source,
        vml: None,
    })
}

/// The path and XML of the legacy VML drawings a slide part refers to.
pub(super) fn vml_parts<R: Read + std::io::Seek>(
    slide_path: &str,
    archive: &mut ZipArchive<R>,
) -> Vec<(String, String)> {
    let Ok(rels_xml) = read_zip_entry(archive, &rels_path_for(slide_path)) else {
        return Vec::new();
    };
    let mut paths: Vec<String> = parse_relationships_xml(&rels_xml)
        .into_values()
        .filter(|rel| {
            rel.rel_type
                .as_deref()
                .is_some_and(|kind| kind.ends_with("/vmlDrawing"))
        })
        .map(|rel| target_path(slide_path, &rel.target))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| {
            let xml = read_zip_entry(archive, &path).ok()?;
            Some((path, xml))
        })
        .collect()
}

/// Pre-load SmartArt diagram data for a slide by scanning its .rels file.
pub(super) fn load_smartart_data<R: Read + std::io::Seek>(
    slide_path: &str,
    archive: &mut ZipArchive<R>,
) -> SmartArtMap {
    let mut map = SmartArtMap::new();

    let rels_xml = match read_zip_entry(archive, &rels_path_for(slide_path)) {
        Ok(xml) => xml,
        Err(_) => return map,
    };

    let slide_dir: &str = slide_path
        .rsplit_once('/')
        .map(|(dir, _)| dir)
        .unwrap_or("");
    let rels: HashMap<String, String> = parse_rels_xml(&rels_xml);
    for (id, target) in &rels {
        if !target.contains("diagrams/data") && !target.contains("diagram/data") {
            continue;
        }
        let data_path: String = if let Some(stripped) = target.strip_prefix('/') {
            stripped.to_string()
        } else {
            resolve_relative_path(slide_dir, target)
        };
        if let Ok(data_xml) = read_zip_entry(archive, &data_path) {
            let texts: Vec<SmartArtNode> = smartart::parse_smartart_data_xml(&data_xml);
            if !texts.is_empty() {
                map.insert(id.clone(), texts);
            }
        }
    }

    map
}

/// Scan slide XML for chart references within graphicFrame elements.
pub(super) fn scan_chart_refs(slide_xml: &str) -> Vec<ChartRef> {
    let mut refs = Vec::new();
    let mut reader = Reader::from_str(slide_xml);

    let mut in_graphic_frame = false;
    let mut hidden = false;
    let mut groups = OpenGroups::default();
    let mut graphic_frame_x: i64 = 0;
    let mut graphic_frame_y: i64 = 0;
    let mut graphic_frame_cx: i64 = 0;
    let mut graphic_frame_cy: i64 = 0;
    let mut in_graphic_frame_transform = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref element)) => {
                groups.open(element, false);
                match element.local_name().as_ref() {
                    b"graphicFrame" if !in_graphic_frame => {
                        in_graphic_frame = true;
                        hidden = groups.is_inside_hidden();
                        graphic_frame_x = 0;
                        graphic_frame_y = 0;
                        graphic_frame_cx = 0;
                        graphic_frame_cy = 0;
                        in_graphic_frame_transform = false;
                    }
                    b"cNvPr" if in_graphic_frame => {
                        hidden |= super::shapes::is_hidden_drawing(element);
                    }
                    b"xfrm" if in_graphic_frame => {
                        in_graphic_frame_transform = true;
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(ref element)) => {
                groups.open(element, true);
                match element.local_name().as_ref() {
                    b"cNvPr" if in_graphic_frame => {
                        hidden |= super::shapes::is_hidden_drawing(element);
                    }
                    b"off" if in_graphic_frame_transform => {
                        graphic_frame_x = get_attr_i64(element, b"x").unwrap_or(0);
                        graphic_frame_y = get_attr_i64(element, b"y").unwrap_or(0);
                    }
                    b"ext" if in_graphic_frame_transform => {
                        graphic_frame_cx = get_attr_i64(element, b"cx").unwrap_or(0);
                        graphic_frame_cy = get_attr_i64(element, b"cy").unwrap_or(0);
                    }
                    b"chart" if in_graphic_frame && !hidden => {
                        if let Some(chart_rid) = get_attr_str(element, b"r:id") {
                            let [x, y, cx, cy] = groups.place([
                                graphic_frame_x,
                                graphic_frame_y,
                                graphic_frame_cx,
                                graphic_frame_cy,
                            ]);
                            refs.push(ChartRef {
                                x,
                                y,
                                cx,
                                cy,
                                chart_rid,
                            });
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(ref element)) => {
                groups.close(element.local_name().as_ref());
                match element.local_name().as_ref() {
                    b"graphicFrame" if in_graphic_frame => {
                        in_graphic_frame = false;
                    }
                    b"xfrm" if in_graphic_frame_transform => {
                        in_graphic_frame_transform = false;
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    refs
}

/// Load chart data referenced by a slide from its .rels file and the ZIP archive.
pub(super) fn load_chart_data<R: Read + std::io::Seek>(
    slide_path: &str,
    archive: &mut ZipArchive<R>,
    slide_theme: &ThemeData,
    slide_map: &ColorMapData,
    absent_is_true: bool,
) -> ChartMap {
    let mut charts = ChartMap::new();

    let rels_xml = match read_zip_entry(archive, &rels_path_for(slide_path)) {
        Ok(xml) => xml,
        Err(_) => return charts,
    };

    let slide_dir: &str = slide_path
        .rsplit_once('/')
        .map(|(dir, _)| dir)
        .unwrap_or("");
    let rel_map: HashMap<String, String> = parse_rels_xml(&rels_xml);

    for (id, target) in &rel_map {
        let lower_target: String = target.to_ascii_lowercase();
        if !lower_target.contains("chart")
            || lower_target.contains("chartstyle")
            || lower_target.contains("chartcolor")
        {
            continue;
        }

        let chart_path: String = if let Some(stripped) = target.strip_prefix('/') {
            stripped.to_string()
        } else {
            resolve_relative_path(slide_dir, target)
        };

        let Ok(mut chart_xml) = read_zip_entry(archive, &chart_path) else {
            continue;
        };
        let mut ex_plot: Option<crate::ir::ChartExPlot> = None;
        if is_extended_chart(&chart_xml) {
            let Some((shell, plot)) = read_extended_chart(archive, &chart_path, &chart_xml) else {
                continue;
            };
            chart_xml = shell;
            ex_plot = Some(plot);
        }
        // Every reader has to find the points in the same places.
        if let std::borrow::Cow::Owned(closed_up) =
            crate::parser::chart_sparse::close_up_sparse_caches(&chart_xml)
        {
            chart_xml = closed_up;
        }
        let (theme, map): (ThemeData, ColorMapData) =
            super::charts::chart_theme(archive, &chart_path, &chart_xml, slide_theme, slide_map);
        // Chart text resolves its face through the font scheme: that settles
        // both `+mn-lt` and the far commoner case of a chart that names no
        // face at all (issue #668).
        let theme_fonts = crate::parser::drawingml::ThemeFontScheme {
            major_latin: theme.major_font.clone(),
            minor_latin: theme.minor_font.clone(),
        };
        // A series' own `<a:schemeClr>` fill resolves against the theme
        // (issue #876) through the colour map, since `bg1`/`tx1` are aliases
        // the map settles.
        let scheme = crate::parser::drawingml::SchemeColors {
            colors: &theme.colors,
            aliases: &map.aliases,
        };
        if let Some(mut chart) = parse_chart_with_style(archive, &chart_path, &chart_xml, &scheme) {
            // A series with no fill of its own takes the theme's accents
            // rather than the renderer's built-in palette (issue #670).
            chart.theme_accent_colors =
                crate::parser::drawingml::theme_accent_palette(&theme.colors);
            chart.host = crate::ir::ChartHost::Presentation;
            if ex_plot.is_some() {
                use crate::parser::xlsx::xlsx_drawing::{style_label_pt, style_line_pt};
                let style: Option<String> =
                    crate::parser::chart_style::related_style(archive, &chart_path);
                chart.axis_details.ex_label_pt = style.as_deref().and_then(style_label_pt);
                chart.axis_details.ex_line_pt = style.as_deref().and_then(style_line_pt);
            }
            chart.ex_plot = ex_plot;
            theme_fonts.resolve_chart_text_fonts(&mut chart);
            super::charts::apply_slide_details(&mut chart, &chart_xml, absent_is_true);
            if chart.ex_plot.is_none()
                && let Some(style) = crate::parser::chart_style::related_style(archive, &chart_path)
            {
                super::charts::apply_style_title(&mut chart, &style, &scheme);
            }
            super::charts::apply_style_look(&mut chart, &chart_xml, !absent_is_true, &theme, &map);
            // The shapes the chart's own drawing part lays over it, which the
            // chart XML can only name through a relationship (issue #1186).
            chart.user_shapes = crate::parser::chart_drawing::load_chart_user_shapes(
                archive,
                &chart_path,
                &chart_xml,
                &scheme,
                &theme_fonts,
                &theme.line_styles,
            );
            let picture: Option<(String, String)> =
                super::charts::chart_area_picture(&chart_xml).map(|fill| (chart_path, fill));
            charts.insert(id.clone(), (chart, picture));
        }
    }

    charts
}

/// Whether a chart part is one of Office 2016's (`cx:chartSpace`).
fn is_extended_chart(chart_xml: &str) -> bool {
    chart_xml.contains("schemas.microsoft.com/office/drawing/2014/chartex")
}

/// Read an extended chart with its related chart style. It carries its data
/// itself, so there is no workbook to look a formula up in.
fn read_extended_chart<R: Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
    chart_path: &str,
    chart_xml: &str,
) -> Option<(String, crate::ir::ChartExPlot)> {
    let style: Option<String> = crate::parser::chart_style::related_style(archive, chart_path);
    crate::parser::xlsx::xlsx_drawing::read_extended_chart(
        chart_xml,
        style.as_deref(),
        &umya_spreadsheet::new_file_empty_worksheet(),
    )
}

/// The slide's relationships to extended charts that can be drawn. PowerPoint
/// draws them; every other one is shown by the picture kept beside it.
pub(super) fn drawn_extended_charts<R: Read + std::io::Seek>(
    slide_path: &str,
    slide_xml: &str,
    archive: &mut ZipArchive<R>,
) -> Vec<String> {
    if !slide_xml.contains("/chartex\"") {
        return Vec::new();
    }
    let Ok(rels_xml) = read_zip_entry(archive, &rels_path_for(slide_path)) else {
        return Vec::new();
    };
    let slide_dir: &str = slide_path.rsplit_once('/').map_or("", |(dir, _)| dir);
    parse_rels_xml(&rels_xml)
        .into_iter()
        .filter(|(_, target)| target.to_ascii_lowercase().contains("chart"))
        .filter(|(_, target)| {
            let path: String = match target.strip_prefix('/') {
                Some(absolute) => absolute.to_string(),
                None => resolve_relative_path(slide_dir, target),
            };
            read_zip_entry(archive, &path).is_ok_and(|xml| {
                is_extended_chart(&xml) && read_extended_chart(archive, &path, &xml).is_some()
            })
        })
        .map(|(id, _)| id)
        .collect()
}

/// Parse presentation.xml to extract slide size and ordered slide relationship IDs.
pub(super) fn parse_presentation_xml(xml: &str) -> Result<(PageSize, Vec<String>), ConvertError> {
    let mut reader = Reader::from_str(xml);
    let mut slide_size = PageSize {
        width: 720.0,
        height: 540.0,
    };
    let mut slide_rids = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref element)) => {
                handle_presentation_element(element, &mut slide_size, &mut slide_rids);
            }
            Ok(Event::Start(ref element)) => {
                handle_presentation_element(element, &mut slide_size, &mut slide_rids);
            }
            Ok(Event::Eof) => break,
            Err(error) => {
                return Err(crate::parser::parse_err(format!(
                    "XML error in presentation.xml: {error}"
                )));
            }
            _ => {}
        }
    }

    Ok((slide_size, slide_rids))
}

/// The number the deck gives its first slide (`firstSlideNum`), which slide
/// number fields count from.
pub(super) fn first_slide_number(xml: &str) -> u32 {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(root) | Event::Empty(root)) => {
                return get_attr_str(&root, b"firstSlideNum")
                    .and_then(|number| number.trim().parse().ok())
                    .unwrap_or(1);
            }
            Ok(Event::Eof) | Err(_) => return 1,
            _ => {}
        }
    }
}

/// PowerPoint prints at 600 dots an inch and makes its pages whole dots.
fn printed_length(points: f64) -> f64 {
    const DOT_PT: f64 = 0.12;
    // Written back as hundredths, which the dots are whole numbers of.
    ((points / DOT_PT + 0.5).floor() * 12.0) / 100.0
}

fn handle_presentation_element(
    element: &quick_xml::events::BytesStart,
    slide_size: &mut PageSize,
    slide_rids: &mut Vec<String>,
) {
    match element.local_name().as_ref() {
        b"sldSz" => {
            let cx: i64 = get_attr_i64(element, b"cx").unwrap_or(9_144_000);
            let cy: i64 = get_attr_i64(element, b"cy").unwrap_or(6_858_000);
            *slide_size = PageSize {
                width: printed_length(emu_to_pt(cx)),
                height: printed_length(emu_to_pt(cy)),
            };
        }
        b"sldId" => {
            if let Some(rid) = get_attr_str(element, b"r:id") {
                slide_rids.push(rid);
            }
        }
        _ => {}
    }
}

/// The body text size `p:defaultTextStyle/a:lvl1pPr/a:defRPr/@sz` declares,
/// in points, if the presentation declares one.
///
/// This is the size a text body falls back to when nothing in its own chain
/// gives one (issue #675). It is read with its own reader and explicit
/// nesting state rather than through `handle_presentation_element`, which is
/// flat: `presentation.xml` also carries `p:otherStyle` and usually
/// `p:notesStyle`, each with their own `a:lvl1pPr/a:defRPr`, so matching
/// `defRPr` alone would read whichever came last regardless of which style
/// list it belonged to.
///
/// Only level 1 is read. Levels 2-9 exist and would matter for nested list
/// text; nothing consults them yet, so reading them would add state with no
/// reader.
pub(super) fn parse_default_text_size_pt(xml: &str) -> Option<f64> {
    let mut reader = Reader::from_str(xml);
    let mut in_default_text_style = false;
    let mut in_level_one = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref element)) => match element.local_name().as_ref() {
                b"defaultTextStyle" => in_default_text_style = true,
                b"lvl1pPr" if in_default_text_style => in_level_one = true,
                b"defRPr" if in_level_one => {
                    if let Some(hundredths) = get_attr_i64(element, b"sz") {
                        return Some(hundredths as f64 / 100.0);
                    }
                }
                _ => {}
            },
            Ok(Event::Empty(ref element)) => {
                if element.local_name().as_ref() == b"defRPr"
                    && in_level_one
                    && let Some(hundredths) = get_attr_i64(element, b"sz")
                {
                    return Some(hundredths as f64 / 100.0);
                }
            }
            Ok(Event::End(ref element)) => match element.local_name().as_ref() {
                b"lvl1pPr" => in_level_one = false,
                b"defaultTextStyle" => return None,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// The language body text is written in, from `p:defaultTextStyle`.
///
/// PowerPoint records the editing language on `a:defPPr/a:defRPr/@lang`; the
/// first list level's `a:lvl1pPr/a:defRPr/@lang` is read when that is absent.
/// Nested like [`parse_default_text_size_pt`], and for the same reason.
pub(super) fn parse_default_language(xml: &str) -> Option<crate::ir::DocumentLanguage> {
    let mut reader = Reader::from_str(xml);
    let mut in_default_text_style = false;
    let mut in_default_paragraph = false;
    let mut in_level_one = false;
    let mut default_paragraph_tag: Option<String> = None;
    let mut level_one_tag: Option<String> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref element)) => match element.local_name().as_ref() {
                b"defaultTextStyle" => in_default_text_style = true,
                b"defPPr" if in_default_text_style => in_default_paragraph = true,
                b"lvl1pPr" if in_default_text_style => in_level_one = true,
                b"defRPr" if in_default_paragraph => {
                    default_paragraph_tag = get_attr_str(element, b"lang");
                }
                b"defRPr" if in_level_one => level_one_tag = get_attr_str(element, b"lang"),
                _ => {}
            },
            Ok(Event::Empty(ref element)) if element.local_name().as_ref() == b"defRPr" => {
                if in_default_paragraph {
                    default_paragraph_tag = get_attr_str(element, b"lang");
                } else if in_level_one {
                    level_one_tag = get_attr_str(element, b"lang");
                }
            }
            Ok(Event::End(ref element)) => match element.local_name().as_ref() {
                b"defPPr" => in_default_paragraph = false,
                b"lvl1pPr" => in_level_one = false,
                b"defaultTextStyle" => break,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    [default_paragraph_tag, level_one_tag]
        .iter()
        .flatten()
        .find_map(|tag| crate::ir::DocumentLanguage::from_office_tag(tag))
}

pub(super) fn parse_relationships_xml(xml: &str) -> HashMap<String, Relationship> {
    crate::parser::xml_util::parse_relationships(xml)
        .into_iter()
        .map(|entry| {
            (
                entry.id,
                Relationship {
                    target: entry.target,
                    rel_type: entry.rel_type,
                },
            )
        })
        .collect()
}

pub(super) fn parse_rels_xml(xml: &str) -> HashMap<String, String> {
    parse_relationships_xml(xml)
        .into_iter()
        .map(|(id, rel)| (id, rel.target))
        .collect()
}

pub(super) fn load_theme<R: Read + std::io::Seek>(
    rel_map: &HashMap<String, String>,
    archive: &mut ZipArchive<R>,
) -> ThemeData {
    let theme_target = rel_map.values().find(|target| target.contains("theme"));
    let Some(target) = theme_target else {
        return ThemeData::default();
    };

    let theme_path: String = if let Some(stripped) = target.strip_prefix('/') {
        stripped.to_string()
    } else {
        format!("ppt/{target}")
    };

    let Ok(theme_xml) = read_zip_entry(archive, &theme_path) else {
        return ThemeData::default();
    };

    let mut theme: ThemeData = parse_theme_xml(&theme_xml);
    theme.part = theme_path;
    theme.script_fonts = Some(parse_theme_script_fonts(&theme_xml));
    theme
}

/// The theme a slide master names, if it names one that can be read.
pub(super) fn load_master_theme<R: Read + std::io::Seek>(
    master_path: &str,
    archive: &mut ZipArchive<R>,
) -> Option<ThemeData> {
    let rels = read_zip_entry(archive, &rels_path_for(master_path)).ok()?;
    let theme = parse_relationships_xml(&rels)
        .into_values()
        .find(|relationship| {
            relationship
                .rel_type
                .as_deref()
                .is_some_and(|kind| kind.ends_with("/theme"))
        })?;
    let directory = master_path.rsplit_once('/').map_or("", |(path, _)| path);
    let path = resolve_relative_path(directory, &theme.target);
    let xml = read_zip_entry(archive, &path).ok()?;
    let mut theme: ThemeData = parse_theme_xml(&xml);
    theme.part = path;
    theme.script_fonts = Some(parse_theme_script_fonts(&xml));
    Some(theme)
}

/// Color map of one of the presentation's slide masters.
///
/// `ppt/tableStyles.xml` is a presentation-level part with no master of its
/// own, yet the scheme names its styles use (`bg1`, `tx1`) only reach a theme
/// color through a `<p:clrMap>`. Without one, a built-in style's white header
/// text stays unresolved and the row renders in the default black.
///
/// `rel_map` is a `HashMap`, whose iteration order is unspecified, so the
/// lowest-sorting target is taken rather than whichever the table yields
/// first — an arbitrary pick would make the chosen master vary between runs.
///
/// Only for slides without a master of their own that can be read; the others
/// take their master's (see `MasterTheme`).
pub(super) fn load_master_color_map<R: Read + std::io::Seek>(
    rel_map: &HashMap<String, String>,
    archive: &mut ZipArchive<R>,
) -> ColorMapData {
    let Some(target) = rel_map
        .values()
        .filter(|target| target.contains("slideMaster"))
        .min()
    else {
        return default_color_map();
    };

    let master_path: String = if let Some(stripped) = target.strip_prefix('/') {
        stripped.to_string()
    } else {
        format!("ppt/{target}")
    };

    match read_zip_entry(archive, &master_path) {
        Ok(master_xml) => parse_master_color_map(&master_xml),
        Err(_) => default_color_map(),
    }
}

/// Load and parse `ppt/tableStyles.xml` from the archive.
/// Returns an empty map if the file is missing.
pub(super) fn load_table_styles<R: Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
    theme: &ThemeData,
    color_map: &ColorMapData,
) -> table_styles::TableStyleMap {
    let mut styles = match read_zip_entry(archive, "ppt/tableStyles.xml") {
        Ok(xml) => table_styles::parse_table_styles_xml(&xml, theme, color_map),
        Err(_) => table_styles::TableStyleMap::new(),
    };
    // Built-in styles are referenced by GUID without a definition in the
    // file; add generated definitions for the ones we support.
    table_styles::add_builtin_table_styles(&mut styles, theme, color_map);
    styles
}

pub(super) fn resolve_relative_path(base_dir: &str, relative: &str) -> String {
    crate::parser::xml_util::resolve_relative_path(base_dir, relative)
}

fn image_format_from_ext(path: &str) -> Option<ImageFormat> {
    let lower: String = path.to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some(ImageFormat::Png)
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some(ImageFormat::Jpeg)
    } else if lower.ends_with(".gif") {
        Some(ImageFormat::Gif)
    } else if lower.ends_with(".bmp") {
        Some(ImageFormat::Bmp)
    } else if lower.ends_with(".tiff") || lower.ends_with(".tif") {
        Some(ImageFormat::Tiff)
    } else if lower.ends_with(".svg") {
        Some(ImageFormat::Svg)
    } else {
        None
    }
}

fn normalize_slide_image_asset(target: &str, data: Vec<u8>) -> (Vec<u8>, SlideImageSource) {
    if let Some(format) = image_format_from_ext(target) {
        if format == ImageFormat::Svg {
            return (data, SlideImageSource::Supported(format));
        }
        return match crate::parser::drawingml::validated_raster_format(&data) {
            Some(actual_format) => (data, SlideImageSource::Supported(actual_format)),
            None => (data, SlideImageSource::Unsupported),
        };
    }

    if target.to_ascii_lowercase().ends_with(".emf")
        && let Some(svg) = crate::parser::emf::convert_emf_to_svg(&data)
    {
        return (svg, SlideImageSource::Supported(ImageFormat::Svg));
    }

    match crate::parser::drawingml::validated_raster_format(&data) {
        Some(format) => (data, SlideImageSource::Supported(format)),
        None => (data, SlideImageSource::Unsupported),
    }
}

fn is_image_relationship(rel_type: Option<&str>, target: &str) -> bool {
    target.to_ascii_lowercase().ends_with(".emf")
        || image_format_from_ext(target).is_some()
        || rel_type.is_some_and(|rel_type| {
            let lower: String = rel_type.to_ascii_lowercase();
            lower.contains("/image") || lower.contains("hdphoto")
        })
}
