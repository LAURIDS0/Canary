<div align="center">

<img src="src/icons/logo.png" alt="Canary logo" width="160" />

# Canary

**A tiny, dependency-free Windows app written in Rust.**

![Rust](https://img.shields.io/badge/Rust-2024_edition-orange?logo=rust&logoColor=white)
![Platform](https://img.shields.io/badge/platform-Windows-0078D6?logo=windows&logoColor=white)
![Dependencies](https://img.shields.io/badge/dependencies-0-brightgreen)

</div>

---

## ✨ About

Canary is two programs that share one code base:

* **`canary`** (the main program, `cargo run`): opens a native Windows window titled **Canary** (with `logo.png` as its icon) and plays a short ASCII-style intro: a plowed field at sunset, the grain grows and ripens, a canary bird bursts out and lands on the **CANARY** text. Press **ENTER** and the bird flies away; the scene fades out and you walk into **the world**: an island of 100 x 100 meters with beaches, grassy hills, rocky outcrops, lakes, rivers and the sea around it. Walk with **W A S D** (**Shift** runs, **Space** jumps) and look with the mouse; you can wade into shallow water. The island has groves of realistic broadleaf trees (about 125; one 1-million-triangle model baked by `tools/bake_tree.py` into 3 levels of detail of 96k, 31k and 3k triangles, drawn instanced and frustum culled, with wind in the shader; you cannot walk through the trunks). You work with a **shovel** (a black all-steel square shovel with a D-handle, model in `src/world/shovel.obj`): hold the **left button** to swing it into the ground and scoop up soil (it ends up as a heap of small grains resting in the dish of the blade, up to 3 L, and the blade gets dirty and keeps some soil stains), hold the **right button** to tip it and pour the soil out where you aim (it runs off the edge of the blade as a stream of grains, faster the more you tilt; the heap on the blade mixes fine grains, clods and a few pebbles). What you scoop is exactly what you can pour: the volume is counted, nothing disappears and nothing appears from nowhere. The ground is a height map with one column per 2 cm (5000 x 5000, made by the GPU at start), drawn by ray marching with a grainy surface, shadows, sky with clouds and water with waves, reflections and foam; dig below sea level and the hole fills with water. Loose material is simulated as real grains of 2-5 mm in many sizes (many small, few large) on the GPU, up to 400,000 at once. Loose grains roll and pile up, then settle into the ground, and the parts you have dug or built slide down on their own where they are too steep. The window title shows what is on the shovel. The world needs a GPU with OpenGL 4.3 and takes a few seconds to build. **Esc** / **Q** quits.
* **`canary-sim`** (`cargo run --bin canary-sim`): the simulations, opened directly (no intro). It has two worlds you switch between with **F**:
  1. **Liquid world**: six containers (water, milk, cooking oil, crude oil, honey, mercury) that look and flow differently (color/absorption/gloss per liquid, viscosity from thin to thick). ~115,000 particles simulated on the GPU (Position Based Fluids as OpenGL 4.3 compute shaders), drawn as a smooth surface with reflection, refraction and foam.
  2. **Grain world**: eight containers (sand, soil, gravel, snow, clay, salt, rice, coffee) with ~90,000 grains. Each material has its own grain size, friction, stickiness and look, so they form different piles.

  Drag with the left mouse button to orbit and use the wheel to zoom. **R** reloads the simulations, **F** switches world, **E** shows the particles as individual spheres. Each container has a floating English name label. The simulations need a GPU with OpenGL 4.3.

The window can be resized to any size while it plays. Everything is built directly on the Win32 API (`user32`, `gdi32`, GDI+, `opengl32`) with no external crates at all.

## 🚀 Getting started

### Requirements

- Windows
- [Rust](https://www.rust-lang.org/tools/install) (edition 2024, Rust 1.85+)

### Build & run

```sh
git clone https://github.com/LAURIDS0/Canary.git
cd Canary
cargo run --release                      # canary: the main program (intro, then the world)
cargo run --release --bin canary-sim     # canary-sim: the simulations
```

The binaries end up in `target/release/canary.exe` and `target/release/canary-sim.exe`.

## 📁 Project structure

```
Canary/
├── Cargo.toml             # one library + two programs (canary, canary-sim)
└── src/
    ├── lib.rs             # canary_core: the shared code below
    ├── main.rs            # program `canary`: window + intro + world
    ├── bin/
    │   └── canary-sim.rs  # program `canary-sim`: window + 3D simulations
    ├── icons/
    │   └── logo.png       # Canary logo (window icon, embedded in the .exe)
    ├── window/            # The Windows window (Win32, no crates)
    │   ├── mod.rs         #   window, timer-driven frame loop, keys, icon from logo.png
    │   ├── win32.rs       #   Win32 declarations
    │   └── canvas.rs      #   back buffer, flexible grid for any window size, glyph masks
    ├── intro/             # The animation (knows nothing about Windows)
    │   ├── mod.rs         #   `Intro`: entry point used by the window, blank-after-outro
    │   ├── settings.rs    #   timeline, grid limits and colors – tweak tempo/looks here
    │   ├── helpers.rs     #   math, random numbers, light and sky colors
    │   ├── bird.rs        #   bird pixel art, wings, poses + flight paths
    │   ├── scene.rs       #   builds the landscape, renders one frame
    │   └── layers.rs      #   sky, field, text, bird and effects
    ├── world/             # The world you walk around in (first person, dig and build)
    │   ├── mod.rs         #   `World` and `Input`: ties it together, controls
    │   ├── terrain.rs     #   starting landscape and the height map for walking/aiming
    │   ├── shovel.rs      #   the shovel (model in shovel.obj), its movements and the load on the blade
    │   ├── trees.rs       #   the trees (model in tree.bin): 3 levels of detail, instancing, culling, placement
    │   ├── player.rs      #   walk, jump, look
    │   └── render.rs      #   sky, landscape and water (ray marched), loose grains, shovel
    └── engine/            # The 3D engine (OpenGL 4.3, no crates)
        ├── mod.rs         #   `Engine`: ties it together (worlds, cameras, input)
        ├── base/          #   foundation
        │   ├── gl.rs      #     OpenGL context and functions
        │   └── math.rs    #     Vec3, Mat4
        ├── sim/           #   simulations (the physics)
        │   ├── fluid_gpu.rs     #  liquids as compute shaders (Position Based Fluids)
        │   ├── granular_gpu.rs  #  sand, soil, gravel ... as compute shaders (contact, friction, stickiness)
        │   ├── world_gpu.rs     #  the island on the GPU (terrain generation, 2 cm ground, loose grains, dig and build)
        │   └── fluid_cpu.rs     #  the liquid method on the CPU (for reading and tests)
        ├── render/        #   drawing
        │   ├── mod.rs     #     floor, boxes, sphere view, drives the drawing
        │   └── water.rs   #     the smooth liquid surface (offscreen passes + shaders)
        └── worlds/        #   what exists: tables of materials and container layout
            ├── mod.rs     #     world numbers
            ├── liquids.rs #     liquid world: water, milk, oil, crude oil, honey, mercury
            └── granular.rs#     grain world: sand, soil, gravel, snow, clay, salt, rice, coffee
```

<div align="center">

Made with 🐤 and Rust

</div>
