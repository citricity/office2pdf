use std::borrow::Cow;

use crate::ir::{BorderLineStyle, BorderSide, CellBorder, Color, LineCap, LineJoin, TextStyle};
use crate::parser::xml_util::parse_argb_color;

use super::windows_fonts::{DeclaredFont, windows_substitute_family};
use super::xlsx_cells::ThemeFontSlot;

/// Resolve a style colour, following `<color theme="N" tint="T"/>` into the
/// workbook's colour scheme.
///
/// A themed colour carries no `rgb`, so `get_argb()` returns the empty string
/// for it and every themed run, fill and border fell back to the renderer's
/// default — a workbook styled entirely from its theme came out black
/// (issue #853). `get_argb_with_theme` indexes umya's colour map, which is
/// `[lt1, dk1, lt2, dk2, accent1..6, hlink, folHlink]` — the ECMA-376 order,
/// including the light/dark swap on slots 0 and 1 — and applies `tint` to the
/// resolved luminance.
///
/// `theme` is `None` when the workbook ships no readable theme part; an
/// explicit `rgb` still resolves, and a themed colour is left unset rather
/// than guessed.
pub(crate) fn resolve_style_color(
    color: &umya_spreadsheet::Color,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
) -> Option<Color> {
    if *color.get_indexed() == SYSTEM_BACKGROUND_INDEX {
        return Some(Color::white());
    }
    if let Some(color) = workbook_palette_color(color) {
        return Some(color);
    }
    match theme {
        Some(theme) => parse_argb_color(&color.get_argb_with_theme(theme)),
        None => parse_argb_color(color.get_argb()),
    }
}

thread_local! {
    /// The `<colors><indexedColors>` table of the workbook being parsed.
    static WORKBOOK_PALETTE: std::cell::RefCell<Option<Vec<Option<Color>>>> =
        const { std::cell::RefCell::new(None) };
}

/// Installs a workbook's own indexed palette for [`resolve_style_color`]
/// while it lives, and restores the previous one when dropped.
///
/// umya resolves `indexed="N"` through the default palette only, so a
/// workbook that redefines its palette had its fills, fonts and borders
/// painted in the default colours: a light grey fill came out dark magenta
/// (issue #2603).
pub(crate) struct WorkbookPaletteGuard(Option<Vec<Option<Color>>>);

impl WorkbookPaletteGuard {
    pub(crate) fn install(palette: Option<Vec<Option<Color>>>) -> Self {
        Self(WORKBOOK_PALETTE.with(|slot| slot.replace(palette)))
    }
}

impl Drop for WorkbookPaletteGuard {
    fn drop(&mut self) {
        let previous = self.0.take();
        WORKBOOK_PALETTE.with(|slot| *slot.borrow_mut() = previous);
    }
}

/// The colour index of the system's window background; 64 is its foreground.
const SYSTEM_BACKGROUND_INDEX: u32 = 65;

/// `color`'s entry in the installed workbook palette, if it names one.
///
/// umya reports an unset index as 0, so index 0 (black in every palette Excel
/// writes) is left to umya; an index past the table (64 and 65 are the system
/// foreground and background) is too.
fn workbook_palette_color(color: &umya_spreadsheet::Color) -> Option<Color> {
    let index = *color.get_indexed() as usize;
    if index == 0 {
        return None;
    }
    WORKBOOK_PALETTE.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|palette| palette.get(index).copied().flatten())
    })
}

/// Map an Excel border style name to its printed band width in points.
///
/// Measured directly on a native Excel 16.111 one-factor probe against
/// golden-mock GT traces (issue #619): every border prints as a filled band
/// anchored to the grid boundary — `thin` and `hair` 1pt, `medium` 2pt,
/// `thick` 3pt. The earlier 0.5/1.75/2.5 values (issue #487) were calibrated
/// for Typst strokes centred on the boundary; the direct probe supersedes
/// that indirect scaling.
pub(super) fn border_style_to_width(style: &str) -> Option<f64> {
    match style {
        // `hair` shares `thin`'s 1pt band; only its dotted texture differs.
        "hair" => Some(1.0),
        "thin" | "dashed" | "dotted" | "dashDot" | "dashDotDot" => Some(1.0),
        // A double rule is drawn as two 1pt bands with a 1pt gap between
        // them, so each band carries the `thin` weight rather than the
        // combined one.
        "double" => Some(1.0),
        "medium" | "mediumDashed" | "mediumDashDot" | "mediumDashDotDot" | "slantDashDot" => {
            Some(2.0)
        }
        "thick" => Some(3.0),
        _ => None, // "none" or unknown
    }
}

/// Extract font styling from a cell's style into an IR TextStyle.
///
/// A cell with no style of its own uses `cellXfs[0]`, whose font is the
/// workbook Normal font; umya reports no font for such a cell, so
/// `normal_font` carries it in from `styles.xml` directly. Without it the
/// renderer picks its own default family and size, and a spreadsheet in a
/// sans-serif Normal font rendered serif (issue #462).
pub(super) fn extract_cell_text_style(
    cell: &umya_spreadsheet::Cell,
    normal_font: Option<&super::xlsx_cells::NormalFont>,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
) -> TextStyle {
    let style = cell.get_style();
    let Some(font) = style.get_font() else {
        return normal_font_text_style(normal_font);
    };

    let bold = if *font.get_bold() { Some(true) } else { None };
    let italic = if *font.get_italic() { Some(true) } else { None };
    // Font::get_underline() reads the raw enum value, whose library default is
    // "single" even when the style has no <u> element at all. get_val() checks
    // element presence, so only explicit underlines survive.
    let underline = match font.get_font_underline().get_val() {
        umya_spreadsheet::UnderlineValues::None => None,
        _ => Some(true),
    };
    let strikethrough = if *font.get_strikethrough() {
        Some(true)
    } else {
        None
    };

    // A font the cell style names wins; otherwise the cell inherits the
    // workbook Normal font. Calibri is not special-cased: it is the most
    // common Normal font, and dropping it left those workbooks to the
    // renderer's serif default (issue #462). Either way the face is the one
    // Excel resolves: a `<scheme>` defers it to the theme (issue #1380).
    let font_name: &str = font.get_name();
    let font_family: Option<String> = if font_name.is_empty() {
        normal_font.map(|normal| normal.grid_family().to_string())
    } else {
        Some(printed_font_family(font, normal_font).into_owned())
    };

    let raw_size: f64 = *font.get_size();
    let font_size: Option<f64> = if raw_size > 0.0 {
        Some(raw_size)
    } else {
        normal_font.map(|normal| normal.size_pt)
    };

    // Font color. An explicit `FF000000` is still skipped so the renderer's
    // own default black stands; a themed colour carries no `rgb` at all and is
    // resolved through the workbook's colour scheme instead (issue #853).
    let color: Option<Color> = if font.get_color().get_argb() == "FF000000" {
        None
    } else {
        resolve_style_color(font.get_color(), theme)
    };

    TextStyle {
        line_box: None,
        font_family,
        // A workbook states one font per cell; XLSX has no per-script slot.
        east_asian_font_family: None,
        font_size,
        bold,
        italic,
        underline,
        underline_style: None,
        underline_color: None,
        strikethrough,
        double_strikethrough: None,
        color,
        // `xf/font/color` states no opacity, so cell ink is always opaque.
        color_alpha: None,
        glyph_fill: None,
        glyph_outline: None,
        effects: None,
        line_language: None,
        decimal_comma: None,
        script_fonts: None,
        highlight: None,
        vertical_align: None,
        baseline_shift: None,
        all_caps: None,
        small_caps: None,
        letter_spacing: None,
        // XLSX has no kerning concept at all, so the renderer's own default
        // stands (issue #628).
        pair_kerning: None,
        // Nor any ligature property (issue #2205).
        ligatures: None,
    }
}

/// The text style a cell inherits when its own style names no font at all.
fn normal_font_text_style(normal_font: Option<&super::xlsx_cells::NormalFont>) -> TextStyle {
    let Some(normal) = normal_font else {
        return TextStyle::default();
    };
    TextStyle {
        font_family: Some(normal.grid_family().to_string()),
        font_size: Some(normal.size_pt),
        ..TextStyle::default()
    }
}

/// The family `font` prints in: the theme's face for a font with a
/// `<scheme>` (see [`scheme_resolved_family`]), else the one it names. Under
/// the Windows layout, a family Windows Excel is known not to have gives way
/// to the one it prints instead (issue #2721). Empty for a font that names
/// none.
pub(super) fn printed_font_family<'a>(
    font: &'a umya_spreadsheet::Font,
    normal_font: Option<&'a super::xlsx_cells::NormalFont>,
) -> Cow<'a, str> {
    let theme_face: Option<&str> = scheme_resolved_family(font, normal_font);
    if normal_font.is_some_and(super::xlsx_cells::NormalFont::uses_windows_layout) {
        let declared = DeclaredFont {
            name: font.get_name(),
            class: u8::try_from(*font.get_family())
                .ok()
                .filter(|class| *class != 0),
            charset: u8::try_from(*font.get_charset()).ok(),
            scheme: ThemeFontSlot::parse(font.get_scheme()),
        };
        if let Some(substitute) = windows_substitute_family(declared, theme_face) {
            return Cow::Borrowed(substitute);
        }
    }
    Cow::Borrowed(theme_face.unwrap_or(font.get_name()))
}

/// The face a cell or rich-run font that carries its own `<scheme>` paints
/// in: the theme's UI-script face for the scheme slot — its Hang face, then
/// its nonempty East Asian face, under a Korean UI; its Latin face under a
/// Latin UI. `None` for a font naming its face outright (`scheme` absent or
/// `none`) or a theme naming neither face for the slot, both of which stay on
/// the declared name (issues #1380, #1711).
///
/// The theme faces ride on the Normal font because both are read from the
/// same stylesheet and theme parts; a workbook with no readable stylesheet
/// has no cell fonts to resolve either.
fn scheme_resolved_family<'a>(
    font: &umya_spreadsheet::Font,
    normal_font: Option<&'a super::xlsx_cells::NormalFont>,
) -> Option<&'a str> {
    let slot: ThemeFontSlot = ThemeFontSlot::parse(font.get_scheme())?;
    normal_font?.theme_ui_script_faces.face(slot)
}

/// Overlay a rich-text run's own font properties onto the cell-level style.
/// Excel writes only the properties a run changes into its `<rPr>`, so
/// unspecified properties (empty name, zero size, absent color) must keep the
/// cell style rather than reset to defaults.
pub(super) fn apply_rich_run_font(
    base: &TextStyle,
    font: &umya_spreadsheet::Font,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
    normal_font: Option<&super::xlsx_cells::NormalFont>,
) -> TextStyle {
    let mut style = base.clone();

    let family: Cow<'_, str> = printed_font_family(font, normal_font);
    if !family.is_empty() {
        style.font_family = Some(family.into_owned());
    }

    let raw_size: f64 = *font.get_size();
    if raw_size > 0.0 {
        style.font_size = Some(raw_size);
    }

    if *font.get_bold() {
        style.bold = Some(true);
    }
    if *font.get_italic() {
        style.italic = Some(true);
    }
    if !matches!(
        font.get_font_underline().get_val(),
        umya_spreadsheet::UnderlineValues::None
    ) {
        style.underline = Some(true);
    }
    if *font.get_strikethrough() {
        style.strikethrough = Some(true);
    }

    if let Some(color) = resolve_style_color(font.get_color(), theme) {
        style.color = Some(color);
    }

    style
}

/// The fraction of a cell that a spreadsheetML pattern's foreground covers.
///
/// Excel tiles each `patternType` as an 8x8 hatch of `fgColor` over
/// `bgColor`. Rendering the hatch itself needs a fill value a cell background
/// cannot carry yet (it is a flat [`Color`]), so the two colours are composited
/// at the pattern's coverage.
///
/// Counted off the 8x8 tiles in a Windows Excel export of one cell per
/// `patternType`, black over white. The names do not give the values away:
/// the plain greys are each half of what LibreOffice prints (`darkGray` is a
/// half in Excel, three quarters there), `darkGrid` covers a half rather than
/// the three quarters a union of two dark line families would, and
/// `lightTrellis` covers as much as `lightGrid`.
///
/// `lightUp`'s quarter is independently confirmed against the #841 Gantt
/// template, where `735773` over an omitted background prints `DCD5DC` — a
/// quarter of the way from white on all three channels, to within one level.
pub(crate) fn pattern_ink_coverage(pattern: &umya_spreadsheet::PatternValues) -> f64 {
    use umya_spreadsheet::PatternValues::*;
    match pattern {
        Solid => 1.0,
        DarkTrellis => 0.75,
        DarkGray | DarkHorizontal | DarkVertical | DarkDown | DarkUp | DarkGrid => 0.5,
        LightGrid | LightTrellis => 0.4375,
        MediumGray | LightHorizontal | LightVertical | LightDown | LightUp => 0.25,
        LightGray => 0.125,
        Gray125 => 0.0625,
        Gray0625 => 0.03125,
        None => 0.0,
    }
}

/// Composite `foreground` over `background` at `coverage`.
pub(crate) fn blend_color(background: Color, foreground: Color, coverage: f64) -> Color {
    let mix = |below: u8, above: u8| -> u8 {
        (f64::from(below) * (1.0 - coverage) + f64::from(above) * coverage).round() as u8
    };
    Color::new(
        mix(background.r, foreground.r),
        mix(background.g, foreground.g),
        mix(background.b, foreground.b),
    )
}

/// Extract background color from a cell's style.
///
/// `umya`'s `Style::get_background_color` hands back the `fgColor` whatever the
/// `patternType` is, so every hatch used to print as a solid foreground —
/// collapsing a legend's `lightUp`, `lightUp`-over-a-tint and `solid` swatches
/// onto one colour (issue #926). Read the pattern fill directly instead.
pub(super) fn extract_cell_background(
    cell: &umya_spreadsheet::Cell,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
) -> Option<Color> {
    extract_style_background(cell.get_style(), theme)
}

/// Resolve a style's pattern fill to the colour it paints. Shared by cell
/// styles and row-level `customFormat` styles, which fill a row's empty
/// cells without any `<c>` element to hang a cell style on (issue #718).
pub(super) fn extract_style_background(
    style: &umya_spreadsheet::Style,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
) -> Option<Color> {
    let pattern = style.get_fill()?.get_pattern_fill()?;
    let pattern_type: &umya_spreadsheet::PatternValues = pattern.get_pattern_type();
    if matches!(pattern_type, umya_spreadsheet::PatternValues::None) {
        return Option::None;
    }
    let foreground: Color =
        resolve_style_color(pattern.get_foreground_color()?, theme).unwrap_or(Color::black());
    let coverage: f64 = pattern_ink_coverage(pattern_type);
    if coverage >= 1.0 {
        return Some(foreground);
    }
    // An omitted `bgColor` is white — the first row of #926's table, where
    // `lightUp` over nothing prints as a quarter-strength foreground rather
    // than as a quarter of the way to black.
    let background: Color = pattern
        .get_background_color()
        .and_then(|color| resolve_style_color(color, theme))
        .unwrap_or(Color::white());
    Some(blend_color(background, foreground, coverage))
}

/// Map Excel border style name to `BorderLineStyle`.
pub(super) fn border_style_to_line_style(style: &str) -> BorderLineStyle {
    match style {
        "dashed" | "mediumDashed" => BorderLineStyle::Dashed,
        // Excel prints `hair` as a dot-textured 1pt band (it tiles an 8x8
        // dot pattern along the rule — issue #619 probe), not a solid line.
        "dotted" | "hair" => BorderLineStyle::Dotted,
        "dashDot" | "mediumDashDot" | "slantDashDot" => BorderLineStyle::DashDot,
        "dashDotDot" | "mediumDashDotDot" => BorderLineStyle::DashDotDot,
        "double" => BorderLineStyle::Double,
        _ => BorderLineStyle::Solid,
    }
}

/// Extract a single border side from an umya Border object.
pub(crate) fn extract_border_side(
    border: &umya_spreadsheet::Border,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
) -> Option<BorderSide> {
    let border_style_str = border.get_border_style();
    let width = border_style_to_width(border_style_str)?;
    // A side in the system background colour prints nothing: Windows Excel
    // leaves it out rather than ruling it white, even over a filled cell.
    if *border.get_color().get_indexed() == SYSTEM_BACKGROUND_INDEX {
        return None;
    }
    let color = resolve_style_color(border.get_color(), theme).unwrap_or(Color::black());
    let style = border_style_to_line_style(border_style_str);
    Some(BorderSide {
        width,
        color,
        style,
        join: LineJoin::Round,
        cap: LineCap::Flat,
    })
}

/// Extract cell border properties.
pub(super) fn extract_cell_borders(
    cell: &umya_spreadsheet::Cell,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
) -> Option<CellBorder> {
    let borders = cell.get_style().get_borders()?;
    let top = extract_border_side(borders.get_top(), theme);
    let bottom = extract_border_side(borders.get_bottom(), theme);
    let left = extract_border_side(borders.get_left(), theme);
    let right = extract_border_side(borders.get_right(), theme);
    if top.is_none() && bottom.is_none() && left.is_none() && right.is_none() {
        return None;
    }
    Some(CellBorder {
        top,
        bottom,
        left,
        right,
    })
}

/// Points wide Windows Excel prints a `hair` rule. Its PDF export strokes
/// each `hair` side as a solid 0.14pt line (a 0.12pt fill under it), where
/// Excel for Mac paints the dot-textured 1pt band of issue #619 and a
/// `dotted` side stays a pattern on both.
pub(super) const WINDOWS_HAIR_RULE_PT: f64 = 0.14;

/// The cell's borders as the workbook's layout prints them: on Windows
/// (`windows_layout`), each `hair` side is the solid
/// [`WINDOWS_HAIR_RULE_PT`] rule Windows Excel draws.
pub(super) fn extract_printed_cell_borders(
    cell: &umya_spreadsheet::Cell,
    theme: Option<&umya_spreadsheet::structs::drawing::Theme>,
    windows_layout: bool,
) -> Option<CellBorder> {
    let mut border: CellBorder = extract_cell_borders(cell, theme)?;
    if !windows_layout {
        return Some(border);
    }
    let borders = cell.get_style().get_borders()?;
    for (declared, side) in [
        (borders.get_top(), &mut border.top),
        (borders.get_bottom(), &mut border.bottom),
        (borders.get_left(), &mut border.left),
        (borders.get_right(), &mut border.right),
    ] {
        if declared.get_border_style() == "hair"
            && let Some(side) = side.as_mut()
        {
            side.style = BorderLineStyle::Solid;
            side.width = WINDOWS_HAIR_RULE_PT;
        }
    }
    Some(border)
}

/// Extract explicit cell alignment into IR values: (horizontal, vertical).
/// Excel's "general" horizontal default maps to None (renderer default).
pub(super) fn extract_cell_alignment(
    cell: &umya_spreadsheet::Cell,
) -> (
    Option<crate::ir::Alignment>,
    Option<crate::ir::CellVerticalAlign>,
) {
    let Some(alignment) = cell.get_style().get_alignment() else {
        return (None, None);
    };

    use umya_spreadsheet::{HorizontalAlignmentValues as H, VerticalAlignmentValues as V};
    let horizontal = match alignment.get_horizontal() {
        H::Center | H::CenterContinuous => Some(crate::ir::Alignment::Center),
        H::Right => Some(crate::ir::Alignment::Right),
        // `fill` repeats its text from the cell's left edge.
        H::Left | H::Fill => Some(crate::ir::Alignment::Left),
        // Excel spreads each line's words from edge to edge and centres a
        // line of one word; only the centring is modelled.
        H::Distributed => Some(crate::ir::Alignment::Center),
        H::Justify => Some(crate::ir::Alignment::Justify),
        _ => None,
    };
    let vertical = match alignment.get_vertical() {
        V::Center => Some(crate::ir::CellVerticalAlign::Center),
        V::Top => Some(crate::ir::CellVerticalAlign::Top),
        // "bottom" is Excel's default; leave None so the renderer default applies.
        _ => None,
    };
    (horizontal, vertical)
}
