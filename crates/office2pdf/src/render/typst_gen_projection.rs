//! Elements drawn turned, sheared or squashed by a 3-D camera.

use std::fmt::Write;

use super::*;
use crate::ir::{ProjectedElement, ProjectionPivot};

/// Typst has no matrix transform, so the map is taken apart into a turn of a
/// horizontal shear of a stretch: `R(turn) · Shear(shear) · diag(x, y)`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Factors {
    turn_deg: f64,
    shear_deg: f64,
    stretch: (f64, f64),
}

fn factors([xx, xy, yx, yy]: [f64; 4]) -> Option<Factors> {
    let along: f64 = xx.hypot(yx);
    let area: f64 = xx * yy - xy * yx;
    // Seen edge on there is nothing to draw.
    if !area.is_finite() || along < 1e-3 || area.abs() < 1e-4 {
        return None;
    }
    let across: f64 = area / along;
    let shear: f64 = (xx * xy + yx * yy) / along / across;
    Some(Factors {
        turn_deg: yx.atan2(xx).to_degrees(),
        shear_deg: shear.atan().to_degrees(),
        stretch: (along, across),
    })
}

pub(super) fn write_projected(
    out: &mut String,
    projected: &ProjectedElement,
    ctx: &mut GenCtx,
) -> Result<(), ConvertError> {
    let element: &FixedElement = &projected.element;
    let Some(factors) = factors(projected.matrix) else {
        return Ok(());
    };
    let (width, height) = (element.width.max(0.0), element.height.max(0.0));
    let turned: bool = projected.rotation_deg != 0.0;
    if turned {
        let (dx, dy) = centre_pivot_shift(width, height, projected.rotation_deg, false, false);
        let _ = write!(
            out,
            "#move(dx: {}pt, dy: {}pt)[#rotate({}deg, origin: top + left, reflow: false)[",
            format_f64(dx),
            format_f64(dy),
            format_f64(projected.rotation_deg)
        );
    }

    out.push_str("#context {\n");
    match (&element.kind, projected.pivot) {
        (FixedElementKind::TextBox(text_box), ProjectionPivot::Text) => {
            write_text_pivot(out, text_box, (width, height))?;
        }
        _ => {
            let _ = writeln!(
                out,
                "let pivot = ({}pt, {}pt)",
                format_f64(width / 2.0),
                format_f64(height / 2.0)
            );
        }
    }
    let _ = write!(
        out,
        "move(dx: pivot.at(0), dy: pivot.at(1), rotate({}deg, origin: top + left, reflow: false, \
         skew(ax: {}deg, origin: top + left, reflow: false, \
         scale(x: {}%, y: {}%, origin: top + left, reflow: false, \
         move(dx: -pivot.at(0), dy: -pivot.at(1), box(width: {}pt, height: {}pt)[#place(top + left)[",
        format_f64(factors.turn_deg),
        format_f64(factors.shear_deg),
        format_f64(factors.stretch.0 * 100.0),
        format_f64(factors.stretch.1 * 100.0),
        format_f64(width),
        format_f64(height),
    );
    // The element is placed inside its own frame.
    let at_origin = FixedElement {
        x: 0.0,
        y: 0.0,
        ..element.clone()
    };
    generate_fixed_element(out, &at_origin, height, ctx)?;
    out.push_str("]])))))\n}\n");
    if turned {
        out.push_str("]]\n");
    }
    Ok(())
}

/// Define `pivot`, the centre of the block a box's text fills. The block is as
/// wide as its longest line and stands where the first paragraph's alignment
/// and the box's anchor put it.
fn write_text_pivot(
    out: &mut String,
    text_box: &TextBoxData,
    (width, height): (f64, f64),
) -> Result<(), ConvertError> {
    let padding: &Insets = &text_box.padding;
    let inner: (f64, f64) = (
        (width - padding.left - padding.right).max(0.0),
        (height - padding.top - padding.bottom).max(0.0),
    );
    let paragraphs: Vec<&Paragraph> = text_box
        .content
        .iter()
        .filter_map(|block| match block {
            Block::Paragraph(paragraph) => Some(paragraph),
            _ => None,
        })
        .collect();
    let (along, down): (f64, f64) = (
        match paragraphs
            .first()
            .and_then(|paragraph| paragraph.style.alignment)
        {
            Some(Alignment::Center) => 0.5,
            Some(Alignment::Right) => 1.0,
            _ => 0.0,
        },
        match text_box.vertical_align {
            TextBoxVerticalAlign::Top => 0.0,
            TextBoxVerticalAlign::Center => 0.5,
            TextBoxVerticalAlign::Bottom => 1.0,
        },
    );
    out.push_str("let text-block = measure(");
    if !text_box.no_wrap {
        let _ = write!(out, "width: {}pt, ", format_f64(inner.0));
    }
    out.push('[');
    for paragraph in paragraphs {
        let mut plain: Paragraph = paragraph.clone();
        plain.style.alignment = None;
        generate_fixed_text_paragraph(out, &plain, None, true, PowerPointBaselineMode::Disabled)?;
        out.push('\n');
    }
    out.push_str("])\n");
    let _ = writeln!(
        out,
        "let pivot = ({}pt + {} * ({}pt - text-block.width) + text-block.width / 2, \
         {}pt + {} * ({}pt - text-block.height) + text-block.height / 2)",
        format_f64(padding.left),
        format_f64(along),
        format_f64(inner.0),
        format_f64(padding.top),
        format_f64(down),
        format_f64(inner.1),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compose(factors: Factors) -> [f64; 4] {
        let (sin, cos) = factors.turn_deg.to_radians().sin_cos();
        let shear: f64 = factors.shear_deg.to_radians().tan();
        let (x, y) = factors.stretch;
        [
            cos * x,
            (cos * shear - sin) * y,
            sin * x,
            (sin * shear + cos) * y,
        ]
    }

    #[test]
    fn the_factors_make_the_matrix_again() {
        for matrix in [
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 1.0, -1.0, 0.0],
            [0.7, 0.1, -0.4, 0.8],
            [-0.7, 0.2, 0.3, 0.9],
        ] {
            let again: [f64; 4] = compose(factors(matrix).unwrap());
            for (a, b) in matrix.iter().zip(again) {
                assert!((a - b).abs() < 1e-9, "{matrix:?} {again:?}");
            }
        }
    }

    #[test]
    fn an_edge_on_element_has_no_factors() {
        assert_eq!(factors([0.0, 0.0, 0.0, 1.0]), None);
        assert_eq!(factors([1.0, 2.0, 2.0, 4.0]), None);
    }
}
