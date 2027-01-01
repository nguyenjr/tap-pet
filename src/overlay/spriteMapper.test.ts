import { describe, expect, it } from "vitest";
import {
  advanceAnimationFrame,
  CODEX_DEFAULT_CELL_HEIGHT,
  CODEX_DEFAULT_CELL_WIDTH,
  CODEX_DEFAULT_COLUMNS,
  getSpriteSourceRect,
  normalizeAtlasVersion,
  resolveCompanionCursorState,
  rowForAnimationState,
  type SpriteAtlasConfig,
} from "./spriteMapper";

const atlasV1: SpriteAtlasConfig = {
  atlasVersion: 1,
  cellWidth: CODEX_DEFAULT_CELL_WIDTH,
  cellHeight: CODEX_DEFAULT_CELL_HEIGHT,
  columns: CODEX_DEFAULT_COLUMNS,
  rows: 9,
};

const atlasV2: SpriteAtlasConfig = {
  atlasVersion: 2,
  cellWidth: CODEX_DEFAULT_CELL_WIDTH,
  cellHeight: CODEX_DEFAULT_CELL_HEIGHT,
  columns: CODEX_DEFAULT_COLUMNS,
  rows: 11,
};

describe("spriteMapper", () => {
  it("maps standard Codex rows 0..8 for 8x9 (v1) atlases", () => {
    expect(rowForAnimationState(1, "idle")).toBe(0);
    expect(rowForAnimationState(1, "running-right")).toBe(1);
    expect(rowForAnimationState(1, "running-left")).toBe(2);
    expect(rowForAnimationState(1, "waving")).toBe(3);
    expect(rowForAnimationState(1, "jumping")).toBe(4);
    expect(rowForAnimationState(1, "failed")).toBe(5);
    expect(rowForAnimationState(1, "waiting")).toBe(6);
    expect(rowForAnimationState(1, "charging")).toBe(7);
    expect(rowForAnimationState(1, "boss-telegraph")).toBe(8);
  });

  it("falls back cursor-tracking states to idle on v1 (8x9) and maps to rows 9-10 on v2 (8x11)", () => {
    expect(rowForAnimationState(1, "cursor-look-up")).toBe(0);
    expect(rowForAnimationState(1, "cursor-look-side")).toBe(0);

    expect(rowForAnimationState(2, "cursor-look-up")).toBe(9);
    expect(rowForAnimationState(2, "cursor-look-side")).toBe(10);
  });

  it("computes source rects and wraps frame index modulo column count", () => {
    const rect = getSpriteSourceRect(atlasV1, "waving", 10);
    // 10 % 8 = 2; row 3 -> sx = 2 * 192 = 384, sy = 3 * 208 = 624
    expect(rect).toEqual({
      sx: 384,
      sy: 624,
      sw: 192,
      sh: 208,
      row: 3,
      col: 2,
    });

    const v2Rect = getSpriteSourceRect(atlasV2, "cursor-look-side", -1);
    // Negative frame wraps cleanly to column 7; row 10 -> sx = 1344, sy = 2080
    expect(v2Rect).toEqual({
      sx: 1344,
      sy: 2080,
      sw: 192,
      sh: 208,
      row: 10,
      col: 7,
    });
  });

  it("advances animation frames deterministically from elapsed milliseconds", () => {
    // At 8 fps (125 ms per frame) over 8 frames
    expect(advanceAnimationFrame(0, 8, 8)).toBe(0);
    expect(advanceAnimationFrame(125, 8, 8)).toBe(1);
    expect(advanceAnimationFrame(999, 8, 8)).toBe(7);
    expect(advanceAnimationFrame(1000, 8, 8)).toBe(0);
  });

  it("resolves v2 cursor-tracking states and stays idle on v1", () => {
    expect(normalizeAtlasVersion(2)).toBe(2);
    expect(normalizeAtlasVersion(1)).toBe(1);
    expect(normalizeAtlasVersion(99)).toBe(1);

    expect(resolveCompanionCursorState(1, 100, 10, 100, 100, 80, 80)).toBe("idle");
    expect(resolveCompanionCursorState(2, null, null, 100, 100, 80, 80)).toBe("idle");
    expect(resolveCompanionCursorState(2, 100, 40, 100, 100, 80, 80)).toBe(
      "cursor-look-up",
    );
    expect(resolveCompanionCursorState(2, 180, 100, 100, 100, 80, 80)).toBe(
      "cursor-look-side",
    );
    expect(resolveCompanionCursorState(2, 105, 100, 100, 100, 80, 80)).toBe("idle");
  });
});
