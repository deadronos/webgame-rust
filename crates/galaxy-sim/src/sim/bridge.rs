//! Single source of truth for DTOs crossing the Rust/WASM -> TypeScript bridge.
//!
//! Every struct/enum here derives both `serde::Serialize` and `ts_rs::TS`, so the
//! runtime JSON payload and the committed TypeScript definitions in
//! `src/engine/bridge.generated.ts` are generated from the same Rust definitions.
//! Run `npm run contract:generate` after changing a type; `npm run contract:check`
//! (also part of the Rust test suite and `npm run check`) fails on drift.

use serde::Serialize;
use ts_rs::TS;

use crate::sim::scale;
pub use crate::sim::scale::ScaleRegime;
pub use crate::sim::universe::PlanetArchetype;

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
    pub cinematic_caption: String,
    pub time_scale: f64,
    pub paused: bool,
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
            "TelemetrySnapshot",
        ] {
            assert!(
                contract.contains(&format!("export type {name}")),
                "missing generated type {name}"
            );
        }
        assert!(contract.contains("gas_giant"));
    }
}
