# Architecture

This is the contributor-facing reference for AETHER's runtime contracts: coordinate and scale
frames, time clocks, declarative content, the WASM boundary, render-pass and GPU-resource
ownership, module dependency direction, and extension points.

Companion references:

- [Rust engine module map](./rust-engine-module-map.md) — per-file responsibilities and dependency rules.
- [How Rust and TypeScript work together](./how-rust-and-typescript-work-together.md) — narrative pipeline walkthrough for newcomers.
- [Shader modules](./shaders.md) — GLSL layout, composition, and editing workflow.
- [CONTRIBUTING.md](../CONTRIBUTING.md) — local setup, pinned toolchain, checks, and CI gates.

## Process and ownership overview

```mermaid
flowchart LR
  Input["DOM input + requestAnimationFrame\n(src/engine/galaxyClient.ts)"] -->|"primitive commands"| Facade["GalaxyEngine\n(crates/galaxy-sim/src/lib.rs)"]
  Facade --> Camera["camera::CameraController"]
  Facade --> Universe["GalaxyUniverse\n(content::catalog.toml + catalog.rs + sim::universe)"]
  Facade --> Renderer["render::Renderer"]
  Camera -->|"sim::frame::RenderFrame"| Renderer
  Renderer -->|"web-sys WebGL2 calls"| GPU["Canvas WebGL2 context"]
  Facade -->|"serde_wasm_bindgen objects"| Client["GalaxyClient decoders\n(src/engine/bridge.ts)"]
  Client --> HUD["FlightDeckHud + src/ui/views/*"]
```

- TypeScript owns the DOM, canvas sizing, event listeners, `requestAnimationFrame`, telemetry
  polling, HUD/popovers, ephemeral HUD visibility, and fail-fast bridge decoding.
- Rust/WASM owns the declarative catalog loading/validation, universe generation, simulation
  state, camera/cinematic logic, terrain sampling/quadtree generation, HUD control metadata, and
  every WebGL draw call.
- The engine is authoritative for HUD control values and state: `get_hud_metadata()` supplies
- The engine is authoritative for HUD control values and state: `get_hud_metadata()` supplies
  slider limits/defaults/formatting, shortcut bindings, help rows, initial state,
  `default_reduce_motion`, and quality tier metadata; `TelemetrySnapshot` carries live
  `time_scale`, `paused`, `show_orbits`, `bloom_strength`, `reduce_motion`, `mode`,
  `selected_scene_id`, and live quality/render-scale/adaptive/HDR state. HUD views render from
  metadata/telemetry instead of keeping duplicate control flags. See
  [Quality presets and adaptive scaling](./quality.md) and
  [Accessibility & reduced motion](./accessibility.md).
- `crates/galaxy-sim/src/lib.rs` is the only `wasm-bindgen` surface. It requests the canvas
  `WebGl2RenderingContext`, initializes `GalaxyUniverse` via the validated catalog
  (`GalaxyUniverse::try_generate`), and wires `CameraController` and `Renderer` together. All
  owned GPU resources (programs, buffers, VAOs, textures, framebuffers, renderbuffers,
  quadtrees) are created and destroyed inside `render`.

## Coordinate and scale frames

The authoritative implementation is
[`crates/galaxy-sim/src/sim/scale.rs`](../crates/galaxy-sim/src/sim/scale.rs); camera, renderer,
and telemetry all derive distances through `ScaleSample::derive`.

1. **Focused-body frame** — `cam_rel_planet_radii` is the camera position relative to the
   focused body in planet radii, in unrotated world-aligned axes. The reference surface is
   radius `1.0`; `alt_radii = max(|cam_rel_planet_radii| - 1.0, 0.0)`. All zoom inputs, warp
   destinations, presets, clamps, and progress normalization share the single altitude range
   `0.0035..50,000` planet radii.
2. **Star-system frame (AU)** — centred on the host star. The focused body's position comes
   from the orbital model (`StarSystem::body_positions_au`, or `visual_body_positions_au`
   with tight-moon clearance for rendering), and the camera offset is
   `cam_rel_planet_radii * planet_visual_radius_au(radius_km)`.
3. **Galaxy frame (light-years)** — star systems are anchored at their `galaxy_pos_ly` from
   the catalog. The galaxy camera shares the system camera's viewing direction and sits
   radially outward at `galaxy_distance_ly(dist_from_star_au)` from the focused system anchor.

### Physical versus visual units

- **Physical radius** (`planet_physical_radius_au`) is `radius_km / KM_PER_AU`. Physical
  positions (`StarSystem::body_positions_au`) and Keplerian elements stay in true AU for orbit
  validation, orbital-model tests, and focused-body system placement.
- **Visual radius** (`planet_visual_radius_au`) is deliberately stylized as
  `(radius_km / 6371)^0.45 * 0.022` AU so planets, moons, rings, and camera framing read at
  cinematic proportions. Rendered system positions, orbit paths, camera motion, and camera
  velocity telemetry use this visual frame.
- **Visual-orbit clearance**: when a moon's physical orbit lies inside the combined stylized
  visual radii of parent and moon (for example Titanis around Hyperion),
  `visual_orbit_scale_for_moon` radially scales only that moon's parent-relative rendered
  offset so it clears both spheres with the `VISUAL_MOON_CLEARANCE_FACTOR` (`3.0`) margin.
  Physical orbits are never modified; unrelated planets and clearing moons keep scale `1.0`.

### Zoom range, presets, and handoff

- Single altitude range: `0.0035..50,000` planet radii.
- Preset targets are `0.012` radii at surface, `0.85` for gas giants, `2.1` orbit, `95` system,
  `29,000` galaxy. The WASM boundary validates preset levels `0..=3`; helper functions clamp
  unknown levels to galaxy.
- Reachability: at maximum zoom every body reaches at least **120,000 light-years**
  (`README_GALAXY_REACH_LY`, verified by `sim/scale.rs` unit tests for every body and reused
  for the HUD help copy).
- System/galaxy handoff: the pass weights crossfade over `4.5..95 AU` from the host star:
  `galaxy_alpha = smoothstep(HANDOFF_START_AU, HANDOFF_END_AU, dist)` and
  `system_alpha = 1 - galaxy_alpha`. Both passes share one viewing direction; the galaxy pass
  is invisible at the start of the band and the system pass is invisible at the end, so the
  stylized AU-to-light-year coordinate conversion happens while the incoming pass has zero
  weight. `galaxy_distance_ly` is a documented nonlinear mapping from system AU to light-years.
- HUD regimes: `GalacticSector` when host-star distance is at least `95 AU`; otherwise
  `StarSystem` above `22` radii, `PlanetaryOrbit` above `0.14` radii, and `AtmosphericSurface`
  at or below `0.14` radii (`ORBIT_REGIME_MAX_ALT_RADII` / `SYSTEM_REGIME_MAX_ALT_RADII`).

### Orbital model

Bodies use explicit Keplerian elements (`OrbitalElements`) in the system `XZ` reference plane
with `+Y` north. The same orbital model feeds physical positions, rendered visual positions
(with tight-moon clearance only), orbit path geometry, cinematic moonrise framing, and
telemetry. Catalog compilation resolves authored slug IDs and parents into positional runtime
IDs and validates every orbit; `StarSystem::validate_orbits` also runs during universe assembly
(including for test/in-memory systems) and rejects non-finite or implausible elements,
invalid/out-of-order parent chains, and moons that orbit inside the parent/rings or outside
`MAX_MOON_ORBIT_PARENT_RADII` (`100` parent radii).

## Time clocks and stepping

The clock contract lives in [`crates/galaxy-sim/src/sim/time.rs`](../crates/galaxy-sim/src/sim/time.rs)
and [`crates/galaxy-sim/src/camera/mod.rs`](../crates/galaxy-sim/src/camera/mod.rs).

| Clock | Where it lives | Advance rule | Drives |
| --- | --- | --- | --- |
| `wall_dt` | TypeScript `GalaxyClient` → Rust `tick` | Clamped to `[0, 0.08]` s with no minimum; sanitized again by Rust `sanitize_frame_dt` and split into substeps of ≤ `1/120` s (`MAX_SUBSTEP_SECONDS`) | Camera integration, world/ornament/cinematic clock inputs |
| `real_time` | `CameraController::real_time` | Monotonic wall time; never paused or scaled | Wall/input anchor for manual and warp camera smoothing |
| `sim_time` | `CameraController::sim_time` | `wall_dt × time_scale` unless paused; wrapped into `[0, SIM_TIME_WRAP_SECONDS)` | Orbital positions, planet rotation, terrain phase/clearance, and all world shader `uTime` values (star plasma/corona, terrain ocean/lava/bioluminescence, clouds, gas-giant bands) |
| `visual_time` | `CameraController::visual_time` | Wall time regardless of pause or time scale; wrapped into `[0, VISUAL_TIME_WRAP_SECONDS)` | Decorative galaxy-star and sky-star twinkle only |
| `cinematic_time` | `CameraController::cinematic_time` | Wall time from the current cinematic start; resets on `start_cinematic`; no pause or scale | Deterministic cinematic pose sampling and entry-blend progress |

- World clock wrap: `2π / 0.0005 ≈ 12566.37` s (`SIM_RATE_GRID = 0.0005` rad/s). Every authored
  orbit, rotation, and world-shader rate is an integer multiple of that grid so wrapping
  preserves phase.
- Ornament clock wrap: `2π / 0.1 ≈ 62.83` s; the shader twinkle rates (`2.4` and `3.1` rad/s)
  are multiples of `0.1` rad/s.
- **Pause (`Space` / Pause button)** freezes only `sim_time`. `real_time`, `visual_time`,
  `cinematic_time`, manual camera flight, warp transitions, and cinematic camera motion
  continue, and paused telemetry reports zero world speed (`0.0 km/s`). The HUD announcement is
  `World simulation paused` / `World simulation resumed`; the button label toggles
  `Pause`/`Resume` from telemetry.
- **World Time Scale**: `TIME_SCALE_MAX` (aliasing the authoritative
  `sim::time::MAX_TIME_SCALE`) is `200`; `set_time_scale` uses `clamp_time_scale` to clamp
  finite values to `[0, 200]` and map non-finite input to `0`. `HudMetadata` drives the HUD
  slider bounds/default/formatting: `World Time Scale`: `0`–`200`×, default `1.0`×, step
  `0.5`×. It never changes camera, cinematic, or ornament clocks. A time scale of `0` is not
  the same as pause: world time stops advancing while camera/director clocks remain active.
- **HDR Bloom Intensity**: shared limits live in `sim/bridge.rs`; `clamp_bloom_strength` clamps
  finite values to `[0, 1.5]` and maps non-finite input to `0`. `HudMetadata` supplies
  `HDR Bloom Intensity`: `0`–`1.5`, default `0.42`, step `0.02`.
- Initial engine defaults are single-sourced in `sim/bridge.rs` and `sim/quality.rs`: paused = false, show_orbits = true, time_scale = 1.0, bloom_strength = 0.42, and selected_scene_id = 0 (`GrandOdyssey`); quality tier = `High`. Reduced motion defaults to false (`DEFAULT_REDUCE_MOTION`); `set_reduce_motion(true)` immediately takes manual authority from the captured pose through the deterministic handoff blend, scene launches skip the flyover/entry transfer to land on their opening composition then settle through that handoff blend, and reduced-motion manual flight disables automatic horizon tilt while keeping explicit flight input.
- `CameraController::step` is the deterministic stepping entry point used by the engine and
  tests; it advances `sim_time` only when not paused, integrates in bounded substeps, and
  resets the velocity estimator on pause or reference changes so suspended/zero-delta frames
  never inject motion.
- Cinematic continuity: every pose is sampled deterministically from `(scene, cinematic_time,
  sim_time)` (plus a short captured-pose entry blend from the current manual/warp/cinematic
  camera). Grand Odyssey chapter switches use bounded high-altitude transfer arcs with terrain
  clearance checks, and its 126 s loop transition lands on the exact opening galaxy pose.
  Manual takeover captures the current basis and blends into manual authority over a short
  fixed-duration transition instead of snapping orientation; ringed/moonrise framing and the
  full timeline are covered by camera unit tests.

## Declarative content pipeline

- **`crates/galaxy-sim/src/content/catalog.toml`** is authored data embedded with
  `include_str!`. It holds star systems, planets, moons, orbit elements, visual overrides, and
  feature fields; omitted fields inherit shared/archetype defaults documented in the file.
- **`content/catalog.rs`** deserializes with `serde` (`deny_unknown_fields`), validates slugs
  (unique IDs), duplicate seeds, color ranges, ring bounds, orbital elements, slug parent
  resolution/cycles/order, and moon bounds; then builds `sim::universe` types. Runtime identity
  is positional (`StarSystem`/`planet` indices), while authored slugs are stable IDs for
  reordering/cross-references.
- **`content/scenes.rs`** owns cinematic scene metadata (ordered scenes, labels, descriptions,
  shortcut codes/labels) and builds `HudMetadata` from shared control limits plus scene
  metadata (including combined keyboard/mouse help rows).
- **`GalaxyUniverse::try_generate(seed)`** loads/validates the shipped catalog and returns
  structured `CatalogError`s; `lib.rs` converts startup catalog errors into JS errors for the
  fatal error banner. `GalaxyUniverse::generate(seed)` is the test/fixture convenience wrapper
  that panics on invalid catalog data.

## WASM boundary, bridge contract, and data flow

### Generated artifacts and pinned tooling

- **`src/wasm-pkg/`** is generated by `npm run wasm:build`
  (`wasm-pack build crates/galaxy-sim --target web --release --out-dir ../../src/wasm-pkg`) or
  `npm run wasm:dev`. It contains the `.wasm` binary, `galaxy_sim.js` glue, and `.d.ts`
  declarations, and is gitignored. Run it after cloning and after every Rust change before
  typechecking, dev serving, production builds, or the browser smoke test.
- **`scripts/ensure-wasm.mjs`** (`npm run ensure:wasm`) checks for required generated files in
  `src/wasm-pkg/`; `npm run check`, `typecheck`, `test:unit`, `build:web`, and related scripts
  use it to fail with an actionable `npm run wasm:build` message instead of a raw resolution
  error. `npm run wasm:build` itself does not use the guard.
- **`src/engine/bridge.generated.ts`** is committed code generated from the Rust DTOs/enums in
  [`crates/galaxy-sim/src/sim/bridge.rs`](../crates/galaxy-sim/src/sim/bridge.rs) using `ts-rs`.
  `npm run contract:generate` runs `BLESS_BRIDGE_CONTRACT=1 cargo test -p galaxy-sim --test
  bridge_contract` to rewrite it. `npm run contract:check` (also part of `cargo test` and
  `npm run check`) fails when the committed file drifts. Never edit it by hand.
- Toolchain pins are recorded in `rust-toolchain.toml` (Rust **1.99.1** with `rustfmt`,
  `clippy`, and the `wasm32-unknown-unknown` target), `package.json` (`engines.node >=22`,
  `packageManager: npm@11.20.0`), and `.github/actions/setup-toolchain/action.yml` (Rust
  1.99.1, `wasm-pack` **0.15.0**, Node.js 24, npm **11.20.0**, `npm ci`). Both CI and deploy
  workflows use that shared setup action. Production Vite builds set `sourcemap: false`; local
  `vite dev` still serves source maps.

### Boot and frame flow

1. `src/main.ts` installs platform polyfills, resolves the saved reduced-motion preference or
   `prefers-reduced-motion: reduce`, and calls `GalaxyClient.create({ canvas, reduceMotion, ... })`.
2. `GalaxyClient.create` awaits `initWasm()`, constructs `new GalaxyEngine(canvas)`, applies
   `set_reduce_motion(reduceMotion)` before the first tick (and reapplies it after WebGL context
   restoration), and starts the `requestAnimationFrame` loop.
3. Rust requests the WebGL2 context, loads/validates the declarative catalog via
   `GalaxyUniverse::try_generate` (hero systems + procedural galaxy), compiles all shader
   programs/uploads static meshes in `Renderer::new`, and creates `CameraController` starting
   in the `GrandOdyssey` cinematic unless reduced motion immediately takes a calm manual pose.
4. Each RAF tick computes `wall_dt` with the same `[0, 0.08]` clamp and calls
   `engine.tick(wall_dt)`. Rust calls `CameraController::step`, builds a plain
   `sim::frame::RenderFrame`, and calls `Renderer::render`.
5. Every `110 ms` or more (~9 Hz) the client calls `engine.get_telemetry()`, decodes it with
   `decodeTelemetry`, and passes the typed snapshot to `FlightDeckHud`.

### Bridge data flow and validation

- High-frequency input crosses as primitives: `tick(wall_dt)`, `pointer_drag(dx, dy,
  right_button)`, `wheel_zoom(delta_y)`, `set_key_bit(bit, down)`, `resize(width, height)`.
  Commands such as `start_cinematic(scene_id)`, `warp_to_body(_preset)`, `zoom_preset(level)`,
  `set_time_scale`, `set_paused`, `set_show_orbits`, `set_bloom_strength`, and
  `set_reduce_motion` also take plain values. `lib.rs` validates scene ids, preset levels, body
  indices, and finite warps; control clamps share `clamp_time_scale`/`clamp_bloom_strength`.
- Low-frequency structured snapshots are Rust structs serialized with `serde_wasm_bindgen` into
  plain JavaScript objects (not JSON strings):
  - `get_systems_catalog -> Vec<SystemSummary>` — star systems/planets/archetypes/actions.
  - `get_cinematic_scenes -> Vec<SceneSummary>` — ordered scenes with shortcut metadata.
  - `get_zoom_presets -> Vec<ZoomPresetSummary>` — canonical scale/zoom presets.
  - `get_hud_metadata -> HudMetadata` — slider limits/defaults/formatting (`SliderMetadata`),
  - `get_hud_metadata -> HudMetadata` — slider limits/defaults/formatting (`SliderMetadata`),
    quality tier metadata (`QualityMetadata` with tiers/DPR caps/default/coarse-pointer default/
    storage key/adaptive budget), metadata-bound `shortcuts` (`ShortcutBinding` with
    `HudCommandId`), ordered `help` rows, initial scene/paused/orbits state, and
    `default_reduce_motion`.
  - `get_telemetry -> TelemetrySnapshot` — live target/regime/speed/zoom/LOD data plus
    authoritative control state (`mode`, `cinematic_id`, `selected_scene_id`, `time_scale`,
    `paused`, `show_orbits`, `bloom_strength`, `reduce_motion`) and live quality state
    (`quality_tier`, `render_scale`, `adaptive_scale`, `adaptive_state`, `frame_time_ms`,
    `hdr_enabled`, `max_texture_size`).
- DTOs live in `sim/bridge.rs`; enum tags are semantic snake_case values, never display labels.
  HUD copy/metadata (atlas actions, scene shortcuts, zoom preset labels, slider metadata,
  shortcut help) is provided by engine metadata.
- `src/engine/types.ts` re-exports the generated types and derives `ZoomPresetLevel` from
  `ZoomPresetSummary["level"]`. `src/engine/bridge.ts` contains hand-written runtime decoders
  that validate every payload shape, enum, finite number, integer, range, slider invariants,
  and unique shortcut codes at the boundary and throw `BridgeContractError` on malformed data.
  `src/ui/hudContract.ts` defines the narrow `HudClient` interfaces consumed by HUD views;
  `GalaxyClient` wraps every bridge method.
- Contract change workflow: edit `sim/bridge.rs` (and any Rust metadata) → run
  `npm run contract:generate` → update `src/engine/bridge.ts` decoders/validation when fields,
  enums, or ranges change → update consumers/tests → run `npm run contract:check`,
  `npm run test:unit`, and `npm run rust:test`.
- Lifecycle: `GalaxyClient.dispose()` aborts listeners/RAF, clears input state, and calls
  `engine.free()`. On WebGL context loss the client stops the loop; on restoration it frees the
  old engine and constructs a new `GalaxyEngine` (a 10 s timeout reports a fatal error and
  disposes). `beforeunload` triggers cleanup.

## Render passes, resource ownership, and GPU lifecycle

`Renderer` consumes only `sim::frame::RenderFrame` (camera pose, indices, `sim_time`,
`visual_time`, orbits toggle, bloom strength, viewport) and never reads camera input state. Its
passes run inside `Renderer::render` into an offscreen HDR scene target (`RGBA16F` when
`EXT_color_buffer_float` is available, otherwise `RGBA8`):

1. **Pass 1 — sky and galaxy**: clear the scene target, draw the procedural sky dome
   (Milky Way + Rayleigh/Mie planetary sky), decorative deep-sky sky stars, and—when
   `galaxy_alpha > 0.004`—the galaxy pass (volumetric nebulae then galaxy stars) using the
   shared `ScaleSample` handoff weights and view matrix.
2. **Pass 2 — star system**: when `system_alpha > 0.005`, clear depth and draw optional orbit
   path arcs, the animated star photosphere, back-to-front distant/focused planets (gas giants
   always use the procedural sphere path; the focused solid planet is skipped once Pass 3 owns
   its near/far handoff, and distant planets render shared material features plus clouds, rings,
   and atmospheres), and the additive solar corona.
3. **Pass 3 — focused planet handoff**: solid focused bodies blend continuously between the
   distant sphere and the ultra-LOD quadtree across `12..24` radii (preloaded by `30`, retained
   to `36` for residency hysteresis; see `sim::lod`). A focus change fades the near terrain in
   over `0.35 s`, and the previous body's quadtree stays resident for `1.0 s` for quick focus
   reversals. The `PlanetQuadtree` uses the tier's patch grid resolution (`9..17`), max depth,
   and bounded build budget, and crossfades split/merge parents over `0.22 s`. While
   `near_alpha < 1`, the distant sphere is drawn as the opaque base and the quadtree is blended
   over it with patch-local `f64` floating-origin offsets; the distant base and focused terrain
   share one `PlanetMaterial` palette/material block (`render/materials.rs` +
   `render/shaders/common/material.glsl`), and cloud, ring, and atmospheric halo passes use the
   same placement and shaders across the whole band. Telemetry `active_patches` and
   `max_lod_depth` update from the visible leaves and reset to zero when the quadtree path is
   inactive.
4. **Pass 4 — HDR post-processing**: bright-pass extract from the scene target into Bloom A; a
   tier-controlled number (1–3) of ping-pong separable Gaussian blur iterations (A→B horizontal,
   B→A vertical); final ACES Filmic + bloom + vignette composite of scene and Bloom A onto the
   default framebuffer. Bloom targets scale with the tier's bloom fraction (quarter-res for
   Performance, half-res for High/Ultra).

### Quality presets and adaptive scaling

`sim/quality.rs` single-sources the four tiers (`Performance`, `Balanced`, `High`, `Ultra`),
their per-tier cost profiles (render scale, DPR cap, bloom resolution/iterations, shader detail,
point fractions/clamps, quadtree depth/build budget/patch grid), the frame-time hysteresis state
machine, and capability/size clamping helpers. See [docs/quality.md](./quality.md) for the tier
table, adaptive algorithm, benchmark notes, and screenshots.

- `Renderer` owns `QualitySettings` + detected `RenderCapabilities`: `MAX_TEXTURE_SIZE` (queried,
  clamped, default 2048) and `EXT_color_buffer_float` (`RGBA16F` HDR, else explicit `RGBA8` LDR
  fallback reported via `hdr_enabled`). `ensure_targets` allocates the scene FBO at
  `canvas × effective_render_scale` (clamped to max texture) and bloom targets at
  `render_size × bloom_scale`.
- `GalaxyEngine::tick` feeds the sanitized wall delta into the adaptive scaler; `set_quality_tier`
  validates level `0..=3`, resets adaptation, and drops the active and retained quadtrees so the
  next frame rebuilds with the tier's patch grid/depth/build budget. Adaptive resolution changes
  reallocate targets through the existing drop-and-recreate path with no GPU leaks.
- `PlanetQuadtree` takes the tier's grid resolution (`9..=17`), max depth, and bounded build
  budget (`MAX_PATCH_BUILD_BUDGET = 20`); deeper nodes prune/free when depth is lowered, and
  split/merge patches crossfade over `0.22 s` within the near/far handoff band.
  `build_patch_vertices_with_res` keeps the full 17×17 path byte-compatible while low tiers
  submit far fewer vertices/triangles.
- The TypeScript client reads `QualityMetadata` from `get_hud_metadata()` to persist the selected
  tier id under the metadata storage key (validated against metadata tiers, try/catch guarded),
  chooses the coarse-pointer fallback tier when no valid preference exists, and applies each
  tier's DPR cap to the canvas backing store. The Controls dialog renders tier buttons and live
  render-scale/adaptive/frame-time/HDR status from telemetry.

### GPU resource lifecycle

- Low-level GL wrappers in `render/gl.rs` (`Program`, `Mesh`, `Buffer`, `VertexArray`,
  `Texture`, `Renderbuffer`, `Framebuffer`, `ColorFbo`) own their WebGL handles, expose
  idempotent `destroy()`, and call it from `Drop`. `Renderer::destroy()` is also idempotent and
  called from `Drop` and from Rust drop via `engine.free()`.
- Renderer-owned static resources (shader programs, star/nebula/sky/unit-sphere/orbit meshes,
  empty VAO) are created in `Renderer::new` and destroyed together. `RingMeshCache` quantizes
  ring radii, caps at 32 entries, and destroys evicted meshes.
- `PostProcessTargets` owns the scene color FBO, scene depth renderbuffer, and Bloom A/B FBOs.
  `ensure_targets` reallocates them when viewport size changes, dropping the previous targets
  (their `Drop` destroys framebuffers, textures, and renderbuffer). `render_post_process`
  binds/restores state without leaking targets.
- `PlanetQuadtree` owns one shared index buffer plus per-patch meshes. Focus changes move the
  previous body's quadtree to a capped retired list with a short retention timer so quick focus
  reversals reuse GPU data; expired, evicted, or tier-mismatched quadtrees call `destroy()`,
  quadtree merges free child GPU meshes after their crossfade completes, and renderer teardown
  destroys both the active and retired quadtrees. Rebuild/drop frees root patches and the shared
  index buffer.
- Renderer per-frame allocations are minimized with reusable `body_positions_scratch` and
  `planet_order_scratch` vectors returned to the renderer after each frame. No GPU resources
  are created in `sim`, `content`, or `camera`.

## Module dependency direction

The crate enforces a one-way dependency graph (see
[`docs/rust-engine-module-map.md`](./rust-engine-module-map.md) for per-file details):

```text
lib.rs facade
  ├── content/  ──► sim/
  ├── camera/   ──► sim/ + content/
  ├── sim/      (no web_sys, render, camera, or content imports)
  └── render/   ──► sim/ (owns all WebGL resources)
```

- `sim` is deterministic, headless, and WebGL-free; it owns orbital/universe/terrain/scale/time
  math, `RenderFrame`, and bridge DTOs/control limits.
- `content` contains the declarative catalog TOML, catalog validation/compilation, scene
  metadata, and HUD metadata derivation expressed in `sim` types.
- `camera` consumes `sim` + `content`, owns no GL state, and produces `RenderFrame`.
- `render` consumes `sim` types and `RenderFrame`, owns all GPU state, and imports no camera
  controller/input/shortcut logic.

## Extension points

- **Add or edit a world**: add a `[[systems]]` or `[[systems.planets]]` entry in
  [`crates/galaxy-sim/src/content/catalog.toml`](../crates/galaxy-sim/src/content/catalog.toml)
  with a unique slug `id`; omit fields to inherit documented shared/archetype defaults. Moons
  reference an earlier parent by slug (`parent = "hyperion"`) and may specify
  `semi_major_axis_parent_radii` within `MAX_MOON_ORBIT_PARENT_RADII = 100`. Catalog validation
  rejects duplicate IDs/seeds, invalid colors/rings/orbits, unknown/cyclic/out-of-order parents,
  and moon bounds; `GalaxyUniverse::try_generate` surfaces those errors at startup. Update
  `PlanetSummary`, bridge decoders, and documented inventory counts when adding metadata or
  worlds.
- **Add a cinematic scene**: add a `CinematicScene` variant with id, `from_id`, label,
  description, and `DEFAULT` if needed; include it in `all_scene_summaries` (order drives the
  shortcut metadata and combined HUD help range) and choreography in `camera/director.rs`
  (entries and focus switches automatically blend from the current pose through the director's
  deterministic transitions). Keep tests for scene ordering, unique names, valid
  poses/clearance/framing, and update inventory docs when the count changes.
- **Adjust scale limits, presets, or HUD control limits**: edit the single-source constants and
  `preset_alt_radii` in `sim/scale.rs`, plus control limits/defaults in `sim/bridge.rs`
  (`TIME_SCALE_*`, `BLOOM_STRENGTH_*`; `TIME_SCALE_MAX` reuses `sim::time::MAX_TIME_SCALE`).
  `content/scenes.rs::hud_metadata_for_scenes` derives slider/shortcut/help metadata. For zoom
  presets, update `ZoomPreset` metadata and run `npm run contract:generate`; update TypeScript
  decoders/tests, README/architecture values, and `docs_hygiene` tests. Never duplicate preset
  altitudes or control limits in HUD code.
- **Add or change HUD controls/metadata**: edit DTOs/limits/help in `sim/bridge.rs` and
  `content/scenes.rs`, run `npm run contract:generate`, update `src/engine/bridge.ts` decoders,
  bind the UI in `index.html`/`src/ui/views/controlsView.ts` (or relevant view), extend
  `HudCommands`/`HudClient` and `GalaxyClient`, and add unit/e2e coverage. Render values and
  pressed/label state from telemetry; avoid local duplicate flags in `src/ui/hud.ts`.
- **Adjust quality tiers or adaptive behavior**: edit the single-source profiles, adaptive
  constants, and clamping helpers in `sim/quality.rs`; metadata (`HudMetadata.quality`) and
  telemetry follow automatically. Update `docs/quality.md`, the TypeScript contract via
  `npm run contract:generate`, the quality tests in Rust/TS, and regenerate tier screenshots if
  visuals change. The `High` profile is the compatibility reference for the authored look.
- **Add a shader material**: follow [`docs/shaders.md`](./shaders.md): add GLSL stage files
  under `render/shaders/<group>/`, publish composed constants with `concat!`/`include_str!` in
  `render/shaders.rs` (plus composition tests), and compile/link it in `render/mod.rs` using
  `render::gl::Program`. The browser smoke test compiles every program through
  `Renderer::new`.
- **Change a bridge DTO or command**: edit `sim/bridge.rs` (DTOs/enums/metadata), run
  `npm run contract:generate`, update `bridge.ts` runtime validation and any `HudCommands` /
  `HudClient` / `GalaxyClient` plumbing, and add matching Rust/TS tests. For a new command,
  expose a validated method on `GalaxyEngine` in `lib.rs` and wrap it in `GalaxyClient`.
- **Change documented inventory or limits**: update the single-source Rust constants/metadata
  (`sim/universe.rs`, `sim/bridge.rs`, `content/scenes.rs`, `content/catalog.toml`), update
  README/architecture prose, and run `cargo test -p galaxy-sim docs_hygiene` (also included in
  `npm run rust:test` / `npm run test:rust`). The docs test validates counts, limits, HUD
  metadata, toolchain pins, relative Markdown links, and `npm run` script references.

## Verified inventory and limits

These values are checked against the generated universe, scene/zoom/HUD metadata, pinned
toolchain files, and scale/time constants by `crates/galaxy-sim/src/docs_hygiene.rs`:

- **5 curated star systems** containing **15 worlds** (14 planets plus 1 moon across all 7 archetypes).
- **110,000 procedural galaxy stars** plus **5 hero-system landmark stars** (**110,005 galaxy star points**), **820 nebulae** (core clouds and H-II arm clouds), and **6,500 deep-sky background stars**.
- **7 cinematic scenes** and **4 scale/zoom presets**.
- Single altitude range `0.0035..50,000` planet radii; presets `0.012` radii at surface, `0.85`
  for gas giants, `2.1` orbit, `95` system, `29,000` galaxy.
- System/galaxy handoff `4.5..95 AU`; world clock wrap `2π / 0.0005 ≈ 12566.37` s; ornament
  wrap `2π / 0.1 ≈ 62.83` s; wall-delta clamp `[0, 0.08]` s; engine time-scale clamp
  `[0, 200]`.
- HUD metadata: `World Time Scale`: `0–200×` (default `1.0×`, step `0.5×`); `HDR Bloom Intensity`: `0–1.5` (default `0.42`, step `0.02`).
- Render quality: **4 render quality tiers** (`Performance` 0 / `Balanced` 1 / `High` 2 default / `Ultra` 3) with adaptive frame-time scaling (`16.7` ms budget, hysteresis; `High` preserves the authored look).
- Pinned tooling: Rust **1.99.1**, `wasm-pack` **0.15.0**, npm **11.20.0**, Node.js **22+** (CI 24).
