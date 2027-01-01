use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::assets::parser::{
    rows_for_atlas_version, DEFAULT_CELL_HEIGHT, DEFAULT_CELL_WIDTH, DEFAULT_COLUMNS,
};
use crate::db::queries::{DiscoveredPet, PetState, RpgProfile};
use crate::ipc::types::PetAssetMeta;
use crate::sim::catalog::{roll_loot_drop, EquipmentType, StatBonus};
use crate::traits::RngSource;

pub const VICTORY_TICKS: u32 = 3;
pub const DEFEATED_TICKS: u32 = 6;
pub const LOOT_AUTO_CLAIM_TICKS: u32 = 60; // 30 seconds at 2 Hz
pub const CHARGE_SKILL_TICKS: u32 = 2;
pub const BOSS_TELEGRAPH_TICKS: u32 = 2;
pub const ATTACK_CADENCE_TICKS: u32 = 2;

pub const CRIT_MULTIPLIER: f64 = 1.75;
pub const SKILL_MULTIPLIER: f64 = 2.0;
pub const BOSS_TELEGRAPH_MULTIPLIER: f64 = 1.5;
pub const BASE_CRIT_CAP: f64 = 0.50;
pub const EFFECTIVE_CRIT_CAP: f64 = 0.95;

const PET_SPAWN_X: f64 = 0.14;
const ENEMY_SPAWN_X: f64 = 0.86;
const PET_MARCH_SPEED: f64 = 0.06;
const ENEMY_MARCH_SPEED: f64 = 0.04;

/// Codex/Petdex row-aligned RPG combat animation states (rows 0..=8).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum RpgAnimState {
    Resting,       // Row 0
    MarchingRight, // Row 1
    MarchingLeft,  // Row 2
    Victory,       // Row 3 (3 ticks)
    Attacking,     // Row 4 (every 2 ticks)
    Defeated,      // Row 5 (6 ticks)
    LootWaiting,   // Row 6 (30s auto-claim)
    ChargingSkill, // Row 7 (2 ticks -> 2.0x dmg)
    BossTelegraph, // Row 8 (2 ticks -> 1.5x dmg)
}

/// Active Enemy combatant in the current Wave.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct RpgEnemyState {
    pub id: u32,
    pub slug: String,
    pub display_name: String,
    pub sprite_url: String,
    pub atlas_version: u8,
    pub cell_width: u32,
    pub cell_height: u32,
    pub columns: u32,
    pub rows: u32,
    pub is_boss: bool,
    pub is_shadow_clone: bool,
    pub x: f64,
    pub hp_current: i32,
    pub hp_max: i32,
    pub attack: i32,
    pub defense: i32,
    #[ts(type = "number")]
    pub xp_reward: i64,
    #[ts(type = "number")]
    pub gold_reward: i64,
    pub anim_state: RpgAnimState,
    pub alive: bool,
}

/// Unclaimed Equipment loot drop waiting on the lane.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct PendingLootDrop {
    #[ts(type = "number")]
    pub drop_id: u64,
    pub item_id: String,
    pub item_name: String,
    pub item_type: EquipmentType,
    pub bonuses: StatBonus,
    pub x: f64,
    pub ticks_remaining: u32,
}

/// Result of claiming a pending Equipment loot drop.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct LootClaimResult {
    pub claimed: bool,
    pub item_id: Option<String>,
    pub item_name: Option<String>,
    pub item_type: Option<EquipmentType>,
}

/// Compact per-tick combat event for floating damage numbers, chimes, and UI feedback.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CombatEvent {
    Damage {
        target_is_pet: bool,
        enemy_id: Option<u32>,
        amount: i32,
        is_crit: bool,
        is_skill: bool,
        x: f64,
    },
    EnemyKo {
        enemy_id: u32,
        #[ts(type = "number")]
        xp_gained: i64,
        #[ts(type = "number")]
        gold_gained: i64,
        x: f64,
    },
    LevelUp {
        new_level: u32,
    },
    LootDropped {
        #[ts(type = "number")]
        drop_id: u64,
        item_name: String,
        x: f64,
    },
    LootClaimed {
        #[ts(type = "number")]
        drop_id: u64,
        item_id: String,
        item_name: String,
        auto_claimed: bool,
    },
    WaveCleared {
        wave: u32,
        next_wave: u32,
    },
    PetDefeated {
        previous_wave: u32,
        next_wave: u32,
    },
}

/// Full authoritative RPG snapshot emitted on mode switch, visibility resume, Pet switch, and Wave start.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct RpgSnapshot {
    #[ts(type = "number")]
    pub seq: u64,
    pub pet_slug: String,
    pub pet_level: u32,
    #[ts(type = "number")]
    pub pet_xp: i64,
    #[ts(type = "number")]
    pub pet_xp_next: i64,
    pub pet_x: f64,
    pub pet_hp_current: i32,
    pub pet_hp_max: i32,
    pub pet_effective_attack: i32,
    pub pet_effective_defense: i32,
    pub pet_effective_crit: f64,
    pub pet_anim_state: RpgAnimState,
    pub wave: u32,
    pub is_boss_wave: bool,
    pub highest_wave: u32,
    #[ts(type = "number")]
    pub gold: i64,
    pub total_kills: u32,
    pub enemies: Vec<RpgEnemyState>,
    pub pending_loot: Option<PendingLootDrop>,
    pub events: Vec<CombatEvent>,
}

/// Compact per-enemy delta inside `RpgTickDiff`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct RpgEnemyTickDelta {
    pub id: u32,
    pub x: f64,
    pub hp_current: i32,
    pub anim_state: RpgAnimState,
    pub alive: bool,
}

/// Compact 2 Hz state delta emitted over `rpg:tick` while RPG Mode is active and Overlay is visible.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct RpgTickDiff {
    #[ts(type = "number")]
    pub seq: u64,
    pub pet_x: f64,
    pub pet_hp_current: i32,
    pub pet_hp_max: i32,
    pub pet_level: u32,
    #[ts(type = "number")]
    pub pet_xp: i64,
    #[ts(type = "number")]
    pub pet_xp_next: i64,
    pub pet_anim_state: RpgAnimState,
    pub wave: u32,
    #[ts(type = "number")]
    pub gold: i64,
    pub enemies: Vec<RpgEnemyTickDelta>,
    pub pending_loot: Option<PendingLootDrop>,
    pub events: Vec<CombatEvent>,
}

/// Outcome of advancing the RPG simulation by one 2 Hz tick.
#[derive(Debug, Clone)]
pub struct RpgTickOutput {
    pub tick_diff: RpgTickDiff,
    /// When a new Wave spawns, a full `RpgSnapshot` should be emitted instead of just a tick diff.
    pub wave_snapshot: Option<RpgSnapshot>,
    /// True when a discrete milestone occurred (Enemy KO, level-up, Wave clear/defeat, loot claim).
    pub persist_needed: bool,
    /// Equipment auto-claimed on this tick that must be persisted to `inventory_items`.
    pub claimed_equipment: Vec<PendingLootDrop>,
}

/// Dynamic engagement distance in normalized `[0.0, 1.0]` lane units.
/// `d_engage = clamp(0.9 * sprite_width / overlay_width, 0.02, 0.35)`.
pub fn compute_engagement_distance(sprite_width: f64, overlay_width: f64) -> f64 {
    if !sprite_width.is_finite() || !overlay_width.is_finite() || overlay_width <= 0.0 {
        return 0.12;
    }
    ((0.9 * sprite_width) / overlay_width).clamp(0.02, 0.35)
}

/// Defense mitigation factor: `100 / (100 + 5 * DEF)`.
pub fn mitigation_factor(defense: i32) -> f64 {
    100.0 / (100.0 + 5.0 * (defense.max(0) as f64))
}

/// Combat damage formula: `max(1, floor(ATK * mitigation * crit_mult * skill_mult))`.
pub fn compute_damage(attack: i32, defense: i32, is_crit: bool, skill_mult: f64) -> i32 {
    let atk = attack.max(1) as f64;
    let crit_mult = if is_crit { CRIT_MULTIPLIER } else { 1.0 };
    let raw = atk * mitigation_factor(defense) * crit_mult * skill_mult.max(0.1);
    (raw.floor() as i32).max(1)
}

/// XP required to advance from `level` to `level + 1`: `floor(50 * L^1.5)`.
pub fn xp_for_next_level(level: u32) -> i64 {
    let l = level.max(1) as f64;
    (50.0 * l.powf(1.5)).floor() as i64
}

/// Wave enemy count: `1` for Boss Waves (`W % 5 == 0`), otherwise `1 + min(3, floor(W / 4))`.
pub fn wave_enemy_count(wave: u32) -> usize {
    let w = wave.max(1);
    if w.is_multiple_of(5) {
        1
    } else {
        (1 + (w / 4).min(3)) as usize
    }
}

/// Scaled stats for an Enemy spawned on `wave`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScaledEnemyStats {
    pub hp_max: i32,
    pub attack: i32,
    pub defense: i32,
    pub xp_reward: i64,
    pub gold_reward: i64,
    pub is_boss: bool,
}

pub fn scale_enemy_stats(wave: u32) -> ScaledEnemyStats {
    let w = wave.max(1);
    let is_boss = w.is_multiple_of(5);
    let exp = (w - 1) as i32;

    let base_hp = (35.0 * 1.18f64.powi(exp)).floor();
    let base_atk = (6.0 * 1.12f64.powi(exp)).floor();
    let base_def = (1.0 + 0.5 * f64::from(w - 1)).floor();
    let base_xp = (12.0 * 1.15f64.powi(exp)).floor();
    let base_gold = (5.0 * 1.14f64.powi(exp)).floor();

    let (hp_max, attack, defense, xp_reward, gold_reward) = if is_boss {
        (
            (base_hp * 2.5).floor() as i32,
            (base_atk * 1.4).floor() as i32,
            (base_def * 1.5).floor() as i32,
            (base_xp * 3.0).floor() as i64,
            (base_gold * 4.0).floor() as i64,
        )
    } else {
        (
            base_hp as i32,
            base_atk as i32,
            base_def as i32,
            base_xp as i64,
            base_gold as i64,
        )
    };

    ScaledEnemyStats {
        hp_max: hp_max.max(1),
        attack: attack.max(1),
        defense: defense.max(0),
        xp_reward: xp_reward.max(1),
        gold_reward: gold_reward.max(1),
        is_boss,
    }
}

/// Applies XP to `pet_state`, leveling up as many times as earned. Returns the number of levels gained.
pub fn apply_xp_and_level_ups(pet: &mut PetState, xp_gain: i64, equipment_hp_bonus: i32) -> u32 {
    if xp_gain <= 0 {
        return 0;
    }
    pet.xp += xp_gain;
    let mut levels_gained = 0;

    loop {
        let needed = xp_for_next_level(pet.level);
        if pet.xp < needed {
            break;
        }
        pet.xp -= needed;
        pet.level += 1;
        pet.hp_max += 15;
        pet.hp_current = pet.hp_max + equipment_hp_bonus.max(0);
        pet.base_attack += 3;
        pet.base_defense += 1;
        pet.crit_chance = (pet.crit_chance + 0.005).min(BASE_CRIT_CAP);
        levels_gained += 1;
    }

    levels_gained
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WavePhase {
    Fighting,
    LootWaiting,
    Victory { ticks_remaining: u32 },
    Defeated { ticks_remaining: u32 },
}

/// Pure 2 Hz Idle RPG simulation engine.
#[derive(Debug, Clone)]
pub struct RpgEngine {
    pet_state: PetState,
    pet_display_name: String,
    pet_sprite_url: String,
    pet_atlas_version: u8,
    pet_cell_width: u32,
    pet_cell_height: u32,
    pet_columns: u32,
    pet_rows: u32,
    equipment_bonuses: StatBonus,
    profile: RpgProfile,

    pet_x: f64,
    pet_anim_state: RpgAnimState,
    enemies: Vec<RpgEnemyState>,
    pending_loot: Option<PendingLootDrop>,
    phase: WavePhase,

    combat_tick_counter: u32,
    pet_attack_count: u32,
    pet_charge_ticks: u32,
    boss_attack_count: u32,
    boss_telegraph_ticks: u32,

    next_drop_id: u64,
    seq: u64,
}

impl RpgEngine {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        mut pet_state: PetState,
        pet_meta: &PetAssetMeta,
        equipment_bonuses: StatBonus,
        profile: RpgProfile,
        discovered_pets: &[DiscoveredPet],
        pet_meta_cache: &HashMap<String, PetAssetMeta>,
        excluded_enemy_slugs: &[String],
        rng: &mut dyn RngSource,
    ) -> Self {
        let effective_hp_max = (pet_state.hp_max + equipment_bonuses.hp_bonus).max(1);
        if pet_state.hp_current <= 0 || pet_state.hp_current > effective_hp_max {
            pet_state.hp_current = effective_hp_max;
        }
        pet_state.current_wave = pet_state.current_wave.max(1);

        let mut engine = Self {
            pet_state,
            pet_display_name: pet_meta.display_name.clone(),
            pet_sprite_url: pet_meta.sprite_url.clone(),
            pet_atlas_version: pet_meta.atlas_version,
            pet_cell_width: pet_meta.cell_width,
            pet_cell_height: pet_meta.cell_height,
            pet_columns: pet_meta.columns,
            pet_rows: pet_meta.rows,
            equipment_bonuses,
            profile,
            pet_x: PET_SPAWN_X,
            pet_anim_state: RpgAnimState::Resting,
            enemies: Vec::new(),
            pending_loot: None,
            phase: WavePhase::Fighting,
            combat_tick_counter: 0,
            pet_attack_count: 0,
            pet_charge_ticks: 0,
            boss_attack_count: 0,
            boss_telegraph_ticks: 0,
            next_drop_id: 1,
            seq: 1,
        };
        engine.spawn_wave(discovered_pets, pet_meta_cache, excluded_enemy_slugs, rng);
        engine
    }

    pub fn seq(&self) -> u64 {
        self.seq
    }

    pub fn pet_state(&self) -> &PetState {
        &self.pet_state
    }

    pub fn profile(&self) -> &RpgProfile {
        &self.profile
    }

    pub fn enemies(&self) -> &[RpgEnemyState] {
        &self.enemies
    }

    pub fn pending_loot(&self) -> Option<&PendingLootDrop> {
        self.pending_loot.as_ref()
    }

    pub fn effective_hp_max(&self) -> i32 {
        (self.pet_state.hp_max + self.equipment_bonuses.hp_bonus).max(1)
    }

    pub fn effective_attack(&self) -> i32 {
        (self.pet_state.base_attack + self.equipment_bonuses.attack_bonus).max(1)
    }

    pub fn effective_defense(&self) -> i32 {
        (self.pet_state.base_defense + self.equipment_bonuses.defense_bonus).max(0)
    }

    pub fn effective_crit_chance(&self) -> f64 {
        (self.pet_state.crit_chance + self.equipment_bonuses.crit_bonus).clamp(0.0, EFFECTIVE_CRIT_CAP)
    }

    /// Updates Equipment stat bonuses immediately (e.g., after `equip_item`).
    pub fn set_equipment_bonuses(&mut self, bonuses: StatBonus) {
        let prev_hp_max = self.effective_hp_max();
        self.equipment_bonuses = bonuses;
        let next_hp_max = self.effective_hp_max();
        if next_hp_max > prev_hp_max {
            self.pet_state.hp_current =
                (self.pet_state.hp_current + (next_hp_max - prev_hp_max)).min(next_hp_max);
        } else {
            self.pet_state.hp_current = self.pet_state.hp_current.min(next_hp_max).max(1);
        }
    }

    /// Switches the active Pet mid-wave: returns the outgoing `PetState` for persistence,
    /// any unclaimed `PendingLootDrop` to auto-claim so no loot is lost, and a fresh Wave
    /// snapshot at the incoming Pet's `current_wave`.
    #[allow(clippy::too_many_arguments)]
    pub fn switch_pet(
        &mut self,
        mut incoming_pet: PetState,
        incoming_meta: &PetAssetMeta,
        incoming_bonuses: StatBonus,
        discovered_pets: &[DiscoveredPet],
        pet_meta_cache: &HashMap<String, PetAssetMeta>,
        excluded_enemy_slugs: &[String],
        rng: &mut dyn RngSource,
    ) -> (PetState, Option<PendingLootDrop>, RpgSnapshot) {
        let outgoing = self.pet_state.clone();
        let auto_claimed_loot = self.pending_loot.take();
        incoming_pet.current_wave = incoming_pet.current_wave.max(1);
        let next_hp_max = (incoming_pet.hp_max + incoming_bonuses.hp_bonus).max(1);
        if incoming_pet.hp_current <= 0 || incoming_pet.hp_current > next_hp_max {
            incoming_pet.hp_current = next_hp_max;
        }

        self.pet_state = incoming_pet;
        self.pet_display_name = incoming_meta.display_name.clone();
        self.pet_sprite_url = incoming_meta.sprite_url.clone();
        self.pet_atlas_version = incoming_meta.atlas_version;
        self.pet_cell_width = incoming_meta.cell_width;
        self.pet_cell_height = incoming_meta.cell_height;
        self.pet_columns = incoming_meta.columns;
        self.pet_rows = incoming_meta.rows;
        self.equipment_bonuses = incoming_bonuses;

        self.spawn_wave(discovered_pets, pet_meta_cache, excluded_enemy_slugs, rng);
        let mut events = Vec::new();
        if let Some(ref loot) = auto_claimed_loot {
            events.push(CombatEvent::LootClaimed {
                drop_id: loot.drop_id,
                item_id: loot.item_id.clone(),
                item_name: loot.item_name.clone(),
                auto_claimed: true,
            });
        }
        let snapshot = self.snapshot_with_events(events);
        (outgoing, auto_claimed_loot, snapshot)
    }

    /// Builds a fresh authoritative `RpgSnapshot` with a new monotonic `seq`.
    pub fn build_snapshot(&mut self) -> RpgSnapshot {
        self.snapshot_with_events(Vec::new())
    }

    fn snapshot_with_events(&mut self, events: Vec<CombatEvent>) -> RpgSnapshot {
        self.seq += 1;
        RpgSnapshot {
            seq: self.seq,
            pet_slug: self.pet_state.pet_slug.clone(),
            pet_level: self.pet_state.level,
            pet_xp: self.pet_state.xp,
            pet_xp_next: xp_for_next_level(self.pet_state.level),
            pet_x: self.pet_x,
            pet_hp_current: self.pet_state.hp_current,
            pet_hp_max: self.effective_hp_max(),
            pet_effective_attack: self.effective_attack(),
            pet_effective_defense: self.effective_defense(),
            pet_effective_crit: self.effective_crit_chance(),
            pet_anim_state: self.pet_anim_state,
            wave: self.pet_state.current_wave,
            is_boss_wave: self.pet_state.current_wave.is_multiple_of(5),
            highest_wave: self.profile.highest_wave,
            gold: self.profile.gold,
            total_kills: self.profile.total_kills,
            enemies: self.enemies.clone(),
            pending_loot: self.pending_loot.clone(),
            events,
        }
    }

    /// Manually claims the pending loot drop matching `drop_id`.
    /// Returns the claimed `PendingLootDrop` so the caller can persist it to `inventory_items`.
    pub fn claim_loot(&mut self, drop_id: u64) -> Option<PendingLootDrop> {
        let matches = self
            .pending_loot
            .as_ref()
            .map(|loot| loot.drop_id == drop_id)
            .unwrap_or(false);

        if !matches {
            return None;
        }

        let claimed = self.pending_loot.take();
        if matches!(self.phase, WavePhase::LootWaiting) {
            self.phase = WavePhase::Victory {
                ticks_remaining: VICTORY_TICKS,
            };
            self.pet_anim_state = RpgAnimState::Victory;
        }
        claimed
    }

    /// Restores a claimed loot drop if persisting to SQLite fails so no item is lost.
    pub fn restore_loot(&mut self, drop: PendingLootDrop) {
        if self.pending_loot.is_none() {
            self.pending_loot = Some(drop);
            if matches!(self.phase, WavePhase::Victory { .. }) {
                self.phase = WavePhase::LootWaiting;
                self.pet_anim_state = RpgAnimState::LootWaiting;
            }
        }
    }

    fn spawn_wave(
        &mut self,
        discovered_pets: &[DiscoveredPet],
        pet_meta_cache: &HashMap<String, PetAssetMeta>,
        excluded_enemy_slugs: &[String],
        rng: &mut dyn RngSource,
    ) {
        let wave = self.pet_state.current_wave.max(1);
        self.profile.highest_wave = self.profile.highest_wave.max(wave);

        let stats = scale_enemy_stats(wave);
        let count = wave_enemy_count(wave);

        let eligible_packs: Vec<&DiscoveredPet> = discovered_pets
            .iter()
            .filter(|pack| {
                pack.is_available
                    && pack.use_as_enemy
                    && pack.slug != self.pet_state.pet_slug
                    && !excluded_enemy_slugs.iter().any(|ex| ex == &pack.slug)
            })
            .collect();

        self.enemies.clear();
        for idx in 0..count {
            let stagger = (idx as f64) * 0.06;
            let spawn_x = (ENEMY_SPAWN_X + stagger).min(0.96);

            let (
                slug,
                display_name,
                sprite_url,
                atlas_version,
                cell_width,
                cell_height,
                columns,
                rows,
                is_shadow_clone,
            ) = if eligible_packs.is_empty() {
                let shadow_name = if stats.is_boss {
                    format!("Shadow {} Boss", self.pet_display_name)
                } else {
                    format!("Shadow {}", self.pet_display_name)
                };
                (
                    self.pet_state.pet_slug.clone(),
                    shadow_name,
                    self.pet_sprite_url.clone(),
                    self.pet_atlas_version,
                    self.pet_cell_width,
                    self.pet_cell_height,
                    self.pet_columns,
                    self.pet_rows,
                    true,
                )
            } else {
                let pick = eligible_packs[(rng.next_u64() as usize) % eligible_packs.len()];
                let name = if stats.is_boss {
                    format!("Boss {}", pick.display_name)
                } else {
                    pick.display_name.clone()
                };
                let (cw, ch, cols, rows) = pet_meta_cache
                    .get(&pick.slug)
                    .map(|m| (m.cell_width, m.cell_height, m.columns, m.rows))
                    .unwrap_or((
                        DEFAULT_CELL_WIDTH,
                        DEFAULT_CELL_HEIGHT,
                        DEFAULT_COLUMNS,
                        rows_for_atlas_version(pick.atlas_version),
                    ));
                (
                    pick.slug.clone(),
                    name,
                    format!("pet-asset://localhost/{}/{}", pick.slug, pick.sprite_file),
                    pick.atlas_version,
                    cw,
                    ch,
                    cols,
                    rows,
                    false,
                )
            };

            self.enemies.push(RpgEnemyState {
                id: (idx + 1) as u32,
                slug,
                display_name,
                sprite_url,
                atlas_version,
                cell_width,
                cell_height,
                columns,
                rows,
                is_boss: stats.is_boss,
                is_shadow_clone,
                x: spawn_x,
                hp_current: stats.hp_max,
                hp_max: stats.hp_max,
                attack: stats.attack,
                defense: stats.defense,
                xp_reward: stats.xp_reward,
                gold_reward: stats.gold_reward,
                anim_state: RpgAnimState::Resting,
                alive: true,
            });
        }

        self.pet_x = PET_SPAWN_X;
        self.pet_anim_state = RpgAnimState::MarchingRight;
        self.phase = WavePhase::Fighting;
        self.combat_tick_counter = 0;
        self.pet_attack_count = 0;
        self.pet_charge_ticks = 0;
        self.boss_attack_count = 0;
        self.boss_telegraph_ticks = 0;
    }

    /// Advances the Idle RPG combat simulation by 1 tick (500 ms at 2 Hz).
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        engagement_distance: f64,
        auto_advance_waves: bool,
        discovered_pets: &[DiscoveredPet],
        pet_meta_cache: &HashMap<String, PetAssetMeta>,
        excluded_enemy_slugs: &[String],
        now_secs: i64,
        rng: &mut dyn RngSource,
    ) -> RpgTickOutput {
        let mut events = Vec::new();
        let mut persist_needed = false;
        let mut wave_snapshot = None;
        let mut claimed_equipment = Vec::new();

        // Tick down pending loot auto-claim timer only when auto_advance_waves is enabled
        if auto_advance_waves {
            if let Some(loot) = self.pending_loot.as_mut() {
                if loot.ticks_remaining > 1 {
                    loot.ticks_remaining -= 1;
                } else {
                    let claimed = self.pending_loot.take().unwrap();
                    events.push(CombatEvent::LootClaimed {
                        drop_id: claimed.drop_id,
                        item_id: claimed.item_id.clone(),
                        item_name: claimed.item_name.clone(),
                        auto_claimed: true,
                    });
                    claimed_equipment.push(claimed);
                    persist_needed = true;
                    if matches!(self.phase, WavePhase::LootWaiting) {
                        self.phase = WavePhase::Victory {
                            ticks_remaining: VICTORY_TICKS,
                        };
                        self.pet_anim_state = RpgAnimState::Victory;
                    }
                }
            }
        }

        match self.phase {
            WavePhase::Defeated { ticks_remaining } => {
                self.pet_anim_state = RpgAnimState::Defeated;
                if ticks_remaining > 1 {
                    self.phase = WavePhase::Defeated {
                        ticks_remaining: ticks_remaining - 1,
                    };
                } else {
                    let prev_wave = self.pet_state.current_wave;
                    let next_wave = prev_wave.saturating_sub(1).max(1);
                    self.pet_state.current_wave = next_wave;
                    self.pet_state.hp_current = self.effective_hp_max();
                    self.pet_state.updated_at = now_secs;
                    events.push(CombatEvent::PetDefeated {
                        previous_wave: prev_wave,
                        next_wave,
                    });
                    self.spawn_wave(discovered_pets, pet_meta_cache, excluded_enemy_slugs, rng);
                    persist_needed = true;
                    wave_snapshot = Some(self.snapshot_with_events(events.clone()));
                }
            }
            WavePhase::LootWaiting => {
                self.pet_anim_state = RpgAnimState::LootWaiting;
            }
            WavePhase::Victory { ticks_remaining } => {
                self.pet_anim_state = RpgAnimState::Victory;
                if ticks_remaining > 1 {
                    self.phase = WavePhase::Victory {
                        ticks_remaining: ticks_remaining - 1,
                    };
                } else {
                    let cleared_wave = self.pet_state.current_wave;
                    let next_wave = if auto_advance_waves {
                        cleared_wave + 1
                    } else {
                        cleared_wave
                    };
                    self.pet_state.current_wave = next_wave;
                    self.profile.highest_wave = self.profile.highest_wave.max(next_wave);
                    self.pet_state.updated_at = now_secs;
                    self.profile.updated_at = now_secs;
                    events.push(CombatEvent::WaveCleared {
                        wave: cleared_wave,
                        next_wave,
                    });
                    self.spawn_wave(discovered_pets, pet_meta_cache, excluded_enemy_slugs, rng);
                    persist_needed = true;
                    wave_snapshot = Some(self.snapshot_with_events(events.clone()));
                }
            }
            WavePhase::Fighting => {
                self.tick_fighting(
                    engagement_distance,
                    now_secs,
                    rng,
                    &mut events,
                    &mut persist_needed,
                );
            }
        }

        if wave_snapshot.is_none() {
            self.seq += 1;
        }

        let tick_diff = RpgTickDiff {
            seq: self.seq,
            pet_x: self.pet_x,
            pet_hp_current: self.pet_state.hp_current,
            pet_hp_max: self.effective_hp_max(),
            pet_level: self.pet_state.level,
            pet_xp: self.pet_state.xp,
            pet_xp_next: xp_for_next_level(self.pet_state.level),
            pet_anim_state: self.pet_anim_state,
            wave: self.pet_state.current_wave,
            gold: self.profile.gold,
            enemies: self
                .enemies
                .iter()
                .map(|e| RpgEnemyTickDelta {
                    id: e.id,
                    x: e.x,
                    hp_current: e.hp_current,
                    anim_state: e.anim_state,
                    alive: e.alive,
                })
                .collect(),
            pending_loot: self.pending_loot.clone(),
            events,
        };

        RpgTickOutput {
            tick_diff,
            wave_snapshot,
            persist_needed,
            claimed_equipment,
        }
    }

    fn tick_fighting(
        &mut self,
        engagement_distance: f64,
        now_secs: i64,
        rng: &mut dyn RngSource,
        events: &mut Vec<CombatEvent>,
        persist_needed: &mut bool,
    ) {
        let Some(target_idx) = self.enemies.iter().position(|e| e.alive) else {
            self.enter_wave_clear(now_secs, persist_needed);
            return;
        };

        let d_engage = engagement_distance.clamp(0.02, 0.35);
        let target_x = self.enemies[target_idx].x;
        let distance = (target_x - self.pet_x).abs();

        if distance > d_engage + 0.005 {
            // Advance Pet right and alive Enemies left until within engagement distance
            let desired_pet_x = (target_x - d_engage).max(0.05);
            self.pet_x = (self.pet_x + PET_MARCH_SPEED).min(desired_pet_x).min(0.95);
            self.pet_anim_state = RpgAnimState::MarchingRight;

            for (i, enemy) in self.enemies.iter_mut().enumerate() {
                if !enemy.alive {
                    enemy.anim_state = RpgAnimState::Defeated;
                    continue;
                }
                let slot_offset = ((i.saturating_sub(target_idx)) as f64) * 0.05;
                let min_enemy_x = (self.pet_x + d_engage + slot_offset).min(0.96);
                if enemy.x > min_enemy_x {
                    enemy.x = (enemy.x - ENEMY_MARCH_SPEED).max(min_enemy_x);
                    enemy.anim_state = RpgAnimState::MarchingLeft;
                } else {
                    enemy.anim_state = RpgAnimState::Resting;
                }
            }
            return;
        }

        // Engaged in combat
        self.combat_tick_counter += 1;

        // 1. Pet turn: handle ChargingSkill (2 ticks -> 2.0x dmg) or standard attack every 2 ticks
        let mut pet_skill_release = false;
        if self.pet_charge_ticks > 0 {
            self.pet_charge_ticks -= 1;
            if self.pet_charge_ticks == 0 {
                pet_skill_release = true;
            } else {
                self.pet_anim_state = RpgAnimState::ChargingSkill;
            }
        }

        let should_pet_attack =
            pet_skill_release || (self.pet_charge_ticks == 0 && self.combat_tick_counter % ATTACK_CADENCE_TICKS == 1);

        if should_pet_attack {
            if !pet_skill_release
                && self.pet_attack_count > 0
                && self.pet_attack_count.is_multiple_of(4)
            {
                // Begin charging a 2-tick skill
                self.pet_charge_ticks = CHARGE_SKILL_TICKS;
                self.pet_attack_count += 1;
                self.pet_anim_state = RpgAnimState::ChargingSkill;
            } else {
                let is_crit = rng.next_f64() < self.effective_crit_chance();
                let skill_mult = if pet_skill_release {
                    SKILL_MULTIPLIER
                } else {
                    1.0
                };
                let dmg = compute_damage(
                    self.effective_attack(),
                    self.enemies[target_idx].defense,
                    is_crit,
                    skill_mult,
                );
                let enemy = &mut self.enemies[target_idx];
                enemy.hp_current = (enemy.hp_current - dmg).max(0);
                self.pet_anim_state = RpgAnimState::Attacking;
                if !pet_skill_release {
                    self.pet_attack_count += 1;
                }

                events.push(CombatEvent::Damage {
                    target_is_pet: false,
                    enemy_id: Some(enemy.id),
                    amount: dmg,
                    is_crit,
                    is_skill: pet_skill_release,
                    x: enemy.x,
                });

                if enemy.hp_current <= 0 {
                    enemy.alive = false;
                    enemy.anim_state = RpgAnimState::Defeated;
                    let enemy_id = enemy.id;
                    let enemy_x = enemy.x;
                    let xp_reward = enemy.xp_reward;
                    let gold_reward = enemy.gold_reward;
                    let is_boss = enemy.is_boss;

                    self.profile.gold += gold_reward;
                    self.profile.total_kills += 1;
                    self.profile.updated_at = now_secs;
                    self.pet_state.updated_at = now_secs;
                    *persist_needed = true;

                    events.push(CombatEvent::EnemyKo {
                        enemy_id,
                        xp_gained: xp_reward,
                        gold_gained: gold_reward,
                        x: enemy_x,
                    });

                    let levels = apply_xp_and_level_ups(
                        &mut self.pet_state,
                        xp_reward,
                        self.equipment_bonuses.hp_bonus,
                    );
                    if levels > 0 {
                        events.push(CombatEvent::LevelUp {
                            new_level: self.pet_state.level,
                        });
                    }

                    // Roll loot drop (8% standard / 100% boss)
                    if self.pending_loot.is_none() {
                        if let Some(item) =
                            roll_loot_drop(self.pet_state.current_wave, is_boss, rng)
                        {
                            let drop_id = self.next_drop_id;
                            self.next_drop_id += 1;
                            let drop = PendingLootDrop {
                                drop_id,
                                item_id: item.item_id.to_string(),
                                item_name: item.name.to_string(),
                                item_type: item.item_type,
                                bonuses: item.bonuses,
                                x: enemy_x,
                                ticks_remaining: LOOT_AUTO_CLAIM_TICKS,
                            };
                            events.push(CombatEvent::LootDropped {
                                drop_id,
                                item_name: drop.item_name.clone(),
                                x: enemy_x,
                            });
                            self.pending_loot = Some(drop);
                        }
                    }

                    // Check if Wave is now cleared
                    if !self.enemies.iter().any(|e| e.alive) {
                        self.enter_wave_clear(now_secs, persist_needed);
                    }
                    return;
                }
            }
        } else if self.pet_charge_ticks == 0 {
            self.pet_anim_state = RpgAnimState::Resting;
        }

        // 2. Enemy turn (every 2 ticks, offset from Pet)
        let enemy_is_boss = self.enemies[target_idx].is_boss;
        let mut boss_telegraph_release = false;
        if enemy_is_boss && self.boss_telegraph_ticks > 0 {
            self.boss_telegraph_ticks -= 1;
            if self.boss_telegraph_ticks == 0 {
                boss_telegraph_release = true;
            } else {
                self.enemies[target_idx].anim_state = RpgAnimState::BossTelegraph;
            }
        }

        let should_enemy_attack = boss_telegraph_release
            || (self.boss_telegraph_ticks == 0
                && self.combat_tick_counter.is_multiple_of(ATTACK_CADENCE_TICKS));

        if should_enemy_attack {
            if enemy_is_boss
                && !boss_telegraph_release
                && self.boss_attack_count > 0
                && self.boss_attack_count.is_multiple_of(3)
            {
                self.boss_telegraph_ticks = BOSS_TELEGRAPH_TICKS;
                self.boss_attack_count += 1;
                self.enemies[target_idx].anim_state = RpgAnimState::BossTelegraph;
            } else {
                let mult = if boss_telegraph_release {
                    BOSS_TELEGRAPH_MULTIPLIER
                } else {
                    1.0
                };
                let dmg = compute_damage(
                    self.enemies[target_idx].attack,
                    self.effective_defense(),
                    false,
                    mult,
                );
                self.pet_state.hp_current = (self.pet_state.hp_current - dmg).max(0);
                self.enemies[target_idx].anim_state = RpgAnimState::Attacking;
                if enemy_is_boss && !boss_telegraph_release {
                    self.boss_attack_count += 1;
                }

                events.push(CombatEvent::Damage {
                    target_is_pet: true,
                    enemy_id: Some(self.enemies[target_idx].id),
                    amount: dmg,
                    is_crit: false,
                    is_skill: boss_telegraph_release,
                    x: self.pet_x,
                });

                if self.pet_state.hp_current <= 0 {
                    self.pet_state.total_losses += 1;
                    self.pet_state.updated_at = now_secs;
                    self.pet_anim_state = RpgAnimState::Defeated;
                    self.phase = WavePhase::Defeated {
                        ticks_remaining: DEFEATED_TICKS,
                    };
                    *persist_needed = true;
                }
            }
        } else if self.boss_telegraph_ticks == 0 {
            self.enemies[target_idx].anim_state = RpgAnimState::Resting;
        }
    }

    fn enter_wave_clear(&mut self, now_secs: i64, persist_needed: &mut bool) {
        self.pet_state.total_wins += 1;
        self.pet_state.updated_at = now_secs;
        *persist_needed = true;
        if self.pending_loot.is_some() {
            self.phase = WavePhase::LootWaiting;
            self.pet_anim_state = RpgAnimState::LootWaiting;
        } else {
            self.phase = WavePhase::Victory {
                ticks_remaining: VICTORY_TICKS,
            };
            self.pet_anim_state = RpgAnimState::Victory;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traits::SplitMix64Rng;

    fn sample_pet_state(slug: &str, wave: u32) -> PetState {
        PetState {
            pet_slug: slug.to_string(),
            level: 1,
            xp: 0,
            current_wave: wave,
            hp_current: 100,
            hp_max: 100,
            base_attack: 10,
            base_defense: 2,
            crit_chance: 0.05,
            total_wins: 0,
            total_losses: 0,
            updated_at: 1_700_000_000,
        }
    }

    fn sample_profile() -> RpgProfile {
        RpgProfile {
            gold: 0,
            focus_shards: 0,
            highest_wave: 1,
            total_kills: 0,
            updated_at: 1_700_000_000,
        }
    }

    fn sample_discovered(slug: &str, name: &str, use_as_enemy: bool) -> DiscoveredPet {
        DiscoveredPet {
            slug: slug.to_string(),
            display_name: name.to_string(),
            source_path: format!("C:\\pets\\{slug}"),
            atlas_version: 1,
            sprite_file: "spritesheet.png".to_string(),
            kind: Some("companion".to_string()),
            is_available: true,
            is_unlocked: true,
            use_as_enemy,
            last_seen_at: 1_700_000_000,
        }
    }

    #[test]
    fn combat_damage_mitigation_crit_and_minimum_floor_match_spec() {
        // DEF 0 -> mitigation 1.0 -> 10 dmg
        assert_eq!(compute_damage(10, 0, false, 1.0), 10);
        // DEF 20 -> 100 / (100 + 100) = 0.5 -> 20 * 0.5 = 10
        assert_eq!(compute_damage(20, 20, false, 1.0), 10);
        // Crit 1.75x -> floor(20 * 0.5 * 1.75) = 17
        assert_eq!(compute_damage(20, 20, true, 1.0), 17);
        // Skill 2.0x -> floor(20 * 0.5 * 2.0) = 20
        assert_eq!(compute_damage(20, 20, false, SKILL_MULTIPLIER), 20);
        // Huge DEF still deals minimum 1 damage
        assert_eq!(compute_damage(1, 9999, false, 1.0), 1);
    }

    #[test]
    fn level_up_scales_stats_heals_full_and_caps_base_crit_at_fifty_percent() {
        assert_eq!(xp_for_next_level(1), 50);
        assert_eq!(xp_for_next_level(2), 141); // floor(50 * 2^1.5) = floor(141.42) = 141

        let mut pet = sample_pet_state("default", 1);
        pet.hp_current = 25;
        let gained = apply_xp_and_level_ups(&mut pet, 50 + 141 + 10, 20);
        assert_eq!(gained, 2);
        assert_eq!(pet.level, 3);
        assert_eq!(pet.xp, 10);
        assert_eq!(pet.hp_max, 130);
        assert_eq!(pet.hp_current, 150); // full heal including +20 equipment HP bonus
        assert_eq!(pet.base_attack, 16);
        assert_eq!(pet.base_defense, 4);
        assert!((pet.crit_chance - 0.06).abs() < 1e-9);

        // Push crit past 0.50 cap
        pet.crit_chance = 0.498;
        let next_xp = xp_for_next_level(pet.level);
        apply_xp_and_level_ups(&mut pet, next_xp, 0);
        assert!((pet.crit_chance - 0.50).abs() < 1e-9);
    }

    #[test]
    fn wave_and_boss_scaling_match_architecture_formulas() {
        assert_eq!(wave_enemy_count(1), 1);
        assert_eq!(wave_enemy_count(4), 2);
        assert_eq!(wave_enemy_count(5), 1); // Boss wave
        assert_eq!(wave_enemy_count(12), 4);
        assert_eq!(wave_enemy_count(20), 1); // Boss wave

        let w1 = scale_enemy_stats(1);
        assert!(!w1.is_boss);
        assert_eq!(w1.hp_max, 35);
        assert_eq!(w1.attack, 6);
        assert_eq!(w1.defense, 1);
        assert_eq!(w1.xp_reward, 12);
        assert_eq!(w1.gold_reward, 5);

        let w5 = scale_enemy_stats(5);
        assert!(w5.is_boss);
        assert!(w5.hp_max > scale_enemy_stats(4).hp_max * 2);
        assert!(w5.gold_reward > scale_enemy_stats(4).gold_reward * 3);
    }

    #[test]
    fn dynamic_engagement_distance_adapts_across_full_half_quarter_widths() {
        let sprite_w = 192.0 * 0.35; // 67.2 px
        let d_full = compute_engagement_distance(sprite_w, 1920.0);
        let d_half = compute_engagement_distance(sprite_w, 960.0);
        let d_quarter = compute_engagement_distance(sprite_w, 480.0);

        assert!(d_full < d_half && d_half < d_quarter);
        assert!((0.02..=0.35).contains(&d_full));
        assert!((0.02..=0.35).contains(&d_quarter));

        // Clamping extremes
        assert_eq!(compute_engagement_distance(10.0, 5000.0), 0.02);
        assert_eq!(compute_engagement_distance(200.0, 300.0), 0.35);
    }

    #[test]
    fn shadow_clone_fallback_activates_when_no_other_eligible_packs_exist() {
        let mut rng = SplitMix64Rng::seeded(7);
        let default_only = vec![sample_discovered("default", "Tap Pet", true)];
        let default_meta = PetAssetMeta::default();
        let empty_cache = HashMap::new();

        let engine = RpgEngine::new(
            sample_pet_state("default", 1),
            &default_meta,
            StatBonus::default(),
            sample_profile(),
            &default_only,
            &empty_cache,
            &[],
            &mut rng,
        );
        assert_eq!(engine.enemies().len(), 1);
        assert!(engine.enemies()[0].is_shadow_clone);
        assert_eq!(engine.enemies()[0].slug, "default");

        // Adding an eligible pack spawns it instead of a Shadow Clone
        let with_fox = vec![
            sample_discovered("default", "Tap Pet", true),
            sample_discovered("pixel-fox", "Pixel Fox", true),
        ];
        let engine_with_enemy = RpgEngine::new(
            sample_pet_state("default", 1),
            &default_meta,
            StatBonus::default(),
            sample_profile(),
            &with_fox,
            &empty_cache,
            &[],
            &mut rng,
        );
        assert!(!engine_with_enemy.enemies()[0].is_shadow_clone);
        assert_eq!(engine_with_enemy.enemies()[0].slug, "pixel-fox");

        // Excluding pixel-fox falls back to Shadow Clone again
        let engine_excluded = RpgEngine::new(
            sample_pet_state("default", 1),
            &default_meta,
            StatBonus::default(),
            sample_profile(),
            &with_fox,
            &empty_cache,
            &["pixel-fox".to_string()],
            &mut rng,
        );
        assert!(engine_excluded.enemies()[0].is_shadow_clone);
    }

    #[test]
    fn defeat_waits_six_ticks_then_steps_back_wave_with_full_hp() {
        let mut rng = SplitMix64Rng::seeded(11);
        let packs = vec![sample_discovered("default", "Tap Pet", true)];
        let default_meta = PetAssetMeta::default();
        let empty_cache = HashMap::new();

        // Weak Pet on Wave 10 will lose quickly
        let mut pet = sample_pet_state("default", 10);
        pet.hp_current = 1;
        pet.hp_max = 100;
        pet.base_attack = 1;
        pet.base_defense = 0;

        let mut engine = RpgEngine::new(
            pet,
            &default_meta,
            StatBonus::default(),
            sample_profile(),
            &packs,
            &empty_cache,
            &[],
            &mut rng,
        );

        let mut saw_defeated_anim = 0;
        let mut stepped_back = false;
        for step in 0..80 {
            let out = engine.tick(
                0.15,
                true,
                &packs,
                &empty_cache,
                &[],
                1_700_000_000 + step,
                &mut rng,
            );
            if out.tick_diff.pet_anim_state == RpgAnimState::Defeated {
                saw_defeated_anim += 1;
            }
            if out
                .tick_diff
                .events
                .iter()
                .any(|e| matches!(e, CombatEvent::PetDefeated { previous_wave: 10, next_wave: 9 }))
            {
                stepped_back = true;
                assert_eq!(engine.pet_state().current_wave, 9);
                assert_eq!(engine.pet_state().hp_current, engine.effective_hp_max());
                assert!(out.wave_snapshot.is_some());
                assert!(out.persist_needed);
                break;
            }
        }
        assert!(stepped_back, "expected defeat step-back from wave 10 to 9");
        assert_eq!(saw_defeated_anim, DEFEATED_TICKS);
    }

    #[test]
    fn boss_clear_enters_loot_waiting_and_auto_claims_after_thirty_seconds() {
        let mut rng = SplitMix64Rng::seeded(55);
        let packs = vec![sample_discovered("default", "Tap Pet", true)];
        let empty_cache = HashMap::new();

        // Overpowered Pet on Boss Wave 5 clears in 1 hit and gets 100% Boss loot drop
        let mut pet = sample_pet_state("default", 5);
        pet.base_attack = 999;
        let default_meta = PetAssetMeta::default();
        let mut engine = RpgEngine::new(
            pet,
            &default_meta,
            StatBonus::default(),
            sample_profile(),
            &packs,
            &empty_cache,
            &[],
            &mut rng,
        );

        let mut saw_loot_waiting = false;
        let mut auto_claimed = false;
        let mut advanced_to_wave_6 = false;

        for step in 0..120 {
            let out = engine.tick(
                0.15,
                true,
                &packs,
                &empty_cache,
                &[],
                1_700_000_000 + step,
                &mut rng,
            );
            if out.tick_diff.pet_anim_state == RpgAnimState::LootWaiting {
                saw_loot_waiting = true;
            }
            if !out.claimed_equipment.is_empty() {
                auto_claimed = true;
            }
            if engine.pet_state().current_wave == 6 {
                advanced_to_wave_6 = true;
                break;
            }
        }

        assert!(saw_loot_waiting, "expected LootWaiting state after boss drop");
        assert!(auto_claimed, "expected 30s auto-claim to collect pending loot");
        assert!(advanced_to_wave_6, "expected auto_advance_waves to advance to Wave 6");
    }

    #[test]
    fn pending_loot_does_not_auto_claim_when_auto_advance_is_false_and_claims_explicitly() {
        let mut rng = SplitMix64Rng::seeded(55);
        let packs = vec![sample_discovered("default", "Tap Pet", true)];
        let empty_cache = HashMap::new();

        // Overpowered Pet on Boss Wave 5 clears in 1 hit and gets 100% Boss loot drop
        let mut pet = sample_pet_state("default", 5);
        pet.base_attack = 999;
        let default_meta = PetAssetMeta::default();
        let mut engine = RpgEngine::new(
            pet,
            &default_meta,
            StatBonus::default(),
            sample_profile(),
            &packs,
            &empty_cache,
            &[],
            &mut rng,
        );

        let mut drop_id = None;
        let mut step = 0i64;
        while step < 30 {
            let out = engine.tick(
                0.15,
                false,
                &packs,
                &empty_cache,
                &[],
                1_700_000_000 + step,
                &mut rng,
            );
            step += 1;
            assert!(
                out.claimed_equipment.is_empty(),
                "must not auto-claim loot while auto_advance_waves is false"
            );
            if let Some(loot) = engine.pending_loot() {
                drop_id = Some(loot.drop_id);
                break;
            }
        }
        let drop_id = drop_id.expect("expected Boss Wave 5 to drop Equipment");

        // Advance 70+ ticks (> LOOT_AUTO_CLAIM_TICKS == 60) with auto_advance_waves == false
        for _ in 0..70 {
            let out = engine.tick(
                0.15,
                false,
                &packs,
                &empty_cache,
                &[],
                1_700_000_000 + step,
                &mut rng,
            );
            step += 1;
            assert!(
                out.claimed_equipment.is_empty(),
                "must not auto-claim pending Equipment when auto_advance_waves is false"
            );
            assert_eq!(out.tick_diff.pet_anim_state, RpgAnimState::LootWaiting);
            assert!(engine.pending_loot().is_some());
        }

        // Explicitly claiming via claim_loot succeeds cleanly
        let claimed = engine
            .claim_loot(drop_id)
            .expect("expected explicit claim_loot to succeed");
        assert_eq!(claimed.drop_id, drop_id);
        assert!(engine.pending_loot().is_none());

        // Subsequent victory ticks complete and replay Wave 5 (since auto_advance_waves == false)
        for _ in 0..VICTORY_TICKS {
            let _ = engine.tick(
                0.15,
                false,
                &packs,
                &empty_cache,
                &[],
                1_700_000_000 + step,
                &mut rng,
            );
            step += 1;
        }
        assert_eq!(engine.pet_state().current_wave, 5);
    }

    #[test]
    fn mid_wave_pet_switch_returns_outgoing_state_and_spawns_incoming_wave() {
        let mut rng = SplitMix64Rng::seeded(77);
        let packs = vec![
            sample_discovered("default", "Tap Pet", true),
            sample_discovered("pixel-fox", "Pixel Fox", true),
        ];
        let empty_cache = HashMap::new();

        let default_meta = PetAssetMeta::default();
        let mut engine = RpgEngine::new(
            sample_pet_state("default", 3),
            &default_meta,
            StatBonus::default(),
            sample_profile(),
            &packs,
            &empty_cache,
            &[],
            &mut rng,
        );
        let prev_seq = engine.seq();

        let incoming = sample_pet_state("pixel-fox", 8);
        let fox_meta = PetAssetMeta::from_discovered(&packs[1]);
        let (outgoing, claimed_loot, snapshot) = engine.switch_pet(
            incoming,
            &fox_meta,
            StatBonus::new(10, 2, 0, 0.0),
            &packs,
            &empty_cache,
            &[],
            &mut rng,
        );

        assert_eq!(outgoing.pet_slug, "default");
        assert_eq!(outgoing.current_wave, 3);
        assert!(claimed_loot.is_none());
        assert_eq!(snapshot.pet_slug, "pixel-fox");
        assert_eq!(snapshot.wave, 8);
        assert!(snapshot.seq > prev_seq);
        assert_eq!(snapshot.pet_effective_attack, 20);
        // Active pet is pixel-fox, so default is now eligible as enemy
        assert_eq!(snapshot.enemies[0].slug, "default");
        assert!(!snapshot.enemies[0].is_shadow_clone);
    }

    #[test]
    fn mid_wave_pet_switch_auto_claims_pending_loot_instead_of_discarding() {
        let mut rng = SplitMix64Rng::seeded(55);
        let packs = vec![
            sample_discovered("default", "Tap Pet", true),
            sample_discovered("pixel-fox", "Pixel Fox", true),
        ];
        let empty_cache = HashMap::new();

        // Boss Wave 5 with overpowered pet guarantees a pending loot drop
        let mut pet = sample_pet_state("default", 5);
        pet.base_attack = 999;
        let default_meta = PetAssetMeta::default();
        let mut engine = RpgEngine::new(
            pet,
            &default_meta,
            StatBonus::default(),
            sample_profile(),
            &packs,
            &empty_cache,
            &[],
            &mut rng,
        );

        for step in 0..30 {
            let _ = engine.tick(
                0.15,
                false,
                &packs,
                &empty_cache,
                &[],
                1_700_000_000 + step,
                &mut rng,
            );
            if engine.pending_loot().is_some() {
                break;
            }
        }
        let expected_loot = engine
            .pending_loot()
            .expect("expected Boss Wave 5 to leave pending loot")
            .clone();

        let fox_meta = PetAssetMeta::from_discovered(&packs[1]);
        let (_outgoing, claimed_loot, snapshot) = engine.switch_pet(
            sample_pet_state("pixel-fox", 1),
            &fox_meta,
            StatBonus::default(),
            &packs,
            &empty_cache,
            &[],
            &mut rng,
        );

        let claimed = claimed_loot.expect("expected switch_pet to auto-claim pending loot");
        assert_eq!(claimed.drop_id, expected_loot.drop_id);
        assert_eq!(claimed.item_id, expected_loot.item_id);
        assert!(engine.pending_loot().is_none());
        assert!(snapshot.events.iter().any(|e| matches!(
            e,
            CombatEvent::LootClaimed { drop_id, auto_claimed: true, .. }
                if *drop_id == expected_loot.drop_id
        )));
    }
}
