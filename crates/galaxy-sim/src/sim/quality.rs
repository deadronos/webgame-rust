//! Single-source render quality tiers, adaptive frame-time scaling, and capability helpers.
//!
//! This module is deterministic and headless: it owns the per-tier cost profiles, the
//! frame-time hysteresis state machine, and pure capability/size clamping used by the
//! renderer, telemetry, and HUD metadata. No GL calls or `web_sys` imports live here.

use serde::Serialize;
use ts_rs::TS;

use crate::sim::terrain::MAX_QUADTREE_DEPTH;

/// Storage key used by the TypeScript client to persist the user's selected tier.
pub const QUALITY_PERSISTENCE_KEY: &str = "aether.qualityTier";

/// Default quality tier: preserves the authored full-detail look and DPR cap.
pub const DEFAULT_QUALITY_TIER: QualityTier = QualityTier::High;
/// Sensible default when no preference is stored and the primary pointer is coarse.
pub const COARSE_POINTER_QUALITY_TIER: QualityTier = QualityTier::Balanced;

/// Adaptive frame-time budget (milliseconds): a sustained 60 Hz frame budget.
pub const ADAPTIVE_BUDGET_MS: f64 = 16.7;
/// Sustained over-budget time before stepping internal resolution/detail down one level.
pub const ADAPTIVE_DOWNGRADE_MS: f64 = 600.0;
/// Sustained comfortable under-budget time before restoring one level.
pub const ADAPTIVE_UPGRADE_MS: f64 = 2_000.0;
/// Minimum settle time after any adaptive change to prevent oscillation.
pub const ADAPTIVE_COOLDOWN_MS: f64 = 400.0;
/// Must be below this fraction of the budget to begin restoring.
pub const ADAPTIVE_RESTORE_RATIO: f64 = 0.72;
/// Time constant (milliseconds) for exponential frame-time smoothing.
pub const ADAPTIVE_SMOOTHING_TAU_MS: f64 = 140.0;
/// Maximum adaptive downgrade steps.
pub const ADAPTIVE_MAX_LEVEL: u8 = 3;

/// Internal-resolution multipliers applied by each adaptive level (level 0 = full tier scale).
pub const ADAPTIVE_SCALE_STEPS: [f64; 4] = [1.0, 0.82, 0.68, 0.56];
/// Shader detail multipliers applied by each adaptive level (first step keeps authored detail,
/// deeper steps trim octaves and disable micro-bump).
pub const ADAPTIVE_DETAIL_STEPS: [f64; 4] = [1.0, 1.0, 0.66, 0.33];

/// Upper bound on patch builds requested per frame by any tier.
pub const MAX_PATCH_BUILD_BUDGET: usize = 20;

/// WebGL2 guarantees at least this `MAX_TEXTURE_SIZE`; used when the query is unavailable.
pub const DEFAULT_MAX_TEXTURE_SIZE: u32 = 2048;
/// Defensive upper clamp for queried `MAX_TEXTURE_SIZE` (keeps render sizes sane on odd drivers).
pub const HARD_MAX_TEXTURE_SIZE: u32 = 16_384;

/// User-selectable render quality tier. Values are semantic snake_case tags, never labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum QualityTier {
    Performance,
    Balanced,
    High,
    Ultra,
}

impl QualityTier {
    pub const ALL: [Self; 4] = [Self::Performance, Self::Balanced, Self::High, Self::Ultra];

    /// Numeric level accepted by `set_quality_tier` (ascending cost: 0..=3).
    pub const fn level(self) -> u32 {
        match self {
            Self::Performance => 0,
            Self::Balanced => 1,
            Self::High => 2,
            Self::Ultra => 3,
        }
    }

    pub fn from_level(level: u32) -> Option<Self> {
        match level {
            0 => Some(Self::Performance),
            1 => Some(Self::Balanced),
            2 => Some(Self::High),
            3 => Some(Self::Ultra),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Performance => "Performance",
            Self::Balanced => "Balanced",
            Self::High => "High",
            Self::Ultra => "Ultra",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Performance => {
                "Lean render scale, quarter-res bloom, reduced detail and star density"
            }
            Self::Balanced => {
                "Slightly reduced scale and detail with lighter bloom and quadtree budgets"
            }
            Self::High => {
                "Default full-detail look: 100% scale, DPR cap 2, half-res bloom, full terrain"
            }
            Self::Ultra => "Maximum DPR headroom with extra bloom blur iterations and patch budget",
        }
    }

    pub const fn announcement(self) -> &'static str {
        match self {
            Self::Performance => "Quality set to Performance",
            Self::Balanced => "Quality set to Balanced",
            Self::High => "Quality set to High",
            Self::Ultra => "Quality set to Ultra",
        }
    }

    /// Complete cost profile for this tier (before adaptive scaling).
    pub const fn profile(self) -> QualityProfile {
        match self {
            Self::Performance => QualityProfile {
                tier: self,
                dpr_cap: 1.0,
                render_scale: 0.62,
                min_render_scale: 0.36,
                bloom_scale: 0.25,
                bloom_iterations: 1,
                terrain_detail: 0.0,
                terrain_bump: false,
                sky_detail: 0.0,
                star_fraction: 0.45,
                nebula_fraction: 0.5,
                sky_star_fraction: 0.55,
                point_scale: 0.7,
                point_clamp: 14.0,
                nebula_point_scale: 0.55,
                nebula_point_clamp: 160.0,
                sky_point_clamp: 2.8,
                max_quadtree_depth: 8,
                max_patch_builds: 6,
                patch_grid_res: 9,
            },
            Self::Balanced => QualityProfile {
                tier: self,
                dpr_cap: 1.5,
                render_scale: 0.82,
                min_render_scale: 0.45,
                bloom_scale: 0.35,
                bloom_iterations: 1,
                terrain_detail: 0.66,
                terrain_bump: true,
                sky_detail: 0.66,
                star_fraction: 0.72,
                nebula_fraction: 0.75,
                sky_star_fraction: 0.78,
                point_scale: 0.86,
                point_clamp: 20.0,
                nebula_point_scale: 0.8,
                nebula_point_clamp: 280.0,
                sky_point_clamp: 3.6,
                max_quadtree_depth: 10,
                max_patch_builds: 10,
                patch_grid_res: 13,
            },
            Self::High => QualityProfile {
                tier: self,
                dpr_cap: 2.0,
                render_scale: 1.0,
                min_render_scale: 0.56,
                bloom_scale: 0.5,
                bloom_iterations: 2,
                terrain_detail: 1.0,
                terrain_bump: true,
                sky_detail: 1.0,
                star_fraction: 1.0,
                nebula_fraction: 1.0,
                sky_star_fraction: 1.0,
                point_scale: 1.0,
                point_clamp: 26.0,
                nebula_point_scale: 1.0,
                nebula_point_clamp: 420.0,
                sky_point_clamp: 4.5,
                max_quadtree_depth: MAX_QUADTREE_DEPTH,
                max_patch_builds: 16,
                patch_grid_res: 17,
            },
            Self::Ultra => QualityProfile {
                tier: self,
                dpr_cap: 3.0,
                render_scale: 1.0,
                min_render_scale: 0.6,
                bloom_scale: 0.5,
                bloom_iterations: 3,
                terrain_detail: 1.0,
                terrain_bump: true,
                sky_detail: 1.0,
                star_fraction: 1.0,
                nebula_fraction: 1.0,
                sky_star_fraction: 1.0,
                point_scale: 1.08,
                point_clamp: 26.0,
                nebula_point_scale: 1.06,
                nebula_point_clamp: 420.0,
                sky_point_clamp: 4.8,
                max_quadtree_depth: MAX_QUADTREE_DEPTH,
                max_patch_builds: 20,
                patch_grid_res: 17,
            },
        }
    }
}

/// Renderer cost knobs for a quality tier (before adaptive scaling).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QualityProfile {
    pub tier: QualityTier,
    pub dpr_cap: f64,
    /// Internal scene render scale relative to the canvas backing store.
    pub render_scale: f64,
    /// Lowest internal scale allowed after adaptive downgrades.
    pub min_render_scale: f64,
    /// Bloom target size as a fraction of the internal render target (0.5 = half-res).
    pub bloom_scale: f64,
    /// Number of horizontal+vertical Gaussian blur iterations.
    pub bloom_iterations: u8,
    /// Terrain fragment detail (0..=1): maps to 1..=4 FBM octaves and bump gating.
    pub terrain_detail: f64,
    /// Whether the terrain micro-normal finite-difference bump is evaluated.
    pub terrain_bump: bool,
    /// Sky dome fragment detail (0..=1): maps to 1..=4 FBM octaves.
    pub sky_detail: f64,
    /// Fraction of galaxy stars submitted to the GPU (1.0 = all).
    pub star_fraction: f64,
    /// Fraction of nebula billboards submitted.
    pub nebula_fraction: f64,
    /// Fraction of deep-sky background stars submitted.
    pub sky_star_fraction: f64,
    /// Galaxy star point-size multiplier.
    pub point_scale: f64,
    /// Galaxy star maximum point-size clamp in pixels.
    pub point_clamp: f32,
    /// Nebula billboard size multiplier.
    pub nebula_point_scale: f64,
    /// Nebula billboard maximum point-size clamp in pixels.
    pub nebula_point_clamp: f32,
    /// Sky star maximum point-size clamp in pixels.
    pub sky_point_clamp: f32,
    /// Maximum quadtree subdivision depth (bounded by `MAX_QUADTREE_DEPTH`).
    pub max_quadtree_depth: u8,
    /// Maximum new terrain patches built per frame.
    pub max_patch_builds: usize,
    /// Terrain patch grid resolution per edge (odd; `PATCH_GRID_RES` = 17 is full detail).
    pub patch_grid_res: usize,
}

/// Adaptive scaling mode reported in telemetry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum AdaptiveState {
    /// Running at the selected tier's configured scale (no adaptive reduction).
    Steady,
    /// Holding a reduced internal scale/detail after sustained over-budget frames.
    Throttled,
    /// Reduced, and currently accumulating under-budget time toward restoring a level.
    Recovering,
}

/// Transition emitted by the adaptive scaler when its level changes (used in tests).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdaptiveChange {
    Downgraded(u8),
    Restored(u8),
}

/// Frame-time hysteresis state machine for adaptive internal resolution/detail.
#[derive(Clone, Debug, PartialEq)]
pub struct AdaptiveScaler {
    level: u8,
    smoothed_frame_ms: f64,
    over_budget_ms: f64,
    under_budget_ms: f64,
    cooldown_ms: f64,
}

impl AdaptiveScaler {
    pub fn new() -> Self {
        Self {
            level: 0,
            smoothed_frame_ms: ADAPTIVE_BUDGET_MS,
            over_budget_ms: 0.0,
            under_budget_ms: 0.0,
            cooldown_ms: 0.0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    #[cfg(test)]
    pub fn level(&self) -> u8 {
        self.level
    }

    pub fn smoothed_frame_ms(&self) -> f64 {
        self.smoothed_frame_ms
    }

    pub fn scale_multiplier(&self) -> f64 {
        ADAPTIVE_SCALE_STEPS[usize::from(self.level).min(ADAPTIVE_MAX_LEVEL as usize)]
    }

    pub fn detail_multiplier(&self) -> f64 {
        ADAPTIVE_DETAIL_STEPS[usize::from(self.level).min(ADAPTIVE_MAX_LEVEL as usize)]
    }

    pub fn state(&self) -> AdaptiveState {
        if self.level == 0 {
            AdaptiveState::Steady
        } else if self.under_budget_ms > 0.0
            && self.smoothed_frame_ms < ADAPTIVE_BUDGET_MS * ADAPTIVE_RESTORE_RATIO
        {
            AdaptiveState::Recovering
        } else {
            AdaptiveState::Throttled
        }
    }

    /// Record one sanitized frame interval in milliseconds. Non-finite/non-positive deltas are
    /// ignored so suspended tabs or paused zero-dt frames never affect adaptation.
    pub fn record_frame(&mut self, frame_ms: f64) -> Option<AdaptiveChange> {
        if !frame_ms.is_finite() || frame_ms <= 0.0 {
            return None;
        }
        // Keep a single pathological gap from poisoning smoothing/timers.
        let dt_ms = frame_ms.min(250.0);
        let alpha = 1.0 - (-dt_ms / ADAPTIVE_SMOOTHING_TAU_MS).exp();
        self.smoothed_frame_ms += alpha * (dt_ms - self.smoothed_frame_ms);

        if self.cooldown_ms > 0.0 {
            self.cooldown_ms = (self.cooldown_ms - dt_ms).max(0.0);
            self.over_budget_ms = 0.0;
            self.under_budget_ms = 0.0;
            return None;
        }

        let over_threshold = ADAPTIVE_BUDGET_MS;
        let restore_threshold = ADAPTIVE_BUDGET_MS * ADAPTIVE_RESTORE_RATIO;

        if self.smoothed_frame_ms > over_threshold {
            self.under_budget_ms = 0.0;
            if self.level < ADAPTIVE_MAX_LEVEL {
                self.over_budget_ms += dt_ms;
                if self.over_budget_ms >= ADAPTIVE_DOWNGRADE_MS {
                    self.level += 1;
                    self.over_budget_ms = 0.0;
                    self.cooldown_ms = ADAPTIVE_COOLDOWN_MS;
                    return Some(AdaptiveChange::Downgraded(self.level));
                }
            }
        } else if self.smoothed_frame_ms < restore_threshold && self.level > 0 {
            self.over_budget_ms = 0.0;
            self.under_budget_ms += dt_ms;
            if self.under_budget_ms >= ADAPTIVE_UPGRADE_MS {
                self.level -= 1;
                self.under_budget_ms = 0.0;
                self.cooldown_ms = ADAPTIVE_COOLDOWN_MS;
                return Some(AdaptiveChange::Restored(self.level));
            }
        } else {
            // Dead band between restore and over-budget thresholds: require fresh sustained time.
            self.over_budget_ms = 0.0;
            self.under_budget_ms = 0.0;
        }
        None
    }
}

impl Default for AdaptiveScaler {
    fn default() -> Self {
        Self::new()
    }
}

/// Quality tier + adaptive scaler combined; produces effective per-frame render knobs.
#[derive(Clone, Debug, PartialEq)]
pub struct QualitySettings {
    tier: QualityTier,
    adaptive: AdaptiveScaler,
}

impl QualitySettings {
    pub fn new() -> Self {
        Self::with_tier(DEFAULT_QUALITY_TIER)
    }

    pub fn with_tier(tier: QualityTier) -> Self {
        Self {
            tier,
            adaptive: AdaptiveScaler::new(),
        }
    }

    pub fn tier(&self) -> QualityTier {
        self.tier
    }

    /// Change the selected tier. Returns true when the tier actually changed (callers should
    /// drop cached tier-dependent GPU structures such as the terrain quadtree).
    pub fn set_tier(&mut self, tier: QualityTier) -> bool {
        if self.tier == tier {
            return false;
        }
        self.tier = tier;
        self.adaptive.reset();
        true
    }

    pub fn record_frame_ms(&mut self, frame_ms: f64) -> Option<AdaptiveChange> {
        self.adaptive.record_frame(frame_ms)
    }

    #[cfg(test)]
    pub fn adaptive_level(&self) -> u8 {
        self.adaptive.level()
    }

    pub fn adaptive_scale(&self) -> f64 {
        self.adaptive.scale_multiplier()
    }

    pub fn adaptive_state(&self) -> AdaptiveState {
        self.adaptive.state()
    }

    pub fn smoothed_frame_ms(&self) -> f64 {
        self.adaptive.smoothed_frame_ms()
    }

    /// Effective profile with adaptive multipliers applied, clamped to tier bounds.
    pub fn effective_profile(&self) -> QualityProfile {
        let mut profile = self.tier.profile();
        let detail_mult = self.adaptive.detail_multiplier();
        profile.render_scale = (profile.render_scale * self.adaptive.scale_multiplier())
            .clamp(profile.min_render_scale, 1.0);
        profile.terrain_detail = (profile.terrain_detail * detail_mult).clamp(0.0, 1.0);
        profile.sky_detail = (profile.sky_detail * detail_mult).clamp(0.0, 1.0);
        if profile.terrain_detail < 0.5 {
            profile.terrain_bump = false;
        }
        profile
    }
}

impl Default for QualitySettings {
    fn default() -> Self {
        Self::new()
    }
}

/// Runtime quality/capability snapshot carried into telemetry for the HUD.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderQualityStatus {
    pub tier: QualityTier,
    pub render_scale: f64,
    pub adaptive_scale: f64,
    pub adaptive_state: AdaptiveState,
    pub frame_time_ms: f64,
    pub hdr_enabled: bool,
    pub max_texture_size: u32,
}

impl RenderQualityStatus {
    /// Steady High-tier status used by focused unit tests that do not construct a renderer.
    #[cfg(test)]
    pub fn steady_default() -> Self {
        Self {
            tier: DEFAULT_QUALITY_TIER,
            render_scale: 1.0,
            adaptive_scale: 1.0,
            adaptive_state: AdaptiveState::Steady,
            frame_time_ms: 0.0,
            hdr_enabled: true,
            max_texture_size: DEFAULT_MAX_TEXTURE_SIZE,
        }
    }
}

/// Detected WebGL2 capabilities that constrain quality/render-target sizing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderCapabilities {
    pub max_texture_size: u32,
    /// True when `EXT_color_buffer_float` enables `RGBA16F` HDR render targets.
    pub float_render_targets: bool,
}

impl RenderCapabilities {
    /// Resolve capabilities from a raw `MAX_TEXTURE_SIZE` query and float-target support.
    /// Missing/invalid queries fall back to the WebGL2 guaranteed minimum (2048).
    pub fn detect(raw_max_texture_size: Option<f64>, float_render_targets: bool) -> Self {
        let max_texture_size = raw_max_texture_size
            .filter(|value| value.is_finite() && *value >= 1.0)
            .map(|value| value.floor() as u32)
            .unwrap_or(DEFAULT_MAX_TEXTURE_SIZE)
            .clamp(512, HARD_MAX_TEXTURE_SIZE);
        Self {
            max_texture_size,
            float_render_targets,
        }
    }

    pub fn hdr_enabled(&self) -> bool {
        self.float_render_targets
    }

    /// Clamp an internal scene target size for the given canvas backing size + render scale.
    /// Oversized targets are scaled down uniformly so aspect ratio is preserved.
    pub fn scene_size(&self, canvas_w: i32, canvas_h: i32, render_scale: f64) -> (i32, i32) {
        let scale = if render_scale.is_finite() {
            render_scale.clamp(0.1, 1.0)
        } else {
            1.0
        };
        let max_dim = self.max_texture_size as f64;
        let raw_w = (canvas_w.max(1) as f64) * scale;
        let raw_h = (canvas_h.max(1) as f64) * scale;
        let fit = (max_dim / raw_w.max(1.0))
            .min(max_dim / raw_h.max(1.0))
            .min(1.0);
        let w = (raw_w * fit).round().clamp(2.0, max_dim) as i32;
        let h = (raw_h * fit).round().clamp(2.0, max_dim) as i32;
        (w, h)
    }

    /// Clamp a derived bloom target size to at least 2x2 and at most `max_texture_size`.
    pub fn clamp_target_size(&self, width: i32, height: i32) -> (i32, i32) {
        let max_dim = self.max_texture_size as i32;
        (width.clamp(2, max_dim), height.clamp(2, max_dim))
    }
}

/// Scale a static point-mesh draw count by a quality fraction (always keeps at least one point).
pub fn scaled_draw_count(total: i32, fraction: f64) -> i32 {
    if total <= 0 {
        return 0;
    }
    let clamped = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let scaled = ((total as f64) * clamped).round() as i32;
    scaled.clamp(1, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_const(
        scaler: &mut AdaptiveScaler,
        frame_ms: f64,
        duration_ms: f64,
    ) -> Vec<AdaptiveChange> {
        let mut changes = Vec::new();
        let mut elapsed = 0.0;
        while elapsed < duration_ms {
            if let Some(change) = scaler.record_frame(frame_ms) {
                changes.push(change);
            }
            elapsed += frame_ms;
        }
        changes
    }

    #[test]
    fn tiers_cover_all_levels_and_default_preserves_full_detail() {
        assert_eq!(QualityTier::ALL.len(), 4);
        for (idx, tier) in QualityTier::ALL.into_iter().enumerate() {
            assert_eq!(tier.level(), idx as u32);
            assert_eq!(QualityTier::from_level(idx as u32), Some(tier));
            assert!(!tier.label().is_empty());
            assert!(!tier.description().is_empty());
            assert!(!tier.announcement().is_empty());
            let profile = tier.profile();
            assert_eq!(profile.tier, tier);
            assert!(profile.dpr_cap >= 1.0 && profile.dpr_cap <= 3.0);
            assert!(profile.render_scale > 0.0 && profile.render_scale <= 1.0);
            assert!(profile.min_render_scale > 0.0);
            assert!(profile.min_render_scale <= profile.render_scale);
            assert!(profile.bloom_scale > 0.0 && profile.bloom_scale <= 0.5);
            assert!(profile.bloom_iterations >= 1 && profile.bloom_iterations <= 3);
            assert!((0.0..=1.0).contains(&profile.terrain_detail));
            assert!((0.0..=1.0).contains(&profile.sky_detail));
            for fraction in [
                profile.star_fraction,
                profile.nebula_fraction,
                profile.sky_star_fraction,
            ] {
                assert!(fraction > 0.0 && fraction <= 1.0);
            }
            assert!(profile.point_scale > 0.0);
            assert!(profile.point_clamp > 0.0);
            assert!(profile.nebula_point_scale > 0.0);
            assert!(profile.nebula_point_clamp > 0.0);
            assert!(profile.sky_point_clamp > 0.0);
            assert!(profile.max_quadtree_depth <= MAX_QUADTREE_DEPTH);
            assert!(profile.max_patch_builds > 0);
            assert!(profile.max_patch_builds <= MAX_PATCH_BUILD_BUDGET);
            assert!(profile.patch_grid_res >= 9 && profile.patch_grid_res <= 17);
            assert_eq!(profile.patch_grid_res % 2, 1);
        }
        assert_eq!(QualityTier::from_level(4), None);
        assert_eq!(DEFAULT_QUALITY_TIER, QualityTier::High);
        assert_eq!(COARSE_POINTER_QUALITY_TIER, QualityTier::Balanced);

        let high = QualityTier::High.profile();
        // High keeps the pre-existing authored look/behavior.
        assert_eq!(high.dpr_cap, 2.0);
        assert_eq!(high.render_scale, 1.0);
        assert_eq!(high.bloom_scale, 0.5);
        assert_eq!(high.bloom_iterations, 2);
        assert_eq!(high.terrain_detail, 1.0);
        assert!(high.terrain_bump);
        assert_eq!(high.sky_detail, 1.0);
        assert_eq!(high.star_fraction, 1.0);
        assert_eq!(high.nebula_fraction, 1.0);
        assert_eq!(high.sky_star_fraction, 1.0);
        assert_eq!(high.point_scale, 1.0);
        assert_eq!(high.point_clamp, 26.0);
        assert_eq!(high.nebula_point_clamp, 420.0);
        assert_eq!(high.sky_point_clamp, 4.5);
        assert_eq!(high.max_quadtree_depth, MAX_QUADTREE_DEPTH);
        assert_eq!(high.max_patch_builds, 16);
        assert_eq!(high.patch_grid_res, 17);
    }

    #[test]
    fn lower_tiers_materially_reduce_render_cost_and_ultra_increases_headroom() {
        let performance = QualityTier::Performance.profile();
        let balanced = QualityTier::Balanced.profile();
        let high = QualityTier::High.profile();
        let ultra = QualityTier::Ultra.profile();

        assert!(performance.render_scale < balanced.render_scale);
        assert!(balanced.render_scale < high.render_scale);
        assert_eq!(high.render_scale, ultra.render_scale);

        assert!(performance.dpr_cap < balanced.dpr_cap);
        assert!(balanced.dpr_cap < high.dpr_cap);
        assert!(high.dpr_cap < ultra.dpr_cap);

        assert!(performance.bloom_scale < balanced.bloom_scale);
        assert!(balanced.bloom_scale < high.bloom_scale);
        assert!(performance.bloom_iterations < high.bloom_iterations);
        assert!(high.bloom_iterations < ultra.bloom_iterations);

        assert!(performance.terrain_detail < balanced.terrain_detail);
        assert!(balanced.terrain_detail < high.terrain_detail);
        assert!(!performance.terrain_bump && balanced.terrain_bump);
        assert!(performance.sky_detail < balanced.sky_detail);
        assert!(balanced.sky_detail < high.sky_detail);

        for lower in [performance, balanced] {
            assert!(lower.star_fraction < high.star_fraction);
            assert!(lower.nebula_fraction < high.nebula_fraction);
            assert!(lower.sky_star_fraction < high.sky_star_fraction);
            assert!(lower.point_scale < high.point_scale);
            assert!(lower.point_clamp < high.point_clamp);
            assert!(lower.nebula_point_scale < high.nebula_point_scale);
            assert!(lower.nebula_point_clamp < high.nebula_point_clamp);
            assert!(lower.sky_point_clamp < high.sky_point_clamp);
        }

        assert!(performance.max_quadtree_depth < balanced.max_quadtree_depth);
        assert!(balanced.max_quadtree_depth < high.max_quadtree_depth);
        assert!(performance.max_patch_builds < balanced.max_patch_builds);
        assert!(balanced.max_patch_builds < high.max_patch_builds);
        assert!(high.max_patch_builds < ultra.max_patch_builds);
        assert!(performance.patch_grid_res < balanced.patch_grid_res);
        assert!(balanced.patch_grid_res < high.patch_grid_res);
        assert_eq!(high.patch_grid_res, ultra.patch_grid_res);

        assert!(ultra.point_scale > high.point_scale);
        assert!(ultra.nebula_point_scale > high.nebula_point_scale);
        assert!(ultra.sky_point_clamp > high.sky_point_clamp);
    }

    #[test]
    fn adaptive_scaler_hysteresis_downgrades_and_restores_without_oscillation() {
        let mut scaler = AdaptiveScaler::new();
        assert_eq!(scaler.level(), 0);
        assert_eq!(scaler.state(), AdaptiveState::Steady);
        assert_eq!(scaler.scale_multiplier(), 1.0);

        // Invalid deltas are ignored.
        assert_eq!(scaler.record_frame(f64::NAN), None);
        assert_eq!(scaler.record_frame(-5.0), None);
        assert_eq!(scaler.record_frame(0.0), None);
        assert_eq!(scaler.level(), 0);

        // A brief spike must not trigger a downgrade.
        assert!(feed_const(&mut scaler, 45.0, 300.0).is_empty());
        assert_eq!(scaler.level(), 0);

        // Sustained over-budget frames step down one level at a time.
        let changes = feed_const(&mut scaler, 42.0, 1_100.0);
        assert_eq!(
            changes.first().copied(),
            Some(AdaptiveChange::Downgraded(1))
        );
        assert!(scaler.level() >= 1);
        assert!(
            scaler.state() == AdaptiveState::Throttled
                || scaler.state() == AdaptiveState::Recovering
        );

        // Continue over budget until the cap is reached; never exceeds max level.
        let changes = feed_const(&mut scaler, 42.0, 6_000.0);
        assert!(!changes.is_empty());
        assert_eq!(scaler.level(), ADAPTIVE_MAX_LEVEL);
        assert_eq!(scaler.scale_multiplier(), ADAPTIVE_SCALE_STEPS[3]);
        assert_eq!(scaler.detail_multiplier(), ADAPTIVE_DETAIL_STEPS[3]);

        // Frames in the dead band (between restore threshold and budget) never restore.
        let dead_band = ADAPTIVE_BUDGET_MS * 0.86;
        assert!(feed_const(&mut scaler, dead_band, 4_000.0).is_empty());
        assert_eq!(scaler.level(), ADAPTIVE_MAX_LEVEL);

        // Sustained comfortable frames restore cautiously (one step at a time, with cooldown).
        let mut restoring = AdaptiveScaler::with_level_for_test(ADAPTIVE_MAX_LEVEL);
        let changes = feed_const(&mut restoring, 9.0, 2_700.0);
        assert_eq!(
            changes,
            vec![AdaptiveChange::Restored(ADAPTIVE_MAX_LEVEL - 1)]
        );
        assert_eq!(restoring.level(), ADAPTIVE_MAX_LEVEL - 1);

        // Alternating under-budget/dead-band frames never reach the sustained restore window
        // (even once smoothing crosses under the restore threshold, timers reset).
        let mut oscillating = AdaptiveScaler::with_level_for_test(2);
        for i in 0..200 {
            let frame = if i % 2 == 0 { 11.0 } else { 15.0 };
            assert_eq!(oscillating.record_frame(frame), None);
        }
        assert_eq!(oscillating.level(), 2);
        assert_eq!(oscillating.state(), AdaptiveState::Throttled);
    }

    #[test]
    fn adaptive_state_reports_recovering_when_under_budget_accumulates() {
        let mut scaler = AdaptiveScaler::with_level_for_test(1);
        let mut saw_recovering = false;
        for _ in 0..200 {
            scaler.record_frame(8.0);
            if scaler.state() == AdaptiveState::Recovering {
                saw_recovering = true;
                break;
            }
        }
        assert!(
            saw_recovering,
            "under-budget frames should report recovering"
        );
        assert_eq!(scaler.level(), 1);

        let mut changes = Vec::new();
        for _ in 0..2_000 {
            if let Some(change) = scaler.record_frame(8.0) {
                changes.push(change);
            }
            if scaler.level() == 0 {
                break;
            }
        }
        assert_eq!(changes, vec![AdaptiveChange::Restored(0)]);
        assert_eq!(scaler.level(), 0);
        assert_eq!(scaler.state(), AdaptiveState::Steady);
    }

    impl AdaptiveScaler {
        fn with_level_for_test(level: u8) -> Self {
            Self {
                level,
                smoothed_frame_ms: ADAPTIVE_BUDGET_MS * 0.8,
                over_budget_ms: 0.0,
                under_budget_ms: 0.0,
                cooldown_ms: 0.0,
            }
        }
    }

    #[test]
    fn quality_settings_tier_switch_resets_adaptive_and_clamps_effective_profile() {
        let mut settings = QualitySettings::new();
        assert_eq!(settings.tier(), QualityTier::High);
        assert_eq!(settings.effective_profile().render_scale, 1.0);

        for _ in 0..300 {
            settings.record_frame_ms(50.0);
        }
        assert_eq!(settings.adaptive_level(), ADAPTIVE_MAX_LEVEL);
        let reduced = settings.effective_profile();
        assert_eq!(
            reduced.render_scale,
            QualityTier::High.profile().min_render_scale
        );
        assert!(reduced.terrain_detail < 1.0);
        assert!(!reduced.terrain_bump);

        // Selecting the same tier is a no-op; a new tier resets adaptive reduction.
        assert!(!settings.set_tier(QualityTier::High));
        assert_eq!(settings.adaptive_level(), ADAPTIVE_MAX_LEVEL);
        assert!(settings.set_tier(QualityTier::Performance));
        assert_eq!(settings.adaptive_level(), 0);
        assert_eq!(settings.adaptive_state(), AdaptiveState::Steady);
        let perf = settings.effective_profile();
        assert_eq!(
            perf.render_scale,
            QualityTier::Performance.profile().render_scale
        );
        assert!(!perf.terrain_bump);

        // A corrupted/finite record never produces NaN profiles.
        settings.record_frame_ms(f64::INFINITY);
        assert!(settings.effective_profile().render_scale.is_finite());
    }

    #[test]
    fn effective_profiles_respect_tier_bounds_after_adaptive_steps() {
        let min_grid = crate::sim::terrain::MIN_PATCH_GRID_RES;
        let max_grid = crate::sim::terrain::PATCH_GRID_RES;
        for tier in QualityTier::ALL {
            let mut settings = QualitySettings::with_tier(tier);
            let base = tier.profile();
            for _ in 0..6 {
                let effective = settings.effective_profile();
                assert!(effective.render_scale >= base.min_render_scale - 1e-12);
                assert!(effective.render_scale <= base.render_scale + 1e-12);
                assert!((0.0..=1.0).contains(&effective.terrain_detail));
                assert!((0.0..=1.0).contains(&effective.sky_detail));
                assert!(effective.max_quadtree_depth <= MAX_QUADTREE_DEPTH);
                assert!(effective.max_patch_builds <= MAX_PATCH_BUILD_BUDGET);
                assert!(effective.patch_grid_res >= min_grid);
                assert!(effective.patch_grid_res <= max_grid);
                if effective.terrain_detail < 0.5 {
                    assert!(!effective.terrain_bump);
                }
                // Push frames over budget to exercise the next adaptive step.
                for _ in 0..200 {
                    settings.record_frame_ms(40.0);
                }
            }
        }

        // High keeps authored detail at level 0/1 and trims octaves + micro-bump at deeper steps.
        let mut high = QualitySettings::with_tier(QualityTier::High);
        for _ in 0..15 {
            high.record_frame_ms(40.0);
        }
        assert_eq!(high.adaptive_level(), 1);
        let first_step = high.effective_profile();
        assert!((first_step.render_scale - 0.82).abs() < 1e-12);
        assert_eq!(first_step.sky_detail, 1.0);
        assert_eq!(first_step.terrain_detail, 1.0);
        assert!(first_step.terrain_bump);
        for _ in 0..500 {
            high.record_frame_ms(40.0);
        }
        assert_eq!(high.adaptive_level(), ADAPTIVE_MAX_LEVEL);
        let throttled = high.effective_profile();
        assert!(throttled.terrain_detail < 1.0);
        assert!(!throttled.terrain_bump);
        assert!(throttled.render_scale >= QualityTier::High.profile().min_render_scale);
    }

    #[test]
    fn capabilities_detect_and_clamp_sizes_with_hdr_fallback() {
        let hdr = RenderCapabilities::detect(Some(16_384.0), true);
        assert_eq!(hdr.max_texture_size, 16_384);
        assert!(hdr.hdr_enabled());
        assert_eq!(hdr.scene_size(1920, 1080, 0.5), (960, 540));

        // Missing/odd queries and no float extension -> LDR fallback at safe default.
        let ldr = RenderCapabilities::detect(None, false);
        assert_eq!(ldr.max_texture_size, DEFAULT_MAX_TEXTURE_SIZE);
        assert!(!ldr.hdr_enabled());
        assert_eq!(
            RenderCapabilities::detect(Some(0.0), false).max_texture_size,
            DEFAULT_MAX_TEXTURE_SIZE
        );
        assert_eq!(
            RenderCapabilities::detect(Some(-4.0), false).max_texture_size,
            DEFAULT_MAX_TEXTURE_SIZE
        );
        assert_eq!(
            RenderCapabilities::detect(Some(f64::NAN), false).max_texture_size,
            DEFAULT_MAX_TEXTURE_SIZE
        );
        assert_eq!(
            RenderCapabilities::detect(Some(9_999_999.0), false).max_texture_size,
            HARD_MAX_TEXTURE_SIZE
        );
        assert_eq!(
            RenderCapabilities::detect(Some(64.0), false).max_texture_size,
            512
        );

        let small = RenderCapabilities::detect(Some(1024.0), true);
        assert_eq!(small.scene_size(4000, 3000, 1.0), (1024, 768));
        assert_eq!(small.scene_size(3000, 4000, 1.0), (768, 1024));
        assert_eq!(small.scene_size(4000, 3000, 0.5), (1024, 768));
        assert_eq!(small.scene_size(1, 1, 1.0), (2, 2));
        assert_eq!(small.scene_size(800, 600, f64::NAN), (800, 600));
        assert_eq!(small.scene_size(800, 600, 0.0), (80, 60));
        assert_eq!(small.clamp_target_size(0, 0), (2, 2));
        assert_eq!(small.clamp_target_size(5000, 256), (1024, 256));
    }

    #[test]
    fn scaled_draw_count_preserves_minimum_points_and_bounds() {
        assert_eq!(scaled_draw_count(0, 0.5), 0);
        assert_eq!(scaled_draw_count(-10, 0.5), 0);
        assert_eq!(scaled_draw_count(110_005, 1.0), 110_005);
        assert_eq!(scaled_draw_count(110_005, 0.45), 49_502);
        assert_eq!(scaled_draw_count(6_500, 0.55), 3_575);
        assert_eq!(scaled_draw_count(820, 0.5), 410);
        assert_eq!(scaled_draw_count(3, 0.0), 1);
        assert_eq!(scaled_draw_count(3, f64::NAN), 3);
        assert_eq!(scaled_draw_count(3, 99.0), 3);
    }
}
