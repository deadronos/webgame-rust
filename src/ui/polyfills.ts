/**
 * Feature-detected conditional polyfills and graceful fallbacks per Modern Web Guidance:
 * - `@oddbird/popover-polyfill` loaded ONLY when `popover` is unsupported
 * - `invokers-polyfill` loaded ONLY when `commandForElement` is unsupported
 * - Roving-tabindex toolbar fallback installed ONLY when native `focusgroup` is unsupported
 */

import { normalizeError } from "../errors.ts";

export type PolyfillFeature = "popover" | "invokers";

export interface PolyfillFailure {
  readonly feature: PolyfillFeature;
  readonly error: Error;
}

export interface PlatformPolyfillResult {
  readonly popoverReady: boolean;
  readonly invokersReady: boolean;
  readonly failures: readonly PolyfillFailure[];
  readonly allReady: boolean;
}

export interface PlatformPolyfillEnvironment {
  hasPopover(): boolean;
  hasInvokers(): boolean;
}

export interface PlatformPolyfillOptions {
  readonly timeoutMs?: number;
  readonly environment?: PlatformPolyfillEnvironment;
  readonly loadPopover?: () => Promise<unknown>;
  readonly loadInvokers?: () => Promise<unknown>;
}

const DEFAULT_POLYFILL_TIMEOUT_MS = 10_000;

export function hasPopoverSupport(): boolean {
  return (
    typeof HTMLElement !== "undefined" &&
    "popover" in HTMLElement.prototype &&
    typeof HTMLElement.prototype.showPopover === "function"
  );
}

export function hasInvokerSupport(): boolean {
  return (
    typeof HTMLButtonElement !== "undefined" && "commandForElement" in HTMLButtonElement.prototype
  );
}

const defaultEnvironment: PlatformPolyfillEnvironment = {
  hasPopover: hasPopoverSupport,
  hasInvokers: hasInvokerSupport,
};

async function loadWithTimeout(
  loader: () => Promise<unknown>,
  timeoutMs: number,
  label: string,
): Promise<void> {
  const loadPromise = Promise.resolve().then(loader);
  if (timeoutMs <= 0) {
    await loadPromise;
    return;
  }

  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    await Promise.race([
      loadPromise,
      new Promise<never>((_resolve, reject) => {
        timer = setTimeout(() => {
          reject(new Error(`${label} timed out after ${timeoutMs} ms`));
        }, timeoutMs);
      }),
    ]);
  } finally {
    if (timer !== undefined) {
      clearTimeout(timer);
    }
  }
}

async function loadPolyfillFeature(
  feature: PolyfillFeature,
  loader: () => Promise<unknown>,
  isReady: () => boolean,
  timeoutMs: number,
  failures: PolyfillFailure[],
): Promise<boolean> {
  const label = feature === "popover" ? "Popover polyfill" : "Invokers polyfill";
  try {
    await loadWithTimeout(loader, timeoutMs, label);
  } catch (err: unknown) {
    failures.push({ feature, error: normalizeError(err) });
    return false;
  }

  if (!isReady()) {
    failures.push({
      feature,
      error: new Error(`${label} loaded but the expected platform feature is still unavailable`),
    });
    return false;
  }
  return true;
}

export async function initPlatformPolyfills(
  options: PlatformPolyfillOptions = {},
): Promise<PlatformPolyfillResult> {
  const environment = options.environment ?? defaultEnvironment;
  const timeoutMs = options.timeoutMs ?? DEFAULT_POLYFILL_TIMEOUT_MS;
  const loadPopover = options.loadPopover ?? (() => import("@oddbird/popover-polyfill"));
  const loadInvokers = options.loadInvokers ?? (() => import("invokers-polyfill"));
  const failures: PolyfillFailure[] = [];

  const [popoverReady, invokersReady] = await Promise.all([
    environment.hasPopover()
      ? Promise.resolve(true)
      : loadPolyfillFeature(
          "popover",
          loadPopover,
          () => environment.hasPopover(),
          timeoutMs,
          failures,
        ),
    environment.hasInvokers()
      ? Promise.resolve(true)
      : loadPolyfillFeature(
          "invokers",
          loadInvokers,
          () => environment.hasInvokers(),
          timeoutMs,
          failures,
        ),
  ]);

  return {
    popoverReady,
    invokersReady,
    failures,
    allReady: popoverReady && invokersReady,
  };
}

function runInvokerCommand(target: Element, command: string): void {
  switch (command) {
    case "show-popover":
      if (target instanceof HTMLElement && typeof target.showPopover === "function") {
        target.showPopover();
      }
      break;
    case "hide-popover":
      if (target instanceof HTMLElement && typeof target.hidePopover === "function") {
        target.hidePopover();
      }
      break;
    case "toggle-popover":
      if (target instanceof HTMLElement && typeof target.togglePopover === "function") {
        target.togglePopover();
      }
      break;
    case "show-modal":
      if (target instanceof HTMLDialogElement && typeof target.showModal === "function") {
        target.showModal();
      }
      break;
    case "close":
      if (target instanceof HTMLDialogElement && typeof target.close === "function") {
        target.close();
      } else if (target instanceof HTMLElement && typeof target.hidePopover === "function") {
        target.hidePopover();
      }
      break;
    default:
      break;
  }
}

/**
 * Minimal commandfor click fallback used only when the invokers polyfill failed to load.
 * Listener is tied to the supplied AbortSignal so teardown removes it cleanly.
 */
export function installInvokerClickFallback(signal: AbortSignal): void {
  if (typeof document === "undefined") {
    return;
  }

  document.addEventListener(
    "click",
    (event) => {
      const target = event.target;
      if (!(target instanceof Element)) {
        return;
      }
      const invoker = target.closest("button[commandfor]");
      if (!(invoker instanceof HTMLButtonElement) || invoker.disabled) {
        return;
      }
      if (event.defaultPrevented) {
        return;
      }
      const targetId = invoker.getAttribute("commandfor");
      if (!targetId) {
        return;
      }
      const commandTarget = document.getElementById(targetId);
      if (!commandTarget) {
        return;
      }
      const command = invoker.getAttribute("command") ?? "toggle-popover";
      try {
        event.preventDefault();
        runInvokerCommand(commandTarget, command);
      } catch (err: unknown) {
        console.warn("Aether invoker fallback failed:", err);
      }
    },
    { signal },
  );
}

/**
 * Applies graceful UI fallbacks for feature/polyfill failures without blocking startup.
 */
export function installPolyfillFallbacks(
  result: PlatformPolyfillResult,
  signal: AbortSignal,
): void {
  if (typeof document === "undefined") {
    return;
  }

  if (!result.popoverReady) {
    for (const id of ["atlas-popover", "cinema-popover"]) {
      const popover = document.getElementById(id);
      if (popover) {
        popover.hidden = true;
      }
    }
    for (const id of ["btn-atlas", "btn-scenes"]) {
      const button = document.getElementById(id);
      if (button instanceof HTMLButtonElement) {
        button.disabled = true;
        button.setAttribute("aria-disabled", "true");
        button.title = "Popover controls are unavailable in this browser";
      }
    }
  }

  if (!result.invokersReady) {
    installInvokerClickFallback(signal);
  }
}

export function installToolbarFocusgroupFallback(toolbar: HTMLElement, signal?: AbortSignal): void {
  if ("focusGroup" in HTMLElement.prototype) {
    return;
  }

  const items = Array.from(toolbar.querySelectorAll<HTMLButtonElement>("button"));
  if (items.length === 0) return;

  items.forEach((btn, idx) => {
    btn.tabIndex = idx === 0 ? 0 : -1;
  });

  const listenerOptions = signal ? { signal } : undefined;

  toolbar.addEventListener(
    "focusin",
    (event) => {
      const target = event.target;
      if (!(target instanceof HTMLButtonElement)) return;
      if (!items.includes(target)) return;
      for (const btn of items) {
        btn.tabIndex = btn === target ? 0 : -1;
      }
    },
    listenerOptions,
  );

  toolbar.addEventListener(
    "keydown",
    (event) => {
      const active = document.activeElement;
      if (!(active instanceof HTMLButtonElement)) return;
      const currentIndex = items.indexOf(active);
      if (currentIndex === -1) return;

      const vertical = toolbar.getAttribute("aria-orientation") === "vertical";
      const rtl = getComputedStyle(toolbar).direction === "rtl";

      let nextIndex: number | null = null;
      if (event.key === "Home") {
        nextIndex = 0;
      } else if (event.key === "End") {
        nextIndex = items.length - 1;
      } else if (vertical) {
        if (event.key === "ArrowDown") nextIndex = (currentIndex + 1) % items.length;
        if (event.key === "ArrowUp") nextIndex = (currentIndex - 1 + items.length) % items.length;
      } else {
        const step = rtl ? -1 : 1;
        if (event.key === "ArrowRight") {
          nextIndex = (currentIndex + step + items.length) % items.length;
        } else if (event.key === "ArrowLeft") {
          nextIndex = (currentIndex - step + items.length) % items.length;
        }
      }

      if (nextIndex !== null) {
        event.preventDefault();
        const nextBtn = items[nextIndex];
        if (nextBtn) {
          nextBtn.focus();
        }
      }
    },
    listenerOptions,
  );
}
