import { expect, test, type Page } from "@playwright/test";

interface CanvasProbe {
  readonly width: number;
  readonly height: number;
  readonly clientWidth: number;
  readonly clientHeight: number;
  readonly contextLost: boolean;
  readonly glVersion: string | null;
  readonly glRenderer: string | null;
  readonly nonBlackSamples: number;
  readonly totalSamples: number;
  readonly maxLuminance: number;
  readonly glError: number;
}

async function probeCanvas(page: Page): Promise<CanvasProbe> {
  return await page.evaluate(
    () =>
      new Promise<CanvasProbe>((resolve) => {
        requestAnimationFrame(() => {
          const canvas = document.querySelector<HTMLCanvasElement>("#galaxy-canvas");
          if (!canvas) {
            throw new Error("Missing #galaxy-canvas");
          }
          const gl = canvas.getContext("webgl2");
          if (!gl) {
            throw new Error("WebGL2 context unavailable on #galaxy-canvas");
          }

          const width = canvas.width;
          const height = canvas.height;
          const pixels = new Uint8Array(width * height * 4);
          gl.readPixels(0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, pixels);

          let nonBlackSamples = 0;
          let totalSamples = 0;
          let maxLuminance = 0;
          const pixelCount = width * height;
          const stride = Math.max(1, Math.floor(pixelCount / 20_000));
          for (let pixel = 0; pixel < pixelCount; pixel += stride) {
            const offset = pixel * 4;
            const r = pixels[offset] ?? 0;
            const g = pixels[offset + 1] ?? 0;
            const b = pixels[offset + 2] ?? 0;
            const lum = (r + g + b) / 3;
            if (lum > 3) {
              nonBlackSamples += 1;
            }
            if (lum > maxLuminance) {
              maxLuminance = lum;
            }
            totalSamples += 1;
          }

          resolve({
            width,
            height,
            clientWidth: canvas.clientWidth,
            clientHeight: canvas.clientHeight,
            contextLost: gl.isContextLost(),
            glVersion: gl.getParameter(gl.VERSION) as string | null,
            glRenderer: gl.getParameter(gl.RENDERER) as string | null,
            nonBlackSamples,
            totalSamples,
            maxLuminance,
            glError: gl.getError(),
          });
        });
      }),
  );
}

async function expectRenderedCanvas(page: Page, label: string): Promise<CanvasProbe> {
  await expect
    .poll(
      async () => {
        const probe = await probeCanvas(page);
        return probe.nonBlackSamples;
      },
      { message: `canvas should draw visible pixels (${label})`, timeout: 15_000 },
    )
    .toBeGreaterThan(50);

  const probe = await probeCanvas(page);
  expect(probe.contextLost, `WebGL2 context lost (${label})`).toBe(false);
  expect(probe.glVersion, `WebGL2 version (${label})`).toContain("WebGL 2.0");
  expect(probe.width, `canvas backing width (${label})`).toBeGreaterThan(100);
  expect(probe.height, `canvas backing height (${label})`).toBeGreaterThan(100);
  expect(probe.glError, `unexpected gl error (${label})`).toBe(0);
  expect(probe.maxLuminance, `canvas should not be uniformly dark (${label})`).toBeGreaterThan(10);
  return probe;
}

test("loads, renders WebGL2, and exercises the flight deck controls", async ({ page }) => {
  const pageErrors: string[] = [];
  const consoleErrors: string[] = [];
  const failedRequests: string[] = [];

  page.on("pageerror", (error) => {
    pageErrors.push(error.stack ?? String(error));
  });
  page.on("console", (message) => {
    if (message.type() === "error") {
      consoleErrors.push(message.text());
    }
  });
  page.on("requestfailed", (request) => {
    failedRequests.push(`${request.method()} ${request.url()} (${request.failure()?.errorText})`);
  });

  // Fonts are self-hosted through Vite, so the app loads without external network requests.
  await page.goto("/", { waitUntil: "domcontentloaded" });

  // App bootstrap: no error banner and live telemetry populated from Rust/WASM.
  await expect(page.locator("#error-banner")).toBeHidden();
  await expect(page.locator("#metric-altitude")).not.toHaveText("—", { timeout: 15_000 });
  await expect(page.locator("#target-title")).not.toHaveText("");
  await expect(page.locator(".scene-card")).toHaveCount(7);
  await expect(page.locator(".system-block")).toHaveCount(5);
  // Control limits and shortcut help render from Rust/bridge metadata.
  await expect(page.locator("#slider-timescale")).toHaveAttribute("max", "200");
  await expect(page.locator("#slider-timescale")).toHaveAttribute("step", "0.5");
  await expect(page.locator("#slider-timescale")).toHaveValue("1");
  await expect(page.locator("#out-timescale")).toHaveText("1.0×");
  await expect(page.locator("#slider-bloom")).toHaveAttribute("max", "1.5");
  await expect(page.locator("#slider-bloom")).toHaveAttribute("step", "0.02");
  await expect(page.locator("#out-bloom")).toHaveText("0.42");
  await expect(page.locator("#keybind-grid .keybind")).toHaveCount(7);
  await expect(page.locator("#keybind-grid")).toContainText("1 – 7");
  await expect(page.locator("#keybind-grid")).toContainText("C / N / Space / O / H");

  const initialProbe = await expectRenderedCanvas(page, "initial galaxy");
  expect(initialProbe.width).toBe(initialProbe.clientWidth);
  expect(initialProbe.height).toBe(initialProbe.clientHeight);

  // Zoom presets. Software WebGL2 rendering in CI can be slow (the client clamps wall dt to
  // MAX_FRAME_DT_SECONDS = 0.08s with no minimum), so assert each preset enters the Rust-backed
  // warp state instead of waiting for the full multi-second warp animation to complete.
  const exerciseZoomPreset = async (zoom: string, label: string): Promise<void> => {
    await page.locator(`.scale-panel [data-zoom='${zoom}']`).click();
    await expect(page.locator("#a11y-status")).toHaveText(`Zooming to ${label} scale`);
    await expect(page.locator("#cinematic-caption")).toContainText("Warping to", {
      timeout: 15_000,
    });
    await expect(page.locator("#cinematic-caption")).toContainText("Helios Prime / Aurelia Prime");
  };
  await exerciseZoomPreset("0", "Surface");
  await exerciseZoomPreset("1", "Orbit");
  await exerciseZoomPreset("3", "Galaxy");
  await expectRenderedCanvas(page, "after zoom preset");

  // Scene switch via the toolbar.
  await page.locator("#btn-next-scene").click();
  await expect(page.locator("#btn-cinematic")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator("#cinematic-caption")).toContainText("Aurelia Prime", {
    timeout: 15_000,
  });
  await expect(page.locator(".scene-card[data-scene-id='1']")).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect(page.locator("#a11y-status")).toContainText("Started cinematic:");

  // Pause and orbit toggles.
  await page.locator("#btn-pause").click();
  await expect(page.locator("#btn-pause")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator("#btn-pause")).toHaveText("Resume");
  await expect(page.locator("#a11y-status")).toHaveText("World simulation paused");
  await page.locator("#btn-pause").click();
  await expect(page.locator("#btn-pause")).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator("#btn-pause")).toHaveText("Pause");
  await expect(page.locator("#a11y-status")).toHaveText("World simulation resumed");

  await page.locator("#btn-orbits").click();
  await expect(page.locator("#btn-orbits")).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator("#a11y-status")).toHaveText("Orbital arcs hidden");
  await page.locator("#btn-orbits").click();
  await expect(page.locator("#btn-orbits")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator("#a11y-status")).toHaveText("Orbital arcs shown");

  // External keyboard shortcut changes are reflected from the next telemetry snapshot
  // once focus leaves the clicked toolbar button.
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
  });
  await page.keyboard.press("o");
  await expect(page.locator("#btn-orbits")).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator("#a11y-status")).toHaveText("Orbital arcs hidden");
  await page.keyboard.press("o");
  await expect(page.locator("#btn-orbits")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator("#a11y-status")).toHaveText("Orbital arcs shown");

  // Controls dialog sliders.
  await page.locator("#btn-settings").click();
  await expect(page.locator("#controls-dialog")).toBeVisible();
  await page.locator("#slider-timescale").evaluate((element) => {
    const input = element as HTMLInputElement;
    input.value = "12.5";
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await expect(page.locator("#out-timescale")).toHaveText("12.5×");
  await page.locator("#slider-bloom").evaluate((element) => {
    const input = element as HTMLInputElement;
    input.value = "0.8";
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await expect(page.locator("#out-bloom")).toHaveText("0.80");

  // Quality tiers: switch to Performance, confirm telemetry-driven UI + rendering, then reload
  // and confirm the persisted preference restores without layout/control drift.
  const qualityButtons = page.locator("#quality-tiers .quality-tier-btn");
  await expect(qualityButtons).toHaveCount(4);
  await expect(page.locator("#quality-tiers [data-quality='2']")).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect(page.locator("#out-quality")).toContainText("High");
  await expect(page.locator("#quality-status")).toContainText("render scale");
  await expect(page.locator("#quality-status")).toContainText("budget");

  await page.locator("#quality-tiers [data-quality='0']").click();
  await expect(page.locator("#quality-tiers [data-quality='0']")).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect(page.locator("#out-quality")).toContainText("Performance");
  await expect(page.locator("#a11y-status")).toHaveText("Quality set to Performance");
  await expectRenderedCanvas(page, "performance quality tier");
  await page.locator("#controls-dialog .icon-close").click();
  await expect(page.locator("#controls-dialog")).toBeHidden();

  await page.reload({ waitUntil: "domcontentloaded" });
  await expect(page.locator("#error-banner")).toBeHidden();
  await expect(page.locator("#metric-altitude")).not.toHaveText("—", { timeout: 15_000 });
  await page.locator("#btn-settings").click();
  await expect(page.locator("#controls-dialog")).toBeVisible();
  await expect(page.locator("#quality-tiers [data-quality='0']")).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect(page.locator("#out-quality")).toContainText("Performance");
  await expect(page.locator("#quality-status")).toContainText("render scale");
  await expectRenderedCanvas(page, "persisted performance tier after reload");
  await page.locator("#quality-tiers [data-quality='2']").click();
  await expect(page.locator("#quality-tiers [data-quality='2']")).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect(page.locator("#out-quality")).toContainText("High");
  await page.locator("#controls-dialog .icon-close").click();
  await expect(page.locator("#controls-dialog")).toBeHidden();

  // HUD hide/show via button and keyboard shortcut.
  await page.locator("#btn-hide-hud").click();
  await expect(page.locator("#hud-root")).toBeHidden();
  await expect(page.locator("#hud-restore-btn")).toBeVisible();
  await page.locator("#hud-restore-btn").click();
  await expect(page.locator("#hud-root")).toBeVisible();
  await expect(page.locator("#hud-restore-btn")).toBeHidden();
  await page.keyboard.press("h");
  await expect(page.locator("#hud-root")).toBeHidden();
  await page.keyboard.press("h");
  await expect(page.locator("#hud-root")).toBeVisible();

  // Resize: canvas backing store tracks CSS size and keeps rendering.
  await page.setViewportSize({ width: 640, height: 420 });
  await expect
    .poll(
      async () => {
        const probe = await probeCanvas(page);
        return (
          probe.width === probe.clientWidth &&
          probe.height === probe.clientHeight &&
          probe.clientWidth === 640 &&
          probe.clientHeight === 420
        );
      },
      { timeout: 15_000 },
    )
    .toBe(true);
  await expectRenderedCanvas(page, "after resize");

  // Dispose path: beforeunload handler frees WASM resources and stops the RAF loop.
  const rafCountBeforeDispose = await page.evaluate(() => {
    const state = window as unknown as { aetherRafCount: number };
    state.aetherRafCount = 0;
    const original = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = (callback: FrameRequestCallback): number => {
      state.aetherRafCount += 1;
      return original(callback);
    };
    window.dispatchEvent(new Event("beforeunload"));
    return state.aetherRafCount;
  });
  await page.waitForTimeout(350);
  const rafCountAfterWait = await page.evaluate(
    () => (window as unknown as { aetherRafCount: number }).aetherRafCount,
  );
  expect(rafCountAfterWait).toBe(rafCountBeforeDispose);
  await expect(page.locator("#error-banner")).toBeHidden();

  expect(failedRequests, "failed network requests").toEqual([]);
  expect(consoleErrors, "console errors").toEqual([]);
  expect(pageErrors, "uncaught page errors").toEqual([]);
});

test("keeps each archetype rendered at system, orbit, and surface focus", async ({ page }) => {
  // Exercises every curated archetype through the real atlas warp flow at system distance
  // (distant/non-focused shader path), far orbit, and near surface.
  // Pixel baselines are intentionally not asserted here: software WebGL (SwiftShader), GPU
  // precision, and cloud/time phase make exact screenshots brittle across CI machines. Material
  // identity is verified deterministically in Rust (`render/materials.rs` and `render/shaders.rs`
  // assert shared palettes/uniforms across TERRAIN_FS and DISTANT_PLANET_FS); this test verifies
  // each path compiles, warps, and draws a live, non-blank WebGL2 frame with no errors.
  test.setTimeout(360_000);

  const pageErrors: string[] = [];
  const consoleErrors: string[] = [];
  const failedRequests: string[] = [];
  page.on("pageerror", (error) => pageErrors.push(error.stack ?? String(error)));
  page.on("console", (message) => {
    if (message.type() === "error") consoleErrors.push(message.text());
  });
  page.on("requestfailed", (request) => {
    failedRequests.push(`${request.method()} ${request.url()} (${request.failure()?.errorText})`);
  });
  await page.route("https://fonts.googleapis.com/**", (route) =>
    route.fulfill({ status: 200, contentType: "text/css", body: "" }),
  );
  await page.route("https://fonts.gstatic.com/**", (route) =>
    route.fulfill({ status: 200, contentType: "font/woff2", body: "" }),
  );

  await page.goto("/", { waitUntil: "domcontentloaded" });
  await expect(page.locator("#error-banner")).toBeHidden();
  await expect(page.locator("#metric-altitude")).not.toHaveText("—", { timeout: 15_000 });
  await expect(page.locator(".planet-row")).toHaveCount(15);

  const worlds = [
    { system: 0, planet: 1, name: "Aurelia Prime", label: "Terran" },
    { system: 0, planet: 0, name: "Pyros IV", label: "Volcanic" },
    { system: 0, planet: 2, name: "Solis V", label: "Desert" },
    { system: 0, planet: 3, name: "Borealis IX", label: "Glacial" },
    { system: 0, planet: 4, name: "Hyperion", label: "Gas giant" },
    { system: 0, planet: 5, name: "Titanis", label: "Rocky moon" },
    { system: 1, planet: 0, name: "Vespera II", label: "Bioluminescent" },
  ] as const;

  const waitForWarp = async (planetName: string): Promise<void> => {
    await page.waitForFunction(
      () => (document.getElementById("cinematic-caption")?.textContent ?? "").includes("Warping"),
      undefined,
      { timeout: 30_000, polling: 100 },
    );
    await page.waitForFunction(
      (name) => {
        const caption = document.getElementById("cinematic-caption")?.textContent ?? "";
        const title = document.getElementById("target-title")?.textContent ?? "";
        return caption.includes("Free Flight") && title.includes(name);
      },
      planetName,
      { timeout: 120_000, polling: 150 },
    );
    await page.waitForTimeout(250);
  };

  const warpViaAtlas = async (
    world: (typeof worlds)[number],
    actionIndex: 0 | 1,
  ): Promise<void> => {
    await page.locator("#btn-atlas").click();
    const row = page.locator(
      `.planet-row[data-sys="${world.system}"][data-planet="${world.planet}"]`,
    );
    await row.locator(".atlas-action").nth(actionIndex).click();
    await waitForWarp(world.name);
    await expect(page.locator("#target-title")).toContainText(world.name);
  };

  // Sequential warps by design: orbit, system distance (distant/non-focused material path),
  // then near surface for each world.
  await worlds.reduce<Promise<void>>(
    (previous, world) =>
      previous.then(async () => {
        await warpViaAtlas(world, 0);
        await expectRenderedCanvas(page, `${world.label} far orbit`);
        await page.locator('#flight-toolbar [data-zoom="2"]').click();
        await waitForWarp(world.name);
        await expectRenderedCanvas(page, `${world.label} system distance`);
        await warpViaAtlas(world, 1);
        await expectRenderedCanvas(page, `${world.label} near surface`);
      }),
    Promise.resolve(),
  );

  await expect(page.locator("#error-banner")).toBeHidden();
  expect(failedRequests, "failed network requests").toEqual([]);
  expect(consoleErrors, "console errors").toEqual([]);
  expect(pageErrors, "uncaught page errors").toEqual([]);
});
