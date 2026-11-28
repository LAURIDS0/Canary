#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
Canary - en lille animeret ASCII-fortælling i terminalen.

En tom mark i morgengryet. Kornet spirer og gror, mens solen står op.
Derefter modner kornet fra grønt til gyldent, og solen når sit højeste
punkt. Så flyver kanariefuglen op fra marken, en stor CANARY-tekst falder
ind over kornet, og fuglen lander på den. Tryk ENTER, så flyver fuglen op
mod øverste venstre hjørne og bliver mindre og mindre, indtil den er væk.

Brug:
    python canary.py            åbner et nyt terminalvindue med titlen "Canary"
    python canary.py --here     kører i det terminalvindue, du allerede står i
    python canary.py --ascii    tegner fuglen med ASCII-tegn i stedet for farveblokke
    python canary.py --256      bruger 256 farver (hvis terminalen ikke kan truecolor)

Taster:  ENTER = send fuglen afsted   |   q / Esc / Ctrl+C = afslut

Kun Pythons standardbibliotek bruges (Python 3.8+). Virker på Windows,
macOS og Linux i en terminal med Unicode og farver.
"""

import argparse
import math
import os
import random
import shlex
import shutil
import subprocess
import sys
import time
from bisect import bisect_left

TITLE = "Canary"
IS_WIN = os.name == "nt"
FPS = 30
MIN_W, MIN_H = 60, 22
WANT_W, WANT_H = 120, 40          # ønsket vinduesstørrelse ved nyt vindue

# ---------------------------------------------------------------- tidslinje --
T_SUNRISE = 1.0                   # solen begynder at stå op
T_GROW0, T_GROW1 = 1.5, 7.6       # kornet spirer og gror
T_RIPE0, T_RIPE1 = 7.8, 11.8      # kornet modner, solen stiger til tops
T_RUSTLE = 12.0                   # det begynder at rasle i kornet
T_BIRD = 12.8                     # fuglen letter fra marken
FLIGHT = 6.8                      # flyvetur indtil landing på teksten
T_TEXT = T_BIRD + 3.5             # teksten CANARY falder ind
T_LAND = T_BIRD + FLIGHT
EXIT_DUR = 3.2                    # flugten ud mod øverste venstre hjørne

# ------------------------------------------------------------ kanariefuglen --
# Pixel-art lavet ud fra billedet (32 px bred). Hver bogstav er en farve.
BIRD_PALETTE = {
    "K": (22, 40, 6),     "D": (48, 102, 4),    "d": (85, 160, 6),
    "G": (130, 221, 8),   "L": (168, 236, 80),  "W": (222, 252, 178),
    "O": (255, 160, 45),  "o": (170, 82, 3),    "Y": (255, 214, 130),
    "P": (255, 88, 148),  "E": (20, 12, 18),    "e": (238, 238, 244),
    "R": (180, 68, 98),   "r": (105, 42, 56),   "T": (205, 165, 105),
    "t": (115, 92, 58),
}
BIRD_ART = [
    "........KKKK....................",
    "......KKLLLLKK..................",
    ".....KLLLLGGGGK.................",
    "....KGLGGGGGGGGK................",
    "...KGGGGGEeGGGGdK...............",
    "..KKKKGGGEEGGGGGK...............",
    ".KYYOOKGGGGGGGGGK...............",
    "KOOOOOOKGGGGPGGGdK..............",
    ".KoooooKGGGPPPGGGK..............",
    "..KKKKKGGGGGPGGGGdK.............",
    ".....KGGGGGGGGDdGGK.............",
    "....KGGGGGGGGDGdDddK............",
    "....KGGGGGGGDdGWGdDdK...........",
    "...KGLLGGGGDGWLWGGGDK...........",
    "...KLWLLGGdDLGWLWGGdK...........",
    "...KGLLWLGGDdWLLLWGGdK..........",
    "...KLWLLWLGddGWLWGGGDK..........",
    "....KLLWLLGGDdGGGGdGGDK.........",
    "....KGLLWLGGGDdGGdGDddK.........",
    ".....KGGGLGGGdDGGddGGdDK........",
    ".....KGGGGGGGGdDdGdDdGGdK.......",
    "......KGGGGGGGGdDdGddddGK.......",
    "......KdGGGGGGGGdDDdGGdDdK......",
    ".......KdddGGGGdddDDDdddDDK.....",
    "........KdddddddddddDDDDDDK.....",
    ".........KKKKKKKKKKKKdDDdDK.....",
    "...........RR....RR..KdDDdDK....",
    "..........RRr...RRr...KDdKdDK...",
    ".......tTTTRTt.tTTRTTt.KK.KdDK..",
    "......tT..T..TtT..T..T.....KKKK.",
]
PAD = 8                    # tom plads over fuglen til vingerne
SPR_W = 32
SPR_H = len(BIRD_ART) + PAD
SPR_CX, SPR_CY = 16.0, 19.0          # fuglens "midtpunkt" i sprite-koordinater
BEAK = (0, 7 + PAD)                  # næbspidsen (fuglen kigger mod venstre)
FLAP = ("up", "upmid", "fold", "down", "fold", "upmid")

# ----------------------------------------------------------------- teksten --
FONT = {
    "C": [" ██████╗", "██╔════╝", "██║     ", "██║     ", "╚██████╗", " ╚═════╝"],
    "A": [" █████╗ ", "██╔══██╗", "███████║", "██╔══██║", "██║  ██║", "╚═╝  ╚═╝"],
    "N": ["███╗   ██╗", "████╗  ██║", "██╔██╗ ██║", "██║╚██╗██║", "██║ ╚████║",
          "╚═╝  ╚═══╝"],
    "R": ["██████╗ ", "██╔══██╗", "██████╔╝", "██╔══██╗", "██║  ██║", "╚═╝  ╚═╝"],
    "Y": ["██╗   ██╗", "╚██╗ ██╔╝", " ╚████╔╝ ", "  ╚██╔╝  ", "   ██║   ", "   ╚═╝   "],
}
WORD = "CANARY"
TEXT_W = sum(len(FONT[c][0]) for c in WORD)
TEXT_H = 6
TEXT_TOP = (255, 236, 104)
TEXT_BOT = (255, 158, 24)
TEXT_SHADOW = (136, 78, 14)

# ------------------------------------------------------------------- farver --
SKY = [  # (solhøjde, farve i toppen, farve ved horisonten)
    (0.00, (8, 10, 30), (54, 48, 92)),
    (0.10, (22, 30, 76), (196, 104, 92)),
    (0.18, (46, 74, 146), (255, 168, 96)),
    (0.32, (64, 122, 206), (248, 214, 170)),
    (0.60, (52, 132, 226), (158, 206, 246)),
    (1.00, (38, 116, 226), (142, 196, 246)),
]
STALK_G, HEAD_G, AWN_G = (70, 150, 44), (128, 204, 64), (176, 228, 124)
STALK_Y, HEAD_Y, AWN_Y = (206, 140, 36), (255, 212, 84), (255, 236, 168)
SPROUT = (112, 196, 72)
CAN_G_FAR, CAN_G_NEAR = (104, 156, 72), (38, 88, 26)     # kornets "tag" set på afstand
CAN_Y_FAR, CAN_Y_NEAR = (214, 170, 96), (150, 94, 22)


def canopy(depth, r):
    return mix(mix(CAN_G_FAR, CAN_G_NEAR, depth), mix(CAN_Y_FAR, CAN_Y_NEAR, depth), r)
WHITE, BLACK = (255, 255, 255), (0, 0, 0)

HALF = "▀"   # ▀  (øverste halvdel = forgrund, nederste = baggrund)
FULL = "█"   # █


def clamp(x, lo=0.0, hi=1.0):
    return lo if x < lo else hi if x > hi else x


def smooth(x):
    x = clamp(x)
    return x * x * (3 - 2 * x)


def ease_out(x):
    x = clamp(x)
    return 1 - (1 - x) ** 3


def ease_in_out(x):
    x = clamp(x)
    return 4 * x * x * x if x < 0.5 else 1 - (-2 * x + 2) ** 3 / 2


def bounce(x):
    x = clamp(x)
    n, d = 7.5625, 2.75
    if x < 1 / d:
        return n * x * x
    if x < 2 / d:
        x -= 1.5 / d
        return n * x * x + 0.75
    if x < 2.5 / d:
        x -= 2.25 / d
        return n * x * x + 0.9375
    x -= 2.625 / d
    return n * x * x + 0.984375


def lerp(a, b, t):
    return a + (b - a) * t


def mix(a, b, t):
    if t <= 0:
        return a
    if t >= 1:
        return b
    return (int(a[0] + (b[0] - a[0]) * t + 0.5),
            int(a[1] + (b[1] - a[1]) * t + 0.5),
            int(a[2] + (b[2] - a[2]) * t + 0.5))


def avg(a, b):
    return ((a[0] + b[0]) >> 1, (a[1] + b[1]) >> 1, (a[2] + b[2]) >> 1)


def lum(c):
    return 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]


def shade(c, light, dawn):
    """Lys og morgenrøde på jorden og kornet."""
    c = (int(c[0] * light), int(c[1] * light), int(c[2] * light))
    if dawn > 0.01:
        c = mix(c, (int(255 * light), int(150 * light), int(90 * light)), 0.22 * dawn)
    return c


def sky_at(e):
    for i in range(len(SKY) - 1):
        e0, t0, h0 = SKY[i]
        e1, t1, h1 = SKY[i + 1]
        if e <= e1:
            k = smooth((e - e0) / (e1 - e0))
            return mix(t0, t1, k), mix(h0, h1, k)
    return SKY[-1][1], SKY[-1][2]


def sun_elevation(t):
    """0 = under horisonten, 1 = højt på himlen."""
    if t < T_SUNRISE:
        return 0.0
    if t < T_GROW1:
        return 0.45 * ease_in_out((t - T_SUNRISE) / (T_GROW1 - T_SUNRISE))
    return 0.45 + 0.55 * ease_in_out((t - T_GROW1) / (T_RIPE1 - T_GROW1))


# ------------------------------------------------------------ sprite-hjælp --
def _grid(rows):
    pad = [[None] * SPR_W for _ in range(PAD)]
    return pad + [[BIRD_PALETTE.get(c) for c in r.ljust(SPR_W, ".")] for r in rows]


def _patch(rows, y, x, s):
    r = list(rows[y])
    r[x:x + len(s)] = list(s)
    rows[y] = "".join(r)


WING_SHAPE = [  # vingens omrids: (u langs vingen, v på tværs), i brøkdele af længden
    (0.00, 0.00), (0.30, -0.07), (0.60, -0.06), (0.85, 0.00), (1.00, 0.08),
    (0.93, 0.17), (0.86, 0.17), (0.82, 0.26), (0.72, 0.26), (0.68, 0.35),
    (0.57, 0.34), (0.52, 0.43), (0.40, 0.41), (0.34, 0.49), (0.20, 0.47),
    (0.12, 0.52), (0.00, 0.46),
]


def _inside(poly, x, y):
    ins = False
    j = len(poly) - 1
    for i in range(len(poly)):
        xi, yi = poly[i]
        xj, yj = poly[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            ins = not ins
        j = i
    return ins


def _add_wing(grid, sx, sy, angle, length):
    """Tegner en udstrakt vinge fra skulderen (sx, sy), drejet til den givne vinkel."""
    a = math.radians(angle)
    ux, uy = math.cos(a), -math.sin(a)
    vx, vy = (-uy, ux) if uy < 0 else (uy, -ux)          # v peger bagud mod halen
    h, w = len(grid), len(grid[0])
    cells = {}
    for y in range(h):
        for x in range(w):
            dx, dy = x + 0.5 - sx, y + 0.5 - sy
            u = (dx * ux + dy * uy) / length
            v = (dx * vx + dy * vy) / length
            if -0.1 <= u <= 1.05 and -0.1 <= v <= 0.55 and _inside(WING_SHAPE, u, v):
                cells[(x, y)] = (u, v)
    for (x, y), (u, v) in cells.items():
        edge = False
        for ex, ey in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            if (x + ex, y + ey) not in cells:
                if u < 0.12 and 0 <= x + ex < w and 0 <= y + ey < h and grid[y + ey][x + ex] is not None:
                    continue                      # ingen kant hvor vingen sidder fast
                edge = True
                break
        if edge:
            col = "K"
        elif v < 0.05:
            col = "L"
        elif v < 0.16:
            col = "G"
        elif (u * 7.0) % 1.0 < 0.16 and u > 0.3:
            col = "D"                             # skel mellem svingfjerene
        elif v < 0.27:
            col = "d"
        else:
            col = "D"
        grid[y][x] = BIRD_PALETTE[col]


def build_bird_frames():
    rows = list(BIRD_ART)
    frames = {"perch": _grid(rows)}

    blink = list(rows)
    _patch(blink, 4, 9, "GG")
    _patch(blink, 5, 9, "KK")
    frames["blink"] = _grid(blink)

    sing = list(rows)                       # næbbet åbent
    _patch(sing, 8, 1, "KrrrrrK")
    _patch(sing, 9, 1, "KooooK")
    _patch(sing, 10, 2, "KKKK")
    frames["sing"] = _grid(sing)

    body = ["".join("." if c in "RrTt" else c for c in r) for r in rows]
    frames["fold"] = _grid(body)
    for name, ang, ln in (("up", 74, 20), ("upmid", 30, 21), ("down", -66, 20)):
        g = _grid(body)
        _add_wing(g, 13, 12 + PAD, ang, ln)
        frames[name] = g
    return frames


def scale_sprite(grid, s):
    h, w = len(grid), len(grid[0])
    nw, nh = max(1, int(round(w * s))), max(1, int(round(h * s)))
    if nw == w and nh == h:
        return [row[:] for row in grid]
    fx, fy = w / nw, h / nh
    out = []
    for j in range(nh):
        srows = [grid[min(h - 1, int((j + oy) * fy))] for oy in (0.17, 0.5, 0.83)]
        row = []
        for i in range(nw):
            r = g = b = n = 0
            for ox in (0.17, 0.5, 0.83):
                xx = min(w - 1, int((i + ox) * fx))
                for src in srows:
                    c = src[xx]
                    if c is not None:
                        r += c[0]
                        g += c[1]
                        b += c[2]
                        n += 1
            row.append((r // n, g // n, b // n) if n >= 5 else None)
        out.append(row)
    return out


# --------------------------------------------------------------- flyverute --
def _cr_point(p0, p1, p2, p3, u):
    """Centripetal Catmull-Rom."""
    def nxt(ti, a, b):
        return ti + max(math.hypot(b[0] - a[0], b[1] - a[1]), 1e-4) ** 0.5
    t0 = 0.0
    t1 = nxt(t0, p0, p1)
    t2 = nxt(t1, p1, p2)
    t3 = nxt(t2, p2, p3)
    tt = t1 + (t2 - t1) * u

    def lp(a, b, ta, tb):
        k = (tt - ta) / (tb - ta)
        return (a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k)
    a1, a2, a3 = lp(p0, p1, t0, t1), lp(p1, p2, t1, t2), lp(p2, p3, t2, t3)
    b1, b2 = lp(a1, a2, t0, t2), lp(a2, a3, t1, t3)
    return lp(b1, b2, t1, t2)


class Path:
    def __init__(self, pts, per_seg=48):
        ext = ([(2 * pts[0][0] - pts[1][0], 2 * pts[0][1] - pts[1][1])] + list(pts)
               + [(2 * pts[-1][0] - pts[-2][0], 2 * pts[-1][1] - pts[-2][1])])
        self.p = []
        for i in range(1, len(ext) - 2):
            for k in range(per_seg):
                self.p.append(_cr_point(ext[i - 1], ext[i], ext[i + 1], ext[i + 2],
                                        k / per_seg))
        self.p.append(tuple(pts[-1]))
        self.cum = [0.0]
        for a, b in zip(self.p, self.p[1:]):
            self.cum.append(self.cum[-1] + math.hypot(b[0] - a[0], b[1] - a[1]))
        self.total = self.cum[-1] or 1.0

    def at(self, u):
        s = clamp(u) * self.total
        i = bisect_left(self.cum, s)
        if i <= 0:
            return self.p[0]
        if i >= len(self.p):
            return self.p[-1]
        s0, s1 = self.cum[i - 1], self.cum[i]
        k = (s - s0) / (s1 - s0) if s1 > s0 else 0.0
        a, b = self.p[i - 1], self.p[i]
        return (a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k)


# ------------------------------------------------------------------ scenen --
class Plant(object):
    __slots__ = ("x", "y", "k", "h", "nh", "dg", "dr", "amp", "jq", "head", "awn",
                 "stalk", "sprout", "leaf", "wide")


class Cloud(object):
    __slots__ = ("x0", "y", "v", "w", "alpha", "pix")


class Scene(object):
    """Hele animationen. render(t) returnerer et billede af celler (tegn, fg, bg)."""

    def __init__(self, ascii_bird=False):
        self.ascii_bird = ascii_bird
        self.frames = build_bird_frames()
        self._scaled = {}
        self.W = self.H = 0

    # ................................................................ layout ..
    def layout(self, W, H):
        self.W, self.H, self.PH = W, H, 2 * H
        self.ok = W >= MIN_W and H >= MIN_H
        self._scaled.clear()
        self._pal = {}
        self._fieldcache = {}
        if not self.ok:
            return
        rng = random.Random(1729)
        fh = max(5, int(round(H * (0.30 if H >= 34 else 0.25))))
        self.hy = hy = H - fh                       # horisontens række
        lift = max(2, int(round(H * 0.1)))          # så højt det forreste korn rager op
        self.text_y = max(1, hy - lift - TEXT_H - 2)
        self.text_x = (W - TEXT_W) // 2
        self.letters = []
        x = 0
        for ch in WORD:
            self.letters.append((ch, x))
            x += len(FONT[ch][0])

        # fuglens størrelse: skal kunne sidde over teksten
        bs = clamp(min((2 * self.text_y - 1) / 30.0, W * 0.3 / SPR_W), 0.3, 1.0)
        self.bs = int(round(bs * 96)) / 96.0         # samme trin som sprite-cachen
        self.sun_r = max(3, int(self.PH * 0.065))

        # kornet: en række planter for hver række i marken (bagerst -> forrest) ...
        n = H - 1 - hy
        self.nrows = n + 1
        self.plants, self.furrows = [], []
        for k in range(n):
            depth = k / float(max(1, n - 1))
            y = hy + 1 + k
            items = [(x, rng.choice("~~~~-~=-")) for x in range(W)] if k % 2 == 0 else []
            for x in range(W):
                if rng.random() > 0.9 - 0.15 * depth:
                    continue
                h = max(2, int(round((2 + 4.2 * depth) * rng.uniform(0.85, 1.18))))
                self.plants.append(self._make_plant(rng, x, y, k, h, 1 if h <= 3 else 2,
                                                    0.35 + 1.1 * depth))
            if items:
                self.furrows.append((y, depth, items))
        # ... og til sidst nogle få høje strå helt forrest, der rager op mod himlen
        last = -9
        for x in range(W):
            if x - last < 3 or rng.random() > 0.2:
                continue
            last = x
            h = H - (hy - lift) + rng.randint(-1, 2)
            p = self._make_plant(rng, x, H - 1, n, h, 4, 2.6)
            p.wide = True
            p.head = [rng.choice("'\"")] + ["|"] * (p.nh - 1) if p.awn else ["|"] * p.nh
            self.plants.append(p)

        self.noise = [[rng.randint(-7, 7) for _ in range(W)] for _ in range(self.PH)]

        # stjerner
        self.stars = []
        for _ in range(max(10, W * max(1, hy - 2) // 40)):
            self.stars.append((rng.randrange(W), rng.randrange(max(1, hy - 2)),
                               rng.choice("..··*+"), rng.uniform(0, 6.3),
                               rng.uniform(0.5, 1.0)))

        # skyer
        self.clouds = []
        ck = clamp(H / 40.0, 0.5, 1.4)
        for i in range(max(2, W // 45)):
            cl = Cloud()
            cl.w = int(rng.randint(14, 24) * ck)
            cl.y = int(rng.uniform(5, max(6, hy * 1.0)))
            cl.x0 = rng.uniform(0, W + 2 * cl.w)
            cl.v = rng.uniform(0.8, 1.8)
            cl.alpha = rng.uniform(0.78, 0.92)
            puffs = [(rng.uniform(-cl.w / 2, cl.w / 2), rng.uniform(-1.5, 1.0) * ck,
                      rng.uniform(2.5, 4.8) * ck) for _ in range(rng.randint(4, 6))]
            pix = []
            for dy in range(-7, 4):
                for dx in range(-cl.w, cl.w + 1):
                    if dy > 2:
                        continue
                    for px_, py_, r in puffs:
                        if (dx - px_) ** 2 + ((dy - py_) * 1.25) ** 2 <= r * r:
                            pix.append((dx, dy, clamp((dy + 5) / 8.0)))
                            break
            cl.pix = pix
            self.clouds.append(cl)

        # fuglens rute (koordinater i pixels: x = kolonne, y = halv række)
        PH = self.PH
        sh = int(round(SPR_H * self.bs))
        self.land_top = 2 * self.text_y - sh
        self.land = (self.text_x + TEXT_W / 2.0, self.land_top + SPR_CY * self.bs)
        lx, ly = self.land
        self.path = Path([
            (0.30 * W, PH + 24),
            (0.31 * W, 2 * hy - 6),
            (0.40 * W, 0.28 * PH),
            (0.57 * W, 0.17 * PH),
            (0.77 * W, 0.30 * PH),
            (0.66 * W, ly - 0.07 * PH),
            (lx, ly),
        ])
        self.exit_path = Path([
            (lx, ly),
            (lx - 0.14 * W, ly + 0.02 * PH),
            (0.24 * W, ly - 0.03 * PH),
            (0.09 * W, 0.08 * PH),
            (0.02 * W, 0.03 * PH),
        ])
        # tidspunkt hvor fuglen bryder gennem kornet -> lidt avner flyver op
        self.t_burst = T_BIRD + 0.6
        self.burst_at = (0.3 * W, 2 * hy)
        for i in range(200):
            tb = T_BIRD + i * 0.01
            cx, cy = self._flight_pos(tb)
            if cy < 2 * hy + 6:
                self.t_burst, self.burst_at = tb, (cx, 2 * hy + 2)
                break
        self.particles = [(rng.uniform(-16, 16), rng.uniform(-30, -12),
                           rng.uniform(0.7, 1.4), rng.choice(",'`.*"),
                           rng.uniform(-0.1, 0.15)) for _ in range(22)]

    def _make_plant(self, rng, x, y, k, h, nh, amp):
        p = Plant()
        p.x, p.y, p.k, p.h, p.nh, p.amp = x, y, k, h, min(nh, h - 1), amp
        p.dg = rng.uniform(0.0, 0.3)
        p.dr = clamp(rng.uniform(0.0, 0.22) + 0.12 * (0.5 + 0.5 * math.sin(x * 0.11 + k)), 0, 0.35)
        p.jq = rng.randint(0, 4)
        p.awn = p.nh >= 2 and rng.random() < 0.8
        if p.nh == 1:
            p.head = [rng.choice("'\":;" if k < self.nrows * 0.3 else "¥¥Y")]
        else:
            p.head = ["¥"] * p.nh
            if p.awn:
                p.head[0] = rng.choice("'\"")
        p.leaf = None
        if h >= 6 and rng.random() < 0.6:
            p.leaf = (rng.randint(2, max(2, h // 2)), rng.choice((-1, 1)))
        p.stalk = "|"
        p.sprout = rng.choice(".,")
        p.wide = False
        return p

    # ................................................................ hjælp ..
    def sun_pos(self, e):
        hp = 2 * self.hy
        return (self.W * (0.86 - 0.06 * smooth(e)),
                lerp(hp + self.sun_r + 1, self.sun_r + 4, e))

    def _flight_pos(self, t):
        # jævn fart op af kornet og rundt, og så en blid opbremsning til landingen
        tau = clamp((t - T_BIRD) / FLIGHT)
        c = 0.7
        if tau < c:
            u = tau
        else:
            d = tau - c
            u = c + d - d * d / (2 * (1 - c))
        return self.path.at(u / (c + (1 - c) / 2))

    def _sprite(self, name, flip, s):
        key = (name, flip, int(round(s * 96)))
        sp = self._scaled.get(key)
        if sp is None:
            sp = scale_sprite(self.frames[name], key[2] / 96.0)
            if flip:
                sp = [row[::-1] for row in sp]
            if len(self._scaled) > 400:
                self._scaled.clear()
            self._scaled[key] = sp
        return sp

    # ................................................................ render ..
    def render(self, t, t_exit=None):
        if not self.ok:
            return self._too_small()
        W, H = self.W, self.H
        e = sun_elevation(t)
        light = 0.42 + 0.58 * smooth((e - 0.02) / 0.4)
        dawn = smooth(1.0 - abs(e - 0.15) / 0.17)
        G = clamp((t - T_GROW0) / (T_GROW1 - T_GROW0))
        R = clamp((t - T_RIPE0) / (T_RIPE1 - T_RIPE0))

        px = self._sky(e, dawn)
        self._sun(px, e)
        self._clouds(px, t, e, dawn)
        self._field(px, G, R, light, dawn)

        ov = [[None] * W for _ in range(H)]
        self._stars(ov, px, t, e)
        self._furrows(ov, G, light, dawn)
        self._grain(ov, t, G, R, light, dawn)
        bird = self._bird_state(t, t_exit)
        self._text(ov, t, bird)

        frame = []
        for y in range(H):
            top, bot, orow = px[2 * y], px[2 * y + 1], ov[y]
            row = [(HALF, a, b) for a, b in zip(top, bot)]
            for x, o in enumerate(orow):
                if o is not None:
                    row[x] = (o[0], o[1], o[2] if o[2] is not None else avg(top[x], bot[x]))
            frame.append(row)

        if bird is not None:
            self._draw_bird(frame, ov, bird)
        self._particles(frame, t)
        self._notes(frame, t, t_exit)
        self._hint(frame, t, t_exit)
        self._farewell(frame, t, t_exit)
        return frame

    # ............................................................... himmel ..
    def _sky(self, e, dawn):
        W, hp = self.W, 2 * self.hy
        top, hor = sky_at(e)
        rows = []
        for py in range(hp):
            rows.append([mix(top, hor, (py / max(1, hp - 1)) ** 1.35)] * W)
        if dawn > 0.01:
            sx = self.sun_pos(e)[0]
            span = W * 0.32
            hx = [math.exp(-((x - sx) / span) ** 2) for x in range(W)]
            band = min(hp, 36)
            warm = (255, 138, 70)
            for py in range(hp - band, hp):
                v = ((py - (hp - band)) / float(band)) ** 2 * dawn * 0.8
                if v > 0.01:
                    base = rows[py][0]
                    rows[py] = [mix(base, warm, v * h) for h in hx]
        return rows

    def _sun(self, px, e):
        W, hp, r = self.W, 2 * self.hy, self.sun_r
        sx, sy = self.sun_pos(e)
        k = smooth(e / 0.5)
        core = mix((255, 122, 52), (255, 251, 230), k)
        edge = mix((236, 78, 40), (255, 226, 140), k)
        glowc = mix((255, 150, 70), (255, 244, 205), k)
        gs = 0.85 - 0.42 * k
        rg = r * (5.0 - 1.8 * k)
        y0, y1 = max(0, int(sy - rg)), min(hp - 1, int(sy + rg) + 1)
        x0, x1 = max(0, int(sx - rg)), min(W - 1, int(sx + rg) + 1)
        for py in range(y0, y1 + 1):
            row = px[py] = list(px[py])
            dy = py + 0.5 - sy
            for x in range(x0, x1 + 1):
                dx = x + 0.5 - sx
                d = math.sqrt(dx * dx + dy * dy)
                if d < r - 0.5:
                    row[x] = mix(core, edge, (d / r) ** 3)
                elif d < r + 0.5:
                    row[x] = mix(mix(row[x], glowc, gs), edge, r + 0.5 - d)
                elif d < rg:
                    g = 1.0 - (d - r) / (rg - r)
                    row[x] = mix(row[x], glowc, gs * g * g)

    def _clouds(self, px, t, e, dawn):
        W, hp = self.W, 2 * self.hy
        k = smooth(e / 0.35)
        hi = mix(mix((74, 76, 116), (255, 196, 176), dawn), (255, 255, 255), k)
        lo = mix(mix((42, 44, 78), (178, 118, 140), dawn), (198, 210, 236), k)
        shades = [mix(hi, lo, i / 8.0) for i in range(9)]
        for cl in self.clouds:
            span = W + 2 * cl.w
            cx = ((cl.x0 + cl.v * t) % span) - cl.w
            a = cl.alpha
            touched = set()
            for dx, dy, sh in cl.pix:
                x = int(cx + dx)
                y = cl.y + dy
                if 0 <= x < W and 0 <= y < hp:
                    if y not in touched:
                        px[y] = list(px[y])
                        touched.add(y)
                    px[y][x] = mix(px[y][x], shades[int(sh * 8)], a)

    def _stars(self, ov, px, t, e):
        vis = 1.0 - smooth(e / 0.2)
        if vis <= 0.01:
            return
        for x, y, ch, ph, b in self.stars:
            bg = avg(px[2 * y][x], px[2 * y + 1][x])
            a = vis * b * (0.6 + 0.4 * math.sin(t * 2.3 + ph)) * clamp(1 - lum(bg) / 150.0)
            if a > 0.06:
                ov[y][x] = (ch, mix(bg, (255, 250, 230), a), bg)

    # ................................................................. mark ..
    def _field(self, px, G, R, light, dawn):
        W, PH, hp = self.W, self.PH, 2 * self.hy
        n = PH - hp
        r = smooth(R)
        cov = smooth((G - 0.15) / 0.75)
        cache = self._fieldcache
        if len(cache) > 3000:
            cache.clear()
        for i in range(n):
            f = i / float(max(1, n - 1))
            soil = mix((134, 106, 80), (84, 56, 34), f ** 0.8)
            c = shade(mix(soil, canopy(f, r), cov), light, dawn)
            key = (i, c)
            row = cache.get(key)
            if row is None:
                nz = self.noise[hp + i]
                row = [(max(0, min(255, c[0] + z)), max(0, min(255, c[1] + z)),
                        max(0, min(255, c[2] + z))) for z in nz]
                cache[key] = row
            px.append(row)

    def _furrows(self, ov, G, light, dawn):
        for y, depth, items in self.furrows:
            col = shade(mix((176, 146, 112), (132, 98, 66), depth), light, dawn)
            orow = ov[y]
            for x, ch in items:
                orow[x] = (ch, col, None)

    def _plant_pal(self, key):
        k, jq, rq, lq, dq = key
        depth = k / float(self.nrows - 1)
        r, light, dawn, j = rq / 12.0, lq / 24.0, dq / 8.0, (jq - 2) / 2.0
        out = []
        for g, y in ((STALK_G, STALK_Y), (HEAD_G, HEAD_Y), (AWN_G, AWN_Y)):
            c = mix(g, y, r)
            c = mix(c, WHITE, 0.14 * j) if j > 0 else mix(c, BLACK, -0.18 * j)
            c = mix(c, (190, 200, 214), (1 - depth) * 0.15)
            if k == self.nrows - 1:
                c = mix(c, (126, 70, 0), 0.22)            # de forreste strå står mod himlen
            out.append(shade(c, light, dawn))
        # strået bliver mørkere nede i skyggen mellem planterne
        dark = shade(mix(canopy(depth, r), BLACK, 0.42), light, dawn)
        out.append([mix(dark, out[0], (i / 7.0) ** 1.2) for i in range(8)])
        self._pal[key] = out
        return out

    def _grain(self, ov, t, G, R, light, dawn):
        if G <= 0:
            return
        W = self.W
        gx = ((t * 24.0) % (W + 80)) - 40
        wind = [0.42 * math.sin(1.3 * t + 0.17 * x) + 0.18 * math.sin(0.55 * t - 0.06 * x + 1.3)
                + 0.85 * math.exp(-((x - gx) / 11.0) ** 2) for x in range(W)]
        # det rasler i kornet, lige før fuglen kommer op
        env = smooth((t - T_RUSTLE) / 0.6) * (1 - smooth((t - self.t_burst - 0.2) / 0.7))
        if env > 0.01:
            bx = self.burst_at[0]
            for x in range(max(0, int(bx - 14)), min(W, int(bx + 15))):
                wind[x] += env * 1.5 * math.exp(-((x - bx) / 5.0) ** 2) * math.sin(t * 24 + x * 1.9)
        sprout = shade(SPROUT, light, dawn)
        lq, dq = int(light * 24 + 0.5), int(dawn * 8 + 0.5)
        pals = self._pal
        if len(pals) > 5000:
            pals.clear()
        for p in self.plants:
            g = (G - p.dg) / 0.7
            if g <= 0:
                continue
            y0 = p.y
            if g < 0.1:
                ov[y0][p.x] = (p.sprout, sprout, None)
                continue
            if g > 1:
                g = 1.0
            r = smooth((R - p.dr) / 0.65)
            key = (p.k, p.jq, int(r * 12 + 0.5), lq, dq)
            pal = pals.get(key) or self._plant_pal(key)
            hc = max(1, int(p.h * g ** 0.85 + 0.5))
            nh = 0 if g < 0.55 else (1 if g < 0.8 else p.nh)
            if nh >= hc:
                nh = hc - 1 if hc > 1 else 0
            sw = p.amp * wind[p.x] * (hc / float(p.h))
            den = float(max(1, hc - 1))
            leaf = p.leaf if (p.leaf is not None and g > 0.3 and p.leaf[0] < hc - nh) else None
            prev = 0
            for i in range(hc):
                yy = y0 - i
                if yy < 0:
                    break
                f = i / den
                off = int(round(sw * f * f))
                x = p.x + off
                if leaf is not None and i == leaf[0]:
                    lx = x + leaf[1]
                    if 0 <= lx < W:
                        ov[yy][lx] = ("/" if leaf[1] > 0 else "\\", pal[3][int(f * 7)], None)
                if 0 <= x < W:
                    if i >= hc - nh:
                        j = hc - 1 - i
                        ch = p.head[j] if j < len(p.head) else p.head[-1]
                        col = pal[2] if (j == 0 and p.awn and nh == p.nh) else pal[1]
                        if p.wide and ch == "|":
                            # bredt aks tæt på: \|/
                            if x > 0:
                                ov[yy][x - 1] = ("\\", col, None)
                            if x + 1 < W:
                                ov[yy][x + 1] = ("/", col, None)
                            col = pal[0]
                    else:
                        ch = "/" if off > prev else "\\" if off < prev else p.stalk
                        col = pal[3][int(f * 7)] if hc > 3 else pal[0]
                    ov[yy][x] = (ch, col, None)
                prev = off

    # ................................................................ tekst ..
    def _text(self, ov, t, bird):
        if t < T_TEXT:
            return
        W, H = self.W, self.H
        dip_lo = dip_hi = None
        if 0 <= t - T_LAND < 0.16:              # teksten giver lidt efter, når fuglen lander
            dip_lo = self.land[0] - 9 * self.bs
            dip_hi = self.land[0] + 7 * self.bs
        ts = T_TEXT + 2.2
        shine = ((t - ts) % 7.0) * 46 - 10 if t >= ts else -999
        for i, (ch, lx) in enumerate(self.letters):
            p = (t - (T_TEXT + i * 0.15)) / 0.9
            if p <= 0:
                continue
            glyph = FONT[ch]
            gw = len(glyph[0])
            ty = self.text_y - int(round((1 - bounce(p)) * (self.text_y + 7)))
            x0 = self.text_x + lx
            if dip_lo is not None and x0 < dip_hi and x0 + gw > dip_lo:
                ty += 1
            for r, line in enumerate(glyph):
                y = ty + r
                if not 0 <= y < H:
                    continue
                face = mix(TEXT_TOP, TEXT_BOT, r / 5.0)
                orow = ov[y]
                for c, g in enumerate(line):
                    if g == " ":
                        continue
                    x = x0 + c
                    if not 0 <= x < W:
                        continue
                    if g == FULL:
                        s = 1 - abs((lx + c) - shine - r * 0.9) / 3.5
                        col = mix(face, (255, 255, 236), 0.8 * s) if s > 0 else face
                    else:
                        col = TEXT_SHADOW
                    orow[x] = (g, col, None)

    # ................................................................. fugl ..
    def _bird_state(self, t, t_exit):
        """(frame, spejlvendt, skala, venstre, top, bag_kornet) eller None."""
        if t < T_BIRD:
            return None
        if t_exit is not None and t >= t_exit:
            tau = (t - t_exit) / EXIT_DUR
            if tau >= 1:
                return None
            s = self.bs * (1 - tau) ** 1.5
            if s * 30 < 1.2:
                return None
            cx, cy = self.exit_path.at(tau ** 1.25)
            name = FLAP[int((t - t_exit) * 18) % 6]
            return self._place(name, False, s, cx, cy, False)
        tau = (t - T_BIRD) / FLIGHT
        if tau < 1:
            cx, cy = self._flight_pos(t)
            ax, _ = self._flight_pos(t - 0.03)
            bx, _ = self._flight_pos(t + 0.03)
            flip = bx - ax > 0                     # flyver mod højre -> spejlvend
            behind = cy + 14 * self.bs > 2 * (self.hy - 4)
            name = "upmid" if tau > 0.9 else FLAP[int(t * 15) % 6]
            return self._place(name, flip, self.bs, cx, cy, behind)
        # sidder på teksten
        idle = t - T_LAND
        name = "perch"
        if idle > 1.0 and (idle % 3.9) < 0.15:
            name = "blink"
        cyc = (idle - 2.4) % 6.5
        if idle > 2.4 and cyc < 1.0 and (cyc % 0.33) < 0.17 and t_exit is None:
            name = "sing"
        sp = self._sprite(name, False, self.bs)
        left = int(round(self.land[0] - SPR_CX * self.bs))
        top = self.land_top + (2 if idle < 0.16 else 0)
        return (sp, left, top, False)

    def _place(self, name, flip, s, cx, cy, behind):
        sp = self._sprite(name, flip, s)
        return (sp, int(round(cx - SPR_CX * s)), int(round(cy - SPR_CY * s)), behind)

    def _draw_bird(self, frame, ov, bird):
        sp, left, top, behind = bird
        W, H = self.W, self.H
        sh, sw = len(sp), len(sp[0])
        asc = self.ascii_bird
        for cy in range(max(0, top // 2), min(H, (top + sh - 1) // 2 + 1)):
            r0 = 2 * cy - top
            row0 = sp[r0] if 0 <= r0 < sh else None
            row1 = sp[r0 + 1] if 0 <= r0 + 1 < sh else None
            frow, orow = frame[cy], ov[cy]
            for i in range(sw):
                cx = left + i
                if cx < 0 or cx >= W:
                    continue
                a = row0[i] if row0 is not None else None
                b = row1[i] if row1 is not None else None
                if a is None and b is None:
                    continue
                ch, fg, bg = frow[cx]
                if behind and orow[cx] is not None:
                    # fuglen er bag stråene: den skinner igennem som baggrund
                    c = avg(a, b) if (a is not None and b is not None) else avg(a or b, bg)
                    frow[cx] = (ch, fg, c)
                    continue
                if ch == FULL:
                    ut = ub = fg
                elif ch == HALF:
                    ut, ub = fg, bg
                else:
                    ut = ub = bg
                if asc:
                    if a is not None and b is not None:
                        c = avg(a, b)
                        lv = lum(c)
                        g = "@" if lv < 60 else "#" if lv < 115 else "%" if lv < 160 else "*" if lv < 200 else "+"
                        frow[cx] = (g, c, avg(ut, ub))
                    elif a is not None:
                        frow[cx] = ('"', a, avg(ut, ub))
                    else:
                        frow[cx] = (",", b, avg(ut, ub))
                else:
                    frow[cx] = (HALF, a or ut, b or ub)

    def _put(self, frame, x, y, ch, col, alpha=1.0, bg=None):
        if 0 <= x < self.W and 0 <= y < self.H:
            c0, f0, b0 = frame[y][x]
            if bg is None:
                bg = avg(f0, b0) if c0 == HALF else (f0 if c0 == FULL else b0)
            frame[y][x] = (ch, mix(bg, col, alpha), bg)

    def _particles(self, frame, t):
        dt = t - self.t_burst
        if dt < 0 or dt > 1.6:
            return
        x0, y0 = self.burst_at
        for vx, vy, life, ch, delay in self.particles:
            d = dt - delay
            if d < 0 or d > life:
                continue
            x = x0 + vx * d
            py = y0 + vy * d + 0.5 * 34 * d * d
            a = 1 - smooth((d - life * 0.6) / (life * 0.4))
            self._put(frame, int(round(x)), int(py // 2), ch, (250, 214, 120), a)

    def _notes(self, frame, t, t_exit):
        start = T_LAND + 2.4
        if t < start:
            return
        bx = int(round(self.land[0] - SPR_CX * self.bs + BEAK[0] * self.bs))
        by = (self.land_top + int(BEAK[1] * self.bs)) // 2
        k = int((t - start) // 6.5)
        for kk in (k - 1, k):
            if kk < 0:
                continue
            ts = start + kk * 6.5
            for j in range(3):
                t0 = ts + j * 0.33
                d = t - t0
                if d < 0 or d > 2.2 or (t_exit is not None and t0 > t_exit):
                    continue
                x = bx - 1 - d * 3.2 + math.sin(d * 5 + j) * 0.8
                y = by - d * 3.0
                a = 1 - smooth((d - 1.4) / 0.8)
                self._put(frame, int(round(x)), int(round(y)), "♪" if j % 2 == 0 else "♫",
                          (255, 206, 70), a)

    def _hint(self, frame, t, t_exit):
        if t_exit is not None or t < T_LAND + 1.0:
            return
        a = smooth((t - T_LAND - 1.0) / 0.8)
        pulse = 0.8 + 0.2 * math.sin(t * 3.2)
        msg = "  Tryk på ENTER  "
        y = self.H - 1
        x0 = (self.W - len(msg)) // 2
        for i, ch in enumerate(msg):
            x = x0 + i
            if 0 <= x < self.W:
                c0, f0, b0 = frame[y][x]
                under = avg(f0, b0) if c0 == HALF else b0
                bg = mix(under, (24, 16, 8), 0.75 * a)
                frame[y][x] = (ch, mix(bg, (255, 238, 196), a * pulse), bg)

    def _farewell(self, frame, t, t_exit):
        """Et lille glimt, hvor fuglen forsvandt."""
        if t_exit is None:
            return
        tau = (t - t_exit) / EXIT_DUR
        if tau < 0.8 or tau > 1.25:
            return
        x, y = self.exit_path.at(min(1.0, tau ** 1.25))
        ch = "·" if tau < 0.9 else "+" if tau < 1.0 else "*" if tau < 1.12 else "·"
        a = 1 - smooth((tau - 1.1) / 0.15)
        self._put(frame, int(round(x)), int(y // 2), ch, (255, 248, 210), a)

    def _too_small(self):
        W, H = self.W, self.H
        bg = (12, 14, 30)
        frame = [[(" ", bg, bg)] * W for _ in range(H)]
        lines = ["Canary har brug for et større vindue",
                 "(mindst %dx%d, nu %dx%d)" % (MIN_W, MIN_H, W, H)]
        for i, s in enumerate(lines):
            y = H // 2 - 1 + i
            x0 = max(0, (W - len(s)) // 2)
            if 0 <= y < H:
                for j, ch in enumerate(s[:W]):
                    if x0 + j < W:
                        frame[y][x0 + j] = (ch, (255, 220, 120), bg)
        return frame


# ---------------------------------------------------------------- terminal --
def detect_truecolor():
    ct = os.environ.get("COLORTERM", "").lower()
    if "truecolor" in ct or "24bit" in ct:
        return True
    if IS_WIN:
        return True
    if os.environ.get("TERM_PROGRAM") == "Apple_Terminal":
        try:
            import platform
            return int(platform.mac_ver()[0].split(".")[0]) >= 26
        except (ValueError, IndexError):
            return False
    return os.environ.get("TERM", "") not in ("linux", "vt100", "vt220", "ansi")


_CUBE = (0, 95, 135, 175, 215, 255)


def to256(c):
    def idx(v):
        return 0 if v < 48 else 1 if v < 115 else (v - 35) // 40
    ri, gi, bi = idx(c[0]), idx(c[1]), idx(c[2])
    cc = (_CUBE[ri], _CUBE[gi], _CUBE[bi])
    gray = (c[0] + c[1] + c[2]) // 3
    gidx = 0 if gray < 8 else 23 if gray > 238 else (gray - 8) // 10
    gv = 8 + 10 * gidx

    def dist(a):
        return (a[0] - c[0]) ** 2 + (a[1] - c[1]) ** 2 + (a[2] - c[2]) ** 2
    if dist((gv, gv, gv)) < dist(cc):
        return 232 + gidx
    return 16 + 36 * ri + 6 * gi + bi


class Terminal(object):
    def __init__(self, truecolor=True, window=False):
        self.truecolor = truecolor
        self.window = window
        self.out = sys.stdout.buffer
        self._old = None
        self._win = None

    def write(self, s):
        self.out.write(s.encode("utf-8"))

    def flush(self):
        try:
            self.out.flush()
        except (OSError, ValueError):
            pass

    def __enter__(self):
        if IS_WIN:
            self._win_enter()
        else:
            import termios
            self.fd = sys.stdin.fileno()
            self._old = termios.tcgetattr(self.fd)
            new = termios.tcgetattr(self.fd)
            new[3] &= ~(termios.ICANON | termios.ECHO)
            new[6][termios.VMIN] = 0
            new[6][termios.VTIME] = 0
            termios.tcsetattr(self.fd, termios.TCSANOW, new)
        if self.window:
            if IS_WIN and not os.environ.get("WT_SESSION"):
                os.system("mode con: cols=%d lines=%d >NUL 2>&1" % (WANT_W, WANT_H))
            self.write("\x1b[8;%d;%dt" % (WANT_H, WANT_W))
        self.write("\x1b[22;0t\x1b]0;%s\x07" % TITLE)          # gem gammel titel, sæt ny
        self.write("\x1b[?1049h\x1b[?25l\x1b[?7l\x1b[0m\x1b[2J")
        self.flush()
        if self.window:
            time.sleep(0.15)                                  # giv vinduet tid til at ændre størrelse
        return self

    def __exit__(self, *exc):
        self.write("\x1b[0m\x1b[2J\x1b[?7h\x1b[?25h\x1b[?1049l\x1b[23;0t")
        self.flush()
        if IS_WIN:
            self._win_exit()
        elif self._old is not None:
            import termios
            termios.tcsetattr(self.fd, termios.TCSADRAIN, self._old)
        return False

    def _win_enter(self):
        import ctypes
        from ctypes import wintypes
        k32 = ctypes.windll.kernel32
        h = k32.GetStdHandle(-11)
        mode = wintypes.DWORD()
        old_mode = None
        if k32.GetConsoleMode(h, ctypes.byref(mode)):
            old_mode = mode.value
            k32.SetConsoleMode(h, mode.value | 0x0004)        # ENABLE_VIRTUAL_TERMINAL_PROCESSING
        old_cp = k32.GetConsoleOutputCP()
        k32.SetConsoleOutputCP(65001)
        buf = ctypes.create_unicode_buffer(1024)
        k32.GetConsoleTitleW(buf, 1024)
        k32.SetConsoleTitleW(TITLE)
        self._win = (k32, h, old_mode, old_cp, buf.value)

    def _win_exit(self):
        if not self._win:
            return
        k32, h, old_mode, old_cp, title = self._win
        if old_mode is not None:
            k32.SetConsoleMode(h, old_mode)
        if old_cp:
            k32.SetConsoleOutputCP(old_cp)
        k32.SetConsoleTitleW(title)

    def size(self):
        try:
            s = os.get_terminal_size(sys.stdout.fileno())
            return s.columns, s.lines
        except (OSError, ValueError):
            s = shutil.get_terminal_size((100, 30))
            return s.columns, s.lines

    def keys(self):
        """Returnerer en liste af 'enter' / 'quit' for de taster, der er trykket."""
        keys = []
        if IS_WIN:
            import msvcrt
            while msvcrt.kbhit():
                ch = msvcrt.getwch()
                if ch in ("\x00", "\xe0"):
                    msvcrt.getwch()
                elif ch in ("\r", "\n"):
                    keys.append("enter")
                elif ch in ("q", "Q", "\x1b"):
                    keys.append("quit")
                elif ch == "\x03":
                    raise KeyboardInterrupt
            return keys
        import select
        while True:
            r, _, _ = select.select([self.fd], [], [], 0)
            if not r:
                break
            data = os.read(self.fd, 1024)
            if not data:
                break
            if b"\r" in data or b"\n" in data:
                keys.append("enter")
            if data == b"\x1b" or b"q" in data or b"Q" in data:
                keys.append("quit")
        return keys


class Screen(object):
    """Tegner kun de celler, der har ændret sig siden sidste billede."""

    def __init__(self, term):
        self.term = term
        self.prev = None
        self._fg, self._bg = {}, {}

    def reset(self):
        self.prev = None
        self.term.write("\x1b[0m\x1b[2J")

    def _code(self, c, fg):
        cache = self._fg if fg else self._bg
        s = cache.get(c)
        if s is None:
            if self.term.truecolor:
                s = "%s;2;%d;%d;%d" % ("38" if fg else "48", c[0], c[1], c[2])
            else:
                s = "%s;5;%d" % ("38" if fg else "48", to256(c))
            cache[c] = s
        return s

    def present(self, frame):
        prev = self.prev
        out = ["\x1b[?2026h"]
        cf = cb = None
        for y, row in enumerate(frame):
            prow = prev[y] if prev is not None and y < len(prev) else None
            if prow == row:
                continue
            pos = -1
            for x, cell in enumerate(row):
                if prow is not None and prow[x] == cell:
                    continue
                if pos != x:
                    out.append("\x1b[%d;%dH" % (y + 1, x + 1))
                ch, fg, bg = cell
                if ch == HALF and fg == bg:
                    ch = " "
                sgr = []
                if bg != cb:
                    sgr.append(self._code(bg, False))
                    cb = bg
                if ch != " " and fg != cf:
                    sgr.append(self._code(fg, True))
                    cf = fg
                if sgr:
                    out.append("\x1b[" + ";".join(sgr) + "m")
                out.append(ch)
                pos = x + 1
        out.append("\x1b[?2026l")
        self.term.write("".join(out))
        self.term.flush()
        self.prev = frame


# ------------------------------------------------------ nyt terminalvindue --
def open_new_window(extra):
    """Starter scriptet igen i et nyt terminalvindue med titlen Canary."""
    script = os.path.abspath(__file__)
    py = sys.executable or ("python" if IS_WIN else "python3")
    if IS_WIN:
        if os.path.basename(py).lower() == "pythonw.exe":
            alt = os.path.join(os.path.dirname(py), "python.exe")
            if os.path.exists(alt):
                py = alt
        try:
            subprocess.Popen([py, script, "--here", "--window"] + extra,
                             creationflags=getattr(subprocess, "CREATE_NEW_CONSOLE", 0x10))
            return True
        except OSError:
            return False

    cmd = [py, script, "--here", "--window"] + extra
    if sys.platform == "darwin":
        line = "clear; exec " + " ".join(shlex.quote(c) for c in cmd)
        line = line.replace("\\", "\\\\").replace('"', '\\"')
        osa = ["osascript", "-e", 'tell application "Terminal"', "-e", "activate",
               "-e", 'do script "%s"' % line, "-e", "end tell"]
        try:
            return subprocess.run(osa, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                  timeout=20).returncode == 0
        except (OSError, subprocess.SubprocessError):
            return False

    if not (os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY")):
        return False
    geo = "%dx%d" % (WANT_W, WANT_H)
    candidates = []
    if os.environ.get("TERMINAL"):
        candidates.append((os.environ["TERMINAL"], lambda e, c: [e, "-e"] + c))
    candidates += [
        ("gnome-terminal", lambda e, c: [e, "--geometry=" + geo, "--"] + c),
        ("konsole", lambda e, c: [e, "-e"] + c),
        ("xfce4-terminal", lambda e, c: [e, "--title=" + TITLE, "--geometry=" + geo, "-x"] + c),
        ("mate-terminal", lambda e, c: [e, "--title=" + TITLE, "--geometry=" + geo, "-x"] + c),
        ("tilix", lambda e, c: [e, "-t", TITLE, "-e", " ".join(shlex.quote(a) for a in c)]),
        ("terminator", lambda e, c: [e, "-T", TITLE, "-x"] + c),
        ("kitty", lambda e, c: [e, "--title", TITLE] + c),
        ("alacritty", lambda e, c: [e, "--title", TITLE, "-e"] + c),
        ("wezterm", lambda e, c: [e, "start", "--"] + c),
        ("foot", lambda e, c: [e, "--title", TITLE] + c),
        ("x-terminal-emulator", lambda e, c: [e, "-e"] + c),
        ("kgx", lambda e, c: [e, "--"] + c),
        ("xterm", lambda e, c: [e, "-T", TITLE, "-geometry", geo, "-fa", "Monospace",
                                "-fs", "11", "-e"] + c),
    ]
    for name, build in candidates:
        exe = shutil.which(name)
        if not exe:
            continue
        try:
            subprocess.Popen(build(exe, cmd), stdin=subprocess.DEVNULL,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                             start_new_session=True)
            return True
        except OSError:
            continue
    return False


# -------------------------------------------------------------------- main --
def run(args):
    truecolor = (not args.c256) and detect_truecolor()
    scene = Scene(ascii_bird=args.ascii)
    with Terminal(truecolor, args.window) as term:
        screen = Screen(term)
        t0 = time.monotonic()
        nxt = t0
        size = None
        t_exit = None
        while True:
            t = (time.monotonic() - t0) * args.speed
            for k in term.keys():
                if k == "quit":
                    return
                if k == "enter" and t_exit is None and t >= T_LAND + 0.3:
                    t_exit = t
            ws = term.size()
            if ws != size:
                size = ws
                scene.layout(*ws)
                screen.reset()
            screen.present(scene.render(t, t_exit))
            if t_exit is not None and t > t_exit + EXIT_DUR + 1.3:
                return
            nxt += 1.0 / FPS
            delay = nxt - time.monotonic()
            if delay > 0:
                time.sleep(delay)
            else:
                nxt = time.monotonic()


def main(argv=None):
    ap = argparse.ArgumentParser(
        prog="canary.py",
        description="Canary - en animeret kanariefugl i terminalen.")
    ap.add_argument("--here", action="store_true",
                    help="kør i det nuværende terminalvindue i stedet for at åbne et nyt")
    ap.add_argument("--ascii", action="store_true",
                    help="tegn fuglen med ASCII-tegn i stedet for farveblokke")
    ap.add_argument("--256", dest="c256", action="store_true",
                    help="brug 256 farver i stedet for truecolor")
    ap.add_argument("--window", action="store_true", help=argparse.SUPPRESS)
    ap.add_argument("--speed", type=float, default=1.0, help=argparse.SUPPRESS)
    args = ap.parse_args(argv)

    if not args.here:
        extra = (["--ascii"] if args.ascii else []) + (["--256"] if args.c256 else [])
        if open_new_window(extra):
            print("Canary flyver ud i et nyt terminalvindue ...  (brug --here for at køre her)")
            return 0
    if not (sys.stdin.isatty() and sys.stdout.isatty()):
        print("Canary skal køres i en terminal.", file=sys.stderr)
        return 1
    try:
        run(args)
    except KeyboardInterrupt:
        pass
    return 0


if __name__ == "__main__":
    sys.exit(main())
