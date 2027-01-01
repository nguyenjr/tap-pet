import { describe, expect, it } from "vitest";
import type { RpgSnapshot, RpgTickDiff } from "../types/ipc.generated";
import {
  computeLootChestHitRect,
  RPG_TICK_DURATION_MS,
  RpgInterpolator,
  rpgAnimStateToSpriteState,
} from "./rpgInterpolator";

function makeSnapshot(seq: number, petX = 0.2, enemyX = 0.8): RpgSnapshot {
  return {
    seq,
    pet_slug: "default",
    pet_level: 1,
    pet_xp: 0,
    pet_xp_next: 50,
    pet_x: petX,
    pet_hp_current: 100,
    pet_hp_max: 100,
    pet_effective_attack: 10,
    pet_effective_defense: 2,
    pet_effective_crit: 0.05,
    pet_anim_state: "marching_right",
    wave: 1,
    is_boss_wave: false,
    highest_wave: 1,
    gold: 0,
    total_kills: 0,
    enemies: [
      {
        id: 1,
        slug: "default",
        display_name: "Shadow Tap Pet",
        sprite_url: "pet-asset://localhost/default/spritesheet.png",
        atlas_version: 1,
        cell_width: 192,
        cell_height: 208,
        columns: 8,
        rows: 9,
        is_boss: false,
        is_shadow_clone: true,
        x: enemyX,
        hp_current: 35,
        hp_max: 35,
        attack: 6,
        defense: 1,
        xp_reward: 12,
        gold_reward: 5,
        anim_state: "marching_left",
        alive: true,
      },
    ],
    pending_loot: null,
    events: [],
  };
}

function makeTick(seq: number, petX: number, enemyX: number): RpgTickDiff {
  return {
    seq,
    pet_x: petX,
    pet_hp_current: 100,
    pet_hp_max: 100,
    pet_level: 1,
    pet_xp: 0,
    pet_xp_next: 50,
    pet_anim_state: "marching_right",
    wave: 1,
    gold: 0,
    enemies: [
      {
        id: 1,
        x: enemyX,
        hp_current: 35,
        anim_state: "marching_left",
        alive: true,
      },
    ],
    pending_loot: null,
    events: [],
  };
}

describe("RpgInterpolator", () => {
  it("linearly interpolates Pet and Enemy positions between 2 Hz ticks at 60 fps", () => {
    const interp = new RpgInterpolator();
    interp.applySnapshot(makeSnapshot(10, 0.2, 0.8), 1_000);

    const accepted = interp.applyTick(makeTick(11, 0.4, 0.6), 1_500);
    expect(accepted).toBe(true);

    // Midpoint (250 ms into 500 ms tick) -> halfway between 0.2..0.4 and 0.8..0.6
    const mid = interp.sample(1_500 + RPG_TICK_DURATION_MS / 2);
    expect(mid).not.toBeNull();
    expect(mid!.petX).toBeCloseTo(0.3, 5);
    expect(mid!.enemies[0].x).toBeCloseTo(0.7, 5);

    // At/past end of tick -> clamped to target positions
    const end = interp.sample(1_500 + RPG_TICK_DURATION_MS + 100);
    expect(end!.petX).toBeCloseTo(0.4, 5);
    expect(end!.enemies[0].x).toBeCloseTo(0.6, 5);
  });

  it("drops stale ticks whose seq is below the latest snapshot seq and snaps cleanly on resync", () => {
    const interp = new RpgInterpolator();
    // Simulate visibility resume arriving with authoritative snapshot seq = 50
    interp.applySnapshot(makeSnapshot(50, 0.55, 0.68), 10_000);

    // Stale tick from before hide (seq = 48) must be discarded
    expect(interp.applyTick(makeTick(48, 0.1, 0.9), 10_050)).toBe(false);
    // Duplicate seq = 50 must also be discarded
    expect(interp.applyTick(makeTick(50, 0.1, 0.9), 10_060)).toBe(false);

    const frame = interp.sample(10_100);
    expect(frame!.seq).toBe(50);
    expect(frame!.petX).toBeCloseTo(0.55, 5);
    expect(frame!.enemies[0].x).toBeCloseTo(0.68, 5);

    // Fresh tick seq = 51 is accepted
    expect(interp.applyTick(makeTick(51, 0.60, 0.66), 10_500)).toBe(true);
    expect(interp.sample(11_000)!.petX).toBeCloseTo(0.60, 5);
  });

  it("maps all 9 Codex RPG animation states and computes loot chest HitRect", () => {
    expect(rpgAnimStateToSpriteState("resting")).toBe("idle");
    expect(rpgAnimStateToSpriteState("marching_right")).toBe("running-right");
    expect(rpgAnimStateToSpriteState("marching_left")).toBe("running-left");
    expect(rpgAnimStateToSpriteState("victory")).toBe("waving");
    expect(rpgAnimStateToSpriteState("attacking")).toBe("jumping");
    expect(rpgAnimStateToSpriteState("defeated")).toBe("failed");
    expect(rpgAnimStateToSpriteState("loot_waiting")).toBe("waiting");
    expect(rpgAnimStateToSpriteState("charging_skill")).toBe("charging");
    expect(rpgAnimStateToSpriteState("boss_telegraph")).toBe("boss-telegraph");

    const rect = computeLootChestHitRect(
      {
        drop_id: 7,
        item_id: "weapon_wooden_twig",
        item_name: "Wooden Twig",
        item_type: "weapon",
        bonuses: { attack_bonus: 2, defense_bonus: 0, hp_bonus: 0, crit_bonus: 0 },
        x: 0.5,
        ticks_remaining: 40,
      },
      480,
      140,
    );
    expect(rect.id).toBe("loot:7");
    expect(rect.width).toBe(28);
    expect(rect.height).toBe(28);
    expect(rect.x).toBeCloseTo((480 - 28) * 0.5, 3);
  });
});
