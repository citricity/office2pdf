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

fn track(preset: &str, adjustment: f64) -> Track {
    match warp_outline(preset, &[("adj".to_string(), adjustment)], BOX) {
        Some(WarpOutline::Courses(courses)) => courses.last().unwrap().track(0.0),
        other => panic!("{preset}: {other:?}"),
    }
}

/// PowerPoint takes an adjustment for the ellipse's own parameter, not for the
/// direction of a ray, which differ in a box that is no square.
#[test]
fn a_track_starts_at_the_parameter_its_adjustment_states() {
    let sixty = 60.0_f64.to_radians();
    let up: Track = track("textArchUp", 240.0 * 60_000.0);
    close(
        up.at(0.0).0,
        (200.0 - 200.0 * sixty.cos(), 100.0 - 100.0 * sixty.sin()),
    );
    let down: Track = track("textArchDown", 300.0 * 60_000.0);
    close(
        down.at(0.0).0,
        (200.0 - 200.0 * sixty.cos(), 100.0 - 100.0 * sixty.sin()),
    );
}

/// A circle that starts at the top ends at the foot, and is whole only when
/// it starts at the left.
#[test]
fn a_circle_ends_as_far_below_as_it_starts_above() {
    let half: Track = track("textCircle", 270.0 * 60_000.0);
    close(half.at(0.0).0, (200.0, 0.0));
    close(half.at(half.length() / 2.0).0, (400.0, 100.0));
    close(half.at(half.length()).0, (200.0, 200.0));
    let whole: Track = track("textCircle", 180.0 * 60_000.0);
    assert!(whole.length() > 1.95 * half.length());
}

#[test]
fn the_foot_of_a_button_mirrors_its_top() {
    let foot: Track = track("textButton", 220.0 * 60_000.0);
    let top: Track = track("textArchUp", 220.0 * 60_000.0);
    let (upper, lower) = (top.at(0.0).0, foot.at(0.0).0);
    close(lower, (upper.0, 200.0 - upper.1));
    close(foot.at(foot.length() / 2.0).0, (200.0, 200.0));
}

#[test]
fn a_poured_arch_below_hangs_between_its_rings() {
    let (inner, outer) = band("textArchDownPour", &[("adj2", 50_000.0)]);
    close(inner.at(0.5), (200.0, 150.0));
    close(outer.at(0.5), (200.0, 200.0));
    close(outer.at(0.0), (0.0, 100.0));
}
