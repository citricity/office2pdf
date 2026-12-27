//! The fills, lines and text a table style gives each cell of a slide's table.
//!
//! PowerPoint for Windows draws a table by these rules, compared with its
//! export of all 74 built-in styles:
//!
//! - The regions a cell lies in are layered: whole table, vertical bands,
//!   horizontal bands, first and last column, first and last row, corner. For
//!   each property the topmost region that states it wins, and `noFill` states
//!   it too.
//! - A region's `left`, `right`, `top` and `bottom` are its outline;
//!   `insideH` and `insideV` rule the edges within it.
//! - The line two cells share is the one of the region layered higher.
//! - A line the cells state beats the style. Two cells sharing an edge must
//!   both state it; the left or the upper one then decides.
//! - An edge nobody states a line for is black and 1pt wide. A table naming no
//!   style, or an unknown one, gets a grid of such lines.

use std::collections::HashMap;

use super::effects::read_effects;
use super::theme::{resolve_effects_ref, resolve_theme_line_color};
use super::*;
use crate::ir::PowerPointTableShadow;

/// The built-in styles, which files name by GUID without defining them.
const BUILTIN_STYLES: &str = include_str!("drawingml_presets/tableStyles.xml");

/// GUID, family in [`BUILTIN_STYLES`], and the colours of `{A}` and `{B}`.
#[rustfmt::skip]
const BUILTIN_IDS: [(&str, &str, &str, &str); 74] = [
    ("E8034E78-7F5D-4C2E-B375-FC64B27BC917", "dark1", "dk1", ""),
    ("125E5076-3810-47DD-B79F-674D7AD40C01", "dark1Accent", "accent1", ""),
    ("37CE84F3-28C3-443E-9E96-99CF82512B78", "dark1Accent", "accent2", ""),
    ("D03447BB-5D67-496B-8E87-E561075AD55C", "dark1Accent", "accent3", ""),
    ("E929F9F4-4A8F-4326-A1B4-22849713DDAB", "dark1Accent", "accent4", ""),
    ("8FD4443E-F989-4FC4-A0C8-D5A2AF1F390B", "dark1Accent", "accent5", ""),
    ("AF606853-7671-496A-8E4F-DF71F8EC918B", "dark1Accent", "accent6", ""),
    ("0660B408-B3CF-4A94-85FC-2B1E0A45F4A2", "dark2", "accent1", "accent2"),
    ("91EBBBCC-DAD2-459C-BE2E-F6DE35CF9A28", "dark2", "accent3", "accent4"),
    ("46F890A9-2807-4EBB-B81D-B2AA78EC7F39", "dark2", "accent5", "accent6"),
    ("5202B0CA-FC54-4496-8BCA-5EF66A818D29", "dark2", "dk1", "dk1"),
    ("3B4B98B0-60AC-42C2-AFA5-B58CD77FA1E5", "light1", "accent1", ""),
    ("0E3FDE45-AF77-4B5C-9715-49D594BDF05E", "light1", "accent2", ""),
    ("C083E6E3-FA7D-4D7B-A595-EF9225AFEA82", "light1", "accent3", ""),
    ("D27102A9-8310-4765-A935-A1911B00CA55", "light1", "accent4", ""),
    ("5FD0F851-EC5A-4D38-B0AD-8093EC10F338", "light1", "accent5", ""),
    ("68D230F3-CF80-4859-8CE7-A43EE81993B5", "light1", "accent6", ""),
    ("9D7B26C5-4107-4FEC-AEDC-1716B250A1EF", "light1", "tx1", ""),
    ("69012ECD-51FC-41F1-AA8D-1B2483CD663E", "light2", "accent1", ""),
    ("72833802-FEF1-4C79-8D5D-14CF1EAF98D9", "light2", "accent2", ""),
    ("F2DE63D5-997A-4646-A377-4702673A728D", "light2", "accent3", ""),
    ("17292A2E-F333-43FB-9621-5CBBE7FDCDCB", "light2", "accent4", ""),
    ("5A111915-BE36-4E01-A7E5-04B1672EAD32", "light2", "accent5", ""),
    ("912C8C85-51F0-491E-9774-3900AFEF0FD7", "light2", "accent6", ""),
    ("7E9639D4-E3E2-4D34-9284-5A2195B3D0D7", "light2", "tx1", ""),
    ("BC89EF96-8CEA-46FF-86C4-4CE0E7609802", "light3", "accent1", ""),
    ("5DA37D80-6434-44D0-A028-1B22A696006F", "light3", "accent2", ""),
    ("8799B23B-EC83-4686-B30A-512413B5E67A", "light3", "accent3", ""),
    ("ED083AE6-46FA-4A59-8FB0-9F97EB10719F", "light3", "accent4", ""),
    ("BDBED569-4797-4DF1-A0F4-6AAB3CD982D8", "light3", "accent5", ""),
    ("E8B1032C-EA38-4F05-BA0D-38AFFFC7BED3", "light3", "accent6", ""),
    ("616DA210-FB5B-4158-B5E0-FEB733F419BA", "light3", "tx1", ""),
    ("B301B821-A1FF-4177-AEE7-76D212191A09", "medium1", "accent1", ""),
    ("9DCAF9ED-07DC-4A11-8D7F-57B35C25682E", "medium1", "accent2", ""),
    ("1FECB4D8-DB02-4DC6-A0A2-4F2EBAE1DC90", "medium1", "accent3", ""),
    ("1E171933-4619-4E11-9A3F-F7608DF75F80", "medium1", "accent4", ""),
    ("FABFCF23-3B69-468F-B69F-88F6DE6A72F2", "medium1", "accent5", ""),
    ("10A1B5D5-9B99-4C35-A422-299274C87663", "medium1", "accent6", ""),
    ("793D81CF-94F2-401A-BA57-92F5A7B2D0C5", "medium1", "dk1", ""),
    ("5C22544A-7EE6-4342-B048-85BDC9FD1C3A", "medium2", "accent1", ""),
    ("21E4AEA4-8DFA-4A89-87EB-49C32662AFE0", "medium2", "accent2", ""),
    ("F5AB1C69-6EDB-4FF4-983F-18BD219EF322", "medium2", "accent3", ""),
    ("00A15C55-8517-42AA-B614-E9B94910E393", "medium2", "accent4", ""),
    ("7DF18680-E054-41AD-8BC1-D1AEF772440D", "medium2", "accent5", ""),
    ("93296810-A885-4BE3-A3E7-6D5BEEA58F35", "medium2", "accent6", ""),
    ("073A0DAA-6AF3-43AB-8588-CEC1D06C72B9", "medium2", "dk1", ""),
    ("6E25E649-3F16-4E02-A733-19D2CDBF48F0", "medium3", "accent1", ""),
    ("85BE263C-DBD7-4A20-BB59-AAB30ACAA65A", "medium3", "accent2", ""),
    ("EB344D84-9AFB-497E-A393-DC336BA19D2E", "medium3", "accent3", ""),
    ("EB9631B5-78F2-41C9-869B-9F39066F8104", "medium3", "accent4", ""),
    ("74C1A8A3-306A-4EB7-A6B1-4F7E0EB9C5D6", "medium3", "accent5", ""),
    ("2A488322-F2BA-4B5B-9748-0D474271808F", "medium3", "accent6", ""),
    ("8EC20E35-A176-4012-BC5E-935CFFF8708E", "medium3", "dk1", ""),
    ("69CF1AB2-1976-4502-BF36-3FF5EA218861", "medium4", "accent1", ""),
    ("8A107856-5554-42FB-B03E-39F5DBC370BA", "medium4", "accent2", ""),
    ("0505E3EF-67EA-436B-97B2-0124C06EBD24", "medium4", "accent3", ""),
    ("C4B1156A-380E-4F78-BDF5-A606A8083BF9", "medium4", "accent4", ""),
    ("22838BEF-8BB2-4498-84A7-C5851F593DF1", "medium4", "accent5", ""),
    ("16D9F66E-5EB9-4882-86FB-DCBF35E3C3E4", "medium4", "accent6", ""),
    ("D7AC3CCA-C797-4891-BE02-D94E43425B78", "medium4", "dk1", ""),
    ("2D5ABB26-0587-4C30-8999-92F81FD0307C", "noGrid", "", ""),
    ("5940675A-B579-460E-94D1-54222C63F5DA", "tableGrid", "", ""),
    ("3C2FFA5D-87B4-456A-9821-1D502468CF0F", "themed1", "accent1", ""),
    ("284E427A-3D55-4303-BF80-6455036E1DE7", "themed1", "accent2", ""),
    ("69C7853C-536D-4A76-A0AE-DD22124D55A5", "themed1", "accent3", ""),
    ("775DCB02-9BB8-47FD-8907-85C794F793BA", "themed1", "accent4", ""),
    ("35758FB7-9AC5-4552-8A53-C91805E547FA", "themed1", "accent5", ""),
    ("08FB837D-C827-4EFA-A057-4D05807E0F7C", "themed1", "accent6", ""),
    ("D113A9D2-9D6B-4929-AA2D-F23B5EE8CBE7", "themed2", "accent1", ""),
    ("18603FDC-E32A-4AB5-989C-0864C3EAD2B8", "themed2", "accent2", ""),
    ("306799F8-075E-4A3A-A7F6-7FBC6576F1A4", "themed2", "accent3", ""),
    ("E269D01E-BC32-4049-B463-5C60D7B0CCD2", "themed2", "accent4", ""),
    ("327F97BB-C833-4FB7-BDE5-3F7075034690", "themed2", "accent5", ""),
    ("638B1855-1B75-4FBE-930C-398BA8C253C6", "themed2", "accent6", ""),
];

/// Limit for the width of a table line; DrawingML's own is 1584pt.
const MAX_LINE_WIDTH_PT: f64 = 1_584.0;

/// One line as a style or a cell states it.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum StatedLine {
    Hidden,
    /// With its opacity.
    Drawn(BorderSide, Option<f64>),
}

impl StatedLine {
    /// The line where nobody states one.
    pub(super) fn unstated() -> Self {
        Self::Drawn(line(1.0, Color::black()), None)
    }
}

/// One fill as a style or a cell states it.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum StatedFill {
    Hidden,
    Solid(Color, Option<f64>),
    Gradient(Box<GradientFill>, Option<f64>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
        }
    }
}

/// The lines a region states: its outline by [`Side`], then the edges inside
/// it.
#[derive(Debug, Clone, Default)]
struct RegionLines {
    outline: [Option<StatedLine>; 4],
    inside_h: Option<StatedLine>,
    inside_v: Option<StatedLine>,
}

#[derive(Debug, Clone, Default)]
struct RegionStyle {
    lines: RegionLines,
    fill: Option<StatedFill>,
    text: RegionText,
}

#[derive(Debug, Clone, Default)]
pub(super) struct RegionText {
    pub(super) bold: Option<bool>,
    pub(super) italic: Option<bool>,
    pub(super) color: Option<Color>,
    /// `major` or `minor`.
    pub(super) theme_font: Option<String>,
    /// A typeface stated by name, which beats the theme's.
    pub(super) latin_font: Option<String>,
}

/// The regions of a style from the lowest layer to the highest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Region {
    Whole,
    Band1V,
    Band2V,
    Band1H,
    Band2H,
    FirstColumn,
    LastColumn,
    FirstRow,
    LastRow,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

const REGION_COUNT: usize = 13;

impl Region {
    fn from_tag(tag: &[u8]) -> Option<Self> {
        Some(match tag {
            b"wholeTbl" => Self::Whole,
            b"band1V" => Self::Band1V,
            b"band2V" => Self::Band2V,
            b"band1H" => Self::Band1H,
            b"band2H" => Self::Band2H,
            b"firstCol" => Self::FirstColumn,
            b"lastCol" => Self::LastColumn,
            b"firstRow" => Self::FirstRow,
            b"lastRow" => Self::LastRow,
            b"nwCell" => Self::TopLeft,
            b"neCell" => Self::TopRight,
            b"swCell" => Self::BottomLeft,
            b"seCell" => Self::BottomRight,
            _ => return None,
        })
    }

    /// The layers of one cell.
    const HIGHEST_FIRST: [Self; REGION_COUNT] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
        Self::FirstRow,
        Self::LastRow,
        Self::FirstColumn,
        Self::LastColumn,
        Self::Band1H,
        Self::Band2H,
        Self::Band1V,
        Self::Band2V,
        Self::Whole,
    ];

    /// The side of a first or last row or column that faces the table.
    fn inner_side(self) -> Option<Side> {
        match self {
            Self::FirstRow => Some(Side::Bottom),
            Self::LastRow => Some(Side::Top),
            Self::FirstColumn => Some(Side::Right),
            Self::LastColumn => Some(Side::Left),
            _ => None,
        }
    }

    /// Whether the region is one cell high or wide, so that this side of any
    /// of its cells is its outline.
    fn is_outline(self, side: Side) -> bool {
        match self {
            Self::Whole => false,
            Self::Band1V | Self::Band2V | Self::FirstColumn | Self::LastColumn => {
                matches!(side, Side::Left | Side::Right)
            }
            Self::Band1H | Self::Band2H | Self::FirstRow | Self::LastRow => {
                matches!(side, Side::Top | Side::Bottom)
            }
            Self::TopLeft | Self::TopRight | Self::BottomLeft | Self::BottomRight => true,
        }
    }
}

/// A `<a:tblStyle>`.
#[derive(Debug, Clone, Default)]
pub(super) struct TableFormat {
    regions: [RegionStyle; REGION_COUNT],
    pub(super) background: Option<StatedFill>,
    pub(super) shadow: Option<PowerPointTableShadow>,
}

/// Which regions `<a:tblPr>` turns on, and the size of the table.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct TableShape {
    pub(super) rows: usize,
    pub(super) columns: usize,
    pub(super) first_row: bool,
    pub(super) last_row: bool,
    pub(super) first_column: bool,
    pub(super) last_column: bool,
    pub(super) band_rows: bool,
    pub(super) band_columns: bool,
}

/// The first and the last row and column of a cell, merged ones included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) rows: (usize, usize),
    pub(super) columns: (usize, usize),
}

impl TableShape {
    /// The regions whose lines a cell has. A merged cell counts to every first
    /// and last row and column it reaches, and to the band it starts in.
    fn line_regions(&self, place: Place) -> [bool; REGION_COUNT] {
        let Place { rows, columns } = place;
        let mut found: [bool; REGION_COUNT] = [false; REGION_COUNT];
        for row in [rows.0, rows.1] {
            for column in [columns.0, columns.1] {
                for region in self.regions(row, column) {
                    let is_band = matches!(
                        region,
                        Region::Band1V | Region::Band2V | Region::Band1H | Region::Band2H
                    );
                    if !is_band || (row, column) == (rows.0, columns.0) {
                        found[region as usize] = true;
                    }
                }
            }
        }
        found
    }

    /// The regions a cell lies in, the highest layer first.
    fn regions(&self, row: usize, column: usize) -> impl Iterator<Item = Region> {
        let top = self.first_row && row == 0;
        let bottom = self.last_row && row + 1 == self.rows && !top;
        let left = self.first_column && column == 0;
        let right = self.last_column && column + 1 == self.columns && !left;
        let band = |on: bool, index: usize, headed: bool| {
            on.then(|| (index - usize::from(headed)).is_multiple_of(2))
        };
        let row_band = band(self.band_rows && !top && !bottom, row, self.first_row);
        let column_band = band(
            self.band_columns && !left && !right,
            column,
            self.first_column,
        );
        [
            (top && left).then_some(Region::TopLeft),
            (top && right).then_some(Region::TopRight),
            (bottom && left).then_some(Region::BottomLeft),
            (bottom && right).then_some(Region::BottomRight),
            top.then_some(Region::FirstRow),
            bottom.then_some(Region::LastRow),
            left.then_some(Region::FirstColumn),
            right.then_some(Region::LastColumn),
            row_band.map(|odd| if odd { Region::Band1H } else { Region::Band2H }),
            column_band.map(|odd| if odd { Region::Band1V } else { Region::Band2V }),
            Some(Region::Whole),
        ]
        .into_iter()
        .flatten()
    }
}

impl TableFormat {
    pub(super) fn fill(&self, shape: &TableShape, row: usize, column: usize) -> Option<StatedFill> {
        shape
            .regions(row, column)
            .find_map(|region| self.regions[region as usize].fill.clone())
    }

    pub(super) fn text(&self, shape: &TableShape, row: usize, column: usize) -> RegionText {
        let mut text = RegionText::default();
        for region in shape.regions(row, column) {
            let stated = &self.regions[region as usize].text;
            text.bold = text.bold.or(stated.bold);
            text.italic = text.italic.or(stated.italic);
            text.color = text.color.or(stated.color);
            if text.theme_font.is_none() && text.latin_font.is_none() {
                text.theme_font.clone_from(&stated.theme_font);
                text.latin_font.clone_from(&stated.latin_font);
            }
        }
        text
    }

    /// The line the style gives one side of a cell, and the region it is of. A
    /// region the cell across does not lie in draws its outline there, one that
    /// both lie in the line inside it.
    fn side(
        &self,
        shape: &TableShape,
        cell: Place,
        side: Side,
        across: Option<Place>,
    ) -> Option<(Region, &StatedLine)> {
        let across: Option<[bool; REGION_COUNT]> = across.map(|place| shape.line_regions(place));
        let own: [bool; REGION_COUNT] = shape.line_regions(cell);
        let mut layers = Region::HIGHEST_FIRST
            .into_iter()
            .filter(|region| own[*region as usize]);
        layers.find_map(|region| {
            let lines = &self.regions[region as usize].lines;
            let is_shared: bool = across.is_some_and(|across| across[region as usize]);
            let outline: Option<Side> = if across.is_none() || region.is_outline(side) {
                Some(side)
            } else {
                region.inner_side()
            };
            let line = match outline.filter(|_| !is_shared) {
                Some(outline) => &lines.outline[outline as usize],
                None if matches!(side, Side::Left | Side::Right) => &lines.inside_v,
                None => &lines.inside_h,
            };
            line.as_ref().map(|line| (region, line))
        })
    }

    /// The line on one side of a cell, shared with `neighbour` across it.
    pub(super) fn edge(
        &self,
        shape: &TableShape,
        cell: Place,
        side: Side,
        neighbour: Option<Place>,
    ) -> Option<&StatedLine> {
        let own = self.side(shape, cell, side, neighbour);
        let other = neighbour
            .and_then(|neighbour| self.side(shape, neighbour, side.opposite(), Some(cell)));
        match (own, other) {
            (Some((own, line)), Some((other, other_line))) => Some(if other as u8 > own as u8 {
                other_line
            } else {
                line
            }),
            (own, other) => own.or(other).map(|(_, line)| line),
        }
    }
}

pub(super) fn line(width: f64, color: Color) -> BorderSide {
    BorderSide {
        width: if width.is_finite() {
            width.clamp(0.0, MAX_LINE_WIDTH_PT)
        } else {
            1.0
        },
        color,
        style: BorderLineStyle::Solid,
        join: LineJoin::Round,
        cap: LineCap::Flat,
    }
}

/// Collects the `<a:ln>` or `<a:lnL>` being read.
#[derive(Debug, Default)]
pub(super) struct LineReader {
    width: Option<f64>,
    double: bool,
    dash: BorderLineStyle,
    cap: LineCap,
    color: Option<Color>,
    alpha: Option<f64>,
    /// The theme's line style named by `<a:lnRef>`.
    style: Option<usize>,
}

impl LineReader {
    pub(super) fn attributes(&mut self, element: &BytesStart<'_>) {
        if let Some(width) = get_attr_i64(element, b"w") {
            self.width = Some(emu_to_pt(width));
        }
        self.double = get_attr_str(element, b"cmpd")
            .is_some_and(|compound| !matches!(compound.as_str(), "sng" | ""));
        self.cap = match get_attr_str(element, b"cap").as_deref() {
            Some("rnd") => LineCap::Round,
            Some("sq") => LineCap::Square,
            _ => LineCap::Flat,
        };
    }

    pub(super) fn dash(&mut self, element: &BytesStart<'_>) {
        self.dash = get_attr_str(element, b"val")
            .as_deref()
            .map(pptx_dash_to_border_style)
            .unwrap_or_default();
    }

    pub(super) fn color(&mut self, color: &ParsedColor) {
        if color.color.is_some() {
            (self.color, self.alpha) = (color.color, color.alpha);
        }
    }

    /// Take the width and paint of a line style of the theme.
    fn reference(&mut self, element: &BytesStart<'_>, theme: &ThemeData) {
        self.style = get_attr_i64(element, b"idx")
            .and_then(|index| usize::try_from(index).ok())
            .filter(|index| *index > 0);
        self.width = self
            .style
            .and_then(|index| theme.line_styles.get(index - 1))
            .map(|entry| emu_to_pt(entry.width_emu));
    }

    /// A line without a fill of its own draws nothing.
    pub(super) fn finish(self) -> StatedLine {
        let Some(color) = self.color else {
            return StatedLine::Hidden;
        };
        let width = self.width.unwrap_or(1.0);
        let side = BorderSide {
            style: if self.double {
                BorderLineStyle::Double
            } else {
                self.dash
            },
            cap: self.cap,
            ..line(width, color)
        };
        StatedLine::Drawn(side, self.alpha)
    }
}

fn unscaled(shadow: Shadow, theme: &ThemeData) -> PowerPointTableShadow {
    // Where a cell shows what is under it, a sharp shadow is a picture too.
    let Color { r, g, b } = shadow.color;
    let is_sharp: bool = shadow.blur_radius <= 0.0 && shadow.opacity >= 1.0;
    PowerPointTableShadow {
        picture_color: if is_sharp && theme.swaps_effect_colors {
            Color::new(b, g, r)
        } else {
            shadow.color
        },
        shadow,
        scale: (1.0, 1.0),
        anchor: (0.0, 0.0),
    }
}

/// The outer shadow in the content of an `<a:effectLst>`, its end tag included.
pub(super) fn table_shadow(
    effects: &str,
    theme: &ThemeData,
    color_map: &ColorMapData,
) -> Option<PowerPointTableShadow> {
    let mut table_shadow = read_effects(&mut Reader::from_str(effects), theme, color_map)
        .unposed_shadow()
        .map(|shadow| unscaled(shadow, theme))?;
    let mut reader = Reader::from_str(effects);
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(ref element) | Event::Empty(ref element)
                if element.local_name().as_ref() == b"outerShdw" =>
            {
                let scale = |name: &[u8]| {
                    get_attr_i64(element, name).map_or(1.0, |share| share as f64 / 100_000.0)
                };
                table_shadow.scale = (scale(b"sx"), scale(b"sy"));
                let align = get_attr_str(element, b"algn").unwrap_or_else(|| "b".to_string());
                let place = |start: char, end: char| {
                    if align != "ctr" && align.contains(start) {
                        0.0
                    } else if align != "ctr" && align.contains(end) {
                        1.0
                    } else {
                        0.5
                    }
                };
                table_shadow.anchor = (place('l', 'r'), place('t', 'b'));
                break;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Some(table_shadow)
}

/// Reads the styles of `ppt/tableStyles.xml`, by GUID.
pub(super) fn parse_table_formats(
    xml: &str,
    theme: &ThemeData,
    color_map: &ColorMapData,
) -> HashMap<String, TableFormat> {
    let mut formats = HashMap::new();
    let mut reader = Reader::from_str(xml);
    let mut style: Option<(String, FormatReader<'_>)> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref element)) => {
                if element.local_name().as_ref() == b"tblStyle" {
                    style = get_attr_str(element, b"styleId")
                        .map(|id| (id, FormatReader::new(theme, color_map)));
                } else if element.local_name().as_ref() == b"effectLst" {
                    let start = reader.buffer_position() as usize;
                    let Ok(span) = reader.read_to_end(element.name()) else {
                        break;
                    };
                    if let Some((_, format)) = &mut style
                        && format.in_background
                    {
                        format.format.shadow = xml
                            .get(start..span.end as usize)
                            .and_then(|effects| table_shadow(effects, theme, color_map));
                    }
                } else if let Some((_, format)) = &mut style {
                    if is_color(element) {
                        let color = parse_color_from_start(&mut reader, element, theme, color_map);
                        format.color(&color);
                    } else {
                        format.open(element);
                    }
                }
            }
            Ok(Event::Empty(ref element)) => {
                if let Some((_, format)) = &mut style {
                    if is_color(element) {
                        format.color(&parse_color_from_empty(element, theme, color_map));
                    } else {
                        format.open(element);
                        format.close(element.local_name().as_ref());
                    }
                }
            }
            Ok(Event::End(ref element)) => {
                if element.local_name().as_ref() == b"tblStyle" {
                    if let Some((id, format)) = style.take() {
                        formats.insert(id, format.format);
                    }
                } else if let Some((_, format)) = &mut style {
                    format.close(element.local_name().as_ref());
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    formats
}

/// The built-in style of a GUID.
pub(super) fn builtin_table_format(
    id: &str,
    theme: &ThemeData,
    color_map: &ColorMapData,
) -> Option<TableFormat> {
    let guid = id.trim().trim_start_matches('{').trim_end_matches('}');
    let (_, family, first, second) = BUILTIN_IDS
        .iter()
        .find(|(known, ..)| known.eq_ignore_ascii_case(guid))?;
    let (_, rest) = BUILTIN_STYLES.split_once(&format!("<{family}>"))?;
    let (regions, _) = rest.split_once(&format!("</{family}>"))?;
    let xml = format!(
        r#"<tblStyle styleId="builtin">{}</tblStyle>"#,
        regions.replace("{A}", first).replace("{B}", second)
    );
    parse_table_formats(&xml, theme, color_map).remove("builtin")
}

pub(super) fn is_color(element: &BytesStart<'_>) -> bool {
    crate::parser::drawingml::is_color(element.local_name().as_ref())
}

/// What the colour being read paints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Paints {
    #[default]
    Nothing,
    Fill,
    Effect,
    Text,
    FontReference,
}

struct FormatReader<'a> {
    theme: &'a ThemeData,
    color_map: &'a ColorMapData,
    format: TableFormat,
    region: Option<Region>,
    in_background: bool,
    line: Option<LineReader>,
    paints: Paints,
    /// The theme's fill or effect style the colour being read is given to.
    style_index: i64,
}

impl<'a> FormatReader<'a> {
    fn new(theme: &'a ThemeData, color_map: &'a ColorMapData) -> Self {
        Self {
            theme,
            color_map,
            format: TableFormat::default(),
            region: None,
            in_background: false,
            line: None,
            paints: Paints::Nothing,
            style_index: 0,
        }
    }

    /// The fill a colour makes, by the theme's fill style if one is named.
    fn fill_of(&self, color: Color, alpha: Option<f64>) -> StatedFill {
        let styled = usize::try_from(self.style_index)
            .ok()
            .and_then(|index| resolve_fill_ref(index, Some(color), self.theme, self.color_map));
        match styled {
            Some((_, Some(gradient))) => StatedFill::Gradient(Box::new(gradient), alpha),
            Some((Some(color), None)) => StatedFill::Solid(color, alpha),
            _ => StatedFill::Solid(color, alpha),
        }
    }

    fn set_fill(&mut self, fill: StatedFill) {
        if self.in_background {
            self.format.background = Some(fill);
        } else if let Some(region) = self.region {
            self.format.regions[region as usize].fill = Some(fill);
        }
    }

    fn open(&mut self, element: &BytesStart<'_>) {
        let local = element.local_name();
        let local = local.as_ref();
        if let Some(region) = Region::from_tag(local) {
            self.region = Some(region);
            return;
        }
        if local == b"tblBg" {
            self.in_background = true;
            return;
        }
        let Some(style) = self
            .region
            .map(|region| &mut self.format.regions[region as usize])
        else {
            if self.in_background {
                self.style_index = get_attr_i64(element, b"idx").unwrap_or(0);
                match local {
                    b"solidFill" | b"fillRef" => self.paints = Paints::Fill,
                    b"effectRef" => self.paints = Paints::Effect,
                    b"noFill" => self.set_fill(StatedFill::Hidden),
                    _ => {}
                }
            }
            return;
        };
        match local {
            b"tcTxStyle" => {
                let toggle = |name: &[u8]| match get_attr_str(element, name).as_deref() {
                    Some("on") => Some(true),
                    Some("off") => Some(false),
                    _ => None,
                };
                style.text.bold = toggle(b"b");
                style.text.italic = toggle(b"i");
                self.paints = Paints::Text;
            }
            b"fontRef" => {
                style.text.theme_font = get_attr_str(element, b"idx");
                self.paints = Paints::FontReference;
            }
            b"latin" if self.paints == Paints::Text => {
                style.text.latin_font = get_attr_str(element, b"typeface");
            }
            b"left" | b"right" | b"top" | b"bottom" | b"insideH" | b"insideV" => {
                self.line = Some(LineReader::default());
            }
            b"ln" => {
                if let Some(line) = &mut self.line {
                    line.attributes(element);
                }
            }
            b"lnRef" => {
                if let Some(line) = &mut self.line {
                    line.reference(element, self.theme);
                }
            }
            b"prstDash" => {
                if let Some(line) = &mut self.line {
                    line.dash(element);
                }
            }
            b"noFill" if self.line.is_none() => self.set_fill(StatedFill::Hidden),
            b"solidFill" | b"fillRef" if self.line.is_none() => {
                self.style_index = get_attr_i64(element, b"idx").unwrap_or(0);
                self.paints = Paints::Fill;
            }
            _ => {}
        }
    }

    fn color(&mut self, color: &ParsedColor) {
        if let Some(line) = &mut self.line {
            let styled = line.style.zip(color.color).and_then(|(index, color)| {
                resolve_theme_line_color(index, color, self.theme, self.color_map)
            });
            line.color(&ParsedColor {
                color: styled.or(color.color),
                ..*color
            });
            return;
        }
        let Some(value) = color.color else {
            return;
        };
        let paints = self.paints;
        let Some(region) = self.region else {
            if self.in_background && paints == Paints::Fill {
                self.set_fill(self.fill_of(value, color.alpha));
            } else if self.in_background && paints == Paints::Effect {
                self.format.shadow =
                    resolve_effects_ref(self.style_index, Some(value), self.theme, self.color_map)
                        .and_then(|effects| effects.unposed_shadow())
                        .map(|shadow| unscaled(shadow, self.theme));
            }
            return;
        };
        let fill = (paints == Paints::Fill).then(|| self.fill_of(value, color.alpha));
        if let Some(fill) = fill {
            self.set_fill(fill);
            return;
        }
        let text = &mut self.format.regions[region as usize].text;
        match paints {
            Paints::Text => text.color = Some(value),
            // The colour beside the font reference counts, not the one in it.
            Paints::FontReference => text.color = text.color.or(Some(value)),
            Paints::Fill | Paints::Effect | Paints::Nothing => {}
        }
    }

    fn close(&mut self, local: &[u8]) {
        if Region::from_tag(local).is_some() {
            self.region = None;
            return;
        }
        match local {
            b"tblBg" => self.in_background = false,
            b"fontRef" => self.paints = Paints::Text,
            b"tcTxStyle" | b"solidFill" | b"fillRef" | b"effectRef" => {
                self.paints = Paints::Nothing
            }
            b"left" | b"right" | b"top" | b"bottom" | b"insideH" | b"insideV" => {
                let (Some(region), Some(line)) = (self.region, self.line.take()) else {
                    return;
                };
                let lines = &mut self.format.regions[region as usize].lines;
                let slot = match local {
                    b"left" => &mut lines.outline[Side::Left as usize],
                    b"right" => &mut lines.outline[Side::Right as usize],
                    b"top" => &mut lines.outline[Side::Top as usize],
                    b"bottom" => &mut lines.outline[Side::Bottom as usize],
                    b"insideH" => &mut lines.inside_h,
                    _ => &mut lines.inside_v,
                };
                *slot = Some(line.finish());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "pptx_table_format_tests.rs"]
mod tests;
