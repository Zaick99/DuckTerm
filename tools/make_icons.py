#!/usr/bin/env python3
"""Every icon of DuckTerm from assets/duck.svg: a duck whose beak is the prompt. Needs Pillow and CairoSVG.

    python tools/make_icons.py          # run from the repository root

Writes assets/duck.png (512), duck-light.png (light tile, for the dark theme), duck.ico (Windows), duck.icns (macOS), linux/ (hicolor sizes)
and the Android launcher icons (legacy and adaptive).
"""
import io
import re
from pathlib import Path

import cairosvg
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent


# On a dark window the tile turns light and the prompt dark, to stand out; the duck stays.
LIGHT = {"#1B2030": "#FFFFFF", "#07090E": "#DCE5F3", 'stroke="#fff" stroke-opacity=".1"': 'stroke="#0B1120" stroke-opacity=".14"', "#F4F7FF": "#0B1120"}


def draw(tile=True, light=False):
    svg = (ROOT / "assets/duck.svg").read_text()
    for a, b in LIGHT.items() if light else ():
        assert a in svg, a
        svg = svg.replace(a, b)
    if not tile:
        svg = re.sub(r'<g id="back">.*?</g>', "", svg, flags=re.S)
    return Image.open(io.BytesIO(cairosvg.svg2png(svg.encode(), output_width=2048))).convert("RGBA")


def padded(art, size, scale, bg=(0, 0, 0, 0)):
    out = Image.new("RGBA", (size, size), bg)
    n = round(size * scale)
    out.alpha_composite(art.resize((n, n), Image.LANCZOS), ((size - n) // 2,) * 2)
    return out


def main():
    a = ROOT / "assets"
    art, mark = draw(), draw(tile=False)
    art.resize((512, 512), Image.LANCZOS).save(a / "duck.png", optimize=True)
    draw(light=True).resize((512, 512), Image.LANCZOS).save(a / "duck-light.png", optimize=True)
    art.resize((1024, 1024), Image.LANCZOS).save(a / "duck.icns")
    art.resize((256, 256), Image.LANCZOS).save(a / "duck.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
    (a / "linux").mkdir(exist_ok=True)
    for n in (48, 128, 256):
        art.resize((n, n), Image.LANCZOS).save(a / "linux" / f"{n}.png", optimize=True)
    res = ROOT / "android/app/src/main/res"
    for name, k in {"mdpi": 1, "hdpi": 1.5, "xhdpi": 2, "xxhdpi": 3, "xxxhdpi": 4}.items():
        d = res / f"mipmap-{name}"
        d.mkdir(parents=True, exist_ok=True)
        art.resize((int(48 * k),) * 2, Image.LANCZOS).save(d / "ic_launcher.png", optimize=True)
        # adaptive foreground: 108 dp, of which only the central 66 are always visible
        padded(mark, int(108 * k), 0.68).save(d / "ic_launcher_foreground.png", optimize=True)


if __name__ == "__main__":
    main()
