//! Column-wise pagination for sheets wider than the printable page.
//!
//! Excel prints columns that overflow the page width on subsequent pages
//! (default order: down, then over). office2pdf previously clipped them at
//! the right page edge, silently losing content.
//!
//! An unwrapped line that spills past a page-column boundary is printed
//! again on the next page-column, shifted left by the width already printed
//! (issue #1381); see [`slice_table_columns`].
//!
//! A drawing-only sheet has no columns to split on, so its page-columns come
//! from the drawings' extents instead ([`split_drawing_only_page`],
//! issue #713).

use crate::error::ConvertWarning;
use crate::ir::{
    Block, HFInline, HeaderFooter, SheetChart, SheetClipWindow, SheetMergeRowWindow,
    SheetMergeWindow, SheetPage, Table, TableCell, TableRow,
};

/// The pages one sheet page splits into across its width, and how many
/// page-columns the page-column cap kept from printing.
#[derive(Debug)]
pub(super) struct ColumnSplit {
    pub(super) pages: Vec<SheetPage>,
    /// Page-columns past the cap that hold something to print. With the
    /// sheet splitter, their columns are squeezed onto the last printed
    /// page-column and clipped at its edge; with the drawing-only splitter,
    /// the drawings' parts there are dropped. Zero when nothing was clipped,
    /// including when the columns past the cap are blank and the sheet
    /// prints neither gridlines nor headings.
    pub(super) clipped_page_columns: usize,
    /// The cap that was applied (`None`: no cap), for the warning.
    pub(super) max_page_columns: Option<usize>,
}

impl ColumnSplit {
    /// The pages, after recording a warning (once per sheet) when the cap
    /// clipped columns: nothing else in the output shows they are missing.
    pub(super) fn into_pages(self, warnings: &mut Vec<ConvertWarning>) -> Vec<SheetPage> {
        if self.clipped_page_columns > 0
            && let (Some(cap), Some(first)) = (self.max_page_columns, self.pages.first())
        {
            let warning = ConvertWarning::PartialElement {
                format: "XLSX".to_string(),
                element: format!("sheet \"{}\"", first.name),
                detail: format!(
                    "needs {} page-columns across; the content past page-column {cap} is \
                     clipped (raise max_page_columns, CLI --max-page-columns, to print it)",
                    cap + self.clipped_page_columns
                ),
            };
            if !warnings.contains(&warning) {
                warnings.push(warning);
            }
        }
        self.pages
    }
}

/// Applies the page-column cap (`None` = no cap) to the number of
/// page-columns a sheet needs, returning how many print and how many are cut.
/// A cap below one still prints the first page-column.
fn cap_page_columns(needed: usize, max_page_columns: Option<usize>) -> (usize, usize) {
    match max_page_columns.map(|cap| cap.max(1)) {
        Some(cap) if needed > cap => (cap, needed - cap),
        _ => (needed, 0),
    }
}

/// Worksheet print scaling: an explicit percentage, or fit-to-page bounds.
/// Fit-to-page takes precedence; among its two bounds Excel obeys the tighter.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct SheetFit {
    /// Whether `<sheetPr><pageSetUpPr fitToPage="1"/>` selects fit-to-page.
    ///
    /// This is not implied by the two bounds below: a sheet can select
    /// fit-to-page and still leave both directions unbounded
    /// (`fitToWidth="0" fitToHeight="0"`), which scales nothing but does
    /// suppress [`Self::print_percentage`] (issue #1817).
    pub(super) fits_to_page: bool,
    /// `<pageSetup scale>` as the sheet declares it — Excel's "Adjust to: N%
    /// normal size". Already filtered to a percentage that changes a
    /// dimension, so it always scales once it is the selected mode
    /// (issue #1817).
    pub(super) print_percentage: Option<u32>,
    /// `fitToWidth` when it binds; `None` leaves the column direction free.
    pub(super) pages_wide: Option<u32>,
    /// `fitToHeight` when it binds; `None` leaves the row direction free.
    pub(super) pages_tall: Option<u32>,
    /// The printed grid height of the *whole* sheet in points, which is what
    /// the row bound is measured against. The page handed to pagination may
    /// carry one streaming chunk or one explicit-break segment of that sheet,
    /// so its own rows cannot supply the total. Unread when `pages_tall` is
    /// `None`.
    pub(super) sheet_height_pt: f64,
    /// The most the sheet's other print areas leave the scale: Excel fits
    /// them all at the smallest any of them needs. See [`AreaPager`].
    pub(super) scale_limit: Option<f64>,
}

/// Where a sheet starts new pages by hand, and which way its pages run.
#[derive(Debug, Clone, Default)]
pub(super) struct PageFlow {
    /// The printed columns a manual break puts at the left of a new page.
    pub(super) column_starts: Vec<usize>,
    /// The rows a manual break puts at the top of a new page. Only a sheet
    /// of drawings alone is split on them here; the rows of any other are
    /// built one part at a time.
    pub(super) row_starts: Vec<usize>,
    /// `pageOrder="overThenDown"`: the pages across print before those down.
    pub(super) over_then_down: bool,
    /// Whether the pages belong to a print area, whose every page prints,
    /// blank or not.
    pub(super) fills_print_area: bool,
    /// Whether the sheet states print titles. Windows Excel then ends no
    /// page-column early.
    pub(super) has_print_titles: bool,
    /// Whether a last page-column with drawings and no cells ends at their
    /// last page, as Windows Excel's does, rather than running down the rows.
    pub(super) ends_at_drawings: bool,
}

/// A sheet page built but not yet split into printed pages.
pub(super) struct UnsplitPage {
    pub(super) page: SheetPage,
    pub(super) title_columns: Option<(usize, usize)>,
    pub(super) fit: SheetFit,
    pub(super) page_top_labels: Option<super::pivot_titles::PageTopLabels>,
    pub(super) flow: PageFlow,
}

/// Holds the parts of a print area until all are built, as its pages are
/// ordered over all of them, and those of a sheet fitted to pages until all
/// its areas are, as the smallest scale any of them needs scales them all.
#[derive(Default)]
pub(super) struct AreaPager {
    /// The areas waiting, each with its parts down the sheet: one, or one
    /// between each two manual row breaks.
    waiting: Vec<Vec<UnsplitPage>>,
    /// Whether the last of them still lacks parts.
    area_open: bool,
    scale_limit: Option<f64>,
}

impl AreaPager {
    /// Take one more part, and return the areas now settled.
    pub(super) fn push(
        &mut self,
        page: UnsplitPage,
        ends_area: bool,
        in_last_area: bool,
    ) -> Vec<Vec<UnsplitPage>> {
        let fits_to_page: bool = page.fit.fits_to_page;
        if fits_to_page {
            self.scale_limit = [self.scale_limit, page_fit_scale(&page.page, page.fit)]
                .into_iter()
                .flatten()
                .reduce(f64::min);
        }
        match self.waiting.last_mut().filter(|_| self.area_open) {
            Some(area) => area.push(page),
            None => self.waiting.push(vec![page]),
        }
        self.area_open = !ends_area;
        if !ends_area || (fits_to_page && !in_last_area) {
            return Vec::new();
        }
        let mut settled: Vec<Vec<UnsplitPage>> = std::mem::take(&mut self.waiting);
        for page in settled.iter_mut().flatten() {
            page.fit.scale_limit = self.scale_limit;
        }
        settled
    }
}

/// The printed pages of one print area, from its parts down the sheet, in
/// the order Excel prints them: down each page-column over all the parts,
/// or, with `over_then_down`, across each page-row.
pub(super) fn split_settled_area(
    parts: Vec<UnsplitPage>,
    header_footer_scales_with_doc: bool,
    max_page_columns: Option<usize>,
) -> ColumnSplit {
    let over_then_down: bool = parts.first().is_some_and(|part| part.flow.over_then_down);
    let fills_print_area: bool = parts.first().is_some_and(|part| part.flow.fills_print_area);
    let has_print_titles: bool = parts.first().is_some_and(|part| part.flow.has_print_titles);
    let ends_at_drawings: bool = parts.first().is_some_and(|part| part.flow.ends_at_drawings);
    let used_end: usize = (parts.iter())
        .map(|part| used_column_end(&part.page.table))
        .max()
        .unwrap_or(0);
    let mut clipped_page_columns: usize = 0;
    let mut parts: Vec<PageColumns> = parts
        .into_iter()
        .map(|part| {
            let split = split_page_columns(
                part,
                used_end,
                header_footer_scales_with_doc,
                max_page_columns,
            );
            clipped_page_columns = clipped_page_columns.max(split.clipped_page_columns);
            split
        })
        .collect();
    if !fills_print_area && !has_print_titles {
        if over_then_down {
            end_page_row_at_last_ink(&mut parts);
        } else {
            end_sequence_at_last_ink(&mut parts, ends_at_drawings);
        }
    }
    // Each part's page-columns, each with its page-rows where the renderer
    // cannot be left to break the rows.
    let mut parts: Vec<Vec<Vec<SheetPage>>> = parts
        .into_iter()
        .map(|part| {
            part.pages
                .into_iter()
                .map(|mut page| {
                    let body_height_pt: f64 =
                        page.size.height - page.margins.top - page.margins.bottom;
                    split_merges_at_page_ends(&mut page.table, body_height_pt);
                    if over_then_down || page.table.centers_vertically_between_print_margins {
                        split_page_rows(page)
                    } else {
                        vec![page]
                    }
                })
                .collect()
        })
        .collect();
    let column_count: usize = parts.iter().map(Vec::len).max().unwrap_or(0);
    let pages: Vec<SheetPage> = if over_then_down {
        parts
            .into_iter()
            .flat_map(|columns| in_page_order(columns, true))
            .collect()
    } else {
        (0..column_count)
            .flat_map(|column| {
                parts
                    .iter_mut()
                    .filter_map(|columns| columns.get_mut(column).map(std::mem::take))
                    .flatten()
                    .collect::<Vec<SheetPage>>()
            })
            .collect()
    };
    ColumnSplit {
        pages: pages.into_iter().map(mirror_page).collect(),
        clipped_page_columns,
        max_page_columns,
    }
}

/// A page of a sheet that runs from right to left, as it prints; any other
/// page unchanged.
///
/// Windows Excel prints such a sheet as the mirror image of the same sheet
/// from left to right: the same columns on the same pages, column A against
/// the right margin, the row numbers right of it, and each drawing as far
/// from the right as it was from the left. What the mirror moves is the
/// cells and the boxes, not what is in them: text keeps its side of the
/// cell, a diagonal border its slope and a picture its face, while a cell's
/// `left` border is the one on the side of the earlier columns.
fn mirror_page(mut page: SheetPage) -> SheetPage {
    if !page.table.right_to_left {
        return page;
    }
    let grid_width_pt: f64 = page.table.column_widths.iter().sum();
    let width_pt: f64 = if page.table.column_widths.is_empty() {
        page.size.width - page.margins.left - page.margins.right
    } else {
        grid_width_pt
    };
    mirror_drawings(&mut page.charts, width_pt);
    mirror_drawings(&mut page.images, width_pt);
    mirror_drawings(&mut page.text_boxes, width_pt);
    mirror_drawings(&mut page.shapes, width_pt);
    mirror_table(&mut page.table);
    page
}

fn mirror_drawings<T: PagedDrawing>(drawings: &mut [T], width_pt: f64) {
    for drawing in drawings {
        let (x_pt, own_width_pt) = drawing.horizontal_extent();
        let window: Option<SheetClipWindow> = drawing.clip_window().map(|window| SheetClipWindow {
            left_pt: width_pt - window.left_pt - window.width_pt,
            ..window
        });
        drawing.place_on_page_column(width_pt - 2.0 * x_pt - own_width_pt, window);
    }
}

fn mirror_table(table: &mut Table) {
    let column_count: usize = table.column_widths.len();
    let mut rowspan_remaining: Vec<usize> = vec![0; column_count];
    for row in &mut table.rows {
        let mut own = std::mem::take(&mut row.cells)
            .into_iter()
            .filter(|cell| cell.col_span > 0 && cell.row_span > 0);
        let mut cells: Vec<TableCell> = Vec::with_capacity(column_count);
        let mut column: usize = 0;
        while column < column_count {
            if rowspan_remaining[column] > 0 {
                rowspan_remaining[column] -= 1;
                column += 1;
                continue;
            }
            // A short row leaves its last columns blank, which now come first.
            let mut cell: TableCell = own.next().unwrap_or_default();
            let end: usize = (column + cell.col_span as usize).min(column_count);
            for remaining in &mut rowspan_remaining[column..end] {
                *remaining = cell.row_span as usize - 1;
            }
            mirror_cell(&mut cell, table.column_widths[column..end].iter().sum());
            cells.push(cell);
            column = end;
        }
        cells.reverse();
        row.cells = cells;
    }
    table.column_widths.reverse();
}

fn mirror_cell(cell: &mut TableCell, own_width_pt: f64) {
    if let Some(border) = cell.border.as_mut() {
        std::mem::swap(&mut border.left, &mut border.right);
    }
    if let Some(window) = cell.merge_window.as_mut() {
        window.offset_pt = window.width_pt - window.offset_pt - own_width_pt;
    }
    let Some(spill_width_pt) = cell.spill_width else {
        return;
    };
    if let Some(offset_pt) = cell.spill_continuation_offset_pt.take() {
        // The line goes on leftwards from this page's right edge. Laid out
        // in a box from there to where it began on the earlier page, the
        // clip opens at that box's left edge, left of this cell.
        cell.merge_window = Some(SheetMergeWindow {
            offset_pt: 0.0,
            width_pt: offset_pt + spill_width_pt,
        });
        cell.spill_reach_left_pt = Some(spill_width_pt - own_width_pt);
    } else if let Some(left_pt) = cell.spill_reach_left_pt.as_mut() {
        *left_pt = spill_width_pt - own_width_pt - *left_pt;
    }
}

/// The pages of `columns`, each a page-column's pages down the sheet, down
/// then over, or over then down.
fn in_page_order(columns: Vec<Vec<SheetPage>>, over_then_down: bool) -> Vec<SheetPage> {
    if !over_then_down {
        return columns.into_iter().flatten().collect();
    }
    let mut placed: Vec<(usize, SheetPage)> = columns
        .into_iter()
        .flat_map(|rows| rows.into_iter().enumerate())
        .collect();
    // The sort is stable, so each page-row keeps the order across.
    placed.sort_by_key(|(row, _)| *row);
    placed.into_iter().map(|(_, page)| page).collect()
}

/// Where a print area lies on its sheet, in sheet points.
pub(super) struct AreaPlace {
    /// Its left and right edge.
    pub(super) across: (f64, f64),
    /// Its top and bottom edge.
    pub(super) down: (f64, f64),
    /// The width and height of the titles repeated before it.
    pub(super) lead: (f64, f64),
}

/// The drawings that reach into a print area, placed from where its page
/// begins and cut at its sides. Excel prints no others.
pub(super) fn drawings_in_print_area<T: PagedDrawing>(
    drawings: Vec<T>,
    place: &AreaPlace,
) -> Vec<T> {
    let (left_pt, right_pt) = place.across;
    let window = SheetClipWindow {
        left_pt: 0.0,
        width_pt: place.lead.0 + right_pt - left_pt,
    };
    drawings_in_row_band(&drawings, place.down, place.lead.1 - place.down.0)
        .into_iter()
        .filter_map(|mut drawing| {
            let (x_pt, width_pt) = drawing.horizontal_extent();
            let reaches: bool = x_pt < right_pt && (x_pt + width_pt > left_pt || x_pt >= left_pt);
            let crosses_edge: bool = x_pt < left_pt || x_pt + width_pt > right_pt;
            reaches.then(|| {
                drawing
                    .place_on_page_column(place.lead.0 - left_pt, crosses_edge.then_some(window));
                drawing
            })
        })
        .collect()
}

/// Split a sheet page into column groups that each fit the printable width.
/// Returns the page unchanged when everything fits. `title_columns` is the
/// 0-based inclusive-exclusive range of print-title columns (from
/// `_xlnm.Print_Titles`) repeated at the left of every overflow page.
///
/// `max_page_columns` caps the page-columns (`None`: no cap). Past the cap,
/// the remaining columns stay on the last page-column, clipped at its edge
/// (see [`crate::config::ConvertOptions::max_page_columns`]).
#[cfg(test)]
pub(super) fn split_sheet_page_by_width(
    page: SheetPage,
    title_columns: Option<(usize, usize)>,
    fit: SheetFit,
    header_footer_scales_with_doc: bool,
    max_page_columns: Option<usize>,
) -> ColumnSplit {
    split_settled_area(
        vec![UnsplitPage {
            page,
            title_columns,
            fit,
            page_top_labels: None,
            flow: PageFlow::default(),
        }],
        header_footer_scales_with_doc,
        max_page_columns,
    )
}

/// One sheet page per printed page, for a page whose rows run onto a second
/// one; unchanged where a row's height is left to its content.
///
/// A sheet centred vertically needs it, as Windows Excel centres each printed
/// page by the rows on it: the short last page of a sheet moves to the middle
/// of the paper with its drawings, which a grid laid out as one flow cannot
/// follow. So does one printed over then down.
fn split_page_rows(page: SheetPage) -> Vec<SheetPage> {
    let body_height_pt: f64 = page.size.height - page.margins.top - page.margins.bottom;
    let starts: Vec<usize> = match page_start_rows(&page.table, body_height_pt) {
        Some(starts) if !starts.is_empty() => starts,
        _ => return vec![page],
    };
    let height_of = |rows: &[TableRow]| -> f64 {
        rows.iter()
            .filter_map(|row| row.height.or(row.minimum_height))
            .sum()
    };
    let rows: &[TableRow] = &page.table.rows;
    let RepeatedRows {
        strip,
        titles_start,
        titles_end,
    } = RepeatedRows::of(&page.table);
    let titles: Vec<TableRow> = [&rows[..strip], &rows[titles_start..titles_end]].concat();
    let titles_pt: f64 = height_of(&titles);
    let tops: Vec<f64> = running_totals(
        rows.iter()
            .map(|row| row.height.or(row.minimum_height).unwrap_or(0.0)),
    );
    std::iter::once(0)
        .chain(starts.iter().copied())
        .zip(starts.iter().copied().chain([rows.len()]))
        .map(|(start, end)| {
            let first: bool = start == 0;
            let last: bool = end == rows.len();
            let (top_pt, bottom_pt): (f64, f64) = (tops[start], tops[end]);
            // The first and last pages keep what lies outside every row.
            let band: (f64, f64) = (
                if first { f64::NEG_INFINITY } else { top_pt },
                if last { f64::INFINITY } else { bottom_pt },
            );
            let shift_pt: f64 = if first { 0.0 } else { titles_pt - top_pt };
            let mut printed_rows: Vec<TableRow> = Vec::new();
            if !first {
                printed_rows.extend_from_slice(&titles);
            }
            printed_rows.extend_from_slice(&rows[start..end]);
            SheetPage {
                table: Table {
                    rows: printed_rows,
                    non_repeating_header_row_count: if first { titles_start - strip } else { 0 },
                    column_widths: page.table.column_widths.clone(),
                    powerpoint: None,
                    ..page.table
                },
                name: page.name.clone(),
                header: page.header.clone(),
                footer: page.footer.clone(),
                header_footer_variants: page.header_footer_variants.clone(),
                charts: drawings_in_row_band(&page.charts, band, shift_pt),
                images: drawings_in_row_band(&page.images, band, shift_pt),
                text_boxes: drawings_in_row_band(&page.text_boxes, band, shift_pt),
                shapes: drawings_in_row_band(&page.shapes, band, shift_pt),
                ..page
            }
        })
        .collect()
}

/// The sum of `heights_pt` before each of them, and of them all.
pub(super) fn running_totals(heights_pt: impl Iterator<Item = f64>) -> Vec<f64> {
    std::iter::once(0.0)
        .chain(heights_pt.scan(0.0, |total_pt, height_pt| {
            *total_pt += height_pt;
            Some(*total_pt)
        }))
        .collect()
}

/// One part of a print area split into its page-columns.
struct PageColumns {
    pages: Vec<SheetPage>,
    clipped_page_columns: usize,
    /// What each of `pages` inks.
    inks: Vec<PageColumnInk>,
}

/// How far down a page-column inks its rows.
#[derive(Debug, Clone, Copy, Default)]
struct PageColumnInk {
    /// One past its last inked row, or zero.
    row_count: usize,
    /// Whether its repeated print-title rows ink any.
    titles_inked: bool,
    /// Whether it prints however blank it is, for a drawing ending on its
    /// edge: nothing of the drawing shows there, but the printed range
    /// reaches the column its anchor names.
    ends_a_drawing: bool,
    /// The rows down to such a drawing's foot, where the page-column ends at
    /// its drawings ([`PageFlow::ends_at_drawings`]).
    rows_to_ended_drawing: usize,
}

impl PageColumnInk {
    /// Whether the page-column runs down every row for a drawing.
    fn keeps_all_rows(&self) -> bool {
        self.ends_a_drawing && self.rows_to_ended_drawing == 0
    }
}

/// Split a page into its page-columns. Its `page_top_labels` go in first,
/// once the sheet is scaled: a sheet whose pivot tables repeat their row
/// labels at the top of each printed page (see [`super::pivot_titles`]) has
/// them in the first row of every page after the first. `used_end` is one past
/// the last column any part of the sheet uses.
fn split_page_columns(
    part: UnsplitPage,
    used_end: usize,
    header_footer_scales_with_doc: bool,
    max_page_columns: Option<usize>,
) -> PageColumns {
    let UnsplitPage {
        page,
        title_columns,
        fit,
        page_top_labels,
        flow,
    } = part;
    let unsplit = |page: SheetPage| PageColumns {
        pages: vec![page],
        clipped_page_columns: 0,
        inks: vec![PageColumnInk::default()],
    };
    let mut page: SheetPage = fit_page_to_pages(page, fit, header_footer_scales_with_doc);
    if let Some(labels) = page_top_labels.as_ref().filter(|labels| !labels.is_empty()) {
        let body_height_pt: f64 = page.size.height - page.margins.top - page.margins.bottom;
        fill_page_top_labels(&mut page.table, body_height_pt, labels);
    }
    let page: SheetPage = page;
    let printable_width: f64 = page.size.width - page.margins.left - page.margins.right;
    let total_width: f64 = page.table.column_widths.iter().sum();
    if (total_width <= printable_width && flow.column_starts.is_empty())
        || page.table.column_widths.len() <= 1
    {
        return unsplit(page);
    }

    let title_columns: Option<(usize, usize)> = title_columns
        .map(|(start, end)| (start, end.min(page.table.column_widths.len())))
        .filter(|(start, end)| start < end);
    // Reserve the repeated title width so overflow groups still fit the
    // page. The first group holds the title columns physically (they never
    // get prepended to it), so it packs against the full printable width —
    // reserving there too underpacked page 1 by the title width (issue #623
    // adversarial review, finding 3).
    let title_width: f64 = title_columns
        .map(|(start, end)| page.table.column_widths[start..end].iter().sum())
        .unwrap_or(0.0);
    // A column wider than the page needs no room made for it: `column_groups`
    // puts it on a page-column of its own, clipped at the page edge as Excel
    // prints it. Packing every group against it instead filled each page with
    // columns well past the paper's edge.
    let first_group_packing_width: f64 = printable_width;
    let overflow_packing_width: f64 = (printable_width - title_width).max(0.0);

    let mut groups: Vec<(usize, usize)> = column_groups(
        &page.table.column_widths,
        first_group_packing_width,
        overflow_packing_width,
        &flow.column_starts,
    );
    if groups.len() <= 1 {
        return unsplit(page);
    }
    let (printed_groups, mut clipped_page_columns) =
        cap_page_columns(groups.len(), max_page_columns);
    if clipped_page_columns > 0 {
        let column_count = page.table.column_widths.len();
        // A print area can run far past the last inked column: blank
        // columns past the cap lose nothing, so they do not count as clipped.
        // Gridlines and headings print over blank cells, so with either on
        // the columns past the cap always lose something.
        let clip_start: usize = groups[printed_groups].0;
        let clip_edge_pt: f64 = page.table.column_widths[..clip_start].iter().sum();
        let cells_inked: bool = slice_table_columns(
            &page.table,
            (clip_start, column_count),
            &ContinuationReach::Everywhere,
        )
        .inked_row_count
            > 0;
        let charts_inked: bool = page.charts.iter().any(|chart| {
            chart.placement.is_some_and(|placement| {
                placement.x_offset_pt + placement.width * placement.print_scale > clip_edge_pt
            })
        }) || drawings_reach_past(&page, clip_edge_pt);
        let grid_printed: bool = page.table.prints_gridlines || page.table.prints_headings;
        if !cells_inked && !charts_inked && !grid_printed {
            clipped_page_columns = 0;
        }
        groups.truncate(printed_groups);
        if let Some(last) = groups.last_mut() {
            last.1 = column_count;
        }
    }

    // A row sized by its content is sized by the whole row, not by each
    // page-column's part of it: Excel gives it one height across the sheet.
    let body_height_pt: f64 = page.size.height - page.margins.top - page.margins.bottom;
    let row_floors: Vec<Option<f64>> = shared_auto_row_heights(&page.table, body_height_pt);

    let title_table: Option<Table> = title_columns.map(|(start, end)| {
        let mut table =
            slice_table_columns(&page.table, (start, end), &ContinuationReach::Everywhere).table;
        apply_row_floors(&mut table, &row_floors);
        table
    });

    let text_columns: Option<TextColumns> = page
        .table
        .seats_on_windows_descent
        .then(|| TextColumns::of(&page.table, body_height_pt, used_end));

    let mut result: Vec<SheetPage> = Vec::with_capacity(groups.len());
    let mut inks: Vec<PageColumnInk> = Vec::with_capacity(groups.len());
    for (index, &(start, end)) in groups.iter().enumerate() {
        let continuation_reach: ContinuationReach = match &text_columns {
            Some(text_columns) => text_columns.continuation_reach((start, end)),
            // A line short of the last printed column ends at a manual break,
            // on every page-column past it.
            None => ContinuationReach::FromColumn(
                flow.column_starts
                    .iter()
                    .copied()
                    .filter(|manual| *manual <= start)
                    .max()
                    .unwrap_or(0),
            ),
        };
        let ColumnGroupSlice {
            mut table,
            inked_row_count,
            repeated_titles_inked,
        } = slice_table_columns(&page.table, (start, end), &continuation_reach);
        apply_row_floors(&mut table, &row_floors);
        let window_left_pt: f64 = page.table.column_widths[..start].iter().sum();
        let ended_drawing_foot_pt: Option<f64> = (index + 1 == groups.len())
            .then(|| foot_of_drawings_ending_at(&page, window_left_pt))
            .flatten();
        inks.push(PageColumnInk {
            row_count: inked_row_count,
            titles_inked: repeated_titles_inked,
            ends_a_drawing: inked_row_count == 0 && ended_drawing_foot_pt.is_some(),
            rows_to_ended_drawing: ended_drawing_foot_pt
                .filter(|_| flow.ends_at_drawings)
                .map_or(0, |foot_pt| rows_down_to(&page.table, foot_pt).max(1)),
        });
        // Excel repeats title columns on pages that no longer show them.
        let mut repeated_title_width_pt: f64 = 0.0;
        if let (Some(title_table), Some((title_start, _))) = (title_table.as_ref(), title_columns)
            && start > title_start
        {
            table = prepend_title_columns(title_table, table);
            repeated_title_width_pt = title_width;
        }
        // The window this page-column prints, in sheet points, and where its
        // own columns begin on the page once the repeated titles are in front.
        let window = SheetClipWindow {
            left_pt: repeated_title_width_pt,
            width_pt: page.table.column_widths[start..end].iter().sum(),
        };
        result.push(SheetPage {
            name: page.name.clone(),
            size: page.size,
            margins: page.margins,
            table,
            header: page.header.clone(),
            footer: page.footer.clone(),
            header_footer_variants: page.header_footer_variants.clone(),
            charts: charts_on_page_column(&page.charts, window_left_pt, window, index == 0),
            images: drawings_on_page_column(&page.images, window_left_pt, window),
            text_boxes: drawings_on_page_column(&page.text_boxes, window_left_pt, window),
            shapes: drawings_on_page_column(&page.shapes, window_left_pt, window),
            paper_map: page.paper_map,
        });
    }
    PageColumns {
        pages: result,
        clipped_page_columns,
        inks,
    }
}

/// The rows a printed grid repeats at the top of every page.
struct RepeatedRows {
    /// The column-letter strip of printed headings: one row, or none.
    strip: usize,
    /// The first print-title row, after those that print once.
    titles_start: usize,
    /// One past the last print-title row.
    titles_end: usize,
}

impl RepeatedRows {
    fn of(table: &Table) -> Self {
        let row_count: usize = table.rows.len();
        let strip: usize = usize::from(table.prints_headings).min(row_count);
        let titles_start: usize = (strip + table.non_repeating_header_row_count).min(row_count);
        Self {
            strip,
            titles_start,
            titles_end: (titles_start + table.header_row_count).min(row_count),
        }
    }
}

/// The rows that start a printed page after the first, as the renderer
/// breaks the table: a row moves to the next page when it would cross the
/// body's foot, and every later page opens with the repeated title rows.
/// `None` when a row's height is left to its content, which this cannot
/// foresee.
fn page_start_rows(table: &Table, body_height_pt: f64) -> Option<Vec<usize>> {
    // Typst compares lengths with a small tolerance; a row that ends within
    // it of the foot still fits.
    const FIT_TOLERANCE_PT: f64 = 1e-4;
    let heights: Vec<f64> = table
        .rows
        .iter()
        .map(|row| row.height.or(row.minimum_height))
        .collect::<Option<Vec<f64>>>()?;
    let RepeatedRows {
        strip,
        titles_start,
        titles_end,
    } = RepeatedRows::of(table);
    let titles_pt: f64 = heights[..strip]
        .iter()
        .chain(&heights[titles_start..titles_end])
        .sum();
    let mut used_pt: f64 = heights[..titles_end].iter().sum();
    let mut rows_on_page: usize = 0;
    let mut starts: Vec<usize> = Vec::new();
    for (index, height_pt) in heights.iter().enumerate().skip(titles_end) {
        if rows_on_page > 0 && used_pt + height_pt > body_height_pt + FIT_TOLERANCE_PT {
            starts.push(index);
            used_pt = titles_pt;
            rows_on_page = 0;
        }
        used_pt += height_pt;
        rows_on_page += 1;
    }
    Some(starts)
}

/// Cut every merge down rows that crosses the end of a printed page into one
/// part a page.
///
/// Excel breaks a page between two rows whatever is merged across them: the
/// merge's fill and side borders go on at the next page's top, and its text
/// prints where the whole merge puts it. The renderer keeps a cell spanning
/// fixed rows whole, so the merge and every row beside it moved to the next
/// page. Each part gets a [`SheetMergeRowWindow`]; only the first keeps the
/// merge's top border and only the last its bottom one.
fn split_merges_at_page_ends(table: &mut Table, body_height_pt: f64) {
    if table
        .rows
        .iter()
        .flat_map(|row| &row.cells)
        .all(|cell| cell.row_span <= 1)
    {
        return;
    }
    let Some(starts) = page_start_rows(table, body_height_pt) else {
        return;
    };
    let column_count: usize = table.column_widths.len();
    split_merges_at_rows(&mut table.rows, column_count, &starts);
}

/// Cut every merge down `rows` at each of `starts`, the indexes of the rows
/// that open a printed page (see [`split_merges_at_page_ends`]). A merge over
/// a row whose height is left to its content is kept whole: where its content
/// falls cannot be told.
pub(super) fn split_merges_at_rows(rows: &mut [TableRow], column_count: usize, starts: &[usize]) {
    if starts.is_empty() {
        return;
    }
    let heights: Vec<Option<f64>> = rows
        .iter()
        .map(|row| row.height.or(row.minimum_height))
        .collect();
    let mut rowspan_remaining: Vec<usize> = vec![0; column_count];
    // The later parts, each with its row and grid column.
    let mut parts: Vec<(usize, usize, TableCell)> = Vec::new();
    // The grid column of every cell, by row.
    let mut columns: Vec<Vec<usize>> = Vec::with_capacity(rows.len());
    for (row_index, row) in rows.iter_mut().enumerate() {
        let mut column: usize = 0;
        let mut row_columns: Vec<usize> = Vec::with_capacity(row.cells.len());
        for cell in &mut row.cells {
            while column < column_count && rowspan_remaining[column] > 0 {
                column += 1;
            }
            row_columns.push(column);
            // A covered cell, or one past the grid: neither is printed.
            if cell.col_span == 0 || cell.row_span == 0 || column >= column_count {
                continue;
            }
            let end_column: usize = (column + cell.col_span as usize).min(column_count);
            let last: usize = (row_index + cell.row_span as usize).min(heights.len());
            for remaining in &mut rowspan_remaining[column..end_column] {
                *remaining = cell.row_span as usize;
            }
            if cell.row_span == 1 {
                column = end_column;
                continue;
            }
            // `starts` run down the sheet.
            let cuts: &[usize] = &starts[starts.partition_point(|start| *start <= row_index)
                ..starts.partition_point(|start| *start < last)];
            let known_height_pt: Option<f64> = heights[row_index..last].iter().copied().sum();
            if let Some(height_pt) = known_height_pt.filter(|_| !cuts.is_empty()) {
                let whole: TableCell = cell.clone();
                // A manual page break may have cut the merge already.
                let merge: SheetMergeRowWindow =
                    whole.merge_row_window.unwrap_or(SheetMergeRowWindow {
                        offset_pt: 0.0,
                        height_pt,
                        row_span: (last - row_index) as u32,
                    });
                let mut offset_pt: f64 = merge.offset_pt;
                let edges: Vec<usize> = std::iter::once(row_index)
                    .chain(cuts.iter().copied())
                    .chain(std::iter::once(last))
                    .collect();
                for (index, edge) in edges.windows(2).enumerate() {
                    let mut part: TableCell = whole.clone();
                    part.row_span = (edge[1] - edge[0]) as u32;
                    part.merge_row_window = Some(SheetMergeRowWindow { offset_pt, ..merge });
                    offset_pt += heights[edge[0]..edge[1]].iter().flatten().sum::<f64>();
                    if let Some(border) = part.border.as_mut() {
                        if index > 0 {
                            border.top = None;
                        }
                        if edge[1] < last {
                            border.bottom = None;
                        }
                    }
                    if index == 0 {
                        *cell = part;
                    } else {
                        parts.push((edge[0], column, part));
                    }
                }
            }
            column = end_column;
        }
        columns.push(row_columns);
        for remaining in &mut rowspan_remaining {
            *remaining = remaining.saturating_sub(1);
        }
    }
    for (row_index, column, part) in parts {
        let at: usize = columns[row_index].partition_point(|existing| *existing < column);
        columns[row_index].insert(at, column);
        rows[row_index].cells.insert(at, part);
    }
}

/// The index in `row.cells` of the cell at grid column `column`, when the
/// row lays its cells out one per column up to there.
fn cell_index_at(row: &TableRow, column: usize) -> Option<usize> {
    let mut grid_column: usize = 0;
    for (index, cell) in row.cells.iter().enumerate() {
        if cell.row_span > 1 {
            return None;
        }
        let span: usize = (cell.col_span as usize).max(1);
        if grid_column == column {
            return (span == 1).then_some(index);
        }
        grid_column += span;
        if grid_column > column {
            return None;
        }
    }
    None
}

/// Put the repeated pivot row labels into the first row of every page after
/// the first. A label goes only into an empty cell of its own column; it
/// keeps its own text and alignment but the cell's fill and borders, and its
/// line is cut at the next cell holding text, as any line is.
fn fill_page_top_labels(
    table: &mut Table,
    body_height_pt: f64,
    labels: &super::pivot_titles::PageTopLabels,
) {
    let Some(starts) = page_start_rows(table, body_height_pt) else {
        return;
    };
    for start in starts {
        let Some(entries) = labels.get(&start) else {
            continue;
        };
        let mut filled: Vec<usize> = Vec::new();
        for &(column, source_row) in entries {
            let Some(source) = table
                .rows
                .get(source_row)
                .and_then(|row| cell_index_at(row, column).map(|index| row.cells[index].clone()))
            else {
                continue;
            };
            let Some(target_index) = cell_index_at(&table.rows[start], column) else {
                continue;
            };
            let target: &mut TableCell = &mut table.rows[start].cells[target_index];
            if cell_carries_text(target) || !cell_carries_text(&source) {
                continue;
            }
            *target = TableCell {
                border: target.border.clone(),
                background: target.background,
                background_alpha: target.background_alpha,
                row_has_thick_bottom: target.row_has_thick_bottom,
                ..source
            };
            filled.push(column);
        }
        // A label's line stops at the next cell in its row that holds text.
        for column in filled {
            let row: &TableRow = &table.rows[start];
            let next_text_column: usize = (column + 1..table.column_widths.len())
                .find(|next| {
                    cell_index_at(row, *next)
                        .is_none_or(|index| cell_carries_text(&row.cells[index]))
                })
                .unwrap_or(table.column_widths.len());
            let reach_pt: f64 = table.column_widths[column..next_text_column].iter().sum();
            if let Some(index) = cell_index_at(row, column) {
                let cell: &mut TableCell = &mut table.rows[start].cells[index];
                if let Some(spill_pt) = cell.spill_width.as_mut() {
                    *spill_pt = spill_pt.min(reach_pt);
                }
            }
        }
    }
}

/// The height each auto-sized row (one with no fixed `height`) needs for the
/// content of the whole row, for every page-column to print it at.
///
/// Each page-column's table is laid out on its own, so a row sized by its
/// content took the height of that page-column's part of the row only: a
/// page-column without the row's tall wrapped cell packed it at one line, and
/// the same row stood at a different height on every page-column. Excel gives
/// the row one height across the sheet. `None` keeps a row as it was: a fixed
/// row, a row whose height cannot be estimated, and one needing more than a
/// page body (a floor cannot split across pages).
fn shared_auto_row_heights(table: &Table, body_height_pt: f64) -> Vec<Option<f64>> {
    rows_on_grid(table)
        .iter()
        .map(|row| {
            if row.height.is_some() {
                return None;
            }
            crate::render::typst_gen::estimated_sheet_row_height_pt(table, row)
                .filter(|height_pt| *height_pt > 0.0 && *height_pt < body_height_pt)
        })
        .collect()
}

/// The table's rows with an empty cell at every grid position a merge from
/// a row above covers.
///
/// Such a position holds no cell in its own row, so a row measured on its
/// own put each later cell one column early: a wrapped cell right of a
/// vertical merge was wrapped at the previous column's width.
fn rows_on_grid(table: &Table) -> Vec<TableRow> {
    let column_count: usize = table.column_widths.len();
    // The row index each column stays covered up to (exclusive).
    let mut covered_until: Vec<usize> = vec![0; column_count];
    table
        .rows
        .iter()
        .enumerate()
        .map(|(row_index, row)| {
            let mut cells: Vec<TableCell> = Vec::with_capacity(row.cells.len());
            let mut own = row.cells.iter();
            let mut column: usize = 0;
            while column < column_count {
                if covered_until[column] > row_index {
                    cells.push(TableCell::default());
                    column += 1;
                    continue;
                }
                let Some(cell) = own.next() else {
                    break;
                };
                let span: usize = (cell.col_span as usize).max(1);
                if cell.row_span > 1 {
                    for covered in covered_until.iter_mut().skip(column).take(span) {
                        *covered = row_index + cell.row_span as usize;
                    }
                }
                cells.push(cell.clone());
                column += span;
            }
            cells.extend(own.cloned());
            TableRow {
                cells,
                ..row.clone()
            }
        })
        .collect()
}

/// Give each row of one page-column's table its shared height as a floor:
/// its own content still grows it past that.
fn apply_row_floors(table: &mut Table, row_floors: &[Option<f64>]) {
    for (row, floor) in table.rows.iter_mut().zip(row_floors) {
        if let Some(floor) = floor {
            row.minimum_height = Some(row.minimum_height.map_or(*floor, |own| own.max(*floor)));
        }
    }
}

/// The charts one page-column prints: every anchored chart that reaches into
/// its window, translated onto the page and clipped to the window.
///
/// Excel prints a chart that crosses a horizontal print boundary on both
/// tiles: clipped at the printed sheet edge of the first, and continued on the
/// next shifted left by the width the first tile already printed. On the
/// native export of the reported budget workbook the month labels resume on
/// the second tile exactly one first-tile width to the left of where they
/// would have stood past the edge (issue #1598). Keeping every chart on the
/// first tile alone painted the crossing chart into that page's right margin
/// and left the next tile's chart band blank.
///
/// `window_left_pt` is where the page-column begins in sheet points; `window`
/// is where its own columns begin on the page and how wide they print. A chart
/// whose right edge sits exactly on the boundary paints nothing past it and is
/// not continued. A chart no drawing anchors flows after the grid and stays on
/// the first page-column, as before.
fn charts_on_page_column(
    charts: &[SheetChart],
    window_left_pt: f64,
    window: SheetClipWindow,
    is_first_page_column: bool,
) -> Vec<SheetChart> {
    charts
        .iter()
        .filter_map(|chart| {
            let Some(placement) = chart.placement else {
                return is_first_page_column.then(|| chart.clone());
            };
            let painted_width_pt: f64 = placement.width * placement.print_scale;
            let reaches_window: bool = placement.x_offset_pt + painted_width_pt > window_left_pt
                && placement.x_offset_pt < window_left_pt + window.width_pt;
            if !reaches_window {
                return None;
            }
            let mut paged: SheetChart = chart.clone();
            paged.placement = Some(crate::ir::SheetChartPlacement {
                x_offset_pt: window.left_pt + (placement.x_offset_pt - window_left_pt),
                clip_window: Some(window),
                ..placement
            });
            Some(paged)
        })
        .collect()
}

/// A picture, text box or shape that width pagination places on the
/// page-columns it reaches.
pub(super) trait PagedDrawing: Clone {
    /// The drawing's left edge and width, in sheet points.
    fn horizontal_extent(&self) -> (f64, f64);
    /// Move the drawing `shift_pt` across onto its page-column, clipped to
    /// `window` when it crosses the window's edge.
    fn place_on_page_column(&mut self, shift_pt: f64, window: Option<SheetClipWindow>);
    /// What the drawing is cut to across the page, if anything.
    fn clip_window(&self) -> Option<SheetClipWindow>;
    /// The drawing's top edge and height, in sheet points, turned or not:
    /// see [`turned_horizontal_extent`].
    fn vertical_extent(&self) -> (f64, f64);
    /// Move the drawing `shift_pt` down the sheet.
    fn move_down(&mut self, shift_pt: f64);
}

impl PagedDrawing for crate::ir::SheetImage {
    fn horizontal_extent(&self) -> (f64, f64) {
        (self.x_offset_pt, self.image.width.unwrap_or(0.0))
    }
    fn place_on_page_column(&mut self, shift_pt: f64, window: Option<SheetClipWindow>) {
        self.x_offset_pt += shift_pt;
        self.clip_window = window;
    }
    fn clip_window(&self) -> Option<SheetClipWindow> {
        self.clip_window
    }
    fn vertical_extent(&self) -> (f64, f64) {
        (self.y_offset_pt, self.image.height.unwrap_or(0.0))
    }
    fn move_down(&mut self, shift_pt: f64) {
        self.y_offset_pt += shift_pt;
    }
}

/// The left edge and width of the box around a `width` x `height` frame
/// at `x_pt`, turned `rotation_deg` about its centre: Excel pages a turned
/// drawing by the box it fills on the sheet, its anchor box, not by its
/// unturned frame.
fn turned_horizontal_extent(
    x_pt: f64,
    width: f64,
    height: f64,
    rotation_deg: Option<f64>,
) -> (f64, f64) {
    let Some(rotation_deg) = rotation_deg.filter(|deg| deg.rem_euclid(180.0) != 0.0) else {
        return (x_pt, width);
    };
    let (sin, cos) = rotation_deg.to_radians().sin_cos();
    let turned_width: f64 = width * cos.abs() + height * sin.abs();
    (x_pt + (width - turned_width) / 2.0, turned_width)
}

impl PagedDrawing for crate::ir::SheetTextBox {
    fn horizontal_extent(&self) -> (f64, f64) {
        turned_horizontal_extent(
            self.x_offset_pt,
            self.width,
            self.height,
            self.shape.as_ref().and_then(|shape| shape.rotation_deg),
        )
    }
    fn place_on_page_column(&mut self, shift_pt: f64, window: Option<SheetClipWindow>) {
        self.x_offset_pt += shift_pt;
        self.clip_window = window;
    }
    fn clip_window(&self) -> Option<SheetClipWindow> {
        self.clip_window
    }
    fn vertical_extent(&self) -> (f64, f64) {
        turned_horizontal_extent(
            self.y_offset_pt,
            self.height,
            self.width,
            self.shape.as_ref().and_then(|shape| shape.rotation_deg),
        )
    }
    fn move_down(&mut self, shift_pt: f64) {
        self.y_offset_pt += shift_pt;
    }
}

impl PagedDrawing for crate::ir::SheetShape {
    fn horizontal_extent(&self) -> (f64, f64) {
        turned_horizontal_extent(
            self.x_offset_pt,
            self.width,
            self.height,
            self.shape.rotation_deg,
        )
    }
    fn place_on_page_column(&mut self, shift_pt: f64, window: Option<SheetClipWindow>) {
        self.x_offset_pt += shift_pt;
        self.clip_window = window;
    }
    fn clip_window(&self) -> Option<SheetClipWindow> {
        self.clip_window
    }
    fn vertical_extent(&self) -> (f64, f64) {
        turned_horizontal_extent(
            self.y_offset_pt,
            self.height,
            self.width,
            self.shape.rotation_deg,
        )
    }
    fn move_down(&mut self, shift_pt: f64) {
        self.y_offset_pt += shift_pt;
    }
}

impl PagedDrawing for SheetChart {
    fn horizontal_extent(&self) -> (f64, f64) {
        self.placement.map_or((0.0, 0.0), |placement| {
            (
                placement.x_offset_pt,
                placement.width * placement.print_scale,
            )
        })
    }
    fn place_on_page_column(&mut self, shift_pt: f64, window: Option<SheetClipWindow>) {
        if let Some(placement) = self.placement.as_mut() {
            placement.x_offset_pt += shift_pt;
            placement.clip_window = window;
        }
    }
    fn clip_window(&self) -> Option<SheetClipWindow> {
        self.placement.and_then(|placement| placement.clip_window)
    }
    fn vertical_extent(&self) -> (f64, f64) {
        self.placement.map_or((0.0, 0.0), |placement| {
            (
                placement.y_offset_pt,
                placement.height * placement.print_scale,
            )
        })
    }
    fn move_down(&mut self, shift_pt: f64) {
        if let Some(placement) = self.placement.as_mut() {
            placement.y_offset_pt += shift_pt;
        }
    }
}

/// The drawings that print with the rows between two manual page breaks: all
/// that reach into `band` (the rows' top and bottom, in sheet points), moved
/// down by `shift_pt` to where the page prints those rows.
///
/// Excel prints a drawing on the pages of the rows it lies over. One crossing
/// a break belongs to both sides of it; the renderer clips it to each page's
/// rows. A drawing of no height belongs to the band its y falls in, and one
/// ending at a band's top, give or take the rounding of the sums, does not
/// reach into it.
pub(super) fn drawings_in_row_band<T: PagedDrawing>(
    drawings: &[T],
    band: (f64, f64),
    shift_pt: f64,
) -> Vec<T> {
    const REACH_TOLERANCE_PT: f64 = 1e-6;
    let (top_pt, bottom_pt) = band;
    drawings
        .iter()
        .filter(|drawing| {
            let (y_pt, height_pt) = drawing.vertical_extent();
            y_pt < bottom_pt && (y_pt + height_pt > top_pt + REACH_TOLERANCE_PT || y_pt >= top_pt)
        })
        .map(|drawing| {
            let mut placed: T = drawing.clone();
            placed.move_down(shift_pt);
            placed
        })
        .collect()
}

/// The pictures, text boxes or shapes one page-column prints: every one that
/// reaches into its window, moved onto the page, and clipped to the window
/// when it crosses an edge of it.
///
/// Excel prints these drawings on the page-columns they reach, as it does
/// charts ([`charts_on_page_column`]). Keeping them all on the first
/// page-column painted a picture past that page's right margin and never
/// printed one lying wholly in a later page-column. A vertical line (zero
/// width) belongs to the window its x falls in. `window_left_pt` and
/// `window` are as for [`charts_on_page_column`].
fn drawings_on_page_column<T: PagedDrawing>(
    drawings: &[T],
    window_left_pt: f64,
    window: SheetClipWindow,
) -> Vec<T> {
    let window_right_pt: f64 = window_left_pt + window.width_pt;
    drawings
        .iter()
        .filter_map(|drawing| {
            let (x_pt, width_pt) = drawing.horizontal_extent();
            let reaches_window: bool = if width_pt > 0.0 {
                x_pt + width_pt > window_left_pt && x_pt < window_right_pt
            } else {
                x_pt >= window_left_pt && x_pt < window_right_pt
            };
            if !reaches_window {
                return None;
            }
            let crosses_edge: bool = x_pt < window_left_pt || x_pt + width_pt > window_right_pt;
            let mut paged: T = drawing.clone();
            paged.place_on_page_column(
                window.left_pt - window_left_pt,
                crosses_edge.then_some(window),
            );
            Some(paged)
        })
        .collect()
}

/// Whether a picture, text box or shape paints past `edge_pt` (sheet
/// points).
fn drawings_reach_past(page: &SheetPage, edge_pt: f64) -> bool {
    let reaches = |(x_pt, width_pt): (f64, f64)| x_pt + width_pt > edge_pt;
    page.images
        .iter()
        .map(PagedDrawing::horizontal_extent)
        .chain(page.text_boxes.iter().map(PagedDrawing::horizontal_extent))
        .chain(page.shapes.iter().map(PagedDrawing::horizontal_extent))
        .any(reaches)
}

/// The lowest foot of the drawings of `page` that end on `edge_pt`, the left
/// edge of a column their two-cell anchors then name as their last; `None`
/// where none does.
fn foot_of_drawings_ending_at(page: &SheetPage, edge_pt: f64) -> Option<f64> {
    /// Far below a printed column, above the rounding of a scaled sum.
    const EDGE_TOLERANCE_PT: f64 = 0.01;
    fn feet<T: PagedDrawing>(drawings: &[T], edge_pt: f64) -> impl Iterator<Item = f64> + '_ {
        drawings
            .iter()
            .filter(move |drawing| {
                let (x_pt, width_pt) = drawing.horizontal_extent();
                (x_pt + width_pt - edge_pt).abs() < EDGE_TOLERANCE_PT
            })
            .map(|drawing| {
                let (y_pt, height_pt) = drawing.vertical_extent();
                y_pt + height_pt
            })
    }
    feet(&page.images, edge_pt)
        .chain(feet(&page.text_boxes, edge_pt))
        .chain(feet(&page.shapes, edge_pt))
        .chain(feet(&page.charts, edge_pt))
        .max_by(f64::total_cmp)
}

/// Scale the edges a drawing is cut at with the grid.
fn scale_clip_window(window: &mut Option<SheetClipWindow>, scale: f64) {
    if let Some(window) = window {
        window.left_pt *= scale;
        window.width_pt *= scale;
    }
}

/// Shrink a worksheet shape whole: its anchor offset and extent, the line
/// geometry inside that extent, and its stroke width.
fn scale_sheet_shape(sheet_shape: &mut crate::ir::SheetShape, scale: f64) {
    sheet_shape.x_offset_pt *= scale;
    sheet_shape.y_offset_pt *= scale;
    scale_clip_window(&mut sheet_shape.clip_window, scale);
    sheet_shape.width *= scale;
    sheet_shape.height *= scale;
    scale_shape_geometry(&mut sheet_shape.shape, scale);
}

/// Scale a drawing shape's own coordinates and stroke, for a shape whose
/// extent is scaled by its caller.
fn scale_shape_geometry(shape: &mut crate::ir::Shape, scale: f64) {
    use crate::ir::ShapeKind;

    match &mut shape.kind {
        ShapeKind::Line { x1, y1, x2, y2, .. } => {
            *x1 *= scale;
            *y1 *= scale;
            *x2 *= scale;
            *y2 *= scale;
        }
        ShapeKind::Polyline { points, .. } => {
            for (x, y) in points.iter_mut() {
                *x *= scale;
                *y *= scale;
            }
        }
        // Every other kind is normalised to its extent, which is scaled above.
        ShapeKind::Rectangle
        | ShapeKind::Ellipse
        | ShapeKind::RoundedRectangle { .. }
        | ShapeKind::Polygon { .. }
        | ShapeKind::Path { .. } => {}
    }
    if let Some(stroke) = shape.stroke.as_mut() {
        stroke.width *= scale;
    }
}

/// The size Excel prints a text-box run that states none at: the drawing
/// default of 11pt.
const TEXT_BOX_DEFAULT_FONT_SIZE_PT: f64 = 11.0;

/// Scale what a paragraph's style states in points: its indents, its gaps,
/// its tab stops and a line height that is no share of the text.
fn scale_paragraph_measures(style: &mut crate::ir::ParagraphStyle, scale: f64) {
    use crate::ir::LineSpacing;

    for points in [
        &mut style.indent_left,
        &mut style.indent_right,
        &mut style.indent_first_line,
        &mut style.space_before,
        &mut style.space_after,
        &mut style.default_tab_stop_pt,
    ]
    .into_iter()
    .flatten()
    {
        *points *= scale;
    }
    for stop in style.tab_stops.iter_mut().flatten() {
        stop.position *= scale;
    }
    if let Some(LineSpacing::Exact(points) | LineSpacing::AtLeast(points)) =
        style.line_spacing.as_mut()
    {
        *points *= scale;
    }
}

/// Shrink a text box or shape with its scaled sheet: its place, its box,
/// its outline and its text, as Excel prints every drawing at the sheet's
/// print scale.
fn scale_sheet_text_box(text_box: &mut crate::ir::SheetTextBox, scale: f64) {
    text_box.x_offset_pt *= scale;
    text_box.y_offset_pt *= scale;
    scale_clip_window(&mut text_box.clip_window, scale);
    text_box.width *= scale;
    text_box.height *= scale;
    if let Some(body) = text_box.body.as_mut() {
        body.insets.top *= scale;
        body.insets.right *= scale;
        body.insets.bottom *= scale;
        body.insets.left *= scale;
    }
    if let Some(border) = text_box.border.as_mut() {
        border.width *= scale;
    }
    if let Some(shape) = text_box.shape.as_mut() {
        scale_shape_geometry(shape, scale);
    }
    for paragraph in &mut text_box.paragraphs {
        scale_paragraph_measures(&mut paragraph.style, scale);
        if let Some(mark) = paragraph.style.paragraph_mark_text_style.as_mut() {
            let size: f64 = mark.font_size.unwrap_or(TEXT_BOX_DEFAULT_FONT_SIZE_PT);
            mark.font_size = Some(size * scale);
        }
        for run in &mut paragraph.runs {
            let size: f64 = run.style.font_size.unwrap_or(TEXT_BOX_DEFAULT_FONT_SIZE_PT);
            run.style.font_size = Some(size * scale);
        }
    }
}

/// Whether a cell paints anything of its own: text, a fill, a border, or a
/// conditional-format decoration. A cell that says whether it counts as
/// printed is taken at its word. A continued line is judged by
/// [`SpillContinuation::paints`] where it is placed.
fn cell_carries_ink(cell: &TableCell) -> bool {
    if let Some(counts) = cell.counts_as_printed {
        return counts;
    }
    cell_carries_text(cell)
        || cell.background.is_some()
        || cell.border.as_ref().is_some_and(|border| {
            border.top.is_some()
                || border.bottom.is_some()
                || border.left.is_some()
                || border.right.is_some()
        })
        || cell.data_bar.is_some()
        || cell.sparkline.is_some()
        || cell.icon_text.is_some()
}

/// End the printed page sequence at its last row carrying ink.
///
/// Excel prints the page-columns down, then over, and stops after the last
/// page that paints anything. One-factor native Excel-for-Mac exports of
/// `100-customers.xlsx` (issue #1714): shortening the occupation values of
/// the last vertical band so nothing spills there prints 5 pages instead of
/// 6, the down-page run followed by only the two strip pages that carry a
/// tail; shortening the middle band's values instead still prints 6, the
/// blank strip page for that band included. So only the last page-column
/// ends early, at its last inked row, and a page-column before it keeps
/// every row so a blank band inside the sequence still prints. The rows
/// removed are trailing ones, which leaves every earlier band boundary where
/// the renderer would have placed it.
///
/// This trims only the last page-column's own blank tail. Without a print
/// area or drawings, rows below the sheet's last inked row are already
/// outside the printed range, whatever prints (`inferred_printed_max_row`,
/// issue #2475). Printed gridlines and headings paint every row of the range
/// but do not count: on a Windows Excel export of a sheet printing both, a
/// row-42 line spilling onto a third page-column prints that page-column on
/// its first page-row alone, where the second page-column prints on every
/// page-row, exactly as without them. A last
/// page-column that carries a chart continuation and no inked cell keeps its
/// rows too: the chart is ink and the tile prints, and so does one carrying
/// a picture, text box or shape. One with both keeps its rows down to the
/// lowest drawing, and with `ends_at_drawings` so does one with drawings
/// alone: Windows Excel prints a page-column that a picture, shape or chart
/// in its first rows reaches on the first page-row only.
///
/// Its caller skips this altogether when the last page-column's repeated
/// print-title rows carry ink: they print on every page-row, so every page
/// of that page-column paints. A Windows Excel export of a sheet whose title
/// rows reach a second page-column and whose data rows do not prints that
/// page-column on every page-row, titles only.
///
/// `parts` are what manual row breaks split the printed range into. The last
/// page-column runs down all of them, so a blank part of it before an inked
/// one prints, and only the parts after its last ink are dropped.
///
/// Where gridlines or headings print, a page that prints does so whole: they
/// run on to its foot, past the last inked row.
///
/// A print area is another matter: Windows Excel prints every page of it, so
/// its caller drops none. Nor does it on a sheet with print titles, rows or
/// columns, whose last page-column Windows Excel prints on every page-row
/// even where the titles do not reach it.
fn end_sequence_at_last_ink(parts: &mut [PageColumns], ends_at_drawings: bool) {
    for part in parts.iter_mut().rev() {
        let ink: PageColumnInk = part.inks.last().copied().unwrap_or_default();
        if ink.titles_inked || ink.keeps_all_rows() || part.pages.len() <= 1 {
            return;
        }
        let Some(last) = part.pages.last_mut() else {
            return;
        };
        let has_drawing: bool = ink.rows_to_ended_drawing > 0 || carries_drawings(last);
        if ink.row_count > 0 || (ends_at_drawings && has_drawing) {
            let mut kept: usize = ink
                .row_count
                .max(ink.rows_to_ended_drawing)
                .max(last.table.header_row_count)
                .max(rows_down_to_drawings(last));
            if last.table.prints_gridlines || last.table.prints_headings {
                kept = rows_to_page_end(last, kept);
            }
            last.table.rows.truncate(kept);
            return;
        }
        // A drawing continued onto this page-column paints there even
        // though no cell does, so the tile still prints (issue #1598).
        if carries_drawings(last) {
            return;
        }
        part.pages.pop();
        part.inks.pop();
    }
}

/// [`end_sequence_at_last_ink`] for pages that print over, then down: the
/// sequence ends within the last page-row, whose blank pages after its last
/// inked one are dropped. A blank page above it lies before that ink, so it
/// prints.
fn end_page_row_at_last_ink(parts: &mut [PageColumns]) {
    let Some(part) = parts.last_mut() else {
        return;
    };
    for column in (1..part.pages.len()).rev() {
        let ink: PageColumnInk = part.inks[column];
        let page: &mut SheetPage = &mut part.pages[column];
        let body_height_pt: f64 = page.size.height - page.margins.top - page.margins.bottom;
        let Some(starts) = page_start_rows(&page.table, body_height_pt) else {
            return;
        };
        let last_page_start: usize = starts.last().copied().unwrap_or(0);
        if ink.titles_inked
            || ink.keeps_all_rows()
            || ink.row_count.max(ink.rows_to_ended_drawing) > last_page_start
            || (carries_drawings(page) && rows_down_to_drawings(page) > last_page_start)
        {
            return;
        }
        if last_page_start > 0 {
            page.table.rows.truncate(last_page_start);
        } else {
            part.pages.pop();
            part.inks.pop();
        }
    }
}

fn carries_drawings(page: &SheetPage) -> bool {
    !(page.charts.is_empty()
        && page.images.is_empty()
        && page.text_boxes.is_empty()
        && page.shapes.is_empty())
}

/// `row_count` rows of `page`, and on to the end of the printed page the last
/// of them is on.
fn rows_to_page_end(page: &SheetPage, row_count: usize) -> usize {
    let body_height_pt: f64 = page.size.height - page.margins.top - page.margins.bottom;
    page_start_rows(&page.table, body_height_pt).map_or(row_count, |starts| {
        starts
            .into_iter()
            .find(|start| *start >= row_count)
            .unwrap_or(page.table.rows.len())
    })
}

/// How many of a page's rows its lowest drawing reaches: the drawings print
/// with the rows they lie over, so those rows stay for them.
fn rows_down_to_drawings(page: &SheetPage) -> usize {
    fn lowest_pt<T: PagedDrawing>(drawings: &[T]) -> f64 {
        drawings
            .iter()
            .map(PagedDrawing::vertical_extent)
            .map(|(y_pt, height_pt)| y_pt + height_pt)
            .fold(0.0, f64::max)
    }
    let bottom_pt: f64 = lowest_pt(&page.images)
        .max(lowest_pt(&page.text_boxes))
        .max(lowest_pt(&page.shapes))
        .max(lowest_pt(&page.charts));
    rows_down_to(&page.table, bottom_pt)
}

/// How many of `table`'s rows begin above `bottom_pt`.
fn rows_down_to(table: &Table, bottom_pt: f64) -> usize {
    let mut row_top_pt: f64 = 0.0;
    table
        .rows
        .iter()
        .take_while(|row| {
            let reached: bool = row_top_pt < bottom_pt;
            row_top_pt += row.height.or(row.minimum_height).unwrap_or(0.0);
            reached
        })
        .count()
}

/// Apply an explicit print percentage, or shrink to the selected fit bounds.
///
/// A sheet with `<pageSetUpPr fitToPage="1"/>` and `fitToWidth="1"` asks Excel
/// to scale it onto one page wide rather than to spill the overflow onto a
/// second strip. Reading neither attribute printed the repository workbook on
/// 53 pages where Excel prints 23 (issue #530).
///
/// `fitToHeight` bounds the row direction the same way, and ECMA-376 defaults
/// it to one page just as it defaults `fitToWidth`, so a sheet naming neither
/// is asking to be squeezed onto a single page both ways. Excel obeys the
/// tighter of the two bounds: the reported college-budget workbook fits A3's
/// width at 0.89 and its height at 0.78, and its native export is one page at
/// 0.78 (issue #1181).
///
/// Excel scales the whole sheet, not the columns alone, so the row heights and
/// the type scale with the widths — the audited sheet's 10pt body text prints
/// at 7.50pt, the same 0.75 the columns take.
///
/// An explicit percentage is a different instruction: it is not a bound to be
/// satisfied but a factor to apply, so it multiplies the sheet outright and
/// enlarges it when it names more than 100%. Fit-to-page, by contrast, never
/// scales *up* to fill a page, so a sheet that already fits is left alone.
/// Retaining 100% dimensions for a sheet declaring `scale="85"` left adjacent
/// row-6 label origins 108pt apart against native Excel's 91.8pt (issue
/// #1817).
///
/// Scaling happens before the column groups are packed, so a shrunk sheet fits
/// correspondingly more columns and rows on each page, as Excel's does.
///
/// A fit never goes below Excel's 10% minimum; a sheet that would need less
/// prints at 10% across more pages (issue #2474).
fn fit_page_to_pages(
    page: SheetPage,
    fit: SheetFit,
    header_footer_scales_with_doc: bool,
) -> SheetPage {
    // The two modes are alternatives, and this is where the sheet's choice is
    // resolved: Excel greys the "Adjust to" box out while "Fit to" is
    // selected but keeps whatever percentage the file last carried rather
    // than clearing it, so a real workbook can declare both. Applying both
    // would scale the sheet twice.
    if !fit.fits_to_page
        && let Some(percentage) = fit.print_percentage
    {
        return scale_sheet_page(
            page,
            f64::from(percentage) / 100.0,
            header_footer_scales_with_doc,
        );
    }
    let Some(scale) = page_fit_scale(&page, fit) else {
        return page;
    };
    if scale >= 1.0 {
        return page;
    }
    // Excel stops shrinking at its 10% minimum, the floor of the percentage
    // `<pageSetup scale>` may name. A sheet that would need less to meet its
    // bounds prints at 10% and runs onto further pages instead: the 400-row
    // sheet of issue #2474 needs 9.53% to fit one page tall, and Excel prints
    // it at 10% on two pages of 381 and 19 rows.
    let floor: f64 = f64::from(*super::fit_to_page::PRINT_PERCENTAGE_RANGE.start()) / 100.0;
    scale_sheet_page(page, scale.max(floor), header_footer_scales_with_doc)
}

/// The scale at which `page` meets the bounds of `fit`; `None` when nothing
/// bounds it.
fn page_fit_scale(page: &SheetPage, fit: SheetFit) -> Option<f64> {
    let printable_width: f64 = page.size.width - page.margins.left - page.margins.right;
    let total_width: f64 = page.table.column_widths.iter().sum();
    let printable_height: f64 = page.size.height - page.margins.top - page.margins.bottom;
    [
        fit_scale(fit.pages_wide, printable_width, total_width).map(|scale| {
            fit_scale_to_column_breaks(
                scale,
                fit.pages_wide.unwrap_or(1),
                &page.table.column_widths,
                printable_width,
            )
        }),
        fit_scale(fit.pages_tall, printable_height, fit.sheet_height_pt).map(|scale| {
            fit_scale_to_row_breaks(
                scale,
                fit.pages_tall.unwrap_or(1),
                &page.table,
                fit.sheet_height_pt,
                printable_height,
            )
        }),
    ]
    .into_iter()
    .flatten()
    .chain(fit.scale_limit)
    .reduce(f64::min)
}

/// The scale that fits `total_pt` of sheet into `pages` pages of `printable_pt`,
/// or `None` when that direction is unconstrained — either unbounded by the
/// file (a declared zero is Excel's "as many pages as it takes") or unmeasurable.
///
/// Excel's auto-fit scale is a whole percent, truncated rather than rounded so
/// the content stays within the bound. The caller clamps the result to Excel's
/// 10% minimum, below which the content no longer fits and runs onto further
/// pages (issue #2474). Keeping the raw ratio leaves every derived
/// type size a fraction of a point off the printed sheet — the audited sheet
/// came out at 7.55pt against Excel's 7.50pt.
fn fit_scale(pages: Option<u32>, printable_pt: f64, total_pt: f64) -> Option<f64> {
    let pages: u32 = pages.filter(|pages| *pages > 0)?;
    if printable_pt <= 0.0 || total_pt <= 0.0 {
        return None;
    }
    let exact_scale: f64 = (printable_pt * f64::from(pages)) / total_pt;
    Some((exact_scale * 100.0).floor() / 100.0)
}

/// The largest whole percent, from `scale` down, at which the columns pack
/// into `pages` page-columns.
///
/// [`fit_scale`] divides the total width evenly, but a page-column breaks
/// only between columns, so on more than one page wide the last columns of
/// each page-column can fall short and spill onto a page-column past the
/// bound. Excel shrinks further until they fit: a sheet fitted to two pages
/// wide prints on two page-columns. Excel's 10% floor still applies.
fn fit_scale_to_column_breaks(
    scale: f64,
    pages: u32,
    column_widths: &[f64],
    printable_width: f64,
) -> f64 {
    let floor_percent: u32 = *super::fit_to_page::PRINT_PERCENTAGE_RANGE.start();
    let mut percent: u32 = (scale * 100.0).round() as u32;
    while percent > floor_percent && percent < 100 {
        let factor: f64 = f64::from(percent) / 100.0;
        let scaled: Vec<f64> = column_widths.iter().map(|width| width * factor).collect();
        if column_groups(&scaled, printable_width, printable_width, &[]).len() <= pages as usize {
            break;
        }
        percent -= 1;
    }
    if percent >= 100 {
        return scale;
    }
    f64::from(percent) / 100.0
}

/// The largest whole percent, from `scale` down, at which the rows print on
/// `pages` pages: the counterpart down the sheet of
/// [`fit_scale_to_column_breaks`].
///
/// A page breaks only between rows, and every page after the first repeats
/// the print-title rows, so the even share of the height can need a page more
/// than the bound. Windows Excel keeps room for the title rows on every page,
/// the first included, though that page prints them once: eight probe sheets
/// fitted one to three pages tall, two with titles, print at this percentage
/// or one below it.
///
/// Only a page carrying the whole sheet (`sheet_height_pt`) can tell; a
/// streamed chunk or the rows between manual breaks keep the even share.
fn fit_scale_to_row_breaks(
    scale: f64,
    pages: u32,
    table: &Table,
    sheet_height_pt: f64,
    printable_height: f64,
) -> f64 {
    const WHOLE_SHEET_TOLERANCE_PT: f64 = 1.0;
    let mut percent: u32 = (scale * 100.0).round() as u32;
    if pages < 2 || percent >= 100 {
        return scale;
    }
    let Some(heights) = table
        .rows
        .iter()
        .map(|row| row.height.or(row.minimum_height))
        .collect::<Option<Vec<f64>>>()
    else {
        return scale;
    };
    if (heights.iter().sum::<f64>() - sheet_height_pt).abs() > WHOLE_SHEET_TOLERANCE_PT {
        return scale;
    }
    let lead: usize = table.non_repeating_header_row_count.min(heights.len());
    let titles_end: usize = (lead + table.header_row_count).min(heights.len());
    let titles_pt: f64 = heights[lead..titles_end].iter().sum();
    let floor_percent: u32 = *super::fit_to_page::PRINT_PERCENTAGE_RANGE.start();
    while percent > floor_percent {
        // The page's height in sheet points, less the titles'.
        let room_pt: f64 = printable_height / f64::from(percent) * 100.0 - titles_pt;
        if row_pages(&heights, room_pt) <= pages as usize {
            break;
        }
        percent -= 1;
    }
    f64::from(percent) / 100.0
}

/// The pages `heights` print on when each holds `room_pt` of whole rows, and
/// at least one row.
fn row_pages(heights: &[f64], room_pt: f64) -> usize {
    const FIT_TOLERANCE_PT: f64 = 1e-4;
    let mut pages: usize = 1;
    let mut used_pt: f64 = 0.0;
    for height_pt in heights {
        if used_pt > 0.0 && used_pt + height_pt > room_pt + FIT_TOLERANCE_PT {
            pages += 1;
            used_pt = 0.0;
        }
        used_pt += height_pt;
    }
    pages
}

/// Multiply a sheet's widths, heights, type sizes, cell padding, and anchored
/// drawings by `scale`.
///
/// Padding has to scale with the rest: it is a fixed per-row overhead, so
/// leaving it at full size while the rows shrink costs a constant slice of
/// every row and accumulates into whole extra pages over a long sheet.
///
/// The header and footer scale too, unless the sheet opts out.
/// `headerFooter/@scaleWithDoc` defaults to 1 (ECMA-376 §18.3.1.46), so Excel
/// shrinks them with the sheet; leaving them at full size printed the Gantt
/// template's 8pt `&8` run beside 5.85pt body text (issue #940).
fn scale_sheet_page(
    mut page: SheetPage,
    scale: f64,
    header_footer_scales_with_doc: bool,
) -> SheetPage {
    if header_footer_scales_with_doc {
        for header_footer in page.header_footer_stories_mut() {
            scale_header_footer_with_sheet(header_footer, scale);
        }
    }
    // Every size below is multiplied by the scale outright. The factor itself
    // rides on the table because a rule Excel evaluates at the declared size
    // and scales afterwards cannot be recovered from the products — the
    // wrapped-line advance of issue #1163 is one.
    page.table.print_scale = Some(page.table.print_scale.unwrap_or(1.0) * scale);
    for width in &mut page.table.column_widths {
        *width *= scale;
    }
    // Normal-font XLSX cells inherit this value instead of carrying an own
    // padding override, so it has to follow the same print scale explicitly.
    if let Some(padding) = page.table.default_cell_padding.as_mut() {
        padding.top *= scale;
        padding.right *= scale;
        padding.bottom *= scale;
        padding.left *= scale;
    }
    // An anchored chart is measured against the sheet's own columns and rows,
    // so the scale that shrinks those has to shrink the chart with them —
    // otherwise the fitted grid slides out from under a full-size chart. On
    // the reported workbook the 0.82 scale left the chart 183pt wider than
    // the band it is anchored to, spilling past the printable edge (#982).
    //
    // The scale rides on the placement rather than being folded into its frame
    // because Excel shrinks the whole drawing, not just the box around it: the
    // chart's tick labels, category labels and legend scale with it. Shrinking
    // the frame alone printed them at the size the chart XML declares, about
    // 22% larger than the native export's (#1069).
    for placement in page
        .charts
        .iter_mut()
        .filter_map(|chart| chart.placement.as_mut())
    {
        placement.x_offset_pt *= scale;
        placement.y_offset_pt *= scale;
        placement.print_scale *= scale;
        scale_clip_window(&mut placement.clip_window, scale);
    }
    // A picture is anchored to the same columns and rows, so it shrinks with
    // them too. Scaling the grid alone printed the reported workbook's photo
    // at 234.95 x 171.05pt against the native export's 192.66 x 140.26 —
    // 1/0.82 in each axis, the print scale never reaching it — and 84.83pt
    // further down the page (#1111).
    //
    // The scale goes into the frame rather than riding beside it as the
    // chart's does: a picture carries no text of its own, so there is nothing
    // in it that a plain resize would leave at full size.
    for image in &mut page.images {
        image.x_offset_pt *= scale;
        image.y_offset_pt *= scale;
        scale_clip_window(&mut image.clip_window, scale);
        if let Some(width) = image.image.width.as_mut() {
            *width *= scale;
        }
        if let Some(height) = image.image.height.as_mut() {
            *height *= scale;
        }
    }
    // A line shape is anchored to the same columns and rows, and Excel scales
    // its stroke with the page: the budget workbook's `a:ln w="12700"`
    // separators trace as 0.78pt lines on its 0.78-fitted export (#1566).
    for sheet_shape in &mut page.shapes {
        scale_sheet_shape(sheet_shape, scale);
    }
    // A text box or shape is anchored to the same columns and rows, and
    // Excel prints it at the sheet's scale with its text: left at full size,
    // a fitted sheet's labels sat where the unscaled grid would put them.
    for text_box in &mut page.text_boxes {
        scale_sheet_text_box(text_box, scale);
    }
    for row in &mut page.table.rows {
        if let Some(height) = row.height.as_mut() {
            *height *= scale;
        }
        // An auto row's floor — the height Windows Excel autofits its wrapped
        // lines to — is a row height like any other and shrinks with it.
        if let Some(floor) = row.minimum_height.as_mut() {
            *floor *= scale;
        }
        for cell in &mut row.cells {
            if let Some(window) = cell.merge_row_window.as_mut() {
                window.offset_pt *= scale;
                window.height_pt *= scale;
            }
            if let Some(padding) = cell.padding.as_mut() {
                padding.top *= scale;
                padding.right *= scale;
                padding.bottom *= scale;
                padding.left *= scale;
            }
            for block in &mut cell.content {
                scale_block_font_sizes(block, scale);
            }
        }
    }
    page
}

/// Scale every run of a header or footer and retain the same factor for its
/// horizontal sheet-coordinate box.
///
/// A run that states no size takes the renderer's default rather than being
/// left alone: it is the size the run actually prints at, and skipping it left
/// the Gantt template's leading `_x000D_` at 11pt while everything around it
/// shrank (issue #940).
///
/// Excel applies the fit factor to the story's coordinates too. Retaining it
/// separately lets the renderer reconstruct the scaled horizontal seat without
/// scaling these already-adjusted font sizes a second time (issue #1510).
fn scale_header_footer_with_sheet(header_footer: &mut HeaderFooter, scale: f64) {
    header_footer.sheet_print_scale = Some(header_footer.sheet_print_scale.unwrap_or(1.0) * scale);
    for paragraph in &mut header_footer.paragraphs {
        for element in &mut paragraph.elements {
            if let HFInline::Run(run) = element {
                let size_pt: f64 = run
                    .style
                    .font_size
                    .unwrap_or(crate::defaults::TYPST_DEFAULT_FONT_SIZE_PT);
                run.style.font_size = Some(size_pt * scale);
            }
        }
    }
}

fn scale_block_font_sizes(block: &mut Block, scale: f64) {
    match block {
        Block::Paragraph(paragraph) => {
            for run in &mut paragraph.runs {
                if let Some(size) = run.style.font_size.as_mut() {
                    *size *= scale;
                }
            }
        }
        Block::Table(table) => {
            for row in &mut table.rows {
                for cell in &mut row.cells {
                    for nested in &mut cell.content {
                        scale_block_font_sizes(nested, scale);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Concatenate the repeated title columns before a column group's table.
fn prepend_title_columns(title_table: &Table, group_table: Table) -> Table {
    let mut column_widths: Vec<f64> = title_table.column_widths.clone();
    column_widths.extend(group_table.column_widths.iter().copied());

    let rows: Vec<TableRow> = title_table
        .rows
        .iter()
        .zip(group_table.rows)
        .map(|(title_row, group_row)| {
            let mut cells: Vec<TableCell> = title_row.cells.clone();
            cells.extend(group_row.cells);
            TableRow {
                cant_split: false,
                minimum_height: group_row.minimum_height,
                cells,
                height: group_row.height,
            }
        })
        .collect();

    Table {
        rows,
        column_widths,
        ..group_table
    }
}

/// Greedily pack columns left-to-right into groups whose summed width fits
/// their capacity; every group holds at least one column. The first group
/// packs against `first_group_width` (the full printable width — it shows
/// the title columns in place); later groups pack against
/// `overflow_group_width`, which reserves room for the prepended titles. A
/// column in `manual_starts` opens a group whatever fits.
fn column_groups(
    column_widths: &[f64],
    first_group_width: f64,
    overflow_group_width: f64,
    manual_starts: &[usize],
) -> Vec<(usize, usize)> {
    let mut groups: Vec<(usize, usize)> = Vec::new();
    let mut start: usize = 0;
    let mut acc: f64 = 0.0;
    for (index, width) in column_widths.iter().enumerate() {
        let capacity: f64 = if groups.is_empty() {
            first_group_width
        } else {
            overflow_group_width
        };
        if index > start && (acc + width > capacity || manual_starts.contains(&index)) {
            groups.push((start, index));
            start = index;
            acc = 0.0;
        }
        acc += width;
    }
    groups.push((start, column_widths.len()));
    groups
}

/// The tail of an unwrapped line that reaches past a page-column boundary
/// from a cell printed before it.
struct SpillContinuation<'a> {
    /// The cell whose line continues.
    source: &'a TableCell,
    /// Width of the line already printed before the boundary, from the
    /// source cell's own left gridline.
    offset_pt: f64,
    /// Width the line still reaches past the boundary.
    remaining_pt: f64,
}

/// Which of the lines that run past a page-column boundary go on on the
/// page-column after it.
enum ContinuationReach {
    Everywhere,
    /// Those of a cell from this column on, and those that reach the sheet's
    /// last printed column.
    FromColumn(usize),
    /// Those that reach this column, by table row; none on a row without one.
    ToColumnOnRow(Vec<Option<usize>>),
}

/// Call `visit` with each cell of `table`, its row and the columns it covers.
fn for_each_placed_cell(table: &Table, mut visit: impl FnMut(usize, (usize, usize), &TableCell)) {
    let column_count: usize = table.column_widths.len();
    let mut rowspan_remaining: Vec<u32> = vec![0; column_count];
    for (row_index, row) in table.rows.iter().enumerate() {
        let mut column: usize = 0;
        for cell in &row.cells {
            while column < column_count && rowspan_remaining[column] > 0 {
                rowspan_remaining[column] -= 1;
                column += 1;
            }
            if column >= column_count {
                break;
            }
            let end: usize = (column + cell.col_span.max(1) as usize).min(column_count);
            if cell.row_span > 1 {
                rowspan_remaining[column..end].fill(cell.row_span - 1);
            }
            visit(row_index, (column, end), cell);
            column = end;
        }
        for remaining in &mut rowspan_remaining[column.min(column_count)..] {
            *remaining = remaining.saturating_sub(1);
        }
    }
}

/// One past the last column a cell of `table` uses. A row's fill runs on over
/// the cells past the used range, and column letters are no cells.
fn used_column_end(table: &Table) -> usize {
    let strip: usize = RepeatedRows::of(table).strip;
    let mut used_end: usize = 0;
    for_each_placed_cell(table, |row_index, (_, end), cell| {
        if row_index >= strip && cell_carries_ink(cell) && !cell.is_unstated {
            used_end = used_end.max(end);
        }
    });
    used_end
}

/// Where the values of a sheet's cells stand, by printed page.
struct TextColumns {
    row_count: usize,
    /// How many columns the sheet prints, those a line runs over included.
    column_count: usize,
    /// Row ranges, one a printed page; the whole table when the pages are not
    /// known.
    pages: Vec<std::ops::Range<usize>>,
    /// The columns some cell with a value covers, in order, for each of
    /// `pages`.
    by_page: Vec<std::collections::BTreeSet<usize>>,
    /// One past the last column of the sheet's used range, whichever part of
    /// the sheet these rows are.
    used_end: usize,
}

impl TextColumns {
    fn of(table: &Table, body_height_pt: f64, used_end: usize) -> Self {
        let row_count: usize = table.rows.len();
        let column_count: usize = table.column_widths.len();
        let starts: Vec<usize> = page_start_rows(table, body_height_pt).unwrap_or_default();
        let mut bounds: Vec<usize> = vec![0];
        bounds.extend(starts);
        bounds.push(row_count);
        let pages: Vec<std::ops::Range<usize>> =
            bounds.windows(2).map(|pair| pair[0]..pair[1]).collect();

        let strip: usize = RepeatedRows::of(table).strip;
        let mut by_page: Vec<std::collections::BTreeSet<usize>> =
            vec![Default::default(); pages.len()];
        let mut page: usize = 0;
        for_each_placed_cell(table, |row_index, (column, end), cell| {
            while pages.get(page).is_some_and(|rows| rows.end <= row_index) {
                page += 1;
            }
            // The column letters of printed headings are no cells.
            if row_index >= strip
                && cell_holds_a_value(cell)
                && let Some(text) = by_page.get_mut(page)
            {
                text.extend(column..end);
            }
        });
        Self {
            row_count,
            column_count,
            pages,
            by_page,
            used_end,
        }
    }

    /// The lines Windows Excel draws again on the page-column `[start, end)`:
    /// those that reach the first column holding a value on that page. On a
    /// page that runs on past the used range its last column serves as well,
    /// and any other page without a value of its own shows no line.
    fn continuation_reach(&self, (start, end): (usize, usize)) -> ContinuationReach {
        // The used range may also end with the page and only a line's text run
        // on past it.
        let runs_past: bool =
            end > self.used_end || (end == self.used_end && end < self.column_count);
        let past_used_range: Option<usize> = runs_past.then(|| end - 1);
        let mut columns: Vec<Option<usize>> = vec![None; self.row_count];
        for (rows, text) in self.pages.iter().zip(&self.by_page) {
            let column: Option<usize> = text.range(start..end).next().copied().or(past_used_range);
            columns[rows.clone()].fill(column);
        }
        ContinuationReach::ToColumnOnRow(columns)
    }
}

/// The continuation `cell`, starting at column `cell_start` before
/// `boundary`, sends past that boundary — `None` when it ends first.
///
/// Both the reach and the line have to cross. `spill_width` is the reach the
/// line may paint across, in whole columns, and it bounds where the clip cuts
/// the text off; `spill_line_extent` is the line itself, which usually ends
/// inside that reach. Excel prints nothing on the next page-column for a line
/// that ends on the boundary — `Customer Group Developer` reaches its
/// page-column's last point exactly and stops (issue #1659) — so a line short
/// of it is not redrawn there at all. A cell carrying no line extent — a
/// synthetic table — is taken to fill its reach.
///
/// A merged cell's spill is the merge's own width, so it never reaches past
/// the merge and never continues this way; [`slice_table_columns`] gives each
/// part of a straddling merge a [`SheetMergeWindow`] instead.
fn spill_continuation_past<'a>(
    cell: &'a TableCell,
    cell_start: usize,
    boundary: usize,
    table: &Table,
) -> Option<SpillContinuation<'a>> {
    let column_widths: &[f64] = &table.column_widths;
    // Only a line painting towards the later columns from its own near edge
    // continues this way; any other is cut at the page-column edge.
    if paints_towards_earlier_columns(cell, table.right_to_left) {
        return None;
    }
    let spill_width: f64 = cell.spill_width?;
    let offset_pt: f64 = column_widths[cell_start..boundary].iter().sum();
    let remaining_pt: f64 = spill_width - offset_pt;
    let reach_pt: f64 = cell
        .spill_line_extent
        .map_or(spill_width, |extent| extent.reach_pt().min(spill_width));
    (remaining_pt > 0.0 && reach_pt > offset_pt).then_some(SpillContinuation {
        source: cell,
        offset_pt,
        remaining_pt,
    })
}

/// Whether a cell's unwrapped line runs into `column`.
fn line_reaches(cell: &TableCell, cell_start: usize, column: usize, table: &Table) -> bool {
    let to_column: f64 = table.column_widths[cell_start..column.max(cell_start)]
        .iter()
        .sum();
    cell.spill_line_extent
        .is_some_and(|extent| extent.reach_pt() > to_column)
}

/// Whether a cell's unwrapped line paints towards the columns before it: one
/// anchored on its centre does, and one anchored on its far edge, the right
/// on a sheet from left to right.
fn paints_towards_earlier_columns(cell: &TableCell, right_to_left: bool) -> bool {
    use crate::ir::Alignment;
    let alignment: Option<Alignment> = cell.content.iter().find_map(|block| match block {
        Block::Paragraph(paragraph) => paragraph.style.alignment,
        _ => None,
    });
    match alignment {
        Some(Alignment::Center) => true,
        Some(Alignment::Right) => !right_to_left,
        _ => right_to_left,
    }
}

/// Whether a cell paints any text of its own. A cell beyond the used range
/// carries no blocks; an explicit empty string carries a run with no text.
fn cell_carries_text(cell: &TableCell) -> bool {
    cell.content.iter().any(|block| match block {
        Block::Paragraph(paragraph) => paragraph.runs.iter().any(|run| !run.text.is_empty()),
        _ => true,
    })
}

/// Whether a cell holds a value, an empty string included.
fn cell_holds_a_value(cell: &TableCell) -> bool {
    cell.counts_as_value || cell_carries_text(cell)
}

/// Build a table containing only columns `[start, end)`, truncating cell
/// spans at the group boundary. A merged cell that starts before the group
/// keeps its geometry (background/border); its content is described below.
///
/// An unmerged cell whose unwrapped line spills past the boundary is printed
/// again on this page-column: Excel redraws the whole line in the group's
/// first cell, shifted left by the width it already printed, and clips it at
/// the page-column's edge, where `continuation_reach` lets it. On the native export of
/// `tests/fixtures/xlsx/customers_overflow_strip.xlsx` every tail on the strip
/// sits exactly the first page-column's 450pt to the left of where the same
/// word stands on page 1 (issue #1381). The continuation keeps the source's
/// inset and vertical seat so its baseline matches; the fill and border are
/// the strip cell's own.
///
/// A merged cell whose unwrapped line crosses the boundary prints its line on
/// every page-column it spans, laid out across the whole merge (its
/// alignment included) and cut at each part's edges; each part carries a
/// [`SheetMergeWindow`]. A LibreOffice render of
/// `tests/fixtures/xlsx/merged_row_overflows_page_column.xlsx` redraws the
/// merge's line on the following page-column at a negative x so its tail
/// lands there (#631). A wrapped merge is wrapped at the whole merge's width
/// and each part prints the share of its lines that falls there, the same
/// way.
fn slice_table_columns(
    table: &Table,
    (start, end): (usize, usize),
    continuation_reach: &ContinuationReach,
) -> ColumnGroupSlice {
    let column_count: usize = table.column_widths.len();
    // Tracks rows still covered by a row-spanning cell, per column.
    let mut rowspan_remaining: Vec<usize> = vec![0; column_count];
    // Sums of the same column widths can differ by an ulp.
    const PAGE_EDGE_TOLERANCE_PT: f64 = 1e-6;
    let group_width: f64 = table.column_widths[start..end].iter().sum();

    let mut rows: Vec<TableRow> = Vec::with_capacity(table.rows.len());
    let mut inked_row_count: usize = 0;
    let mut repeated_titles_inked: bool = false;
    let RepeatedRows {
        strip,
        titles_start,
        titles_end,
    } = RepeatedRows::of(table);
    for (row_index, row) in table.rows.iter().enumerate() {
        let mut column_cursor: usize = 0;
        let mut cells: Vec<TableCell> = Vec::new();
        let mut row_paints: bool = false;
        // The line, if any, still reaching into this group from a cell on an
        // earlier page-column. Only a row's last text before the boundary can
        // reach it: any later text or merge blocks the spill first.
        let mut pending_continuation: Option<(SpillContinuation<'_>, bool)> = None;
        // One past the last row a painting cell here spans down to: a merge
        // paints on through every row it covers.
        let mut row_ink_reach: usize = 0;

        for cell in &row.cells {
            while column_cursor < column_count && rowspan_remaining[column_cursor] > 0 {
                rowspan_remaining[column_cursor] -= 1;
                column_cursor += 1;
            }
            if column_cursor >= column_count {
                break;
            }

            let span: usize = cell.col_span.max(1) as usize;
            let cell_start: usize = column_cursor;
            let cell_end: usize = (column_cursor + span).min(column_count);

            if cell.row_span > 1 {
                for occupied in rowspan_remaining.iter_mut().take(cell_end).skip(cell_start) {
                    *occupied = (cell.row_span - 1) as usize;
                }
            }

            if cell_end <= start {
                if let Some(continuation) = spill_continuation_past(cell, cell_start, start, table)
                {
                    let goes_on: bool = match continuation_reach {
                        ContinuationReach::Everywhere => true,
                        ContinuationReach::FromColumn(column) => {
                            cell_start >= *column
                                || line_reaches(cell, cell_start, column_count - 1, table)
                        }
                        ContinuationReach::ToColumnOnRow(columns) => columns[row_index]
                            .is_some_and(|column| line_reaches(cell, cell_start, column, table)),
                    };
                    pending_continuation = Some((continuation, goes_on));
                } else if cell_carries_text(cell) || span > 1 {
                    pending_continuation = None;
                }
            }

            let overlap_start: usize = cell_start.max(start);
            let overlap_end: usize = cell_end.min(end);
            if overlap_start < overlap_end {
                let mut sliced: TableCell = cell.clone();
                sliced.col_span = (overlap_end - overlap_start) as u32;
                let straddles: bool = cell_start < start || cell_end > end;
                if straddles && span > 1 && sliced.spill_width.is_some() {
                    // A merge whose unwrapped line crosses a page-column
                    // boundary: Excel lays the line out across the whole
                    // merge and prints on each page-column the part that
                    // falls there, so each part carries where it sits in
                    // the merge (issue #631).
                    let part_width: f64 =
                        table.column_widths[overlap_start..overlap_end].iter().sum();
                    sliced.spill_width = Some(part_width);
                    sliced.merge_window = Some(SheetMergeWindow {
                        offset_pt: table.column_widths[cell_start..overlap_start].iter().sum(),
                        width_pt: table.column_widths[cell_start..cell_end].iter().sum(),
                    });
                    sliced.spill_runs_off_page = cell_end > end;
                } else if straddles && span > 1 && cell.wraps_text {
                    // A wrapped merge crossing a page-column boundary: Excel
                    // wraps the text at the whole merge's width and prints on
                    // each page-column the part of every line that falls
                    // there, so each part keeps the text and its window.
                    sliced.merge_window = Some(SheetMergeWindow {
                        offset_pt: table.column_widths[cell_start..overlap_start].iter().sum(),
                        width_pt: table.column_widths[cell_start..cell_end].iter().sum(),
                    });
                } else if cell_start < start {
                    // Continuation of a merge that began on an earlier page
                    // and prints nothing of its own past the boundary.
                    sliced.content = Vec::new();
                    sliced.spill_width = None;
                } else if let Some(spill) = sliced.spill_width {
                    // The spill width was measured against the whole sheet, so
                    // it can reach far past the columns this page actually
                    // carries — on a sheet wide enough to split, past the paper
                    // edge, losing the ink entirely (#631). Clamp it to what
                    // the group holds on the side(s) the line paints toward.
                    let own: f64 = table.column_widths[cell_start..cell_end].iter().sum();
                    let before: f64 = table.column_widths[start..cell_start.max(start)]
                        .iter()
                        .sum();
                    let after: f64 = table.column_widths[cell_end.min(end)..end].iter().sum();
                    if let Some(left) = sliced.spill_reach_left_pt {
                        let right: f64 = (spill - own - left).max(0.0);
                        sliced.spill_runs_off_page = right > after + PAGE_EDGE_TOLERANCE_PT;
                        let left: f64 = left.min(before);
                        sliced.spill_reach_left_pt = Some(left);
                        sliced.spill_width = Some(own + left + right.min(after));
                    } else if paints_towards_earlier_columns(&sliced, table.right_to_left) {
                        sliced.spill_width = Some(spill.min(own + before));
                    } else {
                        let available: f64 = table.column_widths[overlap_start..end].iter().sum();
                        sliced.spill_runs_off_page = spill > available + PAGE_EDGE_TOLERANCE_PT;
                        sliced.spill_width = Some(spill.min(available));
                    }
                }
                // A straddling merge paints on here even with its content
                // blanked: the merge's line continues on this page-column in
                // a spreadsheet application (#631). Any merge prints, empty
                // and unstyled too: Windows Excel prints the page an empty
                // merge alone falls on.
                let mut cell_paints: bool = cell_start < start
                    || span > 1
                    || cell.row_span > 1
                    || cell_carries_ink(&sliced);
                if cell_start == start
                    && span == 1
                    && cell.row_span <= 1
                    && !cell_carries_text(cell)
                    && let Some((continuation, goes_on)) = pending_continuation.take()
                {
                    // A line that is not drawn here still makes the rows it
                    // would have run on over count as used.
                    cell_paints = true;
                    if !goes_on {
                        row_paints = true;
                        row_ink_reach = row_ink_reach.max(row_index + 1);
                        cells.push(sliced);
                        column_cursor = cell_end;
                        continue;
                    }
                    sliced.content = continuation.source.content.clone();
                    sliced.spill_width = Some(continuation.remaining_pt.min(group_width));
                    sliced.spill_runs_off_page =
                        continuation.remaining_pt > group_width + PAGE_EDGE_TOLERANCE_PT;
                    sliced.spill_continuation_offset_pt = Some(continuation.offset_pt);
                    sliced.padding = continuation.source.padding;
                    sliced.vertical_align = continuation.source.vertical_align;
                }
                row_paints |= cell_paints;
                if cell_paints {
                    row_ink_reach = row_ink_reach.max(row_index + cell.row_span.max(1) as usize);
                }
                cells.push(sliced);
            }

            column_cursor = cell_end;
        }

        // Columns occupied only by rowspans still need their counters advanced.
        while column_cursor < column_count {
            if rowspan_remaining[column_cursor] > 0 {
                rowspan_remaining[column_cursor] -= 1;
            }
            column_cursor += 1;
        }

        rows.push(TableRow {
            cant_split: false,
            // The row's own floor (Windows Excel's autofit of its wrapped
            // lines) belongs to the whole row, so every page-column keeps it.
            minimum_height: row.minimum_height,
            cells,
            height: row.height,
        });
        // The column letters of printed headings are no ink of the sheet's.
        if row_paints && row_index >= strip {
            inked_row_count = inked_row_count.max(row_ink_reach);
            repeated_titles_inked |= (titles_start..titles_end).contains(&row_index);
        }
    }
    let inked_row_count: usize = inked_row_count.min(rows.len());

    let table = Table {
        powerpoint: None,
        rows,
        column_widths: table.column_widths[start..end].to_vec(),
        header_row_count: table.header_row_count,
        non_repeating_header_row_count: table.non_repeating_header_row_count,
        alignment: table.alignment,
        default_cell_padding: table.default_cell_padding,
        use_content_driven_row_heights: table.use_content_driven_row_heights,
        default_vertical_align: table.default_vertical_align,
        seats_bottom_aligned_text_on_descender: table.seats_bottom_aligned_text_on_descender,
        bottom_aligned_descent_floor_pt: table.bottom_aligned_descent_floor_pt,
        seats_on_windows_descent: table.seats_on_windows_descent,
        border_paint_model: table.border_paint_model,
        prints_gridlines: table.prints_gridlines,
        prints_headings: table.prints_headings,
        centers_between_print_margins: table.centers_between_print_margins,
        centers_vertically_between_print_margins: table.centers_vertically_between_print_margins,
        right_to_left: table.right_to_left,
        print_scale: table.print_scale,
    };
    ColumnGroupSlice {
        table,
        inked_row_count,
        repeated_titles_inked,
    }
}

/// One page-column's table and how far down it paints anything.
struct ColumnGroupSlice {
    table: Table,
    /// One past the last row with a cell that paints text, a continued
    /// line, a fill, a border, a decoration, or a straddling merge; zero
    /// when nothing in the group paints.
    inked_row_count: usize,
    /// Whether a repeated print-title row paints anything in the group.
    repeated_titles_inked: bool,
}

/// Split a drawing-only sheet into page-columns at printable-width
/// boundaries.
///
/// Excel prints a drawing that crosses the printable edge clipped there and
/// continues it on the next page-column. The empty-sheet branch previously
/// emitted one page and let the pictures overflow the right margin — the
/// tomcat of `WithDrawing.xlsx` ran 36pt past the printable edge on a single
/// page where Excel prints two (issue #713). The table is empty, so
/// [`split_sheet_page_by_width`] has no column widths to split on; the
/// drawings' extents drive the paging instead.
///
/// Every drawing follows the page-column windows it reaches: pictures, text
/// boxes and shapes through [`drawings_on_page_column`], charts through
/// [`charts_on_page_column`]. A drawing crossing a window edge is clipped
/// there, and a continued copy carries a negative `x_offset_pt`. All their
/// extents drive the paging.
///
/// `max_page_columns` caps the page-columns as for
/// [`split_sheet_page_by_width`]; past it, the drawings' parts are not printed.
#[cfg(test)]
fn split_drawing_only_page(page: SheetPage, max_page_columns: Option<usize>) -> ColumnSplit {
    split_drawing_only_page_across(page, max_page_columns, &[], 0.0, &[])
}

/// [`split_drawing_only_page`] on the sheet's own columns: each page-column
/// ends at the last column that fits the printable width, as Excel pages a
/// sheet of cells, so a drawing past it continues on the next page-column
/// from that column's left edge. `column_tracks_pt` holds the printed width
/// of each column from column 1; past its last column, and with no columns
/// at all, page-columns are a printable width each.
fn split_drawing_only_page_across(
    page: SheetPage,
    max_page_columns: Option<usize>,
    column_tracks_pt: &[f64],
    frame_right_pt: f64,
    manual_starts: &[usize],
) -> ColumnSplit {
    let unsplit = |page: SheetPage| ColumnSplit {
        pages: vec![page],
        clipped_page_columns: 0,
        max_page_columns,
    };
    let printable_width: f64 = page.size.width - page.margins.left - page.margins.right;
    if printable_width <= 0.0 {
        return unsplit(page);
    }
    let image_extents = page
        .images
        .iter()
        .map(PagedDrawing::horizontal_extent)
        .chain(page.text_boxes.iter().map(PagedDrawing::horizontal_extent))
        .chain(page.shapes.iter().map(PagedDrawing::horizontal_extent))
        .map(|(x_pt, width_pt)| x_pt + width_pt);
    let chart_extents = page.charts.iter().filter_map(|chart| {
        chart
            .placement
            .map(|placement| placement.x_offset_pt + placement.width * placement.print_scale)
    });
    let right_extent: f64 = image_extents.chain(chart_extents).fold(
        frame_right_pt.max(last_track_reach_pt(column_tracks_pt)),
        f64::max,
    );
    // A drawing ending within the printable width can still cross the edge
    // of the last column that fits it, and so reach a second page-column.
    let mut lefts: Vec<f64> = page_row_tops_pt(
        column_tracks_pt,
        printable_width,
        right_extent,
        manual_starts,
    );
    // Past the columns priced, page-columns are a printable width each.
    while let Some(&last) = lefts.last()
        && last + printable_width < right_extent
    {
        lefts.push(last + printable_width);
    }
    if lefts.len() <= 1 {
        return unsplit(page);
    }
    let (group_count, clipped_page_columns) = cap_page_columns(lefts.len(), max_page_columns);

    let pages: Vec<SheetPage> = (0..group_count)
        .map(|group| {
            let window_left: f64 = lefts[group];
            let window_width: f64 = lefts.get(group + 1).map_or(printable_width, |next| {
                (next - window_left).min(printable_width)
            });
            let window = SheetClipWindow {
                left_pt: 0.0,
                width_pt: window_width,
            };
            let mut paged: SheetPage = page.clone();
            paged.images = drawings_on_page_column(&page.images, window_left, window);
            paged.text_boxes = drawings_on_page_column(&page.text_boxes, window_left, window);
            paged.shapes = drawings_on_page_column(&page.shapes, window_left, window);
            paged.charts = charts_on_page_column(&page.charts, window_left, window, group == 0);
            paged
        })
        .collect();
    ColumnSplit {
        pages,
        clipped_page_columns,
        max_page_columns,
    }
}

/// [`split_drawing_only_page`], then each page-column split down its rows:
/// the pages of a sheet holding only drawings, printed down, then over, as
/// Excel prints them.
///
/// `row_tracks_pt` holds the printed height of each row from row 1 down to
/// the last row a drawing reaches. Excel ends a page at the last row that
/// fits the printable height, so a page-row ends on a row boundary, and a
/// drawing crossing it is continued on the next page-row, shifted up by the
/// height already printed. Paging across alone painted every drawing below
/// the first page's printable height off the paper (issue #2519).
///
/// `frame_reach_pt` is the right and bottom edge, in sheet points, of any
/// drawing frame that prints smaller than its frame (an Office add-in's
/// icon): Excel pages the sheet by the frame, not by what prints in it.
pub(super) fn split_drawing_only_sheet(
    page: SheetPage,
    max_page_columns: Option<usize>,
    column_tracks_pt: &[f64],
    row_tracks_pt: &[f64],
    frame_reach_pt: (f64, f64),
    flow: &PageFlow,
) -> ColumnSplit {
    let across: ColumnSplit = split_drawing_only_page_across(
        page,
        max_page_columns,
        column_tracks_pt,
        frame_reach_pt.0,
        &flow.column_starts,
    );
    let columns: Vec<Vec<SheetPage>> = across
        .pages
        .into_iter()
        .map(|page| {
            split_drawing_only_page_down(page, row_tracks_pt, frame_reach_pt.1, &flow.row_starts)
        })
        .collect();
    ColumnSplit {
        pages: in_page_order(columns, flow.over_then_down)
            .into_iter()
            .map(mirror_page)
            .collect(),
        ..across
    }
}

/// A point just inside the last of a drawing-only sheet's printed tracks.
///
/// The tracks end at the cell a drawing's `to` corner names, and Excel
/// prints that cell even where the corner sits on its near edge: a shape
/// ending at the left edge of the first column past the page still gets that
/// column's page.
fn last_track_reach_pt(tracks_pt: &[f64]) -> f64 {
    const INSIDE_PT: f64 = 1e-3;
    match tracks_pt.split_last() {
        Some((last_pt, before)) if *last_pt > 0.0 => before.iter().sum::<f64>() + INSIDE_PT,
        _ => 0.0,
    }
}

/// Where each page-row of a drawing-only sheet starts, in sheet points: the
/// first at the sheet's top, every later one at the row boundary after the
/// last row that fits `printable_height_pt` (a row taller than that page
/// fills one alone) or at a row in `manual_starts`, until `bottom_pt` is
/// reached.
fn page_row_tops_pt(
    row_tracks_pt: &[f64],
    printable_height_pt: f64,
    bottom_pt: f64,
    manual_starts: &[usize],
) -> Vec<f64> {
    // Excel keeps no more breaks than this on a sheet.
    const MOST_BREAKS: usize = 1_026;
    let manual_starts: std::collections::HashSet<usize> =
        manual_starts.iter().copied().take(MOST_BREAKS).collect();
    let mut tops: Vec<f64> = vec![0.0];
    let mut page_top_pt: f64 = 0.0;
    let mut row_top_pt: f64 = 0.0;
    for (row, &track_pt) in row_tracks_pt.iter().enumerate() {
        if row_top_pt >= bottom_pt {
            break;
        }
        if row_top_pt > page_top_pt
            && (row_top_pt + track_pt - page_top_pt > printable_height_pt
                || manual_starts.contains(&row))
        {
            page_top_pt = row_top_pt;
            tops.push(page_top_pt);
        }
        row_top_pt += track_pt;
    }
    tops
}

/// One drawing-only page-column split into the page-rows its drawings
/// reach. A drawing goes on every page-row it reaches, its `y_offset_pt`
/// measured from that page-row's top; the renderer clips a drawing-only page
/// at its printable bottom edge. A chart no drawing anchors stays on the
/// first page-row.
fn split_drawing_only_page_down(
    page: SheetPage,
    row_tracks_pt: &[f64],
    frame_bottom_pt: f64,
    manual_starts: &[usize],
) -> Vec<SheetPage> {
    let printable_height_pt: f64 = page.size.height - page.margins.top - page.margins.bottom;
    let chart_extent = |chart: &SheetChart| {
        chart.placement.map(|placement| {
            (
                placement.y_offset_pt,
                placement.height * placement.print_scale,
            )
        })
    };
    let extents: Vec<(f64, f64)> = page
        .images
        .iter()
        .map(|image| (image.y_offset_pt, image.image.height.unwrap_or(0.0)))
        .chain(
            page.text_boxes
                .iter()
                .map(|text_box| (text_box.y_offset_pt, text_box.height)),
        )
        .chain(
            page.shapes
                .iter()
                .map(|shape| (shape.y_offset_pt, shape.height)),
        )
        .chain(page.charts.iter().filter_map(chart_extent))
        .collect();
    let bottom_pt: f64 = extents
        .iter()
        .map(|(y_pt, height_pt)| y_pt + height_pt)
        .fold(
            frame_bottom_pt.max(last_track_reach_pt(row_tracks_pt)),
            f64::max,
        );
    if printable_height_pt <= 0.0 || (bottom_pt <= printable_height_pt && manual_starts.is_empty())
    {
        return vec![page];
    }
    let tops: Vec<f64> =
        page_row_tops_pt(row_tracks_pt, printable_height_pt, bottom_pt, manual_starts);
    if tops.len() <= 1 {
        return vec![page];
    }
    let reaches = |(y_pt, height_pt): (f64, f64), top_pt: f64, end_pt: f64| {
        if height_pt > 0.0 {
            y_pt + height_pt > top_pt && y_pt < end_pt
        } else {
            y_pt >= top_pt && y_pt < end_pt
        }
    };
    tops.iter()
        .enumerate()
        .map(|(index, &top_pt)| {
            let end_pt: f64 = tops.get(index + 1).copied().unwrap_or(f64::INFINITY);
            let mut paged: SheetPage = page.clone();
            paged.images.retain(|image| {
                reaches(
                    (image.y_offset_pt, image.image.height.unwrap_or(0.0)),
                    top_pt,
                    end_pt,
                )
            });
            paged
                .images
                .iter_mut()
                .for_each(|image| image.y_offset_pt -= top_pt);
            paged.text_boxes.retain(|text_box| {
                reaches((text_box.y_offset_pt, text_box.height), top_pt, end_pt)
            });
            paged
                .text_boxes
                .iter_mut()
                .for_each(|text_box| text_box.y_offset_pt -= top_pt);
            paged
                .shapes
                .retain(|shape| reaches((shape.y_offset_pt, shape.height), top_pt, end_pt));
            paged
                .shapes
                .iter_mut()
                .for_each(|shape| shape.y_offset_pt -= top_pt);
            paged.charts.retain(|chart| match chart_extent(chart) {
                Some(extent) => reaches(extent, top_pt, end_pt),
                None => index == 0,
            });
            for chart in &mut paged.charts {
                if let Some(placement) = chart.placement.as_mut() {
                    placement.y_offset_pt -= top_pt;
                }
            }
            paged
        })
        .collect()
}

#[cfg(test)]
#[path = "xlsx_pagination_tests.rs"]
mod tests;
