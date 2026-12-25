use std::fmt::Write;

use super::shadow_outline::{CornerReach, OffsetCorner, arc_beziers, offset_ring};
use super::*;
use crate::ir::Subpath;

type Point = (f64, f64);

pub(super) fn generate_shape(
    out: &mut String,
    shape: &Shape,
    width: f64,
    height: f64,
    ctx: &mut GenCtx,
) {
    // A line without paint is nothing, and Typst's `line` and `curve` of open
    // paths take no `none` for it.
    let is_open_path = matches!(
        shape.kind,
        ShapeKind::Line { .. } | ShapeKind::Polyline { .. }
    );
    if is_open_path && (shape.stroke.as_ref()).is_some_and(|s| s.style == BorderLineStyle::None) {
        return;
    }
    // Render shadow as offset duplicate before main shape
    if let Some(shadow) = &shape.shadow {
        write_shadow_shape(out, shape, width, height, shadow, ctx);
    }

    let use_typst_rotation = shape.rotation_deg.is_some()
        && !matches!(
            shape.kind,
            ShapeKind::Line { .. } | ShapeKind::Polyline { .. }
        );
    if let Some(deg) = shape.rotation_deg.filter(|_| use_typst_rotation) {
        let (dx, dy): (f64, f64) = centre_pivot_shift(width, height, deg, false, false);
        let _ = write!(
            out,
            "#move(dx: {}pt, dy: {}pt)[#rotate({}deg, origin: top + left, reflow: false)[",
            format_f64(dx),
            format_f64(dy),
            format_f64(deg)
        );
    }

    let without_gradient: Option<Shape> = shape
        .gradient_fill
        .as_ref()
        .filter(|_| shape.pattern_fill.is_none())
        .and_then(|gradient| {
            let path = gradient.path.as_ref()?;
            super::path_gradients::write_path_gradient(
                out,
                gradient,
                path,
                &shape.kind,
                (width, height),
                shape.opacity,
            );
            Some(Shape {
                fill: None,
                gradient_fill: None,
                ..shape.clone()
            })
        });
    let shape: &Shape = without_gradient.as_ref().unwrap_or(shape);
    // A line's points are turned here, not on the page, so its paint has to be.
    let turned: Option<Shape> = (!use_typst_rotation)
        .then_some(shape.rotation_deg)
        .flatten()
        .zip(shape.stroke_gradient.as_deref())
        .map(|(degrees, gradient)| Shape {
            stroke_gradient: Some(Box::new(GradientFill {
                angle: (gradient.angle + degrees).rem_euclid(360.0),
                ..gradient.clone()
            })),
            ..shape.clone()
        });
    let shape: &Shape = turned.as_ref().unwrap_or(shape);

    match &shape.kind {
        // The corners carry no dash of their own, so where the dashes start
        // shows: at the bottom left, running right.
        ShapeKind::Rectangle if shape.stroke.as_ref().is_some_and(is_dashed) => {
            let corners = vec![(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)];
            let outline = Subpath::closed_outline(corners);
            write_subpath_curve(out, shape, width, height, &[outline]);
        }
        ShapeKind::Rectangle => {
            out.push_str("#rect(");
            write_shape_params(out, shape, width, height);
            out.push_str(")\n");
        }
        ShapeKind::Ellipse => {
            out.push_str("#ellipse(");
            write_shape_params(out, shape, width, height);
            out.push_str(")\n");
        }
        ShapeKind::Line {
            x1,
            y1,
            x2,
            y2,
            head_end,
            tail_end,
        } => {
            let ((start_x, start_y), (end_x, end_y)) =
                rotated_line_points(*x1, *y1, *x2, *y2, width, height, shape.rotation_deg);
            if is_sized(head_end) || is_sized(tail_end) {
                super::line_ends::write_line_with_ends(
                    out,
                    &shape.stroke,
                    shape.stroke_opacity,
                    shape.stroke_gradient.as_deref(),
                    &[(start_x, start_y), (end_x, end_y)],
                    *head_end,
                    *tail_end,
                );
                return;
            }
            let has_arrowheads: bool = *tail_end != ArrowHead::None || *head_end != ArrowHead::None;
            // When arrowheads follow the line, wrap everything in #place()
            // so that Typst overlays them at the same origin instead of
            // stacking sequentially.
            if has_arrowheads {
                out.push_str("#place(top + left)[");
            }
            out.push_str("#line(");
            let _ = write!(
                out,
                "start: ({}pt, {}pt), end: ({}pt, {}pt)",
                format_f64(start_x),
                format_f64(start_y),
                format_f64(end_x),
                format_f64(end_y),
            );
            write_outline(out, shape);
            out.push_str(")\n");
            if has_arrowheads {
                out.push_str("]\n");
            }
            if *tail_end != ArrowHead::None {
                write_arrowhead_at(
                    out,
                    &shape.stroke,
                    shape.stroke_opacity,
                    (start_x, start_y),
                    (end_x, end_y),
                );
            }
            if *head_end != ArrowHead::None {
                write_arrowhead_at(
                    out,
                    &shape.stroke,
                    shape.stroke_opacity,
                    (end_x, end_y),
                    (start_x, start_y),
                );
            }
        }
        ShapeKind::Polyline {
            points,
            head_end,
            tail_end,
        } => {
            let rotated_points: Vec<(f64, f64)> =
                rotate_points(points, width, height, shape.rotation_deg);
            if is_sized(head_end) || is_sized(tail_end) {
                super::line_ends::write_line_with_ends(
                    out,
                    &shape.stroke,
                    shape.stroke_opacity,
                    shape.stroke_gradient.as_deref(),
                    &rotated_points,
                    *head_end,
                    *tail_end,
                );
                return;
            }
            if shape.stroke_gradient.is_some() {
                // As one curve, or a gradient would start again on each segment.
                super::line_ends::write_line_with_ends(
                    out,
                    &shape.stroke,
                    shape.stroke_opacity,
                    shape.stroke_gradient.as_deref(),
                    &rotated_points,
                    ArrowHead::None,
                    ArrowHead::None,
                );
            } else {
                write_polyline(out, &shape.stroke, shape.stroke_opacity, &rotated_points);
            }
            if rotated_points.len() >= 2 {
                if *tail_end != ArrowHead::None {
                    let last = rotated_points[rotated_points.len() - 1];
                    let second_last = rotated_points[rotated_points.len() - 2];
                    write_arrowhead_at(out, &shape.stroke, shape.stroke_opacity, second_last, last);
                }
                if *head_end != ArrowHead::None {
                    let first = rotated_points[0];
                    let second = rotated_points[1];
                    write_arrowhead_at(out, &shape.stroke, shape.stroke_opacity, second, first);
                }
            }
        }
        ShapeKind::RoundedRectangle { radius_fraction }
            if casting_stroke(&shape.stroke).is_some() && *radius_fraction > 0.0 =>
        {
            let radius: f64 = radius_fraction * width.min(height);
            out.push_str("#curve(");
            write_rounded_outline(out, (0.0, 0.0), (width, height), radius);
            write_shape_paint(out, shape);
            out.push_str(")\n");
        }
        ShapeKind::RoundedRectangle { radius_fraction } => {
            let radius = radius_fraction * width.min(height);
            out.push_str("#rect(");
            write_shape_params(out, shape, width, height);
            let _ = write!(out, ", radius: {}pt", format_f64(radius));
            out.push_str(")\n");
        }
        ShapeKind::Polygon { vertices } => {
            write_polygon(out, shape, width, height, vertices);
        }
        ShapeKind::Path { subpaths } => {
            write_subpath_curve(out, shape, width, height, subpaths);
        }
    }

    if use_typst_rotation {
        out.push_str("]]\n");
    }
}

fn is_sized(end: &ArrowHead) -> bool {
    matches!(end, ArrowHead::Sized(_))
}

fn rotated_line_points(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    width: f64,
    height: f64,
    rotation_deg: Option<f64>,
) -> ((f64, f64), (f64, f64)) {
    (
        rotate_point((x1, y1), width, height, rotation_deg),
        rotate_point((x2, y2), width, height, rotation_deg),
    )
}

fn rotate_points(
    points: &[(f64, f64)],
    width: f64,
    height: f64,
    rotation_deg: Option<f64>,
) -> Vec<(f64, f64)> {
    points
        .iter()
        .copied()
        .map(|point| rotate_point(point, width, height, rotation_deg))
        .collect()
}

fn rotate_point(
    point: (f64, f64),
    width: f64,
    height: f64,
    rotation_deg: Option<f64>,
) -> (f64, f64) {
    let Some(rotation_deg) = rotation_deg else {
        return point;
    };

    if rotation_deg.abs() < 0.001 {
        return point;
    }

    let angle_rad = rotation_deg.to_radians();
    let cos_theta = angle_rad.cos();
    let sin_theta = angle_rad.sin();
    let center_x = width / 2.0;
    let center_y = height / 2.0;
    let delta_x = point.0 - center_x;
    let delta_y = point.1 - center_y;

    (
        center_x + delta_x * cos_theta - delta_y * sin_theta,
        center_y + delta_x * sin_theta + delta_y * cos_theta,
    )
}

/// The blur's standard deviation as a fraction of `blurRad`: PowerPoint
/// treats the declared radius as the blur's full 3-sigma extent. A
/// one-factor probe over native exports at blur 1/3.15/6.3/12.6/18.9pt
/// fit the flattened shadow bitmap's ramp — a Gaussian CDF centred on
/// the shadow silhouette — at sigma/blurRad 0.331–0.345 on every edge
/// (issue #784, tightening #390's coarser 0.23–0.35 reading whose 0.3
/// midpoint cut the ramp's reach and density about 10% short).
const SHADOW_BLUR_SIGMA_PER_RADIUS: f64 = 1.0 / 3.0;

/// How far the filtered SVG follows the Gaussian tail, in sigma units.
///
/// At 2.6 sigma the one-sided tail is below 0.5%, so clipping the generated
/// asset there preserves the visible reach PowerPoint exports without giving
/// each shadow an unbounded bitmap (issues #662, #1309).
pub(super) const SHADOW_BLUR_EXTENT_SIGMA: f64 = 2.6;

/// The blur's standard deviation in points, zero for a crisp shadow.
pub(super) fn shadow_blur_sigma(shadow: &Shadow) -> f64 {
    (SHADOW_BLUR_SIGMA_PER_RADIUS * shadow.blur_radius).max(0.0)
}

pub(super) fn shadow_alpha(shadow: &Shadow) -> u8 {
    (shadow.opacity.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// How far an outline pushes the shadow's silhouette past the fill path.
///
/// PowerPoint casts an `a:outerShdw` from the *stroked* shape — the fill path
/// grown by half the line width, since a stroke straddles its path — and only
/// then offsets it by `dist`. Measured against a native macOS PowerPoint
/// export of `customGeo.pptx` page 46: the title banner's fill path is
/// x [60, 672], y [36, 113.75] under a 3pt outline, and the export's
/// flattened shadow bitmap puts its half-alpha silhouette at x [58.44,
/// 673.56], y [36.00, 116.88] — fill outset by 1.5pt, then `dist` 1.57pt
/// down, agreeing on every edge to within 0.09pt (issue #1057).
///
/// Casting from the fill path alone left the whole ramp a half-width short on
/// every side, which a light outline then covered at its densest — the same
/// defect that read as the banner's outer white edge going missing (#1044).
pub(super) fn shadow_outline_outset(stroke: &Option<BorderSide>) -> f64 {
    stroke
        .as_ref()
        .filter(|stroke| stroke.style != BorderLineStyle::None)
        .map_or(0.0, |stroke| (stroke.width / 2.0).max(0.0))
}

/// The corner radius a square-cornered fill path's shadow silhouette carries.
///
/// The silhouette is cast from the *stroked* shape (#1057), so it turns each
/// corner the way the outline's `a:ln` join does. DrawingML's default is
/// `a:round` (#1090), whose arc has the stroke's half-width as its radius and
/// is centred on the fill path's corner — exactly the arc a `#rect` grown by
/// that half-width and given that radius draws. `a:miter` instead runs the
/// stroke out to a point that already lies on the grown box's own corner, so
/// it contributes no arc.
///
/// `a:bevel` chamfers the corner. The chamfer's two ends are the round join's
/// two tangent points, so that arc is the closest circle `#rect`'s single
/// `radius` can spell: it sits outside the true chamfer by at most
/// `(2 - sqrt(2)) / 4` of the line width, against the `sqrt(2) / 4` a square
/// corner overshoots it by.
///
/// Distinct from [`shadow_outline_outset`], which is how far the outline
/// pushes every edge out: a mitred 3pt outline still grows the silhouette by
/// 1.5pt a side while leaving its corners square.
pub(super) fn shadow_silhouette_corner_radius(stroke: &Option<BorderSide>) -> f64 {
    stroke
        .as_ref()
        .filter(|stroke| stroke.style != BorderLineStyle::None)
        .filter(|stroke| stroke.join != LineJoin::Miter)
        .map_or(0.0, |stroke| (stroke.width / 2.0).max(0.0))
}

/// How strongly each of a shape's own paints casts its outer shadow.
///
/// PowerPoint casts an `a:outerShdw` from what the shape actually paints: the
/// fill and the outline, each at its own alpha, composited before the blur.
/// One-factor native probes of #2158's rectangle (35% shadow, 7pt outline)
/// flatten the shadow to a bitmap reading 89/255 under an opaque fill, 45
/// under a 50% fill, 0 inside a `noFill` or alpha-0 fill (a ring under the
/// outline alone), 45 under a 50% outline, and 66 where a 50% outline overlaps
/// a 50% fill — `1 - 0.5 * 0.5` of the opaque 89.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ShadowSource {
    /// Alpha of the fill, zero when the shape paints none.
    fill_alpha: f64,
    /// Alpha of the outline, where the shape has one.
    stroke_alpha: f64,
}

impl ShadowSource {
    /// A picture: its pixels and its frame both cast at full strength.
    pub(super) const OPAQUE: Self = Self {
        fill_alpha: 1.0,
        stroke_alpha: 1.0,
    };

    fn of_shape(shape: &Shape) -> Self {
        let fill_alpha: f64 = if shape.pattern_fill.is_some() {
            // The pattern writer paints both its colours opaque.
            1.0
        } else if shape.gradient_fill.is_some() || shape.fill.is_some() {
            shape.opacity.unwrap_or(1.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Self {
            fill_alpha,
            stroke_alpha: shape.stroke_opacity.unwrap_or(1.0).clamp(0.0, 1.0),
        }
    }

    /// Whether the shape's silhouette is cast solid, the case the crisp
    /// filled-copy renderer draws.
    fn is_solid(self, stroke: &Option<BorderSide>) -> bool {
        self.fill_alpha >= 1.0 && (casting_stroke(stroke).is_none() || self.stroke_alpha >= 1.0)
    }
}

/// The outline that paints, if any.
fn casting_stroke(stroke: &Option<BorderSide>) -> Option<&BorderSide> {
    stroke
        .as_ref()
        .filter(|stroke| stroke.style != BorderLineStyle::None && stroke.width > 0.0)
}

/// A corner arc can never bite deeper than half the box it turns; Typst would
/// clamp it anyway.
pub(super) fn clamp_ring_corner_radius(radius: f64, width: f64, height: f64) -> f64 {
    radius.clamp(0.0, 0.5 * width.min(height))
}

/// Render a shadow before the shape it sits under.
fn write_shadow_shape(
    out: &mut String,
    shape: &Shape,
    width: f64,
    height: f64,
    shadow: &Shadow,
    ctx: &mut GenCtx,
) {
    if matches!(
        shape.kind,
        ShapeKind::Line { .. } | ShapeKind::Polyline { .. }
    ) {
        // Lines don't have meaningful shadows; skip
        return;
    }
    let dir_rad = shadow.direction.to_radians();
    let dx = shadow.distance * dir_rad.cos();
    let dy = shadow.distance * dir_rad.sin();
    let outline_outset: f64 = shadow_outline_outset(&shape.stroke);
    let source: ShadowSource = ShadowSource::of_shape(shape);
    if shadow.blur_radius <= 0.0 && source.fill_alpha <= 0.0 {
        // An unfilled shape's crisp shadow is its outline alone, one paint,
        // so it stays a plain vector stroke (issue #2158).
        write_crisp_outline_shadow(out, shape, width, height, shadow, source, (dx, dy), ctx);
        return;
    }
    // A blurred shadow, or one whose fill and outline must composite at
    // different alphas, takes the generated SVG (issue #2158).
    if shadow.blur_radius > 0.0 || !source.is_solid(&shape.stroke) {
        write_blurred_shadow_asset(
            out,
            ctx,
            &shape.kind,
            (width, height),
            &shape.stroke,
            shadow,
            source,
            (dx, dy),
        );
        return;
    }
    let silhouette_radius: f64 = shadow_silhouette_corner_radius(&shape.stroke);
    // A polygon and a custom geometry both cast the shadow of their own
    // outline, so both take the same silhouette: closed rings in the shape's
    // frame, each offset rather than scaled (issue #1206).
    let outline_rings: Option<Vec<OutlineRing>> = shadow_outline_rings(&shape.kind, width, height);

    let alpha: u8 = shadow_alpha(shadow);
    {
        let expansion = outline_outset;
        if let Some(rings) = &outline_rings {
            if !rings.is_empty() {
                write_offset_ring_layer(
                    out,
                    rings,
                    RingGeometry {
                        expansion,
                        silhouette_radius,
                    },
                    shadow,
                    alpha,
                    (dx, dy),
                );
            }
            if let ShapeKind::Path { subpaths } = &shape.kind {
                write_crisp_path_stroke_shadow(
                    out,
                    subpaths,
                    (width, height),
                    &shape.stroke,
                    shadow,
                    CastSubpaths::OpenOnly,
                    1.0,
                    (dx, dy),
                );
            }
            return;
        }
        let layer_width = (width + 2.0 * expansion).max(0.0);
        let layer_height = (height + 2.0 * expansion).max(0.0);
        let _ = write!(
            out,
            "#place(top + left, dx: {}pt, dy: {}pt)[",
            format_f64(dx - expansion),
            format_f64(dy - expansion),
        );
        match &shape.kind {
            ShapeKind::RoundedRectangle { radius_fraction } => {
                // The outline's join cannot square a corner the fill path
                // already curves, so the silhouette's arc is the shape's own
                // plus the half-width the stroke adds (#1057).
                let silhouette_arc: f64 = radius_fraction * width.min(height) + outline_outset;
                let radius =
                    clamp_ring_corner_radius(silhouette_arc.max(0.0), layer_width, layer_height);
                let _ = write!(
                    out,
                    "#rect(width: {}pt, height: {}pt, radius: {}pt, fill: rgb({}, {}, {}, {}))",
                    format_f64(layer_width),
                    format_f64(layer_height),
                    format_f64(radius),
                    shadow.color.r,
                    shadow.color.g,
                    shadow.color.b,
                    alpha,
                );
            }
            ShapeKind::Rectangle => {
                let radius: f64 =
                    clamp_ring_corner_radius(silhouette_radius.max(0.0), layer_width, layer_height);
                let _ = write!(
                    out,
                    "#rect(width: {}pt, height: {}pt, radius: {}pt, fill: rgb({}, {}, {}, {}))",
                    format_f64(layer_width),
                    format_f64(layer_height),
                    format_f64(radius),
                    shadow.color.r,
                    shadow.color.g,
                    shadow.color.b,
                    alpha,
                );
            }
            // An ellipse has no corner for a join to turn, so its silhouette
            // is the shape scaled by the expansion on both axes.
            ShapeKind::Ellipse => {
                let _ = write!(
                    out,
                    "#ellipse(width: {}pt, height: {}pt, fill: rgb({}, {}, {}, {}))",
                    format_f64(layer_width),
                    format_f64(layer_height),
                    shadow.color.r,
                    shadow.color.g,
                    shadow.color.b,
                    alpha,
                );
            }
            // Polygon, Path and Line are handled above; any future variants
            // gracefully skip the shadow rather than panicking.
            _ => {}
        }
        out.push_str("]\n");
    }
}

/// Write the crisp shadow of a shape that paints no fill: an offset copy of
/// its outline in the shadow colour, at the outline's alpha.
#[allow(clippy::too_many_arguments)]
fn write_crisp_outline_shadow(
    out: &mut String,
    shape: &Shape,
    width: f64,
    height: f64,
    shadow: &Shadow,
    source: ShadowSource,
    offset: (f64, f64),
    ctx: &mut GenCtx,
) {
    let Some(stroke) = casting_stroke(&shape.stroke).filter(|_| source.stroke_alpha > 0.0) else {
        return;
    };
    if let ShapeKind::Path { subpaths } = &shape.kind {
        write_crisp_path_stroke_shadow(
            out,
            subpaths,
            (width, height),
            &shape.stroke,
            shadow,
            CastSubpaths::All,
            source.stroke_alpha,
            offset,
        );
        return;
    }
    let outline = Shape {
        kind: shape.kind.clone(),
        fill: None,
        gradient_fill: None,
        pattern_fill: None,
        stroke: Some(BorderSide {
            color: shadow.color,
            ..stroke.clone()
        }),
        rotation_deg: None,
        opacity: None,
        stroke_opacity: Some(shadow.opacity.clamp(0.0, 1.0) * source.stroke_alpha),
        stroke_gradient: None,
        shadow: None,
    };
    let _ = write!(
        out,
        "#place(top + left, dx: {}pt, dy: {}pt)[",
        format_f64(offset.0),
        format_f64(offset.1),
    );
    generate_shape(out, &outline, width, height, ctx);
    out.push_str("]\n");
}

/// Which subpaths of a custom geometry cast a stroked crisp shadow.
#[derive(Clone, Copy, PartialEq)]
enum CastSubpaths {
    /// Only the open ones: a filled shape's closed rings already cast the
    /// filled silhouette.
    OpenOnly,
    /// Every one: an unfilled shape casts its whole outline (issue #2158).
    All,
}

/// Write the offset stroke cast by a custom geometry's subpaths.
///
/// Typst closes an open curve for filling, so this copy deliberately has no
/// fill and retains the source line's width, dash, and join. That leaves an
/// elbow connector open while painting the grey band PowerPoint places under
/// each of its legs (issues #1205, #1305). `stroke_alpha` is the outline's
/// own paint alpha, which scales the shadow it casts.
#[allow(clippy::too_many_arguments)]
fn write_crisp_path_stroke_shadow(
    out: &mut String,
    subpaths: &[Subpath],
    size: (f64, f64),
    stroke: &Option<BorderSide>,
    shadow: &Shadow,
    cast: CastSubpaths,
    stroke_alpha: f64,
    offset: (f64, f64),
) {
    let (width, height): (f64, f64) = size;
    let Some(stroke) = casting_stroke(stroke) else {
        return;
    };
    let casts = |subpath: &&Subpath| -> bool {
        subpath.vertices.len() >= 2 && (cast == CastSubpaths::All || !subpath.closed)
    };
    if !subpaths.iter().any(|subpath| casts(&subpath)) {
        return;
    }

    let alpha: f64 = shadow.opacity.clamp(0.0, 1.0) * stroke_alpha;
    let paint: String = rgb_with_alpha(&shadow.color, opacity_byte(alpha));
    let _ = write!(
        out,
        "#place(top + left, dx: {}pt, dy: {}pt)[#curve(stroke: {}",
        format_f64(offset.0),
        format_f64(offset.1),
        drawingml_stroke_value_with_paint(stroke, &paint),
    );
    for subpath in subpaths.iter().filter(casts) {
        write_curve_subpath(out, width, height, subpath);
    }
    out.push_str(")]\n");
}

/// Write one filtered SVG whose alpha is the silhouette convolved with a
/// Gaussian. The filter is drawn at four samples per point, so the PDF
/// receives a continuous 288-DPI ramp instead of one flat alpha plateau per
/// duplicate (issue #1309). A native PDF compilation draws it ahead of the
/// PDF writer (`render::shadow_raster`), which is why a blurred shadow's
/// asset takes the `.shadow` extension; elsewhere Typst's PDF writer
/// (0.14 and 0.15 alike) draws the SVG's filter itself at the same density.
///
/// The silhouette is what the shape paints, each paint at its own alpha
/// (`source`), composited inside the group before the filter sees it. A crisp
/// shadow (`blurRad` 0) takes the same SVG without the filter, as a plain
/// `.svg` asset.
#[allow(clippy::too_many_arguments)]
pub(super) fn write_blurred_shadow_asset(
    out: &mut String,
    ctx: &mut GenCtx,
    kind: &ShapeKind,
    size: (f64, f64),
    stroke: &Option<BorderSide>,
    shadow: &Shadow,
    source: ShadowSource,
    offset: (f64, f64),
) {
    let (width, height): (f64, f64) = size;
    let sigma: f64 = shadow_blur_sigma(shadow);
    let source_stroke: Option<&BorderSide> =
        casting_stroke(stroke).filter(|_| source.stroke_alpha > 0.0);
    if source.fill_alpha <= 0.0 && source_stroke.is_none() {
        // Nothing painted, so nothing to cast.
        return;
    }
    let source_outset: f64 = source_stroke.map_or(0.0, |stroke| {
        let half_width: f64 = stroke.width / 2.0;
        if stroke.join == LineJoin::Miter {
            // SVG's default miter limit can carry an acute join beyond
            // the half-width reached by round and bevel joins. Extra
            // transparent canvas prevents that source from being clipped
            // before the Gaussian filter sees it.
            4.0 * stroke.width
        } else {
            half_width
        }
    });
    let reach: f64 = SHADOW_BLUR_EXTENT_SIGMA * sigma;
    let padding: f64 = source_outset + reach;
    let asset_width: f64 = width + 2.0 * padding;
    let asset_height: f64 = height + 2.0 * padding;
    if !(asset_width.is_finite()
        && asset_height.is_finite()
        && asset_width > 0.0
        && asset_height > 0.0)
    {
        return;
    }

    let Some(body) = shadow_svg_body(kind, width, height, padding, source_stroke.is_some()) else {
        return;
    };
    let opacity: f64 = shadow.opacity.clamp(0.0, 1.0);
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">",
        format_f64(asset_width),
        format_f64(asset_height),
        format_f64(asset_width),
        format_f64(asset_height),
    );
    if sigma > 0.0 {
        let _ = write!(
            svg,
            "<defs><filter id=\"blur\" filterUnits=\"userSpaceOnUse\" x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" color-interpolation-filters=\"sRGB\"><feGaussianBlur stdDeviation=\"{}\"/></filter></defs><g filter=\"url(#blur)\"",
            format_f64(asset_width),
            format_f64(asset_height),
            format_f64(sigma),
        );
    } else {
        svg.push_str("<g");
    }
    let _ = write!(svg, " opacity=\"{}\"", format_f64(opacity));
    if source.fill_alpha > 0.0 {
        let _ = write!(
            svg,
            " fill=\"rgb({}, {}, {})\"",
            shadow.color.r, shadow.color.g, shadow.color.b,
        );
        if source.fill_alpha < 1.0 {
            let _ = write!(svg, " fill-opacity=\"{}\"", format_f64(source.fill_alpha));
        }
    } else {
        svg.push_str(" fill=\"none\"");
    }
    if let Some(stroke) = source_stroke {
        let join = match stroke.join {
            LineJoin::Round => "round",
            LineJoin::Bevel => "bevel",
            LineJoin::Miter => "miter",
        };
        let _ = write!(
            svg,
            " stroke=\"rgb({}, {}, {})\" stroke-width=\"{}\" stroke-linejoin=\"{}\"",
            shadow.color.r,
            shadow.color.g,
            shadow.color.b,
            format_f64(stroke.width.max(0.0)),
            join,
        );
        if source.stroke_alpha < 1.0 {
            let _ = write!(
                svg,
                " stroke-opacity=\"{}\"",
                format_f64(source.stroke_alpha)
            );
        }
    } else {
        svg.push_str(" stroke=\"none\"");
    }
    svg.push('>');
    svg.push_str(&body);
    svg.push_str("</g></svg>");

    // A drawn bitmap is a whole number of samples each way, so its shape can
    // differ slightly from the box's. Typst's default fit would grow it past
    // the box to keep that shape; stretching seats it on the box exactly, as
    // the SVG sits.
    let (path, fit): (String, &str) = if sigma > 0.0 {
        (
            ctx.add_blurred_shadow_svg(svg.into_bytes()),
            ", fit: \"stretch\"",
        )
    } else {
        (ctx.add_generated_svg(svg.into_bytes()), "")
    };
    let _ = writeln!(
        out,
        "#place(top + left, dx: {}pt, dy: {}pt)[#pdf.artifact(image(\"{}\", width: {}pt, height: {}pt{}))]",
        format_f64(offset.0 - padding),
        format_f64(offset.1 - padding),
        path,
        format_f64(asset_width),
        format_f64(asset_height),
        fit,
    );
}

/// The unblurred silhouette inside a padded shadow SVG.
fn shadow_svg_body(
    kind: &ShapeKind,
    width: f64,
    height: f64,
    origin: f64,
    include_open_strokes: bool,
) -> Option<String> {
    match kind {
        ShapeKind::Rectangle => Some(format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
            format_f64(origin),
            format_f64(origin),
            format_f64(width),
            format_f64(height),
        )),
        ShapeKind::RoundedRectangle { radius_fraction } => {
            let radius: f64 =
                (radius_fraction * width.min(height)).clamp(0.0, 0.5 * width.min(height));
            Some(format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" ry=\"{}\"/>",
                format_f64(origin),
                format_f64(origin),
                format_f64(width),
                format_f64(height),
                format_f64(radius),
                format_f64(radius),
            ))
        }
        ShapeKind::Ellipse => Some(format!(
            "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"/>",
            format_f64(origin + width / 2.0),
            format_f64(origin + height / 2.0),
            format_f64(width / 2.0),
            format_f64(height / 2.0),
        )),
        ShapeKind::Polygon { vertices } => {
            if vertices.len() < 3 {
                return None;
            }
            let points: String = vertices
                .iter()
                .map(|(x, y)| {
                    format!(
                        "{},{}",
                        format_f64(origin + x * width),
                        format_f64(origin + y * height),
                    )
                })
                .collect::<Vec<_>>()
                .join(" ");
            Some(format!("<polygon points=\"{points}\"/>"))
        }
        ShapeKind::Path { subpaths } => {
            let mut closed_data = String::new();
            let mut open_data = String::new();
            for subpath in subpaths
                .iter()
                .filter(|subpath| subpath.closed || include_open_strokes)
            {
                let Some((first, rest)) = subpath.vertices.split_first() else {
                    continue;
                };
                let data: &mut String = if subpath.closed {
                    &mut closed_data
                } else {
                    &mut open_data
                };
                let _ = write!(
                    data,
                    "M {} {}",
                    format_f64(origin + first.0 * width),
                    format_f64(origin + first.1 * height),
                );
                for (x, y) in rest {
                    let _ = write!(
                        data,
                        " L {} {}",
                        format_f64(origin + x * width),
                        format_f64(origin + y * height),
                    );
                }
                if subpath.closed {
                    data.push_str(" Z ");
                }
            }
            let mut body = String::new();
            if !closed_data.is_empty() {
                let _ = write!(body, "<path d=\"{closed_data}\" fill-rule=\"evenodd\"/>");
            }
            if !open_data.is_empty() {
                let _ = write!(body, "<path d=\"{open_data}\" fill=\"none\"/>");
            }
            (!body.is_empty()).then_some(body)
        }
        ShapeKind::Line { .. } | ShapeKind::Polyline { .. } => None,
    }
}

/// One closed ring of a shadow silhouette, in the shape's own frame.
struct OutlineRing {
    vertices: Vec<(f64, f64)>,
    /// A ring the fill rule leaves empty. Dilating the shape shrinks its
    /// holes, so a hole offsets the other way.
    hole: bool,
}

/// How far a crisp shadow silhouette sits from the fill path.
struct RingGeometry {
    /// The signed offset from the fill path contributed by the outline.
    expansion: f64,
    /// The arc the outline's join leaves on the silhouette itself.
    silhouette_radius: f64,
}

/// The closed rings a shape's shadow silhouette is made of, or `None` for a
/// kind whose silhouette is a box or an ellipse instead.
///
/// Only a closed subpath is a filled region: an unclosed polyline is stroked,
/// and filling it would paint the area an elbow connector merely brackets
/// (issues #1205, #1305).
fn shadow_outline_rings(kind: &ShapeKind, width: f64, height: f64) -> Option<Vec<OutlineRing>> {
    let rings: Vec<Vec<(f64, f64)>> = match kind {
        ShapeKind::Polygon { vertices } => vec![scale_vertices(vertices, width, height)],
        ShapeKind::Path { subpaths } => subpaths
            .iter()
            .filter(|subpath| subpath.closed)
            .map(|subpath| scale_vertices(&subpath.vertices, width, height))
            .collect(),
        _ => return None,
    };
    // Under the even-odd rule a ring is a hole exactly when an odd number of
    // the others enclose it.
    Some(
        rings
            .iter()
            .enumerate()
            .map(|(index, vertices)| OutlineRing {
                hole: vertices.first().is_some_and(|&point| {
                    rings
                        .iter()
                        .enumerate()
                        .filter(|&(other, _)| other != index)
                        .filter(|(_, ring)| ring_contains(ring, point))
                        .count()
                        % 2
                        == 1
                }),
                vertices: vertices.clone(),
            })
            .collect(),
    )
}

fn scale_vertices(vertices: &[(f64, f64)], width: f64, height: f64) -> Vec<(f64, f64)> {
    vertices
        .iter()
        .map(|(vx, vy)| (vx * width, vy * height))
        .collect()
}

/// Whether `point` is inside `ring`, by crossing count.
fn ring_contains(ring: &[(f64, f64)], point: (f64, f64)) -> bool {
    let mut inside: bool = false;
    for index in 0..ring.len() {
        let (ax, ay): (f64, f64) = ring[index];
        let (bx, by): (f64, f64) = ring[(index + 1) % ring.len()];
        if (ay > point.1) != (by > point.1) && point.0 < (bx - ax) * (point.1 - ay) / (by - ay) + ax
        {
            inside = !inside;
        }
    }
    inside
}

/// Write a crisp shadow as the silhouette's outline offset by
/// `geometry.expansion` — a Minkowski dilation, not a copy scaled onto an
/// expanded bounding box (issue #1206).
///
/// The coordinates are written relative to the outline's own bounding box so
/// none of them goes negative, and `#place` carries the difference.
fn write_offset_ring_layer(
    out: &mut String,
    rings: &[OutlineRing],
    geometry: RingGeometry,
    shadow: &Shadow,
    alpha: u8,
    origin: (f64, f64),
) {
    // A crisp shadow is the silhouette itself, turned by whichever join the
    // outline declares (#1090).
    let reach: CornerReach = if geometry.silhouette_radius > 0.0 {
        CornerReach::Round
    } else {
        CornerReach::Mitre
    };
    let corners: Vec<Vec<OffsetCorner>> = rings
        .iter()
        .map(|ring| {
            let sign: f64 = if ring.hole { -1.0 } else { 1.0 };
            offset_ring(&ring.vertices, sign * geometry.expansion, reach)
        })
        .filter(|corners| !corners.is_empty())
        .collect();
    if corners.is_empty() {
        return;
    }

    let segments: Vec<Vec<RingSegment>> = corners
        .iter()
        .map(|corners| ring_segments(corners))
        .collect();
    let (left, top): (f64, f64) = segments
        .iter()
        .flatten()
        .flat_map(RingSegment::points)
        .fold((f64::MAX, f64::MAX), |(left, top), (x, y)| {
            (left.min(x), top.min(y))
        });
    let _ = write!(
        out,
        "#place(top + left, dx: {}pt, dy: {}pt)[#curve(fill-rule: \"even-odd\", fill: rgb({}, {}, {}, {})",
        format_f64(origin.0 + left),
        format_f64(origin.1 + top),
        shadow.color.r,
        shadow.color.g,
        shadow.color.b,
        alpha,
    );
    for ring in &segments {
        for segment in ring {
            segment.write(out, (left, top));
        }
        out.push_str(", curve.close()");
    }
    out.push_str(")]\n");
}

/// One drawn step of a ring's outline.
enum RingSegment {
    Move((f64, f64)),
    Line((f64, f64)),
    Cubic((f64, f64), (f64, f64), (f64, f64)),
}

impl RingSegment {
    fn points(&self) -> Vec<(f64, f64)> {
        match self {
            RingSegment::Move(point) | RingSegment::Line(point) => vec![*point],
            // A cubic never leaves its own control hull, so bounding the four
            // points bounds the curve.
            RingSegment::Cubic(first, second, end) => vec![*first, *second, *end],
        }
    }

    fn write(&self, out: &mut String, offset: (f64, f64)) {
        let at = |(x, y): (f64, f64)| -> String {
            format!(
                "({}pt, {}pt)",
                format_f64(x - offset.0),
                format_f64(y - offset.1),
            )
        };
        let _ = match self {
            RingSegment::Move(point) => write!(out, ", curve.move({})", at(*point)),
            RingSegment::Line(point) => write!(out, ", curve.line({})", at(*point)),
            RingSegment::Cubic(first, second, end) => write!(
                out,
                ", curve.cubic({}, {}, {})",
                at(*first),
                at(*second),
                at(*end),
            ),
        };
    }
}

/// The drawn steps of one offset ring: a straight run into every corner, and
/// the arc that turns it.
fn ring_segments(corners: &[OffsetCorner]) -> Vec<RingSegment> {
    let mut segments: Vec<RingSegment> = Vec::with_capacity(2 * corners.len());
    for (index, corner) in corners.iter().enumerate() {
        segments.push(if index == 0 {
            RingSegment::Move(corner.entry)
        } else {
            RingSegment::Line(corner.entry)
        });
        if let Some(arc) = &corner.arc {
            segments.extend(
                arc_beziers(arc)
                    .into_iter()
                    .map(|(first, second, end)| RingSegment::Cubic(first, second, end)),
            );
        }
    }
    segments
}

/// Write fill color, using rgb with 4 args when opacity is set, rgb with 3 args otherwise.
pub(super) fn write_fill_color(out: &mut String, fill: &Color, opacity: Option<f64>) {
    if let Some(op) = opacity {
        let alpha = (op * 255.0).round() as u8;
        let _ = write!(out, ", fill: {}", rgb_with_alpha(fill, alpha));
    } else {
        let _ = write!(out, ", fill: {}", rgb(fill));
    }
}

fn write_shape_params(out: &mut String, shape: &Shape, width: f64, height: f64) {
    let _ = write!(
        out,
        "width: {}pt, height: {}pt",
        format_f64(width),
        format_f64(height),
    );
    write_shape_paint(out, shape);
}

/// A rounded rectangle as `curve` segments, from the left side's top on and
/// clockwise, as Office draws and dashes it. The line runs along the stated
/// radius; Typst's `rect` would take half the line's width off it.
fn write_rounded_outline(out: &mut String, (x, y): Point, (width, height): Point, radius: f64) {
    /// How far a quarter circle's handles reach, as a share of its radius.
    const HANDLE: f64 = 0.552_284_75;
    let radius: f64 = radius.clamp(0.0, 0.5 * width.min(height).max(0.0));
    let rest: f64 = radius * (1.0 - HANDLE);
    let (right, bottom) = (x + width, y + height);
    let at = |(x, y): Point| format!("({}pt, {}pt)", format_f64(x), format_f64(y));
    let _ = write!(out, "curve.move({})", at((x, y + radius)));
    let corners: [(Point, Point, Point, Point); 4] = [
        (
            (x, y + rest),
            (x + rest, y),
            (x + radius, y),
            (right - radius, y),
        ),
        (
            (right - rest, y),
            (right, y + rest),
            (right, y + radius),
            (right, bottom - radius),
        ),
        (
            (right, bottom - rest),
            (right - rest, bottom),
            (right - radius, bottom),
            (x + radius, bottom),
        ),
        (
            (x + rest, bottom),
            (x, bottom - rest),
            (x, bottom - radius),
            (x, y + radius),
        ),
    ];
    for (index, (first, second, end, next)) in corners.into_iter().enumerate() {
        let _ = write!(
            out,
            ", curve.cubic({}, {}, {})",
            at(first),
            at(second),
            at(end)
        );
        if index < 3 {
            let _ = write!(out, ", curve.line({})", at(next));
        }
    }
    out.push_str(", curve.close()");
}

fn is_dashed(stroke: &BorderSide) -> bool {
    stroke.width > 0.0
        && !matches!(
            stroke.style,
            BorderLineStyle::Solid | BorderLineStyle::None | BorderLineStyle::Double
        )
}

/// The `fill` and `stroke` of a shape.
fn write_shape_paint(out: &mut String, shape: &Shape) {
    if let Some(pattern) = &shape.pattern_fill {
        out.push_str(", fill: ");
        write_pattern_fill(out, pattern);
    } else if let Some(gradient) = &shape.gradient_fill {
        out.push_str(", fill: ");
        write_gradient_fill(out, gradient, shape.opacity);
    } else if let Some(fill) = &shape.fill {
        write_fill_color(out, fill, shape.opacity);
    } else if shape.stroke.is_none() {
        // Typst outlines a shape that has neither.
        out.push_str(", stroke: none");
    }
    write_outline(out, shape);
}

/// Write stroke parameter for shapes, handling dash patterns.
pub(super) fn write_shape_stroke(out: &mut String, stroke: &Option<BorderSide>) {
    write_translucent_shape_stroke(out, stroke, None);
}

/// A shape's own line, in its gradient if it has one.
fn write_outline(out: &mut String, shape: &Shape) {
    write_line_paint(
        out,
        &shape.stroke,
        shape.stroke_opacity,
        shape.stroke_gradient.as_deref(),
    );
}

pub(super) fn write_line_paint(
    out: &mut String,
    stroke: &Option<BorderSide>,
    opacity: Option<f64>,
    gradient: Option<&GradientFill>,
) {
    match (stroke, gradient) {
        (Some(side), Some(gradient))
            if side.style != BorderLineStyle::None && gradient.stops.len() > 1 =>
        {
            let mut paint: String = super::glyph_paint::spreading_gradient(gradient);
            if paint.starts_with("gradient.radial(") && !paint.contains("radius:") {
                // The last colour lies at the corners of the box.
                paint.truncate(paint.len() - 1);
                paint.push_str(", radius: 70.711%)");
            }
            let _ = write!(
                out,
                ", stroke: {}",
                drawingml_stroke_value_with_paint(side, &paint)
            );
        }
        _ => write_translucent_shape_stroke(out, stroke, opacity),
    }
}

/// [`write_shape_stroke`] for a line paint that may carry its own alpha,
/// which composites the outline at that opacity (issue #2159).
pub(super) fn write_translucent_shape_stroke(
    out: &mut String,
    stroke: &Option<BorderSide>,
    opacity: Option<f64>,
) {
    match stroke {
        Some(stroke) if stroke.style == BorderLineStyle::None => {
            out.push_str(", stroke: none");
        }
        // DrawingML dashes scale with the line width (issue #678).
        Some(stroke) => match opacity {
            Some(opacity) => {
                let paint: String = rgb_with_alpha(&stroke.color, opacity_byte(opacity));
                let _ = write!(
                    out,
                    ", stroke: {}",
                    drawingml_stroke_value_with_paint(stroke, &paint)
                );
            }
            None => {
                let _ = write!(out, ", stroke: {}", drawingml_stroke_value(stroke));
            }
        },
        // An omitted source line keeps Typst's existing default behavior.
        // Explicit no-line is carried by `BorderLineStyle::None` instead.
        None => {}
    }
}

/// An opacity from 0.0 to 1.0 as the 0-255 alpha Typst's `rgb` takes.
fn opacity_byte(opacity: f64) -> u8 {
    (opacity.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Write a border stroke value for image box wrapping (no leading comma).
///
/// A picture's border comes from its own `a:ln`, whose `a:prstDash` is the
/// same DrawingML preset a shape's is, so it takes the width-proportional
/// dashes too (issue #678).
pub(super) fn write_image_border_stroke(out: &mut String, stroke: &BorderSide) {
    out.push_str(&drawingml_stroke_value(stroke));
}

/// The outline a picture casts its shadow from. PowerPoint draws a picture's
/// line outside the frame rather than astride it, so the silhouette grows by
/// the whole width: as much as a line twice as wide astride the frame.
pub(super) fn picture_shadow_stroke(image: &ImageData) -> Option<BorderSide> {
    let mut stroke = image.stroke.clone()?;
    if (image.stroke_outline.as_ref()).is_some_and(|outline| outline.is_outside) {
        stroke.width *= 2.0;
    }
    Some(stroke)
}

/// Move a closed outline's edges outwards by `distance`, in the outline's own
/// units. `clockwise` is the winding of the outline the hole or part is in.
fn outset_vertices(vertices: &[(f64, f64)], distance: f64, clockwise: bool) -> Vec<(f64, f64)> {
    /// How far a sharp corner may run out, as a multiple of `distance`.
    const MITRE_LIMIT: f64 = 4.0;
    let mut points: Vec<(f64, f64)> = Vec::with_capacity(vertices.len());
    for &point in vertices {
        let is_repeat = |other: &(f64, f64)| (other.0 - point.0).hypot(other.1 - point.1) < 1e-6;
        if !points.last().is_some_and(is_repeat) {
            points.push(point);
        }
    }
    while points.len() > 1
        && let (Some(first), Some(last)) = (points.first(), points.last())
        && (first.0 - last.0).hypot(first.1 - last.1) < 1e-6
    {
        points.pop();
    }
    if points.len() < 3 {
        return vertices.to_vec();
    }
    let side = if clockwise { 1.0 } else { -1.0 };
    let normal = |from: (f64, f64), to: (f64, f64)| {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = dx.hypot(dy);
        (side * dy / length, -side * dx / length)
    };
    (0..points.len())
        .map(|index| {
            let point = points[index];
            let before = normal(points[(index + points.len() - 1) % points.len()], point);
            let after = normal(point, points[(index + 1) % points.len()]);
            let sum = (before.0 + after.0, before.1 + after.1);
            let reach = 1.0 + before.0 * after.0 + before.1 * after.1;
            let scale = distance / reach.max(2.0 / (MITRE_LIMIT * MITRE_LIMIT));
            (point.0 + sum.0 * scale, point.1 + sum.1 * scale)
        })
        .collect()
}

/// Twice the area `vertices` enclose; positive when they run clockwise in
/// page coordinates.
fn doubled_area(vertices: &[(f64, f64)]) -> f64 {
    let next = vertices.iter().cycle().skip(1);
    vertices
        .iter()
        .zip(next)
        .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
        .sum()
}

/// `subpaths` in points, their closed ones moved outwards by `distance`.
fn outset_subpaths(subpaths: &[Subpath], width: f64, height: f64, distance: f64) -> Vec<Subpath> {
    let mut scaled: Vec<Subpath> = subpaths.to_vec();
    for subpath in &mut scaled {
        for vertex in &mut subpath.vertices {
            *vertex = (vertex.0 * width, vertex.1 * height);
        }
    }
    // The largest part is the outside; a hole winds the other way and so
    // shrinks as the line around it moves off the picture.
    let clockwise = scaled
        .iter()
        .map(|subpath| doubled_area(&subpath.vertices))
        .filter(|area| area.is_finite())
        .fold(0.0f64, |a, b| if b.abs() > a.abs() { b } else { a })
        > 0.0;
    for subpath in scaled.iter_mut().filter(|subpath| subpath.closed) {
        subpath.vertices = outset_vertices(&subpath.vertices, distance, clockwise);
    }
    scaled
}

/// Paint only the picture frame, after masking and inside its flip/rotation.
///
/// PowerPoint lays the line of a slide's picture against the frame's outside,
/// and that of a shape filled with an image astride its edge.
pub(super) fn write_image_outline(out: &mut String, image: &ImageData, width: f64, height: f64) {
    use crate::ir::ImageOutlineGeometry;
    let Some(stroke) = image.stroke.as_ref() else {
        return;
    };
    if stroke.style == BorderLineStyle::None || stroke.width <= 0.0 {
        return;
    }
    let outline = image.stroke_outline.as_ref();
    let rectangle = ImageOutlineGeometry::Rectangle;
    let geometry = outline
        .map(|outline| &outline.geometry)
        .unwrap_or(&rectangle);
    let outset = if outline.is_some_and(|outline| outline.is_outside) {
        stroke.width / 2.0
    } else {
        0.0
    };
    let is_path = matches!(geometry, ImageOutlineGeometry::Path { .. });
    // Typst takes half the line's width off a corner's radius.
    let rounded: Option<f64> = match geometry {
        ImageOutlineGeometry::RoundedRectangle { radius_fraction } => {
            Some(radius_fraction * width.min(height) + outset)
        }
        _ => None,
    };
    if let Some(radius) = rounded.filter(|radius| *radius > 0.0) {
        let size: Point = (width + 2.0 * outset, height + 2.0 * outset);
        let _ = write!(
            out,
            "#place(top + left, dx: {0}pt, dy: {0}pt)[#curve(",
            format_f64(-outset)
        );
        write_rounded_outline(out, (0.0, 0.0), size, radius);
        out.push_str(", stroke: ");
        write_image_line_paint(out, stroke, outline);
        out.push_str(")]\n");
        return;
    }
    let is_moved = outset > 0.0 && !is_path;
    if is_moved {
        let _ = write!(
            out,
            "#place(top + left, dx: {0}pt, dy: {0}pt)[",
            format_f64(-outset)
        );
    }
    match geometry {
        ImageOutlineGeometry::Ellipse => out.push_str("#ellipse("),
        ImageOutlineGeometry::Path { .. } => out.push_str("#curve(fill-rule: \"even-odd\", "),
        _ => out.push_str("#rect("),
    }
    if !is_path {
        let _ = write!(
            out,
            "width: {}pt, height: {}pt, ",
            format_f64(width + 2.0 * outset),
            format_f64(height + 2.0 * outset)
        );
    }
    out.push_str("fill: none, stroke: ");
    write_image_line_paint(out, stroke, outline);
    if let ImageOutlineGeometry::Path { subpaths } = geometry {
        for subpath in outset_subpaths(subpaths, width, height, outset) {
            write_curve_subpath(out, 1.0, 1.0, &subpath);
        }
    }
    out.push_str(if is_moved { ")]\n" } else { ")\n" });
}

fn write_image_line_paint(
    out: &mut String,
    stroke: &BorderSide,
    outline: Option<&crate::ir::ImageStrokeOutline>,
) {
    if let Some(opacity) = outline.and_then(|outline| outline.opacity) {
        let paint = rgb_with_alpha(
            &stroke.color,
            (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
        );
        out.push_str(&drawingml_stroke_value_with_paint(stroke, &paint));
    } else {
        write_image_border_stroke(out, stroke);
    }
}

/// Write polygon vertex coordinates scaled to actual dimensions.
fn write_polygon_vertices(out: &mut String, width: f64, height: f64, vertices: &[(f64, f64)]) {
    for (i, (vx, vy)) in vertices.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(
            out,
            "({}pt, {}pt)",
            format_f64(vx * width),
            format_f64(vy * height),
        );
    }
}

/// Generate a Typst `#curve(...)` for a shape made of several closed
/// subpaths, filled under the even-odd rule.
///
/// A DrawingML `a:custGeom` is one path however many subpaths it holds, so an
/// inner boundary carves a hole. Drawing each subpath as its own filled
/// polygon painted that hole solid (issue #870).
fn write_subpath_curve(
    out: &mut String,
    shape: &Shape,
    width: f64,
    height: f64,
    subpaths: &[Subpath],
) {
    out.push_str("#curve(fill-rule: \"even-odd\"");
    if let Some(pattern) = &shape.pattern_fill {
        out.push_str(", fill: ");
        write_pattern_fill(out, pattern);
    } else if let Some(gradient) = &shape.gradient_fill {
        out.push_str(", fill: ");
        write_gradient_fill(out, gradient, shape.opacity);
    } else if let Some(fill) = &shape.fill {
        write_fill_color(out, fill, shape.opacity);
    }
    write_outline(out, shape);
    for subpath in subpaths {
        write_curve_subpath(out, width, height, subpath);
    }
    out.push_str(")\n");
}

/// One subpath as `curve.move` / `curve.line` …, closed with `curve.close`
/// only when the geometry said `a:close`.
///
/// Typst closes an open curve for filling but not for stroking, which is what
/// DrawingML does: an unclosed connector's outline stops at its last point
/// (issue #1205).
fn write_curve_subpath(out: &mut String, width: f64, height: f64, subpath: &Subpath) {
    for (index, (vx, vy)) in subpath.vertices.iter().enumerate() {
        let verb: &str = if index == 0 { "move" } else { "line" };
        let _ = write!(
            out,
            ", curve.{}(({}pt, {}pt))",
            verb,
            format_f64(vx * width),
            format_f64(vy * height),
        );
    }
    if subpath.closed {
        out.push_str(", curve.close()");
    }
}

/// Generate a Typst `#polygon(...)` for an arbitrary polygon shape.
fn write_polygon(
    out: &mut String,
    shape: &Shape,
    width: f64,
    height: f64,
    vertices: &[(f64, f64)],
) {
    out.push_str("#polygon(");
    write_polygon_vertices(out, width, height, vertices);
    if let Some(pattern) = &shape.pattern_fill {
        out.push_str(", fill: ");
        write_pattern_fill(out, pattern);
    } else if let Some(gradient) = &shape.gradient_fill {
        out.push_str(", fill: ");
        write_gradient_fill(out, gradient, shape.opacity);
    } else if let Some(fill) = &shape.fill {
        write_fill_color(out, fill, shape.opacity);
    }
    write_outline(out, shape);
    out.push_str(")\n");
}

/// Write a Typst `gradient.linear(...)` expression.
///
/// Stops are sorted by position before rendering because Typst requires
/// gradient stop offsets to be in monotonic (non-decreasing) order.
/// The first stop is clamped to 0% and the last to 100% as Typst requires.
///
/// `opacity` scales every stop alike, the way a shape's fill opacity masks its
/// whole resolved gradient (issue #2159).
pub(super) fn write_gradient_fill(out: &mut String, gradient: &GradientFill, opacity: Option<f64>) {
    let paint = |stop: &crate::ir::GradientStop| -> String {
        match super::path_gradients::combined_alpha(stop.alpha, opacity) {
            Some(opacity) => rgb_with_alpha(&stop.color, opacity_byte(opacity)),
            None => rgb(&stop.color),
        }
    };
    // Typst requires at least 2 stops for gradient.linear().
    // Fall back to solid fill if fewer than 2 stops.
    if gradient.stops.len() < 2 {
        if let Some(stop) = gradient.stops.first() {
            out.push_str(&paint(stop));
        }
        return;
    }
    let sorted_stops = super::path_gradients::drawn_stops(gradient);
    out.push_str("gradient.linear(");
    for (i, stop) in sorted_stops.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(
            out,
            "({}, {}%)",
            paint(stop),
            format_f64((stop.position * 100_000.0).round() / 1000.0)
        );
    }
    if gradient.angle.abs() > 0.001 {
        let _ = write!(out, ", angle: {}deg", format_f64(gradient.angle));
    }
    // typst 0.14 ignored the Oklab default in PDF and blended every gradient in
    // sRGB; typst 0.15 honours it, moving a red-to-green midpoint from
    // (127,128,0) to (208,168,0). Pinning sRGB keeps fills from recolouring.
    out.push_str(", space: rgb");
    out.push(')');
}

/// Write a Typst tiling that approximates a DrawingML preset-pattern fill.
///
/// The line-family presets use vector strokes. The remaining presets use
/// compact vector motifs so they stay resolution-independent in the PDF.
pub(super) fn write_pattern_fill(out: &mut String, pattern: &PatternFill) {
    if let Some(origin) = pattern.page_origin {
        super::printed_patterns::write_printed_pattern(out, pattern, origin);
        return;
    }
    use PatternPreset::*;

    let tile_size = match pattern.preset {
        LightHorizontal | LightVertical | LightDownwardDiagonal | LightUpwardDiagonal => 2.72,
        NarrowHorizontal | NarrowVertical => 2.0,
        WideDownwardDiagonal | WideUpwardDiagonal | LargeCheck | LargeGrid | LargeConfetti
        | HorizontalBrick | DiagonalBrick | SolidDiamond | OpenDiamond | DottedDiamond | Plaid
        | Sphere | Weave | Divot | Shingle | Wave | Trellis | ZigZag => 8.0,
        _ => 4.0,
    };
    let size = format_f64(tile_size);
    let _ = write!(out, "tiling(size: ({size}pt, {size}pt))[");
    let _ = write!(
        out,
        "#place(rect(width: 100%, height: 100%, fill: {}, stroke: none))",
        rgb(&pattern.background),
    );

    match pattern.preset {
        Percent5 => write_percentage_motif(out, &pattern.foreground, 5),
        Percent10 => write_percentage_motif(out, &pattern.foreground, 10),
        Percent20 => write_percentage_motif(out, &pattern.foreground, 20),
        Percent25 => write_percentage_motif(out, &pattern.foreground, 25),
        Percent30 => write_percentage_motif(out, &pattern.foreground, 30),
        Percent40 => write_percentage_motif(out, &pattern.foreground, 40),
        Percent50 => write_percentage_motif(out, &pattern.foreground, 50),
        Percent60 => write_percentage_motif(out, &pattern.foreground, 60),
        Percent70 => write_percentage_motif(out, &pattern.foreground, 70),
        Percent75 => write_percentage_motif(out, &pattern.foreground, 75),
        Percent80 => write_percentage_motif(out, &pattern.foreground, 80),
        Percent90 => write_percentage_motif(out, &pattern.foreground, 90),
        Horizontal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 50%)",
            "(100%, 50%)",
            0.75,
            false,
        ),
        Vertical => write_pattern_line(
            out,
            &pattern.foreground,
            "(50%, 0%)",
            "(50%, 100%)",
            0.75,
            false,
        ),
        LightHorizontal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 50%)",
            "(100%, 50%)",
            0.24,
            false,
        ),
        LightVertical => write_pattern_line(
            out,
            &pattern.foreground,
            "(50%, 0%)",
            "(50%, 100%)",
            0.24,
            false,
        ),
        DarkHorizontal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 50%)",
            "(100%, 50%)",
            1.5,
            false,
        ),
        DarkVertical => write_pattern_line(
            out,
            &pattern.foreground,
            "(50%, 0%)",
            "(50%, 100%)",
            1.5,
            false,
        ),
        NarrowHorizontal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 50%)",
            "(100%, 50%)",
            0.75,
            false,
        ),
        NarrowVertical => write_pattern_line(
            out,
            &pattern.foreground,
            "(50%, 0%)",
            "(50%, 100%)",
            0.75,
            false,
        ),
        DashedHorizontal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 50%)",
            "(100%, 50%)",
            0.75,
            true,
        ),
        DashedVertical => write_pattern_line(
            out,
            &pattern.foreground,
            "(50%, 0%)",
            "(50%, 100%)",
            0.75,
            true,
        ),
        Cross | SmallGrid | LargeGrid | Plaid => {
            write_pattern_line(
                out,
                &pattern.foreground,
                "(0%, 50%)",
                "(100%, 50%)",
                0.75,
                false,
            );
            write_pattern_line(
                out,
                &pattern.foreground,
                "(50%, 0%)",
                "(50%, 100%)",
                0.75,
                false,
            );
        }
        DownwardDiagonal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 0%)",
            "(100%, 100%)",
            0.75,
            false,
        ),
        UpwardDiagonal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 100%)",
            "(100%, 0%)",
            0.75,
            false,
        ),
        LightDownwardDiagonal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 0%)",
            "(100%, 100%)",
            0.24,
            false,
        ),
        LightUpwardDiagonal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 100%)",
            "(100%, 0%)",
            0.24,
            false,
        ),
        DarkDownwardDiagonal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 0%)",
            "(100%, 100%)",
            1.5,
            false,
        ),
        DarkUpwardDiagonal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 100%)",
            "(100%, 0%)",
            1.5,
            false,
        ),
        WideDownwardDiagonal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 0%)",
            "(100%, 100%)",
            1.0,
            false,
        ),
        WideUpwardDiagonal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 100%)",
            "(100%, 0%)",
            1.0,
            false,
        ),
        DashedDownwardDiagonal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 0%)",
            "(100%, 100%)",
            0.75,
            true,
        ),
        DashedUpwardDiagonal => write_pattern_line(
            out,
            &pattern.foreground,
            "(0%, 100%)",
            "(100%, 0%)",
            0.75,
            true,
        ),
        DiagonalCross | Trellis => {
            write_pattern_line(
                out,
                &pattern.foreground,
                "(0%, 0%)",
                "(100%, 100%)",
                0.75,
                false,
            );
            write_pattern_line(
                out,
                &pattern.foreground,
                "(0%, 100%)",
                "(100%, 0%)",
                0.75,
                false,
            );
        }
        SmallCheck | LargeCheck => write_checker_motif(out, &pattern.foreground, tile_size),
        DotGrid | SmallConfetti | LargeConfetti | Sphere | Divot => {
            write_dot_motif(
                out,
                &pattern.foreground,
                tile_size,
                matches!(pattern.preset, LargeConfetti | Sphere),
            );
        }
        HorizontalBrick => write_brick_motif(out, &pattern.foreground, tile_size),
        DiagonalBrick => {
            write_pattern_line(
                out,
                &pattern.foreground,
                "(0%, 0%)",
                "(100%, 100%)",
                0.75,
                false,
            );
            write_pattern_line(
                out,
                &pattern.foreground,
                "(50%, 0%)",
                "(100%, 50%)",
                0.75,
                false,
            );
        }
        SolidDiamond => write_diamond_motif(out, &pattern.foreground, tile_size, true),
        OpenDiamond | DottedDiamond => {
            write_diamond_motif(out, &pattern.foreground, tile_size, false)
        }
        Weave => {
            write_pattern_line(
                out,
                &pattern.foreground,
                "(0%, 25%)",
                "(100%, 25%)",
                1.0,
                false,
            );
            write_pattern_line(
                out,
                &pattern.foreground,
                "(25%, 0%)",
                "(25%, 100%)",
                1.0,
                false,
            );
        }
        Shingle | Wave | ZigZag => write_zigzag_motif(out, &pattern.foreground, tile_size),
    }

    out.push(']');
}

fn write_pattern_line(
    out: &mut String,
    color: &Color,
    start: &str,
    end: &str,
    thickness: f64,
    dashed: bool,
) {
    if dashed {
        let _ = write!(
            out,
            "#place(line(start: {start}, end: {end}, stroke: (paint: {}, thickness: {}pt, dash: \"dashed\")))",
            rgb(color),
            format_f64(thickness),
        );
    } else {
        let _ = write!(
            out,
            "#place(line(start: {start}, end: {end}, stroke: {}pt + {}))",
            format_f64(thickness),
            rgb(color),
        );
    }
}

fn write_percentage_motif(out: &mut String, color: &Color, percentage: usize) {
    // A 4x4 Bayer order keeps low and high densities evenly distributed.
    const BAYER_ORDER: [(usize, usize); 16] = [
        (0, 0),
        (2, 2),
        (2, 0),
        (0, 2),
        (1, 1),
        (3, 3),
        (3, 1),
        (1, 3),
        (1, 0),
        (3, 2),
        (3, 0),
        (1, 2),
        (0, 1),
        (2, 3),
        (2, 1),
        (0, 3),
    ];
    let count = ((percentage * BAYER_ORDER.len() + 50) / 100).clamp(1, BAYER_ORDER.len());
    for &(x, y) in BAYER_ORDER.iter().take(count) {
        let _ = write!(
            out,
            "#place(dx: {}pt, dy: {}pt, rect(width: 1pt, height: 1pt, fill: {}, stroke: none))",
            x,
            y,
            rgb(color),
        );
    }
}

fn write_checker_motif(out: &mut String, color: &Color, tile_size: f64) {
    let half = tile_size / 2.0;
    let half = format_f64(half);
    for (x, y) in [("0", "0"), (&half, &half)] {
        let _ = write!(
            out,
            "#place(dx: {x}pt, dy: {y}pt, rect(width: {half}pt, height: {half}pt, fill: {}, stroke: none))",
            rgb(color),
        );
    }
}

fn write_dot_motif(out: &mut String, color: &Color, tile_size: f64, large: bool) {
    let radius = if large { 1.0 } else { 0.5 };
    let center = format_f64(tile_size / 2.0 - radius);
    let _ = write!(
        out,
        "#place(dx: {center}pt, dy: {center}pt, circle(radius: {}pt, fill: {}, stroke: none))",
        format_f64(radius),
        rgb(color),
    );
}

fn write_brick_motif(out: &mut String, color: &Color, tile_size: f64) {
    write_pattern_line(out, color, "(0%, 0%)", "(100%, 0%)", 0.75, false);
    write_pattern_line(out, color, "(0%, 50%)", "(100%, 50%)", 0.75, false);
    let center = format_f64(tile_size / 2.0);
    let _ = write!(
        out,
        "#place(line(start: ({center}pt, 0pt), end: ({center}pt, {}pt), stroke: 0.75pt + {}))",
        format_f64(tile_size / 2.0),
        rgb(color),
    );
}

fn write_diamond_motif(out: &mut String, color: &Color, tile_size: f64, solid: bool) {
    let half = format_f64(tile_size / 2.0);
    let size = format_f64(tile_size);
    let fill = if solid {
        rgb(color)
    } else {
        "none".to_string()
    };
    let stroke = if solid {
        "none".to_string()
    } else {
        format!("0.75pt + {}", rgb(color))
    };
    let _ = write!(
        out,
        "#place(polygon(({half}pt, 0pt), ({size}pt, {half}pt), ({half}pt, {size}pt), (0pt, {half}pt), fill: {fill}, stroke: {stroke}))",
    );
}

fn write_zigzag_motif(out: &mut String, color: &Color, tile_size: f64) {
    let half = format_f64(tile_size / 2.0);
    let size = format_f64(tile_size);
    let _ = write!(
        out,
        "#place(curve(stroke: 0.75pt + {}, fill: none, curve.move((0pt, {half}pt)), curve.line(({half}pt, 0pt)), curve.line(({size}pt, {half}pt))))",
        rgb(color),
    );
}

// ── Polyline & arrowhead rendering ──────────────────────────────────

/// Render a multi-segment polyline as consecutive `#line()` calls,
/// each wrapped in `#place(top + left)` so they overlay at the same origin.
fn write_polyline(
    out: &mut String,
    stroke: &Option<BorderSide>,
    opacity: Option<f64>,
    points: &[(f64, f64)],
) {
    for segment in points.windows(2) {
        let (x1, y1) = segment[0];
        let (x2, y2) = segment[1];
        out.push_str("#place(top + left)[#line(");
        let _ = write!(
            out,
            "start: ({}pt, {}pt), end: ({}pt, {}pt)",
            format_f64(x1),
            format_f64(y1),
            format_f64(x2),
            format_f64(y2),
        );
        write_translucent_shape_stroke(out, stroke, opacity);
        out.push_str(")]\n");
    }
}

/// Draw a triangle arrowhead at `tip`, pointing in the direction from `from` → `tip`.
/// The head paints with the line's colour, at the line's opacity.
pub(super) fn write_arrowhead_at(
    out: &mut String,
    stroke: &Option<BorderSide>,
    opacity: Option<f64>,
    from: (f64, f64),
    tip: (f64, f64),
) {
    let Some(stroke) = stroke
        .as_ref()
        .filter(|stroke| stroke.style != BorderLineStyle::None)
    else {
        return;
    };
    let dx: f64 = tip.0 - from.0;
    let dy: f64 = tip.1 - from.1;
    let len: f64 = (dx * dx + dy * dy).sqrt();
    if len < 0.001 {
        return;
    }
    // Arrow size proportional to stroke width, with min/max bounds.
    let arrow_len: f64 = (stroke.width * 4.0).clamp(3.0, 12.0);
    let arrow_half_w: f64 = arrow_len * 0.45;

    // Unit direction vector from `from` toward `tip`.
    let ux: f64 = dx / len;
    let uy: f64 = dy / len;
    // Perpendicular vector.
    let px: f64 = -uy;
    let py: f64 = ux;

    // Three vertices: tip, and two base corners.
    let base_x: f64 = tip.0 - ux * arrow_len;
    let base_y: f64 = tip.1 - uy * arrow_len;
    let v1 = (tip.0, tip.1);
    let v2 = (base_x + px * arrow_half_w, base_y + py * arrow_half_w);
    let v3 = (base_x - px * arrow_half_w, base_y - py * arrow_half_w);

    out.push_str("#place(top + left)[#polygon(");
    let _ = write!(
        out,
        "({}pt, {}pt), ({}pt, {}pt), ({}pt, {}pt), fill: {}",
        format_f64(v1.0),
        format_f64(v1.1),
        format_f64(v2.0),
        format_f64(v2.1),
        format_f64(v3.0),
        format_f64(v3.1),
        match opacity {
            Some(opacity) => rgb_with_alpha(&stroke.color, opacity_byte(opacity)),
            None => rgb(&stroke.color),
        },
    );
    out.push_str(")]\n");
}

/// Render a non-rectangular shape background for a text box.
///
/// Emits a `#place(top + left)` overlay with the shape geometry, offset by
/// negative insets so it covers the full bounding box (the text box block's
/// coordinate origin is inside the inset).
#[allow(clippy::too_many_arguments)]
pub(super) fn write_text_box_shape_background(
    out: &mut String,
    shape_kind: &ShapeKind,
    width: f64,
    height: f64,
    padding: &Insets,
    fill: Option<&Color>,
    opacity: Option<f64>,
    stroke: &Option<BorderSide>,
) {
    // Offset the placed shape to compensate for the block's inset.
    let _ = write!(
        out,
        "  #place(top + left, dx: -{}pt, dy: -{}pt)[",
        format_f64(padding.left),
        format_f64(padding.top),
    );
    match shape_kind {
        ShapeKind::RoundedRectangle { radius_fraction }
            if casting_stroke(stroke).is_some() && *radius_fraction > 0.0 =>
        {
            let radius: f64 = radius_fraction * width.min(height);
            out.push_str("#curve(");
            write_rounded_outline(out, (0.0, 0.0), (width, height), radius);
            if let Some(c) = fill {
                write_fill_color(out, c, opacity);
            }
            write_shape_stroke(out, stroke);
            out.push(')');
        }
        ShapeKind::RoundedRectangle { radius_fraction } => {
            let radius: f64 = radius_fraction * width.min(height);
            let _ = write!(
                out,
                "#rect(width: {}pt, height: {}pt, radius: {}pt",
                format_f64(width),
                format_f64(height),
                format_f64(radius),
            );
            if let Some(c) = fill {
                write_fill_color(out, c, opacity);
            }
            write_shape_stroke(out, stroke);
            out.push(')');
        }
        ShapeKind::Polygon { vertices } => {
            out.push_str("#polygon(");
            write_polygon_vertices(out, width, height, vertices);
            if let Some(c) = fill {
                write_fill_color(out, c, opacity);
            }
            write_shape_stroke(out, stroke);
            out.push(')');
        }
        ShapeKind::Ellipse => {
            let _ = write!(
                out,
                "#ellipse(width: {}pt, height: {}pt",
                format_f64(width),
                format_f64(height),
            );
            if let Some(c) = fill {
                write_fill_color(out, c, opacity);
            }
            write_shape_stroke(out, stroke);
            out.push(')');
        }
        // Rectangle or line/polyline — shouldn't reach here, but handle gracefully.
        _ => {
            let _ = write!(
                out,
                "#rect(width: {}pt, height: {}pt",
                format_f64(width),
                format_f64(height),
            );
            if let Some(c) = fill {
                write_fill_color(out, c, opacity);
            }
            write_shape_stroke(out, stroke);
            out.push(')');
        }
    }
    out.push_str("]\n");
}
