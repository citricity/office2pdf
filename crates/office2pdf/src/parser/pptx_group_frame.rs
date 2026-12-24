//! Where a group puts one child: position, size, rotation and flips.
//!
//! PowerPoint resizes a child, it does not stretch its drawing: the geometry
//! is evaluated afresh in the box the group gives it. A child turned closer to
//! a quarter turn than to upright trades the group's horizontal and vertical
//! scales, and a flipped group turns its children the other way round.

use quick_xml::events::BytesStart;

use crate::parser::xml_util::{get_attr_i64, get_attr_str};

/// One `<p:grpSpPr><a:xfrm>`. Lengths are EMU.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct GroupFrame {
    pub(super) off: (f64, f64),
    pub(super) ext: (f64, f64),
    pub(super) child_off: (f64, f64),
    pub(super) child_ext: (f64, f64),
    pub(super) rotation_deg: f64,
    pub(super) flip_h: bool,
    pub(super) flip_v: bool,
}

/// The transform of one child, in EMU and degrees.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Placement {
    pub(super) x: i64,
    pub(super) y: i64,
    pub(super) cx: i64,
    pub(super) cy: i64,
    pub(super) rotation_deg: Option<f64>,
    pub(super) flip_h: bool,
    pub(super) flip_v: bool,
}

impl GroupFrame {
    pub(super) fn read_transform(&mut self, element: &BytesStart<'_>) {
        let truthy = |key: &[u8]| {
            get_attr_str(element, key).is_some_and(|value| value == "1" || value == "true")
        };
        self.rotation_deg = get_attr_i64(element, b"rot").unwrap_or(0) as f64 / 60_000.0;
        self.flip_h = truthy(b"flipH");
        self.flip_v = truthy(b"flipV");
    }

    fn scale(&self) -> (f64, f64) {
        let ratio = |outer: f64, inner: f64| if inner != 0.0 { outer / inner } else { 1.0 };
        (
            ratio(self.ext.0, self.child_ext.0),
            ratio(self.ext.1, self.child_ext.1),
        )
    }

    /// The child as the group's parent sees it.
    pub(super) fn place(&self, child: Placement) -> Placement {
        let (scale_x, scale_y) = self.scale();
        let child_rotation: f64 = child.rotation_deg.unwrap_or(0.0);
        let quarter: f64 = child_rotation.rem_euclid(180.0);
        let sideways: bool = (45.0..135.0).contains(&quarter);
        let (width_scale, height_scale) = if sideways {
            (scale_y, scale_x)
        } else {
            (scale_x, scale_y)
        };
        let width: f64 = child.cx as f64 * width_scale;
        let height: f64 = child.cy as f64 * height_scale;
        let group_centre: (f64, f64) =
            (self.off.0 + self.ext.0 / 2.0, self.off.1 + self.ext.1 / 2.0);
        // The centre, relative to the group's own.
        let mut dx: f64 = self.off.0
            + (child.x as f64 + child.cx as f64 / 2.0 - self.child_off.0) * scale_x
            - group_centre.0;
        let mut dy: f64 = self.off.1
            + (child.y as f64 + child.cy as f64 / 2.0 - self.child_off.1) * scale_y
            - group_centre.1;
        let mut rotation: f64 = child_rotation;
        if self.flip_h {
            dx = -dx;
            rotation = -rotation;
        }
        if self.flip_v {
            dy = -dy;
            rotation = -rotation;
        }
        let (sin, cos) = self.rotation_deg.to_radians().sin_cos();
        let centre: (f64, f64) = (
            group_centre.0 + dx * cos - dy * sin,
            group_centre.1 + dx * sin + dy * cos,
        );
        rotation += self.rotation_deg;
        Placement {
            x: (centre.0 - width / 2.0).round() as i64,
            y: (centre.1 - height / 2.0).round() as i64,
            cx: width.round() as i64,
            cy: height.round() as i64,
            rotation_deg: (child.rotation_deg.is_some() || rotation != 0.0).then_some(rotation),
            flip_h: child.flip_h != self.flip_h,
            flip_v: child.flip_v != self.flip_v,
        }
    }
}

/// Place a child of the innermost of `groups` on the slide.
pub(super) fn place_in_groups(groups: &[GroupFrame], child: Placement) -> Placement {
    groups
        .iter()
        .rev()
        .fold(child, |placement, group| group.place(placement))
}

#[cfg(test)]
#[path = "pptx_group_frame_tests.rs"]
mod tests;
