import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

async function openApp(page: Page): Promise<void> {
  await page.goto("/", { waitUntil: "domcontentloaded" });
  await expect(page.locator("#error-banner")).toBeHidden();
  await expect(page.locator("#metric-altitude")).not.toHaveText("—", { timeout: 15_000 });
  await expect(page.locator(".scene-card")).toHaveCount(7);
}

async function expectNoHorizontalOverflow(page: Page): Promise<void> {
  const metrics = await page.evaluate(() => ({
    scrollWidth: document.documentElement.scrollWidth,
    innerWidth: window.innerWidth,
    bodyScrollWidth: document.body.scrollWidth,
  }));
  expect(metrics.scrollWidth, "document should not overflow horizontally").toBeLessThanOrEqual(
    metrics.innerWidth + 1,
  );
  expect(metrics.bodyScrollWidth, "body should not overflow horizontally").toBeLessThanOrEqual(
    metrics.innerWidth + 1,
  );
}

interface LayoutMetrics {
  telemetry: { top: number; bottom: number; left: number; right: number } | null;
  dock: { top: number; bottom: number; left: number; right: number } | null;
  toolbar: { top: number; bottom: number; left: number; right: number } | null;
  viewportWidth: number;
  viewportHeight: number;
}

function readLayoutInPage(): LayoutMetrics {
  const telemetryBox = document
    .querySelector<HTMLElement>(".telemetry-panel")
    ?.getBoundingClientRect();
  const dockBox = document.querySelector<HTMLElement>(".bottom-dock")?.getBoundingClientRect();
  const toolbarBox = document
    .querySelector<HTMLElement>("#flight-toolbar")
    ?.getBoundingClientRect();
  return {
    telemetry: telemetryBox
      ? {
          top: telemetryBox.top,
          bottom: telemetryBox.bottom,
          left: telemetryBox.left,
          right: telemetryBox.right,
        }
      : null,
    dock: dockBox
      ? { top: dockBox.top, bottom: dockBox.bottom, left: dockBox.left, right: dockBox.right }
      : null,
    toolbar: toolbarBox
      ? {
          top: toolbarBox.top,
          bottom: toolbarBox.bottom,
          left: toolbarBox.left,
          right: toolbarBox.right,
        }
      : null,
    viewportWidth: window.innerWidth,
    viewportHeight: window.innerHeight,
  };
}

async function readLayout(page: Page): Promise<LayoutMetrics> {
  return await page.evaluate(readLayoutInPage);
}

function summarizeViolations(
  violations: { id: string; nodes: { target: unknown[] }[] }[],
): { id: string; nodes: unknown[][] }[] {
  return violations.map((violation) => ({
    id: violation.id,
    nodes: violation.nodes.map((node) => node.target),
  }));
}

function expectWithinViewport(
  box: { top: number; bottom: number; left: number; right: number } | null,
  width: number,
  height: number,
  label: string,
): void {
  expect(box, `${label} should exist`).not.toBeNull();
  if (!box) return;
  expect(box.left, `${label} left`).toBeGreaterThanOrEqual(-1);
  expect(box.right, `${label} right`).toBeLessThanOrEqual(width + 1);
  expect(box.top, `${label} top`).toBeGreaterThanOrEqual(-1);
  expect(box.bottom, `${label} bottom`).toBeLessThanOrEqual(height + 1);
}

test("supports keyboard-only flight, focus recovery, and modal/popover focus", async ({ page }) => {
  await openApp(page);

  const canvas = page.locator("#galaxy-canvas");
  await expect(canvas).toHaveAttribute("tabindex", "0");
  await expect(canvas).toHaveAttribute("role", "application");
  await expect(canvas).toHaveAttribute("aria-describedby", "canvas-instructions");
  expect(await canvas.evaluate((element) => element.textContent)).toContain("Use W, A, S, D");
  await expect(page.locator("#canvas-instructions")).toContainText("Flight controls");
  await expect(page.locator("#a11y-status")).toHaveAttribute("role", "status");
  await expect(page.locator("#a11y-status")).toHaveAttribute("aria-live", "polite");
  await expect(page.locator("#cinematic-caption")).toHaveAttribute("aria-live", "off");
  await expect(page.locator("#scale-track")).toHaveAttribute("role", "progressbar");
  expect(Number(await page.locator("#scale-track").getAttribute("aria-valuenow"))).toBeGreaterThan(
    0,
  );

  // First Tab lands on the canvas with a visible focus affordance.
  await page.keyboard.press("Tab");
  await expect(canvas).toBeFocused();
  const outlineStyle = await canvas.evaluate((element) => getComputedStyle(element).outlineStyle);
  expect(outlineStyle).not.toBe("none");

  // Movement keys do not hijack a focused control, and Space activates the button once.
  await page.locator("#btn-pause").focus();
  await page.keyboard.press("w");
  await page.waitForTimeout(250);
  await expect(page.locator("#btn-cinematic")).toHaveAttribute("aria-pressed", "true");

  await page.keyboard.press("Space");
  await expect(page.locator("#btn-pause")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator("#btn-pause")).toHaveText("Resume");
  await page.keyboard.press("Space");
  await expect(page.locator("#btn-pause")).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator("#btn-pause")).toHaveText("Pause");

  // Canvas focus receives flight keys and switches to manual flight.
  await canvas.focus();
  await page.keyboard.down("w");
  await page.waitForTimeout(250);
  await page.keyboard.up("w");
  await expect(page.locator("#btn-cinematic")).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator("#cinematic-caption")).toContainText("Free Flight");

  // HUD hide/show moves focus to the restore chip and returns it to the originating control.
  await page.locator("#btn-orbits").focus();
  await page.keyboard.press("h");
  await expect(page.locator("#hud-root")).toBeHidden();
  await expect(page.locator("#hud-root")).toHaveAttribute("inert", "");
  await expect(page.locator("#hud-root")).toHaveAttribute("aria-hidden", "true");
  await expect(page.locator("#hud-restore-btn")).toBeVisible();
  await expect(page.locator("#hud-restore-btn")).toBeFocused();
  const focusAfterHiddenAttempt = await page.evaluate(() => {
    document.getElementById("btn-pause")?.focus();
    return document.activeElement?.id ?? "";
  });
  expect(focusAfterHiddenAttempt).not.toBe("btn-pause");

  await page.keyboard.press("h");
  await expect(page.locator("#hud-root")).toBeVisible();
  await expect(page.locator("#hud-root")).not.toHaveAttribute("inert");
  await expect(page.locator("#hud-root")).not.toHaveAttribute("aria-hidden");
  await expect(page.locator("#hud-restore-btn")).toBeHidden();
  await expect(page.locator("#btn-orbits")).toBeFocused();

  // Atlas popover focuses inside, closes with Escape, and returns focus to its trigger.
  await page.locator("#btn-atlas").focus();
  await page.keyboard.press("Enter");
  await expect(page.locator("#atlas-popover")).toBeVisible();
  await expect
    .poll(() =>
      page.evaluate(
        () => document.querySelector("#atlas-popover")?.contains(document.activeElement) ?? false,
      ),
    )
    .toBe(true);
  await page.keyboard.press("Escape");
  await expect(page.locator("#atlas-popover")).toBeHidden();
  await expect(page.locator("#btn-atlas")).toBeFocused();

  // Planet action closes the popover and restores focus to the opener.
  await page.locator("#btn-atlas").click();
  await expect(page.locator("#atlas-popover")).toBeVisible();
  await page.locator('.planet-row[data-sys="0"][data-planet="1"] .atlas-action.primary').click();
  await expect(page.locator("#atlas-popover")).toBeHidden();
  await expect(page.locator("#btn-atlas")).toBeFocused();

  // Scene card closes the scenes popover and restores focus to its trigger.
  await page.locator("#btn-scenes").click();
  await expect(page.locator("#cinema-popover")).toBeVisible();
  await expect
    .poll(() =>
      page.evaluate(
        () => document.querySelector("#cinema-popover")?.contains(document.activeElement) ?? false,
      ),
    )
    .toBe(true);
  await page.locator('.scene-card[data-scene-id="1"]').click();
  await expect(page.locator("#cinema-popover")).toBeHidden();
  await expect(page.locator("#btn-scenes")).toBeFocused();

  // Controls dialog traps focus, ignores flight shortcuts over its slider, and restores focus.
  await page.locator("#btn-settings").focus();
  await page.keyboard.press("Enter");
  await expect(page.locator("#controls-dialog")).toBeVisible();
  await expect
    .poll(() =>
      page.evaluate(
        () => document.querySelector("#controls-dialog")?.contains(document.activeElement) ?? false,
      ),
    )
    .toBe(true);
  await page.locator("#slider-timescale").focus();
  const orbitsBefore = await page.locator("#btn-orbits").getAttribute("aria-pressed");
  await page.keyboard.press("o");
  await page.waitForTimeout(200);
  await expect(page.locator("#btn-orbits")).toHaveAttribute("aria-pressed", orbitsBefore ?? "true");
  await page.locator("#controls-dialog .icon-close").click();
  await expect(page.locator("#controls-dialog")).toBeHidden();
  await expect(page.locator("#btn-settings")).toBeFocused();
});

test("passes an automated axe accessibility scan in default, dialog, and popover states", async ({
  page,
}) => {
  await openApp(page);

  const initial = await new AxeBuilder({ page }).analyze();
  expect(summarizeViolations(initial.violations)).toEqual([]);

  await page.locator("#btn-settings").click();
  await expect(page.locator("#controls-dialog")).toBeVisible();
  const withDialog = await new AxeBuilder({ page }).analyze();
  expect(summarizeViolations(withDialog.violations)).toEqual([]);
  await page.locator("#controls-dialog .icon-close").click();
  await expect(page.locator("#controls-dialog")).toBeHidden();

  await page.locator("#btn-atlas").click();
  await expect(page.locator("#atlas-popover")).toBeVisible();
  const withAtlas = await new AxeBuilder({ page }).analyze();
  expect(summarizeViolations(withAtlas.violations)).toEqual([]);
});

test("honors prefers-reduced-motion at startup and persists reduce camera motion", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await openApp(page);

  // Startup is calm manual flight rather than the continuous Grand Odyssey flyover.
  await expect(page.locator("#btn-cinematic")).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator("#cinematic-caption")).toContainText("Free Flight");
  await expect(page.locator("html")).toHaveAttribute("data-reduce-motion", "true");

  await page.locator("#btn-settings").click();
  const checkbox = page.locator("#toggle-reduce-motion");
  await expect(checkbox).toBeChecked();
  await checkbox.uncheck();
  await expect(page.locator("#a11y-status")).toHaveText("Full camera motion enabled");
  await expect(page.locator("html")).toHaveAttribute("data-reduce-motion", "false");
  await expect(page.locator("#toggle-reduce-motion")).not.toBeChecked();
  await page.locator("#controls-dialog .icon-close").click();

  // An explicit stored "false" overrides the system reduced-motion preference on reload.
  await page.reload({ waitUntil: "domcontentloaded" });
  await expect(page.locator("#metric-altitude")).not.toHaveText("—", { timeout: 15_000 });
  await expect(page.locator("#btn-cinematic")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator("html")).toHaveAttribute("data-reduce-motion", "false");

  // Enabling the in-product setting persists across reload even without a system preference.
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.locator("#btn-settings").click();
  await page.locator("#toggle-reduce-motion").check();
  await expect(page.locator("#a11y-status")).toHaveText("Camera motion reduced");
  await page.locator("#controls-dialog .icon-close").click();

  await page.reload({ waitUntil: "domcontentloaded" });
  await expect(page.locator("#metric-altitude")).not.toHaveText("—", { timeout: 15_000 });
  await expect(page.locator("#btn-cinematic")).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator("#cinematic-caption")).toContainText("Free Flight");
  await expect(page.locator("html")).toHaveAttribute("data-reduce-motion", "true");

  await page.locator("#btn-settings").click();
  await expect(page.locator("#toggle-reduce-motion")).toBeChecked();
  await page.locator("#controls-dialog .icon-close").click();

  // Scene launches under reduced motion still settle into a calm manual view.
  await page.locator("#btn-next-scene").click();
  await expect(page.locator("#btn-cinematic")).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator("#cinematic-caption")).toContainText("Free Flight");
});

test("keeps HUD reachable without overlap at 320px portrait, landscape phone, and 200% text zoom", async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 568 });
  await openApp(page);
  await expectNoHorizontalOverflow(page);

  // The decorative scale gauge is hidden on narrow screens, but zoom navigation stays reachable.
  await expect(page.locator(".scale-panel")).toBeHidden();
  await expect(page.locator("#toolbar-zoom-presets [data-zoom]")).toHaveCount(4);
  expect(await page.locator("#toolbar-zoom-presets [data-zoom]:visible").count()).toBe(4);

  let layout = await readLayout(page);
  expectWithinViewport(layout.telemetry, 320, 568, "portrait telemetry");
  expectWithinViewport(layout.dock, 320, 568, "portrait bottom dock");
  expectWithinViewport(layout.toolbar, 320, 568, "portrait toolbar");
  expect(layout.telemetry!.bottom).toBeLessThanOrEqual(layout.dock!.top + 1);

  await page.locator("#btn-hide-hud").click();
  await expect(page.locator("#hud-restore-btn")).toBeVisible();
  const restoreBox = await page.locator("#hud-restore-btn").boundingBox();
  expect(restoreBox).not.toBeNull();
  if (restoreBox) {
    expect(restoreBox.x).toBeGreaterThanOrEqual(0);
    expect(restoreBox.y).toBeGreaterThanOrEqual(0);
    expect(restoreBox.x + restoreBox.width).toBeLessThanOrEqual(321);
    expect(restoreBox.y + restoreBox.height).toBeLessThanOrEqual(569);
  }
  await page.locator("#hud-restore-btn").click();
  await expect(page.locator("#hud-root")).toBeVisible();

  // Landscape phone: compact layout still avoids top-panel/dock overlap and horizontal scroll.
  await page.setViewportSize({ width: 568, height: 320 });
  await page.waitForTimeout(150);
  await expectNoHorizontalOverflow(page);
  await expect(page.locator(".scale-panel")).toBeHidden();
  layout = await readLayout(page);
  expectWithinViewport(layout.telemetry, 568, 320, "landscape telemetry");
  expectWithinViewport(layout.dock, 568, 320, "landscape bottom dock");
  expectWithinViewport(layout.toolbar, 568, 320, "landscape toolbar");
  expect(layout.telemetry!.bottom).toBeLessThanOrEqual(layout.dock!.top + 1);

  // 200% text zoom on a desktop viewport: readable text remains inside the viewport without
  // overlapping panels; the HUD layer can scroll internally when needed.
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.evaluate(() => {
    document.documentElement.style.fontSize = "200%";
  });
  await page.waitForTimeout(150);
  await expectNoHorizontalOverflow(page);
  layout = await readLayout(page);
  expectWithinViewport(layout.telemetry, 1280, 720, "zoomed telemetry");
  expectWithinViewport(layout.dock, 1280, 720, "zoomed bottom dock");
  expectWithinViewport(layout.toolbar, 1280, 720, "zoomed toolbar");
  expect(layout.telemetry!.bottom).toBeLessThanOrEqual(layout.dock!.top + 1);
});
