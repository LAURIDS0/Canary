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

* **`canary`** (the main program, `cargo run`): opens a native Windows window titled **Canary** (with `logo.png` as its icon) and plays a short ASCII-style intro: a plowed field at sunset, the grain grows and ripens, a canary bird bursts out and lands on the **CANARY** text. Press **ENTER** and the bird flies away; the scene fades out and you walk into **the world**: an island of 160 x 160 meters with beaches, grassy hills, rocky outcrops, lakes, rivers and the sea around it. Walk with **W A S D** (**Shift** runs, **Space** jumps) and look with the mouse; you can wade into shallow water. The island has groves of realistic broadleaf trees (about 320; one 1-million-triangle model baked by `tools/bake_tree.py` into 4 levels of detail of 128k, 32k, 12k and 4k triangles, drawn instanced and frustum culled; every tree has its own height, width, lean, mirroring and shade of green; the leaves are folded cards whose outline, veins and serrated edge are drawn in the shader and have soft edges thanks to 4x multisampling with alpha-to-coverage; light is baked into the vertices (sky visibility), the sun shines through the leaves when it is behind them, wind gusts run across the forest, and the crowns cast soft dappled shadows on the ground; you cannot walk through the trunks). There is a **wheelbarrow** (model baked by `tools/bake_wheelbarrow.py`): press **E** next to it to grab it, **W S** to push and pull, **A D** to turn it, right mouse button to lift the handles and tip it out, **E** again to let go. It really weighs something (14 kg plus 1.4 kg per litre of soil, 1 kg per litre of water, 100 L capacity): a load makes it slower to start, turn and push (and slower uphill), and the wheel and, when parked, the two legs press tracks into the ground by the pressure they carry (sand and clay give way a lot, gravel little, rock not at all; an empty barrow leaves almost nothing, a full one a deep rut). Tip shovel loads into it by aiming at the tray. **You can see your own arms** in blue work jackets and leather gloves gripping the handles (two-bone arms: the elbows follow the handles up, down and sideways), and **walking has a gait**: each step lowers and raises the head (lowest when a foot hits the ground), the head sways over two steps, the camera rolls a little, the stride is shorter and the movement bigger when you push something heavy, you lean into the handles when you set a heavy load going, and the handles (hands) sway with the body, so the barrow yaws and pitches a little with every step. **The load looks real:** soil lies as a heap at its natural angle of repose (about 34 degrees; a cone that grows until it reaches the sides and then levels off, found by bisecting over the real shape of the tray so the volume is exact), covered by thousands of single grains in many sizes with clods and a few pebbles that shake when you push; the heap slides toward the low side when the barrow tips and lags when you start. Water keeps its surface horizontal in the world when the barrow tilts, sloshes when you start, stop or turn, shows the soil through thin water and turns muddy. If you push it far enough into water for the rim to go under, it fills with water on its own, and water spills over the front edge when it tips. You work with a **shovel** (a black all-steel square shovel with a D-handle, model in `src/world/shovel.obj`): hold the **left button** to swing it into the ground and scoop up soil (it ends up as a heap of small grains resting in the dish of the blade, up to 3 L, and the blade gets dirty and keeps some soil stains), hold the **right button** to tip it and pour the soil out where you aim (it runs off the edge of the blade as a stream of grains, faster the more you tilt; the heap on the blade mixes fine grains, clods and a few pebbles). What you scoop is exactly what you can pour: the volume is counted, nothing disappears and nothing appears from nowhere. **Grass** is real: over 100,000 individual blades drawn by the GPU on every grass-covered column (bent four-segment strips with their own height, width, lean and colour, some dry and yellow; low patches and tall tufts; wind gusts; blades bend away from your feet; they vanish where the ground is dug, built on, torn up by the wheel, under water or too steep, and thin out under tree crowns). **The ground** is lit grain by grain (every grain is a tiny dome that catches the sun), has bare rock on steep slopes, ripples in sand, damp and dry patches of soil and a sheen where it is wet. **A real island:** put a file `island.cmap` next to the program (or point `CANARY_MAP` at it) and the world is built from it instead of the invented island; make the file from a real elevation model with `python tools/prepare_island.py <file> --pixel-m <metres per pixel>` (see the top of that script). The ground is a height map with one column per 2.5 cm (6400 x 6400, made by the GPU at start), drawn by ray marching with a grainy surface, shadows, sky with clouds and water with waves, reflections and foam; dig below sea level and the hole fills with water. Loose material is simulated as real grains of 2-5 mm in many sizes (many small, few large) on the GPU, up to 400,000 at once. Loose grains roll and pile up, then settle into the ground, and the parts you have dug or built slide down on their own where they are too steep. The window title shows what is on the shovel. The world needs a GPU with OpenGL 4.3 and takes a few seconds to build. **Esc** / **Q** quits.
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
    │   ├── barrow.rs      #   the wheelbarrow (model in barrow.bin): pose, weight, tracks, gait of the hands, sloshing
    │   ├── grass.rs       #   grass: over 100,000 blades on the GPU
    │   ├── heap.rs        #   soil and water in the tray: heap, single grains, horizontal water surface
    │   ├── arms.rs        #   your arms and gloves on the handles (two-bone arms)
    │   ├── trees.rs       #   the trees (model in tree.bin): 4 levels of detail, instancing, culling, shadows, placement
    │   ├── player.rs      #   walk, jump, look, and the gait (head bob, sway, lean)
    │   └── render.rs      #   sky, landscape and water (ray marched), loose grains, shovel
    └── engine/            # The 3D engine (OpenGL 4.3, no crates)
        ├── mod.rs         #   `Engine`: ties it together (worlds, cameras, input)
        ├── base/          #   foundation
        │   ├── gl.rs      #     OpenGL context and functions
        │   └── math.rs    #     Vec3, Mat4
        ├── sim/           #   simulations (the physics)
        │   ├── fluid_gpu.rs     #  liquids as compute shaders (Position Based Fluids)
        │   ├── granular_gpu.rs  #  sand, soil, gravel ... as compute shaders (contact, friction, stickiness)
        │   ├── world_gpu.rs     #  the island on the GPU (terrain generation, 2.5 cm ground, loose grains, dig and build)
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
