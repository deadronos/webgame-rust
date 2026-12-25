import type { TelemetrySnapshot } from "../../engine/types.ts";

export interface TelemetryElements {
  readonly regimeBadge: HTMLElement;
  readonly targetTitle: HTMLElement;
  readonly targetSubtitle: HTMLElement;
  readonly metricAltitude: HTMLElement;
  readonly metricSpeed: HTMLElement;
  readonly metricLod: HTMLElement;
  readonly scaleFill: HTMLElement;
  readonly scaleThumb: HTMLElement;
  readonly caption: HTMLElement;
  readonly cinematicButton: HTMLButtonElement;
}

export function renderTelemetry(elements: TelemetryElements, telemetry: TelemetrySnapshot): void {
  elements.regimeBadge.textContent = telemetry.scale_regime_label;
  elements.targetTitle.textContent = telemetry.planet_name;
  elements.targetSubtitle.textContent = `${telemetry.system_name} · ${telemetry.sector_name} · ${telemetry.planet_archetype_label}`;
  elements.metricAltitude.textContent = telemetry.altitude_display;
  elements.metricSpeed.textContent = telemetry.speed_display;
  elements.metricLod.textContent =
    telemetry.active_patches > 0
      ? `${telemetry.active_patches} patches · L${telemetry.max_lod_depth}`
      : "Orbital / Deep";

  const pct = `${(telemetry.zoom_progress * 100).toFixed(1)}%`;
  elements.scaleFill.style.width = pct;
  elements.scaleThumb.style.left = pct;
  elements.caption.textContent = telemetry.cinematic_caption;
  elements.cinematicButton.setAttribute("aria-pressed", String(telemetry.mode === "cinematic"));
}

export function renderStatus(status: HTMLElement, message: string): void {
  status.textContent = message;
}
