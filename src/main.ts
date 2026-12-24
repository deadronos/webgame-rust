import "./styles.css";

import { GalaxyClient } from "./engine/galaxyClient.ts";
import { FlightDeckHud } from "./ui/hud.ts";
import { initPlatformPolyfills } from "./ui/polyfills.ts";

async function bootstrap(): Promise<void> {
  initPlatformPolyfills();

  const canvas = document.getElementById("galaxy-canvas");
  if (!(canvas instanceof HTMLCanvasElement)) {
    throw new Error("Canvas #galaxy-canvas not found");
  }

  let hud: FlightDeckHud | null = null;

  const client = await GalaxyClient.create({
    canvas,
    onTelemetry: (snapshot) => {
      hud?.updateTelemetry(snapshot);
    },
    onShortcut: (code) => {
      hud?.handleShortcut(code);
    },
  });

  hud = new FlightDeckHud(client);
  hud.updateTelemetry(client.getTelemetry());

  window.addEventListener("beforeunload", () => {
    client.dispose();
  });
}

bootstrap().catch((err: unknown) => {
  const banner = document.getElementById("error-banner");
  const message = err instanceof Error ? err.message : String(err);
  if (banner) {
    banner.textContent = `Unable to start Aether Galaxy Simulation: ${message}`;
    banner.hidden = false;
  }
  console.error("Aether bootstrap error:", err);
});
