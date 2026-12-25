//! Authoritative spatial scale model for AETHER.
//!
//! # Coordinate and unit frames
//!
//! 1. **Focused-body frame** — camera offsets are stored in focused-planet radii
//!    (`cam_rel_planet_radii`). Altitudes (`alt_radii`) are distances above the
//!    body's reference radius (`1.0` = reference surface); all zoom inputs,
//!    presets, clamps, and progress normalization share the range
//!    [`MIN_ALT_RADII`]..=[`MAX_ALT_RADII`].
//! 2. **Star-system frame (AU)** — centred on the host star. The focused body's
//!    position comes from the orbital model, and the camera offset is
//!    `cam_rel_planet_radii * visual_radius_au`. Physical radii are available via
//!    [`planet_physical_radius_au`], while rendering deliberately uses the
//!    stylized [`planet_visual_radius_au`] so planets, moons, and rings keep the
//!    intended cinematic proportions.
//! 3. **Galaxy frame (light-years)** — star systems are anchored at their
//!    `galaxy_pos_ly` supplied by the universe. The galaxy camera uses the same
//!    viewing direction as the system camera and is placed radially outward at
//!    [`galaxy_distance_ly`] from the focused system.
//!
//! # Deliberate scale handoff
//!
//! The local star-system frame (AU) and the galaxy frame (light-years) are not
//! isometric: at galaxy scale a single AU would be sub-pixel, while the galaxy
//! view must pull back thousands of light-years to reveal the spiral. The
//! handoff is therefore an explicit, documented crossfade driven by one shared
//! scalar, the camera's distance from the host star in AU:
//!
//! - `galaxy_alpha = smoothstep(HANDOFF_START_AU, HANDOFF_END_AU, dist)`
//! - `system_alpha = 1 - galaxy_alpha`
//! - `galaxy_cam_ly = system.galaxy_pos_ly + dir(cam_pos_au) * galaxy_distance_ly(dist)`
//!
//! Both the system pass and galaxy pass fade to zero weight at their own end of
//! the handoff (the galaxy pass is invisible at [`HANDOFF_START_AU`] and the
//! system pass is invisible at [`HANDOFF_END_AU`]), and the camera direction is
//! continuous through the transition. There is no hidden jump: the coordinate
//! conversion between the two frames happens while the incoming pass has zero
//! weight. Renderer, camera, and telemetry all derive their distances from
//! [`ScaleSample::derive`].

use glam::DVec3;
use serde::Serialize;

use crate::sim::math::smoothstep;
use crate::sim::universe::{PlanetArchetype, StarSystem};

/// Kilometres per astronomical unit (IAU 2012 exact definition).
pub const KM_PER_AU: f64 = 149_597_870.7;
/// Astronomical units per light-year (IAU Julian year, `c * 365.25 d`).
/// Reference conversion for the galaxy frame; the renderer uses a deliberately
/// stylized nonlinear handoff from system AU to galaxy light-years.
#[allow(dead_code)]
pub const AU_PER_LIGHT_YEAR: f64 = 63_241.077_084_266_28;
/// Light-years per astronomical unit.
#[allow(dead_code)]
pub const LIGHT_YEARS_PER_AU: f64 = 1.0 / AU_PER_LIGHT_YEAR;

/// Lowest and highest camera altitude above the focused body, in planet radii.
/// Manual zoom, keyboard zoom, warp destinations, and progress normalization all
/// use this single range.
pub const MIN_ALT_RADII: f64 = 0.0035;
pub const MAX_ALT_RADII: f64 = 50_000.0;

/// Authoritative zoom-preset altitudes. `level`: 0 = Surface Skim,
/// 1 = Low Orbit, 2 = Star System, 3 = Spiral Galaxy (unknown levels clamp to 3).
pub const SURFACE_PRESET_ALT_RADII: f64 = 0.012;
pub const GAS_GIANT_SURFACE_PRESET_ALT_RADII: f64 = 0.85;
pub const ORBIT_PRESET_ALT_RADII: f64 = 2.1;
pub const SYSTEM_PRESET_ALT_RADII: f64 = 95.0;
pub const GALAXY_PRESET_ALT_RADII: f64 = 29_000.0;

/// Inter-system / inter-planet warp arc altitudes and bounds.
pub const SYSTEM_WARP_PEAK_ALT_RADII: f64 = 24_000.0;
pub const PLANET_WARP_PEAK_FACTOR: f64 = 2.2;
pub const PLANET_WARP_PEAK_MIN_ALT_RADII: f64 = 32.0;
pub const PLANET_WARP_PEAK_MAX_ALT_RADII: f64 = 140.0;

/// Curated cinematic galaxy altitudes (kept here alongside the zoom presets so
/// every high-altitude camera position is authored in one scale model).
pub const GRAND_ODYSSEY_GALAXY_HIGH_ALT_RADII: f64 = 34_000.0;
pub const GRAND_ODYSSEY_GALAXY_LOW_ALT_RADII: f64 = 14_000.0;
pub const GRAND_ODYSSEY_ORBIT_ALT_RADII: f64 = 1.65;
/// Full Grand Odyssey timeline length in seconds. The loop transition ends exactly on the
/// opening galaxy pose so `cycle == 0` and `cycle == CYCLE` are the same camera state.
pub const GRAND_ODYSSEY_CYCLE_SECONDS: f64 = 126.0;
/// Altitude of the high-altitude transfer arcs between Grand Odyssey chapters. Above the
/// `HANDOFF_END_AU` crossfade for every catalog world, so focus switches happen in the galaxy pass.
pub const GRAND_ODYSSEY_TRANSFER_ALT_RADII: f64 = 24_000.0;
/// Minimum transfer altitude for blending into a cinematic scene from another body/system.
/// Also above the galaxy handoff for every world, so entry switches never snap across terrain.
pub const CINEMATIC_ENTRY_TRANSFER_ALT_RADII: f64 = 8_000.0;
pub const GALAXY_PANORAMA_BASE_ALT_RADII: f64 = 28_000.0;
pub const GALAXY_PANORAMA_SWING_ALT_RADII: f64 = 6_500.0;

/// HUD regime thresholds. The system/galaxy boundary is the end of the shared
/// handoff crossfade in AU; lower regimes are bounded in planet radii.
pub const ORBIT_REGIME_MAX_ALT_RADII: f64 = 0.14;
pub const SYSTEM_REGIME_MAX_ALT_RADII: f64 = 22.0;
/// Altitude band over which manual/warp cameras tilt from looking at the planet
/// centre toward a horizon-skimming view.
pub const AUTO_HORIZON_START_ALT_RADII: f64 = 0.008;
pub const AUTO_HORIZON_FULL_ALT_RADII: f64 = 0.30;
pub const HANDOFF_START_AU: f64 = 4.5;
pub const HANDOFF_END_AU: f64 = 95.0;

/// Deliberately stylized nonlinear system-AU to galaxy-light-year mapping.
pub const GALAXY_DISTANCE_OFFSET_AU: f64 = 4.0;
pub const GALAXY_DISTANCE_EXPONENT: f64 = 1.55;
pub const GALAXY_DISTANCE_SCALE: f64 = 4.5;

/// Light-year distance claimed as reachable in the README; verified by tests at
/// [`MAX_ALT_RADII`] for every body.
pub const README_GALAXY_REACH_LY: f64 = 120_000.0;

/// Human-readable scale regimes shown by the HUD.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum ScaleRegime {
    AtmosphericSurface,
    PlanetaryOrbit,
    StarSystem,
    GalacticSector,
}

impl ScaleRegime {
    pub fn label(self) -> &'static str {
        match self {
            Self::AtmosphericSurface => "Atmospheric Surface",
            Self::PlanetaryOrbit => "Planetary Orbit",
            Self::StarSystem => "Star System",
            Self::GalacticSector => "Galactic Sector",
        }
    }
}

/// Physical radius in AU from a body radius in kilometres.
#[inline]
pub fn planet_physical_radius_au(radius_km: f64) -> f64 {
    radius_km / KM_PER_AU
}

/// Deliberately exaggerated visual radius in system AU units so moons and rings
/// read at cinematic proportions. This is the only visual-radius formula used by
/// the renderer and telemetry.
#[inline]
pub fn planet_visual_radius_au(radius_km: f64) -> f64 {
    (radius_km / 6_371.0).powf(0.45) * 0.022
}

/// Minimum rendered center separation for a tight moon, as a multiple of the sum of
/// the parent and moon visual radii.
///
/// A physical moon orbit can be far smaller than the stylized visual spheres (for
/// example Titanis's ~0.00615 AU orbit vs. Hyperion's ~0.0535 AU visual radius), which
/// would otherwise place the moon and its camera inside the parent's rendered volume.
/// Rendering therefore scales only the parent-relative orbital offset radially so the
/// moon clears both visual spheres with intentional framing margin. The chosen factor
/// preserves the prior Hyperion/Titanis visual framing (~4.1 parent visual radii).
pub const VISUAL_MOON_CLEARANCE_FACTOR: f64 = 3.0;

/// Radial visual-orbit scale for a moon whose physical orbit lies inside the combined
/// parent + moon visual radii. Returns `1.0` for orbits that already clear both visual
/// spheres, so unrelated bodies keep their physical orbital offsets unchanged.
pub fn visual_orbit_scale_for_moon(
    physical_semi_major_axis_au: f64,
    parent_radius_km: f64,
    body_radius_km: f64,
) -> f64 {
    if !physical_semi_major_axis_au.is_finite() || physical_semi_major_axis_au <= 0.0 {
        return 1.0;
    }
    let combined_visual_radii =
        planet_visual_radius_au(parent_radius_km) + planet_visual_radius_au(body_radius_km);
    let minimum_visual_orbit = combined_visual_radii * VISUAL_MOON_CLEARANCE_FACTOR;
    (minimum_visual_orbit / physical_semi_major_axis_au).max(1.0)
}

/// Visual-orbit scale for one body in a system (`1.0` for planets and clearing moons).
pub fn visual_orbit_scale_for_body(system: &StarSystem, body_index: usize) -> f64 {
    let Some(body) = system.planets.get(body_index) else {
        return 1.0;
    };
    let Some(parent_idx) = body.parent_index else {
        return 1.0;
    };
    let Some(parent) = system.planets.get(parent_idx) else {
        return 1.0;
    };
    visual_orbit_scale_for_moon(
        body.orbit.semi_major_axis_au,
        parent.radius_km,
        body.radius_km,
    )
}

/// Rendered body positions in the system AU frame: physical heliocentric positions with
/// tight moons' parent-relative offsets radially scaled by
/// [`visual_orbit_scale_for_body`]. Physical positions remain available via
/// `StarSystem::body_positions_au` for telemetry and orbital validation.
pub fn visual_body_positions_au(system: &StarSystem, sim_time: f64) -> Vec<DVec3> {
    let mut positions = Vec::new();
    visual_body_positions_au_into(system, sim_time, &mut positions);
    positions
}

/// Reusable-buffer variant of [`visual_body_positions_au`] for per-frame render loops.
pub(crate) fn visual_body_positions_au_into(
    system: &StarSystem,
    sim_time: f64,
    positions: &mut Vec<DVec3>,
) {
    positions.clear();
    positions.resize(system.planets.len(), DVec3::ZERO);
    for (idx, body) in system.planets.iter().enumerate() {
        let local = body.orbit.position_au(sim_time) * visual_orbit_scale_for_body(system, idx);
        positions[idx] = match body
            .parent_index
            .and_then(|parent_idx| positions.get(parent_idx))
        {
            Some(parent_position) => *parent_position + local,
            None => local,
        };
    }
}

/// Rendered heliocentric position of a single body in the system AU frame.
pub fn visual_body_position_au(system: &StarSystem, body_index: usize, sim_time: f64) -> DVec3 {
    visual_body_positions_au(system, sim_time)
        .get(body_index)
        .copied()
        .unwrap_or(DVec3::ZERO)
}

/// Sample a body's rendered orbit path relative to its parent (or host star), applying
/// the same radial visual-orbit scale as [`visual_body_positions_au`].
pub fn visual_orbit_path_au(system: &StarSystem, body_index: usize, samples: usize) -> Vec<DVec3> {
    let scale_factor = visual_orbit_scale_for_body(system, body_index);
    system
        .sample_orbit_path_au(body_index, samples)
        .into_iter()
        .map(|point| point * scale_factor)
        .collect()
}

/// Clamp an altitude to the single authoritative zoom range.
#[inline]
pub fn clamp_alt_radii(alt_radii: f64) -> f64 {
    alt_radii.clamp(MIN_ALT_RADII, MAX_ALT_RADII)
}

/// Normalized logarithmic zoom progress in `[0, 1]` from the shared altitude
/// range (`0` = surface minimum, `1` = maximum galaxy zoom).
pub fn zoom_progress(alt_radii: f64) -> f64 {
    let log_min = MIN_ALT_RADII.ln();
    let log_max = MAX_ALT_RADII.ln();
    ((clamp_alt_radii(alt_radii).ln() - log_min) / (log_max - log_min)).clamp(0.0, 1.0)
}

/// Altitude target for a UI zoom preset on a given body.
pub fn preset_alt_radii(level: u32, archetype: PlanetArchetype) -> f64 {
    match level {
        0 => {
            if archetype == PlanetArchetype::GasGiant {
                GAS_GIANT_SURFACE_PRESET_ALT_RADII
            } else {
                SURFACE_PRESET_ALT_RADII
            }
        }
        1 => ORBIT_PRESET_ALT_RADII,
        2 => SYSTEM_PRESET_ALT_RADII,
        _ => GALAXY_PRESET_ALT_RADII,
    }
}

/// System-AU distance from the host star to the galaxy-frame camera distance in
/// light-years. Monotonic and continuous for all positive distances.
pub fn galaxy_distance_ly(dist_from_star_au: f64) -> f64 {
    let excess = (dist_from_star_au - GALAXY_DISTANCE_OFFSET_AU).max(0.0);
    if excess <= 0.0 {
        0.0
    } else {
        excess.powf(GALAXY_DISTANCE_EXPONENT) * GALAXY_DISTANCE_SCALE
    }
}

/// Galaxy-frame camera position in light-years for a system-frame camera
/// position. Both passes share the same viewing direction; only the radial
/// scale changes at the documented handoff.
pub fn galaxy_camera_position_ly(
    system_galaxy_pos_ly: DVec3,
    cam_pos_au: DVec3,
    galaxy_distance_ly: f64,
) -> DVec3 {
    let cam_dir = cam_pos_au.normalize_or_zero();
    system_galaxy_pos_ly + cam_dir * galaxy_distance_ly
}

/// Shared crossfade weights for the system/galaxy handoff.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleHandoff {
    pub galaxy_alpha: f64,
    pub system_alpha: f64,
}

/// Compute the handoff crossfade at a given host-star distance in AU.
pub fn handoff(dist_from_star_au: f64) -> ScaleHandoff {
    let galaxy_alpha = smoothstep(HANDOFF_START_AU, HANDOFF_END_AU, dist_from_star_au);
    ScaleHandoff {
        galaxy_alpha,
        system_alpha: 1.0 - galaxy_alpha,
    }
}

/// HUD regime derived from the same scale sample used by camera and renderer.
pub fn scale_regime(alt_radii: f64, dist_from_star_au: f64) -> ScaleRegime {
    if dist_from_star_au >= HANDOFF_END_AU {
        ScaleRegime::GalacticSector
    } else if alt_radii > SYSTEM_REGIME_MAX_ALT_RADII {
        ScaleRegime::StarSystem
    } else if alt_radii > ORBIT_REGIME_MAX_ALT_RADII {
        ScaleRegime::PlanetaryOrbit
    } else {
        ScaleRegime::AtmosphericSurface
    }
}

/// Complete scale conversion result shared by camera, renderer, and telemetry.
#[derive(Clone, Copy, Debug)]
pub struct ScaleSample {
    /// Camera altitude above the focused body's reference radius, in planet radii.
    pub alt_radii: f64,
    /// Camera position in the host-star system frame (AU).
    pub cam_pos_au: DVec3,
    /// Distance from the host star to the camera (AU).
    pub dist_from_star_au: f64,
    /// Camera distance in the galaxy frame (light-years).
    pub galaxy_distance_ly: f64,
    /// Camera position in the galaxy frame (light-years).
    pub galaxy_cam_ly: DVec3,
    /// Galaxy pass blend weight (`0` at handoff start, `1` at handoff end).
    pub galaxy_alpha: f64,
    /// System pass blend weight (`1 - galaxy_alpha`).
    pub system_alpha: f64,
    /// HUD scale regime for this sample.
    pub regime: ScaleRegime,
}

impl ScaleSample {
    /// Single conversion path from focused-body camera coordinates to system-AU
    /// and galaxy-light-year render/telemetry state.
    pub fn derive(
        focused_planet_radius_km: f64,
        focused_planet_pos_au: DVec3,
        system_galaxy_pos_ly: DVec3,
        cam_rel_planet_radii: DVec3,
    ) -> Self {
        let physical_radius_au = planet_physical_radius_au(focused_planet_radius_km);
        let visual_radius_au = planet_visual_radius_au(focused_planet_radius_km);
        debug_assert!(visual_radius_au > physical_radius_au);
        let cam_pos_au = focused_planet_pos_au + cam_rel_planet_radii * visual_radius_au;
        let dist_from_star_au = cam_pos_au.length();
        let galaxy_distance_ly = galaxy_distance_ly(dist_from_star_au);
        let galaxy_cam_ly =
            galaxy_camera_position_ly(system_galaxy_pos_ly, cam_pos_au, galaxy_distance_ly);
        let handoff = handoff(dist_from_star_au);
        let alt_radii = (cam_rel_planet_radii.length() - 1.0).max(0.0);
        let regime = scale_regime(alt_radii, dist_from_star_au);

        Self {
            alt_radii,
            cam_pos_au,
            dist_from_star_au,
            galaxy_distance_ly,
            galaxy_cam_ly,
            galaxy_alpha: handoff.galaxy_alpha,
            system_alpha: handoff.system_alpha,
            regime,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::universe::GalaxyUniverse;
    use crate::test_universe;

    fn assert_close(actual: f64, expected: f64, eps: f64) {
        assert!(
            (actual - expected).abs() <= eps,
            "expected {actual} within {eps} of {expected}"
        );
    }

    #[test]
    fn unit_frames_convert_consistently() {
        assert_close(planet_physical_radius_au(KM_PER_AU), 1.0, 1e-12);
        assert_close(AU_PER_LIGHT_YEAR * LIGHT_YEARS_PER_AU, 1.0, 1e-12);
        // One light-year is about 63,241 AU, and one AU is ~1.58e-5 ly.
        assert!((AU_PER_LIGHT_YEAR - 63_241.0).abs() < 1.0);
        assert_close(LIGHT_YEARS_PER_AU, 1.0 / 63_241.077_084_266_28, 1e-15);
    }

    #[test]
    fn visual_radius_is_deliberately_inflated_relative_to_physical_radius() {
        let earth_physical = planet_physical_radius_au(6_371.0);
        let earth_visual = planet_visual_radius_au(6_371.0);
        assert_close(earth_visual, 0.022, 1e-15);
        assert!(
            earth_visual > earth_physical * 100.0,
            "visual radius should be a clear cinematic exaggeration"
        );

        let universe = test_universe();
        for sys in &universe.systems {
            for planet in &sys.planets {
                assert!(planet_visual_radius_au(planet.radius_km) > 0.0);
                assert!(
                    planet_visual_radius_au(planet.radius_km)
                        > planet_physical_radius_au(planet.radius_km)
                );
            }
        }
    }

    #[test]
    fn zoom_range_clamps_progress_and_is_monotonic() {
        assert_close(zoom_progress(0.0), 0.0, 1e-15);
        assert_close(zoom_progress(MIN_ALT_RADII), 0.0, 1e-15);
        assert_close(zoom_progress(MAX_ALT_RADII), 1.0, 1e-15);
        assert_close(zoom_progress(1e12), 1.0, 1e-15);

        let mut previous = 0.0;
        for i in 0..=200 {
            let t = i as f64 / 200.0;
            let alt = MIN_ALT_RADII * (MAX_ALT_RADII / MIN_ALT_RADII).powf(t);
            let progress = zoom_progress(alt);
            assert!((0.0..=1.0).contains(&progress));
            assert!(progress + 1e-12 >= previous, "progress must be monotonic");
            previous = progress;
        }
        assert_close(clamp_alt_radii(-5.0), MIN_ALT_RADII, 1e-15);
        assert_close(clamp_alt_radii(1e12), MAX_ALT_RADII, 1e-15);
    }

    #[test]
    fn preset_altitudes_reach_their_documented_regimes() {
        let universe = test_universe();
        let terran = &universe.systems[0].planets[1];
        let gas_giant = &universe.systems[0].planets[4];

        assert_close(
            preset_alt_radii(0, terran.archetype),
            SURFACE_PRESET_ALT_RADII,
            1e-15,
        );
        assert_close(
            preset_alt_radii(0, gas_giant.archetype),
            GAS_GIANT_SURFACE_PRESET_ALT_RADII,
            1e-15,
        );
        assert_close(
            preset_alt_radii(1, terran.archetype),
            ORBIT_PRESET_ALT_RADII,
            1e-15,
        );
        assert_close(
            preset_alt_radii(2, terran.archetype),
            SYSTEM_PRESET_ALT_RADII,
            1e-15,
        );
        assert_close(
            preset_alt_radii(3, terran.archetype),
            GALAXY_PRESET_ALT_RADII,
            1e-15,
        );
        assert_close(
            preset_alt_radii(42, terran.archetype),
            GALAXY_PRESET_ALT_RADII,
            1e-15,
        );

        let sample_at = |planet_index: usize,
                         planet: &crate::sim::universe::PlanetDef,
                         system: &crate::sim::universe::StarSystem,
                         alt: f64| {
            let p_pos = system.body_position_au(planet_index, 0.0);
            let dir = if p_pos.length_squared() > 0.0 {
                -p_pos.normalize()
            } else {
                DVec3::X
            };
            ScaleSample::derive(
                planet.radius_km,
                p_pos,
                system.galaxy_pos_ly,
                dir * (1.0 + alt),
            )
        };

        for sys in &universe.systems {
            for (planet_idx, planet) in sys.planets.iter().enumerate() {
                let surface = sample_at(
                    planet_idx,
                    planet,
                    sys,
                    preset_alt_radii(0, planet.archetype),
                );
                if planet.archetype == PlanetArchetype::GasGiant {
                    assert_eq!(surface.regime, ScaleRegime::PlanetaryOrbit);
                } else {
                    assert_eq!(surface.regime, ScaleRegime::AtmosphericSurface);
                }

                let orbit = sample_at(
                    planet_idx,
                    planet,
                    sys,
                    preset_alt_radii(1, planet.archetype),
                );
                assert_eq!(orbit.regime, ScaleRegime::PlanetaryOrbit);

                let system = sample_at(
                    planet_idx,
                    planet,
                    sys,
                    preset_alt_radii(2, planet.archetype),
                );
                assert_eq!(system.regime, ScaleRegime::StarSystem);

                let galaxy = sample_at(
                    planet_idx,
                    planet,
                    sys,
                    preset_alt_radii(3, planet.archetype),
                );
                assert_eq!(galaxy.regime, ScaleRegime::GalacticSector);
                assert!(galaxy.galaxy_distance_ly > 0.0);
            }
        }
    }

    #[test]
    fn readme_galaxy_reach_is_reachable_for_every_body_at_max_zoom() {
        let universe = test_universe();
        let max_sample = |planet_index: usize,
                          planet: &crate::sim::universe::PlanetDef,
                          system: &crate::sim::universe::StarSystem,
                          toward_star: bool| {
            let p_pos = system.body_position_au(planet_index, 0.0);
            let dir = if p_pos.length_squared() > 0.0 {
                if toward_star {
                    -p_pos.normalize()
                } else {
                    p_pos.normalize()
                }
            } else {
                DVec3::X
            };
            ScaleSample::derive(
                planet.radius_km,
                p_pos,
                system.galaxy_pos_ly,
                dir * (1.0 + MAX_ALT_RADII),
            )
        };

        for sys in &universe.systems {
            for (planet_idx, planet) in sys.planets.iter().enumerate() {
                for toward_star in [true, false] {
                    let sample = max_sample(planet_idx, planet, sys, toward_star);
                    assert!(
                        sample.galaxy_distance_ly >= README_GALAXY_REACH_LY,
                        "{} / {} only reaches {:.0} ly at max zoom (toward_star={toward_star})",
                        sys.name,
                        planet.name,
                        sample.galaxy_distance_ly
                    );
                    assert_eq!(sample.regime, ScaleRegime::GalacticSector);
                    assert_close(sample.galaxy_alpha, 1.0, 1e-15);
                    assert_close(sample.system_alpha, 0.0, 1e-15);
                }
            }
        }
    }

    #[test]
    fn handoff_is_monotonic_continuous_and_weighted_without_visible_jump() {
        let at_start = handoff(HANDOFF_START_AU);
        assert_close(at_start.galaxy_alpha, 0.0, 1e-15);
        assert_close(at_start.system_alpha, 1.0, 1e-15);
        let at_end = handoff(HANDOFF_END_AU);
        assert_close(at_end.galaxy_alpha, 1.0, 1e-15);
        assert_close(at_end.system_alpha, 0.0, 1e-15);
        assert_close(
            handoff(0.5 * (HANDOFF_START_AU + HANDOFF_END_AU)).galaxy_alpha,
            0.5,
            1e-15,
        );
        assert_close(handoff(0.0).galaxy_alpha, 0.0, 1e-15);
        assert_close(handoff(1e6).galaxy_alpha, 1.0, 1e-15);

        let mut previous_alpha = 0.0;
        let mut previous_ly = 0.0;
        for i in 0..=1000 {
            let dist = i as f64 * 0.2;
            let h = handoff(dist);
            assert!(h.galaxy_alpha + 1e-12 >= previous_alpha);
            assert_close(h.galaxy_alpha + h.system_alpha, 1.0, 1e-12);
            previous_alpha = h.galaxy_alpha;

            let ly = galaxy_distance_ly(dist);
            assert!(ly + 1e-9 >= previous_ly);
            previous_ly = ly;
        }

        // Galaxy camera position and direction are continuous across the handoff;
        // only the pass weights change, and the outgoing/incoming pass is zero at
        // its own coordinate-frame boundary.
        let system_pos = DVec3::new(19_800.0, 140.0, 14_200.0);
        let before = galaxy_camera_position_ly(
            system_pos,
            DVec3::new(4.499, 0.0, 0.0),
            galaxy_distance_ly(4.499),
        );
        let after = galaxy_camera_position_ly(
            system_pos,
            DVec3::new(4.501, 0.0, 0.0),
            galaxy_distance_ly(4.501),
        );
        assert!((after - before).length() < 0.02);
        assert_eq!(handoff(4.499).galaxy_alpha, 0.0);
        assert!(handoff(4.501).galaxy_alpha > 0.0);
    }

    #[test]
    fn sample_crosses_handoff_boundaries_without_alpha_or_position_jumps() {
        let system_pos = DVec3::new(19_800.0, 140.0, 14_200.0);
        let radius_km = 6_371.0;
        let visual_radius_au = planet_visual_radius_au(radius_km);
        let sample_at = |dist_au: f64| {
            let cam_rel = DVec3::new(dist_au / visual_radius_au, 0.0, 0.0);
            ScaleSample::derive(radius_km, DVec3::ZERO, system_pos, cam_rel)
        };

        let start_before = sample_at(HANDOFF_START_AU - 0.001);
        let start_after = sample_at(HANDOFF_START_AU + 0.001);
        assert_eq!(start_before.galaxy_alpha, 0.0);
        assert_close(start_before.system_alpha, 1.0, 1e-15);
        assert!(start_after.galaxy_alpha > 0.0 && start_after.galaxy_alpha < 1e-4);
        assert!(start_after.system_alpha > 0.9999);
        assert!(
            (start_after.galaxy_cam_ly - start_before.galaxy_cam_ly).length() < 0.02,
            "galaxy camera should move continuously into the handoff"
        );

        let end_before = sample_at(HANDOFF_END_AU - 0.001);
        let end_after = sample_at(HANDOFF_END_AU + 0.001);
        assert!(end_before.system_alpha > 0.0 && end_before.system_alpha < 1e-4);
        assert_eq!(end_after.system_alpha, 0.0);
        assert_close(end_after.galaxy_alpha, 1.0, 1e-15);
        assert!(
            (end_after.galaxy_cam_ly - end_before.galaxy_cam_ly).length() < 2.0,
            "galaxy camera should move continuously out of the handoff"
        );
        assert_eq!(end_before.regime, ScaleRegime::StarSystem);
        assert_eq!(end_after.regime, ScaleRegime::GalacticSector);
    }

    #[test]
    fn derive_produces_consistent_render_and_telemetry_distances() {
        let universe: &GalaxyUniverse = test_universe();
        let sys = &universe.systems[0];
        let planet = &sys.planets[1];
        let p_pos = sys.body_position_au(1, 0.0);
        let cam_rel = DVec3::new(0.8, 0.4, 0.2) * 3.0;
        let sample = ScaleSample::derive(planet.radius_km, p_pos, sys.galaxy_pos_ly, cam_rel);

        let expected_visual = planet_visual_radius_au(planet.radius_km);
        let expected_physical = planet.radius_km / KM_PER_AU;
        let expected_cam = p_pos + cam_rel * expected_visual;
        let expected_dist = expected_cam.length();
        let expected_ly = galaxy_distance_ly(expected_dist);
        let expected_dir = expected_cam.normalize();
        let expected_galaxy_cam = sys.galaxy_pos_ly + expected_dir * expected_ly;

        assert_close(
            planet_visual_radius_au(planet.radius_km),
            expected_visual,
            1e-15,
        );
        assert_close(
            planet_physical_radius_au(planet.radius_km),
            expected_physical,
            1e-15,
        );
        assert!((sample.cam_pos_au - expected_cam).length() < 1e-12);
        assert_close(sample.dist_from_star_au, expected_dist, 1e-12);
        assert_close(sample.galaxy_distance_ly, expected_ly, 1e-9);
        assert!((sample.galaxy_cam_ly - expected_galaxy_cam).length() < 1e-9);
        assert_close(sample.alt_radii, (cam_rel.length() - 1.0).max(0.0), 1e-12);
        assert_close(sample.galaxy_alpha + sample.system_alpha, 1.0, 1e-15);
    }

    #[test]
    fn tight_moons_get_visual_orbit_clearance_while_planets_stay_physical() {
        let universe = test_universe();
        let system = &universe.systems[0];
        let hyperion = &system.planets[4];
        let titanis = &system.planets[5];
        assert_eq!(titanis.parent_index, Some(4));

        let parent_visual = planet_visual_radius_au(hyperion.radius_km);
        let moon_visual = planet_visual_radius_au(titanis.radius_km);
        let physical_orbit = titanis.orbit.semi_major_axis_au;
        assert!(
            physical_orbit < parent_visual,
            "Titanis physical orbit should be inside Hyperion's visual sphere for this regression"
        );

        let scale_factor =
            visual_orbit_scale_for_moon(physical_orbit, hyperion.radius_km, titanis.radius_km);
        assert!(scale_factor > 1.0);
        assert_eq!(visual_orbit_scale_for_body(system, 5), scale_factor);
        let rendered_separation = physical_orbit * scale_factor;
        assert!(rendered_separation > parent_visual + moon_visual);
        assert_close(
            rendered_separation,
            (parent_visual + moon_visual) * VISUAL_MOON_CLEARANCE_FACTOR,
            1e-12,
        );
        assert_eq!(
            visual_orbit_scale_for_moon(1.0, hyperion.radius_km, titanis.radius_km),
            1.0,
            "a moon whose physical orbit already clears the visual spheres stays unscaled"
        );

        for (sys_idx, sys) in universe.systems.iter().enumerate() {
            for (body_idx, body) in sys.planets.iter().enumerate() {
                if body.parent_index.is_none() {
                    assert_eq!(
                        visual_orbit_scale_for_body(sys, body_idx),
                        1.0,
                        "unrelated planet {} in system {sys_idx} should keep its physical orbit",
                        body.name
                    );
                    assert!(
                        (visual_body_position_au(sys, body_idx, 3.25)
                            - sys.body_position_au(body_idx, 3.25))
                        .length()
                            < 1e-12
                    );
                }
            }
        }
    }

    #[test]
    fn visual_body_positions_and_paths_agree_with_scaled_orbital_model() {
        let universe = test_universe();
        const SAMPLES: usize = 128;

        for system in &universe.systems {
            let physical_positions = system.body_positions_au(5.0);
            let visual_positions = visual_body_positions_au(system, 5.0);
            assert!(visual_positions.iter().all(|p| p.is_finite()));

            for (idx, body) in system.planets.iter().enumerate() {
                let scale_factor = visual_orbit_scale_for_body(system, idx);
                let path = visual_orbit_path_au(system, idx, SAMPLES);
                let physical_path = system.sample_orbit_path_au(idx, SAMPLES);
                assert_eq!(path.len(), SAMPLES);
                for (visual_point, physical_point) in path.iter().zip(&physical_path) {
                    assert!((*visual_point - *physical_point * scale_factor).length() < 1e-12);
                }

                if let Some(parent_idx) = body.parent_index {
                    let visual_offset = visual_positions[idx] - visual_positions[parent_idx];
                    let physical_offset = physical_positions[idx] - physical_positions[parent_idx];
                    assert!(
                        (visual_offset.length() - physical_offset.length() * scale_factor).abs()
                            < 1e-12
                    );
                    let parent_visual =
                        planet_visual_radius_au(system.planets[parent_idx].radius_km);
                    let body_visual = planet_visual_radius_au(body.radius_km);
                    assert!(
                        visual_offset.length() > parent_visual + body_visual,
                        "{} should render outside its parent's visual sphere",
                        body.name
                    );

                    let sample_idx = SAMPLES / 4;
                    let mean_anomaly = (sample_idx as f64 / SAMPLES as f64) * std::f64::consts::TAU;
                    let t = (mean_anomaly - body.orbit.mean_anomaly_epoch_rad)
                        / body.orbit.mean_motion_rad_per_s;
                    let at_t = visual_body_positions_au(system, t);
                    let local_at_t = at_t[idx] - at_t[parent_idx];
                    assert!((local_at_t - path[sample_idx]).length() < 1e-9);
                } else {
                    assert_eq!(scale_factor, 1.0);
                    assert!((visual_positions[idx] - physical_positions[idx]).length() < 1e-12);
                    assert!(
                        (visual_body_position_au(system, idx, 5.0) - visual_positions[idx])
                            .length()
                            < 1e-12
                    );
                }
            }
        }
    }
}
