//! CANARY-KERNEN: den fælles kode, som begge programmer bruger.
//!
//! * `window/` - et Windows-vindue lavet direkte med Win32 (ingen eksterne crates)
//! * `intro/`  - introen: marken, kornet, kanariefuglen og teksten
//! * `engine/` - 3D-motoren: væsker og korn simuleret på grafikkortet og tegnet med OpenGL
//! * `world/`  - verdenen man går rundt i og bygger med korn af sten, jord, sand osv.
//! * `icons/`  - logo.png (vinduets ikon)
//!
//! De to programmer er små og bruger bare `window::run` med hver sin `window::Mode`:
//! * `canary`     (`src/main.rs`)          - hovedprogrammet; åbnes med `cargo run`
//! * `canary-sim` (`src/bin/canary-sim.rs`) - simulationerne; åbnes med `cargo run --bin canary-sim`

pub mod engine;
pub mod intro;
pub mod window;
pub mod world;
