use glam::DVec3;
use serde::Serialize;

use crate::bridge::{PlanetSummary, SystemSummary, planet_actions};
use crate::math::{Rng, spectral_color};
use crate::scale::{KM_PER_AU, planet_physical_radius_au};

/// Maximum plausible parent-relative orbit radius for a catalog moon, in parent radii.
pub const MAX_MOON_ORBIT_PARENT_RADII: f64 = 100.0;

/// Convert a distance expressed in parent-body radii to astronomical units.
#[inline]
pub const fn parent_radii_to_au(parent_radius_km: f64, parent_radii: f64) -> f64 {
    parent_radius_km * parent_radii / KM_PER_AU
}

/// Explicit Keplerian orbital elements for a body around its primary.
///
/// Coordinates use the system reference plane `XZ` with `+Y` north. The semi-major axis is in AU
/// (heliocentric for planets, parent-relative for moons); angles are in radians and mean motion is
/// in radians per simulation second.
#[derive(Clone, Copy, Debug)]
pub struct OrbitalElements {
    /// Semi-major axis in AU (heliocentric for planets, parent-relative for moons).
    pub semi_major_axis_au: f64,
    /// Eccentricity (`0.0` is circular).
    pub eccentricity: f64,
    /// Inclination above the `XZ` reference plane in radians. Positive tilt raises the prograde
    /// half-orbit toward `+Y`.
    pub inclination_rad: f64,
    /// Longitude of ascending node in radians, measured in the `XZ` plane from `+X` toward `+Z`.
    pub longitude_of_ascending_node_rad: f64,
    /// Argument of periapsis in radians, measured in the orbit plane from the ascending node
    /// toward prograde motion.
    pub argument_of_periapsis_rad: f64,
    /// Mean anomaly at simulation time `t = 0`, in radians.
    pub mean_anomaly_epoch_rad: f64,
    /// Mean motion in radians per simulation second (positive = prograde).
    pub mean_motion_rad_per_s: f64,
}

impl OrbitalElements {
    /// Construct a circular orbit with zero node/periapsis rotation.
    pub const fn circular(
        semi_major_axis_au: f64,
        mean_motion_rad_per_s: f64,
        mean_anomaly_epoch_rad: f64,
        inclination_rad: f64,
    ) -> Self {
        Self {
            semi_major_axis_au,
            eccentricity: 0.0,
            inclination_rad,
            longitude_of_ascending_node_rad: 0.0,
            argument_of_periapsis_rad: 0.0,
            mean_anomaly_epoch_rad,
            mean_motion_rad_per_s,
        }
    }

    /// Validate that all elements are finite and physically sensible.
    pub fn validate(&self) -> Result<(), String> {
        if !self.semi_major_axis_au.is_finite() || self.semi_major_axis_au <= 0.0 {
            return Err(format!(
                "semi-major axis must be finite and positive, got {}",
                self.semi_major_axis_au
            ));
        }
        if !self.eccentricity.is_finite() || !(0.0..1.0).contains(&self.eccentricity) {
            return Err(format!(
                "eccentricity must be finite and in [0, 1), got {}",
                self.eccentricity
            ));
        }
        for (label, value) in [
            ("inclination", self.inclination_rad),
            (
                "longitude of ascending node",
                self.longitude_of_ascending_node_rad,
            ),
            ("argument of periapsis", self.argument_of_periapsis_rad),
            ("mean anomaly epoch", self.mean_anomaly_epoch_rad),
            ("mean motion", self.mean_motion_rad_per_s),
        ] {
            if !value.is_finite() {
                return Err(format!("{label} must be finite, got {value}"));
            }
        }
        if self.mean_motion_rad_per_s <= 0.0 {
            return Err(format!(
                "mean motion must be positive, got {}",
                self.mean_motion_rad_per_s
            ));
        }
        Ok(())
    }

    /// Unit ascending-node vector and the in-plane prograde vector perpendicular to it, tilt
    /// applied toward `+Y` according to `inclination_rad`.
    pub fn plane_basis(&self) -> (DVec3, DVec3) {
        let (sin_node, cos_node) = self.longitude_of_ascending_node_rad.sin_cos();
        let node = DVec3::new(cos_node, 0.0, sin_node);
        let in_plane = DVec3::new(-sin_node, 0.0, cos_node);
        let (sin_inc, cos_inc) = self.inclination_rad.sin_cos();
        let tilted_prograde = in_plane * cos_inc + DVec3::Y * sin_inc;
        (node, tilted_prograde)
    }

    /// Local position in AU at a given mean anomaly, shared by positions and sampled paths.
    fn position_at_mean_anomaly_au(&self, mean_anomaly_rad: f64) -> DVec3 {
        let e = if self.eccentricity == 0.0 {
            return {
                let (node, tilted) = self.plane_basis();
                let angle = self.argument_of_periapsis_rad + mean_anomaly_rad;
                (node * angle.cos() + tilted * angle.sin()) * self.semi_major_axis_au
            };
        } else {
            self.eccentricity.clamp(0.0, 1.0 - f64::EPSILON)
        };

        // Solve Kepler's equation M = E - e sin(E) for eccentric anomaly E.
        let two_pi = std::f64::consts::TAU;
        let mut m = mean_anomaly_rad.rem_euclid(two_pi);
        if m > std::f64::consts::PI {
            m -= two_pi;
        }
        let mut eccentric_anomaly = m + e * m.sin();
        for _ in 0..8 {
            let f = eccentric_anomaly - e * eccentric_anomaly.sin() - m;
            let f_prime = 1.0 - e * eccentric_anomaly.cos();
            eccentric_anomaly -= f / f_prime;
        }
        let radius_factor = 1.0 - e * eccentric_anomaly.cos();
        let true_anomaly =
            ((1.0 - e * e).sqrt() * eccentric_anomaly.sin()).atan2(eccentric_anomaly.cos() - e);
        let (node, tilted) = self.plane_basis();
        let angle = self.argument_of_periapsis_rad + true_anomaly;
        (node * angle.cos() + tilted * angle.sin()) * (self.semi_major_axis_au * radius_factor)
    }

    /// Local orbital position relative to the primary in AU at simulation time `sim_time`.
    pub fn position_au(&self, sim_time: f64) -> DVec3 {
        self.position_at_mean_anomaly_au(
            self.mean_anomaly_epoch_rad + sim_time * self.mean_motion_rad_per_s,
        )
    }

    /// Sample one closed orbit relative to the primary in AU using the same evaluator as
    /// [`Self::position_au`]. The returned points are ordered by mean anomaly `0..2π`.
    pub fn sample_path_au(&self, samples: usize) -> Vec<DVec3> {
        let count = samples.max(3);
        (0..count)
            .map(|i| {
                let mean_anomaly = (i as f64 / count as f64) * std::f64::consts::TAU;
                self.position_at_mean_anomaly_au(mean_anomaly)
            })
            .collect()
    }
}

/// Visual & geological archetype for a planet or moon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum PlanetArchetype {
    Terran,
    Volcanic,
    Glacial,
    Desert,
    Bioluminescent,
    GasGiant,
    RockyMoon,
}

impl PlanetArchetype {
    pub fn label(self) -> &'static str {
        match self {
            Self::Terran => "Terran Archipelago",
            Self::Volcanic => "Volcanic Caldera",
            Self::Glacial => "Cryo-Glacial World",
            Self::Desert => "Arid Rift & Mesa",
            Self::Bioluminescent => "Bioluminescent Ocean",
            Self::GasGiant => "Banded Gas Giant",
            Self::RockyMoon => "Cratered Moon",
        }
    }

    pub fn code(self) -> u32 {
        match self {
            Self::Terran => 0,
            Self::Volcanic => 1,
            Self::Glacial => 2,
            Self::Desert => 3,
            Self::Bioluminescent => 4,
            Self::GasGiant => 5,
            Self::RockyMoon => 6,
        }
    }
}

/// Complete physical and rendering definition of a planetary body.
#[derive(Clone, Debug)]
pub struct PlanetDef {
    pub id: usize,
    pub name: String,
    pub subtitle: String,
    pub archetype: PlanetArchetype,
    pub seed: u64,
    pub radius_km: f64,
    /// Explicit Keplerian orbit elements. Semi-major axis is in AU (heliocentric for planets,
    /// parent-relative for moons).
    pub orbit: OrbitalElements,
    pub axial_tilt: f64,
    pub rotation_speed: f64,
    pub parent_index: Option<usize>,

    pub has_rings: bool,
    pub ring_inner: f32,
    pub ring_outer: f32,
    pub ring_color: [f32; 3],

    pub has_atmosphere: bool,
    pub atmo_color: [f32; 3],
    pub atmo_sunset_color: [f32; 3],
    pub atmo_density: f32,
    pub atmo_height_ratio: f32,

    pub has_clouds: bool,
    pub cloud_coverage: f32,
    pub cloud_color: [f32; 3],

    pub has_ocean: bool,
    pub sea_level: f64,
    pub ocean_deep_color: [f32; 3],
    pub ocean_shallow_color: [f32; 3],

    pub has_city_lights: bool,
    pub has_lava: bool,
    pub has_biolum: bool,
    /// Maximum vertical terrain relief as a fraction of planet radius.
    pub max_terrain_relief: f64,
    /// Representative color for distant dots/UI badges.
    pub accent_color: [f32; 3],
}

impl PlanetDef {
    pub fn rotation_angle(&self, sim_time: f64) -> f64 {
        sim_time * self.rotation_speed + (self.seed % 360) as f64 * 0.01745
    }
}

/// Validate a moon's parent-relative orbit against its parent's radius, rings, and sensible bounds.
pub fn validate_moon_orbit(moon: &PlanetDef, parent: &PlanetDef) -> Result<(), String> {
    moon.orbit.validate()?;
    if !parent.radius_km.is_finite() || parent.radius_km <= 0.0 {
        return Err(format!(
            "parent {} has invalid radius_km {}",
            parent.name, parent.radius_km
        ));
    }
    let parent_radius_au = planet_physical_radius_au(parent.radius_km);
    let orbit_parent_radii = moon.orbit.semi_major_axis_au / parent_radius_au;
    let min_radii = if parent.has_rings {
        (parent.ring_outer as f64).max(1.0)
    } else {
        1.0
    };
    if orbit_parent_radii <= min_radii {
        return Err(format!(
            "moon {} orbits at {:.2} parent radii, inside parent radius/rings ({:.2})",
            moon.name, orbit_parent_radii, min_radii
        ));
    }
    if orbit_parent_radii > MAX_MOON_ORBIT_PARENT_RADII {
        return Err(format!(
            "moon {} orbits at {:.2} parent radii, beyond the plausible {} radius limit",
            moon.name, orbit_parent_radii, MAX_MOON_ORBIT_PARENT_RADII
        ));
    }
    Ok(())
}

/// Complete star system with host star and orbiting planets/moons.
#[derive(Clone, Debug)]
pub struct StarSystem {
    pub index: usize,
    pub name: String,
    pub sector: String,
    pub spectral_class: String,
    /// Position in galaxy coordinates (light-years).
    pub galaxy_pos_ly: DVec3,
    pub star_color: [f32; 3],
    pub star_radius_au: f64,
    pub luminosity: f32,
    pub planets: Vec<PlanetDef>,
}

impl StarSystem {
    /// Validate every body's orbital elements, parent ordering, and moon distance bounds.
    pub fn validate_orbits(&self) -> Result<(), String> {
        for (idx, body) in self.planets.iter().enumerate() {
            body.orbit
                .validate()
                .map_err(|err| format!("{}: {err}", body.name))?;
            if let Some(parent_idx) = body.parent_index {
                if parent_idx >= self.planets.len() || parent_idx == idx {
                    return Err(format!(
                        "{} has invalid parent index {parent_idx}",
                        body.name
                    ));
                }
                if parent_idx >= idx {
                    return Err(format!(
                        "{} parent {parent_idx} must precede child index {idx}",
                        body.name
                    ));
                }
                validate_moon_orbit(body, &self.planets[parent_idx])?;
            }
        }
        Ok(())
    }

    /// Compute every body's position in AU at `sim_time`, resolving parent chains iteratively once
    /// per body. Parents inherit their own parent offset, so moons are parent-relative.
    pub fn body_positions_au(&self, sim_time: f64) -> Vec<DVec3> {
        let count = self.planets.len();
        let local_positions: Vec<DVec3> = self
            .planets
            .iter()
            .map(|body| body.orbit.position_au(sim_time))
            .collect();
        let mut resolved: Vec<Option<DVec3>> = vec![None; count];

        for start in 0..count {
            if resolved[start].is_some() {
                continue;
            }
            let mut chain = Vec::new();
            let mut current = Some(start);
            let mut cycle_detected = false;
            while let Some(index) = current {
                if index >= count || resolved[index].is_some() {
                    break;
                }
                if chain.contains(&index) {
                    cycle_detected = true;
                    break;
                }
                chain.push(index);
                current = self.planets[index].parent_index;
            }

            let mut base = if cycle_detected {
                DVec3::ZERO
            } else {
                current
                    .filter(|&index| index < count)
                    .and_then(|index| resolved[index])
                    .unwrap_or(DVec3::ZERO)
            };
            for index in chain.into_iter().rev() {
                base += local_positions[index];
                resolved[index] = Some(base);
            }
        }

        resolved
            .into_iter()
            .map(|position| position.unwrap_or(DVec3::ZERO))
            .collect()
    }

    /// Heliocentric position in AU of a single body at `sim_time`.
    pub fn body_position_au(&self, body_index: usize, sim_time: f64) -> DVec3 {
        self.body_positions_au(sim_time)
            .get(body_index)
            .copied()
            .unwrap_or(DVec3::ZERO)
    }

    /// Sample a body's orbit path relative to its parent (or the host star) in AU using the same
    /// evaluator as [`Self::body_position_au`]. Translate by the parent's current position when
    /// rendering a moon's orbit.
    pub fn sample_orbit_path_au(&self, body_index: usize, samples: usize) -> Vec<DVec3> {
        self.planets
            .get(body_index)
            .map(|body| body.orbit.sample_path_au(samples))
            .unwrap_or_default()
    }
}

/// Compact GPU-ready star point inside the spiral galaxy.
#[derive(Clone, Copy, Debug)]
pub struct GalaxyStar {
    pub pos_ly: [f32; 3],
    pub color: [f32; 3],
    pub size: f32,
    pub brightness: f32,
}

/// Soft volumetric nebula / dust billboard in the spiral galaxy.
#[derive(Clone, Copy, Debug)]
pub struct GalaxyNebula {
    pub pos_ly: [f32; 3],
    pub color: [f32; 3],
    pub radius_ly: f32,
    pub opacity: f32,
    pub seed: f32,
}

pub fn rgb_to_hex(c: [f32; 3]) -> String {
    let r = (c[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The complete procedural galaxy + hero star systems.
pub struct GalaxyUniverse {
    pub stars: Vec<GalaxyStar>,
    pub nebulae: Vec<GalaxyNebula>,
    pub systems: Vec<StarSystem>,
    pub background_stars: Vec<GalaxyStar>,
}

impl GalaxyUniverse {
    pub fn generate(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let systems = build_hero_systems();
        for system in &systems {
            if let Err(err) = system.validate_orbits() {
                panic!("invalid orbital model in {}: {err}", system.name);
            }
        }
        let stars = generate_spiral_galaxy_stars(&mut rng, &systems);
        let nebulae = generate_galaxy_nebulae(&mut rng);
        let background_stars = generate_sky_dome_stars(&mut rng);

        Self {
            stars,
            nebulae,
            systems,
            background_stars,
        }
    }

    pub fn summaries(&self) -> Vec<SystemSummary> {
        self.systems
            .iter()
            .map(|sys| SystemSummary {
                index: sys.index,
                name: sys.name.clone(),
                sector: sys.sector.clone(),
                spectral_class: sys.spectral_class.clone(),
                star_color_hex: rgb_to_hex(sys.star_color),
                planets: sys
                    .planets
                    .iter()
                    .enumerate()
                    .map(|(i, p)| PlanetSummary {
                        index: i,
                        name: p.name.clone(),
                        subtitle: p.subtitle.clone(),
                        archetype: p.archetype,
                        archetype_label: p.archetype.label().to_string(),
                        radius_km: p.radius_km,
                        orbit_au: p.orbit.semi_major_axis_au,
                        has_rings: p.has_rings,
                        is_moon: p.parent_index.is_some(),
                        accent_hex: rgb_to_hex(p.accent_color),
                        actions: planet_actions(&p.name, p.archetype),
                    })
                    .collect(),
            })
            .collect()
    }
}

fn generate_spiral_galaxy_stars(rng: &mut Rng, systems: &[StarSystem]) -> Vec<GalaxyStar> {
    const TOTAL_STARS: usize = 110_000;
    let mut stars = Vec::with_capacity(TOTAL_STARS + systems.len());

    // Add hero systems as luminous landmark stars first
    for sys in systems {
        stars.push(GalaxyStar {
            pos_ly: [
                sys.galaxy_pos_ly.x as f32,
                sys.galaxy_pos_ly.y as f32,
                sys.galaxy_pos_ly.z as f32,
            ],
            color: sys.star_color,
            size: 5.5,
            brightness: 2.4,
        });
    }

    let galaxy_radius = 52_000.0_f64;
    let num_arms = 4_usize;
    let arm_twist = 4.65_f64;

    for i in 0..TOTAL_STARS {
        let u = rng.next_f64();

        let (pos, temp_norm, size, brightness) = if u < 0.20 {
            // Central galactic bulge & bar
            let r = rng.next_f64().powf(1.85) * 11_500.0;
            let theta = rng.range_f64(0.0, std::f64::consts::TAU);
            // Elongated bar along angle ~0.4 rad
            let bar_x = r * theta.cos() * 1.45;
            let bar_z = r * theta.sin() * 0.68;
            let rot = 0.42_f64;
            let x = bar_x * rot.cos() - bar_z * rot.sin();
            let z = bar_x * rot.sin() + bar_z * rot.cos();
            let thickness = (1.0 - (r / 12_000.0).min(1.0)) * 2_400.0 + 350.0;
            let y = rng.next_gaussian() * thickness * 0.48;

            let temp = (0.48 + rng.next_f64() * 0.44) as f32; // warm gold/amber core
            let bright = (0.55 + (1.0 - r / 12_000.0) * 1.35) as f32;
            let sz = rng.range_f32(1.0, 2.8);
            ([x as f32, y as f32, z as f32], temp, sz, bright)
        } else if u < 0.90 {
            // 4 logarithmic spiral arms with primary + secondary arm weights
            let arm = i % num_arms;
            let arm_offset = (arm as f64) * std::f64::consts::TAU / (num_arms as f64);
            let r_norm = rng.next_f64().powf(0.72);
            let r = 3_500.0 + r_norm * (galaxy_radius - 3_500.0);

            let spiral_angle = arm_offset + (r / galaxy_radius).powf(0.62) * arm_twist;
            // Tighter scatter near ridge, wider further out
            let arm_width = 0.24 + 0.34 * r_norm;
            let angle_jitter = rng.next_gaussian() * arm_width;
            let radial_jitter = rng.next_gaussian() * (1_100.0 + 2_200.0 * r_norm);

            let final_r = (r + radial_jitter).max(1_500.0);
            let angle = spiral_angle + angle_jitter;

            let disk_thickness = 280.0 + 750.0 * (-final_r / 20_000.0).exp();
            let y = rng.next_gaussian() * disk_thickness;
            let x = final_r * angle.cos();
            let z = final_r * angle.sin();

            // Young blue-white O/B stars concentrate tightly on the leading spiral ridge
            let ridge_closeness = (-angle_jitter.abs() * 3.5).exp();
            let temp = if rng.next_f64() < 0.38 * ridge_closeness {
                rng.range_f32(0.02, 0.26)
            } else {
                rng.range_f32(0.22, 0.88)
            };

            let is_giant = rng.next_f64() < 0.025;
            let sz = if is_giant {
                rng.range_f32(2.6, 4.4)
            } else {
                rng.range_f32(0.85, 2.2)
            };
            let bright = if is_giant {
                rng.range_f32(1.1, 1.9)
            } else {
                rng.range_f32(0.28, 0.95) * (0.65 + 0.55 * ridge_closeness as f32)
            };
            ([x as f32, y as f32, z as f32], temp, sz, bright)
        } else {
            // Outer halo & globular clusters
            let r = 6_000.0 + rng.next_f64().powf(0.9) * 58_000.0;
            let theta = rng.range_f64(0.0, std::f64::consts::TAU);
            let phi = (rng.range_f64(-1.0, 1.0)).acos();
            let flatten = 0.28;
            let x = r * phi.sin() * theta.cos();
            let z = r * phi.sin() * theta.sin();
            let y = r * phi.cos() * flatten;
            let temp = rng.range_f32(0.35, 0.95);
            let sz = rng.range_f32(0.7, 1.8);
            let bright = rng.range_f32(0.16, 0.52);
            ([x as f32, y as f32, z as f32], temp, sz, bright)
        };

        let mut color = spectral_color(temp_norm);
        // Subtle H-II pinkish tint for a small fraction of young spiral stars
        if temp_norm < 0.14 && rng.next_f64() < 0.12 {
            color = [1.0, 0.52, 0.78];
        }

        stars.push(GalaxyStar {
            pos_ly: pos,
            color,
            size,
            brightness,
        });
    }

    stars
}

fn generate_galaxy_nebulae(rng: &mut Rng) -> Vec<GalaxyNebula> {
    let mut nebulae = Vec::with_capacity(820);
    let galaxy_radius = 50_000.0_f64;
    let arm_twist = 4.65_f64;

    // Warm luminous core clouds
    for i in 0..140 {
        let r = rng.next_f64().powf(1.4) * 11_000.0;
        let theta = rng.range_f64(0.0, std::f64::consts::TAU);
        let x = r * theta.cos() * 1.3;
        let z = r * theta.sin() * 0.78;
        let rot = 0.42_f64;
        let rx = x * rot.cos() - z * rot.sin();
        let rz = x * rot.sin() + z * rot.cos();
        let y = rng.next_gaussian() * 750.0;

        nebulae.push(GalaxyNebula {
            pos_ly: [rx as f32, y as f32, rz as f32],
            color: [1.0, 0.76, 0.46],
            radius_ly: rng.range_f32(3_200.0, 8_500.0),
            opacity: rng.range_f32(0.035, 0.085),
            seed: (i as f32) * 1.37,
        });
    }

    // Spiral arm blue-cyan & magenta H-II star-forming clouds
    for i in 0..680 {
        let arm = i % 4;
        let arm_offset = (arm as f64) * std::f64::consts::TAU / 4.0;
        let r_norm = rng.next_f64().powf(0.8);
        let r = 5_500.0 + r_norm * (galaxy_radius - 6_500.0);
        let angle =
            arm_offset + (r / galaxy_radius).powf(0.62) * arm_twist + rng.next_gaussian() * 0.16;

        let x = r * angle.cos();
        let z = r * angle.sin();
        let y = rng.next_gaussian() * 420.0;

        let palette_pick = rng.next_f64();
        let color = if palette_pick < 0.56 {
            // Luminous ionized blue-cyan arm glow
            [0.26, 0.54, 1.0]
        } else if palette_pick < 0.84 {
            // Magenta / rose H-II emission nursery
            [0.95, 0.28, 0.58]
        } else {
            // Violet / teal deep nebula
            [0.45, 0.32, 0.96]
        };

        nebulae.push(GalaxyNebula {
            pos_ly: [x as f32, y as f32, z as f32],
            color,
            radius_ly: rng.range_f32(2_400.0, 7_200.0),
            opacity: rng.range_f32(0.028, 0.068),
            seed: (i as f32) * 2.19,
        });
    }

    nebulae
}

fn generate_sky_dome_stars(rng: &mut Rng) -> Vec<GalaxyStar> {
    const COUNT: usize = 6_500;
    let mut stars = Vec::with_capacity(COUNT);
    for _ in 0..COUNT {
        // Uniformly distributed on unit sphere with subtle Milky Way band bias
        let theta = rng.range_f64(0.0, std::f64::consts::TAU);
        let z = if rng.next_f64() < 0.42 {
            // Concentrate near galactic plane
            (rng.next_gaussian() * 0.18).clamp(-1.0, 1.0)
        } else {
            rng.range_f64(-1.0, 1.0)
        };
        let r_xy = (1.0 - z * z).max(0.0).sqrt();
        // Tilt the galactic plane band by ~32 deg for dramatic skies on planets
        let raw = DVec3::new(r_xy * theta.cos(), z, r_xy * theta.sin());
        let tilt = 0.56_f64;
        let dir = DVec3::new(
            raw.x,
            raw.y * tilt.cos() - raw.z * tilt.sin(),
            raw.y * tilt.sin() + raw.z * tilt.cos(),
        )
        .normalize();

        let temp = rng.next_f32();
        let color = spectral_color(temp);
        let bright = rng.next_f32().powf(2.6) * 1.45 + 0.15;
        let size = 0.9 + bright * 1.6;

        stars.push(GalaxyStar {
            pos_ly: [dir.x as f32, dir.y as f32, dir.z as f32],
            color,
            size,
            brightness: bright,
        });
    }
    stars
}

const HYPERION_RADIUS_KM: f64 = 46_000.0;
/// Titanis orbits Hyperion at 20 parent radii (~0.00615 AU, outside Hyperion's rings and well
/// inside a stable gas-giant satellite region).
const TITANIS_ORBIT_HYPERION_RADII: f64 = 20.0;

fn build_hero_systems() -> Vec<StarSystem> {
    vec![
        // System 0: Helios Prime — flagship showcase system
        StarSystem {
            index: 0,
            name: "Helios Prime".into(),
            sector: "Orion Spur".into(),
            spectral_class: "G2V Golden Main-Sequence".into(),
            galaxy_pos_ly: DVec3::new(19_800.0, 140.0, 14_200.0),
            star_color: [1.0, 0.91, 0.72],
            star_radius_au: 0.085,
            luminosity: 1.15,
            planets: vec![
                PlanetDef {
                    id: 0,
                    name: "Pyros IV".into(),
                    subtitle: "Tectonic Magma & Obsidian Calderas".into(),
                    archetype: PlanetArchetype::Volcanic,
                    seed: 7001,
                    radius_km: 4_820.0,
                    orbit: OrbitalElements::circular(0.58, 0.042, 0.9, 0.05),
                    axial_tilt: 0.12,
                    rotation_speed: 0.015,
                    parent_index: None,
                    has_rings: false,
                    ring_inner: 0.0,
                    ring_outer: 0.0,
                    ring_color: [0.0; 3],
                    has_atmosphere: true,
                    atmo_color: [0.95, 0.36, 0.12],
                    atmo_sunset_color: [1.0, 0.22, 0.06],
                    atmo_density: 0.92,
                    atmo_height_ratio: 0.075,
                    has_clouds: true,
                    cloud_coverage: 0.34,
                    cloud_color: [0.35, 0.24, 0.22],
                    has_ocean: false,
                    sea_level: -0.08,
                    ocean_deep_color: [1.0, 0.25, 0.04],
                    ocean_shallow_color: [1.0, 0.72, 0.16],
                    has_city_lights: false,
                    has_lava: true,
                    has_biolum: false,
                    max_terrain_relief: 0.040,
                    accent_color: [1.0, 0.42, 0.18],
                },
                PlanetDef {
                    id: 1,
                    name: "Aurelia Prime".into(),
                    subtitle: "Alpine Archipelagos & Sunlit Oceans".into(),
                    archetype: PlanetArchetype::Terran,
                    seed: 42019,
                    radius_km: 6_540.0,
                    orbit: OrbitalElements::circular(1.08, 0.022, 2.35, 0.02),
                    axial_tilt: 0.36,
                    rotation_speed: 0.011,
                    parent_index: None,
                    has_rings: false,
                    ring_inner: 0.0,
                    ring_outer: 0.0,
                    ring_color: [0.0; 3],
                    has_atmosphere: true,
                    atmo_color: [0.24, 0.58, 1.0],
                    atmo_sunset_color: [1.0, 0.46, 0.18],
                    atmo_density: 1.05,
                    atmo_height_ratio: 0.085,
                    has_clouds: true,
                    cloud_coverage: 0.48,
                    cloud_color: [0.98, 0.99, 1.0],
                    has_ocean: true,
                    sea_level: 0.02,
                    ocean_deep_color: [0.02, 0.10, 0.28],
                    ocean_shallow_color: [0.06, 0.44, 0.56],
                    has_city_lights: true,
                    has_lava: false,
                    has_biolum: false,
                    max_terrain_relief: 0.034,
                    accent_color: [0.30, 0.74, 1.0],
                },
                PlanetDef {
                    id: 2,
                    name: "Solis V".into(),
                    subtitle: "Red Sandstone Rifts & Mesa Canyons".into(),
                    archetype: PlanetArchetype::Desert,
                    seed: 91234,
                    radius_km: 5_210.0,
                    orbit: OrbitalElements::circular(1.65, 0.014, 4.1, 0.04),
                    axial_tilt: 0.42,
                    rotation_speed: 0.013,
                    parent_index: None,
                    has_rings: false,
                    ring_inner: 0.0,
                    ring_outer: 0.0,
                    ring_color: [0.0; 3],
                    has_atmosphere: true,
                    atmo_color: [0.92, 0.58, 0.32],
                    atmo_sunset_color: [0.85, 0.32, 0.48],
                    atmo_density: 0.72,
                    atmo_height_ratio: 0.068,
                    has_clouds: true,
                    cloud_coverage: 0.16,
                    cloud_color: [0.96, 0.84, 0.72],
                    has_ocean: false,
                    sea_level: -0.45,
                    ocean_deep_color: [0.42, 0.22, 0.12],
                    ocean_shallow_color: [0.68, 0.40, 0.22],
                    has_city_lights: false,
                    has_lava: false,
                    has_biolum: false,
                    max_terrain_relief: 0.038,
                    accent_color: [0.94, 0.56, 0.32],
                },
                PlanetDef {
                    id: 3,
                    name: "Borealis IX".into(),
                    subtitle: "Ringed Sapphire Glaciers & Ice Ridges".into(),
                    archetype: PlanetArchetype::Glacial,
                    seed: 33408,
                    radius_km: 7_420.0,
                    orbit: OrbitalElements::circular(2.38, 0.009, 5.55, 0.06),
                    axial_tilt: 0.44,
                    rotation_speed: 0.009,
                    parent_index: None,
                    has_rings: true,
                    ring_inner: 1.38,
                    ring_outer: 2.48,
                    ring_color: [0.76, 0.89, 1.0],
                    has_atmosphere: true,
                    atmo_color: [0.38, 0.78, 1.0],
                    atmo_sunset_color: [0.74, 0.48, 0.96],
                    atmo_density: 0.88,
                    atmo_height_ratio: 0.08,
                    has_clouds: true,
                    cloud_coverage: 0.32,
                    cloud_color: [0.90, 0.96, 1.0],
                    has_ocean: true,
                    sea_level: -0.14,
                    ocean_deep_color: [0.04, 0.22, 0.40],
                    ocean_shallow_color: [0.28, 0.72, 0.88],
                    has_city_lights: false,
                    has_lava: false,
                    has_biolum: false,
                    max_terrain_relief: 0.036,
                    accent_color: [0.56, 0.88, 1.0],
                },
                PlanetDef {
                    id: 4,
                    name: "Hyperion".into(),
                    subtitle: "Colossal Ringed Gas Giant".into(),
                    archetype: PlanetArchetype::GasGiant,
                    seed: 55102,
                    radius_km: HYPERION_RADIUS_KM,
                    orbit: OrbitalElements::circular(3.45, 0.0055, 1.15, 0.03),
                    axial_tilt: 0.46,
                    rotation_speed: 0.025,
                    parent_index: None,
                    has_rings: true,
                    ring_inner: 1.32,
                    ring_outer: 2.68,
                    ring_color: [0.95, 0.86, 0.72],
                    has_atmosphere: true,
                    atmo_color: [0.90, 0.72, 0.48],
                    atmo_sunset_color: [0.96, 0.45, 0.24],
                    atmo_density: 1.15,
                    atmo_height_ratio: 0.075,
                    has_clouds: false,
                    cloud_coverage: 0.0,
                    cloud_color: [1.0; 3],
                    has_ocean: false,
                    sea_level: -1.0,
                    ocean_deep_color: [0.0; 3],
                    ocean_shallow_color: [0.0; 3],
                    has_city_lights: false,
                    has_lava: false,
                    has_biolum: false,
                    max_terrain_relief: 0.001,
                    accent_color: [0.95, 0.78, 0.54],
                },
                PlanetDef {
                    id: 5,
                    name: "Titanis".into(),
                    subtitle: "Cratered Horizon Moon of Hyperion".into(),
                    archetype: PlanetArchetype::RockyMoon,
                    seed: 88211,
                    radius_km: 2_680.0,
                    orbit: OrbitalElements::circular(
                        parent_radii_to_au(HYPERION_RADIUS_KM, TITANIS_ORBIT_HYPERION_RADII),
                        0.065,
                        0.55,
                        0.14,
                    ),
                    axial_tilt: 0.08,
                    rotation_speed: 0.008,
                    parent_index: Some(4),
                    has_rings: false,
                    ring_inner: 0.0,
                    ring_outer: 0.0,
                    ring_color: [0.0; 3],
                    has_atmosphere: true,
                    atmo_color: [0.58, 0.66, 0.84],
                    atmo_sunset_color: [0.92, 0.58, 0.34],
                    atmo_density: 0.32,
                    atmo_height_ratio: 0.055,
                    has_clouds: false,
                    cloud_coverage: 0.0,
                    cloud_color: [1.0; 3],
                    has_ocean: false,
                    sea_level: -1.0,
                    ocean_deep_color: [0.0; 3],
                    ocean_shallow_color: [0.0; 3],
                    has_city_lights: false,
                    has_lava: false,
                    has_biolum: false,
                    max_terrain_relief: 0.042,
                    accent_color: [0.76, 0.80, 0.88],
                },
            ],
        },
        // System 1: Cygnus Vela — luminous blue giant with bioluminescent alien world
        StarSystem {
            index: 1,
            name: "Cygnus Vela".into(),
            sector: "Perseus Arm".into(),
            spectral_class: "B2V Blue-White Giant".into(),
            galaxy_pos_ly: DVec3::new(-24_500.0, 280.0, 18_900.0),
            star_color: [0.68, 0.84, 1.0],
            star_radius_au: 0.105,
            luminosity: 1.45,
            planets: vec![
                PlanetDef {
                    id: 0,
                    name: "Vespera II".into(),
                    subtitle: "Bioluminescent Trenches & Violet Seas".into(),
                    archetype: PlanetArchetype::Bioluminescent,
                    seed: 61904,
                    radius_km: 7_150.0,
                    orbit: OrbitalElements::circular(1.35, 0.018, 1.8, 0.04),
                    axial_tilt: 0.31,
                    rotation_speed: 0.012,
                    parent_index: None,
                    has_rings: true,
                    ring_inner: 1.48,
                    ring_outer: 2.15,
                    ring_color: [0.46, 0.88, 0.96],
                    has_atmosphere: true,
                    atmo_color: [0.22, 0.86, 0.78],
                    atmo_sunset_color: [0.78, 0.28, 0.96],
                    atmo_density: 1.12,
                    atmo_height_ratio: 0.09,
                    has_clouds: true,
                    cloud_coverage: 0.42,
                    cloud_color: [0.80, 0.95, 1.0],
                    has_ocean: true,
                    sea_level: 0.04,
                    ocean_deep_color: [0.06, 0.04, 0.22],
                    ocean_shallow_color: [0.08, 0.56, 0.64],
                    has_city_lights: false,
                    has_lava: false,
                    has_biolum: true,
                    max_terrain_relief: 0.040,
                    accent_color: [0.24, 0.92, 0.82],
                },
                PlanetDef {
                    id: 1,
                    name: "Cinder Prime".into(),
                    subtitle: "Blue-Irradiated Magma World".into(),
                    archetype: PlanetArchetype::Volcanic,
                    seed: 19044,
                    radius_km: 5_400.0,
                    orbit: OrbitalElements::circular(0.72, 0.036, 4.2, 0.07),
                    axial_tilt: 0.18,
                    rotation_speed: 0.014,
                    parent_index: None,
                    has_rings: false,
                    ring_inner: 0.0,
                    ring_outer: 0.0,
                    ring_color: [0.0; 3],
                    has_atmosphere: true,
                    atmo_color: [0.88, 0.40, 0.28],
                    atmo_sunset_color: [1.0, 0.28, 0.14],
                    atmo_density: 0.85,
                    atmo_height_ratio: 0.07,
                    has_clouds: true,
                    cloud_coverage: 0.28,
                    cloud_color: [0.40, 0.34, 0.38],
                    has_ocean: false,
                    sea_level: -0.05,
                    ocean_deep_color: [1.0, 0.32, 0.06],
                    ocean_shallow_color: [1.0, 0.78, 0.25],
                    has_city_lights: false,
                    has_lava: true,
                    has_biolum: false,
                    max_terrain_relief: 0.024,
                    accent_color: [0.98, 0.44, 0.24],
                },
                PlanetDef {
                    id: 2,
                    name: "Aethelgard".into(),
                    subtitle: "Frozen Azure Super-Earth".into(),
                    archetype: PlanetArchetype::Glacial,
                    seed: 77421,
                    radius_km: 8_800.0,
                    orbit: OrbitalElements::circular(2.45, 0.008, 0.4, 0.05),
                    axial_tilt: 0.38,
                    rotation_speed: 0.01,
                    parent_index: None,
                    has_rings: false,
                    ring_inner: 0.0,
                    ring_outer: 0.0,
                    ring_color: [0.0; 3],
                    has_atmosphere: true,
                    atmo_color: [0.46, 0.82, 1.0],
                    atmo_sunset_color: [0.68, 0.56, 1.0],
                    atmo_density: 0.9,
                    atmo_height_ratio: 0.08,
                    has_clouds: true,
                    cloud_coverage: 0.36,
                    cloud_color: [0.92, 0.98, 1.0],
                    has_ocean: true,
                    sea_level: -0.18,
                    ocean_deep_color: [0.05, 0.18, 0.38],
                    ocean_shallow_color: [0.22, 0.68, 0.86],
                    has_city_lights: false,
                    has_lava: false,
                    has_biolum: false,
                    max_terrain_relief: 0.019,
                    accent_color: [0.62, 0.88, 1.0],
                },
            ],
        },
        // System 2: Sagittarius Crown — warm amber core giant
        StarSystem {
            index: 2,
            name: "Sagittarius Crown".into(),
            sector: "Galactic Core Rim".into(),
            spectral_class: "K1III Amber Giant".into(),
            galaxy_pos_ly: DVec3::new(4_800.0, -320.0, -5_600.0),
            star_color: [1.0, 0.72, 0.42],
            star_radius_au: 0.115,
            luminosity: 1.3,
            planets: vec![
                PlanetDef {
                    id: 0,
                    name: "Chronos".into(),
                    subtitle: "Golden Ringed Dune & Canyon World".into(),
                    archetype: PlanetArchetype::Desert,
                    seed: 51203,
                    radius_km: 6_900.0,
                    orbit: OrbitalElements::circular(1.24, 0.019, 3.1, 0.05),
                    axial_tilt: 0.48,
                    rotation_speed: 0.01,
                    parent_index: None,
                    has_rings: true,
                    ring_inner: 1.34,
                    ring_outer: 2.38,
                    ring_color: [0.96, 0.78, 0.50],
                    has_atmosphere: true,
                    atmo_color: [0.96, 0.66, 0.34],
                    atmo_sunset_color: [0.95, 0.30, 0.24],
                    atmo_density: 0.88,
                    atmo_height_ratio: 0.075,
                    has_clouds: true,
                    cloud_coverage: 0.20,
                    cloud_color: [0.98, 0.86, 0.68],
                    has_ocean: false,
                    sea_level: -0.5,
                    ocean_deep_color: [0.0; 3],
                    ocean_shallow_color: [0.0; 3],
                    has_city_lights: false,
                    has_lava: false,
                    has_biolum: false,
                    max_terrain_relief: 0.040,
                    accent_color: [0.98, 0.74, 0.42],
                },
                PlanetDef {
                    id: 1,
                    name: "Aureon".into(),
                    subtitle: "Emerald Continents & Warm Seas".into(),
                    archetype: PlanetArchetype::Terran,
                    seed: 80112,
                    radius_km: 6_180.0,
                    orbit: OrbitalElements::circular(2.05, 0.011, 0.8, 0.03),
                    axial_tilt: 0.28,
                    rotation_speed: 0.012,
                    parent_index: None,
                    has_rings: false,
                    ring_inner: 0.0,
                    ring_outer: 0.0,
                    ring_color: [0.0; 3],
                    has_atmosphere: true,
                    atmo_color: [0.34, 0.74, 0.86],
                    atmo_sunset_color: [1.0, 0.48, 0.20],
                    atmo_density: 1.0,
                    atmo_height_ratio: 0.082,
                    has_clouds: true,
                    cloud_coverage: 0.44,
                    cloud_color: [1.0, 0.96, 0.90],
                    has_ocean: true,
                    sea_level: 0.06,
                    ocean_deep_color: [0.02, 0.14, 0.24],
                    ocean_shallow_color: [0.08, 0.52, 0.50],
                    has_city_lights: true,
                    has_lava: false,
                    has_biolum: false,
                    max_terrain_relief: 0.019,
                    accent_color: [0.34, 0.84, 0.72],
                },
            ],
        },
        // System 3: Lyra Rift — brilliant white A-class star
        StarSystem {
            index: 3,
            name: "Lyra Rift".into(),
            sector: "Sagittarius Arm".into(),
            spectral_class: "A0V Luminous White".into(),
            galaxy_pos_ly: DVec3::new(11_400.0, -180.0, -25_600.0),
            star_color: [0.94, 0.96, 1.0],
            star_radius_au: 0.095,
            luminosity: 1.35,
            planets: vec![
                PlanetDef {
                    id: 0,
                    name: "Nereid".into(),
                    subtitle: "Oceanic Reefs & Volcanic Atolls".into(),
                    archetype: PlanetArchetype::Terran,
                    seed: 22481,
                    radius_km: 6_840.0,
                    orbit: OrbitalElements::circular(1.48, 0.016, 5.0, 0.03),
                    axial_tilt: 0.24,
                    rotation_speed: 0.014,
                    parent_index: None,
                    has_rings: false,
                    ring_inner: 0.0,
                    ring_outer: 0.0,
                    ring_color: [0.0; 3],
                    has_atmosphere: true,
                    atmo_color: [0.22, 0.64, 1.0],
                    atmo_sunset_color: [1.0, 0.52, 0.34],
                    atmo_density: 1.08,
                    atmo_height_ratio: 0.085,
                    has_clouds: true,
                    cloud_coverage: 0.52,
                    cloud_color: [0.98, 0.99, 1.0],
                    has_ocean: true,
                    sea_level: 0.16,
                    ocean_deep_color: [0.01, 0.10, 0.28],
                    ocean_shallow_color: [0.04, 0.58, 0.68],
                    has_city_lights: true,
                    has_lava: false,
                    has_biolum: false,
                    max_terrain_relief: 0.036,
                    accent_color: [0.22, 0.78, 0.96],
                },
                PlanetDef {
                    id: 1,
                    name: "Zephyr".into(),
                    subtitle: "Azure Storm-Banded Giant".into(),
                    archetype: PlanetArchetype::GasGiant,
                    seed: 67811,
                    radius_km: 41_000.0,
                    orbit: OrbitalElements::circular(2.95, 0.007, 2.1, 0.04),
                    axial_tilt: 0.35,
                    rotation_speed: 0.028,
                    parent_index: None,
                    has_rings: true,
                    ring_inner: 1.4,
                    ring_outer: 2.45,
                    ring_color: [0.68, 0.86, 1.0],
                    has_atmosphere: true,
                    atmo_color: [0.36, 0.68, 1.0],
                    atmo_sunset_color: [0.76, 0.42, 0.96],
                    atmo_density: 1.15,
                    atmo_height_ratio: 0.08,
                    has_clouds: false,
                    cloud_coverage: 0.0,
                    cloud_color: [1.0; 3],
                    has_ocean: false,
                    sea_level: -1.0,
                    ocean_deep_color: [0.0; 3],
                    ocean_shallow_color: [0.0; 3],
                    has_city_lights: false,
                    has_lava: false,
                    has_biolum: false,
                    max_terrain_relief: 0.001,
                    accent_color: [0.44, 0.74, 1.0],
                },
            ],
        },
        // System 4: Kepler Haven — lush frontier system in Scutum Arm
        StarSystem {
            index: 4,
            name: "Kepler Haven".into(),
            sector: "Scutum-Centaurus Arm".into(),
            spectral_class: "F5V Crisp Yellow-White".into(),
            galaxy_pos_ly: DVec3::new(-18_200.0, 95.0, -21_400.0),
            star_color: [1.0, 0.97, 0.88],
            star_radius_au: 0.09,
            luminosity: 1.25,
            planets: vec![
                PlanetDef {
                    id: 0,
                    name: "Veridia".into(),
                    subtitle: "Emerald Fjords & High Alpine Peaks".into(),
                    archetype: PlanetArchetype::Terran,
                    seed: 99301,
                    radius_km: 6_720.0,
                    orbit: OrbitalElements::circular(1.28, 0.017, 1.4, 0.02),
                    axial_tilt: 0.30,
                    rotation_speed: 0.011,
                    parent_index: None,
                    has_rings: false,
                    ring_inner: 0.0,
                    ring_outer: 0.0,
                    ring_color: [0.0; 3],
                    has_atmosphere: true,
                    atmo_color: [0.28, 0.62, 1.0],
                    atmo_sunset_color: [1.0, 0.44, 0.22],
                    atmo_density: 1.02,
                    atmo_height_ratio: 0.084,
                    has_clouds: true,
                    cloud_coverage: 0.40,
                    cloud_color: [0.98, 0.99, 1.0],
                    has_ocean: true,
                    sea_level: -0.04,
                    ocean_deep_color: [0.02, 0.12, 0.26],
                    ocean_shallow_color: [0.08, 0.48, 0.52],
                    has_city_lights: true,
                    has_lava: false,
                    has_biolum: false,
                    max_terrain_relief: 0.038,
                    accent_color: [0.36, 0.86, 0.58],
                },
                PlanetDef {
                    id: 1,
                    name: "Lumina".into(),
                    subtitle: "Bioluminescent Crystal Spires".into(),
                    archetype: PlanetArchetype::Bioluminescent,
                    seed: 44129,
                    radius_km: 5_940.0,
                    orbit: OrbitalElements::circular(2.18, 0.010, 4.7, 0.06),
                    axial_tilt: 0.40,
                    rotation_speed: 0.012,
                    parent_index: None,
                    has_rings: false,
                    ring_inner: 0.0,
                    ring_outer: 0.0,
                    ring_color: [0.0; 3],
                    has_atmosphere: true,
                    atmo_color: [0.32, 0.72, 0.98],
                    atmo_sunset_color: [0.88, 0.34, 0.86],
                    atmo_density: 0.96,
                    atmo_height_ratio: 0.085,
                    has_clouds: true,
                    cloud_coverage: 0.35,
                    cloud_color: [0.86, 0.94, 1.0],
                    has_ocean: true,
                    sea_level: 0.0,
                    ocean_deep_color: [0.08, 0.05, 0.24],
                    ocean_shallow_color: [0.12, 0.54, 0.68],
                    has_city_lights: false,
                    has_lava: false,
                    has_biolum: true,
                    max_terrain_relief: 0.023,
                    accent_color: [0.58, 0.72, 1.0],
                },
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_universe;

    #[test]
    fn galaxy_generation_is_deterministic() {
        let a = GalaxyUniverse::generate(2026_1224);
        let b = GalaxyUniverse::generate(2026_1224);
        assert_eq!(a.stars.len(), b.stars.len());
        assert_eq!(a.nebulae.len(), b.nebulae.len());
        assert_eq!(a.background_stars.len(), b.background_stars.len());
        assert_eq!(a.summaries().len(), b.summaries().len());

        for i in (0..a.stars.len()).step_by(997) {
            assert_eq!(a.stars[i].pos_ly, b.stars[i].pos_ly);
            assert_eq!(a.stars[i].color, b.stars[i].color);
            assert_eq!(a.stars[i].size, b.stars[i].size);
        }
        for i in (0..a.nebulae.len()).step_by(37) {
            assert_eq!(a.nebulae[i].pos_ly, b.nebulae[i].pos_ly);
            assert_eq!(a.nebulae[i].radius_ly, b.nebulae[i].radius_ly);
        }
        for (left, right) in a.summaries().iter().zip(b.summaries().iter()) {
            assert_eq!(left.name, right.name);
            assert_eq!(left.star_color_hex, right.star_color_hex);
            assert_eq!(left.planets.len(), right.planets.len());
        }

        let c = GalaxyUniverse::generate(7);
        assert_ne!(a.stars[10].pos_ly, c.stars[10].pos_ly);
    }

    #[test]
    fn generated_galaxy_has_expected_population_and_bounds() {
        let universe = GalaxyUniverse::generate(2026_1224);
        assert_eq!(universe.systems.len(), 5);
        assert_eq!(
            universe.stars.len(),
            110_000 + universe.systems.len(),
            "110k spiral stars plus hero-system landmarks"
        );
        assert_eq!(universe.nebulae.len(), 820);
        assert_eq!(universe.background_stars.len(), 6_500);

        for star in &universe.stars {
            for coord in star.pos_ly {
                assert!(coord.is_finite());
                assert!(coord.abs() <= 75_000.0, "star far outside galaxy: {coord}");
            }
            assert!(
                star.color
                    .iter()
                    .all(|c| c.is_finite() && (0.0..=1.0).contains(c))
            );
            assert!(star.size.is_finite() && star.size > 0.0);
            assert!(star.brightness.is_finite() && star.brightness > 0.0);
        }

        for nebula in &universe.nebulae {
            assert!(nebula.pos_ly.iter().all(|c| c.is_finite()));
            assert!(nebula.radius_ly > 0.0);
            assert!((0.0..=1.0).contains(&nebula.opacity));
        }

        for star in &universe.background_stars {
            let len_sq: f32 = star.pos_ly.iter().map(|c| c * c).sum();
            assert!(
                (len_sq - 1.0).abs() < 1e-4,
                "sky-dome star should lie on unit sphere, |p|^2 = {len_sq}"
            );
        }
    }

    #[test]
    fn summaries_describe_every_system_and_planet() {
        let universe = GalaxyUniverse::generate(2026_1224);
        let summaries = universe.summaries();
        assert_eq!(summaries.len(), universe.systems.len());

        let names: Vec<&str> = summaries.iter().map(|s| s.name.as_str()).collect();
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
        for (idx, summary) in summaries.iter().enumerate() {
            assert_eq!(summary.index, idx);
            assert_eq!(summary.name, universe.systems[idx].name);
            assert_eq!(summary.sector, universe.systems[idx].sector);
            assert_eq!(
                summary.star_color_hex,
                rgb_to_hex(universe.systems[idx].star_color)
            );
            assert_eq!(summary.star_color_hex.len(), 7);
            assert!(summary.star_color_hex.starts_with('#'));

            let source = &universe.systems[idx];
            assert_eq!(summary.planets.len(), source.planets.len());
            for (pidx, planet) in summary.planets.iter().enumerate() {
                let def = &source.planets[pidx];
                assert_eq!(planet.index, pidx);
                assert_eq!(planet.name, def.name);
                assert_eq!(planet.archetype, def.archetype);
                assert_eq!(planet.archetype_label, def.archetype.label());
                assert_eq!(planet.radius_km, def.radius_km);
                assert_eq!(planet.orbit_au, def.orbit.semi_major_axis_au);
                assert_eq!(planet.has_rings, def.has_rings);
                assert_eq!(planet.is_moon, def.parent_index.is_some());
                assert_eq!(planet.actions.len(), 2);
                for action in &planet.actions {
                    assert!(!action.label.is_empty());
                    assert!(!action.announcement.is_empty());
                    assert!(action.target_alt_radii.is_finite());
                    assert!(action.target_alt_radii > 0.0);
                }
            }
        }

        // Titanis is the only moon in the curated catalog.
        let moons: Vec<&PlanetSummary> = summaries
            .iter()
            .flat_map(|s| s.planets.iter())
            .filter(|p| p.is_moon)
            .collect();
        assert_eq!(moons.len(), 1);
        assert_eq!(moons[0].name, "Titanis");
    }

    #[test]
    fn all_planet_archetypes_have_distinct_labels_and_codes() {
        let all = [
            PlanetArchetype::Terran,
            PlanetArchetype::Volcanic,
            PlanetArchetype::Glacial,
            PlanetArchetype::Desert,
            PlanetArchetype::Bioluminescent,
            PlanetArchetype::GasGiant,
            PlanetArchetype::RockyMoon,
        ];
        let mut labels: Vec<&str> = all.iter().map(|a| a.label()).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), all.len());

        let mut codes: Vec<u32> = all.iter().map(|a| a.code()).collect();
        codes.sort_unstable();
        assert_eq!(codes, vec![0, 1, 2, 3, 4, 5, 6]);
    }

    fn assert_vec_close(actual: DVec3, expected: DVec3, tol: f64, label: &str) {
        let error = (actual - expected).length();
        assert!(
            error <= tol,
            "{label}: expected {expected:?}, got {actual:?} (error {error})"
        );
    }

    fn time_for_mean_anomaly(orbit: &OrbitalElements, mean_anomaly_rad: f64) -> f64 {
        (mean_anomaly_rad - orbit.mean_anomaly_epoch_rad) / orbit.mean_motion_rad_per_s
    }

    #[test]
    fn orbital_positions_lie_on_sampled_paths() {
        let universe = test_universe();
        const SAMPLES: usize = 256;

        for system in &universe.systems {
            let positions = system.body_positions_au(12.5);
            assert_eq!(positions.len(), system.planets.len());
            assert!(positions.iter().all(|p| p.is_finite()));

            for (idx, body) in system.planets.iter().enumerate() {
                let path = system.sample_orbit_path_au(idx, SAMPLES);
                assert_eq!(path.len(), SAMPLES);
                assert!(path.iter().all(|p| p.is_finite()));

                let (node, tilted) = body.orbit.plane_basis();
                let normal = node.cross(tilted);
                let offset = if let Some(parent_idx) = body.parent_index {
                    positions[idx] - positions[parent_idx]
                } else {
                    positions[idx]
                };
                assert!(
                    (offset.length() - body.orbit.semi_major_axis_au).abs() < 1e-9,
                    "{} should follow its configured circular radius",
                    body.name
                );
                assert!(
                    offset.dot(normal).abs() < 1e-12,
                    "{} position should stay in its orbit plane",
                    body.name
                );
                for point in &path {
                    assert!(
                        point.dot(normal).abs() < 1e-12,
                        "{} path should stay in its orbit plane",
                        body.name
                    );
                    assert!(
                        (point.length() - body.orbit.semi_major_axis_au).abs() < 1e-9,
                        "{} path sample should share the orbit radius",
                        body.name
                    );
                }

                for &sample_idx in &[0usize, 1, SAMPLES / 4, SAMPLES / 2, SAMPLES - 1] {
                    let mean_anomaly = (sample_idx as f64 / SAMPLES as f64) * std::f64::consts::TAU;
                    let t = time_for_mean_anomaly(&body.orbit, mean_anomaly);
                    let at_t = system.body_positions_au(t);
                    let local = if let Some(parent_idx) = body.parent_index {
                        at_t[idx] - at_t[parent_idx]
                    } else {
                        at_t[idx]
                    };
                    assert_vec_close(
                        local,
                        path[sample_idx],
                        1e-9,
                        &format!("{} position/path at sample {sample_idx}", body.name),
                    );
                }
            }
        }
    }

    #[test]
    fn orbit_evaluation_is_deterministic_continuous_and_rotates() {
        let universe = test_universe();
        let system = &universe.systems[0];
        let planet = &system.planets[1];

        let p0 = system.body_position_au(1, 0.0);
        let p_later = system.body_position_au(1, 1.0);
        let p_close = system.body_position_au(1, 1e-4);
        assert!(p0.is_finite());
        assert!((p_later - p0).length() > 0.0);
        assert!((p_close - p0).length() < 1e-3);

        let angle0 = planet.rotation_angle(0.0);
        let angle1 = planet.rotation_angle(10.0);
        assert!((angle1 - angle0 - 10.0 * planet.rotation_speed).abs() < 1e-9);
    }

    #[test]
    fn inclination_signs_agree_between_positions_and_paths() {
        let positive = OrbitalElements::circular(1.5, 0.1, 0.0, 0.35);
        let (node, tilted) = positive.plane_basis();
        assert!((node.length() - 1.0).abs() < 1e-12);
        assert!((tilted.length() - 1.0).abs() < 1e-12);
        assert!(node.dot(tilted).abs() < 1e-12);
        assert!(tilted.y > 0.0, "positive inclination should tilt toward +Y");

        let path = positive.sample_path_au(64);
        let quarter_time = time_for_mean_anomaly(&positive, std::f64::consts::FRAC_PI_2);
        let quarter_pos = positive.position_au(quarter_time);
        assert!(quarter_pos.y > 0.0);
        assert!(path[16].y > 0.0);
        assert!((quarter_pos.y - 1.5 * 0.35_f64.sin()).abs() < 1e-12);
        assert_vec_close(
            quarter_pos,
            path[16],
            1e-12,
            "positive inclination position vs path",
        );

        let mut negative = positive;
        negative.inclination_rad = -0.35;
        let negative_path = negative.sample_path_au(64);
        let negative_pos = negative.position_au(quarter_time);
        assert!(negative_pos.y < 0.0);
        assert!(negative_path[16].y < 0.0);
        assert_vec_close(
            negative_pos,
            negative_path[16],
            1e-12,
            "negative inclination position vs path",
        );

        let rotated = OrbitalElements {
            longitude_of_ascending_node_rad: 0.8,
            argument_of_periapsis_rad: 1.2,
            ..positive
        };
        let rotated_path = rotated.sample_path_au(96);
        let (node, tilted) = rotated.plane_basis();
        let normal = node.cross(tilted);
        for point in &rotated_path {
            assert!(point.dot(normal).abs() < 1e-12);
        }
        for sample_idx in [0usize, 7, 24, 55, 95] {
            let mean_anomaly = (sample_idx as f64 / 96.0) * std::f64::consts::TAU;
            let t = time_for_mean_anomaly(&rotated, mean_anomaly);
            assert_vec_close(
                rotated.position_au(t),
                rotated_path[sample_idx],
                1e-12,
                &format!("rotated orbit sample {sample_idx}"),
            );
        }
    }

    #[test]
    fn eccentric_orbits_use_the_same_kepler_evaluator_for_paths() {
        let orbit = OrbitalElements {
            eccentricity: 0.25,
            ..OrbitalElements::circular(2.0, 0.05, 0.7, 0.2)
        };
        let path = orbit.sample_path_au(128);
        let min_radius = path
            .iter()
            .map(|p| p.length())
            .fold(f64::INFINITY, f64::min);
        let max_radius = path.iter().map(|p| p.length()).fold(0.0_f64, f64::max);
        assert!((min_radius - 2.0 * (1.0 - 0.25)).abs() < 1e-9);
        assert!((max_radius - 2.0 * (1.0 + 0.25)).abs() < 1e-9);

        for sample_idx in [0usize, 1, 32, 64, 127] {
            let mean_anomaly = (sample_idx as f64 / 128.0) * std::f64::consts::TAU;
            let t = time_for_mean_anomaly(&orbit, mean_anomaly);
            assert_vec_close(
                orbit.position_au(t),
                path[sample_idx],
                1e-9,
                &format!("eccentric orbit sample {sample_idx}"),
            );
        }
    }

    #[test]
    fn parent_chains_are_ordered_and_batch_positions_match_single_body_api() {
        let universe = test_universe();
        let system = &universe.systems[0];
        let batch = system.body_positions_au(7.25);
        for (idx, body) in system.planets.iter().enumerate() {
            assert_vec_close(
                batch[idx],
                system.body_position_au(idx, 7.25),
                1e-12,
                &format!("{} batch vs single position", body.name),
            );
            if let Some(parent_idx) = body.parent_index {
                assert!(parent_idx < idx, "parents must precede children in catalog");
            }
        }

        let moon = &system.planets[5];
        let parent_idx = moon.parent_index.expect("Titanis should have a parent");
        assert_eq!(parent_idx, 4);
        assert_eq!(system.planets[parent_idx].name, "Hyperion");

        let parent_pos = system.body_position_au(parent_idx, 12.5);
        let moon_pos = system.body_position_au(5, 12.5);
        let offset = moon_pos - parent_pos;
        assert!((offset.length() - moon.orbit.semi_major_axis_au).abs() < 1e-9);
        assert_vec_close(
            moon_pos,
            parent_pos + moon.orbit.position_au(12.5),
            1e-12,
            "moon inherits parent position",
        );

        let path = system.sample_orbit_path_au(5, 128);
        let expected_point = path[31];
        let mean_anomaly = (31.0 / 128.0) * std::f64::consts::TAU;
        let t = time_for_mean_anomaly(&moon.orbit, mean_anomaly);
        let parent_at_t = system.body_position_au(parent_idx, t);
        let moon_at_t = system.body_position_au(5, t);
        assert_vec_close(
            moon_at_t - parent_at_t,
            expected_point,
            1e-9,
            "moon offset should lie on its sampled parent-relative path",
        );
        assert_vec_close(
            moon_at_t,
            parent_at_t + expected_point,
            1e-9,
            "moon world position should inherit its parent",
        );
    }

    #[test]
    fn moon_orbits_use_explicit_parent_radii_and_validation() {
        let universe = test_universe();
        let mut moon_count = 0;

        for system in &universe.systems {
            for (idx, body) in system.planets.iter().enumerate() {
                body.orbit
                    .validate()
                    .unwrap_or_else(|err| panic!("{}: {err}", body.name));
                assert!(body.orbit.inclination_rad.is_finite());
                if let Some(parent_idx) = body.parent_index {
                    assert!(parent_idx < idx, "parent must be ordered before child");
                    let parent = &system.planets[parent_idx];
                    validate_moon_orbit(body, parent).unwrap_or_else(|err| panic!("{err}"));
                    moon_count += 1;

                    let parent_radius_au = planet_physical_radius_au(parent.radius_km);
                    let orbit_parent_radii = body.orbit.semi_major_axis_au / parent_radius_au;
                    assert!(
                        (orbit_parent_radii - TITANIS_ORBIT_HYPERION_RADII).abs() < 1e-9,
                        "Titanis should be defined in parent radii"
                    );
                    assert!(orbit_parent_radii > parent.ring_outer as f64);
                    assert!(body.orbit.semi_major_axis_au > 0.001);
                    assert!(body.orbit.semi_major_axis_au < 0.05);
                } else {
                    assert!(body.orbit.semi_major_axis_au > system.star_radius_au);
                    let position = system.body_position_au(idx, 4.0);
                    assert!((position.length() - body.orbit.semi_major_axis_au).abs() < 1e-9);
                }
            }
        }
        assert_eq!(moon_count, 1, "Titanis is the only catalog moon");

        let system = &universe.systems[0];
        let moon = &system.planets[5];
        let parent = &system.planets[4];

        let mut old_implausible = moon.clone();
        old_implausible.orbit.semi_major_axis_au = 0.22;
        assert!(validate_moon_orbit(&old_implausible, parent).is_err());

        let mut inside_rings = moon.clone();
        inside_rings.orbit.semi_major_axis_au = parent_radii_to_au(parent.radius_km, 1.5);
        assert!(validate_moon_orbit(&inside_rings, parent).is_err());

        let mut too_far = moon.clone();
        too_far.orbit.semi_major_axis_au =
            parent_radii_to_au(parent.radius_km, MAX_MOON_ORBIT_PARENT_RADII + 1.0);
        assert!(validate_moon_orbit(&too_far, parent).is_err());

        let mut invalid_elements = moon.orbit;
        invalid_elements.mean_motion_rad_per_s = f64::NAN;
        assert!(invalid_elements.validate().is_err());
        invalid_elements = moon.orbit;
        invalid_elements.eccentricity = 1.0;
        assert!(invalid_elements.validate().is_err());
    }

    #[test]
    fn rgb_to_hex_clamps_and_formats() {
        assert_eq!(rgb_to_hex([0.0, 0.0, 0.0]), "#000000");
        assert_eq!(rgb_to_hex([1.0, 1.0, 1.0]), "#ffffff");
        assert_eq!(rgb_to_hex([2.0, -1.0, 0.5]), "#ff0080");
        assert_eq!(rgb_to_hex([0.1, 0.2, 0.3]), "#1a334d");
    }

    #[test]
    fn authored_rates_share_the_world_time_wrap_grid() {
        let universe = test_universe();
        let rate_grid = crate::camera::SIM_RATE_GRID;
        let wrap = crate::camera::SIM_TIME_WRAP_SECONDS;
        let expected_wrap = std::f64::consts::TAU / rate_grid;
        assert!((wrap - expected_wrap).abs() < 1e-12);

        for sys in &universe.systems {
            for planet in &sys.planets {
                for (label, rate) in [
                    ("mean_motion", planet.orbit.mean_motion_rad_per_s),
                    ("rotation_speed", planet.rotation_speed),
                ] {
                    assert!(rate > 0.0, "{} {label} must be positive", planet.name);
                    let cycles = rate * wrap / std::f64::consts::TAU;
                    assert!(
                        (cycles - cycles.round()).abs() < 1e-9,
                        "{} {label}={rate} is off the {rate_grid} rad/s wrap grid",
                        planet.name
                    );
                }
            }
        }
    }

    #[test]
    fn orbital_and_visual_positions_wrap_continuously() {
        let universe = test_universe();
        let wrap = crate::camera::SIM_TIME_WRAP_SECONDS;
        let eps = 1e-9;
        for sys in &universe.systems {
            let before_physical = sys.body_positions_au(wrap - eps);
            let after_physical = sys.body_positions_au(eps);
            let before_visual = crate::scale::visual_body_positions_au(sys, wrap - eps);
            let after_visual = crate::scale::visual_body_positions_au(sys, eps);
            for idx in 0..sys.planets.len() {
                assert!(
                    (before_physical[idx] - after_physical[idx]).length() < 1e-9,
                    "{} physical orbit phase jumped across wrap",
                    sys.planets[idx].name
                );
                assert!(
                    (before_visual[idx] - after_visual[idx]).length() < 1e-9,
                    "{} visual orbit phase jumped across wrap",
                    sys.planets[idx].name
                );
                let rot_before =
                    crate::renderer::planet_rotation_mat3_d(&sys.planets[idx], wrap - eps);
                let rot_after = crate::renderer::planet_rotation_mat3_d(&sys.planets[idx], eps);
                for col in 0..3 {
                    for row in 0..3 {
                        assert!(
                            (rot_before.col(col)[row] - rot_after.col(col)[row]).abs() < 1e-9,
                            "{} rotation phase jumped across wrap",
                            sys.planets[idx].name
                        );
                    }
                }
            }
        }
    }
}
