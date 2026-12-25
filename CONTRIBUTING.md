# Contributing

Thanks for helping improve AETHER. This guide describes the local checks, test layout, and CI gates that every pull request must pass.

Before changing runtime behavior, read [docs/architecture.md](./docs/architecture.md) for coordinate/scale frames, time clocks, the WASM/bridge contract, render/GPU resource ownership, and extension points; per-file responsibilities and dependency rules live in [docs/rust-engine-module-map.md](./docs/rust-engine-module-map.md).

## Prerequisites

Pinned versions are recorded in `rust-toolchain.toml`, `package.json` (`engines`, `packageManager`), and `.github/actions/setup-toolchain/action.yml`:

- Rust **1.99.1** with `rustfmt`, `clippy`, and the `wasm32-unknown-unknown` target (`rustup` selects `rust-toolchain.toml` automatically in the repo)
- [`wasm-pack`](https://rustwasm.github.io/wasm-pack/) **0.15.0**
- Node.js **22+** (CI uses Node.js 24) and npm **11.20.0**

```bash
rustup show
cargo install wasm-pack --version 0.15.0 --locked
npm ci
npm run wasm:build
```

`rustup show` installs the pinned toolchain, components, and target from `rust-toolchain.toml` if needed. `npm run wasm:build` must run before TypeScript checks, tests, and builds; `src/wasm-pkg/` is generated and ignored by git, and `npm run ensure:wasm` makes missing output fail with an actionable message telling you to run it.

To run browser smoke tests locally, install Playwright's Chromium once:

```bash
npx playwright install --with-deps chromium
```

## Commands

| Command | What it checks |
| --- | --- |
| `npm run wasm:build` | Builds the optimized Rust/WASM package into ignored `src/wasm-pkg/` (required before TypeScript checks/tests/builds; `npm run ensure:wasm` guards this with an actionable error). |
| `npm run ensure:wasm` | Verifies generated `src/wasm-pkg/` files exist; fails with a `npm run wasm:build` hint when missing. |
| `npm run contract:generate` | Regenerates `src/engine/bridge.generated.ts` from the Rust DTOs in `crates/galaxy-sim/src/sim/bridge.rs` (`ts-rs`). |
| `npm run contract:check` | Fails if the committed TypeScript bridge contract drifts from the Rust DTO definitions. Also runs inside `npm run check` and `cargo test`. |
| `npm run rust:fmt` / `npm run rust:fmt:check` | Formats / verifies formatting for all Rust code (`cargo fmt --all` / `--check`). |
| `npm run rust:clippy` | Lints all Rust workspace targets with Clippy and denies warnings (`cargo clippy --workspace --all-targets -- -D warnings`). |
| `npm run rust:test` | Rust unit/integration tests (`cargo test --workspace`), including the docs hygiene checks. |
| `npm run check` | Full standard gate (`ensure:wasm`): Rustfmt check, Clippy, bridge contract drift check, TypeScript typecheck (`tsc --noEmit`), `oxlint`, and `oxfmt --check`. Requires generated `src/wasm-pkg/`. |
| `npm run check:rust` / `npm run check:ts` | Run just the Rust or TypeScript halves of `npm run check` (after `ensure:wasm` when invoked via `check`). |
| `npm run test:rust` | Alias for `npm run rust:test`. |
| `cargo test -p galaxy-sim docs_hygiene` | Runs only the documentation hygiene tests: documented inventory counts/limits/tooling pins against Rust constants and generated metadata, relative Markdown links, and documented `npm run` script references. |
| `npm run test:unit` | TypeScript unit tests via Vitest + happy-dom (`vitest run`). Requires generated `src/wasm-pkg/`. |
| `npm run test:unit:watch` | Vitest watch mode for local TDD. |
| `npm run build:web` | Verifies generated `src/wasm-pkg/`, typechecks, and builds the production Vite bundle into `dist/`. Requires `npm run wasm:build` first. |
| `npm run test:e2e` | Playwright browser smoke test against the built app served by `vite preview` on port 4173. Run `npm run wasm:build && npm run build:web` first (or `npm run build`). |
| `npm run build` | Full pipeline: optimized WASM build, TypeScript typecheck, and production Vite build (`sourcemap: false`). |

Rust formatting, linting, and tests use the same npm scripts as CI:

```bash
npm run rust:fmt:check
npm run rust:clippy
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

## Adding content and features

- **Worlds/planets/moons:** add a `[[systems]]` or `[[systems.planets]]` entry in `crates/galaxy-sim/src/content/catalog.toml` with a unique slug `id`; omitted fields inherit shared/archetype defaults documented in the TOML header and resolved in `content/catalog.rs`. Moons reference an earlier parent by slug (`parent = "hyperion"`) and may use `semi_major_axis_parent_radii` within `MAX_MOON_ORBIT_PARENT_RADII = 100` parent radii. `content/catalog.rs` validates slugs, duplicates, colors, rings, orbits, parent order/cycles, and moon bounds; `GalaxyUniverse::try_generate` surfaces catalog errors through the bridge. Update README/architecture inventory counts if the total changes.
- **Cinematic scenes:** add a `CinematicScene` variant/id/`from_id`/label/description, include it in `all_scene_summaries` in display order (this generates shortcut metadata and HUD help), and add its selection target and choreography in `crates/galaxy-sim/src/camera/director.rs`. Keep scene order/shortcut tests and inventory docs in sync.
- **Scale presets/limits and HUD control metadata:** edit scale constants/preset altitudes in `crates/galaxy-sim/src/sim/scale.rs`, and HUD slider limits/defaults in `crates/galaxy-sim/src/sim/bridge.rs` (`TIME_SCALE_*`, `BLOOM_STRENGTH_*`; `TIME_SCALE_MAX` reuses `sim::time::MAX_TIME_SCALE`). `content/scenes.rs::hud_metadata_for_scenes` derives `HudMetadata` (sliders, shortcut bindings, help rows, initial state). Run `npm run contract:generate`, update `src/engine/bridge.ts` decoders/tests, and keep README/architecture limits in sync.
- **Bridge DTOs or commands:** edit `crates/galaxy-sim/src/sim/bridge.rs`, run `npm run contract:generate`, update runtime decoders/validators in `src/engine/bridge.ts` (and `HudCommands`/`HudClient`/`GalaxyClient` plumbing if needed), then run `npm run contract:check` and the Rust/TS tests. See [docs/architecture.md](./docs/architecture.md#extension-points) for details.
- **HUD controls and metadata:** add static elements in `index.html` if needed, bind them in `src/ui/views/controlsView.ts` or the relevant view, and keep all control values/labels authoritative: `get_hud_metadata()` supplies slider ranges/defaults/formatting, shortcut bindings, help rows, and initial state; telemetry carries current `time_scale`, `paused`, `show_orbits`, `bloom_strength`, `mode`, and `selected_scene_id`. Avoid adding duplicate local flags in `src/ui/hud.ts`.
- **Shaders:** follow [docs/shaders.md](./docs/shaders.md).

## Generated and ignored files

- **Committed generated code:** `src/engine/bridge.generated.ts` is generated by `npm run contract:generate` from `crates/galaxy-sim/src/sim/bridge.rs`; do not edit it by hand. `Cargo.lock` and `package-lock.json` are committed dependency locks; `crates/galaxy-sim/src/content/catalog.toml` is authored data, not generated.
- **Ignored build artifacts:** `src/wasm-pkg/` (from `npm run wasm:build` / `wasm:dev`), `dist/`, `target/`, `node_modules/`, and Playwright outputs (`playwright-report/`, `test-results/`) are ignored via `.gitignore`. Run `npm run wasm:build` after cloning and after Rust changes; do not commit `src/wasm-pkg/`.
- **Production source maps:** `vite.config.ts` sets `sourcemap: false` so production GitHub Pages bundles omit source maps; local `vite dev` still serves them.

## Test locations and coverage

- `crates/galaxy-sim/src/**/*.rs` (`#[cfg(test)]` modules; see [`docs/rust-engine-module-map.md`](./docs/rust-engine-module-map.md) for module responsibilities and dependency direction)
  - `lib.rs`: WASM command validation for scene ids, zoom preset levels, body indices, and finite warp altitudes; `get_hud_metadata` bridge exposure; catalog startup validation path.
  - `docs_hygiene.rs`: documented inventory counts/limits/HUD metadata/tooling pins against the generated universe, metadata, Rust constants, and pinned files; relative Markdown link targets; and `npm run` script references in README/CONTRIBUTING/docs.
  - `sim/math.rs`: SplitMix64 PRNG determinism/ranges/Gaussian moments, interpolation helpers, Perlin/fBm/ridged/crater noise bounds, spectral colors.
  - `sim/bridge.rs`: single-source Rust bridge DTOs/enums (`ts-rs` + `serde`), generated TypeScript contract, zoom-preset/planet-action metadata, HUD metadata DTOs, shared control limits/clamps, and gas-giant action copy.
  - `sim/universe.rs`: deterministic galaxy generation, population and coordinate bounds, system/planet catalog summaries, orbit and moon positioning, world-time wrap rate grid, hex colors.
  - `sim/terrain.rs` + `render/terrain.rs`: procedural terrain finiteness/bounds/determinism across all archetypes, ocean radius clamping, cube-sphere face seams, quadtree split/merge hysteresis and max-depth behavior, node partitioning.
  - `sim/scale.rs`: unit-frame conversions, physical vs. stylized visual radii, zoom clamps/progress monotonicity, preset regime reachability, documented system/galaxy handoff weights and continuity, README 120,000 ly reachability for every body, visual-orbit framing, and render/telemetry scale-path parity.
  - `sim/transform.rs`: planet rotation matrix helpers and scale-model visual radius regression checks.
  - `content/catalog.rs` + `content/catalog.toml`: declarative star-system/planet catalog loading, defaults, slug/parent resolution, and malformed-catalog validation (parent cycles/order, rings, colors, orbits, moon bounds, duplicate seeds).
  - `content/scenes.rs`: scene catalog metadata (order/shortcut fields) matching the `CinematicScene` enum, plus `HudMetadata` generation from shared limits and scene shortcuts; add selection/choreography in `camera/director.rs` when adding a scene.
  - `render/gl.rs`: vertex layouts, uniform name normalization/cache, GL state tracking/snapshots, and shared draw helpers.
  - `render/shaders.rs`: composed GLSL header/order checks, shared noise/color/material chunk deduplication guards, near/far material delegation guards, and quality detail uniform hooks. GLSL sources live under `crates/galaxy-sim/src/render/shaders/`; see [docs/shaders.md](docs/shaders.md) for layout and how to edit/add materials.
  - `render/materials.rs`: single-source per-archetype planet material palettes, authored color/feature preservation, and shared uniform upload for both near terrain and distant/non-focused planet programs.
  - `render/meshes.rs` + `render/resources.rs`: rendered orbit-path parity, ring-cache key quantization, and renderer resource bundle behavior.
  - `camera/*.rs`: cinematic targets, manual control handoff, reduced-motion calm/manual behavior, zoom presets, pointer/wheel/key input, terrain clearance invariants, warp transitions, deterministic cinematic pose validity, telemetry regimes/unit formatting, zoom progress, render-frame scale parity, world-space velocity estimator/reset/smoothing, pause/time-scale clock scoping, bounded delta/stepping determinism, and orbit/rotation/ornament wrap continuity.
- `crates/galaxy-sim/tests/bridge_contract.rs`
  - `generated_typescript_contract_is_current`: verifies `src/engine/bridge.generated.ts` matches the Rust `sim::bridge` DTO definitions (`npm run contract:generate` / `contract:check`).
- `tests/unit/*.test.ts`
  - `galaxyClient.test.ts`: mocked WASM engine lifecycle, RAF loop and telemetry throttling, shared wall-delta clamp/zero-delta/tab-visibility timestamp reset, resize handling, dispose cleanup, key-bit mapping, shortcut guards (including focused controls/dialogs), reduced-motion startup/context-restore reapplication, pointer drag/pinch/wheel input, `HudMetadata` decoding, and fail-fast decoding of malformed bridge payloads.
  - `bridgeContract.test.ts`: runtime validation/decoding of generated bridge DTOs (summaries, telemetry, scenes, zoom presets, HUD metadata) including invalid enum/field/preset/slider/shortcut/reduced-motion handling.
  - `hud.test.ts`: HUD rendering from the real `index.html` fixture, telemetry updates, highlights, toolbar buttons, metadata-driven slider limits/defaults/formatting, shortcut bindings and help rows, engine-authoritative pause/orbit/bloom/cinematic/scene/reduced-motion state, persisted motion preference, HUD inert/focus restore, overlay focus management, atlas warps, and scene launch controls using a fake `HudClient`.
  - `keyboardScope.test.ts` and `preferences.test.ts`: editable/dialog/popover/button shortcut scoping and reduced-motion storage/media-query resolution with storage fallbacks.
  - `polyfills.test.ts`: conditional popover/invoker polyfill loading and toolbar focusgroup fallback (keyboard navigation, orientation, RTL).
- `tests/e2e/smoke.spec.ts` and `tests/e2e/accessibility.spec.ts`
  - Headless Chromium with WebGL2: loads the production bundle (compiling and linking every shader program through `Renderer::new`), verifies the canvas draws non-blank pixels with no console/page errors, verifies slider bounds/steps and shortcut help from Rust metadata, exercises zoom presets, scene switching, pause/orbits, controls sliders, HUD toggle, resize, and `beforeunload` dispose.
  - All-archetype material/focus probe: warps every curated archetype through the atlas to system distance (distant/non-focused material path), far orbit, and near surface focus, probing live non-blank WebGL2 output with no GL/page/console errors. Committed pixel baselines are intentionally omitted because software WebGL/GPU precision and cloud/time phase make exact screenshots brittle; shared material parity is asserted deterministically in Rust (`render/materials.rs`, `render/shaders.rs`).
  - LOD transition suite (`tests/e2e/lodTransitions.spec.ts`): near-surface focus scenes for each archetype, zoom-out/zoom-in handoff band sampling, quality tier switches, and gas-giant distant-path stability.
  - Accessibility suite: keyboard-only flight and shortcut scoping, HUD restore/inert focus, overlay focus return, reduced-motion startup/persistence, 320px portrait and landscape layouts, 200% text zoom, and `@axe-core/playwright` scans of the default HUD, Controls dialog, and Atlas popover.

## CI gates

- `.github/workflows/ci.yml` runs on pushes to `main` and on `pull_request`. It is also a reusable workflow (`workflow_call`) invoked by `.github/workflows/deploy.yml` before the GitHub Pages deployment build, so release tags are checked through the deploy workflow rather than running CI twice.
- Both workflows use `.github/actions/setup-toolchain/action.yml` to install the pinned Rust 1.99.1 toolchain, `wasm-pack` 0.15.0, Node.js 24, npm 11.20.0, and `npm ci`.
- CI runs `npm run rust:test` (including docs hygiene), `npm run wasm:build`, `npm run check` (Rustfmt check, Clippy `-D warnings`, bridge contract drift check, TypeScript typecheck, `oxlint`, `oxfmt --check`), `npm run test:unit`, `npm run build:web`, and the Chromium browser smoke test.
- Production Vite builds set `sourcemap: false` in `vite.config.ts`, so source maps are not published to GitHub Pages; local `vite dev` still serves source maps for debugging.
- The smoke test fails on uncaught page errors, console errors, failed requests, missing/lost WebGL2 contexts, or a blank canvas frame.
- Playwright reports and test results are uploaded as workflow artifacts when a browser test fails.

## Notes on test behavior

- Unit tests use deterministic fake clocks, animation-frame queues, `ResizeObserver` stubs, mocked WASM bindings, and a fake `HudClient`; no network access is required.
- `src/engine/bridge.generated.ts` is committed code generated by `npm run contract:generate` from `crates/galaxy-sim/src/sim/bridge.rs`; do not edit it by hand. Run `npm run contract:generate` after changing bridge DTOs or metadata, and `npm run contract:check` (included in `npm run check` and `cargo test`) in CI/local checks. The generated file is intentionally excluded from oxfmt/oxlint.
- UI fonts are self-hosted Latin subsets from `@fontsource/*` and bundled by Vite; the browser tests make no external font requests. See [docs/accessibility.md](docs/accessibility.md) for the contrast, motion, focus, and responsive policy.
- Some behavior around repeated keydown events, disposal of canvas-level listeners, and client hardening is intentionally tracked in follow-up issues; tests encode the current behavior without expanding the scope of this test work.
