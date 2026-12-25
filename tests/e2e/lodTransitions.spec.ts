// Sequential awaits are intentional: frames and screenshots must be sampled in real time while
// the camera warp crosses the LOD handoff band.
/* oxlint-disable no-await-in-loop */
import { expect, test, type Page, type TestInfo } from "@playwright/test";

interface CanvasProbe {
  readonly contextLost: boolean;
  readonly nonBlackSamples: number;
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
          let maxLuminance = 0;
          const pixelCount = width * height;
          const stride = Math.max(1, Math.floor(pixelCount / 12_000));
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
          }
          resolve({
            contextLost: gl.isContextLost(),
            nonBlackSamples,
            maxLuminance,
            glError: gl.getError(),
          });
        });
      }),
  );
}

async function expectVisibleFrame(page: Page, label: string): Promise<CanvasProbe> {
  const probe = await probeCanvas(page);
  expect(probe.contextLost, `WebGL2 context lost (${label})`).toBe(false);
  expect(probe.glError, `unexpected GL error (${label})`).toBe(0);
  expect(probe.nonBlackSamples, `canvas should not be blank (${label})`).toBeGreaterThan(20);
  expect(probe.maxLuminance, `canvas should not be black (${label})`).toBeGreaterThan(6);
  return probe;
}

async function capture(page: Page, testInfo: TestInfo, name: string): Promise<void> {
  await page.locator("#galaxy-canvas").screenshot({
    path: testInfo.outputPath(`${name}.png`),
  });
}

async function routeFonts(page: Page): Promise<void> {
  await page.route("https://fonts.googleapis.com/**", (route) =>
    route.fulfill({ status: 200, contentType: "text/css", body: "" }),
  );
  await page.route("https://fonts.gstatic.com/**", (route) =>
    route.fulfill({ status: 200, contentType: "font/woff2", body: "" }),
  );
}

async function boot(page: Page): Promise<void> {
  await routeFonts(page);
  await page.goto("/", { waitUntil: "domcontentloaded" });
  await expect(page.locator("#error-banner")).toBeHidden();
  await expect(page.locator("#metric-altitude")).not.toHaveText("—", { timeout: 15_000 });
}

async function launchSceneByShortcut(page: Page, sceneId: number): Promise<void> {
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
  });
  await page.keyboard.press(String(sceneId + 1));
}

test.describe("LOD handoff and planet focus transitions", () => {
  test.setTimeout(180_000);

  test("focus changes keep near-surface detail and capture each archetype", async ({
    page,
  }, testInfo) => {
    const pageErrors: string[] = [];
    page.on("pageerror", (error) => pageErrors.push(error.stack ?? String(error)));

    await boot(page);

    const scenes = [
      { id: 1, planet: "Aurelia Prime", slug: "terran" },
      { id: 2, planet: "Borealis IX", slug: "glacial-rings" },
      { id: 3, planet: "Pyros IV", slug: "volcanic" },
      { id: 4, planet: "Titanis", slug: "rocky-moon" },
      { id: 5, planet: "Vespera II", slug: "bioluminescent" },
    ] as const;

    for (const scene of scenes) {
      await launchSceneByShortcut(page, scene.id);
      await expect(page.locator("#target-title")).toHaveText(scene.planet, { timeout: 15_000 });
      // Near-surface scenes must hand off to active quadtree patches without a focus pop.
      await expect(page.locator("#metric-lod")).toContainText("patches", { timeout: 25_000 });
      await expect(page.locator("#error-banner")).toBeHidden();
      await expectVisibleFrame(page, `focus ${scene.slug}`);
      await capture(page, testInfo, `focus-${scene.slug}`);
    }

    expect(pageErrors, "uncaught page errors during focus transitions").toEqual([]);
  });

  test("zoom out and back through the transition band stays visible and swaps paths", async ({
    page,
  }, testInfo) => {
    const pageErrors: string[] = [];
    const consoleErrors: string[] = [];
    page.on("pageerror", (error) => pageErrors.push(error.stack ?? String(error)));
    page.on("console", (message) => {
      if (message.type() === "error") {
        consoleErrors.push(message.text());
      }
    });

    await boot(page);

    // Start on a near-surface Terran flyover with clouds, ocean, city lights, and atmosphere.
    await launchSceneByShortcut(page, 1);
    await expect(page.locator("#target-title")).toHaveText("Aurelia Prime", { timeout: 15_000 });
    await expect(page.locator("#metric-lod")).toContainText("patches", { timeout: 25_000 });
    await expectVisibleFrame(page, "near band start");
    await capture(page, testInfo, "band-00-near");

    // Warp out to the star-system preset, crossing the 12..24 radii handoff band.
    await page.locator(".scale-panel [data-zoom='2']").click();
    const outSamples: CanvasProbe[] = [];
    const outDeadline = Date.now() + 45_000;
    let outFrame = 0;
    while (Date.now() < outDeadline) {
      outSamples.push(await expectVisibleFrame(page, `zoom out frame ${outFrame}`));
      if (outFrame % 2 === 0 && outFrame < 8) {
        await capture(page, testInfo, `band-out-${String(outFrame).padStart(2, "0")}`);
      }
      outFrame += 1;
      const lodText = (await page.locator("#metric-lod").textContent()) ?? "";
      if (lodText.includes("Orbital / Deep")) {
        break;
      }
      await page.waitForTimeout(120);
    }
    await expect(page.locator("#metric-lod")).toHaveText("Orbital / Deep", { timeout: 15_000 });
    await capture(page, testInfo, "band-01-far");
    expect(
      outSamples.length,
      "zoom-out should sample several frames across the band",
    ).toBeGreaterThan(2);

    // Zoom back to the surface preset, crossing the handoff in the opposite direction.
    await page.locator(".scale-panel [data-zoom='0']").click();
    let inFrame = 0;
    const inDeadline = Date.now() + 45_000;
    while (Date.now() < inDeadline) {
      await expectVisibleFrame(page, `zoom in frame ${inFrame}`);
      if (inFrame % 2 === 0 && inFrame < 8) {
        await capture(page, testInfo, `band-in-${String(inFrame).padStart(2, "0")}`);
      }
      inFrame += 1;
      const lodText = (await page.locator("#metric-lod").textContent()) ?? "";
      if (lodText.includes("patches")) {
        break;
      }
      await page.waitForTimeout(120);
    }
    await expect(page.locator("#metric-lod")).toContainText("patches", { timeout: 15_000 });
    await expect(page.locator("#error-banner")).toBeHidden();
    await expectVisibleFrame(page, "near band return");
    await capture(page, testInfo, "band-02-near-return");

    expect(pageErrors, "uncaught page errors during zoom handoff").toEqual([]);
    expect(consoleErrors, "console errors during zoom handoff").toEqual([]);
  });

  test("quality tier switches rebuild near terrain without breaking LOD continuity", async ({
    page,
  }, testInfo) => {
    const pageErrors: string[] = [];
    page.on("pageerror", (error) => pageErrors.push(error.stack ?? String(error)));

    await boot(page);
    await launchSceneByShortcut(page, 1);
    await expect(page.locator("#target-title")).toHaveText("Aurelia Prime", { timeout: 15_000 });
    await expect(page.locator("#metric-lod")).toContainText("patches", { timeout: 25_000 });
    await capture(page, testInfo, "quality-high-near");

    await page.locator("#btn-settings").click();
    await expect(page.locator("#controls-dialog")).toBeVisible();
    await page.locator("#quality-tiers [data-quality='0']").click();
    await expect(page.locator("#out-quality")).toContainText("Performance");
    await page.locator("#controls-dialog .icon-close").click();
    await expect(page.locator("#controls-dialog")).toBeHidden();

    // The tier switch destroys and rebuilds the quadtree at 9x9; near LOD stays active and
    // refines under the Performance build budget (allow a few frames for the new tree to settle).
    await expect(page.locator("#metric-lod")).toContainText("patches", { timeout: 25_000 });
    await page.waitForTimeout(5000);
    await expect(page.locator("#error-banner")).toBeHidden();
    await expectVisibleFrame(page, "performance tier near terrain");
    await capture(page, testInfo, "quality-performance-near");

    await page.locator("#btn-settings").click();
    await expect(page.locator("#controls-dialog")).toBeVisible();
    await page.locator("#quality-tiers [data-quality='2']").click();
    await expect(page.locator("#out-quality")).toContainText("High");
    await page.locator("#controls-dialog .icon-close").click();
    await expect(page.locator("#controls-dialog")).toBeHidden();
    await expect(page.locator("#metric-lod")).toContainText("patches", { timeout: 25_000 });
    await expectVisibleFrame(page, "high tier near terrain restored");

    expect(pageErrors, "uncaught page errors during quality switches").toEqual([]);
  });

  test("gas giant focus keeps the distant sphere and ring/atmosphere path stable", async ({
    page,
  }, testInfo) => {
    const pageErrors: string[] = [];
    page.on("pageerror", (error) => pageErrors.push(error.stack ?? String(error)));

    await boot(page);

    // Open the atlas and warp to Hyperion (gas giant, ringed) on the surface preset.
    await page.locator("#btn-atlas").click();
    const hyperionRow = page.locator(".planet-row[data-sys='0'][data-planet='4']");
    await expect(hyperionRow).toBeVisible();
    await hyperionRow.locator(".atlas-action.primary").click();
    await expect(page.locator("#target-title")).toHaveText("Hyperion", { timeout: 60_000 });
    await expect(page.locator("#cinematic-caption")).toContainText("Free Flight", {
      timeout: 60_000,
    });
    await expect(page.locator("#error-banner")).toBeHidden();
    await expectVisibleFrame(page, "gas giant focus");
    // Gas giants stay on the distant procedural sphere path (no terrain patches).
    await expect(page.locator("#metric-lod")).toHaveText("Orbital / Deep");
    await capture(page, testInfo, "focus-gas-giant");

    expect(pageErrors, "uncaught page errors during gas giant focus").toEqual([]);
  });
});
