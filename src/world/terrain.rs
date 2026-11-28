//! HØJDEKORTET omkring spilleren: det man går på og sigter efter. Verdenen selv (en ø på 100 x 100
//! meter) laves af grafikkortet (se `engine/sim/world_gpu.rs`); herfra bruger vi kun et lille
//! udsnit af den omkring spilleren, som grafikkortet leverer hvert billede.

use crate::engine::base::math::Vec3;
use crate::engine::sim::world_gpu::{LocalHeights, HEIGHT_CELL, LOCAL, TERRAIN_SIZE};

/// Materialernes navne, i rækkefølge (samme numre som i simulationens tabeller).
pub const NAMES: [&str; 5] = ["Stone", "Soil", "Sand", "Gravel", "Clay"];

/// Udsnittet af højderne omkring spilleren.
pub struct HeightField {
    /// Hjørnet af udsnittet (meter).
    x0: f32,
    z0: f32,
    data: Vec<f32>,
}

impl HeightField {
    /// Et tomt kort, indtil simulationen har leveret det første.
    pub fn new() -> HeightField {
        HeightField { x0: 0.0, z0: 0.0, data: vec![0.0; LOCAL * LOCAL] }
    }

    /// Erstatter kortet med et nyt fra simulationen.
    pub fn update(&mut self, h: &LocalHeights) {
        self.x0 = h.x;
        self.z0 = h.z;
        self.data.copy_from_slice(&h.data);
    }

    /// Ligger punktet (x, z) inden for udsnittet (med en rand på `margin` meter)?
    pub fn contains(&self, x: f32, z: f32, margin: f32) -> bool {
        let size = LOCAL as f32 * HEIGHT_CELL;
        x >= self.x0 + margin && z >= self.z0 + margin && x <= self.x0 + size - margin && z <= self.z0 + size - margin
    }

    /// Højden i en celle (uden for udsnittet bruges nærmeste kant).
    fn at(&self, ix: i32, iz: i32) -> f32 {
        let (ix, iz) = (ix.clamp(0, LOCAL as i32 - 1) as usize, iz.clamp(0, LOCAL as i32 - 1) as usize);
        self.data[iz * LOCAL + ix]
    }

    /// Jævn højde i (x, z): blandet mellem de fire nærmeste celler, så man glider over bunden
    /// i stedet for at hakke fra celle til celle.
    pub fn sample(&self, x: f32, z: f32) -> f32 {
        let (fx, fz) = ((x - self.x0) / HEIGHT_CELL - 0.5, (z - self.z0) / HEIGHT_CELL - 0.5);
        let (ix, iz) = (fx.floor() as i32, fz.floor() as i32);
        let (tx, tz) = (fx - ix as f32, fz - iz as f32);
        let top = self.at(ix, iz) * (1.0 - tx) + self.at(ix + 1, iz) * tx;
        let bottom = self.at(ix, iz + 1) * (1.0 - tx) + self.at(ix + 1, iz + 1) * tx;
        top * (1.0 - tz) + bottom * tz
    }

    /// Sigter: følger en stråle fra `origin` i retningen `dir` og finder det første punkt, der er
    /// under overfladen. `None` hvis strålen ikke rammer inden for `max` meter.
    pub fn raycast(&self, origin: Vec3, dir: Vec3, max: f32) -> Option<Vec3> {
        let step = 0.02;
        let mut t = 0.0;
        while t < max {
            let p = origin + dir * t;
            if p.x < 0.0 || p.z < 0.0 || p.x >= TERRAIN_SIZE || p.z >= TERRAIN_SIZE {
                return None; // uden for verdenen
            }
            if p.y < self.sample(p.x, p.z) {
                return Some(p);
            }
            t += step;
        }
        None
    }
}
