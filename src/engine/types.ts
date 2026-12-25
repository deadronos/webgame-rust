// Re-export the generated Rust/WASM bridge contract instead of hand-mirroring DTOs.
// Run `npm run contract:generate` after changing definitions in
// `crates/galaxy-sim/src/sim/bridge.rs`; `npm run contract:check` verifies drift.
export type {
  AdaptiveState,
  FlightMode,
  HelpEntry,
  HudCommandId,
  HudMetadata,
  PlanetAction,
  PlanetActionId,
  PlanetArchetype,
  PlanetSummary,
  QualityMetadata,
  QualityTier,
  QualityTierSummary,
  ScaleRegime,
  SceneSummary,
  ShortcutBinding,
  SliderMetadata,
  SystemSummary,
  TelemetrySnapshot,
  ZoomPreset,
  ZoomPresetSummary,
} from "./bridge.generated.ts";

import type { QualityTierSummary, ZoomPresetSummary } from "./bridge.generated.ts";

export type ZoomPresetLevel = ZoomPresetSummary["level"];
export type QualityTierLevel = QualityTierSummary["level"];
