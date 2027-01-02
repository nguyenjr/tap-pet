import type {
  CompanionAction,
  HitRect,
  InputPulseEvent,
  PetAssetMeta,
  RpgSnapshot,
  RpgTickDiff,
} from "../types/ipc.generated";
import {
  type OverlayCanvasPalette,
  resolveThemeSelection,
} from "../theme/registry";
import { computePetHitRect, hitRectsEqual } from "./hitRects";
import { mergeOverlayHitRects } from "./notifications";
import {
  type PetParticle,
  spawnPetParticles,
  stepPetParticles,
} from "./particles";
import {
  computeLootChestHitRect,
  type InterpolatedEnemy,
  type InterpolatedRpgFrame,
  RpgInterpolator,
  rpgAnimStateToSpriteState,
} from "./rpgInterpolator";
import {
  advanceAnimationFrame,
  getSpriteSourceRect,
  normalizeAtlasVersion,
  resolveCompanionCursorState,
  type SpriteAnimationState,
  type SpriteAtlasConfig,
} from "./spriteMapper";

const DEFAULT_ANIMATION_FPS = 8;
const REACTION_DURATION_MS = 1200;
const INPUT_PULSE_REACTION_MS = 550;
const INPUT_PULSE_COOLDOWN_MS = 4000;
const CURSOR_TRACK_TIMEOUT_MS = 2000;
const COMPANION_PATROL_SPEED_PER_SEC = 0.1;

export interface OverlayRendererCallbacks {
  onHitRectsChanged: (rects: HitRect[]) => void;
  onPetLayoutChanged?: (
    petRect: HitRect,
    canvasWidth: number,
    canvasHeight: number,
  ) => void;
  onLootChestClicked?: (dropId: number) => void;
  onPetClicked?: () => void;
}

export class OverlayRenderer {
  private readonly canvas: HTMLCanvasElement;
  private readonly ctx: CanvasRenderingContext2D;
  private readonly callbacks: OverlayRendererCallbacks;
  private readonly rpgInterpolator = new RpgInterpolator();
  private readonly enemySprites = new Map<string, HTMLImageElement>();

  private spriteImage: HTMLImageElement | null = null;
  private atlas: SpriteAtlasConfig;
  private spriteScale: number;
  private petXNormalized = 0.5;
  private companionTargetX = 0.5;

  private rpgActive = false;
  private showHealthBars = true;
  private showDamageNumbers = true;
  private canvasPalette: OverlayCanvasPalette = resolveThemeSelection(
    "default",
    null,
  ).canvasPalette;

  private animationState: SpriteAnimationState = "idle";
  private reactionEndTimeMs = 0;
  private reactionToggle = false;
  private inputPulseCooldownUntilMs = 0;
  private lastCursorX: number | null = null;
  private lastCursorY: number | null = null;
  private lastCursorMoveMs = 0;

  private rafId: number | null = null;
  private startTimeMs = 0;
  private lastTickMs = 0;
  private visible = true;
  private lastHitRects: HitRect[] = [];
  private lastPetLayoutRect: HitRect | null = null;
  private lastCanvasWidth = 0;
  private lastCanvasHeight = 0;
  private notificationHitRect: HitRect | null = null;
  private lootHitRect: HitRect | null = null;
  private activeLootDropId: number | null = null;
  private petParticles: PetParticle[] = [];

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
      atlasVersion: normalizeAtlasVersion(pet.atlas_version),
      cellWidth: pet.cell_width,
      cellHeight: pet.cell_height,
      columns: pet.columns,
      rows: pet.rows,
    };

    this.resizeCanvas();
    window.addEventListener("resize", this.handleResize);
    this.canvas.addEventListener("click", this.handleClick);
    this.canvas.addEventListener("pointermove", this.handlePointerMove);
    this.canvas.addEventListener("pointerleave", this.handlePointerLeave);
  }

  public setSpriteImage(image: HTMLImageElement): void {
    this.spriteImage = image;
    this.renderFrame(performance.now());
  }

  public updatePetMeta(pet: PetAssetMeta, image: HTMLImageElement): void {
    this.atlas = {
      atlasVersion: normalizeAtlasVersion(pet.atlas_version),
      cellWidth: pet.cell_width,
      cellHeight: pet.cell_height,
      columns: pet.columns,
      rows: pet.rows,
    };
    this.spriteImage = image;
    this.syncHitRects();
    if (this.visible) {
      this.renderFrame(performance.now());
    }
  }

  public updateVisualSettings(opts: {
    spriteScale: number;
    rpgActive: boolean;
    showHealthBars: boolean;
    showDamageNumbers: boolean;
    canvasPalette?: OverlayCanvasPalette;
  }): void {
    this.spriteScale = opts.spriteScale;
    this.showHealthBars = opts.showHealthBars;
    this.showDamageNumbers = opts.showDamageNumbers;
    if (opts.canvasPalette) {
      this.canvasPalette = opts.canvasPalette;
    }
    if (this.rpgActive !== opts.rpgActive) {
      this.rpgActive = opts.rpgActive;
      if (!this.rpgActive) {
        this.rpgInterpolator.clear();
        this.lootHitRect = null;
        this.activeLootDropId = null;
        this.animationState = "idle";
      }
    }
    this.syncHitRects();
  }

  public applyRpgSnapshot(snapshot: RpgSnapshot): void {
    this.rpgActive = true;
    this.rpgInterpolator.applySnapshot(snapshot, performance.now());
    for (const enemy of snapshot.enemies) {
      this.preloadEnemySprite(enemy.sprite_url);
    }
  }

  public applyRpgTick(tick: RpgTickDiff): boolean {
    return this.rpgInterpolator.applyTick(tick, performance.now());
  }

  public applyCompanionAction(action: CompanionAction): void {
    if (this.rpgActive) {
      return;
    }
    const nowMs = performance.now();
    switch (action.kind) {
      case "patrol_to":
        this.companionTargetX = Math.min(0.92, Math.max(0.08, action.x));
        break;
      case "idle":
        this.companionTargetX = this.petXNormalized;
        this.animationState = "idle";
        this.reactionEndTimeMs = 0;
        break;
      case "wave":
        this.animationState = "waving";
        this.reactionEndTimeMs = nowMs + REACTION_DURATION_MS;
        break;
      case "jump":
        this.animationState = "jumping";
        this.reactionEndTimeMs = nowMs + REACTION_DURATION_MS;
        break;
    }
  }

  public applyInputPulse(pulse: InputPulseEvent): void {
    if (this.rpgActive || (pulse.keys <= 0 && pulse.clicks <= 0)) {
      return;
    }
    const nowMs = performance.now();
    if (
      this.reactionEndTimeMs === 0 &&
      nowMs >= this.inputPulseCooldownUntilMs &&
      (this.animationState === "idle" ||
        this.animationState === "cursor-look-up" ||
        this.animationState === "cursor-look-side")
    ) {
      this.animationState = pulse.clicks > 0 ? "jumping" : "waving";
      this.reactionEndTimeMs = nowMs + INPUT_PULSE_REACTION_MS;
      this.inputPulseCooldownUntilMs = nowMs + INPUT_PULSE_COOLDOWN_MS;
    }
  }

  public applyCursorPosition(x: number, y: number): void {
    this.lastCursorX = x;
    this.lastCursorY = y;
    this.lastCursorMoveMs = performance.now();
  }

  public setNotificationHitRect(rect: HitRect | null): void {
    this.notificationHitRect = rect;
    this.syncHitRects(false);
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
    const now = performance.now();
    this.startTimeMs = now;
    this.lastTickMs = now;
    this.syncHitRects();
    this.rafId = requestAnimationFrame(this.tick);
  }

  public stop(): void {
    if (this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }

  private readonly handlePointerMove = (event: PointerEvent): void => {
    this.lastCursorX = event.clientX;
    this.lastCursorY = event.clientY;
    this.lastCursorMoveMs = performance.now();
  };

  private readonly handlePointerLeave = (): void => {
    this.lastCursorX = null;
    this.lastCursorY = null;
  };

  private preloadEnemySprite(url: string): void {
    if (!url || this.enemySprites.has(url)) {
      return;
    }
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.src = url;
    this.enemySprites.set(url, img);
  }

  private readonly handleResize = (): void => {
    this.resizeCanvas();
    this.syncHitRects();
    if (this.visible) {
      this.renderFrame(performance.now());
    }
  };

  private readonly handleClick = (event: MouseEvent): void => {
    // 1. Check clickable Loot Chest first
    if (this.lootHitRect && this.activeLootDropId !== null) {
      const r = this.lootHitRect;
      if (
        event.clientX >= r.x &&
        event.clientX <= r.x + r.width &&
        event.clientY >= r.y &&
        event.clientY <= r.y + r.height
      ) {
        this.callbacks.onLootChestClicked?.(this.activeLootDropId);
        return;
      }
    }

    // 2. Check active Pet click
    const petRect = this.currentPetHitRect();
    const withinX =
      event.clientX >= petRect.x && event.clientX <= petRect.x + petRect.width;
    const withinY =
      event.clientY >= petRect.y && event.clientY <= petRect.y + petRect.height;
    if (!withinX || !withinY) {
      return;
    }

    // Alternate between playful waving and jumping reactions on left-click.
    this.reactionToggle = !this.reactionToggle;
    this.animationState = this.reactionToggle ? "waving" : "jumping";
    this.reactionEndTimeMs = performance.now() + REACTION_DURATION_MS;
    if (!this.rpgActive) {
      this.petParticles = spawnPetParticles(
        petRect.x + petRect.width / 2,
        petRect.y + petRect.height * 0.25,
        this.petParticles,
      );
      this.callbacks.onPetClicked?.();
    }
  };

  private readonly tick = (nowMs: number): void => {
    if (!this.visible) {
      this.rafId = null;
      return;
    }

    const dtSec = Math.min(0.1, Math.max(0, (nowMs - this.lastTickMs) / 1000));
    this.lastTickMs = nowMs;

    if (!this.rpgActive) {
      if (this.reactionEndTimeMs > 0 && nowMs >= this.reactionEndTimeMs) {
        this.reactionEndTimeMs = 0;
        this.animationState = "idle";
      }

      const delta = this.companionTargetX - this.petXNormalized;
      if (Math.abs(delta) > 0.004) {
        const step = COMPANION_PATROL_SPEED_PER_SEC * dtSec;
        if (Math.abs(delta) <= step) {
          this.petXNormalized = this.companionTargetX;
          if (this.reactionEndTimeMs === 0) {
            this.animationState = "idle";
          }
        } else {
          this.petXNormalized += Math.sign(delta) * step;
          if (this.reactionEndTimeMs === 0) {
            this.animationState = delta > 0 ? "running-right" : "running-left";
          }
        }
      } else if (this.reactionEndTimeMs === 0) {
        const cursorActive =
          this.lastCursorX !== null &&
          this.lastCursorY !== null &&
          nowMs - this.lastCursorMoveMs <= CURSOR_TRACK_TIMEOUT_MS;
        const petRect = this.currentPetHitRect();
        this.animationState = resolveCompanionCursorState(
          this.atlas.atlasVersion,
          cursorActive ? this.lastCursorX : null,
          cursorActive ? this.lastCursorY : null,
          petRect.x + petRect.width / 2,
          petRect.y + petRect.height / 2,
          petRect.width,
          petRect.height,
        );
      }
    }

    if (this.petParticles.length > 0) {
      this.petParticles = stepPetParticles(this.petParticles, dtSec);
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

  private syncHitRects(notifyPetLayout = true): void {
    const petRect = this.currentPetHitRect();
    const logicalWidth = this.canvas.clientWidth || window.innerWidth;
    const logicalHeight = this.canvas.clientHeight || window.innerHeight;

    if (notifyPetLayout) {
      const layoutChanged =
        this.lastPetLayoutRect === null ||
        !hitRectsEqual([this.lastPetLayoutRect], [petRect]) ||
        this.lastCanvasWidth !== logicalWidth ||
        this.lastCanvasHeight !== logicalHeight;
      if (layoutChanged) {
        this.lastPetLayoutRect = petRect;
        this.lastCanvasWidth = logicalWidth;
        this.lastCanvasHeight = logicalHeight;
        this.callbacks.onPetLayoutChanged?.(petRect, logicalWidth, logicalHeight);
      }
    }

    const nextRects = mergeOverlayHitRects(petRect, this.notificationHitRect);
    if (this.lootHitRect) {
      nextRects.push(this.lootHitRect);
    }

    if (!hitRectsEqual(this.lastHitRects, nextRects)) {
      this.lastHitRects = nextRects;
      this.callbacks.onHitRectsChanged(nextRects);
    }
  }

  private renderFrame(nowMs: number): void {
    const logicalWidth = this.canvas.clientWidth || window.innerWidth;
    const logicalHeight = this.canvas.clientHeight || window.innerHeight;
    this.ctx.clearRect(0, 0, logicalWidth, logicalHeight);

    const rpgFrame = this.rpgActive ? this.rpgInterpolator.sample(nowMs) : null;

    if (rpgFrame) {
      this.petXNormalized = rpgFrame.petX;
      this.lootHitRect = rpgFrame.pendingLoot
        ? computeLootChestHitRect(rpgFrame.pendingLoot, logicalWidth, logicalHeight)
        : null;
      this.activeLootDropId = rpgFrame.pendingLoot?.drop_id ?? null;
    } else {
      this.lootHitRect = null;
      this.activeLootDropId = null;
    }

    const petRect = this.currentPetHitRect();
    this.syncHitRects();

    const elapsedMs = Math.max(0, nowMs - this.startTimeMs);
    const frameIndex = advanceAnimationFrame(
      elapsedMs,
      DEFAULT_ANIMATION_FPS,
      this.atlas.columns,
    );

    if (rpgFrame) {
      this.renderRpgScene(rpgFrame, petRect, frameIndex, nowMs, logicalWidth, logicalHeight);
    } else {
      this.drawSprite(this.spriteImage, this.atlas, this.animationState, frameIndex, petRect, false);
    }

    if (this.petParticles.length > 0) {
      this.renderPetParticles();
    }
  }

  private renderPetParticles(): void {
    const ctx = this.ctx;
    ctx.save();
    for (const p of this.petParticles) {
      const alpha = Math.max(0, 1 - p.lifeMs / p.maxLifeMs);
      ctx.globalAlpha = alpha;
      if (p.kind === "heart") {
        ctx.fillStyle = "#ff6b8b";
        const s = p.size * 0.5;
        ctx.beginPath();
        ctx.moveTo(p.x, p.y + s);
        ctx.bezierCurveTo(p.x - s * 1.4, p.y - s * 0.2, p.x - s * 0.8, p.y - s * 1.4, p.x, p.y - s * 0.5);
        ctx.bezierCurveTo(p.x + s * 0.8, p.y - s * 1.4, p.x + s * 1.4, p.y - s * 0.2, p.x, p.y + s);
        ctx.fill();
      } else {
        ctx.fillStyle = "#ffe066";
        const r = p.size * 0.55;
        ctx.beginPath();
        ctx.moveTo(p.x, p.y - r);
        ctx.lineTo(p.x + r * 0.35, p.y - r * 0.35);
        ctx.lineTo(p.x + r, p.y);
        ctx.lineTo(p.x + r * 0.35, p.y + r * 0.35);
        ctx.lineTo(p.x, p.y + r);
        ctx.lineTo(p.x - r * 0.35, p.y + r * 0.35);
        ctx.lineTo(p.x - r, p.y);
        ctx.lineTo(p.x - r * 0.35, p.y - r * 0.35);
        ctx.closePath();
        ctx.fill();
      }
    }
    ctx.restore();
  }

  private renderRpgScene(
    frame: InterpolatedRpgFrame,
    petRect: HitRect,
    frameIndex: number,
    nowMs: number,
    logicalWidth: number,
    logicalHeight: number,
  ): void {
    // 1. Draw compact Wave pill
    const palette = this.canvasPalette;
    this.ctx.save();
    this.ctx.font = palette.waveFont;
    const waveLabel = frame.isBossWave ? `BOSS W${frame.wave}` : `W${frame.wave}`;
    const textW = this.ctx.measureText(waveLabel).width;
    const pillW = textW + (palette.beveled ? 16 : 12);
    if (palette.beveled) {
      this.ctx.fillStyle = frame.isBossWave ? palette.bossWaveBg : palette.waveBg;
      this.ctx.fillRect(6, 4, pillW, 19);
      this.ctx.strokeStyle = "#101016";
      this.ctx.lineWidth = 2.5;
      this.ctx.strokeRect(5.5, 3.5, pillW + 1, 20);
      this.ctx.strokeStyle = palette.waveBorder;
      this.ctx.lineWidth = 1.25;
      this.ctx.strokeRect(6.5, 4.5, pillW - 1, 18);
      this.ctx.fillStyle = "#000000";
      this.ctx.fillText(waveLabel, 15, 17);
      this.ctx.fillStyle = frame.isBossWave ? palette.bossWaveText : palette.waveText;
      this.ctx.fillText(waveLabel, 14, 16);
    } else {
      this.ctx.fillStyle = frame.isBossWave ? palette.bossWaveBg : palette.waveBg;
      this.roundRect(6, 4, pillW, 18, 6);
      this.ctx.fill();
      this.ctx.fillStyle = palette.waveText;
      this.ctx.fillText(waveLabel, 12, 16);
    }
    this.ctx.restore();

    // 2. Draw Enemies
    for (const enemy of frame.enemies) {
      if (!enemy.alive && enemy.animState !== "defeated") {
        continue;
      }
      this.drawEnemy(enemy, frameIndex, logicalWidth, logicalHeight);
    }

    // 3. Draw Active Pet
    const petAnim = rpgAnimStateToSpriteState(frame.petAnimState);
    this.drawSprite(this.spriteImage, this.atlas, petAnim, frameIndex, petRect, false);

    if (this.showHealthBars) {
      this.drawHealthBar(
        petRect.x + 4,
        Math.max(2, petRect.y - 7),
        Math.max(28, petRect.width - 8),
        5,
        frame.petHpCurrent,
        frame.petHpMax,
        palette.petHpFill,
      );
    }

    // 4. Draw clickable Loot Chest if pending
    if (this.lootHitRect && frame.pendingLoot) {
      this.drawLootChest(this.lootHitRect, nowMs);
    }

    // 5. Draw floating damage & level-up numbers
    if (this.showDamageNumbers) {
      for (const ft of frame.floatingTexts) {
        const x = Math.min(logicalWidth - 20, Math.max(12, ft.xNormalized * logicalWidth));
        const y = Math.max(16, petRect.y - 10 - ft.progress * 26);
        const alpha = Math.max(0, 1 - ft.progress);
        this.ctx.save();
        this.ctx.globalAlpha = alpha;
        this.ctx.font = ft.isCrit || ft.isSkill ? palette.critFont : palette.damageFont;
        this.ctx.textAlign = "center";
        this.ctx.fillStyle = ft.targetIsPet
          ? "#f87171"
          : ft.isCrit
            ? "#fbbf24"
            : ft.isSkill
              ? palette.skillColor
              : "#ffffff";
        this.ctx.strokeStyle = "rgba(15, 23, 42, 0.9)";
        this.ctx.lineWidth = 2.5;
        this.ctx.strokeText(ft.text, x, y);
        this.ctx.fillText(ft.text, x, y);
        this.ctx.restore();
      }
    }
  }

  private drawEnemy(
    enemy: InterpolatedEnemy,
    frameIndex: number,
    logicalWidth: number,
    logicalHeight: number,
  ): void {
    const bossScaleBoost = enemy.isBoss ? 1.18 : 1.0;
    const cachedImg = this.enemySprites.get(enemy.spriteUrl);
    const useOwnSprite =
      !enemy.isShadowClone &&
      cachedImg !== undefined &&
      cachedImg.complete &&
      cachedImg.naturalWidth > 0;
    const img = useOwnSprite ? cachedImg : this.spriteImage;

    const enemyAtlas: SpriteAtlasConfig = useOwnSprite
      ? {
          atlasVersion: enemy.atlasVersion,
          cellWidth: enemy.cellWidth,
          cellHeight: enemy.cellHeight,
          columns: enemy.columns,
          rows: enemy.rows,
        }
      : {
          atlasVersion: this.atlas.atlasVersion,
          cellWidth: this.atlas.cellWidth,
          cellHeight: this.atlas.cellHeight,
          columns: this.atlas.columns,
          rows: this.atlas.rows,
        };

    const rect = computePetHitRect({
      canvasWidth: logicalWidth,
      canvasHeight: logicalHeight,
      cellWidth: enemyAtlas.cellWidth,
      cellHeight: enemyAtlas.cellHeight,
      spriteScale: this.spriteScale * bossScaleBoost,
      xNormalized: enemy.x,
    });

    const animState = rpgAnimStateToSpriteState(enemy.animState);
    this.drawSprite(img, enemyAtlas, animState, frameIndex, rect, enemy.isShadowClone, !enemy.alive);

    if (this.showHealthBars && enemy.alive) {
      this.drawHealthBar(
        rect.x + 4,
        Math.max(2, rect.y - 7),
        Math.max(28, rect.width - 8),
        5,
        enemy.hpCurrent,
        enemy.hpMax,
        enemy.isBoss ? "#f59e0b" : this.canvasPalette.enemyHpFill,
      );
    }
  }

  private drawSprite(
    image: HTMLImageElement | null,
    atlas: SpriteAtlasConfig,
    state: SpriteAnimationState,
    frameIndex: number,
    rect: HitRect,
    isShadowClone: boolean,
    faded = false,
  ): void {
    if (!image || !image.complete || image.naturalWidth === 0) {
      return;
    }
    const src = getSpriteSourceRect(atlas, state, frameIndex);

    this.ctx.save();
    if (faded) {
      this.ctx.globalAlpha = 0.45;
    }
    if (isShadowClone) {
      this.ctx.filter =
        "hue-rotate(245deg) saturate(1.8) brightness(0.65) drop-shadow(0 0 4px rgba(139,92,246,0.85))";
      this.ctx.translate(rect.x + rect.width, rect.y);
      this.ctx.scale(-1, 1);
      this.ctx.drawImage(
        image,
        src.sx,
        src.sy,
        src.sw,
        src.sh,
        0,
        0,
        rect.width,
        rect.height,
      );
    } else {
      this.ctx.drawImage(
        image,
        src.sx,
        src.sy,
        src.sw,
        src.sh,
        rect.x,
        rect.y,
        rect.width,
        rect.height,
      );
    }
    this.ctx.restore();
  }

  private drawHealthBar(
    x: number,
    y: number,
    width: number,
    height: number,
    current: number,
    max: number,
    fillColor: string,
  ): void {
    const ratio = max > 0 ? Math.min(1, Math.max(0, current / max)) : 0;
    this.ctx.save();
    this.ctx.fillStyle = this.canvasPalette.hpTrackBg;
    if (this.canvasPalette.hpBorder) {
      this.ctx.fillRect(x, y, width, height);
      this.ctx.strokeStyle = this.canvasPalette.hpBorder;
      this.ctx.lineWidth = 1;
      this.ctx.strokeRect(x - 0.5, y - 0.5, width + 1, height + 1);
      if (ratio > 0) {
        this.ctx.fillStyle = fillColor;
        this.ctx.fillRect(x + 1, y + 1, Math.max(2, (width - 2) * ratio), height - 2);
      }
    } else {
      this.roundRect(x, y, width, height, 2);
      this.ctx.fill();
      if (ratio > 0) {
        this.ctx.fillStyle = fillColor;
        this.roundRect(x + 1, y + 1, Math.max(2, (width - 2) * ratio), height - 2, 1.5);
        this.ctx.fill();
      }
    }
    this.ctx.restore();
  }

  private drawLootChest(rect: HitRect, nowMs: number): void {
    const bob = Math.sin(nowMs / 220) * 2.5;
    const x = rect.x;
    const y = rect.y + bob;
    const w = rect.width;
    const h = rect.height;

    this.ctx.save();
    // Glow
    this.ctx.shadowColor = "rgba(251, 191, 36, 0.85)";
    this.ctx.shadowBlur = 8;
    // Chest body
    this.ctx.fillStyle = "#b45309";
    this.roundRect(x + 2, y + 8, w - 4, h - 10, 4);
    this.ctx.fill();
    // Chest lid
    this.ctx.fillStyle = "#d97706";
    this.roundRect(x + 1, y + 4, w - 2, 9, 3);
    this.ctx.fill();
    // Gold trim + clasp
    this.ctx.strokeStyle = "#fde68a";
    this.ctx.lineWidth = 1.5;
    this.roundRect(x + 2, y + 4, w - 4, h - 6, 3);
    this.ctx.stroke();
    this.ctx.fillStyle = "#fef08a";
    this.ctx.fillRect(x + w / 2 - 2.5, y + 10, 5, 5);
    this.ctx.restore();
  }

  private roundRect(x: number, y: number, w: number, h: number, r: number): void {
    this.ctx.beginPath();
    this.ctx.moveTo(x + r, y);
    this.ctx.lineTo(x + w - r, y);
    this.ctx.quadraticCurveTo(x + w, y, x + w, y + r);
    this.ctx.lineTo(x + w, y + h - r);
    this.ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
    this.ctx.lineTo(x + r, y + h);
    this.ctx.quadraticCurveTo(x, y + h, x, y + h - r);
    this.ctx.lineTo(x, y + r);
    this.ctx.quadraticCurveTo(x, y, x + r, y);
    this.ctx.closePath();
  }
}
