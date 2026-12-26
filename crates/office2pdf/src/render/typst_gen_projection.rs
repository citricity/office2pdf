//! Elements drawn turned, sheared or squashed by a 3-D camera, and WordArt.

use std::fmt::Write;

use super::pptx_text_layout::seat;
use super::*;
use crate::ir::{
    EffectedElement, ProjectedElement, ProjectionPivot, UprightCharacters, WarpedText,
    WordArtSetting,
};
use crate::render::effects::{EFFECTS_MARKER, EFFECTS_TEXT_MARKER, ShapeEffects};
use crate::render::plain_text;
use crate::render::warp_outline::{is_known_warp, runs_along_tracks};
use crate::render::warped_text::{Fit, WordLines, warp_marker};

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

    // Both turns count when it comes to the diagonal.
    let turn_deg: f64 =
        off_the_diagonal(factors.turn_deg + projected.rotation_deg) - projected.rotation_deg;

    out.push_str("#context {\n");
    match (&element.kind, projected.pivot) {
        (FixedElementKind::TextBox(text_box), ProjectionPivot::Text) => {
            write_text_pivot(out, text_box, (width, height), ctx)?;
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
        format_f64(turn_deg),
        format_f64(factors.shear_deg),
        format_f64(factors.stretch.0 * 100.0),
        format_f64(factors.stretch.1 * 100.0),
        format_f64(width + UNWRAPPED_WIDTH_PT),
        format_f64(height + UNWRAPPED_WIDTH_PT),
    );
    // The element is placed inside its own frame, with room for text that
    // does not wrap.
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

/// Room for a line that does not wrap.
const UNWRAPPED_WIDTH_PT: f64 = 14_400.0;

/// Lay warped text out where it would stand unwarped, in a box marked for
/// [`super::super::warped_text`] to draw it along the warp.
pub(super) fn write_warped(
    out: &mut String,
    warped: &WarpedText,
    ctx: &mut GenCtx,
) -> Result<(), ConvertError> {
    let (width, height) = (
        warped.element.width.max(0.0),
        warped.element.height.max(0.0),
    );
    let mut element = FixedElement {
        x: 0.0,
        y: 0.0,
        ..warped.element.clone()
    };
    let turned: bool = warped.rotation_deg != 0.0;
    if turned {
        let (dx, dy) = centre_pivot_shift(width, height, warped.rotation_deg, false, false);
        let _ = write!(
            out,
            "#move(dx: {}pt, dy: {}pt)[#rotate({}deg, origin: top + left, reflow: false)[",
            format_f64(dx),
            format_f64(dy),
            format_f64(warped.rotation_deg)
        );
    }
    if let FixedElementKind::TextBox(text_box) = &mut element.kind
        && is_known_warp(&warped.preset)
    {
        let fit = Fit {
            wraps: !text_box.no_wrap,
            fills_track: warped.fills_track,
        };
        let word_lines: Option<WordLines> = warped
            .word_art
            .map(|setting| word_lines(setting, warped.rotation_deg, &text_box.content));
        // Stacked letters are warped as they stand. Other vertical text is
        // wrapped to the box's height and then warped level.
        let is_stacked: bool = text_box
            .powerpoint
            .as_ref()
            .is_some_and(|body| body.upright == UprightCharacters::All);
        if !is_stacked && text_box.text_rotation_deg.take().is_some() {
            std::mem::swap(&mut element.width, &mut element.height);
        }
        // Text on a track never wraps: it is set smaller when it is too long.
        text_box.no_wrap |= runs_along_tracks(&warped.preset);
        // Only the text's own shape counts, so an unwrapped line may have all
        // the room it needs.
        if text_box.no_wrap && is_stacked {
            element.height = UNWRAPPED_WIDTH_PT;
        } else if text_box.no_wrap {
            element.width = UNWRAPPED_WIDTH_PT;
        }
        text_box.auto_fit = false;
        text_box.vertical_align = TextBoxVerticalAlign::Top;
        let marker: String = warp_marker(
            &warped.preset,
            (width, height),
            &line_alignments(&text_box.content),
            &warped.adjustments,
            fit,
            warped.camera,
            word_lines.as_ref(),
        );
        let _ = write!(
            out,
            "#box(width: {}pt, height: {}pt, clip: true)[#place(top + left, metadata(\"{}\"))#place(top + left)[",
            format_f64(width),
            format_f64(height),
            escape_typst_string(&marker),
        );
        generate_fixed_element(out, &element, height, ctx)?;
        out.push_str("]]");
    } else {
        generate_fixed_element(out, &element, height, ctx)?;
    }
    if turned {
        out.push_str("]]\n");
    }
    Ok(())
}

/// Put a shape and its text in boxes marked for [`super::super::effects`] to
/// draw their effects around.
pub(super) fn write_effected(
    out: &mut String,
    effected: &EffectedElement,
    (width, height): (f64, f64),
    ctx: &mut GenCtx,
) -> Result<(), ConvertError> {
    let marker = ShapeEffects {
        effects: effected.effects.clone(),
        centre: (width / 2.0, height / 2.0),
        rotation_deg: effected.rotation_deg,
        text_casts: effected.text_casts,
    };
    let open = |out: &mut String| {
        let _ = write!(
            out,
            "#place(top + left, box(width: {0}pt, height: {0}pt, clip: true)[",
            format_f64(UNWRAPPED_WIDTH_PT),
        );
    };
    open(out);
    let _ = write!(
        out,
        "#place(top + left, metadata(\"{EFFECTS_MARKER}{}\"))",
        escape_typst_string(&serde_json::to_string(&marker).unwrap_or_default()),
    );
    for (elements, is_text) in [(&effected.body, false), (&effected.text, true)] {
        if elements.is_empty() {
            continue;
        }
        open(out);
        if is_text {
            let _ = write!(
                out,
                "#place(top + left, metadata(\"{EFFECTS_TEXT_MARKER}\"))"
            );
        }
        for element in elements {
            // The text of a group is told from its shapes to be left out of
            // the group's effects.
            let is_marked: bool =
                !is_text && plain_text::is_on() && crate::parser::pptx::is_text(&element.kind);
            if is_marked {
                open(out);
                let _ = write!(
                    out,
                    "#place(top + left, metadata(\"{EFFECTS_TEXT_MARKER}\"))"
                );
            }
            // Off the slide's own bottom edge nothing is cut short here.
            generate_fixed_element(out, element, UNWRAPPED_WIDTH_PT, ctx)?;
            if is_marked {
                out.push_str("])\n");
            }
        }
        out.push_str("])\n");
    }
    out.push_str("])\n");
    Ok(())
}

/// The lines of old-style WordArt from Word, of which blank ones are not laid
/// out but count.
fn word_lines(setting: WordArtSetting, rotation_deg: f64, content: &[Block]) -> WordLines {
    let is_written = |block: &Block| {
        matches!(block, Block::Paragraph(paragraph)
            if paragraph.runs.iter().any(|run| !run.text.trim().is_empty()))
    };
    let is_aligned: bool = setting
        .horizontal_align
        .or(setting.vertical_align)
        .is_some();
    WordLines {
        fit: setting.fit,
        rotation_deg: if is_aligned { rotation_deg } else { 0.0 },
        aligns: [setting.horizontal_align, setting.vertical_align],
        count: content.len(),
        written: (content.iter().enumerate())
            .filter(|(_, block)| is_written(block))
            .map(|(index, _)| index)
            .collect(),
    }
}

/// Each written line's alignment, as the share of the free width before it.
fn line_alignments(content: &[Block]) -> Vec<f64> {
    let mut alignments: Vec<f64> = Vec::new();
    for block in content {
        let Block::Paragraph(paragraph) = block else {
            continue;
        };
        let share: f64 = match paragraph.style.alignment {
            Some(Alignment::Center) => 0.5,
            Some(Alignment::Right) => 1.0,
            _ => 0.0,
        };
        let text: String = paragraph.runs.iter().map(|run| run.text.as_str()).collect();
        alignments.extend(
            text.split(['\n', '\u{b}'])
                .filter(|line| !line.trim().is_empty())
                .map(|_| share),
        );
    }
    alignments
}

/// Define `pivot`, the centre of the block a box's text fills. The block is as
/// wide as its longest line and stands where the first paragraph's alignment
/// and the box's anchor put it.
fn write_text_pivot(
    out: &mut String,
    text_box: &TextBoxData,
    (width, height): (f64, f64),
    ctx: &mut GenCtx,
) -> Result<(), ConvertError> {
    let padding: &Insets = &text_box.padding;
    let (left, inner_width) = seat(padding.left, width - padding.left - padding.right);
    let (top, inner_height) = seat(padding.top, height - padding.top - padding.bottom);
    let first: Option<Alignment> = text_box.content.first().and_then(|block| match block {
        Block::Paragraph(paragraph) => paragraph.style.alignment,
        Block::List(list) => list.items.first()?.content.first()?.style.alignment,
        _ => None,
    });
    let (along, down): (f64, f64) = (
        match first {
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
        let _ = write!(out, "width: {}pt, ", format_f64(inner_width));
    }
    out.push('[');
    write_powerpoint_relative_baseline_scope_open(out);
    for block in &text_box.content {
        match block {
            Block::Paragraph(paragraph) => {
                let mut plain: Paragraph = paragraph.clone();
                plain.style.alignment = None;
                generate_fixed_text_paragraph(
                    out,
                    &plain,
                    None,
                    true,
                    PowerPointBaselineMode::Disabled,
                )?;
            }
            block => generate_fixed_text_box_block(
                out,
                block,
                ctx,
                Some(inner_width),
                text_box.no_wrap,
                PowerPointBaselineMode::Top,
            )?,
        }
        out.push('\n');
    }
    out.push_str("] }])\n");
    let _ = writeln!(
        out,
        "let pivot = ({}pt + {} * ({}pt - text-block.width) + text-block.width / 2, \
         {}pt + {} * ({}pt - text-block.height) + text-block.height / 2)",
        format_f64(left),
        format_f64(along),
        format_f64(inner_width),
        format_f64(top),
        format_f64(down),
        format_f64(inner_height),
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
