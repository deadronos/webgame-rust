# How Rust, WebAssembly & TypeScript Work Together Here

*(A friendly, hobbyist-level guide to what actually happens under the hood in AETHER)*

If you have ever wondered *"Wait—browsers only run JavaScript, so how is Rust drawing a 3D galaxy and planet mountains at 60 FPS inside a web page?"*—this guide walks you through the exact pipeline used in this project, step by step.

---

## 1. The Big Picture: Who Does What?

Think of the app like a **movie studio with two departments** that talk through a clean, tiny window:

- **Rust (compiled to WebAssembly)** is the **simulation & rendering engine**.
  It generates 110,000 procedural galaxy stars plus 5 hero-system landmark stars, computes orbital mechanics, subdivides planet terrain in 64-bit precision (`f64`), flies the stabilized cinematic camera, and sends WebGL2 draw calls directly to your GPU.
- **TypeScript 7 + HTML/CSS** is the **cockpit HUD & input shell**.
  It creates the `<canvas>`, listens to your mouse, scroll wheel, trackpad, and keyboard, runs `requestAnimationFrame`, and updates the translucent telemetry panels, popovers, and sliders.

```mermaid
flowchart LR
  User["You (Mouse, Wheel, Keys, HUD Buttons)"] --> TS["TypeScript 7 + Vite\n(src/engine/galaxyClient.ts & src/ui/hud.ts)"]
  TS -- "Lightweight commands\n(tick, pointer_drag, wheel_zoom, warp_to_body[_preset])" --> Bridge["wasm-bindgen Glue\n(src/wasm-pkg/galaxy_sim.js + .d.ts)"]
  Bridge <--> WASM["Compiled Rust Engine\n(galaxy_sim_bg.wasm)"]
  WASM -- "Telemetry object snapshot\n(~9x per second)" --> Bridge
  WASM -- "Direct WebGL2 calls\nvia web-sys" --> GPU["Browser WebGL2 / GPU\n(Draws Stars, Planets, Terrain, Bloom)"]
```

**Why split it this way?**
- Heavy math (64-bit noise, quadtree terrain mesh building, 110k procedural star generation, camera physics) runs at near-native speed in Rust/WASM with zero garbage-collection pauses.
- UI layout, popovers, accessibility, and styling stay effortless in normal HTML, CSS, and TypeScript.

---

## 2. How Rust Becomes a Browser Module (`wasm-pack` + `wasm-bindgen`)

Browsers cannot execute `.rs` source files directly—they execute **WebAssembly (`.wasm`)**, a compact binary bytecode format supported by every modern browser.

When you run:

```bash
npm run wasm:build
```

it runs `wasm-pack build crates/galaxy-sim --target web --release --out-dir ../../src/wasm-pkg`. Here is what happens:

1. **`cargo` compiles Rust to `wasm32-unknown-unknown`**
   In `crates/galaxy-sim/Cargo.toml`, `crate-type = ["cdylib", "rlib"]` tells Cargo to emit a standalone WebAssembly binary rather than a normal desktop executable.
2. **`wasm-bindgen` generates the JS + TypeScript bridge**
   Every struct or method in `crates/galaxy-sim/src/lib.rs` marked with `#[wasm_bindgen]` gets a matching JavaScript wrapper AND a TypeScript `.d.ts` type definition file automatically!
3. **`wasm-opt` shrinks and optimizes the binary**
   It optimizes `src/wasm-pkg/galaxy_sim_bg.wasm`; check that generated file for its current size.

The generated folder `src/wasm-pkg/` contains three key files:
- `galaxy_sim_bg.wasm` — the compiled Rust machine code for the browser.
- `galaxy_sim.js` — tiny ES-module glue that loads the `.wasm` file and translates JS calls into WASM function calls.
- `galaxy_sim.d.ts` — exact TypeScript type signatures for `GalaxyEngine` so TypeScript 7 can typecheck every call at compile time!

---

## 3. Starting Up: From `index.html` to a Live WebGL2 Canvas

When you open `http://localhost:5173/`, here is the exact boot sequence:

1. **`index.html` loads `src/main.ts`** via Vite's native ES module dev server.
2. **`src/main.ts` calls `GalaxyClient.create({ canvas, ... })`** in `src/engine/galaxyClient.ts`.
3. **`await initWasm()`** fetches and compiles `galaxy_sim_bg.wasm` in the browser.
   *(Because we built with `--target web`, `galaxy_sim.js` locates the `.wasm` file with `new URL('galaxy_sim_bg.wasm', import.meta.url)`, which Vite 8 bundles automatically in both dev and production builds—no extra WASM bundler plugins needed!)*
4. **`new GalaxyEngine(canvas)`** hands the HTML `<canvas>` DOM element straight to Rust:
   - Inside `crates/galaxy-sim/src/lib.rs`, Rust asks that canvas for a `WebGl2RenderingContext` using the `web-sys` crate (Rust's typed bindings to browser Web APIs).
   - Rust loads the declarative catalog (`content/catalog.toml`) with its validation/default resolution, generates the spiral galaxy, compiles and links the composed GLSL ES 3.00 shader programs (27 material stage files under `render/shaders/` plus shared header/noise/color chunks), uploads the static star/nebula/orbit/sphere vertex buffers, and sets up the HDR Bloom framebuffers.
5. **`GalaxyClient` starts the `requestAnimationFrame` loop** and mounts `FlightDeckHud` (`src/ui/hud.ts`).

---

## 4. What Happens 60 Times Every Second (The Frame Loop)

WebAssembly does **not** have its own `while (true)` loop in the browser—blocking the main thread would freeze the tab! Instead, TypeScript drives the heartbeat with `requestAnimationFrame`, and calls into Rust once per frame:

```ts
// Inside src/engine/galaxyClient.ts
const step = (now: number): void => {
  const elapsed = (now - this.lastTimestamp) / 1000;
  const wallDt = Math.min(Math.max(elapsed, 0), MAX_FRAME_DT_SECONDS); // 0.08 s cap, no minimum
  this.lastTimestamp = now;

  // 1. Tell Rust to advance world/camera clocks, quadtree LOD, and render WebGL2
  this.engine.tick(wallDt);

  // 2. Pull HUD telemetry at ~9 Hz (fast enough for human eyes, zero UI overhead)
  if (now - this.lastTelemetryTime >= 110) {
    this.lastTelemetryTime = now;
    this.onTelemetry(this.getTelemetry());
  }

  requestAnimationFrame(step);
};
```

Inside `engine.tick(wallDt)` in Rust:
1. **`CameraController::step`** advances the world clock by `wallDt × time_scale` (unless paused), keeps separate wall/ornament and cinematic director clocks, integrates the camera in bounded substeps, and checks exact `f64` terrain height so the camera never clips into mountains. World shaders read the wrapped simulation clock, while decorative starfield twinkle reads the ornament clock. Camera, renderer, and HUD telemetry all convert scale through the single `sim/scale.rs` model (planet radii → system AU → galaxy light-years), and the world-space velocity estimator uses rendered system-AU body positions. See the README's *Scale Model* and *Time, Pause & Stepping Semantics* sections for scale/clock ownership, precision wrapping, and stepping policy.
2. **`PlanetQuadtree::update`** (when close to a planet) splits or merges terrain patches around the camera, building up to 16 new high-detail patches per frame in Rust and uploading their vertices to WebGL2.
3. **`Renderer::render`** executes 4 WebGL2 passes:
   - **Pass 1:** Atmospheric sky dome / Milky Way backdrop + 110,000 procedural galaxy stars + 5 hero-system landmark stars + 820 nebulae.
   - **Pass 2:** Star system (animated plasma star, orbital path arcs, distant planets/moons/rings, solar corona).
   - **Pass 3:** Focused planet's blended near/far handoff (distant sphere crossfading into ultra-LOD `f64` quadtree terrain across the transition band), oceans, orbital clouds, planetary rings, and outer atmospheric halo.
   - **Pass 4:** Offscreen HDR Bloom bright-pass → Gaussian blur → ACES Filmic tone mapping onto the screen.

Notice how **zero vertex arrays or pixel buffers cross between JavaScript and Rust every frame**! All heavy data lives inside Rust/WASM linear memory or directly on the GPU.

---

## 5. Crossing the TypeScript ↔ Rust Bridge Cleanly

Every time data crosses between JS and WASM, there is a small conversion cost. This project keeps the bridge **super thin and fast** using two patterns:

### Pattern A: Plain Numbers & Booleans (Fastest — Zero Allocation)
High-frequency input events (mouse drags, scroll wheel ticks, key holds, frame ticks) pass only primitive numbers:

```rust
// Rust (crates/galaxy-sim/src/lib.rs)
#[wasm_bindgen]
impl GalaxyEngine {
    pub fn tick(&mut self, wall_dt_seconds: f64) -> Result<(), JsValue> { ... }
    pub fn pointer_drag(&mut self, dx: f64, dy: f64, right_button: bool) { ... }
    pub fn wheel_zoom(&mut self, delta_y: f64) { ... }
    pub fn set_key_bit(&mut self, bit: u32, down: bool) { ... }
}
```

Primitive numbers (`f64`, `u32`, `bool`) pass straight through WebAssembly CPU registers with practically zero overhead.

### Pattern B: Structured Snapshots via `serde-wasm-bindgen` (Low Frequency)
For richer structured data—like the Star Atlas catalog and HUD control metadata (fetched once when the HUD mounts) or the HUD telemetry readout (fetched ~9 times/sec)—Rust derives `serde::Serialize` on normal structs and converts them into plain JavaScript objects:

```rust
// Rust (crates/galaxy-sim/src/sim/bridge.rs)
#[derive(Serialize, ts_rs::TS)]
pub struct TelemetrySnapshot {
    pub planet_name: String,
    pub planet_archetype: PlanetArchetype,
    pub planet_archetype_label: String,
    pub altitude_display: String,
    pub active_patches: usize,
    // ...
}

pub fn get_telemetry(&self) -> Result<JsValue, JsValue> {
    serde_wasm_bindgen::to_value(&telemetry).map_err(|e| JsValue::from_str(&e.to_string()))
}
```

On the TypeScript side, the bridge DTOs are not hand-mirrored: `crates/galaxy-sim/src/sim/bridge.rs` defines the Rust payloads/enums with `ts-rs`, and `npm run contract:generate` writes `src/engine/bridge.generated.ts` (committed). `src/engine/types.ts` re-exports those generated types and derives `ZoomPresetLevel`, while `src/engine/bridge.ts` validates/decodes every payload at the WASM boundary and throws a `BridgeContractError` on schema drift or malformed enums. `npm run contract:check` (and `cargo test`) fails if the generated contract is stale. HUD views consume a narrow `HudClient` interface (`src/ui/hudContract.ts`) and engine-provided metadata—`get_hud_metadata()` supplies single-source slider limits/defaults/formatting, shortcut bindings, help rows, and initial state, while telemetry carries authoritative `time_scale`, `paused`, `show_orbits`, `bloom_strength`, `mode`, and `selected_scene_id`—so `src/ui/hud.ts` and `src/ui/views/*` never cast WASM results, branch on display labels, or keep duplicate control state. See [docs/architecture.md](./architecture.md) for the full bridge/data-flow contract.

### Memory Cleanup Bonus (`engine.free()`)
Rust objects exposed to JS live in WebAssembly memory, which JavaScript's garbage collector doesn't automatically manage the same way as regular JS objects. That's why `GalaxyClient::dispose()` calls `this.engine.free()` on `beforeunload` to cleanly release Rust's memory; WebGL context restoration also frees the old engine and builds a fresh one.

---

## 6. How Rust Talks to the GPU (`web-sys` + Float32 Views)

You might wonder: *Can WebAssembly call OpenGL/WebGL directly?*
Not directly to hardware—WASM talks to the browser's WebGL2 API through `web-sys` (which calls the browser's native C++ WebGL2 implementation).

One cool trick used in `crates/galaxy-sim/src/render/gl.rs` (`Buffer::upload_f32`) makes uploading geometry to the GPU blazingly fast:

```rust
// crates/galaxy-sim/src/render/gl.rs
pub(crate) fn upload_f32(&self, data: &[f32]) {
    unsafe {
        // Creates a zero-copy JS Float32Array view pointing directly into Rust's WASM memory!
        let view = js_sys::Float32Array::view(data);
        self.gl
            .buffer_data_with_array_buffer_view(Gl::ARRAY_BUFFER, &view, Gl::STATIC_DRAW);
    }
}
```

Instead of copying a vertex vector into a JavaScript array, `Float32Array::view` hands WebGL2 a direct pointer into WebAssembly memory so the browser copies the floats straight to the GPU in one shot.

*(Rule of thumb when using `Float32Array::view`: never allocate more Rust memory while that `view` is alive, because growing WASM memory can move the underlying buffer pointer! Here we immediately upload it to WebGL and drop `view` on the next line, so it's completely safe.)*

---

## 7. Why Rust Uses `f64` While WebGL2 Uses `f32`

WebGL2 shaders only run in 32-bit floats (`f32`), which only have ~7 decimal digits of precision. On a 6,500 km planet, 7 digits of precision means vertices start visibly snapping/jittering to a coarse grid once you zoom down near the surface.

Rust solves this with a **floating-origin trick**:
1. Rust stores the camera position and every terrain patch's center in **64-bit floats (`f64`)** (~15–17 decimal digits—sub-millimeter precision on a planet!).
2. Each terrain patch stores its vertices relative to **its own patch center**.
3. Every frame, Rust subtracts the camera position from each patch center **in `f64` first**, and only converts that tiny leftover offset to `f32` right before sending it to the shader:

```rust
// crates/galaxy-sim/src/render/mod.rs (inside PlanetQuadtree::for_each_visible closure)
let patch_world = rot_d * center_local;
let offset_cam = (patch_world - frame.cam_rel_planet_radii).as_vec3();
prog_terrain.set_vec3(gl, "uPatchOffsetCam", offset_cam);
```

Because `patch_world - cam_pos` is tiny for nearby mountains, the `f32` sent to the GPU retains full millimeter-grade precision—zero jitter from deep space down to mountain peaks!

---

## 8. The Modern Web Tooling Stack (Vite 8, TypeScript 7, Oxlint, Oxfmt)

Each web tool in `package.json` has one crisp job:

| Tool | Role | Command |
| :--- | :--- | :--- |
| **`wasm-pack`** | Compiles `crates/galaxy-sim` → ignored `src/wasm-pkg/` (`.wasm` + `.js` + `.d.ts`); `npm run ensure:wasm` guards missing output | `npm run wasm:build` |
| **TypeScript 7 (`tsc`)** | Native Go-based compiler; typechecks `src/`, `tests/`, and config files against generated WASM `.d.ts`/bridge types in milliseconds | `npm run typecheck` |
| **`oxlint`** | Rust-based linter catching bugs & bad patterns across TS files | `npm run lint` |
| **`oxfmt`** | Rust-based formatter keeping TS/HTML/JSON consistently formatted | `npm run format` |
| **Vite 8** | Instant local dev server (`http://localhost:5173`) & fast ESNext production bundler | `npm run dev` / `npm run build` |
| **Rustfmt / Clippy** | Rust formatting and lint gates, both included in `npm run check` | `npm run rust:fmt:check` / `npm run rust:clippy` |

Notice how TypeScript 7 (`tsc --noEmit`) only **typechecks**, while Vite handles **bundling & serving**—and neither touches your Rust source directly; they just import the generated `src/wasm-pkg/galaxy_sim.js` module like any normal npm package.

---

## 9. Fun Places for Hobbyists to Tinker

Want to experiment and immediately see changes? Keep `npm run dev` running in one terminal, make an edit, and rebuild WASM (`npm run wasm:build`) if you edited Rust (TS/CSS edits hot-reload instantly!):

- **Invent a new planet:** Add a `[[systems.planets]]` entry in `crates/galaxy-sim/src/content/catalog.toml` with a unique slug `id` (give it rings, lava, oceans, or bioluminescence—it automatically appears in the Galactic Atlas HUD once the catalog validates!). Shared/archetype defaults mean you only specify fields you override; moons reference their parent by slug. Update documented inventory counts if you add or remove a world, and see [docs/architecture.md](./architecture.md) for validation rules.
- **Sculpt wilder mountains:** Tweak `max_terrain_relief` in `crates/galaxy-sim/src/content/catalog.toml` or the ridged-noise frequencies in `sample_terrain()` inside `crates/galaxy-sim/src/sim/terrain.rs`.
- **Change atmosphere or lava colors:** Edit the material GLSL under `crates/galaxy-sim/src/render/shaders/` (for example `sky/dome.frag.glsl` or `terrain/terrain.frag.glsl`); `crates/galaxy-sim/src/render/shaders.rs` composes shared chunks and publishes the `&str` constants. See [docs/shaders.md](./shaders.md) for editing and adding materials.
- **Choreograph a new flyover scene:** Add a variant to `CinematicScene` in `crates/galaxy-sim/src/content/scenes.rs` and its choreography in `crates/galaxy-sim/src/camera/director.rs`—scene entries and focus switches blend from the current pose automatically, and the HUD Scenes menu reads `get_cinematic_scenes()` (including order and shortcut metadata) dynamically from Rust, so your new scene shows up automatically!
- **Change bridge payloads, action/zoom metadata, or HUD controls:** Edit the DTOs/limits/help in `crates/galaxy-sim/src/sim/bridge.rs` and `crates/galaxy-sim/src/content/scenes.rs`, run `npm run contract:generate` to refresh `src/engine/bridge.generated.ts`, update runtime decoders in `src/engine/bridge.ts`, and run `npm run contract:check` + `npm run test:unit`. HUD slider bounds/defaults/formatting, shortcut bindings, and help rows all come from `get_hud_metadata()` (`HudMetadata`); telemetry carries the authoritative control state, so views update from telemetry instead of keeping duplicate local flags.
- **Add a new HUD button or slider:** Expose a `#[wasm_bindgen]` setter on `GalaxyEngine` in `crates/galaxy-sim/src/lib.rs`, wrap it in `src/engine/galaxyClient.ts` (implementing `HudCommands`/`HudClient` in `src/ui/hudContract.ts`), extend the relevant metadata DTOs if needed, and wire it through the small view modules in `src/ui/views/`.
