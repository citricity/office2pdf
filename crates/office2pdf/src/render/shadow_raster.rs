//! Draws blurred shadows to bitmaps before the PDF is written.
//!
//! Codegen hands a blurred shadow over as an SVG with a Gaussian filter. The
//! PDF writer cannot keep a filter as vectors, so it draws each one to a
//! bitmap while it writes the pages, one after another on a single thread: on
//! decks with many shadows that was most of the conversion. Drawing them here
//! first, several at a time, leaves the writer to place finished images.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

use resvg::{tiny_skia, usvg};
use typst::foundations::Bytes;

use super::typst_gen::BLURRED_SHADOW_EXTENSION;

/// Bitmap samples per point, the density the PDF writer draws SVG filters at
/// (krilla-svg's `filter_scale`), so a shadow's ramp is as fine as before.
///
/// The writer also multiplies by the scale the image is placed at, which is
/// not known here. A shadow inside a scaled or rotated container therefore
/// keeps four samples per point of its own, unscaled size.
const SAMPLES_PER_POINT: f32 = 4.0;

/// The longest side of a drawn shadow in samples; a larger shadow is drawn
/// coarser, as the PDF writer does.
const MAX_SIDE_SAMPLES: f32 = 5000.0;

/// Working memory one sample needs while its shadow is drawn: the bitmap, the
/// filter's copies of it and the straight-alpha copy that is encoded, at four
/// bytes each.
const WORKING_BYTES_PER_SAMPLE: u64 = 16;

/// The working memory shadows drawn at the same time may take between them.
/// A shadow needing more than this by itself is drawn alone.
const WORKING_MEMORY_BUDGET: u64 = 192 * 1024 * 1024;

/// The most shadows drawn at once.
const MAX_WORKERS: usize = 8;

/// Shares [`WORKING_MEMORY_BUDGET`] between the workers.
struct MemoryBudget {
    limit: u64,
    in_use: Mutex<u64>,
    released: Condvar,
}

impl MemoryBudget {
    fn new(limit: u64) -> Self {
        Self {
            limit,
            in_use: Mutex::new(0),
            released: Condvar::new(),
        }
    }

    /// Wait until `bytes` fit beside what other workers hold, then hold them
    /// until the guard is dropped. A request over the whole limit is granted
    /// once nothing else is held, so it runs alone and never waits for ever.
    fn hold(&self, bytes: u64) -> HeldMemory<'_> {
        let mut in_use = self
            .in_use
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while *in_use > 0 && *in_use + bytes > self.limit {
            in_use = self
                .released
                .wait(in_use)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        *in_use += bytes;
        HeldMemory {
            budget: self,
            bytes,
        }
    }
}

/// Part of a [`MemoryBudget`], given back when dropped.
struct HeldMemory<'a> {
    budget: &'a MemoryBudget,
    bytes: u64,
}

impl Drop for HeldMemory<'_> {
    fn drop(&mut self) {
        *self
            .budget
            .in_use
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) -= self.bytes;
        self.budget.released.notify_all();
    }
}

/// Whether `path` names a blurred shadow asset.
fn is_blurred_shadow(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|extension| extension == BLURRED_SHADOW_EXTENSION)
}

/// Replace every blurred shadow SVG in `images` with its drawn PNG.
///
/// A shadow that cannot be drawn keeps its SVG, which the PDF writer then
/// draws as it did before.
pub(super) fn draw_blurred_shadows(images: &mut HashMap<String, Bytes>) {
    let pending: Vec<(&String, &Bytes)> = images
        .iter()
        .filter(|(path, _)| is_blurred_shadow(path))
        .collect();
    if pending.is_empty() {
        return;
    }
    let start = std::time::Instant::now();
    let sources: Vec<&[u8]> = pending.iter().map(|(_, data)| data.as_slice()).collect();
    let drawn: Vec<(String, Vec<u8>)> = draw_all(&sources)
        .into_iter()
        .zip(&pending)
        .filter_map(|(png, (path, _))| Some(((*path).clone(), png?)))
        .collect();
    tracing::debug!(
        shadow_count = pending.len(),
        drawn_count = drawn.len(),
        elapsed_ms = start.elapsed().as_millis() as u64,
        "drew blurred shadows ahead of the PDF writer"
    );
    for (path, png) in drawn {
        images.insert(path, Bytes::new(png));
    }
}

/// Draw each SVG to a PNG, several at a time, in the order given.
fn draw_all(sources: &[&[u8]]) -> Vec<Option<Vec<u8>>> {
    let workers: usize = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .min(MAX_WORKERS)
        .min(sources.len());
    let budget = MemoryBudget::new(WORKING_MEMORY_BUDGET);
    if workers <= 1 {
        return sources.iter().map(|svg| draw(svg, &budget)).collect();
    }

    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Vec<u8>>>> = Mutex::new(vec![None; sources.len()]);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index: usize = next.fetch_add(1, Ordering::Relaxed);
                    let Some(svg) = sources.get(index) else {
                        break;
                    };
                    let png: Option<Vec<u8>> = draw(svg, &budget);
                    results
                        .lock()
                        .expect("a shadow worker should not panic holding the results")[index] =
                        png;
                }
            });
        }
    });
    results
        .into_inner()
        .expect("a shadow worker should not panic holding the results")
}

/// Draw one shadow SVG to a PNG at [`SAMPLES_PER_POINT`].
fn draw(svg: &[u8], budget: &MemoryBudget) -> Option<Vec<u8>> {
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).ok()?;
    let size = tree.size();
    let scale: f32 = SAMPLES_PER_POINT
        .min(MAX_SIDE_SAMPLES / size.width())
        .min(MAX_SIDE_SAMPLES / size.height());
    let width: u32 = (size.width() * scale).round() as u32;
    let height: u32 = (size.height() * scale).round() as u32;
    let _working_memory: HeldMemory<'_> =
        budget.hold(u64::from(width) * u64::from(height) * WORKING_BYTES_PER_SAMPLE);

    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let straight: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    drop(pixmap);

    let mut png_bytes: Vec<u8> = Vec::new();
    let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    // The PDF writer decodes this again and compresses the samples itself.
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&straight).ok()?;
    writer.finish().ok()?;
    Some(png_bytes)
}

#[cfg(test)]
#[path = "shadow_raster_tests.rs"]
mod tests;
