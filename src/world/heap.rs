//! JORD OG VAND I TRILLEBØREN: hvordan indholdet ser ud og opfører sig.
//!
//! * **Jorden ligger som en rigtig dynge.** Hælder man jord i bæret, danner den en kegle med jordens naturlige
//!   skråning (ca. 34 grader), som vokser, til den rammer siderne, og så fylder bæret op og bliver fladere. Dyngens højde regnes ud, så rumfanget
//!   passer præcist med det der er hældt i (en halveringssøgning over bærets virkelige indre form), og overfladen
//!   er ujævn af klumper og småsten. Når bæret vippes eller sættes i gang, glider dyngen lidt mod den lave side.
//! * **Oven på dyngen ligger tusindvis af enkelte korn** (de samme små kugler som på skovlen og på jorden): mange fine,
//!   nogle klumper og sten. De ryster lidt, når man triller, så det ligner løs jord og ikke en tekstur.
//! * **Vandet står vandret i verden**, ikke i bæret: vippes bæret, bliver vandspejlet liggende (og skvulper, når man sætter i
//!   gang eller drejer). Det fylder det der er plads til rundt om dyngen, og man ser jorden gennem det tynde vand.
//!
//! Begge flader er net af 48 stråler og 18 ringe fra bærets midte, som følger bærets indre form (målt i modellen). Hvert
//! punkt har en tykkelse (hvor meget jord eller vand der er under det); hvor den er nul, tegnes intet.

use std::ffi::c_void;

use crate::engine::base::gl::*;
use crate::engine::base::math::{Mat4, Vec3};

use super::render::material_look;

/// Antal stråler i bærets målte tværsnit (se `tools/bake_wheelbarrow.py`).
pub const RAYS: usize = 24;
const SPOKES: usize = 48;
const RINGS: usize = 18;
const VERTS: usize = (RINGS + 1) * SPOKES;
/// Så mange korn højst oven på dyngen.
pub const HEAP_SPRITES: usize = 14_000;

/// Bærets indre form: højder, tværsnit i hver højde (afstand fra midten i `RAYS` retninger), midte og kanthøjde.
pub struct Tray {
    pub levels: Vec<f32>,
    pub radii: Vec<[f32; RAYS]>,
    pub centre: (f32, f32),
    pub rim_y: f32,
}

#[derive(Clone)]
struct Grid {
    y: Vec<f32>,
    thick: Vec<f32>,
    n: Vec<[f32; 3]>,
}

impl Grid {
    fn new() -> Grid {
        Grid { y: vec![0.0; VERTS], thick: vec![0.0; VERTS], n: vec![[0.0, 1.0, 0.0]; VERTS] }
    }
}

const SURF_VS: &str = "#version 330 core
layout(location = 0) in vec3 pos;
layout(location = 1) in vec3 nrm;
layout(location = 2) in vec2 extra;       // hvor meget der er under punktet (meter), og hvor lukket det ligger (ao)
uniform mat4 model;
uniform mat4 view;
uniform mat4 proj;
out vec3 v_lp;
out vec3 v_n;
out vec3 v_w;
out vec2 v_extra;
void main() {
    vec4 w = model * vec4(pos, 1.0);
    v_w = w.xyz;
    v_lp = pos;
    v_n = mat3(model) * nrm;
    v_extra = extra;
    gl_Position = proj * (view * w);
}
";

const SURF_FS: &str = "#version 330 core
in vec3 v_lp;
in vec3 v_n;
in vec3 v_w;
in vec2 v_extra;
uniform mat4 model;
uniform vec3 eye;
uniform vec3 sun;
uniform float time;
uniform int kind;                 // 0: jord, 1: vand
uniform vec3 col_a;
uniform vec3 col_b;
uniform vec3 col_dark;
uniform float dark_fraction;
uniform float wet;                // 0..1: hvor vådt jorden er
uniform float agitation;          // 0..1: hvor meget vandet bølger
uniform float muddy;              // 0..1: hvor meget jord der er i vandet
out vec4 color;

vec2 hash2(vec2 p) {
    p = vec2(dot(p, vec2(127.1, 311.7)), dot(p, vec2(269.5, 183.3)));
    return fract(sin(p) * 43758.5453);
}
// cellestøj: (afstand til nærmeste punkt, cellens nummer)
vec2 worley(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    float best = 8.0, id = 0.0;
    for (int y = -1; y <= 1; y++)
    for (int x = -1; x <= 1; x++) {
        vec2 g = vec2(float(x), float(y));
        vec2 o = hash2(i + g);
        vec2 d = g + o - f;
        float dd = dot(d, d);
        if (dd < best) { best = dd; id = o.x * 7.31 + o.y * 3.17; }
    }
    return vec2(sqrt(best), fract(id));
}
// jordens overflade i tre kornstørrelser: højde og et nummer pr. korn
float soil_h(vec2 p, out float id) {
    vec2 a = worley(p * 260.0), b = worley(p * 120.0 + 7.0), c = worley(p * 48.0 + 19.0);
    id = fract(a.y + b.y * 0.37);
    return 0.50 * (1.0 - a.x) + 0.32 * (1.0 - b.x) + 0.18 * (1.0 - c.x);
}

void main() {
    float thick = v_extra.x;
    vec3 to_eye = eye - v_w;
    float dist = length(to_eye);
    vec3 v = to_eye / dist;
    vec3 l = normalize(sun);
    vec3 c;
    float alpha = 1.0;
    mat3 rot = mat3(model);
    if (kind == 0) {
        if (thick < 0.0006) discard;
        float id;
        vec2 p = v_lp.xz;
        float h = soil_h(p, id);
        float e = 0.0015;
        float id2;
        float hx = soil_h(p + vec2(e, 0.0), id2);
        float hz = soil_h(p + vec2(0.0, e), id2);
        vec3 mound = transpose(rot) * normalize(v_n);                    // dyngens normal i bærets koordinater
        vec3 nl = normalize(mound + vec3(-(hx - h) / e * 0.0045, 0.0, -(hz - h) / e * 0.0045));
        vec3 n = normalize(rot * nl);
        vec3 base = mix(col_a, col_b, id);
        base = mix(base, col_dark, step(1.0 - dark_fraction, fract(id * 7.31 + 0.17)) * 0.8);
        base *= 1.0 - 0.38 * wet;                                         // vådt er mørkere
        float ao = (0.35 + 0.8 * h) * v_extra.y;
        float diff = max(dot(n, l), 0.0);
        vec3 amb = mix(vec3(0.20, 0.19, 0.17), vec3(0.34, 0.44, 0.62), n.y * 0.5 + 0.5);
        c = base * ao * (amb * 1.1 + vec3(1.0, 0.93, 0.80) * diff * 1.0);
        c += vec3(1.0, 0.95, 0.85) * pow(max(dot(reflect(-l, n), v), 0.0), 40.0) * 0.10 * wet;
    } else {
        if (thick < 0.0004) discard;
        // vand: små bølger, himlens spejling og lidt farve af bæret og af jorden i det. Vandspejlet er vandret i verden
        vec2 p = v_lp.xz;
        float a1 = dot(p, vec2(31.0, 17.0)) + time * 2.6;
        float a2 = dot(p, vec2(-19.0, 37.0)) - time * 2.1;
        float a3 = dot(p, vec2(11.0, -43.0)) + time * 3.3;
        vec2 g = vec2(31.0, 17.0) / 35.4 * cos(a1) + vec2(-19.0, 37.0) / 41.6 * cos(a2) + vec2(11.0, -43.0) / 44.4 * cos(a3);
        float s = 0.03 + 0.22 * agitation;
        vec3 n = normalize(normalize(v_n) + rot * vec3(-g.x * s, 0.0, -g.y * s));
        vec3 r = reflect(-v, n);
        float fres = 0.03 + 0.97 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
        vec3 sky = mix(vec3(0.62, 0.74, 0.90), vec3(0.20, 0.42, 0.80), clamp(r.y, 0.0, 1.0));
        vec3 body = mix(vec3(0.04, 0.20, 0.22), vec3(0.20, 0.13, 0.08), muddy);
        c = mix(body, sky, clamp(fres * 0.9 + 0.06, 0.0, 1.0));
        c += vec3(1.0, 0.95, 0.85) * pow(max(dot(r, l), 0.0), 220.0) * 3.0;
        // tyndt vand er gennemsigtigt: bunden skinner igennem, og kanten blødes op
        alpha = clamp(0.22 + thick * 12.0, 0.0, 0.80 + 0.15 * fres);
    }
    c = mix(c, vec3(0.66, 0.77, 0.90), 1.0 - exp(-dist * 0.0028));
    color = vec4(c, alpha);
}
";

/// Hvordan et materiales korn på dyngen er store: fine korn (min, max), hvor tit der er klumper/sten og deres størrelse.
const SIZES: [(f32, f32, f32, f32, f32); 5] = [
    (0.0015, 0.0040, 0.35, 0.006, 0.016), // sten
    (0.0012, 0.0028, 0.05, 0.004, 0.010), // jord
    (0.0008, 0.0018, 0.00, 0.004, 0.006), // sand
    (0.0030, 0.0060, 0.30, 0.006, 0.012), // grus
    (0.0015, 0.0030, 0.12, 0.006, 0.014), // ler
];

fn rnd(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(374_761_393).wrapping_add(b.wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFFFF) as f32 / 16_777_216.0
}

/// Glat værdistøj i planen (0..1).
fn noise(x: f32, z: f32) -> f32 {
    let (ix, iz) = (x.floor(), z.floor());
    let (fx, fz) = (x - ix, z - iz);
    let (fx, fz) = (fx * fx * (3.0 - 2.0 * fx), fz * fz * (3.0 - 2.0 * fz));
    let h = |a: f32, b: f32| rnd(a as i32 as u32, (b as i32 as u32).wrapping_add(7919));
    let a = h(ix, iz) * (1.0 - fx) + h(ix + 1.0, iz) * fx;
    let b = h(ix, iz + 1.0) * (1.0 - fx) + h(ix + 1.0, iz + 1.0) * fx;
    a * (1.0 - fz) + b * fz
}

/// Dyngens ujævnheder (meter): store klumper og små.
fn bump(x: f32, z: f32) -> f32 {
    0.016 * (noise(x * 9.0, z * 9.0) - 0.5) + 0.008 * (noise(x * 27.0 + 5.0, z * 27.0) - 0.5) + 0.003 * (noise(x * 75.0, z * 75.0 + 3.0) - 0.5)
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub struct Contents {
    gl: Gl,
    prog: u32,
    vao: u32,
    buffers: [u32; 2],
    indices: i32,
    rim_y: f32,
    centre: (f32, f32),
    /// Afstanden fra midten til bærets kant i hver stråle, bærets bund i hvert punkt, og punkternes plads i planen.
    rmax: [f32; SPOKES],
    floor: Grid,
    xz: Vec<(f32, f32)>,
    floor_min: f32,
    heap: Grid,
    water: Grid,
    has_soil: bool,
    has_water: bool,
    /// Dyngens top (i bærets koordinater), og kornene på den: seks tilfældige tal pr. korn.
    apex: Vec3,
    seeds: Vec<[f32; 6]>,
    /// Fladernes hjørner, klar til grafikkortet (otte tal pr. hjørne: sted, normal, tykkelse, ao).
    soil_verts: Vec<f32>,
    water_verts: Vec<f32>,
}

impl Contents {
    pub fn new(gl: Gl, tray: &Tray) -> Result<Contents, String> {
        let k = tray.levels.len();
        // afstanden fra midten til bæret i en vinkel (interpoleret mellem de målte stråler)
        let radius = |lv: usize, th: f32| {
            let a = th.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * RAYS as f32;
            let (i, f) = (a.floor() as usize % RAYS, a.fract());
            tray.radii[lv][i] * (1.0 - f) + tray.radii[lv][(i + 1) % RAYS] * f
        };
        let mut rmax = [0.0; SPOKES];
        let mut floor = Grid::new();
        let mut xz = vec![(0.0, 0.0); VERTS];
        for j in 0..SPOKES {
            let th = std::f32::consts::TAU * j as f32 / SPOKES as f32;
            let (s, c) = th.sin_cos();
            rmax[j] = radius(k - 1, th).max(0.05);
            for i in 0..=RINGS {
                let rho = i as f32 / RINGS as f32 * rmax[j];
                // bundens højde i afstanden rho: det laveste niveau, hvor bæret er så bredt
                let mut y = tray.levels[k - 1];
                let mut prev = radius(0, th);
                if rho <= prev {
                    y = tray.levels[0];
                } else {
                    for lv in 1..k {
                        let r = radius(lv, th);
                        if rho <= r {
                            y = tray.levels[lv - 1] + (rho - prev) / (r - prev).max(1e-6) * (tray.levels[lv] - tray.levels[lv - 1]);
                            break;
                        }
                        prev = r;
                    }
                }
                let idx = i * SPOKES + j;
                floor.y[idx] = y;
                xz[idx] = (tray.centre.0 + c * rho, tray.centre.1 + s * rho);
            }
        }
        let floor_min = floor.y.iter().cloned().fold(f32::MAX, f32::min);

        let mut idx: Vec<u32> = Vec::new();
        for i in 0..RINGS {
            for j in 0..SPOKES {
                let j1 = (j + 1) % SPOKES;
                let (a, b, c, d) = ((i * SPOKES + j) as u32, ((i + 1) * SPOKES + j) as u32, ((i + 1) * SPOKES + j1) as u32, (i * SPOKES + j1) as u32);
                idx.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }
        let (mut buffers, mut vao) = ([0u32; 2], 0);
        unsafe {
            (gl.glGenVertexArrays)(1, &mut vao);
            (gl.glGenBuffers)(2, buffers.as_mut_ptr());
            (gl.glBindVertexArray)(vao);
            (gl.glBindBuffer)(ARRAY_BUFFER, buffers[0]);
            (gl.glBufferData)(ARRAY_BUFFER, (VERTS * 32) as isize, std::ptr::null(), DYNAMIC_DRAW);
            (gl.glVertexAttribPointer)(0, 3, FLOAT, 0, 32, std::ptr::null());
            (gl.glVertexAttribPointer)(1, 3, FLOAT, 0, 32, 12 as *const c_void);
            (gl.glVertexAttribPointer)(2, 2, FLOAT, 0, 32, 24 as *const c_void);
            for loc in 0..3 {
                (gl.glEnableVertexAttribArray)(loc);
            }
            (gl.glBindBuffer)(ELEMENT_ARRAY_BUFFER, buffers[1]);
            (gl.glBufferData)(ELEMENT_ARRAY_BUFFER, (idx.len() * 4) as isize, idx.as_ptr() as *const c_void, STATIC_DRAW);
        }
        let seeds = (0..HEAP_SPRITES as u32).map(|n| [rnd(n, 1), rnd(n, 2), rnd(n, 3), rnd(n, 4), rnd(n, 5), rnd(n, 6)]).collect();
        Ok(Contents {
            gl,
            prog: compile_program(&gl, SURF_VS, SURF_FS)?,
            vao,
            buffers,
            indices: idx.len() as i32,
            rim_y: tray.rim_y,
            centre: tray.centre,
            rmax,
            floor,
            xz,
            floor_min,
            heap: Grid::new(),
            water: Grid::new(),
            has_soil: false,
            has_water: false,
            apex: Vec3::new(tray.centre.0, tray.levels[0], tray.centre.1),
            seeds,
            soil_verts: Vec::new(),
            water_verts: Vec::new(),
        })
    }

    // ------------------------------------------------------------------------------ fladerne --
    /// Rumfanget (m3) af det der ligger mellem bunden (eller `base`) og en flade `height(h, x, z)`, begrænset opad til `cap`.
    fn volume(&self, h: f32, base: &Grid, height: &dyn Fn(f32, f32, f32) -> f32, cap: f32) -> f32 {
        let dth = std::f32::consts::TAU / SPOKES as f32;
        let mut v = 0.0;
        for j in 0..SPOKES {
            let th = j as f32 * dth;
            let (s, c) = th.sin_cos();
            let r2 = self.rmax[j] * self.rmax[j];
            for i in 0..RINGS {
                let (u0, u1) = (i as f32 / RINGS as f32, (i + 1) as f32 / RINGS as f32);
                let rho = 0.5 * (u0 + u1) * self.rmax[j];
                let floor = 0.5 * (base.y[i * SPOKES + j] + base.y[(i + 1) * SPOKES + j]);
                let t = (height(h, c * rho, s * rho).min(cap) - floor).max(0.0);
                v += t * 0.5 * r2 * (u1 * u1 - u0 * u0) * dth;
            }
        }
        v
    }

    /// Finder den højde `h`, som giver det rumfang `target`.
    fn solve(&self, target: f32, base: &Grid, height: &dyn Fn(f32, f32, f32) -> f32, cap: f32) -> f32 {
        let (mut lo, mut hi) = (self.floor_min - 0.5, self.rim_y + 1.5);
        for _ in 0..30 {
            let mid = 0.5 * (lo + hi);
            if self.volume(mid, base, height, cap) < target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    }

    /// Flade med tykkelse i hvert punkt, og normaler.
    fn build(&self, h: f32, base: &Grid, height: &dyn Fn(f32, f32, f32) -> f32, cap: f32) -> Grid {
        let mut g = Grid::new();
        for idx in 0..VERTS {
            let (x, z) = (self.xz[idx].0 - self.centre.0, self.xz[idx].1 - self.centre.1);
            let t = (height(h, x, z).min(cap) - base.y[idx]).max(0.0);
            g.thick[idx] = t;
            g.y[idx] = base.y[idx] + t;
        }
        // normaler: forskellen mellem naboerne langs og på tværs
        let p = |i: usize, j: usize| {
            let idx = i * SPOKES + j % SPOKES;
            Vec3::new(self.xz[idx].0, g.y[idx], self.xz[idx].1)
        };
        for i in 1..=RINGS {
            for j in 0..SPOKES {
                let du = p((i + 1).min(RINGS), j) - p(i - 1, j);
                let dv = p(i, j + 1) - p(i, j + SPOKES - 1);
                let mut n = dv.cross(du);
                if n.y < 0.0 {
                    n = Vec3::new(-n.x, -n.y, -n.z);
                }
                let n = if n.length_sq() > 1e-12 { n.normalized() } else { Vec3::new(0.0, 1.0, 0.0) };
                g.n[i * SPOKES + j] = [n.x, n.y, n.z];
            }
        }
        for j in 0..SPOKES {
            let mut s = Vec3::new(0.0, 0.0, 0.0);
            for k in 0..SPOKES {
                let n = g.n[SPOKES + k];
                s = s + Vec3::new(n[0], n[1], n[2]);
            }
            let n = if s.length_sq() > 1e-9 { s.normalized() } else { Vec3::new(0.0, 1.0, 0.0) };
            g.n[j] = [n.x, n.y, n.z];
        }
        g
    }

    /// Lægger indholdet til rette: `soil` og `water` er rumfang (m3), `capacity` hvad bæret kan rumme, `up` verdenens op-retning
    /// i bærets koordinater, `slosh` hvor meget vandet er svunget til siden (hældning), og `lag` hvor langt jorden er
    /// hængt bagud, når man sætter i gang (meter).
    pub fn update(&mut self, soil: f32, water: f32, capacity: f32, up: Vec3, slosh: (f32, f32), lag: f32) {
        self.has_soil = soil > 1e-6;
        self.has_water = water > 1e-6;
        let gy = up.y.max(0.35);
        let tilt = (-up.x / gy, -up.z / gy);
        let floor = self.floor.clone();
        if self.has_soil {
            let t = (soil / capacity).clamp(0.0, 1.0);
            // en fuld trillebør har kun en lille dynge øverst; en næsten tom har en spids kegle
            let slope = 0.66 * (1.0 - 0.88 * t.powf(1.4));
            let apex = ((tilt.0 * 0.45 + lag * 4.0).clamp(-0.28, 0.28), (tilt.1 * 0.45).clamp(-0.2, 0.2));
            let (tx, tz) = (tilt.0 * 0.6, tilt.1 * 0.6);
            let rough = 0.4 + 0.6 * (1.0 - t);
            let height = move |h: f32, x: f32, z: f32| {
                let (dx, dz) = (x - apex.0, z - apex.1);
                h - slope * (dx * dx + dz * dz).sqrt() + tx * x + tz * z + bump(x, z) * rough
            };
            let cap = self.rim_y;
            let h = self.solve(soil, &floor, &height, cap);
            self.heap = self.build(h, &floor, &height, cap);
            self.apex = Vec3::new(self.centre.0 + apex.0, height(h, apex.0, apex.1).min(cap), self.centre.1 + apex.1);
            self.soil_verts = self.pack(&self.heap, true);
        }
        if self.has_water {
            let (wx, wz) = (tilt.0 + slosh.0, tilt.1 + slosh.1);
            let height = move |h: f32, x: f32, z: f32| h + wx * x + wz * z;
            let base = if self.has_soil { self.heap.clone() } else { floor };
            let cap = self.rim_y;
            let h = self.solve(water, &base, &height, cap);
            self.water = self.build(h, &base, &height, cap);
            self.water_verts = self.pack(&self.water, false);
        }
    }

    /// Hvor der er mest jord: dyngens top (i bærets koordinater).
    pub fn apex(&self) -> Vec3 {
        self.apex
    }

    // ------------------------------------------------------------------------------------ kornene --
    /// Korn oven på dyngen i verdenens koordinater (`to_world` omregner fra bærets): seks tal pr. korn. `soil` er rumfanget
    /// pr. materiale, `vibe` hvor meget det ryster (0..1) og `lag` hvor langt det er hængt bagud (meter).
    pub fn sprites(&self, to_world: &dyn Fn(Vec3) -> Vec3, soil: &[f64; 5], time: f32, vibe: f32, lag: f32, out: &mut Vec<f32>) {
        let total: f64 = soil.iter().sum();
        if !self.has_soil || total <= 0.0 {
            return;
        }
        let g = &self.heap;
        for (n, s) in self.seeds.iter().enumerate() {
            let th = s[0] * std::f32::consts::TAU;
            let u = s[1].sqrt();
            // et punkt på fladen (bilineært mellem punkterne)
            let (fj, fi) = (th / std::f32::consts::TAU * SPOKES as f32, u * RINGS as f32);
            let (j0, i0) = (fj.floor() as usize % SPOKES, (fi.floor() as usize).min(RINGS - 1));
            let (j1, i1) = ((j0 + 1) % SPOKES, i0 + 1);
            let (a, b) = (fj.fract(), fi - i0 as f32);
            let at = |f: &dyn Fn(usize) -> f32| {
                (f(i0 * SPOKES + j0) * (1.0 - a) + f(i0 * SPOKES + j1) * a) * (1.0 - b) + (f(i1 * SPOKES + j0) * (1.0 - a) + f(i1 * SPOKES + j1) * a) * b
            };
            let thick = at(&|k| g.thick[k]);
            // materialet efter hvor meget der er af hvert
            let mut pick = s[2] as f64 * total;
            let mut m = 0;
            for (k, &v) in soil.iter().enumerate() {
                m = k;
                if pick < v {
                    break;
                }
                pick -= v;
            }
            let (lo, hi, big_p, big_lo, big_hi) = SIZES[m];
            let mut radius = if s[5] < 0.008 {
                m = if s[4] > 0.7 { 0 } else { 3 }; // en enkelt sten eller et stykke grus
                0.004 + 0.004 * s[3] * s[3]
            } else if s[5] < 0.008 + big_p * 0.15 {
                big_lo + (big_hi - big_lo) * s[3]
            } else {
                lo + (hi - lo) * s[3] * s[3] * s[3]
            };
            radius *= 1.15;
            if thick < 0.003 + radius * 0.6 {
                continue;
            }
            let y = at(&|k| g.y[k]);
            let (nx, ny, nz) = (at(&|k| g.n[k][0]), at(&|k| g.n[k][1]), at(&|k| g.n[k][2]));
            let nl = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-4);
            let rho = u * (self.rmax[j0] * (1.0 - a) + self.rmax[j1] * a);
            let k = radius * 0.7 / nl;
            // rystelsen: korn hopper lidt, når man triller (hvert korn for sig), og de øverste hænger bagud, når man sætter i gang
            let hop = vibe * 0.0022 * (0.5 + 0.5 * (time * 38.0 + n as f32 * 1.713).sin()).powi(2);
            let shear = lag * (thick / 0.12).min(1.0);
            let local = Vec3::new(self.centre.0 + th.cos() * rho + nx * k + shear, y + ny * k + hop, self.centre.1 + th.sin() * rho + nz * k);
            let w = to_world(local);
            out.extend_from_slice(&[w.x, w.y, w.z, radius, m as f32, if s[5] < 0.008 { s[4] * 0.4 } else { s[4] }]);
        }
    }

    // ------------------------------------------------------------------------------------ tegning --
    /// Hjørnerne til grafikkortet for en flade.
    fn pack(&self, g: &Grid, soil: bool) -> Vec<f32> {
        let mut verts = Vec::with_capacity(VERTS * 8);
        for idx in 0..VERTS {
            let (x, z) = self.xz[idx];
            let u = (idx / SPOKES) as f32 / RINGS as f32;
            // bag ved væggen er jorden mørkere, når den ligger under kanten
            let ao = if soil { 1.0 - 0.5 * smooth(0.55, 1.0, u) * ((self.rim_y - g.y[idx]) / 0.12).clamp(0.0, 1.0) } else { 1.0 };
            verts.extend_from_slice(&[x, g.y[idx], z, g.n[idx][0], g.n[idx][1], g.n[idx][2], g.thick[idx], ao]);
        }
        verts
    }

    fn upload(&self, verts: &[f32]) {
        unsafe {
            (self.gl.glBindBuffer)(ARRAY_BUFFER, self.buffers[0]);
            (self.gl.glBufferSubData)(ARRAY_BUFFER, 0, (verts.len() * 4) as isize, verts.as_ptr() as *const c_void);
        }
    }

    /// Tegner jord og vand. `wet` er hvor vådt jorden er, `agitation` hvor meget vandet bølger og `muddy` hvor mudret det er.
    pub fn draw(&self, model: &Mat4, view: &Mat4, proj: &Mat4, eye: Vec3, sun: Vec3, time: f32, soil: &[f64; 5], wet: f32, agitation: f32, muddy: f32) {
        if !self.has_soil && !self.has_water {
            return;
        }
        let (gl, q) = (self.gl, self.prog);
        let u = |name: &str| {
            let c = format!("{name}\0");
            unsafe { (gl.glGetUniformLocation)(q, c.as_ptr()) }
        };
        unsafe {
            (gl.glUseProgram)(q);
            (gl.glUniformMatrix4fv)(u("model"), 1, 0, model.0.as_ptr());
            (gl.glUniformMatrix4fv)(u("view"), 1, 0, view.0.as_ptr());
            (gl.glUniformMatrix4fv)(u("proj"), 1, 0, proj.0.as_ptr());
            (gl.glUniform3f)(u("eye"), eye.x, eye.y, eye.z);
            (gl.glUniform3f)(u("sun"), sun.x, sun.y, sun.z);
            (gl.glUniform1f)(u("time"), time);
            (gl.glBindVertexArray)(self.vao);
        }
        if self.has_soil {
            // farverne efter hvor meget der er af hvert materiale
            let total: f64 = soil.iter().sum::<f64>().max(1.0);
            let (mut ca, mut cb, mut cd, mut df) = ([0.0f32; 3], [0.0f32; 3], [0.0f32; 3], 0.0f32);
            for m in 0..5 {
                let w = (soil[m] / total) as f32;
                let (a, b, d, f) = material_look(m);
                for k in 0..3 {
                    ca[k] += a[k] * w;
                    cb[k] += b[k] * w;
                    cd[k] += d[k] * w;
                }
                df += f * w;
            }
            self.upload(&self.soil_verts);
            unsafe {
                (gl.glUniform1i)(u("kind"), 0);
                (gl.glUniform3f)(u("col_a"), ca[0], ca[1], ca[2]);
                (gl.glUniform3f)(u("col_b"), cb[0], cb[1], cb[2]);
                (gl.glUniform3f)(u("col_dark"), cd[0], cd[1], cd[2]);
                (gl.glUniform1f)(u("dark_fraction"), df);
                (gl.glUniform1f)(u("wet"), wet);
                (gl.glDrawElementsInstanced)(TRIANGLES, self.indices, UNSIGNED_INT, std::ptr::null(), 1);
            }
        }
        if self.has_water {
            self.upload(&self.water_verts);
            unsafe {
                (gl.glUniform1i)(u("kind"), 1);
                (gl.glUniform1f)(u("agitation"), agitation);
                (gl.glUniform1f)(u("muddy"), muddy);
                (gl.glEnable)(BLEND);
                (gl.glBlendFunc)(SRC_ALPHA, ONE_MINUS_SRC_ALPHA);
                (gl.glDrawElementsInstanced)(TRIANGLES, self.indices, UNSIGNED_INT, std::ptr::null(), 1);
                (gl.glDisable)(BLEND);
            }
        }
    }

    pub fn delete(&self) {
        unsafe {
            (self.gl.glDeleteProgram)(self.prog);
            (self.gl.glDeleteVertexArrays)(1, &self.vao);
            (self.gl.glDeleteBuffers)(2, self.buffers.as_ptr());
        }
    }
}
