# AETHER · Seamless Rust Galaxy-to-Surface Web Simulation

A real-time 3D galaxy-to-planet-surface WebGL2 simulation powered by **Rust + WebAssembly**, paired with **TypeScript 7**, **Vite 8**, **oxlint**, and **oxfmt**.

Zoom continuously from **120,000+ light-years** above a barred spiral galaxy of 110,000 procedural stars straight down into star systems, planetary orbits, atmospheres, and **low-altitude `f64` procedural mountain & canyon flyovers**—with no page loads or asset streaming. The system↔galaxy handoff crossfades between frames, and the looping *Grand Odyssey* cinematic closes seamlessly back into its opening galaxy sweep through a bounded high-altitude loop transition at the end of its 126 s cycle.

## Highlights

- **Seamless Multi-Scale Engine (Rust/WASM)**
  - 110,000 procedural galaxy stars plus 5 hero-system landmark stars (110,005 galaxy points), 820 nebulae, 6,500 deep-sky stars, and 5 curated star systems with 15 worlds (Terran, Volcanic, Glacial, Desert, Bioluminescent, Banded Gas Giants, and Cratered Moons), authored in validated declarative TOML.
  - Double-precision (`f64`) adaptive 6-face **Cube-Sphere Quadtree** terrain engine with patch-local floating origins (zero `f32` jitter at surface altitude), finite-difference normals, and seam-hiding skirts.
  - Multi-pass **WebGL2 HDR renderer** with animated star plasma & corona, oceans with specular waves, night-side city lights, glowing molten lava, bioluminescent alien valleys, planetary rings with analytical eclipse shadows, Rayleigh/Mie atmospheric scattering, and HDR Bloom + ACES Filmic tone mapping.
  - **Stabilized Cinematic Camera & 7 Curated Flyovers**: *Grand Galactic Odyssey*, *Aurelia Sunset Flyover*, *Borealis Ring-Shadow Skim*, *Pyros Caldera Magma Run*, *Titanis Under Hyperion*, *Vespera Bioluminescent Dusk*, and *Spiral Galaxy Panorama*.
- **Modern Web Tooling**
  - **TypeScript 7** (`tsc`), **Vite 8**, **oxlint**, and **oxfmt**.
  - Accessible, metadata-driven flight-deck HUD with Galactic Atlas & Scenes popovers, engine-authoritative control state (sliders, shortcuts, help, pause/orbit/bloom/reduced-motion state), safe-area responsive layout, self-hosted fonts, and seamless manual takeover.
  - **4 render quality tiers** (`Performance`/`Balanced`/`High`/`Ultra`) with persisted preference, DPR caps, bloom/point/quadtree budgets, explicit HDR/LDR fallback, and hysteretic adaptive frame-time scaling exposed in telemetry/UI — see [docs/quality.md](./docs/quality.md).

## How It Works

New to Rust + WebAssembly in the browser? Read the hobbyist guide:
**[docs/how-rust-and-typescript-work-together.md](./docs/how-rust-and-typescript-work-together.md)**

For the Rust crate layout and dependency direction, see the **[Rust engine module map](./docs/rust-engine-module-map.md)**. For coordinate/scale frames, clock contracts, WASM data flow, render/GPU ownership, and extension points, see **[docs/architecture.md](./docs/architecture.md)**. For HUD contrast, self-hosted fonts, reduced-motion behavior, focus management, and automated accessibility checks, see **[docs/accessibility.md](./docs/accessibility.md)**.

### Scale Model

All spatial units, zoom clamps, presets, progress normalization, and the galaxy/system handoff live in one authoritative module, [`crates/galaxy-sim/src/sim/scale.rs`](./crates/galaxy-sim/src/sim/scale.rs):

- **Frames:** focused-body planet radii, host-star system AU, and galaxy light-years. Physical radii (`radius_km / KM_PER_AU`) are kept distinct from the deliberately stylized visual radii used by the renderer; tight-moon visual clearance scales only rendered parent-relative moon offsets, never physical orbits.
- **Zoom range:** the single altitude range is `0.0035..50,000` planet radii; presets resolve through the same model (`0.012` radii at surface, `0.85` for gas giants, `2.1` orbit, `95` system, `29,000` galaxy). At maximum zoom every body reaches at least **120,000 light-years** (verified by unit tests).
- **System ↔ galaxy handoff:** the system and galaxy passes crossfade over `4.5..95 AU` from the host star using complementary weights, share one camera direction, and switch coordinate frames only while the incoming pass has zero weight—so there is no hidden coordinate jump. Camera, renderer, and telemetry all read distances from the same `ScaleSample::derive` path.
- **Visual-orbit clearance:** physical orbits stay in true AU for telemetry and validation. Tight moons whose physical orbit lies inside the combined stylized visual spheres (such as Titanis around Hyperion) get a radial visual-only orbit scale for rendering, keeping bodies, rendered orbit paths, and moonrise framing outside the primary's visual volume.
- **Orbital model:** all bodies use explicit Keplerian elements (`OrbitalElements`) shared by body positions, orbit paths, visual framing, and telemetry; velocity is measured from rendered system-AU displacement, not camera-relative motion.

### Time, Pause & Stepping Semantics

- **World / simulation clock (`sim_time`)**: advances by the clamped wall delta × **World Time Scale** unless paused. Drives orbital positions, planetary rotation, terrain phase/clearance, and all world shaders (clouds, ocean waves, star plasma/corona, lava, bioluminescence, gas-giant bands).
- **Visual / ornament clock (`visual_time`)**: decorative starfield/galaxy twinkle only. Continues in real time regardless of pause or world time scale.
- **Cinematic / director clock (`cinematic_time`)**: advances in real time from the current scene start and drives the deterministic cinematic camera spline/flyovers. Scene changes and manual takeover blend from the current camera pose over short deterministic, frame-rate-independent transitions; *Grand Odyssey* uses bounded high-altitude transfer arcs between chapters and its 126 s loop closes on the exact opening pose. Camera motion (manual, warp, cinematic) continues while world time is paused.
- **Input / wall clock (`real_time`)**: monotonic wall time fed by `requestAnimationFrame`. The TypeScript boundary clamps frame deltas to `[0, 0.08]` seconds and the Rust engine enforces the same cap defensively; there is intentionally no minimum delta, so pauses/tab suspensions never inject motion. Camera updates integrate in bounded substeps (≤ `1/120` s), and `CameraController::step` is the deterministic stepping entrypoint for tests/replays.
- **Pause (`Space`) and World Time Scale** freeze/scale world time only. The HUD slider uses engine metadata (`[0, 200]`); `set_time_scale` clamps finite values to `[0, 200]` and maps non-finite input to `0`. Cinematic camera motion, manual flight, and starfield twinkle continue in real time, and paused telemetry reports zero world speed.
- **Precision wrapping**: `sim_time` wraps at `2π / 0.0005 ≈ 12566.37` s (all authored orbital mean motions, rotation rates, and world-shader rates are integer multiples of `0.0005` rad/s) and `visual_time` wraps at `2π / 0.1 ≈ 62.83` s, preserving phase continuity for arbitrarily long sessions.

## Local Development

Prerequisites (pinned for reproducible local/CI builds):

- Rust **1.99.1** with `rustfmt`, `clippy`, and the `wasm32-unknown-unknown` target — `rust-toolchain.toml` selects this automatically via `rustup`
- [`wasm-pack`](https://rustwasm.github.io/wasm-pack/) **0.15.0**
- Node.js **22+** (CI uses Node.js 24) and npm **11.20.0** (`packageManager` in `package.json`)

```bash
npm ci
npm run wasm:build
npm run check
npm run dev
```

`src/wasm-pkg/` is generated by `npm run wasm:build` and ignored by git; rerun it after any Rust change before typechecking, building, or running the browser smoke test. `npm run check` verifies Rust formatting, Clippy (`-D warnings`), the bridge contract, TypeScript types, `oxlint`, and `oxfmt`. If `src/wasm-pkg/` has not been generated yet, the check/test/typecheck scripts run `npm run ensure:wasm` and stop with a clear message pointing at `npm run wasm:build` instead of a raw TypeScript resolution error.

### Scripts

- `npm run wasm:build` — Compile `crates/galaxy-sim` to optimized WebAssembly in ignored `src/wasm-pkg/`
- `npm run ensure:wasm` — Verify generated `src/wasm-pkg/` files exist (actionable missing-WASM guard used by checks/tests/builds)
- `npm run dev` — Start the Vite dev server using the built `src/wasm-pkg/`
- `npm run contract:generate` — Regenerate committed `src/engine/bridge.generated.ts` from the Rust DTOs
- `npm run contract:check` — Verify the generated TypeScript bridge contract is current
- `npm run rust:fmt` / `npm run rust:fmt:check` — Format / verify Rust formatting (`cargo fmt`)
- `npm run rust:clippy` — Lint Rust with Clippy (`-D warnings`)
- `npm run rust:test` (alias `npm run test:rust`) — Run Rust unit/integration tests (`cargo test --workspace`), including documentation hygiene checks
- `npm run check` — Run `ensure:wasm`, Rustfmt check, Clippy, bridge contract drift check, TypeScript 7 (`tsc --noEmit`), `oxlint`, and `oxfmt --check`
- `npm run check:rust` / `npm run check:ts` — Run just the Rust or TypeScript halves of `npm run check`
- `npm run test:unit` — Run TypeScript/Vitest unit tests
- `npm run test:e2e` — Run the Playwright Chromium smoke test against the built app
- `npm run build` — Full optimized WASM + TypeScript typecheck + Vite production build (`build:web` runs `ensure:wasm` + typecheck + Vite only)

See [CONTRIBUTING.md](./CONTRIBUTING.md) for the full test layout, version pins, and CI gate commands.

## Controls

- **Mouse / touch:** Scroll or pinch for logarithmic zoom (`120 kly+` ↔ surface) · Left-drag to orbit/glide · Right-drag (or `Shift`+drag) to tilt horizon pitch
- **Keyboard:** `1`–`7` jump to cinematic flyovers · `W`/`S`/`A`/`D` (or arrow keys) / `Q`/`E` (+ `Shift` boost) free-fly · `C` toggle cinematic · `N` next scene · `Space` pause/resume world simulation (camera & starfield continue) · `O` toggle orbit lines · `H` hide/show HUD
- **HUD:** Toolbar buttons `Cinematic`, `Next Scene`, zoom presets `Surface`/`Orbit`/`System`/`Galaxy`, `Pause`/`Resume`, `Orbits`, `Atlas`, `Scenes`, `Controls`, and `Hide HUD`. The Controls dialog renders slider limits/defaults/formatting, **Reduce camera motion**, render quality tiers, and shortcut help from engine metadata (`get_hud_metadata()`): `World Time Scale`: `0–200×` (default `1.0×`, step `0.5×`); `HDR Bloom Intensity`: `0–1.5` (default `0.42`, step `0.02`). **Render Quality** tiers (`Performance`/`Balanced`/`High` default/`Ultra`) persist across reloads and show live render scale, adaptive state, frame time vs budget, and HDR/LDR status from telemetry (see [docs/quality.md](./docs/quality.md)). Telemetry drives pressed/label state and values (`time_scale`, `paused`, `show_orbits`, `bloom_strength`, `reduce_motion`, `quality_tier`, `render_scale`, `adaptive_scale`, `adaptive_state`, `frame_time_ms`, `hdr_enabled`, `max_texture_size`, `mode`, `selected_scene_id`); pausing announces `World simulation paused`.
- **Reduced motion & keyboard focus:** `prefers-reduced-motion: reduce` starts in calm manual flight instead of continuous cinematic movement, and the Controls dialog's persisted **Reduce camera motion** setting overrides it per device. The canvas is keyboard-focusable with visible focus, `H` hides/shows the HUD with focus transfer to the restore chip and back, and overlays restore focus to their trigger. See [docs/accessibility.md](./docs/accessibility.md).

## Deployment

Pushing any `v*` tag (or manually dispatching the workflow) triggers [`.github/workflows/deploy.yml`](./.github/workflows/deploy.yml). It runs the full reusable `.github/workflows/ci.yml` check suite, then rebuilds the Rust/WASM package, typechecks TypeScript, builds the Vite bundle with the repository base path for GitHub Pages, and deploys `dist/`. Both workflows use `.github/actions/setup-toolchain/action.yml` for the pinned Rust/wasm-pack/Node/npm toolchain. Production Vite builds intentionally emit no source maps (`sourcemap: false` in `vite.config.ts`); the Vite dev server still serves source maps for local debugging.

```bash
git tag v0.1.0
git push origin v0.1.0
```
