//! Shared planetary material definitions, palettes, and uniform upload.
//!
//! This module is the single source of truth for per-archetype planet palettes and
//! material parameters. Both the focused near-surface shader (`TERRAIN_FS`) and the
//! distant/non-focused planet shader (`DISTANT_PLANET_FS`) include the same uniform
//! block and surface model from `shaders/common/material.glsl`; the renderer uploads
//! those uniforms with [`PlanetMaterial::apply`].
//!
//! Authored [`PlanetDef`] colors (ocean, atmosphere, sunset, cloud, accent) are
//! preserved and flow into the shared uniforms. Only archetype-specific surface
//! palette slots that are not represented in the catalog live here, once.

use glam::Vec3;
use web_sys::WebGl2RenderingContext as Gl;

use super::gl::Program;
use crate::sim::universe::{PlanetArchetype, PlanetDef};

const FOAM_COLOR: [f32; 3] = [0.86, 0.94, 0.98];
const CITY_WARM: [f32; 3] = [1.0, 0.68, 0.28];
const CITY_COOL: [f32; 3] = [1.0, 0.92, 0.68];
const MAGMA_HOT: [f32; 3] = [1.6, 0.18, 0.02];
const MAGMA_BRIGHT: [f32; 3] = [3.4, 1.75, 0.32];
const BIO_CYAN: [f32; 3] = [0.06, 0.98, 0.86];
const BIO_VIOLET: [f32; 3] = [0.56, 0.26, 1.0];

// Terran palette
const SAND: [f32; 3] = [0.76, 0.69, 0.50];
const SAVANNA: [f32; 3] = [0.52, 0.45, 0.24];
const MEADOW: [f32; 3] = [0.22, 0.38, 0.14];
const LUSH_FOREST: [f32; 3] = [0.09, 0.26, 0.11];
const ROCK: [f32; 3] = [0.34, 0.32, 0.30];
const DARK_CLIFF: [f32; 3] = [0.20, 0.19, 0.21];
const SNOW: [f32; 3] = [0.92, 0.95, 0.99];

// Volcanic palette
const BASALT: [f32; 3] = [0.08, 0.07, 0.08];
const ASH: [f32; 3] = [0.22, 0.17, 0.15];
const SULFUR: [f32; 3] = [0.46, 0.30, 0.14];

// Glacial palette
const DEEP_ICE: [f32; 3] = [0.16, 0.42, 0.64];
const PALE_ICE: [f32; 3] = [0.64, 0.82, 0.94];
const ICE_SNOW: [f32; 3] = [0.90, 0.95, 1.0];
const DEEP_BLUE: [f32; 3] = [0.12, 0.34, 0.55];

// Desert palette
const DUNE_GOLD: [f32; 3] = [0.76, 0.49, 0.28];
const RED_SAND: [f32; 3] = [0.64, 0.29, 0.16];
const STRATA_DARK: [f32; 3] = [0.34, 0.16, 0.11];
const MESA_TOP: [f32; 3] = [0.82, 0.58, 0.36];

// Bioluminescent palette
const INDIGO_ROCK: [f32; 3] = [0.10, 0.11, 0.20];
const TEAL_MOSS: [f32; 3] = [0.08, 0.26, 0.28];
const VIOLET_PEAK: [f32; 3] = [0.24, 0.16, 0.36];

// Rocky moon palette
const MARE: [f32; 3] = [0.22, 0.23, 0.26];
const HIGHLAND: [f32; 3] = [0.56, 0.57, 0.60];
const EJECTA: [f32; 3] = [0.76, 0.77, 0.80];

// Gas giant palette inputs (derived with the authored accent/sunset/atmosphere colors)
const GAS_LIGHT_BAND: [f32; 3] = [0.96, 0.92, 0.84];
const GAS_DARK_MULTIPLIER: [f32; 3] = [0.55, 0.42, 0.36];

const fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

const fn mul3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

const fn scale3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// Surface palette slots shared by the near and distant shaders.
///
/// Slot meanings per archetype (see `shaders/common/material.glsl`):
/// - Terran: base=sand, mid=savanna, high=meadow, accent=lushForest, rock, cliff, cap=snow.
/// - Volcanic: base=basalt, mid=ash, accent=sulfur.
/// - Glacial: base=deepIce, mid=paleIce, accent=deepBlue, cap=snow.
/// - Desert: base=redSand, mid=duneGold, accent=strataDark, cap=mesaTop.
/// - Bioluminescent: base=tealMoss, mid=indigoRock, accent=violetPeak.
/// - RockyMoon: base=mare, mid=highland, cap=ejecta.
/// - GasGiant: base=darkBand, mid=lightBand, accent=stormBand, cap=vortex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlanetMaterial {
    pub(crate) archetype: PlanetArchetype,
    pub(crate) base: [f32; 3],
    pub(crate) mid: [f32; 3],
    pub(crate) high: [f32; 3],
    pub(crate) accent: [f32; 3],
    pub(crate) rock: [f32; 3],
    pub(crate) cliff: [f32; 3],
    pub(crate) cap: [f32; 3],
    pub(crate) foam: [f32; 3],
    pub(crate) city_warm: [f32; 3],
    pub(crate) city_cool: [f32; 3],
    pub(crate) magma_hot: [f32; 3],
    pub(crate) magma_bright: [f32; 3],
    pub(crate) bio_cyan: [f32; 3],
    pub(crate) bio_violet: [f32; 3],
    pub(crate) ocean_deep: [f32; 3],
    pub(crate) ocean_shallow: [f32; 3],
    pub(crate) atmo_color: [f32; 3],
    pub(crate) sunset_color: [f32; 3],
    pub(crate) sea_level: f32,
    pub(crate) has_ocean: bool,
    pub(crate) has_city_lights: bool,
    pub(crate) has_lava: bool,
    pub(crate) has_biolum: bool,
    pub(crate) has_rings: bool,
    pub(crate) ring_inner: f32,
    pub(crate) ring_outer: f32,
    pub(crate) atmo_density: f32,
    pub(crate) seed: u64,
}

impl PlanetMaterial {
    /// Build the shared material for one catalog body.
    ///
    /// The near terrain shader and the distant/non-focused planet shader both receive
    /// exactly these values, so authored colors and feature flags cannot drift between
    /// focus modes.
    pub(crate) fn from_planet(planet: &PlanetDef) -> Self {
        let (base, mid, high, accent, rock, cliff, cap) = match planet.archetype {
            PlanetArchetype::Terran => (SAND, SAVANNA, MEADOW, LUSH_FOREST, ROCK, DARK_CLIFF, SNOW),
            PlanetArchetype::Volcanic => (BASALT, ASH, ASH, SULFUR, BASALT, BASALT, ASH),
            PlanetArchetype::Glacial => (
                DEEP_ICE, PALE_ICE, PALE_ICE, DEEP_BLUE, DEEP_ICE, DEEP_BLUE, ICE_SNOW,
            ),
            PlanetArchetype::Desert => (
                RED_SAND,
                DUNE_GOLD,
                MESA_TOP,
                STRATA_DARK,
                STRATA_DARK,
                STRATA_DARK,
                MESA_TOP,
            ),
            PlanetArchetype::Bioluminescent => (
                TEAL_MOSS,
                INDIGO_ROCK,
                INDIGO_ROCK,
                VIOLET_PEAK,
                INDIGO_ROCK,
                VIOLET_PEAK,
                VIOLET_PEAK,
            ),
            PlanetArchetype::RockyMoon => {
                (MARE, HIGHLAND, HIGHLAND, HIGHLAND, MARE, HIGHLAND, EJECTA)
            }
            PlanetArchetype::GasGiant => {
                let dark_band = mul3(planet.accent_color, GAS_DARK_MULTIPLIER);
                let light_band = mix3(planet.accent_color, GAS_LIGHT_BAND, 0.45);
                let storm_band = mix3(planet.atmo_sunset_color, planet.atmo_color, 0.35);
                let vortex = scale3(planet.atmo_sunset_color, 1.15);
                (
                    dark_band, light_band, light_band, storm_band, dark_band, dark_band, vortex,
                )
            }
        };

        Self {
            archetype: planet.archetype,
            base,
            mid,
            high,
            accent,
            rock,
            cliff,
            cap,
            foam: FOAM_COLOR,
            city_warm: CITY_WARM,
            city_cool: CITY_COOL,
            magma_hot: MAGMA_HOT,
            magma_bright: MAGMA_BRIGHT,
            bio_cyan: BIO_CYAN,
            bio_violet: BIO_VIOLET,
            ocean_deep: planet.ocean_deep_color,
            ocean_shallow: planet.ocean_shallow_color,
            atmo_color: planet.atmo_color,
            sunset_color: planet.atmo_sunset_color,
            sea_level: planet.sea_level as f32,
            has_ocean: planet.has_ocean,
            has_city_lights: planet.has_city_lights,
            has_lava: planet.has_lava,
            has_biolum: planet.has_biolum,
            has_rings: planet.has_rings,
            ring_inner: planet.ring_inner,
            ring_outer: planet.ring_outer,
            atmo_density: if planet.has_atmosphere {
                planet.atmo_density
            } else {
                0.0
            },
            seed: planet.seed,
        }
    }

    /// Palette and authored-color uniforms (`vec3`) shared by both planet shaders.
    pub(crate) fn vec3_uniforms(&self) -> [(&'static str, [f32; 3]); 18] {
        [
            ("uMatBase", self.base),
            ("uMatMid", self.mid),
            ("uMatHigh", self.high),
            ("uMatAccent", self.accent),
            ("uMatRock", self.rock),
            ("uMatCliff", self.cliff),
            ("uMatCap", self.cap),
            ("uMatFoam", self.foam),
            ("uCityWarm", self.city_warm),
            ("uCityCool", self.city_cool),
            ("uMagmaHot", self.magma_hot),
            ("uMagmaBright", self.magma_bright),
            ("uBioCyan", self.bio_cyan),
            ("uBioViolet", self.bio_violet),
            ("uOceanDeep", self.ocean_deep),
            ("uOceanShallow", self.ocean_shallow),
            ("uAtmoColor", self.atmo_color),
            ("uSunsetColor", self.sunset_color),
        ]
    }

    /// Scalar material parameter uniforms shared by both planet shaders.
    pub(crate) fn scalar_uniforms(&self) -> [(&'static str, f32); 10] {
        [
            ("uSeed", (self.seed % 10000) as f32),
            ("uHasOcean", if self.has_ocean { 1.0 } else { 0.0 }),
            ("uSeaLevel", self.sea_level),
            ("uAtmoDensity", self.atmo_density),
            (
                "uHasCityLights",
                if self.has_city_lights { 1.0 } else { 0.0 },
            ),
            ("uHasLava", if self.has_lava { 1.0 } else { 0.0 }),
            ("uHasBiolum", if self.has_biolum { 1.0 } else { 0.0 }),
            ("uHasRings", if self.has_rings { 1.0 } else { 0.0 }),
            ("uRingInner", self.ring_inner),
            ("uRingOuter", self.ring_outer),
        ]
    }

    /// Upload every material uniform to `program`.
    ///
    /// `uTime` is the per-draw world clock and is uploaded by the renderer alongside
    /// view/sun/transform uniforms, not stored on the static material.
    pub(crate) fn apply(&self, gl: &Gl, program: &Program) {
        for (name, value) in self.vec3_uniforms() {
            program.set_vec3(gl, name, Vec3::from_array(value));
        }
        for (name, value) in self.scalar_uniforms() {
            program.set_f32(gl, name, value);
        }
        program.set_i32(gl, "uArchetype", self.archetype.code() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::shaders::MATERIAL_FRAGMENT_CHUNK;
    use crate::test_universe;

    fn all_planets() -> Vec<&'static PlanetDef> {
        test_universe()
            .systems
            .iter()
            .flat_map(|system| system.planets.iter())
            .collect()
    }

    fn planet_with_archetype(archetype: PlanetArchetype) -> &'static PlanetDef {
        test_universe()
            .systems
            .iter()
            .flat_map(|system| system.planets.iter())
            .find(|planet| planet.archetype == archetype)
            .unwrap_or_else(|| panic!("hero catalog should cover {archetype:?}"))
    }

    fn assert_finite_color(color: [f32; 3], label: &str) {
        assert!(
            color.iter().all(|channel| channel.is_finite()),
            "{label} must be finite, got {color:?}"
        );
    }

    #[test]
    fn every_archetype_produces_a_complete_finite_material() {
        let archetypes = [
            PlanetArchetype::Terran,
            PlanetArchetype::Volcanic,
            PlanetArchetype::Glacial,
            PlanetArchetype::Desert,
            PlanetArchetype::Bioluminescent,
            PlanetArchetype::GasGiant,
            PlanetArchetype::RockyMoon,
        ];
        for archetype in archetypes {
            let planet = planet_with_archetype(archetype);
            let material = PlanetMaterial::from_planet(planet);
            assert_eq!(material.archetype, archetype);
            for (name, color) in material.vec3_uniforms() {
                assert_finite_color(color, &format!("{} {name}", planet.name));
            }
            for (name, value) in material.scalar_uniforms() {
                assert!(
                    value.is_finite(),
                    "{} {name} must be finite, got {value}",
                    planet.name
                );
            }
            assert!(material.atmo_density >= 0.0);
            assert!(material.seed == planet.seed);
        }
    }

    #[test]
    fn authored_planetdef_colors_and_features_are_preserved() {
        for planet in all_planets() {
            let material = PlanetMaterial::from_planet(planet);
            assert_eq!(
                material.ocean_deep, planet.ocean_deep_color,
                "{} ocean deep color drifted",
                planet.name
            );
            assert_eq!(
                material.ocean_shallow, planet.ocean_shallow_color,
                "{} ocean shallow color drifted",
                planet.name
            );
            assert_eq!(
                material.atmo_color, planet.atmo_color,
                "{} atmosphere color drifted",
                planet.name
            );
            assert_eq!(
                material.sunset_color, planet.atmo_sunset_color,
                "{} sunset color drifted",
                planet.name
            );
            assert_eq!(material.sea_level, planet.sea_level as f32);
            assert_eq!(material.has_ocean, planet.has_ocean);
            assert_eq!(material.has_city_lights, planet.has_city_lights);
            assert_eq!(material.has_lava, planet.has_lava);
            assert_eq!(material.has_biolum, planet.has_biolum);
            assert_eq!(material.has_rings, planet.has_rings);
            assert_eq!(material.ring_inner, planet.ring_inner);
            assert_eq!(material.ring_outer, planet.ring_outer);
            assert_eq!(
                material.atmo_density,
                if planet.has_atmosphere {
                    planet.atmo_density
                } else {
                    0.0
                }
            );
        }
    }

    #[test]
    fn gas_giant_palette_derives_from_authored_accent_and_atmosphere() {
        let gas = planet_with_archetype(PlanetArchetype::GasGiant);
        let material = PlanetMaterial::from_planet(gas);
        let expected_dark = mul3(gas.accent_color, GAS_DARK_MULTIPLIER);
        let expected_light = mix3(gas.accent_color, GAS_LIGHT_BAND, 0.45);
        let expected_storm = mix3(gas.atmo_sunset_color, gas.atmo_color, 0.35);
        let expected_vortex = scale3(gas.atmo_sunset_color, 1.15);
        assert_eq!(material.base, expected_dark);
        assert_eq!(material.mid, expected_light);
        assert_eq!(material.accent, expected_storm);
        assert_eq!(material.cap, expected_vortex);

        let mut different = gas.clone();
        different.accent_color = [0.2, 0.3, 0.9];
        let rebuilt = PlanetMaterial::from_planet(&different);
        assert_ne!(rebuilt.base, material.base);
        assert_ne!(rebuilt.mid, material.mid);
    }

    #[test]
    fn material_uniform_names_exactly_match_the_shared_glsl_block() {
        let declarations: Vec<&str> = MATERIAL_FRAGMENT_CHUNK
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("uniform "))
            .map(|line| {
                let declaration = line.split("//").next().unwrap_or(line).trim();
                declaration
                    .trim_end_matches(';')
                    .split_whitespace()
                    .last()
                    .expect("uniform declaration has a name")
            })
            .collect();

        let material = PlanetMaterial::from_planet(planet_with_archetype(PlanetArchetype::Terran));
        let mut expected: Vec<&str> = material
            .vec3_uniforms()
            .iter()
            .map(|(name, _)| *name)
            .chain(material.scalar_uniforms().iter().map(|(name, _)| *name))
            .chain(std::iter::once("uArchetype"))
            .collect();
        // `uTime` is the per-draw world clock and is uploaded separately by the renderer.
        expected.push("uTime");
        expected.sort_unstable();

        let mut actual: Vec<&str> = declarations.clone();
        actual.sort_unstable();
        assert_eq!(
            actual, expected,
            "shared material uniforms must be exactly the ones Rust uploads"
        );

        let mut deduped = declarations.clone();
        deduped.sort_unstable();
        deduped.dedup();
        assert_eq!(
            deduped.len(),
            declarations.len(),
            "shared material chunk must declare each uniform once"
        );
    }

    #[test]
    fn near_and_far_shaders_declare_no_duplicate_material_or_palette_state() {
        for (name, source) in [
            ("TERRAIN_FS", crate::render::shaders::TERRAIN_FS),
            (
                "DISTANT_PLANET_FS",
                crate::render::shaders::DISTANT_PLANET_FS,
            ),
        ] {
            for (uniform, _) in
                PlanetMaterial::from_planet(planet_with_archetype(PlanetArchetype::Terran))
                    .vec3_uniforms()
            {
                let declaration = format!("uniform vec3 {uniform};");
                assert_eq!(
                    source.matches(&declaration).count(),
                    1,
                    "{name} must declare {uniform} exactly once via the shared material chunk"
                );
            }
        }
    }

    #[test]
    fn renderer_uploads_shared_material_to_both_paths_and_draws_distant_clouds() {
        let renderer = include_str!("mod.rs");
        assert_eq!(
            renderer
                .matches("material.apply(&self.gl, &self.prog_terrain)")
                .count(),
            1,
            "focused terrain pass must upload the shared planet material"
        );
        assert_eq!(
            renderer
                .matches("material.apply(&self.gl, &self.prog_distant_planet)")
                .count(),
            1,
            "distant/non-focused planet pass must upload the same shared planet material"
        );
        assert!(
            renderer.matches("self.draw_cloud_layer(").count() >= 2,
            "focused and distant/non-focused paths must both draw the shared cloud layer"
        );

        let sphere_start = renderer
            .find("fn draw_planet_sphere")
            .expect("renderer must keep the shared procedural planet sphere helper");
        let sphere_body = &renderer[sphere_start..];
        let sphere_end = sphere_body
            .find("fn draw_distant_planet")
            .expect("draw_distant_planet should follow draw_planet_sphere");
        let sphere = &sphere_body[..sphere_end];
        assert!(
            sphere.contains("material.apply(&self.gl, &self.prog_distant_planet)"),
            "distant sphere helper (non-focused bodies and LOD far base) must upload the shared material"
        );

        let distant_start = renderer
            .find("fn draw_distant_planet")
            .expect("renderer must keep draw_distant_planet");
        let distant_body = &renderer[distant_start..];
        let distant_end = distant_body
            .find("fn draw_unit_sphere")
            .expect("draw_unit_sphere should follow draw_distant_planet");
        let distant = &distant_body[..distant_end];
        assert!(
            distant.contains("if p.has_clouds"),
            "distant/non-focused planets must render cloud shells when authored"
        );
        assert!(
            distant.contains("self.draw_cloud_layer("),
            "distant/non-focused planets must call the shared cloud pass"
        );
    }

    #[test]
    fn all_shipped_archetypes_are_present_in_the_catalog() {
        let observed: Vec<PlanetArchetype> = all_planets()
            .iter()
            .map(|planet| planet.archetype)
            .collect();
        for archetype in [
            PlanetArchetype::Terran,
            PlanetArchetype::Volcanic,
            PlanetArchetype::Glacial,
            PlanetArchetype::Desert,
            PlanetArchetype::Bioluminescent,
            PlanetArchetype::GasGiant,
            PlanetArchetype::RockyMoon,
        ] {
            assert!(observed.contains(&archetype), "catalog lacks {archetype:?}");
        }
    }
}
