#!/usr/bin/env python3
"""Bambu Studio's purge ("flushing") volume calculation, ported from its source.

Source: Bambu Studio 02.09.02.62
  src/libslic3r/FlushVolCalc.cpp       colour formula and limits
  src/libslic3r/FlushVolPredictor.cpp  measured colour tables, Delta E 2000, material pairs
  src/slic3r/GUI/WipeTowerDialog.cpp   CalcFlushingVolumes (builds the matrix)
  src/slic3r/GUI/Plater.cpp            get_min_flush_volumes (the per-filament minimum)
  src/slic3r/Utils/ColorSpaceConvert.cpp RGB2HSV
  resources/flush/*                    the data files read below

Usage: purge_volumes.py <flush data dir> '#RRGGBB' '#RRGGBB' ... [--ids GFA01,GFA00,...] [--min 110] [--dataset 0]
"""
import json, math, sys
import numpy as np
from pathlib import Path

MIN_FLUSH_FROM_SUPPORT = 700   # g_min_flush_volume_from_support
FLUSH_TO_SUPPORT = 230         # g_flush_volume_to_support
MAX_FLUSH = 900                # g_max_flush_volume

def hex_rgba(s):
    s = s.lstrip('#')
    r, g, b = int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16)
    a = int(s[6:8], 16) if len(s) >= 8 else 255
    return r, g, b, a

# ---- colour science (FlushVolPredictor.cpp, ColorSpaceConvert.cpp) ----
def rgb2lab(r, g, b):
    def gamma(x):
        return ((x + 0.055) / 1.055) ** 2.4 if x > 0.04045 else x / 12.92
    R, G, B = (gamma(c / 255.0) * 100 for c in (r, g, b))
    x = 0.412453 * R + 0.357580 * G + 0.180423 * B
    y = 0.212671 * R + 0.715160 * G + 0.072169 * B
    z = 0.019334 * R + 0.119193 * G + 0.950227 * B
    f = lambda t: t ** (1 / 3) if t > 0.008856 else 7.787 * t + 0.137931
    xn, yn, zn = f(x / 95.0489), f(y / 100), f(z / 108.8840)
    return 116 * yn - 16, 500 * (xn - yn), 200 * (yn - zn)

def delta_e2000(lab1, lab2):
    l1, a1, b1 = lab1; l2, a2, b2 = lab2
    p25 = 25 ** 7
    cm = (math.hypot(a1, b1) + math.hypot(a2, b2)) / 2
    G = 0.5 * (1 - math.sqrt(cm ** 7 / (cm ** 7 + p25)))
    pa1, pa2 = (1 + G) * a1, (1 + G) * a2
    pc1, pc2 = math.hypot(pa1, b1), math.hypot(pa2, b2)
    ph = lambda a, b: 0 if a == 0 and b == 0 else (math.atan2(b, a) % (2 * math.pi))
    ph1, ph2 = ph(pa1, b1), ph(pa2, b2)
    dL, dC = l2 - l1, pc2 - pc1
    if pc1 * pc2 == 0:
        dH = 0
    else:
        dh = ph2 - ph1
        if dh < -math.pi: dh += 2 * math.pi
        elif dh > math.pi: dh -= 2 * math.pi
        dH = 2 * math.sqrt(pc1 * pc2) * math.sin(dh / 2)
    Lm, Cm = (l1 + l2) / 2, (pc1 + pc2) / 2
    hs = ph1 + ph2
    if pc1 * pc2 == 0: Hm = hs
    elif abs(ph1 - ph2) <= math.pi: Hm = hs / 2
    else: Hm = (hs + 2 * math.pi) / 2 if hs < 2 * math.pi else (hs - 2 * math.pi) / 2
    r = math.radians
    T = 1 - 0.17 * math.cos(Hm - r(30)) + 0.24 * math.cos(2 * Hm) + 0.32 * math.cos(3 * Hm + r(6)) - 0.2 * math.cos(4 * Hm - r(63))
    dth = r(30) * math.exp(-((Hm - r(275)) / r(25)) ** 2)
    RC = 2 * math.sqrt(Cm ** 7 / (Cm ** 7 + p25))
    SL = 1 + 0.015 * (Lm - 50) ** 2 / math.sqrt(20 + (Lm - 50) ** 2)
    SC, SH = 1 + 0.045 * Cm, 1 + 0.015 * Cm * T
    RT = -math.sin(2 * dth) * RC
    return math.sqrt((dL / SL) ** 2 + (dC / SC) ** 2 + (dH / SH) ** 2 + RT * (dC / SC) * (dH / SH))

# Bambu does this arithmetic in 32-bit floats. Matching that matters at the edges
# (for example two colours with the same luminance), so mirror it with numpy.float32.
F = np.float32

def rgb2hsv(r, g, b):
    r, g, b = F(r), F(g), F(b)
    cmax, cmin = max(r, g, b), min(r, g, b); d = F(cmax - cmin)
    if abs(d) < 0.001: h = F(0)
    elif cmax == r: h = F(60) * F(math.fmod(F((g - b) / d), 6.0))   # C fmod keeps the sign
    elif cmax == g: h = F(60) * F(F((b - r) / d) + F(2))
    else: h = F(60) * F(F((r - g) / d) + F(4))
    s = F(0) if abs(cmax) < 0.001 else F(d / cmax)
    return F(h), s, cmax

def lum(r, g, b):
    """get_luminance: double arithmetic on its float arguments, returned as float."""
    return F(float(r) * 0.3 + float(g) * 0.59 + float(b) * 0.11)

def to_rad(deg):
    return F(float(F(F(deg) / F(180))) * math.pi)

# ---- measured data (resources/flush) ----
class Table:
    """A measured colour-to-colour table: the nearest listed colours within Delta E 5 decide."""
    def __init__(self, path):
        self.ok, self.colors, self.map = False, [], {}
        try:
            lines = Path(path).read_text().split('\n')
        except OSError:
            return
        self.colors = [hex_rgba(c)[:3] for c in lines[1].split()]
        for ln in lines[3:]:
            p = ln.split()
            if len(p) == 3:
                self.map[(hex_rgba(p[0])[:3], hex_rgba(p[1])[:3])] = float(p[2])
        self.ok = True
    def predict(self, src, dst):
        if not self.ok: return None
        near = lambda c: next((k for k in self.colors if delta_e2000(rgb2lab(*k), rgb2lab(*c)) <= 5.0), None)
        a, b = near(src), near(dst)
        return self.map.get((a, b)) if a and b else None

def load_data(flush_dir):
    d = Path(flush_dir)
    tables = {0: Table(d / 'flush_data_standard.txt'), 1: Table(d / 'flush_data_dual_standard.txt'),
              2: Table(d / 'flush_data_dual_highflow.txt')}
    pairs = {}
    try:
        for p in json.loads((d / 'flush_data_material_pair.json').read_text()).get('pairs', []):
            pairs[(p['from'], p['to'])] = float(p['purge'])
    except OSError:
        pass
    return tables, pairs

# ---- FlushVolCalc.cpp ----
def calc_flush_vol_rgb(src, dst, dataset, tables):
    if dataset == 0:
        v = tables[0].predict(src, dst)
        if v is not None:
            return int(v)
    sf = [F(F(c) / F(255)) for c in src]; df = [F(F(c) / F(255)) for c in dst]
    h1, s1, v1 = rgb2hsv(*sf); h2, s2, v2 = rgb2hsv(*df)
    a1, a2 = to_rad(h1), to_rad(h2)
    dx = F(F(np.cos(a1) * s1 * v1) - F(np.cos(a2) * s2 * v2))
    dy = F(F(np.sin(a1) * s1 * v1) - F(np.sin(a2) * s2 * v2))
    hs_dist = min(F(1.2), F(np.sqrt(F(dx * dx + dy * dy))))
    fl, tl = lum(*sf), lum(*df)
    if tl >= fl:
        lumi_flush = F(F(np.power(F(tl - fl), F(0.7))) * F(560))
    else:
        lumi_flush = F(F(fl - tl) * F(80))
        hs_dist = min(F(0.67 * float(v2) + 0.33 * float(v1)), hs_dist)
    hs_flush = F(F(230) * hs_dist)
    c = np.cos(to_rad(120))
    v = F(np.sqrt(F(hs_flush * hs_flush + lumi_flush * lumi_flush - F(F(2) * hs_flush * lumi_flush) * c)))
    return int(max(v, F(60)))   # the C++ returns int, truncating

def calc_flush_vol(src_id, dst_id, src, dst, min_flush, dataset, tables, pairs, max_flush=MAX_FLUSH):
    sr, sg, sb, sa = src; dr, dg, db, da = dst
    if sa == 0: sr = sg = sb = 255          # transparent counts as white
    if da == 0: dr = dg = db = 255
    v = tables[dataset].predict((sr, sg, sb), (dr, dg, db)) if dataset != 0 else None
    if v is None:
        v = calc_flush_vol_rgb((sr, sg, sb), (dr, dg, db), dataset, tables)
        # (Bambu's 1.3x "dark to light" boost only applies to datasets 1 and 2)
        # Bambu compares 0-255 values against 0-1 thresholds here, so in practice the boost only
        # applies when going to black. Mirrored as written.
        if dataset != 0 and lum(sr, sg, sb) > F(180) / F(255) and lum(dr, dg, db) < F(75) / F(255):
            v = F(float(v) * 1.3)  # Bambu multiplies in double
        v = F(F(v) + F(min_flush))
    predicted = min(int(v), max_flush)
    measured = pairs.get((src_id, dst_id))
    if measured is not None:
        return min(max(predicted, int(measured)), max_flush)
    return predicted

def min_flush_volume(nozzle_volume, filament_diameter=1.75, retract_length=0):
    """get_min_flush_volumes: the nozzle's volume less what a long retraction on cut already removed."""
    return int(nozzle_volume - math.pi * filament_diameter ** 2 / 4 * retract_length)

def flush_matrix(colours, ids, mins, dataset, tables, pairs, is_support=None, multiplier=1.0):
    n = len(colours); is_support = is_support or [False] * n
    out = []
    for i in range(n):
        for j in range(n):
            if i == j:
                out.append(0); continue
            if is_support[j]:
                v = FLUSH_TO_SUPPORT
            else:
                v = calc_flush_vol(ids[i], ids[j], hex_rgba(colours[i]), hex_rgba(colours[j]), mins[i], dataset, tables, pairs)
                if is_support[i]:
                    v = max(MIN_FLUSH_FROM_SUPPORT, v)
            out.append(v * multiplier)
    return out

if __name__ == '__main__':
    args = sys.argv[1:]
    flush_dir = args.pop(0)
    opt = lambda name, default: args[args.index(name) + 1] if name in args else default
    colours = [a for a in args if a.startswith('#')]
    ids = opt('--ids', ','.join([''] * len(colours))).split(',')
    m = int(opt('--min', '110')); ds = int(opt('--dataset', '0'))
    tables, pairs = load_data(flush_dir)
    mat = flush_matrix(colours, ids, [m] * len(colours), ds, tables, pairs)
    n = len(colours)
    for i in range(n):
        print(colours[i], [int(x) for x in mat[i * n:(i + 1) * n]])
