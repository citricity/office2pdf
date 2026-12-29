//! Charts on slides, from the deck to the drawn page.

use super::*;
use crate::ir::ChartHost;

const NS: &str = r#"xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn colors(accent1: &str) -> String {
    let slots: String = [
        ("dk1", "000000"),
        ("lt1", "FFFFFF"),
        ("dk2", "1F497D"),
        ("lt2", "EEECE1"),
        ("accent1", accent1),
        ("accent2", "C0504D"),
        ("accent3", "9BBB59"),
        ("accent4", "8064A2"),
        ("accent5", "4BACC6"),
        ("accent6", "F79646"),
    ]
    .iter()
    .map(|(slot, color)| format!(r#"<a:{slot}><a:srgbClr val="{color}"/></a:{slot}>"#))
    .collect();
    format!(r#"<a:clrScheme name="c">{slots}</a:clrScheme>"#)
}

/// A theme whose third fill style runs from the plain colour to black, its
/// first line style halves the colour, and its effects are shadows.
fn theme() -> String {
    let plain = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    let shaded = r#"<a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs><a:gs pos="100000"><a:srgbClr val="000000"/></a:gs></a:gsLst><a:lin ang="16200000" scaled="0"/></a:gradFill>"#;
    let shadow = r#"<a:effectStyle><a:effectLst><a:outerShdw blurRad="40000" dist="23000" dir="5400000"><a:srgbClr val="000000"><a:alpha val="35000"/></a:srgbClr></a:outerShdw></a:effectLst></a:effectStyle>"#;
    format!(
        r#"<a:theme {NS} name="t"><a:themeElements>{}<a:fontScheme name="f"><a:majorFont><a:latin typeface="Arial"/></a:majorFont><a:minorFont><a:latin typeface="Arial"/></a:minorFont></a:fontScheme><a:fmtScheme name="s"><a:fillStyleLst>{plain}{plain}{shaded}</a:fillStyleLst><a:lnStyleLst><a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"><a:lumMod val="50000"/></a:schemeClr></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst>{shadow}{shadow}{shadow}</a:effectStyleLst><a:bgFillStyleLst>{plain}{plain}{shaded}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#,
        colors("4080C0")
    )
}

fn values(tag: &str, values: &[f64]) -> String {
    let points: String = values
        .iter()
        .enumerate()
        .map(|(at, value)| format!(r#"<c:pt idx="{at}"><c:v>{value}</c:v></c:pt>"#))
        .collect();
    format!(
        r#"<c:{tag}><c:numRef><c:numCache><c:ptCount val="{}"/>{points}</c:numCache></c:numRef></c:{tag}>"#,
        values.len()
    )
}

fn names(names: &[&str]) -> String {
    let points: String = names
        .iter()
        .enumerate()
        .map(|(at, name)| format!(r#"<c:pt idx="{at}"><c:v>{name}</c:v></c:pt>"#))
        .collect();
    format!(
        r#"<c:cat><c:strRef><c:strCache><c:ptCount val="{}"/>{points}</c:strCache></c:strRef></c:cat>"#,
        names.len()
    )
}

/// A chart of one series; `family` is its element and what precedes the
/// series there.
fn chart_xml(style: u32, family: (&str, &str), category: &str, value: &[f64], pt: u32) -> String {
    let (tag, head) = family;
    let (side, foot) = if head.contains(r#"barDir val="bar""#) {
        ("l", "b")
    } else {
        ("b", "l")
    };
    format!(
        r#"<c:chartSpace {NS}><c:roundedCorners val="0"/><c:style val="{style}"/><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:{tag}>{head}<c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/>{category}{}</c:ser><c:axId val="1"/><c:axId val="2"/></c:{tag}><c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{side}"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="2"/><c:crosses val="autoZero"/><c:noMultiLvlLbl val="0"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{foot}"/><c:majorGridlines/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="1"/><c:crosses val="autoZero"/></c:valAx></c:plotArea><c:plotVisOnly val="1"/></c:chart><c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="{}"/></a:pPr></a:p></c:txPr></c:chartSpace>"#,
        values("val", value),
        pt * 100
    )
}

const COLUMNS: (&str, &str) = (
    "barChart",
    r#"<c:barDir val="col"/><c:grouping val="clustered"/>"#,
);
const BARS: (&str, &str) = (
    "barChart",
    r#"<c:barDir val="bar"/><c:grouping val="clustered"/>"#,
);

/// A deck of one slide with one chart, 480 x 320 points.
fn deck(chart: &str, theme_override: Option<&str>) -> Vec<u8> {
    deck_with(chart, theme_override, ("", ""))
}

/// `deck` with parts of `extra` added, or put in the place of its own.
fn with_parts(deck: &[u8], extra: &[(&str, &str)]) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(deck)).unwrap();
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for at in 0..archive.len() {
        let mut entry = archive.by_index(at).unwrap();
        let name: String = entry.name().expect("entry name").into_owned();
        if extra.iter().all(|(own, _)| *own != name) {
            zip.start_file(&name, options).unwrap();
            std::io::copy(&mut entry, &mut zip).unwrap();
        }
    }
    for (name, content) in extra {
        zip.start_file(*name, options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn part_text(deck: &[u8], name: &str) -> String {
    let mut archive = zip::ZipArchive::new(Cursor::new(deck)).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut archive.by_name(name).unwrap(), &mut text).unwrap();
    text
}

/// [`deck`] with shapes before and after the chart's frame.
fn deck_with(chart: &str, theme_override: Option<&str>, (before, after): (&str, &str)) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let mut part = |name: &str, content: &str| {
        zip.start_file(name, options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    };
    let rels = |entries: &[(&str, &str)]| -> String {
        let entries: String = entries
            .iter()
            .enumerate()
            .map(|(at, (kind, target))| {
                format!(
                    r#"<Relationship Id="rId{}" Type="{RELS}/{kind}" Target="{target}"/>"#,
                    at + 1
                )
            })
            .collect();
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{entries}</Relationships>"#
        )
    };
    part(
        "[Content_Types].xml",
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#,
    );
    part(
        "_rels/.rels",
        &rels(&[("officeDocument", "ppt/presentation.xml")]),
    );
    part(
        "ppt/presentation.xml",
        &format!(
            r#"<p:presentation {NS}><p:sldSz cx="9144000" cy="6858000"/><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst></p:presentation>"#
        ),
    );
    part(
        "ppt/_rels/presentation.xml.rels",
        &rels(&[
            ("slide", "slides/slide1.xml"),
            ("theme", "theme/theme1.xml"),
        ]),
    );
    part("ppt/theme/theme1.xml", &theme());
    part(
        "ppt/slides/slide1.xml",
        &format!(
            r#"<p:sld {NS}><p:cSld><p:spTree>{before}<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="c"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="1524000" y="1397000"/><a:ext cx="6096000" cy="4064000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="rId1"/></a:graphicData></a:graphic></p:graphicFrame>{after}</p:spTree></p:cSld></p:sld>"#
        ),
    );
    part(
        "ppt/slides/_rels/slide1.xml.rels",
        &rels(&[("chart", "../charts/chart1.xml")]),
    );
    part("ppt/charts/chart1.xml", chart);
    if let Some(theme) = theme_override {
        part(
            "ppt/charts/_rels/chart1.xml.rels",
            &rels(&[("themeOverride", "../theme/themeOverride1.xml")]),
        );
        part("ppt/theme/themeOverride1.xml", theme);
    }
    zip.finish().unwrap().into_inner()
}

fn drawn(chart: &str, theme_override: Option<&str>) -> (Option<Chart>, String) {
    drawn_with(&deck(chart, theme_override), &ConvertOptions::default())
}

fn drawn_with(deck: &[u8], options: &ConvertOptions) -> (Option<Chart>, String) {
    let (doc, _) = PptxParser.parse(deck, options).unwrap();
    let source: String = crate::render::typst_gen::generate_typst(&doc)
        .unwrap()
        .source;
    let chart: Option<Chart> =
        first_fixed_page(&doc)
            .elements
            .iter()
            .find_map(|element| match &element.kind {
                FixedElementKind::Chart(chart) => Some((**chart).clone()),
                _ => None,
            });
    (chart, source)
}

/// The label `text` as the markup sets it.
fn has_label(source: &str, text: &str) -> bool {
    let escaped: String = text.replace('/', "\\/").replace('-', "\\-");
    source.contains(&format!("[{text}]")) || source.contains(&format!("[{escaped}]"))
}

/// PowerPoint lays a chart out as Excel on Windows does, without a border.
#[test]
fn a_slide_chart_takes_the_windows_layout_without_an_outline() {
    let (chart, source) = drawn(
        &chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18),
        None,
    );
    let chart = chart.unwrap();
    assert_eq!(chart.host, ChartHost::Presentation);
    assert!(chart.axis_details.windows_worksheet && chart.axis_details.on_slide);
    assert!(
        source.contains("#box(width: 480pt, height: 320pt, fill: none, stroke: none)["),
        "{source}"
    );
}

#[test]
fn a_chart_takes_the_colours_of_its_own_theme() {
    let own: String = format!(
        "<?xml version=\"1.0\"?><a:themeOverride {NS}>{}</a:themeOverride>",
        colors("10A050")
    );
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18);
    let (_, plain) = drawn(&xml, None);
    let (_, themed) = drawn(&xml, Some(&own));
    assert!(plain.contains("fill: rgb(64, 128, 192)"));
    assert!(themed.contains("fill: rgb(16, 160, 80)"));
}

/// The label of one point names the theme's font as any other text does.
#[test]
fn a_points_own_label_takes_the_themes_font() {
    let own: String = format!(
        r#"<?xml version="1.0"?><a:themeOverride {NS}><a:fontScheme name="f"><a:majorFont><a:latin typeface="Cambria"/></a:majorFont><a:minorFont><a:latin typeface="Arial Narrow"/></a:minorFont></a:fontScheme></a:themeOverride>"#
    );
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18).replacen(
        "<c:cat>",
        r#"<c:dLbls><c:dLbl><c:idx val="0"/><c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr><a:latin typeface="+mj-lt"/></a:defRPr></a:pPr></a:p></c:txPr><c:showVal val="1"/></c:dLbl><c:showVal val="1"/></c:dLbls><c:cat>"#,
        1,
    );
    let (chart, source) = drawn(&xml, Some(&own));
    let chart: Chart = chart.expect("a chart");
    let look = chart.series[0].data_labels.points[0].look.as_ref();
    assert_eq!(look.unwrap().typeface.as_deref(), Some("Cambria"));
    // The width that the chart's font states in its name.
    assert!(source.contains("stretch: 75%"), "{source}");
}

/// Styles 17 to 32 fill marks with the theme's third fill style, and cast a
/// shadow; the plain style 2 does neither.
#[test]
fn shaded_chart_styles_take_the_themes_fill_and_shadow() {
    let xml = |style| chart_xml(style, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18);
    let (_, plain) = drawn(&xml(2), None);
    assert!(!plain.contains("gradient.linear") && !plain.contains("rgb(0, 0, 0, 15)"));
    let (_, shaded) = drawn(&xml(18), None);
    assert!(
        shaded.contains("gradient.linear((rgb(64, 128, 192), 0%)"),
        "{shaded}"
    );
    assert!(shaded.contains("rgb(0, 0, 0, 15)"));
}

/// A line takes the theme's first line style, darker than its marker's fill.
#[test]
fn an_automatic_line_takes_the_themes_line_style() {
    let line = ("lineChart", r#"<c:grouping val="standard"/>"#);
    let (_, source) = drawn(
        &chart_xml(2, line, &names(&["A", "B"]), &[30.0, 90.0], 18),
        None,
    );
    assert!(source.contains("2.25pt + rgb(32, 64, 96)"), "{source}");
    assert!(source.contains("fill: rgb(64, 128, 192), stroke: 0.75pt + rgb(32, 64, 96)"));
}

#[test]
fn multi_level_categories_are_grouped_under_their_level() {
    let level = |points: &[(usize, &str)]| -> String {
        let points: String = points
            .iter()
            .map(|(at, name)| format!(r#"<c:pt idx="{at}"><c:v>{name}</c:v></c:pt>"#))
            .collect();
        format!("<c:lvl>{points}</c:lvl>")
    };
    let category: String = format!(
        r#"<c:cat><c:multiLvlStrRef><c:multiLvlStrCache><c:ptCount val="4"/>{}{}</c:multiLvlStrCache></c:multiLvlStrRef></c:cat>"#,
        level(&[(0, "Aa"), (1, "Bb"), (2, "Cc"), (3, "Dd")]),
        level(&[(0, "First"), (2, "Second")]),
    );
    for family in [COLUMNS, BARS] {
        let (chart, source) = drawn(
            &chart_xml(2, family, &category, &[3.0, 5.0, 2.0, 4.0], 18),
            None,
        );
        let chart = chart.unwrap();
        assert_eq!(chart.categories, ["Aa", "Bb", "Cc", "Dd"]);
        assert_eq!(chart.axis_details.category_levels.len(), 1);
        for name in ["Aa", "Dd", "First", "Second"] {
            assert_eq!(source.matches(&format!("[{name}]")).count(), 1, "{name}");
        }
        // The groups beside a bar chart read upwards.
        assert_eq!(source.contains("rotate(-90deg"), family == BARS, "{source}");
    }
}

/// The unit follows the chart's width, not what long names leave of it.
#[test]
fn a_bar_charts_unit_does_not_follow_its_category_names() {
    let long: &str = "A rather long category name";
    for name in ["A", long] {
        let (_, source) = drawn(
            &chart_xml(2, BARS, &names(&[name, "B"]), &[30.0, 90.0], 18),
            None,
        );
        assert!(
            has_label(&source, "20") && !has_label(&source, "10"),
            "{name}"
        );
    }
}

/// Labels of points standing on the plot's edges keep inside the chart.
#[test]
fn end_labels_of_points_on_ticks_narrow_the_plot() {
    let line = ("lineChart", r#"<c:grouping val="standard"/>"#);
    let xml: String = chart_xml(
        2,
        line,
        &names(&["A long name", "B", "A long name"]),
        &[30.0, 90.0, 40.0],
        10,
    );
    let gridline = |source: &str| -> f64 {
        let from: usize = source.find("line(end: (").unwrap() + "line(end: (".len();
        source[from..].split("pt").next().unwrap().parse().unwrap()
    };
    let (_, between) = drawn(&xml, None);
    let (_, on_ticks) = drawn(
        &xml.replace("</c:valAx>", r#"<c:crossBetween val="midCat"/></c:valAx>"#),
        None,
    );
    let narrowed: f64 = gridline(&between) - gridline(&on_ticks);
    assert!((20.0..70.0).contains(&narrowed), "{narrowed}");
}

/// A radar's rings end clear of the names round it, and it has no spokes
/// unless its category axis has gridlines.
#[test]
fn a_radar_is_as_large_as_its_labels_leave_room_for() {
    let radar = ("radarChart", r#"<c:radarStyle val="marker"/>"#);
    let xml: String = chart_xml(
        2,
        radar,
        &names(&["Aa", "Bb", "Cc", "Dd"]),
        &[32.0, 28.0, 12.0, 21.0],
        18,
    );
    let (_, source) = drawn(&xml, None);
    // Arial at 18pt: 160 less its line, 5.8 and 0.31 of the size.
    assert!(source.contains("polygon(fill: none"), "{source}");
    assert!(!source.contains("line(end:"));
    assert!(has_label(&source, "40") && !has_label(&source, "5"));
    let (_, webbed) = drawn(
        &xml.replacen(
            r#"<c:majorTickMark"#,
            r#"<c:majorGridlines/><c:majorTickMark"#,
            1,
        ),
        None,
    );
    assert_eq!(webbed.matches("line(end:").count(), 4);
}

#[test]
fn a_chart_without_series_draws_nothing() {
    let xml: String = format!(
        r#"<c:chartSpace {NS}><c:chart><c:plotArea><c:layout/><c:barChart><c:barDir val="col"/></c:barChart></c:plotArea></c:chart></c:chartSpace>"#
    );
    assert!(drawn(&xml, None).0.is_none());
}

/// An axis below zero is cleared by a twentieth of the whole span: -2.8
/// beside 3.5 needs more than -3.
#[test]
fn values_below_zero_are_cleared_by_the_whole_span() {
    let xml = |low: f64| chart_xml(2, COLUMNS, &names(&["A", "B"]), &[3.5, low], 10);
    assert!(has_label(&drawn(&xml(-2.8), None).1, "-4"));
    let (_, source) = drawn(&xml(-2.5), None);
    assert!(has_label(&source, "-3") && !has_label(&source, "-4"));
}

/// The unit is the one of the automatic plot, however low the stated one is.
#[test]
fn a_stated_plot_keeps_the_automatic_unit() {
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18).replace(
        "<c:plotArea><c:layout/>",
        r#"<c:plotArea><c:layout><c:manualLayout><c:layoutTarget val="inner"/><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.1"/><c:y val="0.1"/><c:w val="0.8"/><c:h val="0.4"/></c:manualLayout></c:layout>"#,
    );
    let (_, source) = drawn(&xml, None);
    assert!(has_label(&source, "10") && has_label(&source, "90"));
}

fn bubbles(widest: f64) -> String {
    let axis = |id: u8, cross: u8, side: &str| {
        format!(
            r#"<c:valAx><c:axId val="{id}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{side}"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="{cross}"/><c:crosses val="autoZero"/></c:valAx>"#
        )
    };
    format!(
        r#"<c:chartSpace {NS}><c:roundedCorners val="0"/><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:bubbleChart><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/>{}{}{}</c:ser><c:bubbleScale val="100"/><c:axId val="1"/><c:axId val="2"/></c:bubbleChart>{}{}</c:plotArea><c:plotVisOnly val="1"/></c:chart><c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="1000"/></a:pPr></a:p></c:txPr></c:chartSpace>"#,
        values("xVal", &[0.7, 1.8, widest]),
        values("yVal", &[7.0, 6.0, 5.0]),
        values("bubbleSize", &[10.0, 4.0, 8.0]),
        axis(1, 2, "b"),
        axis(2, 1, "l"),
    )
}

/// A bubble axis reaches a sixth of the points' span past them.
#[test]
fn a_bubble_axis_reaches_a_sixth_past_its_points() {
    assert!(!has_label(&drawn(&bubbles(2.57), None).1, "3.5"));
    assert!(has_label(&drawn(&bubbles(2.58), None).1, "3.5"));
}

/// A frame line of a stated width and no paint is not drawn, and a legend
/// that leaves out `c:overlay` stands over the plot.
#[test]
fn what_a_chart_leaves_out_takes_the_schemas_meaning() {
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18).replace(
        "</c:chart>",
        r#"</c:chart><c:spPr><a:ln w="44450"/></c:spPr>"#,
    );
    assert!(drawn(&xml, None).1.contains("fill: none, stroke: none)["));

    let legend = |inside: &str| {
        chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18).replace(
            r#"<c:plotVisOnly"#,
            &format!(r#"<c:legend><c:legendPos val="r"/>{inside}</c:legend><c:plotVisOnly"#),
        )
    };
    let overlaid = |xml: &str| {
        let details = drawn(xml, None).0.unwrap().axis_details;
        (details.legend_overlay, details.title_overlay)
    };
    assert_eq!(overlaid(&legend(r#"<c:overlay val="0"/>"#)), (false, false));
    assert_eq!(overlaid(&legend("<c:layout/>")), (true, false));
}

/// Styles 41 to 48 are dark: black behind, near-black under the plot, white
/// text.
#[test]
fn the_dark_chart_styles_paint_the_chart_and_its_text() {
    let (chart, _) = drawn(
        &chart_xml(42, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18),
        None,
    );
    let chart = chart.unwrap();
    let grey = |value: u8| Color::new(value, value, value);
    assert_eq!(
        chart.chart_area_fill,
        crate::ir::ChartAreaFill::Solid(grey(0))
    );
    assert_eq!(
        chart.axis_details.plot_area_fill,
        crate::ir::ChartAreaFill::Solid(grey(0x3f))
    );
    assert_eq!(chart.text_style.color, Some(grey(255)));
}

/// A chart that names its style for old versions alone draws its axes in the
/// text colour, one that names it for new ones as well in a tint of it.
#[test]
fn an_old_chart_style_draws_plain_axis_lines() {
    let old: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18);
    let new: String = old.replace(
        r#"<c:style val="2"/>"#,
        r#"<mc:AlternateContent xmlns:mc="m"><mc:Choice Requires="c14" xmlns:c14="n"><c14:style val="102"/></mc:Choice><mc:Fallback><c:style val="2"/></mc:Fallback></mc:AlternateContent>"#,
    );
    assert!(drawn(&old, None).1.contains("0.75pt + rgb(0, 0, 0)"));
    let (_, source) = drawn(&new, None);
    // Half the luminance of the tint, as the theme's first line style asks.
    let shaded: &str = "0.75pt + rgb(69, 69, 69)";
    assert!(source.contains(shaded), "{source}");
    assert!(!source.contains("0.75pt + rgb(0, 0, 0)"));

    // Office 2007 knew no other way to name a style.
    let of_2007: Vec<u8> = with_parts(
        &deck(&old, None),
        &[(
            "docProps/app.xml",
            "<Properties><AppVersion>12.0000</AppVersion></Properties>",
        )],
    );
    let (_, source) = drawn_with(&of_2007, &ConvertOptions::default());
    assert!(source.contains(shaded), "{source}");
    assert!(!source.contains("0.75pt + rgb(0, 0, 0)"));
}

/// The lines a chart leaves unstyled are as heavy as the theme's first line.
#[test]
fn automatic_chart_lines_take_the_themes_first_line_width() {
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18);
    let thin: Vec<u8> = with_parts(
        &deck(&xml, None),
        &[(
            "ppt/theme/theme1.xml",
            &theme().replace(r#"<a:ln w="9525">"#, r#"<a:ln w="6350">"#),
        )],
    );
    let (_, source) = drawn_with(&thin, &ConvertOptions::default());
    assert!(source.contains("0.5pt + rgb(0, 0, 0)"), "{source}");
    assert!(!source.contains("0.75pt + rgb("), "{source}");
}

/// A title whose text is empty, or that takes an empty series name, is not
/// drawn on a slide.
#[test]
fn an_empty_chart_title_is_not_drawn() {
    let titled = |title: &str, series: &str| -> String {
        chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18)
            .replace(r#"<c:autoTitleDeleted val="1"/>"#, title)
            .replace(
                r#"<c:order val="0"/>"#,
                &format!(
                    r#"<c:order val="0"/><c:tx><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{series}</c:v></c:pt></c:strCache></c:strRef></c:tx>"#
                ),
            )
    };
    let shows_title = |xml: &str, text: &str| has_label(&drawn(xml, None).1, text);
    let automatic = r#"<c:title><c:overlay val="0"/></c:title>"#;
    assert!(shows_title(&titled(automatic, "Named"), "Named"));
    assert!(!shows_title(&titled(automatic, ""), "Chart Title"));
    let empty = r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:endParaRPr/></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#;
    assert!(!shows_title(&titled(empty, "Named"), "Named"));
}

/// A value axis linked to its source prints the format of the first series'
/// values; the code it states itself is a copy that may be stale.
#[test]
fn a_linked_value_axis_prints_its_series_format() {
    let axis = |stated: &str| -> String {
        chart_xml(2, COLUMNS, &names(&["A", "B"]), &[0.25, 0.5], 18)
            .replace(
                r#"</c:cat><c:val><c:numRef><c:numCache>"#,
                r#"</c:cat><c:val><c:numRef><c:numCache><c:formatCode>0.00%</c:formatCode>"#,
            )
            .replace(
                r#"<c:majorGridlines/>"#,
                &format!("<c:majorGridlines/>{stated}"),
            )
    };
    let label = |stated: &str, text: &str| has_label(&drawn(&axis(stated), None).1, text);
    assert!(label(
        r#"<c:numFmt formatCode="0.0%" sourceLinked="1"/>"#,
        "50.00%"
    ));
    assert!(label(
        r#"<c:numFmt formatCode="0.0%" sourceLinked="0"/>"#,
        "50.0%"
    ));
    // Without a format of its own it is linked; `General` of its own is one.
    assert!(label("", "50.00%"));
    assert!(label(
        r#"<c:numFmt formatCode="General" sourceLinked="0"/>"#,
        "0.5"
    ));
}

const EXTENDED: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";

/// A deck whose slide shows an extended chart of `layout`, with a shape
/// beside it for older versions.
fn extended_deck(layout: &str) -> Vec<u8> {
    extended_deck_with(layout, "", "")
}

/// The same with a title and a legend, and what its style says of each point.
fn extended_deck_with(layout: &str, around: &str, data_point: &str) -> Vec<u8> {
    let slide: String = format!(
        r#"<p:sld {NS}><p:cSld><p:spTree><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="cx1" xmlns:cx1="http://schemas.microsoft.com/office/drawing/2015/9/8/chartex"><p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="c"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="1524000" y="1397000"/><a:ext cx="6096000" cy="4064000"/></p:xfrm><a:graphic><a:graphicData uri="{EXTENDED}"><cx:chart xmlns:cx="{EXTENDED}" r:id="rId1"/></a:graphicData></a:graphic></p:graphicFrame></mc:Choice><mc:Fallback><p:sp><p:nvSpPr><p:cNvPr id="3" name="s"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="3000000" cy="900000"/></a:xfrm><a:prstGeom prst="rect"/></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:t>Fallback</a:t></a:r></a:p></p:txBody></p:sp></mc:Fallback></mc:AlternateContent></p:spTree></p:cSld></p:sld>"#
    );
    let point = |at: usize, text: &str| format!(r#"<cx:pt idx="{at}">{text}</cx:pt>"#);
    let leaves: String = (0..3).map(|at| point(at, &format!("Leaf{at}"))).collect();
    let branches: String = ["Low", "High", "High"]
        .iter()
        .enumerate()
        .map(|(at, name)| point(at, name))
        .collect();
    let sizes: String = [1, 5, 4]
        .iter()
        .enumerate()
        .map(|(at, size)| point(at, &size.to_string()))
        .collect();
    let chart: String = format!(
        r#"<cx:chartSpace xmlns:cx="{EXTENDED}" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><cx:chartData><cx:data id="0"><cx:strDim type="cat"><cx:lvl ptCount="3">{leaves}</cx:lvl><cx:lvl ptCount="3">{branches}</cx:lvl></cx:strDim><cx:numDim type="size"><cx:lvl ptCount="3" formatCode="General">{sizes}</cx:lvl></cx:numDim></cx:data></cx:chartData><cx:chart><cx:plotArea><cx:plotAreaRegion><cx:series layoutId="{layout}"><cx:dataLabels pos="ctr"><cx:visibility seriesName="0" categoryName="1" value="0"/></cx:dataLabels><cx:dataId val="0"/></cx:series></cx:plotAreaRegion></cx:plotArea>{around}</cx:chart></cx:chartSpace>"#
    );
    let style: &str = &format!(
        r#"<cs:chartStyle xmlns:cs="http://schemas.microsoft.com/office/drawing/2012/chartStyle" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><cs:chartArea mods="allowNoFillOverride allowNoLineOverride"><cs:spPr><a:ln w="9525"><a:solidFill><a:srgbClr val="D9D9D9"/></a:solidFill></a:ln></cs:spPr></cs:chartArea><cs:dataLabel><cs:fontRef idx="minor"><a:schemeClr val="lt1"/></cs:fontRef><cs:defRPr sz="1300"/></cs:dataLabel>{data_point}</cs:chartStyle>"#
    );
    with_parts(
        &deck("<c:chartSpace/>", None),
        &[
            ("ppt/slides/slide1.xml", &slide),
            ("ppt/charts/chart1.xml", &chart),
            (
                "ppt/charts/_rels/chart1.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.microsoft.com/office/2011/relationships/chartStyle" Target="style1.xml"/></Relationships>"#,
            ),
            ("ppt/charts/style1.xml", style),
        ],
    )
}

/// PowerPoint draws an extended chart, at its chart style's text size and
/// with no frame of its own.
#[test]
fn an_extended_chart_on_a_slide_is_drawn() {
    let (chart, source) = drawn_with(&extended_deck("sunburst"), &ConvertOptions::default());
    let chart: Chart = chart.expect("the chart is drawn");
    let Some(crate::ir::ChartExPlot::Sunburst(branches)) = &chart.ex_plot else {
        panic!("expected a sunburst, got {:?}", chart.ex_plot);
    };
    // The largest comes first and keeps the colour of its place in the data.
    assert_eq!(
        (branches[0].name.as_str(), branches[0].color_index),
        ("High", 1)
    );
    assert_eq!(
        (branches[1].name.as_str(), branches[1].color_index),
        ("Low", 0)
    );
    assert_eq!(branches[0].children[0].color_index, 1);
    assert!(source.contains("text(size: 13pt, fill: white)"), "{source}");
    assert!(source.contains("0.75pt + white"));
    assert!(!source.contains("rgb(217, 217, 217)"), "{source}");
    assert!(!source.contains("Fallback"));

    // The lines between a treemap's cells are as thin as those of a sunburst.
    let (_, treemap) = drawn_with(&extended_deck("treemap"), &ConvertOptions::default());
    assert!(treemap.contains("0.75pt + white"), "{treemap}");
    assert!(!treemap.contains("1.5pt + white"));
}

/// PowerPoint takes the look of the newer charts from their style: the chart
/// area it insists on, the columns' fill, and a label's place in a column,
/// where it turns light on a dark one.
#[test]
fn an_extended_chart_looks_as_its_style_says() {
    let cells = |values: &[&str]| -> String {
        (values.iter().enumerate())
            .map(|(at, value)| format!(r#"<cx:pt idx="{at}">{value}</cx:pt>"#))
            .collect()
    };
    let drawn = |series: &str, style: &str| -> String {
        let deck = extended_deck_with("funnel", "", "");
        let chart = format!(
            r#"<cx:chartSpace xmlns:cx="{EXTENDED}" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><cx:chartData><cx:data id="0"><cx:strDim type="cat"><cx:lvl ptCount="3">{}</cx:lvl></cx:strDim><cx:numDim type="val"><cx:lvl ptCount="3" formatCode="General">{}</cx:lvl></cx:numDim></cx:data></cx:chartData><cx:chart><cx:plotArea><cx:plotAreaRegion>{series}</cx:plotAreaRegion><cx:axis id="0"><cx:catScaling/><cx:tickLabels/></cx:axis><cx:axis id="1"><cx:valScaling/><cx:tickLabels/></cx:axis></cx:plotArea></cx:chart></cx:chartSpace>"#,
            cells(&["One", "Two", "Three"]),
            cells(&["90", "40", "-20"]),
        );
        let style = format!(
            r#"<cs:chartStyle xmlns:cs="http://schemas.microsoft.com/office/drawing/2012/chartStyle" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">{style}<cs:dataLabel><cs:fontRef idx="minor"><a:srgbClr val="595959"/></cs:fontRef></cs:dataLabel></cs:chartStyle>"#
        );
        let deck = with_parts(
            &deck,
            &[
                ("ppt/charts/chart1.xml", &chart),
                ("ppt/charts/style1.xml", &style),
            ],
        );
        drawn_with(&deck, &ConvertOptions::default()).1
    };
    let area = |mods: &str| {
        format!(
            r#"<cs:chartArea{mods}><cs:spPr><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFFFF"/></a:gs><a:gs pos="39000"><a:srgbClr val="FFFFFF"/></a:gs><a:gs pos="100000"><a:srgbClr val="BFBFBF"/></a:gs></a:gsLst><a:path path="circle"/></a:gradFill></cs:spPr></cs:chartArea>"#
        )
    };
    let funnel = r#"<cx:series layoutId="funnel"><cx:spPr><a:solidFill><a:srgbClr val="156082"/></a:solidFill></cx:spPr><cx:dataLabels><cx:visibility value="1"/></cx:dataLabels><cx:dataId val="0"/></cx:series>"#;
    let plain = drawn(funnel, &area(r#" mods="allowNoFillOverride""#));
    assert!(!plain.contains("gradient.radial("), "{plain}");
    assert!(plain.contains("fill: rgb(254, 254, 254)"), "{plain}");
    let insisted = drawn(funnel, &area(""));
    // White up to the second stop, and grey in the corners.
    assert!(
        insisted.contains("(rgb(255, 255, 255), 39%), (rgb(191, 191, 191), 100%)"),
        "{insisted}"
    );
    // A circle through the corners of the chart, 480 by 320 points.
    assert!(insisted.contains("square(size: 576.888"), "{insisted}");

    // A column's gradient stands for a light one, whatever its colour.
    let waterfall = r#"<cx:series layoutId="waterfall"><cx:dataLabels pos="inEnd"><cx:visibility value="1"/></cx:dataLabels><cx:dataId val="0"/><cx:layoutPr><cx:subtotals><cx:idx val="2"/></cx:subtotals></cx:layoutPr></cx:series>"#;
    let point = r#"<cs:dataPoint><cs:spPr><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs><a:gs pos="100000"><a:schemeClr val="phClr"><a:lumMod val="50000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill></cs:spPr></cs:dataPoint>"#;
    let shaded = drawn(waterfall, point);
    assert!(shaded.contains("gradient.linear("), "{shaded}");
    assert!(!shaded.contains("rgb(254, 254, 254)"), "{shaded}");
    // The columns got to 130 and the total stands at -20, so the line between
    // them slopes.
    let slopes = shaded
        .lines()
        .filter(|line| line.contains("line(end:") && line.contains("rgb(217, 217, 217)"))
        .filter(|line| !line.contains(", 0pt)") && !line.contains("(0pt, "))
        .count();
    assert_eq!(slopes, 1, "{shaded}");
}

/// A treemap's lines are as wide as its style says, and its legend stands
/// where the file puts it, keyed by the branches.
#[test]
fn a_treemap_follows_its_style_and_its_legends_place() {
    let line = r#"<cs:dataPoint><cs:spPr><a:ln w="19050"/></cs:spPr></cs:dataPoint>"#;
    let row = r#"<cx:legend pos="t" align="ctr" overlay="0"/>"#;
    let (_, bare) = drawn_with(
        &extended_deck_with("treemap", "", line),
        &ConvertOptions::default(),
    );
    assert!(bare.contains("1.5pt + white"), "{bare}");
    let (_, keyed) = drawn_with(
        &extended_deck_with("treemap", row, line),
        &ConvertOptions::default(),
    );
    assert_eq!(keyed.matches("rect(width: 7.08pt").count(), 2, "{keyed}");
    // The largest branch's first cell starts at the left edge, below the row.
    let corner = |source: &str| -> (f64, f64) {
        let cell: &str = source
            .lines()
            .find(|line| {
                line.contains("rect(") && !line.contains("7.08pt") && line.contains("1.5pt + white")
            })
            .expect("a cell is drawn");
        let number = |key: &str| -> f64 {
            let rest = &cell[cell.find(key).unwrap() + key.len()..];
            rest[..rest.find("pt").unwrap()].parse().unwrap()
        };
        (number("dx: "), number("dy: "))
    };
    assert_eq!(corner(&bare).0, corner(&keyed).0);
    assert!(corner(&keyed).1 - corner(&bare).1 > 15.0);
}

/// A treemap's legend keeps the order of the sheet, and a branch's name stands
/// in a band of its own only where the file asks for one.
#[test]
fn a_treemaps_legend_and_bands_are_as_stated() {
    let row = r#"<cx:legend pos="t" align="ctr" overlay="0"/>"#;
    let (_, keyed) = drawn_with(
        &extended_deck_with("treemap", row, ""),
        &ConvertOptions::default(),
    );
    let low: usize = keyed.find("[Low]").expect("Low is keyed");
    assert!(low < keyed.find("[High]").unwrap(), "{keyed}");
    let mut deck = extended_deck("treemap");
    let band = "rgb(166, 166, 166)";
    assert!(
        !drawn_with(&deck, &ConvertOptions::default())
            .1
            .contains(band)
    );
    let chart: String = part_text(&deck, "ppt/charts/chart1.xml").replace(
        "</cx:series>",
        r#"<cx:layoutPr><cx:parentLabelLayout val="banner"/></cx:layoutPr></cx:series>"#,
    );
    deck = with_parts(&deck, &[("ppt/charts/chart1.xml", &chart)]);
    assert!(
        drawn_with(&deck, &ConvertOptions::default())
            .1
            .contains(band)
    );
}

/// PowerPoint prints an axis' numbers, and the labels of its series, in the
/// display unit it states, and names the unit beside the axis' end.
#[test]
fn an_axis_counts_in_its_display_unit() {
    let xml: String = chart_xml(
        2,
        COLUMNS,
        &names(&["A", "B"]),
        &[1_250_000.0, 2_500_000.0],
        10,
    );
    let axis = |unit: &str, label: &str| {
        drawn(
            &xml.replace(
                "</c:valAx>",
                &format!("<c:dispUnits>{unit}{label}</c:dispUnits></c:valAx>"),
            ),
            None,
        )
        .1
    };
    let millions = r#"<c:builtInUnit val="millions"/>"#;
    let plain = axis(millions, "");
    assert!(has_label(&plain, "2.5"), "{plain}");
    assert!(!plain.contains("Millions"));
    assert!(!has_label(&plain, "2500000"));
    let named = axis(millions, "<c:dispUnitsLbl/>");
    let word: &str = named
        .lines()
        .find(|line| line.contains("Millions"))
        .expect("the unit is named");
    assert!(word.contains("rotate(-90deg"), "{word}");
    let own = axis(r#"<c:custUnit val="250000"/>"#, "<c:dispUnitsLbl/>");
    assert!(own.contains("x 250000") && has_label(&own, "10"), "{own}");
    // A unit of nothing is none.
    assert!(has_label(&axis(r#"<c:custUnit val="0"/>"#, ""), "2500000"));
    assert!(has_label(
        &axis(r#"<c:custUnit val="NaN"/>"#, ""),
        "2500000"
    ));
}

/// A line that shows through does so in the legend as well.
#[test]
fn a_see_through_line_shows_through() {
    let line = ("lineChart", r#"<c:grouping val="standard"/>"#);
    let xml: String = chart_xml(2, line, &names(&["A", "B"]), &[30.0, 90.0], 10).replacen(
        r#"<c:order val="0"/>"#,
        r#"<c:order val="0"/><c:spPr><a:ln w="50800"><a:solidFill><a:srgbClr val="112233"><a:alpha val="30000"/></a:srgbClr></a:solidFill></a:ln></c:spPr>"#,
        1,
    );
    let (_, source) = drawn(&xml, None);
    assert!(source.contains("rgb(17, 34, 51, 77)"), "{source}");
}

/// A gradient keeps the stops between its ends, in the order of their places.
#[test]
fn a_gradient_keeps_its_middle_stops() {
    let stop =
        |at: u32, color: &str| format!(r#"<a:gs pos="{at}"><a:srgbClr val="{color}"/></a:gs>"#);
    let fill: String = format!(
        r#"<a:gradFill><a:gsLst>{}{}{}{}</a:gsLst><a:lin ang="5400000"/></a:gradFill>"#,
        stop(0, "FF0000"),
        stop(75_000, "0000FF"),
        stop(50_000, "00FF00"),
        stop(100_000, "FFFFFF"),
    );
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 10);
    let bars: String = xml.replacen(
        r#"<c:order val="0"/>"#,
        &format!(r#"<c:order val="0"/><c:spPr>{fill}</c:spPr>"#),
        1,
    );
    let (_, source) = drawn(&bars, None);
    assert!(
        source.contains(
            "(rgb(255, 0, 0), 0%), (rgb(0, 255, 0), 50%), (rgb(0, 0, 255), 75%), (rgb(255, 255, 255), 100%)"
        ),
        "{source}"
    );
}

/// A slice filled with a gradient or a pattern of its own is drawn with it,
/// and so is its place in the legend.
#[test]
fn a_slice_keeps_its_own_gradient_or_pattern() {
    let pie = |fill: &str| {
        let xml: String = format!(
            r#"<c:chartSpace {NS}><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:pieChart><c:varyColors val="1"/><c:ser><c:idx val="0"/><c:order val="0"/><c:dPt><c:idx val="0"/><c:spPr>{fill}</c:spPr></c:dPt>{}{}</c:ser></c:pieChart></c:plotArea><c:legend><c:legendPos val="r"/></c:legend></c:chart></c:chartSpace>"#,
            names(&["A", "B"]),
            values("val", &[66.0, 33.0])
        );
        drawn(&xml, None).1
    };
    let shaded = pie(
        r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="112233"/></a:gs><a:gs pos="100000"><a:srgbClr val="445566"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill>"#,
    );
    let gradient = "gradient.linear((rgb(17, 34, 51), 0%), ";
    assert_eq!(shaded.matches(gradient).count(), 2, "{shaded}");
    let hatched = pie(
        r#"<a:pattFill prst="ltUpDiag"><a:fgClr><a:srgbClr val="112233"/></a:fgClr><a:bgClr><a:srgbClr val="FFFFFF"/></a:bgClr></a:pattFill>"#,
    );
    assert_eq!(hatched.matches("tiling(").count(), 2, "{hatched}");
}

/// A title without words of its own is the application's, in capitals where
/// the chart's style wants them.
#[test]
fn an_automatic_title_is_set_in_capitals() {
    let title = |cap: &str| {
        let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 10).replace(
            r#"<c:autoTitleDeleted val="1"/>"#,
            &format!(
                r#"<c:title><c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr{cap}/></a:pPr></a:p></c:txPr></c:title><c:autoTitleDeleted val="0"/>"#
            ),
        );
        drawn(&xml, None).0.expect("the chart is drawn").title
    };
    assert_eq!(title(""), None);
    assert_eq!(title(r#" cap="all""#).as_deref(), Some("CHART TITLE"));
}

/// PowerPoint's legend names the points of a lone series of bars once one of
/// them states a look of its own.
#[test]
fn a_lone_series_with_a_point_of_its_own_is_keyed_by_point() {
    let xml = |point: &str| -> String {
        chart_xml(2, COLUMNS, &names(&["Mon", "Tue"]), &[30.0, 90.0], 10)
            .replacen(
                r#"<c:order val="0"/>"#,
                &format!(r#"<c:order val="0"/>{point}"#),
                1,
            )
            .replace(
                "</c:plotArea>",
                r#"</c:plotArea><c:legend><c:legendPos val="b"/></c:legend>"#,
            )
    };
    let named = |point: &str| drawn(&xml(point), None).1.matches("Tue").count();
    assert_eq!(named(""), 1);
    assert_eq!(named(r#"<c:dPt><c:idx val="1"/></c:dPt>"#), 1);
    assert_eq!(
        named(
            r#"<c:dPt><c:idx val="1"/><c:spPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></c:spPr></c:dPt>"#
        ),
        2
    );
}

/// Gridlines and the chart area take the gradients and patterns of the chart
/// styles.
#[test]
fn a_gridline_and_a_chart_area_keep_their_paint() {
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 10);
    let lines = r#"<c:majorGridlines><c:spPr><a:ln w="9525"><a:gradFill><a:gsLst><a:gs pos="100000"><a:srgbClr val="F2F2F2"/></a:gs><a:gs pos="0"><a:srgbClr val="BFBFBF"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill></a:ln></c:spPr></c:majorGridlines>"#;
    let (start, rest) = xml.split_once("<c:valAx>").expect("a value axis");
    let (axis, rest) = rest.split_once("</c:valAx>").unwrap();
    let axis: String = axis.replace("<c:majorGridlines/>", "");
    let xml: String = format!("{start}<c:valAx>{lines}{axis}</c:valAx>{rest}").replace(
        "</c:chart>",
        r#"</c:chart><c:spPr><a:pattFill prst="dkDnDiag"><a:fgClr><a:srgbClr val="FFFFFF"/></a:fgClr><a:bgClr><a:srgbClr val="E6E6E6"/></a:bgClr></a:pattFill></c:spPr>"#,
    );
    let (chart, source) = drawn(&xml, None);
    assert!(matches!(
        chart.expect("the chart is drawn").chart_area_fill,
        crate::ir::ChartAreaFill::Pattern(_)
    ));
    assert!(source.contains("rgb(191, 191, 191)"), "{source}");
    assert!(source.contains("tiling("), "{source}");
}

/// Only a waterfall's axis stands at the foot of the plot: plain columns below
/// zero hang from it.
#[test]
fn plain_columns_of_an_extended_chart_start_at_zero() {
    let crossing = |layout: &str| {
        let deck = extended_deck(layout);
        let chart: String = part_text(&deck, "ppt/charts/chart1.xml")
            .replace(r#"type="size""#, r#"type="val""#)
            .replace(">4</cx:pt>", ">-4</cx:pt>");
        let deck = with_parts(&deck, &[("ppt/charts/chart1.xml", &chart)]);
        let (chart, _) = drawn_with(&deck, &ConvertOptions::default());
        let chart: Chart = chart.expect("the chart is drawn");
        chart.axis_details.pose.category_crossing
    };
    use crate::ir::ChartAxisCrossing;
    assert_eq!(crossing("waterfall"), ChartAxisCrossing::Minimum);
    assert_eq!(crossing("clusteredColumn"), ChartAxisCrossing::Automatic);
}

/// One of a kind this cannot draw leaves the picture kept beside it.
#[test]
fn an_unknown_extended_chart_leaves_its_fallback() {
    let (chart, source) = drawn_with(&extended_deck("unheardOf"), &ConvertOptions::default());
    assert!(chart.is_none());
    assert!(source.contains("Fallback"));
}

/// PowerPoint prints chart text without kerning, whatever size the file states
/// it from.
#[test]
fn chart_text_is_not_kerned() {
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18);
    let off = "#set text(kerning: false)";
    assert!(drawn(&xml, None).1.contains(off));
    let kerned: String = xml.replace(r#"sz="1800""#, r#"sz="1800" kern="1200""#);
    assert!(drawn(&kerned, None).1.contains(off));
    // The shaper mixes right-to-left text up without its kerning.
    let hebrew: String = xml.replace("<c:v>A<", "<c:v>\u{5e9}\u{5dc}\u{5d5}\u{5dd}<");
    assert!(!drawn(&hebrew, None).1.contains(off));
    // A title is, up to its hyphens.
    let titled: String = xml.replace(
        r#"<c:autoTitleDeleted val="1"/>"#,
        r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Y-Val</a:t></a:r></a:p></c:rich></c:tx></c:title>"#,
    );
    let (_, source) = drawn(&titled, None);
    assert!(source.contains("#text(kerning: true)[Y]#text(kerning: false)["));
    assert!(source.contains("]#text(kerning: true)[Val]"));
}

/// The short date follows the machine's order; a two-digit year is printed
/// as the code says.
#[test]
fn a_date_axis_follows_the_date_order() {
    let days: String = values("cat", &[37_261.0, 37_262.0]).replace(
        "<c:numCache>",
        "<c:numCache><c:formatCode>m/d/yyyy</c:formatCode>",
    );
    let xml: String = chart_xml(2, COLUMNS, &days, &[30.0, 90.0], 10)
        .replace("catAx>", "dateAx>")
        .replacen(
            "<c:majorTickMark",
            r#"<c:numFmt formatCode="m/d/yyyy" sourceLinked="1"/><c:majorTickMark"#,
            1,
        );
    let options = ConvertOptions {
        date_order: crate::config::DateOrder::Dmy,
        ..ConvertOptions::default()
    };
    let (_, source) = drawn_with(&deck(&xml, None), &options);
    assert!(has_label(&source, "05/01/2002"), "{source}");
    let short: String = xml.replace("m/d/yyyy", "m/d/yy");
    let (_, source) = drawn_with(&deck(&short, None), &options);
    assert!(has_label(&source, "1/5/02"), "{source}");
}

/// The pieces of a doughnut stand apart as a pie's do.
#[test]
fn a_doughnut_explodes() {
    let ring = |explosion: &str| {
        format!(
            r#"<c:chartSpace {NS}><c:roundedCorners val="0"/><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:doughnutChart><c:varyColors val="1"/><c:ser><c:idx val="0"/><c:order val="0"/>{explosion}{}</c:ser><c:holeSize val="50"/></c:doughnutChart></c:plotArea></c:chart></c:chartSpace>"#,
            values("val", &[66.0, 33.0])
        )
    };
    let whole = drawn(&ring(""), None).1;
    let apart = drawn(&ring(r#"<c:explosion val="25"/>"#), None).1;
    assert_ne!(whole, apart);
}

/// A picture stretched over the chart area is found by its relationship; one
/// that fills a series is not it.
#[test]
fn the_picture_behind_a_chart_is_found() {
    let picture = r#"<c:spPr><a:blipFill><a:blip r:embed="rId3"/><a:stretch><a:fillRect/></a:stretch></a:blipFill></c:spPr>"#;
    let xml = |series: &str, space: &str| {
        format!(
            r#"<c:chartSpace {NS}><c:chart><c:plotArea><c:barChart><c:ser>{series}</c:ser></c:barChart></c:plotArea></c:chart>{space}</c:chartSpace>"#
        )
    };
    let found = |xml: &str| super::super::charts::chart_area_picture(xml);
    let fill = |placement: &str| {
        Some(format!(
            r#"<a:blipFill><a:blip r:embed="rId3"/>{placement}</a:blipFill>"#
        ))
    };
    let stretch = "<a:stretch><a:fillRect/></a:stretch>";
    assert_eq!(found(&xml("", picture)), fill(stretch));
    let tile = r#"<a:tile tx="0" sx="50000" algn="ctr"/>"#;
    let repeated = xml("", &picture.replace(stretch, tile));
    assert_eq!(found(&repeated), fill(tile));
    assert_eq!(found(&xml(picture, "")), None);
}

/// An automatic colour goes by `c:idx`, not by the series' place.
#[test]
fn a_series_takes_the_accent_of_its_index() {
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18);
    let second: String = xml.replace(r#"<c:idx val="0"/>"#, r#"<c:idx val="1"/>"#);
    let (_, source) = drawn(&second, None);
    assert!(source.contains("fill: rgb(192, 80, 77)"), "{source}");
    assert!(!source.contains("fill: rgb(64, 128, 192)"));
}

/// A ring with labels is as much smaller as a pie with labels round it.
#[test]
fn a_labelled_doughnut_is_smaller() {
    let ring = |labels: &str| {
        let xml: String = format!(
            r#"<c:chartSpace {NS}><c:roundedCorners val="0"/><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:doughnutChart><c:varyColors val="1"/><c:ser><c:idx val="0"/><c:order val="0"/>{labels}{}</c:ser><c:holeSize val="50"/></c:doughnutChart></c:plotArea></c:chart></c:chartSpace>"#,
            values("val", &[66.0, 33.0])
        );
        drawn(&xml, None).1
    };
    let labelled = ring(r#"<c:dLbls><c:showVal val="1"/></c:dLbls>"#);
    // From the chart's middle to the ring's top.
    let reach = |source: &str| -> f64 {
        source
            .lines()
            .filter(|line| line.contains("curve("))
            .flat_map(|line| line.split("pt, ").skip(1))
            .filter_map(|rest| rest.split_once("pt)")?.0.parse::<f64>().ok())
            .fold(0.0, |reach, y| f64::max(reach, 160.0 - y))
    };
    let share: f64 = reach(&labelled) / reach(&ring(""));
    // Seven eighths of the chart, less the margin: 129 of 149 points.
    assert!((share - 129.0 / 149.0).abs() < 1e-3, "{share}");
}

/// An automatic marker grows with its line.
#[test]
fn an_automatic_marker_follows_its_line() {
    let line = ("lineChart", r#"<c:grouping val="standard"/>"#);
    let xml: String = chart_xml(2, line, &names(&["A", "B"]), &[30.0, 90.0], 18);
    let wide: String = xml.replace(
        r#"<c:order val="0"/>"#,
        r#"<c:order val="0"/><c:spPr><a:ln w="101600"/></c:spPr>"#,
    );
    // How far a diamond's side corner stands off its top one.
    let half = |xml: &str| -> f64 {
        let source: String = drawn(xml, None).1;
        let mark = source.split("fill: rgb(64, 128, 192), stroke: ").nth(1);
        let xs: Vec<f64> = mark
            .unwrap()
            .split("(")
            .skip(2)
            .take(2)
            .filter_map(|corner| corner.split_once("pt")?.0.parse().ok())
            .collect();
        (xs[1] - xs[0]).abs()
    };
    assert!((half(&xml) - 3.5).abs() < 1e-6);
    assert!((half(&wide) - 9.25).abs() < 1e-6);
}

/// A shape after the chart's frame stands in front of the chart.
#[test]
fn a_chart_keeps_its_place_among_the_shapes() {
    let shape = |id: u8| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="s"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1524000" y="1397000"/><a:ext cx="127000" cy="127000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></p:spPr></p:sp>"#
        )
    };
    let chart: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18);
    let deck: Vec<u8> = deck_with(&chart, None, (&shape(3), &shape(4)));
    let (doc, _) = PptxParser.parse(&deck, &ConvertOptions::default()).unwrap();
    let places: Vec<usize> = first_fixed_page(&doc)
        .elements
        .iter()
        .enumerate()
        .filter(|(_, element)| matches!(element.kind, FixedElementKind::Chart(_)))
        .map(|(at, _)| at)
        .collect();
    assert_eq!(first_fixed_page(&doc).elements.len(), 3);
    assert_eq!(places, [1]);
}

/// A label beside an axis is lifted by a share of its size: 9.05 and 2.12
/// tenths above and below its line at 10pt Arial, 0.29 up.
#[test]
fn side_labels_are_lifted_by_their_size() {
    let label = |pt: u32| -> f64 {
        let source: String = drawn(
            &chart_xml(2, COLUMNS, &names(&["A", "B"]), &[3.0, 9.0], pt),
            None,
        )
        .1;
        let line: &str = source.lines().find(|line| line.contains("[10]")).unwrap();
        let grid: &str = source
            .lines()
            .filter(|line| line.contains("line(end: ("))
            .min_by(|a, b| top_of(a).total_cmp(&top_of(b)))
            .unwrap();
        top_of(line) - top_of(grid)
    };
    for pt in [10, 20, 30] {
        let seat: f64 = label(pt) / f64::from(pt);
        assert!((seat - 0.317).abs() < 0.004, "{pt}: {seat}");
    }
}

/// Where the markup places a line, from the chart's top.
fn top_of(line: &str) -> f64 {
    line.split("dy: ")
        .nth(1)
        .and_then(|rest| rest.split_once("pt")?.0.parse().ok())
        .unwrap()
}

/// No gridline runs under an axis, unless the axis is not drawn.
#[test]
fn no_gridline_runs_under_an_axis() {
    let rules = |xml: &str| -> usize {
        let source: String = drawn(xml, None).1;
        source
            .lines()
            .filter(|line| {
                line.split_once("line(end: (")
                    .and_then(|(_, end)| end.split_once("pt")?.0.parse::<f64>().ok())
                    .is_some_and(|length| length > 100.0)
            })
            .count()
    };
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[3.0, 9.0], 18);
    // 0 to 10 by ones: ten gridlines and the axis.
    assert_eq!(rules(&xml), 11);
    let hidden: String = xml.replacen(r#"<c:delete val="0"/>"#, r#"<c:delete val="1"/>"#, 1);
    assert_eq!(rules(&hidden), 11);
}

/// A side legend of line samples keeps its distance at every text size,
/// where one of squares moves off with it.
#[test]
fn a_legend_of_lines_keeps_its_distance() {
    // From the plot's right edge to the legend's name.
    let gap = |family: (&str, &str), pt: u32| -> f64 {
        let xml: String = chart_xml(2, family, &names(&["A", "B"]), &[3.0, 9.0], pt).replace(
            r#"<c:plotVisOnly"#,
            r#"<c:legend><c:legendPos val="r"/><c:overlay val="0"/></c:legend><c:plotVisOnly"#,
        );
        let source: String = drawn(&xml, None).1;
        let grid: &str = source
            .lines()
            .find(|line| line.contains("line(end: (") && line.contains("rgb(0, 0, 0)"))
            .unwrap();
        let number = |text: &str| -> f64 { text.split("pt").next().unwrap().parse().unwrap() };
        let right: f64 = number(grid.split("dx: ").nth(1).unwrap())
            + number(grid.split("end: (").nth(1).unwrap());
        let name: &str = source
            .lines()
            .find(|line| line.contains("[Series1]"))
            .unwrap();
        number(name.split("dx: ").nth(1).unwrap()) - right
    };
    let line = ("lineChart", r#"<c:grouping val="standard"/>"#);
    let (small, large) = (gap(line, 10), gap(line, 20));
    let (narrow, wide) = (gap(COLUMNS, 10), gap(COLUMNS, 20));
    assert!((large - small).abs() < 0.2, "{small} {large}");
    assert!(wide - narrow > 3.0, "{narrow} {wide}");
}

/// Upright labels under a plot whose place is stated are cut where the chart
/// ends.
#[test]
fn upright_labels_are_cut_at_the_charts_foot() {
    let upright = |height: f64| {
        let layout = format!(
            r#"<c:plotArea><c:layout><c:manualLayout><c:layoutTarget val="inner"/><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.1"/><c:y val="0.05"/><c:w val="0.8"/><c:h val="{height}"/></c:manualLayout></c:layout>"#
        );
        let xml: String = chart_xml(2, COLUMNS, &names(&["Longlabels", "B"]), &[3.0, 9.0], 18)
            .replace("<c:plotArea><c:layout/>", &layout)
            .replacen(
                "<c:crossAx",
                r#"<c:txPr><a:bodyPr rot="-5400000"/><a:p><a:pPr><a:defRPr sz="1800"/></a:pPr></a:p></c:txPr><c:crossAx"#,
                1,
            );
        drawn(&xml, None).1
    };
    assert!(has_label(&upright(0.5), "Longlabels"));
    let cut: String = upright(0.75);
    assert!(
        !has_label(&cut, "Longlabels") && cut.contains('\u{2026}'),
        "{cut}"
    );
}

/// Beside the plot, each family of a combined chart lists its own series:
/// the stacked columns last to first, and the areas before all of them.
#[test]
fn a_legend_turns_round_the_stacked_columns_alone() {
    let area = ("areaChart", r#"<c:grouping val="standard"/>"#);
    let one = |at: usize, value: f64| {
        format!(
            r#"<c:ser><c:idx val="{at}"/><c:order val="{at}"/><c:tx><c:v>Name{at}</c:v></c:tx>{}{}</c:ser>"#,
            names(&["A", "B"]),
            values("val", &[value, value])
        )
    };
    let xml: String = chart_xml(2, area, "", &[1.0], 10);
    let from: usize = xml.find("<c:ser>").unwrap();
    let to: usize = xml.find("</c:ser>").unwrap() + "</c:ser>".len();
    let axes = r#"<c:axId val="1"/><c:axId val="2"/>"#;
    let columns: String = format!(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="stacked"/>{}{}<c:overlap val="100"/>{axes}</c:barChart><c:catAx>"#,
        one(0, 2.0),
        one(1, 3.0)
    );
    let combined: String = format!("{}{}{}", &xml[..from], one(2, 1.0), &xml[to..])
        .replacen("<c:catAx>", &columns, 1)
        .replace(
            "<c:plotVisOnly",
            r#"<c:legend><c:legendPos val="r"/><c:overlay val="0"/></c:legend><c:plotVisOnly"#,
        )
        // The first group's grouping counts for the whole chart.
        .replace(r#"grouping val="standard""#, r#"grouping val="stacked""#);
    let source: String = drawn(&combined, None).1;
    let at = |name: &str| source.find(&format!("[{name}]")).expect(name);
    assert!(at("Name2") < at("Name1") && at("Name1") < at("Name0"));
}

/// Where the plot's foot lies: the lowest of its level gridlines.
fn plot_foot(source: &str) -> f64 {
    source
        .lines()
        .filter(|line| line.contains("line(end: (") && line.contains(", 0pt)"))
        .filter_map(|line| line.split("dy: ").nth(1)?.split("pt").next()?.parse().ok())
        .fold(0.0, f64::max)
}

/// Each 100 percent of the label offset is a quarter of a line.
#[test]
fn category_labels_stand_off_by_their_offset() {
    let foot = |offset: &str| -> f64 {
        let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 18).replace(
            r#"<c:noMultiLvlLbl"#,
            &format!(r#"<c:lblOffset val="{offset}"/><c:noMultiLvlLbl"#),
        );
        plot_foot(&drawn(&xml, None).1)
    };
    let usual: f64 = foot("100");
    // A line of Arial at 18 points is 20.7 points high.
    assert!((usual - foot("500") - 20.7).abs() < 0.2, "{}", foot("500"));
    assert!((foot("0%") - usual - 5.17).abs() < 0.1);
}

/// The inner labels of a multi-level axis stand upright where no line holds
/// them, and their level is as deep as the longest.
#[test]
fn inner_category_labels_stand_upright_under_outer_levels() {
    let level = |names: &[(usize, &str)]| -> String {
        let points: String = names
            .iter()
            .map(|(at, name)| format!(r#"<c:pt idx="{at}"><c:v>{name}</c:v></c:pt>"#))
            .collect();
        format!("<c:lvl>{points}</c:lvl>")
    };
    let drawn_with_names = |long: &str| -> String {
        let inner: Vec<(usize, &str)> = (0..8).map(|at| (at, long)).collect();
        let categories: String = format!(
            r#"<c:cat><c:multiLvlStrRef><c:multiLvlStrCache><c:ptCount val="8"/>{}{}</c:multiLvlStrCache></c:multiLvlStrRef></c:cat>"#,
            level(&inner),
            level(&[(0, "North"), (4, "South")])
        );
        drawn(
            &chart_xml(
                2,
                COLUMNS,
                &categories,
                &[3.0, 1.0, 4.0, 1.0, 5.0, 9.0, 2.0, 6.0],
                18,
            ),
            None,
        )
        .1
    };
    let (short, long) = (drawn_with_names("W"), drawn_with_names("Wwwwwww"));
    assert!(!short.contains("rotate(-90deg"), "{short}");
    assert_eq!(long.matches("rotate(-90deg").count(), 8, "{long}");
    assert!(plot_foot(&short) - plot_foot(&long) > 50.0);
}

/// The `dx` and `dy` that the markup places the label `text` at.
fn label_place(source: &str, text: &str) -> (f64, f64) {
    let line: &str = source
        .lines()
        .find(|line| has_label(line, text))
        .unwrap_or_else(|| panic!("no {text}: {source}"));
    let after = |key: &str| -> f64 {
        let rest: &str = &line[line.find(key).expect("placed") + key.len()..];
        rest[..rest.find("pt").expect("points")].parse().unwrap()
    };
    (after("dx: "), after("dy: "))
}

/// PowerPoint counts the units from the end the file states, not from zero.
#[test]
fn a_stated_end_carries_the_ticks() {
    let scaled = |values: &[f64], end: &str| {
        let named: Vec<&str> = ["A", "B", "C"][..values.len()].to_vec();
        let xml: String = chart_xml(2, COLUMNS, &names(&named), values, 10).replace(
            "</c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/>",
            &format!("{end}</c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/>"),
        );
        drawn(&xml, None).1
    };
    let source = scaled(&[5.0, 60.0, 90.0], r#"<c:max val="95"/>"#);
    for text in ["-5", "5", "95"] {
        assert!(has_label(&source, text), "{text}: {source}");
    }
    assert!(!has_label(&source, "0") && !has_label(&source, "90"));

    let source = scaled(&[-40.0, 60.0, 90.0], r#"<c:min val="-45"/>"#);
    for text in ["-45", "-5", "115"] {
        assert!(has_label(&source, text), "{text}: {source}");
    }
    let source = scaled(&[500.0, 560.0, 640.0], r#"<c:min val="480"/>"#);
    for text in ["480", "500", "660"] {
        assert!(has_label(&source, text), "{text}: {source}");
    }
    assert!(!has_label(&source, "680") && !has_label(&source, "700"));
    // The axis ends beside the data also where the unit fits its start.
    let source = scaled(&[100.5, 100.8, 101.0], r#"<c:min val="100"/>"#);
    assert!(has_label(&source, "101.2"), "{source}");
    assert!(!has_label(&source, "101.4") && !has_label(&source, "120"));
    // A multiple of the unit moves nothing.
    let source = scaled(&[5.0, 60.0, 95.0], r#"<c:max val="100"/>"#);
    assert!(has_label(&source, "0") && has_label(&source, "100"));
}

fn legend(place: &str, layout: &str) -> String {
    format!(
        r#"</c:plotArea><c:legend><c:legendPos val="{place}"/>{layout}<c:overlay val="0"/></c:legend>"#
    )
}

/// Clustered bars run up the plot, so their legend lists the last one first,
/// in a row below the plot too.
#[test]
fn a_row_of_clustered_bars_lists_the_last_first() {
    let listed = |family| {
        let one: String = chart_xml(2, family, &names(&["A", "B"]), &[3.0, 9.0], 10);
        let from: usize = one.find("<c:ser>").unwrap();
        let to: usize = one.find("</c:ser>").unwrap() + "</c:ser>".len();
        let named = |at: usize, name: &str| {
            one[from..to]
                .replace(
                    r#"<c:order val="0"/>"#,
                    &format!(r#"<c:order val="{at}"/><c:tx><c:v>{name}</c:v></c:tx>"#),
                )
                .replace(
                    r#"<c:idx val="0"/><c:order"#,
                    &format!(r#"<c:idx val="{at}"/><c:order"#),
                )
        };
        let xml: String = format!(
            "{}{}{}{}",
            &one[..from],
            named(0, "Early"),
            named(1, "Late"),
            &one[to..]
        )
        .replace("</c:plotArea>", &legend("b", ""));
        let (_, source) = drawn(&xml, None);
        label_place(&source, "Early").0 < label_place(&source, "Late").0
    };
    assert!(listed(COLUMNS));
    assert!(!listed(BARS));

    // Its trendline stays behind the series.
    let xml: String = chart_xml(2, BARS, &names(&["A", "B"]), &[3.0, 9.0], 10)
        .replace(
            "<c:cat>",
            r#"<c:trendline><c:name>Trend</c:name><c:trendlineType val="linear"/></c:trendline><c:cat>"#,
        )
        .replace(
            r#"<c:order val="0"/>"#,
            r#"<c:order val="0"/><c:tx><c:v>Series</c:v></c:tx>"#,
        )
        .replace("</c:plotArea>", &legend("b", ""));
    let (_, source) = drawn(&xml, None);
    assert!(label_place(&source, "Series").0 < label_place(&source, "Trend").0);
}

const PIE: (&str, &str) = ("pieChart", "");

/// A legend's box holds as many rows as fit, a name of two lines taking less
/// than two of them; the pie makes room for the names unbroken.
#[test]
fn a_stated_legend_box_holds_rows_of_two_lines() {
    let layout = r#"<c:layout><c:manualLayout><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.02"/><c:y val="0.2"/><c:w val="0.3"/><c:h val="0.5"/></c:manualLayout></c:layout>"#;
    let long = "A rather long name indeed";
    let all: [&str; 9] = [long, "Bb", "Cc", "Dd", "Ee", "Ff", "Gg", "Hh", "Ii"];
    let xml = |layout: &str| {
        chart_xml(2, PIE, &names(&all), &[9.0; 9], 14)
            .replace("</c:plotArea>", &legend("l", layout))
    };
    let (_, source) = drawn(&xml(layout), None);
    // 160pt: five rows of 32pt, for two lines of 14pt need more than 29.
    assert!(
        has_label(&source, "Ee") && !has_label(&source, "Ff"),
        "{source}"
    );
    let edge = |source: &str| -> f64 {
        source
            .lines()
            .filter(|line| line.contains("curve.cubic"))
            .filter_map(|line| {
                let rest: &str = line.split("curve.move((").nth(1)?;
                rest.split("pt").next()?.parse::<f64>().ok()
            })
            .fold(f64::MAX, f64::min)
    };
    let (_, free) = drawn(&xml(""), None);
    assert!((edge(&source) - edge(&free)).abs() < 0.01, "{source}");
}

/// The dots of a cut label reach past the place where a whole one ends.
#[test]
fn the_dots_of_a_cut_upright_label_hang_over() {
    let upright = r#"<c:txPr><a:bodyPr rot="-5400000" vert="horz"/><a:p><a:pPr><a:defRPr sz="1800"/></a:pPr></a:p></c:txPr><c:crossAx val="2"/>"#;
    let long = "An immensely long category name that no chart could ever show in full";
    let layout = r#"<c:layout><c:manualLayout><c:layoutTarget val="inner"/><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.1"/><c:y val="0.05"/><c:w val="0.8"/><c:h val="0.6"/></c:manualLayout></c:layout>"#;
    let xml: String = chart_xml(2, COLUMNS, &names(&[long, "Bb"]), &[3.0, 9.0], 18)
        .replace(r#"<c:crossAx val="2"/>"#, upright)
        .replacen("<c:layout/>", layout, 1);
    let (_, source) = drawn(&xml, None);
    let line = source.lines().find(|line| line.contains('…')).expect("cut");
    let cut: &str = line.rsplit_once("[").unwrap().1.split(']').next().unwrap();
    // The label ends as far up as its box is wide; a full stop of three dots
    // is as wide as the text is high.
    let end = |text: &str| -> f64 {
        let line: &str = source.lines().find(|line| has_label(line, text)).unwrap();
        let width: &str = line.split("box(width: ").nth(1).unwrap();
        let width: f64 = width.split("pt").next().unwrap().parse().unwrap();
        label_place(&source, text).1 - width
    };
    let hang: f64 = end("Bb") - end(cut);
    assert!((hang - 18.0).abs() < 0.1, "{hang}: {line}");
}

/// A 3-D chart in perspective, its series one behind another.
fn in_perspective(pt: u32, turn: u32) -> String {
    in_perspective_with(pt, turn, "<c:cat>")
}

/// [`in_perspective`] with `extra` before the categories.
fn in_perspective_with(pt: u32, turn: u32, extra: &str) -> String {
    let view: String = format!(
        r#"<c:view3D><c:rotX val="15"/><c:rotY val="{turn}"/><c:rAngAx val="0"/><c:perspective val="30"/></c:view3D><c:plotArea><c:layout><c:manualLayout><c:layoutTarget val="inner"/><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.1"/><c:y val="0.1"/><c:w val="0.7"/><c:h val="0.7"/></c:manualLayout></c:layout>"#
    );
    let xml: String = chart_xml(
        2,
        (
            "bar3DChart",
            r#"<c:barDir val="col"/><c:grouping val="standard"/>"#,
        ),
        &names(&["Ca", "Cb", "Cc", "Cd"]),
        &[4.3, 2.5, 3.5, 4.5],
        pt,
    )
    .replace("<c:plotArea><c:layout/>", &view)
    .replace("<c:cat>", extra);
    drawn(&xml, None).1
}

/// The viewer stands where the box fills the plot area, seen at half the field
/// the file states, and looks at the area's middle.
#[test]
fn a_box_in_perspective_fills_the_plot_area() {
    let source = in_perspective(10, 20);
    let points: Vec<(f64, f64)> = source
        .lines()
        .filter(|line| line.contains("curve(stroke: 0.75pt"))
        .flat_map(|line| line.split('(').skip(1))
        .filter_map(|part| {
            let (x, y) = part.split_once("pt, ")?;
            Some((x.parse().ok()?, y.split("pt").next()?.parse().ok()?))
        })
        .collect();
    let most = |pick: fn(&(f64, f64)) -> f64| points.iter().map(pick).fold(f64::MIN, f64::max);
    let least = |pick: fn(&(f64, f64)) -> f64| points.iter().map(pick).fold(f64::MAX, f64::min);
    let (left, right) = (least(|at| at.0), most(|at| at.0));
    let (top, foot) = (least(|at| at.1), most(|at| at.1));
    // The plot area runs from 48 to 384 and from 32 to 256.
    assert!(
        left > 40.0 && right < 390.0 && top > 32.0 && foot < 262.0,
        "{left} {right} {top} {foot}"
    );
    let filled: f64 = ((right - left) / 336.0).max((foot - top) / 224.0);
    assert!(filled > 0.9, "{left} {right} {top} {foot}");
}

/// A label stands on the bar the turned box shows, not where a flat plot would
/// have it, a step of one value as high as the next.
#[test]
fn labels_follow_the_bars_of_a_turned_box() {
    let labels = r#"<c:dLbls><c:showVal val="1"/></c:dLbls><c:cat>"#;
    let steps = |turn: u32| {
        let source = in_perspective_with(10, turn, labels);
        let at = |text: &str| label_place(&source, text).1;
        (at("2.5") - at("3.5"), at("3.5") - at("4.5"))
    };
    // Seen from the side, bars nearer the viewer look taller.
    let (first, second) = steps(20);
    assert!(first > 5.0 && second > 5.0, "{first} {second}");
    assert!((first - second).abs() > 0.5, "{first} {second}");
}

/// Under a sloping axis a label hangs lower the wider it is.
#[test]
fn labels_clear_a_sloping_axis() {
    let gap = |turn| {
        let source = in_perspective(18, turn);
        label_place(&source, "Cd").1 - label_place(&source, "Ca").1
    };
    assert!(gap(0).abs() < 0.01, "{}", gap(0));
    assert!(gap(20) > 10.0, "{}", gap(20));
}

/// A percentage of the height measures lying bars along the width.
#[test]
fn a_height_percentage_narrows_lying_3d_bars() {
    let width = |percent: &str| {
        let xml: String = chart_xml(
            2,
            ("bar3DChart", r#"<c:barDir val="bar"/><c:grouping val="clustered"/>"#),
            &names(&["Ca", "Cb"]),
            &[4.0, 10.0],
            10,
        )
        .replace(
            "<c:plotArea>",
            &format!(r#"<c:view3D><c:rotX val="15"/>{percent}<c:rotY val="20"/><c:rAngAx val="1"/></c:view3D><c:plotArea>"#),
        );
        let (_, source) = drawn(&xml, None);
        label_place(&source, "10").0 - label_place(&source, "0").0
    };
    assert!(width(r#"<c:hPercent val="60"/>"#) < 0.7 * width(""));
}

/// Hidden category labels leave the value axis the unit it has with them.
#[test]
fn hidden_category_labels_keep_the_unit() {
    let shown: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[12.0, 32.0], 32);
    let hidden: String = shown.replacen(
        r#"<c:tickLblPos val="nextTo"/>"#,
        r#"<c:tickLblPos val="none"/>"#,
        1,
    );
    let count = |xml: &str| {
        let (_, source) = drawn(xml, None);
        (0..=8)
            .filter(|at| has_label(&source, &(at * 5).to_string()))
            .count()
    };
    assert_eq!(count(&shown), count(&hidden));
}

/// Labels outside a pie stand off by a share of its radius.
#[test]
fn labels_stand_off_a_pie_by_a_share_of_its_radius() {
    let labels = r#"<c:dLbls><c:dLblPos val="outEnd"/><c:showVal val="1"/></c:dLbls><c:cat>"#;
    let xml: String = chart_xml(2, PIE, &names(&["A", "B"]), &[7.0, 7.0], 10)
        .replacen("<c:cat>", labels, 1)
        .replace(r#"<c:v>7</c:v>"#, r#"<c:v>50</c:v>"#);
    let source: String = drawn(&xml, None).1;
    // The first half's label stands right of the pie: a radius of 129 and a
    // twentieth past the chart's middle, and half its own width of 16.
    let line = source.lines().find(|line| has_label(line, "50")).unwrap();
    let width: f64 = line
        .split("width: ")
        .nth(1)
        .unwrap()
        .split("pt")
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let middle: f64 = label_place(line, "50").0 + width / 2.0;
    assert!(
        (middle - (240.0 + 1.05 * 129.0 + 8.0)).abs() < 1.0,
        "{line}"
    );
}

/// The runs of a title that look different keep their looks, and those of a
/// title of one look are set as one string.
#[test]
fn a_titles_runs_keep_their_looks() {
    let titled = |second: &str| {
        let title: String = format!(
            r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:rPr sz="2000" b="1"/><a:t>Large</a:t></a:r><a:r><a:rPr {second}/><a:t>small</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#
        );
        let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[3.0, 9.0], 10)
            .replace(r#"<c:autoTitleDeleted val="1"/>"#, &title);
        drawn(&xml, None).1
    };
    let mixed = titled(r#"sz="900" b="0" i="1" u="sng""#);
    let run = |text: &str| mixed.lines().find(|line| has_label(line, text));
    assert!(run("Large").unwrap().contains("20pt"), "{mixed}");
    let small: &str = run("small").unwrap();
    assert!(small.contains("9pt") && small.contains("italic"), "{small}");
    assert!(has_label(&titled(r#"sz="2000" b="1""#), "Largesmall"));

    // PowerPoint kerns the pieces of a title as it does a plain one.
    assert!(small.contains("kerning: true"), "{small}");

    // A field prints the text the file keeps for it, in its line's look
    // whatever its own paragraph properties say.
    let field = r#"<a:rPr sz="900"/><a:t>small</a:t></a:r><a:fld id="{1}" type="CELLRANGE"><a:rPr i="1"/><a:pPr><a:defRPr sz="700"/></a:pPr><a:t>Q&amp;A</a:t></a:fld><a:r><a:rPr/><a:t>last</a:t></a:r></a:p>"#;
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[3.0, 9.0], 10).replace(
        r#"<c:autoTitleDeleted val="1"/>"#,
        &format!(
            r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:pPr><a:defRPr sz="2200"/></a:pPr><a:r>{field}</c:rich></c:tx><c:overlay val="0"/></c:title>"#
        ),
    );
    let source: String = drawn(&xml, None).1;
    for text in ["Q&A", "last"] {
        let line: Option<&str> = source.lines().find(|line| has_label(line, text));
        assert!(line.is_some_and(|line| line.contains("22pt")), "{source}");
    }
}

/// A title is kerned from the size its `kern` gives, and never at zero.
#[test]
fn a_title_is_kerned_from_its_stated_size() {
    let titled = |kern: &str| {
        let title: String = format!(
            r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:pPr><a:defRPr sz="2000" {kern}/></a:pPr><a:r><a:t>Wave</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#
        );
        let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[3.0, 9.0], 10)
            .replace(r#"<c:autoTitleDeleted val="1"/>"#, &title);
        drawn(&xml, None).1
    };
    for kern in ["", r#"kern="1200""#] {
        assert!(titled(kern).contains("kerning: true)[Wave]"));
    }
    for kern in [r#"kern="0""#, r#"kern="4800""#] {
        assert!(titled(kern).contains("kerning: false)[Wave]"));
    }
}

/// Labels print the texts of the cells the file names for them.
#[test]
fn labels_print_the_cells_they_name() {
    let range = r#"<c:extLst><c:ext uri="{02D57815-91ED-43cb-92C2-25804820EDAC}" xmlns:c15="http://schemas.microsoft.com/office/drawing/2012/chart"><c15:datalabelsRange><c15:f>S!$A$1:$A$2</c15:f><c15:dlblRangeCache><c:ptCount val="2"/><c:pt idx="0"><c:v>First</c:v></c:pt><c:pt idx="1"><c:v>Second</c:v></c:pt></c15:dlblRangeCache></c15:datalabelsRange></c:ext></c:extLst></c:ser>"#;
    let shown = r#"<c:dLbls><c:showVal val="0"/><c:extLst><c:ext uri="{CE6537A1-D6FC-4f65-9D91-7224C49458BB}" xmlns:c15="http://schemas.microsoft.com/office/drawing/2012/chart"><c15:showDataLabelsRange val="1"/></c:ext></c:extLst></c:dLbls><c:cat>"#;
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[3.0, 9.0], 10)
        .replacen("<c:cat>", shown, 1)
        .replace("</c:ser>", range);
    let source: String = drawn(&xml, None).1;
    assert!(has_label(&source, "First") && has_label(&source, "Second"));

    // So does a field that names one cell, with every character of its text.
    let field = r#"<c:dLbls><c:dLbl><c:idx val="0"/><c:tx><c:rich><a:bodyPr/><a:p><a:fld id="{AB}" type="CELLREF"><a:rPr/><a:t>[CELLREF]</a:t></a:fld></a:p></c:rich></c:tx><c:showVal val="1"/><c:extLst><c:ext uri="{CE6537A1-D6FC-4f65-9D91-7224C49458BB}" xmlns:c15="http://schemas.microsoft.com/office/drawing/2012/chart"><c15:dlblFieldTable><c15:dlblFTEntry><c15:txfldGUID>{AB}</c15:txfldGUID><c15:f>S!$A$1</c15:f><c15:dlblFieldTableCache><c:ptCount val="1"/><c:pt idx="0"><c:v>R&amp;D &lt; &#50;5</c:v></c:pt></c15:dlblFieldTableCache></c15:dlblFTEntry></c15:dlblFieldTable></c:ext></c:extLst></c:dLbl><c:showVal val="1"/></c:dLbls><c:cat>"#;
    let xml: String =
        chart_xml(2, COLUMNS, &names(&["A", "B"]), &[3.0, 9.0], 10).replacen("<c:cat>", field, 1);
    let source: String = drawn(&xml, None).1;
    assert!(
        has_label(&source, "R&D < 25") || has_label(&source, "R&D \\< 25"),
        "{source}"
    );
}

/// The spaces a number format keeps beside a value are printed.
#[test]
fn a_formats_padding_is_printed() {
    let formatted = |code: &str| {
        let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[3.0, 9.0], 10).replace(
            r#"<c:axPos val="l"/><c:majorGridlines/>"#,
            &format!(
                r#"<c:axPos val="l"/><c:majorGridlines/><c:numFmt formatCode="{code}" sourceLinked="0"/>"#
            ),
        );
        drawn(&xml, None).1
    };
    let right = |source: &str| label_place(source, "A").0;
    let plain: String = formatted("0");
    let padded: String = formatted("0_)");
    assert!(has_label(&plain, "10"));
    // The plot begins further right by the space.
    assert!(right(&padded) > right(&plain) + 0.5);

    // Each `?` holds a place for a digit, and is a space where there is none.
    let labelled = |code: &str, value: f64| {
        let labels = format!(
            r#"<c:dLbls><c:numFmt formatCode="{code}" sourceLinked="0"/><c:showVal val="1"/></c:dLbls><c:cat>"#
        );
        let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[value, 9.0], 10)
            .replace("<c:cat>", &labels);
        drawn(&xml, None).1
    };
    for (code, value, printed) in [
        ("??0_)", 123.0, "123"),
        ("??0_)", 45.0, "\u{a0}45"),
        // Two sections alike are two, and the second prints no sign.
        ("??0;??0", -62.0, "\u{a0}62"),
        ("??0;-??0", -62.0, "-\u{a0}62"),
        ("??0", -62.0, "-\u{a0}62"),
        ("???0", 6.0, "\u{a0}\u{a0}\u{a0}6"),
        ("?,??0_)", 62.0, "\u{a0}\u{a0}\u{a0}62"),
        ("?,??0_)", 1234.0, "1,234"),
        ("?,??0_)", -450.0, "-\u{a0}\u{a0}450"),
        ("$??0", 45.0, "$\u{a0}45"),
        ("0.0??", 4.5, "4.5"),
        ("0.0??", 0.125, "0.125"),
        ("_-£* #,##0_-", 1234.0, "\u{a0}£1,234"),
        (
            "_(* #,##0_);_(* \\(#,##0\\);_(* &quot;-&quot;??_);_(@_)",
            0.0,
            "\u{a0}-",
        ),
        (
            "_(* #,##0_);_(* \\(#,##0\\);_(* &quot;-&quot;??_);_(@_)",
            -450.0,
            "\u{a0}(450)",
        ),
    ] {
        let source: String = labelled(code, value);
        let escaped: String = printed.replace('$', "\\$");
        assert!(
            has_label(&source, printed) || has_label(&source, &escaped),
            "{code}, {value}: {source}"
        );
    }
}

/// Values below zero do not add to what a stack reaches above it.
#[test]
fn a_stacks_end_counts_the_positive_values() {
    let stacked = (
        "barChart",
        r#"<c:barDir val="col"/><c:grouping val="stacked"/>"#,
    );
    let one: String = chart_xml(2, stacked, &names(&["A", "B"]), &[30.0, 90.0], 10);
    let from: usize = one.find("<c:ser>").unwrap();
    let to: usize = one.find("</c:ser>").unwrap() + "</c:ser>".len();
    let below: String = one[from..to]
        .replace(r#"val="0"/>"#, r#"val="1"/>"#)
        .replace("<c:v>30<", "<c:v>-80<")
        .replace("<c:v>90<", "<c:v>-80<");
    let source: String = drawn(&format!("{}{below}{}", &one[..to], &one[to..]), None).1;
    assert!(has_label(&source, "100") && has_label(&source, "-100"));
    assert!(!has_label(&source, "120"));
}

/// Lines stacked over columns run at their sums, on the columns' axis.
#[test]
fn lines_stacked_over_columns_add_up() {
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[30.0, 90.0], 10);
    let line = |grouping: &str| {
        let series = |at: u32| {
            format!(
                r#"<c:ser><c:idx val="{at}"/><c:order val="{at}"/>{}</c:ser>"#,
                values("val", &[40.0, 20.0])
            )
        };
        let lines: String = format!(
            r#"</c:barChart><c:lineChart><c:grouping val="{grouping}"/>{}{}<c:axId val="1"/><c:axId val="2"/></c:lineChart>"#,
            series(1),
            series(2)
        );
        let (chart, source) = drawn(&xml.replace("</c:barChart>", &lines), None);
        assert!(has_label(&source, "0"), "{source}");
        let line = chart.unwrap().series[2].clone();
        // What tables, labels and error bars print stays as stated.
        assert_eq!(line.values, [40.0, 20.0]);
        line.drawn_values().collect::<Vec<f64>>()
    };
    assert_eq!(line("standard"), [40.0, 20.0]);
    assert_eq!(line("stacked"), [80.0, 40.0]);
    assert_eq!(line("percentStacked"), [1.0, 1.0]);

    // Columns of much the same height still stand on zero where a line laid
    // over them runs near it.
    let level: String = chart_xml(
        2,
        (
            COLUMNS.0,
            r#"<c:barDir val="col"/><c:grouping val="stacked"/>"#,
        ),
        &names(&["A", "B"]),
        &[88.0, 90.0],
        10,
    );
    let over: String = format!(
        r#"</c:barChart><c:lineChart><c:grouping val="standard"/><c:ser><c:idx val="1"/><c:order val="1"/>{}</c:ser><c:axId val="1"/><c:axId val="2"/></c:lineChart>"#,
        values("val", &[1.0, 1.0])
    );
    assert!(!has_label(&drawn(&level, None).1, "0"));
    assert!(has_label(
        &drawn(&level.replace("</c:barChart>", &over), None).1,
        "0"
    ));
}

/// The series of [`chart_xml`] again as series `at`, with other values.
fn series_beside(xml: &str, at: usize, replaced: &[f64], extra: &str) -> String {
    let from: usize = xml.find("<c:ser>").unwrap();
    let to: usize = xml.find("</c:ser>").unwrap() + "</c:ser>".len();
    let of: usize = xml[from..to].find("<c:val>").unwrap();
    xml[from..from + of]
        .replace(r#"val="0"/>"#, &format!(r#"val="{at}"/>"#))
        .replace("<c:cat>", &format!("{extra}<c:cat>"))
        + &values("val", replaced)
        + "</c:ser>"
}

/// Two series of a family that stacks by `grouping`.
fn stacked_pair(tag: &str, grouping: &str, one: &[f64], two: &[f64]) -> String {
    let direction: &str = if tag == "barChart" {
        r#"<c:barDir val="col"/>"#
    } else {
        ""
    };
    let head: String = format!(r#"{direction}<c:grouping val="{grouping}"/>"#);
    let xml: String = chart_xml(2, (tag, &head), &names(&["A", "B", "C", "D"]), one, 10);
    let second: String = series_beside(&xml, 1, two, "");
    xml.replacen("</c:ser>", &format!("</c:ser>{second}"), 1)
}

/// The ends of the value axis, by the labels it prints: `high` and `low`, and
/// not the next ones.
fn axis_ends(source: &str, printed: [&str; 2], beyond: [&str; 2]) {
    for tick in printed {
        assert!(has_label(source, tick), "no {tick}: {source}");
    }
    for tick in beyond {
        assert!(!has_label(source, tick), "{tick}: {source}");
    }
}

/// Stacked lines and areas reach as far as their running sums do, up and
/// down, while bars pile what is below zero apart. As PowerPoint and Excel
/// draw them.
#[test]
fn stacked_lines_reach_their_running_sums() {
    let (one, two) = ([20.0, -30.0, 40.0, 10.0], [20.0, 70.0, -60.0, 30.0]);
    for tag in ["lineChart", "areaChart"] {
        // The sums are 20..40 above zero and -20 and -30 below it.
        let source = drawn(&stacked_pair(tag, "stacked", &one, &two), None).1;
        axis_ends(&source, ["50", "-40"], ["60", "-60"]);
    }
    let source = drawn(&stacked_pair("barChart", "stacked", &one, &two), None).1;
    axis_ends(&source, ["80", "-80"], ["100", "-100"]);
}

/// A 100% axis goes no further than its data does, and below zero with it.
#[test]
fn a_share_axis_reaches_below_zero() {
    let xml = stacked_pair(
        "barChart",
        "percentStacked",
        &[60.0, 30.0, 40.0, 30.0],
        &[-40.0, 70.0, 60.0, 30.0],
    );
    let source = drawn(&xml, None).1;
    axis_ends(&source, ["100%", "-40%"], ["120%", "-60%"]);
}

/// The bounds a 100% stacked chart's axis states are fractions of a whole.
#[test]
fn a_share_axis_takes_its_stated_bounds_as_fractions() {
    let bounded = |bounds: &str| {
        let xml = stacked_pair("barChart", "percentStacked", &[3.0; 4], &[1.0; 4]);
        let at: usize = xml.find("<c:valAx>").unwrap();
        let axis: String = xml[at..].replacen(
            r#"<c:orientation val="minMax"/>"#,
            &format!(r#"<c:orientation val="minMax"/>{bounds}"#),
            1,
        );
        drawn(&format!("{}{axis}", &xml[..at]), None).1
    };
    axis_ends(
        &bounded(r#"<c:max val="1"/>"#),
        ["100%", "10%"],
        ["1%", "110%"],
    );
    axis_ends(
        &bounded(r#"<c:max val="0.6"/>"#),
        ["60%", "10%"],
        ["1%", "70%"],
    );
}

/// What is laid over 100% stacked columns counts a whole as they do: shares
/// run up to 100%, and a line's own numbers stand on a scale of theirs.
#[test]
fn lines_over_a_100_percent_stack_share_its_scale() {
    let edited = |grouping: &str, second: bool, edit: fn(String) -> String| {
        let xml = stacked_pair("barChart", "percentStacked", &[3.0; 4], &[1.0; 4]);
        let ids: [u8; 2] = if second { [3, 4] } else { [1, 2] };
        let lines: String = format!(
            r#"</c:barChart><c:lineChart><c:grouping val="{grouping}"/>{}{}<c:axId val="{}"/><c:axId val="{}"/></c:lineChart>"#,
            series_beside(&xml, 2, &[25.0, 10.0, 35.0, 20.0], ""),
            series_beside(&xml, 3, &[15.0, 30.0, 5.0, 20.0], ""),
            ids[0],
            ids[1],
        );
        let axes: String = if second {
            let at: usize = xml.find("<c:catAx>").unwrap();
            let to: usize = xml.find("</c:plotArea>").unwrap();
            xml[at..to]
                .replace(r#"<c:axId val="1"/>"#, r#"<c:axId val="3"/>"#)
                .replace(r#"<c:axId val="2"/>"#, r#"<c:axId val="4"/>"#)
                .replace(r#"<c:crossAx val="2"/>"#, r#"<c:crossAx val="4"/>"#)
                .replace(r#"<c:crossAx val="1"/>"#, r#"<c:crossAx val="3"/>"#)
                .replacen(r#"<c:delete val="0"/>"#, r#"<c:delete val="1"/>"#, 1)
                .replace(r#"<c:axPos val="l"/>"#, r#"<c:axPos val="r"/>"#)
                + "</c:plotArea>"
        } else {
            "</c:plotArea>".to_string()
        };
        let xml: String = (xml.replace("</c:barChart>", &lines)).replace("</c:plotArea>", &axes);
        let (chart, source) = drawn(&edit(xml), None);
        let top: Vec<f64> = chart.unwrap().series[3].drawn_values().collect();
        (top, source)
    };
    let over = |grouping: &str, second: bool| edited(grouping, second, |xml| xml);
    for second in [false, true] {
        let (top, source) = over("percentStacked", second);
        assert_eq!(top, [100.0; 4]);
        axis_ends(&source, ["100%", "0%"], ["1%", "120%"]);
    }
    // The columns' axis runs on to the line, with no more room above it.
    let (_, source) = over("standard", false);
    axis_ends(&source, ["3500%", "500%"], ["4000%", "100%"]);
    let (_, source) = over("stacked", true);
    axis_ends(&source, ["45", "100%"], ["50", "4500%"]);
    // Linked to its source, that scale prints the lines' own format.
    let (_, source) = edited("stacked", true, |xml| {
        xml.replace(
            "<c:numCache>",
            "<c:numCache><c:formatCode>0.00</c:formatCode>",
        )
        .replace(
            r#"<c:axPos val="r"/><c:majorGridlines/>"#,
            r#"<c:axPos val="r"/><c:numFmt formatCode="0.0" sourceLinked="1"/>"#,
        )
    });
    axis_ends(&source, ["45.00", "100%"], ["45.0", "45"]);
}

/// An axis starts near its data only where all of it lies high: a stack's
/// pieces below zero count, and so do the sums a line falls to.
#[test]
fn a_narrow_band_takes_in_what_a_stack_loses() {
    let high = [95.0, 97.0, 98.0, 100.0];
    let ends = |tag: &str, two: &[f64], printed, beyond| {
        let source = drawn(&stacked_pair(tag, "stacked", &high, two), None).1;
        axis_ends(&source, printed, beyond);
    };
    let (deep, slight) = ([-50.0, -40.0, -50.0, -45.0], [-3.0, -4.0, -2.0, -5.0]);
    ends("barChart", &deep, ["120", "-60"], ["101", "92"]);
    ends("barChart", &slight, ["120", "-20"], ["101", "92"]);
    for tag in ["lineChart", "areaChart"] {
        ends(tag, &deep, ["120", "0"], ["101", "92"]);
        // The sums run from 92 to 96, half a span of eight above 88.
        ends(tag, &slight, ["102", "88"], ["101", "0"]);
    }
}

/// A stacked bar is negative by its own value, wherever the axis crosses, and
/// one whose foot is off the plot grows from the plot's edge.
#[test]
fn a_stacked_bar_grows_by_its_own_value() {
    let placed = |crossing: &str, position: &str, bounds: &str| {
        let labels: String = format!(
            r#"<c:invertIfNegative val="1"/><c:dLbls><c:dLblPos val="{position}"/><c:showVal val="1"/></c:dLbls><c:cat>"#
        );
        let xml: String = stacked_pair("barChart", "stacked", &[31.0; 4], &[69.0; 4])
            .replace("<c:cat>", &labels)
            .replacen(r#"<c:crosses val="autoZero"/>"#, crossing, 1);
        let at: usize = xml.find("<c:valAx>").unwrap();
        let axis: String = xml[at..].replacen(
            r#"<c:orientation val="minMax"/>"#,
            &format!(r#"<c:orientation val="minMax"/>{bounds}"#),
            1,
        );
        drawn(&format!("{}{axis}", &xml[..at]), None).1
    };
    let zero = r#"<c:crosses val="autoZero"/>"#;
    let half = r#"<c:crossesAt val="50"/>"#;
    for (position, high) in [("inEnd", true), ("inBase", false)] {
        for crossing in [zero, half] {
            let source = placed(crossing, position, "");
            assert!(!source.contains("fill: white"), "{source}");
            // The label is inside the bar, below its end at 31 or above its
            // foot at 0.
            let at = |text: &str| label_place(&source, text).1;
            let value: f64 = 20.0 * (1.0 + (at("20") - at("31")) / (at("20") - at("40")));
            let inside = if high { 22.0..30.5 } else { 0.5..9.0 };
            assert!(inside.contains(&value), "{position}, {crossing}: {value}");
        }
    }
    let cut = |position| {
        let bounds = r#"<c:max val="120"/><c:min val="40"/>"#;
        placed(r#"<c:crosses val="min"/>"#, position, bounds)
    };
    // 69 stands on 31, and so runs from the foot of the plot at 40 to 100.
    let foot: f64 = label_place(&cut("inBase"), "69").1;
    let middle: f64 = label_place(&cut("ctr"), "69").1;
    let tip: f64 = label_place(&cut("inEnd"), "69").1;
    let floor: f64 = label_place(&cut("ctr"), "40").1;
    assert!(
        (8.0..11.0).contains(&(floor - foot)),
        "{floor}, {foot}, {middle}, {tip}"
    );
    assert!((middle - (foot + tip) / 2.0).abs() < 0.1);
    // 31 ends below the plot, and its label hangs from the edge.
    assert!(label_place(&cut("inBase"), "31").1 > foot + 15.0);
    // However far it ends, the label stays in the chart, 320pt high.
    let cut_off: f64 = label_place(&cut("inEnd"), "31").1;
    assert!((floor + 10.0..floor + 20.0).contains(&cut_off), "{cut_off}");
}

/// The table under a chart prints the numbers of lines that stack, and lists
/// a stack from its top down.
#[test]
fn a_data_table_prints_the_stated_numbers() {
    let xml = chart_xml(
        2,
        COLUMNS,
        &names(&["A", "B", "C", "D"]),
        &[31.0, 41.0, 21.0, 51.0],
        10,
    );
    let lines: String = format!(
        r#"</c:barChart><c:lineChart><c:grouping val="stacked"/>{}{}<c:axId val="1"/><c:axId val="2"/></c:lineChart>"#,
        series_beside(&xml, 1, &[25.0, 11.0, 35.0, 22.0], ""),
        series_beside(&xml, 2, &[16.0, 29.0, 6.0, 19.0], ""),
    );
    let table = r#"<c:dTable><c:showHorzBorder val="1"/><c:showVertBorder val="1"/><c:showOutline val="1"/><c:showKeys val="1"/></c:dTable></c:plotArea>"#;
    let source = drawn(
        &xml.replace("</c:barChart>", &lines)
            .replace("</c:plotArea>", table),
        None,
    )
    .1;
    let row = |text: &str| label_place(&source, text).1;
    assert!(!has_label(&source, "41") || row("41") < row("29"));
    assert!(row("16") < row("25") && row("29") < row("11"), "{source}");
}

/// A trendline follows the heights stacked lines are drawn at, and error bars
/// hang from them by amounts of the series' own numbers.
#[test]
fn what_hangs_from_a_stacked_line_starts_at_its_height() {
    let extra = r#"<c:trendline><c:trendlineType val="linear"/><c:dispRSqr val="0"/><c:dispEq val="1"/></c:trendline><c:errBars><c:errDir val="y"/><c:errBarType val="both"/><c:errValType val="percentage"/><c:noEndCap val="1"/><c:val val="20"/></c:errBars>"#;
    let xml = chart_xml(
        2,
        ("lineChart", r#"<c:grouping val="stacked"/>"#),
        &names(&["A", "B", "C", "D"]),
        &[25.0, 10.0, 35.0, 20.0],
        10,
    );
    let second: String = series_beside(&xml, 1, &[15.0, 30.0, 5.0, 20.0], extra);
    let source = drawn(
        &xml.replacen("</c:ser>", &format!("</c:ser>{second}"), 1),
        None,
    )
    .1;
    // The sums are all 40, and the tallest bar a fifth of 30 more.
    axis_ends(&source, ["50", "5"], ["55", "60"]);
    assert!(
        has_label(&source, "y \\= 40") || has_label(&source, "y = 40"),
        "{source}"
    );
}

/// Data far above zero starts its axis half its own span below it.
#[test]
fn a_narrow_band_starts_half_its_span_lower() {
    let band = |family: (&str, &str)| {
        let xml = chart_xml(
            2,
            family,
            &names(&["A", "B", "C", "D"]),
            &[100.0, 103.0, 101.0, 106.0],
            10,
        );
        drawn(&xml, None).1
    };
    for family in [COLUMNS, ("lineChart", r#"<c:grouping val="standard"/>"#)] {
        axis_ends(&band(family), ["107", "97"], ["108", "96"]);
    }
    // A stack counts from its first series.
    let source = drawn(
        &stacked_pair(
            "barChart",
            "stacked",
            &[100.0, 101.0, 102.0, 103.0],
            &[10.0; 4],
        ),
        None,
    )
    .1;
    axis_ends(&source, ["115", "90"], ["120", "85"]);
    let source = drawn(
        &stacked_pair(
            "barChart",
            "stacked",
            &[2.0; 4],
            &[100.0, 101.0, 102.0, 103.0],
        ),
        None,
    )
    .1;
    axis_ends(&source, ["120", "0"], ["140", "101"]);
}

/// Labels a chart family states stand for its series without any.
#[test]
fn a_familys_labels_are_its_series_labels() {
    let labels = r#"</c:ser><c:dLbls><c:showVal val="1"/></c:dLbls>"#;
    let xml = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[3.25, 9.5], 10);
    let shown = drawn(&xml.replace("</c:ser>", labels), None).1;
    assert!(has_label(&shown, "3.25") && has_label(&shown, "9.5"));
    let own = r#"<c:dLbls><c:showVal val="0"/></c:dLbls><c:cat>"#;
    let kept = drawn(
        &xml.replace("</c:ser>", labels).replace("<c:cat>", own),
        None,
    )
    .1;
    assert!(!has_label(&kept, "3.25"));
}

/// A legend below the plot spreads its entries over a fifth more than they
/// take, and stands in columns where one row has no room for them.
#[test]
fn a_legends_rows_line_up_in_columns() {
    let listed = |many: usize, name: &str| {
        let one: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[3.0, 9.0], 10);
        let from: usize = one.find("<c:ser>").unwrap();
        let to: usize = one.find("</c:ser>").unwrap() + "</c:ser>".len();
        let series: String = (0..many)
            .map(|at| {
                one[from..to].replace(
                    r#"<c:idx val="0"/><c:order val="0"/>"#,
                    &format!(
                        r#"<c:idx val="{at}"/><c:order val="{at}"/><c:tx><c:v>{name}{at}</c:v></c:tx>"#
                    ),
                )
            })
            .collect();
        let xml: String = format!("{}{series}{}", &one[..from], &one[to..])
            .replace("</c:plotArea>", &legend("b", ""));
        drawn(&xml, None).1
    };
    let row = listed(3, "Name");
    let at = |source: &str, text: &str| label_place(source, text);
    assert_eq!(at(&row, "Name0").1, at(&row, "Name2").1);
    let grid = listed(5, "A rather long name of one series ");
    let named = |at_index: usize| {
        at(
            &grid,
            &format!("A rather long name of one series {at_index}"),
        )
    };
    assert!(named(2).1 > named(0).1 && (named(2).0 - named(0).0).abs() < 0.01);
}

/// The page of an extended chart of one series over `values`, in `style`.
fn extended_drawn(series: &str, values: &[&str], style: &str) -> String {
    let points = |of: &dyn Fn(usize) -> String| -> String {
        (0..values.len())
            .map(|at| format!(r#"<cx:pt idx="{at}">{}</cx:pt>"#, of(at)))
            .collect()
    };
    let count: usize = values.len();
    let kind: &str = if series.contains("treemap") || series.contains("sunburst") {
        "size"
    } else {
        "val"
    };
    let chart = format!(
        r#"<cx:chartSpace xmlns:cx="{EXTENDED}" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><cx:chartData><cx:data id="0"><cx:strDim type="cat"><cx:lvl ptCount="{count}">{}</cx:lvl></cx:strDim><cx:numDim type="{kind}"><cx:lvl ptCount="{count}" formatCode="General">{}</cx:lvl></cx:numDim></cx:data></cx:chartData><cx:chart><cx:plotArea><cx:plotAreaRegion>{series}</cx:plotAreaRegion><cx:axis id="0"><cx:catScaling/><cx:tickLabels/></cx:axis><cx:axis id="1"><cx:valScaling/><cx:majorGridlines/><cx:tickLabels/></cx:axis></cx:plotArea></cx:chart></cx:chartSpace>"#,
        points(&|at| format!("N{at}")),
        points(&|at| values[at].to_string()),
    );
    let style = format!(
        r#"<cs:chartStyle xmlns:cs="http://schemas.microsoft.com/office/drawing/2012/chartStyle" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">{style}</cs:chartStyle>"#
    );
    let deck = with_parts(
        &extended_deck("funnel"),
        &[
            ("ppt/charts/chart1.xml", &chart),
            ("ppt/charts/style1.xml", &style),
        ],
    );
    drawn_with(&deck, &ConvertOptions::default()).1
}

const GREY_LABELS: &str = r#"<cs:dataLabel><cs:fontRef idx="minor"><a:srgbClr val="595959"/></cs:fontRef><cs:defRPr sz="900"/></cs:dataLabel>"#;
const DARK_FUNNEL: &str = r#"<cx:series layoutId="funnel"><cx:spPr><a:solidFill><a:srgbClr val="156082"/></a:solidFill></cx:spPr><cx:dataLabels><cx:visibility value="1"/></cx:dataLabels><cx:dataId val="0"/></cx:series>"#;
const INNER_WATERFALL: &str = r#"<cx:series layoutId="waterfall"><cx:dataLabels pos="inEnd"><cx:visibility value="1"/></cx:dataLabels><cx:dataId val="0"/></cx:series>"#;

/// The line that prints `text`.
fn printing<'a>(source: &'a str, text: &str) -> Option<&'a str> {
    let word = format!("[{text}]");
    source.lines().find(|line| line.contains(&word))
}

/// Measured in Excel: a label inside a column turns light where its middle
/// lies on the column; one that hangs from a lower column keeps its colour.
#[test]
fn a_label_that_misses_its_column_keeps_its_colour() {
    let source = extended_drawn(INNER_WATERFALL, &["1000", "0", "3", "996"], GREY_LABELS);
    for (text, light) in [("1000", true), ("996", true), ("3", false)] {
        let line: &str = printing(&source, text).unwrap_or_else(|| panic!("{text}: {source}"));
        let is_light: bool = line.contains("rgb(254, 254, 254)");
        assert_eq!(is_light, light, "{text}: {line}");
    }
    assert_eq!(source.matches("rgb(254, 254, 254)").count(), 2, "{source}");
}

/// A funnel prints no label that is wider than its bar.
#[test]
fn a_funnels_label_fits_its_bar() {
    let source = extended_drawn(DARK_FUNNEL, &["1000", "300", "2", "0"], GREY_LABELS);
    assert!(printing(&source, "300").is_some(), "{source}");
    assert!(printing(&source, "2").is_none() && printing(&source, "0").is_none());
}

/// Recolouring the labels of very many points copies nothing for each: this
/// took half a minute for 20,000.
#[test]
fn very_many_inner_labels_are_written_in_no_time() {
    let values: Vec<String> = (0..12_000)
        .map(|at| if at % 2 == 0 { "500" } else { "-500" }.to_string())
        .collect();
    let values: Vec<&str> = values.iter().map(String::as_str).collect();
    let from = std::time::Instant::now();
    let source = extended_drawn(INNER_WATERFALL, &values, GREY_LABELS);
    assert!(source.contains("rgb(254, 254, 254)"));
    let waterfall = from.elapsed();
    assert!(waterfall.as_secs() < 30, "{waterfall:?}");
}

/// Sizes at the end of what a number holds, and what is none, leave a treemap
/// and a sunburst without a length that is not finite.
#[test]
fn a_treemap_of_impossible_sizes_is_drawn() {
    for layout in ["treemap", "sunburst"] {
        let series = format!(
            r#"<cx:series layoutId="{layout}"><cx:dataLabels><cx:visibility categoryName="1" value="1"/></cx:dataLabels><cx:dataId val="0"/></cx:series>"#
        );
        for values in [
            &["1e308", "1e308", "1e308"][..],
            &["inf", "1", "NaN"],
            &["-1", "0", "1e-320"],
            &["1e308", "1", "1e-320", "1e-320", "1e300"],
        ] {
            let source = extended_drawn(&series, values, "");
            assert!(
                !source.contains("infpt") && !source.contains("NaNpt"),
                "{layout} {values:?}"
            );
            crate::render::pdf::compile_to_pdf(&source, &[], None, &[], false, false)
                .unwrap_or_else(|error| panic!("{layout} {values:?}: {error}"));
        }
    }
}

/// Measured with PowerPoint's styles 401, 402 and 420 to 422: a part to which
/// the style gives nothing is not drawn, and its text is small and black.
#[test]
fn a_style_without_a_look_draws_the_text_alone() {
    let empty: String = [
        "dataPoint",
        "dataLabel",
        "categoryAxis",
        "valueAxis",
        "gridlineMajor",
    ]
    .iter()
    .map(|part| {
        format!(
            r#"<cs:{part}><cs:lnRef idx="0"/><cs:fillRef idx="0"/><cs:effectRef idx="0"/><cs:fontRef idx="minor"/></cs:{part}>"#
        )
    })
    .collect();
    let labels = r#"<cx:series layoutId="waterfall"><cx:dataLabels pos="outEnd"><cx:visibility value="1"/></cx:dataLabels><cx:dataId val="0"/></cx:series>"#;
    let bare = extended_drawn(labels, &["30", "20"], &empty);
    let bars = |source: &str| {
        (source.lines())
            .filter(|line| line.contains("rect(") && !line.contains("fill: none"))
            .count()
    };
    assert_eq!(bars(&bare), 0, "{bare}");
    for text in ["30", "20", "N0", "N1"] {
        let line: &str = printing(&bare, text).unwrap_or_else(|| panic!("{text}: {bare}"));
        assert!(line.contains("size: 8pt"), "{line}");
    }
    // A style that is silent about a part, or names a look of the theme's,
    // leaves it drawn; so does a colour of the series' own.
    assert_eq!(bars(&extended_drawn(labels, &["30", "20"], "")), 2);
    let own = extended_drawn(DARK_FUNNEL, &["30", "20"], &empty);
    assert_eq!(bars(&own), 2, "{own}");
}

/// The labels whose text `keep` accepts, with their places, top first.
fn labels_where(source: &str, keep: impl Fn(&str) -> bool) -> Vec<(String, (f64, f64))> {
    let mut found: Vec<(String, (f64, f64))> = source
        .lines()
        .filter(|line| line.contains("box(width: "))
        .filter_map(|line| Some(line.rsplit_once('[')?.1.split(']').next()?.to_string()))
        .filter(|text| keep(text))
        .map(|text| {
            let place: (f64, f64) = label_place(source, &text);
            (text, place)
        })
        .collect();
    found.sort_by(|a, b| a.1.1.total_cmp(&b.1.1));
    found
}

const LONG_NAME: &str = "Marketing travel premises consultancy training";

/// A name beside the bars takes the lines its slot is high, and is cut after
/// a whole word.
#[test]
fn a_name_beside_bars_is_cut_after_a_word() {
    let xml: String = chart_xml(2, BARS, &names(&[LONG_NAME; 9]), &[3.0; 9], 18);
    let (_, source) = drawn(&xml, None);
    let cut = labels_where(&source, |text| text.ends_with('…'));
    assert_eq!(cut.len(), 9, "{source}");
    let kept: &str = cut[0].0.trim_end_matches('…');
    assert!(LONG_NAME.starts_with(&format!("{kept} ")), "{kept}");
    // Two bars leave each name room for all its lines.
    let xml: String = chart_xml(2, BARS, &names(&[LONG_NAME; 2]), &[3.0; 2], 18);
    assert!(!drawn(&xml, None).1.contains('…'));
}

/// So is a leaning one under columns.
#[test]
fn a_leaning_name_is_cut_after_a_word() {
    let xml: String = chart_xml(2, COLUMNS, &names(&[LONG_NAME; 8]), &[3.0; 8], 18);
    let (_, source) = drawn(&xml, None);
    let line: &str = source.lines().find(|line| line.contains('…')).expect("cut");
    let cut: &str = line.rsplit_once('[').unwrap().1.split('…').next().unwrap();
    assert!(LONG_NAME.starts_with(&format!("{cut} ")), "{cut}");
}

/// A legend under the plot takes no more than half of the chart.
#[test]
fn a_long_legend_under_a_plot_is_cut_at_half_the_chart() {
    let all: Vec<String> = (0..60)
        .map(|at| format!("Entry with a longer name {at}"))
        .collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    let xml: String =
        chart_xml(2, PIE, &names(&all), &[1.0; 60], 14).replace("</c:plotArea>", &legend("b", ""));
    let (_, source) = drawn(&xml, None);
    let shown = labels_where(&source, |text| text.starts_with("Entry"));
    assert!(!shown.is_empty() && shown.len() < 30, "{}", shown.len());
    // The rows of half the chart, begun ones too, stand over an empty one.
    assert!(shown[0].1.1 > 120.0, "{:?}", shown[0]);
}

/// Names of a radar wrap at about a quarter of its width.
#[test]
fn the_names_round_a_radar_wrap() {
    let radar = ("radarChart", r#"<c:radarStyle val="marker"/>"#);
    let names_of = |first: &str| names(&[first, "Bb", "Communication with customers", "Dd"]);
    let xml = |first: &str| chart_xml(2, radar, &names_of(first), &[3.0; 4], 18);
    let (_, source) = drawn(&xml("Quality of service"), None);
    assert!(!has_label(&source, "Communication with customers"));
    let (top, below) = (
        label_place(&source, "Quality of"),
        label_place(&source, "service"),
    );
    assert!(below.1 > top.1 + 15.0, "{top:?} {below:?}");
    // No name, and one that never ends, still draw a chart.
    for name in ["", &"x".repeat(20_000)] {
        assert!(drawn(&xml(name), None).1.contains("polygon(fill: none"));
    }
}

/// Every series of a doughnut has a ring of its own, the first one inmost.
#[test]
fn a_doughnut_draws_a_ring_for_each_series() {
    let ring = ("doughnutChart", "");
    let rings = |others: &[&[f64]]| -> usize {
        let xml: String = chart_xml(2, ring, &names(&["A", "B", "C"]), &[3.0, 4.0, 5.0], 10);
        let more: String = (others.iter().enumerate())
            .map(|(at, values)| series_beside(&xml, at + 1, values, ""))
            .collect();
        let (_, source) = drawn(&xml.replace("</c:ser>", &format!("</c:ser>{more}")), None);
        source.matches("curve.move(").count()
    };
    assert_eq!(rings(&[]), 3);
    assert_eq!(rings(&[&[1.0, 2.0, 3.0]]), 6);
    // One without values leaves its ring empty.
    assert_eq!(rings(&[&[0.0, 0.0, 0.0], &[1.0, 0.0, 3.0]]), 5);
}

/// A series' own shadow takes the place of its style's, and an empty list of
/// effects takes that away.
#[test]
fn a_series_casts_the_shadow_it_states() {
    let shadows = |style: u32, own: &str| -> usize {
        let xml: String = chart_xml(style, COLUMNS, &names(&["A", "B"]), &[3.0, 9.0], 10).replace(
            r#"<c:order val="0"/>"#,
            &format!(r#"<c:order val="0"/><c:spPr>{own}</c:spPr>"#),
        );
        let (_, source) = drawn(&xml, None);
        source.matches("radius: ").count()
    };
    let own = r#"<a:solidFill><a:srgbClr val="4080C0"/></a:solidFill><a:effectLst><a:outerShdw blurRad="57150" dist="19050" dir="5400000"><a:srgbClr val="FF0000"><a:alpha val="63000"/></a:srgbClr></a:outerShdw></a:effectLst>"#;
    assert_eq!(shadows(2, ""), 0);
    assert!(shadows(2, own) > 2);
    assert!(shadows(26, "") > 2);
    assert_eq!(shadows(26, "<a:effectLst/>"), 0);
    assert_eq!(shadows(26, "<a:effectLst></a:effectLst>"), 0);
}

/// An area is labelled halfway between its top and its foot.
#[test]
fn an_area_is_labelled_halfway_down() {
    let label = r#"<c:dLbls><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls><c:cat>"#;
    let place = |tag: &str| -> f64 {
        let family = (tag, r#"<c:grouping val="standard"/>"#);
        let xml: String = chart_xml(2, family, &names(&["A", "B", "C"]), &[7.0, 7.5, 7.0], 10)
            .replace("<c:cat>", label);
        label_place(&drawn(&xml, None).1, "7.5").1
    };
    let lower: f64 = place("areaChart") - place("lineChart");
    assert!((100.0..160.0).contains(&lower), "{lower}");
}

/// Long names wrap in a data table: the categories' inside their columns, and
/// the series' at three eighths of the chart.
#[test]
fn long_names_wrap_in_a_data_table() {
    let table = r#"<c:dTable><c:showHorzBorder val="1"/><c:showVertBorder val="1"/><c:showOutline val="1"/><c:showKeys val="1"/></c:dTable></c:plotArea>"#;
    let xml: String = chart_xml(
        2,
        COLUMNS,
        &names(&["Scotland and Wales", "B", "C", "D", "E"]),
        &[31.0, 41.0, 21.0, 51.0, 11.0],
        12,
    )
    .replace(
        r#"<c:order val="0"/>"#,
        r#"<c:order val="0"/><c:tx><c:v>Expenditure of the whole department</c:v></c:tx>"#,
    )
    .replace("</c:plotArea>", table);
    let (_, source) = drawn(&xml, None);
    assert!(!has_label(&source, "Expenditure of the whole department"));
    let (first, last) = (
        label_place(&source, "Scotland").1,
        label_place(&source, "Wales").1,
    );
    // A name of one line stands level with the middle of the longer one.
    let middle: f64 = label_place(&source, "B").1;
    assert!(last > first && (middle - (first + last) / 2.0).abs() < 8.0);
    assert!(label_place(&source, "31").1 > last);
}

/// The names under a 3-D plot have the turned box's width, and its gridlines
/// are drawn nearly twice as wide as stated.
#[test]
fn a_3d_plot_leaves_its_names_less_room() {
    let xml = |flat: bool| {
        let view = r#"<c:view3D><c:rotX val="15"/><c:rotY val="20"/><c:rAngAx val="1"/></c:view3D><c:plotArea>"#;
        let family = if flat {
            COLUMNS
        } else {
            ("bar3DChart", COLUMNS.1)
        };
        let xml: String = chart_xml(2, family, &names(&["North West"; 7]), &[3.0; 7], 12);
        if flat {
            xml
        } else {
            xml.replace("<c:plotArea>", view)
        }
    };
    assert!(has_label(&drawn(&xml(true), None).1, "North West"));
    let (_, source) = drawn(&xml(false), None);
    assert!(has_label(&source, "North"), "{source}");
}

/// Names held as texts are no dates, whatever numbers they look like: they
/// stand evenly.
#[test]
fn texts_on_a_date_axis_stay_as_they_are() {
    let xml: String = chart_xml(2, COLUMNS, &names(&["2021", "2022", "2030"]), &[3.0; 3], 10)
        .replace("c:catAx", "c:dateAx")
        .replacen(
            r#"<c:majorTickMark"#,
            r#"<c:numFmt formatCode="m/d/yyyy" sourceLinked="1"/><c:majorTickMark"#,
            1,
        );
    let (_, source) = drawn(&xml, None);
    let x = |text: &str| label_place(&source, text).0;
    let (one, two): (f64, f64) = (x("2022") - x("2021"), x("2030") - x("2022"));
    assert!((one - two).abs() < 0.1, "{one} {two}");
}

/// A chart whose plot is stated, as shares of the chart's size.
fn stated_at(xml: &str, [x, y, w, h]: [f64; 4]) -> String {
    let layout = format!(
        r#"<c:plotArea><c:layout><c:manualLayout><c:layoutTarget val="inner"/><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="{x}"/><c:y val="{y}"/><c:w val="{w}"/><c:h val="{h}"/></c:manualLayout></c:layout>"#
    );
    xml.replace("<c:plotArea><c:layout/>", "<c:plotArea>")
        .replace("<c:plotArea>", &layout)
}

/// The names beside bars keep to what a stated plot leaves them, and the axis
/// to a unit its labels have room for.
#[test]
fn names_beside_a_stated_plot_keep_to_their_room() {
    let xml: String = chart_xml(2, BARS, &names(&["North West England"; 3]), &[5.5; 3], 18);
    let wide: String = drawn(&stated_at(&xml, [0.5, 0.1, 0.4, 0.7]), None).1;
    assert!(has_label(&wide, "North West England"));
    let narrow: String = drawn(&stated_at(&xml, [0.25, 0.1, 0.6, 0.7]), None).1;
    assert!(!has_label(&narrow, "North West England"));
    assert!(has_label(&narrow, "England"));
}

/// A stated plot moves in where its value labels would leave the chart.
#[test]
fn a_stated_plot_keeps_its_labels_in_the_chart() {
    let columns: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[5.5; 2], 18);
    let place = |x: f64, y: f64, text: &str| -> (f64, f64) {
        let xml: String = stated_at(&columns, [x, y, 0.6, 0.6]);
        label_place(&drawn(&xml, None).1, text)
    };
    // Out of the chart's left and top edges, both stop at the same place.
    assert_eq!(place(0.0, 0.2, "A"), place(0.01, 0.2, "A"));
    assert!(place(0.2, 0.2, "A").0 > place(0.01, 0.2, "A").0 + 20.0);
    assert_eq!(place(0.2, 0.0, "6"), place(0.2, 0.01, "6"));
    let bars: String = chart_xml(2, BARS, &names(&["A", "B"]), &[5.5; 2], 18);
    let last = |w: f64| -> f64 {
        let xml: String = stated_at(&bars, [0.3, 0.1, w, 0.6]);
        label_place(&drawn(&xml, None).1, "6").0
    };
    assert!((last(0.7) - last(0.69)).abs() < 0.1);
    assert!(last(0.69) > last(0.6) + 5.0);
}

/// Names that have no room for their lines under a stated plot stand on one,
/// and long ones push the plot up.
#[test]
fn names_without_room_under_a_stated_plot() {
    let two: String = chart_xml(2, COLUMNS, &names(&["North West Side"; 4]), &[5.5; 4], 18);
    let low: String = drawn(&stated_at(&two, [0.1, 0.05, 0.8, 0.83]), None).1;
    assert!(has_label(&low, "North West Side"));
    let high: String = drawn(&stated_at(&two, [0.1, 0.05, 0.8, 0.5]), None).1;
    assert!(!has_label(&high, "North West Side"));
    let name = "Care and support for older people here";
    let many: String = chart_xml(2, COLUMNS, &names(&[name; 4]), &[5.5; 4], 18);
    let foot = |h: f64| label_place(&drawn(&stated_at(&many, [0.1, 0.05, 0.8, h]), None).1, "0").1;
    // A quarter of 320pt is 80.
    let lower: f64 = foot(0.85) - foot(0.6);
    assert!((5.0..60.0).contains(&lower), "{lower}");
}

/// The names beside lying 3-D bars take the lines their slots are high.
#[test]
fn names_beside_3d_bars_are_cut() {
    let view = r#"<c:view3D><c:rotX val="15"/><c:rotY val="20"/><c:rAngAx val="1"/></c:view3D><c:plotArea>"#;
    let family = ("bar3DChart", BARS.1);
    let xml: String =
        chart_xml(2, family, &names(&[LONG_NAME; 9]), &[3.0; 9], 18).replace("<c:plotArea>", view);
    let (_, source) = drawn(&xml, None);
    assert_eq!(labels_where(&source, |text| text.ends_with('…')).len(), 9);
}

/// A value axis lying down needs 4.04 times its labels' size for each.
#[test]
fn a_lying_axis_counts_in_the_units_it_has_room_for() {
    let odd = |pt: u32| {
        let xml: String = chart_xml(2, BARS, &names(&["A", "B"]), &[5.5; 2], pt);
        has_label(&drawn(&xml, None).1, "5")
    };
    assert!(odd(18) && !odd(20));
}

/// A lone series' name is no title over a chart that says nothing of one.
#[test]
fn a_chart_that_says_nothing_of_a_title_has_none() {
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[5.5; 2], 18)
        .replace(r#"<c:autoTitleDeleted val="1"/>"#, "")
        .replace(
            r#"<c:order val="0"/>"#,
            r#"<c:order val="0"/><c:tx><c:v>Spend</c:v></c:tx>"#,
        );
    assert!(!has_label(&drawn(&xml, None).1, "Spend"));
}

/// Columns over 0..60 with a second group on an axis of its own.
fn with_second_axis(tag: &str, head: &str, ser: &[&[f64]], first: &str, axis: &str) -> String {
    let more: String = (ser.iter().enumerate())
        .map(|(at, numbers)| {
            let at: usize = at + 1;
            format!(
                r#"<c:ser><c:idx val="{at}"/><c:order val="{at}"/>{}</c:ser>"#,
                values("val", numbers)
            )
        })
        .collect();
    let family = (
        "barChart",
        COLUMNS.1.replace("clustered", first).leak() as &str,
    );
    chart_xml(2, family, &names(&["A", "B"]), &[55.0, 31.0], 10)
        .replacen(
            "<c:catAx>",
            &format!(
                r#"<c:{tag}>{head}{more}<c:axId val="3"/><c:axId val="4"/></c:{tag}><c:catAx>"#
            ),
            1,
        )
        .replace(
            "</c:valAx>",
            &format!(
                r#"</c:valAx><c:valAx><c:axId val="4"/><c:scaling><c:orientation val="minMax"/></c:scaling>{axis}<c:crossAx val="3"/><c:crosses val="max"/></c:valAx><c:catAx><c:axId val="3"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="1"/><c:axPos val="b"/><c:crossAx val="4"/><c:crosses val="autoZero"/></c:catAx>"#
            ),
        )
}

const LINE: &str = r#"<c:grouping val="standard"/>"#;

/// A second axis' labels go where it says so, and the axis with them where it
/// is deleted: PowerPoint reads its lines against the first then.
#[test]
fn a_second_axis_is_hidden_or_deleted() {
    let shown = |state: &str| {
        let axis = format!(r#"{state}<c:axPos val="r"/><c:tickLblPos val="nextTo"/>"#);
        let xml = with_second_axis("lineChart", LINE, &[&[0.29, 0.18]], "clustered", &axis);
        drawn(&xml, None)
    };
    let (chart, source) = shown(r#"<c:delete val="0"/>"#);
    assert!(has_label(&source, "0.25"));
    assert!(chart.unwrap().secondary_value_axis.is_some());
    let (chart, source) = shown(r#"<c:delete val="1"/>"#);
    assert!(!has_label(&source, "0.25"));
    assert!(chart.unwrap().secondary_value_axis.is_none());
    let hidden = r#"<c:delete val="0"/><c:axPos val="r"/><c:tickLblPos val="none"/>"#;
    let xml = with_second_axis("lineChart", LINE, &[&[0.29, 0.18]], "clustered", hidden);
    let (chart, source) = drawn(&xml, None);
    assert!(!has_label(&source, "0.25"));
    assert!(chart.unwrap().secondary_value_axis.is_some());
}

/// The numbers of a second axis beside shares are no shares.
#[test]
fn a_second_axis_beside_shares_prints_plain_numbers() {
    let axis = r#"<c:delete val="0"/><c:axPos val="r"/><c:numFmt formatCode="0%" sourceLinked="1"/><c:tickLblPos val="nextTo"/>"#;
    let xml = with_second_axis("lineChart", LINE, &[&[0.29, 0.18]], "percentStacked", axis);
    let general = xml.replace(
        "<c:numCache>",
        "<c:numCache><c:formatCode>General</c:formatCode>",
    );
    let (_, source) = drawn(&general, None);
    assert!(
        has_label(&source, "0.25") && source.contains("100%"),
        "{source}"
    );
    // Cells of no known format leave it the format it states.
    assert!(!has_label(&drawn(&xml, None).1, "0.25"));
}

/// Bars on the second axis stand on one another where their own group says so.
#[test]
fn a_group_of_bars_stacks_by_its_own_grouping() {
    let axis = r#"<c:delete val="0"/><c:axPos val="r"/><c:tickLblPos val="nextTo"/>"#;
    let head = r#"<c:barDir val="col"/><c:grouping val="stacked"/>"#;
    let pair: [&[f64]; 2] = [&[3.0, -2.0], &[4.0, -5.0]];
    let (chart, _) = drawn(
        &with_second_axis("barChart", head, &pair, "clustered", axis),
        None,
    );
    let chart = chart.unwrap();
    let last = chart.series[2].drawn.as_ref().unwrap();
    assert_eq!(
        (&last.values, &last.bases),
        (&vec![7.0, -7.0], &vec![3.0, -2.0])
    );
    assert!(chart.series[0].drawn.is_none());
}

/// Names stand whole where the axis they stand at crosses inside the plot, and
/// a stated plot that leaves them no room at all makes way for them.
#[test]
fn names_beside_an_axis_inside_a_stated_plot_are_whole() {
    let bars = |of: &[f64], pose: &str, at: [f64; 4]| -> String {
        let xml: String = chart_xml(2, BARS, &names(&["Annabel Smith", "Bernard Jones"]), of, 12)
            .replace(
                r#"<c:axId val="2"/><c:scaling><c:orientation val="minMax"/>"#,
                &format!(r#"<c:axId val="2"/><c:scaling><c:orientation val="{pose}"/>"#),
            );
        drawn(&stated_at(&xml, at), None).1
    };
    let whole =
        |source: &str| has_label(source, "Annabel Smith") && has_label(source, "Bernard Jones");
    assert!(whole(&bars(
        &[-5.0, -3.0],
        "minMax",
        [0.02, 0.05, 0.9, 0.8]
    )));
    assert!(whole(&bars(
        &[-5.0, 3.0],
        "minMax",
        [0.05, 0.05, 0.85, 0.8]
    )));
    assert!(whole(&bars(&[-5.0, 3.0], "maxMin", [0.1, 0.05, 0.85, 0.8])));
    // No room at the left, then a little, then some at the right.
    assert!(whole(&bars(&[5.0, 3.0], "minMax", [0.02, 0.05, 0.6, 0.8])));
    assert!(!whole(&bars(&[5.0, 3.0], "minMax", [0.05, 0.05, 0.6, 0.8])));
    assert!(whole(&bars(&[5.0, 3.0], "maxMin", [0.35, 0.05, 0.6, 0.8])));
}

/// A name beside a stated 3-D plot has no more lines than its bar has room for.
#[test]
fn names_beside_a_stated_3d_plot_keep_apart() {
    let view = r#"<c:view3D><c:rotX val="15"/><c:rotY val="20"/><c:rAngAx val="1"/></c:view3D><c:plotArea>"#;
    let xml: String = chart_xml(
        2,
        ("bar3DChart", BARS.1),
        &names(&[LONG_NAME; 5]),
        &[3.0; 5],
        12,
    );
    let xml: String = stated_at(&xml, [0.06, 0.05, 0.8, 0.8]).replace("<c:plotArea>", view);
    let (_, source) = drawn(&xml, None);
    let cut = labels_where(&source, |text| text.ends_with('…'));
    assert_eq!(cut.len(), 5);
    let all = labels_where(&source, |text| {
        !text.is_empty() && text.trim_end_matches('…').chars().all(char::is_alphabetic)
    });
    assert!(all.len() <= 2 * 5, "{} lines", all.len());
}

/// The same chart in a frame `cx` by `cy`.
fn deck_sized(chart: &str, cx: u32, cy: u32) -> Vec<u8> {
    let deck: Vec<u8> = deck(chart, None);
    let slide: String = part_text(&deck, "ppt/slides/slide1.xml").replace(
        r#"cx="6096000" cy="4064000""#,
        &format!(r#"cx="{cx}" cy="{cy}""#),
    );
    with_parts(&deck, &[("ppt/slides/slide1.xml", &slide)])
}

/// A stated 3-D plot in a frame without any extent is still a number of points.
#[test]
fn a_3d_chart_without_extent_is_no_error() {
    let view = r#"<c:view3D><c:rotX val="15"/><c:rotY val="20"/><c:rAngAx val="1"/></c:view3D><c:plotArea>"#;
    for (tag, head) in [("bar3DChart", BARS.1), ("bar3DChart", COLUMNS.1)] {
        let xml: String = chart_xml(2, (tag, head), &names(&["A", "B"]), &[3.0; 2], 12);
        let xml: String = stated_at(&xml, [0.1, 0.1, 0.8, 0.8]).replace("<c:plotArea>", view);
        for (cx, cy) in [(0, 0), (0, 4_064_000), (6_096_000, 0)] {
            let deck: Vec<u8> = deck_sized(&xml, cx, cy);
            let (_, source) = drawn_with(&deck, &ConvertOptions::default());
            assert!(!source.contains("NaN") && !source.contains("inf"));
        }
    }
}

/// The points of a chart with far more slots than points keep the names of
/// every level.
#[test]
fn levels_of_a_sparse_chart_stay_with_their_points() {
    let level = |of: [&str; 3]| -> String {
        let points: String = (of.iter().zip([0, 30_000, 90_000]))
            .map(|(name, at)| format!(r#"<c:pt idx="{at}"><c:v>{name}</c:v></c:pt>"#))
            .collect();
        format!("<c:lvl>{points}</c:lvl>")
    };
    let cats: String = format!(
        r#"<c:cat><c:multiLvlStrRef><c:multiLvlStrCache><c:ptCount val="1048576"/>{}{}</c:multiLvlStrCache></c:multiLvlStrRef></c:cat>"#,
        level(["Ann", "Bob", "Cyd"]),
        level(["East", "West", "North"])
    );
    let xml: String = chart_xml(2, COLUMNS, &cats, &[1.0, 2.0, 3.0], 12)
        .replace(r#"<c:pt idx="1"><c:v>2<"#, r#"<c:pt idx="30000"><c:v>2<"#)
        .replace(r#"<c:pt idx="2"><c:v>3<"#, r#"<c:pt idx="90000"><c:v>3<"#);
    let chart: Chart = drawn(&xml, None).0.unwrap();
    let at = |name: &str| chart.categories.iter().position(|text| text == name);
    for (name, value) in [("Ann", 1.0), ("Bob", 2.0), ("Cyd", 3.0)] {
        assert_eq!(chart.series[0].values[at(name).expect(name)], value);
    }
    assert!(chart.axis_details.category_levels[0].contains(&(at("Cyd").unwrap(), "North".into())));
}

/// A scatter family between two groups of bars, on axes of its own.
fn with_scatter_between(xml: &str) -> String {
    let axis = |id: u32, across: u32, side: &str| {
        format!(
            r#"<c:valAx><c:axId val="{id}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="1"/><c:axPos val="{side}"/><c:crossAx val="{across}"/><c:crosses val="autoZero"/></c:valAx>"#
        )
    };
    let scatter: String = format!(
        r#"</c:barChart><c:scatterChart><c:scatterStyle val="lineMarker"/><c:ser><c:idx val="8"/><c:order val="8"/>{}</c:ser><c:axId val="5"/><c:axId val="6"/></c:scatterChart>"#,
        values("yVal", &[1.0, 2.0])
    );
    xml.replacen("</c:barChart>", &scatter, 1).replace(
        "</c:plotArea>",
        &format!("{}{}</c:plotArea>", axis(5, 6, "b"), axis(6, 5, "r")),
    )
}

/// What is known of a series by its place holds beside a scatter family.
#[test]
fn a_scatter_family_leaves_the_others_their_places() {
    let axis = r#"<c:delete val="0"/><c:axPos val="r"/><c:tickLblPos val="nextTo"/>"#;
    let head = r#"<c:barDir val="col"/><c:grouping val="stacked"/>"#;
    let own = r#"<c:order val="2"/><c:spPr><a:effectLst><a:outerShdw blurRad="57150" dist="19050" dir="5400000"><a:srgbClr val="FF0000"/></a:outerShdw></a:effectLst></c:spPr>"#;
    let xml: String = with_second_axis(
        "barChart",
        head,
        &[&[3.0, 2.0], &[4.0, 5.0]],
        "clustered",
        axis,
    )
    .replace(r#"<c:order val="2"/>"#, own);
    let chart: Chart = drawn(&with_scatter_between(&xml), None).0.unwrap();
    assert_eq!(chart.series.len(), 3);
    assert_eq!(chart.series[2].drawn.as_ref().unwrap().values, [7.0, 7.0]);
    assert!(chart.series[0].drawn.is_none());
    let shadowed: Vec<bool> = (chart.series.iter())
        .map(|series| series.style_look.as_ref().unwrap().shadow.is_some())
        .collect();
    assert_eq!(shadowed, [false, false, true]);
    // However many series state effects, the colours of the style exist once.
    let marks = |at: usize| &chart.series[at].style_look.as_ref().unwrap().marks;
    assert!(std::sync::Arc::ptr_eq(marks(0), marks(2)));
}

/// Leaning names push the plot in at the left, whichever category is there.
#[test]
fn leaning_names_on_a_reversed_axis_stay_in_the_chart() {
    let all = [
        "Northern area",
        "Southern area",
        "Eastern area",
        "Western area",
        "Central area",
        "Outermost area",
    ];
    let second = |pose: &str, wide: &str| -> f64 {
        let mut all = all;
        all[5] = wide;
        let xml: String = chart_xml(2, COLUMNS, &names(&all), &[3.0; 6], 18).replacen(
            r#"<c:orientation val="minMax"/>"#,
            &format!(r#"<c:orientation val="{pose}"/>"#),
            1,
        );
        let (_, source) = drawn(&xml, None);
        let line: &str = (source.lines().find(|line| line.contains("Central"))).unwrap();
        assert!(line.contains("rotate(-45"), "{line}");
        line.split("dx: ")
            .nth(1)
            .unwrap()
            .split("pt")
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    // The last name stands at the left of a reversed axis alone.
    let (short, long) = ("Outside area", "Outermostandfurther area");
    assert!((second("minMax", short) - second("minMax", long)).abs() < 0.1);
    assert!(second("maxMin", long) > second("maxMin", short) + 5.0);
}

/// PowerPoint reads every kind of chart on a deleted second axis against the
/// axis that is left.
#[test]
fn whatever_stands_on_a_deleted_axis_takes_the_one_left() {
    let axis = r#"<c:delete val="1"/><c:axPos val="r"/><c:tickLblPos val="nextTo"/>"#;
    let bars = r#"<c:barDir val="col"/><c:grouping val="clustered"/>"#;
    for (tag, head) in [("lineChart", LINE), ("areaChart", LINE), ("barChart", bars)] {
        let xml: String = with_second_axis(tag, head, &[&[290.0, 180.0]], "clustered", axis);
        for xml in [xml.clone(), as_lines(&xml)] {
            let (_, source) = drawn(&xml, None);
            assert!(
                has_label(&source, "300") && !has_label(&source, "60"),
                "{tag}"
            );
        }
    }
}

/// The first group of bars drawn as lines.
fn as_lines(xml: &str) -> String {
    xml.replacen("<c:barChart>", "<c:lineChart>", 1)
        .replacen("</c:barChart>", "</c:lineChart>", 1)
        .replacen(COLUMNS.1, LINE, 1)
}

/// Numbers are dates on a date axis, also where their cells print as texts.
#[test]
fn numbers_in_text_cells_are_dates_on_a_date_axis() {
    let cats: String = values("cat", &[44197.0, 44198.0, 44205.0])
        .replace("<c:numCache>", "<c:numCache><c:formatCode>@</c:formatCode>");
    let xml: String = chart_xml(2, COLUMNS, &cats, &[3.0; 3], 10).replace("c:catAx", "c:dateAx");
    assert!(drawn(&xml, None).0.unwrap().date_axis.is_some());
}

/// `include_hidden_objects` prints whole what PowerPoint cuts or drops.
#[test]
fn names_print_whole_where_hidden_objects_do() {
    let options = ConvertOptions {
        include_hidden_objects: true,
        ..ConvertOptions::default()
    };
    let all: Vec<String> = (0..60)
        .map(|at| format!("Entry with number {at}x"))
        .collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    let pie = |side: &str| {
        chart_xml(2, PIE, &names(&all), &[1.0; 60], 14).replace("</c:plotArea>", &legend(side, ""))
    };
    let radar = ("radarChart", r#"<c:radarStyle val="marker"/>"#);
    let bars: String = chart_xml(2, BARS, &names(&[LONG_NAME; 9]), &[3.0; 9], 18);
    let count: usize = LONG_NAME.split_whitespace().count();
    for (xml, last, times) in [
        (pie("b"), "59x", 1),
        (pie("r"), "59x", 1),
        (bars.clone(), "", 9 * count),
        (stated_at(&bars, [0.05, 0.1, 0.8, 0.8]), "", 9 * count),
        (
            chart_xml(2, COLUMNS, &names(&[LONG_NAME; 8]), &[3.0; 8], 18),
            "",
            8 * count,
        ),
        (
            chart_xml(2, radar, &names(&[LONG_NAME; 9]), &[3.0; 9], 18),
            "",
            9 * count,
        ),
        (
            chart_xml(2, COLUMNS, &names(&[LONG_NAME; 6]), &[3.0; 6], 18).replace(
                "</c:plotArea>",
                r#"<c:dTable><c:showKeys val="1"/></c:dTable></c:plotArea>"#,
            ),
            "",
            6 * count,
        ),
    ] {
        let found = |options: &ConvertOptions| -> usize {
            let (_, source) = drawn_with(&deck(&xml, None), options);
            if last.is_empty() {
                (LONG_NAME.split_whitespace())
                    .map(|part| source.matches(part).count())
                    .sum()
            } else {
                source.matches(last).count()
            }
        };
        assert_eq!(found(&options), times);
        assert!(found(&ConvertOptions::default()) < times);
    }
}

/// The value axis of a stated 3-D plot is shorter than the plot by what the
/// depth takes, and its unit goes by that.
#[test]
fn a_stated_3d_axis_counts_by_its_own_length() {
    let view = r#"<c:view3D><c:rotX val="15"/><c:rotY val="20"/><c:rAngAx val="1"/></c:view3D><c:plotArea>"#;
    let unit_is_five = |w: f64| {
        let xml: String = chart_xml(2, ("bar3DChart", BARS.1), &names(&["A"]), &[13.0], 10);
        let xml: String = stated_at(&xml, [0.1, 0.1, w, 0.75]).replace("<c:plotArea>", view);
        has_label(&drawn(&xml, None).1, "15")
    };
    assert!(unit_is_five(0.67) && !unit_is_five(0.85));
}

/// PowerPoint counts a row begun within the half of the chart as one, and
/// leaves out the entries after the last.
#[test]
fn a_legend_under_a_plot_has_the_rows_powerpoint_counts() {
    let entries: Vec<String> = (0..12)
        .map(|at| format!("Person{at} Surname{at}"))
        .collect();
    let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
    let xml: String = chart_xml(2, PIE, &names(&entries), &[1.0; 12], 12)
        .replace("</c:plotArea>", &legend("b", ""));
    let shown = |height: u32| {
        let deck: Vec<u8> = deck_sized(&xml, 180 * 12_700, height * 12_700);
        let (_, source) = drawn_with(&deck, &ConvertOptions::default());
        labels_where(&source, |text| text.starts_with("Person")).len()
    };
    assert_eq!([90, 110, 130, 150, 170].map(shown), [3, 3, 4, 4, 5]);
}

/// Each word of names that print whole stands on the slide, wherever
/// PowerPoint would cut it: upright, beside bars, in a legend.
#[test]
fn names_that_print_whole_stay_on_the_slide() {
    let options = ConvertOptions {
        include_hidden_objects: true,
        ..ConvertOptions::default()
    };
    let long: Vec<String> = (0..12)
        .map(|at| {
            format!(
                "w{at}a and so on with many more words as surveys have them w{at}b until w{at}z"
            )
        })
        .collect();
    let address: Vec<String> = (0..4)
        .map(|at| format!("w{at}a{}w{at}z", "/folder".repeat(30)))
        .collect();
    let long: Vec<&str> = long.iter().map(String::as_str).collect();
    let address: Vec<&str> = address.iter().map(String::as_str).collect();
    let of = |family: (&str, &str), given: &[&str], pt: u32| {
        chart_xml(2, family, &names(given), &vec![3.0; given.len()], pt)
    };
    let pie = |place: &str, layout: &str| {
        of(PIE, &long, 14).replace("</c:plotArea>", &legend(place, layout))
    };
    let corner = r#"<c:layout><c:manualLayout><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.6"/><c:y val="0.5"/></c:manualLayout></c:layout>"#;
    for (at, xml) in [
        of(COLUMNS, &long, 14),
        stated_at(&of(COLUMNS, &long, 14), [0.1, 0.1, 0.8, 0.7]),
        of(BARS, &long, 14),
        of(BARS, &address, 14),
        stated_at(&of(BARS, &address, 14), [0.3, 0.1, 0.6, 0.8]),
        pie("r", ""),
        pie("b", ""),
        pie("t", ""),
        pie("tr", ""),
        pie("r", corner),
    ]
    .into_iter()
    .enumerate()
    {
        let (_, source) = drawn_with(&deck(&xml, None), &options);
        let of_names = labels_where(&source, |text| {
            text.contains('w') && text.contains(|letter: char| letter.is_ascii_digit())
        });
        let shown: String = of_names.iter().map(|(text, _)| text.as_str()).collect();
        let count: usize = if xml.contains("w11a") { 12 } else { 4 };
        for name in 0..count {
            for end in ['a', 'z'] {
                assert!(
                    shown.contains(&format!("w{name}{end}")),
                    "{at}: w{name}{end}"
                );
            }
        }
        if at < 2 {
            // Upright ones reach down by their width, which half the chart
            // holds, or the room under a stated plot.
            let longest: f64 = [160.0, 85.0][at];
            for line in source.lines().filter(|line| line.contains("rotate(-90")) {
                let (_, rest) = line.split_once("box(width: ").unwrap();
                let width: f64 = rest.split("pt").next().unwrap().parse().unwrap();
                // The box is wider than the text by this much.
                let width: f64 = (width - 4.0 * 14.0) / 1.3;
                assert!(width <= longest, "{at}: {width}");
            }
            continue;
        }
        // The chart is 480pt wide and 320 high.
        for (text, (x, y)) in of_names {
            // The text's box is wider than the text.
            let line: &str = printing(&source, &text).unwrap();
            let (_, rest) = line.split_once("box(width: ").unwrap();
            let width: f64 = rest.split("pt").next().unwrap().parse().unwrap();
            let spare: f64 = width - (width - 4.0 * 14.0) / 1.3;
            let x: f64 = match line {
                _ if line.contains("align(right)") => x + spare,
                _ if line.contains("align(center)") => x + spare / 2.0,
                _ => x,
            };
            assert!(
                (-1.0..480.0).contains(&x) && (-1.0..320.0).contains(&y),
                "{at}: {text} at {x}, {y}"
            );
        }
    }
}

/// A title the chart says nothing of, its lone series' name, looks as the
/// chart's style part has titles.
#[test]
fn an_automatic_title_looks_as_the_style_part_has_it() {
    let shown = |style: &str, text: &str| {
        let xml: String = chart_xml(2, COLUMNS, &names(&["A"]), &[13.0], 10)
            .replace(
                r#"<c:autoTitleDeleted val="1"/>"#,
                r#"<c:autoTitleDeleted val="0"/>"#,
            )
            .replace("<c:ser>", "<c:ser><c:tx><c:v>Only</c:v></c:tx>")
            .replace(r#"sz="1000""#, text);
        let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.microsoft.com/office/2011/relationships/chartStyle" Target="style1.xml"/></Relationships>"#;
        let deck: Vec<u8> = with_parts(
            &deck(&xml, None),
            &[
                ("ppt/charts/_rels/chart1.xml.rels", rels),
                ("ppt/charts/style1.xml", style),
            ],
        );
        drawn_with(&deck, &ConvertOptions::default())
            .0
            .unwrap()
            .title_text_style
    };
    let style = r#"<cs:chartStyle><cs:title><cs:fontRef idx="minor"><a:srgbClr val="FF0000"/></cs:fontRef><cs:defRPr sz="2400"/></cs:title></cs:chartStyle>"#;
    let look = shown(style, "");
    assert_eq!((look.size_pt, look.bold), (Some(24.0), Some(false)));
    assert_eq!(look.color, Some(crate::ir::Color::new(255, 0, 0)));
    // The chart's own size stands over the style's.
    let look = shown(style, r#"sz="1000""#);
    assert_eq!((look.size_pt, look.bold), (None, Some(false)));
    assert_eq!(shown("<cs:chartStyle/>", "").bold, None);
}

/// Text that states no colour is the slide's text colour, light on a dark one.
#[test]
fn chart_text_takes_the_text_colour_of_the_slide() {
    let xml: String = chart_xml(2, COLUMNS, &names(&["A"]), &[13.0], 10);
    let dark: String = theme().replacen("000000", "F0F0F0", 1);
    let deck = with_parts(&deck(&xml, None), &[("ppt/theme/theme1.xml", &dark)]);
    let (chart, _) = drawn_with(&deck, &ConvertOptions::default());
    let color = chart.unwrap().text_style.color;
    assert_eq!(color, Some(crate::ir::Color::new(240, 240, 240)));
}

/// Everything stands against the second value axis where the first is deleted,
/// and columns on the second leave an area's points on the ticks.
#[test]
fn the_axes_of_mixed_charts_are_powerpoints() {
    let axis = r#"<c:delete val="0"/><c:axPos val="r"/><c:tickLblPos val="nextTo"/>"#;
    let xml: String = with_second_axis("lineChart", LINE, &[&[29.0, 18.0]], "clustered", axis);
    let both: String = drawn(&xml, None).1;
    let one: String = drawn(
        &xml.replacen(r#"<c:delete val="0"/>"#, r#"<c:delete val="1"/>"#, 2),
        None,
    )
    .1;
    assert!(has_label(&both, "35") && has_label(&one, "60") && !has_label(&one, "35"));

    let (first, second) = (
        r#"<c:axId val="1"/><c:axId val="2"/></c:"#,
        r#"<c:axId val="3"/><c:axId val="4"/></c:"#,
    );
    let xml: String = with_second_axis("areaChart", LINE, &[&[290.0, 180.0]], "clustered", axis)
        .replace(first, "<swap/>")
        .replace(second, first)
        .replace("<swap/>", second);
    let on_ticks: String = xml.replacen(
        r#"<c:crossAx val="1"/>"#,
        r#"<c:crossAx val="1"/><c:crossBetween val="midCat"/>"#,
        1,
    );
    assert!(!drawn(&xml, None).1.contains("clip: true"));
    assert!(drawn(&on_ticks, None).1.contains("clip: true"));
}

/// Dates that do not fit on one line are broken at their spaces like other
/// names; PowerPoint leans neither.
#[test]
fn dates_under_a_plot_break_as_names_do() {
    // The first of each month of 2025.
    let months: [f64; 12] = [
        45658.0, 45689.0, 45717.0, 45748.0, 45778.0, 45809.0, 45839.0, 45870.0, 45901.0, 45931.0,
        45962.0, 45992.0,
    ];
    let cats: String = values("cat", &months).replace(
        "<c:numCache>",
        "<c:numCache><c:formatCode>mmm yyyy</c:formatCode>",
    );
    let xml: String = chart_xml(2, COLUMNS, &cats, &[3.0; 12], 10)
        .replace("</c:catAx>", r#"<c:baseTimeUnit val="months"/></c:catAx>"#)
        .replace("c:catAx", "c:dateAx");
    let (chart, source) = drawn(&xml, None);
    assert!(chart.unwrap().date_axis.is_some());
    assert!(has_label(&source, "Jan") && !source.contains("rotate("));
}

/// The second value axis stands in for a deleted first one with all it states.
#[test]
fn a_second_axis_takes_over_whole() {
    let title = |text: &str, body: &str| {
        format!(
            r#"<c:title><c:tx><c:rich><a:bodyPr {body}/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></c:rich></c:tx></c:title>"#
        )
    };
    let axis = format!(
        r#"<c:delete val="0"/><c:axPos val="r"/><c:majorGridlines/><c:minorGridlines/>{}<c:minorTickMark val="cross"/><c:tickLblPos val="high"/><c:minorUnit val="2"/>"#,
        title("Kept", r#"rot="0" vert="horz""#)
    );
    let xml = with_second_axis("lineChart", LINE, &[&[29.0, 18.0]], "clustered", &axis);
    // The first `delete` is the category axis', the second the value axis'.
    let gone = format!(r#"<c:delete val="1"/>{}"#, title("Gone", ""));
    let at: usize = xml
        .match_indices(r#"<c:delete val="0"/>"#)
        .nth(1)
        .unwrap()
        .0;
    let mut deleted: String = xml.clone();
    deleted.replace_range(at..at + r#"<c:delete val="0"/>"#.len(), &gone);
    let (chart, source) = drawn(&deleted, None);
    let chart = chart.unwrap();
    let (details, pose) = (&chart.axis_details, &chart.axis_details.pose);
    assert!(chart.secondary_value_axis.is_none() && !chart.value_axis_deleted);
    assert_eq!(chart.value_axis_title.as_deref(), Some("Kept"));
    assert_eq!(details.value_title_turn, crate::ir::ChartTitleTurn::Flat);
    assert!(pose.value_labels_high && details.value_labels_at_edge);
    assert!(details.value_gridline.is_some() && pose.value_minor_gridline.is_some());
    assert_eq!(pose.value_minor_unit, Some(2.0));
    assert_eq!(
        pose.value_minor_tick_mark,
        Some(crate::ir::AxisTickMark::Cross)
    );
    // PowerPoint still prints the title of the deleted axis, on its own side.
    let x = |text: &str| label_place(&source, text).0;
    assert!(
        x("Gone") < 60.0 && x("Kept") > 200.0,
        "{} {}",
        x("Gone"),
        x("Kept")
    );
    // The title stays at the axis when its labels go to the other side.
    let low = deleted.replace(r#"val="high"/>"#, r#"val="low"/>"#);
    assert_ne!(low, deleted);
    let source = drawn(&low, None).1;
    assert!(label_place(&source, "Kept").0 > 200.0);
    // They have room there, beside the title that stays on that side.
    let gone = label_place(&source, "Gone").0;
    let line = source.lines().find(|line| has_label(line, "0")).unwrap();
    let width = &line[line.find("box(width: ").unwrap() + 11..];
    let width: f64 = width[..width.find("pt").unwrap()].parse().unwrap();
    let end = label_place(&source, "0").0 + width;
    assert!(end > gone + 10.0, "{gone} {end} {width}");
}

/// No size DrawingML allows is as large as this one of a style part.
#[test]
fn an_impossible_title_size_of_a_style_part_is_ignored() {
    let size = |sz: &str| {
        let style = format!(
            r#"<cs:chartStyle><cs:title><cs:defRPr sz="{sz}"/></cs:title></cs:chartStyle>"#
        );
        let scheme = crate::parser::drawingml::SchemeColors {
            colors: &Default::default(),
            aliases: &Default::default(),
        };
        crate::parser::chart::style_title_look(&style, &scheme)
            .unwrap()
            .size_pt
    };
    assert_eq!(size("400000"), Some(4000.0));
    assert_eq!(size("400001"), None);
    assert_eq!(size("99999999"), None);
}

/// A word that fits the chart is not broken in a legend beside the plot whose
/// names print whole.
#[test]
fn whole_names_beside_a_plot_keep_their_words() {
    let options = ConvertOptions {
        include_hidden_objects: true,
        ..ConvertOptions::default()
    };
    let word = "Donaudampfschifffahrtsgesellschaft";
    let narrow = r#"<c:layout><c:manualLayout><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.3"/><c:y val="0.1"/><c:w val="0.2"/><c:h val="0.5"/></c:manualLayout></c:layout>"#;
    for (side, layout) in [("r", ""), ("l", ""), ("tr", ""), ("r", narrow)] {
        let xml: String = chart_xml(2, PIE, &names(&[word, "Short"]), &[1.0; 2], 14)
            .replace("</c:plotArea>", &legend(side, layout));
        let (_, source) = drawn_with(&deck(&xml, None), &options);
        assert!(has_label(&source, word), "{side} {layout}");
    }
}

/// The private data of a comment of `chart_text_comments`, with its text, its
/// box and the page's letters.
#[cfg(feature = "pdf-ops")]
struct ChartComment {
    data: lopdf::Dictionary,
    wording: String,
    rect: [f32; 4],
}

#[cfg(feature = "pdf-ops")]
impl ChartComment {
    fn name(&self, key: &str) -> &str {
        std::str::from_utf8(self.data.get(key.as_bytes()).unwrap().as_name().unwrap()).unwrap()
    }

    fn whole(&self) -> Vec<String> {
        let names = self.data.get(b"FullText").unwrap().as_array().unwrap();
        (names.iter().map(lopdf::decode_text_string))
            .map(Result::unwrap)
            .collect()
    }

    fn shown(&self) -> String {
        lopdf::decode_text_string(self.data.get(b"VisibleText").unwrap()).unwrap()
    }

    /// What the ranges take from the whole name.
    fn in_ranges(&self) -> String {
        let ends = self.data.get(b"VisibleRanges").unwrap().as_array().unwrap();
        let ends: Vec<usize> = (ends.iter())
            .map(|end| end.as_i64().unwrap() as usize)
            .collect();
        let whole: Vec<char> = self.whole()[0].chars().collect();
        (ends.chunks(2))
            .flat_map(|range| &whole[range[0]..range[1]])
            .collect()
    }
}

/// The comments of the PDF of a deck, and its text without white space.
#[cfg(feature = "pdf-ops")]
fn commented_with(deck: &[u8], options: &ConvertOptions) -> (Vec<ChartComment>, String) {
    let pdf: Vec<u8> = crate::convert_bytes(deck, crate::config::Format::Pptx, options)
        .unwrap()
        .pdf;
    let document = lopdf::Document::load_mem(&pdf).unwrap();
    let page: lopdf::ObjectId = document.get_pages()[&1];
    let mut comments: Vec<ChartComment> = Vec::new();
    for annotation in document.get_page_annotations(page).unwrap() {
        let Ok(data) = annotation.get(b"Office2PDF_ChartText") else {
            continue;
        };
        assert_eq!(
            annotation.get(b"Subtype").unwrap().as_name().unwrap(),
            b"Square"
        );
        assert_eq!(annotation.get(b"F").unwrap().as_i64().unwrap(), 132);
        let rect = annotation.get(b"Rect").unwrap().as_array().unwrap();
        let rect: Vec<f32> = rect.iter().map(|side| side.as_float().unwrap()).collect();
        comments.push(ChartComment {
            data: data.as_dict().unwrap().clone(),
            // ASCII here; `decode_text_string` would drop the line breaks.
            wording: String::from_utf8(
                annotation
                    .get(b"Contents")
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_vec(),
            )
            .unwrap(),
            rect: rect.try_into().unwrap(),
        });
    }
    let mut text: String = document.extract_text(&[1]).unwrap();
    text.retain(|letter| !letter.is_whitespace());
    (comments, text)
}

#[cfg(feature = "pdf-ops")]
fn commented(deck: &[u8]) -> (Vec<ChartComment>, String) {
    let options = ConvertOptions {
        chart_text_comments: true,
        ..ConvertOptions::default()
    };
    commented_with(deck, &options)
}

/// A name cut short has a comment that tells which of its letters show, and
/// those are in the page's text in that order.
#[cfg(feature = "pdf-ops")]
#[test]
fn a_comment_tells_what_shows_of_a_cut_name() {
    for family in [COLUMNS, BARS] {
        let xml: String = chart_xml(2, family, &names(&[LONG_NAME; 9]), &[3.0; 9], 18);
        let (comments, text) = commented(&deck(&xml, None));
        assert_eq!(comments.len(), 9, "{family:?}");
        let mut boxes: Vec<[f32; 4]> = Vec::new();
        for comment in &comments {
            assert_eq!(
                (comment.name("Kind"), comment.name("Role")),
                ("Cut", "Category")
            );
            assert_eq!(comment.data.get(b"Version").unwrap().as_i64().unwrap(), 1);
            assert_eq!(comment.whole(), [LONG_NAME]);
            assert_eq!(comment.wording, format!("Full axis text: {LONG_NAME}"));
            let shown: String = comment.shown();
            assert!(LONG_NAME.starts_with(&shown) && shown.len() < LONG_NAME.len());
            assert_eq!(comment.in_ranges(), shown);
            let ellipsis: bool = comment
                .data
                .get(b"AddedEllipsis")
                .unwrap()
                .as_bool()
                .unwrap();
            let mut drawn: String = shown.split_whitespace().collect();
            drawn.extend(ellipsis.then_some('\u{2026}'));
            assert_eq!(text.matches(&drawn).count(), 9, "{drawn}");
            boxes.push(comment.rect);
        }
        // Each box holds its own label: the middle of none is in another's.
        for (at, [x0, y0, x1, y1]) in boxes.iter().enumerate() {
            let (x, y) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let holds = |b: &&[f32; 4]| (b[0]..b[2]).contains(&x) && (b[1]..b[3]).contains(&y);
            // Turned labels stand close, so their upright boxes overlap.
            if family == BARS {
                assert_eq!(boxes.iter().filter(holds).count(), 1, "{at}");
            }
            assert!(*x0 >= 120.0 && *x1 <= 600.0 && x0 < x1 && y0 < y1);
        }
    }
}

/// The option changes nothing but the comments, and without it there are none.
#[cfg(feature = "pdf-ops")]
#[test]
fn chart_comments_leave_the_page_alone() {
    let xml: String = chart_xml(2, COLUMNS, &names(&[LONG_NAME; 9]), &[3.0; 9], 18);
    let deck: Vec<u8> = deck(&xml, None);
    let contents = |options: &ConvertOptions| {
        let pdf = crate::convert_bytes(&deck, crate::config::Format::Pptx, options).unwrap();
        let document = lopdf::Document::load_mem(&pdf.pdf).unwrap();
        let page: lopdf::ObjectId = document.get_pages()[&1];
        document.get_page_content(page)
    };
    let with = ConvertOptions {
        chart_text_comments: true,
        ..ConvertOptions::default()
    };
    assert_eq!(contents(&with), contents(&ConvertOptions::default()));
    assert!(
        commented_with(&deck, &ConvertOptions::default())
            .0
            .is_empty()
    );
}

/// The names that a legend has no room for share a comment over the others;
/// one that its author deleted is in none.
#[cfg(feature = "pdf-ops")]
#[test]
fn names_left_out_of_a_legend_share_a_comment() {
    let all: Vec<String> = (0..60).map(|at| format!("Entry {at}x")).collect();
    let entry = r#"<c:legendEntry><c:idx val="59"/><c:delete val="1"/></c:legendEntry>"#;
    let xml: String = chart_xml(2, COLUMNS, &names(&["A", "B"]), &[1.0; 2], 14)
        .replace("</c:plotArea>", &legend("r", entry));
    let from: usize = xml.find("<c:ser>").unwrap();
    let to: usize = xml.find("</c:ser>").unwrap() + "</c:ser>".len();
    let series: String = (all.iter().enumerate())
        .map(|(at, name)| {
            let name = format!("<c:tx><c:v>{name}</c:v></c:tx>");
            let order = format!(r#"<c:idx val="{at}"/><c:order val="{at}"/>{name}"#);
            xml[from..to].replace(r#"<c:idx val="0"/><c:order val="0"/>"#, &order)
        })
        .collect();
    let xml: String = format!("{}{series}{}", &xml[..from], &xml[to..]);
    let (comments, text) = commented(&deck(&xml, None));
    assert_eq!(comments.len(), 1);
    let comment = &comments[0];
    assert_eq!(
        (comment.name("Kind"), comment.name("Role")),
        ("Dropped", "Legend")
    );
    assert!(comment.data.get(b"VisibleText").is_err());
    let left_out: Vec<String> = comment.whole();
    assert!(!left_out.is_empty());
    assert!(!left_out.contains(&all[59]) && !text.contains("Entry59x"));
    for (at, name) in all[..59].iter().enumerate() {
        let shows: bool = text.contains(&format!("Entry{at}x"));
        assert_ne!(shows, left_out.iter().any(|left| left == name), "{name}");
    }
    let wording = "Full legend text, not shown for lack of room:\n";
    assert_eq!(comment.wording, format!("{wording}{}", left_out.join("\n")));
}

/// A label that a piece of a treemap or a sunburst has no room for has its
/// comment there.
#[cfg(feature = "pdf-ops")]
#[test]
fn labels_left_out_of_a_piece_have_a_comment_on_it() {
    let long = "Branch of a very long name that nothing holds in one line";
    for layout in ["treemap", "sunburst"] {
        let deck: Vec<u8> = extended_deck(layout);
        let chart: String = part_text(&deck, "ppt/charts/chart1.xml").replace("Leaf0", long);
        let deck: Vec<u8> = with_parts(&deck, &[("ppt/charts/chart1.xml", &chart)]);
        let (comments, _) = commented(&deck);
        let mut on = comments.iter().filter(|comment| comment.whole() == [long]);
        let comment = on.next().expect(layout);
        assert_eq!(
            (comment.name("Kind"), comment.name("Role")),
            ("Dropped", "Label")
        );
        let [x0, y0, x1, y1] = comment.rect;
        assert!(x1 - x0 < 480.0 && y1 - y0 < 320.0 && on.next().is_none());
    }
}

/// A tagged PDF, as PDF/UA wants it, names the comments in its structure, and
/// PDF/A takes them.
#[cfg(feature = "pdf-ops")]
#[test]
fn chart_comments_are_tagged_in_a_tagged_pdf() {
    let xml: String = chart_xml(2, COLUMNS, &names(&[LONG_NAME; 9]), &[3.0; 9], 18);
    let options = ConvertOptions {
        chart_text_comments: true,
        tagged: true,
        ..ConvertOptions::default()
    };
    let pdf = crate::convert_bytes(&deck(&xml, None), crate::config::Format::Pptx, &options);
    let document = lopdf::Document::load_mem(&pdf.unwrap().pdf).unwrap();
    let root = document.catalog().unwrap().get(b"StructTreeRoot").unwrap();
    let root = document
        .get_dictionary(root.as_reference().unwrap())
        .unwrap();
    let (_, parents) = document
        .dereference(root.get(b"ParentTree").unwrap())
        .unwrap();
    let places = parents
        .as_dict()
        .unwrap()
        .get(b"Nums")
        .unwrap()
        .as_array()
        .unwrap();
    let page: lopdf::ObjectId = document.get_pages()[&1];
    let annotations = document.get_page_annotations(page).unwrap();
    assert_eq!(annotations.len(), 9);
    for annotation in annotations {
        let key = annotation.get(b"StructParent").unwrap();
        let at: usize = places.chunks(2).position(|pair| pair[0] == *key).unwrap() * 2 + 1;
        let place = document
            .get_dictionary(places[at].as_reference().unwrap())
            .unwrap();
        assert_eq!(place.get(b"S").unwrap().as_name().unwrap(), b"Annot");
        let object = place
            .get(b"K")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Obj")
            .unwrap();
        let object = document
            .get_dictionary(object.as_reference().unwrap())
            .unwrap();
        assert_eq!(object.get(b"NM").unwrap(), annotation.get(b"NM").unwrap());
    }
}

/// A large sheet is converted in parts, which are merged with their comments.
#[cfg(feature = "pdf-ops")]
#[test]
fn chart_comments_survive_a_merge() {
    let xml: String = chart_xml(2, COLUMNS, &names(&[LONG_NAME; 9]), &[3.0; 9], 18);
    let options = ConvertOptions {
        chart_text_comments: true,
        ..ConvertOptions::default()
    };
    let deck: Vec<u8> = deck(&xml, None);
    let pdf: Vec<u8> = crate::convert_bytes(&deck, crate::config::Format::Pptx, &options)
        .unwrap()
        .pdf;
    let merged: Vec<u8> = crate::pdf_ops::merge(&[&pdf, &pdf]).unwrap();
    let document = lopdf::Document::load_mem(&merged).unwrap();
    let pages = document.get_pages();
    assert_eq!(pages.len(), 2);
    for page in pages.into_values() {
        let annotations = document.get_page_annotations(page).unwrap();
        let marked = |one: &&lopdf::Dictionary| one.has(b"Office2PDF_ChartText");
        assert_eq!(annotations.into_iter().filter(marked).count(), 9);
    }
}

/// A funnel's bar without a length has no room for its label, nor for a
/// comment of its own.
#[cfg(feature = "pdf-ops")]
#[test]
fn a_label_of_a_bar_without_length_has_a_comment() {
    let series = r#"<cx:series layoutId="funnel"><cx:dataLabels><cx:visibility categoryName="1" value="0"/></cx:dataLabels><cx:dataId val="0"/></cx:series>"#;
    let deck: Vec<u8> = extended_deck("funnel");
    let chart: String = part_text(&deck, "ppt/charts/chart1.xml");
    let from: usize = chart.find("<cx:series ").unwrap();
    let to: usize = chart.find("</cx:series>").unwrap() + "</cx:series>".len();
    let chart: String = format!("{}{series}{}", &chart[..from], &chart[to..])
        .replace(r#"type="size""#, r#"type="val""#);
    // The first value becomes nothing.
    let at: usize = chart.find(r#"type="val""#).unwrap();
    let value: usize = at + chart[at..].find(r#"<cx:pt idx="0">"#).unwrap() + 15;
    let end: usize = value + chart[value..].find('<').unwrap();
    let chart: String = format!("{}0{}", &chart[..value], &chart[end..]);
    let deck: Vec<u8> = with_parts(&deck, &[("ppt/charts/chart1.xml", &chart)]);
    let (comments, _) = commented(&deck);
    let held: Vec<String> = comments.iter().flat_map(ChartComment::whole).collect();
    assert!(held.contains(&"Leaf0".to_string()), "{held:?}");
}

/// A chart that hangs off its slide loses names there, whatever a copy of it
/// on another slide shows.
#[cfg(feature = "pdf-ops")]
#[test]
fn a_name_off_the_slide_has_a_comment() {
    let xml: String = chart_xml(2, BARS, &names(&["North", "South", "West"]), &[3.0; 3], 18);
    let deck: Vec<u8> = deck(&xml, None);
    let whole: String = part_text(&deck, "ppt/slides/slide1.xml");
    let off: String = whole.replace(r#"x="1524000""#, r#"x="-1524000""#);
    let list: String = part_text(&deck, "ppt/presentation.xml").replace(
        "</p:sldIdLst>",
        r#"<p:sldId id="257" r:id="rId9"/></p:sldIdLst>"#,
    );
    let link =
        format!(r#"<Relationship Id="rId9" Type="{RELS}/slide" Target="slides/slide2.xml"/>"#);
    let links: String = part_text(&deck, "ppt/_rels/presentation.xml.rels")
        .replace("</Relationships>", &format!("{link}</Relationships>"));
    let (comments, text) = commented(&with_parts(
        &deck,
        &[
            ("ppt/slides/slide1.xml", &off),
            ("ppt/slides/slide2.xml", &whole),
            (
                "ppt/slides/_rels/slide2.xml.rels",
                &part_text(&deck, "ppt/slides/_rels/slide1.xml.rels"),
            ),
            ("ppt/presentation.xml", &list),
            ("ppt/_rels/presentation.xml.rels", &links),
        ],
    ));
    assert!(!text.contains("North"));
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].whole(), ["North", "South", "West"]);
}
