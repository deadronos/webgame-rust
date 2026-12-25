/**
 * User-interface preference helpers. Preferences are persisted locally and validated at the
 * boundary; the Rust engine remains authoritative for the live reduce-motion state carried in
 * telemetry.
 */

export const REDUCE_MOTION_STORAGE_KEY = "aether.reduce-motion";

export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export function getSafeLocalStorage(): StorageLike | null {
  try {
    if (typeof window === "undefined" || !window.localStorage) {
      return null;
    }
    return window.localStorage;
  } catch {
    return null;
  }
}

export function readStoredReduceMotion(storage: StorageLike | null): boolean | null {
  if (!storage) return null;
  try {
    const raw = storage.getItem(REDUCE_MOTION_STORAGE_KEY);
    if (raw === "true") return true;
    if (raw === "false") return false;
    return null;
  } catch {
    return null;
  }
}

export function writeStoredReduceMotion(storage: StorageLike | null, value: boolean): boolean {
  if (!storage) return false;
  try {
    storage.setItem(REDUCE_MOTION_STORAGE_KEY, String(value));
    return true;
  } catch {
    return false;
  }
}

export function prefersReducedMotion(): boolean {
  try {
    return (
      typeof window !== "undefined" &&
      typeof window.matchMedia === "function" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    );
  } catch {
    return false;
  }
}

/**
 * Resolve the startup preference: an explicit saved choice wins; otherwise follow the browser's
 * `prefers-reduced-motion` setting; otherwise keep the default cinematic experience.
 */
export function resolveInitialReduceMotion(
  storage: StorageLike | null,
  systemPrefersReducedMotion: boolean,
): boolean {
  return readStoredReduceMotion(storage) ?? systemPrefersReducedMotion;
}
