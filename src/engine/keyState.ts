export const KEY_BITS: Readonly<Record<string, number>> = {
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

const KEY_BIT_VALUES: readonly number[] = Array.from(new Set(Object.values(KEY_BITS))).toSorted(
  (a, b) => a - b,
);

export interface KeyMaskChange {
  readonly bit: number;
  readonly down: boolean;
}

export function hasKeyBit(code: string): boolean {
  return Object.hasOwn(KEY_BITS, code);
}

export function keyMaskFromPressed(pressed: Iterable<string>): number {
  let mask = 0;
  for (const code of pressed) {
    const bit = KEY_BITS[code];
    if (bit !== undefined) {
      mask |= bit;
    }
  }
  return mask;
}

export function diffKeyMasks(previousMask: number, nextMask: number): readonly KeyMaskChange[] {
  const changes: KeyMaskChange[] = [];
  for (const bit of KEY_BIT_VALUES) {
    const wasDown = (previousMask & bit) !== 0;
    const isDown = (nextMask & bit) !== 0;
    if (wasDown !== isDown) {
      changes.push({ bit, down: isDown });
    }
  }
  return changes;
}

/**
 * Tracks physical key codes (for example both ShiftLeft and ShiftRight) and derives
 * the engine's bitmask from the set so releasing one Shift cannot clear the other.
 */
export class KeyMaskState {
  private readonly pressed = new Set<string>();
  private mask = 0;

  public get keyMask(): number {
    return this.mask;
  }

  public get pressedCount(): number {
    return this.pressed.size;
  }

  public isPressed(code: string): boolean {
    return this.pressed.has(code);
  }

  public press(code: string): readonly KeyMaskChange[] {
    if (!hasKeyBit(code) || this.pressed.has(code)) {
      return [];
    }
    this.pressed.add(code);
    return this.recompute();
  }

  public release(code: string): readonly KeyMaskChange[] {
    if (!this.pressed.delete(code)) {
      return [];
    }
    return this.recompute();
  }

  public clear(): readonly KeyMaskChange[] {
    if (this.pressed.size === 0 && this.mask === 0) {
      return [];
    }
    this.pressed.clear();
    return this.recompute();
  }

  private recompute(): readonly KeyMaskChange[] {
    const nextMask = keyMaskFromPressed(this.pressed);
    const changes = diffKeyMasks(this.mask, nextMask);
    this.mask = nextMask;
    return changes;
  }
}
