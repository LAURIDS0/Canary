"""Bager det realistiske træ (en OBJ på 80 MB og en million trekanter) om til en lille fil til spillet.

Brug:  python tools/bake_tree.py <model.obj> <ud.bin>

Resultatet (`src/world/tree.bin`) har tre detaljeniveauer (LOD), som spillet vælger imellem efter
afstand:

* LOD 0 (tæt på):   stamme, grene og kviste forenklet lidt, og ca. hvert 4,5. blad (foldede, lidt større)
* LOD 1 (mellem):   stamme og grene groft, ingen kviste, hvert 7. blad (større, to trekanter pr. blad)
* LOD 2 (langt):    grove grene og hvert 16. blad
* LOD 3 (langt væk): kun stamme og de tykkeste grene, og over tusind store bladkort

Hvert blad bliver til ét kort: en foldet firkant på seks hjørner (LOD 0 og 1) eller to trekanter (LOD 2), som får
farve, orientering og størrelse fra det oprindelige blad. Selve bladets form (spids oval med nerver og en lidt takket
kant) tegnes af spillets shader ud fra kortets UV, så kanten bliver blød og bladene ser ud som blade og ikke som skår.
Stamme og grene forenkles ved at lægge hjørner i samme celle sammen (vertex clustering).

Hvert hjørne får desuden en bagt "himmelsynlighed" (ambient occlusion): hvor meget løv der ligger mellem hjørnet og
himlen, så kronen er mørk indeni og lys udenpå, og stammen er mørk under kronen.

Filformat (little endian):  "TRE2", antal LOD (u32), og for hvert LOD: antal hjørner (u32), antal indekser (u32),
derefter hjørnerne (24 bytes: f32 x y z, i8 nx ny nz flex, u8 r g b ao, u8 u v tilfældig 0) og indekserne (u32).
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


def axis_dirs(nv, nf, nrm):
    """Retningen stammen eller grenen løber i ved hvert hjørne. På et rør er normalerne ens langs røret og skifter rundt om det,
    så retningen er den, normalerne skifter mindst i: den mindste egenvektor af normalernes spredning i hjørnets nabolag."""
    n = len(nv)
    cov = np.zeros((n, 3, 3))
    outer = nrm[:, :, None] * nrm[:, None, :]
    cnt = np.zeros(n)
    for a, b in ((0, 1), (1, 2), (2, 0)):
        for i, j in ((a, b), (b, a)):
            np.add.at(cov, nf[:, i], outer[nf[:, j]])
            np.add.at(cnt, nf[:, i], 1.0)
    cov += outer * 1.0
    # nabolaget udvides to ringe: gennemsnit med naboerne endnu en gang
    for _ in range(2):
        acc = cov.copy()
        for a, b in ((0, 1), (1, 2), (2, 0)):
            for i, j in ((a, b), (b, a)):
                np.add.at(acc, nf[:, i], cov[nf[:, j]])
        cov = acc / np.maximum(acc.trace(axis1=1, axis2=2)[:, None, None], 1e-9)
    w, vec = np.linalg.eigh(cov)
    d = vec[:, :, 0]  # mindste egenvektor
    d[d[:, 1] < 0] *= -1  # opad
    return d


def wood(V, F, cell, scale_color=1.0):
    nv, nf = cluster(V, F, cell)
    nrm = normals(nv, nf)
    dirs = axis_dirs(nv, nf, nrm)
    # barkfarve: mørk brungrå, lysere og varmere på de tynde grene (højt oppe), lidt variation
    t = np.clip(nv[:, 1] / 8.0, 0, 1)
    jit = hashf(np.floor(nv * 6.0))
    col = np.stack([0.15 + 0.10 * t + 0.05 * jit, 0.115 + 0.08 * t + 0.04 * jit, 0.085 + 0.05 * t + 0.03 * jit], 1) * scale_color
    uv = np.zeros((len(nv), 3))
    uv[:, 0] = dirs[:, 0] * 0.5 + 0.5  # retningen (x, z) pakkes i UV; y følger af, at den er opad
    uv[:, 1] = dirs[:, 2] * 0.5 + 0.5
    return dict(v=nv, f=nf, n=nrm, c=col, flex=np.zeros(len(nv)), uv=uv)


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


PALETTE = np.array([[0.050, 0.19, 0.030], [0.125, 0.32, 0.050], [0.32, 0.46, 0.085]])  # mørk, mellem, lys


def leaf_cards(L, keep, grow, crown_c, crown_r, rng, folded):
    """Et kort pr. bevaret blad. `folded`: seks hjørner (en fold langs nerven, spidsen hænger), ellers fire.
    Returnerer en ordbog med hjørner, trekanter, normaler, farver, flex og UV (u, v, tilfældigt tal pr. blad)."""
    Vs, Fs, Ns, Cs, Fx, UVs = [], [], [], [], [], []
    up = np.array([0.0, 1.0, 0.0])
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
        nrm = np.cross(a, b)
        nrm /= max(np.linalg.norm(nrm), 1e-9)
        if np.dot(nrm, c - crown_c) < 0:
            nrm = -nrm  # bladets forside vender ud af træet
            b = -b
        rr = rng.random()
        k = len(Vs)
        if folded:
            fold = 0.16 * width
            droop = 0.10 * length
            for row in (0.0, 1.0):
                for col in (-1.0, 0.0, 1.0):
                    p = base + a * length * row + b * col * width * 0.5
                    p = p + nrm * (fold * (1.0 - abs(col)) * (0.5 + 0.5 * row)) * 1.0
                    p = p - nrm * droop * row * row * 0.6 - up * droop * row * row
                    Vs.append(p)
                    UVs.append((0.5 + 0.5 * col, row, rr))
                    # normalen svinger ud til siderne over folden
                    Ns.append(nrm - b * col * 0.35)
            Fs += [(k, k + 1, k + 4), (k, k + 4, k + 3), (k + 1, k + 2, k + 5), (k + 1, k + 5, k + 4)]
            nv = 6
        else:
            for row in (0.0, 1.0):
                for col in (-1.0, 1.0):
                    Vs.append(base + a * length * row + b * col * width * 0.5)
                    UVs.append((0.5 + 0.5 * col, row, rr))
                    Ns.append(nrm)
            Fs += [(k, k + 1, k + 3), (k, k + 3, k + 2)]
            nv = 4
        # kroneflade: normalen blandes med retningen væk fra midten, så kronen lyser som en samlet kugle
        out = (c - crown_c) / max(np.linalg.norm(c - crown_c), 1e-9)
        for j in range(k, k + nv):
            m = Ns[j] * 0.5 + out * 0.5
            Ns[j] = m / np.linalg.norm(m)
        # farve: tilfældig nuance mørk-grøn til lys gulgrøn; de øverste og yderste blade er lysere
        r = np.linalg.norm(c - crown_c) / crown_r
        t = rng.random() ** 1.5
        col = PALETTE[0] + (PALETTE[1] - PALETTE[0]) * min(t * 2, 1) + (PALETTE[2] - PALETTE[1]) * max(t * 2 - 1, 0)
        col = col * (0.85 + 0.30 * np.clip((c[1] - crown_c[1]) / crown_r * 0.5 + 0.5, 0, 1)) * (0.90 + 0.25 * np.clip(r, 0, 1))
        Cs += [col] * nv
        Fx += [0.3, 0.5, 0.3, 1.0, 1.0, 1.0][:nv] if folded else [0.35, 0.35, 1.0, 1.0]
    return dict(v=np.array(Vs), f=np.array(Fs), n=np.array(Ns), c=np.array(Cs), flex=np.array(Fx), uv=np.array(UVs))


# ------------------------------------------------------------------------ himmelsynlighed (ao) --
class Canopy:
    """Løvets tæthed i et gitter (blade pr. kubikmeter), og en måde at spørge, hvor meget der er mellem et punkt og himlen."""

    def __init__(self, L, cell=0.3):
        c = np.array([l[0] for l in L])
        area = np.array([max((l[4] - l[3]) * (l[6] - l[5]) * 0.6, 1e-6) for l in L])
        self.lo = c.min(0) - 1.0
        self.cell = cell
        dims = np.ceil((c.max(0) + 1.0 - self.lo) / cell).astype(int) + 1
        grid = np.zeros(dims)
        ij = np.floor((c - self.lo) / cell).astype(int)
        np.add.at(grid, (ij[:, 0], ij[:, 1], ij[:, 2]), area)
        # bladareal pr. volumen, halveret fordi et blad i tilfældig retning kun skygger for ca. halvdelen af sit areal
        self.k = grid / cell ** 3 * 0.5
        # lidt udglatning (bladene sidder ikke i cellens midte)
        for ax in range(3):
            self.k = 0.25 * np.roll(self.k, 1, ax) + 0.5 * self.k + 0.25 * np.roll(self.k, -1, ax)
        rng = np.random.default_rng(3)
        # retninger: mest opad (himlen), og lidt til siderne
        d = rng.normal(size=(40, 3))
        d /= np.linalg.norm(d, axis=1, keepdims=True)
        d[:, 1] = np.abs(d[:, 1]) * 0.8 + 0.25
        self.dirs = d / np.linalg.norm(d, axis=1, keepdims=True)

    def visibility(self, P, N, steps=26, step=0.28):
        vis = np.zeros(len(P))
        wsum = np.zeros(len(P))
        for d in self.dirs:
            tau = np.zeros(len(P))
            for s in range(1, steps):
                p = P + N * 0.15 + d * (s * step)
                ij = np.floor((p - self.lo) / self.cell).astype(int)
                ok = ((ij >= 0) & (ij < np.array(self.k.shape))).all(1)
                ij = np.clip(ij, 0, np.array(self.k.shape) - 1)
                tau += np.where(ok, self.k[ij[:, 0], ij[:, 1], ij[:, 2]], 0.0) * step
            w = np.maximum(N @ d, 0.0) + 0.3
            vis += np.exp(-tau * 1.6) * w
            wsum += w
        return vis / wsum


# ------------------------------------------------------------------------------------------ skriv --
def finish(parts, canopy):
    """Samler delene til én mesh og bager himmelsynligheden pr. hjørne."""
    V = np.concatenate([p['v'] for p in parts])
    off = np.cumsum([0] + [len(p['v']) for p in parts])
    F = np.concatenate([p['f'] + o for p, o in zip(parts, off)])
    N = np.concatenate([p['n'] for p in parts])
    C = np.concatenate([p['c'] for p in parts])
    X = np.concatenate([p['flex'] for p in parts])
    UV = np.concatenate([p['uv'] for p in parts])
    AO = np.zeros(len(V))
    for s in range(0, len(V), 40000):
        AO[s:s + 40000] = canopy.visibility(V[s:s + 40000], N[s:s + 40000])
    AO = np.clip(0.10 + 0.95 * AO ** 0.9, 0.05, 1.0)
    rec = np.zeros(len(V), dtype=[('p', '<f4', 3), ('n', 'i1', 4), ('c', 'u1', 4), ('uv', 'u1', 4)])
    rec['p'] = V
    rec['n'][:, :3] = np.round(np.clip(N, -1, 1) * 127)
    rec['n'][:, 3] = np.round(np.clip(X, 0, 1) * 127)
    rec['c'][:, :3] = np.round(np.clip(C, 0, 1) * 255)
    rec['c'][:, 3] = np.round(AO * 255)
    rec['uv'][:, 0] = np.round(np.clip(UV[:, 0], 0, 1) * 255)
    rec['uv'][:, 1] = np.round(np.clip(UV[:, 1], 0, 1) * 255)
    rec['uv'][:, 2] = np.round(np.clip(UV[:, 2], 0, 1) * 255)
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
    ln = np.array([l[4] - l[3] for l in L])
    wd = np.array([l[6] - l[5] for l in L])
    print('krone', crown_c, crown_r, 'blad (længde, bredde) median', np.median(ln), np.median(wd))
    rng = np.random.default_rng(7)
    shuffle = rng.permutation(len(L))
    canopy = Canopy(L)

    trunk, branches = objs['Tree_Trunk'], objs['Tree_Branches']
    twigs = objs['Tree_Twigs']
    lods = []
    # (celle for stamme/grene, celle for kviste eller None, andel blade, bladvækst, foldede blade)
    # (celle for stamme/grene, celle for kviste eller None, andel blade, foldede blade, hvor stor en del af kronens flade bladene dækker:
    # dækker de flere gange, koster det pixels, og meget af det ses aldrig)
    for cell_k, cell_w, cell_t, frac, folded, cover in [(0.011, 0.03, 0.06, 0.22, True, 0.95), (0.04, 0.08, None, 1 / 7, False, 0.8), (0.09, 0.15, None, 1 / 16, False, 0.7), (0.18, 0.25, None, 1 / 55, False, 0.6)]:
        parts = [wood(V, trunk, cell_k), wood(V, branches, cell_w)]
        if cell_t:
            parts.append(wood(V, twigs, cell_t, 1.15))
        keep = shuffle[:int(len(L) * frac)]
        grow = np.sqrt(1.0 / frac) * cover
        parts.append(leaf_cards(L, keep, grow, crown_c, crown_r, np.random.default_rng(11), folded))
        rec, F = finish(parts, canopy)
        print('LOD: hjørner', len(rec), 'trekanter', len(F), '(blade', len(keep), ')')
        lods.append((rec, F))
    with open(dst, 'wb') as f:
        f.write(b'TRE2')
        f.write(struct.pack('<I', len(lods)))
        for rec, F in lods:
            f.write(struct.pack('<II', len(rec), F.size))
            f.write(rec.tobytes())
            f.write(F.tobytes())
    print('skrevet', dst)


if __name__ == '__main__':
    main()
