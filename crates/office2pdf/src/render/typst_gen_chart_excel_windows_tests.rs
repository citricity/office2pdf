//! Worksheet charts laid out for Windows: synthetic chart parts against the
//! geometry of Excel's own exports of them, in points from the chart's corner.

use super::*;

const NS: &str = r#"xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;
/// The chart every measurement was taken on.
const FRAME: (f64, f64) = (387.0, 209.0);

fn windows_chart(xml: &str) -> Chart {
    let colors = std::collections::HashMap::new();
    let aliases = std::collections::HashMap::new();
    let scheme = crate::parser::drawingml::SchemeColors {
        colors: &colors,
        aliases: &aliases,
    };
    let mut chart: Chart =
        crate::parser::chart::parse_chart_xml(xml, &scheme).expect("the chart part parses");
    chart.host = crate::ir::ChartHost::Spreadsheet;
    chart.axis_details.windows_worksheet = true;
    chart.text_font_family = Some("Calibri".to_string());
    chart
}

fn source_in(xml: &str, (width, height): (f64, f64)) -> String {
    let mut source = String::new();
    generate_chart_in(&mut source, &windows_chart(xml), Some((width, height)));
    source
}

fn points(values: &[String], tag: &str) -> String {
    let points: String = values
        .iter()
        .enumerate()
        .map(|(at, value)| format!(r#"<c:pt idx="{at}"><c:v>{value}</c:v></c:pt>"#))
        .collect();
    format!(
        r#"<c:{tag}><c:ptCount val="{}"/>{points}</c:{tag}>"#,
        values.len()
    )
}

fn numbers(values: &[f64]) -> String {
    points(
        &values.iter().map(f64::to_string).collect::<Vec<String>>(),
        "numLit",
    )
}

/// `count` categories called `stem1`, `stem2` and so on.
fn categories(stem: &str, count: usize) -> Vec<String> {
    (1..=count).map(|at| format!("{stem}{at}")).collect()
}

fn text_size(hundredths: u32) -> String {
    format!(
        r#"<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="{hundredths}" b="0"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#
    )
}

fn title(text: &str, hundredths: u32) -> String {
    format!(
        r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:pPr><a:defRPr sz="{hundredths}"/></a:pPr><a:r><a:rPr lang="en-US" sz="{hundredths}"/><a:t>{text}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#
    )
}

fn series(at: usize, properties: &str, cats: &[String], values: &[f64]) -> String {
    format!(
        r#"<c:ser><c:idx val="{at}"/><c:order val="{at}"/><c:tx><c:v>S{n}</c:v></c:tx>{properties}<c:cat>{cats}</c:cat><c:val>{values}</c:val></c:ser>"#,
        n = at + 1,
        cats = points(cats, "strLit"),
        values = numbers(values),
    )
}

/// An axis of 9pt labels with nothing but them, `extra` before `c:crossAx`.
fn axis(tag: &str, (id, cross): (u8, u8), position: &str, title: &str, extra: &str) -> String {
    let lines: &str = if tag == "valAx" {
        "<c:majorGridlines/>"
    } else {
        ""
    };
    format!(
        r#"<c:{tag}><c:axId val="{id}"/><c:scaling/><c:delete val="0"/><c:axPos val="{position}"/>{lines}{title}<c:majorTickMark val="out"/><c:tickLblPos val="nextTo"/>{size}<c:crossAx val="{cross}"/>{extra}</c:{tag}>"#,
        size = text_size(900),
    )
}

/// A chart part: its title, its plot area and its legend.
fn part(title: &str, plot: &str, legend: &str) -> String {
    let untitled: &str = if title.is_empty() {
        r#"<c:autoTitleDeleted val="1"/>"#
    } else {
        ""
    };
    format!(
        r#"<c:chartSpace {NS}><c:roundedCorners val="0"/><c:chart>{title}{untitled}<c:plotArea><c:layout/>{plot}</c:plotArea>{legend}</c:chart></c:chartSpace>"#
    )
}

fn legend(position: &str) -> String {
    format!(
        r#"<c:legend><c:legendPos val="{position}"/><c:overlay val="0"/>{}</c:legend>"#,
        text_size(900)
    )
}

fn bars(direction: &str, series: &str, axes: &str) -> String {
    format!(
        r#"<c:barChart><c:barDir val="{direction}"/><c:grouping val="clustered"/><c:varyColors val="0"/>{series}<c:gapWidth val="150"/><c:axId val="1"/><c:axId val="2"/></c:barChart>{axes}"#
    )
}

/// A column chart of `cats`, or a bar chart of them.
fn bar_plot(direction: &str, cats: &[String], values: &[f64]) -> String {
    let (category, value) = if direction == "bar" {
        ("l", "b")
    } else {
        ("b", "l")
    };
    let axes: String =
        axis("catAx", (1, 2), category, "", "") + &axis("valAx", (2, 1), value, "", "");
    bars(direction, &series(0, "", cats, values), &axes)
}

fn lines(series: &str, extra: &str) -> String {
    format!(
        r#"<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{series}{extra}<c:marker val="1"/><c:axId val="1"/><c:axId val="2"/></c:lineChart>{}{}"#,
        axis("catAx", (1, 2), "b", "", ""),
        axis("valAx", (2, 1), "l", "", ""),
    )
}

/// The number after `key` in `line`.
fn number_after(line: &str, key: &str) -> Option<f64> {
    let rest: &str = &line[line.find(key)? + key.len()..];
    let end: usize = rest
        .find(|letter: char| !(letter.is_ascii_digit() || "-.".contains(letter)))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// Where `text` is set: the baseline of its line.
fn baseline_of(source: &str, text: &str) -> f64 {
    let line: &str = source
        .lines()
        .find(|line| line.ends_with(&format!("[{text}]]])")))
        .unwrap_or_else(|| panic!("{text} is printed: {source}"));
    number_after(line, "dy: ").expect("the text is placed")
}

/// The left end, right end and height of every rule across the plot.
fn level_rules(source: &str) -> Vec<(f64, f64, f64)> {
    source
        .lines()
        .filter(|line| line.contains("line(end: (") && line.contains(", 0pt)"))
        .filter_map(|line| {
            let x: f64 = number_after(line, "dx: ")?;
            Some((
                x,
                x + number_after(line, "line(end: (")?,
                number_after(line, "dy: ")?,
            ))
        })
        .filter(|(from, to, _)| to - from > 60.0)
        .collect()
}

/// The plot's distances from the chart's left, top, right and bottom edges,
/// read off its gridlines.
fn insets(source: &str, (width, height): (f64, f64)) -> [f64; 4] {
    let rules: Vec<(f64, f64, f64)> = level_rules(source);
    let least = |pick: fn(&(f64, f64, f64)) -> f64| rules.iter().map(pick).fold(f64::MAX, f64::min);
    [
        least(|rule| rule.0),
        least(|rule| rule.2),
        width + least(|rule| -rule.1),
        height + least(|rule| -rule.2),
    ]
}

fn assert_insets(source: &str, frame: (f64, f64), excel: [f64; 4]) {
    let ours: [f64; 4] = insets(source, frame);
    for (side, (ours, excel)) in ours.iter().zip(excel).enumerate() {
        assert!(
            (ours - excel).abs() < 0.35,
            "side {side}: {ours} for Excel's {excel}: {source}"
        );
    }
}

const FOUR: [f64; 4] = [3.0, 5.0, 2.0, 6.0];

#[test]
fn a_plain_plot_stands_where_excel_puts_it() {
    let source = source_in(
        &part("", &bar_plot("col", &categories("C", 4), &FOUR), ""),
        FRAME,
    );
    assert_insets(&source, FRAME, [19.4, 11.0, 11.0, 23.2]);
    assert!((baseline_of(&source, "7") - 13.5).abs() < 0.3, "{source}");
    assert!((baseline_of(&source, "C1") - 200.1).abs() < 0.3, "{source}");
}

#[test]
fn a_title_and_a_legend_take_the_bands_excel_gives_them() {
    let plot = bar_plot("col", &categories("C", 4), &FOUR);
    let titled = source_in(&part(&title("Title", 1400), &plot, ""), FRAME);
    assert_insets(&titled, FRAME, [19.4, 37.1, 11.0, 23.2]);
    let below = source_in(&part("", &plot, &legend("b")), FRAME);
    assert_insets(&below, FRAME, [19.4, 11.0, 11.0, 46.1]);
    let beside = source_in(&part("", &plot, &legend("r")), FRAME);
    assert_insets(&beside, FRAME, [19.4, 11.0, 41.6, 23.2]);
}

/// A legend in the corner keeps the plot clear of its rows and its column.
#[test]
fn a_top_right_legend_takes_its_rows_off_the_plots_top_too() {
    let cats = categories("C", 4);
    let three: String = (0..3).map(|at| series(at, "", &cats, &FOUR)).collect();
    let axes: String = axis("catAx", (1, 2), "b", "", "") + &axis("valAx", (2, 1), "l", "", "");
    let source = source_in(&part("", &bars("col", &three, &axes), &legend("tr")), FRAME);
    assert_insets(&source, FRAME, [19.4, 61.6, 41.6, 29.2]);
}

/// A legend whose file states its box fills it: rows as high as the box lets
/// them be, and as few columns as give the same rows.
#[test]
fn a_legend_spreads_over_the_box_the_file_states() {
    let names = ["One", "Two", "Three", "Four", "Five", "Six"];
    let start_of = |source: &str, name: &str| -> f64 {
        let line: &str = source
            .lines()
            .find(|line| line.ends_with(&format!("[{name}]]])")))
            .unwrap_or_else(|| panic!("{name} is printed: {source}"));
        number_after(line, "dx: ").expect("the text is placed")
    };
    // Its position, its box, and where Excel starts the text of each entry.
    for (count, position, [x, y, w, h], excel) in [
        (
            4,
            "r",
            [0.65, 0.2, 0.2, 0.4],
            vec![(263.4, 56.9), (263.4, 78.5), (263.4, 100.1), (263.4, 121.7)],
        ),
        // Two columns of two.
        (
            4,
            "r",
            [0.65, 0.2, 0.3, 0.4],
            vec![(254.4, 67.7), (308.4, 67.7), (254.4, 110.9), (308.4, 110.9)],
        ),
        // No room for the fourth.
        (
            4,
            "r",
            [0.75, 0.05, 0.2, 0.15],
            vec![(299.0, 19.0), (299.0, 29.9), (299.0, 40.7)],
        ),
        // Three columns, though four would fit.
        (
            6,
            "b",
            [0.1, 0.75, 0.4, 0.2],
            vec![
                (54.9, 175.7),
                (102.9, 175.7),
                (150.9, 175.7),
                (54.9, 197.3),
                (102.9, 197.3),
                (150.9, 197.3),
            ],
        ),
        // One row, the entries equally far apart.
        (
            6,
            "b",
            [0.1, 0.75, 0.6, 0.2],
            vec![
                (54.7, 186.5),
                (89.2, 186.5),
                (124.0, 186.5),
                (165.2, 186.5),
                (201.4, 186.5),
                (235.3, 186.5),
            ],
        ),
    ] {
        let cats = categories("C", 4);
        let drawn: String = names[..count]
            .iter()
            .enumerate()
            .map(|(at, name)| {
                series(at, "", &cats, &[4.0, 7.0, 3.0, 6.0]).replace(
                    &format!("<c:v>S{}</c:v>", at + 1),
                    &format!("<c:v>{name}</c:v>"),
                )
            })
            .collect();
        let axes: String = axis("catAx", (1, 2), "b", "", "") + &axis("valAx", (2, 1), "l", "", "");
        let layout = format!(
            r#"<c:legend><c:legendPos val="{position}"/><c:layout><c:manualLayout><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="{x}"/><c:y val="{y}"/><c:w val="{w}"/><c:h val="{h}"/></c:manualLayout></c:layout>{}</c:legend>"#,
            text_size(1000)
        );
        let source = source_in(
            &part("", &bars("col", &drawn, &axes), &layout),
            (360.0, 216.0),
        );
        let entries = names[..count]
            .iter()
            .filter(|name| source.contains(&format!("[{name}]")));
        assert_eq!(entries.count(), excel.len(), "{source}");
        for (name, (x, y)) in names.iter().zip(excel) {
            let at: (f64, f64) = (start_of(&source, name), baseline_of(&source, name));
            assert!(
                (at.0 - x).abs() < 0.5 && (at.1 - y).abs() < 0.3,
                "{position} {w} {name}: {at:?} for {x}, {y}"
            );
        }
    }
}

#[test]
fn a_secondary_axis_prints_its_title() {
    let cats = categories("C", 4);
    let plot = format!(
        r#"{}<c:lineChart><c:grouping val="standard"/>{}<c:axId val="3"/><c:axId val="4"/></c:lineChart>{}{}"#,
        bar_plot("col", &cats, &FOUR),
        series(1, "", &cats, &[30.0, 20.0, 40.0, 10.0]),
        axis("catAx", (3, 4), "b", "", "").replace(r#"delete val="0""#, r#"delete val="1""#),
        axis(
            "valAx",
            (4, 3),
            "r",
            &title("Other scale", 1000),
            r#"<c:crosses val="max"/>"#
        ),
    );
    let source = source_in(&part("", &plot, ""), FRAME);
    assert!(source.contains("[Other scale]"), "{source}");
}

/// A four-category column chart whose two axes hold `category` and `value` in
/// place of their orientation, and what follows their crossing axis.
fn posed_columns(category: (&str, &str), value: (&str, &str)) -> String {
    let posed = |xml: String, orientation: &str| {
        xml.replace(
            "<c:scaling/>",
            &format!(r#"<c:scaling><c:orientation val="{orientation}"/></c:scaling>"#),
        )
    };
    let axes: String = posed(axis("catAx", (1, 2), "b", "", category.1), category.0)
        + &posed(axis("valAx", (2, 1), "l", "", value.1), value.0);
    let bars = bars(
        "col",
        &series(0, "", &categories("C", 4), &[-30.0, 70.0, -40.0, 90.0]),
        &axes,
    );
    source_in(&part("", &bars, ""), FRAME)
}

/// Where the line holding `text` starts, across the chart.
fn left_of(source: &str, text: &str) -> f64 {
    let line: &str = source
        .lines()
        .find(|line| line.ends_with(&format!("[{text}]]])")))
        .unwrap_or_else(|| panic!("{text} is printed: {source}"));
    number_after(line, "dx: ").expect("the text is placed")
}

/// The category axis stands where it says it crosses the value axis, with its
/// labels, and the bars grow from it.
#[test]
fn the_category_axis_crosses_where_it_says() {
    let plain = ("minMax", "");
    let at_foot = posed_columns(("minMax", r#"<c:crosses val="min"/>"#), plain);
    // Below the plot, clear of its last label.
    assert!(baseline_of(&at_foot, "C1") > baseline_of(&at_foot, r"\-60") + 8.0);
    let inside = posed_columns(("minMax", r#"<c:crossesAt val="20"/>"#), plain);
    assert!(baseline_of(&inside, "C1") > baseline_of(&inside, "20"));
    assert!(baseline_of(&inside, "C1") < baseline_of(&inside, "0") + 4.0);
    let at_head = posed_columns(("minMax", r#"<c:crosses val="max"/>"#), plain);
    assert!(baseline_of(&at_head, "C1") < baseline_of(&at_head, "100"));
}

/// A reversed axis runs the other way, and takes the axis crossing it along.
#[test]
fn reversed_axes_run_the_other_way() {
    let mirrored = posed_columns(("maxMin", ""), ("minMax", ""));
    assert!(left_of(&mirrored, "C4") < left_of(&mirrored, "C1"));
    assert!(left_of(&mirrored, "100") > left_of(&mirrored, "C1"));
    let hanging = posed_columns(("minMax", ""), ("maxMin", ""));
    assert!(baseline_of(&hanging, "100") > baseline_of(&hanging, r"\-60"));
    assert!(baseline_of(&hanging, "C1") < baseline_of(&hanging, "0"));
}

/// Minor gridlines run under the major ones, a fifth of a unit apart.
#[test]
fn minor_gridlines_split_a_unit_in_five() {
    let plot = bar_plot("col", &categories("C", 4), &FOUR).replace(
        "<c:majorGridlines/>",
        "<c:majorGridlines/><c:minorGridlines/>",
    );
    let source = source_in(&part("", &plot, ""), FRAME);
    let minor = source.matches("0.75pt + rgb(188, 188, 188)").count();
    let major = level_rules(&source).len() - minor - 1;
    assert_eq!(minor, (major - 1) * 4, "{source}");
}

/// Category labels too wide for their slots lean at 45 degrees while a line
/// still fits there, and those longer than half the chart are cut short.
#[test]
fn wide_category_labels_lean_and_long_ones_are_cut_short() {
    let leaning = source_in(
        &part(
            "",
            &bar_plot("col", &categories("LongwordX", 8), &[4.0; 8]),
            "",
        ),
        FRAME,
    );
    assert_eq!(leaning.matches("rotate(-45deg").count(), 8, "{leaning}");
    let cats = categories("Averyveryverylongcategorynamehere", 20);
    let cut = source_in(&part("", &bar_plot("col", &cats, &[4.0; 20]), ""), FRAME);
    assert_eq!(cut.matches("rotate(-45deg").count(), 20, "{cut}");
    assert_eq!(cut.matches('\u{2026}').count(), 20, "{cut}");
    let bottom: f64 = insets(&cut, FRAME)[3];
    assert!((bottom - 97.1).abs() < 4.0, "Excel leaves 97.1: {bottom}");
}

#[test]
fn a_stated_label_skip_shows_every_nth_category() {
    let axes: String = axis("catAx", (1, 2), "b", "", r#"<c:tickLblSkip val="3"/>"#)
        + &axis("valAx", (2, 1), "l", "", "");
    let plot = bars("col", &series(0, "", &categories("C", 9), &[2.0; 9]), &axes);
    let source = source_in(&part("", &plot, ""), FRAME);
    for (label, shown) in [
        ("C1", true),
        ("C2", false),
        ("C4", true),
        ("C6", false),
        ("C7", true),
    ] {
        assert_eq!(
            source.contains(&format!("[{label}]")),
            shown,
            "{label}: {source}"
        );
    }
}

/// A bar chart whose slots are shorter than a line labels every other
/// category: at 9pt, from 16 of them in 175pt.
#[test]
fn a_crowded_bar_chart_skips_category_labels() {
    for (count, shown) in [(14, 14), (16, 8), (40, 14), (60, 15)] {
        let source = source_in(
            &part(
                "",
                &bar_plot("bar", &categories("Cat", count), &vec![3.0; count]),
                "",
            ),
            FRAME,
        );
        assert_eq!(source.matches("[Cat").count(), shown, "{count}: {source}");
    }
}

#[test]
fn a_bar_charts_category_label_breaks_at_half_the_chart() {
    let cats = vec!["Several plain words that together overrun half of this chart".to_string()];
    let source = source_in(&part("", &bar_plot("bar", &cats, &[3.0]), ""), FRAME);
    assert_eq!(source.matches("[Several").count(), 1, "{source}");
    assert!(
        !source.contains("of this chart]")
            || !source.contains("[Several plain words that together overrun half of this chart]")
    );
}

/// Across a bar chart 9pt labels stand some 31pt apart or further.
#[test]
fn a_horizontal_value_axis_labels_as_densely_as_excels() {
    let ticks = |width: f64| -> usize {
        let source = source_in(
            &part(
                "",
                &bar_plot("bar", &categories("C", 4), &[1.2, 3.1, 2.2, 4.7]),
                "",
            ),
            (width, 209.0),
        );
        (0..=9)
            .filter(|tick| source.contains(&format!("[{tick}]")))
            .count()
    };
    assert_eq!(ticks(180.0), 4, "0, 2, 4, 6");
    assert_eq!(ticks(200.0), 6, "0 to 5");
}

/// An automatic marker is 7pt across and outlined in its series' colour; one
/// whose size is stated keeps it.
#[test]
fn automatic_markers_are_seven_points_across() {
    let cats = categories("C", 3);
    let source = source_in(
        &part("", &lines(&series(0, "", &cats, &[2.0, 2.0, 2.0]), ""), ""),
        FRAME,
    );
    let diamond: &str = source
        .lines()
        .find(|line| line.contains("polygon(fill: rgb") && line.contains("0.75pt + rgb"))
        .expect("a marker is drawn");
    let corners: Vec<f64> = diamond
        .split("), (")
        .filter_map(|corner| {
            corner
                .trim_start_matches(|l: char| !l.is_ascii_digit())
                .split("pt")
                .next()?
                .parse()
                .ok()
        })
        .collect();
    let right: f64 = corners[1..].iter().copied().fold(f64::MIN, f64::max);
    let left: f64 = corners[1..].iter().copied().fold(f64::MAX, f64::min);
    assert!((right - left - 7.0).abs() < 0.01, "{diamond}");
}

#[test]
fn high_low_lines_join_each_categorys_extremes() {
    let cats = categories("C", 3);
    let both = series(0, "", &cats, &[2.0, 3.0, 2.0]) + &series(1, "", &cats, &[4.0, 5.0, 4.0]);
    let upright = |source: &str| source.matches("line(end: (0pt, ").count();
    let without = upright(&source_in(&part("", &lines(&both, ""), ""), FRAME));
    let with = upright(&source_in(
        &part("", &lines(&both, "<c:hiLowLines/>"), ""),
        FRAME,
    ));
    assert_eq!(with - without, 3);
}

#[test]
fn drop_lines_run_from_the_highest_point_to_the_axis() {
    let cats = categories("C", 3);
    let both = series(0, "", &cats, &[2.0, 3.0, 2.0]) + &series(1, "", &cats, &[4.0, 5.0, 4.0]);
    let upright = |extra: &str| -> Vec<f64> {
        source_in(&part("", &lines(&both, extra), ""), FRAME)
            .lines()
            .filter(|line| line.contains("line(end: (0pt, "))
            .filter_map(|line| number_after(line, "line(end: (0pt, "))
            .collect()
    };
    let (without, with) = (upright(""), upright("<c:dropLines/>"));
    assert_eq!(with.len() - without.len(), 3);
    // The tallest stands for the highest value.
    let mut heights: Vec<f64> = with
        .into_iter()
        .map(f64::abs)
        .filter(|height| *height > 20.0)
        .collect();
    heights.sort_by(f64::total_cmp);
    assert!((heights[0] / heights[2] - 0.8).abs() < 0.01, "{heights:?}");
}

#[test]
fn up_and_down_bars_reach_from_the_first_line_to_the_last() {
    let cats = categories("C", 2);
    let both = series(0, "", &cats, &[2.0, 5.0]) + &series(1, "", &cats, &[4.0, 3.0]);
    let bars = r#"<c:upDownBars><c:gapWidth val="100"/><c:upBars><c:spPr><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></c:spPr></c:upBars><c:downBars/></c:upDownBars>"#;
    let source = source_in(&part("", &lines(&both, bars), ""), FRAME);
    let bar = |fill: &str| -> (f64, f64) {
        let line: &str = source
            .lines()
            .find(|line| line.contains("rect(") && line.contains(fill))
            .unwrap_or_else(|| panic!("no bar in {fill}: {source}"));
        (
            number_after(line, "width: ").unwrap(),
            number_after(line, "height: ").unwrap(),
        )
    };
    let (up, down) = (bar("fill: rgb(0, 255, 0)"), bar("fill: rgb(63, 63, 63)"));
    assert!((up.1 - down.1).abs() < 0.01, "{up:?} {down:?}");
    assert!((up.0 - down.0).abs() < 0.01 && up.0 > 60.0, "{up:?}");
}

#[test]
fn series_lines_join_stacked_bars() {
    let cats = categories("C", 3);
    let both = series(0, "", &cats, &[2.0, 3.0, 2.0]) + &series(1, "", &cats, &[4.0, 5.0, 4.0]);
    let axes: String = axis("catAx", (1, 2), "b", "", "") + &axis("valAx", (2, 1), "l", "", "");
    let stacked = |extra: &str| {
        let plot = format!(
            r#"<c:barChart><c:barDir val="col"/><c:grouping val="stacked"/><c:varyColors val="0"/>{both}<c:gapWidth val="100"/><c:overlap val="100"/>{extra}<c:axId val="1"/><c:axId val="2"/></c:barChart>{axes}"#
        );
        source_in(&part("", &plot, ""), FRAME)
            .matches("line(")
            .count()
    };
    // Two series over two gaps.
    assert_eq!(stacked("<c:serLines/>") - stacked(""), 4);
}

#[test]
fn a_stock_chart_is_drawn_and_keeps_its_table_in_other_layouts() {
    let cats = categories("Day", 3);
    let prices = series(0, "", &cats, &[2.0, 3.0, 2.0]) + &series(1, "", &cats, &[4.0, 5.0, 4.0]);
    let plot = format!(
        "<c:stockChart>{prices}<c:hiLowLines/><c:axId val=\"1\"/><c:axId val=\"2\"/></c:stockChart>{}{}",
        axis("catAx", (1, 2), "b", "", ""),
        axis("valAx", (2, 1), "l", "", ""),
    );
    let mut chart: Chart = windows_chart(&part("", &plot, ""));
    let written = |chart: &Chart| {
        let mut source = String::new();
        generate_chart_in(&mut source, chart, Some(FRAME));
        source
    };
    assert!(!written(&chart).contains("table("));
    chart.host = crate::ir::ChartHost::WordProcessing;
    chart.axis_details.windows_worksheet = false;
    assert!(written(&chart).contains("Stock Chart"));
}

#[test]
fn a_dashed_series_line_and_a_gradient_fill_print_as_such() {
    let cats = categories("C", 3);
    let dashed = r#"<c:spPr><a:ln w="28575"><a:solidFill><a:srgbClr val="4F81BD"/></a:solidFill><a:prstDash val="dash"/></a:ln></c:spPr>"#;
    let source = source_in(
        &part(
            "",
            &lines(&series(0, dashed, &cats, &[2.0, 3.0, 2.0]), ""),
            "",
        ),
        FRAME,
    );
    assert!(source.contains("dash: ("), "{source}");
    let shaded = r#"<c:spPr><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill></c:spPr>"#;
    let axes: String = axis("catAx", (1, 2), "b", "", "") + &axis("valAx", (2, 1), "l", "", "");
    let source = source_in(
        &part(
            "",
            &bars("col", &series(0, shaded, &cats, &[2.0, 3.0, 2.0]), &axes),
            "",
        ),
        FRAME,
    );
    assert_eq!(source.matches("gradient.linear").count(), 3, "{source}");
}

fn pie(tag: &str, labels: &str, extra: &str) -> String {
    format!(
        r#"<c:{tag}><c:varyColors val="1"/>{}{extra}</c:{tag}>"#,
        series(0, labels, &categories("P", 4), &[40.0, 30.0, 20.0, 10.0]),
    )
}

fn shown_labels(settings: &str) -> String {
    format!(r#"<c:dLbls>{}{settings}</c:dLbls>"#, text_size(900))
}

/// The height of the pie: twice the longest way straight from its middle to
/// where a slice's edge starts, which the first slice does at the top.
fn pie_height(source: &str) -> f64 {
    source
        .lines()
        .filter(|line| line.contains("curve.move((") && line.contains("curve.line(("))
        .map(|slice| {
            let y = |key: &str| -> f64 {
                let rest: &str = &slice[slice.find(key).expect("the slice has it") + key.len()..];
                number_after(rest, ", ").expect("a number")
            };
            2.0 * (y("curve.move((") - y("curve.line(("))
        })
        .fold(0.0, f64::max)
}

/// Labels that may stand outside a pie take 14% of it, whatever their size.
#[test]
fn a_pie_with_outside_labels_shrinks_by_a_fixed_share() {
    let bare = pie_height(&source_in(&part("", &pie("pieChart", "", ""), ""), FRAME));
    assert!((bare - 187.0).abs() < 0.3, "{bare}");
    for position in ["", r#"<c:dLblPos val="outEnd"/>"#] {
        let labels = shown_labels(&format!(r#"{position}<c:showVal val="1"/>"#));
        let labelled = pie_height(&source_in(
            &part("", &pie("pieChart", &labels, ""), ""),
            FRAME,
        ));
        assert!(
            (labelled / bare - 0.86).abs() < 0.005,
            "{position}: {labelled}"
        );
    }
    let labels = shown_labels(r#"<c:dLblPos val="ctr"/><c:showVal val="1"/>"#);
    let centred = pie_height(&source_in(
        &part("", &pie("pieChart", &labels, ""), ""),
        FRAME,
    ));
    assert!((centred - bare).abs() < 0.01, "{centred}");
}

/// Without a `c:separator` a label's parts are parted by a comma, and a
/// category from its share by a new line.
#[test]
fn label_parts_without_a_separator_are_joined_as_excel_joins_them() {
    let labels = shown_labels(r#"<c:showVal val="1"/><c:showCatName val="1"/>"#);
    let source = source_in(&part("", &pie("pieChart", &labels, ""), ""), FRAME);
    assert!(source.contains("[P1, 40]"), "{source}");
    let labels = shown_labels(
        "<c:showVal val=\"1\"/><c:showCatName val=\"1\"/><c:separator>\n</c:separator>",
    );
    let source = source_in(&part("", &pie("pieChart", &labels, ""), ""), FRAME);
    assert!(
        source.contains("[P1]") && source.contains("[40]"),
        "{source}"
    );
    let labels = shown_labels(r#"<c:showCatName val="1"/><c:showPercent val="1"/>"#);
    let source = source_in(&part("", &pie("pieChart", &labels, ""), ""), FRAME);
    assert!(
        source.contains("[P1]") && source.contains("[40%]"),
        "{source}"
    );
}

/// Best fit keeps a label in its slice where it fits there, a corner on the
/// pie's edge, and else puts it outside, clear of the pie.
#[test]
fn best_fit_labels_stand_where_excel_puts_them() {
    let cats: Vec<String> = [
        "Foxtrot",
        "Elephant",
        "Cargo ship",
        "Bravo",
        "Cargo ship",
        "Elephant",
        "Hot",
        "Cargo ship",
    ]
    .map(String::from)
    .to_vec();
    let values = [47.0, 42.0, 37.0, 26.0, 24.0, 20.0, 12.0, 8.0];
    let labels = format!(
        r#"<c:dLbls>{}<c:dLblPos val="bestFit"/><c:showCatName val="1"/><c:showPercent val="1"/></c:dLbls>"#,
        text_size(1000)
    );
    let plot = format!(
        r#"<c:pieChart>{}</c:pieChart>"#,
        series(0, &labels, &cats, &values)
    );
    let source = source_in(&part("", &plot, ""), (360.0, 216.0));
    // The middle and the baseline of each label's second line.
    for (percent, x, y) in [
        ("22%", 218.8, 71.3),
        ("19%", 237.0, 142.5),
        ("17%", 180.3, 184.5),
        ("12%", 128.7, 159.0),
        ("11%", 122.5, 117.7),
        ("9%", 96.0, 50.2),
        ("6%", 154.4, 57.0),
        ("4%", 139.0, 26.2),
    ] {
        let line: &str = source
            .lines()
            .find(|line| line.ends_with(&format!("[{percent}]]])")))
            .unwrap_or_else(|| panic!("{percent} is printed: {source}"));
        let middle: f64 = left_of(&source, percent)
            + number_after(line, "box(width: ").expect("the text has a box") / 2.0;
        let baseline: f64 = baseline_of(&source, percent);
        assert!(
            (middle - x).abs() < 7.0 && (baseline - y).abs() < 3.0,
            "{percent}: {middle}, {baseline} for {x}, {y}"
        );
    }
}

/// Excel for Windows prints whole percents that add up to 100.
#[test]
fn a_pies_whole_percents_add_up_to_a_hundred() {
    let printed = |values: &[f64], format: &str| -> Vec<String> {
        let labels = format!(r#"<c:dLbls>{format}<c:showPercent val="1"/></c:dLbls>"#);
        let plot = format!(
            r#"<c:pieChart>{}</c:pieChart>"#,
            series(0, &labels, &categories("P", values.len()), values)
        );
        let source = source_in(&part("", &plot, ""), FRAME);
        source
            .split('[')
            .filter_map(|text| text.split_once("%]"))
            .map(|(percent, _)| percent.to_string())
            .collect()
    };
    for (values, excel) in [
        (vec![1.0; 3], "34 33 33"),
        (vec![1.0; 7], "15 15 14 14 14 14 14"),
        (vec![1.0; 8], "12 12 12 12 13 13 13 13"),
        (vec![1.0, 2.0, 4.0, 8.0, 16.0, 33.0], "2 3 6 12 25 52"),
        (
            vec![7.0, 7.0, 7.0, 9.0, 9.0, 9.0, 1.0],
            "14 14 14 19 19 18 2",
        ),
    ] {
        for format in ["", r#"<c:numFmt formatCode="0%" sourceLinked="0"/>"#] {
            assert_eq!(printed(&values, format).join(" "), excel, "{format}");
        }
    }
    let format = r#"<c:numFmt formatCode="0.0%" sourceLinked="0"/>"#;
    assert_eq!(printed(&[1.0; 3], format).join(" "), "33.3 33.3 33.3");
}

/// A pie of pie, or a bar of pie, of six points in Excel's probe chart.
fn of_pie_source(kind: &str, labels: &str, settings: &str) -> String {
    let labels: String = if labels.is_empty() {
        String::new()
    } else {
        shown_labels(labels)
    };
    let plot = format!(
        r#"<c:ofPieChart><c:ofPieType val="{kind}"/><c:varyColors val="1"/>{}{settings}<c:serLines/></c:ofPieChart>"#,
        series(
            0,
            &labels,
            &categories("P", 6),
            &[30.0, 25.0, 20.0, 10.0, 8.0, 4.0]
        ),
    );
    source_in(&part("", &plot, ""), (360.0, 216.0))
}

/// The middle and radius of each slice, in the order they are drawn.
fn slice_circles(source: &str) -> Vec<(f64, f64)> {
    source
        .lines()
        .filter(|line| line.contains("curve.move((") && line.contains("curve.line(("))
        .map(|slice| {
            let point = |key: &str| -> (f64, f64) {
                let rest: &str = &slice[slice.find(key).expect("the slice has it") + key.len()..];
                (
                    number_after(rest, "").expect("an x"),
                    number_after(rest, ", ").expect("a y"),
                )
            };
            let (centre, rim) = (point("curve.move(("), point("curve.line(("));
            (centre.0, (rim.0 - centre.0).hypot(rim.1 - centre.1))
        })
        .collect()
}

/// The two plots of a pie of pie are laid out like any other Windows chart:
/// as large as the area inside the chart, less a share for outside labels.
#[test]
fn a_pie_of_pie_stands_where_excel_puts_it() {
    // Settings, then the first pie's middle and radius and the second's.
    for (labels, settings, excel) in [
        ("", "", [86.1, 75.1, 292.7, 56.3]),
        ("", r#"<c:gapWidth val="50"/>"#, [95.5, 84.5, 285.6, 63.4]),
        (
            "",
            r#"<c:secondPieSize val="50"/>"#,
            [95.5, 84.5, 306.7, 42.3],
        ),
        (r#"<c:showVal val="1"/>"#, "", [98.6, 65.1, 277.7, 48.8]),
        (
            r#"<c:dLblPos val="ctr"/><c:showVal val="1"/>"#,
            "",
            [86.1, 75.1, 292.7, 56.3],
        ),
    ] {
        let source = of_pie_source("pie", labels, settings);
        let circles = slice_circles(&source);
        assert_eq!(circles.len(), 7, "{source}");
        let (first, second) = (circles[0], circles[6]);
        for (ours, excel) in [first.0, first.1, second.0, second.1].iter().zip(excel) {
            assert!(
                (ours - excel).abs() < 0.15,
                "{labels}{settings}: {ours} for {excel}"
            );
        }
    }
}

#[test]
fn a_bar_of_pies_labels_stand_beside_the_bar() {
    let source = of_pie_source("bar", r#"<c:showVal val="1"/>"#, "");
    let first = slice_circles(&source)[0];
    assert!(
        (first.0 - 127.8).abs() < 0.15 && (first.1 - 83.5).abs() < 0.15,
        "{first:?}"
    );
    let bar: f64 = source
        .lines()
        .filter(|line| line.contains("rect(width: 62.5"))
        .find_map(|line| number_after(line, "dx: "))
        .unwrap_or_else(|| panic!("the bar: {source}"));
    assert!((bar - 253.1).abs() < 0.15, "{bar}");
    let label: &str = source
        .lines()
        .find(|line| line.ends_with("[8]]])"))
        .expect("the point's label");
    let middle: f64 = left_of(&source, "8") + number_after(label, "box(width: ").unwrap() / 2.0;
    assert!((middle - 324.3).abs() < 0.5, "{middle}");
}

/// The slice that stands for the second plot prints a label of its own.
#[test]
fn the_other_slice_is_labelled() {
    let labels = r#"<c:showCatName val="1"/><c:showPercent val="1"/>"#;
    let source = of_pie_source("pie", labels, "");
    assert!(
        source.contains("[Other]") && source.contains("[12%]"),
        "{source}"
    );
}

/// A 3-D pie lies tilted, its rim shaded under its face.
#[test]
fn a_tilted_pie_is_an_ellipse_with_a_shaded_rim() {
    let xml = part("", &pie("pie3DChart", "", ""), "").replace(
        "<c:plotArea>",
        r#"<c:view3D><c:rotX val="30"/><c:rotY val="0"/></c:view3D><c:plotArea>"#,
    );
    let source = source_in(&xml, FRAME);
    assert!(source.contains("gradient.linear"), "{source}");
    // Excel's face is .472 as high as it is wide, and the whole .972 of the
    // area inside the chart. The slices meet above its middle.
    let height: f64 = pie_height(&source) / (1.0 - 0.215 * 30_f64.to_radians().cos());
    let width: f64 = 0.972 * (187.0 / (0.472 + 0.116));
    assert!((height - 0.472 * width).abs() < 1.0, "{height}");
}

/// The back half of a tilted pie looks shorter than its front, so its slices
/// meet above the middle of the ellipse; pulled apart, they stand off by less
/// than the file says and the pie keeps nearly its whole width.
#[test]
fn a_tilted_pie_is_seen_in_perspective() {
    let source = |extra: &str| {
        let xml = part("", &pie("pie3DChart", "", ""), "").replace(
            "<c:plotArea>",
            r#"<c:view3D><c:rotX val="30"/><c:rotY val="0"/></c:view3D><c:plotArea>"#,
        );
        source_in(&xml.replace("<c:cat>", &format!("{extra}<c:cat>")), FRAME)
    };
    let corners = |source: &str| -> Vec<(f64, f64)> {
        source
            .lines()
            .filter_map(|line| {
                let rest = &line[line.find("curve.move((")? + "curve.move((".len()..];
                let (x, rest) = rest.split_once("pt, ")?;
                Some((x.parse().ok()?, rest.split_once("pt")?.0.parse().ok()?))
            })
            .collect()
    };
    let whole = corners(&source(""));
    assert_eq!(whole.len(), 4);
    assert!(whole.iter().all(|corner| *corner == whole[0]), "{whole:?}");
    // The face is 0.572 of the height, the depth below it the rest.
    let middle: f64 = FRAME.1 / 2.0 - 0.116 / 2.0 * 0.972 * (187.0 / 0.588);
    assert!(middle - whole[0].1 > 10.0, "{middle} {whole:?}");
    let apart = corners(&source(r#"<c:explosion val="25"/>"#));
    let right: f64 = apart.iter().map(|corner| corner.0).fold(0.0, f64::max);
    assert!(right > whole[0].0 + 10.0, "{apart:?}");
}

fn accents() -> Vec<Color> {
    [
        (0x4F, 0x81, 0xBD),
        (0xC0, 0x50, 0x4D),
        (0x9B, 0xBB, 0x59),
        (0x80, 0x64, 0xA2),
        (0x4B, 0xAC, 0xC6),
        (0xF7, 0x96, 0x46),
    ]
    .map(|(r, g, b)| Color { r, g, b })
    .to_vec()
}

fn series_fills(style: u8, count: usize) -> Vec<[u8; 3]> {
    let cats = categories("C", 1);
    let all: String = (0..count).map(|at| series(at, "", &cats, &[4.0])).collect();
    let axes: String = axis("catAx", (1, 2), "b", "", "") + &axis("valAx", (2, 1), "l", "", "");
    let xml = part("", &bars("col", &all, &axes), "").replace(
        "<c:chart>",
        &format!(r#"<c:style val="{style}"/><c:chart>"#),
    );
    let mut chart = windows_chart(&xml);
    chart.theme_accent_colors = accents();
    let mut source = String::new();
    generate_chart_in(&mut source, &chart, Some(FRAME));
    source
        .lines()
        .filter_map(|line| line.split_once("rect(")?.1.split_once("fill: rgb("))
        .filter_map(|(_, rest)| rest.split_once(')'))
        .map(|(color, _)| {
            let channels: Vec<u8> = color
                .split(", ")
                .map(|part| part.parse().expect("a channel"))
                .collect();
            [channels[0], channels[1], channels[2]]
        })
        .collect()
}

/// A chart style of one accent spreads its series from dark to light, and one
/// of all six does so once the series outnumber the accents.
#[test]
fn series_colours_follow_the_chart_style_and_the_series_count() {
    let exported: [(u8, &[u32]); 5] = [
        (3, &[0x4F81BD]),
        (3, &[0x40699C, 0x4F81BD, 0xAABAD7]),
        (4, &[0x9E413E, 0xC0504D, 0xD9AAA9]),
        (
            2,
            &[
                0x4572A7, 0xAA4643, 0x89A54E, 0x71588F, 0x4198AF, 0xDB843D, 0x93A9CF, 0xD19392,
            ],
        ),
        (2, &[0x4F81BD, 0xC0504D]),
    ];
    for (style, colors) in exported {
        let ours: Vec<[u8; 3]> = series_fills(style, colors.len());
        assert_eq!(ours.len(), colors.len());
        for (ours, excel) in ours.iter().zip(colors) {
            let [_, r, g, b] = excel.to_be_bytes();
            let near = |(ours, excel): (&u8, u8)| ours.abs_diff(excel) <= 2;
            assert!(
                ours.iter().zip([r, g, b]).all(near),
                "style {style}: {ours:?} for Excel's {excel:06X}"
            );
        }
    }
}

/// The group whose category axis is drawn is the primary one, though the
/// file writes the other first.
#[test]
fn the_primary_group_is_the_one_whose_category_axis_is_drawn() {
    let cats = categories("C", 4);
    let plot = format!(
        r#"{}<c:lineChart><c:grouping val="standard"/>{}<c:axId val="3"/><c:axId val="4"/></c:lineChart>{}{}"#,
        bar_plot("col", &cats, &[30.0, 20.0, 40.0, 10.0])
            .replacen(r#"delete val="0""#, r#"delete val="1""#, 1)
            .replace(r#"axPos val="l""#, r#"axPos val="r""#),
        series(1, "", &cats, &FOUR),
        axis("catAx", (3, 4), "b", "", ""),
        axis("valAx", (4, 3), "l", "", ""),
    );
    let source = source_in(&part("", &plot, ""), FRAME);
    assert!(source.contains("[C1]"), "{source}");
    let ends: Vec<&str> = ["[7]", "[45]"]
        .iter()
        .filter(|text| source.contains(**text))
        .copied()
        .collect();
    assert_eq!(ends, ["[7]", "[45]"], "{source}");
    let place = |text: &str| -> f64 {
        let line = source
            .lines()
            .find(|line| line.contains(text))
            .expect("set");
        number_after(line, "dx: ").expect("placed")
    };
    assert!(place("[7]") < 100.0 && place("[45]") > 200.0, "{source}");
}

/// A 3-D bar, line or area chart, seen as `view` has it.
fn solid(kind: &str, grouping: &str, view: &str, values: &[&[f64]], extra_axis: &str) -> String {
    let cats = categories("C", values[0].len());
    let all: String = (0..values.len())
        .map(|s| {
            let fill = ["4472C4", "ED7D31"][s % 2];
            let properties =
                format!(r#"<c:spPr><a:solidFill><a:srgbClr val="{fill}"/></a:solidFill></c:spPr>"#);
            series(s, &properties, &cats, values[s])
        })
        .collect();
    let axes =
        axis("catAx", (1, 2), "b", "", "") + &axis("valAx", (2, 1), "l", "", "") + extra_axis;
    let plot = bars("col", &all, &axes)
        .replace("barChart>", &format!("{kind}>"))
        .replace(
            r#"grouping val="clustered""#,
            &format!(r#"grouping val="{grouping}""#),
        );
    let xml = part("", &plot, "").replace("<c:plotArea>", &format!("{view}<c:plotArea>"));
    source_in(&xml, FRAME)
}

const STRAIGHT_VIEW: &str =
    r#"<c:view3D><c:rotX val="15"/><c:rotY val="20"/><c:rAngAx val="1"/></c:view3D>"#;
const SERIES_AXIS: &str = r#"<c:serAx><c:axId val="3"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="1"/></c:serAx>"#;

/// The filled faces of one colour.
fn faces_of(source: &str, paint: &str) -> usize {
    let fill = format!("fill: {paint}");
    source.lines().filter(|line| line.contains(&fill)).count()
}

/// Excel draws a 3-D bar as a box: its front in the fill, its right side and
/// its top darker.
#[test]
fn a_3d_bar_shows_its_side_and_its_top() {
    let source = solid("bar3DChart", "clustered", STRAIGHT_VIEW, &[&[3.0, 9.0]], "");
    for paint in ["rgb(68, 114, 196)", "rgb(43, 72, 124)", "rgb(51, 86, 148)"] {
        assert_eq!(faces_of(&source, paint), 2, "{paint}: {source}");
    }
}

/// A flat chart's axis clears its marks by a twentieth; a 3-D one's stops at
/// them.
#[test]
fn a_3d_charts_axis_stops_at_the_highest_mark() {
    let source = solid("bar3DChart", "clustered", STRAIGHT_VIEW, &[&[3.0, 9.0]], "");
    assert!(
        source.contains("[9]") && !source.contains("[10]"),
        "{source}"
    );
}

/// A 3-D bar family states no overlap: its stacks still share one slot.
#[test]
fn stacked_3d_bars_stand_on_one_another() {
    let source = solid(
        "bar3DChart",
        "stacked",
        STRAIGHT_VIEW,
        &[&[3.0], &[4.0]],
        "",
    );
    let left_of_fill = |paint: &str| {
        let line = source.lines().find(|line| line.contains(paint));
        number_after(line.expect("drawn"), "curve.move((").expect("placed")
    };
    let gap = left_of_fill("rgb(68, 114, 196)") - left_of_fill("rgb(237, 125, 49)");
    assert!(gap.abs() < 1e-6, "{gap}: {source}");
}

/// Series standing one behind another are named along the depth axis.
#[test]
fn series_in_depth_are_named_along_their_axis() {
    let values: &[&[f64]] = &[&[3.0, 9.0], &[5.0, 2.0]];
    let named = |source: &str| source.matches("[Series").count() + source.matches("[S").count();
    let without = solid("bar3DChart", "clustered", STRAIGHT_VIEW, values, "");
    let with = solid("bar3DChart", "standard", STRAIGHT_VIEW, values, SERIES_AXIS);
    assert!(named(&with) >= named(&without) + 2, "{with}");
}

/// The title of the depth axis reads upwards beside it.
#[test]
fn a_depth_axis_prints_its_title() {
    let titled = SERIES_AXIS.replace("<c:crossAx", &(title("Depth", 1000) + "<c:crossAx"));
    let source = solid(
        "bar3DChart",
        "standard",
        STRAIGHT_VIEW,
        &[&[3.0, 9.0]],
        &titled,
    );
    let line = source
        .lines()
        .find(|line| line.contains("[Depth]"))
        .expect("set");
    assert!(line.contains("rotate(-90deg"), "{line}");
}

/// A 3-D area chart is drawn, not listed as a table.
#[test]
fn a_3d_area_chart_is_drawn() {
    let source = solid(
        "area3DChart",
        "standard",
        STRAIGHT_VIEW,
        &[&[3.0, 9.0, 4.0]],
        SERIES_AXIS,
    );
    assert!(faces_of(&source, "rgb(68, 114, 196)") >= 1, "{source}");
    assert!(!source.contains("#table("), "{source}");
}

/// A label that would print above the chart moves into it, beside the pie.
#[test]
fn a_pies_label_stays_on_the_chart() {
    let labels = format!(
        r#"<c:dLbls>{}<c:dLblPos val="outEnd"/><c:showVal val="1"/><c:showCatName val="1"/><c:showSerName val="1"/><c:separator>{}</c:separator></c:dLbls>"#,
        text_size(2400),
        "\n",
    );
    let source = source_in(&part("", &pie("pieChart", &labels, ""), ""), FRAME);
    let baselines: Vec<f64> = source
        .lines()
        .filter(|line| line.contains("size: 24pt"))
        .filter_map(|line| number_after(line, "dy: "))
        .collect();
    assert!(baselines.len() >= 12, "{source}");
    assert!(
        baselines.iter().all(|at| (15.0..209.0).contains(at)),
        "{baselines:?}"
    );
}

/// The Mac layout and the other hosts keep their own renderers.
#[test]
fn other_hosts_and_layouts_are_not_laid_out_here() {
    let pie = part("", &pie("pieChart", "", ""), "");
    let columns = part("", &bar_plot("col", &categories("C", 4), &FOUR), "");
    for xml in [&pie, &columns] {
        let here = source_in(xml, FRAME);
        let mut elsewhere = windows_chart(xml);
        elsewhere.host = crate::ir::ChartHost::Presentation;
        let mut mac = windows_chart(xml);
        mac.axis_details.windows_worksheet = false;
        for other in [&elsewhere, &mac] {
            let mut source = String::new();
            generate_chart_in(&mut source, other, Some(FRAME));
            assert_ne!(source, here);
        }
    }
}

/// The turn of the `count` day labels under a chart's date axis.
fn date_label_turn(count: u32) -> Option<f64> {
    let days: Vec<f64> = (0..count).map(|day| f64::from(43000 + day)).collect();
    let cats: Vec<String> = days.iter().map(f64::to_string).collect();
    let line = series(0, "", &cats, &vec![3.0; days.len()]).replace("strLit>", "numLit>");
    let xml = part("", &lines(&line, ""), "")
        .replace("catAx>", "dateAx>")
        .replacen(
            r#"<c:majorTickMark val="out"/>"#,
            r#"<c:numFmt formatCode="yyyy\-mm\-dd" sourceLinked="0"/><c:majorTickMark val="out"/>"#,
            1,
        );
    let source = source_in(&xml, FRAME);
    let label: &str = source
        .lines()
        .find(|line| line.contains("[2017"))
        .unwrap_or_else(|| panic!("a date is printed: {source}"));
    number_after(label, "rotate(")
}

/// Day labels lie flat, lean at 45 degrees or stand upright by their pitch.
#[test]
fn date_labels_turn_as_excels_do() {
    assert_eq!(date_label_turn(7), None);
    assert_eq!(date_label_turn(8), Some(-45.0));
    assert_eq!(date_label_turn(18), Some(-45.0));
    assert_eq!(date_label_turn(20), Some(-90.0));
}

/// An axis with a stated maximum is counted out in tenths of its interval, or
/// the next unit of the 1-2-5 ladder above.
#[test]
fn a_stated_maximum_sets_the_major_unit() {
    let labels = |max: f64| {
        let xml = part(
            "",
            &bar_plot("col", &categories("C", 2), &[max * 0.3, max * 0.6]),
            "",
        );
        let mut chart = windows_chart(&xml);
        chart.value_axis_min = Some(0.0);
        chart.value_axis_max = Some(max);
        let mut source = String::new();
        generate_chart_in(&mut source, &chart, Some((387.0, 300.0)));
        (0..=40)
            .filter(|tick| source.contains(&format!("[{}]", f64::from(*tick) * max / 40.0)))
            .count()
    };
    assert_eq!(labels(20.0), 11);
    assert_eq!(labels(100.0), 11);
    assert_eq!(labels(50.0), 11);
    assert_eq!(labels(80.0), 9);
}

/// A data table takes the category labels' place under the plot, its names'
/// column left of it: each row as high as its text and 3.35pt.
#[test]
fn a_data_table_stands_under_the_plot() {
    let table = format!(
        r#"<c:dTable><c:showHorzBorder val="1"/><c:showVertBorder val="1"/><c:showOutline val="1"/><c:showKeys val="1"/>{}</c:dTable>"#,
        text_size(1000)
    );
    let cats = categories("C", 4);
    let two: String = (0..2).map(|at| series(at, "", &cats, &FOUR)).collect();
    let axes: String = axis("catAx", (1, 2), "b", "", "") + &axis("valAx", (2, 1), "l", "", "");
    let plot = bars("col", &two, &axes) + &table;
    let source = source_in(&part("", &plot, ""), FRAME);
    let [first, second] = ["S1", "S2"].map(|name| baseline_of(&source, name));
    assert!((second - first - 15.55).abs() < 0.1, "{first} {second}");
    assert!((FRAME.1 - second - 10.2).abs() < 0.3, "{second}");
    assert!((first - baseline_of(&source, "C1") - 15.3).abs() < 0.3);
    // The names start past the table's edge, their key and its gap.
    assert!((left_of(&source, "S1") - 28.4).abs() < 0.3);
    assert_eq!(
        source.matches("[5]]])").count(),
        3,
        "an axis label, two cells"
    );
}

/// A title and a legend print in the typeface each states, the axes in the
/// chart's.
#[test]
fn chart_parts_print_in_their_own_typefaces() {
    let faced = |xml: String, face: &str| {
        xml.replace("</a:defRPr>", "")
            .replace(
                r#"sz="900" b="0"/>"#,
                &format!(r#"sz="900" b="0"><a:latin typeface="{face}"/></a:defRPr>"#),
            )
            .replace(
                r#"sz="1400"/><a:t>"#,
                &format!(r#"sz="1400"><a:latin typeface="{face}"/></a:rPr><a:t>"#),
            )
    };
    let source = source_in(
        &part(
            &faced(title("Heading", 1400), "Georgia"),
            &bar_plot("col", &categories("C", 4), &FOUR),
            &faced(legend("r"), "Courier New"),
        ),
        FRAME,
    );
    let line_of = |text: &str| -> &str {
        source
            .lines()
            .find(|line| line.ends_with(&format!("[{text}]]])")))
            .expect("the text is printed")
    };
    assert!(line_of("Heading").contains("Georgia"), "{source}");
    assert!(line_of("S1").contains("Courier New"), "{source}");
    assert!(!line_of("C1").contains("font:"), "{source}");
}

/// A trendline is drawn, labelled and listed after the series; error bars
/// stretch the value axis they reach past.
#[test]
fn trendlines_and_error_bars_are_drawn() {
    let plain: String = bar_plot("col", &categories("C", 4), &FOUR);
    let with = |extra: &str| {
        source_in(
            &part(
                "",
                &plain.replacen("<c:cat>", &format!("{extra}<c:cat>"), 1),
                &legend("r"),
            ),
            FRAME,
        )
    };
    let trend: String = with(
        r#"<c:trendline><c:trendlineType val="linear"/><c:dispRSqr val="1"/><c:dispEq val="1"/></c:trendline>"#,
    );
    assert!(trend.contains("Linear (S1)"), "{trend}");
    assert!(trend.contains("R² = "), "{trend}");
    assert!(trend.contains("[y = "), "{trend}");
    let bars: String = with(
        r#"<c:errBars><c:errBarType val="both"/><c:errValType val="fixedVal"/><c:noEndCap val="0"/><c:val val="1000"/></c:errBars>"#,
    );
    let blacks = |source: &str| source.matches("0.75pt + rgb(0, 0, 0)").count();
    assert_eq!(blacks(&bars) - blacks(&with("")), 4 * 3, "{bars}");
    assert!(bars.contains("[1200]") || bars.contains("[1500]"), "{bars}");
}

/// A round cap lengthens every dash by the line's width, so the dashes are
/// drawn that much shorter: `sysDot` as dots.
#[test]
fn round_capped_dashes_are_shortened() {
    let trend: String = bar_plot("col", &categories("C", 4), &FOUR).replacen(
        "<c:cat>",
        r#"<c:trendline><c:spPr><a:ln w="19050" cap="rnd"><a:prstDash val="sysDot"/></a:ln></c:spPr><c:trendlineType val="linear"/></c:trendline><c:cat>"#,
        1,
    );
    let source = source_in(&part("", &trend, ""), FRAME);
    assert!(
        source.contains(r#"dash: (0pt, 3pt), cap: "round""#),
        "{source}"
    );
}

/// Values and amounts at the end of what a number holds, or none at all,
/// leave markup that still compiles: they overflowed the axis, and `NaNpt` is
/// no length.
#[test]
fn numbers_no_axis_can_hold_still_draw() {
    let errors = |amount: &str| {
        format!(
            r#"<c:errBars><c:errBarType val="both"/><c:errValType val="fixedVal"/><c:val val="{amount}"/></c:errBars><c:trendline><c:trendlineType val="exp"/><c:forward val="{amount}"/></c:trendline>"#
        )
    };
    let axes: String = axis("catAx", (1, 2), "b", "", r#"<c:crossesAt val="0"/>"#)
        + &axis("valAx", (2, 1), "l", "", "");
    for values in [[1.79e308, 1.0, 2.0, 3.0], [1.7e308, -1.7e308, 1.0, 2.0]] {
        for amount in ["NaN", "1e308", "inf", "5"] {
            let series = series(0, "", &categories("C", 4), &values).replacen(
                "<c:cat>",
                &format!("{}<c:cat>", errors(amount)),
                1,
            );
            let source = source_in(&part("", &bars("col", &series, &axes), ""), FRAME);
            for broken in ["NaNpt", "infpt"] {
                assert!(!source.contains(broken), "{amount}: {source}");
            }
        }
    }
}

/// A bubble chart of `points`, each an X value, a Y value and a size, in
/// Excel's probe chart: 360 by 216, its axis labels at 10pt.
fn bubbles_source(points: &[(f64, f64, f64)], settings: &str) -> String {
    let column =
        |pick: fn(&(f64, f64, f64)) -> f64| numbers(&points.iter().map(pick).collect::<Vec<f64>>());
    bubble_part(
        &format!(
            "<c:xVal>{}</c:xVal><c:yVal>{}</c:yVal><c:bubbleSize>{}</c:bubbleSize>",
            column(|point| point.0),
            column(|point| point.1),
            column(|point| point.2),
        ),
        settings,
    )
}

fn bubble_part(data: &str, settings: &str) -> String {
    let xml = part(
        "",
        &format!(
            r#"<c:bubbleChart><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/>{data}</c:ser>{settings}<c:axId val="1"/><c:axId val="2"/></c:bubbleChart>{}{}"#,
            axis("valAx", (1, 2), "b", "", ""),
            axis("valAx", (2, 1), "l", "", ""),
        ),
        "",
    )
    .replace(r#"sz="900""#, r#"sz="1000""#);
    source_in(&xml, (360.0, 216.0))
}

/// The numbers down the left of the plot and those along its foot.
fn axis_numbers(source: &str) -> (Vec<f64>, Vec<f64>) {
    let mut rows: (Vec<f64>, Vec<f64>) = Default::default();
    for line in source.lines().filter(|line| line.ends_with("]]])")) {
        let text: &str = &line[line.rfind(")[").expect("a text") + 2..line.len() - 4];
        let Ok(number) = text.replace('\\', "").parse::<f64>() else {
            continue;
        };
        if line.contains("#align(right)") {
            rows.0.push(number);
        } else {
            rows.1.push(number);
        }
    }
    rows
}

fn bubble_widths(source: &str) -> Vec<f64> {
    source
        .lines()
        .filter(|line| line.contains("circle(radius: "))
        .map(|line| 2.0 * number_after(line, "circle(radius: ").expect("a radius"))
        .collect()
}

/// The automatic axes of a bubble chart stand back from the points by a share
/// of their span that grows with the bubbles.
#[test]
fn bubble_axes_leave_room_for_the_bubbles() {
    let ends = |numbers: &[f64]| (numbers[0], *numbers.last().expect("labels"), numbers.len());
    let line = |x: (f64, f64), y: (f64, f64)| [(x.0, y.0, 1.0), (x.1, y.1, 1.0)];
    // The points, the settings, and the first, last and count of the labels
    // of the X and of the Y axis.
    type Axis = (f64, f64, usize);
    type Case<'a> = ([(f64, f64, f64); 2], &'a str, Axis, Axis);
    let cases: [Case; 9] = [
        // Points that share a value count from zero.
        (
            line((1.0, 1.0), (1.0, 5.0)),
            "",
            (0.0, 1.2, 7),
            (0.0, 6.0, 7),
        ),
        (
            line((1.0, 5.0), (1.0, 5.0)),
            "",
            (0.0, 6.0, 7),
            (0.0, 6.0, 7),
        ),
        (
            line((1.0, 5.0), (1.0, 5.0)),
            r#"<c:bubbleScale val="200"/>"#,
            (-1.0, 7.0, 9),
            (-1.0, 7.0, 9),
        ),
        (
            line((10.0, 50.0), (8.0, 40.0)),
            "",
            (0.0, 60.0, 7),
            (0.0, 50.0, 11),
        ),
        (
            line((0.0, 100.0), (0.0, 100.0)),
            "",
            (-20.0, 120.0, 8),
            (-20.0, 120.0, 8),
        ),
        (
            line((100.0, 104.0), (1000.0, 1040.0)),
            "",
            (99.0, 105.0, 7),
            (990.0, 1050.0, 7),
        ),
        (
            line((-3.0, 2.0), (-20.0, 30.0)),
            "",
            (-4.0, 3.0, 8),
            (-30.0, 40.0, 8),
        ),
        (
            line((1.0, 3.0), (0.0, 4.0)),
            "",
            (0.0, 3.5, 8),
            (-1.0, 5.0, 7),
        ),
        (
            line((120.0, 800.0), (150.0, 800.0)),
            "",
            (-200.0, 1000.0, 7),
            (0.0, 1000.0, 11),
        ),
    ];
    for (points, settings, x, y) in cases {
        let (left, foot) = axis_numbers(&bubbles_source(&points, settings));
        assert_eq!((ends(&foot), ends(&left)), (x, y), "{points:?}");
    }
}

/// The largest bubble takes 3/13 of the shorter side inside the chart, and
/// the others a share of it by area, or by width where the part says so.
#[test]
fn bubbles_are_sized_by_the_chart() {
    let points: Vec<(f64, f64, f64)> = [10.0, 20.0, 30.0, 40.0, 50.0]
        .iter()
        .enumerate()
        .map(|(at, size)| (at as f64 + 1.0, at as f64 + 1.0, *size))
        .collect();
    for (settings, excel) in [
        ("", [21.26, 30.07, 36.83, 42.52, 47.53]),
        (
            r#"<c:bubbleScale val="50"/>"#,
            [12.01, 16.99, 20.81, 24.03, 26.87],
        ),
        (
            r#"<c:sizeRepresents val="w"/>"#,
            [9.51, 19.01, 28.53, 38.03, 47.53],
        ),
    ] {
        let source = bubbles_source(&points, settings);
        for (ours, excel) in bubble_widths(&source).iter().zip(excel) {
            assert!(
                (ours - excel).abs() < 0.05,
                "{settings}: {ours} for {excel}"
            );
        }
        assert!(!source.contains("+ white"), "{source}");
    }
    let negative = [(1.0, 1.0, 4.0), (2.0, 2.0, -2.0), (3.0, 3.0, 1.0)];
    assert_eq!(bubble_widths(&bubbles_source(&negative, "")).len(), 2);
    let shown = bubbles_source(&negative, r#"<c:showNegBubbles val="1"/>"#);
    assert_eq!(bubble_widths(&shown).len(), 3);
}

/// Sizes with neither X nor Y values draw no bubble, but keep their axes.
#[test]
fn bubbles_without_a_place_leave_the_axes() {
    let sizes = numbers(&[1.0, 2.0, 3.0, 4.0, 5.0]);
    let source = bubble_part(&format!("<c:bubbleSize>{sizes}</c:bubbleSize>"), "");
    assert!(bubble_widths(&source).is_empty(), "{source}");
    let (left, foot) = axis_numbers(&source);
    assert_eq!(foot, [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    assert_eq!((left[0], left[8], left.len()), (-0.2, 1.4, 9));
}

/// The slice that stands for the moved points is named "Other", also where the
/// chart keeps the categories' names as the file writes them on the side.
#[test]
fn a_pie_of_pie_names_its_other_slice_beside_names_kept_as_written() {
    let values: [f64; 6] = [30.0, 25.0, 20.0, 15.0, 6.0, 4.0];
    let plot = format!(
        r#"<c:ofPieChart><c:ofPieType val="pie"/><c:varyColors val="1"/>{}</c:ofPieChart>"#,
        series(0, "", &categories("Part", values.len()), &values),
    );
    let mut chart = windows_chart(&part("", &plot, ""));
    chart.series[0].data_labels = crate::ir::DataLabels {
        show_category: true,
        ..Default::default()
    };
    // A file may name more categories than the series has points.
    let mut names: Vec<String> = chart.categories.clone();
    names.push("Spare".to_string());
    chart.axis_details.names_as_written = Some(Box::new(crate::ir::ChartNames {
        categories: names,
        series: Vec::new(),
    }));
    let mut source = String::new();
    generate_chart_in(&mut source, &chart, Some((400.0, 300.0)));
    assert!(source.contains("[Other]"), "{source}");
    assert!(!source.contains("Spare"), "{source}");
}

/// Excel stands the entries of a legend that does not fit one row in columns
/// a fifth wider than the widest, as PowerPoint does. Measured with 2, 5 and 9
/// short and long names at the bottom, the top and the left.
#[test]
fn a_workbooks_legend_stands_in_columns() {
    let names = [
        "Net new revenue",
        "Operating costs",
        "Forecast for 2026",
        "Customer returns",
        "Staff and travel",
        "Rents and rates",
        "Other income",
        "Tax and interest",
        "Balance carried",
    ];
    let cats = categories("C", 4);
    let listed: String = (names.iter().enumerate())
        .map(|(at, name)| {
            series(at, "", &cats, &FOUR).replace(&format!("S{}<", at + 1), &format!("{name}<"))
        })
        .collect();
    let axes: String = axis("catAx", (1, 2), "b", "", "") + &axis("valAx", (2, 1), "l", "", "");
    let xml: String = part("", &bars("col", &listed, &axes), &legend("b"));
    let source: String = source_in(&xml, (480.0, 288.0));
    let place = |name: &str| -> (f64, f64) {
        let line: &str = (source.lines().find(|line| line.contains(name))).expect("an entry");
        let after = |key: &str| -> f64 {
            let rest: &str = &line[line.find(key).expect("placed") + key.len()..];
            rest[..rest.find("pt").expect("points")].parse().unwrap()
        };
        (after("dx: "), after("dy: "))
    };
    let at: Vec<(f64, f64)> = names.iter().map(|name| place(name)).collect();
    assert!(at[..5].iter().all(|entry| entry.1 == at[0].1), "{at:?}");
    assert!(at[5..].iter().all(|entry| entry.1 > at[0].1), "{at:?}");
    let step: f64 = at[1].0 - at[0].0;
    for index in 0..4 {
        assert!((at[index + 5].0 - at[index].0).abs() < 0.01, "{at:?}");
        assert!(
            (at[index + 1].0 - at[index].0 - step).abs() < 0.01,
            "{at:?}"
        );
    }
    // The longest entry is 61.9pt wide.
    assert!((step - 74.3).abs() < 0.3, "{at:?}");
}

/// Lines over a second value axis, as a group of its own.
fn second_lines(series: &str, extra: &str) -> String {
    format!(
        r#"<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{series}{extra}<c:marker val="1"/><c:axId val="3"/><c:axId val="4"/></c:lineChart>"#
    )
}

/// The second pair of axes, the value axis from `least` to `most`.
fn second_axes(least: f64, most: f64) -> String {
    let scaling = format!(r#"<c:scaling><c:max val="{most}"/><c:min val="{least}"/></c:scaling>"#);
    axis("catAx", (3, 4), "b", "", "").replace(r#"<c:delete val="0"/>"#, r#"<c:delete val="1"/>"#)
        + &axis("valAx", (4, 3), "r", "", r#"<c:crosses val="max"/>"#)
            .replace("<c:scaling/>", &scaling)
}

/// The bars and lines a group asks for join its own series, in its own scale.
#[test]
fn a_groups_joins_leave_the_other_groups_alone() {
    let cats = categories("C", 2);
    let pair = series(0, "", &cats, &[2.0, 5.0]) + &series(1, "", &cats, &[4.0, 3.0]);
    let third = series(2, "", &cats, &[60.0, 90.0]);
    let grey = |source: &str| -> Vec<String> {
        (source.lines())
            .filter(|line| {
                line.contains("rect(")
                    && (line.contains("fill: rgb(249, 249, 249)")
                        || line.contains("fill: rgb(63, 63, 63)"))
            })
            .map(str::to_string)
            .collect()
    };
    let with = |bars: &str, third: &str| {
        let plot: String =
            lines(&pair, bars).replacen("</c:lineChart>", &format!("</c:lineChart>{third}"), 1)
                + &second_axes(0.0, 100.0);
        source_in(&part("", &plot, ""), FRAME)
    };
    let both_ways = "<c:upDownBars><c:upBars/><c:downBars/></c:upDownBars>";
    let both = with(both_ways, &second_lines(&third, ""));
    let bars = grey(&both);
    // Up from 2 to 4 and down from 5 to 3: the third line has no part in it.
    assert_eq!(bars.len(), 2, "{both}");
    let height = |bar: &String| number_after(bar, "height: ").unwrap();
    assert!(
        (height(&bars[0]) - height(&bars[1])).abs() < 0.01,
        "{bars:?}"
    );
    assert!(bars[1].contains("rgb(63, 63, 63)"), "{bars:?}");
    // One line has nothing to join.
    assert!(grey(&with("", &second_lines(&third, both_ways))).is_empty());

    // The drop lines of the second group end at the zero of its own axis.
    let green = r#"<c:dropLines><c:spPr><a:ln w="9525"><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln></c:spPr></c:dropLines>"#;
    let dropped = |least: f64| -> Vec<f64> {
        let plot: String = lines(&pair, "").replacen(
            "</c:lineChart>",
            &format!("</c:lineChart>{}", second_lines(&third, green)),
            1,
        ) + &second_axes(least, 100.0);
        source_in(&part("", &plot, ""), FRAME)
            .lines()
            .filter(|line| line.contains("rgb(0, 255, 0)"))
            .filter_map(|line| number_after(line, "line(end: (0pt, "))
            .map(f64::abs)
            .collect()
    };
    for least in [0.0, -100.0] {
        let found = dropped(least);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(
            (found[0] / found[1] - 60.0 / 90.0).abs() < 0.01,
            "{found:?}"
        );
    }
}

fn xy_plot(tag: &str, x_axis: &str, y_axis: &str) -> String {
    let dim = |tag: &str, values: &[f64]| format!("<c:{tag}>{}</c:{tag}>", numbers(values));
    let sizes: String = if tag == "bubbleChart" {
        dim("bubbleSize", &[1.0, 2.0])
    } else {
        String::new()
    };
    format!(
        r#"<c:{tag}><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/>{}{}{sizes}</c:ser><c:axId val="1"/><c:axId val="2"/></c:{tag}>{}{}"#,
        dim("xVal", &[100_000.0, 400_000.0]),
        dim("yVal", &[1_000_000.0, 3_000_000.0]),
        axis("valAx", (1, 2), "b", "", x_axis),
        axis("valAx", (2, 1), "l", "", y_axis),
    )
}

const THOUSANDS: &str =
    r#"<c:dispUnits><c:builtInUnit val="thousands"/><c:dispUnitsLbl/></c:dispUnits>"#;
const MILLIONS: &str =
    r#"<c:dispUnits><c:builtInUnit val="millions"/><c:dispUnitsLbl/></c:dispUnits>"#;

/// Each axis of a scatter or bubble chart counts in the unit it states.
#[test]
fn the_axes_of_a_scatter_have_a_unit_each() {
    for tag in ["scatterChart", "bubbleChart"] {
        let source =
            |x: &str, y: &str| source_in(&part("", &xy_plot(tag, x, y), ""), (600.0, 400.0));
        let shows = |source: &str, text: &str| source.contains(&format!("[{text}]"));
        let up = source("", MILLIONS);
        assert!(shows(&up, "3") && !shows(&up, "3000000"), "{up}");
        assert!(shows(&up, "400000") && !shows(&up, "0.4"), "{up}");
        assert!(up.contains("Millions"));
        let along = source(THOUSANDS, "");
        assert!(shows(&along, "400") && !shows(&along, "400000"), "{along}");
        assert!(
            shows(&along, "3000000") && !shows(&along, "3000"),
            "{along}"
        );
        // Its name lies flat, as nothing turns it.
        let name: &str = (along.lines().find(|line| line.contains("Thousands"))).unwrap();
        assert!(!name.contains("rotate("), "{name}");
    }
}

/// Only the axis that counts shares is without a unit, whichever of the two
/// it is.
#[test]
fn a_share_axis_leaves_the_other_its_unit() {
    let cats = categories("C", 2);
    let source = |columns: &str, line: &str| {
        let plot = format!(
            r#"{}<c:lineChart><c:grouping val="{line}"/>{}<c:axId val="3"/><c:axId val="4"/></c:lineChart>{}{}"#,
            bars(
                "col",
                &(series(0, "", &cats, &[2e6, 3e6]) + &series(1, "", &cats, &[4e6, 5e6])),
                &(axis("catAx", (1, 2), "b", "", "") + &axis("valAx", (2, 1), "l", "", MILLIONS)),
            )
            .replace(r#"val="clustered""#, &format!(r#"val="{columns}""#)),
            series(2, "", &cats, &[5e4, 9e4]),
            axis("catAx", (3, 4), "b", "", "").replace(r#"delete val="0""#, r#"delete val="1""#),
            axis(
                "valAx",
                (4, 3),
                "r",
                "",
                &format!(r#"<c:crosses val="max"/>{THOUSANDS}"#)
            ),
        );
        source_in(&part("", &plot, ""), FRAME)
    };
    let columns: String = source("percentStacked", "standard");
    assert!(
        columns.contains("Thousands") && !columns.contains("Millions"),
        "{columns}"
    );
    assert!(!columns.contains("[100000]"), "{columns}");
    let line: String = source("clustered", "percentStacked");
    assert!(
        line.contains("Millions") && !line.contains("Thousands"),
        "{line}"
    );
}

/// Excel, Word and PowerPoint leave the axis of a 100% stack in per cent,
/// whatever unit it states, and do not name the unit.
#[test]
fn a_share_axis_has_no_unit() {
    let cats = categories("C", 2);
    let both = series(0, "", &cats, &[2e6, 3e6]) + &series(1, "", &cats, &[4e6, 5e6]);
    let axes: String =
        axis("catAx", (1, 2), "b", "", "") + &axis("valAx", (2, 1), "l", "", MILLIONS);
    let plot: String =
        bars("col", &both, &axes).replace(r#"val="clustered""#, r#"val="percentStacked""#);
    let source = source_in(&part("", &plot, ""), FRAME);
    assert!(source.contains("[100%]"), "{source}");
    assert!(!source.contains("Millions"), "{source}");
    // The unit of an axis that is not drawn is not named either.
    let gone: String = bar_plot("col", &cats, &[2e6, 3e6]).replacen(
        r#"<c:crossAx val="1"/>"#,
        &format!(r#"<c:crossAx val="1"/>{MILLIONS}"#),
        1,
    );
    assert!(source_in(&part("", &gone, ""), FRAME).contains("Millions"));
    let at: usize = gone.find("<c:valAx>").unwrap();
    let gone: String = format!(
        "{}{}",
        &gone[..at],
        gone[at..].replace(r#"<c:delete val="0"/>"#, r#"<c:delete val="1"/>"#)
    );
    assert!(!source_in(&part("", &gone, ""), FRAME).contains("Millions"));
}

/// A label without a place of its own stands right of its bubble.
#[test]
fn a_bubbles_label_stands_beside_it() {
    let labels = r#"<c:dLbls><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls>"#;
    let plot: String =
        xy_plot("bubbleChart", "", "").replace("<c:xVal>", &format!("{labels}<c:xVal>"));
    let source = source_in(&part("", &plot, ""), (600.0, 400.0));
    // The larger bubble is 90pt wide; its label is set in 10pt.
    let edge: f64 = (source.lines())
        .filter(|line| line.contains("circle(radius: 45pt"))
        .find_map(|line| number_after(line, "dx: "))
        .expect("the larger bubble")
        + 90.0;
    let label: &str = (source.lines())
        .find(|line| line.contains("size: 10pt)[3000000]"))
        .expect("its label");
    let middle: f64 =
        number_after(label, "dx: ").unwrap() + number_after(label, "width: ").unwrap() / 2.0;
    assert!((15.0..30.0).contains(&(middle - edge)), "{label}");
}

/// A pie seen from its edge is a bare rim, not a division by nothing.
#[test]
fn a_pie_seen_from_its_edge_is_drawn() {
    let pie = |tilt: &str| {
        let plot: String = format!(
            r#"<c:pie3DChart><c:varyColors val="1"/>{}</c:pie3DChart>"#,
            series(0, "", &categories("C", 3), &[3.0, 2.0, 1.0])
        );
        let xml: String = part("", &plot, "").replace(
            "<c:plotArea>",
            &format!(
                r#"<c:view3D><c:rotX val="{tilt}"/><c:rotY val="20"/></c:view3D><c:plotArea>"#
            ),
        );
        source_in(&xml, FRAME)
    };
    for tilt in ["0", "-10", "90", "15"] {
        let source = pie(tilt);
        assert!(!source.contains("NaN") && !source.contains("inf"), "{tilt}");
        crate::render::pdf::compile_to_pdf(&source, &[], None, &[], false, false)
            .unwrap_or_else(|error| panic!("{tilt}: {error}"));
    }
}

/// The key of a single series lists its points where one has a look of its
/// own, each in the colour of its bar.
#[test]
fn a_single_series_keys_are_its_bars_colours() {
    let point = r#"<c:dPt><c:idx val="1"/><c:spPr><a:solidFill><a:srgbClr val="112233"/></a:solidFill></c:spPr></c:dPt>"#;
    let cats = categories("Kind", 3);
    let axes: String = axis("catAx", (1, 2), "b", "", "") + &axis("valAx", (2, 1), "l", "", "");
    let plot: String = bars("col", &series(0, point, &cats, &[3.0, 2.0, 1.0]), &axes);
    let source = source_in(&part("", &plot, &legend("r")), FRAME);
    assert_eq!(source.matches("[Kind3]").count(), 2, "{source}");
    // A bar and a key each; two of the three alike.
    assert_eq!(source.matches("fill: rgb(17, 34, 51)").count(), 2);
    assert_eq!(source.matches("fill: rgb(68, 114, 196)").count(), 4);
}

/// A radar's axis ends at its largest value, and its labels are drawn.
#[test]
fn a_radars_points_are_labelled() {
    let labels = r#"<c:dLbls><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls>"#;
    let plot: String = format!(
        r#"<c:radarChart><c:radarStyle val="marker"/><c:varyColors val="0"/>{}<c:axId val="1"/><c:axId val="2"/></c:radarChart>{}{}"#,
        series(0, labels, &categories("C", 4), &[17.0, 13.0, 19.0, 11.0]),
        axis("catAx", (1, 2), "b", "", ""),
        axis("valAx", (2, 1), "l", "", ""),
    );
    let mut chart: Chart = windows_chart(&part("", &plot, ""));
    chart.host = crate::ir::ChartHost::Presentation;
    chart.axis_details.on_slide = true;
    let mut source = String::new();
    generate_chart_in(&mut source, &chart, Some((400.0, 300.0)));
    for value in ["17", "13", "19", "11"] {
        assert!(source.contains(&format!("[{value}]")), "{value}: {source}");
    }
    // The unit is named beside the numbers only.
    chart.axis_details.value_unit = windows_chart(&part(
        "",
        &bar_plot("col", &categories("C", 4), &FOUR).replacen(
            r#"<c:crossAx val="1"/>"#,
            &format!(r#"<c:crossAx val="1"/>{THOUSANDS}"#),
            1,
        ),
        "",
    ))
    .axis_details
    .value_unit;
    for deleted in [false, true] {
        chart.value_axis_deleted = deleted;
        let mut source = String::new();
        generate_chart_in(&mut source, &chart, Some((400.0, 300.0)));
        assert_eq!(source.contains("Thousands"), !deleted, "{source}");
    }
}

/// A stock chart that only prints its numbers is warned of; one that is drawn
/// is not.
#[test]
fn a_stock_chart_printed_as_numbers_is_warned_of() {
    let cats = categories("D", 3);
    let three: String = (0..3)
        .map(|at| series(at, "", &cats, &[3.0, 5.0, 4.0]))
        .collect();
    let plot: String = format!(
        r#"<c:stockChart>{three}<c:hiLowLines/><c:axId val="1"/><c:axId val="2"/></c:stockChart>{}{}"#,
        axis("catAx", (1, 2), "b", "", ""),
        axis("valAx", (2, 1), "l", "", ""),
    );
    let mut chart: Chart = windows_chart(&part("", &plot, ""));
    assert!(!chart_uses_data_table(&chart));
    chart.axis_details.windows_worksheet = false;
    assert!(chart_uses_data_table(&chart));
}

/// A data table has a row for the series, also where the series' points have
/// looks of their own.
#[test]
fn a_data_table_lists_the_series_not_its_points() {
    let point = r#"<c:dPt><c:idx val="1"/><c:spPr><a:solidFill><a:srgbClr val="112233"/></a:solidFill></c:spPr></c:dPt>"#;
    let cats = categories("Kind", 3);
    let axes: String = axis("catAx", (1, 2), "b", "", "") + &axis("valAx", (2, 1), "l", "", "");
    let table = r#"<c:dTable><c:showHorzBorder val="1"/><c:showVertBorder val="1"/><c:showOutline val="1"/><c:showKeys val="1"/></c:dTable>"#;
    let plot: String = bars("col", &series(0, point, &cats, &[31.0, 22.0, 13.0]), &axes) + table;
    let source = source_in(&part("", &plot, ""), FRAME);
    for text in ["31", "22", "13", "Kind1", "S1"] {
        let word = format!("[{text}]");
        assert_eq!(source.matches(&word).count(), 1, "{text}: {source}");
    }
}
