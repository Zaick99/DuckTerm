#!/usr/bin/env python3
"""The drawings of the connection types and of Permissions: assets/settings/kind_*.png and permits.png, 192 px, black tile, white and orange.

    python tools/make_kinds.py        # needs Pillow

The orange is the one `duck::artwork` replaces with the chosen accent.
"""
from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent.parent / "assets" / "settings"
SIZE, K = 192, 4
INK, WHITE, ORANGE = (17, 17, 17, 255), (255, 255, 255, 255), (255, 122, 26, 255)


class Tile:
    def __init__(self):
        self.im = Image.new("RGBA", (SIZE * K, SIZE * K), (0, 0, 0, 0))
        self.d = ImageDraw.Draw(self.im)
        self.box(4, 4, 188, 188, 44, INK)

    def box(self, x0, y0, x1, y1, r, c):
        self.d.rounded_rectangle([x0 * K, y0 * K, x1 * K - 1, y1 * K - 1], r * K, fill=c)

    def dot(self, x, y, r, c):
        self.d.ellipse([(x - r) * K, (y - r) * K, (x + r) * K, (y + r) * K], fill=c)

    def line(self, points, w, c):
        self.d.line([(x * K, y * K) for x, y in points], fill=c, width=w * K, joint="curve")
        for x, y in points:
            self.dot(x, y, w / 2, c)

    def save(self, name):
        self.im.resize((SIZE, SIZE), Image.LANCZOS).save(OUT / f"{name}.png", optimize=True)


def ssh():
    """A padlock with a prompt on it."""
    t = Tile()
    t.d.arc([64 * K, 34 * K, 128 * K, 98 * K], 180, 360, fill=WHITE, width=13 * K)
    t.box(64, 64, 77, 92, 0, WHITE)
    t.box(115, 64, 128, 92, 0, WHITE)
    t.box(44, 84, 148, 156, 14, WHITE)
    t.line([(66, 106), (80, 120), (66, 134)], 10, INK)
    t.box(90, 128, 126, 139, 4, ORANGE)
    t.save("kind_ssh")


def telnet():
    """An old monitor, with its cursor."""
    t = Tile()
    t.box(34, 42, 158, 130, 14, WHITE)
    t.box(46, 54, 146, 118, 6, INK)
    t.box(58, 66, 104, 75, 3, WHITE)
    t.box(58, 84, 88, 93, 3, WHITE)
    t.box(96, 82, 110, 106, 3, ORANGE)
    t.box(84, 130, 108, 144, 0, WHITE)
    t.box(62, 142, 130, 154, 6, WHITE)
    t.save("kind_telnet")


def serial():
    """A nine-pin connector."""
    t = Tile()
    t.d.polygon([(x * K, y * K) for x, y in [(36, 66), (156, 66), (142, 128), (50, 128)]], fill=WHITE)
    t.line([(36, 66), (156, 66), (142, 128), (50, 128), (36, 66)], 14, WHITE)
    for n in range(5):
        t.dot(56 + 20 * n, 84, 6.5, ORANGE if n == 2 else INK)
    for n in range(4):
        t.dot(66 + 20 * n, 110, 6.5, INK)
    t.save("kind_serial")


def tcp():
    """Two ends and what goes between them."""
    t = Tile()
    t.box(30, 62, 78, 130, 12, WHITE)
    t.box(114, 62, 162, 130, 12, WHITE)
    for x in (44, 128):
        t.box(x, 78, x + 20, 86, 3, INK)
        t.box(x, 96, x + 20, 104, 3, INK)
    for x in (86, 96, 106):
        t.dot(x, 96, 4, ORANGE)
    t.line([(54, 46), (54, 38), (138, 38), (138, 46)], 9, ORANGE)
    t.line([(54, 146), (54, 154), (138, 154), (138, 146)], 9, WHITE)
    t.save("kind_tcp")


def local():
    """This computer, with a prompt."""
    t = Tile()
    t.box(44, 46, 148, 122, 12, WHITE)
    t.box(54, 56, 138, 112, 5, INK)
    t.line([(68, 72), (80, 84), (68, 96)], 9, WHITE)
    t.box(90, 91, 118, 101, 3, ORANGE)
    t.box(28, 130, 164, 146, 8, WHITE)
    t.save("kind_local")


def permits():
    """A shield with a tick."""
    t = Tile()
    t.d.polygon([(x * K, y * K) for x, y in [(96, 34), (146, 52), (146, 98), (134, 126), (96, 158), (58, 126), (46, 98), (46, 52)]], fill=WHITE)
    t.line([(96, 38), (142, 54), (142, 98), (130, 124), (96, 154), (62, 124), (50, 98), (50, 54), (96, 38)], 10, WHITE)
    t.line([(74, 96), (90, 112), (120, 78)], 13, ORANGE)
    t.save("permits")


for draw in (ssh, telnet, serial, tcp, local, permits):
    draw()
