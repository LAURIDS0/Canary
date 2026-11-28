//! canary-sim: simulationerne. Åbner et Windows-vindue med 3D-motoren med det samme (ingen
//! intro): en væskeverden og en kornverdenen, som du kan skifte imellem.
//!
//!   * R genindlæser simulationerne, F skifter verden, E viser partiklerne
//!   * træk med venstre musetast for at dreje, hjulet zoomer, Esc lukker
//!
//! Åbnes med `cargo run --bin canary-sim`. Kræver et grafikkort med OpenGL 4.3.

// Ingen sort konsol-vindue bag ved programmet.
#![windows_subsystem = "windows"]

use canary_core::window::{self, Mode};

fn main() {
    if let Err(message) = window::run(Mode::Sim) {
        window::show_error(&message);
    }
}
