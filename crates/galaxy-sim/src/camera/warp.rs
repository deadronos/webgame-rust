//! Warp transitions and canonical scale-preset navigation.

use crate::sim::math::smoothstep;
use crate::sim::scale;
use crate::sim::universe::GalaxyUniverse;

use super::clearance::{compute_min_clearance, spherical_dir};
use super::{CameraController, CameraMode};

#[derive(Clone, Debug)]
pub(super) struct WarpState {
    pub(super) from_system: usize,
    pub(super) from_planet: usize,
    pub(super) to_system: usize,
    pub(super) to_planet: usize,
    pub(super) from_alt: f64,
    pub(super) to_alt: f64,
    pub(super) from_yaw: f64,
    pub(super) to_yaw: f64,
    pub(super) from_pitch: f64,
    pub(super) to_pitch: f64,
    pub(super) elapsed: f64,
    pub(super) duration: f64,
    pub(super) peak_alt: f64,
    pub(super) switched: bool,
}

impl CameraController {
    pub fn warp_to(
        &mut self,
        system_index: usize,
        planet_index: usize,
        dest_alt_radii: f64,
        universe: &GalaxyUniverse,
    ) {
        let sys_idx = system_index.min(universe.systems.len().saturating_sub(1));
        let p_idx = planet_index.min(universe.systems[sys_idx].planets.len().saturating_sub(1));

        self.take_manual_control();
        self.manual_blend = None;
        self.reset_velocity_estimator();

        let changing_system = sys_idx != self.system_index;
        let changing_planet = p_idx != self.planet_index;
        let from_alt = scale::clamp_alt_radii(self.alt_radii);
        let to_alt = scale::clamp_alt_radii(dest_alt_radii);

        let peak_alt = if changing_system {
            scale::SYSTEM_WARP_PEAK_ALT_RADII // Pull out into spiral galaxy view before diving into new star system!
        } else if changing_planet {
            (from_alt.max(to_alt) * scale::PLANET_WARP_PEAK_FACTOR).clamp(
                scale::PLANET_WARP_PEAK_MIN_ALT_RADII,
                scale::PLANET_WARP_PEAK_MAX_ALT_RADII,
            )
        } else {
            from_alt.max(to_alt)
        };

        let duration = if changing_system {
            6.8
        } else if changing_planet {
            3.6
        } else {
            2.4
        };

        // Pick a scenic sunlit angle for arrival
        let sys = &universe.systems[sys_idx];
        let pos_au = sys.body_position_au(p_idx, self.sim_time);
        let sun_dir = (-pos_au).normalize_or_zero();
        // Arrive ~55 degrees from sub-solar point (dramatic terminator + sunlit hemisphere)
        let arrival_yaw = sun_dir.z.atan2(sun_dir.x) + 0.92;
        let arrival_pitch = 0.24;

        self.warp = Some(WarpState {
            from_system: self.system_index,
            from_planet: self.planet_index,
            to_system: sys_idx,
            to_planet: p_idx,
            from_alt,
            to_alt,
            from_yaw: self.yaw,
            to_yaw: arrival_yaw,
            from_pitch: self.pitch,
            to_pitch: arrival_pitch,
            elapsed: 0.0,
            duration,
            peak_alt,
            switched: false,
        });
        self.mode = CameraMode::Warp;
    }
    /// Warp to a canonical scale preset on a target body.
    /// `level`: 0 = Surface Skim, 1 = Low Orbit, 2 = Star System, 3 = Spiral Galaxy.
    pub fn warp_to_preset(
        &mut self,
        system_index: usize,
        planet_index: usize,
        level: u32,
        universe: &GalaxyUniverse,
    ) {
        let sys_idx = system_index.min(universe.systems.len().saturating_sub(1));
        let p_idx = planet_index.min(universe.systems[sys_idx].planets.len().saturating_sub(1));
        let planet = &universe.systems[sys_idx].planets[p_idx];
        let dest_alt = scale::preset_alt_radii(level, planet.archetype);
        self.warp_to(sys_idx, p_idx, dest_alt, universe);
    }
    /// Preset seamless zoom levels on the currently focused body.
    /// `level`: 0 = Surface Skim, 1 = Low Orbit, 2 = Star System, 3 = Spiral Galaxy.
    pub fn zoom_to_preset(&mut self, level: u32, universe: &GalaxyUniverse) {
        self.warp_to_preset(self.system_index, self.planet_index, level, universe);
    }
    pub(super) fn update_warp(&mut self, dt: f64, universe: &GalaxyUniverse) {
        let Some(mut w) = self.warp.take() else {
            self.mode = CameraMode::Manual;
            return;
        };
        w.elapsed += dt;
        let t = (w.elapsed / w.duration).clamp(0.0, 1.0);
        let ease = smoothstep(0.0, 1.0, t);

        if w.from_system != w.to_system || w.from_planet != w.to_planet {
            // Two-leg arc: pull out smoothly to peak_alt, swap target at midpoint, dive into destination!
            if t < 0.5 {
                let u = smoothstep(0.0, 1.0, t * 2.0);
                self.alt_radii = (w.from_alt.ln() * (1.0 - u) + w.peak_alt.ln() * u).exp();
                self.yaw = w.from_yaw + u * 0.45;
                self.pitch = w.from_pitch * (1.0 - u) + 0.55 * u;
            } else {
                if !w.switched {
                    self.system_index = w.to_system;
                    self.planet_index = w.to_planet;
                    w.switched = true;
                }
                let u = smoothstep(0.0, 1.0, (t - 0.5) * 2.0);
                self.alt_radii = (w.peak_alt.ln() * (1.0 - u) + w.to_alt.ln() * u).exp();
                self.yaw = w.to_yaw - (1.0 - u) * 0.55;
                self.pitch = 0.55 * (1.0 - u) + w.to_pitch * u;
            }
        } else {
            self.alt_radii = (w.from_alt.ln() * (1.0 - ease) + w.to_alt.ln() * ease).exp();
            self.yaw = w.from_yaw + (w.to_yaw - w.from_yaw) * ease;
            self.pitch = w.from_pitch + (w.to_pitch - w.from_pitch) * ease;
        }

        let dir = spherical_dir(self.yaw, self.pitch);
        let planet = &universe.systems[self.system_index].planets[self.planet_index];
        let min_alt = compute_min_clearance(planet, self.sim_time, dir);
        self.alt_radii = self.alt_radii.max(min_alt);
        let auto_horizon =
            (1.0 - smoothstep(
                scale::AUTO_HORIZON_START_ALT_RADII,
                scale::AUTO_HORIZON_FULL_ALT_RADII,
                self.alt_radii,
            )) * 1.18;
        self.horizon_pitch = auto_horizon;
        self.apply_spherical_pose(dir, 1.0 + self.alt_radii, self.horizon_pitch, 0.0);

        if t >= 1.0 {
            self.target_alt_radii = self.alt_radii;
            self.target_yaw = self.yaw;
            self.target_pitch = self.pitch;
            self.target_horizon_pitch = 0.0;
            self.mode = CameraMode::Manual;
        } else {
            self.warp = Some(w);
        }
    }
}
