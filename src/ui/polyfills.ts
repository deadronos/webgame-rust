/**
 * Feature-detected conditional polyfills and graceful fallbacks per Modern Web Guidance:
 * - `@oddbird/popover-polyfill` loaded ONLY when `popover` is unsupported
 * - `invokers-polyfill` loaded ONLY when `commandForElement` is unsupported
 * - Roving-tabindex toolbar fallback installed ONLY when native `focusgroup` is unsupported
 */

export function initPlatformPolyfills(): void {
  if (!Object.hasOwn(HTMLElement.prototype, "popover")) {
    void import("@oddbird/popover-polyfill");
  }

  if (!("commandForElement" in HTMLButtonElement.prototype)) {
    void import("invokers-polyfill");
  }
}

export function installToolbarFocusgroupFallback(toolbar: HTMLElement): void {
  if ("focusGroup" in HTMLElement.prototype) {
    return;
  }

  const items = Array.from(toolbar.querySelectorAll<HTMLButtonElement>("button"));
  if (items.length === 0) return;

  items.forEach((btn, idx) => {
    btn.tabIndex = idx === 0 ? 0 : -1;
  });

  toolbar.addEventListener("focusin", (event) => {
    const target = event.target;
    if (!(target instanceof HTMLButtonElement)) return;
    if (!items.includes(target)) return;
    for (const btn of items) {
      btn.tabIndex = btn === target ? 0 : -1;
    }
  });

  toolbar.addEventListener("keydown", (event) => {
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
  });
}
