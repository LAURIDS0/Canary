//! TEGNING: shadere og selve tegningen af væsker, sand og scenen med OpenGL.
//!
//! To visninger (V skifter): glat vandoverflade (se render/water.rs) eller enkelte kugler.
//!
//! Kugle-visningen: hver væskepartikel tegnes som ét "punkt", som vertex-shaderen gør til en firkant af
//! passende størrelse, og som fragment-shaderen former og belyser som en kugle (med
//! dybdekorrektion, så kuglerne overlapper rigtigt). Boksen og gulvet er almindelige linjer.

use std::ffi::c_void;

use crate::engine::base::gl::*;
use crate::engine::worlds::granular::GrainLook;
use crate::engine::worlds::liquids::Material;
use crate::engine::base::math::{Mat4, Vec3};
mod water;
pub mod text;

use self::water::{Params as WaterParams, Water};

/// Kuglernes radius som andel af afstanden mellem partiklerne. Lidt over en halv, så de
/// overlapper og ligner en sammenhængende væske i stedet for perler.
const RADIUS_FACTOR: f32 = 0.62;
/// Kuglernes radius, når de bliver til glat vand (lidt større, så de smelter sammen).
const WATER_RADIUS_FACTOR: f32 = 0.75;
/// Retningen lyset kommer fra (i verdenen).
const LIGHT: Vec3 = Vec3::new(0.4, 0.8, 0.5);

// ------------------------------------------------------------------------ shadere --
/// Vertex-shader til partiklerne: placerer punktet og vælger dets størrelse på skærmen.
pub(super) const PARTICLE_VS: &str = "#version 330 core
layout(location = 0) in vec3 pos;      // partiklens position i verden
layout(location = 1) in float speed;   // partiklens fart
layout(location = 2) in float foam;    // hvor skummende partiklen er (0..1)
layout(location = 3) in float support; // naboer: 0 = alene i luften (sprøjt), 1 = dybt i vandet
uniform mat4 view;
uniform mat4 proj;
uniform float radius;                  // kuglens radius i verden
uniform float scale;                   // pixels pr. verdensenhed på afstand 1
out float v_speed;
out float v_foam;
out float v_radius;                    // partiklens radius: sprøjt tegnes som små dråber
out float v_id;                        // partiklens nummer (varierer sandets farve)
out vec3 v_view;                       // partiklens position set fra kameraet
void main() {
    vec4 vp = view * vec4(pos, 1.0);
    v_view = vp.xyz;
    v_speed = speed;
    v_foam = foam;
    v_id = float(gl_VertexID);
    v_radius = radius * mix(0.35, 1.0, smoothstep(0.05, 0.6, support));
    gl_Position = proj * vp;
    // størrelsen i pixels: jo længere væk, jo mindre (perspektiv)
    gl_PointSize = max(2.0, 2.0 * v_radius * scale / -vp.z);
}
";

/// Fragment-shader til partiklerne: former punktet som en kugle og belyser den.
const PARTICLE_FS: &str = "#version 330 core
in float v_speed;
in vec3 v_view;
uniform mat4 proj;
in float v_radius;
uniform vec3 light;                    // lysets retning set fra kameraet
uniform vec3 deep_color;               // væskens farve i tykt lag ...
uniform vec3 shallow_color;            // ... og i tyndt lag (til kugle-visningen)
out vec4 color;
void main() {
    // punktets koordinater -1..1; uden for cirklen er der ingen kugle
    vec2 p = gl_PointCoord * 2.0 - 1.0;
    p.y = -p.y;
    float r2 = dot(p, p);
    if (r2 > 1.0) discard;
    // kuglens overflade-retning, og dens dybde (så kugler foran dækker dem bagved)
    vec3 n = vec3(p, sqrt(1.0 - r2));
    vec4 clip = proj * vec4(v_view + n * v_radius, 1.0);
    gl_FragDepth = (clip.z / clip.w) * 0.5 + 0.5;
    // belysning: diffust + glans + kantlys (fresnel)
    vec3 L = normalize(light);
    float diff = max(dot(n, L), 0.0);
    float spec = pow(max(dot(n, normalize(L + vec3(0.0, 0.0, 1.0))), 0.0), 60.0);
    float fres = pow(1.0 - n.z, 3.0);
    // dybt blåt vand der bliver lysere og til sidst hvidt skum, når det bevæger sig hurtigt
    vec3 deep = deep_color;
    vec3 shallow = shallow_color;
    vec3 base = mix(deep, shallow, clamp(v_speed * 0.35, 0.0, 1.0));
    vec3 c = base * (0.35 + 0.65 * diff) + vec3(0.9) * spec * 0.7 + vec3(0.45, 0.65, 0.9) * fres * 0.5;
    c = mix(c, vec3(0.92, 0.96, 1.0), smoothstep(2.5, 5.5, v_speed) * 0.6);
    color = vec4(c, 1.0);
}
";

/// Sandkornene: små kugler i varierende sandfarver, med enkelte mørke korn, belyst så de får
/// form. Bruger samme vertex-shader som vandpartiklerne.
const SAND_FS: &str = "#version 330 core
in float v_id;
in float v_radius;
in vec3 v_view;
uniform mat4 proj;
uniform vec3 light;
uniform vec3 color_a;                   // kornenes to grundfarver ...
uniform vec3 color_b;
uniform vec3 dark_color;                // ... og farven på de mørke korn
uniform float dark_fraction;            // hvor stor en andel der er mørke
uniform float spec_amount;              // hvor blanke kornene er
out vec4 color;
void main() {
    vec2 p = gl_PointCoord * 2.0 - 1.0;
    p.y = -p.y;
    float r2 = dot(p, p);
    if (r2 > 1.0) discard;
    vec3 n = vec3(p, sqrt(1.0 - r2));
    vec4 clip = proj * vec4(v_view + n * v_radius, 1.0);
    gl_FragDepth = (clip.z / clip.w) * 0.5 + 0.5;
    // hvert korn får sin egen nuance ud fra sit nummer; enkelte korn er mørke
    float h = fract(sin(v_id * 12.9898) * 43758.5453);
    float h2 = fract(sin(v_id * 78.233) * 12345.678);
    vec3 sand = mix(color_a, color_b, h);
    sand = mix(sand, dark_color, step(1.0 - dark_fraction, h2) * 0.8);
    float diff = max(dot(n, normalize(light)), 0.0);
    float ao = 0.7 + 0.3 * n.z;                    // kornets kanter er lidt mørkere (skygge mellem korn)
    vec3 L = normalize(light);
    float spec = pow(max(dot(n, normalize(L + vec3(0.0, 0.0, 1.0))), 0.0), 40.0) * spec_amount;   // blanke korn
    color = vec4(sand * (0.42 + 0.72 * diff) * ao + vec3(spec), 1.0);
}
";

/// Gulvet: et flisegulv (så man kan se, hvordan vandet bryder lyset) der falmer ud i dis.
const FLOOR_VS: &str = "#version 330 core
layout(location = 0) in vec3 pos;
uniform mat4 mvp;
out vec3 v_world;
void main() {
    v_world = pos;
    gl_Position = mvp * vec4(pos, 1.0);
}
";
const FLOOR_FS: &str = "#version 330 core
in vec3 v_world;
uniform vec3 center;     // midten af boksen (til at måle afstand fra)
out vec4 color;
void main() {
    vec2 q = v_world.xz * 4.0;                         // fliser på 1/4 meter
    float checker = mod(floor(q.x) + floor(q.y), 2.0);
    vec3 tile = mix(vec3(0.84, 0.86, 0.88), vec3(0.56, 0.62, 0.69), checker);
    vec2 f = abs(fract(q) - 0.5);                      // fuger mellem fliserne
    tile = mix(tile, vec3(0.34, 0.39, 0.46), smoothstep(0.46, 0.5, max(f.x, f.y)) * 0.6);
    float fog = smoothstep(3.0, 30.0, length(v_world.xz - center.xz));   // helt dis ved 30 m
    color = vec4(mix(tile, vec3(0.62, 0.74, 0.88), fog), 1.0);   // horisontens farve
}
";

/// Vertex- og fragment-shader til linjer (boks og gulv): én farve, ingen belysning.
const LINE_VS: &str = "#version 330 core
layout(location = 0) in vec3 pos;
uniform mat4 mvp;
void main() { gl_Position = mvp * vec4(pos, 1.0); }
";
const LINE_FS: &str = "#version 330 core
uniform vec3 tint;
out vec4 color;
void main() { color = vec4(tint, 1.0); }
";

// ---------------------------------------------------------------------- tegneren --
/// Én væske klar til tegning: hvor dens partikler ligger på grafikkortet, hvordan den ser ud,
/// og hvilken kasse den er i (kassen afgrænser, hvor på skærmen væsken kan være).
pub struct LiquidDraw<'a> {
    /// Vertex-array over partiklerne (fra `Renderer::make_vao`) og antallet.
    pub vao: u32,
    pub count: usize,
    /// Afstanden mellem partiklerne (kuglernes størrelse følger den).
    pub spacing: f32,
    pub material: &'a Material,
    /// Kassens to modsatte hjørner i verden.
    pub lo: Vec3,
    pub hi: Vec3,
}

/// Én beholder med korn klar til tegning.
pub struct SandDraw<'a> {
    pub vao: u32,
    pub count: usize,
    /// Kornenes tegne-radius i verden, og hvordan de ser ud.
    pub radius: f32,
    pub look: &'a GrainLook,
}

/// Det statiske i én verden (kasserne og gulvet), som ligger i den fælles linje-buffer.
struct WorldGeom {
    /// Hvor kassernes kanter ligger i bufferen, og hvor mange hjørner de er.
    edges_first: i32,
    edges_count: i32,
    /// Hvor de to trekanter der er gulvet ligger, og midten af verden (gulvet falmer ud herfra).
    floor_first: i32,
    center: Vec3,
}

/// Alt der skal bruges til at tegne: shader-programmer og buffere på grafikkortet.
pub struct Renderer {
    gl: Gl,
    /// Enkelte kugler (V-visningen), sandkorn, flisegulv og linjer (kassernes kanter).
    particle_prog: u32,
    sand_prog: u32,
    floor_prog: u32,
    line_prog: u32,
    line_vao: u32,
    line_vbo: u32,
    worlds: Vec<WorldGeom>,
    /// Den glatte væskeoverflade (trin for trin, se render/water.rs).
    water: Water,
    /// true = glat væskeoverflade, false = enkelte kugler (V skifter).
    pub surface: bool,
}

impl Renderer {
    /// Bygger shaderne og bufferne. `worlds` er verdenerne, hver som en liste af kasser
    /// (hjørne, størrelse); der tegnes kanter på hver kasse og et gulv under hver verden.
    pub fn new(gl: Gl, worlds: &[Vec<(Vec3, Vec3)>]) -> Result<Renderer, String> {
        let particle_prog = compile_program(&gl, PARTICLE_VS, PARTICLE_FS)?;
        let line_prog = compile_program(&gl, LINE_VS, LINE_FS)?;
        let floor_prog = compile_program(&gl, FLOOR_VS, FLOOR_FS)?;
        let sand_prog = compile_program(&gl, PARTICLE_VS, SAND_FS)?;
        let mut r = Renderer {
            gl,
            particle_prog,
            sand_prog,
            floor_prog,
            line_prog,
            line_vao: 0,
            line_vbo: 0,
            worlds: Vec::new(),
            water: Water::new(gl)?,
            surface: true,
        };
        unsafe {
            let gl = &r.gl;

            // linje-bufferen: kassernes kanter og de to trekanter der er gulvet. Laves én gang.
            let mut lines: Vec<f32> = Vec::new();
            // ét linjestykke = to hjørner (6 tal)
            fn seg(lines: &mut Vec<f32>, a: Vec3, b: Vec3) {
                lines.extend_from_slice(&[a.x, a.y, a.z, b.x, b.y, b.z]);
            }
            let mut bounds = Vec::new(); // hver verdens udstrækning (til gulvet)
            for boxes in worlds {
                let first = (lines.len() / 3) as i32;
                let (mut lo, mut hi) = (Vec3::new(f32::MAX, 0.0, f32::MAX), Vec3::new(f32::MIN, 0.0, f32::MIN));
                // kasserne: 12 kanter hver (bund, top og de fire lodrette)
                for &(o, s) in boxes {
                    let c = |x: f32, y: f32, z: f32| o + Vec3::new(x * s.x, y * s.y, z * s.z);
                    for (a, b) in [
                        (c(0., 0., 0.), c(1., 0., 0.)), (c(1., 0., 0.), c(1., 0., 1.)), (c(1., 0., 1.), c(0., 0., 1.)), (c(0., 0., 1.), c(0., 0., 0.)),
                        (c(0., 1., 0.), c(1., 1., 0.)), (c(1., 1., 0.), c(1., 1., 1.)), (c(1., 1., 1.), c(0., 1., 1.)), (c(0., 1., 1.), c(0., 1., 0.)),
                        (c(0., 0., 0.), c(0., 1., 0.)), (c(1., 0., 0.), c(1., 1., 0.)), (c(1., 0., 1.), c(1., 1., 1.)), (c(0., 0., 1.), c(0., 1., 1.)),
                    ] {
                        seg(&mut lines, a, b);
                    }
                    lo = Vec3::new(lo.x.min(o.x), 0.0, lo.z.min(o.z));
                    hi = Vec3::new(hi.x.max(o.x + s.x), 0.0, hi.z.max(o.z + s.z));
                }
                r.worlds.push(WorldGeom {
                    edges_first: first,
                    edges_count: (lines.len() / 3) as i32 - first,
                    floor_first: 0,
                    center: (lo + hi) * 0.5,
                });
                bounds.push((lo, hi));
            }
            // gulvet: to trekanter pr. verden, 60 meter ud til hver side (flisegulvet falmer ud i dis)
            let (yf, ext) = (-0.001, 60.0);
            for (w, (lo, hi)) in bounds.iter().enumerate() {
                r.worlds[w].floor_first = (lines.len() / 3) as i32;
                let (a, b, cc, d) = (
                    Vec3::new(lo.x - ext, yf, lo.z - ext),
                    Vec3::new(hi.x + ext, yf, lo.z - ext),
                    Vec3::new(hi.x + ext, yf, hi.z + ext),
                    Vec3::new(lo.x - ext, yf, hi.z + ext),
                );
                for v in [a, b, cc, a, cc, d] {
                    lines.extend_from_slice(&[v.x, v.y, v.z]);
                }
            }

            (gl.glGenVertexArrays)(1, &mut r.line_vao);
            (gl.glGenBuffers)(1, &mut r.line_vbo);
            (gl.glBindVertexArray)(r.line_vao);
            (gl.glBindBuffer)(ARRAY_BUFFER, r.line_vbo);
            (gl.glBufferData)(ARRAY_BUFFER, (lines.len() * 4) as isize, lines.as_ptr() as *const c_void, STATIC_DRAW);
            (gl.glVertexAttribPointer)(0, 3, FLOAT, 0, 12, std::ptr::null());
            (gl.glEnableVertexAttribArray)(0);

            (gl.glEnable)(DEPTH_TEST);
            (gl.glEnable)(PROGRAM_POINT_SIZE); // lader vertex-shaderen bestemme punktstørrelsen
        }
        Ok(r)
    }

    /// Sætter partiklernes vertex-egenskaber op for den bufferen der er bundet nu: position
    /// (3 tal), fart, skum og støtte, 6 tal (24 bytes) pr. partikel.
    unsafe fn setup_attributes(gl: &Gl) {
        unsafe {
            (gl.glVertexAttribPointer)(0, 3, FLOAT, 0, 24, std::ptr::null()); // position
            (gl.glEnableVertexAttribArray)(0);
            (gl.glVertexAttribPointer)(1, 1, FLOAT, 0, 24, 12 as *const c_void); // fart (efter 12 bytes)
            (gl.glEnableVertexAttribArray)(1);
            (gl.glVertexAttribPointer)(2, 1, FLOAT, 0, 24, 16 as *const c_void); // skum (efter 16 bytes)
            (gl.glEnableVertexAttribArray)(2);
            (gl.glVertexAttribPointer)(3, 1, FLOAT, 0, 24, 20 as *const c_void); // støtte (efter 20 bytes)
            (gl.glEnableVertexAttribArray)(3);
        }
    }

    /// Laver et vertex-array, så tegningen kan læse partikler direkte fra en buffer på
    /// grafikkortet (en simulations `render_buffer`). Returnerer arrayets nummer.
    pub fn make_vao(&self, buffer: u32) -> u32 {
        let gl = &self.gl;
        let mut vao = 0;
        unsafe {
            (gl.glGenVertexArrays)(1, &mut vao);
            (gl.glBindVertexArray)(vao);
            (gl.glBindBuffer)(ARRAY_BUFFER, buffer);
            Self::setup_attributes(gl);
        }
        vao
    }

    /// Skifter mellem glat væskeoverflade og enkelte kugler.
    pub fn toggle_surface(&mut self) {
        self.surface = !self.surface;
    }

    /// Tegner et billede af verden nummer `world` med de givne væsker og evt. sand.
    pub fn draw(
        &mut self,
        width: i32,
        height: i32,
        view: &Mat4,
        proj: &Mat4,
        world: usize,
        liquids: &[LiquidDraw],
        grains: &[SandDraw],
    ) -> Result<(), String> {
        let gl = self.gl;
        let mvp = proj.mul(view);
        // pixels pr. verdensenhed på afstand 1: projektionens "zoom" gange halve vinduets højde
        let scale = proj.0[5] * height as f32 * 0.5;
        let light = view.transform_dir(LIGHT.normalized());

        if self.surface {
            // --- glat væske: scene -> (for hver væske: dybde -> tykkelse -> udglatning -> sammensætning) ---
            self.water.begin_scene(width, height, view, proj)?; // binder scene-billedet og tegner himlen
            unsafe { (gl.glDisable)(DEPTH_TEST) };
            self.draw_world(&mvp, world, true, true); // gulv og kasser ind i scene-billedet
            let base = WaterParams { width, height, view: *view, proj: *proj, radius: 0.0, scale, light, rect: (0, 0, width, height) };
            self.water.blit_scene(&base); // scenen til vinduet; nu lægges væskerne oven på
            for l in liquids {
                // arbejdet afgrænses til det område af skærmen, kassen optager
                let p = WaterParams { radius: l.spacing * WATER_RADIUS_FACTOR, rect: screen_rect(&mvp, l.lo, l.hi, width, height), ..base };
                self.water.fluid(&p, l.vao, l.count as i32);
                self.water.composite(&p, l.material);
            }
            unsafe { (gl.glEnable)(DEPTH_TEST) };
            self.draw_sand(grains, view, proj, scale, light); // sandet (har ikke brug for at ses gennem væsken)
            self.draw_world(&mvp, world, false, true); // kasserne igen, skarpe foran væsken og skjult bag den
        } else {
            // --- enkelte kugler, farvet efter væskens farver ---
            unsafe {
                (gl.glBindFramebuffer)(FRAMEBUFFER, 0);
                (gl.glViewport)(0, 0, width, height);
                (gl.glClearColor)(0.45, 0.58, 0.78, 1.0);
                (gl.glClear)(COLOR_BUFFER_BIT | DEPTH_BUFFER_BIT);
                (gl.glEnable)(DEPTH_TEST);
            }
            self.draw_world(&mvp, world, true, true);
            let p = self.particle_prog;
            for l in liquids {
                unsafe {
                    (gl.glUseProgram)(p);
                    (gl.glUniformMatrix4fv)(self.uniform(p, b"view\0"), 1, 0, view.0.as_ptr());
                    (gl.glUniformMatrix4fv)(self.uniform(p, b"proj\0"), 1, 0, proj.0.as_ptr());
                    (gl.glUniform1f)(self.uniform(p, b"radius\0"), l.spacing * RADIUS_FACTOR);
                    (gl.glUniform1f)(self.uniform(p, b"scale\0"), scale);
                    (gl.glUniform3f)(self.uniform(p, b"light\0"), light.x, light.y, light.z);
                    let (d, s) = (l.material.deep, l.material.shallow);
                    (gl.glUniform3f)(self.uniform(p, b"deep_color\0"), d[0], d[1], d[2]);
                    (gl.glUniform3f)(self.uniform(p, b"shallow_color\0"), s[0], s[1], s[2]);
                    (gl.glBindVertexArray)(l.vao);
                    (gl.glDrawArrays)(POINTS, 0, l.count as i32);
                }
            }
            self.draw_sand(grains, view, proj, scale, light);
        }
        Ok(())
    }

    /// Tegner kornene i alle beholdere (hver med sit udseende), med dybdetest mod det der allerede er tegnet.
    fn draw_sand(&self, grains: &[SandDraw], view: &Mat4, proj: &Mat4, scale: f32, light: Vec3) {
        let gl = &self.gl;
        let p = self.sand_prog;
        for s in grains {
            unsafe {
                (gl.glUseProgram)(p);
                (gl.glUniformMatrix4fv)(self.uniform(p, b"view\0"), 1, 0, view.0.as_ptr());
                (gl.glUniformMatrix4fv)(self.uniform(p, b"proj\0"), 1, 0, proj.0.as_ptr());
                (gl.glUniform1f)(self.uniform(p, b"radius\0"), s.radius);
                (gl.glUniform1f)(self.uniform(p, b"scale\0"), scale);
                (gl.glUniform3f)(self.uniform(p, b"light\0"), light.x, light.y, light.z);
                let l = s.look;
                (gl.glUniform3f)(self.uniform(p, b"color_a\0"), l.colors[0][0], l.colors[0][1], l.colors[0][2]);
                (gl.glUniform3f)(self.uniform(p, b"color_b\0"), l.colors[1][0], l.colors[1][1], l.colors[1][2]);
                (gl.glUniform3f)(self.uniform(p, b"dark_color\0"), l.dark[0], l.dark[1], l.dark[2]);
                (gl.glUniform1f)(self.uniform(p, b"dark_fraction\0"), l.dark_fraction);
                (gl.glUniform1f)(self.uniform(p, b"spec_amount\0"), l.spec);
                (gl.glBindVertexArray)(s.vao);
                (gl.glDrawArrays)(POINTS, 0, s.count as i32);
            }
        }
    }

    /// Tegner det statiske i verden nummer `world`: flisegulvet (`floor`) og/eller kassernes kanter (`edges`).
    fn draw_world(&self, mvp: &Mat4, world: usize, floor: bool, edges: bool) {
        let gl = &self.gl;
        let w = &self.worlds[world];
        unsafe {
            (gl.glBindVertexArray)(self.line_vao);
            if floor {
                (gl.glUseProgram)(self.floor_prog);
                (gl.glUniformMatrix4fv)(self.uniform(self.floor_prog, b"mvp\0"), 1, 0, mvp.0.as_ptr());
                (gl.glUniform3f)(self.uniform(self.floor_prog, b"center\0"), w.center.x, w.center.y, w.center.z);
                (gl.glDrawArrays)(TRIANGLES, w.floor_first, 6);
            }
            if edges {
                (gl.glUseProgram)(self.line_prog);
                (gl.glUniformMatrix4fv)(self.uniform(self.line_prog, b"mvp\0"), 1, 0, mvp.0.as_ptr());
                (gl.glUniform3f)(self.uniform(self.line_prog, b"tint\0"), 0.14, 0.22, 0.32); // kasserne: mørk streg
                (gl.glDrawArrays)(LINES, w.edges_first, w.edges_count);
            }
        }
    }

    /// Finder en uniform-variabel i et shader-program ved navn (med nul i enden).
    fn uniform(&self, program: u32, name: &[u8]) -> i32 {
        unsafe { (self.gl.glGetUniformLocation)(program, name.as_ptr()) }
    }

    /// Frigiver alt på grafikkortet. Kaldes, mens konteksten stadig er aktiv.
    pub fn delete(&mut self) {
        self.water.delete();
        let gl = &self.gl;
        unsafe {
            (gl.glDeleteBuffers)(1, &self.line_vbo);
            (gl.glDeleteVertexArrays)(1, &self.line_vao);
            for p in [self.particle_prog, self.sand_prog, self.floor_prog, self.line_prog] {
                (gl.glDeleteProgram)(p);
            }
        }
    }
}

/// Det rektangel af skærmen (x, y, bredde, højde i pixels, nulpunkt nederst til venstre), som en
/// kasse optager, med lidt luft rundt om (til udglatningens rækkevidde og punkternes størrelse).
/// Er kassen delvist bag kameraet, bruges hele skærmen.
fn screen_rect(mvp: &Mat4, lo: Vec3, hi: Vec3, width: i32, height: i32) -> (i32, i32, i32, i32) {
    let m = &mvp.0;
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for i in 0..8 {
        // et af kassens 8 hjørner
        let (x, y, z) = (if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
        let w = m[3] * x + m[7] * y + m[11] * z + m[15];
        if w < 0.05 {
            return (0, 0, width, height); // for tæt på kameraet til at regne en afgrænsning ud
        }
        let nx = (m[0] * x + m[4] * y + m[8] * z + m[12]) / w;
        let ny = (m[1] * x + m[5] * y + m[9] * z + m[13]) / w;
        let (px, py) = ((nx * 0.5 + 0.5) * width as f32, (ny * 0.5 + 0.5) * height as f32);
        x0 = x0.min(px);
        y0 = y0.min(py);
        x1 = x1.max(px);
        y1 = y1.max(py);
    }
    let pad = 48.0; // mere end udglatningens største rækkevidde (28 pixels)
    let (x0, y0) = ((x0 - pad).max(0.0), (y0 - pad).max(0.0));
    let (x1, y1) = ((x1 + pad).min(width as f32), (y1 + pad).min(height as f32));
    (x0 as i32, y0 as i32, ((x1 - x0).max(1.0)) as i32, ((y1 - y0).max(1.0)) as i32)
}
