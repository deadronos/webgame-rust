# Rust Engine Module Map

`crates/galaxy-sim` is split into four layers with a one-way dependency direction. For runtime
contracts (coordinate/scale frames, clocks, WASM/bridge flow, render ownership, and GPU resource
lifecycle), see [docs/architecture.md](./architecture.md).

```text
lib.rs  (thin wasm-bindgen GalaxyEngine facade; re-exports sim::bridge for contract tests)
  ├── content/   declarative catalog + scene metadata        ──► sim/
  ├── camera/    controller, input, warp, director, telemetry ──► sim/ + content/
  ├── sim/       neutral simulation, transforms, frame contract, bridge DTOs
  └── render/    GL abstraction, resources, meshes, shaders, terrain GPU, passes ──► sim/
```

## Module responsibilities

- **`sim/`** — deterministic, headless simulation with no `web_sys`/render/camera/content imports:
  - `sim/universe.rs`: Keplerian orbital model, planet/system definitions, galaxy generation (single-source galaxy star/nebula/deep-sky population constants), and summaries using bridge DTOs.
  - `sim/terrain.rs`: procedural terrain height/biome field, cube-sphere mapping, quadtree LOD policy, and CPU patch vertex generation.
  - `sim/lod.rs`: pure planet near/far LOD handoff weights, quadtree residency hysteresis, focus-change fade/retention, and patch crossfade timing.
  - `sim/scale.rs`: authoritative unit frames, zoom/preset constants, visual-orbit framing, reusable body-position buffers, and scale handoff weights.
  - `sim/time.rs`: frame-delta clamp, substep constants, authoritative `MAX_TIME_SCALE` clamp (reused as `bridge::TIME_SCALE_MAX`), and world/visual clock wrap helpers.
  - `sim/transform.rs`: shared planet axial-tilt/spin rotation (`f64` and render `f32` pair).
  - `sim/frame.rs`: plain `RenderFrame` contract passed from camera to renderer.
  - `sim/quality.rs`: single-source quality tiers/profiles, adaptive frame-time hysteresis state machine, capability/size clamping, and quality runtime status.
  - `sim/bridge.rs`: single-source `serde` + `ts-rs` DTOs/enums, shared HUD control limits/defaults/clamps, quality metadata/tier summaries, `HudMetadata`/shortcut/help/slider metadata, and generated contract support; the generated contract test lives in `crates/galaxy-sim/tests/bridge_contract.rs`.
  - `sim/math.rs`: deterministic PRNG, noise, interpolation, and spectral-color helpers.
- **`content/`** — authored data expressed in terms of `sim` types:
  - `content/catalog.rs` + `content/catalog.toml`: declarative hero star systems, planets, and moons; deserialization, shared/archetype defaults, slug/parent resolution, structured validation, and `GalaxyUniverse::try_generate` composition with startup errors reported through the bridge.
  - `content/scenes.rs`: cinematic scene enum, labels/descriptions, ordered/shortcut HUD scene summaries, and `hud_metadata` derivation (slider metadata, metadata-bound shortcuts, help rows, and initial state).
- **`camera/`** — camera state and direction, with no GL state:
  - `camera/mod.rs`: `CameraController` state, deterministic `step`, velocity estimator, spherical/log-radius pose interpolation and quaternion handoff blending, reduced-motion calm/manual state, `build_render_frame`.
  - `camera/input.rs`: seamless manual takeover blend, pointer/wheel/key mapping, pause/reduced-motion state, manual flight integration.
  - `camera/warp.rs`: warp transitions and scale-preset navigation.
  - `camera/director.rs`: cinematic scene selection, deterministic timelines, entry blends, chapter transfer arcs, loop closure, and flyover choreography.
  - `camera/clearance.rs`: terrain clearance policy and spherical direction helpers.
  - `camera/telemetry.rs`: pure HUD telemetry formatting and velocity conversion/smoothing helpers producing `TelemetrySnapshot`.
- **`render/`** — the only layer that imports `web_sys` GL bindings (apart from the wasm facade in `lib.rs`, which only requests the canvas `WebGl2RenderingContext`):
  - `render/mod.rs`: `Renderer` orchestration and sky/galaxy, star-system, focused-planet near/far handoff, and HDR post-process passes, including shared planet draw helpers, quality/capability application, adaptive frame-time feeding, and tier-cache teardown.
  - `render/gl.rs`: owned GL wrappers (`Program`, `Mesh`, `Buffer`, `VertexArray`, `Texture`, `Renderbuffer`, `Framebuffer`, `ColorFbo`), vertex layouts, uniform-name normalization/cache, state tracking/snapshots, and shared draw helpers.
  - `render/resources.rs`: renderer-owned cached ring meshes and post-process target groups.
  - `render/materials.rs`: single-source per-archetype planet material palettes, authored color/feature flags, and shared uniform upload (`PlanetMaterial`) consumed by both near terrain and distant/non-focused planet shaders.
  - `render/meshes.rs`: CPU mesh builders and static GPU uploads for stars, nebulae, spheres, orbit paths, and rings (sub-range point draws support quality fractions).
  - `render/terrain.rs`: GL quadtree patch resources, quality-selected patch grid resolution, max depth/build-budget updates, split/merge crossfades, visibility traversal, and vertex upload from `sim::terrain` CPU buffers through `render::gl`.
  - `render/shaders.rs` + `render/shaders/**/*.glsl`: compile-time composed GLSL ES 3.00 shader modules and shared chunks (including `common/material.glsl` used by both planet surface shaders and quality detail/LOD alpha hooks).
- **`lib.rs`** — wasm-bindgen boundary only: owns `GalaxyEngine`, requests the canvas WebGL2 context, loads/validates the catalog via `GalaxyUniverse::try_generate`, wires `CameraController` + `Renderer`, validates/clamps bridge commands (including `set_quality_tier` levels 0..=3), feeds sanitized frame time to adaptive scaling in `tick`, exposes metadata (`get_systems_catalog`, `get_cinematic_scenes`, `get_zoom_presets`, `get_hud_metadata`) and live telemetry (including quality/adaptive/HDR state), and keeps `pub use crate::sim::bridge` for the contract generator/test path.

## Dependency rules

- `sim` must never import `render`, `camera`, `content`, or `web_sys`.
- `content` may import `sim` only.
- `camera` may import `sim` and `content` only; it produces `sim::frame::RenderFrame`.
- `render` consumes `sim::frame::RenderFrame` and `sim` model/scale/terrain/transform types; it does not import camera controller state or input/shortcut logic.
- All owned WebGL resource creation and teardown (programs, buffers, VAOs, textures, framebuffers, renderbuffers, quadtrees) stays inside `render`; `lib.rs` only requests the canvas context.
- Bridge DTOs live in `sim::bridge` and are re-exported at the crate root so the generated TypeScript contract remains testable from `crates/galaxy-sim/tests/bridge_contract.rs`.
- `crates/galaxy-sim/src/docs_hygiene.rs` (test-only) verifies documented inventory counts, scale/time/HUD metadata limits, and toolchain pins against Rust constants/generated metadata/pinned files, plus relative doc links and `npm run` script references.
