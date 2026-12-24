use super::*;

fn frame() -> GroupFrame {
    GroupFrame {
        off: (1000.0, 2000.0),
        ext: (4000.0, 1000.0),
        child_off: (0.0, 0.0),
        child_ext: (2000.0, 1000.0),
        ..GroupFrame::default()
    }
}

fn child() -> Placement {
    Placement {
        x: 200,
        y: 100,
        cx: 400,
        cy: 200,
        ..Placement::default()
    }
}

#[test]
fn an_upright_child_takes_the_groups_two_scales() {
    let placed = frame().place(child());
    assert_eq!(
        (placed.x, placed.y, placed.cx, placed.cy),
        (1400, 2100, 800, 200)
    );
    assert_eq!(placed.rotation_deg, None);
}

/// PowerPoint swaps the two scales for a child turned from 45 up to 135
/// degrees, and for the opposite quarter.
#[test]
fn a_child_on_its_side_trades_the_scales() {
    for (degrees, size) in [
        (44.0, (800, 200)),
        (45.0, (400, 400)),
        (90.0, (400, 400)),
        (135.0, (800, 200)),
        (270.0, (400, 400)),
    ] {
        let placed = frame().place(Placement {
            rotation_deg: Some(degrees),
            ..child()
        });
        assert_eq!((placed.cx, placed.cy), size, "{degrees}");
        // The centre goes where the group puts it all the same.
        assert_eq!(placed.x + placed.cx / 2, 1800, "{degrees}");
        assert_eq!(placed.y + placed.cy / 2, 2200, "{degrees}");
    }
}

#[test]
fn a_flipped_group_mirrors_its_child_and_its_turn() {
    let placed = GroupFrame {
        flip_h: true,
        ..frame()
    }
    .place(Placement {
        rotation_deg: Some(30.0),
        ..child()
    });
    assert_eq!(placed.x + placed.cx / 2, 6000 - 1800);
    assert_eq!(placed.rotation_deg, Some(-30.0));
    assert!(placed.flip_h && !placed.flip_v);
}

#[test]
fn a_turned_group_carries_its_child_round_its_own_centre() {
    let placed = GroupFrame {
        rotation_deg: 90.0,
        ..frame()
    }
    .place(child());
    // 1200 left of and 300 above the group's centre becomes 300 right, 1200 up.
    assert_eq!(
        (placed.x + placed.cx / 2, placed.y + placed.cy / 2),
        (3300, 1300)
    );
    assert_eq!(placed.rotation_deg, Some(90.0));
}

#[test]
fn an_empty_child_space_does_not_blow_up() {
    let placed = GroupFrame {
        child_ext: (0.0, 0.0),
        ..frame()
    }
    .place(child());
    assert_eq!((placed.cx, placed.cy), (400, 200));
}
