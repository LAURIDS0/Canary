"""Laver en rigtig ø (en højdemodel) om til `island.cmap`, som spillet læser i stedet for den lavede ø.

Brug:
    python tools/prepare_island.py <højdemodel> [--out island.cmap] [--pixel-m 1.0] [--sea 0] [--scale 8] [--range 0:120]
                                    [--crop x0,y0,x1,y1] [--vexag 1.0] [--preview preview.png]

Højdemodellen kan være:
  * `.asc`   ESRI ASCII grid (har cellestørrelse og "nodata" i hovedet)
  * `.tif`   GeoTIFF med 32 bit kommatal eller 16 bit hele tal (pixelstørrelsen læses fra filen, hvis den står der)
  * `.png`   16 bit gråtoner (sort = laveste, hvid = højeste; giv `--range lavest:højest` i meter)
  * `.npy`   en numpy-matrix med højder i meter

Tallene:
  --pixel-m  hvor mange meter hver pixel er i virkeligheden (hvis filen ikke selv fortæller det)
  --sea      hvilken højde havet har i filen (næsten altid 0; højdemodeller har typisk 0 eller "nodata" over vand)
  --scale    hvor mange virkelige meter der går på én meter i spillet. Spillets verden er 160 x 160 m, så en ø på 1,5 km skal
             have scale 10. Er den ikke angivet, vælges den, så øen fylder ca. 140 m. Højderne skaleres lige så meget, så
             bakkerne beholder deres hældning (`--vexag 1.5` gør dem 50 % højere). Højeste punkt over havet må højst være
             ca. 22 m i spillet; ellers presses højderne ned, og du får besked.
  --crop     et udsnit af filen i pixels (x0,y0,x1,y1), hvis du kun vil bruge en del

Resultatet er 1600 x 1600 punkter på de 160 m (10 cm imellem). Havet får en blød skråning ud fra kysten (højdemodeller ved
ikke, hvor dybt det er), så der er en rigtig strand, lavt vand og så dybere hav.
"""
import argparse
import struct
import sys

import numpy as np
from PIL import Image

GAME_SIZE = 160.0
SEA = 8.0          # havets højde i spillet (skal passe til SEA i world_gpu.rs)
GRID = 1600
MAX_RELIEF = 21.5  # højeste land over havet i spillet (renderen ser ikke højere)


def read_asc(path):
    head = {}
    with open(path) as f:
        for _ in range(6):
            pos = f.tell()
            line = f.readline()
            k, v = line.split()[:2]
            if k.lower() in ('ncols', 'nrows', 'xllcorner', 'yllcorner', 'xllcenter', 'yllcenter', 'cellsize', 'nodata_value'):
                head[k.lower()] = float(v)
            else:
                f.seek(pos)
                break
        data = np.loadtxt(f, dtype=np.float32)
    nodata = head.get('nodata_value', -9999.0)
    data[data == nodata] = np.nan
    return data, head.get('cellsize')


def read_tif(path):
    img = Image.open(path)
    pixel = None
    try:
        tags = img.tag_v2
        if 33550 in tags:  # ModelPixelScaleTag
            pixel = float(tags[33550][0])
    except Exception:
        pass
    data = np.array(img, dtype=np.float32)
    data[data < -1e30] = np.nan
    data[data == -9999.0] = np.nan
    return data, pixel


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('input')
    ap.add_argument('--out', default='island.cmap')
    ap.add_argument('--pixel-m', type=float)
    ap.add_argument('--sea', type=float, default=0.0)
    ap.add_argument('--scale', type=float)
    ap.add_argument('--vexag', type=float, default=1.0)
    ap.add_argument('--range', help='lavest:højest i meter (til 16 bit png)')
    ap.add_argument('--crop')
    ap.add_argument('--preview', default='island_preview.png')
    a = ap.parse_args()

    low = a.input.lower()
    pixel = None
    if low.endswith('.asc'):
        h, pixel = read_asc(a.input)
    elif low.endswith('.npy'):
        h = np.load(a.input).astype(np.float32)
    elif low.endswith(('.tif', '.tiff')):
        h, pixel = read_tif(a.input)
    elif low.endswith('.png'):
        raw = np.array(Image.open(a.input), dtype=np.float32)
        if raw.ndim == 3:
            raw = raw[:, :, 0]
        if not a.range:
            sys.exit('En png har ingen højder i sig: giv --range lavest:højest (meter)')
        lo, hi = map(float, a.range.split(':'))
        h = lo + (raw / (65535.0 if raw.max() > 255 else 255.0)) * (hi - lo)
    else:
        sys.exit('Ukendt filtype (brug .asc, .tif, .png eller .npy)')
    if a.pixel_m:
        pixel = a.pixel_m
    if not pixel:
        sys.exit('Jeg ved ikke, hvor stor en pixel er: giv --pixel-m (meter pr. pixel)')
    if pixel < 0.01:  # grader i stedet for meter
        pixel = pixel * 111320.0 * 0.55
        print('pixelstørrelsen så ud som grader; regnet om til ca.', round(pixel, 1), 'm (giv --pixel-m for at rette)')
    if a.crop:
        x0, y0, x1, y1 = map(int, a.crop.split(','))
        h = h[y0:y1, x0:x1]
    print('kort:', h.shape[1], 'x', h.shape[0], 'pixels,', round(h.shape[1] * pixel), 'x', round(h.shape[0] * pixel), 'm')

    water = np.isnan(h) | (h <= a.sea + 0.01)
    land = np.where(water, 0.0, h - a.sea)
    extent = max(h.shape[0], h.shape[1]) * pixel
    scale = a.scale or max(extent / 140.0, 1.0)
    vs = a.vexag / scale
    top = float(land.max()) * vs
    if top > MAX_RELIEF:
        print(f'højeste punkt ville blive {top:.0f} m over havet i spillet; presses ned til {MAX_RELIEF} m (brug en større --scale for at beholde hældningerne)')
        vs *= MAX_RELIEF / top
    print(f'skala 1:{scale:.1f} (1 m i spillet = {scale:.1f} m i virkeligheden), højeste punkt {float(land.max()) * vs:.1f} m over havet')

    # ind i spillets net: øen lægges midt i verdenen, og resten er hav
    game_px = pixel / scale                       # meter i spillet pr. kortets pixel
    gh, gw = h.shape[0] * game_px, h.shape[1] * game_px
    if max(gh, gw) > GAME_SIZE - 6:
        sys.exit(f'øen fylder {max(gw, gh):.0f} m i spillet, og verdenen er {GAME_SIZE:.0f}: brug en større --scale')
    cell = GAME_SIZE / GRID
    out_land = np.zeros((GRID, GRID), dtype=np.float32)
    out_wet = np.ones((GRID, GRID), dtype=np.float32)
    ox, oz = (GAME_SIZE - gw) / 2, (GAME_SIZE - gh) / 2
    # kortets højde (land) og "er det land" (0..1) glattes, når de lægges i det finere net
    land_img = Image.fromarray(land.astype(np.float32))
    mask_img = Image.fromarray((~water).astype(np.float32))
    w_px, h_px = max(1, round(gw / cell)), max(1, round(gh / cell))
    li = np.array(land_img.resize((w_px, h_px), Image.BICUBIC), dtype=np.float32) * vs
    mi = np.array(mask_img.resize((w_px, h_px), Image.BILINEAR), dtype=np.float32)
    x0, z0 = round(ox / cell), round(oz / cell)
    out_land[z0:z0 + h_px, x0:x0 + w_px] = np.maximum(li, 0)
    out_wet[z0:z0 + h_px, x0:x0 + w_px] = 1.0 - (mi > 0.5)
    # er der land? (så er havbunden ikke med)
    is_land = out_wet < 0.5

    # afstand fra land (kædeafstand i to omgange) til havbundens skråning
    dist = np.where(is_land, 0.0, 1e9).astype(np.float32)
    r2 = np.float32(1.4142)
    for _ in range(2):
        for i in range(1, GRID):
            dist[i] = np.minimum(dist[i], dist[i - 1] + 1)
            dist[i, 1:] = np.minimum(dist[i, 1:], dist[i - 1, :-1] + r2)
            dist[i, :-1] = np.minimum(dist[i, :-1], dist[i - 1, 1:] + r2)
        for j in range(1, GRID):
            dist[:, j] = np.minimum(dist[:, j], dist[:, j - 1] + 1)
        for i in range(GRID - 2, -1, -1):
            dist[i] = np.minimum(dist[i], dist[i + 1] + 1)
            dist[i, 1:] = np.minimum(dist[i, 1:], dist[i + 1, :-1] + r2)
            dist[i, :-1] = np.minimum(dist[i, :-1], dist[i + 1, 1:] + r2)
        for j in range(GRID - 2, -1, -1):
            dist[:, j] = np.minimum(dist[:, j], dist[:, j + 1] + 1)
    d_m = dist * cell
    # havbund: stejl lige ved kysten (strand), så fladere ud til en dyb bund
    depth = 0.55 * np.sqrt(d_m * 4.0) + 0.02 * d_m
    depth = np.minimum(depth, 7.5)
    height = np.where(is_land, SEA + np.maximum(out_land, 0.05), SEA - 0.05 - depth).astype(np.float32)
    with open(a.out, 'wb') as f:
        f.write(b'CMAP')
        f.write(struct.pack('<I', GRID))
        f.write(b'\0' * 8)
        f.write(height.astype('<f4').tobytes())
    print('skrevet', a.out, f'({GRID} x {GRID} punkter, {GAME_SIZE:.0f} x {GAME_SIZE:.0f} m)')

    # et billede til at se på: land i grønt/brunt efter højde, hav i blåt efter dybde
    t = np.clip((height - SEA) / MAX_RELIEF, 0, 1)
    img = np.zeros((GRID, GRID, 3), dtype=np.float32)
    img[..., 0] = 0.25 + 0.6 * t
    img[..., 1] = 0.45 + 0.4 * t
    img[..., 2] = 0.20 + 0.5 * t
    sea = height <= SEA
    d = np.clip((SEA - height) / 7.5, 0, 1)
    img[sea] = np.stack([0.1 - 0.08 * d, 0.45 - 0.3 * d, 0.7 - 0.35 * d], -1)[sea]
    Image.fromarray((img * 255).astype(np.uint8)).resize((800, 800)).save(a.preview)
    print('forhåndsvisning:', a.preview)


if __name__ == '__main__':
    main()
