import type { HudCommandId, SceneSummary, TelemetrySnapshot } from "../engine/types.ts";
import type { HudClient } from "./hudContract.ts";
import { renderAtlasView, type AtlasView } from "./views/atlasView.ts";
import { bindControlsView, type ControlsView } from "./views/controlsView.ts";
import { installToolbarFocusgroupFallback } from "./polyfills.ts";
import { renderSceneView, type SceneView } from "./views/sceneView.ts";
import { renderStatus, renderTelemetry, type TelemetryElements } from "./views/telemetryView.ts";

function byId<T extends HTMLElement>(id: string): T {
  const el = document.getElementById(id);
  if (!el) {
    throw new Error(`Missing required HUD element #${id}`);
  }
  return el as T;
}

export class FlightDeckHud {
  private readonly client: HudClient;
  private readonly scenes: readonly SceneSummary[];
  private readonly sceneById: ReadonlyMap<number, SceneSummary>;
  private readonly sceneShortcuts: ReadonlyMap<string, number>;
  private readonly shortcutCommands: ReadonlyMap<string, HudCommandId>;
  private readonly abortController = new AbortController();
  private disposed = false;

  private readonly statusEl = byId<HTMLParagraphElement>("a11y-status");
  private readonly atlasPopover = byId<HTMLElement>("atlas-popover");
  private readonly cinemaPopover = byId<HTMLElement>("cinema-popover");
  private readonly telemetryElements: TelemetryElements = {
    regimeBadge: byId<HTMLSpanElement>("regime-badge"),
    targetTitle: byId<HTMLHeadingElement>("target-title"),
    targetSubtitle: byId<HTMLParagraphElement>("target-subtitle"),
    metricAltitude: byId<HTMLElement>("metric-altitude"),
    metricSpeed: byId<HTMLElement>("metric-speed"),
    metricLod: byId<HTMLElement>("metric-lod"),
    scaleFill: byId<HTMLDivElement>("scale-fill"),
    scaleThumb: byId<HTMLDivElement>("scale-thumb"),
    caption: byId<HTMLParagraphElement>("cinematic-caption"),
  };
  private readonly atlasView: AtlasView;
  private readonly sceneView: SceneView;
  private readonly controlsView: ControlsView;

  // Purely ephemeral UI state: the engine owns all control values and shortcuts.
  private hudVisible = true;

  public constructor(client: HudClient) {
    this.client = client;
    this.scenes = Array.from(client.getCinematicScenes()).toSorted((a, b) => a.order - b.order);
    this.sceneById = new Map(this.scenes.map((scene) => [scene.id, scene]));
    this.sceneShortcuts = new Map(this.scenes.map((scene) => [scene.shortcut_code, scene.id]));
    const metadata = client.getHudMetadata();
    this.shortcutCommands = new Map(
      metadata.shortcuts.map((binding) => [binding.code, binding.command]),
    );
    const initialTelemetry = client.getTelemetry();
    const initialActiveSceneId =
      initialTelemetry.mode === "cinematic" ? initialTelemetry.cinematic_id : -1;

    try {
      const toolbar = byId<HTMLDivElement>("flight-toolbar");
      installToolbarFocusgroupFallback(toolbar, this.abortController.signal);

      const systems = client.getSystemsCatalog();
      const zoomPresets = client.getZoomPresets();
      this.atlasView = renderAtlasView(
        byId<HTMLDivElement>("atlas-list"),
        systems,
        {
          warpToPreset: (systemIndex, planetIndex, level) =>
            client.warpToBodyPreset(systemIndex, planetIndex, level),
          closePopover: () => this.hidePopoverSafe(this.atlasPopover),
          announce: (message) => this.announce(message),
        },
        this.abortController.signal,
      );
      this.sceneView = renderSceneView(
        byId<HTMLDivElement>("scene-list"),
        this.scenes,
        {
          launchScene: (sceneId) => this.launchScene(sceneId),
          closePopover: () => this.hidePopoverSafe(this.cinemaPopover),
        },
        this.abortController.signal,
        initialActiveSceneId,
      );
      this.controlsView = bindControlsView(
        {
          hudRoot: byId<HTMLDivElement>("hud-root"),
          scalePresetContainer: byId<HTMLElement>("scale-zoom-presets"),
          toolbarPresetContainer: byId<HTMLElement>("toolbar-zoom-presets"),
          btnCinematic: byId<HTMLButtonElement>("btn-cinematic"),
          btnNextScene: byId<HTMLButtonElement>("btn-next-scene"),
          btnPause: byId<HTMLButtonElement>("btn-pause"),
          btnOrbits: byId<HTMLButtonElement>("btn-orbits"),
          btnHideHud: byId<HTMLButtonElement>("btn-hide-hud"),
          hudRestoreBtn: byId<HTMLButtonElement>("hud-restore-btn"),
          sliderTimeScale: byId<HTMLInputElement>("slider-timescale"),
          outTimeScale: byId<HTMLOutputElement>("out-timescale"),
          sliderBloom: byId<HTMLInputElement>("slider-bloom"),
          outBloom: byId<HTMLOutputElement>("out-bloom"),
          keybindGrid: byId<HTMLElement>("keybind-grid"),
        },
        zoomPresets,
        metadata,
        client,
        {
          toggleCinematic: () => this.toggleCinematic(),
          nextScene: () => this.nextScene(),
          togglePause: () => this.togglePause(),
          toggleOrbits: () => this.toggleOrbits(),
          toggleHud: () => this.toggleHud(),
          announce: (message) => this.announce(message),
        },
        this.abortController.signal,
      );
    } catch (err: unknown) {
      this.abortController.abort();
      throw err;
    }

    this.updateTelemetry(initialTelemetry);
  }

  public dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.abortController.abort();
  }

  public updateTelemetry(telemetry: TelemetrySnapshot): void {
    if (this.disposed) return;
    renderTelemetry(this.telemetryElements, telemetry);
    this.controlsView.render(telemetry, this.hudVisible);

    const activeSceneId = telemetry.mode === "cinematic" ? telemetry.cinematic_id : -1;
    this.atlasView.setActive(telemetry.system_index, telemetry.planet_index);
    this.sceneView.setActive(activeSceneId);
  }

  public handleShortcut(code: string): void {
    if (this.disposed) return;
    const command = this.shortcutCommands.get(code);
    if (command !== undefined) {
      this.executeCommand(command);
      return;
    }
    const sceneId = this.sceneShortcuts.get(code);
    if (sceneId !== undefined) {
      this.launchScene(sceneId);
    }
  }

  private executeCommand(command: HudCommandId): void {
    switch (command) {
      case "toggle_hud":
        this.toggleHud();
        break;
      case "toggle_cinematic":
        this.toggleCinematic();
        break;
      case "next_scene":
        this.nextScene();
        break;
      case "toggle_pause":
        this.togglePause();
        break;
      case "toggle_orbits":
        this.toggleOrbits();
        break;
    }
  }

  private launchScene(sceneId: number): void {
    this.client.startCinematic(sceneId);
    const label = this.sceneById.get(sceneId)?.name ?? "Cinematic flyover";
    this.announce(`Started cinematic: ${label}`);
  }

  private toggleCinematic(): void {
    const current = this.client.getTelemetry();
    if (current.mode === "cinematic") {
      this.client.exitCinematic();
      this.announce("Manual flight control active");
    } else {
      this.launchScene(current.selected_scene_id);
    }
  }

  private nextScene(): void {
    if (this.scenes.length === 0) return;
    const current = this.client.getTelemetry();
    const currentSceneId =
      current.mode === "cinematic" ? current.cinematic_id : current.selected_scene_id;
    const currentIndex = this.scenes.findIndex((scene) => scene.id === currentSceneId);
    const nextIndex = currentIndex >= 0 ? (currentIndex + 1) % this.scenes.length : 0;
    const nextScene = this.scenes[nextIndex];
    if (nextScene) {
      this.launchScene(nextScene.id);
    }
  }

  private togglePause(): void {
    const nextPaused = !this.client.getTelemetry().paused;
    this.client.setPaused(nextPaused);
    this.announce(nextPaused ? "World simulation paused" : "World simulation resumed");
  }

  private toggleOrbits(): void {
    const nextShow = !this.client.getTelemetry().show_orbits;
    this.client.setShowOrbits(nextShow);
    this.announce(nextShow ? "Orbital arcs shown" : "Orbital arcs hidden");
  }

  private toggleHud(): void {
    this.hudVisible = !this.hudVisible;
    this.controlsView.render(this.client.getTelemetry(), this.hudVisible);
  }

  private hidePopoverSafe(el: HTMLElement): void {
    if (typeof el.hidePopover === "function") {
      try {
        el.hidePopover();
      } catch {
        // Ignore if already closed
      }
    }
  }

  public announce(message: string): void {
    if (this.disposed) return;
    renderStatus(this.statusEl, message);
  }
}
