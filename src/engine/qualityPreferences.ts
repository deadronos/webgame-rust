import type { HudMetadata, QualityTierSummary } from "./types.ts";

/** Minimal storage surface so preference logic can be tested without a real browser. */
export interface QualityStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export type MatchMediaFn = (query: string) => { matches: boolean };

/** Detect coarse primary pointers (touch-first devices) safely; unsupported APIs default to false. */
export function detectCoarsePointer(matchMedia?: MatchMediaFn | null): boolean {
  try {
    const impl =
      matchMedia ??
      (typeof window !== "undefined" && typeof window.matchMedia === "function"
        ? window.matchMedia.bind(window)
        : null);
    if (!impl) return false;
    return impl("(pointer: coarse)").matches === true;
  } catch {
    return false;
  }
}

function defaultStorage(): QualityStorage | null {
  try {
    if (typeof window === "undefined") return null;
    const storage = window.localStorage;
    // Access itself can throw in sandboxed/private contexts; probe before returning.
    void storage.length;
    return storage;
  } catch {
    return null;
  }
}

function resolveStorage(storage: QualityStorage | null | undefined): QualityStorage | null {
  return storage === undefined ? defaultStorage() : storage;
}

/** Read the persisted tier id, ignoring missing storage and throwing storage implementations. */
export function loadPersistedTierId(
  metadata: HudMetadata["quality"],
  storage?: QualityStorage | null,
): string | null {
  const target = resolveStorage(storage);
  if (!target) return null;
  try {
    const value = target.getItem(metadata.storage_key);
    return typeof value === "string" && value.length > 0 ? value : null;
  } catch {
    return null;
  }
}

/** Persist a validated tier id; returns false (never throws) if storage is unavailable. */
export function persistQualityTier(
  metadata: HudMetadata["quality"],
  tierId: string,
  storage?: QualityStorage | null,
): boolean {
  const target = resolveStorage(storage);
  if (!target) return false;
  if (!metadata.tiers.some((tier) => tier.id === tierId)) return false;
  try {
    target.setItem(metadata.storage_key, tierId);
    return true;
  } catch {
    return false;
  }
}

/** Resolve the effective tier from a persisted id (validated against metadata) or capability defaults. */
export function selectQualityTier(
  metadata: HudMetadata["quality"],
  persistedTierId: string | null,
  coarsePointer: boolean,
): QualityTierSummary {
  if (persistedTierId !== null) {
    const persisted = metadata.tiers.find((tier) => tier.id === persistedTierId);
    if (persisted) return persisted;
  }
  const fallbackId = coarsePointer ? metadata.coarse_pointer_tier : metadata.default_tier;
  const fallback = metadata.tiers.find((tier) => tier.id === fallbackId) ?? metadata.tiers[0];
  if (!fallback) {
    throw new Error("HUD quality metadata has no selectable tiers");
  }
  return fallback;
}

export function findQualityTierByLevel(
  metadata: HudMetadata["quality"],
  level: number,
): QualityTierSummary | undefined {
  return metadata.tiers.find((tier) => tier.level === level);
}

export interface InitialQualityOptions {
  storage?: QualityStorage | null;
  coarsePointer?: boolean;
  matchMedia?: MatchMediaFn | null;
}

/** Load persisted preference if valid, otherwise choose a sensible capability-based default. */
export function resolveInitialQualityTier(
  metadata: HudMetadata["quality"],
  options: InitialQualityOptions = {},
): QualityTierSummary {
  const coarsePointer = options.coarsePointer ?? detectCoarsePointer(options.matchMedia ?? null);
  const persistedTierId = loadPersistedTierId(metadata, options.storage);
  return selectQualityTier(metadata, persistedTierId, coarsePointer);
}
