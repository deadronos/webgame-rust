import type { SceneSummary, TelemetrySnapshot } from "../engine/types.ts";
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
    cinematicButton: byId<HTMLButtonElement>("btn-cinematic"),
  };
  private readonly atlasView: AtlasView;
  private readonly sceneView: SceneView;
  private readonly controlsView: ControlsView;

  private orbitsVisible = true;
  private paused = false;
  private lastSceneId = 0;
  private hudVisible = true;
  private lastActiveKey = "";

  public constructor(client: HudClient) {
    this.client = client;
    this.scenes = Array.from(client.getCinematicScenes()).toSorted((a, b) => a.order - b.order);
    this.sceneById = new Map(this.scenes.map((scene) => [scene.id, scene]));
    this.sceneShortcuts = new Map(this.scenes.map((scene) => [scene.shortcut_code, scene.id]));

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
        this.lastSceneId,
      );
      this.controlsView = bindControlsView(
        {
          hudRoot: byId<HTMLDivElement>("hud-root"),
          scalePresetContainer: byId<HTMLElement>("scale-zoom-presets"),
          toolbarPresetContainer: byId<HTMLElement>("toolbar-zoom-presets"),
          btnCinematic: this.telemetryElements.cinematicButton,
          btnNextScene: byId<HTMLButtonElement>("btn-next-scene"),
          btnPause: byId<HTMLButtonElement>("btn-pause"),
          btnOrbits: byId<HTMLButtonElement>("btn-orbits"),
          btnHideHud: byId<HTMLButtonElement>("btn-hide-hud"),
          hudRestoreBtn: byId<HTMLButtonElement>("hud-restore-btn"),
          sliderTimeScale: byId<HTMLInputElement>("slider-timescale"),
          outTimeScale: byId<HTMLOutputElement>("out-timescale"),
          sliderBloom: byId<HTMLInputElement>("slider-bloom"),
          outBloom: byId<HTMLOutputElement>("out-bloom"),
        },
        zoomPresets,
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
  }

  public dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.abortController.abort();
  }

  public updateTelemetry(telemetry: TelemetrySnapshot): void {
    if (this.disposed) return;
    renderTelemetry(this.telemetryElements, telemetry);

    const inCinematic = telemetry.mode === "cinematic";
    if (inCinematic && telemetry.cinematic_id >= 0) {
      this.lastSceneId = telemetry.cinematic_id;
    }

    const activeKey = `${telemetry.system_index}:${telemetry.planet_index}:${telemetry.cinematic_id}`;
    if (activeKey !== this.lastActiveKey) {
      this.lastActiveKey = activeKey;
      this.atlasView.setActive(telemetry.system_index, telemetry.planet_index);
      this.sceneView.setActive(inCinematic ? telemetry.cinematic_id : -1);
    }
  }

  public handleShortcut(code: string): void {
    if (this.disposed) return;
    switch (code) {
      case "KeyH":
        this.toggleHud();
        break;
      case "KeyC":
        this.toggleCinematic();
        break;
      case "KeyN":
        this.nextScene();
        break;
      case "Space":
        this.togglePause();
        break;
      case "KeyO":
        this.toggleOrbits();
        break;
      default: {
        const sceneId = this.sceneShortcuts.get(code);
        if (sceneId !== undefined) {
          this.launchScene(sceneId);
        }
        break;
      }
    }
  }

  private launchScene(sceneId: number): void {
    this.lastSceneId = sceneId;
    this.client.startCinematic(sceneId);
    const label = this.sceneById.get(sceneId)?.name ?? "Cinematic flyover";
    this.announce(`Started cinematic: ${label}`);
  }

  private toggleCinematic(): void {
    if (this.controlsView.isCinematicPressed()) {
      this.client.exitCinematic();
      this.controlsView.setCinematicPressed(false);
      this.announce("Manual flight control active");
    } else {
      this.launchScene(this.lastSceneId);
      this.controlsView.setCinematicPressed(true);
    }
  }

  private nextScene(): void {
    if (this.scenes.length === 0) return;
    const currentIndex = this.scenes.findIndex((scene) => scene.id === this.lastSceneId);
    const nextIndex = currentIndex >= 0 ? (currentIndex + 1) % this.scenes.length : 0;
    const nextScene = this.scenes[nextIndex];
    if (nextScene) {
      this.launchScene(nextScene.id);
    }
  }

  private togglePause(): void {
    this.paused = !this.paused;
    this.client.setPaused(this.paused);
    this.controlsView.setPausedButton(this.paused);
    this.announce(this.paused ? "World simulation paused" : "World simulation resumed");
  }

  private toggleOrbits(): void {
    this.orbitsVisible = !this.orbitsVisible;
    this.client.setShowOrbits(this.orbitsVisible);
    this.controlsView.setOrbitsButton(this.orbitsVisible);
    this.announce(this.orbitsVisible ? "Orbital arcs shown" : "Orbital arcs hidden");
  }

  private toggleHud(): void {
    this.hudVisible = !this.hudVisible;
    this.controlsView.setHudVisible(this.hudVisible);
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
