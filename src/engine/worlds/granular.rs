//! KORNVERDENEN: sand, jord, grus og mange flere materialer, hver i sin beholder.
//!
//! Alle materialerne er "granulære": mange små korn, der falder, skubber til hinanden og
//! ligger i bunker. Det der gør dem forskellige, er få tal:
//!
//! * **Kornstørrelse** (`radius`): sand og salt er fint, grus og kaffebønner er grove.
//! * **Friktion** (`friction_*`): høj friktion giver stejle bunker, lav friktion får kornene til at rulle (ris, kaffe).
//! * **Klæbrighed** (`cohesion`): jord, ler og sne klæber let sammen og danner klumper og stejle
//!   skrænter; sand, salt og grus er "tørre" og løber frit.
//! * **Energitab** (`contact_damping`): hvor meget et korn mister af sin fart, når det rammer andre.
//! * **Udseende** (`GrainLook`): farver, enkelte mørke korn og hvor blanke kornene er.
//!
//! Tilføj et nyt materiale ved at sætte en linje ind i `MATERIALS` (og gøre arrayet længere); det
//! får automatisk en beholder i verden.

use crate::engine::base::math::Vec3;
use crate::engine::sim::granular_gpu::GranularParams;

/// Hvordan kornene ser ud. Farver er `[rød, grøn, blå]` med værdier 0..1.
pub struct GrainLook {
    /// Hvert korn får en tilfældig nuance mellem disse to farver.
    pub colors: [[f32; 3]; 2],
    /// Farve og andel af korn der er markant mørkere (urenheder, skygger, sten i jorden).
    pub dark: [f32; 3],
    pub dark_fraction: f32,
    /// Hvor blanke kornene er (0 = mat som sand, 0.5 = blanke som salt og kaffebønner).
    pub spec: f32,
}

/// Et materiale: navn, hvordan kornene opfører sig, og hvordan de ser ud.
pub struct GranularType {
    pub name: &'static str,
    pub radius: f32,
    pub friction_static: f32,
    pub friction_kinetic: f32,
    pub wall_friction: f32,
    pub contact_damping: f32,
    pub cohesion: f32,
    pub look: GrainLook,
}

impl GranularType {
    /// De tal simulationen skal bruge.
    pub fn params(&self) -> GranularParams {
        GranularParams {
            radius: self.radius,
            friction_static: self.friction_static,
            friction_kinetic: self.friction_kinetic,
            wall_friction: self.wall_friction,
            contact_damping: self.contact_damping,
            cohesion: self.cohesion,
        }
    }
}

/// Alle materialerne. Rækkefølgen er rækkefølgen af beholderne (4 pr. række).
pub const MATERIALS: [GranularType; 8] = [
    // Sand: fint, tørt og gyldent. Løber frit og danner en blød bunke.
    GranularType {
        name: "Sand",
        radius: 0.006,
        friction_static: 1.0,
        friction_kinetic: 0.9,
        wall_friction: 0.8,
        contact_damping: 0.95,
        cohesion: 0.0,
        look: GrainLook { colors: [[0.60, 0.46, 0.27], [0.88, 0.74, 0.50]], dark: [0.38, 0.30, 0.20], dark_fraction: 0.07, spec: 0.0 },
    },
    // Jord: mørkebrun og let klæbrig, så den klumper og kan stå i stejle skrænter.
    GranularType {
        name: "Soil",
        radius: 0.007,
        friction_static: 1.2,
        friction_kinetic: 1.0,
        wall_friction: 0.9,
        contact_damping: 0.93,
        cohesion: 0.12,
        look: GrainLook { colors: [[0.20, 0.13, 0.08], [0.34, 0.23, 0.14]], dark: [0.09, 0.06, 0.04], dark_fraction: 0.15, spec: 0.0 },
    },
    // Grus: store grå sten med lidt glans. Ruller og lægger sig i en grov bunke.
    GranularType {
        name: "Gravel",
        radius: 0.011,
        friction_static: 1.1,
        friction_kinetic: 1.0,
        wall_friction: 0.9,
        contact_damping: 0.94,
        cohesion: 0.0,
        look: GrainLook { colors: [[0.45, 0.45, 0.46], [0.74, 0.71, 0.66]], dark: [0.24, 0.24, 0.27], dark_fraction: 0.20, spec: 0.15 },
    },
    // Sne: hvid, fin og let klæbrig (pakker sig).
    GranularType {
        name: "Snow",
        radius: 0.006,
        friction_static: 1.0,
        friction_kinetic: 0.9,
        wall_friction: 0.7,
        contact_damping: 0.93,
        cohesion: 0.18,
        look: GrainLook { colors: [[0.88, 0.92, 0.98], [1.0, 1.0, 1.0]], dark: [0.68, 0.76, 0.90], dark_fraction: 0.10, spec: 0.05 },
    },
    // Ler: rødbrunt og meget klæbrigt og tungt at flytte.
    GranularType {
        name: "Clay",
        radius: 0.007,
        friction_static: 1.3,
        friction_kinetic: 1.1,
        wall_friction: 1.0,
        contact_damping: 0.90,
        cohesion: 0.30,
        look: GrainLook { colors: [[0.55, 0.28, 0.18], [0.70, 0.38, 0.24]], dark: [0.36, 0.17, 0.11], dark_fraction: 0.10, spec: 0.05 },
    },
    // Salt: hvide, blanke krystaller; fint og løbende.
    GranularType {
        name: "Salt",
        radius: 0.0055,
        friction_static: 0.9,
        friction_kinetic: 0.8,
        wall_friction: 0.7,
        contact_damping: 0.95,
        cohesion: 0.0,
        look: GrainLook { colors: [[0.92, 0.93, 0.95], [1.0, 1.0, 1.0]], dark: [0.76, 0.79, 0.84], dark_fraction: 0.10, spec: 0.5 },
    },
    // Ris: hvidlige korn med lav friktion, så de ruller og løber meget let.
    GranularType {
        name: "Rice",
        radius: 0.0065,
        friction_static: 0.8,
        friction_kinetic: 0.7,
        wall_friction: 0.6,
        contact_damping: 0.95,
        cohesion: 0.0,
        look: GrainLook { colors: [[0.93, 0.91, 0.84], [0.98, 0.96, 0.90]], dark: [0.80, 0.76, 0.62], dark_fraction: 0.08, spec: 0.2 },
    },
    // Kaffebønner: store, mørke og blanke, ruller let.
    GranularType {
        name: "Coffee",
        radius: 0.010,
        friction_static: 0.7,
        friction_kinetic: 0.6,
        wall_friction: 0.5,
        contact_damping: 0.95,
        cohesion: 0.0,
        look: GrainLook { colors: [[0.20, 0.11, 0.06], [0.33, 0.19, 0.10]], dark: [0.09, 0.05, 0.03], dark_fraction: 0.15, spec: 0.55 },
    },
];

/// Størrelsen på hver beholder (bredde, højde, dybde) i meter.
pub const CONTAINER: Vec3 = Vec3::new(0.9, 0.8, 0.6);

/// Beholder nummer `i`s placering (nederste hjørne): fire i hver række, med luft imellem.
pub fn container_origin(i: usize) -> Vec3 {
    let (col, row) = ((i % 4) as f32, (i / 4) as f32);
    Vec3::new(col * 1.15, 0.0, row * 0.95)
}

/// Alle beholderne som (hjørne, størrelse), til at tegne kasser og gulv.
pub fn boxes() -> Vec<(Vec3, Vec3)> {
    (0..MATERIALS.len()).map(|i| (container_origin(i), CONTAINER)).collect()
}

/// Midten af hele verden (kameraet kigger på den).
pub fn center() -> Vec3 {
    (container_origin(0) + container_origin(MATERIALS.len() - 1) + CONTAINER) * 0.5
}
