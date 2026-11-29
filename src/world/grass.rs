//! GRÆS: rigtige græsstrå på alt det underlag, der er græs. Det er ikke en tekstur: hvert strå er en lille bøjet
//! trekantstrimmel (fire led, spids foroven), og der tegnes over hundrede tusind ad gangen.
//!
//! * **Intet ligger gemt.** Stråenes sted regnes i vertex-shaderen ud fra et fast net af celler omkring kameraet (cellens nummer
//!   er et tilfældigt tal), så de står stille på jorden, når man går, og nye celler kommer til i kanten. Højden slås op i
//!   underlaget, så strå følger bakkerne, og de forsvinder af sig selv, hvor underlaget ikke længere er græs (man har
//!   gravet, hældt jord ud, trillebørens hjul har revet det op), under vand og på stejle sider.
//! * **To ringe:** tæt på (under 9 m) er der mange fine strå; længere ude færre og højere, og det yderste stykke aftager i højden, så
//!   strå ikke popper op. Længere væk end ca. 40 m er det underlagets egen græsfarve, der ses.
//! * **Levende:** hvert strå har sin egen højde, bredde, retning, hældning og farve (nogle er tørre og gule), der er lave pletter og
//!   høje tuer, vindstød løber hen over engen, og strå bøjer væk og trædes ned, hvor man går.
//! * **Lyset passer til jorden:** strå bruger jordens egen normal, så de har samme lys og skygge som underlaget under dem, er mørke
//!   nederst og lyse foroven, og solen skinner igennem spidserne, når den står bagved. Under trækronerne (skyggekortet) er der færre strå.

use crate::engine::base::gl::*;
use crate::engine::base::math::{Mat4, Vec3};
use crate::engine::sim::world_gpu::{FINE_CELL, FINE_COUNT, FX, SEA, TERRAIN_SIZE};

use super::render::material_look;

const VS: &str = "#version 430 core
layout(std430, binding = 0) buffer Terr { uint tu[]; };
uniform mat4 view;
uniform mat4 proj;
uniform vec3 eye;
uniform vec2 heading;           // retningen man kigger i (vandret, længde 1)
uniform vec3 player;
uniform float time;
uniform float cell;             // cellens sidelængde (meter)
uniform ivec2 row;              // første celle i denne række (x, z), instansen tæller celler videre i x
uniform int blades;             // strå i hver celle
uniform float r_in;             // ringen: fra og til (meter)
uniform float r_out;
uniform vec3 sun;
uniform vec3 grass_a;
uniform vec3 grass_b;
uniform sampler2D tree_shade;
const int FX = @FX@;
const int NF = @NF@;
const float FINE = @FINE@;
const float SEA = @SEA@;
const float SIZE = @SIZE@;
out vec3 v_col;
out vec3 v_n;
out vec3 v_w;
out float v_t;
out float v_lit;
out float v_dry;

uint ihash(uint x) {
    x ^= x >> 16; x *= 0x7feb352dU;
    x ^= x >> 15; x *= 0x846ca68bU;
    x ^= x >> 16;
    return x;
}
float rnd(uint seed, uint k) { return float(ihash(seed * 747796405u + k * 2891336453u + 1013904223u) & 0xFFFFFFu) / 16777216.0; }
float hgt(ivec2 c) { return float(tu[clamp(c.y, 0, FX - 1) * FX + clamp(c.x, 0, FX - 1)]) * 1e-6; }

void collapse() { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); v_col = vec3(0.0); v_n = vec3(0.0, 1.0, 0.0); v_w = vec3(0.0); v_t = 0.0; v_lit = 1.0; v_dry = 0.0; }

void main() {
    int blade = gl_VertexID / 15;
    int local = gl_VertexID % 15;
    int si = local / 3 + local % 3;                 // hjørne i strimlen (0..6)
    if (blade >= blades) { collapse(); return; }
    ivec2 cc = ivec2(row.x + gl_InstanceID, row.y);
    uint seed = uint(cc.x * 73856093) ^ uint(cc.y * 19349663) ^ uint(blade * 83492791);
    vec2 pos = (vec2(cc) + vec2(rnd(seed, 1u), rnd(seed, 2u))) * cell;
    vec2 dv = pos - eye.xz;
    float d = length(dv);
    if (d > r_out || d < r_in || pos.x < 0.2 || pos.y < 0.2 || pos.x > SIZE - 0.2 || pos.y > SIZE - 0.2) { collapse(); return; }
    // uden for synsfeltet (med god margin): spar arbejdet
    if (d > 3.0 && dot(dv, heading) < 0.40 * d) { collapse(); return; }
    ivec2 ic = ivec2(pos / FINE);
    uint cover = tu[NF + ic.y * FX + ic.x] & 255u;
    float y = hgt(ic);
    if (cover != 5u || y < SEA + 0.25) { collapse(); return; }
    vec2 uvs = pos / SIZE;
    float ts = texture(tree_shade, uvs).r;
    if (rnd(seed, 3u) < 0.72 * ts) { collapse(); return; }          // færre strå i skyggen under trækronerne
    // jordens hældning og normal (bruges til lyset og til at undgå stejle sider)
    float e = 4.0 * FINE;
    float hx = hgt(ic + ivec2(4, 0)) - hgt(ic - ivec2(4, 0));
    float hz = hgt(ic + ivec2(0, 4)) - hgt(ic - ivec2(0, 4));
    vec3 ng = normalize(vec3(-hx, 2.0 * e, -hz));
    if (ng.y < 0.62) { collapse(); return; }

    // lave pletter og høje tuer
    float meadow = 0.5 + 0.5 * sin(pos.x * 0.37 + sin(pos.y * 0.21) * 2.0) * sin(pos.y * 0.29 + sin(pos.x * 0.17) * 1.7);
    float h1 = rnd(seed, 4u), h2 = rnd(seed, 5u), h3 = rnd(seed, 6u), h4 = rnd(seed, 7u);
    float fade = 1.0 - smoothstep(0.72 * r_out, r_out, d);
    float H = (0.13 + 0.30 * h1 * h1 + 0.22 * meadow * h2) * fade;
    float yaw = rnd(seed, 8u) * 6.2831853;
    vec2 dir = vec2(cos(yaw), sin(yaw));
    vec2 sidev = vec2(-dir.y, dir.x);
    float lean = 0.10 + 0.55 * h3 * h3;
    float w0 = (0.0085 + 0.0075 * h4) * (1.0 + 0.7 * smoothstep(8.0, 30.0, d));   // længere væk lidt bredere (ellers flimrer de)

    // hvor i strået dette hjørne sidder
    float t = si == 6 ? 1.0 : float(si / 2) / 3.0;
    float sd = si == 6 ? 0.0 : (si % 2 == 0 ? -1.0 : 1.0);
    float width = w0 * (1.0 - t * t) * (1.0 - 0.15 * t);

    // vind og at blive trådt ned
    vec2 wdir = vec2(0.82, 0.57);
    float gust = sin(time * 1.6 + pos.x * 0.33 + pos.y * 0.25) + 0.5 * sin(time * 3.3 + pos.x * 1.25 - pos.y * 0.9) + 0.25 * sin(time * 6.1 + pos.x * 3.1 + pos.y * 2.3 + h1 * 6.0);
    vec2 sway = wdir * (0.05 * gust + 0.04) * H * t * t;
    vec2 away = pos - player.xz;
    float pd = length(away);
    float push = smoothstep(0.75, 0.12, pd) * smoothstep(player.y - 0.5, player.y + 0.4, y + 0.3);
    vec2 trample = (pd > 1e-3 ? away / pd : vec2(0.0)) * push * 0.55 * H * t * t;
    float Hh = H * (1.0 - 0.45 * push * t);

    vec3 P = vec3(pos.x, y, pos.y);
    P.y += Hh * t * (1.0 - 0.35 * lean * t);
    P.xz += dir * lean * H * t * t + sway + trample + sidev * sd * width;

    // farve: mørk nederst, lys foroven, hvert strå lidt for sig, enkelte tørre
    float dry = step(0.90, rnd(seed, 9u)) * (0.5 + 0.5 * rnd(seed, 10u));
    float dry_patch = smoothstep(0.55, 0.9, 0.5 + 0.5 * sin(pos.x * 0.12 + 1.3) * sin(pos.y * 0.10 + 0.4));
    dry = max(dry, dry_patch * 0.55);
    vec3 base = mix(grass_a, grass_b, rnd(seed, 11u));
    vec3 green = mix(base * 0.30, base * 1.85 + vec3(0.03, 0.06, 0.0), pow(t, 0.8));
    vec3 straw = mix(vec3(0.20, 0.16, 0.06), vec3(0.62, 0.52, 0.22), t);
    v_col = mix(green, straw, dry);
    v_n = ng;
    v_w = P;
    v_t = t;
    v_lit = 1.0 - ts * 0.7;
    v_dry = dry;
    gl_Position = proj * (view * vec4(P, 1.0));
}
";

const FS: &str = "#version 430 core
in vec3 v_col;
in vec3 v_n;
in vec3 v_w;
in float v_t;
in float v_lit;
in float v_dry;
uniform vec3 eye;
uniform vec3 sun;
out vec4 color;
void main() {
    vec3 to_eye = eye - v_w;
    float dist = length(to_eye);
    vec3 v = to_eye / dist;
    vec3 l = normalize(sun);
    vec3 n = normalize(v_n);
    float ao = 0.50 + 0.50 * v_t;
    float diff = max(dot(n, l), 0.0) * 0.75 + 0.25 * max(dot(vec3(0.0, 1.0, 0.0), l), 0.0);     // strå lyses fra alle sider lidt
    vec3 sky = vec3(0.78, 0.88, 1.0) * 0.52 * (0.65 + 0.35 * n.y);
    vec3 sunc = vec3(1.0, 0.94, 0.84) * 0.95 * diff * v_lit;
    float trans = pow(max(dot(-v, l), 0.0), 3.0) * (0.25 + 0.75 * v_t) * 0.9 * v_lit * (1.0 - 0.6 * v_dry);   // solen skinner igennem
    vec3 c = v_col * (sky * ao + sunc * (0.6 + 0.4 * v_t)) + v_col * vec3(0.8, 1.0, 0.35) * trans;
    c += vec3(1.0, 0.96, 0.85) * pow(max(dot(reflect(-l, n), v), 0.0), 24.0) * 0.07 * v_t * v_lit;
    c = mix(c, vec3(0.66, 0.77, 0.90), 1.0 - exp(-dist * 0.0028));
    color = vec4(c, 1.0);
}
";

/// De to ringe: (celle, afstand fra, afstand til, strå pr. celle).
const RINGS: [(f32, f32, f32, i32); 2] = [(0.11, 0.0, 9.0, 4), (0.30, 8.0, 38.0, 3)];
/// Synsfeltets halve vinkel (radianer) som der tegnes inden for (med god margin), og den nærmeste afstand der tegnes hele vejen rundt.
const WEDGE: f32 = 1.19;
const ALL_ROUND: f32 = 3.0;

/// Skæringen af [lo, hi] med de x, hvor a * x >= b.
fn clip(lo: f32, hi: f32, a: f32, b: f32) -> (f32, f32) {
    if a.abs() < 1e-6 {
        return if b <= 0.0 { (lo, hi) } else { (1.0, 0.0) };
    }
    let x = b / a;
    if a > 0.0 { (lo.max(x), hi) } else { (lo, hi.min(x)) }
}

pub struct Grass {
    gl: Gl,
    c: Gl43,
    prog: u32,
    vao: u32,
}

impl Grass {
    pub fn new(gl: Gl, c: Gl43) -> Result<Grass, String> {
        let src = VS
            .replace("@FX@", &FX.to_string())
            .replace("@NF@", &FINE_COUNT.to_string())
            .replace("@FINE@", &format!("{FINE_CELL:e}"))
            .replace("@SEA@", &format!("{SEA:e}"))
            .replace("@SIZE@", &format!("{TERRAIN_SIZE:e}"));
        let mut vao = 0;
        unsafe { (gl.glGenVertexArrays)(1, &mut vao) };
        Ok(Grass { gl, c, prog: compile_program(&gl, &src, FS)?, vao })
    }

    /// Tegner græsset omkring `eye`. Underlaget skal ligge i `terrain_buffer`, og skyggekortet (træernes skygger) i tekstur 0.
    pub fn draw(&self, terrain_buffer: u32, view: &Mat4, proj: &Mat4, eye: Vec3, dir: Vec3, player: Vec3, sun: Vec3, time: f32) {
        let (gl, p) = (&self.gl, self.prog);
        let u = |name: &str| {
            let c = format!("{name}\0");
            unsafe { (gl.glGetUniformLocation)(p, c.as_ptr()) }
        };
        let (a, b, _, _) = material_look(5);
        let h = (dir.x * dir.x + dir.z * dir.z).sqrt().max(1e-3);
        unsafe {
            (gl.glUseProgram)(p);
            (self.c.glBindBufferBase)(SHADER_STORAGE_BUFFER, 0, terrain_buffer);
            (gl.glUniformMatrix4fv)(u("view"), 1, 0, view.0.as_ptr());
            (gl.glUniformMatrix4fv)(u("proj"), 1, 0, proj.0.as_ptr());
            (gl.glUniform3f)(u("eye"), eye.x, eye.y, eye.z);
            (gl.glUniform2f)(u("heading"), dir.x / h, dir.z / h);
            (gl.glUniform3f)(u("player"), player.x, player.y, player.z);
            (gl.glUniform3f)(u("sun"), sun.x, sun.y, sun.z);
            (gl.glUniform1f)(u("time"), time);
            (gl.glUniform3f)(u("grass_a"), a[0], a[1], a[2]);
            (gl.glUniform3f)(u("grass_b"), b[0], b[1], b[2]);
            (gl.glUniform1i)(u("tree_shade"), 0);
            (gl.glBindVertexArray)(self.vao);
            // nettet af celler tegnes række for række, og kun det stykke af hver række, der er i (eller tæt på) synsfeltet
            let hd = (dir.x / h, dir.z / h);
            let rot = |a: f32| (hd.0 * a.cos() - hd.1 * a.sin(), hd.0 * a.sin() + hd.1 * a.cos());
            let (el, er) = (rot(-WEDGE), rot(WEDGE));
            let (loc_row, loc_blades) = (u("row"), u("blades"));
            for &(cell, from, to, blades) in &RINGS {
                (gl.glUniform1f)(u("cell"), cell);
                (gl.glUniform1f)(u("r_in"), from);
                (gl.glUniform1f)(u("r_out"), to);
                (gl.glUniform1i)(loc_blades, blades);
                let (z0, z1) = (((eye.z - to) / cell).floor() as i32, ((eye.z + to) / cell).ceil() as i32);
                for cz in z0..=z1 {
                    // rækken er et bånd i z; tjek begge kanter, så ingen celle i den falder uden for
                    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                    for zz in [cz as f32 * cell, (cz + 1) as f32 * cell] {
                        let pz = zz - eye.z;
                        if pz.abs() > to {
                            continue;
                        }
                        let half = (to * to - pz * pz).sqrt();
                        // synsfeltets kiler: cross(el, p) >= 0 og cross(p, er) >= 0 (p = fra kameraet)
                        let (mut a_lo, mut a_hi) = (eye.x - half, eye.x + half);
                        // cross(el, p) = el.x * pz - el.z * px >= 0, px = x - eye.x  ->  -el.z * x >= -el.x * pz - el.z * eye.x
                        let w1 = clip(a_lo, a_hi, -el.1, -el.0 * pz - el.1 * eye.x);
                        // cross(p, er) = px * er.z - pz * er.x >= 0  ->  er.z * x >= pz * er.x + er.z * eye.x
                        let w2 = clip(w1.0, w1.1, er.1, pz * er.0 + er.1 * eye.x);
                        (a_lo, a_hi) = w2;
                        if a_lo <= a_hi {
                            lo = lo.min(a_lo);
                            hi = hi.max(a_hi);
                        }
                        if pz.abs() < ALL_ROUND {
                            let near = (ALL_ROUND * ALL_ROUND - pz * pz).sqrt();
                            lo = lo.min(eye.x - near);
                            hi = hi.max(eye.x + near);
                        }
                    }
                    if lo > hi {
                        continue;
                    }
                    let (x0, x1) = ((lo / cell).floor() as i32, (hi / cell).ceil() as i32);
                    (gl.glUniform2i)(loc_row, x0, cz);
                    (gl.glDrawArraysInstanced)(TRIANGLES, 0, 15 * blades, x1 - x0 + 1);
                }
            }
        }
    }

    pub fn delete(&self) {
        unsafe {
            (self.gl.glDeleteProgram)(self.prog);
            (self.gl.glDeleteVertexArrays)(1, &self.vao);
        }
    }
}
