// `SystemTime::now()` panics on wasm32-unknown-unknown; web-time shims it there.
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(target_arch = "wasm32")]
use web_time::{SystemTime, UNIX_EPOCH};

/// Supported input document formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub enum Format {
    Docx,
    Pptx,
    Xlsx,
}

impl Format {
    /// Detect format from file extension.
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "docx" => Some(Self::Docx),
            "pptx" => Some(Self::Pptx),
            "xlsx" => Some(Self::Xlsx),
            _ => None,
        }
    }
}

/// A range of slide numbers (1-indexed) for PPTX conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct SlideRange {
    /// Start slide number (1-indexed, inclusive).
    pub start: u32,
    /// End slide number (1-indexed, inclusive).
    pub end: u32,
}

impl SlideRange {
    /// Create a new slide range (1-indexed, inclusive on both ends).
    pub fn new(start: u32, end: u32) -> Self {
        Self { start, end }
    }

    /// Check if a 1-indexed slide number is within this range.
    pub fn contains(&self, slide_number: u32) -> bool {
        slide_number >= self.start && slide_number <= self.end
    }

    /// Parse a slide range string like "1-5" or "3".
    pub fn parse(s: &str) -> Result<Self, String> {
        if let Some((start_str, end_str)) = s.split_once('-') {
            let start: u32 = start_str
                .trim()
                .parse()
                .map_err(|_| format!("invalid start number: {start_str}"))?;
            let end: u32 = end_str
                .trim()
                .parse()
                .map_err(|_| format!("invalid end number: {end_str}"))?;
            if start == 0 || end == 0 {
                return Err("slide numbers must be >= 1".to_string());
            }
            if start > end {
                return Err(format!("start ({start}) must be <= end ({end})"));
            }
            Ok(Self::new(start, end))
        } else {
            let n: u32 = s
                .trim()
                .parse()
                .map_err(|_| format!("invalid slide number: {s}"))?;
            if n == 0 {
                return Err("slide number must be >= 1".to_string());
            }
            Ok(Self::new(n, n))
        }
    }
}

/// PDF/A level (ISO 19005 part and conformance level) to enforce compliance
/// with.
///
/// The exporter validates the output against the level and fails the
/// conversion when the document uses something the level forbids, such as
/// transparency under PDF/A-1. Accessible levels (`a`) require a tagged PDF,
/// so they turn tagging on as [`ConvertOptions::pdf_ua`] does. PDF/A-4
/// requires PDF 2.0, which PDF/UA-1 does not allow, so the PDF/A-4 levels
/// cannot be combined with `pdf_ua`. The converter writes no embedded files;
/// the PDF/A-3 and PDF/A-4f levels only declare that a later tool may attach
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub enum PdfStandard {
    /// PDF/A-1b: PDF 1.4 based, basic conformance.
    PdfA1b,
    /// PDF/A-1a: PDF/A-1 with accessible conformance; implies tagging.
    PdfA1a,
    /// PDF/A-2b: PDF 1.7 based, basic conformance.
    PdfA2b,
    /// PDF/A-2u: PDF/A-2 with Unicode conformance.
    PdfA2u,
    /// PDF/A-2a: PDF/A-2 with accessible conformance; implies tagging.
    PdfA2a,
    /// PDF/A-3b: PDF/A-2b that allows embedded files of any type.
    PdfA3b,
    /// PDF/A-3u: PDF/A-3 with Unicode conformance.
    PdfA3u,
    /// PDF/A-3a: PDF/A-3 with accessible conformance; implies tagging.
    PdfA3a,
    /// PDF/A-4: PDF 2.0 based.
    PdfA4,
    /// PDF/A-4f: PDF/A-4 that allows embedded files.
    PdfA4f,
    /// PDF/A-4e: PDF/A-4 for engineering documents.
    PdfA4e,
}

impl PdfStandard {
    /// Whether the level requires a tagged PDF: the accessible levels
    /// (a-1a, a-2a, a-3a). Krilla writes a structure tree for them by itself,
    /// but only Typst's tagging fills it with the document's headings,
    /// paragraphs and tables.
    pub(crate) fn requires_tagging(self) -> bool {
        matches!(self, Self::PdfA1a | Self::PdfA2a | Self::PdfA3a)
    }

    /// Parse a PDF/A level name (case-insensitive): "a-1b", "a-1a", "a-2b",
    /// "a-2u", "a-2a", "a-3b", "a-3u", "a-3a", "a-4", "a-4f" or "a-4e".
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "a-1b" => Ok(Self::PdfA1b),
            "a-1a" => Ok(Self::PdfA1a),
            "a-2b" => Ok(Self::PdfA2b),
            "a-2u" => Ok(Self::PdfA2u),
            "a-2a" => Ok(Self::PdfA2a),
            "a-3b" => Ok(Self::PdfA3b),
            "a-3u" => Ok(Self::PdfA3u),
            "a-3a" => Ok(Self::PdfA3a),
            "a-4" => Ok(Self::PdfA4),
            "a-4f" => Ok(Self::PdfA4f),
            "a-4e" => Ok(Self::PdfA4e),
            _ => Err(format!(
                "unknown PDF/A level: {s}; expected one of: \
                 a-1b, a-1a, a-2b, a-2u, a-2a, a-3b, a-3u, a-3a, a-4, a-4f, a-4e"
            )),
        }
    }
}

/// Paper size for output PDF.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub enum PaperSize {
    /// A4: 595.28pt × 841.89pt (210mm × 297mm).
    A4,
    /// US Letter: 612pt × 792pt (8.5in × 11in).
    Letter,
    /// US Legal: 612pt × 1008pt (8.5in × 14in).
    Legal,
    /// Custom dimensions in points.
    Custom { width: f64, height: f64 },
}

impl PaperSize {
    /// Returns (width, height) in points.
    pub fn dimensions(&self) -> (f64, f64) {
        use crate::defaults;
        match self {
            Self::A4 => (defaults::A4_WIDTH_PT, defaults::A4_HEIGHT_PT),
            Self::Letter => (defaults::LETTER_WIDTH_PT, defaults::LETTER_HEIGHT_PT),
            Self::Legal => (defaults::LEGAL_WIDTH_PT, defaults::LEGAL_HEIGHT_PT),
            Self::Custom { width, height } => (*width, *height),
        }
    }

    /// Parse a paper size string (case-insensitive): "a4", "letter", "legal".
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "a4" => Ok(Self::A4),
            "letter" => Ok(Self::Letter),
            "legal" => Ok(Self::Legal),
            _ => Err(format!(
                "unknown paper size: {s}; expected one of: a4, letter, legal"
            )),
        }
    }
}

/// The user-interface script of the Excel installation whose printing an XLSX
/// conversion reproduces.
///
/// A font that defers to the theme (`<scheme val="minor"/>`, often the
/// Normal font) is resolved through the theme face for the script of
/// Excel's *user interface*, not of the cell text. The same workbook therefore
/// paints, lays out rows and sizes columns in a different face depending on
/// the language Excel runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub enum XlsxUiScript {
    /// A Korean user interface: the theme's `<a:font script="Hang">` face,
    /// then its East Asian `<a:ea>` face. The default preserves the historical
    /// calibration against native Korean-UI Excel exports.
    #[default]
    Hangul,
    /// A Latin-script user interface (English, Danish, German, ...): the
    /// theme's `<a:latin>` face, which then lays out like a face the font
    /// names outright.
    Latin,
}

impl XlsxUiScript {
    /// Parse a UI script name (case-insensitive): "hangul" or "latin".
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "hangul" => Ok(Self::Hangul),
            "latin" => Ok(Self::Latin),
            _ => Err(format!(
                "unknown XLSX UI script: {s}; expected one of: hangul, latin"
            )),
        }
    }
}

/// The order of day, month and year in an XLSX cell's short date.
///
/// Built-in number formats 14 (short date) and 22 (short date and time)
/// carry no pattern of their own: Excel prints them in the short-date order
/// of the machine's regional settings. A US machine prints `m/d/yyyy`, a UK
/// one `dd/mm/yyyy`. A UK machine also pads the day of built-ins 15 and 16
/// (`dd-mmm-yy`, `dd-mmm`) and the hour of 20 and 21 (`hh:mm`, `hh:mm:ss`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub enum DateOrder {
    /// Month first, as US English Windows: `m/d/yyyy` and `m/d/yyyy h:mm`.
    #[default]
    Mdy,
    /// Day first, as UK English Windows: `dd/mm/yyyy` and
    /// `dd/mm/yyyy hh:mm`, with built-ins 15, 16, 20 and 21 as UK Excel
    /// prints them (`dd-mmm-yy`, `dd-mmm`, `hh:mm`, `hh:mm:ss`).
    Dmy,
    /// Year first, as ISO 8601: `yyyy-mm-dd` and `yyyy-mm-dd hh:mm`.
    Ymd,
}

impl DateOrder {
    /// Parse a date order (case-insensitive): "mdy", "dmy" or "ymd".
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "mdy" => Ok(Self::Mdy),
            "dmy" => Ok(Self::Dmy),
            "ymd" => Ok(Self::Ymd),
            _ => Err(format!(
                "unknown date order: {s}; expected one of: mdy, dmy, ymd"
            )),
        }
    }

    /// The pattern Excel prints built-in number format `id` with in this
    /// order, for the locale-dependent built-ins: the short dates (14 and
    /// 22), and under [`DateOrder::Dmy`] also the UK forms of 15, 16, 20 and
    /// 21, measured on UK English Excel for Windows (a US machine prints
    /// `d-mmm-yy`, `d-mmm`, `h:mm` and `h:mm:ss`). `None` for every other
    /// format, and for [`DateOrder::Mdy`], whose patterns the workbook reader
    /// already supplies.
    pub fn short_date_format(self, id: u32) -> Option<&'static str> {
        match (self, id) {
            (Self::Mdy, _) => None,
            (Self::Dmy, 14) => Some("dd/mm/yyyy"),
            (Self::Dmy, 15) => Some("dd-mmm-yy"),
            (Self::Dmy, 16) => Some("dd-mmm"),
            (Self::Dmy, 20) => Some("hh:mm"),
            (Self::Dmy, 21) => Some("hh:mm:ss"),
            (Self::Dmy, 22) => Some("dd/mm/yyyy hh:mm"),
            (Self::Ymd, 14) => Some("yyyy-mm-dd"),
            (Self::Ymd, 22) => Some("yyyy-mm-dd hh:mm"),
            _ => None,
        }
    }

    /// The pattern Excel prints built-in number formats 37 to 40 with in this
    /// order, for a file that names them by id alone; `code` is the format as
    /// US English Excel writes it out. UK English Excel for Windows prints
    /// their negatives with a minus sign, where a US machine puts them in
    /// parentheses and leaves room for one after a positive. A code the file
    /// spells out itself is printed as written on either. `None` for any
    /// other format or order.
    pub fn negative_number_format(self, id: u32, code: &str) -> Option<&'static str> {
        match (self, id, code) {
            (Self::Dmy, 37, "#,##0_);(#,##0)") => Some("#,##0;-#,##0"),
            (Self::Dmy, 38, "#,##0_);[Red](#,##0)") => Some("#,##0;[Red]-#,##0"),
            (Self::Dmy, 39, "#,##0.00_);(#,##0.00)") => Some("#,##0.00;-#,##0.00"),
            (Self::Dmy, 40, "#,##0.00_);[Red](#,##0.00)") => Some("#,##0.00;[Red]-#,##0.00"),
            _ => None,
        }
    }

    /// The pattern Excel prints a format that asks for the system's own long
    /// date (`[$-F800]`) or long time (`[$-F400]`) with: Windows' regional
    /// pattern, not the code stored after the tag. US English Windows writes
    /// `dddd, mmmm d, yyyy` and `h:mm:ss AM/PM`, UK English `dd mmmm yyyy`
    /// and `hh:mm:ss`. `None` for any other format, and for
    /// [`DateOrder::Ymd`], which names no regional long forms.
    pub fn system_format(self, code: &str) -> Option<&'static str> {
        let tag: &str = code.get(..8)?;
        let long_date: bool = tag.eq_ignore_ascii_case("[$-F800]");
        let long_time: bool = tag.eq_ignore_ascii_case("[$-F400]");
        match (self, long_date, long_time) {
            (Self::Mdy, true, _) => Some("dddd, mmmm d, yyyy"),
            (Self::Mdy, _, true) => Some("h:mm:ss AM/PM"),
            (Self::Dmy, true, _) => Some("dd mmmm yyyy"),
            (Self::Dmy, _, true) => Some("hh:mm:ss"),
            _ => None,
        }
    }
}

/// Which platform's Office layout rules a conversion reproduces (issue #2517).
///
/// Excel for Mac and Excel on Windows print the same workbook on different
/// column widths and row heights, so their page breaks differ. Only XLSX
/// sheets follow this today (track sizes, the grid's place inside the
/// margins, and cell text insets and baselines); every other measurement
/// keeps the Mac calibration whichever layout is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub enum Layout {
    /// Excel for Mac, the converter's historical calibration.
    #[default]
    Mac,
    /// Excel for Microsoft 365 on Windows: columns priced on the Normal
    /// font's digit width at screen and printer resolution, rows printed at
    /// their worksheet height scaled to the printer, the grid inset inside
    /// the margins and cell text seated on the faces' `usWin*` metrics, as
    /// `ExportAsFixedFormat` prints them.
    Windows,
}

impl Layout {
    /// Parse a layout name (case-insensitive): "mac" or "windows".
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "mac" => Ok(Self::Mac),
            "windows" => Ok(Self::Windows),
            _ => Err(format!(
                "unknown layout: {s}; expected one of: mac, windows"
            )),
        }
    }
}

/// What the date fields of a PPTX slide print.
///
/// PowerPoint keeps the text such a field last showed, but never prints it:
/// its export writes the day and time of the export, in the format and
/// language of the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub enum SlideDate {
    /// The moment of the conversion (UTC), as PowerPoint does.
    #[default]
    Export,
    /// The text saved in the file: the date it showed when last edited.
    Stored,
    /// A moment of the caller's choice, for output that does not depend on
    /// the clock.
    At(SlideMoment),
}

/// A day and time, as a clock on the wall shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct SlideMoment {
    pub year: u16,
    /// 1 to 12.
    pub month: u8,
    /// 1 to 31.
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl SlideMoment {
    /// The present moment (UTC).
    pub fn now() -> Self {
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Self::from_unix_seconds(elapsed.as_secs())
    }

    /// The moment `seconds` after the start of 1970 (UTC).
    pub fn from_unix_seconds(seconds: u64) -> Self {
        // The last second of the year 9999, so that a year has four digits.
        let seconds = seconds.min(253_402_300_799);
        let (mut days, time) = (seconds / 86_400, seconds % 86_400);
        let mut year: u16 = 1970;
        while days >= u64::from(days_in_year(year)) {
            days -= u64::from(days_in_year(year));
            year += 1;
        }
        let mut month: u8 = 1;
        while days >= u64::from(days_in_month(year, month)) {
            days -= u64::from(days_in_month(year, month));
            month += 1;
        }
        Self {
            year,
            month,
            day: days as u8 + 1,
            hour: (time / 3_600) as u8,
            minute: (time / 60 % 60) as u8,
            second: (time % 60) as u8,
        }
    }

    /// Parse `2026-12-16` or `2026-12-16T18:53` with or without seconds.
    fn parse(text: &str) -> Option<Self> {
        let (date, time) = text
            .split_once(['T', 't', ' '])
            .unwrap_or((text, "00:00:00"));
        let mut date = date.splitn(3, '-');
        let mut time = time.splitn(3, ':');
        let number = |part: Option<&str>| -> Option<u8> {
            part.filter(|part| part.bytes().all(|byte| byte.is_ascii_digit()))?
                .parse()
                .ok()
        };
        let year = date
            .next()
            .filter(|year| year.len() == 4 && year.bytes().all(|byte| byte.is_ascii_digit()))?;
        let moment = Self {
            year: year.parse().ok()?,
            month: number(date.next())?,
            day: number(date.next())?,
            hour: number(time.next())?,
            minute: number(time.next())?,
            second: number(Some(time.next().unwrap_or("0")))?,
        };
        let is_valid = (1..=12).contains(&moment.month)
            && (1..=days_in_month(moment.year, moment.month)).contains(&moment.day)
            && moment.hour < 24
            && moment.minute < 60
            && moment.second < 60;
        is_valid.then_some(moment)
    }
}

fn days_in_year(year: u16) -> u16 {
    337 + u16::from(days_in_month(year, 2))
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl SlideDate {
    /// Parse "export", "stored", or a moment such as `2026-12-16` or
    /// `2026-12-16T18:53:00`.
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "export" => Ok(Self::Export),
            "stored" => Ok(Self::Stored),
            _ => SlideMoment::parse(s).map(Self::At).ok_or_else(|| {
                format!(
                    "unknown slide date: {s}; expected export, stored, or a date such as 2026-12-16 or 2026-12-16T18:53:00"
                )
            }),
        }
    }
}

/// Options controlling the conversion process.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct ConvertOptions {
    /// Filter XLSX sheets by name. Only sheets whose names are in this list
    /// are included, hidden ones among them. If `None`, every sheet the
    /// workbook does not hide is included — Excel prints no `hidden` or
    /// `veryHidden` sheet.
    pub sheet_names: Option<Vec<String>>,
    /// The UI script of the Excel whose printing XLSX conversion reproduces;
    /// it decides which theme face a scheme font resolves to. Defaults to
    /// [`XlsxUiScript::Hangul`]; use [`XlsxUiScript::Latin`] for workbooks
    /// printed from an English, Danish, German or other Latin-script Excel.
    pub xlsx_ui_script: XlsxUiScript,
    /// The day, month and year order of XLSX short dates (built-in number
    /// formats 14 and 22), which Excel takes from the machine's regional
    /// settings. Defaults to [`DateOrder::Mdy`] (`m/d/yyyy`, US English);
    /// [`DateOrder::Dmy`] prints `dd/mm/yyyy` (and built-ins 15, 16, 20 and
    /// 21 in their UK forms) and [`DateOrder::Ymd`] `yyyy-mm-dd`. The system
    /// long date and time (`[$-F800]`, `[$-F400]`) print in the regional
    /// pattern too (US `dddd, mmmm d, yyyy`, UK `dd mmmm yyyy`). Dates with
    /// an explicit pattern are not affected.
    pub date_order: DateOrder,
    /// The platform whose Office layout rules the conversion reproduces.
    /// Defaults to [`Layout::Mac`]; [`Layout::Windows`] prices XLSX column
    /// widths and row heights as Excel on Windows prints them.
    pub layout: Layout,
    /// Print XLSX rows the workbook hides (`<row hidden="1">`), rows an
    /// AutoFilter hides among them. Defaults to `false`, matching Excel and
    /// LibreOffice: a hidden row prints at zero height with nothing in it.
    pub include_hidden_rows: bool,
    /// Print XLSX columns the workbook hides (`<col hidden="1">`). Defaults to
    /// `false`, matching Excel and LibreOffice: a hidden column prints at zero
    /// width with nothing in it.
    pub include_hidden_columns: bool,
    /// Print the whole text of an XLSX cell that does not wrap. Defaults to
    /// `false`, matching Excel on Windows and Mac: such a cell prints only the
    /// first 1,024 UTF-16 code units of each text run (a rich-text value cuts
    /// each run on its own), however far the line would reach. A cell that
    /// wraps prints its whole text either way.
    pub print_full_cell_text: bool,
    /// Print the names in PPTX, XLSX and DOCX charts whole where Office cuts
    /// them short with an ellipsis or leaves them out for want of room, so
    /// that they can be searched and redacted: the names of categories and
    /// series on the axes, in the legend and in a data table, and the labels
    /// in treemaps, sunbursts, funnels and maps. They go on over more lines,
    /// stand upright or, in the last few, are set smaller, and may still
    /// overlap other parts of the chart. A word wider than about half of the
    /// chart may be broken over two lines.
    ///
    /// Categories that the chart itself is set to skip print too. Dates that a
    /// date axis leaves out between others do not, nor does what the chart's
    /// author has deleted or hidden. Charts in XLSX and DOCX files are then
    /// laid out as Office on Windows does, whatever `layout` says, and those in
    /// DOCX files at the size the file states.
    ///
    /// Defaults to `false`, matching Office. `include_hidden_objects` does the
    /// same for PPTX charts, among other things.
    pub print_full_chart_text: bool,
    /// Filter PPTX slides by range (1-indexed). If `None`, all visible slides
    /// are included unless `include_hidden_slides` is enabled.
    pub slide_range: Option<SlideRange>,
    /// Include PPTX slides marked hidden with `show="0"` or `show="false"`.
    /// Defaults to `false`, matching PowerPoint PDF export. Slide ranges still
    /// use source slide ordinals whether hidden slides are included or omitted.
    pub include_hidden_slides: bool,
    /// Print PPTX shapes, pictures, tables, charts and diagrams that are
    /// hidden (`<p:cNvPr hidden="1">`, off in the Selection Pane), and
    /// everything a hidden group holds, as well as the lines of a text that a
    /// box set to `vertOverflow="clip"` or `"ellipsis"` has no room for.
    /// So is the text of a shape without a place: neither the slide nor, for a
    /// placeholder, its layout and master state a position or a size.
    /// Charts print the names of their categories whole, not cut short with an
    /// ellipsis, and every entry of their legends, though these may then
    /// overlap other parts of the chart.
    /// The items of a SmartArt diagram that its layout does not show, such as
    /// all but the first of some, are listed under or beside the diagram.
    /// Defaults to `false`: PowerPoint leaves them out of its PDF export.
    pub include_hidden_objects: bool,
    /// Shrink PPTX text until it fits a box set to "Shrink text on overflow"
    /// for which the file saves no scale. Defaults to `false`: PowerPoint fits
    /// text only while it is edited, so its PDF export prints such text at
    /// full size, past the box. A saved scale is used either way.
    pub shrink_overflowing_text: bool,
    /// Print PPTX WordArt that is bent to a shape (`<a:prstTxWarp>`) as
    /// ordinary straight text. Defaults to `false`: PowerPoint bends it, so
    /// office2pdf draws its outlines, with invisible text on top that can
    /// still be searched and copied.
    pub straighten_wordart: bool,
    /// Print text without its effects, for a PDF whose text is to be searched
    /// and redacted. Shadows, glows, soft edges, reflections, bevels and depth
    /// are pictures in the shape of the words: a search does not find them,
    /// and a box over the real letters may leave them readable. With this
    /// option none is drawn of any text, nor are the outlines of bent WordArt:
    /// its letters stand along the curve as real text, or are stretched to its
    /// box as far as its words can still be told apart by programs that read
    /// the PDF. A soft edge of a whole group goes too if the group holds text.
    /// Text that nobody could see without its effects, such as hollow WordArt,
    /// prints in the colour of its outline or effect.
    ///
    /// A [`crate::error::ConvertWarning`] names the pages where some text still
    /// cannot be seen, or not all of it: transparent, covered by something
    /// drawn over it, or hard to tell from the colour behind it. It is a search
    /// for such text by samples, not a proof that there is none.
    ///
    /// Not covered: words that are part of a picture, with that picture's
    /// shadow and other effects, and text that a 3-D camera shows from behind
    /// or as a wireframe, which is not printed with or without this option.
    /// Effects of filled shapes and of pictures stay.
    ///
    /// In DOCX files only old-style WordArt and watermarks (`v:textpath`) print
    /// effects, and in XLSX files no text does, but the warnings are given for
    /// both too. Defaults to `false`: PowerPoint and Word export the effects.
    pub disable_text_effects: bool,
    /// Print the glows and soft shadows of a PPTX in the colours the file
    /// states. Defaults to `false`: PowerPoint for Windows writes them to its
    /// PDF with red and blue exchanged, so an orange glow prints blue. Greys
    /// are the same either way.
    pub true_effect_colors: bool,
    /// What the date fields of a PPTX slide print. Defaults to the moment of
    /// the conversion, as PowerPoint's PDF export does; see [`SlideDate`].
    pub slide_date: SlideDate,
    /// PDF/A level to enforce. If `None`, produces a standard PDF 1.7.
    pub pdf_standard: Option<PdfStandard>,
    /// Override paper size for the output PDF. If `None`, uses the source document's size.
    pub paper_size: Option<PaperSize>,
    /// Paper for an XLSX worksheet with no print state of its own (neither
    /// `<pageSetup>` nor `<pageMargins>`). Excel prints such a sheet on its
    /// application paper, which follows the default printer and locale: A4 on
    /// the reference machine, Letter on a US setup. If `None`, A4. Sheets that
    /// declare print state keep their paper; `paper_size` overrides both.
    pub default_paper_size: Option<PaperSize>,
    /// Excel's "Scale content for A4 or 8.5 x 11" paper sizes"
    /// (`MapPaperSize`), on by default in US English Office: with
    /// `default_paper_size` Letter, an XLSX sheet that declares A4 and prints at
    /// its own scale keeps its A4 layout and prints shrunk onto Letter, as Excel
    /// does on a Letter printer; one fitted to pages is laid out on Letter.
    /// Defaults to `false`.
    pub map_paper_size: bool,
    /// Additional font directories to search for fonts.
    #[cfg_attr(feature = "typescript", ts(type = "Array<string>"))]
    pub font_paths: Vec<std::path::PathBuf>,
    /// Standalone font or font-collection bytes to make available during this
    /// conversion. In-memory fonts work on native and WASM targets and take
    /// priority over filesystem and bundled fallback fonts.
    #[cfg_attr(feature = "typescript", ts(type = "Array<Uint8Array>"))]
    pub font_bytes: Vec<Vec<u8>>,
    /// Family to append as the final candidate in every generated font chain.
    /// This lets a caller-provided face cover glyphs that none of the
    /// document's declared families or built-in substitutes can render.
    pub last_resort_font_family: Option<String>,
    /// Force landscape orientation. If `Some(true)`, swaps width/height so width > height.
    /// If `Some(false)`, forces portrait. If `None`, uses source document orientation.
    pub landscape: Option<bool>,
    /// Enable tagged PDF output with document structure tags (H1-H6, P, Table, Figure).
    /// When `true`, the output PDF includes accessibility tags that map document
    /// structure for screen readers and assistive technologies.
    pub tagged: bool,
    /// Enable PDF/UA (Universal Accessibility) compliance. Implies `tagged: true`.
    /// Combines tagged PDF with the PDF/UA-1 standard for full accessibility compliance.
    pub pdf_ua: bool,
    /// Enable bounded-layout mode for large XLSX files.
    /// XLSX rows are parsed into IR, then compiled in page-aligned chunks to
    /// bound peak Typst layout memory.
    /// Each chunk is compiled independently and the resulting PDFs are merged.
    /// Requires the `pdf-ops` feature for PDF merging.
    pub streaming: bool,
    /// Target row count for each streaming compilation chunk. The converter
    /// extends a chunk to the end of its current PDF page. Defaults to 1000 if `None`.
    /// Only used when `streaming` is `true`.
    pub streaming_chunk_size: Option<usize>,
    /// Most page-columns one XLSX sheet prints across. Excel prints every
    /// column of a sheet wider than the page on further pages; past this cap,
    /// office2pdf leaves the remaining columns on the last page-column,
    /// clipped at its edge (on a sheet holding only drawings, the drawings'
    /// parts past the cap are dropped), and reports a
    /// [`crate::error::ConvertWarning`] when that loses anything printable.
    /// `None` uses [`DEFAULT_MAX_PAGE_COLUMNS`]; `Some(0)` prints every column.
    /// The cap bounds the pages a sheet whose used range runs thousands of
    /// columns wide can produce.
    pub max_page_columns: Option<usize>,
    /// Leave out XLSX pages that carry no ink: no cell text, fill, border,
    /// gridline, spilled text, chart, image, text box or shape. A header or
    /// footer alone does not count. Excel prints such pages; every page that
    /// does print is unchanged, so a header or footer page number (`&P`,
    /// `&N`) still counts the blank pages. Off by default. At least one page
    /// is kept. A tagged PDF (`tagged`, `pdf_ua`, or an accessible
    /// [`PdfStandard`] level: a-1a, a-2a, a-3a) keeps every page, with a
    /// warning: the sheet's tagged table runs across its pages.
    pub skip_empty_pages: bool,
    /// Before an XLSX sheet is paginated, collapse each run of columns that
    /// is empty on every row of the sheet and at least one printable width
    /// wide, so content far to the right moves next to the rest. Narrower
    /// gaps, such as spacer columns, are kept. Empty means
    /// nothing could paint there: no value, fill, border, table-style or
    /// conditional paint, sparkline, merge, spilled text or drawing. A sheet
    /// that prints its row and column headings keeps every column. Excel
    /// prints these columns, so the layout differs from Excel's. Off by
    /// default.
    pub skip_empty_columns: bool,
    /// Print each XLSX formula cell's cached result as the file stores it.
    /// By default office2pdf recalculates formulas as Excel does when it
    /// opens a workbook to print it (every formula of a workbook no Excel
    /// calculation stamped, and any formula with no cached result; issue
    /// #2623), so the printed values can differ from the stored ones. Off
    /// by default.
    pub keep_cached_values: bool,
    /// The path of the file being converted. XLSX header and footer fields
    /// print from it as Excel prints the workbook's own: `&F` the file name
    /// (without its extension, as Windows Excel shows it) and, only with
    /// [`ConvertOptions::allow_folder_printing`], `&Z` its folder.
    /// [`crate::convert`] and [`crate::convert_with_options`] fill it in from
    /// their path when it is `None`; with bytes alone both fields print
    /// nothing.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub source_path: Option<std::path::PathBuf>,
    /// Let the XLSX header and footer field `&Z` print the folder of
    /// [`ConvertOptions::source_path`]. Off by default, so a conversion never
    /// writes where its input lives on the converting machine (a server's
    /// working folder, say) into the PDF; `&Z` then prints nothing.
    pub allow_folder_printing: bool,
    /// What the XLSX header and footer field `&D` (print date) prints. Excel
    /// prints the date of printing in the system's short date format; `None`
    /// prints nothing, which keeps the output the same from run to run.
    pub xlsx_print_date: Option<String>,
    /// What the XLSX header and footer field `&T` (print time) prints. Excel
    /// prints the time of printing; `None` prints nothing.
    pub xlsx_print_time: Option<String>,
}

/// The default of [`ConvertOptions::max_page_columns`]: page-columns one XLSX
/// sheet prints across before the remaining columns are clipped.
pub const DEFAULT_MAX_PAGE_COLUMNS: usize = 12;

impl ConvertOptions {
    /// Whether blank sheet pages are left out: `skip_empty_pages`, unless the
    /// PDF is tagged (`tagged`, `pdf_ua`, or an accessible PDF/A level). A
    /// sheet's grid is one table tagged across its pages, so leaving pages
    /// out would break the table's structure (PDF/UA rejects it); a tagged
    /// PDF keeps every page.
    pub(crate) fn drops_blank_sheet_pages(&self) -> bool {
        self.skip_empty_pages
            && !self.tagged
            && !self.pdf_ua
            && !self.pdf_standard.is_some_and(PdfStandard::requires_tagging)
    }

    /// The page-column cap to apply: `None` when every column prints.
    pub(crate) fn page_column_cap(&self) -> Option<usize> {
        match self.max_page_columns {
            None => Some(DEFAULT_MAX_PAGE_COLUMNS),
            Some(0) => None,
            Some(cap) => Some(cap),
        }
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;

#[cfg(all(test, feature = "typescript"))]
#[path = "config_ts_tests.rs"]
mod ts_tests;
