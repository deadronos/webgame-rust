import "@fontsource/inter/latin-400.css";
import "@fontsource/inter/latin-500.css";
import "@fontsource/inter/latin-600.css";
import "@fontsource/space-grotesk/latin-500.css";
import "@fontsource/space-grotesk/latin-600.css";
import "@fontsource/space-grotesk/latin-700.css";
import "@fontsource/jetbrains-mono/latin-400.css";
import "@fontsource/jetbrains-mono/latin-500.css";
import "./styles.css";

import { GalaxyClient } from "./engine/galaxyClient.ts";
import { normalizeError } from "./errors.ts";
import { FlightDeckHud } from "./ui/hud.ts";
import { initPlatformPolyfills, installPolyfillFallbacks } from "./ui/polyfills.ts";
import {
  getSafeLocalStorage,
  prefersReducedMotion,
  readStoredReduceMotion,
  resolveInitialReduceMotion,
} from "./ui/preferences.ts";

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
    const initialReduceMotion = resolveInitialReduceMotion(
      getSafeLocalStorage(),
      prefersReducedMotion(),
    );
    client = await GalaxyClient.create({
      canvas,
      reduceMotion: initialReduceMotion,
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
    if (!polyfills.allReady) {
      hud.announce("Some optional interface controls are unavailable on this browser.");
    }

    if (typeof window.matchMedia === "function") {
      const motionQuery = window.matchMedia("(prefers-reduced-motion: reduce)");
      const handleMotionPreferenceChange = (event: MediaQueryListEvent): void => {
        if (stopped) return;
        // An explicit in-product choice is persisted and takes precedence over system changes.
        if (readStoredReduceMotion(getSafeLocalStorage()) !== null) return;
        client?.setReduceMotion(event.matches);
      };
      if (typeof motionQuery.addEventListener === "function") {
        motionQuery.addEventListener("change", handleMotionPreferenceChange, {
          signal: lifecycle.signal,
        });
      }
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
