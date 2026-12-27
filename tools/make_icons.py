#!/usr/bin/env python3
"""Every icon of DuckTerm from assets/duck.svg: a duck whose beak is the prompt. Needs Pillow and CairoSVG.

    python tools/make_icons.py          # run from the repository root

Writes assets/duck.png (512), duck-black.png and duck-white.png (the duck alone, for the bar), duck.ico (Windows), duck.icns (macOS), linux/ (hicolor sizes)
and the Android launcher icons (legacy and adaptive).
"""
import io
import re
from pathlib import Path

import cairosvg
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent


def draw(tile=True, black=False, round=88):
    svg = (ROOT / "assets/duck.svg").read_text().replace('rx="88"', f'rx="{round}"')
    if black:
        assert svg.count('"#FFF"') == 2
        svg = svg.replace('"#FFF"', '"#000"')
    if not tile:
        svg = re.sub(r'<g id="back">.*?</g>', "", svg, flags=re.S)
    return Image.open(io.BytesIO(cairosvg.svg2png(svg.encode(), output_width=2048))).convert("RGBA")


def bare(black):
    """The duck alone, as large as it can be, for the bar of the window: the opposite colour of the theme."""
    art = draw(tile=False, black=black)
    art = art.crop(art.getbbox())
    n = max(art.size)
    out = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    out.alpha_composite(art, ((n - art.width) // 2, (n - art.height) // 2))
    return out.resize((192, 192), Image.LANCZOS)


def padded(art, size, scale, bg=(0, 0, 0, 0)):
    out = Image.new("RGBA", (size, size), bg)
    n = round(size * scale)
    out.alpha_composite(art.resize((n, n), Image.LANCZOS), ((size - n) // 2,) * 2)
    return out


def main():
    a = ROOT / "assets"
    art, mark = draw(), draw(tile=False)
    art.resize((512, 512), Image.LANCZOS).save(a / "duck.png", optimize=True)
    bare(True).save(a / "duck-black.png", optimize=True)
    bare(False).save(a / "duck-white.png", optimize=True)
    # the Dock wants a tile of 824 in 1024, radius 185: ours is 480 of 512
    padded(draw(round=108), 1024, 824 / 1024 * 512 / 480).save(a / "duck.icns")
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
