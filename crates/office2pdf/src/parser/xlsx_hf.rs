use super::xlsx_cells::{NormalFont, ThemeFontSlot};
use super::xlsx_style::resolve_style_color;
use crate::error::ConvertWarning;
use crate::ir::{
    Alignment, Color, HFInline, HeaderFooter, HeaderFooterParagraph, ImageData, PairKerning,
    ParagraphStyle, Run, TextStyle, VerticalTextAlign,
};
use crate::parser::xml_util::parse_hex_color;

/// One run of header/footer text and the face it takes.
///
/// A section's `&"Font,Style"` and `&<n>` codes apply to everything after them,
/// so a section is a sequence of these rather than one string (issue #633).
#[derive(Clone, Default)]
pub(super) struct HfSegment {
    text: String,
    family: Option<String>,
    size_pt: Option<f64>,
    color: Option<Color>,
    bold: bool,
    italic: bool,
    /// `&U`, or `&E`, whose second line is not drawn.
    underline: bool,
    strikethrough: bool,
    vertical_align: Option<VerticalTextAlign>,
}

impl HfSegment {
    /// The style this segment's runs carry. `bold`/`italic` stay `None` when
    /// unset so the renderer's own default survives, rather than being pinned
    /// to `false` by a section that named no style word.
    fn text_style(&self) -> TextStyle {
        TextStyle {
            font_family: self.family.clone(),
            east_asian_font_family: self.family.clone(),
            font_size: self.size_pt,
            color: self.color,
            bold: self.bold.then_some(true),
            italic: self.italic.then_some(true),
            underline: self.underline.then_some(true),
            strikethrough: self.strikethrough.then_some(true),
            vertical_align: self.vertical_align,
            // Excel kerns no header or footer, whatever pairs its font has.
            pair_kerning: Some(PairKerning::Never),
            ..TextStyle::default()
        }
    }
}

/// Append a string to the section's open segment.
fn push_str(section: &mut [HfSegment], text: &str) {
    if let Some(last) = section.last_mut() {
        last.text.push_str(text);
    }
}

/// Append a character to the section's open segment.
fn push_char(section: &mut [HfSegment], ch: char) {
    if let Some(last) = section.last_mut() {
        last.text.push(ch);
    }
}

/// Start a new segment carrying `style`, reusing the open one while it is still
/// empty so a run of codes does not leave blanks behind.
///
/// `style` is cloned from the previous segment to inherit the face and size a
/// code did not change, so its text has to be dropped or the new segment
/// repeats what came before it.
fn open_segment(section: &mut Vec<HfSegment>, mut style: HfSegment) {
    style.text.clear();
    match section.last_mut() {
        Some(last) if last.text.is_empty() => *last = style,
        _ => section.push(style),
    }
}

/// Sentinel standing for a decoded line break inside a section, alongside the
/// `\x01`/`\x02` page-number ones. A raw `\r` cannot serve: it would have to
/// survive `build_segment_elements`' catch-all and reach the renderer.
const LINE_BREAK_SENTINEL: char = '\x03';

/// Sentinel standing for an `&G` picture inside a section.
const PICTURE_SENTINEL: char = '\x04';
const PICTURE_SENTINEL_STR: &str = "\x04";

/// What a header/footer string's fields print beyond the workbook's own text.
///
/// `None` leaves a field empty, with a warning naming it.
#[derive(Clone, Copy, Default)]
pub(super) struct HfFields<'a> {
    /// `&A`: the worksheet name.
    pub(super) sheet_name: &'a str,
    /// `&F`: the workbook's file name.
    pub(super) file_name: Option<&'a str>,
    /// `&Z`: the folder the workbook is in, ending in a path separator.
    pub(super) folder_path: Option<&'a str>,
    /// `&D`: the print date.
    pub(super) print_date: Option<&'a str>,
    /// `&T`: the print time.
    pub(super) print_time: Option<&'a str>,
    /// `&G`: the picture of the left, centre and right section.
    pub(super) pictures: [Option<&'a ImageData>; 3],
    /// The colours `&K` names by theme slot, as in `&K04+000`.
    pub(super) theme: Option<&'a umya_spreadsheet::structs::drawing::Theme>,
}

/// The theme slot and tint of an `&KTTSNNN` colour code's six characters: a
/// two-digit slot, a sign and a percentage of tint (`04+039` is accent 1, 39%
/// lighter).
fn theme_color_code(code: &str) -> Option<(u32, f64)> {
    let code: &[u8] = code.as_bytes();
    let &[t1, t2, sign @ (b'+' | b'-'), n1, n2, n3] = code else {
        return None;
    };
    let digits: [u8; 5] = [t1, t2, n1, n2, n3];
    if !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let [t1, t2, n1, n2, n3] = digits.map(|digit| u32::from(digit - b'0'));
    let percent: f64 = f64::from(n1 * 100 + n2 * 10 + n3).min(100.0);
    let sign: f64 = if sign == b'-' { -1.0 } else { 1.0 };
    Some((t1 * 10 + t2, sign * percent / 100.0))
}

/// Decode ECMA-376's `_xHHHH_` escapes (§22.9.2.19, `ST_Xstring`), the form a
/// spreadsheet string uses for a character it cannot carry directly.
///
/// `_x005F_` is the escape for a literal underscore, and decoding it here —
/// without rescanning what it produces — is what lets a genuine `_x000D_` in
/// the *text* survive as seven characters rather than turning into a line
/// break (issue #929). The four hex digits are case-insensitive per the schema.
///
/// Anything that is not a well-formed escape is passed through, so a lone
/// underscore costs nothing.
fn decode_xstring_escapes(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out: String = String::with_capacity(text.len());
    let mut index: usize = 0;
    while index < chars.len() {
        if let Some(decoded) = xstring_escape_at(&chars, index) {
            out.push(decoded);
            index += XSTRING_ESCAPE_LEN;
        } else {
            out.push(chars[index]);
            index += 1;
        }
    }
    out
}

/// `_xHHHH_` is always seven characters.
const XSTRING_ESCAPE_LEN: usize = 7;

/// The character the escape starting at `index` names, if one starts there.
fn xstring_escape_at(chars: &[char], index: usize) -> Option<char> {
    let escape: &[char] = chars.get(index..index + XSTRING_ESCAPE_LEN)?;
    if escape[0] != '_' || !escape[1].eq_ignore_ascii_case(&'x') || escape[6] != '_' {
        return None;
    }
    let mut code: u32 = 0;
    for digit in &escape[2..6] {
        code = code * 16 + digit.to_digit(16)?;
    }
    char::from_u32(code)
}

/// Parse an Excel header/footer format string into IR HeaderFooter.
///
/// Excel format strings use `&L`, `&C`, `&R` to define left/center/right sections,
/// `&P` for current page number, `&N` for total page count, and `&A` for the
/// worksheet name.
///
/// `sheet_name` resolves `&A`. It is a component of Excel's built-in "Sheet
/// name" header, so it turns up in files nobody customised.
///
/// `normal_font` is the workbook's Normal font, which every run before the
/// string's first face, size, or colour code takes — the same style an
/// unstyled cell inherits. Leaving the family unstated sent those runs to a
/// serif that nothing else on the sheet used (issue #951); leaving size and
/// colour unstated made a 10pt themed prefix print at the renderer's ambient
/// 11pt in black (issue #1210). `None` when `xl/styles.xml` could not be read,
/// which leaves the style unstated rather than inventing one.
///
/// Codes naming data this parser does not hold print nothing here and warn
/// (issue #690): `&F`, `&Z`, `&D`, `&T` and `&G`. See
/// [`parse_hf_format_string_with_fields`] for the parse that fills them.
///
/// Returns `None` if the format string is empty.
#[cfg(test)]
pub(super) fn parse_hf_format_string(
    format_str: &str,
    sheet_name: &str,
    normal_font: Option<&NormalFont>,
    warnings: &mut Vec<ConvertWarning>,
) -> Option<HeaderFooter> {
    let fields = HfFields {
        sheet_name,
        ..HfFields::default()
    };
    parse_hf_format_string_with_fields(format_str, &fields, normal_font, warnings)
}

/// Parse an Excel header/footer format string, as `parse_hf_format_string`
/// does, with the values `fields` gives the codes that name more than the
/// sheet: `&F`, `&Z`, `&D`, `&T` and `&G`.
pub(super) fn parse_hf_format_string_with_fields(
    format_str: &str,
    fields: &HfFields<'_>,
    normal_font: Option<&NormalFont>,
    warnings: &mut Vec<ConvertWarning>,
) -> Option<HeaderFooter> {
    let sheet_name: &str = fields.sheet_name;
    // `ST_Xstring` escapes ride the whole string, under the `&` codes, so they
    // come off first — a decoded `_x000D_` then reaches the walk below as the
    // line break Excel means by it rather than as seven characters
    // (issue #929).
    let decoded: String = decode_xstring_escapes(format_str);
    let s = decoded.trim();
    if s.is_empty() {
        return None;
    }

    // Split into left/center/right sections. Each section is a run of
    // segments rather than one string, because `&"Font,Style"` and `&<n>`
    // change the face and size partway through a section and every run after
    // the code takes the new values (issue #633).
    // Seeded with the Normal font — the face it resolves to (issue #1380) —
    // so a run ahead of the first `&"Font"` code carries it; `open_segment`
    // clones the open segment's style, so a later code overrides it from that
    // point on and nothing else has to thread it.
    let opening_segment = || HfSegment {
        family: normal_font.map(|font| font.grid_family().to_string()),
        size_pt: normal_font.map(|font| font.size_pt),
        color: normal_font.and_then(|font| font.color),
        ..HfSegment::default()
    };
    let mut left: Vec<HfSegment> = vec![opening_segment()];
    let mut center: Vec<HfSegment> = vec![opening_segment()];
    let mut right: Vec<HfSegment> = vec![opening_segment()];
    let mut current = &mut center; // Default section is center if no &L/&C/&R prefix
    // Which of `fields.pictures` an `&G` in the current section prints.
    let mut section_index: usize = 1;

    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '&' && i + 1 < chars.len() {
            match chars[i + 1] {
                'L' => {
                    current = &mut left;
                    section_index = 0;
                    i += 2;
                }
                'C' => {
                    current = &mut center;
                    section_index = 1;
                    i += 2;
                }
                'R' => {
                    current = &mut right;
                    section_index = 2;
                    i += 2;
                }
                'B' => {
                    let mut next = current.last().cloned().unwrap_or_default();
                    next.bold = !next.bold;
                    open_segment(current, next);
                    i += 2;
                }
                // Excel turns each of these on and off again, as `&B`.
                code @ ('I' | 'U' | 'E' | 'S' | 'X' | 'Y') => {
                    let mut next = current.last().cloned().unwrap_or_default();
                    let toggled = |align: VerticalTextAlign| {
                        (next.vertical_align != Some(align)).then_some(align)
                    };
                    match code {
                        'I' => next.italic = !next.italic,
                        'S' => next.strikethrough = !next.strikethrough,
                        'X' => next.vertical_align = toggled(VerticalTextAlign::Superscript),
                        'Y' => next.vertical_align = toggled(VerticalTextAlign::Subscript),
                        _ => next.underline = !next.underline,
                    }
                    open_segment(current, next);
                    i += 2;
                }
                'P' => {
                    push_char(current, '\x01'); // Sentinel for page number
                    i += 2;
                }
                'N' => {
                    push_char(current, '\x02'); // Sentinel for total pages
                    i += 2;
                }
                '&' => {
                    // Escaped ampersand: && → &
                    push_char(current, '&');
                    i += 2;
                }
                '"' => {
                    // `&"Calibri,Bold"` — the face, and optionally a style
                    // word, for every run after it. `-` names the
                    // theme's body face and `+` its headings one, which Excel
                    // writes as `&"-,Bold"` and `&"+,Regular"`; without a
                    // theme face either keeps the current one.
                    i += 2; // skip &"
                    let start = i;
                    while i < chars.len() && chars[i] != '"' {
                        i += 1;
                    }
                    let spec: String = chars[start..i].iter().collect();
                    if i < chars.len() {
                        i += 1; // skip closing "
                    }
                    let mut parts = spec.splitn(2, ',');
                    let family = parts.next().unwrap_or("").trim();
                    let style = parts.next().unwrap_or("").trim();
                    let mut next = current.last().cloned().unwrap_or_default();
                    let theme_face = |slot: ThemeFontSlot| {
                        normal_font
                            .and_then(|font| font.theme_ui_script_faces.face(slot))
                            .map(str::to_string)
                    };
                    let face: Option<String> = match family {
                        "" => None,
                        "-" => theme_face(ThemeFontSlot::Minor),
                        "+" => theme_face(ThemeFontSlot::Major),
                        _ => Some(family.to_string()),
                    };
                    next.family = face.or(next.family);
                    // A style word replaces both flags: Excel writes
                    // "Regular" to turn them off again.
                    if !style.is_empty() {
                        let lower = style.to_ascii_lowercase();
                        next.bold = lower.contains("bold");
                        next.italic = lower.contains("italic");
                    }
                    open_segment(current, next);
                }
                c if c.is_ascii_digit() => {
                    // `&12` — the point size for every run after it.
                    i += 1; // skip &
                    let start = i;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                    let digits: String = chars[start..i].iter().collect();
                    let mut next = current.last().cloned().unwrap_or_default();
                    if let Ok(size) = digits.parse::<f64>()
                        && size > 0.0
                    {
                        next.size_pt = Some(size);
                    }
                    open_segment(current, next);
                }
                'K' => {
                    // Font colour: `&KRRGGBB`, or a theme slot and a tint,
                    // `&KTTSNNN`. Excel drops the two characters of any other
                    // form and prints what follows them as text.
                    i += 2;
                    let code: String = chars[i..chars.len().min(i + 6)].iter().collect();
                    let color: Option<Color> = if let Some((slot, tint)) = theme_color_code(&code) {
                        i += 6;
                        fields.theme.and_then(|theme| {
                            let mut color = umya_spreadsheet::Color::default();
                            color.set_theme_index(slot);
                            // A tint of nothing would still round the
                            // colour through Excel's HLS steps.
                            if tint != 0.0 {
                                color.set_tint(tint);
                            }
                            resolve_style_color(&color, Some(theme))
                        })
                    } else if code.len() == 6 && code.chars().all(|ch| ch.is_ascii_hexdigit()) {
                        i += 6;
                        parse_hex_color(&code)
                    } else {
                        None
                    };
                    if color.is_some() {
                        let mut next = current.last().cloned().unwrap_or_default();
                        next.color = color;
                        open_segment(current, next);
                    }
                }
                'A' => {
                    // Worksheet name. Excel's built-in "Sheet name" header is
                    // `&C&A`, so this turns up in files nobody customised; it
                    // used to fall through the catch-all and, being the whole
                    // section, took the paragraph with it (issue #690).
                    push_str(current, sheet_name);
                    i += 2;
                }
                code @ ('F' | 'Z' | 'D' | 'T' | 'G') => {
                    // Excel prints the workbook's file name (`&F`, without its
                    // extension, as Windows Excel shows it) and folder (`&Z`),
                    // the print date and time (`&D`, `&T`) and the section's
                    // picture (`&G`). A value the caller did not supply prints
                    // nothing and is reported, so a missing header is
                    // traceable to its cause.
                    let value: Option<&str> = match code {
                        'F' => fields.file_name,
                        'Z' => fields.folder_path,
                        'D' => fields.print_date,
                        'T' => fields.print_time,
                        _ => fields.pictures[section_index]
                            .is_some()
                            .then_some(PICTURE_SENTINEL_STR),
                    };
                    match value {
                        Some(value) => push_str(current, value),
                        None => {
                            let described = match code {
                                'F' => "&F (file name)",
                                'Z' => "&Z (file path)",
                                'D' => "&D (print date)",
                                'T' => "&T (print time)",
                                _ => "&G (picture)",
                            };
                            warnings.push(ConvertWarning::UnsupportedElement {
                                format: "XLSX".to_string(),
                                element: format!("header/footer field code {described}"),
                            });
                        }
                    }
                    i += 2;
                }
                _ => {
                    // The remaining codes are the toggles &O outline and &H
                    // shadow, plus section separators this parser does not model. They
                    // carry no text of their own, so skipping one changes how
                    // the header looks, never whether it appears. That is why
                    // they stay silent while the codes above warn.
                    i += 2;
                }
            }
        } else {
            // A decoded carriage return (or the line feed that may follow it)
            // breaks the section; the pair collapses to one break.
            match chars[i] {
                '\r' | '\n' => {
                    let already_broken = current
                        .last()
                        .is_some_and(|segment| segment.text.ends_with(LINE_BREAK_SENTINEL));
                    if !(chars[i] == '\n' && already_broken) {
                        push_char(current, LINE_BREAK_SENTINEL);
                    }
                }
                // A control character the escape named but that no run can
                // carry would otherwise reach the renderer as an unprintable
                // glyph. The two page-number sentinels are ours and cannot
                // appear here, since the codes that emit them are handled
                // above.
                other if other.is_control() => {}
                other => push_char(current, other),
            }
            i += 1;
        }
    }

    let mut paragraphs = Vec::new();

    // Build paragraph for each non-empty section
    let sections = [
        (&left, Alignment::Left, fields.pictures[0]),
        (&center, Alignment::Center, fields.pictures[1]),
        (&right, Alignment::Right, fields.pictures[2]),
    ];

    for (text, alignment, picture) in &sections {
        if text.iter().all(|segment| segment.text.is_empty()) {
            continue;
        }
        // One paragraph per line of the section. A line that carries no ink is
        // skipped, exactly as an empty section is: Excel seats a footer's text
        // against the band, so materialising a blank leading line would move
        // the visible label without any measurement asking for it. The break
        // still counts: it is what put the section on the rich-text path.
        let lines: Vec<Vec<HfSegment>> = split_section_lines(text);
        let sheet_section_is_rich: bool = section_is_rich(&lines);
        for line in &lines {
            let elements = build_hf_elements_with_picture(line, *picture);
            if !elements.is_empty() {
                paragraphs.push(HeaderFooterParagraph {
                    style: ParagraphStyle {
                        alignment: Some(*alignment),
                        ..ParagraphStyle::default()
                    },
                    elements,
                    border: None,
                    border_space: None,
                    frame: None,
                    sheet_section_is_rich,
                });
            }
        }
    }

    if paragraphs.is_empty() {
        None
    } else {
        Some(HeaderFooter {
            paragraphs,
            distance_from_edge: None,
            sheet_print_scale: None,
            shapes: Vec::new(),
        })
    }
}

/// Whether Excel draws a section through its rich-text path, which seats the
/// text one point lower — and a left section one point further left — than a
/// section drawn as one uniform run (issues #1552, #1728).
///
/// Native Excel-for-Mac exports of one-factor variants of
/// `tests/fixtures/xlsx/issue_1181_fit_to_height.xlsx` put every form that
/// splits the section's text on the lower seat — the 1pt `#` marker run a
/// Sensitivity label opens with, a face switch in the middle of the words,
/// and a bare `_x000D_` ahead of otherwise uniform text — while a colour,
/// face or size code ahead of *all* the text leaves the section on the plain
/// seat: the text is still one run. So the test is whether more than one
/// segment carries text on any line, or the section breaks a line at all,
/// blank lines included.
fn section_is_rich(lines: &[Vec<HfSegment>]) -> bool {
    lines.len() > 1
        || lines.iter().any(|line| {
            line.iter()
                .filter(|segment| !segment.text.is_empty())
                .count()
                > 1
        })
}

/// Split a section's segments at every [`LINE_BREAK_SENTINEL`], keeping each
/// piece's style.
///
/// A break can fall inside a segment as easily as between two, since the codes
/// that open a segment and the break that ends a line are independent
/// (issue #929).
fn split_section_lines(section: &[HfSegment]) -> Vec<Vec<HfSegment>> {
    let mut lines: Vec<Vec<HfSegment>> = Vec::new();
    let mut current: Vec<HfSegment> = Vec::new();
    for segment in section {
        let mut pieces = segment.text.split(LINE_BREAK_SENTINEL).peekable();
        while let Some(piece) = pieces.next() {
            current.push(HfSegment {
                text: piece.to_string(),
                ..segment.clone()
            });
            if pieces.peek().is_some() {
                lines.push(std::mem::take(&mut current));
            }
        }
    }
    lines.push(current);
    lines
}

/// Build HFInline elements from a section string, replacing sentinel chars
/// and printing `picture` where the section names `&G`.
fn build_hf_elements_with_picture(
    section: &[HfSegment],
    picture: Option<&ImageData>,
) -> Vec<HFInline> {
    let mut elements = Vec::new();
    for segment in section {
        let style: TextStyle = segment.text_style();
        build_segment_elements(&mut elements, &segment.text, &style, picture);
    }
    elements
}

/// Turn one segment's text into runs, expanding the page-number and picture
/// sentinels.
fn build_segment_elements(
    elements: &mut Vec<HFInline>,
    section: &str,
    style: &TextStyle,
    picture: Option<&ImageData>,
) {
    let mut current_text = String::new();

    for ch in section.chars() {
        match ch {
            PICTURE_SENTINEL => {
                if !current_text.is_empty() {
                    elements.push(HFInline::Run(Run {
                        text: std::mem::take(&mut current_text),
                        style: style.clone(),
                        href: None,
                        footnote: None,
                        inline_box: None,
                    }));
                }
                if let Some(picture) = picture {
                    elements.push(HFInline::Image(picture.clone()));
                }
            }
            '\x01' => {
                // Page number sentinel
                if !current_text.is_empty() {
                    elements.push(HFInline::Run(Run {
                        text: std::mem::take(&mut current_text),
                        style: style.clone(),
                        href: None,
                        footnote: None,
                        inline_box: None,
                    }));
                }
                elements.push(HFInline::PageNumber(style.clone()));
            }
            '\x02' => {
                // Total pages sentinel
                if !current_text.is_empty() {
                    elements.push(HFInline::Run(Run {
                        text: std::mem::take(&mut current_text),
                        style: style.clone(),
                        href: None,
                        footnote: None,
                        inline_box: None,
                    }));
                }
                elements.push(HFInline::TotalPages(style.clone()));
            }
            _ => {
                current_text.push(ch);
            }
        }
    }

    if !current_text.is_empty() {
        elements.push(HFInline::Run(Run {
            text: current_text,
            style: style.clone(),
            href: None,
            footnote: None,
            inline_box: None,
        }));
    }
}
