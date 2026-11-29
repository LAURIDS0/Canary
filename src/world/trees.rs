//! TRÆERNE: det realistiske løvtræ (se `tools/bake_tree.py`) spredt ud over øen i lunde.
//!
//! Det oprindelige træ har en million trekanter og er alt for tungt til hundredvis af træer, så det er bagt
//! om til tre detaljeniveauer i `tree.bin`:
//!
//! | LOD | afstand      | indhold                                                          |
//! |-----|--------------|------------------------------------------------------------------|
//! | 0   | under 12 m   | stamme, grene og kviste, 16.000 foldede blade (ca. 100.000 trekanter) |
//! | 1   | 12 - 35 m    | grove grene, 10.000 større blade (ca. 30.000 trekanter)          |
//! | 2   | 35 - 90 m    | stamme, 4.500 store blade (ca. 12.000 trekanter)                 |
//! | 3   | over 90 m    | stamme og 1.300 store blade (ca. 4.000 trekanter)                |
//!
//! * Alle træer af samme detaljeniveau tegnes med ét kald (instancing): hvert træ er kun 12 tal (sted,
//!   drejning, størrelse, facon, nuance, fase), og modellen ligger kun én gang på grafikkortet.
//! * Ingen to træer ens: hvert træ har sin egen højde og bredde, hælder lidt, kan være spejlvendt og har sin
//!   egen nuance af grønt.
//! * Bladene er firkantede kort; bladets form (spids oval med nerver og takket kant) tegnes i fragment-shaderen,
//!   og kanten er blød, fordi billedet er kantudjævnet (MSAA) og bladet skriver sin dækning (alpha-to-coverage).
//! * Lyset er bagt ind: hvert hjørne ved, hvor meget løv der ligger mellem det og himlen, så kronen er mørk indeni og
//!   lys udenpå. Direkte sollys dæmpes samme sted, og solen skinner igennem bladene, når den står bagved.
//! * Træer uden for synsfeltet tegnes slet ikke (en kugle om hvert træ tjekkes mod synsfeltet).
//! * Vinden (stammen bøjer lidt, vindstød løber hen over skoven, bladene dirrer) regnes i vertex-shaderen.
//! * Træerne placeres én gang ved start: på græs og jord over vandet, ikke på stejle sider, i lunde (en glat
//!   støj afgør hvor tæt skoven er), og aldrig tættere på hinanden end 3 m.

use std::ffi::c_void;

use crate::engine::base::gl::*;
use crate::engine::base::math::{Mat4, Vec3};
use crate::engine::sim::world_gpu::{GpuWorld, SEA, TERRAIN_SIZE};

/// Modellen (bagt af `tools/bake_tree.py`).
const MODEL: &[u8] = include_bytes!("tree.bin");
/// Bytes pr. hjørne i modellen, og tal pr. træ i bufferen med træer.
const VERTEX: usize = 24;
const PER_TREE: usize = 12;
/// Modellens højde (meter), før størrelsen varieres.
const MODEL_HEIGHT: f32 = 8.0;
/// Under disse afstande bruges de finere detaljeniveauer.
const LOD_DISTANCES: [f32; 3] = [12.0, 35.0, 90.0];
const LOD_COUNT: usize = 4;
/// Stammens radius ved foden (meter, før størrelsen), og hvor tæt et træ må stå på et andet.
const TRUNK_RADIUS: f32 = 0.38;
const MIN_SPACING: f32 = 3.0;
/// Så mange træer højst.
const MAX_TREES: usize = 1100;
/// Skyggekortet: så mange meter pr. pixel, og så mange pixels på hver led (dækker hele verdenen).
pub const SHADE_CELL: f32 = 0.5;
pub const SHADE_SIZE: usize = (TERRAIN_SIZE / SHADE_CELL) as usize;

const VS: &str = "#version 330 core
layout(location = 0) in vec3 pos;
layout(location = 1) in vec4 nrm;          // normal (xyz) og hvor meget det svinger i vinden (w)
layout(location = 2) in vec4 col;          // farve (rgb) og himmelsynlighed (a)
layout(location = 3) in vec4 uvr;          // bladets UV, et tilfældigt tal pr. blad
layout(location = 4) in vec4 inst_a;       // træets fod (xyz) og drejning
layout(location = 5) in vec4 inst_b;       // størrelse, nuance, fase, bredde i forhold til højde
layout(location = 6) in vec4 inst_c;       // hældning (x, z), spejlvendt (-1/1)
uniform mat4 view;
uniform mat4 proj;
uniform float time;
out vec3 v_n;
out vec4 v_col;
out vec3 v_w;
out vec3 v_lp;
out float v_flex;
out float v_tint;
out vec3 v_uv;
void main() {
    float s = inst_b.x;
    float ca = cos(inst_a.w), sa = sin(inst_a.w);
    vec3 p = pos;
    vec3 n = nrm.xyz;
    p.x *= inst_c.z; n.x *= inst_c.z;            // spejlvendt
    p.xz *= inst_b.w;                             // bredde
    float h = clamp(p.y / 8.0, 0.0, 1.0);
    p.xz += inst_c.xy * (h * h * 8.0);            // træet hælder lidt
    // vind: et vindstød løber hen over skoven, hele træet bøjer lidt (mest foroven), og bladene dirrer hver for sig
    float gust = 0.55 + 0.45 * sin(time * 0.55 + inst_a.x * 0.045 + inst_a.z * 0.037);
    float t = time * 1.3 + inst_b.z;
    vec3 bend = vec3(sin(t + p.y * 0.3) * 0.5 + 0.3 * sin(time * 0.6 + inst_b.z), 0.0, cos(t * 0.8) * 0.3) * (h * h * 0.12 * (0.5 + gust));
    float fl = nrm.w;
    vec3 flutter = vec3(sin(time * 4.0 + dot(p, vec3(5.1, 7.3, 3.7)) + inst_b.z * 3.0),
                        cos(time * 3.3 + dot(p, vec3(3.3, 4.1, 6.1))),
                        sin(time * 3.7 + p.x * 9.0)) * (0.03 * fl * h * (0.4 + gust));
    p += bend + flutter;
    vec3 wp = vec3(ca * p.x + sa * p.z, p.y, -sa * p.x + ca * p.z) * s + inst_a.xyz;
    v_n = vec3(ca * n.x + sa * n.z, n.y, -sa * n.x + ca * n.z);
    v_col = col;
    v_w = wp;
    v_lp = pos;
    v_flex = fl;
    v_tint = inst_b.y;
    v_uv = uvr.xyz;
    gl_Position = proj * (view * vec4(wp, 1.0));
}
";

const FS: &str = "#version 330 core
in vec3 v_n;
in vec4 v_col;
in vec3 v_w;
in vec3 v_lp;
in float v_flex;
in float v_tint;
in vec3 v_uv;
uniform vec3 eye;
uniform vec3 sun;
out vec4 color;

float hash(vec3 p) {
    p = fract(p * 0.3183099 + 0.1);
    p *= 17.0;
    return fract(p.x * p.y * p.z * (p.x + p.y + p.z));
}
float vnoise(vec3 p) {
    vec3 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(mix(hash(i), hash(i + vec3(1, 0, 0)), f.x), mix(hash(i + vec3(0, 1, 0)), hash(i + vec3(1, 1, 0)), f.x), f.y),
               mix(mix(hash(i + vec3(0, 0, 1)), hash(i + vec3(1, 0, 1)), f.x), mix(hash(i + vec3(0, 1, 1)), hash(i + vec3(1, 1, 1)), f.x), f.y), f.z);
}

void main() {
    vec3 to_eye = eye - v_w;
    float dist = length(to_eye);
    vec3 v = to_eye / dist;
    vec3 n = normalize(v_n);
    bool back = dot(n, v) < 0.0;
    if (back) n = -n;                                // blade er enkeltsidede ark: begge sider lyses
    vec3 l = normalize(sun);
    bool leaf = v_flex > 0.01;
    float ao = v_col.a;
    float alpha = 1.0;
    vec3 base = v_col.rgb;
    float diff, trans = 0.0, gloss = 0.0;
    if (leaf) {
        // bladets omrids: spids oval, bredest nær roden, med en lidt takket kant. u er på tværs, v langs bladet
        float x = abs(v_uv.x - 0.5) * 2.0;
        float t = clamp(v_uv.y, 0.0, 1.0);
        float w = pow(max(sin(3.14159 * pow(t, 0.72)), 0.0), 0.7);
        w *= 1.0 + 0.05 * sin(t * 64.0 + v_uv.z * 40.0) * smoothstep(0.1, 0.35, t);
        float edge = w - x;
        float fw = max(fwidth(edge), 1e-4);
        alpha = clamp(edge / fw + 0.5, 0.0, 1.0);
        if (alpha <= 0.0) discard;
        // nerver: en lys midterrib og skrå sidenerver, der falder bort på afstand (ellers flimrer de)
        float detail = clamp(1.0 - fwidth(t) * 22.0, 0.0, 1.0);
        float rib = (1.0 - smoothstep(0.0, 0.05, x)) * (1.0 - t * 0.5);
        float side = abs(fract((t - x * 0.30) * 6.5) - 0.5);
        float veins = (1.0 - smoothstep(0.0, 0.07, side)) * (1.0 - x * 0.6) * smoothstep(0.1, 0.25, t) * (1.0 - smoothstep(0.7, 0.95, t));
        base *= 1.0 + detail * (0.55 * rib + 0.28 * veins);
        base *= 0.82 + 0.28 * t;                                           // mørkere mod roden
        base *= 1.0 + 0.12 * (v_uv.z - 0.5);                               // hvert blad lidt for sig
        // nuance pr. træ og lidt gulning (nogle træer er lysere)
        base *= vec3(0.88 + 0.3 * v_tint, 0.95 + 0.1 * v_tint, 0.9 - 0.25 * v_tint);
        if (back) base = mix(base, vec3(dot(base, vec3(0.33))) * vec3(1.05, 1.1, 0.8), 0.35) * 1.12;   // undersiden er lysere og mattere
        diff = pow(clamp(dot(n, l) * 0.5 + 0.5, 0.0, 1.0), 1.7);          // blødt: bladene er tynde og ujævne
        trans = pow(max(dot(-v, l), 0.0), 3.0) * (back ? 0.9 : 0.55);     // lys gennem bladene, når solen står bag dem
        gloss = pow(max(dot(reflect(-l, n), v), 0.0), 28.0) * 0.16;
    } else {
        // bark: furer og plader, der løber langs stammen eller grenen. Støjen regnes i et rum, hvor retningen er strakt 6 gange ud
        // (retningen er bagt ind i hvert hjørne), så sprækkerne bliver lange og ikke prikker. Støj er dyrt, og detaljerne ses ikke
        // på afstand, så længere væk end 35 m bruges kun den grove del
        vec3 ax = vec3(v_uv.x * 2.0 - 1.0, 0.0, v_uv.y * 2.0 - 1.0);
        ax.y = sqrt(max(1.0 - dot(ax.xz, ax.xz), 0.0));
        ax = normalize(ax);
        vec3 q = v_lp - ax * dot(v_lp, ax) * (1.0 - 1.0 / 6.0);
        float bl = vnoise(v_lp * 4.0);
        float cracks = 0.5, k = 0.0;
        base *= 2.0;                                                                                 // barken er lysere end den gennemsnitlige vertexfarve
        if (dist < 35.0) {
            k = 1.0 - smoothstep(18.0, 35.0, dist);
            // to størrelser furer: brede plader og fine revner; en revne er der, hvor støjen er nær 0,5
            float f1 = vnoise(q * 7.0);
            float f2 = vnoise(q * 19.0 + 5.0);
            float r1 = 1.0 - abs(2.0 * f1 - 1.0);
            float r2 = 1.0 - abs(2.0 * f2 - 1.0);
            cracks = mix(0.5, clamp(smoothstep(0.25, 0.95, r1) * 0.7 + r2 * 0.3, 0.0, 1.0), k);
            float fine = vnoise(q * 90.0);
            base *= mix(1.0, (0.34 + 1.10 * pow(cracks, 2.0)) * (0.8 + 0.4 * fine), k);          // revnerne er mørke, pladerne lysere
            // lav og lyse pletter af laver
            float lichen = smoothstep(0.62, 0.78, vnoise(v_lp * 7.0 + 11.0)) * smoothstep(0.3, 0.7, cracks);
            base = mix(base, vec3(0.42, 0.45, 0.33), lichen * 0.55 * k);
            // lidt mos og alger nederst på stammen
            float moss = smoothstep(1.1, 0.0, v_lp.y) * smoothstep(0.35, 0.65, vnoise(v_lp * 6.0 + 3.0));
            base = mix(base, vec3(0.10, 0.18, 0.05), moss * 0.35 * k);
            if (dist < 14.0) {
                // normalen følger revnerne: hældning ud fra støjens gradient (strakt langs grenen)
                float e = 0.004;
                vec3 g = vec3(vnoise((q + vec3(e, 0, 0)) * 7.0) - f1, vnoise((q + vec3(0, e, 0)) * 7.0) - f1, vnoise((q + vec3(0, 0, e)) * 7.0) - f1) / e;
                g = g - ax * dot(g, ax) * (1.0 - 1.0 / 6.0);
                g -= n * dot(g, n);
                n = normalize(n - g * 0.012 * (1.0 - smoothstep(8.0, 14.0, dist)) + (vec3(vnoise(v_lp * 60.0), vnoise(v_lp * 60.0 + 7.0), vnoise(v_lp * 60.0 + 13.0)) - 0.5) * 0.18);
            }
        }
        base *= 0.82 + 0.36 * bl;
        ao = mix(ao, 0.45 + 0.55 * ao, 0.7) * mix(1.0, 0.6 + 0.4 * cracks, k);                                                    // revnerne ligger i skygge
        diff = max(dot(n, l), 0.0);
        gloss = pow(max(dot(reflect(-l, n), v), 0.0), 10.0) * 0.03;
    }
    float sunvis = 0.08 + 0.92 * smoothstep(0.08, 0.62, ao);                // dybt i kronen når solen ikke ind
    float ambo = mix(0.45, 1.0, ao);                                        // og himlens lys når heller ikke ind
    vec3 sky_amb = mix(vec3(0.20, 0.22, 0.19), vec3(0.36, 0.47, 0.66), n.y * 0.5 + 0.5);
    vec3 c = base * (sky_amb * 1.5 * ambo + vec3(1.0, 0.93, 0.80) * diff * 1.2 * sunvis)
           + base * vec3(0.9, 1.0, 0.45) * trans * sunvis
           + vec3(1.0, 0.95, 0.85) * gloss * sunvis;
    vec3 haze = vec3(0.66, 0.77, 0.90);
    c = mix(c, haze, 1.0 - exp(-dist * 0.0028));
    color = vec4(c, alpha);
}
";

/// Et træ: foden, drejning, størrelse, facon, nuance og vindens fase.
#[derive(Clone, Copy)]
pub struct Tree {
    pub pos: Vec3,
    pub yaw: f32,
    pub scale: f32,
    /// Bredde i forhold til højde, hvor meget det hælder (x, z), og om det er spejlvendt (-1 eller 1).
    pub aspect: f32,
    pub lean: (f32, f32),
    pub mirror: f32,
    pub tint: f32,
    pub phase: f32,
}

/// Et detaljeniveau på grafikkortet: modellen og en buffer med de træer, der tegnes i dette billede.
struct Lod {
    vao: u32,
    buffers: [u32; 3], // hjørner, indekser, træer
    indices: i32,
}

pub struct Trees {
    gl: Gl,
    prog: u32,
    lods: Vec<Lod>,
    trees: Vec<Tree>,
    /// Træernes data pr. detaljeniveau i dette billede (`PER_TREE` tal pr. træ).
    batches: Vec<Vec<f32>>,
    /// Hvor mange træer der blev tegnet i sidste billede (pr. detaljeniveau).
    pub drawn: [usize; LOD_COUNT],
}

// ------------------------------------------------------------------------------ støj til lunde --
fn hash2(x: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393).wrapping_add((z as u32).wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFFFF) as f32 / 16_777_216.0
}

/// Glat værdistøj (0..1).
fn noise(x: f32, z: f32) -> f32 {
    let (ix, iz) = (x.floor(), z.floor());
    let (fx, fz) = (x - ix, z - iz);
    let (fx, fz) = (fx * fx * (3.0 - 2.0 * fx), fz * fz * (3.0 - 2.0 * fz));
    let (ix, iz) = (ix as i32, iz as i32);
    let a = hash2(ix, iz) * (1.0 - fx) + hash2(ix + 1, iz) * fx;
    let b = hash2(ix, iz + 1) * (1.0 - fx) + hash2(ix + 1, iz + 1) * fx;
    a * (1.0 - fz) + b * fz
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Finder steder til træer: lunde på græs og jord over vandet.
fn place(sim: &GpuWorld, avoid: (f32, f32)) -> Vec<Tree> {
    let mut state = 0x2545_F491u32;
    let mut rnd = move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f32 / 16_777_216.0
    };
    // kandidater på et forskudt net (rækkerne holdes på et fast net på 0,5 m, så de kan læses få gange)
    let step = 2.4;
    let n = (TERRAIN_SIZE / step) as i32;
    let mut cands = Vec::new();
    for j in 0..n {
        for i in 0..n {
            let x = (i as f32 + rnd()) * step;
            let z = (((j as f32 + rnd()) * step) / 0.5).round() * 0.5;
            if x > 1.0 && z > 1.0 && x < TERRAIN_SIZE - 1.0 && z < TERRAIN_SIZE - 1.0 {
                cands.push((x, z));
            }
        }
    }
    let ground = sim.ground_at(&cands);
    // rækkefølgen blandes, så et loft på antallet ikke fylder den ene ende af øen op først
    let mut order: Vec<usize> = (0..cands.len()).collect();
    for k in (1..order.len()).rev() {
        order.swap(k, (rnd() * (k + 1) as f32) as usize % (k + 1));
    }
    let mut trees: Vec<Tree> = Vec::new();
    for &c in &order {
        let ((x, z), (h, slope, cover)) = (cands[c], ground[c]);
        if trees.len() >= MAX_TREES {
            break;
        }
        let above = h - SEA;
        let ok_ground = (cover == 5 || cover == 1) && above > 1.2 && above < 18.0 && slope < 0.45;
        // lunde: tæt hvor støjen er høj, ellers kun enkelte træer
        let density = smoothstep(0.40, 0.58, noise(x * 0.045 + 3.0, z * 0.045 + 9.0)) * 0.95 + 0.08;
        let (dx, dz) = (x - avoid.0, z - avoid.1);
        if !ok_ground || rnd() > density || dx * dx + dz * dz < 7.0 * 7.0 {
            continue;
        }
        if trees.iter().any(|t| (t.pos.x - x).powi(2) + (t.pos.z - z).powi(2) < MIN_SPACING * MIN_SPACING) {
            continue;
        }
        // størrelsen: de fleste mellemstore, få små og store; bredden følger ikke altid højden
        let scale = 0.65 + 0.35 * (rnd() + rnd()) * 1.05;
        let aspect = 0.82 + 0.38 * rnd();
        let lean = ((rnd() - 0.5) * 0.045, (rnd() - 0.5) * 0.045);
        let mirror = if rnd() < 0.5 { -1.0 } else { 1.0 };
        trees.push(Tree { pos: Vec3::new(x, h - 0.04 * scale, z), yaw: rnd() * std::f32::consts::TAU, scale, aspect, lean, mirror, tint: rnd(), phase: rnd() * 6.28 });
    }
    trees
}

fn read_u32(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}

impl Trees {
    /// Indlæser modellen og placerer træerne på øen (`avoid`: et sted uden træer, f.eks. der hvor man starter).
    pub fn new(gl: Gl, sim: &GpuWorld, avoid: (f32, f32)) -> Result<Trees, String> {
        if &MODEL[0..4] != b"TRE2" {
            return Err("tree.bin er ikke et træ".to_string());
        }
        let trees = place(sim, avoid);
        let lod_count = read_u32(MODEL, 4);
        let mut at = 8;
        let mut lods = Vec::new();
        for _ in 0..lod_count {
            let (nv, ni) = (read_u32(MODEL, at), read_u32(MODEL, at + 4));
            at += 8;
            let verts = &MODEL[at..at + nv * VERTEX];
            at += nv * VERTEX;
            let idx = &MODEL[at..at + ni * 4];
            at += ni * 4;
            let mut lod = Lod { vao: 0, buffers: [0; 3], indices: ni as i32 };
            unsafe {
                (gl.glGenVertexArrays)(1, &mut lod.vao);
                (gl.glGenBuffers)(3, lod.buffers.as_mut_ptr());
                (gl.glBindVertexArray)(lod.vao);
                (gl.glBindBuffer)(ARRAY_BUFFER, lod.buffers[0]);
                (gl.glBufferData)(ARRAY_BUFFER, verts.len() as isize, verts.as_ptr() as *const c_void, STATIC_DRAW);
                (gl.glVertexAttribPointer)(0, 3, FLOAT, 0, VERTEX as i32, std::ptr::null());
                (gl.glVertexAttribPointer)(1, 4, BYTE, 1, VERTEX as i32, 12 as *const c_void);
                (gl.glVertexAttribPointer)(2, 4, UNSIGNED_BYTE, 1, VERTEX as i32, 16 as *const c_void);
                (gl.glVertexAttribPointer)(3, 4, UNSIGNED_BYTE, 1, VERTEX as i32, 20 as *const c_void);
                for loc in 0..4 {
                    (gl.glEnableVertexAttribArray)(loc);
                }
                (gl.glBindBuffer)(ELEMENT_ARRAY_BUFFER, lod.buffers[1]);
                (gl.glBufferData)(ELEMENT_ARRAY_BUFFER, idx.len() as isize, idx.as_ptr() as *const c_void, STATIC_DRAW);
                // træerne (en række pr. billede): tre vec4 pr. træ, nye for hvert træ (ikke for hvert hjørne)
                (gl.glBindBuffer)(ARRAY_BUFFER, lod.buffers[2]);
                (gl.glBufferData)(ARRAY_BUFFER, (trees.len().max(1) * PER_TREE * 4) as isize, std::ptr::null(), DYNAMIC_DRAW);
                for (loc, offset) in [(4u32, 0usize), (5, 16), (6, 32)] {
                    (gl.glVertexAttribPointer)(loc, 4, FLOAT, 0, (PER_TREE * 4) as i32, offset as *const c_void);
                    (gl.glEnableVertexAttribArray)(loc);
                    (gl.glVertexAttribDivisor)(loc, 1);
                }
            }
            lods.push(lod);
        }
        if lods.len() != LOD_COUNT {
            return Err("tree.bin skal have fire detaljeniveauer".to_string());
        }
        Ok(Trees { gl, prog: compile_program(&gl, VS, FS)?, lods, trees, batches: vec![Vec::new(); LOD_COUNT], drawn: [0; LOD_COUNT] })
    }

    /// Skyggerne fra kronerne på jorden som et gråtonebillede (`SHADE_CELL` meter pr. pixel, `SHADE_SIZE` pixels på hver led),
    /// som landskabets shader bruger: solen står fast, så skyggerne lægges ind én gang. Hver krone er en kugle, hvis skygge er en
    /// aflang oval i solens retning; midten er mørkest.
    pub fn shade_map(&self, sun: Vec3) -> Vec<u8> {
        let mut map = vec![0.0f32; SHADE_SIZE * SHADE_SIZE];
        let s = sun.normalized();
        let (dx, dz) = (-s.x / s.y, -s.z / s.y);
        let len = (dx * dx + dz * dz).sqrt().max(1e-4);
        let (ux, uz) = (dx / len, dz / len);
        for t in &self.trees {
            let (rc, hc) = (3.1 * t.scale * t.aspect, 4.9 * t.scale);
            let (cx, cz) = (t.pos.x + dx * hc, t.pos.z + dz * hc);
            let along = rc * (1.0 + len); // kuglen set fra solen: oval, jo lavere solen står
            let reach = along + 0.5;
            let (x0, x1) = (((cx - reach) / SHADE_CELL).floor().max(0.0) as usize, ((cx + reach) / SHADE_CELL).ceil().min(SHADE_SIZE as f32 - 1.0) as usize);
            let (z0, z1) = (((cz - reach) / SHADE_CELL).floor().max(0.0) as usize, ((cz + reach) / SHADE_CELL).ceil().min(SHADE_SIZE as f32 - 1.0) as usize);
            for j in z0..=z1 {
                for i in x0..=x1 {
                    let (px, pz) = ((i as f32 + 0.5) * SHADE_CELL - cx, (j as f32 + 0.5) * SHADE_CELL - cz);
                    let (a, b) = ((px * ux + pz * uz) / along, (-px * uz + pz * ux) / rc);
                    let rho = (a * a + b * b).sqrt();
                    let v = smoothstep(1.0, 0.45, rho);
                    let cell = &mut map[j * SHADE_SIZE + i];
                    *cell = 1.0 - (1.0 - *cell) * (1.0 - v); // flere kroner oven i hinanden mørkner mere
                }
            }
        }
        map.iter().map(|&v| (v * 255.0).round() as u8).collect()
    }

    pub fn count(&self) -> usize {
        self.trees.len()
    }

    /// Stammerne som cirkler (x, z, radius), som spilleren ikke kan gå igennem.
    pub fn trunks(&self) -> impl Iterator<Item = (f32, f32, f32)> + '_ {
        self.trees.iter().map(|t| (t.pos.x, t.pos.z, TRUNK_RADIUS * t.scale * t.aspect))
    }

    /// Tegner de træer, der er i synsfeltet, hver med det detaljeniveau afstanden giver.
    pub fn draw(&mut self, view: &Mat4, proj: &Mat4, eye: Vec3, sun: Vec3, time: f32) {
        let (tan_x, tan_y) = (1.0 / proj.0[0], 1.0 / proj.0[5]);
        let m = &view.0;
        for b in self.batches.iter_mut() {
            b.clear();
        }
        for t in &self.trees {
            // en kugle om hele træet, i kameraets koordinater
            let c = Vec3::new(t.pos.x, t.pos.y + MODEL_HEIGHT * 0.5 * t.scale, t.pos.z);
            let r = MODEL_HEIGHT * 0.62 * t.scale * t.aspect.max(1.0);
            let vx = m[0] * c.x + m[4] * c.y + m[8] * c.z + m[12];
            let vy = m[1] * c.x + m[5] * c.y + m[9] * c.z + m[13];
            let vz = m[2] * c.x + m[6] * c.y + m[10] * c.z + m[14];
            let d = -vz;
            if d + r < 0.02 || d - r > 1500.0 || vx.abs() > d * tan_x + r * (1.0 + tan_x * tan_x).sqrt() || vy.abs() > d * tan_y + r * (1.0 + tan_y * tan_y).sqrt() {
                continue;
            }
            let dist = ((c.x - eye.x).powi(2) + (c.y - eye.y).powi(2) + (c.z - eye.z).powi(2)).sqrt();
            let lod = LOD_DISTANCES.iter().position(|&d| dist < d + r * 0.3).unwrap_or(LOD_COUNT - 1);
            self.batches[lod].extend_from_slice(&[
                t.pos.x, t.pos.y, t.pos.z, t.yaw, //
                t.scale, t.tint, t.phase, t.aspect, //
                t.lean.0, t.lean.1, t.mirror, 0.0,
            ]);
        }
        let (gl, p) = (&self.gl, self.prog);
        let u = |name: &str| {
            let c = format!("{name}\0");
            unsafe { (gl.glGetUniformLocation)(p, c.as_ptr()) }
        };
        unsafe {
            (gl.glUseProgram)(p);
            (gl.glUniformMatrix4fv)(u("view"), 1, 0, view.0.as_ptr());
            (gl.glUniformMatrix4fv)(u("proj"), 1, 0, proj.0.as_ptr());
            (gl.glUniform1f)(u("time"), time);
            (gl.glUniform3f)(u("eye"), eye.x, eye.y, eye.z);
            (gl.glUniform3f)(u("sun"), sun.x, sun.y, sun.z);
            // bladenes dækning bliver til kantudjævning (virker når billedet har MSAA)
            (gl.glEnable)(SAMPLE_ALPHA_TO_COVERAGE);
            for (k, lod) in self.lods.iter().enumerate() {
                let n = self.batches[k].len() / PER_TREE;
                self.drawn[k] = n;
                if n == 0 {
                    continue;
                }
                (gl.glBindVertexArray)(lod.vao);
                (gl.glBindBuffer)(ARRAY_BUFFER, lod.buffers[2]);
                // tom bufferen først, så grafikkortet ikke skal vente på, at forrige billede er færdigt med at læse den
                (gl.glBufferData)(ARRAY_BUFFER, (self.trees.len().max(1) * PER_TREE * 4) as isize, std::ptr::null(), DYNAMIC_DRAW);
                (gl.glBufferSubData)(ARRAY_BUFFER, 0, (n * PER_TREE * 4) as isize, self.batches[k].as_ptr() as *const c_void);
                (gl.glDrawElementsInstanced)(TRIANGLES, lod.indices, UNSIGNED_INT, std::ptr::null(), n as i32);
            }
            (gl.glDisable)(SAMPLE_ALPHA_TO_COVERAGE);
        }
    }

    pub fn delete(&self) {
        unsafe {
            (self.gl.glDeleteProgram)(self.prog);
            for lod in &self.lods {
                (self.gl.glDeleteVertexArrays)(1, &lod.vao);
                (self.gl.glDeleteBuffers)(3, lod.buffers.as_ptr());
            }
        }
    }
}
