//! MOTOREN: 3D-delen af Canary, som programmet `canary-sim` åbner med det samme.
//!
//! Motoren er tænkt som noget vi bygger videre på sammen med spillet. Lige nu kan den simulere
//! væsker og granulære materialer helt på grafikkortet og tegne dem realistisk, i to verdener
//! du kan skifte imellem.
//!
//! # Mappestruktur
//! ```text
//! engine/
//! ├── mod.rs              denne fil: `Engine` samler det hele (verdener, kameraer, input)
//! ├── base/               grundlaget alt andet bygger på
//! │   ├── gl.rs             OpenGL 4.3 direkte fra Windows (kontekst, funktioner, shadere)
//! │   └── math.rs           Vec3 og Mat4
//! ├── sim/                simulationerne (fysikken)
//! │   ├── fluid_gpu.rs      væsker som compute shadere (Position Based Fluids)
//! │   ├── granular_gpu.rs   sand, jord, grus ... som compute shadere (kontakt, friktion, klæbrighed)
//! │   └── fluid_cpu.rs      den samme væskemetode på CPU'en (til læsning og tests)
//! ├── render/             tegningen
//! │   ├── mod.rs            gulv, kasser, kugle-visning og styring af tegningen
//! │   └── water.rs          den glatte væskeoverflade (flere skjulte billeder og shadere)
//! └── worlds/             hvad der findes: tabeller over materialer og hvor beholderne står
//!     ├── mod.rs            verdenernes numre
//!     ├── liquids.rs        væskeverdenen: vand, mælk, olie, rå olie, honning, kviksølv
//!     └── granular.rs       kornverdenen: sand, jord, grus, sne, ler, salt, ris, kaffe
//! ```
//!
//! # Styring
//! Træk med venstre musetast for at dreje, og brug musehjulet til at zoome.
//!   * **R** genindlæser simulationerne (starter forfra)
//!   * **F** skifter mellem væskeverdenen og kornverdenen (1 og 2 vælger direkte)
//!   * **E** viser partiklerne (som enkelte kugler) i stedet for den glatte væske
//!
//! Kun den verden du ser, simuleres. Hver beholder har et engelsk navneskilt, der svæver over den
//! (se `render/text.rs`). Der er ingen tekst fast på skærmen.

pub(crate) mod base;
mod render;
pub(crate) mod sim;
mod worlds;

use std::time::Instant;

use self::base::gl::GlContext;
use self::base::math::{Mat4, Vec3};
use self::render::text::{Label, Text};
use self::render::{LiquidDraw, Renderer, SandDraw};
use self::sim::fluid_gpu::GpuFluid;
use self::sim::granular_gpu::GpuGranular;
use self::worlds::granular::{self, GranularType, MATERIALS};
use self::worlds::liquids::{self, container_origin, LiquidType, CONTAINER, LIQUIDS, LIQUID_SPACING};
use self::worlds::{WORLD_COUNT, WORLD_GRANULAR, WORLD_LIQUIDS};

/// Et kamera der kredser om et punkt: musen drejer det, hjulet zoomer.
struct Camera {
    /// Punktet kameraet kigger på og kredser om.
    target: Vec3,
    /// Vandret og lodret vinkel (radianer) og afstand til målet.
    yaw: f32,
    pitch: f32,
    distance: f32,
}

impl Camera {
    /// Et kamera der ser skråt ned på `target` fra `distance` meters afstand.
    fn around(target: Vec3, distance: f32) -> Camera {
        Camera { target, yaw: 0.5, pitch: 0.5, distance }
    }

    /// Kameraets position i verden ud fra vinklerne (kugle-koordinater om målet).
    fn eye(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.target + Vec3::new(cp * sy, sp, cp * cy) * self.distance
    }

    /// Kamera-matricen (verden -> set fra kameraet).
    fn view(&self) -> Mat4 {
        Mat4::look_at(self.eye(), self.target, Vec3::new(0.0, 1.0, 0.0))
    }
}

/// En væskebeholder: hvilken væskesort, dens simulation og hvor den står.
struct LiquidContainer {
    kind: &'static LiquidType,
    sim: GpuFluid,
    /// Vertex-array til tegningen (læser direkte fra simulationens buffer).
    vao: u32,
    origin: Vec3,
}

/// En beholder med korn: hvilket materiale, dets simulation og hvor den står.
struct GrainContainer {
    kind: &'static GranularType,
    sim: GpuGranular,
    vao: u32,
}

/// Hele 3D-motoren: kontekst, verdener, kameraer og tegner.
pub struct Engine {
    // `renderer` skal ligge før `ctx`: den frigives, mens konteksten stadig findes
    renderer: Renderer,
    ctx: GlContext,
    /// Verden der ses nu, og et kamera til hver verden.
    world: usize,
    cameras: [Camera; WORLD_COUNT],
    /// Væskeverdenens beholdere og kornverdenens beholdere.
    liquids: Vec<LiquidContainer>,
    grains: Vec<GrainContainer>,
    /// Tekst: et navneskilt over hver beholder (samme rækkefølge som beholderne).
    text: Text,
    liquid_labels: Vec<Label>,
    grain_labels: Vec<Label>,
    /// Musens sidste position, mens venstre knap er nede (None = knappen er oppe).
    drag: Option<(i32, i32)>,
    /// Til at vise billeder i sekundet i vinduets titel.
    fps_since: Instant,
    fps_frames: u32,
}

impl Engine {
    /// Starter motoren i vinduet, som `dc` (tegnekontekst) hører til. Kræver et grafikkort med
    /// OpenGL 4.3, fordi al simulation kører på grafikkortet.
    pub fn new(dc: isize) -> Result<Engine, String> {
        let ctx = GlContext::create(dc)?;
        let c = ctx.gl43.ok_or_else(|| "Motoren kræver et grafikkort med OpenGL 4.3 (compute shadere).".to_string())?;

        // kasserne i hver verden (til kanter og gulv); rækkefølgen er verdenernes numre
        let renderer = Renderer::new(ctx.gl, &[liquids::boxes(), granular::boxes()])?;

        // væskeverdenen: en simulation pr. beholder, hver med sin viskositet
        let mut liquid_containers = Vec::new();
        for (i, kind) in LIQUIDS.iter().enumerate() {
            let origin = container_origin(i);
            let sim = GpuFluid::new(ctx.gl, c, CONTAINER, origin, LIQUID_SPACING, kind.viscosity)?;
            let vao = renderer.make_vao(sim.render_buffer());
            liquid_containers.push(LiquidContainer { kind, sim, vao, origin });
        }
        // kornverdenen: en simulation pr. materiale, hver med sine egenskaber
        let mut grain_containers = Vec::new();
        for (i, kind) in MATERIALS.iter().enumerate() {
            let sim = GpuGranular::new(ctx.gl, c, granular::CONTAINER, granular::container_origin(i), &kind.params())?;
            let vao = renderer.make_vao(sim.render_buffer());
            grain_containers.push(GrainContainer { kind, sim, vao });
        }

        // tekst: et navneskilt til hver beholder
        let text = Text::new(ctx.gl)?;
        let liquid_labels = LIQUIDS.iter().map(|k| text.make_label(k.name, 56)).collect();
        let grain_labels = MATERIALS.iter().map(|k| text.make_label(k.name, 56)).collect();

        Ok(Engine {
            renderer,
            ctx,
            world: WORLD_LIQUIDS,
            cameras: [Camera::around(liquids::center(), 4.2), Camera::around(granular::center(), 4.6)],
            liquids: liquid_containers,
            grains: grain_containers,
            text,
            liquid_labels,
            grain_labels,
            drag: None,
            fps_since: Instant::now(),
            fps_frames: 0,
        })
    }

    /// Simulerer og tegner ét billede i et vindue på `width` x `height` pixels. Returnerer en
    /// ny titel til vinduet, ca. hvert halve sekund (med verden, partikler og billeder i sekundet).
    pub fn frame(&mut self, width: i32, height: i32) -> Result<Option<String>, String> {
        if width <= 0 || height <= 0 {
            return Ok(None); // minimeret
        }
        // 1) flyt det der ses (den anden verden står stille)
        match self.world {
            WORLD_LIQUIDS => self.liquids.iter().for_each(|c| c.sim.step()),
            _ => self.grains.iter().for_each(|c| c.sim.step()),
        }

        // 2) tegn
        let proj = Mat4::perspective(50f32.to_radians(), width as f32 / height as f32, 0.05, 150.0);
        let view = self.cameras[self.world].view();
        let liquid_draws: Vec<LiquidDraw> = if self.world == WORLD_LIQUIDS {
            self.liquids
                .iter()
                .map(|c| LiquidDraw {
                    vao: c.vao,
                    count: c.sim.len(),
                    spacing: LIQUID_SPACING,
                    material: &c.kind.material,
                    lo: c.origin,
                    hi: c.origin + CONTAINER,
                })
                .collect()
        } else {
            Vec::new()
        };
        let grain_draws: Vec<SandDraw> = if self.world == WORLD_GRANULAR {
            self.grains
                .iter()
                .map(|g| SandDraw { vao: g.vao, count: g.sim.len(), radius: g.sim.radius() * 1.04, look: &g.kind.look })
                .collect()
        } else {
            Vec::new()
        };
        self.renderer.draw(width, height, &view, &proj, self.world, &liquid_draws, &grain_draws)?;
        self.draw_text(&view, &proj);
        self.ctx.swap();

        // 3) tæl billeder; giv en ny titel ca. hvert halve sekund
        self.fps_frames += 1;
        let secs = self.fps_since.elapsed().as_secs_f64();
        if secs >= 0.5 {
            let fps = self.fps_frames as f64 / secs;
            let title = if self.world == WORLD_LIQUIDS {
                let total: usize = self.liquids.iter().map(|c| c.sim.len()).sum();
                let names: Vec<&str> = self.liquids.iter().map(|c| c.kind.name).collect();
                format!("Canary Sim - Væsker: {} partikler ({}) - {:.0} billeder/s", total, names.join(" | "), fps)
            } else {
                let total: usize = self.grains.iter().map(|c| c.sim.len()).sum();
                let names: Vec<&str> = self.grains.iter().map(|c| c.kind.name).collect();
                format!("Canary Sim - Korn: {} korn ({}) - {:.0} billeder/s", total, names.join(" | "), fps)
            };
            self.fps_since = Instant::now();
            self.fps_frames = 0;
            return Ok(Some(title));
        }
        Ok(None)
    }

    /// Tegner navneskiltene oven på billedet: ét midt over hver beholder i den verden der ses,
    /// lidt over kassens top.
    fn draw_text(&self, view: &Mat4, proj: &Mat4) {
        const LABEL_HEIGHT: f32 = 0.15;
        if self.world == WORLD_LIQUIDS {
            for (c, label) in self.liquids.iter().zip(&self.liquid_labels) {
                let top = c.origin + Vec3::new(CONTAINER.x * 0.5, CONTAINER.y + 0.05, CONTAINER.z * 0.5);
                self.text.draw_world(label, view, proj, top, LABEL_HEIGHT);
            }
        } else {
            for (i, label) in self.grain_labels.iter().enumerate() {
                let top = granular::container_origin(i) + Vec3::new(granular::CONTAINER.x * 0.5, granular::CONTAINER.y + 0.05, granular::CONTAINER.z * 0.5);
                self.text.draw_world(label, view, proj, top, LABEL_HEIGHT);
            }
        }
    }

    // ---------------------------------------------------------------- input --
    /// Venstre museknap er trykket ned i punktet (x, y).
    pub fn mouse_down(&mut self, x: i32, y: i32) {
        self.drag = Some((x, y));
    }

    pub fn mouse_up(&mut self) {
        self.drag = None;
    }

    /// Musen er flyttet; hvis knappen er nede, drejes kameraet i den verden der ses.
    pub fn mouse_move(&mut self, x: i32, y: i32) {
        if let Some((px, py)) = self.drag {
            let cam = &mut self.cameras[self.world];
            cam.yaw -= (x - px) as f32 * 0.005;
            // ikke helt op eller ned (kameraet ville vælte)
            cam.pitch = (cam.pitch + (y - py) as f32 * 0.005).clamp(-1.4, 1.4);
            self.drag = Some((x, y));
        }
    }

    /// Musehjulet er drejet: `notches` er antal klik (positiv = fremad = zoom ind).
    pub fn wheel(&mut self, notches: f32) {
        let cam = &mut self.cameras[self.world];
        cam.distance = (cam.distance * 0.9f32.powf(notches)).clamp(0.8, 20.0);
    }

    /// E: vis partiklerne som enkelte kugler i stedet for den glatte væske (og tilbage).
    pub fn toggle_particles(&mut self) {
        self.renderer.toggle_surface();
    }

    /// F: skift mellem verdenerne.
    pub fn toggle_world(&mut self) {
        self.set_world((self.world + 1) % WORLD_COUNT);
    }

    /// 1 / 2: vælg verden direkte (0 = væsker, 1 = korn).
    pub fn set_world(&mut self, world: usize) {
        if world < WORLD_COUNT {
            self.world = world;
            self.drag = None;
            self.fps_since = Instant::now(); // titlen skal opdateres med det samme
            self.fps_frames = 0;
        }
    }

    /// R: genindlæs simulationerne, så alt starter forfra (i begge verdener).
    pub fn restart(&mut self) {
        self.liquids.iter_mut().for_each(|c| c.sim.restart());
        self.grains.iter().for_each(|c| c.sim.restart());
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // grafikkortets ressourcer frigives, mens konteksten stadig er aktiv
        self.renderer.delete();
        self.liquids.iter().for_each(|c| c.sim.delete());
        self.grains.iter().for_each(|c| c.sim.delete());
        self.liquid_labels.iter().chain(&self.grain_labels).for_each(|l| self.text.delete_label(l));
        self.text.delete();
    }
}
