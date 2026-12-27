use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process;

use anyhow::{Context, Result};
use clap::Parser;
use office2pdf::config::{
    ConvertOptions, DateOrder, Layout, PaperSize, PdfStandard, SlideDate, SlideMoment, SlideRange,
    XlsxUiScript,
};
use office2pdf::pdf_ops;

#[cfg(feature = "server")]
mod metrics;
#[cfg(feature = "server")]
mod server;

#[derive(clap::Subcommand)]
enum Commands {
    /// Merge multiple PDF files into one
    Merge {
        /// Input PDF files to merge
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Output file path
        #[arg(short, long, default_value = "merged.pdf")]
        output: PathBuf,
    },
    /// Split a PDF into parts by page ranges
    Split {
        /// Input PDF file
        input: PathBuf,
        /// Page ranges (e.g. "1-5,10-15")
        #[arg(long, required = true, value_delimiter = ',')]
        pages: Vec<String>,
        /// Output directory for split files
        #[arg(long, default_value = ".")]
        outdir: PathBuf,
    },
    #[cfg(feature = "server")]
    /// Start an HTTP server for document conversion
    Serve {
        /// Host address to bind to
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Port to listen on
        #[arg(long, default_value_t = 3000)]
        port: u16,
    },
}

#[derive(Parser)]
#[command(
    name = "office2pdf",
    version,
    about = "Convert DOCX, XLSX, PPTX to PDF",
    subcommand_negates_reqs = true,
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Input file paths (.docx, .xlsx, .pptx)
    #[arg(required = true)]
    inputs: Vec<PathBuf>,

    /// Output PDF file path (only valid with a single input file)
    #[arg(short, long, conflicts_with = "outdir")]
    output: Option<PathBuf>,

    /// Output directory for converted files
    #[arg(long)]
    outdir: Option<PathBuf>,

    /// XLSX sheet names to include (comma-separated, e.g. "Sheet1,Data").
    /// Naming a hidden sheet prints it; otherwise hidden sheets are skipped.
    #[arg(long, value_delimiter = ',')]
    sheets: Option<Vec<String>>,

    /// UI script of the Excel whose printing XLSX output reproduces (hangul, latin);
    /// decides the theme face of scheme fonts. Default: hangul
    #[arg(long, value_parser = XlsxUiScript::parse)]
    xlsx_ui_script: Option<XlsxUiScript>,

    /// Day, month and year order of XLSX short dates (built-in formats 14
    /// and 22), which Excel takes from the regional settings: mdy
    /// (m/d/yyyy), dmy (dd/mm/yyyy, and built-ins 15, 16, 20 and 21, the
    /// [$-F800]/[$-F400] system long date and time and the negatives of
    /// built-ins 37 to 40 as UK Excel prints them)
    /// or ymd (yyyy-mm-dd). Default: mdy
    #[arg(long, value_parser = DateOrder::parse, value_name = "ORDER")]
    date_order: Option<DateOrder>,
    /// Platform whose Excel layout XLSX output reproduces (mac, windows):
    /// windows lays out the grid (column widths, row heights, margins) and
    /// cell text as Excel on Windows prints them. Default: mac
    #[arg(long, value_parser = Layout::parse)]
    layout: Option<Layout>,

    /// Most pages one XLSX sheet prints across; columns past them are clipped,
    /// with a warning. 0 prints every column (a cell far to the right can then
    /// add thousands of pages). Default: 12
    #[arg(long, value_name = "N")]
    max_page_columns: Option<usize>,

    /// Leave out XLSX pages with nothing printed on them (a header or footer
    /// alone does not count). Excel prints them. Page numbers in headers and
    /// footers still count them; ignored with --tagged, --pdf-ua or an
    /// accessible --pdf-a level (a-1a, a-2a, a-3a).
    #[arg(long)]
    skip_empty_pages: bool,

    /// Collapse runs of XLSX columns that are empty on every row and at
    /// least a page wide, so far-off content moves next to the rest (not on a
    /// sheet printing its headings). Narrower gaps, such as spacer columns,
    /// are kept. Excel prints them.
    #[arg(long)]
    skip_empty_columns: bool,

    /// Print XLSX formula results as the file caches them. Default: formulas
    /// are recalculated as Excel does when it opens a workbook to print it.
    #[arg(long)]
    keep_cached_values: bool,
    /// Print XLSX rows the workbook hides, AutoFilter-hidden rows among them;
    /// default: omitted, as Excel and LibreOffice print
    #[arg(long)]
    include_hidden_rows: bool,

    /// Print XLSX columns the workbook hides; default: omitted, as Excel and
    /// LibreOffice print
    #[arg(long)]
    include_hidden_columns: bool,

    /// Print the whole text of an XLSX cell that does not wrap; default: only
    /// the first 1,024 characters of each text run, as Excel prints (UTF-16
    /// code units, so an emoji counts two). Wrapped cells print whole either
    /// way
    #[arg(long)]
    print_full_cell_text: bool,

    /// Print the names in PPTX, XLSX and DOCX charts whole where Office cuts them short or leaves them out for want of room, so that they can be searched and redacted; they may then overlap other parts of the chart, and charts in XLSX and DOCX files are laid out as Office on Windows does. Dates left out between others on a date axis stay out; default: cut, as Office exports
    #[arg(long)]
    print_full_chart_text: bool,

    /// Let the XLSX header/footer field &Z print the input file's folder.
    /// Default: &Z prints nothing, so the PDF never shows where the input
    /// lives on this machine
    #[arg(long)]
    allow_folder_printing: bool,

    /// Text the XLSX header/footer field &D (print date) prints, such as
    /// 18/12/2026; Excel prints the date of printing. Default: nothing
    #[arg(long, value_name = "TEXT")]
    xlsx_print_date: Option<String>,

    /// Text the XLSX header/footer field &T (print time) prints, such as
    /// 13:13; Excel prints the time of printing. Default: nothing
    #[arg(long, value_name = "TEXT")]
    xlsx_print_time: Option<String>,

    /// PPTX slide range by original one-based source position (e.g. "1-5" or "3").
    /// Hidden slides stay omitted unless --include-hidden-slides is set.
    #[arg(long)]
    slides: Option<String>,

    /// Include PPTX slides marked hidden (show="0" or show="false"); default: omitted
    #[arg(long)]
    include_hidden_slides: bool,

    /// Print PPTX objects hidden in the Selection Pane or without a position, text cut off by its box, SmartArt items its layout leaves out, and chart names whole; default: omitted, as PowerPoint exports
    #[arg(long)]
    include_hidden_objects: bool,

    /// Shrink PPTX text to fit a box set to shrink it, where the file saves no scale; default: full size, as PowerPoint exports
    #[arg(long)]
    shrink_overflowing_text: bool,

    /// What PPTX date fields print: export (the date and time of this conversion, UTC, as PowerPoint
    /// does), stored (the text saved in the file), or a date such as 2026-12-16 or 2026-12-16T18:53:00.
    /// Default: export, or the time in SOURCE_DATE_EPOCH if that is set
    #[arg(long, value_name = "WHEN", value_parser = SlideDate::parse)]
    slide_date: Option<SlideDate>,

    /// Print bent PPTX WordArt as ordinary straight text; default: bent, as PowerPoint exports
    #[arg(long)]
    straighten_wordart: bool,

    /// Print text without shadows, glows, reflections, bevels and other effects that copy its shape as a picture, so that it can be searched and redacted. Warns of pages where some text still cannot be seen: transparent, covered, or hard to tell from the colour behind it. Not covered: words inside pictures and the effects of those pictures. In Word files only old-style WordArt and watermarks print effects, and in Excel files no text does, but both get the warnings too; default: with them, as PowerPoint and Word export
    #[arg(long)]
    disable_text_effects: bool,

    /// Print PPTX glows and soft shadows in the colours the file states; default: red and blue exchanged, as PowerPoint exports
    #[arg(long)]
    true_effect_colors: bool,

    /// Produce PDF/A compliant output for archival purposes: PDF/A-2b, or the
    /// level given as --pdf-a=LEVEL (a-1b, a-1a, a-2b, a-2u, a-2a, a-3b, a-3u,
    /// a-3a, a-4, a-4f, a-4e)
    // `require_equals` keeps `--pdf-a report.docx` from reading the input path
    // as a level.
    #[arg(
        long = "pdf-a",
        value_name = "LEVEL",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "a-2b",
        value_parser = PdfStandard::parse
    )]
    pdf_a: Option<PdfStandard>,

    /// Paper size for output (a4, letter, legal)
    #[arg(long)]
    paper: Option<String>,

    /// XLSX paper for a sheet with no print settings of its own, standing in
    /// for Excel's own default paper (a4, letter, legal). Default: a4.
    /// Sheets that set their paper keep it; --paper overrides both.
    #[arg(long, value_parser = PaperSize::parse)]
    default_paper: Option<PaperSize>,

    /// With --default-paper letter, print XLSX sheets that declare A4 on
    /// Letter, shrunk unless fitted to pages, as Excel's "Scale content for A4
    /// or 8.5 x 11" paper sizes" does (on by default in US English Office)
    #[arg(long)]
    map_paper: bool,

    /// Additional font directory to search (can be repeated)
    #[arg(long = "font-path")]
    font_path: Vec<PathBuf>,

    /// Read every installed font on each run. Default: what each font
    /// declares is saved in the user's cache directory (or the file
    /// OFFICE2PDF_FONT_INDEX names) and only new or changed fonts are read
    #[arg(long)]
    no_font_index: bool,

    /// Force landscape orientation
    #[arg(long)]
    landscape: bool,

    /// Produce tagged PDF with document structure tags for accessibility
    #[arg(long)]
    tagged: bool,

    /// Produce PDF/UA-1 compliant output for universal accessibility (implies --tagged)
    #[arg(long = "pdf-ua")]
    pdf_ua: bool,

    /// Enable streaming mode for large XLSX files (compiles page-aligned row chunks)
    #[arg(long)]
    streaming: bool,

    /// Target chunk size (rows) for streaming mode (default: 1000)
    #[arg(long, default_value = None)]
    streaming_chunk_size: Option<usize>,

    /// Print per-stage timing metrics to stderr
    #[arg(long)]
    metrics: bool,

    /// Number of parallel conversion jobs (default: number of CPU cores)
    #[arg(short = 'j', long, default_value_t = 0)]
    jobs: usize,
}

/// Result of a batch conversion.
struct BatchResult {
    /// Successfully converted files: (input, output) pairs.
    succeeded: Vec<(PathBuf, PathBuf)>,
    /// Failed files: (input, error message) pairs.
    failed: Vec<(PathBuf, String)>,
}

fn main() {
    if let Err(err) = run() {
        eprintln!("Error: {err:#}");
        process::exit(1);
    }
}

/// Determine the output path for a given input file.
fn determine_output_path(input: &Path, output: Option<&Path>, outdir: Option<&Path>) -> PathBuf {
    if let Some(out) = output {
        out.to_path_buf()
    } else if let Some(dir) = outdir {
        let filename = input.file_name().unwrap_or_default();
        dir.join(filename).with_extension("pdf")
    } else {
        input.with_extension("pdf")
    }
}

/// Convert a single file and write the PDF output.
fn convert_single(
    input: &Path,
    output: &Path,
    options: &ConvertOptions,
    show_metrics: bool,
) -> Result<()> {
    let result = office2pdf::convert_with_options(input, options)
        .with_context(|| format!("converting {:?}", input))?;

    let mut seen_warnings = HashSet::new();
    for warning in &result.warnings {
        let rendered = warning.to_string();
        if seen_warnings.insert(rendered.clone()) {
            eprintln!("Warning: {rendered}");
        }
    }

    if show_metrics && let Some(ref m) = result.metrics {
        eprintln!("--- Metrics: {:?} ---", input);
        eprintln!("  Parse:   {:?}", m.parse_duration);
        eprintln!("  Codegen: {:?}", m.codegen_duration);
        eprintln!("  Compile: {:?}", m.compile_duration);
        eprintln!("  Total:   {:?}", m.total_duration);
        eprintln!("  Input:   {} bytes", m.input_size_bytes);
        eprintln!("  Output:  {} bytes", m.output_size_bytes);
        eprintln!("  Pages:   {}", m.page_count);
    }

    std::fs::write(output, result.pdf)
        .with_context(|| format!("writing output to {:?}", output))?;

    Ok(())
}

/// Handle a CLI subcommand.
fn handle_command(cmd: Commands) -> Result<()> {
    match cmd {
        Commands::Merge { files, output } => {
            let inputs: Vec<Vec<u8>> = files
                .iter()
                .map(|f| std::fs::read(f).with_context(|| format!("reading {:?}", f)))
                .collect::<Result<_>>()?;

            let refs: Vec<&[u8]> = inputs.iter().map(|v| v.as_slice()).collect();
            let merged = pdf_ops::merge(&refs).map_err(|e| anyhow::anyhow!("{e}"))?;

            std::fs::write(&output, merged)
                .with_context(|| format!("writing output to {:?}", output))?;

            println!("Merged {} files -> {:?}", files.len(), output);
            Ok(())
        }
        Commands::Split {
            input,
            pages,
            outdir,
        } => {
            let data = std::fs::read(&input).with_context(|| format!("reading {:?}", input))?;

            let ranges: Vec<pdf_ops::PageRange> = pages
                .iter()
                .map(|s| {
                    pdf_ops::PageRange::parse(s)
                        .map_err(|e| anyhow::anyhow!("invalid page range '{s}': {e}"))
                })
                .collect::<Result<_>>()?;

            let parts = pdf_ops::split(&data, &ranges).map_err(|e| anyhow::anyhow!("{e}"))?;

            std::fs::create_dir_all(&outdir)
                .with_context(|| format!("creating output directory {:?}", outdir))?;

            let stem = input.file_stem().unwrap_or_default().to_string_lossy();

            for (i, (part, range)) in parts.iter().zip(ranges.iter()).enumerate() {
                let filename = format!("{}_pages_{}-{}.pdf", stem, range.start, range.end);
                let out_path = outdir.join(&filename);
                std::fs::write(&out_path, part)
                    .with_context(|| format!("writing {:?}", out_path))?;
                println!(
                    "Split part {} (pages {}-{}) -> {:?}",
                    i + 1,
                    range.start,
                    range.end,
                    out_path
                );
            }
            Ok(())
        }
        #[cfg(feature = "server")]
        Commands::Serve { host, port } => server::start_server(&host, port),
    }
}

/// Convert multiple files independently, collecting results.
///
/// When `jobs > 1` and there are multiple inputs, files are converted in
/// parallel using a rayon thread pool. `jobs == 0` means "use all available
/// CPU cores" (rayon's default).
fn convert_batch(
    inputs: &[PathBuf],
    outdir: Option<&Path>,
    options: &ConvertOptions,
    show_metrics: bool,
    jobs: usize,
) -> BatchResult {
    let convert_one = |input: &PathBuf| -> Result<(PathBuf, PathBuf), (PathBuf, String)> {
        let output_path = determine_output_path(input, None, outdir);
        match convert_single(input, &output_path, options, show_metrics) {
            Ok(()) => {
                println!("Converted: {:?} -> {:?}", input, output_path);
                Ok((input.clone(), output_path))
            }
            Err(err) => {
                eprintln!("Failed: {:?}: {err:#}", input);
                Err((input.clone(), format!("{err:#}")))
            }
        }
    };

    let effective_jobs = if jobs == 0 {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
    } else {
        jobs
    };

    let results: Vec<_> = if effective_jobs > 1 && inputs.len() > 1 {
        use rayon::iter::{IntoParallelRefIterator, ParallelIterator};
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(effective_jobs)
            .build()
            .expect("failed to create rayon thread pool");
        pool.install(|| inputs.par_iter().map(convert_one).collect())
    } else {
        inputs.iter().map(convert_one).collect()
    };

    let mut batch = BatchResult {
        succeeded: Vec::new(),
        failed: Vec::new(),
    };
    for r in results {
        match r {
            Ok(pair) => batch.succeeded.push(pair),
            Err(pair) => batch.failed.push(pair),
        }
    }
    batch
}

/// The moment of the conversion, or the one `SOURCE_DATE_EPOCH` sets for
/// reproducible output (<https://reproducible-builds.org/specs/source-date-epoch/>).
fn default_slide_date(source_date_epoch: Option<&str>) -> SlideDate {
    source_date_epoch
        .and_then(|seconds| seconds.trim().parse().ok())
        .map_or(SlideDate::Export, |seconds| {
            SlideDate::At(SlideMoment::from_unix_seconds(seconds))
        })
}

fn build_convert_options(
    cli: &Cli,
    slide_range: Option<SlideRange>,
    pdf_standard: Option<PdfStandard>,
    paper_size: Option<PaperSize>,
) -> ConvertOptions {
    ConvertOptions {
        sheet_names: cli.sheets.clone(),
        xlsx_ui_script: cli.xlsx_ui_script.unwrap_or_default(),
        date_order: cli.date_order.unwrap_or_default(),
        layout: cli.layout.unwrap_or_default(),
        slide_range,
        include_hidden_slides: cli.include_hidden_slides,
        include_hidden_objects: cli.include_hidden_objects,
        shrink_overflowing_text: cli.shrink_overflowing_text,
        straighten_wordart: cli.straighten_wordart,
        disable_text_effects: cli.disable_text_effects,
        true_effect_colors: cli.true_effect_colors,
        slide_date: cli.slide_date.unwrap_or_else(|| {
            default_slide_date(std::env::var("SOURCE_DATE_EPOCH").ok().as_deref())
        }),
        include_hidden_rows: cli.include_hidden_rows,
        include_hidden_columns: cli.include_hidden_columns,
        print_full_cell_text: cli.print_full_cell_text,
        print_full_chart_text: cli.print_full_chart_text,
        pdf_standard,
        paper_size,
        default_paper_size: cli.default_paper.clone(),
        map_paper_size: cli.map_paper,
        font_paths: cli.font_path.clone(),
        font_bytes: Vec::new(),
        last_resort_font_family: None,
        landscape: if cli.landscape { Some(true) } else { None },
        tagged: cli.tagged,
        pdf_ua: cli.pdf_ua,
        streaming: cli.streaming,
        streaming_chunk_size: cli.streaming_chunk_size,
        max_page_columns: cli.max_page_columns,
        skip_empty_pages: cli.skip_empty_pages,
        skip_empty_columns: cli.skip_empty_columns,
        keep_cached_values: cli.keep_cached_values,
        // Each input's own path, filled in per file by `convert_with_options`.
        source_path: None,
        allow_folder_printing: cli.allow_folder_printing,
        xlsx_print_date: cli.xlsx_print_date.clone(),
        xlsx_print_time: cli.xlsx_print_time.clone(),
    }
}

/// The file the saved font index is kept in: none with `--no-font-index`,
/// else the file `OFFICE2PDF_FONT_INDEX` names, else the user's cache
/// directory.
fn font_index_file(no_font_index: bool, named: Option<std::ffi::OsString>) -> Option<PathBuf> {
    if no_font_index {
        return None;
    }
    match named.filter(|named| !named.is_empty()) {
        Some(named) => Some(PathBuf::from(named)),
        None => office2pdf::default_font_index_file(),
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    office2pdf::set_font_index_file(font_index_file(
        cli.no_font_index,
        std::env::var_os("OFFICE2PDF_FONT_INDEX"),
    ));

    // Handle subcommands
    if let Some(cmd) = cli.command {
        return handle_command(cmd);
    }

    // --output is only valid with a single input file
    if cli.inputs.len() > 1 && cli.output.is_some() {
        anyhow::bail!("--output cannot be used with multiple input files; use --outdir instead");
    }

    let slide_range = cli
        .slides
        .as_ref()
        .map(|s| SlideRange::parse(s))
        .transpose()
        .map_err(|e| anyhow::anyhow!("invalid --slides value: {e}"))?;

    let paper_size = cli
        .paper
        .as_ref()
        .map(|s| PaperSize::parse(s))
        .transpose()
        .map_err(|e| anyhow::anyhow!("invalid --paper value: {e}"))?;

    let options = build_convert_options(&cli, slide_range, cli.pdf_a, paper_size);

    // Create outdir if specified and doesn't exist
    if let Some(ref outdir) = cli.outdir {
        std::fs::create_dir_all(outdir)
            .with_context(|| format!("creating output directory {:?}", outdir))?;
    }

    let show_metrics = cli.metrics;

    // Single file with explicit --output
    if let Some(output) = cli.output {
        let input = &cli.inputs[0];
        convert_single(input, &output, &options, show_metrics)?;
        println!("Converted: {:?} -> {:?}", input, output);
        return Ok(());
    }

    // Batch conversion (works for 1 or many files)
    let result = convert_batch(
        &cli.inputs,
        cli.outdir.as_deref(),
        &options,
        show_metrics,
        cli.jobs,
    );

    // Print summary when there are multiple files
    let total = result.succeeded.len() + result.failed.len();
    if total > 1 {
        println!(
            "\nSummary: {} succeeded, {} failed (out of {} files)",
            result.succeeded.len(),
            result.failed.len(),
            total
        );
        if !result.failed.is_empty() {
            println!("Failed files:");
            for (path, err) in &result.failed {
                println!("  {:?}: {err}", path);
            }
        }
    }

    if !result.failed.is_empty() {
        process::exit(1);
    }

    Ok(())
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
