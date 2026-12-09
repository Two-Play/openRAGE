#!/usr/bin/env python3
"""Packs the asset explorer's preview pictures for shipping.

`openrage-gui --thumbs <folder>` renders them losslessly (WebP). This script
writes them again as lossy WebP (about a fifth of the size, no visible
difference at 256 × 192) into crates/openrage-gui/thumbs, which the build
embeds into the program.

    openrage-gui --thumbs /tmp/thumbs
    python3 dev/pack-thumbs.py /tmp/thumbs

Needs Pillow with WebP support.
"""

import argparse
import pathlib
import sys

from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
DEST = ROOT / "crates" / "openrage-gui" / "thumbs"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("source", type=pathlib.Path, help="folder written by openrage-gui --thumbs")
    parser.add_argument("--quality", type=int, default=85)
    args = parser.parse_args()
    pictures = sorted(args.source.rglob("*.webp"))
    if not pictures:
        print(f"no .webp pictures below {args.source}", file=sys.stderr)
        return 1
    total = 0
    for picture in pictures:
        target = DEST / picture.relative_to(args.source)
        target.parent.mkdir(parents=True, exist_ok=True)
        with Image.open(picture) as image:
            image.save(target, "WEBP", quality=args.quality, method=6, alpha_quality=90)
        total += target.stat().st_size
    print(f"{len(pictures)} pictures, {total / 1e6:.1f} MB in {DEST}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
