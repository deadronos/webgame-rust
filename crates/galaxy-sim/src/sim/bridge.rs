//! Single source of truth for DTOs crossing the Rust/WASM -> TypeScript bridge.
//!
//! Every struct/enum here derives both `serde::Serialize` and `ts_rs::TS`, so the
//! runtime JSON payload and the committed TypeScript definitions in
//! `src/engine/bridge.generated.ts` are generated from the same Rust definitions.
//! Run `npm run contract:generate` after changing a type; `npm run contract:check`
//! (also part of the Rust test suite and `npm run check`) fails on drift.

use serde::Serialize;
use ts_rs::TS;

use crate::sim::quality::{
    ADAPTIVE_BUDGET_MS, ADAPTIVE_RESTORE_RATIO, COARSE_POINTER_QUALITY_TIER, DEFAULT_QUALITY_TIER,
    QUALITY_PERSISTENCE_KEY,
};
pub use crate::sim::quality::{AdaptiveState, QualityTier};
use crate::sim::scale;
pub use crate::sim::scale::ScaleRegime;
pub use crate::sim::universe::PlanetArchetype;

/// Shared flight-control limits and defaults. The engine setter/clamp paths, telemetry,
/// and HUD slider metadata all read these single-source values.
pub const TIME_SCALE_MIN: f64 = 0.0;
/// Upper clamp for the world/simulation time-scale multiplier, reusing the authoritative
/// `sim::time::MAX_TIME_SCALE` constant.
pub const TIME_SCALE_MAX: f64 = crate::sim::time::MAX_TIME_SCALE;
pub const TIME_SCALE_STEP: f64 = 0.5;
pub const DEFAULT_TIME_SCALE: f64 = 1.0;
pub const TIME_SCALE_DECIMALS: u8 = 1;

pub const BLOOM_STRENGTH_MIN: f64 = 0.0;
pub const BLOOM_STRENGTH_MAX: f64 = 1.5;
pub const BLOOM_STRENGTH_STEP: f64 = 0.02;
pub const DEFAULT_BLOOM_STRENGTH: f64 = 0.42;
pub const BLOOM_STRENGTH_DECIMALS: u8 = 2;

pub const DEFAULT_PAUSED: bool = false;
pub const DEFAULT_SHOW_ORBITS: bool = true;
/// Default for the persisted "Reduce camera motion" preference. Startup may override this when
/// the browser requests reduced motion (`prefers-reduced-motion: reduce`).
pub const DEFAULT_REDUCE_MOTION: bool = false;

/// Clamp/sanitize a world time scale; non-finite inputs collapse to the minimum (`0`).
pub fn clamp_time_scale(scale: f64) -> f64 {
    if scale.is_finite() {
        scale.clamp(TIME_SCALE_MIN, TIME_SCALE_MAX)
    } else {
        TIME_SCALE_MIN
    }
}

/// Clamp/sanitize HDR bloom strength; non-finite inputs collapse to the minimum (`0`).
pub fn clamp_bloom_strength(strength: f32) -> f32 {
    if strength.is_finite() {
        strength.clamp(BLOOM_STRENGTH_MIN as f32, BLOOM_STRENGTH_MAX as f32)
    } else {
        BLOOM_STRENGTH_MIN as f32
    }
}

/// Current camera/flight mode as a semantic tag (never a display label).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum FlightMode {
    Manual,
    Warp,
    Cinematic,
}

/// Canonical zoom/warp preset semantic identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ZoomPreset {
    Surface,
    Orbit,
    System,
    Galaxy,
}

impl ZoomPreset {
    pub const ALL: [Self; 4] = [Self::Surface, Self::Orbit, Self::System, Self::Galaxy];

    /// Numeric level accepted by the existing `zoom_preset` / `warp_to_body_preset` WASM API.
    pub const fn level(self) -> u32 {
        match self {
            Self::Surface => 0,
            Self::Orbit => 1,
            Self::System => 2,
            Self::Galaxy => 3,
        }
    }

    pub fn from_level(level: u32) -> Option<Self> {
        match level {
            0 => Some(Self::Surface),
            1 => Some(Self::Orbit),
            2 => Some(Self::System),
            3 => Some(Self::Galaxy),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Surface => "Surface",
            Self::Orbit => "Orbit",
            Self::System => "System",
            Self::Galaxy => "Galaxy",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Surface => "Dive to planet surface",
            Self::Orbit => "Planetary orbit view",
            Self::System => "Star system overview",
            Self::Galaxy => "Full spiral galaxy",
        }
    }

    pub const fn announcement(self) -> &'static str {
        match self {
            Self::Surface => "Zooming to Surface scale",
            Self::Orbit => "Zooming to Orbit scale",
            Self::System => "Zooming to System scale",
            Self::Galaxy => "Zooming to Galaxy scale",
        }
    }
}

/// User-facing metadata for one scale/zoom preset button.
#[derive(Clone, Debug, Serialize, TS)]
pub struct ZoomPresetSummary {
    pub id: ZoomPreset,
    #[ts(type = "0 | 1 | 2 | 3")]
    pub level: u32,
    pub label: String,
    pub title: String,
    pub announcement: String,
}

/// Semantic planet warp action kind. Display copy lives in `label`/`announcement`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum PlanetActionId {
    Orbit,
    Surface,
}

/// One available warp action for a planet, resolved by the engine for its archetype.
#[derive(Clone, Debug, Serialize, TS)]
pub struct PlanetAction {
    pub id: PlanetActionId,
    pub label: String,
    #[ts(type = "0 | 1 | 2 | 3")]
    pub preset_level: u32,
    pub target_alt_radii: f64,
    pub announcement: String,
    pub is_primary: bool,
}

pub fn planet_actions(planet_name: &str, archetype: PlanetArchetype) -> Vec<PlanetAction> {
    let orbit_level = ZoomPreset::Orbit.level();
    let surface_level = ZoomPreset::Surface.level();
    let surface_label = if archetype == PlanetArchetype::GasGiant {
        "Skim"
    } else {
        "Surface"
    };
    vec![
        PlanetAction {
            id: PlanetActionId::Orbit,
            label: "Orbit".to_string(),
            preset_level: orbit_level,
            target_alt_radii: scale::preset_alt_radii(orbit_level, archetype),
            announcement: format!("Warping to {planet_name} orbit"),
            is_primary: false,
        },
        PlanetAction {
            id: PlanetActionId::Surface,
            label: surface_label.to_string(),
            preset_level: surface_level,
            target_alt_radii: scale::preset_alt_radii(surface_level, archetype),
            announcement: format!("Descending toward {planet_name} surface"),
            is_primary: true,
        },
    ]
}

/// Serializable metadata for one planetary body in a star system.
#[derive(Clone, Debug, Serialize, TS)]
pub struct PlanetSummary {
    pub index: usize,
    pub name: String,
    pub subtitle: String,
    pub archetype: PlanetArchetype,
    pub archetype_label: String,
    pub radius_km: f64,
    pub orbit_au: f64,
    pub has_rings: bool,
    pub is_moon: bool,
    pub accent_hex: String,
    pub actions: Vec<PlanetAction>,
}

/// Serializable metadata sent to the TypeScript Star Atlas UI.
#[derive(Clone, Debug, Serialize, TS)]
pub struct SystemSummary {
    pub index: usize,
    pub name: String,
    pub sector: String,
    pub spectral_class: String,
    pub star_color_hex: String,
    pub planets: Vec<PlanetSummary>,
}

/// Fixed HUD command actions that can be bound to keyboard shortcuts from metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum HudCommandId {
    ToggleHud,
    ToggleCinematic,
    NextScene,
    TogglePause,
    ToggleOrbits,
}

/// One keyboard shortcut binding for a fixed HUD command.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
pub struct ShortcutBinding {
    pub command: HudCommandId,
    // Browser `KeyboardEvent.code` value (for example `KeyH`).
    pub code: String,
    // Human-readable key label shown in shortcut help.
    pub key_label: String,
    // Short phrase used to generate the combined shortcut help row.
    pub help_action: String,
}

/// One rendered row in the Controls dialog keyboard/mouse shortcut help grid.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
pub struct HelpEntry {
    pub keys: String,
    pub description: String,
}

/// Range attributes/defaults/formatting for one HUD slider.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
pub struct SliderMetadata {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub default_value: f64,
    pub decimals: u8,
    pub suffix: String,
}

/// User-facing metadata for one selectable render quality tier.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
pub struct QualityTierSummary {
    pub id: QualityTier,
    #[ts(type = "0 | 1 | 2 | 3")]
    pub level: u32,
    pub label: String,
    pub description: String,
    pub announcement: String,
    pub dpr_cap: f64,
}

/// Single-source quality-tier, persistence, and adaptive-scaling metadata for the HUD.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
pub struct QualityMetadata {
    pub tiers: Vec<QualityTierSummary>,
    pub default_tier: QualityTier,
    pub coarse_pointer_tier: QualityTier,
    pub storage_key: String,
    pub adaptive_budget_ms: f64,
    pub adaptive_restore_ratio: f64,
}

/// Build quality metadata from the authoritative tier profiles and adaptive constants.
pub fn quality_metadata() -> QualityMetadata {
    QualityMetadata {
        tiers: QualityTier::ALL
            .into_iter()
            .map(|tier| QualityTierSummary {
                id: tier,
                level: tier.level(),
                label: tier.label().to_string(),
                description: tier.description().to_string(),
                announcement: tier.announcement().to_string(),
                dpr_cap: tier.profile().dpr_cap,
            })
            .collect(),
        default_tier: DEFAULT_QUALITY_TIER,
        coarse_pointer_tier: COARSE_POINTER_QUALITY_TIER,
        storage_key: QUALITY_PERSISTENCE_KEY.to_string(),
        adaptive_budget_ms: ADAPTIVE_BUDGET_MS,
        adaptive_restore_ratio: ADAPTIVE_RESTORE_RATIO,
    }
}

/// Single-source HUD control metadata exposed to TypeScript.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
pub struct HudMetadata {
    pub time_scale: SliderMetadata,
    pub bloom_strength: SliderMetadata,
    pub quality: QualityMetadata,
    pub shortcuts: Vec<ShortcutBinding>,
    pub help: Vec<HelpEntry>,
    pub initial_scene_id: u32,
    pub initial_paused: bool,
    pub initial_show_orbits: bool,
    pub default_reduce_motion: bool,
}

/// Curated cinematic scene metadata, including its explicit order and shortcut binding.
#[derive(Clone, Debug, Serialize, TS)]
pub struct SceneSummary {
    pub id: u32,
    pub order: u32,
    pub shortcut_code: String,
    pub shortcut_label: String,
    pub name: String,
    pub description: String,
}

/// Live telemetry snapshot returned to the TypeScript HUD each frame.
#[derive(Clone, Debug, Serialize, TS)]
pub struct TelemetrySnapshot {
    pub system_index: usize,
    pub system_name: String,
    pub sector_name: String,
    pub planet_index: usize,
    pub planet_name: String,
    pub planet_subtitle: String,
    pub planet_archetype: PlanetArchetype,
    pub planet_archetype_label: String,
    pub scale_regime: ScaleRegime,
    pub scale_regime_label: String,
    pub altitude_display: String,
    // Human-readable world-space camera speed relative to the host star (not the focused body's orbital velocity).
    pub speed_display: String,
    pub mode: FlightMode,
    pub cinematic_id: i32,
    // Persistent selected scene id used when resuming cinematic mode after manual flight.
    pub selected_scene_id: u32,
    pub cinematic_caption: String,
    pub time_scale: f64,
    pub paused: bool,
    pub show_orbits: bool,
    pub bloom_strength: f64,
    // Whether continuous cinematic camera motion is suppressed (calm manual flight by default).
    pub reduce_motion: bool,
    pub quality_tier: QualityTier,
    // Effective internal scene render scale relative to the canvas backing store (0..=1].
    pub render_scale: f64,
    // Adaptive multiplier applied on top of the tier's base render scale (0..=1].
    pub adaptive_scale: f64,
    pub adaptive_state: AdaptiveState,
    // Smoothed wall-clock frame time in milliseconds.
    pub frame_time_ms: f64,
    // True when float render targets enable the HDR path; false reports the explicit LDR fallback.
    pub hdr_enabled: bool,
    // Detected WebGL `MAX_TEXTURE_SIZE` cap used for render-target sizing.
    pub max_texture_size: u32,
    pub active_patches: usize,
    pub max_lod_depth: u8,
    // Normalized log zoom progress [0 = planet surface, 1 = full galaxy] for HUD scale bar.
    pub zoom_progress: f64,
}

/// User-facing metadata for the canonical zoom/scale presets in display order.
pub fn zoom_preset_summaries() -> Vec<ZoomPresetSummary> {
    ZoomPreset::ALL
        .into_iter()
        .map(|preset| ZoomPresetSummary {
            id: preset,
            level: preset.level(),
            label: preset.label().to_string(),
            title: preset.title().to_string(),
            announcement: preset.announcement().to_string(),
        })
        .collect()
}

/// Render the committed TypeScript bridge contract from the Rust DTO definitions.
pub fn typescript_contract() -> String {
    let cfg = ts_rs::Config::new();
    let declarations = [
        PlanetArchetype::decl(&cfg),
        ScaleRegime::decl(&cfg),
        FlightMode::decl(&cfg),
        ZoomPreset::decl(&cfg),
        ZoomPresetSummary::decl(&cfg),
        PlanetActionId::decl(&cfg),
        PlanetAction::decl(&cfg),
        PlanetSummary::decl(&cfg),
        SystemSummary::decl(&cfg),
        SceneSummary::decl(&cfg),
        HudCommandId::decl(&cfg),
        ShortcutBinding::decl(&cfg),
        HelpEntry::decl(&cfg),
        SliderMetadata::decl(&cfg),
        QualityTier::decl(&cfg),
        AdaptiveState::decl(&cfg),
        QualityTierSummary::decl(&cfg),
        QualityMetadata::decl(&cfg),
        HudMetadata::decl(&cfg),
        TelemetrySnapshot::decl(&cfg),
    ];

    let mut output = String::from(
        "// @generated by `npm run contract:generate` from crates/galaxy-sim/src/sim/bridge.rs.\n\
         // Do not edit by hand; run `npm run contract:check` to verify drift.\n\n",
    );
    for declaration in declarations {
        output.push_str(&declaration.replacen("type ", "export type ", 1));
        output.push_str("\n\n");
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_presets_cover_all_levels_in_order() {
        let presets = zoom_preset_summaries();
        assert_eq!(presets.len(), ZoomPreset::ALL.len());
        for (idx, preset) in presets.iter().enumerate() {
            assert_eq!(preset.level, idx as u32);
            assert_eq!(ZoomPreset::from_level(preset.level), Some(preset.id));
            assert!(!preset.label.is_empty());
            assert!(!preset.title.is_empty());
            assert!(!preset.announcement.is_empty());
        }
        assert_eq!(ZoomPreset::from_level(99), None);
    }

    #[test]
    fn gas_giant_surface_action_uses_skim_copy_and_gas_altitude() {
        let terran = planet_actions("Aurelia Prime", PlanetArchetype::Terran);
        let gas = planet_actions("Hyperion", PlanetArchetype::GasGiant);
        assert_eq!(terran.len(), 2);
        assert_eq!(gas.len(), 2);
        assert_eq!(terran[1].label, "Surface");
        assert_eq!(gas[1].label, "Skim");
        assert_eq!(
            gas[1].target_alt_radii,
            scale::GAS_GIANT_SURFACE_PRESET_ALT_RADII
        );
        assert_eq!(terran[1].target_alt_radii, scale::SURFACE_PRESET_ALT_RADII);
        assert_eq!(gas[1].id, PlanetActionId::Surface);
        assert!(gas[1].is_primary);
    }

    #[test]
    fn generated_contract_contains_all_dtos_and_enums() {
        let contract = typescript_contract();
        for name in [
            "PlanetArchetype",
            "ScaleRegime",
            "FlightMode",
            "ZoomPreset",
            "ZoomPresetSummary",
            "PlanetActionId",
            "PlanetAction",
            "PlanetSummary",
            "SystemSummary",
            "SceneSummary",
            "HudCommandId",
            "ShortcutBinding",
            "HelpEntry",
            "SliderMetadata",
            "QualityTier",
            "AdaptiveState",
            "QualityTierSummary",
            "QualityMetadata",
            "HudMetadata",
            "TelemetrySnapshot",
        ] {
            assert!(
                contract.contains(&format!("export type {name}")),
                "missing generated type {name}"
            );
        }
        assert!(contract.contains("gas_giant"));
    }

    #[test]
    fn control_limits_clamp_and_sanitize_non_finite_values() {
        assert_eq!(clamp_time_scale(-5.0), TIME_SCALE_MIN);
        assert_eq!(clamp_time_scale(1e9), TIME_SCALE_MAX);
        assert_eq!(clamp_time_scale(12.5), 12.5);
        assert_eq!(clamp_time_scale(f64::NAN), TIME_SCALE_MIN);
        assert_eq!(clamp_time_scale(f64::INFINITY), TIME_SCALE_MIN);

        assert_eq!(clamp_bloom_strength(-1.0), BLOOM_STRENGTH_MIN as f32);
        assert_eq!(clamp_bloom_strength(9.0), BLOOM_STRENGTH_MAX as f32);
        assert!((clamp_bloom_strength(0.75) - 0.75).abs() < 1e-6);
        assert_eq!(clamp_bloom_strength(f32::NAN), BLOOM_STRENGTH_MIN as f32);
        assert_eq!(
            clamp_bloom_strength(f32::INFINITY),
            BLOOM_STRENGTH_MIN as f32
        );

        const {
            assert!(TIME_SCALE_MIN <= DEFAULT_TIME_SCALE && DEFAULT_TIME_SCALE <= TIME_SCALE_MAX);
            assert!(
                BLOOM_STRENGTH_MIN <= DEFAULT_BLOOM_STRENGTH
                    && DEFAULT_BLOOM_STRENGTH <= BLOOM_STRENGTH_MAX
            );
            assert!(TIME_SCALE_STEP > 0.0);
            assert!(BLOOM_STRENGTH_STEP > 0.0);
        }
    }

    #[test]
    fn quality_metadata_matches_tier_profiles_and_adaptive_constants() {
        let quality = quality_metadata();
        assert_eq!(quality.tiers.len(), QualityTier::ALL.len());
        assert_eq!(quality.default_tier, DEFAULT_QUALITY_TIER);
        assert_eq!(quality.coarse_pointer_tier, COARSE_POINTER_QUALITY_TIER);
        assert_eq!(quality.storage_key, QUALITY_PERSISTENCE_KEY);
        assert_eq!(quality.adaptive_budget_ms, ADAPTIVE_BUDGET_MS);
        assert_eq!(quality.adaptive_restore_ratio, ADAPTIVE_RESTORE_RATIO);
        assert!(quality.adaptive_budget_ms > 0.0);
        assert!(quality.adaptive_restore_ratio > 0.0 && quality.adaptive_restore_ratio < 1.0);
        assert!(!quality.storage_key.is_empty());

        for (idx, tier) in quality.tiers.iter().enumerate() {
            let expected = QualityTier::ALL[idx];
            assert_eq!(tier.id, expected);
            assert_eq!(tier.level, idx as u32);
            assert_eq!(tier.level, expected.level());
            assert_eq!(tier.label, expected.label());
            assert_eq!(tier.description, expected.description());
            assert_eq!(tier.announcement, expected.announcement());
            assert_eq!(tier.dpr_cap, expected.profile().dpr_cap);
            assert!(tier.dpr_cap > 0.0);
        }
        assert!(
            quality
                .tiers
                .iter()
                .any(|tier| tier.id == quality.default_tier)
        );
        assert!(
            quality
                .tiers
                .iter()
                .any(|tier| tier.id == quality.coarse_pointer_tier)
        );
    }
}
