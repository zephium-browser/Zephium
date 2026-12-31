#!/usr/bin/env python3
"""Make `places.zz`, the offline list of towns the crate finds coordinates in.

    python3 places.py cities15000.txt /usr/share/zoneinfo/iso3166.tab places.zz

`cities15000.txt` is unpacked from
https://download.geonames.org/export/dump/cities15000.zip (GeoNames, CC BY 4.0).
`iso3166.tab` comes with the time zone database and is in the public domain.

The output is zlib-compressed text. The first line holds the time zones, the
second the countries as `CC:Name`, then one town a line, the most populous
first, so the first match is the largest one:

    name, other spellings (|), country, region code, lat, lon, zone index

Spellings are stored folded (lower case, no accents), as the crate folds what
is asked. Other spellings in Latin and Ukrainian letters are kept for towns of
50,000 people and more, and for every town in Ukraine; the source does not say
which language a spelling is in. It also holds odd ones, so a spelling that is
another town's own name is dropped unless this town is ten times its size:
"Porto" is Porto, not Bordeaux.
"""

import sys
import unicodedata
import zlib

SPECIAL = str.maketrans({"ł": "l", "ø": "o", "đ": "d", "ß": "ss", "æ": "ae",
                         "œ": "oe", "ı": "i", "’": "'", "ʻ": "'", "ʼ": "'", "-": " "})
LATIN = set("abcdefghijklmnopqrstuvwxyz' .")
UKRAINIAN = set("абвгґдеєжзиіїйклмнопрстуфхцчшщьюя'’ʼ -.")


def fold(text):
    text = unicodedata.normalize("NFD", text.lower().translate(SPECIAL))
    return "".join(c for c in text if not unicodedata.combining(c))


def spelling(text):
    """The folded spelling, or None for codes and for other scripts."""
    if len(text) < 2 or (len(text) <= 4 and text.isupper()):
        return None
    folded = fold(text)
    if all(c in LATIN for c in folded) or all(c in UKRAINIAN for c in text.lower()):
        return folded
    return None


def main(cities, countries, output):
    with open(cities, encoding="utf-8") as file:
        rows = [line.rstrip("\n").split("\t") for line in file]
    rows.sort(key=lambda r: (-int(r[14] or 0), int(r[0])))
    zones = sorted({r[17] for r in rows})
    with open(countries, encoding="utf-8") as file:
        names = [line.rstrip("\n").split("\t")[:2] for line in file if line[0] != "#"]
    lines = ["\t".join(zones), "\t".join(f"{code}:{name}" for code, name in names)]
    # The size of the largest town that has each name as its own.
    own = {}
    for r in rows:
        for text in (r[1], r[2]):
            own[fold(text)] = max(own.get(fold(text), 0), int(r[14] or 0))
    for r in rows:
        name, country = r[1], r[8]
        others = r[3].split(",") if int(r[14] or 0) >= 50_000 or country == "UA" else []
        # An ASCII name is compared as it stands, so it needs no spelling.
        seen = {fold(name)} if name.isascii() else set()
        spellings = []
        for text in [name, r[2], *others]:
            folded = fold(text) if text in (name, r[2]) else spelling(text)
            taken = text not in (name, r[2]) and own.get(folded, -1) * 10 >= int(r[14] or 0)
            if folded and folded not in seen and not taken:
                seen.add(folded)
                spellings.append(folded)
        lines.append("\t".join([name, "|".join(spellings), country, r[10],
                                f"{float(r[4]):.2f}", f"{float(r[5]):.2f}",
                                str(zones.index(r[17]))]))
    packed = zlib.compress("\n".join(lines).encode(), 9)
    with open(output, "wb") as file:
        file.write(packed)
    print(f"{len(rows)} towns, {len(packed)} bytes", file=sys.stderr)


if __name__ == "__main__":
    main(*sys.argv[1:4])
