use super::*;

const GRID: &str = "5940675A-B579-460E-94D1-54222C63F5DA";
const MEDIUM_2: &str = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}";

fn theme() -> ThemeData {
    let mut theme = ThemeData::default();
    for (name, color) in [
        ("dk1", Color::new(0, 0, 0)),
        ("lt1", Color::new(255, 255, 255)),
        ("accent1", Color::new(0x44, 0x72, 0xC4)),
        ("accent2", Color::new(0xED, 0x7D, 0x31)),
        ("accent3", Color::new(0xA5, 0xA5, 0xA5)),
        ("accent4", Color::new(0xFF, 0xC0, 0x00)),
        ("accent5", Color::new(0x5B, 0x9B, 0xD5)),
        ("accent6", Color::new(0x70, 0xAD, 0x47)),
    ] {
        theme.colors.insert(name.to_string(), color);
    }
    theme
}

fn builtin(id: &str) -> TableFormat {
    builtin_table_format(id, &theme(), &default_color_map()).expect("a built-in style")
}

fn shape(flags: &str) -> TableShape {
    TableShape {
        rows: 4,
        columns: 4,
        first_row: flags.contains("top"),
        last_row: flags.contains("bottom"),
        first_column: flags.contains("left"),
        last_column: flags.contains("right"),
        band_rows: flags.contains("rows"),
        band_columns: flags.contains("columns"),
    }
}

fn solid(red: u8, green: u8, blue: u8) -> Option<StatedFill> {
    Some(StatedFill::Solid(Color::new(red, green, blue), None))
}

fn width(line: Option<&StatedLine>) -> f64 {
    match line {
        Some(StatedLine::Drawn(side, _)) => side.width,
        _ => 0.0,
    }
}

#[test]
fn every_builtin_style_has_a_definition() {
    for (id, ..) in BUILTIN_IDS {
        let format = builtin(id);
        assert!(
            format.regions[Region::Whole as usize].text.color.is_some(),
            "{id}"
        );
    }
    assert!(builtin_table_format("{0}", &theme(), &default_color_map()).is_none());
}

#[test]
fn a_banded_style_fills_its_regions_by_layer() {
    let format = builtin(MEDIUM_2);
    let banded = shape("top rows");
    assert_eq!(format.fill(&banded, 0, 0), solid(0x44, 0x72, 0xC4));
    assert_eq!(format.fill(&banded, 1, 2), solid(0xCF, 0xD5, 0xEA));
    assert_eq!(format.fill(&banded, 2, 2), solid(0xE9, 0xEB, 0xF5));
    let columns = shape("left columns");
    assert_eq!(format.fill(&columns, 0, 0), solid(0x44, 0x72, 0xC4));
    assert_eq!(format.fill(&columns, 0, 1), solid(0xCF, 0xD5, 0xEA));
    assert_eq!(format.fill(&columns, 0, 2), solid(0xE9, 0xEB, 0xF5));
    // Without its flags only the whole table is left.
    assert_eq!(format.fill(&shape(""), 0, 0), solid(0xE9, 0xEB, 0xF5));
    let header = format.text(&banded, 0, 1);
    assert_eq!(header.color, Some(Color::new(255, 255, 255)));
    assert_eq!(header.bold, Some(true));
    assert_eq!(format.text(&banded, 1, 1).bold, None);
}

fn place(rows: (usize, usize), columns: (usize, usize)) -> Place {
    Place { rows, columns }
}

fn one(row: usize, column: usize) -> Place {
    place((row, row), (column, column))
}

/// Read off PowerPoint's own prints of merged cells. A line's width names it.
#[test]
fn the_line_of_a_merged_cell_is_that_of_the_regions_it_reaches() {
    let line = |side: &str, points: u32| {
        format!(
            r#"<{side}><ln w="{}"><solidFill><srgbClr val="000000"/></solidFill></ln></{side}>"#,
            points * 12_700
        )
    };
    let region = |name: &str, lines: String| {
        format!("<{name}><tcStyle><tcBdr>{lines}</tcBdr></tcStyle></{name}>")
    };
    let styles = parse_table_formats(
        &format!(
            r#"<tblStyleLst><tblStyle styleId="s">{}{}{}{}</tblStyle></tblStyleLst>"#,
            region("wholeTbl", line("insideH", 1) + &line("insideV", 2)),
            region("band1H", line("top", 3) + &line("bottom", 4)),
            region("lastRow", line("top", 5)),
            region("firstRow", line("bottom", 6)),
        ),
        &theme(),
        &default_color_map(),
    );
    let format = &styles["s"];
    let below = |shape: &TableShape, upper: Place, lower: Place| {
        width(format.edge(shape, upper, Side::Bottom, Some(lower)))
    };
    let banded = shape("top rows");
    assert_eq!(below(&banded, one(1, 0), one(2, 0)), 4.0);
    // Both in a first band, as neighbours only a merged cell makes.
    assert_eq!(below(&banded, place((1, 2), (0, 0)), one(3, 0)), 1.0);
    // A cell that reaches into the first or last row takes its line along.
    let ruled = shape("top bottom");
    let header = place((0, 1), (0, 0));
    assert_eq!(below(&ruled, header, one(2, 0)), 6.0);
    let beside = format.edge(&ruled, header, Side::Right, Some(one(1, 1)));
    assert_eq!(width(beside), 6.0);
    let last = ruled.rows - 1;
    let footer = place((last - 1, last), (0, 0));
    assert_eq!(below(&ruled, one(last - 2, 0), footer), 5.0);
    let within = format.edge(&ruled, footer, Side::Right, Some(one(last, 1)));
    assert_eq!(width(within), 2.0);
}

#[test]
fn the_line_under_a_header_is_the_header_rows() {
    let format = builtin(MEDIUM_2);
    let below = |shape: &TableShape, row: usize| {
        width(format.edge(shape, one(row, 1), Side::Bottom, Some(one(row + 1, 1))))
    };
    assert_eq!(below(&shape("top rows"), 0), 3.0);
    assert_eq!(below(&shape("top rows"), 1), 1.0);
    // The last row's line beats the one of the band above it.
    assert_eq!(below(&shape("bottom rows"), 2), 3.0);
}

#[test]
fn a_hidden_line_of_a_higher_region_hides_the_edge() {
    let styles = parse_table_formats(
        concat!(
            r#"<tblStyleLst><tblStyle styleId="s"><wholeTbl><tcStyle><tcBdr>"#,
            r#"<insideV><ln w="12700"><solidFill><srgbClr val="FF0000"/></solidFill></ln></insideV>"#,
            r#"</tcBdr></tcStyle></wholeTbl><firstRow><tcStyle><tcBdr>"#,
            r#"<insideV><ln><noFill/></ln></insideV></tcBdr></tcStyle></firstRow></tblStyle></tblStyleLst>"#,
        ),
        &theme(),
        &default_color_map(),
    );
    let format = &styles["s"];
    let shape = shape("top");
    let edge = |row| format.edge(&shape, one(row, 0), Side::Right, Some(one(row, 1)));
    assert_eq!(edge(0), Some(&StatedLine::Hidden));
    assert_eq!(width(edge(1)), 1.0);
}

#[test]
fn the_grid_style_rules_every_edge() {
    let shape = shape("");
    let format = builtin(GRID);
    assert_eq!(width(format.edge(&shape, one(0, 0), Side::Left, None)), 1.0);
    let inner = format.edge(&shape, one(1, 1), Side::Right, Some(one(1, 2)));
    assert_eq!(width(inner), 1.0);
    assert!(!matches!(
        format.fill(&shape, 1, 1),
        Some(StatedFill::Solid(..))
    ));
}

#[test]
fn a_styles_references_take_the_themes_paint() {
    let mut theme = theme();
    let gradient = r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs><a:gs pos="100000"><a:srgbClr val="000000"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill>"#;
    theme.fill_styles = vec![gradient.to_string()];
    let styles = parse_table_formats(
        concat!(
            r#"<tblStyleLst><tblStyle styleId="s"><tblBg><fillRef idx="1"><srgbClr val="FF0000"/></fillRef>"#,
            r#"<effect><effectLst><outerShdw dist="12700"><srgbClr val="00FF00"/></outerShdw></effectLst></effect>"#,
            r#"</tblBg></tblStyle></tblStyleLst>"#,
        ),
        &theme,
        &default_color_map(),
    );
    let format = &styles["s"];
    let Some(StatedFill::Gradient(fill, None)) = &format.background else {
        panic!("{:?}", format.background);
    };
    assert_eq!(fill.stops[0].color, Color::new(255, 0, 0));
    let shadow = &format.shadow.as_ref().unwrap().shadow;
    assert_eq!(
        (shadow.distance, shadow.color),
        (1.0, Color::new(0, 255, 0))
    );
}

/// PowerPoint writes red and blue exchanged in the pictures it prints shadows
/// as, and a table's sharp shadow becomes one where a cell is see-through.
#[test]
fn a_sharp_shadow_of_a_table_is_exchanged_only_as_a_picture() {
    let colors = |swaps_effect_colors: bool, blur: &str| {
        let theme = ThemeData {
            swaps_effect_colors,
            ..ThemeData::default()
        };
        let effects = format!(
            r#"<a:outerShdw dist="12700"{blur}><a:srgbClr val="FF0000"/></a:outerShdw></a:effectLst>"#
        );
        let shadow = table_shadow(&effects, &theme, &default_color_map()).unwrap();
        (shadow.shadow.color, shadow.picture_color)
    };
    let (red, blue) = (Color::new(255, 0, 0), Color::new(0, 0, 255));
    assert_eq!(colors(true, ""), (red, blue));
    assert_eq!(colors(true, r#" blurRad="12700""#), (blue, blue));
    assert_eq!(colors(false, ""), (red, red));
}
