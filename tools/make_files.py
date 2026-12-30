#!/usr/bin/env python3
"""The drawings of files and folders: assets/files/*.png, 160 px, transparent ground.

    python tools/make_files.py        # needs Pillow

Drawn here from scratch: they follow the look of a desktop file manager, not the files of one.
"""
from math import cos, pi, sin
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFont

OUT = Path(__file__).resolve().parent.parent / "assets" / "files"
SIZE, K = 160, 4
LINE, INK = (176, 180, 188, 255), (74, 80, 92, 255)
BLUE, GREEN, RED, VIOLET, AMBER = (52, 120, 212, 255), (40, 150, 82, 255), (216, 58, 52, 255), (142, 84, 205, 255), (226, 120, 32, 255)


def new():
    return Image.new("RGBA", (SIZE * K, SIZE * K), (0, 0, 0, 0))


def at(points):
    return [(x * K, y * K) for x, y in points]


class Pic:
    def __init__(self):
        self.im = new()
        self.d = ImageDraw.Draw(self.im)

    def box(self, x0, y0, x1, y1, r, c):
        self.d.rounded_rectangle([x0 * K, y0 * K, x1 * K - 1, y1 * K - 1], r * K, fill=c)

    def dot(self, x, y, r, c):
        self.d.ellipse([(x - r) * K, (y - r) * K, (x + r) * K, (y + r) * K], fill=c)

    def line(self, points, w, c):
        self.d.line(at(points), fill=c, width=int(w * K), joint="curve")
        for x, y in points:
            self.dot(x, y, w / 2, c)

    def fill(self, shape, top, bottom, y0, y1):
        """A vertical gradient inside `shape`, a function that draws on a mask."""
        mask = Image.new("L", self.im.size, 0)
        shape(ImageDraw.Draw(mask))
        ramp = Image.new("RGBA", (1, SIZE * K))
        for y in range(SIZE * K):
            k = min(max((y / K - y0) / (y1 - y0), 0), 1)
            ramp.putpixel((0, y), tuple(round(a + (b - a) * k) for a, b in zip(top, bottom)) + (255,))
        layer = ramp.resize(self.im.size)
        layer.putalpha(mask)
        self.im = Image.alpha_composite(self.im, layer)
        self.d = ImageDraw.Draw(self.im)

    def text(self, x, y, s, size, c):
        self.d.text((x * K, y * K), s, font=ImageFont.load_default(size * K), fill=c, anchor="mm", stroke_width=K, stroke_fill=c)

    def save(self, name):
        OUT.mkdir(parents=True, exist_ok=True)
        self.im.resize((SIZE, SIZE), Image.LANCZOS).save(OUT / f"{name}.png", optimize=True)


def folder(p):
    def back(d):
        d.rounded_rectangle([8 * K, 24 * K, 70 * K, 70 * K], 9 * K, fill=255)
        d.polygon(at([(58, 24), (64, 25), (82, 41), (58, 60)]), fill=255)
        d.rounded_rectangle([8 * K, 40 * K, 152 * K, 130 * K], 9 * K, fill=255)

    def front(d):
        d.rounded_rectangle([8 * K, 50 * K, 152 * K - 1, 138 * K], 9 * K, fill=255)

    p.fill(back, (243, 190, 70), (232, 172, 50), 24, 70)
    p.box(14, 44, 146, 70, 5, (255, 250, 232, 255))
    p.fill(front, (255, 233, 158), (247, 204, 88), 50, 138)
    p.box(15, 50, 145, 52, 1, (255, 244, 200, 255))


def sheet(p):
    fold = 30

    def page(d):
        d.rounded_rectangle([28 * K, 10 * K, 132 * K, 150 * K], 6 * K, fill=255)
        d.polygon(at([(132 - fold, 9), (133, 9), (133, 10 + fold)]), fill=0)

    def rim(d):
        page(d)

    p.fill(rim, (196, 200, 206), (172, 176, 184), 10, 150)
    inner = Pic()

    def smaller(d):
        d.rounded_rectangle([29.5 * K, 11.5 * K, 130.5 * K, 148.5 * K], 5 * K, fill=255)
        d.polygon(at([(130.8 - fold, 9), (133, 9), (133, 11.8 + fold)]), fill=0)

    inner.fill(smaller, (255, 255, 255), (236, 238, 242), 10, 150)
    p.im = Image.alpha_composite(p.im, inner.im)
    p.d = ImageDraw.Draw(p.im)
    p.d.polygon(at([(132 - fold, 10), (132 - fold, 10 + fold), (132, 10 + fold)]), fill=(206, 210, 217, 255))


def rows(p, y0=58, y1=136, step=11, right=118):
    y = y0
    while y < y1:
        p.box(42, y, right, y + 4, 1, LINE)
        y += step


def badge(p, s, c, size=26):
    p.box(76, 84, 144, 140, 10, c)
    p.text(110, 112, s, size, (255, 255, 255, 255))


def gear(p, x, y, r, c, hole):
    for i in range(8):
        a = i * pi / 4
        p.line([(x + cos(a) * r * 0.7, y + sin(a) * r * 0.7), (x + cos(a) * r, y + sin(a) * r)], r * 0.36, c)
    p.dot(x, y, r * 0.78, c)
    p.dot(x, y, r * 0.34, hole)


def draw(name, *steps):
    p = Pic()
    for s in steps:
        s(p)
    p.save(name)


def code(p):
    p.line([(66, 76), (48, 95), (66, 114)], 9, BLUE)
    p.line([(94, 76), (112, 95), (94, 114)], 9, BLUE)
    p.line([(86, 68), (74, 122)], 7, INK)


def picture(p):
    p.box(10, 26, 150, 134, 10, (238, 240, 244, 255))
    p.fill(lambda d: d.rounded_rectangle([17 * K, 33 * K, 143 * K, 127 * K], 5 * K, fill=255), (112, 186, 246), (206, 232, 252), 33, 127)
    p.dot(112, 58, 12, (255, 214, 82, 255))
    hills = Pic()
    hills.d.polygon(at([(10, 134), (58, 66), (106, 134)]), fill=(62, 148, 92, 255))
    hills.d.polygon(at([(66, 134), (108, 84), (156, 134)]), fill=(44, 118, 74, 255))
    clip = Image.new("L", p.im.size, 0)
    ImageDraw.Draw(clip).rounded_rectangle([17 * K, 33 * K, 143 * K, 127 * K], 5 * K, fill=255)
    hills.im.putalpha(ImageChops.multiply(hills.im.getchannel("A"), clip))
    p.im = Image.alpha_composite(p.im, hills.im)
    p.d = ImageDraw.Draw(p.im)


def zipper(p):
    for i, y in enumerate(range(50, 104, 9)):
        x = 74 if i % 2 else 80
        p.box(x, y, x + 8, y + 7, 1, (120, 92, 30, 255))
    p.box(72, 104, 90, 126, 5, (120, 92, 30, 255))
    p.box(77, 111, 85, 121, 2, (252, 218, 120, 255))


def note(p):
    p.line([(68, 118), (68, 70), (104, 62), (104, 110)], 7, VIOLET)
    p.line([(68, 78), (104, 70)], 9, VIOLET)
    p.dot(60, 119, 11, VIOLET)
    p.dot(96, 111, 11, VIOLET)


def film(p):
    p.box(8, 32, 152, 128, 10, (52, 56, 66, 255))
    for x in range(17, 146, 18):
        p.box(x, 38, x + 9, 46, 2, (206, 210, 217, 255))
        p.box(x, 114, x + 9, 122, 2, (206, 210, 217, 255))
    p.box(8, 52, 152, 108, 0, (86, 128, 196, 255))
    p.d.polygon(at([(68, 62), (68, 98), (100, 80)]), fill=(255, 255, 255, 255))


def disc(p):
    p.fill(lambda d: d.ellipse(at([(46, 62), (114, 130)])[0] + at([(46, 62), (114, 130)])[1], fill=255), (226, 229, 235), (164, 170, 182), 62, 130)
    p.dot(80, 96, 13, (246, 247, 250, 255))
    p.dot(80, 96, 6, (150, 156, 168, 255))


def window(p):
    p.box(8, 28, 152, 132, 10, (206, 210, 217, 255))
    p.box(8, 28, 152, 60, 10, INK)
    p.box(8, 48, 152, 124, 0, (246, 247, 250, 255))
    p.box(8, 110, 152, 132, 10, (246, 247, 250, 255))
    p.box(8, 38, 152, 48, 0, INK)
    for x in (112, 125, 138):
        p.dot(x, 38, 3.5, (206, 210, 217, 255))


def table(p):
    for y in range(58, 134, 14):
        p.box(42, y, 72, y + 8, 1, (168, 214, 184, 255))
    badge(p, "X", GREEN, 34)


draw("folder", folder)
draw("archive", folder, zipper)
draw("file", sheet)
draw("text", sheet, rows)
draw("code", sheet, code)
draw("conf", sheet, lambda p: gear(p, 80, 92, 30, INK, (246, 247, 250, 255)))
draw("image", picture)
draw("audio", sheet, note)
draw("video", film)
draw("disc", sheet, disc)
draw("pdf", sheet, lambda p: rows(p, right=100), lambda p: badge(p, "PDF", RED))
draw("doc", sheet, lambda p: rows(p, right=100), lambda p: badge(p, "W", BLUE, 34))
draw("slides", sheet, lambda p: rows(p, right=100), lambda p: badge(p, "P", AMBER, 34))
draw("table", sheet, table)
draw("script", window, lambda p: p.line([(30, 70), (50, 86), (30, 102)], 9, GREEN), lambda p: p.line([(62, 104), (92, 104)], 8, INK))
draw("app", window, lambda p: gear(p, 66, 82, 21, (128, 134, 146, 255), (246, 247, 250, 255)), lambda p: gear(p, 100, 102, 15, INK, (246, 247, 250, 255)))
