//! VERDENENS JORD PÅ GRAFIKKORTET: simulationen bag den verden man går rundt i. Jorden består af
//! sten, jord, sand, grus og ler, og man kan grave i den og bygge med den. Verdenen er en ø på
//! 160 x 160 meter med strand, bakker, søer og floder (vandet tegnes af `world/render.rs`).
//!
//! Der er to slags jord, og det er det, der gør små korn og en stor verden mulige:
//!
//! * **Underlaget** er et fint højdekort (en søjle for hver 2,5 cm af verdenen: 6400 x 6400 søjler).
//!   Det tegnes som en glat overflade med finkornet struktur, så det ser ud som rigtig jord. Højden
//!   gemmes som et helt tal (mikrometer), så regnskabet går præcist op: intet bliver til noget
//!   eller forsvinder, når der graves og bygges. Verdenen laves af grafikkortet ved start
//!   (støj-funktioner i `TERRAIN`), og lagene under overfladen (jord, sand, sten ...) regnes ud af de
//!   samme funktioner, når man graver, så de ikke skal gemmes.
//! * **Løse korn** er rigtige partikler på 2-5 mm i forskellige størelser (mange små, få store),
//!   der simuleres: de falder, ruller, glider og ligger i dynger (kontakt, friktion og klæbrighed,
//!   som i `sim/granular_gpu.rs`). Når man graver, bliver en del af jorden i hullet til løse korn,
//!   der kastes op og lander rundt om hullet. Når man bygger, vokser underlaget, mens et skred af
//!   løse korn falder ned. Korn der er kommet til ro, "smelter" ind i underlaget igen (højden i
//!   søjlen vokser), og underlaget skrider selv sammen, hvis det bliver for stejlt (ellers kunne
//!   man bygge lodrette tårne af sand). Kun det der er rørt (graveet eller bygget) skrider sammen;
//!   den naturlige jord får lov at stå, som den er.
//!
//! Alle løse korn ligger i én stor pulje. Ledige korn står parkeret langt væk (x > 500) og tæller
//! ikke med i søgningen; nye korn tages fra enden af puljen. Selve søgningen efter naboer bruger et
//! gitter omkring det sted, man arbejder (`focus`), så den ikke skal dække hele verdenen.

use std::ffi::c_void;

use crate::engine::base::gl::*;
use crate::engine::base::math::Vec3;

// ------------------------------------------------------------------ indstillinger --
/// Radius (meter) for de mindste og de største løse korn. Hvert korn får sin egen størrelse imellem,
/// med mange små og få store (som i virkeligheden).
pub const RADIUS_MIN: f32 = 0.0007;
pub const RADIUS_MAX: f32 = 0.0024;
const D: f32 = 2.0 * RADIUS_MAX;
/// Verdenens udstrækning i x og z (meter), og havets højde (meter). Jorden ligger mellem 2 og 25 m.
pub const TERRAIN_SIZE: f32 = 160.0;
pub const SEA: f32 = 8.0;
/// Underlagets søjler (meter) og antal.
pub const FINE_CELL: f32 = 0.025;
pub const FX: usize = (TERRAIN_SIZE / FINE_CELL + 0.5) as usize;
pub const FZ: usize = FX;
pub const FINE_COUNT: usize = FX * FZ;
/// Højdekort til spilleren: et udsnit på LOCAL x LOCAL celler af HEIGHT_CELL (gennemsnit af 2 x 2
/// søjler) omkring spilleren, som hentes tilbage hvert billede.
pub const HEIGHT_CELL: f32 = 2.0 * FINE_CELL;
pub const LOCAL: usize = 160;
/// Antal materialer der kan graves og hældes (sten, jord, sand, grus, ler). Overfladen kan også
/// være græs (nummer 5), som kun er et udseende på jord og forsvinder, når man graver.
pub const MATERIAL_COUNT: usize = 5;
/// Statisk og kinetisk friktion og klæbrighed pr. materiale.
const FRICTION_STATIC: [f32; MATERIAL_COUNT] = [1.4, 1.2, 1.0, 1.1, 1.3];
const FRICTION_KINETIC: [f32; MATERIAL_COUNT] = [1.2, 1.0, 0.9, 1.0, 1.1];
const COHESION: [f32; MATERIAL_COUNT] = [0.35, 0.12, 0.0, 0.0, 0.30];
/// Lagene under overfladen: øverste lag er så tykt (meter), næste lag så tykt, og under det er der sten.
const TOP_DEPTH: f32 = 0.25;
const MID_DEPTH: f32 = 0.90;

/// Antal løse korn i puljen (de fleste er ledige og koster næsten ingenting).
const POOL: usize = 400_000;
/// Delskridt pr. billede og kontakt-iterationer pr. delskridt.
const SUBSTEPS: usize = 8;
const ITERATIONS: usize = 3;
const DT: f32 = 1.0 / 60.0 / SUBSTEPS as f32;
const RELAX: f32 = 0.7;
/// Et korn i kontakt sover kun, hvis det bevæger sig mindre end tyngdekraften ville flytte det
/// frit (ellers hænger korn fast i luften).
const SLEEP_SPEED: f32 = 0.4 * 9.81 * DT;
const DAMPING: f32 = 0.9995;
const CONTACT_DAMPING: f32 = 0.95;
const CONTACT_MAX_SPEED: f32 = 1.0;
const MAX_SPEED: f32 = 2.0;
const WALL_FRICTION: f32 = 1.0;
const COHESION_RANGE: f32 = 0.15;
const CELL_FACTOR: f32 = 1.0 + COHESION_RANGE;
/// Gitteret til nabosøgning: så stort et område (meter) omkring arbejdsstedet.
const WINDOW: Vec3 = Vec3::new(0.7, 0.4, 0.7);
/// Et korn der ligger næsten stille (under denne fart, i meter/sekund) så længe (sekunder) tæt på
/// underlaget, smelter ind i det. Jord fylder 1/PACKING af kornenes rumfang (luft imellem).
const ABSORB_SPEED: f32 = 0.3;
const ABSORB_TIME: f32 = 0.30;
const PACKING: f32 = 0.6;
/// Hvor stejlt det rørte underlag må blive: højdeforskel mellem to søjler (meter), ca. 33 graders hældning.
const MAX_SLOPE: f32 = 0.65 * FINE_CELL;
/// Antal skridt hvor underlaget skrider sammen pr. billede, og størrelsen af det område (celler pr. side)
/// der skrider sammen omkring arbejdsstedet.
const SLIDE_STEPS: usize = 3;
const SLIDE_WINDOW: usize = 192;
/// Hvor hårdt kornene kastes op og ud af hullet (meter/sekund).
const THROW_OUT: f32 = 1.0;
const THROW_UP: f32 = 1.2;
/// Hvor stor en del af den gravede jord, der bliver til løse korn (resten ender direkte på
/// skovlen). Det holder antallet af korn nede.
const DEBRIS_FRACTION: f32 = 0.1;
/// Placér: underlaget vokser som en kuppel (radius i meter), og løse korn falder ned over den
/// (inden for en cylinder med radius `PLACE_RADIUS`).
pub const RAISE_RADIUS: f32 = 0.11;
/// Højst så mange løse korn pr. gang (det er et loft; det rigtige antal bestemmer `Pour`).
pub const PLACE_MAX: u32 = 4096;
const PLACE_RADIUS: f32 = 0.05;
/// Grav og placér arbejder på et udsnit af søjler (celler pr. side) omkring sigtet.
const PATCH: usize = 32;
/// Pladsen først i den fælles buffer er tællere (se `Flow`); det lokale højdekort ligger efter dem.
const COUNTERS: usize = 16;
/// Så mange rækker af søjler laver grafikkortet ad gangen ved start (så ingen enkelt opgave tager for lang tid).
const INIT_ROWS: usize = 250;

const GROUP: usize = 256;

// ----------------------------------------------------------------------- shaderen --
/// Støj og landskab: hvordan verdenen ser ud ved start. Højden og lagene er funktioner af (x, z),
/// så lagene under overfladen kan regnes ud igen, når man graver.
const TERRAIN: &str = "
// støj med hele tal som hjørner, glat imellem
float vh(ivec2 i) {
    uint x = uint(i.x) * 374761393u + uint(i.y) * 668265263u;
    x = (x ^ (x >> 13)) * 1274126177u;
    x ^= x >> 16;
    return float(x) * (1.0 / 4294967296.0);
}
float vnoise(vec2 p) {
    ivec2 i = ivec2(floor(p));
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(vh(i), vh(i + ivec2(1, 0)), f.x), mix(vh(i + ivec2(0, 1)), vh(i + ivec2(1, 1)), f.x), f.y);
}
// flere lag støj oven på hinanden (store og små træk)
float fbm(vec2 p) {
    float a = 0.5, s = 0.0;
    for (int k = 0; k < 6; k++) {
        s += a * vnoise(p);
        p = mat2(1.6, 1.2, -1.2, 1.6) * p + 17.1;
        a *= 0.5;
    }
    return s / 0.984;
}

// Et rigtigt kort (fra `tools/prepare_island.py`): højder i meter på et net af MAPN x MAPN punkter over hele verdenen, med glat
// imellem. Uden for kortet er det dybt hav.
float map_height(vec2 xz) {
    vec2 f = clamp(xz / SIZE, 0.0, 1.0) * float(MAPN - 1);
    ivec2 i0 = min(ivec2(floor(f)), ivec2(MAPN - 2));
    vec2 t = f - vec2(i0);
    float a = mix(map_h[i0.y * MAPN + i0.x], map_h[i0.y * MAPN + i0.x + 1], t.x);
    float b = mix(map_h[(i0.y + 1) * MAPN + i0.x], map_h[(i0.y + 1) * MAPN + i0.x + 1], t.x);
    return mix(a, b, t.y);
}

// Højden af den oprindelige overflade i (x, z): en ø med strand, bakker, og flod og søer på
// lavlandet. Havet står i SEA.
float procedural_height(vec2 xz) {
    vec2 q = (xz - 0.5 * SIZE) / (0.5 * SIZE);
    vec2 wob = vec2(fbm(xz * 0.015 + 1.3), fbm(xz * 0.015 + 7.9)) - 0.5;
    float land = smoothstep(0.98, 0.50, length(q + wob * 0.45));    // 1 midt på øen, 0 ved kysten
    float hills = fbm(xz * 0.018);
    float detail = fbm(xz * 0.12) - 0.5;
    float e = (land - 0.32) * 7.0;                                    // jævn stigning op fra havet
    e += land * (hills - 0.35) * 22.0 * smoothstep(0.35, 0.8, land);  // bakker inde i landet
    e += land * detail * 1.2;
    float h = SEA + e;
    // lavlandet: slyngede floder og søer graves ned under havets højde
    float low = smoothstep(SEA + 4.0, SEA + 1.5, h);
    float warp = fbm(xz * 0.02 + 5.0);
    float rv = abs(fbm(xz * 0.03 + 40.0 + warp * 3.0) - 0.5);
    float river = 1.0 - smoothstep(0.0, 0.025, rv);
    float lake = smoothstep(0.62, 0.70, fbm(xz * 0.045 + 90.0));
    float carve = max(river * 0.8, lake) * low * smoothstep(8.0, 18.0, length(xz - 0.5 * SIZE));
    return mix(h, SEA - 0.9 - 1.6 * lake, carve);
}

float base_height(vec2 xz) {
    if (HAS_MAP) {
        float h = map_height(xz);
        // lidt fint relief oven på kortet (kortets punkter ligger langt fra hinanden i forhold til jordens korn)
        return h + (h > SEA + 0.3 ? (fbm(xz * 0.35) - 0.5) * 0.12 + (fbm(xz * 1.9) - 0.5) * 0.02 : 0.0);
    }
    return procedural_height(xz);
}

// Lagene under overfladen i (x, z), når overfladen ligger i højden h: (øverste lag, næste lag).
// Materialer: 0 sten, 1 jord, 2 sand, 3 grus, 4 ler.
ivec2 layer_mats(vec2 xz, float h) {
    float a = h - SEA;
    float n = fbm(xz * 0.09 + 300.0);
    float m2 = fbm(xz * 0.05 + 700.0);
    int top = 1;
    if (a < -1.4) top = 4;                                     // bund af søer og hav: ler
    else if (a < 0.7) top = 2;                                 // strand: sand
    else if (a < 1.5 + 1.2 * n) top = n > 0.55 ? 3 : 2;       // kysten: grus og sand
    else if (a > 17.5 + 4.0 * (n - 0.5)) top = 0;             // de højeste bjergtoppe: sten
    else if (m2 > 0.68 && a < 6.0) top = 4;                   // pletter af ler i lavlandet
    int mid = (top == 2) ? 2 : (top == 0 ? 0 : (m2 > 0.55 ? 4 : 1));
    return ivec2(top, mid);
}
";

const SHADER: &str = "#version 430
layout(local_size_x = 256) in;

layout(std430, binding = 0)  buffer PosA      { vec4 pos_a[]; };      // position, materiale + 8 * nuance (w)
layout(std430, binding = 1)  buffer VelA      { vec4 vel_a[]; };      // fart, tid i ro (w)
layout(std430, binding = 2)  buffer PredA     { vec4 pred_a[]; };     // gættet position, ledig (w)
layout(std430, binding = 3)  buffer PosB      { vec4 pos_b[]; };
layout(std430, binding = 4)  buffer VelB      { vec4 vel_b[]; };
layout(std430, binding = 5)  buffer PredB     { vec4 pred_b[]; };
layout(std430, binding = 6)  buffer Cells     { uint cell_start[]; };
layout(std430, binding = 7)  buffer CellId    { uint cell_id[]; };
layout(std430, binding = 8)  buffer CellLocal { uint cell_local[]; };
layout(std430, binding = 9)  buffer Delta     { vec4 delta[]; };      // korrektion, antal kontakter
// fælles tællere og det lokale højdekort: [0] nye korn, [2] hævet rumfang, [3] rumfang af nye korn
// ved placering, [4..9) gravet rumfang pr. materiale, [9..14) rumfang af korn der er kastet op
// ved grav, [16 ...] højderne. Rumfang er i mm3.
layout(std430, binding = 10) buffer Shared    { uint shared_data[]; };
layout(std430, binding = 11) buffer Render    { float render_data[]; };
// underlaget: højden i mikrometer for hver søjle [0, NF), og for hver søjle materialet øverst
// (bit 0-7, 5 = græs) og om den er rørt (bit 8) [NF, 2 NF)
layout(std430, binding = 12) buffer Terr      { uint tu[]; };
// midlertidige højder til sammenskridning
layout(std430, binding = 13) buffer Slide     { uint slide[]; };
layout(std430, binding = 14) buffer MapBuf    { float map_h[]; };       // et rigtigt kort, hvis der er et (ellers 16 nuller)
const bool HAS_MAP = @HASMAP@;
const int MAPN = @MAPN@;

uniform int stage;
uniform int n;
uniform int cells;
uniform int dim_x, dim_y, dim_z;
uniform vec3 box;
uniform vec3 org;                // gitterets hjørne
uniform vec4 dig;                // grav: midte og radius
uniform vec4 spawn;              // placér: midte og materiale (w)
uniform vec3 src_pos;            // placér: hvor kornene løber af skovlen (midt på eggen)
uniform vec3 src_vel;            // placér: deres starthastighed
uniform vec4 src_right;          // placér: retningen på tværs af skovlen (xyz) og halv bredde (w)
uniform float raise_h;           // placér: hvor højt kuplen hæves (meter)
uniform float raise_r;           // placér: kuplens radius (meter)
uniform vec4 rut_a;              // hjulspor: sted (x, z) og retning (x, z)
uniform vec4 rut_b;              // hjulspor: halv bredde, halv længde, trykforhold, 1 = rundt aftryk
uniform int place_n;             // placér: antal løse korn
uniform int seed_i;              // skifter hvert billede (til tilfældighed)
uniform int patch_x, patch_z;    // grav og placér: første søjle i udsnittet
uniform int local_x, local_z;    // det lokale højdekort: første søjle
uniform int slide_x, slide_z;    // sammenskridning: første søjle i området
uniform int init_row;            // start: første række der laves
#define seed uint(seed_i)
#define dims ivec3(dim_x, dim_y, dim_z)

const float RMIN = @RMIN@;
const float RMAX = @RMAX@;
const float COHR = @COHR@;
const float CELL = @CELL@;
const float DT = @DT@;
const float RELAX = @RELAX@;
const float SLEEP = @SLEEP@;
const float DAMP = @DAMP@;
const float CDAMP = @CDAMP@;
const float CMAX = @CMAX@;
const float VMAX = @VMAX@;
const float WALLMU = @WALLMU@;
const float FINE = @FINE@;
const float ABS_SPEED = @ABSV@;
const float ABS_TIME = @ABST@;
const float MAX_SLOPE = @SLOPE@;
const float THROW_OUT = @TOUT@;
const float THROW_UP = @TUP@;
const float DEBRIS = @DEBRIS@;
const float RAISE_R = @RAISER@;
// hvor dybt et aftryk synker ved trykket 80 kPa (meter) i hvert underlag: sten, jord, sand, grus, ler, græs
const float SOFT[6] = float[6](0.0, 0.040, 0.055, 0.010, 0.060, 0.028);
const float PLACE_R = @PLACER@;
const float TOP_D = @TOPD@;
const float MID_D = @MIDD@;
const float SEA = @SEA@;
const float SIZE = @SIZE@;
const float UM_PER_MM3 = @UMMM@;    // hvor mange mikrometer et mm3 jord hæver en søjle
const int FX = @FX@;
const int FZ = @FZ@;
const int NF = @NF@;
const int LOC = @LOC@;
const int PATCH = @PATCH@;
const int SLIDE_W = @SLIDEW@;
const vec3 GRAVITY = vec3(0.0, -9.81, 0.0);
const float MU_S[5] = float[5](@MUS@);
const float MU_K[5] = float[5](@MUK@);
const float COH_M[5] = float[5](@COH@);

@TERRAIN@

ivec3 cell_coords(vec3 p) { return clamp(ivec3(max((p - org) / CELL, vec3(0.0))), ivec3(0), dims - ivec3(1)); }
int cell_index(ivec3 c) { return (c.z * dims.y + c.y) * dims.x + c.x; }
int mat_of(vec4 p) { return int(p.w + 0.5) & 7; }
// kornets radius ud fra dets nuance (0..1023): mange små og få store
float radius_of(float nuance01) { return RMIN + (RMAX - RMIN) * nuance01 * nuance01; }
float rad(vec4 p) { return radius_of(float(int(p.w + 0.5) >> 3) * (1.0 / 1023.0)); }

float hash(uint x) {
    x ^= x >> 16; x *= 0x7feb352du; x ^= x >> 15; x *= 0x846ca68bu; x ^= x >> 16;
    return float(x) * (1.0 / 4294967296.0);
}

// ---- underlaget ----
float hf(int idx) { return float(tu[idx]) * 1e-6; }
ivec2 clampc(ivec2 c) { return clamp(c, ivec2(0), ivec2(FX - 1, FZ - 1)); }
float th(ivec2 c) {
    c = clampc(c);
    return hf(c.y * FX + c.x);
}
// jævn højde i (x, z)
float terr(vec2 xz) {
    vec2 f = xz / FINE - 0.5;
    ivec2 i0 = ivec2(floor(f));
    vec2 t = f - vec2(i0);
    float a = mix(th(i0), th(i0 + ivec2(1, 0)), t.x);
    float b = mix(th(i0 + ivec2(0, 1)), th(i0 + ivec2(1, 1)), t.x);
    return mix(a, b, t.y);
}
int fine_index(vec2 xz) {
    ivec2 c = clampc(ivec2(xz / FINE));
    return c.y * FX + c.x;
}
// materialet i en søjle, `depth` meter under den oprindelige overflade
int layer_mat(ivec2 lm, float depth) {
    return depth < TOP_D ? lm.x : (depth < MID_D ? lm.y : 0);
}

// Holder et korn oven på underlaget og inden for kassen, og bremser det mod væggen.
// `x` er kornets position i starten af delskridtet.
vec3 wall(vec3 p, vec3 x, float R) {
    vec3 lo = vec3(R, terr(p.xz) + R, R), hi = box - vec3(R);
    vec3 q = clamp(p, lo, hi);
    vec3 pen = abs(p - q);
    float pm = max(pen.x, max(pen.y, pen.z));
    if (pm <= 0.0) return q;
    vec3 disp = q - x;
    vec3 tangent = disp;
    if (pen.x > 0.0) tangent.x = 0.0;
    if (pen.y > 0.0) tangent.y = 0.0;
    if (pen.z > 0.0) tangent.z = 0.0;
    float tl = length(tangent);
    if (tl > 1e-9) {
        float keep = max(0.0, 1.0 - WALLMU * pm / tl);
        q = x + (disp - tangent) + tangent * keep;
    }
    return q;
}

// Lægger rumfang (mm3) til tælleren for gravet jord af et materiale.
void count_removed(int material, float mm3) {
    if (mm3 > 0.0) atomicAdd(shared_data[4 + min(material, 4)], uint(mm3 + 0.5));
}

// Hvor mange ledige pladser der er i enden af puljen (gælder ved billedets start).
uint free_cap() { return uint(n) - cell_start[cells]; }

shared uint chunk_sum[256];

void main() {
    uint i = gl_GlobalInvocationID.x;

    // ---- trin 0: ryd tælletabellen (og tælleren for ledige korn bagest) ----
    if (stage == 0) {
        if (i <= uint(cells) + 1u) cell_start[i] = 0u;
        return;
    }

    // ---- trin 2, 8, 9: prefix-sum i tre trin (se granular_gpu.rs) ----
    if (stage == 2 || stage == 9) {
        uint g = gl_WorkGroupID.x;
        uint t = gl_LocalInvocationID.x;
        uint base = g * 4096u + t * 16u;
        uint sum = 0u;
        for (uint k = 0u; k < 16u; k++) {
            uint c = base + k;
            if (c < uint(cells)) sum += cell_start[c];
        }
        chunk_sum[t] = sum;
        barrier();
        if (t == 0u) {
            if (stage == 2) {
                uint acc = 0u;
                for (int k = 0; k < 256; k++) acc += chunk_sum[k];
                delta[g].x = float(acc);
            } else {
                uint acc = 0u;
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
            cell_start[cells] = uint(run);   // antal levende korn: de ledige sorteres bagest
        }
        return;
    }

    // ---- trin 20 og 21: verdenen laves (20: højder, 21: materialet øverst), en række ad gangen ----
    if (stage == 20 || stage == 21) {
        int idx = init_row * FX + int(i);
        if (idx >= NF || int(i) >= @INITROWS@ * FX) return;
        ivec2 c = ivec2(idx % FX, idx / FX);
        vec2 xz = (vec2(c) + 0.5) * FINE;
        if (stage == 20) {
            tu[idx] = uint(base_height(xz) * 1e6 + 0.5);
        } else {
            float h = hf(idx);
            // hældning ud fra naboerne (stejle skråninger er sten, store sten stikker op af bakkerne)
            float slope = length(vec2(th(c + ivec2(1, 0)) - th(c - ivec2(1, 0)), th(c + ivec2(0, 1)) - th(c - ivec2(0, 1)))) / (2.0 * FINE);
            float a = h - SEA;
            int top = layer_mats(xz, h).x;
            if (a > 0.5 && slope > 0.75) top = 0;
            else if (a > 1.0 && slope > 0.35 && fbm(xz * 0.2 + 11.0) > 0.58) top = 0;
            else if (top == 1 && slope < 0.55 && a > 0.7 && a < 16.0 && fbm(xz * 0.03 + 55.0) > 0.30) top = 5;   // græs
            tu[NF + idx] = uint(top);
        }
        return;
    }

    // ---- trin 10: grav. Hver søjle i kuglen sænkes ned til kuglens bund. En del af jorden der
    // forsvinder bliver til løse korn (i alle størrelser), som kastes op og ud af hullet. ----
    if (stage == 10) {
        if (i >= uint(PATCH * PATCH)) return;
        ivec2 c = ivec2(patch_x + int(i) % PATCH, patch_z + int(i) / PATCH);
        if (c.x < 0 || c.y < 0 || c.x >= FX || c.y >= FZ) return;
        int idx = c.y * FX + c.x;
        vec2 xz = (vec2(c) + 0.5) * FINE;
        vec2 dv = xz - dig.xz;
        float d2 = dot(dv, dv);
        float r = dig.w;
        if (d2 >= (r + 0.08) * (r + 0.08)) return;
        tu[NF + idx] |= 256u;                 // rørt: må skride sammen
        if (d2 >= r * r) return;
        float ys = dig.y - sqrt(r * r - d2);
        uint old_um = tu[idx];
        uint new_um = uint(max(ys, 0.0) * 1e6 + 0.5);
        if (new_um >= old_um) return;
        float h = float(old_um) * 1e-6;
        float nh = float(new_um) * 1e-6;
        float removed = h - nh;
        float orig = base_height(xz);
        ivec2 lm = layer_mats(xz, orig);
        uint cov = tu[NF + idx];
        int cover = int(cov & 255u);
        if (cover == 5) cover = 1;            // græs er jord (græsset forsvinder, når der graves)
        // rumfanget der graves væk, delt på materialer: først det der er lagt oven på, så øverste lag,
        // så næste lag, så sten (laggrænserne er som i `layer_mat`)
        {
            float cellv = FINE * FINE * 1e9;
            float b0 = orig, b1 = orig - TOP_D, b2 = orig - MID_D;
            count_removed(cover, max(h - max(nh, b0), 0.0) * cellv);
            count_removed(lm.x, max(min(h, b0) - max(nh, b1), 0.0) * cellv);
            count_removed(lm.y, max(min(h, b1) - max(nh, b2), 0.0) * cellv);
            count_removed(0, max(min(h, b2) - nh, 0.0) * cellv);
        }
        // søjlen er sænket; hvis den nu er under den oprindelige overflade, viser den lagene dér
        tu[idx] = new_um;
        int top = nh <= orig ? layer_mat(lm, orig - nh) : cover;
        tu[NF + idx] = (cov & 0xFFFFFF00u) | uint(top) | 256u;
        vec2 dir = d2 > 1e-8 ? normalize(dv) : vec2(1.0, 0.0);
        float budget = removed * FINE * FINE * DEBRIS * 1e9;   // rumfang (mm3) der skal laves om til korn
        for (uint j = 0u; j < 300u; j++) {
            uint hs = uint(idx) * 131u + j * 977u + seed;
            float nuance = floor(hash(hs + 3u) * 1023.0);
            float rm = radius_of(nuance * (1.0 / 1023.0)) * 1000.0;
            float bulk = 4.18879 * rm * rm * rm / @PACKING@;
            if (budget < bulk * hash(hs + 7u)) break;
            budget -= bulk;
            uint slot = atomicAdd(shared_data[0], 1u);
            if (slot >= free_cap()) break;
            uint pi = uint(n) - 1u - slot;
            float gy = nh + hash(hs + 6u) * removed;
            int m = gy > orig ? cover : layer_mat(lm, orig - gy);
            atomicAdd(shared_data[9 + m], uint(bulk + 0.5));   // dette rumfang kommer tilbage, når kornet smelter ind
            vec2 jit = vec2(hash(hs), hash(hs + 1u)) - 0.5;
            pos_a[pi] = vec4(xz.x + jit.x * FINE, gy, xz.y + jit.y * FINE, float(m) + 8.0 * nuance);
            float out_v = THROW_OUT * (0.3 + 0.7 * hash(hs + 4u));
            float up_v = THROW_UP * (0.25 + 0.75 * hash(hs + 5u));
            vel_a[pi] = vec4(dir.x * out_v, up_v, dir.y * out_v, 0.0);
        }
        return;
    }

    // ---- trin 11: placér. Løse korn løber af skovlens egg og falder ned mod stedet. ----
    if (stage == 11) {
        if (i >= uint(place_n)) return;
        uint slot = atomicAdd(shared_data[0], 1u);
        if (slot >= free_cap()) return;
        uint pi = uint(n) - 1u - slot;
        uint hs = uint(i) * 977u + seed * 3u;
        float nuance = floor(hash(hs + 2u) * 1023.0);
        float rm = radius_of(nuance * (1.0 / 1023.0)) * 1000.0;
        atomicAdd(shared_data[3], uint(4.18879 * rm * rm * rm / @PACKING@ + 0.5));
        float t = hash(hs + 1u) * 2.0 - 1.0;
        vec3 p = src_pos + src_right.xyz * (t * src_right.w) + src_vel * (hash(hs + 6u) * 0.03) + vec3(0.0, 0.005 + hash(hs + 3u) * 0.02, 0.0);
        pos_a[pi] = vec4(p, spawn.w + 8.0 * nuance);
        vel_a[pi] = vec4(src_vel + (vec3(hash(hs + 4u), hash(hs + 5u), hash(hs + 7u)) - 0.5) * vec3(0.25, 0.15, 0.25), 0.0);
        return;
    }

    // ---- trin 22: hjulspor. Et stempel presser underlaget ned under et hjul eller en fod: dybden afhænger af
    // trykket og af underlaget (sand og ler er bløde, grus er hårdt, sten giver ikke efter). Det der presses
    // væk bliver mest til sammenpresset jord; en lille kant skubbes op ved siden af. Stemplet sænker kun søjler,
    // der er højere end sporets bund, så mange stempler oven i hinanden giver ét spor (og ikke et dybere og dybere). ----
    if (stage == 22) {
        if (i >= uint(PATCH * PATCH)) return;
        ivec2 c = ivec2(patch_x + int(i) % PATCH, patch_z + int(i) / PATCH);
        if (c.x < 1 || c.y < 1 || c.x >= FX - 1 || c.y >= FZ - 1) return;
        int idx = c.y * FX + c.x;
        vec2 xz = (vec2(c) + 0.5) * FINE;
        vec2 dv = xz - rut_a.xy;
        vec2 dir = rut_a.zw;
        vec2 side = vec2(-dir.y, dir.x);
        float w = rut_b.x;
        float pw;
        if (rut_b.w > 0.5) {
            pw = length(dv) / w;                                   // rundt aftryk (en fod)
        } else {
            if (abs(dot(dv, dir)) > rut_b.y) return;               // et kort stykke af sporet
            pw = abs(dot(dv, side)) / w;
        }
        if (pw >= 2.0) return;
        uint cov = tu[NF + idx];
        int mat = int(cov & 255u);
        float sink = min(rut_b.z * SOFT[min(mat, 5)], 0.08);
        if (sink < 0.0004) return;
        vec2 off = side * (w * 2.6);
        float ref_h = 0.5 * (terr(xz + off) + terr(xz - off));      // underlaget uden for sporet
        float h = float(tu[idx]) * 1e-6;
        if (pw < 1.0) {
            float prof = 0.5 + 0.5 * cos(3.14159265 * pw);
            float target = ref_h - sink * prof;
            if (h > target) tu[idx] = uint(max(target, 0.0) * 1e6 + 0.5);
            if (prof > 0.45 && mat == 5 && sink > 0.006) tu[NF + idx] = (cov & 0xFFFFFF00u) | 1u;   // græsset rives op
        } else {
            float target = ref_h + 0.3 * sink * sin(3.14159265 * (pw - 1.0));
            if (h < target) tu[idx] = uint(target * 1e6 + 0.5);
        }
        return;
    }

    // ---- trin 13: det lokale højdekort til spilleren (gennemsnit af 2 x 2 søjler) ----
    if (stage == 13) {
        if (i >= uint(LOC * LOC)) return;
        ivec2 f = ivec2(local_x + (int(i) % LOC) * 2, local_z + (int(i) / LOC) * 2);
        float s = th(f) + th(f + ivec2(1, 0)) + th(f + ivec2(0, 1)) + th(f + ivec2(1, 1));
        shared_data[16u + i] = floatBitsToUint(s * 0.25);
        return;
    }

    // ---- trin 14 og 15: det rørte underlag skrider sammen, hvor det er for stejlt (14: regn, 15: gem) ----
    // Højderne er hele tal, og hvert par af søjler giver og modtager lige meget, så ingenting går tabt.
    if (stage == 14 || stage == 15) {
        if (i >= uint(SLIDE_W * SLIDE_W)) return;
        ivec2 c = ivec2(slide_x + int(i) % SLIDE_W, slide_z + int(i) / SLIDE_W);
        if (c.x < 0 || c.y < 0 || c.x >= FX || c.y >= FZ) return;
        int idx = c.y * FX + c.x;
        if (stage == 15) { tu[idx] = slide[i]; return; }
        uint me = tu[idx];
        uint mine = tu[NF + idx] & 256u;
        int sum = 0;
        if (mine != 0u) {
            // de fire naboer ved siden af, og de fire på skrå (længere væk, så der må være lidt mere forskel);
            // uden dem ville skrænter få firkantet form
            ivec2 nb[8] = ivec2[8](ivec2(1, 0), ivec2(-1, 0), ivec2(0, 1), ivec2(0, -1), ivec2(1, 1), ivec2(-1, 1), ivec2(1, -1), ivec2(-1, -1));
            for (int k = 0; k < 8; k++) {
                ivec2 cn = c + nb[k];
                // kun naboer inden for området og som også er rørt, ellers ville det ikke gå op
                if (cn.x < slide_x || cn.y < slide_z || cn.x >= slide_x + SLIDE_W || cn.y >= slide_z + SLIDE_W || cn.x < 0 || cn.y < 0 || cn.x >= FX || cn.y >= FZ) continue;
                int ni = cn.y * FX + cn.x;
                if ((tu[NF + ni] & 256u) == 0u) continue;
                float d = float(int(tu[ni]) - int(me)) * 1e-6;
                float limit = k < 4 ? MAX_SLOPE : MAX_SLOPE * 1.4142;
                float flow = (k < 4 ? 0.15 : 0.08) * sign(d) * max(abs(d) - limit, 0.0);
                sum += int(round(flow * 1e6));
            }
        }
        slide[i] = uint(int(me) + sum);
        return;
    }

    // ---- trin 17: placér hæver underlaget som en kuppel og giver det det valgte materiale ----
    if (stage == 17) {
        if (i >= uint(PATCH * PATCH)) return;
        ivec2 c = ivec2(patch_x + int(i) % PATCH, patch_z + int(i) / PATCH);
        if (c.x < 0 || c.y < 0 || c.x >= FX || c.y >= FZ) return;
        int idx = c.y * FX + c.x;
        vec2 xz = (vec2(c) + 0.5) * FINE;
        vec2 dv = xz - spawn.xz;
        float w = 1.0 - dot(dv, dv) / (raise_r * raise_r);
        if (w <= -0.4) return;
        uint cov = tu[NF + idx] | 256u;
        if (w > 0.0) {
            uint add_um = uint(raise_h * w * 1e6 + 0.5);
            tu[idx] += add_um;
            atomicAdd(shared_data[2], uint(float(add_um) / UM_PER_MM3 + 0.5));
            if (w > 0.2) cov = (cov & 0xFFFFFF00u) | uint(spawn.w + 0.5);
        }
        tu[NF + idx] = cov;
        return;
    }

    if (i >= uint(n)) return;

    // ---- trin 1: tyngdekraft og gæt hvor kornet ender. Ledige korn står uden for gitteret. ----
    if (stage == 1) {
        vec4 pw = pos_a[i];
        if (pw.x > 500.0) {
            pred_a[i] = vec4(pw.xyz, 1.0);
            vel_a[i] = vec4(0.0);
            cell_id[i] = uint(cells) + 1u;
            cell_local[i] = atomicAdd(cell_start[cells + 1], 1u);
            return;
        }
        vec3 x = pw.xyz;
        vec3 v = vel_a[i].xyz + GRAVITY * DT;
        float sp = length(v);
        if (sp > VMAX) v *= VMAX / sp;
        float R = rad(pw);
        vec3 p = clamp(x + v * DT, vec3(R), box - vec3(R));
        vel_a[i].xyz = v;
        pred_a[i] = vec4(p, 0.0);
        uint c = uint(cell_index(cell_coords(p)));
        // Korn uden for gitteret (sigtet er flyttet væk fra dem) ville alle blive klemt ind i de yderste celler,
        // og så skal hvert af dem sammenlignes med tusindvis af andre. De lægges i stedet i tilfældige celler:
        // de har ingen kontakter, men falder stadig ned og smelter ind i underlaget.
        vec3 q = (p - org) / CELL;
        if (any(lessThan(q, vec3(0.0))) || any(greaterThanEqual(q, vec3(dims)))) {
            c = min(uint(hash(i * 7u + seed * 13u) * float(cells)), uint(cells) - 1u);
        }
        cell_id[i] = c;
        cell_local[i] = atomicAdd(cell_start[c], 1u);
        return;
    }

    // ---- trin 3: sortér (levende korn først, ledige bagest) ----
    if (stage == 3) {
        uint c = cell_id[i];
        uint d = (c >= uint(cells) ? cell_start[cells] : cell_start[c]) + cell_local[i];
        pos_b[d] = pos_a[i];
        vel_b[d] = vel_a[i];
        pred_b[d] = pred_a[i];
        return;
    }

    // ---- trin 4: kontakter, klæbrighed og friktion ----
    if (stage == 4) {
        if (pred_b[i].w > 0.5) { delta[i] = vec4(0.0); return; }
        vec3 pi = pred_b[i].xyz;
        int mi = mat_of(pos_b[i]);
        float ri = rad(pos_b[i]);
        vec3 move_i = pi - pos_b[i].xyz;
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
                float rs = ri + rad(pos_b[j]);               // summen af de to radier
                float reach = rs * (1.0 + COHR);
                if (r2 >= reach * reach || r2 < 1e-12) continue;
                int mj = mat_of(pos_b[j]);
                float dist = sqrt(r2);
                vec3 nrm = d / dist;
                float pen = rs - dist;
                if (pen <= 0.0) {
                    float coh = 0.5 * (COH_M[mi] + COH_M[mj]);
                    corr += 0.5 * pen * nrm * coh;
                    contacts += (coh > 0.0) ? 1.0 : 0.0;
                    continue;
                }
                corr += 0.5 * pen * nrm;
                float mus = 0.5 * (MU_S[mi] + MU_S[mj]), muk = 0.5 * (MU_K[mi] + MU_K[mj]);
                vec3 rel = move_i - (pred_b[j].xyz - pos_b[j].xyz);
                vec3 tang = rel - dot(rel, nrm) * nrm;
                float tl = length(tang);
                if (tl > 1e-9) {
                    if (tl < mus * pen) corr -= 0.5 * tang;
                    else corr -= 0.5 * tang * min(muk * pen / tl, 1.0);
                }
                contacts += 1.0;
            }
        }
        delta[i] = vec4(corr, contacts);
        return;
    }

    // ---- trin 5: flyt kornet ----
    if (stage == 5) {
        if (pred_b[i].w > 0.5) return;
        vec3 d = delta[i].xyz * RELAX;
        float l = length(d);
        float R = rad(pos_b[i]);
        if (l > 0.5 * R) d *= 0.5 * R / l;
        pred_b[i].xyz = wall(pred_b[i].xyz + d, pos_b[i].xyz, R);
        return;
    }

    // ---- trin 6: ny hastighed, søvn og smeltning ind i underlaget. Gemmer tilstanden (i A). ----
    if (stage == 6) {
        vec3 x = pos_b[i].xyz;
        float material = pos_b[i].w;
        if (pred_b[i].w > 0.5) {                         // ledigt korn
            vel_a[i] = vec4(0.0);
            pos_a[i] = vec4(x, material);
            return;
        }
        vec3 p = pred_b[i].xyz;
        vec3 v = (p - x) / DT;
        float rest = vel_b[i].w;
        float R = rad(pos_b[i]);
        bool still = length(v) < ABS_SPEED && p.y < terr(p.xz) + 4.0 * R;
        rest = still ? rest + DT : 0.0;
        if (rest > ABS_TIME) {
            // kornet er kommet til ro: det bliver en del af underlaget (søjlen vokser) og er ledigt igen
            int ci = fine_index(p.xz);
            float rm = R * 1000.0;
            atomicAdd(tu[ci], uint(4.18879 * rm * rm * rm / @PACKING@ * UM_PER_MM3 + 0.5));
            atomicAnd(tu[NF + ci], 0xFFFFFF00u);
            atomicOr(tu[NF + ci], uint(mat_of(pos_b[i])) | 256u);
            vel_a[i] = vec4(0.0);
            pos_a[i] = vec4(1000.0, 0.0, 0.0, material);
            return;
        }
        if (delta[i].w > 0.0 && length(v) < SLEEP) {
            p = x;
            v = vec3(0.0);
        } else {
            v *= (delta[i].w > 0.0) ? CDAMP : DAMP;
            float sp = length(v);
            if (delta[i].w > 0.0 && sp > CMAX) v *= CMAX / sp;
        }
        vel_a[i] = vec4(v, rest);
        pos_a[i] = vec4(p, material);
        return;
    }

    // ---- trin 7: pak til tegning: position, fart, materiale, nuance ----
    if (stage == 7) {
        vec4 p = pos_a[i];
        uint o = i * 6u;
        render_data[o] = p.x;
        render_data[o + 1u] = p.y;
        render_data[o + 2u] = p.z;
        render_data[o + 3u] = length(vel_a[i].xyz);
        render_data[o + 4u] = float(mat_of(p));
        render_data[o + 5u] = float(int(p.w + 0.5) >> 3) * (1.0 / 1023.0);
        return;
    }
}
";

fn floats(v: &[f32]) -> String {
    v.iter().map(|x| format!("{x:?}")).collect::<Vec<_>>().join(", ")
}

/// Shaderens kildetekst med tallene indsat.
fn source(map_n: usize) -> String {
    let mut s = SHADER.replace("@TERRAIN@", TERRAIN).replace("@HASMAP@", if map_n > 0 { "true" } else { "false" }).replace("@MAPN@", &map_n.max(2).to_string());
    for (name, v) in [
        ("@RMIN@", RADIUS_MIN), ("@RMAX@", RADIUS_MAX), ("@COHR@", COHESION_RANGE), ("@CELL@", D * CELL_FACTOR), ("@DT@", DT),
        ("@RELAX@", RELAX), ("@SLEEP@", SLEEP_SPEED), ("@DAMP@", DAMPING), ("@CDAMP@", CONTACT_DAMPING), ("@CMAX@", CONTACT_MAX_SPEED),
        ("@VMAX@", MAX_SPEED), ("@WALLMU@", WALL_FRICTION), ("@FINE@", FINE_CELL), ("@ABSV@", ABSORB_SPEED), ("@ABST@", ABSORB_TIME),
        ("@SLOPE@", MAX_SLOPE), ("@TOUT@", THROW_OUT), ("@TUP@", THROW_UP), ("@DEBRIS@", DEBRIS_FRACTION), ("@RAISER@", RAISE_RADIUS),
        ("@PLACER@", PLACE_RADIUS), ("@PACKING@", PACKING), ("@TOPD@", TOP_DEPTH), ("@MIDD@", MID_DEPTH), ("@SEA@", SEA),
        ("@SIZE@", TERRAIN_SIZE), ("@UMMM@", 1000.0 / (FINE_CELL * 1000.0 * FINE_CELL * 1000.0)),
    ] {
        s = s.replace(name, &format!("{v:e}"));
    }
    for (name, v) in [("@FX@", FX), ("@FZ@", FZ), ("@NF@", FINE_COUNT), ("@LOC@", LOCAL), ("@PATCH@", PATCH), ("@SLIDEW@", SLIDE_WINDOW), ("@INITROWS@", INIT_ROWS)] {
        s = s.replace(name, &v.to_string());
    }
    s.replace("@MUS@", &floats(&FRICTION_STATIC)).replace("@MUK@", &floats(&FRICTION_KINETIC)).replace("@COH@", &floats(&COHESION))
}

// ------------------------------------------------------------------------ rigtige kort --
/// Læser et rigtigt kort, hvis der er et: filen `island.cmap` ved siden af programmet (eller i den mappe man starter fra, eller den
/// som miljøvariablen `CANARY_MAP` peger på). Den laves af `tools/prepare_island.py` ud fra en højdemodel. Filen er "CMAP", antal
/// punkter pr. side (u32), 8 bytes reserveret, og så n x n højder (f32, meter; havet står i `SEA`), række for række fra z = 0.
fn load_map() -> Option<(usize, Vec<f32>)> {
    let mut paths: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(p) = std::env::var("CANARY_MAP") {
        paths.push(p.into());
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            paths.push(dir.join("island.cmap"));
        }
    }
    paths.push("island.cmap".into());
    for p in paths {
        let Ok(bytes) = std::fs::read(&p) else { continue };
        if bytes.len() < 16 || &bytes[0..4] != b"CMAP" {
            continue;
        }
        let n = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        if n < 4 || bytes.len() < 16 + n * n * 4 {
            continue;
        }
        let heights = (0..n * n).map(|i| f32::from_le_bytes([bytes[16 + 4 * i], bytes[17 + 4 * i], bytes[18 + 4 * i], bytes[19 + 4 * i]])).collect();
        return Some((n, heights));
    }
    None
}

// ------------------------------------------------------------------------ verdenen --
/// Hvor meget jord der blev flyttet i det sidste billede (rumfang i mm3, tæller grafikkortet).
/// Det er det, der holder regnskabet i orden: det man graver op, ender i skovlen, og det man
/// hælder ud, kommer fra skovlen.
#[derive(Default, Clone, Copy, Debug)]
pub struct Flow {
    /// Gravet væk, pr. materiale.
    pub removed: [u32; MATERIAL_COUNT],
    /// Af det: kastet op som løse korn (de lægger sig igen og tæller dengang med igen).
    pub debris: [u32; MATERIAL_COUNT],
    /// Placér: hvor meget underlaget blev hævet, og rumfanget af de løse korn der blev hældt ud.
    pub raised: u32,
    pub emitted: u32,
}

/// En omgang hældning: en kuppel hæves ved `point`, og `grains` løse korn falder ned over den.
pub struct Pour {
    pub point: Vec3,
    pub material: u32,
    /// Kuppelens højde i midten (meter).
    pub raise: f32,
    pub grains: u32,
    /// De løse korn løber af skovlens egg: stedet (midt på eggen), starthastigheden, retningen på
    /// tværs af bladet og halvdelen af den bredde de fordeles over.
    pub from: Vec3,
    pub velocity: Vec3,
    pub right: Vec3,
    pub half_width: f32,
    /// Kuplens radius (meter): skovlen hælder lidt ud ad gangen, trillebøren meget.
    pub radius: f32,
}

/// Et aftryk fra et hjul eller en fod, der presser underlaget ned (se trin 22 i shaderen): stedet, retningen
/// hjulet ruller, sporets halve bredde og halve længde (meter), og trykket i forhold til 80 kPa.
#[derive(Clone, Copy)]
pub struct Rut {
    pub x: f32,
    pub z: f32,
    pub dir: (f32, f32),
    pub half_width: f32,
    pub half_len: f32,
    pub pressure: f32,
    /// Et rundt aftryk (en fod) i stedet for et stykke af et spor.
    pub round: bool,
}

/// Højdekortet omkring spilleren, som grafikkortet leverer hvert billede: `LOCAL` x `LOCAL`
/// celler af `HEIGHT_CELL`, med hjørnet i (`x`, `z`) meter.
pub struct LocalHeights {
    pub x: f32,
    pub z: f32,
    pub data: Vec<f32>,
}

/// Verdenens jord på grafikkortet.
pub struct GpuWorld {
    gl: Gl,
    c: Gl43,
    program: u32,
    buffers: [u32; 15],
    cells: usize,
    dims: (i32, i32, i32),
    frame: u32,
    flow: Flow,
    local: LocalHeights,
    /// Hjulspor der skal presses ned i næste billede.
    ruts: Vec<Rut>,
}

/// Første søjle i et udsnit på `size` søjler, der er centreret om `centre` (meter), holdt inden for verdenen.
fn first_cell(centre: f32, size: usize) -> i32 {
    ((centre / FINE_CELL) as i32 - size as i32 / 2).clamp(0, (FX - size) as i32)
}

impl GpuWorld {
    /// Opretter simulationen: laver verdenen på grafikkortet og en tom pulje af løse korn.
    pub fn new(gl: Gl, c: Gl43) -> Result<GpuWorld, String> {
        let map = load_map();
        let program = compile_compute(&gl, &source(map.as_ref().map(|m| m.0).unwrap_or(0)))?;
        let cell = D * CELL_FACTOR;
        let dims = ((WINDOW.x / cell).ceil() as i32 + 1, (WINDOW.y / cell).ceil() as i32 + 1, (WINDOW.z / cell).ceil() as i32 + 1);
        let cells = (dims.0 * dims.1 * dims.2) as usize;
        let mut w = GpuWorld {
            gl,
            c,
            program,
            buffers: [0; 15],
            cells,
            dims,
            frame: 0,
            flow: Flow::default(),
            local: LocalHeights { x: 0.0, z: 0.0, data: vec![0.0; LOCAL * LOCAL] },
            ruts: Vec::new(),
        };

        let v4 = POOL * 16;
        let sizes = [
            v4, v4, v4, v4, v4, v4, (cells + 2) * 4, POOL * 4, POOL * 4, v4.max(cells.div_ceil(4096) * 16), (COUNTERS + LOCAL * LOCAL) * 4, POOL * 24,
            FINE_COUNT * 2 * 4, SLIDE_WINDOW * SLIDE_WINDOW * 4, map.as_ref().map(|m| m.1.len() * 4).unwrap_or(64),
        ];
        unsafe {
            (gl.glGenBuffers)(15, w.buffers.as_mut_ptr());
            for (&buf, &bytes) in w.buffers.iter().zip(&sizes) {
                (gl.glBindBuffer)(SHADER_STORAGE_BUFFER, buf);
                (gl.glBufferData)(SHADER_STORAGE_BUFFER, bytes as isize, std::ptr::null(), DYNAMIC_DRAW);
            }
            let upload = |buf: u32, data: *const c_void, bytes: usize| {
                (gl.glBindBuffer)(SHADER_STORAGE_BUFFER, buf);
                (gl.glBufferSubData)(SHADER_STORAGE_BUFFER, 0, bytes as isize, data);
            };
            if let Some((_, heights)) = &map {
                upload(w.buffers[14], heights.as_ptr() as *const c_void, heights.len() * 4);
            }
            // alle løse korn er ledige fra start (x > 500), uden fart
            let mut pos = vec![0.0f32; POOL * 4];
            for g in pos.chunks_mut(4) {
                g[0] = 1000.0;
            }
            upload(w.buffers[0], pos.as_ptr() as *const c_void, pos.len() * 4);
            pos.fill(0.0);
            upload(w.buffers[1], pos.as_ptr() as *const c_void, pos.len() * 4);
            // tælletabellen starter tom (den sidste plads, antal levende korn, er så 0)
            let zeros = vec![0u32; cells + 2];
            upload(w.buffers[6], zeros.as_ptr() as *const c_void, zeros.len() * 4);

            // verdenen laves på grafikkortet, INIT_ROWS rækker ad gangen: først alle højder, så
            // materialet øverst (som bruger naboernes højder)
            for b in 0..w.buffers.len() {
                (gl.glBindBuffer)(SHADER_STORAGE_BUFFER, w.buffers[b]);
                (c.glBindBufferBase)(SHADER_STORAGE_BUFFER, b as u32, w.buffers[b]);
            }
            (gl.glUseProgram)(program);
            let stage = (gl.glGetUniformLocation)(program, b"stage\0".as_ptr());
            let row = (gl.glGetUniformLocation)(program, b"init_row\0".as_ptr());
            for pass in [20, 21] {
                for r0 in (0..FZ).step_by(INIT_ROWS) {
                    (gl.glUniform1i)(stage, pass);
                    (gl.glUniform1i)(row, r0 as i32);
                    (c.glDispatchCompute)((INIT_ROWS * FX).div_ceil(GROUP) as u32, 1, 1);
                    (c.glMemoryBarrier)(SHADER_STORAGE_BARRIER_BIT);
                    (gl.glFinish)(); // en opgave ad gangen, så grafikkortet ikke opgiver
                }
            }
        }
        Ok(w)
    }

    /// Antal pladser til løse korn (så mange punkter skal tegnes; de ledige ligger uden for billedet).
    pub fn len(&self) -> usize {
        POOL
    }

    /// Bufferen med data til tegning af de løse korn (6 tal pr. korn: x, y, z, fart, materiale, nuance).
    pub fn render_buffer(&self) -> u32 {
        self.buffers[11]
    }

    /// Bufferen med underlaget (tegnes af `world/render.rs`).
    pub fn terrain_buffer(&self) -> u32 {
        self.buffers[12]
    }

    /// Højdekortet omkring spilleren fra sidste billede.
    pub fn heights(&self) -> &LocalHeights {
        &self.local
    }

    /// Lægger hjulspor i kø: de presses ned i underlaget i næste billede.
    pub fn queue_ruts(&mut self, ruts: &[Rut]) {
        self.ruts.extend_from_slice(ruts);
    }

    /// Underlaget i nogle punkter (x, z): (højde, hældning, øverste materiale). Læser kun de rækker af
    /// underlaget tilbage fra grafikkortet, som der skal bruges, og genbruger dem (punkter på samme række
    /// koster næsten ingenting). Bruges til at placere træer ved start.
    pub fn ground_at(&self, points: &[(f32, f32)]) -> Vec<(f32, f32, u32)> {
        let gl = &self.gl;
        let mut rows: std::collections::HashMap<usize, (Vec<u32>, Vec<u32>)> = std::collections::HashMap::new();
        let mut out = Vec::with_capacity(points.len());
        unsafe { (gl.glBindBuffer)(SHADER_STORAGE_BUFFER, self.buffers[12]) };
        for &(x, z) in points {
            let cx = ((x / FINE_CELL) as usize).clamp(1, FX - 2);
            let cz = ((z / FINE_CELL) as usize).clamp(1, FZ - 2);
            for r in [cz - 1, cz, cz + 1] {
                rows.entry(r).or_insert_with(|| {
                    let (mut heights, mut cover) = (vec![0u32; FX], vec![0u32; FX]);
                    unsafe {
                        (gl.glGetBufferSubData)(SHADER_STORAGE_BUFFER, (r * FX * 4) as isize, (FX * 4) as isize, heights.as_mut_ptr() as *mut c_void);
                        (gl.glGetBufferSubData)(SHADER_STORAGE_BUFFER, ((FINE_COUNT + r * FX) * 4) as isize, (FX * 4) as isize, cover.as_mut_ptr() as *mut c_void);
                    }
                    (heights, cover)
                });
            }
            let h = |r: usize, c: usize| rows[&r].0[c] as f32 * 1e-6;
            let (gx, gz) = (h(cz, cx + 1) - h(cz, cx - 1), h(cz + 1, cx) - h(cz - 1, cx));
            out.push((h(cz, cx), (gx * gx + gz * gz).sqrt() / (2.0 * FINE_CELL), rows[&cz].1[cx] & 255));
        }
        out
    }

    /// Hvor meget jord der blev flyttet i det sidste billede.
    pub fn flow(&self) -> &Flow {
        &self.flow
    }

    /// Flytter verdenen ét billede frem. `focus` er der hvor der arbejdes (nabosøgningen og
    /// sammenskridningen sker omkring det), og `player` er hvor spilleren står (det lokale
    /// højdekort ligger omkring spilleren). `dig` graver en kugle (midte, radius), og `pour`
    /// hælder jord ud.
    pub fn step(&mut self, focus: Vec3, player: Vec3, dig: Option<(Vec3, f32)>, pour: Option<Pour>) {
        let gl = self.gl;
        self.frame = self.frame.wrapping_add(1);
        let groups_n = POOL.div_ceil(GROUP) as u32;
        let groups_cells = (self.cells + 2).div_ceil(GROUP) as u32;
        let groups_blocks = self.cells.div_ceil(4096) as u32;
        let groups_patch = (PATCH * PATCH).div_ceil(GROUP) as u32;
        let groups_local = (LOCAL * LOCAL).div_ceil(GROUP) as u32;
        let groups_slide = (SLIDE_WINDOW * SLIDE_WINDOW).div_ceil(GROUP) as u32;
        let groups_spawn = (PLACE_MAX as usize).div_ceil(GROUP) as u32;
        // gitteret ligger midt om arbejdsstedet (og lidt under det)
        let org = (focus.x - WINDOW.x * 0.5, (focus.y - 0.12).max(0.0), focus.z - WINDOW.z * 0.5);
        // udsnittene: det lokale højdekort om spilleren (lige antal søjler, da kortet er 2 x 2), og
        // sammenskridningens område om arbejdsstedet
        let local = (first_cell(player.x, LOCAL * 2) & !1, first_cell(player.z, LOCAL * 2) & !1);
        let slide = (first_cell(focus.x, SLIDE_WINDOW), first_cell(focus.z, SLIDE_WINDOW));
        unsafe {
            for (binding, &buf) in self.buffers.iter().enumerate() {
                (self.c.glBindBufferBase)(SHADER_STORAGE_BUFFER, binding as u32, buf);
            }
            (gl.glUseProgram)(self.program);
            let u = |name: &[u8]| (gl.glGetUniformLocation)(self.program, name.as_ptr());
            (gl.glUniform1i)(u(b"n\0"), POOL as i32);
            (gl.glUniform1i)(u(b"cells\0"), self.cells as i32);
            (gl.glUniform1i)(u(b"dim_x\0"), self.dims.0);
            (gl.glUniform1i)(u(b"dim_y\0"), self.dims.1);
            (gl.glUniform1i)(u(b"dim_z\0"), self.dims.2);
            (gl.glUniform3f)(u(b"box\0"), TERRAIN_SIZE, 60.0, TERRAIN_SIZE);
            (gl.glUniform3f)(u(b"org\0"), org.0, org.1, org.2);
            (gl.glUniform1i)(u(b"seed_i\0"), self.frame.wrapping_mul(2_654_435_761) as i32);
            (gl.glUniform1i)(u(b"local_x\0"), local.0);
            (gl.glUniform1i)(u(b"local_z\0"), local.1);
            (gl.glUniform1i)(u(b"slide_x\0"), slide.0);
            (gl.glUniform1i)(u(b"slide_z\0"), slide.1);
            let stage = u(b"stage\0");
            let run = |s: i32, groups: u32| {
                (gl.glUniform1i)(stage, s);
                (self.c.glDispatchCompute)(groups, 1, 1);
                (self.c.glMemoryBarrier)(SHADER_STORAGE_BARRIER_BIT);
            };
            let patch_at = |p: Vec3| {
                (gl.glUniform1i)(u(b"patch_x\0"), (p.x / FINE_CELL) as i32 - PATCH as i32 / 2);
                (gl.glUniform1i)(u(b"patch_z\0"), (p.z / FINE_CELL) as i32 - PATCH as i32 / 2);
            };

            // redigering: grav og placér, før simulationen (tællerne nulstilles først)
            let zero = [0u32; COUNTERS];
            (gl.glBindBuffer)(SHADER_STORAGE_BUFFER, self.buffers[10]);
            (gl.glBufferSubData)(SHADER_STORAGE_BUFFER, 0, (COUNTERS * 4) as isize, zero.as_ptr() as *const c_void);
            if let Some((center, radius)) = dig {
                (gl.glUniform4f)(u(b"dig\0"), center.x, center.y, center.z, radius);
                patch_at(center);
                run(10, groups_patch);
            }
            if let Some(p) = pour {
                (gl.glUniform4f)(u(b"spawn\0"), p.point.x, p.point.y, p.point.z, p.material as f32);
                (gl.glUniform3f)(u(b"src_pos\0"), p.from.x, p.from.y, p.from.z);
                (gl.glUniform3f)(u(b"src_vel\0"), p.velocity.x, p.velocity.y, p.velocity.z);
                (gl.glUniform4f)(u(b"src_right\0"), p.right.x, p.right.y, p.right.z, p.half_width);
                (gl.glUniform1f)(u(b"raise_h\0"), p.raise);
                (gl.glUniform1f)(u(b"raise_r\0"), p.radius);
                (gl.glUniform1i)(u(b"place_n\0"), p.grains.min(PLACE_MAX) as i32);
                patch_at(p.point);
                run(11, groups_spawn);
                run(17, groups_patch);
            }

            // hjulspor (højst 24 stempler i et billede)
            let ruts = std::mem::take(&mut self.ruts);
            for r in ruts.iter().take(24) {
                (gl.glUniform4f)(u(b"rut_a\0"), r.x, r.z, r.dir.0, r.dir.1);
                (gl.glUniform4f)(u(b"rut_b\0"), r.half_width, r.half_len, r.pressure, if r.round { 1.0 } else { 0.0 });
                patch_at(Vec3::new(r.x, 0.0, r.z));
                run(22, groups_patch);
            }

            for _ in 0..SUBSTEPS {
                run(0, groups_cells);
                run(1, groups_n);
                run(2, groups_blocks);
                run(8, 1);
                run(9, groups_blocks);
                run(3, groups_n);
                for _ in 0..ITERATIONS {
                    run(4, groups_n);
                    run(5, groups_n);
                }
                run(6, groups_n);
            }
            // underlaget: skrid sammen hvor det rørte er for stejlt, lav det lokale kort
            for _ in 0..SLIDE_STEPS {
                run(14, groups_slide);
                run(15, groups_slide);
            }
            run(13, groups_local);
            run(7, groups_n); // pak de løse korn til tegning
            (self.c.glMemoryBarrier)(SHADER_STORAGE_BARRIER_BIT | VERTEX_ATTRIB_ARRAY_BARRIER_BIT | BUFFER_UPDATE_BARRIER_BIT);

            // hent tællerne og det lokale kort tilbage til CPU'en
            let mut bits = vec![0u32; COUNTERS + LOCAL * LOCAL];
            (gl.glBindBuffer)(SHADER_STORAGE_BUFFER, self.buffers[10]);
            (gl.glGetBufferSubData)(SHADER_STORAGE_BUFFER, 0, (bits.len() * 4) as isize, bits.as_mut_ptr() as *mut c_void);
            self.flow = Flow {
                removed: std::array::from_fn(|m| bits[4 + m]),
                debris: std::array::from_fn(|m| bits[9 + m]),
                raised: bits[2],
                emitted: bits[3],
            };
            self.local.x = local.0 as f32 * FINE_CELL;
            self.local.z = local.1 as f32 * FINE_CELL;
            for (h, b) in self.local.data.iter_mut().zip(&bits[COUNTERS..]) {
                *h = f32::from_bits(*b);
            }
        }
    }

    /// Frigiver alt på grafikkortet. Kaldes, mens konteksten stadig er aktiv.
    pub fn delete(&self) {
        unsafe {
            (self.gl.glDeleteBuffers)(15, self.buffers.as_ptr());
            (self.gl.glDeleteProgram)(self.program);
        }
    }
}
