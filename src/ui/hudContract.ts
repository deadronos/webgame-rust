import type {
  HudMetadata,
  SceneSummary,
  SystemSummary,
  TelemetrySnapshot,
  ZoomPresetLevel,
  ZoomPresetSummary,
} from "../engine/types.ts";

export type { ZoomPresetLevel };

/** Read-only engine data consumed by HUD views. */
export interface HudQueries {
  getSystemsCatalog(): readonly SystemSummary[];
  getCinematicScenes(): readonly SceneSummary[];
  getZoomPresets(): readonly ZoomPresetSummary[];
  getHudMetadata(): HudMetadata;
  getTelemetry(): TelemetrySnapshot;
}

/** Commands emitted by HUD views; a fake can implement this without WASM/WebGL. */
export interface HudCommands {
  startCinematic(sceneId: number): void;
  exitCinematic(): void;
  warpToBodyPreset(systemIndex: number, planetIndex: number, level: ZoomPresetLevel): void;
  zoomPreset(level: ZoomPresetLevel): void;
  setTimeScale(scale: number): void;
  setPaused(paused: boolean): void;
  setShowOrbits(show: boolean): void;
  setBloomStrength(strength: number): void;
  setReduceMotion(reduce: boolean): void;
}

export type HudClient = HudQueries & HudCommands;
