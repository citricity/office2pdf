//! Office 2016 "chartEx" charts (`cx:chartSpace`): waterfall, funnel,
//! histogram and pareto.
//!
//! The chart parser knows only `c:chartSpace`. Each chartEx layout supported
//! here is a picture the classic families can draw, so the part is rewritten
//! as the equivalent `c:chartSpace` and handed to that parser:
//!
//! - a waterfall is a stacked column chart: an unpainted base under each bar,
//!   and one series each for the increases, decreases and totals, labelled
//!   with the point's own signed value;
//! - a funnel is a stacked bar chart, centred by an unpainted base, with the
//!   first category on top and no value axis;
//! - a histogram is a column chart of the counts in each bin;
//! - a pareto is a column chart sorted largest first, with the cumulative
//!   percentage as a line on a 0-100% secondary axis.
//!
//! The data comes from the part's own `cx:lvl` cache where it has one, and
//! otherwise from the cells its `cx:f` formulas name: Excel 2016 writes no
//! cache at all. Box-and-whisker, treemap, sunburst and region-map charts are
//! drawn by the renderer from a [`crate::ir::ChartExPlot`] (see `plots`).

use std::fmt::Write as _;

use super::chart_cache::{ReferencedCell, referenced_cells};
use crate::ir::{ChartExClassic, ChartExPlot};

#[path = "xlsx_chartex_plots.rs"]
mod plots;
use plots::chartex_ex_plot;

/// A parsed XML element: local name, attributes, own text, children.
#[derive(Default, Debug)]
struct Node {
    name: String,
    attrs: Vec<(String, String)>,
    text: String,
    children: Vec<Node>,
}

impl Node {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|child| child.name == name)
    }
    fn child_mut(&mut self, name: &str) -> Option<&mut Node> {
        self.children.iter_mut().find(|child| child.name == name)
    }
    /// An element that states nothing but its children.
    fn holding(name: &str, children: Vec<Node>) -> Node {
        Node {
            name: name.to_string(),
            children,
            ..Node::default()
        }
    }
    fn copy(&self) -> Node {
        Node {
            name: self.name.clone(),
            attrs: self.attrs.clone(),
            text: self.text.clone(),
            children: self.children.iter().map(Node::copy).collect(),
        }
    }
    fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |child| child.name == name)
    }
    fn path(&self, names: &[&str]) -> Option<&Node> {
        names.iter().try_fold(self, |node, name| node.child(name))
    }
    /// Every text below this node, in document order.
    fn deep_text(&self) -> String {
        let mut text = self.text.clone();
        for child in &self.children {
            text.push_str(&child.deep_text());
        }
        text
    }
}

/// The deepest element nesting a chartEx part may have. The walks over a
/// [`Node`] tree, and its drop, recurse once per level, so a part nested
/// deeper than any real chart is refused rather than overflowing the stack.
const MAX_XML_DEPTH: usize = 128;

fn parse_tree(xml: &str) -> Option<Node> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut stack: Vec<Node> = vec![Node::default()];
    let open = |e: &quick_xml::events::BytesStart<'_>| Node {
        name: String::from_utf8_lossy(e.local_name().as_ref()).into_owned(),
        attrs: e
            .attributes()
            .flatten()
            .map(|attr| {
                (
                    String::from_utf8_lossy(attr.key.local_name().as_ref()).into_owned(),
                    attr.normalized_value(crate::parser::xml_util::OOXML_XML_VERSION)
                        .map(|value| value.into_owned())
                        .unwrap_or_default(),
                )
            })
            .collect(),
        ..Node::default()
    };
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                // `stack` starts with one node that is no element.
                if stack.len() > MAX_XML_DEPTH {
                    return None;
                }
                stack.push(open(e));
            }
            Ok(Event::Empty(ref e)) => {
                let node = open(e);
                stack.last_mut()?.children.push(node);
            }
            Ok(Event::Text(ref t)) => {
                if let Ok(text) = t.xml_content(crate::parser::xml_util::OOXML_XML_VERSION) {
                    stack.last_mut()?.text.push_str(&text);
                }
            }
            Ok(Event::GeneralRef(ref reference)) => {
                if let Some(text) = crate::parser::xml_util::decode_general_ref(reference) {
                    stack.last_mut()?.text.push_str(&text);
                }
            }
            Ok(Event::End(_)) => {
                let node = stack.pop()?;
                stack.last_mut()?.children.push(node);
            }
            Ok(Event::Eof) => break,
            Err(_) => return None,
            _ => {}
        }
    }
    let mut root = stack.pop()?;
    root.children.pop()
}

/// One dimension of a `cx:data`: each point's value as written, and as it
/// prints.
#[derive(Default)]
struct Dimension {
    points: Vec<Option<(String, String)>>,
}

impl Dimension {
    fn number(&self, index: usize) -> Option<f64> {
        self.points
            .get(index)?
            .as_ref()?
            .0
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
    }
    fn printed(&self, index: usize) -> Option<&str> {
        self.points
            .get(index)?
            .as_ref()
            .map(|(_, shown)| shown.as_str())
    }
}

/// A cached `cx:lvl`'s points by index. `ptCount` and each `idx` come from
/// the file, so both are capped at the worksheet row limit, as the classic
/// chart cache is; a point past it is dropped.
fn cached_level_points<T: Clone>(level: &Node, missing: T, value: impl Fn(&Node) -> T) -> Vec<T> {
    use crate::parser::chart::MAX_CHART_CACHE_POINTS;
    let count: usize = level
        .attr("ptCount")
        .and_then(|count| count.parse().ok())
        .unwrap_or(0)
        .min(MAX_CHART_CACHE_POINTS);
    let mut points: Vec<T> = vec![missing.clone(); count];
    for (position, point) in level.children_named("pt").enumerate() {
        let index: usize = point
            .attr("idx")
            .and_then(|idx| idx.parse().ok())
            .unwrap_or(position);
        if index >= MAX_CHART_CACHE_POINTS {
            continue;
        }
        if index >= points.len() {
            points.resize(index + 1, missing.clone());
        }
        points[index] = value(point);
    }
    points
}

/// Read a `cx:strDim`/`cx:numDim`: its leaf `cx:lvl` cache, else the cells
/// its `cx:f` names.
fn read_dimension(dim: &Node, book: &umya_spreadsheet::Spreadsheet) -> Dimension {
    if let Some(level) = dim.child("lvl") {
        let points = cached_level_points(level, None, |point| {
            let text = point.deep_text();
            Some((text.clone(), general_text(&text)))
        });
        return Dimension { points };
    }
    let Some(formula) = dim.child("f").map(|f| f.text.trim().to_string()) else {
        return Dimension::default();
    };
    let cells: Vec<Option<ReferencedCell>> =
        referenced_cells(book, &resolve_name(book, &formula)).unwrap_or_default();
    Dimension {
        points: cells
            .into_iter()
            .map(|cell| cell.map(|cell| (cell.raw, cell.formatted)))
            .collect(),
    }
}

/// `formula` with a defined name replaced by the range it stands for.
///
/// Excel points every `cx:f` at a hidden `_xlchart.v1.N` workbook name rather
/// than at the cells themselves.
pub(super) fn resolve_name(book: &umya_spreadsheet::Spreadsheet, formula: &str) -> String {
    let formula = formula.trim();
    if formula.contains('!') {
        return formula.to_string();
    }
    book.get_defined_names()
        .iter()
        .chain(
            book.get_sheet_collection()
                .iter()
                .flat_map(|sheet| sheet.get_defined_names()),
        )
        .find(|name| name.get_name().eq_ignore_ascii_case(formula))
        .map_or_else(|| formula.to_string(), |name| name.get_address())
}

/// A cached number as Excel's General format prints it.
fn general_text(raw: &str) -> String {
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .map_or_else(|| raw.to_string(), general)
}

/// `value` in Excel's General format: no trailing zeros, at most ten
/// significant digits.
fn general(value: f64) -> String {
    let digits: i32 = if value == 0.0 {
        0
    } else {
        value.abs().log10().floor() as i32 + 1
    };
    let scale: f64 = 10f64.powi((10 - digits).clamp(0, 10));
    let mut text = format!("{}", (value * scale).round() / scale);
    if text == "-0" {
        text = "0".to_string();
    }
    text
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A `cx:tx` (or a title's) text: its `cx:v`, else its rich text, else the
/// cell its `cx:f` names.
fn text_of(tx: &Node, book: &umya_spreadsheet::Spreadsheet) -> Option<String> {
    if let Some(value) = tx.path(&["txData", "v"]) {
        return Some(value.text.clone());
    }
    if let Some(formula) = tx.path(&["txData", "f"]) {
        let cells = referenced_cells(book, &resolve_name(book, &formula.text))?;
        return cells
            .into_iter()
            .flatten()
            .next()
            .map(|cell| cell.formatted);
    }
    tx.child("rich").map(|rich| {
        rich.children_named("p")
            .map(Node::deep_text)
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// The chart title a chartEx part leaves unstyled prints 14pt, regular, in
/// the grey Office's `tx1` 65% luminance gives, unlike the classic family's
/// bold default.
pub(super) const EX_TITLE_TXPR: &str = r#"<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="1400" b="0"><a:solidFill><a:srgbClr val="595959"/></a:solidFill></a:defRPr></a:pPr></a:p></c:txPr>"#;

/// A `cx:title` as a `c:title`: its own text, else the "placeholder" Office
/// prints for a title with none.
fn title_xml(
    title: Option<&Node>,
    placeholder: &str,
    default_txpr: &str,
    book: &umya_spreadsheet::Spreadsheet,
) -> String {
    let Some(title) = title else {
        return String::new();
    };
    // A title with no `cx:tx` prints the runs its `cx:txPr` holds, where
    // Excel writes a title typed into the chart; only an empty one is the
    // placeholder.
    let text: String = title
        .child("tx")
        .and_then(|tx| text_of(tx, book))
        .or_else(|| {
            let typed: String = title
                .child("txPr")?
                .children_named("p")
                .map(Node::deep_text)
                .collect::<Vec<_>>()
                .join(" ");
            (!typed.trim().is_empty()).then_some(typed)
        })
        .unwrap_or_else(|| placeholder.to_string());
    // The run properties the title states travel with its text: its rich
    // text's over its `cx:txPr`'s, the paragraph default under the run's.
    let paragraphs = || {
        title
            .path(&["tx", "rich"])
            .into_iter()
            .chain(title.child("txPr"))
            .flat_map(|body| body.children_named("p"))
    };
    let def_rpr: String = paragraphs()
        .find_map(|p| p.path(&["pPr", "defRPr"]))
        .map(drawingml_xml)
        .unwrap_or_default();
    let rpr: String = paragraphs()
        .flat_map(|p| p.children_named("r"))
        .find_map(|r| r.child("rPr"))
        .map(drawingml_xml)
        .unwrap_or_default();
    format!(
        r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:pPr>{def_rpr}</a:pPr><a:r>{rpr}<a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/>{default_txpr}</c:title>"#,
        escape(&text)
    )
}

/// One plotted series of the rewritten chart.
struct Series {
    name: String,
    /// `(value, label)` per category; `None` leaves the point out.
    points: Vec<Option<(f64, Option<String>)>>,
    fill: Option<&'static str>,
    /// The `cx:spPr` the part states for the series, rewritten as a
    /// `c:spPr`; it outranks `fill`.
    shape: Option<String>,
    hidden: bool,
}

/// A DrawingML subtree as XML, every element in the `a:` namespace.
fn drawingml_xml(node: &Node) -> String {
    let mut out = format!("<a:{}", node.name);
    for (key, value) in &node.attrs {
        let _ = write!(out, r#" {key}="{}""#, escape(value));
    }
    out.push('>');
    out.push_str(&escape(&node.text));
    for child in &node.children {
        out.push_str(&drawingml_xml(child));
    }
    let _ = write!(out, "</a:{}>", node.name);
    out
}

/// A series' own `cx:spPr` as the `c:spPr` of the classic chart.
fn shape_xml(series: &Node) -> Option<String> {
    let sp_pr = series.child("spPr")?;
    let inner: String = sp_pr.children.iter().map(drawingml_xml).collect();
    Some(format!("<c:spPr>{inner}</c:spPr>"))
}

fn series_xml(
    index: usize,
    series: &Series,
    categories: &[String],
    label_position: &str,
    label_text: &str,
) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        r#"<c:ser><c:idx val="{index}"/><c:order val="{index}"/><c:tx><c:v>{}</c:v></c:tx>"#,
        escape(&series.name)
    );
    if series.hidden {
        out.push_str(r#"<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>"#);
    } else if let Some(shape) = &series.shape {
        out.push_str(shape);
    } else if let Some(fill) = series.fill {
        let _ = write!(
            out,
            r#"<c:spPr><a:solidFill><a:schemeClr val="{fill}"/></a:solidFill></c:spPr>"#
        );
    }
    // A column below the axis is as solid as one above it.
    out.push_str(r#"<c:invertIfNegative val="0"/>"#);
    let labelled: Vec<(usize, &String)> = series
        .points
        .iter()
        .enumerate()
        .filter_map(|(i, point)| {
            point
                .as_ref()
                .and_then(|(_, label)| label.as_ref())
                .map(|l| (i, l))
        })
        .collect();
    if !series.hidden && !labelled.is_empty() {
        out.push_str("<c:dLbls>");
        for (i, label) in labelled {
            let _ = write!(
                out,
                r#"<c:dLbl><c:idx val="{i}"/><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:dLblPos val="{label_position}"/><c:showVal val="1"/></c:dLbl>"#,
                escape(label)
            );
        }
        let _ = write!(out, r#"{label_text}<c:showVal val="0"/></c:dLbls>"#);
    }
    let _ = write!(
        out,
        r#"<c:cat><c:strLit><c:ptCount val="{}"/>"#,
        categories.len()
    );
    for (i, category) in categories.iter().enumerate() {
        let _ = write!(
            out,
            r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#,
            escape(category)
        );
    }
    let _ = write!(
        out,
        r#"</c:strLit></c:cat><c:val><c:numLit><c:ptCount val="{}"/>"#,
        categories.len()
    );
    for (i, point) in series.points.iter().enumerate() {
        if let Some((value, _)) = point {
            let _ = write!(out, r#"<c:pt idx="{i}"><c:v>{value}</c:v></c:pt>"#);
        }
    }
    out.push_str("</c:numLit></c:val></c:ser>");
    out
}

/// The text Excel prints a chartEx part's axis labels and legend in where
/// the part states none (its style part does): 9pt regular #595959.
const EX_TEXT_TXPR: &str = r#"<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="900" b="0"><a:solidFill><a:srgbClr val="595959"/></a:solidFill></a:defRPr></a:pPr></a:p></c:txPr>"#;
/// A chartEx data label's text where the part states none: as its axis labels'.
const EX_LABEL_TXPR: &str = EX_TEXT_TXPR;
/// Excel's default chartEx gridline and category axis line: a 0.75pt #D9D9D9
/// hairline.
const EX_RULE_SPPR: &str = r#"<c:spPr><a:ln w="9525"><a:solidFill><a:srgbClr val="D9D9D9"/></a:solidFill></a:ln></c:spPr>"#;
/// A chartEx value axis draws no line by default.
const EX_NO_LINE_SPPR: &str = r#"<c:spPr><a:ln><a:noFill/></a:ln></c:spPr>"#;
/// A chartEx chart area defaults to white with a #D9D9D9 outline.
const EX_CHART_AREA_SPPR: &str = r#"<c:spPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:ln w="9525"><a:solidFill><a:srgbClr val="D9D9D9"/></a:solidFill></a:ln></c:spPr>"#;

/// `parent`'s own `cx:spPr` as a `c:spPr`, else `default`.
fn sp_pr_or(parent: Option<&Node>, default: &str) -> String {
    parent
        .and_then(|parent| parent.child("spPr"))
        .map(|sp_pr| {
            // Excel leaves out a chartEx line of no width, where it draws a
            // classic chart's as a hairline.
            let inner: String = sp_pr
                .children
                .iter()
                .map(|child| match (child.name.as_str(), child.attr("w")) {
                    ("ln", Some("0")) => "<a:ln><a:noFill/></a:ln>".to_string(),
                    _ => drawingml_xml(child),
                })
                .collect();
            format!("<c:spPr>{inner}</c:spPr>")
        })
        .unwrap_or_else(|| default.to_string())
}

/// `parent`'s own `cx:txPr` as a `c:txPr`, else `default`.
///
/// Excel reads the text of a chartEx part off the properties of the paragraph
/// end mark, or of a run, and prints the default where only the paragraph's
/// `a:defRPr` states any.
fn tx_pr_or(parent: Option<&Node>, default: &str) -> String {
    let Some(tx_pr) = parent.and_then(|parent| parent.child("txPr")) else {
        return default.to_string();
    };
    let paragraphs = || tx_pr.children_named("p");
    let Some(stated) = paragraphs()
        .find_map(|p| p.child("endParaRPr"))
        .or_else(|| paragraphs().find_map(|p| p.path(&["r", "rPr"])))
    else {
        return default.to_string();
    };
    let Some(mut def_rpr) = parse_default_run(default) else {
        return default.to_string();
    };
    for (key, value) in &stated.attrs {
        def_rpr.attrs.retain(|(name, _)| name != key);
        def_rpr.attrs.push((key.clone(), value.clone()));
    }
    let is_fill = |node: &Node| node.name.ends_with("Fill");
    if stated.children.iter().any(is_fill) {
        def_rpr.children.retain(|child| !is_fill(child));
    }
    let children: String = def_rpr
        .children
        .iter()
        .chain(&stated.children)
        .map(drawingml_xml)
        .collect();
    let attrs: String = def_rpr
        .attrs
        .iter()
        .map(|(key, value)| format!(r#" {key}="{}""#, escape(value)))
        .collect();
    let body: String = tx_pr.child("bodyPr").map(drawingml_xml).unwrap_or_default();
    format!(
        "<c:txPr>{body}<a:lstStyle/><a:p><a:pPr><a:defRPr{attrs}>{children}</a:defRPr></a:pPr></a:p></c:txPr>"
    )
}

/// The `a:defRPr` of one of this module's own `c:txPr` defaults.
fn parse_default_run(default: &str) -> Option<Node> {
    let mut body: Node = parse_tree(default)?;
    let at = |node: &mut Node, name: &str| -> Option<Node> {
        let index: usize = node.children.iter().position(|child| child.name == name)?;
        Some(node.children.swap_remove(index))
    };
    let mut paragraph: Node = at(&mut body, "p")?;
    let mut properties: Node = at(&mut paragraph, "pPr")?;
    at(&mut properties, "defRPr")
}

/// The chart area's own `cx:spPr`, else Excel's chartEx default, placed
/// after `c:chart`.
fn chart_area_xml(root: &Node) -> String {
    sp_pr_or(Some(root), EX_CHART_AREA_SPPR)
}

/// A legend's own `cx:txPr`, else Excel's chartEx default.
fn legend_text_xml(legend: &Node) -> String {
    tx_pr_or(Some(legend), EX_TEXT_TXPR)
}

/// What follows a translated axis' number format: its tick marks, label
/// position, line and text, each as the chartEx axis states it or as Excel
/// draws it by default.
fn axis_tail(axis: &Node, default_line: &str) -> String {
    let tick: &str = match axis.child("majorTickMarks").and_then(|t| t.attr("type")) {
        Some("out") => "out",
        Some("in") => "in",
        Some("cross") => "cross",
        _ => "none",
    };
    format!(
        r#"<c:majorTickMark val="{tick}"/><c:tickLblPos val="nextTo"/>{}{}"#,
        sp_pr_or(Some(axis), default_line),
        tx_pr_or(Some(axis), EX_TEXT_TXPR),
    )
}

/// Settings read off the chartEx axes.
pub(super) struct Axes {
    pub(super) category_title: String,
    /// The category axis' own `cx:numFmt`, as a `c:numFmt`.
    pub(super) category_number_format: String,
    pub(super) value_title: String,
    pub(super) gap_width_percent: Option<u32>,
    /// The value axis' `c:majorGridlines`, empty where it has none.
    pub(super) value_gridlines: String,
    /// Each axis' [`axis_tail`].
    pub(super) category_tail: String,
    pub(super) value_tail: String,
    pub(super) category_deleted: bool,
    pub(super) value_deleted: bool,
    /// The [`axis_tail`] of a pareto's percentage axis.
    pub(super) percent_tail: String,
}

fn read_axes(plot_area: &Node, book: &umya_spreadsheet::Spreadsheet) -> Axes {
    let mut axes = Axes {
        category_title: String::new(),
        category_number_format: String::new(),
        value_title: String::new(),
        gap_width_percent: None,
        value_gridlines: String::new(),
        category_tail: axis_tail(&Node::default(), EX_RULE_SPPR),
        value_tail: axis_tail(&Node::default(), EX_NO_LINE_SPPR),
        category_deleted: true,
        value_deleted: true,
        percent_tail: axis_tail(&Node::default(), EX_NO_LINE_SPPR),
    };
    for axis in plot_area.children_named("axis") {
        let hidden = axis.attr("hidden").is_some_and(|v| v == "1" || v == "true");
        let shown = !hidden && axis.child("tickLabels").is_some();
        let title = title_xml(axis.child("title"), "Axis Title", EX_TEXT_TXPR, book);
        if let Some(scaling) = axis.child("catScaling") {
            axes.category_title = title;
            axes.category_deleted = !shown;
            axes.category_tail = axis_tail(axis, EX_RULE_SPPR);
            axes.category_number_format = axis
                .child("numFmt")
                .filter(|format| format.attr("sourceLinked") != Some("1"))
                .and_then(|format| format.attr("formatCode"))
                .map(|code| {
                    format!(
                        r#"<c:numFmt formatCode="{}" sourceLinked="0"/>"#,
                        escape(code)
                    )
                })
                .unwrap_or_default();
            axes.gap_width_percent = scaling
                .attr("gapWidth")
                .and_then(|gap| gap.parse::<f64>().ok())
                .map(|gap| (gap * 100.0).round().clamp(0.0, 500.0) as u32);
        } else if axis.child("valScaling").is_some() && axis.child("units").is_none() {
            // The first value axis is the primary; a pareto's percentage
            // axis is written separately.
            if axes.value_deleted {
                axes.value_title = title;
                axes.value_deleted = !shown;
                axes.value_gridlines = axis
                    .child("majorGridlines")
                    .map(|grid| {
                        format!(
                            "<c:majorGridlines>{}</c:majorGridlines>",
                            sp_pr_or(Some(grid), EX_RULE_SPPR)
                        )
                    })
                    .unwrap_or_default();
                axes.value_tail = axis_tail(axis, EX_NO_LINE_SPPR);
            }
        } else if axis.child("valScaling").is_some() {
            axes.percent_tail = axis_tail(axis, EX_NO_LINE_SPPR);
        }
    }
    axes
}

/// Read a chartEx part as a chart the renderer draws: the `c:chartSpace` that
/// stands for it, and what goes over or beside that. `None` for a layout
/// neither module knows.
///
/// `style` is the part's related chart style (`cs:chartStyle`). PowerPoint
/// takes from it what the part leaves unstyled; without one, the constants
/// below hold what Excel prints.
pub(in crate::parser) fn read_extended_chart(
    xml: &str,
    style: Option<&str>,
    book: &umya_spreadsheet::Spreadsheet,
) -> Option<(String, ChartExPlot)> {
    let mut root: Node = parse_tree(xml)?;
    if let Some(style) = style.and_then(parse_tree) {
        apply_chart_style(&mut root, &style);
    }
    chartex_as_chart_xml(&root, book)
        .map(|(chart, classic)| (chart, ChartExPlot::Classic(classic)))
        .or_else(|| chartex_ex_plot(&root, book))
}

/// The size a chart style (`cs:chartStyle`) prints data labels at, in points.
pub(in crate::parser) fn style_label_pt(style: &str) -> Option<f64> {
    parse_tree(style)?
        .path(&["dataLabel", "defRPr"])?
        .attr("sz")?
        .parse::<f64>()
        .ok()
        .map(|size| size / 100.0)
        .filter(|size| (1.0..=400.0).contains(size))
}

/// The width of the line a chart style puts round each data point, in points.
pub(in crate::parser) fn style_line_pt(style: &str) -> Option<f64> {
    parse_tree(style)?
        .path(&["dataPoint", "spPr", "ln"])?
        .attr("w")?
        .parse::<f64>()
        .ok()
        .map(|width| width / 12_700.0)
        .filter(|width| (0.0..=100.0).contains(width))
}

/// Write what `style` gives each part of a chartEx tree into the parts that
/// state nothing of the kind themselves.
fn apply_chart_style(root: &mut Node, style: &Node) {
    let text_of_part = |name: &str| -> Option<Node> {
        let part: &Node = style.child(name)?;
        let bare: Node = bare_text(name);
        let mut run: Node = Node {
            name: "endParaRPr".to_string(),
            ..part
                .child("defRPr")
                .or_else(|| is_bare(part).then_some(&bare))?
                .copy()
        };
        let color: Vec<Node> = part
            .child("fontRef")?
            .children
            .iter()
            .map(Node::copy)
            .collect();
        if !color.is_empty()
            && !run
                .children
                .iter()
                .any(|child| child.name.ends_with("Fill"))
        {
            run.children.push(Node::holding("solidFill", color));
        }
        // A title reads its paragraph's defaults, everything else the end mark.
        let defaults: Node = Node {
            name: "defRPr".to_string(),
            ..run.copy()
        };
        Some(Node::holding(
            "txPr",
            vec![Node::holding(
                "p",
                vec![Node::holding("pPr", vec![defaults]), run],
            )],
        ))
    };
    let give = |node: &mut Node, name: &str| {
        if node.child("txPr").is_none()
            && let Some(text) = text_of_part(name)
        {
            node.children.push(text);
        }
    };
    // A style's chart area reaches a slide only where the style lets nothing
    // stand for it (`mods`): a plain one shows the slide through.
    if root.child("spPr").is_none() {
        let area: Option<&Node> = style.child("chartArea");
        let mods: &str = area.and_then(|area| area.attr("mods")).unwrap_or_default();
        let stated: &[Node] = area
            .and_then(|area| area.child("spPr"))
            .map_or(&[], |shape| &shape.children);
        let part = |line: bool, may_go: &str| -> Option<Node> {
            stated
                .iter()
                .find(|part| (part.name == "ln") == line && !mods.contains(may_go))
                .map(|part| in_accent(part, "accent1"))
        };
        let fill: Node = part(false, "allowNoFillOverride")
            .unwrap_or_else(|| Node::holding("noFill", Vec::new()));
        let line: Node = part(true, "allowNoLineOverride")
            .unwrap_or_else(|| Node::holding("ln", vec![Node::holding("noFill", Vec::new())]));
        root.children.push(Node::holding("spPr", vec![fill, line]));
    }
    let shape_of_part = |node: &mut Node, name: &str| {
        if node.child("spPr").is_none()
            && let Some(part) = style.child(name)
            && let Some(shape) = shape_of(part)
        {
            node.children.push(shape);
        }
    };
    let Some(chart) = root.child_mut("chart") else {
        return;
    };
    for part in &mut chart.children {
        match part.name.as_str() {
            "title" => give(part, "title"),
            "legend" => give(part, "legend"),
            "plotArea" => {
                for part in &mut part.children {
                    match part.name.as_str() {
                        "axis" => {
                            let categories: bool = part.child("catScaling").is_some();
                            give(
                                part,
                                if categories {
                                    "categoryAxis"
                                } else {
                                    "valueAxis"
                                },
                            );
                            shape_of_part(
                                part,
                                if categories {
                                    "categoryAxis"
                                } else {
                                    "valueAxis"
                                },
                            );
                            if let Some(title) = part.child_mut("title") {
                                give(title, "axisTitle");
                            }
                            if let Some(grid) = part.child_mut("majorGridlines") {
                                shape_of_part(grid, "gridlineMajor");
                            }
                        }
                        "plotAreaRegion" => part
                            .children
                            .iter_mut()
                            .flat_map(|series| &mut series.children)
                            .filter(|part| part.name == "dataLabels")
                            .for_each(|labels| give(labels, "dataLabel")),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(shape) = style.child("dataPoint").and_then(shape_of) {
        root.children.push(Node::holding("pointStyle", vec![shape]));
    }
}

/// Whether a part of a chart style gives nothing at all: neither a look of
/// its own nor one of the theme's, not even a colour for its text.
fn is_bare(part: &Node) -> bool {
    let refers = |name: &str| -> bool {
        part.child(name).is_none_or(|reference| {
            reference.children.is_empty() && reference.attr("idx").is_none_or(|idx| idx == "0")
        })
    };
    part.child("spPr").is_none()
        && part.child("defRPr").is_none()
        && refers("fillRef")
        && refers("lnRef")
        && (part.child("fontRef")).is_some_and(|font| font.children.is_empty())
}

/// How PowerPoint sets the text of a bare part: small and black.
fn bare_text(name: &str) -> Node {
    let size: &str = match name {
        "title" => "1400",
        "axisTitle" => "900",
        _ => "800",
    };
    let black = Node {
        attrs: vec![("val".to_string(), "000000".to_string())],
        ..Node::holding("srgbClr", Vec::new())
    };
    Node {
        attrs: vec![("sz".to_string(), size.to_string())],
        ..Node::holding("defRPr", vec![Node::holding("solidFill", vec![black])])
    }
}

/// The shape a part of a chart style gives; a bare one is not drawn at all.
fn shape_of(part: &Node) -> Option<Node> {
    let nothing = || Node::holding("noFill", Vec::new());
    part.child("spPr").map(Node::copy).or_else(|| {
        is_bare(part).then(|| {
            let line: Node = Node::holding("ln", vec![nothing()]);
            Node::holding("spPr", vec![nothing(), line])
        })
    })
}

/// `node` with `accent` for the colour a chart style leaves open.
fn in_accent(node: &Node, accent: &str) -> Node {
    let named = |value: &str| if value == "phClr" { accent } else { value }.to_string();
    Node {
        name: node.name.clone(),
        attrs: (node.attrs.iter())
            .map(|(key, value)| (key.clone(), named(value)))
            .collect(),
        text: node.text.clone(),
        children: (node.children.iter())
            .map(|child| in_accent(child, accent))
            .collect(),
    }
}

/// How a chart style draws a data point of the colour `accent`, unless that
/// is a plain fill.
fn styled_point_xml(root: &Node, accent: &str) -> Option<String> {
    let shape: &Node = root.path(&["pointStyle", "spPr"])?;
    let is_plain: bool = shape.child("solidFill").is_some() && shape.child("ln").is_none();
    (!is_plain).then(|| {
        let inner: String = (shape.children.iter())
            .map(|child| drawingml_xml(&in_accent(child, accent)))
            .collect();
        format!("<c:spPr>{inner}</c:spPr>")
    })
}

/// The `c:chartSpace` a chartEx part draws as, or `None` for a layout this
/// does not translate.
fn chartex_as_chart_xml(
    root: &Node,
    book: &umya_spreadsheet::Spreadsheet,
) -> Option<(String, ChartExClassic)> {
    if root.name != "chartSpace" {
        return None;
    }
    let chart = root.child("chart")?;
    let plot_area = chart.child("plotArea")?;
    let region = plot_area.child("plotAreaRegion")?;
    let all_series: Vec<&Node> = region.children_named("series").collect();
    let main = *all_series.first()?;
    let layout: &str = main.attr("layoutId")?;
    let has_pareto_line = all_series
        .iter()
        .any(|series| series.attr("layoutId") == Some("paretoLine"));

    let data_id: &str = main
        .child("dataId")
        .and_then(|id| id.attr("val"))
        .unwrap_or("0");
    let data = root
        .child("chartData")?
        .children_named("data")
        .find(|data| data.attr("id").unwrap_or("0") == data_id)?;
    let values: Dimension = data
        .children
        .iter()
        .find(|dim| dim.name == "numDim" && matches!(dim.attr("type"), Some("val") | Some("size")))
        .map(|dim| read_dimension(dim, book))
        .unwrap_or_default();
    let categories_dim: Option<Dimension> = data
        .children
        .iter()
        .find(|dim| dim.name == "strDim" && dim.attr("type") == Some("cat"))
        .map(|dim| read_dimension(dim, book));
    let count: usize = values.points.len();
    let categories: Vec<String> = (0..count)
        .map(|i| {
            categories_dim
                .as_ref()
                .and_then(|dim| dim.printed(i).map(str::to_string))
                .unwrap_or_else(|| (i + 1).to_string())
        })
        .collect();
    let series_name: String = main
        .child("tx")
        .and_then(|tx| text_of(tx, book))
        .unwrap_or_default();

    let labels = main.child("dataLabels");
    let hidden_labels: Vec<usize> = labels
        .map(|labels| {
            labels
                .children_named("dataLabelHidden")
                .filter_map(|hidden| hidden.attr("idx")?.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    // A point's own `cx:dataLabel` outranks the series' `cx:dataLabels` for
    // what the label shows, its separator and its number format.
    let label_for = |index: usize, printed: String| -> Option<String> {
        let labels = labels?;
        if hidden_labels.contains(&index) {
            return None;
        }
        let point: Option<&Node> = labels.children_named("dataLabel").find(|label| {
            label.attr("idx").and_then(|idx| idx.parse::<usize>().ok()) == Some(index)
        });
        let setting = |name: &str| point.and_then(|p| p.child(name)).or(labels.child(name));
        let visibility = setting("visibility");
        let shows = |name: &str, default: bool| -> bool {
            visibility
                .and_then(|v| v.attr(name))
                .map_or(default, |v| v == "1" || v == "true")
        };
        let value_text: String = setting("numFmt")
            .filter(|format| format.attr("sourceLinked") != Some("1"))
            .and_then(|format| format.attr("formatCode"))
            .zip(values.number(index))
            .map_or(printed, |(code, value)| {
                umya_spreadsheet::helper::number_format::to_formatted_string(
                    value.to_string(),
                    code,
                )
            });
        let mut parts: Vec<String> = Vec::new();
        if shows("seriesName", false) {
            parts.push(if series_name.is_empty() {
                "Series1".to_string()
            } else {
                series_name.clone()
            });
        }
        if shows("categoryName", false) {
            parts.push(categories[index].clone());
        }
        if shows("value", true) {
            parts.push(value_text);
        }
        let separator: String =
            setting("separator").map_or_else(|| ", ".to_string(), |s| s.text.clone());
        (!parts.is_empty()).then(|| parts.join(&separator))
    };
    let shows_value: bool = labels
        .and_then(|labels| labels.child("visibility"))
        .map_or(labels.is_some(), |visibility| {
            visibility.attr("value") != Some("0")
        });
    let printed_value = |index: usize| -> String {
        values
            .printed(index)
            .map(str::to_string)
            .unwrap_or_else(|| general(values.number(index).unwrap_or(0.0)))
    };

    let label_text: String = tx_pr_or(labels, EX_LABEL_TXPR);
    let axes: Axes = read_axes(plot_area, book);
    let title: String = title_xml(chart.child("title"), "Chart Title", EX_TITLE_TXPR, book);
    let legend: String = chart
        .child("legend")
        .map(|legend| {
            let position = match legend.attr("pos") {
                Some("t") => "t",
                Some("b") => "b",
                Some("l") => "l",
                _ => "r",
            };
            // The unpainted base of a waterfall or a funnel (series 0) has no
            // legend entry, nor has a pareto's line (series 1).
            let base_entry = match layout {
                "waterfall" | "funnel" => {
                    r#"<c:legendEntry><c:idx val="0"/><c:delete val="1"/></c:legendEntry>"#
                }
                _ if has_pareto_line => {
                    r#"<c:legendEntry><c:idx val="1"/><c:delete val="1"/></c:legendEntry>"#
                }
                _ => "",
            };
            format!(
                r#"<c:legend><c:legendPos val="{position}"/>{base_entry}<c:overlay val="0"/>{}</c:legend>"#,
                legend_text_xml(legend)
            )
        })
        .unwrap_or_default();

    let mut classic = ChartExClassic {
        connectors: main
            .path(&["layoutPr", "visibility"])
            .and_then(|visibility| visibility.attr("connectorLines"))
            .is_none_or(|shown| shown != "0" && shown != "false"),
        labels_inside: labels
            .and_then(|labels| labels.attr("pos"))
            .is_some_and(|place| matches!(place, "inEnd" | "ctr" | "inBase")),
        shaded: main.child("spPr").is_none()
            && root
                .path(&["pointStyle", "spPr"])
                .is_some_and(|shape| shape.child("solidFill").is_none()),
        ..ChartExClassic::default()
    };
    let (bar_dir, grouping, series, categories, overlap, value_axis_deleted) = match layout {
        "waterfall" => {
            let subtotals: Vec<usize> = main
                .path(&["layoutPr", "subtotals"])
                .map(|subtotals| {
                    subtotals
                        .children_named("idx")
                        .filter_map(|idx| idx.attr("val")?.parse().ok())
                        .collect()
                })
                .unwrap_or_default();
            let mut base = Series {
                name: String::new(),
                points: vec![None; count],
                fill: None,
                shape: None,
                hidden: true,
            };
            let mut rises = Series {
                name: "Increase".to_string(),
                points: vec![None; count],
                fill: Some("accent1"),
                shape: styled_point_xml(root, "accent1"),
                hidden: false,
            };
            let mut falls = Series {
                name: "Decrease".to_string(),
                points: vec![None; count],
                fill: Some("accent2"),
                shape: styled_point_xml(root, "accent2"),
                hidden: false,
            };
            let mut totals = Series {
                name: "Total".to_string(),
                points: vec![None; count],
                fill: Some("accent3"),
                shape: styled_point_xml(root, "accent3"),
                hidden: false,
            };
            let mut running: f64 = 0.0;
            classic.running = vec![None; count];
            for index in 0..count {
                let Some(value) = values.number(index) else {
                    continue;
                };
                let label = label_for(index, printed_value(index));
                if subtotals.contains(&index) {
                    classic.running[index] = Some((0.0, value));
                    running = value;
                    totals.points[index] = Some((value, label));
                    continue;
                }
                classic.running[index] = Some((running, running + value));
                let (low, high) = if value >= 0.0 {
                    (running, running + value)
                } else {
                    (running + value, running)
                };
                base.points[index] = Some((low, None));
                let target = if value >= 0.0 { &mut rises } else { &mut falls };
                target.points[index] = Some((high - low, label));
                running += value;
            }
            (
                "col",
                "stacked",
                vec![base, rises, falls, totals],
                categories,
                true,
                axes.value_deleted,
            )
        }
        "funnel" => {
            let largest: f64 = (0..count)
                .filter_map(|i| values.number(i))
                .fold(0.0, f64::max);
            // A bar chart runs its categories bottom-up; a funnel's first
            // category is on top.
            let order: Vec<usize> = (0..count).rev().collect();
            let base = Series {
                name: String::new(),
                points: order
                    .iter()
                    .map(|&i| values.number(i).map(|v| ((largest - v.abs()) / 2.0, None)))
                    .collect(),
                fill: None,
                shape: None,
                hidden: true,
            };
            let bars = Series {
                name: if series_name.is_empty() {
                    "Series1".to_string()
                } else {
                    series_name.clone()
                },
                points: order
                    .iter()
                    .map(|&i| {
                        values
                            .number(i)
                            .map(|v| (v.abs(), label_for(i, printed_value(i))))
                    })
                    .collect(),
                fill: Some("accent1"),
                shape: shape_xml(main).or_else(|| styled_point_xml(root, "accent1")),
                hidden: false,
            };
            let categories: Vec<String> = order.iter().map(|&i| categories[i].clone()).collect();
            ("bar", "stacked", vec![base, bars], categories, true, true)
        }
        "clusteredColumn" => {
            let numbers: Vec<f64> = (0..count).filter_map(|i| values.number(i)).collect();
            let binning = main.path(&["layoutPr", "binning"]);
            let aggregation = main.path(&["layoutPr", "aggregation"]).is_some();
            let (mut categories, mut heights): (Vec<String>, Vec<f64>) =
                if let Some(binning) = binning {
                    bins(&numbers, binning)
                } else if aggregation || has_pareto_line {
                    // Sum by category, in first-seen order.
                    let mut names: Vec<String> = Vec::new();
                    let mut sums: Vec<f64> = Vec::new();
                    for (index, category) in categories.iter().enumerate() {
                        let Some(value) = values.number(index) else {
                            continue;
                        };
                        match names.iter().position(|name| name == category) {
                            Some(at) => sums[at] += value,
                            None => {
                                names.push(category.clone());
                                sums.push(value);
                            }
                        }
                    }
                    (names, sums)
                } else {
                    (
                        categories.clone(),
                        (0..count)
                            .map(|i| values.number(i).unwrap_or(f64::NAN))
                            .collect(),
                    )
                };
            if has_pareto_line {
                let mut order: Vec<usize> = (0..heights.len()).collect();
                order.sort_by(|a, b| heights[*b].total_cmp(&heights[*a]));
                categories = order.iter().map(|&i| categories[i].clone()).collect();
                heights = order.iter().map(|&i| heights[i]).collect();
            }
            let labelled = labels.is_some() && shows_value;
            let bars = Series {
                name: series_name.clone(),
                points: heights
                    .iter()
                    .map(|h| h.is_finite().then(|| (*h, labelled.then(|| general(*h)))))
                    .collect(),
                fill: Some("accent1"),
                shape: shape_xml(main).or_else(|| styled_point_xml(root, "accent1")),
                hidden: false,
            };
            (
                "col",
                "clustered",
                vec![bars],
                categories,
                false,
                axes.value_deleted,
            )
        }
        _ => return None,
    };

    let mut out = String::new();
    out.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:roundedCorners val="0"/><c:chart>"#,
    );
    out.push_str(&title);
    let _ = write!(
        out,
        r#"<c:autoTitleDeleted val="{}"/><c:plotArea><c:barChart><c:barDir val="{bar_dir}"/><c:grouping val="{grouping}"/><c:varyColors val="0"/>"#,
        if title.is_empty() { 1 } else { 0 }
    );
    let label_position = if grouping == "stacked" && bar_dir == "bar" {
        "ctr"
    } else {
        "outEnd"
    };
    for (index, entry) in series.iter().enumerate() {
        out.push_str(&series_xml(
            index,
            entry,
            &categories,
            if grouping == "stacked" && bar_dir == "col" {
                "inEnd"
            } else {
                label_position
            },
            &label_text,
        ));
    }
    let _ = write!(
        out,
        r#"<c:gapWidth val="{}"/>{}<c:axId val="1"/><c:axId val="2"/></c:barChart>"#,
        axes.gap_width_percent
            .unwrap_or(if layout == "funnel" { 6 } else { 50 }),
        if overlap {
            r#"<c:overlap val="100"/>"#
        } else {
            ""
        }
    );
    if has_pareto_line && layout == "clusteredColumn" {
        // The cumulative share, largest category first, on its own 0-100% axis.
        let heights: Vec<f64> = series[0]
            .points
            .iter()
            .map(|p| p.as_ref().map_or(0.0, |(v, _)| *v))
            .collect();
        let total: f64 = heights.iter().sum();
        let mut running = 0.0;
        let line = Series {
            name: String::new(),
            points: heights
                .iter()
                .map(|h| {
                    running += h;
                    Some((if total > 0.0 { running / total } else { 0.0 }, None))
                })
                .collect(),
            fill: Some("accent2"),
            shape: None,
            hidden: false,
        };
        out.push_str(r#"<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>"#);
        out.push_str(&series_xml(series.len(), &line, &categories, "r", "").replace(
            r#"<c:spPr><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></c:spPr>"#,
            r#"<c:spPr><a:ln w="28575"><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></a:ln></c:spPr><c:marker><c:symbol val="none"/></c:marker>"#,
        ).replace("</c:ser>", r#"<c:smooth val="0"/></c:ser>"#));
        out.push_str(r#"<c:axId val="3"/><c:axId val="4"/></c:lineChart>"#);
    }
    let _ = write!(
        out,
        r#"<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="{}"/><c:axPos val="{}"/>{}{}{}<c:crossAx val="2"/>{}</c:catAx>"#,
        u8::from(axes.category_deleted),
        if bar_dir == "bar" { "l" } else { "b" },
        axes.category_title,
        axes.category_number_format,
        axes.category_tail,
        // A waterfall's names stand at the foot; the columns of a histogram
        // still grow from zero.
        if grouping == "stacked" {
            r#"<c:crosses val="min"/>"#
        } else {
            ""
        },
    );
    let _ = write!(
        out,
        r#"<c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="{}"/><c:axPos val="{}"/>{}{}{}<c:crossAx val="1"/></c:valAx>"#,
        u8::from(value_axis_deleted),
        if bar_dir == "bar" { "b" } else { "l" },
        if value_axis_deleted {
            ""
        } else {
            &axes.value_gridlines
        },
        axes.value_title,
        axes.value_tail,
    );
    if has_pareto_line && layout == "clusteredColumn" {
        let _ = write!(
            out,
            r#"<c:catAx><c:axId val="3"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="1"/><c:axPos val="b"/><c:crossAx val="4"/></c:catAx><c:valAx><c:axId val="4"/><c:scaling><c:orientation val="minMax"/><c:max val="1"/><c:min val="0"/></c:scaling><c:delete val="0"/><c:axPos val="r"/><c:numFmt formatCode="0%" sourceLinked="0"/>{}<c:crossAx val="3"/><c:crosses val="max"/><c:majorUnit val="0.1"/></c:valAx>"#,
            axes.percent_tail
        );
    }
    out.push_str("</c:plotArea>");
    out.push_str(&legend);
    out.push_str(r#"<c:plotVisOnly val="1"/></c:chart>"#);
    out.push_str(&chart_area_xml(root));
    out.push_str("</c:chartSpace>");
    Some((out, classic))
}

/// A histogram's bins over `numbers`, as Excel labels and counts them.
///
/// `cx:binning` states a bin width (`cx:binSize`) or count (`cx:binCount`),
/// else the width comes from Scott's normal reference rule,
/// `3.5 σ / n^(1/3)`. Bins start at the smallest value; with
/// `intervalClosed="r"` each bin is `(a, b]` and the first `[a, b]`.
/// `underflow`/`overflow` gather everything at or below, or above, a cut-off
/// into one bin labelled `≤a` or `>b`.
fn bins(numbers: &[f64], binning: &Node) -> (Vec<String>, Vec<f64>) {
    if numbers.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let closed_right: bool = binning.attr("intervalClosed") != Some("l");
    let parse = |name: &str| binning.attr(name).and_then(|v| v.parse::<f64>().ok());
    let underflow: Option<f64> = parse("underflow");
    let overflow: Option<f64> = parse("overflow");
    let min: f64 = numbers.iter().copied().fold(f64::INFINITY, f64::min);
    let max: f64 = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let low: f64 = underflow.unwrap_or(min);
    let high: f64 = overflow.unwrap_or(max);
    let span: f64 = (high - low).max(0.0);
    let child_value = |name: &str| {
        binning
            .child(name)
            .and_then(|node| node.attr("val"))
            .and_then(|v| v.parse::<f64>().ok())
    };
    let width: f64 = if let Some(size) = child_value("binSize").filter(|s| *s > 0.0) {
        size
    } else if let Some(count) = child_value("binCount").filter(|c| *c >= 1.0) {
        if span > 0.0 {
            span / count.floor()
        } else {
            1.0
        }
    } else {
        let n = numbers.len() as f64;
        let mean = numbers.iter().sum::<f64>() / n;
        let variance = if n > 1.0 {
            numbers.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0)
        } else {
            0.0
        };
        // Excel shows the automatic width rounded to two significant
        // figures, and bins by that rounded width.
        let scott = round_significant(3.5 * variance.sqrt() / n.cbrt(), 2);
        if scott > 0.0 { scott } else { 1.0 }
    };
    let bin_count: usize = if span > 0.0 {
        ((span / width) - 1e-9).ceil().max(1.0) as usize
    } else {
        1
    }
    .min(1000);
    let mut labels: Vec<String> = Vec::new();
    let mut counts: Vec<f64> = Vec::new();
    if let Some(cut) = underflow {
        labels.push(format!("≤ {}", general(cut)));
        counts.push(numbers.iter().filter(|x| **x <= cut).count() as f64);
    }
    for bin in 0..bin_count {
        let a = low + bin as f64 * width;
        let b = a + width;
        let first = bin == 0 && underflow.is_none();
        let last = bin + 1 == bin_count && overflow.is_none();
        let inside = |x: f64| {
            if underflow.is_some_and(|cut| x <= cut) || overflow.is_some_and(|cut| x > cut) {
                return false;
            }
            if closed_right {
                (x > a || (first && x >= a)) && (x <= b || last)
            } else {
                (x >= a) && (x < b || (last && x <= b))
            }
        };
        let (open, close) = if closed_right {
            (if first { '[' } else { '(' }, ']')
        } else {
            ('[', if last { ']' } else { ')' })
        };
        labels.push(format!("{open}{}, {}{close}", general(a), general(b)));
        counts.push(numbers.iter().filter(|x| inside(**x)).count() as f64);
    }
    if let Some(cut) = overflow {
        labels.push(format!("> {}", general(cut)));
        counts.push(numbers.iter().filter(|x| **x > cut).count() as f64);
    }
    (labels, counts)
}

fn round_significant(value: f64, digits: i32) -> f64 {
    if value == 0.0 || !value.is_finite() {
        return value;
    }
    let scale: f64 = 10f64.powi(digits - 1 - value.abs().log10().floor() as i32);
    (value * scale).round() / scale
}
