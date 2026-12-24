import type { GalaxyClient } from "../engine/galaxyClient.ts";
import type {
  SceneSummary,
  SystemSummary,
  TelemetrySnapshot,
  ZoomPreset,
} from "../engine/types.ts";
import { installToolbarFocusgroupFallback } from "./polyfills.ts";

function byId<T extends HTMLElement>(id: string): T {
  const el = document.getElementById(id);
  if (!el) {
    throw new Error(`Missing required HUD element #${id}`);
  }
  return el as T;
}

export class FlightDeckHud {
  private readonly client: GalaxyClient;
  private readonly scenes: readonly SceneSummary[];
  private readonly abortController = new AbortController();
  private disposed = false;

  private readonly hudRoot = byId<HTMLDivElement>("hud-root");
  private readonly hudRestoreBtn = byId<HTMLButtonElement>("hud-restore-btn");
  private readonly regimeBadge = byId<HTMLSpanElement>("regime-badge");
  private readonly targetTitle = byId<HTMLHeadingElement>("target-title");
  private readonly targetSubtitle = byId<HTMLParagraphElement>("target-subtitle");
  private readonly metricAltitude = byId<HTMLElement>("metric-altitude");
  private readonly metricSpeed = byId<HTMLElement>("metric-speed");
  private readonly metricLod = byId<HTMLElement>("metric-lod");
  private readonly scaleFill = byId<HTMLDivElement>("scale-fill");
  private readonly scaleThumb = byId<HTMLDivElement>("scale-thumb");
  private readonly captionEl = byId<HTMLParagraphElement>("cinematic-caption");
  private readonly statusEl = byId<HTMLParagraphElement>("a11y-status");

  private readonly btnCinematic = byId<HTMLButtonElement>("btn-cinematic");
  private readonly btnNextScene = byId<HTMLButtonElement>("btn-next-scene");
  private readonly btnPause = byId<HTMLButtonElement>("btn-pause");
  private readonly btnOrbits = byId<HTMLButtonElement>("btn-orbits");
  private readonly btnHideHud = byId<HTMLButtonElement>("btn-hide-hud");

  private readonly atlasPopover = byId<HTMLElement>("atlas-popover");
  private readonly cinemaPopover = byId<HTMLElement>("cinema-popover");
  private readonly atlasList = byId<HTMLDivElement>("atlas-list");
  private readonly sceneList = byId<HTMLDivElement>("scene-list");
  private readonly sliderTimeScale = byId<HTMLInputElement>("slider-timescale");
  private readonly outTimeScale = byId<HTMLOutputElement>("out-timescale");
  private readonly sliderBloom = byId<HTMLInputElement>("slider-bloom");
  private readonly outBloom = byId<HTMLOutputElement>("out-bloom");

  private orbitsVisible = true;
  private paused = false;
  private lastSceneId = 0;
  private hudVisible = true;
  private lastActiveKey = "";

  public constructor(client: GalaxyClient) {
    this.client = client;
    this.scenes = client.getCinematicScenes();

    try {
      const toolbar = byId<HTMLDivElement>("flight-toolbar");
      installToolbarFocusgroupFallback(toolbar, this.abortController.signal);

      this.renderAtlas(client.getSystemsCatalog());
      this.renderSceneList(this.scenes);
      this.bindControls();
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

  public updateTelemetry(t: TelemetrySnapshot): void {
    if (this.disposed) return;
    this.regimeBadge.textContent = t.scale_regime;
    this.targetTitle.textContent = t.planet_name;
    this.targetSubtitle.textContent = `${t.system_name} · ${t.sector_name} · ${t.planet_archetype}`;
    this.metricAltitude.textContent = t.altitude_display;
    this.metricSpeed.textContent = t.speed_display;
    this.metricLod.textContent =
      t.active_patches > 0 ? `${t.active_patches} patches · L${t.max_lod_depth}` : "Orbital / Deep";

    const pct = `${(t.zoom_progress * 100).toFixed(1)}%`;
    this.scaleFill.style.width = pct;
    this.scaleThumb.style.left = pct;

    this.captionEl.textContent = t.cinematic_caption;

    const inCinematic = t.mode === "cinematic";
    this.btnCinematic.setAttribute("aria-pressed", String(inCinematic));
    if (inCinematic && t.cinematic_id >= 0) {
      this.lastSceneId = t.cinematic_id;
    }

    const activeKey = `${t.system_index}:${t.planet_index}:${t.cinematic_id}`;
    if (activeKey !== this.lastActiveKey) {
      this.lastActiveKey = activeKey;
      this.syncActiveHighlights(t.system_index, t.planet_index, t.cinematic_id);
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
      case "Digit1":
      case "Digit2":
      case "Digit3":
      case "Digit4":
      case "Digit5":
      case "Digit6":
      case "Digit7": {
        const idx = Number(code.slice(5)) - 1;
        if (idx >= 0 && idx < this.scenes.length) {
          this.launchScene(idx);
        }
        break;
      }
      default:
        break;
    }
  }

  private bindControls(): void {
    const { signal } = this.abortController;

    this.btnCinematic.addEventListener("click", () => this.toggleCinematic(), { signal });
    this.btnNextScene.addEventListener("click", () => this.nextScene(), { signal });
    this.btnPause.addEventListener("click", () => this.togglePause(), { signal });
    this.btnOrbits.addEventListener("click", () => this.toggleOrbits(), { signal });
    this.btnHideHud.addEventListener("click", () => this.toggleHud(), { signal });
    this.hudRestoreBtn.addEventListener("click", () => this.toggleHud(), { signal });

    document.querySelectorAll<HTMLButtonElement>("[data-zoom]").forEach((btn) => {
      btn.addEventListener(
        "click",
        () => {
          const level = Number(btn.dataset["zoom"]) as ZoomPreset;
          this.client.zoomPreset(level);
          this.announce(`Zooming to ${btn.textContent?.trim() ?? "target"} scale`);
        },
        { signal },
      );
    });

    this.sliderTimeScale.addEventListener(
      "input",
      () => {
        const value = Number(this.sliderTimeScale.value);
        this.outTimeScale.textContent = `${value.toFixed(1)}×`;
        this.client.setTimeScale(value);
      },
      { signal },
    );

    this.sliderBloom.addEventListener(
      "input",
      () => {
        const value = Number(this.sliderBloom.value);
        this.outBloom.textContent = value.toFixed(2);
        this.client.setBloomStrength(value);
      },
      { signal },
    );
  }

  private renderAtlas(systems: readonly SystemSummary[]): void {
    this.atlasList.replaceChildren();

    for (const sys of systems) {
      const block = document.createElement("article");
      block.className = "system-block";

      const head = document.createElement("div");
      head.className = "system-head";

      const titleRow = document.createElement("div");
      titleRow.className = "system-title-row";

      const starDot = document.createElement("span");
      starDot.className = "star-dot";
      starDot.style.backgroundColor = sys.star_color_hex;
      starDot.style.color = sys.star_color_hex;

      const nameEl = document.createElement("span");
      nameEl.className = "system-name";
      nameEl.textContent = sys.name;

      titleRow.append(starDot, nameEl);

      const meta = document.createElement("span");
      meta.className = "system-meta";
      meta.textContent = sys.sector;

      head.append(titleRow, meta);

      const rows = document.createElement("div");
      rows.className = "planet-rows";

      for (const planet of sys.planets) {
        const row = document.createElement("div");
        row.className = "planet-row";
        row.dataset["sys"] = String(sys.index);
        row.dataset["planet"] = String(planet.index);

        const info = document.createElement("div");
        info.className = "planet-info";

        const nameLine = document.createElement("div");
        nameLine.className = "planet-name-line";

        const swatch = document.createElement("span");
        swatch.className = "planet-swatch";
        swatch.style.backgroundColor = planet.accent_hex;

        const pName = document.createElement("span");
        pName.textContent = planet.is_moon ? `↳ ${planet.name}` : planet.name;

        nameLine.append(swatch, pName);

        const tag = document.createElement("span");
        tag.className = "planet-tag";
        tag.textContent = `${planet.archetype}${planet.has_rings ? " · Ringed" : ""}`;

        info.append(nameLine, tag);

        const actions = document.createElement("div");
        actions.className = "planet-actions";

        const orbitBtn = document.createElement("button");
        orbitBtn.type = "button";
        orbitBtn.className = "atlas-action";
        orbitBtn.textContent = "Orbit";
        orbitBtn.addEventListener(
          "click",
          () => {
            this.client.warpToBody(sys.index, planet.index, 2.2);
            this.hidePopoverSafe(this.atlasPopover);
            this.announce(`Warping to ${planet.name} orbit`);
          },
          { signal: this.abortController.signal },
        );

        const surfaceBtn = document.createElement("button");
        surfaceBtn.type = "button";
        surfaceBtn.className = "atlas-action primary";
        surfaceBtn.textContent = planet.archetype === "Banded Gas Giant" ? "Skim" : "Surface";
        surfaceBtn.addEventListener(
          "click",
          () => {
            const destAlt = planet.archetype === "Banded Gas Giant" ? 0.72 : 0.011;
            this.client.warpToBody(sys.index, planet.index, destAlt);
            this.hidePopoverSafe(this.atlasPopover);
            this.announce(`Descending toward ${planet.name} surface`);
          },
          { signal: this.abortController.signal },
        );

        actions.append(orbitBtn, surfaceBtn);
        row.append(info, actions);
        rows.append(row);
      }

      block.append(head, rows);
      this.atlasList.append(block);
    }
  }

  private renderSceneList(scenes: readonly SceneSummary[]): void {
    this.sceneList.replaceChildren();

    for (const scene of scenes) {
      const card = document.createElement("button");
      card.type = "button";
      card.className = "scene-card";
      card.dataset["sceneId"] = String(scene.id);
      card.setAttribute("aria-pressed", String(scene.id === 0));

      const title = document.createElement("span");
      title.className = "scene-card-title";
      const label = document.createElement("span");
      label.textContent = scene.name;
      const shortcut = document.createElement("span");
      shortcut.className = "scene-key";
      shortcut.textContent = String(scene.id + 1);
      title.append(label, shortcut);

      const desc = document.createElement("span");
      desc.className = "scene-card-desc";
      desc.textContent = scene.description;

      card.append(title, desc);
      card.addEventListener(
        "click",
        () => {
          this.launchScene(scene.id);
          this.hidePopoverSafe(this.cinemaPopover);
        },
        { signal: this.abortController.signal },
      );
      this.sceneList.append(card);
    }
  }

  private syncActiveHighlights(sysIdx: number, planetIdx: number, cinematicId: number): void {
    this.atlasList.querySelectorAll<HTMLDivElement>(".planet-row").forEach((row) => {
      const active =
        Number(row.dataset["sys"]) === sysIdx && Number(row.dataset["planet"]) === planetIdx;
      row.classList.toggle("is-active", active);
    });

    this.sceneList.querySelectorAll<HTMLButtonElement>(".scene-card").forEach((card) => {
      const active = Number(card.dataset["sceneId"]) === cinematicId;
      card.setAttribute("aria-pressed", String(active));
    });
  }

  private launchScene(sceneId: number): void {
    this.lastSceneId = sceneId;
    this.client.startCinematic(sceneId);
    const label = this.scenes[sceneId]?.name ?? "Cinematic flyover";
    this.announce(`Started cinematic: ${label}`);
  }

  private toggleCinematic(): void {
    const isPressed = this.btnCinematic.getAttribute("aria-pressed") === "true";
    if (isPressed) {
      this.client.exitCinematic();
      this.btnCinematic.setAttribute("aria-pressed", "false");
      this.announce("Manual flight control active");
    } else {
      this.launchScene(this.lastSceneId);
      this.btnCinematic.setAttribute("aria-pressed", "true");
    }
  }

  private nextScene(): void {
    const next = (this.lastSceneId + 1) % this.scenes.length;
    this.launchScene(next);
  }

  private togglePause(): void {
    this.paused = !this.paused;
    this.client.setPaused(this.paused);
    this.btnPause.setAttribute("aria-pressed", String(this.paused));
    this.btnPause.textContent = this.paused ? "Resume" : "Pause";
    this.announce(this.paused ? "Orbital simulation paused" : "Orbital simulation resumed");
  }

  private toggleOrbits(): void {
    this.orbitsVisible = !this.orbitsVisible;
    this.client.setShowOrbits(this.orbitsVisible);
    this.btnOrbits.setAttribute("aria-pressed", String(this.orbitsVisible));
    this.announce(this.orbitsVisible ? "Orbital arcs shown" : "Orbital arcs hidden");
  }

  private toggleHud(): void {
    this.hudVisible = !this.hudVisible;
    this.hudRoot.hidden = !this.hudVisible;
    this.hudRestoreBtn.hidden = this.hudVisible;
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
    this.statusEl.textContent = message;
  }
}
