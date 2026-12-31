import type { HitRect, PetAssetMeta } from "../types/ipc.generated";
import { computePetHitRect, hitRectsEqual } from "./hitRects";
import { mergeOverlayHitRects } from "./notifications";
import {
  advanceAnimationFrame,
  getSpriteSourceRect,
  type SpriteAnimationState,
  type SpriteAtlasConfig,
} from "./spriteMapper";

const DEFAULT_ANIMATION_FPS = 8;
const REACTION_DURATION_MS = 1200;

export interface OverlayRendererCallbacks {
  onHitRectsChanged: (rects: HitRect[]) => void;
  onPetLayoutChanged?: (
    petRect: HitRect,
    canvasWidth: number,
    canvasHeight: number,
  ) => void;
}

export class OverlayRenderer {
  private readonly canvas: HTMLCanvasElement;
  private readonly ctx: CanvasRenderingContext2D;
  private readonly callbacks: OverlayRendererCallbacks;

  private spriteImage: HTMLImageElement | null = null;
  private atlas: SpriteAtlasConfig;
  private spriteScale: number;
  private petXNormalized = 0.5;

  private animationState: SpriteAnimationState = "idle";
  private reactionEndTimeMs = 0;
  private reactionToggle = false;

  private rafId: number | null = null;
  private startTimeMs = 0;
  private visible = true;
  private lastHitRects: HitRect[] = [];
  private notificationHitRect: HitRect | null = null;

  constructor(
    canvas: HTMLCanvasElement,
    pet: PetAssetMeta,
    spriteScale: number,
    callbacks: OverlayRendererCallbacks,
  ) {
    const ctx = canvas.getContext("2d");
    if (!ctx) {
      throw new Error("2D canvas context unavailable");
    }
    this.canvas = canvas;
    this.ctx = ctx;
    this.callbacks = callbacks;
    this.spriteScale = spriteScale;
    this.atlas = {
      atlasVersion: pet.atlas_version === 2 ? 2 : 1,
      cellWidth: pet.cell_width,
      cellHeight: pet.cell_height,
      columns: pet.columns,
      rows: pet.rows,
    };

    this.resizeCanvas();
    window.addEventListener("resize", this.handleResize);
    this.canvas.addEventListener("click", this.handleClick);
  }

  public setSpriteImage(image: HTMLImageElement): void {
    this.spriteImage = image;
    this.renderFrame(performance.now());
  }

  public setNotificationHitRect(rect: HitRect | null): void {
    this.notificationHitRect = rect;
    this.syncHitRects();
  }

  public getPetLayout(): {
    petRect: HitRect;
    canvasWidth: number;
    canvasHeight: number;
  } {
    const canvasWidth = this.canvas.clientWidth || window.innerWidth;
    const canvasHeight = this.canvas.clientHeight || window.innerHeight;
    return {
      petRect: this.currentPetHitRect(),
      canvasWidth,
      canvasHeight,
    };
  }

  public triggerNotificationReaction(): void {
    this.animationState = "waving";
    this.reactionEndTimeMs = performance.now() + REACTION_DURATION_MS;
  }

  public setVisibility(visible: boolean): void {
    if (this.visible === visible) {
      return;
    }
    this.visible = visible;
    if (visible) {
      this.start();
    } else {
      this.stop();
      this.ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
    }
  }

  public start(): void {
    if (this.rafId !== null || !this.visible) {
      return;
    }
    this.startTimeMs = performance.now();
    this.syncHitRects();
    this.rafId = requestAnimationFrame(this.tick);
  }

  public stop(): void {
    if (this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }

  public dispose(): void {
    this.stop();
    window.removeEventListener("resize", this.handleResize);
    this.canvas.removeEventListener("click", this.handleClick);
  }

  private readonly handleResize = (): void => {
    this.resizeCanvas();
    this.syncHitRects();
    if (this.visible) {
      this.renderFrame(performance.now());
    }
  };

  private readonly handleClick = (event: MouseEvent): void => {
    const petRect = this.currentPetHitRect();
    const withinX = event.clientX >= petRect.x && event.clientX <= petRect.x + petRect.width;
    const withinY = event.clientY >= petRect.y && event.clientY <= petRect.y + petRect.height;
    if (!withinX || !withinY) {
      return;
    }

    // Alternate between playful waving and jumping reactions on left-click.
    this.reactionToggle = !this.reactionToggle;
    this.animationState = this.reactionToggle ? "waving" : "jumping";
    this.reactionEndTimeMs = performance.now() + REACTION_DURATION_MS;
  };

  private readonly tick = (nowMs: number): void => {
    if (!this.visible) {
      this.rafId = null;
      return;
    }

    if (
      this.animationState !== "idle" &&
      this.reactionEndTimeMs > 0 &&
      nowMs >= this.reactionEndTimeMs
    ) {
      this.animationState = "idle";
      this.reactionEndTimeMs = 0;
    }

    this.renderFrame(nowMs);
    this.rafId = requestAnimationFrame(this.tick);
  };

  private resizeCanvas(): void {
    const dpr = window.devicePixelRatio || 1;
    const logicalWidth = Math.max(1, this.canvas.clientWidth || window.innerWidth);
    const logicalHeight = Math.max(1, this.canvas.clientHeight || window.innerHeight);

    this.canvas.width = Math.round(logicalWidth * dpr);
    this.canvas.height = Math.round(logicalHeight * dpr);
    this.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    this.ctx.imageSmoothingEnabled = false;
  }

  private currentPetHitRect(): HitRect {
    const logicalWidth = this.canvas.clientWidth || window.innerWidth;
    const logicalHeight = this.canvas.clientHeight || window.innerHeight;
    return computePetHitRect({
      canvasWidth: logicalWidth,
      canvasHeight: logicalHeight,
      cellWidth: this.atlas.cellWidth,
      cellHeight: this.atlas.cellHeight,
      spriteScale: this.spriteScale,
      xNormalized: this.petXNormalized,
    });
  }

  private syncHitRects(): void {
    const petRect = this.currentPetHitRect();
    const logicalWidth = this.canvas.clientWidth || window.innerWidth;
    const logicalHeight = this.canvas.clientHeight || window.innerHeight;
    this.callbacks.onPetLayoutChanged?.(petRect, logicalWidth, logicalHeight);

    const nextRects = mergeOverlayHitRects(petRect, this.notificationHitRect);
    if (!hitRectsEqual(this.lastHitRects, nextRects)) {
      this.lastHitRects = nextRects;
      this.callbacks.onHitRectsChanged(nextRects);
    }
  }

  private renderFrame(nowMs: number): void {
    const logicalWidth = this.canvas.clientWidth || window.innerWidth;
    const logicalHeight = this.canvas.clientHeight || window.innerHeight;
    this.ctx.clearRect(0, 0, logicalWidth, logicalHeight);

    const petRect = this.currentPetHitRect();
    this.syncHitRects();

    if (!this.spriteImage || !this.spriteImage.complete) {
      return;
    }

    const elapsedMs = Math.max(0, nowMs - this.startTimeMs);
    const frameIndex = advanceAnimationFrame(
      elapsedMs,
      DEFAULT_ANIMATION_FPS,
      this.atlas.columns,
    );
    const src = getSpriteSourceRect(this.atlas, this.animationState, frameIndex);

    this.ctx.drawImage(
      this.spriteImage,
      src.sx,
      src.sy,
      src.sw,
      src.sh,
      petRect.x,
      petRect.y,
      petRect.width,
      petRect.height,
    );
  }
}
