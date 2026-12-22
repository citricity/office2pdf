use super::*;
use crate::config::ConvertOptions;
use crate::ir::{Block, Page};
use crate::parser::Parser;

/// A one-sheet workbook whose parts are stored uncompressed, so a test can
/// find and change a stored checksum.
fn stored_workbook() -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut write = |path: &str, body: &str| {
        zip.start_file(path, options).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    };
    write(
        "[Content_Types].xml",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#,
    );
    write(
        "_rels/.rels",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#,
    );
    write(
        "xl/workbook.xml",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#,
    );
    write(
        "xl/_rels/workbook.xml.rels",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#,
    );
    write(
        "xl/worksheets/sheet1.xml",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Checksum survivor</t></is></c></row></sheetData>
</worksheet>"#,
    );
    zip.finish().unwrap().into_inner()
}

/// `data` with the stored CRC-32 of `name` changed in its local header and
/// its central directory entry alike.
fn with_wrong_checksum(mut data: Vec<u8>, name: &str) -> Vec<u8> {
    let name: &[u8] = name.as_bytes();
    let headers: [(&[u8], usize, usize); 2] = [
        // Local file header: CRC at 14, name at 30.
        (b"PK\x03\x04", 14, 30),
        // Central directory header: CRC at 16, name at 46.
        (b"PK\x01\x02", 16, 46),
    ];
    for (signature, crc_at, name_at) in headers {
        let start: usize = (0..data.len() - name_at - name.len())
            .find(|&at| data[at..].starts_with(signature) && data[at + name_at..].starts_with(name))
            .expect("the entry's header");
        data[start + crc_at] ^= 0xFF;
    }
    data
}

fn first_cell_text(data: &[u8]) -> String {
    let (doc, _) = super::super::XlsxParser
        .parse(data, &ConvertOptions::default())
        .unwrap();
    let Page::Sheet(page) = &doc.pages[0] else {
        panic!("a sheet page");
    };
    page.table.rows[0].cells[0]
        .content
        .iter()
        .filter_map(|block| match block {
            Block::Paragraph(paragraph) => Some(
                paragraph
                    .runs
                    .iter()
                    .map(|run| run.text.as_str())
                    .collect::<String>(),
            ),
            _ => None,
        })
        .collect()
}

#[test]
fn a_package_with_right_checksums_is_left_alone() {
    assert!(with_valid_checksums(&stored_workbook()).is_none());
}

#[test]
fn a_part_with_a_wrong_checksum_is_stored_again_with_its_own_bytes() {
    let broken: Vec<u8> = with_wrong_checksum(stored_workbook(), "xl/worksheets/sheet1.xml");
    let mut archive = ZipArchive::new(Cursor::new(broken.as_slice())).unwrap();
    let index: usize = archive.index_for_name("xl/worksheets/sheet1.xml").unwrap();
    assert!(
        fails_its_checksum(&mut archive, index, MAX_REPAIRED_PART_BYTES),
        "the checksum is wrong"
    );

    let repaired: Vec<u8> = with_valid_checksums(&broken).expect("a rewritten package");
    let mut archive = ZipArchive::new(Cursor::new(repaired.as_slice())).unwrap();
    let mut text = String::new();
    archive
        .by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert!(text.contains("Checksum survivor"));
}

#[test]
fn a_worksheet_with_a_wrong_checksum_still_prints() {
    let broken: Vec<u8> = with_wrong_checksum(stored_workbook(), "xl/worksheets/sheet1.xml");

    assert_eq!(first_cell_text(&broken), "Checksum survivor");
}

#[test]
fn a_damaged_part_that_is_not_well_formed_xml_is_not_repaired() {
    // A damaged entry whose data is broken too (fuzzed files) is left for
    // the reader to refuse, as before.
    let workbook: Vec<u8> = stored_workbook();
    let sheet: &[u8] = b"<sheetData><row r=\"1\">";
    let at: usize = workbook
        .windows(sheet.len())
        .position(|window| window == sheet)
        .expect("the sheet's data");
    let mut damaged: Vec<u8> = workbook;
    // `<row ` becomes `<roX `, so `</row>` no longer closes it.
    damaged[at + sheet.len() - 8] = b'X';
    let broken: Vec<u8> = with_wrong_checksum(damaged, "xl/worksheets/sheet1.xml");

    assert!(with_valid_checksums(&broken).is_none());
}

/// `data` with one more stored entry, `name` holding `bytes`.
fn with_extra_entry(data: &[u8], name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut archive = ZipArchive::new(Cursor::new(data)).unwrap();
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        zip.raw_copy_file(archive.by_index_raw(index).unwrap())
            .unwrap();
    }
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file(name, options).unwrap();
    zip.write_all(bytes).unwrap();
    zip.finish().unwrap().into_inner()
}

/// Only XML and relationship parts are checked: a binary part (a picture)
/// is neither decompressed for the check nor a reason to give up on
/// repairing a damaged worksheet beside it.
#[test]
fn only_xml_parts_are_checked_and_repaired() {
    let workbook: Vec<u8> = with_extra_entry(&stored_workbook(), "xl/media/image1.bin", &[7; 64]);
    let broken: Vec<u8> = with_wrong_checksum(workbook, "xl/media/image1.bin");
    let broken: Vec<u8> = with_wrong_checksum(broken, "xl/worksheets/sheet1.xml");

    let repaired: Vec<u8> = with_valid_checksums(&broken).expect("a rewritten package");
    let mut archive = ZipArchive::new(Cursor::new(repaired.as_slice())).unwrap();
    let mut text = String::new();
    archive
        .by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert!(text.contains("Checksum survivor"));
}

/// A damaged part is read into memory to be stored again, so a part past
/// the size limit is not repaired (the package fails as before).
#[test]
fn a_damaged_part_past_the_size_limit_is_not_repaired() {
    let broken: Vec<u8> = with_wrong_checksum(stored_workbook(), "xl/worksheets/sheet1.xml");
    assert!(with_valid_checksums_within(&broken, 1 << 20).is_some());
    assert!(with_valid_checksums_within(&broken, 64).is_none());
}
