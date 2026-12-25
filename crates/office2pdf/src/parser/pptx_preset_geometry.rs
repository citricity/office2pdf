//! The outline, per-path paint and text rectangle of a shape's geometry.
//!
//! PowerPoint evaluates every `a:prstGeom` from the ECMA-376 preset
//! definitions: several paths, some lighter or darker than the fill, some only
//! stroked, and a text rectangle of its own. The handful of outlines with a
//! primitive of their own (rectangle, ellipse, line, …) keep it; the rest come
//! from those definitions, as does every preset's text rectangle.

use std::borrow::Cow;

use crate::ir::{
    ArrowHead, BorderLineStyle, BorderSide, Color, FixedElement, FixedElementKind, GradientFill,
    LineCap, LineJoin, Shape, ShapeKind, Subpath,
};
use crate::parser::units::emu_to_pt;

use super::custom_geometry::{
    GeometryTextRect, PaintedPath, ParsedCustomGeometry, PathPaint, PathTone, parse_preset_geometry,
};
use super::geometry_guides::ShapeExtent;

/// A geometry resolved for one shape box, its flips already applied.
pub(super) struct ResolvedGeometry {
    pub(super) kind: ShapeKind,
    /// The paths to paint one by one, or empty where `kind` alone says it all.
    pub(super) painted_paths: Vec<PaintedPath>,
    pub(super) text_rect: Option<GeometryTextRect>,
}

/// What resolving a geometry needs to know about its shape.
pub(super) struct GeometrySource<'a> {
    pub(super) preset: &'a str,
    /// Extents in EMU.
    pub(super) width: i64,
    pub(super) height: i64,
    pub(super) flip_h: bool,
    pub(super) flip_v: bool,
    pub(super) head_end: ArrowHead,
    pub(super) tail_end: ArrowHead,
    pub(super) adjustments: &'a [(String, f64)],
}

/// Evaluate a preset's definition, or `None` for a name ECMA-376 does not
/// define or a box without an extent.
pub(super) fn evaluate_preset(
    preset: &str,
    width: i64,
    height: i64,
    adjustments: &[(String, f64)],
) -> Option<ParsedCustomGeometry> {
    if width < 0 || height < 0 || (width == 0 && height == 0) {
        return None;
    }
    let mut definition = Cow::Borrowed(super::cached_presets::definition(preset)?);
    if preset == "pie" {
        // The standard's file swaps two sides of this one text rectangle.
        definition = Cow::Owned(definition.replacen(r#"t="ir" r="it""#, r#"t="it" r="ir""#, 1));
    }
    let mut geometry = parse_preset_geometry(
        &definition,
        ShapeExtent::new(width as f64, height as f64),
        adjustments,
    );
    if !definition.contains("<rect ") {
        // A line, or a chart's cross: text starts at its top left corner and
        // finds no room there.
        geometry.text_rect = Some(GeometryTextRect::default());
    }
    if preset.starts_with("chart") {
        // The definition strokes the cross before it fills the box around it;
        // PowerPoint shows the cross.
        geometry.painted_paths.reverse();
    }
    Some(geometry)
}

fn is_connector(preset: &str) -> bool {
    preset.starts_with("bentConnector") || preset.starts_with("curvedConnector")
}

/// Whether the outline keeps the renderer's own primitive.
fn keeps_native_outline(preset: &str, flipped: bool) -> bool {
    match preset {
        "rect" | "ellipse" | "roundRect" | "line" | "straightConnector1" => true,
        "bentConnector2" | "bentConnector3" => true,
        // `bracePair` keeps its filled body and stroked braces apart.
        "bracePair" => true,
        "homePlate"
        | "chevron"
        | "triangle"
        | "rtTriangle"
        | "diamond"
        | "rightArrow"
        | "leftArrow"
        | "pie"
        | "wedgeRectCallout"
        | "wedgeRoundRectCallout" => !flipped,
        _ => false,
    }
}

/// Resolve a `<a:prstGeom>`.
pub(super) fn resolve_preset(source: &GeometrySource<'_>) -> ResolvedGeometry {
    let native = || -> ShapeKind {
        let values: Vec<f64> = source.adjustments.iter().map(|(_, value)| *value).collect();
        super::shapes::prst_to_shape_kind(
            source.preset,
            emu_to_pt(source.width),
            emu_to_pt(source.height),
            source.flip_h,
            source.flip_v,
            source.head_end,
            source.tail_end,
            &values,
        )
    };
    let evaluated: Option<ParsedCustomGeometry> = evaluate_preset(
        source.preset,
        source.width,
        source.height,
        source.adjustments,
    );
    let text_rect: Option<GeometryTextRect> = evaluated
        .as_ref()
        .and_then(|geometry| geometry.text_rect)
        .map(|rect| flip_text_rect(rect, source.flip_h, source.flip_v))
        .filter(|rect| !is_full_box(rect));
    let outline = evaluated.filter(|geometry| {
        !keeps_native_outline(source.preset, source.flip_h || source.flip_v)
            && !geometry.subpaths.is_empty()
    });
    let Some(geometry) = outline else {
        return ResolvedGeometry {
            kind: native(),
            painted_paths: Vec::new(),
            text_rect,
        };
    };
    let mut resolved = resolve_paths(geometry.subpaths, geometry.painted_paths, source);
    if is_connector(source.preset) {
        // A connector only strokes, whatever its style's fill says.
        for path in &mut resolved.painted_paths {
            path.paint.tone = PathTone::Unfilled;
        }
    }
    ResolvedGeometry {
        text_rect,
        ..resolved
    }
}

/// Resolve a `<a:custGeom>` already flattened to subpaths.
pub(super) fn resolve_paths(
    mut subpaths: Vec<Subpath>,
    mut painted_paths: Vec<PaintedPath>,
    source: &GeometrySource<'_>,
) -> ResolvedGeometry {
    flip_subpaths(&mut subpaths, source.flip_h, source.flip_v);
    for path in &mut painted_paths {
        flip_subpaths(&mut path.subpaths, source.flip_h, source.flip_v);
    }
    // Line ends sit on an open outline, which is painted on its own.
    let has_ends: bool = source.head_end != ArrowHead::None || source.tail_end != ArrowHead::None;
    if painted_paths.is_empty() && has_ends && subpaths.iter().any(|subpath| !subpath.closed) {
        painted_paths = vec![PaintedPath {
            subpaths: subpaths.clone(),
            paint: PathPaint::default(),
        }];
    }
    ResolvedGeometry {
        kind: ShapeKind::Path { subpaths },
        painted_paths,
        text_rect: None,
    }
}

/// DrawingML applies `flipH`/`flipV` about the shape box's centre, and a path
/// normalized to that box mirrors on each axis (issue #1418).
pub(super) fn flip_subpaths(subpaths: &mut [Subpath], flip_h: bool, flip_v: bool) {
    for vertex in subpaths
        .iter_mut()
        .flat_map(|subpath| &mut subpath.vertices)
    {
        if flip_h {
            vertex.0 = 1.0 - vertex.0;
        }
        if flip_v {
            vertex.1 = 1.0 - vertex.1;
        }
    }
}

/// The text rectangle belongs to the geometry and mirrors with it.
pub(super) fn flip_text_rect(
    rect: GeometryTextRect,
    flip_h: bool,
    flip_v: bool,
) -> GeometryTextRect {
    let mut flipped = rect;
    if flip_h {
        flipped.left = 1.0 - rect.right;
        flipped.right = 1.0 - rect.left;
    }
    if flip_v {
        flipped.top = 1.0 - rect.bottom;
        flipped.bottom = 1.0 - rect.top;
    }
    flipped
}

fn is_full_box(rect: &GeometryTextRect) -> bool {
    const SLACK: f64 = 1e-6;
    rect.left.abs() < SLACK
        && rect.top.abs() < SLACK
        && (rect.right - 1.0).abs() < SLACK
        && (rect.bottom - 1.0).abs() < SLACK
}

/// The left, top, right and bottom that subpaths reach.
pub(super) fn reach<'a>(subpaths: impl IntoIterator<Item = &'a Subpath>) -> [f64; 4] {
    subpaths
        .into_iter()
        .flat_map(|subpath| &subpath.vertices)
        .fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |[left, top, right, bottom], &(x, y)| {
                [left.min(x), top.min(y), right.max(x), bottom.max(y)]
            },
        )
}

/// The part of its shape's linear gradient that one of several paths shows:
/// the gradient lies on all it paints, not on each face of it.
fn shown_part(
    gradient: &GradientFill,
    face: [f64; 4],
    drawn: [f64; 4],
    (width, height): (f64, f64),
) -> Option<(f64, f64)> {
    let (sin, cos) = gradient.angle.to_radians().sin_cos();
    // A box's middle along the gradient, and how long the gradient is on it.
    let along = |[left, top, right, bottom]: [f64; 4]| {
        (
            ((left + right) * width * cos + (top + bottom) * height * sin) / 2.0,
            (right - left) * width * cos.abs() + (bottom - top) * height * sin.abs(),
        )
    };
    let ((middle, length), (whole_middle, whole_length)) = (along(face), along(drawn));
    let middle: f64 = 0.5 + (middle - whole_middle) / whole_length;
    let reach: f64 = length / whole_length;
    if !middle.is_finite() || !reach.is_finite() || reach < 0.0 {
        return gradient.window;
    }
    // A line across the gradient has one of its colours all along.
    let reach: f64 = reach.max(1e-4);
    let (from, to) = gradient.window.unwrap_or((0.0, 1.0));
    let at = |share: f64| from + (to - from) * share;
    Some((at(middle - reach / 2.0), at(middle + reach / 2.0)))
}

/// Split a shape into one element per painted path, in the order the geometry
/// lists them, or keep it whole where it has just the one paint.
pub(super) fn paint_paths(
    element: FixedElement,
    painted_paths: &[PaintedPath],
    ends: (ArrowHead, ArrowHead),
) -> Vec<FixedElement> {
    if painted_paths.is_empty() {
        return vec![element];
    }
    let FixedElementKind::Shape(shape) = &element.kind else {
        return vec![element];
    };
    let mut shadow = shape.shadow.clone();
    let has_ends: bool = ends.0 != ArrowHead::None || ends.1 != ArrowHead::None;
    let mut elements: Vec<FixedElement> = Vec::new();
    let mut push = |shape: Shape| {
        elements.push(FixedElement {
            x: element.x,
            y: element.y,
            width: element.width,
            height: element.height,
            kind: FixedElementKind::Shape(shape),
        });
    };
    // PowerPoint lays a fill on the filled paths alone, and a line's gradient
    // on all of them, painted or not.
    let filled_box: [f64; 4] = reach(
        (painted_paths.iter())
            .filter(|path| path.paint.tone != PathTone::Unfilled)
            .flat_map(|path| &path.subpaths),
    );
    let whole_box: [f64; 4] = reach(painted_paths.iter().flat_map(|path| &path.subpaths));
    let size: (f64, f64) = (element.width, element.height);
    let line_on = |part: [f64; 4]| {
        shape.stroke_gradient.clone().map(|mut gradient| {
            if painted_paths.len() > 1 && gradient.path.is_none() {
                gradient.window = shown_part(&gradient, part, whole_box, size);
            }
            gradient
        })
    };
    for path in painted_paths {
        let filled: bool = path.paint.tone != PathTone::Unfilled
            && (shape.fill.is_some()
                || shape.gradient_fill.is_some()
                || shape.pattern_fill.is_some());
        let stroked: bool = path.paint.stroked && shape.stroke.is_some();
        if !filled && !stroked {
            continue;
        }
        let ended: Vec<&Subpath> = path
            .subpaths
            .iter()
            .filter(|subpath| has_ends && stroked && !subpath.closed)
            .collect();
        let mut toned: Shape = shape.clone();
        toned.kind = ShapeKind::Path {
            subpaths: path.subpaths.clone(),
        };
        toned.shadow = if filled || painted_paths.len() == 1 {
            shadow.take()
        } else {
            None
        };
        if filled {
            toned.fill = shape.fill.map(|color| path.paint.tone.apply(color));
            if let Some(gradient) = &mut toned.gradient_fill {
                if painted_paths.len() > 1 && gradient.path.is_none() {
                    gradient.window = shown_part(gradient, reach(&path.subpaths), filled_box, size);
                }
                for stop in &mut gradient.stops {
                    stop.color = path.paint.tone.apply(stop.color);
                }
            }
        } else {
            toned.fill = None;
            toned.gradient_fill = None;
            toned.pattern_fill = None;
        }
        toned.stroke_gradient = line_on(reach(&path.subpaths));
        if !stroked || !ended.is_empty() {
            // The renderer lays a gradient that spreads from a focus down on its
            // own and would give the outline left a line of its choice.
            let spreads: bool =
                (toned.gradient_fill.as_ref()).is_some_and(|gradient| gradient.path.is_some());
            toned.stroke = spreads.then_some(BorderSide {
                width: 0.0,
                color: Color::black(),
                style: BorderLineStyle::None,
                join: LineJoin::default(),
                cap: LineCap::default(),
            });
        }
        if toned.stroke.is_some() || filled {
            push(toned.clone());
        }
        // Only a subpath left open has ends; the closed ones beside it keep
        // the plain outline.
        if !ended.is_empty() && path.subpaths.iter().any(|subpath| subpath.closed) {
            let mut outline: Shape = shape.clone();
            outline.fill = None;
            outline.gradient_fill = None;
            outline.pattern_fill = None;
            outline.shadow = None;
            let closed: Vec<Subpath> = (path.subpaths.iter())
                .filter(|subpath| subpath.closed)
                .cloned()
                .collect();
            outline.stroke_gradient = line_on(reach(&closed));
            outline.kind = ShapeKind::Path { subpaths: closed };
            push(outline);
        }
        for subpath in ended {
            let mut line: Shape = shape.clone();
            line.fill = None;
            line.gradient_fill = None;
            line.pattern_fill = None;
            line.shadow = None;
            line.stroke_gradient = line_on(reach([subpath]));
            line.kind = ShapeKind::Polyline {
                points: subpath
                    .vertices
                    .iter()
                    .map(|(x, y)| (x * element.width, y * element.height))
                    .collect(),
                head_end: ends.0,
                tail_end: ends.1,
            };
            push(line);
        }
    }
    elements
}

#[cfg(test)]
#[path = "pptx_preset_geometry_tests.rs"]
mod tests;
