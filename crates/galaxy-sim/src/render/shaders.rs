/// GLSL ES 3.00 shaders for every scale of the simulation.
///
/// GLSL source lives under `src/render/shaders/` and is composed at compile time with
/// `include_str!`:
///
/// - `common/header.glsl` — `#version 300 es` + `precision highp float;` header.
/// - `common/noise.glsl` — shared 2D/3D hashes, value noise, and the FBM loop.
/// - `common/color.glsl` — shared luminance weights + ACES Filmic tone mapping.
/// - `common/material.glsl` — shared planet material uniforms, archetype surface model,
///   emissive features, ring shadows, lighting, and atmospheric limb treatment, included by
///   both the focused terrain shader and the distant/non-focused planet shader.
/// - `galaxy/`, `sky/`, `star/`, `terrain/`, `planets/`, `post/` — material passes.
///
/// Every composed shader keeps `#version 300 es` as its first line and includes
/// each shared chunk at most once, before the per-material body.
///
/// Clock contract:
/// - `uTime` in world shaders (star plasma/corona, terrain ocean/lava/biolum, clouds, gas giants)
///   is the wrapped simulation clock. It freezes while paused and scales with world time scale.
/// - `uTime` in decorative twinkle shaders (galaxy stars, sky stars) is the wrapped ornament clock.
///   It always advances with wall time.
/// - Both clocks wrap at periods that preserve the phase of every authored rate in these shaders
///   (world: 2π/0.0005 s; ornament: 2π/0.1 s), and all time-varying noise offsets are periodic
///   functions of `uTime` so wrapping never creates a visual discontinuity.
pub const GALAXY_STAR_VS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/galaxy/star.vert.glsl"),
);

pub const GALAXY_STAR_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/galaxy/star.frag.glsl"),
);

pub const GALAXY_NEBULA_VS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/galaxy/nebula.vert.glsl"),
);

pub const GALAXY_NEBULA_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/common/noise.glsl"),
    include_str!("shaders/galaxy/nebula.frag.glsl"),
);

pub const SKY_DOME_VS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/sky/dome.vert.glsl"),
);

/// Full-screen background sky shader: blends deep space Milky Way glow + planetary Rayleigh/Mie sky dome
/// smoothly as the camera enters a planet's atmosphere!
pub const SKY_DOME_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/common/noise.glsl"),
    include_str!("shaders/sky/dome.frag.glsl"),
);

pub const SKY_STAR_VS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/sky/star.vert.glsl"),
);

pub const SKY_STAR_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/sky/star.frag.glsl"),
);

/// Turbulent animated plasma star photosphere.
pub const STAR_SURFACE_VS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/star/surface.vert.glsl"),
);

pub const STAR_SURFACE_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/common/noise.glsl"),
    include_str!("shaders/star/surface.frag.glsl"),
);

/// Billboard solar corona + volumetric glare & diffraction rays.
pub const CORONA_VS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/star/corona.vert.glsl"),
);

pub const CORONA_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/star/corona.frag.glsl"),
);

/// Orbit path line shader for star system overview.
pub const ORBIT_LINE_VS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/planets/orbit_line.vert.glsl"),
);

pub const ORBIT_LINE_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/planets/orbit_line.frag.glsl"),
);

/// Adaptive f64-precision Quadtree Planetary Terrain Shader!
/// Renders all solid planet archetypes with biome shading, triplanar micro-detail, animated oceans,
/// night-side city lights, glowing volcanic magma, bioluminescent alien valleys, cloud shadows,
/// planetary ring shadows, and aerial perspective haze!
pub const TERRAIN_VS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/terrain/terrain.vert.glsl"),
);

pub const TERRAIN_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/common/noise.glsl"),
    include_str!("shaders/common/material.glsl"),
    include_str!("shaders/terrain/terrain.frag.glsl"),
);

/// Shared planetary material chunk included by near terrain and distant planet shaders.
#[cfg(test)]
pub(crate) const MATERIAL_FRAGMENT_CHUNK: &str = include_str!("shaders/common/material.glsl");

/// Procedural sphere shader for Gas Giants and distant non-focused planets.
pub const DISTANT_PLANET_VS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/planets/distant_planet.vert.glsl"),
);

pub const DISTANT_PLANET_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/common/noise.glsl"),
    include_str!("shaders/common/material.glsl"),
    include_str!("shaders/planets/distant_planet.frag.glsl"),
);

/// Animated procedural cloud layer sphere hovering above a planet's terrain.
pub const CLOUD_VS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/planets/cloud.vert.glsl"),
);

pub const CLOUD_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/common/noise.glsl"),
    include_str!("shaders/planets/cloud.frag.glsl"),
);

/// Outer atmospheric halo shell (rendered back-face culled or front-face culled for lush Rayleigh glow).
pub const ATMO_HALO_VS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/planets/atmo_halo.vert.glsl"),
);

pub const ATMO_HALO_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/planets/atmo_halo.frag.glsl"),
);

/// Multi-band planetary rings with Cassini divisions, fine ice sparkle, and analytical planet shadow eclipse!
pub const RING_VS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/planets/ring.vert.glsl"),
);

pub const RING_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/planets/ring.frag.glsl"),
);

/// HDR Post-Processing: Bright-pass extraction for Bloom.
pub const BLOOM_BRIGHT_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/common/color.glsl"),
    include_str!("shaders/post/bloom_bright.frag.glsl"),
);

/// Separable 9-tap Gaussian blur pass.
pub const BLOOM_BLUR_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/post/bloom_blur.frag.glsl"),
);

/// Final ACES Filmic Tone Mapping + Bloom Composite + Subtle Cinematic Vignette.
pub const COMPOSITE_FS: &str = concat!(
    include_str!("shaders/common/header.glsl"),
    include_str!("shaders/common/color.glsl"),
    include_str!("shaders/post/composite.frag.glsl"),
);

#[cfg(test)]
mod tests {
    use super::*;

    const VERTEX_SHADERS: &[(&str, &str)] = &[
        ("GALAXY_STAR_VS", GALAXY_STAR_VS),
        ("GALAXY_NEBULA_VS", GALAXY_NEBULA_VS),
        ("SKY_DOME_VS", SKY_DOME_VS),
        ("SKY_STAR_VS", SKY_STAR_VS),
        ("STAR_SURFACE_VS", STAR_SURFACE_VS),
        ("CORONA_VS", CORONA_VS),
        ("ORBIT_LINE_VS", ORBIT_LINE_VS),
        ("TERRAIN_VS", TERRAIN_VS),
        ("DISTANT_PLANET_VS", DISTANT_PLANET_VS),
        ("CLOUD_VS", CLOUD_VS),
        ("ATMO_HALO_VS", ATMO_HALO_VS),
        ("RING_VS", RING_VS),
    ];

    const FRAGMENT_SHADERS: &[(&str, &str)] = &[
        ("GALAXY_STAR_FS", GALAXY_STAR_FS),
        ("GALAXY_NEBULA_FS", GALAXY_NEBULA_FS),
        ("SKY_DOME_FS", SKY_DOME_FS),
        ("SKY_STAR_FS", SKY_STAR_FS),
        ("STAR_SURFACE_FS", STAR_SURFACE_FS),
        ("CORONA_FS", CORONA_FS),
        ("ORBIT_LINE_FS", ORBIT_LINE_FS),
        ("TERRAIN_FS", TERRAIN_FS),
        ("DISTANT_PLANET_FS", DISTANT_PLANET_FS),
        ("CLOUD_FS", CLOUD_FS),
        ("ATMO_HALO_FS", ATMO_HALO_FS),
        ("RING_FS", RING_FS),
        ("BLOOM_BRIGHT_FS", BLOOM_BRIGHT_FS),
        ("BLOOM_BLUR_FS", BLOOM_BLUR_FS),
        ("COMPOSITE_FS", COMPOSITE_FS),
    ];

    const NOISE_FRAGMENT_SHADERS: &[(&str, &str)] = &[
        ("GALAXY_NEBULA_FS", GALAXY_NEBULA_FS),
        ("SKY_DOME_FS", SKY_DOME_FS),
        ("STAR_SURFACE_FS", STAR_SURFACE_FS),
        ("TERRAIN_FS", TERRAIN_FS),
        ("DISTANT_PLANET_FS", DISTANT_PLANET_FS),
        ("CLOUD_FS", CLOUD_FS),
    ];

    const COLOR_FRAGMENT_SHADERS: &[(&str, &str)] = &[
        ("BLOOM_BRIGHT_FS", BLOOM_BRIGHT_FS),
        ("COMPOSITE_FS", COMPOSITE_FS),
    ];

    #[test]
    fn every_composed_shader_starts_with_version_and_single_precision_header() {
        for (name, source) in VERTEX_SHADERS.iter().chain(FRAGMENT_SHADERS) {
            assert!(
                source.starts_with("#version 300 es\nprecision highp float;\n"),
                "{name} must start with the shared GLSL ES 3.00 header"
            );
            assert_eq!(
                source.matches("#version").count(),
                1,
                "{name} must contain exactly one #version directive"
            );
            assert_eq!(
                source.matches("precision highp float;").count(),
                1,
                "{name} must contain exactly one precision declaration"
            );
        }
    }

    #[test]
    fn shared_noise_chunk_is_embedded_verbatim_once_and_reused() {
        let noise_chunk = include_str!("shaders/common/noise.glsl");

        for (name, source) in FRAGMENT_SHADERS {
            let uses_noise = NOISE_FRAGMENT_SHADERS
                .iter()
                .any(|(noise_name, _)| noise_name == name);
            assert_eq!(
                source.matches(noise_chunk).count(),
                usize::from(uses_noise),
                "{name} should include the shared noise chunk exactly when it uses noise"
            );
            if !uses_noise {
                assert!(
                    !source.contains("hash31Seed(") && !source.contains("fbmCore("),
                    "{name} unexpectedly embeds noise helpers"
                );
            }
        }

        for (name, source) in NOISE_FRAGMENT_SHADERS {
            assert_eq!(
                source.matches("float hash21(").count(),
                1,
                "{name} must define shared hash21 exactly once"
            );
            assert_eq!(
                source.matches("float noise2(").count(),
                1,
                "{name} must define shared noise2 exactly once"
            );
            assert_eq!(
                source.matches("float hash31Seed(").count(),
                1,
                "{name} must define shared hash31Seed exactly once"
            );
            assert_eq!(
                source.matches("float noise3Seed(").count(),
                1,
                "{name} must define shared noise3Seed exactly once"
            );
            assert_eq!(
                source.matches("float fbmCore(").count(),
                1,
                "{name} must define shared fbmCore exactly once"
            );
            assert_eq!(
                source.matches("float fbmCore4(").count(),
                1,
                "{name} must define shared fbmCore4 exactly once"
            );
        }

        for (name, source, helper) in [
            ("SKY_DOME_FS", SKY_DOME_FS, "fbmCore4("),
            ("STAR_SURFACE_FS", STAR_SURFACE_FS, "fbmCore("),
            ("TERRAIN_FS", TERRAIN_FS, "fbmCore4("),
            ("DISTANT_PLANET_FS", DISTANT_PLANET_FS, "fbmCore("),
            ("CLOUD_FS", CLOUD_FS, "fbmCore("),
        ] {
            assert!(
                source.contains(&format!("return {helper}")),
                "{name} must delegate its FBM loop to the shared helper"
            );
        }
        assert!(
            GALAXY_NEBULA_FS.contains("noise2(p)"),
            "GALAXY_NEBULA_FS must use the shared 2D noise helper"
        );
        let terrain_body = include_str!("shaders/terrain/terrain.frag.glsl");
        assert!(
            !terrain_body.contains("noise3("),
            "TERRAIN_FS direct 3D noise must stay seed-aware via noise3Seed"
        );
        assert!(
            terrain_body.contains("terrainNoise3("),
            "TERRAIN_FS must route direct 3D noise through its seeded wrapper"
        );
    }

    #[test]
    fn shared_material_chunk_is_embedded_verbatim_once_in_both_planet_shaders() {
        let material_chunk = include_str!("shaders/common/material.glsl");
        assert_eq!(MATERIAL_FRAGMENT_CHUNK, material_chunk);

        for (name, source) in [
            ("TERRAIN_FS", TERRAIN_FS),
            ("DISTANT_PLANET_FS", DISTANT_PLANET_FS),
        ] {
            assert_eq!(
                source.matches(material_chunk).count(),
                1,
                "{name} must embed the shared material chunk exactly once"
            );
            for line in material_chunk
                .lines()
                .map(str::trim)
                .filter(|line| line.starts_with("uniform "))
            {
                assert_eq!(
                    source.matches(line).count(),
                    1,
                    "{name} must declare `{line}` exactly once through the shared material chunk"
                );
            }
        }
        for (name, source) in FRAGMENT_SHADERS {
            if *name == "TERRAIN_FS" || *name == "DISTANT_PLANET_FS" {
                continue;
            }
            assert!(
                !source.contains(material_chunk),
                "{name} must not embed the shared planet material chunk"
            );
        }
    }

    #[test]
    fn near_and_far_planet_shaders_delegate_to_shared_material_helpers() {
        let terrain = include_str!("shaders/terrain/terrain.frag.glsl");
        let distant = include_str!("shaders/planets/distant_planet.frag.glsl");

        for (name, body) in [("TERRAIN_FS", terrain), ("DISTANT_PLANET_FS", distant)] {
            for helper in [
                "planetSurfaceColor(",
                "planetLavaEmission(",
                "planetCityLightsEmissive(",
                "planetBiolumEmissive(",
                "planetRingShadow(",
                "planetDirectLight(",
                "planetAmbientLight(",
                "planetLimbScatter(",
                "planetDayMask(",
                "planetTwilight(",
                "planetDiffuse(",
                "planetSpecular(",
                "planetOceanFresnel(",
            ] {
                assert!(
                    body.contains(helper),
                    "{name} must delegate to shared material helper `{helper}`"
                );
            }
            for forbidden in [
                "uniform int uArchetype",
                "uniform float uHas",
                "uniform vec3 uMat",
                "uniform vec3 uOcean",
                "uniform vec3 uAtmoColor",
                "uniform vec3 uSunsetColor",
            ] {
                assert!(
                    !body.contains(forbidden),
                    "{name} must not redeclare shared material uniform `{forbidden}`"
                );
            }
            for old_palette in [
                "vec3(0.04, 0.16, 0.38)",
                "vec3(0.18, 0.42, 0.20)",
                "vec3(0.10, 0.08, 0.09)",
                "vec3(0.76, 0.69, 0.50)",
                "vec3(0.09, 0.26, 0.11)",
                "vec3(1.6, 0.18, 0.02)",
            ] {
                assert!(
                    !body.contains(old_palette),
                    "{name} must not hard-code palette color `{old_palette}`; define it in render/materials.rs"
                );
            }
        }
        assert!(
            distant.contains("planetGasGiantColor("),
            "DISTANT_PLANET_FS must shade gas giants with the shared material palette"
        );
    }

    #[test]
    fn shared_color_chunk_is_embedded_verbatim_once_and_reused() {
        let color_chunk = include_str!("shaders/common/color.glsl");

        for (name, source) in FRAGMENT_SHADERS {
            let uses_color = COLOR_FRAGMENT_SHADERS
                .iter()
                .any(|(color_name, _)| color_name == name);
            assert_eq!(
                source.matches(color_chunk).count(),
                usize::from(uses_color),
                "{name} should include the shared color chunk exactly when it uses color helpers"
            );
        }

        for (name, source) in COLOR_FRAGMENT_SHADERS {
            assert_eq!(
                source.matches("float luminance(").count(),
                1,
                "{name} must define shared luminance exactly once"
            );
            assert_eq!(
                source.matches("vec3 acesFilm(").count(),
                1,
                "{name} must define shared acesFilm exactly once"
            );
        }
        assert!(BLOOM_BRIGHT_FS.contains("luminance(col)"));
        assert!(COMPOSITE_FS.contains("acesFilm(hdr)"));
        assert_eq!(BLOOM_BRIGHT_FS.matches("0.2126").count(), 1);
        assert_eq!(COMPOSITE_FS.matches("const float a = 2.51").count(), 1);
    }

    #[test]
    fn shader_loops_use_compile_time_bounds_for_windows_angle_d3d11() {
        for (name, source) in VERTEX_SHADERS.iter().chain(FRAGMENT_SHADERS) {
            assert!(
                !source.contains("while ("),
                "{name} must not use while loops in WebGL shaders"
            );
            for line in source.lines().filter(|line| line.contains("for (")) {
                assert!(
                    !line.contains("octaves;") && !line.contains("< octaves"),
                    "{name} must not use dynamic FBM loop bounds (Windows ANGLE/fxc failure): {line}"
                );
                let header = line
                    .split("for (")
                    .nth(1)
                    .and_then(|rest| rest.split(')').next())
                    .unwrap_or("");
                let parts: Vec<&str> = header.split(';').collect();
                assert_eq!(parts.len(), 3, "{name} has malformed for-loop: {line}");
                let condition: Vec<&str> = parts[1].split_whitespace().collect();
                assert_eq!(
                    condition.len(),
                    3,
                    "{name} for-loop condition must be `i < LITERAL`: {line}"
                );
                assert!(
                    condition[2].parse::<u32>().is_ok(),
                    "{name} for-loop bound must be a compile-time literal, got `{}`: {line}",
                    condition[2]
                );
            }
        }
    }

    #[test]
    fn quality_detail_and_point_clamp_uniform_hooks_are_wired() {
        assert!(TERRAIN_FS.contains("uniform float uTerrainDetail;"));
        assert!(TERRAIN_FS.contains("uniform float uTerrainBump;"));
        assert!(TERRAIN_FS.contains("uniform float uAlpha;"));
        assert!(TERRAIN_FS.contains("fragColor = vec4(color, uAlpha);"));
        assert!(TERRAIN_FS.contains("clamp(uTerrainDetail"));
        assert!(TERRAIN_FS.contains("if (uTerrainBump > 0.5"));
        assert!(SKY_DOME_FS.contains("uniform float uSkyDetail;"));
        assert!(SKY_DOME_FS.contains("clamp(uSkyDetail"));
        assert!(GALAXY_STAR_VS.contains("uniform float uPointClamp;"));
        assert!(GALAXY_STAR_VS.contains("clamp(ps, 1.0, uPointClamp)"));
        assert!(GALAXY_NEBULA_VS.contains("uniform float uPointScale;"));
        assert!(GALAXY_NEBULA_VS.contains("uniform float uPointClamp;"));
        assert!(GALAXY_NEBULA_VS.contains("clamp(ps, 4.0, uPointClamp)"));
        assert!(SKY_STAR_VS.contains("uniform float uPointClamp;"));
        assert!(SKY_STAR_VS.contains("clamp(aSize * 1.65, 1.1, uPointClamp)"));
        // Full detail (1.0) must resolve to the authored 4-octave count.
        for source in [TERRAIN_FS, SKY_DOME_FS] {
            assert!(source.contains("* 3.0 + 0.5"));
        }
    }
}
