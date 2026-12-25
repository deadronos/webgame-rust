# Contributing

Thanks for helping improve AETHER. This guide describes the local checks, test layout, and CI gates that every pull request must pass.

## Prerequisites

- Rust stable with the `wasm32-unknown-unknown` target, `rustfmt`, and `clippy`
- [`wasm-pack`](https://rustwasm.github.io/wasm-pack/)
- Node.js 22+ (CI uses Node.js 24)

```bash
rustup target add wasm32-unknown-unknown
rustup component add rustfmt clippy
cargo install wasm-pack
npm ci
npm run wasm:build
```

To run browser smoke tests locally, install Playwright's Chromium once:

```bash
npx playwright install --with-deps chromium
```

## Commands

| Command | What it checks |
| --- | --- |
| `npm run wasm:build` | Builds the optimized Rust/WASM package into `src/wasm-pkg/` (required before TypeScript tests/builds). |
| `npm run contract:generate` | Regenerates `src/engine/bridge.generated.ts` from the Rust DTOs in `crates/galaxy-sim/src/sim/bridge.rs` (`ts-rs`). |
| `npm run contract:check` | Fails if the committed TypeScript bridge contract drifts from the Rust DTO definitions. Also runs inside `npm run check` and `cargo test`. |
| `npm run check` | Bridge contract drift check, TypeScript typecheck (`tsc --noEmit`), `oxlint`, and `oxfmt --check`. |
| `npm run test:rust` | Rust unit tests (`cargo test --workspace`). |
| `npm run test:unit` | TypeScript unit tests via Vitest + happy-dom (`vitest run`). |
| `npm run test:unit:watch` | Vitest watch mode for local TDD. |
| `npm run build:web` | Typechecks and builds the production Vite bundle into `dist/`. Requires `npm run wasm:build` first. |
| `npm run test:e2e` | Playwright browser smoke test against the built app served by `vite preview` on port 4173. Run `npm run wasm:build && npm run build:web` first (or `npm run build`). |
| `npm run build` | Full pipeline: optimized WASM build, TypeScript typecheck, and production Vite build. |

Rust formatting and linting match the CI gate:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
npm run test:rust
```

Unit tests, formatting, and checks:

```bash
npm run format
npm run check
npm run test:unit
```

Browser smoke test:

```bash
npm run wasm:build
npm run build:web
npm run test:e2e
```

## Test locations and coverage

- `crates/galaxy-sim/src/{sim,render,camera,content}/**/*.rs` (`#[cfg(test)]` modules; see [`docs/rust-engine-module-map.md`](./docs/rust-engine-module-map.md) for module responsibilities and dependency direction)
  - `sim/math.rs`: SplitMix64 PRNG determinism/ranges/Gaussian moments, interpolation helpers, Perlin/fBm/ridged/crater noise bounds, spectral colors.
  - `sim/bridge.rs`: single-source Rust bridge DTOs/enums (`ts-rs` + `serde`), generated TypeScript contract, zoom-preset/planet-action metadata, and gas-giant action copy.
  - `sim/universe.rs`: deterministic galaxy generation, population and coordinate bounds, system/planet catalog summaries, orbit and moon positioning, world-time wrap rate grid, hex colors.
  - `sim/terrain.rs` + `render/terrain.rs`: procedural terrain finiteness/bounds/determinism across all archetypes, ocean radius clamping, cube-sphere face seams, quadtree split/merge hysteresis and max-depth behavior, node partitioning.
  - `sim/scale.rs`: unit-frame conversions, physical vs. stylized visual radii, zoom clamps/progress monotonicity, preset regime reachability, documented system/galaxy handoff weights and continuity, README 120,000 ly reachability for every body, visual-orbit framing, and render/telemetry scale-path parity.
  - `sim/transform.rs`: planet rotation matrix helpers and scale-model visual radius regression checks.
  - `content/scenes.rs`: scene catalog metadata (including order and shortcut fields) matching the `CinematicScene` enum.
  - `render/gl.rs`: vertex layouts, uniform name normalization/cache, GL state tracking/snapshots, and shared draw helpers.
  - `render/shaders.rs`: composed GLSL header/order checks and shared noise/color chunk deduplication guards. GLSL sources live under `crates/galaxy-sim/src/render/shaders/`; see [docs/shaders.md](docs/shaders.md) for layout and how to edit/add materials.
  - `render/meshes.rs` + `render/resources.rs`: rendered orbit-path parity, ring-cache key quantization, and renderer resource bundle behavior.
  - `camera/*.rs`: cinematic targets, manual control handoff, zoom presets, pointer/wheel/key input, terrain clearance invariants, warp transitions, deterministic cinematic pose validity, telemetry regimes/unit formatting, zoom progress, render-frame scale parity, world-space velocity estimator/reset/smoothing, pause/time-scale clock scoping, bounded delta/stepping determinism, and orbit/rotation/ornament wrap continuity.
- `crates/galaxy-sim/tests/bridge_contract.rs`
  - `generated_typescript_contract_is_current`: verifies `src/engine/bridge.generated.ts` matches the Rust `sim::bridge` DTO definitions (`npm run contract:generate` / `contract:check`).
- `tests/unit/*.test.ts`
  - `galaxyClient.test.ts`: mocked WASM engine lifecycle, RAF loop and telemetry throttling, shared wall-delta clamp/zero-delta/tab-visibility timestamp reset, resize handling, dispose cleanup, key-bit mapping, shortcut guards, pointer drag/pinch/wheel input, and fail-fast decoding of malformed bridge payloads.
  - `bridgeContract.test.ts`: runtime validation/decoding of generated bridge DTOs (summaries, telemetry, scenes, zoom presets) including invalid enum/field/preset handling.
  - `hud.test.ts`: HUD rendering from the real `index.html` fixture, telemetry updates, highlights, shortcuts, toolbar buttons, metadata-driven atlas actions/scenes/zoom presets, world-time copy/sliders, atlas warps, and scene launch controls using a fake `HudClient`.
  - `polyfills.test.ts`: conditional popover/invoker polyfill loading and toolbar focusgroup fallback (keyboard navigation, orientation, RTL).
- `tests/e2e/smoke.spec.ts`
  - Headless Chromium with WebGL2: loads the production bundle (compiling and linking every shader program through `Renderer::new`), verifies the canvas draws non-blank pixels with no console/page errors, exercises zoom presets, scene switching, pause/orbits, controls sliders, HUD toggle, resize, and `beforeunload` dispose.

## CI gates

- `.github/workflows/ci.yml` runs on pushes to `main` and on `pull_request`. It is also a reusable workflow (`workflow_call`) invoked by `.github/workflows/deploy.yml` before the GitHub Pages deployment build, so release tags are checked through the deploy workflow rather than running CI twice.
- CI runs Rust formatting, `clippy -D warnings`, Rust tests, the WASM build, the generated bridge contract drift check, `npm run check` (which also runs the drift check), TypeScript unit tests, the production Vite build, and the Chromium browser smoke test.
- The smoke test fails on uncaught page errors, console errors, failed requests, missing/lost WebGL2 contexts, or a blank canvas frame.
- Playwright reports and test results are uploaded as workflow artifacts when a browser test fails.

## Notes on test behavior

- Unit tests use deterministic fake clocks, animation-frame queues, `ResizeObserver` stubs, mocked WASM bindings, and a fake `HudClient`; no network access is required.
- `src/engine/bridge.generated.ts` is committed code generated by `npm run contract:generate` from `crates/galaxy-sim/src/sim/bridge.rs`; do not edit it by hand. Run `npm run contract:generate` after changing bridge DTOs or metadata, and `npm run contract:check` (included in `npm run check` and `cargo test`) in CI/local checks. The generated file is intentionally excluded from oxfmt/oxlint.
- The browser smoke test intercepts external font requests so it does not depend on network access to Google Fonts.
- Some behavior around repeated keydown events, disposal of canvas-level listeners, and client hardening is intentionally tracked in follow-up issues; tests encode the current behavior without expanding the scope of this test work.
