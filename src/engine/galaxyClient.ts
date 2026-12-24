import initWasm, { GalaxyEngine } from "../wasm-pkg/galaxy_sim.js";
import type { SceneSummary, SystemSummary, TelemetrySnapshot, ZoomPreset } from "./types.ts";

const KEY_BITS: Readonly<Record<string, number>> = {
  KeyW: 1,
  ArrowUp: 1,
  KeyS: 2,
  ArrowDown: 2,
  KeyA: 4,
  ArrowLeft: 4,
  KeyD: 8,
  ArrowRight: 8,
  KeyQ: 16,
  KeyE: 32,
  ShiftLeft: 64,
  ShiftRight: 64,
};

export interface GalaxyClientOptions {
  readonly canvas: HTMLCanvasElement;
  readonly onTelemetry: (snapshot: TelemetrySnapshot) => void;
  readonly onShortcut: (code: string) => void;
}

/**
 * Strongly-typed TypeScript 7 binding wrapper around the Rust/WASM `GalaxyEngine`.
 * Manages WebGL2 canvas sizing, animation loop, pointer/wheel/touch/keyboard input,
 * and throttled telemetry dispatch to the HUD.
 */
export class GalaxyClient {
  private readonly canvas: HTMLCanvasElement;
  private readonly engine: GalaxyEngine;
  private readonly onTelemetry: (snapshot: TelemetrySnapshot) => void;
  private readonly onShortcut: (code: string) => void;

  private rafId = 0;
  private lastTimestamp = 0;
  private lastTelemetryTime = 0;
  private resizeObserver: ResizeObserver | null = null;
  private activePointers = new Map<number, { x: number; y: number }>();
  private pinchDistance = 0;
  private dragButton = 0;
  private disposed = false;

  private constructor(
    canvas: HTMLCanvasElement,
    engine: GalaxyEngine,
    onTelemetry: (snapshot: TelemetrySnapshot) => void,
    onShortcut: (code: string) => void,
  ) {
    this.canvas = canvas;
    this.engine = engine;
    this.onTelemetry = onTelemetry;
    this.onShortcut = onShortcut;
    this.syncCanvasSize();
    this.bindEvents();
  }

  public static async create(options: GalaxyClientOptions): Promise<GalaxyClient> {
    await initWasm();
    const engine = new GalaxyEngine(options.canvas);
    const client = new GalaxyClient(
      options.canvas,
      engine,
      options.onTelemetry,
      options.onShortcut,
    );
    client.start();
    return client;
  }

  public getSystemsCatalog(): readonly SystemSummary[] {
    return this.engine.get_systems_catalog() as readonly SystemSummary[];
  }

  public getCinematicScenes(): readonly SceneSummary[] {
    return this.engine.get_cinematic_scenes() as readonly SceneSummary[];
  }

  public getTelemetry(): TelemetrySnapshot {
    return this.engine.get_telemetry() as TelemetrySnapshot;
  }

  public startCinematic(sceneId: number): void {
    this.engine.start_cinematic(sceneId);
  }

  public exitCinematic(): void {
    this.engine.exit_cinematic();
  }

  public warpToBody(systemIndex: number, planetIndex: number, destAltRadii: number): void {
    this.engine.warp_to_body(systemIndex, planetIndex, destAltRadii);
  }

  public zoomPreset(level: ZoomPreset): void {
    this.engine.zoom_preset(level);
  }

  public setTimeScale(scale: number): void {
    this.engine.set_time_scale(scale);
  }

  public setPaused(paused: boolean): void {
    this.engine.set_paused(paused);
  }

  public setShowOrbits(show: boolean): void {
    this.engine.set_show_orbits(show);
  }

  public setBloomStrength(strength: number): void {
    this.engine.set_bloom_strength(strength);
  }

  public dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    cancelAnimationFrame(this.rafId);
    this.resizeObserver?.disconnect();
    window.removeEventListener("keydown", this.handleKeyDown);
    window.removeEventListener("keyup", this.handleKeyUp);
    this.engine.free();
  }

  private start(): void {
    this.lastTimestamp = performance.now();
    const step = (now: number): void => {
      if (this.disposed) return;
      const dt = Math.min((now - this.lastTimestamp) / 1000, 0.08);
      this.lastTimestamp = now;

      this.engine.tick(dt);

      if (now - this.lastTelemetryTime >= 110) {
        this.lastTelemetryTime = now;
        this.onTelemetry(this.getTelemetry());
      }
      this.rafId = requestAnimationFrame(step);
    };
    this.rafId = requestAnimationFrame(step);
  }

  private syncCanvasSize(): void {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const width = Math.max(2, Math.floor(this.canvas.clientWidth * dpr));
    const height = Math.max(2, Math.floor(this.canvas.clientHeight * dpr));
    if (this.canvas.width !== width || this.canvas.height !== height) {
      this.canvas.width = width;
      this.canvas.height = height;
    }
    this.engine.resize(width, height);
  }

  private bindEvents(): void {
    this.resizeObserver = new ResizeObserver(() => {
      this.syncCanvasSize();
    });
    this.resizeObserver.observe(this.canvas);

    this.canvas.addEventListener("contextmenu", (event) => {
      event.preventDefault();
    });

    this.canvas.addEventListener("pointerdown", (event) => {
      this.canvas.setPointerCapture(event.pointerId);
      this.activePointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
      this.dragButton = event.button;
      if (this.activePointers.size === 2) {
        this.pinchDistance = this.computePinchDistance();
      }
    });

    this.canvas.addEventListener("pointermove", (event) => {
      const prev = this.activePointers.get(event.pointerId);
      if (!prev) return;
      const dx = event.clientX - prev.x;
      const dy = event.clientY - prev.y;
      prev.x = event.clientX;
      prev.y = event.clientY;

      if (this.activePointers.size === 1) {
        const rightBtn = this.dragButton === 2 || event.buttons === 2 || event.shiftKey;
        this.engine.pointer_drag(dx, dy, rightBtn);
      } else if (this.activePointers.size === 2) {
        const nextDist = this.computePinchDistance();
        const delta = this.pinchDistance - nextDist;
        this.pinchDistance = nextDist;
        this.engine.wheel_zoom(delta * 4.2);
      }
    });

    const releasePointer = (event: PointerEvent): void => {
      this.activePointers.delete(event.pointerId);
      if (this.activePointers.size < 2) {
        this.pinchDistance = 0;
      }
    };
    this.canvas.addEventListener("pointerup", releasePointer);
    this.canvas.addEventListener("pointercancel", releasePointer);

    this.canvas.addEventListener(
      "wheel",
      (event) => {
        event.preventDefault();
        const scale = event.deltaMode === 1 ? 32 : event.deltaMode === 2 ? 400 : 1;
        this.engine.wheel_zoom(event.deltaY * scale);
      },
      { passive: false },
    );

    window.addEventListener("keydown", this.handleKeyDown);
    window.addEventListener("keyup", this.handleKeyUp);
  }

  private computePinchDistance(): number {
    const pts = Array.from(this.activePointers.values());
    const p0 = pts[0];
    const p1 = pts[1];
    if (!p0 || !p1) return 0;
    return Math.hypot(p1.x - p0.x, p1.y - p0.y);
  }

  private readonly handleKeyDown = (event: KeyboardEvent): void => {
    const target = event.target;
    if (
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      target instanceof HTMLSelectElement
    ) {
      return;
    }

    const bit = KEY_BITS[event.code];
    if (bit !== undefined) {
      this.engine.set_key_bit(bit, true);
      return;
    }

    if (!event.metaKey && !event.ctrlKey && !event.altKey) {
      this.onShortcut(event.code);
    }
  };

  private readonly handleKeyUp = (event: KeyboardEvent): void => {
    const bit = KEY_BITS[event.code];
    if (bit !== undefined) {
      this.engine.set_key_bit(bit, false);
    }
  };
}
