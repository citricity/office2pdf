//! What a picture file says about itself that Office does not heed.
//!
//! PowerPoint, Word and Excel print a picture's stored colours whatever
//! profile comes with them, and lay out its stored rows: they turn a photo as
//! the document says (a `rot` they write when it is inserted), not as its EXIF
//! orientation does. Typst heeds both, so both are taken out.

/// `data` without its EXIF block and its colour profile, or `None` when it has
/// neither.
pub(crate) fn without_profile_and_orientation(data: &[u8]) -> Option<Vec<u8>> {
    if data.starts_with(&[0xFF, 0xD8]) {
        strip_jpeg(data)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        strip_png(data)
    } else {
        None
    }
}

fn strip_jpeg(data: &[u8]) -> Option<Vec<u8>> {
    const START_OF_SCAN: u8 = 0xDA;
    let mut kept: Vec<u8> = Vec::new();
    let mut copied = 0usize;
    let mut offset = 2usize;
    // The segments ahead of the first scan.
    while let Some(&[0xFF, marker]) = data.get(offset..offset + 2) {
        if marker == 0xFF {
            offset += 1;
            continue;
        }
        if marker == START_OF_SCAN {
            break;
        }
        // Markers that stand alone.
        if matches!(marker, 0x01 | 0xD0..=0xD9) {
            offset += 2;
            continue;
        }
        let Some(length) = data.get(offset + 2..offset + 4) else {
            break;
        };
        let end = offset + 2 + usize::from(u16::from_be_bytes([length[0], length[1]]));
        let Some(body) = data.get(offset + 4..end) else {
            break;
        };
        let is_dropped = match marker {
            0xE1 => body.starts_with(b"Exif\0"),
            0xE2 => body.starts_with(b"ICC_PROFILE\0"),
            _ => false,
        };
        if is_dropped {
            kept.extend(&data[copied..offset]);
            copied = end;
        }
        offset = end;
    }
    finish(data, kept, copied)
}

fn strip_png(data: &[u8]) -> Option<Vec<u8>> {
    let mut kept: Vec<u8> = Vec::new();
    let mut copied = 0usize;
    let mut offset = 8usize;
    while let (Some(length), Some(kind)) = (
        data.get(offset..offset + 4),
        data.get(offset + 4..offset + 8),
    ) {
        let length = u32::from_be_bytes([length[0], length[1], length[2], length[3]]) as usize;
        let Some(end) = offset.checked_add(12).and_then(|at| at.checked_add(length)) else {
            break;
        };
        if end > data.len() || kind == b"IEND" {
            break;
        }
        if matches!(kind, b"iCCP" | b"eXIf") {
            kept.extend(&data[copied..offset]);
            copied = end;
        }
        offset = end;
    }
    finish(data, kept, copied)
}

fn finish(data: &[u8], mut kept: Vec<u8>, copied: usize) -> Option<Vec<u8>> {
    (copied > 0).then(|| {
        kept.extend(&data[copied..]);
        kept
    })
}

#[cfg(test)]
mod tests {
    use super::without_profile_and_orientation;

    fn segment(marker: u8, body: &[u8]) -> Vec<u8> {
        let mut segment = vec![0xFF, marker];
        segment.extend((body.len() as u16 + 2).to_be_bytes());
        segment.extend(body);
        segment
    }

    fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut chunk = (body.len() as u32).to_be_bytes().to_vec();
        chunk.extend(kind);
        chunk.extend(body);
        chunk.extend([0; 4]);
        chunk
    }

    #[test]
    fn a_jpegs_exif_and_profile_go_and_the_rest_stays() {
        let head = [vec![0xFF, 0xD8], segment(0xE0, b"JFIF\0")].concat();
        let tail = [
            segment(0xE1, b"http://ns.adobe.com/xap"),
            segment(0xDA, &[1, 2]),
            // Not a segment, though it looks like one.
            segment(0xE1, b"Exif\0\0"),
        ]
        .concat();
        let picture = [
            head.clone(),
            segment(0xE1, b"Exif\0\0MM"),
            segment(0xE2, b"ICC_PROFILE\0\x01\x02"),
            segment(0xE2, b"ICC_PROFILE\0\x02\x02"),
            tail.clone(),
        ]
        .concat();
        let plain = [head, tail].concat();
        assert_eq!(
            without_profile_and_orientation(&picture),
            Some(plain.clone())
        );
        assert_eq!(without_profile_and_orientation(&plain), None);
    }

    #[test]
    fn a_pngs_exif_and_profile_go_and_the_rest_stays() {
        let signature = b"\x89PNG\r\n\x1a\n".to_vec();
        let rest = [
            chunk(b"IHDR", &[0; 13]),
            chunk(b"IDAT", &[9; 4]),
            chunk(b"IEND", &[]),
        ];
        let picture = [
            signature.clone(),
            rest[0].clone(),
            chunk(b"iCCP", &[7; 30]),
            rest[1].clone(),
            chunk(b"eXIf", &[7; 5]),
            rest[2].clone(),
        ]
        .concat();
        let plain = [vec![signature], rest.to_vec()].concat().concat();
        assert_eq!(without_profile_and_orientation(&picture), Some(plain));
    }

    #[test]
    fn a_damaged_picture_is_left_alone_and_ends() {
        for data in [
            &b""[..],
            b"\xFF\xD8",
            b"\xFF\xD8\xFF\xFF\xFF",
            b"\xFF\xD8\xFF\xE1\x00\x00",
            b"\xFF\xD8\xFF\xE1\xFF\xFFExif\0",
            b"\x89PNG\r\n\x1a\n\xFF\xFF\xFF\xFFiCCP",
            b"GIF89a",
        ] {
            assert_eq!(without_profile_and_orientation(data), None);
        }
    }
}
