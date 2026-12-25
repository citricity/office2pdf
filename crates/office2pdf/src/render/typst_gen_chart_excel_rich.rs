//! Lines of a chart title or a data label whose runs look different.

use super::*;
use crate::ir::ChartRichRun;

/// Text of one look.
#[derive(Clone)]
struct Piece<'a> {
    text: String,
    face: Face<'a>,
    style: ChartTextStyle,
    attrs: String,
    underline: bool,
}

/// One line and the pieces it is made of.
#[derive(Default)]
struct RichLine<'a>(Vec<Piece<'a>>);

/// The lines of a string, broken where they overrun the room it has.
pub(super) struct RichText<'a> {
    lines: Vec<RichLine<'a>>,
    pub(super) width: f64,
    pub(super) height: f64,
    /// The chart whose title it is, which has its own rule of kerning.
    title_of: Option<&'a Chart>,
}

/// The height a line of `face` takes, and what of it is over the baseline.
fn extent_of(pieces: &[Piece]) -> (f64, f64) {
    let most = |of: fn(&Face) -> f64| {
        pieces
            .iter()
            .map(|piece| of(&piece.face))
            .fold(0.0, f64::max)
    };
    let line: f64 = most(|face| face.line);
    let under: f64 = most(|face| (face.line - face.ascent - face.descent) / 2.0 + face.descent);
    (line, line - under)
}

fn width_of(pieces: &[Piece]) -> f64 {
    let Some((last, before)) = pieces.split_last() else {
        return 0.0;
    };
    before
        .iter()
        .map(|piece| piece.face.width(&piece.text))
        .sum::<f64>()
        + last.face.width(last.text.trim_end())
}

impl<'a> RichText<'a> {
    /// `runs` in lines at most `max_w` wide; a run takes from `base` what it
    /// leaves open.
    pub(super) fn new(
        chart: &'a Chart,
        runs: impl Iterator<Item = (String, &'a ChartRichRun)>,
        base: ChartTextStyle,
        base_face: &'a Option<String>,
        base_pt: f64,
        max_w: f64,
    ) -> Self {
        let mut lines: Vec<RichLine> = vec![RichLine::default()];
        for (text, run) in runs {
            let style: ChartTextStyle = base.overridden_by(run.style);
            let own: &Option<String> = if run.typeface.is_some() {
                &run.typeface
            } else {
                base_face
            };
            let piece = Piece {
                text: String::new(),
                face: Face::new(
                    part_face(chart, own),
                    style.bold.unwrap_or(false),
                    style.size_pt.unwrap_or(base_pt),
                ),
                style,
                attrs: with_face_for(chart_axis_text_attrs(chart, style), chart, &text, own),
                underline: run.underline,
            };
            for (number, line) in text.split('\n').enumerate() {
                if number > 0 {
                    lines.push(RichLine::default());
                }
                // An empty piece still gives its line a height.
                if let Some(last) = lines.last_mut() {
                    last.0.push(Piece {
                        text: line.to_string(),
                        ..piece.clone()
                    });
                }
            }
        }
        let lines: Vec<RichLine> = lines
            .into_iter()
            .flat_map(|line| line.broken(max_w))
            .collect();
        RichText {
            width: lines
                .iter()
                .map(|line| width_of(&line.0))
                .fold(0.0, f64::max),
            height: lines.iter().map(|line| extent_of(&line.0).0).sum(),
            lines,
            title_of: None,
        }
    }

    pub(super) fn as_title(self, chart: &'a Chart) -> Self {
        RichText {
            title_of: Some(chart),
            ..self
        }
    }

    /// Write the lines centred on `x`, the first from `top` down.
    pub(super) fn write(&self, out: &mut String, x: f64, top: f64) {
        let mut top: f64 = top;
        for RichLine(pieces) in &self.lines {
            let (height, above): (f64, f64) = extent_of(pieces);
            let size: f64 = pieces
                .iter()
                .map(|piece| piece.face.size)
                .fold(0.0, f64::max);
            let markup: String = pieces
                .iter()
                .enumerate()
                .map(|(number, piece)| {
                    let text: &str = if number + 1 == pieces.len() {
                        piece.text.trim_end()
                    } else {
                        &piece.text
                    };
                    let inner = format!(
                        "#text(size: {}pt{})[{}]",
                        format_f64(piece.face.size),
                        piece.attrs,
                        match self.title_of {
                            Some(chart) => title_markup(chart, text, piece.style, piece.face.size),
                            None => escape_typst(text),
                        },
                    );
                    if piece.underline && !text.is_empty() {
                        format!("#underline[{inner}]")
                    } else {
                        inner
                    }
                })
                .collect();
            write_text(
                out,
                (x, top + above),
                Anchor::Center,
                width_of(pieces),
                size,
                "",
                &markup,
            );
            top += height;
        }
    }
}

impl<'a> RichLine<'a> {
    /// The line broken at its spaces where it is wider than `max_w`.
    fn broken(self, max_w: f64) -> Vec<RichLine<'a>> {
        if width_of(&self.0) <= max_w {
            return vec![self];
        }
        // Each word with the pieces it runs over and the space after it.
        let mut words: Vec<Vec<Piece>> = vec![Vec::new()];
        for piece in self.0 {
            for part in piece.text.split_inclusive(' ') {
                if let Some(word) = words.last_mut() {
                    word.push(Piece {
                        text: part.to_string(),
                        ..piece.clone()
                    });
                }
                if part.ends_with(' ') {
                    words.push(Vec::new());
                }
            }
        }
        let mut lines: Vec<RichLine> = Vec::new();
        let mut run_on: f64 = 0.0;
        for word in words.into_iter().filter(|word| !word.is_empty()) {
            let shown: f64 = width_of(&word);
            let taken: f64 = word.iter().map(|piece| piece.face.width(&piece.text)).sum();
            match lines.last_mut() {
                Some(line) if run_on + shown <= max_w => {
                    run_on += taken;
                    line.0.extend(word);
                }
                _ => {
                    run_on = taken;
                    lines.push(RichLine(word));
                }
            }
        }
        lines
    }
}
