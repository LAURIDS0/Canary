//! SIMULATIONERNE: de fysiske love, der får tingene til at bevæge sig.
//!
//! * `fluid_gpu`     - væsker (Position Based Fluids) som compute shadere på grafikkortet
//! * `granular_gpu`  - sand, jord, grus osv. (korn med kontakt, friktion og klæbrighed) på grafikkortet
//! * `world_gpu`     - verdenen man går rundt i: korn af sten, jord, sand osv. man kan grave og bygge med
//! * `fluid_cpu`     - den samme væskemetode på CPU'en (til at læse og teste, og leverer startpositioner)
//!
//! Simulationerne kender ikke til tegning. De skriver partiklernes data i en buffer på
//! grafikkortet, som `render` bagefter læser direkte.

#[allow(dead_code)] // CPU-udgaven bruges kun til startpositioner og tests
pub mod fluid_cpu;
pub mod fluid_gpu;
pub mod granular_gpu;
pub mod world_gpu;
