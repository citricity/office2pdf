# office2pdf

[![CI](https://github.com/developer0hye/office2pdf/actions/workflows/ci.yml/badge.svg)](https://github.com/developer0hye/office2pdf/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/office2pdf.svg)](https://crates.io/crates/office2pdf)
[![docs.rs](https://docs.rs/office2pdf/badge.svg)](https://docs.rs/office2pdf)
[![License](https://img.shields.io/crates/l/office2pdf.svg)](LICENSE)

Pure-Rust library and CLI for converting DOCX, XLSX, and PPTX files to PDF.

No LibreOffice, no Chromium, no Docker — just a single binary powered by [Typst](https://github.com/typst/typst).

## Features

- **DOCX** — paragraphs, inline formatting (bold/italic/underline/color), tables (including floating tables), Word body-flow inline text boxes with paragraphs/tables/pictures, images, drawing shapes, old-style WordArt and watermarks, ordered/nested lists, syntax-highlighted code, headers/footers, page setup
- **PPTX** — slides, text boxes, equations, shapes, tables (with theme-based table styles), images, slide masters, speaker notes, gradient backgrounds, shadow/reflection effects, clickable hyperlinks (URLs and slide jumps on text runs and shapes, including those inherited from layouts and masters); hidden slides are omitted by default and can be included explicitly
- **XLSX** — sheets (hidden ones skipped, as Excel does), chartsheets (one page-sized chart each, with its header and footer), cell formatting including accounting currency alignment, merged cells, column widths, row heights, print scaling, Excel tables (built-in style banding, header/foot rules, bold header), conditional formatting (DataBar, IconSet, and formula rules), formula results recalculated as Excel recalculates them on open when another program last saved the workbook
- **PDF/A** — archival-compliant output via `--pdf-a` (PDF/A-2b) or `--pdf-a=<LEVEL>` for PDF/A-1, -2, -3 and -4 levels (`ConvertOptions::pdf_standard` in the library)
- **Embedded font extraction** — fonts embedded in PPTX/DOCX are automatically extracted, deobfuscated, and used during conversion
- **macOS Office font auto-discovery** — PowerPoint/Word/Excel bundled fonts are searched automatically; mutable per-user Office cloud caches require an explicit font path
- **WASM** — runs in browsers and Node.js via WebAssembly, with optional caller-provided or feature-gated Simplified Chinese fonts
- **Zero external dependencies** — runs as a standalone executable

DOCX packages with conflicting ASCII ZIP part names are rejected.

## Installation

### Library

```toml
[dependencies]
office2pdf = "0.12.0"
```

### Native builds without Typst's bundled fonts

The default `embedded-fonts` Cargo feature includes Typst's bundled font set.
To omit that set (including `NewCM10-Regular.otf`) from a native build, disable
default features (available since 0.8.0):

```toml
[dependencies]
office2pdf = { version = "0.12.0", default-features = false }
```

For the CLI:

```sh
cargo install office2pdf-cli --locked --no-default-features
```

Native font discovery, document-embedded fonts, caller-provided fonts, and
Office-specific bundled fallbacks (see `crates/office2pdf/fonts/README.md`) remain
available. Documents that
use Typst's fonts may render differently; supply suitable fonts with
`ConvertOptions::font_paths` / `font_bytes` (CLI: `--font-path`). Equations need
a suitable math font installed when Typst's math fonts are omitted.

Cargo features are additive: another dependency enabling
`office2pdf/embedded-fonts` or `typst-kit/embedded-fonts` can include the assets
again. WASM builds always retain Typst's bundled fonts because they cannot
search system font directories.

### CLI

```sh
cargo install office2pdf-cli
```

#### Prebuilt binaries

Every [GitHub release](https://github.com/developer0hye/office2pdf/releases) ships standalone CLI binaries — no Rust toolchain needed:

| Platform | Asset |
|----------|-------|
| Linux x86_64 (glibc) | `office2pdf-<version>-x86_64-unknown-linux-gnu.tar.gz` |
| Linux x86_64 (static musl) | `office2pdf-<version>-x86_64-unknown-linux-musl.tar.gz` |
| Linux ARM64 | `office2pdf-<version>-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Apple Silicon | `office2pdf-<version>-aarch64-apple-darwin.tar.gz` |
| macOS Intel | `office2pdf-<version>-x86_64-apple-darwin.tar.gz` |
| Windows x86_64 | `office2pdf-<version>-x86_64-pc-windows-msvc.zip` |

On Linux and macOS, download, extract, and place the binary on your `PATH`:

```sh
VERSION=v0.12.0
TARGET=x86_64-unknown-linux-gnu  # pick your platform's target from the table above
curl -L "https://github.com/developer0hye/office2pdf/releases/download/${VERSION}/office2pdf-${VERSION}-${TARGET}.tar.gz" | tar xz
sudo install "office2pdf-${VERSION}-${TARGET}/office2pdf" /usr/local/bin/
```

On Windows, unzip the archive and add `office2pdf.exe` to your `PATH`.

The macOS binaries are not notarized. Binaries downloaded with a browser are quarantined by Gatekeeper; clear the flag with `xattr -d com.apple.quarantine office2pdf` (downloads via `curl` are unaffected).

## Quick Start

### As a library

```rust
// Simple one-liner
let result = office2pdf::convert("report.docx").unwrap();
std::fs::write("report.pdf", &result.pdf).unwrap();

// With options
use office2pdf::config::{ConvertOptions, PaperSize};

let options = ConvertOptions {
    paper_size: Some(PaperSize::A4),
    include_hidden_slides: true,
    ..Default::default()
};
let result = office2pdf::convert_with_options("slides.pptx", &options).unwrap();
std::fs::write("slides.pdf", &result.pdf).unwrap();

// In-memory conversion
use office2pdf::config::Format;

let docx_bytes = std::fs::read("report.docx").unwrap();
let result = office2pdf::convert_bytes(
    &docx_bytes,
    Format::Docx,
    &ConvertOptions::default(),
).unwrap();
std::fs::write("report.pdf", &result.pdf).unwrap();
```

### CLI

```sh
# Single file
office2pdf report.docx

# Explicit output path
office2pdf report.docx -o output.pdf

# Batch conversion
office2pdf *.docx --outdir pdfs/

# With options
office2pdf slides.pptx --paper a4 --landscape
office2pdf slides.pptx --include-hidden-slides
office2pdf slides.pptx --include-hidden-objects --shrink-overflowing-text --straighten-wordart
office2pdf slides.pptx --slide-date stored
office2pdf spreadsheet.xlsx --sheets "Sheet1,Summary"
office2pdf spreadsheet.xlsx --xlsx-ui-script latin
office2pdf spreadsheet.xlsx --date-order dmy
office2pdf spreadsheet.xlsx --layout windows
office2pdf spreadsheet.xlsx --default-paper letter
office2pdf spreadsheet.xlsx --default-paper letter --map-paper
office2pdf wide-sheet.xlsx --max-page-columns 0
office2pdf wide-sheet.xlsx --max-page-columns 0 --skip-empty-pages --skip-empty-columns
office2pdf filtered.xlsx --include-hidden-rows --include-hidden-columns
office2pdf long-text.xlsx --print-full-cell-text
office2pdf charts.pptx --chart-text-comments
office2pdf document.docx --pdf-a
office2pdf document.docx --pdf-a=a-3b
office2pdf report.docx --font-path /usr/share/fonts/custom
```

Font names such as `Arial Narrow` select the family's width member when available.
Aptos and Aptos Narrow are drawn in bundled stand-ins with the same letter
widths unless you supply the fonts themselves.

On macOS, `office2pdf` automatically searches fonts bundled in Microsoft Office
applications before falling back to regular system fonts. Where a face under
`/System/Library/Fonts` shares the PostScript name of the bundled face, line
boxes are measured from the system copy, as Word does. It does not
automatically read the mutable per-user `CloudFonts` or `PreviewFont` caches,
whose contents depend on previously opened documents. Pass such a cache (or any
other custom font directory) explicitly with `--font-path` or
`ConvertOptions::font_paths` when that host-specific behavior is intentional.

#### Font index

Reading what every installed font declares (family, style, character coverage)
is the slowest part of a small conversion on a host with many fonts. The CLI
saves it in `office2pdf/font-index.tsv` under the user's cache directory
(`~/Library/Caches` on macOS, `$XDG_CACHE_HOME` or `~/.cache` on Linux,
`%LOCALAPPDATA%` on Windows), or in the file `OFFICE2PDF_FONT_INDEX` names.
The fonts are still listed on every run and compared by size and modified
time, so a font that is installed, replaced or removed is noticed on the next
run, and the index never changes which fonts are used. A missing, damaged or
unwritable index is ignored. Fonts embedded in a document are never saved,
nor is a font changed within the last two seconds. Pass `--no-font-index` to
keep no index. To ship a ready index in a container image, run one conversion
as the runtime user during the build. Library callers opt in with
`office2pdf::set_font_index_file`, before the first conversion.

XLSX theme fonts (`<scheme val="minor"/>`, as Excel writes the default font)
resolve through the theme face for the script of Excel's user interface. The
default reproduces an Excel with a Korean UI, used for the converter's historical
reference exports; pass `--xlsx-ui-script latin`
(`ConvertOptions::xlsx_ui_script = XlsxUiScript::Latin`) to reproduce an
English, Danish, German or other Latin-script Excel.

XLSX short dates (built-in number formats 14 and 22) have no pattern of their
own: Excel prints them in the date order of the machine's regional settings.
The default reproduces US English (`m/d/yyyy`); pass `--date-order dmy`
(`ConvertOptions::date_order = DateOrder::Dmy`) for `dd/mm/yyyy` as a UK
English machine prints, or `--date-order ymd` for `yyyy-mm-dd`. `dmy` also
prints built-ins 15, 16, 20 and 21 as UK Excel does (`dd-mmm-yy`, `dd-mmm`,
`hh:mm`, `hh:mm:ss`). A format tagged `[$-F800]` or `[$-F400]` asks for the
system's long date or long time, which Excel prints in the regional pattern
whatever follows the tag: `dddd, mmmm d, yyyy` and `h:mm:ss AM/PM` by default,
`dd mmmm yyyy` and `hh:mm:ss` under `dmy` (`ymd` keeps the stored pattern).
Other dates with an explicit pattern print as they are written.

XLSX column widths and row heights follow Excel for Mac by default. Excel on
Windows prints the same workbook on other metrics: it prices columns on the
Normal font's digit width in screen pixels and again at printer resolution,
and prints rows at their worksheet height scaled to the printer, so a Calibri
11 sheet's default rows print at 14.52pt rather than 14pt and its page breaks
move. Pass `--layout windows` (`ConvertOptions::layout = Layout::Windows`,
server `?layout=windows`) to reproduce Excel on Windows: column widths, row
heights, where the grid starts inside the margins (and so what fits on a
page), and where cell text sits in its cell change; everything else keeps the
default calibration.

An XLSX sheet with no print settings of its own (neither `<pageSetup>` nor
`<pageMargins>`) prints on Excel's application paper, which follows the default
printer and locale. The default reproduces A4; pass `--default-paper letter`
(`ConvertOptions::default_paper_size`, server `?default_paper=letter`) to
reproduce a US setup. Sheets that set their paper keep it; `--paper` overrides
every sheet.

US English Office also turns on "Scale content for A4 or 8.5 x 11" paper
sizes" by default, so a sheet that declares A4 keeps its A4 page breaks and
prints shrunk onto Letter, to 92% at Excel's default margins and less as
they grow, keeping its margins and header and footer where they are. Add `--map-paper`
(`ConvertOptions::map_paper_size`, server `?map_paper=true`) with
`--default-paper letter` to reproduce that. A sheet that fits itself to a
number of pages is laid out on Letter instead, as Excel does.

### WASM (Browser / Node.js)

Build with `wasm-pack`:

```sh
wasm-pack build crates/office2pdf --target web --features wasm --locked
```

The default build does not add a CJK font. For zero-configuration Simplified
Chinese fallback, opt in to the 3.3 MiB GB2312 subset (this feature implies
`wasm`):

```sh
wasm-pack build crates/office2pdf --target web --features wasm-cjk-font --locked
```

Use from JavaScript:

```js
import init, {
  Office2PdfConverter,
  convertDocxToPdf,
  convertToPdf,
} from './pkg/office2pdf.js';

await init();

const docxBytes = new Uint8Array(await file.arrayBuffer());
const pdfBytes = convertDocxToPdf(docxBytes);

// Or use the generic API with a format string
const pdfBytes2 = convertToPdf(xlsxBytes, "xlsx");

// Register a font for this converter and make it the final fallback for every
// emitted font chain. The result-bearing API preserves structured warnings.
const fontBytes = new Uint8Array(await fontFile.arrayBuffer());
const converter = new Office2PdfConverter();
converter.registerFont(fontBytes);
converter.setLastResortFontFamily("Noto Sans SC");

const result = converter.convertDocxToPdf(docxBytes);
for (let index = 0; index < result.warningCount; index += 1) {
  const warning = result.warningAt(index);
  console.warn(warning.kind, warning.from, warning.to, warning.message);
}
const pdfBytes3 = result.pdf;
```

The compatibility functions return PDF bytes directly:
`convertToPdf(data, format)`, `convertDocxToPdf(data)`,
`convertPptxToPdf(data)`, and `convertXlsxToPdf(data)`. Their
`*WithResult` counterparts return `ConversionResult`, which exposes `pdf`,
`warningCount`, and `warningAt(index)`. `Office2PdfConverter` provides the same
result-bearing methods together with `registerFont`, `clearFonts`,
`setLastResortFontFamily`, and `clearLastResortFontFamily`.

Browser and Node.js builds use the bundled Typst fallback fonts and also honor
font faces embedded inside DOCX and PPTX files. Filesystem font paths remain
unavailable in WASM, but callers can supply standalone TTF, OTF, or TTC bytes
through `Office2PdfConverter`. When no registered or embedded face covers a
CJK run, the result-bearing API emits a `fallback-used` warning whose `to`
value is `.notdef` in the default build.

With `wasm-cjk-font`, `Noto Sans CJK SC` is automatically appended when the
caller has not configured another last-resort family. The subset covers the
complete GB2312 repertoire (7,445 characters, including 6,763 Han characters)
plus printable ASCII. It is not full Traditional Chinese, Japanese, or Korean
coverage. The warning `to` value identifies `Noto Sans CJK SC` when the bundle
is used. An explicit `setLastResortFontFamily` call takes precedence.

Native Rust callers can use the same per-conversion path through
`ConvertOptions::font_bytes` and `ConvertOptions::last_resort_font_family`.

## CLI Options

| Flag | Description |
|------|-------------|
| `-o, --output <PATH>` | Output file path (single input only) |
| `--outdir <DIR>` | Output directory for batch conversion |
| `--paper <SIZE>` | Paper size: `a4`, `letter`, `legal` |
| `--default-paper <SIZE>` | XLSX paper for a sheet with no print settings, as Excel's own default paper: `a4` (default), `letter`, `legal` |
| `--map-paper` | With `--default-paper letter`, print XLSX sheets that declare A4 on Letter, shrunk unless fitted to pages, as Excel's "Scale content for A4 or 8.5 x 11" paper sizes" does |
| `--landscape` | Force landscape orientation |
| `--pdf-a[=<LEVEL>]` | Produce PDF/A compliant output: PDF/A-2b, or `a-1b`, `a-1a`, `a-2b`, `a-2u`, `a-2a`, `a-3b`, `a-3u`, `a-3a`, `a-4`, `a-4f`, `a-4e`; the accessible levels (`a-1a`, `a-2a`, `a-3a`) also tag the PDF, and the PDF/A-4 levels cannot be combined with `--pdf-ua` |
| `--sheets <NAMES>` | XLSX sheet filter (comma-separated); the only way to print a hidden sheet |
| `--xlsx-ui-script <SCRIPT>` | UI script of the Excel to reproduce: `hangul` (default) or `latin`; picks the theme face for theme (scheme) fonts |
| `--date-order <ORDER>` | Day, month and year order of XLSX short dates (built-in formats 14 and 22): `mdy` (default, `m/d/yyyy`), `dmy` (`dd/mm/yyyy`; also built-ins 15, 16, 20 and 21, the `[$-F800]`/`[$-F400]` system long date and time, and the negatives of built-ins 37 to 40 as UK Excel prints them) or `ymd` (`yyyy-mm-dd`) |

| `--layout <LAYOUT>` | Platform whose Excel layout XLSX output reproduces: `mac` (default) or `windows`; `windows` lays out the grid (column widths, row heights, margins) and cell text as Excel on Windows prints them |
| `--max-page-columns <N>` | Most pages one XLSX sheet prints across (default 12); columns past them are clipped, with a warning. `0` prints every column, so a cell far to the right can add thousands of pages |
| `--skip-empty-pages` | Leave out XLSX pages with nothing printed on them (a header or footer alone does not count); Excel prints them. Header/footer page numbers still count them; ignored with `--tagged`/`--pdf-ua` and the accessible `--pdf-a` levels (`a-1a`, `a-2a`, `a-3a`) |
| `--skip-empty-columns` | Collapse runs of XLSX columns that are empty on every row and at least a page wide, so far-off content moves next to the rest; narrower gaps, such as spacer columns, are kept (a sheet printing its row and column headings keeps every column); Excel prints them |
| `--keep-cached-values` | Print XLSX formula results as the file caches them (default: formulas are recalculated as Excel does when it opens a workbook to print it) |
| `--include-hidden-rows` | Print XLSX rows the workbook hides, AutoFilter-hidden rows among them (default: left out, as Excel and LibreOffice print) |
| `--include-hidden-columns` | Print XLSX columns the workbook hides (default: left out) |
| `--print-full-cell-text` | Print the whole text of an XLSX cell that does not wrap (default: the first 1,024 UTF-16 code units of each text run, as Excel on Windows and Mac prints; an emoji counts two). A cell that wraps prints its whole text either way |
| `--xlsx-print-date <TEXT>` | Text the XLSX header/footer field `&D` (print date) prints; Excel prints the date of printing (default: nothing). `&F` prints the input's file name |
| `--allow-folder-printing` | Let the XLSX header/footer field `&Z` print the input file's folder; without it `&Z` prints nothing, so the PDF never shows where the input lives on the converting machine |
| `--xlsx-print-time <TEXT>` | Text the XLSX header/footer field `&T` (print time) prints (default: nothing) |
| `--slides <RANGE>` | PPTX slide range by source ordinal (e.g. `1-5` or `3`); hidden slides are omitted unless opted in |
| `--include-hidden-slides` | Include PPTX slides marked `show="0"` or `show="false"` (default: omitted) |
| `--include-hidden-objects` | Print PPTX objects hidden in the Selection Pane, text boxes and placeholders that nothing gives a position, and the lines a text box set to cut its text has no room for; print the items of a SmartArt diagram that its layout does not show, as a list under or beside it; print the category names and legend entries of PPTX charts whole where PowerPoint cuts or drops them (default: as PowerPoint exports) |
| `--shrink-overflowing-text` | Shrink PPTX text to fit a box set to shrink it, where the file saves no scale (default: full size, as PowerPoint exports) |
| `--slide-date <WHEN>` | What PPTX date fields print: `export` (the date and time of the conversion, in UTC), `stored` (the text saved in the file) or a date such as `2026-12-16` or `2026-12-16T18:53:00` (default: `export`, as PowerPoint exports, or the time in `SOURCE_DATE_EPOCH` when that is set) |
| `--straighten-wordart` | Print bent PPTX WordArt as ordinary straight text (default: bent, as PowerPoint exports) |
| `--disable-text-effects` | For a PDF whose text is to be searched and redacted: print text without shadows, glows, soft edges, reflections, bevels, depth and bent outlines, which are pictures in the shape of the words (a soft edge of a whole group goes too if it holds text). Text that would be unseen without them prints in the colour of its outline or effect. A warning names the pages where some text still cannot be seen, or not all of it: transparent, covered by something drawn over it, or hard to tell from the colour behind it. Not covered: words inside pictures and the effects of those pictures. Effects of filled shapes stay. In Word files only old-style WordArt and watermarks print effects, and in Excel files no text does, but both get the warnings too. The server takes `?disable_text_effects=true`, but does not return warnings (default: with the effects, as PowerPoint and Word export) |
| `--chart-text-comments` | For a PDF whose text is to be searched and redacted: add PDF comments with the whole names of PPTX, XLSX and DOCX charts where Office cuts them short or leaves them out for want of room. The page prints the same with or without them. See [Chart text comments](#chart-text-comments). The server takes `?chart_text_comments=true` (default: no comments) |
| `--true-effect-colors` | Print PPTX glows and soft shadows in the colours the file states (default: with red and blue exchanged, as PowerPoint for Windows writes them to its PDFs) |
| `--font-path <DIR>` | Additional font directory override (repeatable) |
| `--no-font-index` | Read every installed font on each run (default: a saved font index is kept, see [Font index](#font-index)) |

### Chart text comments

Office shortens the names on a chart's axis or legend, or leaves some out, when
there is no room for them. With `--chart-text-comments` the PDF looks the same
but also holds those names, as comments (annotations) that a person can open
and a program can read:

- A name cut short has a comment over what shows of it, such as
  `Full axis text: Contributions from the North`.
- Names left out altogether share one comment over the other names of their
  axis or legend, or over the chart if it shows none: `Full axis text, not
  shown for lack of room:`, then one name to a line. A label left out of a
  funnel's bar or a piece of a treemap, sunburst or map has a comment over that
  bar or piece, or shares the chart's if that has no size.

The wording says `axis`, `legend`, `series` (the names along the depth of a 3-D
chart or in a data table) or `label`. Categories that the chart is set to skip count as left out.
What the author hid or deleted gets no comment, nor do the dates that a date
axis leaves out between others.

Each comment is a `Square` annotation without a border, a colour or anything
in its appearance, with the flags Print and Locked. It also has a private
dictionary, `Office2PDF_ChartText`, which no other annotation has. Programs
should rely on that and not on the wording:

| Key | Value |
|---|---|
| `Type` | The name `Office2PDF_ChartText` |
| `Version` | `1`. It changes if the meaning of a key does; new keys may come without that |
| `Kind` | `Cut` for a name cut short, `Dropped` for names left out |
| `Role` | `Category`, `Series`, `Legend` or `Label` |
| `FullText` | An array of text strings: the whole name for `Cut`, one or more for `Dropped`. They are as the chart prints them, so in capitals where it sets its names in capitals |
| `VisibleText` | `Cut` only: what the page shows of the name, without an ellipsis that is not the name's own |
| `VisibleRanges` | `Cut` only: an array of integers, two for each part of the name that shows: its start and its end, which is not included. They count Unicode code points of `FullText`, from 0, and `VisibleText` is those parts one after another. Most often it is one part from 0, but not always, so read them all. It is missing if the letters on the page could not be told apart; take the whole label then |
| `AddedEllipsis` | `Cut` only: `true` if the page shows an ellipsis (`…`) that is not in the name. It is in neither `VisibleText` nor `VisibleRanges` |
| `Quad` | Eight numbers: the corners of the label or place, in points from the lower left corner of the page. For a turned label they turn with it: the start and end of its foot, then the end and start of its head. `Rect` is the upright box around it |

The letters of `VisibleText` follow one another in the page's text in that
order, inside `Quad`. White space may differ: a line break on the page can stand
for a space. Where labels stand close or overlap, `Rect`, and sometimes `Quad`,
also holds letters of the labels beside it, before or after these. On a chart
that crosses pages, each page has a comment for its part of a name.

The comments are made to the rules of the PDF/A levels, and a tagged PDF lists
them in its structure. MuPDF, Poppler and the PDFKit of macOS draw nothing for
them.

## Supported Formats

| Format | Status | Key Features |
|--------|--------|-------------|
| DOCX | Supported | Text, tables (including floating tables), Word body-flow inline text boxes with paragraphs/tables/pictures, images, drawing shapes, old-style WordArt and watermarks, lists, code highlighting, headers/footers, page setup |
| PPTX | Supported | Slides, text boxes, equations, shapes, tables, images, masters, gradients, effects, hyperlinks |
| XLSX | Supported | Sheets, formatting, merged cells, column/row sizing, conditional formatting |

An inline DOCX picture that shares its paragraph with text stays on that text's
line, in run order, with its bottom edge on the baseline; in the IR it rides
`Run::inline_box`. Pictures with no text beside them remain `Image` or
`InlineImages` blocks.
DOCX old-style (VML) WordArt and watermarks are drawn as Word draws them, their
words being searchable text. Their letter spacing, flips, 3-D depth, and
pattern and picture fills are not applied, and radial gradients are drawn as
linear ones. Text runs under WordArt placed on the page or its margins that Word
would wrap it around, and in a table cell it goes below instead of beside.

DOCX picture crops apply per picture, including body, header and footer images.
Crops extending beyond the original image are not yet rendered.
Published library builds can omit DOCX picture rotation.

Damaged DOCX PNG pictures recover available pixels with warnings and keep their
drawing extent; undecodable headers use a black placeholder. Partial previews
may differ from Word's damaged-image rendering.

DOCX line-based section page borders support page/text offsets, per-edge paint,
first-page selection, and front/back placement. Custom `FlowPage` values use
`page_borders: None` to omit decorations. Decorative art borders are not supported.

DOCX legal numbering renders a list level's placeholders as decimal, preserving
the parent's own format. On/off flags and complete level overrides are honored.
Numbering-level run properties format marker fonts, sizes, weight and color
without changing body text. Inline prefixes retain ancestor counters, decimal
and zero-padded decimal, alphabetic and Roman formats, and literal label text.
Inline markers retain their size without stretching body line spacing.
Custom `TextStyle` values use `line_box: None` for automatic run edges.

DOCX child numbering supports never-restart and earlier-level restart rules;
omitted rules restart after any higher-level item. Word ignores restart rules
inside complete level overrides. Skipped child levels retain their actual style
and indentation. Skipped resettable ancestors advance later visible counters;
child levels with restart values of 0 or above 7 count physical items only.
Child restart values 1–7
suppress markers and numbering indents when they name the same/later level;
root flags are ignored. Wide numbered markers with tab suffixes advance the
first body line to default or custom left tab stops. Space/nothing suffixes
place list text after the marker, including inline numbers; continuations keep
their indent. Tabs in a list item's first paragraph, when it has a hanging
indent, advance from where its text starts to the paragraph's next stop,
counted from the margin.

DOCX body paragraph tabs also count stops and the default grid from the margin,
past the paragraph's left and first-line indents. When a tab's left or default
stop leaves no room for the next word before the line's end, the tab and that
word start the next line. A line left holding only tabs keeps their runs'
height. Centred, right and decimal stops keep their field on the line.
A negative left or right indent widens a body paragraph's lines into the
margin, as Word does; table cells still clamp it to zero until they clip their
content at the cell edge (#2261). A body list item's marker likewise starts at
its signed left indent minus its hanging span, and its lines at the signed left
indent, even left of the margin. While a paragraph style's `w:ind` still
stands in for a direct `w:numPr` level's (#2383), such an item keeps its marker
at the margin.

DOCX section body text supports top, centered and bottom page alignment,
including paragraph after-spacing and page breaks. Continuous sections use their
common alignment; mixed alignments fall back to top on their shared explicit
page. Automatic pagination within mixed continuous sections is approximate and
warns. Vertical justification (`both`) warns and retains top-aligned content.
Custom `FlowPage` values use `vertical_alignment: None` for top alignment.

DOCX section line numbering supports intervals, starts, page/section restarts,
continuous numbering and margin clearance. The start is a zero-based offset
(default 0 displays 1). A missing or zero interval disables numbering.
Numbers use the document default font;
custom line-number styles and paragraph suppression are not supported. Multi-column
number placement follows Typst's outside-margin behavior. Custom `FlowPage` values
use `line_numbering: None` to disable numbering.

DOCX and PPTX default language tags set the PDF language and text-layout language.
Per-run languages and DOCX East Asian/complex-script language tags are not yet used.

Automatic hyphenation is off unless enabled in the DOCX document settings.
Paragraph-level suppression and advanced hyphenation controls are not yet supported.

XLSX workbooks with cells beyond Excel's 16,384-column or 1,048,576-row grid
are rejected before layout expansion.

A workbook whose shared string table holds an item longer than Excel's
32,767-character cell limit is rejected as well, before the reader copies that
item into every cell referencing it.

## Workspace Crates

| Crate | Published | Purpose |
|-------|-----------|---------|
| `office2pdf` | [crates.io](https://crates.io/crates/office2pdf) | Conversion library (this README) |
| `office2pdf-cli` | [crates.io](https://crates.io/crates/office2pdf-cli) | Command-line interface |
| `ooxml-package` | not yet | Lossless OPC (OOXML container) model: byte-for-byte round trip, dirty-part tracking, surgical save |
| `pptx-model` | not yet | Lossless, editable PPTX model over `ooxml-package`: slide enumeration, surgical text-run edits |

`ooxml-package` and `pptx-model` are the foundation for round-trip OOXML
editing: a load/save cycle preserves every package part — including parts and
XML they do not model — and saving rewrites only edited entries. The
`office2pdf` rendering pipeline stays a derived projection for PDF
preview/export; it is not the editable source of truth.

`ooxml-package` is unpublished. Its public `PackageError::Container` variant
exposes `zip::ZipError` from ZIP 9, so maintainers must choose the crate's
semver/API compatibility strategy before publication. ZIP 9 cannot preserve an
invalid DOS timestamp while raw-copying an entry; `ooxml-package` rejects
entries when ZIP 9 reports an invalid DOS timestamp during load, before a
rewrite can normalize it. Round-trip tests cover valid, matching timestamps
in the local and central ZIP headers of untouched entries.

DOCX internal HTML/MHTML `altChunk` imports retain text, inline formatting,
headings, basic tables, and simple lists. Tag/class/id and inline CSS support
font, color, alignment, spacing, indentation, and cell widths. Images and row
spans in imports emit warnings while retaining surrounding text; RTF and
external imports are skipped with warnings. This is not a browser CSS engine.

## DOCX compatibility triage

The [docxide-pdf reference](references/docxide-pdf.md) documents a pinned external
Word-reference corpus and its current baseline. With that checkout and a current
CLI build, run `scripts/audit_docxide_corpus.py --help` for repeatable conversion,
page-count, and searchable-text triage. Geometry, pixels, fonts, and direct visual
inspection remain required before calling a document correct.

The render differ labels the raw 5% pixel-difference mask so thin horizontal
and vertical rules survive the cluster census. Its 20pt² reporting floor does
not establish materiality: inspect smaller marks and disconnected hairline
fragments even when no cluster is listed.

Picture outlines in PPTX and cached DOCX drawings retain ellipse, rounded-rectangle
and custom-path geometry, line opacity, and picture flips/rotation.
PPTX shapes also paint `<a:alpha>` on their outlines and on solid or gradient
fills, including colours supplied by `<p:style>` fill and line references.
A shape casts its outer shadow from what it paints, each fill and outline at
its own alpha, so an unfilled shape's shadow is a ring under its outline.
PPTX click actions become PDF links: an external URL becomes a URI link, and a
slide jump or a next/previous/first/last-slide jump becomes a link to the page
that slide prints on. A jump to a slide that is not printed is dropped. A
shape's link covers its bounding box. Actions on shapes nested inside a group
are not yet linked, and neither are links on charts or SmartArt; the group's
own action and the text runs inside it are.

DOCX body SmartArt imports saved drawing caches as vector shapes and searchable
text, inline or anchored in Word flow. The IR represents them as `DrawingGroup`
blocks; inline frames reserve their effect extents. Picture fills apply source
crops and signed stretch rectangles before shape clipping. Unavailable linked caches
and unsupported per-path painting produce warnings.
Header/footer and hyperlinked diagrams are not yet imported.

## Unattended issue runner

With Git, Python 3, authenticated `gh` with repository write access, and the selected
agent CLI logged in, run a single attempt from a trusted repository:

```sh
scripts/issue_loop.sh --agent codex --expect-user developer0hye --max-issues 1
scripts/issue_loop_watch.py --agent codex --dump 20
```

Claude remains the default. Both agents start fresh per issue and use the same
queue, prior-attempt history, main-check preflight, and optional `--reflect-every N`
prompt-improvement proposer; reflection opens a PR for review and must not merge it.
The Codex adapter uses CLI authentication, structured reports and JSONL events,
with `--max-runtime 7200` seconds by default instead of Claude's `--max-turns`.
`--model NAME` selects either CLI's model. The default Codex sandbox is
`danger-full-access` with approvals disabled; `--codex-sandbox` can restrict it.

Each attempt keeps its prompt, report and outcome, plus the transcript and exact
session ID when emitted by the CLI,
under `target/issue-loop-logs/runs/issue-N/`; Codex also writes live `events.jsonl`
and `events.stderr.log`. Inspect past runs with `scripts/issue_loop_history.py list`.
API failures abort rather than indicate an empty queue; Codex setup failures stop
without blocking an issue, and timeouts stop its process group. A final report is
not completion proof: the runner checks GitHub issue/PR state for progress, while
the agent must complete and verify CI, merge and cleanup under `AGENTS.md`.
Progress counts use every page of the repository's merged and open PR listings,
matching issue references in PR bodies without relying on the search index.
Inspect an issue's merged count and newest open citing PR with
`scripts/issue_loop.sh --print-progress N`; an API failure returns an error
without reporting a partial count.
See `scripts/issue_loop.sh --help` for limits, paths and stop behavior.

## Contributing files

Before attaching files to help improve office2pdf, complete a security review
and obtain your organization's internal approval for public sharing where
applicable. Submitters are responsible for authorized, lawful disclosure;
office2pdf and its maintainers disclaim related liability to the extent
permitted by applicable law. Read the [submission policy](CONTRIBUTING.md)
before submitting documents, screenshots, logs, or test fixtures.

Visual PRs follow the [evidence contract](assets/bugfixes/README.md) and finish
the [memory and speed pass](AGENTS.md#final-memory-and-speed-pass) after visual
acceptance. CI requires its completion record or a non-placeholder exemption
explanation; review verifies no runtime impact for exemptions, measurements,
and any revalidation.

## License

Licensed under [Apache License, Version 2.0](LICENSE).
