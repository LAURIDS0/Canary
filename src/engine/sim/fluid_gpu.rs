//! VÆSKE PÅ GRAFIKKORTET: den samme Position Based Fluids-metode som i `sim/fluid_cpu.rs`, men
//! skrevet som compute shadere (OpenGL 4.3), så hele simulationen kører på GPU'en.
//!
//! Det er det, der gør over 100.000 partikler mulige: grafikkortet har tusindvis af små
//! regnekerner, og partiklerne kan regnes på samtidigt. Partikeldata bliver desuden aldrig
//! hentet tilbage til CPU'en; tegningen læser direkte fra bufferen simulationen skriver i.
//!
//! # Hvordan et billede regnes (`GpuFluid::step`)
//! Hvert billede består af `SUBSTEPS` delskridt, og hvert delskridt kører disse trin
//! (shaderen `stage`-nummer i parentes):
//!
//! 0. ryd tælletabellen for gitterceller
//! 1. gæt hvor partiklerne ender (tyngdekraft), og tæl hvor mange der er i hver celle
//! 2. regn startpladsen for hver celle ud (en "prefix-sum")
//! 3. sortér partiklerne celle for celle (så naboer ligger side om side i hukommelsen)
//! 4. 5. 6. gentag `ITERATIONS` gange: hvor hårdt skal der skubbes (lambda), hvor meget skal
//!    hver partikel flyttes (delta), flyt dem
//! 7. 8. ny hastighed, viskositet og skum, og gem partiklernes nye tilstand
//!
//! Til sidst pakkes data til tegning (9). Alle trin ligger i én og samme shader, og `stage`
//! vælger hvilket der køres. Mellem to trin står en hukommelsesbarriere, så et trin altid
//! kan se det forrige trins resultater.

use std::f32::consts::PI;
use std::ffi::c_void;

use crate::engine::sim::fluid_cpu::initial_block;
use crate::engine::base::gl::*;
use crate::engine::base::math::Vec3;

// ------------------------------------------------------------------ indstillinger --
// Afstanden mellem partiklerne (`spacing`) og viskositeten vælges pr. beholder, så hver
// væskesort kan have sine egne. Resten er ens for alle væsker.
/// Delskridt pr. billede, og tryk-iterationer pr. delskridt. Mange små skridt er mere
/// stabile end få store med mange iterationer ("small steps"), og grafikkortet kan klare det.
const SUBSTEPS: usize = 4;
const ITERATIONS: usize = 2;
const DT: f32 = 1.0 / 60.0 / SUBSTEPS as f32;
const MAX_SPEED: f32 = 12.0;
/// Skummet aftager med 0.985 pr. billede; her er det pr. delskridt.
const FOAM_DECAY_PER_FRAME: f32 = 0.985;

/// Hvor mange tråde der kører sammen i en gruppe i shaderen.
const GROUP: usize = 256;

// ----------------------------------------------------------------------- shaderen --
/// Compute-shaderen. Tegnene `@NAVN@` bliver erstattet af tal fra Rust (se `source`).
const SHADER: &str = "#version 430
layout(local_size_x = 256) in;

// --- data på grafikkortet. A er partiklernes tilstand, B er den sorterede kopi vi regner på.
//     `.w` bruges til ekstra: skum (pos), lambda (pred) og antal naboer (delta). ---
layout(std430, binding = 0)  buffer PosA      { vec4 pos_a[]; };      // position, skum
layout(std430, binding = 1)  buffer VelA      { vec4 vel_a[]; };      // hastighed
layout(std430, binding = 2)  buffer PredA     { vec4 pred_a[]; };     // gættet position
layout(std430, binding = 3)  buffer PosB      { vec4 pos_b[]; };
layout(std430, binding = 4)  buffer VelB      { vec4 vel_b[]; };
layout(std430, binding = 5)  buffer PredB     { vec4 pred_b[]; };     // gættet position, lambda
layout(std430, binding = 6)  buffer Cells     { uint cell_start[]; }; // først antal, så startplads
layout(std430, binding = 7)  buffer CellId    { uint cell_id[]; };    // hvilken celle hver partikel er i
layout(std430, binding = 8)  buffer CellLocal { uint cell_local[]; }; // placering inden i cellen
layout(std430, binding = 9)  buffer Delta     { vec4 delta[]; };      // flytning, antal naboer
layout(std430, binding = 10) buffer VelNew    { vec4 vel_new[]; };
layout(std430, binding = 11) buffer Render    { float render_data[]; }; // 6 tal pr. partikel til tegning

uniform int stage;               // hvilket trin der køres
uniform int n;                   // antal partikler
uniform int cells;               // antal gitterceller
uniform int dim_x, dim_y, dim_z; // gitterets størrelse i celler
uniform vec3 box;                // boksens størrelse
uniform float rho0;              // tætheden i hvilevand
uniform vec3 origin;             // beholderens placering i verden (lægges til ved tegning)
#define dims ivec3(dim_x, dim_y, dim_z)

const float H = @H@;
const float H2 = @H2@;
const float DT = @DT@;
const float POLY6 = @POLY6@;
const float SPIKY_GRAD = @SPIKY@;
const float EPS_RELAX = @EPS@;
const float S_CORR_K = @SCORR@;
const float VISC = @VISC@;
const float MAX_STEP = @MAXSTEP@;
const float MAX_SPEED = @MAXSPEED@;
const float WALL = @WALL@;
const float FOAM_DECAY = @FOAMDECAY@;
const vec3 GRAVITY = vec3(0.0, -9.81, 0.0);

// tæthedskernen som funktion af afstanden i anden
float poly6(float r2) { float d = H2 - r2; return POLY6 * d * d * d; }

// kernens gradient: retningen væk fra naboen, stejlere jo tættere
vec3 spiky_grad(vec3 d, float r) {
    if (r < 1e-6) return vec3(0.0);
    return d * (SPIKY_GRAD * (H - r) * (H - r) / r);
}

// hold et punkt inden for boksen
vec3 clamp_box(vec3 p) { return clamp(p, vec3(WALL), box - vec3(WALL)); }

ivec3 cell_coords(vec3 p) { return clamp(ivec3(max(p / H, vec3(0.0))), ivec3(0), dims - ivec3(1)); }
int cell_index(ivec3 c) { return (c.z * dims.y + c.y) * dims.x + c.x; }

shared uint chunk_sum[256];

void main() {
    uint i = gl_GlobalInvocationID.x;

    // ---- trin 0: ryd tælletabellen (en plads mere end der er celler) ----
    if (stage == 0) {
        if (i <= uint(cells)) cell_start[i] = 0u;
        return;
    }

    // ---- trin 2: prefix-sum: gør antal pr. celle til startplads for hver celle. Kører i
    //      én gruppe: hver tråd tager en del af cellerne, så lægges delene sammen. ----
    if (stage == 2) {
        uint t = gl_LocalInvocationID.x;
        uint per = (uint(cells) + 255u) / 256u;
        uint lo = min(t * per, uint(cells)), hi = min(lo + per, uint(cells));
        uint sum = 0u;
        for (uint c = lo; c < hi; c++) sum += cell_start[c];
        chunk_sum[t] = sum;
        barrier();
        if (t == 0u) {                                   // lægger delene sammen i rækkefølge
            uint acc = 0u;
            for (int k = 0; k < 256; k++) { uint s = chunk_sum[k]; chunk_sum[k] = acc; acc += s; }
            cell_start[cells] = acc;                    // sidste plads = antal partikler
        }
        barrier();
        uint run = chunk_sum[t];
        for (uint c = lo; c < hi; c++) { uint v = cell_start[c]; cell_start[c] = run; run += v; }
        return;
    }

    if (i >= uint(n)) return;

    // ---- trin 1: tyngdekraft, gæt hvor partiklen ender, og tæl den i sin celle ----
    if (stage == 1) {
        vec3 v = vel_a[i].xyz + GRAVITY * DT;
        vec3 p = clamp_box(pos_a[i].xyz + v * DT);
        vel_a[i].xyz = v;
        pred_a[i].xyz = p;
        uint c = uint(cell_index(cell_coords(p)));
        cell_id[i] = c;
        cell_local[i] = atomicAdd(cell_start[c], 1u);    // min plads blandt cellens partikler
        return;
    }

    // ---- trin 3: sortér: flyt partiklen til sin plads (cellens start + placering i cellen) ----
    if (stage == 3) {
        uint d = cell_start[cell_id[i]] + cell_local[i];
        pos_b[d] = pos_a[i];
        vel_b[d] = vel_a[i];
        pred_b[d] = pred_a[i];
        return;
    }

    // Fra her af regner vi på de sorterede data (B). Naboerne findes i cellerne omkring
    // partiklen. Celler med samme y og z ligger side om side, så de 3 celler i x-retningen
    // er ét sammenhængende stykke af partikel-arrayet.

    // ---- trin 4: tryk (lambda): hvor hårdt skal partiklen og dens naboer skubbes? ----
    if (stage == 4) {
        vec3 pi = pred_b[i].xyz;
        float rho = poly6(0.0);                          // partiklen tæller selv med
        vec3 grad = vec3(0.0);                           // hvordan tætheden ændres hvis partiklen flytter sig
        float sumsq = 0.0, cnt = 0.0;
        ivec3 cc = cell_coords(pi);
        for (int z = max(cc.z - 1, 0); z <= min(cc.z + 1, dims.z - 1); z++)
        for (int y = max(cc.y - 1, 0); y <= min(cc.y + 1, dims.y - 1); y++) {
            int row = (z * dims.y + y) * dims.x;
            uint s = cell_start[row + max(cc.x - 1, 0)];
            uint e = cell_start[row + min(cc.x + 1, dims.x - 1) + 1];
            for (uint j = s; j < e; j++) {
                if (j == i) continue;
                vec3 d = pi - pred_b[j].xyz;
                float r2 = dot(d, d);
                if (r2 >= H2) continue;
                cnt += 1.0;
                rho += poly6(r2);
                vec3 g = spiky_grad(d, sqrt(r2)) / rho0;
                grad += g;
                sumsq += dot(g, g);
            }
        }
        sumsq += dot(grad, grad);
        float c = max(rho / rho0 - 1.0, 0.0);            // for tæt? (tyndere end vand = 0)
        pred_b[i].w = -c / (sumsq + EPS_RELAX);
        delta[i].w = cnt;
        return;
    }

    // ---- trin 5: flytning (delta): summen af skub fra alle naboerne ----
    if (stage == 5) {
        vec3 pi = pred_b[i].xyz;
        float li = pred_b[i].w;
        float w_dq = poly6(0.04 * H2);                   // til det kunstige overfladetryk
        vec3 sum = vec3(0.0);
        ivec3 cc = cell_coords(pi);
        for (int z = max(cc.z - 1, 0); z <= min(cc.z + 1, dims.z - 1); z++)
        for (int y = max(cc.y - 1, 0); y <= min(cc.y + 1, dims.y - 1); y++) {
            int row = (z * dims.y + y) * dims.x;
            uint s = cell_start[row + max(cc.x - 1, 0)];
            uint e = cell_start[row + min(cc.x + 1, dims.x - 1) + 1];
            for (uint j = s; j < e; j++) {
                if (j == i) continue;
                vec3 d = pi - pred_b[j].xyz;
                float r2 = dot(d, d);
                if (r2 >= H2) continue;
                float ratio = poly6(r2) / w_dq;
                float s_corr = -S_CORR_K * ratio * ratio * ratio * ratio;
                sum += spiky_grad(d, sqrt(r2)) * (li + pred_b[j].w + s_corr);
            }
        }
        delta[i].xyz = sum / rho0;
        return;
    }

    // ---- trin 6: flyt partiklen (højst MAX_STEP, og inden for boksen) ----
    if (stage == 6) {
        vec3 d = delta[i].xyz;
        float l = length(d);
        if (l > MAX_STEP) d *= MAX_STEP / l;
        pred_b[i].xyz = clamp_box(pred_b[i].xyz + d);
        return;
    }

    // ---- trin 7: ny hastighed = hvor langt partiklen faktisk kom ----
    if (stage == 7) {
        vel_new[i] = vec4((pred_b[i].xyz - pos_b[i].xyz) / DT, 0.0);
        return;
    }

    // ---- trin 8: viskositet (jævn hastigheden ud med naboerne), skum, og gem tilstanden ----
    if (stage == 8) {
        vec3 pi = pred_b[i].xyz;
        vec3 vi = vel_new[i].xyz;
        vec3 dv = vec3(0.0);
        ivec3 cc = cell_coords(pi);
        for (int z = max(cc.z - 1, 0); z <= min(cc.z + 1, dims.z - 1); z++)
        for (int y = max(cc.y - 1, 0); y <= min(cc.y + 1, dims.y - 1); y++) {
            int row = (z * dims.y + y) * dims.x;
            uint s = cell_start[row + max(cc.x - 1, 0)];
            uint e = cell_start[row + min(cc.x + 1, dims.x - 1) + 1];
            for (uint j = s; j < e; j++) {
                if (j == i) continue;
                vec3 d = pi - pred_b[j].xyz;
                float r2 = dot(d, d);
                if (r2 < H2) dv += (vel_new[j].xyz - vi) * (poly6(r2) / rho0);
            }
        }
        vec3 v = vi + dv * VISC;
        float speed = length(v);
        if (speed > MAX_SPEED) { v *= MAX_SPEED / speed; speed = MAX_SPEED; }
        // skum: hurtig og få naboer (sprøjt), aftager langsomt
        float airy = clamp((30.0 - delta[i].w) / 20.0, 0.0, 1.0);
        float target = clamp((speed - 1.0) * 0.5, 0.0, 1.0) * (0.3 + 0.7 * airy);
        float foam = max(pos_b[i].w * FOAM_DECAY, target);
        vel_a[i] = vec4(v, 0.0);
        pos_a[i] = vec4(pi, foam);
        return;
    }

    // ---- trin 9: pak data til tegning: x, y, z, fart, skum, støtte (naboer: 0 = alene) ----
    if (stage == 9) {
        vec4 p = pos_a[i];
        uint o = i * 6u;
        render_data[o] = p.x + origin.x;
        render_data[o + 1u] = p.y + origin.y;
        render_data[o + 2u] = p.z + origin.z;
        render_data[o + 3u] = length(vel_a[i].xyz);
        render_data[o + 4u] = p.w;
        render_data[o + 5u] = clamp(delta[i].w / 30.0, 0.0, 1.0);
        return;
    }
}
";

/// Kernens rækkevidde for en given afstand mellem partiklerne (ca. 33 naboer).
fn kernel_radius(spacing: f32) -> f32 {
    2.0 * spacing
}

/// Shaderens kildetekst med tallene indsat, for en beholder med partikler `spacing` fra hinanden
/// og en given viskositet (0 = tyndt som vand, tæt på 1 = tykt som honning).
fn source(spacing: f32, viscosity: f32) -> String {
    let h = kernel_radius(spacing);
    let h2 = h * h;
    let poly6 = 315.0 / (64.0 * PI * h.powi(9));
    let spiky = -45.0 / (PI * h.powi(6));
    // Samme tal som i `sim/fluid_cpu.rs`, skaleret efter kernens størrelse (se dér hvad de betyder)
    let eps_relax = 200.0 * (0.08 / h) * (0.08 / h);
    let s_corr_k = 1.0e-4 * (h / 0.08) * (h / 0.08);
    let max_step = 0.3 * spacing;
    let wall = 0.5 * spacing;
    let foam_decay = FOAM_DECAY_PER_FRAME.powf(1.0 / SUBSTEPS as f32);
    // `{:e}` skriver tallet med eksponent (f.eks. 1.5e-4), som GLSL forstår
    [
        ("@H@", h), ("@H2@", h2), ("@DT@", DT), ("@POLY6@", poly6), ("@SPIKY@", spiky), ("@EPS@", eps_relax),
        ("@SCORR@", s_corr_k), ("@VISC@", viscosity), ("@MAXSTEP@", max_step), ("@MAXSPEED@", MAX_SPEED),
        ("@WALL@", wall), ("@FOAMDECAY@", foam_decay),
    ]
    .iter()
    .fold(SHADER.to_string(), |s, (name, v)| s.replace(name, &format!("{v:e}")))
}

/// Tætheden i hvilevand: summen af kernen over et ideelt gitter af partikler `spacing` fra hinanden.
fn rest_density(spacing: f32) -> f32 {
    let h = kernel_radius(spacing);
    let poly6 = |r2: f32| {
        let d = h * h - r2;
        315.0 / (64.0 * PI * h.powi(9)) * d * d * d
    };
    let reach = (h / spacing).ceil() as i32;
    let mut rho = 0.0;
    for z in -reach..=reach {
        for y in -reach..=reach {
            for x in -reach..=reach {
                let r2 = ((x * x + y * y + z * z) as f32) * spacing * spacing;
                if r2 < h * h {
                    rho += poly6(r2);
                }
            }
        }
    }
    rho
}

// ------------------------------------------------------------------- væsken --
/// Væsken på grafikkortet.
pub struct GpuFluid {
    gl: Gl,
    c: Gl43,
    program: u32,
    /// Afstand mellem partiklerne og kernens rækkevidde for netop denne beholder.
    spacing: f32,
    h: f32,
    /// Beholderens placering i verden (lægges til, når data pakkes til tegning).
    origin: Vec3,
    /// Alle lagerbuffere, i samme rækkefølge som `binding` i shaderen (0..=11).
    buffers: [u32; 12],
    count: usize,
    cells: usize,
    size: Vec3,
    rho0: f32,
    loc_stage: i32,
}

impl GpuFluid {
    /// Opretter shaderen og bufferne og lægger en blok væske klar. Kræver en aktiv 4.3-kontekst.
    /// `size` er beholderens størrelse, `origin` dens placering i verden, `spacing` afstanden
    /// mellem partiklerne og `viscosity` hvor tyk væsken er (0 = som vand, tæt på 1 = som honning).
    pub fn new(gl: Gl, c: Gl43, size: Vec3, origin: Vec3, spacing: f32, viscosity: f32) -> Result<GpuFluid, String> {
        let program = compile_compute(&gl, &source(spacing, viscosity))?;
        let initial = initial_block(size, spacing);
        let count = initial.len();
        let h = kernel_radius(spacing);
        let dims = Self::dims(size, h);
        let cells = (dims.0 * dims.1 * dims.2) as usize;

        let mut f = GpuFluid {
            gl,
            c,
            program,
            spacing,
            h,
            origin,
            buffers: [0; 12],
            count,
            cells,
            size,
            rho0: rest_density(spacing),
            loc_stage: 0,
        };
        // størrelsen i bytes af hver buffer: 4 tal (16 bytes) pr. partikel for de fleste
        let v4 = count * 16;
        let sizes = [v4, v4, v4, v4, v4, v4, (cells + 1) * 4, count * 4, count * 4, v4, v4, count * 24];
        unsafe {
            (gl.glGenBuffers)(12, f.buffers.as_mut_ptr());
            for (binding, (&buf, &bytes)) in f.buffers.iter().zip(&sizes).enumerate() {
                (gl.glBindBuffer)(SHADER_STORAGE_BUFFER, buf);
                (gl.glBufferData)(SHADER_STORAGE_BUFFER, bytes as isize, std::ptr::null(), DYNAMIC_DRAW);
                (c.glBindBufferBase)(SHADER_STORAGE_BUFFER, binding as u32, buf); // knyt til shaderens `binding`
            }
            f.loc_stage = (gl.glGetUniformLocation)(program, b"stage\0".as_ptr());
        }
        f.reset(&initial);
        Ok(f)
    }

    /// Gitterets størrelse i celler (cellerne er `H` store).
    fn dims(size: Vec3, h: f32) -> (i32, i32, i32) {
        ((size.x / h).ceil() as i32 + 1, (size.y / h).ceil() as i32 + 1, (size.z / h).ceil() as i32 + 1)
    }

    /// Starter forfra med en ny blok vand.
    pub fn restart(&mut self) {
        let initial = initial_block(self.size, self.spacing);
        self.reset(&initial);
    }

    /// Lægger startpositionerne på grafikkortet og nulstiller hastighederne.
    fn reset(&mut self, initial: &[Vec3]) {
        let gl = &self.gl;
        let mut pos = Vec::with_capacity(self.count * 4);
        for p in initial {
            pos.extend_from_slice(&[p.x, p.y, p.z, 0.0]); // sidste tal = skum (0)
        }
        let zeros = vec![0.0f32; self.count * 4];
        unsafe {
            (gl.glBindBuffer)(SHADER_STORAGE_BUFFER, self.buffers[0]); // positioner (A)
            (gl.glBufferSubData)(SHADER_STORAGE_BUFFER, 0, (pos.len() * 4) as isize, pos.as_ptr() as *const c_void);
            (gl.glBindBuffer)(SHADER_STORAGE_BUFFER, self.buffers[1]); // hastigheder (A)
            (gl.glBufferSubData)(SHADER_STORAGE_BUFFER, 0, (zeros.len() * 4) as isize, zeros.as_ptr() as *const c_void);
        }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    /// Bufferen med data til tegning (6 tal pr. partikel: x, y, z, fart, skum, støtte).
    pub fn render_buffer(&self) -> u32 {
        self.buffers[11]
    }

    /// Flytter væsken ét billede frem (1/60 sekund). Det hele sker på grafikkortet.
    pub fn step(&self) {
        let gl = &self.gl;
        let groups_n = self.count.div_ceil(GROUP) as u32;
        let groups_cells = (self.cells + 1).div_ceil(GROUP) as u32;
        let dims = Self::dims(self.size, self.h);
        unsafe {
            // sandets compute shader bruger de samme `binding`-numre til sine egne buffere, så
            // vandets bufferes skal bindes igen, hver gang vi kører
            for (binding, &buf) in self.buffers.iter().enumerate() {
                (self.c.glBindBufferBase)(SHADER_STORAGE_BUFFER, binding as u32, buf);
            }
            (gl.glUseProgram)(self.program);
            // tal der er ens for alle trin
            let u = |name: &[u8]| (gl.glGetUniformLocation)(self.program, name.as_ptr());
            (gl.glUniform1i)(u(b"n\0"), self.count as i32);
            (gl.glUniform1i)(u(b"cells\0"), self.cells as i32);
            (gl.glUniform1i)(u(b"dim_x\0"), dims.0);
            (gl.glUniform1i)(u(b"dim_y\0"), dims.1);
            (gl.glUniform1i)(u(b"dim_z\0"), dims.2);
            (gl.glUniform3f)(u(b"box\0"), self.size.x, self.size.y, self.size.z);
            (gl.glUniform1f)(u(b"rho0\0"), self.rho0);
            (gl.glUniform3f)(u(b"origin\0"), self.origin.x, self.origin.y, self.origin.z);

            for _ in 0..SUBSTEPS {
                self.run(0, groups_cells); // ryd tabellen
                self.run(1, groups_n); // gæt og tæl
                self.run(2, 1); // startpladser
                self.run(3, groups_n); // sortér
                for _ in 0..ITERATIONS {
                    self.run(4, groups_n); // lambda
                    self.run(5, groups_n); // delta
                    self.run(6, groups_n); // flyt
                }
                self.run(7, groups_n); // hastighed
                self.run(8, groups_n); // viskositet, skum, gem
            }
            self.run(9, groups_n); // pak til tegning
            // tegningen læser bufferen som vertex-data: sørg for at skrivningen er færdig
            (self.c.glMemoryBarrier)(SHADER_STORAGE_BARRIER_BIT | VERTEX_ATTRIB_ARRAY_BARRIER_BIT);
        }
    }

    /// Kører ét trin i shaderen på `groups` grupper af 256 tråde og venter på at det er færdigt.
    unsafe fn run(&self, stage: i32, groups: u32) {
        unsafe {
            (self.gl.glUniform1i)(self.loc_stage, stage);
            (self.c.glDispatchCompute)(groups, 1, 1);
            (self.c.glMemoryBarrier)(SHADER_STORAGE_BARRIER_BIT);
        }
    }

    /// Frigiver alt på grafikkortet. Kaldes, mens konteksten stadig er aktiv.
    pub fn delete(&self) {
        unsafe {
            (self.gl.glDeleteBuffers)(12, self.buffers.as_ptr());
            (self.gl.glDeleteProgram)(self.program);
        }
    }
}
