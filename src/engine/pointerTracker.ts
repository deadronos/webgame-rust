export interface PointerPoint {
  readonly x: number;
  readonly y: number;
}

export interface PointerRecord extends PointerPoint {
  readonly pointerId: number;
  readonly button: number;
}

export type PointerMoveResult =
  | {
      readonly kind: "drag";
      readonly dx: number;
      readonly dy: number;
      readonly tilt: boolean;
    }
  | {
      readonly kind: "pinch";
      readonly delta: number;
    }
  | null;

export function isTiltDrag(button: number, shiftKey: boolean): boolean {
  return button === 2 || shiftKey;
}

export function computePinchDistance(points: Iterable<PointerPoint>): number {
  const iterator = points[Symbol.iterator]();
  const first = iterator.next();
  const second = iterator.next();
  if (first.done || second.done) {
    return 0;
  }
  return Math.hypot(second.value.x - first.value.x, second.value.y - first.value.y);
}

/**
 * Stores drag button/mode and position per pointerId so multi-touch pinch and
 * two-finger drags do not corrupt each other through global state.
 */
export class PointerTracker {
  private readonly pointers = new Map<number, PointerRecord>();
  private pinchDistance = 0;

  public get size(): number {
    return this.pointers.size;
  }

  public get activePinchDistance(): number {
    return this.pinchDistance;
  }

  public down(pointerId: number, x: number, y: number, button: number): PointerRecord {
    const record: PointerRecord = {
      pointerId,
      x,
      y,
      button,
    };
    this.pointers.set(pointerId, record);
    if (this.pointers.size >= 2) {
      this.pinchDistance = computePinchDistance(this.pointers.values());
    } else {
      this.pinchDistance = 0;
    }
    return record;
  }

  public move(
    pointerId: number,
    x: number,
    y: number,
    shiftKey: boolean,
    buttons: number,
  ): PointerMoveResult {
    const previous = this.pointers.get(pointerId);
    if (!previous) {
      return null;
    }

    const dx = x - previous.x;
    const dy = y - previous.y;
    const updated: PointerRecord = { ...previous, x, y };
    this.pointers.set(pointerId, updated);

    if (this.pointers.size === 1) {
      const tilt = isTiltDrag(previous.button, shiftKey) || (buttons & 2) !== 0;
      return { kind: "drag", dx, dy, tilt };
    }

    const nextDistance = computePinchDistance(this.pointers.values());
    const delta = this.pinchDistance - nextDistance;
    this.pinchDistance = nextDistance;
    return { kind: "pinch", delta };
  }

  public up(pointerId: number): boolean {
    const existed = this.pointers.delete(pointerId);
    if (this.pointers.size >= 2) {
      this.pinchDistance = computePinchDistance(this.pointers.values());
    } else {
      this.pinchDistance = 0;
    }
    return existed;
  }

  public clear(): readonly number[] {
    const ids = Array.from(this.pointers.keys());
    this.pointers.clear();
    this.pinchDistance = 0;
    return ids;
  }
}
