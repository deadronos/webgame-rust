# Quality Presets & Adaptive Performance Scaling

Issue #26 adds user-selectable render quality tiers and a hysteretic adaptive scaler so the same
premium planet/galaxy look can run on high-DPI desktops, laptops, and touch-first devices. The
single source of truth for every limit below is
[`crates/galaxy-sim/src/sim/quality.rs`](../crates/galaxy-sim/src/sim/quality.rs); the HUD reads
tier metadata from `get_hud_metadata()` (`HudMetadata.quality`) and live state from
`TelemetrySnapshot`.

## Tiers

The default tier is **High**, which keeps the authored pre-#26 look and behavior (100 % internal
render scale, DPR cap 2, half-resolution bloom with 2 blur iterations, full terrain/sky detail,
110,005 galaxy stars, 820 nebulae, 6,500 sky stars, quadtree depth 12, 16 patch builds/frame and
17×17 patch grids). **Ultra** adds DPR/bloom/patch headroom; **Balanced** and **Performance**
materially reduce fragment, overdraw, geometry, and quad-tree build cost.

| Tier | Level | DPR cap | Base render scale | Min adaptive scale | Bloom scale / iterations | Terrain detail / micro-bump | Sky detail | Star / nebula / sky-star fraction | Point clamp (galaxy / nebula / sky) | Quadtree depth / builds per frame | Patch grid |
| --- | ---: | ---: | ---: | ---: | --- | --- | --- | --- | --- | --- | --- |
| Performance | 0 | 1.0 | 0.62 | 0.36 | 0.25 / 1 | 0.0 / off | 0.0 | 0.45 / 0.50 / 0.55 | 14 / 160 / 2.8 px | 8 / 6 | 9×9 |
| Balanced | 1 | 1.5 | 0.82 | 0.45 | 0.35 / 1 | 0.66 / on | 0.66 | 0.72 / 0.75 / 0.78 | 20 / 280 / 3.6 px | 10 / 10 | 13×13 |
| High (default) | 2 | 2.0 | 1.00 | 0.56 | 0.50 / 2 | 1.0 / on | 1.0 | 1.00 / 1.00 / 1.00 | 26 / 420 / 4.5 px | 12 / 16 | 17×17 |
| Ultra | 3 | 3.0 | 1.00 | 0.60 | 0.50 / 3 | 1.0 / on | 1.0 | 1.00 / 1.00 / 1.00 | 26 / 420 / 4.8 px | 12 / 20 | 17×17 |

Visual/cost meaning:

- **Render scale** controls the offscreen HDR scene target relative to the canvas backing store;
  the final composite upscales to the canvas. The canvas backing store itself is capped by the
  tier's **DPR cap** (`min(devicePixelRatio, dpr_cap)`), so Performance on a 3× phone renders
  internally at 0.62× CSS resolution rather than 2×.
- **Bloom resolution/iterations** shrink the bright-pass/blur targets (`0.25` = quarter-res) and
  cap Gaussian ping-pong iterations (1–3, each iteration is horizontal + vertical). Performance
  performs roughly 1/8 of High's bloom blur texel work; Balanced roughly 1/4.
- **Shader detail** feeds `uTerrainDetail` / `uSkyDetail` into the shared FBM helpers
  (`1..4` octaves; `1.0` resolves to the authored 4-octave count) and gates the terrain
  finite-difference micro-normal bump (`uTerrainBump`). `uAlpha` remains the independent near/far
  LOD crossfade opacity from `sim::lod`. Performance keeps recognizable biomes,
  lighting, clouds, rings, and atmospheres while dropping the three extra micro-bump FBM
  evaluations and compressing every micro FBM to 1 octave.
- **Shared planet material across detail tiers and paths**: `render/materials.rs` and
  `render/shaders/common/material.glsl` keep the authored per-archetype palettes, ocean/atmosphere
  colors, emissive city/lava/bioluminescence, ring shadows, lighting/limb treatment, and gas-giant
  bands identical between the focused terrain shader, the distant/non-focused sphere (including
  the LOD far base), and every quality tier. Detail tiers change sampling budget, not world identity.
- **Star/nebula/sky-star fractions** reduce submitted point counts without recreating VBOs
  (hero-system landmark stars are first in the galaxy buffer and always included). Point-size
  multipliers/clamps reduce additive overdraw from 26 px stars and 420 px nebula billboards.
- **Quadtree depth, build budget, and patch grid** bound both CPU generation and triangle cost.
  Patch grids are clamped to `9..=17` (`MIN_PATCH_GRID_RES..=PATCH_GRID_RES`), and builds/frame
  are hard-clamped to `MAX_PATCH_BUILD_BUDGET = 20` even if a profile requests more.
- **Optional effects** controlled by detail: the terrain micro-bump (`uTerrainBump`) and extra
  bloom blur iterations are the toggleable effects; clouds, rings, atmospheres, ocean waves,
  lava, city lights, and bioluminescence stay available so low tiers remain intentional.

## Adaptive scaling (frame budget + hysteresis)

Noise-free responsiveness matters more than raw speed of adaptation: the scaler uses an
exponentially smoothed frame time (time constant 140 ms) and requires **sustained** conditions
before changing the internal render scale/detail. Constants:

- Budget: `ADAPTIVE_BUDGET_MS = 16.7` ms (60 Hz)
- Smoothing time constant: `ADAPTIVE_SMOOTHING_TAU_MS = 140` ms
- Downshift: smoothed frame time > budget continuously for `ADAPTIVE_DOWNGRADE_MS = 600` ms
- Upshift: smoothed frame time < `ADAPTIVE_RESTORE_RATIO = 0.72` × budget continuously for
  `ADAPTIVE_UPGRADE_MS = 2000` ms
- Cooldown after any change: `ADAPTIVE_COOLDOWN_MS = 400` ms (timers reset; a fresh sustained
  window is required for the next step)
- Max level: `ADAPTIVE_MAX_LEVEL = 3`
- Scale multipliers: `[1.0, 0.82, 0.68, 0.56]` (clamped per tier `min_render_scale`)
- Detail multipliers: `[1.0, 1.0, 0.66, 0.33]` (deeper levels trim terrain/sky octaves and gate
  micro-bump off)

The mid-band between the restore threshold and the budget is a dead band that resets timers, and
brief spikes or zero/non-finite frame deltas are ignored. This prevents oscillation between
adjacent levels. Switching tiers resets adaptive scaling, persists the selected tier, and
re-applies tier-dependent resolution/detail immediately.

Telemetry reports `quality_tier`, effective `render_scale`, `adaptive_scale`, `adaptive_state`
(`steady` | `throttled` | `recovering`), smoothed `frame_time_ms`, `hdr_enabled`, and
`max_texture_size`. The Controls dialog shows the selected tier, effective render scale, adaptive
state, frame time vs budget, and HDR/LDR path. Telemetry values are authoritative; HUD buttons
render their pressed state and readouts only from metadata/telemetry.

## Capabilities and explicit HDR fallback

- `MAX_TEXTURE_SIZE` is queried at renderer creation and clamped to `512..=16384`; missing/odd
  queries fall back to the WebGL2 guaranteed minimum `2048`. Internal scene, bloom, and target
  sizes are clamped to that limit.
- `EXT_color_buffer_float` enables `RGBA16F` HDR render targets. When unavailable, the renderer
  explicitly falls back to `RGBA8` LDR targets (`hdr_enabled = false`); bloom/tonemap composite
  remain active and the Controls readout says `LDR fallback`.
- `matchMedia("(pointer: coarse)")` (guarded against missing/throwing APIs) selects the
  `coarse_pointer_tier` (`Balanced`) instead of `default_tier` (`High`) when no valid saved
  preference exists. This only chooses the initial tier; the engine still owns the active tier.

## Persistence and safe loading

- The storage key is single-sourced in Rust metadata (`QUALITY_PERSISTENCE_KEY =
  "aether.qualityTier"`), exposed as `HudMetadata.quality.storage_key`.
- The client stores the tier's semantic id (`"performance"`, `"balanced"`, `"high"`, `"ultra"`),
  reads/writes inside `try/catch`, and validates saved ids against the metadata tier list before
  applying them. Invalid/unknown/blocked storage falls back to the capability default (`High`, or
  `Balanced` for coarse pointers) without throwing.
- The initial tier is applied before the HUD is constructed, and a tier's DPR cap is applied
  before the first canvas sizing, so reloads do not flash a different tier or shift controls.
  WebGL context restoration re-applies the active/persisted tier to the new engine.

## GPU lifecycle

- Changing tier drops the active and retained `PlanetQuadtree` instances (freeing their shared
  index buffers and per-patch meshes via existing RAII/destroy paths) so the next frame rebuilds
  with the tier's patch grid, max depth, and build budget while keeping the near/far LOD handoff
  and focus-retention hysteresis intact.
- Changing effective render scale/bloom size makes `ensure_targets` drop and recreate the scene
  FBO/depth renderbuffer and Bloom A/B FBOs; dropping `PostProcessTargets` destroys all textures,
  renderbuffers, and framebuffers. No per-frame GPU allocations or leaks are introduced.

## Benchmark notes

Measured on 2026-12-25 (Apple silicon dev machine, release build, Terran patch, 20-iteration
average) with:

```bash
cargo test --release -p galaxy-sim quality_patch_build_benchmark -- --ignored --nocapture
```

| Patch grid | Vertices/patch | Indices/patch | ms/patch | 6 root patches (ms) |
| --- | ---: | ---: | ---: | ---: |
| 9×9 (Performance) | 121 | 384 | 0.929 | 5.571 |
| 13×13 (Balanced) | 225 | 864 | 1.317 | 7.901 |
| 17×17 (High/Ultra) | 361 | 1536 | 2.273 | 13.639 |

Per-frame build budget is bounded by both tier and `MAX_PATCH_BUILD_BUDGET = 20`: worst-case
new-patch CPU work is ~5.6 ms/frame at Performance (6 × 9×9) vs ~36.4 ms/frame at High
(16 × 17×17), and the quadtree pruning path frees deeper patches when depth is lowered.

Deterministic GPU-work reductions relative to High (before adaptive scaling):

- Terrain micro-detail block: High evaluates 2 + 3 = 5 `fbmMicro` calls at 4 octaves (20 octave
  noise evaluations per fragment); Performance evaluates 2 calls at 1 octave (2 evaluations) and
  skips the 3 bump calls entirely.
- Sky dome FBM: 2 × 4 = 8 octaves (High) vs 2 × 1 = 2 (Performance) / 2 × 3 = 6 (Balanced).
- Galaxy point submission: 49,502 / 79,204 / 110,005 stars and 410 / 615 / 820 nebulae for
  Performance / Balanced / High, with lower point clamps reducing additive overdraw.
- Bloom blur texel work roughly 1/8 (Performance), 1/4 (Balanced), 1× (High), 1.5× (Ultra).

Browser frame times can be observed live in the Controls dialog (`frame_time_ms` vs the 16.7 ms
budget and adaptive state). Headless Playwright/SwiftShader runs are software rasterization and
are useful for correctness/adaptation smoke, not representative GPU tier numbers; compare real
device frame times after choosing the same scene/tier and letting the adaptive state settle.

## Tier screenshots

Illustrative captures generated from the production build during the opening *Grand Odyssey*
galaxy view at the same viewport/headless runtime delay with the HUD hidden and a fresh load per
tier are stored under [`docs/screenshots/`](./screenshots/):

- [Performance](./screenshots/quality-performance.jpg)
- [Balanced](./screenshots/quality-balanced.jpg)
- [High](./screenshots/quality-high.jpg)
- [Ultra](./screenshots/quality-ultra.jpg)

Low tiers preserve recognizable galaxy structure, bloom, and planetary lighting while trading
internal resolution, point overdraw, and micro-detail rather than removing core features.
