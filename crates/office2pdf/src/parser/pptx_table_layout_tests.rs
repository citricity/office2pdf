use super::*;

const GRID: &str = "<a:tableStyleId>{5940675A-B579-460E-94D1-54222C63F5DA}</a:tableStyleId>";

fn cell(attributes: &str, properties: &str, text: &str) -> String {
    format!(
        r#"<a:tc {attributes}><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr sz="1200"/><a:t>{text}</a:t></a:r></a:p></a:txBody>{properties}</a:tc>"#
    )
}

fn plain(text: &str) -> String {
    cell("", "<a:tcPr/>", text)
}

/// A table of 40pt columns and 30pt rows on a slide of its own.
fn table(properties: &str, columns: usize, rows: &[Vec<String>]) -> PowerPointTable {
    let grid = r#"<a:gridCol w="508000"/>"#.repeat(columns);
    let rows: String = rows
        .iter()
        .map(|cells| format!(r#"<a:tr h="381000">{}</a:tr>"#, cells.concat()))
        .collect();
    let frame = format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr/><p:xfrm><a:off x="0" y="0"/><a:ext cx="99999" cy="99999"/></p:xfrm><a:graphic><a:graphicData><a:tbl>{properties}<a:tblGrid>{grid}</a:tblGrid>{rows}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
    );
    let elements = super::super::tests::parse_slide_elements(&frame);
    let FixedElementKind::Table(table) = &elements[0].kind else {
        panic!("expected a table");
    };
    *table
        .powerpoint
        .clone()
        .expect("the table should be laid out")
}

fn styled(style: &str) -> String {
    format!(r#"<a:tblPr firstRow="1" bandRow="1">{style}</a:tblPr>"#)
}

fn stated_line(tag: &str, points: f64, color: &str) -> String {
    format!(
        r#"<a:{tag} w="{}"><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></a:{tag}>"#,
        points * 12_700.0
    )
}

/// The lines as `(vertical, index, from, to, width)`.
fn lines(table: &PowerPointTable) -> Vec<(bool, usize, usize, usize, f64)> {
    table
        .lines
        .iter()
        .map(|line| {
            (
                line.vertical,
                line.index,
                line.from,
                line.to,
                line.side.width,
            )
        })
        .collect()
}

#[test]
fn columns_and_rows_keep_their_stated_sizes() {
    let table = table(
        &styled(GRID),
        2,
        &[vec![plain("a"), plain("b")], vec![plain("c"), plain("d")]],
    );
    // The graphic frame's own size does not scale them.
    assert_eq!(table.column_widths, [40.0, 40.0]);
    assert_eq!(table.row_heights, [30.0, 30.0]);
    assert_eq!(
        lines(&table),
        [
            (true, 1, 0, 2, 1.0),
            (false, 1, 0, 2, 1.0),
            (true, 0, 0, 2, 1.0),
            (true, 2, 0, 2, 1.0),
            (false, 0, 0, 2, 1.0),
            (false, 2, 0, 2, 1.0),
        ]
    );
    assert_eq!(table.lines[0].extends_before_pt, 0.5);
}

#[test]
fn a_table_without_a_known_style_has_a_black_grid() {
    for style in ["", "<a:tableStyleId>{00000000}</a:tableStyleId>"] {
        let table = table(&styled(style), 1, &[vec![plain("a")]]);
        assert_eq!(table.lines.len(), 4);
        assert!(
            table
                .lines
                .iter()
                .all(|line| line.side.color == Color::black() && line.side.width == 1.0)
        );
        assert_eq!(table.cells[0].fill.color, None);
    }
}

#[test]
fn a_builtin_style_is_known_without_its_definition() {
    let style = "<a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId>";
    let table = table(&styled(style), 1, &[vec![plain("a")], vec![plain("b")]]);
    assert!(table.cells.iter().all(|cell| cell.fill.color.is_some()));
    let Block::Paragraph(header) = &table.cells[0].text.content[0] else {
        panic!("expected a paragraph");
    };
    assert_eq!(header.runs[0].style.bold, Some(true));
}

#[test]
fn a_shared_line_needs_both_cells_and_is_the_first_ones() {
    let right = |points| format!("<a:tcPr>{}</a:tcPr>", stated_line("lnR", points, "FF0000"));
    let left = |points| format!("<a:tcPr>{}</a:tcPr>", stated_line("lnL", points, "0000FF"));
    let inner = |first: &str, second: &str| {
        let table = table(
            &styled(GRID),
            2,
            &[vec![cell("", first, "a"), cell("", second, "b")]],
        );
        lines(&table)
            .iter()
            .find(|line| line.0 && line.1 == 1)
            .map(|line| line.4)
    };
    assert_eq!(inner(&right(6.0), &left(2.0)), Some(6.0));
    assert_eq!(inner(&right(6.0), "<a:tcPr/>"), Some(1.0));
    assert_eq!(inner("<a:tcPr/>", &left(2.0)), Some(1.0));
    let hidden = "<a:tcPr><a:lnR><a:noFill/></a:lnR></a:tcPr>";
    assert_eq!(inner(hidden, &left(2.0)), None);
    // A line without a fill draws nothing either.
    assert_eq!(
        inner(r#"<a:tcPr><a:lnR w="25400"/></a:tcPr>"#, &left(2.0)),
        None
    );
}

#[test]
fn the_wider_of_two_meeting_lines_reaches_over_the_crossing() {
    let bottom = format!("<a:tcPr>{}</a:tcPr>", stated_line("lnB", 5.0, "FF0000"));
    let table = table(
        &styled(GRID),
        2,
        &[vec![plain("a"), cell("", &bottom, "b")]],
    );
    let edge: Vec<_> = table
        .lines
        .iter()
        .filter(|line| !line.vertical && line.index == 1)
        .map(|line| {
            (
                line.from,
                line.to,
                line.extends_before_pt,
                line.extends_after_pt,
            )
        })
        .collect();
    assert_eq!(edge, [(0, 1, 0.5, -0.5), (1, 2, 0.5, 0.5)]);
}

#[test]
fn merged_cells_have_no_lines_inside() {
    let table = table(
        &styled(GRID),
        3,
        &[
            vec![
                cell(r#"gridSpan="2" rowSpan="2""#, "<a:tcPr/>", "a"),
                cell(r#"hMerge="1""#, "<a:tcPr/>", ""),
                plain("b"),
            ],
            vec![
                cell(r#"vMerge="1""#, "<a:tcPr/>", ""),
                cell(r#"hMerge="1" vMerge="1""#, "<a:tcPr/>", ""),
                plain("c"),
            ],
        ],
    );
    assert_eq!(table.cells.len(), 3);
    assert_eq!(
        (table.cells[0].row_span, table.cells[0].column_span),
        (2, 2)
    );
    let inner: Vec<_> = lines(&table)
        .into_iter()
        .filter(|line| line.1 == 1 || line.0 && line.1 == 2)
        .collect();
    assert_eq!(inner, [(true, 2, 0, 2, 1.0), (false, 1, 2, 3, 1.0)]);
}

#[test]
fn a_cells_properties_set_its_text_body() {
    let properties = concat!(
        r#"<a:tcPr marL="127000" marT="0" anchor="ctr" vert="vert270">"#,
        r#"<a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:tcPr>"#,
    );
    let table = table(&styled(GRID), 1, &[vec![cell("", properties, "a")]]);
    let cell = &table.cells[0];
    assert_eq!(cell.fill.color, Some(Color::new(0, 255, 0)));
    assert_eq!(cell.text.vertical_align, TextBoxVerticalAlign::Center);
    assert_eq!(cell.text.text_rotation_deg, Some(270.0));
    assert_eq!((cell.text.padding.left, cell.text.padding.top), (10.0, 0.0));
    assert_eq!(
        (cell.text.padding.right, cell.text.padding.bottom),
        (7.2, 3.6)
    );
}

#[test]
fn hostile_tables_stay_bounded() {
    // Spans past the table, missing cells, widths out of range.
    let table = table(
        &styled(GRID),
        2,
        &[
            vec![cell(
                r#"gridSpan="4000000000" rowSpan="99999""#,
                r#"<a:tcPr marL="9223372036854775807"/>"#,
                "a",
            )],
            vec![],
        ],
    );
    assert_eq!(
        (table.cells[0].row_span, table.cells[0].column_span),
        (2, 2)
    );
    assert_eq!(table.cells.len(), 1);
}

#[test]
fn a_right_to_left_table_starts_at_its_right_edge() {
    let table = table(
        &styled(GRID).replace("<a:tblPr", r#"<a:tblPr rtl="1""#),
        3,
        &[vec![
            plain("a"),
            cell(r#"gridSpan="2""#, "<a:tcPr/>", "b"),
            cell(r#"hMerge="1""#, "<a:tcPr/>", ""),
        ]],
    );
    let columns: Vec<_> = table.cells.iter().map(|cell| cell.column).collect();
    assert_eq!(columns, [2, 0]);
    let mut inner: Vec<_> = lines(&table)
        .into_iter()
        .filter(|line| line.0)
        .map(|line| line.1)
        .collect();
    inner.sort_unstable();
    assert_eq!(inner, [0, 2, 3]);
}

#[test]
fn a_cells_own_list_style_beats_the_tables_font() {
    let own = r#"<a:lstStyle><a:lvl1pPr algn="l"><a:defRPr sz="2400"><a:latin typeface="Stated"/></a:defRPr></a:lvl1pPr></a:lstStyle>"#;
    for style in [
        "2D5ABB26-0587-4C30-8999-92F81FD0307C",
        "5940675A-B579-460E-94D1-54222C63F5DA",
    ] {
        let table = table(
            &format!("<a:tblPr><a:tableStyleId>{{{style}}}</a:tableStyleId></a:tblPr>"),
            1,
            &[vec![plain("a").replace("<a:lstStyle/>", own)]],
        );
        let crate::ir::Block::Paragraph(paragraph) = &table.cells[0].text.content[0] else {
            panic!("expected a paragraph");
        };
        assert_eq!(
            paragraph.runs[0].style.font_family.as_deref(),
            Some("Stated")
        );
    }
}

#[test]
fn a_cells_pattern_replaces_the_styles_fill() {
    let pattern = r#"<a:tcPr><a:pattFill prst="pct50"><a:fgClr><a:srgbClr val="FF0000"/></a:fgClr><a:bgClr><a:srgbClr val="00FF00"/></a:bgClr></a:pattFill></a:tcPr>"#;
    let table = table(&styled(GRID), 1, &[vec![cell("", pattern, "a")]]);
    let cell = &table.cells[0];
    let fill = cell.fill.pattern.as_ref().expect("the pattern");
    assert_eq!(fill.foreground, Color::new(255, 0, 0));
    assert_eq!(
        (cell.fill.color, cell.fill.picture.is_some()),
        (None, false)
    );
}

#[test]
fn an_edge_is_black_unless_its_line_is_hidden_or_stated() {
    let bottom = |alpha: &str| {
        format!(
            r#"<a:tcPr><a:lnB w="38100"><a:solidFill><a:srgbClr val="FF0000"><a:alpha val="{alpha}"/></a:srgbClr></a:solidFill></a:lnB></a:tcPr>"#
        )
    };
    let table = table("", 1, &[vec![cell("", &bottom("50000"), "a")]]);
    let last = table.lines.last().unwrap();
    assert_eq!((last.side.width, last.alpha), (3.0, Some(0.5)));
    assert_eq!(table.lines.len(), 4);
}

#[test]
fn a_tables_own_effect_and_fill_lie_under_its_cells() {
    let properties = r#"<a:tblPr><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill><a:effectLst><a:outerShdw dist="127000" dir="5400000" sx="130000" algn="r"><a:srgbClr val="FF0000"/></a:outerShdw></a:effectLst></a:tblPr>"#;
    let table = table(properties, 1, &[vec![plain("a")]]);
    assert_eq!(table.background.gradient.unwrap().stops.len(), 2);
    let shadow = table.shadow.unwrap();
    assert_eq!(shadow.shadow.distance, 10.0);
    assert_eq!((shadow.scale, shadow.anchor), ((1.3, 1.0), (1.0, 0.5)));
}

#[test]
fn patterns_start_where_their_cell_lies_on_the_page() {
    let pattern = r#"<a:tcPr><a:pattFill prst="pct50"><a:fgClr><a:srgbClr val="FF0000"/></a:fgClr><a:bgClr><a:srgbClr val="00FF00"/></a:bgClr></a:pattFill></a:tcPr>"#;
    let row = || vec![plain("a"), cell("", pattern, "b")];
    let table = table("", 2, &[row(), row()]);
    let origin = |index: usize| table.cells[index].fill.pattern.unwrap().page_origin;
    assert_eq!(origin(1), Some((table.column_widths[0], 0.0)));
    assert_eq!(origin(3), Some((table.column_widths[0], 30.0)));
}

#[test]
fn a_cell_keeps_its_diagonals_and_the_ends_of_its_dots() {
    let red = stated_line("lnTlToBr", 1.5, "FF0000");
    let dots = r#"<a:lnB w="12700" cap="rnd"><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill><a:prstDash val="dot"/></a:lnB>"#;
    let crossed = cell("", &format!("<a:tcPr>{dots}{red}</a:tcPr>"), "a");
    let table = table("<a:tblPr/>", 1, &[vec![crossed]]);
    let [Some((falling, None)), None] = &table.cells[0].diagonals else {
        panic!("{:?}", table.cells[0].diagonals);
    };
    assert_eq!((falling.width, falling.color), (1.5, Color::new(255, 0, 0)));
    let bottom = table
        .lines
        .iter()
        .find(|line| !line.vertical && line.index == 1)
        .unwrap();
    assert_eq!(bottom.side.cap, LineCap::Round);
}
