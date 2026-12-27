pub(crate) mod chart_comments;
#[cfg(feature = "pdf-ops")]
mod chart_comments_pdf;
mod clipped_text;
mod cmyk_pictures;
mod cmyk_profile;
mod effects;
mod excel_fill_paint;
pub(crate) mod excel_glyph_pacing;
mod excel_paper_map;
pub mod font_context;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod font_index;
pub mod font_kern;
pub mod font_subst;
mod frame_raster;
pub(crate) mod gdi_heights;
pub mod pdf;
mod picture_metadata;
pub(crate) mod plain_text;
mod powerpoint_line_paint;
mod relief;
#[cfg(not(target_arch = "wasm32"))]
mod shadow_raster;
mod sheet_blank_pages;
pub(crate) mod sheet_stand_in_advances;
pub(crate) mod svg_guard;

pub(crate) use cmyk_pictures::{cmyk_as_png, load_picture};
mod symbol_text;
pub mod typst_gen;
mod warp_outline;
#[cfg(test)]
pub(crate) use warp_outline::is_known_warp;
mod warped_text;
mod windows_sparkline;
mod word_justified_gap_phases;
