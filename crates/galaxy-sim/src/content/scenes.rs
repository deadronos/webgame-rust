//! Curated cinematic scene metadata exported to the TypeScript Scenes menu.

use serde::Serialize;

use crate::sim::bridge::{
    BLOOM_STRENGTH_DECIMALS, BLOOM_STRENGTH_MAX, BLOOM_STRENGTH_MIN, BLOOM_STRENGTH_STEP,
    DEFAULT_BLOOM_STRENGTH, DEFAULT_PAUSED, DEFAULT_REDUCE_MOTION, DEFAULT_SHOW_ORBITS,
    DEFAULT_TIME_SCALE, HelpEntry, HudCommandId, HudMetadata, SceneSummary, ShortcutBinding,
    SliderMetadata, TIME_SCALE_DECIMALS, TIME_SCALE_MAX, TIME_SCALE_MIN, TIME_SCALE_STEP,
    quality_metadata,
};
use crate::sim::scale;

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
    pub const DEFAULT: Self = Self::GrandOdyssey;

    pub fn from_id(id: u32) -> Option<Self> {
        match id {
            0 => Some(Self::GrandOdyssey),
            1 => Some(Self::AureliaCanyon),
            2 => Some(Self::BorealisRings),
            3 => Some(Self::PyrosMagma),
            4 => Some(Self::TitanisMoonrise),
            5 => Some(Self::VesperaBiolum),
            6 => Some(Self::GalaxyPanorama),
            _ => None,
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
                "Galaxy-to-surface plunge from deep space down to Aurelia's sunlit ridges & beyond"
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
            Self::GalaxyPanorama => "High-altitude sweep above procedural galaxy stars & nebulae",
        }
    }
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
    .enumerate()
    .map(|(order, s)| {
        let shortcut_number = order + 1;
        SceneSummary {
            id: s as u32,
            order: order as u32,
            shortcut_code: format!("Digit{shortcut_number}"),
            shortcut_label: shortcut_number.to_string(),
            name: s.label().to_string(),
            description: s.description().to_string(),
        }
    })
    .collect()
}

pub fn default_scene_id() -> u32 {
    CinematicScene::DEFAULT as u32
}

fn format_scene_shortcuts(scenes: &[SceneSummary]) -> String {
    let labels: Vec<&str> = scenes
        .iter()
        .map(|scene| scene.shortcut_label.as_str())
        .collect();
    if labels.len() >= 2
        && let (Ok(first), Ok(last)) = (
            labels[0].parse::<u32>(),
            labels[labels.len() - 1].parse::<u32>(),
        )
        && last > first
        && labels
            .iter()
            .enumerate()
            .all(|(idx, label)| label.parse::<u32>() == Ok(first + idx as u32))
    {
        return format!("{first} – {last}");
    }
    labels.join(" / ")
}

/// Build the complete HUD control metadata from the shared control limits and scene catalog.
pub fn hud_metadata_for_scenes(scenes: &[SceneSummary]) -> HudMetadata {
    let shortcuts = vec![
        ShortcutBinding {
            command: HudCommandId::ToggleCinematic,
            code: "KeyC".to_string(),
            key_label: "C".to_string(),
            help_action: "Cinematic".to_string(),
        },
        ShortcutBinding {
            command: HudCommandId::NextScene,
            code: "KeyN".to_string(),
            key_label: "N".to_string(),
            help_action: "Next Scene".to_string(),
        },
        ShortcutBinding {
            command: HudCommandId::TogglePause,
            code: "Space".to_string(),
            key_label: "Space".to_string(),
            help_action: "Pause World".to_string(),
        },
        ShortcutBinding {
            command: HudCommandId::ToggleOrbits,
            code: "KeyO".to_string(),
            key_label: "O".to_string(),
            help_action: "Orbits".to_string(),
        },
        ShortcutBinding {
            command: HudCommandId::ToggleHud,
            code: "KeyH".to_string(),
            key_label: "H".to_string(),
            help_action: "Toggle HUD".to_string(),
        },
    ];

    let mut help = vec![
        HelpEntry {
            keys: "Scroll Wheel".to_string(),
            description: format!(
                "Seamless Log Zoom ({:.0} kly ↔ Surface)",
                scale::README_GALAXY_REACH_LY / 1_000.0
            ),
        },
        HelpEntry {
            keys: "Left Drag".to_string(),
            description: "Orbit / Glide Across Surface".to_string(),
        },
        HelpEntry {
            keys: "Right Drag".to_string(),
            description: "Tilt Horizon Look Angle".to_string(),
        },
        HelpEntry {
            keys: "W / S / A / D".to_string(),
            description: "Zoom & Lateral Flight (Shift = Boost)".to_string(),
        },
        HelpEntry {
            keys: "Q / E".to_string(),
            description: "Latitude Glide".to_string(),
        },
    ];
    if !scenes.is_empty() {
        help.push(HelpEntry {
            keys: format_scene_shortcuts(scenes),
            description: "Launch Curated Cinematic Flyover".to_string(),
        });
    }
    help.push(HelpEntry {
        keys: shortcuts
            .iter()
            .map(|binding| binding.key_label.as_str())
            .collect::<Vec<_>>()
            .join(" / "),
        description: shortcuts
            .iter()
            .map(|binding| binding.help_action.as_str())
            .collect::<Vec<_>>()
            .join(" · "),
    });

    HudMetadata {
        time_scale: SliderMetadata {
            min: TIME_SCALE_MIN,
            max: TIME_SCALE_MAX,
            step: TIME_SCALE_STEP,
            default_value: DEFAULT_TIME_SCALE,
            decimals: TIME_SCALE_DECIMALS,
            suffix: "×".to_string(),
        },
        bloom_strength: SliderMetadata {
            min: BLOOM_STRENGTH_MIN,
            max: BLOOM_STRENGTH_MAX,
            step: BLOOM_STRENGTH_STEP,
            default_value: DEFAULT_BLOOM_STRENGTH,
            decimals: BLOOM_STRENGTH_DECIMALS,
            suffix: String::new(),
        },
        quality: quality_metadata(),
        shortcuts,
        help,
        initial_scene_id: default_scene_id(),
        initial_paused: DEFAULT_PAUSED,
        initial_show_orbits: DEFAULT_SHOW_ORBITS,
        default_reduce_motion: DEFAULT_REDUCE_MOTION,
    }
}

pub fn hud_metadata() -> HudMetadata {
    hud_metadata_for_scenes(&all_scene_summaries())
}

#[cfg(test)]
mod tests {
    use super::*;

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
            assert_eq!(scene.order, idx as u32);
            assert_eq!(scene.shortcut_code, format!("Digit{}", idx + 1));
            assert_eq!(scene.shortcut_label, (idx + 1).to_string());
            assert_eq!(scene.name, expected_scene.label());
            assert_eq!(scene.description, expected_scene.description());
            assert!(!scene.name.is_empty());
            assert!(!scene.description.is_empty());
            assert_eq!(CinematicScene::from_id(idx as u32), Some(expected_scene));
        }
        assert_eq!(
            CinematicScene::from_id(999),
            None,
            "out-of-range scene ids must be rejected at the bridge boundary"
        );

        let mut names: Vec<&str> = scenes.iter().map(|s| s.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), scenes.len());
    }

    #[test]
    fn hud_metadata_single_sources_limits_shortcuts_help_and_initial_state() {
        let metadata = hud_metadata();
        assert_eq!(metadata.time_scale.min, TIME_SCALE_MIN);
        assert_eq!(metadata.time_scale.max, TIME_SCALE_MAX);
        assert_eq!(metadata.time_scale.step, TIME_SCALE_STEP);
        assert_eq!(metadata.time_scale.default_value, DEFAULT_TIME_SCALE);
        assert_eq!(metadata.time_scale.decimals, TIME_SCALE_DECIMALS);
        assert_eq!(metadata.time_scale.suffix, "×");

        assert_eq!(metadata.bloom_strength.min, BLOOM_STRENGTH_MIN);
        assert_eq!(metadata.bloom_strength.max, BLOOM_STRENGTH_MAX);
        assert_eq!(metadata.bloom_strength.step, BLOOM_STRENGTH_STEP);
        assert_eq!(
            metadata.bloom_strength.default_value,
            DEFAULT_BLOOM_STRENGTH
        );
        assert_eq!(metadata.bloom_strength.decimals, BLOOM_STRENGTH_DECIMALS);
        assert!(metadata.bloom_strength.suffix.is_empty());

        assert_eq!(metadata.initial_scene_id, default_scene_id());
        assert_eq!(metadata.initial_scene_id, 0);
        assert_eq!(metadata.initial_paused, DEFAULT_PAUSED);
        assert_eq!(metadata.initial_show_orbits, DEFAULT_SHOW_ORBITS);
        assert_eq!(metadata.default_reduce_motion, DEFAULT_REDUCE_MOTION);

        assert_eq!(metadata.quality.tiers.len(), 4);
        assert_eq!(
            metadata.quality.default_tier,
            crate::sim::quality::DEFAULT_QUALITY_TIER
        );
        assert_eq!(
            metadata.quality.coarse_pointer_tier,
            crate::sim::quality::COARSE_POINTER_QUALITY_TIER
        );

        let mut codes: Vec<&str> = metadata
            .shortcuts
            .iter()
            .map(|binding| binding.code.as_str())
            .collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), metadata.shortcuts.len());
        for binding in &metadata.shortcuts {
            assert!(!binding.code.is_empty());
            assert!(!binding.key_label.is_empty());
            assert!(!binding.help_action.is_empty());
        }
        assert!(
            metadata
                .help
                .iter()
                .any(|entry| entry.keys == "1 – 7" && entry.description.contains("Cinematic"))
        );
        let help_text = metadata
            .help
            .iter()
            .map(|entry| format!("{} {}", entry.keys, entry.description))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(help_text.contains("C / N / Space / O / H"));
        assert!(help_text.contains("120 kly ↔ Surface"));
    }

    #[test]
    fn hud_help_tracks_scene_shortcut_metadata() {
        let scene = |id, order, label: &str| SceneSummary {
            id,
            order,
            shortcut_code: format!("Digit{}", order + 1),
            shortcut_label: label.to_string(),
            name: format!("Scene {id}"),
            description: String::new(),
        };
        let numeric =
            hud_metadata_for_scenes(&[scene(2, 0, "2"), scene(3, 1, "3"), scene(4, 2, "4")]);
        assert!(numeric.help.iter().any(|entry| entry.keys == "2 – 4"
            && entry.description == "Launch Curated Cinematic Flyover"));

        let custom = hud_metadata_for_scenes(&[scene(7, 0, "Z"), scene(8, 1, "X")]);
        assert!(custom.help.iter().any(|entry| entry.keys == "Z / X"
            && entry.description == "Launch Curated Cinematic Flyover"));

        let empty = hud_metadata_for_scenes(&[]);
        assert!(
            !empty
                .help
                .iter()
                .any(|entry| entry.description == "Launch Curated Cinematic Flyover")
        );
    }
}
