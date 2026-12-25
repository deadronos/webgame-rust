//! Shared frame-delta sanitization and deterministic world/visual clock wrapping.
//!
//! These policies are pure simulation state shared by the camera controller, tests, and
//! (indirectly) the renderer via `sim::frame::RenderFrame`; they have no WebGL dependency.

/// Hard ceiling for one wall-clock frame delta (seconds), shared with `galaxyClient.ts`.
/// There is intentionally no minimum delta: a zero/suspended frame advances nothing.
pub const MAX_FRAME_DT_SECONDS: f64 = 0.08;

/// Largest camera integration substep (seconds). Any accepted frame delta is divided into equal
/// bounded substeps so camera filters/clearance stay stable when frame rate changes.
pub const MAX_SUBSTEP_SECONDS: f64 = 1.0 / 120.0;

/// Authored angular-rate grid (rad/s). Every orbit, rotation and world-shader rate is an integer
/// multiple of this grid so the world clock can wrap without a phase jump.
pub const SIM_RATE_GRID: f64 = 0.0005;

/// Upper clamp for the world/simulation time-scale multiplier accepted by the engine.
pub const MAX_TIME_SCALE: f64 = 200.0;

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
