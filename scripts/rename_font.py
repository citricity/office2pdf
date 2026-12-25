#!/usr/bin/env python3
"""Write a static TrueType face under another family name.

Usage: rename_font.py IN OUT FAMILY

Everything else is kept, so its outlines and widths do not change. Used for the
bundled Wine Tahoma: under its own name, "Tahoma", it would take the place of a
real Tahoma that the host has. See crates/office2pdf/fonts/README.md.
"""

import struct
import sys

FAMILY, STYLE, UNIQUE_ID, FULL_NAME, POSTSCRIPT = 1, 2, 3, 4, 6
# Typographic and WWS names, which would keep the old family beside the new one.
OTHER_FAMILY_NAMES = (16, 17, 21, 22, 25)
MAC_ENGLISH, WINDOWS_ENGLISH = (1, 0), (3, 0x409)


def read_tables(data):
    count = struct.unpack(">H", data[4:6])[0]
    tables = {}
    for index in range(count):
        tag, _, offset, length = struct.unpack_from(">4sIII", data, 12 + 16 * index)
        tables[tag] = data[offset : offset + length]
    return tables


def renamed(table, family, bold):
    style = "Bold" if bold else "Regular"
    new = {
        FAMILY: family,
        STYLE: style,
        FULL_NAME: f"{family} Bold" if bold else family,
        POSTSCRIPT: f"{family.replace(' ', '')}-{style}",
    }
    _, count, strings = struct.unpack_from(">HHH", table)
    records = []
    for index in range(count):
        platform, encoding, language, name, length, offset = struct.unpack_from(
            ">6H", table, 6 + 12 * index
        )
        value = table[strings + offset : strings + offset + length]
        if name == UNIQUE_ID or name in OTHER_FAMILY_NAMES:
            continue
        if name in new:
            if (platform, language) not in (MAC_ENGLISH, WINDOWS_ENGLISH):
                continue
            value = new[name].encode("mac_roman" if platform == 1 else "utf-16-be")
        records.append((platform, encoding, language, name, value))
    header = struct.pack(">HHH", 0, len(records), 6 + 12 * len(records))
    data = b""
    for *key, value in sorted(records):
        header += struct.pack(">6H", *key, len(value), len(data))
        data += value
    return header + data


def read_as_unicode(table):
    """The character map with the codes of a symbol font for Unicode too.

    Windows' own symbol fonts state both; some readers ask for the second.
    """
    version, count = struct.unpack_from(">HH", table)
    records = [struct.unpack_from(">HHI", table, 4 + 8 * i) for i in range(count)]
    symbols = [offset for *key, offset in records if key == [3, 0]]
    if not symbols or any(platform == 0 for platform, *_ in records):
        return table
    records = sorted([*records, (0, 3, symbols[0])])
    header = struct.pack(">HH", version, len(records))
    for platform, encoding, offset in records:
        header += struct.pack(">HHI", platform, encoding, offset + 8)
    return header + table[4 + 8 * count :]


def checksum(data):
    padded = data + b"\0" * (-len(data) % 4)
    return sum(struct.unpack(f">{len(padded) // 4}I", padded)) & 0xFFFFFFFF


def write_font(version, tables):
    count = len(tables)
    selector = count.bit_length() - 1
    search_range = 16 << selector
    directory = version + struct.pack(
        ">4H", count, search_range, selector, 16 * count - search_range
    )
    offset = 12 + 16 * count
    body = b""
    for tag, table in sorted(tables.items()):
        if tag == b"head":
            adjustment = offset + len(body) + 8
        directory += tag + struct.pack(
            ">III", checksum(table), offset + len(body), len(table)
        )
        body += table + b"\0" * (-len(table) % 4)
    font = bytearray(directory + body)
    whole = (0xB1B0AFBA - checksum(bytes(font))) & 0xFFFFFFFF
    struct.pack_into(">I", font, adjustment, whole)
    return font


def main(source, target, family):
    with open(source, "rb") as file:
        data = file.read()
    tables = read_tables(data)
    # A signature covers the old names.
    tables.pop(b"DSIG", None)
    head = bytearray(tables[b"head"])
    bold = bool(struct.unpack_from(">H", head, 44)[0] & 1)
    head[8:12] = b"\0" * 4
    tables[b"head"] = bytes(head)
    tables[b"name"] = renamed(tables[b"name"], family, bold)
    tables[b"cmap"] = read_as_unicode(tables[b"cmap"])
    with open(target, "wb") as file:
        file.write(write_font(data[:4], tables))


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
