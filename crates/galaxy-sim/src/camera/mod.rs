//! Camera controller, input mapping, warp transitions, cinematic director, and clearance policy.
//!
//! Camera consumes neutral simulation/content data (`sim::scale`, `sim::terrain`,
//! `sim::transform`, `sim::time`, `sim::bridge`, `content::scenes`) and produces a plain
//! `sim::frame::RenderFrame`. It owns no WebGL state and never imports `render`.

use glam::DVec3;

use crate::content::scenes::CinematicScene;
use crate::sim::bridge::{
    DEFAULT_BLOOM_STRENGTH, DEFAULT_PAUSED, DEFAULT_SHOW_ORBITS, DEFAULT_TIME_SCALE,
    clamp_time_scale,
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

    /// Active warp or cinematic state.
    warp: Option<WarpState>,
    pub cinematic_scene: CinematicScene,
    /// Director clock in seconds for the active cinematic scene. Advances with wall time,
    /// independent of pause and time scale; camera pose is sampled deterministically from it.
    pub cinematic_time: f64,
    cinematic_caption: String,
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
            warp: None,
            cinematic_scene: CinematicScene::DEFAULT,
            cinematic_time: 0.0,
            cinematic_caption: "Sweeping across the 4-arm Spiral Galaxy".to_string(),
            camera_speed_km_s: 0.0,
            last_speed_sample: None,
        };
        ctrl.start_cinematic(CinematicScene::DEFAULT);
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
                CameraMode::Cinematic => self.update_cinematic(sub_dt, universe),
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
        self.cam_rel_planet = dir * radius;
        let to_center = -dir;

        let world_up = DVec3::Y;
        let east = world_up.cross(dir).normalize_or_zero();
        let north = if east.length_squared() < 1e-6 {
            DVec3::X
        } else {
            dir.cross(east).normalize()
        };

        // Tilt camera smoothly from looking down at planet center (`horizon_pitch = 0`)
        // to gazing straight along the curved horizon (`horizon_pitch = ~1.25`)!
        let forward = (to_center * horizon_pitch.cos() + north * horizon_pitch.sin()).normalize();
        let up_base = if horizon_pitch > 0.2 {
            // Near surface, align camera "up" with local radial planet zenith
            let blend = smoothstep(0.2, 0.85, horizon_pitch);
            (north * (1.0 - blend) + dir * blend).normalize()
        } else {
            north
        };
        let right_base = forward.cross(up_base).normalize();
        let up_ortho = right_base.cross(forward).normalize();

        self.cam_up = (up_ortho * roll.cos() + right_base * roll.sin()).normalize();
        self.cam_right = forward.cross(self.cam_up).normalize();
        self.cam_forward = forward;
    }
    pub fn build_render_frame(&self, width: i32, height: i32) -> RenderFrame {
        RenderFrame {
            width,
            height,
            sim_time: self.sim_time,
            visual_time: self.visual_time,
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
