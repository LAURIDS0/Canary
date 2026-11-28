//! KORN PÅ GRAFIKKORTET: en granulær simulation, hvor hvert korn er en lille kugle. Bruges til
//! sand, jord, grus, sne, ler, salt, ris, kaffe og alt andet der består af mange små korn.
//!
//! Sådanne materialer opfører sig hverken som en væske eller som et fast stof: de flyder, når de
//! skubbes, men ligger stille i en bunke, når de får lov. Det skyldes friktion (og for jord, ler og
//! sne også klæbrighed) mellem kornene. Her simuleres det med den samme "position based"-metode
//! som væskerne:
//!
//! * Hvert korn er en kugle. Overlapper to korn, skubbes de fra hinanden (**kontakt**).
//! * Når to korn glider mod hinanden, bremser **friktionen** dem. Er glidningen lille nok (inden
//!   for friktionskeglen), stopper den helt, og kornene hænger fast i hinanden. Det får materialet
//!   til at ligge i en bunke med en hældning (hvilevinklen) i stedet for at flyde ud som vand.
//! * Er materialet **klæbrigt** (jord, ler, sne), trækkes korn der næsten rører hinanden svagt
//!   sammen, så der opstår klumper og stejle skrænter.
//! * Beholderens vægge og gulv har også friktion.
//! * Korn der næsten ikke bevæger sig, og som rører andre, "sover" (står helt stille), så
//!   bunken ikke dirrer.
//!
//! Hvad der gør ét materiale forskelligt fra et andet, er `GranularParams` (se
//! `worlds/granular.rs` for tabellen over materialer). Trinene er de samme som i
//! `sim/fluid_gpu.rs` (sortér i gitterceller, find naboer), men selve beregningen er enklere:
//! kun kontakter og friktion, ingen tæthed.
//!
//! Hver beholder simulerer i sine egne koordinater, og `origin` lægges til, når data pakkes til
//! tegning.

use std::ffi::c_void;

use crate::engine::base::gl::*;
use crate::engine::base::math::Vec3;

// ------------------------------------------------------------------ indstillinger --
/// Det der gør ét materiale forskelligt fra et andet. Udfyldes fra `worlds/granular.rs`.
#[derive(Clone, Copy)]
pub struct GranularParams {
    /// Et korns radius i meter.
    pub radius: f32,
    /// Friktion mellem korn. Statisk = hvor stor en glidning der bliver holdt helt fast; kinetisk =
    /// bremsningen, når de glider. Højere end i virkeligheden (ca. 0.6), fordi metoden kun løser
    /// kontakterne nogenlunde, og så skal friktionen kompensere.
    pub friction_static: f32,
    pub friction_kinetic: f32,
    /// Friktion mod beholderens gulv og vægge.
    pub wall_friction: f32,
    /// Hvor meget fart et korn beholder pr. delskridt, når det rører andre (under 1 = energitab:
    /// kornene preller ikke, og et styrt får ikke materialet til at sprøjte ud som en væske).
    pub contact_damping: f32,
    /// Klæbrighed (0 = tørt og løbende som sand, 0.3 = meget klæbrigt som ler).
    pub cohesion: f32,
}

/// Delskridt pr. billede og kontakt-iterationer pr. delskridt.
const SUBSTEPS: usize = 4;
const ITERATIONS: usize = 5;
const DT: f32 = 1.0 / 60.0 / SUBSTEPS as f32;
/// Hvor meget af en kontakt-korrektion der bruges pr. iteration (under 1 = roligere).
const RELAX: f32 = 0.7;
/// Korn under denne fart (m/s), som rører andre, står helt stille.
const SLEEP_SPEED: f32 = 0.12;
/// Lille luftmodstand pr. delskridt for korn i luften.
const DAMPING: f32 = 0.9995;
/// Et korn der rører andre bevæger sig aldrig hurtigere end dette (m/s). Sammenklemte korn ved et
/// styrt skyder ellers energi ud og slynger enkelte korn langt væk.
const CONTACT_MAX_SPEED: f32 = 1.2;
/// Hvor langt væk fra et korn et nabokorn kan klæbe, som andel af kornets diameter.
const COHESION_RANGE: f32 = 0.15;
/// Terningen af korn i starten er så mange meter på hver led.
const BLOCK_SIDE: f32 = 0.34;
const GROUP: usize = 256;

// ----------------------------------------------------------------------- shaderen --
/// Compute-shaderen. `@NAVN@` bliver erstattet af tal fra Rust. Trinene køres i rækkefølge, se
/// `step`. 0-3 er sortering i gitterceller (som i sim/fluid_gpu.rs), 4-7 er selve sandet.
const SHADER: &str = "#version 430
layout(local_size_x = 256) in;

layout(std430, binding = 0)  buffer PosA      { vec4 pos_a[]; };
layout(std430, binding = 1)  buffer VelA      { vec4 vel_a[]; };
layout(std430, binding = 2)  buffer PredA     { vec4 pred_a[]; };
layout(std430, binding = 3)  buffer PosB      { vec4 pos_b[]; };
layout(std430, binding = 4)  buffer VelB      { vec4 vel_b[]; };
layout(std430, binding = 5)  buffer PredB     { vec4 pred_b[]; };
layout(std430, binding = 6)  buffer Cells     { uint cell_start[]; };
layout(std430, binding = 7)  buffer CellId    { uint cell_id[]; };
layout(std430, binding = 8)  buffer CellLocal { uint cell_local[]; };
layout(std430, binding = 9)  buffer Delta     { vec4 delta[]; };      // korrektion, antal kontakter
layout(std430, binding = 11) buffer Render    { float render_data[]; };

uniform int stage;
uniform int n;
uniform int cells;
uniform int dim_x, dim_y, dim_z;
uniform vec3 box;                // kassens størrelse
uniform vec3 origin;             // kassens placering i verden (lægges til ved tegning)
#define dims ivec3(dim_x, dim_y, dim_z)

const float R = @R@;
const float D = @D@;
const float D2 = @D2@;
const float REACH2 = @REACH2@;                  // (diameter + klæbe-rækkevidde) i anden
const float CELL = @CELL@;                      // gittercellens størrelse
const float COH = @COH@;                        // klæbrighed
const float DT = @DT@;
const float MU_S = @MUS@;
const float MU_K = @MUK@;
const float WALL_MU = @WALLMU@;
const float RELAX = @RELAX@;
const float SLEEP = @SLEEP@;
const float DAMP = @DAMP@;
const float CDAMP = @CDAMP@;
const float CMAX = @CMAX@;
const vec3 GRAVITY = vec3(0.0, -9.81, 0.0);

ivec3 cell_coords(vec3 p) { return clamp(ivec3(max(p / CELL, vec3(0.0))), ivec3(0), dims - ivec3(1)); }
int cell_index(ivec3 c) { return (c.z * dims.y + c.y) * dims.x + c.x; }

// Holder et korn inden for kassen. Rører det en væg, bremses dets bevægelse langs væggen
// af friktion (Coulomb: højst `WALL_MU` gange hvor dybt det skubbede ind i væggen).
vec3 wall(vec3 p, vec3 x) {
    vec3 q = clamp(p, vec3(R), box - vec3(R));
    vec3 pen = abs(p - q);                                // hvor dybt ind i hver væg
    float pm = max(pen.x, max(pen.y, pen.z));
    if (pm <= 0.0) return q;
    vec3 disp = q - x;                                    // hele bevægelsen dette delskridt
    vec3 tangent = disp;                                  // delen langs væggen
    if (pen.x > 0.0) tangent.x = 0.0;
    if (pen.y > 0.0) tangent.y = 0.0;
    if (pen.z > 0.0) tangent.z = 0.0;
    float tl = length(tangent);
    if (tl > 1e-9) {
        float keep = max(0.0, 1.0 - WALL_MU * pm / tl);   // hvor meget af glidningen der bliver
        q = x + (disp - tangent) + tangent * keep;
    }
    return q;
}

shared uint chunk_sum[256];

void main() {
    uint i = gl_GlobalInvocationID.x;

    // ---- trin 0: ryd tælletabellen ----
    if (stage == 0) {
        if (i <= uint(cells)) cell_start[i] = 0u;
        return;
    }

    // ---- trin 2, 8, 9: prefix-sum (antal pr. celle -> startplads). Sandet har over en million
    //      celler, så det deles i blokke på 4096 celler, som tages af hver sin gruppe:
    //      2: hver blok lægger sine celler sammen (summen gemmes i delta[blok].x)
    //      8: blokkenes summer lægges sammen i rækkefølge (kun få blokke, så én tråd klarer det)
    //      9: hver blok regner startpladsen for sine celler ud, med blokkens start lagt til ----
    if (stage == 2 || stage == 9) {
        uint g = gl_WorkGroupID.x;
        uint t = gl_LocalInvocationID.x;
        uint base = g * 4096u + t * 16u;                 // denne tråds 16 celler
        uint sum = 0u;
        for (uint k = 0u; k < 16u; k++) {
            uint c = base + k;
            if (c < uint(cells)) sum += cell_start[c];
        }
        chunk_sum[t] = sum;
        barrier();
        if (t == 0u) {
            if (stage == 2) {
                uint acc = 0u;                           // trin 2: blokkens samlede sum
                for (int k = 0; k < 256; k++) acc += chunk_sum[k];
                delta[g].x = float(acc);
            } else {
                uint acc = 0u;                           // trin 9: tråd-summer til startpladser inde i blokken
                for (int k = 0; k < 256; k++) { uint s = chunk_sum[k]; chunk_sum[k] = acc; acc += s; }
            }
        }
        barrier();
        if (stage == 9) {
            uint run = uint(delta[g].x) + chunk_sum[t];
            for (uint k = 0u; k < 16u; k++) {
                uint c = base + k;
                if (c < uint(cells)) { uint v = cell_start[c]; cell_start[c] = run; run += v; }
            }
        }
        return;
    }
    if (stage == 8) {
        if (gl_LocalInvocationID.x == 0u) {
            uint blocks = (uint(cells) + 4095u) / 4096u;
            float run = 0.0;
            for (uint g = 0u; g < blocks; g++) { float s = delta[g].x; delta[g].x = run; run += s; }
            cell_start[cells] = uint(run);               // sidste plads = antal korn
        }
        return;
    }

    if (i >= uint(n)) return;

    // ---- trin 1: tyngdekraft, gæt hvor kornet ender, og tæl det i sin celle ----
    if (stage == 1) {
        vec3 v = vel_a[i].xyz + GRAVITY * DT;
        vec3 p = clamp(pos_a[i].xyz + v * DT, vec3(R), box - vec3(R));
        vel_a[i].xyz = v;
        pred_a[i].xyz = p;
        uint c = uint(cell_index(cell_coords(p)));
        cell_id[i] = c;
        cell_local[i] = atomicAdd(cell_start[c], 1u);
        return;
    }

    // ---- trin 3: sortér kornene celle for celle (naboer kommer til at ligge side om side) ----
    if (stage == 3) {
        uint d = cell_start[cell_id[i]] + cell_local[i];
        pos_b[d] = pos_a[i];
        vel_b[d] = vel_a[i];
        pred_b[d] = pred_a[i];
        return;
    }

    // ---- trin 4: kontakter og friktion. For hvert nabokorn der overlapper: skub fra hinanden,
    //      og bremse den sidelæns glidning mellem dem. ----
    if (stage == 4) {
        vec3 pi = pred_b[i].xyz;
        vec3 move_i = pi - pos_b[i].xyz;                  // hvor langt kornet er kommet i dette delskridt
        vec3 corr = vec3(0.0);
        float contacts = 0.0;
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
                if (r2 >= REACH2 || r2 < 1e-12) continue; // for langt væk til at røre eller klæbe
                float dist = sqrt(r2);
                vec3 nrm = d / dist;                      // retning væk fra nabokornet
                float pen = D - dist;                     // positiv = de overlapper, negativ = lille mellemrum
                if (pen <= 0.0) {
                    // klæbrighed (jord, ler, sne): korn lige ved siden af hinanden trækkes svagt sammen
                    corr += 0.5 * pen * nrm * COH;
                    contacts += (COH > 0.0) ? 1.0 : 0.0;
                    continue;
                }
                corr += 0.5 * pen * nrm;                  // hver tager halvdelen af skubbet
                // friktion: bevægelsen af mig i forhold til naboen, langs berøringsfladen
                vec3 rel = move_i - (pred_b[j].xyz - pos_b[j].xyz);
                vec3 tang = rel - dot(rel, nrm) * nrm;
                float tl = length(tang);
                if (tl > 1e-9) {
                    if (tl < MU_S * pen) corr -= 0.5 * tang;                       // hænger fast
                    else corr -= 0.5 * tang * min(MU_K * pen / tl, 1.0);           // glider, men bremses
                }
                contacts += 1.0;
            }
        }
        delta[i] = vec4(corr, contacts);
        return;
    }

    // ---- trin 5: flyt kornet efter kontakternes korrektion (aldrig mere end et halvt korn ad gangen) ----
    if (stage == 5) {
        vec3 d = delta[i].xyz * RELAX;
        float l = length(d);
        if (l > 0.5 * R) d *= 0.5 * R / l;
        pred_b[i].xyz = wall(pred_b[i].xyz + d, pos_b[i].xyz);
        return;
    }

    // ---- trin 6: ny hastighed. Korn der næsten står stille og rører andre, sover. ----
    if (stage == 6) {
        vec3 x = pos_b[i].xyz;
        vec3 p = pred_b[i].xyz;
        vec3 v = (p - x) / DT;
        if (delta[i].w > 0.0 && length(v) < SLEEP) {
            p = x;                                        // bliv liggende
            v = vec3(0.0);
        } else {
            v *= (delta[i].w > 0.0) ? CDAMP : DAMP;       // uelastisk: kontakt æder energi
            float sp = length(v);
            if (delta[i].w > 0.0 && sp > CMAX) v *= CMAX / sp; // sammenklemte korn slynges ikke langt væk
        }
        vel_a[i] = vec4(v, 0.0);
        pos_a[i] = vec4(p, 0.0);
        return;
    }

    // ---- trin 7: pak til tegning: position (i verden), fart, skum (0), støtte (1) ----
    if (stage == 7) {
        vec4 p = pos_a[i];
        uint o = i * 6u;
        render_data[o] = p.x + origin.x;
        render_data[o + 1u] = p.y + origin.y;
        render_data[o + 2u] = p.z + origin.z;
        render_data[o + 3u] = length(vel_a[i].xyz);
        render_data[o + 4u] = 0.0;
        render_data[o + 5u] = 1.0;
        return;
    }
}
";

/// Gitterceller er en anelse større end to korn, så klæbrighedens rækkevidde også ligger inden
/// for nabocellerne (en celle og dens 26 naboer dækker alle korn der kan påvirke hinanden).
const CELL_FACTOR: f32 = 1.0 + COHESION_RANGE;

/// Shaderens kildetekst med tallene indsat for netop dette materiale.
fn source(p: &GranularParams) -> String {
    let d = 2.0 * p.radius; // et korns diameter
    let reach = d * (1.0 + COHESION_RANGE); // så langt væk kan et nabokorn røre eller klæbe
    // `{:e}` skriver tallet med eksponent (f.eks. 1.5e-4), som GLSL forstår
    [
        ("@R@", p.radius), ("@D@", d), ("@D2@", d * d), ("@REACH2@", reach * reach), ("@CELL@", d * CELL_FACTOR),
        ("@COH@", p.cohesion), ("@DT@", DT), ("@MUS@", p.friction_static), ("@MUK@", p.friction_kinetic),
        ("@WALLMU@", p.wall_friction), ("@RELAX@", RELAX), ("@SLEEP@", SLEEP_SPEED), ("@DAMP@", DAMPING),
        ("@CDAMP@", p.contact_damping), ("@CMAX@", CONTACT_MAX_SPEED),
    ]
    .iter()
    .fold(SHADER.to_string(), |s, (name, v)| s.replace(name, &format!("{v:e}")))
}

/// Et "tilfældigt" tal 0..1 ud fra et heltal (så startopstillingen er den samme hver gang).
fn hash01(k: usize) -> f32 {
    let mut x = (k as u32).wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65536.0
}

/// Startpositionerne: en terning af korn midt i beholderen, der falder ned og danner en bunke.
/// Kornene ligger i et gitter med lidt luft imellem (de rører ikke i starten).
fn initial_block(size: Vec3, radius: f32) -> Vec<Vec3> {
    let d = 2.0 * radius;
    let spacing = d * 1.12;
    let side = BLOCK_SIDE.min(size.x - 0.1).min(size.z - 0.1).min(size.y - 0.3);
    // terningens nederste hjørne: midt i beholderen i bredden og dybden, lidt over bunden (så
    // kornene ikke når at falde hurtigere end et korn er bredt pr. delskridt)
    let corner = Vec3::new((size.x - side) * 0.5, 0.1, (size.z - side) * 0.5);
    let n = (side / spacing) as usize;
    let mut pos = Vec::with_capacity(n * n * n);
    // lille "tilfældig" rystelse, så kornene ikke ligger i perfekte rækker
    let jitter = |k: usize| (hash01(k) - 0.5) * 0.3 * (spacing - d);
    for k in 0..n {
        for j in 0..n {
            for i in 0..n {
                let id = (k * n + j) * n + i;
                pos.push(Vec3::new(
                    corner.x + (i as f32 + 0.5) * spacing + jitter(id * 3),
                    corner.y + (j as f32 + 0.5) * spacing + jitter(id * 3 + 1),
                    corner.z + (k as f32 + 0.5) * spacing + jitter(id * 3 + 2),
                ));
            }
        }
    }
    pos
}

// ------------------------------------------------------------------- materialet --
/// Granulært materiale på grafikkortet (én beholder).
pub struct GpuGranular {
    gl: Gl,
    c: Gl43,
    program: u32,
    /// Lagerbuffere, i samme rækkefølge som `binding` i shaderen (0..=11; 10 bruges ikke her).
    buffers: [u32; 12],
    count: usize,
    cells: usize,
    dims: (i32, i32, i32),
    size: Vec3,
    origin: Vec3,
    radius: f32,
}

impl GpuGranular {
    /// Opretter shaderen og bufferne. `size` er beholderens størrelse, `origin` dens placering i
    /// verden, og `params` materialets egenskaber.
    pub fn new(gl: Gl, c: Gl43, size: Vec3, origin: Vec3, params: &GranularParams) -> Result<GpuGranular, String> {
        let program = compile_compute(&gl, &source(params))?;
        let initial = initial_block(size, params.radius);
        let count = initial.len();
        // gitterceller er `CELL_FACTOR` gange et korns diameter store
        let cell = 2.0 * params.radius * CELL_FACTOR;
        let dims = ((size.x / cell).ceil() as i32 + 1, (size.y / cell).ceil() as i32 + 1, (size.z / cell).ceil() as i32 + 1);
        let cells = (dims.0 * dims.1 * dims.2) as usize;
        let mut s = GpuGranular { gl, c, program, buffers: [0; 12], count, cells, dims, size, origin, radius: params.radius };

        let v4 = count * 16;
        let sizes = [v4, v4, v4, v4, v4, v4, (cells + 1) * 4, count * 4, count * 4, v4.max(cells.div_ceil(4096) * 16), 16, count * 24];
        unsafe {
            (gl.glGenBuffers)(12, s.buffers.as_mut_ptr());
            for (&buf, &bytes) in s.buffers.iter().zip(&sizes) {
                (gl.glBindBuffer)(SHADER_STORAGE_BUFFER, buf);
                (gl.glBufferData)(SHADER_STORAGE_BUFFER, bytes as isize, std::ptr::null(), DYNAMIC_DRAW);
            }
        }
        s.upload(&initial);
        Ok(s)
    }

    /// Lægger startpositionerne på grafikkortet og nulstiller hastighederne.
    fn upload(&self, initial: &[Vec3]) {
        let gl = &self.gl;
        let mut pos = Vec::with_capacity(self.count * 4);
        for p in initial {
            pos.extend_from_slice(&[p.x, p.y, p.z, 0.0]);
        }
        // En perfekt gitteropstilling af kugler er kunstigt stabil: hvert korn hviler lige oven på det
        // næste, så terningen ville blive stående. Derfor får hvert korn en lille tilfældig
        // starthastighed (som om materialet var hældt ud), og så falder opstillingen sammen til en
        // bunke, som en virkelig terning af løst materiale ville.
        let mut vel = Vec::with_capacity(self.count * 4);
        for i in 0..self.count {
            vel.extend_from_slice(&[(hash01(i * 7 + 1) - 0.5) * 1.2, (hash01(i * 7 + 2) - 0.5) * 0.3, (hash01(i * 7 + 3) - 0.5) * 1.2, 0.0]);
        }
        unsafe {
            (gl.glBindBuffer)(SHADER_STORAGE_BUFFER, self.buffers[0]);
            (gl.glBufferSubData)(SHADER_STORAGE_BUFFER, 0, (pos.len() * 4) as isize, pos.as_ptr() as *const c_void);
            (gl.glBindBuffer)(SHADER_STORAGE_BUFFER, self.buffers[1]);
            (gl.glBufferSubData)(SHADER_STORAGE_BUFFER, 0, (vel.len() * 4) as isize, vel.as_ptr() as *const c_void);
        }
    }

    /// Start forfra: en ny terning af korn.
    pub fn restart(&self) {
        self.upload(&initial_block(self.size, self.radius));
    }

    pub fn len(&self) -> usize {
        self.count
    }

    /// Et korns radius i meter.
    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// Bufferen med data til tegning (6 tal pr. korn: x, y, z, fart, skum, støtte).
    pub fn render_buffer(&self) -> u32 {
        self.buffers[11]
    }

    /// Flytter materialet ét billede frem (1/60 sekund), alt på grafikkortet.
    pub fn step(&self) {
        let gl = &self.gl;
        let groups_n = self.count.div_ceil(GROUP) as u32;
        let groups_cells = (self.cells + 1).div_ceil(GROUP) as u32;
        let groups_blocks = self.cells.div_ceil(4096) as u32;
        unsafe {
            // bufferne deles med de andre compute shadere (samme `binding`-numre), så dette
            // materiales egne buffere skal bindes igen, hver gang vi kører
            for (binding, &buf) in self.buffers.iter().enumerate() {
                (self.c.glBindBufferBase)(SHADER_STORAGE_BUFFER, binding as u32, buf);
            }
            (gl.glUseProgram)(self.program);
            let u = |name: &[u8]| (gl.glGetUniformLocation)(self.program, name.as_ptr());
            (gl.glUniform1i)(u(b"n\0"), self.count as i32);
            (gl.glUniform1i)(u(b"cells\0"), self.cells as i32);
            (gl.glUniform1i)(u(b"dim_x\0"), self.dims.0);
            (gl.glUniform1i)(u(b"dim_y\0"), self.dims.1);
            (gl.glUniform1i)(u(b"dim_z\0"), self.dims.2);
            (gl.glUniform3f)(u(b"box\0"), self.size.x, self.size.y, self.size.z);
            (gl.glUniform3f)(u(b"origin\0"), self.origin.x, self.origin.y, self.origin.z);
            let stage = u(b"stage\0");
            let run = |s: i32, groups: u32| {
                (gl.glUniform1i)(stage, s);
                (self.c.glDispatchCompute)(groups, 1, 1);
                (self.c.glMemoryBarrier)(SHADER_STORAGE_BARRIER_BIT);
            };
            for _ in 0..SUBSTEPS {
                run(0, groups_cells); // ryd tabellen
                run(1, groups_n); // gæt og tæl
                run(2, groups_blocks); // celleblokkenes summer
                run(8, 1); // blokkenes startpladser
                run(9, groups_blocks); // startplads for hver celle
                run(3, groups_n); // sortér
                for _ in 0..ITERATIONS {
                    run(4, groups_n); // kontakter, klæbrighed og friktion
                    run(5, groups_n); // flyt
                }
                run(6, groups_n); // hastighed og søvn
            }
            run(7, groups_n); // pak til tegning
            (self.c.glMemoryBarrier)(SHADER_STORAGE_BARRIER_BIT | VERTEX_ATTRIB_ARRAY_BARRIER_BIT);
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
