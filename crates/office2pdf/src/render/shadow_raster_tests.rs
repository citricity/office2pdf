use super::*;

/// A shadow SVG as codegen writes one: a filtered rectangle on a padded canvas.
fn shadow_svg(width: u32, height: u32, sigma: f64) -> Vec<u8> {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\"><defs><filter id=\"blur\" filterUnits=\"userSpaceOnUse\" x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\" color-interpolation-filters=\"sRGB\"><feGaussianBlur stdDeviation=\"{sigma}\"/></filter></defs><g filter=\"url(#blur)\" opacity=\"0.5\" fill=\"rgb(0, 0, 0)\" stroke=\"none\"><rect x=\"10\" y=\"10\" width=\"{}\" height=\"{}\"/></g></svg>",
        width - 20,
        height - 20,
    )
    .into_bytes()
}

/// Decode a PNG to its size and straight RGBA samples.
fn decode(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png_bytes))
        .read_info()
        .expect("a drawn shadow is a PNG");
    let mut samples: Vec<u8> = vec![0; reader.output_buffer_size().expect("the size is known")];
    let info = reader.next_frame(&mut samples).expect("the PNG decodes");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    (info.width, info.height, samples)
}

fn alpha_at(samples: &[u8], width: u32, x: u32, y: u32) -> u8 {
    samples[((y * width + x) * 4 + 3) as usize]
}

#[test]
fn a_blurred_shadow_is_drawn_at_four_samples_a_point() {
    let mut images: HashMap<String, Bytes> = HashMap::new();
    images.insert(
        "img-0.shadow".to_string(),
        Bytes::new(shadow_svg(60, 40, 2.0)),
    );

    draw_blurred_shadows(&mut images);

    let (width, height, samples) = decode(images["img-0.shadow"].as_slice());
    assert_eq!((width, height), (240, 160));
    // Half-opaque black inside the silhouette, clear at the canvas corner,
    // and partway between on the silhouette's edge.
    assert_eq!(alpha_at(&samples, width, 120, 80), 128);
    assert_eq!(alpha_at(&samples, width, 0, 0), 0);
    let edge: u8 = alpha_at(&samples, width, 40, 80);
    assert!((50..=78).contains(&edge), "edge alpha {edge}");
    assert_eq!(
        &samples[((80 * width + 120) * 4) as usize..][..3],
        [0, 0, 0]
    );
}

#[test]
fn only_blurred_shadow_assets_are_drawn() {
    let svg: Vec<u8> = shadow_svg(60, 40, 2.0);
    let mut images: HashMap<String, Bytes> = HashMap::new();
    images.insert("img-0.svg".to_string(), Bytes::new(svg.clone()));
    images.insert("img-1.png".to_string(), Bytes::new(vec![1, 2, 3]));

    draw_blurred_shadows(&mut images);

    assert_eq!(images["img-0.svg"].as_slice(), svg.as_slice());
    assert_eq!(images["img-1.png"].as_slice(), [1, 2, 3]);
}

#[test]
fn a_shadow_that_cannot_be_drawn_keeps_its_svg() {
    let mut images: HashMap<String, Bytes> = HashMap::new();
    images.insert(
        "img-0.shadow".to_string(),
        Bytes::new(b"not an svg".to_vec()),
    );
    images.insert(
        "img-1.shadow".to_string(),
        Bytes::new(shadow_svg(60, 40, 2.0)),
    );

    draw_blurred_shadows(&mut images);

    assert_eq!(images["img-0.shadow"].as_slice(), b"not an svg");
    assert_eq!(decode(images["img-1.shadow"].as_slice()).0, 240);
}

#[test]
fn many_shadows_drawn_at_once_each_keep_their_own_bitmap() {
    let mut images: HashMap<String, Bytes> = HashMap::new();
    for index in 0..40_u32 {
        images.insert(
            format!("img-{index}.shadow"),
            Bytes::new(shadow_svg(30 + index, 30, 1.5)),
        );
    }

    draw_blurred_shadows(&mut images);

    for index in 0..40_u32 {
        let (width, height, _) = decode(images[&format!("img-{index}.shadow")].as_slice());
        assert_eq!((width, height), ((30 + index) * 4, 120), "shadow {index}");
    }
}

#[test]
fn a_shadow_longer_than_the_sample_limit_is_drawn_coarser() {
    let mut images: HashMap<String, Bytes> = HashMap::new();
    images.insert(
        "img-0.shadow".to_string(),
        Bytes::new(shadow_svg(2500, 40, 2.0)),
    );

    draw_blurred_shadows(&mut images);

    let (width, height, _) = decode(images["img-0.shadow"].as_slice());
    assert_eq!((width, height), (5000, 80));
}

/// Shadows just under any one size limit, drawn eight at a time, could
/// together take several hundred megabytes; the budget counts them together.
#[test]
fn shadows_wait_until_their_working_memory_fits_beside_the_others() {
    let budget = MemoryBudget::new(100);
    let running = AtomicUsize::new(0);
    let most_at_once = AtomicUsize::new(0);

    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let _held = budget.hold(40);
                let now: usize = running.fetch_add(1, Ordering::SeqCst) + 1;
                most_at_once.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(20));
                running.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });

    // On a busy machine fewer may overlap, but never more.
    assert!(
        most_at_once.load(Ordering::SeqCst) <= 2,
        "two holds of 40 fit in 100 and a third does not"
    );
    assert_eq!(
        *budget.in_use.lock().unwrap(),
        0,
        "everything is given back"
    );
}

#[test]
fn a_shadow_over_the_whole_budget_is_drawn_alone_rather_than_never() {
    let budget = MemoryBudget::new(100);
    let running = AtomicUsize::new(0);
    let most_at_once = AtomicUsize::new(0);

    std::thread::scope(|scope| {
        for bytes in [250, 250, 30] {
            let (budget, running, most_at_once) = (&budget, &running, &most_at_once);
            scope.spawn(move || {
                let _held = budget.hold(bytes);
                let now: usize = running.fetch_add(1, Ordering::SeqCst) + 1;
                most_at_once.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(20));
                running.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });

    assert_eq!(most_at_once.load(Ordering::SeqCst), 1);
}
