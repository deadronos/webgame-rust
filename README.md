# AETHER · Seamless Rust Galaxy-to-Surface Web Simulation

A real-time 3D galaxy-to-planet-surface WebGL2 simulation powered by **Rust + WebAssembly**, paired with **TypeScript 7**, **Vite 8**, **oxlint**, and **oxfmt**.

Zoom continuously from **120,000 light-years** above a 110,000-star barred spiral galaxy straight down into star systems, planetary orbits, atmospheres, and **low-altitude `f64` procedural mountain & canyon flyovers**—with zero loading screens or cuts.

## Highlights

- **Seamless Multi-Scale Engine (Rust/WASM)**
  - 110,000 spiral-arm stars, 820 volumetric H-II nebulae & core clouds, 6,500 deep-sky stars, and 5 curated star systems with 15 diverse worlds (Terran, Volcanic, Glacial, Desert, Bioluminescent, Banded Gas Giants, and Cratered Moons).
  - Double-precision (`f64`) adaptive 6-face **Cube-Sphere Quadtree** terrain engine with patch-local floating origins (zero `f32` jitter at surface altitude), finite-difference normals, and seam-hiding skirts.
  - Multi-pass **WebGL2 HDR renderer** with animated star plasma & corona, oceans with specular waves, night-side city lights, glowing molten lava, bioluminescent alien valleys, planetary rings with analytical eclipse shadows, Rayleigh/Mie atmospheric scattering, and HDR Bloom + ACES Filmic tone mapping.
  - **Stabilized Cinema Gimbal & 7 Curated Flyovers**: *Grand Galactic Odyssey*, *Aurelia Sunset Flyover*, *Borealis Ring-Shadow Skim*, *Pyros Caldera Magma Run*, *Titanis Under Hyperion*, *Vespera Bioluminescent Dusk*, and *Spiral Galaxy Panorama*.
- **Modern Web Tooling**
  - **TypeScript 7** (`tsc`), **Vite 8**, **oxlint**, and **oxfmt**.
  - Accessible flight-deck HUD with Galactic Atlas & Scenes popovers and instant manual takeover.

## How It Works

New to Rust + WebAssembly in the browser? Read the hobbyist guide:
**[docs/how-rust-and-typescript-work-together.md](./docs/how-rust-and-typescript-work-together.md)**

### Scale Model

All spatial units, zoom clamps, presets, progress normalization, and the galaxy/system handoff live in one authoritative module, [`crates/galaxy-sim/src/scale.rs`](./crates/galaxy-sim/src/scale.rs):

- **Frames:** focused-body planet radii, host-star system AU, and galaxy light-years. Physical radii (`radius_km / KM_PER_AU`) are kept distinct from the deliberately stylized visual radii used by the renderer.
- **Zoom range:** the single altitude range is `0.0035..50,000` planet radii; surface, orbit, system, and galaxy presets all resolve through the same model. At maximum zoom every body reaches at least **120,000 light-years** (verified by unit tests).
- **System ↔ galaxy handoff:** the system and galaxy passes crossfade over `4.5..95 AU` from the host star using complementary weights, share one camera direction, and switch coordinate frames only while the incoming pass has zero weight—so there is no hidden coordinate jump. Camera, renderer, and telemetry all read distances from the same `ScaleSample::derive` path.
- **Visual-orbit clearance:** physical orbits stay in true AU for telemetry and validation. Tight moons whose physical orbit lies inside the combined stylized visual spheres (such as Titanis around Hyperion) get a radial visual-only orbit scale for rendering, keeping bodies, rendered orbit paths, and moonrise framing outside the primary's visual volume.

## Local Development

Prerequisites: Rust (`wasm32-unknown-unknown` target), `wasm-pack`, and Node.js 22+.

```bash
npm install
npm run wasm:build
npm run dev
```

### Scripts

- `npm run wasm:build` — Compile `crates/galaxy-sim` to optimized WebAssembly (`src/wasm-pkg/`)
- `npm run dev` — Start Vite dev server
- `npm run check` — Run TypeScript 7 (`tsc --noEmit`), `oxlint`, and `oxfmt --check`
- `npm run test:rust` — Run Rust unit tests (`cargo test --workspace`)
- `npm run test:unit` — Run TypeScript/Vitest unit tests
- `npm run test:e2e` — Run the Playwright Chromium smoke test against the built app
- `npm run build` — Full Rust WASM + TypeScript 7 + Vite production build

See [CONTRIBUTING.md](./CONTRIBUTING.md) for the full test layout and CI gate commands.

## Controls

- **Mouse:** Scroll wheel for logarithmic zoom (`120 kly` ↔ surface) · Left-drag to orbit/glide · Right-drag to tilt horizon pitch
- **Keyboard:** `1`–`7` jump to cinematic flyovers · `W`/`S`/`A`/`D`/`Q`/`E` (+ `Shift` boost) free-fly · `C` toggle cinematic · `N` next scene · `Space` pause orbits · `O` toggle orbit lines · `H` hide/show HUD

## Deployment

Pushing any `v*` tag triggers [`.github/workflows/deploy.yml`](./.github/workflows/deploy.yml), which builds the Rust/WASM package, runs TypeScript 7 / `oxlint` / `oxfmt` checks, builds the Vite bundle, and deploys to GitHub Pages:

```bash
git tag v0.1.0
git push origin v0.1.0
```
