#!/usr/bin/env python3
"""The drawings of the connection types, of Permissions and of the dialogs: assets/settings/kind_*.png, permits.png and say_*.png, 192 px, black tile, white and orange.

    python tools/make_kinds.py        # needs Pillow

The orange is the one `duck::artwork` replaces with the chosen accent.
"""
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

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
    shield(t, WHITE)
    t.line([(73, 94), (90, 111), (120, 76)], 13, ORANGE)
    t.save("permits")


def curve(*pieces):
    """Cubic curves one after the other, as points."""
    out = []
    for a, b, c, d in pieces:
        for n in range(41):
            u = n / 40
            k = ((1 - u) ** 3, 3 * u * (1 - u) ** 2, 3 * u * u * (1 - u), u ** 3)
            out.append(tuple(sum(w * q[i] for w, q in zip(k, (a, b, c, d))) for i in (0, 1)))
    return out


def crest(cx=96, top=32, k=1.0):
    """The outline of a shield: a raised middle, hollow shoulders and round sides down to the tip."""
    half = curve(((0, 0), (14, 11), (31, 17), (50, 17)), ((50, 17), (53, 17), (54, 19), (54, 23)), ((54, 23), (56, 72), (40, 108), (0, 130)))
    return [(cx + x * k, top + y * k) for x, y in half] + [(cx - x * k, top + y * k) for x, y in reversed(half)]


def shield(t, c):
    t.d.polygon([(x * K, y * K) for x, y in crest()], fill=c)


def scene_shield():
    """The shield of the safe mode scene: brushed steel in greys, tinted by `pics::safe_mode`."""
    w, h = 128, 148
    size = (w * K, h * K)

    def mask(points):
        m = Image.new("L", size, 0)
        ImageDraw.Draw(m).polygon([(x * K, y * K) for x, y in points], fill=255)
        return m

    def ramp(top, low):
        return Image.linear_gradient("L").resize(size).point([round(top + (low - top) * i / 255) for i in range(256)])

    im = Image.new("L", size, 0)
    outer, inner = mask(crest(64, 8)), mask(crest(64, 19, 0.83))
    im.paste(ramp(255, 150), (0, 0), outer)
    # A dark groove, then the face: the half away from the light is darker.
    im.paste(ramp(95, 70), (0, 0), mask(crest(64, 16.5, 0.87)))
    im.paste(ramp(225, 150), (0, 0), inner)
    right = Image.new("L", size, 0)
    right.paste(inner.crop((w * K // 2, 0, w * K, h * K)), (w * K // 2, 0))
    im.paste(ramp(180, 105), (0, 0), right)
    # The light on the shoulder.
    glow = Image.new("L", size, 0)
    ImageDraw.Draw(glow).ellipse([14 * K, 10 * K, 74 * K, 62 * K], fill=120)
    glow = ImageChops.multiply(glow.filter(ImageFilter.GaussianBlur(12 * K)), inner)
    im.paste(Image.new("L", size, 255), (0, 0), glow)
    out = Image.merge("RGBA", (im, im, im, outer)).resize((w * 2, h * 2), Image.LANCZOS)
    out.save(OUT / "scene_shield.png", optimize=True)


def warn():
    """A triangle that asks for attention."""
    t = Tile()
    t.d.polygon([(x * K, y * K) for x, y in [(96, 44), (152, 142), (40, 142)]], fill=WHITE)
    t.line([(96, 46), (150, 140), (42, 140), (96, 46)], 18, WHITE)
    t.line([(96, 78), (96, 108)], 13, ORANGE)
    t.dot(96, 129, 7.5, ORANGE)
    t.save("say_warn")


def guard():
    """The shield, back in place in front of an agent."""
    t = Tile()
    shield(t, WHITE)
    t.box(70, 74, 122, 116, 12, INK)
    t.dot(85, 95, 6.5, ORANGE)
    t.dot(107, 95, 6.5, ORANGE)
    t.line([(96, 72), (96, 62)], 7, INK)
    t.dot(96, 60, 5.5, INK)
    t.save("say_guard")


def private():
    """An eye crossed out."""
    t = Tile()
    # A lens: one arc above, the same below.
    lens = [(30 + n * 132 / 40, 96 - k * 44 * (1 - (n / 20 - 1) ** 2)) for k in (1, -1) for n in (range(41) if k > 0 else range(40, -1, -1))]
    t.d.polygon([(x * K, y * K) for x, y in lens], fill=WHITE)
    t.line(lens, 6, WHITE)
    t.dot(96, 96, 25, INK)
    t.dot(96, 96, 11, WHITE)
    t.line([(48, 148), (144, 44)], 26, INK)
    t.line([(48, 148), (144, 44)], 12, ORANGE)
    t.save("say_private")


def tray(t):
    t.line([(44, 112), (44, 148), (148, 148), (148, 112)], 15, WHITE)


def bring():
    """Something that comes in."""
    t = Tile()
    tray(t)
    t.line([(96, 42), (96, 114)], 15, ORANGE)
    t.line([(68, 88), (96, 116), (124, 88)], 15, ORANGE)
    t.save("say_import")


def send_out():
    """Something that goes out."""
    t = Tile()
    tray(t)
    t.line([(96, 46), (96, 116)], 15, ORANGE)
    t.line([(68, 72), (96, 44), (124, 72)], 15, ORANGE)
    t.save("say_export")


def done():
    """All right."""
    t = Tile()
    t.dot(96, 96, 58, WHITE)
    t.line([(70, 98), (89, 117), (124, 78)], 15, ORANGE)
    t.save("say_done")


def trash():
    t = Tile()
    t.box(78, 36, 114, 56, 8, WHITE)
    t.box(87, 45, 105, 60, 3, INK)
    t.box(40, 52, 152, 67, 7, WHITE)
    t.d.polygon([(x * K, y * K) for x, y in [(52, 76), (140, 76), (132, 156), (60, 156)]], fill=WHITE)
    t.line([(82, 92), (84, 138)], 9, ORANGE)
    t.line([(110, 92), (108, 138)], 9, ORANGE)
    t.save("say_delete")


def paste():
    """A clipboard with several lines."""
    t = Tile()
    t.box(48, 46, 144, 160, 14, WHITE)
    t.box(72, 32, 120, 60, 9, INK)
    t.box(78, 36, 114, 56, 7, WHITE)
    for y, w, c in [(80, 62, INK), (102, 62, INK), (124, 38, ORANGE)]:
        t.box(65, y, 65 + w, y + 10, 4, c)
    t.save("say_paste")


def agent():
    """The head of a robot."""
    t = Tile()
    t.line([(96, 66), (96, 44)], 10, WHITE)
    t.dot(96, 40, 10, ORANGE)
    t.box(44, 66, 148, 146, 22, WHITE)
    t.box(28, 90, 38, 122, 5, WHITE)
    t.box(154, 90, 164, 122, 5, WHITE)
    t.dot(76, 100, 10, INK)
    t.dot(116, 100, 10, INK)
    t.box(76, 122, 116, 131, 4, ORANGE)
    t.save("say_agent")


def key():
    t = Tile()
    t.dot(70, 96, 36, WHITE)
    t.dot(70, 96, 15, INK)
    t.box(100, 88, 164, 104, 4, WHITE)
    t.box(128, 96, 140, 124, 3, ORANGE)
    t.box(150, 96, 162, 118, 3, ORANGE)
    t.save("say_key")


def many():
    """One command, several machines."""
    t = Tile()
    t.line([(60, 96), (112, 96)], 9, ORANGE)
    t.line([(88, 52), (88, 140)], 9, ORANGE)
    for y in (52, 140):
        t.line([(88, y), (112, y)], 9, ORANGE)
    t.box(28, 74, 72, 118, 10, WHITE)
    t.line([(42, 87), (51, 96), (42, 105)], 7, INK)
    for y in (52, 96, 140):
        t.box(112, y - 16, 164, y + 16, 8, WHITE)
        t.dot(151, y, 5, INK)
    t.save("say_many")


def close():
    """A window that closes."""
    t = Tile()
    t.box(34, 42, 158, 150, 14, WHITE)
    t.box(44, 68, 148, 140, 6, INK)
    for x in (52, 66, 80):
        t.dot(x, 55, 4.5, INK)
    t.line([(80, 88), (112, 120)], 12, ORANGE)
    t.line([(112, 88), (80, 120)], 12, ORANGE)
    t.save("say_close")


for draw in (ssh, telnet, serial, tcp, local, permits, warn, guard, private, bring, send_out, done, trash, paste, agent, key, many, close, scene_shield):
    draw()
