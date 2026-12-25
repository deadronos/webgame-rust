import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { TelemetrySnapshot } from "../../src/engine/types.ts";
import { sampleHudMetadata } from "./domFixture.ts";

const fake = vi.hoisted(() => {
  interface FakeEngineRecord {
    canvas: HTMLCanvasElement;
    catalog: unknown;
    scenes: unknown;
    zoomPresets: unknown;
    hudMetadata: unknown;
    telemetry: unknown;
    telemetryCalls: number;
    tickDeltas: number[];
    resizeCalls: Array<[number, number]>;
    pointerDragCalls: Array<[number, number, boolean]>;
    wheelZoomCalls: number[];
    keyCalls: Array<[number, boolean]>;
    startCinematicCalls: number[];
    exitCinematicCalls: number;
    warpCalls: Array<[number, number, number]>;
    warpPresetCalls: Array<[number, number, number]>;
    zoomPresetCalls: number[];
    timeScaleCalls: number[];
    pausedCalls: boolean[];
    orbitsCalls: boolean[];
    bloomCalls: number[];
    reduceMotionCalls: boolean[];
    qualityTierCalls: number[];
    freeCalls: number;
  }

  const defaultTelemetry: TelemetrySnapshot = {
    system_index: 0,
    system_name: "Helios Prime",
    sector_name: "Orion Spur",
    planet_index: 1,
    planet_name: "Aurelia Prime",
    planet_subtitle: "Alpine Archipelagos & Sunlit Oceans",
    planet_archetype: "terran",
    planet_archetype_label: "Terran Archipelago",
    scale_regime: "galactic_sector",
    scale_regime_label: "Galactic Sector",
    altitude_display: "95.0 kly",
    speed_display: "1 c",
    mode: "cinematic",
    cinematic_id: 0,
    selected_scene_id: 0,
    cinematic_caption: "Grand Galactic Odyssey",
    time_scale: 1,
    paused: false,
    show_orbits: true,
    bloom_strength: 0.42,
    reduce_motion: false,
    quality_tier: "high",
    render_scale: 1,
    adaptive_scale: 1,
    adaptive_state: "steady",
    frame_time_ms: 8.3,
    hdr_enabled: true,
    max_texture_size: 16384,
    active_patches: 6,
    max_lod_depth: 0,
    zoom_progress: 0.9,
  };

  const state = {
    initCalls: 0,
    instances: [] as FakeEngineRecord[],
  };

  class FakeGalaxyEngine implements FakeEngineRecord {
    canvas: HTMLCanvasElement;
    catalog: unknown = [];
    scenes: unknown = [];
    zoomPresets: unknown = [];
    hudMetadata: unknown = sampleHudMetadata;
    telemetry: unknown = defaultTelemetry;
    telemetryCalls = 0;
    tickDeltas: number[] = [];
    resizeCalls: Array<[number, number]> = [];
    pointerDragCalls: Array<[number, number, boolean]> = [];
    wheelZoomCalls: number[] = [];
    keyCalls: Array<[number, boolean]> = [];
    startCinematicCalls: number[] = [];
    exitCinematicCalls = 0;
    warpCalls: Array<[number, number, number]> = [];
    warpPresetCalls: Array<[number, number, number]> = [];
    zoomPresetCalls: number[] = [];
    timeScaleCalls: number[] = [];
    pausedCalls: boolean[] = [];
    orbitsCalls: boolean[] = [];
    bloomCalls: number[] = [];
    reduceMotionCalls: boolean[] = [];
    qualityTierCalls: number[] = [];
    freeCalls = 0;

    constructor(canvas: HTMLCanvasElement) {
      this.canvas = canvas;
      state.instances.push(this);
    }

    get_systems_catalog(): unknown {
      return this.catalog;
    }

    get_cinematic_scenes(): unknown {
      return this.scenes;
    }

    get_zoom_presets(): unknown {
      return this.zoomPresets;
    }

    get_hud_metadata(): unknown {
      return this.hudMetadata;
    }

    get_telemetry(): unknown {
      this.telemetryCalls += 1;
      return this.telemetry;
    }

    start_cinematic(sceneId: number): void {
      this.startCinematicCalls.push(sceneId);
    }

    exit_cinematic(): void {
      this.exitCinematicCalls += 1;
    }

    warp_to_body(systemIndex: number, planetIndex: number, destAltRadii: number): void {
      this.warpCalls.push([systemIndex, planetIndex, destAltRadii]);
    }

    warp_to_body_preset(systemIndex: number, planetIndex: number, level: number): void {
      this.warpPresetCalls.push([systemIndex, planetIndex, level]);
    }

    zoom_preset(level: number): void {
      this.zoomPresetCalls.push(level);
    }

    set_time_scale(scale: number): void {
      this.timeScaleCalls.push(scale);
    }

    set_paused(paused: boolean): void {
      this.pausedCalls.push(paused);
    }

    set_show_orbits(show: boolean): void {
      this.orbitsCalls.push(show);
    }

    set_bloom_strength(strength: number): void {
      this.bloomCalls.push(strength);
    }

    set_reduce_motion(reduce: boolean): void {
      this.reduceMotionCalls.push(reduce);
      const telemetry = this.telemetry as TelemetrySnapshot;
      this.telemetry = { ...telemetry, reduce_motion: reduce };
    }

    set_quality_tier(level: number): void {
      this.qualityTierCalls.push(level);
    }

    tick(dtSeconds: number): void {
      this.tickDeltas.push(dtSeconds);
    }

    resize(width: number, height: number): void {
      this.resizeCalls.push([width, height]);
    }

    pointer_drag(dx: number, dy: number, rightButton: boolean): void {
      this.pointerDragCalls.push([dx, dy, rightButton]);
    }

    wheel_zoom(deltaY: number): void {
      this.wheelZoomCalls.push(deltaY);
    }

    set_key_bit(bit: number, down: boolean): void {
      this.keyCalls.push([bit, down]);
    }

    free(): void {
      this.freeCalls += 1;
    }
  }

  return { state, FakeGalaxyEngine, defaultTelemetry };
});

vi.mock("../../src/wasm-pkg/galaxy_sim.js", () => ({
  default: async () => {
    fake.state.initCalls += 1;
  },
  GalaxyEngine: fake.FakeGalaxyEngine,
}));

const { GalaxyClient, MAX_FRAME_DT_SECONDS } = await import("../../src/engine/galaxyClient.ts");

class FakeResizeObserver {
  readonly callback: ResizeObserverCallback;
  checkedTargets: Element[] = [];
  disconnected = false;
  observed = false;

  constructor(callback: ResizeObserverCallback) {
    this.callback = callback;
    resizeObservers.push(this);
  }

  observe(target: Element): void {
    this.observed = true;
    this.checkedTargets.push(target);
  }

  unobserve(): void {
    // Not used by the client; intentionally left blank.
  }

  disconnect(): void {
    this.disconnected = true;
  }

  trigger(): void {
    this.callback([], this as unknown as ResizeObserver);
  }
}

let resizeObservers: FakeResizeObserver[] = [];
let rafQueue: Map<number, FrameRequestCallback> = new Map();
let nextRafId = 1;
let currentTime = 0;
let rafSpy: ReturnType<typeof vi.fn>;
let cancelRafSpy: ReturnType<typeof vi.fn>;

beforeEach(() => {
  fake.state.initCalls = 0;
  fake.state.instances.length = 0;
  resizeObservers = [];
  rafQueue = new Map();
  nextRafId = 1;
  currentTime = 0;

  rafSpy = vi.fn((cb: FrameRequestCallback) => {
    const id = nextRafId;
    nextRafId += 1;
    rafQueue.set(id, cb);
    return id;
  });
  cancelRafSpy = vi.fn((id: number) => {
    rafQueue.delete(id);
  });
  vi.stubGlobal("requestAnimationFrame", rafSpy);
  vi.stubGlobal("cancelAnimationFrame", cancelRafSpy);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  vi.spyOn(performance, "now").mockImplementation(() => currentTime);
  window.localStorage.clear();
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  window.localStorage.clear();
  document.body.innerHTML = "";
});

function makeCanvas(width = 800, height = 600): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  Object.defineProperty(canvas, "clientWidth", {
    value: width,
    configurable: true,
    writable: true,
  });
  Object.defineProperty(canvas, "clientHeight", {
    value: height,
    configurable: true,
    writable: true,
  });
  canvas.setPointerCapture = vi.fn();
  document.body.append(canvas);
  return canvas;
}

function latestEngine() {
  const engine = fake.state.instances.at(-1);
  if (!engine) {
    throw new Error("Fake engine was not constructed");
  }
  return engine;
}

async function createClient(canvas = makeCanvas(), options: { reduceMotion?: boolean } = {}) {
  const telemetry: TelemetrySnapshot[] = [];
  const shortcuts: string[] = [];
  const client = await GalaxyClient.create({
    canvas,
    onTelemetry: (snapshot) => telemetry.push(snapshot),
    onShortcut: (code) => shortcuts.push(code),
    ...options,
  });
  return { client, canvas, engine: latestEngine(), telemetry, shortcuts };
}

function runNextFrame(now: number): void {
  const next = rafQueue.entries().next();
  if (next.done) {
    throw new Error("No animation frame scheduled");
  }
  const [id, callback] = next.value;
  rafQueue.delete(id);
  currentTime = now;
  callback(now);
}

function pointerEvent(
  type: string,
  options: {
    pointerId: number;
    clientX?: number;
    clientY?: number;
    button?: number;
    buttons?: number;
    shiftKey?: boolean;
  },
): MouseEvent {
  const event = new MouseEvent(type, {
    bubbles: true,
    cancelable: true,
    clientX: options.clientX ?? 0,
    clientY: options.clientY ?? 0,
    button: options.button ?? 0,
    buttons: options.buttons ?? 0,
    shiftKey: options.shiftKey ?? false,
  });
  Object.defineProperty(event, "pointerId", { value: options.pointerId });
  return event;
}

function keyboardEvent(
  type: string,
  code: string,
  options: Partial<KeyboardEventInit> = {},
): KeyboardEvent {
  return new KeyboardEvent(type, { code, bubbles: true, cancelable: true, ...options });
}

describe("GalaxyClient lifecycle and frame loop", () => {
  it("initializes WASM, sizes the canvas, and runs the throttled render loop", async () => {
    const canvas = makeCanvas(800, 600);
    const { engine, telemetry } = await createClient(canvas);

    expect(fake.state.initCalls).toBe(1);
    expect(engine.canvas).toBe(canvas);
    expect(canvas.width).toBe(800);
    expect(canvas.height).toBe(600);
    expect(engine.resizeCalls).toEqual([[800, 600]]);
    expect(resizeObservers).toHaveLength(1);
    expect(resizeObservers[0]?.observed).toBe(true);
    expect(resizeObservers[0]?.checkedTargets).toEqual([canvas]);
    expect(rafQueue.size).toBe(1);
    expect(rafSpy).toHaveBeenCalledTimes(1);

    runNextFrame(16);
    expect(engine.tickDeltas).toEqual([0.016]);
    expect(telemetry).toHaveLength(0);
    expect(rafQueue.size).toBe(1);

    // A long frame gap is clamped to 0.08s and dispatches throttled telemetry.
    runNextFrame(120);
    expect(engine.tickDeltas).toEqual([0.016, 0.08]);
    expect(telemetry).toHaveLength(1);
    expect(telemetry[0]).toEqual(fake.defaultTelemetry);

    runNextFrame(200);
    expect(engine.tickDeltas).toEqual([0.016, 0.08, 0.08]);
    expect(telemetry).toHaveLength(1);

    runNextFrame(240);
    expect(engine.tickDeltas).toEqual([0.016, 0.08, 0.08, 0.04]);
    expect(telemetry).toHaveLength(2);
  });

  it("clamps wall deltas to [0, MAX_FRAME_DT_SECONDS] with no minimum and resets on tab visibility", async () => {
    expect(MAX_FRAME_DT_SECONDS).toBe(0.08);
    const { engine } = await createClient();

    runNextFrame(0);
    runNextFrame(-16);
    runNextFrame(-16);
    expect(engine.tickDeltas).toEqual([0, 0, 0]);

    // Hidden/visible visibility transitions re-anchor the wall clock so a suspended tab cannot
    // inject a large gap or a synthetic minimum delta.
    currentTime = 500;
    document.dispatchEvent(new Event("visibilitychange"));
    runNextFrame(510);
    expect(engine.tickDeltas.at(-1)).toBeCloseTo(0.01, 12);
  });

  it("delegates strongly-typed operations to the WASM engine", async () => {
    const { client, engine } = await createClient();
    const catalog = [
      {
        index: 0,
        name: "Helios Prime",
        sector: "Orion Spur",
        spectral_class: "G2V Golden Main-Sequence",
        star_color_hex: "#ffe8b8",
        planets: [],
      },
    ];
    const scenes = [
      {
        id: 0,
        order: 0,
        shortcut_code: "Digit1",
        shortcut_label: "1",
        name: "Grand Galactic Odyssey",
        description: "Seamless plunge",
      },
    ];
    const zoomPresets = [
      {
        id: "surface",
        level: 0,
        label: "Surface",
        title: "Dive to planet surface",
        announcement: "Zooming to Surface scale",
      },
    ];
    const snapshot = {
      ...fake.defaultTelemetry,
      scale_regime: "star_system",
      scale_regime_label: "Star System",
    };
    engine.catalog = catalog;
    engine.scenes = scenes;
    engine.zoomPresets = zoomPresets;
    engine.hudMetadata = sampleHudMetadata;
    engine.telemetry = snapshot;

    expect(client.getSystemsCatalog()).toEqual(catalog);
    expect(client.getCinematicScenes()).toEqual(scenes);
    expect(client.getZoomPresets()).toEqual(zoomPresets);
    expect(client.getHudMetadata()).toEqual(sampleHudMetadata);
    expect(client.getTelemetry()).toEqual(snapshot);

    client.startCinematic(3);
    client.exitCinematic();
    client.warpToBody(1, 2, 0.72);
    client.warpToBodyPreset(1, 2, 0);
    client.zoomPreset(0);
    client.setTimeScale(12.5);
    client.setPaused(true);
    client.setShowOrbits(false);
    client.setBloomStrength(0.73);
    client.setReduceMotion(true);
    client.setQualityTier(0);

    expect(engine.startCinematicCalls).toEqual([3]);
    expect(engine.exitCinematicCalls).toBe(1);
    expect(engine.warpCalls).toEqual([[1, 2, 0.72]]);
    expect(engine.warpPresetCalls).toEqual([[1, 2, 0]]);
    expect(engine.zoomPresetCalls).toEqual([0]);
    expect(engine.timeScaleCalls).toEqual([12.5]);
    expect(engine.pausedCalls).toEqual([true]);
    expect(engine.orbitsCalls).toEqual([false]);
    expect(engine.bloomCalls).toEqual([0.73]);
    expect(engine.reduceMotionCalls).toEqual([false, true]);
    expect(engine.qualityTierCalls).toEqual([2, 0]);
  });

  it("applies reduced motion before the first tick and reapplies it after context restore", async () => {
    const canvas = makeCanvas();
    const { client, engine } = await createClient(canvas, { reduceMotion: true });
    expect(engine.reduceMotionCalls).toEqual([true]);
    expect(engine.tickDeltas).toEqual([]);

    client.setReduceMotion(false);
    expect(engine.reduceMotionCalls).toEqual([true, false]);
    client.setReduceMotion(true);
    expect(engine.reduceMotionCalls).toEqual([true, false, true]);

    canvas.dispatchEvent(new Event("webglcontextlost", { cancelable: true }));
    canvas.dispatchEvent(new Event("webglcontextrestored"));
    const restored = latestEngine();
    expect(restored).not.toBe(engine);
    expect(restored.reduceMotionCalls).toEqual([true]);
    // Quality tier is re-applied to the restored engine too (High default).
    expect(restored.qualityTierCalls).toEqual([2]);
    client.dispose();
  });

  it("loads persisted quality, falls back on invalid values, and uses coarse-pointer defaults", async () => {
    const metadata = sampleHudMetadata.quality;

    window.localStorage.setItem(metadata.storage_key, "performance");
    const persisted = await createClient();
    expect(persisted.engine.qualityTierCalls).toEqual([0]);
    persisted.client.dispose();

    window.localStorage.setItem(metadata.storage_key, "not-a-tier");
    vi.stubGlobal(
      "matchMedia",
      vi.fn((query: string) => ({ matches: query === "(pointer: coarse)" })),
    );
    const coarse = await createClient();
    expect(coarse.engine.qualityTierCalls).toEqual([1]);
    coarse.client.dispose();

    window.localStorage.setItem(metadata.storage_key, "not-a-tier");
    vi.stubGlobal(
      "matchMedia",
      vi.fn(() => ({ matches: false })),
    );
    const fallback = await createClient();
    expect(fallback.engine.qualityTierCalls).toEqual([2]);
    fallback.client.dispose();
  });

  it("applies tier DPR caps to canvas backing size and persists tier changes", async () => {
    const originalDpr = Object.getOwnPropertyDescriptor(window, "devicePixelRatio");
    Object.defineProperty(window, "devicePixelRatio", { value: 3, configurable: true });
    try {
      const canvas = makeCanvas(800, 600);
      const { client, engine } = await createClient(canvas);
      // High default caps DPR at 2.
      expect(canvas.width).toBe(1600);
      expect(canvas.height).toBe(1200);

      client.setQualityTier(3);
      expect(canvas.width).toBe(2400);
      expect(canvas.height).toBe(1800);
      expect(window.localStorage.getItem(sampleHudMetadata.quality.storage_key)).toBe("ultra");

      client.setQualityTier(0);
      expect(canvas.width).toBe(800);
      expect(canvas.height).toBe(600);
      expect(window.localStorage.getItem(sampleHudMetadata.quality.storage_key)).toBe(
        "performance",
      );
      expect(engine.qualityTierCalls).toEqual([2, 3, 0]);
      expect(engine.resizeCalls).toEqual([
        [1600, 1200],
        [2400, 1800],
        [800, 600],
      ]);
    } finally {
      if (originalDpr) {
        Object.defineProperty(window, "devicePixelRatio", originalDpr);
      } else {
        Reflect.deleteProperty(window, "devicePixelRatio");
      }
    }
  });

  it("fails fast with BridgeContractError on malformed engine payloads", async () => {
    const { client, engine } = await createClient();

    engine.telemetry = { ...fake.defaultTelemetry, mode: "teleport" };
    expect(() => client.getTelemetry()).toThrowError(/telemetry\.mode/);

    engine.telemetry = { ...fake.defaultTelemetry, planet_archetype: "Banded Gas Giant" };
    expect(() => client.getTelemetry()).toThrowError(/telemetry\.planet_archetype/);

    engine.catalog = [
      {
        index: 0,
        name: "Helios Prime",
        sector: "Orion Spur",
        spectral_class: "G2V",
        star_color_hex: "#fff",
        planets: [
          {
            index: 0,
            name: "Aurelia Prime",
            subtitle: "Oceans",
            archetype: "terran",
            archetype_label: "Terran Archipelago",
            radius_km: 6540,
            orbit_au: 1.08,
            has_rings: false,
            is_moon: false,
            accent_hex: "#4dbcff",
            actions: [
              {
                id: "surface",
                label: "Surface",
                preset_level: 7,
                target_alt_radii: 0.012,
                announcement: "Descending",
                is_primary: true,
              },
            ],
          },
        ],
      },
    ];
    expect(() => client.getSystemsCatalog()).toThrowError(/preset_level/);

    engine.scenes = [{ id: 0, order: 0, name: "Missing shortcut" }];
    expect(() => client.getCinematicScenes()).toThrowError(/shortcut_code/);

    engine.zoomPresets = [{ id: "surface", level: 5, label: "Surface" }];
    expect(() => client.getZoomPresets()).toThrowError(/level/);

    engine.hudMetadata = {
      ...sampleHudMetadata,
      time_scale: { ...sampleHudMetadata.time_scale, max: -1 },
    };
    expect(() => client.getHudMetadata()).toThrowError(/hud_metadata\.time_scale\.max/);
  });

  it("updates canvas size and engine resolution from ResizeObserver callbacks", async () => {
    const canvas = makeCanvas(640, 360);
    await createClient(canvas);
    const observer = resizeObservers[0];
    if (!observer) throw new Error("ResizeObserver was not created");

    Object.defineProperty(canvas, "clientWidth", { value: 320, configurable: true });
    Object.defineProperty(canvas, "clientHeight", { value: 180, configurable: true });
    observer.trigger();
    expect(canvas.width).toBe(320);
    expect(canvas.height).toBe(180);

    Object.defineProperty(canvas, "clientWidth", { value: 0, configurable: true });
    Object.defineProperty(canvas, "clientHeight", { value: 0, configurable: true });
    observer.trigger();
    expect(canvas.width).toBe(2);
    expect(canvas.height).toBe(2);

    const engine = latestEngine();
    expect(engine.resizeCalls).toEqual([
      [640, 360],
      [320, 180],
      [2, 2],
    ]);
  });

  it("disposes animation, observers, window listeners, and WASM resources once", async () => {
    const { client, engine, shortcuts, telemetry } = await createClient();
    const observer = resizeObservers[0];
    if (!observer) throw new Error("ResizeObserver was not created");
    const pendingCallback = rafQueue.values().next().value;
    if (!pendingCallback) throw new Error("Expected a pending animation frame");
    expect(rafQueue.size).toBe(1);

    client.dispose();
    expect(cancelRafSpy).toHaveBeenCalledTimes(1);
    expect(observer.disconnected).toBe(true);
    expect(engine.freeCalls).toBe(1);

    // Window keyboard listeners are removed on dispose.
    window.dispatchEvent(keyboardEvent("keydown", "KeyW"));
    window.dispatchEvent(keyboardEvent("keydown", "KeyH"));
    window.dispatchEvent(keyboardEvent("keyup", "KeyW"));
    expect(engine.keyCalls).toEqual([]);
    expect(shortcuts).toEqual([]);

    // Even if an already-queued RAF callback fires after dispose, it must not tick again.
    pendingCallback(999);
    expect(engine.tickDeltas).toEqual([]);
    expect(telemetry).toEqual([]);
    expect(rafQueue.size).toBe(0);

    client.dispose();
    expect(engine.freeCalls).toBe(1);
    expect(cancelRafSpy).toHaveBeenCalledTimes(1);
  });
});

describe("GalaxyClient input mapping", () => {
  it("maps movement keys and shift modifiers to engine key bits", async () => {
    const { engine } = await createClient();
    const keyMap: Array<[string, number]> = [
      ["KeyW", 1],
      ["ArrowUp", 1],
      ["KeyS", 2],
      ["ArrowDown", 2],
      ["KeyA", 4],
      ["ArrowLeft", 4],
      ["KeyD", 8],
      ["ArrowRight", 8],
      ["KeyQ", 16],
      ["KeyE", 32],
      ["ShiftLeft", 64],
      ["ShiftRight", 64],
    ];

    for (const [code, bit] of keyMap) {
      window.dispatchEvent(keyboardEvent("keydown", code));
      expect(engine.keyCalls.at(-1)).toEqual([bit, true]);
      window.dispatchEvent(keyboardEvent("keyup", code));
      expect(engine.keyCalls.at(-1)).toEqual([bit, false]);
    }
    const count = engine.keyCalls.length;
    window.dispatchEvent(keyboardEvent("keydown", "KeyH"));
    window.dispatchEvent(keyboardEvent("keyup", "KeyH"));
    expect(engine.keyCalls).toHaveLength(count);
  });

  it("routes shortcuts only when no modifiers are held and target is not an editable control", async () => {
    const { engine, shortcuts } = await createClient();

    for (const code of ["KeyH", "KeyC", "KeyN", "Space", "KeyO", "Digit1", "Digit7"]) {
      window.dispatchEvent(keyboardEvent("keydown", code));
    }
    expect(shortcuts).toEqual(["KeyH", "KeyC", "KeyN", "Space", "KeyO", "Digit1", "Digit7"]);

    for (const modifier of ["metaKey", "ctrlKey", "altKey"] as const) {
      window.dispatchEvent(keyboardEvent("keydown", "KeyH", { [modifier]: true }));
    }
    expect(shortcuts).toHaveLength(7);

    const inputs = [
      document.createElement("input"),
      document.createElement("textarea"),
      document.createElement("select"),
    ];
    for (const input of inputs) {
      document.body.append(input);
      input.dispatchEvent(keyboardEvent("keydown", "KeyH"));
      input.dispatchEvent(keyboardEvent("keydown", "KeyW"));
    }
    expect(shortcuts).toHaveLength(7);
    expect(engine.keyCalls).toEqual([]);

    // Movement keys with modifiers still reach the engine because bit mapping runs first.
    window.dispatchEvent(keyboardEvent("keydown", "KeyW", { ctrlKey: true }));
    expect(engine.keyCalls).toEqual([[1, true]]);

    // Focused buttons keep native activation/navigation/movement keys, while non-conflicting
    // command letters (for example H to restore the HUD) remain available.
    const focusedButton = document.createElement("button");
    focusedButton.textContent = "Focused control";
    document.body.append(focusedButton);
    focusedButton.focus();
    focusedButton.dispatchEvent(keyboardEvent("keydown", "Space"));
    focusedButton.dispatchEvent(keyboardEvent("keydown", "ArrowRight"));
    focusedButton.dispatchEvent(keyboardEvent("keydown", "KeyW"));
    expect(shortcuts).toHaveLength(7);
    expect(engine.keyCalls).toEqual([[1, true]]);
    focusedButton.dispatchEvent(keyboardEvent("keydown", "KeyH"));
    expect(shortcuts).toHaveLength(8);
    expect(shortcuts.at(-1)).toBe("KeyH");
    focusedButton.blur();

    // Open modal dialogs block game shortcuts entirely.
    const dialog = document.createElement("dialog");
    dialog.setAttribute("open", "");
    document.body.append(dialog);
    dialog.dispatchEvent(keyboardEvent("keydown", "KeyH"));
    expect(shortcuts).toHaveLength(8);
    dialog.remove();
  });

  it("ignores repeated keydown events for movement keys and shortcuts", async () => {
    const { engine, shortcuts } = await createClient();
    window.dispatchEvent(keyboardEvent("keydown", "KeyW"));
    window.dispatchEvent(keyboardEvent("keydown", "KeyW", { repeat: true }));
    expect(engine.keyCalls).toEqual([[1, true]]);

    window.dispatchEvent(keyboardEvent("keydown", "Space", { repeat: true }));
    window.dispatchEvent(keyboardEvent("keydown", "KeyH", { repeat: true }));
    expect(shortcuts).toEqual([]);
  });

  it("maps pointer drag, right-button drag, pinch zoom, and wheel deltas", async () => {
    const { canvas, engine } = await createClient();

    canvas.dispatchEvent(pointerEvent("pointerdown", { pointerId: 1, clientX: 10, clientY: 20 }));
    expect(canvas.setPointerCapture).toHaveBeenCalledWith(1);
    canvas.dispatchEvent(pointerEvent("pointermove", { pointerId: 1, clientX: 30, clientY: 50 }));
    expect(engine.pointerDragCalls).toEqual([[20, 30, false]]);

    canvas.dispatchEvent(
      pointerEvent("pointermove", { pointerId: 1, clientX: 40, clientY: 50, shiftKey: true }),
    );
    expect(engine.pointerDragCalls.at(-1)).toEqual([10, 0, true]);

    canvas.dispatchEvent(
      pointerEvent("pointermove", { pointerId: 1, clientX: 45, clientY: 55, buttons: 2 }),
    );
    expect(engine.pointerDragCalls.at(-1)).toEqual([5, 5, true]);
    canvas.dispatchEvent(pointerEvent("pointerup", { pointerId: 1 }));

    canvas.dispatchEvent(
      pointerEvent("pointerdown", { pointerId: 2, clientX: 100, clientY: 100, button: 2 }),
    );
    canvas.dispatchEvent(pointerEvent("pointermove", { pointerId: 2, clientX: 110, clientY: 120 }));
    expect(engine.pointerDragCalls.at(-1)).toEqual([10, 20, true]);
    canvas.dispatchEvent(pointerEvent("pointerup", { pointerId: 2 }));
    canvas.dispatchEvent(pointerEvent("pointermove", { pointerId: 2, clientX: 200, clientY: 200 }));
    expect(engine.pointerDragCalls).toHaveLength(4);

    // Two active pointers switch to pinch zoom.
    canvas.dispatchEvent(pointerEvent("pointerdown", { pointerId: 3, clientX: 0, clientY: 0 }));
    canvas.dispatchEvent(pointerEvent("pointerdown", { pointerId: 4, clientX: 100, clientY: 0 }));
    canvas.dispatchEvent(pointerEvent("pointermove", { pointerId: 4, clientX: 200, clientY: 0 }));
    expect(engine.wheelZoomCalls).toEqual([-420]);
    canvas.dispatchEvent(pointerEvent("pointermove", { pointerId: 4, clientX: 100, clientY: 0 }));
    expect(engine.wheelZoomCalls).toEqual([-420, 420]);
    canvas.dispatchEvent(pointerEvent("pointerup", { pointerId: 4 }));
    canvas.dispatchEvent(pointerEvent("pointermove", { pointerId: 3, clientX: 12, clientY: 8 }));
    expect(engine.pointerDragCalls.at(-1)).toEqual([12, 8, false]);

    const wheel = new WheelEvent("wheel", {
      deltaY: 100,
      deltaMode: 0,
      bubbles: true,
      cancelable: true,
    });
    canvas.dispatchEvent(wheel);
    expect(engine.wheelZoomCalls.at(-1)).toBe(100);
    expect(wheel.defaultPrevented).toBe(true);

    canvas.dispatchEvent(
      new WheelEvent("wheel", { deltaY: 100, deltaMode: 1, bubbles: true, cancelable: true }),
    );
    expect(engine.wheelZoomCalls.at(-1)).toBe(3200);

    canvas.dispatchEvent(
      new WheelEvent("wheel", { deltaY: 100, deltaMode: 2, bubbles: true, cancelable: true }),
    );
    expect(engine.wheelZoomCalls.at(-1)).toBe(40000);

    const contextmenu = new Event("contextmenu", { bubbles: true, cancelable: true });
    canvas.dispatchEvent(contextmenu);
    expect(contextmenu.defaultPrevented).toBe(true);
  });
});
