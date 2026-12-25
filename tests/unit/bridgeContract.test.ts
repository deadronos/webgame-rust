import { describe, expect, it } from "vitest";

import {
  BridgeContractError,
  decodeCinematicScenes,
  decodeHudMetadata,
  decodeSystemsCatalog,
  decodeTelemetry,
  decodeZoomPresets,
} from "../../src/engine/bridge.ts";
import {
  makeTelemetry,
  sampleHudMetadata,
  sampleScenes,
  sampleSystems,
  sampleZoomPresets,
} from "./domFixture.ts";

describe("bridge contract decoders", () => {
  it("accepts valid summaries, scenes, zoom presets, HUD metadata, and telemetry", () => {
    expect(decodeSystemsCatalog(sampleSystems)).toEqual(sampleSystems);
    expect(decodeCinematicScenes(sampleScenes)).toEqual(sampleScenes);
    expect(decodeZoomPresets(sampleZoomPresets)).toEqual(sampleZoomPresets);
    expect(decodeHudMetadata(sampleHudMetadata)).toEqual(sampleHudMetadata);
    expect(decodeTelemetry(makeTelemetry())).toEqual(makeTelemetry());
  });

  it("rejects malformed telemetry payloads with field paths", () => {
    expect(() => decodeTelemetry(null)).toThrowError(BridgeContractError);
    expect(() => decodeTelemetry({ ...makeTelemetry(), mode: "teleport" })).toThrowError(
      /telemetry\.mode/,
    );
    expect(() =>
      decodeTelemetry({ ...makeTelemetry(), planet_archetype: "Banded Gas Giant" }),
    ).toThrowError(/telemetry\.planet_archetype/);
    expect(() =>
      decodeTelemetry({ ...makeTelemetry(), scale_regime: "Planetary Orbit" }),
    ).toThrowError(/telemetry\.scale_regime/);
    expect(() => decodeTelemetry({ ...makeTelemetry(), zoom_progress: 1.4 })).toThrowError(
      /telemetry\.zoom_progress/,
    );
    expect(() => decodeTelemetry({ ...makeTelemetry(), active_patches: Number.NaN })).toThrowError(
      /telemetry\.active_patches/,
    );
    expect(() => decodeTelemetry({ ...makeTelemetry(), planet_name: undefined })).toThrowError(
      /telemetry\.planet_name/,
    );
    expect(() => decodeTelemetry({ ...makeTelemetry(), show_orbits: "yes" })).toThrowError(
      /telemetry\.show_orbits/,
    );
    expect(() =>
      decodeTelemetry({ ...makeTelemetry(), bloom_strength: Number.POSITIVE_INFINITY }),
    ).toThrowError(/telemetry\.bloom_strength/);
    expect(() => decodeTelemetry({ ...makeTelemetry(), selected_scene_id: -1 })).toThrowError(
      /telemetry\.selected_scene_id/,
    );
    expect(() => decodeTelemetry({ ...makeTelemetry(), reduce_motion: "no" })).toThrowError(
      /telemetry\.reduce_motion/,
    );
  });

  it("validates nested atlas metadata and typed action presets", () => {
    expect(() => decodeSystemsCatalog({})).toThrowError(/systems_catalog/);
    expect(() => decodeSystemsCatalog([{ ...sampleSystems[0], planets: "nope" }])).toThrowError(
      /systems_catalog\[0\]\.planets/,
    );

    const basePlanet = sampleSystems[0]?.planets[1];
    if (!basePlanet) throw new Error("fixture planet missing");
    const badAction = {
      ...basePlanet,
      actions: [
        {
          id: "surface",
          label: "Surface",
          preset_level: 9,
          target_alt_radii: 0.012,
          announcement: "Descending",
          is_primary: true,
        },
      ],
    };
    expect(() =>
      decodeSystemsCatalog([{ ...sampleSystems[0], planets: [badAction] }]),
    ).toThrowError(/preset_level/);

    expect(() =>
      decodeSystemsCatalog([
        {
          ...sampleSystems[0],
          planets: [
            {
              ...basePlanet,
              archetype: "terran",
              archetype_label: 42,
              actions: [],
            },
          ],
        },
      ]),
    ).toThrowError(/archetype_label/);
  });

  it("validates scene shortcuts and zoom preset metadata", () => {
    expect(() => decodeCinematicScenes([{ ...sampleScenes[0], shortcut_code: 1 }])).toThrowError(
      /shortcut_code/,
    );
    expect(() => decodeCinematicScenes([{ ...sampleScenes[0], order: -1 }])).toThrowError(/order/);
    expect(() => decodeZoomPresets([{ ...sampleZoomPresets[0], id: "hyperzoom" }])).toThrowError(
      /zoom_presets\[0\]\.id/,
    );
    expect(() => decodeZoomPresets([{ ...sampleZoomPresets[0], level: 4 }])).toThrowError(
      /zoom_presets\[0\]\.level/,
    );
  });

  it("validates quality telemetry, tier metadata, and adaptive state contracts", () => {
    expect(() => decodeTelemetry({ ...makeTelemetry(), quality_tier: "potato" })).toThrowError(
      /telemetry\.quality_tier/,
    );
    expect(() => decodeTelemetry({ ...makeTelemetry(), render_scale: 0 })).toThrowError(
      /telemetry\.render_scale/,
    );
    expect(() => decodeTelemetry({ ...makeTelemetry(), render_scale: 1.2 })).toThrowError(
      /telemetry\.render_scale/,
    );
    expect(() => decodeTelemetry({ ...makeTelemetry(), adaptive_scale: 0 })).toThrowError(
      /telemetry\.adaptive_scale/,
    );
    expect(() => decodeTelemetry({ ...makeTelemetry(), adaptive_state: "fast" })).toThrowError(
      /telemetry\.adaptive_state/,
    );
    expect(() => decodeTelemetry({ ...makeTelemetry(), frame_time_ms: -1 })).toThrowError(
      /telemetry\.frame_time_ms/,
    );
    expect(() => decodeTelemetry({ ...makeTelemetry(), hdr_enabled: "yes" })).toThrowError(
      /telemetry\.hdr_enabled/,
    );
    expect(() => decodeTelemetry({ ...makeTelemetry(), max_texture_size: 1 })).toThrowError(
      /telemetry\.max_texture_size/,
    );
    expect(() => decodeTelemetry({ ...makeTelemetry(), max_texture_size: 2048.5 })).toThrowError(
      /telemetry\.max_texture_size/,
    );

    const badTiers = sampleHudMetadata.quality.tiers.slice(0, 3);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        quality: { ...sampleHudMetadata.quality, tiers: badTiers },
      }),
    ).toThrowError(/hud_metadata\.quality\.tiers/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        quality: {
          ...sampleHudMetadata.quality,
          tiers: sampleHudMetadata.quality.tiers.map((tier, index) =>
            index === 1 ? { ...tier, level: 0 } : tier,
          ),
        },
      }),
    ).toThrowError(/hud_metadata\.quality\.tiers\[1\]\.level/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        quality: {
          ...sampleHudMetadata.quality,
          tiers: sampleHudMetadata.quality.tiers.map((tier, index) =>
            index === 0 ? { ...tier, id: "turbo" } : tier,
          ),
        },
      }),
    ).toThrowError(/hud_metadata\.quality\.tiers\[0\]\.id/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        quality: {
          ...sampleHudMetadata.quality,
          tiers: sampleHudMetadata.quality.tiers.map((tier, index) =>
            index === 0 ? { ...tier, dpr_cap: 0 } : tier,
          ),
        },
      }),
    ).toThrowError(/hud_metadata\.quality\.tiers\[0\]\.dpr_cap/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        quality: { ...sampleHudMetadata.quality, default_tier: "extreme" },
      }),
    ).toThrowError(/hud_metadata\.quality\.default_tier/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        quality: { ...sampleHudMetadata.quality, coarse_pointer_tier: "unknown" },
      }),
    ).toThrowError(/hud_metadata\.quality\.coarse_pointer_tier/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        quality: { ...sampleHudMetadata.quality, storage_key: "" },
      }),
    ).toThrowError(/hud_metadata\.quality\.storage_key/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        quality: { ...sampleHudMetadata.quality, adaptive_budget_ms: 0 },
      }),
    ).toThrowError(/hud_metadata\.quality\.adaptive_budget_ms/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        quality: { ...sampleHudMetadata.quality, adaptive_restore_ratio: 1 },
      }),
    ).toThrowError(/hud_metadata\.quality\.adaptive_restore_ratio/);
  });

  it("validates HUD metadata limits, shortcuts, help, and initial state", () => {
    expect(() => decodeHudMetadata(null)).toThrowError(/hud_metadata/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        time_scale: { ...sampleHudMetadata.time_scale, max: 0 },
      }),
    ).toThrowError(/hud_metadata\.time_scale\.max/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        time_scale: { ...sampleHudMetadata.time_scale, step: 0 },
      }),
    ).toThrowError(/hud_metadata\.time_scale\.step/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        bloom_strength: { ...sampleHudMetadata.bloom_strength, default_value: 5 },
      }),
    ).toThrowError(/hud_metadata\.bloom_strength\.default_value/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        shortcuts: [{ ...sampleHudMetadata.shortcuts[0], command: "launch_rocket" }],
      }),
    ).toThrowError(/hud_metadata\.shortcuts\[0\]\.command/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        shortcuts: [sampleHudMetadata.shortcuts[0], sampleHudMetadata.shortcuts[0]],
      }),
    ).toThrowError(/hud_metadata\.shortcuts\[1\]\.code/);
    expect(() =>
      decodeHudMetadata({
        ...sampleHudMetadata,
        help: [{ keys: "H", description: 42 }],
      }),
    ).toThrowError(/hud_metadata\.help\[0\]\.description/);
    expect(() => decodeHudMetadata({ ...sampleHudMetadata, initial_scene_id: -1 })).toThrowError(
      /hud_metadata\.initial_scene_id/,
    );
    expect(() => decodeHudMetadata({ ...sampleHudMetadata, initial_paused: "no" })).toThrowError(
      /hud_metadata\.initial_paused/,
    );
    expect(() =>
      decodeHudMetadata({ ...sampleHudMetadata, default_reduce_motion: "no" }),
    ).toThrowError(/hud_metadata\.default_reduce_motion/);
  });
});
