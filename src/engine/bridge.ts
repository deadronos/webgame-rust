import type {
  FlightMode,
  PlanetAction,
  PlanetActionId,
  PlanetArchetype,
  PlanetSummary,
  ScaleRegime,
  SceneSummary,
  SystemSummary,
  TelemetrySnapshot,
  ZoomPreset,
  ZoomPresetLevel,
  ZoomPresetSummary,
} from "./types.ts";

/**
 * Thrown when a value returned from Rust/WASM does not match the generated bridge
 * contract. Failing fast here keeps schema mismatches from leaking into the HUD.
 */
export class BridgeContractError extends Error {
  public constructor(message: string) {
    super(`Invalid bridge payload: ${message}`);
    this.name = "BridgeContractError";
  }
}

const FLIGHT_MODES: Record<FlightMode, true> = {
  manual: true,
  warp: true,
  cinematic: true,
};

const PLANET_ARCHETYPES: Record<PlanetArchetype, true> = {
  terran: true,
  volcanic: true,
  glacial: true,
  desert: true,
  bioluminescent: true,
  gas_giant: true,
  rocky_moon: true,
};

const SCALE_REGIMES: Record<ScaleRegime, true> = {
  atmospheric_surface: true,
  planetary_orbit: true,
  star_system: true,
  galactic_sector: true,
};

const ZOOM_PRESETS: Record<ZoomPreset, true> = {
  surface: true,
  orbit: true,
  system: true,
  galaxy: true,
};

const PLANET_ACTION_IDS: Record<PlanetActionId, true> = {
  orbit: true,
  surface: true,
};

function fail(path: string, expected: string, received: unknown): never {
  const detail = received === null ? "null" : typeof received;
  throw new BridgeContractError(`${path}: expected ${expected}, received ${detail}`);
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function expectRecord(value: unknown, path: string): Record<string, unknown> {
  if (!isRecord(value)) {
    fail(path, "object", value);
  }
  return value;
}

function expectArray(value: unknown, path: string): readonly unknown[] {
  if (!Array.isArray(value)) {
    fail(path, "array", value);
  }
  return value;
}

function expectString(value: unknown, path: string): string {
  if (typeof value !== "string") {
    fail(path, "string", value);
  }
  return value;
}

function expectBoolean(value: unknown, path: string): boolean {
  if (typeof value !== "boolean") {
    fail(path, "boolean", value);
  }
  return value;
}

function expectNumber(value: unknown, path: string): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    fail(path, "finite number", value);
  }
  return value;
}

function expectInteger(value: unknown, path: string, minimum = 0): number {
  const number = expectNumber(value, path);
  if (!Number.isInteger(number) || number < minimum) {
    fail(path, `integer >= ${minimum}`, value);
  }
  return number;
}

function isEnumValue<T extends string>(values: Record<T, true>, value: string): value is T {
  return Object.hasOwn(values, value);
}

function expectEnum<T extends string>(
  values: Record<T, true>,
  value: unknown,
  path: string,
  expected: string,
): T {
  const stringValue = expectString(value, path);
  if (!isEnumValue(values, stringValue)) {
    fail(path, expected, value);
  }
  return stringValue;
}

function isZoomPresetLevel(value: unknown): value is ZoomPresetLevel {
  return value === 0 || value === 1 || value === 2 || value === 3;
}

function expectZoomPresetLevel(value: unknown, path: string): ZoomPresetLevel {
  if (!isZoomPresetLevel(value)) {
    fail(path, "0 | 1 | 2 | 3", value);
  }
  return value;
}

function decodePlanetAction(value: unknown, path: string): PlanetAction {
  const record = expectRecord(value, path);
  const targetAlt = expectNumber(record["target_alt_radii"], `${path}.target_alt_radii`);
  if (targetAlt <= 0) {
    fail(`${path}.target_alt_radii`, "positive number", targetAlt);
  }
  return {
    id: expectEnum(PLANET_ACTION_IDS, record["id"], `${path}.id`, "PlanetActionId"),
    label: expectString(record["label"], `${path}.label`),
    preset_level: expectZoomPresetLevel(record["preset_level"], `${path}.preset_level`),
    target_alt_radii: targetAlt,
    announcement: expectString(record["announcement"], `${path}.announcement`),
    is_primary: expectBoolean(record["is_primary"], `${path}.is_primary`),
  };
}

function decodePlanetSummary(value: unknown, path: string): PlanetSummary {
  const record = expectRecord(value, path);
  const actions = expectArray(record["actions"], `${path}.actions`).map((action, index) =>
    decodePlanetAction(action, `${path}.actions[${index}]`),
  );
  return {
    index: expectInteger(record["index"], `${path}.index`),
    name: expectString(record["name"], `${path}.name`),
    subtitle: expectString(record["subtitle"], `${path}.subtitle`),
    archetype: expectEnum(
      PLANET_ARCHETYPES,
      record["archetype"],
      `${path}.archetype`,
      "PlanetArchetype",
    ),
    archetype_label: expectString(record["archetype_label"], `${path}.archetype_label`),
    radius_km: expectNumber(record["radius_km"], `${path}.radius_km`),
    orbit_au: expectNumber(record["orbit_au"], `${path}.orbit_au`),
    has_rings: expectBoolean(record["has_rings"], `${path}.has_rings`),
    is_moon: expectBoolean(record["is_moon"], `${path}.is_moon`),
    accent_hex: expectString(record["accent_hex"], `${path}.accent_hex`),
    actions,
  };
}

function decodeSystemSummary(value: unknown, path: string): SystemSummary {
  const record = expectRecord(value, path);
  const planets = expectArray(record["planets"], `${path}.planets`).map((planet, index) =>
    decodePlanetSummary(planet, `${path}.planets[${index}]`),
  );
  return {
    index: expectInteger(record["index"], `${path}.index`),
    name: expectString(record["name"], `${path}.name`),
    sector: expectString(record["sector"], `${path}.sector`),
    spectral_class: expectString(record["spectral_class"], `${path}.spectral_class`),
    star_color_hex: expectString(record["star_color_hex"], `${path}.star_color_hex`),
    planets,
  };
}

function decodeSceneSummary(value: unknown, path: string): SceneSummary {
  const record = expectRecord(value, path);
  return {
    id: expectInteger(record["id"], `${path}.id`),
    order: expectInteger(record["order"], `${path}.order`),
    shortcut_code: expectString(record["shortcut_code"], `${path}.shortcut_code`),
    shortcut_label: expectString(record["shortcut_label"], `${path}.shortcut_label`),
    name: expectString(record["name"], `${path}.name`),
    description: expectString(record["description"], `${path}.description`),
  };
}

function decodeZoomPresetSummary(value: unknown, path: string): ZoomPresetSummary {
  const record = expectRecord(value, path);
  return {
    id: expectEnum(ZOOM_PRESETS, record["id"], `${path}.id`, "ZoomPreset"),
    level: expectZoomPresetLevel(record["level"], `${path}.level`),
    label: expectString(record["label"], `${path}.label`),
    title: expectString(record["title"], `${path}.title`),
    announcement: expectString(record["announcement"], `${path}.announcement`),
  };
}

export function decodeSystemsCatalog(value: unknown): readonly SystemSummary[] {
  return expectArray(value, "systems_catalog").map((system, index) =>
    decodeSystemSummary(system, `systems_catalog[${index}]`),
  );
}

export function decodeCinematicScenes(value: unknown): readonly SceneSummary[] {
  return expectArray(value, "cinematic_scenes").map((scene, index) =>
    decodeSceneSummary(scene, `cinematic_scenes[${index}]`),
  );
}

export function decodeZoomPresets(value: unknown): readonly ZoomPresetSummary[] {
  return expectArray(value, "zoom_presets").map((preset, index) =>
    decodeZoomPresetSummary(preset, `zoom_presets[${index}]`),
  );
}

export function decodeTelemetry(value: unknown): TelemetrySnapshot {
  const record = expectRecord(value, "telemetry");
  const zoomProgress = expectNumber(record["zoom_progress"], "telemetry.zoom_progress");
  if (zoomProgress < 0 || zoomProgress > 1) {
    fail("telemetry.zoom_progress", "number in [0, 1]", zoomProgress);
  }
  return {
    system_index: expectInteger(record["system_index"], "telemetry.system_index"),
    system_name: expectString(record["system_name"], "telemetry.system_name"),
    sector_name: expectString(record["sector_name"], "telemetry.sector_name"),
    planet_index: expectInteger(record["planet_index"], "telemetry.planet_index"),
    planet_name: expectString(record["planet_name"], "telemetry.planet_name"),
    planet_subtitle: expectString(record["planet_subtitle"], "telemetry.planet_subtitle"),
    planet_archetype: expectEnum(
      PLANET_ARCHETYPES,
      record["planet_archetype"],
      "telemetry.planet_archetype",
      "PlanetArchetype",
    ),
    planet_archetype_label: expectString(
      record["planet_archetype_label"],
      "telemetry.planet_archetype_label",
    ),
    scale_regime: expectEnum(
      SCALE_REGIMES,
      record["scale_regime"],
      "telemetry.scale_regime",
      "ScaleRegime",
    ),
    scale_regime_label: expectString(record["scale_regime_label"], "telemetry.scale_regime_label"),
    altitude_display: expectString(record["altitude_display"], "telemetry.altitude_display"),
    speed_display: expectString(record["speed_display"], "telemetry.speed_display"),
    mode: expectEnum(FLIGHT_MODES, record["mode"], "telemetry.mode", "FlightMode"),
    cinematic_id: expectInteger(record["cinematic_id"], "telemetry.cinematic_id", -1),
    cinematic_caption: expectString(record["cinematic_caption"], "telemetry.cinematic_caption"),
    time_scale: expectNumber(record["time_scale"], "telemetry.time_scale"),
    paused: expectBoolean(record["paused"], "telemetry.paused"),
    active_patches: expectInteger(record["active_patches"], "telemetry.active_patches"),
    max_lod_depth: expectInteger(record["max_lod_depth"], "telemetry.max_lod_depth"),
    zoom_progress: zoomProgress,
  };
}
