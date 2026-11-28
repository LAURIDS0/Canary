//! SKOVLEN: modellen fra `shovel.obj` (en sort stålskovl med D-håndtag lavet i Blender), som spilleren
//! holder i hånden, svinger ned i jorden for at grave, og vipper for at hælde ud. Skovlen kan rumme
//! en mængde jord, som ses som en dynge af små korn, der ligger i selve bladets hulning.
//!
//! * Modellen læses fra den indlejrede OBJ-fil (ingen eksterne biblioteker): hjørner, normaler og
//!   firkanter, som deles op i trekanter. Hver del har sin farve (sort pulverlak, sort plastik); slidt
//!   stål ved eggen og jordstænk på bladet laves i skyggeren.
//! * Skovlens placering regnes i kameraets koordinater (den følger med synsfeltet). `Animator` giver
//!   den liv: den vugger med skridtene og hænger lidt efter, når man drejer hovedet (fjeder), den
//!   svinger tilbage, slår ned i jorden ved sigtepunktet, skubber og vipper bladet op med jorden på,
//!   og ved udhældning løftes den over stedet og vippes gradvist, så jorden glider ud af spidsen.

use std::ffi::c_void;

use crate::engine::base::gl::*;
use crate::engine::base::math::{Mat4, Vec3};

/// Skovlmodellen: Y op fra eggen (y = 0) til håndtaget (y = 1,04 m). Bladet er en hulning, der vender
/// mod +Z, og som hælder (spidsen ligger højere i Z end bladets top).
const OBJ: &str = include_str!("shovel.obj");

/// Modellen er i rigtig størrelse (1,04 m, blad 27 x 29 cm).
pub const SCALE: f32 = 1.0;
/// Eggens midte i modellen (Z): det er her skovlen sættes i jorden.
const PIVOT_Z: f32 = 0.073;
/// Antal små korn der højst bruges til at vise jorden på bladet.
pub const LOAD_SPRITES: usize = 24000;

/// Farverne på modellens materialer (modellens egen `model.mtl` har kun en hvid pladsholder).
const COLORS: [(&str, [f32; 3]); 2] = [
    ("Shovel_PowderCoat_Black", [0.085, 0.088, 0.095]),
    ("Shovel_Grip_Plastic", [0.035, 0.035, 0.040]),
];

/// Hvordan kornene på bladet fordeler sig i størrelse, for hvert materiale (radier i meter): de fleste
/// er fine korn (mange små, få større), nogle få er klumper af samme slags jord, og nogle få er sten.
struct Grains {
    fine: (f32, f32),
    clod_chance: f32,
    clod: (f32, f32),
    pebble_chance: f32,
}

/// Sten, jord, sand, grus, ler.
const GRAINS: [Grains; 5] = [
    Grains { fine: (0.006, 0.016), clod_chance: 0.0, clod: (0.0, 0.0), pebble_chance: 0.0 },
    Grains { fine: (0.0008, 0.0026), clod_chance: 0.025, clod: (0.004, 0.009), pebble_chance: 0.006 },
    Grains { fine: (0.0005, 0.0016), clod_chance: 0.0, clod: (0.0, 0.0), pebble_chance: 0.004 },
    Grains { fine: (0.003, 0.009), clod_chance: 0.0, clod: (0.0, 0.0), pebble_chance: 0.0 },
    Grains { fine: (0.0007, 0.0020), clod_chance: 0.06, clod: (0.005, 0.012), pebble_chance: 0.0 },
];

/// Middelværdien af radius i anden for et materiales korn (til at regne ud, hvor mange der skal til).
fn mean_r2(g: &Grains) -> f32 {
    let (lo, d) = (g.fine.0, g.fine.1 - g.fine.0);
    let fine = lo * lo + 0.5 * lo * d + d * d / 7.0; // radius = lo + d * u^3
    let clod = (g.clod.0 + g.clod.1) * 0.5;
    let rest = 1.0 - g.clod_chance - g.pebble_chance;
    rest * fine + g.clod_chance * clod * clod + g.pebble_chance * 0.0045 * 0.0045
}

/// Bladets overflade (den hule side, modellens Z) som funktion af placeringen på bladet: x på tværs,
/// y fra eggen. Tilpasset modellens trekanter (fejl under 4 mm) inden for der hvor jorden ligger.
fn blade_height(x: f32, y: f32) -> f32 {
    let x2 = x * x;
    0.07721 - 0.34292 * y + 0.18756 * y * y - 0.26381 * x2 + 0.83602 * x2 * y + 33.800 * x2 * x2
}

/// Bladets normal (retningen væk fra overfladen, ind i hulningen) i x, y.
fn blade_normal(x: f32, y: f32) -> Vec3 {
    let x2 = x * x;
    let dz_dy = -0.34292 + 0.37512 * y + 0.83602 * x2;
    let dz_dx = -0.52762 * x + 1.67204 * x * y + 135.2 * x2 * x;
    Vec3::new(-dz_dx, -dz_dy, 1.0).normalized()
}

const VS: &str = "#version 330 core
layout(location = 0) in vec3 pos;
layout(location = 1) in vec3 nrm;
layout(location = 2) in vec3 col;
uniform mat4 model;              // fra modellen til kameraet (med skalering)
uniform mat4 proj;
out vec3 v_n;
out vec3 v_col;
out vec3 v_pos;
out vec3 v_m;
void main() {
    vec4 p = model * vec4(pos, 1.0);
    v_pos = p.xyz;
    v_m = pos;
    v_n = mat3(model) * nrm;
    v_col = col;
    gl_Position = proj * p;
}
";

const FS: &str = "#version 330 core
in vec3 v_n;
in vec3 v_col;
in vec3 v_pos;
in vec3 v_m;                     // stedet på modellen (meter)
uniform vec3 light;              // lysets retning set fra kameraet
uniform vec3 up;                 // retningen op i verden set fra kameraet
uniform float dirt;              // hvor snavset bladet er (0..1)
uniform vec3 dirt_col;           // jordens farve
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
    vec3 n = normalize(v_n);
    vec3 l = normalize(light);
    vec3 v = normalize(-v_pos);
    if (dot(n, v) < 0.0 && v_m.y < 0.31) n = -n;      // tynd blad: begge sider lyses som forsiden

    vec3 base = v_col;
    float blade = 1.0 - smoothstep(0.30, 0.34, v_m.y);
    float metal = 0.0;
    if (v_col.r > 0.06) {
        // pulverlakken er slidt af ved eggen, så det blanke stål ses, og lidt ridser på bladet
        float edge = 1.0 - smoothstep(0.003, 0.016, v_m.y + (vnoise(v_m * vec3(220.0, 60.0, 220.0)) - 0.5) * 0.012);
        metal = edge * step(v_m.y, 0.05);
        base = mix(base, vec3(0.52, 0.53, 0.55) * (0.8 + 0.4 * vnoise(v_m * 500.0)), metal);
        float scuff = smoothstep(0.62, 0.85, vnoise(v_m * vec3(260.0, 14.0, 260.0)));
        base += vec3(0.022) * scuff * blade;
    }

    // jordstænk: mest ved spidsen og i hulningen, med pletter
    float m = dirt * (1.25 - 3.3 * v_m.y) + (vnoise(v_m * 110.0) - 0.5) * 0.9 + (vnoise(v_m * 22.0) - 0.5) * 0.6;
    float cov = smoothstep(0.25, 0.55, m) * blade * step(0.0, dirt - 0.001);
    base = mix(base, dirt_col * (0.55 + 0.6 * vnoise(v_m * 380.0)), cov * 0.92);

    float diff = max(dot(n, l), 0.0);
    float sky = 0.5 + 0.5 * dot(n, up);
    vec3 r = reflect(-v, n);
    float fres = 0.04 + 0.96 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
    vec3 env = mix(vec3(0.30, 0.27, 0.22), vec3(0.42, 0.58, 0.85), smoothstep(-0.3, 0.5, dot(r, up)));
    float gloss = (1.0 - cov) * (0.55 + 0.45 * metal);
    float spec = pow(max(dot(r, l), 0.0), mix(70.0, 25.0, metal));
    vec3 c = base * (0.30 + 0.34 * sky + 0.85 * diff);
    c += env * fres * gloss * (0.75 + 1.2 * metal);
    c += vec3(1.0, 0.95, 0.85) * spec * (0.30 + 0.5 * metal) * gloss;
    color = vec4(c, 1.0);
}
";

/// Hvad skovlen gør lige nu, i kameraets koordinater (x højre, y op, -z frem).
pub struct Motion {
    /// Hvor langt gravebevægelsen er (0..1), hvis der graves.
    pub scoop: Option<f32>,
    /// Hvor meget skovlen er vippet til at hælde ud (0..1).
    pub pour: f32,
    /// Sigtepunktet set fra kameraet, hvis der sigtes på jorden.
    pub aim: Option<Vec3>,
    /// Retningen "op" i verden, set fra kameraet.
    pub up: Vec3,
}

/// Hånden (hvor skovlen holdes) i kameraets koordinater.
const HAND: Vec3 = Vec3::new(0.24, -0.30, -0.40);
/// Så langt fra eggen hånden holder (på skaftet, så håndtaget stikker ind mod spilleren).
const GRIP: f32 = 0.70 * SCALE;

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Starter langsomt og ender hurtigt (slaget ned i jorden).
fn ease_in(t: f32) -> f32 {
    t * t * t
}

/// Matrix fra skovlmodellen til kameraet. Eggens midte flyttes til `tip`, og modellens Y-akse (mod
/// håndtaget) peger i retningen `yv`. Hulningen (modellens +Z) vender opad, når bladet holdes vandret.
fn matrix(tip: Vec3, yv: Vec3) -> Mat4 {
    let x0 = Vec3::new(1.0, 0.0, 0.0);
    let xv = (yv * x0.dot(yv) - x0).normalized(); // bladets bredde, så vandret som muligt
    let zv = xv.cross(yv); // hulningens retning (op)
    let mut m = [0.0; 16];
    for (col, v) in [xv, yv, zv].iter().enumerate() {
        m[col * 4] = v.x * SCALE;
        m[col * 4 + 1] = v.y * SCALE;
        m[col * 4 + 2] = v.z * SCALE;
    }
    let origin = tip - zv * (PIVOT_Z * SCALE);
    m[12] = origin.x;
    m[13] = origin.y;
    m[14] = origin.z;
    m[15] = 1.0;
    Mat4(m)
}

/// Flytter spidsen og retningen et stykke (`w`, 0..1) mod en anden placering.
fn blend(tip: &mut Vec3, yv: &mut Vec3, t2: Vec3, y2: Vec3, w: f32) {
    *tip = *tip + (t2 - *tip) * w;
    *yv = (*yv + (y2 - *yv) * w).normalized();
}

/// Skovlens bevægelser over tid: skridtenes vuggen, efterslæbet når man drejer hovedet, og hvor
/// fuld skovlen ser ud (den fyldes og tømmes blødt, ikke i ét hug).
pub struct Animator {
    time: f32,
    /// Fase i skridtene og en udglattet gangfart (meter/sekund).
    bob: f32,
    speed: f32,
    /// Efterslæb: skovlens forskydning i kameraets x og y og dens hastighed (en fjeder).
    sway: (f32, f32),
    sway_v: (f32, f32),
    fill_seen: f32,
    /// Jordens hældning på bladet (se `slope`), udglattet med en fjeder, så dyngen slasker.
    slide: [f32; 3],
    slide_v: [f32; 3],
}

impl Animator {
    pub fn new() -> Animator {
        Animator { time: 0.0, bob: 0.0, speed: 0.0, sway: (0.0, 0.0), sway_v: (0.0, 0.0), fill_seen: 0.0, slide: [0.0, 0.0, 1.0], slide_v: [0.0; 3] }
    }

    /// Flytter animationen `dt` sekunder: `look` er musens bevægelse (pixels), `speed` gangfarten og
    /// `fill` hvor fuld skovlen er (0..1).
    pub fn update(&mut self, dt: f32, look: (f32, f32), speed: f32, fill: f32) {
        self.time += dt;
        self.speed += (speed - self.speed) * (1.0 - (-8.0 * dt).exp());
        self.bob += self.speed * dt * 2.4;
        // drejer man hovedet, hænger skovlen lidt efter og svinger tilbage (fjeder med dæmpning)
        let (k, c) = (90.0, 11.0);
        self.sway_v.0 += -look.0 * 0.0035;
        self.sway_v.1 += look.1 * 0.0035;
        for (p, v) in [(&mut self.sway.0, &mut self.sway_v.0), (&mut self.sway.1, &mut self.sway_v.1)] {
            *v += (-k * *p - c * *v) * dt;
            *p = (*p + *v * dt).clamp(-0.12, 0.12);
        }
        self.fill_seen += (fill - self.fill_seen) * (1.0 - (-4.5 * dt).exp());
    }

    /// Flytter jordens hældning på bladet mod `target` med en dæmpet fjeder (jorden hænger lidt efter
    /// og slasker, når skovlen vendes) og giver den udglattede.
    pub fn settle(&mut self, dt: f32, target: [f32; 3]) -> [f32; 3] {
        for _ in 0..4 {
            let h = dt / 4.0;
            for k in 0..3 {
                self.slide_v[k] += (-60.0 * (self.slide[k] - target[k]) - 8.0 * self.slide_v[k]) * h;
                self.slide[k] += self.slide_v[k] * h;
            }
        }
        [self.slide[0].clamp(-1.0, 1.0), self.slide[1].clamp(-1.0, 1.0), self.slide[2].clamp(0.0, 1.0)]
    }

    /// Hvor fuld skovlen ser ud (0..1): følger den virkelige mængde med en lille forsinkelse.
    pub fn fill(&self) -> f32 {
        self.fill_seen
    }

    /// Skovlens placering lige nu: hvile (med skridt og efterslæb), blandet med de bevægelser der er i gang.
    pub fn matrix(&self, m: &Motion) -> Mat4 {
        // hvile: holdt foran. Bladet er bøjet ca. 15 grader i forhold til skaftet, så skaftet peger lidt
        // nedad mod spidsen, når bladet er vandret og jorden bliver liggende
        let d0 = Vec3::new(0.10, -0.24, -0.97).normalized();
        let walk = (self.speed / 2.2).min(2.3);
        let bob = Vec3::new(self.bob.sin() * 0.012 * walk, -(1.0 - (self.bob).cos().abs()) * 0.030 * walk + (self.time * 1.3).sin() * 0.003, 0.0);
        let sway = Vec3::new(self.sway.0, self.sway.1, 0.0);
        let mut tip = HAND + d0 * GRIP + bob + sway;
        let mut yv = (-d0 + Vec3::new(sway.x * 0.7, sway.y * 0.7 - walk * 0.01, 0.0)).normalized();
        let (tip0, yv0) = (tip, yv);

        if let Some(t) = m.scoop {
            // 1) tilløb: bladet løftes op og tilbage
            let wind = smooth(0.0, 0.22, t) * (1.0 - smooth(0.22, 0.34, t));
            blend(&mut tip, &mut yv, tip0 + Vec3::new(0.04, 0.16, 0.18), (yv0 + Vec3::new(0.0, 0.35, 0.0)).normalized(), wind);
            if let Some(a) = m.aim {
                // 2) ned mod sigtepunktet: først svæver spidsen over det, så slår den hurtigt ned
                // 3) skub: bladet presses lidt frem og ned i jorden
                // 4) vip: bladet drejes til vandret og løftes op med jorden på
                let toward = Vec3::new(a.x, 0.0, a.z).normalized();
                let plunge = ease_in(smooth(0.28, 0.46, t));
                let push = smooth(0.46, 0.58, t) * (1.0 - smooth(0.62, 0.78, t));
                let lever = smooth(0.50, 0.72, t);
                let tip_dig = a + m.up * (0.22 * (1.0 - plunge)) + toward * (0.05 * push) - m.up * (0.03 * push);
                let mut y_dig = (HAND + Vec3::new(0.0, 0.10, 0.0) - tip_dig).normalized();
                y_dig = (y_dig + (yv0 - y_dig) * (0.55 * lever)).normalized();
                let w = smooth(0.12, 0.30, t) * (1.0 - smooth(0.62, 0.90, t));
                blend(&mut tip, &mut yv, tip_dig, y_dig, w);
            }
            // lidt eftersving, når skovlen er løftet med last
            let settle = smooth(0.80, 0.9, t) * (1.0 - smooth(0.9, 1.0, t));
            tip = tip + Vec3::new(0.0, 0.012 * settle, 0.0);
        }
        if m.pour > 0.0 {
            if let Some(a) = m.aim {
                // løft skovlen op over stedet og vip den gradvist, så spidsen peger mere og mere ned
                let k = smooth(0.0, 1.0, m.pour);
                let tip_p = a + m.up * (0.34 - 0.06 * k);
                let hand_p = HAND + Vec3::new(0.0, 0.10 + 0.30 * k, 0.10);
                blend(&mut tip, &mut yv, tip_p, (hand_p - tip_p).normalized(), k);
                // når den næsten er tom, ryster man den lidt for at få de sidste korn af
                let shake = (0.35 - self.fill_seen).max(0.0) / 0.35 * k;
                tip = tip + Vec3::new((self.time * 41.0).sin() * 0.007, (self.time * 33.0).cos() * 0.005, 0.0) * shake;
            }
        }
        matrix(tip, yv)
    }
}

/// Omregner et punkt fra modellens koordinater til kameraets.
fn apply(m: &Mat4, p: [f32; 3]) -> [f32; 3] {
    let m = &m.0;
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]
}

/// Læser OBJ-filen: trekanter som (position, normal, farve), ni tal pr. hjørne.
fn parse_obj() -> Vec<f32> {
    let (mut verts, mut normals, mut out) = (Vec::<[f32; 3]>::new(), Vec::<[f32; 3]>::new(), Vec::<f32>::new());
    let mut color = [0.8, 0.8, 0.8];
    let three = |it: &mut std::str::SplitWhitespace| -> [f32; 3] {
        let mut v = [0.0; 3];
        for x in v.iter_mut() {
            *x = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        }
        v
    };
    for line in OBJ.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("v") => verts.push(three(&mut it)),
            Some("vn") => normals.push(three(&mut it)),
            Some("usemtl") => {
                let name = it.next().unwrap_or("");
                color = COLORS.iter().find(|(n, _)| *n == name).map(|(_, c)| *c).unwrap_or(color);
            }
            Some("f") => {
                // "f 1//1 4//4 6//6 5//5": hjørne//normal; firkanter deles i trekanter
                let corners: Vec<(usize, usize)> = it
                    .map(|t| {
                        let mut p = t.split('/');
                        let v: usize = p.next().and_then(|s| s.parse().ok()).unwrap_or(1);
                        let n: usize = p.nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
                        (v - 1, n - 1)
                    })
                    .collect();
                for k in 1..corners.len().saturating_sub(1) {
                    for &(v, n) in &[corners[0], corners[k], corners[k + 1]] {
                        out.extend_from_slice(&verts[v]);
                        out.extend_from_slice(&normals.get(n).copied().unwrap_or([0.0, 1.0, 0.0]));
                        out.extend_from_slice(&color);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Skovlens egg i kameraets koordinater: midten, retningen ned ad bladet (mod eggen) og retningen på
/// tværs. Det er her jorden løber af, når der hældes ud.
pub fn tip_frame(model: &Mat4) -> (Vec3, Vec3, Vec3) {
    let at = |p: [f32; 3]| {
        let q = apply(model, p);
        Vec3::new(q[0], q[1], q[2])
    };
    let o = at([0.0, 0.012, 0.079]);
    ((o), (at([0.0, 0.012 - 0.94, 0.079 + 0.32]) - o).normalized(), (at([1.0, 0.012, 0.079]) - o).normalized())
}

/// Hvordan bladet vender i forhold til tyngdekraften: [træk nedad langs bladet i modellens x og y,
/// hvor godt jorden bliver liggende (0 når bladet vender på hovedet, 1 når hulningen vender opad)].
pub fn slope(model: &Mat4, up: Vec3) -> [f32; 3] {
    let m = &model.0;
    let col = |i: usize| Vec3::new(m[i * 4], m[i * 4 + 1], m[i * 4 + 2]);
    let u = Vec3::new(up.dot(col(0)), up.dot(col(1)), up.dot(col(2))) * (1.0 / SCALE); // "op" i modellens koordinater
    let n = blade_normal(0.0, 0.17);
    let along = u.dot(n);
    let g = u * -1.0 + n * along; // tyngdekraften langs bladet
    [g.x, g.y, smooth(-0.05, 0.35, along)]
}

pub struct Shovel {
    gl: Gl,
    prog: u32,
    vao: u32,
    vbo: u32,
    vertices: i32,
    /// Fast tilfældighed pr. korn i dyngen (så dyngen ikke flimrer): vinkel, radius, dybde, materiale,
    /// nuance og to tal til størrelsen.
    seeds: Vec<[f32; 7]>,
}

impl Shovel {
    /// Indlæser modellen og lægger den på grafikkortet.
    pub fn new(gl: Gl) -> Result<Shovel, String> {
        let data = parse_obj();
        let mut s = Shovel { gl, prog: compile_program(&gl, VS, FS)?, vao: 0, vbo: 0, vertices: (data.len() / 9) as i32, seeds: Vec::new() };
        let mut state = 12345u32;
        let mut rnd = move || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / 16_777_216.0
        };
        s.seeds = (0..LOAD_SPRITES).map(|_| [rnd(), rnd(), rnd(), rnd(), rnd(), rnd(), rnd()]).collect();
        unsafe {
            (gl.glGenVertexArrays)(1, &mut s.vao);
            (gl.glGenBuffers)(1, &mut s.vbo);
            (gl.glBindVertexArray)(s.vao);
            (gl.glBindBuffer)(ARRAY_BUFFER, s.vbo);
            (gl.glBufferData)(ARRAY_BUFFER, (data.len() * 4) as isize, data.as_ptr() as *const c_void, STATIC_DRAW);
            for (loc, offset) in [(0u32, 0usize), (1, 12), (2, 24)] {
                (gl.glVertexAttribPointer)(loc, 3, FLOAT, 0, 36, offset as *const c_void);
                (gl.glEnableVertexAttribArray)(loc);
            }
        }
        Ok(s)
    }

    /// Tegner skovlen med den givne matrix (modellen til kameraet). `up` er retningen op set fra
    /// kameraet, `dirt` hvor snavset bladet er (0..1) og `dirt_color` jordens farve.
    pub fn draw(&self, model: &Mat4, proj: &Mat4, light: Vec3, up: Vec3, dirt: f32, dirt_color: [f32; 3]) {
        let gl = &self.gl;
        let u = |name: &str| {
            let c = format!("{name}\0");
            unsafe { (gl.glGetUniformLocation)(self.prog, c.as_ptr()) }
        };
        unsafe {
            (gl.glUseProgram)(self.prog);
            (gl.glUniformMatrix4fv)(u("model"), 1, 0, model.0.as_ptr());
            (gl.glUniformMatrix4fv)(u("proj"), 1, 0, proj.0.as_ptr());
            (gl.glUniform3f)(u("light"), light.x, light.y, light.z);
            (gl.glUniform3f)(u("up"), up.x, up.y, up.z);
            (gl.glUniform1f)(u("dirt"), dirt);
            (gl.glUniform3f)(u("dirt_col"), dirt_color[0], dirt_color[1], dirt_color[2]);
            (gl.glBindVertexArray)(self.vao);
            (gl.glDrawArrays)(TRIANGLES, 0, self.vertices);
        }
    }

    /// Jorden på bladet som små korn, i kameraets koordinater (seks tal pr. korn, som `world_gpu`
    /// pakker dem: position, fart, materiale, nuance). Kornene ligger i en dynge oven på bladets
    /// virkelige overflade (hulningen). `load` er rumfanget pr. materiale, `fraction` hvor fuld
    /// skovlen er (0..1) og `slide` hældningen fra `slope` (jorden glider mod den nedadvendte side).
    pub fn load_sprites(&self, model: &Mat4, load: &[f64; 5], fraction: f32, slide: [f32; 3], out: &mut Vec<f32>) {
        out.clear();
        let total: f64 = load.iter().sum();
        let f = fraction.clamp(0.0, 1.0) * slide[2];
        if f < 0.004 || total <= 0.0 {
            return;
        }
        // hældning: dyngen glider mod den lave side og bliver fladere
        let s = (slide[0] * slide[0] + slide[1] * slide[1]).sqrt().min(1.0);
        let flat = 1.0 - 0.55 * (s / 0.5).min(1.0);
        // dyngens udstrækning (en ellipse på bladet) og højde vokser med mængden
        let ax = 0.03 + 0.097 * f.sqrt();
        let ay = 0.035 + 0.10 * f.powf(0.6);
        let cx = (slide[0] * 0.10).clamp(-0.05, 0.05);
        let cy = (0.17 - 0.02 * f + slide[1] * 0.12).clamp(0.012 + ay * 0.55, 0.285 - ay * 0.55);
        let peak = (0.012 + 0.075 * f.powf(0.55)) * flat;
        // hvor mange korn der skal til for at dække dyngen, når de har de størrelser (flere hvis de er små)
        let r2: f32 = (0..5).map(|m| (load[m] / total) as f32 * mean_r2(&GRAINS[m])).sum();
        let needed = 2.3 * ax * ay / r2.max(1e-7);
        let count = (needed as usize).clamp(150, LOAD_SPRITES);
        let grow = (needed / LOAD_SPRITES as f32).sqrt().max(1.0); // for mange små korn: gør dem lidt større
        for seed in self.seeds.iter().take(count) {
            // et punkt i ellipsen (jævnt fordelt), og dyngens højde over bladet dér
            let ang = seed[0] * std::f32::consts::TAU;
            let rad = seed[1].sqrt();
            let x = (cx + ax * rad * ang.cos()).clamp(-0.128, 0.128);
            let y = (cy + ay * rad * ang.sin()).clamp(0.012, 0.285);
            let top = peak * (1.0 - rad * rad).max(0.0).powf(0.55);
            // materialet efter hvor meget der er af hver
            let mut pick = seed[3] as f64 * total;
            let mut material = 0;
            for (m, &v) in load.iter().enumerate() {
                material = m;
                if pick < v {
                    break;
                }
                pick -= v;
            }
            // størrelsen: de fleste er fine, nogle få klumper og sten
            let g = &GRAINS[material];
            let pebble = seed[5] < g.pebble_chance;
            let radius = if pebble {
                material = if seed[6] > 0.75 { 0 } else { 3 }; // en sten eller et stykke grus
                0.003 + 0.004 * seed[6] * seed[6]
            } else if seed[5] < g.pebble_chance + g.clod_chance {
                g.clod.0 + (g.clod.1 - g.clod.0) * seed[6]
            } else {
                g.fine.0 + (g.fine.1 - g.fine.0) * seed[6] * seed[6] * seed[6]
            } * grow;
            let h = (top - seed[2] * seed[2] * 0.006).max(radius * 0.9);
            let n = blade_normal(x, y);
            let p = apply(model, [x + n.x * h, y + n.y * h, blade_height(x, y) + n.z * h]);
            let nuance = if pebble { seed[4] * 0.4 } else { seed[4] }; // sten og grus er mørkere end de lyseste korn
            out.extend_from_slice(&[p[0], p[1], p[2], radius, material as f32, nuance]);
        }
    }

    pub fn delete(&self) {
        unsafe {
            (self.gl.glDeleteProgram)(self.prog);
            (self.gl.glDeleteVertexArrays)(1, &self.vao);
            (self.gl.glDeleteBuffers)(1, &self.vbo);
        }
    }
}
