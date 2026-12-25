# Accessibility Policy

AETHER's HUD is a glass flight deck layered over a bright, moving WebGL scene. The policies below
keep it readable, operable, and calm across input methods and browser preferences.

## Readability and contrast

- **Text size floor:** interface labels, tags, descriptions, metrics, and toolbar text use a
  minimum of `0.8rem` at the default root size, with all HUD typography in `rem` so browser text
  zoom and 200% page zoom remain proportional.
- **Glass over dynamic scene:** panels use a darkened, high-opacity tint (`--panel-bg`) and brighter
  text tokens (`--text-secondary`, `--text-muted`) so body and state text keeps WCAG AA contrast even
  over a bright frame. The palette tokens live at the top of `src/styles.css`.
- **Preference fallbacks:**
  - `@media (prefers-reduced-transparency: reduce)` and browsers without `backdrop-filter` use
    opaque solid panel backgrounds with no blur.
  - `@media (prefers-contrast: more)` switches to opaque near-black panels, brighter borders/text,
    and stronger active-state outlines.
  - `@media (forced-colors: active)` maps panel, focus, and active state colors to system colors.
- **Color-independent state:** pressed toolbar buttons, active scene cards, render-quality tier
  buttons, and the current planet row show a visible checkmark/active styling in addition to
  color/border/background changes, and expose semantic state through `aria-pressed` or
  `aria-current`. The scale gauge is also a `role="progressbar"` with
  `aria-valuenow`/`aria-valuetext` updated from telemetry. The Controls dialog's quality tiers are
  a metadata-driven `role="group"` labelled by **Render Quality**; live render-scale/adaptive
  status updates in plain text (not a live region) so per-frame telemetry never spams screen
  readers, while clicking a tier announces its selection through `#a11y-status`.

## Fonts

The UI fonts (**Inter**, **Space Grotesk**, **JetBrains Mono**) are self-hosted Latin subsets from
the `@fontsource/*` packages and bundled by Vite with hashed local assets and `font-display: swap`.
`index.html` makes no external font requests, so rendering never blocks on a third-party network
and offline/deployed builds keep stable metrics; every font stack ends in system `sans-serif` or
`monospace` fallbacks.

## Reduced motion

- **System preference at startup:** `src/main.ts` resolves a saved preference first, then
  `window.matchMedia("(prefers-reduced-motion: reduce)")`, and passes the result to
  `GalaxyClient.create({ reduceMotion })`. The client applies `set_reduce_motion` before the first
  animation frame, so reduced-motion users start in a calm manual viewpoint instead of the
  continuous `GrandOdyssey` flyover.
- **In-product setting:** the Controls dialog exposes **Reduce camera motion**. Toggling it writes
  `aether.reduce-motion` (`"true"`/`"false"`) to local storage and calls the engine setter. The
  engine remains authoritative: `TelemetrySnapshot.reduce_motion` drives the checkbox and
  `html[data-reduce-motion]`; a stored explicit choice wins over later system media changes.
- **Engine behavior:** `GalaxyEngine.set_reduce_motion` immediately takes manual authority from the
  exact captured cinematic/warp pose through the same deterministic manual-handoff blend used by
  every takeover (no one-frame jump and no continuous flyover). Starting a scene under reduced
  motion skips the flyover and its entry transfer, lands on the scene's opening composition, then
  settles through that handoff blend into static manual flight. Manual auto-horizon tilt is
  disabled in reduced-motion mode while explicit flight input still works.
- **Decorative CSS:** transitions/animations are suppressed for both
  `prefers-reduced-motion: reduce` and `html[data-reduce-motion="true"]`.

## Focus and keyboard operation

- **Canvas/flight controls:** the canvas is focusable (`tabindex="0"`, `role="application"`), has a
  visible high-contrast focus ring, references `#canvas-instructions` via `aria-describedby`, and
  includes fallback instructions as canvas text. The instructions describe keyboard, pointer, zoom,
  and HUD controls.
- **HUD hide/show:** hiding the HUD marks `#hud-root` `hidden`, `inert`, and `aria-hidden="true"`,
  moves focus to `#hud-restore-btn`, and remembers the originating HUD control. Showing the HUD
  removes inert/hidden state and restores focus to that control (or **Hide HUD** when the HUD was
  hidden from the canvas).
- **Overlays:** opening the Atlas/Scenes popovers or Controls dialog moves focus inside; closing
  via Escape, close buttons, or a planet/scene action returns focus to the trigger. The modal
  dialog uses native modal focus containment.
- **Shortcut scoping:** editable fields, open dialogs/popovers, and conflicting focused-control
  keys (Space/Enter, arrows/navigation, editing keys, and WASD/QE flight keys) never trigger global
  shortcuts. Non-conflicting command letters such as `H` remain usable on focused buttons so the
  restore-chip hint works naturally.
- **Live announcements:** `#a11y-status` is a polite atomic `role="status"` region with duplicate
  and empty messages ignored. The visible cinematic caption is not a live region, preventing noisy
  per-scene/per-frame announcements.

## Responsive and safe-area layout

- The HUD layer and fixed restore chip use `env(safe-area-inset-*)` padding/offsets for notches and
  gesture bars.
- At `max-width: 720px` the full scale gauge is hidden, while the toolbar keeps the duplicate
  Surface/Orbit/System/Galaxy zoom-preset navigation accessible. The telemetry panel and bottom
  dock reflow and wrap; short landscape viewports compact further so panels do not overlap.
- The HUD layer can scroll vertically when text is enlarged (for example 200% text zoom), and
  long metrics may wrap instead of overflowing horizontally.

## Automated checks

- `tests/unit/hud.test.ts`, `keyboardScope.test.ts`, and `preferences.test.ts` cover focus
  transfer/inert state, overlay focus return, persisted motion preference resolution, shortcut
  scoping, and metadata/telemetry-driven controls including quality tier buttons.
- `tests/e2e/accessibility.spec.ts` covers keyboard-only flight/focus, reduced-motion startup and
  persistence, 320px portrait/landscape layouts, 200% text zoom, and automated `@axe-core/playwright`
  scans of the default HUD, Controls dialog (including the quality tier group), and Atlas popover;
  `tests/e2e/smoke.spec.ts` also covers quality tier switching and reload persistence.
