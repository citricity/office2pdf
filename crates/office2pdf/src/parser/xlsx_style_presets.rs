//! Excel's built-in table and pivot table styles, as ECMA-376 Part 1 states
//! them (the `presetTableStyles` of its SpreadsheetML styles annex).
//!
//! Adapted from `presetTableStyles.xml` in Apache POI (Apache License 2.0; see
//! `NOTICE`), and changed: rewritten from XML into the banded tables below.
//!
//! Each family runs in bands of seven: a style without an accent, then
//! accents 1 to 6. Within a band the accented styles differ by the accent
//! alone, so each band is stored twice: its accent-less member and the
//! pattern its accented members share.
//!
//! One line states one element: its name, then what its differential format
//! sets. Colours are `lt` and `dk` (the theme's `lt1` and `dk1`), `ac` (the
//! style's accent), `nx` (the accent after it) or `ac1`, with a tint in
//! percent; a border side is `style/colour`, or `none` for one the style
//! states to be bare.

use super::custom_styles::{ElementFormats, side_rule};
use super::range_style::{ElementFormat, Rule};
use super::{StylePalette, tint};
use crate::ir::Color;

type Band = &'static [&'static str];

const TABLE_LIGHT: &[&[&str]] = &[
    // TableStyleLight1
    &[
        "wholeTable ink=dk top=thin/dk bottom=thin/dk",
        "headerRow bold ink=dk bottom=thin/dk",
        "totalRow bold ink=dk top=thin/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=lt-15",
        "firstColumnStripe fill=lt-15",
    ],
    // TableStyleLight2..7
    &[
        "wholeTable ink=ac-25 top=thin/ac bottom=thin/ac",
        "headerRow bold ink=ac-25 bottom=thin/ac",
        "totalRow bold ink=ac-25 top=thin/ac",
        "firstColumn bold ink=ac-25",
        "lastColumn bold ink=ac-25",
        "firstRowStripe fill=ac+80",
        "firstColumnStripe fill=ac+80",
    ],
    // TableStyleLight8
    &[
        "wholeTable ink=dk left=thin/dk right=thin/dk top=thin/dk bottom=thin/dk",
        "headerRow bold ink=lt fill=dk",
        "totalRow bold ink=dk top=double/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe top=thin/dk",
        "secondRowStripe top=thin/dk",
        "firstColumnStripe left=thin/dk",
        "secondColumnStripe left=thin/dk",
    ],
    // TableStyleLight9..14
    &[
        "wholeTable ink=dk left=thin/ac right=thin/ac top=thin/ac bottom=thin/ac",
        "headerRow bold ink=lt fill=ac",
        "totalRow bold ink=dk top=double/ac",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe top=thin/ac",
        "secondRowStripe top=thin/ac",
        "firstColumnStripe left=thin/ac",
        "secondColumnStripe left=thin/ac",
    ],
    // TableStyleLight15
    &[
        "wholeTable ink=dk left=thin/dk right=thin/dk top=thin/dk bottom=thin/dk vertical=thin/dk horizontal=thin/dk",
        "headerRow bold ink=dk bottom=medium/dk",
        "totalRow bold ink=dk top=double/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=lt-15",
        "firstColumnStripe fill=lt-15",
    ],
    // TableStyleLight16..21
    &[
        "wholeTable ink=dk left=thin/ac right=thin/ac top=thin/ac bottom=thin/ac vertical=thin/ac horizontal=thin/ac",
        "headerRow bold ink=dk bottom=medium/ac",
        "totalRow bold ink=dk top=double/ac",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=ac+80",
        "firstColumnStripe fill=ac+80",
    ],
];

const TABLE_MEDIUM: &[&[&str]] = &[
    // TableStyleMedium1
    &[
        "wholeTable ink=dk left=thin/dk right=thin/dk top=thin/dk bottom=thin/dk horizontal=thin/dk",
        "headerRow bold ink=lt fill=dk",
        "totalRow bold ink=dk top=double/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=lt-15",
        "firstColumnStripe fill=lt-15",
    ],
    // TableStyleMedium2..7
    &[
        "wholeTable ink=dk left=thin/ac+40 right=thin/ac+40 top=thin/ac+40 bottom=thin/ac+40 horizontal=thin/ac+40",
        "headerRow bold ink=lt fill=ac",
        "totalRow bold ink=dk top=double/ac",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=ac+80",
        "firstColumnStripe fill=ac+80",
    ],
    // TableStyleMedium8
    &[
        "wholeTable ink=dk fill=lt-15 vertical=thin/lt horizontal=thin/lt",
        "headerRow bold ink=lt fill=dk bottom=thick/lt",
        "totalRow bold ink=lt fill=dk top=thick/lt",
        "firstColumn bold ink=lt fill=dk",
        "lastColumn bold ink=lt fill=dk",
        "firstRowStripe fill=lt-35",
        "firstColumnStripe fill=lt-35",
    ],
    // TableStyleMedium9..14
    &[
        "wholeTable ink=dk fill=ac+80 vertical=thin/lt horizontal=thin/lt",
        "headerRow bold ink=lt fill=ac bottom=thick/lt",
        "totalRow bold ink=lt fill=ac top=thick/lt",
        "firstColumn bold ink=lt fill=ac",
        "lastColumn bold ink=lt fill=ac",
        "firstRowStripe fill=ac+60",
        "firstColumnStripe fill=ac+60",
    ],
    // TableStyleMedium15
    &[
        "wholeTable ink=dk left=thin/dk right=thin/dk top=medium/dk bottom=medium/dk vertical=thin/dk horizontal=thin/dk",
        "headerRow bold ink=lt fill=dk bottom=medium/dk",
        "totalRow top=double/dk",
        "firstColumn bold ink=lt fill=dk",
        "lastColumn bold ink=lt fill=dk",
        "firstRowStripe fill=lt-15",
        "firstColumnStripe fill=lt-15",
    ],
    // TableStyleMedium16..21
    &[
        "wholeTable ink=dk top=medium/dk bottom=medium/dk",
        "headerRow bold ink=lt fill=ac bottom=medium/dk",
        "totalRow top=double/dk",
        "firstColumn bold ink=lt fill=ac",
        "lastColumn bold ink=lt fill=ac",
        "firstRowStripe fill=lt-15",
        "firstColumnStripe fill=lt-15",
    ],
    // TableStyleMedium22
    &[
        "wholeTable ink=dk fill=lt-15 left=thin/dk right=thin/dk top=thin/dk bottom=thin/dk vertical=thin/dk horizontal=thin/dk",
        "headerRow bold ink=dk",
        "totalRow bold ink=dk top=medium/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=lt-35",
        "firstColumnStripe fill=lt-35",
    ],
    // TableStyleMedium23..28
    &[
        "wholeTable ink=dk fill=ac+80 left=thin/ac+40 right=thin/ac+40 top=thin/ac+40 bottom=thin/ac+40 vertical=thin/ac+40 horizontal=thin/ac+40",
        "headerRow bold ink=dk",
        "totalRow bold ink=dk top=medium/ac",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=ac+60",
        "firstColumnStripe fill=ac+60",
    ],
];

const TABLE_DARK: &[&[&str]] = &[
    // TableStyleDark1
    &[
        "wholeTable ink=lt fill=dk+45",
        "headerRow bold ink=lt fill=dk bottom=medium/lt",
        "totalRow bold ink=lt fill=dk+15 top=medium/lt",
        "firstColumn bold ink=lt fill=dk+25 right=medium/lt",
        "lastColumn bold ink=lt fill=dk+25 left=medium/lt",
        "firstRowStripe fill=dk+25",
        "firstColumnStripe fill=dk+25",
    ],
    // TableStyleDark2..7
    &[
        "wholeTable ink=lt fill=ac",
        "headerRow bold ink=lt fill=dk bottom=medium/lt",
        "totalRow bold ink=lt fill=ac-50 top=medium/lt",
        "firstColumn bold ink=lt fill=ac-25 right=medium/lt",
        "lastColumn bold ink=lt fill=ac-25 left=medium/lt",
        "firstRowStripe fill=ac-25",
        "firstColumnStripe fill=ac-25",
    ],
    // TableStyleDark8
    &[
        "wholeTable fill=lt-15",
        "headerRow ink=lt fill=dk",
        "totalRow bold ink=dk top=double/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=lt-35",
        "firstColumnStripe fill=lt-35",
    ],
    // TableStyleDark9..11
    &[
        "wholeTable fill=ac+80",
        "headerRow ink=lt fill=nx",
        "totalRow bold ink=dk top=double/dk",
        "firstColumn bold ink=dk",
        "lastColumn bold ink=dk",
        "firstRowStripe fill=ac+60",
        "firstColumnStripe fill=ac+60",
    ],
];

const PIVOT_LIGHT: &[&[&str]] = &[
    // PivotStyleLight1
    &[
        "wholeTable ink=dk horizontal=thin/lt-15",
        "headerRow bold ink=dk top=thin/dk+50 bottom=thin/dk+50",
        "totalRow bold ink=dk fill=lt top=thin/dk+50 bottom=thin/dk+50",
        "firstRowStripe fill=lt-15 top=thin/lt-35 bottom=thin/lt-35",
        "firstColumnStripe fill=lt-15 left=thin/lt-35 right=thin/lt-35 top=thin/lt-35 bottom=thin/lt-35 vertical=thin/lt-35 horizontal=thin/lt-35",
        "firstSubtotalRow bold ink=dk",
        "secondSubtotalRow bold ink=dk+50",
        "firstRowSubheading bold ink=dk",
        "secondRowSubheading bold ink=dk+50",
        "pageFieldLabels top=thin/dk+50 bottom=thin/dk+50",
        "pageFieldValues top=thin/dk+50 bottom=thin/dk+50",
    ],
    // PivotStyleLight2..7
    &[
        "wholeTable ink=dk horizontal=thin/ac+80",
        "headerRow bold ink=dk top=thin/ac bottom=thin/ac",
        "totalRow bold ink=dk fill=lt top=thin/ac bottom=thin/ac",
        "firstRowStripe fill=ac+80 top=thin/ac+60 bottom=thin/ac+60",
        "firstColumnStripe fill=ac+80 left=thin/ac+60 right=thin/ac+60 top=thin/ac+60 bottom=thin/ac+60 vertical=thin/ac+60 horizontal=thin/ac+60",
        "firstSubtotalRow bold ink=dk",
        "secondSubtotalRow ink=ac",
        "firstRowSubheading bold ink=dk",
        "secondRowSubheading ink=ac",
        "pageFieldLabels top=thin/ac bottom=thin/ac",
        "pageFieldValues top=thin/ac bottom=thin/ac",
    ],
    // PivotStyleLight8
    &[
        "wholeTable ink=dk horizontal=thin/lt-15",
        "headerRow bold ink=dk left=medium/dk+50 right=medium/dk+50 top=medium/dk+50 bottom=medium/dk+50 horizontal=thin/lt",
        "totalRow bold ink=dk left=medium/dk+50 right=medium/dk+50 top=medium/dk+50 bottom=medium/dk+50",
        "firstColumn right=thin/dk+50",
        "firstRowStripe left=thin/lt-35 right=thin/lt-35 top=thin/lt-35 bottom=thin/lt-35",
        "firstColumnStripe left=thin/lt-45 right=thin/lt-45 top=thin/lt-45 bottom=thin/lt-45",
        "firstSubtotalRow bold ink=dk fill=lt-15 top=thin/lt-35 bottom=thin/lt-35",
        "secondSubtotalRow bold ink=dk",
        "secondColumnSubheading top=thin/lt-35",
        "firstRowSubheading bold ink=dk fill=lt-15 bottom=thin/lt",
        "secondRowSubheading bold ink=dk",
    ],
    // PivotStyleLight9..14
    &[
        "wholeTable ink=ac-25 horizontal=thin/ac+80",
        "headerRow bold ink=dk left=medium/ac right=medium/ac top=medium/ac bottom=medium/ac horizontal=thin/lt",
        "totalRow bold ink=dk left=medium/ac right=medium/ac top=medium/ac bottom=medium/ac",
        "firstColumn right=thin/ac",
        "firstRowStripe left=thin/ac+60 right=thin/ac+60 top=thin/ac+60 bottom=thin/ac+60",
        "firstColumnStripe left=thin/ac right=thin/ac top=thin/ac bottom=thin/ac",
        "firstSubtotalRow bold ink=dk fill=ac+80 top=thin/ac+60 bottom=thin/ac+60",
        "secondSubtotalRow bold ink=dk",
        "secondColumnSubheading top=thin/ac+80",
        "thirdColumnSubheading top=thin/ac+80",
        "firstRowSubheading bold ink=dk fill=ac+80 bottom=thin/lt",
        "secondRowSubheading bold ink=dk",
    ],
    // PivotStyleLight15
    &[
        "headerRow bold ink=dk fill=lt-15 bottom=thin/lt-35",
        "totalRow bold ink=dk fill=lt-15 top=thin/lt-35",
        "firstRowStripe fill=lt-15",
        "firstColumnStripe fill=lt-15 left=thin/lt-25 right=thin/lt-25",
        "firstSubtotalColumn fill=lt-15",
        "firstSubtotalRow bold ink=dk top=thin/dk+50 bottom=thin/dk+50",
        "secondSubtotalRow bold ink=dk",
        "firstRowSubheading bold ink=dk bottom=thin/lt-35",
        "secondRowSubheading bold ink=dk",
        "pageFieldLabels fill=lt-15 bottom=thin/lt-35",
        "pageFieldValues fill=lt-15 bottom=thin/lt-35",
    ],
    // PivotStyleLight16..21
    &[
        "headerRow bold ink=dk fill=ac+80 bottom=thin/ac+40",
        "totalRow bold ink=dk fill=ac+80 top=thin/ac+40",
        "firstRowStripe fill=lt-15",
        "firstColumnStripe fill=lt-15 left=thin/lt-25 right=thin/lt-25",
        "firstSubtotalColumn fill=lt-15",
        "firstSubtotalRow bold ink=dk top=thin/ac bottom=thin/ac",
        "secondSubtotalRow bold ink=dk",
        "firstRowSubheading bold ink=dk bottom=thin/ac+40",
        "secondRowSubheading bold ink=dk",
        "pageFieldLabels fill=ac+80 bottom=thin/ac+40",
        "pageFieldValues fill=ac+80 bottom=thin/ac+40",
    ],
    // PivotStyleLight22
    &[
        "wholeTable ink=dk left=thin/dk+50 right=thin/dk+50 top=thin/dk+50 bottom=thin/dk+50 vertical=thin/dk+50",
        "headerRow bold ink=dk bottom=thin/dk+50",
        "totalRow bold ink=dk top=thin/dk+50",
        "firstColumn bold ink=dk",
        "firstRowStripe fill=lt-15 top=thin/dk+50 bottom=thin/dk+50",
        "firstColumnStripe fill=lt-15",
        "firstSubtotalColumn bold ink=dk left=thin/lt-35 right=thin/lt-35",
        "firstSubtotalRow bold ink=dk",
        "secondSubtotalRow bold ink=dk",
        "pageFieldLabels bold ink=dk",
    ],
    // PivotStyleLight23..28
    &[
        "wholeTable ink=ac-25 left=thin/ac right=thin/ac top=thin/ac bottom=thin/ac vertical=thin/ac",
        "headerRow ink=ac-25 bottom=thin/ac",
        "totalRow ink=ac-25 top=thin/ac",
        "firstColumn ink=ac-25",
        "firstRowStripe fill=ac+80 top=thin/dk+50 bottom=thin/dk+50",
        "firstColumnStripe fill=ac+80",
        "firstSubtotalColumn ink=ac-25",
        "firstSubtotalRow ink=ac-25",
        "secondSubtotalRow ink=ac-25",
        "pageFieldLabels ink=ac-25",
    ],
];

const PIVOT_MEDIUM: &[&[&str]] = &[
    // PivotStyleMedium1
    &[
        "wholeTable ink=dk horizontal=thin/lt-15",
        "headerRow ink=lt fill=dk+50 horizontal=thin/dk+50",
        "totalRow bold ink=dk top=double/dk+50",
        "firstRowStripe top=thin/dk+50 bottom=thin/dk+50 horizontal=thin/dk+50",
        "firstColumnStripe left=thin/dk+50 right=thin/dk+50",
        "firstHeaderCell bold ink=lt",
        "firstSubtotalRow bold ink=lt fill=lt-35",
        "secondSubtotalRow bold ink=dk fill=lt-15",
        "firstColumnSubheading bottom=thin/lt-15",
        "firstRowSubheading ink=lt fill=lt-35 bottom=thin/lt-15 horizontal=thin/lt-15",
        "secondRowSubheading fill=lt-15 bottom=thin/lt-15",
        "pageFieldLabels top=thin/lt-15 bottom=thin/lt-15",
        "pageFieldValues top=thin/lt-15 bottom=thin/lt-15",
    ],
    // PivotStyleMedium2..7
    &[
        "wholeTable ink=dk horizontal=thin/ac+80",
        "headerRow ink=lt fill=ac-25 horizontal=thin/ac-25",
        "totalRow bold ink=dk top=double/ac-25",
        "firstRowStripe top=thin/ac-25 bottom=thin/ac-25 horizontal=thin/ac-25",
        "firstColumnStripe left=thin/ac-25 right=thin/ac-25",
        "firstHeaderCell bold ink=lt",
        "firstSubtotalRow bold ink=lt fill=ac+40",
        "secondSubtotalRow bold ink=dk fill=lt-15",
        "firstColumnSubheading bottom=thin/ac+60",
        "firstRowSubheading ink=lt fill=ac+40 bottom=thin/ac+80 horizontal=thin/ac+40",
        "secondRowSubheading fill=ac+80 bottom=thin/ac",
        "pageFieldLabels top=thin/ac+80 bottom=thin/ac+80",
        "pageFieldValues top=thin/ac+80 bottom=thin/ac+80",
    ],
    // PivotStyleMedium8
    &[
        "wholeTable ink=dk",
        "headerRow bold ink=lt fill=dk+50 top=medium/dk+50",
        "totalRow bold ink=dk top=thin/dk bottom=medium/dk+50",
        "firstRowStripe top=thin/lt-25 bottom=thin/lt-25 horizontal=thin/lt-25",
        "firstColumnStripe left=medium/lt-15 right=medium/lt-15",
        "firstSubtotalColumn bold ink=dk left=medium/lt-25 right=medium/lt-25 top=medium/lt-25 bottom=medium/lt-25",
        "firstSubtotalRow bold ink=dk fill=lt-25",
        "secondSubtotalRow bold ink=dk",
        "firstRowSubheading bold ink=dk fill=lt-15",
        "secondRowSubheading bold ink=dk",
        "pageFieldLabels fill=lt-15",
        "pageFieldValues fill=lt-15",
    ],
    // PivotStyleMedium9..14
    &[
        "wholeTable ink=dk",
        "headerRow bold ink=lt fill=ac top=medium/ac-25",
        "totalRow bold ink=dk top=thin/ac-25 bottom=medium/ac-25",
        "firstRowStripe top=thin/ac+40 bottom=thin/ac+40 horizontal=thin/ac+40",
        "firstColumnStripe left=thin/ac+40 right=thin/ac+40",
        "firstSubtotalColumn bold ink=dk left=medium/ac+60 right=medium/ac+60 top=medium/ac+60 bottom=medium/ac+60",
        "firstSubtotalRow bold ink=dk fill=ac+60",
        "secondSubtotalRow bold ink=dk",
        "firstRowSubheading bold ink=dk fill=ac+80",
        "secondRowSubheading bold ink=dk",
        "pageFieldLabels fill=ac+80",
        "pageFieldValues fill=ac+80",
    ],
    // PivotStyleMedium15
    &[
        "wholeTable ink=dk fill=lt-5 left=thin/lt-15 right=thin/lt-15 vertical=thin/lt-15",
        "headerRow ink=lt fill=dk left=none right=none vertical=none",
        "totalRow ink=lt fill=dk left=none right=none vertical=none",
        "firstRowStripe fill=lt-15 top=thin/lt-25 bottom=thin/lt-25",
        "firstColumnStripe fill=lt-15 left=thin/lt-25 right=thin/lt-25",
        "firstSubtotalColumn ink=dk fill=lt-25 left=thin/lt-35 right=thin/lt-35 top=thin/lt-35",
        "firstSubtotalRow bold ink=dk bottom=thin/lt-25",
        "secondSubtotalRow bold ink=dk+50",
        "firstRowSubheading bold ink=dk",
        "secondRowSubheading bold ink=dk+50",
        "thirdRowSubheading bold ink=dk",
        "pageFieldLabels top=thin/dk bottom=thin/dk",
        "pageFieldValues top=thin/dk bottom=thin/dk",
    ],
    // PivotStyleMedium16..21
    &[
        "wholeTable ink=dk fill=ac+80 left=thin/ac+60 right=thin/ac+60 vertical=thin/ac+60",
        "headerRow ink=lt fill=dk left=none right=none vertical=none",
        "totalRow ink=lt fill=dk left=none right=none vertical=none",
        "firstRowStripe fill=ac+80 top=thin/ac+60 bottom=thin/ac+60",
        "firstColumnStripe fill=ac+80 left=thin/ac+60 right=thin/ac+60",
        "firstSubtotalColumn ink=dk fill=ac+60 left=thin/ac+40 right=thin/ac+40 top=thin/ac+40",
        "firstSubtotalRow bold ink=dk bottom=thin/ac+60",
        "secondSubtotalRow bold ink=dk+50",
        "firstRowSubheading bold ink=dk",
        "secondRowSubheading bold ink=dk+50",
        "thirdRowSubheading bold ink=dk",
        "pageFieldLabels top=thin/dk bottom=thin/dk",
        "pageFieldValues top=thin/dk bottom=thin/dk",
    ],
    // PivotStyleMedium22
    &[
        "wholeTable ink=dk+50 fill=lt-15 vertical=thin/lt",
        "headerRow bold ink=dk+50 bottom=thin/lt",
        "totalRow bold ink=dk+50",
        "firstColumn bold ink=dk+50 fill=lt-25",
        "secondRowStripe fill=lt-25",
        "secondColumnStripe fill=lt-25",
        "firstSubtotalRow bold ink=dk",
        "secondSubtotalRow bold ink=dk",
        "firstRowSubheading bold ink=dk",
        "pageFieldLabels bold ink=dk+50 fill=lt-25",
    ],
    // PivotStyleMedium23..28
    &[
        "wholeTable ink=ac-25 fill=ac+80 vertical=thin/lt",
        "headerRow bold ink=ac-25 bottom=thin/lt",
        "totalRow bold ink=ac-25",
        "firstColumn bold ink=ac-25 fill=ac+60",
        "secondRowStripe fill=ac+60",
        "secondColumnStripe fill=ac+60",
        "firstSubtotalRow bold ink=dk",
        "secondSubtotalRow bold ink=dk",
        "firstRowSubheading bold ink=dk",
        "pageFieldLabels bold ink=ac-25 fill=ac+60",
    ],
];

const PIVOT_DARK: &[&[&str]] = &[
    // PivotStyleDark1
    &[
        "wholeTable ink=dk fill=lt-25 horizontal=thin/lt-15",
        "headerRow bold ink=lt fill=dk+50 bottom=thin/lt horizontal=thin/dk+50",
        "totalRow bold ink=lt fill=dk+50",
        "secondRowStripe fill=lt-35",
        "secondColumnStripe left=thin/lt-15 right=thin/lt-15",
        "firstSubtotalRow bold ink=dk bottom=thin/lt-35",
        "firstRowSubheading bold ink=dk fill=lt-15 top=thin/lt-35 bottom=thin/lt-35",
        "secondRowSubheading bold ink=dk",
        "pageFieldLabels bold ink=lt fill=dk+50 horizontal=thin/dk+50",
        "pageFieldValues ink=lt fill=dk+50 horizontal=thin/dk+50",
    ],
    // PivotStyleDark2..7
    &[
        "wholeTable ink=dk fill=ac+60 horizontal=thin/ac+80",
        "headerRow bold ink=lt fill=ac-50 bottom=thin/ac horizontal=thin/ac-50",
        "totalRow bold ink=lt fill=ac-50",
        "secondRowStripe fill=ac+40",
        "secondColumnStripe left=thin/ac+80 right=thin/ac+80",
        "firstSubtotalRow bold ink=dk bottom=thin/ac+80",
        "firstRowSubheading bold ink=dk fill=ac+80 top=thin/ac+40 bottom=thin/ac+40",
        "secondRowSubheading bold ink=dk",
        "pageFieldLabels bold ink=lt fill=ac-50 horizontal=thin/ac-50",
        "pageFieldValues ink=lt fill=ac-50 horizontal=thin/ac-50",
    ],
    // PivotStyleDark8
    &[
        "wholeTable ink=dk fill=lt-15 left=medium/dk+50 right=medium/dk+50 top=medium/dk+50 bottom=medium/dk+50",
        "headerRow bold ink=lt fill=dk+25",
        "totalRow bold ink=lt fill=dk+25",
        "secondRowStripe top=thin/lt-25 bottom=thin/lt-25",
        "firstColumnStripe left=thin/lt-45 right=thin/lt-45",
        "secondColumnStripe left=thin/lt-45 right=thin/lt-45",
        "firstSubtotalRow bold ink=dk fill=lt-25",
        "secondColumnSubheading top=medium/lt-25",
        "thirdColumnSubheading top=medium/lt-25",
        "firstRowSubheading bold ink=dk fill=lt-25 bottom=medium/lt-15",
        "secondRowSubheading bold ink=dk",
        "pageFieldLabels left=medium/dk+50 top=medium/dk+50 bottom=medium/dk+50",
        "pageFieldValues right=medium/dk+50 top=medium/dk+50 bottom=medium/dk+50",
    ],
    // PivotStyleDark9..14
    &[
        "wholeTable ink=dk fill=ac+80 left=medium/dk+50 right=medium/dk+50 top=medium/dk+50 bottom=medium/dk+50",
        "headerRow bold ink=lt fill=dk+25",
        "totalRow bold ink=lt fill=dk+25",
        "secondRowStripe top=thin/ac+60 bottom=thin/ac+60",
        "firstColumnStripe left=thin/ac+40 right=thin/ac+40",
        "secondColumnStripe left=thin/ac+40 right=thin/ac+40",
        "firstSubtotalRow bold ink=dk fill=ac+60",
        "secondColumnSubheading top=medium/ac+80",
        "thirdColumnSubheading top=medium/ac+80",
        "firstRowSubheading bold ink=dk fill=ac+60 bottom=medium/ac+80",
        "secondRowSubheading bold ink=dk",
        "pageFieldLabels left=medium/dk+50 top=medium/dk+50 bottom=medium/dk+50",
        "pageFieldValues right=medium/dk+50 top=medium/dk+50 bottom=medium/dk+50",
    ],
    // PivotStyleDark15
    &[
        "wholeTable ink=lt-15 fill=lt-45",
        "headerRow bold ink=lt fill=dk",
        "totalRow bold ink=lt fill=dk",
        "firstRowStripe top=thin/lt-35 bottom=thin/lt-35",
        "firstColumnStripe left=thin/lt-25 right=thin/lt-25",
        "firstSubtotalColumn fill=dk+50 left=thin/lt-35 right=thin/lt-35 top=thin/lt-35 bottom=thin/lt-35",
        "firstSubtotalRow bold ink=lt",
        "firstColumnSubheading bottom=thin/lt-35",
        "firstRowSubheading bold ink=lt fill=dk+50 bottom=thin/ac1+80",
        "secondRowSubheading bold ink=lt",
        "pageFieldLabels bold ink=lt",
    ],
    // PivotStyleDark16..21
    &[
        "wholeTable ink=ac+80 fill=ac",
        "headerRow bold ink=lt fill=dk",
        "totalRow bold ink=lt fill=dk",
        "firstRowStripe top=thin/ac+40 bottom=thin/ac+40",
        "firstColumnStripe left=thin/ac+40 right=thin/ac+40",
        "firstSubtotalColumn fill=ac-25 left=thin/ac+40 right=thin/ac+40 top=thin/ac+40 bottom=thin/ac+40",
        "firstSubtotalRow bold ink=lt",
        "firstColumnSubheading bottom=thin/ac+40",
        "firstRowSubheading bold ink=lt fill=ac-25",
        "secondRowSubheading bold ink=lt",
        "pageFieldLabels bold ink=lt",
    ],
    // PivotStyleDark22
    &[
        "wholeTable ink=lt-15 fill=lt-50 vertical=thin/lt",
        "headerRow fill=dk+50 bottom=medium/lt",
        "totalRow bold ink=lt top=medium/lt",
        "firstColumn fill=dk+50",
        "secondRowStripe fill=lt-45",
        "secondColumnStripe fill=lt-45",
        "firstHeaderCell bold ink=lt",
        "firstSubtotalRow bold ink=lt-15",
        "secondSubtotalRow bold ink=dk",
        "firstRowSubheading bold ink=lt",
        "secondRowSubheading bold ink=lt",
        "pageFieldLabels fill=dk+50",
    ],
    // PivotStyleDark23..28
    &[
        "wholeTable ink=ac+80 fill=ac vertical=thin/lt",
        "headerRow fill=ac-25 bottom=medium/lt",
        "totalRow bold ink=lt top=medium/lt",
        "firstColumn fill=ac-25",
        "secondRowStripe fill=ac+40",
        "secondColumnStripe fill=ac+40",
        "firstHeaderCell bold ink=lt",
        "firstSubtotalRow ink=ac+80",
        "secondSubtotalRow bold ink=lt",
        "firstRowSubheading bold ink=lt",
        "secondRowSubheading bold ink=lt",
        "pageFieldLabels fill=ac-25",
    ],
];

/// The element formats of the built-in style `name`, or `None` for a name
/// no built-in style carries, or one whose accent the theme does not state.
pub(super) fn built_in_style(name: &str, palette: &StylePalette) -> Option<ElementFormats> {
    let (family, last, digits): (&[Band], usize, &str) = [
        ("TableStyleLight", TABLE_LIGHT, 21),
        ("TableStyleMedium", TABLE_MEDIUM, 28),
        ("TableStyleDark", TABLE_DARK, 11),
        ("PivotStyleLight", PIVOT_LIGHT, 28),
        ("PivotStyleMedium", PIVOT_MEDIUM, 28),
        ("PivotStyleDark", PIVOT_DARK, 28),
    ]
    .into_iter()
    .find_map(|(prefix, family, last)| {
        name.strip_prefix(prefix)
            .map(|digits| (family, last, digits))
    })?;
    let index: usize = digits.parse().ok()?;
    if !(1..=last).contains(&index) {
        return None;
    }
    let (band, member) = ((index - 1) / 7, (index - 1) % 7);
    // The Dark table styles past 8 pair the accents: 9 takes 1 and 2.
    let accent: usize = if name.starts_with("TableStyleDark") && band == 1 {
        member * 2 - usize::from(member > 0)
    } else {
        member
    };
    let lines: Band = family.get(band * 2 + usize::from(member > 0))?;
    lines
        .iter()
        .map(|line| {
            let (element, format) = line.split_once(' ')?;
            Some((element.to_string(), parse_format(format, accent, palette)?))
        })
        .collect()
}

fn parse_format(text: &str, accent: usize, palette: &StylePalette) -> Option<ElementFormat> {
    let mut format = ElementFormat::default();
    for word in text.split(' ') {
        let Some((key, value)) = word.split_once('=') else {
            format.bold = Some(true);
            continue;
        };
        match key {
            "ink" => format.ink = Some(preset_color(value, accent, palette)?),
            "fill" => format.fill = Some(preset_color(value, accent, palette)?),
            side => {
                let rule: Option<Rule> = match value.split_once('/') {
                    Some((style, color)) => {
                        side_rule(Some(style), Some(preset_color(color, accent, palette)?))
                    }
                    None => None,
                };
                *format.side_mut(side.as_bytes())? = Some(rule);
            }
        }
    }
    Some(format)
}

/// A colour word: a slot, then a signed tint in percent.
fn preset_color(word: &str, accent: usize, palette: &StylePalette) -> Option<Color> {
    let split: usize = word.find(['+', '-']).unwrap_or(word.len());
    let (slot, percent) = word.split_at(split);
    let accent_color = |index: usize| palette.accents.get(index.checked_sub(1)?).copied();
    let base: Color = match slot {
        "lt" => palette.light,
        "dk" => palette.dark,
        "ac" => accent_color(accent)?,
        "nx" => accent_color(accent + 1)?,
        _ => accent_color(slot.strip_prefix("ac")?.parse().ok()?)?,
    };
    if percent.is_empty() {
        return Some(base);
    }
    let percent: i32 = percent.parse().ok()?;
    Some(tint(base, f64::from(percent) / 100.0))
}
