import { describe, expect, it } from "vitest";

import {
  detectCoarsePointer,
  findQualityTierByLevel,
  loadPersistedTierId,
  persistQualityTier,
  resolveInitialQualityTier,
  selectQualityTier,
  type QualityStorage,
} from "../../src/engine/qualityPreferences.ts";
import { sampleHudMetadata } from "./domFixture.ts";

const quality = sampleHudMetadata.quality;

function coarseMatchMedia(query: string): { matches: boolean } {
  return { matches: query === "(pointer: coarse)" };
}

function memoryStorage(initial: Record<string, string> = {}): QualityStorage & {
  readonly values: Record<string, string>;
  writes: number;
} {
  const values = { ...initial };
  return {
    values,
    writes: 0,
    getItem(key: string): string | null {
      return Object.hasOwn(values, key) ? (values[key] ?? null) : null;
    },
    setItem(key: string, value: string): void {
      this.writes += 1;
      values[key] = value;
    },
  };
}

describe("quality persistence and capability defaults", () => {
  it("selects valid persisted tiers over capability defaults and validates unknown values", () => {
    expect(selectQualityTier(quality, "ultra", false).id).toBe("ultra");
    expect(selectQualityTier(quality, "performance", true).id).toBe("performance");
    expect(selectQualityTier(quality, "corrupted", false).id).toBe(quality.default_tier);
    expect(selectQualityTier(quality, "corrupted", true).id).toBe(quality.coarse_pointer_tier);
    expect(selectQualityTier(quality, null, false).id).toBe("high");
    expect(selectQualityTier(quality, null, true).id).toBe("balanced");
    expect(selectQualityTier(quality, "", true).id).toBe("balanced");
    expect(findQualityTierByLevel(quality, 2)?.id).toBe("high");
    expect(findQualityTierByLevel(quality, 9)).toBeUndefined();
  });

  it("loads and persists safely with unavailable or throwing storage", () => {
    const storage = memoryStorage();
    expect(loadPersistedTierId(quality, storage)).toBeNull();
    expect(persistQualityTier(quality, "performance", storage)).toBe(true);
    expect(storage.values[quality.storage_key]).toBe("performance");
    expect(loadPersistedTierId(quality, storage)).toBe("performance");
    expect(persistQualityTier(quality, "not-a-tier", storage)).toBe(false);
    expect(storage.values[quality.storage_key]).toBe("performance");
    expect(loadPersistedTierId(quality, null)).toBeNull();
    expect(persistQualityTier(quality, "ultra", null)).toBe(false);

    const throwing: QualityStorage = {
      getItem(): string | null {
        throw new Error("blocked");
      },
      setItem(): void {
        throw new Error("blocked");
      },
    };
    expect(loadPersistedTierId(quality, throwing)).toBeNull();
    expect(persistQualityTier(quality, "balanced", throwing)).toBe(false);
  });

  it("resolves initial tier from persisted preference, coarse pointer, and matchMedia", () => {
    const storage = memoryStorage({ [quality.storage_key]: "ultra" });
    expect(resolveInitialQualityTier(quality, { storage, coarsePointer: true }).id).toBe("ultra");

    const invalid = memoryStorage({ [quality.storage_key]: "nonsense" });
    expect(resolveInitialQualityTier(quality, { storage: invalid, coarsePointer: false }).id).toBe(
      "high",
    );
    expect(resolveInitialQualityTier(quality, { storage: invalid, coarsePointer: true }).id).toBe(
      "balanced",
    );

    expect(
      resolveInitialQualityTier(quality, { storage: null, matchMedia: coarseMatchMedia }).id,
    ).toBe("balanced");
    expect(
      resolveInitialQualityTier(quality, {
        storage: null,
        matchMedia: () => ({ matches: false }),
      }).id,
    ).toBe("high");
  });

  it("detects coarse pointer safely", () => {
    expect(detectCoarsePointer(coarseMatchMedia)).toBe(true);
    expect(detectCoarsePointer(() => ({ matches: false }))).toBe(false);
    expect(
      detectCoarsePointer(() => {
        throw new Error("unavailable");
      }),
    ).toBe(false);
  });
});
