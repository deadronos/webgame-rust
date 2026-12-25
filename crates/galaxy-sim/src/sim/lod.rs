//! Pure planet level-of-detail handoff policy.
//!
//! The renderer blends between the distant planet sphere and the near quadtree terrain over a
//! continuous altitude band instead of toggling on a single radius threshold. This module owns
//! the blend weights, quadtree residency hysteresis, focus-change fade, and patch crossfade
//! timing so the behavior is deterministic, headless, and unit-testable.

use crate::sim::math::smoothstep;
use crate::sim::universe::PlanetArchetype;

/// Inner edge of the near/far handoff band, in focused-planet radii. At or below this distance
/// the terrain quadtree is at full weight.
pub const QUADTREE_BLEND_INNER_RADII: f64 = 12.0;
/// Outer edge of the near/far handoff band, in focused-planet radii. At or above this distance
/// the focused planet uses only the distant sphere representation.
pub const QUADTREE_BLEND_OUTER_RADII: f64 = 24.0;
/// Distance at which a non-resident quadtree may be created ahead of the blend band.
pub const QUADTREE_PRELOAD_RADII: f64 = 30.0;
/// Distance at which an existing quadtree may be evicted. The gap to
/// [`QUADTREE_PRELOAD_RADII`] gives residency hysteresis so threshold bobbing does not
/// repeatedly destroy/rebuild GPU patch resources.
pub const QUADTREE_EVICT_RADII: f64 = 36.0;
/// Wall-clock duration of the focus-change fade-in for the focused planet's near detail.
pub const FOCUS_BLEND_SECONDS: f64 = 0.35;
/// Wall-clock duration of a quadtree patch split/merge crossfade.
pub const PATCH_BLEND_SECONDS: f64 = 0.22;
/// How long a previous focused body's GPU resources are retained for quick focus reversals.
pub const FOCUS_RETENTION_SECONDS: f64 = 1.0;

/// Stable runtime identity of a star-system body: catalog indices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BodyKey {
    pub system_index: usize,
    pub planet_index: usize,
}

/// Raw near/far representation weights at a distance from the focused body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanetLodWeights {
    /// Near quadtree terrain weight in `[0, 1]`.
    pub near: f64,
    /// Distant sphere representation weight in `[0, 1]`.
    pub far: f64,
}

/// Compute continuous near/far weights from camera distance to the focused body.
///
/// Gas giants always stay on the distant procedural sphere path, so their near weight is zero
/// everywhere. Solid bodies smoothly hand off across
/// [`QUADTREE_BLEND_INNER_RADII`]..[`QUADTREE_BLEND_OUTER_RADII`].
pub fn planet_lod_weights(dist_radii: f64, archetype: PlanetArchetype) -> PlanetLodWeights {
    if archetype == PlanetArchetype::GasGiant {
        return PlanetLodWeights {
            near: 0.0,
            far: 1.0,
        };
    }
    let far = smoothstep(
        QUADTREE_BLEND_INNER_RADII,
        QUADTREE_BLEND_OUTER_RADII,
        dist_radii,
    );
    PlanetLodWeights {
        near: 1.0 - far,
        far,
    }
}

/// Residency decision for a focused body's quadtree GPU resources with hysteresis.
///
/// A body that is not resident is only admitted inside [`QUADTREE_PRELOAD_RADII`]; once resident
/// it stays alive until it passes [`QUADTREE_EVICT_RADII`]. Gas giants never allocate a
/// quadtree.
pub fn quadtree_should_reside(
    dist_radii: f64,
    archetype: PlanetArchetype,
    currently_resident: bool,
) -> bool {
    if archetype == PlanetArchetype::GasGiant || !dist_radii.is_finite() {
        return false;
    }
    if currently_resident {
        dist_radii <= QUADTREE_EVICT_RADII
    } else {
        dist_radii <= QUADTREE_PRELOAD_RADII
    }
}

/// Advance a `[0, 1]` crossfade value toward `target` at a fixed wall-clock duration.
pub fn advance_blend(current: f32, target: f32, dt: f64, duration_seconds: f64) -> f32 {
    let current = current.clamp(0.0, 1.0);
    let target = target.clamp(0.0, 1.0);
    if !dt.is_finite() || dt <= 0.0 || !duration_seconds.is_finite() || duration_seconds <= 0.0 {
        return current;
    }
    let step = (dt / duration_seconds) as f32;
    if current < target {
        (current + step).min(target)
    } else {
        (current - step).max(target)
    }
}

/// Advance a quadtree patch crossfade toward its target over [`PATCH_BLEND_SECONDS`].
pub fn advance_patch_blend(current: f32, target: f32, dt: f64) -> f32 {
    advance_blend(current, target, dt, PATCH_BLEND_SECONDS)
}

/// Per-frame LOD state returned by [`LodTracker::update`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LodFrame {
    pub key: BodyKey,
    pub weights: PlanetLodWeights,
    /// Focus-change fade in `[0, 1]`; ramps up over [`FOCUS_BLEND_SECONDS`] after focus switches.
    pub focus_alpha: f64,
    /// Final quadtee terrain opacity (`weights.near * focus_alpha`).
    pub near_alpha: f64,
    /// Complement of `near_alpha`; the distant base representation is always drawn while
    /// `near_alpha < 1`.
    pub far_alpha: f64,
    pub focus_changed: bool,
    pub quadtree_resident: bool,
    pub previous_focus: Option<BodyKey>,
    pub previous_retention: f64,
}

/// Frame-history state for the planet LOD handoff and focus transitions.
#[derive(Clone, Debug, Default)]
pub struct LodTracker {
    focused: Option<BodyKey>,
    focus_blend: f64,
    previous_focus: Option<BodyKey>,
    previous_retention: f64,
    quadtree_resident: Option<BodyKey>,
}

impl LodTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Advance the handoff state for this frame.
    pub fn update(
        &mut self,
        key: BodyKey,
        dist_radii: f64,
        archetype: PlanetArchetype,
        dt: f64,
    ) -> LodFrame {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };

        let focus_changed = self.focused != Some(key);
        if focus_changed {
            if let Some(previous) = self.focused
                && previous != key
            {
                self.previous_focus = Some(previous);
                self.previous_retention = FOCUS_RETENTION_SECONDS;
            }
            self.focused = Some(key);
            self.focus_blend = 0.0;
        } else if self.focus_blend < 1.0 {
            self.focus_blend = (self.focus_blend + dt / FOCUS_BLEND_SECONDS).clamp(0.0, 1.0);
        }

        if !focus_changed && self.previous_retention > 0.0 {
            self.previous_retention = (self.previous_retention - dt).max(0.0);
            if self.previous_retention <= 0.0 {
                self.previous_focus = None;
            }
        }
        if self.previous_focus == Some(key) {
            self.previous_focus = None;
            self.previous_retention = 0.0;
        }

        let was_resident = self.quadtree_resident == Some(key);
        if quadtree_should_reside(dist_radii, archetype, was_resident) {
            self.quadtree_resident = Some(key);
        } else if self.quadtree_resident == Some(key)
            || self
                .quadtree_resident
                .is_some_and(|resident| resident != key)
        {
            self.quadtree_resident = None;
        }

        let weights = planet_lod_weights(dist_radii, archetype);
        let focus_alpha = smoothstep(0.0, 1.0, self.focus_blend);
        let near_alpha = weights.near * focus_alpha;
        let far_alpha = 1.0 - near_alpha;

        LodFrame {
            key,
            weights,
            focus_alpha,
            near_alpha,
            far_alpha,
            focus_changed,
            quadtree_resident: self.quadtree_resident == Some(key),
            previous_focus: self.previous_focus,
            previous_retention: self.previous_retention,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(system_index: usize, planet_index: usize) -> BodyKey {
        BodyKey {
            system_index,
            planet_index,
        }
    }

    #[test]
    fn lod_weights_are_continuous_monotonic_and_sum_to_one() {
        let inner = planet_lod_weights(QUADTREE_BLEND_INNER_RADII, PlanetArchetype::Terran);
        assert_eq!(
            inner,
            PlanetLodWeights {
                near: 1.0,
                far: 0.0
            }
        );
        let outer = planet_lod_weights(QUADTREE_BLEND_OUTER_RADII, PlanetArchetype::Terran);
        assert_eq!(
            outer,
            PlanetLodWeights {
                near: 0.0,
                far: 1.0
            }
        );

        let midpoint = planet_lod_weights(
            0.5 * (QUADTREE_BLEND_INNER_RADII + QUADTREE_BLEND_OUTER_RADII),
            PlanetArchetype::Terran,
        );
        assert!((midpoint.near - 0.5).abs() < 1e-12);
        assert!((midpoint.far - 0.5).abs() < 1e-12);

        let mut previous_near = 1.0;
        for step in 0..=400 {
            let t = step as f64 / 400.0;
            let dist = 8.0 + t * 20.0;
            let w = planet_lod_weights(dist, PlanetArchetype::Terran);
            assert!((w.near + w.far - 1.0).abs() < 1e-12);
            assert!(
                w.near <= previous_near + 1e-12,
                "near weight must not rise with distance"
            );
            assert!((0.0..=1.0).contains(&w.near));
            previous_near = w.near;
        }

        // No single-step jump across the former hard 20-radius threshold.
        let before = planet_lod_weights(20.0 - 0.01, PlanetArchetype::Terran);
        let after = planet_lod_weights(20.0 + 0.01, PlanetArchetype::Terran);
        assert!((before.near - after.near).abs() < 0.01);
    }

    #[test]
    fn gas_giants_stay_on_the_distant_path_at_every_distance() {
        for dist in [0.5, 5.0, 12.0, 20.0, 24.0, 80.0] {
            assert_eq!(
                planet_lod_weights(dist, PlanetArchetype::GasGiant),
                PlanetLodWeights {
                    near: 0.0,
                    far: 1.0
                }
            );
            assert!(!quadtree_should_reside(
                dist,
                PlanetArchetype::GasGiant,
                true
            ));
            assert!(!quadtree_should_reside(
                dist,
                PlanetArchetype::GasGiant,
                false
            ));
        }
    }

    #[test]
    fn quadtree_residency_has_preload_and_evict_hysteresis() {
        assert!(quadtree_should_reside(
            QUADTREE_PRELOAD_RADII,
            PlanetArchetype::Terran,
            false
        ));
        assert!(!quadtree_should_reside(
            QUADTREE_PRELOAD_RADII + 0.1,
            PlanetArchetype::Terran,
            false
        ));
        // Once resident, the body keeps its quadtree through the gap between preload and evict.
        assert!(quadtree_should_reside(
            QUADTREE_PRELOAD_RADII + 2.0,
            PlanetArchetype::Terran,
            true
        ));
        assert!(quadtree_should_reside(
            QUADTREE_EVICT_RADII,
            PlanetArchetype::Terran,
            true
        ));
        assert!(!quadtree_should_reside(
            QUADTREE_EVICT_RADII + 0.1,
            PlanetArchetype::Terran,
            true
        ));
        assert!(!quadtree_should_reside(
            f64::NAN,
            PlanetArchetype::Terran,
            true
        ));
    }

    #[test]
    fn patch_blend_approaches_target_over_duration_and_clamps() {
        let mut blend = 0.0_f32;
        let dt = 1.0 / 60.0;
        let mut previous = 0.0;
        for _ in 0..30 {
            blend = advance_patch_blend(blend, 1.0, dt);
            assert!(blend >= previous - 1e-7);
            assert!((0.0..=1.0).contains(&blend));
            previous = blend;
        }
        assert!(
            (blend - 1.0).abs() < 1e-6,
            "blend should finish within 30 frames"
        );
        assert_eq!(advance_patch_blend(blend, 1.0, dt), 1.0);
        assert_eq!(advance_blend(0.4, 1.0, 0.0, PATCH_BLEND_SECONDS), 0.4);
        assert_eq!(advance_blend(0.4, 1.0, f64::NAN, PATCH_BLEND_SECONDS), 0.4);

        let mut down = 1.0_f32;
        for _ in 0..30 {
            down = advance_patch_blend(down, 0.0, dt);
        }
        assert!(down <= 1e-6);
    }

    #[test]
    fn lod_tracker_blends_across_the_band_without_a_single_frame_jump() {
        let mut tracker = LodTracker::new();
        let body = key(0, 1);
        let dt = 1.0 / 60.0;
        let mut previous_near = 0.0;
        // First frame establishes focus; allow the focus fade to complete before sampling the band.
        let first = tracker.update(body, 60.0, PlanetArchetype::Terran, dt);
        assert!(first.focus_changed);
        assert_eq!(first.near_alpha, 0.0);
        for _ in 0..30 {
            tracker.update(body, 60.0, PlanetArchetype::Terran, dt);
        }
        // Descend from 40 to 6 radii across the blend band at a realistic frame step.
        let mut distance = 40.0_f64;
        while distance > 6.0 {
            distance = (distance - 0.25).max(6.0);
            let frame = tracker.update(body, distance, PlanetArchetype::Terran, dt);
            assert!(!frame.focus_changed);
            assert!((frame.near_alpha + frame.far_alpha - 1.0).abs() < 1e-12);
            assert!(
                frame.near_alpha + 1e-9 >= previous_near,
                "near alpha must rise while descending"
            );
            assert!(
                (frame.near_alpha - previous_near).abs() < 0.05,
                "one frame moved {:.3} near weight at distance {:.2}",
                frame.near_alpha - previous_near,
                distance
            );
            previous_near = frame.near_alpha;
        }
        assert_eq!(previous_near, 1.0);
    }

    #[test]
    fn focus_change_fades_in_and_retains_previous_body_with_hysteresis() {
        let mut tracker = LodTracker::new();
        let dt = 1.0 / 60.0;
        let first = key(0, 1);
        let second = key(0, 3);

        tracker.update(first, 5.0, PlanetArchetype::Terran, dt);
        for _ in 0..30 {
            tracker.update(first, 5.0, PlanetArchetype::Terran, dt);
        }
        let before_switch = tracker.update(first, 5.0, PlanetArchetype::Terran, dt);
        assert_eq!(before_switch.near_alpha, 1.0);
        assert!(before_switch.quadtree_resident);

        // Focus switches to another near body: the new terrain fades in instead of popping.
        let switched = tracker.update(second, 5.0, PlanetArchetype::Glacial, dt);
        assert!(switched.focus_changed);
        assert_eq!(switched.near_alpha, 0.0);
        assert_eq!(switched.far_alpha, 1.0);
        assert_eq!(switched.previous_focus, Some(first));
        assert!(switched.previous_retention > 0.0);
        assert!(switched.quadtree_resident);

        let mut previous = 0.0;
        for _ in 0..24 {
            let frame = tracker.update(second, 5.0, PlanetArchetype::Glacial, dt);
            assert!(frame.near_alpha >= previous);
            assert!(frame.focus_alpha <= 1.0);
            previous = frame.near_alpha;
        }
        assert_eq!(previous, 1.0);

        // The previous body stays retained for the configured window, then is released.
        let retained = tracker.update(
            second,
            5.0,
            PlanetArchetype::Glacial,
            FOCUS_RETENTION_SECONDS * 0.5,
        );
        assert_eq!(retained.previous_focus, Some(first));
        let released = tracker.update(
            second,
            5.0,
            PlanetArchetype::Glacial,
            FOCUS_RETENTION_SECONDS,
        );
        assert_eq!(released.previous_focus, None);
        assert_eq!(released.previous_retention, 0.0);
    }
}
