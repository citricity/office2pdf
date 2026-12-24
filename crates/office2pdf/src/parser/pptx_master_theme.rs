//! The theme of each slide's own master.
//!
//! A deck holds one theme per slide master. The presentation's own points at
//! the first; a slide on another master takes its colours, fonts, styles and
//! table styles from that master's.

use std::collections::HashMap;
use std::io::{Read, Seek};

use zip::ZipArchive;

use super::package::{
    load_table_styles, parse_rels_xml, read_zip_entry, rels_path_for, resolve_layout_master_paths,
    resolve_relative_path,
};
use super::table_styles::TableStyleMap;
use super::theme::{ThemeData, parse_theme_xml};

type Themed = (ThemeData, TableStyleMap);

/// The themes of the masters met so far, by the master's path. A master
/// whose theme is the presentation's, or cannot be read, holds none.
pub(super) struct MasterThemes {
    presentation_theme: Option<String>,
    by_master: HashMap<String, Option<Themed>>,
}

impl MasterThemes {
    /// `rel_map` holds the presentation part's relationships.
    pub(super) fn new(rel_map: &HashMap<String, String>) -> Self {
        MasterThemes {
            presentation_theme: rel_map
                .values()
                .find(|target| target.contains("theme"))
                .map(|target| resolve_relative_path("ppt", target)),
            by_master: HashMap::new(),
        }
    }

    /// The theme and table styles of the slide at `slide_path`, where they
    /// are not the presentation's.
    pub(super) fn of_slide<R: Read + Seek>(
        &mut self,
        slide_path: &str,
        archive: &mut ZipArchive<R>,
    ) -> Option<&Themed> {
        let (_, master_path) = resolve_layout_master_paths(slide_path, archive);
        let master_path: String = master_path?;
        let presentation_theme: Option<&String> = self.presentation_theme.as_ref();
        self.by_master
            .entry(master_path)
            .or_insert_with_key(|path| load(path, presentation_theme, archive))
            .as_ref()
    }
}

fn load<R: Read + Seek>(
    master_path: &str,
    presentation_theme: Option<&String>,
    archive: &mut ZipArchive<R>,
) -> Option<Themed> {
    let rels: String = read_zip_entry(archive, &rels_path_for(master_path)).ok()?;
    let directory: &str = master_path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let theme_path: String = parse_rels_xml(&rels)
        .values()
        .find(|target| target.contains("theme/"))
        .map(|target| resolve_relative_path(directory, target))?;
    if Some(&theme_path) == presentation_theme {
        return None;
    }
    let mut theme: ThemeData = parse_theme_xml(&read_zip_entry(archive, &theme_path).ok()?);
    theme.part = theme_path;
    let color_map = read_zip_entry(archive, master_path).map_or_else(
        |_| super::default_color_map(),
        |xml| super::parse_master_color_map(&xml),
    );
    let table_styles: TableStyleMap = load_table_styles(archive, &theme, &color_map);
    Some((theme, table_styles))
}
