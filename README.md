# AETHER · Seamless Rust Galaxy-to-Surface Web Simulation

A real-time 3D galaxy-to-planet-surface WebGL2 simulation powered by **Rust + WebAssembly**, paired with **TypeScript 7**, **Vite 8**, **oxlint**, and **oxfmt**.

Zoom continuously from **120,000 light-years** above a 110,000-star barred spiral galaxy straight down into star systems, planetary orbits, atmospheres, and **low-altitude `f64` procedural mountain & canyon flyovers**—with zero loading screens or cuts.

## Highlights

- **Seamless Multi-Scale Engine (Rust/WASM)**
  - 110,000 spiral-arm stars, 820 volumetric H-II nebulae & core clouds, 6,500 deep-sky stars, and 5 curated star systems with 15 diverse worlds (Terran, Volcanic, Glacial, Desert, Bioluminescent, Banded Gas Giants, and Cratered Moons).
  - Double-precision (`f64`) adaptive 6-face **Cube-Sphere Quadtree** terrain engine with patch-local floating origins (zero `f32` jitter at surface altitude), finite-difference normals, and seam-hiding skirts.
  - Multi-pass **WebGL2 HDR renderer** with animated star plasma & corona, oceans with specular waves, night-side city lights, glowing molten lava, bioluminescent alien valleys, planetary rings with analytical eclipse shadows, Rayleigh/Mie atmospheric scattering, and HDR Bloom + ACES Filmic tone mapping.
  - **Stabilized Cinematic Camera & 7 Curated Flyovers**: *Grand Galactic Odyssey*, *Aurelia Sunset Flyover*, *Borealis Ring-Shadow Skim*, *Pyros Caldera Magma Run*, *Titanis Under Hyperion*, *Vespera Bioluminescent Dusk*, and *Spiral Galaxy Panorama*.
- **Modern Web Tooling**
  - **TypeScript 7** (`tsc`), **Vite 8**, **oxlint**, and **oxfmt**.
  - Accessible flight-deck HUD with Galactic Atlas & Scenes popovers and instant manual takeover.

## How It Works

New to Rust + WebAssembly in the browser? Read the hobbyist guide:
**[docs/how-rust-and-typescript-work-together.md](./docs/how-rust-and-typescript-work-together.md)**

For the Rust crate layout and dependency direction, see the **[Rust engine module map](./docs/rust-engine-module-map.md)**.

### Scale Model

All spatial units, zoom clamps, presets, progress normalization, and the galaxy/system handoff live in one authoritative module, [`crates/galaxy-sim/src/sim/scale.rs`](./crates/galaxy-sim/src/sim/scale.rs):

- **Frames:** focused-body planet radii, host-star system AU, and galaxy light-years. Physical radii (`radius_km / KM_PER_AU`) are kept distinct from the deliberately stylized visual radii used by the renderer.
- **Zoom range:** the single altitude range is `0.0035..50,000` planet radii; surface, orbit, system, and galaxy presets all resolve through the same model. At maximum zoom every body reaches at least **120,000 light-years** (verified by unit tests).
- **System ↔ galaxy handoff:** the system and galaxy passes crossfade over `4.5..95 AU` from the host star using complementary weights, share one camera direction, and switch coordinate frames only while the incoming pass has zero weight—so there is no hidden coordinate jump. Camera, renderer, and telemetry all read distances from the same `ScaleSample::derive` path.
- **Visual-orbit clearance:** physical orbits stay in true AU for telemetry and validation. Tight moons whose physical orbit lies inside the combined stylized visual spheres (such as Titanis around Hyperion) get a radial visual-only orbit scale for rendering, keeping bodies, rendered orbit paths, and moonrise framing outside the primary's visual volume.
- **Orbital model:** all bodies use explicit Keplerian elements (`OrbitalElements`) shared by body positions, orbit paths, visual framing, and telemetry; velocity is measured from rendered system-AU displacement, not camera-relative motion.

### Time, Pause & Stepping Semantics

- **World / simulation clock (`sim_time`)**: advances by the clamped wall delta × **World Time Scale** unless paused. Drives orbital positions, planetary rotation, terrain phase/clearance, and all world shaders (clouds, ocean waves, star plasma/corona, lava, bioluminescence, gas-giant bands).
- **Visual / ornament clock (`visual_time`)**: decorative starfield/galaxy twinkle only. Continues in real time regardless of pause or world time scale.
- **Cinematic / director clock (`cinematic_time`)**: advances in real time from the current scene start and drives the deterministic cinematic camera spline/flyovers. Camera motion (manual, warp, cinematic) continues while world time is paused.
- **Input / wall clock (`real_time`)**: monotonic wall time fed by `requestAnimationFrame`. The TypeScript boundary clamps frame deltas to `[0, 0.08]` seconds and the Rust engine enforces the same cap defensively; there is intentionally no minimum delta, so pauses/tab suspensions never inject motion. Camera updates integrate in bounded substeps (≤ `1/120` s), and `CameraController::step` is the deterministic stepping entrypoint for tests/replays.
- **Pause (`Space`) and World Time Scale** freeze/scale world time only. Cinematic camera motion, manual flight, and starfield twinkle continue in real time.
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

`npm run check` verifies Rust formatting, Clippy (`-D warnings`), the bridge contract, TypeScript types, `oxlint`, and `oxfmt`. If `src/wasm-pkg/` has not been generated yet, the check scripts stop with a clear message pointing at `npm run wasm:build` instead of a raw TypeScript resolution error.

### Scripts

- `npm run wasm:build` — Compile `crates/galaxy-sim` to optimized WebAssembly (`src/wasm-pkg/`)
- `npm run dev` — Start Vite dev server
- `npm run rust:fmt` / `npm run rust:fmt:check` — Format / verify Rust formatting (`cargo fmt`)
- `npm run rust:clippy` — Lint Rust with Clippy (`-D warnings`)
- `npm run rust:test` (alias `npm run test:rust`) — Run Rust unit tests (`cargo test --workspace`)
- `npm run check` — Rust formatting, Clippy, bridge contract drift check, TypeScript 7 (`tsc --noEmit`), `oxlint`, and `oxfmt --check`
- `npm run test:unit` — Run TypeScript/Vitest unit tests
- `npm run test:e2e` — Run the Playwright Chromium smoke test against the built app
- `npm run build` — Full Rust WASM + TypeScript 7 + Vite production build

See [CONTRIBUTING.md](./CONTRIBUTING.md) for the full test layout, version pins, and CI gate commands.

## Controls

- **Mouse:** Scroll wheel for logarithmic zoom (`120 kly` ↔ surface) · Left-drag to orbit/glide · Right-drag to tilt horizon pitch
- **Keyboard:** `1`–`7` jump to cinematic flyovers · `W`/`S`/`A`/`D`/`Q`/`E` (+ `Shift` boost) free-fly · `C` toggle cinematic · `N` next scene · `Space` pause/resume world simulation (camera & starfield continue) · `O` toggle orbit lines · `H` hide/show HUD

## Deployment

Pushing any `v*` tag triggers [`.github/workflows/deploy.yml`](./.github/workflows/deploy.yml), which runs the CI checks, builds the Rust/WASM package and Vite bundle, and deploys to GitHub Pages. Production builds intentionally emit no source maps (`sourcemap: false` in `vite.config.ts`); the Vite dev server still serves source maps for local debugging.

```bash
git tag v0.1.0
git push origin v0.1.0
```
