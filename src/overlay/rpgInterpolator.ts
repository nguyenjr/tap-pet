import type {
  CombatEvent,
  HitRect,
  PendingLootDrop,
  RpgAnimState,
  RpgEnemyState,
  RpgSnapshot,
  RpgTickDiff,
} from "../types/ipc.generated";
import {
  type AtlasVersion,
  normalizeAtlasVersion,
  type SpriteAnimationState,
} from "./spriteMapper";

export const RPG_TICK_DURATION_MS = 500;
export const FLOATING_TEXT_DURATION_MS = 1000;
export const LOOT_CHEST_SIZE_PX = 28;

export interface FloatingCombatText {
  id: number;
  text: string;
  xNormalized: number;
  isCrit: boolean;
  isSkill: boolean;
  targetIsPet: boolean;
  createdAtMs: number;
  progress: number;
}

export interface InterpolatedEnemy {
  id: number;
  slug: string;
  displayName: string;
  spriteUrl: string;
  atlasVersion: AtlasVersion;
  cellWidth: number;
  cellHeight: number;
  columns: number;
  rows: number;
  isBoss: boolean;
  isShadowClone: boolean;
  x: number;
  hpCurrent: number;
  hpMax: number;
  animState: RpgAnimState;
  alive: boolean;
}

export interface InterpolatedRpgFrame {
  seq: number;
  petSlug: string;
  petLevel: number;
  petXp: number;
  petXpNext: number;
  petX: number;
  petHpCurrent: number;
  petHpMax: number;
  petAnimState: RpgAnimState;
  wave: number;
  isBossWave: boolean;
  gold: number;
  enemies: InterpolatedEnemy[];
  pendingLoot: PendingLootDrop | null;
  floatingTexts: FloatingCombatText[];
}

interface TrackedEnemy {
  meta: RpgEnemyState;
  prevX: number;
  targetX: number;
}

function clamp01(value: number): number {
  return Math.min(1, Math.max(0, value));
}

function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

export function rpgAnimStateToSpriteState(
  state: RpgAnimState,
): SpriteAnimationState {
  switch (state) {
    case "resting":
      return "idle";
    case "marching_right":
      return "running-right";
    case "marching_left":
      return "running-left";
    case "victory":
      return "waving";
    case "attacking":
      return "jumping";
    case "defeated":
      return "failed";
    case "loot_waiting":
      return "waiting";
    case "charging_skill":
      return "charging";
    case "boss_telegraph":
      return "boss-telegraph";
  }
}

export function computeLootChestHitRect(
  loot: PendingLootDrop,
  canvasWidth: number,
  canvasHeight: number,
): HitRect {
  const size = LOOT_CHEST_SIZE_PX;
  const maxTravel = Math.max(0, canvasWidth - size);
  const x = clamp01(loot.x) * maxTravel;
  const y = Math.max(0, canvasHeight - size - 4);
  return {
    id: `loot:${loot.drop_id}`,
    x,
    y,
    width: size,
    height: size,
  };
}

/**
 * Pure 60 fps interpolator bridging Rust's 2 Hz `rpg:snapshot` / `rpg:tick` events
 * to smooth Canvas 2D rendering, enforcing monotonic `seq` snapshot resync ordering.
 */
export class RpgInterpolator {
  private latestSnapshotSeq: number | null = null;
  private latestSeq = 0;
  private tickStartMs = 0;

  private petSlug = "default";
  private petLevel = 1;
  private petXp = 0;
  private petXpNext = 50;
  private petPrevX = 0.14;
  private petTargetX = 0.14;
  private petHpCurrent = 100;
  private petHpMax = 100;
  private petAnimState: RpgAnimState = "resting";

  private wave = 1;
  private isBossWave = false;
  private gold = 0;

  private enemies: TrackedEnemy[] = [];
  private pendingLoot: PendingLootDrop | null = null;
  private floatingTexts: FloatingCombatText[] = [];
  private nextFloatingId = 1;

  public clear(): void {
    this.latestSnapshotSeq = null;
    this.latestSeq = 0;
    this.enemies = [];
    this.pendingLoot = null;
    this.floatingTexts = [];
  }

  public applySnapshot(snapshot: RpgSnapshot, nowMs: number): void {
    this.latestSnapshotSeq = snapshot.seq;
    this.latestSeq = snapshot.seq;
    this.tickStartMs = nowMs;

    this.petSlug = snapshot.pet_slug;
    this.petLevel = snapshot.pet_level;
    this.petXp = snapshot.pet_xp;
    this.petXpNext = snapshot.pet_xp_next;
    this.petPrevX = snapshot.pet_x;
    this.petTargetX = snapshot.pet_x;
    this.petHpCurrent = snapshot.pet_hp_current;
    this.petHpMax = snapshot.pet_hp_max;
    this.petAnimState = snapshot.pet_anim_state;

    this.wave = snapshot.wave;
    this.isBossWave = snapshot.is_boss_wave;
    this.gold = snapshot.gold;

    this.enemies = snapshot.enemies.map((e) => ({
      meta: { ...e },
      prevX: e.x,
      targetX: e.x,
    }));
    this.pendingLoot = snapshot.pending_loot ? { ...snapshot.pending_loot } : null;

    this.ingestEvents(snapshot.events, nowMs);
  }

  /**
   * Applies a 2 Hz `RpgTickDiff`. Drops stale ticks where `tick.seq < latestSnapshotSeq`
   * or `tick.seq <= latestSeq`. Returns `true` if accepted.
   */
  public applyTick(tick: RpgTickDiff, nowMs: number): boolean {
    if (
      this.latestSnapshotSeq === null ||
      tick.seq < this.latestSnapshotSeq ||
      tick.seq <= this.latestSeq
    ) {
      return false;
    }

    const alpha = clamp01((nowMs - this.tickStartMs) / RPG_TICK_DURATION_MS);
    this.petPrevX = lerp(this.petPrevX, this.petTargetX, alpha);
    this.petTargetX = tick.pet_x;

    this.petHpCurrent = tick.pet_hp_current;
    this.petHpMax = tick.pet_hp_max;
    this.petLevel = tick.pet_level;
    this.petXp = tick.pet_xp;
    this.petXpNext = tick.pet_xp_next;
    this.petAnimState = tick.pet_anim_state;
    this.wave = tick.wave;
    this.isBossWave = tick.wave % 5 === 0;
    this.gold = tick.gold;
    this.pendingLoot = tick.pending_loot ? { ...tick.pending_loot } : null;

    for (const delta of tick.enemies) {
      const tracked = this.enemies.find((e) => e.meta.id === delta.id);
      if (tracked) {
        tracked.prevX = lerp(tracked.prevX, tracked.targetX, alpha);
        tracked.targetX = delta.x;
        tracked.meta.x = delta.x;
        tracked.meta.hp_current = delta.hp_current;
        tracked.meta.anim_state = delta.anim_state;
        tracked.meta.alive = delta.alive;
      }
    }

    this.latestSeq = tick.seq;
    this.tickStartMs = nowMs;
    this.ingestEvents(tick.events, nowMs);
    return true;
  }

  public sample(nowMs: number): InterpolatedRpgFrame | null {
    if (this.latestSnapshotSeq === null) {
      return null;
    }

    const alpha = clamp01((nowMs - this.tickStartMs) / RPG_TICK_DURATION_MS);
    const petX = lerp(this.petPrevX, this.petTargetX, alpha);

    const enemies: InterpolatedEnemy[] = this.enemies.map((e) => ({
      id: e.meta.id,
      slug: e.meta.slug,
      displayName: e.meta.display_name,
      spriteUrl: e.meta.sprite_url,
      atlasVersion: normalizeAtlasVersion(e.meta.atlas_version),
      cellWidth: e.meta.cell_width,
      cellHeight: e.meta.cell_height,
      columns: e.meta.columns,
      rows: e.meta.rows,
      isBoss: e.meta.is_boss,
      isShadowClone: e.meta.is_shadow_clone,
      x: lerp(e.prevX, e.targetX, alpha),
      hpCurrent: e.meta.hp_current,
      hpMax: e.meta.hp_max,
      animState: e.meta.anim_state,
      alive: e.meta.alive,
    }));

    this.floatingTexts = this.floatingTexts
      .map((item) => ({
        ...item,
        progress: (nowMs - item.createdAtMs) / FLOATING_TEXT_DURATION_MS,
      }))
      .filter((item) => item.progress >= 0 && item.progress < 1);

    return {
      seq: this.latestSeq,
      petSlug: this.petSlug,
      petLevel: this.petLevel,
      petXp: this.petXp,
      petXpNext: this.petXpNext,
      petX,
      petHpCurrent: this.petHpCurrent,
      petHpMax: this.petHpMax,
      petAnimState: this.petAnimState,
      wave: this.wave,
      isBossWave: this.isBossWave,
      gold: this.gold,
      enemies,
      pendingLoot: this.pendingLoot,
      floatingTexts: this.floatingTexts,
    };
  }

  private ingestEvents(events: readonly CombatEvent[], nowMs: number): void {
    for (const ev of events) {
      if (ev.kind === "damage") {
        const prefix = ev.is_crit ? "!" : "";
        this.floatingTexts.push({
          id: this.nextFloatingId++,
          text: `${ev.target_is_pet ? "-" : ""}${ev.amount}${prefix}`,
          xNormalized: ev.x,
          isCrit: ev.is_crit,
          isSkill: ev.is_skill,
          targetIsPet: ev.target_is_pet,
          createdAtMs: nowMs,
          progress: 0,
        });
      } else if (ev.kind === "level_up") {
        this.floatingTexts.push({
          id: this.nextFloatingId++,
          text: `LVL ${ev.new_level}!`,
          xNormalized: this.petTargetX,
          isCrit: true,
          isSkill: true,
          targetIsPet: false,
          createdAtMs: nowMs,
          progress: 0,
        });
      }
    }
  }
}
