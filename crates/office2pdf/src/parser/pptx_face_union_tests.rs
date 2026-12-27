use super::*;

fn boxed(left: f64, top: f64, right: f64, bottom: f64) -> Subpath {
    Subpath::closed_outline(vec![
        (left, top),
        (right, top),
        (right, bottom),
        (left, bottom),
    ])
}

/// How often the outlines run round a point, and whether an odd number of
/// their edges lies to its right.
fn winding(paths: &[Subpath], (x, y): (f64, f64)) -> (i32, bool) {
    let (mut turns, mut crossings) = (0, 0);
    for path in paths {
        let next = path.vertices.iter().cycle().skip(1);
        for (&(x1, y1), &(x2, y2)) in path.vertices.iter().zip(next) {
            if (y1 > y) != (y2 > y) && x < x1 + (y - y1) / (y2 - y1) * (x2 - x1) {
                turns += if y2 > y1 { 1 } else { -1 };
                crossings += 1;
            }
        }
    }
    (turns, crossings % 2 == 1)
}

/// The union holds what any face does and fills it alike under both rules.
fn check(faces: &[Vec<Subpath>], name: &str) -> Vec<Subpath> {
    let united = united(faces).unwrap_or_else(|| panic!("{name} is united"));
    let [left, top, right, bottom] = super::super::preset_geometry::reach(faces.iter().flatten());
    let mut wrong = 0;
    for row in 0..60 {
        for column in 0..60 {
            let at = |from: f64, to: f64, share: f64| from + (to - from) * share;
            let point = (
                at(left, right, (f64::from(column) + 0.4871) / 60.0),
                at(top, bottom, (f64::from(row) + 0.5133) / 60.0),
            );
            let is_in = faces.iter().any(|face| winding(face, point).1);
            let (turns, is_odd) = winding(&united, point);
            wrong += usize::from((turns != 0, is_odd) != (is_in, is_in));
        }
    }
    assert_eq!(wrong, 0, "{name}");
    united
}

#[test]
fn faces_that_meet_overlap_or_nest_make_one_outline() {
    let beside = [
        vec![boxed(0.0, 0.0, 0.5, 1.0)],
        vec![boxed(0.5, 0.0, 1.0, 1.0)],
    ];
    let united = check(&beside, "beside");
    assert_eq!(united.len(), 1);
    assert_eq!(united[0].vertices.len(), 4, "no trace of the shared edge");

    let inside = [
        vec![boxed(0.0, 0.0, 1.0, 1.0)],
        vec![boxed(0.2, 0.2, 0.4, 0.4)],
    ];
    assert_eq!(check(&inside, "inside").len(), 1);

    let frame = vec![boxed(0.0, 0.0, 1.0, 1.0), boxed(0.3, 0.3, 0.7, 0.7)];
    check(
        &[frame.clone(), vec![boxed(0.4, 0.4, 0.9, 0.6)]],
        "a hole in part covered",
    );
    check(&[frame.clone(), frame], "the same face twice");
    // A star drawn in one stroke is hollow under the even-odd rule.
    let star: Vec<(f64, f64)> = (0..5)
        .map(|point| {
            let turn = f64::from(point) * 0.8 * std::f64::consts::PI;
            (0.5 + turn.sin() / 2.0, 0.5 - turn.cos() / 2.0)
        })
        .collect();
    check(
        &[
            vec![Subpath::closed_outline(star)],
            vec![boxed(0.45, 0.45, 1.0, 0.55)],
        ],
        "a star",
    );
}

/// Every preset that paints several faces, at two proportions.
#[test]
fn the_faces_of_every_preset_unite() {
    let mut seen = 0;
    for name in super::super::cached_presets::preset_names() {
        for (width, height) in [(1_016_000, 762_000), (3_000_000, 431_000)] {
            let Some(geometry) =
                super::super::preset_geometry::evaluate_preset(name, width, height, &[])
            else {
                continue;
            };
            let faces: Vec<Vec<Subpath>> = (geometry.painted_paths.iter())
                .filter(|path| path.paint.tone != super::super::custom_geometry::PathTone::Unfilled)
                .map(|path| path.subpaths.clone())
                .collect();
            if faces.len() > 1 {
                seen += 1;
                check(&faces, name);
            }
        }
    }
    assert!(seen > 40, "{seen}");
}

/// Outlines as intricate as a file likes come back in bounded time.
#[test]
fn a_tangle_is_left_as_it_is() {
    let zigzag = |shift: f64| {
        let vertices = (0..4000)
            .map(|at| {
                (
                    f64::from(at % 2),
                    f64::from(at * 37 % 4000) / 4000.0 + shift,
                )
            })
            .collect();
        vec![Subpath::closed_outline(vertices)]
    };
    let faces = [zigzag(0.0), zigzag(0.1)];
    assert!(united(&faces).is_none());
    assert_eq!(union(&faces).len(), 2);
    let odd = vec![boxed(0.0, f64::NAN, f64::INFINITY, 1.0)];
    assert_eq!(union(&[odd.clone(), odd]).len(), 2);
}
