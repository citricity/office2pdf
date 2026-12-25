#!/usr/bin/env python3
"""Build the stand-ins this project makes for Office fonts.

Usage: build_sartos.py SOURCE_DIR OUT_DIR

Each is a free font re-proportioned to an Office font's advance widths, so text
wraps and is cut where Office does it. Every letter shape is the free font's
own: it is taken at the setting of the font's width axis that suits the wanted
advance, or widened itself where the font has no such axis. Of the Office font
only numbers are used: advances, x-height, cap height, line metrics and how far
PowerPoint was seen to kern pairs of letters, from stand_in_targets.json and, for Aptos Narrow, sheet_stand_in_advances.rs. Needs
HarfBuzz's hb-subset and hb-shape. See crates/office2pdf/fonts/README.md.
"""

import json
import math
import os
import re
import struct
import subprocess
import sys
import tempfile
import unicodedata
from dataclasses import dataclass
from pathlib import Path

from rename_font import read_tables, write_font

SCRIPTS = Path(__file__).resolve().parent
TARGETS = SCRIPTS / "stand_in_targets.json"
NARROW_ADVANCES = (
    SCRIPTS.parent / "crates/office2pdf/src/render/sheet_stand_in_advances.rs"
)
VERSION = "0.1"
LICENSE = (
    "This Font Software is licensed under the SIL Open Font License, Version 1.1."
)
LICENSE_URL = "https://openfontlicense.org"
UNITS_PER_EM = 2048


@dataclass(frozen=True)
class Source:
    """A free font, variable unless its styles have no weight setting."""

    name: str
    file: str
    copyright: str
    # The settings of its width axis to choose between, if it has one.
    widths: tuple = ()
    # Whether its kerning is kept, because it is that of the target.
    kerned: bool = False
    # The file with its italic, if it has one.
    italic_file: str = ""
    # What its other axes are set to, and for its italic if that differs.
    settings: str = ""
    italic_settings: str = ""


NOTO_SANS = Source(
    "Noto Sans",
    "NotoSans[wdth,wght].ttf",
    "Copyright 2022 The Noto Project Authors "
    "(https://github.com/notofonts/latin-greek-cyrillic)",
    tuple(62.5 + 2.5 * step for step in range(16)),
)
NOTO_X_HEIGHT = 536
OUTFIT = Source(
    "Outfit",
    "Outfit[wght].ttf",
    "Copyright 2021 The Outfit Project Authors "
    "(https://github.com/Outfitio/Outfit-Fonts)",
)
ARCHIVO = Source(
    "Archivo",
    "Archivo[wdth,wght].ttf",
    "Copyright 2020 The Archivo Project Authors "
    "(https://github.com/Omnibus-Type/Archivo)",
    tuple(62.5 + 2.5 * step for step in range(26)),
)
CARLITO = Source(
    "Carlito",
    "Carlito-Regular.ttf",
    "Copyright 2013 The Carlito Project Authors "
    '(https://github.com/googlefonts/carlito), with Reserved Font Name "Carlito"',
    kerned=True,
)
EB_GARAMOND = Source(
    "EB Garamond",
    "EBGaramond[wght].ttf",
    "Copyright 2017 The EB Garamond Project Authors "
    "(https://github.com/octaviopardo/EBGaramond12)",
)
LIBRE_FRANKLIN = Source(
    "Libre Franklin",
    "LibreFranklin[wght].ttf",
    "Copyright 2020 The Libre Franklin Project Authors "
    "(https://github.com/googlefonts/Libre-Franklin)",
)
NOTO_SERIF = Source(
    "Noto Serif",
    "NotoSerif[wdth,wght].ttf",
    "Copyright 2022 The Noto Project Authors "
    "(https://github.com/notofonts/latin-greek-cyrillic)",
    tuple(62.5 + 2.5 * step for step in range(16)),
    italic_file="NotoSerif-Italic[wdth,wght].ttf",
)
NOTO_SANS_MONO = Source(
    "Noto Sans Mono",
    "NotoSansMono[wdth,wght].ttf",
    "Copyright 2022 The Noto Project Authors "
    "(https://github.com/notofonts/latin-greek-cyrillic)",
    tuple(62.5 + 2.5 * step for step in range(16)),
)
OPEN_SANS = Source(
    "Open Sans",
    "OpenSans[wdth,wght].ttf",
    "Copyright 2020 The Open Sans Project Authors "
    "(https://github.com/googlefonts/opensans)",
)
FRANK_RUHL = Source(
    "Frank Ruhl Libre",
    "FrankRuhlLibre[wght].ttf",
    "Copyright 2015 The Frank Ruhl Libre Project Authors "
    "(https://github.com/fontef/frankruhllibre)",
)


GELASIO = Source(
    "Gelasio",
    "Gelasio[wght].ttf",
    "Copyright 2022 The Gelasio Project Authors "
    "(https://github.com/SorkinType/Gelasio)",
    italic_file="Gelasio-Italic[wght].ttf",
)
ARIMO = Source(
    "Arimo",
    "Arimo[wght].ttf",
    "Copyright 2026 The Arimo Project Authors (https://github.com/googlefonts/arimo)",
    italic_file="Arimo-Italic[wght].ttf",
)
ANTON = Source(
    "Anton",
    "Anton-Regular.ttf",
    "Copyright 2020 The Anton Project Authors "
    "(https://github.com/googlefonts/AntonFont.git)",
)
LIBERTINUS = Source(
    "Libertinus Serif",
    "LibertinusSerif-{}.ttf",
    "Copyright 2025 The Libertinus Keyboard Project Authors "
    "(https://github.com/googlefonts/libertinus)",
    italic_file="LibertinusSerif-{}.ttf",
)
BESLEY = Source(
    "Besley",
    "Besley[wght].ttf",
    "Copyright 2020 The Besley Project Authors "
    "(https://github.com/indestructible-type/Besley)",
    italic_file="Besley-Italic[wght].ttf",
)
NEWSREADER = Source(
    "Newsreader",
    "Newsreader[opsz,wght].ttf",
    "Copyright 2020 The Newsreader Project Authors "
    "(http://github.com/productiontype/Newsreader)",
    italic_file="Newsreader-Italic[opsz,wght].ttf",
    settings="opsz=24",
)
SOURCE_SANS = Source(
    "Source Sans 3",
    "SourceSans3[wght].ttf",
    "Copyright 2010-2020 Adobe (http://www.adobe.com/), with Reserved Font Name "
    "'Source'. All Rights Reserved. Source is a trademark of Adobe in the United "
    "States and/or other countries.",
    italic_file="SourceSans3-Italic[wght].ttf",
)
COMMISSIONER = Source(
    "Commissioner",
    "Commissioner[FLAR,VOLM,slnt,wght].ttf",
    "Copyright 2019 The Commissioner Project Authors "
    "(https://github.com/kosbarts/Commissioner)",
    italic_file="Commissioner[FLAR,VOLM,slnt,wght].ttf",
    settings="FLAR=0,VOLM=0,slnt=0",
    italic_settings="FLAR=0,VOLM=0,slnt=-9",
)

SELAWIK = Source(
    "Selawik",
    "Selawik-{}.ttf",
    "(c) 2015 Microsoft Corporation (www.microsoft.com), with Reserved Font Name "
    "Selawik.",
)


@dataclass(frozen=True)
class Style:
    name: str
    weight: int
    # The source's weight setting whose stems come out as thick as the target's.
    source_weight: int
    target: str
    # How far to move every outline outwards, in thousandths of an em, where
    # the source has no weight that thick.
    grow: float = 0


@dataclass(frozen=True)
class Family:
    name: str
    stands_for: str
    source: Source
    styles: tuple
    width_class: int = 5
    # One scale for every letter, rather than one for capitals and one for
    # small letters.
    single_scale: bool = False
    # Whether it holds Hebrew letters alone, which have one height and each its
    # whole width in its shape.
    hebrew: bool = False
    # The files of a free font whose kerning is the target's, one for each style.
    kerning: str = ""


FAMILIES = (
    Family(
        "Sarbria",
        "Cambria",
        NOTO_SERIF,
        (
            Style("Regular", 400, 395, "cambria-regular"),
            Style("Bold", 700, 700, "cambria-bold"),
            Style("Italic", 400, 385, "cambria-italic"),
            Style("BoldItalic", 700, 700, "cambria-bold-italic"),
        ),
        kerning="Caladea-{}.ttf",
    ),
    Family(
        "Sarsolas",
        "Consolas",
        NOTO_SANS_MONO,
        (
            Style("Regular", 400, 420, "consolas-regular"),
            Style("Bold", 700, 655, "consolas-bold"),
        ),
    ),
    Family(
        "Sarvrit",
        "Arial",
        OPEN_SANS,
        (
            Style("Regular", 400, 550, "arial-hebrew-regular"),
            Style("Bold", 700, 730, "arial-hebrew-bold"),
        ),
        hebrew=True,
    ),
    Family(
        "Sarvrit Text",
        "Calibri",
        OPEN_SANS,
        (
            Style("Regular", 400, 475, "calibri-hebrew-regular"),
            Style("Bold", 700, 725, "calibri-hebrew-bold"),
        ),
        hebrew=True,
    ),
    Family(
        "Sarvrit Serif",
        "Times New Roman",
        FRANK_RUHL,
        (
            Style("Regular", 400, 410, "times-hebrew-regular"),
            Style("Bold", 700, 730, "times-hebrew-bold"),
        ),
        hebrew=True,
    ),
    Family(
        "Sartos Narrow",
        "Aptos Narrow",
        NOTO_SANS,
        (
            Style("Regular", 400, 400, "aptos-narrow-regular"),
            Style("Bold", 700, 660, "aptos-narrow-bold"),
        ),
        width_class=3,
        single_scale=True,
    ),
    Family(
        "Sartos",
        "Aptos",
        NOTO_SANS,
        (
            Style("Regular", 400, 420, "aptos-regular"),
            Style("Bold", 700, 690, "aptos-bold"),
        ),
    ),
    Family(
        "Sarchet",
        "Trebuchet MS",
        NOTO_SANS,
        (
            Style("Regular", 400, 440, "trebuchet-ms-regular"),
            Style("Bold", 700, 620, "trebuchet-ms-bold"),
        ),
    ),
    Family(
        "Sartury Emo",
        "Century Gothic",
        OUTFIT,
        (
            Style("Regular", 400, 280, "century-gothic-regular"),
            Style("Bold", 700, 560, "century-gothic-bold"),
        ),
    ),
    Family(
        "Sarero Black",
        "Arial Black",
        ARCHIVO,
        (Style("Regular", 900, 900, "arial-black-regular"),),
    ),
    Family(
        "Sarlite",
        "Calibri Light",
        CARLITO,
        (Style("Regular", 400, None, "calibri-light-regular", grow=-14),),
    ),
    Family(
        "Sarmond",
        "Garamond",
        EB_GARAMOND,
        (
            Style("Regular", 400, 400, "garamond-regular"),
            Style("Bold", 700, 590, "garamond-bold"),
        ),
    ),
    Family(
        "Sarklin",
        "Franklin Gothic Medium",
        LIBRE_FRANKLIN,
        (Style("Regular", 400, 565, "franklin-gothic-medium-regular"),),
    ),
    Family(
        "Sarcida",
        "Lucida Sans Unicode",
        NOTO_SANS,
        (Style("Regular", 400, 465, "lucida-sans-unicode-regular"),),
    ),
    Family(
        "Sarorgia",
        "Georgia",
        GELASIO,
        (
            Style("Regular", 400, 400, "georgia-regular"),
            Style("Bold", 700, 700, "georgia-bold"),
            Style("Italic", 400, 400, "georgia-italic"),
            Style("BoldItalic", 700, 700, "georgia-bold-italic"),
        ),
    ),
    Family(
        "Sarrow",
        "Arial Narrow",
        ARIMO,
        (
            Style("Regular", 400, 405, "arial-narrow-regular"),
            Style("Bold", 700, 700, "arial-narrow-bold"),
            Style("Italic", 400, 405, "arial-narrow-italic"),
            Style("BoldItalic", 700, 700, "arial-narrow-bold-italic"),
        ),
    ),
    Family(
        "Sarqua",
        "Book Antiqua",
        LIBERTINUS,
        (
            Style("Regular", 400, None, "book-antiqua-regular"),
            Style("Bold", 700, None, "book-antiqua-bold"),
            Style("Italic", 400, None, "book-antiqua-italic"),
            Style("BoldItalic", 700, None, "book-antiqua-bold-italic"),
        ),
    ),
    Family(
        "Sarlatino",
        "Palatino Linotype",
        LIBERTINUS,
        (
            Style("Regular", 400, None, "palatino-linotype-regular"),
            Style("Bold", 700, None, "palatino-linotype-bold"),
            Style("Italic", 400, None, "palatino-linotype-italic"),
            Style("BoldItalic", 700, None, "palatino-linotype-bold-italic"),
        ),
    ),
    Family(
        "Sarokman",
        "Bookman Old Style",
        BESLEY,
        (
            Style("Regular", 400, 400, "bookman-old-style-regular"),
            Style("Bold", 700, 780, "bookman-old-style-bold"),
            Style("Italic", 400, 400, "bookman-old-style-italic"),
            Style("BoldItalic", 700, 780, "bookman-old-style-bold-italic"),
        ),
    ),
    Family(
        "Sarstantia",
        "Constantia",
        NEWSREADER,
        (
            Style("Regular", 400, 465, "constantia-regular"),
            Style("Bold", 700, 650, "constantia-bold"),
            Style("Italic", 400, 475, "constantia-italic"),
            Style("BoldItalic", 700, 660, "constantia-bold-italic"),
        ),
    ),
    Family(
        "Sarndara",
        "Candara",
        SOURCE_SANS,
        (
            Style("Regular", 400, 400, "candara-regular"),
            Style("Bold", 700, 625, "candara-bold"),
            Style("Italic", 400, 410, "candara-italic"),
            Style("BoldItalic", 700, 645, "candara-bold-italic"),
        ),
    ),
    Family(
        "Sarbel",
        "Corbel",
        COMMISSIONER,
        (
            Style("Regular", 400, 400, "corbel-regular"),
            Style("Bold", 700, 575, "corbel-bold"),
            Style("Italic", 400, 400, "corbel-italic"),
            Style("BoldItalic", 700, 575, "corbel-bold-italic"),
        ),
    ),
    Family(
        "Sargoe",
        "Segoe UI",
        SELAWIK,
        (
            Style("Regular", 400, None, "segoe-ui-regular"),
            Style("Bold", 700, None, "segoe-ui-bold"),
        ),
    ),
    Family(
        "Sarentury",
        "Century",
        BESLEY,
        (Style("Regular", 400, 400, "century-regular"),),
    ),
    Family(
        "Sarsans",
        "Microsoft Sans Serif",
        ARIMO,
        (Style("Regular", 400, 425, "microsoft-sans-serif-regular"),),
    ),
    Family(
        "Sarpact",
        "Impact",
        ANTON,
        (Style("Regular", 400, None, "impact-regular"),),
    ),
    Family(
        "Sarschweiler",
        "Haettenschweiler",
        ANTON,
        (Style("Regular", 400, None, "haettenschweiler-regular"),),
    ),
)
# How far each letter goes from the shared width setting to its own. The rest
# goes into its side bearings, so neighbours do not differ too much in shape.
OWN_SHARE = 0.5
# The letters the shared setting is averaged over.
COMMON_LETTERS = "etaoinshrdlucmfwypvbgk"
COMMON_HEBREW = "\u05d9\u05d5\u05d4\u05dc\u05d0\u05de\u05e8\u05ea\u05d1\u05e9"
# The letter whose top is the height of the Hebrew ones.
TALL_HEBREW = "\u05d4"
# A letter this much (in em) too wide is narrowed itself, not its bearings.
BEARING_LIMIT = 0.004


def table_body(source, name, item):
    pattern = rf"const {name}: \[{item}; \d+\] = \[(.*?)\n\];"
    return re.search(pattern, source, re.S).group(1)


def read_characters(source, name):
    literal = re.compile(r"'(?:\\u\{([0-9A-Fa-f]+)\}|\\?(.))'", re.S)
    return [
        int(match[1], 16) if match[1] else ord(match[2])
        for match in literal.finditer(table_body(source, name, "char"))
    ]


def read_advances(source, name):
    return [int(value) for value in re.findall(r"\d+", table_body(source, name, "u16"))]


def read_targets():
    targets = json.loads(TARGETS.read_text(encoding="utf-8"))
    for target in targets.values():
        target["characters"] = [ord(character) for character in target["characters"]]
    source = NARROW_ADVANCES.read_text(encoding="utf-8")
    characters = read_characters(source, "COVERED")
    characters += read_characters(source, "EXTENDED")
    for style, x_height in (("regular", 0.4961), ("bold", 0.5010)):
        table = f"APTOS_NARROW_{style.upper()}"
        targets[f"aptos-narrow-{style}"] = {
            "ascent": 1923,
            "descent": -577,
            "line_gap": 0,
            "typo": [1923, -577, 0],
            "win": [2068, 563],
            "x_height": x_height * UNITS_PER_EM,
            "characters": characters,
            "advances": read_advances(source, table)
            + read_advances(source, f"{table}_EXTENDED"),
        }
    return targets


class Face:
    """One static TrueType face, as hb-subset writes it, at 1000 units to the em."""

    def __init__(self, path, grow=0):
        self.grow = grow
        self.tables = read_tables(Path(path).read_bytes())
        self.em = struct.unpack_from(">H", self.tables[b"head"], 18)[0]
        self.count = struct.unpack_from(">H", self.tables[b"maxp"], 4)[0]
        long_offsets = struct.unpack_from(">h", self.tables[b"head"], 50)[0]
        size, scale = ("I", 1) if long_offsets else ("H", 2)
        offsets = struct.unpack_from(f">{self.count + 1}{size}", self.tables[b"loca"])
        self.offsets = [offset * scale for offset in offsets]
        measured = struct.unpack_from(">H", self.tables[b"hhea"], 34)[0]
        self.advances = [
            struct.unpack_from(">H", self.tables[b"hmtx"], 4 * min(glyph, measured - 1))[0]
            * 1000
            / self.em
            for glyph in range(self.count)
        ]
        self.glyphs = self.read_cmap()

    def read_cmap(self):
        cmap = self.tables[b"cmap"]
        glyphs = {}
        for index in range(struct.unpack_from(">H", cmap, 2)[0]):
            start = struct.unpack_from(">I", cmap, 8 + 8 * index)[0]
            table_format = struct.unpack_from(">H", cmap, start)[0]
            if table_format == 12:
                for group in range(struct.unpack_from(">I", cmap, start + 12)[0]):
                    first, last, glyph = struct.unpack_from(
                        ">III", cmap, start + 16 + 12 * group
                    )
                    for character in range(first, last + 1):
                        glyphs[character] = glyph + character - first
            elif table_format == 4:
                self.read_segments(cmap, start, glyphs)
        return glyphs

    @staticmethod
    def read_segments(cmap, start, glyphs):
        size = struct.unpack_from(">H", cmap, start + 6)[0]
        for at in range(start + 14, start + 14 + size, 2):
            last = struct.unpack_from(">H", cmap, at)[0]
            first = struct.unpack_from(">H", cmap, at + size + 2)[0]
            delta = struct.unpack_from(">H", cmap, at + 2 * size + 2)[0]
            range_at = at + 3 * size + 2
            range_offset = struct.unpack_from(">H", cmap, range_at)[0]
            for character in range(first, min(last, 0xFFFE) + 1):
                glyph = character
                if range_offset:
                    glyph = struct.unpack_from(
                        ">H", cmap, range_at + range_offset + 2 * (character - first)
                    )[0]
                    if glyph == 0:
                        continue
                glyph = (glyph + delta) & 0xFFFF
                if glyph:
                    glyphs.setdefault(character, glyph)

    def outline(self, glyph):
        """The glyph's contours as (x, y, on-curve) points, composites flattened."""
        scale = 1000 / self.em
        contours = [
            [(x * scale, y * scale, on) for x, y, on in contour]
            for contour in self.drawn_outline(glyph)
        ]
        return [grown(contour, self.grow) for contour in contours] if self.grow else contours

    def drawn_outline(self, glyph):
        data = self.tables[b"glyf"][self.offsets[glyph] : self.offsets[glyph + 1]]
        if not data:
            return []
        contours = struct.unpack_from(">h", data)[0]
        if contours < 0:
            return self.composite(data)
        ends = struct.unpack_from(f">{contours}H", data, 10)
        at = 10 + 2 * contours
        at += 2 + struct.unpack_from(">H", data, at)[0]
        count = ends[-1] + 1
        flags = []
        while len(flags) < count:
            flag = data[at]
            at += 1
            flags.append(flag)
            if flag & 8:
                flags += [flag] * data[at]
                at += 1
        xs, at = read_axis(data, at, flags, 2, 16)
        ys, at = read_axis(data, at, flags, 4, 32)
        points = [(x, y, flag & 1) for x, y, flag in zip(xs, ys, flags)]
        starts = [0] + [end + 1 for end in ends[:-1]]
        return [points[start : end + 1] for start, end in zip(starts, ends)]

    def composite(self, data):
        contours = []
        at = 10
        more = True
        while more:
            flags, part = struct.unpack_from(">HH", data, at)
            at += 4
            if not flags & 2:
                sys.exit("a composite placed by points is not supported")
            words = flags & 1
            dx, dy = struct.unpack_from(">hh" if words else ">bb", data, at)
            at += 4 if words else 2
            scales = 1 if flags & 8 else 2 if flags & 0x40 else 4 if flags & 0x80 else 0
            values = [
                value / 16384 for value in struct.unpack_from(f">{scales}h", data, at)
            ]
            at += 2 * scales
            xx, xy, yx, yy = {
                0: lambda: (1, 0, 0, 1),
                1: lambda: (values[0], 0, 0, values[0]),
                2: lambda: (values[0], 0, 0, values[1]),
                4: lambda: tuple(values),
            }[scales]()
            for contour in self.drawn_outline(part):
                contours.append(
                    [
                        (x * xx + y * yx + dx, x * xy + y * yy + dy, on)
                        for x, y, on in contour
                    ]
                )
            more = flags & 0x20
        return contours


def grown(contour, distance):
    """The contour moved outwards: its ink lies to the right of its direction."""
    points = [point[:2] for point in contour]
    moved = []
    for index, (x, y, on) in enumerate(contour):
        normals = []
        for step in (-1, 1):
            at = index
            for _ in points:
                at = (at + step) % len(points)
                if points[at] != (x, y):
                    break
            dx, dy = (points[at][0] - x) * step, (points[at][1] - y) * step
            length = math.hypot(dx, dy) or 1
            normals.append((-dy / length, dx / length))
        across = [first + second for first, second in zip(*normals)]
        # Sharp corners would shoot out.
        share = max(sum(value * value for value in across) / 2, 0.5)
        moved.append(
            (x + across[0] * distance / share, y + across[1] * distance / share, on)
        )
    return moved


def read_axis(data, at, flags, short, same):
    values = []
    value = 0
    for flag in flags:
        if flag & short:
            value += data[at] if flag & same else -data[at]
            at += 1
        elif not flag & same:
            value += struct.unpack_from(">h", data, at)[0]
            at += 2
        values.append(value)
    return values, at


def blend(narrower, wider, share):
    """The outline `share` of the way from one width setting to the next."""
    return [
        [
            (x0 + (x1 - x0) * share, y0 + (y1 - y0) * share, on)
            for (x0, y0, on), (x1, y1, _) in zip(first, second, strict=True)
        ]
        for first, second in zip(narrower, wider, strict=True)
    ]


class Heights:
    """How the source's heights become the target's."""

    def __init__(self, face, target, single_scale, hebrew):
        if hebrew:
            self.x_height = self.cap_height = self.top(face, TALL_HEBREW)
            self.small = target["cap_height"] / self.x_height
            self.capital = self.ascender = self.small
            return
        # Sartos Narrow's bold is scaled as its regular is.
        self.x_height = NOTO_X_HEIGHT if single_scale else self.top(face, "x")
        wanted = target["x_height"] / UNITS_PER_EM
        self.small = UNITS_PER_EM / 1000 * wanted / (self.x_height / 1000)
        if single_scale:
            self.cap_height, self.capital = self.x_height, self.small
        else:
            self.cap_height = self.top(face, "H")
            self.capital = target["cap_height"] / self.cap_height
        # Between the x-height and the height of the capitals.
        rise = self.cap_height - self.x_height
        top = self.cap_height * self.capital - self.x_height * self.small
        self.ascender = top / rise if rise else self.small

    @staticmethod
    def top(face, letter):
        outline = face.outline(face.glyphs[ord(letter)])
        return max(y for contour in outline for _, y, _ in contour)

    def scaler(self, character):
        small = unicodedata.category(chr(character)) == "Ll"
        if self.ascender == self.small or not small:
            return lambda y: y * self.capital

        def small_letter(y):
            above = max(y - self.x_height, 0)
            return min(y, self.x_height) * self.small + above * self.ascender

        return small_letter


def width_position(advances, wanted):
    """Where among the width settings, as a fractional index, the advance is `wanted`."""
    if wanted <= advances[0]:
        return 0.0
    for index, (low, high) in enumerate(zip(advances, advances[1:])):
        if low <= wanted <= high and high > low:
            return index + (wanted - low) / (high - low)
    return float(len(advances) - 1)


def encode_glyph(contours):
    """The glyph's data and its bounding box."""
    points = [
        (round(x), round(y), on) for contour in contours for x, y, on in contour
    ]
    if not points:
        return b"", None
    xs, ys = [x for x, _, _ in points], [y for _, y, _ in points]
    box = (min(xs), min(ys), max(xs), max(ys))
    ends = []
    for contour in contours:
        ends.append((ends[-1] if ends else -1) + len(contour))
    flags, x_data, y_data = bytearray(), b"", b""
    last_x = last_y = 0
    for x, y, on in points:
        x_flag, x_bytes = encode_step(x - last_x, 2, 16)
        y_flag, y_bytes = encode_step(y - last_y, 4, 32)
        flags.append(on | x_flag | y_flag)
        x_data += x_bytes
        y_data += y_bytes
        last_x, last_y = x, y
    # The strokes of a variable font's letters may overlap.
    flags[0] |= 0x40
    data = struct.pack(">5h", len(contours), *box)
    data += struct.pack(f">{len(ends)}HH", *ends, 0)
    data += bytes(flags) + x_data + y_data
    return data + b"\0" * (-len(data) % 4), box


def encode_step(step, short, same):
    if step == 0:
        return same, b""
    if abs(step) < 256:
        return short | (same if step > 0 else 0), bytes([abs(step)])
    return 0, struct.pack(">h", step)


def encode_cmap(glyphs):
    segments = []
    for character, glyph in sorted(glyphs.items()):
        delta = glyph - character
        if segments and segments[-1][1:] == [character - 1, delta]:
            segments[-1][1] = character
        else:
            segments.append([character, character, delta])
    segments.append([0xFFFF, 0xFFFF, 1])
    count = len(segments)
    selector = count.bit_length() - 1
    search_range = 2 << selector
    words = [2 * count, search_range, selector, 2 * count - search_range]
    words += [last for _, last, _ in segments] + [0]
    words += [first for first, _, _ in segments]
    words += [delta & 0xFFFF for _, _, delta in segments]
    words += [0] * count
    body = struct.pack(f">{len(words)}H", *words)
    table = struct.pack(">HHH", 4, len(body) + 6, 0) + body
    # One table for the Unicode and the Windows platform.
    return struct.pack(">HHHHIHHI", 0, 2, 0, 3, 20, 3, 1, 20) + table


def read_kerning(path, characters):
    """How far the font moves the second letter of each pair, in thousandths of an em.

    Pairs of Latin letters and punctuation only, the ones that slides hold.
    """
    letters = [
        character
        for character in characters
        if 0x20 < character < 0x100 or 0x2010 < character < 0x2027
    ]
    pairs = [(first, second) for first in letters for second in letters]
    em = struct.unpack_from(">H", read_tables(Path(path).read_bytes())[b"head"], 18)[0]
    with tempfile.NamedTemporaryFile("w", encoding="utf-8") as text:
        text.writelines(f"{chr(first)}{chr(second)}\n" for first, second in pairs)
        text.flush()
        shaped = [
            subprocess.run(
                [
                    *("hb-shape", "--no-glyph-names", "--no-clusters"),
                    f"--features=-liga,-clig,-calt,{kerning}kern",
                    *(f"--text-file={text.name}", str(path)),
                ],
                check=True,
                capture_output=True,
                text=True,
            ).stdout.splitlines()
            for kerning in "+-"
        ]
    advance = re.compile(r"\[\d+\+(-?\d+)\|")
    kerning = {}
    for pair, kerned, plain in zip(pairs, *shaped, strict=True):
        with_kerning, without = advance.match(kerned), advance.match(plain)
        if with_kerning and without and with_kerning[1] != without[1]:
            step = int(with_kerning[1]) - int(without[1])
            kerning[pair] = step * 1000 / em
    return kerning


def measured_kerning(targets, name):
    """The kerning of the target, as measured on PowerPoint's own output.

    By first letter, then by distance in thousandths of an em.
    """
    target = targets[name]
    target = targets.get(target.get("kerning_of"), target)
    return {
        (ord(first), ord(second)): int(step)
        for first, steps in target.get("kerning", {}).items()
        for step, seconds in steps.items()
        for second in seconds
    }


def encode_kerning(kerning, numbers, scale):
    pairs = sorted(
        (numbers[first], numbers[second], round(value * scale))
        for (first, second), value in kerning.items()
        if round(value * scale) and first in numbers and second in numbers
    )
    # The table states its length in 16 bits.
    assert len(pairs) < 10920
    selector = len(pairs).bit_length() - 1
    search_range = 6 << selector
    data = struct.pack(">HH", 0, 1)
    data += struct.pack(">HHH", 0, 14 + 6 * len(pairs), 1)
    data += struct.pack(
        ">4H", len(pairs), search_range, selector, 6 * len(pairs) - search_range
    )
    return data + b"".join(struct.pack(">HHh", *pair) for pair in pairs)


def encode_names(family, style):
    postscript = f"{family.name.replace(' ', '')}-{style.name}"
    description = (
        f"Modified from {family.source.name}: scaled and with other letter widths, "
        f"to be metric-compatible with {family.stands_for}."
    )
    names = {
        0: family.source.copyright,
        1: family.name,
        2: style.name.replace("BoldItalic", "Bold Italic"),
        3: f"{VERSION};{postscript}",
        4: f"{family.name} {style.name}".removesuffix(" Regular")
        .replace("BoldItalic", "Bold Italic"),
        5: f"Version {VERSION}",
        6: postscript,
        10: description,
        13: LICENSE,
        14: LICENSE_URL,
    }
    records, data = b"", b""
    for name, text in sorted(names.items()):
        value = text.encode("utf-16-be")
        records += struct.pack(">6H", 3, 1, 0x409, name, len(value), len(data))
        data += value
    return struct.pack(">HHH", 0, len(names), 6 + len(records)) + records + data


def missing_glyph():
    outer = [(200, 0, 1), (200, 1300, 1), (824, 1300, 1), (824, 0, 1)]
    inner = [(300, 100, 1), (724, 100, 1), (724, 1200, 1), (300, 1200, 1)]
    return [outer, inner], 1024


def width_instances(source, path, style, characters, folder):
    unicodes = ",".join(f"{character:X}" for character in characters)
    faces = []
    for width in source.widths or (None,):
        output = os.path.join(folder, f"{width}.ttf")
        italic = "Italic" in style.name
        settings = (italic and source.italic_settings) or source.settings
        variations = ",".join(
            [f"wght={style.source_weight}"]
            + ([f"wdth={width}"] if width else [])
            + ([settings] if settings else [])
        )
        command = [
            "hb-subset",
            str(path),
            *([f"--variations={variations}"] if style.source_weight else []),
            f"--unicodes={unicodes}",
            "--no-hinting",
            "--layout-features=",
            "--drop-tables+=GSUB,GPOS,GDEF,STAT",
            "-o",
            output,
        ]
        subprocess.run(command, check=True)
        faces.append(Face(output, style.grow))
    return faces


class Setting:
    """How a letter of the source gets its width: by axis, or by stretching."""

    def __init__(self, faces, scale):
        self.faces = faces
        self.scale = scale

    def own(self, glyph, wanted):
        advances = [face.advances[glyph] * self.scale for face in self.faces]
        if len(advances) == 1:
            return wanted / advances[0] if advances[0] else 1.0
        return width_position(advances, wanted)

    def drawn(self, glyph, at):
        """The outline and the advance at a setting, in the target's units."""
        if len(self.faces) == 1:
            face, stretch = self.faces[0], self.scale * at
            contours, advance = face.outline(glyph), face.advances[glyph] * stretch
        else:
            index = min(int(at), len(self.faces) - 2)
            low, high = self.faces[index], self.faces[index + 1]
            share, stretch = at - index, self.scale
            contours = blend(low.outline(glyph), high.outline(glyph), share)
            step = high.advances[glyph] - low.advances[glyph]
            advance = (low.advances[glyph] + step * share) * stretch
        contours = [[(x * stretch, y, on) for x, y, on in line] for line in contours]
        return contours, advance


def fitted(contours, bottom, top):
    """Heights moved so that the outline runs from `bottom` to `top`.

    Digits of the old style sit at three heights, which the source's may not.
    """
    heights = [y for contour in contours for _, y, _ in contour]
    low, high = min(heights), max(heights)
    return lambda y: bottom + (y - low) * (top - bottom) / (high - low)


def draw(faces, target, family):
    """Each character's outline and advance, `.notdef` first."""
    glyph_of = faces[0].glyphs
    advances = dict(zip(target["characters"], target["advances"], strict=True))
    heights = Heights(faces[0], target, family.single_scale, family.hebrew)
    common = COMMON_HEBREW if family.hebrew else COMMON_LETTERS
    own_share = 1 if family.hebrew else OWN_SHARE
    setting = Setting(faces, heights.small)
    shared = sum(
        setting.own(glyph_of[ord(letter)], advances[ord(letter)])
        for letter in common
    ) / len(common)
    drawn = [missing_glyph()]
    numbers = {}
    digits = dict(zip(range(ord("0"), ord("9") + 1), target.get("digits", ())))
    for character, wanted in sorted(advances.items()):
        if character not in glyph_of:
            continue
        glyph = glyph_of[character]
        at = shared + (setting.own(glyph, wanted) - shared) * own_share
        contours, advance = setting.drawn(glyph, at)
        spare = wanted - advance
        if advance > 0 and spare < -BEARING_LIMIT * UNITS_PER_EM:
            stretch, shift = wanted / advance, 0
        else:
            stretch, shift = 1, spare / 2
        height = heights.scaler(character)
        if character in digits:
            height = fitted(contours, *digits[character])
        contours = [
            [(x * stretch + shift, height(y), on) for x, y, on in contour]
            for contour in contours
        ]
        numbers[character] = len(drawn)
        drawn.append((contours, wanted))
    return drawn, numbers, heights


def assemble(tables, drawn, numbers, heights, target, family, style, kerning):
    glyf, metrics, offsets, boxes = b"", b"", [0], []
    for contours, advance in drawn:
        data, box = encode_glyph(contours)
        glyf += data
        offsets.append(len(glyf))
        metrics += struct.pack(">Hh", advance, box[0] if box else 0)
        if box:
            boxes.append((advance, *box))
    count = len(drawn)
    em = struct.unpack_from(">H", tables[b"head"], 18)[0]
    bold = style.weight >= 700
    italic = "Italic" in style.name
    left = min(box[1] for box in boxes)
    right = max(box[3] for box in boxes)
    bottom = min(box[2] for box in boxes)
    top = max(box[4] for box in boxes)

    head = bytearray(tables[b"head"])
    head[8:12] = b"\0" * 4
    struct.pack_into(">H", head, 18, UNITS_PER_EM)
    struct.pack_into(">4hH", head, 36, left, bottom, right, top, int(bold) | int(italic) << 1)
    struct.pack_into(">h", head, 50, 1)

    hhea = bytearray(tables[b"hhea"])
    widest = max(advance for _, advance in drawn)
    least_right_bearing = min(box[0] - box[3] for box in boxes)
    struct.pack_into(
        ">hhhHhhh",
        hhea,
        4,
        *(target["ascent"], target["descent"], target["line_gap"]),
        *(widest, left, least_right_bearing, right),
    )
    struct.pack_into(">H", hhea, 34, count)

    maxp = bytearray(tables[b"maxp"])
    most_points = max(sum(map(len, contours)) for contours, _ in drawn)
    most_contours = max(len(contours) for contours, _ in drawn)
    struct.pack_into(">5H", maxp, 4, count, most_points, most_contours, 0, 0)
    struct.pack_into(">HH", maxp, 28, 0, 0)

    os2 = bytearray(tables[b"OS/2"])
    # Script positions, strikeout, x-height and cap height are design sizes.
    for at in (*range(10, 30, 2), 86, 88):
        size = struct.unpack_from(">h", os2, at)[0]
        struct.pack_into(">h", os2, at, round(size * 1000 / em * heights.small))
    average = round(sum(advance for _, advance in drawn) / count)
    struct.pack_into(">hHH", os2, 2, average, style.weight, family.width_class)
    if "strikeout" in target:
        struct.pack_into(">2h", os2, 26, *target["strikeout"])
    os2[58:62] = b"    "
    # BOLD or REGULAR, and USE_TYPO_METRICS where those are the hhea ones.
    typographic = target["typo"][:2] == [target["ascent"], target["descent"]]
    shape = (0x20 if bold else 0) | (0x01 if italic else 0) or 0x40
    selection = (0x80 if typographic else 0) | shape
    struct.pack_into(">HHH", os2, 62, selection, min(numbers), max(numbers))
    struct.pack_into(">hhhHH", os2, 68, *target["typo"], *target["win"])

    post = bytearray(tables[b"post"][:32])
    struct.pack_into(">I", post, 0, 0x30000)
    underline = struct.unpack_from(">hh", post, 8)
    scaled = (round(value * 1000 / em * heights.small) for value in underline)
    struct.pack_into(">hh", post, 8, *target.get("underline", scaled))

    kern = {}
    if kerning:
        kern[b"kern"] = encode_kerning(kerning, numbers, UNITS_PER_EM / 1000)
    return write_font(
        b"\0\1\0\0",
        {
            **kern,
            b"head": bytes(head),
            b"hhea": bytes(hhea),
            b"maxp": bytes(maxp),
            b"OS/2": bytes(os2),
            b"post": bytes(post),
            b"hmtx": metrics,
            b"loca": struct.pack(f">{count + 1}I", *offsets),
            b"glyf": glyf,
            b"cmap": encode_cmap(numbers),
            b"name": encode_names(family, style),
        },
    )


MATHS = Family(
    "Sarbria Math",
    "Cambria Math",
    Source(
        "STIX Two Math",
        "STIXTwoMath-Regular.ttf",
        "Copyright 2001-2021 The STIX Fonts Project Authors "
        "(https://github.com/stipub/stixfonts), with Reserved Font Name \"TM Math\". "
        "STIX Fonts\u2122 is a trademark of The Institute of Electrical and Electronics "
        "Engineers, Inc.",
    ),
    (Style("Regular", 400, None, ""),),
)
# What an equation holds: letters, accents, operators, arrows, brackets, shapes.
MATHS_CHARACTERS = (
    "20-7E,A0-FF,300-338,391-3F6,2010-206F,2070-209F,20D0-20F0,2100-214F,2190-22FF,"
    "2308-230B,2320-2321,23B0-23E1,25A0-25FF,27E6-27EF,27F5-27FF,2A00-2A2F,2A7D-2AB0,"
    "1D400-1D7FF"
)
# How much larger its letters are drawn, to be as wide as Cambria Math's.
MATHS_SCALE = 1.03


def build_maths(sources, output):
    """Cut the maths font down and scale the whole of it, by its em alone."""
    with tempfile.TemporaryDirectory() as folder:
        small = Path(folder) / "maths.ttf"
        subprocess.run(
            [
                "hb-subset",
                str(Path(sources) / MATHS.source.file),
                f"--output-file={small}",
                f"--unicodes={MATHS_CHARACTERS}",
                "--no-hinting",
            ],
            check=True,
        )
        tables = read_tables(small.read_bytes())
    head = bytearray(tables[b"head"])
    em = struct.unpack_from(">H", head, 18)[0]
    head[8:12] = b"\0" * 4
    struct.pack_into(">H", head, 18, round(em / MATHS_SCALE))
    names = encode_names(MATHS, MATHS.styles[0])
    font = write_font(b"\0\1\0\0", {**tables, b"head": bytes(head), b"name": names})
    (Path(output) / "SarbriaMath-Regular.ttf").write_bytes(font)
    print(f"SarbriaMath-Regular.ttf: {len(font)} bytes")


def main(sources, output):
    build_maths(sources, output)
    targets = read_targets()
    for family in FAMILIES:
        for style in family.styles:
            target = targets[style.target]
            with tempfile.TemporaryDirectory() as folder:
                italic = "Italic" in style.name
                file = family.source.italic_file if italic else family.source.file
                faces = width_instances(
                    family.source,
                    Path(sources) / file.format(style.name),
                    style,
                    target["characters"],
                    folder,
                )
            drawn, numbers, heights = draw(faces, target, family)
            kerning = {}
            if family.source.kerned or family.kerning:
                file = family.kerning.format(style.name) or family.source.file
                kerning = read_kerning(Path(sources) / file, numbers)
            kerning.update(measured_kerning(targets, style.target))
            font = assemble(
                *(faces[0].tables, drawn, numbers, heights),
                *(target, family, style, kerning),
            )
            name = f"{family.name.replace(' ', '')}-{style.name}.ttf"
            (Path(output) / name).write_bytes(font)
            print(f"{name}: {len(numbers)} characters, {len(font)} bytes")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(*sys.argv[1:])
