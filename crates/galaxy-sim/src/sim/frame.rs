use glam::DVec3;

/// Camera pose & scale parameters passed into the multi-scale WebGL2 renderer each frame.
#[derive(Clone, Debug)]
pub struct RenderFrame {
    pub width: i32,
    pub height: i32,
    /// World/simulation clock (wrapped, pause/time-scale aware): world geometry and world shaders.
    pub sim_time: f64,
    /// Visual/ornament clock (wrapped wall time): decorative starfield/galaxy twinkle only.
    pub visual_time: f64,
    /// Monotonic wall clock in seconds (never paused/scaled/wrapped): LOD handoff and patch
    /// crossfade timing. Not used for world animation.
    pub real_time: f64,
    pub system_index: usize,
    pub planet_index: usize,
    /// Camera position in planet-local normalized radii (`1.0` = focused planet radius), in world (unrotated) axes.
    pub cam_rel_planet_radii: DVec3,
    /// Unit forward, up, right camera basis vectors in world space.
    pub cam_forward: DVec3,
    pub cam_up: DVec3,
    pub cam_right: DVec3,
    pub fov_y_rad: f64,
    pub show_orbits: bool,
    pub bloom_strength: f32,
}
