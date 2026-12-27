//! How a DrawingML scene lights a surface, and the form `a:sp3d` gives a
//! shape's front.

use serde::{Deserialize, Serialize};

/// A direction in a shape's own axes: right, up and towards the viewer.
pub type Direction = [f64; 3];

/// One light of a rig, from a direction as seen from the shape.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Light {
    pub toward: Direction,
    pub diffuse: f64,
    /// The white it adds where the surface mirrors it at the viewer.
    pub gloss: f64,
}

/// `a:sp3d/@prstMaterial`, as far as it changes the light.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Material {
    #[default]
    WarmMatte,
    Matte,
    Plastic,
    Metal,
    DarkEdge,
    SoftEdge,
    Flat,
    SoftMetal,
    LegacyPlastic,
    LegacyMetal,
}

/// What light does to a colour: a share of it, plus white of 0 to 255.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shade {
    pub scale: f64,
    pub white: f64,
}

impl Shade {
    pub fn apply(self, channel: u8) -> u8 {
        (f64::from(channel) * self.scale + self.white)
            .clamp(0.0, 255.0)
            .round() as u8
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lighting {
    pub ambient: f64,
    pub lights: Vec<Light>,
    /// Where the camera stands.
    pub viewer: Direction,
    pub material: Material,
}

fn dot(a: Direction, b: Direction) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Lighting {
    /// How a surface facing `normal`, a unit vector, looks.
    ///
    /// Read off half balls of 27 rigs and 15 materials: each light is
    /// diffuse plus a Phong highlight of the eighth power, and a material
    /// changes the highlight's strength and width and the rim.
    pub fn shade(&self, normal: Direction) -> Shade {
        let (strength, power): (f64, i32) = match self.material {
            Material::WarmMatte => (1.0, 8),
            Material::Matte => (0.0, 8),
            Material::Plastic => (2.0, 12),
            Material::Metal => (4.8, 12),
            Material::DarkEdge | Material::SoftEdge => (2.7, 22),
            Material::Flat => (2.4, 32),
            Material::SoftMetal => (1.65, 8),
            Material::LegacyPlastic | Material::LegacyMetal => (3.2, 8),
        };
        let facing: f64 = dot(normal, self.viewer);
        let mut diffuse: f64 = self.ambient;
        let mut gloss: f64 = 0.0;
        for light in &self.lights {
            let share: f64 = dot(normal, light.toward);
            diffuse += light.diffuse * share.max(0.0);
            let mirrored: f64 = 2.0 * share * facing - dot(light.toward, self.viewer);
            gloss += light.gloss * mirrored.max(0.0).powi(power);
        }
        let diffuse: f64 = diffuse.max(0.0);
        let gloss: f64 = 255.0 * strength * gloss;
        let away: f64 = (1.0 - facing).clamp(0.0, 1.0);
        let rim: f64 = away.powi(4);
        match self.material {
            Material::Metal | Material::SoftEdge => Shade {
                scale: diffuse * (1.0 - rim),
                white: gloss + 255.0 * rim,
            },
            Material::DarkEdge => Shade {
                scale: diffuse * (1.0 - away * away),
                white: gloss * (1.0 - away * away),
            },
            Material::Flat => Shade {
                scale: 1.0 - rim,
                white: gloss,
            },
            // Its highlight takes the surface's colour.
            Material::LegacyMetal => Shade {
                scale: 0.74 * diffuse + gloss / 255.0,
                white: 0.0,
            },
            _ => Shade {
                scale: diffuse,
                white: gloss,
            },
        }
    }
}

/// `a:bevelT/@prst`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BevelShape {
    #[default]
    Circle,
    RelaxedInset,
    Slope,
    Cross,
    Angle,
    SoftRound,
    Convex,
    CoolSlant,
    Divot,
    Riblet,
    HardEdge,
    ArtDeco,
}

const PROFILE_STEPS: usize = 30;

impl BevelShape {
    pub fn from_preset(name: &str) -> Option<Self> {
        Some(match name {
            "circle" => Self::Circle,
            "relaxedInset" => Self::RelaxedInset,
            "slope" => Self::Slope,
            "cross" => Self::Cross,
            "angle" => Self::Angle,
            "softRound" => Self::SoftRound,
            "convex" => Self::Convex,
            "coolSlant" => Self::CoolSlant,
            "divot" => Self::Divot,
            "riblet" => Self::Riblet,
            "hardEdge" => Self::HardEdge,
            "artDeco" => Self::ArtDeco,
            _ => return None,
        })
    }

    /// The rise over the run of a bevel one wide and one high, from the
    /// outline inwards, measured in steps of a thirtieth.
    #[rustfmt::skip]
    fn slopes(self) -> &'static [f64; PROFILE_STEPS] {
        match self {
            Self::Circle => &[4.7, 3.0, 2.2, 1.9, 1.6, 1.4, 1.2, 1.1, 1.0, 0.9, 0.8, 0.8, 0.7, 0.7, 0.6, 0.5, 0.5, 0.5, 0.4, 0.4, 0.3, 0.3, 0.2, 0.2, 0.2, 0.1, 0.1, 0.1, 0.0, 0.0],
            Self::RelaxedInset => &[6.3, 3.6, 2.9, 2.2, 1.8, 1.6, 1.3, 1.2, 1.0, 0.9, 0.8, 0.8, 0.7, 0.6, 0.5, -1.2, -1.2, -1.2, -1.2, -1.1, -1.1, -1.0, -0.8, -0.7, -0.5, -0.4, -0.3, -0.2, -0.1, 0.0],
            Self::Slope => &[5.5, 5.0, 5.0, 4.9, 2.9, 1.4, 0.8, 0.4, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.1, -0.2, -0.4, -0.9, -1.6, -3.1, -5.0, -5.0, -5.0, -5.0, -2.1, -0.9, -0.4, -0.1],
            Self::Cross => &[1.4, 0.5, 0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, 0.6, 2.1, 1.4, 0.4, 0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            Self::Angle => &[1.0; PROFILE_STEPS],
            Self::SoftRound => &[9.9, 5.7, 4.1, 2.4, 0.2, -1.1, -1.6, -1.8, -1.8, -1.6, -1.5, -1.4, -1.2, -1.1, -1.0, -0.9, -0.8, -0.7, -0.6, -0.6, -0.5, -0.4, -0.4, -0.3, -0.3, -0.2, -0.2, -0.1, -0.1, 0.0],
            Self::Convex => &[1.2, 0.3, 0.1, 0.1, 0.1, 0.2, 0.3, 0.4, 0.4, 0.5, 0.6, 0.6, 0.7, 0.8, 0.8, 0.9, 1.0, 1.0, 1.1, 1.2, 1.3, 1.4, 1.5, 1.7, 1.9, 2.3, 3.7, 1.2, 0.3, 0.1],
            Self::CoolSlant => &[3.9, 2.9, 2.4, 2.3, 2.2, 2.2, 2.2, 2.1, 1.9, 1.4, 1.1, 0.8, 0.6, 0.4, 0.3, 0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            Self::Divot => &[5.3, 3.6, 2.9, 2.3, 2.0, 1.7, 1.4, 1.1, 1.0, 0.8, 0.7, 0.6, 0.5, 0.4, 0.3, 0.2, -0.8, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.8, 0.5, 0.2, 0.1, 0.0],
            Self::Riblet => &[4.2, 2.7, 2.1, 1.8, 1.6, 1.4, 1.3, 1.2, 1.2, 1.1, 1.0, 1.0, 0.9, 0.8, 0.8, 0.5, 0.4, 0.3, 0.2, 0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, 1.9, 0.3, 0.1],
            Self::HardEdge => &[6.0, 5.0, 5.0, 5.0, 5.0, 1.0, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.1, -1.2, -1.2, -0.8, -0.6, -0.4, -0.4, -0.3, -0.2, -0.1, -0.1, 0.0],
            Self::ArtDeco => &[3.0, 1.6, 1.1, 0.9, 0.7, 0.5, 0.4, 0.2, 0.1, 0.0, 4.1, 2.4, 1.8, 1.4, 1.2, 1.0, 0.9, 0.8, 0.7, 0.6, 0.5, 0.5, 0.4, 0.3, 0.3, 0.2, 0.2, 0.1, 0.1, 0.0],
        }
    }
}

/// `a:bevelT`, in points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bevel {
    pub width: f64,
    pub height: f64,
    pub shape: BevelShape,
}

impl Bevel {
    /// How steeply the front rises `inside` points in from its outline. A
    /// bevel wider than the shape is cut off, not drawn narrower.
    pub fn slope(&self, inside: f64) -> f64 {
        if self.width <= 0.0 || inside >= self.width {
            return 0.0;
        }
        let step: f64 = (inside / self.width).max(0.0) * PROFILE_STEPS as f64 - 0.5;
        let slopes = self.shape.slopes();
        let low: usize = (step.max(0.0) as usize).min(PROFILE_STEPS - 1);
        let along: f64 = (step - low as f64).clamp(0.0, 1.0);
        let high: usize = (low + 1).min(PROFILE_STEPS - 1);
        (slopes[low] * (1.0 - along) + slopes[high] * along) * self.height / self.width
    }
}

/// The sides of letters a camera sees from an angle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Depth {
    /// Where the back lies from the front, in points right and down.
    pub shift: (f64, f64),
    /// The colour of the sides, where it is not the letters' own.
    pub color: Option<[u8; 3]>,
}

/// The front of a shape or of text drawn as a lit solid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Relief {
    pub lighting: Lighting,
    pub bevel: Option<Bevel>,
    pub depth: Option<Depth>,
    /// `a:sp3d/@contourW` around the outline, and its colour.
    pub contour: Option<(f64, [u8; 3])>,
}
