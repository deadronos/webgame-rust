//! Manual camera input mapping and free-flight integration.

use glam::DVec3;

use crate::sim::math::smoothstep;
use crate::sim::scale;
use crate::sim::terrain::surface_radius_norm;
use crate::sim::transform::planet_rotation_mat3_d;
use crate::sim::universe::GalaxyUniverse;

use super::clearance::{compute_min_clearance, spherical_dir};
use super::{
    CameraController, CameraMode, ManualBlend, decompose_horizon_pitch, interpolate_pose,
    spherical_pose,
};

/// Duration of the seamless manual-takeover orientation/position blend (seconds).
const MANUAL_HANDOFF_BLEND_SECONDS: f64 = 1.0;
/// Minimum ground clearance maintained while blending a cinematic pose into manual flight.
const MANUAL_BLEND_FLOOR_CLEARANCE: f64 = 0.002;

impl CameraController {
    /// Enable/disable reduced camera motion. Enabling it immediately leaves cinematic/warp
    /// continuous motion for a seamless calm manual pose; manual flight remains available.
    pub fn set_reduce_motion(&mut self, reduce: bool) {
        self.reduce_motion = reduce;
        if reduce && self.mode != CameraMode::Manual {
            self.take_manual_control();
        }
    }
    pub fn take_manual_control(&mut self) {
        if self.mode != CameraMode::Manual {
            // Capture the exact rendered pose for the handoff blend, then sync spherical orbit
            // state from it. The camera fields themselves are not mutated here, so takeover is
            // frame-exact and the short time-based blend removes any orientation drift.
            let from_pose = self.capture_pose();
            let raw_len = self.cam_rel_planet.length();
            let raw_dir = self.cam_rel_planet.normalize_or_zero();
            let dir = if raw_dir.length_squared() < 1e-12 {
                DVec3::Z
            } else {
                raw_dir
            };
            let r = raw_len.max(1.0 + scale::MIN_ALT_RADII);
            self.alt_radii = scale::clamp_alt_radii(r - 1.0);
            self.target_alt_radii = self.alt_radii;
            self.pitch = dir.y.clamp(-0.999, 0.999).asin();
            self.target_pitch = self.pitch;
            self.yaw = dir.z.atan2(dir.x);
            self.target_yaw = self.yaw;
            let horizon_pitch = decompose_horizon_pitch(dir, self.cam_forward);
            self.horizon_pitch = horizon_pitch;
            self.target_horizon_pitch = horizon_pitch;
            self.roll = 0.0;
            self.mode = CameraMode::Manual;
            self.warp = None;
            self.manual_blend = Some(ManualBlend {
                from: from_pose,
                elapsed: 0.0,
                duration: MANUAL_HANDOFF_BLEND_SECONDS,
            });
            self.reset_velocity_estimator();
        }
    }
    pub fn on_pointer_drag(&mut self, dx: f64, dy: f64, right_button: bool) {
        self.take_manual_control();
        if right_button {
            // Pitch horizon look angle when skimming over surfaces
            self.target_horizon_pitch =
                (self.target_horizon_pitch - dy * 0.0045).clamp(-0.15, 1.48);
            self.target_yaw += dx * 0.003;
            return;
        }
        // Adapt angular sensitivity smoothly so dragging near a planet surface glides over continents smoothly
        let scale = (self.alt_radii / (self.alt_radii + 0.35)).clamp(0.012, 1.0);
        self.target_yaw += dx * 0.0052 * scale;
        self.target_pitch = (self.target_pitch + dy * 0.0048 * scale).clamp(-1.48, 1.48);
    }
    pub fn on_wheel(&mut self, delta_y: f64) {
        self.take_manual_control();
        // Pure logarithmic zoom: smooth & constant perceptual speed across 7 orders of magnitude!
        let factor = (delta_y * 0.00145).clamp(-0.45, 0.45).exp();
        self.target_alt_radii = scale::clamp_alt_radii(self.target_alt_radii * factor);
    }
    pub fn set_key(&mut self, bit: u32, down: bool) {
        if down {
            self.key_mask |= bit;
            if self.mode == CameraMode::Cinematic || self.mode == CameraMode::Warp {
                self.take_manual_control();
            }
        } else {
            self.key_mask &= !bit;
        }
    }
    /// Pause/resume world time while clearing any stale velocity sample immediately.
    pub fn set_paused(&mut self, paused: bool) {
        if self.paused != paused {
            self.paused = paused;
            self.reset_velocity_estimator();
        }
    }
    pub(super) fn update_manual(&mut self, dt: f64, universe: &GalaxyUniverse) {
        let planet = &universe.systems[self.system_index].planets[self.planet_index];

        // WASD / QE keyboard navigation (speed scales smoothly with altitude!)
        let boost = if (self.key_mask & 64) != 0 { 2.8 } else { 1.0 };
        let surface_ang_speed = (self.alt_radii * 0.55).clamp(0.008, 1.35) * boost;

        if (self.key_mask & 1) != 0 {
            // W: zoom in / move forward
            self.target_alt_radii =
                scale::clamp_alt_radii(self.target_alt_radii * (-1.35 * boost * dt).exp());
        }
        if (self.key_mask & 2) != 0 {
            // S: zoom out / pull back
            self.target_alt_radii =
                scale::clamp_alt_radii(self.target_alt_radii * (1.35 * boost * dt).exp());
        }
        if (self.key_mask & 4) != 0 {
            // A: glide left
            self.target_yaw -= surface_ang_speed * dt;
        }
        if (self.key_mask & 8) != 0 {
            // D: glide right
            self.target_yaw += surface_ang_speed * dt;
        }
        if (self.key_mask & 16) != 0 {
            // Q: glide south / pitch down
            self.target_pitch =
                (self.target_pitch - surface_ang_speed * 0.7 * dt).clamp(-1.48, 1.48);
        }
        if (self.key_mask & 32) != 0 {
            // E: glide north / pitch up
            self.target_pitch =
                (self.target_pitch + surface_ang_speed * 0.7 * dt).clamp(-1.48, 1.48);
        }

        let smooth = 1.0 - (-9.5 * dt).exp();
        // Interpolate altitude in log space for butter-smooth zoom deceleration!
        let log_cur = scale::clamp_alt_radii(self.alt_radii).ln();
        let log_tgt = scale::clamp_alt_radii(self.target_alt_radii).ln();
        self.alt_radii = scale::clamp_alt_radii((log_cur + (log_tgt - log_cur) * smooth).exp());
        self.yaw += (self.target_yaw - self.yaw) * smooth;
        self.pitch += (self.target_pitch - self.pitch) * smooth;

        // Auto-tilt camera smoothly toward the horizon as you descend near a planet's surface!
        // Reduced-motion manual flight keeps the horizon stable unless the user explicitly tilts it.
        let auto_horizon = if self.reduce_motion {
            0.0
        } else {
            (1.0 - smoothstep(
                scale::AUTO_HORIZON_START_ALT_RADII,
                scale::AUTO_HORIZON_FULL_ALT_RADII,
                self.alt_radii,
            )) * 1.18
        };
        let desired_horizon = (auto_horizon + self.target_horizon_pitch).clamp(-0.15, 1.45);
        self.horizon_pitch += (desired_horizon - self.horizon_pitch) * smooth;
        self.roll += (0.0 - self.roll) * smooth;

        // Smooth terrain-following clearance so manual low-altitude flight glides rather than bumps
        let dir = spherical_dir(self.yaw, self.pitch);
        let min_alt = compute_min_clearance(planet, self.sim_time, dir);
        if self.alt_radii < min_alt {
            let lift = 1.0 - (-8.0 * dt).exp();
            self.alt_radii += (min_alt - self.alt_radii) * lift;
            self.alt_radii = self.alt_radii.max(min_alt - 0.0014);
            self.target_alt_radii = self.target_alt_radii.max(min_alt);
        }

        let manual_pose = spherical_pose(dir, 1.0 + self.alt_radii, self.horizon_pitch, self.roll);
        if let Some(mut blend) = self.manual_blend {
            blend.elapsed += dt;
            let progress = (blend.elapsed / blend.duration.max(1e-9)).clamp(0.0, 1.0);
            if progress >= 1.0 {
                self.manual_blend = None;
                self.set_pose_fields(manual_pose);
                self.alt_radii = scale::clamp_alt_radii((manual_pose.radius() - 1.0).max(0.0));
            } else {
                let mut blended = interpolate_pose(blend.from, manual_pose, progress, None);
                let blended_dir = blended.direction();
                let rot_d = planet_rotation_mat3_d(planet, self.sim_time);
                let ground = surface_radius_norm(planet, rot_d.transpose() * blended_dir);
                let min_radius = ground + MANUAL_BLEND_FLOOR_CLEARANCE;
                if blended.radius() < min_radius {
                    blended.cam_rel_planet = blended_dir * min_radius;
                    let right = blended
                        .cam_forward
                        .cross(blended.cam_up)
                        .normalize_or_zero();
                    blended.cam_right = right;
                }
                self.set_pose_fields(blended);
                self.alt_radii = scale::clamp_alt_radii((blended.radius() - 1.0).max(0.0));
                self.manual_blend = Some(blend);
            }
        } else {
            self.set_pose_fields(manual_pose);
            self.alt_radii = scale::clamp_alt_radii((manual_pose.radius() - 1.0).max(0.0));
        }
    }
}
