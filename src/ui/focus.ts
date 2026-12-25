/** Small DOM focus helpers shared by HUD visibility and overlay focus management. */

const FOCUSABLE_SELECTOR = [
  "a[href]",
  "button:not([disabled])",
  "input:not([disabled])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  '[tabindex]:not([tabindex="-1"])',
].join(", ");

export function isFocusableElement(element: HTMLElement | null): boolean {
  if (!element || !element.isConnected) return false;
  if (element.hidden || element.closest("[hidden], [inert]")) return false;
  if (element.getAttribute("aria-hidden") === "true") return false;
  if ("disabled" in element && (element as HTMLButtonElement).disabled) return false;
  return true;
}

export function focusElement(element: HTMLElement | null): boolean {
  if (!element || !isFocusableElement(element)) return false;
  try {
    element.focus({ preventScroll: true });
  } catch {
    element.focus();
  }
  return document.activeElement === element;
}

export function firstFocusableElement(container: HTMLElement): HTMLElement | null {
  const candidates = container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR);
  for (const candidate of candidates) {
    if (isFocusableElement(candidate)) {
      return candidate;
    }
  }
  return null;
}
