//! Cinematic scene director and deterministic choreography sampling.

use glam::DVec3;

use crate::content::scenes::CinematicScene;
use crate::sim::math::smoothstep;
use crate::sim::scale;
use crate::sim::terrain::surface_radius_norm;
use crate::sim::transform::planet_rotation_mat3_d;
use crate::sim::universe::{GALAXY_STAR_COUNT, GalaxyUniverse};

use super::clearance::spherical_dir;
use super::{CameraController, CameraMode};

impl CameraController {
    pub fn start_cinematic(&mut self, scene: CinematicScene) {
        self.mode = CameraMode::Cinematic;
        self.warp = None;
        self.reset_velocity_estimator();
        self.cinematic_scene = scene;
        self.cinematic_time = 0.0;
        self.cinematic_caption = scene.label().to_string();

        match scene {
            CinematicScene::GrandOdyssey => {
                self.system_index = 0;
                self.planet_index = 1; // Aurelia Prime
                self.alt_radii = scale::GRAND_ODYSSEY_START_ALT_RADII;
                self.target_alt_radii = scale::GRAND_ODYSSEY_START_ALT_RADII;
            }
            CinematicScene::AureliaCanyon => {
                self.system_index = 0;
                self.planet_index = 1;
            }
            CinematicScene::BorealisRings => {
                self.system_index = 0;
                self.planet_index = 3;
            }
            CinematicScene::PyrosMagma => {
                self.system_index = 0;
                self.planet_index = 0;
            }
            CinematicScene::TitanisMoonrise => {
                self.system_index = 0;
                self.planet_index = 5;
            }
            CinematicScene::VesperaBiolum => {
                self.system_index = 1;
                self.planet_index = 0;
            }
            CinematicScene::GalaxyPanorama => {
                self.system_index = 0;
                self.planet_index = 1;
            }
        }
    }
    pub(super) fn update_cinematic(&mut self, dt: f64, universe: &GalaxyUniverse) {
        self.sample_cinematic_at(self.cinematic_time + dt, universe);
    }
    /// Deterministically sample the active cinematic scene at director time `time` (seconds).
    ///
    /// The pose is a pure function of `(scene, time, world sim_time)` — no frame-history state or
    /// delta-dependent filters — so different frame rates/substep divisions produce the same pose
    /// for the same elapsed director time. Useful for deterministic tests and replay verification.
    pub fn sample_cinematic_at(&mut self, time: f64, universe: &GalaxyUniverse) {
        self.cinematic_time = time;
        self.sample_cinematic_pose(universe);
    }
    fn sample_cinematic_pose(&mut self, universe: &GalaxyUniverse) {
        let t = self.cinematic_time;

        match self.cinematic_scene {
            CinematicScene::GrandOdyssey => self.eval_grand_odyssey(t, universe),
            CinematicScene::AureliaCanyon => {
                self.system_index = 0;
                self.planet_index = 1;
                self.cinematic_caption =
                    "Aurelia Prime · Skimming sunlit Alpine ridges & coastal fjords".into();
                self.eval_surface_flyover(universe, t, 0.0052, 0.16, 0.016, 0.032, -0.15);
            }
            CinematicScene::BorealisRings => {
                self.system_index = 0;
                self.planet_index = 3;
                self.cinematic_caption =
                    "Borealis IX · Gliding over sapphire ice ridges beneath planetary rings".into();
                self.eval_ringed_surface_flyover(universe, t);
            }
            CinematicScene::PyrosMagma => {
                self.system_index = 0;
                self.planet_index = 0;
                self.cinematic_caption =
                    "Pyros IV · Banking through volcanic ash over glowing magma fissures".into();
                self.eval_surface_flyover(universe, t, 0.0055, 0.06, 0.017, 0.035, -0.17);
            }
            CinematicScene::TitanisMoonrise => {
                self.system_index = 0;
                self.planet_index = 5;
                self.cinematic_caption =
                    "Titanis · Cratered horizon skim with giant ringed Hyperion towering overhead"
                        .into();
                self.eval_moonrise_flyover(universe, t);
            }
            CinematicScene::VesperaBiolum => {
                self.system_index = 1;
                self.planet_index = 0;
                self.cinematic_caption =
                    "Vespera II · Crossing the violet dusk terminator into glowing bio-valleys"
                        .into();
                self.eval_surface_flyover(universe, t, 0.0054, -0.05, 0.016, 0.030, -0.15);
            }
            CinematicScene::GalaxyPanorama => {
                self.system_index = 0;
                self.planet_index = 1;
                self.cinematic_caption = format!(
                    "Barred Spiral Galaxy · {GALAXY_STAR_COUNT} procedural stars & ionized H-II star-forming arms"
                );
                let alt = scale::GALAXY_PANORAMA_BASE_ALT_RADII
                    + (t * 0.12).sin() * scale::GALAXY_PANORAMA_SWING_ALT_RADII;
                let yaw = t * 0.065 + 0.5;
                let pitch = 0.52 + (t * 0.18).sin() * 0.22;
                let dir = spherical_dir(yaw, pitch);
                self.alt_radii = alt;
                self.apply_spherical_pose(dir, 1.0 + alt, 0.0, 0.0);
            }
        }
    }
    /// Choreographed flagship sequence:
    /// 0–9s: Spiral Galaxy sweep -> 9–20s: Continuous plunge into Helios Prime & Aurelia orbit ->
    /// 20–28s: Atmospheric entry & cloud deck plunge -> 28–52s: Aurelia sunset canyon flyover ->
    /// 52–72s: Borealis IX ring-shadow skim -> 72–90s: Pyros IV magma run ->
    /// 90–108s: Titanis moonrise under Hyperion -> 108–126s: Vespera II bioluminescent dusk -> loop!
    fn eval_grand_odyssey(&mut self, t_total: f64, universe: &GalaxyUniverse) {
        let cycle = t_total % 126.0;

        if cycle < 9.0 {
            self.system_index = 0;
            self.planet_index = 1;
            let u = cycle / 9.0;
            self.cinematic_caption = "Grand Odyssey · Sweeping across the Spiral Galaxy".into();
            let alt = (scale::GRAND_ODYSSEY_GALAXY_HIGH_ALT_RADII.ln() * (1.0 - u)
                + scale::GRAND_ODYSSEY_GALAXY_LOW_ALT_RADII.ln() * u)
                .exp();
            let yaw = 0.4 + u * 0.55;
            let pitch = 0.62 - u * 0.12;
            self.alt_radii = alt;
            self.apply_spherical_pose(spherical_dir(yaw, pitch), 1.0 + alt, 0.0, 0.0);
        } else if cycle < 20.0 {
            self.system_index = 0;
            self.planet_index = 1;
            let u = smoothstep(0.0, 1.0, (cycle - 9.0) / 11.0);
            if u < 0.52 {
                self.cinematic_caption =
                    "Approaching Orion Spur · Entering Helios Prime star system".into();
            } else {
                self.cinematic_caption =
                    "Helios Prime · Closing on Aurelia Prime orbital horizon".into();
            }
            let alt = (scale::GRAND_ODYSSEY_GALAXY_LOW_ALT_RADII.ln() * (1.0 - u)
                + scale::GRAND_ODYSSEY_ORBIT_ALT_RADII.ln() * u)
                .exp();
            let sys = &universe.systems[0];
            let p_pos = sys.body_position_au(1, self.sim_time);
            let sun_dir = (-p_pos).normalize_or_zero();
            let target_yaw = sun_dir.z.atan2(sun_dir.x) + 1.05;
            let yaw = 0.95 * (1.0 - u) + target_yaw * u;
            let pitch = 0.50 * (1.0 - u) + 0.18 * u;
            self.alt_radii = alt;
            self.apply_spherical_pose(spherical_dir(yaw, pitch), 1.0 + alt, 0.0, 0.0);
        } else if cycle < 29.0 {
            // Seamless atmospheric dive from high orbit (1.65 radii) straight down into surface flyover!
            self.system_index = 0;
            self.planet_index = 1;
            let u = smoothstep(0.0, 1.0, (cycle - 20.0) / 9.0);
            self.cinematic_caption =
                "Aurelia Prime · Piercing upper atmosphere & descending through cloud deck".into();

            let fly_alt =
                (scale::GRAND_ODYSSEY_ORBIT_ALT_RADII.ln() * (1.0 - u) + 0.0052_f64.ln() * u).exp();
            let look_horizon = smoothstep(0.25, 0.95, u);
            self.eval_surface_descent_blend(universe, cycle - 20.0, fly_alt, look_horizon, 0.16);
        } else if cycle < 52.0 {
            self.system_index = 0;
            self.planet_index = 1;
            self.cinematic_caption =
                "Aurelia Prime · Low-altitude sunset ridge & archipelago flyover".into();
            self.eval_surface_flyover(universe, cycle - 20.0, 0.0052, 0.16, 0.016, 0.032, -0.15);
        } else if cycle < 72.0 {
            self.system_index = 0;
            self.planet_index = 3;
            self.cinematic_caption =
                "Borealis IX · Skimming fractured sapphire glaciers under icy rings".into();
            self.eval_ringed_surface_flyover(universe, cycle - 52.0);
        } else if cycle < 90.0 {
            self.system_index = 0;
            self.planet_index = 0;
            self.cinematic_caption =
                "Pyros IV · Banking across glowing molten lava calderas & obsidian peaks".into();
            self.eval_surface_flyover(universe, cycle - 72.0, 0.0055, 0.06, 0.017, 0.035, -0.17);
        } else if cycle < 108.0 {
            self.system_index = 0;
            self.planet_index = 5;
            self.cinematic_caption =
                "Titanis · Horizon moonrise with giant ringed Hyperion filling the sky".into();
            self.eval_moonrise_flyover(universe, cycle - 90.0);
        } else {
            self.system_index = 1;
            self.planet_index = 0;
            self.cinematic_caption =
                "Cygnus Vela / Vespera II · Twilight glide over bioluminescent alien canyons"
                    .into();
            self.eval_surface_flyover(universe, cycle - 108.0, 0.0054, -0.05, 0.016, 0.030, -0.15);
        }
    }
    /// Stateless stabilized cinema pose: uses the smooth analytic corridor envelope directly
    /// (no frame-history filter), keeping cinematic evaluation reproducible at any frame rate.
    #[allow(clippy::too_many_arguments)]
    fn apply_cinematic_pose(
        &mut self,
        dir_now: DVec3,
        raw_ground_r: f64,
        desired_r: f64,
        desired_forward: DVec3,
        desired_up: DVec3,
        min_floor_clearance: f64,
    ) {
        let radius = desired_r.max(raw_ground_r + min_floor_clearance);
        let mut forward = desired_forward.normalize_or_zero();
        if forward.length_squared() < 0.5 {
            forward = dir_now;
        }
        let mut right = forward.cross(desired_up).normalize_or_zero();
        if right.length_squared() < 0.5 {
            let fallback_up = if dir_now.y.abs() > 0.9 {
                DVec3::X
            } else {
                DVec3::Y
            };
            right = forward.cross(fallback_up).normalize_or_zero();
        }
        let up = right.cross(forward).normalize_or_zero();

        self.cam_rel_planet = dir_now * radius;
        self.cam_forward = forward;
        self.cam_up = up;
        self.cam_right = forward.cross(up).normalize_or_zero();
        self.alt_radii = scale::clamp_alt_radii(radius - 1.0);
    }
    /// Stabilized, horizon-locked cinematic flyover tracking along the golden terminator!
    #[allow(clippy::too_many_arguments)]
    fn eval_surface_flyover(
        &mut self,
        universe: &GalaxyUniverse,
        t: f64,
        clearance: f64,
        sun_bias: f64,
        angular_speed: f64,
        bank_amp: f64,
        pitch_down_rad: f64,
    ) {
        let sys = &universe.systems[self.system_index];
        let planet = &sys.planets[self.planet_index];
        let p_pos = sys.body_position_au(self.planet_index, self.sim_time);
        let sun_world = (-p_pos).normalize_or_zero();
        let rot_d = planet_rotation_mat3_d(planet, self.sim_time);

        let ref_up = if sun_world.y.abs() > 0.9 {
            DVec3::X
        } else {
            DVec3::Y
        };
        let e1 = sun_world.cross(ref_up).normalize();
        let e2 = e1.cross(sun_world).normalize();

        let track_dir = |s: f64| -> DVec3 {
            let theta = s * angular_speed + 0.85;
            let meander = (s * 0.14).sin() * 0.06;
            (e1 * theta.cos() + e2 * theta.sin() + sun_world * (sun_bias + meander)).normalize()
        };

        let dir_now = track_dir(t);
        let dir_ahead = track_dir(t + 1.5);

        // Sample a 7-point wide corridor along the flight path so the ridge-clearance envelope is velvety smooth!
        let local_now = rot_d.transpose() * dir_now;
        let r_now = surface_radius_norm(planet, local_now);
        let mut envelope_r = r_now;
        for step_idx in 1..=6 {
            let probe = track_dir(t + (step_idx as f64) * 0.45);
            let r_probe = surface_radius_norm(planet, rot_d.transpose() * probe);
            envelope_r = envelope_r.max(r_probe);
        }
        let desired_r = envelope_r + clearance;

        // Pure mathematical tangent direction on the unit sphere (ZERO high-frequency terrain pitch noise!)
        let up_radial = dir_now;
        let tangent = (dir_ahead - up_radial * dir_ahead.dot(up_radial)).normalize();
        let desired_forward =
            (tangent * pitch_down_rad.cos() + up_radial * pitch_down_rad.sin()).normalize();

        let right_base = desired_forward.cross(up_radial).normalize();
        let up_base = right_base.cross(desired_forward).normalize();
        let bank = (t * 0.14).cos() * bank_amp;
        let desired_up = (up_base * bank.cos() + right_base * bank.sin()).normalize();

        self.apply_cinematic_pose(
            dir_now,
            r_now,
            desired_r,
            desired_forward,
            desired_up,
            clearance * 0.55,
        );
    }
    /// Blends smoothly from orbital gaze down to horizon-skimming surface flyover during atmospheric entry!
    fn eval_surface_descent_blend(
        &mut self,
        universe: &GalaxyUniverse,
        t: f64,
        alt_above_terrain: f64,
        horizon_blend: f64,
        sun_bias: f64,
    ) {
        let sys = &universe.systems[self.system_index];
        let planet = &sys.planets[self.planet_index];
        let p_pos = sys.body_position_au(self.planet_index, self.sim_time);
        let sun_world = (-p_pos).normalize_or_zero();
        let rot_d = planet_rotation_mat3_d(planet, self.sim_time);

        let ref_up = if sun_world.y.abs() > 0.9 {
            DVec3::X
        } else {
            DVec3::Y
        };
        let e1 = sun_world.cross(ref_up).normalize();
        let e2 = e1.cross(sun_world).normalize();

        let track_dir = |s: f64| -> DVec3 {
            let theta = s * 0.016 + 0.85;
            let meander = (s * 0.14).sin() * 0.06;
            (e1 * theta.cos() + e2 * theta.sin() + sun_world * (sun_bias + meander)).normalize()
        };

        let dir_now = track_dir(t);
        let dir_ahead = track_dir(t + 1.5);
        let r_now = surface_radius_norm(planet, rot_d.transpose() * dir_now);

        let up_radial = dir_now;
        let tangent = (dir_ahead - up_radial * dir_ahead.dot(up_radial)).normalize();
        let flyover_fwd = (tangent * (-0.15_f64).cos() + up_radial * (-0.15_f64).sin()).normalize();
        let orbital_fwd = -up_radial;
        let desired_forward =
            (orbital_fwd * (1.0 - horizon_blend) + flyover_fwd * horizon_blend).normalize();

        let up_hint = if horizon_blend < 0.2 {
            DVec3::Y
        } else {
            (DVec3::Y * (1.0 - horizon_blend) + up_radial * horizon_blend).normalize()
        };
        let right = desired_forward.cross(up_hint).normalize_or_zero();
        let desired_up = right.cross(desired_forward).normalize_or_zero();

        self.apply_cinematic_pose(
            dir_now,
            r_now,
            r_now + alt_above_terrain,
            desired_forward,
            desired_up,
            0.003,
        );
    }
    /// Dedicated flyover for ringed worlds (like Borealis IX): flies smoothly at mid-latitude gazing toward
    /// the equatorial plane so the colossal sunlit ice rings arch right across the sky above the glaciers!
    fn eval_ringed_surface_flyover(&mut self, universe: &GalaxyUniverse, t: f64) {
        let sys = &universe.systems[self.system_index];
        let planet = &sys.planets[self.planet_index];
        let rot_d = planet_rotation_mat3_d(planet, self.sim_time);

        let local_track = |s: f64| -> DVec3 {
            let lon = s * 0.018 + 1.1;
            let lat = 0.54 + (s * 0.12).sin() * 0.04;
            DVec3::new(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin()).normalize()
        };

        let local_now = local_track(t);
        let r_now = surface_radius_norm(planet, local_now);
        let mut envelope_r = r_now;
        for step_idx in 1..=6 {
            let r_probe = surface_radius_norm(planet, local_track(t + (step_idx as f64) * 0.45));
            envelope_r = envelope_r.max(r_probe);
        }
        let clearance = 0.0052;
        let desired_r = envelope_r + clearance;

        // Smooth tangent heading slightly toward the equator so the rings span across the upper sky
        let lon_ahead = t * 0.018 + 1.1 + 0.08;
        let lat_ahead: f64 = 0.34;
        let local_ahead = DVec3::new(
            lat_ahead.cos() * lon_ahead.cos(),
            lat_ahead.sin(),
            lat_ahead.cos() * lon_ahead.sin(),
        )
        .normalize();

        let dir_now = (rot_d * local_now).normalize();
        let dir_ahead = (rot_d * local_ahead).normalize();
        let tangent = (dir_ahead - dir_now * dir_ahead.dot(dir_now)).normalize();
        let pitch_rad = -0.04_f64;
        let desired_forward = (tangent * pitch_rad.cos() + dir_now * pitch_rad.sin()).normalize();

        let right_base = desired_forward.cross(dir_now).normalize();
        let up_base = right_base.cross(desired_forward).normalize();
        let bank = (t * 0.12).cos() * 0.028;
        let desired_up = (up_base * bank.cos() + right_base * bank.sin()).normalize();

        self.apply_cinematic_pose(
            dir_now,
            r_now,
            desired_r,
            desired_forward,
            desired_up,
            clearance * 0.55,
        );
    }
    /// Special scene on moon Titanis: skims cratered horizon while keeping giant ringed Hyperion framed in the sky!
    fn eval_moonrise_flyover(&mut self, universe: &GalaxyUniverse, t: f64) {
        let sys = &universe.systems[self.system_index];
        let moon = &sys.planets[self.planet_index];
        // Use the renderer's visual-orbit frame so moonrise framing matches the drawn system.
        let moon_pos = scale::visual_body_position_au(sys, self.planet_index, self.sim_time);
        let parent_pos = moon
            .parent_index
            .map(|idx| scale::visual_body_position_au(sys, idx, self.sim_time))
            .unwrap_or(DVec3::ZERO);

        let to_giant = (parent_pos - moon_pos).normalize_or_zero();
        let ref_up = if to_giant.y.abs() > 0.9 {
            DVec3::X
        } else {
            DVec3::Y
        };
        let side = to_giant.cross(ref_up).normalize();
        let up_plane = side.cross(to_giant).normalize();

        let sweep = (t * 0.045).sin() * 0.24;
        let limb_dir = (up_plane * 0.92 + side * sweep - to_giant * 0.28).normalize();
        let rot_d = planet_rotation_mat3_d(moon, self.sim_time);
        let r_ground = surface_radius_norm(moon, rot_d.transpose() * limb_dir);
        let desired_r = r_ground + 0.014;

        let desired_forward =
            (to_giant * 0.94 + up_plane * 0.12 + side * (sweep * 0.18)).normalize();
        let right = desired_forward.cross(limb_dir).normalize();
        let desired_up = right.cross(desired_forward).normalize();

        self.apply_cinematic_pose(
            limb_dir,
            r_ground,
            desired_r,
            desired_forward,
            desired_up,
            0.008,
        );
    }
}
