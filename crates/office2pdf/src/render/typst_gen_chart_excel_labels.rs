//! A data label as Excel on Windows draws it: its text, the box and callout
//! around it, and where a moved one goes.

use super::*;
use crate::ir::{ChartSeries, ChartSeriesOutline, DataLabelFrame, DataLabels, PointDataLabel};

/// How far inside a bar's end its callout points.
pub(super) const BAR_TIP_PT: f64 = 14.4;
/// The widest a label grows before it wraps, as a share of the chart.
const WRAP_SHARE: f64 = 0.2;
/// The insets of a label's box.
const INSET_X_PT: f64 = 2.88;
const INSET_Y_PT: f64 = 1.44;
/// What a round of radius 1 cuts off the square around it.
const ROUND: f64 = 1.0 - std::f64::consts::FRAC_1_SQRT_2;
/// The corner radius of a round box, over its shorter side.
const CORNER_SHARE: f64 = 0.16667;
/// The straight end of a leader line, and how it meets a label with no box.
const LEADER_ELBOW_PT: f64 = 4.5;
const LEADER_TEXT_GAP_PT: f64 = 1.5;
const LEADER_DROP_PT: f64 = 3.2;
const LEADER_CALLOUT_RISE_PT: f64 = 4.6;

/// The contrast below which a label takes another colour.
const READABLE_CONTRAST: f64 = 4.5;
/// The contrast from which the light colour will do, even where the dark one
/// stands out more: Excel writes near white on an orange with 3.06.
const LIGHT_CONTRAST: f64 = 3.0;

/// How well two colours stand out from one another (WCAG): 1 to 21.
fn contrast(one: Color, other: Color) -> f64 {
    let light = |color: Color| -> f64 {
        [(color.r, 0.2126), (color.g, 0.7152), (color.b, 0.0722)]
            .iter()
            .map(|(channel, share)| {
                let value: f64 = f64::from(*channel) / 255.0;
                share
                    * if value <= 0.04045 {
                        value / 12.92
                    } else {
                        ((value + 0.055) / 1.055).powf(2.4)
                    }
            })
            .sum()
    };
    let (one, other): (f64, f64) = (light(one), light(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// The colour that stands out on `behind` where a label's own is hard to read
/// there: near white or near black, as Excel and PowerPoint take in the columns
/// of their newer charts.
pub(super) fn readable_color(chart: &Chart, series: &ChartSeries, behind: Color) -> Option<Color> {
    let own: Color = (series.data_labels.text_style.color)
        .or(chart.text_style.color)
        .unwrap_or(Color::new(0, 0, 0));
    if contrast(own, behind) >= READABLE_CONTRAST {
        return None;
    }
    let [light, dark] = [Color::new(254, 254, 254), Color::new(66, 66, 66)];
    let on: f64 = contrast(light, behind);
    Some(if on >= LIGHT_CONTRAST || on >= contrast(dark, behind) {
        light
    } else {
        dark
    })
}

/// One point's label, before it is placed.
pub(super) struct PointLabel<'a> {
    pub(super) face: Face<'a>,
    lines: Vec<String>,
    /// The lines of a text of the label's own.
    rich: Option<rich::RichText<'a>>,
    /// The size of the text, or of the room it has in a box that is larger.
    pub(super) text_w: f64,
    pub(super) text_h: f64,
    pub(super) position: Option<DataLabelPosition>,
    /// How far the label was moved, in points.
    pub(super) moved: Option<(f64, f64)>,
    /// Which parts of `moved` are the place of the label's box instead.
    from_edge: (bool, bool),
    /// Whether the label states a size of its own.
    pub(super) sized: bool,
    frame: Option<&'a DataLabelFrame>,
    attrs: String,
}

impl<'a> PointLabel<'a> {
    pub(super) fn new(
        chart: &'a Chart,
        series: &'a ChartSeries,
        index: usize,
        printed: &LabelText<'a>,
        (frame_w, frame_h): (f64, f64),
    ) -> Self {
        let text: &str = &printed.text;
        let labels: &DataLabels = &series.data_labels;
        let point: Option<&PointDataLabel> = labels.point(index);
        let own = point.and_then(|point| point.look.as_ref());
        let shared: ChartTextStyle = labels.text_style;
        let style: ChartTextStyle = own.map_or(shared, |own| ChartTextStyle {
            size_pt: own.text_style.size_pt.or(shared.size_pt),
            bold: own.text_style.bold.or(shared.bold),
            color: own.text_style.color.or(shared.color),
            ..shared
        });
        let typeface: &Option<String> = own
            .map(|own| &own.typeface)
            .filter(|own| own.is_some())
            .unwrap_or(&labels.typeface);
        let face = Face::new(
            part_face(chart, typeface),
            chart.text_style.resolved_bold(style).unwrap_or(false),
            style
                .size_pt
                .unwrap_or_else(|| data_label_text_pt(chart, labels)),
        );
        let frame: Option<&DataLabelFrame> = match own {
            Some(own) => own.frame.as_ref(),
            None => labels.frame.as_ref(),
        };
        let size: Option<(f64, f64)> = point.and_then(|point| point.size).map(|(w, h)| {
            (
                w * frame_w - 2.0 * INSET_X_PT,
                h * frame_h - 2.0 * INSET_Y_PT,
            )
        });
        let room: f64 = match size {
            Some((w, _)) => w.max(1.0),
            None => frame_w * WRAP_SHARE - 2.0 * INSET_X_PT,
        };
        let lines: Vec<String> = text
            .split('\n')
            .flat_map(|line| wrapped_at_spaces(line, room, &|part| face.width(part.trim_end())))
            // Spaces that end a line move nothing.
            .map(|line| line.trim_end().to_string())
            .collect();
        let rich = (!printed.runs.is_empty()).then(|| {
            let runs = printed.runs.iter().cloned();
            let base = ChartTextStyle {
                bold: shared.bold.or(chart.text_style.bold),
                ..shared
            };
            let base_pt: f64 = data_label_text_pt(chart, labels);
            rich::RichText::new(chart, runs, base, &labels.typeface, base_pt, room)
        });
        let mut label = PointLabel {
            face,
            lines,
            rich,
            text_w: 0.0,
            text_h: 0.0,
            position: point.and_then(|point| point.position),
            moved: point
                .and_then(|point| point.offset)
                .map(|(x, y)| (x * frame_w, y * frame_h)),
            from_edge: point.map_or((false, false), |point| point.offset_from_edge),
            sized: size.is_some(),
            frame,
            attrs: with_face_for(chart_axis_text_attrs(chart, style), chart, text, typeface),
        };
        label.measure();
        if let Some((w, h)) = size {
            label.text_w = label.text_w.max(w);
            label.text_h = label.text_h.max(h);
        }
        label
    }

    fn measure(&mut self) {
        if let Some(rich) = &self.rich {
            (self.text_w, self.text_h) = (rich.width, rich.height);
            return;
        }
        self.text_w = self.face.widest(&self.lines);
        self.text_h = self.lines.len() as f64 * self.face.line;
    }

    /// The height of the lines after the first.
    pub(super) fn lower_lines_pt(&self) -> f64 {
        match &self.rich {
            Some(rich) => (rich.height - self.face.line).max(0.0),
            None => self.lines.len().saturating_sub(1) as f64 * self.face.line,
        }
    }

    /// How much wider and higher than a plain one this label's box is.
    pub(super) fn spread(&self) -> (f64, f64) {
        let (w, h): (f64, f64) = (
            self.text_w + 2.0 * INSET_X_PT,
            self.text_h + 2.0 * INSET_Y_PT,
        );
        match self.preset() {
            Some("ellipse" | "wedgeEllipseCallout") => {
                let over: f64 = std::f64::consts::SQRT_2 - 1.0;
                (w * over, h * over)
            }
            Some("roundRect" | "wedgeRoundRectCallout") => {
                let cut: f64 = 2.0 * ROUND * CORNER_SHARE;
                let short: f64 = w.min(h) / (1.0 - cut);
                (cut * short, cut * short)
            }
            _ => (0.0, 0.0),
        }
    }

    /// Whether the box is a callout, with a tail to its mark.
    fn points_at_mark(&self) -> bool {
        self.preset()
            .is_some_and(|preset| preset.starts_with("wedge"))
    }

    fn preset(&self) -> Option<&str> {
        self.frame.and_then(|frame| frame.preset.as_deref())
    }

    /// The size of the label's box.
    fn extent(&self) -> (f64, f64) {
        let (wider, higher): (f64, f64) = self.spread();
        (
            self.text_w + 2.0 * INSET_X_PT + wider,
            self.text_h + 2.0 * INSET_Y_PT + higher,
        )
    }

    /// `centre`, moved as little as keeps the label's box in a chart of
    /// `frame`: the label of a bar that ends far off the plot stays in sight.
    pub(super) fn kept_inside(&self, centre: (f64, f64), frame: (f64, f64)) -> (f64, f64) {
        let (w, h): (f64, f64) = self.extent();
        let keep = |at: f64, extent: f64, room: f64| {
            let half: f64 = extent / 2.0;
            at.min(room - half).max(half)
        };
        (keep(centre.0, w, frame.0), keep(centre.1, h, frame.1))
    }

    /// The label's middle, given the one it has unless it is moved.
    fn middle(&self, centre: (f64, f64)) -> (f64, f64) {
        let Some((dx, dy)) = self.moved else {
            return centre;
        };
        let (w, h): (f64, f64) = self.extent();
        let along = |edge: bool, moved: f64, extent: f64, from: f64| {
            moved + if edge { extent / 2.0 } else { from }
        };
        (
            along(self.from_edge.0, dx, w, centre.0),
            along(self.from_edge.1, dy, h, centre.1),
        )
    }

    /// Write the label about `centre`, or as far from it as it was moved, with
    /// its callout pointing at `aim`.
    pub(super) fn write(&self, out: &mut String, centre: (f64, f64), aim: (f64, f64)) {
        let (x, y): (f64, f64) = self.middle(centre);
        if let Some(frame) = self.frame {
            self.write_frame(out, frame, (x, y), aim);
        }
        if let Some(rich) = &self.rich {
            return rich.write(out, x, y - rich.height / 2.0);
        }
        let above: f64 = self.lines.len().saturating_sub(1) as f64 * self.face.line / 2.0;
        for (number, line) in self.lines.iter().enumerate() {
            write_text(
                out,
                (
                    x,
                    y - above + self.face.seat() + number as f64 * self.face.line,
                ),
                Anchor::Center,
                self.face.width(line),
                self.face.size,
                &self.attrs,
                &escape_typst(line),
            );
        }
    }

    fn write_frame(
        &self,
        out: &mut String,
        frame: &DataLabelFrame,
        (x, y): (f64, f64),
        aim: (f64, f64),
    ) {
        let (w, h): (f64, f64) = self.extent();
        let preset: &str = self.preset().unwrap_or("rect");
        let mut adjust: Vec<f64> = frame.adjust.clone();
        if self.points_at_mark() {
            adjust = vec![(aim.0 - x) / w * 1e5, (aim.1 - y) / h * 1e5];
            if preset == "wedgeRoundRectCallout" {
                adjust.push(CORNER_SHARE * 1e5);
            }
        }
        let drawn = Shape {
            kind: crate::parser::pptx::shapes::prst_to_shape_kind(
                preset,
                w,
                h,
                false,
                false,
                ArrowHead::None,
                ArrowHead::None,
                &adjust,
            ),
            fill: frame.fill,
            gradient_fill: None,
            pattern_fill: None,
            stroke: frame.outline.as_ref().map(|line| BorderSide {
                width: line.width_pt,
                color: line.color,
                style: BorderLineStyle::Solid,
                join: LineJoin::default(),
                cap: LineCap::default(),
            }),
            rotation_deg: None,
            opacity: None,
            stroke_opacity: None,
            stroke_gradient: None,
            shadow: None,
        };
        let _ = write!(
            out,
            "#place(top + left, dx: {}pt, dy: {}pt)[",
            format_f64(x - w / 2.0),
            format_f64(y - h / 2.0)
        );
        generate_shape(out, &drawn, w, h, &mut GenCtx::new());
        out.push_str("]\n");
    }

    /// The line from the slice's `edge` to a label moved from `centre`.
    pub(super) fn write_leader(
        &self,
        out: &mut String,
        line: &ChartSeriesOutline,
        edge: (f64, f64),
        centre: (f64, f64),
    ) {
        if self.moved.is_none() && !self.sized {
            return;
        }
        let (x, y): (f64, f64) = self.middle(centre);
        let gap: f64 = if self.frame.is_some() || self.sized {
            INSET_X_PT + self.spread().0 / 2.0
        } else {
            LEADER_TEXT_GAP_PT
        };
        let half_w: f64 = self.text_w / 2.0 + gap;
        let (elbow, end): ((f64, f64), (f64, f64)) = if (edge.0 - x).abs() <= half_w {
            let side: f64 = (edge.1 - y).signum();
            let foot: f64 = y + side * self.text_h / 2.0;
            ((edge.0, foot + side * LEADER_ELBOW_PT), (edge.0, foot))
        } else {
            let side: f64 = (edge.0 - x).signum();
            let foot: f64 = x + side * half_w;
            let level: f64 = y + if self.points_at_mark() {
                -LEADER_CALLOUT_RISE_PT
            } else {
                LEADER_DROP_PT
            };
            ((foot + side * LEADER_ELBOW_PT, level), (foot, level))
        };
        let _ = writeln!(
            out,
            "#place(top + left, curve(stroke: {}pt + {}, curve.move(({}pt, {}pt)), curve.line(({}pt, {}pt)), curve.line(({}pt, {}pt))))",
            format_f64(line.width_pt),
            chart_text_paint(&line.color, line.alpha),
            format_f64(edge.0),
            format_f64(edge.1),
            format_f64(elbow.0),
            format_f64(elbow.1),
            format_f64(end.0),
            format_f64(end.1),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: (f64, f64) = (400.0, 200.0);
    const FLAGS: &str = r#"<c:showVal val="1"/>"#;

    /// A pie of 3 and 7 whose labels stand in callouts, with `points` as the
    /// labels of their own.
    fn chart(points: &str) -> Chart {
        let xml = format!(
            r#"<c:chartSpace xmlns:c="c" xmlns:a="a" xmlns:c15="c15"><c:chart><c:plotArea><c:pieChart><c:ser><c:idx val="0"/><c:dLbls>{points}<c:spPr><a:solidFill><a:srgbClr val="FFFFCC"/></a:solidFill></c:spPr>{FLAGS}<c:showLeaderLines val="1"/><c:extLst><c:ext><c15:spPr><a:prstGeom prst="wedgeRectCallout"><a:avLst/></a:prstGeom></c15:spPr></c:ext></c:extLst></c:dLbls><c:val><c:numLit><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>7</c:v></c:pt></c:numLit></c:val></c:ser></c:pieChart></c:plotArea></c:chart></c:chartSpace>"#
        );
        let none = Default::default();
        let scheme = crate::parser::drawingml::SchemeColors {
            colors: &none,
            aliases: &Default::default(),
        };
        crate::parser::chart::parse_chart_xml(&xml, &scheme).expect("chart parses")
    }

    fn drawn(chart: &Chart) -> String {
        let mut out = String::new();
        PointLabel::new(chart, &chart.series[0], 0, &"3".into(), FRAME).write(
            &mut out,
            (100.0, 50.0),
            (100.0, 90.0),
        );
        out
    }

    /// A label stands in its series' box, whose tail runs to the mark, unless
    /// it is formatted by itself.
    #[test]
    fn a_label_stands_in_its_callout() {
        let bare = drawn(&chart(""));
        assert!(bare.contains("polygon") && bare.contains("rgb(255, 255, 204)"));
        let own = format!(
            r#"<c:dLbl><c:idx val="0"/><c:txPr><a:p><a:pPr><a:defRPr sz="1400"/></a:pPr></a:p></c:txPr>{FLAGS}</c:dLbl>"#
        );
        let own = drawn(&chart(&own));
        assert!(!own.contains("polygon") && own.contains("14pt"), "{own}");
    }

    /// Numbers that are none, or lie far off the chart, move no label, and a
    /// highlight's colour is not the text's.
    #[test]
    fn a_labels_numbers_and_colours_are_its_own() {
        let own = chart(&format!(
            r#"<c:dLbl><c:idx val="0"/><c:layout><c:manualLayout><c:x val="NaN"/><c:y val="1e300"/></c:manualLayout></c:layout><c:tx><c:rich><a:p><a:r><a:rPr><a:ln><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:ln><a:solidFill><a:srgbClr val="010203"/></a:solidFill><a:highlight><a:srgbClr val="FFFF00"/></a:highlight></a:rPr><a:t>x</a:t></a:r></a:p></c:rich></c:tx>{FLAGS}<c:extLst><c:ext><c15:layout><c:manualLayout><c:w val="inf"/><c:h val="0.1"/></c:manualLayout></c15:layout></c:ext></c:extLst></c:dLbl>"#
        ));
        let label = own.series[0].data_labels.point(0).expect("its own label");
        assert_eq!((label.offset, label.size), (None, None));
        let look = label.look.as_ref().expect("a look");
        assert_eq!(look.text_style.color, Some(Color { r: 1, g: 2, b: 3 }));
    }

    /// A moved label goes the stated share of the chart from its place, and a
    /// line joins it to its slice.
    #[test]
    fn a_moved_label_goes_its_share_of_the_chart() {
        let moved = chart(&format!(
            r#"<c:dLbl><c:idx val="0"/><c:layout><c:manualLayout><c:x val="0.1"/><c:y val="-0.25"/></c:manualLayout></c:layout>{FLAGS}</c:dLbl>"#
        ));
        let series = &moved.series[0];
        let line = series.data_labels.leader_lines.expect("leader lines");
        let leader = |index: usize| {
            let mut out = String::new();
            let label = PointLabel::new(&moved, series, index, &"3".into(), FRAME);
            label.write_leader(&mut out, &line, (60.0, 80.0), (100.0, 50.0));
            (label.moved, out)
        };
        let (offset, line) = leader(0);
        let (dx, dy) = offset.expect("a moved label");
        assert!((dx - 40.0).abs() < 1e-9 && (dy + 50.0).abs() < 1e-9);
        assert!(line.contains("curve.move((60pt, 80pt))"), "{line}");
        assert_eq!(leader(1), (None, String::new()));

        // Or to the place it states, by the corner of its box.
        let placed = chart(&format!(
            r#"<c:dLbl><c:idx val="0"/><c:layout><c:manualLayout><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.1"/><c:y val="0.25"/></c:manualLayout></c:layout>{FLAGS}</c:dLbl>"#
        ));
        let label = PointLabel::new(&placed, &placed.series[0], 0, &"3".into(), FRAME);
        let (w, h) = label.extent();
        assert_eq!(
            label.middle((300.0, 150.0)),
            (40.0 + w / 2.0, 50.0 + h / 2.0)
        );
    }
}
