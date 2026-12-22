//! A saved index of what each font file declares, kept between runs.
//!
//! Listing the installed fonts is quick. Reading every face's family, style
//! and character coverage is not: on a host with many fonts it took most of a
//! small conversion. The index keeps that per-face answer beside the size and
//! modified time of the file it came from, so a run reads only the fonts that
//! are new or changed. The fonts are still listed on every run, so one
//! installed a moment ago is found, and a file that is gone is simply never
//! asked about.
//!
//! The index is an optimization only: missing, damaged, out of date or
//! unwritable, it leaves a conversion to read the fonts as it did before.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use typst::text::FontInfo;

/// First line of an index file: its name, the format number and the crate
/// version. A release may read a face differently, so each one rebuilds the
/// index. Raise the format number with any change between releases that does
/// the same, such as a Typst upgrade.
const HEADER: &str = concat!("office2pdf-font-index\t1\t", env!("CARGO_PKG_VERSION"));

/// How long a font file must have been unchanged before its faces are kept.
///
/// Modified times are compared in whole seconds (an image layer may drop the
/// fractions), so a file rewritten in the second it was read would look
/// unchanged. This also keeps out fonts a document embeds, which are written
/// to a temporary directory moments before they are read.
const SETTLED_FILE_AGE: Duration = Duration::from_secs(2);

/// A font file's size and modified time, as the index compares them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct FileStamp {
    size: u64,
    modified_secs: u64,
}

impl FileStamp {
    /// The stamp of the file at `path`, or `None` when it cannot be read or
    /// the file changed too recently to trust ([`SETTLED_FILE_AGE`]).
    pub(crate) fn of(path: &Path) -> Option<Self> {
        let metadata = std::fs::metadata(path).ok()?;
        let modified: SystemTime = metadata.modified().ok()?;
        if modified.elapsed().ok()? < SETTLED_FILE_AGE {
            return None;
        }
        Some(Self {
            size: metadata.len(),
            modified_secs: modified.duration_since(UNIX_EPOCH).ok()?.as_secs(),
        })
    }
}

/// A font file whose bytes could not be read just now.
#[derive(Debug)]
pub(crate) struct Unreadable;

/// What the index holds for one font file.
struct IndexedFile {
    stamp: FileStamp,
    /// Each face read so far, by its index in the file; `None` for a face
    /// Typst cannot use, so it is not read again either.
    faces: Vec<(u32, Option<FontInfo>)>,
}

/// The saved faces of every font file seen so far.
pub(crate) struct FontIndex {
    location: PathBuf,
    files: HashMap<PathBuf, IndexedFile>,
    changed: bool,
    /// Faces read from their font files because the index did not have them.
    #[cfg(test)]
    pub(crate) faces_read: usize,
}

impl FontIndex {
    /// The index saved at `location`, empty when there is none to trust.
    ///
    /// A font file that is gone is dropped here, and the index counts as
    /// changed, so a run that only finds fonts removed still saves without
    /// them. A scan asks only about the fonts it lists, so nothing else
    /// would notice.
    pub(crate) fn load(location: &Path) -> Self {
        let mut files: HashMap<PathBuf, IndexedFile> = std::fs::read_to_string(location)
            .ok()
            .and_then(|text| parse(&text))
            .unwrap_or_default();
        let saved: usize = files.len();
        files.retain(|path, _| path.exists());
        tracing::debug!(
            file_count = files.len(),
            removed_count = saved - files.len(),
            "loaded the saved font index"
        );
        Self {
            location: location.to_path_buf(),
            changed: files.len() != saved,
            files,
            #[cfg(test)]
            faces_read: 0,
        }
    }

    /// What face `index` of the font file at `path` declares: the saved
    /// answer when the file still has `stamp`, otherwise whatever `read`
    /// finds, which is then kept for the next run.
    ///
    /// `read` answers `Err` when the file could not be read at all. That may
    /// pass (too many open files, say), so it is never kept: only a face that
    /// was read and found unusable is remembered as such.
    pub(crate) fn face_info(
        &mut self,
        path: &Path,
        index: u32,
        stamp: Option<FileStamp>,
        read: impl FnOnce() -> Result<Option<FontInfo>, Unreadable>,
    ) -> Option<FontInfo> {
        let stamp: Option<FileStamp> = stamp.filter(|_| is_storable(path));
        if let Some(stamp) = stamp
            && let Some(file) = self.files.get(path)
            && file.stamp == stamp
            && let Some((_, info)) = file.faces.iter().find(|(face, _)| *face == index)
        {
            return info.clone();
        }

        #[cfg(test)]
        {
            self.faces_read += 1;
        }
        let info: Option<FontInfo> = read().ok()?;
        let Some(stamp) = stamp else {
            return info;
        };
        let file = self
            .files
            .entry(path.to_path_buf())
            .and_modify(|file| {
                if file.stamp != stamp {
                    file.stamp = stamp;
                    file.faces.clear();
                }
            })
            .or_insert_with(|| IndexedFile {
                stamp,
                faces: Vec::new(),
            });
        file.faces.push((index, info.clone()));
        self.changed = true;
        info
    }

    /// Write the index back if this run read any face or found a font file
    /// gone. A failure is logged and otherwise ignored.
    pub(crate) fn save_if_changed(&mut self) {
        if !self.changed {
            return;
        }
        self.changed = false;
        if let Err(error) = self.save() {
            tracing::debug!(%error, "could not save the font index");
        }
    }

    /// Write to a file of this process's own, then rename it into place, so
    /// another run never reads a half-written index.
    fn save(&self) -> std::io::Result<()> {
        let mut text = String::from(HEADER);
        text.push('\n');
        for (path, file) in &self.files {
            let Some(path) = path.to_str() else { continue };
            for (index, info) in &file.faces {
                let info: String = match info {
                    Some(info) => serde_json::to_string(info).map_err(std::io::Error::other)?,
                    None => "-".to_string(),
                };
                text.push_str(&format!(
                    "{path}\t{}\t{}\t{index}\t{info}\n",
                    file.stamp.size, file.stamp.modified_secs
                ));
            }
        }

        if let Some(parent) = self.location.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // The process id keeps runs apart and the counter keeps this run's
        // own saves apart.
        static SAVES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let save: usize = SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut temporary = self.location.clone().into_os_string();
        temporary.push(format!(".{}-{save}.tmp", std::process::id()));
        let temporary = PathBuf::from(temporary);
        let written: std::io::Result<()> = std::fs::File::create(&temporary)
            .and_then(|mut file| file.write_all(text.as_bytes()))
            // `rename` replaces an existing index on every platform. On
            // Windows it can fail while another run has the index open; that
            // run's save or the next one's then stands.
            .and_then(|()| std::fs::rename(&temporary, &self.location));
        if written.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        written
    }
}

/// Whether `path` can be written as one field of an index line.
fn is_storable(path: &Path) -> bool {
    path.to_str()
        .is_some_and(|path| !path.contains(['\t', '\n', '\r']))
}

/// The files an index file's text holds, or `None` when any of it is not what
/// this version writes: a damaged index is rebuilt, never half used.
fn parse(text: &str) -> Option<HashMap<PathBuf, IndexedFile>> {
    let mut lines = text.lines();
    if lines.next()? != HEADER {
        return None;
    }
    let mut files: HashMap<PathBuf, IndexedFile> = HashMap::new();
    for line in lines {
        let mut fields = line.splitn(5, '\t');
        let path = PathBuf::from(fields.next()?);
        let stamp = FileStamp {
            size: fields.next()?.parse().ok()?,
            modified_secs: fields.next()?.parse().ok()?,
        };
        let index: u32 = fields.next()?.parse().ok()?;
        let info: Option<FontInfo> = match fields.next()? {
            "-" => None,
            json => Some(serde_json::from_str(json).ok()?),
        };
        let file = files.entry(path).or_insert_with(|| IndexedFile {
            stamp,
            faces: Vec::new(),
        });
        if file.stamp != stamp {
            return None;
        }
        file.faces.push((index, info));
    }
    Some(files)
}

/// One face a scan found.
pub(crate) struct FoundFace {
    pub(crate) path: PathBuf,
    pub(crate) index: u32,
    pub(crate) info: FontInfo,
}

/// The faces of the fonts `load` lists, in the order it lists them, reading
/// from their files only those `index` does not already hold.
///
/// This is typst-kit 0.15's own scan (`typst_kit::fonts::scan` and `system`)
/// with the index consulted before a face is read; without an index it gives
/// exactly what typst-kit gives.
pub(crate) fn scan(
    mut index: Option<&mut FontIndex>,
    load: impl FnOnce(&mut fontdb::Database),
) -> Vec<FoundFace> {
    let mut database = fontdb::Database::new();
    load(&mut database);
    let mut stamps: HashMap<&Path, Option<FileStamp>> = HashMap::new();
    let faces: Vec<FoundFace> = database
        .faces()
        .filter_map(|face| {
            let path: &Path = match &face.source {
                fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) => path,
                // Only files are ever loaded into this database.
                fontdb::Source::Binary(_) => return None,
            };
            let read = || {
                database
                    .with_face_data(face.id, FontInfo::new)
                    .ok_or(Unreadable)
            };
            let info: FontInfo = match index.as_deref_mut() {
                Some(index) => {
                    let stamp: Option<FileStamp> =
                        *stamps.entry(path).or_insert_with(|| FileStamp::of(path));
                    index.face_info(path, face.index, stamp, read)
                }
                None => read().ok().flatten(),
            }?;
            Some(FoundFace {
                path: path.to_path_buf(),
                index: face.index,
                info,
            })
        })
        .collect();
    if let Some(index) = index {
        index.save_if_changed();
    }
    faces
}

/// List the system's fonts as typst-kit 0.15's `fonts::system` does.
pub(crate) fn load_system_fonts(database: &mut fontdb::Database) {
    database.load_system_fonts();
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    load_adobe_fonts(database);
}

/// The fonts Adobe's apps sync to this machine, which typst-kit also lists
/// (its `load_adobe_fonts`).
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn load_adobe_fonts(database: &mut fontdb::Database) {
    let Some(data) = dirs::data_dir() else { return };
    let base: PathBuf = data.join("Adobe");
    let prefix: &str = if cfg!(target_os = "macos") { "." } else { "" };
    let subdirs: [String; 2] = [
        format!("CoreSync/plugins/livetype/{prefix}r"),
        format!("{prefix}User Owned Fonts"),
    ];
    for subdir in subdirs {
        let Ok(entries) = std::fs::read_dir(base.join(subdir)) else {
            return;
        };
        for entry in entries.flatten() {
            // Adobe fonts are stored as files (directories are skipped).
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_file() {
                database.load_font_file(entry.path()).ok();
            }
        }
    }
}

/// Where the command-line tool keeps the index unless told otherwise: the
/// user's cache directory, or `None` when the environment names no home.
pub(crate) fn default_location() -> Option<PathBuf> {
    let file: &str = "office2pdf/font-index.tsv";
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    if cfg!(target_os = "windows") {
        return set("LOCALAPPDATA").map(|base| PathBuf::from(base).join(file));
    }
    if cfg!(target_os = "macos") {
        return set("HOME").map(|home| PathBuf::from(home).join("Library/Caches").join(file));
    }
    if let Some(cache) = set("XDG_CACHE_HOME") {
        return Some(PathBuf::from(cache).join(file));
    }
    set("HOME").map(|home| PathBuf::from(home).join(".cache").join(file))
}

#[cfg(test)]
#[path = "font_index_tests.rs"]
mod tests;
