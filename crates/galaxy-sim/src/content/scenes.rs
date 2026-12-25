//! Curated cinematic scene metadata exported to the TypeScript Scenes menu.

use serde::Serialize;

use crate::sim::bridge::SceneSummary;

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
}
