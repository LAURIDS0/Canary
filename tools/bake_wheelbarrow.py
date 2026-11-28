"""Bager trillebøren (OBJ fra Blender) om til en lille fil til spillet.

Brug:  python tools/bake_wheelbarrow.py <model.obj> <ud.bin>

Modellen er opdelt i to dele, fordi hjulet skal kunne dreje rundt om akslen:
  * del 0: bæret, stellet, ben, håndtag, aksel og møtrikker (står stille i forhold til hinanden)
  * del 1: dæk, fælg, nav, bolte og ventil (drejer)
Hver del forenkles let (hjørner i samme celle lægges sammen, normaler regnes igen) og får farve og glans pr. materiale
(modellens egen materialefil har kun en hvid pladsholder).

Desuden regnes ud, hvad spillet skal bruge til at lægge jord og vand i bæret og til at sætte den på jorden:
bærets indre tværsnit (24 stråler fra midten) i 24 højder med areal og rumfang, hjulets akse og radius, hvor benene
rører jorden, og hvor håndtagene sidder.

Filformat (little endian): "WBR1", 2 dele (antal hjørner u32, antal indekser u32, hjørner à 20 bytes: f32 x y z,
i8 nx ny nz glans, u8 r g b 0, og indekser u32), antal tal (u32) og tallene som f32:
  akse(3) hjulradius fodhjul(3) fodL(3) fodR(3) greb(3) læbe(3) kant-y  bærmidte(x z)  K
  K gange (højde, areal, rumfang)   K gange 24 radier
"""
import struct
import sys

import numpy as np

sys.path.insert(0, __file__.rsplit('tools', 1)[0] + 'tools')
from bake_tree import cluster, normals  # noqa: E402

STATIC = ['Wheelbarrow_Tray', 'Wheelbarrow_TrayRim_mesh', 'Wheelbarrow_Frame_L_mesh', 'Wheelbarrow_Frame_R_mesh',
          'Wheelbarrow_Leg_L_mesh', 'Wheelbarrow_Leg_R_mesh', 'Wheelbarrow_FrontStay_L_mesh', 'Wheelbarrow_FrontStay_R_mesh',
          'Wheelbarrow_CrossBar_Front_mesh', 'Wheelbarrow_CrossBar_Rear_mesh', 'Wheelbarrow_LegBrace_mesh', 'Wheelbarrow_Hardware',
          'Wheelbarrow_Grip_L', 'Wheelbarrow_Grip_R', 'Wheelbarrow_Axle', 'Wheelbarrow_AxleNut_L', 'Wheelbarrow_AxleNut_R']
WHEEL = ['Wheelbarrow_Tire', 'Wheelbarrow_Rim', 'Wheelbarrow_Hub', 'Wheelbarrow_RimBolts', 'Wheelbarrow_Valve']

# materiale: (farve, glans 0..1, celle til forenkling i meter)
LOOK = {
    'WB_GreenPaint': ((0.10, 0.40, 0.13), 0.75, 0.0),
    'WB_FrameMetal': ((0.065, 0.065, 0.075), 0.5, 0.0),
    'WB_GripRubber': ((0.025, 0.025, 0.03), 0.2, 0.002),
    'WB_RimPaint': ((0.68, 0.16, 0.06), 0.75, 0.0015),
    'WB_Steel': ((0.55, 0.56, 0.58), 1.0, 0.0012),
    'WB_TireRubber': ((0.035, 0.035, 0.04), 0.15, 0.003),
}


def read(path):
    verts, groups, cur, mat = [], {}, None, None
    with open(path) as f:
        for line in f:
            c = line[:2]
            if c == 'v ':
                verts.append(line[2:].split())
            elif c == 'o ':
                cur = line.split()[1]
            elif line.startswith('usemtl'):
                mat = line.split()[1]
            elif c == 'f ':
                idx = [int(t.split('/')[0]) - 1 for t in line.split()[1:]]
                g = groups.setdefault((cur, mat), [])
                for k in range(1, len(idx) - 1):
                    g.append((idx[0], idx[k], idx[k + 1]))
    return np.array(verts, dtype=np.float64), {k: np.array(v, dtype=np.int64) for k, v in groups.items()}


def part(V, groups, names):
    """Samler de nævnte objekter til én mesh: hjørner, trekanter, normaler, farver (rgb + glans)."""
    Vs, Fs, Ns, Cs, off = [], [], [], [], 0
    for (obj, mat), F in groups.items():
        if obj not in names:
            continue
        col, gloss, cell = LOOK[mat]
        used, inv = np.unique(F, return_inverse=True)
        v, f = V[used], inv.reshape(-1, 3)
        if cell > 0:
            v, f = cluster(v, f, cell)
        n = normals(v, f)
        Vs.append(v); Fs.append(f + off); Ns.append(n)
        Cs.append(np.tile(np.array([*col, gloss]), (len(v), 1)))
        off += len(v)
    return np.concatenate(Vs), np.concatenate(Fs), np.concatenate(Ns), np.concatenate(Cs)


def pack(v, f, n, c):
    rec = np.zeros(len(v), dtype=[('p', '<f4', 3), ('n', 'i1', 4), ('c', 'u1', 4)])
    rec['p'] = v
    rec['n'][:, :3] = np.round(np.clip(n, -1, 1) * 127)
    rec['n'][:, 3] = np.round(np.clip(c[:, 3], 0, 1) * 127)
    rec['c'][:, :3] = np.round(np.clip(c[:, :3], 0, 1) * 255)
    return rec.tobytes(), f.astype('<u4').tobytes(), len(v), f.size


def slice_polygon(tris, y, centre, rays=24):
    """Skæringen mellem bæret og vandret plan i højden y: afstanden fra midten til bæret i `rays` retninger."""
    segs = []
    for a, b, c in tris:
        pts = []
        for p, q in ((a, b), (b, c), (c, a)):
            if (p[1] - y) * (q[1] - y) < 0:
                t = (y - p[1]) / (q[1] - p[1])
                pts.append((p[0] + t * (q[0] - p[0]), p[2] + t * (q[2] - p[2])))
        if len(pts) == 2:
            segs.append(pts)
    segs = np.array(segs)
    out = []
    for j in range(rays):
        th = 2 * np.pi * j / rays
        d = np.array([np.cos(th), np.sin(th)])
        best = 0.0
        if len(segs):
            p0 = segs[:, 0, :] - centre
            e = segs[:, 1, :] - segs[:, 0, :]
            # p0 + s*e = t*d  ->  løs for (s, t)
            den = e[:, 0] * d[1] - e[:, 1] * d[0]
            ok = np.abs(den) > 1e-12
            s = np.where(ok, (d[0] * p0[:, 1] - d[1] * p0[:, 0]) / np.where(ok, den, 1), -1)
            # t = (p0 + s e) . d
            t = (p0[:, 0] + s * e[:, 0]) * d[0] + (p0[:, 1] + s * e[:, 1]) * d[1]
            hit = ok & (s >= 0) & (s <= 1) & (t > 0)
            if hit.any():
                best = t[hit].min()  # den inderste flade, hvis bæret har tykkelse
        out.append(best)
    return np.array(out)


def main():
    src, dst = sys.argv[1], sys.argv[2]
    V, groups = read(src)
    p0 = part(V, groups, STATIC)
    p1 = part(V, groups, WHEEL)
    print('del 0: hjørner', len(p0[0]), 'trekanter', len(p0[1]), '| del 1: hjørner', len(p1[0]), 'trekanter', len(p1[1]))

    # bærets indre tværsnit
    tray = groups[('Wheelbarrow_Tray', 'WB_GreenPaint')]
    T = V[tray]
    y_lo, y_hi = T[:, :, 1].min() + 0.003, T[:, :, 1].max() - 0.003
    top = slice_polygon(T, y_hi, np.array([0.0, 0.0]))
    # midten: gennemsnit af den øverste kontur
    pts = np.array([[r * np.cos(2 * np.pi * j / 24), r * np.sin(2 * np.pi * j / 24)] for j, r in enumerate(top)])
    centre = pts.mean(0)
    K = 24
    levels = np.linspace(y_lo, y_hi, K)
    radii, areas = [], []
    for y in levels:
        r = slice_polygon(T, y, centre)
        radii.append(r)
        areas.append(0.5 * np.sin(2 * np.pi / 24) * (r * np.roll(r, -1)).sum())
    areas = np.array(areas)
    vol = np.concatenate([[0], np.cumsum(0.5 * (areas[1:] + areas[:-1]) * np.diff(levels))])
    print('bærets midte (x z)', centre, 'rumfang til kanten', round(vol[-1] * 1000, 1), 'liter, areal foroven', round(areas[-1], 3), 'm2')

    # kontaktpunkter
    def foot(name):
        v = V[np.unique(groups[(name, 'WB_FrameMetal')])]
        low = v[v[:, 1] < 0.01]
        return low.mean(0)
    foot_l, foot_r = foot('Wheelbarrow_Leg_L_mesh'), foot('Wheelbarrow_Leg_R_mesh')
    axle = np.array([0.55, 0.2, 0.0])
    grips = np.concatenate([V[np.unique(groups[('Wheelbarrow_Grip_L', 'WB_GripRubber')])], V[np.unique(groups[('Wheelbarrow_Grip_R', 'WB_GripRubber')])]])
    grip = grips.mean(0)
    rim_y = float(T[:, :, 1].max())
    lip = np.array([float(T[:, :, 0].max()), rim_y, 0.0])
    print('fødder', foot_l, foot_r, 'greb', grip, 'læbe', lip)
    nums = [*axle, 0.2, 0.55, 0.0, 0.0, *foot_l, *foot_r, *grip, *lip, rim_y, centre[0], centre[1], K]
    for k in range(K):
        nums += [levels[k], areas[k], vol[k]]
    for k in range(K):
        nums += list(radii[k])
    with open(dst, 'wb') as f:
        f.write(b'WBR1')
        for p in (p0, p1):
            vb, ib, nv, ni = pack(*p)
            f.write(struct.pack('<II', nv, ni))
            f.write(vb)
            f.write(ib)
        f.write(struct.pack('<I', len(nums)))
        f.write(np.array(nums, dtype='<f4').tobytes())
    print('skrevet', dst)


if __name__ == '__main__':
    main()
