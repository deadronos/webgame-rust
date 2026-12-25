import { describe, expect, it } from "vitest";

import {
  resolveKeyboardScope,
  shouldHandleGameKeydown,
  type DocumentLike,
  type ElementLike,
  type KeyboardEventLike,
} from "../../src/engine/keyboardScope.ts";

function element(
  tagName: string,
  attributes: Record<string, string> = {},
  parentElement: ElementLike | null = null,
): ElementLike {
  return {
    tagName,
    parentElement,
    getAttribute: (name) => attributes[name] ?? null,
  };
}

function event(code: string, target: ElementLike | null = null): KeyboardEventLike {
  return { code, target: target as EventTarget | null };
}

function doc(activeElement: ElementLike | null = null, popoverOpen = false): DocumentLike {
  return {
    activeElement,
    querySelector: (selector) => {
      if (selector === "dialog[open]") return null;
      if (selector === ":popover-open") return popoverOpen ? element("SECTION") : null;
      return null;
    },
  };
}

describe("keyboard scope", () => {
  it("allows non-conflicting command letters on focused buttons but blocks native/control keys", () => {
    const button = element("BUTTON");
    const page = doc(button);
    expect(shouldHandleGameKeydown(event("KeyH", button), page)).toBe(true);
    expect(shouldHandleGameKeydown(event("Digit2", button), page)).toBe(true);
    expect(shouldHandleGameKeydown(event("Space", button), page)).toBe(false);
    expect(shouldHandleGameKeydown(event("Enter", button), page)).toBe(false);
    expect(shouldHandleGameKeydown(event("ArrowRight", button), page)).toBe(false);
    expect(shouldHandleGameKeydown(event("KeyW", button), page)).toBe(false);
  });

  it("blocks shortcuts while editing or inside a modal dialog", () => {
    const input = element("INPUT");
    expect(shouldHandleGameKeydown(event("KeyH", input), doc(input))).toBe(false);

    const editable = element("DIV", { contenteditable: "true" });
    expect(shouldHandleGameKeydown(event("KeyH", editable), doc(editable))).toBe(false);

    const button = element("BUTTON");
    const dialogPage: DocumentLike = {
      activeElement: button,
      querySelector: (selector) => (selector === "dialog[open]" ? element("DIALOG") : null),
    };
    expect(shouldHandleGameKeydown(event("KeyH", button), dialogPage)).toBe(false);
  });

  it("blocks shortcuts while a popover is open or an IME composition is active", () => {
    const button = element("BUTTON");
    expect(shouldHandleGameKeydown(event("KeyH", button), doc(button, true))).toBe(false);
    expect(
      shouldHandleGameKeydown({ ...event("KeyH", button), isComposing: true }, doc(button)),
    ).toBe(false);
  });

  it("reports a resolved scope for tests and callers", () => {
    const button = element("BUTTON");
    const scope = resolveKeyboardScope(event("KeyH", button), doc(button));
    expect(scope).toEqual({
      editable: false,
      interactive: true,
      dialogOpen: false,
      popoverOpen: false,
    });
  });
});
