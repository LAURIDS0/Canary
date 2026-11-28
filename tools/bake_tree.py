"""Bager det realistiske træ (en OBJ på 80 MB og en million trekanter) om til en lille fil til spillet.

Brug:  python tools/bake_tree.py <model.obj> <ud.bin>

Resultatet (`src/world/tree.bin`) har tre detaljeniveauer (LOD), som spillet vælger imellem efter
afstand:

* LOD 0 (tæt på):   stamme, grene og kviste let forenklet, og hvert 3. blad (lidt større)
* LOD 1 (mellem):   stamme og grene groft, ingen kviste, hvert 6. blad (større)
* LOD 2 (langt væk): kun stamme og de tykkeste grene, og lidt over hundrede store bladkort

Bladene er enkeltsidede ark med mange trekanter pr. blad. Hvert blad bliver til ét kort med fire hjørner (en
spids oval: rod, to sider, spids), som får farve, orientering og størrelse fra det oprindelige blad.
Stamme og grene forenkles ved at lægge hjørner i samme celle sammen (vertex clustering).

Filformat (little endian):  "TRE1", antal LOD (u32), og for hvert LOD: antal hjørner (u32), antal indekser (u32),
derefter hjørnerne (20 bytes: f32 x y z, i8 nx ny nz flex, u8 r g b 0) og indekserne (u32).
"""
import struct
import sys

import numpy as np


# ------------------------------------------------------------------------------------ indlæsning --
def read_obj(path):
    verts, objs, cur = [], {}, None
    with open(path, 'r') as f:
        for line in f:
            c = line[:2]
            if c == 'v ':
                verts.append(line[2:].split())
            elif c == 'o ':
                cur = line.split()[1]
                objs[cur] = []
            elif c == 'f ':
                # "v/vt/vn": kun hjørnenummeret bruges; firkanter deles i trekanter
                idx = [int(t.split('/')[0]) - 1 for t in line.split()[1:]]
                for k in range(1, len(idx) - 1):
                    objs[cur].append((idx[0], idx[k], idx[k + 1]))
    return np.array(verts, dtype=np.float64), {k: np.array(v, dtype=np.int64) for k, v in objs.items()}


# ---------------------------------------------------------------------------------- forenkling --
def cluster(V, F, cell):
    """Lægger hjørner i samme celle sammen. Returnerer nye hjørner og trekanter (uden ubrugte og dobbelte)."""
    q = np.floor(V / cell).astype(np.int64)
    q -= q.min(0)
    k = q.max(0) + 1
    key = (q[:, 0] * k[1] + q[:, 1]) * k[2] + q[:, 2]
    _, inv = np.unique(key, return_inverse=True)
    n = inv.max() + 1
    cnt = np.bincount(inv, minlength=n)
    nv = np.stack([np.bincount(inv, V[:, d], minlength=n) / cnt for d in range(3)], 1)
    f = inv[F]
    ok = (f[:, 0] != f[:, 1]) & (f[:, 1] != f[:, 2]) & (f[:, 0] != f[:, 2])
    f = f[ok]
    _, first = np.unique(np.sort(f, axis=1), axis=0, return_index=True)
    f = f[np.sort(first)]
    used, inv2 = np.unique(f, return_inverse=True)
    return nv[used], inv2.reshape(-1, 3)


def normals(V, F):
    a, b, c = V[F[:, 0]], V[F[:, 1]], V[F[:, 2]]
    fn = np.cross(b - a, c - a)  # længden er arealet: større trekanter vejer mere
    n = np.zeros_like(V)
    for k in range(3):
        np.add.at(n, F[:, k], fn)
    l = np.linalg.norm(n, axis=1, keepdims=True)
    return n / np.maximum(l, 1e-12)


def hashf(p):
    """Billig tilfældighed 0..1 ud fra en position (til farvevariation i barken)."""
    h = np.sin(p @ np.array([127.1, 311.7, 74.7])) * 43758.5453
    return h - np.floor(h)


def wood(V, F, cell, scale_color=1.0):
    nv, nf = cluster(V, F, cell)
    nrm = normals(nv, nf)
    # barkfarve: mørk brungrå, lysere og varmere på de tynde grene (højt oppe), lidt variation
    t = np.clip(nv[:, 1] / 8.0, 0, 1)
    jit = hashf(np.floor(nv * 6.0))
    col = np.stack([0.13 + 0.10 * t + 0.05 * jit, 0.10 + 0.08 * t + 0.04 * jit, 0.075 + 0.05 * t + 0.03 * jit], 1) * scale_color
    return nv, nf, nrm, col, np.zeros(len(nv))


# ------------------------------------------------------------------------------------------ blade --
def components(F, nverts):
    """Sammenhængende stykker (hvert blad er et) ud fra trekanternes fælles hjørner."""
    lab = np.arange(nverts)
    while True:
        m = lab[F].min(1)
        new = lab.copy()
        for k in range(3):
            np.minimum.at(new, F[:, k], m)
        new = new[new]  # spring
        if (new == lab).all():
            return lab
        lab = new


def leaves(V, F):
    lab = components(F, len(V))
    fl = lab[F[:, 0]]
    ids, finv = np.unique(fl, return_inverse=True)
    out = []
    # saml hjørnerne pr. blad
    order = np.argsort(finv, kind='stable')
    bounds = np.searchsorted(finv[order], np.arange(len(ids) + 1))
    Fo = F[order]
    for i in range(len(ids)):
        tri = Fo[bounds[i]:bounds[i + 1]]
        pts = V[np.unique(tri)]
        c = pts.mean(0)
        u, s, vt = np.linalg.svd(pts - c, full_matrices=False)
        a = vt[0]  # den lange retning
        b = vt[1]  # bredden
        pa = (pts - c) @ a
        pb = (pts - c) @ b
        out.append((c, a, b, pa.min(), pa.max(), pb.min(), pb.max()))
    return out


def leaf_cards(L, keep, grow, crown_c, crown_r, rng):
    """Et kort pr. bevaret blad: rod, side, spids, side. Returnerer hjørner, trekanter, normaler, farver, flex."""
    Vs, Fs, Ns, Cs, Fx = [], [], [], [], []
    for n, i in enumerate(keep):
        c, a, b, a0, a1, b0, b1 = L[i]
        # roden skal sidde mod stilken: bladets lange akse peger fra rod til spids (retning ud af træet)
        if np.dot(a, c - crown_c) < 0:
            a = -a
            a0, a1 = -a1, -a0
        length = (a1 - a0) * grow
        width = (b1 - b0) * grow
        mid = c + a * (a0 + a1) * 0.5 + b * (b0 + b1) * 0.5
        base = mid - a * length * 0.5
        tip = mid + a * length * 0.5
        left = mid - a * length * 0.12 - b * width * 0.5
        right = mid - a * length * 0.12 + b * width * 0.5
        k = len(Vs) * 4
        Vs += [base, left, tip, right]
        Fs += [(k, k + 1, k + 3), (k + 1, k + 2, k + 3)]
        nrm = np.cross(a, b)
        nrm /= max(np.linalg.norm(nrm), 1e-9)
        if np.dot(nrm, c - crown_c) < 0:
            nrm = -nrm  # bladets forside vender ud af træet
        # kroneflade: normalen blandes med retningen væk fra midten, så kronen lyser som en samlet kugle
        out = (c - crown_c) / max(np.linalg.norm(c - crown_c), 1e-9)
        nrm = nrm * 0.45 + out * 0.55
        nrm /= np.linalg.norm(nrm)
        Ns += [nrm] * 4
        # farve: tilfældig nuance mørk-grøn til lys gulgrøn, indre blade mørkere (ao), øverste lysere
        r = np.linalg.norm(c - crown_c) / crown_r
        ao = 0.58 + 0.42 * np.clip(r, 0, 1) ** 0.8
        t = rng.random() ** 1.6
        dark, mid_c, light = np.array([0.045, 0.16, 0.028]), np.array([0.11, 0.27, 0.045]), np.array([0.30, 0.40, 0.07])
        col = dark + (mid_c - dark) * min(t * 2, 1) + (light - mid_c) * max(t * 2 - 1, 0)
        col = col * (0.85 + 0.30 * np.clip((c[1] - crown_c[1]) / crown_r * 0.5 + 0.5, 0, 1)) * ao * 1.15
        Cs += [col] * 4
        Fx += [0.35, 0.7, 1.0, 0.7]
    return np.array(Vs), np.array(Fs), np.array(Ns), np.array(Cs), np.array(Fx)


# ------------------------------------------------------------------------------------------ skriv --
def pack(parts):
    V = np.concatenate([p[0] for p in parts])
    off = np.cumsum([0] + [len(p[0]) for p in parts])
    F = np.concatenate([p[1] + o for p, o in zip(parts, off)])
    N = np.concatenate([p[2] for p in parts])
    C = np.concatenate([p[3] for p in parts])
    X = np.concatenate([p[4] for p in parts])
    rec = np.zeros(len(V), dtype=[('p', '<f4', 3), ('n', 'i1', 4), ('c', 'u1', 4)])
    rec['p'] = V
    rec['n'][:, :3] = np.round(np.clip(N, -1, 1) * 127)
    rec['n'][:, 3] = np.round(np.clip(X, 0, 1) * 127)
    rec['c'][:, :3] = np.round(np.clip(C, 0, 1) * 255)
    return rec, F.astype('<u4')


def main():
    src, dst = sys.argv[1], sys.argv[2]
    V, objs = read_obj(src)
    print('hjørner', len(V), {k: len(v) for k, v in objs.items()})
    # y er op. Roden går lidt under 0 (ned i jorden), så bunden af stammen sidder fast
    L = leaves(V, objs['Tree_Leaves'])
    print('blade', len(L))
    cs = np.array([l[0] for l in L])
    crown_c = cs.mean(0)
    crown_r = np.linalg.norm(cs - crown_c, axis=1).max()
    print('krone', crown_c, crown_r)
    rng = np.random.default_rng(7)
    shuffle = rng.permutation(len(L))

    trunk_branch = np.concatenate([objs['Tree_Trunk'], objs['Tree_Branches']])
    twigs = objs['Tree_Twigs']
    lods = []
    # (celle for stamme/grene, celle for kviste eller None, andel blade, bladvækst)
    for cell_w, cell_t, frac in [(0.04, 0.07, 0.35), (0.10, None, 1 / 6), (0.25, None, 1 / 60)]:
        parts = [wood(V, trunk_branch, cell_w)]
        if cell_t:
            parts.append(wood(V, twigs, cell_t, 1.15))
        keep = shuffle[:int(len(L) * frac)]
        grow = np.sqrt(1.0 / frac) * 1.05
        parts.append(leaf_cards(L, keep, grow, crown_c, crown_r, np.random.default_rng(11)))
        rec, F = pack(parts)
        print('LOD: hjørner', len(rec), 'trekanter', len(F), '(blade', len(keep), ')')
        lods.append((rec, F))
    with open(dst, 'wb') as f:
        f.write(b'TRE1')
        f.write(struct.pack('<I', len(lods)))
        for rec, F in lods:
            f.write(struct.pack('<II', len(rec), F.size))
            f.write(rec.tobytes())
            f.write(F.tobytes())
    print('skrevet', dst)


if __name__ == '__main__':
    main()
