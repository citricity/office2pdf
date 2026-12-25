//! The light rigs of `a:scene3d`, fitted to half balls PowerPoint exported.
//!
//! A rig stands still to the shape while the camera goes round it, except
//! under a legacy camera, which carries its rig with it. `a:lightRig/a:rot`
//! turns the rig the other way round; a rig without one is turned by its `dir`.

use crate::ir::{Direction, Light, Lighting, Material};

pub(super) type Rows = [[f64; 3]; 3];

/// The turn of a camera or a rig: `Rz(rev) · Rx(lat) · Ry(-lon)`.
pub(super) fn turn_rows((lat, lon, rev): (f64, f64, f64)) -> Rows {
    let (sin_a, cos_a) = lat.to_radians().sin_cos();
    let (sin_b, cos_b) = (-lon).to_radians().sin_cos();
    let (sin_c, cos_c) = rev.to_radians().sin_cos();
    // Rx(lat) · Ry(-lon)
    let tilted: Rows = [
        [cos_b, 0.0, sin_b],
        [sin_a * sin_b, cos_a, -sin_a * cos_b],
        [-cos_a * sin_b, sin_a, cos_a * cos_b],
    ];
    let turned = |k: usize| {
        (
            cos_c * tilted[0][k] - sin_c * tilted[1][k],
            sin_c * tilted[0][k] + cos_c * tilted[1][k],
        )
    };
    let (a, b, c) = (turned(0), turned(1), turned(2));
    [[a.0, b.0, c.0], [a.1, b.1, c.1], tilted[2]]
}

/// A direction before `rows` turned it.
fn turned_back(rows: &Rows, [x, y, z]: Direction) -> Direction {
    let column = |k: usize| rows[0][k] * x + rows[1][k] * y + rows[2][k] * z;
    [column(0), column(1), column(2)]
}

fn unit([x, y, z]: Direction) -> Direction {
    let length: f64 = (x * x + y * y + z * z).sqrt().max(1e-9);
    [x / length, y / length, z / length]
}

/// Ambient light, then each light's direction, diffuse strength and gloss.
type Rig = (f64, &'static [(Direction, f64, f64)]);

#[rustfmt::skip]
fn rig(name: &str) -> Rig {
    match name {
        "twoPt" => (0.25, &[([-0.410, -0.523, 0.747], 0.827, 0.243), ([0.232, 0.893, 0.386], 0.287, 0.084)]),
        "balanced" => (0.123, &[([0.345, 0.938, 0.042], 0.998, 0.288), ([0.766, -0.101, -0.635], 0.491, 0.144), ([-0.414, -0.527, 0.743], 1.045, 0.305)]),
        "contrasting" => (1.0, &[([-1.0, 0.0, 0.0], 0.0, 0.288), ([1.0, 0.0, 0.0], 0.0, 0.288)]),
        "glow" => (0.984, &[([1.0, 0.0, 0.0], 0.707, 0.201), ([-1.0, 0.0, 0.0], 1.004, 0.289)]),
        "harsh" => (0.271, &[([-0.676, -0.668, 0.312], 0.876, 0.254), ([-0.739, 0.590, 0.326], 0.876, 0.255)]),
        "soft" => (0.3182, &[([-0.049, -0.093, 0.994], 0.468, 0.0), ([-0.633, 0.774, -0.026], 0.249, 0.0), ([0.987, 0.162, 0.011], 0.240, 0.0), ([0.368, 0.898, -0.241], 0.230, 0.0), ([0.253, 0.704, 0.663], 0.212, 0.230)]),
        "brightRoom" => (1.064, &[([0.206, 0.891, -0.405], 0.328, 0.0), ([-0.253, -0.882, -0.398], 0.315, 0.0), ([0.983, -0.081, -0.164], 0.743, 0.0), ([-0.190, -0.827, 0.530], 0.0, 0.289), ([-0.995, 0.031, -0.097], 1.221, 0.0)]),
        "morning" => (0.0, &[([-0.729, -0.659, 0.185], 0.624, 0.187), ([-0.458, 0.278, 0.845], 0.444, 0.0), ([0.969, 0.180, -0.166], 0.837, 0.243), ([-0.623, -0.669, 0.406], 0.872, 0.0)]),
        "flat" => (1.0, &[([-0.733, -0.658, 0.174], 0.0, 1.127), ([0.866, -0.002, -0.500], 0.0, 0.743), ([-0.165, 0.955, 0.248], 0.0, 0.235)]),
        "legacyFlat1" => (0.581, &[([0.0, 0.0, 1.0], 0.875, 0.171)]),
        "legacyFlat2" => (0.494, &[([0.841, -0.011, 0.540], 0.333, 0.0), ([-0.629, 0.770, 0.107], 0.551, 0.160)]),
        "legacyFlat3" => (0.646, &[([0.999, 0.003, -0.047], 0.258, 0.0), ([-0.957, 0.004, 0.291], 0.294, 0.158)]),
        "legacyFlat4" => (0.496, &[([0.843, 0.011, 0.537], 0.332, 0.0), ([-0.628, -0.771, 0.109], 0.548, 0.160)]),
        "legacyNormal1" => (0.327, &[([0.0, 0.0, 1.0], 0.853, 0.197)]),
        "legacyNormal2" => (0.269, &[([-0.666, 0.736, 0.124], 0.648, 0.192), ([0.839, -0.005, 0.543], 0.209, 0.0)]),
        "legacyNormal3" => (0.361, &[([1.0, 0.005, -0.027], 0.164, 0.0), ([-0.970, -0.003, 0.242], 0.488, 0.189)]),
        "legacyNormal4" => (0.271, &[([-0.663, -0.739, 0.120], 0.648, 0.192), ([0.844, 0.003, 0.536], 0.208, 0.0)]),
        "legacyHarsh1" => (0.04, &[([0.0, 0.0, 1.0], 1.020, 0.232)]),
        "legacyHarsh2" => (0.044, &[([-0.703, 0.698, 0.140], 0.797, 0.230), ([0.980, -0.010, 0.201], 0.222, 0.0)]),
        "legacyHarsh3" => (0.049, &[([0.978, 0.0, 0.208], 0.215, 0.0), ([-0.981, 0.0, 0.195], 0.795, 0.226)]),
        "legacyHarsh4" => (0.043, &[([0.977, 0.013, 0.214], 0.220, 0.0), ([-0.699, -0.701, 0.139], 0.800, 0.230)]),
        // `threePt`, and the coloured rigs nobody has asked for yet.
        _ => (0.0, &[([-0.281, -0.565, -0.776], 0.994, 0.289), ([0.244, -0.848, 0.470], 0.497, 0.142), ([-0.271, 0.650, 0.710], 1.133, 0.329)]),
    }
}

/// How a scene lights a shape, in the shape's own axes.
///
/// `towards_camera` is the direction the camera looks from in its own axes,
/// and `carried` is the turn a legacy camera takes its lights through: all of
/// its own but the revolution.
pub(super) fn lighting(
    name: &str,
    rig_turn: (f64, f64, f64),
    camera: &Rows,
    towards_camera: Direction,
    carried: Option<&Rows>,
    material: Material,
) -> Lighting {
    let (ambient, lights) = rig(name);
    let rig_rows: Rows = turn_rows(rig_turn);
    let lights: Vec<Light> = lights
        .iter()
        .map(|&(toward, diffuse, gloss)| {
            let placed: Direction = turned_back(&rig_rows, unit(toward));
            Light {
                toward: carried.map_or(placed, |rows| turned_back(rows, placed)),
                diffuse,
                gloss,
            }
        })
        .collect();
    Lighting {
        ambient,
        lights,
        viewer: turned_back(camera, unit(towards_camera)),
        material,
    }
}

pub(super) fn material(preset: &str) -> Material {
    match preset {
        "matte" | "legacyMatte" => Material::Matte,
        "plastic" => Material::Plastic,
        "metal" => Material::Metal,
        "dkEdge" => Material::DarkEdge,
        "softEdge" => Material::SoftEdge,
        "flat" => Material::Flat,
        "softmetal" => Material::SoftMetal,
        "legacyPlastic" => Material::LegacyPlastic,
        "legacyMetal" => Material::LegacyMetal,
        _ => Material::WarmMatte,
    }
}
