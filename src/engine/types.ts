export interface PlanetSummary {
  readonly index: number;
  readonly name: string;
  readonly subtitle: string;
  readonly archetype: string;
  readonly radius_km: number;
  readonly orbit_au: number;
  readonly has_rings: boolean;
  readonly is_moon: boolean;
  readonly accent_hex: string;
}

export interface SystemSummary {
  readonly index: number;
  readonly name: string;
  readonly sector: string;
  readonly spectral_class: string;
  readonly star_color_hex: string;
  readonly planets: readonly PlanetSummary[];
}

export interface SceneSummary {
  readonly id: number;
  readonly name: string;
  readonly description: string;
}

export type FlightMode = "manual" | "warp" | "cinematic";

export interface TelemetrySnapshot {
  readonly system_index: number;
  readonly system_name: string;
  readonly sector_name: string;
  readonly planet_index: number;
  readonly planet_name: string;
  readonly planet_subtitle: string;
  readonly planet_archetype: string;
  readonly scale_regime: string;
  readonly altitude_display: string;
  readonly speed_display: string;
  readonly mode: FlightMode;
  readonly cinematic_id: number;
  readonly cinematic_caption: string;
  readonly time_scale: number;
  readonly paused: boolean;
  readonly active_patches: number;
  readonly max_lod_depth: number;
  readonly zoom_progress: number;
}

export type ZoomPreset = 0 | 1 | 2 | 3;
