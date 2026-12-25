import { afterEach, describe, expect, it, vi } from "vitest";

import {
  REDUCE_MOTION_STORAGE_KEY,
  getSafeLocalStorage,
  prefersReducedMotion,
  readStoredReduceMotion,
  resolveInitialReduceMotion,
  writeStoredReduceMotion,
  type StorageLike,
} from "../../src/ui/preferences.ts";

function memoryStorage(initial: Record<string, string> = {}): StorageLike & {
  values: Map<string, string>;
} {
  const values = new Map(Object.entries(initial));
  return {
    values,
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => {
      values.set(key, value);
    },
  };
}

afterEach(() => {
  vi.restoreAllMocks();
  delete document.documentElement.dataset.reduceMotion;
});

describe("motion preference storage", () => {
  it("reads and writes explicit boolean values", () => {
    const storage = memoryStorage();
    expect(readStoredReduceMotion(storage)).toBeNull();
    expect(writeStoredReduceMotion(storage, true)).toBe(true);
    expect(storage.values.get(REDUCE_MOTION_STORAGE_KEY)).toBe("true");
    expect(readStoredReduceMotion(storage)).toBe(true);

    expect(writeStoredReduceMotion(storage, false)).toBe(true);
    expect(readStoredReduceMotion(storage)).toBe(false);
  });

  it("ignores invalid values and survives unavailable or throwing storage", () => {
    const invalid = memoryStorage({ [REDUCE_MOTION_STORAGE_KEY]: "sometimes" });
    expect(readStoredReduceMotion(invalid)).toBeNull();
    expect(readStoredReduceMotion(null)).toBeNull();
    expect(writeStoredReduceMotion(null, true)).toBe(false);

    const throwing: StorageLike = {
      getItem: () => {
        throw new Error("blocked");
      },
      setItem: () => {
        throw new Error("quota");
      },
    };
    expect(readStoredReduceMotion(throwing)).toBeNull();
    expect(writeStoredReduceMotion(throwing, true)).toBe(false);
  });

  it("resolves explicit saved choices ahead of system reduced-motion preference", () => {
    expect(resolveInitialReduceMotion(null, true)).toBe(true);
    expect(resolveInitialReduceMotion(null, false)).toBe(false);
    expect(
      resolveInitialReduceMotion(memoryStorage({ [REDUCE_MOTION_STORAGE_KEY]: "false" }), true),
    ).toBe(false);
    expect(
      resolveInitialReduceMotion(memoryStorage({ [REDUCE_MOTION_STORAGE_KEY]: "true" }), false),
    ).toBe(true);
    expect(
      resolveInitialReduceMotion(memoryStorage({ [REDUCE_MOTION_STORAGE_KEY]: "bogus" }), true),
    ).toBe(true);
  });

  it("detects the browser reduced-motion media query and safe local storage", () => {
    const originalMatchMedia = window.matchMedia;
    try {
      Object.defineProperty(window, "matchMedia", {
        configurable: true,
        writable: true,
        value: vi.fn(() => ({ matches: true }) as MediaQueryList),
      });
      expect(prefersReducedMotion()).toBe(true);

      Object.defineProperty(window, "matchMedia", {
        configurable: true,
        writable: true,
        value: vi.fn(() => {
          throw new Error("unsupported");
        }),
      });
      expect(prefersReducedMotion()).toBe(false);
    } finally {
      Object.defineProperty(window, "matchMedia", {
        configurable: true,
        writable: true,
        value: originalMatchMedia,
      });
    }

    expect(getSafeLocalStorage()).toBe(window.localStorage);
  });
});
