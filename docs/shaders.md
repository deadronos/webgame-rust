# Shader Modules

GLSL ES 3.00 sources live under `crates/galaxy-sim/src/render/shaders/`, organized by
material/pass. The Rust render layer composes them in
`crates/galaxy-sim/src/render/shaders.rs` and exposes the existing `&str`
constants to the renderer.

## Layout

```text
crates/galaxy-sim/src/render/shaders/
  common/
    header.glsl        # "#version 300 es" + "precision highp float;"
    noise.glsl         # hash21/noise2, hash31/noise3, seeded hashing, fbmCore
    color.glsl         # luminance weights + ACES Filmic tone mapping
  galaxy/              # galaxy stars and volumetric nebula sprites
  sky/                 # background sky dome and sky stars
  star/                # focused star photosphere and corona
  terrain/             # quadtree planetary terrain
  planets/             # distant planets, clouds, atmosphere halo, rings, orbits
  post/                # bloom bright-pass, blur, and ACES composite
```

Each `.glsl` material file contains only the stage-specific declarations and
`main` (plus any thin per-material wrapper functions). `render/shaders.rs` publishes
the composed sources; `render/mod.rs` pairs them into programs (the full-screen post
passes reuse `SKY_DOME_VS`).

## Composition order

`render/shaders.rs` builds each published shader constant with `concat!` and
`include_str!`:

1. `common/header.glsl` — `#version 300 es` is always the first line.
2. Zero or one shared chunk (`common/noise.glsl`, `common/color.glsl`) when the
   material needs it.
3. The material `.vert.glsl` or `.frag.glsl` body.

Do not add `#version` or `precision` lines to material files or shared
function chunks. The Rust unit tests in `render/shaders.rs` assert that every composed
source has a single header and embeds each shared chunk at most once.

## Editing an existing material

- Edit only the relevant file under its pass directory. Vertex and fragment
  stages are separate files.
- Shared noise/FBM behavior is defined once in `common/noise.glsl`. Material
  shaders keep thin wrappers that bind their authored octave count, lacunarity,
  step offset, and seed bias (for example `fbmMicro` in `terrain.frag.glsl`).
  Preserve those parameters unless the visual change is intentional.
- Shared color/tone-mapping helpers live in `common/color.glsl`.
- Keep the clock contract in `render/shaders.rs` in mind: `uTime` is periodic in both
  world and ornament shaders, so any time-varying noise offset must remain
  periodic to avoid wrap discontinuities.
- Quality uniforms are authored to preserve full detail at `1.0`: `uTerrainDetail`
  and `uSkyDetail` map `0..1` to `1..4` FBM octaves (`1.0` resolves to the existing
  4-octave count), `uTerrainBump` gates the finite-difference micro-normal block,
  `uPointClamp` caps galaxy/sky point sizes, and `uPointScale`/`uPointClamp` on
  nebula sprites control billboard size/overdraw. See `docs/quality.md` for tiers.

## Adding a new shader material

1. Add `<name>.vert.glsl` and/or `<name>.frag.glsl` under the appropriate pass
   directory (create a directory if needed).
2. In `crates/galaxy-sim/src/render/shaders.rs`, publish the existing/new `pub const`
   name(s) with `concat!(include_str!("shaders/common/header.glsl"), ...,
   include_str!("shaders/<dir>/<name>.frag.glsl"))`.
3. Add the constant(s) to the program tests in `render/shaders.rs`; if the material
   uses noise or color helpers, add it to the relevant shared-chunk test list
   and include the chunk in its composition.
4. Compile/link it in `render/mod.rs` (using the existing `render::gl::Program` helper; do
   not duplicate shader compilation logic here).
5. Update `docs/shaders.md` if you introduce a new pass directory.

## Validation

- `npm run test:rust` runs the composition/shared-chunk safeguards in
  `render/shaders.rs`.
- The Playwright browser smoke test (`npm run test:e2e`) boots the app through
  `Renderer::new`, which compiles and links every shader program in headless
  Chromium/WebGL2. A GLSL compile/link failure surfaces as a page error/error
  banner and fails the smoke test.
