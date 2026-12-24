import "./styles.css";

import { GalaxyClient } from "./engine/galaxyClient.ts";
import { normalizeError } from "./errors.ts";
import { FlightDeckHud } from "./ui/hud.ts";
import { initPlatformPolyfills, installPolyfillFallbacks } from "./ui/polyfills.ts";

function showErrorBanner(message: string): void {
  const banner = document.getElementById("error-banner");
  if (!banner) return;
  banner.textContent = message;
  banner.hidden = false;
}

function hideErrorBanner(): void {
  const banner = document.getElementById("error-banner");
  if (banner) {
    banner.hidden = true;
  }
}

async function bootstrap(): Promise<void> {
  const polyfills = await initPlatformPolyfills();

  const canvas = document.getElementById("galaxy-canvas");
  if (!(canvas instanceof HTMLCanvasElement)) {
    throw new Error("Canvas #galaxy-canvas not found");
  }

  const lifecycle = new AbortController();
  let client: GalaxyClient | null = null;
  let hud: FlightDeckHud | null = null;
  let stopped = false;
  let bannerMode: "none" | "recovery" | "fatal" = "none";

  function cleanup(): void {
    if (stopped) return;
    stopped = true;
    lifecycle.abort();
    window.removeEventListener("beforeunload", handleBeforeUnload);
    const currentHud = hud;
    hud = null;
    currentHud?.dispose();
    const currentClient = client;
    client = null;
    currentClient?.dispose();
  }

  function handleBeforeUnload(): void {
    cleanup();
  }

  for (const failure of polyfills.failures) {
    console.warn(`Aether polyfill fallback (${failure.feature}):`, failure.error);
  }
  if (!polyfills.allReady) {
    installPolyfillFallbacks(polyfills, lifecycle.signal);
  }

  try {
    client = await GalaxyClient.create({
      canvas,
      onTelemetry: (snapshot) => {
        hud?.updateTelemetry(snapshot);
      },
      onShortcut: (code) => {
        hud?.handleShortcut(code);
      },
      onError: (error) => {
        if (stopped) return;
        bannerMode = "fatal";
        showErrorBanner(`Aether simulation stopped after a runtime error: ${error.message}`);
        cleanup();
      },
      onContextLost: () => {
        if (stopped) return;
        bannerMode = "recovery";
        showErrorBanner("WebGL context lost. Attempting to restore rendering…");
      },
      onContextRestored: () => {
        if (stopped) return;
        if (bannerMode === "recovery") {
          bannerMode = "none";
          hideErrorBanner();
        }
      },
    });

    hud = new FlightDeckHud(client);
    hud.updateTelemetry(client.getTelemetry());
    if (!polyfills.allReady) {
      hud.announce("Some optional interface controls are unavailable on this browser.");
    }

    window.addEventListener("beforeunload", handleBeforeUnload);
  } catch (err: unknown) {
    cleanup();
    throw err;
  }
}

bootstrap().catch((err: unknown) => {
  const error = normalizeError(err);
  showErrorBanner(`Unable to start Aether Galaxy Simulation: ${error.message}`);
  console.error("Aether bootstrap error:", error);
});
