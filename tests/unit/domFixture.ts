import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import type { HudClient, ZoomPresetLevel } from "../../src/ui/hudContract.ts";
import type {
  HudMetadata,
  PlanetAction,
  PlanetArchetype,
  SceneSummary,
  SystemSummary,
  TelemetrySnapshot,
  ZoomPresetSummary,
} from "../../src/engine/types.ts";

export function loadIndexHtmlBody(): void {
  const html = readFileSync(resolve(process.cwd(), "index.html"), "utf8");
  const bodyMatch = /<body[^>]*>([\s\S]*?)<\/body>/i.exec(html);
  const body = bodyMatch?.[1];
  if (!body) {
    throw new Error("Could not extract <body> from index.html");
  }
  document.body.innerHTML = body.replace(/<script[\s\S]*?<\/script>/gi, "");
}

export function byId<T extends HTMLElement>(id: string): T {
  const el = document.getElementById(id);
  if (!el) {
    throw new Error(`Test fixture missing #${id}`);
  }
  return el as T;
}

function actionsFor(planetName: string, archetype: PlanetArchetype): PlanetAction[] {
  const isGasGiant = archetype === "gas_giant";
  return [
    {
      id: "orbit",
      label: "Orbit",
      preset_level: 1,
      target_alt_radii: 2.1,
      announcement: `Warping to ${planetName} orbit`,
      is_primary: false,
    },
    {
      id: "surface",
      label: isGasGiant ? "Skim" : "Surface",
      preset_level: 0,
      target_alt_radii: isGasGiant ? 0.85 : 0.012,
      announcement: `Descending toward ${planetName} surface`,
      is_primary: true,
    },
  ];
}

export const sampleSystems: readonly SystemSummary[] = [
  {
    index: 0,
    name: "Helios Prime",
    sector: "Orion Spur",
    spectral_class: "G2V Golden Main-Sequence",
    star_color_hex: "#ffe8b8",
    planets: [
      {
        index: 0,
        name: "Pyros IV",
        subtitle: "Tectonic Magma & Obsidian Calderas",
        archetype: "volcanic",
        archetype_label: "Volcanic Caldera",
        radius_km: 4_820,
        orbit_au: 0.58,
        has_rings: false,
        is_moon: false,
        accent_hex: "#ff6b2e",
        actions: actionsFor("Pyros IV", "volcanic"),
      },
      {
        index: 1,
        name: "Aurelia Prime",
        subtitle: "Alpine Archipelagos & Sunlit Oceans",
        archetype: "terran",
        archetype_label: "Terran Archipelago",
        radius_km: 6_540,
        orbit_au: 1.08,
        has_rings: false,
        is_moon: false,
        accent_hex: "#4dbcff",
        actions: actionsFor("Aurelia Prime", "terran"),
      },
      {
        index: 2,
        name: "Titanis",
        subtitle: "Cratered Horizon Moon of Hyperion",
        archetype: "rocky_moon",
        archetype_label: "Cratered Moon",
        radius_km: 2_680,
        orbit_au: 0.00614982015248697,
        has_rings: false,
        is_moon: true,
        accent_hex: "#c2ccdd",
        actions: actionsFor("Titanis", "rocky_moon"),
      },
      {
        index: 3,
        name: "Hyperion",
        subtitle: "Colossal Ringed Gas Giant",
        archetype: "gas_giant",
        archetype_label: "Banded Gas Giant",
        radius_km: 46_000,
        orbit_au: 3.45,
        has_rings: true,
        is_moon: false,
        accent_hex: "#f2c68a",
        actions: actionsFor("Hyperion", "gas_giant"),
      },
    ],
  },
  {
    index: 1,
    name: "Cygnus Vela",
    sector: "Perseus Arm",
    spectral_class: "B2V Blue-White Giant",
    star_color_hex: "#add6ff",
    planets: [
      {
        index: 0,
        name: "Vespera II",
        subtitle: "Bioluminescent Trenches & Violet Seas",
        archetype: "bioluminescent",
        archetype_label: "Bioluminescent Ocean",
        radius_km: 7_150,
        orbit_au: 1.35,
        has_rings: true,
        is_moon: false,
        accent_hex: "#3debd1",
        actions: actionsFor("Vespera II", "bioluminescent"),
      },
    ],
  },
];

export const sampleScenes: readonly SceneSummary[] = [
  {
    id: 0,
    order: 0,
    shortcut_code: "Digit1",
    shortcut_label: "1",
    name: "Grand Galactic Odyssey",
    description: "Seamless plunge from 95,000 ly down to Aurelia's sunlit ridges",
  },
  {
    id: 1,
    order: 1,
    shortcut_code: "Digit2",
    shortcut_label: "2",
    name: "Aurelia Sunset Flyover",
    description: "Low-altitude golden-hour swoop across Alpine peaks",
  },
  {
    id: 2,
    order: 2,
    shortcut_code: "Digit3",
    shortcut_label: "3",
    name: "Borealis Ring-Shadow Skim",
    description: "Glacial canyon skim beneath towering icy planetary rings",
  },
];

export const sampleZoomPresets: readonly ZoomPresetSummary[] = [
  {
    id: "surface",
    level: 0,
    label: "Surface",
    title: "Dive to planet surface",
    announcement: "Zooming to Surface scale",
  },
  {
    id: "orbit",
    level: 1,
    label: "Orbit",
    title: "Planetary orbit view",
    announcement: "Zooming to Orbit scale",
  },
  {
    id: "system",
    level: 2,
    label: "System",
    title: "Star system overview",
    announcement: "Zooming to System scale",
  },
  {
    id: "galaxy",
    level: 3,
    label: "Galaxy",
    title: "Full spiral galaxy",
    announcement: "Zooming to Galaxy scale",
  },
];

export const sampleHudMetadata: HudMetadata = {
  time_scale: {
    min: 0,
    max: 200,
    step: 0.5,
    default_value: 1,
    decimals: 1,
    suffix: "×",
  },
  bloom_strength: {
    min: 0,
    max: 1.5,
    step: 0.02,
    default_value: 0.42,
    decimals: 2,
    suffix: "",
  },
  shortcuts: [
    {
      command: "toggle_cinematic",
      code: "KeyC",
      key_label: "C",
      help_action: "Cinematic",
    },
    {
      command: "next_scene",
      code: "KeyN",
      key_label: "N",
      help_action: "Next Scene",
    },
    {
      command: "toggle_pause",
      code: "Space",
      key_label: "Space",
      help_action: "Pause World",
    },
    {
      command: "toggle_orbits",
      code: "KeyO",
      key_label: "O",
      help_action: "Orbits",
    },
    {
      command: "toggle_hud",
      code: "KeyH",
      key_label: "H",
      help_action: "Toggle HUD",
    },
  ],
  help: [
    { keys: "Scroll Wheel", description: "Seamless Log Zoom (120 kly ↔ Surface)" },
    { keys: "Left Drag", description: "Orbit / Glide Across Surface" },
    { keys: "Right Drag", description: "Tilt Horizon Look Angle" },
    { keys: "W / S / A / D", description: "Zoom & Lateral Flight (Shift = Boost)" },
    { keys: "Q / E", description: "Latitude Glide" },
    { keys: "1 – 3", description: "Launch Curated Cinematic Flyover" },
    {
      keys: "C / N / Space / O / H",
      description: "Cinematic · Next Scene · Pause World · Orbits · Toggle HUD",
    },
  ],
  initial_scene_id: 0,
  initial_paused: false,
  initial_show_orbits: true,
  default_reduce_motion: false,
};

export function makeTelemetry(overrides: Partial<TelemetrySnapshot> = {}): TelemetrySnapshot {
  return {
    system_index: 0,
    system_name: "Helios Prime",
    sector_name: "Orion Spur",
    planet_index: 1,
    planet_name: "Aurelia Prime",
    planet_subtitle: "Alpine Archipelagos & Sunlit Oceans",
    planet_archetype: "terran",
    planet_archetype_label: "Terran Archipelago",
    scale_regime: "planetary_orbit",
    scale_regime_label: "Planetary Orbit",
    altitude_display: "7420 km",
    speed_display: "12.3 km/s",
    mode: "cinematic",
    cinematic_id: 0,
    selected_scene_id: 0,
    cinematic_caption: "Grand Odyssey · Sweeping 95,000 light-years above the Spiral Galaxy",
    time_scale: 1,
    paused: false,
    show_orbits: true,
    bloom_strength: 0.42,
    reduce_motion: false,
    active_patches: 128,
    max_lod_depth: 7,
    zoom_progress: 0.4567,
    ...overrides,
  };
}

export interface HudClientCalls {
  readonly zoomPreset: ZoomPresetLevel[];
  readonly startCinematic: number[];
  readonly exitCinematic: number[];
  readonly warpToBody: Array<[number, number, number]>;
  readonly warpToBodyPreset: Array<[number, number, ZoomPresetLevel]>;
  readonly setTimeScale: number[];
  readonly setPaused: boolean[];
  readonly setShowOrbits: boolean[];
  readonly setBloomStrength: number[];
  readonly setReduceMotion: boolean[];
}

export interface FakeHudData {
  readonly systems?: readonly SystemSummary[];
  readonly scenes?: readonly SceneSummary[];
  readonly zoomPresets?: readonly ZoomPresetSummary[];
  readonly metadata?: HudMetadata;
  readonly telemetry?: TelemetrySnapshot;
}

export function createFakeHudClient(data: FakeHudData = {}): {
  client: HudClient;
  calls: HudClientCalls;
  setTelemetry: (next: TelemetrySnapshot) => void;
} {
  const calls: HudClientCalls = {
    zoomPreset: [],
    startCinematic: [],
    exitCinematic: [],
    warpToBody: [],
    warpToBodyPreset: [],
    setTimeScale: [],
    setPaused: [],
    setShowOrbits: [],
    setBloomStrength: [],
    setReduceMotion: [],
  };
  let telemetry = data.telemetry ?? makeTelemetry();
  const metadata = data.metadata ?? sampleHudMetadata;

  const client: HudClient = {
    getSystemsCatalog: () => data.systems ?? sampleSystems,
    getCinematicScenes: () => data.scenes ?? sampleScenes,
    getZoomPresets: () => data.zoomPresets ?? sampleZoomPresets,
    getHudMetadata: () => metadata,
    getTelemetry: () => telemetry,
    zoomPreset: (level) => {
      calls.zoomPreset.push(level);
    },
    startCinematic: (sceneId) => {
      calls.startCinematic.push(sceneId);
      telemetry = {
        ...telemetry,
        mode: "cinematic",
        cinematic_id: sceneId,
        selected_scene_id: sceneId,
      };
    },
    exitCinematic: () => {
      calls.exitCinematic.push(1);
      telemetry = { ...telemetry, mode: "manual", cinematic_id: -1 };
    },
    warpToBodyPreset: (systemIndex, planetIndex, level) => {
      calls.warpToBodyPreset.push([systemIndex, planetIndex, level]);
    },
    setTimeScale: (scale) => {
      calls.setTimeScale.push(scale);
      telemetry = { ...telemetry, time_scale: scale };
    },
    setPaused: (paused) => {
      calls.setPaused.push(paused);
      telemetry = { ...telemetry, paused };
    },
    setShowOrbits: (show) => {
      calls.setShowOrbits.push(show);
      telemetry = { ...telemetry, show_orbits: show };
    },
    setBloomStrength: (strength) => {
      calls.setBloomStrength.push(strength);
      telemetry = { ...telemetry, bloom_strength: strength };
    },
    setReduceMotion: (reduce) => {
      calls.setReduceMotion.push(reduce);
      telemetry = {
        ...telemetry,
        reduce_motion: reduce,
        ...(reduce && telemetry.mode !== "manual" ? { mode: "manual", cinematic_id: -1 } : {}),
      };
    },
  };

  return {
    client,
    calls,
    setTelemetry: (next) => {
      telemetry = next;
    },
  };
}
