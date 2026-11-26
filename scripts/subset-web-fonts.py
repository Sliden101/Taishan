#!/usr/bin/env python3
"""Subset the reader faces copied beside the web app.

Rune does not read WOFF2, so the build keeps TTF and drops glyphs the UI never draws.
Latin, Greek, Cyrillic, Vietnamese and the punctuation/symbol ranges the app uses stay. This
covers Inter's late UI faces and the Literata serif fetched after the first frame.
"""

from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path

UNICODES = ",".join(
    [
        "U+0000-024F",  # Latin, Latin-1 Supplement, Latin Extended-A/B
        "U+0300-036F",  # combining diacritics
        "U+0370-03FF",  # Greek
        "U+0400-04FF",  # Cyrillic
        "U+1E00-1EFF",  # Latin Extended Additional (Vietnamese)
        "U+2000-206F",  # general punctuation
        "U+20A0-20CF",  # currency
        "U+2100-214F",  # letterlike symbols
        "U+2190-21FF",  # arrows
        "U+2200-22FF",  # mathematical operators
        "U+25A0-25FF",  # geometric shapes
    ]
)


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit("usage: subset-web-fonts.py OUTPUT_DIR")
    if shutil.which("pyftsubset") is None:
        print("pyftsubset not found; keeping full web fonts", file=sys.stderr)
        return
    out = Path(sys.argv[1])
    for font in sorted(list(out.glob("Inter-*.ttf")) + list(out.glob("Literata*.ttf"))):
        tmp = font.with_name(font.name + ".subset")
        subprocess.run(
            [
                "pyftsubset",
                str(font),
                f"--output-file={tmp}",
                f"--unicodes={UNICODES}",
                "--layout-features=*",
                "--glyph-names",
                "--symbol-cmap",
                "--legacy-cmap",
                "--notdef-glyph",
                "--notdef-outline",
                "--recommended-glyphs",
                "--name-IDs=*",
                "--name-legacy",
                "--name-languages=*",
            ],
            check=True,
        )
        shutil.move(tmp, font)
        print(f"subset {font.name}: {font.stat().st_size:,} bytes")


if __name__ == "__main__":
    main()
