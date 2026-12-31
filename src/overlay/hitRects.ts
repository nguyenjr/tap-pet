import type { HitRect } from "../types/ipc.generated";

export interface PetLayoutInput {
  canvasWidth: number;
  canvasHeight: number;
  cellWidth: number;
  cellHeight: number;
  spriteScale: number;
  /** Normalized horizontal position in [0.0, 1.0]. */
  xNormalized: number;
}

export function computePetHitRect(input: PetLayoutInput): HitRect {
  const scale = Math.max(0.05, input.spriteScale);
  const width = input.cellWidth * scale;
  const height = input.cellHeight * scale;
  const clampedX = Math.min(1, Math.max(0, input.xNormalized));
  const maxTravel = Math.max(0, input.canvasWidth - width);
  const x = clampedX * maxTravel;
  const y = Math.max(0, input.canvasHeight - height);

  return {
    id: "pet",
    x,
    y,
    width,
    height,
  };
}

export function hitRectsEqual(
  a: readonly HitRect[],
  b: readonly HitRect[],
): boolean {
  if (a.length !== b.length) {
    return false;
  }
  const eps = 0.25;
  for (let i = 0; i < a.length; i++) {
    const left = a[i];
    const right = b[i];
    if (
      left.id !== right.id ||
      Math.abs(left.x - right.x) > eps ||
      Math.abs(left.y - right.y) > eps ||
      Math.abs(left.width - right.width) > eps ||
      Math.abs(left.height - right.height) > eps
    ) {
      return false;
    }
  }
  return true;
}
