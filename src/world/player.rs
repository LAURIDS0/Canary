//! SPILLEREN: går rundt i første person, hopper, og ser sig omkring.
//!
//! Spilleren kolliderer ikke med de enkelte korn, men med højdekortet (toppen af kornene):
//! man går på overfladen, kan stige op af små trin, og bliver stoppet af stejle vægge, f.eks. kanten
//! af et hul man ikke kan klatre op af, eller et højt bjerg. Spilleren er lille (øjnene er 1 m
//! over jorden), så verdenen føles stor.

use crate::engine::base::math::Vec3;
use crate::engine::sim::world_gpu::{SEA, TERRAIN_SIZE};
use crate::world::terrain::HeightField;
use crate::world::Input;

/// Øjnenes højde over fødderne (meter).
const EYE_HEIGHT: f32 = 1.6;
/// Gå- og løbefart (meter/sekund) og springets starthastighed.
const WALK_SPEED: f32 = 2.2;
const SPRINT_SPEED: f32 = 5.0;
const JUMP_SPEED: f32 = 4.0;
const GRAVITY: f32 = 9.8;
/// Højeste trin man kan stige op på uden at hoppe (meter).
const STEP_HEIGHT: f32 = 0.30;
/// Dybeste vand man kan gå i (meter).
const MAX_WADE: f32 = 1.1;
/// Afstand til verdenens kant, spilleren holder.
const EDGE_MARGIN: f32 = 0.15;
/// Så mange radianer drejer musen pr. pixel.
const LOOK_SENSITIVITY: f32 = 0.0025;

pub struct Player {
    /// Fødderne (x, y, z).
    pub pos: Vec3,
    /// Lodret fart (meter/sekund, positiv = opad).
    vy: f32,
    /// Retning: yaw drejer rundt (0 = kigger mod -z), pitch op og ned (radianer).
    pub yaw: f32,
    pub pitch: f32,
    /// Øjnenes højde, blødt glidende, så trapper og bakker ikke giver rystende billede.
    eye_y: f32,
    /// Når man trækker en trillebør, vender kroppen en anden vej end øjnene: man går i kroppens retning, og A
    /// og D drejer kroppen (og dermed blikket) i stedet for at gå til siden. `speed_scale` og `turn_rate`
    /// (radianer/sekund) bestemmes af trillebørens vægt.
    pub body_yaw: Option<f32>,
    pub speed_scale: f32,
    pub turn_rate: f32,
}

impl Player {
    /// En spiller der står (lidt over) punktet (x, y, z) og falder ned på jorden.
    pub fn new(x: f32, y: f32, z: f32) -> Player {
        Player { pos: Vec3::new(x, y, z), vy: 0.0, yaw: 0.6, pitch: -0.7, eye_y: y + EYE_HEIGHT, body_yaw: None, speed_scale: 1.0, turn_rate: 1.5 }
    }

    /// Hvor øjnene er.
    pub fn eye(&self) -> Vec3 {
        Vec3::new(self.pos.x, self.eye_y, self.pos.z)
    }

    /// Retningen der kigges i (længde 1).
    pub fn dir(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(sy * cp, sp, -cy * cp)
    }

    /// Flytter spilleren `dt` sekunder frem ud fra tastaturet og musen.
    pub fn update(&mut self, dt: f32, input: &Input, ground: &HeightField, trunks: &[(f32, f32, f32)]) {
        // 1) kig rundt
        self.yaw += input.look.0 * LOOK_SENSITIVITY;
        self.pitch = (self.pitch - input.look.1 * LOOK_SENSITIVITY).clamp(-1.5, 1.5);

        // 2) gå: fremad og til siden i forhold til hvor man kigger (vandret)
        let mut strafe = input.strafe;
        if let Some(b) = self.body_yaw.as_mut() {
            let d = strafe * self.turn_rate * dt;
            *b += d;
            self.yaw += d; // blikket følger med, når man drejer
            strafe = 0.0;
        }
        let (sy, cy) = self.body_yaw.unwrap_or(self.yaw).sin_cos();
        let forward = Vec3::new(sy, 0.0, -cy);
        let right = Vec3::new(cy, 0.0, sy);
        let wish = forward * input.forward + right * strafe;
        let backwards = if input.forward < 0.0 && self.body_yaw.is_some() { 0.6 } else { 1.0 };
        let speed = (if input.sprint { SPRINT_SPEED } else { WALK_SPEED }) * self.speed_scale * backwards;
        // i vand går man langsommere, jo dybere det er, og for dybt vand (over 1,1 m) kan man ikke gå ud i
        let depth = (SEA - ground.sample(self.pos.x, self.pos.z)).max(0.0);
        let speed = speed * (1.0 - 0.55 * (depth / MAX_WADE).min(1.0));
        let step = if wish.length() > 0.0 { wish.normalized() * speed * dt } else { Vec3::ZERO };
        // hver akse for sig, så man glider langs en væg i stedet for at sidde fast
        let nx = (self.pos.x + step.x).clamp(EDGE_MARGIN, TERRAIN_SIZE - EDGE_MARGIN);
        if ground.sample(nx, self.pos.z) <= self.pos.y + STEP_HEIGHT && ground.sample(nx, self.pos.z) > SEA - MAX_WADE {
            self.pos.x = nx;
        }
        let nz = (self.pos.z + step.z).clamp(EDGE_MARGIN, TERRAIN_SIZE - EDGE_MARGIN);
        if ground.sample(self.pos.x, nz) <= self.pos.y + STEP_HEIGHT && ground.sample(self.pos.x, nz) > SEA - MAX_WADE {
            self.pos.z = nz;
        }

        // man kan ikke gå igennem træstammer: skub ud af dem (spilleren er en cirkel med radius 0,28 m)
        for &(tx, tz, r) in trunks {
            let (dx, dz) = (self.pos.x - tx, self.pos.z - tz);
            let reach = r + 0.28;
            let d2 = dx * dx + dz * dz;
            if d2 < reach * reach {
                let d = d2.sqrt().max(1e-4);
                self.pos.x = tx + dx / d * reach;
                self.pos.z = tz + dz / d * reach;
            }
        }

        // 3) lodret: stå på jorden (og følg den blødt), eller hop og fald
        let floor = ground.sample(self.pos.x, self.pos.z);
        if self.pos.y <= floor + 0.01 && self.vy <= 0.0 {
            self.pos.y += (floor - self.pos.y) * (1.0 - (-20.0 * dt).exp()); // glid op eller ned til jorden
            self.vy = 0.0;
            if input.jump {
                self.vy = JUMP_SPEED;
            }
        } else {
            self.vy -= GRAVITY * dt;
            self.pos.y += self.vy * dt;
            if self.pos.y < floor {
                self.pos.y = floor;
                self.vy = 0.0;
            }
        }
        self.eye_y += (self.pos.y + EYE_HEIGHT - self.eye_y) * (1.0 - (-25.0 * dt).exp());
    }
}
