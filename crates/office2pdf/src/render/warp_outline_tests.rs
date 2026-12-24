use super::*;

const BOX: (f64, f64) = (400.0, 200.0);

fn band(preset: &str, adjustments: &[(&str, f64)]) -> (Rail, Rail) {
    let adjustments: Vec<(String, f64)> = adjustments
        .iter()
        .map(|(name, value)| (name.to_string(), *value))
        .collect();
    match warp_outline(preset, &adjustments, BOX) {
        Some(WarpOutline::Bands(mut bands)) => bands.remove(0),
        other => panic!("{preset}: {other:?}"),
    }
}

fn close(actual: Dot, expected: Dot) {
    assert!(
        (actual.0 - expected.0).abs() < 0.6 && (actual.1 - expected.1).abs() < 0.6,
        "{actual:?} is not {expected:?}"
    );
}

/// The lines' ends and middles, read off PowerPoint's drawing of each warp.
#[test]
fn bands_pass_where_powerpoint_draws_them() {
    let (top, bottom) = band("textCurveDown", &[]);
    close(top.at(0.0), (0.0, 0.0));
    // Text spreads by length, so the middle of the text is left of centre.
    close(top.at(0.5), (193.2, 78.6));
    close(top.at(1.0), (400.0, 92.0));
    close(bottom.at(0.5), (200.0, 200.0));

    let (top, bottom) = band("textDeflateInflate", &[]);
    close(top.at(0.5), (200.0, 0.0));
    close(bottom.at(0.0), (0.0, 90.0));
    close(bottom.at(0.5), (200.0, 60.0));

    let (top, bottom) = band("textSlantDown", &[]);
    close(top.at(1.0), (400.0, 111.1));
    close(bottom.at(0.0), (0.0, 88.9));
}

#[test]
fn a_plain_warp_leans_with_its_adjustment() {
    let (top, bottom) = band("textPlain", &[("adj", 70_000.0)]);
    close(top.at(1.0), (240.0, 0.0));
    close(bottom.at(0.0), (160.0, 200.0));
}

#[test]
fn an_arch_runs_as_far_down_on_the_right_as_on_the_left() {
    for start in [9_798_606.0, 10_800_000.0, 12_795_000.0] {
        let Some(WarpOutline::Courses(courses)) =
            warp_outline("textArchUp", &[("adj".to_string(), start)], BOX)
        else {
            panic!("an arch is a course");
        };
        let track: Track = courses[0].track(0.0);
        let (left, right) = (track.at(0.0).0, track.at(track.length()).0);
        close((400.0 - left.0, left.1), right);
        close(track.at(track.length() / 2.0).0, (200.0, 0.0));
    }
}

#[test]
fn hostile_numbers_give_finite_lines() {
    for preset in ["textWave1", "textRingInside", "textCirclePour", "textPlain"] {
        for value in [f64::NAN, f64::INFINITY, -1e300, 1e300] {
            let (top, bottom) = band(preset, &[("adj1", value), ("adj2", value)]);
            for along in [0.0, 0.5, 1.0] {
                for (x, y) in [top.at(along), bottom.at(along)] {
                    assert!(x.is_finite() && y.is_finite(), "{preset} {value}");
                }
            }
        }
    }
    assert!(warp_outline("textPlain", &[], (0.0, 10.0)).is_none());
    assert!(warp_outline("textPlain", &[], (f64::NAN, 10.0)).is_none());
}
