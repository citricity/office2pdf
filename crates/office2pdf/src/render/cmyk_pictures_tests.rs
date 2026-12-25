use std::collections::HashMap;

use typst::foundations::Bytes;

use super::{cmyk_as_png, in_rgb, jpeg_components, load_picture, turn_to_rgb};
use crate::config::PdfStandard;
use crate::render::cmyk_profile::office_color;
use crate::render::typst_gen::ImageAsset;

/// A 16 by 16 photograph of one red, rgb(200, 40, 40), in inverted CMYK as Adobe's programs write it.
const RED: &str = "\
    ffd8ffee000e41646f626500640000000002ffdb0043000302020302020303030304030304050805050404050a\
    070706080c0a0c0c0b0a0b0b0d0e12100d0e110e0b0b1016101113141515150c0f171816141812141514ffdb00\
    430103040405040509050509140d0b0d1414141414141414141414141414141414141414141414141414141414\
    141414141414141414141414141414141414141414ffc00014080010001004011100021101031101041100ffc4\
    00160001010100000000000000000000000000000608ffc40014100100000000000000000000000000000000ff\
    c400160101010100000000000000000000000000000709ffc40014110100000000000000000000000000000000\
    ffda000e040100021103110400003f00a856d9ded80000000fffd9\
    ";

fn red() -> Vec<u8> {
    let digits: Vec<char> = RED.chars().filter(char::is_ascii_hexdigit).collect();
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(&pair.iter().collect::<String>(), 16).unwrap())
        .collect()
}

#[test]
fn a_cmyk_photograph_becomes_rgb() {
    let mut images = HashMap::from([("a.jpg".to_string(), Bytes::new(red()))]);
    turn_to_rgb(&mut images);
    assert_eq!(jpeg_components(&images["a.jpg"]), Some(3));
    let shown = load_picture(&red()).unwrap().to_rgb8();
    let picture = image::load_from_memory(&images["a.jpg"]).unwrap().to_rgb8();
    let (image::Rgb([r, g, b]), image::Rgb(own)) =
        (*picture.get_pixel(8, 8), *shown.get_pixel(8, 8));
    // Its inks are none, 80 %, 80 % and 22 %.
    assert_eq!(own, office_color([0, 204, 204, 55]));
    assert!(
        r.abs_diff(own[0]) < 4 && g.abs_diff(own[1]) < 4 && b.abs_diff(own[2]) < 4,
        "{r} {g} {b}"
    );
    let png = image::load_from_memory(&cmyk_as_png(&red()).unwrap()).unwrap();
    assert_eq!(png.to_rgb8(), shown);
}

#[test]
fn other_and_broken_pictures_stay() {
    let rgb = in_rgb(&red()).unwrap();
    assert!(in_rgb(&rgb).is_none());
    assert!(in_rgb(b"\x89PNG").is_none());
    let whole = red();
    for end in 0..whole.len() {
        let _ = in_rgb(&whole[..end]);
    }
    assert!(jpeg_components(&[0xFF, 0xD8, 0xFF, 0xFF, 0xFF]).is_none());
}

/// Without a profile for printer's colours the archive would fail as a whole.
#[test]
fn a_cmyk_photograph_can_be_archived() {
    let images = [ImageAsset {
        path: "a.jpg".to_string(),
        data: red(),
    }];
    let pdf = crate::render::pdf::compile_to_pdf(
        "#image(\"a.jpg\", width: 20pt)",
        &images,
        Some(PdfStandard::PdfA2b),
        &[],
        false,
        false,
    );
    assert!(pdf.is_ok(), "{:?}", pdf.err());
}

/// The new file states no orientation, so the picture has to be turned.
#[test]
fn a_cmyk_photograph_keeps_its_orientation() {
    const EXIF: &str = "ffe1002245786966000049492a00080000000100120103000100000006000000";
    let mut data = red();
    let tag: Vec<u8> = (0..EXIF.len() / 2)
        .map(|at| u8::from_str_radix(&EXIF[2 * at..2 * at + 2], 16).unwrap())
        .chain([0, 0, 0, 0])
        .collect();
    data.splice(2..2, tag);
    // The frame header states 16 lines of 16: leave the last 8 lines out.
    let frame = data
        .windows(4)
        .position(|bytes| bytes == [0xFF, 0xC0, 0x00, 0x14])
        .unwrap();
    data[frame + 6] = 8;
    let size = |data: &[u8]| {
        let picture = image::load_from_memory(data).unwrap();
        (picture.width(), picture.height())
    };
    assert_eq!(size(&data), (16, 8));
    assert_eq!(size(&in_rgb(&data).unwrap()), (8, 16));
}
