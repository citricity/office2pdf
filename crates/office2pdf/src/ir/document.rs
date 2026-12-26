use super::effects::EffectedElement;
use super::elements::Block;
use super::style::StyleSheet;

/// Top-level document model produced by parsers and consumed by the renderer.
#[derive(Debug, Clone)]
pub struct Document {
    pub metadata: Metadata,
    pub pages: Vec<Page>,
    pub styles: StyleSheet,
}

/// Document metadata extracted from OOXML `docProps/core.xml` (Dublin Core).
#[derive(Debug, Clone, Default)]
pub struct Metadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub description: Option<String>,
    pub created: Option<String>,
    pub modified: Option<String>,
}

/// A page in the document — variant depends on source format.
#[derive(Debug, Clone)]
pub enum Page {
    /// DOCX: flowing text pages.
    Flow(FlowPage),
    /// DOCX: a section that begins at the current page position instead of
    /// forcing a new page (`w:sectPr/w:type="continuous"`).
    FlowContinuous(FlowPage),
    /// PPTX: fixed coordinate pages.
    Fixed(FixedPage),
    /// XLSX: spreadsheet sheet pages.
    Sheet(SheetPage),
}

/// Where Excel's A4/Letter mapping prints a sheet page laid out on other
/// paper (`SheetPage::paper_map`).
#[derive(Debug, Clone, Copy)]
pub struct PaperMap {
    /// The paper the page prints on.
    pub paper: PageSize,
    /// What the page is shrunk by: a whole percentage (0.10 to 1.0), floored,
    /// that Excel works out from the margins along the long side as the file
    /// states them, not from the whole points the page is laid out with.
    pub scale: f64,
}

/// Page dimensions.
#[derive(Debug, Clone, Copy)]
pub struct PageSize {
    /// Width in points (1 pt = 1/72 inch).
    pub width: f64,
    /// Height in points.
    pub height: f64,
}

impl Default for PageSize {
    fn default() -> Self {
        Self {
            width: crate::defaults::A4_WIDTH_PT,
            height: crate::defaults::A4_HEIGHT_PT,
        }
    }
}

/// Page margins in points.
#[derive(Debug, Clone, Copy)]
pub struct Margins {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

impl Default for Margins {
    fn default() -> Self {
        Self {
            top: crate::defaults::DEFAULT_MARGIN_PT,
            bottom: crate::defaults::DEFAULT_MARGIN_PT,
            left: crate::defaults::DEFAULT_MARGIN_PT,
            right: crate::defaults::DEFAULT_MARGIN_PT,
        }
    }
}

/// Column layout configuration for multi-column sections.
#[derive(Debug, Clone)]
pub struct ColumnLayout {
    /// Number of columns (must be >= 2 for multi-column layout).
    pub num_columns: u32,
    /// Spacing between columns in points (gutter width).
    pub spacing: f64,
    /// Optional per-column widths in points. When `None`, columns are equal width.
    pub column_widths: Option<Vec<f64>>,
    /// Whether Word's `<w:cols w:sep="true"/>` requests rules between columns.
    pub has_separator: bool,
}

/// A flowing-content page (DOCX).
#[derive(Debug, Clone)]
pub struct FlowPage {
    pub size: PageSize,
    pub margins: Margins,
    pub content: Vec<Block>,
    pub header: Option<super::elements::HeaderFooter>,
    pub footer: Option<super::elements::HeaderFooter>,
    /// The header this section's **first** page takes, where `<w:titlePg/>`
    /// asks for one. `None` means every page takes [`FlowPage::header`]
    /// (issue #846); an empty story means page one has no header
    /// (issue #2224).
    pub first_header: Option<super::elements::HeaderFooter>,
    /// The footer this section's first page takes, under the same rule.
    pub first_footer: Option<super::elements::HeaderFooter>,
    /// Optional multi-column layout for the page.
    pub columns: Option<ColumnLayout>,
    /// Word document-grid line pitch in points (`w:docGrid w:linePitch`),
    /// present whenever the section carries a `w:docGrid` at all. That bare
    /// presence marks the file as authored in an East Asian Word edition,
    /// which is what decides the default tab stop (issue #393).
    pub line_grid_pitch: Option<f64>,
    /// Whether that grid snaps body lines to the pitch. Only a `w:docGrid
    /// w:type` of `lines`, `linesAndChars`, or `snapToChars` does; the
    /// `default` type an omitted attribute implies declares a pitch that Word
    /// then ignores for layout (issue #518).
    pub line_grid_snaps_lines: bool,
    /// Section page numbering (`w:sectPr/w:pgNumType`): where the counter
    /// restarts, and which numerals a `PAGE` field renders. `None` when the
    /// section declares nothing and simply continues.
    pub page_numbering: Option<PageNumbering>,
    /// Section page decorations from `w:sectPr/w:pgBorders`.
    pub page_borders: Option<PageBorders>,
    /// Section margin labels from `w:sectPr/w:lnNumType`.
    pub line_numbering: Option<LineNumbering>,
    /// Body alignment within each section page’s text area; None means top.
    pub vertical_alignment: Option<PageVerticalAlignment>,
}

/// Word's section line-numbering policy; distances are in points.
#[derive(Debug, Clone, PartialEq)]
pub struct LineNumbering {
    /// A zero interval disables margin numbers.
    pub count_by: u32,
    /// Word's zero-based start offset: 0 displays 1 on the first line.
    pub start: i32,
    pub distance: Option<f64>,
    pub restart: LineNumberRestart,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LineNumberRestart {
    #[default]
    NewPage,
    NewSection,
    Continuous,
}

/// Line-based page borders. Art borders are not represented as line strokes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageBorders {
    pub edges: super::elements::CellBorder,
    pub spacing: super::elements::Insets,
    /// False measures outward from the section's text margins.
    pub offset_from_page: bool,
    pub display: PageBorderDisplay,
    pub behind_text: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PageBorderDisplay {
    #[default]
    AllPages,
    FirstPage,
    NotFirstPage,
}

/// A section's `w:pgNumType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageNumbering {
    /// `w:start`: the number this section's first page takes. `None` continues
    /// from the previous section.
    pub start: Option<u32>,
    /// `w:fmt`: the numerals a `PAGE` field renders in.
    pub format: PageNumberFormat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageNumberFormat {
    #[default]
    Decimal,
    LowerRoman,
    UpperRoman,
    LowerLetter,
    UpperLetter,
}

impl PageNumberFormat {
    /// The Typst numbering pattern that renders this format.
    pub fn typst_pattern(self) -> &'static str {
        match self {
            PageNumberFormat::Decimal => "1",
            PageNumberFormat::LowerRoman => "i",
            PageNumberFormat::UpperRoman => "I",
            PageNumberFormat::LowerLetter => "a",
            PageNumberFormat::UpperLetter => "A",
        }
    }
}

/// A fixed-layout page (PPTX slides).
#[derive(Debug, Clone)]
pub struct FixedPage {
    pub size: PageSize,
    pub elements: Vec<FixedElement>,
    /// Optional background color for the page.
    pub background_color: Option<super::style::Color>,
    /// Optional gradient background (takes precedence over `background_color` when present).
    pub background_gradient: Option<super::elements::GradientFill>,
    /// Clickable areas over the page, such as a slide shape's click action.
    /// They paint nothing.
    pub links: Vec<LinkArea>,
}

/// A clickable rectangle on a fixed page, in points from the page's top-left.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkArea {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub target: super::elements::LinkTarget,
}

/// An element with fixed position on a page.
#[derive(Debug, Clone)]
pub struct FixedElement {
    /// X position in points from left edge.
    pub x: f64,
    /// Y position in points from top edge.
    pub y: f64,
    /// Width in points.
    pub width: f64,
    /// Height in points.
    pub height: f64,
    /// The content of this element.
    pub kind: FixedElementKind,
}

/// Types of fixed-position elements.
#[derive(Debug, Clone)]
pub enum FixedElementKind {
    TextBox(super::elements::TextBoxData),
    Image(super::elements::ImageData),
    Shape(super::elements::Shape),
    Table(super::elements::Table),
    SmartArt(super::elements::SmartArt),
    /// Boxed: `Chart` is much the largest variant, and carrying it inline
    /// made every `FixedElement` pay for it (clippy's
    /// `large_enum_variant`).
    Chart(Box<super::elements::Chart>),
    /// An element drawn turned, sheared or squashed.
    Projected(Box<ProjectedElement>),
    /// WordArt: a text box whose text is fitted to a warp.
    Warped(Box<WarpedText>),
    /// A shape or picture with a glow, a reflection and the like.
    Effected(Box<EffectedElement>),
}

/// A text box and the warp its text is fitted to: an `a:prstTxWarp`, or the shape
/// of old-style (VML) WordArt.
#[derive(Debug, Clone)]
pub struct WarpedText {
    /// The text box, with neither fill nor turn of its own.
    pub element: FixedElement,
    /// The `prst` name, such as `textArchUp`, also for the VML shape like it. VML's
    /// own are `vmlInflateTop` and `vmlInflateBottom`.
    pub preset: String,
    /// The `a:avLst` values by name, or those a VML `adj` comes to.
    pub adjustments: Vec<(String, f64)>,
    /// `fromWordArt="1"`, and VML shapes along a curve: text along a curve is as large as the curve holds.
    pub fills_track: bool,
    /// Clockwise turn of the whole box about its centre.
    pub rotation_deg: f64,
    /// How a 3-D camera shows the letters, as in [`ProjectedElement::matrix`]
    /// about their middle.
    pub camera: Option<[f64; 4]>,
    /// Set for Word's old-style WordArt, which is fitted by rules of its own.
    pub word_art: Option<WordArtSetting>,
}

/// How Word fits and places its old-style WordArt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordArtSetting {
    pub fit: WordFit,
    /// Where it is aligned across and down its page. Ink that a turn takes past
    /// the shape's box is then aligned along with the box.
    pub horizontal_align: Option<super::elements::FrameAlign>,
    pub vertical_align: Option<super::elements::FrameAlign>,
}

/// What of a text Word stretches to the shape of its old-style WordArt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordFit {
    /// The lines: as wide as the widest one's advances, and from one em less the
    /// font's descent above the first baseline to its descent below the last.
    Lines,
    /// The ink alone (`v:textpath/@trim`).
    Ink,
}

/// What a [`ProjectedElement`]'s matrix leaves in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectionPivot {
    /// The centre of the element's box.
    Frame,
    /// The centre of the block its text fills inside the box.
    Text,
}

/// An element under a linear map, as a slide's 3-D camera shows it.
#[derive(Debug, Clone)]
pub struct ProjectedElement {
    /// The element itself. Its size is laid out; its position is not used.
    pub element: FixedElement,
    /// `[xx, xy, yx, yy]`, y running down: a point `(x, y)` from the pivot
    /// lands at `(xx·x + xy·y, yx·x + yy·y)`.
    pub matrix: [f64; 4],
    pub pivot: ProjectionPivot,
    /// Clockwise turn of the whole box about its centre, after the matrix.
    pub rotation_deg: f64,
}

/// A spreadsheet sheet page (XLSX sheets).
#[derive(Debug, Clone)]
pub struct SheetPage {
    pub name: String,
    pub size: PageSize,
    pub margins: Margins,
    pub table: super::elements::Table,
    pub header: Option<super::elements::HeaderFooter>,
    pub footer: Option<super::elements::HeaderFooter>,
    /// The first-page and even-page headers and footers Excel prints in place
    /// of `header` and `footer` (`differentFirst`, `differentOddEven`).
    /// `None` when the sheet sets neither flag.
    pub header_footer_variants: Option<Box<SheetHeaderFooterVariants>>,
    /// Charts drawn on this sheet.
    pub charts: Vec<SheetChart>,
    /// Drawing images anchored within this sheet.
    pub images: Vec<SheetImage>,
    /// Drawing text boxes anchored within this sheet.
    pub text_boxes: Vec<SheetTextBox>,
    /// Drawing shapes with no text of their own anchored within this sheet.
    pub shapes: Vec<SheetShape>,
    /// The paper Excel's "Scale content for A4 or 8.5 x 11" paper sizes"
    /// (`MapPaperSize`) prints this page on, when that differs from `size`.
    /// The page is laid out on `size` and shrunk onto this paper afterwards
    /// (`render::excel_paper_map`). `None` prints on `size`.
    pub paper_map: Option<PaperMap>,
}

impl SheetPage {
    /// Every header and footer story the page may print: `header`, `footer`
    /// and their first-page and even-page variants.
    pub fn header_footer_stories(&self) -> impl Iterator<Item = &super::elements::HeaderFooter> {
        let variants = self.header_footer_variants.as_deref();
        let first = variants.and_then(|variants| variants.first.as_ref());
        let even = variants.and_then(|variants| variants.even.as_ref());
        [self.header.as_ref(), self.footer.as_ref()]
            .into_iter()
            .chain(first.into_iter().flat_map(SheetMarginals::stories))
            .chain(even.into_iter().flat_map(SheetMarginals::stories))
            .flatten()
    }

    /// Mutable access to every story of [`Self::header_footer_stories`].
    pub fn header_footer_stories_mut(
        &mut self,
    ) -> impl Iterator<Item = &mut super::elements::HeaderFooter> {
        let (first, even) = match self.header_footer_variants.as_deref_mut() {
            Some(variants) => (variants.first.as_mut(), variants.even.as_mut()),
            None => (None, None),
        };
        [self.header.as_mut(), self.footer.as_mut()]
            .into_iter()
            .chain(first.into_iter().flat_map(SheetMarginals::stories_mut))
            .chain(even.into_iter().flat_map(SheetMarginals::stories_mut))
            .flatten()
    }
}

/// Excel's header and footer variants for some pages of a sheet.
///
/// A page uses the first variant that applies to it: `first` on the first
/// page of the document, then `even` on an even-numbered page, otherwise the
/// sheet page's own `header` and `footer`. Excel numbers the pages of a
/// workbook export on from sheet to sheet, so a later sheet's first page is
/// not "first" (native Windows Excel export, `differentFirst` on the second
/// of two sheets).
#[derive(Debug, Clone, Default)]
pub struct SheetHeaderFooterVariants {
    /// With `differentFirst`: the first page's header and footer.
    pub first: Option<SheetMarginals>,
    /// With `differentOddEven`: the even pages' header and footer.
    pub even: Option<SheetMarginals>,
}

/// One header and footer pair; either may be absent (prints nothing).
#[derive(Debug, Clone, Default)]
pub struct SheetMarginals {
    pub header: Option<super::elements::HeaderFooter>,
    pub footer: Option<super::elements::HeaderFooter>,
}

impl SheetMarginals {
    fn stories(&self) -> [Option<&super::elements::HeaderFooter>; 2] {
        [self.header.as_ref(), self.footer.as_ref()]
    }

    fn stories_mut(&mut self) -> [Option<&mut super::elements::HeaderFooter>; 2] {
        [self.header.as_mut(), self.footer.as_mut()]
    }
}

/// A worksheet drawing shape anchored to a sheet row: a DrawingML
/// `xdr:cxnSp` connector or a text-less `xdr:sp`, such as the line
/// separators Excel draws between charts (issue #1566).
#[derive(Debug, Clone)]
pub struct SheetShape {
    /// 1-indexed anchor row. Used only to order drawings deterministically;
    /// placement comes from `x_offset_pt`/`y_offset_pt` (issue #474).
    pub anchor_row: u32,
    /// Horizontal offset of the anchor from the sheet's left edge, points.
    pub x_offset_pt: f64,
    /// Vertical offset of the anchor from the sheet's content top, points.
    pub y_offset_pt: f64,
    /// Anchor width in points; a vertical line's is zero.
    pub width: f64,
    /// Anchor height in points; a horizontal line's is zero.
    pub height: f64,
    /// The geometry and paint, with line coordinates in points relative to
    /// the anchor's top-left corner.
    pub shape: super::elements::Shape,
    /// The page-column window the shape is clipped to, as for
    /// [`SheetImage::clip_window`]. `None` draws it unclipped.
    pub clip_window: Option<SheetClipWindow>,
}

/// A chart drawn on a worksheet.
#[derive(Debug, Clone)]
pub struct SheetChart {
    /// 1-indexed anchor row. Orders drawings deterministically; `u32::MAX`
    /// marks a chart that no drawing anchors.
    pub anchor_row: u32,
    /// Where the drawing anchor puts the chart, in points from the sheet's
    /// content origin. `None` for a chart no drawing anchors, which flows
    /// after the grid instead.
    pub placement: Option<SheetChartPlacement>,
    pub chart: super::elements::Chart,
}

/// The absolute placement a worksheet drawing anchor gives a chart.
///
/// Excel floats an anchored chart over the cells at worksheet coordinates and
/// sizes it to the anchor, exactly as it does a picture or a text box (issues
/// #459, #474). Flowing charts between row segments instead drew the reported
/// workbook's chart above the grid at an intrinsic size, leaving the band its
/// anchor reserves empty (issue #982).
#[derive(Debug, Clone, Copy)]
pub struct SheetChartPlacement {
    /// Horizontal offset of the anchor from the sheet's left edge, points.
    pub x_offset_pt: f64,
    /// Vertical offset of the anchor from the sheet's content top, points.
    pub y_offset_pt: f64,
    /// Width in points, from the columns the anchor spans, before
    /// `print_scale`.
    pub width: f64,
    /// Height in points, from the rows the anchor spans, before `print_scale`.
    pub height: f64,
    /// The fit-to-page scale the sheet prints at, applied to the drawing whole.
    /// `1.0` for a sheet that prints at full size.
    ///
    /// Excel scales a printed sheet whole, drawings included, so the chart's
    /// own text, tick marks and legend come down by the same factor as its
    /// frame. Shrinking the frame alone left the reported workbook's tick
    /// labels and legend entries at the size the chart XML declares, about 22%
    /// larger than Excel prints them (issue #1069).
    ///
    /// The chart lays itself out in `width` x `height` and the whole result is
    /// then scaled, so the box it occupies on the page is `width * print_scale`
    /// by `height * print_scale`. Scaling the chart's declared type sizes
    /// instead would not do: an axis title's size never reaches the IR, and
    /// several chart layout paths switch model on whether a size was declared
    /// at all, so filling one in changes the chrome even at a scale of 1.
    pub print_scale: f64,
    /// The page-column window the chart is clipped to, in points from the
    /// page's content left edge, after `print_scale`. Set by width
    /// pagination: Excel clips a chart at the printed edge of the tile it
    /// crosses and paints the remainder on the next tile, where the copy
    /// carries a negative `x_offset_pt` (issue #1598). `None` draws the chart
    /// unclipped, as a sheet that fits one page-column does.
    pub clip_window: Option<SheetClipWindow>,
}

/// The horizontal window of one printed page-column, in points from the
/// page's content left edge.
///
/// A window starts after any repeated print-title columns, so a drawing
/// continued from an earlier tile never paints over them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetClipWindow {
    /// Where the tile's own columns begin.
    pub left_pt: f64,
    /// The tile's printed width.
    pub width_pt: f64,
}

/// A worksheet text box anchored to a sheet row.
#[derive(Debug, Clone)]
pub struct SheetTextBox {
    /// 1-indexed anchor row. Used only to order drawings deterministically;
    /// placement comes from `x_offset_pt`/`y_offset_pt` (issue #474).
    pub anchor_row: u32,
    /// Horizontal offset of the anchor from the sheet's left edge, points.
    pub x_offset_pt: f64,
    /// Vertical offset of the anchor from the sheet's content top, points
    /// (issue #474).
    pub y_offset_pt: f64,
    pub width: f64,
    pub height: f64,
    pub paragraphs: Vec<super::elements::Paragraph>,
    /// Box fill color.
    pub fill: Option<super::style::Color>,
    /// Box outline.
    pub border: Option<super::elements::BorderSide>,
    /// bodyPr anchor="ctr": center text vertically inside the box.
    pub vertical_center: bool,
    /// How a drawing shape's `a:bodyPr` seats its text; `None` for a legacy
    /// form control's label or a diagram's piece, which keep 4pt all round.
    pub body: Option<SheetTextBody>,
    /// The page-column window the box is clipped to, as for
    /// [`SheetImage::clip_window`]. `None` draws it unclipped.
    pub clip_window: Option<SheetClipWindow>,
    /// The outline drawn behind the text in place of `fill` and `border`,
    /// for a shape that is not an upright rectangle. Its `rotation_deg`
    /// turns the outline and the text together about the box's centre.
    pub shape: Option<super::elements::Shape>,
    /// The text turned a quarter inside the upright box (`a:bodyPr vert`):
    /// 90 reads down (clockwise), -90 reads up.
    pub text_rotation_deg: Option<f64>,
}

/// How a worksheet shape seats its text (`a:bodyPr`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetTextBody {
    /// From the box's edges to the text: the shape's own text rectangle and
    /// the body's insets within it, in points.
    pub insets: super::elements::Insets,
    /// `anchor="b"`: the last line rests on the text rectangle's bottom.
    pub seats_at_bottom: bool,
    /// `wrap="none"`: a paragraph stays on one line however wide it is.
    pub keeps_lines_whole: bool,
    /// `vertOverflow="clip"`: lines that do not fit whole are not printed.
    pub drops_lines_past_bottom: bool,
}

impl Default for SheetTextBody {
    /// DrawingML's defaults: 0.1in at the sides, 0.05in above and below.
    fn default() -> Self {
        Self {
            insets: super::elements::Insets {
                top: 3.6,
                right: 7.2,
                bottom: 3.6,
                left: 7.2,
            },
            seats_at_bottom: false,
            keeps_lines_whole: false,
            drops_lines_past_bottom: false,
        }
    }
}

/// A worksheet drawing image anchored to a sheet row.
#[derive(Debug, Clone)]
pub struct SheetImage {
    /// 1-indexed anchor row. Used only to order drawings deterministically;
    /// placement comes from `x_offset_pt`/`y_offset_pt` (issue #474).
    pub anchor_row: u32,
    /// Horizontal offset of the anchor from the sheet's left edge, points.
    pub x_offset_pt: f64,
    /// Vertical offset of the anchor from the sheet's content top, points.
    /// Excel overlays drawings on the grid at absolute worksheet
    /// coordinates rather than placing them between rows (issue #474).
    pub y_offset_pt: f64,
    pub image: super::elements::ImageData,
    /// The page-column window this image is clipped to. Set by width
    /// pagination: Excel clips a drawing at the printed edge of the tile it
    /// crosses and continues it on the next page-column, so a paged copy may
    /// also start left of its window (issue #713). `None` draws the image
    /// unclipped.
    pub clip_window: Option<SheetClipWindow>,
}

#[cfg(test)]
#[path = "document_tests.rs"]
mod tests;

/// Word's section body alignment (`w:sectPr/w:vAlign`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageVerticalAlignment {
    Top,
    Center,
    Bottom,
    /// Vertical justification is retained but currently renders at the top.
    Justified,
}
