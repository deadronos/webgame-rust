//! Pure HUD telemetry formatting and velocity helpers (no WebGL dependency).

use crate::sim::bridge::{FlightMode, TelemetrySnapshot};
use crate::sim::quality::RenderQualityStatus;
use crate::sim::scale::{self, ScaleRegime, ScaleSample};
use crate::sim::terrain::surface_radius_norm;
use crate::sim::transform::planet_rotation_mat3_d;
use crate::sim::universe::GalaxyUniverse;

use super::{CameraController, CameraMode};

/// Speed of light in vacuum in km/s (`299_792_458 m/s`, exact SI definition).
pub(super) const LIGHT_SPEED_KM_S: f64 = 299_792.458;
/// Exponential smoothing rate (s^-1) for telemetry velocity. Frame-rate independent via `1 - exp(-k * dt)`.
pub(super) const VELOCITY_SMOOTHING_RATE: f64 = 9.5;

/// Convert AU/s to km/s using the authoritative [`scale::KM_PER_AU`] constant.
pub(super) fn au_per_second_to_km_s(au_per_second: f64) -> f64 {
    au_per_second * scale::KM_PER_AU
}

/// Convert km/s to a fraction of the speed of light in vacuum.
pub(super) fn speed_km_s_to_c(speed_km_s: f64) -> f64 {
    speed_km_s / LIGHT_SPEED_KM_S
}

/// Time-based exponential smoothing step (`1 - exp(-k * dt)`), independent of frame rate.
pub(super) fn smooth_speed(previous_km_s: f64, instantaneous_km_s: f64, dt: f64) -> f64 {
    let alpha = 1.0 - (-VELOCITY_SMOOTHING_RATE * dt.max(0.0)).exp();
    previous_km_s + (instantaneous_km_s - previous_km_s) * alpha
}

/// Concise HUD speed formatting. In galactic regimes fractions of `c` never round up to a floor of 1 c.
pub(super) fn format_speed_display(speed_km_s: f64, galactic_regime: bool) -> String {
    if !speed_km_s.is_finite() || speed_km_s <= 0.0 {
        return "0.0 km/s".to_string();
    }
    if galactic_regime {
        let fraction_c = speed_km_s_to_c(speed_km_s);
        if fraction_c >= 100.0 {
            format!("{fraction_c:.0} c")
        } else if fraction_c >= 10.0 {
            format!("{fraction_c:.1} c")
        } else if fraction_c >= 1.0 {
            format!("{fraction_c:.2} c")
        } else if fraction_c >= 0.01 {
            format!("{fraction_c:.3} c")
        } else if fraction_c >= 0.0001 {
            format!("{fraction_c:.4} c")
        } else {
            format!("{fraction_c:.6} c")
        }
    } else if speed_km_s >= 1_000.0 {
        format!("{:.1} Mm/s", speed_km_s / 1_000.0)
    } else {
        format!("{speed_km_s:.1} km/s")
    }
}

impl CameraController {
    #[cfg(test)]
    pub fn telemetry(
        &self,
        universe: &GalaxyUniverse,
        active_patches: usize,
        max_lod_depth: u8,
    ) -> TelemetrySnapshot {
        self.telemetry_with_render(
            universe,
            active_patches,
            max_lod_depth,
            &RenderQualityStatus::steady_default(),
        )
    }

    pub fn telemetry_with_render(
        &self,
        universe: &GalaxyUniverse,
        active_patches: usize,
        max_lod_depth: u8,
        quality: &RenderQualityStatus,
    ) -> TelemetrySnapshot {
        let sys = &universe.systems[self.system_index];
        let planet = &sys.planets[self.planet_index];
        let p_pos = sys.body_position_au(self.planet_index, self.sim_time);
        let sample = ScaleSample::derive(
            planet.radius_km,
            p_pos,
            sys.galaxy_pos_ly,
            self.cam_rel_planet,
        );

        let altitude_display = match sample.regime {
            ScaleRegime::GalacticSector => {
                let ly = sample.galaxy_distance_ly;
                if ly >= 1_000.0 {
                    format!("{:.1} kly", ly / 1_000.0)
                } else {
                    format!("{:.0} ly", ly)
                }
            }
            ScaleRegime::StarSystem => format!("{:.2} AU", sample.dist_from_star_au),
            ScaleRegime::PlanetaryOrbit => {
                let km = sample.alt_radii * planet.radius_km;
                if km >= 1_000.0 {
                    format!("{:.0} km", km)
                } else {
                    format!("{:.1} km", km)
                }
            }
            ScaleRegime::AtmosphericSurface => {
                // Compute actual height above local terrain
                let dir = self.cam_rel_planet.normalize_or_zero();
                let rot_d = planet_rotation_mat3_d(planet, self.sim_time);
                let ground_r = surface_radius_norm(planet, rot_d.transpose() * dir);
                let agl_km =
                    ((self.cam_rel_planet.length() - ground_r).max(0.0)) * planet.radius_km;
                if agl_km < 1.0 {
                    format!("{:.0} m AGL", agl_km * 1_000.0)
                } else {
                    format!("{:.1} km AGL", agl_km)
                }
            }
        };

        let speed_display = format_speed_display(
            self.camera_speed_km_s,
            sample.regime == ScaleRegime::GalacticSector,
        );

        let zoom_progress = scale::zoom_progress(sample.alt_radii);

        let mode = match self.mode {
            CameraMode::Manual => FlightMode::Manual,
            CameraMode::Warp => FlightMode::Warp,
            CameraMode::Cinematic => FlightMode::Cinematic,
        };

        TelemetrySnapshot {
            system_index: self.system_index,
            system_name: sys.name.clone(),
            sector_name: sys.sector.clone(),
            planet_index: self.planet_index,
            planet_name: planet.name.clone(),
            planet_subtitle: planet.subtitle.clone(),
            planet_archetype: planet.archetype,
            planet_archetype_label: planet.archetype.label().to_string(),
            scale_regime: sample.regime,
            scale_regime_label: sample.regime.label().to_string(),
            altitude_display,
            speed_display,
            mode,
            cinematic_id: if self.mode == CameraMode::Cinematic {
                self.cinematic_scene as i32
            } else {
                -1
            },
            selected_scene_id: self.cinematic_scene as u32,
            cinematic_caption: if self.mode == CameraMode::Cinematic {
                self.cinematic_caption.clone()
            } else if self.mode == CameraMode::Warp {
                format!("Warping to {} / {}", sys.name, planet.name)
            } else {
                format!(
                    "Free Flight · {} ({})",
                    planet.name,
                    planet.archetype.label()
                )
            },
            time_scale: self.time_scale,
            paused: self.paused,
            show_orbits: self.show_orbits,
            bloom_strength: f64::from(self.bloom_strength),
            reduce_motion: self.reduce_motion,
            quality_tier: quality.tier,
            render_scale: quality.render_scale,
            adaptive_scale: quality.adaptive_scale,
            adaptive_state: quality.adaptive_state,
            frame_time_ms: quality.frame_time_ms,
            hdr_enabled: quality.hdr_enabled,
            max_texture_size: quality.max_texture_size,
            active_patches,
            max_lod_depth,
            zoom_progress,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::quality::{AdaptiveState, QualityTier};
    use crate::test_universe;

    #[test]
    fn telemetry_carries_quality_render_scale_adaptive_and_hdr_state() {
        let universe = test_universe();
        let camera = CameraController::new();
        let status = RenderQualityStatus {
            tier: QualityTier::Performance,
            render_scale: 0.42,
            adaptive_scale: 0.68,
            adaptive_state: AdaptiveState::Throttled,
            frame_time_ms: 22.5,
            hdr_enabled: false,
            max_texture_size: 2048,
        };
        let snapshot = camera.telemetry_with_render(universe, 9, 4, &status);
        assert_eq!(snapshot.quality_tier, QualityTier::Performance);
        assert!((snapshot.render_scale - 0.42).abs() < 1e-12);
        assert!((snapshot.adaptive_scale - 0.68).abs() < 1e-12);
        assert_eq!(snapshot.adaptive_state, AdaptiveState::Throttled);
        assert!((snapshot.frame_time_ms - 22.5).abs() < 1e-12);
        assert!(!snapshot.hdr_enabled);
        assert_eq!(snapshot.max_texture_size, 2048);
        assert_eq!(snapshot.active_patches, 9);
        assert_eq!(snapshot.max_lod_depth, 4);

        let defaulted = camera.telemetry(universe, 0, 0);
        assert_eq!(defaulted.quality_tier, QualityTier::High);
        assert_eq!(defaulted.render_scale, 1.0);
        assert_eq!(defaulted.adaptive_scale, 1.0);
        assert_eq!(defaulted.adaptive_state, AdaptiveState::Steady);
        assert!(defaulted.hdr_enabled);
        assert_eq!(defaulted.max_texture_size, 2048);
    }
}
