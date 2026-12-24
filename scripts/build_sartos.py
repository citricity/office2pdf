#!/usr/bin/env python3
"""Build Sartos Narrow: Noto Sans with Aptos Narrow's advance widths.

Usage: build_sartos.py NOTO_SANS_VF OUT_DIR

Every letter is Noto Sans's own, taken from its variable font at the setting of
the width axis that suits the wanted advance, so its strokes keep their weight.
Of Aptos Narrow only numbers are used: the advances in
crates/office2pdf/src/render/sheet_stand_in_advances.rs, the x-height and the
line metrics. Needs HarfBuzz's hb-subset. See crates/office2pdf/fonts/README.md.
"""

import os
import re
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

from rename_font import read_tables, write_font

ADVANCES = (
    Path(__file__).resolve().parent.parent
    / "crates/office2pdf/src/render/sheet_stand_in_advances.rs"
)
FAMILY = "Sartos Narrow"
VERSION = "0.1"
COPYRIGHT = (
    "Copyright 2022 The Noto Project Authors "
    "(https://github.com/notofonts/latin-greek-cyrillic)"
)
DESCRIPTION = (
    "Modified from Noto Sans: scaled and with other letter widths, to be "
    "metric-compatible with Aptos Narrow."
)
LICENSE = (
    "This Font Software is licensed under the SIL Open Font License, Version 1.1."
)
LICENSE_URL = "https://openfontlicense.org"

UNITS_PER_EM = 2048
NOTO_X_HEIGHT = 536 / 1000
ASCENT, DESCENT = 1923, -577
WIN_ASCENT, WIN_DESCENT = 2068, 563
# Name, OS/2 weight, Noto's weight setting, x-height in em, advance tables.
STYLES = (
    ("Regular", 400, 400, 0.4961, "APTOS_NARROW_REGULAR"),
    ("Bold", 700, 660, 0.5010, "APTOS_NARROW_BOLD"),
)
WIDTH_SETTINGS = [62.5 + 2.5 * step for step in range(16)]
# How far each letter goes from the shared width setting to its own. The rest
# goes into its side bearings, so neighbours do not differ too much in shape.
OWN_SHARE = 0.5
# The letters the shared setting is averaged over.
COMMON_LETTERS = "etaoinshrdlucmfwypvbgk"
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


class Face:
    """One static TrueType face, as hb-subset writes it."""

    def __init__(self, path):
        self.tables = read_tables(Path(path).read_bytes())
        self.count = struct.unpack_from(">H", self.tables[b"maxp"], 4)[0]
        long_offsets = struct.unpack_from(">h", self.tables[b"head"], 50)[0]
        size, scale = ("I", 1) if long_offsets else ("H", 2)
        offsets = struct.unpack_from(f">{self.count + 1}{size}", self.tables[b"loca"])
        self.offsets = [offset * scale for offset in offsets]
        measured = struct.unpack_from(">H", self.tables[b"hhea"], 34)[0]
        self.advances = [
            struct.unpack_from(">H", self.tables[b"hmtx"], 4 * min(glyph, measured - 1))[0]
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
            for contour in self.outline(part):
                contours.append(
                    [
                        (x * xx + y * yx + dx, x * xy + y * yy + dy, on)
                        for x, y, on in contour
                    ]
                )
            more = flags & 0x20
        return contours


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


def blend(narrower, wider, share, scale):
    """The outline `share` of the way from one width setting to the next."""
    return [
        [
            (
                (x0 + (x1 - x0) * share) * scale,
                (y0 + (y1 - y0) * share) * scale,
                on,
            )
            for (x0, y0, on), (x1, y1, _) in zip(first, second, strict=True)
        ]
        for first, second in zip(narrower, wider, strict=True)
    ]


def width_position(advances, wanted):
    """Where on WIDTH_SETTINGS, as a fractional index, the advance is `wanted`."""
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


def encode_names(style):
    bold = style == "Bold"
    postscript = f"{FAMILY.replace(' ', '')}-{style}"
    names = {
        0: COPYRIGHT,
        1: FAMILY,
        2: style,
        3: f"{VERSION};{postscript}",
        4: f"{FAMILY} Bold" if bold else FAMILY,
        5: f"Version {VERSION}",
        6: postscript,
        10: DESCRIPTION,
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


def width_instances(source, weight, characters, folder):
    unicodes = ",".join(f"{character:X}" for character in characters)
    faces = []
    for width in WIDTH_SETTINGS:
        path = os.path.join(folder, f"{weight}-{width}.ttf")
        command = [
            "hb-subset",
            source,
            f"--variations=wght={weight},wdth={width}",
            f"--unicodes={unicodes}",
            "--no-hinting",
            "--layout-features=",
            "--drop-tables+=GSUB,GPOS,GDEF,STAT",
            "-o",
            path,
        ]
        subprocess.run(command, check=True)
        faces.append(Face(path))
    return faces


def draw(faces, targets, scale):
    """Each character's outline and advance, `.notdef` first."""
    glyph_of = faces[0].glyphs

    def position(character):
        advances = [face.advances[glyph_of[character]] * scale for face in faces]
        return width_position(advances, targets[character])

    shared = sum(position(ord(letter)) for letter in COMMON_LETTERS)
    shared /= len(COMMON_LETTERS)
    drawn = [missing_glyph()]
    numbers = {}
    for character, wanted in sorted(targets.items()):
        if character not in glyph_of:
            continue
        glyph = glyph_of[character]
        at = shared + (position(character) - shared) * OWN_SHARE
        index = min(int(at), len(faces) - 2)
        low, high = faces[index], faces[index + 1]
        contours = blend(low.outline(glyph), high.outline(glyph), at - index, scale)
        step = high.advances[glyph] - low.advances[glyph]
        advance = (low.advances[glyph] + step * (at - index)) * scale
        spare = wanted - advance
        if advance > 0 and spare < -BEARING_LIMIT * UNITS_PER_EM:
            stretch, shift = wanted / advance, 0
        else:
            stretch, shift = 1, spare / 2
        contours = [
            [(x * stretch + shift, y, on) for x, y, on in contour]
            for contour in contours
        ]
        numbers[character] = len(drawn)
        drawn.append((contours, wanted))
    return drawn, numbers


def assemble(tables, drawn, numbers, style, weight, scale):
    glyf, metrics, offsets, boxes = b"", b"", [0], []
    for contours, advance in drawn:
        data, box = encode_glyph(contours)
        glyf += data
        offsets.append(len(glyf))
        metrics += struct.pack(">Hh", advance, box[0] if box else 0)
        if box:
            boxes.append((advance, *box))
    count = len(drawn)
    bold = style == "Bold"
    left = min(box[1] for box in boxes)
    right = max(box[3] for box in boxes)
    bottom = min(box[2] for box in boxes)
    top = max(box[4] for box in boxes)

    head = bytearray(tables[b"head"])
    head[8:12] = b"\0" * 4
    struct.pack_into(">H", head, 18, UNITS_PER_EM)
    struct.pack_into(">4hH", head, 36, left, bottom, right, top, int(bold))
    struct.pack_into(">h", head, 50, 1)

    hhea = bytearray(tables[b"hhea"])
    widest = max(advance for _, advance in drawn)
    least_right_bearing = min(box[0] - box[3] for box in boxes)
    struct.pack_into(
        ">hhhHhhh",
        hhea,
        4,
        *(ASCENT, DESCENT, 0, widest, left, least_right_bearing, right),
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
        struct.pack_into(">h", os2, at, round(size * scale))
    average = round(sum(advance for _, advance in drawn) / count)
    condensed = 3
    struct.pack_into(">hHH", os2, 2, average, weight, condensed)
    os2[58:62] = b"    "
    # USE_TYPO_METRICS with BOLD or REGULAR.
    selection = 0x80 | (0x20 if bold else 0x40)
    struct.pack_into(">HHH", os2, 62, selection, min(numbers), max(numbers))
    struct.pack_into(
        ">hhhHH", os2, 68, ASCENT, DESCENT, 0, WIN_ASCENT, WIN_DESCENT
    )

    post = bytearray(tables[b"post"][:32])
    struct.pack_into(">I", post, 0, 0x30000)
    underline = struct.unpack_from(">hh", post, 8)
    struct.pack_into(">hh", post, 8, *(round(value * scale) for value in underline))

    return write_font(
        b"\0\1\0\0",
        {
            b"head": bytes(head),
            b"hhea": bytes(hhea),
            b"maxp": bytes(maxp),
            b"OS/2": bytes(os2),
            b"post": bytes(post),
            b"hmtx": metrics,
            b"loca": struct.pack(f">{count + 1}I", *offsets),
            b"glyf": glyf,
            b"cmap": encode_cmap(numbers),
            b"name": encode_names(style),
        },
    )


def main(source, target):
    advances = ADVANCES.read_text(encoding="utf-8")
    characters = read_characters(advances, "COVERED")
    characters += read_characters(advances, "EXTENDED")
    for style, weight, noto_weight, x_height, table in STYLES:
        widths = read_advances(advances, table)
        widths += read_advances(advances, f"{table}_EXTENDED")
        targets = dict(zip(characters, widths, strict=True))
        # Noto Sans has 1000 units to the em; its letters are also taller.
        scale = UNITS_PER_EM / 1000 * x_height / NOTO_X_HEIGHT
        with tempfile.TemporaryDirectory() as folder:
            faces = width_instances(source, noto_weight, characters, folder)
        drawn, numbers = draw(faces, targets, scale)
        font = assemble(faces[0].tables, drawn, numbers, style, weight, scale)
        path = Path(target) / f"SartosNarrow-{style}.ttf"
        path.write_bytes(font)
        print(f"{path}: {len(numbers)} characters, {len(font)} bytes")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(*sys.argv[1:])
