# Rust Engine Module Map

`crates/galaxy-sim` is split into four layers with a one-way dependency direction:

```text
lib.rs  (thin wasm-bindgen GalaxyEngine facade; re-exports sim::bridge for contract tests)
  ├── content/   declarative catalog + scene metadata        ──► sim/
  ├── camera/    controller, input, warp, director, telemetry ──► sim/ + content/
  ├── sim/       neutral simulation, transforms, frame contract, bridge DTOs
  └── render/    GL abstraction, resources, meshes, shaders, terrain GPU, passes ──► sim/
```

## Module responsibilities

- **`sim/`** — deterministic, headless simulation with no `web_sys`/render/camera/content imports:
  - `sim/universe.rs`: Keplerian orbital model, planet/system definitions, galaxy generation, and summaries using bridge DTOs.
  - `sim/terrain.rs`: procedural terrain height/biome field, cube-sphere mapping, quadtree LOD policy, and CPU patch vertex generation.
  - `sim/scale.rs`: authoritative unit frames, zoom/preset constants, visual-orbit framing, reusable body-position buffers, and scale handoff weights.
  - `sim/time.rs`: frame-delta clamp, substep constants, world/visual clock wrap helpers.
  - `sim/transform.rs`: shared planet axial-tilt/spin rotation (`f64` and render `f32` pair).
  - `sim/frame.rs`: plain `RenderFrame` contract passed from camera to renderer.
  - `sim/bridge.rs`: single-source `serde` + `ts-rs` DTOs/enums and metadata exported to TypeScript; the generated contract test lives in `crates/galaxy-sim/tests/bridge_contract.rs`.
  - `sim/math.rs`: deterministic PRNG, noise, interpolation, and spectral-color helpers.
- **`content/`** — authored data expressed in terms of `sim` types:
  - `content/catalog.rs` + `content/catalog.toml`: declarative hero star systems, planets, and moons; deserialization, shared/archetype defaults, slug/parent resolution, structured validation, and `GalaxyUniverse::try_generate` composition with startup errors reported through the bridge.
  - `content/scenes.rs`: cinematic scene enum, labels/descriptions, and ordered/shortcut HUD scene summaries.
- **`camera/`** — camera state and direction, with no GL state:
  - `camera/mod.rs`: `CameraController` state, deterministic `step`, velocity estimator, spherical pose, `build_render_frame`.
  - `camera/input.rs`: manual takeover, pointer/wheel/key mapping, pause state, manual flight integration.
  - `camera/warp.rs`: warp transitions and scale-preset navigation.
  - `camera/director.rs`: cinematic scene selection, deterministic timelines, and flyover choreography.
  - `camera/clearance.rs`: terrain clearance policy and spherical direction helpers.
  - `camera/telemetry.rs`: pure HUD telemetry formatting and velocity conversion/smoothing helpers producing `TelemetrySnapshot`.
- **`render/`** — the only layer that imports `web_sys` GL bindings (apart from the wasm facade in `lib.rs`):
  - `render/mod.rs`: `Renderer` orchestration and sky/galaxy, star-system, focused-planet, and HDR post-process passes, including shared planet draw helpers.
  - `render/gl.rs`: owned GL wrappers (`Program`, `Mesh`, `Buffer`, `VertexArray`, `Texture`, `Renderbuffer`, `Framebuffer`, `ColorFbo`), vertex layouts, uniform-name normalization/cache, state tracking/snapshots, and shared draw helpers.
  - `render/resources.rs`: renderer-owned cached ring meshes and post-process target groups.
  - `render/meshes.rs`: CPU mesh builders and static GPU uploads for stars, nebulae, spheres, orbit paths, and rings.
  - `render/terrain.rs`: GL quadtree patch resources, update/draw visibility, and vertex upload from `sim::terrain` CPU buffers through `render::gl`.
  - `render/shaders.rs` + `render/shaders/**/*.glsl`: compile-time composed GLSL ES 3.00 shader modules and shared chunks.
- **`lib.rs`** — wasm-bindgen boundary only: owns `GalaxyEngine`, wires `GalaxyUniverse` + `CameraController` + `Renderer`, validates bridge commands, and exposes the JS API; `pub use crate::sim::bridge` keeps the contract generator/test path available.

## Dependency rules

- `sim` must never import `render`, `camera`, `content`, or `web_sys`.
- `content` may import `sim` only.
- `camera` may import `sim` and `content` only; it produces `sim::frame::RenderFrame`.
- `render` consumes `sim::frame::RenderFrame` and `sim` model/scale/terrain/transform types; it does not import camera controller state or input/shortcut logic.
- All WebGL resource creation and teardown stays inside `render` (including `render::gl` and the terrain quadtree).
- Bridge DTOs live in `sim::bridge` and are re-exported at the crate root so the generated TypeScript contract remains testable from `crates/galaxy-sim/tests/bridge_contract.rs`.
