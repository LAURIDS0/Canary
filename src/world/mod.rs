//! VERDENEN: stedet man går rundt i og arbejder med sten, jord, sand, grus og ler. Jorden er et
//! fint underlag (en søjle pr. 2,5 centimeter) plus løse korn på 2-5 mm, der simuleres på grafikkortet.
//! Verdenen er en ø på 160 x 160 meter med strand, bakker, søer, floder og hav. Man arbejder med en skovl: det man graver op, ligger på skovlen, og det man hælder ud, kommer
//! fra skovlen. Der går intet tabt og kommer intet af ingenting (regnskabet føres i rumfang).
//!
//! # Filer
//! ```text
//! world/
//! ├── mod.rs       denne fil: `World` (samler det hele), `Input` og skovlens last
//! ├── terrain.rs   hvordan verdenen ser ud ved start, og højdekortet man går på og sigter efter
//! ├── player.rs    første person: gå, hop, kig rundt
//! ├── shovel.rs    skovlen (modellen i `shovel.obj`), dens bevægelser og jorden på bladet
//! ├── barrow.rs    trillebøren (modellen i `barrow.bin`): vægt, hjulspor, jord og vand i bæret, vælt
//! ├── arms.rs      armene og handskerne på trillebørens håndtag
//! ├── grass.rs     græs: over hundrede tusind strå, tegnet af grafikkortet
//! ├── heap.rs      jord og vand i trillebøren: dynge, enkelte korn, vandspejl
//! ├── trees.rs     træerne (modellen i `tree.bin`, bagt af `tools/bake_tree.py`): LOD, instancing, placering
//! └── render.rs    himmel, underlag med skygger, løse korn, sigtemærke og skovlen
//! ```
//! Selve fysikken ligger i `engine/sim/world_gpu.rs`.
//!
//! # Styring
//! * **W A S D** går, **Shift** løber, **Mellemrum** hopper, musen kigger rundt
//! * **Venstre museknap** graver en skovlfuld (hold den nede for flere, til skovlen er fuld)
//! * **Højre museknap** hælder skovlens jord ud, hvor man sigter (hold den nede, til den er tom)
//! * **E** tager fat i trillebøren (når man står ved den) og slipper den igen. Med trillebøren: **W S** triller, **A D**
//!   drejer, og højre museknap løfter håndtagene, så den vælter ud. Hæld skovlens jord ned i bæret ved at sigte på det.
//! * **Esc** lukker
//!
//! Vinduets titel viser, hvad der er på skovlen.

mod arms;
mod barrow;
mod grass;
mod heap;
mod player;
mod render;
mod shovel;
mod terrain;
mod trees;

use std::time::Instant;

use crate::engine::base::gl::GlContext;
use crate::engine::base::math::{Mat4, Vec3};
use crate::engine::sim::world_gpu::{GpuWorld, Pour, MATERIAL_COUNT, RAISE_RADIUS, SEA, TERRAIN_SIZE};

use self::barrow::Barrow;
use self::player::Player;
use self::render::{material_color, Held, WorldRender};
use self::shovel::{slope, tip_frame, Animator, Motion};
use self::terrain::{HeightField, NAMES};
use self::trees::Trees;

/// Hvad spilleren gør lige nu (samles af vinduet fra tastatur og mus).
#[derive(Default, Clone, Copy)]
pub struct Input {
    /// Fremad (+1) / baglæns (-1) og til højre (+1) / venstre (-1).
    pub forward: f32,
    pub strafe: f32,
    pub jump: bool,
    pub sprint: bool,
    /// Musen siden sidste billede, i pixels (x mod højre, y nedad).
    pub look: (f32, f32),
    /// Venstre museknap (graver) og højre museknap (hælder ud) er nede.
    pub dig: bool,
    pub place: bool,
    /// Tallene 1-5 bruges ikke i verdenen (skovlen bestemmer, hvad der hældes ud).
    pub select: Option<usize>,
    /// E blev trykket: tag fat i trillebøren, eller slip den.
    pub interact: bool,
}

/// Hvor langt væk man kan nå med skovlen (meter).
const REACH: f32 = 2.0;
/// Skovlens størrelse og arbejdsfart. Rumfang er i mm3 (1 liter = 1.000.000 mm3).
const CAPACITY: f64 = 3.0e6;
const SCOOP: f64 = 2.2e6;
const POUR_RATE: f64 = 1.2e6; // pr. sekund ved fuld hældning
/// Hvor lang tid en gravebevægelse tager (sekunder), og hvornår i den bladet er nede i jorden (0..1).
const SCOOP_TIME: f32 = 0.95;
const SCOOP_HIT: f32 = 0.46;
/// Af det der hældes ud, falder en del som løse korn (resten hæver underlaget direkte), og et løst
/// korn fylder i gennemsnit så mange mm3 (med luft imellem).
const POUR_GRAINS: f64 = 0.6;
const GRAIN_BULK: f64 = 22.0;

pub struct World {
    // `render` og `sim` skal frigives, mens konteksten stadig findes (se `Drop`)
    render: WorldRender,
    sim: GpuWorld,
    ctx: GlContext,
    /// Træerne, og deres stammer som cirkler (x, z, radius) til at gå ind i.
    trees: Trees,
    trunks: Vec<(f32, f32, f32)>,
    /// Trillebøren, dens fremdrift (blødt glidende, så den er tung at sætte i gang) og de dråber og korn i verdenens
    /// koordinater, der tegnes i dette billede.
    barrow: Barrow,
    drive: f32,
    world_sprites: Vec<f32>,
    player: Player,
    ground: HeightField,
    /// Skovlens last: rumfang (mm3) af hvert materiale.
    load: [f64; MATERIAL_COUNT],
    /// Hvor langt gravebevægelsen er (None: ingen) og hvor meget skovlen er vippet.
    scoop_t: Option<f32>,
    pour_w: f32,
    /// Jordens hældning på bladet sidste billede (se `shovel::slope`), eggens sted/retning ned ad bladet/
    /// tværs (kameraets koordinater) og hvor fuld skovlen så ud, før der blev gravet.
    slide: [f32; 3],
    tip_cam: (Vec3, Vec3, Vec3),
    fill_from: f32,
    /// Hvilket materiale der blev hældt ud i dette billede (til regnskabet).
    pouring: Option<usize>,
    /// Lastens små korn på bladet (genbruges hvert billede), og skovlens bevægelser.
    sprites: Vec<f32>,
    anim: Animator,
    /// Hvor snavset bladet er (0..1) og jordens farve: jord sidder fast og forsvinder kun langsomt.
    dirt: f32,
    dirt_color: [f32; 3],
    /// Hvor lang tid simulationen brugte sidste billede (millisekunder, glattet). Er den for langsom, falder færre løse korn:
    /// resten af det der hældes ud hæver underlaget direkte (se `shed`).
    sim_ms: f32,
    /// Hvor spilleren stod sidst (til at måle gangfarten), og tid.
    last_pos: Vec3,
    time: f32,
    /// Til at vise billeder i sekundet i vinduets titel.
    fps_since: Instant,
    fps_frames: u32,
}

/// Finder et sted at starte: tørt land (græs eller jord) uden for stejle sider og ikke ved kysten, så tæt på øens midte som muligt. Med et
/// rigtigt kort kan midten være hav eller en bjergtop.
fn find_start(sim: &GpuWorld) -> (f32, f32) {
    let mid = TERRAIN_SIZE * 0.5;
    let mut cands: Vec<(f32, f32)> = Vec::new();
    let mut z = 2.0;
    while z < TERRAIN_SIZE - 2.0 {
        let mut x = 2.0;
        while x < TERRAIN_SIZE - 2.0 {
            cands.push((x, z));
            x += 4.0;
        }
        z += 4.0;
    }
    cands.sort_by(|a, b| ((a.0 - mid).powi(2) + (a.1 - mid).powi(2)).total_cmp(&((b.0 - mid).powi(2) + (b.1 - mid).powi(2))));
    cands.truncate(900);
    let ground = sim.ground_at(&cands);
    for (c, &(h, slope, cover)) in cands.iter().zip(&ground) {
        let above = h - SEA;
        if (cover == 5 || cover == 1) && above > 1.8 && above < 12.0 && slope < 0.3 {
            return *c;
        }
    }
    (mid, mid)
}

impl World {
    /// Starter verdenen i vinduet, som `dc` (tegnekontekst) hører til. Kræver OpenGL 4.3.
    pub fn new(dc: isize) -> Result<World, String> {
        let ctx = GlContext::create_with(dc, true)?;
        let c = ctx.gl43.ok_or_else(|| "Verdenen kræver et grafikkort med OpenGL 4.3 (compute shadere).".to_string())?;
        let mut sim = GpuWorld::new(ctx.gl, c)?;
        let mut render = WorldRender::new(ctx.gl, c, sim.render_buffer(), sim.terrain_buffer())?;
        // spilleren starter midt på øen. Et par skridt, så højdekortet omkring stedet findes
        let (sx, sz) = find_start(&sim);
        let centre = Vec3::new(sx, SEA + 4.0, sz);
        for _ in 0..3 {
            sim.step(centre, centre, None, None);
        }
        let mut ground = HeightField::new();
        ground.update(sim.heights());
        let start = ground.sample(centre.x, centre.z);
        let trees = Trees::new(ctx.gl, &sim, (centre.x, centre.z))?;
        let trunks: Vec<(f32, f32, f32)> = trees.trunks().collect();
        render.set_tree_shade(&trees.shade_map(render::sun()), trees::SHADE_SIZE);
        // trillebøren står lidt fra startstedet, så man ser den fra siden
        let yaw = 0.6f32 + std::f32::consts::FRAC_PI_2;
        let (bx, bz) = (centre.x + 0.6f32.sin() * 3.0, centre.z - 0.6f32.cos() * 3.0);
        // højdekortet skal ligge omkring trillebøren, mens den sættes på jorden (og så tilbage om spilleren)
        for _ in 0..3 {
            sim.step(Vec3::new(bx, centre.y, bz), centre, None, None);
        }
        let mut near = HeightField::new();
        near.update(sim.heights());
        let barrow = Barrow::new(ctx.gl, &near, bx, bz, yaw)?;
        for _ in 0..3 {
            sim.step(centre, centre, None, None);
        }
        ground.update(sim.heights());
        let player = Player::new(centre.x, start + 1.0, centre.z);
        Ok(World {
            render,
            sim,
            ctx,
            trees,
            trunks,
            barrow,
            drive: 0.0,
            world_sprites: Vec::new(),
            player,
            ground,
            load: [0.0; MATERIAL_COUNT],
            scoop_t: None,
            pour_w: 0.0,
            slide: [0.0, 0.0, 1.0],
            tip_cam: (Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, -1.0), Vec3::new(1.0, 0.0, 0.0)),
            fill_from: 0.0,
            pouring: None,
            sprites: Vec::new(),
            anim: Animator::new(),
            dirt: 0.0,
            dirt_color: [0.2, 0.13, 0.08],
            sim_ms: 0.0,
            last_pos: Vec3::new(centre.x, start + 1.0, centre.z),
            time: 0.0,
            fps_since: Instant::now(),
            fps_frames: 0,
        })
    }

    /// Hvor stor en skovlfuld der graves nu: så meget der er plads til (højst `SCOOP`), som radius
    /// af den halvkugle der graves ud (meter). 0 hvis skovlen er fuld.
    fn scoop_radius(&self) -> f32 {
        let room = (CAPACITY - self.load.iter().sum::<f64>()).min(SCOOP);
        if room < 0.05e6 {
            return 0.0;
        }
        // halvkugle: V = 2/3 * pi * r^3
        ((3.0 * room * 1e-9) / (2.0 * std::f64::consts::PI)).cbrt() as f32
    }

    /// Flytter spilleren og verdenen `dt` sekunder frem og tegner et billede i et vindue på
    /// `width` x `height` pixels. Returnerer en ny titel til vinduet, når den skal ændres (hvad
    /// der er på skovlen og billeder i sekundet).
    pub fn frame(&mut self, width: i32, height: i32, dt: f32, input: &Input) -> Result<Option<String>, String> {
        if width <= 0 || height <= 0 {
            return Ok(None); // minimeret
        }
        self.time += dt;

        // 0) trillebøren: E tager fat i den (når man står tæt på) eller slipper den
        if input.interact {
            if self.barrow.is_cart() {
                self.barrow.release();
            } else if self.barrow.can_grab(self.player.pos) {
                self.barrow.grab();
                self.player.body_yaw = Some(self.barrow.heading());
                self.scoop_t = None;
                self.pour_w = 0.0;
            }
        }
        let cart = self.barrow.is_cart();
        let barrow_mass = self.barrow.mass();
        // hvor tungt det føles at gå: en fyldt trillebør, eller løb
        self.player.effort = if cart { ((barrow_mass - barrow::EMPTY_MASS) / 100.0).clamp(0.0, 1.5) } else if input.sprint { 0.5 } else { 0.0 };

        // 1) spilleren. Med trillebør går man i kroppens retning, A og D drejer, og vægten gør den tung at sætte
        // i gang og dreje
        let prev_pos = self.player.pos;
        let walk = if cart {
            let rate = 7.0 / (1.0 + barrow_mass / 35.0);
            let want = if self.barrow.is_grabbing() { 0.0 } else { input.forward };
            self.drive += (want - self.drive) * (1.0 - (-rate * dt).exp());
            self.player.speed_scale = self.barrow.speed_scale(self.player.pos, &self.ground);
            self.player.turn_rate = 1.5 / (1.0 + barrow_mass / 90.0);
            Input { forward: self.drive, strafe: if self.barrow.is_grabbing() { 0.0 } else { input.strafe }, look: input.look, ..Input::default() }
        } else {
            self.drive = 0.0;
            self.player.body_yaw = None;
            self.player.speed_scale = 1.0;
            *input
        };
        self.player.update(dt, &walk, &self.ground, &self.trunks);
        self.barrow.pull_player(&mut self.player.pos, dt);
        if self.barrow.is_grabbing() {
            // blikket drejer med, så man ser trillebøren foran sig
            if let Some(b) = self.player.body_yaw {
                let d = (b - self.player.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                self.player.yaw += d * (1.0 - (-4.0 * dt).exp());
            }
        }
        if cart && !self.barrow.is_grabbing() {
            // hjulet skal kunne komme derhen: ikke op ad en væg, ikke ud i for dybt vand, og ikke gennem et træ
            let yaw = self.player.body_yaw.unwrap_or(self.barrow.heading());
            let (ground_y, circles) = self.barrow.probe(self.player.pos, yaw, &self.ground);
            // (er hjulet allerede for dybt, må man gerne bakke ud: kun et skridt dybere stoppes)
            let blocked = ground_y - self.barrow.axle_ground() > 0.32 || (ground_y < SEA - 1.1 && ground_y < self.barrow.axle_ground());
            if blocked {
                self.player.pos = prev_pos;
                self.drive = 0.0;
            } else {
                for &(cx, cz, cr) in &circles {
                    for &(tx, tz, tr) in &self.trunks {
                        let (dx, dz) = (cx - tx, cz - tz);
                        let reach = cr + tr;
                        let d2 = dx * dx + dz * dz;
                        if d2 < reach * reach && d2 > 1e-8 {
                            let d = d2.sqrt();
                            self.player.pos.x += dx / d * (reach - d);
                            self.player.pos.z += dz / d * (reach - d);
                        }
                    }
                }
            }
        }
        // kameraet følger skridtene: hovedet løftes og sænkes, svajer til siden, og billedet rokker lidt
        let gait = self.player.gait();
        let dir = self.player.dir_nodded(gait.nod);
        let right = dir.cross(Vec3::new(0.0, 1.0, 0.0)).normalized();
        let eye = self.player.eye() + right * gait.head.0 + Vec3::new(0.0, gait.head.1, 0.0);
        let up = Vec3::new(0.0, gait.roll.cos(), 0.0) + right * gait.roll.sin();
        let view = Mat4::look_at(eye, eye + dir, up);
        // sigtet: jorden, eller bæret på trillebøren (hvis det er nærmere), så skovlen kan hælde ned i den
        let ground_hit = self.ground.raycast(eye, dir, REACH);
        let tray_hit = if cart { None } else { self.barrow.tray_hit(eye, dir, REACH) };
        let near = |p: Option<Vec3>| p.map(|p| (p - eye).length()).unwrap_or(f32::MAX);
        let aim_tray = tray_hit.is_some() && near(tray_hit) <= near(ground_hit);
        let aim = if aim_tray { tray_hit } else { ground_hit };
        let total: f64 = self.load.iter().sum();
        let radius = if cart { 0.0 } else { self.scoop_radius() };

        // 2) grav: en gravebevægelse starter, når knappen trykkes og der er plads; midt i den
        // (når bladet er nede) graves jorden op og lægges på skovlen
        if self.scoop_t.is_none() && input.dig && aim.is_some() && !aim_tray && radius > 0.0 && self.pour_w < 0.05 {
            self.scoop_t = Some(0.0);
        }
        let mut dig = None;
        if let Some(t) = self.scoop_t {
            let next = t + dt / SCOOP_TIME;
            if t < SCOOP_HIT && next >= SCOOP_HIT {
                if let Some(point) = aim {
                    if radius > 0.0 {
                        dig = Some((point, radius));
                        self.fill_from = (total / CAPACITY).min(1.0) as f32;
                    }
                }
            }
            self.scoop_t = if next >= 1.0 { None } else { Some(next) };
        }

        // er simulationen ved at blive for tung (mange løse korn ude i verden), falder færre nye korn
        let shed = 1.0 - ((self.sim_ms - 12.0) / 14.0).clamp(0.0, 0.95) as f64;

        // 3) hæld ud: skovlen vippes, og når den er vippet, hældes der jord ud fra lasten
        let want_pour = input.place && !cart && total > 5e3 && aim.is_some() && self.scoop_t.is_none();
        let target = if want_pour { 1.0 } else { 0.0 };
        self.pour_w += (target - self.pour_w).clamp(-3.0 * dt, 2.0 * dt);
        // jorden løber først af, når bladet hælder nok (og jo mere, jo hurtigere): hver billede en tynd strøm
        let tilt = (-self.slide[1]).clamp(0.0, 1.0);
        let flow = ((tilt - 0.12) / 0.28).clamp(0.0, 1.0);
        let flow = flow * flow * (3.0 - 2.0 * flow);
        let inv = view.rotation_inverse();
        let (tip, down, across) = self.tip_cam;
        let mut pour = None;
        self.pouring = None;
        // hældes der ned i trillebøren, flyttes jorden direkte, og en tynd strøm falder fra skovlen
        self.world_sprites.clear();
        if want_pour && aim_tray && self.pour_w > 0.5 && flow > 0.02 {
            let m = (0..MATERIAL_COUNT).max_by(|&a, &b| self.load[a].total_cmp(&self.load[b])).unwrap_or(0);
            let v = (POUR_RATE * dt.min(0.05) as f64 * flow as f64).min(self.load[m]).min(self.barrow.free());
            self.barrow.soil[m] += v;
            self.load[m] -= v;
            let (from, to) = (eye + inv.transform_dir(tip), self.barrow.heap_top());
            for k in 0..160u32 {
                let r = |s: u32| {
                    let mut h = k.wrapping_mul(374_761_393).wrapping_add(s.wrapping_mul(668_265_263)).wrapping_add((self.time * 60.0) as u32 * 2_654_435_761);
                    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
                    ((h ^ (h >> 16)) & 0xFFFFFF) as f32 / 16_777_216.0
                };
                let u = r(1);
                let p = Vec3::new(from.x + (to.x - from.x) * u + (r(2) - 0.5) * 0.06, from.y + (to.y - from.y) * u * u, from.z + (to.z - from.z) * u + (r(3) - 0.5) * 0.06);
                self.world_sprites.extend_from_slice(&[p.x, p.y, p.z, 0.0012 + 0.0016 * r(4), m as f32, r(5)]);
            }
        }
        if let (true, Some(point)) = (want_pour && !aim_tray && self.pour_w > 0.5 && flow > 0.02, aim) {
            // det materiale der er mest af, hældes først
            let m = (0..MATERIAL_COUNT).max_by(|&a, &b| self.load[a].total_cmp(&self.load[b])).unwrap_or(0);
            let volume = (POUR_RATE * dt.min(0.05) as f64 * flow as f64).min(self.load[m]);
            // en del falder som løse korn; resten hæver underlaget som en kuppel (rumfang = pi/2 * r^2 * h)
            let grains_part = POUR_GRAINS * shed;
            let dome = volume * (1.0 - grains_part) * 1e-9;
            let r = RAISE_RADIUS as f64;
            pour = Some(Pour {
                point,
                material: m as u32,
                raise: (2.0 * dome / (std::f64::consts::PI * r * r)) as f32,
                grains: (volume * grains_part / GRAIN_BULK).round() as u32,
                from: eye + inv.transform_dir(tip),
                velocity: inv.transform_dir(down) * (0.25 + 1.0 * tilt),
                right: inv.transform_dir(across),
                half_width: 0.09,
                radius: RAISE_RADIUS,
            });
            self.pouring = Some(m);
        }

        // 3b) trillebøren: placering, hjulspor efter dens vægt, vand der løber ind, og jord der vælter ud
        let body = self.player.body_yaw.unwrap_or(self.barrow.heading());
        let out = self.barrow.step(dt, self.player.pos, body, &self.ground, cart && input.place, if cart { input.strafe } else { 0.0 }, gait);
        self.sim.queue_ruts(&out.ruts);
        let mut focus = aim.unwrap_or(self.player.pos);
        let mut barrow_dump = None;
        if let Some(d) = out.dump {
            // en del falder som løse korn (en strøm fra forkanten), resten hæver underlaget som en bred kuppel
            let grains_part = 0.25 * shed;
            let r = 0.28f64;
            let dome = d.volume * (1.0 - grains_part) * 1e-9;
            pour = Some(Pour {
                point: d.point,
                material: d.material as u32,
                raise: (2.0 * dome / (std::f64::consts::PI * r * r)) as f32,
                grains: (d.volume * grains_part / GRAIN_BULK).round() as u32,
                from: d.from,
                velocity: d.velocity,
                right: d.right,
                half_width: d.half_width,
                radius: r as f32,
            });
            focus = d.point;
            barrow_dump = Some(d.material);
        }
        self.world_sprites.extend_from_slice(&self.barrow.stream);
        self.barrow.heap_sprites(self.time, &mut self.world_sprites);

        // 4) flyt verdenen. Der simuleres kun tæt på sigtet (eller spilleren, hvis der ikke sigtes)
        let sim_start = Instant::now();
        self.sim.step(focus, self.player.pos, dig, pour);
        self.ground.update(self.sim.heights());
        self.sim_ms += (sim_start.elapsed().as_secs_f32() * 1000.0 - self.sim_ms) * 0.2;

        // 5) regnskabet: det der er gravet op (minus det der kastes op som løse korn, som lægger sig
        // igen) lægges på skovlen; det der er hældt ud tages af skovlen
        let flow = *self.sim.flow();
        for m in 0..MATERIAL_COUNT {
            self.load[m] = (self.load[m] + flow.removed[m] as f64 - flow.debris[m] as f64).max(0.0);
        }
        if let Some(m) = self.pouring {
            self.load[m] = (self.load[m] - (flow.raised + flow.emitted) as f64).max(0.0);
        }
        if barrow_dump.is_some() {
            self.barrow.remove_soil((flow.raised + flow.emitted) as f64);
        }
        if self.load.iter().sum::<f64>() < 5e3 {
            self.load = [0.0; MATERIAL_COUNT]; // rester der er for små til at kunne ses
        }

        // 6) tegn: verdenen og skovlen i hånden
        let proj = Mat4::perspective(70f32.to_radians(), width as f32 / height as f32, 0.02, 1500.0);
        let aim_cam = aim.map(|p| {
            let m = &view.0;
            Vec3::new(
                m[0] * p.x + m[4] * p.y + m[8] * p.z + m[12],
                m[1] * p.x + m[5] * p.y + m[9] * p.z + m[13],
                m[2] * p.x + m[6] * p.y + m[10] * p.z + m[14],
            )
        });
        let moved = self.player.pos - self.last_pos;
        self.last_pos = self.player.pos;
        let speed = (moved.x * moved.x + moved.z * moved.z).sqrt() / dt.max(1e-3);
        let fill_total = (self.load.iter().sum::<f64>() / CAPACITY).min(1.0) as f32;
        // det man graver op, kommer ind på bladet, mens det løftes op af jorden (ikke i et hug)
        let fill = match self.scoop_t {
            Some(t) if t >= SCOOP_HIT => {
                let k = ((t - SCOOP_HIT - 0.03) / (0.78 - SCOOP_HIT - 0.03)).clamp(0.0, 1.0);
                self.fill_from + (fill_total - self.fill_from) * k * k * (3.0 - 2.0 * k)
            }
            _ => fill_total,
        };
        self.anim.update(dt, input.look, speed.min(8.0), fill);
        let motion = Motion { scoop: self.scoop_t, pour: self.pour_w, aim: aim_cam, up: view.transform_dir(Vec3::new(0.0, 1.0, 0.0)) };
        let model = self.anim.matrix(&motion);
        // jord der sidder fast på bladet: stiger når der er last, og forsvinder meget langsomt
        let loaded: f64 = self.load.iter().sum();
        if loaded > 2e4 {
            let m = (0..MATERIAL_COUNT).max_by(|&a, &b| self.load[a].total_cmp(&self.load[b])).unwrap_or(1);
            let target = 0.3 + 0.7 * fill;
            self.dirt += (target - self.dirt).max(0.0) * (1.0 - (-1.5 * dt).exp());
            let (c, w) = (material_color(m), 1.0 - (-0.8 * dt).exp());
            for k in 0..3 {
                self.dirt_color[k] += (c[k] - self.dirt_color[k]) * w;
            }
        }
        self.dirt = (self.dirt - 0.004 * dt).max(0.0);
        let slide = self.anim.settle(dt, slope(&model, motion.up));
        self.slide = slide;
        self.tip_cam = tip_frame(&model);
        self.render.shovel().load_sprites(&model, &self.load, self.anim.fill(), slide, &mut self.sprites);
        let held = Held { model, sprites: &self.sprites, up: motion.up, dirt: self.dirt, dirt_color: self.dirt_color };
        let shovel = if cart { None } else { Some(&held) };
        self.render.set_viewer(self.player.pos, dir);
        self.render.draw(width, height, eye, self.time, &view, &proj, self.sim.len(), &mut self.trees, &self.barrow, &self.world_sprites, shovel);
        self.ctx.swap();

        // 7) ny titel ca. hvert halve sekund
        self.fps_frames += 1;
        let secs = self.fps_since.elapsed().as_secs_f64();
        if secs >= 0.5 {
            let fps = self.fps_frames as f64 / secs;
            self.fps_since = Instant::now();
            self.fps_frames = 0;
            let parts: Vec<String> = (0..MATERIAL_COUNT).filter(|&m| self.load[m] >= 5e3).map(|m| format!("{:.2} L {}", self.load[m] / 1e6, NAMES[m].to_lowercase())).collect();
            let on_shovel = if parts.is_empty() { "empty".to_string() } else { parts.join(" + ") };
            let (soil, water) = (self.barrow.soil_total() / 1e6, self.barrow.water / 1e6);
            let state = if self.barrow.is_cart() { "holding it (E lets go)" } else if self.barrow.can_grab(self.player.pos) { "E to grab" } else { "parked" };
            return Ok(Some(format!(
                "Canary - shovel: {} (room for {:.1} L) - wheelbarrow: {:.1} L soil + {:.1} L water = {:.0} kg, {} - {} trees - {:.0} fps",
                on_shovel,
                CAPACITY / 1e6,
                soil,
                water,
                self.barrow.mass(),
                state,
                self.trees.count(),
                fps
            )));
        }
        Ok(None)
    }
}

impl Drop for World {
    fn drop(&mut self) {
        // grafikkortets ressourcer frigives, mens konteksten stadig er aktiv
        self.trees.delete();
        self.barrow.delete();
        self.render.delete();
        self.sim.delete();
    }
}
