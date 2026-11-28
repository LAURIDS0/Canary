//! VÆSKESORTER OG VERDENER: hvordan hver væske ser ud og opfører sig, og hvor beholderne står.
//!
//! Motoren har to verdener, du skifter imellem med Tab (eller 1 og 2):
//! 1. **Væskeverdenen** (denne fil): seks beholdere, hver med sin væskesort (se `LIQUIDS`).
//! 2. **Kornverdenen** (`worlds/granular.rs`): beholdere med sand, jord, grus og mange flere.
//!
//! En væskesort er to ting:
//! * **Opførsel**: viskositeten (`viscosity`) afgør hvor tyk væsken er. Vand løber hurtigt,
//!   olie langsommere, og honning kryber.
//! * **Udseende** (`Material`): hvor meget lys væsken sluger (absorption, forskelligt for
//!   rød, grøn og blå), hvilke farver den har i tyndt og tykt lag, hvor meget den spejler
//!   (`f0`), hvor skarp glansen er, og hvor meget skum den danner.
//!
//! Tilføj en ny væske ved at sætte en ny linje ind i `LIQUIDS` (og gøre arrayet længere); den
//! får automatisk en beholder i væskeverdenen.

use crate::engine::base::math::Vec3;

/// Hvordan en væske ser ud. Farver er `[rød, grøn, blå]` med værdier 0..1.
pub struct Material {
    /// Hvor hurtigt lyset sluges pr. meter væske, for rød, grøn og blå. Vand sluger rødt hurtigst
    /// (derfor er det blåt), olie sluger blåt (derfor er den gul), og høje tal gør væsken uigennemsigtig.
    pub absorb: [f32; 3],
    /// Farven i et tyndt lag og i et tykt lag. Der blandes mellem dem efter tykkelsen.
    pub shallow: [f32; 3],
    pub deep: [f32; 3],
    /// Skalerer hvor "tyk" væsken ser ud (større = mere farve og mindre gennemsigtig).
    pub thick_scale: f32,
    /// Spejling set lige ovenfra (0.02 = vand/olie, tæt på 1 = metal). Skrå vinkler spejler mere.
    pub f0: f32,
    /// Glansens skarphed og styrke (solens genskær).
    pub spec_power: f32,
    pub spec_strength: f32,
    /// Hvor meget skum væsken danner (1 = som vand, 0 = intet).
    pub foam: f32,
}

/// En væskesort: navn, udseende og viskositet (0 = tyndt, tæt på 1 = meget tykt).
pub struct LiquidType {
    pub name: &'static str,
    pub material: Material,
    pub viscosity: f32,
}

/// Alle væskerne i væskeverdenen. Rækkefølgen er rækkefølgen af beholderne (3 pr. række).
pub const LIQUIDS: [LiquidType; 6] = [
    // Vand: klart, blåt, skummer let.
    LiquidType {
        name: "Water",
        viscosity: 0.04,
        material: Material {
            absorb: [1.3, 0.42, 0.20],
            shallow: [0.30, 0.72, 0.78],
            deep: [0.02, 0.22, 0.46],
            thick_scale: 1.4,
            f0: 0.02,
            spec_power: 180.0,
            spec_strength: 1.0,
            foam: 1.0,
        },
    },
    // Mælk: uigennemsigtig og cremehvid (lyset spredes i fedtkuglerne), skummer lidt, mat glans.
    LiquidType {
        name: "Milk",
        viscosity: 0.06,
        material: Material {
            absorb: [6.0, 6.0, 7.0],
            shallow: [0.95, 0.94, 0.90],
            deep: [0.90, 0.89, 0.84],
            thick_scale: 1.4,
            f0: 0.03,
            spec_power: 80.0,
            spec_strength: 0.7,
            foam: 0.5,
        },
    },
    // Madolie: klar og gylden (sluger blåt), tykkere end vand, blank, næsten uden skum.
    LiquidType {
        name: "Cooking oil",
        viscosity: 0.12,
        material: Material {
            absorb: [0.5, 1.4, 5.0],
            shallow: [0.98, 0.88, 0.40],
            deep: [0.85, 0.65, 0.12],
            thick_scale: 1.4,
            f0: 0.04,
            spec_power: 220.0,
            spec_strength: 1.3,
            foam: 0.15,
        },
    },
    // Rå olie: sort-brun og uigennemsigtig, tyk, meget blank.
    LiquidType {
        name: "Crude oil",
        viscosity: 0.35,
        material: Material {
            absorb: [7.0, 6.0, 5.0],
            shallow: [0.07, 0.06, 0.04],
            deep: [0.03, 0.025, 0.015],
            thick_scale: 1.4,
            f0: 0.05,
            spec_power: 260.0,
            spec_strength: 1.6,
            foam: 0.0,
        },
    },
    // Honning: rav-farvet og gennemskinnelig, meget tyk (kryber), blank.
    LiquidType {
        name: "Honey",
        viscosity: 0.85,
        material: Material {
            absorb: [0.8, 2.2, 6.0],
            shallow: [0.78, 0.44, 0.05],
            deep: [0.42, 0.18, 0.01],
            thick_scale: 1.4,
            f0: 0.04,
            spec_power: 200.0,
            spec_strength: 1.2,
            foam: 0.0,
        },
    },
    // Kviksølv: flydende metal, helt uigennemsigtigt og spejlblankt, tyndt at løbe.
    LiquidType {
        name: "Mercury",
        viscosity: 0.01,
        material: Material {
            absorb: [40.0, 40.0, 40.0],
            shallow: [0.66, 0.68, 0.72],
            deep: [0.50, 0.52, 0.56],
            thick_scale: 1.4,
            f0: 0.85,
            spec_power: 300.0,
            spec_strength: 1.5,
            foam: 0.0,
        },
    },
];

/// Afstanden mellem væskepartiklerne (mindre = flere og finere partikler). Hver beholder får
/// ca. 20.000 partikler, så de seks tilsammen er ca. 120.000.
pub const LIQUID_SPACING: f32 = 0.0185;
/// Størrelsen på hver væskebeholder (bredde, højde, dybde) i meter.
pub const CONTAINER: Vec3 = Vec3::new(0.9, 0.8, 0.6);

/// Beholder nummer `i`s placering (nederste hjørne): tre i hver række, med luft imellem.
pub fn container_origin(i: usize) -> Vec3 {
    let (col, row) = ((i % 3) as f32, (i / 3) as f32);
    Vec3::new(col * 1.2, 0.0, row * 1.0)
}

/// Alle beholderne som (hjørne, størrelse), til at tegne kasser og gulv.
pub fn boxes() -> Vec<(Vec3, Vec3)> {
    (0..LIQUIDS.len()).map(|i| (container_origin(i), CONTAINER)).collect()
}

/// Midten af hele verden (kameraet kigger på den).
pub fn center() -> Vec3 {
    (container_origin(0) + container_origin(LIQUIDS.len() - 1) + CONTAINER) * 0.5
}
