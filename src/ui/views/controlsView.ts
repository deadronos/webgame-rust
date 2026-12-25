import type { HudCommands } from "../hudContract.ts";
import type {
  HudMetadata,
  QualityTierSummary,
  SliderMetadata,
  TelemetrySnapshot,
  ZoomPresetSummary,
} from "../../engine/types.ts";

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
  readonly toggleReduceMotion: HTMLInputElement;
  readonly qualityTiersContainer: HTMLElement;
  readonly outQuality: HTMLOutputElement;
  readonly qualityStatus: HTMLElement;
  readonly keybindGrid: HTMLElement;
}

export interface ControlsHandlers {
  toggleCinematic(): void;
  nextScene(): void;
  togglePause(): void;
  toggleOrbits(): void;
  toggleHud(): void;
  toggleReduceMotion(enabled: boolean): void;
  announce(message: string): void;
}

export interface ControlsView {
  render(telemetry: TelemetrySnapshot, hudVisible: boolean): void;
}

function formatSliderOutput(spec: SliderMetadata, value: number): string {
  return `${value.toFixed(spec.decimals)}${spec.suffix}`;
}

function sliderInputValue(spec: SliderMetadata, value: number): string {
  const clamped = Math.min(spec.max, Math.max(spec.min, value));
  return String(Number(clamped.toFixed(spec.decimals)));
}

function configureSlider(slider: HTMLInputElement, spec: SliderMetadata): void {
  slider.min = String(spec.min);
  slider.max = String(spec.max);
  slider.step = String(spec.step);
  slider.value = sliderInputValue(spec, spec.default_value);
}

function renderSlider(
  slider: HTMLInputElement,
  output: HTMLOutputElement,
  spec: SliderMetadata,
  value: number,
): void {
  slider.value = sliderInputValue(spec, value);
  output.textContent = formatSliderOutput(spec, value);
}

function renderPresetButtons(
  container: HTMLElement,
  presets: readonly ZoomPresetSummary[],
  className: string,
  commands: HudCommands,
  handlers: ControlsHandlers,
  signal: AbortSignal,
): void {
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
}

function renderKeybindHelp(container: HTMLElement, help: HudMetadata["help"]): void {
  container.replaceChildren();
  for (const entry of help) {
    const row = document.createElement("div");
    row.className = "keybind";
    const keys = document.createElement("span");
    keys.textContent = entry.keys;
    const description = document.createElement("strong");
    description.textContent = entry.description;
    row.append(keys, description);
    container.append(row);
  }
}

function renderQualityButtons(
  container: HTMLElement,
  tiers: readonly QualityTierSummary[],
  commands: HudCommands,
  handlers: ControlsHandlers,
  signal: AbortSignal,
): readonly HTMLButtonElement[] {
  container.replaceChildren();
  const buttons: HTMLButtonElement[] = [];
  for (const tier of tiers) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "quality-tier-btn";
    button.dataset["quality"] = String(tier.level);
    button.dataset["qualityTier"] = tier.id;
    button.title = tier.description;
    button.textContent = tier.label;
    button.addEventListener(
      "click",
      () => {
        commands.setQualityTier(tier.level);
        handlers.announce(tier.announcement);
      },
      { signal },
    );
    container.append(button);
    buttons.push(button);
  }
  return buttons;
}

function formatQualityStatus(
  metadata: HudMetadata,
  telemetry: TelemetrySnapshot,
): { summary: string; detail: string } {
  const tier = metadata.quality.tiers.find((entry) => entry.id === telemetry.quality_tier);
  const label = tier?.label ?? telemetry.quality_tier;
  const scalePct = Math.round(telemetry.render_scale * 100);
  const adaptivePct = Math.round(telemetry.adaptive_scale * 100);
  const stateLabel =
    telemetry.adaptive_state === "steady"
      ? "Adaptive steady"
      : telemetry.adaptive_state === "recovering"
        ? "Adaptive restoring"
        : "Adaptive throttled";
  const adaptiveDetail =
    telemetry.adaptive_state === "steady" ? stateLabel : `${stateLabel} (${adaptivePct}%)`;
  const hdr = telemetry.hdr_enabled ? "HDR" : "LDR fallback";
  return {
    summary: `${label} · ${scalePct}%`,
    detail: `${adaptiveDetail} · ${scalePct}% render scale · ${telemetry.frame_time_ms.toFixed(1)} ms / ${metadata.quality.adaptive_budget_ms.toFixed(1)} ms budget · ${hdr}`,
  };
}

export function bindControlsView(
  elements: ControlsElements,
  presets: readonly ZoomPresetSummary[],
  metadata: HudMetadata,
  commands: HudCommands,
  handlers: ControlsHandlers,
  signal: AbortSignal,
): ControlsView {
  renderPresetButtons(
    elements.scalePresetContainer,
    presets,
    "scale-step",
    commands,
    handlers,
    signal,
  );
  renderPresetButtons(
    elements.toolbarPresetContainer,
    presets,
    "tb-btn",
    commands,
    handlers,
    signal,
  );
  renderKeybindHelp(elements.keybindGrid, metadata.help);
  const qualityButtons = renderQualityButtons(
    elements.qualityTiersContainer,
    metadata.quality.tiers,
    commands,
    handlers,
    signal,
  );

  configureSlider(elements.sliderTimeScale, metadata.time_scale);
  configureSlider(elements.sliderBloom, metadata.bloom_strength);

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
      if (Number.isFinite(value)) {
        commands.setTimeScale(value);
      }
    },
    { signal },
  );

  elements.sliderBloom.addEventListener(
    "input",
    () => {
      const value = Number(elements.sliderBloom.value);
      if (Number.isFinite(value)) {
        commands.setBloomStrength(value);
      }
    },
    { signal },
  );

  elements.toggleReduceMotion.addEventListener(
    "change",
    () => {
      handlers.toggleReduceMotion(elements.toggleReduceMotion.checked);
    },
    { signal },
  );

  return {
    render(telemetry: TelemetrySnapshot, hudVisible: boolean): void {
      elements.btnCinematic.setAttribute("aria-pressed", String(telemetry.mode === "cinematic"));
      elements.btnPause.setAttribute("aria-pressed", String(telemetry.paused));
      elements.btnPause.textContent = telemetry.paused ? "Resume" : "Pause";
      elements.btnOrbits.setAttribute("aria-pressed", String(telemetry.show_orbits));

      renderSlider(
        elements.sliderTimeScale,
        elements.outTimeScale,
        metadata.time_scale,
        telemetry.time_scale,
      );
      renderSlider(
        elements.sliderBloom,
        elements.outBloom,
        metadata.bloom_strength,
        telemetry.bloom_strength,
      );
      elements.toggleReduceMotion.checked = telemetry.reduce_motion;

      for (const button of qualityButtons) {
        button.setAttribute(
          "aria-pressed",
          String(button.dataset["qualityTier"] === telemetry.quality_tier),
        );
      }
      const qualityCopy = formatQualityStatus(metadata, telemetry);
      elements.outQuality.textContent = qualityCopy.summary;
      elements.qualityStatus.textContent = qualityCopy.detail;

      elements.hudRoot.hidden = !hudVisible;
      if (hudVisible) {
        elements.hudRoot.removeAttribute("inert");
        elements.hudRoot.removeAttribute("aria-hidden");
      } else {
        elements.hudRoot.setAttribute("inert", "");
        elements.hudRoot.setAttribute("aria-hidden", "true");
      }
      elements.hudRestoreBtn.hidden = hudVisible;
    },
  };
}
