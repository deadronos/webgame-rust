import type { HudCommandId, SceneSummary, TelemetrySnapshot } from "../engine/types.ts";
import type { HudClient } from "./hudContract.ts";
import { firstFocusableElement, focusElement, isFocusableElement } from "./focus.ts";
import { renderAtlasView, type AtlasView } from "./views/atlasView.ts";
import { bindControlsView, type ControlsView } from "./views/controlsView.ts";
import { installToolbarFocusgroupFallback } from "./polyfills.ts";
import { getSafeLocalStorage, writeStoredReduceMotion } from "./preferences.ts";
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
  private readonly hudRoot = byId<HTMLDivElement>("hud-root");
  private readonly restoreButton = byId<HTMLButtonElement>("hud-restore-btn");
  private readonly hideHudButton = byId<HTMLButtonElement>("btn-hide-hud");
  private readonly atlasPopover = byId<HTMLElement>("atlas-popover");
  private readonly cinemaPopover = byId<HTMLElement>("cinema-popover");
  private readonly controlsDialog = byId<HTMLDialogElement>("controls-dialog");
  private readonly telemetryElements: TelemetryElements = {
    regimeBadge: byId<HTMLSpanElement>("regime-badge"),
    targetTitle: byId<HTMLHeadingElement>("target-title"),
    targetSubtitle: byId<HTMLParagraphElement>("target-subtitle"),
    metricAltitude: byId<HTMLElement>("metric-altitude"),
    metricSpeed: byId<HTMLElement>("metric-speed"),
    metricLod: byId<HTMLElement>("metric-lod"),
    scaleTrack: byId<HTMLElement>("scale-track"),
    scaleFill: byId<HTMLDivElement>("scale-fill"),
    scaleThumb: byId<HTMLDivElement>("scale-thumb"),
    caption: byId<HTMLParagraphElement>("cinematic-caption"),
  };
  private readonly atlasView: AtlasView;
  private readonly sceneView: SceneView;
  private readonly controlsView: ControlsView;

  // Purely ephemeral UI state: the engine owns all control values and shortcuts.
  private hudVisible = true;
  private lastHudFocus: HTMLElement | null = null;
  private readonly overlayOpeners = new WeakMap<HTMLElement, HTMLElement>();
  private readonly openOverlays = new Set<HTMLElement>();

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
          toggleReduceMotion: byId<HTMLInputElement>("toggle-reduce-motion"),
          qualityTiersContainer: byId<HTMLElement>("quality-tiers"),
          outQuality: byId<HTMLOutputElement>("out-quality"),
          qualityStatus: byId<HTMLElement>("quality-status"),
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
          toggleReduceMotion: (enabled) => this.toggleReduceMotion(enabled),
          announce: (message) => this.announce(message),
        },
        this.abortController.signal,
      );
      this.installOverlayFocus();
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
    document.documentElement.dataset.reduceMotion = String(telemetry.reduce_motion);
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
    const reduceMotion = this.client.getTelemetry().reduce_motion;
    this.client.startCinematic(sceneId);
    const label = this.sceneById.get(sceneId)?.name ?? "Cinematic flyover";
    this.announce(
      reduceMotion ? `Opened calm scene view: ${label}` : `Started cinematic: ${label}`,
    );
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
    const nextVisible = !this.hudVisible;
    if (!nextVisible) {
      const active = document.activeElement;
      if (active instanceof HTMLElement && this.hudRoot.contains(active)) {
        this.lastHudFocus = active;
      }
    }

    this.hudVisible = nextVisible;
    this.controlsView.render(this.client.getTelemetry(), this.hudVisible);

    if (!nextVisible) {
      this.closeOverlaysForHudHide();
      focusElement(this.restoreButton);
      this.announce("Flight deck HUD hidden");
    } else {
      const target =
        this.lastHudFocus && isFocusableElement(this.lastHudFocus)
          ? this.lastHudFocus
          : this.hideHudButton;
      this.lastHudFocus = null;
      focusElement(target);
      this.announce("Flight deck HUD shown");
    }
  }

  private toggleReduceMotion(enabled: boolean): void {
    const previous = this.client.getTelemetry().reduce_motion;
    this.client.setReduceMotion(enabled);
    writeStoredReduceMotion(getSafeLocalStorage(), enabled);
    if (previous !== enabled) {
      this.announce(enabled ? "Camera motion reduced" : "Full camera motion enabled");
    }
  }

  private installOverlayFocus(): void {
    const { signal } = this.abortController;
    this.bindPopoverFocus(this.atlasPopover, byId<HTMLButtonElement>("btn-atlas"), signal);
    this.bindPopoverFocus(this.cinemaPopover, byId<HTMLButtonElement>("btn-scenes"), signal);
    this.bindDialogFocus(this.controlsDialog, byId<HTMLButtonElement>("btn-settings"), signal);
  }

  private bindPopoverFocus(
    popover: HTMLElement,
    trigger: HTMLButtonElement,
    signal: AbortSignal,
  ): void {
    this.overlayOpeners.set(popover, trigger);
    trigger.addEventListener("click", () => this.overlayOpeners.set(popover, trigger), { signal });
    popover.addEventListener(
      "toggle",
      (event) => {
        const newState = (event as Event & { newState?: string }).newState;
        if (newState === "open") {
          this.openOverlays.add(popover);
          const target = firstFocusableElement(popover);
          if (target) focusElement(target);
        } else if (newState === "closed") {
          this.openOverlays.delete(popover);
          this.restoreOverlayFocus(popover, this.overlayOpeners.get(popover));
        }
      },
      { signal },
    );
  }

  private bindDialogFocus(
    dialog: HTMLDialogElement,
    trigger: HTMLButtonElement,
    signal: AbortSignal,
  ): void {
    this.overlayOpeners.set(dialog, trigger);
    trigger.addEventListener("click", () => this.overlayOpeners.set(dialog, trigger), { signal });
    const handleClosed = (): void => {
      this.openOverlays.delete(dialog);
      this.restoreOverlayFocus(dialog, this.overlayOpeners.get(dialog));
    };
    dialog.addEventListener(
      "close",
      () => {
        handleClosed();
      },
      { signal },
    );
    dialog.addEventListener(
      "toggle",
      (event) => {
        const newState = (event as Event & { newState?: string }).newState;
        if (newState === "open") {
          this.openOverlays.add(dialog);
          const active = document.activeElement;
          if (!(active instanceof HTMLElement) || !dialog.contains(active)) {
            const target = firstFocusableElement(dialog);
            if (target) focusElement(target);
          }
        } else if (newState === "closed") {
          handleClosed();
        }
      },
      { signal },
    );
  }

  private restoreOverlayFocus(overlay: HTMLElement, opener: HTMLElement | undefined): void {
    if (!opener || !isFocusableElement(opener)) return;
    const active = document.activeElement;
    const activeInsideOverlay = active instanceof Node && overlay.contains(active);
    if (
      active === null ||
      active === document.body ||
      active === document.documentElement ||
      activeInsideOverlay
    ) {
      focusElement(opener);
    }
  }

  private closeOverlaysForHudHide(): void {
    this.hidePopoverSafe(this.atlasPopover);
    this.hidePopoverSafe(this.cinemaPopover);
    if (this.controlsDialog.open && typeof this.controlsDialog.close === "function") {
      try {
        this.controlsDialog.close();
      } catch {
        // Ignore if the dialog is already closing/closed
      }
    }
  }

  private hidePopoverSafe(el: HTMLElement): void {
    const opener = this.overlayOpeners.get(el);
    let wasOpen = this.openOverlays.has(el);
    try {
      wasOpen = wasOpen || el.matches(":popover-open");
    } catch {
      // Some test environments do not implement :popover-open; rely on toggle tracking.
    }
    let hid = false;
    if (typeof el.hidePopover === "function") {
      try {
        el.hidePopover();
        hid = true;
      } catch {
        // Ignore if already closed
      }
    }
    this.openOverlays.delete(el);
    if (wasOpen || hid) {
      this.restoreOverlayFocus(el, opener);
    }
  }

  public announce(message: string): void {
    if (this.disposed) return;
    renderStatus(this.statusEl, message);
  }
}
