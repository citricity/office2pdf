//! What a slide's chart takes from outside its own part: the theme it states
//! for itself, and the paints, outlines and shadows its `c:style` picks from
//! that theme.

use std::collections::HashMap;
use std::io::{Read, Seek};
use std::sync::Arc;

use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

use super::package::{
    parse_relationships_xml, read_zip_entry, rels_path_for, resolve_relative_path,
};
use super::theme::{
    ColorMapData, ThemeData, parse_color_map_attrs, parse_theme_xml, resolve_effect_ref,
    resolve_fill_ref, resolve_scheme_color, resolve_theme_line_color,
};
use crate::ir::{
    Chart, ChartAreaFill, ChartAreaGradient, ChartAreaOutline, ChartGrouping, ChartLine,
    ChartMarkLook, ChartStyleLook, ChartType, ChartValueAxisRole, Color, GradientFill, Shadow,
};
use crate::parser::drawingml::SchemeColors;

/// The weight of an automatic series line in weights of the theme's first
/// line: in the chart styles that shade their marks, and in the others.
const SHADED_STYLE_LINE_WEIGHTS: f64 = 5.0;
const PLAIN_STYLE_LINE_WEIGHTS: f64 = 3.0;

/// The weight of the first line of Office's own themes, in points.
const THEME_LINE_PT: f64 = 0.75;

/// The theme and colour map of the chart at `chart_path`: the slide's, with
/// what the chart's own theme part (`themeOverride`) and `c:clrMapOvr` put in
/// their place.
pub(super) fn chart_theme<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    chart_path: &str,
    chart_xml: &str,
    slide_theme: &ThemeData,
    slide_map: &ColorMapData,
) -> (ThemeData, ColorMapData) {
    let mut theme: ThemeData = slide_theme.clone();
    let own: Option<ThemeData> = read_zip_entry(archive, &rels_path_for(chart_path))
        .ok()
        .and_then(|rels| {
            let target: String = parse_relationships_xml(&rels)
                .into_values()
                .find(|rel| {
                    rel.rel_type
                        .as_deref()
                        .is_some_and(|kind| kind.ends_with("/themeOverride"))
                })?
                .target;
            let part: String = match target.strip_prefix('/') {
                Some(absolute) => absolute.to_string(),
                None => {
                    let directory: &str = chart_path.rsplit_once('/').map_or("", |(dir, _)| dir);
                    resolve_relative_path(directory, &target)
                }
            };
            read_zip_entry(archive, &part).ok()
        })
        .and_then(|xml| parse_theme_xml_override(&xml));
    if let Some(own) = own {
        theme.colors.extend(own.colors);
        theme.major_font = own.major_font.or(theme.major_font);
        theme.minor_font = own.minor_font.or(theme.minor_font);
        if !own.fill_styles.is_empty() {
            theme.fill_styles = own.fill_styles;
        }
        if !own.effect_styles.is_empty() {
            theme.effect_styles = own.effect_styles;
        }
        if !own.line_styles.is_empty() {
            theme.line_styles = own.line_styles;
            theme.line_style_paints = own.line_style_paints;
        }
    }
    let map: ColorMapData = own_color_map(chart_xml).unwrap_or_else(|| slide_map.clone());
    (theme, map)
}

/// The parts of a theme a `themeOverride` part states, directly inside it.
fn parse_theme_xml_override(xml: &str) -> Option<ThemeData> {
    let root: usize = xml.find("themeOverride")?;
    let from: usize = root + xml.get(root..)?.find('>')? + 1;
    let to: usize = xml.rfind("</")?;
    let parts: &str = xml.get(from..to)?;
    Some(parse_theme_xml(&format!(
        "<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
         <a:themeElements>{parts}</a:themeElements></a:theme>"
    )))
}

/// `<c:clrMapOvr bg1="…" tx1="…" …/>`, a direct child of the chart space.
fn own_color_map(chart_xml: &str) -> Option<ColorMapData> {
    let mut reader = Reader::from_str(chart_xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e) | Event::Empty(ref e))
                if e.local_name().as_ref() == b"clrMapOvr" =>
            {
                return Some(parse_color_map_attrs(e));
            }
            // It precedes the chart itself.
            Ok(Event::Start(ref e)) if e.local_name().as_ref() == b"chart" => return None,
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// Give a title the file says nothing of, a lone series' name, the look the
/// chart's style part has for titles, save what the chart's own text states.
pub(super) fn apply_style_title(chart: &mut Chart, style: &str, scheme: &SchemeColors<'_>) {
    if chart.title.is_some() || chart.has_automatic_title || chart.auto_title_deleted {
        return;
    }
    let Some(mut look) = crate::parser::chart::style_title_look(style, scheme) else {
        return;
    };
    if chart.text_style.size_pt.is_some() {
        look.size_pt = None;
    }
    look.bold = chart.text_style.bold.or(look.bold);
    if chart.text_style.color.is_some() {
        (look.color, look.alpha) = (None, None);
    }
    chart.title_text_style = look;
}

/// Give every series what the chart's style (`c:style`) draws an automatic
/// mark with. Each automatic colour of the chart stands for `phClr` in the
/// theme's first line style, and in styles 17 to 32 in its third fill style
/// as well, with a shadow from its effect styles.
pub(super) fn apply_style_look(
    chart: &mut Chart,
    chart_xml: &str,
    written_before_2010: bool,
    theme: &ThemeData,
    map: &ColorMapData,
) {
    let theme_line_pt: f64 = theme
        .line_styles
        .first()
        .map(|line| line.width_emu as f64 / 12_700.0)
        .filter(|width| *width > 0.0)
        .unwrap_or(THEME_LINE_PT);
    let style: i64 = chart.axis_details.chart_style.unwrap_or(2) % 100;
    let shaded: bool = (17..=32).contains(&style) || style > 40;
    let effect: i64 = match style {
        17..=24 => 2,
        25..=32 | 41..=48 => 3,
        _ => 0,
    };
    let text: Color = resolve_scheme_color(theme, map, "tx1").unwrap_or(Color::new(0, 0, 0));
    let light: Color = resolve_scheme_color(theme, map, "bg1").unwrap_or(Color::new(255, 255, 255));
    let shade_of = |color: Color| tint(color, Color::new(0, 0, 0), 0.5);
    // Every eighth style, from the first, takes greys for the accents.
    if style.rem_euclid(8) == 1 {
        chart.theme_accent_colors = [0.8805, 0.5492, 0.7805, 0.985, 0.30, 0.60]
            .map(|keep| tint(text, Color::new(255, 255, 255), keep))
            .to_vec();
    }
    color_series_by_index(chart, chart_xml, style);
    let palette: Vec<Color> = crate::render::typst_gen::automatic_chart_palette(chart);
    let marks: Arc<[ChartMarkLook]> = palette
        .into_iter()
        .map(|color| ChartMarkLook {
            color,
            line: resolve_theme_line_color(
                1,
                if (33..=40).contains(&style) {
                    shade_of(color)
                } else {
                    color
                },
                theme,
                map,
            )
            .unwrap_or(color),
            fill: shaded
                .then(|| resolve_fill_ref(3, Some(color), theme, map))
                .flatten()
                .and_then(|(_, gradient)| end_stops(&gradient?)),
        })
        .collect();
    let look: Arc<ChartStyleLook> = Arc::new(ChartStyleLook {
        marks,
        shadow: resolve_effect_ref(effect, None, theme, map),
        line_pt: Some(
            theme_line_pt
                * if shaded {
                    SHADED_STYLE_LINE_WEIGHTS
                } else {
                    PLAIN_STYLE_LINE_WEIGHTS
                },
        ),
    });
    // A scatter family laid over the chart is kept apart from its series.
    let (apart_at, apart): (usize, usize) = (chart.axis_details.xy_group.as_ref())
        .map_or((usize::MAX, 0), |group| (group.at, group.series.len()));
    let own_shadows: HashMap<usize, Option<Shadow>> =
        own_shadows(chart_xml, chart.series.len() + apart, theme, map);
    for (series_index, series) in chart.series.iter_mut().enumerate() {
        let place: usize = series_index + if series_index < apart_at { 0 } else { apart };
        series.style_look = Some(match own_shadows.get(&place) {
            Some(own) => Arc::new(ChartStyleLook {
                shadow: own.clone(),
                marks: look.marks.clone(),
                line_pt: look.line_pt,
            }),
            None => look.clone(),
        });
        if shaded {
            // Only plain automatic fills turn white below the axis.
            series.invert_if_negative.get_or_insert(false);
        }
    }
    // A file of a later version that names its style for old versions alone,
    // or none at all, draws its lines in the plain text colour.
    let plain: bool =
        !written_before_2010 && !chart_xml.contains("c14:style ") && (1..=32).contains(&style);
    let line_of = |share: f64| -> Color {
        if plain {
            return text;
        }
        let tinted: Color = tint(text, Color::new(255, 255, 255), share);
        resolve_theme_line_color(1, tinted, theme, map).unwrap_or(tinted)
    };
    let lines = ChromeLines {
        width_pt: theme_line_pt,
        major: line_of(0.75),
        minor: line_of(0.5),
        text,
    };
    apply_style_chrome(chart, style, &lines, light);
    // On a dark slide the text is light; black needs no saying.
    if text != Color::new(0, 0, 0) {
        chart.text_style.color.get_or_insert(text);
    }
    apply_theme_line_width(chart, theme_line_pt);
}

/// The shadow each of the chart's `count` series states for its marks, by its
/// place in the file. One that states a list of effects without a shadow has
/// none, whatever the chart's style gives the others.
fn own_shadows(
    chart_xml: &str,
    count: usize,
    theme: &ThemeData,
    map: &ColorMapData,
) -> HashMap<usize, Option<Shadow>> {
    let mut found: HashMap<usize, Option<Shadow>> = HashMap::new();
    if !chart_xml.contains("effectLst") {
        return found;
    }
    let mut reader = Reader::from_str(chart_xml);
    let mut seen: usize = 0;
    // How deep the reader stands in a series, and whether in its own shape
    // properties.
    let mut depth: usize = 0;
    let mut in_shape: bool = false;
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(ref e) => match (depth, e.local_name().as_ref()) {
                (0, b"ser") => {
                    seen += 1;
                    depth = 1;
                }
                (0, _) => {}
                (2, b"effectLst") if in_shape => {
                    // Reads the list's end too.
                    let effects = super::effects::read_effects(&mut reader, theme, map);
                    found.insert(seen - 1, effects.unposed_shadow());
                }
                (_, name) => {
                    in_shape = in_shape || (depth == 1 && name == b"spPr");
                    depth += 1;
                }
            },
            Event::Empty(ref e)
                if in_shape && depth == 2 && e.local_name().as_ref() == b"effectLst" =>
            {
                found.insert(seen - 1, None);
            }
            Event::End(_) if depth > 0 => {
                depth -= 1;
                in_shape = in_shape && depth > 1;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if seen != count {
        found.clear();
    }
    found
}

/// The automatic lines of a chart style.
struct ChromeLines {
    width_pt: f64,
    /// Of the axes and the major gridlines.
    major: Color,
    /// Of the minor gridlines.
    minor: Color,
    text: Color,
}

/// Give every line of the chart that states no width of its own the width of
/// the theme's first line.
fn apply_theme_line_width(chart: &mut Chart, theme_line_pt: f64) {
    if (theme_line_pt - THEME_LINE_PT).abs() < 0.01 {
        return;
    }
    let details = &mut chart.axis_details;
    let of_series = chart.series.iter_mut().flat_map(|series| {
        std::iter::once(&mut series.marker_style.line)
            .chain(series.trendlines.iter_mut().map(|trend| &mut trend.line))
            .chain(series.error_bars.iter_mut().map(|bars| &mut bars.line))
    });
    for line in [
        &mut chart.category_axis_line,
        &mut chart.value_axis_line,
        &mut chart.major_gridline_line,
    ]
    .into_iter()
    .chain(details.category_gridline.as_mut())
    .chain(details.value_gridline.as_mut())
    .chain(details.pose.category_minor_gridline.as_mut())
    .chain(details.pose.value_minor_gridline.as_mut())
    .chain(details.joins.iter_mut().flat_map(|group| {
        [&mut group.high_low_lines, &mut group.drop_lines]
            .into_iter()
            .flatten()
    }))
    .chain(details.stack_lines.as_mut())
    .chain(chart.data_table.as_mut().map(|table| &mut table.line))
    .chain(of_series)
    {
        match line {
            ChartLine::Automatic => {
                *line = ChartLine::Explicit {
                    width_pt: Some(theme_line_pt),
                    color: None,
                    alpha: None,
                }
            }
            ChartLine::Explicit { width_pt, .. } => {
                width_pt.get_or_insert(theme_line_pt);
            }
            ChartLine::Suppressed => {}
        }
    }
}

/// An automatic colour goes by the series' `c:idx`, not by its place in the
/// file: where the two differ, put the accents in the series' order.
fn color_series_by_index(chart: &mut Chart, chart_xml: &str, style: i64) {
    let accents: usize = chart.theme_accent_colors.len();
    // Styles 3 to 8, 11 to 16 and so on take one accent alone.
    if accents == 0 || chart.vary_colors || !(1..=2).contains(&style.rem_euclid(8)) {
        return;
    }
    let indices: Vec<usize> = chart_xml
        .split("<c:ser>")
        .skip(1)
        .filter_map(|series| {
            let index: &str = series.trim_start().strip_prefix("<c:idx val=\"")?;
            index.split('"').next()?.parse().ok()
        })
        .collect();
    if indices.len() != chart.series.len()
        || indices.iter().enumerate().all(|(at, index)| at == *index)
        || indices.iter().any(|index| *index >= accents)
    {
        return;
    }
    chart.theme_accent_colors = indices
        .iter()
        .map(|index| chart.theme_accent_colors[*index])
        .collect();
}

/// What a chart style draws round the marks: the lines of the axes and the
/// grid and, from style 33 on, the plot area, the frame and the text.
fn apply_style_chrome(chart: &mut Chart, style: i64, lines: &ChromeLines, light: Color) {
    let white = Color::new(255, 255, 255);
    let (line, text): (Color, Color) = (lines.major, lines.text);
    if style <= 40 {
        let details = &mut chart.axis_details;
        for (part, line) in [
            &mut chart.category_axis_line,
            &mut chart.value_axis_line,
            &mut chart.major_gridline_line,
        ]
        .into_iter()
        .chain(details.value_gridline.as_mut())
        .chain(details.category_gridline.as_mut())
        .chain(chart.data_table.as_mut().map(|table| &mut table.line))
        .map(|part| (part, lines.major))
        .chain(
            details
                .pose
                .category_minor_gridline
                .as_mut()
                .into_iter()
                .chain(details.pose.value_minor_gridline.as_mut())
                .map(|part| (part, lines.minor)),
        )
        // What joins the points is as dark as the text.
        .chain(
            (details.joins.iter_mut())
                .flat_map(|group| [&mut group.high_low_lines, &mut group.drop_lines])
                .chain([&mut details.stack_lines])
                .flatten()
                .map(|part| (part, lines.text)),
        ) {
            if *part == ChartLine::Automatic {
                *part = ChartLine::Explicit {
                    width_pt: None,
                    color: Some(line),
                    alpha: None,
                };
            }
        }
    }
    if style < 33 {
        return;
    }
    let dark: bool = style > 40;
    if chart.axis_details.plot_area_fill == ChartAreaFill::Unspecified {
        let base: Color = match style {
            35..=40 => usize::try_from(style - 35)
                .ok()
                .and_then(|at| chart.theme_accent_colors.get(at).copied())
                .unwrap_or(text),
            _ => text,
        };
        chart.axis_details.plot_area_fill = ChartAreaFill::Solid(if dark {
            tint(text, white, 0.95)
        } else {
            tint(base, white, 0.2)
        });
    }
    if dark {
        if chart.chart_area_fill == ChartAreaFill::Unspecified {
            chart.chart_area_fill = ChartAreaFill::Solid(text);
        }
        chart.text_style.color.get_or_insert(light);
    } else if chart.chart_area_outline == ChartAreaOutline::Default {
        chart.chart_area_outline = ChartAreaOutline::Explicit {
            width_pt: Some(lines.width_pt),
            color: Some(line),
        };
    }
}

/// `color` with `keep` of its own light and the rest `other`'s.
fn tint(color: Color, other: Color, keep: f64) -> Color {
    let linear = |value: u8| -> f64 {
        let share: f64 = f64::from(value) / 255.0;
        if share <= 0.04045 {
            share / 12.92
        } else {
            ((share + 0.055) / 1.055).powf(2.4)
        }
    };
    let mix = |own: u8, other: u8| -> u8 {
        let light: f64 = linear(own) * keep + linear(other) * (1.0 - keep);
        let encoded: f64 = if light <= 0.003_130_8 {
            light * 12.92
        } else {
            1.055 * light.powf(1.0 / 2.4) - 0.055
        };
        (encoded * 255.0).round().clamp(0.0, 255.0) as u8
    };
    Color::new(
        mix(color.r, other.r),
        mix(color.g, other.g),
        mix(color.b, other.b),
    )
}

/// A theme gradient as a chart paint keeps it: its two ends, the first and
/// the last stop that differ in more than a trace.
fn end_stops(gradient: &GradientFill) -> Option<ChartAreaGradient> {
    let (first, last) = (gradient.stops.first()?, gradient.stops.last()?);
    let near = |a: Color, b: Color| {
        a.r.abs_diff(b.r)
            .max(a.g.abs_diff(b.g))
            .max(a.b.abs_diff(b.b))
            <= 4
    };
    let settled: f64 = gradient
        .stops
        .iter()
        .find(|stop| near(stop.color, last.color))
        .map_or(last.position, |stop| stop.position);
    Some(ChartAreaGradient {
        start: first.color,
        end: last.color,
        path: None,
        focus: (0.5, 0.5),
        angle_deg: gradient.angle,
        stop_positions: (first.position, settled),
        stop_opacities: (1.0, 1.0),
        middle: Default::default(),
    })
}

/// The `a:blipFill` of the chart space's own `c:spPr`, which stretches a picture
/// over the chart area or repeats it there.
pub(super) fn chart_area_picture(chart_xml: &str) -> Option<String> {
    let mut reader = Reader::from_str(chart_xml);
    let mut path: Vec<Vec<u8>> = Vec::new();
    let mut picture: Option<String> = None;
    loop {
        let event = reader.read_event();
        match &event {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let name: Vec<u8> = e.local_name().as_ref().to_vec();
                if path.len() >= 3 && path[1] == b"spPr" && path[2] == b"blipFill" {
                    match name.as_slice() {
                        b"blip" => {
                            picture = crate::parser::xml_util::get_attr_str(e, b"r:embed");
                        }
                        b"stretch" => {
                            let stretch = "<a:stretch><a:fillRect/></a:stretch>";
                            return picture.map(|rid| picture_fill(&rid, stretch));
                        }
                        b"tile" => {
                            let written = String::from_utf8_lossy(e.attributes_raw());
                            let tile: String = format!("<a:tile{written}/>");
                            return picture.map(|rid| picture_fill(&rid, &tile));
                        }
                        _ => {}
                    }
                }
                if matches!(event, Ok(Event::Start(_))) {
                    path.push(name);
                }
            }
            Ok(Event::End(_)) => {
                path.pop();
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

fn picture_fill(rid: &str, placement: &str) -> String {
    let rid: String = rid
        .chars()
        .filter(|letter| !matches!(letter, '"' | '<' | '&'))
        .collect();
    format!(r#"<a:blipFill><a:blip r:embed="{rid}"/>{placement}</a:blipFill>"#)
}

/// Whether the chart may hold Hebrew, Arabic or their like. The shaper returns
/// the glyphs of such text out of order when its kerning is switched off, and
/// panics over it in a debug build. A character reference is not looked up
/// but counts as one.
fn may_run_right_to_left(chart_xml: &str) -> bool {
    chart_xml.contains("&#")
        || chart_xml.chars().any(|character| {
            matches!(
                u32::from(character),
                0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFC | 0x1_0800..=0x1_0FFF | 0x1_E800..=0x1_EFFF
            )
        })
}

/// Whether the chart's title and its legend, where it has them, state
/// `c:overlay`.
fn overlays_stated(chart_xml: &str) -> (bool, bool) {
    let mut reader = Reader::from_str(chart_xml);
    let mut path: Vec<Vec<u8>> = Vec::new();
    // Neither stands unless the chart has it.
    let mut stated: [bool; 2] = [true, true];
    let part_of = |name: &[u8]| match name {
        b"title" => Some(0),
        b"legend" => Some(1),
        _ => None,
    };
    let in_chart = |path: &[Vec<u8>]| path.len() == 2 && path[1] == b"chart";
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let name: Vec<u8> = e.local_name().as_ref().to_vec();
                if let (true, Some(part)) = (in_chart(&path), part_of(&name)) {
                    stated[part] = false;
                } else if name == b"overlay" && path.len() == 3 {
                    part_of(&path[2]).inspect(|part| stated[*part] = true);
                }
                path.push(name);
            }
            Ok(Event::Empty(ref e)) => {
                let name = e.local_name();
                if let (true, Some(part)) = (in_chart(&path), part_of(name.as_ref())) {
                    stated[part] = false;
                } else if name.as_ref() == b"overlay" && path.len() == 3 {
                    part_of(&path[2]).inspect(|part| stated[*part] = true);
                }
            }
            Ok(Event::End(_)) => {
                path.pop();
            }
            Ok(Event::Eof) | Err(_) => return (stated[0], stated[1]),
            _ => {}
        }
    }
}

/// How many levels and categories a multi-level cache is read to.
const MAX_LEVELS: usize = 16;
const MAX_CATEGORIES: usize = 100_000;

/// Stand the bars of a group on one another as its own grouping says, where it
/// is another than the chart's: columns side by side on one axis and stacked
/// on the other.
fn stack_bar_groups(chart: &mut Chart) {
    let whole: f64 = if chart.grouping == ChartGrouping::PercentStacked {
        100.0
    } else {
        1.0
    };
    for group in chart.axis_details.bar_groups.clone() {
        let Some(series) = chart.series.get_mut(group.series) else {
            continue;
        };
        if group.grouping == chart.grouping {
            continue;
        }
        let points: usize = (series.iter().map(|entry| entry.values.len()).max()).unwrap_or(0);
        // How high the positive and how deep the negative values stand.
        let mut sums: Vec<(f64, f64)> = vec![(0.0, 0.0); points];
        let shares: bool = group.grouping == ChartGrouping::PercentStacked;
        let units: Vec<f64> = (0..points)
            .map(|index| {
                let total: f64 = (series.iter())
                    .filter_map(|entry| entry.value_at_point(index))
                    .map(f64::abs)
                    .sum();
                match shares {
                    true if total > 0.0 => whole / total,
                    true => 0.0,
                    false => whole,
                }
            })
            .collect();
        for entry in series {
            let mut drawn = crate::ir::ChartDrawnValues {
                values: vec![f64::NAN; entry.values.len()],
                units: units[..entry.values.len()].to_vec(),
                shares,
                bases: Vec::new(),
            };
            if group.grouping == ChartGrouping::Clustered {
                for (index, height) in drawn.values.iter_mut().enumerate() {
                    *height = entry.value_at_point(index).unwrap_or(f64::NAN) * whole;
                }
            } else {
                drawn.bases = vec![0.0; entry.values.len()];
                for (index, height) in drawn.values.iter_mut().enumerate() {
                    let Some(value) = entry.value_at_point(index) else {
                        continue;
                    };
                    let (above, below) = &mut sums[index];
                    let sum: &mut f64 = if value < 0.0 { below } else { above };
                    drawn.bases[index] = *sum * units[index];
                    *sum += value;
                    *height = *sum * units[index];
                }
            }
            entry.drawn = Some(drawn);
        }
    }
}

/// What the chart part says that the shared chart model leaves out: the
/// levels of a multi-level category axis, and whether a radar is filled.
pub(super) fn apply_slide_details(chart: &mut Chart, chart_xml: &str, absent_is_true: bool) {
    chart.axis_details.on_slide = true;
    // PowerPoint kerns the titles alone, whatever the chart's text states.
    chart.axis_details.unkerned = !may_run_right_to_left(chart_xml);
    let (title, legend) = overlays_stated(chart_xml);
    if absent_is_true {
        chart.axis_details.title_overlay |= !title;
        chart.axis_details.legend_overlay |= !legend;
        // Nor is a lone series' name printed over a chart that says nothing
        // of a title.
        chart.auto_title_deleted |=
            !chart.has_automatic_title && !chart_xml.contains("autoTitleDeleted");
    }
    if title_names_nothing(chart_xml) {
        chart.auto_title_deleted = true;
    }
    if let Some(axis) = &chart.secondary_value_axis
        && axis.deleted != chart.value_axis_deleted
        && chart.grouping != ChartGrouping::PercentStacked
        && (chart.series.iter())
            .filter(|series| series.value_axis == ChartValueAxisRole::Secondary)
            .all(|series| {
                matches!(
                    chart.plot_type_of(series),
                    ChartType::Line | ChartType::Area
                ) && (chart.grouping == ChartGrouping::Clustered
                    || series.drawn.is_some()
                    || *chart.plot_type_of(series) != chart.chart_type)
            })
    {
        // PowerPoint reads what a deleted axis had against the one left. Bars
        // stay a group of their own, which the layout sees to. The title of
        // the deleted one still prints, on its own side.
        chart.axis_details.secondary_value_title_alone = true;
        if let Some(left) = chart.secondary_value_axis.take()
            && !left.deleted
        {
            chart.value_axis_deleted = false;
            chart.value_axis_number_format = left.number_format;
            chart.value_axis_major_unit = left.major_unit;
            chart.value_axis_min = left.min;
            chart.value_axis_max = left.max;
            chart.value_axis_major_tick_mark = left.major_tick_mark;
            chart.value_axis_line = left.line;
            chart.value_axis_text_font_family = left.text_font_family;
            chart.value_axis_text_style = left.text_style;
            let details = &mut chart.axis_details;
            details.value_labels_hidden = details.secondary_value_labels_hidden;
            details.value_unit = details.secondary_value_unit.take();
            std::mem::swap(
                &mut details.stated_value_title,
                &mut details.secondary_value_title,
            );
            std::mem::swap(
                &mut details.value_title_turn,
                &mut details.secondary_value_title_turn,
            );
            std::mem::swap(
                &mut details.typefaces.value_title,
                &mut details.typefaces.secondary_value_title,
            );
            let marks = std::mem::take(&mut details.secondary_value_marks);
            details.value_labels_at_edge = marks.labels_at_edge;
            // The gridlines of a deleted axis stay as well.
            details.value_gridline = marks.gridline.or(details.value_gridline);
            details.pose.value_labels_high = marks.labels_high;
            details.pose.value_minor_gridline =
                (marks.minor_gridline).or(details.pose.value_minor_gridline);
            details.pose.value_minor_tick_mark = marks.minor_tick_mark;
            details.pose.value_minor_unit = marks.minor_unit;
            details.pose.value_reversed = details.pose.secondary_value_reversed;
            details.pose.value_crossing = match left.side {
                crate::ir::ValueAxisSide::Left => crate::ir::ChartAxisCrossing::Minimum,
                _ => crate::ir::ChartAxisCrossing::Maximum,
            };
            std::mem::swap(
                &mut chart.axis_title_styles.value,
                &mut details.secondary_value_title_style,
            );
            chart.major_gridline_line = (details.value_gridline)
                .or(details.category_gridline)
                .unwrap_or(ChartLine::Suppressed);
            chart.value_axis_title = details.stated_value_title.clone();
        }
        for series in &mut chart.series {
            series.value_axis = ChartValueAxisRole::Primary;
        }
    }
    stack_bar_groups(chart);
    chart.axis_details.radar_filled = chart_xml.contains("radarStyle val=\"filled\"");
    let Some((count, mut levels)) = category_levels(chart_xml) else {
        return;
    };
    let inner: Vec<(usize, String)> = levels.remove(0);
    let mut categories: Vec<String> = vec![String::new(); count];
    for (index, name) in inner {
        categories[index] = name;
    }
    let grouped: bool = chart_xml.contains("noMultiLvlLbl val=\"0\"");
    if !grouped {
        // Without levels each label lists its groups under its own name.
        for (index, name) in levels.drain(..).flatten() {
            let label: &mut String = &mut categories[index];
            if !label.is_empty() {
                label.push(' ');
            }
            label.push_str(&name);
        }
    }
    chart.categories = categories;
    chart.axis_details.category_levels = levels;
}

/// Whether the chart's title states a text that is empty, or takes the name of
/// a lone series whose own is. Excel falls back on a placeholder there; a
/// slide shows no title.
fn title_names_nothing(chart_xml: &str) -> bool {
    /// The text of the elements `tag` names in `xml`.
    fn text_in(xml: &str, tag: &str) -> bool {
        xml.split(tag)
            .skip(1)
            .filter_map(|rest| rest.split_once('>')?.1.split_once('<'))
            .any(|(text, _)| !text.trim().is_empty())
    }
    let element = |name: &str, xml: &str| -> Option<String> {
        let (_, rest) = xml.split_once(&format!("<{name}>"))?;
        Some(rest.split_once(&format!("</{name}>"))?.0.to_string())
    };
    let before_plot: &str = chart_xml
        .split_once("<c:plotArea>")
        .map_or("", |(before, _)| before);
    let Some(title) = element("c:title", before_plot) else {
        return false;
    };
    let named = |tx: &str| text_in(tx, "<a:t") || text_in(tx, "<c:v");
    if let Some(tx) = element("c:tx", &title) {
        return !named(&tx);
    }
    chart_xml.matches("<c:ser>").count() == 1
        && element("c:ser", chart_xml)
            .and_then(|series| {
                let head: &str = series
                    .split_once("<c:val>")
                    .map_or(&*series, |(head, _)| head);
                element("c:tx", head)
            })
            .is_some_and(|tx| !named(&tx))
}

/// The first multi-level category cache: how many categories it has, and the
/// levels' names, innermost first.
#[allow(clippy::type_complexity)]
fn category_levels(chart_xml: &str) -> Option<(usize, Vec<Vec<(usize, String)>>)> {
    let start: usize = chart_xml.find("multiLvlStrCache>")?;
    let mut reader = Reader::from_str(chart_xml.get(start + "multiLvlStrCache>".len()..)?);
    let mut stated: usize = 0;
    let mut levels: Vec<Vec<(usize, String)>> = Vec::new();
    let mut index: usize = 0;
    let mut text: Option<String> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e) | Event::Empty(ref e)) => match e.local_name().as_ref() {
                b"ptCount" => stated = number(e, b"val"),
                b"lvl" if levels.len() < MAX_LEVELS => levels.push(Vec::new()),
                b"lvl" => break,
                b"pt" => index = number(e, b"idx"),
                b"v" => text = Some(String::new()),
                _ => {}
            },
            Ok(Event::Text(ref t)) => {
                if let (Some(text), Ok(part)) = (
                    &mut text,
                    t.xml_content(crate::parser::xml_util::OOXML_XML_VERSION),
                ) {
                    text.push_str(&part);
                }
            }
            Ok(Event::GeneralRef(ref reference)) => {
                if let (Some(text), Some(part)) = (
                    &mut text,
                    crate::parser::xml_util::decode_general_ref(reference),
                ) {
                    text.push_str(&part);
                }
            }
            Ok(Event::End(ref e)) => match e.local_name().as_ref() {
                b"v" => {
                    if let (Some(name), Some(level)) = (text.take(), levels.last_mut())
                        && index < MAX_CATEGORIES
                        && level.last().is_none_or(|(before, _)| *before < index)
                    {
                        level.push((index, name));
                    }
                }
                b"multiLvlStrCache" => break,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let used: usize = levels
        .iter()
        .flat_map(|level| level.last())
        .map(|(index, _)| index + 1)
        .max()?;
    Some((stated.min(MAX_CATEGORIES).max(used), levels))
}

fn number(e: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> usize {
    crate::parser::xml_util::get_attr_str(e, name)
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0)
}
