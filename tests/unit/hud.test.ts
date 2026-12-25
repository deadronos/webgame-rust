import { afterEach, describe, expect, it, vi } from "vitest";

import { FlightDeckHud } from "../../src/ui/hud.ts";
import type { HudMetadata } from "../../src/engine/types.ts";
import {
  byId,
  createFakeHudClient,
  loadIndexHtmlBody,
  makeTelemetry,
  sampleHudMetadata,
  sampleSystems,
} from "./domFixture.ts";

function setup() {
  loadIndexHtmlBody();
  const { client, calls, setTelemetry } = createFakeHudClient();
  const hud = new FlightDeckHud(client);
  const sync = () => hud.updateTelemetry(client.getTelemetry());
  return { hud, calls, client, setTelemetry, sync };
}

function planetRow(systemIndex: number, planetIndex: number): HTMLDivElement {
  const row = document.querySelector<HTMLDivElement>(
    `.planet-row[data-sys="${systemIndex}"][data-planet="${planetIndex}"]`,
  );
  if (!row) {
    throw new Error(`Missing planet row ${systemIndex}:${planetIndex}`);
  }
  return row;
}

afterEach(() => {
  document.body.innerHTML = "";
});

describe("FlightDeckHud rendering", () => {
  it("renders the star atlas from the client catalog", () => {
    setup();

    expect(document.querySelectorAll(".system-block")).toHaveLength(2);
    const names = Array.from(document.querySelectorAll(".system-name")).map((el) => el.textContent);
    expect(names).toEqual(["Helios Prime", "Cygnus Vela"]);
    expect(document.querySelectorAll(".planet-row")).toHaveLength(5);

    const moonRow = planetRow(0, 2);
    expect(moonRow.querySelector(".planet-name-line")?.textContent).toBe("↳ Titanis");
    expect(moonRow.querySelector(".planet-tag")?.textContent).toBe("Cratered Moon");

    const giantRow = planetRow(0, 3);
    expect(giantRow.querySelector(".planet-tag")?.textContent).toBe("Banded Gas Giant · Ringed");
    const giantButtons = Array.from(giantRow.querySelectorAll("button")).map((b) => b.textContent);
    expect(giantButtons).toEqual(["Orbit", "Skim"]);

    const terranButtons = Array.from(planetRow(0, 1).querySelectorAll("button")).map(
      (b) => b.textContent,
    );
    expect(terranButtons).toEqual(["Orbit", "Surface"]);
  });

  it("renders cinematic scene cards with initial selection from telemetry", () => {
    setup();

    const cards = Array.from(document.querySelectorAll<HTMLButtonElement>(".scene-card"));
    expect(cards).toHaveLength(3);
    expect(cards.map((c) => c.dataset["sceneId"])).toEqual(["0", "1", "2"]);
    expect(cards.map((c) => c.querySelector(".scene-key")?.textContent)).toEqual(["1", "2", "3"]);
    expect(cards[0]?.getAttribute("aria-pressed")).toBe("true");
    expect(cards[1]?.getAttribute("aria-pressed")).toBe("false");
    expect(cards[1]?.querySelector(".scene-card-desc")?.textContent).toContain("golden-hour");
  });

  it("initializes controls from metadata and initial authoritative state", () => {
    setup();

    const timeSlider = byId<HTMLInputElement>("slider-timescale");
    expect(timeSlider.min).toBe("0");
    expect(timeSlider.max).toBe("200");
    expect(timeSlider.step).toBe("0.5");
    expect(timeSlider.value).toBe("1");
    expect(byId("out-timescale").textContent).toBe("1.0×");

    const bloomSlider = byId<HTMLInputElement>("slider-bloom");
    expect(bloomSlider.min).toBe("0");
    expect(bloomSlider.max).toBe("1.5");
    expect(bloomSlider.step).toBe("0.02");
    expect(bloomSlider.value).toBe("0.42");
    expect(byId("out-bloom").textContent).toBe("0.42");

    expect(byId("btn-cinematic").getAttribute("aria-pressed")).toBe("true");
    expect(byId("btn-pause").getAttribute("aria-pressed")).toBe("false");
    expect(byId("btn-pause").textContent).toBe("Pause");
    expect(byId("btn-orbits").getAttribute("aria-pressed")).toBe("true");
  });

  it("updates telemetry fields, scale gauge, and active highlights", () => {
    const { hud } = setup();

    hud.updateTelemetry(
      makeTelemetry({
        system_index: 0,
        planet_index: 3,
        planet_name: "Hyperion",
        planet_archetype: "gas_giant",
        planet_archetype_label: "Banded Gas Giant",
        scale_regime: "planetary_orbit",
        scale_regime_label: "Planetary Orbit",
        altitude_display: "12,300 km",
        speed_display: "740.0 km/s",
        active_patches: 42,
        max_lod_depth: 9,
        zoom_progress: 0.4567,
        mode: "cinematic",
        cinematic_id: 1,
        selected_scene_id: 1,
        cinematic_caption: "Aurelia Prime · Skimming sunlit Alpine ridges",
      }),
    );

    expect(byId("regime-badge").textContent).toBe("Planetary Orbit");
    expect(byId("target-title").textContent).toBe("Hyperion");
    expect(byId("target-subtitle").textContent).toBe(
      "Helios Prime · Orion Spur · Banded Gas Giant",
    );
    expect(byId("metric-altitude").textContent).toBe("12,300 km");
    expect(byId("metric-speed").textContent).toBe("740.0 km/s");
    expect(byId("metric-lod").textContent).toBe("42 patches · L9");
    expect(byId<HTMLDivElement>("scale-fill").style.width).toBe("45.7%");
    expect(byId<HTMLDivElement>("scale-thumb").style.left).toBe("45.7%");
    expect(byId("cinematic-caption").textContent).toBe(
      "Aurelia Prime · Skimming sunlit Alpine ridges",
    );

    expect(byId("btn-cinematic").getAttribute("aria-pressed")).toBe("true");
    expect(planetRow(0, 3).classList.contains("is-active")).toBe(true);
    expect(planetRow(0, 1).classList.contains("is-active")).toBe(false);
    expect(planetRow(1, 0).classList.contains("is-active")).toBe(false);

    const cards = Array.from(document.querySelectorAll<HTMLButtonElement>(".scene-card"));
    expect(cards.map((c) => c.getAttribute("aria-pressed"))).toEqual(["false", "true", "false"]);

    hud.updateTelemetry(
      makeTelemetry({
        system_index: 1,
        planet_index: 0,
        planet_name: "Vespera II",
        planet_archetype: "bioluminescent",
        planet_archetype_label: "Bioluminescent Ocean",
        active_patches: 0,
        zoom_progress: 1,
        mode: "manual",
        cinematic_id: -1,
        cinematic_caption: "Free Flight · Vespera II (Bioluminescent Ocean)",
      }),
    );

    expect(byId("metric-lod").textContent).toBe("Orbital / Deep");
    expect(byId("scale-fill").style.width).toBe("100.0%");
    expect(byId("btn-cinematic").getAttribute("aria-pressed")).toBe("false");
    expect(planetRow(1, 0).classList.contains("is-active")).toBe(true);
    expect(planetRow(0, 3).classList.contains("is-active")).toBe(false);
    expect(cards.every((c) => c.getAttribute("aria-pressed") === "false")).toBe(true);
  });

  it("renders every control from one telemetry snapshot including clamps and external changes", () => {
    const { hud } = setup();

    hud.updateTelemetry(
      makeTelemetry({
        mode: "manual",
        cinematic_id: -1,
        selected_scene_id: 2,
        paused: true,
        show_orbits: false,
        time_scale: 200,
        bloom_strength: 1.5,
      }),
    );

    expect(byId("btn-cinematic").getAttribute("aria-pressed")).toBe("false");
    expect(byId("btn-pause").getAttribute("aria-pressed")).toBe("true");
    expect(byId("btn-pause").textContent).toBe("Resume");
    expect(byId("btn-orbits").getAttribute("aria-pressed")).toBe("false");

    const timeSlider = byId<HTMLInputElement>("slider-timescale");
    expect(timeSlider.value).toBe("200");
    expect(byId("out-timescale").textContent).toBe("200.0×");
    const bloomSlider = byId<HTMLInputElement>("slider-bloom");
    expect(bloomSlider.value).toBe("1.5");
    expect(byId("out-bloom").textContent).toBe("1.50");

    hud.updateTelemetry(
      makeTelemetry({
        mode: "cinematic",
        cinematic_id: 2,
        selected_scene_id: 2,
        paused: false,
        show_orbits: true,
        time_scale: 0.5,
        bloom_strength: 0,
      }),
    );

    expect(byId("btn-cinematic").getAttribute("aria-pressed")).toBe("true");
    expect(byId("btn-pause").getAttribute("aria-pressed")).toBe("false");
    expect(byId("btn-pause").textContent).toBe("Pause");
    expect(byId("btn-orbits").getAttribute("aria-pressed")).toBe("true");
    expect(timeSlider.value).toBe("0.5");
    expect(byId("out-timescale").textContent).toBe("0.5×");
    expect(bloomSlider.value).toBe("0");
    expect(byId("out-bloom").textContent).toBe("0.00");
    const cards = Array.from(document.querySelectorAll<HTMLButtonElement>(".scene-card"));
    expect(cards.map((c) => c.getAttribute("aria-pressed"))).toEqual(["false", "false", "true"]);
  });
});

describe("FlightDeckHud shortcuts", () => {
  it("toggles HUD visibility, pause, and orbit overlays via metadata shortcuts", () => {
    const { hud, calls, sync } = setup();

    expect(byId<HTMLDivElement>("hud-root").hidden).toBe(false);
    expect(byId<HTMLButtonElement>("hud-restore-btn").hidden).toBe(true);
    hud.handleShortcut("KeyH");
    expect(byId<HTMLDivElement>("hud-root").hidden).toBe(true);
    expect(byId<HTMLButtonElement>("hud-restore-btn").hidden).toBe(false);
    hud.handleShortcut("KeyH");
    expect(byId<HTMLDivElement>("hud-root").hidden).toBe(false);
    expect(byId<HTMLButtonElement>("hud-restore-btn").hidden).toBe(true);

    hud.handleShortcut("Space");
    expect(calls.setPaused).toEqual([true]);
    sync();
    expect(byId("btn-pause").getAttribute("aria-pressed")).toBe("true");
    expect(byId("btn-pause").textContent).toBe("Resume");
    expect(byId("a11y-status").textContent).toBe("World simulation paused");
    hud.handleShortcut("Space");
    expect(calls.setPaused).toEqual([true, false]);
    sync();
    expect(byId("btn-pause").getAttribute("aria-pressed")).toBe("false");
    expect(byId("btn-pause").textContent).toBe("Pause");
    expect(byId("a11y-status").textContent).toBe("World simulation resumed");

    hud.handleShortcut("KeyO");
    expect(calls.setShowOrbits).toEqual([false]);
    sync();
    expect(byId("btn-orbits").getAttribute("aria-pressed")).toBe("false");
    expect(byId("a11y-status").textContent).toBe("Orbital arcs hidden");
    hud.handleShortcut("KeyO");
    expect(calls.setShowOrbits).toEqual([false, true]);
    sync();
    expect(byId("btn-orbits").getAttribute("aria-pressed")).toBe("true");
    expect(byId("a11y-status").textContent).toBe("Orbital arcs shown");
  });

  it("toggles cinematic control and cycles or launches scenes", () => {
    const { hud, calls, sync } = setup();

    hud.handleShortcut("KeyC");
    expect(calls.exitCinematic).toHaveLength(1);
    sync();
    expect(byId("btn-cinematic").getAttribute("aria-pressed")).toBe("false");
    expect(byId("a11y-status").textContent).toBe("Manual flight control active");

    hud.handleShortcut("KeyC");
    expect(calls.startCinematic).toEqual([0]);
    sync();
    expect(byId("btn-cinematic").getAttribute("aria-pressed")).toBe("true");
    expect(byId("a11y-status").textContent).toBe("Started cinematic: Grand Galactic Odyssey");

    hud.handleShortcut("KeyN");
    hud.handleShortcut("KeyN");
    hud.handleShortcut("KeyN");
    expect(calls.startCinematic).toEqual([0, 1, 2, 0]);

    hud.handleShortcut("Digit2");
    expect(calls.startCinematic.at(-1)).toBe(1);
    expect(byId("a11y-status").textContent).toBe("Started cinematic: Aurelia Sunset Flyover");
    hud.handleShortcut("Digit3");
    expect(calls.startCinematic.at(-1)).toBe(2);

    const before = calls.startCinematic.length;
    hud.handleShortcut("Digit4");
    hud.handleShortcut("Digit9");
    hud.handleShortcut("KeyZ");
    expect(calls.startCinematic).toHaveLength(before);
  });

  it("keeps the current scene id for resuming after telemetry updates", () => {
    const { hud, calls, setTelemetry, sync } = setup();
    setTelemetry(makeTelemetry({ mode: "cinematic", cinematic_id: 2, selected_scene_id: 2 }));
    sync();
    hud.handleShortcut("KeyC");
    expect(calls.exitCinematic).toHaveLength(1);
    sync();
    hud.handleShortcut("KeyC");
    expect(calls.startCinematic).toEqual([2]);
  });
});

describe("FlightDeckHud controls", () => {
  it("wires toolbar buttons to client commands and renders only from snapshots", () => {
    const { hud, calls, sync } = setup();

    byId("btn-pause").click();
    expect(calls.setPaused).toEqual([true]);
    // No optimistic local flag: the HUD waits for the authoritative snapshot.
    expect(byId("btn-pause").getAttribute("aria-pressed")).toBe("false");
    expect(byId("btn-pause").textContent).toBe("Pause");
    sync();
    expect(byId("btn-pause").textContent).toBe("Resume");
    byId("btn-pause").click();
    expect(calls.setPaused).toEqual([true, false]);
    sync();
    expect(byId("btn-pause").getAttribute("aria-pressed")).toBe("false");

    byId("btn-orbits").click();
    expect(calls.setShowOrbits).toEqual([false]);
    sync();
    expect(byId("btn-orbits").getAttribute("aria-pressed")).toBe("false");
    byId("btn-orbits").click();
    expect(calls.setShowOrbits).toEqual([false, true]);
    sync();
    expect(byId("btn-orbits").getAttribute("aria-pressed")).toBe("true");

    byId("btn-next-scene").click();
    expect(calls.startCinematic).toEqual([1]);
    expect(byId("a11y-status").textContent).toBe("Started cinematic: Aurelia Sunset Flyover");

    byId("btn-cinematic").click();
    expect(calls.exitCinematic).toHaveLength(1);
    sync();
    byId("btn-cinematic").click();
    expect(calls.startCinematic).toEqual([1, 1]);
    sync();
    expect(byId("btn-cinematic").getAttribute("aria-pressed")).toBe("true");

    byId("btn-hide-hud").click();
    expect(byId<HTMLDivElement>("hud-root").hidden).toBe(true);
    expect(byId<HTMLButtonElement>("hud-restore-btn").hidden).toBe(false);
    byId("hud-restore-btn").click();
    expect(byId<HTMLDivElement>("hud-root").hidden).toBe(false);
    expect(byId<HTMLButtonElement>("hud-restore-btn").hidden).toBe(true);
    void hud;
  });

  it("wires zoom preset buttons and range sliders without local output mutation", () => {
    const { calls, sync } = setup();

    const timeScaleLabel = document.querySelector('label[for="slider-timescale"]');
    expect(timeScaleLabel?.textContent).toContain("World Time Scale");
    expect(byId<HTMLInputElement>("slider-timescale").title).toContain("world time only");
    expect(byId("btn-pause").title).toContain("world simulation");

    const zoomButtons = Array.from(document.querySelectorAll<HTMLButtonElement>("[data-zoom]"));
    expect(zoomButtons).toHaveLength(8);
    for (const btn of zoomButtons) {
      btn.click();
    }
    expect(calls.zoomPreset).toEqual([0, 1, 2, 3, 0, 1, 2, 3]);
    expect(byId("a11y-status").textContent).toBe("Zooming to Galaxy scale");

    const timeSlider = byId<HTMLInputElement>("slider-timescale");
    timeSlider.value = "12.5";
    timeSlider.dispatchEvent(new Event("input", { bubbles: true }));
    expect(calls.setTimeScale).toEqual([12.5]);
    // Output/state update arrives with telemetry, not from the input handler.
    expect(byId("out-timescale").textContent).toBe("1.0×");
    sync();
    expect(byId("out-timescale").textContent).toBe("12.5×");
    expect(timeSlider.value).toBe("12.5");
    timeSlider.value = "0";
    timeSlider.dispatchEvent(new Event("input", { bubbles: true }));
    expect(calls.setTimeScale).toEqual([12.5, 0]);
    sync();
    expect(byId("out-timescale").textContent).toBe("0.0×");

    const bloomSlider = byId<HTMLInputElement>("slider-bloom");
    bloomSlider.value = "0.8";
    bloomSlider.dispatchEvent(new Event("input", { bubbles: true }));
    expect(calls.setBloomStrength).toEqual([0.8]);
    expect(byId("out-bloom").textContent).toBe("0.42");
    sync();
    expect(byId("out-bloom").textContent).toBe("0.80");
  });

  it("warps from atlas actions and closes popovers safely", () => {
    const { hud, calls } = setup();
    void hud;
    const atlasPopover = byId<HTMLElement>("atlas-popover");
    const atlasHide = vi.fn();
    atlasPopover.hidePopover = atlasHide;

    const hyperionRow = planetRow(0, 3);
    const buttons = hyperionRow.querySelectorAll<HTMLButtonElement>(".atlas-action");
    expect(buttons).toHaveLength(2);

    buttons[0]?.click();
    expect(calls.warpToBodyPreset).toEqual([[0, 3, 1]]);
    expect(calls.warpToBody).toEqual([]);
    expect(byId("a11y-status").textContent).toBe("Warping to Hyperion orbit");
    expect(atlasHide).toHaveBeenCalledTimes(1);

    buttons[1]?.click();
    expect(calls.warpToBodyPreset).toEqual([
      [0, 3, 1],
      [0, 3, 0],
    ]);
    expect(byId("a11y-status").textContent).toBe("Descending toward Hyperion surface");

    const terranSurface = planetRow(0, 1).querySelectorAll<HTMLButtonElement>(".atlas-action")[1];
    terranSurface?.click();
    expect(calls.warpToBodyPreset.at(-1)).toEqual([0, 1, 0]);
    expect(byId("a11y-status").textContent).toBe("Descending toward Aurelia Prime surface");
  });

  it("launches cinematic scenes from scene cards", () => {
    setup();
    const cinemaPopover = byId<HTMLElement>("cinema-popover");
    const hide = vi.fn();
    cinemaPopover.hidePopover = hide;

    const card = document.querySelector<HTMLButtonElement>('.scene-card[data-scene-id="1"]');
    card?.click();
    expect(byId("a11y-status").textContent).toBe("Started cinematic: Aurelia Sunset Flyover");
    expect(hide).toHaveBeenCalledTimes(1);
  });

  it("does not throw when popover hidePopover is unavailable", () => {
    loadIndexHtmlBody();
    const { client } = createFakeHudClient();
    const hud = new FlightDeckHud(client);
    const atlasPopover = byId<HTMLElement>("atlas-popover");
    atlasPopover.hidePopover = undefined as unknown as () => void;
    const orbitButton = planetRow(0, 1).querySelector<HTMLButtonElement>(".atlas-action");
    expect(() => {
      orbitButton?.click();
      hud.handleShortcut("KeyH");
    }).not.toThrow();
  });
});

describe("FlightDeckHud metadata-driven views", () => {
  it("renders atlas action labels and warp targets from engine metadata", () => {
    loadIndexHtmlBody();
    const baseSystem = sampleSystems[0];
    const basePlanet = baseSystem?.planets[3];
    if (!baseSystem || !basePlanet) throw new Error("fixture planet missing");
    const systems = [
      {
        ...baseSystem,
        name: "Metadata System",
        planets: [
          {
            ...basePlanet,
            name: "Custom World",
            archetype: "terran" as const,
            archetype_label: "Banded Gas Giant",
            actions: [
              {
                id: "surface" as const,
                label: "Dive Deep",
                preset_level: 0 as const,
                target_alt_radii: 0.012,
                announcement: "Diving to Custom World",
                is_primary: true,
              },
              {
                id: "orbit" as const,
                label: "Hold Orbit",
                preset_level: 1 as const,
                target_alt_radii: 2.1,
                announcement: "Holding at Custom World",
                is_primary: false,
              },
            ],
          },
        ],
      },
    ];
    const { client, calls } = createFakeHudClient({ systems });
    const hud = new FlightDeckHud(client);
    expect(hud).toBeInstanceOf(FlightDeckHud);

    const row = document.querySelector<HTMLDivElement>(".planet-row");
    const buttons = Array.from(row?.querySelectorAll<HTMLButtonElement>("button") ?? []);
    expect(buttons.map((button) => button.textContent)).toEqual(["Dive Deep", "Hold Orbit"]);
    // Styling follows metadata rather than a "Banded Gas Giant" label branch.
    expect(buttons[0]?.classList.contains("primary")).toBe(true);
    expect(buttons[1]?.classList.contains("primary")).toBe(false);
    expect(row?.querySelector(".planet-tag")?.textContent).toBe("Banded Gas Giant · Ringed");

    buttons[0]?.click();
    expect(calls.warpToBodyPreset).toEqual([[0, 3, 0]]);
    expect(byId("a11y-status").textContent).toBe("Diving to Custom World");

    buttons[1]?.click();
    expect(calls.warpToBodyPreset).toEqual([
      [0, 3, 0],
      [0, 3, 1],
    ]);
    expect(byId("a11y-status").textContent).toBe("Holding at Custom World");
  });

  it("renders scenes, shortcut bindings, order, and zoom presets from metadata", () => {
    loadIndexHtmlBody();
    const scenes = [
      {
        id: 7,
        order: 1,
        shortcut_code: "KeyZ",
        shortcut_label: "Z",
        name: "Later Scene",
        description: "Second in order",
      },
      {
        id: 4,
        order: 0,
        shortcut_code: "KeyX",
        shortcut_label: "X",
        name: "First Scene",
        description: "First in order",
      },
    ];
    const zoomPresets = [
      {
        id: "system" as const,
        level: 2 as const,
        label: "System View",
        title: "Custom system title",
        announcement: "Jumping to system",
      },
      {
        id: "galaxy" as const,
        level: 3 as const,
        label: "Galaxy View",
        title: "Custom galaxy title",
        announcement: "Jumping to galaxy",
      },
    ];
    const metadata: HudMetadata = {
      ...sampleHudMetadata,
      time_scale: { ...sampleHudMetadata.time_scale, max: 80, step: 2, default_value: 4 },
      bloom_strength: { ...sampleHudMetadata.bloom_strength, max: 0.9, step: 0.1 },
      shortcuts: [
        {
          command: "toggle_pause",
          code: "KeyP",
          key_label: "P",
          help_action: "Pause World",
        },
      ],
      help: [
        { keys: "Custom Keys", description: "Custom help from metadata" },
        { keys: "X / Z", description: "Launch Curated Cinematic Flyover" },
      ],
      initial_scene_id: 4,
    };
    const { client, calls } = createFakeHudClient({
      scenes,
      zoomPresets,
      metadata,
      telemetry: makeTelemetry({ cinematic_id: 4, selected_scene_id: 4 }),
    });
    const hud = new FlightDeckHud(client);

    const cards = Array.from(document.querySelectorAll<HTMLButtonElement>(".scene-card"));
    expect(cards.map((card) => card.dataset["sceneId"])).toEqual(["4", "7"]);
    expect(cards.map((card) => card.querySelector(".scene-key")?.textContent)).toEqual(["X", "Z"]);
    // Initial pressed state follows telemetry/metadata, not a hard-coded scene 0.
    expect(cards[0]?.getAttribute("aria-pressed")).toBe("true");
    expect(cards[1]?.getAttribute("aria-pressed")).toBe("false");

    hud.handleShortcut("KeyZ");
    expect(calls.startCinematic).toEqual([7]);
    expect(byId("a11y-status").textContent).toBe("Started cinematic: Later Scene");
    hud.handleShortcut("Digit1");
    expect(calls.startCinematic).toEqual([7]);

    const pauseSlider = byId<HTMLInputElement>("slider-timescale");
    expect(pauseSlider.max).toBe("80");
    expect(pauseSlider.step).toBe("2");
    expect(byId("out-timescale").textContent).toBe("1.0×");
    expect(byId<HTMLInputElement>("slider-bloom").max).toBe("0.9");
    expect(byId<HTMLInputElement>("slider-bloom").step).toBe("0.1");

    const helpRows = Array.from(
      document.querySelectorAll<HTMLDivElement>("#keybind-grid .keybind"),
    );
    expect(helpRows.map((row) => row.querySelector("span")?.textContent)).toEqual([
      "Custom Keys",
      "X / Z",
    ]);
    expect(helpRows[0]?.querySelector("strong")?.textContent).toBe("Custom help from metadata");

    // Shortcut codes are metadata-driven rather than a hard-coded switch.
    hud.handleShortcut("KeyP");
    expect(calls.setPaused).toEqual([true]);

    const zoomButtons = Array.from(document.querySelectorAll<HTMLButtonElement>("[data-zoom]"));
    expect(zoomButtons).toHaveLength(4);
    expect(zoomButtons.map((button) => button.textContent)).toEqual([
      "System View",
      "Galaxy View",
      "System View",
      "Galaxy View",
    ]);
    expect(zoomButtons.map((button) => button.title)).toEqual([
      "Custom system title",
      "Custom galaxy title",
      "Custom system title",
      "Custom galaxy title",
    ]);
    zoomButtons[1]?.click();
    expect(calls.zoomPreset).toEqual([3]);
    expect(byId("a11y-status").textContent).toBe("Jumping to galaxy");
  });
});
