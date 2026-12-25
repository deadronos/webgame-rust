import initWasm, { GalaxyEngine } from "../wasm-pkg/galaxy_sim.js";
import { normalizeError } from "../errors.ts";
import {
  decodeCinematicScenes,
  decodeHudMetadata,
  decodeSystemsCatalog,
  decodeTelemetry,
  decodeZoomPresets,
} from "./bridge.ts";
import type {
  HudMetadata,
  QualityTierLevel,
  QualityTierSummary,
  SceneSummary,
  SystemSummary,
  TelemetrySnapshot,
  ZoomPresetLevel,
  ZoomPresetSummary,
} from "./types.ts";
import { hasKeyBit, KeyMaskState, type KeyMaskChange } from "./keyState.ts";
import { hasShortcutModifier, shouldHandleGameKeydown } from "./keyboardScope.ts";
import { PointerTracker } from "./pointerTracker.ts";
import {
  findQualityTierByLevel,
  persistQualityTier,
  resolveInitialQualityTier,
} from "./qualityPreferences.ts";

const CONTEXT_RESTORE_TIMEOUT_MS = 10_000;

/**
 * Single wall-clock frame-delta policy shared with the Rust engine (`MAX_FRAME_DT_SECONDS`).
 * Deltas are clamped to `[0, MAX_FRAME_DT_SECONDS]`; there is intentionally no minimum delta, so
 * pauses/tab suspensions never inject synthetic motion.
 */
export const MAX_FRAME_DT_SECONDS = 0.08;

export interface GalaxyClientOptions {
  readonly canvas: HTMLCanvasElement;
  readonly onTelemetry: (snapshot: TelemetrySnapshot) => void;
  readonly onShortcut: (code: string) => void;
  readonly onError?: (error: Error) => void;
  readonly onContextLost?: () => void;
  readonly onContextRestored?: () => void;
  /** Initial reduced-motion preference applied before the first tick (defaults to false). */
  readonly reduceMotion?: boolean;
}

/**
 * Strongly-typed TypeScript 7 binding wrapper around the Rust/WASM `GalaxyEngine`.
 * Manages WebGL2 canvas sizing, animation loop, pointer/wheel/touch/keyboard input,
 * and throttled telemetry dispatch to the HUD.
 */
export class GalaxyClient {
  private readonly canvas: HTMLCanvasElement;
  private engine: GalaxyEngine | null;
  private readonly onTelemetry: (snapshot: TelemetrySnapshot) => void;
  private readonly onShortcut: (code: string) => void;
  private readonly onError: ((error: Error) => void) | undefined;
  private readonly onContextLost: (() => void) | undefined;
  private readonly onContextRestored: (() => void) | undefined;
  private reduceMotion: boolean;

  private readonly abortController = new AbortController();
  private readonly keyState = new KeyMaskState();
  private readonly pointers = new PointerTracker();

  private rafId = 0;
  private lastTimestamp = 0;
  private lastTelemetryTime = 0;
  private resizeObserver: ResizeObserver | null = null;
  private contextLossTimer: ReturnType<typeof setTimeout> | null = null;
  private disposed = false;
  private contextLost = false;

  // Mirrors of engine-authoritative quality metadata for canvas DPR sizing, persistence, and
  // context-loss recovery. The engine remains authoritative for the active tier/telemetry.
  private qualityMetadata: HudMetadata["quality"];
  private qualityDprCap: number;
  private currentQualityLevel: QualityTierLevel;

  private constructor(
    canvas: HTMLCanvasElement,
    engine: GalaxyEngine,
    options: GalaxyClientOptions,
    metadata: HudMetadata,
    initialQuality: QualityTierSummary,
  ) {
    this.canvas = canvas;
    this.engine = engine;
    this.onTelemetry = options.onTelemetry;
    this.onShortcut = options.onShortcut;
    this.onError = options.onError;
    this.onContextLost = options.onContextLost;
    this.onContextRestored = options.onContextRestored;
    this.reduceMotion = options.reduceMotion ?? false;
    this.qualityMetadata = metadata.quality;
    this.qualityDprCap = initialQuality.dpr_cap;
    this.currentQualityLevel = initialQuality.level;

    try {
      this.engine.set_reduce_motion(this.reduceMotion);
      this.syncCanvasSize();
      this.bindEvents();
    } catch (err: unknown) {
      this.abortController.abort();
      this.resizeObserver?.disconnect();
      this.resizeObserver = null;
      throw err;
    }
  }

  public static async create(options: GalaxyClientOptions): Promise<GalaxyClient> {
    await initWasm();
    const engine = new GalaxyEngine(options.canvas);
    let client: GalaxyClient | null = null;
    try {
      const metadata = decodeHudMetadata(engine.get_hud_metadata());
      // Persisted user tier wins; otherwise coarse-pointer/default capability defaults from metadata.
      const initialQuality = resolveInitialQualityTier(metadata.quality);
      engine.set_quality_tier(initialQuality.level);
      client = new GalaxyClient(options.canvas, engine, options, metadata, initialQuality);
      client.start();
      return client;
    } catch (err: unknown) {
      if (client) {
        client.dispose();
      } else {
        try {
          engine.free();
        } catch (freeErr: unknown) {
          console.error("Aether engine cleanup after startup failure failed:", freeErr);
        }
      }
      throw err;
    }
  }

  public getSystemsCatalog(): readonly SystemSummary[] {
    return decodeSystemsCatalog(this.requireEngine().get_systems_catalog());
  }

  public getCinematicScenes(): readonly SceneSummary[] {
    return decodeCinematicScenes(this.requireEngine().get_cinematic_scenes());
  }

  public getZoomPresets(): readonly ZoomPresetSummary[] {
    return decodeZoomPresets(this.requireEngine().get_zoom_presets());
  }

  public getHudMetadata(): HudMetadata {
    return decodeHudMetadata(this.requireEngine().get_hud_metadata());
  }

  public getTelemetry(): TelemetrySnapshot {
    return decodeTelemetry(this.requireEngine().get_telemetry());
  }

  public startCinematic(sceneId: number): void {
    this.requireEngine().start_cinematic(sceneId);
  }

  public exitCinematic(): void {
    this.requireEngine().exit_cinematic();
  }

  public warpToBody(systemIndex: number, planetIndex: number, destAltRadii: number): void {
    this.requireEngine().warp_to_body(systemIndex, planetIndex, destAltRadii);
  }

  public warpToBodyPreset(systemIndex: number, planetIndex: number, level: ZoomPresetLevel): void {
    this.requireEngine().warp_to_body_preset(systemIndex, planetIndex, level);
  }

  public zoomPreset(level: ZoomPresetLevel): void {
    this.requireEngine().zoom_preset(level);
  }

  public setTimeScale(scale: number): void {
    this.requireEngine().set_time_scale(scale);
  }

  public setPaused(paused: boolean): void {
    this.requireEngine().set_paused(paused);
  }

  public setShowOrbits(show: boolean): void {
    this.requireEngine().set_show_orbits(show);
  }

  public setBloomStrength(strength: number): void {
    this.requireEngine().set_bloom_strength(strength);
  }

  public setReduceMotion(reduce: boolean): void {
    const engine = this.requireEngine();
    engine.set_reduce_motion(reduce);
    this.reduceMotion = reduce;
  }

  public setQualityTier(level: QualityTierLevel): void {
    const engine = this.requireEngine();
    engine.set_quality_tier(level);
    const tier = findQualityTierByLevel(this.qualityMetadata, level);
    if (!tier) return;
    this.currentQualityLevel = tier.level;
    persistQualityTier(this.qualityMetadata, tier.id);
    if (tier.dpr_cap !== this.qualityDprCap) {
      this.qualityDprCap = tier.dpr_cap;
      this.syncCanvasSize();
    }
  }

  public dispose(): void {
    if (this.disposed) return;
    this.disposed = true;

    // Remove/abort every listener and observer first so nothing can call into WASM afterward.
    this.abortController.abort();
    this.stopLoop();
    this.clearContextLossTimer();
    this.resizeObserver?.disconnect();
    this.resizeObserver = null;

    this.releaseAllPointerCaptures();
    this.keyState.clear();

    const engine = this.engine;
    this.engine = null;
    if (engine) {
      try {
        engine.free();
      } catch (err: unknown) {
        console.error("Aether engine cleanup failed:", err);
      }
    }
  }

  private start(): void {
    if (this.disposed || this.contextLost) return;
    this.lastTimestamp = performance.now();

    const step = (now: number): void => {
      this.rafId = 0;
      if (this.disposed || this.contextLost) return;

      const elapsedSeconds = (now - this.lastTimestamp) / 1000;
      const wallDt = Number.isFinite(elapsedSeconds)
        ? Math.min(Math.max(elapsedSeconds, 0), MAX_FRAME_DT_SECONDS)
        : 0;
      this.lastTimestamp = now;

      try {
        const engine = this.requireEngine();
        // Rust derives the monotonic simulation delta (pause/time-scale aware) from this clamped wall delta.
        engine.tick(wallDt);

        if (now - this.lastTelemetryTime >= 110) {
          this.lastTelemetryTime = now;
          this.onTelemetry(decodeTelemetry(engine.get_telemetry()));
        }
      } catch (err: unknown) {
        this.handleRuntimeError(err);
        return;
      }

      if (this.disposed || this.contextLost) return;
      this.rafId = requestAnimationFrame(step);
    };

    this.rafId = requestAnimationFrame(step);
  }

  private stopLoop(): void {
    if (this.rafId !== 0) {
      cancelAnimationFrame(this.rafId);
      this.rafId = 0;
    }
  }

  private clearContextLossTimer(): void {
    if (this.contextLossTimer !== null) {
      clearTimeout(this.contextLossTimer);
      this.contextLossTimer = null;
    }
  }

  private scheduleContextRestoreFailure(): void {
    this.clearContextLossTimer();
    this.contextLossTimer = setTimeout(() => {
      this.contextLossTimer = null;
      if (this.disposed || !this.contextLost) return;
      this.reportError(new Error("WebGL context could not be restored after loss"));
      this.dispose();
    }, CONTEXT_RESTORE_TIMEOUT_MS);
  }

  private requireEngine(): GalaxyEngine {
    if (this.disposed || this.engine === null) {
      throw new Error("GalaxyClient is no longer active");
    }
    return this.engine;
  }

  private canAcceptInput(): boolean {
    return !this.disposed && !this.contextLost && this.engine !== null;
  }

  private runInput(action: (engine: GalaxyEngine) => void): void {
    if (!this.canAcceptInput()) return;
    const engine = this.engine;
    if (!engine) return;
    try {
      action(engine);
    } catch (err: unknown) {
      this.handleRuntimeError(err);
    }
  }

  private applyKeyChanges(changes: readonly KeyMaskChange[]): void {
    if (changes.length === 0 || this.disposed) return;
    const engine = this.engine;
    if (!engine) return;
    try {
      for (const change of changes) {
        engine.set_key_bit(change.bit, change.down);
      }
    } catch (err: unknown) {
      this.handleRuntimeError(err);
    }
  }

  private clearPressedKeys(): void {
    this.applyKeyChanges(this.keyState.clear());
  }

  private releaseAllPointerCaptures(): void {
    const pointerIds = this.pointers.clear();
    for (const pointerId of pointerIds) {
      this.releasePointerCaptureSafely(pointerId);
    }
  }

  private clearInputState(): void {
    this.clearPressedKeys();
    this.releaseAllPointerCaptures();
  }

  private releasePointerCaptureSafely(pointerId: number): void {
    try {
      if (this.canvas.hasPointerCapture(pointerId)) {
        this.canvas.releasePointerCapture(pointerId);
      }
    } catch {
      // Capture may already have been released by the browser.
    }
  }

  private handleRuntimeError(err: unknown): void {
    if (this.disposed) return;
    this.stopLoop();
    this.reportError(normalizeError(err));
    this.dispose();
  }

  private reportError(error: Error): void {
    console.error("Aether runtime error:", error);
    if (!this.onError) return;
    try {
      this.onError(error);
    } catch (callbackError: unknown) {
      console.error("Aether error callback failed:", callbackError);
    }
  }

  private notifyLifecycle(callback: (() => void) | undefined, label: string): void {
    if (!callback) return;
    try {
      callback();
    } catch (err: unknown) {
      console.error(`Aether ${label} callback failed:`, err);
    }
  }

  private syncCanvasSize(): void {
    const dpr = Math.min(window.devicePixelRatio || 1, this.qualityDprCap);
    const width = Math.max(2, Math.floor(this.canvas.clientWidth * dpr));
    const height = Math.max(2, Math.floor(this.canvas.clientHeight * dpr));
    if (this.canvas.width !== width || this.canvas.height !== height) {
      this.canvas.width = width;
      this.canvas.height = height;
    }
    this.requireEngine().resize(width, height);
  }

  private bindEvents(): void {
    const { signal } = this.abortController;

    this.resizeObserver = new ResizeObserver(() => {
      if (this.disposed || this.contextLost) return;
      try {
        this.syncCanvasSize();
      } catch (err: unknown) {
        this.handleRuntimeError(err);
      }
    });
    this.resizeObserver.observe(this.canvas);

    this.canvas.addEventListener(
      "contextmenu",
      (event) => {
        event.preventDefault();
      },
      { signal },
    );

    this.canvas.addEventListener("pointerdown", this.handlePointerDown, { signal });
    this.canvas.addEventListener("pointermove", this.handlePointerMove, { signal });
    this.canvas.addEventListener("pointerup", this.handlePointerUp, { signal });
    this.canvas.addEventListener("pointercancel", this.handlePointerCancel, { signal });
    this.canvas.addEventListener("lostpointercapture", this.handleLostPointerCapture, { signal });
    this.canvas.addEventListener("wheel", this.handleWheel, { passive: false, signal });
    this.canvas.addEventListener("webglcontextlost", this.handleContextLost, { signal });
    this.canvas.addEventListener("webglcontextrestored", this.handleContextRestored, { signal });

    window.addEventListener("keydown", this.handleKeyDown, { signal });
    window.addEventListener("keyup", this.handleKeyUp, { signal });
    window.addEventListener("blur", this.handleWindowBlur, { signal });
    document.addEventListener("visibilitychange", this.handleVisibilityChange, { signal });
  }

  private readonly handlePointerDown = (event: PointerEvent): void => {
    if (!this.canAcceptInput()) return;
    try {
      this.canvas.setPointerCapture(event.pointerId);
    } catch {
      // Pointer capture is best-effort; pointer events still work while over the canvas.
    }
    this.pointers.down(event.pointerId, event.clientX, event.clientY, event.button);
  };

  private readonly handlePointerMove = (event: PointerEvent): void => {
    if (!this.canAcceptInput()) return;
    const result = this.pointers.move(
      event.pointerId,
      event.clientX,
      event.clientY,
      event.shiftKey,
      event.buttons,
    );
    if (!result) return;

    this.runInput((engine) => {
      if (result.kind === "drag") {
        engine.pointer_drag(result.dx, result.dy, result.tilt);
      } else {
        engine.wheel_zoom(result.delta * 4.2);
      }
    });
  };

  private readonly handlePointerUp = (event: PointerEvent): void => {
    this.pointers.up(event.pointerId);
    this.releasePointerCaptureSafely(event.pointerId);
  };

  private readonly handlePointerCancel = (event: PointerEvent): void => {
    this.pointers.up(event.pointerId);
    this.releasePointerCaptureSafely(event.pointerId);
    this.clearPressedKeys();
  };

  private readonly handleLostPointerCapture = (event: PointerEvent): void => {
    this.pointers.up(event.pointerId);
  };

  private readonly handleWheel = (event: WheelEvent): void => {
    event.preventDefault();
    if (!this.canAcceptInput()) return;
    const scale = event.deltaMode === 1 ? 32 : event.deltaMode === 2 ? 400 : 1;
    this.runInput((engine) => {
      engine.wheel_zoom(event.deltaY * scale);
    });
  };

  private readonly handleKeyDown = (event: KeyboardEvent): void => {
    if (!this.canAcceptInput()) return;
    if (!shouldHandleGameKeydown(event, document)) return;

    if (hasKeyBit(event.code)) {
      if (event.repeat) return;
      this.applyKeyChanges(this.keyState.press(event.code));
      return;
    }

    if (event.repeat) return;
    if (hasShortcutModifier(event)) return;

    try {
      this.onShortcut(event.code);
    } catch (err: unknown) {
      this.handleRuntimeError(err);
    }
  };

  private readonly handleKeyUp = (event: KeyboardEvent): void => {
    if (!hasKeyBit(event.code)) return;
    this.applyKeyChanges(this.keyState.release(event.code));
  };

  private readonly handleWindowBlur = (): void => {
    this.clearInputState();
  };

  private readonly handleVisibilityChange = (): void => {
    // Reset the wall-clock anchor on both hide/show so returning from a suspended tab never
    // feeds a huge elapsed gap into the frame loop (and never adds a minimum delta either).
    this.lastTimestamp = performance.now();
    if (document.visibilityState === "hidden" || document.hidden) {
      this.clearInputState();
    }
  };

  private readonly handleContextLost = (event: Event): void => {
    if (this.disposed) return;
    event.preventDefault();
    if (this.contextLost) return;
    this.contextLost = true;
    this.stopLoop();
    this.clearInputState();
    this.scheduleContextRestoreFailure();
    this.notifyLifecycle(this.onContextLost, "context lost");
  };

  private readonly handleContextRestored = (): void => {
    if (this.disposed || !this.contextLost) return;
    this.clearContextLossTimer();

    const oldEngine = this.engine;
    this.engine = null;
    if (oldEngine) {
      try {
        oldEngine.free();
      } catch (err: unknown) {
        console.warn("Aether: failed to free engine after WebGL context loss:", err);
      }
    }

    if (this.disposed) return;

    let restoredEngine: GalaxyEngine | null = null;
    try {
      restoredEngine = new GalaxyEngine(this.canvas);
      if (this.disposed) {
        restoredEngine.free();
        return;
      }
      const metadata = decodeHudMetadata(restoredEngine.get_hud_metadata());
      const restoredTier =
        findQualityTierByLevel(metadata.quality, this.currentQualityLevel) ??
        resolveInitialQualityTier(metadata.quality);
      restoredEngine.set_quality_tier(restoredTier.level);
      this.qualityMetadata = metadata.quality;
      this.currentQualityLevel = restoredTier.level;
      this.qualityDprCap = restoredTier.dpr_cap;
      this.engine = restoredEngine;
      restoredEngine = null;
      this.engine.set_reduce_motion(this.reduceMotion);
      this.syncCanvasSize();
      this.contextLost = false;
      this.lastTelemetryTime = 0;
      this.start();
      this.notifyLifecycle(this.onContextRestored, "context restored");
    } catch (err: unknown) {
      if (restoredEngine) {
        try {
          restoredEngine.free();
        } catch (freeErr: unknown) {
          console.warn("Aether: failed to free restored engine after init error:", freeErr);
        }
      }
      const error = normalizeError(err);
      this.contextLost = true;
      this.reportError(new Error(`Unable to restore WebGL context: ${error.message}`));
      this.dispose();
    }
  };
}
