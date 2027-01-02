import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { resolveThemeSelection } from "../theme/registry";
import type { HitRect, PetAssetMeta } from "../types/ipc.generated";
import { computeNotificationCardHitRect } from "./notifications";
import { OverlayRenderer } from "./renderer";

interface StubCanvas {
  clientWidth: number;
  clientHeight: number;
  width: number;
  height: number;
  listeners: Map<string, Array<(ev: unknown) => void>>;
  getContext: () => Record<string, unknown>;
  addEventListener: (type: string, fn: (ev: unknown) => void) => void;
  removeEventListener: (type: string, fn: (ev: unknown) => void) => void;
  dispatchClick: (clientX: number, clientY: number) => void;
}

function createStubCanvas(width = 480, height = 160): StubCanvas {
  const listeners = new Map<string, Array<(ev: unknown) => void>>();
  const ctx = {
    imageSmoothingEnabled: true,
    globalAlpha: 1,
    filter: "none",
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "left",
    shadowColor: "",
    shadowBlur: 0,
    setTransform: vi.fn(),
    clearRect: vi.fn(),
    save: vi.fn(),
    restore: vi.fn(),
    translate: vi.fn(),
    scale: vi.fn(),
    drawImage: vi.fn(),
    beginPath: vi.fn(),
    moveTo: vi.fn(),
    lineTo: vi.fn(),
    quadraticCurveTo: vi.fn(),
    bezierCurveTo: vi.fn(),
    closePath: vi.fn(),
    fill: vi.fn(),
    stroke: vi.fn(),
    fillRect: vi.fn(),
    strokeRect: vi.fn(),
    fillText: vi.fn(),
    strokeText: vi.fn(),
    measureText: vi.fn(() => ({ width: 32 })),
  };

  return {
    clientWidth: width,
    clientHeight: height,
    width,
    height,
    listeners,
    getContext: () => ctx,
    addEventListener: (type, fn) => {
      const list = listeners.get(type) ?? [];
      list.push(fn);
      listeners.set(type, list);
    },
    removeEventListener: (type, fn) => {
      const list = listeners.get(type) ?? [];
      listeners.set(
        type,
        list.filter((item) => item !== fn),
      );
    },
    dispatchClick: (clientX, clientY) => {
      for (const fn of listeners.get("click") ?? []) {
        fn({ clientX, clientY });
      }
    },
  };
}

const DEFAULT_PET: PetAssetMeta = {
  slug: "default",
  display_name: "Tap Pet",
  sprite_url: "pet-asset://localhost/default/spritesheet.png",
  atlas_version: 2,
  cell_width: 192,
  cell_height: 208,
  columns: 8,
  rows: 11,
};

describe("OverlayRenderer", () => {
  let scheduledFrame: ((nowMs: number) => void) | null = null;

  beforeEach(() => {
    scheduledFrame = null;
    vi.stubGlobal("window", {
      innerWidth: 480,
      innerHeight: 160,
      devicePixelRatio: 1,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    });
    vi.stubGlobal("requestAnimationFrame", (cb: (nowMs: number) => void) => {
      scheduledFrame = cb;
      return 1;
    });
    vi.stubGlobal("cancelAnimationFrame", vi.fn());
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("positions a notification card without infinite recursion when onPetLayoutChanged updates notification hit rect", () => {
    const canvas = createStubCanvas();
    const hitRectSnapshots: HitRect[][] = [];
    let layoutCalls = 0;

    let renderer!: OverlayRenderer;
    renderer = new OverlayRenderer(
      canvas as unknown as HTMLCanvasElement,
      DEFAULT_PET,
      0.35,
      {
        onHitRectsChanged: (rects) => {
          hitRectSnapshots.push(rects);
        },
        onPetLayoutChanged: (petRect, canvasWidth, canvasHeight) => {
          layoutCalls += 1;
          const cardRect = computeNotificationCardHitRect("rem-1", {
            petRect,
            canvasWidth,
            canvasHeight,
          });
          renderer.setNotificationHitRect(cardRect);
        },
      },
    );

    renderer.start();
    expect(scheduledFrame).not.toBeNull();
    // Simulate a couple of animation frames while a notification card is active
    scheduledFrame!(16);
    scheduledFrame!(32);

    expect(layoutCalls).toBe(1);
    const latest = hitRectSnapshots[hitRectSnapshots.length - 1];
    expect(latest.map((r) => r.id)).toEqual(["pet", "notification:rem-1"]);
  });

  it("resumes walking animation after a 1.2s click reaction while patrolling", () => {
    const canvas = createStubCanvas();
    const renderer = new OverlayRenderer(
      canvas as unknown as HTMLCanvasElement,
      DEFAULT_PET,
      0.35,
      { onHitRectsChanged: vi.fn() },
    );

    const nowSpy = vi.spyOn(performance, "now").mockReturnValue(1_000);
    renderer.start();
    renderer.applyCompanionAction({ kind: "patrol_to", x: 0.9 });

    const { petRect } = renderer.getPetLayout();
    canvas.dispatchClick(petRect.x + petRect.width / 2, petRect.y + petRect.height / 2);

    // Mid-reaction (1_500ms < 2_200ms): still waving while moving
    scheduledFrame!(1_500);
    expect((renderer as unknown as { animationState: string }).animationState).toBe(
      "waving",
    );

    // After 1.2s reaction expires (2_300ms >= 2_200ms): switches back to running-right
    scheduledFrame!(2_300);
    expect((renderer as unknown as { animationState: string }).animationState).toBe(
      "running-right",
    );
    nowSpy.mockRestore();
  });

  it("renders beveled Wave pill and HP bar borders when Materia canvasPalette is active", () => {
    const canvas = createStubCanvas();
    const ctx = canvas.getContext();
    const renderer = new OverlayRenderer(
      canvas as unknown as HTMLCanvasElement,
      DEFAULT_PET,
      0.35,
      { onHitRectsChanged: vi.fn() },
    );

    const { canvasPalette } = resolveThemeSelection("materia", "mako");
    renderer.updateVisualSettings({
      spriteScale: 0.35,
      rpgActive: true,
      showHealthBars: true,
      showDamageNumbers: true,
      canvasPalette,
    });
    renderer.applyRpgSnapshot({
      seq: 1,
      pet_slug: "default",
      pet_level: 1,
      pet_xp: 0,
      pet_xp_next: 50,
      pet_x: 0.25,
      pet_hp_current: 80,
      pet_hp_max: 100,
      pet_effective_attack: 10,
      pet_effective_defense: 5,
      pet_effective_crit: 0.1,
      pet_anim_state: "attacking",
      wave: 5,
      is_boss_wave: true,
      highest_wave: 5,
      gold: 0,
      total_kills: 0,
      enemies: [],
      pending_loot: null,
      events: [],
    });

    renderer.start();
    scheduledFrame!(100);

    expect(ctx.strokeRect).toHaveBeenCalled();
    expect(ctx.fillText).toHaveBeenCalledWith("BOSS W5", 14, 16);
  });
});
