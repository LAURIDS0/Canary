//! TRÆERNE: det realistiske løvtræ (se `tools/bake_tree.py`) spredt ud over øen i lunde.
//!
//! Det oprindelige træ har en million trekanter og er alt for tungt til hundredvis af træer, så det er bagt
//! om til tre detaljeniveauer i `tree.bin`:
//!
//! | LOD | afstand      | indhold                                                  |
//! |-----|--------------|----------------------------------------------------------|
//! | 0   | under 14 m   | stamme, grene og kviste, 25.000 blade (ca. 96.000 trekanter) |
//! | 1   | 14 - 45 m    | grove grene, 12.000 større blade (ca. 31.000 trekanter)  |
//! | 2   | over 45 m    | stamme og 1.200 store blade (ca. 3.400 trekanter)        |
//!
//! * Alle træer af samme detaljeniveau tegnes med ét kald (instancing): hvert træ er kun 8 tal (sted,
//!   drejning, størrelse, nuance, fase), og modellen ligger kun én gang på grafikkortet.
//! * Træer uden for synsfeltet tegnes slet ikke (en kugle om hvert træ tjekkes mod synsfeltet).
//! * Vinden (stammen bøjer lidt, bladene dirrer) regnes i vertex-shaderen, ikke på processoren.
//! * Træerne placeres én gang ved start: på græs og jord over vandet, ikke på stejle sider, i lunde (en glat
//!   støj afgør hvor tæt skoven er), og aldrig tættere på hinanden end 3 m.

use std::ffi::c_void;

use crate::engine::base::gl::*;
use crate::engine::base::math::{Mat4, Vec3};
use crate::engine::sim::world_gpu::{GpuWorld, SEA, TERRAIN_SIZE};

/// Modellen (bagt af `tools/bake_tree.py`).
const MODEL: &[u8] = include_bytes!("tree.bin");
/// Modellens højde (meter), før størrelsen varieres.
const MODEL_HEIGHT: f32 = 8.0;
/// Under disse afstande bruges de to fineste detaljeniveauer.
const LOD_NEAR: f32 = 14.0;
const LOD_MID: f32 = 45.0;
/// Stammens radius ved foden (meter, før størrelsen), og hvor tæt et træ må stå på et andet.
const TRUNK_RADIUS: f32 = 0.38;
const MIN_SPACING: f32 = 3.0;
/// Så mange træer højst.
const MAX_TREES: usize = 300;

const VS: &str = "#version 330 core
layout(location = 0) in vec3 pos;
layout(location = 1) in vec4 nrm;          // normal (xyz) og hvor meget det svinger i vinden (w)
layout(location = 2) in vec4 col;
layout(location = 3) in vec4 inst_a;       // træets fod (xyz) og drejning
layout(location = 4) in vec4 inst_b;       // størrelse, nuance, fase
uniform mat4 view;
uniform mat4 proj;
uniform float time;
out vec3 v_n;
out vec3 v_col;
out vec3 v_w;
out vec3 v_lp;
out float v_flex;
out float v_tint;
void main() {
    float s = inst_b.x;
    float ca = cos(inst_a.w), sa = sin(inst_a.w);
    vec3 p = pos;
    // vind: hele træet bøjer lidt (mest foroven), og bladene dirrer hver for sig
    float h = clamp(p.y / 8.0, 0.0, 1.0);
    float t = time * 1.3 + inst_b.z;
    vec3 bend = vec3(sin(t + p.y * 0.3) * 0.5 + 0.3 * sin(time * 0.6 + inst_b.z), 0.0, cos(t * 0.8) * 0.3) * (h * h * 0.10);
    float fl = nrm.w;
    vec3 flutter = vec3(sin(time * 4.0 + dot(p, vec3(5.1, 7.3, 3.7)) + inst_b.z * 3.0),
                        cos(time * 3.3 + dot(p, vec3(3.3, 4.1, 6.1))),
                        sin(time * 3.7 + p.x * 9.0)) * (0.035 * fl * h);
    p += bend + flutter;
    vec3 wp = vec3(ca * p.x + sa * p.z, p.y, -sa * p.x + ca * p.z) * s + inst_a.xyz;
    v_n = vec3(ca * nrm.x + sa * nrm.z, nrm.y, -sa * nrm.x + ca * nrm.z);
    v_col = col.rgb;
    v_w = wp;
    v_lp = pos;
    v_flex = fl;
    v_tint = inst_b.y;
    gl_Position = proj * (view * vec4(wp, 1.0));
}
";

const FS: &str = "#version 330 core
in vec3 v_n;
in vec3 v_col;
in vec3 v_w;
in vec3 v_lp;
in float v_flex;
in float v_tint;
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
    if (dot(n, v) < 0.0) n = -n;                    // blade er enkeltsidede ark: begge sider lyses
    vec3 l = normalize(sun);
    bool leaf = v_flex > 0.01;
    vec3 base = v_col;
    float diff, trans = 0.0;
    if (leaf) {
        // nuance pr. træ og lidt gulning (nogle træer er lysere)
        base *= vec3(0.88 + 0.3 * v_tint, 0.95 + 0.1 * v_tint, 0.9 - 0.2 * v_tint);
        diff = pow(dot(n, l) * 0.5 + 0.5, 2.0);     // blødt: bladene er tynde og ujævne
        trans = pow(max(dot(-v, l), 0.0), 3.0) * 0.45; // lys gennem bladene, når solen står bag dem
    } else {
        // bark: lodrette furer og pletter (stammen er kun grov i selve modellen)
        float st = vnoise(vec3(v_lp.x * 26.0, v_lp.y * 2.2, v_lp.z * 26.0));
        float bl = vnoise(v_lp * 5.0);
        base *= (0.55 + 0.9 * st) * (0.8 + 0.4 * bl);
        n = normalize(n + (vec3(vnoise(v_lp * 40.0), vnoise(v_lp * 40.0 + 7.0), vnoise(v_lp * 40.0 + 13.0)) - 0.5) * 0.35);
        diff = max(dot(n, l), 0.0);
    }
    vec3 sky_amb = mix(vec3(0.22, 0.23, 0.20), vec3(0.34, 0.44, 0.62), n.y * 0.5 + 0.5);
    vec3 c = base * (sky_amb * 1.05 + vec3(1.0, 0.93, 0.80) * diff * 1.05) + base * vec3(0.9, 1.0, 0.5) * trans;
    float spec = pow(max(dot(reflect(-l, n), v), 0.0), leaf ? 30.0 : 12.0);
    c += vec3(1.0, 0.95, 0.85) * spec * (leaf ? 0.10 : 0.03);
    vec3 haze = vec3(0.66, 0.77, 0.90);
    c = mix(c, haze, 1.0 - exp(-dist * 0.0028));
    color = vec4(c, 1.0);
}
";

/// Et træ: foden, drejning, størrelse, nuance og vindens fase.
#[derive(Clone, Copy)]
pub struct Tree {
    pub pos: Vec3,
    pub yaw: f32,
    pub scale: f32,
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
    /// Træernes data pr. detaljeniveau i dette billede (8 tal pr. træ).
    batches: [Vec<f32>; 3],
    /// Hvor mange træer der blev tegnet i sidste billede (pr. detaljeniveau).
    pub drawn: [usize; 3],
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
    let mut trees: Vec<Tree> = Vec::new();
    for (&(x, z), &(h, slope, cover)) in cands.iter().zip(&ground) {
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
        let scale = 0.7 + 0.65 * rnd();
        trees.push(Tree { pos: Vec3::new(x, h - 0.04 * scale, z), yaw: rnd() * std::f32::consts::TAU, scale, tint: rnd(), phase: rnd() * 6.28 });
    }
    trees
}

fn read_u32(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}

impl Trees {
    /// Indlæser modellen og placerer træerne på øen (`avoid`: et sted uden træer, f.eks. der hvor man starter).
    pub fn new(gl: Gl, sim: &GpuWorld, avoid: (f32, f32)) -> Result<Trees, String> {
        if &MODEL[0..4] != b"TRE1" {
            return Err("tree.bin er ikke et træ".to_string());
        }
        let trees = place(sim, avoid);
        let lod_count = read_u32(MODEL, 4);
        let mut at = 8;
        let mut lods = Vec::new();
        for _ in 0..lod_count {
            let (nv, ni) = (read_u32(MODEL, at), read_u32(MODEL, at + 4));
            at += 8;
            let verts = &MODEL[at..at + nv * 20];
            at += nv * 20;
            let idx = &MODEL[at..at + ni * 4];
            at += ni * 4;
            let mut lod = Lod { vao: 0, buffers: [0; 3], indices: ni as i32 };
            unsafe {
                (gl.glGenVertexArrays)(1, &mut lod.vao);
                (gl.glGenBuffers)(3, lod.buffers.as_mut_ptr());
                (gl.glBindVertexArray)(lod.vao);
                (gl.glBindBuffer)(ARRAY_BUFFER, lod.buffers[0]);
                (gl.glBufferData)(ARRAY_BUFFER, verts.len() as isize, verts.as_ptr() as *const c_void, STATIC_DRAW);
                (gl.glVertexAttribPointer)(0, 3, FLOAT, 0, 20, std::ptr::null());
                (gl.glVertexAttribPointer)(1, 4, BYTE, 1, 20, 12 as *const c_void);
                (gl.glVertexAttribPointer)(2, 4, UNSIGNED_BYTE, 1, 20, 16 as *const c_void);
                for loc in 0..3 {
                    (gl.glEnableVertexAttribArray)(loc);
                }
                (gl.glBindBuffer)(ELEMENT_ARRAY_BUFFER, lod.buffers[1]);
                (gl.glBufferData)(ELEMENT_ARRAY_BUFFER, idx.len() as isize, idx.as_ptr() as *const c_void, STATIC_DRAW);
                // træerne (en række pr. billede): to vec4 pr. træ, nye for hvert træ (ikke for hvert hjørne)
                (gl.glBindBuffer)(ARRAY_BUFFER, lod.buffers[2]);
                (gl.glBufferData)(ARRAY_BUFFER, (trees.len().max(1) * 32) as isize, std::ptr::null(), DYNAMIC_DRAW);
                for (loc, offset) in [(3u32, 0usize), (4, 16)] {
                    (gl.glVertexAttribPointer)(loc, 4, FLOAT, 0, 32, offset as *const c_void);
                    (gl.glEnableVertexAttribArray)(loc);
                    (gl.glVertexAttribDivisor)(loc, 1);
                }
            }
            lods.push(lod);
        }
        if lods.len() != 3 {
            return Err("tree.bin skal have tre detaljeniveauer".to_string());
        }
        Ok(Trees { gl, prog: compile_program(&gl, VS, FS)?, lods, trees, batches: [Vec::new(), Vec::new(), Vec::new()], drawn: [0; 3] })
    }

    pub fn count(&self) -> usize {
        self.trees.len()
    }

    /// Stammerne som cirkler (x, z, radius), som spilleren ikke kan gå igennem.
    pub fn trunks(&self) -> impl Iterator<Item = (f32, f32, f32)> + '_ {
        self.trees.iter().map(|t| (t.pos.x, t.pos.z, TRUNK_RADIUS * t.scale))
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
            let r = MODEL_HEIGHT * 0.62 * t.scale;
            let vx = m[0] * c.x + m[4] * c.y + m[8] * c.z + m[12];
            let vy = m[1] * c.x + m[5] * c.y + m[9] * c.z + m[13];
            let vz = m[2] * c.x + m[6] * c.y + m[10] * c.z + m[14];
            let d = -vz;
            if d + r < 0.02 || d - r > 1500.0 || vx.abs() > d * tan_x + r * (1.0 + tan_x * tan_x).sqrt() || vy.abs() > d * tan_y + r * (1.0 + tan_y * tan_y).sqrt() {
                continue;
            }
            let dist = ((c.x - eye.x).powi(2) + (c.y - eye.y).powi(2) + (c.z - eye.z).powi(2)).sqrt();
            let lod = if dist < LOD_NEAR + r * 0.3 { 0 } else if dist < LOD_MID + r * 0.3 { 1 } else { 2 };
            self.batches[lod].extend_from_slice(&[t.pos.x, t.pos.y, t.pos.z, t.yaw, t.scale, t.tint, t.phase, 0.0]);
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
            for (k, lod) in self.lods.iter().enumerate() {
                let n = self.batches[k].len() / 8;
                self.drawn[k] = n;
                if n == 0 {
                    continue;
                }
                (gl.glBindVertexArray)(lod.vao);
                (gl.glBindBuffer)(ARRAY_BUFFER, lod.buffers[2]);
                (gl.glBufferSubData)(ARRAY_BUFFER, 0, (n * 32) as isize, self.batches[k].as_ptr() as *const c_void);
                (gl.glDrawElementsInstanced)(TRIANGLES, lod.indices, UNSIGNED_INT, std::ptr::null(), n as i32);
            }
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
