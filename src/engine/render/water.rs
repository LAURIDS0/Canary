//! VAND-OVERFLADE: "screen-space fluid rendering". Gør tusindvis af partikler til én
//! sammenhængende, skinnende vandoverflade.
//!
//! Partikler som kugler ligner perler. Vand er en glat flade. Derfor tegner vi i flere trin
//! til skjulte billeder ("render targets") og sætter dem sammen til sidst:
//!
//! 1. **Scene**:    baggrund, gulv og boks tegnes til et billede (det vi ser *igennem* vandet).
//! 2. **Dybde**:    hver partikel tegnes som en kugle, og vi gemmer afstanden til kameraet.
//! 3. **Tykkelse**: partiklerne lægges oven i hinanden, så vi får hvor meget vand lyset skal
//!                  igennem (tykt vand er mørkt og blåt, tyndt vand er klart).
//! 4. **Udglatning**: dybden udjævnes, så kuglerne smelter sammen til en glat flade, men
//!                  kanterne bliver skarpe (et "bilateralt filter").
//! 5. **Sammensætning**: af den glatte dybde regnes en overflade-retning (normal), og så
//!                  belyses vandet: refleksion af himlen (mest ved skrå vinkler), brydning
//!                  af det der er bagved, absorbering af lys i dybden, glans og skum.

use std::ffi::c_void;

use crate::engine::base::gl::*;
use crate::engine::worlds::liquids::Material;
use crate::engine::base::math::{Mat4, Vec3};
use super::PARTICLE_VS;

/// Hvor mange gange dybden udglattes (vandret + lodret). Flere = glattere vand, langsommere.
const BLUR_PASSES: usize = 4;

// -------------------------------------------------------------------- shadere --
/// Fælles vertex-shader til hele-skærmen-tegning: én stor trekant uden data (bruger
/// `gl_VertexID` til at placere hjørnerne), som dækker hele billedet.
const FULLSCREEN_VS: &str = "#version 330 core
out vec2 uv;
void main() {
    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);   // (0,0) (2,0) (0,2)
    uv = p;
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
";

/// Baggrunden: himlen set i den retning kameraet kigger (samme `sky` som refleksionerne i
/// vandet bruger), så horisonten passer sammen med gulvets dis.
const BACKGROUND_FS: &str = "#version 330 core
in vec2 uv;
uniform mat4 proj;
uniform mat4 inv_rot;            // fra kameraets retning til verdens retning
out vec4 color;

// himlen set i retning d (i verden). Skal være ens med `sky` i sammensætnings-shaderen.
vec3 sky(vec3 d) {
    vec3 horizon = vec3(0.62, 0.74, 0.88);
    vec3 zenith = vec3(0.14, 0.34, 0.72);
    // lige under horisonten er det dis (som gulvet falmer til), længere nede gulvets farve
    vec3 c = d.y > 0.0 ? mix(horizon, zenith, pow(d.y, 0.5))
                       : mix(horizon, vec3(0.52, 0.57, 0.64), clamp(-d.y * 4.0, 0.0, 1.0));
    vec3 sun = normalize(vec3(0.4, 0.8, 0.5));
    float s = max(dot(d, sun), 0.0);
    c += vec3(1.0, 0.90, 0.70) * (pow(s, 600.0) * 6.0 + pow(s, 12.0) * 0.25);
    return c;
}

void main() {
    // billedpunktets retning i verden: først set fra kameraet, så drejet om
    vec2 ndc = uv * 2.0 - 1.0;
    vec3 dir_view = normalize(vec3(ndc.x / proj[0][0], ndc.y / proj[1][1], -1.0));
    color = vec4(sky((inv_rot * vec4(dir_view, 0.0)).xyz), 1.0);
}
";

/// Trin 2, dybde: tegner en kugle pr. partikel og skriver afstanden til kameraet (positiv)
/// i billedets røde kanal. 0 betyder "intet vand her".
const DEPTH_FS: &str = "#version 330 core
in float v_speed;
in float v_radius;
in vec3 v_view;
uniform mat4 proj;
out vec4 color;
void main() {
    vec2 p = gl_PointCoord * 2.0 - 1.0;
    p.y = -p.y;
    float r2 = dot(p, p);
    if (r2 > 1.0) discard;                       // uden for kuglen
    vec3 vp = v_view + vec3(p, sqrt(1.0 - r2)) * v_radius;   // punktet på kuglens overflade
    vec4 clip = proj * vec4(vp, 1.0);
    gl_FragDepth = (clip.z / clip.w) * 0.5 + 0.5; // så den nærmeste kugle vinder
    color = vec4(-vp.z, 0.0, 0.0, 1.0);
}
";

/// Trin 3, tykkelse: hver kugle bidrager med sin tykkelse (korteste vej igennem den), som
/// lægges sammen. Rød kanal = tykkelse, grøn = tykkelse gange skum.
const THICKNESS_FS: &str = "#version 330 core
in float v_foam;
in float v_radius;
in vec3 v_view;
out vec4 color;
void main() {
    vec2 p = gl_PointCoord * 2.0 - 1.0;
    float r2 = dot(p, p);
    if (r2 > 1.0) discard;
    float chord = sqrt(1.0 - r2) * 2.0 * v_radius;  // hvor langt en lysstråle er inde i kuglen
    color = vec4(chord, chord * v_foam, 0.0, 0.0);
}
";

/// Trin 4, udglatning: et bilateralt filter. Hver pixel bliver til et vægtet gennemsnit af
/// naboerne langs `dir` (vandret eller lodret). Naboer vejer mindre, jo længere væk de er,
/// OG jo mere deres dybde afviger, så kanter mellem vand og baggrund ikke udviskes.
const BLUR_FS: &str = "#version 330 core
in vec2 uv;
uniform sampler2D depth_tex;
uniform vec2 dir;                // (1/bredde, 0) eller (0, 1/højde)
uniform float radius;            // partiklens radius i verden
uniform float scale;             // pixels pr. verdensenhed på afstand 1
out vec4 color;
void main() {
    float d0 = texture(depth_tex, uv).r;
    if (d0 <= 0.0) { color = vec4(0.0); return; }
    // filterets størrelse følger partiklernes størrelse på skærmen (perspektiv)
    float R = clamp(radius * scale / d0 * 2.4, 1.0, 28.0);   // i pixels
    // prøverne forskydes en smule tilfældigt pr. pixel, så ensartede mønstre bliver til fin støj
    float jitter = 0.8 + 0.4 * fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
    float step_px = R / 12.0 * jitter;          // 12 prøver hver vej: få nok til ikke at give mosaik
    float sigma = R * 0.5;
    float sigma_d = radius * 2.5;
    float sum = d0, wsum = 1.0;
    for (int i = 1; i <= 12; i++) {
        for (int s = -1; s <= 1; s += 2) {
            float off = float(i * s) * step_px;
            float d = texture(depth_tex, uv + dir * off).r;
            if (d <= 0.0) continue;                           // tomt: tæl ikke med
            float w = exp(-(off * off) / (2.0 * sigma * sigma))
                    * exp(-((d - d0) * (d - d0)) / (2.0 * sigma_d * sigma_d));
            sum += d * w;
            wsum += w;
        }
    }
    color = vec4(sum / wsum, 0.0, 0.0, 1.0);
}
";

/// Trin 5, sammensætning: regner overfladen ud fra dybden og belyser vandet.
const COMPOSITE_FS: &str = "#version 330 core
in vec2 uv;
uniform sampler2D depth_tex;     // udglattet dybde
uniform sampler2D thick_tex;     // tykkelse (r) og tykkelse*skum (g)
uniform sampler2D scene_tex;     // himmel, gulv og boks
uniform mat4 proj;
uniform mat4 inv_rot;            // fra kameraets retning til verdens retning
uniform vec2 texel;              // størrelsen på én pixel i billedets koordinater
uniform vec3 light;              // lysets retning set fra kameraet
uniform int mode;                // 0 = vis bare scenen, 1 = læg en væske oven på
// væskens udseende (se worlds/liquids.rs)
uniform vec3 absorb;             // lys der sluges pr. meter (rød, grøn, blå)
uniform vec3 shallow_col;        // farve i tyndt lag
uniform vec3 deep_col;           // farve i tykt lag
uniform float thick_scale;
uniform float f0;                // spejling set lige ovenfra
uniform float spec_power;
uniform float spec_strength;
uniform float foam_amount;
out vec4 color;

// punktets position set fra kameraet, ud fra billedkoordinat og afstand
vec3 view_pos(vec2 q, float z) {
    vec2 ndc = q * 2.0 - 1.0;
    return vec3(ndc.x * z / proj[0][0], ndc.y * z / proj[1][1], -z);
}

// himlen set i retning d (i verden), til refleksionerne. Samme farver som baggrunden.
vec3 sky(vec3 d) {
    vec3 horizon = vec3(0.62, 0.74, 0.88);
    vec3 zenith = vec3(0.14, 0.34, 0.72);
    // lige under horisonten er det dis (som gulvet falmer til), længere nede gulvets farve
    vec3 c = d.y > 0.0 ? mix(horizon, zenith, pow(d.y, 0.5))
                       : mix(horizon, vec3(0.52, 0.57, 0.64), clamp(-d.y * 4.0, 0.0, 1.0));
    vec3 sun = normalize(vec3(0.4, 0.8, 0.5));
    float s = max(dot(d, sun), 0.0);
    c += vec3(1.0, 0.90, 0.70) * (pow(s, 600.0) * 6.0 + pow(s, 12.0) * 0.25);   // solskive og skær
    return c;
}

// billig glat støj, til skummets bobler
float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}

void main() {
    vec3 behind = texture(scene_tex, uv).rgb;
    if (mode == 0) {                                  // kun scenen (gulv, himmel, kasser)
        color = vec4(behind, 1.0);
        gl_FragDepth = 1.0;
        return;
    }
    float z = texture(depth_tex, uv).r;
    if (z <= 0.0) discard;                            // ingen væske her: lad det der er tegnet stå

    // --- overfladens retning (normal) ud fra naboernes dybde ---
    vec2 t = texel * 3.0;                              // tre pixels ud: glattere retninger
    float zr = texture(depth_tex, uv + vec2(t.x, 0.0)).r;
    float zl = texture(depth_tex, uv - vec2(t.x, 0.0)).r;
    float zu = texture(depth_tex, uv + vec2(0.0, t.y)).r;
    float zd = texture(depth_tex, uv - vec2(0.0, t.y)).r;
    if (zr <= 0.0) zr = z;  if (zl <= 0.0) zl = z;     // ved vandets kant: brug sig selv
    if (zu <= 0.0) zu = z;  if (zd <= 0.0) zd = z;
    vec3 P = view_pos(uv, z);
    vec3 dx1 = view_pos(uv + vec2(t.x, 0.0), zr) - P;
    vec3 dx2 = P - view_pos(uv - vec2(t.x, 0.0), zl);
    vec3 dy1 = view_pos(uv + vec2(0.0, t.y), zu) - P;
    vec3 dy2 = P - view_pos(uv - vec2(0.0, t.y), zd);
    vec3 dx = abs(dx1.z) < abs(dx2.z) ? dx1 : dx2;     // brug den flade side (færre kant-fejl)
    vec3 dy = abs(dy1.z) < abs(dy2.z) ? dy1 : dy2;
    vec3 N = normalize(cross(dx, dy));
    if (N.z < 0.0) N = -N;

    vec3 V = normalize(-P);                            // mod kameraet
    vec2 th = texture(thick_tex, uv).rg;
    float thick = th.r * thick_scale;                  // omtrent meter væske (skaleret)
    float foam_avg = th.g / max(th.r, 1e-4);           // gennemsnitligt skum i vandsøjlen
    float ndl = max(dot(N, light), 0.0);

    // --- fresnel: skrå vinkler reflekterer himlen, set ovenfra ser man ned i vandet ---
    float F = f0 + (1.0 - f0) * pow(1.0 - max(dot(N, V), 0.0), 5.0);
    vec3 reflection = sky((inv_rot * vec4(reflect(-V, N), 0.0)).xyz);
    // metal (høj f0, f.eks. kviksølv) spejler omgivelserne uden at få himlens blå farve med: næsten sølvgråt
    float metal = step(0.5, f0);
    reflection = mix(reflection, vec3(dot(reflection, vec3(0.333))) * vec3(0.96, 0.98, 1.0), metal * 0.8);

    // --- brydning: gulvet bagved ses forskudt (jo mere skrå overflade og jo dybere, jo mere) ---
    vec2 refracted_uv = clamp(uv + N.xy * min(thick, 0.5) * 0.16, vec2(0.001), vec2(0.999));
    vec3 refracted = texture(scene_tex, refracted_uv).rgb;

    // --- vandet selv: klart og turkis hvor det er tyndt, dybt blåt hvor det er tykt. Rødt
    //     lys absorberes hurtigst (Beer-Lambert), og det er derfor dybt vand er blåt ---
    vec3 transmit = exp(-absorb * thick);
    float scatter = 1.0 - exp(-thick * 1.3);
    vec3 tint = mix(shallow_col, deep_col, scatter) * (0.55 + 0.45 * ndl);
    vec3 body = refracted * transmit + tint * (1.0 - transmit);
    body += shallow_col * 0.25 * exp(-thick * 5.0) * ndl * 0.6;   // lys igennem tynde bølgetoppe

    // --- glans fra solen: en skarp og en bred ---
    vec3 H = normalize(light + V);
    float nh = max(dot(N, H), 0.0);
    float spec = (pow(nh, spec_power) * 1.8 + pow(nh, spec_power * 0.22) * 0.15) * spec_strength;
    // meget tyndt vand (sprøjt) har støjede overfladeretninger: dæmp refleksion og glans dér
    float solid = smoothstep(0.02, 0.12, thick);
    vec3 c = mix(body, reflection, F * solid) + vec3(1.0, 0.95, 0.85) * spec * solid;

    // --- skum: hvidt, med bobler, der hvor simulationen siger vandet er skummende ---
    float bubbles = noise(P.xy * 45.0 + P.z * 20.0);
    float foam = smoothstep(0.15, 0.6, foam_avg * foam_amount * (0.55 + 0.9 * bubbles)) * smoothstep(0.0, 0.05, thick);
    c = mix(c, vec3(0.95, 0.98, 1.0) * (0.6 + 0.4 * ndl), foam * 0.85);

    // tyndt vand (spray, kanter) er næsten gennemsigtigt
    float alpha = smoothstep(0.0, 0.04, thick);
    color = vec4(mix(behind, c, alpha), 1.0);

    // vandets egen dybde, så linjer bagved skjules og linjer foran står skarpt
    float clip_z = proj[2][2] * (-z) + proj[3][2];
    gl_FragDepth = (clip_z / z) * 0.5 + 0.5;
}
";

// ------------------------------------------------------------------ mål (billeder) --
/// Et skjult billede man kan tegne i: tekstur + framebuffer (+ evt. dybdebuffer).
struct Target {
    fbo: u32,
    tex: u32,
    /// Dybdebuffer (0 = ingen).
    depth: u32,
}

/// De skjulte billeder, i vinduets størrelse. Laves igen, når vinduets størrelse ændres.
struct Targets {
    width: i32,
    height: i32,
    scene: Target,
    /// Partikel-dybde (med dybdebuffer), som bagefter udglattes frem og tilbage mellem a og b.
    depth_a: Target,
    depth_b: Target,
    thickness: Target,
}

/// Alt der skal bruges til at tegne et billede af én væske.
#[derive(Clone, Copy)]
pub struct Params {
    pub width: i32,
    pub height: i32,
    pub view: Mat4,
    pub proj: Mat4,
    /// Kuglernes radius i verden, og pixels pr. verdensenhed på afstand 1.
    pub radius: f32,
    pub scale: f32,
    /// Lysets retning set fra kameraet.
    pub light: Vec3,
    /// Det område af billedet (x, y, bredde, højde i pixels), væsken kan optage. Alt arbejde
    /// afgrænses til det, så mange væsker ikke koster mange gange en hel skærm.
    pub rect: (i32, i32, i32, i32),
}

pub struct Water {
    gl: Gl,
    background_prog: u32,
    depth_prog: u32,
    thickness_prog: u32,
    blur_prog: u32,
    composite_prog: u32,
    /// Tom vertex-array (OpenGL kræver én, selv når shaderen ikke bruger data).
    empty_vao: u32,
    targets: Option<Targets>,
}

impl Water {
    pub fn new(gl: Gl) -> Result<Water, String> {
        let mut w = Water {
            gl,
            background_prog: compile_program(&gl, FULLSCREEN_VS, BACKGROUND_FS)?,
            depth_prog: compile_program(&gl, PARTICLE_VS, DEPTH_FS)?,
            thickness_prog: compile_program(&gl, PARTICLE_VS, THICKNESS_FS)?,
            blur_prog: compile_program(&gl, FULLSCREEN_VS, BLUR_FS)?,
            composite_prog: compile_program(&gl, FULLSCREEN_VS, COMPOSITE_FS)?,
            empty_vao: 0,
            targets: None,
        };
        unsafe { (gl.glGenVertexArrays)(1, &mut w.empty_vao) };
        Ok(w)
    }

    // ----------------------------------------------------------------- trin 1 --
    /// Gør klar til at tegne scenen (baggrund, gulv, boks): binder scene-billedet og tegner
    /// himlen. Kalderen tegner bagefter gulv og linjer ind i det.
    pub fn begin_scene(&mut self, width: i32, height: i32, view: &Mat4, proj: &Mat4) -> Result<(), String> {
        self.ensure_targets(width, height)?;
        let gl = &self.gl;
        let t = self.targets.as_ref().unwrap();
        unsafe {
            (gl.glBindFramebuffer)(FRAMEBUFFER, t.scene.fbo);
            (gl.glViewport)(0, 0, width, height);
            (gl.glDisable)(DEPTH_TEST);
            (gl.glUseProgram)(self.background_prog);
            let uni = |name: &[u8]| (gl.glGetUniformLocation)(self.background_prog, name.as_ptr());
            (gl.glUniformMatrix4fv)(uni(b"proj\0"), 1, 0, proj.0.as_ptr());
            (gl.glUniformMatrix4fv)(uni(b"inv_rot\0"), 1, 0, view.rotation_inverse().0.as_ptr());
            (gl.glBindVertexArray)(self.empty_vao);
            (gl.glDrawArrays)(TRIANGLES, 0, 3); // baggrunden dækker hele billedet
        }
        Ok(())
    }

    // ------------------------------------------------------------ trin 2, 3, 4 --
    /// Tegner partiklerne som dybde og tykkelse, og udglatter dybden. `vao` er partiklernes
    /// data på grafikkortet, `count` hvor mange der er.
    pub fn fluid(&self, p: &Params, vao: u32, count: i32) {
        let gl = &self.gl;
        let t = self.targets.as_ref().expect("begin_scene skal kaldes først");
        let uni = |prog: u32, name: &[u8]| unsafe { (gl.glGetUniformLocation)(prog, name.as_ptr()) };
        unsafe {
            (gl.glEnable)(SCISSOR_TEST); // kun inden for væskens område (ryd og tegn)
            (gl.glScissor)(p.rect.0, p.rect.1, p.rect.2, p.rect.3);
            // fælles for de to partikel-pass: kamera og størrelse
            let set_particle_uniforms = |prog: u32| {
                (gl.glUseProgram)(prog);
                (gl.glUniformMatrix4fv)(uni(prog, b"view\0"), 1, 0, p.view.0.as_ptr());
                (gl.glUniformMatrix4fv)(uni(prog, b"proj\0"), 1, 0, p.proj.0.as_ptr());
                (gl.glUniform1f)(uni(prog, b"radius\0"), p.radius);
                (gl.glUniform1f)(uni(prog, b"scale\0"), p.scale);
            };

            // 2) dybde: nærmeste kugle pr. pixel (dybdebufferen sørger for "nærmeste")
            (gl.glBindFramebuffer)(FRAMEBUFFER, t.depth_a.fbo);
            (gl.glViewport)(0, 0, t.width, t.height);
            (gl.glClearColor)(0.0, 0.0, 0.0, 0.0); // 0 = intet vand
            (gl.glClear)(COLOR_BUFFER_BIT | DEPTH_BUFFER_BIT);
            (gl.glEnable)(DEPTH_TEST);
            (gl.glDepthFunc)(LESS);
            set_particle_uniforms(self.depth_prog);
            (gl.glBindVertexArray)(vao);
            (gl.glDrawArrays)(POINTS, 0, count);

            // 3) tykkelse: alle kugler lægges oven i hinanden (blanding: læg sammen)
            (gl.glBindFramebuffer)(FRAMEBUFFER, t.thickness.fbo);
            (gl.glClear)(COLOR_BUFFER_BIT);
            (gl.glDisable)(DEPTH_TEST);
            (gl.glEnable)(BLEND);
            (gl.glBlendFunc)(ONE, ONE);
            set_particle_uniforms(self.thickness_prog);
            (gl.glDrawArrays)(POINTS, 0, count);
            (gl.glDisable)(BLEND);

            // 4) udglatning: vandret fra a til b, lodret fra b til a, flere gange
            (gl.glUseProgram)(self.blur_prog);
            (gl.glUniform1f)(uni(self.blur_prog, b"radius\0"), p.radius);
            (gl.glUniform1f)(uni(self.blur_prog, b"scale\0"), p.scale);
            (gl.glUniform1i)(uni(self.blur_prog, b"depth_tex\0"), 0);
            (gl.glActiveTexture)(TEXTURE0);
            (gl.glBindVertexArray)(self.empty_vao);
            let dir = uni(self.blur_prog, b"dir\0");
            for _ in 0..BLUR_PASSES {
                for (src, dst, d) in [
                    (&t.depth_a, &t.depth_b, (1.0 / t.width as f32, 0.0)),
                    (&t.depth_b, &t.depth_a, (0.0, 1.0 / t.height as f32)),
                ] {
                    (gl.glBindFramebuffer)(FRAMEBUFFER, dst.fbo);
                    (gl.glBindTexture)(TEXTURE_2D, src.tex);
                    (gl.glUniform2f)(dir, d.0, d.1);
                    (gl.glDrawArrays)(TRIANGLES, 0, 3);
                }
            }
        }
    }

    // ----------------------------------------------------------------- trin 5 --
    /// Binder de tre billeder og de tal, begge sammensætnings-tilstande bruger.
    unsafe fn bind_inputs(&self, p: &Params, t: &Targets) {
        let gl = &self.gl;
        let prog = self.composite_prog;
        unsafe {
            let uni = |name: &[u8]| (gl.glGetUniformLocation)(prog, name.as_ptr());
            (gl.glUseProgram)(prog);
            // de tre billeder på hver sin "plads" (texture unit 0, 1, 2)
            for (unit, tex, name) in [(0, t.depth_a.tex, &b"depth_tex\0"[..]), (1, t.thickness.tex, b"thick_tex\0"), (2, t.scene.tex, b"scene_tex\0")] {
                (gl.glActiveTexture)(TEXTURE0 + unit);
                (gl.glBindTexture)(TEXTURE_2D, tex);
                (gl.glUniform1i)(uni(name), unit as i32);
            }
            (gl.glUniformMatrix4fv)(uni(b"proj\0"), 1, 0, p.proj.0.as_ptr());
            (gl.glUniformMatrix4fv)(uni(b"inv_rot\0"), 1, 0, p.view.rotation_inverse().0.as_ptr());
            (gl.glUniform2f)(uni(b"texel\0"), 1.0 / p.width as f32, 1.0 / p.height as f32);
            (gl.glUniform3f)(uni(b"light\0"), p.light.x, p.light.y, p.light.z);
            (gl.glBindVertexArray)(self.empty_vao);
        }
    }

    /// Tegner scenen (himmel, gulv, kasser) til hele vinduet og rydder dybden. Gøres først;
    /// væskerne lægges bagefter oven på, én ad gangen (`composite`).
    pub fn blit_scene(&self, p: &Params) {
        let gl = &self.gl;
        let t = self.targets.as_ref().expect("begin_scene skal kaldes først");
        unsafe {
            (gl.glBindFramebuffer)(FRAMEBUFFER, 0); // 0 = selve vinduet
            (gl.glViewport)(0, 0, p.width, p.height);
            (gl.glDisable)(SCISSOR_TEST);
            (gl.glClearColor)(0.0, 0.0, 0.0, 1.0);
            (gl.glClear)(COLOR_BUFFER_BIT | DEPTH_BUFFER_BIT);
            // dybden skrives altid (vi sætter selv gl_FragDepth), uanset hvad der var før
            (gl.glEnable)(DEPTH_TEST);
            (gl.glDepthFunc)(ALWAYS);
            self.bind_inputs(p, t);
            (gl.glUniform1i)((gl.glGetUniformLocation)(self.composite_prog, b"mode\0".as_ptr()), 0); // 0 = vis scenen
            (gl.glDrawArrays)(TRIANGLES, 0, 3);
            (gl.glActiveTexture)(TEXTURE0);
            (gl.glDepthFunc)(LESS); // tilbage til normalt
        }
    }

    /// Lægger én væske oven på det der allerede er tegnet. Kun væskens egne pixels røres, og
    /// dybdetesten sørger for at en nærmere væske dækker en fjernere. Efterlader væskens dybde
    /// i vinduets dybdebuffer, så linjer tegnet bagefter kan skjules bag den.
    pub fn composite(&self, p: &Params, m: &Material) {
        let gl = &self.gl;
        let t = self.targets.as_ref().expect("begin_scene skal kaldes først");
        let uni = |name: &[u8]| unsafe { (gl.glGetUniformLocation)(self.composite_prog, name.as_ptr()) };
        unsafe {
            (gl.glBindFramebuffer)(FRAMEBUFFER, 0);
            (gl.glViewport)(0, 0, p.width, p.height);
            (gl.glEnable)(DEPTH_TEST);
            (gl.glDepthFunc)(LESS);
            (gl.glEnable)(SCISSOR_TEST);
            (gl.glScissor)(p.rect.0, p.rect.1, p.rect.2, p.rect.3);
            self.bind_inputs(p, t);
            (gl.glUniform1i)(uni(b"mode\0"), 1); // 1 = læg en væske oven på
            // væskens udseende
            (gl.glUniform3f)(uni(b"absorb\0"), m.absorb[0], m.absorb[1], m.absorb[2]);
            (gl.glUniform3f)(uni(b"shallow_col\0"), m.shallow[0], m.shallow[1], m.shallow[2]);
            (gl.glUniform3f)(uni(b"deep_col\0"), m.deep[0], m.deep[1], m.deep[2]);
            (gl.glUniform1f)(uni(b"thick_scale\0"), m.thick_scale);
            (gl.glUniform1f)(uni(b"f0\0"), m.f0);
            (gl.glUniform1f)(uni(b"spec_power\0"), m.spec_power);
            (gl.glUniform1f)(uni(b"spec_strength\0"), m.spec_strength);
            (gl.glUniform1f)(uni(b"foam_amount\0"), m.foam);
            (gl.glDrawArrays)(TRIANGLES, 0, 3);
            (gl.glDisable)(SCISSOR_TEST);
            (gl.glActiveTexture)(TEXTURE0);
        }
    }

    // ------------------------------------------------------ mål og oprydning --
    /// Sørger for at de skjulte billeder har vinduets størrelse (laver dem igen, hvis ikke).
    fn ensure_targets(&mut self, width: i32, height: i32) -> Result<(), String> {
        if let Some(t) = &self.targets {
            if (t.width, t.height) == (width, height) {
                return Ok(());
            }
        }
        self.delete_targets();
        let gl = &self.gl;
        self.targets = Some(Targets {
            width,
            height,
            scene: make_target(gl, width, height, RGBA8, RGBA, UNSIGNED_BYTE, LINEAR, false)?,
            depth_a: make_target(gl, width, height, R32F, RED, FLOAT, NEAREST, true)?,
            depth_b: make_target(gl, width, height, R32F, RED, FLOAT, NEAREST, false)?,
            thickness: make_target(gl, width, height, RG16F, RG, FLOAT, LINEAR, false)?,
        });
        Ok(())
    }

    fn delete_targets(&mut self) {
        if let Some(t) = self.targets.take() {
            for tg in [&t.scene, &t.depth_a, &t.depth_b, &t.thickness] {
                unsafe {
                    (self.gl.glDeleteFramebuffers)(1, &tg.fbo);
                    (self.gl.glDeleteTextures)(1, &tg.tex);
                    if tg.depth != 0 {
                        (self.gl.glDeleteTextures)(1, &tg.depth);
                    }
                }
            }
        }
    }

    /// Frigiver alt på grafikkortet. Kaldes, mens konteksten stadig er aktiv.
    pub fn delete(&mut self) {
        self.delete_targets();
        unsafe {
            for p in [self.background_prog, self.depth_prog, self.thickness_prog, self.blur_prog, self.composite_prog] {
                (self.gl.glDeleteProgram)(p);
            }
            (self.gl.glDeleteVertexArrays)(1, &self.empty_vao);
        }
    }
}

/// Laver et skjult billede: en tekstur (farve) i det ønskede format, evt. med dybdebuffer,
/// sat sammen til et framebuffer man kan tegne i.
#[allow(clippy::too_many_arguments)]
fn make_target(gl: &Gl, w: i32, h: i32, internal: u32, format: u32, ty: u32, filter: u32, with_depth: bool) -> Result<Target, String> {
    unsafe {
        // en tom tekstur (null = ingen startdata) med kanterne "klemt" fast
        let texture = |internal: u32, format: u32, ty: u32, filter: u32| -> u32 {
            let mut tex = 0;
            (gl.glGenTextures)(1, &mut tex);
            (gl.glBindTexture)(TEXTURE_2D, tex);
            (gl.glTexImage2D)(TEXTURE_2D, 0, internal as i32, w, h, 0, format, ty, std::ptr::null::<c_void>());
            (gl.glTexParameteri)(TEXTURE_2D, TEXTURE_MIN_FILTER, filter as i32);
            (gl.glTexParameteri)(TEXTURE_2D, TEXTURE_MAG_FILTER, filter as i32);
            (gl.glTexParameteri)(TEXTURE_2D, TEXTURE_WRAP_S, CLAMP_TO_EDGE as i32);
            (gl.glTexParameteri)(TEXTURE_2D, TEXTURE_WRAP_T, CLAMP_TO_EDGE as i32);
            tex
        };
        let tex = texture(internal, format, ty, filter);
        let depth = if with_depth { texture(DEPTH_COMPONENT24, DEPTH_COMPONENT, FLOAT, NEAREST) } else { 0 };

        // framebuffer: sæt teksturerne på som det der tegnes i
        let mut fbo = 0;
        (gl.glGenFramebuffers)(1, &mut fbo);
        (gl.glBindFramebuffer)(FRAMEBUFFER, fbo);
        (gl.glFramebufferTexture2D)(FRAMEBUFFER, COLOR_ATTACHMENT0, TEXTURE_2D, tex, 0);
        if with_depth {
            (gl.glFramebufferTexture2D)(FRAMEBUFFER, DEPTH_ATTACHMENT, TEXTURE_2D, depth, 0);
        }
        if (gl.glCheckFramebufferStatus)(FRAMEBUFFER) != FRAMEBUFFER_COMPLETE {
            return Err("Grafikkortet kan ikke tegne til de billedformater, vandet kræver.".into());
        }
        Ok(Target { fbo, tex, depth })
    }
}
