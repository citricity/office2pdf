use std::collections::BTreeMap;

use super::style::{Alignment, Color, ParagraphStyle, TabLeader, TextStyle};

/// Header or footer content for flow pages and worksheets.
#[derive(Debug, Clone, Default)]
pub struct HeaderFooter {
    pub paragraphs: Vec<HeaderFooterParagraph>,
    /// Distance in points from the page edge, when the source states one.
    pub distance_from_edge: Option<f64>,
    /// Fit-to-page scale of a worksheet header/footer's horizontal coordinate
    /// box. `None` for flow-page stories and sheets whose story is not scaled.
    pub sheet_print_scale: Option<f64>,
    /// Drawing shapes, tables and anchored pictures placed in the page
    /// overlay. Shapes may be page-relative or anchored to a header/footer
    /// paragraph; a decorative header banner carries no text (issue #961). A table with
    /// [`HeaderFooterShape::flows_in_story`] is drawn there too, but counts
    /// toward the story's height (issue #2250).
    pub shapes: Vec<HeaderFooterShape>,
}

/// An element a header or footer story draws in the page overlay: a drawing,
/// a picture or a table, which may still sit in the story's flow
/// ([`Self::flows_in_story`]).
#[derive(Debug, Clone)]
pub struct HeaderFooterShape {
    pub content: HeaderFooterShapeContent,
    pub frame: HeaderFooterFrame,
    /// Header/footer paragraph a text-flow-relative drawing is anchored to.
    /// Page-relative drawings and floating tables leave this unset.
    pub anchor_paragraph_index: Option<usize>,
    /// On-page size in points. Drawing shapes use `wp:extent`; pictures
    /// their image's size; tables converted column widths and declared row
    /// heights.
    pub width: f64,
    pub height: f64,
    /// Drawing-shape and picture z-order from `<wp:anchor behindDoc="1">`.
    /// Header/footer tables are placed behind the main story to match Word's
    /// paint order.
    pub behind_text: bool,
    /// Whether this is a table in the story's text flow — a top-level `w:tbl`
    /// that no `w:tblpPr` positions — whose rows Word stacks with the story's
    /// paragraphs, so they count toward the story's height (issue #2250).
    /// False for drawings and positioned tables.
    pub flows_in_story: bool,
}

/// Content drawn in a header/footer's page overlay.
#[derive(Debug, Clone)]
pub enum HeaderFooterShapeContent {
    Shape(Shape),
    /// A floating `w:tbl` from a header/footer part.
    Table(Table),
    /// A `wp:anchor` picture positioned against the page or its margins,
    /// which Word draws there rather than in the story's flow (issue #2327).
    Picture(HeaderFooterPicture),
    /// WordArt, a text watermark above all.
    WordArt(Box<DrawingGroup>),
}

/// A header or footer picture drawn at its anchor, and how the story's text
/// makes room for it.
#[derive(Debug, Clone)]
pub struct HeaderFooterPicture {
    pub image: ImageData,
    /// The anchor's `wp:wrap*` element; [`WrapMode::Behind`] for
    /// `behindDoc="1"`.
    pub wrap_mode: WrapMode,
    /// `wp:anchor/@distT`, `@distR`, `@distB` and `@distL` in points: the
    /// space text keeps from the picture.
    pub wrap_distance: Insets,
}

/// A paragraph within a header or footer.
#[derive(Debug, Clone)]
pub struct HeaderFooterParagraph {
    pub style: ParagraphStyle,
    pub elements: Vec<HFInline>,
    pub border: Option<CellBorder>,
    /// `w:pBdr` per-side `w:space` offsets in points, which set the gap Word
    /// leaves between the paragraph text and each rule.
    pub border_space: Option<Insets>,
    pub frame: Option<HeaderFooterFrame>,
    /// Whether Excel draws this worksheet header/footer section through its
    /// rich-text path, which seats the text one point lower — and a left
    /// section one point further left — than a section drawn as one uniform
    /// run (issues #1552, #1728).
    ///
    /// Set for a section that changes face, size or colour partway through
    /// its text, or that breaks a line; shared by every paragraph (line) of
    /// that section. Always `false` for a flow-page story.
    pub sheet_section_is_rich: bool,
}

/// Page- or margin-relative positioning for a header/footer paragraph frame.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderFooterFrame {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub horizontal_anchor: FrameAnchor,
    pub vertical_anchor: FrameAnchor,
    /// `<wp:align>` in place of an offset, resolved against the anchor's
    /// reference frame at render time because the parser does not know the
    /// page size. `None` means the offset above states the position
    /// (issue #847).
    pub horizontal_align: Option<FrameAlign>,
    pub vertical_align: Option<FrameAlign>,
    /// The text box's own left/top padding in points, applied *after* the
    /// alignment above resolves — the alignment pins the box, the padding sits
    /// inside it. Zero for a `w:framePr` frame, which has no padding of its
    /// own (issue #847).
    pub inset_left: f64,
    pub inset_top: f64,
    /// When the shape seats its text at its own bottom edge (`<a:bodyPr
    /// anchor="b">`), the gap between that edge and the reference frame's
    /// bottom — so the block is placed upward from the page rather than
    /// downward from the box's top, which is the only way its height enters
    /// the position (issue #847).
    pub bottom_offset: Option<f64>,
    /// Whether the box's paragraph wraps inside it. `<a:bodyPr wrap="none">`
    /// says it does not: the line stays whole and hangs out of the text column,
    /// which the same element's `horzOverflow="overflow"` then permits
    /// (issue #967). True for everything else, including a `w:framePr` frame.
    pub wraps_text: bool,
}

/// Which edge of the reference frame a `<wp:align>` pins a shape to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameAlign {
    Start,
    Center,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FrameAnchor {
    Page,
    Margin,
    #[default]
    Text,
}

/// A position-relative tab (`w:ptab`) inside header/footer content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PositionedTab {
    pub alignment: PositionedTabAlignment,
    pub relative_to: PositionedTabRelativeTo,
    pub leader: TabLeader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PositionedTabAlignment {
    Center,
    #[default]
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PositionedTabRelativeTo {
    Indent,
    #[default]
    Margin,
}

/// An inline element within a header or footer paragraph.
#[derive(Debug, Clone)]
pub enum HFInline {
    /// A text run with styling.
    Run(Run),
    /// An inline image embedded in the header or footer part.
    Image(ImageData),
    /// Current page number field, carrying the run properties of the `w:r`
    /// that holds it so the number matches the surrounding literals.
    PageNumber(TextStyle),
    /// Total page count field, styled like [`HFInline::PageNumber(TextStyle::default())`].
    TotalPages(TextStyle),
    /// Alignment tab positioned relative to the paragraph indent or page margin.
    PositionedTab(PositionedTab),
}

/// Block-level content elements.
#[derive(Debug, Clone)]
pub enum Block {
    Paragraph(Paragraph),
    Table(Table),
    /// A Word table positioned by `w:tblpPr`, outside the document's text flow.
    FloatingTable(Box<FloatingTable>),
    /// Body paragraphs Word lifts out of the text flow into a `w:framePr`
    /// frame, or WordArt that text keeps clear of.
    TextFrame(Box<TextFrame>),
    Image(ImageData),
    /// Consecutive inline images from one flow paragraph.
    InlineImages(Vec<ImageData>),
    FloatingImage(FloatingImage),
    FloatingTextBox(FloatingTextBox),
    FloatingShape(FloatingShape),
    /// Cached DrawingML artwork or old-style WordArt, in the document's flow
    /// or, with an anchor, outside it.
    DrawingGroup(Box<DrawingGroup>),
    List(List),
    MathEquation(MathEquation),
    /// Boxed for the same reason [`super::document::FixedElementKind::Chart`]
    /// is: `Chart` is much the largest variant, and carrying it inline made
    /// every `Block` of every flow page pay for it (clippy's
    /// `large_enum_variant`).
    Chart(Box<Chart>),
    /// A `TOC` field's result, computed at render time from the document's own
    /// headings or captions.
    TableOfContents(TableOfContents),
    /// A paragraph numbered by a `SEQ` field — a figure or table caption.
    ///
    /// It renders exactly like the paragraph it wraps; the wrapper exists so a
    /// `TOC \a` list can collect it (issue #576).
    Caption(Caption),
    PageBreak,
    ColumnBreak,
}

/// What a `TOC` field collects.
///
/// Word stores the entries it last computed inside the field. A generated
/// document leaves the field dirty and empty for Word to fill on open, so the
/// entries have to be computed rather than read (issue #576).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableOfContents {
    /// `TOC \o "1-3"`: paragraphs whose style carries `w:outlineLvl`, to this
    /// depth.
    Headings { depth: u8 },
    /// `TOC \a "Figure"`: the captions counted by that `SEQ` identifier.
    Captions { identifier: String },
}

/// A caption paragraph and the `SEQ` identifier numbering it.
#[derive(Debug, Clone)]
pub struct Caption {
    /// The `SEQ` identifier — `Figure`, `Table` — whose list collects this.
    pub identifier: String,
    /// The text a `TOC \a` list shows: the caption without the label and the
    /// field's number, which Word leaves out of the list.
    pub entry_text: String,
    pub paragraph: Paragraph,
}

/// What `c:chartSpace/c:spPr/a:ln` asks for around the whole chart area.
///
/// The three cases are visually opposite and the corpus holds all of them, so
/// one unconditional default would put a border on charts that ask for none and
/// the wrong border on charts that ask for their own (#637):
///
/// - `xlsx/poi/WithChart.xlsx` declares no `a:ln` at all — [`Self::Default`].
/// - `xlsx/poi/123233_charts.xlsx` and `pptx/oxp_CU018-Chart-Cached-Data-41.pptx`
///   declare `<a:ln><a:noFill/></a:ln>` — [`Self::Suppressed`].
/// - `xlsx/office2pdf_repository_workbook.xlsx` declares a 9360 EMU `#d9d9d9`
///   line and `pptx/chart-picture-bg.pptx` a 28575 EMU accent one —
///   [`Self::Explicit`].
#[derive(Debug, Clone, PartialEq, Default)]
pub enum ChartAreaOutline {
    /// No `a:ln` at all, so the automatic outline applies — and what that is
    /// depends on [`Chart::host`]: Excel and Word draw a thin one, PowerPoint
    /// draws none (issue #823).
    #[default]
    Default,
    /// `<a:ln><a:noFill/></a:ln>` — the file asks for no outline.
    Suppressed,
    /// An explicit line. Either component falls back to the default when the
    /// file leaves it out, or names a colour this parser cannot resolve.
    Explicit {
        /// `a:ln/@w` converted from EMU.
        width_pt: Option<f64>,
        /// The line's `a:solidFill/a:srgbClr`.
        color: Option<Color>,
    },
}

/// What `c:chartSpace/c:spPr` asks Office to paint behind the whole chart.
///
/// The declaration belongs to the chart space, outside `c:chart`, so it covers
/// the title as well as the plot. Absence and `<a:noFill/>` stay distinct even
/// though both currently render transparently: absence leaves the host's
/// automatic behavior available, while `noFill` explicitly disables it
/// (issue #1217).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ChartAreaFill {
    /// No top-level fill declaration in the chart area's `c:spPr`.
    #[default]
    Unspecified,
    /// A top-level `<a:noFill/>` explicitly makes the chart area transparent.
    Transparent,
    /// A top-level `<a:solidFill>` with a literal or theme-resolved colour.
    Solid(Color),
    /// A top-level `<a:gradFill>`.
    Gradient(ChartAreaGradient),
    /// A top-level `<a:pattFill>`.
    Pattern(PatternFill),
}

/// How many stops a [`ChartAreaGradient`] keeps between its two ends.
pub const CHART_GRADIENT_MIDDLE_STOPS: usize = 6;

/// A chart part's `<a:gradFill>`: its ends and the stops between them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartAreaGradient {
    /// The colour at the gradient's start: the left of an unturned linear
    /// gradient, the centre of a `path` one.
    pub start: Color,
    /// The colour at its end.
    pub end: Color,
    /// `<a:path>`: the colours run from a focus out, rather than along a line.
    pub path: Option<GradientPathShape>,
    /// Where that focus lies (`<a:fillToRect>`), as shares of the width and
    /// the height.
    pub focus: (f32, f32),
    /// `<a:lin ang>` in degrees clockwise of left-to-right; 0 when absent.
    pub angle_deg: f64,
    /// Where the start and end stops sit along the gradient (`<a:gs pos>`,
    /// 0 to 1): the colour is flat before the first and after the last.
    pub stop_positions: (f64, f64),
    /// Each end stop's opacity, from its colour's `<a:alpha>` (0 to 1).
    pub stop_opacities: (f64, f64),
    /// The stops strictly between the two positions, in order: where each
    /// sits, its colour and its opacity.
    pub middle: [Option<(f32, Color, f32)>; CHART_GRADIENT_MIDDLE_STOPS],
}

/// The Office application and surface a chart came from.
///
/// Excel and PowerPoint disagree about what "the automatic chart-area outline"
/// is: Excel draws one and PowerPoint draws none, so the same
/// [`ChartAreaOutline::Default`] has to resolve differently depending on where
/// the chart part was found (issue #823). Excel also gives an anchored
/// worksheet chart and a chartsheet different legend geometry even though
/// both chart parts live in the same package (issue #1315). The chart part
/// itself says nothing about either distinction; only the loader knows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ChartHost {
    /// A chart hosted by an Excel worksheet, whether drawing-anchored or an
    /// orphaned chart part with no drawing placement.
    Spreadsheet,
    /// A chart occupying an Excel chartsheet.
    ///
    /// Excel gives chartsheet chrome a separate layout regime from an
    /// anchored worksheet chart even though both live in a workbook.
    SpreadsheetChartsheet,
    /// A chart on a slide.
    Presentation,
    /// A chart in a document. Its automatic outline is unmeasured, so it keeps
    /// the spreadsheet's, which is what every chart took before #823.
    #[default]
    WordProcessing,
}

/// A time unit of a date axis, from `<c:baseTimeUnit>` / `<c:majorTimeUnit>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartTimeUnit {
    Days,
    Months,
    Years,
}

/// How a `<c:dateAx>` spreads its categories over time.
///
/// Excel gives a date axis one slot per base time unit between its first and
/// last date, whether or not a point falls in it, and labels it every major
/// unit from the first slot; the series' points sit in the slots of their
/// dates, and a line runs straight across the slots between them.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartDateAxis {
    /// `<c:baseTimeUnit>`, or the unit Excel picks from the dates.
    pub base: ChartTimeUnit,
    /// `<c:majorUnit>` with `<c:majorTimeUnit>` (the base unit when absent).
    /// `None` leaves the label interval to the automatic choice.
    pub major: Option<(u32, ChartTimeUnit)>,
    /// The date serial each category slot stands for, one per category.
    pub slots: Vec<f64>,
}

/// The label the parser gives a `<c:radarChart>`.
///
/// The radar family has no `ChartType` variant of its own, so the parser and
/// the renderer agree through this one string rather than repeating the
/// literal (issue #679).
pub const RADAR_CHART_LABEL: &str = "Radar Chart";

/// The label the parser gives a `<c:bubbleChart>`, which the XY plot draws.
pub const BUBBLE_CHART_LABEL: &str = "Bubble Chart";

/// A chart extracted from an embedded chart object.
#[derive(Debug, Clone)]
pub struct Chart {
    /// The type of chart (bar, line, pie, etc.).
    pub chart_type: ChartType,
    /// `<c:holeSize val>` for a doughnut, as a percentage of the outer radius.
    /// `None` for every other type (issue #679).
    pub hole_size_percent: Option<u32>,
    /// `<c:firstSliceAng val>` for a pie or doughnut: how far clockwise of
    /// twelve o'clock the first wedge begins, in degrees.
    ///
    /// `None` where the element is absent or the family never declares it.
    /// `ST_FirstSliceAng` defaults to 0, which is the twelve o'clock start
    /// every pie drew before, so nothing is substituted for the absence
    /// (issue #1429).
    pub first_slice_angle_deg: Option<u32>,
    /// Optional chart title.
    pub title: Option<String>,
    /// Category labels (x-axis or pie slice names).
    pub categories: Vec<String>,
    /// Data series.
    pub series: Vec<ChartSeries>,
    /// How a category's series share one bar.
    pub grouping: ChartGrouping,
    /// Where the legend sits, from `<c:legendPos>`.
    pub legend_position: LegendPosition,
    /// Whether the chart declares a `<c:legend>` at all, and did not switch it
    /// off with `<c:delete val="1"/>`.
    ///
    /// Separate from `legend_position`, which falls back to a default for
    /// every chart and so cannot distinguish "no legend" from "legend on the
    /// right" (issue #762).
    pub has_legend: bool,
    /// Title of the category axis, from `<c:catAx><c:title>`.
    pub category_axis_title: Option<String>,
    /// Title of the value axis, from `<c:valAx><c:title>`. Office writes it
    /// rotated a quarter turn anticlockwise along the axis.
    pub value_axis_title: Option<String>,
    /// Where the category axis puts its major tick marks, from
    /// `<c:catAx><c:majorTickMark>`.
    pub category_axis_major_tick_mark: AxisTickMark,
    /// Where the value axis puts its major tick marks, from
    /// `<c:valAx><c:majorTickMark>`.
    pub value_axis_major_tick_mark: AxisTickMark,
    /// What `<c:catAx><c:spPr>` says about the category axis' line.
    pub category_axis_line: ChartLine,
    /// What `<c:valAx><c:spPr>` says about the value axis' line.
    pub value_axis_line: ChartLine,
    /// `<c:valAx><c:majorUnit>` — the tick interval the part states.
    /// `None` leaves the interval to the automatic scale (issue #882).
    pub value_axis_major_unit: Option<f64>,
    /// `<c:valAx><c:scaling><c:min>` — the value the axis starts at.
    ///
    /// `None` leaves that end to the automatic scale, which starts at zero
    /// unless the data reaches below it. A stated minimum is what puts zero
    /// inside the plot rather than on its edge, and the category axis is drawn
    /// on the value-zero line wherever that lands (issue #1184).
    pub value_axis_min: Option<f64>,
    /// `<c:valAx><c:scaling><c:max>` — the value the axis ends at. `None`
    /// leaves that end to the automatic scale (issue #1184).
    pub value_axis_max: Option<f64>,
    /// Resolved major-gridline stroke. An absent `<c:majorGridlines>` is
    /// suppressed; a present element without a stroke is automatic.
    pub major_gridline_line: ChartLine,
    /// Whether `<c:catAx><c:delete>` switched the category axis off.
    pub category_axis_deleted: bool,
    /// Whether `<c:valAx><c:delete>` switched the value axis off.
    ///
    /// Office keeps the rest of a switched-off axis' settings — a hidden axis
    /// usually still carries `<c:majorTickMark val="out"/>` — so the flag is
    /// what decides whether the axis is drawn, not the settings beside it.
    pub value_axis_deleted: bool,
    /// How the bars of one category share the band it gets, from
    /// `<c:barChart>`. Charts outside the bar family carry the defaults.
    pub bar_band_layout: BarBandLayout,
    /// `accent1`..`accent6` of the theme the chart's package declares, in that
    /// order, for series that state no fill of their own.
    ///
    /// Empty when the package has no theme, or names fewer than six accents,
    /// in which case the renderer keeps its built-in palette. That palette is
    /// the Office 2013+ one, so a file built on any other theme was recoloured
    /// by it (issue #670).
    pub theme_accent_colors: Vec<Color>,
    /// What the chart area's own outline should be, from
    /// `c:chartSpace/c:spPr/a:ln` (#637).
    pub chart_area_outline: ChartAreaOutline,
    /// What the chart area's own background should be, from the top-level fill
    /// inside `c:chartSpace/c:spPr` (#1217).
    pub chart_area_fill: ChartAreaFill,
    /// The default face for chart text, unless an axis overrides it, from
    /// `c:chartSpace/c:txPr/a:p/a:pPr/a:defRPr/a:latin@typeface`.
    ///
    /// `None` when the chart names none, which is the common case: the face
    /// then comes from the package theme's minor font, since chart text is
    /// body text. The parser leaves a `+mn-lt`/`+mj-lt` token unresolved
    /// because the chart part names no theme of its own — the loader that knew
    /// which package this came from substitutes the face, exactly as it does
    /// for [`Chart::theme_accent_colors`] (issue #668).
    pub text_font_family: Option<String>,
    /// Which Office application and surface this chart came from, used for
    /// host-specific chart chrome (issues #823 and #1315).
    pub host: ChartHost,
    /// Run properties `c:chartSpace/c:txPr` declares, which govern every string
    /// the chart draws unless a more specific `c:txPr` overrides them.
    pub text_style: ChartTextStyle,
    /// What `c:title` declares for the chart-area title alone: its
    /// `c:tx/c:rich` run and paragraph properties merged over its own
    /// `c:txPr`, the rich text winning where both speak (issue #1424).
    ///
    /// Office writes the title's size, weight and colour here rather than on
    /// the chart space, so a title reading its size off `text_style` gets the
    /// wrong one — `tests/fixtures/xlsx/any_sheets.xlsx` states a bare
    /// `<a:defRPr/>` for the chart space and `sz="1400" b="0"` over a #595959
    /// fill for the title (issue #1215).
    pub title_text_style: ChartTextStyle,
    /// What `c:legend/c:txPr` declares for every legend entry.
    ///
    /// The same fixture gives its legend a 9pt regular #595959 run while its
    /// chart space states none of those properties, so the legend cannot be
    /// represented by [`Chart::text_style`] alone (issue #1236).
    pub legend_text_style: ChartTextStyle,
    /// The category axis typeface from `c:catAx/c:txPr`; `None` inherits
    /// [`Chart::text_font_family`]. The package loader resolves theme tokens.
    pub category_axis_text_font_family: Option<String>,
    /// The value axis typeface from `c:valAx/c:txPr`, with the same inheritance.
    pub value_axis_text_font_family: Option<String>,
    /// What `c:catAx/c:txPr` declares for the category labels alone.
    pub category_axis_text_style: ChartTextStyle,
    /// What `c:valAx/c:txPr` declares for the value tick labels alone.
    pub value_axis_text_style: ChartTextStyle,
    /// `<c:catAx><c:numFmt formatCode>` formats numeric category labels.
    /// Empty formatted labels retain their category slot and axis band.
    pub category_axis_number_format: Option<String>,
    /// A `<c:dateAx>` category axis laid out on its time scale: `categories`
    /// are then one slot per base time unit from the axis' first date to its
    /// last, and the series values sit in their dates' slots. `None` for every
    /// other category axis.
    pub date_axis: Option<ChartDateAxis>,
    /// `<c:valAx><c:numFmt formatCode>` — how the value axis prints its tick
    /// labels. Outranks a series' cache format for the axis (issue #865).
    pub value_axis_number_format: Option<String>,
    /// The second value axis of a combo plot area, when a chart family plots
    /// against it (issue #1374). See [`ChartSecondaryValueAxis`].
    ///
    /// `None` for every single-axis chart, and for a plot area whose second
    /// `<c:valAx>` no family references: an axis nothing is read against is
    /// not drawn.
    pub secondary_value_axis: Option<ChartSecondaryValueAxis>,
    /// How the axis titles are set, and the axes beyond the category and
    /// value pair. See [`ChartAxisDetails`].
    pub axis_details: ChartAxisDetails,
    /// `<c:autoTitleDeleted val="1"/>` — the chart declines the automatic
    /// title Office would otherwise supply: its single series' name, or the
    /// placeholder printed when nothing names one (issues #883 and #1146).
    pub auto_title_deleted: bool,
    /// Whether `<c:title>` is present but names no text of its own — it
    /// carries no `<c:tx>`.
    ///
    /// The application then supplies the string: a lone named series lends its
    /// name, and any other chart gets the placeholder Office writes into a new
    /// chart. A part carrying no `<c:title>` at all, or one whose title names
    /// its own text, leaves this false (issue #1146).
    pub has_automatic_title: bool,
    /// Where `c:title/c:layout/c:manualLayout` anchors the title box inside
    /// the full chart area. The Presentation renderer consumes this; other
    /// hosts currently keep their automatic centred title band. `None` keeps
    /// that automatic placement everywhere (issue #1423). See
    /// [`ChartTitleLayout`].
    pub title_layout: Option<ChartTitleLayout>,
    /// Where `c:plotArea/c:layout/c:manualLayout` puts the inner plot
    /// rectangle inside the chart area. `None` for the automatic layout, which
    /// is every chart that states nothing and every layout this does not model
    /// (issue #1182). See [`ChartPlotAreaLayout`].
    pub plot_area_layout: Option<ChartPlotAreaLayout>,
    /// The shapes the drawing part behind `<c:userShapes>` lays over the
    /// chart, in the order that part states them (issue #1186).
    ///
    /// Empty for a chart naming no such part — which the chart XML alone
    /// cannot settle, since the relationship it names is resolved by whichever
    /// package holds it, exactly as [`Chart::theme_accent_colors`] is.
    pub user_shapes: Vec<ChartUserShape>,
    /// What an Office 2016 chartEx layout draws that no classic family can:
    /// a box-and-whisker plot's boxes, a treemap, a sunburst or a region map.
    /// `None` for every classic chart.
    pub ex_plot: Option<ChartExPlot>,
    /// `<c:plotArea><c:dTable>`: the grid of values Excel prints under the
    /// plot in place of the category labels. `None` when the chart has none.
    pub data_table: Option<ChartDataTable>,
    /// The run properties of the category and value axis titles: their
    /// `c:tx/c:rich` over their `c:txPr`.
    pub axis_title_styles: ChartAxisTitleStyles,
    /// `c:catAx/c:txPr/a:bodyPr@rot` (or `c:dateAx`'s), in degrees, when it
    /// states a turn Excel draws: `-90` reads the labels bottom to top.
    /// `None` for the automatic placement, which is also what Office's
    /// `-60000000` sentinel asks for.
    pub category_axis_label_rotation_deg: Option<f64>,
    /// `<c:varyColors val="1"/>` on the classic bar or column family of a
    /// chart plotting one series: Excel colours each point with the next
    /// accent and lists the categories, not the series, in the legend.
    pub vary_colors: bool,
    /// For a PivotChart (`<c:pivotSource>`) plotting no series, the title
    /// Excel prints over its placeholder: the chart frame's name, which only
    /// the loader of the drawing knows (empty until it fills it in). `None`
    /// for every other chart.
    pub pivot_placeholder_title: Option<String>,
    /// `<c:ofPieChart>`: a pie whose smaller points are pulled out into a
    /// second pie or a stacked bar beside it. `None` for every other chart;
    /// a chart carrying one has [`ChartType::Pie`] as its type.
    pub of_pie: Option<ChartOfPie>,
}

/// The second plot of a pie-of-pie or bar-of-pie chart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartOfPieKind {
    /// `<c:ofPieType val="pie"/>`, the schema default.
    Pie,
    /// `<c:ofPieType val="bar"/>`.
    Bar,
}

/// How `<c:splitType>` picks the points that leave the first pie.
#[derive(Debug, Clone, PartialEq)]
pub enum ChartOfPieSplit {
    /// `auto`, and a chart stating no split: Excel moves the last third of
    /// the points, rounded up (4 points move 2, 6 move 2, 9 move 3, 12 move 4
    /// on Windows Excel exports).
    Auto,
    /// `pos`: the last `n` points.
    Position(usize),
    /// `val`: every point whose value is below this one.
    Value(f64),
    /// `percent`: every point below this share of the total, in percent.
    Percent(f64),
    /// `cust`: the points `<c:custSplit>` lists by index.
    Custom(Vec<usize>),
}

/// `<c:ofPieChart>`'s own settings (ECMA-376 §21.2.2.126).
#[derive(Debug, Clone, PartialEq)]
pub struct ChartOfPie {
    pub kind: ChartOfPieKind,
    pub split: ChartOfPieSplit,
    /// `<c:gapWidth>`, in percent. Windows Excel spaces the second plot from
    /// the first by this share of the first pie's radius (half of it for a
    /// bar), and reads a chart stating none as 100, not the schema's 150.
    pub gap_width_percent: f64,
    /// `<c:secondPieSize>`, in percent of the first pie: the second pie's
    /// diameter, or the bar's height. 75 when absent.
    pub second_size_percent: f64,
    /// `<c:serLines>`: the two lines joining the "Other" slice to the second
    /// plot.
    pub series_lines: bool,
}

impl ChartOfPie {
    /// Which points the second plot draws, one flag per value. A chart whose
    /// split would leave the first pie with no "Other" share keeps every
    /// point there.
    pub fn second_plot_points(&self, values: &[f64]) -> Vec<bool> {
        let count: usize = values.len();
        let present = |value: f64| value.is_finite() && value > 0.0;
        let last = |n: usize| -> Vec<bool> {
            let n: usize = n.min(count);
            (0..count).map(|index| index >= count - n).collect()
        };
        match &self.split {
            ChartOfPieSplit::Auto => last(count.div_ceil(3)),
            ChartOfPieSplit::Position(n) => last(*n),
            ChartOfPieSplit::Value(limit) => values
                .iter()
                .map(|value| present(*value) && *value < *limit)
                .collect(),
            ChartOfPieSplit::Percent(limit) => {
                let total: f64 = values.iter().copied().filter(|value| present(*value)).sum();
                values
                    .iter()
                    .map(|value| present(*value) && total > 0.0 && value / total * 100.0 < *limit)
                    .collect()
            }
            ChartOfPieSplit::Custom(points) => {
                (0..count).map(|index| points.contains(&index)).collect()
            }
        }
    }
}

/// How an axis title's text is set, from its `c:tx/c:rich/a:bodyPr`
/// (`rot` in 60,000ths of a degree, and `vert`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum ChartTitleTurn {
    /// Nothing stated: a vertical axis' title reads upwards, a horizontal
    /// one's lies flat.
    #[default]
    Automatic,
    /// `rot="0"`: flat, whichever axis it names.
    Flat,
    /// Turned by this many degrees, clockwise (`rot="-5400000"` is -90:
    /// reading upwards).
    Turned(f64),
    /// `vert="wordArtVert"`: upright letters stacked one under another.
    Stacked,
}

/// What a `<c:bubbleChart>` says about the size of its bubbles.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChartBubbles {
    /// `<c:bubbleScale>`, in percent of the automatic size; 100 when absent.
    pub scale_percent: Option<f64>,
    /// `<c:sizeRepresents val="w"/>`: a size is a bubble's width, not its
    /// area.
    pub by_width: bool,
    /// `<c:showNegBubbles val="1"/>`: a negative size draws a bubble too.
    pub show_negative: bool,
}

/// One axis of a [`ChartXyGroup`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartXyAxis {
    /// `<c:delete val="1"/>`: the axis draws nothing, but still scales.
    pub deleted: bool,
    /// `<c:scaling><c:min>`.
    pub min: Option<f64>,
    /// `<c:scaling><c:max>`.
    pub max: Option<f64>,
    /// `<c:majorUnit>`.
    pub major_unit: Option<f64>,
    /// `<c:numFmt formatCode>`, when it is not `General`.
    pub number_format: Option<String>,
    /// The axis title's text, run properties and turn.
    pub title: Option<String>,
    pub title_style: ChartTextStyle,
    /// `<c:tickLblPos val="high"/>`: the labels print at the far end of the
    /// crossing axis (right of the plot for a vertical axis, above it for a
    /// horizontal one) rather than beside the axis line.
    pub labels_high: bool,
    /// `<c:majorGridlines>`: `None` when absent.
    pub gridline: Option<ChartLine>,
    /// The tick labels' run properties.
    pub text_style: ChartTextStyle,
}

/// A scatter family plotted against a value-axis pair of its own beside a
/// category family (an area or line chart over categories, with a scatter
/// on its own X and Y axes laid over it). Excel draws the scatter's axes,
/// labels and gridlines, while the category family keeps its own scale.
#[derive(Debug, Clone, Default)]
pub struct ChartXyGroup {
    /// How many of the chart's other series come before these in the file.
    pub at: usize,
    /// The scatter family's series, each with its own `x_values`.
    pub series: Vec<ChartSeries>,
    /// The horizontal (X) value axis.
    pub x_axis: ChartXyAxis,
    /// The vertical (Y) value axis.
    pub y_axis: ChartXyAxis,
}

/// `<c:crosses>` or `<c:crossesAt>` of an axis: where along the other axis it
/// stands.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ChartAxisCrossing {
    /// `autoZero`, or nothing stated: at zero, or the end nearest to it.
    #[default]
    Automatic,
    /// At the other axis' least value.
    Minimum,
    /// At its greatest. The axis' labels then print on the outer side.
    Maximum,
    /// At this value, or beside the category of this number.
    At(f64),
}

/// The Latin typefaces a chart's parts state for themselves, where they state
/// one. The axes' own are [`Chart::category_axis_text_font_family`] and its
/// siblings.
#[derive(Debug, Clone, Default)]
pub struct ChartTypefaces {
    pub title: Option<String>,
    pub category_title: Option<String>,
    pub value_title: Option<String>,
    pub secondary_value_title: Option<String>,
    pub legend: Option<String>,
    pub data_table: Option<String>,
}

/// How a chart's axes run and where they cross.
#[derive(Debug, Clone, Default)]
pub struct ChartAxisPose {
    /// Where the category (or X) axis stands along the value axis.
    pub category_crossing: ChartAxisCrossing,
    /// Where the value axis stands along the category (or X) axis.
    pub value_crossing: ChartAxisCrossing,
    /// `<c:orientation val="maxMin"/>` of each axis.
    pub category_reversed: bool,
    pub value_reversed: bool,
    pub secondary_value_reversed: bool,
    /// `<c:tickLblPos val="high"/>`: the labels print beyond the far edge.
    pub category_labels_high: bool,
    pub value_labels_high: bool,
    /// `<c:minorGridlines>`; `None` when absent.
    pub category_minor_gridline: Option<ChartLine>,
    pub value_minor_gridline: Option<ChartLine>,
    pub category_minor_tick_mark: Option<AxisTickMark>,
    pub value_minor_tick_mark: Option<AxisTickMark>,
    /// `<c:minorUnit>`; a fifth of the major unit when absent.
    pub category_minor_unit: Option<f64>,
    pub value_minor_unit: Option<f64>,
}

/// What the second value axis states of its labels, ticks and gridlines, for a
/// chart on which it stands in for a deleted first one.
#[derive(Debug, Clone, Default)]
pub struct ChartValueAxisMarks {
    pub labels_high: bool,
    pub labels_at_edge: bool,
    pub gridline: Option<ChartLine>,
    pub minor_gridline: Option<ChartLine>,
    pub minor_tick_mark: Option<AxisTickMark>,
    pub minor_unit: Option<f64>,
}

/// The names a chart's data goes by.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartNames {
    pub categories: Vec<String>,
    pub series: Vec<Option<String>>,
}

/// [`Chart::axis_details`].
#[derive(Debug, Clone, Default)]
pub struct ChartAxisDetails {
    /// How the axes run and where they cross.
    pub pose: ChartAxisPose,
    /// The parts' own typefaces.
    pub typefaces: ChartTypefaces,
    /// How the value axis' title is set.
    pub value_title_turn: ChartTitleTurn,
    /// How the category axis' title is set.
    pub category_title_turn: ChartTitleTurn,
    /// A 3-D chart's depth axis (`c:serAx`) title, when the axis is drawn.
    pub series_axis_title: Option<String>,
    /// That title's run properties.
    pub series_axis_title_style: ChartTextStyle,
    /// How that title is set.
    pub series_axis_title_turn: ChartTitleTurn,
    /// A scatter family on its own value-axis pair beside the category
    /// family the chart is drawn as (issue #2680).
    pub xy_group: Option<ChartXyGroup>,
    /// `<c:catAx><c:axPos val="t"/>`: the category labels print above the
    /// plot.
    pub category_axis_on_top: bool,
    /// `<c:valAx><c:crossBetween val="midCat"/>`: a line or area plot puts
    /// its points on the category tick marks, the first and last on the
    /// plot's edges, rather than in the middle of each category's band.
    pub category_points_on_ticks: bool,
    /// `<c:valAx><c:tickLblPos val="none"/>`: the value axis is drawn but
    /// prints no tick labels.
    pub value_labels_hidden: bool,
    /// The same of the second value axis.
    pub secondary_value_labels_hidden: bool,
    /// Print every name whole, also where Office cuts or drops it for want of
    /// room (`ConvertOptions::print_full_chart_text`, and for a slide
    /// `include_hidden_objects`).
    pub whole_names: bool,
    /// `<c:catAx><c:tickLblPos val="none"/>`: the category axis is drawn but
    /// prints no labels.
    pub category_labels_hidden: bool,
    /// Set for a chart on a worksheet laid out as Excel on Windows prints it
    /// (`Layout::Windows`), and for one on a slide, which PowerPoint lays out
    /// by the same rules: the renderer takes that Excel's automatic layout in
    /// place of the Mac calibration.
    pub windows_worksheet: bool,
    /// The size in points a chart in the flow of a Word file is drawn at;
    /// `None` for the renderer's own size.
    pub flow_size: Option<(f64, f64)>,
    /// Set for a chart on a slide.
    pub on_slide: bool,
    /// The size of the labels an extended chart draws itself, where its chart
    /// style states one, in points.
    pub ex_label_pt: Option<f64>,
    /// The width of the line its style puts between their pieces.
    pub ex_line_pt: Option<f64>,
    /// Whether a radar's series are filled.
    pub radar_filled: bool,
    /// The text states no `kern`, so PowerPoint sets it without kerning.
    pub unkerned: bool,
    /// The levels round the categories of a multi-level category axis, inside
    /// out: each group's first category and its name.
    pub category_levels: Vec<Vec<(usize, String)>>,
    /// What Excel takes a boolean chart element for that the file leaves out:
    /// the schema's default, true, unless a version before Excel 2010 wrote
    /// the workbook, which left such elements out for false.
    pub absent_is_true: bool,
    /// The view of a pie drawn as a disc in perspective (`<c:pie3DChart>`).
    pub pie_view: Option<ChartPieView>,
    /// How a 3-D bar, line or area chart is seen.
    pub view_3d: Option<ChartView3d>,
    /// `<c:style>`: which of Office's 48 chart styles colours the chart.
    pub chart_style: Option<i64>,
    /// The lines and bars that groups of series draw between their points.
    pub joins: Vec<ChartJoins>,
    /// Each `<c:barChart>` of a chart with several.
    pub bar_groups: Vec<ChartBarGroup>,
    /// `<c:serLines>` of a stacked bar family: lines joining each series'
    /// ends from bar to bar.
    pub stack_lines: Option<ChartLine>,
    /// The lines come from a `<c:stockChart>`.
    pub stock: bool,
    /// `<c:roundedCorners>`.
    pub rounded_corners: Option<bool>,
    /// `<c:title><c:overlay val="1"/>`: the chart title prints over the plot,
    /// which reserves nothing for it.
    pub title_overlay: bool,
    /// Byte offsets into the chart title at which a new paragraph starts.
    pub title_paragraph_starts: Vec<usize>,
    /// The title's runs, where they look different from one another.
    pub title_runs: Vec<ChartRichRun>,
    /// `<c:catAx><c:tickLblPos val="low"/>` (or `high`): the category labels
    /// keep to the plot's edge instead of following an axis that crosses
    /// inside the plot.
    pub category_labels_at_edge: bool,
    /// The same for the value axis' labels.
    pub value_labels_at_edge: bool,
    /// `<c:legend><c:layout>` stating the legend's place on the chart area,
    /// `(x, y)` as fractions of it.
    pub legend_origin: Option<(f64, f64)>,
    /// The categories and series names as the file writes them, where the
    /// category axis or the legend prints them in capitals. Data labels, and
    /// a legend that names points, print these.
    pub names_as_written: Option<Box<ChartNames>>,
    /// How a bubble chart sizes its bubbles.
    pub bubbles: ChartBubbles,
    /// The width and height that layout states, as fractions of the chart.
    pub legend_size: Option<(f64, f64)>,
    /// `<c:legend><c:overlay val="1"/>`: the legend takes nothing off the plot.
    pub legend_overlay: bool,
    /// `<c:tickLblSkip>`: the category axis labels every n-th category.
    pub category_label_skip: Option<usize>,
    /// `<c:lblOffset>`: how far the category labels stand from their axis, in
    /// percent of the usual distance.
    pub category_label_offset: Option<f64>,
    /// `<c:majorGridlines>` of the category (or X) axis, which run across it;
    /// `None` when the element is absent.
    pub category_gridline: Option<ChartLine>,
    /// `<c:majorGridlines>` of the value axis; `None` when absent.
    pub value_gridline: Option<ChartLine>,
    /// A scatter or bubble chart's X axis bounds and major unit.
    pub x_axis_min: Option<f64>,
    pub x_axis_max: Option<f64>,
    pub x_axis_major_unit: Option<f64>,
    /// The secondary value axis' `<c:title>`, its run properties and turn.
    pub secondary_value_title: Option<String>,
    /// The category axis' title whatever its turn, empty when the file states
    /// an empty one: Excel on Windows still keeps its band.
    pub stated_category_title: Option<String>,
    /// The primary value axis' title, as [`Self::stated_category_title`].
    pub stated_value_title: Option<String>,
    pub secondary_value_title_style: ChartTextStyle,
    /// `<c:dispUnits>` of the value axes: the unit their numbers are printed
    /// in.
    pub value_unit: Option<ChartDisplayUnit>,
    /// The same of a scatter or bubble chart's X axis.
    pub x_axis_unit: Option<ChartDisplayUnit>,
    pub secondary_value_unit: Option<ChartDisplayUnit>,
    pub secondary_value_title_turn: ChartTitleTurn,
    /// The title in the second value axis' place prints without that axis:
    /// PowerPoint keeps the title of one that is deleted.
    pub secondary_value_title_alone: bool,
    pub secondary_value_marks: ChartValueAxisMarks,
    /// `<c:plotArea><c:spPr>`: the plot rectangle's own fill and outline.
    pub plot_area_fill: ChartAreaFill,
    pub plot_area_outline: ChartAreaOutline,
}

/// `<c:dispUnits>`: an axis whose numbers are printed as so many of a unit.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartDisplayUnit {
    /// What a printed number stands for one of; more than zero.
    pub size: f64,
    /// The label beside the axis (`<c:dispUnitsLbl>`), where it has one.
    pub label: Option<String>,
    pub label_style: ChartTextStyle,
    pub label_typeface: Option<String>,
    pub label_turn: ChartTitleTurn,
}

/// What a group of lines or areas draws between its points in each category.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartJoins {
    /// The group's places in [`Chart::series`].
    pub series: std::ops::Range<usize>,
    /// `<c:hiLowLines>`: a line from the highest point to the lowest.
    pub high_low_lines: Option<ChartLine>,
    /// `<c:dropLines>`: a line from the highest point to the category axis.
    pub drop_lines: Option<ChartLine>,
    /// `<c:upDownBars>` between the first and the last line.
    pub up_down_bars: Option<ChartUpDownBars>,
}

/// `<c:upDownBars>`: a bar per category from the first line's point to the
/// last one's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartUpDownBars {
    /// `<c:gapWidth>`, as of columns.
    pub gap_width_percent: f64,
    /// The look of the bars whose last point is the higher one, and of those
    /// whose first is.
    pub up: ChartBoxLook,
    pub down: ChartBoxLook,
}

/// The fill and outline a `<c:spPr>` states.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChartBoxLook {
    pub fill: ChartAreaFill,
    pub outline: ChartLine,
}

/// How a 3-D bar, line or area chart is seen (`<c:view3D>`) and what stands
/// in its depth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartView3d {
    /// `<c:rotX>`: how far the viewer looks down, in degrees.
    pub elevation_deg: f64,
    /// `<c:rotY>`: how far the chart is turned to its left, in degrees.
    pub turn_deg: f64,
    /// `<c:perspective>`, twice the field of view in degrees; `None` where
    /// `<c:rAngAx>` keeps the axes at right angles.
    pub perspective: Option<f64>,
    /// `<c:hPercent>`: the height as a share of the width.
    pub height_percent: Option<f64>,
    /// `<c:depthPercent>` and `<c:gapDepth>`.
    pub depth_percent: f64,
    pub gap_depth_percent: f64,
    /// `<c:grouping val="standard"/>`: the series stand behind one another.
    pub in_depth: bool,
    /// Whether the depth axis (`<c:serAx>`) names the series.
    pub series_axis: bool,
    pub shape: ChartBarShape,
}

/// The solid a 3-D bar is drawn as (`<c:shape>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChartBarShape {
    #[default]
    Box,
    Cylinder,
    Cone,
    Pyramid,
}

/// How a `<c:pie3DChart>` is seen (`<c:view3D>`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartPieView {
    /// `<c:rotX>`: how far the viewer looks down on the disc, in degrees.
    pub elevation_deg: f64,
    /// `<c:rotY>`: how far the disc is turned clockwise, in degrees.
    pub turn_deg: f64,
    /// `<c:perspective>`: twice the angle the view opens by, in degrees.
    pub perspective: f64,
}

/// [`Chart::axis_title_styles`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChartAxisTitleStyles {
    pub category: ChartTextStyle,
    pub value: ChartTextStyle,
}

/// What a chart's `<c:dTable>` switches on (ECMA-376 §21.2.2.54), `None` for
/// an element left out.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChartDataTable {
    /// `<c:showHorzBorder>`: rules between the rows.
    pub horizontal_borders: Option<bool>,
    /// `<c:showVertBorder>`: rules between the columns.
    pub vertical_borders: Option<bool>,
    /// `<c:showOutline>`: the table's outer border.
    pub outline: Option<bool>,
    /// `<c:showKeys>`: each row's legend key before the series name.
    pub keys: Option<bool>,
    /// `<c:spPr><a:ln>`: how its rules are drawn.
    pub line: ChartLine,
    /// `<c:txPr>`: its text's run properties.
    pub text_style: ChartTextStyle,
}

/// The plot of a chartEx layout the classic families cannot draw.
#[derive(Debug, Clone, PartialEq)]
pub enum ChartExPlot {
    /// Marks laid over a column chart's axis plot, in its data coordinates:
    /// `x` counts category bands from the plot's left edge (band `i` spans
    /// `i..i+1`), `y` is a value on the value axis. A box-and-whisker chart
    /// is its boxes, whiskers, means and outliers over an otherwise empty
    /// column chart that supplies the axes, gridlines and labels.
    AxisMarks(Vec<ChartMark>),
    /// A chart a classic family draws whole (a waterfall, funnel, histogram
    /// or pareto), but laid out as a chartEx.
    Classic(ChartExClassic),
    /// Nested rectangles, each a node's share of its parent's.
    Treemap(Vec<ChartTreeNode>),
    /// Concentric rings, each a node's share of its parent's sweep.
    Sunburst(Vec<ChartTreeNode>),
    /// A filled map: the regions Excel cached with the chart, shaded on a
    /// colour scale, with that scale as legend and the map credits.
    RegionMap(ChartRegionMap),
}

/// What [`ChartExPlot::Classic`] needs besides the classic chart.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartExClassic {
    /// Where each column of a waterfall starts and ends, by category; `None`
    /// for a category without one. Empty for the other charts.
    pub running: Vec<Option<(f64, f64)>>,
    /// Whether lines join a waterfall's columns.
    pub connectors: bool,
    /// Whether the labels of columns stand inside them.
    pub labels_inside: bool,
    /// Whether the columns are filled with something else than one colour.
    pub shaded: bool,
}

/// One shape of [`ChartExPlot::AxisMarks`].
#[derive(Debug, Clone, PartialEq)]
pub struct ChartMark {
    pub shape: ChartMarkShape,
    /// The shape's fill; for text, its colour. `None` leaves it unfilled.
    pub fill: Option<ChartColorRef>,
    /// The outline (or line) colour; `None` draws none.
    pub stroke: Option<ChartColorRef>,
    /// The outline's width in points.
    pub stroke_width_pt: f64,
}

/// A colour a chartEx mark names: a theme accent by index (cycled) at a
/// luminance modulation (`1.0` is the accent itself, `0.75` Excel's darker
/// outline shade), or a stated colour.
#[derive(Debug, Clone, PartialEq)]
pub enum ChartColorRef {
    Accent { index: usize, lum_mod: f64 },
    Rgb(Color),
}

/// Geometry of a [`ChartMark`], in the plot's data coordinates.
#[derive(Debug, Clone, PartialEq)]
pub enum ChartMarkShape {
    Rect {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    },
    Line {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    },
    /// An `x` marker `size_pt` across, centred on the point.
    Cross {
        x: f64,
        y: f64,
        size_pt: f64,
    },
    /// A round marker `size_pt` across, centred on the point.
    Circle {
        x: f64,
        y: f64,
        size_pt: f64,
    },
    /// Text whose left edge is `dx_pt` points right of `x`, vertically
    /// centred on `y`.
    Label {
        x: f64,
        y: f64,
        dx_pt: f64,
        text: String,
    },
}

/// One node of a treemap or sunburst: a category at one level.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartTreeNode {
    /// The category name at this level.
    pub name: String,
    /// What the node's data label prints; empty when it prints none.
    pub label: String,
    /// The node's size: its own value for a leaf, its children's sum
    /// otherwise.
    pub value: f64,
    /// The accent the node's top-level branch takes.
    pub color_index: usize,
    /// Whether a treemap prints the label in a band across the top.
    pub banner: bool,
    pub children: Vec<ChartTreeNode>,
}

/// A filled map: the regions Excel cached with the chart, each shaded by its
/// value on a two-colour scale, with the scale as legend.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChartRegionMap {
    pub regions: Vec<ChartMapRegion>,
    /// The series name, printed above the colour scale.
    pub series_name: Option<String>,
    /// The colour scale's ends: the lowest and highest value, and how each
    /// prints.
    pub scale_min: Option<(f64, String)>,
    pub scale_max: Option<(f64, String)>,
    /// Whether the chart declares a legend (the colour scale).
    pub has_legend: bool,
    /// `cx:geography@attribution`, e.g. "Powered by Bing".
    pub attribution: Option<String>,
    /// The data providers the cached map data credits, printed after a
    /// copyright sign.
    pub copyrights: Vec<String>,
}

/// One region of a [`ChartRegionMap`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChartMapRegion {
    /// The region's outlines, each a ring of `(longitude, latitude)` degrees.
    pub rings: Vec<Vec<(f64, f64)>>,
    /// The region's value, if the data names it; unvalued regions are drawn
    /// as background.
    pub value: Option<f64>,
    /// The label Excel prints over a valued region where it fits.
    pub label: Option<String>,
}

/// The top-left title-box anchor stated by
/// `c:title/c:layout/c:manualLayout`, as fractions of the full chart area's
/// width and height.
///
/// PowerPoint writes `xMode="edge"` and `yMode="edge"` for an explicitly
/// positioned title. The Presentation renderer supports this edge-mode pair;
/// Spreadsheet renderers currently preserve their automatic title placement.
/// In native exports of the page-8 and page-11 charts from `GENERAL
/// SERVICES.pptx`, `chart_left + x * chart_width` and
/// `chart_top + y * chart_height` are the title box edges; the glyphs begin at
/// the box's standard text inset (issue #1423). Factor-mode values remain
/// automatic because they are offsets from the application's computed layout,
/// not chart-relative edges.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartTitleLayout {
    /// `c:x` — title-box left edge as a fraction of chart-area width.
    pub x: f64,
    /// `c:y` — title-box top edge as a fraction of chart-area height.
    pub y: f64,
}

/// The inner plot rectangle `c:plotArea/c:layout/c:manualLayout` states, as
/// fractions of the chart area's own width and height.
///
/// Measured against native Excel for Mac 16 exports of
/// `tests/fixtures/xlsx/issue_1181_fit_to_height.xlsx`, whose four charts each
/// carry one of these. Rewriting a single value of the `january income:` bar
/// chart's layout and re-exporting moves the plot exactly as this reads it:
/// `c:x` 0.30222 -> 0.1 slid the bars 48.58pt left across a 240.23pt printed
/// chart area (0.20222 x 240.23 = 48.58), and `c:w` 0.64139 -> 0.4 scaled every
/// bar by 0.6236, which is 0.4/0.64139 and not the 0.288 a right-edge reading
/// of `c:w` predicts. `c:y` and `c:h` behave the same way down the frame.
///
/// So `x`/`y` are the plot's top-left corner and `w`/`h` are its size, both as
/// fractions of the chart area — not offsets from the automatic layout, which
/// is what the `factor` modes mean and what the parser declines to read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartPlotAreaLayout {
    /// `c:x` — left edge, as a fraction of the chart area's width.
    pub x: f64,
    /// `c:y` — top edge, as a fraction of the chart area's height.
    pub y: f64,
    /// `c:w` — width, as a fraction of the chart area's width.
    pub width: f64,
    /// `c:h` — height, as a fraction of the chart area's height.
    pub height: f64,
}

/// A shape the drawing part behind `<c:userShapes>` places over a chart.
///
/// Charts carry their own drawing layer: `c:chartSpace/c:userShapes` names a
/// part full of `cdr:` anchors, each holding an ordinary DrawingML shape, and
/// Office draws them over the finished chart. The `CASH FLOW` caption printed
/// left of the cash-flow plot in `tests/fixtures/xlsx/issue_1181_fit_to_height.xlsx`
/// is one (issue #1186).
///
/// Both anchor kinds put the shape's corner at a fraction of the chart area,
/// and differ only in how they state its size — see [`ChartUserShapeExtent`].
/// The `<a:xfrm>` Office caches beside the anchor is not read: it records the
/// resolved rectangle from whenever the shape was last edited, and that
/// workbook's cache is 5.00pt wider than its anchor states — 96.93pt against
/// the 91.93pt of `0.11685 x 786.7`.
#[derive(Debug, Clone)]
pub struct ChartUserShape {
    /// `cdr:from` — the shape's top-left corner, as `(x, y)` fractions of the
    /// chart area's width and height.
    pub from: (f64, f64),
    /// How far the shape reaches from that corner.
    pub extent: ChartUserShapeExtent,
    /// The shape's text body, one entry per `<a:p>`.
    pub paragraphs: Vec<Paragraph>,
    /// `<a:bodyPr>`'s text insets in points, defaulting to the DrawingML pair
    /// (0.1in left and right, 0.05in top and bottom).
    pub text_insets: Insets,
    /// `<a:solidFill>` on the shape itself, if it states one.
    pub fill: Option<Color>,
    /// `<a:ln>` on the shape itself, if it states one.
    pub border: Option<BorderSide>,
    /// `<a:bodyPr wrap="none"/>` — the text runs on past the shape's own
    /// width instead of wrapping inside it, which is how Excel draws the
    /// reported caption.
    pub no_wrap: bool,
    /// `<a:bodyPr anchor="ctr"/>` on a shape that keeps its size.
    pub vertical_center: bool,
    /// The preset outline, turn and flips of a shape that is not a plain
    /// upright rectangle.
    pub outline: Option<ChartUserShapeOutline>,
    /// The picture of a `<cdr:pic>`, stretched over the anchor's box.
    pub picture: Option<ImageData>,
}

/// A user shape's `a:prstGeom` and the turn and flips of its `a:xfrm`.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartUserShapeOutline {
    pub preset: String,
    pub adjust: Vec<f64>,
    pub rotation_deg: f64,
    pub flip_h: bool,
    pub flip_v: bool,
}

/// How a chart drawing's anchor states the size of the shape it holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChartUserShapeExtent {
    /// `<cdr:relSizeAnchor>` states the opposite corner, as fractions of the
    /// chart area, so the shape scales with the chart.
    Corner { x: f64, y: f64 },
    /// `<cdr:absSizeAnchor>` states a size in EMU, held here in points, which
    /// stays put however the chart is resized.
    Size { width: f64, height: f64 },
}

/// Run properties a `c:txPr` declares for the strings it governs.
///
/// Every field is `Option` because "said nothing" and "said this" have to stay
/// distinguishable: a `c:catAx/c:txPr` that sets only `b` must still take its
/// size and character spacing from `c:chartSpace/c:txPr`, and an element that
/// declares no `c:txPr` at all must fall through to the renderer's default
/// (issues #669 and #1011).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChartTextStyle {
    /// `a:defRPr@sz`, in points — the attribute is in hundredths.
    pub size_pt: Option<f64>,
    /// `a:defRPr@b`.
    pub bold: Option<bool>,
    /// `a:defRPr@spc`, in hundredths of a point.
    ///
    /// Keeping DrawingML's integer unit avoids inflating every `Chart` by
    /// three nullable `f64` values; conversion belongs at the rendering edge.
    pub letter_spacing_hundredths: Option<i32>,
    /// `a:defRPr/a:solidFill` — the colour the runs are set in (issue #916).
    pub color: Option<Color>,
    /// Opacity from the `<a:alpha>` inside that colour: 0.0 is transparent and
    /// 1.0 is opaque. `None` paints [`Self::color`] opaque.
    ///
    /// DrawingML writes it as a child of the colour element, so it travels
    /// with [`Self::color`] through inheritance instead of resolving on its
    /// own (issue #1677).
    pub alpha: Option<f64>,
    /// `a:bodyPr@vertOverflow="ellipsis"`. This body property is kept beside
    /// the run properties because every chart text scope already owns one
    /// `ChartTextStyle` (issue #1012).
    pub ellipsis_overflow: bool,
    /// `a:defRPr@cap`: whether it is `all`. The parser puts the strings a
    /// part prints in capitals itself, save those two parts share: see
    /// [`ChartAxisDetails::names_as_written`].
    pub all_caps: Option<bool>,
    /// `a:defRPr@i`.
    pub italic: Option<bool>,
    /// `a:defRPr@kern`: the least size, in points, whose letters are kerned.
    /// Zero kerns none.
    pub kerned_from_pt: Option<f64>,
}

/// A run of a chart string whose runs look different.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartRichRun {
    /// The run's text, where a line feed starts a line.
    pub content: DataLabelRun,
    /// What the file says a field last printed.
    pub cached: String,
    /// What the run, or else its paragraph, states.
    pub style: ChartTextStyle,
    pub typeface: Option<String>,
    pub underline: bool,
}

impl ChartTextStyle {
    /// This style's size where `override_style` states none.
    ///
    /// Office resolves a chart string against the most specific `c:txPr` that
    /// mentions the attribute, so an axis setting only `b` keeps the chart
    /// space's size rather than dropping to a default.
    pub fn resolved_size_pt(self, override_style: Self) -> Option<f64> {
        override_style.size_pt.or(self.size_pt)
    }

    /// This style's weight where `override_style` states none.
    pub fn resolved_bold(self, override_style: Self) -> Option<bool> {
        override_style.bold.or(self.bold)
    }

    /// This style's character spacing where `override_style` states none.
    pub fn resolved_letter_spacing(self, override_style: Self) -> Option<f64> {
        override_style
            .letter_spacing_hundredths
            .or(self.letter_spacing_hundredths)
            .map(|hundredths| hundredths as f64 / 100.0)
    }

    /// This style's colour where `override_style` states none.
    ///
    /// Half of [`Self::resolved_fill`], and not the value to paint with: a
    /// caller that drops the opacity beside it prints a translucent chart
    /// string fully opaque (issue #1677).
    pub fn resolved_color(self, override_style: Self) -> Option<Color> {
        self.resolved_fill(override_style).0
    }

    /// The colour and opacity that win, resolved as one unit.
    ///
    /// `<a:alpha>` is a child of the colour element rather than a sibling
    /// property, so the two cannot be inherited independently: an axis that
    /// restates an opaque colour over a translucent chart-space default must
    /// print opaque rather than keep the default's opacity (issue #1677).
    pub fn resolved_fill(self, override_style: Self) -> (Option<Color>, Option<f64>) {
        if override_style.color.is_some() {
            (override_style.color, override_style.alpha)
        } else {
            (self.color, self.alpha)
        }
    }

    /// This style with every property `override_style` states replacing it.
    ///
    /// The chart title's formatting arrives on two elements at once — the
    /// `<c:tx><c:rich>` runs that carry the string and the `<c:txPr>` that
    /// carries the defaults for the empty run after it — and the model holds
    /// one style per scope, so the more specific element is merged in as it is
    /// read rather than at the rendering edge (issue #1424).
    pub fn overridden_by(self, override_style: Self) -> Self {
        let (color, alpha) = self.resolved_fill(override_style);
        Self {
            size_pt: self.resolved_size_pt(override_style),
            bold: self.resolved_bold(override_style),
            letter_spacing_hundredths: override_style
                .letter_spacing_hundredths
                .or(self.letter_spacing_hundredths),
            color,
            alpha,
            ellipsis_overflow: self.ellipsis_overflow || override_style.ellipsis_overflow,
            all_caps: override_style.all_caps.or(self.all_caps),
            italic: override_style.italic.or(self.italic),
            kerned_from_pt: override_style.kerned_from_pt.or(self.kerned_from_pt),
        }
    }
}

impl Chart {
    /// The category axis face, falling back to the chart's default face.
    pub fn category_axis_font_family(&self) -> Option<&str> {
        self.category_axis_text_font_family
            .as_deref()
            .or(self.text_font_family.as_deref())
    }

    /// The value axis face, falling back to the chart's default face.
    pub fn value_axis_font_family(&self) -> Option<&str> {
        self.value_axis_text_font_family
            .as_deref()
            .or(self.text_font_family.as_deref())
    }

    /// Every string the chart draws, concatenated.
    ///
    /// The default and axis-specific fallback chains must cover each script
    /// that appears anywhere in the chart — a Korean category label needs
    /// the East Asian chain that a Latin
    /// family alone would not reach. Both the renderer, which emits the chain,
    /// and the font-context gate, which decides whether the search paths are
    /// scanned at all, have to sample the same strings (issue #668).
    pub fn text_sample(&self) -> String {
        self.title
            .iter()
            .chain(self.category_axis_title.iter())
            .chain(self.value_axis_title.iter())
            .chain(self.categories.iter())
            .chain(self.series.iter().filter_map(|series| series.name.as_ref()))
            .fold(String::new(), |mut sample, text| {
                sample.push_str(text);
                sample
            })
    }

    /// The family that plots `series` — the one it names, else the chart's own.
    ///
    /// Only a combo plot area names a family per series; see
    /// [`ChartSeries::plot_type`] (issue #1067).
    pub fn plot_type_of<'a>(&'a self, series: &'a ChartSeries) -> &'a ChartType {
        series.plot_type.as_ref().unwrap_or(&self.chart_type)
    }
}

/// How a bar chart's bars divide the band one category gets, from
/// `<c:barChart><c:gapWidth>` and `<c:barChart><c:overlap>`.
///
/// Both are measured in units of ONE bar's thickness rather than of the band,
/// so the two together decide how thick a bar is: a band holds the cluster its
/// series form plus a `gap_width_percent` gutter beside it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarBandLayout {
    /// `<c:gapWidth>` (`ST_GapAmount`, 0..=500) — the gutter between
    /// neighbouring category bands, as a percentage of one bar's thickness.
    /// 100 makes the gutter exactly as wide as a bar.
    pub gap_width_percent: f64,
    /// `<c:overlap>` (`ST_Overlap`, -100..=100) — how far each clustered
    /// series' bar slides over its predecessor, as a percentage of one bar's
    /// thickness. Negative values push them apart instead.
    pub overlap_percent: f64,
}

impl Default for BarBandLayout {
    /// The values Office draws when a chart declares neither element, which are
    /// also ECMA-376's attribute defaults.
    ///
    /// Measured, not recalled: `tests/fixtures/xlsx/chart_sheet.xlsx` omits both
    /// elements, and Excel 16.0 exports its two clustered series as touching
    /// 42.3pt bars on a 148.1pt band — 148.1/42.3 is 2 series + 150%, and
    /// touching bars are an overlap of 0.
    fn default() -> Self {
        Self {
            gap_width_percent: 150.0,
            overlap_percent: 0.0,
        }
    }
}

/// Which of a plot area's value axes a series is read against (issue #1374).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ChartValueAxisRole {
    /// The axis the first chart family of the plot area references, or the
    /// only one — every series of a single-axis chart.
    #[default]
    Primary,
    /// The other value axis, which the family that declared this series
    /// references through its own `<c:axId>` pair.
    Secondary,
}

/// Which edge of the plot a value axis is drawn along, from `<c:axPos>`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ValueAxisSide {
    /// `l` — down the plot's left edge, where Office puts a primary axis.
    Left,
    /// `r` — down the plot's right edge, where Office puts a secondary axis.
    /// The default because a secondary axis that names no side sits there.
    #[default]
    Right,
}

/// The second value axis a combo plot area declares, from the `<c:valAx>` a
/// chart family other than the first references by `<c:axId>` (issue #1374).
///
/// It carries the same scale, format and furniture settings the primary axis
/// keeps on [`Chart`] itself; a series reads against it when its
/// [`ChartSeries::value_axis`] is [`ChartValueAxisRole::Secondary`].
///
/// TODO(secondary axis title and gridlines): `<c:title>` and
/// `<c:majorGridlines>` on the secondary axis are read past; the plot's
/// gridlines remain the primary axis' own.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartSecondaryValueAxis {
    /// Which plot edge the axis runs along.
    pub side: ValueAxisSide,
    /// Whether `<c:delete>` switched the axis off. Its series still read
    /// against its scale; only the axis' own furniture goes.
    pub deleted: bool,
    /// `<c:numFmt formatCode>`, when it states one that is not `General`.
    pub number_format: Option<String>,
    /// `<c:majorUnit>` — the tick interval the part states.
    pub major_unit: Option<f64>,
    /// `<c:scaling><c:min>` — the value the axis starts at.
    pub min: Option<f64>,
    /// `<c:scaling><c:max>` — the value the axis ends at.
    pub max: Option<f64>,
    /// Where the axis puts its major tick marks, from `<c:majorTickMark>`.
    pub major_tick_mark: AxisTickMark,
    /// What `<c:spPr>` says about the axis' own line.
    pub line: ChartLine,
    /// The typeface `<c:txPr>` names; `None` inherits the chart's default.
    pub text_font_family: Option<String>,
    /// What `<c:txPr>` declares for the tick labels alone.
    pub text_style: ChartTextStyle,
}

/// Which side of an axis line its major tick marks project from, from
/// `<c:majorTickMark>` (`ST_TickMark`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AxisTickMark {
    /// `none` — the axis carries no major tick marks.
    None,
    /// `in` — the ticks reach into the plot area.
    Inside,
    /// `out` — the ticks reach away from the plot area.
    ///
    /// The default is what Office renders for an axis that never mentions tick
    /// marks, not the `cross` ECMA-376 gives the attribute: Excel 16.0 exports
    /// `tests/fixtures/xlsx/WithChart.xlsx` — written by Apache POI without a
    /// single `<c:majorTickMark>` — with outward ticks on both axes.
    #[default]
    Outside,
    /// `cross` — the ticks straddle the axis line, reaching both ways.
    Cross,
}

/// Where a data label sits relative to the point it belongs to, from
/// `<c:dLblPos>` (ECMA-376 §21.2.2.49).
///
/// The element is optional and its default depends on the plot: a `clustered`
/// bar puts labels just beyond the bar's end, a stacked one centres them on
/// the segment, since an outside label would land on the segment above.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DataLabelPosition {
    /// `ctr` — centred on the point.
    #[default]
    Center,
    /// `outEnd` — just beyond the end of the bar or segment.
    OutsideEnd,
    /// `inEnd` — inside it, against the end.
    InsideEnd,
    /// `inBase` — inside it, against the baseline.
    InsideBase,
    /// `l` — left of a line or scatter point.
    Left,
    /// `r` — right of a line or scatter point, where Excel puts a line
    /// chart's labels by default.
    Right,
    /// `t` — above a line or scatter point.
    Above,
    /// `b` — below a line or scatter point.
    Below,
}

/// What a chart's data labels print, from `<c:dLbls>`.
///
/// Office joins the enabled parts with `<c:separator>`, defaulting to `"; "`.
///
/// Not `Eq`: [`Self::text_style`] carries a size in points.
#[derive(Debug, Clone, PartialEq)]
pub struct DataLabels {
    /// `<c:showVal>` — the point's own value.
    pub show_value: bool,
    /// `<c:showCatName>` — the category it sits over.
    pub show_category: bool,
    /// `<c:showSerName>` — the series it belongs to.
    pub show_series: bool,
    /// `<c:showPercent>` — its share of the category total.
    pub show_percent: bool,
    /// `<c:separator>` between the enabled parts.
    pub separator: String,
    /// Whether `<c:separator>` was stated.
    pub separator_stated: bool,
    /// `<c:dLbls><c:numFmt formatCode>` — how the label prints its value.
    /// Outranks the series' cache format, which is the source cell's own
    /// (issue #865).
    pub number_format: Option<String>,
    /// `<c:dLbls><c:txPr>` — the run properties the labels are set in. Its
    /// size outranks the chart space's, and where it states none the chart
    /// space's stands (issue #970).
    pub text_style: ChartTextStyle,
    /// The Latin typeface that `<c:txPr>` states.
    pub typeface: Option<String>,
    /// `<c:dLblPos>`, or the default the plot's grouping implies when the
    /// part states none (issue #901).
    pub position: DataLabelPosition,
    /// Whether `<c:dLblPos>` was stated. A stated position outranks the
    /// grouping's default, so the two cannot be told apart by value alone —
    /// `ctr` is both a legal statement and the stacked default.
    pub position_stated: bool,
    /// Per-point `<c:dLbl>` overrides, in the order the part lists them.
    pub points: Vec<PointDataLabel>,
    /// `<c:spPr>` — the box the labels stand in, where it paints anything.
    pub frame: Option<DataLabelFrame>,
    /// `<c:showLeaderLines>` with `<c:leaderLines>` — the line that joins a
    /// moved label to its slice.
    pub leader_lines: Option<ChartSeriesOutline>,
    /// `<c15:showDataLabelsRange>` — the text of the point's cell in
    /// [`Self::range`].
    pub show_range: bool,
    /// `<c15:datalabelsRange>` — the texts of the cells the labels name, by
    /// point.
    pub range: Vec<Option<String>>,
}

/// The painted box of a data label.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DataLabelFrame {
    /// `<c15:spPr><a:prstGeom>`; a plain rectangle where none is stated.
    pub preset: Option<String>,
    pub adjust: Vec<f64>,
    pub fill: Option<Color>,
    pub outline: Option<ChartSeriesOutline>,
}

/// The formatting a `<c:dLbl>` states for itself. One that states any takes
/// none of the series' box.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DataLabelLook {
    pub frame: Option<DataLabelFrame>,
    pub text_style: ChartTextStyle,
    pub typeface: Option<String>,
}

/// One point's own `<c:dLbl>`: what it changes about the series' labels for
/// the point at `index`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PointDataLabel {
    /// `<c:idx>` — the point it applies to.
    pub index: usize,
    /// `<c:delete val="1"/>` — the point prints no label.
    pub deleted: bool,
    /// `<c:tx><c:rich>` — custom text that replaces the generated label.
    pub text: Option<Vec<DataLabelRun>>,
    /// The same text with the look of each run.
    pub runs: Vec<ChartRichRun>,
    /// The point's own `showVal`, `showCatName`, `showSerName`, and
    /// `showPercent`, where it states them.
    pub show_value: Option<bool>,
    pub show_category: Option<bool>,
    pub show_series: Option<bool>,
    pub show_percent: Option<bool>,
    /// The point's own `showDataLabelsRange`.
    pub show_range: Option<bool>,
    /// The format of the point's own cell, where it differs from the series'
    /// (`<c:pt formatCode>`).
    pub number_format: Option<String>,
    /// The point's own `<c:spPr>`, `<c:txPr>` and rich text formatting.
    pub look: Option<DataLabelLook>,
    /// `<c:dLblPos>`, where the point states one.
    pub position: Option<DataLabelPosition>,
    /// `<c:layout>` — how far the label was moved from its place, as
    /// fractions of the chart's width and height.
    pub offset: Option<(f64, f64)>,
    /// `<c:xMode val="edge">` and `<c:yMode>` — `offset` is the place of the
    /// label's box in the chart, not a move.
    pub offset_from_edge: (bool, bool),
    /// `<c15:layout>` — the label's stated size, as the same fractions.
    pub size: Option<(f64, f64)>,
}

/// A piece of a custom data label's text.
#[derive(Debug, Clone, PartialEq)]
pub enum DataLabelRun {
    /// Literal text.
    Text(String),
    /// An `<a:fld type>` field (`VALUE`, `SERIESNAME`, `CATEGORYNAME`,
    /// `PERCENTAGE`, ...), which prints the point's own value of it.
    Field(String),
}

impl Default for DataLabels {
    fn default() -> Self {
        Self {
            show_value: false,
            show_category: false,
            show_series: false,
            show_percent: false,
            number_format: None,
            separator: "; ".to_string(),
            separator_stated: false,
            typeface: None,
            text_style: ChartTextStyle::default(),
            position: DataLabelPosition::Center,
            position_stated: false,
            points: Vec::new(),
            frame: None,
            leader_lines: None,
            show_range: false,
            range: Vec::new(),
        }
    }
}

impl DataLabels {
    /// The label of its own the point at `index` has. The points are kept in
    /// order, one for each index.
    pub fn point(&self, index: usize) -> Option<&PointDataLabel> {
        (self.points)
            .binary_search_by_key(&index, |point| point.index)
            .ok()
            .map(|at| &self.points[at])
    }

    /// Whether anything at all is printed.
    pub fn is_empty(&self) -> bool {
        !(self.show_value
            || self.show_category
            || self.show_series
            || self.show_percent
            || (self.show_range && !self.range.is_empty()))
            && self.points.iter().all(|point| {
                point.deleted
                    || (point.text.is_none()
                        && !point.show_value.unwrap_or(false)
                        && !point.show_category.unwrap_or(false)
                        && !point.show_series.unwrap_or(false)
                        && !point.show_percent.unwrap_or(false)
                        && !(point.show_range.unwrap_or(false) && !self.range.is_empty()))
            })
    }
}

/// Where a chart's legend sits relative to its plot, from `<c:legendPos>`.
///
/// ECMA-376 gives `ST_LegendPos` a default of `r`, which is also where every
/// legend used to be drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LegendPosition {
    Bottom,
    Left,
    #[default]
    Right,
    Top,
    TopRight,
}

impl LegendPosition {
    /// Whether entries flow left to right rather than stacking downward.
    /// PowerPoint lays a legend out along the edge it sits on.
    pub fn is_horizontal(self) -> bool {
        matches!(self, LegendPosition::Bottom | LegendPosition::Top)
    }
}

/// How the series of one category are combined, from `<c:grouping>`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ChartGrouping {
    /// Each series gets its own mark side by side, and so the shape a chart
    /// without `<c:grouping>` takes: ECMA-376 defaults `CT_BarGrouping` to
    /// `clustered` and `CT_Grouping` to `standard`, which both mean unstacked.
    #[default]
    Clustered,
    /// A category's series stack into one bar whose length is their total.
    Stacked,
    /// As `Stacked`, with every stack normalised to 100%.
    PercentStacked,
}

/// The type of chart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChartType {
    Bar,
    Column,
    Line,
    Pie,
    /// A pie with a concentric hole; `Chart::hole_size_percent` carries the
    /// inner radius as a percentage of the outer (issue #679).
    Doughnut,
    Area,
    Scatter,
    Other(String),
}

/// The point symbol a series' `<c:marker><c:symbol>` names.
///
/// Only the values this renderer can actually draw are listed; `dash`, `dot`,
/// `plus`, `star` and `picture` have no shape here, so a series naming one is
/// left to the automatic cycle rather than drawn as some other symbol.
/// ECMA-376 §21.2.3.29 `ST_MarkerStyle` spells all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerSymbol {
    /// `none` — the series draws no point markers at all.
    Off,
    Circle,
    Diamond,
    Square,
    Triangle,
    /// `x` — a diagonal cross.
    Cross,
    /// `star` — a diagonal cross and an upright.
    Star,
    Plus,
    Dot,
    Dash,
}

/// A chart shape's fill declaration, independent of its colour and outline.
/// Keeping this separate from colour preserves the colour hints also used by
/// line and marker renderers: `<a:ln><a:noFill/>` is not a shape-fill request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChartFillMode {
    /// No shape fill was declared; inherit the series or automatic fill.
    #[default]
    Automatic,
    /// A top-level `<a:noFill/>` suppresses the shape's fill.
    Suppressed,
    /// The shape paints even if its parent series suppresses its fill.
    /// This includes solid fills and classic pie points with their own
    /// shape properties that restore automatic paint.
    Explicit,
}

/// Styling declared by a series marker, separate from the plotted line.
#[derive(Debug, Clone, Copy, Default)]
pub struct ChartMarkerStyle {
    /// Declared marker size in points (`c:size`, integer 2..72).
    pub size_pt: Option<f64>,
    /// A declared marker fill is separate from its outline; automatic fill
    /// inherits the series color.
    pub fill_mode: ChartFillMode,
    pub fill: Option<Color>,
    /// Solid-fill opacity from 0.0 to 1.0; absent means opaque.
    pub fill_alpha: Option<f64>,
    /// The marker's own outline; automatic retains the renderer's default.
    pub line: ChartLine,
}

/// DrawingML's geometry at the endpoint of an open stroke.
///
/// `a:ln/@cap` spells this, and omitting the attribute selects `Flat`, which is
/// why that is the default here. A native macOS PowerPoint export of a 3.5pt
/// straight connector traces as PDF `linecap="0,0,0"` both with `cap="flat"`
/// and with the attribute absent (issue #1682).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineCap {
    #[default]
    Flat,
    Round,
    Square,
}

/// Geometry declared by a chart series' own `c:spPr/a:ln`.
/// Missing properties remain absent; related chart-style inheritance is separate.
#[derive(Debug, Clone, Copy, Default)]
pub struct ChartStrokeGeometry {
    pub cap: Option<LineCap>,
    pub join: Option<LineJoin>,
    /// Extension relative to line width; native Excel uses 8 for `a:miter`
    /// without `lim`. Round and bevel joins have no miter limit.
    pub miter_limit: Option<f64>,
}

/// `<c:explosion>` on a pie series and on its `<c:dPt>` points, as fractions
/// of the radius.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartExplosion {
    /// The series' own `<c:explosion>`: every slice pulled out this far.
    pub series: f64,
    /// A point's `<c:dPt><c:explosion>`, by point index.
    pub points: Vec<(usize, f64)>,
}

impl ChartExplosion {
    /// The explosion one point is drawn with: its own, else the series'.
    pub fn for_point(&self, index: usize) -> f64 {
        self.points
            .iter()
            .find(|(point, _)| *point == index)
            .map_or(self.series, |(_, explosion)| *explosion)
    }
}

/// A data series within a chart.
#[derive(Debug, Clone)]
pub struct ChartSeries {
    /// Optional series name.
    pub name: Option<String>,
    /// Data values for this series; non-finite entries represent missing cache
    /// points and keep later points at their declared indices.
    pub values: Vec<f64>,
    /// Colour read from the series' `<c:spPr>`, also used by line and marker
    /// renderers. `None` falls back to the palette; `fill_mode` determines
    /// whether a filled mark paints this colour.
    pub fill: Option<Color>,
    /// The series' top-level shape fill declaration, separate from its outline.
    pub fill_mode: ChartFillMode,
    /// Per-point colours from `<c:dPt>` or resolved automatic pie colours.
    /// Explicit point and series fills take precedence over automatic colours.
    /// The vector may be shorter than `values`. Fill visibility and explicit
    /// overrides are recorded separately in `point_fill_modes`.
    pub point_fills: Vec<Option<Color>>,
    /// Sparse per-point shape fill declarations. Automatic or absent entries
    /// inherit `fill_mode`; an explicit point fill can restore a suppressed
    /// series fill without changing its values or plot slots.
    pub point_fill_modes: Vec<ChartFillMode>,
    /// What this series' `<c:dLbls>` prints beside each point.
    pub data_labels: DataLabels,
    /// The number format code from `<c:numCache><c:formatCode>`, when the
    /// series states one that is not `General`. A ratio is stored as a
    /// fraction and only this says to print it as a percentage (issue #865).
    pub number_format: Option<String>,
    /// The plot-area family that declared this series, when it is not the
    /// chart's own [`Chart::chart_type`].
    ///
    /// A `c:plotArea` may hold one element per chart family, so a workbook can
    /// put `<c:barChart>` beside `<c:lineChart>` and expect stacked columns
    /// with a line over them. `chart_type` names only the family that governs
    /// the axis, so before this every series drew as that one kind and the
    /// columns disappeared into polylines (issue #1067).
    ///
    /// `None` — the ordinary case — means the chart's own family, which is
    /// what every series of a single-family chart is.
    pub plot_type: Option<ChartType>,
    /// Which value axis this series is read against, from the `<c:axId>` pair
    /// of the family that declared it (issue #1374).
    ///
    /// A combo plot area may give its second family an axis group of its own,
    /// so a percentage series and a ratio series can share one plot: the
    /// `Success Ratios` chart of the #1220 deck reads its profit margin
    /// against a 0..20% axis on the left and its acid test against a 0..7
    /// axis on the right. Reading both against one collapsed scale printed the
    /// margin as a flat line under a 0..700% axis.
    pub value_axis: ChartValueAxisRole,
    /// The point symbol this series' own `<c:marker><c:symbol>` names.
    ///
    /// `None` means the file named none this renderer draws, so the automatic
    /// shape cycle picks one from the series index (issue #635). A file that
    /// does name one gets that symbol whatever its index, which is what issue
    /// #1107 was: a fourth series declaring `circle` drew the cycle's cross.
    pub marker_symbol: Option<MarkerSymbol>,
    /// Size, fill, and outline from the series' `c:marker`, independent of
    /// the series' own shape properties.
    pub marker_style: ChartMarkerStyle,
    /// Weight of the stroke this series is plotted with, from its own
    /// `<c:spPr><a:ln w="…"/>`, in points.
    ///
    /// `None` — no `<a:ln>`, or one stating only a colour — leaves the
    /// renderer's default weight. A stated width is Excel's: a workbook
    /// declaring `w="28440"` prints 2.24pt where the flat constant printed
    /// 2.0pt, thin enough to read beside gridlines that agree to the point
    /// (issue #1113).
    ///
    /// Only the families that plot a line read this — the line, radar and
    /// mixed-plot polylines and the legend key that samples them. A bar
    /// series' `<a:ln>` is its outline, which is a separate thing.
    pub line_width_pt: Option<f64>,
    /// Series cap/join geometry after local properties override chart-style
    /// defaults, shared by the plotted line and legend.
    pub line_geometry: ChartStrokeGeometry,
    /// How far a pie series' slices are pulled out of the pie.
    pub explosion: ChartExplosion,
    /// A scatter or bubble series' X values (`<c:xVal>`), one per point.
    /// Empty for every other family, and for a scatter series whose X values
    /// are text, which Excel plots at 1, 2, 3, ...
    pub x_values: Vec<f64>,
    /// A bubble series' `<c:bubbleSize>` values, one per point.
    pub bubble_sizes: Vec<f64>,
    /// `<c:spPr><a:ln><a:noFill/>`: the series draws no line between its
    /// points, only markers (Excel's "scatter with only markers").
    pub line_hidden: bool,
    /// `<c:legend><c:legendEntry><c:delete val="1"/>`: the legend leaves
    /// this series out.
    pub legend_hidden: bool,
    /// The outline a filled series (a bar, a column, a funnel stage) states
    /// in `<c:spPr><a:ln>` with a colour of its own. `None` where the line is
    /// automatic, colourless or `<a:noFill/>`: the families that read this
    /// draw no outline then, as Excel's own chart styles do.
    pub outline: Option<ChartSeriesOutline>,
    /// What an area series' `c:spPr` paints its area with beyond a plain
    /// colour: a stated opacity or a preset pattern (issue #2680). `None`
    /// paints [`Self::fill`] opaque.
    pub area_paint: Option<ChartAreaPaint>,
    /// `<c:smooth>`: the line runs through its points as a curve.
    pub smooth: Option<bool>,
    /// `<a:ln><a:prstDash>` of the series' line.
    pub line_dash: Option<BorderLineStyle>,
    /// The outline each `<c:dPt>` states, by point index.
    pub point_outlines: Vec<Option<ChartSeriesOutline>>,
    /// The points whose own fill a plain colour does not say: a gradient, a
    /// pattern or a see-through colour, each with the point's index.
    pub point_paints: Vec<(usize, ChartAreaPaint)>,
    /// `<c:invertIfNegative>`: a bar below zero prints white in a black
    /// outline.
    pub invert_if_negative: Option<bool>,
    /// The series' `<c:trendline>`s, in document order.
    pub trendlines: Vec<ChartTrendline>,
    /// The series' `<c:errBars>`, in document order.
    pub error_bars: Vec<ChartErrorBars>,
    /// What the chart's style draws the series' automatic marks with, on a
    /// slide. `None` paints them in their plain colour.
    pub style_look: Option<std::sync::Arc<ChartStyleLook>>,
    /// Where the series is drawn, when it belongs to another family than the
    /// chart's and that family stacks by a rule of its own. Labels, tables and
    /// error amounts still take `values`.
    pub drawn: Option<ChartDrawnValues>,
}

/// Where a series stands on its value axis when it isn't at its own numbers.
#[derive(Debug, Clone, Default)]
pub struct ChartDrawnValues {
    /// The heights, one for each point.
    pub values: Vec<f64>,
    /// What one of the series' own units comes to at each point.
    pub units: Vec<f64>,
    /// The heights are shares of each category's whole.
    pub shares: bool,
    /// Where bars that stand on one another start, one for each point; empty
    /// for what starts at the axis.
    pub bases: Vec<f64>,
}

/// How the bars of one `<c:barChart>` stand to one another.
#[derive(Debug, Clone)]
pub struct ChartBarGroup {
    /// Which of the chart's series it holds.
    pub series: std::ops::Range<usize>,
    pub grouping: ChartGrouping,
    pub layout: BarBandLayout,
}

/// What a chart style (`c:style`) makes of a chart's automatic colours.
#[derive(Debug, Clone, Default)]
pub struct ChartStyleLook {
    /// One for each automatic colour, in the order the series take them.
    pub marks: std::sync::Arc<[ChartMarkLook]>,
    /// The shadow every mark casts.
    pub shadow: Option<Shadow>,
    /// The weight of an automatic line, where the style has its own.
    pub line_pt: Option<f64>,
}

/// The paints an automatic colour stands for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartMarkLook {
    pub color: Color,
    /// Of a line, and of a marker's outline.
    pub line: Color,
    /// Of a bar, an area, a slice or a marker; `None` is the plain colour.
    pub fill: Option<ChartAreaGradient>,
}

/// The curve a trendline fits (`<c:trendlineType>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChartTrendKind {
    #[default]
    Linear,
    Exponential,
    Logarithmic,
    Power,
    /// Of the order `<c:order>` states.
    Polynomial(u8),
    /// Over the points `<c:period>` states.
    MovingAverage(u16),
}

/// A `<c:trendline>`.
#[derive(Debug, Clone, Default)]
pub struct ChartTrendline {
    /// `<c:name>`; without one the name says what is fitted to what.
    pub name: Option<String>,
    pub kind: ChartTrendKind,
    /// How far the line runs past the last and before the first point, in
    /// units of the X axis or in categories.
    pub forward: f64,
    pub backward: f64,
    pub intercept: Option<f64>,
    pub show_equation: bool,
    pub show_r_squared: bool,
    pub line: ChartLine,
    pub dash: Option<BorderLineStyle>,
    pub cap: Option<LineCap>,
    pub label: ChartTrendLabel,
    /// A deleted `<c:legendEntry>` names it: they count on from the series.
    pub legend_hidden: bool,
}

/// A `<c:trendlineLbl>`: how the equation and R² print.
#[derive(Debug, Clone, Default)]
pub struct ChartTrendLabel {
    pub number_format: Option<String>,
    pub typeface: Option<String>,
    pub text_style: ChartTextStyle,
    /// How far the label was moved from its own place, in shares of the
    /// chart's extent.
    pub offset: Option<(f64, f64)>,
}

/// How far error bars reach (`<c:errValType>`).
#[derive(Debug, Clone, PartialEq)]
pub enum ChartErrorAmount {
    Fixed(f64),
    /// Of the point's value.
    Percentage(f64),
    /// So many standard deviations either side of the mean.
    StandardDeviation(f64),
    StandardError,
    Custom {
        plus: Vec<f64>,
        minus: Vec<f64>,
    },
}

/// A `<c:errBars>`.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartErrorBars {
    /// `<c:errDir val="x"/>`.
    pub along_x: bool,
    pub plus: bool,
    pub minus: bool,
    pub amount: ChartErrorAmount,
    pub no_end_cap: bool,
    pub line: ChartLine,
}

/// A filled series' stated outline: `c:spPr/a:ln` with a solid colour.
/// [`ChartSeries::area_paint`].
#[derive(Debug, Clone, Copy)]
pub enum ChartAreaPaint {
    /// `<a:solidFill>` whose colour carries `<a:alpha>`, as a 0..1 opacity.
    Translucent(f64),
    /// `<a:pattFill>`.
    Pattern(PatternFill),
    /// `<a:gradFill>`.
    Gradient(ChartAreaGradient),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartSeriesOutline {
    /// `<a:ln w>` in points, else Office's 0.75pt default.
    pub width_pt: f64,
    pub color: Color,
    /// Opacity from `<a:alpha>`; `None` is opaque.
    pub alpha: Option<f64>,
}

impl ChartSeries {
    /// The finite value at this point, or `None` when the cache leaves the
    /// slot empty or marks it with a non-numeric value such as `#N/A`.
    pub fn value_at_point(&self, point_index: usize) -> Option<f64> {
        self.values
            .get(point_index)
            .copied()
            .filter(|value| value.is_finite())
    }

    /// The height this point is drawn at, before the chart's own stacking.
    pub fn drawn_at_point(&self, point_index: usize) -> Option<f64> {
        let value: f64 = self.value_at_point(point_index)?;
        match &self.drawn {
            Some(drawn) => (drawn.values.get(point_index).copied()).filter(|at| at.is_finite()),
            None => Some(value),
        }
    }

    /// What one of the series' own units comes to at this point.
    pub fn drawn_unit(&self, point_index: usize) -> f64 {
        (self.drawn.as_ref())
            .and_then(|drawn| drawn.units.get(point_index).copied())
            .unwrap_or(1.0)
    }

    /// Every height [`Self::drawn_at_point`] gives.
    pub fn drawn_values(&self) -> impl Iterator<Item = f64> + '_ {
        (0..self.values.len()).filter_map(|index| self.drawn_at_point(index))
    }

    /// All finite values in their original point order.
    pub fn present_values(&self) -> impl Iterator<Item = f64> + '_ {
        self.values
            .iter()
            .copied()
            .filter(|value| value.is_finite())
    }

    /// Whether this point paints its fill; this does not hide its labels,
    /// outline, value, or contribution to a stack.
    pub fn paints_fill_for_point(&self, point_index: usize) -> bool {
        match self
            .point_fill_modes
            .get(point_index)
            .copied()
            .unwrap_or_default()
        {
            ChartFillMode::Automatic => self.fill_mode != ChartFillMode::Suppressed,
            ChartFillMode::Suppressed => false,
            ChartFillMode::Explicit => true,
        }
    }

    /// The colour for one data point: its own, else the series', else `None`
    /// for the palette. Filled marks also check `paints_fill_for_point`;
    /// lines and markers keep their colour when the shape fill is suppressed.
    pub fn fill_for_point(&self, point_index: usize) -> Option<Color> {
        self.point_fills
            .get(point_index)
            .copied()
            .flatten()
            .or(self.fill)
    }
}

/// A math equation (from OMML or similar).
#[derive(Debug, Clone)]
pub struct MathEquation {
    /// Typst math notation content (without surrounding `$` delimiters).
    pub content: String,
    /// Whether this is a display equation (centered, on its own line) vs inline.
    pub display: bool,
    /// The operator this part of a longer equation starts with.
    pub opens_with: EquationOperator,
}

/// What a part of an equation may start with, where a line can end before it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EquationOperator {
    /// The start of the equation.
    #[default]
    None,
    /// `+`, `×` and the like, between two terms.
    Binary,
    /// `=`, `<`, `→` and the like, where a long equation is broken first.
    Relation,
}

/// How text wraps around a floating image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WrapMode {
    /// Text wraps around the image on both sides (square bounding box).
    Square,
    /// Text wraps tightly around the image contour.
    Tight,
    /// Text appears above and below the image only (no side wrapping).
    TopAndBottom,
    /// Image is behind the text (no wrapping, text flows over).
    Behind,
    /// Image is in front of the text (no wrapping, image covers text).
    InFront,
    /// No text wrapping.
    None,
}

/// Fixed-position shapes, pictures and searchable text within a flow frame.
#[derive(Debug, Clone)]
pub struct DrawingGroup {
    pub width: f64,
    pub height: f64,
    /// Extra inline layout space around the DrawingML frame, in points.
    pub effect_extent: Insets,
    pub elements: Vec<super::document::FixedElement>,
    /// None places the frame inline; an anchor positions it independently.
    pub anchor: Option<DrawingGroupAnchor>,
}

#[derive(Debug, Clone)]
pub struct DrawingGroupAnchor {
    pub offset_x: f64,
    pub offset_y: f64,
    pub horizontal_anchor: FrameAnchor,
    pub vertical_anchor: FrameAnchor,
    /// Alignment against the anchor's frame, in place of the offset.
    pub horizontal_align: Option<FrameAlign>,
    pub vertical_align: Option<FrameAlign>,
    pub wrap_mode: WrapMode,
}

/// A floating image with positioning and text wrap mode.
#[derive(Debug, Clone)]
pub struct FloatingImage {
    pub image: ImageData,
    pub wrap_mode: WrapMode,
    /// Vertical reference frame from DrawingML `wp:positionV/@relativeFrom`.
    pub vertical_anchor: FloatingImageVerticalAnchor,
    /// Horizontal offset in points from the anchor reference.
    pub offset_x: f64,
    /// Vertical offset in points from the anchor reference.
    pub offset_y: f64,
}

/// The source frame used by a floating picture's vertical offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FloatingImageVerticalAnchor {
    BottomMargin,
    InsideMargin,
    Line,
    Margin,
    OutsideMargin,
    #[default]
    Page,
    Paragraph,
    TopMargin,
}

/// A floating text box with positioning, size, and text wrap mode.
#[derive(Debug, Clone)]
pub struct FloatingTextBox {
    pub content: Vec<Block>,
    pub wrap_mode: WrapMode,
    pub width: f64,
    pub height: f64,
    /// Solid fill from the floating shape's DrawingML `a:solidFill`.
    pub fill: Option<Color>,
    /// Outline from the floating shape's DrawingML `a:ln`.
    pub stroke: Option<BorderSide>,
    /// Clockwise rotation of the whole box about its centre, from the WPS
    /// shape's `<a:xfrm rot>`.
    pub shape_rotation_deg: Option<f64>,
    pub padding: Insets,
    pub vertical_align: TextBoxVerticalAlign,
    /// Reference frame for the source's vertical position.
    pub vertical_anchor: FrameAnchor,
    /// Vertical alignment within `vertical_anchor`, when the source uses
    /// `<wp:align>` instead of `<wp:posOffset>`.
    pub vertical_position_align: Option<FrameAlign>,
    /// Horizontal alignment relative to `horizontal_anchor`, when the source
    /// uses `<wp:align>` instead of `<wp:posOffset>`.
    pub horizontal_align: Option<FrameAlign>,
    /// Reference frame for the source's horizontal alignment.
    pub horizontal_anchor: FrameAnchor,
    /// Horizontal offset in points from the anchor reference.
    pub offset_x: f64,
    /// Vertical offset in points from the anchor reference.
    pub offset_y: f64,
}

/// A DrawingML text box anchored inline in a paragraph (`wp:inline`).
///
/// Word lays this out as one item on the anchor paragraph's line: the line
/// grows to hold the box, the box's bottom edge sits on the baseline, and the
/// box's own paragraphs, tables, and pictures flow inside it. Emitting those
/// blocks into the body instead gives the box's content its own flow and loses
/// the outline, so the box travels with the run it was anchored to (issues
/// #1690, #1889). An inline cached diagram, and an inline picture that shares
/// its paragraph with text, ride the line in the same box (issue #2227).
#[derive(Debug, Clone)]
pub struct InlineTextBox {
    /// The box's own flow, including paragraphs, tables, and pictures.
    pub content: Vec<Block>,
    /// On-page width in points, from `wp:extent`.
    pub width: f64,
    /// On-page height in points, from `wp:extent`.
    pub height: f64,
    /// Content insets from `wps:bodyPr` (`lIns`/`tIns`/`rIns`/`bIns`).
    pub padding: Insets,
    /// Outline from the shape's `a:ln`.
    pub stroke: Option<BorderSide>,
    /// Background fill from the shape's `a:solidFill`.
    pub fill: Option<Color>,
}

/// A floating geometric shape (rectangle, line/arrow, ellipse, …) positioned
/// with an anchor offset. Used for DrawingML word-processing shapes (`wps:wsp`)
/// that carry geometry but no text box — these have no docx-rs representation
/// and would otherwise be dropped (issue #176).
#[derive(Debug, Clone)]
pub struct FloatingShape {
    pub shape: Shape,
    /// On-page bounding-box width in points (from `wp:extent`).
    pub width: f64,
    /// On-page bounding-box height in points (from `wp:extent`).
    pub height: f64,
    /// Horizontal offset in points from the anchor reference.
    pub offset_x: f64,
    /// Vertical offset in points from the anchor reference.
    pub offset_y: f64,
    pub wrap_mode: WrapMode,
}

/// Body paragraphs Word lifts out of the text flow into a `w:framePr` frame
/// (issue #2231). One that hangs `w:y` below the paragraph's own place in the
/// flow (`w:vAnchor="text"`) with a stated height is drawn in its frame, and
/// the text after it lies beside the frame. A group of empty paragraphs in a
/// frame at the top margin keeps the frame's box there, which a full-width
/// table on its page starts below. A paragraph group or table in a frame at
/// a fixed place on its page that keeps text off its sides (`text_below`) is
/// drawn there, and the body text that meets it starts below it.
///
/// WordArt anchored to a paragraph that text keeps clear of is a frame too, with
/// a single [`Block::DrawingGroup`] in it.
#[derive(Debug, Clone)]
pub struct TextFrame {
    pub content: Vec<Block>,
    /// `w:x` in points. Before section resolution it is measured from
    /// `horizontal_anchor`, or replaced by `horizontal_align`; afterwards it is
    /// measured from the left edge of the page text area, and the anchor is
    /// Text.
    pub x: f64,
    pub horizontal_anchor: FrameAnchor,
    /// `w:xAlign` in place of `w:x`.
    pub horizontal_align: Option<FrameAlign>,
    /// What `y` is measured from: `Text`, the top of the paragraph's place in
    /// the flow, `Margin`, the top margin of the page the frame lands on, or
    /// `Page`, that page's top edge. Section resolution measures a `Page`
    /// frame's `y` from the top margin and makes it `Margin`.
    pub vertical_anchor: FrameAnchor,
    /// `w:y`: how far below `vertical_anchor` the frame starts, in points.
    pub y: f64,
    /// `w:w` in points, or zero for a frame that states none, which is as
    /// wide as its content.
    pub width: f64,
    /// `w:h` in points: the frame's height when `exact_height`, otherwise the
    /// least height its content stretches.
    pub height: f64,
    /// `w:hRule="exact"`.
    pub exact_height: bool,
    /// `w:hSpace`: how far body text beside the frame keeps from its left and
    /// right edges, in points.
    pub horizontal_space: f64,
    /// `w:vSpace`: how far body text keeps from its top and bottom edges, in
    /// points.
    pub vertical_space: f64,
    /// `w:wrap` `notBeside` or `none`: no body text lies beside the frame, so
    /// a line that meets its band starts below it.
    pub text_below: bool,
}

/// A DOCX body table whose `w:tblpPr` frame has been resolved against its
/// section's page, margin, or text area.
#[derive(Debug, Clone)]
pub struct FloatingTable {
    pub table: Table,
    pub frame: FloatingTableFrame,
}

/// Positioning for a DOCX floating table. Before section resolution, `x` and
/// `y` are offsets from their corresponding anchors. Afterwards both anchors
/// are Text, `x` is an offset from the left of the page text area, and `y` is
/// an offset from its top, or from the anchor paragraph's top edge when
/// `anchored_to_text` is set.
#[derive(Debug, Clone)]
pub struct FloatingTableFrame {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub horizontal_anchor: FrameAnchor,
    pub vertical_anchor: FrameAnchor,
    pub horizontal_align: Option<FrameAlign>,
    pub vertical_align: Option<FrameAlign>,
    /// `w:leftFromText`: how far body text beside the table keeps from its
    /// left edge, in points.
    pub left_from_text: f64,
    /// `w:rightFromText`: how far body text beside the table keeps from its
    /// right edge, in points.
    pub right_from_text: f64,
    /// `w:topFromText`: how far body text keeps from the table's top edge,
    /// in points.
    pub top_from_text: f64,
    /// `w:bottomFromText`: how far body text keeps from the table's bottom
    /// edge, in points.
    pub bottom_from_text: f64,
    /// Whether `w:vertAnchor` is `text`, hanging the table from its anchor
    /// paragraph. Section resolution keeps this while it rewrites
    /// `vertical_anchor`, except for a table aligned with `w:tblpYSpec`, which
    /// it aligns in the text area and clears this for. The renderer measures
    /// `y` from the top edge of that paragraph while this is set, rather than
    /// from the text area's (issue #2236).
    pub anchored_to_text: bool,
}

/// Vertical alignment for fixed text box content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextBoxVerticalAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

/// A fixed-position text box with content padding and vertical alignment.
#[derive(Debug, Clone)]
pub struct TextBoxData {
    pub content: Vec<Block>,
    pub padding: Insets,
    pub vertical_align: TextBoxVerticalAlign,
    /// Background fill color for the text box.
    pub fill: Option<Color>,
    /// Opacity from 0.0 (fully transparent) to 1.0 (fully opaque).
    pub opacity: Option<f64>,
    /// Border stroke for the text box.
    pub stroke: Option<BorderSide>,
    /// Shape geometry when the text box originates from a non-rectangular shape
    /// (e.g., `roundRect`, `homePlate`). `None` means default rectangle.
    pub shape_kind: Option<ShapeKind>,
    /// When true, text should not wrap — the content width is unconstrained.
    /// Corresponds to `<a:bodyPr wrap="none"/>` in OOXML.
    pub no_wrap: bool,
    /// Whether the renderer must dynamically shrink text to the box. This is
    /// set for `<a:normAutofit/>` only when PowerPoint did not save a
    /// `fontScale` or `lnSpcReduction`; saved results are applied while
    /// parsing. `<a:spAutoFit/>` grows the shape instead (issue #898).
    pub auto_fit: bool,
    /// Clockwise text rotation from `<a:bodyPr vert>` ("vert" = 90°,
    /// "vert270" = 270°); the box geometry itself stays unrotated.
    pub text_rotation_deg: Option<f64>,
    /// Clockwise rotation of the whole box about its centre: the shape's own
    /// `<a:xfrm rot>` composed with the angle of any rotated ancestor
    /// `<p:grpSp>`. Unlike `text_rotation_deg` the content lays out in the
    /// unrotated width x height box and the result is turned as a unit.
    pub shape_rotation_deg: Option<f64>,
    /// What PowerPoint's own line layout needs beside `content`; only the
    /// PPTX parser sets it.
    pub powerpoint: Option<Box<PowerPointTextBody>>,
}

/// The parts of a DrawingML text body its blocks do not carry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PowerPointTextBody {
    /// One entry per paragraph of the text box's `content`, list items
    /// included, in source order.
    pub paragraphs: Vec<PowerPointParagraph>,
    /// `<a:bodyPr anchorCtr="1">`: the block, as wide as its widest line, is
    /// centred between the left and right insets.
    pub anchor_center: bool,
    /// `<a:bodyPr spcFirstLastPara="1">`: the space before the first paragraph
    /// and after the last one counts too.
    pub keeps_outer_spacing: bool,
    /// `<a:bodyPr numCol>`, at least 1.
    pub columns: u32,
    /// `<a:bodyPr spcCol>` in points.
    pub column_gap_pt: f64,
    /// Which characters stand upright in a turned line.
    pub upright: UprightCharacters,
    /// A line is as high as its fonts are, as in SmartArt, and not 1.2 times
    /// their size.
    pub natural_lines: bool,
    /// The lines of a turned text follow one another from left to right.
    pub lines_from_left: bool,
    pub overflow: TextOverflow,
}

/// `a:bodyPr/@vertOverflow`: what becomes of the lines a box has no room for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TextOverflow {
    #[default]
    Shown,
    /// Only the lines that fit whole are printed, and one at least.
    Cut,
    /// As `Cut`, and the last line ends in an ellipsis.
    Ellipsis,
}

/// Which characters of a turned line PowerPoint keeps upright.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UprightCharacters {
    #[default]
    None,
    /// `vert="eaVert"` and `"mongolianVert"`.
    EastAsian,
    /// `vert="wordArtVert"` and `"wordArtVertRtl"`: every character has a row
    /// of its own.
    All,
}

/// The marker and end mark of one [`PowerPointTextBody`] paragraph.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PowerPointParagraph {
    pub marker: Option<PowerPointMarker>,
    /// The paragraph mark's font, which shares the last line's box. `None`
    /// when the paragraph states no mark of its own.
    pub mark_font_family: Option<String>,
    /// The paragraph mark's size, which sizes an empty line.
    pub mark_font_size_pt: f64,
    /// Whether a wrapped equation is centred as one block, whose lines all
    /// start where the widest one does.
    pub lines_start_together: bool,
}

/// A bullet or number, already formatted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PowerPointMarker {
    pub text: String,
    pub style: TextStyle,
    /// The picture drawn in place of the text.
    pub picture: Option<MarkerPicture>,
}

/// A bullet's picture. The marker's font size decides how large it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkerPicture {
    pub data: ImageBytes,
    pub format: ImageFormat,
}

/// The kind of list: ordered (numbered) or unordered (bulleted).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListKind {
    Ordered,
    Unordered,
}

/// An ordered list label: literal text around counters.
///
/// Typst reads every counting symbol in a numbering pattern string (`1`, `a`,
/// `A`, `i`, `I`, `*`, ...) as a counter, so literal label text cannot share
/// that string: Word's `1.%1` printed `2` instead of `1.2` (issue #2221).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberingPattern {
    /// Each counter's numbering symbol (`1`, `a`, `A`, `i` or `I`), after
    /// the literal text that precedes it.
    pub pieces: Vec<(String, char)>,
    /// Literal text after the last counter.
    pub suffix: String,
}

impl NumberingPattern {
    /// Reads a pattern in which every `1`, `a`, `A`, `i` and `I` is a counter
    /// and every other character is literal text.
    pub fn parse(pattern: &str) -> Self {
        let mut pieces: Vec<(String, char)> = Vec::new();
        let mut literal: String = String::new();
        for character in pattern.chars() {
            if matches!(character, '1' | 'a' | 'A' | 'i' | 'I') {
                pieces.push((std::mem::take(&mut literal), character));
            } else {
                literal.push(character);
            }
        }
        Self {
            pieces,
            suffix: literal,
        }
    }
}

/// Numbering configuration for a specific list level.
#[derive(Debug, Clone, PartialEq)]
pub struct ListLevelStyle {
    pub kind: ListKind,
    /// Optional label pattern derived from Word's lvlText/numFmt.
    pub numbering_pattern: Option<NumberingPattern>,
    /// Whether parent numbers should be shown for nested ordered lists.
    pub full_numbering: bool,
    /// Optional concrete marker text for unordered PPTX bullet lists.
    pub marker_text: Option<String>,
    /// Optional concrete marker presentation resolved from the source format.
    pub marker_style: Option<TextStyle>,
}

/// A list block containing items at various indent levels.
#[derive(Debug, Clone)]
pub struct List {
    pub kind: ListKind,
    pub items: Vec<ListItem>,
    /// Per-level list style overrides. Levels not present fall back to `kind`.
    pub level_styles: BTreeMap<u32, ListLevelStyle>,
}

/// A single list item with content and indent level.
#[derive(Debug, Clone)]
pub struct ListItem {
    pub content: Vec<Paragraph>,
    pub level: u32,
    /// Ordered list item number when this item begins a new numbering run.
    pub start_at: Option<u32>,
}

/// A paragraph consisting of styled text runs.
#[derive(Debug, Clone)]
pub struct Paragraph {
    pub style: ParagraphStyle,
    pub runs: Vec<Run>,
}

/// Where a hyperlink leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    /// An external address, written into the PDF as a URI action.
    Url(String),
    /// A page of the same document, by its index in [`super::Document::pages`].
    /// It becomes a GoTo action; a link to a page the document does not print
    /// is dropped rather than left dangling.
    Page(usize),
}

/// A run of text with uniform formatting.
#[derive(Debug, Clone)]
pub struct Run {
    pub text: String,
    pub style: TextStyle,
    /// Optional hyperlink. When present, the run is rendered as a clickable link.
    pub href: Option<LinkTarget>,
    /// Optional footnote/endnote content. When present, a footnote marker is emitted and
    /// the content is rendered at the bottom of the page.
    pub footnote: Option<Vec<Run>>,
    /// A DrawingML text box, diagram or picture anchored inline at this run
    /// (`wp:inline`). Boxed because every run carries the field while almost
    /// none carries a box.
    pub inline_box: Option<Box<InlineTextBox>>,
}

/// In-text marker for a `PAGE` field's result in [`Run::text`]: the renderer
/// draws the number of the page the run lands on in its place, in the run's
/// style. A header or footer table cell holds ordinary runs rather than
/// [`HFInline`], so the field has no other way to reach it (issue #2338).
/// XML 1.0 admits no such character, so no document text can contain it.
pub(crate) const PAGE_NUMBER_FIELD_CHAR: char = '\u{11}';

/// As [`PAGE_NUMBER_FIELD_CHAR`], for a `NUMPAGES` field's result: the
/// document's page count.
pub(crate) const TOTAL_PAGES_FIELD_CHAR: char = '\u{12}';

/// A slide's table as PowerPoint lays it out.
#[derive(Debug, Clone, Default)]
pub struct PowerPointTable {
    pub column_widths: Vec<f64>,
    /// The stated heights; a row grows to its text.
    pub row_heights: Vec<f64>,
    pub background: PowerPointTableFill,
    pub shadow: Option<PowerPointTableShadow>,
    pub cells: Vec<PowerPointTableCell>,
    /// In painting order.
    pub lines: Vec<PowerPointTableLine>,
}

/// A cell that is not merged into another.
#[derive(Debug, Clone)]
pub struct PowerPointTableCell {
    pub row: usize,
    pub column: usize,
    pub row_span: usize,
    pub column_span: usize,
    /// The text with the cell's margins, anchor and direction.
    pub text: TextBoxData,
    pub fill: PowerPointTableFill,
    /// The line from the top left corner to the bottom right one, and the line
    /// from the bottom left to the top right, each with its opacity.
    pub diagonals: [Option<(BorderSide, Option<f64>)>; 2],
}

/// What a cell or the whole table is filled with. A gradient or pattern beats
/// the colour; a picture lies over either.
#[derive(Debug, Clone, Default)]
pub struct PowerPointTableFill {
    pub color: Option<Color>,
    pub alpha: Option<f64>,
    pub gradient: Option<GradientFill>,
    pub pattern: Option<PatternFill>,
    /// A picture stretched over the cell, however high its row becomes.
    pub picture: Option<Box<ImageData>>,
}

/// The shadow a table's fills and lines cast, but not its text.
#[derive(Debug, Clone)]
pub struct PowerPointTableShadow {
    pub shadow: Shadow,
    /// Its colour where it is drawn as a picture.
    pub picture_color: Color,
    /// Its size as a share of the table's, across and down.
    pub scale: (f64, f64),
    /// The point it is scaled about, as a share of the table's size.
    pub anchor: (f64, f64),
}

/// A piece of a grid line, from one crossing line to another.
#[derive(Debug, Clone)]
pub struct PowerPointTableLine {
    pub vertical: bool,
    /// The grid line: 0 is the table's left or top edge.
    pub index: usize,
    /// The crossing lines it runs between.
    pub from: usize,
    pub to: usize,
    /// How far it reaches past those lines.
    pub extends_before_pt: f64,
    pub extends_after_pt: f64,
    pub side: BorderSide,
    pub alpha: Option<f64>,
}

/// A table.
#[derive(Debug, Clone, Default)]
pub struct Table {
    /// Set by the PPTX parser: what PowerPoint's own table layout needs. The
    /// other fields then only serve a text it cannot lay out.
    pub powerpoint: Option<Box<PowerPointTable>>,
    pub rows: Vec<TableRow>,
    pub column_widths: Vec<f64>,
    /// Number of leading rows that should repeat as the table header.
    pub header_row_count: usize,
    /// Number of rows above the repeating header that belong to the header
    /// block but must not repeat. Excel's `_xlnm.Print_Titles` can name a row
    /// below the sheet top; the rows above it print once, on the first page.
    pub non_repeating_header_row_count: usize,
    /// Optional block alignment for the table within the flow.
    pub alignment: Option<Alignment>,
    /// Default cell padding applied by the table when cells don't override it.
    pub default_cell_padding: Option<Insets>,
    /// When true, row heights should be derived from content instead of forced to
    /// the exact source row sizes. PowerPoint often renders slide tables this way.
    pub use_content_driven_row_heights: bool,
    /// Default vertical alignment for cells that don't override it.
    /// Excel prints cells bottom-aligned by default; Word/PowerPoint keep
    /// the renderer default (top).
    pub default_vertical_align: Option<CellVerticalAlign>,
    /// When true, a bottom-aligned cell rests its last line's descender on the
    /// row's bottom inset edge, as Excel prints. Only spreadsheet tables set
    /// this: Word's and PowerPoint's bottom-cell seating is unverified against
    /// native GT, so their emission must not change (issue #618).
    pub seats_bottom_aligned_text_on_descender: bool,
    /// The gap that descender seat never comes closer than to the row's bottom
    /// boundary, in points, however small the font (issues #1097, #1199). The
    /// independently measured floor matrix gives the remapped Calibri/Aptos
    /// family 3pt and the script-face theme family 4pt; later face-specific
    /// row-track mappings do not change that split. Zero for Word and
    /// PowerPoint tables, which take no descender seat at all.
    pub bottom_aligned_descent_floor_pt: f64,
    /// When true, a bottom-aligned cell rests its baseline where Excel on
    /// Windows prints it: the face's descent at printer resolution plus 6.5
    /// device units above the row's bottom boundary, with no inset or floor
    /// (issue #2517). Set only by XLSX sheets parsed for `Layout::Windows`.
    pub seats_on_windows_descent: bool,
    /// How borders are painted relative to the nominal grid boundary.
    pub border_paint_model: TableBorderPaintModel,
    /// When true, `<printOptions gridLines="1"/>` asks Excel to print its
    /// gridline hairline on every cell boundary of the printed range, under
    /// any explicit border styling (issue #622). Only spreadsheet tables set
    /// this, and it is honoured only together with
    /// `TableBorderPaintModel::ExcelBoundaryBands` machinery the
    /// gridlines reuse; Word/PowerPoint tables never print gridlines.
    pub prints_gridlines: bool,
    /// When true, `<printOptions headings="1"/>` prints Excel's row-number
    /// gutter and column-letter strip on every page (issue #623). The XLSX
    /// parser materializes both in the IR — the gutter as a prepended first
    /// column so the numbers flow with row pagination, and the letter strip
    /// as `rows[0]` — and codegen re-emits that first row as a
    /// `table.header(repeat: true)` above any print-title headers and paints
    /// GT's 1pt black print frame on the table's exterior boundaries.
    /// `header_row_count` and `non_repeating_header_row_count` keep counting
    /// from the first row AFTER the strip. Word/PowerPoint tables never set
    /// this.
    pub prints_headings: bool,
    /// When true, `<printOptions horizontalCentered="1"/>` centres the sheet's
    /// printed grid between the left and right print margins instead of
    /// printing it flush to the left one (issue #1110). Only spreadsheet
    /// tables set this; the columns it centres are the ones on this page, so
    /// a sheet split into column groups centres each group by its own width,
    /// as Excel prints it. Word/PowerPoint place a table box with
    /// [`Self::alignment`] instead.
    pub centers_between_print_margins: bool,
    /// When true, `<printOptions verticalCentered="1"/>` centres the sheet's
    /// printed grid between the top and bottom print margins. Codegen centres
    /// a grid that fits on one page; a taller one prints from the top margin.
    pub centers_vertically_between_print_margins: bool,
    /// When true, the table is a sheet that runs from right to left
    /// (`<sheetView rightToLeft="1"/>`). The XLSX parser has mirrored each
    /// page already: `rows` and `column_widths` run from left to right as
    /// printed, column A last. Codegen prints such a grid flush to the right
    /// print margin. Word/PowerPoint tables never set this.
    pub right_to_left: bool,
    /// The fit-to-page scale a sheet's sizes have **already** been multiplied
    /// by, where one applies (issues #1163, #1238). `None` on an unscaled
    /// sheet and on every Word/PowerPoint table.
    ///
    /// The parser folds the scale into every width, height and type size, so
    /// nothing downstream has to know it — except a rule Excel evaluates at
    /// the *declared* size and scales afterwards. Its wrapped-line advance is
    /// one: the sheet of issue #1163 prints its 14pt Segoe UI panel 17.22pt
    /// per line, which is the unscaled 21.00pt times this 0.82, not a whole
    /// number of points in the scaled domain. Its whole-point line seats and
    /// glyph advances follow the same order (issue #1238). Fitted sheet paint
    /// is another exception: Excel constructs the paper-space origin and its
    /// positive-axis background bleed before applying this scale (issue
    /// #1538), and paints each declared-width border band — 1pt `thin`, 2pt
    /// `medium`, 3pt `thick`, the 1pt run-end extension — multiplied by it
    /// (issue #1564).
    pub print_scale: Option<f64>,
}

/// How a table paints borders relative to its grid boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TableBorderPaintModel {
    /// Typst's native border stroke, centred on the boundary.
    #[default]
    CenteredStroke,
    /// Excel's printed bands, measured in #619 on the positive axis side for
    /// thin rules and with weight-specific offsets for wider rules.
    ExcelBoundaryBands,
    /// Word's filled border rectangles, anchored at the boundary and painted
    /// on its positive-axis side (issue #724).
    WordPositiveAxisBands,
}

/// A table row.
#[derive(Debug, Clone)]
pub struct TableRow {
    pub cells: Vec<TableCell>,
    /// The row's fixed height in points, from a `w:trHeight` whose
    /// `@w:hRule` is `exact`.
    pub height: Option<f64>,
    /// The row's floor in points. Word supplies it through a `w:trHeight`
    /// whose `@w:hRule` is `atLeast` (the schema default); PowerPoint supplies
    /// the same growable constraint through `a:tr/@h`. The row is at least
    /// this tall and grows past it for taller content, which separates it from
    /// [`Self::height`] (issues #965 and #1253).
    pub minimum_height: Option<f64>,
    /// Word's `w:cantSplit`: the row moves whole to the next page rather
    /// than continuing there (issue #2217).
    pub cant_split: bool,
}

/// Glyphs the parser records in [`TableCell::icon_text`] for Excel's arrow
/// icon sets. The renderer recognizes them to draw Excel's filled arrow shapes
/// instead of a character.
pub const ICON_ARROW_UP: &str = "\u{25B2}"; // ▲ black up-pointing triangle
pub const ICON_ARROW_DOWN: &str = "\u{25BC}"; // ▼ black down-pointing triangle
pub const ICON_ARROW_RIGHT: &str = "\u{25B6}"; // ▶ black right-pointing triangle
pub const ICON_ARROW_UP_RIGHT: &str = "\u{25E5}"; // ◥ black upper-right triangle
pub const ICON_ARROW_DOWN_RIGHT: &str = "\u{25E2}"; // ◢ black lower-right triangle

/// Glyph the parser records for the circular icon sets — traffic lights and
/// signs. Excel draws these as filled discs rather than characters, so the
/// renderer recognizes this marker the same way it does the arrows (#536).
pub const ICON_CIRCLE: &str = "\u{25CF}"; // ● black circle

/// Glyphs the parser records for the other icons, each of which the renderer
/// draws as Excel does.
pub const ICON_FLAG: &str = "\u{2691}"; // black flag
/// `3TrafficLights2`: a light in a dark frame.
pub const ICON_FRAMED_LIGHT: &str = "\u{25C9}"; // fisheye
pub const ICON_DIAMOND: &str = "\u{25C6}"; // black diamond
pub const ICON_WARNING: &str = "\u{26A0}"; // warning sign
/// `3Symbols`: white marks on a disc.
pub const ICON_CROSS_DISC: &str = "\u{2297}"; // circled times
pub const ICON_EXCLAMATION_DISC: &str = "\u{2755}"; // white exclamation mark
pub const ICON_CHECK_DISC: &str = "\u{2705}"; // white heavy check mark
/// `3Symbols2`: the marks alone.
pub const ICON_CROSS: &str = "\u{2717}"; // ballot x
pub const ICON_EXCLAMATION: &str = "!";
pub const ICON_CHECK: &str = "\u{2713}"; // check mark
pub const ICON_STAR_EMPTY: &str = "\u{2606}"; // white star
pub const ICON_STAR_HALF: &str = "\u{2BEA}"; // star with left half black
pub const ICON_STAR: &str = "\u{2605}"; // black star
pub const ICON_TRIANGLE_DOWN: &str = "\u{25BD}"; // white down-pointing triangle
pub const ICON_TRIANGLE_UP: &str = "\u{25B3}"; // white up-pointing triangle
pub const ICON_DASH: &str = "\u{25AC}"; // black rectangle
/// A rating's four rising bars, by how many are full.
pub const ICON_BARS: [&str; 5] = ["\u{2581}", "\u{2582}", "\u{2583}", "\u{2585}", "\u{2587}"];
/// Four boxes in a square, by how many are full.
pub const ICON_BOXES: [&str; 5] = ["\u{25A1}", "\u{2596}", "\u{2584}", "\u{2599}", "\u{2588}"];
/// A disc filled clockwise, by how many quarters are full.
pub const ICON_QUARTERS: [&str; 5] = ["\u{25CB}", "\u{25D4}", "\u{25D1}", "\u{25D5}", "\u{2B24}"];

/// How Windows Excel seats an icon beside its cell's line of text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetIconSeat {
    /// The font size of the cell's text, in points.
    pub font_size_pt: f64,
    /// Where an icon printed without its value stands; `None` beside one.
    pub alignment: Option<Alignment>,
}

impl SheetIconSeat {
    /// The side of the icon's square, one point more than the font size at
    /// every size from 6 to 28.
    pub fn side_pt(&self) -> f64 {
        self.font_size_pt + 1.0
    }
}

/// The paint Excel gives one icon-set icon that it prints as a shaded sprite.
///
/// Excel's arrows are not flat shapes: the interior ramps between two colours
/// down the icon box's diagonal, and the silhouette carries a flat outline in a
/// saturated dark hue of its own that is *not* a darkening of the interior —
/// the amber band's is `#D87103` against an interior around `#FEE489`.
/// [`TableCell::icon_color`] can only carry one colour, so a band measured
/// against a native export carries this beside it (issue #1134).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconShading {
    /// Interior colour at the icon box's top-left corner.
    pub fill_start: Color,
    /// Interior colour at its bottom-right corner.
    pub fill_end: Color,
    /// The silhouette's outline, one flat colour across the whole sprite.
    pub outline: Color,
}

/// A data bar rendering within a cell (conditional formatting).
#[derive(Debug, Clone)]
pub struct DataBarInfo {
    /// Bar color.
    pub color: Color,
    /// Fill percentage in percentage points from 0.0 to 100.0.
    pub fill_pct: f64,
    /// Where the bar's left end sits, in percentage points of the same track.
    pub start_pct: f64,
    /// The bar grows leftwards: a negative one, or any in a right-to-left
    /// format. It fades towards the end it grows to.
    pub leftwards: bool,
    /// A solid bar (`x14:dataBar gradient="0"`) rather than Excel's default
    /// fade to white.
    pub solid: bool,
    /// The bar's outline (`x14:dataBar border="1"`), where it has one.
    pub border: Option<Color>,
    /// The dashed axis between negative and positive bars, where the format
    /// shows one.
    pub axis: Option<DataBarAxis>,
}

impl DataBarInfo {
    /// A plain fading bar from the cell's left edge.
    pub fn from_left(color: Color, fill_pct: f64) -> Self {
        Self {
            color,
            fill_pct,
            start_pct: 0.0,
            leftwards: false,
            solid: false,
            border: None,
            axis: None,
        }
    }
}

/// The axis of a data bar format whose values may be negative.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DataBarAxis {
    /// Its place on the track, in percentage points from the left.
    pub position_pct: f64,
    /// Line color.
    pub color: Color,
}

/// How a sparkline draws its values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SparklineKind {
    Line,
    Column,
    /// Equal columns up for a gain and down for a loss (`type="stacked"`).
    WinLoss,
}

/// A sparkline painted inside a spreadsheet cell. Colours are resolved
/// against the workbook theme.
#[derive(Debug, Clone, PartialEq)]
pub struct SparklineInfo {
    pub kind: SparklineKind,
    /// Source values in display order. `None` leaves a gap.
    pub values: Vec<Option<f64>>,
    /// Whether the line runs on past a missing value instead.
    pub spans_gaps: bool,
    /// The line's or the columns' colour.
    pub color: Color,
    /// Each value's own colour: a marker on a line, a column's fill.
    pub point_colors: Vec<Option<Color>>,
    /// The horizontal axis, where the values cross zero.
    pub axis_color: Option<Color>,
    pub line_weight_pt: f64,
    /// The vertical axis's ends where they are not the values' own.
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
}

impl SparklineInfo {
    /// A plain line through `values`.
    pub fn line(values: Vec<Option<f64>>, color: Color) -> Self {
        Self {
            kind: SparklineKind::Line,
            values,
            spans_gaps: false,
            color,
            point_colors: Vec::new(),
            axis_color: None,
            line_weight_pt: 0.75,
            minimum: None,
            maximum: None,
        }
    }
}

/// Vertical alignment within a table cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellVerticalAlign {
    Top,
    Center,
    Bottom,
}

/// Insets/padding in points.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Insets {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// How far an unwrapped worksheet line reaches, and what priced it.
///
/// Excel for Mac advances every sheet glyph a whole point, so a line's true
/// extent is the sum of its glyph advances each rounded to one — the quantity
/// that decides whether the line crosses a page-column boundary and continues
/// on the next (issue #1659). Where every run's face resolves on this host the
/// parser prices exactly that sum; where one does not it falls back to a
/// face-independent estimate, which cannot settle a boundary case on its own
/// and is marked so its reader can grant it the slack it needs (issue #1714).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SheetLineExtent {
    /// The whole-point advance sum of the faces the line's runs resolve to.
    Measured(f64),
    /// The face-independent ASCII-ratio estimate, which runs under the
    /// resolved face's own advances.
    Estimated(f64),
}

/// Slack, in points, an [`SheetLineExtent::Estimated`] extent is granted
/// before it is taken to reach a point. The ASCII-ratio estimate runs
/// 0.6–9.1pt under the face's own advances on the 1,000 occupation strings of
/// `1000-customers.xlsx` (mean 4.7pt at Malgun Gothic 12); with 6pt of slack
/// no line the native export continues is taken for one that ends before the
/// boundary on that corpus, while a line ending well inside its reach — row
/// 1001's `Direct Creative Liaison`, 26pt short of it — still counts as
/// reaching nothing (issue #1714).
const ESTIMATED_LINE_REACH_TOLERANCE_PT: f64 = 6.0;

impl SheetLineExtent {
    /// How far the line may be taken to paint from its cell's own left
    /// gridline.
    ///
    /// A measured extent is that distance outright: Excel's whole-point
    /// advance grid ends the line exactly where the native export does, down
    /// to a page-column boundary that grants no slack at all (issue #1659).
    /// An estimate cannot settle such a case on its own, so it carries
    /// [`ESTIMATED_LINE_REACH_TOLERANCE_PT`] for the width it is known to be
    /// missing.
    #[must_use]
    pub fn reach_pt(self) -> f64 {
        match self {
            Self::Measured(width_pt) => width_pt,
            Self::Estimated(width_pt) => width_pt + ESTIMATED_LINE_REACH_TOLERANCE_PT,
        }
    }
}

/// A table cell.
#[derive(Debug, Clone)]
pub struct TableCell {
    pub content: Vec<Block>,
    pub col_span: u32,
    pub row_span: u32,
    pub border: Option<CellBorder>,
    pub background: Option<Color>,
    /// Opacity declared by the cell background color, from transparent `0.0`
    /// through opaque `1.0`. `None` keeps the legacy opaque paint.
    pub background_alpha: Option<f64>,
    /// DataBar conditional formatting render info.
    pub data_bar: Option<DataBarInfo>,
    /// Excel x14 line sparkline painted over the cell without affecting layout.
    pub sparkline: Option<SparklineInfo>,
    /// IconSet text symbol prepended to cell content.
    pub icon_text: Option<String>,
    /// Fill color of the IconSet symbol (Excel draws icons in band colors).
    ///
    /// This is the band's flat stand-in, and the whole of its paint only for a
    /// band with no [`Self::icon_shading`].
    pub icon_color: Option<Color>,
    /// Excel's measured sprite paint for this band, where a native export has
    /// been read. `None` leaves the icon flat in [`Self::icon_color`].
    pub icon_shading: Option<IconShading>,
    /// Where Windows Excel seats the icon; `None` keeps Excel for Mac's.
    pub icon_seat: Option<SheetIconSeat>,
    /// Width in points that an unwrapped cell's single line paints across
    /// before it is clipped. `None` when the text fits its column and needs no
    /// clip box.
    ///
    /// Excel never moves a `wrapText="false"` cell's text to a second line, so
    /// this is what varies instead of the line count. A general/left cell paints
    /// on across consecutive empty columns to its right, giving its own column
    /// plus those. A right-aligned text cell paints leftwards across empty
    /// columns the same way, and a centred one both ways (see
    /// [`Self::spill_reach_left_pt`]). A cell whose neighbour is occupied stops
    /// at that neighbour's gridline.
    pub spill_width: Option<f64>,
    /// For a centred cell whose line paints past its own column: how far, in
    /// points, the clip box reaches left of the cell's own left gridline. The
    /// rest of `spill_width` past the cell's own width lies to its right. The
    /// line stays centred on the cell; the two reaches differ only where an
    /// occupied neighbour or the sheet's first printed column cuts one side
    /// short. `None` on every other cell.
    pub spill_reach_left_pt: Option<f64>,
    /// How far left of this cell's own gridline, in points, the unwrapped line
    /// it continues began. Set only on the first cell of a page-column that
    /// carries the tail of a spill started on an earlier page-column: Excel
    /// prints the whole line again there, shifted left by the width already
    /// printed, and clips it at the page-column's edge (issue #1381). `None`
    /// on every cell that paints its own line.
    pub spill_continuation_offset_pt: Option<f64>,
    /// Whether this sheet cell prints nothing and Windows Excel takes it for a
    /// value all the same: it holds the empty string, or stands in a table.
    pub counts_as_value: bool,
    /// Whether this sheet cell's unwrapped line goes on past the last column
    /// of its page, where the page cuts it rather than a cell.
    pub spill_runs_off_page: bool,
    /// Whether the sheet's file states no cell here, so that what the cell
    /// paints is its row's or its column's own.
    pub is_unstated: bool,
    /// Set on each page-column's part of a merged cell whose unwrapped line
    /// crosses a page-column boundary: where this part sits in the whole
    /// merge. The renderer lays the line out across the whole merge, as
    /// Excel does, and prints the part that falls in this cell (issue #631).
    pub merge_window: Option<SheetMergeWindow>,
    /// Set on each printed page's part of a merge down worksheet rows that
    /// crosses the end of a page: where this part sits in the whole merge.
    /// The renderer lays the content out in the whole merge, as Excel does,
    /// and prints what falls in this part (issue #2726).
    pub merge_row_window: Option<SheetMergeRowWindow>,
    /// How far the unwrapped line itself extends, in points, from the cell's
    /// own left gridline to the end of its text, inset included. Set together
    /// with `spill_width`, which is the *reach* the line may paint across —
    /// whole columns, so a short line in a wide reach ends well before the
    /// reach does. Column pagination reads this to decide whether the line
    /// actually crosses a page-column boundary and continues there; `None` on
    /// a cell that paints no unwrapped line, and on table formats that never
    /// spill.
    pub spill_line_extent: Option<SheetLineExtent>,
    /// Vertical alignment of cell content.
    pub vertical_align: Option<CellVerticalAlign>,
    /// Optional cell padding override in points.
    pub padding: Option<Insets>,
    /// Whether the worksheet row this cell sits in carries Excel's
    /// `thickBot="1"` flag. Excel rests every bottom-aligned line of such a
    /// row one sheet point higher than in an unflagged row, whatever the
    /// cell's own bottom border weighs (issue #1545). Never set on
    /// Word/PowerPoint cells.
    pub row_has_thick_bottom: bool,
    /// Whether the worksheet cell carries Excel's `wrapText="1"` alignment
    /// flag. Excel starts a centred line one sheet point further left in a
    /// wrapped cell than in an unwrapped one of the same width and text
    /// (issue #1600); the renderer needs the flag because an unwrapped cell
    /// whose text fits leaves no other trace of it. Never set on
    /// Word/PowerPoint cells.
    pub wraps_text: bool,
    /// A worksheet cell's text turned by its `textRotation`, in degrees
    /// anticlockwise (Excel's 1-90 turn the text up, 91-180 down as -1 to
    /// -90). The text is set on one line and turned with the row sized to
    /// fit. Never set on Word/PowerPoint cells.
    pub text_rotation_deg: Option<f64>,
    /// Whether a worksheet cell counts as something to print, where that is
    /// not what it paints: Excel prints a page for a cell holding an empty
    /// text, and none for a row style's fill alone past the columns its rows
    /// span. `None` on every other cell.
    pub counts_as_printed: Option<bool>,
}

impl Default for TableCell {
    fn default() -> Self {
        Self {
            content: Vec::new(),
            col_span: 1,
            row_span: 1,
            border: None,
            background: None,
            background_alpha: None,
            data_bar: None,
            sparkline: None,
            icon_text: None,
            icon_color: None,
            icon_shading: None,
            icon_seat: None,
            spill_width: None,
            spill_reach_left_pt: None,
            spill_continuation_offset_pt: None,
            counts_as_value: false,
            spill_runs_off_page: false,
            is_unstated: false,
            merge_window: None,
            merge_row_window: None,
            spill_line_extent: None,
            vertical_align: None,
            padding: None,
            row_has_thick_bottom: false,
            wraps_text: false,
            text_rotation_deg: None,
            counts_as_printed: None,
        }
    }
}

/// Cell border specification.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CellBorder {
    pub top: Option<BorderSide>,
    pub bottom: Option<BorderSide>,
    pub left: Option<BorderSide>,
    pub right: Option<BorderSide>,
}

/// Border line style (dash pattern).
///
/// The first block is the cross-format set: Word `w:val` and Excel border
/// styles map onto it, and so do the three DrawingML presets that share its
/// names. The second block exists because DrawingML has more distinct dash
/// rhythms than that set can name — `lgDash` (8w on) and `sysDash` (3w on)
/// are not the same line as `dash` (4w on), and folding them together renders
/// one preset as another (issue #758). Word and Excel never produce them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BorderLineStyle {
    #[default]
    Solid,
    /// DrawingML `dash`.
    Dashed,
    /// DrawingML `dot`.
    Dotted,
    /// DrawingML `dashDot`.
    DashDot,
    /// No DrawingML preset maps here; Word `dotDotDash` and its Excel kin do.
    DashDotDot,
    Double,
    /// The source explicitly disables the outline. Shape codegen preserves
    /// this separately from an omitted stroke, which retains Typst defaults.
    None,
    /// DrawingML `sysDot`.
    SystemDot,
    /// DrawingML `sysDash`.
    SystemDash,
    /// DrawingML `lgDash`.
    LargeDash,
    /// DrawingML `sysDashDot`.
    SystemDashDot,
    /// DrawingML `lgDashDot`.
    LargeDashDot,
    /// DrawingML `sysDashDotDot`.
    SystemDashDotDot,
    /// DrawingML `lgDashDotDot`.
    LargeDashDotDot,
    /// DrawingML `custDash`: dashes and gaps in turn, in hundredths of the
    /// line's width, up to the first pair of zeros.
    Custom([u16; 8]),
}

/// How a stroke turns a corner.
///
/// DrawingML spells this as at most one of `a:round`, `a:bevel` or `a:miter`
/// inside `a:ln`; naming none of them selects `Round`, which is why that is the
/// default here (issue #1090).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineJoin {
    #[default]
    Round,
    Bevel,
    Miter,
}

/// A single border side.
///
/// `join` and `cap` describe a DrawingML `a:ln` and only shape and picture
/// outlines render them; Word and Excel have no corresponding border property,
/// so their sides leave both at the default and their codegen never writes
/// them out.
#[derive(Debug, Clone, PartialEq)]
pub struct BorderSide {
    pub width: f64,
    pub color: Color,
    pub style: BorderLineStyle,
    pub join: LineJoin,
    /// End geometry from `a:ln/@cap`, resolved against the `<a:lnRef>` theme
    /// line. `Flat` is both DrawingML's own default and Typst's, so it is the
    /// only value the codegen leaves unwritten (issue #1682).
    pub cap: LineCap,
}

/// Fractions of the source image cropped away from each edge.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ImageCrop {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl ImageCrop {
    pub fn is_empty(&self) -> bool {
        self.left == 0.0 && self.top == 0.0 && self.right == 0.0 && self.bottom == 0.0
    }
}

/// DrawingML destination offsets, as signed fractions of the picture frame.
/// Positive values inset the source; negative values expand it before clipping.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ImageFillRect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// Picture-frame outline retained separately from image clipping.
#[derive(Debug, Clone)]
pub struct ImageStrokeOutline {
    pub geometry: ImageOutlineGeometry,
    /// DrawingML line-paint opacity, independent of the image's alpha.
    pub opacity: Option<f64>,
    /// The line lies against the frame's outside instead of astride its edge.
    pub is_outside: bool,
}

#[derive(Debug, Clone)]
pub enum ImageOutlineGeometry {
    Rectangle,
    Ellipse,
    RoundedRectangle {
        radius_fraction: f64,
    },
    /// Normalized frame-space paths, before the picture's flip/rotation.
    Path {
        subpaths: Vec<Subpath>,
    },
}

/// One page-column's part of a merged cell that crosses a page-column
/// boundary.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetMergeWindow {
    /// Width of the merge before this part, in points.
    pub offset_pt: f64,
    /// Width of the whole merge, in points.
    pub width_pt: f64,
}

/// One printed page's part of a cell merged down rows that crosses the end of
/// a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetMergeRowWindow {
    /// Height of the merge above this part, in points.
    pub offset_pt: f64,
    /// Height of the whole merge, in points.
    pub height_pt: f64,
    /// Rows of the whole merge.
    pub row_span: u32,
}

/// An encoded image's bytes, shared by its copies: a picture that lies over
/// several printed pages is placed on each of them.
#[derive(Clone, PartialEq, Eq)]
pub struct ImageBytes(std::sync::Arc<EncodedPicture>);

#[derive(PartialEq, Eq)]
struct EncodedPicture {
    data: Vec<u8>,
    /// The bitmap kept beside an SVG for programs that cannot draw it.
    twin: Option<ImageBytes>,
}

impl ImageBytes {
    /// Whether both are copies of one image, without comparing their bytes.
    pub(crate) fn is_same(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }

    /// The same bytes, with the bitmap to draw if they cannot be.
    pub(crate) fn with_twin(&self, twin: Self) -> Self {
        Self(std::sync::Arc::new(EncodedPicture {
            data: self.0.data.clone(),
            twin: Some(twin),
        }))
    }

    pub(crate) fn twin(&self) -> Option<&Self> {
        self.0.twin.as_ref()
    }
}

impl std::fmt::Debug for ImageBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ImageBytes({} bytes)", self.0.data.len())
    }
}

impl std::ops::Deref for ImageBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0.data
    }
}

impl From<Vec<u8>> for ImageBytes {
    fn from(data: Vec<u8>) -> Self {
        Self(std::sync::Arc::new(EncodedPicture { data, twin: None }))
    }
}

impl PartialEq<Vec<u8>> for ImageBytes {
    fn eq(&self, other: &Vec<u8>) -> bool {
        self.0.data == *other
    }
}

/// Image data.
#[derive(Debug, Clone)]
pub struct ImageData {
    pub data: ImageBytes,
    /// Clockwise rotation in degrees about the image's centre: the picture's
    /// own `a:xfrm/@rot`, composed with the angle of any rotated ancestor
    /// `<p:grpSp>` in PPTX. `None` means upright (issues #682, #895, #1366).
    pub rotation_deg: Option<f64>,
    /// Mirror a fixed PPTX picture left-to-right across its frame's vertical
    /// axis. PPTX stores this as `a:xfrm/@flipH`; the frame is flipped after
    /// source crop and geometry clipping, before its rotation (issue #1017).
    pub flip_h: bool,
    /// Mirror a fixed PPTX picture top-to-bottom across its frame's horizontal
    /// axis (`a:xfrm/@flipV`; issue #1017).
    pub flip_v: bool,
    pub format: ImageFormat,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub crop: Option<ImageCrop>,
    /// Optional border stroke around the image.
    pub stroke: Option<BorderSide>,
    /// Fixed-frame outline; absent means a rectangular picture border.
    pub stroke_outline: Option<ImageStrokeOutline>,
    /// Horizontal placement inherited from the containing paragraph
    /// (flow documents); None renders at the flow default (left).
    pub alignment: Option<Alignment>,
    /// Clip geometry from the picture's `<a:prstGeom>` (crop to shape).
    pub clip_shape: Option<ImageClipShape>,
    /// Stretch the cropped source into this rectangle before shape clipping.
    pub fill_rect: Option<ImageFillRect>,
    /// Outer shadow effect (`a:effectLst/a:outerShdw` on `p:pic`).
    pub shadow: Option<Shadow>,
    /// Vertical gaps declared by the containing paragraph's `w:spacing`
    /// (flow documents). Word advances a picture paragraph by the picture
    /// plus these, so they have to survive the paragraph being dropped.
    pub paragraph_spacing: Option<ImageParagraphSpacing>,
    /// Horizontal indents declared by the containing paragraph's `w:ind`
    /// (flow documents). A picture is a glyph-like inline object, so it starts
    /// where that paragraph's line of text would.
    pub paragraph_indent: Option<ImageParagraphIndent>,
}

impl ImageData {
    /// The whole picture, upright and undecorated.
    pub(crate) fn plain(data: ImageBytes, format: ImageFormat) -> Self {
        Self {
            data,
            rotation_deg: None,
            flip_h: false,
            flip_v: false,
            format,
            width: None,
            height: None,
            crop: None,
            stroke: None,
            stroke_outline: None,
            alignment: None,
            clip_shape: None,
            fill_rect: None,
            shadow: None,
            paragraph_spacing: None,
            paragraph_indent: None,
        }
    }
}

/// The `w:ind` of the paragraph that held an inline picture, in points.
///
/// `first_line` is signed: a hanging indent is a negative first line, as in
/// [`ParagraphStyle::indent_first_line`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ImageParagraphIndent {
    pub left: f64,
    pub right: f64,
    pub first_line: f64,
}

/// The `w:spacing` of the paragraph that held an inline picture, in points.
///
/// Kept apart from [`ImageData::alignment`] because a group of pictures in one
/// paragraph shares a single gap above and below rather than one per picture.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ImageParagraphSpacing {
    pub before: Option<f64>,
    pub after: Option<f64>,
}

/// Supported **preset** picture clip geometries (PowerPoint "crop to shape").
///
/// A custom `a:custGeom` crop is baked into the image's alpha channel instead
/// and never reaches this enum, so it needs no variant here (issue #872).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImageClipShape {
    /// Rounded rectangle with the corner radius as a fraction of the
    /// shorter side (PowerPoint's roundRect `adj`, default 1/6 ≈ 0.1667).
    RoundedRect(f64),
    Ellipse,
}

/// Supported image formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Bmp,
    Tiff,
    Svg,
}

impl ImageFormat {
    /// Return the file extension for this image format.
    pub fn extension(&self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Svg => "svg",
        }
    }
}

/// A node in a SmartArt diagram with hierarchy depth.
#[derive(Debug, Clone, PartialEq)]
pub struct SmartArtNode {
    /// The text content of this node.
    pub text: String,
    /// Depth in the hierarchy (0 = top-level node).
    pub depth: usize,
}

/// SmartArt diagram content extracted from a presentation.
///
/// Contains nodes extracted from the SmartArt data model with hierarchy
/// information derived from the connection list.
/// Rendered as an indented tree or numbered steps since full SmartArt
/// layout engines are not feasible in a pure-Rust converter.
#[derive(Debug, Clone)]
pub struct SmartArt {
    /// Nodes extracted from SmartArt data points with hierarchy depth.
    pub items: Vec<SmartArtNode>,
}

/// A single stop in a gradient fill.
#[derive(Debug, Clone, PartialEq)]
pub struct GradientStop {
    /// Position along the gradient axis, from 0.0 (start) to 1.0 (end).
    pub position: f64,
    /// Color at this stop.
    pub color: Color,
    /// Opacity at this stop, 0.0 to 1.0; `None` is opaque.
    pub alpha: Option<f64>,
}

/// What a gradient spreads outwards as (`a:path/@path`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientPathShape {
    Circle,
    Rectangle,
    /// The outline it fills.
    Shape,
}

/// A gradient running from a focus to the edge of its box. Rectangles are
/// left, top, right and bottom as shares of the filled box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientPath {
    pub shape: GradientPathShape,
    /// Where the first stop lies (`a:fillToRect`).
    pub focus: [f64; 4],
    /// Where the last stop lies (`a:tileRect`).
    pub bounds: [f64; 4],
}

/// A linear gradient fill, or one that spreads from a focus.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GradientFill {
    /// Gradient color stops, ordered by position.
    pub stops: Vec<GradientStop>,
    /// Angle of the linear gradient in degrees (0 = left-to-right, 90 = top-to-bottom).
    pub angle: f64,
    /// Set for a gradient that spreads from a focus; `angle` is then unused.
    pub path: Option<GradientPath>,
    /// The way from one colour to the other eases in and out and is mixed as
    /// light, as PowerPoint draws a plain two-colour gradient.
    pub eased: bool,
    /// How a linear gradient lies on its shape, until [`Self::laid_out`].
    pub axis: LinearAxis,
    /// The part of a linear gradient the fill shows, where it is not all.
    pub window: Option<(f64, f64)>,
}

/// What `<a:lin>` and `<a:tileRect>` say besides the angle.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LinearAxis {
    /// The angle is measured on a square, which is then stretched.
    pub scaled: bool,
    /// How far the gradient's box lies inside the shape's, from the left, top,
    /// right and bottom, as shares of it.
    pub insets: [f64; 4],
    /// The gradient keeps to the page's own directions when its shape is
    /// turned or flipped (`rotWithShape="0"`).
    pub keeps_to_page: bool,
}

impl GradientFill {
    /// The gradient on a fill of that size.
    pub fn laid_out(self, width: f64, height: f64) -> Self {
        let LinearAxis { scaled, insets, .. } = self.axis;
        if self.axis == LinearAxis::default()
            || self.path.is_some()
            || !(width > 0.0 && height > 0.0)
        {
            return self;
        }
        let [left, top, right, bottom] = insets;
        let (tile_width, tile_height) =
            (width * (1.0 - left - right), height * (1.0 - top - bottom));
        let (mut sin, mut cos) = self.angle.to_radians().sin_cos();
        if scaled {
            (sin, cos) = (sin * tile_width, cos * tile_height);
            let length: f64 = sin.hypot(cos);
            (sin, cos) = (sin / length, cos / length);
        }
        let tile_reach: f64 = (tile_width * cos).abs() + (tile_height * sin).abs();
        let has_tile: bool = tile_width > 0.0 && tile_height > 0.0 && insets != [0.0; 4];
        let window = has_tile.then(|| {
            let reach: f64 = (width * cos).abs() + (height * sin).abs();
            // From the middle of the gradient's box to the middle of the fill.
            let shift: f64 =
                width * (right - left) / 2.0 * cos + height * (bottom - top) / 2.0 * sin;
            (
                0.5 + (shift - reach / 2.0) / tile_reach,
                0.5 + (shift + reach / 2.0) / tile_reach,
            )
        });
        Self {
            angle: if scaled {
                sin.atan2(cos).to_degrees().rem_euclid(360.0)
            } else {
                self.angle
            },
            axis: LinearAxis::default(),
            window,
            ..self
        }
    }
}

/// One of the preset DrawingML patterns from `ST_PresetPatternVal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternPreset {
    Percent5,
    Percent10,
    Percent20,
    Percent25,
    Percent30,
    Percent40,
    Percent50,
    Percent60,
    Percent70,
    Percent75,
    Percent80,
    Percent90,
    Horizontal,
    Vertical,
    LightHorizontal,
    LightVertical,
    DarkHorizontal,
    DarkVertical,
    NarrowHorizontal,
    NarrowVertical,
    DashedHorizontal,
    DashedVertical,
    Cross,
    DownwardDiagonal,
    UpwardDiagonal,
    LightDownwardDiagonal,
    LightUpwardDiagonal,
    DarkDownwardDiagonal,
    DarkUpwardDiagonal,
    WideDownwardDiagonal,
    WideUpwardDiagonal,
    DashedDownwardDiagonal,
    DashedUpwardDiagonal,
    DiagonalCross,
    SmallCheck,
    LargeCheck,
    SmallGrid,
    LargeGrid,
    DotGrid,
    SmallConfetti,
    LargeConfetti,
    HorizontalBrick,
    DiagonalBrick,
    SolidDiamond,
    OpenDiamond,
    DottedDiamond,
    Plaid,
    Sphere,
    Weave,
    Divot,
    Shingle,
    Wave,
    Trellis,
    ZigZag,
}

impl PatternPreset {
    /// Every preset defined by DrawingML's `ST_PresetPatternVal`.
    pub const ALL: [Self; 54] = [
        Self::Percent5,
        Self::Percent10,
        Self::Percent20,
        Self::Percent25,
        Self::Percent30,
        Self::Percent40,
        Self::Percent50,
        Self::Percent60,
        Self::Percent70,
        Self::Percent75,
        Self::Percent80,
        Self::Percent90,
        Self::Horizontal,
        Self::Vertical,
        Self::LightHorizontal,
        Self::LightVertical,
        Self::DarkHorizontal,
        Self::DarkVertical,
        Self::NarrowHorizontal,
        Self::NarrowVertical,
        Self::DashedHorizontal,
        Self::DashedVertical,
        Self::Cross,
        Self::DownwardDiagonal,
        Self::UpwardDiagonal,
        Self::LightDownwardDiagonal,
        Self::LightUpwardDiagonal,
        Self::DarkDownwardDiagonal,
        Self::DarkUpwardDiagonal,
        Self::WideDownwardDiagonal,
        Self::WideUpwardDiagonal,
        Self::DashedDownwardDiagonal,
        Self::DashedUpwardDiagonal,
        Self::DiagonalCross,
        Self::SmallCheck,
        Self::LargeCheck,
        Self::SmallGrid,
        Self::LargeGrid,
        Self::DotGrid,
        Self::SmallConfetti,
        Self::LargeConfetti,
        Self::HorizontalBrick,
        Self::DiagonalBrick,
        Self::SolidDiamond,
        Self::OpenDiamond,
        Self::DottedDiamond,
        Self::Plaid,
        Self::Sphere,
        Self::Weave,
        Self::Divot,
        Self::Shingle,
        Self::Wave,
        Self::Trellis,
        Self::ZigZag,
    ];

    /// Parse the serialized value of DrawingML's `ST_PresetPatternVal`.
    pub(crate) fn from_ooxml(value: &str) -> Option<Self> {
        Some(match value {
            "pct5" => Self::Percent5,
            "pct10" => Self::Percent10,
            "pct20" => Self::Percent20,
            "pct25" => Self::Percent25,
            "pct30" => Self::Percent30,
            "pct40" => Self::Percent40,
            "pct50" => Self::Percent50,
            "pct60" => Self::Percent60,
            "pct70" => Self::Percent70,
            "pct75" => Self::Percent75,
            "pct80" => Self::Percent80,
            "pct90" => Self::Percent90,
            "horz" => Self::Horizontal,
            "vert" => Self::Vertical,
            "ltHorz" => Self::LightHorizontal,
            "ltVert" => Self::LightVertical,
            "dkHorz" => Self::DarkHorizontal,
            "dkVert" => Self::DarkVertical,
            "narHorz" => Self::NarrowHorizontal,
            "narVert" => Self::NarrowVertical,
            "dashHorz" => Self::DashedHorizontal,
            "dashVert" => Self::DashedVertical,
            "cross" => Self::Cross,
            "dnDiag" => Self::DownwardDiagonal,
            "upDiag" => Self::UpwardDiagonal,
            "ltDnDiag" => Self::LightDownwardDiagonal,
            "ltUpDiag" => Self::LightUpwardDiagonal,
            "dkDnDiag" => Self::DarkDownwardDiagonal,
            "dkUpDiag" => Self::DarkUpwardDiagonal,
            "wdDnDiag" => Self::WideDownwardDiagonal,
            "wdUpDiag" => Self::WideUpwardDiagonal,
            "dashDnDiag" => Self::DashedDownwardDiagonal,
            "dashUpDiag" => Self::DashedUpwardDiagonal,
            "diagCross" => Self::DiagonalCross,
            "smCheck" => Self::SmallCheck,
            "lgCheck" => Self::LargeCheck,
            "smGrid" => Self::SmallGrid,
            "lgGrid" => Self::LargeGrid,
            "dotGrid" => Self::DotGrid,
            "smConfetti" => Self::SmallConfetti,
            "lgConfetti" => Self::LargeConfetti,
            "horzBrick" => Self::HorizontalBrick,
            "diagBrick" => Self::DiagonalBrick,
            "solidDmnd" => Self::SolidDiamond,
            "openDmnd" => Self::OpenDiamond,
            "dotDmnd" => Self::DottedDiamond,
            "plaid" => Self::Plaid,
            "sphere" => Self::Sphere,
            "weave" => Self::Weave,
            "divot" => Self::Divot,
            "shingle" => Self::Shingle,
            "wave" => Self::Wave,
            "trellis" => Self::Trellis,
            "zigZag" => Self::ZigZag,
            _ => return None,
        })
    }
}

/// A DrawingML preset pattern with foreground and background colors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatternFill {
    pub preset: PatternPreset,
    pub foreground: Color,
    pub background: Color,
    /// Where on its page the filled box lies, for a pattern printed as
    /// PowerPoint's bitmap, which keeps to the page; `None` for one drawn.
    pub page_origin: Option<(f64, f64)>,
}

/// An outer shadow effect on a shape.
#[derive(Debug, Clone)]
pub struct Shadow {
    /// Blur radius in points.
    pub blur_radius: f64,
    /// Distance from the shape in points.
    pub distance: f64,
    /// Direction angle in degrees (0 = right, 90 = down, 180 = left, 270 = up).
    pub direction: f64,
    /// Shadow color.
    pub color: Color,
    /// Opacity from 0.0 (fully transparent) to 1.0 (fully opaque).
    pub opacity: f64,
}

/// What a chart axis, gridline, or marker declares for its outline.
///
/// The three states distinguish an absent declaration, explicit suppression,
/// and stated styling, as for [`ChartAreaOutline`]. Axes/gridlines use their
/// automatic stroke when undeclared; markers default to no outline. Absent
/// optional gridlines are also suppressed.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ChartLine {
    /// The part states no `<a:ln>`; axes/gridlines use their automatic stroke,
    /// while markers retain their default of no outline.
    #[default]
    Automatic,
    /// Draw nothing: the line declares `<a:noFill/>`, or its optional
    /// chart element (such as major gridlines) is absent.
    Suppressed,
    /// A stated line. An omitted width or colour keeps its automatic value.
    Explicit {
        width_pt: Option<f64>,
        color: Option<Color>,
        /// Opacity from `<a:alpha>`: 0.0 is transparent and 1.0 is opaque.
        /// `None` keeps the line opaque.
        alpha: Option<f64>,
    },
}

/// Basic geometric shape.
#[derive(Debug, Clone)]
pub struct Shape {
    pub kind: ShapeKind,
    pub fill: Option<Color>,
    /// Gradient fill for the shape (takes precedence over solid fill when present).
    pub gradient_fill: Option<GradientFill>,
    /// DrawingML preset pattern fill (takes precedence over gradient and solid fills).
    pub pattern_fill: Option<PatternFill>,
    pub stroke: Option<BorderSide>,
    /// Rotation angle in degrees (clockwise).
    pub rotation_deg: Option<f64>,
    /// Fill opacity from 0.0 (fully transparent) to 1.0 (fully opaque). It
    /// scales a solid fill and every stop of a gradient fill alike.
    pub opacity: Option<f64>,
    /// Outline opacity from the line paint's `<a:alpha>`, independent of the
    /// fill's. `None` keeps the outline opaque.
    pub stroke_opacity: Option<f64>,
    /// A gradient that paints the outline, over the box round it, line
    /// included. `stroke` then holds its first colour.
    pub stroke_gradient: Option<Box<GradientFill>>,
    /// Outer shadow effect.
    pub shadow: Option<Shadow>,
}

/// Shape types.
#[derive(Debug, Clone)]
pub enum ShapeKind {
    Rectangle,
    Ellipse,
    /// Straight line from `(x1,y1)` to `(x2,y2)` in points, relative to element's top-left.
    Line {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        head_end: ArrowHead,
        tail_end: ArrowHead,
    },
    /// Multi-segment polyline in points, relative to element's top-left.
    Polyline {
        points: Vec<(f64, f64)>,
        head_end: ArrowHead,
        tail_end: ArrowHead,
    },
    /// Rectangle with rounded corners. `radius_fraction` is relative to `min(width, height)`.
    RoundedRectangle {
        radius_fraction: f64,
    },
    /// Arbitrary polygon defined by vertices normalized to 0.0–1.0 relative to the bounding box.
    Polygon {
        vertices: Vec<(f64, f64)>,
    },
    /// Several subpaths filled as one path under the even-odd rule, so an
    /// inner boundary carves a hole rather than painting solid.
    ///
    /// This is what a DrawingML `a:custGeom` is: its `a:pathLst` may hold
    /// separate `a:path` elements, and one `a:path` may hold several subpaths.
    /// Vertices are normalized to 0.0-1.0 of the bounding box, like
    /// [`ShapeKind::Polygon`] (issue #870).
    Path {
        subpaths: Vec<Subpath>,
    },
}

/// One outline of a custom geometry.
///
/// Vertices are normalized to 0.0-1.0 of the shape's bounding box.
#[derive(Debug, Clone, PartialEq)]
pub struct Subpath {
    pub vertices: Vec<(f64, f64)>,
    /// Whether `a:close` ended the outline, so its stroke joins the last
    /// vertex back to the first. An open polyline must not be closed: the
    /// elbow connectors of the deck on issue #1205 are three-segment
    /// `moveTo lnTo lnTo lnTo` paths, and closing them draws a diagonal the
    /// deck never declared. A fill still treats an open outline as closed,
    /// which is what PowerPoint does.
    pub closed: bool,
}

impl Subpath {
    /// An outline that returns to its own start.
    pub fn closed_outline(vertices: Vec<(f64, f64)>) -> Self {
        Self {
            vertices,
            closed: true,
        }
    }

    /// An outline that stops at its last vertex.
    pub fn open_outline(vertices: Vec<(f64, f64)>) -> Self {
        Self {
            vertices,
            closed: false,
        }
    }

    /// A closed outline needs three vertices to enclose an area; an open one
    /// draws a line from two.
    pub(crate) fn encloses_or_draws(&self) -> bool {
        let needed: usize = if self.closed { 3 } else { 2 };
        self.vertices.len() >= needed
    }
}

/// Arrowhead decoration on a line endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArrowHead {
    #[default]
    None,
    Triangle,
    /// An end drawn at the type and size its `a:headEnd`/`a:tailEnd` states.
    Sized(LineEnd),
}

/// The outline of a sized line end (`a:tailEnd/@type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEndKind {
    Triangle,
    Stealth,
    Diamond,
    Oval,
    Arrow,
}

/// A line end with its `w` and `len`, as multiples of the line width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineEnd {
    pub kind: LineEndKind,
    pub width: u8,
    pub length: u8,
}

#[cfg(test)]
#[path = "elements_tests.rs"]
mod tests;
