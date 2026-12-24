import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import type { GalaxyClient } from "../../src/engine/galaxyClient.ts";
import type {
  SceneSummary,
  SystemSummary,
  TelemetrySnapshot,
  ZoomPreset,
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
        archetype: "Volcanic Caldera",
        radius_km: 4_820,
        orbit_au: 0.58,
        has_rings: false,
        is_moon: false,
        accent_hex: "#ff6b2e",
      },
      {
        index: 1,
        name: "Aurelia Prime",
        subtitle: "Alpine Archipelagos & Sunlit Oceans",
        archetype: "Terran Archipelago",
        radius_km: 6_540,
        orbit_au: 1.08,
        has_rings: false,
        is_moon: false,
        accent_hex: "#4dbcff",
      },
      {
        index: 2,
        name: "Titanis",
        subtitle: "Cratered Horizon Moon of Hyperion",
        archetype: "Cratered Moon",
        radius_km: 2_680,
        orbit_au: 0.00614982015248697,
        has_rings: false,
        is_moon: true,
        accent_hex: "#c2ccdd",
      },
      {
        index: 3,
        name: "Hyperion",
        subtitle: "Colossal Ringed Gas Giant",
        archetype: "Banded Gas Giant",
        radius_km: 46_000,
        orbit_au: 3.45,
        has_rings: true,
        is_moon: false,
        accent_hex: "#f2c68a",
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
        archetype: "Bioluminescent Ocean",
        radius_km: 7_150,
        orbit_au: 1.35,
        has_rings: true,
        is_moon: false,
        accent_hex: "#3debd1",
      },
    ],
  },
];

export const sampleScenes: readonly SceneSummary[] = [
  {
    id: 0,
    name: "Grand Galactic Odyssey",
    description: "Seamless plunge from 95,000 ly down to Aurelia's sunlit ridges",
  },
  {
    id: 1,
    name: "Aurelia Sunset Flyover",
    description: "Low-altitude golden-hour swoop across Alpine peaks",
  },
  {
    id: 2,
    name: "Borealis Ring-Shadow Skim",
    description: "Glacial canyon skim beneath towering icy planetary rings",
  },
];

export function makeTelemetry(overrides: Partial<TelemetrySnapshot> = {}): TelemetrySnapshot {
  return {
    system_index: 0,
    system_name: "Helios Prime",
    sector_name: "Orion Spur",
    planet_index: 1,
    planet_name: "Aurelia Prime",
    planet_subtitle: "Alpine Archipelagos & Sunlit Oceans",
    planet_archetype: "Terran Archipelago",
    scale_regime: "Planetary Orbit",
    altitude_display: "7420 km",
    speed_display: "12.3 km/s",
    mode: "cinematic",
    cinematic_id: 0,
    cinematic_caption: "Grand Odyssey · Sweeping 95,000 light-years above the Spiral Galaxy",
    time_scale: 1,
    paused: false,
    active_patches: 128,
    max_lod_depth: 7,
    zoom_progress: 0.4567,
    ...overrides,
  };
}

export interface HudClientCalls {
  readonly zoomPreset: ZoomPreset[];
  readonly startCinematic: number[];
  readonly exitCinematic: number[];
  readonly warpToBody: Array<[number, number, number]>;
  readonly warpToBodyPreset: Array<[number, number, ZoomPreset]>;
  readonly setTimeScale: number[];
  readonly setPaused: boolean[];
  readonly setShowOrbits: boolean[];
  readonly setBloomStrength: number[];
}

export function createFakeHudClient(): { client: GalaxyClient; calls: HudClientCalls } {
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
  };

  const client = {
    getSystemsCatalog: () => sampleSystems,
    getCinematicScenes: () => sampleScenes,
    getTelemetry: () => makeTelemetry(),
    zoomPreset: (level: ZoomPreset) => {
      calls.zoomPreset.push(level);
    },
    startCinematic: (sceneId: number) => {
      calls.startCinematic.push(sceneId);
    },
    exitCinematic: () => {
      calls.exitCinematic.push(1);
    },
    warpToBody: (systemIndex: number, planetIndex: number, destAltRadii: number) => {
      calls.warpToBody.push([systemIndex, planetIndex, destAltRadii]);
    },
    warpToBodyPreset: (systemIndex: number, planetIndex: number, level: ZoomPreset) => {
      calls.warpToBodyPreset.push([systemIndex, planetIndex, level]);
    },
    setTimeScale: (scale: number) => {
      calls.setTimeScale.push(scale);
    },
    setPaused: (paused: boolean) => {
      calls.setPaused.push(paused);
    },
    setShowOrbits: (show: boolean) => {
      calls.setShowOrbits.push(show);
    },
    setBloomStrength: (strength: number) => {
      calls.setBloomStrength.push(strength);
    },
  } as unknown as GalaxyClient;

  return { client, calls };
}
