use super::*;
use crate::ir::{BevelShape, Light, Material};
use typst::layout::{Abs, Point, Size};
use typst::syntax::Span;
use typst::visualize::{Color, Geometry, Paint};

/// A grey square of 40 points at (10, 10).
fn square() -> Frame {
    let mut frame = Frame::hard(Size::splat(Abs::pt(60.0)));
    let fill = Paint::Solid(Color::from_u8(100, 100, 100, 255));
    frame.push(
        Point::splat(Abs::pt(10.0)),
        typst::layout::FrameItem::Shape(
            Geometry::Rect(Size::splat(Abs::pt(40.0))).filled(fill),
            Span::detached(),
        ),
    );
    frame
}

/// A dim room with one lamp up above.
fn relief(bevel: Option<Bevel>, depth: Option<Depth>) -> Relief {
    Relief {
        lighting: Lighting {
            ambient: 0.5,
            lights: vec![Light {
                toward: [0.0, 1.0, 0.0],
                diffuse: 1.0,
                gloss: 0.0,
            }],
            viewer: [0.0, 0.0, 1.0],
            material: Material::default(),
        },
        bevel,
        depth,
        contour: None,
    }
}

fn at((pixmap, grid): &(Pixmap, Grid), x: f64, y: f64) -> (u8, u8) {
    let place = |value: f64, from: f64| ((value - from) * grid.scale) as u32;
    let pixel = pixmap
        .pixel(place(x, grid.left), place(y, grid.top))
        .unwrap()
        .demultiply();
    (pixel.red(), pixel.alpha())
}

const SLANT: Bevel = Bevel {
    width: 8.0,
    height: 8.0,
    shape: BevelShape::Angle,
};

#[test]
fn a_bevel_is_bright_where_it_faces_the_light() {
    let frame = square();
    let frames = [(&frame, Transform::identity())];
    let raised = raise(&frames, &relief(Some(SLANT), None), false).unwrap();
    // Half a right angle up, so the lamp adds 0.71.
    let near = |value: (u8, u8), expected: u8| {
        assert!(
            value.0.abs_diff(expected) <= 3 && value.1 == 255,
            "{value:?}"
        );
    };
    near(at(&raised, 30.0, 13.0), 121);
    near(at(&raised, 30.0, 47.0), 50);
    near(at(&raised, 13.0, 30.0), 50);
    near(at(&raised, 30.0, 30.0), 50);
    assert_eq!(at(&raised, 9.8, 30.0).1, 0);
}

#[test]
fn a_picture_keeps_its_own_samples_inside_the_bevel() {
    let frame = square();
    let frames = [(&frame, Transform::identity())];
    let raised = raise(&frames, &relief(Some(SLANT), None), true).unwrap();
    assert_eq!(at(&raised, 30.0, 13.0).1, 255);
    assert_eq!(at(&raised, 30.0, 30.0).1, 0);
}

#[test]
fn an_extrusion_shows_its_lit_side_behind_the_front() {
    let frame = square();
    let frames = [(&frame, Transform::identity())];
    let depth = Depth {
        shift: (0.0, -6.0),
        color: Some([200, 0, 0]),
    };
    let mut relief = relief(None, Some(depth));
    relief.lighting.viewer = [0.0, 0.5, 0.866];
    let raised = raise(&frames, &relief, false).unwrap();
    assert_eq!(at(&raised, 30.0, 7.0), (255, 255));
    assert_eq!(at(&raised, 30.0, 30.0), (50, 255));
    assert_eq!(at(&raised, 30.0, 50.4).1, 0);
}

#[test]
fn a_contour_runs_around_the_outline() {
    let frame = square();
    let frames = [(&frame, Transform::identity())];
    let mut relief = relief(None, None);
    relief.contour = Some((3.0, [200, 0, 0]));
    let raised = raise(&frames, &relief, false).unwrap();
    assert_eq!(at(&raised, 8.0, 30.0), (100, 255));
    assert_eq!(at(&raised, 12.0, 30.0), (50, 255));
}

#[test]
fn a_contour_does_not_cover_the_picture_it_runs_around() {
    let frame = square();
    let frames = [(&frame, Transform::identity())];
    let mut relief = relief(None, None);
    assert!(raise(&frames, &relief, true).is_none());
    relief.contour = Some((3.0, [200, 0, 0]));
    let raised = raise(&frames, &relief, true).unwrap();
    assert_eq!(at(&raised, 8.0, 30.0), (100, 255));
    assert_eq!(at(&raised, 30.0, 30.0).1, 0);
}

#[test]
fn a_picture_is_lit_at_its_own_fineness() {
    let encoded = |format: image::ImageFormat| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(9, 7, image::Rgb([100, 100, 100]))
            .write_to(&mut bytes, format)
            .unwrap();
        Bytes::new(bytes.into_inner())
    };
    for (kind, format) in [
        (image::ImageFormat::Png, ExchangeFormat::Png),
        (image::ImageFormat::Jpeg, ExchangeFormat::Jpg),
    ] {
        let picture = Image::plain(RasterImage::plain(encoded(kind), format).unwrap());
        let mut frame = Frame::hard(Size::splat(Abs::pt(60.0)));
        frame.push(
            Point::zero(),
            FrameItem::Image(picture, Size::splat(Abs::pt(60.0)), Span::detached()),
        );
        let lit = light_pictures(&frame, &relief(None, None));
        let Some((_, FrameItem::Image(picture, ..))) = lit.items().next() else {
            panic!("the picture is gone");
        };
        let ImageKind::Raster(raster) = picture.kind() else {
            panic!("not a bitmap");
        };
        assert_eq!(raster.format(), RasterFormat::Exchange(format));
        assert_eq!((raster.width(), raster.height()), (9, 7));
        assert!(raster.dynamic().to_rgb8().get_pixel(4, 3)[0].abs_diff(50) <= 1);
    }
}
