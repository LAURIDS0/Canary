//! canary: hovedprogrammet. Åbner et Windows-vindue (titel "Canary", logoet som ikon) og spiller
//! introen. Bagefter står vinduet med et tomt canvas, hvor spillet skal bygges.
//!
//! Åbnes med `cargo run`. Simulationerne ligger i det andet program, `canary-sim`.

// Ingen sort konsol-vindue bag ved programmet.
#![windows_subsystem = "windows"]

use canary_core::window::{self, Mode};

fn main() {
    if let Err(message) = window::run(Mode::Canary) {
        window::show_error(&message);
    }
}
