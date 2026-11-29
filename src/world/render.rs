//! TEGNING AF VERDENEN: himmel, landskab og vand, de løse korn og skovlen.
//!
//! * Landskabet og vandet tegnes af ÉN fragment-shader, der følger en synsstråle for hver pixel hen
//!   over højdekortet (som lå på grafikkortet i forvejen, og som 100 x 100 meter af det ellers ville
//!   være alt for stort til et net af trekanter). Hver stråle tager store skridt over åbent terræn og
//!   små skridt tæt på jorden; rammer den jorden, farves punktet af materialet med finkornet
//!   struktur (tre størrelser korn, der blandes til en jævn farve langt væk), skygge fra solen,
//!   mørkere hulninger og dis. Rammer den havets højde først, er det vand: bunden skinner igennem,
//!   dybere vand er mørkere, himlen spejler sig, solen glimter, og der er skum ved bredden.
//!   Så huller og dynger bliver præcise, uanset hvor tæt man er på.
//! * De løse korn tegnes som ét "punkt" hver, som vertex-shaderen gør til en firkant af passende
//!   størrelse, og som fragment-shaderen former og belyser som en kugle. Ledige korn ligger uden
//!   for billedet.
//! * Skovlen (`shovel.rs`) tegnes til sidst oven på alt, med jorden på bladet som små korn.

use std::ffi::c_void;

use crate::engine::base::gl::*;
use crate::engine::base::math::{Mat4, Vec3};
use crate::engine::sim::world_gpu::{FINE_CELL, FINE_COUNT, FX, FZ, RADIUS_MAX, RADIUS_MIN, SEA, TERRAIN_SIZE};

use super::barrow::Barrow;
use super::grass::Grass;
use super::shovel::{Shovel, LOAD_SPRITES};
use super::trees::Trees;

/// Retningen lyset kommer fra (i verden): solen står lavt nok til, at hulninger og dynger kaster skygger.
const LIGHT: Vec3 = Vec3::new(0.6, 0.5, 0.5);

/// Retningen mod solen (den står fast).
pub fn sun() -> Vec3 {
    LIGHT.normalized()
}

/// Skovlen (og dens last) set fra kameraet: matrix fra modellen til kameraet, og lastens små korn.
pub struct Held<'a> {
    pub model: Mat4,
    pub sprites: &'a [f32],
    /// Retningen op i verden set fra kameraet, og hvor snavset bladet er (med jordens farve).
    pub up: Vec3,
    pub dirt: f32,
    pub dirt_color: [f32; 3],
}

/// Et materiales udseende: to grundfarver, farven på de mørke korn og hvor stor en andel de er.
pub fn material_look(m: usize) -> ([f32; 3], [f32; 3], [f32; 3], f32) {
    let l = &LOOKS[m.min(LOOK_COUNT - 1)];
    (l.a, l.b, l.dark, l.dark_fraction)
}

/// Et materiales gennemsnitsfarve (til jord der sidder fast på skovlen).
pub fn material_color(m: usize) -> [f32; 3] {
    let l = &LOOKS[m.min(LOOK_COUNT - 1)];
    [0, 1, 2].map(|i| (l.a[i] + l.b[i]) * 0.5 * 0.9)
}

/// Hvordan et materiales korn ser ud: to grundfarver (hvert korn får en nuance imellem), en farve
/// til de mørke korn og hvor stor en andel de er.
struct Look {
    a: [f32; 3],
    b: [f32; 3],
    dark: [f32; 3],
    dark_fraction: f32,
}

/// Antal udseender: de fem materialer, græs (nummer 5, kun oven på jord) og vand (nummer 6, kun dråber).
const LOOK_COUNT: usize = 7;

/// Udseendet for hvert materiale (sten, jord, sand, grus, ler, græs).
const LOOKS: [Look; LOOK_COUNT] = [
    Look { a: [0.42, 0.43, 0.46], b: [0.62, 0.62, 0.60], dark: [0.25, 0.26, 0.28], dark_fraction: 0.20 }, // sten
    Look { a: [0.22, 0.14, 0.09], b: [0.36, 0.24, 0.15], dark: [0.12, 0.08, 0.05], dark_fraction: 0.15 }, // jord
    Look { a: [0.66, 0.52, 0.30], b: [0.90, 0.77, 0.52], dark: [0.45, 0.35, 0.22], dark_fraction: 0.07 }, // sand
    Look { a: [0.48, 0.46, 0.44], b: [0.74, 0.70, 0.64], dark: [0.28, 0.27, 0.27], dark_fraction: 0.20 }, // grus
    Look { a: [0.58, 0.30, 0.20], b: [0.72, 0.40, 0.26], dark: [0.38, 0.18, 0.12], dark_fraction: 0.10 }, // ler
    Look { a: [0.13, 0.25, 0.05], b: [0.30, 0.42, 0.11], dark: [0.07, 0.13, 0.03], dark_fraction: 0.30 }, // græs
    Look { a: [0.28, 0.48, 0.62], b: [0.60, 0.78, 0.90], dark: [0.15, 0.30, 0.42], dark_fraction: 0.20 }, // vand
];

/// De største korns størrelse i underlagets overflade (meter) for hvert materiale. Overfladen
/// blander tre størrelser (1, ca. 1/2 og ca. 1/5 af denne), så der er både store og små korn.
const GRAIN_SIZE: [f32; LOOK_COUNT] = [0.025, 0.006, 0.0035, 0.014, 0.0018, 0.0070, 0.002];

// ----------------------------------------------------------------------- shadere --
/// Fælles vertex-shader til hele-skærmen-tegning (en stor trekant uden data).
const FULLSCREEN_VS: &str = "#version 330 core
out vec2 uv;
void main() {
    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    uv = p;
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
";

/// Himlen (bruges både til selve himlen og til spejlingen i vandet): blå foroven, lys ved horisonten,
/// skyer og en sol. Kræver, at `sun` (retningen til solen) og `time` findes.
const SKY_FN: &str = "
float shash(vec2 p) {
    p = fract(p * vec2(0.3183099, 0.3678794) + 0.1);
    p *= 17.0;
    return fract(p.x * p.y * (p.x + p.y));
}
float snoise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(shash(i), shash(i + vec2(1, 0)), f.x), mix(shash(i + vec2(0, 1)), shash(i + vec2(1, 1)), f.x), f.y);
}
float sfbm(vec2 p) {
    float a = 0.5, s = 0.0;
    for (int k = 0; k < 5; k++) { s += a * snoise(p); p = p * 2.07 + 11.3; a *= 0.5; }
    return s;
}
vec3 sky(vec3 d) {
    vec3 horizon = vec3(0.66, 0.77, 0.90);
    vec3 zenith = vec3(0.13, 0.33, 0.72);
    vec3 c = d.y > 0.0 ? mix(horizon, zenith, pow(d.y, 0.45)) : horizon;
    // skyer: støj på et fladt lag højt oppe, tættere og tyndere mod horisonten
    if (d.y > 0.01) {
        vec2 cp = d.xz / (d.y + 0.12) * 1.1 + vec2(time * 0.012, time * 0.006);
        float cl = smoothstep(0.50, 0.78, sfbm(cp));
        float lit = 0.80 + 0.2 * smoothstep(0.0, 0.5, d.y);
        c = mix(c, vec3(lit) * vec3(1.0, 0.99, 0.97), cl * 0.9 * smoothstep(0.01, 0.2, d.y));
    }
    float s = max(dot(d, normalize(sun)), 0.0);
    c += vec3(1.0, 0.90, 0.70) * (pow(s, 800.0) * 8.0 + pow(s, 14.0) * 0.28);
    return c;
}
";

const SKY_FS: &str = "#version 330 core
in vec2 uv;
uniform mat4 proj;
uniform mat4 inv_rot;            // fra kameraets retning til verdens retning
uniform vec3 sun;
uniform float time;
out vec4 color;
@SKY@
void main() {
    vec2 ndc = uv * 2.0 - 1.0;
    vec3 d = normalize((inv_rot * vec4(normalize(vec3(ndc.x / proj[0][0], ndc.y / proj[1][1], -1.0)), 0.0)).xyz);
    color = vec4(sky(d), 1.0);
}
";

/// Landskab og vand: for hver pixel følges en stråle hen over højdekortet (se øverst i filen).
const TERRAIN_FS: &str = "#version 430 core
layout(std430, binding = 0) readonly buffer Terr { uint tu[]; };
in vec2 uv;
uniform mat4 view;
uniform mat4 proj;
uniform mat4 inv_rot;
uniform vec3 eye;
uniform vec3 sun;
uniform float time;
uniform float pixel_angle;       // hvor stor vinkel en pixel dækker (radianer)
uniform vec3 col_a[6];
uniform vec3 col_b[6];
uniform vec3 col_dark[6];
uniform float dark_fraction[6];
uniform float grain_size[6];
uniform sampler2D tree_shade;             // skyggerne fra trækronerne (0 = ingen, 1 = fuld skygge)
const int FX = @FX@;
const int FZ = @FZ@;
const int NF = @NF@;
const float FINE = @FINE@;
const float SEA = @SEA@;
const float SIZE = @SIZE@;
const float HMAX = SEA + 24.0;            // højere end noget land
const float DEEP = SEA - 6.0;             // havbunden uden for verdenen
out vec4 color;
@SKY@

// ---- højdekortet ----
float hgt(vec2 xz) {                      // nærmeste søjle (til de mange skridt)
    if (xz.x < 0.0 || xz.y < 0.0 || xz.x >= SIZE || xz.y >= SIZE) return DEEP;
    ivec2 c = ivec2(xz / FINE);
    return float(tu[c.y * FX + c.x]) * 1e-6;
}
float hbil(vec2 xz) {                     // blød højde (til normaler og kanter)
    vec2 f = xz / FINE - 0.5;
    ivec2 i0 = ivec2(floor(f));
    vec2 t = f - vec2(i0);
    ivec2 lo = clamp(i0, ivec2(0), ivec2(FX - 1, FZ - 1)), hi = clamp(i0 + 1, ivec2(0), ivec2(FX - 1, FZ - 1));
    float a = mix(float(tu[lo.y * FX + lo.x]), float(tu[lo.y * FX + hi.x]), t.x);
    float b = mix(float(tu[hi.y * FX + lo.x]), float(tu[hi.y * FX + hi.x]), t.x);
    return mix(a, b, t.y) * 1e-6;
}

// ---- støj til kornene ----
float hash3(vec3 p) {
    p = fract(p * 0.3183099 + 0.1);
    p *= 17.0;
    return fract(p.x * p.y * p.z * (p.x + p.y + p.z));
}
float vnoise(vec3 p) {
    vec3 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(mix(hash3(i), hash3(i + vec3(1, 0, 0)), f.x), mix(hash3(i + vec3(0, 1, 0)), hash3(i + vec3(1, 1, 0)), f.x), f.y),
               mix(mix(hash3(i + vec3(0, 0, 1)), hash3(i + vec3(1, 0, 1)), f.x), mix(hash3(i + vec3(0, 1, 1)), hash3(i + vec3(1, 1, 1)), f.x), f.y), f.z);
}
// kornenes mønster: ujævnt placerede punkter; (afstand til nærmeste, to tilfældige tal for det korn). `to_centre` er
// vejen hen til kornets midte (i kornets størrelse), som giver kornets hældning: hvert korn lyses som en lille kuppel.
vec3 grains(vec2 p, out vec2 to_centre) {
    vec2 ip = floor(p), fp = fract(p);
    float best = 9.0;
    vec2 id = vec2(0.0);
    to_centre = vec2(0.0);
    for (int y = -1; y <= 1; y++)
        for (int x = -1; x <= 1; x++) {
            vec2 g = vec2(float(x), float(y));
            vec2 o = vec2(hash3(vec3(ip + g, 3.1)), hash3(vec3(ip + g, 7.7)));
            vec2 r = g + o - fp;
            float d = dot(r, r);
            if (d < best) { best = d; id = ip + g; to_centre = r; }
        }
    return vec3(sqrt(best), hash3(vec3(id, 11.0)), hash3(vec3(id, 23.0)));
}

// Materialet øverst i (x, z): slås op i søjlen med lidt tilfældig forskydning, så grænsen mellem to
// materialer bliver ujævn som spredte korn i stedet for firkantede trin.
int cover_at(vec2 xz) {
    vec2 jit = vec2(hash3(vec3(floor(xz / 0.004), 1.0)), hash3(vec3(floor(xz / 0.004), 2.0))) - 0.5;
    ivec2 cc = clamp(ivec2(floor(xz / FINE + jit * (0.032 / FINE))), ivec2(0), ivec2(FX - 1, FZ - 1));
    return int(tu[NF + cc.y * FX + cc.x] & 255u);
}

// Skygge: følg en stråle fra punktet mod solen hen over højdekortet. Rammer den jorden, er punktet i
// skygge; går den lige forbi, er det i halvskygge.
float shadow(vec3 p, vec3 l) {
    float lit = 1.0;
    float t = 0.008;
    for (int k = 0; k < 24; k++) {
        vec3 q = p + l * t;
        if (q.y > HMAX) break;
        lit = min(lit, clamp((q.y - hgt(q.xz)) / (0.10 * t + 0.004), 0.0, 1.0));
        t *= 1.25;
    }
    return lit;
}

// Et materiales overflade i punktet: farven, hvor meget sprækkerne mellem kornene skygger, og kornenes hældning
// (til at lyse hvert korn som en lille kuppel). Tre lag af korn i hver sin størrelse ligger oven på hinanden.
vec3 surface(int m, vec2 uvp, float foot, out float shade_all, out vec2 tilt) {
    float sz = grain_size[m];
    vec3 base = mix(col_a[m], col_b[m], 0.5) * 0.85;
    shade_all = 1.0;
    tilt = vec2(0.0);
    for (int k = 0; k < 3; k++) {
        float detail = 1.0 - smoothstep(0.30, 0.9, foot / sz);
        if (detail > 0.01) {
            vec2 tc;
            vec3 g = grains(uvp / sz + float(k) * 7.3, tc);
            vec3 grain = mix(col_a[m], col_b[m], g.y);
            grain = mix(grain, col_dark[m], step(1.0 - dark_fraction[m], g.z) * 0.8);
            float shade = 1.0 - 0.38 * smoothstep(0.28, 0.70, g.x);   // mørke sprækker mellem kornene
            base = mix(base, grain, detail * (k == 0 ? 0.55 : 0.45));
            shade_all *= mix(1.0, shade, detail);
            // kuppel: normalen hælder væk fra kornets midte, mest ved kanten (store korn tæller mest)
            tilt -= tc * detail * (k == 0 ? 1.0 : (k == 1 ? 0.7 : 0.4)) * smoothstep(0.0, 0.5, g.x + 0.05);
        }
        sz *= 0.45;
    }
    return base;
}

// Farven på jorden i punktet p (uden dis).
vec3 shade_terrain(vec3 p, vec3 rd, float t) {
    float e = max(FINE, 0.0012 * t);
    vec3 n = normalize(vec3(hbil(p.xz - vec2(e, 0)) - hbil(p.xz + vec2(e, 0)), 2.0 * e, hbil(p.xz - vec2(0, e)) - hbil(p.xz + vec2(0, e))));
    int m = clamp(cover_at(p.xz), 0, 5);
    vec3 an = abs(n);
    bool top = an.y >= an.x && an.y >= an.z;
    vec2 uvp = top ? p.xz : (an.x >= an.z ? p.zy : p.xy);
    float foot = t * pixel_angle / max(dot(n, -rd), 0.25);
    float shade_all;
    vec2 tilt;
    vec3 base = surface(m, uvp, foot, shade_all, tilt);

    // stejle sider er blottet klippe: græs og jord glider af, og stenen kommer frem (med sin egen kornstørrelse)
    float rock_w = m == 0 ? 0.0 : smoothstep(0.82, 0.60, n.y) * smoothstep(0.2, 0.5, vnoise(p * 1.7) + 0.35 * (m == 5 ? 0.0 : 1.0));
    if (rock_w > 0.01) {
        float sh2;
        vec2 tilt2;
        vec3 rock = surface(0, uvp, foot, sh2, tilt2);
        rock *= 0.85 + 0.3 * vnoise(p * vec3(3.0, 9.0, 3.0));      // lag og striber i klippen
        base = mix(base, rock, rock_w);
        shade_all = mix(shade_all, sh2, rock_w);
        tilt = mix(tilt, tilt2, rock_w);
    }

    // store, bløde pletter i flere størrelser (7 cm til 10 m), så fladen ikke ser ens ud overalt
    float blotch = 0.88 + 0.24 * (0.6 * vnoise(p * 14.0) + 0.4 * vnoise(p * 3.3));
    float macro = vnoise(p * 0.9) * 0.5 + vnoise(p * 0.11 + 3.0) * 0.5;
    if (m == 5) {
        base = mix(base, base * vec3(1.45, 1.18, 0.55), smoothstep(0.45, 0.8, vnoise(p * 0.15)) * 0.8);   // tørt græs i pletter
        base *= 0.8 + 0.5 * vnoise(p * vec3(1.3, 1.3, 1.3));                                              // lysere og mørkere tuer
        base = mix(base, base * vec3(0.8, 1.15, 0.7), smoothstep(0.35, 0.7, macro) * 0.5);                // saftigt og blåligt grønt i lavninger
        base = mix(base, col_a[1], 0.30);                                                                 // jorden skinner igennem mellem stråene
    } else if (m == 1 || m == 4) {
        base *= mix(0.78, 1.18, macro);                                                                   // fugtig og tør jord i pletter
    } else if (m == 2) {
        // sand: lave, bløde ribber (vinden og bølgerne former den)
        float rip = sin(dot(p.xz, vec2(7.0, 4.0)) + 3.0 * vnoise(p * 2.0)) * 0.5 + 0.5;
        base *= 0.93 + 0.12 * rip;
    }
    base *= shade_all * blotch;
    // vådt nær vandet: mørkere lige over havets højde
    float wet = 1.0 - smoothstep(0.0, 0.45, p.y - SEA);
    base *= mix(1.0, 0.62, wet);

    // kornenes hældning lyser hvert korn for sig (kun på flader der vender opad; græs har sine strå)
    float bump = m == 5 ? 0.0 : (m == 0 || m == 3 ? 0.55 : 0.42);
    vec3 nb = n;
    if (top && bump > 0.0) nb = normalize(n + vec3(tilt.x, 0.0, tilt.y) * bump);

    vec3 L = normalize(sun);
    float lit = dot(n, L) > 0.0 ? shadow(p + n * 0.004, L) : 0.0;
    // under kronerne: bladene lader lidt lys slippe igennem som skiftende pletter
    float ts = texture(tree_shade, p.xz / SIZE).r;
    float gaps = smoothstep(0.40, 0.62, vnoise(vec3(p.xz * 2.3, 5.0)) * 0.65 + vnoise(vec3(p.xz * 6.1, 9.0)) * 0.35);
    lit *= 1.0 - ts * (0.86 - 0.5 * gaps);
    // mørkere i hulninger: er naboerne højere end punktet, er der mindre himmel at se
    float around = 0.0;
    for (int k = 0; k < 4; k++) {
        vec2 d = vec2(k == 0 ? 1.0 : (k == 1 ? -1.0 : 0.0), k == 2 ? 1.0 : (k == 3 ? -1.0 : 0.0));
        around += hgt(p.xz + d * 0.04) + hgt(p.xz + d * 0.10);
    }
    float ao = 1.0 - clamp((around / 8.0 - p.y) * 7.0, 0.0, 0.5);
    vec3 skylight = vec3(0.78, 0.88, 1.0) * 0.50 * ao * (0.6 + 0.4 * nb.y) * (1.0 - 0.38 * ts);
    vec3 sunlight = vec3(1.0, 0.94, 0.84) * 0.95 * max(dot(nb, L), 0.0) * lit;
    vec3 c = base * (skylight + sunlight);
    // vådt og klippe skinner lidt i solen
    float spec = pow(max(dot(reflect(-L, nb), -rd), 0.0), 36.0);
    c += vec3(1.0, 0.95, 0.85) * spec * lit * (0.10 * wet + 0.05 * rock_w);
    return c;
}

// Farven på vandet i punktet p på havets overflade.
vec3 shade_water(vec3 p, vec3 rd, float t) {
    // uden for verdenen bliver bunden dybere og dybere (ellers ville kantens højder trække striber ud i havet)
    float outside = max(max(-p.x, p.x - SIZE), max(-p.z, p.z - SIZE));
    float depth = max(SEA - mix(hbil(p.xz), DEEP, smoothstep(0.0, 12.0, outside)), 0.0);
    // små bølger: lille hældning, der ændrer sig med tiden (og glattes ud langt væk, så det ikke flimrer)
    float amp = 0.05 * (1.0 - smoothstep(20.0, 200.0, t)) + 0.004;
    vec2 w = p.xz;
    vec2 g = vec2(0.0);
    for (int k = 0; k < 3; k++) {
        float f = 1.7 * pow(2.6, float(k));
        vec2 off = vec2(time * 0.35, time * 0.21) * (1.0 + 0.7 * float(k)) * (k == 1 ? -1.0 : 1.0);
        float e = 0.02;
        float c0 = snoise(w * f + off);
        g += vec2(snoise(w * f + off + vec2(e, 0.0)) - c0, snoise(w * f + off + vec2(0.0, e)) - c0) / e * (k == 0 ? 1.0 : 0.6) / f;
    }
    vec3 nw = normalize(vec3(-g.x * amp * 3.0, 1.0, -g.y * amp * 3.0));
    float cosv = clamp(dot(nw, -rd), 0.0, 1.0);
    float fresnel = 0.02 + 0.98 * pow(1.0 - cosv, 5.0);
    vec3 refl = sky(reflect(rd, nw));
    // bunden: materialets farve, dæmpet af dybden (rødt forsvinder først, så vandet ser grønblåt ud)
    int m = outside > 0.0 ? 4 : clamp(cover_at(p.xz), 0, 5);
    vec3 bottom = mix(col_a[m], col_b[m], 0.5) * 0.8;
    vec3 absorb = exp(-depth * vec3(1.10, 0.38, 0.26));
    vec3 deep = vec3(0.015, 0.14, 0.19);
    vec3 refr = mix(deep, bottom * absorb, exp(-depth * 0.55));
    vec3 c = mix(refr, refl, fresnel);
    // solens glimt
    vec3 L = normalize(sun);
    c += vec3(1.0, 0.92, 0.75) * pow(max(dot(reflect(rd, nw), L), 0.0), 600.0) * 6.0;
    // skum ved bredden
    float foam = (1.0 - smoothstep(0.0, 0.14, depth)) * (0.55 + 0.45 * snoise(w * 22.0 + time * 0.8));
    c = mix(c, vec3(0.92, 0.95, 0.97), foam * 0.75);
    return c;
}

void main() {
    vec2 ndc = uv * 2.0 - 1.0;
    vec3 rd = normalize((inv_rot * vec4(normalize(vec3(ndc.x / proj[0][0], ndc.y / proj[1][1], -1.0)), 0.0)).xyz);
    vec3 ro = eye;
    float dxz = length(rd.xz);
    // hvor strålen møder havets overflade (hvis den gør det)
    float tw = (rd.y < -1e-4 && ro.y > SEA) ? (SEA - ro.y) / rd.y : 1e9;
    float tend = min(tw, 700.0);
    float t = 0.03, tprev = t;
    bool hit = false, sky_ray = false, done = false;
    for (int k = 0; k < 280; k++) {
        vec3 p = ro + rd * t;
        if (rd.y > 0.0 && p.y > HMAX) { sky_ray = true; done = true; break; }
        float g = p.y - hgt(p.xz);
        if (g < 0.0) { hit = true; done = true; break; }
        tprev = t;
        // terrænet stiger højst 1,2 pr. meter vandret, så stråler kan tage store skridt, når de er højt oppe
        t += max(g / max(1.2 * dxz - rd.y, 0.25), 0.004 * t + 0.004);
        if (t > tend) { done = true; break; }
    }
    if (sky_ray) discard;
    if (!done) hit = true;                 // strålen gled næsten vandret hen over jorden: tag stedet, hvor den slap op
    vec3 c;
    vec3 pos;
    float dist;
    if (hit) {
        // finpuds: find skæringen mellem det sidste skridt over og det første under jorden
        float lo = tprev, hi = t;
        for (int k = 0; k < 7; k++) {
            float mid = 0.5 * (lo + hi);
            vec3 q = ro + rd * mid;
            if (q.y - hbil(q.xz) < 0.0) hi = mid; else lo = mid;
        }
        dist = hi;
        pos = ro + rd * dist;
        c = shade_terrain(pos, rd, dist);
    } else if (tw < 4000.0) {
        dist = tw;
        pos = ro + rd * dist;
        c = shade_water(pos, rd, dist);
    } else {
        discard;
    }
    // dis: langt væk går alt over i horisontens farve
    vec3 haze = vec3(0.66, 0.77, 0.90);
    c = mix(c, haze, 1.0 - exp(-dist * 0.0028));
    color = vec4(c, 1.0);
    vec4 clip = proj * (view * vec4(pos, 1.0));
    gl_FragDepth = clamp(clip.z / clip.w * 0.5 + 0.5, 0.0, 1.0);
}
";

/// De løse korn: vertex-shaderen placerer punktet og vælger dets størrelse; ledige korn (x > 500)
/// flyttes ud af billedet.
const GRAIN_VS: &str = "#version 330 core
layout(location = 0) in vec3 pos;
layout(location = 1) in float speed;
layout(location = 2) in float material;   // 0..4: sten, jord, sand, grus, ler
layout(location = 3) in float nuance;     // 0..1, kornets egen nuance
uniform mat4 view;
uniform mat4 proj;
uniform float rmin;
uniform float rmax;
uniform float scale;                      // pixels pr. verdensenhed på afstand 1
uniform float own_radius;                 // 1: kornets radius står i fart-pladsen (skovlens korn), 0: efter nuancen
out float v_mat;
out float v_nuance;
out float v_radius;
out vec3 v_view;
void main() {
    vec4 vp = view * vec4(pos, 1.0);
    v_view = vp.xyz;
    v_mat = material;
    v_nuance = nuance;
    float radius = own_radius > 0.5 ? speed : rmin + (rmax - rmin) * nuance * nuance;   // mange små og få store korn
    v_radius = radius;
    if (pos.x > 500.0) {
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);   // uden for billedet
        gl_PointSize = 1.0;
        return;
    }
    gl_Position = proj * vp;
    gl_PointSize = max(2.0, 2.0 * radius * scale / -vp.z);
}
";

const GRAIN_FS: &str = "#version 330 core
in float v_mat;
in float v_nuance;
in float v_radius;
in vec3 v_view;
uniform mat4 proj;
uniform vec3 light;
uniform vec3 col_a[7];
uniform vec3 col_b[7];
uniform vec3 col_dark[7];
uniform float dark_fraction[7];
out vec4 color;
void main() {
    vec2 p = gl_PointCoord * 2.0 - 1.0;
    p.y = -p.y;
    float r2 = dot(p, p);
    if (r2 > 1.0) discard;
    vec3 n = vec3(p, sqrt(1.0 - r2));
    vec4 clip = proj * vec4(v_view + n * v_radius, 1.0);
    gl_FragDepth = (clip.z / clip.w) * 0.5 + 0.5;
    int m = clamp(int(v_mat + 0.5), 0, 6);
    // hvert korn har sin egen nuance; enkelte korn er mørke
    float h = v_nuance;
    float h2 = fract(v_nuance * 7.31 + 0.17);
    vec3 c = mix(col_a[m], col_b[m], h);
    c = mix(c, col_dark[m], step(1.0 - dark_fraction[m], h2) * 0.8);
    float diff = max(dot(n, normalize(light)), 0.0);
    float ao = 0.7 + 0.3 * n.z;
    color = vec4(c * (0.45 + 0.85 * diff) * ao, 1.0);
}
";

// ---------------------------------------------------------------------- tegneren --
pub struct WorldRender {
    gl: Gl,
    c: Gl43,
    sky_prog: u32,
    terrain_prog: u32,
    terrain_buffer: u32,
    grain_prog: u32,
    /// Tom vertex-array (OpenGL kræver én, selv når shaderen ikke bruger data).
    empty_vao: u32,
    /// Vertex-array til kornene (læser direkte fra simulationens buffer).
    grain_vao: u32,
    /// Skovlen, og et vertex-array med plads til de små korn på dens blad.
    shovel: Shovel,
    load_vao: u32,
    load_vbo: u32,
    /// Korn i verdenens koordinater (vanddråber og jord der falder ned i trillebøren).
    world_vao: u32,
    world_vbo: u32,
    /// Skyggekortet fra træerne (en tekstur).
    shade_tex: u32,
    grass: Grass,
    /// Hvor spilleren står og kigger hen (til græsset, der bøjer væk fra fødderne).
    viewer: (Vec3, Vec3),
}

impl WorldRender {
    /// Bygger shaderne og et vertex-array til kornene i `grain_buffer`. `terrain_buffer` er underlaget.
    pub fn new(gl: Gl, c: Gl43, grain_buffer: u32, terrain_buffer: u32) -> Result<WorldRender, String> {
        let constants = |src: &str| {
            src.replace("@SKY@", SKY_FN)
                .replace("@FX@", &FX.to_string())
                .replace("@FZ@", &FZ.to_string())
                .replace("@NF@", &FINE_COUNT.to_string())
                .replace("@FINE@", &format!("{FINE_CELL:e}"))
                .replace("@SEA@", &format!("{SEA:e}"))
                .replace("@SIZE@", &format!("{TERRAIN_SIZE:e}"))
        };
        let mut r = WorldRender {
            gl,
            c,
            sky_prog: compile_program(&gl, FULLSCREEN_VS, &constants(SKY_FS))?,
            terrain_prog: compile_program(&gl, FULLSCREEN_VS, &constants(TERRAIN_FS))?,
            terrain_buffer,
            grain_prog: compile_program(&gl, GRAIN_VS, GRAIN_FS)?,
            empty_vao: 0,
            grain_vao: 0,
            shovel: Shovel::new(gl)?,
            load_vao: 0,
            load_vbo: 0,
            world_vao: 0,
            world_vbo: 0,
            shade_tex: 0,
            grass: Grass::new(gl, c)?,
            viewer: (Vec3::ZERO, Vec3::new(0.0, 0.0, -1.0)),
        };
        unsafe {
            (gl.glGenVertexArrays)(1, &mut r.empty_vao);

            // kornene: 6 tal pr. korn (x, y, z, fart, materiale, nuance)
            (gl.glGenVertexArrays)(1, &mut r.grain_vao);
            (gl.glBindVertexArray)(r.grain_vao);
            (gl.glBindBuffer)(ARRAY_BUFFER, grain_buffer);
            (gl.glVertexAttribPointer)(0, 3, FLOAT, 0, 24, std::ptr::null());
            (gl.glEnableVertexAttribArray)(0);
            for (loc, offset) in [(1u32, 12usize), (2, 16), (3, 20)] {
                (gl.glVertexAttribPointer)(loc, 1, FLOAT, 0, 24, offset as *const c_void);
                (gl.glEnableVertexAttribArray)(loc);
            }

            // kornene på skovlbladet: samme opbygning, men i en buffer som fyldes af processoren
            (gl.glGenVertexArrays)(1, &mut r.load_vao);
            (gl.glGenBuffers)(1, &mut r.load_vbo);
            (gl.glBindVertexArray)(r.load_vao);
            (gl.glBindBuffer)(ARRAY_BUFFER, r.load_vbo);
            (gl.glBufferData)(ARRAY_BUFFER, (LOAD_SPRITES * 24) as isize, std::ptr::null(), DYNAMIC_DRAW);
            (gl.glVertexAttribPointer)(0, 3, FLOAT, 0, 24, std::ptr::null());
            (gl.glEnableVertexAttribArray)(0);
            for (loc, offset) in [(1u32, 12usize), (2, 16), (3, 20)] {
                (gl.glVertexAttribPointer)(loc, 1, FLOAT, 0, 24, offset as *const c_void);
                (gl.glEnableVertexAttribArray)(loc);
            }
            // korn i verdenens koordinater: samme opbygning
            (gl.glGenVertexArrays)(1, &mut r.world_vao);
            (gl.glGenBuffers)(1, &mut r.world_vbo);
            (gl.glBindVertexArray)(r.world_vao);
            (gl.glBindBuffer)(ARRAY_BUFFER, r.world_vbo);
            (gl.glBufferData)(ARRAY_BUFFER, (LOAD_SPRITES * 24) as isize, std::ptr::null(), DYNAMIC_DRAW);
            (gl.glVertexAttribPointer)(0, 3, FLOAT, 0, 24, std::ptr::null());
            (gl.glEnableVertexAttribArray)(0);
            for (loc, offset) in [(1u32, 12usize), (2, 16), (3, 20)] {
                (gl.glVertexAttribPointer)(loc, 1, FLOAT, 0, 24, offset as *const c_void);
                (gl.glEnableVertexAttribArray)(loc);
            }
            (gl.glEnable)(DEPTH_TEST);
            (gl.glEnable)(PROGRAM_POINT_SIZE);
            (gl.glEnable)(MULTISAMPLE);
        }
        Ok(r)
    }

    /// Giver landskabet skygger fra træerne: `data` er `size` x `size` gråtoner (0..255), der dækker hele verdenen.
    pub fn set_tree_shade(&mut self, data: &[u8], size: usize) {
        let gl = &self.gl;
        unsafe {
            if self.shade_tex == 0 {
                (gl.glGenTextures)(1, &mut self.shade_tex);
            }
            (gl.glActiveTexture)(TEXTURE0);
            (gl.glBindTexture)(TEXTURE_2D, self.shade_tex);
            (gl.glTexImage2D)(TEXTURE_2D, 0, RED as i32, size as i32, size as i32, 0, RED, UNSIGNED_BYTE, data.as_ptr() as *const c_void);
            (gl.glTexParameteri)(TEXTURE_2D, TEXTURE_MIN_FILTER, LINEAR as i32);
            (gl.glTexParameteri)(TEXTURE_2D, TEXTURE_MAG_FILTER, LINEAR as i32);
            (gl.glTexParameteri)(TEXTURE_2D, TEXTURE_WRAP_S, CLAMP_TO_EDGE as i32);
            (gl.glTexParameteri)(TEXTURE_2D, TEXTURE_WRAP_T, CLAMP_TO_EDGE as i32);
        }
    }

    /// Spillerens fødder og blikretning (græsset bøjer væk fra fødderne og tegnes kun foran kameraet).
    pub fn set_viewer(&mut self, feet: Vec3, dir: Vec3) {
        self.viewer = (feet, dir);
    }

    fn uniform(&self, prog: u32, name: &str) -> i32 {
        let c = format!("{name}\0");
        unsafe { (self.gl.glGetUniformLocation)(prog, c.as_ptr()) }
    }

    /// Sender materialernes farver til en shader.
    fn look_uniforms(&self, p: u32, grain_sizes: bool) {
        let gl = &self.gl;
        unsafe {
            for (i, l) in LOOKS.iter().enumerate() {
                (gl.glUniform3f)(self.uniform(p, &format!("col_a[{i}]")), l.a[0], l.a[1], l.a[2]);
                (gl.glUniform3f)(self.uniform(p, &format!("col_b[{i}]")), l.b[0], l.b[1], l.b[2]);
                (gl.glUniform3f)(self.uniform(p, &format!("col_dark[{i}]")), l.dark[0], l.dark[1], l.dark[2]);
                (gl.glUniform1f)(self.uniform(p, &format!("dark_fraction[{i}]")), l.dark_fraction);
                if grain_sizes {
                    (gl.glUniform1f)(self.uniform(p, &format!("grain_size[{i}]")), GRAIN_SIZE[i]);
                }
            }
        }
    }

    /// Sender farver og lys til kornenes shader.
    fn grain_uniforms(&self, view: &Mat4, proj: &Mat4, light: Vec3, scale: f32, radius: (f32, f32), own_radius: bool) {
        let (gl, p) = (&self.gl, self.grain_prog);
        unsafe {
            (gl.glUseProgram)(p);
            (gl.glUniformMatrix4fv)(self.uniform(p, "view"), 1, 0, view.0.as_ptr());
            (gl.glUniformMatrix4fv)(self.uniform(p, "proj"), 1, 0, proj.0.as_ptr());
            (gl.glUniform1f)(self.uniform(p, "rmin"), radius.0);
            (gl.glUniform1f)(self.uniform(p, "rmax"), radius.1);
            (gl.glUniform1f)(self.uniform(p, "scale"), scale);
            (gl.glUniform1f)(self.uniform(p, "own_radius"), if own_radius { 1.0 } else { 0.0 });
            (gl.glUniform3f)(self.uniform(p, "light"), light.x, light.y, light.z);
        }
        self.look_uniforms(p, false);
    }

    /// Tegner et billede set fra `eye` på tidspunktet `time` (sekunder): himmel, landskab og vand, de
    /// løse korn (`count` pladser), træerne og til sidst skovlen i hånden.
    pub fn draw(&self, width: i32, height: i32, eye: Vec3, time: f32, view: &Mat4, proj: &Mat4, count: usize, trees: &mut Trees, barrow: &Barrow, world_sprites: &[f32], held: Option<&Held>) {
        let gl = &self.gl;
        let scale = proj.0[5] * height as f32 * 0.5; // pixels pr. verdensenhed på afstand 1
        let light = view.transform_dir(LIGHT.normalized());
        let sun = LIGHT.normalized();
        let inv_rot = view.rotation_inverse();
        unsafe {
            (gl.glBindFramebuffer)(FRAMEBUFFER, 0);
            (gl.glViewport)(0, 0, width, height);
            (gl.glClear)(COLOR_BUFFER_BIT | DEPTH_BUFFER_BIT);

            // himlen (ingen dybde: den er alt andet bagved)
            (gl.glDisable)(DEPTH_TEST);
            let s = self.sky_prog;
            (gl.glUseProgram)(s);
            (gl.glUniformMatrix4fv)(self.uniform(s, "proj"), 1, 0, proj.0.as_ptr());
            (gl.glUniformMatrix4fv)(self.uniform(s, "inv_rot"), 1, 0, inv_rot.0.as_ptr());
            (gl.glUniform3f)(self.uniform(s, "sun"), sun.x, sun.y, sun.z);
            (gl.glUniform1f)(self.uniform(s, "time"), time);
            (gl.glBindVertexArray)(self.empty_vao);
            (gl.glDrawArrays)(TRIANGLES, 0, 3);
            (gl.glEnable)(DEPTH_TEST);

            // landskab og vand: hvor strålen ikke rammer noget, bliver himlen stående
            let t = self.terrain_prog;
            (gl.glUseProgram)(t);
            (self.c.glBindBufferBase)(SHADER_STORAGE_BUFFER, 0, self.terrain_buffer);
            (gl.glUniformMatrix4fv)(self.uniform(t, "view"), 1, 0, view.0.as_ptr());
            (gl.glUniformMatrix4fv)(self.uniform(t, "proj"), 1, 0, proj.0.as_ptr());
            (gl.glUniformMatrix4fv)(self.uniform(t, "inv_rot"), 1, 0, inv_rot.0.as_ptr());
            (gl.glUniform3f)(self.uniform(t, "eye"), eye.x, eye.y, eye.z);
            (gl.glUniform3f)(self.uniform(t, "sun"), sun.x, sun.y, sun.z);
            (gl.glUniform1f)(self.uniform(t, "time"), time);
            (gl.glUniform1f)(self.uniform(t, "pixel_angle"), 2.0 / (proj.0[5] * height as f32));
            self.look_uniforms(t, true);
            (gl.glActiveTexture)(TEXTURE0);
            (gl.glBindTexture)(TEXTURE_2D, self.shade_tex);
            (gl.glUniform1i)(self.uniform(t, "tree_shade"), 0);
            (gl.glBindVertexArray)(self.empty_vao);
            (gl.glDrawArrays)(TRIANGLES, 0, 3);

            // græsset (rigtige strå oven på det underlag, der er græs)
            self.grass.draw(self.terrain_buffer, view, proj, eye, self.viewer.1, self.viewer.0, sun, time);

            // de løse korn
            self.grain_uniforms(view, proj, light, scale, (RADIUS_MIN * 1.04, RADIUS_MAX * 1.04), false);
            (gl.glBindVertexArray)(self.grain_vao);
            (gl.glDrawArrays)(POINTS, 0, count as i32);

            // træerne (dybden bevares, så de skjules af bakker og af hinanden)
            trees.draw(view, proj, eye, sun, time);

            // trillebøren, og de dråber og korn der falder ned i den eller ud af den
            barrow.draw(view, proj, eye, sun, time);
            let n = (world_sprites.len() / 6).min(LOAD_SPRITES);
            if n > 0 {
                (gl.glBindBuffer)(ARRAY_BUFFER, self.world_vbo);
                (gl.glBufferSubData)(ARRAY_BUFFER, 0, (n * 24) as isize, world_sprites.as_ptr() as *const c_void);
                self.grain_uniforms(view, proj, light, scale, (0.0, 0.0), true);
                (gl.glBindVertexArray)(self.world_vao);
                (gl.glDrawArrays)(POINTS, 0, n as i32);
            }

            // skovlen med lasten som små korn. Dybden bevares, så bladet forsvinder ned i jorden og hullet,
            // når der graves
            if let Some(h) = held {
                self.shovel.draw(&h.model, proj, light, h.up, h.dirt, h.dirt_color);
                let n = (h.sprites.len() / 6).min(LOAD_SPRITES);
                if n > 0 {
                    (gl.glBindBuffer)(ARRAY_BUFFER, self.load_vbo);
                    (gl.glBufferSubData)(ARRAY_BUFFER, 0, (n * 24) as isize, h.sprites.as_ptr() as *const c_void);
                    let identity = Mat4([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
                    self.grain_uniforms(&identity, proj, light, scale, (0.0, 0.0), true); // punkterne er allerede i kameraets koordinater
                    (gl.glBindVertexArray)(self.load_vao);
                    (gl.glDrawArrays)(POINTS, 0, n as i32);
                }
            }
        }
    }

    pub fn shovel(&self) -> &Shovel {
        &self.shovel
    }

    /// Frigiver alt på grafikkortet. Kaldes, mens konteksten stadig er aktiv.
    pub fn delete(&self) {
        let gl = &self.gl;
        unsafe {
            for p in [self.sky_prog, self.terrain_prog, self.grain_prog] {
                (gl.glDeleteProgram)(p);
            }
            (gl.glDeleteVertexArrays)(1, &self.empty_vao);
            (gl.glDeleteVertexArrays)(1, &self.grain_vao);
            (gl.glDeleteVertexArrays)(1, &self.load_vao);
            (gl.glDeleteBuffers)(1, &self.load_vbo);
            self.grass.delete();
            (gl.glDeleteTextures)(1, &self.shade_tex);
            (gl.glDeleteVertexArrays)(1, &self.world_vao);
            (gl.glDeleteBuffers)(1, &self.world_vbo);
            self.shovel.delete();
        }
    }
}
