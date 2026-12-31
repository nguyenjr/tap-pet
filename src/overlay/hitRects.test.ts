import { describe, expect, it } from "vitest";
import { computePetHitRect, hitRectsEqual } from "./hitRects";

describe("hitRects", () => {
  it("computes bottom-anchored window-local logical HitRect clamped within canvas bounds", () => {
    // 192x208 at scale 0.35 -> 67.2 x 72.8 logical px
    const rect = computePetHitRect({
      canvasWidth: 480,
      canvasHeight: 160,
      cellWidth: 192,
      cellHeight: 208,
      spriteScale: 0.35,
      xNormalized: 0.5,
    });

    expect(rect.id).toBe("pet");
    expect(rect.width).toBeCloseTo(67.2, 5);
    expect(rect.height).toBeCloseTo(72.8, 5);
    // Centered horizontally: (480 - 67.2) / 2 = 206.4
    expect(rect.x).toBeCloseTo(206.4, 5);
    // Bottom-anchored to taskbar edge: 160 - 72.8 = 87.2
    expect(rect.y).toBeCloseTo(87.2, 5);
  });

  it("clamps xNormalized outside [0, 1] so the Pet never clips past Overlay edges", () => {
    const leftEdge = computePetHitRect({
      canvasWidth: 480,
      canvasHeight: 160,
      cellWidth: 192,
      cellHeight: 208,
      spriteScale: 0.25,
      xNormalized: -0.5,
    });
    expect(leftEdge.x).toBeCloseTo(0, 5);

    const rightEdge = computePetHitRect({
      canvasWidth: 480,
      canvasHeight: 160,
      cellWidth: 192,
      cellHeight: 208,
      spriteScale: 0.25,
      xNormalized: 1.5,
    });
    // Width = 48, right edge x = 480 - 48 = 432
    expect(rightEdge.x).toBeCloseTo(432, 5);
  });

  it("compares HitRect arrays to suppress redundant IPC updates", () => {
    const a = [{ id: "pet", x: 10, y: 20, width: 48, height: 52 }];
    const b = [{ id: "pet", x: 10, y: 20, width: 48, height: 52 }];
    const c = [{ id: "pet", x: 11, y: 20, width: 48, height: 52 }];

    expect(hitRectsEqual(a, b)).toBe(true);
    expect(hitRectsEqual(a, c)).toBe(false);
    expect(hitRectsEqual(a, [])).toBe(false);
  });
});
