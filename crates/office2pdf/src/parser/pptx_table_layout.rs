//! Reads a slide's `<a:tbl>` as PowerPoint lays it out: every cell's text body
//! as a text box, and the fills and lines its style and cells add up to.

use std::fmt::Write;

use super::slides::parse_slide_xml_inner;
use super::table_format::{
    LineReader, Place, Side, StatedFill, StatedLine, TableFormat, TableShape, builtin_table_format,
    is_color, table_shadow,
};
use super::*;
use crate::ir::{
    PowerPointTable, PowerPointTableCell, PowerPointTableFill, PowerPointTableLine,
    PowerPointTableShadow,
};

/// Grid positions one table may have. A larger one is left to the plain path.
const MAX_GRID_CELLS: usize = 250_000;

const DEFAULT_SIDE_MARGIN_EMU: i64 = 91_440;
const DEFAULT_TOP_MARGIN_EMU: i64 = 45_720;

/// Where a cell keeps its diagonals among its lines.
const FALLING: usize = 4;
const RISING: usize = 5;

/// One `<a:tc>` as stated.
#[derive(Default)]
struct Cell<'a> {
    row_span: usize,
    column_span: usize,
    is_merged_away: bool,
    list_style: &'a str,
    paragraphs: &'a str,
    margins: [Option<i64>; 4],
    anchor: Option<String>,
    anchor_center: bool,
    vertical: Option<String>,
    fill: Option<StatedFill>,
    /// A gradient, pattern or picture fill, as written.
    other_fill: &'a str,
    /// By side, then the falling and the rising diagonal.
    lines: [Option<StatedLine>; 6],
}

#[derive(Default)]
struct Source<'a> {
    shape: TableShape,
    right_to_left: bool,
    style_id: Option<String>,
    /// The table's own fill, under its cells.
    background: Option<StatedFill>,
    /// Likewise, as written where it is a gradient, pattern or picture.
    other_background: &'a str,
    shadow: Option<PowerPointTableShadow>,
    column_widths: Vec<f64>,
    row_heights: Vec<f64>,
    rows: Vec<Vec<Cell<'a>>>,
}

/// Lay out the table whose `<a:tbl>` content is `xml`, its end tag included,
/// in a frame at `origin`. `None` leaves it to the plain path.
pub(super) fn parse_powerpoint_table(
    xml: &str,
    origin: (f64, f64),
    ctx: &SlideParseContext<'_>,
) -> Option<PowerPointTable> {
    let source = read_table(&xml[..xml.rfind("</")?], ctx)?;
    let shape = source.shape;
    if shape.rows == 0
        || shape.columns == 0
        || shape.rows.checked_mul(shape.columns)? > MAX_GRID_CELLS
    {
        return None;
    }
    let id = source.style_id.as_deref();
    let known = id
        .and_then(|id| ctx.table_styles.get(id))
        .and_then(|style| style.format.as_deref());
    let builtin = match (known, id) {
        (None, Some(id)) => builtin_table_format(id, ctx.theme, ctx.color_map),
        _ => None,
    };
    let plain = TableFormat::default();
    let format = known.or(builtin.as_ref()).unwrap_or(&plain);

    let mut cells = Vec::new();
    // The stated cell that covers each grid position.
    let mut owners: Vec<Option<(usize, usize)>> = vec![None; shape.rows * shape.columns];
    for (row, stated) in source.rows.iter().enumerate() {
        for (column, cell) in stated.iter().enumerate().take(shape.columns) {
            if cell.is_merged_away || owners[row * shape.columns + column].is_some() {
                continue;
            }
            let row_span = cell.row_span.clamp(1, shape.rows - row);
            let column_span = cell.column_span.clamp(1, shape.columns - column);
            for covered in row..row + row_span {
                let start = covered * shape.columns + column;
                owners[start..start + column_span].fill(Some((row, column)));
            }
            cells.push(lay_out_cell(
                cell,
                format,
                &source,
                (row, column),
                (row_span, column_span),
                ctx,
            )?);
        }
    }

    let mirrored = source.right_to_left;
    let size = (
        source.column_widths.iter().sum(),
        source.row_heights.iter().sum(),
    );
    let mut table = PowerPointTable {
        lines: table_lines(&source, format, &owners),
        background: if source.other_background.is_empty() {
            stated_paint(
                source.background.or_else(|| format.background.clone()),
                size,
            )
        } else {
            other_paint(source.other_background, size, ctx)
        },
        shadow: source.shadow.or_else(|| format.shadow.clone()),
        column_widths: source.column_widths,
        row_heights: source.row_heights,
        cells,
    };
    if mirrored {
        mirror(&mut table, shape.columns);
    }
    align_patterns(&mut table, origin);
    Some(table)
}

/// Patterns are aligned to the page. Here a row is as high as it says: one
/// that its text makes higher shifts those below it.
fn align_patterns(table: &mut PowerPointTable, (x, y): (f64, f64)) {
    let align = |fill: &mut PowerPointTableFill, x: f64, y: f64| {
        if let Some(origin) = fill
            .pattern
            .as_mut()
            .and_then(|pattern| pattern.page_origin.as_mut())
        {
            *origin = (x, y);
        }
    };
    align(&mut table.background, x, y);
    for cell in &mut table.cells {
        let left: f64 = table.column_widths[..cell.column].iter().sum();
        let top: f64 = table.row_heights[..cell.row].iter().sum();
        align(&mut cell.fill, x + left, y + top);
    }
}

fn stated_paint(fill: Option<StatedFill>, (width, height): (f64, f64)) -> PowerPointTableFill {
    let (color, gradient, alpha) = match fill {
        Some(StatedFill::Solid(color, alpha)) => (Some(color), None, alpha),
        Some(StatedFill::Gradient(gradient, alpha)) => {
            (None, Some(gradient.laid_out(width, height)), alpha)
        }
        Some(StatedFill::Hidden) | None => (None, None, None),
    };
    PowerPointTableFill {
        color,
        alpha,
        gradient,
        ..PowerPointTableFill::default()
    }
}

/// A gradient, pattern or picture fill, read as a shape's of that size.
fn other_paint(
    fill: &str,
    (width, height): (f64, f64),
    ctx: &SlideParseContext<'_>,
) -> PowerPointTableFill {
    let xml = format!(
        concat!(
            r#"<sp><nvSpPr><cNvPr id="0" name=""/><cNvSpPr/><nvPr/></nvSpPr><spPr>"#,
            r#"<xfrm><off x="0" y="0"/><ext cx="{}" cy="{}"/></xfrm>"#,
            r#"<prstGeom prst="rect"/>{}</spPr></sp>"#,
        ),
        pt_to_emu(width),
        pt_to_emu(height),
        fill
    );
    let elements = parse_slide_xml_inner(&xml, ctx, false, None)
        .map(|part| part.elements)
        .unwrap_or_default();
    painted(elements).0
}

/// The fill of a shape read for the table, and its text.
fn painted(elements: Vec<FixedElement>) -> (PowerPointTableFill, Option<TextBoxData>) {
    let mut fill = PowerPointTableFill::default();
    let mut text_box = None;
    for element in elements {
        match element.kind {
            FixedElementKind::TextBox(text) => text_box = Some(text),
            FixedElementKind::Shape(shape) => {
                fill.gradient = shape.gradient_fill;
                fill.pattern = shape.pattern_fill;
            }
            FixedElementKind::Image(image) => fill.picture = Some(Box::new(image)),
            _ => {}
        }
    }
    (fill, text_box)
}

/// Put the first column of a right-to-left table at its right edge.
fn mirror(table: &mut PowerPointTable, columns: usize) {
    table.column_widths.reverse();
    for cell in &mut table.cells {
        cell.column = columns - cell.column - cell.column_span;
    }
    for line in &mut table.lines {
        if line.vertical {
            line.index = columns - line.index;
        } else {
            (line.from, line.to) = (columns - line.to, columns - line.from);
            std::mem::swap(&mut line.extends_before_pt, &mut line.extends_after_pt);
        }
    }
}

/// The cell's text, read as the text box it is laid out as.
fn lay_out_cell(
    cell: &Cell<'_>,
    format: &TableFormat,
    source: &Source<'_>,
    (row, column): (usize, usize),
    (row_span, column_span): (usize, usize),
    ctx: &SlideParseContext<'_>,
) -> Option<PowerPointTableCell> {
    let width: f64 = source.column_widths[column..column + column_span]
        .iter()
        .sum();
    let height: f64 = source.row_heights[row..row + row_span].iter().sum();
    let text = format.text(&source.shape, row, column);
    let mut levels = String::new();
    let toggle = |name: &str, value: Option<bool>| match value {
        Some(value) => format!(" {name}=\"{}\"", u8::from(value)),
        None => String::new(),
    };
    let color = text.color.map_or(String::new(), |color| {
        format!(
            r#"<solidFill><srgbClr val="{:02X}{:02X}{:02X}"/></solidFill>"#,
            color.r, color.g, color.b
        )
    });
    let font = match (text.latin_font.as_deref(), text.theme_font.as_deref()) {
        (Some(font), _) => format!(r#"<latin typeface="{}"/>"#, quick_xml::escape::escape(font)),
        (None, Some("major")) => r#"<latin typeface="+mj-lt"/><ea typeface="+mj-ea"/>"#.to_string(),
        (None, Some("minor")) => r#"<latin typeface="+mn-lt"/><ea typeface="+mn-ea"/>"#.to_string(),
        _ => String::new(),
    };
    for level in 1..=9 {
        let _ = write!(
            levels,
            "<lvl{level}pPr><defRPr{}{}>{color}{font}</defRPr></lvl{level}pPr>",
            toggle("b", text.bold),
            toggle("i", text.italic),
        );
    }
    let [left, top, right, bottom] = cell.margins;
    let paragraphs = if cell.paragraphs.is_empty() {
        "<p/>"
    } else {
        cell.paragraphs
    };
    let xml = format!(
        concat!(
            r#"<sp keepsEmptyText="1"><nvSpPr><cNvPr id="0" name=""/><cNvSpPr txBox="1"/><nvPr/></nvSpPr>"#,
            r#"<spPr><xfrm><off x="0" y="0"/><ext cx="{}" cy="{}"/></xfrm>"#,
            r#"<prstGeom prst="rect"/>{}</spPr><txBody>"#,
            r#"<bodyPr wrap="square" lIns="{}" tIns="{}" rIns="{}" bIns="{}" vert="{}" anchor="{}" anchorCtr="{}"/>"#,
            r#"<lstStyle>{}</lstStyle><lstStyle>{}</lstStyle>{}</txBody></sp>"#,
        ),
        pt_to_emu(width),
        pt_to_emu(height),
        cell.other_fill,
        left.unwrap_or(DEFAULT_SIDE_MARGIN_EMU),
        top.unwrap_or(DEFAULT_TOP_MARGIN_EMU),
        right.unwrap_or(DEFAULT_SIDE_MARGIN_EMU),
        bottom.unwrap_or(DEFAULT_TOP_MARGIN_EMU),
        // Attribute values are quoted as read, so they carry their escapes.
        cell.vertical.as_deref().unwrap_or("horz"),
        cell.anchor.as_deref().unwrap_or("t"),
        u8::from(cell.anchor_center),
        levels,
        cell.list_style,
        paragraphs,
    );
    let ctx = SlideParseContext {
        prints_unplaced: true,
        inherited_text_body_defaults: ctx.table_text_defaults,
        ..*ctx
    };
    let part = parse_slide_xml_inner(&xml, &ctx, false, None).ok()?;
    let (other, text) = painted(part.elements);
    let fill = if cell.other_fill.is_empty() {
        let stated = cell.fill.clone();
        stated_paint(
            stated.or_else(|| format.fill(&source.shape, row, column)),
            (width, height),
        )
    } else {
        other
    };
    Some(PowerPointTableCell {
        row,
        column,
        row_span,
        column_span,
        text: text?,
        fill,
        diagonals: [FALLING, RISING].map(|line| match &cell.lines[line] {
            Some(StatedLine::Drawn(side, alpha)) => Some((side.clone(), *alpha)),
            _ => None,
        }),
    })
}

fn pt_to_emu(points: f64) -> i64 {
    (points * 12_700.0).round() as i64
}

/// The lines between and around the cells, joined where they go on alike.
fn table_lines(
    source: &Source<'_>,
    format: &TableFormat,
    owners: &[Option<(usize, usize)>],
) -> Vec<PowerPointTableLine> {
    let shape = &source.shape;
    let owner = |row: usize, column: usize| owners[row * shape.columns + column];
    let stated = |(row, column): (usize, usize), side: Side| {
        source.rows[row][column].lines[side as usize].as_ref()
    };
    // PowerPoint always writes a shared line to both cells, and ignores one
    // that only one of them states.
    let shared = |cell, side: Side, neighbour: Option<_>, across: Side| {
        let line = stated(cell, side);
        match neighbour {
            Some(neighbour) => stated(neighbour, across).and(line),
            None => line,
        }
    };
    let place = |(row, column): (usize, usize)| {
        let stated = &source.rows[row][column];
        Place {
            rows: (row, row + stated.row_span.clamp(1, shape.rows - row) - 1),
            columns: (
                column,
                column + stated.column_span.clamp(1, shape.columns - column) - 1,
            ),
        }
    };
    let unstated = StatedLine::unstated();
    let drawn = |line: Option<&StatedLine>| match line.unwrap_or(&unstated) {
        StatedLine::Drawn(side, alpha) => Some((side.clone(), *alpha)),
        StatedLine::Hidden => None,
    };
    // `vertical[line][row]` and `horizontal[line][column]`.
    let mut vertical = vec![vec![None; shape.rows]; shape.columns + 1];
    let mut horizontal = vec![vec![None; shape.columns]; shape.rows + 1];
    for row in 0..shape.rows {
        for line in 0..=shape.columns {
            let before = line.checked_sub(1).and_then(|column| owner(row, column));
            let after = (line < shape.columns).then(|| owner(row, line)).flatten();
            if before == after {
                continue;
            }
            vertical[line][row] = match before {
                Some(cell) => drawn(
                    shared(cell, Side::Right, after, Side::Left)
                        .or_else(|| format.edge(shape, place(cell), Side::Right, after.map(place))),
                ),
                None => after.and_then(|cell| {
                    drawn(
                        stated(cell, Side::Left)
                            .or_else(|| format.edge(shape, place(cell), Side::Left, None)),
                    )
                }),
            };
        }
    }
    for column in 0..shape.columns {
        for line in 0..=shape.rows {
            let before = line.checked_sub(1).and_then(|row| owner(row, column));
            let after = (line < shape.rows).then(|| owner(line, column)).flatten();
            if before == after {
                continue;
            }
            horizontal[line][column] = match before {
                Some(cell) => {
                    drawn(shared(cell, Side::Bottom, after, Side::Top).or_else(|| {
                        format.edge(shape, place(cell), Side::Bottom, after.map(place))
                    }))
                }
                None => after.and_then(|cell| {
                    drawn(
                        stated(cell, Side::Top)
                            .or_else(|| format.edge(shape, place(cell), Side::Top, None)),
                    )
                }),
            };
        }
    }

    // Inner lines first, then the outline, each kind from left to right.
    let mut lines = Vec::new();
    for (is_vertical, own, crossing) in [
        (true, &vertical, &horizontal),
        (false, &horizontal, &vertical),
    ] {
        for index in 1..own.len() - 1 {
            join_lines(is_vertical, index, own, crossing, &mut lines);
        }
    }
    for (is_vertical, own, crossing) in [
        (true, &vertical, &horizontal),
        (false, &horizontal, &vertical),
    ] {
        for index in [0, own.len() - 1] {
            join_lines(is_vertical, index, own, crossing, &mut lines);
        }
    }
    lines
}

/// A line and its opacity.
type Line = (BorderSide, Option<f64>);

/// Write the runs of equal segments of one grid line. A line reaches over the
/// lines it meets, and at a change the wider of the two parts does.
fn join_lines(
    vertical: bool,
    index: usize,
    own: &[Vec<Option<Line>>],
    crossing: &[Vec<Option<Line>>],
    lines: &mut Vec<PowerPointTableLine>,
) {
    let segments = &own[index];
    // Half the widest line crossing this one where segment `at` begins.
    let reach = |at: usize| {
        let width = |segment: Option<usize>| {
            segment
                .and_then(|segment| crossing[at].get(segment))
                .and_then(Option::as_ref)
                .map_or(0.0, |(side, _)| side.width)
        };
        width(index.checked_sub(1)).max(width(Some(index))) / 2.0
    };
    let width = |segment: Option<&Option<Line>>| {
        segment.and_then(Option::as_ref).map(|(side, _)| side.width)
    };
    let mut from = 0;
    while from < segments.len() {
        let mut to = from + 1;
        while to < segments.len() && segments[to] == segments[from] {
            to += 1;
        }
        if let Some((side, alpha)) = &segments[from] {
            let before = match width(from.checked_sub(1).and_then(|at| segments.get(at))) {
                Some(previous) if previous >= side.width => -reach(from),
                _ => reach(from),
            };
            let after = match width(segments.get(to)) {
                Some(next) if next > side.width => -reach(to),
                _ => reach(to),
            };
            lines.push(PowerPointTableLine {
                vertical,
                index,
                from,
                to,
                extends_before_pt: before,
                extends_after_pt: after,
                side: side.clone(),
                alpha: *alpha,
            });
        }
        from = to;
    }
}

fn is_on(element: &BytesStart<'_>, name: &[u8]) -> bool {
    get_attr_str(element, name).is_some_and(|value| matches!(value.as_str(), "1" | "true" | "on"))
}

fn length_pt(element: &BytesStart<'_>, name: &[u8]) -> f64 {
    emu_to_pt(get_attr_i64(element, name).unwrap_or(0).max(0))
}

fn span(element: &BytesStart<'_>, name: &[u8]) -> usize {
    get_attr_i64(element, name)
        .and_then(|span| usize::try_from(span).ok())
        .unwrap_or(1)
        .max(1)
}

/// What part of the table the reader is in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Table,
    StyleId,
    Text,
    Properties,
}

fn read_table<'a>(xml: &'a str, ctx: &SlideParseContext<'_>) -> Option<Source<'a>> {
    let mut source = Source::default();
    let mut reader = Reader::from_str(xml);
    let mut part = Part::Table;
    let mut line: Option<(usize, LineReader)> = None;
    let mut in_solid_fill = false;
    loop {
        let start = reader.buffer_position() as usize;
        let event = reader.read_event().ok()?;
        let end = reader.buffer_position() as usize;
        let is_empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                let local = element.local_name();
                let local = local.as_ref();
                if part == Part::Text {
                    let cell = source.rows.last_mut()?.last_mut()?;
                    match local {
                        // The slice covers the whole element, which a nested
                        // reader walks on its own.
                        b"lstStyle" if !is_empty => {
                            reader.read_to_end(element.name()).ok()?;
                            let stop = xml[..reader.buffer_position() as usize].rfind("</")?;
                            cell.list_style = xml.get(end..stop)?;
                        }
                        b"p" => {
                            if !is_empty {
                                reader.read_to_end(element.name()).ok()?;
                            }
                            let first = if cell.paragraphs.is_empty() {
                                start
                            } else {
                                cell.paragraphs.as_ptr() as usize - xml.as_ptr() as usize
                            };
                            cell.paragraphs = xml.get(first..reader.buffer_position() as usize)?;
                        }
                        _ => {}
                    }
                    continue;
                }
                if part == Part::Properties {
                    let cell = source.rows.last_mut()?.last_mut()?;
                    if is_color(element) {
                        let color = if is_empty {
                            parse_color_from_empty(element, ctx.theme, ctx.color_map)
                        } else {
                            parse_color_from_start(&mut reader, element, ctx.theme, ctx.color_map)
                        };
                        if let Some((_, line)) = &mut line {
                            line.color(&color);
                        } else if in_solid_fill && let Some(value) = color.color {
                            cell.fill = Some(StatedFill::Solid(value, color.alpha));
                        }
                        continue;
                    }
                    match local {
                        b"lnL" | b"lnR" | b"lnT" | b"lnB" | b"lnTlToBr" | b"lnBlToTr" => {
                            let side = match local {
                                b"lnL" => Side::Left as usize,
                                b"lnR" => Side::Right as usize,
                                b"lnT" => Side::Top as usize,
                                b"lnB" => Side::Bottom as usize,
                                b"lnTlToBr" => FALLING,
                                _ => RISING,
                            };
                            let mut stated = LineReader::default();
                            stated.attributes(element);
                            if is_empty {
                                cell.lines[side] = Some(stated.finish());
                            } else {
                                line = Some((side, stated));
                            }
                        }
                        b"prstDash" => {
                            if let Some((_, line)) = &mut line {
                                line.dash(element);
                            }
                        }
                        b"noFill" if line.is_none() => cell.fill = Some(StatedFill::Hidden),
                        b"solidFill" if line.is_none() => in_solid_fill = !is_empty,
                        b"gradFill" | b"blipFill" | b"pattFill" if line.is_none() && !is_empty => {
                            reader.read_to_end(element.name()).ok()?;
                            cell.other_fill = xml.get(start..reader.buffer_position() as usize)?;
                        }
                        b"extLst" | b"cell3D" if !is_empty => {
                            reader.read_to_end(element.name()).ok()?;
                        }
                        _ => {}
                    }
                    continue;
                }
                if in_solid_fill && is_color(element) {
                    let color = if is_empty {
                        parse_color_from_empty(element, ctx.theme, ctx.color_map)
                    } else {
                        parse_color_from_start(&mut reader, element, ctx.theme, ctx.color_map)
                    };
                    if let Some(value) = color.color {
                        source.background = Some(StatedFill::Solid(value, color.alpha));
                    }
                    continue;
                }
                match local {
                    b"solidFill" => in_solid_fill = !is_empty,
                    b"noFill" => source.background = Some(StatedFill::Hidden),
                    b"gradFill" | b"blipFill" | b"pattFill" if !is_empty => {
                        reader.read_to_end(element.name()).ok()?;
                        source.other_background =
                            xml.get(start..reader.buffer_position() as usize)?;
                    }
                    b"effectLst" if !is_empty => {
                        reader.read_to_end(element.name()).ok()?;
                        let effects = xml.get(end..reader.buffer_position() as usize)?;
                        source.shadow = table_shadow(effects, ctx.theme, ctx.color_map);
                    }
                    b"tblPr" => {
                        source.right_to_left = is_on(element, b"rtl");
                        source.shape = TableShape {
                            first_row: is_on(element, b"firstRow"),
                            last_row: is_on(element, b"lastRow"),
                            first_column: is_on(element, b"firstCol"),
                            last_column: is_on(element, b"lastCol"),
                            band_rows: is_on(element, b"bandRow"),
                            band_columns: is_on(element, b"bandCol"),
                            ..TableShape::default()
                        };
                    }
                    b"tableStyleId" if !is_empty => part = Part::StyleId,
                    b"gridCol" => source.column_widths.push(length_pt(element, b"w")),
                    b"tr" => {
                        source.row_heights.push(length_pt(element, b"h"));
                        source.rows.push(Vec::new());
                    }
                    b"tc" => source.rows.last_mut()?.push(Cell {
                        row_span: span(element, b"rowSpan"),
                        column_span: span(element, b"gridSpan"),
                        is_merged_away: is_on(element, b"hMerge") || is_on(element, b"vMerge"),
                        ..Cell::default()
                    }),
                    b"txBody" if !is_empty => part = Part::Text,
                    b"tcPr" => {
                        let cell = source.rows.last_mut()?.last_mut()?;
                        cell.margins = [b"marL", b"marT", b"marR", b"marB"]
                            .map(|name| get_attr_i64(element, name));
                        let known = |name: &[u8], values: &[&str]| {
                            get_attr_str(element, name)
                                .filter(|value| values.contains(&value.as_str()))
                        };
                        cell.anchor = known(b"anchor", &["t", "ctr", "b", "just", "dist"]);
                        cell.anchor_center = is_on(element, b"anchorCtr");
                        cell.vertical = known(
                            b"vert",
                            &[
                                "horz",
                                "vert",
                                "vert270",
                                "wordArtVert",
                                "eaVert",
                                "mongolianVert",
                                "wordArtVertRtl",
                            ],
                        );
                        if !is_empty {
                            part = Part::Properties;
                        }
                    }
                    b"extLst" if !is_empty => {
                        reader.read_to_end(element.name()).ok()?;
                    }
                    _ => {}
                }
            }
            Event::Text(ref text) if part == Part::StyleId => {
                source.style_id = text.decode().ok().map(|id| id.trim().to_string());
            }
            Event::End(ref element) => match element.local_name().as_ref() {
                b"tableStyleId" => part = Part::Table,
                b"txBody" => part = Part::Table,
                b"tcPr" => part = Part::Table,
                b"solidFill" => in_solid_fill = false,
                b"lnL" | b"lnR" | b"lnT" | b"lnB" | b"lnTlToBr" | b"lnBlToTr" => {
                    if let Some((side, line)) = line.take() {
                        source.rows.last_mut()?.last_mut()?.lines[side] = Some(line.finish());
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    source.shape.rows = source.rows.len();
    source.shape.columns = source.column_widths.len();
    // A row may state fewer cells than the grid has columns.
    if source
        .rows
        .iter()
        .any(|row| row.len() < source.shape.columns)
    {
        let columns = source.shape.columns;
        if source.shape.rows.checked_mul(columns)? > MAX_GRID_CELLS {
            return None;
        }
        for row in &mut source.rows {
            row.resize_with(columns.max(row.len()), || Cell {
                row_span: 1,
                column_span: 1,
                ..Cell::default()
            });
        }
    }
    Some(source)
}

#[cfg(test)]
#[path = "pptx_table_layout_tests.rs"]
mod tests;
