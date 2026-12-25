use super::*;

/// `QUARTILE.EXC` and `QUARTILE.INC` of 1..=9 and of 1..=10, as Excel
/// computes them.
#[test]
fn quartiles_follow_excels_exclusive_and_inclusive_rules() {
    let nine: Vec<f64> = (1..=9).map(f64::from).collect();
    assert_eq!(quantile(&nine, 0.25, true), 2.5);
    assert_eq!(quantile(&nine, 0.75, true), 7.5);
    assert_eq!(quantile(&nine, 0.25, false), 3.0);
    assert_eq!(quantile(&nine, 0.75, false), 7.0);
    let ten: Vec<f64> = (1..=10).map(f64::from).collect();
    assert_eq!(quantile(&ten, 0.25, true), 2.75);
    assert_eq!(quantile(&ten, 0.5, true), 5.5);
    assert_eq!(quantile(&ten, 0.25, false), 3.25);
}

/// A point beyond 1.5 interquartile ranges is an outlier, and the whisker
/// stops at the farthest point inside that reach.
#[test]
fn box_stats_split_off_outliers() {
    let stats = box_stats(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 40.0], true).unwrap();
    assert_eq!(stats.median, 4.5);
    assert_eq!(stats.outliers, [40.0]);
    assert_eq!(stats.high, 7.0);
    assert_eq!(stats.low, 1.0);
    assert_eq!(stats.mean, 68.0 / 8.0);
}

/// Bing's point compression, as Excel caches region outlines.
#[test]
fn pca_rings_decode_to_longitude_latitude_points() {
    let rings =
        decode_pca_rings("1,gy4y10m6Bg25v30m6Bgy4y10m6B-x4y10m6B,g25x857rQg-r4x__iE-o68u__iE");
    assert_eq!(rings.len(), 2);
    let rounded: Vec<(i64, i64)> = rings[0]
        .iter()
        .map(|(lon, lat)| (lon.round() as i64, lat.round() as i64))
        .collect();
    assert_eq!(rounded, [(10, 0), (10, 10), (20, 10), (20, 0)]);
    assert_eq!(rings[1].len(), 3);
}

/// Excel's geo cache is base64 of raw DEFLATE; a fixed-Huffman stream, a
/// dynamic one and a stored block all inflate.
#[test]
fn geo_cache_binary_inflates() {
    use std::io::{Read, Write};
    let text: String =
        "<cx:clear>".to_string() + &"<cx:geoData entityId=\"1\"/>".repeat(200) + "</cx:clear>";
    let mut zipped = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(&mut zipped));
        writer
            .start_file(
                "a",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
        writer.write_all(text.as_bytes()).unwrap();
        writer.finish().unwrap();
    }
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&zipped)).unwrap();
    let mut raw = Vec::new();
    archive
        .by_index_raw(0)
        .unwrap()
        .read_to_end(&mut raw)
        .unwrap();
    assert_eq!(inflate(&raw).unwrap(), text.as_bytes());

    // A stored block: BFINAL, LEN, NLEN, then the bytes themselves.
    let mut stored = vec![0x01, 0x03, 0x00, 0xfc, 0xff];
    stored.extend_from_slice(b"abc");
    assert_eq!(inflate(&stored).unwrap(), b"abc");
    assert_eq!(decode_base64("YWJj\n").unwrap(), b"abc");
}

/// A raw DEFLATE stream that ends after a sync flush, with no final block:
/// zlib inflates what it holds, and so does this (issue #2658).
#[test]
fn a_stream_ending_on_a_sync_flush_inflates() {
    // One non-final stored block holding "abc", then the empty stored block
    // of a sync flush, also non-final.
    let stream: [u8; 13] = [
        0x00, 0x03, 0x00, 0xfc, 0xff, b'a', b'b', b'c', 0x00, 0x00, 0x00, 0xff, 0xff,
    ];
    assert_eq!(inflate(&stream).as_deref(), Some(&b"abc"[..]));
    // A stream cut inside a block is still malformed.
    assert_eq!(inflate(&stream[..6]), None);
}

/// A cached `cx:lvl`'s `ptCount` and point `idx` come from the file: they
/// are capped by the number of points it holds, as the classic chart cache is,
/// and a point past that is dropped rather than sizing the vectors.
#[test]
fn cached_levels_cap_point_count_and_index_by_the_points_held() {
    let book = umya_spreadsheet::new_file();
    let xml = r#"<cx:strDim xmlns:cx="x" type="cat"><cx:lvl ptCount="2000000"><cx:pt idx="0">a</cx:pt><cx:pt idx="5000000">far</cx:pt></cx:lvl></cx:strDim>"#;
    let dim = parse_tree(xml).unwrap();
    let dim = dim.child("strDim").unwrap_or(&dim);
    let points = read_dimension(dim, &book).points;
    assert_eq!(points.len(), 20_000);
    assert!(points[0].is_some());
    let levels = category_levels(dim, &book);
    assert_eq!(levels.len(), 1);
    assert_eq!(levels[0].len(), 20_000);
    assert_eq!(levels[0][0], "a");
}
