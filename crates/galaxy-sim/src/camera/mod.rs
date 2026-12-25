//! Camera controller, input mapping, warp transitions, cinematic director, and clearance policy.
//!
//! Camera consumes neutral simulation/content data (`sim::scale`, `sim::terrain`,
//! `sim::transform`, `sim::time`, `sim::bridge`, `content::scenes`) and produces a plain
//! `sim::frame::RenderFrame`. It owns no WebGL state and never imports `render`.

use glam::{DMat3, DQuat, DVec3};

use crate::content::scenes::CinematicScene;
use crate::sim::bridge::{
    DEFAULT_BLOOM_STRENGTH, DEFAULT_PAUSED, DEFAULT_REDUCE_MOTION, DEFAULT_SHOW_ORBITS,
    DEFAULT_TIME_SCALE, clamp_time_scale,
};
use crate::sim::frame::RenderFrame;
use crate::sim::math::smoothstep;
use crate::sim::scale::{self, ScaleSample};
use crate::sim::time::{
    MAX_SUBSTEP_SECONDS, VISUAL_TIME_WRAP_SECONDS, sanitize_frame_dt, wrap_sim_time,
};
use crate::sim::universe::GalaxyUniverse;

pub mod clearance;
pub mod director;
pub mod input;
pub mod telemetry;
pub mod warp;

use telemetry::{au_per_second_to_km_s, smooth_speed};
use warp::WarpState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraMode {
    Manual,
    Warp,
    Cinematic,
}

#[derive(Clone, Copy, Debug)]
struct SpeedSample {
    reference: (usize, usize),
    world_pos_au: DVec3,
}

/// Complete camera pose in the focused body's world-aligned frame.
#[derive(Clone, Copy, Debug)]
pub(super) struct LocalPose {
    pub cam_rel_planet: DVec3,
    pub cam_forward: DVec3,
    pub cam_up: DVec3,
    pub cam_right: DVec3,
}

impl LocalPose {
    pub(super) fn radius(&self) -> f64 {
        self.cam_rel_planet.length()
    }

    pub(super) fn direction(&self) -> DVec3 {
        self.cam_rel_planet.normalize_or_zero()
    }
}

/// Local north / toward-center tangent frame for a radial direction.
pub(super) fn spherical_frame(dir: DVec3) -> (DVec3, DVec3) {
    let world_up = DVec3::Y;
    let east = world_up.cross(dir).normalize_or_zero();
    let north = if east.length_squared() < 1e-6 {
        DVec3::X
    } else {
        dir.cross(east).normalize()
    };
    (north, -dir)
}

/// Pure spherical-orbit pose builder shared by manual flight, warp, and cinematics.
pub(super) fn spherical_pose(dir: DVec3, radius: f64, horizon_pitch: f64, roll: f64) -> LocalPose {
    let mut dir = dir.normalize_or_zero();
    if dir.length_squared() < 0.5 {
        dir = DVec3::Z;
    }
    let (north, to_center) = spherical_frame(dir);
    let forward =
        (to_center * horizon_pitch.cos() + north * horizon_pitch.sin()).normalize_or_zero();
    let up_base = if horizon_pitch > 0.2 {
        let blend = smoothstep(0.2, 0.85, horizon_pitch);
        (north * (1.0 - blend) + dir * blend).normalize_or_zero()
    } else {
        north
    };
    let right_base = forward.cross(up_base).normalize_or_zero();
    let up_ortho = right_base.cross(forward).normalize_or_zero();
    let cam_up = (up_ortho * roll.cos() + right_base * roll.sin()).normalize_or_zero();
    let cam_right = forward.cross(cam_up).normalize_or_zero();
    LocalPose {
        cam_rel_planet: dir * radius,
        cam_forward: forward,
        cam_up,
        cam_right,
    }
}

/// Recover the spherical horizon pitch implied by a camera forward vector.
/// Used by manual takeover as the target manual horizon angle; the actual orientation
/// handoff is blended from the captured basis, so no snap can occur.
pub(super) fn decompose_horizon_pitch(dir: DVec3, forward: DVec3) -> f64 {
    let mut dir = dir.normalize_or_zero();
    if dir.length_squared() < 0.5 {
        dir = DVec3::Z;
    }
    let (north, to_center) = spherical_frame(dir);
    let horizon_pitch = forward.dot(north).atan2(forward.dot(to_center));
    if horizon_pitch.is_finite() {
        horizon_pitch.clamp(-0.15, 1.48)
    } else {
        0.0
    }
}

fn slerp_direction(a: DVec3, b: DVec3, alpha: f64) -> DVec3 {
    let a = a.normalize_or_zero();
    let b = b.normalize_or_zero();
    if a.length_squared() < 0.5 {
        return b;
    }
    if b.length_squared() < 0.5 {
        return a;
    }
    let dot = a.dot(b).clamp(-1.0, 1.0);
    if dot > 0.9995 {
        return (a + (b - a) * alpha).normalize_or_zero();
    }
    let (axis, theta) = if dot < -0.9995 {
        let reference = if a.x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
        (a.cross(reference).normalize_or_zero(), std::f64::consts::PI)
    } else {
        ((b - a * dot).normalize_or_zero(), dot.acos())
    };
    if axis.length_squared() < 0.5 {
        return a;
    }
    let angle = theta * alpha;
    (a * angle.cos() + axis * angle.sin()).normalize_or_zero()
}

/// Blend two local camera poses in spherical/log-radius space with optional altitude arc.
///
/// `progress` is the linear `[0, 1]` time fraction; direction and orientation use smoothstep
/// easing. When `arc_peak_alt_radii` is `Some`, the radius follows two smoothstep legs through
/// `max(endpoint_alt, peak_alt)` at the midpoint (zero radial velocity at both ends and at the
/// apex, never overshooting the peak), so cross-body focus switches happen high in the galaxy
/// pass rather than cutting through planet terrain.
pub(super) fn interpolate_pose(
    a: LocalPose,
    b: LocalPose,
    progress: f64,
    arc_peak_alt_radii: Option<f64>,
) -> LocalPose {
    if progress <= 0.0 {
        return a;
    }
    if progress >= 1.0 {
        return b;
    }
    let eased = smoothstep(0.0, 1.0, progress);
    let ra = a.radius().max(1e-9);
    let rb = b.radius().max(1e-9);
    let la = ra.ln();
    let lb = rb.ln();
    let log_r = if let Some(peak_alt) = arc_peak_alt_radii {
        let peak_log = la.max(lb).max((1.0 + peak_alt.max(0.0)).ln());
        if progress < 0.5 {
            let u = smoothstep(0.0, 1.0, progress * 2.0);
            la + (peak_log - la) * u
        } else {
            let u = smoothstep(0.0, 1.0, (progress - 0.5) * 2.0);
            peak_log + (lb - peak_log) * u
        }
    } else {
        la + (lb - la) * eased
    };
    let dir = slerp_direction(a.direction(), b.direction(), eased);
    // Interpolate the full orientation basis as a unit quaternion so large (near-antipodal)
    // handoffs, such as a banked ringed flyover entering manual authority, never flip or spin
    // through a degenerate forward/up cross product.
    let qa = DQuat::from_mat3(&DMat3::from_cols(a.cam_right, a.cam_up, -a.cam_forward));
    let qb = DQuat::from_mat3(&DMat3::from_cols(b.cam_right, b.cam_up, -b.cam_forward));
    let q = qa.slerp(qb, eased).normalize();
    let mut right = (q * DVec3::X).normalize_or_zero();
    let mut up = (q * DVec3::Y).normalize_or_zero();
    let mut forward = (-(q * DVec3::Z)).normalize_or_zero();
    if forward.length_squared() < 0.5 || up.length_squared() < 0.5 || right.length_squared() < 0.5 {
        forward = a.cam_forward;
        up = a.cam_up;
        right = forward.cross(up).normalize_or_zero();
    }
    LocalPose {
        cam_rel_planet: dir * log_r.exp(),
        cam_forward: forward,
        cam_up: up,
        cam_right: right,
    }
}

/// Short deterministic blend used when manual flight takes over from a cinematic/warp pose.
#[derive(Clone, Copy, Debug)]
struct ManualBlend {
    from: LocalPose,
    elapsed: f64,
    duration: f64,
}

/// Multi-scale `f64` camera controller + cinematic flyover director.
pub struct CameraController {
    pub mode: CameraMode,
    pub system_index: usize,
    pub planet_index: usize,

    /// Spherical orbit coordinates around the focused planet (in world-aligned space).
    /// `alt_radii` is the altitude above the reference surface (`1.0` = reference radius)
    /// in planet radii. All values share the authoritative scale range in `sim::scale`
    /// (`0.0035..50,000` radii; presets `0.012` surface / `0.85` gas giant, `2.1` orbit,
    /// `95` system, `29,000` galaxy).
    pub alt_radii: f64,
    pub target_alt_radii: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub target_yaw: f64,
    pub target_pitch: f64,
    /// Local look pitch offset (lets you pitch up toward the horizon when flying close to a surface!).
    pub horizon_pitch: f64,
    pub target_horizon_pitch: f64,
    pub roll: f64,

    /// Derived camera pose in planet-relative normalized radii & world basis vectors.
    pub cam_rel_planet: DVec3,
    pub cam_forward: DVec3,
    pub cam_up: DVec3,
    pub cam_right: DVec3,
    pub fov_y_rad: f64,

    /// Movement key bitmask: W=1, S=2, A=4, D=8, Q=16, E=32, Shift=64.
    pub key_mask: u32,
    pub show_orbits: bool,
    pub bloom_strength: f32,

    /// World/simulation clock in seconds, wrapped to `[0, SIM_TIME_WRAP_SECONDS)`.
    /// Drives orbital positions, planet rotation, terrain phase/clearance and all world shaders
    /// (clouds, ocean waves, star plasma/corona, lava, bioluminescence, gas-giant bands).
    /// `paused` freezes it; `time_scale` scales its rate.
    pub sim_time: f64,
    /// Monotonic wall/input clock in seconds. Advances with the clamped wall delta only and drives
    /// frame-to-frame input/manual camera smoothing and warp transitions. Never paused or scaled.
    pub real_time: f64,
    /// Ornament/visual clock in seconds, wrapped to `[0, VISUAL_TIME_WRAP_SECONDS)`. Drives only
    /// decorative starfield/galaxy twinkle shaders; always advances with wall time.
    pub visual_time: f64,
    pub time_scale: f64,
    pub paused: bool,
    /// When true, startup and scene launches stay in calm manual flight instead of continuously
    /// animating the cinematic director.
    pub reduce_motion: bool,

    /// Active warp or cinematic state.
    warp: Option<WarpState>,
    pub cinematic_scene: CinematicScene,
    /// Director clock in seconds for the active cinematic scene. Advances with wall time,
    /// independent of pause and time scale; camera pose is sampled deterministically from it.
    pub cinematic_time: f64,
    cinematic_caption: String,
    cinematic_entry: Option<director::CinematicEntry>,
    manual_blend: Option<ManualBlend>,
    camera_speed_km_s: f64,
    last_speed_sample: Option<SpeedSample>,
}

impl CameraController {
    pub fn new() -> Self {
        let mut ctrl = Self {
            mode: CameraMode::Cinematic,
            system_index: 0,
            planet_index: 1, // Aurelia Prime in Helios Prime
            alt_radii: 26_000.0,
            target_alt_radii: 26_000.0,
            yaw: 0.65,
            pitch: 0.58,
            target_yaw: 0.65,
            target_pitch: 0.58,
            horizon_pitch: 0.0,
            target_horizon_pitch: 0.0,
            roll: 0.0,
            cam_rel_planet: DVec3::new(0.0, 12_000.0, 24_000.0),
            cam_forward: DVec3::NEG_Z,
            cam_up: DVec3::Y,
            cam_right: DVec3::X,
            fov_y_rad: 52.0_f64.to_radians(),
            key_mask: 0,
            show_orbits: DEFAULT_SHOW_ORBITS,
            bloom_strength: DEFAULT_BLOOM_STRENGTH as f32,
            sim_time: 12.0,
            real_time: 0.0,
            visual_time: 0.0,
            time_scale: DEFAULT_TIME_SCALE,
            paused: DEFAULT_PAUSED,
            reduce_motion: DEFAULT_REDUCE_MOTION,
            warp: None,
            cinematic_scene: CinematicScene::DEFAULT,
            cinematic_time: 0.0,
            cinematic_caption: CinematicScene::DEFAULT.label().to_string(),
            cinematic_entry: None,
            manual_blend: None,
            camera_speed_km_s: 0.0,
            last_speed_sample: None,
        };
        // Start exactly on the deterministic Grand Odyssey opening pose (no synthetic entry blend
        // is needed on a fresh controller).
        ctrl.set_cinematic_pose(director::grand_odyssey_start_pose());
        ctrl
    }
    /// Deterministic stepping entrypoint used by the engine, tests and replays.
    ///
    /// Takes a wall-clock frame delta in seconds, sanitizes it with the shared `[0, 0.08]` policy
    /// (no minimum delta), advances the wall/ornament clocks, and integrates the camera/world in
    /// bounded substeps. Given the same input sequence and control state the result is reproducible.
    pub fn step(&mut self, wall_dt_raw: f64, universe: &GalaxyUniverse) {
        let wall_dt = sanitize_frame_dt(wall_dt_raw);
        if wall_dt <= 0.0 {
            if self.paused {
                self.reset_velocity_estimator();
            }
            return;
        }

        self.real_time += wall_dt;
        self.visual_time = self.real_time.rem_euclid(VISUAL_TIME_WRAP_SECONDS);

        let scale = clamp_time_scale(self.time_scale);
        let substeps = ((wall_dt / MAX_SUBSTEP_SECONDS).ceil() as usize).max(1);
        let sub_dt = wall_dt / substeps as f64;

        for _ in 0..substeps {
            if !self.paused {
                let sim_dt = sub_dt * scale;
                if sim_dt.is_finite() {
                    self.sim_time = wrap_sim_time(self.sim_time + sim_dt);
                }
            }
            match self.mode {
                CameraMode::Manual => self.update_manual(sub_dt, universe),
                CameraMode::Warp => self.update_warp(sub_dt, universe),
                CameraMode::Cinematic => {
                    if self.reduce_motion {
                        // Defensive fallback: never keep animating the director in reduced motion.
                        // Take over from the exact current pose through the standard handoff blend.
                        self.take_manual_control();
                    } else {
                        self.update_cinematic(sub_dt, universe);
                    }
                }
            }
        }

        // Sample true world-space displacement once per wall-clock frame (not per camera substep)
        // so smoothing and cross-reference resets match the wall delta exactly.
        self.update_velocity_telemetry(wall_dt, universe);
    }
    fn reset_velocity_estimator(&mut self) {
        self.camera_speed_km_s = 0.0;
        self.last_speed_sample = None;
    }
    /// Camera position in the rendered host-star system frame (AU), using the same trajectory as the
    /// renderer/scale model: visual body positions (including moon visual-orbit framing) plus the
    /// stylized visual camera-radius offset from [`ScaleSample::derive`]. This measures displayed
    /// system-AU world motion; the non-isometric galaxy light-year handoff remains display-only.
    fn camera_world_position_au(&self, universe: &GalaxyUniverse) -> DVec3 {
        let sys = &universe.systems[self.system_index];
        let planet = &sys.planets[self.planet_index];
        let focused_pos_au = scale::visual_body_positions_au(sys, self.sim_time)
            .get(self.planet_index)
            .copied()
            .unwrap_or(DVec3::ZERO);
        ScaleSample::derive(
            planet.radius_km,
            focused_pos_au,
            sys.galaxy_pos_ly,
            self.cam_rel_planet,
        )
        .cam_pos_au
    }
    fn update_velocity_telemetry(&mut self, dt: f64, universe: &GalaxyUniverse) {
        if self.paused {
            // Simulation time is frozen; report zero rather than stale or camera-only motion.
            self.reset_velocity_estimator();
            return;
        }

        let reference = (self.system_index, self.planet_index);
        let world_pos_au = self.camera_world_position_au(universe);
        if let Some(previous) = self.last_speed_sample
            && previous.reference == reference
        {
            let instantaneous_km_s =
                au_per_second_to_km_s((world_pos_au - previous.world_pos_au).length() / dt);
            self.camera_speed_km_s = smooth_speed(self.camera_speed_km_s, instantaneous_km_s, dt);
        } else {
            // First sample, reference switch (warp midpoint or cinematic cut), or resume from pause:
            // discard cross-reference displacement instead of reporting a spurious speed spike.
            self.camera_speed_km_s = 0.0;
        }
        self.last_speed_sample = Some(SpeedSample {
            reference,
            world_pos_au,
        });
    }
    fn apply_spherical_pose(&mut self, dir: DVec3, radius: f64, horizon_pitch: f64, roll: f64) {
        let pose = spherical_pose(dir, radius, horizon_pitch, roll);
        self.set_pose_fields(pose);
    }
    pub(super) fn capture_pose(&self) -> LocalPose {
        LocalPose {
            cam_rel_planet: self.cam_rel_planet,
            cam_forward: self.cam_forward,
            cam_up: self.cam_up,
            cam_right: self.cam_right,
        }
    }
    pub(super) fn set_pose_fields(&mut self, pose: LocalPose) {
        self.cam_rel_planet = pose.cam_rel_planet;
        self.cam_forward = pose.cam_forward;
        self.cam_up = pose.cam_up;
        self.cam_right = pose.cam_right;
    }
    pub(super) fn set_cinematic_pose(&mut self, pose: LocalPose) {
        self.set_pose_fields(pose);
        let alt = scale::clamp_alt_radii((pose.radius() - 1.0).max(0.0));
        self.alt_radii = alt;
        self.target_alt_radii = alt;
    }
    pub fn build_render_frame(&self, width: i32, height: i32) -> RenderFrame {
        RenderFrame {
            width,
            height,
            sim_time: self.sim_time,
            visual_time: self.visual_time,
            real_time: self.real_time,
            system_index: self.system_index,
            planet_index: self.planet_index,
            cam_rel_planet_radii: self.cam_rel_planet,
            cam_forward: self.cam_forward,
            cam_up: self.cam_up,
            cam_right: self.cam_right,
            fov_y_rad: self.fov_y_rad,
            show_orbits: self.show_orbits,
            bloom_strength: self.bloom_strength,
        }
    }
}

#[cfg(test)]
mod tests;
