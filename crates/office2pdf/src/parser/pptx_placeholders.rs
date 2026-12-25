//! Placeholder inheritance for PPTX slides.
//!
//! A slide placeholder (`<p:sp>`/`<p:pic>` with `<p:ph>`) that omits
//! `<a:xfrm>` inherits its position, size and rotation from the matching
//! placeholder in the slide layout, which in turn may inherit from the slide
//! master (ECMA-376 §19.3.1.36). Placeholder text likewise stacks the master's
//! `<p:txStyles>` bucket, the master placeholder's `<a:lstStyle>`, and the
//! layout placeholder's `<a:lstStyle>` beneath slide-local properties.
//!
//! `<a:bodyPr>` inherits attribute by attribute on the same chain: an anchor
//! or text inset the slide omits comes from the layout placeholder, then the
//! master's, rather than resetting to the built-in default.
//!
//! Shape fill follows the same chain: a slide placeholder that declares no
//! fill of its own takes the `<a:solidFill>` on the layout placeholder's
//! `<p:spPr>`, then the master's. An explicit `<a:noFill/>` is an answer and
//! ends the chain, and a fill nested in `<a:ln>` is the outline's, not the
//! shape's.
//!
//! Shape geometry follows it too: a slide placeholder with no
//! `<a:custGeom>`/`<a:prstGeom>` of its own takes the layout placeholder's
//! path or preset, then the master's, so the inherited fill paints the
//! declared path rather than the bounding rectangle (issue #1029).

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::PptxTextBodyStyleDefaults;
use super::text::{PptxBodyProps, parse_pptx_body_props, parse_pptx_list_style};
use super::theme::{
    ColorMapData, PptxMasterTextStyles, ThemeData, parse_color_from_empty, parse_color_from_start,
};
use crate::ir::Color;
use crate::parser::xml_util::{get_attr_emu, get_attr_i64, get_attr_str};

/// Resolved placeholder position and size, in EMU, with the rotation the
/// same `<a:xfrm>` declares.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct PlaceholderGeometry {
    pub(super) x: i64,
    pub(super) y: i64,
    pub(super) cx: i64,
    pub(super) cy: i64,
    /// `<a:xfrm rot>` in clockwise degrees. A template rotates the box on the
    /// layout to run a strip of text down an edge, and the slide placeholder
    /// that inherits the box has to inherit the angle with it (issue #881) —
    /// the offset and extent alone describe a box that is off-slide and
    /// wider than the slide is tall.
    pub(super) rotation_deg: Option<f64>,
}

/// A placeholder declared by one inheritance layer (layout or master).
#[derive(Debug, Clone)]
struct LayerPlaceholder {
    ph_type: Option<String>,
    ph_idx: Option<String>,
    geometry: Option<PlaceholderGeometry>,
    /// What an `<a:xfrm>` states, even an empty one: PowerPoint takes nought
    /// for what is missing and asks no further.
    stated_position: Option<PlaceholderGeometry>,
    /// Whether it stands in a group, where PowerPoint takes it for a shape: it
    /// prints itself, and gives no placeholder of a slide its place.
    in_group: bool,
    /// Parsed `<a:lstStyle>` from the placeholder's own `<p:txBody>`.
    text_defaults: Option<PptxTextBodyStyleDefaults>,
    /// Attributes stated on the placeholder's `<a:bodyPr>`. This is where a
    /// template puts the vertical anchor and the text insets a slide
    /// placeholder's bare `<a:bodyPr/>` expects to inherit (issues #873,
    /// #877, #878).
    body_props: PptxBodyProps,
    /// `<a:solidFill>` declared directly on the placeholder's `<p:spPr>`.
    /// A slide placeholder that names no fill of its own paints this one — it
    /// is where a template puts the colour band behind a title (issue #856).
    fill: Option<PlaceholderFill>,
    /// `<a:noFill/>` on the placeholder's `<p:spPr>`. An explicit "no fill"
    /// is an answer, so it ends the inheritance chain rather than letting the
    /// master's fill through.
    explicit_no_fill: bool,
    /// `<a:custGeom>` on the placeholder's `<p:spPr>`, flattened to subpaths
    /// in the shape's normalized box. Inheriting the fill without the path it
    /// was drawn for painted a template's curved panel as its bounding
    /// rectangle (issue #1029).
    shape_geometry: Vec<crate::ir::Subpath>,
    /// How each path of it is painted, where they differ.
    painted_paths: Vec<super::custom_geometry::PaintedPath>,
    text_rect: Option<super::custom_geometry::GeometryTextRect>,
    /// `<a:prstGeom prst>` on the placeholder's `<p:spPr>`. A preset band
    /// (e.g. `roundRect`) inherits along the same chain as a custom path.
    prst_geom: Option<String>,
    /// The `<a:gd>` values of the preset.
    adjustments: Vec<(String, f64)>,
    /// The placeholder's `<p:spPr>` and `<p:style>` as written, for what is
    /// only read when a slide's own shape asks for it.
    properties: String,
}

/// The shape geometry a slide placeholder inherits from its layout or master
/// copy: flattened `<a:custGeom>` subpaths, or a preset name, or both empty
/// when neither layer stated one.
pub(super) struct PlaceholderShapeGeometry<'a> {
    pub(super) subpaths: &'a [crate::ir::Subpath],
    pub(super) painted_paths: &'a [super::custom_geometry::PaintedPath],
    /// Where the outline holds its text, if it says.
    pub(super) text_rect: Option<super::custom_geometry::GeometryTextRect>,
    pub(super) preset: Option<&'a str>,
    pub(super) adjustments: &'a [(String, f64)],
}

impl PlaceholderShapeGeometry<'_> {
    fn of(entry: &LayerPlaceholder) -> Option<PlaceholderShapeGeometry<'_>> {
        (!entry.shape_geometry.is_empty() || entry.prst_geom.is_some()).then_some(
            PlaceholderShapeGeometry {
                subpaths: &entry.shape_geometry,
                painted_paths: &entry.painted_paths,
                text_rect: entry.text_rect,
                preset: entry.prst_geom.as_deref(),
                adjustments: &entry.adjustments,
            },
        )
    }
}

/// A placeholder's inherited solid fill: the resolved colour and the `a:alpha`
/// the template applied to it, as a 0..1 fraction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct PlaceholderFill {
    pub(super) color: Color,
    pub(super) opacity: Option<f64>,
}

/// Where PowerPoint puts a placeholder whose slide does not say.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum PlaceholderPosition {
    At(PlaceholderGeometry),
    /// No layout or master gives it a place.
    Nowhere,
    /// Not known, for want of a layout or a master.
    Unknown,
}

/// Placeholder inheritance lookup table for one slide, built from its
/// layout and master XML.
#[derive(Debug, Default)]
pub(super) struct PlaceholderGeometryMap {
    layout: Vec<LayerPlaceholder>,
    master: Vec<LayerPlaceholder>,
    master_text_styles: PptxMasterTextStyles,
    /// Whether the slide has a layout and that a master.
    has_layers: bool,
}

impl PlaceholderGeometryMap {
    pub(super) fn build(
        layout_xml: Option<&str>,
        master_xml: Option<&str>,
        theme: &ThemeData,
        color_map: &ColorMapData,
        master_text_styles: PptxMasterTextStyles,
    ) -> Self {
        Self {
            layout: layout_xml
                .map(|xml| scan_layer_placeholders(xml, theme, color_map))
                .unwrap_or_default(),
            master: master_xml
                .map(|xml| scan_layer_placeholders(xml, theme, color_map))
                .unwrap_or_default(),
            master_text_styles,
            has_layers: layout_xml.is_some() && master_xml.is_some(),
        }
    }

    /// Look up the bullet pictures the layout or the master states.
    pub(super) fn resolve_bullet_pictures(
        &mut self,
        is_master: bool,
        images: &super::SlideImageMap,
    ) {
        let entries = if is_master {
            self.master_text_styles
                .title
                .resolve_bullet_pictures(images);
            self.master_text_styles.body.resolve_bullet_pictures(images);
            &mut self.master
        } else {
            &mut self.layout
        };
        for entry in entries {
            if let Some(defaults) = &mut entry.text_defaults {
                defaults.resolve_bullet_pictures(images);
            }
        }
    }

    /// Tell the pictures that fill the layout's or the master's placeholders
    /// from those of the slide, whose relationships have the same names.
    /// Returns what their names now start with, or `None` without any.
    pub(super) fn name_fill_pictures(&mut self, is_master: bool) -> Option<&'static str> {
        let (entries, layer) = if is_master {
            (&mut self.master, "master:")
        } else {
            (&mut self.layout, "layout:")
        };
        let mut has_pictures = false;
        for entry in entries {
            if entry.properties.contains("<a:blipFill") {
                entry.properties =
                    (entry.properties).replace("r:embed=\"", &format!("r:embed=\"{layer}"));
                has_pictures = true;
            }
        }
        has_pictures.then_some(layer)
    }

    /// Resolve the inherited text style defaults for a slide placeholder:
    /// the master `txStyles` bucket for the placeholder type, overlaid by the
    /// master placeholder's `<a:lstStyle>`, then the layout placeholder's.
    pub(super) fn text_defaults(
        &self,
        ph_type: Option<&str>,
        ph_idx: Option<&str>,
    ) -> PptxTextBodyStyleDefaults {
        // A placeholder stating neither type nor index has index 0, which is
        // the layout's title: PowerPoint then sets it as a title.
        let layout: Option<&LayerPlaceholder> = find_in_layer(&self.layout, ph_type, ph_idx);
        let ph_type: Option<&str> =
            ph_type.or_else(|| layout.and_then(|entry| entry.ph_type.as_deref()));
        let mut defaults: PptxTextBodyStyleDefaults = match normalized_master_type(ph_type) {
            "title" => self.master_text_styles.title.clone(),
            _ if ph_type == Some("subTitle") && self.master_text_styles.subtitle_is_title => {
                self.master_text_styles.title.clone()
            }
            "body" => self.master_text_styles.body.clone(),
            _ => self.master_text_styles.other.clone(),
        };
        // The master's placeholder is reached through the layout's, except by
        // a placeholder its layout no longer has.
        let master = (layout.is_some() || ph_idx == Some(ORPHAN_IDX))
            .then(|| find_in_master(&self.master, ph_type))
            .flatten();
        for overlay in [master, layout]
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.text_defaults.as_ref())
        {
            defaults.merge_from(overlay);
        }
        defaults
    }

    /// Resolve the `<a:bodyPr>` attributes a slide placeholder inherits:
    /// the master placeholder's, overlaid by the layout placeholder's. The
    /// slide's own `<a:bodyPr>` is applied on top of the result by the caller.
    pub(super) fn body_props(&self, ph_type: Option<&str>, ph_idx: Option<&str>) -> PptxBodyProps {
        let layout_entry: Option<&LayerPlaceholder> = find_in_layer(&self.layout, ph_type, ph_idx);
        // A layout placeholder that omits `<a:xfrm>` chains into the master
        // under its own type, so follow the same type for `<a:bodyPr>`.
        let master_type: Option<&str> = layout_entry
            .and_then(|entry| entry.ph_type.as_deref())
            .or(ph_type);
        let mut props: PptxBodyProps = find_in_master(&self.master, master_type)
            .map(|entry| entry.body_props)
            .unwrap_or_default();
        if let Some(entry) = layout_entry {
            props.overlay(&entry.body_props);
        }
        props
    }

    /// Resolve the effective geometry for a slide placeholder:
    /// layout match first, then master fallback.
    pub(super) fn lookup(
        &self,
        ph_type: Option<&str>,
        ph_idx: Option<&str>,
    ) -> Option<PlaceholderGeometry> {
        if let Some(entry) = find_in_layer(&self.layout, ph_type, ph_idx) {
            if let Some(geometry) = entry.geometry {
                return Some(geometry);
            }
            // The layout declares the placeholder but omits <a:xfrm>;
            // continue the chain into the master using the layout's own type.
            if let Some(geometry) =
                find_in_master(&self.master, entry.ph_type.as_deref()).and_then(|m| m.geometry)
            {
                return Some(geometry);
            }
        }
        find_in_master(&self.master, ph_type).and_then(|m| m.geometry)
    }

    /// The rectangle PowerPoint gives a slide's placeholder that states none:
    /// its layout's, else that of the master's behind it. One its layout does
    /// not hold, by index, has none: even one of its type or the master's is
    /// not asked. Only what PowerPoint itself cut off from its layout goes by
    /// the master alone.
    ///
    /// With `prints_all`, one that would be left out takes the place of the
    /// nearest of its type.
    pub(super) fn position(
        &self,
        ph_type: Option<&str>,
        ph_idx: Option<&str>,
        prints_all: bool,
    ) -> PlaceholderPosition {
        if !self.has_layers {
            // PowerPoint repairs such a file before it shows anything.
            return self
                .lookup(ph_type, ph_idx)
                .map_or(PlaceholderPosition::Unknown, PlaceholderPosition::At);
        }
        let of_master =
            |ph_type| find_in_master(&self.master, ph_type).and_then(|entry| entry.stated_position);
        let position = if ph_idx == Some(ORPHAN_IDX) {
            of_master(ph_type)
        } else {
            match_in_layer(&self.layout, ph_type, ph_idx, false).and_then(|entry| {
                entry
                    .stated_position
                    .or_else(|| of_master(entry.ph_type.as_deref()))
            })
        };
        position
            .or_else(|| prints_all.then(|| self.lookup(ph_type, ph_idx)).flatten())
            .map_or(PlaceholderPosition::Nowhere, PlaceholderPosition::At)
    }

    /// The solid fill a slide placeholder inherits, layout first, then master.
    pub(super) fn lookup_fill(
        &self,
        ph_type: Option<&str>,
        ph_idx: Option<&str>,
    ) -> Option<PlaceholderFill> {
        if let Some(entry) = find_in_layer(&self.layout, ph_type, ph_idx) {
            if let Some(fill) = entry.fill {
                return Some(fill);
            }
            if entry.explicit_no_fill {
                return None;
            }
            if let Some(master) = find_in_master(&self.master, entry.ph_type.as_deref()) {
                return master.fill.filter(|_| !master.explicit_no_fill);
            }
            return None;
        }
        find_in_master(&self.master, ph_type)
            .filter(|master| !master.explicit_no_fill)
            .and_then(|m| m.fill)
    }

    /// The `<p:spPr>` and `<p:style>` a slide placeholder inherits from,
    /// layout first, then master.
    pub(super) fn lookup_properties(
        &self,
        ph_type: Option<&str>,
        ph_idx: Option<&str>,
    ) -> impl Iterator<Item = &str> {
        let layout = find_in_layer(&self.layout, ph_type, ph_idx);
        let master_type = layout.map_or(ph_type, |entry| entry.ph_type.as_deref());
        let master = find_in_master(&self.master, master_type);
        layout
            .into_iter()
            .chain(master)
            .map(|entry| entry.properties.as_str())
    }

    /// The shape geometry a slide placeholder inherits, layout first, then
    /// master — the same chain as the fill it is painted with (issue #1029).
    pub(super) fn lookup_shape_geometry(
        &self,
        ph_type: Option<&str>,
        ph_idx: Option<&str>,
    ) -> Option<PlaceholderShapeGeometry<'_>> {
        if let Some(entry) = find_in_layer(&self.layout, ph_type, ph_idx) {
            if let Some(geometry) = PlaceholderShapeGeometry::of(entry) {
                return Some(geometry);
            }
            return find_in_master(&self.master, entry.ph_type.as_deref())
                .and_then(PlaceholderShapeGeometry::of);
        }
        find_in_master(&self.master, ph_type).and_then(PlaceholderShapeGeometry::of)
    }
}

/// The index PowerPoint gives a placeholder that lost its layout's.
const ORPHAN_IDX: &str = "4294967295";

/// `title` and `ctrTitle` are interchangeable for matching purposes.
fn is_title_family(ph_type: Option<&str>) -> bool {
    matches!(ph_type, Some("title") | Some("ctrTitle"))
}

/// Map any placeholder type onto the placeholder actually present on a
/// master: `title`, `dt`, `ftr`, `sldNum`, or `body` (all content types).
fn normalized_master_type(ph_type: Option<&str>) -> &'static str {
    match ph_type {
        Some("title") | Some("ctrTitle") => "title",
        Some("dt") => "dt",
        Some("ftr") => "ftr",
        Some("sldNum") => "sldNum",
        _ => "body",
    }
}

/// Match a slide placeholder against layout placeholders as
/// [`match_in_layer`] does, with a final fallback on the exact type.
fn find_in_layer<'a>(
    entries: &'a [LayerPlaceholder],
    ph_type: Option<&str>,
    ph_idx: Option<&str>,
) -> Option<&'a LayerPlaceholder> {
    match_in_layer(entries, ph_type, ph_idx, true).or_else(|| {
        ph_type?;
        entries
            .iter()
            .find(|entry| entry.ph_type.as_deref() == ph_type)
    })
}

/// Match a slide placeholder against layout placeholders as PowerPoint does:
/// title family by type, `dt`/`ftr`/`sldNum` by type, everything else by
/// `idx` (defaulting to "0"). Those in groups count only `with_groups`.
fn match_in_layer<'a>(
    entries: &'a [LayerPlaceholder],
    ph_type: Option<&str>,
    ph_idx: Option<&str>,
    with_groups: bool,
) -> Option<&'a LayerPlaceholder> {
    let entries = || {
        entries
            .iter()
            .filter(move |entry| with_groups || !entry.in_group)
    };
    if is_title_family(ph_type)
        && let Some(entry) = entries().find(|entry| is_title_family(entry.ph_type.as_deref()))
    {
        return Some(entry);
    }
    if matches!(ph_type, Some("dt") | Some("ftr") | Some("sldNum"))
        && let Some(entry) = entries().find(|entry| entry.ph_type.as_deref() == ph_type)
    {
        return Some(entry);
    }
    let idx: &str = ph_idx.unwrap_or("0");
    entries().find(|entry| entry.ph_idx.as_deref().unwrap_or("0") == idx)
}

/// Match against master placeholders by normalized type only: masters give
/// `dt`/`ftr`/`sldNum` placeholders idx values unrelated to layout/slide ones.
fn find_in_master<'a>(
    entries: &'a [LayerPlaceholder],
    ph_type: Option<&str>,
) -> Option<&'a LayerPlaceholder> {
    let wanted: &str = normalized_master_type(ph_type);
    entries
        .iter()
        .find(|entry| normalized_master_type(entry.ph_type.as_deref()) == wanted)
}

/// Collect every placeholder `<p:sp>`/`<p:pic>` in a layout/master layer
/// together with its explicit `<a:xfrm>` geometry and `<a:lstStyle>`, if any.
fn scan_layer_placeholders(
    xml: &str,
    theme: &ThemeData,
    color_map: &ColorMapData,
) -> Vec<LayerPlaceholder> {
    let mut reader: Reader<&[u8]> = Reader::from_str(xml);

    #[derive(Default)]
    struct Current {
        ph_type: Option<String>,
        ph_idx: Option<String>,
        has_ph: bool,
        x: Option<i64>,
        y: Option<i64>,
        cx: Option<i64>,
        cy: Option<i64>,
        rotation_deg: Option<f64>,
        in_sp_pr: bool,
        has_xfrm: bool,
        in_xfrm: bool,
        in_line: bool,
        in_solid_fill: bool,
        fill: Option<PlaceholderFill>,
        explicit_no_fill: bool,
        shape_geometry: Vec<crate::ir::Subpath>,
        painted_paths: Vec<super::custom_geometry::PaintedPath>,
        text_rect: Option<super::custom_geometry::GeometryTextRect>,
        prst_geom: Option<String>,
        adjustments: Vec<(String, f64)>,
        properties: String,
        properties_from: usize,
        text_defaults: Option<PptxTextBodyStyleDefaults>,
        body_props: PptxBodyProps,
        has_body_props: bool,
    }

    fn handle_simple_start(current: &mut Option<Current>, e: &BytesStart) {
        match e.local_name().as_ref() {
            b"sp" | b"pic" => {
                *current = Some(Current::default());
            }
            b"ph" => {
                if let Some(state) = current.as_mut() {
                    state.has_ph = true;
                    state.ph_type = get_attr_str(e, b"type");
                    state.ph_idx = get_attr_str(e, b"idx");
                }
            }
            b"spPr" => {
                if let Some(state) = current.as_mut() {
                    state.in_sp_pr = true;
                }
            }
            // Only the shape's own `<p:txBody>` states body properties; take
            // the first one so nothing nested can overwrite it.
            b"bodyPr" => {
                if let Some(state) = current.as_mut()
                    && !state.has_body_props
                {
                    state.body_props = parse_pptx_body_props(e);
                    state.has_body_props = true;
                }
            }
            b"xfrm" => {
                if let Some(state) = current.as_mut()
                    && state.in_sp_pr
                {
                    state.in_xfrm = true;
                    state.has_xfrm = true;
                    state.rotation_deg = get_attr_i64(e, b"rot").map(|rot| rot as f64 / 60_000.0);
                }
            }
            // A fill nested in `<a:ln>` paints the outline, not the shape.
            b"ln" => {
                if let Some(state) = current.as_mut()
                    && state.in_sp_pr
                {
                    state.in_line = true;
                }
            }
            b"solidFill" => {
                if let Some(state) = current.as_mut()
                    && state.in_sp_pr
                    && !state.in_line
                {
                    state.in_solid_fill = true;
                }
            }
            b"noFill" => {
                if let Some(state) = current.as_mut()
                    && state.in_sp_pr
                    && !state.in_line
                {
                    state.explicit_no_fill = true;
                }
            }
            b"prstGeom" => {
                if let Some(state) = current.as_mut()
                    && state.in_sp_pr
                {
                    state.prst_geom = get_attr_str(e, b"prst");
                }
            }
            b"gd" => {
                if let Some(state) = current.as_mut()
                    && state.in_sp_pr
                    && state.adjustments.len() < super::slides::MAX_ADJUSTMENTS
                {
                    state
                        .adjustments
                        .extend(super::slides::stated_adjustment(e));
                }
            }
            b"off" => {
                if let Some(state) = current.as_mut()
                    && state.in_xfrm
                {
                    state.x = get_attr_emu(e, b"x");
                    state.y = get_attr_emu(e, b"y");
                }
            }
            b"ext" => {
                if let Some(state) = current.as_mut()
                    && state.in_xfrm
                {
                    state.cx = get_attr_emu(e, b"cx");
                    state.cy = get_attr_emu(e, b"cy");
                }
            }
            _ => {}
        }
    }

    let mut entries: Vec<LayerPlaceholder> = Vec::new();
    let mut current: Option<Current> = None;
    let mut groups: usize = 0;

    loop {
        let position = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                groups += usize::from(e.local_name().as_ref() == b"grpSp");
                if matches!(e.local_name().as_ref(), b"spPr" | b"style")
                    && let Some(state) = current.as_mut()
                {
                    state.properties_from = position;
                }
                if e.local_name().as_ref() == b"lstStyle" && current.is_some() {
                    let defaults: PptxTextBodyStyleDefaults =
                        parse_pptx_list_style(&mut reader, theme, color_map);
                    if let Some(state) = current.as_mut() {
                        state.text_defaults = Some(defaults);
                    }
                } else if e.local_name().as_ref() == b"custGeom"
                    && current.as_ref().is_some_and(|state| state.in_sp_pr)
                {
                    let extent = super::geometry_guides::ShapeExtent::new(
                        current.as_ref().and_then(|state| state.cx).unwrap_or(0) as f64,
                        current.as_ref().and_then(|state| state.cy).unwrap_or(0) as f64,
                    );
                    let geometry = super::custom_geometry::parse_custom_geometry_with_text_rect(
                        &mut reader,
                        extent,
                    );
                    if let Some(state) = current.as_mut() {
                        state.shape_geometry = geometry.subpaths;
                        state.painted_paths = geometry.painted_paths;
                        state.text_rect = geometry.text_rect;
                    }
                } else if current
                    .as_ref()
                    .is_some_and(|state| state.in_solid_fill && state.fill.is_none())
                    && crate::parser::drawingml::is_color(e.local_name().as_ref())
                {
                    // A colour with children, e.g. `<a:schemeClr><a:alpha/></a:schemeClr>`.
                    let parsed = parse_color_from_start(&mut reader, e, theme, color_map);
                    if let Some(state) = current.as_mut()
                        && let Some(color) = parsed.color
                    {
                        state.fill = Some(PlaceholderFill {
                            color,
                            opacity: parsed.alpha,
                        });
                    }
                } else {
                    handle_simple_start(&mut current, e);
                }
            }
            Ok(Event::Empty(ref e)) => {
                if current
                    .as_ref()
                    .is_some_and(|state| state.in_solid_fill && state.fill.is_none())
                    && crate::parser::drawingml::is_color(e.local_name().as_ref())
                {
                    let parsed = parse_color_from_empty(e, theme, color_map);
                    if let Some(state) = current.as_mut()
                        && let Some(color) = parsed.color
                    {
                        state.fill = Some(PlaceholderFill {
                            color,
                            opacity: parsed.alpha,
                        });
                    }
                } else {
                    handle_simple_start(&mut current, e);
                }
            }
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"style" => {
                    if let Some(state) = current.as_mut() {
                        let to = reader.buffer_position() as usize;
                        state
                            .properties
                            .push_str(xml.get(state.properties_from..to).unwrap_or_default());
                    }
                }
                b"grpSp" => groups = groups.saturating_sub(1),
                b"sp" | b"pic" => {
                    if let Some(state) = current.take()
                        && state.has_ph
                    {
                        let geometry: Option<PlaceholderGeometry> =
                            match (state.x, state.y, state.cx, state.cy) {
                                (Some(x), Some(y), Some(cx), Some(cy)) => {
                                    Some(PlaceholderGeometry {
                                        x,
                                        y,
                                        cx,
                                        cy,
                                        rotation_deg: state.rotation_deg,
                                    })
                                }
                                _ => None,
                            };
                        let stated_position = state.has_xfrm.then(|| PlaceholderGeometry {
                            x: state.x.unwrap_or(0),
                            y: state.y.unwrap_or(0),
                            cx: state.cx.unwrap_or(0),
                            cy: state.cy.unwrap_or(0),
                            rotation_deg: state.rotation_deg,
                        });
                        entries.push(LayerPlaceholder {
                            stated_position,
                            in_group: groups > 0,
                            ph_type: state.ph_type,
                            ph_idx: state.ph_idx,
                            geometry,
                            text_defaults: state.text_defaults,
                            body_props: state.body_props,
                            fill: state.fill,
                            explicit_no_fill: state.explicit_no_fill,
                            shape_geometry: state.shape_geometry,
                            painted_paths: state.painted_paths,
                            text_rect: state.text_rect,
                            prst_geom: state.prst_geom,
                            adjustments: state.adjustments,
                            properties: state.properties,
                        });
                    }
                }
                b"spPr" => {
                    if let Some(state) = current.as_mut() {
                        state.in_sp_pr = false;
                        let to = reader.buffer_position() as usize;
                        state
                            .properties
                            .push_str(xml.get(state.properties_from..to).unwrap_or_default());
                    }
                }
                b"xfrm" => {
                    if let Some(state) = current.as_mut() {
                        state.in_xfrm = false;
                    }
                }
                b"ln" => {
                    if let Some(state) = current.as_mut() {
                        state.in_line = false;
                    }
                }
                b"solidFill" => {
                    if let Some(state) = current.as_mut() {
                        state.in_solid_fill = false;
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    entries
}
