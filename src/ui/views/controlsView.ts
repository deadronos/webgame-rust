import type { HudCommands } from "../hudContract.ts";
import type { ZoomPresetSummary } from "../../engine/types.ts";

export interface ControlsElements {
  readonly hudRoot: HTMLElement;
  readonly scalePresetContainer: HTMLElement;
  readonly toolbarPresetContainer: HTMLElement;
  readonly btnCinematic: HTMLButtonElement;
  readonly btnNextScene: HTMLButtonElement;
  readonly btnPause: HTMLButtonElement;
  readonly btnOrbits: HTMLButtonElement;
  readonly btnHideHud: HTMLButtonElement;
  readonly hudRestoreBtn: HTMLButtonElement;
  readonly sliderTimeScale: HTMLInputElement;
  readonly outTimeScale: HTMLOutputElement;
  readonly sliderBloom: HTMLInputElement;
  readonly outBloom: HTMLOutputElement;
}

export interface ControlsHandlers {
  toggleCinematic(): void;
  nextScene(): void;
  togglePause(): void;
  toggleOrbits(): void;
  toggleHud(): void;
  announce(message: string): void;
}

export interface ControlsView {
  isCinematicPressed(): boolean;
  setCinematicPressed(pressed: boolean): void;
  setPausedButton(paused: boolean): void;
  setOrbitsButton(visible: boolean): void;
  setHudVisible(visible: boolean): void;
}

export function bindControlsView(
  elements: ControlsElements,
  presets: readonly ZoomPresetSummary[],
  commands: HudCommands,
  handlers: ControlsHandlers,
  signal: AbortSignal,
): ControlsView {
  const renderPresetButtons = (container: HTMLElement, className: string): void => {
    container.replaceChildren();
    for (const preset of presets) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = className;
      button.dataset["zoom"] = String(preset.level);
      button.title = preset.title;
      button.textContent = preset.label;
      button.addEventListener(
        "click",
        () => {
          commands.zoomPreset(preset.level);
          handlers.announce(preset.announcement);
        },
        { signal },
      );
      container.append(button);
    }
  };

  renderPresetButtons(elements.scalePresetContainer, "scale-step");
  renderPresetButtons(elements.toolbarPresetContainer, "tb-btn");

  elements.btnCinematic.addEventListener("click", handlers.toggleCinematic, { signal });
  elements.btnNextScene.addEventListener("click", handlers.nextScene, { signal });
  elements.btnPause.addEventListener("click", handlers.togglePause, { signal });
  elements.btnOrbits.addEventListener("click", handlers.toggleOrbits, { signal });
  elements.btnHideHud.addEventListener("click", handlers.toggleHud, { signal });
  elements.hudRestoreBtn.addEventListener("click", handlers.toggleHud, { signal });

  elements.sliderTimeScale.addEventListener(
    "input",
    () => {
      const value = Number(elements.sliderTimeScale.value);
      elements.outTimeScale.textContent = `${value.toFixed(1)}×`;
      commands.setTimeScale(value);
    },
    { signal },
  );

  elements.sliderBloom.addEventListener(
    "input",
    () => {
      const value = Number(elements.sliderBloom.value);
      elements.outBloom.textContent = value.toFixed(2);
      commands.setBloomStrength(value);
    },
    { signal },
  );

  return {
    isCinematicPressed(): boolean {
      return elements.btnCinematic.getAttribute("aria-pressed") === "true";
    },
    setCinematicPressed(pressed: boolean): void {
      elements.btnCinematic.setAttribute("aria-pressed", String(pressed));
    },
    setPausedButton(paused: boolean): void {
      elements.btnPause.setAttribute("aria-pressed", String(paused));
      elements.btnPause.textContent = paused ? "Resume" : "Pause";
    },
    setOrbitsButton(visible: boolean): void {
      elements.btnOrbits.setAttribute("aria-pressed", String(visible));
    },
    setHudVisible(visible: boolean): void {
      elements.hudRoot.hidden = !visible;
      elements.hudRestoreBtn.hidden = visible;
    },
  };
}
