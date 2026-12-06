#!/usr/bin/env python3
"""Regenerate Anchan's icon font: a static subset of Material Symbols Rounded.

A dev tool, not a build step. It downloads the variable font from google/material-design-icons
(Apache-2.0) at a pinned commit, pins the axes to the look Anchan uses (weight 400, fill 0,
grade 0, optical size 20), keeps only the glyphs named in crates/ui-kit/assets/icons/icons.txt
and writes crates/ui-kit/assets/icons/MaterialSymbolsRounded-Subset.ttf. It prints each name
with its code point, for the `Icon` enum in crates/ui-kit/src/widgets/button.rs.

Run it with uv, which fetches fontTools for this run only:

    uv run --with fonttools python scripts/icon-subset.py

Pass --source DIR to use a folder that already holds the font and its .codepoints file.
"""

import argparse
import io
import pathlib
import sys
import urllib.parse
import urllib.request

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

COMMIT = "10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7"
STEM = "MaterialSymbolsRounded[FILL,GRAD,opsz,wght]"
BASE = f"https://raw.githubusercontent.com/google/material-design-icons/{COMMIT}/variablefont/"
AXES = {"FILL": 0, "GRAD": 0, "opsz": 20, "wght": 400}

ROOT = pathlib.Path(__file__).resolve().parent.parent
ICONS = ROOT / "crates/ui-kit/assets/icons"
NAMES = ICONS / "icons.txt"
OUT = ICONS / "MaterialSymbolsRounded-Subset.ttf"


def fetch(source, name):
    if source:
        return (pathlib.Path(source) / name).read_bytes()
    url = BASE + urllib.parse.quote(name)
    with urllib.request.urlopen(url) as response:
        return response.read()


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--source", help="folder with the variable font and .codepoints file")
    args = parser.parse_args()

    names = [
        line.strip()
        for line in NAMES.read_text().splitlines()
        if line.strip() and not line.startswith("#")
    ]
    codepoints = {}
    for line in fetch(args.source, STEM + ".codepoints").decode().splitlines():
        name, _, hexcode = line.partition(" ")
        codepoints.setdefault(name, int(hexcode, 16))
    missing = [n for n in names if n not in codepoints]
    if missing:
        sys.exit(f"not in Material Symbols Rounded: {', '.join(missing)}")

    font = TTFont(io.BytesIO(fetch(args.source, STEM + ".ttf")))
    font = instancer.instantiateVariableFont(font, AXES)
    options = subset.Options()
    options.layout_features = []  # code points only, no ligatures
    options.name_IDs = ["*"]  # keep the copyright and license names
    options.notdef_outline = True
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=[codepoints[n] for n in names])
    subsetter.subset(font)
    font.save(OUT)

    for name in names:
        print(f"{name:28} U+{codepoints[name]:04X}")
    print(f"wrote {OUT.relative_to(ROOT)} ({OUT.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
