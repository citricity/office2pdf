use quick_xml::Reader;
use quick_xml::events::Event;

use super::super::shapes::parse_src_rect;
use super::*;

/// A 60 by 40 picture in four colours, as a PNG that may state a density.
fn quarters(density: Option<f64>) -> Vec<u8> {
    let picture = image::RgbaImage::from_fn(60, 40, |x, y| {
        image::Rgba(match (x < 30, y < 20) {
            (true, true) => [255, 0, 0, 255],
            (false, true) => [0, 160, 0, 255],
            (true, false) => [0, 0, 255, 255],
            (false, false) => [255, 220, 0, 255],
        })
    });
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(picture)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    let mut data = out.into_inner();
    if let Some(density) = density {
        let mut chunk: Vec<u8> = 9u32.to_be_bytes().to_vec();
        chunk.extend(b"pHYs");
        let meter = (density / 0.0254).round() as u32;
        chunk.extend(meter.to_be_bytes().repeat(2));
        chunk.extend([1, 0, 0, 0, 0]);
        // Right after the header chunk.
        data.splice(33..33, chunk);
    }
    data
}

fn tile(xml: &str) -> (PictureTile, Option<ImageCrop>) {
    let mut reader: Reader<&[u8]> = Reader::from_str(xml);
    let mut crop: Option<ImageCrop> = None;
    loop {
        match reader.read_event().unwrap() {
            Event::Empty(ref element) if element.local_name().as_ref() == b"srcRect" => {
                crop = parse_src_rect(element);
            }
            Event::Empty(ref element) => return (read_tile(element), crop),
            other => panic!("{other:?}"),
        }
    }
}

/// The colour at a point of a 200 by 130 box.
fn at(filled: &[u8], x: f64, y: f64) -> [u8; 3] {
    let picture = image::load_from_memory(filled).unwrap().into_rgb8();
    picture
        .get_pixel(
            (x / 200.0 * f64::from(picture.width())) as u32,
            (y / 130.0 * f64::from(picture.height())) as u32,
        )
        .0
}

const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 160, 0];
const BLUE: [u8; 3] = [0, 0, 255];

#[test]
fn a_picture_repeats_at_its_own_size() {
    let (plain, _) = tile("<a:tile/>");
    // 45 by 30 points at the default 96 to the inch, half that at 192.
    let filled = repeat_picture(&quarters(None), None, &plain, (200.0, 130.0)).unwrap();
    assert_eq!(at(&filled, 5.0, 5.0), RED);
    assert_eq!(at(&filled, 30.0, 5.0), GREEN);
    assert_eq!(at(&filled, 50.0, 5.0), RED);
    let filled = repeat_picture(&quarters(Some(192.0)), None, &plain, (200.0, 130.0)).unwrap();
    assert_eq!(at(&filled, 5.0, 2.0), RED);
    assert_eq!(at(&filled, 15.0, 2.0), GREEN);
    assert_eq!(at(&filled, 25.0, 2.0), RED);
}

#[test]
fn a_tile_is_scaled_moved_anchored_and_never_mirrored() {
    let fill = |xml: &str| {
        let (tile, crop) = tile(xml);
        repeat_picture(&quarters(None), crop, &tile, (200.0, 130.0)).unwrap()
    };
    let moved = fill(r#"<a:tile tx="127000" ty="63500" sx="200000" sy="100000"/>"#);
    assert_eq!(at(&moved, 5.0, 8.0), GREEN);
    assert_eq!(at(&moved, 50.0, 8.0), RED);
    assert_eq!(at(&moved, 60.0, 8.0), GREEN);
    // The middle repeat is centred, so 12.5 points of one are left of the box.
    let centred = fill(r#"<a:tile algn="ctr"/>"#);
    assert_eq!(at(&centred, 9.0, 12.0), BLUE);
    assert_ne!(at(&centred, 11.0, 12.0), BLUE);
    assert_eq!(fill(r#"<a:tile flip="xy"/>"#), fill("<a:tile/>"));
    let cropped = fill(r#"<a:srcRect l="50000"/><a:tile/>"#);
    assert_eq!(at(&cropped, 5.0, 5.0), GREEN);
    assert_eq!(at(&cropped, 30.0, 5.0), GREEN);
}

#[test]
fn hostile_tiles_are_refused_or_bounded() {
    let picture = quarters(None);
    for xml in [r#"<a:tile sx="0"/>"#, r#"<a:tile sy="-100000"/>"#] {
        assert!(repeat_picture(&picture, None, &tile(xml).0, (200.0, 130.0)).is_none());
    }
    let huge = repeat_picture(&picture, None, &tile("<a:tile/>").0, (1e6, 1e6)).unwrap();
    let huge = image::load_from_memory(&huge).unwrap();
    assert!(f64::from(huge.width()) * f64::from(huge.height()) < 1.1 * MOST_PIXELS);
    assert_eq!(
        stated_density(b"\x89PNG\r\n\x1a\n\xff\xff\xff\xffabcd"),
        (96.0, 96.0)
    );
}

#[test]
fn a_dense_picture_is_thinned_out_before_it_repeats() {
    // One pixel black, one white: at 400 to the inch two make one printed.
    let checks = image::RgbImage::from_fn(200, 200, |x, _| {
        image::Rgb([if x % 2 == 0 { 0 } else { 255 }; 3])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    checks.write_to(&mut out, image::ImageFormat::Png).unwrap();
    let (tile, _) = tile(r#"<a:tile sx="24000" sy="24000"/>"#);
    let filled = repeat_picture(&out.into_inner(), None, &tile, (72.0, 72.0)).unwrap();
    let filled = image::load_from_memory(&filled).unwrap().into_rgb8();
    let [grey, ..] = filled.get_pixel(50, 50).0;
    assert!((100..156).contains(&grey), "{grey}");
}

/// `a:fillOverlay blend="mult"` darkens the picture by its gradient's colour.
#[test]
fn an_overlay_multiplies_the_picture() {
    use crate::ir::{Color, GradientFill, GradientStop};
    let stop = |position: f64, value: u8, alpha: Option<f64>| GradientStop {
        position,
        color: Color::new(value, value, value),
        alpha,
    };
    let overlay = |stops: Vec<GradientStop>| GradientFill {
        stops,
        ..GradientFill::default()
    };
    const WHOLE: [(f64, f64); 2] = [(0.0, 1.0); 2];
    let picture: Vec<u8> = quarters(None);
    let size = (200.0, 130.0);
    let dark = overlay(vec![stop(0.0, 0, None), stop(1.0, 255, None)]);
    let filled = multiply_picture(&picture, &dark, size, WHOLE).unwrap();
    let [red, ..] = at(&filled, 2.0, 5.0);
    assert!(red < 10, "{red}");
    let [red, green, _] = at(&filled, 198.0, 125.0);
    assert!(red > 245 && (210..=220).contains(&green), "{red} {green}");
    // With its left half cropped away, the gradient starts at its middle.
    let filled = multiply_picture(&picture, &dark, size, [(-1.0, 1.0), (0.0, 1.0)]).unwrap();
    let [red, ..] = at(&filled, 102.0, 5.0);
    assert!(red < 10, "{red}");
    // PowerPoint mixes the overlay's two colours as light, as in any fill.
    let mixed = GradientFill {
        eased: true,
        ..dark.clone()
    };
    let filled = multiply_picture(&picture, &mixed, size, WHOLE).unwrap();
    let [red, ..] = at(&filled, 98.0, 5.0);
    assert!((180..=190).contains(&red), "{red}");
    // Half see-through black leaves half.
    let veil = overlay(vec![stop(0.0, 0, Some(0.5)), stop(1.0, 0, Some(0.5))]);
    let filled = multiply_picture(&picture, &veil, size, WHOLE).unwrap();
    assert_eq!(at(&filled, 5.0, 5.0)[0], 128);
    // Nothing to paint with, or on.
    assert!(multiply_picture(&picture, &overlay(Vec::new()), size, WHOLE).is_none());
    assert!(multiply_picture(&picture, &dark, (0.0, 130.0), WHOLE).is_none());
    assert!(multiply_picture(b"no picture", &dark, size, WHOLE).is_none());
}
