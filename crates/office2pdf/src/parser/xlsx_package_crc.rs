//! Package parts whose stored CRC-32 does not match their data.
//!
//! Excel opens and prints a workbook whose ZIP entries carry a wrong CRC-32
//! as long as their data inflates and parses: a worksheet stored with a
//! mismatched checksum prints like any other. The ZIP reader refuses such an
//! entry at its end, so the workbook reader dropped the whole sheet and every
//! raw-package pass skipped the part. Only well-formed XML parts are
//! repaired: a package whose damaged entry is binary or whose XML is broken
//! is left as it was, so it fails as before.

use std::io::{Cursor, Read, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipReadOptions, ZipWriter};

/// Whether reading `index` to its end fails on the entry's checksum alone.
fn fails_its_checksum(archive: &mut ZipArchive<Cursor<&[u8]>>, index: usize) -> bool {
    let Ok(mut file) = archive.by_index(index) else {
        return false;
    };
    match std::io::copy(&mut file, &mut std::io::sink()) {
        Ok(_) => false,
        Err(error) => error.to_string().contains("checksum"),
    }
}

/// Whether `bytes`, the data of the part `name`, is well-formed XML.
fn is_well_formed_xml(name: &str, bytes: &[u8]) -> bool {
    if !(name.ends_with(".xml") || name.ends_with(".rels")) {
        return false;
    }
    let mut reader = quick_xml::Reader::from_reader(bytes);
    let mut buffer: Vec<u8> = Vec::new();
    let mut depth: usize = 0;
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(quick_xml::events::Event::Start(_)) => depth += 1,
            Ok(quick_xml::events::Event::End(_)) => depth = depth.saturating_sub(1),
            Ok(quick_xml::events::Event::Eof) => return depth == 0,
            Ok(_) => {}
            Err(_) => return false,
        }
        buffer.clear();
    }
}

/// `data` rewritten with every entry whose CRC-32 is wrong stored again with
/// its own bytes and a fresh checksum, the rest copied as they are. `None`
/// when no entry is wrong, when a wrong entry is not well-formed XML, or
/// when the package cannot be rewritten.
pub(crate) fn with_valid_checksums(data: &[u8]) -> Option<Vec<u8>> {
    let mut archive: ZipArchive<Cursor<&[u8]>> = ZipArchive::new(Cursor::new(data)).ok()?;
    let wrong: Vec<usize> = (0..archive.len())
        .filter(|index| fails_its_checksum(&mut archive, *index))
        .collect();
    if wrong.is_empty() {
        return None;
    }
    let mut writer: ZipWriter<Cursor<Vec<u8>>> =
        ZipWriter::new(Cursor::new(Vec::with_capacity(data.len())));
    for index in 0..archive.len() {
        if !wrong.contains(&index) {
            writer
                .raw_copy_file(archive.by_index_raw(index).ok()?)
                .ok()?;
            continue;
        }
        let mut file = archive
            .by_index_with_options(index, ZipReadOptions::new().ignore_crc32(true))
            .ok()?;
        let name: String = file.name().ok()?.to_string();
        let mut bytes: Vec<u8> = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        drop(file);
        if !is_well_formed_xml(&name, &bytes) {
            return None;
        }
        writer
            .start_file(
                name,
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
            )
            .ok()?;
        writer.write_all(&bytes).ok()?;
    }
    Some(writer.finish().ok()?.into_inner())
}

#[cfg(test)]
#[path = "xlsx_package_crc_tests.rs"]
mod tests;
