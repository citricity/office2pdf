use super::*;
use crate::ir::Color;

fn palette() -> StylePalette {
    StylePalette {
        accents: vec![Color::new(0x4f, 0x81, 0xbd)],
        light: Color::white(),
        dark: Color::black(),
        light2: None,
        dark2: None,
    }
}

/// A pivot table part at `reference`: `fields` row fields of which all but
/// the last nest others, in the form `form` states on each field.
fn pivot(
    style: &str,
    location: &str,
    fields: usize,
    form: &str,
    rows: &str,
    cols: &str,
) -> RangeStyle {
    let pivot_fields: String = format!(r#"<pivotField axis="axisRow" {form}/>"#).repeat(fields);
    let row_fields: String = (0..fields)
        .map(|field| format!(r#"<field x="{field}"/>"#))
        .collect();
    let xml = format!(
        r#"<pivotTableDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
        <location {location}/><pivotFields>{pivot_fields}</pivotFields>
        <rowFields>{row_fields}</rowFields><rowItems>{rows}</rowItems>
        <colItems>{cols}</colItems><pageFields><pageField fld="0"/></pageFields>
        <formats><format><pivotArea><references><reference><x v="0"/></reference></references></pivotArea></format></formats>
        <pivotTableStyleInfo {style}/></pivotTableDefinition>"#
    );
    parse_pivot_part(&xml, &palette(), &CustomTableStyles::new()).expect("the style paints")
}

const HEADERS: &str = r#"showRowHeaders="1" showColHeaders="1" showLastColumn="1""#;
const LIGHT_BLUE: Color = Color {
    r: 0xdc,
    g: 0xe6,
    b: 0xf1,
};
const RULE_BLUE: Color = Color {
    r: 0x95,
    g: 0xb3,
    b: 0xd7,
};

/// Windows Excel prints `PivotStyleLight16`, the default: the header, the
/// grand total and the page fields filled in accent 1 at 80%, the header and
/// each outer row label bold over a rule, and the innermost rows plain.
#[test]
fn a_compact_light16_pivot_table_prints_its_headings_and_totals() {
    let style = pivot(
        &format!(r#"name="PivotStyleLight16" {HEADERS}"#),
        r#"ref="A3:C8" firstHeaderRow="0" firstDataRow="1" firstDataCol="1" rowPageCount="1" colPageCount="1""#,
        2,
        "",
        r#"<i><x/></i><i r="1"><x/></i><i><x v="1"/></i><i r="1"><x/></i><i t="grand"><x/></i>"#,
        r#"<i><x/></i><i i="1"><x v="1"/></i>"#,
    );
    let fills: Vec<bool> = (1..=8).map(|row| style.fill_at(1, row).is_some()).collect();
    assert_eq!(
        fills,
        [true, false, true, false, false, false, false, true],
        "the page field, the header and the grand total are filled"
    );
    assert_eq!(style.fill_at(3, 8), Some(LIGHT_BLUE));
    assert_eq!(
        style.fill_at(2, 1),
        Some(LIGHT_BLUE),
        "the page field's value"
    );
    assert_eq!(style.fill_at(3, 1), None, "past the page field");
    let bold: Vec<bool> = (3..=8).map(|row| style.bolds_at(2, row)).collect();
    assert_eq!(bold, [true, true, false, true, false, true]);
    let ruled_below: Vec<Option<Color>> = (3..=8)
        .map(|row| {
            style
                .border_at(1, row)
                .and_then(|border| border.bottom)
                .map(|side| side.color)
        })
        .collect();
    let rule = Some(RULE_BLUE);
    assert_eq!(
        ruled_below,
        [rule, rule, None, rule, rule, None],
        "under the header and each heading, and over the grand total"
    );
}

/// In tabular form an item shares its row with the first item it nests:
/// its heading is its label column alone, down to its last nested row.
/// Subtotals are rows of their own.
#[test]
fn a_tabular_pivot_table_bolds_only_its_outer_labels_and_subtotals() {
    let style = pivot(
        &format!(r#"name="PivotStyleLight1" {HEADERS}"#),
        r#"ref="A3:C7" firstHeaderRow="1" firstDataRow="1" firstDataCol="2""#,
        2,
        r#"compact="0" outline="0""#,
        r#"<i><x/><x/></i><i r="1"><x v="1"/></i><i t="default"><x/></i><i t="grand"><x/></i>"#,
        "<i/>",
    );
    let bold = |row: u32| -> Vec<bool> { (1..=3).map(|col| style.bolds_at(col, row)).collect() };
    assert_eq!(bold(4), [true, false, false], "the outer label alone");
    assert_eq!(bold(5), [true, false, false], "and the cells under it");
    assert_eq!(bold(6), [true, true, true], "the subtotal");
    assert_eq!(bold(7), [true, true, true], "the grand total");
}

/// The row stripes run on through the headings; past the first field the
/// second heading's ink (accent 1 in `PivotStyleLight2`) and the third's
/// (none of its own) alternate.
#[test]
fn row_stripes_and_heading_inks_follow_the_fields() {
    let style = pivot(
        &format!(r#"name="PivotStyleLight2" showRowStripes="1" {HEADERS}"#),
        r#"ref="A1:F6" firstHeaderRow="1" firstDataRow="1" firstDataCol="5""#,
        5,
        r#"compact="0""#,
        r#"<i><x/></i><i r="1"><x/></i><i r="2"><x/></i><i r="3"><x/></i><i r="4"><x/></i>"#,
        "<i/>",
    );
    let fills: Vec<bool> = (2..=6).map(|row| style.fill_at(6, row).is_some()).collect();
    assert_eq!(fills, [true, false, true, false, true]);
    let accent = Some(Color::new(0x4f, 0x81, 0xbd));
    let inks: Vec<Option<Color>> = (2..=6).map(|row| style.ink_at(5, row)).collect();
    assert_eq!(inks, [None, accent, None, accent, None]);
    assert_eq!(style.ink_at(1, 3), None, "left of the second field's label");
}

/// A pivot table of one row field and two column fields (two items each,
/// with subtotals and a grand total) and one page field, at `A3:H7`.
fn cross_tab(style: &str) -> RangeStyle {
    let xml = format!(
        r#"<pivotTableDefinition><location ref="A3:H7" firstHeaderRow="1" firstDataRow="3" firstDataCol="1" rowPageCount="1" colPageCount="1"/>
        <pivotFields><pivotField axis="axisRow"/></pivotFields><rowFields><field x="0"/></rowFields>
        <rowItems><i><x/></i><i t="grand"><x/></i></rowItems>
        <colFields><field x="1"/><field x="2"/></colFields>
        <colItems><i><x/><x/></i><i r="1"><x v="1"/></i><i t="default"><x/></i>
        <i><x v="1"/><x/></i><i r="1"><x v="1"/></i><i t="default"><x v="1"/></i><i t="grand"><x/></i></colItems>
        <pageFields><pageField fld="3"/></pageFields>
        <pivotTableStyleInfo name="{style}" showRowHeaders="1" showColHeaders="1"/></pivotTableDefinition>"#
    );
    parse_pivot_part(&xml, &palette(), &CustomTableStyles::new()).expect("the style paints")
}

/// The colour ruled under each of columns A to H at `row`.
fn ruled_below(style: &RangeStyle, row: u32) -> Vec<Option<Color>> {
    (1..=8)
        .map(|col| {
            style
                .border_at(col, row)
                .and_then(|border| border.bottom)
                .map(|side| side.color)
        })
        .collect()
}

/// A column field's labels are a subheading over the columns of its items
/// and subtotals. Windows Excel rules `PivotStyleMedium2` under the outer
/// field's up to the grand total, and `PivotStyleLight9` over the inner
/// field's alone, with a gap at each subtotal.
#[test]
fn column_subheadings_cover_their_fields_columns() {
    let outer = Some(Color::new(0xb8, 0xcc, 0xe4));
    let rules = ruled_below(&cross_tab("PivotStyleMedium2"), 4);
    assert_eq!(rules[1..7], [outer; 6]);
    assert_ne!(rules[0], outer, "not under the row labels");
    assert_ne!(rules[7], outer, "not under the grand total");

    let inner = Some(LIGHT_BLUE);
    let bare = Some(Color::white());
    assert_eq!(
        ruled_below(&cross_tab("PivotStyleLight9"), 4)[1..7],
        [inner, inner, bare, inner, inner, bare]
    );
}

/// A subtotal's column is painted from its own heading down, over the
/// header; the rows above it keep the header's paint.
#[test]
fn a_subtotal_column_starts_at_its_heading() {
    let style = cross_tab("PivotStyleLight16");
    let grey = Some(Color::new(0xd9, 0xd9, 0xd9));
    let fills: Vec<Option<Color>> = (3..=6).map(|row| style.fill_at(4, row)).collect();
    assert_eq!(fills, [Some(LIGHT_BLUE), grey, grey, grey]);
}

/// The page fields take the whole table's format first: `PivotStyleLight23`
/// boxes them and prints them in its ink.
#[test]
fn page_fields_take_the_whole_tables_format() {
    let style = cross_tab("PivotStyleLight23");
    for col in [1, 2] {
        let border = style.border_at(col, 1).expect("a boxed page field");
        assert!(border.top.is_some() && border.bottom.is_some() && border.left.is_some());
        assert!(style.ink_at(col, 1).is_some());
    }
}

/// `PivotStyleMedium15` rules between its columns, and states its header and
/// grand total without: Windows Excel prints both unruled.
#[test]
fn an_element_can_clear_the_rule_below_it() {
    let style = cross_tab("PivotStyleMedium15");
    let ruled_left = |row: u32| {
        style
            .border_at(3, row)
            .is_some_and(|border| border.left.is_some())
    };
    let rows: Vec<bool> = (3..=7).map(ruled_left).collect();
    assert_eq!(rows, [false, false, false, true, false]);
}

/// Excel prints a pivot table that names no style unpainted, whatever the
/// workbook's `defaultPivotStyle` is.
#[test]
fn a_pivot_table_without_a_style_prints_none() {
    let xml = r#"<pivotTableDefinition><location ref="A1:B3" firstHeaderRow="1" firstDataRow="1" firstDataCol="1"/>
        <pivotTableStyleInfo showRowHeaders="1" showColHeaders="1"/></pivotTableDefinition>"#;
    assert!(parse_pivot_part(xml, &palette(), &CustomTableStyles::new()).is_none());
}

/// Excel sets a label in from its cell's edge where the field can be
/// expanded: every row label of a compact column that nests fields, but in
/// tabular form only the outer fields', and the outer column fields'. The
/// totals and headers stay put, and `showDrill="0"` turns it off.
#[test]
fn labels_with_an_expand_button_are_set_in() {
    let buttons = |attributes: &str, form: &str, rows: &str| {
        let field = format!(r#"<pivotField {form}/>"#).repeat(4);
        let xml = format!(
            r#"<pivotTableDefinition {attributes}><location ref="A1:E6" firstHeaderRow="0" firstDataRow="2" firstDataCol="1"/>
            <pivotFields>{field}</pivotFields><rowFields><field x="0"/><field x="1"/></rowFields>
            <rowItems>{rows}<i t="grand"><x/></i></rowItems>
            <colFields><field x="2"/><field x="3"/></colFields>
            <colItems><i><x/><x/></i><i r="1"><x v="1"/></i><i t="default"><x/></i><i t="grand"><x/></i></colItems>
            </pivotTableDefinition>"#
        );
        let mut cells: Vec<(u32, u32)> =
            parse_pivot_part(&xml, &palette(), &CustomTableStyles::new())
                .map(|style| style.button_cells().collect())
                .unwrap_or_default();
        cells.sort_unstable();
        cells
    };
    let compact: &str = r#"<i><x/></i><i r="1"><x/></i><i r="1"><x v="1"/></i>"#;
    assert_eq!(buttons("", "", compact), [(1, 3), (1, 4), (1, 5), (2, 1)]);
    assert_eq!(buttons(r#"showDrill="0""#, "", compact), []);
    let tabular: &str = r#"<i><x/><x/></i><i r="1"><x v="1"/></i><i t="default"><x/></i>"#;
    assert_eq!(
        buttons("", r#"compact="0" outline="0""#, tabular),
        [(1, 3), (2, 1)]
    );
}

/// A file can nest every row in every field before it. Each row then keeps an
/// area for the fields a style's headings follow, not for all of them.
#[test]
fn deeply_nested_headings_keep_a_bounded_number_of_areas() {
    const ROWS: usize = 200;
    let rows: String = (0..ROWS)
        .map(|item| format!(r#"<i r="{item}"><x/><x/></i>"#))
        .collect();
    let style = pivot(
        &format!(r#"name="PivotStyleLight16" {HEADERS}"#),
        r#"ref="A3:GZ203" firstHeaderRow="0" firstDataRow="1" firstDataCol="200""#,
        ROWS,
        r#"compact="0" outline="0""#,
        &rows,
        "<i/>",
    );
    assert!(style.row_area_count() <= ROWS * (MAX_STYLED_DEPTH + 1));
    assert!(style.row_area_count() > ROWS);
}

/// No column of page fields past the last field holds one, whatever count
/// the file states.
#[test]
fn page_field_columns_stop_at_the_last_field() {
    let style = pivot(
        &format!(r#"name="PivotStyleLight16" {HEADERS}"#),
        r#"ref="A5:C8" firstHeaderRow="0" firstDataRow="1" firstDataCol="1" rowPageCount="1" colPageCount="4294967295""#,
        1,
        "",
        "<i><x/></i>",
        "<i/>",
    );
    assert_eq!(style.fill_at(1, 3), Some(LIGHT_BLUE));
    assert_eq!(style.fill_at(4, 3), None);
}
