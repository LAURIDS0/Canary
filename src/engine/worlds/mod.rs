//! VERDENERNE: hvad der findes i motoren, og hvor.
//!
//! En verden er en samling beholdere med hver sin slags materiale. Der er to, og du skifter
//! mellem dem med Tab (eller 1 og 2):
//!
//! * `liquids`  - væskeverdenen: vand, mælk, olie, rå olie, honning, kviksølv ...
//! * `granular` - kornverdenen: sand, jord, grus, sne, ler, salt, ris, kaffe ...
//!
//! Hver verdensfil har en tabel over sine materialer. Tilføjer du en linje, får materialet
//! sin egen beholder og sin egen simulation uden at noget andet skal ændres.

pub mod granular;
pub mod liquids;

/// Verdenernes numre (bruges til at vælge kamera, simulation og tegning).
pub const WORLD_LIQUIDS: usize = 0;
pub const WORLD_GRANULAR: usize = 1;
pub const WORLD_COUNT: usize = 2;
