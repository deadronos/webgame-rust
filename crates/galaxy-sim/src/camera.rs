use glam::DVec3;
use serde::Serialize;

use crate::math::smoothstep;
use crate::renderer::{RenderFrame, planet_rotation_mat3_d};
use crate::scale::{self, ScaleRegime, ScaleSample};
use crate::terrain::surface_radius_norm;
use crate::universe::{GalaxyUniverse, PlanetArchetype, PlanetDef};

/// Hard ceiling for one wall-clock frame delta (seconds), shared with `galaxyClient.ts`.
/// There is intentionally no minimum delta: a zero/suspended frame advances nothing.
pub const MAX_FRAME_DT_SECONDS: f64 = 0.08;

/// Largest camera integration substep (seconds). Any accepted frame delta is divided into equal
/// bounded substeps so camera filters/clearance stay stable when frame rate changes.
pub const MAX_SUBSTEP_SECONDS: f64 = 1.0 / 120.0;

/// Authored angular-rate grid (rad/s). Every orbit, rotation and world-shader rate is an integer
/// multiple of this grid so the world clock can wrap without a phase jump.
pub const SIM_RATE_GRID: f64 = 0.0005;

/// World/simulation clock wrap period (seconds): `2π / 0.0005 ≈ 12566.37 s` (~3.49 h).
/// Every authored orbital/rotation/world-shader phase completes an integer number of cycles over
/// this interval, preserving continuity while keeping `sim_time` bounded for `f64` precision.
pub const SIM_TIME_WRAP_SECONDS: f64 = std::f64::consts::TAU / SIM_RATE_GRID;

/// Decorative starfield/galaxy twinkle wrap period (seconds): `2π / 0.1 ≈ 62.83 s`.
/// Both shader twinkle rates (`2.4` and `3.1` rad/s) are multiples of `0.1`, so the ornament clock
/// stays bounded without any visible phase discontinuity.
pub const VISUAL_TIME_WRAP_SECONDS: f64 = std::f64::consts::TAU / 0.1;

/// Sanitize a wall-clock frame delta: reject non-finite/negative values and apply the single shared
/// maximum frame delta. No minimum is added, so pauses/tab suspensions never inject motion.
pub fn sanitize_frame_dt(dt_raw: f64) -> f64 {
    if !dt_raw.is_finite() || dt_raw <= 0.0 {
        0.0
    } else {
        dt_raw.min(MAX_FRAME_DT_SECONDS)
    }
}

/// Wrap a world-clock timestamp into `[0, SIM_TIME_WRAP_SECONDS)`.
pub fn wrap_sim_time(time: f64) -> f64 {
    time.rem_euclid(SIM_TIME_WRAP_SECONDS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraMode {
    Manual,
    Warp,
    Cinematic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum CinematicScene {
    GrandOdyssey = 0,
    AureliaCanyon = 1,
    BorealisRings = 2,
    PyrosMagma = 3,
    TitanisMoonrise = 4,
    VesperaBiolum = 5,
    GalaxyPanorama = 6,
}

impl CinematicScene {
    pub fn from_id(id: u32) -> Self {
        match id {
            0 => Self::GrandOdyssey,
            1 => Self::AureliaCanyon,
            2 => Self::BorealisRings,
            3 => Self::PyrosMagma,
            4 => Self::TitanisMoonrise,
            5 => Self::VesperaBiolum,
            _ => Self::GalaxyPanorama,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::GrandOdyssey => "Grand Galactic Odyssey",
            Self::AureliaCanyon => "Aurelia Sunset Flyover",
            Self::BorealisRings => "Borealis Ring-Shadow Skim",
            Self::PyrosMagma => "Pyros Caldera Magma Run",
            Self::TitanisMoonrise => "Titanis Under Hyperion",
            Self::VesperaBiolum => "Vespera Bioluminescent Dusk",
            Self::GalaxyPanorama => "Spiral Galaxy Panorama",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::GrandOdyssey => {
                "Seamless plunge from 95,000 ly down to Aurelia's sunlit ridges & beyond"
            }
            Self::AureliaCanyon => {
                "Low-altitude golden-hour swoop across Alpine peaks & coastal oceans"
            }
            Self::BorealisRings => "Glacial canyon skim beneath towering icy planetary rings",
            Self::PyrosMagma => "Volcanic flyover skimming molten calderas & obsidian ridges",
            Self::TitanisMoonrise => {
                "Cratered moon horizon skim with giant ringed Hyperion overhead"
            }
            Self::VesperaBiolum => "Twilight glide over glowing cyan alien valleys & violet seas",
            Self::GalaxyPanorama => "High-altitude sweep above 110,000 spiral-arm stars & nebulae",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SceneSummary {
    pub id: u32,
    pub name: String,
    pub description: String,
}

pub fn all_scene_summaries() -> Vec<SceneSummary> {
    [
        CinematicScene::GrandOdyssey,
        CinematicScene::AureliaCanyon,
        CinematicScene::BorealisRings,
        CinematicScene::PyrosMagma,
        CinematicScene::TitanisMoonrise,
        CinematicScene::VesperaBiolum,
        CinematicScene::GalaxyPanorama,
    ]
    .into_iter()
    .map(|s| SceneSummary {
        id: s as u32,
        name: s.label().to_string(),
        description: s.description().to_string(),
    })
    .collect()
}

/// Live telemetry snapshot returned to the TypeScript HUD each frame.
#[derive(Clone, Debug, Serialize)]
pub struct Telemetry {
    pub system_index: usize,
    pub system_name: String,
    pub sector_name: String,
    pub planet_index: usize,
    pub planet_name: String,
    pub planet_subtitle: String,
    pub planet_archetype: String,
    pub scale_regime: String,
    pub altitude_display: String,
    /// Human-readable world-space camera speed relative to the host star (not the focused body's orbital velocity).
    pub speed_display: String,
    pub mode: String,
    pub cinematic_id: i32,
    pub cinematic_caption: String,
    pub time_scale: f64,
    pub paused: bool,
    pub active_patches: usize,
    pub max_lod_depth: u8,
    /// Normalized log zoom progress [0 = planet surface, 1 = full galaxy] for HUD scale bar.
    pub zoom_progress: f64,
}

/// Speed of light in vacuum in km/s (`299_792_458 m/s`, exact SI definition).
pub(crate) const LIGHT_SPEED_KM_S: f64 = 299_792.458;
/// Exponential smoothing rate (s^-1) for telemetry velocity. Frame-rate independent via `1 - exp(-k * dt)`.
const VELOCITY_SMOOTHING_RATE: f64 = 9.5;

/// Convert AU/s to km/s using the authoritative [`scale::KM_PER_AU`] constant.
pub(crate) fn au_per_second_to_km_s(au_per_second: f64) -> f64 {
    au_per_second * scale::KM_PER_AU
}

/// Convert km/s to a fraction of the speed of light in vacuum.
pub(crate) fn speed_km_s_to_c(speed_km_s: f64) -> f64 {
    speed_km_s / LIGHT_SPEED_KM_S
}

/// Time-based exponential smoothing step (`1 - exp(-k * dt)`), independent of frame rate.
fn smooth_speed(previous_km_s: f64, instantaneous_km_s: f64, dt: f64) -> f64 {
    let alpha = 1.0 - (-VELOCITY_SMOOTHING_RATE * dt.max(0.0)).exp();
    previous_km_s + (instantaneous_km_s - previous_km_s) * alpha
}

/// Concise HUD speed formatting. In galactic regimes fractions of `c` never round up to a floor of 1 c.
fn format_speed_display(speed_km_s: f64, galactic_regime: bool) -> String {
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

#[derive(Clone, Debug)]
struct WarpState {
    from_system: usize,
    from_planet: usize,
    to_system: usize,
    to_planet: usize,
    from_alt: f64,
    to_alt: f64,
    from_yaw: f64,
    to_yaw: f64,
    from_pitch: f64,
    to_pitch: f64,
    elapsed: f64,
    duration: f64,
    peak_alt: f64,
    switched: bool,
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
    /// `alt_radii` = distance above sea level (`1.0`) in planet radii:
    /// `0.003` = low surface flyover, `2.0` = orbital view, `200.0` = star system, `38000.0` = full galaxy!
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
            show_orbits: true,
            bloom_strength: 0.42,
            sim_time: 12.0,
            real_time: 0.0,
            visual_time: 0.0,
            time_scale: 1.0,
            paused: false,
            warp: None,
            cinematic_scene: CinematicScene::GrandOdyssey,
            cinematic_time: 0.0,
            cinematic_caption: "Sweeping across the 4-arm Spiral Galaxy".to_string(),
            camera_speed_km_s: 0.0,
            last_speed_sample: None,
        };
        ctrl.start_cinematic(CinematicScene::GrandOdyssey);
        ctrl
    }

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

    pub fn take_manual_control(&mut self) {
        if self.mode != CameraMode::Manual {
            // Sync spherical orbit state from current camera position so handoff is 100% seamless with ZERO jump!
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
            // Estimate current horizon pitch tilt
            let to_center = -dir;
            let pitch_up = self.cam_forward.dot(dir).clamp(-1.0, 1.0);
            let forward_align = self.cam_forward.dot(to_center);
            self.horizon_pitch = if forward_align < 0.7 {
                (0.75 + pitch_up * 0.5).clamp(0.0, 1.38)
            } else {
                0.0
            };
            self.target_horizon_pitch = self.horizon_pitch;
            self.roll = 0.0;
            self.mode = CameraMode::Manual;
            self.warp = None;
            self.reset_velocity_estimator();
        }
    }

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

        let scale = if self.time_scale.is_finite() {
            self.time_scale.clamp(0.0, 200.0)
        } else {
            0.0
        };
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

    fn update_manual(&mut self, dt: f64, universe: &GalaxyUniverse) {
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
        let auto_horizon =
            (1.0 - smoothstep(
                scale::AUTO_HORIZON_START_ALT_RADII,
                scale::AUTO_HORIZON_FULL_ALT_RADII,
                self.alt_radii,
            )) * 1.18;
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

        self.apply_spherical_pose(dir, 1.0 + self.alt_radii, self.horizon_pitch, self.roll);
    }

    fn update_warp(&mut self, dt: f64, universe: &GalaxyUniverse) {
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

    fn update_cinematic(&mut self, dt: f64, universe: &GalaxyUniverse) {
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
                self.cinematic_caption =
                    "Barred Spiral Galaxy · 110,000 stars & ionized H-II star-forming arms".into();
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
            self.cinematic_caption =
                "Grand Odyssey · Sweeping 95,000 light-years above the Spiral Galaxy".into();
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

    pub fn telemetry(
        &self,
        universe: &GalaxyUniverse,
        active_patches: usize,
        max_lod_depth: u8,
    ) -> Telemetry {
        let sys = &universe.systems[self.system_index];
        let planet = &sys.planets[self.planet_index];
        let p_pos = sys.body_position_au(self.planet_index, self.sim_time);
        let sample = ScaleSample::derive(
            planet.radius_km,
            p_pos,
            sys.galaxy_pos_ly,
            self.cam_rel_planet,
        );

        let (scale_regime, altitude_display) = match sample.regime {
            ScaleRegime::GalacticSector => {
                let ly = sample.galaxy_distance_ly;
                let disp = if ly >= 1_000.0 {
                    format!("{:.1} kly", ly / 1_000.0)
                } else {
                    format!("{:.0} ly", ly)
                };
                (sample.regime.label().to_string(), disp)
            }
            ScaleRegime::StarSystem => (
                sample.regime.label().to_string(),
                format!("{:.2} AU", sample.dist_from_star_au),
            ),
            ScaleRegime::PlanetaryOrbit => {
                let km = sample.alt_radii * planet.radius_km;
                let disp = if km >= 1_000.0 {
                    format!("{:.0} km", km)
                } else {
                    format!("{:.1} km", km)
                };
                (sample.regime.label().to_string(), disp)
            }
            ScaleRegime::AtmosphericSurface => {
                // Compute actual height above local terrain
                let dir = self.cam_rel_planet.normalize_or_zero();
                let rot_d = planet_rotation_mat3_d(planet, self.sim_time);
                let ground_r = surface_radius_norm(planet, rot_d.transpose() * dir);
                let agl_km =
                    ((self.cam_rel_planet.length() - ground_r).max(0.0)) * planet.radius_km;
                let disp = if agl_km < 1.0 {
                    format!("{:.0} m AGL", agl_km * 1_000.0)
                } else {
                    format!("{:.1} km AGL", agl_km)
                };
                (sample.regime.label().to_string(), disp)
            }
        };

        let speed_display = format_speed_display(
            self.camera_speed_km_s,
            sample.regime == ScaleRegime::GalacticSector,
        );

        let zoom_progress = scale::zoom_progress(sample.alt_radii);

        let mode_str = match self.mode {
            CameraMode::Manual => "manual",
            CameraMode::Warp => "warp",
            CameraMode::Cinematic => "cinematic",
        };

        Telemetry {
            system_index: self.system_index,
            system_name: sys.name.clone(),
            sector_name: sys.sector.clone(),
            planet_index: self.planet_index,
            planet_name: planet.name.clone(),
            planet_subtitle: planet.subtitle.clone(),
            planet_archetype: planet.archetype.label().to_string(),
            scale_regime,
            altitude_display,
            speed_display,
            mode: mode_str.to_string(),
            cinematic_id: if self.mode == CameraMode::Cinematic {
                self.cinematic_scene as i32
            } else {
                -1
            },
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
            active_patches,
            max_lod_depth,
            zoom_progress,
        }
    }
}

fn spherical_dir(yaw: f64, pitch: f64) -> DVec3 {
    let cp = pitch.cos();
    DVec3::new(cp * yaw.cos(), pitch.sin(), cp * yaw.sin()).normalize()
}

fn compute_min_clearance(planet: &PlanetDef, sim_time: f64, world_dir: DVec3) -> f64 {
    if planet.archetype == PlanetArchetype::GasGiant {
        return 0.25;
    }
    let rot_d = planet_rotation_mat3_d(planet, sim_time);
    let ground_r = surface_radius_norm(planet, rot_d.transpose() * world_dir);
    (ground_r - 1.0) + 0.0038
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scale::{ScaleRegime, ScaleSample};
    use crate::test_universe;

    fn assert_unit(v: DVec3, label: &str) {
        assert!(v.is_finite(), "{label} is not finite: {v:?}");
        assert!(
            (v.length() - 1.0).abs() < 1e-9,
            "{label} should be unit length, got {}",
            v.length()
        );
    }

    fn assert_camera_basis(c: &CameraController) {
        assert_unit(c.cam_forward, "cam_forward");
        assert_unit(c.cam_up, "cam_up");
        assert_unit(c.cam_right, "cam_right");
        assert!(c.cam_forward.dot(c.cam_up).abs() < 1e-9);
        assert!(c.cam_forward.dot(c.cam_right).abs() < 1e-9);
        assert!(c.cam_up.dot(c.cam_right).abs() < 1e-9);
        assert!(
            (c.cam_forward.cross(c.cam_up) - c.cam_right).length() < 1e-9,
            "camera basis should be right-handed"
        );
    }

    fn manual_camera(system_index: usize, planet_index: usize, alt_radii: f64) -> CameraController {
        let mut c = CameraController::new();
        c.take_manual_control();
        c.mode = CameraMode::Manual;
        c.warp = None;
        c.system_index = system_index;
        c.planet_index = planet_index;
        c.sim_time = 0.0;
        c.real_time = 0.0;
        c.visual_time = 0.0;
        set_altitude(&mut c, alt_radii);
        c
    }

    fn set_altitude(c: &mut CameraController, alt_radii: f64) {
        let dir = spherical_dir(0.35, 0.2);
        c.alt_radii = alt_radii;
        c.target_alt_radii = alt_radii;
        c.apply_spherical_pose(dir, 1.0 + alt_radii, 0.0, 0.0);
    }

    fn scale_sample(c: &CameraController, universe: &GalaxyUniverse) -> ScaleSample {
        let sys = &universe.systems[c.system_index];
        let planet = &sys.planets[c.planet_index];
        let p_pos = sys.body_position_au(c.planet_index, c.sim_time);
        ScaleSample::derive(planet.radius_km, p_pos, sys.galaxy_pos_ly, c.cam_rel_planet)
    }

    #[test]
    fn scene_catalog_matches_enum() {
        let scenes = all_scene_summaries();
        assert_eq!(scenes.len(), 7);
        let expected = [
            CinematicScene::GrandOdyssey,
            CinematicScene::AureliaCanyon,
            CinematicScene::BorealisRings,
            CinematicScene::PyrosMagma,
            CinematicScene::TitanisMoonrise,
            CinematicScene::VesperaBiolum,
            CinematicScene::GalaxyPanorama,
        ];
        for (idx, (scene, expected_scene)) in scenes.iter().zip(expected).enumerate() {
            assert_eq!(scene.id, idx as u32);
            assert_eq!(scene.name, expected_scene.label());
            assert_eq!(scene.description, expected_scene.description());
            assert!(!scene.name.is_empty());
            assert!(!scene.description.is_empty());
            assert_eq!(CinematicScene::from_id(idx as u32), expected_scene);
        }
        assert_eq!(
            CinematicScene::from_id(999),
            CinematicScene::GalaxyPanorama,
            "out-of-range scene ids should clamp to the panorama"
        );

        let mut names: Vec<&str> = scenes.iter().map(|s| s.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), scenes.len());
    }

    #[test]
    fn new_camera_starts_in_grand_odyssey_cinematic() {
        let c = CameraController::new();
        assert_eq!(c.mode, CameraMode::Cinematic);
        assert_eq!(c.cinematic_scene, CinematicScene::GrandOdyssey);
        assert_eq!(c.system_index, 0);
        assert_eq!(c.planet_index, 1);
        assert!((c.alt_radii - scale::GRAND_ODYSSEY_START_ALT_RADII).abs() < 1e-9);
        assert!(c.target_alt_radii > 30_000.0);
        assert_eq!(c.cinematic_caption, CinematicScene::GrandOdyssey.label());
        assert!(c.warp.is_none());
        assert!(c.show_orbits);
        assert!(!c.paused);
        assert!((c.time_scale - 1.0).abs() < 1e-12);
        assert!((c.bloom_strength - 0.42).abs() < 1e-6);
        assert_eq!(c.key_mask, 0);
        assert!(c.warp.is_none());
    }

    #[test]
    fn start_cinematic_selects_scene_targets() {
        let expected = [
            (CinematicScene::GrandOdyssey, 0usize, 1usize),
            (CinematicScene::AureliaCanyon, 0, 1),
            (CinematicScene::BorealisRings, 0, 3),
            (CinematicScene::PyrosMagma, 0, 0),
            (CinematicScene::TitanisMoonrise, 0, 5),
            (CinematicScene::VesperaBiolum, 1, 0),
            (CinematicScene::GalaxyPanorama, 0, 1),
        ];
        for (scene, system, planet) in expected {
            let mut c = CameraController::new();
            c.start_cinematic(scene);
            assert_eq!(c.mode, CameraMode::Cinematic);
            assert_eq!(c.cinematic_scene, scene);
            assert_eq!(c.system_index, system);
            assert_eq!(c.planet_index, planet);
            assert_eq!(c.cinematic_caption, scene.label());
            assert!(c.cinematic_time.abs() < 1e-12);
            assert!(c.warp.is_none());
            assert!(c.visual_time.abs() < 1e-12);
        }
    }

    #[test]
    fn take_manual_control_syncs_orbit_state_without_nan() {
        let mut c = CameraController::new();
        c.cam_rel_planet = DVec3::new(3.0, 4.0, 0.0);
        c.cam_forward = DVec3::NEG_Z;
        c.take_manual_control();
        assert_eq!(c.mode, CameraMode::Manual);
        assert!(c.warp.is_none());
        assert!((c.alt_radii - 4.0).abs() < 1e-9);
        assert!((c.target_alt_radii - c.alt_radii).abs() < 1e-12);
        assert!((c.pitch - 0.8_f64.asin()).abs() < 1e-9);
        assert!(c.yaw.abs() < 1e-9);
        assert!((c.horizon_pitch - c.target_horizon_pitch).abs() < 1e-12);
        assert!(c.horizon_pitch.is_finite());
        assert!(c.horizon_pitch >= 0.0 && c.horizon_pitch <= 1.38);
        assert!(c.roll.abs() < 1e-12);

        // Calling again from manual mode must not overwrite user state.
        c.target_yaw = 0.123;
        c.take_manual_control();
        assert!((c.target_yaw - 0.123).abs() < 1e-12);

        // Degenerate/tiny camera vectors clamp to the near-surface minimum.
        let mut near = CameraController::new();
        near.cam_rel_planet = DVec3::new(0.4, 0.0, 0.0);
        near.take_manual_control();
        assert!(near.alt_radii >= scale::MIN_ALT_RADII - 1e-12);
        assert!(near.pitch.is_finite() && near.yaw.is_finite());
    }

    #[test]
    fn zoom_presets_warp_to_expected_altitudes() {
        let universe = test_universe();
        let terran_alts = [
            scale::SURFACE_PRESET_ALT_RADII,
            scale::ORBIT_PRESET_ALT_RADII,
            scale::SYSTEM_PRESET_ALT_RADII,
            scale::GALAXY_PRESET_ALT_RADII,
        ];
        let gas_giant_alts = [
            scale::GAS_GIANT_SURFACE_PRESET_ALT_RADII,
            scale::ORBIT_PRESET_ALT_RADII,
            scale::SYSTEM_PRESET_ALT_RADII,
            scale::GALAXY_PRESET_ALT_RADII,
        ];
        for level in 0..=3u32 {
            for (planet_index, expected_alt) in [
                (1usize, terran_alts[level as usize]),
                (4usize, gas_giant_alts[level as usize]),
            ] {
                let mut c = CameraController::new();
                c.take_manual_control();
                c.system_index = 0;
                c.planet_index = planet_index;
                c.alt_radii = 10.0;
                c.zoom_to_preset(level, universe);
                assert_eq!(c.mode, CameraMode::Warp);
                let warp = c.warp.as_ref().expect("zoom preset should start a warp");
                assert_eq!(warp.from_system, 0);
                assert_eq!(warp.from_planet, planet_index);
                assert_eq!(warp.to_system, 0);
                assert_eq!(warp.to_planet, planet_index);
                assert!((warp.to_alt - expected_alt).abs() < 1e-9);
                assert!((warp.duration - 2.4).abs() < 1e-9);
                assert!((warp.peak_alt - 10.0_f64.max(expected_alt)).abs() < 1e-9);
            }
        }

        // Unknown levels fall back to the galaxy preset.
        let mut c = CameraController::new();
        c.take_manual_control();
        c.system_index = 0;
        c.planet_index = 1;
        c.zoom_to_preset(42, universe);
        let warp = c.warp.as_ref().expect("preset should start warp");
        assert!((warp.to_alt - scale::GALAXY_PRESET_ALT_RADII).abs() < 1e-9);

        // Targeted body presets use the same scale model and clamp indices.
        let mut targeted = CameraController::new();
        targeted.take_manual_control();
        targeted.warp_to_preset(99, 99, 0, universe);
        let warp = targeted.warp.as_ref().expect("targeted preset should warp");
        assert_eq!(warp.to_system, universe.systems.len() - 1);
        assert_eq!(
            warp.to_planet,
            universe.systems[universe.systems.len() - 1].planets.len() - 1
        );
    }

    #[test]
    fn pointer_and_wheel_input_maps_to_camera_targets() {
        let mut c = CameraController::new();
        c.take_manual_control();
        c.alt_radii = 10.0;
        c.target_horizon_pitch = 0.4;
        c.target_yaw = 0.2;
        c.target_pitch = 0.1;
        c.on_pointer_drag(100.0, 50.0, false);
        assert_eq!(c.mode, CameraMode::Manual);
        let scale = 10.0 / (10.0 + 0.35);
        assert!((c.target_yaw - (0.2 + 100.0 * 0.0052 * scale)).abs() < 1e-12);
        assert!((c.target_pitch - (0.1 + 50.0 * 0.0048 * scale)).abs() < 1e-12);
        assert!((c.target_horizon_pitch - 0.4).abs() < 1e-12);

        // Right drag tilts the horizon instead of changing pitch.
        let pitch_before = c.target_pitch;
        let yaw_before = c.target_yaw;
        c.on_pointer_drag(100.0, 100.0, true);
        assert!((c.target_pitch - pitch_before).abs() < 1e-12);
        assert!((c.target_yaw - (yaw_before + 0.3)).abs() < 1e-12);
        assert!((c.target_horizon_pitch - (0.4 - 0.45)).abs() < 1e-12);
        c.on_pointer_drag(0.0, 100_000.0, true);
        assert!((c.target_horizon_pitch + 0.15).abs() < 1e-12);

        // Pitch clamps at the poles.
        c.target_pitch = 0.0;
        c.alt_radii = 10_000.0;
        c.on_pointer_drag(0.0, 100_000.0, false);
        assert!(c.target_pitch <= 1.48 + 1e-12);
        c.on_pointer_drag(0.0, -200_000.0, false);
        assert!(c.target_pitch >= -1.48 - 1e-12);

        // Logarithmic wheel zoom.
        let mut z = CameraController::new();
        z.take_manual_control();
        z.target_alt_radii = 10.0;
        z.on_wheel(100.0);
        assert!((z.target_alt_radii - 10.0 * (100.0_f64 * 0.00145).exp()).abs() < 1e-9);
        let zoomed_in = z.target_alt_radii;
        z.on_wheel(-100.0);
        assert!((z.target_alt_radii - zoomed_in * (-100.0_f64 * 0.00145).exp()).abs() < 1e-9);
        for _ in 0..20 {
            z.on_wheel(100_000.0);
        }
        assert!((z.target_alt_radii - scale::MAX_ALT_RADII).abs() < 1e-9);
        for _ in 0..40 {
            z.on_wheel(-100_000.0);
        }
        assert!((z.target_alt_radii - scale::MIN_ALT_RADII).abs() < 1e-12);
    }

    #[test]
    fn key_bits_update_mask_and_leave_cinematic() {
        let mut c = CameraController::new();
        c.set_key(1, true);
        assert_eq!(c.mode, CameraMode::Manual);
        assert_eq!(c.key_mask, 1);
        c.set_key(64, true);
        assert_eq!(c.key_mask, 1 | 64);
        c.set_key(1, false);
        assert_eq!(c.key_mask, 64);
        c.set_key(64, false);
        assert_eq!(c.key_mask, 0);
        // Releasing an unpressed key is harmless.
        c.set_key(8, false);
        assert_eq!(c.key_mask, 0);
    }

    #[test]
    fn manual_key_controls_adjust_targets_and_boost() {
        let universe = test_universe();
        let mut c = manual_camera(0, 1, 10.0);
        let dt = 0.05_f64;

        c.set_key(1, true); // W
        c.step(dt, universe);
        let expected_w = 10.0 * (-1.35 * dt).exp();
        assert!((c.target_alt_radii - expected_w).abs() < 1e-9);
        c.set_key(1, false);

        let mut c = manual_camera(0, 1, 10.0);
        c.set_key(2, true); // S
        c.step(dt, universe);
        assert!((c.target_alt_radii - 10.0 * (1.35 * dt).exp()).abs() < 1e-9);

        let mut c = manual_camera(0, 1, 10.0);
        c.set_key(1 | 64, true); // W + Shift
        c.step(dt, universe);
        let boosted = 10.0 * (-1.35 * 2.8 * dt).exp();
        assert!(c.target_alt_radii < boosted * 1.001);
        assert!((c.target_alt_radii - boosted).abs() < 1e-9);

        let mut c = manual_camera(0, 1, 10.0);
        let yaw0 = c.target_yaw;
        c.set_key(8, true); // D
        c.step(dt, universe);
        assert!(c.target_yaw > yaw0);
        let angular_step = (10.0_f64 * 0.55).clamp(0.008, 1.35) * dt;
        assert!((c.target_yaw - (yaw0 + angular_step)).abs() < 1e-9);

        let mut c = manual_camera(0, 1, 10.0);
        let yaw0 = c.target_yaw;
        c.set_key(4, true); // A
        c.step(dt, universe);
        assert!((c.target_yaw - (yaw0 - angular_step)).abs() < 1e-9);

        let mut c = manual_camera(0, 1, 10.0);
        let pitch0 = c.target_pitch;
        c.set_key(32, true); // E
        c.step(dt, universe);
        assert!(c.target_pitch > pitch0);
        assert!((c.target_pitch - (pitch0 + angular_step * 0.7)).abs() < 1e-9);

        let mut c = manual_camera(0, 1, 10.0);
        let pitch0 = c.target_pitch;
        c.set_key(16, true); // Q
        c.step(dt, universe);
        assert!((c.target_pitch - (pitch0 - angular_step * 0.7)).abs() < 1e-9);
    }

    #[test]
    fn manual_flight_respects_terrain_clearance_and_auto_horizon() {
        let universe = test_universe();
        let planet = &universe.systems[0].planets[1];
        let mut c = manual_camera(0, 1, 100.0);
        c.sim_time = 12.0;
        c.yaw = 0.7;
        c.target_yaw = 0.7;
        c.pitch = 0.15;
        c.target_pitch = 0.15;
        c.alt_radii = 0.0001;
        c.target_alt_radii = 0.0001;

        let mut previous_alt = c.alt_radii;
        for _ in 0..60 {
            c.step(0.05, universe);
            assert!(c.cam_rel_planet.is_finite());
            assert_camera_basis(&c);
            let radius = c.cam_rel_planet.length();
            let dir = c.cam_rel_planet / radius;
            let rot = planet_rotation_mat3_d(planet, c.sim_time);
            let ground = surface_radius_norm(planet, rot.transpose() * dir);
            let min_clearance = compute_min_clearance(planet, c.sim_time, dir);
            assert!(
                c.alt_radii >= min_clearance - 0.0014 - 1e-9,
                "manual flight clipped below clearance: alt {} vs min {}",
                c.alt_radii,
                min_clearance
            );
            assert!(
                radius >= ground + 0.002,
                "camera radius {radius} should stay above ground {ground}"
            );
            assert!(c.alt_radii >= previous_alt - 1e-9);
            previous_alt = c.alt_radii;
        }
        assert!(
            c.horizon_pitch > 0.5,
            "descending near the surface should auto-tilt toward the horizon, got {}",
            c.horizon_pitch
        );
    }

    #[test]
    fn clearance_rules_match_archetypes() {
        let universe = test_universe();
        let gas = &universe.systems[0].planets[4];
        assert!((compute_min_clearance(gas, 0.0, DVec3::X) - 0.25).abs() < 1e-12);
        let terran = &universe.systems[0].planets[1];
        let clearance = compute_min_clearance(terran, 4.0, spherical_dir(0.3, 0.2));
        assert!(clearance.is_finite());
        assert!(clearance > 0.0038 - 0.65 * terran.max_terrain_relief - 1e-9);
        assert!(clearance < 0.0038 + 1.45 * terran.max_terrain_relief + 1e-9);
    }

    #[test]
    fn warp_transitions_through_midpoint_and_finishes_in_manual() {
        let universe = test_universe();
        let mut c = CameraController::new();
        c.warp_to(99, 99, 1_000.0, universe);
        assert_eq!(c.mode, CameraMode::Warp);
        let warp = c.warp.as_ref().expect("warp state");
        assert_eq!(warp.to_system, universe.systems.len() - 1);
        assert_eq!(warp.to_planet, universe.systems[4].planets.len() - 1);
        assert!((warp.to_alt - 1_000.0).abs() < 1e-9);
        assert!((warp.duration - 6.8).abs() < 1e-9);
        assert!((warp.peak_alt - scale::SYSTEM_WARP_PEAK_ALT_RADII).abs() < 1e-9);

        let mut saw_switch_at_midpoint = false;
        for _ in 0..80 {
            c.step(0.05, universe);
            assert_camera_basis(&c);
            assert!(c.cam_rel_planet.is_finite());
            let switched = c.system_index == 4;
            if !switched {
                assert!(c.warp.as_ref().is_some_and(|w| !w.switched));
            } else {
                saw_switch_at_midpoint = true;
            }
        }
        assert!(saw_switch_at_midpoint);
        assert_eq!(c.mode, CameraMode::Warp);
        assert_eq!(c.system_index, 4);

        for _ in 0..80 {
            c.step(0.05, universe);
            assert_camera_basis(&c);
        }
        assert_eq!(c.mode, CameraMode::Manual);
        assert!(c.warp.is_none());
        assert_eq!(c.system_index, 4);
        assert_eq!(c.planet_index, universe.systems[4].planets.len() - 1);
        assert!((c.alt_radii - 1_000.0).abs() < 1e-3);
        assert!((c.target_alt_radii - c.alt_radii).abs() < 1e-9);

        // Clamp extreme destination altitudes.
        let mut low = CameraController::new();
        low.warp_to(0, 1, -100.0, universe);
        assert!((low.warp.as_ref().unwrap().to_alt - scale::MIN_ALT_RADII).abs() < 1e-12);
        let mut high = CameraController::new();
        high.warp_to(0, 1, 1_000_000.0, universe);
        assert!((high.warp.as_ref().unwrap().to_alt - scale::MAX_ALT_RADII).abs() < 1e-9);
    }

    #[test]
    fn cinematic_scenes_render_valid_poses_and_respect_clearance() {
        let universe = test_universe();
        let scenes = [
            (CinematicScene::GrandOdyssey, 0usize, 1usize, false),
            (CinematicScene::AureliaCanyon, 0, 1, true),
            (CinematicScene::BorealisRings, 0, 3, true),
            (CinematicScene::PyrosMagma, 0, 0, true),
            (CinematicScene::TitanisMoonrise, 0, 5, true),
            (CinematicScene::VesperaBiolum, 1, 0, true),
            (CinematicScene::GalaxyPanorama, 0, 1, false),
        ];
        for (scene, system_index, planet_index, low_altitude) in scenes {
            let mut c = CameraController::new();
            c.start_cinematic(scene);
            for _ in 0..24 {
                c.step(0.05, universe);
                assert!(c.cam_rel_planet.is_finite());
                assert_camera_basis(&c);
                assert_eq!(c.mode, CameraMode::Cinematic);
                assert_eq!(c.system_index, system_index);
                assert_eq!(c.planet_index, planet_index);
                assert!(!c.cinematic_caption.is_empty());
            }
            let radius = c.cam_rel_planet.length();
            let dir = c.cam_rel_planet / radius;
            if low_altitude {
                let planet = &universe.systems[system_index].planets[planet_index];
                let rot = planet_rotation_mat3_d(planet, c.sim_time);
                let ground = surface_radius_norm(planet, rot.transpose() * dir);
                assert!(
                    radius >= ground + 0.002,
                    "scene {scene:?} clipped terrain: radius {radius} ground {ground}"
                );
                assert!(radius < ground + 0.25, "surface flyover should stay low");
            } else {
                assert!(radius > 1.05);
            }
        }
    }

    #[test]
    fn titanis_moonrise_camera_and_orbit_clear_hyperion_visual_sphere() {
        let universe = test_universe();
        let system = &universe.systems[0];
        let hyperion = &system.planets[4];
        let titanis = &system.planets[5];
        let hyperion_visual = scale::planet_visual_radius_au(hyperion.radius_km);
        let titanis_visual = scale::planet_visual_radius_au(titanis.radius_km);

        let mut c = CameraController::new();
        c.start_cinematic(CinematicScene::TitanisMoonrise);
        for step in 0..40 {
            c.step(0.05, universe);
            let physical_positions = system.body_positions_au(c.sim_time);
            let physical_separation = (physical_positions[5] - physical_positions[4]).length();
            assert!(
                physical_separation < hyperion_visual,
                "physical Titanis orbit should stay physically close to Hyperion"
            );

            let visual_positions = scale::visual_body_positions_au(system, c.sim_time);
            let moon_pos = visual_positions[5];
            let hyperion_pos = visual_positions[4];
            let separation = (moon_pos - hyperion_pos).length();
            assert!(
                separation > hyperion_visual + titanis_visual,
                "step {step}: rendered Titanis must clear Hyperion's visual sphere"
            );

            let sample = ScaleSample::derive(
                titanis.radius_km,
                moon_pos,
                system.galaxy_pos_ly,
                c.cam_rel_planet,
            );
            let to_hyperion = hyperion_pos - sample.cam_pos_au;
            assert!(
                to_hyperion.length() > hyperion_visual * 1.5,
                "step {step}: moonrise camera must stay outside Hyperion's visual volume"
            );
            let forward_dot = c.cam_forward.dot(to_hyperion.normalize());
            assert!(
                forward_dot > 0.5,
                "step {step}: moonrise camera should frame Hyperion, forward dot {forward_dot}"
            );
        }
    }

    #[test]
    fn grand_odyssey_visits_all_chapters() {
        let universe = test_universe();
        let mut c = CameraController::new();
        let chapters = [
            (1.0, 0usize, 1usize, "Grand Odyssey"),
            (12.0, 0, 1, "Approaching Orion Spur"),
            (25.0, 0, 1, "Piercing upper atmosphere"),
            (40.0, 0, 1, "Low-altitude sunset ridge"),
            (60.0, 0, 3, "Borealis IX"),
            (80.0, 0, 0, "Pyros IV"),
            (100.0, 0, 5, "Titanis"),
            (120.0, 1, 0, "Vespera II"),
            (125.5, 1, 0, "Vespera II"),
        ];
        for (time, system_index, planet_index, caption_fragment) in chapters {
            c.sample_cinematic_at(time, universe);
            assert_eq!(c.system_index, system_index, "at t={time}");
            assert_eq!(c.planet_index, planet_index, "at t={time}");
            assert!(
                c.cinematic_caption.contains(caption_fragment),
                "at t={time} caption was {:?}",
                c.cinematic_caption
            );
            assert!(c.cam_rel_planet.is_finite());
            assert_camera_basis(&c);
            assert!(c.cam_rel_planet.length() > 1.0);
        }
    }

    #[test]
    fn telemetry_reports_regimes_altitudes_and_zoom_progress() {
        let universe = test_universe();

        let galactic = manual_camera(0, 1, 32_000.0);
        let t = galactic.telemetry(universe, 12, 3);
        assert_eq!(t.scale_regime, "Galactic Sector");
        assert!(t.altitude_display.ends_with("kly") || t.altitude_display.ends_with("ly"));
        assert_eq!(t.system_index, 0);
        assert_eq!(t.system_name, "Helios Prime");
        assert_eq!(t.sector_name, "Orion Spur");
        assert_eq!(t.planet_index, 1);
        assert_eq!(t.planet_name, "Aurelia Prime");
        assert_eq!(t.planet_archetype, "Terran Archipelago");
        assert_eq!(t.mode, "manual");
        assert_eq!(t.cinematic_id, -1);
        assert!(
            t.cinematic_caption
                .starts_with("Free Flight · Aurelia Prime")
        );
        assert_eq!(t.active_patches, 12);
        assert_eq!(t.max_lod_depth, 3);
        let sample = scale_sample(&galactic, universe);
        assert!((t.zoom_progress - scale::zoom_progress(sample.alt_radii)).abs() < 1e-12);
        assert!(t.zoom_progress > 0.96 && t.zoom_progress <= 1.0);
        assert_eq!(t.speed_display, "0.0 km/s");

        let system = manual_camera(0, 1, 25.0);
        let t = system.telemetry(universe, 0, 0);
        assert_eq!(t.scale_regime, "Star System");
        assert!(t.altitude_display.ends_with(" AU"));
        assert!(t.altitude_display.parse::<f64>().is_err());
        assert_eq!(t.speed_display, "0.0 km/s");

        let orbit = manual_camera(0, 1, 1.0);
        let t = orbit.telemetry(universe, 0, 0);
        assert_eq!(t.scale_regime, "Planetary Orbit");
        assert_eq!(t.altitude_display, "6540 km");

        let low_orbit = manual_camera(0, 5, 0.2);
        let t = low_orbit.telemetry(universe, 0, 0);
        assert_eq!(t.scale_regime, "Planetary Orbit");
        assert_eq!(t.altitude_display, "536.0 km");

        let surface = manual_camera(0, 1, 0.05);
        let t = surface.telemetry(universe, 7, 2);
        assert_eq!(t.scale_regime, "Atmospheric Surface");
        assert!(t.altitude_display.ends_with("km AGL"));
        assert_eq!(t.active_patches, 7);
        assert_eq!(t.max_lod_depth, 2);

        // Very low above local ground should format in metres AGL.
        let dir = spherical_dir(0.35, 0.2);
        let planet = &universe.systems[0].planets[1];
        let rot = planet_rotation_mat3_d(planet, 0.0);
        let ground = surface_radius_norm(planet, rot.transpose() * dir);
        let mut meters = manual_camera(0, 1, 0.05);
        meters.cam_rel_planet = dir * (ground + 0.00005);
        let t = meters.telemetry(universe, 0, 0);
        assert_eq!(t.scale_regime, "Atmospheric Surface");
        assert!(t.altitude_display.ends_with("m AGL"));

        // Speed unit thresholds.
        let mut speed = manual_camera(0, 1, 25.0);
        speed.camera_speed_km_s = 500.0;
        assert_eq!(speed.telemetry(universe, 0, 0).speed_display, "500.0 km/s");
        speed.camera_speed_km_s = 2_500.0;
        assert_eq!(speed.telemetry(universe, 0, 0).speed_display, "2.5 Mm/s");
        speed.camera_speed_km_s = 100.0;
        speed.alt_radii = 32_000.0;
        speed.cam_rel_planet = spherical_dir(0.35, 0.2) * 32_001.0;
        assert_eq!(speed.telemetry(universe, 0, 0).speed_display, "0.0003 c");
        speed.camera_speed_km_s = 30.0;
        assert_eq!(speed.telemetry(universe, 0, 0).speed_display, "0.0001 c");

        // Warp and cinematic captions/ids.
        let mut warp = CameraController::new();
        warp.take_manual_control();
        warp.system_index = 0;
        warp.planet_index = 1;
        warp.zoom_to_preset(3, universe);
        let t = warp.telemetry(universe, 0, 0);
        assert_eq!(t.mode, "warp");
        assert_eq!(t.cinematic_id, -1);
        assert_eq!(
            t.cinematic_caption,
            "Warping to Helios Prime / Aurelia Prime"
        );
        let cinematic = CameraController::new();
        let t = cinematic.telemetry(universe, 0, 0);
        assert_eq!(t.mode, "cinematic");
        assert_eq!(t.cinematic_id, 0);
        assert_eq!(t.cinematic_caption, CinematicScene::GrandOdyssey.label());

        // Pause / time scale are reflected.
        let mut controls = manual_camera(0, 1, 25.0);
        controls.paused = true;
        controls.time_scale = 12.5;
        let t = controls.telemetry(universe, 0, 0);
        assert!(t.paused);
        assert!((t.time_scale - 12.5).abs() < 1e-12);

        // Zoom progress follows the documented logarithmic scale and clamps.
        let mut progress = manual_camera(0, 1, scale::MIN_ALT_RADII);
        assert!(progress.telemetry(universe, 0, 0).zoom_progress.abs() < 1e-12);
        set_altitude(&mut progress, scale::MAX_ALT_RADII);
        assert!((progress.telemetry(universe, 0, 0).zoom_progress - 1.0).abs() < 1e-12);
        set_altitude(&mut progress, 0.0001);
        assert!(progress.telemetry(universe, 0, 0).zoom_progress.abs() < 1e-12);
        set_altitude(&mut progress, 1_000_000.0);
        assert!((progress.telemetry(universe, 0, 0).zoom_progress - 1.0).abs() < 1e-12);

        set_altitude(&mut progress, 1.0);
        let expected = scale::zoom_progress(1.0);
        assert!((progress.telemetry(universe, 0, 0).zoom_progress - expected).abs() < 1e-12);
        set_altitude(&mut progress, 25.0);
        let later = progress.telemetry(universe, 0, 0).zoom_progress;
        assert!(later > expected);
    }

    #[test]
    fn zoom_presets_reach_claimed_regimes() {
        let universe = test_universe();
        let cases = [
            (0u32, "Atmospheric Surface"),
            (1, "Planetary Orbit"),
            (2, "Star System"),
            (3, "Galactic Sector"),
        ];
        for (level, expected_regime) in cases {
            let mut c = manual_camera(0, 1, 10.0);
            c.zoom_to_preset(level, universe);
            assert_eq!(c.mode, CameraMode::Warp);
            for _ in 0..60 {
                c.step(0.1, universe);
            }
            assert_eq!(c.mode, CameraMode::Manual);
            let t = c.telemetry(universe, 0, 0);
            assert_eq!(t.scale_regime, expected_regime, "preset level {level}");
        }
    }

    #[test]
    fn max_zoom_reaches_readme_galaxy_claim_for_every_body() {
        let universe = test_universe();
        for (sys_idx, sys) in universe.systems.iter().enumerate() {
            for (planet_idx, planet) in sys.planets.iter().enumerate() {
                let p_pos = sys.body_position_au(planet_idx, 0.0);
                let dir = if p_pos.length_squared() > 0.0 {
                    -p_pos.normalize()
                } else {
                    DVec3::X
                };
                let mut c = manual_camera(sys_idx, planet_idx, scale::MAX_ALT_RADII);
                c.apply_spherical_pose(dir, 1.0 + scale::MAX_ALT_RADII, 0.0, 0.0);
                let t = c.telemetry(universe, 0, 0);
                let sample = scale_sample(&c, universe);
                assert!(
                    sample.galaxy_distance_ly >= scale::README_GALAXY_REACH_LY,
                    "{} / {} only reaches {:.0} ly",
                    sys.name,
                    planet.name,
                    sample.galaxy_distance_ly
                );
                assert_eq!(t.scale_regime, "Galactic Sector");
                assert!(t.altitude_display.ends_with("kly"));
                assert!((t.zoom_progress - 1.0).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn telemetry_matches_render_frame_scale_path() {
        let universe = test_universe();
        for alt in [0.05, 1.0, 25.0, 32_000.0] {
            let c = manual_camera(0, 1, alt);
            let frame = c.build_render_frame(1280, 720);
            let sys = &universe.systems[frame.system_index];
            let planet = &sys.planets[frame.planet_index];
            let p_pos = sys.body_position_au(frame.planet_index, frame.sim_time);
            let render_sample = ScaleSample::derive(
                planet.radius_km,
                p_pos,
                sys.galaxy_pos_ly,
                frame.cam_rel_planet_radii,
            );
            let t = c.telemetry(universe, 0, 0);

            assert_eq!(t.scale_regime, render_sample.regime.label());
            assert!(
                (t.zoom_progress - scale::zoom_progress(render_sample.alt_radii)).abs() < 1e-12
            );
            match render_sample.regime {
                ScaleRegime::GalacticSector => {
                    let ly = render_sample.galaxy_distance_ly;
                    let expected = if ly >= 1_000.0 {
                        format!("{:.1} kly", ly / 1_000.0)
                    } else {
                        format!("{:.0} ly", ly)
                    };
                    assert_eq!(t.altitude_display, expected);
                }
                ScaleRegime::StarSystem => {
                    assert_eq!(
                        t.altitude_display,
                        format!("{:.2} AU", render_sample.dist_from_star_au)
                    );
                }
                ScaleRegime::PlanetaryOrbit => {
                    let km = render_sample.alt_radii * planet.radius_km;
                    let expected = if km >= 1_000.0 {
                        format!("{:.0} km", km)
                    } else {
                        format!("{:.1} km", km)
                    };
                    assert_eq!(t.altitude_display, expected);
                }
                ScaleRegime::AtmosphericSurface => {
                    assert!(t.altitude_display.ends_with("AGL"));
                }
            }
        }
    }

    #[test]
    fn spherical_pose_is_orthonormal_at_all_horizon_and_roll_angles() {
        let mut c = CameraController::new();
        for &(yaw, pitch) in &[
            (0.0, 0.0),
            (0.5, 0.3),
            (-1.2, -0.7),
            (std::f64::consts::PI, 1.4),
            (0.0, std::f64::consts::FRAC_PI_2),
        ] {
            let dir = spherical_dir(yaw, pitch);
            assert_unit(dir, "spherical dir");
            for &horizon in &[0.0, 0.2, 0.5, 1.2] {
                for &roll in &[0.0, 0.3, -0.5] {
                    c.apply_spherical_pose(dir, 2.5, horizon, roll);
                    assert!(c.cam_rel_planet.is_finite());
                    assert!((c.cam_rel_planet - dir * 2.5).length() < 1e-12);
                    assert_camera_basis(&c);
                }
            }
        }
    }

    #[test]
    fn velocity_conversions_and_formatting_are_physical() {
        assert_eq!(scale::KM_PER_AU, 149_597_870.7);
        assert_eq!(LIGHT_SPEED_KM_S, 299_792.458);
        assert_eq!(au_per_second_to_km_s(1.0), scale::KM_PER_AU);
        assert!((speed_km_s_to_c(30.0) - 30.0 / 299_792.458).abs() < 1e-15);

        // 30 km/s is ~0.0001 c and must never be fabricated into 1 c.
        let thirty_km_s = format_speed_display(30.0, true);
        assert_eq!(thirty_km_s, "0.0001 c");
        assert_ne!(thirty_km_s, "1 c");

        assert_eq!(format_speed_display(0.0, true), "0.0 km/s");
        assert_eq!(format_speed_display(0.0, false), "0.0 km/s");
        assert_eq!(format_speed_display(-10.0, true), "0.0 km/s");
        assert_eq!(format_speed_display(f64::NAN, true), "0.0 km/s");
        assert_eq!(format_speed_display(f64::INFINITY, false), "0.0 km/s");
        assert_eq!(format_speed_display(LIGHT_SPEED_KM_S, true), "1.00 c");
        assert_eq!(format_speed_display(2.0 * LIGHT_SPEED_KM_S, true), "2.00 c");
        assert_eq!(
            format_speed_display(10.0 * LIGHT_SPEED_KM_S, true),
            "10.0 c"
        );
        assert_eq!(
            format_speed_display(100.0 * LIGHT_SPEED_KM_S, true),
            "100 c"
        );
        assert_eq!(format_speed_display(500.0, false), "500.0 km/s");
        assert_eq!(format_speed_display(2_500.0, false), "2.5 Mm/s");
    }

    #[test]
    fn velocity_smoothing_is_time_based_and_frame_rate_independent() {
        let dt = 1.0 / 60.0;
        let alpha = 1.0 - (-VELOCITY_SMOOTHING_RATE * dt).exp();
        let stepped = smooth_speed(10.0, 100.0, dt);
        assert!((stepped - (10.0 + 90.0 * alpha)).abs() < 1e-12);

        let mut at_60_hz = 0.0;
        for _ in 0..60 {
            at_60_hz = smooth_speed(at_60_hz, 100.0, 1.0 / 60.0);
        }
        let mut at_120_hz = 0.0;
        for _ in 0..120 {
            at_120_hz = smooth_speed(at_120_hz, 100.0, 1.0 / 120.0);
        }
        let mut at_30_hz = 0.0;
        for _ in 0..30 {
            at_30_hz = smooth_speed(at_30_hz, 100.0, 1.0 / 30.0);
        }
        assert!((at_60_hz - at_120_hz).abs() < 1e-9);
        assert!((at_60_hz - at_30_hz).abs() < 1e-9);
        let expected_one_second = 100.0 * (1.0 - (-VELOCITY_SMOOTHING_RATE).exp());
        assert!((at_60_hz - expected_one_second).abs() < 1e-9);
    }

    #[test]
    fn velocity_uses_world_displacement_and_resets_on_reference_change() {
        let universe = test_universe();
        let system = &universe.systems[0];
        let planet = &system.planets[1];

        let mut position_cam = manual_camera(0, 1, 2.0);
        position_cam.sim_time = 10.0;
        position_cam.cam_rel_planet = DVec3::new(0.0, 2.0, 0.0);
        let body_positions = scale::visual_body_positions_au(system, 10.0);
        let visual_radius_au = scale::planet_visual_radius_au(planet.radius_km);
        let expected_pos = body_positions[1] + DVec3::new(0.0, 2.0, 0.0) * visual_radius_au;
        assert!((position_cam.camera_world_position_au(universe) - expected_pos).length() < 1e-12);

        // The camera world position matches the renderer's shared ScaleSample trajectory, including
        // stylized visual radii and visual-orbit framing for tight moons such as Titanis.
        for planet_index in [1usize, 5usize] {
            let system = &universe.systems[0];
            let planet = &system.planets[planet_index];
            let mut render_pose = manual_camera(0, planet_index, 2.0);
            render_pose.sim_time = 12.0;
            render_pose.cam_rel_planet = spherical_dir(0.6, -0.25) * 2.75;
            let visual_positions = scale::visual_body_positions_au(system, render_pose.sim_time);
            let renderer_sample = ScaleSample::derive(
                planet.radius_km,
                visual_positions[planet_index],
                system.galaxy_pos_ly,
                render_pose.cam_rel_planet,
            );
            assert!(
                (render_pose.camera_world_position_au(universe) - renderer_sample.cam_pos_au)
                    .length()
                    < 1e-12,
                "velocity sample frame must match renderer camera position for body {planet_index}"
            );
            if planet_index == 5 {
                assert!(
                    (visual_positions[5] - system.body_position_au(5, render_pose.sim_time))
                        .length()
                        > 1e-6,
                    "Titanis uses the documented moon visual-orbit framing"
                );
            }
        }

        // With a frozen orbit, local camera motion still produces real speed from consecutive samples.
        let mut c = manual_camera(0, 1, 25.0);
        c.time_scale = 0.0;
        c.target_yaw = c.yaw + 0.4;
        c.step(0.05, universe);
        assert_eq!(c.camera_speed_km_s, 0.0, "first sample primes estimator");
        c.step(0.05, universe);
        assert!(c.camera_speed_km_s > 0.0);

        // Switching the focused body (warp midpoint / cinematic cut) discards cross-reference displacement.
        c.planet_index = 3;
        c.alt_radii = 25.0;
        c.target_alt_radii = 25.0;
        c.cam_rel_planet = spherical_dir(0.35, 0.2) * 26.0;
        c.apply_spherical_pose(spherical_dir(0.35, 0.2), 26.0, 0.0, 0.0);
        c.step(0.05, universe);
        assert_eq!(
            c.camera_speed_km_s, 0.0,
            "reference switch must reset the estimator instead of spiking"
        );
        assert_eq!(c.telemetry(universe, 0, 0).speed_display, "0.0 km/s");
        c.step(0.05, universe);
        assert!(c.camera_speed_km_s.is_finite());
    }

    #[test]
    fn velocity_includes_orbital_motion_in_world_space() {
        let universe = test_universe();
        let mut c = manual_camera(0, 1, 2.0);
        c.time_scale = 1.0;
        c.step(0.05, universe);
        let pos_a = c.camera_world_position_au(universe);
        let dt = 0.05;
        c.step(dt, universe);
        let pos_b = c.camera_world_position_au(universe);
        let instant_km_s = au_per_second_to_km_s((pos_b - pos_a).length() / dt);
        let alpha = 1.0 - (-VELOCITY_SMOOTHING_RATE * dt).exp();
        assert!(instant_km_s > 0.0);
        assert!(
            (c.camera_speed_km_s - instant_km_s * alpha).abs()
                <= instant_km_s * alpha * 1e-6 + 1e-6
        );
    }

    #[test]
    fn warp_midpoint_resets_speed_without_spike() {
        let universe = test_universe();
        let mut c = manual_camera(0, 1, 50.0);
        c.time_scale = 0.0;
        c.warp_to(1, 0, 10.0, universe);
        assert_eq!(c.camera_speed_km_s, 0.0);
        assert!(c.last_speed_sample.is_none());

        let mut switched_speed = None;
        for _ in 0..120 {
            let before = (c.system_index, c.planet_index);
            c.step(0.05, universe);
            let after = (c.system_index, c.planet_index);
            assert!(c.camera_speed_km_s.is_finite());
            if after != before {
                switched_speed = Some(c.camera_speed_km_s);
            }
        }
        assert_eq!(
            switched_speed,
            Some(0.0),
            "warp midpoint reference switch must reset instead of spiking"
        );
    }

    #[test]
    fn paused_camera_reports_zero_speed_and_resets_on_resume() {
        let universe = test_universe();
        let mut c = manual_camera(0, 1, 25.0);
        c.time_scale = 1.0;
        c.target_yaw = c.yaw + 0.5;
        c.step(0.05, universe);
        c.step(0.05, universe);
        assert!(c.camera_speed_km_s > 0.0);

        c.set_paused(true);
        assert_eq!(c.camera_speed_km_s, 0.0, "pausing clears speed immediately");
        for _ in 0..3 {
            c.step(0.05, universe);
            assert_eq!(c.camera_speed_km_s, 0.0);
            assert_eq!(c.telemetry(universe, 0, 0).speed_display, "0.0 km/s");
        }

        // Resume: discard the paused gap, then resume measuring real displacement.
        c.set_paused(false);
        c.step(0.05, universe);
        assert_eq!(c.camera_speed_km_s, 0.0);
        c.step(0.05, universe);
        assert!(c.camera_speed_km_s > 0.0);
        assert!(c.camera_speed_km_s.is_finite());
    }

    #[test]
    fn build_render_frame_copies_camera_state() {
        let mut c = manual_camera(0, 1, 2.0);
        c.show_orbits = false;
        c.bloom_strength = 0.75;
        let frame = c.build_render_frame(1280, 720);
        assert_eq!(frame.width, 1280);
        assert_eq!(frame.height, 720);
        assert_eq!(frame.system_index, 0);
        assert_eq!(frame.planet_index, 1);
        assert!((frame.sim_time - c.sim_time).abs() < 1e-12);
        assert!((frame.visual_time - c.visual_time).abs() < 1e-12);
        assert_eq!(frame.cam_rel_planet_radii, c.cam_rel_planet);
        assert_eq!(frame.cam_forward, c.cam_forward);
        assert_eq!(frame.cam_up, c.cam_up);
        assert_eq!(frame.cam_right, c.cam_right);
        assert!((frame.fov_y_rad - c.fov_y_rad).abs() < 1e-12);
        assert!(!frame.show_orbits);
        assert!((frame.bloom_strength - 0.75).abs() < 1e-6);
        assert!(scale::planet_visual_radius_au(85_000.0) > 0.0);
    }

    #[test]
    fn pause_freezes_world_clock_only() {
        let universe = test_universe();
        let mut c = CameraController::new();
        let sim0 = c.sim_time;
        let pose0 = c.cam_rel_planet;
        c.paused = true;

        c.step(0.05, universe);
        assert!(
            (c.sim_time - sim0).abs() < 1e-12,
            "paused world time must not advance"
        );
        assert!((c.real_time - 0.05).abs() < 1e-12);
        assert!((c.visual_time - 0.05).abs() < 1e-12);
        assert!((c.cinematic_time - 0.05).abs() < 1e-9);
        assert!(
            (c.cam_rel_planet - pose0).length() > 1e-6,
            "cinematic director should continue while world time is paused"
        );
        assert_eq!(c.camera_speed_km_s, 0.0, "paused world velocity is zero");

        let frame = c.build_render_frame(640, 360);
        assert!(
            (frame.sim_time - sim0).abs() < 1e-12,
            "world shaders freeze on pause"
        );
        assert!(
            (frame.visual_time - 0.05).abs() < 1e-12,
            "ornament clock keeps running"
        );

        c.paused = false;
        c.step(0.05, universe);
        assert!((c.sim_time - (sim0 + 0.05)).abs() < 1e-9);
    }

    #[test]
    fn time_scale_scales_only_world_clock() {
        let universe = test_universe();
        let mut c = CameraController::new();
        let sim0 = c.sim_time;
        c.time_scale = 10.0;

        c.step(0.04, universe);
        assert!((c.sim_time - wrap_sim_time(sim0 + 0.4)).abs() < 1e-9);
        assert!((c.real_time - 0.04).abs() < 1e-12);
        assert!((c.visual_time - 0.04).abs() < 1e-12);
        assert!((c.cinematic_time - 0.04).abs() < 1e-9);

        let sim_after = c.sim_time;
        c.time_scale = 0.0;
        c.step(0.04, universe);
        assert!(
            (c.sim_time - sim_after).abs() < 1e-12,
            "zero scale freezes world time"
        );
        assert!((c.real_time - 0.08).abs() < 1e-12);
        assert!((c.visual_time - 0.08).abs() < 1e-12);
        assert!((c.cinematic_time - 0.08).abs() < 1e-9);
    }

    #[test]
    fn large_frame_gaps_are_clamped_and_zero_dt_has_no_minimum_step() {
        let universe = test_universe();
        assert_eq!(sanitize_frame_dt(0.0), 0.0);
        assert_eq!(sanitize_frame_dt(-1.0), 0.0);
        assert_eq!(sanitize_frame_dt(f64::NAN), 0.0);
        assert_eq!(sanitize_frame_dt(f64::INFINITY), 0.0);
        assert_eq!(sanitize_frame_dt(10.0), MAX_FRAME_DT_SECONDS);
        assert_eq!(sanitize_frame_dt(0.01), 0.01);

        let mut zero = manual_camera(0, 1, 10.0);
        zero.set_key(1, true);
        let target0 = zero.target_alt_radii;
        zero.step(0.0, universe);
        zero.step(-2.0, universe);
        zero.step(f64::NAN, universe);
        zero.step(f64::INFINITY, universe);
        assert_eq!(zero.sim_time, 0.0);
        assert_eq!(zero.real_time, 0.0);
        assert_eq!(zero.visual_time, 0.0);
        assert_eq!(zero.target_alt_radii, target0, "no synthetic minimum delta");

        zero.camera_speed_km_s = 123.0;
        zero.paused = true;
        zero.step(0.0, universe);
        assert_eq!(
            zero.camera_speed_km_s, 0.0,
            "zero-dt pause clears stale speed"
        );

        let mut gap = manual_camera(0, 1, 10.0);
        gap.set_key(1, true);
        gap.step(10.0, universe);
        let mut bounded = manual_camera(0, 1, 10.0);
        bounded.set_key(1, true);
        bounded.step(MAX_FRAME_DT_SECONDS, universe);

        assert!((gap.real_time - MAX_FRAME_DT_SECONDS).abs() < 1e-12);
        assert!((gap.sim_time - MAX_FRAME_DT_SECONDS).abs() < 1e-12);
        assert!((gap.visual_time - MAX_FRAME_DT_SECONDS).abs() < 1e-12);
        assert!((gap.target_alt_radii - bounded.target_alt_radii).abs() < 1e-12);
        assert!((gap.sim_time - bounded.sim_time).abs() < 1e-12);
    }

    #[test]
    fn deterministic_stepping_and_cinematic_sampler_are_frame_rate_independent() {
        let universe = test_universe();
        let mut coarse = CameraController::new();
        let mut fine = CameraController::new();

        for _ in 0..20 {
            fine.step(0.01, universe);
        }
        for _ in 0..10 {
            coarse.step(0.02, universe);
        }

        assert!((coarse.sim_time - fine.sim_time).abs() < 1e-9);
        assert!((coarse.real_time - fine.real_time).abs() < 1e-12);
        assert!((coarse.visual_time - fine.visual_time).abs() < 1e-12);
        assert!((coarse.cinematic_time - fine.cinematic_time).abs() < 1e-9);
        assert!((coarse.cam_rel_planet - fine.cam_rel_planet).length() < 1e-7);
        assert!((coarse.cam_forward - fine.cam_forward).length() < 1e-7);
        assert!((coarse.alt_radii - fine.alt_radii).abs() < 1e-7);

        let mut sampled = CameraController::new();
        sampled.sim_time = fine.sim_time;
        sampled.sample_cinematic_at(fine.cinematic_time, universe);
        assert!((sampled.cam_rel_planet - fine.cam_rel_planet).length() < 1e-9);
        assert!((sampled.cam_forward - fine.cam_forward).length() < 1e-9);
    }

    #[test]
    fn world_time_wraps_preserving_orbit_rotation_and_bounds() {
        let universe = test_universe();
        let mut c = manual_camera(0, 1, 10.0);
        let start = SIM_TIME_WRAP_SECONDS - 0.05;
        c.sim_time = start;
        c.time_scale = 2.0;
        c.step(0.05, universe);
        assert!(c.sim_time >= 0.0 && c.sim_time < SIM_TIME_WRAP_SECONDS);
        assert!((c.sim_time - wrap_sim_time(start + 0.1)).abs() < 1e-9);

        let system = &universe.systems[0];
        let expected = system.body_position_au(1, start + 0.1);
        let actual = system.body_position_au(1, c.sim_time);
        assert!((expected - actual).length() < 1e-9);
        let expected_visual = scale::visual_body_position_au(system, 1, start + 0.1);
        let actual_visual = scale::visual_body_position_au(system, 1, c.sim_time);
        assert!((expected_visual - actual_visual).length() < 1e-9);

        c.time_scale = 200.0;
        for _ in 0..100 {
            c.step(MAX_FRAME_DT_SECONDS, universe);
        }
        assert!(c.sim_time.is_finite());
        assert!((0.0..SIM_TIME_WRAP_SECONDS).contains(&c.sim_time));
    }

    #[test]
    fn visual_clock_wraps_without_twinkle_phase_jump() {
        let universe = test_universe();
        let eps = 1e-6;
        let t0 = VISUAL_TIME_WRAP_SECONDS - eps;
        let t1 = eps;
        for rate in [2.4_f64, 3.1_f64] {
            assert!(((t1 * rate).sin() - (t0 * rate).sin()).abs() < 1e-5);
        }

        let mut c = manual_camera(0, 1, 10.0);
        c.real_time = VISUAL_TIME_WRAP_SECONDS - 0.01;
        c.visual_time = c.real_time;
        c.step(0.02, universe);
        assert!((0.0..VISUAL_TIME_WRAP_SECONDS).contains(&c.visual_time));
        assert!((c.visual_time - 0.01).abs() < 1e-9);
    }

    #[test]
    fn velocity_remains_continuous_across_wrap_and_pause_zero_dt() {
        let universe = test_universe();
        let mut baseline = manual_camera(0, 1, 2.0);
        baseline.sim_time = 12.0;
        baseline.step(0.05, universe);
        baseline.step(0.05, universe);
        let baseline_speed = baseline.camera_speed_km_s;
        assert!(baseline_speed.is_finite() && baseline_speed > 0.0);

        let mut crossing = manual_camera(0, 1, 2.0);
        crossing.sim_time = SIM_TIME_WRAP_SECONDS - 0.04;
        crossing.step(0.05, universe);
        assert_eq!(
            crossing.camera_speed_km_s, 0.0,
            "first sample primes after wrap"
        );
        crossing.step(0.05, universe);
        crossing.step(0.05, universe);
        assert!(crossing.camera_speed_km_s.is_finite());
        assert!(
            crossing.camera_speed_km_s > baseline_speed * 0.5
                && crossing.camera_speed_km_s < baseline_speed * 2.0,
            "wrap crossing must not spike velocity: {} vs baseline {}",
            crossing.camera_speed_km_s,
            baseline_speed
        );
    }
}
