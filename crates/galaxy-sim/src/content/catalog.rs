//! Declarative hero-system and planet catalog for AETHER.
//!
//! Authored content lives in `catalog.toml` and is embedded with [`include_str!`]. This module
//! deserializes it with `serde`, applies shared/archetype defaults so entries only specify
//! overrides, resolves stable authored slugs (including moon parent references), validates every
//! invariant, and returns neutral `sim::universe` definitions. Orbital evaluation and galaxy
//! generation stay in Rust; only data lives in the catalog file.
//!
//! Runtime identity is the catalog position: `GalaxyUniverse::systems` and `StarSystem::planets`
//! order is the single authoritative index used by summaries, camera/telemetry, rendering, and
//! the bridge. Authored slugs are validated as unique stable identifiers so content can be
//! reordered and cross-referenced (`parent`) without duplicating positional indices.

use std::collections::{HashMap, HashSet};
use std::fmt;

use glam::DVec3;
use serde::Deserialize;

use crate::sim::universe::{
    GalaxyUniverse, OrbitalElements, PlanetArchetype, PlanetDef, StarSystem, parent_radii_to_au,
    validate_moon_orbit,
};

const CATALOG_SOURCE: &str = include_str!("catalog.toml");

const DEFAULT_ATMO_DENSITY: f32 = 1.0;
const DEFAULT_ATMO_HEIGHT_RATIO: f32 = 0.075;
const DEFAULT_SEA_LEVEL: f64 = -1.0;
const DEFAULT_MAX_TERRAIN_RELIEF: f64 = 0.035;
const GAS_GIANT_MAX_TERRAIN_RELIEF: f64 = 0.001;
const MIN_RING_INNER_RADII: f32 = 1.0;

/// Structured catalog parse/resolution/validation failure.
#[derive(Debug, Clone, PartialEq)]
pub enum CatalogError {
    Parse {
        message: String,
    },
    EmptyCatalog,
    InvalidSlug {
        location: String,
        id: String,
        reason: &'static str,
    },
    DuplicateSystemId {
        id: String,
    },
    DuplicatePlanetId {
        system: String,
        planet: String,
    },
    DuplicateSeed {
        seed: u64,
        first: String,
        second: String,
    },
    InvalidSystem {
        system: String,
        field: &'static str,
        message: String,
    },
    InvalidPlanet {
        system: String,
        planet: String,
        field: &'static str,
        message: String,
    },
    MissingColor {
        system: String,
        planet: String,
        field: &'static str,
    },
    InvalidColor {
        system: String,
        planet: String,
        field: &'static str,
        value: [f32; 3],
    },
    UnknownParent {
        system: String,
        planet: String,
        parent: String,
    },
    ParentCycle {
        system: String,
        chain: Vec<String>,
    },
    ParentOrder {
        system: String,
        planet: String,
        parent: String,
        planet_index: usize,
        parent_index: usize,
    },
    InvalidOrbit {
        system: String,
        planet: String,
        message: String,
    },
    InvalidMoonOrbit {
        system: String,
        planet: String,
        parent: String,
        message: String,
    },
    InvalidCatalog {
        message: String,
    },
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse { message } => write!(f, "failed to parse catalog TOML: {message}"),
            Self::EmptyCatalog => write!(f, "catalog must define at least one star system"),
            Self::InvalidSlug {
                location,
                id,
                reason,
            } => write!(f, "invalid catalog id {id:?} for {location}: {reason}"),
            Self::DuplicateSystemId { id } => write!(f, "duplicate system id {id:?}"),
            Self::DuplicatePlanetId { system, planet } => {
                write!(f, "duplicate planet id {planet:?} in system {system:?}")
            }
            Self::DuplicateSeed {
                seed,
                first,
                second,
            } => write!(
                f,
                "duplicate planet seed {seed} used by {first} and {second}"
            ),
            Self::InvalidSystem {
                system,
                field,
                message,
            } => write!(f, "system {system:?} field {field}: {message}"),
            Self::InvalidPlanet {
                system,
                planet,
                field,
                message,
            } => write!(f, "planet {system}/{planet} field {field}: {message}"),
            Self::MissingColor {
                system,
                planet,
                field,
            } => write!(
                f,
                "planet {system}/{planet} is missing required color {field:?}"
            ),
            Self::InvalidColor {
                system,
                planet,
                field,
                value,
            } => write!(
                f,
                "planet {system}/{planet} color {field} must have finite RGB components in [0, 1], got {value:?}"
            ),
            Self::UnknownParent {
                system,
                planet,
                parent,
            } => write!(
                f,
                "planet {system}/{planet} references unknown parent {parent:?}"
            ),
            Self::ParentCycle { system, chain } => write!(
                f,
                "planet parent cycle in system {system:?}: {}",
                chain.join(" -> ")
            ),
            Self::ParentOrder {
                system,
                planet,
                parent,
                planet_index,
                parent_index,
            } => write!(
                f,
                "planet {system}/{planet} at index {planet_index} must appear after its parent {parent:?} at index {parent_index}"
            ),
            Self::InvalidOrbit {
                system,
                planet,
                message,
            } => write!(f, "planet {system}/{planet} orbit invalid: {message}"),
            Self::InvalidMoonOrbit {
                system,
                planet,
                parent,
                message,
            } => write!(
                f,
                "moon {system}/{planet} orbit invalid relative to parent {parent:?}: {message}"
            ),
            Self::InvalidCatalog { message } => write!(f, "invalid universe catalog: {message}"),
        }
    }
}

impl std::error::Error for CatalogError {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogSpec {
    systems: Vec<SystemSpec>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SystemSpec {
    id: String,
    name: String,
    sector: String,
    spectral_class: String,
    galaxy_pos_ly: [f64; 3],
    star_color: [f32; 3],
    star_radius_au: f64,
    luminosity: f32,
    planets: Vec<PlanetSpec>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OrbitSpec {
    #[serde(default)]
    semi_major_axis_au: Option<f64>,
    #[serde(default)]
    semi_major_axis_parent_radii: Option<f64>,
    mean_motion_rad_per_s: f64,
    mean_anomaly_epoch_rad: f64,
    #[serde(default)]
    inclination_rad: f64,
    #[serde(default)]
    eccentricity: f64,
    #[serde(default)]
    longitude_of_ascending_node_rad: f64,
    #[serde(default)]
    argument_of_periapsis_rad: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanetSpec {
    id: String,
    name: String,
    subtitle: String,
    archetype: PlanetArchetype,
    seed: u64,
    radius_km: f64,
    orbit: OrbitSpec,
    axial_tilt: f64,
    rotation_speed: f64,
    #[serde(default)]
    parent: Option<String>,

    #[serde(default)]
    has_rings: Option<bool>,
    #[serde(default)]
    ring_inner: Option<f32>,
    #[serde(default)]
    ring_outer: Option<f32>,
    #[serde(default)]
    ring_color: Option<[f32; 3]>,

    #[serde(default)]
    has_atmosphere: Option<bool>,
    #[serde(default)]
    atmo_color: Option<[f32; 3]>,
    #[serde(default)]
    atmo_sunset_color: Option<[f32; 3]>,
    #[serde(default)]
    atmo_density: Option<f32>,
    #[serde(default)]
    atmo_height_ratio: Option<f32>,

    #[serde(default)]
    has_clouds: Option<bool>,
    #[serde(default)]
    cloud_coverage: Option<f32>,
    #[serde(default)]
    cloud_color: Option<[f32; 3]>,

    #[serde(default)]
    has_ocean: Option<bool>,
    #[serde(default)]
    sea_level: Option<f64>,
    #[serde(default)]
    ocean_deep_color: Option<[f32; 3]>,
    #[serde(default)]
    ocean_shallow_color: Option<[f32; 3]>,

    #[serde(default)]
    has_city_lights: Option<bool>,
    #[serde(default)]
    has_lava: Option<bool>,
    #[serde(default)]
    has_biolum: Option<bool>,
    #[serde(default)]
    max_terrain_relief: Option<f64>,
    #[serde(default)]
    accent_color: Option<[f32; 3]>,
}

fn default_has_clouds(archetype: PlanetArchetype) -> bool {
    !matches!(
        archetype,
        PlanetArchetype::GasGiant | PlanetArchetype::RockyMoon
    )
}

fn default_has_ocean(archetype: PlanetArchetype) -> bool {
    matches!(
        archetype,
        PlanetArchetype::Terran | PlanetArchetype::Glacial | PlanetArchetype::Bioluminescent
    )
}

fn default_has_lava(archetype: PlanetArchetype) -> bool {
    archetype == PlanetArchetype::Volcanic
}

fn default_has_biolum(archetype: PlanetArchetype) -> bool {
    archetype == PlanetArchetype::Bioluminescent
}

fn default_max_terrain_relief(archetype: PlanetArchetype) -> f64 {
    if archetype == PlanetArchetype::GasGiant {
        GAS_GIANT_MAX_TERRAIN_RELIEF
    } else {
        DEFAULT_MAX_TERRAIN_RELIEF
    }
}

fn invalid_planet(
    system: &str,
    planet: &str,
    field: &'static str,
    message: impl Into<String>,
) -> CatalogError {
    CatalogError::InvalidPlanet {
        system: system.to_string(),
        planet: planet.to_string(),
        field,
        message: message.into(),
    }
}

fn invalid_orbit(system: &str, planet: &str, message: impl Into<String>) -> CatalogError {
    CatalogError::InvalidOrbit {
        system: system.to_string(),
        planet: planet.to_string(),
        message: message.into(),
    }
}

fn required_color(
    value: Option<[f32; 3]>,
    system: &str,
    planet: &str,
    field: &'static str,
) -> Result<[f32; 3], CatalogError> {
    let color = value.ok_or_else(|| CatalogError::MissingColor {
        system: system.to_string(),
        planet: planet.to_string(),
        field,
    })?;
    validate_color(color, system, planet, field)?;
    Ok(color)
}

fn validate_color(
    color: [f32; 3],
    system: &str,
    planet: &str,
    field: &'static str,
) -> Result<(), CatalogError> {
    if color
        .iter()
        .any(|channel| !channel.is_finite() || !(0.0..=1.0).contains(channel))
    {
        return Err(CatalogError::InvalidColor {
            system: system.to_string(),
            planet: planet.to_string(),
            field,
            value: color,
        });
    }
    Ok(())
}

fn validate_slug(location: String, id: &str) -> Result<(), CatalogError> {
    let valid_chars = id
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    if id.is_empty()
        || id.starts_with('-')
        || id.ends_with('-')
        || id.contains("--")
        || !valid_chars
    {
        return Err(CatalogError::InvalidSlug {
            location,
            id: id.to_string(),
            reason: "use non-empty lowercase ASCII letters, digits, and single hyphens",
        });
    }
    Ok(())
}

fn parse_catalog(source: &str) -> Result<Vec<StarSystem>, CatalogError> {
    let spec: CatalogSpec = toml::from_str(source).map_err(|err| CatalogError::Parse {
        message: err.to_string(),
    })?;
    compile_catalog(spec)
}

fn compile_catalog(spec: CatalogSpec) -> Result<Vec<StarSystem>, CatalogError> {
    if spec.systems.is_empty() {
        return Err(CatalogError::EmptyCatalog);
    }

    let mut system_ids = HashSet::new();
    let mut seeds: HashMap<u64, String> = HashMap::new();
    for system in &spec.systems {
        validate_slug(format!("system {:?}", system.id), &system.id)?;
        if !system_ids.insert(system.id.as_str()) {
            return Err(CatalogError::DuplicateSystemId {
                id: system.id.clone(),
            });
        }
        let mut planet_ids = HashSet::new();
        for planet in &system.planets {
            validate_slug(
                format!("planet {:?} in system {:?}", planet.id, system.id),
                &planet.id,
            )?;
            if !planet_ids.insert(planet.id.as_str()) {
                return Err(CatalogError::DuplicatePlanetId {
                    system: system.id.clone(),
                    planet: planet.id.clone(),
                });
            }
            let location = format!("{}/{}", system.id, planet.id);
            if let Some(first) = seeds.insert(planet.seed, location.clone()) {
                return Err(CatalogError::DuplicateSeed {
                    seed: planet.seed,
                    first,
                    second: location,
                });
            }
        }
    }

    let mut systems = Vec::with_capacity(spec.systems.len());
    for system in &spec.systems {
        systems.push(compile_system(system)?);
    }
    Ok(systems)
}

fn compile_system(spec: &SystemSpec) -> Result<StarSystem, CatalogError> {
    validate_system(spec)?;
    let system_id = spec.id.as_str();

    let index_by_slug: HashMap<&str, usize> = spec
        .planets
        .iter()
        .enumerate()
        .map(|(index, planet)| (planet.id.as_str(), index))
        .collect();

    let mut parent_indices = Vec::with_capacity(spec.planets.len());
    for planet in &spec.planets {
        let parent_index = match &planet.parent {
            Some(parent_slug) => {
                Some(*index_by_slug.get(parent_slug.as_str()).ok_or_else(|| {
                    CatalogError::UnknownParent {
                        system: spec.id.clone(),
                        planet: planet.id.clone(),
                        parent: parent_slug.clone(),
                    }
                })?)
            }
            None => None,
        };
        parent_indices.push(parent_index);
    }

    // Detect parent cycles before checking ordering so cycles get a dedicated error.
    for start in 0..spec.planets.len() {
        let mut chain: Vec<usize> = Vec::new();
        let mut current = Some(start);
        while let Some(index) = current {
            if let Some(cycle_start) = chain.iter().position(|&seen| seen == index) {
                return Err(CatalogError::ParentCycle {
                    system: spec.id.clone(),
                    chain: chain[cycle_start..]
                        .iter()
                        .map(|&idx| spec.planets[idx].id.clone())
                        .collect(),
                });
            }
            chain.push(index);
            current = parent_indices[index];
        }
    }

    for (index, planet) in spec.planets.iter().enumerate() {
        if let Some(parent_index) = parent_indices[index]
            && parent_index >= index
        {
            return Err(CatalogError::ParentOrder {
                system: spec.id.clone(),
                planet: planet.id.clone(),
                parent: spec.planets[parent_index].id.clone(),
                planet_index: index,
                parent_index,
            });
        }
    }

    let mut planets = Vec::with_capacity(spec.planets.len());
    for (index, planet_spec) in spec.planets.iter().enumerate() {
        let parent_index = parent_indices[index];
        let parent = parent_index.map(|idx| &planets[idx]);
        let planet = compile_planet(
            system_id,
            planet_spec,
            parent_index,
            parent,
            spec.star_radius_au,
        )?;
        if let Some(parent_idx) = parent_index {
            validate_moon_orbit(&planet, &planets[parent_idx]).map_err(|message| {
                CatalogError::InvalidMoonOrbit {
                    system: spec.id.clone(),
                    planet: planet_spec.id.clone(),
                    parent: spec.planets[parent_idx].id.clone(),
                    message,
                }
            })?;
        }
        planets.push(planet);
    }

    Ok(StarSystem {
        name: spec.name.clone(),
        sector: spec.sector.clone(),
        spectral_class: spec.spectral_class.clone(),
        galaxy_pos_ly: DVec3::from_array(spec.galaxy_pos_ly),
        star_color: spec.star_color,
        star_radius_au: spec.star_radius_au,
        luminosity: spec.luminosity,
        planets,
    })
}

fn validate_system(spec: &SystemSpec) -> Result<(), CatalogError> {
    let invalid = |field: &'static str, message: String| CatalogError::InvalidSystem {
        system: spec.id.clone(),
        field,
        message,
    };
    for (field, value) in [
        ("name", spec.name.as_str()),
        ("sector", spec.sector.as_str()),
        ("spectral_class", spec.spectral_class.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(invalid(field, "must not be empty".to_string()));
        }
    }
    if spec.galaxy_pos_ly.iter().any(|coord| !coord.is_finite()) {
        return Err(invalid(
            "galaxy_pos_ly",
            format!("coordinates must be finite, got {:?}", spec.galaxy_pos_ly),
        ));
    }
    if spec
        .star_color
        .iter()
        .any(|channel| !channel.is_finite() || !(0.0..=1.0).contains(channel))
    {
        return Err(invalid(
            "star_color",
            format!(
                "RGB components must be finite and in [0, 1], got {:?}",
                spec.star_color
            ),
        ));
    }
    if !spec.star_radius_au.is_finite() || spec.star_radius_au <= 0.0 {
        return Err(invalid(
            "star_radius_au",
            format!("must be finite and positive, got {}", spec.star_radius_au),
        ));
    }
    if !spec.luminosity.is_finite() || spec.luminosity <= 0.0 {
        return Err(invalid(
            "luminosity",
            format!("must be finite and positive, got {}", spec.luminosity),
        ));
    }
    Ok(())
}

fn compile_planet(
    system_id: &str,
    spec: &PlanetSpec,
    parent_index: Option<usize>,
    parent: Option<&PlanetDef>,
    star_radius_au: f64,
) -> Result<PlanetDef, CatalogError> {
    let planet_id = spec.id.as_str();
    for (field, value) in [
        ("name", spec.name.as_str()),
        ("subtitle", spec.subtitle.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(invalid_planet(
                system_id,
                planet_id,
                field,
                "must not be empty",
            ));
        }
    }
    if !spec.radius_km.is_finite() || spec.radius_km <= 0.0 {
        return Err(invalid_planet(
            system_id,
            planet_id,
            "radius_km",
            format!("must be finite and positive, got {}", spec.radius_km),
        ));
    }
    if !spec.axial_tilt.is_finite() || spec.axial_tilt.abs() > std::f64::consts::PI {
        return Err(invalid_planet(
            system_id,
            planet_id,
            "axial_tilt",
            format!(
                "must be finite and within [-pi, pi], got {}",
                spec.axial_tilt
            ),
        ));
    }
    if !spec.rotation_speed.is_finite() || spec.rotation_speed <= 0.0 {
        return Err(invalid_planet(
            system_id,
            planet_id,
            "rotation_speed",
            format!("must be finite and positive, got {}", spec.rotation_speed),
        ));
    }

    let semi_major_axis_au = match parent_index {
        Some(_) => {
            let parent = parent.expect("resolved parent must be built before child");
            match (
                spec.orbit.semi_major_axis_au,
                spec.orbit.semi_major_axis_parent_radii,
            ) {
                (Some(_), Some(_)) => {
                    return Err(invalid_orbit(
                        system_id,
                        planet_id,
                        "specify only one of semi_major_axis_au and semi_major_axis_parent_radii",
                    ));
                }
                (Some(au), None) => au,
                (None, Some(parent_radii)) => parent_radii_to_au(parent.radius_km, parent_radii),
                (None, None) => {
                    return Err(invalid_orbit(
                        system_id,
                        planet_id,
                        "missing semi-major axis (use semi_major_axis_au or semi_major_axis_parent_radii)",
                    ));
                }
            }
        }
        None => {
            if spec.orbit.semi_major_axis_parent_radii.is_some() {
                return Err(invalid_orbit(
                    system_id,
                    planet_id,
                    "semi_major_axis_parent_radii requires a parent body",
                ));
            }
            spec.orbit
                .semi_major_axis_au
                .ok_or_else(|| invalid_orbit(system_id, planet_id, "missing semi_major_axis_au"))?
        }
    };

    let orbit = if spec.orbit.eccentricity == 0.0
        && spec.orbit.longitude_of_ascending_node_rad == 0.0
        && spec.orbit.argument_of_periapsis_rad == 0.0
    {
        OrbitalElements::circular(
            semi_major_axis_au,
            spec.orbit.mean_motion_rad_per_s,
            spec.orbit.mean_anomaly_epoch_rad,
            spec.orbit.inclination_rad,
        )
    } else {
        OrbitalElements {
            semi_major_axis_au,
            eccentricity: spec.orbit.eccentricity,
            inclination_rad: spec.orbit.inclination_rad,
            longitude_of_ascending_node_rad: spec.orbit.longitude_of_ascending_node_rad,
            argument_of_periapsis_rad: spec.orbit.argument_of_periapsis_rad,
            mean_anomaly_epoch_rad: spec.orbit.mean_anomaly_epoch_rad,
            mean_motion_rad_per_s: spec.orbit.mean_motion_rad_per_s,
        }
    };
    orbit
        .validate()
        .map_err(|message| invalid_orbit(system_id, planet_id, message))?;
    if parent_index.is_none() && orbit.semi_major_axis_au <= star_radius_au {
        return Err(invalid_orbit(
            system_id,
            planet_id,
            format!(
                "planet semi-major axis {} AU must clear the host star radius {} AU",
                orbit.semi_major_axis_au, star_radius_au
            ),
        ));
    }

    let archetype = spec.archetype;

    let has_rings = spec.has_rings.unwrap_or(false);
    let ring_inner = spec.ring_inner.unwrap_or(0.0);
    let ring_outer = spec.ring_outer.unwrap_or(0.0);
    let ring_color = if has_rings {
        if !ring_inner.is_finite()
            || !ring_outer.is_finite()
            || ring_inner <= MIN_RING_INNER_RADII
            || ring_outer <= ring_inner
        {
            return Err(invalid_planet(
                system_id,
                planet_id,
                "ring_bounds",
                format!(
                    "rings require finite bounds with {MIN_RING_INNER_RADII} < inner < outer, got inner={ring_inner}, outer={ring_outer}"
                ),
            ));
        }
        required_color(spec.ring_color, system_id, planet_id, "ring_color")?
    } else {
        if ring_inner != 0.0 || ring_outer != 0.0 {
            return Err(invalid_planet(
                system_id,
                planet_id,
                "ring_bounds",
                "ring_inner and ring_outer must be 0 when has_rings is false",
            ));
        }
        if spec.ring_color.is_some() {
            return Err(invalid_planet(
                system_id,
                planet_id,
                "ring_color",
                "ring_color requires has_rings = true",
            ));
        }
        [0.0; 3]
    };

    let has_atmosphere = spec.has_atmosphere.unwrap_or(true);
    let atmo_density = spec.atmo_density.unwrap_or(if has_atmosphere {
        DEFAULT_ATMO_DENSITY
    } else {
        0.0
    });
    let atmo_height_ratio = spec.atmo_height_ratio.unwrap_or(if has_atmosphere {
        DEFAULT_ATMO_HEIGHT_RATIO
    } else {
        0.0
    });
    let (atmo_color, atmo_sunset_color) = if has_atmosphere {
        let color = required_color(spec.atmo_color, system_id, planet_id, "atmo_color")?;
        let sunset = required_color(
            spec.atmo_sunset_color,
            system_id,
            planet_id,
            "atmo_sunset_color",
        )?;
        if !atmo_density.is_finite() || atmo_density <= 0.0 {
            return Err(invalid_planet(
                system_id,
                planet_id,
                "atmo_density",
                format!("must be finite and positive, got {atmo_density}"),
            ));
        }
        if !atmo_height_ratio.is_finite() || atmo_height_ratio <= 0.0 || atmo_height_ratio >= 1.0 {
            return Err(invalid_planet(
                system_id,
                planet_id,
                "atmo_height_ratio",
                format!("must be finite and in (0, 1), got {atmo_height_ratio}"),
            ));
        }
        (color, sunset)
    } else {
        if atmo_density != 0.0 || atmo_height_ratio != 0.0 {
            return Err(invalid_planet(
                system_id,
                planet_id,
                "atmo_density",
                "atmo_density and atmo_height_ratio must be 0 when has_atmosphere is false",
            ));
        }
        if spec.atmo_color.is_some() || spec.atmo_sunset_color.is_some() {
            return Err(invalid_planet(
                system_id,
                planet_id,
                "atmo_color",
                "atmosphere colors require has_atmosphere = true",
            ));
        }
        ([0.0; 3], [0.0; 3])
    };

    let has_clouds = spec
        .has_clouds
        .unwrap_or_else(|| default_has_clouds(archetype));
    if has_clouds && !has_atmosphere {
        return Err(invalid_planet(
            system_id,
            planet_id,
            "has_clouds",
            "clouds require has_atmosphere = true",
        ));
    }
    let cloud_coverage = spec.cloud_coverage.unwrap_or(0.0);
    let cloud_color = if has_clouds {
        if !cloud_coverage.is_finite() || cloud_coverage <= 0.0 || cloud_coverage > 1.0 {
            return Err(invalid_planet(
                system_id,
                planet_id,
                "cloud_coverage",
                format!("must be finite and in (0, 1], got {cloud_coverage}"),
            ));
        }
        required_color(spec.cloud_color, system_id, planet_id, "cloud_color")?
    } else {
        if cloud_coverage != 0.0 {
            return Err(invalid_planet(
                system_id,
                planet_id,
                "cloud_coverage",
                "cloud_coverage must be 0 when has_clouds is false",
            ));
        }
        if spec.cloud_color.is_some() {
            return Err(invalid_planet(
                system_id,
                planet_id,
                "cloud_color",
                "cloud_color requires has_clouds = true",
            ));
        }
        [1.0; 3]
    };

    let has_ocean = spec
        .has_ocean
        .unwrap_or_else(|| default_has_ocean(archetype));
    if has_ocean && !has_atmosphere {
        return Err(invalid_planet(
            system_id,
            planet_id,
            "has_ocean",
            "ocean worlds require has_atmosphere = true",
        ));
    }
    let sea_level = spec.sea_level.unwrap_or(DEFAULT_SEA_LEVEL);
    if !sea_level.is_finite() || !(-1.0..=1.0).contains(&sea_level) {
        return Err(invalid_planet(
            system_id,
            planet_id,
            "sea_level",
            format!("must be finite and in [-1, 1], got {sea_level}"),
        ));
    }
    if !has_ocean && sea_level >= 0.0 {
        return Err(invalid_planet(
            system_id,
            planet_id,
            "sea_level",
            format!("must be negative when has_ocean is false, got {sea_level}"),
        ));
    }
    let (ocean_deep_color, ocean_shallow_color) = if has_ocean {
        let deep = required_color(
            spec.ocean_deep_color,
            system_id,
            planet_id,
            "ocean_deep_color",
        )?;
        let shallow = required_color(
            spec.ocean_shallow_color,
            system_id,
            planet_id,
            "ocean_shallow_color",
        )?;
        (deep, shallow)
    } else {
        if spec.ocean_deep_color.is_some() || spec.ocean_shallow_color.is_some() {
            return Err(invalid_planet(
                system_id,
                planet_id,
                "ocean_deep_color",
                "ocean colors require has_ocean = true",
            ));
        }
        ([0.0; 3], [0.0; 3])
    };

    let max_terrain_relief = spec
        .max_terrain_relief
        .unwrap_or_else(|| default_max_terrain_relief(archetype));
    if !max_terrain_relief.is_finite() || max_terrain_relief <= 0.0 || max_terrain_relief >= 0.5 {
        return Err(invalid_planet(
            system_id,
            planet_id,
            "max_terrain_relief",
            format!("must be finite and in (0, 0.5), got {max_terrain_relief}"),
        ));
    }

    let accent_color = required_color(spec.accent_color, system_id, planet_id, "accent_color")?;

    Ok(PlanetDef {
        name: spec.name.clone(),
        subtitle: spec.subtitle.clone(),
        archetype,
        seed: spec.seed,
        radius_km: spec.radius_km,
        orbit,
        axial_tilt: spec.axial_tilt,
        rotation_speed: spec.rotation_speed,
        parent_index,
        has_rings,
        ring_inner,
        ring_outer,
        ring_color,
        has_atmosphere,
        atmo_color,
        atmo_sunset_color,
        atmo_density,
        atmo_height_ratio,
        has_clouds,
        cloud_coverage,
        cloud_color,
        has_ocean,
        sea_level,
        ocean_deep_color,
        ocean_shallow_color,
        has_city_lights: spec.has_city_lights.unwrap_or(false),
        has_lava: spec.has_lava.unwrap_or_else(|| default_has_lava(archetype)),
        has_biolum: spec
            .has_biolum
            .unwrap_or_else(|| default_has_biolum(archetype)),
        max_terrain_relief,
        accent_color,
    })
}

fn load_shipped_catalog() -> Result<Vec<StarSystem>, CatalogError> {
    parse_catalog(CATALOG_SOURCE)
}

impl GalaxyUniverse {
    /// Generate the curated galaxy from the validated declarative catalog, returning structured
    /// errors if the catalog is malformed or violates invariants.
    pub fn try_generate(seed: u64) -> Result<Self, CatalogError> {
        let systems = load_shipped_catalog()?;
        Self::generate_with_systems(seed, systems)
            .map_err(|message| CatalogError::InvalidCatalog { message })
    }

    /// Generate the complete curated galaxy: authored hero systems plus procedural spiral
    /// stars, nebulae, and deep-sky background stars for the given seed.
    #[cfg(test)]
    pub fn generate(seed: u64) -> Self {
        Self::try_generate(seed).unwrap_or_else(|err| panic!("invalid galaxy catalog: {err}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::universe::MAX_MOON_ORBIT_PARENT_RADII;

    fn catalog_with_planets(planets: &str) -> String {
        format!(
            r#"
[[systems]]
id = "test-system"
name = "Test System"
sector = "Test Sector"
spectral_class = "G2V"
galaxy_pos_ly = [0.0, 0.0, 0.0]
star_color = [1.0, 1.0, 1.0]
star_radius_au = 0.01
luminosity = 1.0
{planets}
"#
        )
    }

    fn core_planet(id: &str, archetype: &str, seed: u64) -> String {
        format!(
            r#"
  [[systems.planets]]
  id = "{id}"
  name = "{id}"
  subtitle = "Test Body"
  archetype = "{archetype}"
  seed = {seed}
  radius_km = 6000.0
  orbit = {{ semi_major_axis_au = 1.0, mean_motion_rad_per_s = 0.01, mean_anomaly_epoch_rad = 0.0, inclination_rad = 0.0 }}
  axial_tilt = 0.2
  rotation_speed = 0.01
  atmo_color = [0.2, 0.4, 1.0]
  atmo_sunset_color = [1.0, 0.4, 0.2]
  accent_color = [0.2, 0.8, 0.6]
"#
        )
    }

    fn desert_planet(id: &str, seed: u64) -> String {
        format!(
            "{}{}",
            core_planet(id, "desert", seed),
            "  cloud_coverage = 0.3\n  cloud_color = [0.9, 0.9, 0.9]\n"
        )
    }

    #[test]
    fn shipped_catalog_is_valid_and_preserves_authored_content() {
        let systems = load_shipped_catalog().expect("shipped catalog must validate");
        let names: Vec<&str> = systems.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Helios Prime",
                "Cygnus Vela",
                "Sagittarius Crown",
                "Lyra Rift",
                "Kepler Haven"
            ]
        );
        let counts: Vec<usize> = systems.iter().map(|s| s.planets.len()).collect();
        assert_eq!(counts, vec![6, 3, 2, 2, 2]);

        for system in &systems {
            system
                .validate_orbits()
                .unwrap_or_else(|err| panic!("{}: {err}", system.name));
        }

        let helios = &systems[0];
        let hyperion = &helios.planets[4];
        let titanis = &helios.planets[5];
        assert_eq!(hyperion.name, "Hyperion");
        assert_eq!(hyperion.radius_km, 46_000.0);
        assert_eq!(titanis.name, "Titanis");
        assert_eq!(titanis.parent_index, Some(4));
        assert!(
            (titanis.orbit.semi_major_axis_au - parent_radii_to_au(hyperion.radius_km, 20.0)).abs()
                < 1e-15
        );
        assert!(!hyperion.has_clouds);
        assert_eq!(hyperion.sea_level, -1.0);
        assert_eq!(hyperion.max_terrain_relief, 0.001);

        let aurelia = &helios.planets[1];
        assert!(aurelia.has_ocean);
        assert!(aurelia.has_city_lights);
        assert_eq!(aurelia.ocean_deep_color, [0.02, 0.10, 0.28]);

        let vespera = &systems[1].planets[0];
        assert!(vespera.has_biolum);
        assert!(vespera.has_ocean);
        assert!(!vespera.has_lava);

        let pyros = &helios.planets[0];
        assert!(pyros.has_lava);
        assert!(!pyros.has_ocean);

        let aureon = &systems[2].planets[1];
        assert_eq!(aureon.atmo_density, DEFAULT_ATMO_DENSITY);
        assert!(!aureon.has_rings);
        assert_eq!(aureon.ring_inner, 0.0);
    }

    #[test]
    fn minimal_catalog_applies_defaults_and_only_requires_overrides() {
        let source = catalog_with_planets(&format!(
            "{}{}",
            core_planet("minimal-desert", "desert", 1),
            "  cloud_coverage = 0.3\n  cloud_color = [0.9, 0.9, 0.9]\n"
        ));
        let systems = parse_catalog(&source).expect("minimal desert catalog should validate");
        let planet = &systems[0].planets[0];
        assert!(planet.has_atmosphere);
        assert!(planet.has_clouds);
        assert!(!planet.has_ocean);
        assert!(!planet.has_lava);
        assert!(!planet.has_biolum);
        assert!(!planet.has_city_lights);
        assert!(!planet.has_rings);
        assert_eq!(planet.ring_inner, 0.0);
        assert_eq!(planet.ring_outer, 0.0);
        assert_eq!(planet.ring_color, [0.0; 3]);
        assert_eq!(planet.atmo_density, DEFAULT_ATMO_DENSITY);
        assert_eq!(planet.atmo_height_ratio, DEFAULT_ATMO_HEIGHT_RATIO);
        assert_eq!(planet.sea_level, DEFAULT_SEA_LEVEL);
        assert_eq!(planet.max_terrain_relief, DEFAULT_MAX_TERRAIN_RELIEF);
        assert_eq!(planet.cloud_color, [0.9, 0.9, 0.9]);
        assert_eq!(planet.parent_index, None);

        let gas_source = catalog_with_planets(&core_planet("minimal-gas", "gas_giant", 2));
        let gas_systems = parse_catalog(&gas_source).expect("gas giant defaults should validate");
        let gas = &gas_systems[0].planets[0];
        assert!(!gas.has_clouds);
        assert_eq!(gas.max_terrain_relief, GAS_GIANT_MAX_TERRAIN_RELIEF);
        assert_eq!(gas.sea_level, DEFAULT_SEA_LEVEL);
        assert_eq!(gas.cloud_color, [1.0; 3]);

        let override_source = catalog_with_planets(&format!(
            "{}{}",
            core_planet("minimal-terran", "terran", 3),
            "  has_ocean = false\n  cloud_coverage = 0.3\n  cloud_color = [0.9, 0.9, 0.9]\n"
        ));
        let terran_systems = parse_catalog(&override_source).expect("override should validate");
        let terran = &terran_systems[0].planets[0];
        assert!(!terran.has_ocean);
        assert_eq!(terran.sea_level, DEFAULT_SEA_LEVEL);
    }

    #[test]
    fn malformed_text_and_unknown_fields_are_parse_errors() {
        assert!(matches!(
            parse_catalog("[[systems]\nid = \"broken\""),
            Err(CatalogError::Parse { .. })
        ));

        let source = catalog_with_planets(&format!(
            "{}  ring_innner = 2.0\n",
            desert_planet("typo-planet", 10)
        ));
        let err = parse_catalog(&source).unwrap_err();
        assert!(matches!(err, CatalogError::Parse { .. }), "{err:?}");
        assert!(err.to_string().contains("ring_innner"));
    }

    #[test]
    fn empty_catalog_and_duplicate_ids_are_rejected() {
        assert_eq!(
            parse_catalog("systems = []\n").unwrap_err(),
            CatalogError::EmptyCatalog
        );

        let duplicate_system = r#"
[[systems]]
id = "same"
name = "One"
sector = "Sector"
spectral_class = "G2V"
galaxy_pos_ly = [0.0, 0.0, 0.0]
star_color = [1.0, 1.0, 1.0]
star_radius_au = 0.01
luminosity = 1.0
planets = []

[[systems]]
id = "same"
name = "Two"
sector = "Sector"
spectral_class = "G2V"
galaxy_pos_ly = [1.0, 0.0, 0.0]
star_color = [1.0, 1.0, 1.0]
star_radius_au = 0.01
luminosity = 1.0
planets = []
"#;
        assert_eq!(
            parse_catalog(duplicate_system).unwrap_err(),
            CatalogError::DuplicateSystemId { id: "same".into() }
        );

        let source = catalog_with_planets(&format!(
            "{}{}",
            desert_planet("dup", 11),
            desert_planet("dup", 12)
        ));
        assert_eq!(
            parse_catalog(&source).unwrap_err(),
            CatalogError::DuplicatePlanetId {
                system: "test-system".into(),
                planet: "dup".into()
            }
        );

        let source = catalog_with_planets(&format!(
            "{}{}",
            desert_planet("Bad Slug", 13),
            desert_planet("ok", 14)
        ));
        assert!(matches!(
            parse_catalog(&source).unwrap_err(),
            CatalogError::InvalidSlug { .. }
        ));
    }

    #[test]
    fn duplicate_seeds_are_rejected_across_the_catalog() {
        let second_system = r#"
[[systems]]
id = "second-system"
name = "Second System"
sector = "Test Sector"
spectral_class = "G2V"
galaxy_pos_ly = [5.0, 0.0, 0.0]
star_color = [1.0, 1.0, 1.0]
star_radius_au = 0.01
luminosity = 1.0
  [[systems.planets]]
  id = "other"
  name = "Other"
  subtitle = "Test Body"
  archetype = "desert"
  seed = 42
  radius_km = 6000.0
  orbit = { semi_major_axis_au = 1.0, mean_motion_rad_per_s = 0.01, mean_anomaly_epoch_rad = 0.0, inclination_rad = 0.0 }
  axial_tilt = 0.2
  rotation_speed = 0.01
  atmo_color = [0.2, 0.4, 1.0]
  atmo_sunset_color = [1.0, 0.4, 0.2]
  accent_color = [0.2, 0.8, 0.6]
  cloud_coverage = 0.3
  cloud_color = [0.9, 0.9, 0.9]
"#;
        let source = format!(
            "{}{}",
            catalog_with_planets(&desert_planet("first", 42)),
            second_system
        );
        let err = parse_catalog(&source).unwrap_err();
        assert_eq!(
            err,
            CatalogError::DuplicateSeed {
                seed: 42,
                first: "test-system/first".into(),
                second: "second-system/other".into()
            }
        );
    }

    #[test]
    fn parent_references_detect_unknown_cycles_and_ordering() {
        let unknown = catalog_with_planets(&format!(
            "{}  parent = \"ghost\"\n",
            desert_planet("orphan", 20)
        ));
        assert_eq!(
            parse_catalog(&unknown).unwrap_err(),
            CatalogError::UnknownParent {
                system: "test-system".into(),
                planet: "orphan".into(),
                parent: "ghost".into()
            }
        );

        let cycle = catalog_with_planets(&format!(
            "{}{}",
            desert_planet("a", 21).replace("  accent_color", "  parent = \"b\"\n  accent_color"),
            desert_planet("b", 22).replace("  accent_color", "  parent = \"a\"\n  accent_color")
        ));
        match parse_catalog(&cycle).unwrap_err() {
            CatalogError::ParentCycle { system, chain } => {
                assert_eq!(system, "test-system");
                assert_eq!(chain, vec!["a".to_string(), "b".to_string()]);
            }
            other => panic!("expected ParentCycle, got {other:?}"),
        }

        let order = catalog_with_planets(&format!(
            "{}{}",
            desert_planet("child", 23)
                .replace("  accent_color", "  parent = \"parent\"\n  accent_color"),
            desert_planet("parent", 24)
        ));
        assert_eq!(
            parse_catalog(&order).unwrap_err(),
            CatalogError::ParentOrder {
                system: "test-system".into(),
                planet: "child".into(),
                parent: "parent".into(),
                planet_index: 0,
                parent_index: 1
            }
        );
    }

    #[test]
    fn ring_bounds_and_radii_are_validated() {
        let bad_ring_order = catalog_with_planets(&format!(
            "{}{}",
            desert_planet("ringed", 30),
            "  has_rings = true\n  ring_inner = 2.5\n  ring_outer = 2.5\n  ring_color = [0.8, 0.8, 0.9]\n"
        ));
        let err = parse_catalog(&bad_ring_order).unwrap_err();
        assert!(
            matches!(
                err,
                CatalogError::InvalidPlanet {
                    field: "ring_bounds",
                    ..
                }
            ),
            "{err:?}"
        );

        let ring_inside_planet = catalog_with_planets(&format!(
            "{}{}",
            desert_planet("ringed", 31),
            "  has_rings = true\n  ring_inner = 0.9\n  ring_outer = 1.5\n  ring_color = [0.8, 0.8, 0.9]\n"
        ));
        assert!(matches!(
            parse_catalog(&ring_inside_planet).unwrap_err(),
            CatalogError::InvalidPlanet {
                field: "ring_bounds",
                ..
            }
        ));

        let missing_ring_color = catalog_with_planets(&format!(
            "{}{}",
            desert_planet("ringed", 32),
            "  has_rings = true\n  ring_inner = 1.2\n  ring_outer = 2.0\n"
        ));
        assert!(matches!(
            parse_catalog(&missing_ring_color).unwrap_err(),
            CatalogError::MissingColor {
                field: "ring_color",
                ..
            }
        ));

        let zero_radius = catalog_with_planets(&desert_planet("tiny", 33))
            .replace("radius_km = 6000.0", "radius_km = 0.0");
        assert!(matches!(
            parse_catalog(&zero_radius).unwrap_err(),
            CatalogError::InvalidPlanet {
                field: "radius_km",
                ..
            }
        ));

        let zero_orbit = catalog_with_planets(&desert_planet("falling", 34))
            .replace("semi_major_axis_au = 1.0", "semi_major_axis_au = 0.0");
        assert!(matches!(
            parse_catalog(&zero_orbit).unwrap_err(),
            CatalogError::InvalidOrbit { .. }
        ));

        let inside_star = catalog_with_planets(&desert_planet("scorched", 35))
            .replace("semi_major_axis_au = 1.0", "semi_major_axis_au = 0.005");
        assert!(matches!(
            parse_catalog(&inside_star).unwrap_err(),
            CatalogError::InvalidOrbit { .. }
        ));
    }

    #[test]
    fn required_colors_and_feature_consistency_are_validated() {
        let missing_accent = catalog_with_planets(&desert_planet("plain", 40))
            .replace("  accent_color = [0.2, 0.8, 0.6]\n", "");
        assert!(matches!(
            parse_catalog(&missing_accent).unwrap_err(),
            CatalogError::MissingColor {
                field: "accent_color",
                ..
            }
        ));

        let missing_atmo_color = catalog_with_planets(&desert_planet("airless", 46))
            .replace("  atmo_color = [0.2, 0.4, 1.0]\n", "");
        assert!(matches!(
            parse_catalog(&missing_atmo_color).unwrap_err(),
            CatalogError::MissingColor {
                field: "atmo_color",
                ..
            }
        ));

        let missing_cloud_color = catalog_with_planets(&desert_planet("cloudy", 47))
            .replace("  cloud_color = [0.9, 0.9, 0.9]\n", "");
        assert!(matches!(
            parse_catalog(&missing_cloud_color).unwrap_err(),
            CatalogError::MissingColor {
                field: "cloud_color",
                ..
            }
        ));

        let out_of_range = catalog_with_planets(&desert_planet("neon", 41)).replace(
            "accent_color = [0.2, 0.8, 0.6]",
            "accent_color = [1.2, 0.8, 0.6]",
        );
        assert!(matches!(
            parse_catalog(&out_of_range).unwrap_err(),
            CatalogError::InvalidColor {
                field: "accent_color",
                ..
            }
        ));

        let atmosphereless = |planet: String| {
            planet
                .replace("  atmo_color = [0.2, 0.4, 1.0]\n", "")
                .replace("  atmo_sunset_color = [1.0, 0.4, 0.2]\n", "")
        };
        let ocean_without_atmosphere = catalog_with_planets(&format!(
            "{}{}",
            atmosphereless(core_planet("drowned", "desert", 42)),
            "  has_atmosphere = false\n  has_clouds = false\n  has_ocean = true\n  sea_level = 0.1\n  ocean_deep_color = [0.0, 0.1, 0.3]\n  ocean_shallow_color = [0.1, 0.5, 0.6]\n"
        ));
        assert!(matches!(
            parse_catalog(&ocean_without_atmosphere).unwrap_err(),
            CatalogError::InvalidPlanet {
                field: "has_ocean",
                ..
            }
        ));

        let missing_ocean_color = catalog_with_planets(&format!(
            "{}{}",
            desert_planet("ocean", 43),
            "  has_ocean = true\n  sea_level = 0.05\n  ocean_shallow_color = [0.1, 0.5, 0.6]\n"
        ));
        assert!(matches!(
            parse_catalog(&missing_ocean_color).unwrap_err(),
            CatalogError::MissingColor {
                field: "ocean_deep_color",
                ..
            }
        ));

        let dry_positive_sea = catalog_with_planets(&desert_planet("flooded", 44)).replace(
            "cloud_coverage = 0.3",
            "cloud_coverage = 0.3\n  sea_level = 0.1",
        );
        assert!(matches!(
            parse_catalog(&dry_positive_sea).unwrap_err(),
            CatalogError::InvalidPlanet {
                field: "sea_level",
                ..
            }
        ));

        let clouds_without_atmosphere = catalog_with_planets(&format!(
            "{}{}",
            atmosphereless(desert_planet("hazy", 45)),
            "  has_atmosphere = false\n  has_clouds = true\n"
        ));
        assert!(matches!(
            parse_catalog(&clouds_without_atmosphere).unwrap_err(),
            CatalogError::InvalidPlanet {
                field: "has_clouds",
                ..
            }
        ));
    }

    #[test]
    fn moon_parent_radius_bounds_reuse_orbital_validation() {
        let make_moon = |parent_radii: f64, seed: u64| {
            catalog_with_planets(&format!(
                "{}{}{}",
                core_planet("parent", "gas_giant", seed),
                desert_planet("moon", seed + 1).replace(
                    "orbit = { semi_major_axis_au = 1.0, mean_motion_rad_per_s = 0.01, mean_anomaly_epoch_rad = 0.0, inclination_rad = 0.0 }",
                    &format!(
                        "parent = \"parent\"\n  orbit = {{ semi_major_axis_parent_radii = {parent_radii}, mean_motion_rad_per_s = 0.01, mean_anomaly_epoch_rad = 0.0, inclination_rad = 0.0 }}"
                    )
                ),
                ""
            ))
        };

        let inside_parent = make_moon(0.5, 50);
        assert!(matches!(
            parse_catalog(&inside_parent).unwrap_err(),
            CatalogError::InvalidMoonOrbit { .. }
        ));

        let too_far = make_moon(MAX_MOON_ORBIT_PARENT_RADII + 1.0, 52);
        assert!(matches!(
            parse_catalog(&too_far).unwrap_err(),
            CatalogError::InvalidMoonOrbit { .. }
        ));

        let ringed_parent = core_planet("parent", "gas_giant", 56).replace(
            "  accent_color",
            "  has_rings = true\n  ring_inner = 1.2\n  ring_outer = 2.5\n  ring_color = [0.8, 0.8, 0.9]\n  accent_color",
        );
        let inside_parent_rings = catalog_with_planets(&format!(
            "{}{}",
            ringed_parent,
            desert_planet("moon", 57).replace(
                "orbit = { semi_major_axis_au = 1.0, mean_motion_rad_per_s = 0.01, mean_anomaly_epoch_rad = 0.0, inclination_rad = 0.0 }",
                "parent = \"parent\"\n  orbit = { semi_major_axis_parent_radii = 2.0, mean_motion_rad_per_s = 0.01, mean_anomaly_epoch_rad = 0.0, inclination_rad = 0.0 }"
            )
        ));
        assert!(matches!(
            parse_catalog(&inside_parent_rings).unwrap_err(),
            CatalogError::InvalidMoonOrbit { .. }
        ));

        let parent_radii_without_parent = catalog_with_planets(&format!(
            "{}{}",
            desert_planet("lonely", 54).replace(
                "semi_major_axis_au = 1.0",
                "semi_major_axis_parent_radii = 20.0"
            ),
            ""
        ));
        assert!(matches!(
            parse_catalog(&parent_radii_without_parent).unwrap_err(),
            CatalogError::InvalidOrbit { .. }
        ));
    }

    #[test]
    fn invalid_system_fields_are_reported() {
        let bad_position = catalog_with_planets(&desert_planet("ok", 60)).replace(
            "galaxy_pos_ly = [0.0, 0.0, 0.0]",
            "galaxy_pos_ly = [0.0, inf, 0.0]",
        );
        assert!(matches!(
            parse_catalog(&bad_position).unwrap_err(),
            CatalogError::InvalidSystem {
                field: "galaxy_pos_ly",
                ..
            }
        ));

        let bad_luminosity = catalog_with_planets(&desert_planet("ok", 60))
            .replace("luminosity = 1.0", "luminosity = 0.0");
        assert!(matches!(
            parse_catalog(&bad_luminosity).unwrap_err(),
            CatalogError::InvalidSystem {
                field: "luminosity",
                ..
            }
        ));

        let bad_star_color = catalog_with_planets(&desert_planet("ok", 61)).replace(
            "star_color = [1.0, 1.0, 1.0]",
            "star_color = [1.0, 2.0, 1.0]",
        );
        assert!(matches!(
            parse_catalog(&bad_star_color).unwrap_err(),
            CatalogError::InvalidSystem {
                field: "star_color",
                ..
            }
        ));
    }
}
