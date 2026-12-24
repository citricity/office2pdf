//! The printed range of a sheet with no print area reaches its drawings.
//!
//! Without a print area, Excel prints from A1 to the later of the last
//! printed cell and the bottom-right cell of every drawing: a chart, picture,
//! text box or line right of the last printed column or below the last
//! printed row gets the pages it needs. Sizing the range from the cells alone
//! printed none of it (issue #2519).

use super::xlsx_cells::SheetContext;
use super::xlsx_drawing::{RawChartAnchor, RawImageAnchor, RawLineAnchor, RawTextBoxAnchor};

const EMU_PER_PT: f64 = 12_700.0;
/// Excel places drawings on whole screen pixels.
const HALF_PIXEL_PT: f64 = 0.375;
/// Excel's last column and row.
const MAX_COLUMN: u32 = 16_384;
const MAX_ROW: u32 = 1_048_576;

/// How far past its column a drawing that ends on the far edge prints.
pub(super) const PAST_TRACK_PT: f64 = 0.1;

/// Whether an end offset reaches its cell's far edge, to the nearest pixel.
pub(super) fn passes_track(offset_pt: f64, track_pt: f64) -> bool {
    track_pt > 0.0 && offset_pt >= track_pt - HALF_PIXEL_PT
}

/// A drawing anchor's corners as the worksheet drawing states them
/// (0-based cells, EMU offsets).
#[derive(Clone, Copy)]
pub(super) struct AnchorCorners {
    from_col: u32,
    from_col_off_emu: i64,
    from_row: u32,
    from_row_off_emu: i64,
    /// A two-cell anchor's `to` cell (0-based column, row).
    to: Option<(u32, u32)>,
    /// A one-cell or absolute anchor's extent.
    ext_emu: Option<(i64, i64)>,
    /// A two-cell anchor's `to` offsets (column, row), EMU.
    to_off_emu: (i64, i64),
    /// A turned drawing's rotation in degrees: Excel's printed range
    /// reaches the turned drawing's bounding box, not its anchor box, and so
    /// ends short of the anchor's last cell when the box is the smaller.
    rotation_deg: f64,
    /// An absolute anchor: its `from` offsets are page points, which the
    /// printed grid does not stretch.
    absolute: bool,
}

impl AnchorCorners {
    fn of(
        (from_col, from_col_off_emu, from_row, from_row_off_emu): (u32, i64, u32, i64),
        to: Option<(u32, i64, u32, i64)>,
        ext_emu: Option<(i64, i64)>,
    ) -> Self {
        Self {
            from_col,
            from_col_off_emu,
            from_row,
            from_row_off_emu,
            to: to.map(|(col, _, row, _)| (col, row)),
            ext_emu,
            to_off_emu: to.map_or((0, 0), |(_, col_off, _, row_off)| (col_off, row_off)),
            rotation_deg: 0.0,
            absolute: false,
        }
    }
}

/// The anchor corners of every drawing a sheet carries.
pub(super) fn sheet_anchor_corners(
    charts: Option<&Vec<RawChartAnchor>>,
    images: Option<&Vec<RawImageAnchor>>,
    text_boxes: Option<&Vec<RawTextBoxAnchor>>,
    line_shapes: Option<&Vec<RawLineAnchor>>,
) -> Vec<AnchorCorners> {
    let of_geometry = |g: &super::xlsx_drawing::ImageAnchorGeometry| AnchorCorners {
        absolute: g.absolute,
        ..AnchorCorners::of(
            (
                g.from_col,
                g.from_col_off_emu,
                g.from_row,
                g.from_row_off_emu,
            ),
            g.to,
            g.ext_emu,
        )
    };
    charts
        .into_iter()
        .flatten()
        .filter_map(|chart| chart.geometry.as_ref().map(of_geometry))
        .chain(images.into_iter().flatten().map(|image| AnchorCorners {
            rotation_deg: image.turn.rotation_deg,
            absolute: image.absolute,
            ..AnchorCorners::of(
                (
                    image.from_col,
                    image.from_col_off_emu,
                    image.from_row,
                    image.from_row_off_emu,
                ),
                image.to,
                image.ext_emu,
            )
        }))
        .chain(text_boxes.into_iter().flatten().map(|text_box| {
            AnchorCorners {
                // A shape in a group turns inside the group's own box.
                rotation_deg: text_box
                    .shape_geometry
                    .as_ref()
                    .filter(|_| text_box.frame.is_none())
                    .map_or(0.0, |shape| shape.rotation_deg),
                ..of_geometry(&text_box.geometry)
            }
        }))
        .chain(line_shapes.into_iter().flatten().map(|line| {
            AnchorCorners {
                rotation_deg: line
                    .shape
                    .as_ref()
                    .filter(|_| line.diagram.is_none() && line.control_mark.is_none())
                    .and_then(|shape| shape.rotation_deg)
                    .unwrap_or(0.0),
                ..of_geometry(&line.geometry)
            }
        }))
        .collect()
}

/// The 1-based track that holds the point `end_pt` from the sheet's origin,
/// walking tracks priced by `track_pt` (1-based). An end exactly on a
/// boundary counts in the next track, as a two-cell anchor whose `to` offset
/// is zero names the next cell.
fn track_holding(end_pt: f64, last_track: u32, track_pt: impl Fn(u32) -> f64) -> u32 {
    let mut edge_pt: f64 = 0.0;
    for track in 1..=last_track {
        edge_pt += track_pt(track);
        if edge_pt > end_pt {
            return track;
        }
    }
    last_track
}

/// The bottom-right printed cell (1-based column, row) a drawing reaches.
/// A two-cell anchor names it; a one-cell or absolute anchor reaches it by
/// its extent from its `from` corner, measured on the sheet's printed tracks.
fn anchor_extent(
    corners: &AnchorCorners,
    sheet: &umya_spreadsheet::Worksheet,
    ctx: &SheetContext,
) -> (u32, u32) {
    let turned = corners.rotation_deg.rem_euclid(180.0) != 0.0;
    if let Some((col, row)) = corners.to
        && !turned
    {
        if !ctx.uses_windows_layout() {
            return (col + 1, row + 1);
        }
        // Excel on Windows counts an end on its cell's far edge, or past it,
        // in the next cell: a chart ending there takes a page more.
        let (across, down): (f64, f64) =
            ctx.drawing_offset_pt(corners.to_off_emu.0, corners.to_off_emu.1);
        let past = |offset_pt: f64, track_pt: f64| u32::from(passes_track(offset_pt, track_pt));
        return (
            (col + 1 + past(across, ctx.column_width_pt(col + 1))).min(MAX_COLUMN),
            (row + 1 + past(down, ctx.printed_row_track_pt(sheet, row + 1, false))).min(MAX_ROW),
        );
    }
    let (from_x_pt, from_y_pt): (f64, f64) = if corners.absolute {
        (
            corners.from_col_off_emu as f64 / EMU_PER_PT,
            corners.from_row_off_emu as f64 / EMU_PER_PT,
        )
    } else {
        ctx.drawing_offset_pt(corners.from_col_off_emu, corners.from_row_off_emu)
    };
    let (to_x_pt, to_y_pt): (f64, f64) =
        ctx.drawing_offset_pt(corners.to_off_emu.0, corners.to_off_emu.1);
    let left_pt: f64 = (1..=corners.from_col)
        .map(|col| ctx.column_width_pt(col))
        .sum::<f64>()
        + from_x_pt;
    let top_pt: f64 = (1..=corners.from_row)
        .map(|row| ctx.printed_row_track_pt(sheet, row, false))
        .sum::<f64>()
        + from_y_pt;
    let (width_pt, height_pt): (f64, f64) = if let Some((col, row)) = corners.to {
        (
            (1..=col).map(|c| ctx.column_width_pt(c)).sum::<f64>() + to_x_pt - left_pt,
            (1..=row)
                .map(|r| ctx.printed_row_track_pt(sheet, r, false))
                .sum::<f64>()
                + to_y_pt
                - top_pt,
        )
    } else if let Some((cx, cy)) = corners.ext_emu {
        // A zero extent ends inside its start track.
        (cx.max(1) as f64 / EMU_PER_PT, cy.max(1) as f64 / EMU_PER_PT)
    } else {
        return (corners.from_col + 1, corners.from_row + 1);
    };
    // A turned drawing reaches the box around it turned about the anchor's
    // centre; one turned a quarter fills the anchor with its sides swapped.
    let degrees = corners.rotation_deg.rem_euclid(180.0);
    let (frame_w, frame_h) = if (45.0..135.0).contains(&degrees) {
        (height_pt, width_pt)
    } else {
        (width_pt, height_pt)
    };
    let (sin, cos) = corners.rotation_deg.to_radians().sin_cos();
    let reach_x: f64 = frame_w * cos.abs() + frame_h * sin.abs();
    let reach_y: f64 = frame_w * sin.abs() + frame_h * cos.abs();
    let right_pt: f64 = left_pt + (width_pt + reach_x) / 2.0;
    let bottom_pt: f64 = top_pt + (height_pt + reach_y) / 2.0;
    (
        track_holding(right_pt, MAX_COLUMN, |col| ctx.column_width_pt(col)),
        track_holding(bottom_pt, MAX_ROW, |row| {
            ctx.printed_row_track_pt(sheet, row, false)
        }),
    )
}

/// Widen `ctx`'s columns and `row_end` to reach every drawing. The caller
/// only asks for a sheet with no print area: a print area bounds what
/// prints, drawings included.
///
/// A one-cell anchor is measured against the columns it crosses, and
/// columns past the range are priced at the default width until the range
/// takes them in, so the range is widened until it stops growing.
pub(super) fn extend_printed_range_to_drawings(
    ctx: &mut SheetContext,
    row_end: &mut u32,
    sheet: &umya_spreadsheet::Worksheet,
    anchors: &[AnchorCorners],
) {
    if anchors.is_empty() {
        return;
    }
    // Each pass can only widen the range, by at most every column a
    // drawing names, so a handful settles it.
    for _ in 0..8 {
        let (col_end, last_row) = anchors
            .iter()
            .map(|corners| anchor_extent(corners, sheet, ctx))
            .fold((0, 0), |(col, row), (c, r)| (col.max(c), row.max(r)));
        *row_end = (*row_end).max(last_row);
        if col_end <= ctx.col_end {
            return;
        }
        ctx.extend_columns_to(sheet, col_end);
    }
}

/// The printed height of each row (1-based rows, from row 1) down to the
/// last row a drawing reaches, for paging a sheet that holds only drawings
/// down its rows.
pub(super) fn drawing_row_tracks_pt(
    ctx: &SheetContext,
    sheet: &umya_spreadsheet::Worksheet,
    anchors: &[AnchorCorners],
) -> Vec<f64> {
    let last_row: u32 = anchors
        .iter()
        .map(|corners| anchor_extent(corners, sheet, ctx).1)
        .max()
        .unwrap_or(0);
    (1..=last_row)
        .map(|row| ctx.printed_row_track_pt(sheet, row, false))
        .collect()
}

/// The printed width of each column from column 1 to the last column a
/// drawing reaches, for paging a drawing-only sheet across them: Excel ends
/// a page-column at the last column that fits, as it does on a sheet of
/// cells.
pub(super) fn drawing_column_tracks_pt(
    ctx: &SheetContext,
    sheet: &umya_spreadsheet::Worksheet,
    anchors: &[AnchorCorners],
) -> Vec<f64> {
    let last_col: u32 = anchors
        .iter()
        .map(|corners| anchor_extent(corners, sheet, ctx).0)
        .max()
        .unwrap_or(0);
    (1..=last_col).map(|col| ctx.column_width_pt(col)).collect()
}
