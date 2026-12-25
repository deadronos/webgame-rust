import { describe, expect, it } from "vitest";

import {
  BridgeContractError,
  decodeCinematicScenes,
  decodeSystemsCatalog,
  decodeTelemetry,
  decodeZoomPresets,
} from "../../src/engine/bridge.ts";
import { makeTelemetry, sampleScenes, sampleSystems, sampleZoomPresets } from "./domFixture.ts";

describe("bridge contract decoders", () => {
  it("accepts valid summaries, scenes, zoom presets, and telemetry", () => {
    expect(decodeSystemsCatalog(sampleSystems)).toEqual(sampleSystems);
    expect(decodeCinematicScenes(sampleScenes)).toEqual(sampleScenes);
    expect(decodeZoomPresets(sampleZoomPresets)).toEqual(sampleZoomPresets);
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
});
