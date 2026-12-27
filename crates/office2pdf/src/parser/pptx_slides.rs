use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

use super::compound_line::{CompoundLine, compound_line, split_compound_lines};
use super::custom_geometry::{GeometryTextRect, PaintedPath};
use super::duotone::{PictureTones, duotone, read_duotone, recolor};
use super::effects::{mirror_effects, read_effects_and_overlay, wrap_in_effects};
use super::group_frame::{GroupFrame, Placement, place_in_groups};
use super::package::{
    load_chart_data, load_slide_images, load_smartart_data, resolve_layout_master_paths,
    scan_chart_refs,
};
use super::placeholders::{PlaceholderGeometryMap, PlaceholderPosition};
use super::preset_geometry::{
    GeometrySource, ResolvedGeometry, evaluate_preset, flip_subpaths, flip_text_rect, paint_paths,
    resolve_paths, resolve_preset,
};
use super::scene3d::{
    DiagramView, Scene3d, SceneFrame, effect_style_scene, show_scene_with_front, show_shape_scene,
    show_text_scene,
};
use super::style_picture::{ThemePictures, add_theme_pictures, is_themes, style_picture};
use super::text_paint::{cast_effects, fill_with_gradient, leave_unfilled, outline_glyphs};
use super::text_warp::{TextWarp, turn_text, warp_text};
use super::theme::{keeps_to_page, resolve_effects_ref, resolve_theme_line_color};
use super::tiled_fill::{PictureTile, multiply_picture, read_tile, repeat_picture};
use super::turned_fill::{PlacedFill, keep_patterns_upright, turned_box};
use super::*;
use crate::config::SlideMoment;
use crate::ir::{Effects, ImageBytes, Subpath};
use crate::parser::drawingml::ImageColorChange;
use crate::parser::xml_util::OOXML_XML_VERSION;

// ── Slide inheritance chain ─────────────────────────────────────────────

/// Resolved XML content and color maps for the master -> layout -> slide chain.
struct SlideInheritanceChain {
    slide_xml: String,
    color_map: ColorMapData,
    layout_path: Option<String>,
    layout_xml: Option<String>,
    master_path: Option<String>,
    master_xml: Option<String>,
    master_text_styles: PptxMasterTextStyles,
}

/// Build the full inheritance chain by reading master/layout/slide XML and
/// resolving each layer's effective color map from a single master base.
fn resolve_inheritance_chain<R: Read + std::io::Seek>(
    slide_path: &str,
    (layout_path, master_path): (Option<String>, Option<String>),
    theme: &ThemeData,
    presentation_xml: &str,
    choices: SlideChoices,
    archive: &mut ZipArchive<R>,
) -> Result<SlideInheritanceChain, ConvertError> {
    let slide_xml: String = read_zip_entry(archive, slide_path)?;
    let extended_charts: Vec<String> =
        super::package::drawn_extended_charts(slide_path, &slide_xml, archive);
    let read_layer = |xml: &str, extended_charts: &[String]| -> Result<String, ConvertError> {
        let xml = super::compatibility::select_alternate_content_with(xml, extended_charts)?;
        Ok(if choices.include_hidden_objects {
            super::shapes::show_hidden_drawings(&xml)
        } else {
            xml.into_owned()
        })
    };
    let slide_xml = read_layer(&slide_xml, &extended_charts)?;

    let master_xml: Option<String> = master_path
        .as_ref()
        .and_then(|path| read_zip_entry(archive, path).ok());
    let layout_xml: Option<String> = layout_path
        .as_ref()
        .and_then(|path| read_zip_entry(archive, path).ok());

    let master_xml = master_xml.map(|xml| read_layer(&xml, &[])).transpose()?;
    let layout_xml = layout_xml.map(|xml| read_layer(&xml, &[])).transpose()?;

    let master_color_map: ColorMapData = master_xml
        .as_deref()
        .map(parse_master_color_map)
        .unwrap_or_else(default_color_map);
    // One map colors the whole slide, what it takes from its layout and master
    // included: its own, else its layout's, else its master's.
    let color_map: ColorMapData = resolve_effective_color_map(
        &slide_xml,
        &layout_xml.as_deref().map_or_else(
            || master_color_map.clone(),
            |xml| resolve_effective_color_map(xml, &master_color_map),
        ),
    );
    let mut master_text_styles: PptxMasterTextStyles = master_xml
        .as_deref()
        .map(|xml| parse_master_text_styles(xml, theme, &color_map))
        .unwrap_or_default();
    master_text_styles.other = parse_default_text_style(presentation_xml, theme, &color_map);

    Ok(SlideInheritanceChain {
        slide_xml,
        color_map,
        layout_path,
        layout_xml,
        master_path,
        master_xml,
        master_text_styles,
    })
}

/// Parse the shapes of an inheritance layer (master or layout), which takes
/// everything but its own parts from the slide.
/// Broken layers are non-fatal and silently return empty results.
fn parse_layer_elements<R: Read + std::io::Seek>(
    (path, xml): (&str, &str),
    label: &str,
    links: Option<&super::links::PartLinks<'_>>,
    slide: &SlideParseContext<'_>,
    archive: &mut ZipArchive<R>,
) -> ParsedSlidePart {
    let mut images: SlideImageMap = load_slide_images(path, archive);
    add_theme_pictures(&mut images, slide.theme, archive);
    let ctx = SlideParseContext {
        images: &images,
        warning_context: label,
        links,
        ..*slide
    };
    // Skip placeholder shapes in master/layout layers.
    parse_slide_xml_inner(xml, &ctx, true, None).unwrap_or_default()
}

// ── Embedded object helpers ─────────────────────────────────────────────

/// The shapes of each diagram on the slide, by its data relationship, in the
/// slide's order.
fn collect_smartart_elements<R: Read + std::io::Seek>(
    chain: &SlideInheritanceChain,
    slide_path: &str,
    archive: &mut ZipArchive<R>,
    theme: &ThemeData,
    choices: SlideChoices,
    slide_size: PageSize,
    warnings: &mut Vec<ConvertWarning>,
) -> Vec<(String, Vec<FixedElement>)> {
    let smartart_refs = smartart::scan_smartart_refs(&chain.slide_xml);
    if smartart_refs.is_empty() {
        return Vec::new();
    }

    let smartart_data = load_smartart_data(slide_path, archive);
    let mut diagrams: Vec<(String, Vec<FixedElement>)> = Vec::new();
    for sa_ref in &smartart_refs {
        // The plain node list is for diagrams nothing else can place.
        let mut shapes: Vec<FixedElement> = super::diagrams::diagram_elements(
            slide_path,
            archive,
            sa_ref,
            theme,
            &chain.color_map,
            choices,
        );
        if shapes.is_empty()
            && let Some(items) = smartart_data.get(&sa_ref.data_rid)
        {
            shapes.push(FixedElement {
                x: emu_to_pt(sa_ref.x),
                y: emu_to_pt(sa_ref.y),
                width: emu_to_pt(sa_ref.cx),
                height: emu_to_pt(sa_ref.cy),
                kind: FixedElementKind::SmartArt(SmartArt {
                    items: items.clone(),
                }),
            });
        } else if let Some(items) = smartart_data.get(&sa_ref.data_rid) {
            let hidden = super::diagrams::items_left_out(&shapes, items);
            if choices.include_hidden_objects && !hidden.is_empty() {
                shapes.push(super::diagrams::list_beside(sa_ref, slide_size, hidden));
            } else if !hidden.is_empty() {
                warnings.push(ConvertWarning::ParseSkipped {
                    format: "PPTX".to_string(),
                    reason: format!(
                        "{} of {} items of a SmartArt diagram, which its layout does not show; \
                         --include-hidden-objects prints them",
                        hidden.len(),
                        items.len()
                    ),
                });
            }
        }
        diagrams.push((sa_ref.data_rid.clone(), shapes));
    }
    diagrams
}

/// The relationship by which a diagram's data part names its cached drawing.
pub(super) fn extract_data_model_ext_rel_id(data_xml: &str) -> Option<String> {
    let mut reader = Reader::from_str(data_xml);
    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e)) | Ok(Event::Start(ref e))
                if e.local_name().as_ref() == b"dataModelExt" =>
            {
                return e.attributes().flatten().find_map(|attr| {
                    (attr.key.local_name().as_ref() == b"relId")
                        .then(|| attr.normalized_value(OOXML_XML_VERSION).ok())
                        .flatten()
                        .map(|v| v.to_string())
                });
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// Parse the SmartArt drawing cache's `<dsp:sp>` shapes with the same
/// DrawingML shape/text pipeline as ordinary slide shapes. The cache uses the
/// same coordinate space as the frame extent, so its local offsets add
/// directly to the frame origin.
pub(super) fn parse_smartart_drawing(
    drawing_xml: &str,
    theme: &ThemeData,
    color_map: &ColorMapData,
    images: &SlideImageMap,
    (frame_x_pt, frame_y_pt): (f64, f64),
    view: Option<&DiagramView>,
    choices: SlideChoices,
) -> Vec<FixedElement> {
    let mut defaults = PptxTextBodyStyleDefaults::default();
    // PowerPoint states it in every drawing it caches.
    defaults.default_run.pair_kerning = Some(super::theme::BUILT_IN_KERNING);
    let Ok((mut elements, _warnings)) = parse_drawing(
        drawing_xml,
        theme,
        color_map,
        images,
        choices,
        &defaults,
        view,
    ) else {
        return Vec::new();
    };
    for element in &mut elements {
        element.x += frame_x_pt;
        element.y += frame_y_pt;
        set_natural_lines(element);
    }
    elements
}

/// Make the lines of the text in `element` as high as their fonts are.
fn set_natural_lines(element: &mut FixedElement) {
    match &mut element.kind {
        FixedElementKind::TextBox(text_box) => {
            if let Some(body) = &mut text_box.powerpoint {
                body.natural_lines = true;
            }
        }
        FixedElementKind::Projected(projected) => set_natural_lines(&mut projected.element),
        FixedElementKind::Warped(warped) => set_natural_lines(&mut warped.element),
        FixedElementKind::Effected(effected) => {
            let parts = effected.body.iter_mut().chain(&mut effected.text);
            parts.for_each(set_natural_lines);
        }
        _ => {}
    }
}

pub(super) fn parse_cached_drawing(
    drawing_xml: &str,
    theme: &ThemeData,
    color_map: &ColorMapData,
    images: &SlideImageMap,
    choices: SlideChoices,
) -> Result<(Vec<FixedElement>, Vec<ConvertWarning>), ConvertError> {
    let defaults = PptxTextBodyStyleDefaults::default();
    parse_drawing(
        drawing_xml,
        theme,
        color_map,
        images,
        choices,
        &defaults,
        None,
    )
}

fn parse_drawing(
    drawing_xml: &str,
    theme: &ThemeData,
    color_map: &ColorMapData,
    images: &SlideImageMap,
    choices: SlideChoices,
    text_defaults: &PptxTextBodyStyleDefaults,
    diagram_view: Option<&DiagramView>,
) -> Result<(Vec<FixedElement>, Vec<ConvertWarning>), ConvertError> {
    let selected_xml = super::compatibility::select_alternate_content(drawing_xml)?;
    let shown_xml: Cow<'_, str> = if choices.include_hidden_objects {
        Cow::Owned(super::shapes::show_hidden_drawings(&selected_xml))
    } else {
        selected_xml
    };
    let (drawing_xml, mut preset_warnings) =
        super::cached_presets::expand_cached_presets(&shown_xml)?;
    let table_styles: table_styles::TableStyleMap = table_styles::TableStyleMap::new();
    let background: ResolvedBackground = ResolvedBackground::default();
    let ctx = SlideParseContext {
        images,
        slide_number: 1,
        theme,
        color_map,
        warning_context: "SmartArt drawing cache",
        inherited_text_body_defaults: text_defaults,
        table_text_defaults: text_defaults,
        table_styles: &table_styles,
        default_text_size_pt: None,
        background: &background,
        links: None,
        groups: &[],
        diagram_view,
        prints_unplaced: true,
        choices,
    };
    let parsed: ParsedSlidePart = parse_slide_xml_inner(&drawing_xml, &ctx, false, None)?;
    preset_warnings.extend(parsed.warnings);
    Ok((parsed.elements, preset_warnings))
}

fn apply_cached_text_transform(
    elements: Vec<FixedElement>,
    transform: Option<CachedTextTransform>,
    shape_rotation_deg: Option<f64>,
) -> Vec<FixedElement> {
    let Some(transform) = transform.filter(|value| value.cx > 0 && value.cy > 0) else {
        return elements;
    };
    let mut result = Vec::new();
    for mut element in elements {
        if let FixedElementKind::TextBox(text_box) = &mut element.kind {
            // SmartArt saves the text rectangle independently of its outline.
            // Keep the original background at its full extent before moving text.
            let mut background = text_box.clone();
            background.content.clear();
            result.push(FixedElement {
                x: element.x,
                y: element.y,
                width: element.width,
                height: element.height,
                kind: FixedElementKind::TextBox(background),
            });
            text_box.fill = None;
            text_box.stroke = None;
            text_box.shape_kind = None;
            // txXfrm rotation is relative to the outline; diagram labels
            // commonly cancel a rotated shape to remain upright.
            text_box.shape_rotation_deg =
                if transform.rotation_deg.is_some() || shape_rotation_deg.is_some() {
                    Some(
                        (shape_rotation_deg.unwrap_or_default()
                            + transform.rotation_deg.unwrap_or_default())
                        .rem_euclid(360.0),
                    )
                } else {
                    None
                };
            element.x = emu_to_pt(transform.x);
            element.y = emu_to_pt(transform.y);
            element.width = emu_to_pt(transform.cx);
            element.height = emu_to_pt(transform.cy);
        }
        result.push(element);
    }
    result
}

/// Collect Chart elements referenced by the slide XML.
fn collect_chart_elements<R: Read + std::io::Seek>(
    slide_xml: &str,
    slide_path: &str,
    archive: &mut ZipArchive<R>,
    theme: &ThemeData,
    color_map: &ColorMapData,
    choices: SlideChoices,
) -> Vec<(String, Vec<FixedElement>)> {
    let chart_refs = scan_chart_refs(slide_xml);
    if chart_refs.is_empty() {
        return Vec::new();
    }

    let absent_is_true: bool = !crate::parser::chart_style::written_before_office_2010(
        &read_zip_entry(archive, "docProps/app.xml").unwrap_or_default(),
    );
    let chart_data = load_chart_data(slide_path, archive, theme, color_map, absent_is_true);
    let mut charts: Vec<(String, Vec<FixedElement>)> = Vec::new();
    for c_ref in &chart_refs {
        let mut elements: Vec<FixedElement> = Vec::new();
        // PowerPoint draws nothing for a chart without a series.
        let Some((chart, picture)) = chart_data
            .get(&c_ref.chart_rid)
            .filter(|(chart, _)| !chart.series.is_empty() || chart.ex_plot.is_some())
        else {
            continue;
        };
        let (x, y): (f64, f64) = (emu_to_pt(c_ref.x), emu_to_pt(c_ref.y));
        let (width, height): (f64, f64) = (emu_to_pt(c_ref.cx), emu_to_pt(c_ref.cy));
        if let Some((part, fill)) = picture
            && let (Some(behind), _) = build_background_image_element(
                &BackgroundPicture {
                    layer_path: part.clone(),
                    fill: fill.clone(),
                    placeholder_color: None,
                },
                PageSize { width, height },
                theme,
                color_map,
                archive,
            )
        {
            elements.push(FixedElement { x, y, ..behind });
        }
        let mut chart: Chart = chart.clone();
        chart.axis_details.windows_worksheet = true;
        chart.axis_details.absent_is_true = absent_is_true;
        chart.axis_details.whole_names =
            choices.include_hidden_objects || choices.print_full_chart_text;
        elements.push(FixedElement {
            x,
            y,
            width,
            height,
            kind: FixedElementKind::Chart(Box::new(chart)),
        });
        charts.push((c_ref.chart_rid.clone(), elements));
    }
    charts
}

// ── Background resolution ───────────────────────────────────────────────

/// Resolved slide background: an optional solid color and gradient, plus an
/// optional picture fill, and that fill laid over the page once it is.
#[derive(Default)]
pub(super) struct ResolvedBackground {
    color: Option<Color>,
    gradient: Option<GradientFill>,
    image: Option<BackgroundPicture>,
    painted: Option<FixedElement>,
}

/// Resolve the slide background by checking slide -> layout -> master in
/// order. Within a layer, a `<p:bgPr>` gradient wins over a solid fill, then
/// a picture fill, then `<p:bgRef>` theme references resolved through the
/// theme fill style lists. The first layer with a resolvable background wins.
fn resolve_slide_background(
    chain: &SlideInheritanceChain,
    slide_path: &str,
    theme: &ThemeData,
) -> ResolvedBackground {
    let color_map = &chain.color_map;
    let layers: [(Option<&str>, &str); 3] = [
        (Some(chain.slide_xml.as_str()), slide_path),
        (
            chain.layout_xml.as_deref(),
            chain.layout_path.as_deref().unwrap_or(""),
        ),
        (
            chain.master_xml.as_deref(),
            chain.master_path.as_deref().unwrap_or(""),
        ),
    ];

    for (layer_xml, layer_path) in layers {
        let Some(xml) = layer_xml else { continue };

        if let Some(gradient) = parse_background_gradient(xml, theme, color_map) {
            return ResolvedBackground {
                color: gradient.stops.first().map(|s| s.color),
                gradient: Some(gradient),
                ..ResolvedBackground::default()
            };
        }
        if let Some(color) = parse_background_paint(xml, theme, color_map) {
            // The page is white behind a translucent background.
            let color: Option<Color> = color.color.map(|paint| match color.alpha {
                Some(alpha) => over_white(paint, alpha),
                None => paint,
            });
            return ResolvedBackground {
                color,
                ..ResolvedBackground::default()
            };
        }
        if let Some(fill) = parse_background_blip_fill(xml) {
            return ResolvedBackground {
                image: Some(BackgroundPicture {
                    layer_path: layer_path.to_string(),
                    fill: fill.to_string(),
                    placeholder_color: None,
                }),
                ..ResolvedBackground::default()
            };
        }
        if let Some((fill, colored)) = parse_background_picture_ref(xml, theme, color_map)
            && let Some(fill) = parse_background_blip_fill(&fill)
        {
            return ResolvedBackground {
                image: Some(BackgroundPicture {
                    layer_path: theme.part.clone(),
                    fill: fill.to_string(),
                    placeholder_color: colored.colors.get("phClr").copied(),
                }),
                ..ResolvedBackground::default()
            };
        }
        if let Some((color, gradient)) = parse_background_ref(xml, theme, color_map) {
            return ResolvedBackground {
                color,
                gradient,
                ..ResolvedBackground::default()
            };
        }
    }

    // Without a word on the background PowerPoint paints the page with the
    // slide's own first background colour.
    ResolvedBackground {
        color: super::theme::resolve_scheme_color(theme, color_map, "bg1"),
        ..ResolvedBackground::default()
    }
}

fn over_white(color: Color, alpha: f64) -> Color {
    let alpha: f64 = alpha.clamp(0.0, 1.0);
    let mix = |channel: u8| (f64::from(channel) * alpha + 255.0 * (1.0 - alpha)).round() as u8;
    Color::new(mix(color.r), mix(color.g), mix(color.b))
}

/// A picture-fill background, by the part that names its picture.
#[derive(Clone)]
pub(super) struct BackgroundPicture {
    layer_path: String,
    /// The `<a:blipFill>` as written.
    fill: String,
    /// The colour a theme reference gives a fill of the theme's.
    placeholder_color: Option<Color>,
}

/// The picture a picture-fill background paints over its page, as a shape of
/// the page's size with that fill would.
fn build_background_image_element<R: Read + std::io::Seek>(
    background: &BackgroundPicture,
    slide_size: PageSize,
    theme: &ThemeData,
    color_map: &ColorMapData,
    archive: &mut ZipArchive<R>,
) -> (Option<FixedElement>, Vec<ConvertWarning>) {
    let images: SlideImageMap = load_slide_images(&background.layer_path, archive);
    let colored: Option<ThemeData> = background.placeholder_color.map(|color| {
        let mut theme: ThemeData = theme.clone();
        theme.colors.insert("phClr".to_string(), color);
        theme
    });
    let defaults = PptxTextBodyStyleDefaults::default();
    let ctx = SlideParseContext {
        images: &images,
        slide_number: 1,
        theme: colored.as_ref().unwrap_or(theme),
        color_map,
        warning_context: "background",
        inherited_text_body_defaults: &defaults,
        table_text_defaults: &defaults,
        table_styles: &table_styles::TableStyleMap::new(),
        default_text_size_pt: None,
        background: &ResolvedBackground::default(),
        links: None,
        groups: &[],
        diagram_view: None,
        prints_unplaced: false,
        choices: SlideChoices::default(),
    };
    let emu = |length: f64| (length * 12_700.0).round() as i64;
    let page: String = format!(
        r#"<r><p:sp><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="rect"/>{}</p:spPr></p:sp></r>"#,
        emu(slide_size.width),
        emu(slide_size.height),
        background.fill,
    );
    let parsed = parse_slide_xml_inner(&page, &ctx, false, None).unwrap_or_default();
    let picture = parsed
        .elements
        .into_iter()
        .find(|element| matches!(element.kind, FixedElementKind::Image(_)));
    (picture, parsed.warnings)
}

// ── Public entry point ──────────────────────────────────────────────────

/// Whether a slide's or layout's root element keeps the shapes of the parts
/// behind it (`showMasterSp`, on unless it says otherwise).
fn shows_master_shapes(xml: &str) -> bool {
    let mut reader: Reader<&[u8]> = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                return get_attr_str(e, b"showMasterSp")
                    .is_none_or(|value| value != "0" && value != "false");
            }
            Ok(Event::Eof) | Err(_) => return true,
            _ => {}
        }
    }
}

/// True when the slide's root `<p:sld>` element carries `show="0"` or
/// `show="false"` — PowerPoint omits such hidden slides from PDF export.
pub(super) fn is_hidden_slide(slide_xml: &str) -> bool {
    let mut reader: Reader<&[u8]> = Reader::from_str(slide_xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                return e.local_name().as_ref() == b"sld"
                    && get_attr_str(e, b"show").is_some_and(|v| v == "0" || v == "false");
            }
            Ok(Event::Eof) | Err(_) => return false,
            _ => {}
        }
    }
}

/// Parse a single slide from the archive, returning a Page or an error.
/// Returns `Ok(None)` for hidden slides when `include_hidden_slides` is false,
/// which matches PowerPoint's default PDF export behavior.
///
/// Resolves the inheritance chain (slide -> layout -> master) and
/// prepends master/layout elements behind slide elements.
pub(super) fn parse_single_slide<R: Read + std::io::Seek>(
    slide_path: &str,
    slide_label: &str,
    slide_number: u32,
    slide_size: PageSize,
    presentation: &PresentationResources<'_>,
    archive: &mut ZipArchive<R>,
    include_hidden_slides: bool,
) -> Result<Option<(Page, Vec<ConvertWarning>)>, ConvertError> {
    let PresentationResources {
        theme,
        table_styles,
        default_text_size_pt,
        presentation_xml,
        deck,
        master_themes,
        choices,
    } = *presentation;
    let part_paths = resolve_layout_master_paths(slide_path, archive);
    let master_theme = part_paths
        .1
        .as_deref()
        .and_then(|path| master_themes.get(path, archive, !choices.true_effect_colors));
    let theme = master_theme
        .as_deref()
        .map_or(theme, |master| &master.theme);
    let chain: SlideInheritanceChain = resolve_inheritance_chain(
        slide_path,
        part_paths,
        theme,
        presentation_xml,
        choices,
        archive,
    )?;
    let master_table_styles = master_theme
        .as_deref()
        .map(|master| master.table_styles(&chain.color_map, archive));
    let table_styles = master_table_styles.as_deref().unwrap_or(table_styles);

    if !include_hidden_slides && is_hidden_slide(&chain.slide_xml) {
        tracing::debug!(slide = slide_label, "skipping hidden slide");
        return Ok(None);
    }

    let mut background: ResolvedBackground = resolve_slide_background(&chain, slide_path, theme);
    let mut warnings: Vec<ConvertWarning> = Vec::new();
    if let Some(picture) = &background.image {
        (background.painted, warnings) =
            build_background_image_element(picture, slide_size, theme, &chain.color_map, archive);
    }

    // Each layer resolves its click actions through its own relationships,
    // on the page this slide prints on (issue #2473).
    let page: usize = deck.page_by_slide.get(slide_path).copied().unwrap_or(0);
    let part_links = |path: &str, archive: &mut ZipArchive<R>| {
        super::links::PartLinks::new(path, &read_part_relationships(path, archive), deck, page)
    };
    let slide_links = part_links(slide_path, archive);
    let layout_links = chain
        .layout_path
        .as_deref()
        .map(|path| part_links(path, archive));
    let master_links = chain
        .master_path
        .as_deref()
        .map(|path| part_links(path, archive));

    let mut slide_images: SlideImageMap = load_slide_images(slide_path, archive);
    add_theme_pictures(&mut slide_images, theme, archive);

    let mut placeholder_geometry: PlaceholderGeometryMap = PlaceholderGeometryMap::build(
        chain.layout_xml.as_deref(),
        chain.master_xml.as_deref(),
        theme,
        &chain.color_map,
        chain.master_text_styles.clone(),
    );

    for (path, xml, is_master) in [
        (&chain.layout_path, &chain.layout_xml, false),
        (&chain.master_path, &chain.master_xml, true),
    ] {
        if let (Some(path), Some(xml)) = (path, xml)
            && xml.contains("buBlip")
        {
            placeholder_geometry
                .resolve_bullet_pictures(is_master, &load_slide_images(path, archive));
        }
        // The pictures that fill a placeholder go to the slide's own copy.
        if let Some(path) = path
            && let Some(layer) = placeholder_geometry.name_fill_pictures(is_master)
        {
            let pictures = load_slide_images(path, archive);
            slide_images
                .extend((pictures.into_iter()).map(|(id, asset)| (format!("{layer}{id}"), asset)));
        }
    }

    let slide_ctx = SlideParseContext {
        images: &slide_images,
        slide_number,
        theme,
        color_map: &chain.color_map,
        warning_context: slide_label,
        inherited_text_body_defaults: &chain.master_text_styles.other,
        table_text_defaults: &chain.master_text_styles.table,
        table_styles,
        default_text_size_pt,
        background: &background,
        links: Some(&slide_links),
        groups: &[],
        diagram_view: None,
        prints_unplaced: false,
        choices,
    };
    let slide_part: ParsedSlidePart =
        parse_slide_xml_with_links(&chain.slide_xml, &slide_ctx, Some(&placeholder_geometry))?;
    warnings.extend(slide_part.warnings);

    let mut elements: Vec<FixedElement> = Vec::new();
    let mut links: Vec<crate::ir::LinkArea> = Vec::new();
    // `showMasterSp="0"` leaves out the shapes behind a part: the layout's and
    // the master's for a slide, the master's for a layout.
    let slide_shows_master: bool = shows_master_shapes(&chain.slide_xml);

    // Master layer (bottom)
    if slide_shows_master
        && chain.layout_xml.as_deref().is_none_or(shows_master_shapes)
        && let Some(ref path) = chain.master_path
        && let Some(ref xml) = chain.master_xml
    {
        let master_label: String = format!("{slide_label} master");
        let master_part: ParsedSlidePart = parse_layer_elements(
            (path, xml),
            &master_label,
            master_links.as_ref(),
            &slide_ctx,
            archive,
        );
        elements.extend(master_part.elements);
        warnings.extend(master_part.warnings);
        links.extend(master_part.links);
    }

    // Layout layer (middle)
    if slide_shows_master
        && let Some(ref path) = chain.layout_path
        && let Some(ref xml) = chain.layout_xml
    {
        let layout_label: String = format!("{slide_label} layout");
        let layout_part: ParsedSlidePart = parse_layer_elements(
            (path, xml),
            &layout_label,
            layout_links.as_ref(),
            &slide_ctx,
            archive,
        );
        elements.extend(layout_part.elements);
        warnings.extend(layout_part.warnings);
        links.extend(layout_part.links);
    }

    // Slide layer (top)
    let slide_from: usize = elements.len();
    elements.extend(slide_part.elements);
    links.extend(slide_part.links);

    // A diagram or a chart stands in front of the shapes before it and behind
    // those after it. One in a group has no place of its own and stays in
    // front.
    let diagrams = collect_smartart_elements(
        &chain,
        slide_path,
        archive,
        theme,
        choices,
        slide_size,
        &mut warnings,
    );
    let charts = collect_chart_elements(
        &chain.slide_xml,
        slide_path,
        archive,
        theme,
        &chain.color_map,
        choices,
    );
    let mut slot_is_taken: Vec<bool> = vec![false; slide_part.frame_slots.len()];
    let mut frames: Vec<(usize, Vec<FixedElement>)> = diagrams
        .into_iter()
        .chain(charts)
        .map(|(rid, shapes)| {
            // Two frames may show one part, each at its own place.
            let place = slide_part
                .frame_slots
                .iter()
                .zip(&slot_is_taken)
                .position(|((of, _), is_taken)| *of == rid && !is_taken);
            if let Some(place) = place {
                slot_is_taken[place] = true;
            }
            (place.unwrap_or(usize::MAX), shapes)
        })
        .collect();
    frames.sort_by_key(|(place, _)| *place);
    // The last one goes in first, so the places of the others hold.
    for (place, shapes) in frames.into_iter().rev() {
        let slot: usize = slide_part
            .frame_slots
            .get(place)
            .map_or(elements.len(), |(_, before)| {
                (slide_from + before).min(elements.len())
            });
        elements.splice(slot..slot, shapes);
    }

    // Slide show ink lies over everything else.
    elements.extend(super::vml::ink_elements(slide_path, archive));

    if let Some(element) = background.painted {
        // Picture-fill backgrounds render as a full-page image behind
        // everything else on the slide.
        elements.insert(0, element);
    }

    Ok(Some((
        Page::Fixed(FixedPage {
            size: slide_size,
            elements,
            background_color: background.color,
            background_gradient: background
                .gradient
                .map(|gradient| gradient.laid_out(slide_size.width, slide_size.height)),
            links,
        }),
        warnings,
    )))
}

/// The `.rels` part beside `part_path` (`ppt/slides/_rels/slide1.xml.rels`),
/// or an empty string when the part has none.
fn read_part_relationships<R: Read + std::io::Seek>(
    part_path: &str,
    archive: &mut ZipArchive<R>,
) -> String {
    let (dir, file) = part_path.rsplit_once('/').unwrap_or(("", part_path));
    let rels_path: String = if dir.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{dir}/_rels/{file}.rels")
    };
    read_zip_entry(archive, &rels_path).unwrap_or_default()
}

fn describe_assets(assets: impl IntoIterator<Item = String>) -> String {
    assets.into_iter().collect::<Vec<_>>().join(", ")
}

fn pick_supported_asset(rid: &str, images: &SlideImageMap) -> Option<SlideImageAsset> {
    images
        .get(rid)
        .filter(|asset| asset.is_supported())
        .cloned()
}

fn select_picture_asset(
    images: &SlideImageMap,
    warning_context: &str,
    base_rid: Option<&str>,
    svg_rid: Option<&str>,
    img_layer_rids: &[String],
) -> (Option<SlideImageAsset>, Vec<ConvertWarning>) {
    let mut warnings = Vec::new();

    let unsupported_layers: Vec<String> = img_layer_rids
        .iter()
        .filter_map(|rid| images.get(rid))
        .filter(|asset| !asset.is_supported())
        .map(|asset| asset.file_name().to_string())
        .collect();
    if !unsupported_layers.is_empty() {
        warnings.push(ConvertWarning::PartialElement {
            format: "PPTX".to_string(),
            element: format!("{warning_context} picture"),
            detail: format!(
                "unsupported image layer omitted: {}",
                describe_assets(unsupported_layers)
            ),
        });
    }

    let mut selected = svg_rid
        .and_then(|rid| pick_supported_asset(rid, images))
        .or_else(|| base_rid.and_then(|rid| pick_supported_asset(rid, images)))
        .or_else(|| {
            img_layer_rids
                .iter()
                .find_map(|rid| pick_supported_asset(rid, images))
        });
    if let Some(asset) = &mut selected {
        // An SVG that cannot be drawn gives way to the bitmap kept beside it.
        if asset.is_svg()
            && let Some(twin) = base_rid
                .and_then(|rid| pick_supported_asset(rid, images))
                .filter(|twin| !twin.is_svg())
        {
            asset.data = asset.data.with_twin(twin.data);
        }
        if let Some(loss) = asset.losses.describe() {
            warnings.push(ConvertWarning::PartialElement {
                format: "PPTX".to_string(),
                element: format!("{warning_context} picture"),
                detail: format!("metafile {loss}: {}", asset.file_name()),
            });
        }
        return (selected, warnings);
    }

    let omitted_assets = svg_rid
        .into_iter()
        .chain(base_rid)
        .chain(img_layer_rids.iter().map(String::as_str))
        .filter_map(|rid| images.get(rid))
        .map(|asset| asset.file_name().to_string())
        .collect::<Vec<_>>();
    if !omitted_assets.is_empty() {
        warnings.push(ConvertWarning::UnsupportedElement {
            format: "PPTX".to_string(),
            element: format!(
                "{warning_context} image omitted: {}",
                describe_assets(omitted_assets)
            ),
        });
    }

    (None, warnings)
}

// ── State structs ───────────────────────────────────────────────────────

/// Accumulated state for a `<p:pic>` element.
#[derive(Default)]
struct PictureState {
    /// What its `<a:fillOverlay>`, or that of the shape it fills, multiplies
    /// it by.
    fill_overlay: Option<GradientFill>,
    /// The camera and solid of `<p:spPr>`.
    scene: Option<Scene3d>,
    x: i64,
    y: i64,
    cx: i64,
    cy: i64,
    has_placeholder: bool,
    /// `<p:cNvPr hidden="1">`.
    hidden: bool,
    ph_type: Option<String>,
    ph_idx: Option<String>,
    /// True when the slide itself provides `<a:xfrm>`; placeholders without
    /// one inherit geometry from the layout/master chain.
    has_explicit_xfrm: bool,
    blip_embed: Option<String>,
    /// Fill alpha from `<a:blip><a:alphaModFix amt>` (0.0-1.0).
    blip_alpha: Option<f64>,
    /// True when `<a:blip><a:grayscl/>` applies a grayscale picture effect.
    blip_grayscale: bool,
    blip_duotone: Option<[Color; 2]>,
    blip_tones: PictureTones,
    /// `<a:clrChange>`, Office's "set transparent colour".
    blip_color_change: Option<ImageColorChange>,
    /// The image fills a shape, whose line runs astride its edge; a picture's
    /// own line lies outside.
    is_shape_fill: bool,
    /// The picture has a three-dimensional form (`a:sp3d`), which PowerPoint
    /// builds from a line astride the edge too.
    is_solid: bool,
    /// The picture's `<p:style>`, for what `<p:spPr>` does not say.
    style: Option<super::picture_style::PictureStyle>,
    ln_states_width: bool,
    /// `<a:noFill/>`, for the line and for the fill, and `<a:effectLst>`.
    explicit_no_line: bool,
    explicit_no_fill: bool,
    has_direct_effect_lst: bool,
    /// The paint behind the picture, seen where the picture is transparent.
    fill: Option<Color>,
    gradient_fill: Option<GradientFill>,
    fill_alpha: Option<f64>,
    /// Preset geometry name from `<a:prstGeom prst>` ("crop to shape").
    prst_geom: Option<String>,
    /// Subpaths flattened from `<a:custGeom>`, normalized to the picture box.
    /// A picture may crop to a custom shape just as it can to a preset one
    /// (issue #872).
    custom_geometry: Vec<crate::ir::Subpath>,
    /// The same by the path that holds them, where they are painted apart.
    painted_paths: Vec<PaintedPath>,
    /// What the picture's `<a:effectLst>` states (issue #360).
    effects: Effects,
    /// The outer shadow, where the picture's own frame casts it.
    shadow: Option<Shadow>,
    /// The `<a:gd>` values inside the picture's prstGeom avLst.
    adjustments: Vec<(String, f64)>,
    in_prst_geom: bool,
    svg_blip_embed: Option<String>,
    /// Office 2021 live-feed pictures (PowerPoint Cameo) use cover sizing,
    /// unlike an ordinary DrawingML `a:stretch` picture (issue #976).
    has_live_feed_properties: bool,
    img_layer_embeds: Vec<String>,
    crop: Option<ImageCrop>,
    fill_rect: Option<crate::ir::ImageFillRect>,
    /// The margin a source crop past the picture's edges leaves empty.
    crop_margin: Option<crate::ir::ImageFillRect>,
    /// Clockwise rotation from `a:xfrm/@rot` (issue #682).
    rotation_deg: Option<f64>,
    /// Picture-frame mirrors from `a:xfrm` (issue #1017).
    flip_h: bool,
    flip_v: bool,
    in_xfrm: bool,
    in_sp_pr: bool,
    in_ln: bool,
    ln_width_emu: i64,
    ln_color: Option<Color>,
    ln_alpha: Option<f64>,
    ln_dash_style: BorderLineStyle,
    /// The `a:ln` corner join, or `None` when it names none (issue #1090).
    ln_join: Option<LineJoin>,
    /// The `a:ln` end geometry, or `None` when the element states no `cap`
    /// (issue #1682).
    ln_cap: Option<LineCap>,
    /// `cmpd`, where the line states one.
    ln_compound: Option<CompoundLine>,
}

impl PictureState {
    fn reset(&mut self) {
        *self = Self::default();
    }

    /// Take what an `<a:ln>` says of itself.
    fn start_line(&mut self, element: &BytesStart<'_>) {
        let width: Option<i64> = get_attr_i64(element, b"w");
        self.ln_states_width = width.is_some();
        self.ln_width_emu = (width.unwrap_or(DEFAULT_LINE_WIDTH_EMU)).max(HAIRLINE_WIDTH_EMU);
        self.ln_dash_style = BorderLineStyle::Solid;
        self.ln_join = None;
        self.ln_compound = compound_line(element);
        self.ln_cap = crate::parser::drawingml::line_cap(element);
    }

    fn place_in_groups(&mut self, groups: &[GroupFrame]) {
        if groups.is_empty() {
            return;
        }
        let placed = place_in_groups(
            groups,
            Placement {
                x: self.x,
                y: self.y,
                cx: self.cx,
                cy: self.cy,
                rotation_deg: self.rotation_deg,
                flip_h: self.flip_h,
                flip_v: self.flip_v,
            },
        );
        (self.x, self.y, self.cx, self.cy) = (placed.x, placed.y, placed.cx, placed.cy);
        self.rotation_deg = placed.rotation_deg;
        (self.flip_h, self.flip_v) = (placed.flip_h, placed.flip_v);
    }
}

/// Accumulated state for a `<p:graphicFrame>` element.
#[derive(Default)]
struct GraphicFrameState {
    /// `<p:cNvPr hidden="1">`.
    hidden: bool,
    x: i64,
    y: i64,
    cx: i64,
    cy: i64,
    in_xfrm: bool,
    /// The legacy VML shape an OLE object without a `p:pic` is drawn by.
    ole_shape: Option<String>,
    has_picture: bool,
}

impl GraphicFrameState {
    fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Accumulated state for a `<p:sp>` or `<p:cxnSp>` element and its nested properties.
#[derive(Debug, Clone, Copy, Default)]
struct CachedTextTransform {
    x: i64,
    y: i64,
    cx: i64,
    cy: i64,
    rotation_deg: Option<f64>,
}

struct ShapeState {
    /// A table cell's text body has a height even when it is empty.
    keeps_empty_text: bool,
    depth: usize,
    x: i64,
    y: i64,
    cx: i64,
    cy: i64,
    has_placeholder: bool,
    ph_type: Option<String>,
    ph_idx: Option<String>,
    /// True when the slide itself provides `<a:xfrm>`; placeholders without
    /// one inherit geometry from the layout/master chain.
    has_explicit_xfrm: bool,
    rotation_deg: Option<f64>,
    /// The part of the turn that its camera adds. PowerPoint turns the finished
    /// drawing by it, with a fill that otherwise keeps to the page.
    camera_turn_deg: f64,
    flip_h: bool,
    flip_v: bool,
    opacity: Option<f64>,
    /// Whether the shape's effects are drawn around its finished elements.
    is_wrapped: bool,
    /// What `<p:spPr>`'s `<a:effectLst>`, else `<p:style>`, states.
    effects: Effects,
    /// The outer shadow, where the shape's own paint casts it.
    shadow: Option<Shadow>,
    /// `<a:effectRef idx>` from `<p:style>`, resolved against the theme once
    /// the shape closes (issue #740).
    style_effect_idx: Option<i64>,
    style_effect_color: Option<Color>,
    /// Whether `<p:spPr>` stated an `<a:effectLst>` of its own. An empty one
    /// means "no effect" and must not fall through to the style reference,
    /// which an absent shadow alone cannot distinguish.
    has_direct_effect_lst: bool,
    in_sp_pr: bool,
    prst_geom: Option<String>,
    /// Subpaths flattened from `<a:custGeom>`, each normalized to the shape
    /// box. Empty when the geometry yielded nothing usable, in which case the
    /// rectangle fallback stands (issues #855, #866).
    custom_geometry: Vec<crate::ir::Subpath>,
    /// `<a:custGeom><a:rect>` text bounds, normalized to the shape box.
    custom_text_rect: Option<super::custom_geometry::GeometryTextRect>,
    fill: Option<Color>,
    gradient_fill: Option<GradientFill>,
    pattern_fill: Option<PatternFill>,
    /// The picture keeps to the page when the shape is flipped.
    blip_keeps_to_page: bool,
    /// Relationship id from an ordinary shape's `<a:blipFill>`. DrawingML
    /// permits a bitmap to paint a `<p:sp>` just as it permits solid,
    /// gradient, and pattern fills (issue #1220).
    blip_embed: Option<String>,
    /// Fill alpha from `<a:blip><a:alphaModFix amt>` (0.0-1.0).
    blip_alpha: Option<f64>,
    /// True when `<a:blip><a:grayscl/>` applies a grayscale shape-fill effect.
    blip_grayscale: bool,
    blip_duotone: Option<[Color; 2]>,
    blip_tones: PictureTones,
    /// Source crop from the shape fill's `<a:srcRect>`.
    blip_crop: Option<ImageCrop>,
    blip_fill_rect: Option<crate::ir::ImageFillRect>,
    blip_tile: Option<PictureTile>,
    /// What `<a:fillOverlay>` multiplies the fill by.
    fill_overlay: Option<GradientFill>,
    /// The margin a source crop past the image's edges leaves empty.
    blip_crop_margin: Option<crate::ir::ImageFillRect>,
    in_blip_fill: bool,
    in_xfrm: bool,
    in_text_xfrm: bool,
    cached_text_transform: Option<CachedTextTransform>,
    in_ln: bool,
    /// `a:ln/@w`, or `None` when the line states no width of its own.
    ln_width_emu: Option<i64>,
    ln_color: Option<Color>,
    ln_gradient: Option<GradientFill>,
    ln_alpha: Option<f64>,
    ln_dash_style: BorderLineStyle,
    /// The `a:ln` corner join, or `None` when it names none, in which case the
    /// `<a:lnRef>` theme line decides and DrawingML's round default backs it
    /// (issue #1090).
    ln_join: Option<LineJoin>,
    /// The `a:ln` end geometry, or `None` when the element states no `cap`, in
    /// which case the `<a:lnRef>` theme line decides and DrawingML's flat
    /// default backs it (issue #1682).
    ln_cap: Option<LineCap>,
    ln_compound: Option<CompoundLine>,
    /// Arrowhead at line start.
    head_end: ArrowHead,
    /// Arrowhead at line end.
    tail_end: ArrowHead,
    /// Preset adjustments from `<a:avLst><a:gd>`, in document order.
    adjustments: Vec<(String, f64)>,
    /// The custom geometry's paths where they differ in paint.
    painted_paths: Vec<super::custom_geometry::PaintedPath>,
    /// `<p:cNvPr hidden="1">`.
    hidden: bool,
    /// The camera and solid of `<p:spPr>`.
    scene: Option<Scene3d>,
    /// The `rot` of `<a:bodyPr>`, clockwise in degrees, which turns the text
    /// within the shape.
    text_turn_deg: f64,
    /// `<a:bodyPr fromWordArt="1">`.
    from_word_art: bool,
    /// The `<a:prstTxWarp>` of `<a:bodyPr>`.
    text_warp: Option<TextWarp>,
    /// The camera of `<a:bodyPr>`, which turns the text alone.
    text_scene: Option<Scene3d>,
    /// Fallback line color from `<p:style><a:lnRef>` scheme reference.
    style_ln_color: Option<Color>,
    /// `<a:alpha>` on that reference colour. It paints only with the line
    /// the reference colour paints (issue #2159).
    style_ln_alpha: Option<f64>,
    /// `<a:lnRef idx>` (1-based) into the theme line style list, for the
    /// fallback outline width when no explicit `<a:ln w>` is present.
    style_ln_idx: Option<usize>,
    /// Fallback fill color from `<p:style><a:fillRef>` scheme reference.
    style_fill_color: Option<Color>,
    /// `<a:alpha>` on that reference colour. It paints only with the fill the
    /// reference selects, flat or gradient (issue #2159).
    style_fill_alpha: Option<f64>,
    /// Theme fill-style reference index, including the no-fill sentinels.
    style_fill_idx: Option<usize>,
    /// `gradient_fill` is the theme entry `<a:fillRef>` selected rather than
    /// one `<p:spPr>` declared.
    gradient_fill_from_style: bool,
    /// The picture is the theme's: PowerPoint shows it opaque whatever alpha
    /// the reference's colour states, but not the plain colour in its place.
    picture_from_style: bool,
    /// The shape uses the slide background instead of its own fill.
    use_bg_fill: bool,
    /// Fallback text color from `<p:style><a:fontRef>` scheme reference.
    style_font_color: Option<Color>,
    /// Theme face selected by `<p:style><a:fontRef idx>`.
    style_font_family: Option<String>,
    /// True when `<a:noFill/>` is explicitly set in `<p:spPr>`, preventing style fallback.
    explicit_no_fill: bool,
    /// True when `<a:noFill/>` sits inside `<a:ln>`: PowerPoint's "No line",
    /// which must also defeat the `<p:style><a:lnRef>` fallback (issue #516).
    explicit_no_line: bool,
}

impl Default for ShapeState {
    fn default() -> Self {
        Self {
            keeps_empty_text: false,
            depth: 0,
            x: 0,
            y: 0,
            cx: 0,
            cy: 0,
            has_placeholder: false,
            ph_type: None,
            ph_idx: None,
            has_explicit_xfrm: false,
            style_effect_idx: None,
            style_effect_color: None,
            has_direct_effect_lst: false,
            rotation_deg: None,
            camera_turn_deg: 0.0,
            flip_h: false,
            flip_v: false,
            opacity: None,
            is_wrapped: false,
            effects: Effects::default(),
            shadow: None,
            in_sp_pr: false,
            prst_geom: None,
            custom_geometry: Vec::new(),
            custom_text_rect: None,
            fill: None,
            gradient_fill: None,
            pattern_fill: None,
            blip_embed: None,
            blip_keeps_to_page: false,
            blip_alpha: None,
            blip_grayscale: false,
            blip_duotone: None,
            blip_tones: PictureTones::default(),
            blip_crop: None,
            blip_fill_rect: None,
            blip_tile: None,
            fill_overlay: None,
            blip_crop_margin: None,
            in_blip_fill: false,
            in_xfrm: false,
            in_text_xfrm: false,
            cached_text_transform: None,
            in_ln: false,
            ln_width_emu: None,
            ln_color: None,
            ln_gradient: None,
            ln_alpha: None,
            ln_dash_style: BorderLineStyle::Solid,
            ln_join: None,
            ln_cap: None,
            ln_compound: None,
            head_end: ArrowHead::None,
            tail_end: ArrowHead::None,
            adjustments: Vec::new(),
            painted_paths: Vec::new(),
            hidden: false,
            scene: None,
            text_scene: None,
            text_turn_deg: 0.0,
            from_word_art: false,
            text_warp: None,
            style_ln_color: None,
            style_ln_alpha: None,
            style_ln_idx: None,
            style_fill_color: None,
            style_fill_alpha: None,
            style_fill_idx: None,
            gradient_fill_from_style: false,
            picture_from_style: false,
            use_bg_fill: false,
            style_font_color: None,
            style_font_family: None,
            explicit_no_fill: false,
            explicit_no_line: false,
        }
    }
}

impl ShapeState {
    fn reset(&mut self) {
        *self = Self::default();
    }

    /// Whether it carries a `<p:style>`, whose fill always names an index.
    fn has_style(&self) -> bool {
        self.style_fill_idx.is_some() || self.style_ln_idx.is_some()
    }

    /// Paint the shape with a picture of the theme's.
    fn take_style_picture(&mut self, picture: super::style_picture::StylePicture) {
        self.picture_from_style = true;
        self.blip_embed = Some(picture.embed);
        self.blip_alpha = picture.alpha;
        self.blip_grayscale = picture.grayscale;
        self.blip_duotone = picture.duotone;
        self.blip_tones = picture.tones;
        self.blip_crop = picture.crop;
        self.blip_tile = picture.tile;
        self.blip_keeps_to_page = picture.keeps_to_page;
    }

    /// Whether anything fills the shape.
    fn is_filled(&self) -> bool {
        self.use_bg_fill
            || self.fill.is_some()
            || self.gradient_fill.is_some()
            || self.pattern_fill.is_some()
            || self.blip_embed.is_some()
            || (!self.explicit_no_fill && self.style_fill_color.is_some())
    }

    /// Whether the shape is an open line, which its own renderer gives no
    /// shadow.
    fn is_line(&self) -> bool {
        self.prst_geom
            .as_deref()
            .is_some_and(|preset| preset == "line" || preset.contains("Connector"))
    }

    fn place_in_groups(&mut self, groups: &[GroupFrame]) {
        if groups.is_empty() {
            return;
        }
        let placed = place_in_groups(
            groups,
            Placement {
                x: self.x,
                y: self.y,
                cx: self.cx,
                cy: self.cy,
                rotation_deg: self.rotation_deg,
                flip_h: self.flip_h,
                flip_v: self.flip_v,
            },
        );
        (self.x, self.y, self.cx, self.cy) = (placed.x, placed.y, placed.cx, placed.cy);
        self.rotation_deg = placed.rotation_deg;
        (self.flip_h, self.flip_v) = (placed.flip_h, placed.flip_v);
    }
}

// ── Finalization helpers ────────────────────────────────────────────────

/// The width of an `a:ln` that states none.
const DEFAULT_LINE_WIDTH_EMU: i64 = 9525;
/// What a line of zero width prints at: 0.14pt, as PowerPoint's PDFs show.
const HAIRLINE_WIDTH_EMU: i64 = 1778;

/// Finalize a shape element when `</p:sp>` is reached.
/// Returns elements to add. Text shapes that require the shape/picture
/// renderer — non-rectangular geometry, gradient, pattern, or picture fills,
/// shadows, or top bevels — return a background plus a transparent text
/// overlay.
fn finalize_shape(
    shape: &mut ShapeState,
    paragraphs: &mut Vec<PptxParagraphEntry>,
    mut text_box: PptxTextBoxSettings,
    context: &SlideParseContext<'_>,
    warnings: &mut Vec<ConvertWarning>,
) -> Vec<FixedElement> {
    let theme_line_styles: &[ThemeLineStyle] = &context.theme.line_styles;
    let images: &SlideImageMap = context.images;
    let background: &ResolvedBackground = context.background;
    let warning_context: &str = context.warning_context;
    let referenced_line_style: Option<&ThemeLineStyle> = shape
        .style_ln_idx
        .and_then(|idx| theme_line_styles.get(idx - 1));
    // Outline width: explicit `<a:ln w>` when present, otherwise the theme
    // line style referenced by `<a:lnRef idx>` (issue #318).
    // With neither, DrawingML's default is 9525 EMU, and a zero width is the
    // thinnest line PowerPoint prints.
    let effective_ln_width_emu: i64 = shape
        .ln_width_emu
        .or_else(|| referenced_line_style.map(|style| style.width_emu))
        .unwrap_or(DEFAULT_LINE_WIDTH_EMU)
        .max(HAIRLINE_WIDTH_EMU);
    let effective_ln_width_pt: f64 = emu_to_pt(effective_ln_width_emu);
    // Corner join: the shape's own `a:ln` child, else the referenced theme
    // line's, else DrawingML's round default (issue #1090).
    let effective_ln_join: LineJoin = shape
        .ln_join
        .or_else(|| referenced_line_style.and_then(|style| style.join))
        .unwrap_or_default();
    // End geometry: the shape's own `a:ln/@cap`, else the referenced theme
    // line's, else DrawingML's flat default (issue #1682).
    let effective_ln_cap: LineCap = shape
        .ln_cap
        .or_else(|| referenced_line_style.and_then(|style| style.cap))
        .unwrap_or_default();
    let compound: CompoundLine = shape
        .ln_compound
        .or_else(|| referenced_line_style.and_then(|style| style.compound))
        .filter(|_| !context.choices.not_powerpoint)
        .unwrap_or(CompoundLine::Single);
    let mirrored: bool = shape.flip_h != shape.flip_v;

    // The background replaces the shape's direct and style fills; its picture
    // is laid over the shape below, where it lies on the page.
    let effective_fill: Option<Color> = if shape.use_bg_fill {
        background.color
    } else if shape.fill.is_some() {
        shape.fill
    } else if shape.explicit_no_fill {
        None
    } else {
        shape.style_fill_color
    };
    let effective_gradient_fill: Option<GradientFill> = if shape.use_bg_fill {
        // The page's gradient does not turn with the shape that shows it.
        background.gradient.clone().map(|mut gradient| {
            gradient.axis.keeps_to_page = true;
            gradient
        })
    } else {
        shape.gradient_fill.clone()
    };
    let effective_pattern_fill: Option<PatternFill> = if shape.use_bg_fill {
        None
    } else {
        shape.pattern_fill.map(|pattern| PatternFill {
            page_origin: (!context.choices.not_powerpoint)
                .then(|| (emu_to_pt(shape.x), emu_to_pt(shape.y))),
            ..pattern
        })
    };
    // A `<p:style>` reference colour's `<a:alpha>` travels with the fill that
    // colour paints, the theme gradient included: PowerPoint masks the whole
    // resolved gradient with that one alpha. A fill the shape declares keeps
    // its own (issue #2159).
    let paints_style_fill: bool = !shape.use_bg_fill
        && shape.fill.is_none()
        && !shape.explicit_no_fill
        && (shape.blip_embed.is_none() || shape.picture_from_style)
        && shape.pattern_fill.is_none()
        && (shape.gradient_fill.is_none() || shape.gradient_fill_from_style);
    let effective_opacity: Option<f64> = if paints_style_fill {
        shape.style_fill_alpha
    } else {
        shape.opacity
    };
    let is_opaque: bool = effective_opacity.is_none_or(|opacity| opacity >= 1.0);
    let effective_gradient_fill = effective_gradient_fill.map(|gradient| GradientFill {
        eased: gradient.eased && is_opaque && !context.choices.not_powerpoint,
        ..on_shape(gradient, shape, Paint::Fill, context.choices.not_powerpoint)
    });

    // The outline is shared by solid/gradient shape paint and by an ordinary
    // shape's picture fill. Building it once also lets the picture reuse the
    // established `<p:pic>` finalizer instead of growing a parallel image
    // renderer (issue #1220).
    let effective_ln_color: Option<Color> = if shape.explicit_no_line {
        None
    } else {
        // The theme's line may shade or tint the colour the reference names.
        shape.ln_color.or_else(|| {
            let color: Color = shape.style_ln_color?;
            shape
                .style_ln_idx
                .and_then(|idx| {
                    resolve_theme_line_color(idx, color, context.theme, context.color_map)
                })
                .or(Some(color))
        })
    };
    // The line's alpha pairs with whichever colour won it (issue #2159).
    let effective_ln_alpha: Option<f64> = if shape.explicit_no_line {
        None
    } else if shape.ln_color.is_some() {
        shape.ln_alpha
    } else {
        shape.style_ln_color.and(shape.style_ln_alpha)
    };
    let ln_gradient: Option<GradientFill> = shape
        .ln_gradient
        .take()
        .filter(|_| !shape.explicit_no_line)
        .map(|gradient| GradientFill {
            eased: gradient.eased && !context.choices.not_powerpoint,
            ..on_shape(gradient, shape, Paint::Line, context.choices.not_powerpoint)
        });
    let no_line = BorderSide {
        width: 0.0,
        color: Color::black(),
        style: BorderLineStyle::None,
        join: effective_ln_join,
        cap: effective_ln_cap,
    };
    let stroke: Option<BorderSide> = if shape.explicit_no_line {
        Some(no_line.clone())
    } else {
        effective_ln_color.map(|color| BorderSide {
            width: effective_ln_width_pt,
            color,
            style: shape.ln_dash_style,
            join: effective_ln_join,
            cap: effective_ln_cap,
        })
    };
    // A shape that states no paint at all shows nothing; without a word on its
    // line the renderer would give it one of its own.
    let is_unpainted: bool = effective_fill.is_none()
        && effective_gradient_fill.is_none()
        && effective_pattern_fill.is_none();
    let drawn_stroke: Option<BorderSide> = stroke.clone().or(is_unpainted.then_some(no_line));
    // The background's own picture, or the shape's: PowerPoint repeats the
    // former over the shape, where it lies on the page.
    let page_picture: Option<(SlideImageMap, PictureState)> = shape
        .use_bg_fill
        .then(|| background_behind(shape, background.painted.as_ref()?))
        .flatten();
    let (page_images, fill): (SlideImageMap, Option<PictureState>) = match page_picture {
        Some((images, picture)) => (images, Some(picture)),
        None if shape.use_bg_fill || shape.blip_embed.is_none() => (SlideImageMap::new(), None),
        None => (
            SlideImageMap::new(),
            Some(PictureState {
                blip_embed: shape.blip_embed.clone(),
                blip_alpha: shape.blip_alpha,
                blip_grayscale: shape.blip_grayscale,
                blip_duotone: shape.blip_duotone,
                blip_tones: shape.blip_tones,
                crop: shape.blip_crop,
                fill_rect: shape.blip_fill_rect.or(shape.blip_crop_margin),
                flip_h: shape.flip_h,
                flip_v: shape.flip_v,
                ..PictureState::default()
            }),
        ),
    };
    let images: &SlideImageMap = if page_images.is_empty() {
        images
    } else {
        &page_images
    };
    let mut picture_fill: Option<FixedElement> = if let Some(fill) = fill {
        let mut picture = PictureState {
            is_shape_fill: true,
            x: shape.x,
            y: shape.y,
            cx: shape.cx,
            cy: shape.cy,
            prst_geom: shape.prst_geom.clone(),
            adjustments: shape.adjustments.clone(),
            custom_geometry: shape.custom_geometry.clone(),
            painted_paths: shape.painted_paths.clone(),
            rotation_deg: shape.rotation_deg,
            ln_width_emu: effective_ln_width_emu,
            // A picture has no gradient outline of its own: see below.
            ln_color: effective_ln_color.filter(|_| ln_gradient.is_none()),
            ln_alpha: effective_ln_alpha,
            ln_dash_style: shape.ln_dash_style,
            ln_join: Some(effective_ln_join),
            ln_cap: Some(effective_ln_cap),
            shadow: shape.shadow.clone(),
            ..fill
        };
        picture.take_preset_outline();
        if shape.blip_keeps_to_page && shape.rotation_deg.unwrap_or(0.0) != 0.0 {
            set_picture_upright(&mut picture);
        } else if shape.blip_keeps_to_page {
            // The flip turns the outline over, not what fills it.
            let (flip_h, flip_v) = (
                std::mem::take(&mut picture.flip_h),
                std::mem::take(&mut picture.flip_v),
            );
            picture.each_outline(|outline| flip_subpaths(outline, flip_h, flip_v));
        }
        let is_freeform: bool = !shape.custom_geometry.is_empty();
        if is_freeform && shape.blip_tile.is_none() && !shape.use_bg_fill {
            picture.fit_to_faces();
        }
        let repeated: Option<SlideImageMap> = shape
            .blip_tile
            .filter(|_| !shape.use_bg_fill)
            .and_then(|tile| {
                repeat_shape_picture(&picture, images, &context.theme.pictures, &tile)
            });
        if repeated.is_some() {
            (picture.crop, picture.fill_rect) = (None, None);
        }
        let images: &SlideImageMap = repeated.as_ref().unwrap_or(images);
        if !shape.use_bg_fill {
            picture.fill_overlay = shape.fill_overlay.take();
        }
        let (element, picture_warnings) =
            finalize_picture(&picture, images, &context.theme.pictures, warning_context);
        warnings.extend(picture_warnings);
        element
    } else {
        None
    };

    let has_text = shape.keeps_empty_text
        || paragraphs
            .iter()
            .any(|entry| !entry.paragraph.runs.is_empty());
    let geometry: Option<ResolvedGeometry> = shape_geometry(shape, &context.choices);
    let line_ends: (ArrowHead, ArrowHead) = (shape.head_end, shape.tail_end);
    let picture_outline: Option<FixedElement> = picture_fill
        .is_some()
        .then(|| ln_gradient.clone())
        .flatten()
        .map(|gradient| FixedElement {
            x: emu_to_pt(shape.x),
            y: emu_to_pt(shape.y),
            width: emu_to_pt(shape.cx),
            height: emu_to_pt(shape.cy),
            kind: FixedElementKind::Shape(Shape {
                kind: geometry
                    .as_ref()
                    .map_or(ShapeKind::Rectangle, |geometry| geometry.kind.clone()),
                fill: None,
                gradient_fill: None,
                pattern_fill: None,
                stroke: drawn_stroke.clone(),
                rotation_deg: shape.rotation_deg,
                opacity: None,
                stroke_opacity: effective_ln_alpha,
                stroke_gradient: Some(Box::new(gradient)),
                shadow: None,
            }),
        });

    let mut elements = if has_text {
        // A shape of no width that states no geometry keeps its text on one line.
        let no_wrap = text_box.no_wrap
            || shape.cx == 0 && shape.prst_geom.is_none() && shape.custom_geometry.is_empty();
        super::text_body::resolve_default_text_styles(paragraphs, context.theme);
        apply_pptx_saved_normal_autofit(paragraphs, &text_box);
        // PowerPoint fits text only while it is edited: an export paints the
        // scale the file saved, and full size without one.
        let shrinks: bool = text_box.unscaled_autofit
            && (context.choices.shrink_overflowing_text || context.choices.not_powerpoint);
        if context.choices.include_hidden_objects {
            text_box.overflow = TextOverflow::Shown;
        }
        let powerpoint = (!shrinks && !context.choices.not_powerpoint).then(|| {
            Box::new(super::text_body::powerpoint_text_body(
                paragraphs, &text_box,
            ))
        });
        let blocks: Vec<Block> = group_pptx_text_blocks(std::mem::take(paragraphs));
        // Use explicit line color, falling back to style-based color from
        // <p:style><a:lnRef> - unless <a:ln><a:noFill/> disabled the line.
        // For shapes with text that need a background of their own — a
        // non-rectangular geometry, a gradient, pattern, or picture fill, a
        // shadow, or a top bevel — emit the shape background first, then
        // overlay a transparent text box, so the paint or geometry goes
        // through the proven shape/picture renderer. A plain rectangle
        // otherwise skips this and becomes a text box with a background fill,
        // which is cheaper and lays the text out the same.
        // A shadow needs something to cast it. A plain rectangle with text is
        // otherwise drawn as a text box with a background fill, and a text box
        // has nowhere to put a shadow, so the theme shadow of issue #740 was
        // resolved and then dropped here. Emitting the shape background makes
        // the existing shape renderer draw it.
        let needs_shape_background = effective_gradient_fill.is_some()
            || effective_pattern_fill.is_some()
            || picture_fill.is_some()
            || shape.shadow.is_some()
            || shape.is_wrapped
            || effective_ln_alpha.is_some_and(|alpha| alpha < 1.0)
            || ln_gradient.is_some()
            || compound != CompoundLine::Single && stroke.is_some()
            || stroke.as_ref().is_some_and(|stroke| {
                !matches!(stroke.style, BorderLineStyle::Solid | BorderLineStyle::None)
            })
            || text_box.keeps_upright && shape.rotation_deg.is_some();
        let shape_width = emu_to_pt(shape.cx);
        let shape_height = emu_to_pt(shape.cy);
        let geometry_text_rect: Option<GeometryTextRect> =
            geometry.as_ref().and_then(|geometry| geometry.text_rect);
        let painted_paths: Vec<PaintedPath> = geometry
            .as_ref()
            .map(|geometry| geometry.painted_paths.clone())
            .unwrap_or_default();
        let text_shape_kind: Option<ShapeKind> = geometry
            .and_then(|geometry| match geometry.kind {
                ShapeKind::Rectangle if !needs_shape_background && geometry_text_rect.is_none() => {
                    None
                }
                other => Some(other),
            })
            .or_else(|| picture_fill.is_some().then_some(ShapeKind::Rectangle));
        let mut elements: Vec<FixedElement> = Vec::new();
        if let Some(kind) = text_shape_kind {
            // Shape background element (picture, or vector fill + geometry).
            if let Some(picture) = picture_fill.take() {
                elements.push(picture);
                elements.extend(picture_outline);
            } else {
                let background = FixedElement {
                    x: emu_to_pt(shape.x),
                    y: emu_to_pt(shape.y),
                    width: emu_to_pt(shape.cx),
                    height: emu_to_pt(shape.cy),
                    kind: FixedElementKind::Shape(Shape {
                        kind,
                        fill: effective_fill,
                        gradient_fill: effective_gradient_fill.clone(),
                        pattern_fill: effective_pattern_fill,
                        stroke: drawn_stroke,
                        rotation_deg: shape.rotation_deg,
                        opacity: effective_opacity,
                        stroke_opacity: effective_ln_alpha,
                        stroke_gradient: ln_gradient.map(Box::new),
                        shadow: shape.shadow.take(),
                    }),
                };
                elements.extend(paint_paths(background, &painted_paths, line_ends));
            }
            // Transparent text overlay (no fill, no stroke). DrawingML
            // anchors shape text inside the preset geometry's text rectangle,
            // in addition to the bodyPr margins (issues #286 and #676).
            let shape_x = emu_to_pt(shape.x);
            let shape_y = emu_to_pt(shape.y);
            let geometry_text_rect = geometry_text_rect.or_else(|| {
                text_box.keeps_upright.then_some(GeometryTextRect {
                    right: 1.0,
                    bottom: 1.0,
                    ..GeometryTextRect::default()
                })
            });
            // Upright text only moves with a turned shape: on the shape's side
            // its box is as wide as the shape's was high.
            let on_its_side: bool = text_box.keeps_upright
                && (45.0..135.0).contains(&shape.rotation_deg.unwrap_or(0.0).rem_euclid(180.0));
            let geometry_text_rect = geometry_text_rect.map(|rect| {
                let mut rect_width = ((rect.right - rect.left) * shape_width).max(0.0);
                let mut rect_height = ((rect.bottom - rect.top) * shape_height).max(0.0);
                if on_its_side {
                    (rect_width, rect_height) = (rect_height, rect_width);
                }
                // The text rectangle turns with the shape about the shape's
                // centre (issue #676).
                let dx = (rect.left + rect.right - 1.0) / 2.0 * shape_width;
                let dy = (rect.top + rect.bottom - 1.0) / 2.0 * shape_height;
                let (sin, cos) = shape.rotation_deg.unwrap_or(0.0).to_radians().sin_cos();
                (
                    shape_x + shape_width / 2.0 + dx * cos - dy * sin - rect_width / 2.0,
                    shape_y + shape_height / 2.0 + dx * sin + dy * cos - rect_height / 2.0,
                    rect_width,
                    rect_height,
                )
            });
            let (overlay_x, overlay_y, overlay_width, overlay_height) =
                geometry_text_rect.unwrap_or((shape_x, shape_y, shape_width, shape_height));
            elements.push(FixedElement {
                x: overlay_x,
                y: overlay_y,
                width: overlay_width,
                height: overlay_height,
                kind: FixedElementKind::TextBox(TextBoxData {
                    content: blocks,
                    padding: text_box.padding,
                    vertical_align: text_box.vertical_align,
                    fill: None,
                    opacity: None,
                    stroke: None,
                    shape_kind: None,
                    // A rectangle with no width keeps each paragraph on a line.
                    no_wrap: no_wrap || geometry_text_rect.is_some() && overlay_width <= 1e-6,
                    auto_fit: shrinks,
                    text_rotation_deg: text_box.text_rotation_deg,
                    shape_rotation_deg: text_rotation(shape, &text_box),
                    powerpoint,
                }),
            });
        } else {
            // Simple rectangular text box with fill/stroke directly on the block.
            elements.push(FixedElement {
                x: emu_to_pt(shape.x),
                y: emu_to_pt(shape.y),
                width: emu_to_pt(shape.cx),
                height: emu_to_pt(shape.cy),
                kind: FixedElementKind::TextBox(TextBoxData {
                    content: blocks,
                    padding: text_box.padding,
                    vertical_align: text_box.vertical_align,
                    fill: effective_fill,
                    opacity: effective_opacity,
                    stroke,
                    shape_kind: None,
                    no_wrap,
                    auto_fit: shrinks,
                    text_rotation_deg: text_box.text_rotation_deg,
                    shape_rotation_deg: text_rotation(shape, &text_box),
                    powerpoint,
                }),
            });
        }
        elements
    } else if let Some(picture) = picture_fill {
        [picture].into_iter().chain(picture_outline).collect()
    } else if let Some(geometry) = geometry {
        let width: f64 = emu_to_pt(shape.cx);
        let height: f64 = emu_to_pt(shape.cy);
        let kind: ShapeKind = geometry.kind;
        // Use explicit line color, falling back to style-based color from
        // <p:style><a:lnRef> - unless <a:ln><a:noFill/> disabled the line.
        let element = FixedElement {
            x: emu_to_pt(shape.x),
            y: emu_to_pt(shape.y),
            width,
            height,
            kind: FixedElementKind::Shape(Shape {
                kind,
                fill: effective_fill,
                gradient_fill: effective_gradient_fill,
                pattern_fill: effective_pattern_fill,
                stroke: drawn_stroke,
                rotation_deg: shape.rotation_deg,
                opacity: effective_opacity,
                stroke_opacity: effective_ln_alpha,
                stroke_gradient: ln_gradient.map(Box::new),
                shadow: shape.shadow.take(),
            }),
        };
        paint_paths(element, &geometry.painted_paths, line_ends)
    } else {
        Vec::new()
    };
    if shape.prst_geom.as_deref() == Some("bracePair") && shape.custom_geometry.is_empty() {
        super::shapes::separate_brace_pair_fill(&mut elements);
    }
    let mut elements = split_compound_lines(elements, compound, mirrored);
    if shape.camera_turn_deg == 0.0 {
        keep_patterns_upright(&mut elements);
    }
    elements
}

/// A shape's outline in shares of its box, turned over by its flips.
fn flipped_outline(shape: &ShapeState, paint: Paint) -> Vec<Subpath> {
    let geometry = shape.custom_geometry.is_empty().then(|| {
        (shape.prst_geom.as_deref())
            .and_then(|preset| evaluate_preset(preset, shape.cx, shape.cy, &shape.adjustments))
    });
    let (whole, painted): (&[Subpath], &[PaintedPath]) = match &geometry {
        None => (&shape.custom_geometry, &shape.painted_paths),
        Some(Some(geometry)) => (&geometry.subpaths, &geometry.painted_paths),
        Some(None) => (&[], &[]),
    };
    let mut outline: Vec<Subpath> = match paint {
        Paint::Fill => faces_of(whole, painted).concat(),
        Paint::Line => whole.to_vec(),
    };
    if outline.is_empty() {
        outline = whole.to_vec();
    }
    if outline.is_empty() {
        outline.push(whole_box());
    }
    flip_subpaths(&mut outline, shape.flip_h, shape.flip_v);
    outline
}

/// What a gradient paints. PowerPoint lays a fill's on the paths that are
/// filled, so that a callout's leader does not widen it, and a line's on all.
#[derive(Clone, Copy, PartialEq)]
enum Paint {
    Fill,
    Line,
}

/// The faces an outline fills, each of them even-odd on its own.
fn faces_of(whole: &[Subpath], painted_paths: &[PaintedPath]) -> Vec<Vec<Subpath>> {
    if painted_paths.is_empty() {
        return vec![whole.to_vec()];
    }
    (painted_paths.iter())
        .filter(|path| path.paint.tone != super::custom_geometry::PathTone::Unfilled)
        .map(|path| path.subpaths.clone())
        .collect()
}

/// Set a shape's picture upright (`rotWithShape="0"`): PowerPoint fits it to
/// the page's box round the turned outline, which then cuts it.
fn set_picture_upright(picture: &mut PictureState) {
    if picture.custom_geometry.is_empty()
        && let Some(geometry) = (picture.prst_geom.as_deref()).and_then(|preset| {
            evaluate_preset(preset, picture.cx, picture.cy, &picture.adjustments)
        })
    {
        picture.custom_geometry = geometry.subpaths;
        picture.painted_paths = geometry.painted_paths;
    }
    if picture.custom_geometry.is_empty() {
        picture.custom_geometry = vec![whole_box()];
    }
    let size: (f64, f64) = (picture.cx as f64, picture.cy as f64);
    let rotation_deg: f64 = picture.rotation_deg.unwrap_or(0.0);
    let (flip_h, flip_v) = (picture.flip_h, picture.flip_v);
    let mut faces: Vec<Subpath> = picture.faces().concat();
    flip_subpaths(&mut faces, flip_h, flip_v);
    let Some([left, top, right, bottom]) = turned_box(&mut faces, size, rotation_deg) else {
        return;
    };
    let (width, height) = (right - left, bottom - top);
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    picture.each_outline(|outline| {
        flip_subpaths(outline, flip_h, flip_v);
        turned_box(outline, size, rotation_deg);
        for (x, y) in outline.iter_mut().flat_map(|path| &mut path.vertices) {
            (*x, *y) = ((*x - left) / width, (*y - top) / height);
        }
    });
    picture.x = picture
        .x
        .saturating_add((size.0 / 2.0 + left).round() as i64);
    picture.y = picture
        .y
        .saturating_add((size.1 / 2.0 + top).round() as i64);
    (picture.cx, picture.cy) = (width.round() as i64, height.round() as i64);
    picture.prst_geom = None;
    picture.rotation_deg = None;
    (picture.flip_h, picture.flip_v) = (false, false);
}

/// The outline of a rectangle in shares of its box.
fn whole_box() -> Subpath {
    Subpath::closed_outline(vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])
}

/// The gradient as it lies on the shape, before the shape is turned.
fn on_shape(
    gradient: GradientFill,
    shape: &ShapeState,
    paint: Paint,
    not_powerpoint: bool,
) -> GradientFill {
    if not_powerpoint {
        return gradient.laid_out(shape.cx as f64, shape.cy as f64);
    }
    let mut size: (f64, f64) = (shape.cx as f64, shape.cy as f64);
    let rotation_deg: f64 = shape.rotation_deg.unwrap_or(0.0) - shape.camera_turn_deg;
    // A freeform's gradient is laid on what is drawn, not on its box, and so is
    // the line of a callout, whose leader runs out of the box.
    let drawn: Option<[f64; 4]> = (!shape.custom_geometry.is_empty()
        || paint == Paint::Line && !shape.is_line())
    .then(|| outline_box(&flipped_outline(shape, paint)))
    .flatten();
    let mut page_box: Option<[f64; 4]> = None;
    if gradient.axis.keeps_to_page && !shape.is_line() {
        let mut outline: Vec<Subpath> = flipped_outline(shape, paint);
        if let Some(drawn) = drawn {
            size = (
                size.0 * (drawn[2] - drawn[0]),
                size.1 * (drawn[3] - drawn[1]),
            );
            fit_outline(&mut outline, drawn);
        }
        page_box = turned_box(&mut outline, size, rotation_deg);
    }
    let placed = PlacedFill {
        size,
        rotation_deg,
        flip_h: shape.flip_h,
        flip_v: shape.flip_v,
        page_box,
    };
    // Points of a line are turned one by one and the box of its paint with them.
    let mut gradient: GradientFill = placed.lay_out(gradient, shape.is_line());
    if let (Some(path), Some([left, top, right, bottom])) = (&mut gradient.path, drawn) {
        for edges in [&mut path.focus, &mut path.bounds] {
            let (across, down) = (
                |x: f64| left + x * (right - left),
                |y: f64| top + y * (bottom - top),
            );
            *edges = [
                across(edges[0]),
                down(edges[1]),
                across(edges[2]),
                down(edges[3]),
            ];
        }
    }
    gradient
}

/// The left, top, right and bottom an outline reaches, if it is one.
fn outline_box(outline: &[Subpath]) -> Option<[f64; 4]> {
    let reached = super::preset_geometry::reach(outline);
    (reached.iter().all(|edge| edge.is_finite()) && reached[0] <= reached[2]).then_some(reached)
}

/// State an outline in shares of the box it reaches rather than of its own.
fn fit_outline(outline: &mut [Subpath], [left, top, right, bottom]: [f64; 4]) {
    let share = |at: f64, from: f64, to: f64| {
        if to > from {
            (at - from) / (to - from)
        } else {
            0.5
        }
    };
    for (x, y) in outline.iter_mut().flat_map(|path| &mut path.vertices) {
        (*x, *y) = (share(*x, left, right), share(*y, top, bottom));
    }
}

/// The preset an `<a:pattFill>` names, or the one PowerPoint takes for none.
fn stated_pattern(element: &BytesStart<'_>) -> PatternPreset {
    get_attr_str(element, b"prst")
        .as_deref()
        .and_then(PatternPreset::from_ooxml)
        .unwrap_or(PatternPreset::Percent5)
}

/// What a layout's or master's placeholder states in its `<p:spPr>` and
/// `<p:style>`, read as a shape's or as a picture's.
fn read_placeholder_paint<'a>(
    properties: &'a str,
    context: &SlideParseContext<'a>,
    is_picture: bool,
) -> Option<SlideXmlParser<'a>> {
    if ![
        "<a:ln",
        "<a:noFill",
        "<a:solidFill",
        "<a:gradFill",
        "<a:pattFill",
        "<a:blipFill",
        "<a:effectLst",
        "<a:scene3d",
        "<a:sp3d",
        "<p:style",
    ]
    .iter()
    .any(|tag| properties.contains(tag))
    {
        return None;
    }
    let mut parser = SlideXmlParser::new(properties, *context);
    if is_picture {
        parser.in_pic = true;
    } else {
        parser.in_shape = true;
        parser.shape.depth = 1;
    }
    let mut reader = Reader::from_str(properties);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => parser.handle_start(&mut reader, e),
            Ok(Event::Empty(ref e)) => parser.handle_empty(e),
            Ok(Event::End(ref e)) => parser.handle_end(e.local_name().as_ref()),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    Some(parser)
}

/// Take from a layout's or master's placeholder what the picture in a slide's
/// own copy does not say about its line, what shows behind it, its effects and
/// its form.
fn inherit_picture_paint(
    pic: &mut PictureState,
    properties: &str,
    context: &SlideParseContext<'_>,
) {
    let Some(parser) = read_placeholder_paint(properties, context, true) else {
        return;
    };
    let layer: PictureState = parser.pic;
    if pic.scene.is_none() {
        pic.scene = layer.scene;
        pic.is_solid |= layer.is_solid;
    }
    // A style of its own counts before all the layers state, as PowerPoint
    // has it, even one that paints nothing.
    if pic.style.is_some() {
        return;
    }
    if pic.ln_color.is_none() && !pic.explicit_no_line {
        pic.ln_color = layer.ln_color;
        pic.ln_alpha = layer.ln_alpha;
        pic.explicit_no_line = layer.explicit_no_line;
    }
    if !pic.ln_states_width && (layer.ln_states_width || pic.ln_width_emu == 0) {
        pic.ln_width_emu = layer.ln_width_emu;
        pic.ln_states_width = layer.ln_states_width;
    }
    pic.ln_join = pic.ln_join.or(layer.ln_join);
    pic.ln_cap = pic.ln_cap.or(layer.ln_cap);
    pic.ln_compound = pic.ln_compound.or(layer.ln_compound);
    if pic.ln_dash_style == BorderLineStyle::Solid {
        pic.ln_dash_style = layer.ln_dash_style;
    }
    if pic.fill.is_none() && pic.gradient_fill.is_none() && !pic.explicit_no_fill {
        pic.fill = layer.fill;
        pic.gradient_fill = layer.gradient_fill;
        pic.fill_alpha = layer.fill_alpha;
        pic.explicit_no_fill = layer.explicit_no_fill;
    }
    if !pic.has_direct_effect_lst && layer.has_direct_effect_lst {
        pic.effects = layer.effects;
        pic.fill_overlay = layer.fill_overlay;
        pic.has_direct_effect_lst = true;
    }
    pic.style = layer.style;
}

/// Take from a layout's or master's placeholder what a slide's own copy does
/// not say about its outline, its fill, its effects and its form.
fn inherit_paint(shape: &mut ShapeState, properties: &str, context: &SlideParseContext<'_>) {
    let Some(parser) = read_placeholder_paint(properties, context, false) else {
        return;
    };
    let layer: ShapeState = parser.shape;
    // The slide's own style counts before what the layers state directly, even
    // one that paints nothing.
    let has_style: bool = shape.has_style();
    if shape.ln_color.is_none() && !shape.explicit_no_line && !has_style {
        shape.explicit_no_line = layer.explicit_no_line;
        shape.ln_color = layer.ln_color;
        shape.ln_gradient = layer.ln_gradient;
        shape.ln_alpha = layer.ln_alpha;
    }
    if shape.ln_width_emu.is_none() && !has_style {
        shape.ln_width_emu = layer.ln_width_emu;
        shape.ln_join = shape.ln_join.or(layer.ln_join);
        shape.ln_cap = shape.ln_cap.or(layer.ln_cap);
        shape.ln_compound = shape.ln_compound.or(layer.ln_compound);
    }
    if shape.ln_dash_style == BorderLineStyle::Solid && !has_style {
        shape.ln_dash_style = layer.ln_dash_style;
    }
    let is_filled: bool = shape.fill.is_some()
        || shape.gradient_fill.is_some()
        || shape.pattern_fill.is_some()
        || shape.blip_embed.is_some()
        || shape.explicit_no_fill
        || shape.use_bg_fill
        || has_style;
    // Here too, or a master's `noFill` would hide the layout's flat colour.
    if !is_filled {
        shape.explicit_no_fill = layer.explicit_no_fill && layer.fill.is_none();
        shape.gradient_fill = layer.gradient_fill;
        shape.pattern_fill = layer.pattern_fill;
        shape.fill = layer.fill;
        if layer.blip_embed.is_some() {
            shape.blip_embed = layer.blip_embed;
            shape.blip_keeps_to_page = layer.blip_keeps_to_page;
            shape.blip_alpha = layer.blip_alpha;
            shape.blip_grayscale = layer.blip_grayscale;
            shape.blip_duotone = layer.blip_duotone;
            shape.blip_tones = layer.blip_tones;
            shape.blip_crop = layer.blip_crop;
            shape.blip_crop_margin = layer.blip_crop_margin;
            shape.blip_fill_rect = layer.blip_fill_rect;
            shape.blip_tile = layer.blip_tile;
            shape.fill_overlay = layer.fill_overlay;
        }
        if shape.opacity.is_none() {
            shape.opacity = layer.opacity;
        }
    }
    if !has_style {
        shape.style_ln_idx = layer.style_ln_idx;
        shape.style_ln_color = layer.style_ln_color;
        shape.style_ln_alpha = layer.style_ln_alpha;
    }
    if !has_style {
        shape.style_fill_idx = layer.style_fill_idx;
        shape.style_fill_color = layer.style_fill_color;
        shape.style_fill_alpha = layer.style_fill_alpha;
    }
    if !shape.has_direct_effect_lst && shape.style_effect_idx.is_none() {
        if layer.has_direct_effect_lst {
            shape.effects = layer.effects;
            shape.has_direct_effect_lst = true;
        } else if layer.style_effect_idx.is_some() {
            shape.style_effect_idx = layer.style_effect_idx;
            shape.style_effect_color = layer.style_effect_color;
        }
    }
    if shape.scene.is_none() {
        shape.scene = layer.scene;
    }
}

/// The page's background picture as the fill of a shape that shows it
/// (`useBgFill`), where it lies on the page. A turned shape would turn it too,
/// and gets none.
fn background_behind(
    shape: &ShapeState,
    background: &FixedElement,
) -> Option<(SlideImageMap, PictureState)> {
    const NAME: &str = "background";
    let FixedElementKind::Image(image) = &background.kind else {
        return None;
    };
    let (width, height) = (emu_to_pt(shape.cx), emu_to_pt(shape.cy));
    if width <= 0.0 || height <= 0.0 || shape.rotation_deg.is_some_and(|turn| turn != 0.0) {
        return None;
    }
    let inset = image.fill_rect.unwrap_or_default();
    let left: f64 = background.x + inset.left * background.width - emu_to_pt(shape.x);
    let top: f64 = background.y + inset.top * background.height - emu_to_pt(shape.y);
    let across: f64 = (1.0 - inset.left - inset.right) * background.width;
    let down: f64 = (1.0 - inset.top - inset.bottom) * background.height;
    let asset = SlideImageAsset {
        path: NAME.to_string(),
        data: image.data.clone(),
        source: SlideImageSource::Supported(image.format),
        losses: Default::default(),
        vml: None,
    };
    let picture = PictureState {
        blip_embed: Some(NAME.to_string()),
        crop: image.crop,
        fill_rect: Some(crate::ir::ImageFillRect {
            left: left / width,
            top: top / height,
            right: 1.0 - (left + across) / width,
            bottom: 1.0 - (top + down) / height,
        }),
        ..PictureState::default()
    };
    Some((SlideImageMap::from([(NAME.to_string(), asset)]), picture))
}

/// Ready a shape or picture for its camera. One that keeps it in the slide's
/// plane only adds to its turn; for any other the turn moves to the frame, to
/// be made after the projection.
fn stage_scene(
    scene: Option<Scene3d>,
    (x, y, cx, cy): (i64, i64, i64, i64),
    rotation_deg: &mut Option<f64>,
) -> Option<(Scene3d, SceneFrame)> {
    let scene: Scene3d = scene?;
    let frame = SceneFrame {
        x: emu_to_pt(x),
        y: emu_to_pt(y),
        width: emu_to_pt(cx),
        height: emu_to_pt(cy),
        rotation_deg: rotation_deg.unwrap_or(0.0),
        own_turn_deg: 0.0,
    };
    if !scene.faces_viewer() {
        *rotation_deg = None;
    } else if scene.flat_turn() != 0.0 {
        *rotation_deg = Some((frame.rotation_deg + scene.flat_turn()).rem_euclid(360.0));
    }
    Some((scene, frame))
}

/// The outline a shape draws in its box, flips applied: its `<a:custGeom>`
/// where that flattened to something (issue #855), else its preset.
///
/// Every subpath of a custom geometry with one paint rides in one
/// [`ShapeKind::Path`], filled under the even-odd rule: an inner boundary
/// carves a hole (issues #866, #870).
fn shape_geometry(shape: &ShapeState, choices: &SlideChoices) -> Option<ResolvedGeometry> {
    let preset: &str = shape.prst_geom.as_deref()?;
    let source = GeometrySource {
        preset,
        width: shape.cx,
        height: shape.cy,
        flip_h: shape.flip_h,
        flip_v: shape.flip_v,
        head_end: shape.head_end,
        tail_end: shape.tail_end,
        adjustments: &shape.adjustments,
    };
    // In a rectangle without extent PowerPoint writes each paragraph on one
    // line, which may run off the slide.
    let is_kept = |rect: &GeometryTextRect| {
        !choices.include_hidden_objects || rect.left < rect.right && rect.top < rect.bottom
    };
    if shape.custom_geometry.is_empty() {
        let mut geometry = resolve_preset(&source);
        geometry.text_rect = geometry.text_rect.filter(is_kept);
        return Some(geometry);
    }
    let mut geometry = resolve_paths(
        shape.custom_geometry.clone(),
        shape.painted_paths.clone(),
        &source,
    );
    // One that states no rectangle holds its text at its top left corner; a
    // cached diagram shape states where its text goes on its own.
    let text_rect = shape.custom_text_rect.or_else(|| {
        (shape.cached_text_transform.is_none() && !choices.not_powerpoint)
            .then(GeometryTextRect::default)
    });
    geometry.text_rect =
        (text_rect.filter(is_kept)).map(|rect| flip_text_rect(rect, shape.flip_h, shape.flip_v));
    Some(geometry)
}

/// Text turns with its shape, and an upside-down flip turns it half round;
/// a sideways flip leaves it readable. Upright text does neither.
fn text_rotation(shape: &ShapeState, text_box: &PptxTextBoxSettings) -> Option<f64> {
    if text_box.keeps_upright {
        None
    } else if shape.flip_v {
        Some((shape.rotation_deg.unwrap_or(0.0) + 180.0).rem_euclid(360.0))
    } else {
        shape.rotation_deg
    }
}

/// A picture's bytes as a page shows them.
#[derive(Debug, Clone)]
pub(super) struct Drawn {
    data: ImageBytes,
    format: ImageFormat,
    /// The outline is already cut out of it.
    is_clipped: bool,
}

impl Drawn {
    /// The bitmap kept beside an SVG, to be drawn if the SVG cannot be, with
    /// the same done to it.
    fn with_twin_of(
        self,
        source: &ImageBytes,
        change: impl FnOnce(ImageBytes, ImageFormat) -> Self,
    ) -> Self {
        let twin = source.twin().filter(|_| self.format == ImageFormat::Svg);
        let Some((twin, format)) = twin.and_then(|twin| {
            let format = crate::parser::drawingml::validated_raster_format(twin)?;
            Some((twin.clone(), format))
        }) else {
            return self;
        };
        Self {
            data: self.data.with_twin(change(twin, format).data),
            ..self
        }
    }
}

/// The picture in the colours its blip asks for. An SVG that cannot be given
/// them safely is drawn as the bitmap kept beside it, or, where that would
/// lose words or there is none, in its own colours.
fn recolored_picture(pic: &PictureState, asset: &SlideImageAsset, format: ImageFormat) -> Drawn {
    let own = Drawn {
        data: asset.data.clone(),
        format,
        is_clipped: false,
    };
    let two_tone: Option<[Color; 2]> =
        (pic.blip_duotone).or((pic.blip_grayscale).then(|| [Color::black(), Color::white()]));
    if pic.blip_color_change.is_none()
        && two_tone.is_none()
        && pic.blip_tones == PictureTones::default()
    {
        return own;
    }
    if format != ImageFormat::Svg {
        return recolored_bitmap(pic, own);
    }
    let recolored = crate::parser::svg_colors::map_colors(&asset.data, |color| {
        let color: Color = match pic.blip_color_change {
            Some(change) if color == change.from && change.to_alpha == 0 => return None,
            Some(change) if color == change.from => change.to,
            _ => color,
        };
        let color: Color = two_tone.map_or(color, |colors| duotone(color, colors));
        Some(pic.blip_tones.of_color(color))
    });
    let is_safe: bool = recolored.is_some();
    let drawn = Drawn {
        data: recolored.map_or_else(|| asset.data.clone(), Into::into),
        ..own
    };
    let drawn = drawn.with_twin_of(&asset.data, |data, format| {
        let twin = Drawn {
            data,
            format,
            is_clipped: false,
        };
        recolored_bitmap(pic, twin)
    });
    if is_safe || crate::parser::svg_colors::may_hold_text(&asset.data) {
        return drawn;
    }
    let twin = (drawn.data.twin()).and_then(|twin| {
        let format = crate::parser::drawingml::validated_raster_format(twin)?;
        Some((twin.clone(), format))
    });
    match twin {
        Some((data, format)) => Drawn {
            data,
            format,
            is_clipped: false,
        },
        None => drawn,
    }
}

fn recolored_bitmap(pic: &PictureState, picture: Drawn) -> Drawn {
    let (data, format) = (picture.data.to_vec(), picture.format);
    let (data, format) = (pic.blip_color_change)
        .and_then(|change| crate::parser::drawingml::apply_image_color_change(&data, change))
        .unwrap_or((data, format));
    let (data, format) = (pic.blip_duotone)
        .and_then(|colors| recolor(&data, colors))
        .map_or((data, format), |data| (data, ImageFormat::Png));
    let (data, format) = if pic.blip_grayscale {
        crate::parser::drawingml::apply_image_grayscale(&data).unwrap_or((data, format))
    } else {
        (data, format)
    };
    let (data, format) =
        (pic.blip_tones.apply(&data)).map_or((data, format), |toned| (toned, ImageFormat::Png));
    Drawn {
        data: data.into(),
        format,
        is_clipped: false,
    }
}

/// The recoloured picture, darkened, thinned and cut out as its shape asks for.
fn finished_picture(pic: &PictureState, recolored: Drawn) -> Drawn {
    let source = recolored.data.clone();
    finished_bytes(pic, recolored).with_twin_of(&source, |data, format| {
        let twin = Drawn {
            data,
            format,
            is_clipped: false,
        };
        finished_bytes(pic, twin)
    })
}

fn finished_bytes(pic: &PictureState, recolored: Drawn) -> Drawn {
    let is_masked: bool = !pic.custom_geometry.is_empty()
        || picture_clip_shape(pic.prst_geom.as_deref(), &pic.adjustments)
            == Some(ImageClipShape::Ellipse);
    if !is_masked
        && pic.fill_overlay.is_none()
        && pic.blip_alpha.is_none()
        && !pic.has_live_feed_properties
    {
        return recolored;
    }
    let mut is_clipped: bool = false;
    let (data, format) = (recolored.data.to_vec(), recolored.format);
    let (data, format) = match &pic.fill_overlay {
        Some(overlay) if format != ImageFormat::Svg => {
            let size: (f64, f64) = (emu_to_pt(pic.cx), emu_to_pt(pic.cy));
            let shown = shown_part(pic.crop, pic.fill_rect);
            multiply_picture(&data, overlay, size, shown)
                .map_or((data, format), |darkened| (darkened, ImageFormat::Png))
        }
        _ => (data, format),
    };
    let (data, format) = match pic.blip_alpha {
        Some(alpha) if alpha < 1.0 && format == ImageFormat::Svg => (
            crate::parser::svg_colors::with_opacity(&data, alpha).unwrap_or(data),
            format,
        ),
        Some(alpha) if alpha < 1.0 => crate::parser::drawingml::apply_image_alpha(&data, alpha)
            .unwrap_or_else(|| (data.clone(), format)),
        _ => (data, format),
    };
    // DrawingML `a:stretch` normally scales non-uniformly. PowerPoint
    // makes Office 2021 live-feed (Cameo) artwork an exception: it
    // centre-crops the feed to the frame's aspect ratio. Narrow the SVG
    // first so its later custom-geometry clip still spans the frame
    // rather than being cropped together with the artwork (issue #976).
    let data: Vec<u8> = if pic.has_live_feed_properties && format == ImageFormat::Svg {
        cover_crop_svg_to_aspect_ratio(&data, pic.cx as f64, pic.cy as f64).unwrap_or(data)
    } else {
        data
    };
    let (data, format) = if is_masked && format != ImageFormat::Svg {
        fine_enough_to_mask(&data, (emu_to_pt(pic.cx), emu_to_pt(pic.cy))).unwrap_or((data, format))
    } else {
        (data, format)
    };
    // Typst's corner radius expresses a rounded rectangle and nothing
    // else, so the crops it cannot draw are clipped out here instead:
    // baked into the alpha mask for a raster, wrapped in a
    // `<clipPath>` for an SVG (issue #897).
    let (data, format) = if !pic.custom_geometry.is_empty() {
        // A custom geometry has no corner-radius equivalent at all
        // (issue #872). An SVG has no raster to mask, so it takes the
        // same path as a `<clipPath>` instead (issue #897).
        // PowerPoint crops with `a:srcRect` first and clips the
        // resulting frame second. The renderer applies the crop later,
        // so the clip written here has to live in the cropped frame's
        // coordinates or it lands on the pre-crop artwork (#1018).
        let clipped: Option<(Vec<u8>, ImageFormat)> = if format == ImageFormat::Svg {
            clip_svg_to_path(&data, &pic.faces(), pic.crop, pic.fill_rect)
                .map(|svg| (svg, ImageFormat::Svg))
        } else {
            apply_path_mask(&data, &pic.faces(), pic.crop, pic.fill_rect)
        };
        match clipped {
            Some(masked) => {
                is_clipped = true;
                masked
            }
            None => (data, format),
        }
    } else if picture_clip_shape(pic.prst_geom.as_deref(), &pic.adjustments)
        == Some(ImageClipShape::Ellipse)
    {
        // A radius cannot describe a true ellipse on a non-square box.
        let clipped: Option<(Vec<u8>, ImageFormat)> = if format == ImageFormat::Svg {
            evaluate_preset("ellipse", pic.cx, pic.cy, &[]).and_then(|oval| {
                let faces = faces_of(&oval.subpaths, &oval.painted_paths);
                let svg = clip_svg_to_path(&data, &faces, pic.crop, pic.fill_rect)?;
                Some((svg, ImageFormat::Svg))
            })
        } else {
            apply_ellipse_mask(&data, pic.crop, pic.fill_rect)
        };
        match clipped {
            Some(masked) => {
                is_clipped = true;
                masked
            }
            None => (data, format),
        }
    } else {
        (data, format)
    };
    Drawn {
        data: data.into(),
        format,
        is_clipped,
    }
}

/// Finalize a picture element when `</p:pic>` is reached.
fn finalize_picture(
    pic: &PictureState,
    images: &SlideImageMap,
    theme_pictures: &ThemePictures,
    warning_context: &str,
) -> (Option<FixedElement>, Vec<ConvertWarning>) {
    let (selected_asset, picture_warnings) = select_picture_asset(
        images,
        warning_context,
        pic.blip_embed.as_deref(),
        pic.svg_blip_embed.as_deref(),
        &pic.img_layer_embeds,
    );
    let stroke: Option<BorderSide> = pic.ln_color.map(|color| BorderSide {
        width: emu_to_pt(pic.ln_width_emu),
        color,
        style: pic.ln_dash_style,
        join: pic.ln_join.unwrap_or_default(),
        cap: pic.ln_cap.unwrap_or_default(),
    });
    let stroke_outline: Option<crate::ir::ImageStrokeOutline> = stroke.as_ref().map(|_| {
        use crate::ir::{ImageOutlineGeometry, ImageStrokeOutline};
        let geometry: ImageOutlineGeometry = if !pic.custom_geometry.is_empty() {
            ImageOutlineGeometry::Path {
                subpaths: pic.stroked_outline(),
            }
        } else {
            match picture_clip_shape(pic.prst_geom.as_deref(), &pic.adjustments) {
                Some(ImageClipShape::Ellipse) => ImageOutlineGeometry::Ellipse,
                Some(ImageClipShape::RoundedRect(radius_fraction)) => {
                    ImageOutlineGeometry::RoundedRectangle { radius_fraction }
                }
                None => ImageOutlineGeometry::Rectangle,
            }
        };
        ImageStrokeOutline {
            geometry,
            opacity: pic.ln_alpha,
            is_outside: !(pic.is_shape_fill || pic.is_solid),
        }
    });
    let element = selected_asset.and_then(|asset| {
        asset.format().map(|format| {
            // The bytes' address stands for the picture: the theme keeps them.
            let made = |settings: &dyn std::fmt::Debug, make: &dyn Fn() -> Drawn| {
                if pic.blip_embed.as_deref().is_some_and(is_themes) {
                    theme_pictures.once(settings, || Some(make()))
                } else {
                    None
                }
                .unwrap_or_else(make)
            };
            let recolored: Drawn = made(
                &(
                    asset.data.as_ptr(),
                    pic.blip_color_change,
                    pic.blip_duotone,
                    pic.blip_grayscale,
                    pic.blip_tones,
                ),
                &|| recolored_picture(pic, &asset, format),
            );
            let drawn: Drawn = made(
                &(
                    recolored.data.as_ptr(),
                    (pic.cx, pic.cy, pic.crop, pic.fill_rect),
                    (&pic.fill_overlay, pic.blip_alpha),
                    (&pic.prst_geom, &pic.adjustments, pic.faces()),
                ),
                &|| finished_picture(pic, recolored.clone()),
            );
            FixedElement {
                x: emu_to_pt(pic.x),
                y: emu_to_pt(pic.y),
                width: emu_to_pt(pic.cx),
                height: emu_to_pt(pic.cy),
                kind: FixedElementKind::Image(ImageData {
                    data: drawn.data,
                    format: drawn.format,
                    rotation_deg: pic.rotation_deg,
                    flip_h: pic.flip_h,
                    flip_v: pic.flip_v,
                    width: Some(emu_to_pt(pic.cx)),
                    height: Some(emu_to_pt(pic.cy)),
                    crop: pic.crop,
                    stroke: stroke.clone(),
                    stroke_outline: stroke_outline.clone(),
                    alignment: None,
                    clip_shape: picture_clip_shape(pic.prst_geom.as_deref(), &pic.adjustments)
                        .filter(|_| !drawn.is_clipped),
                    fill_rect: pic.fill_rect,
                    shadow: pic.shadow.clone(),
                    paragraph_spacing: None,
                    paragraph_indent: None,
                }),
            }
        })
    });
    (element, picture_warnings)
}

/// Whether a picture fills its whole frame, as far as its data says cheaply.
fn is_opaque_picture(element: &FixedElement) -> bool {
    let FixedElementKind::Image(image) = &element.kind else {
        return false;
    };
    if image.fill_rect.is_some() || image.clip_shape.is_some() {
        return false;
    }
    match image.format {
        ImageFormat::Jpeg | ImageFormat::Bmp => true,
        // The colour type follows the size in the header; 4 and 6 carry
        // alpha, and a palette may.
        ImageFormat::Png => {
            matches!(image.data.get(25), Some(0 | 2))
                || image.data.get(25) == Some(&3)
                    && !image
                        .data
                        .windows(4)
                        .take(4096)
                        .any(|chunk| chunk == b"tRNS")
        }
        _ => false,
    }
}

/// The picture of a shape's fill, repeated over the shape.
fn repeat_shape_picture(
    picture: &PictureState,
    images: &SlideImageMap,
    theme_pictures: &ThemePictures,
    tile: &PictureTile,
) -> Option<SlideImageMap> {
    let rid: &String = picture.blip_embed.as_ref()?;
    let asset = images.get(rid)?;
    let size: (f64, f64) = (emu_to_pt(picture.cx), emu_to_pt(picture.cy));
    let make = || {
        Some(Drawn {
            data: repeat_picture(&asset.data, picture.crop, tile, size)?.into(),
            format: ImageFormat::Png,
            is_clipped: false,
        })
    };
    let repeated: Drawn = if is_themes(rid) {
        let settings = (asset.data.as_ptr(), picture.crop, tile, size);
        theme_pictures.once(&settings, make)?
    } else {
        make()?
    };
    Some(png_in_place_of(rid, asset, repeated.data))
}

/// Where in its frame, across and down as shares of it, a picture's two sides
/// come to lie when it is cropped and then inset.
fn shown_part(crop: Option<ImageCrop>, inset: Option<crate::ir::ImageFillRect>) -> [(f64, f64); 2] {
    let (crop, inset) = (crop.unwrap_or_default(), inset.unwrap_or_default());
    [
        (crop.left, crop.right, inset.left, inset.right),
        (crop.top, crop.bottom, inset.top, inset.bottom),
    ]
    .map(|(before, after, from, to)| {
        let kept: f64 = (1.0 - before - after).max(1e-6);
        let scale: f64 = (1.0 - from - to) / kept;
        (from - before * scale, from + (1.0 - before) * scale)
    })
}

fn png_in_place_of(rid: &str, asset: &SlideImageAsset, data: ImageBytes) -> SlideImageMap {
    let png = SlideImageAsset {
        path: asset.path.clone(),
        data,
        source: SlideImageSource::Supported(ImageFormat::Png),
        losses: asset.losses,
        vml: None,
    };
    SlideImageMap::from([(rid.to_string(), png)])
}

impl PictureState {
    /// Take the outline of a preset other than the plain, rounded and elliptic
    /// ones, which crops the picture too.
    fn take_preset_outline(&mut self) {
        if !self.custom_geometry.is_empty() {
            return;
        }
        if let Some(preset) = self.prst_geom.as_deref().filter(|&preset| {
            preset != "rect" && picture_clip_shape(Some(preset), &self.adjustments).is_none()
        }) && let Some(geometry) = evaluate_preset(preset, self.cx, self.cy, &self.adjustments)
        {
            self.custom_geometry = geometry.subpaths;
            self.painted_paths = geometry.painted_paths;
        }
    }

    /// Change the outline in both the forms it is held in.
    fn each_outline(&mut self, change: impl Fn(&mut Vec<Subpath>)) {
        change(&mut self.custom_geometry);
        for path in &mut self.painted_paths {
            change(&mut path.subpaths);
        }
    }

    /// The faces the picture shows on, each filled even-odd on its own: an eye
    /// on a face, or an icon on its button, cuts no hole.
    fn faces(&self) -> Vec<Vec<Subpath>> {
        faces_of(&self.custom_geometry, &self.painted_paths)
    }

    /// Fit the picture that fills a freeform to what is drawn of it, as
    /// PowerPoint does, rather than to its box.
    fn fit_to_faces(&mut self) {
        let Some(drawn) = outline_box(&self.faces().concat())
            .filter(|[left, top, right, bottom]| right > left && bottom > top)
        else {
            return;
        };
        let [left, top, right, bottom] = drawn;
        let (width, height) = (self.cx as f64, self.cy as f64);
        // From the middle of the box to the middle of what is drawn, which
        // turns and flips about the former.
        let mirrored = |shift: f64, flip: bool| if flip { -shift } else { shift };
        let (dx, dy) = (
            mirrored(((left + right) / 2.0 - 0.5) * width, self.flip_h),
            mirrored(((top + bottom) / 2.0 - 0.5) * height, self.flip_v),
        );
        let (sin, cos) = (self.rotation_deg.unwrap_or(0.0)).to_radians().sin_cos();
        let (cx, cy) = (width * (right - left), height * (bottom - top));
        let place = |at: i64, own: f64, shift: f64, fitted: f64| {
            at.saturating_add(((own - fitted) / 2.0 + shift).round() as i64)
        };
        self.x = place(self.x, width, dx * cos - dy * sin, cx);
        self.y = place(self.y, height, dx * sin + dy * cos, cy);
        (self.cx, self.cy) = (cx.round() as i64, cy.round() as i64);
        self.each_outline(|outline| fit_outline(outline, drawn));
    }

    /// What the picture's line follows.
    fn stroked_outline(&self) -> Vec<Subpath> {
        if self.painted_paths.is_empty() {
            return self.custom_geometry.clone();
        }
        (self.painted_paths.iter())
            .filter(|path| path.paint.stroked)
            .flat_map(|path| path.subpaths.clone())
            .collect()
    }
}

/// Fill in from the picture's `<p:style>` what it does not say itself: a line,
/// a fill to show through it and a shadow.
fn apply_picture_style(pic: &mut PictureState, context: &SlideParseContext<'_>) {
    let Some(style) = pic.style.take() else {
        return;
    };
    let (theme, color_map) = (context.theme, context.color_map);
    let color = |reference: &super::picture_style::StyleReference| {
        reference
            .color
            .as_ref()
            .and_then(|color| Some((color.color?, color.alpha)))
    };
    if let Some(line) = style
        .line
        .index
        .checked_sub(1)
        .and_then(|at| theme.line_styles.get(at))
        .filter(|line| !line.unpainted)
        && !pic.explicit_no_line
    {
        if pic.ln_color.is_none()
            && let Some((color, alpha)) = color(&style.line)
        {
            let themed = resolve_theme_line_color(style.line.index, color, theme, color_map);
            (pic.ln_color, pic.ln_alpha) = (themed.or(Some(color)), alpha);
        }
        if !pic.ln_states_width {
            pic.ln_width_emu = line.width_emu.max(HAIRLINE_WIDTH_EMU);
        }
        pic.ln_join = pic.ln_join.or(line.join);
        pic.ln_cap = pic.ln_cap.or(line.cap);
    }
    let own_color = color(&style.fill);
    if pic.fill.is_none()
        && pic.gradient_fill.is_none()
        && !pic.explicit_no_fill
        && let Some((fill, gradient)) = resolve_fill_ref(
            style.fill.index,
            own_color.map(|(color, _)| color),
            theme,
            color_map,
        )
    {
        pic.fill = fill;
        pic.fill_alpha = own_color.and_then(|(_, alpha)| alpha);
        pic.gradient_fill = gradient;
    }
    if !pic.has_direct_effect_lst {
        pic.effects = resolve_effects_ref(
            style.effect.index as i64,
            color(&style.effect).map(|(color, _)| color),
            theme,
            color_map,
        )
        .unwrap_or_default();
    }
}

/// What a picture's front carries before a camera shows it from the side: its
/// light and bevel, and its mirror image, which stands in the same plane.
fn front_effects(scene: &Scene3d, effects: &mut Effects) -> Effects {
    if scene.faces_viewer() {
        return Effects::default();
    }
    Effects {
        relief: scene.front_relief(),
        reflection: effects.reflection.take(),
        ..Effects::default()
    }
}

/// Whether a picture is only linked, names no image or one the package lacks.
fn is_missing_picture(pic: &PictureState, images: &SlideImageMap) -> bool {
    !(pic.blip_embed.iter())
        .chain(&pic.svg_blip_embed)
        .chain(&pic.img_layer_embeds)
        .any(|id| images.contains_key(id))
}

/// The box PowerPoint shows for such a picture, in the picture's own line.
fn missing_picture(pic: &mut PictureState, warning_context: &str) -> Option<FixedElement> {
    const NAME: &str = "missing";
    let (width, height) = (emu_to_pt(pic.cx), emu_to_pt(pic.cy));
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let asset = SlideImageAsset {
        path: NAME.to_string(),
        data: super::picture_style::blank_picture(width, height).into(),
        source: SlideImageSource::Supported(ImageFormat::Svg),
        losses: Default::default(),
        vml: None,
    };
    pic.blip_embed = Some(NAME.to_string());
    (pic.svg_blip_embed, pic.has_live_feed_properties) = (None, false);
    pic.img_layer_embeds.clear();
    (pic.blip_alpha, pic.blip_duotone, pic.blip_color_change) = (None, None, None);
    pic.blip_grayscale = false;
    pic.blip_tones = PictureTones::default();
    (pic.crop, pic.fill_rect, pic.prst_geom) = (None, None, None);
    pic.custom_geometry.clear();
    pic.painted_paths.clear();
    let images = SlideImageMap::from([(NAME.to_string(), asset)]);
    finalize_picture(pic, &images, &ThemePictures::default(), warning_context).0
}

/// What PowerPoint paints under a picture: its own fill.
fn picture_backdrop(pic: &PictureState) -> Option<FixedElement> {
    if pic.fill.is_none() && pic.gradient_fill.is_none() {
        return None;
    }
    let (width, height) = (emu_to_pt(pic.cx), emu_to_pt(pic.cy));
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let kind = if pic.custom_geometry.is_empty() {
        match picture_clip_shape(pic.prst_geom.as_deref(), &pic.adjustments) {
            Some(ImageClipShape::Ellipse) => ShapeKind::Ellipse,
            Some(ImageClipShape::RoundedRect(radius_fraction)) => {
                ShapeKind::RoundedRectangle { radius_fraction }
            }
            None => ShapeKind::Rectangle,
        }
    } else {
        ShapeKind::Path {
            subpaths: super::face_union::union(&pic.faces()),
        }
    };
    Some(FixedElement {
        x: emu_to_pt(pic.x),
        y: emu_to_pt(pic.y),
        width,
        height,
        kind: FixedElementKind::Shape(Shape {
            kind,
            fill: pic.fill,
            gradient_fill: (pic.gradient_fill.clone()).map(|gradient| {
                let placed = PlacedFill {
                    size: (pic.cx as f64, pic.cy as f64),
                    rotation_deg: pic.rotation_deg.unwrap_or(0.0),
                    flip_h: pic.flip_h,
                    flip_v: pic.flip_v,
                    page_box: None,
                };
                placed.lay_out(gradient, false)
            }),
            pattern_fill: None,
            stroke: None,
            rotation_deg: pic.rotation_deg,
            opacity: pic.fill_alpha,
            stroke_opacity: None,
            stroke_gradient: None,
            shadow: None,
        }),
    })
}

/// `<a:clrChange>`, whose start tag has just been read.
fn parse_color_change(
    reader: &mut Reader<&[u8]>,
    theme: &ThemeData,
    color_map: &ColorMapData,
) -> Option<ImageColorChange> {
    let mut sides: [Option<ParsedColor>; 2] = [None, None];
    let mut side = 0usize;
    loop {
        let color = match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.local_name().as_ref() {
                b"clrFrom" => {
                    side = 0;
                    continue;
                }
                b"clrTo" => {
                    side = 1;
                    continue;
                }
                _ => parse_color_from_start(reader, e, theme, color_map),
            },
            Ok(Event::Empty(ref e)) => parse_color_from_empty(e, theme, color_map),
            Ok(Event::End(ref e)) if e.local_name().as_ref() == b"clrChange" => break,
            Ok(Event::Eof) | Err(_) => return None,
            _ => continue,
        };
        sides[side].get_or_insert(color);
    }
    let [Some(from), Some(to)] = sides else {
        return None;
    };
    Some(ImageColorChange {
        from: from.color?,
        to: to.color?,
        to_alpha: (to.alpha.unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8,
    })
}

/// More adjustments than any preset has.
pub(super) const MAX_ADJUSTMENTS: usize = 16;

/// What an `<a:gd>` of a preset's `<a:avLst>` states.
pub(super) fn stated_adjustment(element: &BytesStart<'_>) -> Option<(String, f64)> {
    let formula: String = get_attr_str(element, b"fmla")?;
    let value: f64 = formula.strip_prefix("val ")?.trim().parse().ok()?;
    // Rust reads "NaN" and "1e999" as numbers.
    let value: f64 = value.is_finite().then_some(value)?;
    // PowerPoint holds one as a whole number of 32 bits.
    let value: f64 = value.clamp(i32::MIN.into(), i32::MAX.into());
    Some((get_attr_str(element, b"name").unwrap_or_default(), value))
}

/// Map a picture's preset geometry to a renderable clip shape
/// (PowerPoint "crop to shape"); unsupported geometries clip nothing.
fn picture_clip_shape(
    prst: Option<&str>,
    adjustments: &[(String, f64)],
) -> Option<crate::ir::ImageClipShape> {
    let adjust: f64 = (adjustments.first()).map_or(0.16667, |(_, value)| value / 100_000.0);
    match prst? {
        "ellipse" => Some(crate::ir::ImageClipShape::Ellipse),
        "roundRect" => Some(crate::ir::ImageClipShape::RoundedRect(
            adjust.clamp(0.0, 0.5),
        )),
        _ => None,
    }
}

fn parse_fill_rect(element: &BytesStart<'_>) -> Option<crate::ir::ImageFillRect> {
    let fraction = |name| {
        get_attr_str(element, name)
            .and_then(|text| {
                let value = if let Some(percent) = text.strip_suffix('%') {
                    percent.parse::<f64>().ok()? / 100.0
                } else {
                    text.parse::<f64>().ok()? / 100_000.0
                };
                value.is_finite().then_some(value)
            })
            .unwrap_or(0.0)
    };
    let rect = crate::ir::ImageFillRect {
        left: fraction(b"l"),
        top: fraction(b"t"),
        right: fraction(b"r"),
        bottom: fraction(b"b"),
    };
    (rect != crate::ir::ImageFillRect::default()).then_some(rect)
}

/// A negative `a:srcRect` side takes the source rectangle past the picture's
/// edge, so the picture covers only part of its frame: the share of the frame
/// left empty on each side.
fn parse_crop_margin(element: &BytesStart<'_>) -> Option<crate::ir::ImageFillRect> {
    let sides = parse_fill_rect(element)?;
    let width = 1.0 - sides.left - sides.right;
    let height = 1.0 - sides.top - sides.bottom;
    let covers = |length: f64| length.is_finite() && length > 0.0;
    if !(covers(width) && covers(height)) {
        return None;
    }
    let margin = |side: f64, length: f64| (-side).max(0.0) / length;
    let rect = crate::ir::ImageFillRect {
        left: margin(sides.left, width),
        top: margin(sides.top, height),
        right: margin(sides.right, width),
        bottom: margin(sides.bottom, height),
    };
    (rect != crate::ir::ImageFillRect::default()).then_some(rect)
}

/// Map the shape's clip back through destination stretch and source cropping.
/// The renderer applies those transforms later, after these masks are baked.
fn picture_mask_source_frame(
    crop: Option<ImageCrop>,
    fill_rect: Option<crate::ir::ImageFillRect>,
) -> (f64, f64, f64, f64) {
    let (left, top, width, height) = crop_kept_fractions(crop).unwrap_or((0.0, 0.0, 1.0, 1.0));
    let fill = fill_rect.unwrap_or_default();
    let fill_width = 1.0 - fill.left - fill.right;
    let fill_height = 1.0 - fill.top - fill.bottom;
    if !(fill_width.is_finite() && fill_height.is_finite() && fill_width > 0.0 && fill_height > 0.0)
    {
        return (left, top, width, height);
    }
    (
        left - fill.left * width / fill_width,
        top - fill.top * height / fill_height,
        width / fill_width,
        height / fill_height,
    )
}

/// Samples per point a mask's edge needs to look smooth.
const MASK_SAMPLES_PER_PT: f64 = 2.0;
const MAX_MASK_SIDE: f64 = 2400.0;
const MAX_MASK_SAMPLES: u64 = 24_000_000;

/// A bitmap coarser than the edge it is to be cut along, each sample repeated
/// until it is fine enough. `None` when it already is.
fn fine_enough_to_mask(
    data: &[u8],
    (width_pt, height_pt): (f64, f64),
) -> Option<(Vec<u8>, ImageFormat)> {
    let picture = crate::render::load_picture(data)?;
    let times = |samples: u32, length: f64| {
        let wanted: f64 = (length * MASK_SAMPLES_PER_PT).min(MAX_MASK_SIDE);
        (wanted / f64::from(samples.max(1))).ceil().max(1.0) as u32
    };
    let (across, down) = (
        times(picture.width(), width_pt),
        times(picture.height(), height_pt),
    );
    if across == 1 && down == 1 {
        return None;
    }
    let width: u32 = picture.width().checked_mul(across)?;
    let height: u32 = picture.height().checked_mul(down)?;
    if u64::from(width) * u64::from(height) > MAX_MASK_SAMPLES {
        return None;
    }
    let picture = picture.into_rgba8();
    let repeated = image::RgbaImage::from_fn(width, height, |x, y| {
        *picture.get_pixel(x / across, y / down)
    });
    let mut out = std::io::Cursor::new(Vec::new());
    repeated.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some((out.into_inner(), ImageFormat::Png))
}

/// Zero the alpha outside the inscribed ellipse and re-encode as PNG.
fn apply_ellipse_mask(
    data: &[u8],
    crop: Option<ImageCrop>,
    fill_rect: Option<crate::ir::ImageFillRect>,
) -> Option<(Vec<u8>, ImageFormat)> {
    let decoded = crate::render::load_picture(data)?;
    let mut rgba = decoded.into_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let (left, top, kept_width, kept_height) = picture_mask_source_frame(crop, fill_rect);
    for (x, y, pixel) in rgba.enumerate_pixels_mut() {
        let nx = (((f64::from(x) + 0.5) / f64::from(width) - left) / kept_width) * 2.0 - 1.0;
        let ny = (((f64::from(y) + 0.5) / f64::from(height) - top) / kept_height) * 2.0 - 1.0;
        if nx * nx + ny * ny > 1.0 {
            pixel[3] = 0;
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rgba)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some((out.into_inner(), ImageFormat::Png))
}

/// The fraction of the source an `a:srcRect` keeps, as `(left, top, kept
/// width, kept height)`, mirroring the clamps of the renderer's crop.
///
/// `None` when there is no crop to apply — absent, empty, or degenerate
/// (nothing kept) — the three cases where the renderer leaves the asset at
/// its full extent, so a clip must span the full box too.
fn crop_kept_fractions(crop: Option<ImageCrop>) -> Option<(f64, f64, f64, f64)> {
    let crop: ImageCrop = crop.filter(|crop| !crop.is_empty())?;
    let left: f64 = crop.left.clamp(0.0, 1.0);
    let top: f64 = crop.top.clamp(0.0, 1.0);
    let kept_w: f64 = 1.0 - left - crop.right.clamp(0.0, 1.0);
    let kept_h: f64 = 1.0 - top - crop.bottom.clamp(0.0, 1.0);
    (kept_w > 0.0 && kept_h > 0.0).then_some((left, top, kept_w, kept_h))
}

/// Clip an SVG to `subpaths` by wrapping its content in a `<clipPath>`.
///
/// An SVG has no raster to mask, so [`apply_path_mask`] could not touch one
/// and a curved panel rendered as its bounding rectangle (issue #897). The
/// subpaths arrive normalised to 0..1 of the picture box, so they scale onto
/// the root's own `viewBox`, or its size without one, to become user-space
/// coordinates.
///
/// `crop` is the picture's `a:srcRect`, applied later by the renderer by
/// narrowing the viewBox: the picture box maps onto the region that
/// narrowing keeps, not the full viewBox (issue #1018).
///
/// Returns `None` when the root states no usable box, leaving the asset
/// alone rather than clipping it against guessed units.
fn clip_svg_to_path(
    data: &[u8],
    faces: &[Vec<Subpath>],
    crop: Option<ImageCrop>,
    fill_rect: Option<crate::ir::ImageFillRect>,
) -> Option<Vec<u8>> {
    use std::fmt::Write as _;

    let text = crate::render::svg_guard::text_of(data);
    let svg = crate::parser::svg_colors::SvgText::parse(&text)?;
    let (width, height) = svg.size()?;
    let (left, top, kept_width, kept_height) = picture_mask_source_frame(crop, fill_rect);
    let (frame_x, frame_y, frame_w, frame_h) = (
        width * left,
        height * top,
        width * kept_width,
        height * kept_height,
    );

    // One path, whatever the faces: with a path for each the PDF writer cuts by
    // a mask, which leaves seams and which PDF/A-1b forbids. A clip region is an
    // area however the geometry ended, so every subpath closes here whether or
    // not it stated `a:close`.
    let mut path: String = String::new();
    for subpath in super::face_union::union(faces)
        .iter()
        .filter(|path| path.vertices.len() >= 3)
    {
        for (index, (fx, fy)) in subpath.vertices.iter().enumerate() {
            let _ = write!(
                path,
                "{} {} {} ",
                if index == 0 { "M" } else { "L" },
                format_svg_number(frame_x + fx * frame_w),
                format_svg_number(frame_y + fy * frame_h),
            );
        }
        path.push_str("Z ");
    }
    let path: &str = path.trim_end();
    // No face at all, as in a connector, shows nothing of the picture.
    if path.is_empty() && !faces.is_empty() {
        return None;
    }
    let clip: String = if path.is_empty() {
        String::new()
    } else {
        format!(
            "<path style=\"display:inline;transform:scale(1)\" clip-rule=\"evenodd\" d=\"{path}\"/>"
        )
    };
    let clip: String = format!(
        "<clipPath id=\"o2pPicClip\" style=\"transform:scale(1)\" \
         clipPathUnits=\"userSpaceOnUse\">{clip}</clipPath>"
    );
    svg.within("clip-path:url(#o2pPicClip)", &clip)
}

/// Centre-crop an SVG viewport to `target_width / target_height`.
///
/// PowerPoint Cameo preserves the live feed's proportions while covering its
/// picture frame. Rewriting both the `viewBox` and root viewport preserves that
/// behaviour through Typst's later explicit-width-and-height stretch.
fn cover_crop_svg_to_aspect_ratio(
    data: &[u8],
    target_width: f64,
    target_height: f64,
) -> Option<Vec<u8>> {
    if !(target_width.is_finite()
        && target_height.is_finite()
        && target_width > 0.0
        && target_height > 0.0)
    {
        return None;
    }

    let text: &str = std::str::from_utf8(data).ok()?;
    let open_end: usize = text.find('>')?;
    let head: &str = &text[..open_end];
    if !head.trim_start().starts_with("<svg") {
        return None;
    }
    let attr_start: usize = head.find("viewBox=\"")? + "viewBox=\"".len();
    let attr_len: usize = head[attr_start..].find('"')?;
    let values: Vec<f64> = head[attr_start..attr_start + attr_len]
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|part| !part.is_empty())
        .map(str::parse::<f64>)
        .collect::<Result<Vec<f64>, _>>()
        .ok()?;
    let [x, y, width, height] = values[..] else {
        return None;
    };
    if !(x.is_finite()
        && y.is_finite()
        && width.is_finite()
        && height.is_finite()
        && width > 0.0
        && height > 0.0)
    {
        return None;
    }

    let target_aspect_ratio: f64 = target_width / target_height;
    let source_aspect_ratio: f64 = width / height;
    let (kept_x, kept_y, kept_width, kept_height): (f64, f64, f64, f64) =
        if source_aspect_ratio > target_aspect_ratio {
            let kept_width: f64 = height * target_aspect_ratio;
            (x + (width - kept_width) / 2.0, y, kept_width, height)
        } else {
            let kept_height: f64 = width / target_aspect_ratio;
            (x, y + (height - kept_height) / 2.0, width, kept_height)
        };

    let replacement: String = format!(
        "viewBox=\"{} {} {} {}\"",
        format_svg_number(kept_x),
        format_svg_number(kept_y),
        format_svg_number(kept_width),
        format_svg_number(kept_height)
    );
    let mut out: String = String::with_capacity(text.len() + replacement.len());
    out.push_str(&text[..attr_start - "viewBox=\"".len()]);
    out.push_str(&replacement);
    out.push_str(&text[attr_start + attr_len + 1..]);

    let out: String = replace_svg_root_length(&out, "width", kept_width);
    let out: String = replace_svg_root_length(&out, "height", kept_height);
    Some(out.into_bytes())
}

/// Rewrite one root `<svg>` length while preserving its unit suffix.
fn replace_svg_root_length(text: &str, name: &str, value: f64) -> String {
    let Some(open_end) = text.find('>') else {
        return text.to_string();
    };
    let needle: String = format!("{name}=\"");
    let Some(offset) = text[..open_end].find(&needle) else {
        return text.to_string();
    };
    let start: usize = offset + needle.len();
    let Some(len) = text[start..open_end].find('"') else {
        return text.to_string();
    };
    let old: &str = &text[start..start + len];
    let unit: &str = old.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-');
    format!(
        "{}{}{}{}",
        &text[..start],
        format_svg_number(value),
        unit,
        &text[start + len..]
    )
}

/// A number for SVG markup: no exponent, and no trailing zeros to read past.
fn format_svg_number(value: f64) -> String {
    let rounded: f64 = (value * 1000.0).round() / 1000.0;
    let mut text: String = format!("{rounded}");
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    text
}

/// Clear the alpha of every pixel outside `subpaths`, and re-encode as PNG.
///
/// A picture may carry an `a:custGeom` just as a shape does — the deck on #872
/// clips its team photos to circles and its background art to discs that way —
/// and Typst's corner radius cannot express those, so the clip is baked into
/// the alpha channel the same way [`apply_ellipse_mask`] bakes an ellipse.
///
/// Subpaths are normalized to 0..1 of the picture box and each face is filled
/// even-odd, so an inner boundary carves a hole (issues #866, #870).
fn apply_path_mask(
    data: &[u8],
    faces: &[Vec<Subpath>],
    crop: Option<ImageCrop>,
    fill_rect: Option<crate::ir::ImageFillRect>,
) -> Option<(Vec<u8>, ImageFormat)> {
    let decoded = crate::render::load_picture(data)?;
    let mut rgba = decoded.into_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    // The renderer crops the bitmap after this mask is baked, so the path is
    // evaluated in the cropped frame's coordinates: a full-bitmap mapping
    // would clip the pre-crop artwork instead (issue #1018).
    let (frame_x, frame_y, frame_w, frame_h) = picture_mask_source_frame(crop, fill_rect);
    let mut row_faces: Vec<Vec<f64>> = vec![Vec::new(); faces.len()];
    for (y, row) in rgba.enumerate_rows_mut() {
        let py = ((f64::from(y) + 0.5) / f64::from(height) - frame_y) / frame_h;
        for (crossings, face) in row_faces.iter_mut().zip(faces) {
            row_crossings(face, py, crossings);
        }
        row_faces.retain(|crossings| !crossings.is_empty());
        for (x, _, pixel) in row {
            let px = ((f64::from(x) + 0.5) / f64::from(width) - frame_x) / frame_w;
            // Inside a face where an odd number of its edges lie further on.
            if !(row_faces.iter())
                .any(|face| (face.len() - face.partition_point(|&at| at <= px)) % 2 == 1)
            {
                pixel[3] = 0;
            }
        }
        row_faces.resize_with(faces.len(), Vec::new);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rgba)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some((out.into_inner(), ImageFormat::Png))
}

/// Where a horizontal line at `py` crosses the edges of `subpaths`, from left
/// to right.
///
/// Each subpath is treated as closed, as a filled region is: DrawingML closes
/// an unclosed outline to fill it and only leaves it open for the stroke.
fn row_crossings(subpaths: &[Subpath], py: f64, crossings: &mut Vec<f64>) {
    crossings.clear();
    for vertices in subpaths.iter().map(|path| &path.vertices) {
        if vertices.len() < 3 {
            continue;
        }
        for index in 0..vertices.len() {
            let (x1, y1) = vertices[index];
            let (x2, y2) = vertices[(index + 1) % vertices.len()];
            // A horizontal edge cannot be crossed by a horizontal line, and the
            // half-open test keeps a vertex from counting twice.
            if (y1 > py) != (y2 > py) {
                crossings.push(x1 + (py - y1) / (y2 - y1) * (x2 - x1));
            }
        }
    }
    crossings.sort_unstable_by(f64::total_cmp);
}

/// Apply a parsed solid fill color to the appropriate target based on the current context.
#[allow(clippy::too_many_arguments)]
fn apply_solid_fill_color(
    ctx: SolidFillCtx,
    parsed: &ParsedColor,
    shape: &mut ShapeState,
    run_style: &mut TextStyle,
    end_run_style: &mut TextStyle,
    paragraph_default_style: &mut TextStyle,
    bullet_def: &mut PptxBulletDefinition,
    pic: &mut PictureState,
) {
    match ctx {
        SolidFillCtx::ShapeFill => {
            shape.fill = parsed.color;
            if let Some(alpha) = parsed.alpha {
                shape.opacity = Some(alpha);
            }
        }
        SolidFillCtx::LineFill => {
            shape.ln_color = parsed.color;
            shape.ln_gradient = None;
            shape.ln_alpha = parsed.alpha;
        }
        SolidFillCtx::RunFill => {
            run_style.color = parsed.color;
            run_style.color_alpha = parsed.alpha;
            run_style.glyph_fill = None;
        }
        SolidFillCtx::EndParaFill => {
            end_run_style.color = parsed.color;
            end_run_style.color_alpha = parsed.alpha;
            end_run_style.glyph_fill = None;
        }
        SolidFillCtx::ParagraphDefaultFill => {
            paragraph_default_style.color = parsed.color;
            paragraph_default_style.color_alpha = parsed.alpha;
            paragraph_default_style.glyph_fill = None;
        }
        SolidFillCtx::RunHighlight => run_style.highlight = parsed.color,
        SolidFillCtx::EndParaHighlight => end_run_style.highlight = parsed.color,
        SolidFillCtx::ParagraphDefaultHighlight => {
            paragraph_default_style.highlight = parsed.color;
        }
        SolidFillCtx::BulletFill => {
            bullet_def.color = parsed.color.map(PptxBulletColorSource::Explicit);
        }
        SolidFillCtx::PicFill => {
            pic.fill = parsed.color;
            pic.fill_alpha = parsed.alpha;
        }
        SolidFillCtx::PicLineFill => {
            pic.ln_color = parsed.color;
            pic.ln_alpha = parsed.alpha;
        }
        SolidFillCtx::None => {}
    }
}

// ── SlideXmlParser state machine ────────────────────────────────────────

/// The theme of a slide master, with the table styles resolved with it so far:
/// one set for each color map its slides use.
pub(super) struct MasterTheme {
    theme: ThemeData,
    table_styles: RefCell<Vec<(ColorMapData, Rc<table_styles::TableStyleMap>)>>,
}

impl MasterTheme {
    fn table_styles<R: Read + std::io::Seek>(
        &self,
        color_map: &ColorMapData,
        archive: &mut ZipArchive<R>,
    ) -> Rc<table_styles::TableStyleMap> {
        let mut resolved = self.table_styles.borrow_mut();
        if let Some((_, styles)) = resolved.iter().find(|(known, _)| known == color_map) {
            return Rc::clone(styles);
        }
        let styles = Rc::new(load_table_styles(archive, &self.theme, color_map));
        resolved.push((color_map.clone(), Rc::clone(&styles)));
        styles
    }
}

/// The masters' themes read so far, by the master's path. `None` marks a
/// master without a theme that can be read.
#[derive(Default)]
pub(super) struct MasterThemes(RefCell<HashMap<String, Option<Rc<MasterTheme>>>>);

impl MasterThemes {
    fn get<R: Read + std::io::Seek>(
        &self,
        master_path: &str,
        archive: &mut ZipArchive<R>,
        swaps_effect_colors: bool,
    ) -> Option<Rc<MasterTheme>> {
        self.0
            .borrow_mut()
            .entry(master_path.to_string())
            .or_insert_with(|| {
                load_master_theme(master_path, archive).map(|mut theme| {
                    theme.swaps_effect_colors = swaps_effect_colors;
                    Rc::new(MasterTheme {
                        theme,
                        table_styles: RefCell::default(),
                    })
                })
            })
            .clone()
    }
}

/// Where the caller asks for something other than PowerPoint's own export.
/// The [`ConvertOptions`] of the same names say what each does.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct SlideChoices {
    include_hidden_objects: bool,
    print_full_chart_text: bool,
    shrink_overflowing_text: bool,
    straighten_wordart: bool,
    true_effect_colors: bool,
    /// What date fields print; `None` for the text they save.
    date: Option<SlideMoment>,
    /// Leave text to the layout Word's and Excel's own text goes through, and
    /// draw nothing warped or seen by a camera, which only slides show.
    pub(super) not_powerpoint: bool,
}

impl SlideChoices {
    pub(super) fn new(options: &ConvertOptions) -> Self {
        Self {
            include_hidden_objects: options.include_hidden_objects,
            print_full_chart_text: options.print_full_chart_text,
            shrink_overflowing_text: options.shrink_overflowing_text,
            straighten_wordart: options.straighten_wordart,
            true_effect_colors: options.true_effect_colors,
            date: super::date_fields::moment(options.slide_date),
            not_powerpoint: false,
        }
    }

    /// For a drawing in a Word or Excel file. PowerPoint's text rules were
    /// measured on slides only.
    pub(super) fn outside_powerpoint() -> Self {
        Self {
            not_powerpoint: true,
            ..Self::default()
        }
    }
}

/// Deck-level resources that are identical for every slide.
///
/// Bundled so `parse_single_slide` takes them as one value; passing them
/// separately put it over `clippy::too_many_arguments`.
#[derive(Clone, Copy)]
pub(super) struct PresentationResources<'a> {
    pub(super) theme: &'a ThemeData,
    pub(super) table_styles: &'a table_styles::TableStyleMap,
    /// `p:defaultTextStyle/a:lvl1pPr/a:defRPr/@sz`, the size a text body falls
    /// back to when its own chain declares none (issue #675).
    pub(super) default_text_size_pt: Option<f64>,
    pub(super) presentation_xml: &'a str,
    pub(super) master_themes: &'a MasterThemes,
    pub(super) choices: SlideChoices,
    /// The page each printed slide occupies, for slide links (issue #2473).
    pub(super) deck: &'a super::links::DeckPages,
}

/// Shared read-only inputs for parsing one slide-layer XML part.
///
/// Groups the per-slide references that every sub-parser needs, so they
/// travel as one value instead of six positional parameters.
#[derive(Clone, Copy)]
pub(super) struct SlideParseContext<'a> {
    pub(super) images: &'a SlideImageMap,
    /// The slide's 1-based position in the deck, for `<a:fld type="slidenum">`.
    pub(super) slide_number: u32,
    pub(super) theme: &'a ThemeData,
    pub(super) color_map: &'a ColorMapData,
    pub(super) warning_context: &'a str,
    pub(super) inherited_text_body_defaults: &'a PptxTextBodyStyleDefaults,
    /// The same for a table's cells.
    pub(super) table_text_defaults: &'a PptxTextBodyStyleDefaults,
    pub(super) table_styles: &'a table_styles::TableStyleMap,
    /// `p:defaultTextStyle/a:lvl1pPr/a:defRPr/@sz`, the size a text body
    /// falls back to when its own chain declares none (issue #675).
    pub(super) default_text_size_pt: Option<f64>,
    /// Resolved slide fill for shapes that set `useBgFill="1"`.
    pub(super) background: &'a ResolvedBackground,
    /// Click actions of the part being parsed, as shown on the page it prints
    /// on. `None` where no link can be resolved (embedded drawings).
    pub(super) links: Option<&'a super::links::PartLinks<'a>>,
    /// The groups around the shapes being parsed, outermost first.
    pub(super) groups: &'a [super::group_frame::GroupFrame],
    /// How the diagram being parsed is seen as a whole.
    pub(super) diagram_view: Option<&'a DiagramView>,
    /// The shapes are not a slide's own, but a SmartArt drawing's or made up
    /// for a table's cells: they need no place to print.
    pub(super) prints_unplaced: bool,
    pub(super) choices: SlideChoices,
}

/// Bundles the 20+ mutable state variables of the slide XML event loop
/// into a single struct, with methods for each event type.
///
/// The XML reader is passed to each handler rather than stored, because
/// several sub-parsers (`parse_pptx_table`, `parse_group_shape`, etc.)
/// need `&mut Reader` to consume nested elements.
struct SlideXmlParser<'a> {
    // ── Context references (immutable for the parse lifetime) ────────
    xml: &'a str,
    ctx: SlideParseContext<'a>,

    // ── Options ─────────────────────────────────────────────────────
    /// When true, shapes with `<p:ph>` (placeholder) are skipped.
    /// Used when parsing master/layout layers whose placeholder content
    /// should not render unless the slide overrides it.
    skip_placeholders: bool,
    /// The layout/master placeholder chain a slide placeholder inherits from.
    /// Supplies geometry to one that omits `<a:xfrm>`, and shape fill to one
    /// that declares no fill — the two are looked up independently. None
    /// outside slide-layer parsing.
    placeholder_geometry: Option<&'a PlaceholderGeometryMap>,

    // ── Output accumulators ─────────────────────────────────────────
    elements: Vec<FixedElement>,
    warnings: Vec<ConvertWarning>,

    // ── Shape state (`<p:sp>`) ──────────────────────────────────────
    in_shape: bool,
    shape: ShapeState,

    // ── Text body state (`<p:txBody>`) ──────────────────────────────
    in_txbody: bool,
    paragraphs: Vec<PptxParagraphEntry>,
    text_box: PptxTextBoxSettings,
    text_body_style_defaults: PptxTextBodyStyleDefaults,

    // ── Paragraph state (`<a:p>`) ───────────────────────────────────
    in_para: bool,
    para_style: ParagraphStyle,
    para_level: u32,
    /// The run properties a run of the open paragraph starts from: the list
    /// level's defaults overlaid with the paragraph's own `<a:pPr>/<a:defRPr>`.
    para_default_run_style: TextStyle,
    para_end_run_style: TextStyle,
    /// Whether the open paragraph wrote an `<a:endParaRPr>` element.
    /// An absent mark takes no inherited face onto the line (issue #1645).
    para_declares_end_para_rpr: bool,
    para_bullet_definition: PptxBulletDefinition,
    in_ln_spc: bool,
    in_spc_bef: bool,
    in_spc_aft: bool,
    runs: Vec<Run>,

    // ── Run state (`<a:r>`, `<a:fld>`) ──────────────────────────────
    in_run: bool,
    in_soft_line_break: bool,
    run_style: TextStyle,
    run_text: String,
    run_has_explicit_underline: bool,
    run_marker_style_before_hyperlink: Option<TextStyle>,
    /// Where the current run's `a:hlinkClick` leads (issue #2473).
    run_href: Option<crate::ir::LinkTarget>,
    first_run_marker_style_override: Option<TextStyle>,
    /// `<a:fld type>` of the run being read; `None` for a literal `<a:r>`.
    run_field_type: Option<String>,
    /// The `lang` of that field's `<a:rPr>`.
    run_field_language: Option<String>,

    /// The first run of the equation being read, and where its XML starts.
    equation: Option<(usize, usize)>,
    /// How the paragraph's `m:oMathPara` aligns its equation.
    /// Where the equations of the paragraph stand, and whether the lines of a
    /// wrapped one start together.
    equation_alignment: Option<(Alignment, bool)>,

    // ── Inline tracking flags ───────────────────────────────────────
    in_text: bool,
    in_rpr: bool,
    /// Which typeface slots the open rPr, endParaRPr or paragraph defRPr
    /// already filled, so its own declaration replaces the inherited face and
    /// a duplicate slot does not override the first declaration.
    rpr_typefaces: PptxRunPropertyTypefaces,
    in_end_para_rpr: bool,
    /// Inside the open paragraph's `<a:pPr>/<a:defRPr>`.
    in_para_default_rpr: bool,
    solid_fill_ctx: SolidFillCtx,
    /// Inside `<a:lnRef>` within `<p:style>` — for resolving fallback line color.
    in_style_ln_ref: bool,
    /// Inside `<a:fillRef>` within `<p:style>` — for resolving fallback fill color.
    in_style_fill_ref: bool,
    in_style_effect_ref: bool,
    /// Inside `<a:fontRef>` within `<p:style>` — for resolving fallback text color.
    in_style_font_ref: bool,

    // ── Picture state (`<p:pic>`) ───────────────────────────────────
    in_pic: bool,
    pic: PictureState,

    // ── Graphic frame state (`<p:graphicFrame>`) ────────────────────
    in_graphic_frame: bool,
    gf: GraphicFrameState,
    /// The VML shape of the `p:control` being read, until its `p:pic` comes.
    control_shape: Option<String>,
    frame_slots: Vec<(String, usize)>,
}

impl<'a> SlideXmlParser<'a> {
    /// Whether the theme line style the shape refers to draws a line: style 0
    /// is "no line", and so is one that states no fill, whatever colour the
    /// reference holds.
    fn style_line_paints(&self) -> bool {
        self.shape.style_ln_idx.is_some_and(|index| {
            !index
                .checked_sub(1)
                .and_then(|at| self.ctx.theme.line_styles.get(at))
                .is_some_and(|style| style.unpainted)
        })
    }

    fn new(xml: &'a str, ctx: SlideParseContext<'a>) -> Self {
        Self {
            xml,
            ctx,

            skip_placeholders: false,
            placeholder_geometry: None,

            elements: Vec::new(),
            warnings: Vec::new(),

            in_shape: false,
            shape: ShapeState::default(),

            in_txbody: false,
            paragraphs: Vec::new(),
            text_box: PptxTextBoxSettings::default(),
            text_body_style_defaults: PptxTextBodyStyleDefaults::default(),

            in_para: false,
            para_style: ParagraphStyle::default(),
            para_level: 0,
            para_default_run_style: TextStyle::default(),
            para_end_run_style: TextStyle::default(),
            para_declares_end_para_rpr: false,
            para_bullet_definition: PptxBulletDefinition::default(),
            in_ln_spc: false,
            in_spc_bef: false,
            in_spc_aft: false,
            runs: Vec::new(),

            in_run: false,
            in_soft_line_break: false,
            run_field_type: None,
            run_field_language: None,
            run_style: TextStyle::default(),
            run_text: String::new(),
            run_has_explicit_underline: false,
            run_marker_style_before_hyperlink: None,
            run_href: None,
            first_run_marker_style_override: None,

            equation: None,
            equation_alignment: None,
            in_text: false,
            in_rpr: false,
            rpr_typefaces: PptxRunPropertyTypefaces::default(),
            in_end_para_rpr: false,
            in_para_default_rpr: false,
            solid_fill_ctx: SolidFillCtx::None,
            in_style_ln_ref: false,
            in_style_fill_ref: false,
            in_style_effect_ref: false,
            in_style_font_ref: false,

            in_pic: false,
            pic: PictureState::default(),

            in_graphic_frame: false,
            gf: GraphicFrameState::default(),
            control_shape: None,
            frame_slots: Vec::new(),
        }
    }

    /// Handle an `Event::Start` element by trying each domain sub-handler in
    /// the original dispatch order.
    fn handle_start(&mut self, reader: &mut Reader<&[u8]>, e: &BytesStart<'_>) {
        self.observe_visibility(e);
        // An underline has a paint of its own, which is not the text's.
        if matches!(e.local_name().as_ref(), b"uFill" | b"uLn")
            && (self.in_rpr || self.in_end_para_rpr || self.in_para_default_rpr)
        {
            let color = super::text::underline_color(
                reader,
                e.local_name().as_ref(),
                self.ctx.theme,
                self.ctx.color_map,
            );
            if self.in_rpr && e.local_name().as_ref() == b"uFill" {
                self.run_style.underline_color = color;
            }
            return;
        }
        if self.handle_scene3d(e, Some(reader)) {
            return;
        }
        if e.local_name().as_ref() == b"prstTxWarp" && self.in_shape && self.in_txbody {
            self.shape.text_warp = TextWarp::read(e, Some(reader));
            return;
        }
        if e.local_name().as_ref() == b"buBlip" && self.in_para && !self.in_run {
            self.para_bullet_definition.kind = parse_pptx_bullet_picture(reader);
            return;
        }
        let _ = self.handle_start_frames_tables_groups(reader, e)
            || self.handle_start_shape_tree(reader, e)
            || self.handle_start_text_body(reader, e)
            || self.handle_start_fill_colors_and_style_refs(reader, e)
            || self.handle_start_picture(e);
    }

    /// Read an `<a:scene3d>` or `<a:sp3d>`. `reader` is given for a start tag,
    /// whose contents are then read too.
    fn handle_scene3d(&mut self, e: &BytesStart<'_>, reader: Option<&mut Reader<&[u8]>>) -> bool {
        let is_scene: bool = match e.local_name().as_ref() {
            b"scene3d" => true,
            b"sp3d" => false,
            _ => return false,
        };
        let slot: &mut Option<Scene3d> = if self.in_shape && self.in_txbody {
            &mut self.shape.text_scene
        } else if self.in_shape && self.shape.in_sp_pr {
            &mut self.shape.scene
        } else if self.in_pic && self.pic.in_sp_pr {
            // Its children say how deep; the empty form says nothing.
            self.pic.is_solid |= !is_scene && reader.is_some();
            &mut self.pic.scene
        } else {
            return false;
        };
        let scene: &mut Scene3d = slot.get_or_insert_default();
        if !is_scene {
            scene.read_solid(e);
        }
        if let Some(reader) = reader {
            if is_scene {
                scene.read_scene(reader);
            } else {
                scene.read_solid_colors(reader, self.ctx.theme, self.ctx.color_map);
            }
        }
        true
    }

    /// Note an object's own `<p:cNvPr hidden="1">`, which PowerPoint honours
    /// by leaving the object out.
    fn observe_visibility(&mut self, e: &BytesStart<'_>) {
        if e.local_name().as_ref() != b"cNvPr" || !super::shapes::is_hidden_drawing(e) {
            return;
        }
        if self.in_shape {
            self.shape.hidden = true;
        } else if self.in_pic {
            self.pic.hidden = true;
        } else if self.in_graphic_frame {
            self.gf.hidden = true;
        }
    }

    /// Graphic frames, embedded tables, and shape groups.
    ///
    /// Returns `true` when the element was dispatched here. The sub-handlers
    /// preserve the original single-match arm order: each owns a contiguous
    /// slice of it, so guard overlap between slices keeps its old priority.
    fn handle_start_frames_tables_groups(
        &mut self,
        reader: &mut Reader<&[u8]>,
        e: &BytesStart<'_>,
    ) -> bool {
        let local = e.local_name();
        match local.as_ref() {
            b"graphicFrame" if !self.in_shape && !self.in_pic && !self.in_graphic_frame => {
                self.in_graphic_frame = true;
                self.gf.reset();
            }
            // An OLE object's preview picture has a transform of its own.
            b"xfrm" if self.in_graphic_frame && !self.in_shape && !self.in_pic => {
                self.gf.in_xfrm = true;
            }
            b"tbl" if self.in_graphic_frame => {
                let placed = place_in_groups(
                    self.ctx.groups,
                    Placement {
                        x: self.gf.x,
                        y: self.gf.y,
                        cx: self.gf.cx,
                        cy: self.gf.cy,
                        ..Placement::default()
                    },
                );
                (self.gf.x, self.gf.y) = (placed.x, placed.y);
                (self.gf.cx, self.gf.cy) = (placed.cx, placed.cy);
                let start = reader.buffer_position() as usize;
                if let Ok(mut table) = parse_pptx_table(
                    reader,
                    self.ctx.theme,
                    self.ctx.color_map,
                    self.ctx.table_styles,
                    self.ctx.default_text_size_pt,
                    self.ctx.links,
                    self.ctx.choices.date,
                ) {
                    scale_pptx_table_columns_to_frame(&mut table, emu_to_pt(self.gf.cx));
                    // PowerPoint treats each `a:tr/@h` as a floor and grows
                    // rows from their content; preserve those floors instead
                    // of scaling them to the graphic frame's `cy` (#1253, #2013).
                    table.use_content_driven_row_heights = true;
                    table.powerpoint = self
                        .xml
                        .get(start..reader.buffer_position() as usize)
                        .and_then(|xml| {
                            let origin = (emu_to_pt(self.gf.x), emu_to_pt(self.gf.y));
                            super::table_layout::parse_powerpoint_table(xml, origin, &self.ctx)
                        })
                        .map(Box::new);
                    if !self.gf.hidden {
                        self.elements.push(FixedElement {
                            x: emu_to_pt(self.gf.x),
                            y: emu_to_pt(self.gf.y),
                            width: emu_to_pt(self.gf.cx),
                            height: emu_to_pt(self.gf.cy),
                            kind: FixedElementKind::Table(table),
                        });
                    }
                }
            }
            b"oleObj" if self.in_graphic_frame => {
                self.gf.ole_shape = get_attr_str(e, b"spid");
            }
            b"control" if !self.in_shape && !self.in_pic => {
                self.control_shape = get_attr_str(e, b"spid");
            }
            b"grpSp" if !self.in_shape && !self.in_pic && !self.in_graphic_frame => {
                if let Ok((group_elems, group_warnings)) =
                    parse_group_shape(reader, self.xml, &self.ctx, self.placeholder_geometry)
                {
                    self.elements.extend(group_elems);
                    self.warnings.extend(group_warnings);
                }
            }
            _ => return false,
        }
        true
    }

    /// Shape (`sp`/`cxnSp`) tree: geometry, fills, outline, placeholders (plus picture geometry arms that share this dispatch range).
    ///
    /// Returns `true` when the element was dispatched here. The sub-handlers
    /// preserve the original single-match arm order: each owns a contiguous
    /// slice of it, so guard overlap between slices keeps its old priority.
    /// The style of the run properties being read, if any are.
    fn open_run_style(&mut self) -> Option<&mut TextStyle> {
        if self.in_rpr {
            Some(&mut self.run_style)
        } else if self.in_end_para_rpr {
            Some(&mut self.para_end_run_style)
        } else if self.in_para_default_rpr {
            Some(&mut self.para_default_run_style)
        } else {
            None
        }
    }

    fn handle_start_shape_tree(&mut self, reader: &mut Reader<&[u8]>, e: &BytesStart<'_>) -> bool {
        let local = e.local_name();
        match local.as_ref() {
            b"sp" | b"cxnSp" if !self.in_shape && !self.in_pic => {
                self.in_shape = true;
                self.shape.reset();
                self.shape.keeps_empty_text = get_attr_str(e, b"keepsEmptyText").is_some();
                self.shape.depth = 1;
                self.shape.use_bg_fill = e.local_name().as_ref() == b"sp"
                    && get_attr_str(e, b"useBgFill")
                        .is_some_and(|value| value == "1" || value == "true");
                self.in_txbody = false;
                self.paragraphs.clear();
                self.text_box = PptxTextBoxSettings::default();
            }
            b"sp" | b"cxnSp" if self.in_shape => {
                self.shape.depth += 1;
            }
            b"spPr" if self.in_shape && !self.in_txbody => {
                self.shape.in_sp_pr = true;
            }
            b"txXfrm" if self.in_shape => {
                self.shape.in_text_xfrm = true;
                self.shape.cached_text_transform = Some(CachedTextTransform {
                    rotation_deg: get_attr_i64(e, b"rot").map(|value| value as f64 / 60_000.0),
                    ..CachedTextTransform::default()
                });
            }
            b"xfrm" if self.in_shape && self.shape.in_sp_pr => {
                self.shape.in_xfrm = true;
                self.shape.has_explicit_xfrm = true;
                if let Some(rot) = get_attr_i64(e, b"rot") {
                    self.shape.rotation_deg = Some(rot as f64 / 60_000.0);
                }
                self.shape.flip_h =
                    get_attr_str(e, b"flipH").is_some_and(|v| v == "1" || v == "true");
                self.shape.flip_v =
                    get_attr_str(e, b"flipV").is_some_and(|v| v == "1" || v == "true");
            }
            b"prstGeom" if self.in_pic && self.pic.in_sp_pr => {
                self.pic.prst_geom = get_attr_str(e, b"prst");
                self.pic.in_prst_geom = true;
            }
            // A picture can crop to a custom shape as well as a preset one
            // (issue #872).
            b"custGeom" if self.in_pic && self.pic.in_sp_pr => {
                // `<a:xfrm>` precedes the geometry in `<p:spPr>`, so the box a
                // guide formula measures against is already known.
                let geometry = super::custom_geometry::parse_custom_geometry_with_text_rect(
                    reader,
                    super::geometry_guides::ShapeExtent::new(
                        self.pic.cx as f64,
                        self.pic.cy as f64,
                    ),
                );
                self.pic.custom_geometry = geometry.subpaths;
                self.pic.painted_paths = geometry.painted_paths;
            }
            b"gradFill" if self.in_pic && self.pic.in_sp_pr && !self.pic.in_ln => {
                self.pic.gradient_fill =
                    parse_shape_gradient_fill(reader, self.ctx.theme, self.ctx.color_map);
            }
            b"duotone" if self.in_pic => {
                self.pic.blip_duotone = read_duotone(reader, self.ctx.theme, self.ctx.color_map);
            }
            b"duotone" if self.shape.in_blip_fill => {
                self.shape.blip_duotone = read_duotone(reader, self.ctx.theme, self.ctx.color_map);
            }
            b"clrChange" if self.in_pic => {
                self.pic.blip_color_change =
                    parse_color_change(reader, self.ctx.theme, self.ctx.color_map);
            }
            // The extension keeps the effects, fill and line switched off
            // (`a14:hiddenEffects`), which are not to be drawn.
            b"extLst" if self.in_pic && self.pic.in_sp_pr => {
                crate::parser::xml_util::skip_element(reader, b"extLst");
            }
            b"style" if self.in_pic => {
                self.pic.style = Some(super::picture_style::read_picture_style(
                    reader,
                    self.ctx.theme,
                    self.ctx.color_map,
                ));
            }
            b"effectLst" if self.in_pic && self.pic.in_sp_pr => {
                self.pic.has_direct_effect_lst = true;
                (self.pic.effects, self.pic.fill_overlay) =
                    read_effects_and_overlay(reader, self.ctx.theme, self.ctx.color_map);
                if let Some(overlay) = &mut self.pic.fill_overlay {
                    overlay.eased &= !self.ctx.choices.not_powerpoint;
                }
            }
            b"gd" if self.in_pic && self.pic.in_prst_geom => {
                if self.pic.adjustments.len() < MAX_ADJUSTMENTS {
                    self.pic.adjustments.extend(stated_adjustment(e));
                }
            }
            b"prstGeom" if self.shape.in_sp_pr => {
                if let Some(prst) = get_attr_str(e, b"prst") {
                    self.shape.prst_geom = Some(prst);
                }
            }
            // Custom geometry is flattened to subpaths and drawn as one
            // even-odd path. A geometry that yields none still falls back to
            // a rectangle, so its fill renders as it did before
            // (issues #855, #866, #870).
            b"custGeom" if self.shape.in_sp_pr && self.shape.prst_geom.is_none() => {
                let geometry = super::custom_geometry::parse_custom_geometry_with_text_rect(
                    reader,
                    super::geometry_guides::ShapeExtent::new(
                        self.shape.cx as f64,
                        self.shape.cy as f64,
                    ),
                );
                self.shape.custom_geometry = geometry.subpaths;
                self.shape.painted_paths = geometry.painted_paths;
                self.shape.custom_text_rect = geometry.text_rect;
                self.shape.prst_geom = Some("rect".to_string());
            }
            b"noFill" if self.shape.in_sp_pr && !self.shape.in_ln && !self.in_rpr => {
                self.shape.explicit_no_fill = true;
            }
            b"noFill" if self.shape.in_ln && !self.in_rpr => {
                self.shape.explicit_no_line = true;
            }
            b"solidFill" if self.shape.in_sp_pr && !self.shape.in_ln && !self.in_rpr => {
                self.solid_fill_ctx = SolidFillCtx::ShapeFill;
            }
            b"gradFill" if self.shape.in_sp_pr && !self.shape.in_ln && !self.in_rpr => {
                let keeps_to_page: bool = keeps_to_page(e);
                self.shape.gradient_fill =
                    parse_shape_gradient_fill(reader, self.ctx.theme, self.ctx.color_map);
                if let Some(gradient) = &mut self.shape.gradient_fill {
                    gradient.axis.keeps_to_page = keeps_to_page;
                }
                if let Some(ref gradient_fill) = self.shape.gradient_fill
                    && self.shape.fill.is_none()
                {
                    self.shape.fill = gradient_fill.stops.first().map(|stop| stop.color);
                }
            }
            b"pattFill" if self.shape.in_sp_pr && !self.shape.in_ln && !self.in_rpr => {
                let preset = stated_pattern(e);
                self.shape.pattern_fill = Some(parse_shape_pattern_fill(
                    reader,
                    preset,
                    self.ctx.theme,
                    self.ctx.color_map,
                ));
            }
            b"effectLst" if self.shape.in_sp_pr && !self.shape.in_ln => {
                self.shape.has_direct_effect_lst = true;
                (self.shape.effects, self.shape.fill_overlay) =
                    read_effects_and_overlay(reader, self.ctx.theme, self.ctx.color_map);
                if let Some(overlay) = &mut self.shape.fill_overlay {
                    overlay.eased &= !self.ctx.choices.not_powerpoint;
                }
            }
            b"extLst" if self.shape.in_sp_pr && !self.in_txbody => {
                // Office extension payloads such as a16:hiddenLine are not visible shape
                // styling. If we parse nested fills here, they can overwrite the actual
                // shape fill, as seen on grouped icon ellipses that should stay white.
                crate::parser::xml_util::skip_element(reader, b"extLst");
            }
            b"ln" if self.shape.in_sp_pr => {
                self.shape.in_ln = true;
                self.shape.ln_width_emu = get_attr_i64(e, b"w");
                self.shape.ln_dash_style = BorderLineStyle::Solid;
                self.shape.ln_join = None;
                self.shape.ln_cap = crate::parser::drawingml::line_cap(e);
                self.shape.ln_compound = compound_line(e);
            }
            b"ds" if self.shape.in_ln => {
                self.shape.ln_dash_style = with_custom_dash(self.shape.ln_dash_style, e);
            }
            b"prstDash" if self.shape.in_ln => {
                self.shape.ln_dash_style = get_attr_str(e, b"val")
                    .as_deref()
                    .map(pptx_dash_to_border_style)
                    .unwrap_or(BorderLineStyle::Solid);
            }
            b"round" | b"bevel" | b"miter" if self.shape.in_ln => {
                self.shape.ln_join = drawingml_line_join(local.as_ref());
            }
            b"tailEnd" if self.shape.in_ln => {
                self.shape.tail_end = parse_line_end(e);
            }
            b"headEnd" if self.shape.in_ln => {
                self.shape.head_end = parse_line_end(e);
            }
            b"gradFill" if self.shape.in_ln && !self.in_rpr => {
                let keeps_to_page: bool = keeps_to_page(e);
                self.shape.ln_gradient =
                    parse_shape_gradient_fill(reader, self.ctx.theme, self.ctx.color_map);
                if let Some(gradient) = &mut self.shape.ln_gradient {
                    gradient.axis.keeps_to_page = keeps_to_page;
                    self.shape.ln_color = gradient.stops.first().map(|stop| stop.color);
                    self.shape.ln_alpha = gradient.stops.first().and_then(|stop| stop.alpha);
                }
            }
            b"solidFill" if self.shape.in_ln => {
                self.solid_fill_ctx = SolidFillCtx::LineFill;
            }
            b"ph" if self.in_shape => {
                self.shape.has_placeholder = true;
                self.shape.ph_type = get_attr_str(e, b"type");
                self.shape.ph_idx = get_attr_str(e, b"idx");
            }
            b"ph" if self.in_pic => {
                self.pic.has_placeholder = true;
                self.pic.ph_type = get_attr_str(e, b"type");
                self.pic.ph_idx = get_attr_str(e, b"idx");
            }
            b"ph" if self.in_graphic_frame && self.skip_placeholders => self.gf.hidden = true,
            _ => return false,
        }
        true
    }

    /// Text body: paragraphs, spacing, bullets, runs, and run properties.
    ///
    /// Returns `true` when the element was dispatched here. The sub-handlers
    /// preserve the original single-match arm order: each owns a contiguous
    /// slice of it, so guard overlap between slices keeps its old priority.
    fn handle_start_text_body(&mut self, reader: &mut Reader<&[u8]>, e: &BytesStart<'_>) -> bool {
        let local = e.local_name();
        match local.as_ref() {
            b"txBody" if self.in_shape => {
                self.in_txbody = true;
                self.text_body_style_defaults = if self.shape.has_placeholder {
                    // Placeholder text stacks the master txStyles bucket and
                    // the matching master/layout placeholder list styles.
                    self.placeholder_geometry
                        .map(|map| {
                            map.text_defaults(
                                self.shape.ph_type.as_deref(),
                                self.shape.ph_idx.as_deref(),
                            )
                        })
                        .unwrap_or_default()
                } else {
                    self.ctx.inherited_text_body_defaults.clone()
                };
                // The layout/master placeholder's `<a:bodyPr>` is the base the
                // slide's own then overrides attribute by attribute, so it has
                // to land before `<a:bodyPr>` is read a few events later.
                if self.shape.has_placeholder
                    && let Some(map) = self.placeholder_geometry
                {
                    map.body_props(self.shape.ph_type.as_deref(), self.shape.ph_idx.as_deref())
                        .apply_to(&mut self.text_box);
                }
                // Apply fontRef default text color from <p:style> to all text levels,
                // overriding inherited layout/master defaults.
                if let Some(color) = self.shape.style_font_color {
                    self.text_body_style_defaults.apply_default_color(color);
                }
                if let Some(ref font_family) = self.shape.style_font_family {
                    self.text_body_style_defaults
                        .apply_default_font_family(font_family);
                }
            }
            b"bodyPr" if self.in_shape && self.in_txbody => {
                extract_pptx_text_box_body_props(e, &mut self.text_box);
                self.shape.text_turn_deg = get_attr_i64(e, b"rot").unwrap_or(0) as f64 / 60_000.0;
                self.shape.from_word_art = get_attr_str(e, b"fromWordArt")
                    .is_some_and(|value| value == "1" || value == "true");
            }
            // Only `<a:normAutofit/>` shrinks text. `<a:spAutoFit/>` grows the
            // shape to the text and leaves the run's declared size alone
            // (ECMA-376 §21.1.2.1.2 / §21.1.2.1.3, issue #898).
            b"normAutofit" if self.in_shape && self.in_txbody => {
                extract_pptx_normal_autofit(e, &mut self.text_box);
            }
            b"lstStyle" if self.in_shape && self.in_txbody => {
                let local_defaults =
                    parse_pptx_list_style(reader, self.ctx.theme, self.ctx.color_map);
                self.text_body_style_defaults.merge_from(&local_defaults);
            }
            b"p" if self.in_txbody => self.open_paragraph(),
            b"pPr" if self.in_para && !self.in_run => {
                self.para_level = extract_paragraph_level(e);
                self.para_style = self
                    .text_body_style_defaults
                    .paragraph_style_for_level(self.para_level);
                self.para_default_run_style = self
                    .text_body_style_defaults
                    .run_style_for_level(self.para_level);
                self.para_end_run_style = self.para_default_run_style.clone();
                self.para_bullet_definition = self
                    .text_body_style_defaults
                    .bullet_for_level(self.para_level);
                extract_paragraph_props(e, &mut self.para_style);
            }
            // The paragraph's own default run properties sit between the list
            // level and each run's `<a:rPr>`: native PowerPoint draws a run
            // without `sz`, `b`, a fill or a face in whatever this element
            // states (issue #2157). Its children arrive before `</a:defRPr>`,
            // which hands the result on to the paragraph mark.
            b"defRPr" if self.in_para && !self.in_run => {
                self.in_para_default_rpr = true;
                self.rpr_typefaces.enter_run_properties();
                extract_rpr_attributes(e, &mut self.para_default_run_style);
            }
            b"lnSpc" if self.in_para && !self.in_run => {
                self.in_ln_spc = true;
            }
            b"tabLst" if self.in_para && !self.in_run => {
                self.para_style.tab_stops = Some(Vec::new());
            }
            b"tab" if self.in_para && !self.in_run => {
                extract_pptx_tab_stop(e, &mut self.para_style);
            }
            b"spcBef" if self.in_para && !self.in_run => {
                self.in_spc_bef = true;
            }
            b"spcAft" if self.in_para && !self.in_run => {
                self.in_spc_aft = true;
            }
            b"spcPct" if self.in_ln_spc => {
                extract_pptx_line_spacing_pct(e, &mut self.para_style);
            }
            b"spcPts" if self.in_ln_spc => {
                extract_pptx_line_spacing_pts(e, &mut self.para_style);
            }
            b"spcPts" if self.in_spc_bef => {
                extract_pptx_space_points(e, &mut self.para_style.space_before);
                self.para_style.space_before_percent = None;
            }
            b"spcPts" if self.in_spc_aft => {
                extract_pptx_space_points(e, &mut self.para_style.space_after);
                self.para_style.space_after_percent = None;
            }
            b"spcPct" if self.in_spc_bef => {
                extract_pptx_space_percent(e, &mut self.para_style.space_before_percent);
                self.para_style.space_before = None;
            }
            b"spcPct" if self.in_spc_aft => {
                extract_pptx_space_percent(e, &mut self.para_style.space_after_percent);
                self.para_style.space_after = None;
            }
            b"buAutoNum" if self.in_para && !self.in_run => {
                self.para_bullet_definition.kind = Some(PptxBulletKind::AutoNumber(
                    parse_pptx_auto_numbering(e, self.para_level),
                ));
            }
            b"buChar" if self.in_para && !self.in_run => {
                self.para_bullet_definition.kind = parse_pptx_bullet_marker(e, self.para_level);
            }
            b"buNone" if self.in_para && !self.in_run => {
                self.para_bullet_definition.kind = Some(PptxBulletKind::None);
            }
            b"buFontTx" if self.in_para && !self.in_run => {
                self.para_bullet_definition.font = Some(PptxBulletFontSource::FollowText);
            }
            b"buFont" if self.in_para && !self.in_run => {
                if let Some(typeface) = get_attr_str(e, b"typeface") {
                    self.para_bullet_definition.font = Some(PptxBulletFontSource::Explicit(
                        resolve_theme_font(&typeface, self.ctx.theme),
                    ));
                }
            }
            b"buClrTx" if self.in_para && !self.in_run => {
                self.para_bullet_definition.color = Some(PptxBulletColorSource::FollowText);
            }
            b"buClr" if self.in_para && !self.in_run => {
                self.solid_fill_ctx = SolidFillCtx::BulletFill;
            }
            b"buSzTx" if self.in_para && !self.in_run => {
                self.para_bullet_definition.size = Some(PptxBulletSizeSource::FollowText);
            }
            b"buSzPct" if self.in_para && !self.in_run => {
                if let Some(val) = get_attr_i64(e, b"val") {
                    self.para_bullet_definition.size =
                        Some(PptxBulletSizeSource::Percent(val as f64 / 100_000.0));
                }
            }
            b"buSzPts" if self.in_para && !self.in_run => {
                if let Some(val) = get_attr_i64(e, b"val") {
                    self.para_bullet_definition.size =
                        Some(PptxBulletSizeSource::Points(val as f64 / 100.0));
                }
            }
            b"br" if self.in_para && !self.in_run => {
                self.in_run = true;
                self.in_soft_line_break = true;
                self.run_field_type = None;
                self.run_style = self.runs.last().map_or_else(
                    || self.para_default_run_style.clone(),
                    |previous| previous.style.clone(),
                );
                self.run_text.clear();
                self.run_has_explicit_underline = false;
                self.run_marker_style_before_hyperlink = None;
                self.run_href = None;
            }
            b"r" if self.in_para => {
                self.in_run = true;
                self.run_field_type = None;
                self.run_style = self.para_default_run_style.clone();
                self.run_text.clear();
                self.run_has_explicit_underline = false;
                self.run_marker_style_before_hyperlink = None;
                self.run_href = None;
            }
            // `<a:fld>` carries an optional `<a:rPr>` and `<a:t>` the way
            // `<a:r>` does, so it is read as a run whose text may be
            // substituted on close. `CT_TextField` also permits an `<a:pPr>`
            // that `CT_RegularTextRun` does not, and makes `<a:t>` optional;
            // neither matters here, since paragraph properties are read from
            // the enclosing `<a:p>` and an empty run is dropped.
            //
            // Leaving the element unparsed dropped the text and left the shape
            // empty, which then printed as a bare outlined rectangle (#540).
            b"fld" if self.in_para => {
                self.in_run = true;
                self.run_field_type = get_attr_str(e, b"type");
                self.run_field_language = None;
                self.run_style = self.para_default_run_style.clone();
                self.run_text.clear();
                self.run_has_explicit_underline = false;
                self.run_marker_style_before_hyperlink = None;
                self.run_href = None;
            }
            b"rPr" if self.in_run => {
                self.in_rpr = true;
                self.rpr_typefaces.enter_run_properties();
                self.run_has_explicit_underline = get_attr_str(e, b"u").is_some();
                if self.run_field_type.is_some() {
                    self.run_field_language = get_attr_str(e, b"lang");
                }
                extract_rpr_attributes(e, &mut self.run_style);
            }
            b"endParaRPr" if self.in_para && !self.in_run => {
                self.in_end_para_rpr = true;
                self.rpr_typefaces.enter_run_properties();
                self.para_end_run_style = self.para_default_run_style.clone();
                self.para_declares_end_para_rpr = true;
                extract_rpr_attributes(e, &mut self.para_end_run_style);
            }
            b"ln" if self.open_run_style().is_some() => {
                let (theme, color_map) = (self.ctx.theme, self.ctx.color_map);
                if let Some(style) = self.open_run_style() {
                    outline_glyphs(style, reader, e, theme, color_map);
                }
            }
            b"effectLst" if self.open_run_style().is_some() => {
                let (theme, color_map) = (self.ctx.theme, self.ctx.color_map);
                if let Some(style) = self.open_run_style() {
                    cast_effects(style, reader, theme, color_map);
                }
            }
            b"gradFill" if self.open_run_style().is_some() => {
                let (theme, color_map) = (self.ctx.theme, self.ctx.color_map);
                if let Some(style) = self.open_run_style() {
                    fill_with_gradient(style, reader, theme, color_map);
                }
            }
            b"solidFill" if self.in_rpr => {
                self.solid_fill_ctx = SolidFillCtx::RunFill;
            }
            b"solidFill" if self.in_end_para_rpr => {
                self.solid_fill_ctx = SolidFillCtx::EndParaFill;
            }
            b"solidFill" if self.in_para_default_rpr => {
                self.solid_fill_ctx = SolidFillCtx::ParagraphDefaultFill;
            }
            b"highlight" if self.in_rpr => {
                self.solid_fill_ctx = SolidFillCtx::RunHighlight;
            }
            b"highlight" if self.in_end_para_rpr => {
                self.solid_fill_ctx = SolidFillCtx::EndParaHighlight;
            }
            b"highlight" if self.in_para_default_rpr => {
                self.solid_fill_ctx = SolidFillCtx::ParagraphDefaultHighlight;
            }
            b"hlinkClick" if self.in_rpr => {
                if self.run_marker_style_before_hyperlink.is_none() {
                    self.run_marker_style_before_hyperlink = Some(self.run_style.clone());
                }
                apply_pptx_hyperlink_style(
                    &mut self.run_style,
                    self.run_has_explicit_underline,
                    self.ctx.theme,
                    self.ctx.color_map,
                );
            }
            _ => return false,
        }
        true
    }

    /// Solid-fill color elements and `<p:style>` lnRef/fillRef/fontRef fallbacks.
    ///
    /// Returns `true` when the element was dispatched here. The sub-handlers
    /// preserve the original single-match arm order: each owns a contiguous
    /// slice of it, so guard overlap between slices keeps its old priority.
    fn handle_start_fill_colors_and_style_refs(
        &mut self,
        reader: &mut Reader<&[u8]>,
        e: &BytesStart<'_>,
    ) -> bool {
        let local = e.local_name();
        match local.as_ref() {
            b"blipFill" if self.shape.in_sp_pr && !self.shape.in_ln => {
                self.shape.in_blip_fill = true;
                self.shape.blip_keeps_to_page = keeps_to_page(e);
                // A fill that says neither `stretch` nor `tile` is repeated.
                self.shape.blip_tile = Some(PictureTile::default());
            }
            b"stretch" if self.shape.in_blip_fill => self.shape.blip_tile = None,
            b"srcRect" if self.shape.in_blip_fill => {
                self.shape.blip_crop = parse_src_rect(e);
                self.shape.blip_crop_margin = parse_crop_margin(e);
            }
            b"fillRect" if self.shape.in_blip_fill => {
                self.shape.blip_fill_rect = parse_fill_rect(e);
            }
            b"tile" if self.shape.in_blip_fill => {
                self.shape.blip_tile = Some(read_tile(e));
            }
            b"blip" if self.shape.in_blip_fill => {
                self.shape.blip_embed = get_attr_str(e, b"r:embed");
            }
            b"alphaModFix" if self.shape.in_blip_fill => {
                if let Some(alpha) = crate::parser::drawingml::parse_alpha_mod_fix(e) {
                    self.shape.blip_alpha = Some(alpha);
                }
            }
            b"lum" | b"biLevel" if self.shape.in_blip_fill => self.shape.blip_tones.read(e),
            b"grayscl" if self.shape.in_blip_fill => {
                self.shape.blip_grayscale = true;
            }
            name if crate::parser::drawingml::is_color(name)
                && self.solid_fill_ctx != SolidFillCtx::None =>
            {
                let parsed = parse_color_from_start(reader, e, self.ctx.theme, self.ctx.color_map);
                apply_solid_fill_color(
                    self.solid_fill_ctx,
                    &parsed,
                    &mut self.shape,
                    &mut self.run_style,
                    &mut self.para_end_run_style,
                    &mut self.para_default_run_style,
                    &mut self.para_bullet_definition,
                    &mut self.pic,
                );
            }
            // Style-matrix ref colors (`<a:lnRef>`/`<a:fillRef>`/`<a:fontRef>`)
            // can carry shade/tint transforms, which arrive as Start events;
            // the Empty-event arms below would miss them.
            name if crate::parser::drawingml::is_color(name) && self.in_style_ln_ref => {
                let parsed = parse_color_from_start(reader, e, self.ctx.theme, self.ctx.color_map);
                if self.style_line_paints() {
                    self.shape.style_ln_color = parsed.color;
                    self.shape.style_ln_alpha = parsed.alpha;
                }
            }
            name if crate::parser::drawingml::is_color(name) && self.in_style_fill_ref => {
                let parsed = parse_color_from_start(reader, e, self.ctx.theme, self.ctx.color_map);
                self.shape.style_fill_color = parsed.color;
                self.shape.style_fill_alpha = parsed.alpha;
            }
            name if crate::parser::drawingml::is_color(name) && self.in_style_font_ref => {
                let parsed = parse_color_from_start(reader, e, self.ctx.theme, self.ctx.color_map);
                self.shape.style_font_color = parsed.color;
            }
            // `<a:lnRef>` inside `<p:style>` provides fallback line color.
            b"lnRef" if self.in_shape && !self.shape.in_sp_pr && !self.in_txbody => {
                self.in_style_ln_ref = true;
                self.shape.style_ln_idx = get_attr_str(e, b"idx")
                    .and_then(|value| value.parse::<usize>().ok())
                    .filter(|idx| *idx > 0);
            }
            // `<a:fillRef>` inside `<p:style>` provides fallback fill color.
            b"fillRef" if self.in_shape && !self.shape.in_sp_pr && !self.in_txbody => {
                self.in_style_fill_ref = true;
                self.shape.style_fill_idx =
                    get_attr_str(e, b"idx").and_then(|value| value.parse::<usize>().ok());
            }
            // `<a:effectRef>` inside `<p:style>` names a theme effect style.
            b"effectRef" if self.in_shape && !self.shape.in_sp_pr && !self.in_txbody => {
                self.in_style_effect_ref = true;
                self.shape.style_effect_idx =
                    get_attr_str(e, b"idx").and_then(|value| value.parse::<i64>().ok());
            }
            // `<a:fontRef>` inside `<p:style>` provides fallback text color.
            b"fontRef" if self.in_shape && !self.shape.in_sp_pr && !self.in_txbody => {
                self.in_style_font_ref = true;
                self.shape.style_font_family = match get_attr_str(e, b"idx").as_deref() {
                    Some("major") => self.ctx.theme.major_font.clone(),
                    Some("minor") => self.ctx.theme.minor_font.clone(),
                    _ => None,
                };
            }
            b"t" if self.in_run => {
                self.in_text = true;
            }
            _ => return false,
        }
        true
    }

    /// Picture (`pic`) tree: blip fills, crops, outline, and image layers.
    ///
    /// Returns `true` when the element was dispatched here. The sub-handlers
    /// preserve the original single-match arm order: each owns a contiguous
    /// slice of it, so guard overlap between slices keeps its old priority.
    fn handle_start_picture(&mut self, e: &BytesStart<'_>) -> bool {
        let local = e.local_name();
        match local.as_ref() {
            b"pic" if !self.in_shape && !self.in_pic => {
                self.gf.has_picture = true;
                self.control_shape = None;
                self.in_pic = true;
                self.pic.reset();
            }
            b"spPr" if self.in_pic => {
                self.pic.in_sp_pr = true;
            }
            b"xfrm" if self.in_pic && self.pic.in_sp_pr => {
                self.pic.in_xfrm = true;
                self.pic.has_explicit_xfrm = true;
                // The shape path reads this a few arms up; the picture path
                // never did, so a rotated picture drew upright (issue #682).
                if let Some(rot) = get_attr_i64(e, b"rot") {
                    self.pic.rotation_deg = Some(rot as f64 / 60_000.0);
                }
                self.pic.flip_h =
                    get_attr_str(e, b"flipH").is_some_and(|v| v == "1" || v == "true");
                self.pic.flip_v =
                    get_attr_str(e, b"flipV").is_some_and(|v| v == "1" || v == "true");
            }
            b"ln" if self.in_pic && self.pic.in_sp_pr => {
                self.pic.in_ln = true;
                self.pic.start_line(e);
            }
            b"solidFill" if self.in_pic && self.pic.in_ln => {
                self.solid_fill_ctx = SolidFillCtx::PicLineFill;
            }
            b"solidFill" if self.in_pic && self.pic.in_sp_pr => {
                self.solid_fill_ctx = SolidFillCtx::PicFill;
            }
            b"noFill" if self.in_pic && self.pic.in_ln => self.pic.explicit_no_line = true,
            b"noFill" if self.in_pic && self.pic.in_sp_pr => self.pic.explicit_no_fill = true,
            b"effectLst" if self.in_pic && self.pic.in_sp_pr => {
                self.pic.has_direct_effect_lst = true;
            }
            b"ds" if self.in_pic && self.pic.in_ln => {
                self.pic.ln_dash_style = with_custom_dash(self.pic.ln_dash_style, e);
            }
            b"prstDash" if self.in_pic && self.pic.in_ln => {
                self.pic.ln_dash_style = get_attr_str(e, b"val")
                    .as_deref()
                    .map(pptx_dash_to_border_style)
                    .unwrap_or(BorderLineStyle::Solid);
            }
            b"round" | b"bevel" | b"miter" if self.in_pic && self.pic.in_ln => {
                self.pic.ln_join = drawingml_line_join(local.as_ref());
            }
            b"blipFill" if self.in_pic => {}
            b"blip" if self.in_pic => {
                self.pic.blip_embed = get_attr_str(e, b"r:embed").filter(|id| !id.is_empty());
            }
            b"alphaModFix" if self.in_pic => {
                if let Some(alpha) = crate::parser::drawingml::parse_alpha_mod_fix(e) {
                    self.pic.blip_alpha = Some(alpha);
                }
            }
            b"lum" | b"biLevel" if self.in_pic => self.pic.blip_tones.read(e),
            b"grayscl" if self.in_pic => {
                self.pic.blip_grayscale = true;
            }
            b"svgBlip" if self.in_pic => {
                self.pic.svg_blip_embed = get_attr_str(e, b"r:embed");
            }
            b"liveFeedProps" if self.in_pic => {
                self.pic.has_live_feed_properties = true;
            }
            b"imgLayer" if self.in_pic => {
                if let Some(rid) = get_attr_str(e, b"r:embed") {
                    self.pic.img_layer_embeds.push(rid);
                }
            }
            b"srcRect" if self.in_pic => {
                self.pic.crop = parse_src_rect(e);
                self.pic.crop_margin = parse_crop_margin(e);
            }
            b"fillRect" if self.in_pic => {
                self.pic.fill_rect = parse_fill_rect(e);
            }
            _ => return false,
        }
        true
    }

    /// Handle an `Event::Empty` element by trying each domain sub-handler in
    /// the original dispatch order.
    fn handle_empty(&mut self, e: &BytesStart<'_>) {
        self.observe_visibility(e);
        if self.in_graphic_frame
            && !self.gf.hidden
            && e.local_name().as_ref() == b"chart"
            && let Some(rid) = get_attr_str(e, b"r:id")
        {
            self.frame_slots.push((rid, self.elements.len()));
        }
        if e.local_name().as_ref() == b"prstTxWarp" && self.in_shape && self.in_txbody {
            self.shape.text_warp = TextWarp::read(e, None);
            return;
        }
        let _ = self.handle_scene3d(e, None)
            || self.handle_empty_geometry_and_picture(e)
            || self.handle_empty_shape_props(e)
            || self.handle_empty_fill_colors_and_style_refs(e)
            || self.handle_empty_text_body(e);
    }

    /// Transform offsets/extents and self-closing picture attributes.
    ///
    /// Returns `true` when the element was dispatched here (same contiguous
    /// arm-order preservation as the `handle_start_*` sub-handlers).
    fn handle_empty_geometry_and_picture(&mut self, e: &BytesStart<'_>) -> bool {
        let local = e.local_name();
        match local.as_ref() {
            b"off" if self.shape.in_text_xfrm => {
                if let Some(transform) = self.shape.cached_text_transform.as_mut() {
                    transform.x = get_attr_i64(e, b"x").unwrap_or_default();
                    transform.y = get_attr_i64(e, b"y").unwrap_or_default();
                }
            }
            b"ext" if self.shape.in_text_xfrm => {
                if let Some(transform) = self.shape.cached_text_transform.as_mut() {
                    transform.cx = get_attr_i64(e, b"cx").unwrap_or_default();
                    transform.cy = get_attr_i64(e, b"cy").unwrap_or_default();
                }
            }
            b"off" if self.shape.in_xfrm => {
                self.shape.x = get_attr_emu(e, b"x").unwrap_or(0);
                self.shape.y = get_attr_emu(e, b"y").unwrap_or(0);
            }
            b"ext" if self.shape.in_xfrm => {
                self.shape.cx = get_attr_emu(e, b"cx").unwrap_or(0);
                self.shape.cy = get_attr_emu(e, b"cy").unwrap_or(0);
            }
            b"off" if self.pic.in_xfrm => {
                self.pic.x = get_attr_emu(e, b"x").unwrap_or(0);
                self.pic.y = get_attr_emu(e, b"y").unwrap_or(0);
            }
            b"ext" if self.pic.in_xfrm => {
                self.pic.cx = get_attr_emu(e, b"cx").unwrap_or(0);
                self.pic.cy = get_attr_emu(e, b"cy").unwrap_or(0);
            }
            b"oleObj" if self.in_graphic_frame => {
                self.gf.ole_shape = get_attr_str(e, b"spid");
            }
            b"control" if !self.in_shape && !self.in_pic => {
                self.control_shape = get_attr_str(e, b"spid");
                self.finish_control();
            }
            b"off" if self.gf.in_xfrm => {
                self.gf.x = get_attr_emu(e, b"x").unwrap_or(0);
                self.gf.y = get_attr_emu(e, b"y").unwrap_or(0);
            }
            b"ext" if self.gf.in_xfrm => {
                self.gf.cx = get_attr_emu(e, b"cx").unwrap_or(0);
                self.gf.cy = get_attr_emu(e, b"cy").unwrap_or(0);
            }
            b"blip" if self.in_pic => {
                self.pic.blip_embed = get_attr_str(e, b"r:embed").filter(|id| !id.is_empty());
            }
            b"alphaModFix" if self.in_pic => {
                if let Some(alpha) = crate::parser::drawingml::parse_alpha_mod_fix(e) {
                    self.pic.blip_alpha = Some(alpha);
                }
            }
            b"lum" | b"biLevel" if self.in_pic => self.pic.blip_tones.read(e),
            b"grayscl" if self.in_pic => {
                self.pic.blip_grayscale = true;
            }
            b"svgBlip" if self.in_pic => {
                self.pic.svg_blip_embed = get_attr_str(e, b"r:embed");
            }
            b"liveFeedProps" if self.in_pic => {
                self.pic.has_live_feed_properties = true;
            }
            b"imgLayer" if self.in_pic => {
                if let Some(rid) = get_attr_str(e, b"r:embed") {
                    self.pic.img_layer_embeds.push(rid);
                }
            }
            b"srcRect" if self.in_pic => {
                self.pic.crop = parse_src_rect(e);
                self.pic.crop_margin = parse_crop_margin(e);
            }
            b"fillRect" if self.in_pic => {
                self.pic.fill_rect = parse_fill_rect(e);
            }
            b"noFill" if self.in_pic && self.pic.in_ln => self.pic.explicit_no_line = true,
            b"noFill" if self.in_pic && self.pic.in_sp_pr => self.pic.explicit_no_fill = true,
            b"effectLst" if self.in_pic && self.pic.in_sp_pr => {
                self.pic.has_direct_effect_lst = true;
            }
            b"ds" if self.in_pic && self.pic.in_ln => {
                self.pic.ln_dash_style = with_custom_dash(self.pic.ln_dash_style, e);
            }
            b"prstDash" if self.in_pic && self.pic.in_ln => {
                self.pic.ln_dash_style = get_attr_str(e, b"val")
                    .as_deref()
                    .map(pptx_dash_to_border_style)
                    .unwrap_or(BorderLineStyle::Solid);
            }
            b"round" | b"bevel" | b"miter" if self.in_pic && self.pic.in_ln => {
                self.pic.ln_join = drawingml_line_join(local.as_ref());
            }
            _ => return false,
        }
        true
    }

    /// Self-closing placeholder, body, geometry, and outline properties.
    ///
    /// Returns `true` when the element was dispatched here (same contiguous
    /// arm-order preservation as the `handle_start_*` sub-handlers).
    fn handle_empty_shape_props(&mut self, e: &BytesStart<'_>) -> bool {
        let local = e.local_name();
        match local.as_ref() {
            // Handle self-closing <p:ph type="..."/> (placeholder marker).
            b"ph" if self.in_shape => {
                self.shape.has_placeholder = true;
                self.shape.ph_type = get_attr_str(e, b"type");
                self.shape.ph_idx = get_attr_str(e, b"idx");
            }
            b"ph" if self.in_pic => {
                self.pic.has_placeholder = true;
                self.pic.ph_type = get_attr_str(e, b"type");
                self.pic.ph_idx = get_attr_str(e, b"idx");
            }
            // A layout's table in place of a placeholder prints nowhere.
            b"ph" if self.in_graphic_frame && self.skip_placeholders => self.gf.hidden = true,
            // A position that states nothing is nought, not the layout's.
            b"xfrm" if self.in_shape && self.shape.in_sp_pr => {
                self.shape.has_explicit_xfrm = true;
                if let Some(rot) = get_attr_i64(e, b"rot") {
                    self.shape.rotation_deg = Some(rot as f64 / 60_000.0);
                }
            }
            // Handle self-closing <a:bodyPr anchor="ctr"/> (no child elements).
            b"bodyPr" if self.in_shape && self.in_txbody => {
                extract_pptx_text_box_body_props(e, &mut self.text_box);
                self.shape.text_turn_deg = get_attr_i64(e, b"rot").unwrap_or(0) as f64 / 60_000.0;
                self.shape.from_word_art = get_attr_str(e, b"fromWordArt")
                    .is_some_and(|value| value == "1" || value == "true");
            }
            // Only `<a:normAutofit/>` shrinks text. `<a:spAutoFit/>` grows the
            // shape to the text and leaves the run's declared size alone
            // (ECMA-376 §21.1.2.1.2 / §21.1.2.1.3, issue #898).
            b"normAutofit" if self.in_shape && self.in_txbody => {
                extract_pptx_normal_autofit(e, &mut self.text_box);
            }
            b"prstGeom" if self.in_pic && self.pic.in_sp_pr => {
                self.pic.prst_geom = get_attr_str(e, b"prst");
            }
            b"gd" if self.in_pic && self.pic.in_prst_geom => {
                if self.pic.adjustments.len() < MAX_ADJUSTMENTS {
                    self.pic.adjustments.extend(stated_adjustment(e));
                }
            }
            // `<a:effectLst/>` carries no effect, but stating it is how a
            // shape switches its theme effect off, so it still counts as the
            // shape having spoken for itself (issue #740).
            b"effectLst" if self.shape.in_sp_pr && !self.shape.in_ln => {
                self.shape.has_direct_effect_lst = true;
            }
            b"prstGeom" if self.shape.in_sp_pr => {
                if let Some(prst) = get_attr_str(e, b"prst") {
                    self.shape.prst_geom = Some(prst);
                }
            }
            // Self-closing `<a:custGeom/>`: there is no `a:pathLst` to flatten,
            // so only the rectangle fallback applies. The start-tag handler is
            // the one that reads a path (issue #855).
            b"custGeom" if self.shape.in_sp_pr && self.shape.prst_geom.is_none() => {
                self.shape.prst_geom = Some("rect".to_string());
            }
            b"ln" if self.in_pic && self.pic.in_sp_pr => self.pic.start_line(e),
            b"ln" if self.shape.in_sp_pr => {
                self.shape.ln_width_emu = get_attr_i64(e, b"w");
                self.shape.ln_cap = crate::parser::drawingml::line_cap(e);
                self.shape.ln_compound = compound_line(e);
            }
            b"ds" if self.shape.in_ln => {
                self.shape.ln_dash_style = with_custom_dash(self.shape.ln_dash_style, e);
            }
            b"prstDash" if self.shape.in_ln => {
                self.shape.ln_dash_style = get_attr_str(e, b"val")
                    .as_deref()
                    .map(pptx_dash_to_border_style)
                    .unwrap_or(BorderLineStyle::Solid);
            }
            b"round" | b"bevel" | b"miter" if self.shape.in_ln => {
                self.shape.ln_join = drawingml_line_join(local.as_ref());
            }
            b"tailEnd" if self.shape.in_ln => {
                self.shape.tail_end = parse_line_end(e);
            }
            b"headEnd" if self.shape.in_ln => {
                self.shape.head_end = parse_line_end(e);
            }
            // Preset adjustment values, in `<a:avLst>` document order.
            b"gd" if self.in_shape && self.shape.in_sp_pr => {
                if self.shape.adjustments.len() < MAX_ADJUSTMENTS {
                    self.shape.adjustments.extend(stated_adjustment(e));
                }
            }
            // `<a:noFill/>` inside `<p:spPr>` (not inside `<a:ln>`) explicitly disables fill,
            // as does the fill of a group that has none.
            b"pattFill" if self.shape.in_sp_pr && !self.shape.in_ln => {
                self.shape.pattern_fill = Some(PatternFill {
                    preset: stated_pattern(e),
                    foreground: Color::black(),
                    background: Color::white(),
                    page_origin: None,
                });
            }
            b"noFill" | b"grpFill" if self.shape.in_sp_pr && !self.shape.in_ln => {
                self.shape.explicit_no_fill = true;
            }
            b"noFill" if self.shape.in_ln => {
                self.shape.explicit_no_line = true;
            }
            _ => return false,
        }
        true
    }

    /// Self-closing solid-fill color elements and style-ref colors.
    ///
    /// Returns `true` when the element was dispatched here (same contiguous
    /// arm-order preservation as the `handle_start_*` sub-handlers).
    fn handle_empty_fill_colors_and_style_refs(&mut self, e: &BytesStart<'_>) -> bool {
        let local = e.local_name();
        match local.as_ref() {
            b"stretch" if self.shape.in_blip_fill => self.shape.blip_tile = None,
            b"blip" if self.shape.in_blip_fill => {
                self.shape.blip_embed = get_attr_str(e, b"r:embed");
            }
            b"alphaModFix" if self.shape.in_blip_fill => {
                if let Some(alpha) = crate::parser::drawingml::parse_alpha_mod_fix(e) {
                    self.shape.blip_alpha = Some(alpha);
                }
            }
            b"lum" | b"biLevel" if self.shape.in_blip_fill => self.shape.blip_tones.read(e),
            b"grayscl" if self.shape.in_blip_fill => {
                self.shape.blip_grayscale = true;
            }
            b"srcRect" if self.shape.in_blip_fill => {
                self.shape.blip_crop = parse_src_rect(e);
                self.shape.blip_crop_margin = parse_crop_margin(e);
            }
            b"fillRect" if self.shape.in_blip_fill => {
                self.shape.blip_fill_rect = parse_fill_rect(e);
            }
            b"tile" if self.shape.in_blip_fill => {
                self.shape.blip_tile = Some(read_tile(e));
            }
            b"fontRef" if self.in_shape && !self.shape.in_sp_pr && !self.in_txbody => {
                self.shape.style_font_family = match get_attr_str(e, b"idx").as_deref() {
                    Some("major") => self.ctx.theme.major_font.clone(),
                    Some("minor") => self.ctx.theme.minor_font.clone(),
                    _ => None,
                };
            }
            name if crate::parser::drawingml::is_color(name) && self.in_style_font_ref => {
                let parsed = parse_color_from_empty(e, self.ctx.theme, self.ctx.color_map);
                self.shape.style_font_color = parsed.color;
            }
            name if crate::parser::drawingml::is_color(name) && self.in_style_fill_ref => {
                let parsed = parse_color_from_empty(e, self.ctx.theme, self.ctx.color_map);
                self.shape.style_fill_color = parsed.color;
                self.shape.style_fill_alpha = parsed.alpha;
            }
            name if crate::parser::drawingml::is_color(name) && self.in_style_ln_ref => {
                let parsed = parse_color_from_empty(e, self.ctx.theme, self.ctx.color_map);
                if self.style_line_paints() {
                    self.shape.style_ln_color = parsed.color;
                    self.shape.style_ln_alpha = parsed.alpha;
                }
            }
            name if crate::parser::drawingml::is_color(name) && self.in_style_effect_ref => {
                let parsed = parse_color_from_empty(e, self.ctx.theme, self.ctx.color_map);
                self.shape.style_effect_color = parsed.color;
            }
            name if crate::parser::drawingml::is_color(name)
                && self.solid_fill_ctx != SolidFillCtx::None =>
            {
                let parsed = parse_color_from_empty(e, self.ctx.theme, self.ctx.color_map);
                apply_solid_fill_color(
                    self.solid_fill_ctx,
                    &parsed,
                    &mut self.shape,
                    &mut self.run_style,
                    &mut self.para_end_run_style,
                    &mut self.para_default_run_style,
                    &mut self.para_bullet_definition,
                    &mut self.pic,
                );
            }
            _ => return false,
        }
        true
    }

    fn open_paragraph(&mut self) {
        self.in_para = true;
        self.in_run = false;
        self.in_soft_line_break = false;
        self.para_level = 0;
        self.para_style = self
            .text_body_style_defaults
            .paragraph_style_for_level(self.para_level);
        self.para_default_run_style = self
            .text_body_style_defaults
            .run_style_for_level(self.para_level);
        self.para_end_run_style = self.para_default_run_style.clone();
        self.para_declares_end_para_rpr = false;
        self.para_bullet_definition = self
            .text_body_style_defaults
            .bullet_for_level(self.para_level);
        self.in_ln_spc = false;
        self.runs.clear();
        self.first_run_marker_style_override = None;
        self.equation = None;
        self.equation_alignment = None;
    }

    /// An equation starts: `position` is where its contents start in the XML.
    fn open_equation(&mut self, position: usize) {
        if self.in_para && !self.ctx.choices.not_powerpoint {
            self.equation = Some((self.runs.len(), position));
        }
    }

    /// An equation ends. Its runs, read as plain text for want of anything
    /// better, give way to one that holds the equation in the first one's
    /// style.
    fn close_equation(&mut self, xml: &str, position: usize) {
        let Some((first, start)) = self.equation.take() else {
            return;
        };
        let display = self.equation_alignment.is_some();
        let parts = xml
            .get(start..position)
            .and_then(|xml| Some(&xml[..xml.rfind("</")?]))
            .map(|xml| super::math::typst_math(xml, display))
            .unwrap_or_default();
        if parts.is_empty() || first >= self.runs.len() {
            return;
        }
        let read = self.runs.split_off(first);
        self.runs.push(Run {
            text: read.iter().map(|run| run.text.as_str()).collect(),
            style: read[0].style.clone(),
            href: read[0].href.clone(),
            footnote: None,
            inline_box: Some(Box::new(InlineTextBox {
                content: parts.into_iter().map(Block::MathEquation).collect(),
                width: 0.0,
                height: 0.0,
                padding: Insets::default(),
                stroke: None,
                fill: None,
            })),
        });
    }

    /// Self-closing paragraph, bullet, run-property, and typeface elements.
    ///
    /// Returns `true` when the element was dispatched here (same contiguous
    /// arm-order preservation as the `handle_start_*` sub-handlers).
    fn handle_empty_text_body(&mut self, e: &BytesStart<'_>) -> bool {
        let local = e.local_name();
        match local.as_ref() {
            b"p" if self.in_txbody => {
                self.open_paragraph();
                self.handle_end_text_body(b"p");
            }
            b"rPr" if self.in_run => {
                self.run_has_explicit_underline = get_attr_str(e, b"u").is_some();
                if self.run_field_type.is_some() {
                    self.run_field_language = get_attr_str(e, b"lang");
                }
                extract_rpr_attributes(e, &mut self.run_style);
            }
            b"endParaRPr" if self.in_para && !self.in_run => {
                self.para_end_run_style = self.para_default_run_style.clone();
                self.para_declares_end_para_rpr = true;
                extract_rpr_attributes(e, &mut self.para_end_run_style);
            }
            b"effectLst" if self.open_run_style().is_some() => {
                if let Some(style) = self.open_run_style() {
                    style.effects = Some(Box::default());
                }
            }
            b"noFill" if self.open_run_style().is_some() => {
                if let Some(style) = self.open_run_style() {
                    leave_unfilled(style);
                }
            }
            b"pPr" if self.in_para && !self.in_run => {
                self.para_level = extract_paragraph_level(e);
                self.para_style = self
                    .text_body_style_defaults
                    .paragraph_style_for_level(self.para_level);
                self.para_default_run_style = self
                    .text_body_style_defaults
                    .run_style_for_level(self.para_level);
                self.para_end_run_style = self.para_default_run_style.clone();
                self.para_bullet_definition = self
                    .text_body_style_defaults
                    .bullet_for_level(self.para_level);
                extract_paragraph_props(e, &mut self.para_style);
            }
            b"defRPr" if self.in_para && !self.in_run => {
                extract_rpr_attributes(e, &mut self.para_default_run_style);
                self.para_end_run_style = self.para_default_run_style.clone();
            }
            b"lnSpc" if self.in_para && !self.in_run => {
                self.in_ln_spc = true;
            }
            b"tabLst" if self.in_para && !self.in_run => {
                self.para_style.tab_stops = Some(Vec::new());
            }
            b"tab" if self.in_para && !self.in_run => {
                extract_pptx_tab_stop(e, &mut self.para_style);
            }
            b"spcBef" if self.in_para && !self.in_run => {
                self.in_spc_bef = true;
            }
            b"spcAft" if self.in_para && !self.in_run => {
                self.in_spc_aft = true;
            }
            b"spcPct" if self.in_ln_spc => {
                extract_pptx_line_spacing_pct(e, &mut self.para_style);
            }
            b"spcPts" if self.in_ln_spc => {
                extract_pptx_line_spacing_pts(e, &mut self.para_style);
            }
            b"spcPts" if self.in_spc_bef => {
                extract_pptx_space_points(e, &mut self.para_style.space_before);
                self.para_style.space_before_percent = None;
            }
            b"spcPts" if self.in_spc_aft => {
                extract_pptx_space_points(e, &mut self.para_style.space_after);
                self.para_style.space_after_percent = None;
            }
            b"spcPct" if self.in_spc_bef => {
                extract_pptx_space_percent(e, &mut self.para_style.space_before_percent);
                self.para_style.space_before = None;
            }
            b"spcPct" if self.in_spc_aft => {
                extract_pptx_space_percent(e, &mut self.para_style.space_after_percent);
                self.para_style.space_after = None;
            }
            b"buAutoNum" if self.in_para && !self.in_run => {
                self.para_bullet_definition.kind = Some(PptxBulletKind::AutoNumber(
                    parse_pptx_auto_numbering(e, self.para_level),
                ));
            }
            b"buChar" if self.in_para && !self.in_run => {
                self.para_bullet_definition.kind = parse_pptx_bullet_marker(e, self.para_level);
            }
            b"buNone" if self.in_para && !self.in_run => {
                self.para_bullet_definition.kind = Some(PptxBulletKind::None);
            }
            b"buFontTx" if self.in_para && !self.in_run => {
                self.para_bullet_definition.font = Some(PptxBulletFontSource::FollowText);
            }
            b"buFont" if self.in_para && !self.in_run => {
                if let Some(typeface) = get_attr_str(e, b"typeface") {
                    self.para_bullet_definition.font = Some(PptxBulletFontSource::Explicit(
                        resolve_theme_font(&typeface, self.ctx.theme),
                    ));
                }
            }
            b"buClrTx" if self.in_para && !self.in_run => {
                self.para_bullet_definition.color = Some(PptxBulletColorSource::FollowText);
            }
            b"buClr" if self.in_para && !self.in_run => {
                self.solid_fill_ctx = SolidFillCtx::BulletFill;
            }
            b"buSzTx" if self.in_para && !self.in_run => {
                self.para_bullet_definition.size = Some(PptxBulletSizeSource::FollowText);
            }
            b"buSzPct" if self.in_para && !self.in_run => {
                if let Some(val) = get_attr_i64(e, b"val") {
                    self.para_bullet_definition.size =
                        Some(PptxBulletSizeSource::Percent(val as f64 / 100_000.0));
                }
            }
            b"buSzPts" if self.in_para && !self.in_run => {
                if let Some(val) = get_attr_i64(e, b"val") {
                    self.para_bullet_definition.size =
                        Some(PptxBulletSizeSource::Points(val as f64 / 100.0));
                }
            }
            b"br" if self.in_para && !self.in_run => {
                push_pptx_soft_line_break_with_style(&mut self.runs, &self.para_default_run_style);
            }
            b"hlinkClick" if self.in_rpr => {
                if self.run_marker_style_before_hyperlink.is_none() {
                    self.run_marker_style_before_hyperlink = Some(self.run_style.clone());
                }
                apply_pptx_hyperlink_style(
                    &mut self.run_style,
                    self.run_has_explicit_underline,
                    self.ctx.theme,
                    self.ctx.color_map,
                );
            }
            b"latin" | b"ea" | b"cs" | b"sym" if self.in_rpr => {
                self.rpr_typefaces
                    .apply_typeface(e, &mut self.run_style, self.ctx.theme);
            }
            b"latin" | b"ea" | b"cs" | b"sym" if self.in_end_para_rpr => {
                self.rpr_typefaces
                    .apply_typeface(e, &mut self.para_end_run_style, self.ctx.theme);
            }
            b"latin" | b"ea" | b"cs" | b"sym" if self.in_para_default_rpr => {
                self.rpr_typefaces.apply_typeface(
                    e,
                    &mut self.para_default_run_style,
                    self.ctx.theme,
                );
            }
            _ => return false,
        }
        true
    }

    /// Handle an `Event::Text` element.
    fn handle_text(&mut self, text: &str) {
        if self.in_text {
            self.run_text.push_str(text);
        }
    }

    /// Handle an `Event::End` element by trying each domain sub-handler in
    /// the original dispatch order.
    fn handle_end(&mut self, local_name: &[u8]) {
        let _ = self.handle_end_shape(local_name)
            || self.handle_end_text_body(local_name)
            || self.handle_end_fill_and_style_refs(local_name)
            || self.handle_end_picture_and_frame(local_name);
    }

    /// Whether PowerPoint leaves out the shape at hand, with its text, for
    /// having no place: nothing states one, or all that is stated is nought.
    /// Measured on placeholders of every kind and on text boxes. A date, a
    /// footer and a slide number print in the corner of the slide instead, and
    /// so does what states nought in a group, in that of the group.
    fn is_nowhere(&self, inherited: Option<PlaceholderPosition>) -> bool {
        let shape = &self.shape;
        let (x, y, cx, cy) = match inherited {
            Some(PlaceholderPosition::Unknown) => return false,
            Some(PlaceholderPosition::At(place)) => (place.x, place.y, place.cx, place.cy),
            Some(PlaceholderPosition::Nowhere) | None => (shape.x, shape.y, shape.cx, shape.cy),
        };
        (x, y, cx, cy) == (0, 0, 0, 0)
            && !self.ctx.choices.include_hidden_objects
            && !self.ctx.choices.not_powerpoint
            && !self.ctx.prints_unplaced
            && (self.ctx.groups.is_empty() || !shape.has_explicit_xfrm)
            && !matches!(shape.ph_type.as_deref(), Some("dt" | "ftr" | "sldNum"))
    }

    /// Say once for a slide that text was left out for want of a place.
    fn warn_of_unplaced_text(&mut self) {
        let has_text = (self.paragraphs.iter())
            .flat_map(|entry| &entry.paragraph.runs)
            .any(|run| !run.text.trim().is_empty());
        let warning = ConvertWarning::ParseSkipped {
            format: "PPTX".to_string(),
            reason: "text of a shape without a position, which PowerPoint does not print; \
                     --include-hidden-objects prints it"
                .to_string(),
        };
        if has_text && !self.warnings.contains(&warning) {
            self.warnings.push(warning);
        }
    }

    /// Say once for a slide that a shape's 3-D view hides its text.
    fn warn_of_text_turned_away(&mut self) {
        let warning = ConvertWarning::ParseSkipped {
            format: "PPTX".to_string(),
            reason: "text that a shape's 3-D view hides, being seen from behind or from the \
                     side, or a wire frame; --include-hidden-objects prints it"
                .to_string(),
        };
        if !self.warnings.contains(&warning) {
            self.warnings.push(warning);
        }
    }

    /// Shape close (finalizes the accumulated shape) and shape scope flags.
    ///
    /// Returns `true` when the element was dispatched here (same contiguous
    /// arm-order preservation as the `handle_start_*` sub-handlers).
    fn handle_end_shape(&mut self, local_name: &[u8]) -> bool {
        match local_name {
            b"sp" | b"cxnSp" if self.in_shape => {
                self.shape.depth -= 1;
                if self.shape.depth == 0 {
                    // Skip placeholder shapes when parsing master/layout layers.
                    // Placeholder content is only visible when the slide itself
                    // overrides it; master/layout placeholder text (e.g.
                    // "마스터 제목 스타일 편집") should never be rendered.
                    let inherited = (self.placeholder_geometry)
                        .filter(|_| self.shape.has_placeholder && !self.shape.has_explicit_xfrm)
                        .map(|map| {
                            map.position(
                                self.shape.ph_type.as_deref(),
                                self.shape.ph_idx.as_deref(),
                                self.ctx.choices.include_hidden_objects,
                            )
                        });
                    let is_prompt = self.skip_placeholders && self.shape.has_placeholder;
                    if local_name == b"sp"
                        && !self.shape.hidden
                        && !is_prompt
                        && self.is_nowhere(inherited)
                    {
                        self.shape.hidden = true;
                        self.warn_of_unplaced_text();
                    }
                    if let Some(PlaceholderPosition::At(geometry)) = inherited {
                        self.shape.x = geometry.x;
                        self.shape.y = geometry.y;
                        self.shape.cx = geometry.cx;
                        self.shape.cy = geometry.cy;
                        self.shape.rotation_deg = geometry.rotation_deg;
                    }
                    if self.shape.has_placeholder
                        && let Some(map) = self.placeholder_geometry
                    {
                        let (of, idx) = (self.shape.ph_type.clone(), self.shape.ph_idx.clone());
                        for properties in map.lookup_properties(of.as_deref(), idx.as_deref()) {
                            inherit_paint(&mut self.shape, properties, &self.ctx);
                        }
                    }
                    let has_style: bool = self.shape.has_style();
                    // A `<p:style>` effect reference fills in only where the
                    // shape stated no effect of its own (issues #740, #1298).
                    // Resolved here rather than at the `<a:effectRef>` itself
                    // so it does not depend on spPr preceding p:style in the
                    // file.
                    if !self.shape.has_direct_effect_lst
                        && let Some(effect_idx) = self.shape.style_effect_idx.take()
                    {
                        if self.shape.effects.is_empty() {
                            self.shape.effects = resolve_effects_ref(
                                effect_idx,
                                self.shape.style_effect_color.take(),
                                self.ctx.theme,
                                self.ctx.color_map,
                            )
                            .unwrap_or_default();
                        }
                        if self.shape.scene.is_none() {
                            self.shape.scene =
                                effect_style_scene(effect_idx, self.ctx.theme, self.ctx.color_map);
                        }
                    }
                    // A fill style can be a gradient rather than the flat
                    // child color. Resolve it only when spPr supplied no fill
                    // of its own, regardless of whether style precedes spPr.
                    if self.shape.blip_embed.is_none()
                        && self.shape.fill.is_none()
                        && self.shape.gradient_fill.is_none()
                        && self.shape.pattern_fill.is_none()
                        && !self.shape.explicit_no_fill
                        && !self.shape.use_bg_fill
                        && let Some(fill_idx) = self.shape.style_fill_idx.take()
                    {
                        let base_color: Option<Color> = self.shape.style_fill_color;
                        let (theme, color_map) = (self.ctx.theme, self.ctx.color_map);
                        if let Some((color, gradient)) =
                            resolve_fill_ref(fill_idx, base_color, theme, color_map)
                        {
                            self.shape.style_fill_color = color.or(base_color);
                            self.shape.gradient_fill_from_style = gradient.is_some();
                            self.shape.gradient_fill = gradient;
                        } else if let Some(picture) =
                            style_picture(fill_idx, base_color, theme, color_map)
                                .filter(|picture| self.ctx.images.contains_key(&picture.embed))
                        {
                            self.shape.take_style_picture(picture);
                        }
                    }
                    // A slide placeholder inherits its shape properties from
                    // the layout's matching copy, so a template's colour band
                    // behind a title is declared there while the slide carries
                    // only the text. The layout copy is not drawn — its prompt
                    // text would come with it — so the fill has to reach the
                    // slide's own shape, where it also lands at the right
                    // place in z-order (issue #856).
                    if self.shape.has_placeholder
                        && !has_style
                        && self.shape.blip_embed.is_none()
                        && self.shape.fill.is_none()
                        && self.shape.gradient_fill.is_none()
                        && self.shape.pattern_fill.is_none()
                        && !self.shape.explicit_no_fill
                        && !self.shape.use_bg_fill
                        && let Some(map) = self.placeholder_geometry
                        && let Some(inherited) = map.lookup_fill(
                            self.shape.ph_type.as_deref(),
                            self.shape.ph_idx.as_deref(),
                        )
                    {
                        self.shape.fill = Some(inherited.color);
                        if self.shape.opacity.is_none() {
                            self.shape.opacity = inherited.opacity;
                        }
                    }
                    // The band inherited above is not a rectangle unless the
                    // layout says so: a template panel's `<a:custGeom>` (or
                    // preset) travels the same chain as its fill, so the
                    // colour paints the declared path rather than the
                    // placeholder's bounding box (issue #1029). The path also
                    // says where the text goes, painted or not.
                    if self.shape.has_placeholder
                        && self.shape.prst_geom.is_none()
                        && self.shape.custom_geometry.is_empty()
                        && let Some(map) = self.placeholder_geometry
                        && let Some(inherited) = map.lookup_shape_geometry(
                            self.shape.ph_type.as_deref(),
                            self.shape.ph_idx.as_deref(),
                        )
                    {
                        self.shape.custom_geometry = inherited.subpaths.to_vec();
                        self.shape.painted_paths = inherited.painted_paths.to_vec();
                        self.shape.custom_text_rect = inherited.text_rect;
                        self.shape.adjustments = inherited.adjustments.to_vec();
                        // Mirror the slide-side custGeom convention: a preset
                        // name when the layer stated one, otherwise the
                        // rectangle fallback that guards a degenerate path.
                        self.shape.prst_geom = Some(inherited.preset.unwrap_or("rect").to_string());
                    }
                    // The place of the layout is one on the slide, whatever
                    // group the shape is in.
                    if inherited.is_none() {
                        self.shape.place_in_groups(self.ctx.groups);
                    }
                    if !(self.shape.hidden || is_prompt) {
                        let mut effects: Effects = std::mem::take(&mut self.shape.effects);
                        if !self.ctx.choices.not_powerpoint {
                            mirror_effects(&mut effects, self.shape.flip_h, self.shape.flip_v);
                        }
                        let is_filled: bool = self.shape.is_filled();
                        let authored_turn: Option<f64> = self.shape.rotation_deg;
                        let staged = if let Some(view) = self
                            .ctx
                            .diagram_view
                            .filter(|_| !self.ctx.choices.not_powerpoint)
                        {
                            // A shape stands in the scene of its diagram.
                            let scene = self.shape.scene.take().unwrap_or_default();
                            let frame = SceneFrame {
                                own_turn_deg: self.shape.rotation_deg.take().unwrap_or(0.0),
                                ..view.frame
                            };
                            Some((scene.seen_as(&view.scene), frame))
                        } else {
                            stage_scene(
                                self.shape
                                    .scene
                                    .take()
                                    .filter(|scene| {
                                        self.shape.cached_text_transform.is_none()
                                            || scene.faces_viewer()
                                    })
                                    .filter(|_| !self.ctx.choices.not_powerpoint),
                                (self.shape.x, self.shape.y, self.shape.cx, self.shape.cy),
                                &mut self.shape.rotation_deg,
                            )
                        };
                        if let Some((scene, _)) = &staged {
                            if scene.faces_viewer() {
                                self.shape.camera_turn_deg = scene.flat_turn();
                            }
                            scene.limit(&mut effects);
                            effects.relief = if self.shape.blip_embed.is_some() {
                                scene.picture_relief()
                            } else {
                                scene.relief()
                            };
                        }
                        let text_scene: Option<Scene3d> = self
                            .shape
                            .text_scene
                            .take()
                            .filter(|_| !self.ctx.choices.not_powerpoint);
                        // The outline casts an ordinary shadow itself; all else
                        // is drawn around the finished shape.
                        let casts_text: bool = !is_filled
                            && self
                                .paragraphs
                                .iter()
                                .any(|entry| !entry.paragraph.runs.is_empty());
                        let rotation_deg: f64 =
                            self.shape.rotation_deg.or(authored_turn).unwrap_or(0.0);
                        let is_upright: bool = rotation_deg == 0.0
                            && staged
                                .as_ref()
                                .is_none_or(|(scene, _)| scene.faces_viewer());
                        self.shape.shadow = if self.ctx.choices.not_powerpoint {
                            effects.unposed_shadow()
                        } else {
                            // A picture's shadow is that of what it shows.
                            effects.plain_shadow().filter(|_| {
                                is_upright
                                    && !casts_text
                                    && !self.shape.is_line()
                                    && self.shape.blip_embed.is_none()
                            })
                        };
                        self.shape.is_wrapped = !effects.is_empty()
                            && self.shape.shadow.is_none()
                            && !self.ctx.choices.not_powerpoint;
                        let frame: (f64, f64, f64, f64) = (
                            emu_to_pt(self.shape.x),
                            emu_to_pt(self.shape.y),
                            emu_to_pt(self.shape.cx),
                            emu_to_pt(self.shape.cy),
                        );
                        let mut elements = finalize_shape(
                            &mut self.shape,
                            &mut self.paragraphs,
                            self.text_box,
                            &self.ctx,
                            &mut self.warnings,
                        );
                        if self.shape.text_turn_deg != 0.0 {
                            elements = turn_text(elements, self.shape.text_turn_deg);
                        }
                        // Before the warp and the camera, which show the text
                        // where it is.
                        elements = apply_cached_text_transform(
                            elements,
                            self.shape.cached_text_transform,
                            self.shape.rotation_deg,
                        );
                        if let Some(warp) = self.shape.text_warp.take()
                            && !self.ctx.choices.straighten_wordart
                            && !self.ctx.choices.not_powerpoint
                        {
                            elements = warp_text(elements, &warp, self.shape.from_word_art);
                        }
                        // A shape's own camera also shows its text, and the
                        // text's is then not used on top of it.
                        let is_turned: bool = staged
                            .as_ref()
                            .is_some_and(|(scene, _)| !scene.faces_viewer());
                        if let Some((scene, frame)) = staged {
                            let shown = show_shape_scene(
                                elements,
                                &scene,
                                frame,
                                is_filled,
                                self.ctx.choices.include_hidden_objects,
                            );
                            elements = shown.elements;
                            if shown.has_hidden_text {
                                self.warn_of_text_turned_away();
                            }
                        }
                        if let Some(scene) = text_scene.filter(|_| !is_turned) {
                            let shown = show_text_scene(
                                elements,
                                &scene,
                                self.ctx.choices.include_hidden_objects,
                            );
                            elements = shown.elements;
                            if shown.has_hidden_text {
                                self.warn_of_text_turned_away();
                            }
                        }
                        if self.shape.is_wrapped {
                            elements =
                                wrap_in_effects(elements, effects, frame, rotation_deg, is_filled);
                        }
                        self.elements.extend(elements);
                    }
                    self.in_shape = false;
                }
            }
            b"spPr" if self.shape.in_sp_pr => {
                self.shape.in_sp_pr = false;
            }
            b"blipFill" if self.shape.in_blip_fill => {
                self.shape.in_blip_fill = false;
            }
            b"xfrm" if self.shape.in_xfrm => {
                self.shape.in_xfrm = false;
            }
            b"txXfrm" if self.shape.in_text_xfrm => {
                self.shape.in_text_xfrm = false;
            }
            b"ln" if self.shape.in_ln => {
                self.shape.in_ln = false;
            }
            _ => return false,
        }
        true
    }

    /// Text-body close: paragraph/run assembly and paragraph scope flags.
    ///
    /// Returns `true` when the element was dispatched here (same contiguous
    /// arm-order preservation as the `handle_start_*` sub-handlers).
    fn handle_end_text_body(&mut self, local_name: &[u8]) -> bool {
        match local_name {
            b"txBody" if self.in_txbody => {
                self.in_txbody = false;
            }
            b"br" if self.in_soft_line_break => {
                push_pptx_soft_line_break_with_style(&mut self.runs, &self.run_style);
                self.in_run = false;
                self.in_soft_line_break = false;
                self.run_field_type = None;
            }
            b"p" if self.in_para => {
                self.para_bullet_definition.resolve_picture(self.ctx.images);
                let resolved_list_marker = resolve_pptx_list_marker(
                    &self.para_bullet_definition,
                    self.para_level,
                    &self.runs,
                    self.first_run_marker_style_override.as_ref(),
                    &self.para_end_run_style,
                    &self.para_default_run_style,
                );
                let mut paragraph_runs = std::mem::take(&mut self.runs);
                let mut paragraph_style: ParagraphStyle = self.para_style.clone();
                paragraph_style.paragraph_mark_font_family = pptx_paragraph_mark_font_family(
                    &self.para_end_run_style,
                    self.ctx.theme,
                    PptxParagraphMark::for_paragraph(
                        self.para_declares_end_para_rpr,
                        &paragraph_runs,
                    ),
                );
                insert_hangul_kinsoku_break_markers(&mut paragraph_runs);
                let mut lines_start_together = false;
                if let Some((alignment, together)) = self.equation_alignment.take()
                    && paragraph_runs.iter().all(|run| {
                        run.inline_box.is_some() || run.text.chars().all(char::is_whitespace)
                    })
                {
                    paragraph_style.alignment = Some(alignment);
                    lines_start_together = together;
                }
                // `a:tab pos` is measured from the text origin — the box edge
                // plus `lIns` — not from the box edge itself: the native
                // export of customGeo.pptx page 46 lands its value run at
                // exactly text_origin + pos, 7.2pt (one default lIns) right
                // of where the former inset subtraction put it (issue #785).
                let mut paragraph: Paragraph = Paragraph {
                    style: paragraph_style,
                    runs: paragraph_runs,
                };
                if !pptx_paragraph_has_visible_content(&paragraph)
                    && self.para_declares_end_para_rpr
                {
                    paragraph.style.paragraph_mark_text_style =
                        Some(Box::new(self.para_end_run_style.clone()));
                }
                let mut mark_font_size_pt = self.para_end_run_style.font_size;
                if paragraph.runs.is_empty()
                    && !self.para_declares_end_para_rpr
                    && self.para_default_run_style
                        == self
                            .text_body_style_defaults
                            .run_style_for_level(self.para_level)
                {
                    super::text_body::continue_previous_mark(
                        self.paragraphs.last(),
                        &mut paragraph.style,
                        &mut mark_font_size_pt,
                    );
                }
                self.paragraphs.push(PptxParagraphEntry {
                    paragraph,
                    list_marker: resolved_list_marker,
                    level: self.para_level,
                    paragraph_mark_font_size_pt: mark_font_size_pt,
                    lines_start_together,
                });
                self.in_para = false;
            }
            b"r" | b"fld" if self.in_run => {
                if self.run_field_type.as_deref() == Some("slidenum") {
                    // The cached `<a:t>` is whatever PowerPoint last drew, so
                    // it goes stale when slides are reordered.
                    self.run_text = self.ctx.slide_number.to_string();
                } else if let Some(text) = self
                    .run_field_type
                    .as_deref()
                    .zip(self.ctx.choices.date)
                    .filter(|_| !self.run_text.is_empty())
                    .and_then(|(field_type, moment)| {
                        super::date_fields::field_text(
                            field_type,
                            self.run_field_language.as_deref(),
                            moment,
                        )
                    })
                {
                    self.run_text = text;
                }
                if !self.run_text.is_empty() {
                    if self.runs.is_empty() {
                        self.first_run_marker_style_override =
                            self.run_marker_style_before_hyperlink.clone();
                    }
                    push_pptx_run_by_script(
                        &mut self.runs,
                        Run {
                            text: std::mem::take(&mut self.run_text),
                            style: self.run_style.clone(),
                            href: self.run_href.clone(),
                            footnote: None,
                            inline_box: None,
                        },
                        self.ctx.theme,
                    );
                }
                self.in_run = false;
                self.run_field_type = None;
            }
            b"rPr" if self.in_rpr => {
                self.in_rpr = false;
            }
            b"endParaRPr" if self.in_end_para_rpr => {
                self.in_end_para_rpr = false;
            }
            b"defRPr" if self.in_para_default_rpr => {
                self.in_para_default_rpr = false;
                self.para_end_run_style = self.para_default_run_style.clone();
            }
            b"lnSpc" if self.in_ln_spc => {
                self.in_ln_spc = false;
            }
            b"spcBef" if self.in_spc_bef => {
                self.in_spc_bef = false;
            }
            b"spcAft" if self.in_spc_aft => {
                self.in_spc_aft = false;
            }
            _ => return false,
        }
        true
    }

    /// Solid-fill and style-ref scope closes.
    ///
    /// Returns `true` when the element was dispatched here (same contiguous
    /// arm-order preservation as the `handle_start_*` sub-handlers).
    fn handle_end_fill_and_style_refs(&mut self, local_name: &[u8]) -> bool {
        match local_name {
            b"solidFill" | b"highlight" if self.solid_fill_ctx != SolidFillCtx::None => {
                self.solid_fill_ctx = SolidFillCtx::None;
            }
            b"lnRef" if self.in_style_ln_ref => {
                self.in_style_ln_ref = false;
            }
            b"effectRef" if self.in_style_effect_ref => {
                self.in_style_effect_ref = false;
            }
            b"fillRef" if self.in_style_fill_ref => {
                self.in_style_fill_ref = false;
                // The two no-fill sentinel indices do not paint their child
                // placeholder color, even when it carries an alpha transform.
                if matches!(self.shape.style_fill_idx, Some(0 | 1000)) {
                    self.shape.style_fill_color = None;
                    self.shape.style_fill_alpha = None;
                }
            }
            b"fontRef" if self.in_style_font_ref => {
                self.in_style_font_ref = false;
            }
            b"t" if self.in_text => {
                self.in_text = false;
            }
            _ => return false,
        }
        true
    }

    /// Picture close (finalizes the image element) and graphic-frame flags.
    ///
    /// Returns `true` when the element was dispatched here (same contiguous
    /// arm-order preservation as the `handle_start_*` sub-handlers).
    fn handle_end_picture_and_frame(&mut self, local_name: &[u8]) -> bool {
        match local_name {
            b"pic" if self.in_pic => {
                let mut groups = self.ctx.groups;
                if self.pic.has_placeholder
                    && !self.pic.has_explicit_xfrm
                    && let Some(geometry) = self.placeholder_geometry.and_then(|map| {
                        map.lookup(self.pic.ph_type.as_deref(), self.pic.ph_idx.as_deref())
                    })
                {
                    self.pic.x = geometry.x;
                    self.pic.y = geometry.y;
                    self.pic.cx = geometry.cx;
                    self.pic.cy = geometry.cy;
                    self.pic.rotation_deg = geometry.rotation_deg;
                    groups = &[];
                }
                // A template's picture placeholder is often an `ellipse` or a
                // custom path: PowerPoint crops every photo dropped into it to
                // that outline. The outline inherits on its own, independent of
                // the frame above, so a picture that restates its `<a:xfrm>`
                // still takes the layout's clip. Without it the photo's full
                // rectangular canvas paints around the circle (issue #1373).
                if self.pic.has_placeholder
                    && self.pic.prst_geom.is_none()
                    && self.pic.custom_geometry.is_empty()
                    && let Some(map) = self.placeholder_geometry
                    && let Some(inherited) = map.lookup_shape_geometry(
                        self.pic.ph_type.as_deref(),
                        self.pic.ph_idx.as_deref(),
                    )
                {
                    self.pic.custom_geometry = inherited.subpaths.to_vec();
                    self.pic.painted_paths = inherited.painted_paths.to_vec();
                    self.pic.adjustments = inherited.adjustments.to_vec();
                    self.pic.prst_geom = Some(inherited.preset.unwrap_or("rect").to_string());
                }
                if self.pic.has_placeholder
                    && let Some(map) = self.placeholder_geometry
                {
                    let (of, idx) = (self.pic.ph_type.clone(), self.pic.ph_idx.clone());
                    for properties in map.lookup_properties(of.as_deref(), idx.as_deref()) {
                        inherit_picture_paint(&mut self.pic, properties, &self.ctx);
                    }
                }
                self.pic.place_in_groups(groups);
                apply_picture_style(&mut self.pic, &self.ctx);
                let mut effects: Effects = std::mem::take(&mut self.pic.effects);
                if !self.ctx.choices.not_powerpoint {
                    mirror_effects(&mut effects, self.pic.flip_h, self.pic.flip_v);
                }
                let authored_turn: Option<f64> = self.pic.rotation_deg;
                let staged = stage_scene(
                    self.pic
                        .scene
                        .take()
                        .filter(|_| !self.ctx.choices.not_powerpoint),
                    (self.pic.x, self.pic.y, self.pic.cx, self.pic.cy),
                    &mut self.pic.rotation_deg,
                );
                if let Some((scene, _)) = &staged {
                    scene.limit(&mut effects);
                    effects.relief = scene.picture_relief();
                }
                self.pic.fill_rect = self.pic.fill_rect.or(self.pic.crop_margin);
                self.pic.take_preset_outline();
                let is_missing: bool = is_missing_picture(&self.pic, self.ctx.images);
                let backdrop = picture_backdrop(&self.pic).filter(|_| !is_missing);
                let (mut element, picture_warnings) = finalize_picture(
                    &self.pic,
                    self.ctx.images,
                    &self.ctx.theme.pictures,
                    self.ctx.warning_context,
                );
                // An opaque, upright picture's frame casts the shadow; any other
                // casts it from what it shows.
                let rotation_deg: f64 = self.pic.rotation_deg.or(authored_turn).unwrap_or(0.0);
                let compound: CompoundLine = self
                    .pic
                    .ln_compound
                    .filter(|_| !self.ctx.choices.not_powerpoint)
                    .unwrap_or(CompoundLine::Single);
                let is_plain: bool = rotation_deg == 0.0
                    && compound == CompoundLine::Single
                    && backdrop.is_none()
                    && staged
                        .as_ref()
                        .is_none_or(|(scene, _)| scene.faces_viewer());
                let shadow: Option<Shadow> = if self.ctx.choices.not_powerpoint {
                    effects.unposed_shadow()
                } else {
                    effects
                        .plain_shadow()
                        .filter(|_| is_plain && element.as_ref().is_some_and(is_opaque_picture))
                };
                let is_wrapped: bool = shadow.is_none() && !self.ctx.choices.not_powerpoint;
                if let Some(FixedElementKind::Image(image)) =
                    element.as_mut().map(|element| &mut element.kind)
                {
                    image.shadow = shadow;
                }
                self.warnings.extend(picture_warnings);
                if is_missing {
                    element = missing_picture(&mut self.pic, self.ctx.warning_context);
                }
                // An OLE object's preview is hidden with its frame.
                if !(self.pic.hidden || self.in_graphic_frame && self.gf.hidden) {
                    let shown = backdrop.into_iter().chain(element).collect();
                    let mirrored: bool = self.pic.flip_h != self.pic.flip_v;
                    let shown = split_compound_lines(shown, compound, mirrored);
                    let mut shown = match staged {
                        Some((scene, frame)) => {
                            let front = front_effects(&scene, &mut effects);
                            show_scene_with_front(shown, &scene, frame, front)
                        }
                        None => shown,
                    };
                    if is_wrapped {
                        let frame: (f64, f64, f64, f64) = (
                            emu_to_pt(self.pic.x),
                            emu_to_pt(self.pic.y),
                            emu_to_pt(self.pic.cx),
                            emu_to_pt(self.pic.cy),
                        );
                        shown = wrap_in_effects(shown, effects, frame, rotation_deg, true);
                    }
                    self.elements.extend(shown);
                }
                self.in_pic = false;
            }
            b"spPr" if self.in_pic && self.pic.in_sp_pr => {
                self.pic.in_sp_pr = false;
            }
            b"prstGeom" if self.in_pic && self.pic.in_prst_geom => {
                self.pic.in_prst_geom = false;
            }
            b"ln" if self.in_pic && self.pic.in_ln => {
                self.pic.in_ln = false;
            }
            b"xfrm" if self.pic.in_xfrm => {
                self.pic.in_xfrm = false;
            }
            b"graphicFrame" if self.in_graphic_frame => {
                self.in_graphic_frame = false;
                if !self.gf.has_picture
                    && !self.gf.hidden
                    && let Some(shape) = self.gf.ole_shape.take()
                {
                    let frame = [self.gf.x, self.gf.y, self.gf.cx, self.gf.cy];
                    self.push_vml_picture(&shape, Some(frame));
                }
            }
            b"control" if self.control_shape.is_some() => self.finish_control(),
            b"xfrm" if self.gf.in_xfrm => {
                self.gf.in_xfrm = false;
            }
            _ => return false,
        }
        true
    }

    /// Draw a control that carried no `p:pic` from its legacy VML shape.
    fn finish_control(&mut self) {
        if let Some(shape) = self.control_shape.take() {
            self.push_vml_picture(&shape, None);
        }
    }

    /// Draw the picture of a legacy VML shape, in `frame` (EMU) or else where
    /// the shape itself is.
    fn push_vml_picture(&mut self, spid: &str, frame: Option<[i64; 4]>) {
        let key: String = super::vml::shape_key(spid);
        let Some(vml) = self
            .ctx
            .images
            .get(&key)
            .and_then(|asset| asset.vml.as_ref())
        else {
            return;
        };
        let bounds = vml
            .bounds
            .map(|bounds| bounds.map(|points| (points * 12_700.0).round() as i64));
        let Some([x, y, cx, cy]) = frame.filter(|&[_, _, cx, cy]| cx > 0 && cy > 0).or(bounds)
        else {
            return;
        };
        let mut picture = PictureState {
            x,
            y,
            cx,
            cy,
            blip_embed: Some(key),
            ..PictureState::default()
        };
        if let Some(stroke) = &vml.stroke {
            picture.ln_color = Some(stroke.color);
            picture.ln_width_emu = (stroke.width * 12_700.0).round() as i64;
        }
        let (element, warnings) = finalize_picture(
            &picture,
            self.ctx.images,
            &self.ctx.theme.pictures,
            self.ctx.warning_context,
        );
        self.warnings.extend(warnings);
        self.elements.extend(element);
    }

    /// Consume the parser and return the accumulated results.
    fn finish(self) -> (Vec<FixedElement>, Vec<ConvertWarning>) {
        (self.elements, self.warnings)
    }
}

// ── Main parse function ─────────────────────────────────────────────────

/// A parsed slide part: its elements, warnings and clickable areas.
#[derive(Default)]
pub(super) struct ParsedSlidePart {
    pub(super) elements: Vec<FixedElement>,
    pub(super) warnings: Vec<ConvertWarning>,
    pub(super) links: Vec<crate::ir::LinkArea>,
    /// The relationship of each top-level chart and diagram, in the order the
    /// slide names them, with how many elements stand behind it.
    frame_slots: Vec<(String, usize)>,
}

/// Parse selected slide XML, keeping the shapes' click actions as link areas.
pub(super) fn parse_slide_xml_with_links<'a>(
    xml: &'a str,
    ctx: &SlideParseContext<'a>,
    placeholder_geometry: Option<&'a PlaceholderGeometryMap>,
) -> Result<ParsedSlidePart, ConvertError> {
    parse_slide_xml_inner(xml, ctx, false, placeholder_geometry)
}

/// Shape elements whose `p:cNv*Pr` can carry a click action.
fn is_linkable_shape(local_name: &[u8]) -> bool {
    matches!(local_name, b"sp" | b"cxnSp" | b"pic" | b"graphicFrame")
}

/// Shape-level click actions (`p:cNvPr/a:hlinkClick`), followed beside the
/// element handlers so they need not know about links (issue #2473).
///
/// A shape's link covers whatever elements it produced, so its area is their
/// bounding box, after placeholder inheritance and group transforms have
/// already been applied by the handlers.
#[derive(Default)]
struct ShapeLinkTracker {
    /// Open linkable shapes: where their elements start, and their action.
    open: Vec<(usize, Option<crate::ir::LinkTarget>)>,
    /// Depth inside `p:cNvPr`, whose `a:hlinkClick` is the shape's own action.
    in_non_visual_props: usize,
    areas: Vec<crate::ir::LinkArea>,
}

impl ShapeLinkTracker {
    fn open_shape(&mut self, elements: &[FixedElement]) {
        self.open.push((elements.len(), None));
    }

    fn close_shape(&mut self, elements: &[FixedElement]) {
        if let Some((start, Some(target))) = self.open.pop() {
            self.add_area(&elements[start.min(elements.len())..], target);
        }
    }

    fn add_area(&mut self, produced: &[FixedElement], target: crate::ir::LinkTarget) {
        let Some((left, top, right, bottom)) = produced.iter().fold(None, |bounds, element| {
            let (x, y) = (element.x, element.y);
            let (r, b) = (element.x + element.width, element.y + element.height);
            Some(match bounds {
                None => (x, y, r, b),
                Some((l, t, rr, bb)) => (
                    f64::min(l, x),
                    f64::min(t, y),
                    f64::max(rr, r),
                    f64::max(bb, b),
                ),
            })
        }) else {
            return;
        };
        self.areas.push(crate::ir::LinkArea {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
            target,
        });
    }
}

/// Read an `a:hlinkClick`'s target through the part's relationships.
fn resolve_click_action(
    ctx: &SlideParseContext<'_>,
    e: &BytesStart<'_>,
) -> Option<crate::ir::LinkTarget> {
    let links = ctx.links?;
    let rid: Option<String> = get_attr_str(e, b"r:id");
    let action: Option<String> = get_attr_str(e, b"action");
    links.resolve(rid.as_deref(), action.as_deref())
}

/// The click action of a group about to be consumed whole by its handler: the
/// `a:hlinkClick` in the group's own `p:nvGrpSpPr`, read ahead in the source.
fn group_click_action(
    ctx: &SlideParseContext<'_>,
    xml: &str,
    group_body_start: usize,
) -> Option<crate::ir::LinkTarget> {
    ctx.links?;
    let rest: &str = xml.get(group_body_start..)?;
    // The group's first child is `p:nvGrpSpPr`; read up to its end tag, the
    // second `nvGrpSpPr` after the opening one.
    let opening: usize = rest.find("nvGrpSpPr")?;
    let closing: usize = opening + 1 + rest[opening + 1..].find("nvGrpSpPr>")?;
    let non_visual: &str = &rest[..closing];
    let mut reader = Reader::from_str(non_visual);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e))
                if e.local_name().as_ref() == b"hlinkClick" =>
            {
                return resolve_click_action(ctx, e);
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// Parse content whose alternate branches were already selected in the full
/// part's namespace scope. Group fragments must not repeat that selection.
pub(super) fn parse_slide_xml_inner<'a>(
    xml: &'a str,
    ctx: &SlideParseContext<'a>,
    skip_placeholders: bool,
    placeholder_geometry: Option<&'a PlaceholderGeometryMap>,
) -> Result<ParsedSlidePart, ConvertError> {
    let mut reader = Reader::from_str(xml);
    let mut parser = SlideXmlParser::new(xml, *ctx);
    parser.skip_placeholders = skip_placeholders;
    parser.placeholder_geometry = placeholder_geometry;
    let mut shape_links = ShapeLinkTracker::default();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let local = e.local_name();
                let local = local.as_ref();
                if local == b"grpSp" {
                    // The group handler consumes the whole subtree, so its
                    // action is read ahead and its area is what it produced.
                    let start: usize = parser.elements.len();
                    let action = group_click_action(ctx, xml, reader.buffer_position() as usize);
                    parser.handle_start(&mut reader, e);
                    if let Some(target) = action {
                        shape_links.add_area(&parser.elements[start..], target);
                    }
                    continue;
                }
                if is_linkable_shape(local) {
                    shape_links.open_shape(&parser.elements);
                } else if local == b"cNvPr" && !shape_links.open.is_empty() {
                    shape_links.in_non_visual_props += 1;
                } else if local == b"hlinkClick" {
                    observe_click_action(ctx, e, &mut parser, &mut shape_links);
                } else if matches!(local, b"r" | b"fld") {
                    parser.run_href = None;
                } else if local == b"oMath" {
                    parser.open_equation(reader.buffer_position() as usize);
                } else if local == b"oMathPara" && !ctx.choices.not_powerpoint {
                    parser.equation_alignment = Some((Alignment::Center, true));
                }
                parser.handle_start(&mut reader, e);
            }
            Ok(Event::Empty(ref e)) => {
                if e.local_name().as_ref() == b"hlinkClick" {
                    observe_click_action(ctx, e, &mut parser, &mut shape_links);
                } else if e.local_name().as_ref() == b"relIds"
                    && !parser.gf.hidden
                    && let Some(data_rid) = get_attr_str(e, b"r:dm")
                {
                    parser.frame_slots.push((data_rid, parser.elements.len()));
                } else if e.local_name().as_ref() == b"jc"
                    && let Some(alignment) = &mut parser.equation_alignment
                {
                    *alignment = match get_attr_str(e, b"m:val").as_deref() {
                        Some("left") => (Alignment::Left, false),
                        Some("right") => (Alignment::Right, false),
                        Some("center") => (Alignment::Center, false),
                        _ => (Alignment::Center, true),
                    };
                }
                parser.handle_empty(e);
            }
            Ok(Event::Text(ref t)) => {
                if let Some(text) = decode_pptx_text_event(t) {
                    parser.handle_text(&text);
                }
            }
            Ok(Event::GeneralRef(ref reference)) => {
                if let Some(text) = crate::parser::xml_util::decode_general_ref(reference) {
                    parser.handle_text(&text);
                }
            }
            Ok(Event::End(ref e)) => {
                let local = e.local_name();
                let local = local.as_ref();
                parser.handle_end(local);
                if local == b"oMath" {
                    parser.close_equation(xml, reader.buffer_position() as usize);
                }
                if is_linkable_shape(local) {
                    shape_links.close_shape(&parser.elements);
                } else if local == b"cNvPr" && shape_links.in_non_visual_props > 0 {
                    shape_links.in_non_visual_props -= 1;
                }
            }
            Ok(Event::Eof) => break,
            Err(error) => {
                return Err(crate::parser::parse_err(format!(
                    "XML error in slide: {error}"
                )));
            }
            _ => {}
        }
    }

    let frame_slots: Vec<(String, usize)> = std::mem::take(&mut parser.frame_slots);
    let (elements, warnings) = parser.finish();
    Ok(ParsedSlidePart {
        elements,
        warnings,
        links: shape_links.areas,
        frame_slots,
    })
}

/// Route an `a:hlinkClick` to the shape it belongs to (inside `p:cNvPr`) or
/// to the run being read (inside `a:rPr`). Elsewhere, such as a list style's
/// `a:defRPr`, it is a style default rather than an action.
fn observe_click_action(
    ctx: &SlideParseContext<'_>,
    e: &BytesStart<'_>,
    parser: &mut SlideXmlParser<'_>,
    shape_links: &mut ShapeLinkTracker,
) {
    if shape_links.in_non_visual_props > 0 {
        if let Some((_, action)) = shape_links.open.last_mut() {
            *action = resolve_click_action(ctx, e);
        }
    } else if parser.in_rpr {
        parser.run_href = resolve_click_action(ctx, e);
    }
}

#[cfg(test)]
mod picture_mask_tests {
    use super::{apply_path_mask, clip_svg_to_path, row_crossings};

    fn point_is_inside_even_odd(subpaths: &[crate::ir::Subpath], px: f64, py: f64) -> bool {
        let mut crossings: Vec<f64> = Vec::new();
        row_crossings(subpaths, py, &mut crossings);
        crossings.iter().filter(|&&x| px < x).count() % 2 == 1
    }
    use crate::config::ConvertOptions;
    use crate::ir::{FixedElementKind, ImageCrop, ImageFormat, Page};
    use crate::parser::Parser as _;

    const SVG: &str = r#"<svg width="100" height="50" viewBox="0 0 100 50" xmlns="http://www.w3.org/2000/svg"><rect width="100" height="50"/></svg>"#;

    /// An SVG takes its `a:custGeom` as a `<clipPath>` rather than an alpha
    /// mask, since there is no raster to mask (issue #897).
    ///
    /// The subpaths arrive normalised to 0..1 of the picture box, so they are
    /// scaled onto the root's own viewBox to become user-space coordinates.
    #[test]
    fn an_svg_takes_its_custom_geometry_as_a_clip_path() {
        let triangle = vec![crate::ir::Subpath::closed_outline(vec![
            (0.0, 0.0),
            (1.0, 0.0),
            (0.0, 1.0),
        ])];
        let out =
            clip_svg_to_path(SVG.as_bytes(), &[triangle], None, None).expect("the SVG is clipped");
        let text = String::from_utf8(out).expect("still an SVG");

        assert!(text.contains("<clipPath"), "a clipPath is added: {text}");
        assert!(
            text.contains(r#"clipPathUnits="userSpaceOnUse""#),
            "the path is in the root's own units: {text}"
        );
        // 0..1 across a 100 x 50 viewBox.
        assert!(
            text.contains("M 0 0 L 100 0 L 0 50 Z"),
            "the triangle is scaled onto the viewBox: {text}"
        );
        assert!(
            text.contains(r#"clip-rule="evenodd""#),
            "an inner boundary must carve a hole, as the raster mask does: {text}"
        );
        assert!(
            text.contains(r#"<rect width="100" height="50"/>"#),
            "the drawing itself is untouched: {text}"
        );
        assert!(
            text.trim_end().ends_with("</svg>"),
            "the document stays well formed: {text}"
        );
    }

    fn left_half() -> crate::ir::Subpath {
        crate::ir::Subpath::closed_outline(vec![(0.0, 0.0), (0.5, 0.0), (0.5, 1.0), (0.0, 1.0)])
    }

    /// The root may come after a declaration and comments, have a prefix, and
    /// state its size instead of a box.
    #[test]
    fn an_svg_is_clipped_however_its_root_is_written() {
        use resvg::{tiny_skia, usvg};
        let ns = "http://www.w3.org/2000/svg";
        let rect = r#"rect width="100" height="50" fill="red"/>"#;
        for svg in [
            format!(
                r#"<?xml version="1.0"?><!-- <svg> --><svg xmlns="{ns}" viewBox='0 0 100 50'><{rect}</svg ><!-- </svg> -->"#
            ),
            format!(r#"<svg xmlns="{ns}" width="100" height="50px"><{rect}</svg>"#),
            format!(r#"<s:svg xmlns:s="{ns}" viewBox="0,0,100,50"><s:{rect}</s:svg>"#),
        ] {
            let out =
                clip_svg_to_path(svg.as_bytes(), &[vec![left_half()]], None, None).expect("a cut");
            let tree = usvg::Tree::from_data(&out, &usvg::Options::default()).unwrap();
            let mut pixels = tiny_skia::Pixmap::new(100, 50).unwrap();
            resvg::render(&tree, usvg::Transform::default(), &mut pixels.as_mut());
            let alpha = [25, 75].map(|x| pixels.pixel(x, 25).unwrap().alpha());
            assert_eq!(alpha, [255, 0], "{svg}");
        }
    }

    /// A root without a usable size is left alone rather than clipped against
    /// guessed units.
    #[test]
    fn an_svg_without_a_size_is_not_clipped() {
        for root in ["<svg", r#"<svg width="100%" height="10""#] {
            let svg = format!(r#"{root}><rect width="10" height="10"/></svg>"#);
            assert!(clip_svg_to_path(svg.as_bytes(), &[vec![left_half()]], None, None).is_none());
        }
    }

    /// The unit square, and a smaller square inside it.
    fn frame() -> Vec<crate::ir::Subpath> {
        vec![
            crate::ir::Subpath::closed_outline(vec![
                (0.0, 0.0),
                (1.0, 0.0),
                (1.0, 1.0),
                (0.0, 1.0),
            ]),
            crate::ir::Subpath::closed_outline(vec![
                (0.25, 0.25),
                (0.75, 0.25),
                (0.75, 0.75),
                (0.25, 0.75),
            ]),
        ]
    }

    /// A picture's custom crop keeps what the path encloses and clears the
    /// rest, so a point outside every subpath is masked away (issue #872).
    #[test]
    fn a_point_outside_the_only_subpath_is_masked() {
        let triangle = vec![crate::ir::Subpath::closed_outline(vec![
            (0.0, 0.0),
            (1.0, 0.0),
            (0.0, 1.0),
        ])];
        assert!(point_is_inside_even_odd(&triangle, 0.1, 0.1));
        assert!(!point_is_inside_even_odd(&triangle, 0.9, 0.9));
    }

    /// An inner boundary carves a hole rather than adding to the fill, so the
    /// middle of a frame is masked away too (issues #870, #872).
    #[test]
    fn the_inside_of_a_frame_is_a_hole() {
        assert!(
            point_is_inside_even_odd(&frame(), 0.1, 0.5),
            "the band between the two rings is kept"
        );
        assert!(
            !point_is_inside_even_odd(&frame(), 0.5, 0.5),
            "the centre falls inside both rings, so it is a hole"
        );
        assert!(
            !point_is_inside_even_odd(&frame(), 1.5, 0.5),
            "a point outside both is masked"
        );
    }

    /// A degenerate subpath encloses nothing and must not swallow the picture.
    #[test]
    fn a_subpath_with_too_few_points_is_ignored() {
        let degenerate = vec![crate::ir::Subpath::closed_outline(vec![
            (0.0, 0.0),
            (1.0, 1.0),
        ])];
        assert!(!point_is_inside_even_odd(&degenerate, 0.5, 0.5));
    }

    /// A vertex exactly on the ray must not be counted twice, or a whole row
    /// of the mask inverts.
    #[test]
    fn a_vertex_on_the_ray_is_counted_once() {
        let diamond = vec![crate::ir::Subpath::closed_outline(vec![
            (0.5, 0.0),
            (1.0, 0.5),
            (0.5, 1.0),
            (0.0, 0.5),
        ])];
        assert!(point_is_inside_even_odd(&diamond, 0.5, 0.5));
        assert!(!point_is_inside_even_odd(&diamond, 0.05, 0.05));
        // The ray at y = 0.5 passes exactly through the left and right vertices.
        assert!(!point_is_inside_even_odd(&diamond, 1.2, 0.5));
    }

    /// PowerPoint crops the source with `a:srcRect` first and clips the
    /// resulting frame with the custom geometry second. The renderer applies
    /// the crop later by narrowing the viewBox, so the clip has to be written
    /// into the region that narrowing will keep — expressed against the full
    /// box it lands on the pre-crop artwork instead (issue #1018).
    #[test]
    fn a_src_rect_crop_moves_the_svg_clip_into_the_kept_region() {
        let triangle = vec![crate::ir::Subpath::closed_outline(vec![
            (0.0, 0.0),
            (1.0, 0.0),
            (0.0, 1.0),
        ])];
        let crop = ImageCrop {
            left: 0.25,
            top: 0.0,
            right: 0.25,
            bottom: 0.0,
        };
        let out = clip_svg_to_path(SVG.as_bytes(), &[triangle], Some(crop), None)
            .expect("the SVG is clipped");
        let text = String::from_utf8(out).expect("still an SVG");
        // The kept region is x 25..75 of the 100 x 50 viewBox.
        assert!(
            text.contains("M 25 0 L 75 0 L 25 50 Z"),
            "the clip spans the cropped frame, not the full box: {text}"
        );
    }

    /// A crop the renderer will refuse to apply (nothing kept) must leave the
    /// clip on the full box, or clip and crop disagree about the frame again.
    #[test]
    fn a_degenerate_crop_leaves_the_svg_clip_on_the_full_box() {
        let triangle = vec![crate::ir::Subpath::closed_outline(vec![
            (0.0, 0.0),
            (1.0, 0.0),
            (0.0, 1.0),
        ])];
        let crop = ImageCrop {
            left: 0.7,
            top: 0.0,
            right: 0.7,
            bottom: 0.0,
        };
        let out = clip_svg_to_path(SVG.as_bytes(), &[triangle], Some(crop), None)
            .expect("the SVG is clipped");
        let text = String::from_utf8(out).expect("still an SVG");
        assert!(
            text.contains("M 0 0 L 100 0 L 0 50 Z"),
            "an unapplied crop keeps the clip on the full box: {text}"
        );
    }

    /// The raster mask has the same two coordinate systems: the alpha is
    /// zeroed on the full bitmap while the crop happens later in the
    /// renderer, so the path has to be evaluated in cropped-frame
    /// coordinates (issue #1018).
    #[test]
    fn a_src_rect_crop_moves_the_raster_mask_too() {
        let opaque = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(opaque)
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("encode the fixture");
        // Keep the right half of the source; the path keeps the frame's
        // left half — pixels 4..6 of the original bitmap.
        let crop = ImageCrop {
            left: 0.5,
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
        };
        let half = vec![crate::ir::Subpath::closed_outline(vec![
            (0.0, 0.0),
            (0.5, 0.0),
            (0.5, 1.0),
            (0.0, 1.0),
        ])];
        let (data, _format) = apply_path_mask(
            &png.into_inner(),
            std::slice::from_ref(&half),
            Some(crop),
            None,
        )
        .expect("the raster is masked");
        let masked = image::load_from_memory(&data).expect("decode").into_rgba8();
        assert_eq!(
            masked.get_pixel(4, 4)[3],
            255,
            "the frame's left half survives"
        );
        assert_eq!(
            masked.get_pixel(7, 4)[3],
            0,
            "the frame's right half is masked away"
        );
    }

    /// End to end through the parser: the probe deck's slide 2 combines
    /// `srcRect l="20000" t="10000"` with a pentagon custGeom on an SVG
    /// picture (the issue #1018 shape). The clip must land in the kept
    /// region of the 800x600 viewBox — x 160..800, y 60..600 — not the
    /// full box.
    #[test]
    fn a_cropped_svg_pictures_clip_lands_in_the_kept_region() {
        let data = include_bytes!("../../../../tests/fixtures/pptx/svg-srcrect-clip-probe.pptx");
        let (doc, _warnings) = crate::parser::pptx::PptxParser
            .parse(data, &ConvertOptions::default())
            .expect("the probe deck parses");
        let Page::Fixed(page) = &doc.pages[1] else {
            panic!("slide 2 is a fixed page");
        };
        let svg = page
            .elements
            .iter()
            .find_map(|element| match &element.kind {
                FixedElementKind::Image(image) if image.format == ImageFormat::Svg => {
                    Some(std::str::from_utf8(&image.data).expect("SVG stays UTF-8"))
                }
                _ => None,
            })
            .expect("slide 2 carries the clipped SVG");
        // Pentagon vertices mapped into the kept region: apex (480, 60) and
        // the mid-left anchor (160, 330). The full-box mapping would put
        // them at (400, 0) and (0, 300).
        assert!(
            svg.contains("M 480 60") && svg.contains("L 160 330"),
            "the clip is written in cropped-frame coordinates: {}",
            &svg[..svg.len().min(600)]
        );
    }
    #[test]
    fn a_coarse_bitmap_is_made_finer_before_it_is_masked() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(20, 300)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let png = png.into_inner();
        let (finer, _) = super::fine_enough_to_mask(&png, (100.0, 100.0)).unwrap();
        let finer = image::load_from_memory(&finer).unwrap();
        assert_eq!((finer.width(), finer.height()), (200, 300));
        assert!(super::fine_enough_to_mask(&png, (10.0, 100.0)).is_none());
    }

    #[test]
    fn source_crop_and_destination_stretch_preserve_custom_mask_coordinates() {
        let half = vec![crate::ir::Subpath::closed_outline(vec![
            (0.0, 0.0),
            (0.5, 0.0),
            (0.5, 1.0),
            (0.0, 1.0),
        ])];
        let crop = Some(ImageCrop {
            left: 0.25,
            ..ImageCrop::default()
        });
        let fill = Some(crate::ir::ImageFillRect {
            left: -0.5,
            ..crate::ir::ImageFillRect::default()
        });
        let svg =
            clip_svg_to_path(SVG.as_bytes(), std::slice::from_ref(&half), crop, fill).unwrap();
        let svg = std::str::from_utf8(&svg).unwrap();
        assert!(
            svg.contains("M 50 0 L 75 0 L 75 50 L 50 50 Z"),
            "custom clip must occupy the destination's left half: {svg}"
        );
        let original = image::RgbaImage::from_pixel(8, 8, image::Rgba([40, 120, 225, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(original)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let masked =
            apply_path_mask(&png.into_inner(), std::slice::from_ref(&half), crop, fill).unwrap();
        let masked = image::load_from_memory(&masked.0).unwrap().into_rgba8();
        assert_eq!(
            masked.get_pixel(5, 4)[3],
            255,
            "the destination's left half remains painted"
        );
        assert_eq!(
            masked.get_pixel(6, 4)[3],
            0,
            "its right half is clipped out"
        );
    }
}
