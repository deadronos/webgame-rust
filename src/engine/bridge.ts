import type {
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
  QualityTierLevel,
  QualityTierSummary,
  ScaleRegime,
  SceneSummary,
  ShortcutBinding,
  SliderMetadata,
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

const HUD_COMMANDS: Record<HudCommandId, true> = {
  toggle_hud: true,
  toggle_cinematic: true,
  next_scene: true,
  toggle_pause: true,
  toggle_orbits: true,
};

const QUALITY_TIERS: Record<QualityTier, true> = {
  performance: true,
  balanced: true,
  high: true,
  ultra: true,
};

const ADAPTIVE_STATES: Record<AdaptiveState, true> = {
  steady: true,
  throttled: true,
  recovering: true,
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

function isQualityTierLevel(value: unknown): value is QualityTierLevel {
  return value === 0 || value === 1 || value === 2 || value === 3;
}

function expectQualityTierLevel(value: unknown, path: string): QualityTierLevel {
  if (!isQualityTierLevel(value)) {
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

function decodeSliderMetadata(value: unknown, path: string): SliderMetadata {
  const record = expectRecord(value, path);
  const min = expectNumber(record["min"], `${path}.min`);
  const max = expectNumber(record["max"], `${path}.max`);
  const step = expectNumber(record["step"], `${path}.step`);
  const defaultValue = expectNumber(record["default_value"], `${path}.default_value`);
  const decimals = expectInteger(record["decimals"], `${path}.decimals`);
  if (max <= min) {
    fail(`${path}.max`, "number greater than min", max);
  }
  if (step <= 0) {
    fail(`${path}.step`, "positive number", step);
  }
  if (defaultValue < min || defaultValue > max) {
    fail(`${path}.default_value`, "number within [min, max]", defaultValue);
  }
  return {
    min,
    max,
    step,
    default_value: defaultValue,
    decimals,
    suffix: expectString(record["suffix"], `${path}.suffix`),
  };
}

function decodeShortcutBinding(value: unknown, path: string): ShortcutBinding {
  const record = expectRecord(value, path);
  return {
    command: expectEnum(HUD_COMMANDS, record["command"], `${path}.command`, "HudCommandId"),
    code: expectString(record["code"], `${path}.code`),
    key_label: expectString(record["key_label"], `${path}.key_label`),
    help_action: expectString(record["help_action"], `${path}.help_action`),
  };
}

function decodeHelpEntry(value: unknown, path: string): HelpEntry {
  const record = expectRecord(value, path);
  return {
    keys: expectString(record["keys"], `${path}.keys`),
    description: expectString(record["description"], `${path}.description`),
  };
}

function decodeQualityTierSummary(value: unknown, path: string): QualityTierSummary {
  const record = expectRecord(value, path);
  const dprCap = expectNumber(record["dpr_cap"], `${path}.dpr_cap`);
  if (dprCap <= 0 || dprCap > 4) {
    fail(`${path}.dpr_cap`, "number in (0, 4]", dprCap);
  }
  return {
    id: expectEnum(QUALITY_TIERS, record["id"], `${path}.id`, "QualityTier"),
    level: expectQualityTierLevel(record["level"], `${path}.level`),
    label: expectString(record["label"], `${path}.label`),
    description: expectString(record["description"], `${path}.description`),
    announcement: expectString(record["announcement"], `${path}.announcement`),
    dpr_cap: dprCap,
  };
}

function decodeQualityMetadata(value: unknown, path: string): QualityMetadata {
  const record = expectRecord(value, path);
  const tiers = expectArray(record["tiers"], `${path}.tiers`).map((tier, index) =>
    decodeQualityTierSummary(tier, `${path}.tiers[${index}]`),
  );
  if (tiers.length !== 4) {
    fail(`${path}.tiers`, "4 quality tiers", tiers.length);
  }
  const seenLevels = new Set<number>();
  const seenIds = new Set<QualityTier>();
  for (const [index, tier] of tiers.entries()) {
    if (seenLevels.has(tier.level)) {
      fail(`${path}.tiers[${index}].level`, "unique tier level", tier.level);
    }
    if (seenIds.has(tier.id)) {
      fail(`${path}.tiers[${index}].id`, "unique tier id", tier.id);
    }
    seenLevels.add(tier.level);
    seenIds.add(tier.id);
  }
  for (const level of [0, 1, 2, 3] as const) {
    if (!seenLevels.has(level)) {
      fail(`${path}.tiers`, "levels 0..=3 present", level);
    }
  }
  const defaultTier = expectEnum(
    QUALITY_TIERS,
    record["default_tier"],
    `${path}.default_tier`,
    "QualityTier",
  );
  const coarsePointerTier = expectEnum(
    QUALITY_TIERS,
    record["coarse_pointer_tier"],
    `${path}.coarse_pointer_tier`,
    "QualityTier",
  );
  if (!seenIds.has(defaultTier)) {
    fail(`${path}.default_tier`, "tier present in tiers", defaultTier);
  }
  if (!seenIds.has(coarsePointerTier)) {
    fail(`${path}.coarse_pointer_tier`, "tier present in tiers", coarsePointerTier);
  }
  const storageKey = expectString(record["storage_key"], `${path}.storage_key`);
  if (storageKey.length === 0) {
    fail(`${path}.storage_key`, "non-empty string", storageKey);
  }
  const adaptiveBudgetMs = expectNumber(record["adaptive_budget_ms"], `${path}.adaptive_budget_ms`);
  if (adaptiveBudgetMs <= 0) {
    fail(`${path}.adaptive_budget_ms`, "positive number", adaptiveBudgetMs);
  }
  const adaptiveRestoreRatio = expectNumber(
    record["adaptive_restore_ratio"],
    `${path}.adaptive_restore_ratio`,
  );
  if (adaptiveRestoreRatio <= 0 || adaptiveRestoreRatio >= 1) {
    fail(`${path}.adaptive_restore_ratio`, "number in (0, 1)", adaptiveRestoreRatio);
  }
  return {
    tiers,
    default_tier: defaultTier,
    coarse_pointer_tier: coarsePointerTier,
    storage_key: storageKey,
    adaptive_budget_ms: adaptiveBudgetMs,
    adaptive_restore_ratio: adaptiveRestoreRatio,
  };
}

export function decodeHudMetadata(value: unknown): HudMetadata {
  const record = expectRecord(value, "hud_metadata");
  const shortcuts = expectArray(record["shortcuts"], "hud_metadata.shortcuts").map(
    (binding, index) => decodeShortcutBinding(binding, `hud_metadata.shortcuts[${index}]`),
  );
  const seenCodes = new Set<string>();
  for (const [index, binding] of shortcuts.entries()) {
    if (seenCodes.has(binding.code)) {
      fail(`hud_metadata.shortcuts[${index}].code`, "unique shortcut code", binding.code);
    }
    seenCodes.add(binding.code);
  }
  const help = expectArray(record["help"], "hud_metadata.help").map((entry, index) =>
    decodeHelpEntry(entry, `hud_metadata.help[${index}]`),
  );
  return {
    time_scale: decodeSliderMetadata(record["time_scale"], "hud_metadata.time_scale"),
    bloom_strength: decodeSliderMetadata(record["bloom_strength"], "hud_metadata.bloom_strength"),
    quality: decodeQualityMetadata(record["quality"], "hud_metadata.quality"),
    shortcuts,
    help,
    initial_scene_id: expectInteger(record["initial_scene_id"], "hud_metadata.initial_scene_id"),
    initial_paused: expectBoolean(record["initial_paused"], "hud_metadata.initial_paused"),
    initial_show_orbits: expectBoolean(
      record["initial_show_orbits"],
      "hud_metadata.initial_show_orbits",
    ),
    default_reduce_motion: expectBoolean(
      record["default_reduce_motion"],
      "hud_metadata.default_reduce_motion",
    ),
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
  const renderScale = expectNumber(record["render_scale"], "telemetry.render_scale");
  if (renderScale <= 0 || renderScale > 1) {
    fail("telemetry.render_scale", "number in (0, 1]", renderScale);
  }
  const adaptiveScale = expectNumber(record["adaptive_scale"], "telemetry.adaptive_scale");
  if (adaptiveScale <= 0 || adaptiveScale > 1) {
    fail("telemetry.adaptive_scale", "number in (0, 1]", adaptiveScale);
  }
  const frameTimeMs = expectNumber(record["frame_time_ms"], "telemetry.frame_time_ms");
  if (frameTimeMs < 0) {
    fail("telemetry.frame_time_ms", "non-negative number", frameTimeMs);
  }
  const maxTextureSize = expectInteger(record["max_texture_size"], "telemetry.max_texture_size", 2);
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
    selected_scene_id: expectInteger(record["selected_scene_id"], "telemetry.selected_scene_id"),
    cinematic_caption: expectString(record["cinematic_caption"], "telemetry.cinematic_caption"),
    time_scale: expectNumber(record["time_scale"], "telemetry.time_scale"),
    paused: expectBoolean(record["paused"], "telemetry.paused"),
    show_orbits: expectBoolean(record["show_orbits"], "telemetry.show_orbits"),
    bloom_strength: expectNumber(record["bloom_strength"], "telemetry.bloom_strength"),
    reduce_motion: expectBoolean(record["reduce_motion"], "telemetry.reduce_motion"),
    quality_tier: expectEnum(
      QUALITY_TIERS,
      record["quality_tier"],
      "telemetry.quality_tier",
      "QualityTier",
    ),
    render_scale: renderScale,
    adaptive_scale: adaptiveScale,
    adaptive_state: expectEnum(
      ADAPTIVE_STATES,
      record["adaptive_state"],
      "telemetry.adaptive_state",
      "AdaptiveState",
    ),
    frame_time_ms: frameTimeMs,
    hdr_enabled: expectBoolean(record["hdr_enabled"], "telemetry.hdr_enabled"),
    max_texture_size: maxTextureSize,
    active_patches: expectInteger(record["active_patches"], "telemetry.active_patches"),
    max_lod_depth: expectInteger(record["max_lod_depth"], "telemetry.max_lod_depth"),
    zoom_progress: zoomProgress,
  };
}
