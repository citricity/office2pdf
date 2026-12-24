//! What DrawingML's `a:effectLst` draws around, under and over a shape, a
//! picture or a run of text.

use serde::{Deserialize, Serialize};

use super::{Color, FixedElement, Relief, Shadow};

/// How a shadow or a reflection is laid out from what casts it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EffectPose {
    /// Distance from the source in points.
    pub distance: f64,
    /// Direction of that distance in degrees, clockwise from the right.
    pub direction_deg: f64,
    /// `sx` and `sy`; a reflection's `sy` is negative.
    pub scale: (f64, f64),
    /// `kx` and `ky`.
    pub skew_deg: (f64, f64),
    /// The point `algn` keeps in place, as shares of the source's box.
    pub anchor: (f64, f64),
    /// Whether all of this turns with the shape (`rotWithShape`).
    pub turns_with_shape: bool,
}

/// `a:outerShdw` or `a:innerShdw`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EffectShadow {
    pub blur_radius: f64,
    pub color: [u8; 3],
    pub opacity: f64,
    pub pose: EffectPose,
}

/// `a:glow`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Glow {
    pub radius: f64,
    pub color: [u8; 3],
    pub opacity: f64,
}

/// `a:reflection`. It fades from `start` to `end`, each an opacity and how far
/// down the source it holds, as a share of its height.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Reflection {
    pub blur_radius: f64,
    pub start: (f64, f64),
    pub end: (f64, f64),
    pub pose: EffectPose,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Effects {
    pub outer_shadow: Option<EffectShadow>,
    pub inner_shadow: Option<EffectShadow>,
    pub glow: Option<Glow>,
    pub reflection: Option<Reflection>,
    /// `a:softEdge/@rad` in points.
    pub soft_edge: Option<f64>,
    /// The form `a:sp3d` gives the front, which is drawn over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief: Option<Relief>,
}

impl Effects {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The outer shadow as if it were only moved and blurred.
    pub fn unposed_shadow(&self) -> Option<Shadow> {
        self.outer_shadow.map(|shadow| Shadow {
            blur_radius: shadow.blur_radius,
            distance: shadow.pose.distance,
            direction: shadow.pose.direction_deg,
            color: Color::new(shadow.color[0], shadow.color[1], shadow.color[2]),
            opacity: shadow.opacity,
        })
    }

    /// The outer shadow, where it is all there is and only moved and blurred.
    pub fn plain_shadow(&self) -> Option<Shadow> {
        let shadow: EffectShadow = self.outer_shadow?;
        let alone = Self {
            outer_shadow: Some(shadow),
            ..Self::default()
        };
        let is_plain: bool =
            *self == alone && shadow.pose.scale == (1.0, 1.0) && shadow.pose.skew_deg == (0.0, 0.0);
        self.unposed_shadow().filter(|_| is_plain)
    }
}

/// A shape or picture with effects a plain [`Shadow`] cannot describe. The
/// elements' positions count from this element's own.
#[derive(Debug, Clone)]
pub struct EffectedElement {
    /// The shape itself.
    pub body: Vec<FixedElement>,
    /// Its text, which neither glows nor softens with it.
    pub text: Vec<FixedElement>,
    /// Whether the text casts the shape's shadow, as it does where no fill
    /// hides that.
    pub text_casts: bool,
    pub effects: Effects,
    /// The shape's clockwise turn about the element's centre.
    pub rotation_deg: f64,
}
