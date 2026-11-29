//! TRILLEBØREN: en rigtig trillebør (model fra `tools/bake_wheelbarrow.py`), som man kan tage fat i, trille
//! rundt med, fylde med jord fra skovlen eller ved at køre den ud i vandet, og vælte ud.
//!
//! * **Vægten er rigtig.** Bæret vejer 14 kg, og jord og vand lægges til efter vægtfylde (jord 1,4 kg/L, vand
//!   1 kg/L). Vægten afgør tre ting: hvor hurtigt man kan gå og dreje (en fuld trillebør på 100 L jord vejer
//!   over 150 kg), hvor meget den hænger efter, når man vender, og hvor dybt hjulet synker ned i jorden. Hjulet
//!   bærer ca. 60 % af vægten, når man triller; trykket (kg pr. dæks-kontaktflade) omregnes til et spor i
//!   `world_gpu.rs` (trin 22), og sand og ler giver meget mere efter end grus og sten. Når trillebøren står, trykker
//!   hjulet og de to ben aftryk i jorden efter deres del af vægten.
//! * **Man holder i den.** Håndtagene sidder i hændernes højde foran kroppen, og hjulet står på jorden, så
//!   trillebøren hælder af sig selv, når man går op og ned ad bakke (hjulets højde afgør vinklen, ikke en
//!   animation). A og D drejer den (og man selv), W og S triller frem og tilbage, og højre museknap løfter
//!   håndtagene, så den vælter fremad og jorden glider ud over forkanten (jord glider ved ca. 30 graders
//!   hældning, vand løber over, så snart vandspejlet når kanten).
//! * **Den står på tre punkter** (hjulet og de to ben), når man slipper den, og vippes til underlagets hældning.
//! * **Vand.** Når kanten på bæret kommer under vandet (man kører den langt nok ud), løber vandet ind og fylder
//!   den. Vandet står i bæret, til den vippes.
//!
//! * **Man ser sine egne arme** (`arms.rs`), og hænderne følger kroppens skridt (`player::Gait`): håndtagene svajer og
//!   hopper med hvert skridt, så trillebøren drejer og vipper lidt med.
//! * **Indholdet** (jord som dynge og enkelte korn, vand der står vandret og skvulper) lægges til rette og tegnes af
//!   `heap.rs` ud fra bærets indre form, målt i modellen i 24 højder. Her regnes farten, accelerationen og rystelserne ud, som
//!   får vandet til at skvulpe og jorden til at hænge efter.

use std::ffi::c_void;

use crate::engine::base::gl::*;
use crate::engine::base::math::{Mat4, Vec3};
use crate::engine::sim::world_gpu::{Rut, SEA};

use super::arms;
use super::heap::{Contents, Tray, RAYS};
use super::player::Gait;
use super::terrain::HeightField;

const MODEL: &[u8] = include_bytes!("barrow.bin");

/// Bæret og stellet vejer så meget (kg). Vægtfylde i kg pr. liter for sten, jord, sand, grus og ler (løst fyldt).
pub const EMPTY_MASS: f32 = 14.0;
pub const DENSITY: [f32; 5] = [1.6, 1.4, 1.6, 1.7, 1.7];
/// Hænderne er så langt foran kroppen (meter), og i så høj en højde over fødderne ved kørsel og ved vælt.
const GRIP_REACH: f32 = 0.40;
/// Håndtagene sidder så langt fra midten på hver side (meter, målt i modellen).
const GRIP_HALF_SPACING: f32 = 0.266;
const HAND_HEIGHT: f32 = 0.80;
const DUMP_HEIGHT: f32 = 1.38;
/// Så stor en del af vægten bærer hjulet, når man triller (resten bærer armene), og dækkets kontaktflade.
const WHEEL_SHARE: f32 = 0.62;
const TIRE_WIDTH: f32 = 0.088;
const CONTACT_LENGTH: f32 = 0.08;
/// Fra hvor stor en hældning jorden begynder at glide ud (radianer, bæret hælder fremad) og hvor hurtigt (mm3/s).
const DUMP_ANGLE: f32 = 0.50;
const DUMP_RATE: f64 = 7.0e6;

const VS: &str = "#version 330 core
layout(location = 0) in vec3 pos;
layout(location = 1) in vec4 nrm;          // normal (xyz) og glans (w)
layout(location = 2) in vec4 col;
uniform mat4 model;
uniform mat4 view;
uniform mat4 proj;
out vec3 v_n;
out vec3 v_col;
out vec3 v_w;
out float v_gloss;
void main() {
    vec4 w = model * vec4(pos, 1.0);
    v_w = w.xyz;
    v_n = mat3(model) * nrm.xyz;
    v_col = col.rgb;
    v_gloss = nrm.w;
    gl_Position = proj * (view * w);
}
";

const FS: &str = "#version 330 core
in vec3 v_n;
in vec3 v_col;
in vec3 v_w;
in float v_gloss;
uniform vec3 eye;
uniform vec3 sun;
out vec4 color;
void main() {
    vec3 to_eye = eye - v_w;
    float dist = length(to_eye);
    vec3 v = to_eye / dist;
    vec3 n = normalize(v_n);
    if (dot(n, v) < 0.0) n = -n;
    vec3 l = normalize(sun);
    float diff = max(dot(n, l), 0.0);
    vec3 amb = mix(vec3(0.20, 0.19, 0.17), vec3(0.34, 0.44, 0.62), n.y * 0.5 + 0.5);
    vec3 r = reflect(-v, n);
    float fres = 0.04 + 0.96 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
    vec3 env = mix(vec3(0.30, 0.27, 0.22), vec3(0.45, 0.60, 0.88), smoothstep(-0.2, 0.5, r.y));
    float spec = pow(max(dot(r, l), 0.0), mix(20.0, 90.0, v_gloss));
    vec3 c = v_col * (amb * 1.05 + vec3(1.0, 0.93, 0.80) * diff * 1.05);
    c += env * fres * v_gloss * 0.8 + vec3(1.0, 0.95, 0.85) * spec * v_gloss * 0.45;
    c = mix(c, vec3(0.66, 0.77, 0.90), 1.0 - exp(-dist * 0.0028));
    color = vec4(c, 1.0);
}
";

fn smooth01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Retningen man går/kigger i vandret for en drejning (som i `player.rs`).
fn heading(yaw: f32) -> Vec3 {
    Vec3::new(yaw.sin(), 0.0, -yaw.cos())
}

/// Trillebørens placering: et punkt og to retninger (fremad og op); den tredje (på tværs) følger af dem.
#[derive(Clone, Copy)]
struct Pose {
    origin: Vec3,
    fwd: Vec3,
    up: Vec3,
}

impl Pose {
    fn lat(&self) -> Vec3 {
        self.fwd.cross(self.up)
    }
    /// Et punkt fra modellens koordinater til verden.
    fn point(&self, p: Vec3) -> Vec3 {
        self.origin + self.fwd * p.x + self.up * p.y + self.lat() * p.z
    }
    fn matrix(&self) -> Mat4 {
        let l = self.lat();
        let (f, u, o) = (self.fwd, self.up, self.origin);
        Mat4([f.x, f.y, f.z, 0.0, u.x, u.y, u.z, 0.0, l.x, l.y, l.z, 0.0, o.x, o.y, o.z, 1.0])
    }
    fn lerp(a: &Pose, b: &Pose, t: f32) -> Pose {
        let fwd = (a.fwd + (b.fwd - a.fwd) * t).normalized();
        let u = a.up + (b.up - a.up) * t;
        Pose { origin: a.origin + (b.origin - a.origin) * t, fwd, up: (u - fwd * u.dot(fwd)).normalized() }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Parked,
    Grabbing(f32),
    Held,
    Releasing(f32),
}

struct Part {
    vao: u32,
    buffers: [u32; 2],
    indices: i32,
}

/// Det modellen fortæller: hjulets aksel og radius, kontaktpunkter, håndtag, kant, og bærets indre form.
struct Meta {
    axle: Vec3,
    wheel_r: f32,
    wheel_bottom: Vec3,
    feet: [Vec3; 2],
    grip: Vec3,
    lip: Vec3,
    rim_y: f32,
    centre: (f32, f32),
    levels: Vec<f32>,
    vols: Vec<f32>,
    radii: Vec<[f32; RAYS]>,
}

/// Jorden der skal løbe ud af bæret i dette billede.
pub struct DumpSpec {
    pub material: usize,
    /// Det rumfang (mm3) der højst hældes ud.
    pub volume: f64,
    /// Kanten på bæret, retningen jorden glider, og retningen på tværs, og stedet på jorden hvor det lander.
    pub from: Vec3,
    pub velocity: Vec3,
    pub right: Vec3,
    pub half_width: f32,
    pub point: Vec3,
}

#[derive(Default)]
pub struct Out {
    pub ruts: Vec<Rut>,
    pub dump: Option<DumpSpec>,
}

pub struct Barrow {
    gl: Gl,
    prog: u32,
    parts: [Part; 2],
    m: Meta,
    contents: Contents,
    /// Armene og handskerne: et net, der bygges nyt hvert billede (se `arms.rs`), og hvor kroppen står og vender.
    arms_vao: u32,
    arms_vbo: u32,
    body: Vec3,
    body_yaw: f32,
    gait: Gait,
    pose: Pose,
    from_pose: Pose,
    mode: Mode,
    /// Jord (mm3 pr. materiale) og vand (mm3) i bæret.
    pub soil: [f64; 5],
    pub water: f64,
    wheel_angle: f32,
    prev_axle: Option<(f32, f32)>,
    axle_ground: f32,
    /// Hvor langt håndtagene er løftet til at vælte (0..1), hældning til siden, retningen den vender.
    dump: f32,
    roll: f32,
    heading: f32,
    stamped_mass: f32,
    agitation: f32,
    /// Farten og accelerationen (glattet) langs bæret, hvor meget det ryster, vandets svulp (hældning og hastighed) og hvor langt jorden hænger bagud.
    speed_f: f32,
    accel_f: f32,
    yaw_rate: f32,
    vibe: f32,
    slosh: (f32, f32),
    slosh_v: (f32, f32),
    lag: f32,
    prev_heading: f32,
    /// Vanddråber (i verden) i dette billede: seks tal pr. dråbe, som kornene i `render.rs`.
    pub stream: Vec<f32>,
    frame: u32,
}

fn read_u32(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}
fn read_f32(b: &[u8], at: usize) -> f32 {
    f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Et tal 0..1 ud fra to tal (til tilfældige dråber).
fn rnd(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(374_761_393).wrapping_add(b.wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFFFF) as f32 / 16_777_216.0
}

impl Barrow {
    /// Læser modellen og sætter trillebøren på jorden ved (x, z), vendt mod `yaw`.
    pub fn new(gl: Gl, ground: &HeightField, x: f32, z: f32, yaw: f32) -> Result<Barrow, String> {
        if &MODEL[0..4] != b"WBR1" {
            return Err("barrow.bin er ikke en trillebør".to_string());
        }
        let mut at = 4;
        let mut parts = Vec::new();
        for _ in 0..2 {
            let (nv, ni) = (read_u32(MODEL, at), read_u32(MODEL, at + 4));
            at += 8;
            let verts = &MODEL[at..at + nv * 20];
            at += nv * 20;
            let idx = &MODEL[at..at + ni * 4];
            at += ni * 4;
            let mut part = Part { vao: 0, buffers: [0; 2], indices: ni as i32 };
            unsafe {
                (gl.glGenVertexArrays)(1, &mut part.vao);
                (gl.glGenBuffers)(2, part.buffers.as_mut_ptr());
                (gl.glBindVertexArray)(part.vao);
                (gl.glBindBuffer)(ARRAY_BUFFER, part.buffers[0]);
                (gl.glBufferData)(ARRAY_BUFFER, verts.len() as isize, verts.as_ptr() as *const c_void, STATIC_DRAW);
                (gl.glVertexAttribPointer)(0, 3, FLOAT, 0, 20, std::ptr::null());
                (gl.glVertexAttribPointer)(1, 4, BYTE, 1, 20, 12 as *const c_void);
                (gl.glVertexAttribPointer)(2, 4, UNSIGNED_BYTE, 1, 20, 16 as *const c_void);
                for loc in 0..3 {
                    (gl.glEnableVertexAttribArray)(loc);
                }
                (gl.glBindBuffer)(ELEMENT_ARRAY_BUFFER, part.buffers[1]);
                (gl.glBufferData)(ELEMENT_ARRAY_BUFFER, idx.len() as isize, idx.as_ptr() as *const c_void, STATIC_DRAW);
            }
            parts.push(part);
        }
        let n = read_u32(MODEL, at);
        let f: Vec<f32> = (0..n).map(|k| read_f32(MODEL, at + 4 + 4 * k)).collect();
        let v3 = |i: usize| Vec3::new(f[i], f[i + 1], f[i + 2]);
        let k = f[22] as usize;
        let mut m = Meta {
            axle: v3(0),
            wheel_r: f[3],
            wheel_bottom: v3(4),
            feet: [v3(7), v3(10)],
            grip: v3(13),
            lip: v3(16),
            rim_y: f[19],
            centre: (f[20], f[21]),
            levels: Vec::new(),
            vols: Vec::new(),
            radii: Vec::new(),
        };
        for j in 0..k {
            m.levels.push(f[23 + 3 * j]);
            m.vols.push(f[23 + 3 * j + 2]);
        }
        let base = 23 + 3 * k;
        for j in 0..k {
            let mut r = [0.0; RAYS];
            r.copy_from_slice(&f[base + RAYS * j..base + RAYS * (j + 1)]);
            m.radii.push(r);
        }

        let (mut arms_vao, mut arms_vbo) = (0u32, 0u32);
        unsafe {
            (gl.glGenVertexArrays)(1, &mut arms_vao);
            (gl.glGenBuffers)(1, &mut arms_vbo);
            (gl.glBindVertexArray)(arms_vao);
            (gl.glBindBuffer)(ARRAY_BUFFER, arms_vbo);
            (gl.glBufferData)(ARRAY_BUFFER, (20 * 24000) as isize, std::ptr::null(), DYNAMIC_DRAW);
            (gl.glVertexAttribPointer)(0, 3, FLOAT, 0, 20, std::ptr::null());
            (gl.glVertexAttribPointer)(1, 4, BYTE, 1, 20, 12 as *const c_void);
            (gl.glVertexAttribPointer)(2, 4, UNSIGNED_BYTE, 1, 20, 16 as *const c_void);
            for loc in 0..3 {
                (gl.glEnableVertexAttribArray)(loc);
            }
        }
        let tray = Tray { levels: m.levels.clone(), radii: m.radii.clone(), centre: m.centre, rim_y: m.rim_y };
        let contents = Contents::new(gl, &tray)?;

        let mut b = Barrow {
            gl,
            prog: compile_program(&gl, VS, FS)?,
            parts: [parts.remove(0), parts.remove(0)],
            m,
            contents,
            arms_vao,
            arms_vbo,
            body: Vec3::ZERO,
            body_yaw: yaw,
            gait: Gait::default(),
            pose: Pose { origin: Vec3::new(x, 0.0, z), fwd: heading(yaw), up: Vec3::new(0.0, 1.0, 0.0) },
            from_pose: Pose { origin: Vec3::ZERO, fwd: Vec3::new(1.0, 0.0, 0.0), up: Vec3::new(0.0, 1.0, 0.0) },
            mode: Mode::Parked,
            soil: [0.0; 5],
            water: 0.0,
            wheel_angle: 0.0,
            prev_axle: None,
            axle_ground: 0.0,
            dump: 0.0,
            roll: 0.0,
            heading: yaw,
            stamped_mass: -100.0,
            agitation: 0.0,
            speed_f: 0.0,
            accel_f: 0.0,
            yaw_rate: 0.0,
            vibe: 0.0,
            slosh: (0.0, 0.0),
            slosh_v: (0.0, 0.0),
            lag: 0.0,
            prev_heading: yaw,
            stream: Vec::new(),
            frame: 0,
        };
        b.pose = b.solve_parked((x, z), yaw, ground);
        Ok(b)
    }

    // ----------------------------------------------------------------------------- vægt og indhold --
    pub fn soil_total(&self) -> f64 {
        self.soil.iter().sum()
    }

    /// Hvor meget der højst kan være i bæret (mm3): helt op til kanten.
    pub fn capacity(&self) -> f64 {
        *self.m.vols.last().unwrap_or(&0.0) as f64 * 1e9
    }

    /// Plads til mere (mm3).
    pub fn free(&self) -> f64 {
        (self.capacity() - self.soil_total() - self.water).max(0.0)
    }

    /// Hvor meget trillebøren vejer med jord og vand (kg).
    pub fn mass(&self) -> f32 {
        let soil: f32 = (0..5).map(|m| self.soil[m] as f32 * 1e-6 * DENSITY[m]).sum();
        EMPTY_MASS + soil + self.water as f32 * 1e-6
    }

    // --------------------------------------------------------------------------------- at tage fat --
    pub fn is_cart(&self) -> bool {
        matches!(self.mode, Mode::Grabbing(_) | Mode::Held)
    }

    pub fn is_grabbing(&self) -> bool {
        matches!(self.mode, Mode::Grabbing(_))
    }

    pub fn is_parked(&self) -> bool {
        self.mode == Mode::Parked
    }

    pub fn heading(&self) -> f32 {
        self.heading
    }

    /// Man kan tage fat, når man står tæt på håndtagene (eller bæret).
    pub fn can_grab(&self, p: Vec3) -> bool {
        let g = self.pose.point(self.m.grip);
        let d = |q: Vec3| ((p.x - q.x).powi(2) + (p.z - q.z).powi(2)).sqrt();
        self.is_parked() && (d(g) < 1.7 || d(self.pose.origin) < 1.5)
    }

    pub fn grab(&mut self) {
        if self.is_parked() {
            self.from_pose = self.pose;
            self.mode = Mode::Grabbing(0.0);
            self.dump = 0.0;
        }
    }

    pub fn release(&mut self) {
        if self.is_cart() {
            self.from_pose = self.pose;
            self.mode = Mode::Releasing(0.0);
            self.prev_axle = None;
        }
    }

    /// Mens man tager fat, trækkes spilleren hen bag håndtagene (flyttes `step` meter mod stedet).
    pub fn pull_player(&self, pos: &mut Vec3, dt: f32) {
        if let Mode::Grabbing(_) = self.mode {
            let g = self.from_pose.point(self.m.grip);
            let h = heading(self.heading);
            let target = Vec3::new(g.x - h.x * GRIP_REACH, pos.y, g.z - h.z * GRIP_REACH);
            let k = 1.0 - (-7.0 * dt).exp();
            pos.x += (target.x - pos.x) * k;
            pos.z += (target.z - pos.z) * k;
        }
    }

    /// Hvor hurtigt man kan gå i forhold til uden trillebør (vægt, bakke og blød jord).
    pub fn speed_scale(&self, player: Vec3, ground: &HeightField) -> f32 {
        let m = self.mass();
        let mass_f = 1.0 / (1.0 + m / 110.0);
        let h = heading(self.heading);
        let ahead = ground.sample(player.x + h.x * 1.2, player.z + h.z * 1.2) - ground.sample(player.x, player.z);
        let grade = ahead / 1.2;
        // op ad bakke er det tungt (mest med last), ned ad bakke går det lidt hurtigere
        let slope_f = (1.0 - 1.6 * grade.max(0.0) * (m / (m + 60.0))).clamp(0.25, 1.0) * (1.0 + 0.5 * (-grade).max(0.0)).min(1.15);
        let load = (m - EMPTY_MASS).max(0.0);
        let soft = (1.0 - load / 400.0).clamp(0.6, 1.0);
        mass_f * slope_f * soft
    }

    // ------------------------------------------------------------------------------------- placering --
    /// Trillebøren når man holder i den: håndtagene i hænderne, hjulet på jorden, og bæret hælder derefter.
    fn solve_held(&self, player: Vec3, yaw: f32, dump: f32, ground: &HeightField, gait: Gait) -> (Pose, Vec3) {
        let m = &self.m;
        // hænderne svajer til siden og op og ned med skridtene: håndtagene følger, så trillebøren drejer lidt om hjulet og vipper
        let h = heading(yaw + gait.hands.0 / 1.25);
        let hand = HAND_HEIGHT + (DUMP_HEIGHT - HAND_HEIGHT) * dump + gait.hands.1;
        let g = Vec3::new(player.x + h.x * GRIP_REACH, player.y + hand, player.z + h.z * GRIP_REACH);
        let (dx, dy) = (m.grip.x - m.axle.x, m.grip.y - m.axle.y);
        let d = (dx * dx + dy * dy).sqrt();
        // vandret afstand mellem hænder og aksel: hjulet står på jorden, så højden afgør afstanden
        let mut l = 1.25;
        for _ in 0..4 {
            let ay = ground.sample(g.x + h.x * l, g.z + h.z * l) + m.wheel_r;
            let dyw = g.y - ay;
            l = (d * d - dyw * dyw).max(0.04).sqrt();
        }
        let (ax, az) = (g.x + h.x * l, g.z + h.z * l);
        let axle = Vec3::new(ax, ground.sample(ax, az) + m.wheel_r, az);
        let theta = (g.y - axle.y).atan2(-l) - dy.atan2(dx);
        let (st, ct) = theta.sin_cos();
        let fwd = Vec3::new(ct * h.x, st, ct * h.z);
        let mut up = Vec3::new(-st * h.x, ct, -st * h.z);
        // hældning til siden (når man drejer med last)
        let (sr, cr) = (self.roll + gait.roll * 2.5).sin_cos();
        up = up * cr + fwd.cross(up) * sr;
        let lat = fwd.cross(up);
        let origin = axle - (fwd * m.axle.x + up * m.axle.y + lat * m.axle.z);
        (Pose { origin, fwd, up }, axle)
    }

    /// Hvor trillebøren står, når man går med den (til at tjekke, om hjulet kan komme derhen).
    /// Returnerer jordens højde under hjulet og cirklerne (x, z, radius) som den fylder.
    pub fn probe(&self, player: Vec3, yaw: f32, ground: &HeightField) -> (f32, [(f32, f32, f32); 2]) {
        let (pose, axle) = self.solve_held(player, yaw, 0.0, ground, Gait::default());
        let tray = pose.point(Vec3::new(0.0, 0.4, 0.0));
        (axle.y - self.m.wheel_r, [(axle.x, axle.z, 0.22), (tray.x, tray.z, 0.40)])
    }

    /// Hvor højt jorden er under hjulet lige nu (når man holder i den).
    pub fn axle_ground(&self) -> f32 {
        self.axle_ground
    }

    /// Når den står: på hjulet og de to ben, vippet så alle tre rører jorden.
    fn solve_parked(&self, at: (f32, f32), yaw: f32, ground: &HeightField) -> Pose {
        let m = &self.m;
        let h = heading(yaw);
        let lat0 = Vec3::new(-h.z, 0.0, h.x);
        let contacts = [m.wheel_bottom, m.feet[0], m.feet[1]];
        let pts: Vec<Vec3> = contacts
            .iter()
            .map(|c| {
                let (x, z) = (at.0 + h.x * c.x + lat0.x * c.z, at.1 + h.z * c.x + lat0.z * c.z);
                Vec3::new(x, ground.sample(x, z), z)
            })
            .collect();
        let mut n = (pts[1] - pts[0]).cross(pts[2] - pts[0]).normalized();
        if n.y < 0.0 {
            n = -n;
        }
        let fwd = (h - n * h.dot(n)).normalized();
        let lat = fwd.cross(n);
        let mut y = f32::MIN;
        for (c, p) in contacts.iter().zip(&pts) {
            y = y.max(p.y - (fwd * c.x + n * c.y + lat * c.z).y);
        }
        Pose { origin: Vec3::new(at.0, y, at.1), fwd, up: n }
    }

    /// Aftryk når den står: hjulet og de to ben presser ned efter deres del af vægten.
    fn parked_ruts(&self) -> Vec<Rut> {
        let force = self.mass() * 9.81;
        // tyngdepunktet ligger omkring bærets midte: hjulet bærer en tredjedel, benene resten
        let shares = [0.33, 0.335, 0.335];
        let areas = [TIRE_WIDTH * CONTACT_LENGTH, 0.0035, 0.0035];
        let radii = [0.05, 0.035, 0.035];
        let contacts = [self.m.wheel_bottom, self.m.feet[0], self.m.feet[1]];
        (0..3)
            .map(|k| {
                let p = self.pose.point(contacts[k]);
                Rut { x: p.x, z: p.z, dir: (1.0, 0.0), half_width: radii[k], half_len: radii[k], pressure: force * shares[k] / areas[k] / 80_000.0, round: true }
            })
            .collect()
    }

    // ------------------------------------------------------------------------------------------ billede --
    /// Flytter trillebøren `dt` sekunder. `player` er spillerens fødder og `yaw` den retning kroppen vender
    /// (når man holder i den); `want_dump` er højre museknap; `turn` er hvor meget man drejer (-1..1).
    pub fn step(&mut self, dt: f32, player: Vec3, yaw: f32, ground: &HeightField, want_dump: bool, turn: f32, gait: Gait) -> Out {
        let mut out = Out::default();
        let mut fwd_speed = 0.0f32;
        self.body = player;
        self.body_yaw = yaw;
        self.gait = gait;
        self.frame = self.frame.wrapping_add(1);
        self.stream.clear();
        let mass = self.mass();
        let content = self.soil_total() + self.water;
        let target = if want_dump && content > 1e5 { 1.0 } else { 0.0 };
        self.dump += (target - self.dump).clamp(-2.5 * dt, 1.2 * dt);
        let load_f = ((mass - EMPTY_MASS) / 100.0).clamp(0.0, 1.5);
        self.roll += (turn * 0.06 * (0.4 + load_f) - self.roll) * (1.0 - (-4.0 * dt).exp());

        match self.mode {
            Mode::Parked => {
                if ground.contains(self.pose.origin.x, self.pose.origin.z, 1.3) {
                    self.pose = self.solve_parked((self.pose.origin.x, self.pose.origin.z), self.heading, ground);
                    if (mass - self.stamped_mass).abs() > 2.0 {
                        out.ruts.extend(self.parked_ruts());
                        self.stamped_mass = mass;
                    }
                }
            }
            Mode::Grabbing(t) => {
                let t2 = t + dt / 0.6;
                self.heading = yaw;
                let (held, axle) = self.solve_held(player, yaw, 0.0, ground, Gait::default());
                self.pose = Pose::lerp(&self.from_pose, &held, smooth01(t2));
                self.prev_axle = Some((axle.x, axle.z));
                self.axle_ground = axle.y - self.m.wheel_r;
                self.mode = if t2 >= 1.0 { Mode::Held } else { Mode::Grabbing(t2) };
            }
            Mode::Held => {
                self.heading = yaw;
                let (held, axle) = self.solve_held(player, yaw, self.dump, ground, gait);
                self.pose = held;
                self.axle_ground = axle.y - self.m.wheel_r;
                if let Some(prev) = self.prev_axle {
                    let (dx, dz) = (axle.x - prev.0, axle.z - prev.1);
                    let dist = (dx * dx + dz * dz).sqrt();
                    let h = heading(yaw);
                    self.wheel_angle -= (dx * h.x + dz * h.z) / self.m.wheel_r;
                    fwd_speed = (dx * h.x + dz * h.z) / dt.max(1e-4);
                    if dist > 0.004 {
                        // spor: stempler langs det stykke hjulet har rullet, tæt nok til at ingen huller bliver
                        let n = ((dist / 0.015).ceil() as usize).clamp(1, 6);
                        let share = WHEEL_SHARE + 0.25 * self.dump;
                        let pressure = mass * 9.81 * share / (TIRE_WIDTH * CONTACT_LENGTH) / 80_000.0;
                        for k in 1..=n {
                            let t = k as f32 / n as f32;
                            out.ruts.push(Rut {
                                x: prev.0 + dx * t,
                                z: prev.1 + dz * t,
                                dir: (dx / dist, dz / dist),
                                half_width: TIRE_WIDTH * 0.5,
                                half_len: dist / n as f32 * 0.6 + 0.004,
                                pressure,
                                round: false,
                            });
                        }
                    }
                }
                self.prev_axle = Some((axle.x, axle.z));
            }
            Mode::Releasing(t) => {
                let t2 = t + dt / 0.5;
                let parked = self.solve_parked((self.pose.origin.x, self.pose.origin.z), self.heading, ground);
                self.pose = Pose::lerp(&self.from_pose, &parked, smooth01(t2));
                if t2 >= 1.0 {
                    self.mode = Mode::Parked;
                    self.stamped_mass = -100.0; // stempl benene og hjulet, nu hvor den står
                } else {
                    self.mode = Mode::Releasing(t2);
                }
                self.dump = 0.0;
            }
        }

        // bevægelsen: fart og acceleration (glattet), hvor meget det ryster, og hvordan vandet svulper og jorden hænger efter
        let k = |rate: f32| 1.0 - (-rate * dt).exp();
        let a_raw = (fwd_speed - self.speed_f) / dt.max(1e-4);
        self.speed_f += (fwd_speed - self.speed_f) * k(14.0);
        self.accel_f += (a_raw.clamp(-10.0, 10.0) - self.accel_f) * k(10.0);
        let dyaw = ((self.heading - self.prev_heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI) / dt.max(1e-4);
        self.prev_heading = self.heading;
        self.yaw_rate += (dyaw.clamp(-3.0, 3.0) - self.yaw_rate) * k(10.0);
        self.vibe += ((self.speed_f.abs() / 2.0).min(1.0) - self.vibe) * k(8.0);
        // vandspejlets hældning er en fjeder: sat i gang eller bremset hælder det mod/væk fra bevægelsen, drejet svulper det mod ydersiden
        let target = ((-self.accel_f / 9.81).clamp(-0.4, 0.4), (-self.yaw_rate * self.speed_f / 9.81).clamp(-0.4, 0.4));
        let dts = dt.min(0.03);
        self.slosh_v.0 += (-45.0 * (self.slosh.0 - target.0) - 2.4 * self.slosh_v.0) * dts;
        self.slosh_v.1 += (-45.0 * (self.slosh.1 - target.1) - 2.4 * self.slosh_v.1) * dts;
        self.slosh = (self.slosh.0 + self.slosh_v.0 * dts, self.slosh.1 + self.slosh_v.1 * dts);
        self.lag = (-self.accel_f * 0.004).clamp(-0.015, 0.015);
        // indholdet lægges til rette efter hvordan bæret vender
        let up = Vec3::new(self.pose.fwd.y, self.pose.up.y, self.pose.lat().y);
        let capacity = self.capacity() as f32 * 1e-9;
        let soil = self.soil_total() as f32 * 1e-9;
        let water_free = (self.water - 0.3 * self.soil_total()).max(0.0) as f32 * 1e-9; // jorden suger de første 30 %
        self.contents.update(soil, water_free, capacity, up, self.slosh, self.lag);

        // vand løber ind, når den laveste kant er under vandet
        let rim = self.m.rim_y;
        let lowest = [(-0.5, 0.33), (0.55, 0.33), (-0.5, -0.33), (0.55, -0.33)]
            .iter()
            .map(|&(x, z)| self.pose.point(Vec3::new(x, rim, z)).y)
            .fold(f32::MAX, f32::min);
        let head = SEA - lowest;
        self.agitation *= (-2.0 * dt).exp();
        if head > 0.0 {
            let inflow = 0.09 * head.sqrt() as f64 * 1e9 * dt as f64;
            self.water += inflow.min(self.free());
            self.agitation = 1.0;
        }

        // vælt: jorden glider ud over forkanten, når bæret hælder nok fremad; vand løber ud ved mindre hældning
        let tilt = (-self.pose.fwd.y).clamp(-1.0, 1.0).asin();
        let (lip, lat) = (self.pose.point(self.m.lip), self.pose.lat());
        let fwd_h = Vec3::new(self.pose.fwd.x, 0.0, self.pose.fwd.z).normalized();
        let land_xz = (lip.x + fwd_h.x * 0.3, lip.z + fwd_h.z * 0.3);
        let land = Vec3::new(land_xz.0, ground.sample(land_xz.0, land_xz.1), land_xz.1);
        if self.mode == Mode::Held {
            let fs = smooth01((tilt - DUMP_ANGLE) / 0.22);
            if fs > 0.01 {
                let m = (0..5).max_by(|&a, &b| self.soil[a].total_cmp(&self.soil[b])).unwrap_or(1);
                let volume = (DUMP_RATE * dt.min(0.05) as f64 * fs as f64).min(self.soil[m]);
                if volume > 1e3 {
                    out.dump = Some(DumpSpec {
                        material: m,
                        volume,
                        from: lip + self.pose.up * 0.01,
                        velocity: self.pose.fwd * (0.5 + 1.2 * fs),
                        right: lat,
                        half_width: 0.17,
                        point: land,
                    });
                }
            }
            // vandet løber over forkanten, når det skrå vandspejl når den: jo mere vand, jo mindre hældning skal der til
            let water_free = (self.water - 0.3 * self.soil_total()).max(0.0);
            let level = self.surface((self.soil_total() + water_free) as f32 * 1e-9).0;
            let spill_angle = ((self.m.rim_y - level).max(0.0) / 0.5).atan();
            let fw = if water_free > 1e3 { smooth01((tilt - spill_angle) / 0.15) } else { 0.0 };
            if fw > 0.01 && self.water > 1e3 {
                self.water = (self.water - 12.0e6 * dt as f64 * fw as f64).max(0.0);
                self.agitation = 1.0;
                // dråberne falder fra kanten ned på jorden
                let n = (40.0 + 120.0 * fw) as u32;
                for k in 0..n {
                    let (a, b) = (rnd(k, self.frame), rnd(k + 777, self.frame));
                    let u = a;
                    let p = Vec3::new(
                        lip.x + (land.x - lip.x) * u + lat.x * (b - 0.5) * 0.3,
                        lip.y + (land.y - lip.y) * u * u,
                        lip.z + (land.z - lip.z) * u + lat.z * (b - 0.5) * 0.3,
                    );
                    self.stream.extend_from_slice(&[p.x, p.y, p.z, 0.0015 + 0.0015 * rnd(k + 5, self.frame), 6.0, rnd(k + 9, self.frame)]);
                }
            }
        }
        out
    }

    /// Jord er løbet ud af bæret (mm3): trækkes fra, mest fra det der er mest af.
    pub fn remove_soil(&mut self, mut volume: f64) {
        while volume > 1.0 {
            let m = (0..5).max_by(|&a, &b| self.soil[a].total_cmp(&self.soil[b])).unwrap_or(1);
            if self.soil[m] <= 0.0 {
                break;
            }
            let v = volume.min(self.soil[m]);
            self.soil[m] -= v;
            volume -= v;
        }
        if self.soil_total() < 2e3 {
            self.soil = [0.0; 5];
        }
    }

    /// Sigter man ned i bæret (stråle fra `eye` i retningen `dir`)? Så er det her jorden fra skovlen lander.
    pub fn tray_hit(&self, eye: Vec3, dir: Vec3, max: f32) -> Option<Vec3> {
        let (p, lat) = (&self.pose, self.pose.lat());
        let o = eye - p.origin;
        let (ol, dl) = (Vec3::new(o.dot(p.fwd), o.dot(p.up), o.dot(lat)), Vec3::new(dir.dot(p.fwd), dir.dot(p.up), dir.dot(lat)));
        if dl.y >= -1e-4 {
            return None;
        }
        let t = (self.m.rim_y - 0.02 - ol.y) / dl.y;
        if t < 0.0 || t > max {
            return None;
        }
        let (hx, hz) = (ol.x + dl.x * t - self.m.centre.0, ol.z + dl.z * t - self.m.centre.1);
        let radii = self.m.radii.last()?;
        let ang = hz.atan2(hx).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * RAYS as f32;
        let (i, f) = (ang.floor() as usize % RAYS, ang.fract());
        let r = radii[i] * (1.0 - f) + radii[(i + 1) % RAYS] * f;
        if (hx * hx + hz * hz).sqrt() <= r * 0.95 {
            Some(eye + dir * t)
        } else {
            None
        }
    }

    /// Hvor jorden ligger oppe i bæret (verden), til at lade den falde ned dér fra skovlen: toppen af dyngen.
    pub fn heap_top(&self) -> Vec3 {
        let a = self.contents.apex();
        self.pose.point(Vec3::new(a.x, a.y + 0.02, a.z))
    }

    /// De enkelte korn oven på jorden i bæret (seks tal pr. korn, i verdenens koordinater), lagt til `out`.
    pub fn heap_sprites(&self, time: f32, out: &mut Vec<f32>) {
        let pose = self.pose;
        self.contents.sprites(&|p| pose.point(p), &self.soil, time, self.vibe, self.lag, out);
    }

    /// Fyldning i bæret: højden og tværsnittet ved et rumfang (m3).
    fn surface(&self, v: f32) -> (f32, [f32; RAYS]) {
        let m = &self.m;
        let last = m.levels.len() - 1;
        if v <= 0.0 {
            return (m.levels[0], m.radii[0]);
        }
        if v >= m.vols[last] {
            return (m.levels[last], m.radii[last]);
        }
        let k = (0..last).find(|&k| v < m.vols[k + 1]).unwrap_or(last - 1);
        let t = (v - m.vols[k]) / (m.vols[k + 1] - m.vols[k]).max(1e-9);
        let mut r = [0.0; RAYS];
        for j in 0..RAYS {
            r[j] = m.radii[k][j] * (1.0 - t) + m.radii[k + 1][j] * t;
        }
        (m.levels[k] * (1.0 - t) + m.levels[k + 1] * t, r)
    }

    /// Tegner trillebøren med hjulet drejet og jord og vand i bæret.
    pub fn draw(&self, view: &Mat4, proj: &Mat4, eye: Vec3, sun: Vec3, time: f32) {
        let (gl, p) = (&self.gl, self.prog);
        let u = |prog: u32, name: &str| {
            let c = format!("{name}\0");
            unsafe { (gl.glGetUniformLocation)(prog, c.as_ptr()) }
        };
        let model = self.pose.matrix();
        // hjulet drejer om akslen: flyt akslen til origo, drej, flyt tilbage
        let (s, c) = self.wheel_angle.sin_cos();
        let a = self.m.axle;
        let spin = Mat4([c, s, 0.0, 0.0, -s, c, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, a.x - (c * a.x - s * a.y), a.y - (s * a.x + c * a.y), 0.0, 1.0]);
        let wheel = model.mul(&spin);
        unsafe {
            (gl.glUseProgram)(p);
            (gl.glUniformMatrix4fv)(u(p, "view"), 1, 0, view.0.as_ptr());
            (gl.glUniformMatrix4fv)(u(p, "proj"), 1, 0, proj.0.as_ptr());
            (gl.glUniform3f)(u(p, "eye"), eye.x, eye.y, eye.z);
            (gl.glUniform3f)(u(p, "sun"), sun.x, sun.y, sun.z);
            for (part, m) in self.parts.iter().zip([&model, &wheel]) {
                (gl.glUniformMatrix4fv)(u(p, "model"), 1, 0, m.0.as_ptr());
                (gl.glBindVertexArray)(part.vao);
                (gl.glDrawElementsInstanced)(TRIANGLES, part.indices, UNSIGNED_INT, std::ptr::null(), 1);
            }
        }

        // armene og handskerne, når man holder i den
        if self.is_cart() {
            let pose = self.pose;
            let g = self.m.grip;
            let grips = [pose.point(Vec3::new(g.x, g.y, g.z - GRIP_HALF_SPACING)), pose.point(Vec3::new(g.x, g.y, g.z + GRIP_HALF_SPACING))];
            let right = Vec3::new(self.body_yaw.cos(), 0.0, self.body_yaw.sin());
            let mesh = arms::build(grips, pose.fwd, pose.up, pose.lat(), self.body, right, (self.gait.head.0 * 0.6, self.gait.head.1 * 0.6));
            let n = mesh.vertices().min(24000);
            let identity = Mat4([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
            unsafe {
                (gl.glBindBuffer)(ARRAY_BUFFER, self.arms_vbo);
                (gl.glBufferSubData)(ARRAY_BUFFER, 0, (n * 20) as isize, mesh.data.as_ptr() as *const c_void);
                (gl.glUniformMatrix4fv)(u(p, "model"), 1, 0, identity.0.as_ptr());
                (gl.glBindVertexArray)(self.arms_vao);
                (gl.glDrawArrays)(TRIANGLES, 0, n);
            }
        }

        // jord og vand i bæret
        let muddy = (self.soil_total() / (self.soil_total() + self.water + 1.0)) as f32;
        let wet = (self.water / (self.soil_total() + 1.0)).min(1.0) as f32 * 0.8 + if self.water > 0.0 { 0.2 } else { 0.0 };
        self.contents.draw(&model, view, proj, eye, sun, time, &self.soil, wet.min(1.0), self.agitation, muddy.sqrt());
    }

    pub fn delete(&self) {
        unsafe {
            (self.gl.glDeleteProgram)(self.prog);
            for part in &self.parts {
                (self.gl.glDeleteVertexArrays)(1, &part.vao);
                (self.gl.glDeleteBuffers)(2, part.buffers.as_ptr());
            }
            self.contents.delete();
            (self.gl.glDeleteVertexArrays)(1, &self.arms_vao);
            (self.gl.glDeleteBuffers)(1, &self.arms_vbo);
        }
    }
}
