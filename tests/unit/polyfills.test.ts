import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const polyfillLoads = vi.hoisted(() => ({ popover: 0, invokers: 0 }));

type Restore = () => void;

function overridePrototypeProperty(
  proto: object,
  key: string,
  present: boolean,
  value = {},
): Restore {
  const original = Object.getOwnPropertyDescriptor(proto, key);
  const record = proto as Record<string, unknown>;
  if (present) {
    Object.defineProperty(proto, key, { configurable: true, writable: true, value });
  } else {
    delete record[key];
  }
  return () => {
    if (original) {
      Object.defineProperty(proto, key, original);
    } else {
      delete record[key];
    }
  };
}

function flushAsyncWork(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

async function loadPolyfills() {
  vi.resetModules();
  vi.doMock("@oddbird/popover-polyfill", () => {
    polyfillLoads.popover += 1;
    return {};
  });
  vi.doMock("invokers-polyfill", () => {
    polyfillLoads.invokers += 1;
    return {};
  });
  return await import("../../src/ui/polyfills.ts");
}

let restores: Restore[] = [];

beforeEach(() => {
  polyfillLoads.popover = 0;
  polyfillLoads.invokers = 0;
  restores = [];
});

afterEach(() => {
  for (let index = restores.length - 1; index >= 0; index -= 1) {
    restores[index]?.();
  }
  restores = [];
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

describe("initPlatformPolyfills", () => {
  it("loads both polyfills only when their platform features are missing", async () => {
    restores.push(overridePrototypeProperty(HTMLElement.prototype, "popover", false));
    restores.push(
      overridePrototypeProperty(HTMLButtonElement.prototype, "commandForElement", false),
    );

    const { initPlatformPolyfills } = await loadPolyfills();
    await initPlatformPolyfills();
    await flushAsyncWork();

    expect(polyfillLoads).toEqual({ popover: 1, invokers: 1 });
  });

  it("skips polyfills when native popover and invoker commands are supported", async () => {
    restores.push(overridePrototypeProperty(HTMLElement.prototype, "popover", true, "auto"));
    restores.push(
      overridePrototypeProperty(HTMLElement.prototype, "showPopover", true, () => undefined),
    );
    restores.push(
      overridePrototypeProperty(HTMLButtonElement.prototype, "commandForElement", true, () => null),
    );

    const { initPlatformPolyfills } = await loadPolyfills();
    await initPlatformPolyfills();
    await flushAsyncWork();

    expect(polyfillLoads).toEqual({ popover: 0, invokers: 0 });
  });

  it("loads each polyfill independently", async () => {
    restores.push(overridePrototypeProperty(HTMLElement.prototype, "popover", true, "auto"));
    restores.push(
      overridePrototypeProperty(HTMLElement.prototype, "showPopover", true, () => undefined),
    );
    restores.push(
      overridePrototypeProperty(HTMLButtonElement.prototype, "commandForElement", false),
    );

    const { initPlatformPolyfills } = await loadPolyfills();
    await initPlatformPolyfills();
    await flushAsyncWork();
    expect(polyfillLoads).toEqual({ popover: 0, invokers: 1 });

    polyfillLoads.popover = 0;
    polyfillLoads.invokers = 0;
    restores.push(overridePrototypeProperty(HTMLElement.prototype, "popover", false));
    restores.push(overridePrototypeProperty(HTMLElement.prototype, "showPopover", false));
    restores.push(
      overridePrototypeProperty(HTMLButtonElement.prototype, "commandForElement", true, () => null),
    );

    const secondModule = await loadPolyfills();
    await secondModule.initPlatformPolyfills();
    await flushAsyncWork();
    expect(polyfillLoads).toEqual({ popover: 1, invokers: 0 });
  });
});

function makeToolbar(buttonCount = 3): {
  toolbar: HTMLDivElement;
  buttons: HTMLButtonElement[];
} {
  const toolbar = document.createElement("div");
  toolbar.setAttribute("role", "toolbar");
  const buttons: HTMLButtonElement[] = [];
  for (let i = 0; i < buttonCount; i += 1) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = `Button ${i}`;
    toolbar.append(button);
    buttons.push(button);
  }
  document.body.append(toolbar);
  return { toolbar, buttons };
}

function press(key: string, target: Element): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
  target.dispatchEvent(event);
  return event;
}

describe("installToolbarFocusgroupFallback", () => {
  it("installs roving tabindex and arrow/Home/End navigation", async () => {
    restores.push(overridePrototypeProperty(HTMLElement.prototype, "focusGroup", false));
    const { installToolbarFocusgroupFallback } = await loadPolyfills();
    const { toolbar, buttons } = makeToolbar(3);

    installToolbarFocusgroupFallback(toolbar);
    expect(buttons.map((b) => b.tabIndex)).toEqual([0, -1, -1]);

    buttons[1]!.focus();
    buttons[1]!.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
    expect(buttons.map((b) => b.tabIndex)).toEqual([-1, 0, -1]);

    const right = press("ArrowRight", buttons[1]!);
    expect(right.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(buttons[2]);

    press("ArrowRight", buttons[2]!);
    expect(document.activeElement).toBe(buttons[0]);

    press("ArrowLeft", buttons[0]!);
    expect(document.activeElement).toBe(buttons[2]);

    press("Home", buttons[2]!);
    expect(document.activeElement).toBe(buttons[0]);

    press("End", buttons[0]!);
    expect(document.activeElement).toBe(buttons[2]);

    const unrelated = press("KeyA", buttons[2]!);
    expect(unrelated.defaultPrevented).toBe(false);
    expect(document.activeElement).toBe(buttons[2]);
  });

  it("supports vertical and right-to-left toolbars", async () => {
    restores.push(overridePrototypeProperty(HTMLElement.prototype, "focusGroup", false));
    const { installToolbarFocusgroupFallback } = await loadPolyfills();

    const vertical = makeToolbar(3);
    vertical.toolbar.setAttribute("aria-orientation", "vertical");
    installToolbarFocusgroupFallback(vertical.toolbar);
    vertical.buttons[0]!.focus();
    vertical.buttons[0]!.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));

    press("ArrowDown", vertical.buttons[0]!);
    expect(document.activeElement).toBe(vertical.buttons[1]);
    press("ArrowDown", vertical.buttons[1]!);
    expect(document.activeElement).toBe(vertical.buttons[2]);
    press("ArrowUp", vertical.buttons[2]!);
    expect(document.activeElement).toBe(vertical.buttons[1]);
    const horizontalKey = press("ArrowLeft", vertical.buttons[1]!);
    expect(horizontalKey.defaultPrevented).toBe(false);
    expect(document.activeElement).toBe(vertical.buttons[1]);

    document.body.innerHTML = "";
    const rtl = makeToolbar(3);
    rtl.toolbar.style.direction = "rtl";
    installToolbarFocusgroupFallback(rtl.toolbar);
    rtl.buttons[1]!.focus();
    rtl.buttons[1]!.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));

    const computed = getComputedStyle(rtl.toolbar).direction;
    if (computed === "rtl") {
      press("ArrowRight", rtl.buttons[1]!);
      expect(document.activeElement).toBe(rtl.buttons[0]);
      press("ArrowLeft", rtl.buttons[0]!);
      expect(document.activeElement).toBe(rtl.buttons[1]);
    } else {
      // happy-dom may not resolve authored RTL direction; verify LTR fallback still works.
      press("ArrowRight", rtl.buttons[1]!);
      expect(document.activeElement).toBe(rtl.buttons[2]);
    }
  });

  it("does nothing when native focusgroup is supported", async () => {
    restores.push(overridePrototypeProperty(HTMLElement.prototype, "focusGroup", true, {}));
    const { installToolbarFocusgroupFallback } = await loadPolyfills();
    const { toolbar, buttons } = makeToolbar(3);

    installToolbarFocusgroupFallback(toolbar);
    expect(buttons.map((b) => b.tabIndex)).toEqual([0, 0, 0]);
    buttons[0]!.focus();
    const event = press("ArrowRight", buttons[0]!);
    expect(event.defaultPrevented).toBe(false);
    expect(document.activeElement).toBe(buttons[0]);
  });

  it("handles an empty toolbar and ignores non-button events", async () => {
    restores.push(overridePrototypeProperty(HTMLElement.prototype, "focusGroup", false));
    const { installToolbarFocusgroupFallback } = await loadPolyfills();
    const empty = makeToolbar(0);
    expect(() => installToolbarFocusgroupFallback(empty.toolbar)).not.toThrow();

    const { toolbar, buttons } = makeToolbar(2);
    const other = document.createElement("button");
    other.textContent = "Outside";
    document.body.append(other);
    installToolbarFocusgroupFallback(toolbar);

    buttons[0]!.focus();
    other.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
    expect(buttons.map((b) => b.tabIndex)).toEqual([0, -1]);

    other.focus();
    const event = press("ArrowRight", other);
    expect(event.defaultPrevented).toBe(false);
    expect(buttons.map((b) => b.tabIndex)).toEqual([0, -1]);
  });
});
