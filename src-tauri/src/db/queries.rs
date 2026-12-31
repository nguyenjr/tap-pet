use std::collections::HashSet;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::notifications::reminders::{ReminderInput, ReminderRecord, ScheduleType};
use crate::sim::catalog::{EquipmentType, StatBonus};

/// Indexed Pet Pack row persisted in `discovered_pets`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct DiscoveredPet {
    pub slug: String,
    pub display_name: String,
    pub source_path: String,
    pub atlas_version: u8,
    pub sprite_file: String,
    pub kind: Option<String>,
    pub is_available: bool,
    pub is_unlocked: bool,
    pub use_as_enemy: bool,
    #[ts(type = "number")]
    pub last_seen_at: i64,
}

/// Persistent per-Pet progression row in `pet_state`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct PetState {
    pub pet_slug: String,
    pub level: u32,
    #[ts(type = "number")]
    pub xp: i64,
    pub current_wave: u32,
    pub hp_current: i32,
    pub hp_max: i32,
    pub base_attack: i32,
    pub base_defense: i32,
    pub crit_chance: f64,
    pub total_wins: u32,
    pub total_losses: u32,
    #[ts(type = "number")]
    pub updated_at: i64,
}

/// Global RPG economy & records singleton in `rpg_profile`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct RpgProfile {
    #[ts(type = "number")]
    pub gold: i64,
    #[ts(type = "number")]
    pub focus_shards: i64,
    pub highest_wave: u32,
    pub total_kills: u32,
    #[ts(type = "number")]
    pub updated_at: i64,
}

/// Daily aggregated Input Bucket totals for the 365-day activity heatmap.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct DailyActivityPoint {
    /// UTC date formatted as `YYYY-MM-DD`.
    pub date: String,
    #[ts(type = "number")]
    pub keys: i64,
    #[ts(type = "number")]
    pub clicks: i64,
}

/// Hourly aggregated Input Bucket totals (`0..=23` UTC) for peak focus hour charts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct HourlyActivityPoint {
    pub hour: u8,
    #[ts(type = "number")]
    pub keys: i64,
    #[ts(type = "number")]
    pub clicks: i64,
}

/// Rollup statistics computed from `input_buckets` over a requested day range.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct ActivityStats {
    #[ts(type = "number")]
    pub total_keys: i64,
    #[ts(type = "number")]
    pub total_clicks: i64,
    pub daily_heatmap: Vec<DailyActivityPoint>,
    pub peak_hours: Vec<HourlyActivityPoint>,
    #[ts(type = "number")]
    pub companion_keys: i64,
    #[ts(type = "number")]
    pub companion_clicks: i64,
    #[ts(type = "number")]
    pub rpg_keys: i64,
    #[ts(type = "number")]
    pub rpg_clicks: i64,
}

/// Synchronizes discovered Pet Packs into `discovered_pets`.
///
/// Packs present in `packs` are upserted with `is_available = 1` (preserving `is_unlocked` and
/// `use_as_enemy`). Any previously indexed non-`"default"` pack absent from `packs` is soft-deleted
/// (`is_available = 0`) without deleting rows or touching `pet_state`.
pub fn sync_discovered_pets(
    conn: &mut Connection,
    packs: &[DiscoveredPet],
    now_secs: i64,
) -> rusqlite::Result<Vec<DiscoveredPet>> {
    let tx = conn.transaction()?;

    let present_slugs: HashSet<&str> = packs.iter().map(|p| p.slug.as_str()).collect();

    {
        let mut upsert_stmt = tx.prepare(
            r#"
            INSERT INTO discovered_pets (
                slug, display_name, source_path, atlas_version, sprite_file,
                kind, is_available, is_unlocked, use_as_enemy, last_seen_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?9)
            ON CONFLICT(slug) DO UPDATE SET
                display_name  = excluded.display_name,
                source_path   = excluded.source_path,
                atlas_version = excluded.atlas_version,
                sprite_file   = excluded.sprite_file,
                kind          = excluded.kind,
                is_available  = 1,
                last_seen_at  = excluded.last_seen_at
            "#,
        )?;

        for pack in packs {
            upsert_stmt.execute(params![
                pack.slug,
                pack.display_name,
                pack.source_path,
                i64::from(pack.atlas_version),
                pack.sprite_file,
                pack.kind,
                if pack.is_unlocked { 1 } else { 0 },
                if pack.use_as_enemy { 1 } else { 0 },
                now_secs,
            ])?;
        }
    }

    // Soft-delete any missing packs (never deleting rows, never marking "default" unavailable).
    let existing_slugs: Vec<String> = {
        let mut stmt = tx.prepare("SELECT slug FROM discovered_pets WHERE is_available = 1")?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };

    {
        let mut mark_unavailable =
            tx.prepare("UPDATE discovered_pets SET is_available = 0 WHERE slug = ?1")?;
        for slug in existing_slugs {
            if slug != "default" && !present_slugs.contains(slug.as_str()) {
                mark_unavailable.execute([&slug])?;
            }
        }
    }

    tx.commit()?;
    list_discovered_pets(conn)
}

pub fn list_discovered_pets(conn: &Connection) -> rusqlite::Result<Vec<DiscoveredPet>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT slug, display_name, source_path, atlas_version, sprite_file,
               kind, is_available, is_unlocked, use_as_enemy, last_seen_at
        FROM discovered_pets
        ORDER BY CASE WHEN slug = 'default' THEN 0 ELSE 1 END, display_name ASC
        "#,
    )?;

    let rows = stmt.query_map([], |row| {
        Ok(DiscoveredPet {
            slug: row.get(0)?,
            display_name: row.get(1)?,
            source_path: row.get(2)?,
            atlas_version: row.get::<_, i64>(3)?.clamp(1, 2) as u8,
            sprite_file: row.get(4)?,
            kind: row.get(5)?,
            is_available: row.get::<_, i64>(6)? != 0,
            is_unlocked: row.get::<_, i64>(7)? != 0,
            use_as_enemy: row.get::<_, i64>(8)? != 0,
            last_seen_at: row.get(9)?,
        })
    })?;

    rows.collect()
}

/// Fetches persistent progression for `pet_slug`, creating a default level-1 row if absent.
pub fn get_or_create_pet_state(
    conn: &Connection,
    pet_slug: &str,
    now_secs: i64,
) -> rusqlite::Result<PetState> {
    conn.execute(
        r#"
        INSERT OR IGNORE INTO pet_state (
            pet_slug, level, xp, current_wave, hp_current, hp_max,
            base_attack, base_defense, crit_chance, total_wins, total_losses, updated_at
        )
        VALUES (?1, 1, 0, 1, 100, 100, 10, 2, 0.05, 0, 0, ?2)
        "#,
        params![pet_slug, now_secs],
    )?;

    conn.query_row(
        r#"
        SELECT pet_slug, level, xp, current_wave, hp_current, hp_max,
               base_attack, base_defense, crit_chance, total_wins, total_losses, updated_at
        FROM pet_state
        WHERE pet_slug = ?1
        "#,
        [pet_slug],
        |row| {
            Ok(PetState {
                pet_slug: row.get(0)?,
                level: row.get::<_, i64>(1)?.max(1) as u32,
                xp: row.get(2)?,
                current_wave: row.get::<_, i64>(3)?.max(1) as u32,
                hp_current: row.get(4)?,
                hp_max: row.get(5)?,
                base_attack: row.get(6)?,
                base_defense: row.get(7)?,
                crit_chance: row.get(8)?,
                total_wins: row.get::<_, i64>(9)?.max(0) as u32,
                total_losses: row.get::<_, i64>(10)?.max(0) as u32,
                updated_at: row.get(11)?,
            })
        },
    )
}

pub fn save_pet_state(conn: &Connection, state: &PetState) -> rusqlite::Result<()> {
    conn.execute(
        r#"
        INSERT INTO pet_state (
            pet_slug, level, xp, current_wave, hp_current, hp_max,
            base_attack, base_defense, crit_chance, total_wins, total_losses, updated_at
        )
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
        ON CONFLICT(pet_slug) DO UPDATE SET
            level        = excluded.level,
            xp           = excluded.xp,
            current_wave = excluded.current_wave,
            hp_current   = excluded.hp_current,
            hp_max       = excluded.hp_max,
            base_attack  = excluded.base_attack,
            base_defense = excluded.base_defense,
            crit_chance  = excluded.crit_chance,
            total_wins   = excluded.total_wins,
            total_losses = excluded.total_losses,
            updated_at   = excluded.updated_at
        "#,
        params![
            state.pet_slug,
            i64::from(state.level),
            state.xp,
            i64::from(state.current_wave),
            state.hp_current,
            state.hp_max,
            state.base_attack,
            state.base_defense,
            state.crit_chance,
            i64::from(state.total_wins),
            i64::from(state.total_losses),
            state.updated_at,
        ],
    )?;
    Ok(())
}

pub fn get_rpg_profile(conn: &Connection) -> rusqlite::Result<RpgProfile> {
    conn.query_row(
        "SELECT gold, focus_shards, highest_wave, total_kills, updated_at FROM rpg_profile WHERE id = 1",
        [],
        |row| {
            Ok(RpgProfile {
                gold: row.get(0)?,
                focus_shards: row.get(1)?,
                highest_wave: row.get::<_, i64>(2)?.max(1) as u32,
                total_kills: row.get::<_, i64>(3)?.max(0) as u32,
                updated_at: row.get(4)?,
            })
        },
    )
}

pub fn save_rpg_profile(conn: &Connection, profile: &RpgProfile) -> rusqlite::Result<()> {
    conn.execute(
        r#"
        UPDATE rpg_profile
        SET gold = ?1,
            focus_shards = ?2,
            highest_wave = ?3,
            total_kills = ?4,
            updated_at = ?5
        WHERE id = 1
        "#,
        params![
            profile.gold,
            profile.focus_shards,
            i64::from(profile.highest_wave.max(1)),
            i64::from(profile.total_kills),
            profile.updated_at,
        ],
    )?;
    Ok(())
}

/// Stackable Equipment inventory item persisted in `inventory_items`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct InventoryItem {
    pub item_id: String,
    pub item_type: String,
    pub name: String,
    pub quantity: u32,
    pub equipped_count: u32,
    pub stat_bonus: StatBonus,
    #[ts(type = "number")]
    pub acquired_at: i64,
}

/// Per-Pet Equipment slot assignment persisted in `equipped_items`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct EquippedItem {
    pub pet_slug: String,
    pub slot: String,
    pub item_id: String,
    #[ts(type = "number")]
    pub equipped_at: i64,
}

/// Adds 1 copy of an Equipment item into `inventory_items` (stacking quantity on conflict).
pub fn add_inventory_item(
    conn: &Connection,
    item_id: &str,
    item_type: EquipmentType,
    name: &str,
    stat_bonus: &StatBonus,
    now_secs: i64,
) -> rusqlite::Result<InventoryItem> {
    let bonus_json = serde_json::to_string(stat_bonus).unwrap_or_else(|_| "{}".to_string());
    conn.execute(
        r#"
        INSERT INTO inventory_items (item_id, item_type, name, quantity, stat_bonus_json, acquired_at)
        VALUES (?1, ?2, ?3, 1, ?4, ?5)
        ON CONFLICT(item_id) DO UPDATE SET
            quantity = inventory_items.quantity + 1,
            name = excluded.name,
            stat_bonus_json = excluded.stat_bonus_json
        "#,
        params![item_id, item_type.as_db_str(), name, bonus_json, now_secs],
    )?;

    conn.query_row(
        r#"
        SELECT i.item_id, i.item_type, i.name, i.quantity, i.stat_bonus_json, i.acquired_at,
               (SELECT COUNT(*) FROM equipped_items e WHERE e.item_id = i.item_id) AS eq_cnt
        FROM inventory_items i
        WHERE i.item_id = ?1
        "#,
        [item_id],
        |row| {
            let bonus_raw: Option<String> = row.get(4)?;
            let stat_bonus = bonus_raw
                .as_deref()
                .and_then(|s| serde_json::from_str::<StatBonus>(s).ok())
                .unwrap_or_default();
            Ok(InventoryItem {
                item_id: row.get(0)?,
                item_type: row.get(1)?,
                name: row.get(2)?,
                quantity: row.get::<_, i64>(3)?.max(0) as u32,
                equipped_count: row.get::<_, i64>(6)?.max(0) as u32,
                stat_bonus,
                acquired_at: row.get(5)?,
            })
        },
    )
}

pub fn list_inventory_items(conn: &Connection) -> rusqlite::Result<Vec<InventoryItem>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT i.item_id, i.item_type, i.name, i.quantity, i.stat_bonus_json, i.acquired_at,
               (SELECT COUNT(*) FROM equipped_items e WHERE e.item_id = i.item_id) AS eq_cnt
        FROM inventory_items i
        ORDER BY i.item_type ASC, i.name ASC
        "#,
    )?;

    let rows = stmt.query_map([], |row| {
        let bonus_raw: Option<String> = row.get(4)?;
        let stat_bonus = bonus_raw
            .as_deref()
            .and_then(|s| serde_json::from_str::<StatBonus>(s).ok())
            .unwrap_or_default();
        Ok(InventoryItem {
            item_id: row.get(0)?,
            item_type: row.get(1)?,
            name: row.get(2)?,
            quantity: row.get::<_, i64>(3)?.max(0) as u32,
            equipped_count: row.get::<_, i64>(6)?.max(0) as u32,
            stat_bonus,
            acquired_at: row.get(5)?,
        })
    })?;
    rows.collect()
}

pub fn list_equipped_items(
    conn: &Connection,
    pet_slug: Option<&str>,
) -> rusqlite::Result<Vec<EquippedItem>> {
    if let Some(slug) = pet_slug {
        let mut stmt = conn.prepare(
            r#"
            SELECT pet_slug, slot, item_id, equipped_at
            FROM equipped_items
            WHERE pet_slug = ?1
            ORDER BY slot ASC
            "#,
        )?;
        let rows = stmt.query_map([slug], |row| {
            Ok(EquippedItem {
                pet_slug: row.get(0)?,
                slot: row.get(1)?,
                item_id: row.get(2)?,
                equipped_at: row.get(3)?,
            })
        })?;
        rows.collect()
    } else {
        let mut stmt = conn.prepare(
            r#"
            SELECT pet_slug, slot, item_id, equipped_at
            FROM equipped_items
            ORDER BY pet_slug ASC, slot ASC
            "#,
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(EquippedItem {
                pet_slug: row.get(0)?,
                slot: row.get(1)?,
                item_id: row.get(2)?,
                equipped_at: row.get(3)?,
            })
        })?;
        rows.collect()
    }
}

/// Equips or unequips an Equipment item for `pet_slug` in `slot` (`"weapon"` or `"charm"`).
/// Enforces `equipped_count <= inventory_items.quantity` atomically inside a transaction.
pub fn equip_item(
    conn: &mut Connection,
    pet_slug: &str,
    slot: &str,
    item_id: Option<&str>,
    now_secs: i64,
) -> Result<Vec<EquippedItem>, String> {
    let slot_type = EquipmentType::from_db_str(slot)
        .ok_or_else(|| format!("invalid equipment slot '{slot}'; expected 'weapon' or 'charm'"))?;

    let tx = conn
        .transaction()
        .map_err(|e| format!("failed to begin equipment transaction: {e}"))?;

    match item_id {
        None => {
            tx.execute(
                "DELETE FROM equipped_items WHERE pet_slug = ?1 AND slot = ?2",
                params![pet_slug, slot_type.as_db_str()],
            )
            .map_err(|e| format!("failed to unequip item: {e}"))?;
        }
        Some(id) => {
            let (inv_type, quantity): (String, i64) = tx
                .query_row(
                    "SELECT item_type, quantity FROM inventory_items WHERE item_id = ?1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(|_| format!("equipment item '{id}' is not in inventory"))?;

            if inv_type != slot_type.as_db_str() {
                return Err(format!(
                    "cannot equip '{id}' ({inv_type}) into '{slot}' slot"
                ));
            }

            let other_equipped: i64 = tx
                .query_row(
                    r#"
                    SELECT COUNT(*)
                    FROM equipped_items
                    WHERE item_id = ?1 AND NOT (pet_slug = ?2 AND slot = ?3)
                    "#,
                    params![id, pet_slug, slot_type.as_db_str()],
                    |row| row.get(0),
                )
                .map_err(|e| format!("failed to check equipped count: {e}"))?;

            if other_equipped + 1 > quantity {
                return Err(format!(
                    "all {quantity} copy/copies of '{id}' are already equipped by other Pets"
                ));
            }

            tx.execute(
                r#"
                INSERT INTO equipped_items (pet_slug, slot, item_id, equipped_at)
                VALUES (?1, ?2, ?3, ?4)
                ON CONFLICT(pet_slug, slot) DO UPDATE SET
                    item_id = excluded.item_id,
                    equipped_at = excluded.equipped_at
                "#,
                params![pet_slug, slot_type.as_db_str(), id, now_secs],
            )
            .map_err(|e| format!("failed to equip item: {e}"))?;
        }
    }

    tx.commit()
        .map_err(|e| format!("failed to commit equipment transaction: {e}"))?;

    list_equipped_items(conn, Some(pet_slug)).map_err(|e| e.to_string())
}

/// Sums the `StatBonus` of all Equipment currently equipped by `pet_slug`.
pub fn compute_pet_equipment_bonuses(conn: &Connection, pet_slug: &str) -> rusqlite::Result<StatBonus> {
    let mut stmt = conn.prepare(
        r#"
        SELECT i.stat_bonus_json
        FROM equipped_items e
        JOIN inventory_items i ON i.item_id = e.item_id
        WHERE e.pet_slug = ?1
        "#,
    )?;
    let rows = stmt.query_map([pet_slug], |row| row.get::<_, Option<String>>(0))?;
    let mut total = StatBonus::default();
    for row in rows {
        if let Some(raw) = row? {
            if let Ok(bonus) = serde_json::from_str::<StatBonus>(&raw) {
                total = total.combine(bonus);
            }
        }
    }
    Ok(total)
}

/// Runs `PRAGMA wal_checkpoint(TRUNCATE)` on shutdown.
pub fn checkpoint_wal_truncate(conn: &Connection) -> rusqlite::Result<(i32, i32, i32)> {
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    })
}

/// Upserts keystroke and click deltas into `input_buckets` keyed by `(bucket_start, rpg_active)`.
pub fn flush_input_bucket(
    conn: &Connection,
    bucket_start: i64,
    rpg_active: bool,
    keys: u32,
    clicks: u32,
) -> rusqlite::Result<()> {
    if keys == 0 && clicks == 0 {
        return Ok(());
    }

    conn.execute(
        r#"
        INSERT INTO input_buckets (bucket_start, rpg_active, key_count, click_count)
        VALUES (?1, ?2, ?3, ?4)
        ON CONFLICT(bucket_start, rpg_active) DO UPDATE SET
            key_count   = input_buckets.key_count + excluded.key_count,
            click_count = input_buckets.click_count + excluded.click_count
        "#,
        params![
            bucket_start,
            if rpg_active { 1i64 } else { 0i64 },
            i64::from(keys),
            i64::from(clicks),
        ],
    )?;
    Ok(())
}

/// Computes indexed SQLite rollups over `input_buckets` for the last `range_days` calendar days
/// ending at `now_epoch_secs` (inclusive).
pub fn get_activity_stats(
    conn: &Connection,
    range_days: u32,
    now_epoch_secs: i64,
) -> rusqlite::Result<ActivityStats> {
    let clamped_days = i64::from(range_days.clamp(1, 3_650));
    let day_start = now_epoch_secs.div_euclid(86_400) * 86_400;
    let cutoff_secs = day_start - (clamped_days - 1) * 86_400;

    let mut companion_keys = 0i64;
    let mut companion_clicks = 0i64;
    let mut rpg_keys = 0i64;
    let mut rpg_clicks = 0i64;

    {
        let mut stmt = conn.prepare(
            r#"
            SELECT rpg_active, COALESCE(SUM(key_count), 0), COALESCE(SUM(click_count), 0)
            FROM input_buckets
            WHERE bucket_start >= ?1 AND bucket_start <= ?2
            GROUP BY rpg_active
            "#,
        )?;
        let rows = stmt.query_map(params![cutoff_secs, now_epoch_secs], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (mode, keys, clicks) = row?;
            if mode == 0 {
                companion_keys = keys;
                companion_clicks = clicks;
            } else {
                rpg_keys = keys;
                rpg_clicks = clicks;
            }
        }
    }

    let daily_heatmap = {
        let mut stmt = conn.prepare(
            r#"
            SELECT date(bucket_start, 'unixepoch') AS day,
                   COALESCE(SUM(key_count), 0),
                   COALESCE(SUM(click_count), 0)
            FROM input_buckets
            WHERE bucket_start >= ?1 AND bucket_start <= ?2
            GROUP BY day
            ORDER BY day ASC
            "#,
        )?;
        let rows = stmt.query_map(params![cutoff_secs, now_epoch_secs], |row| {
            Ok(DailyActivityPoint {
                date: row.get(0)?,
                keys: row.get(1)?,
                clicks: row.get(2)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };

    let mut peak_hours: Vec<HourlyActivityPoint> = (0u8..24)
        .map(|hour| HourlyActivityPoint {
            hour,
            keys: 0,
            clicks: 0,
        })
        .collect();

    {
        let mut stmt = conn.prepare(
            r#"
            SELECT CAST(strftime('%H', bucket_start, 'unixepoch') AS INTEGER) AS hour,
                   COALESCE(SUM(key_count), 0),
                   COALESCE(SUM(click_count), 0)
            FROM input_buckets
            WHERE bucket_start >= ?1 AND bucket_start <= ?2
            GROUP BY hour
            ORDER BY hour ASC
            "#,
        )?;
        let rows = stmt.query_map(params![cutoff_secs, now_epoch_secs], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (hour, keys, clicks) = row?;
            if (0..24).contains(&hour) {
                let slot = &mut peak_hours[hour as usize];
                slot.keys = keys;
                slot.clicks = clicks;
            }
        }
    }

    Ok(ActivityStats {
        total_keys: companion_keys + rpg_keys,
        total_clicks: companion_clicks + rpg_clicks,
        daily_heatmap,
        peak_hours,
        companion_keys,
        companion_clicks,
        rpg_keys,
        rpg_clicks,
    })
}

/// Persisted row in `notification_log`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct NotificationLogEntry {
    #[ts(type = "number")]
    pub id: i64,
    pub source: String,
    pub app_name: Option<String>,
    pub title: String,
    pub body: Option<String>,
    #[ts(type = "number")]
    pub shown_at: i64,
}

fn map_reminder_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ReminderRecord> {
    let raw_type: String = row.get(3)?;
    let schedule_type = ScheduleType::from_db_str(&raw_type).unwrap_or(ScheduleType::Once);
    Ok(ReminderRecord {
        id: row.get(0)?,
        title: row.get(1)?,
        body: row.get(2)?,
        schedule_type,
        schedule_expr: row.get(4)?,
        timezone: row.get(5)?,
        next_fire_at: row.get(6)?,
        interval_secs: row.get(7)?,
        is_enabled: row.get::<_, i64>(8)? != 0,
        last_fired_at: row.get(9)?,
        created_at: row.get(10)?,
    })
}

/// Inserts a new Custom Reminder or updates an existing one by `id`.
pub fn upsert_reminder(
    conn: &Connection,
    input: &ReminderInput,
    next_fire_at: i64,
    now_secs: i64,
) -> rusqlite::Result<ReminderRecord> {
    let id = if let Some(existing_id) = input.id {
        let updated = conn.execute(
            r#"
            UPDATE reminders
            SET title = ?1,
                body = ?2,
                schedule_type = ?3,
                schedule_expr = ?4,
                timezone = ?5,
                next_fire_at = ?6,
                interval_secs = ?7,
                is_enabled = ?8
            WHERE id = ?9
            "#,
            params![
                input.title.trim(),
                input.body.as_deref(),
                input.schedule_type.as_db_str(),
                input.schedule_expr.as_deref(),
                input.timezone.as_deref(),
                next_fire_at,
                input.interval_secs,
                if input.is_enabled { 1i64 } else { 0i64 },
                existing_id,
            ],
        )?;
        if updated > 0 {
            existing_id
        } else {
            conn.execute(
                r#"
                INSERT INTO reminders (
                    title, body, schedule_type, schedule_expr, timezone,
                    next_fire_at, interval_secs, is_enabled, last_fired_at, created_at
                )
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9)
                "#,
                params![
                    input.title.trim(),
                    input.body.as_deref(),
                    input.schedule_type.as_db_str(),
                    input.schedule_expr.as_deref(),
                    input.timezone.as_deref(),
                    next_fire_at,
                    input.interval_secs,
                    if input.is_enabled { 1i64 } else { 0i64 },
                    now_secs,
                ],
            )?;
            conn.last_insert_rowid()
        }
    } else {
        conn.execute(
            r#"
            INSERT INTO reminders (
                title, body, schedule_type, schedule_expr, timezone,
                next_fire_at, interval_secs, is_enabled, last_fired_at, created_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9)
            "#,
            params![
                input.title.trim(),
                input.body.as_deref(),
                input.schedule_type.as_db_str(),
                input.schedule_expr.as_deref(),
                input.timezone.as_deref(),
                next_fire_at,
                input.interval_secs,
                if input.is_enabled { 1i64 } else { 0i64 },
                now_secs,
            ],
        )?;
        conn.last_insert_rowid()
    };

    conn.query_row(
        r#"
        SELECT id, title, body, schedule_type, schedule_expr, timezone,
               next_fire_at, interval_secs, is_enabled, last_fired_at, created_at
        FROM reminders
        WHERE id = ?1
        "#,
        [id],
        map_reminder_row,
    )
}

/// Deletes a Custom Reminder by `id`. Returns `true` if a row was deleted.
pub fn delete_reminder(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    let rows = conn.execute("DELETE FROM reminders WHERE id = ?1", [id])?;
    Ok(rows > 0)
}

/// Lists all persisted Custom Reminders ordered by next fire time.
pub fn list_reminders(conn: &Connection) -> rusqlite::Result<Vec<ReminderRecord>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, title, body, schedule_type, schedule_expr, timezone,
               next_fire_at, interval_secs, is_enabled, last_fired_at, created_at
        FROM reminders
        ORDER BY is_enabled DESC, next_fire_at ASC, id ASC
        "#,
    )?;
    let rows = stmt.query_map([], map_reminder_row)?;
    rows.collect()
}

/// Returns enabled Custom Reminders whose `next_fire_at <= now_secs`.
pub fn get_due_reminders(
    conn: &Connection,
    now_secs: i64,
) -> rusqlite::Result<Vec<ReminderRecord>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, title, body, schedule_type, schedule_expr, timezone,
               next_fire_at, interval_secs, is_enabled, last_fired_at, created_at
        FROM reminders
        WHERE is_enabled = 1 AND next_fire_at <= ?1
        ORDER BY next_fire_at ASC, id ASC
        "#,
    )?;
    let rows = stmt.query_map([now_secs], map_reminder_row)?;
    rows.collect()
}

/// Updates a Custom Reminder after firing.
/// When `next_fire_at` is `None` (e.g., `Once`), the reminder is disabled (`is_enabled = 0`).
pub fn mark_reminder_fired(
    conn: &Connection,
    id: i64,
    fired_at: i64,
    next_fire_at: Option<i64>,
) -> rusqlite::Result<()> {
    match next_fire_at {
        Some(next_ts) => {
            conn.execute(
                "UPDATE reminders SET last_fired_at = ?1, next_fire_at = ?2 WHERE id = ?3",
                params![fired_at, next_ts, id],
            )?;
        }
        None => {
            conn.execute(
                "UPDATE reminders SET last_fired_at = ?1, is_enabled = 0 WHERE id = ?2",
                params![fired_at, id],
            )?;
        }
    }
    Ok(())
}

/// Inserts a row into `notification_log` and enforces rolling retention pruning
/// by age (`retention_days`) and maximum row count (`retention_max_rows`).
#[allow(clippy::too_many_arguments)]
pub fn insert_notification_log_and_prune(
    conn: &mut Connection,
    source: &str,
    app_name: Option<&str>,
    title: &str,
    body: Option<&str>,
    shown_at: i64,
    retention_days: u32,
    retention_max_rows: u32,
) -> rusqlite::Result<i64> {
    let tx = conn.transaction()?;

    tx.execute(
        r#"
        INSERT INTO notification_log (source, app_name, title, body, shown_at)
        VALUES (?1, ?2, ?3, ?4, ?5)
        "#,
        params![source, app_name, title, body, shown_at],
    )?;
    let inserted_id = tx.last_insert_rowid();

    let age_cutoff = shown_at - i64::from(retention_days.max(1)) * 86_400;
    tx.execute(
        "DELETE FROM notification_log WHERE shown_at < ?1",
        [age_cutoff],
    )?;

    let max_rows = i64::from(retention_max_rows.max(1));
    tx.execute(
        r#"
        DELETE FROM notification_log
        WHERE id NOT IN (
            SELECT id FROM notification_log
            ORDER BY shown_at DESC, id DESC
            LIMIT ?1
        )
        "#,
        [max_rows],
    )?;

    tx.commit()?;
    Ok(inserted_id)
}

/// Lists recent `notification_log` rows ordered newest first.
pub fn list_notification_log(
    conn: &Connection,
    limit: u32,
) -> rusqlite::Result<Vec<NotificationLogEntry>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, source, app_name, title, body, shown_at
        FROM notification_log
        ORDER BY shown_at DESC, id DESC
        LIMIT ?1
        "#,
    )?;
    let rows = stmt.query_map([i64::from(limit.max(1))], |row| {
        Ok(NotificationLogEntry {
            id: row.get(0)?,
            source: row.get(1)?,
            app_name: row.get(2)?,
            title: row.get(3)?,
            body: row.get(4)?,
            shown_at: row.get(5)?,
        })
    })?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory_connection;

    fn sample_pack(slug: &str, name: &str, source_path: &str) -> DiscoveredPet {
        DiscoveredPet {
            slug: slug.to_string(),
            display_name: name.to_string(),
            source_path: source_path.to_string(),
            atlas_version: 1,
            sprite_file: "spritesheet.png".to_string(),
            kind: Some("companion".to_string()),
            is_available: true,
            is_unlocked: true,
            use_as_enemy: true,
            last_seen_at: 1_700_000_000,
        }
    }

    #[test]
    fn soft_delete_marks_missing_pack_unavailable_and_preserves_pet_state() {
        let mut conn = open_in_memory_connection().unwrap();
        let default_pack = sample_pack("default", "Tap Pet", "bundled://default");
        let fox_pack = sample_pack("pixel-fox", "Pixel Fox", "C:\\pets\\pixel-fox");

        // 1. Both packs discovered
        let synced = sync_discovered_pets(
            &mut conn,
            &[default_pack.clone(), fox_pack.clone()],
            1_700_000_000,
        )
        .unwrap();
        assert_eq!(synced.len(), 2);
        assert!(synced.iter().all(|p| p.is_available));

        // 2. Progress Pixel Fox to level 7, wave 12
        let mut fox_state = get_or_create_pet_state(&conn, "pixel-fox", 1_700_000_005).unwrap();
        fox_state.level = 7;
        fox_state.xp = 420;
        fox_state.current_wave = 12;
        fox_state.total_wins = 25;
        save_pet_state(&conn, &fox_state).unwrap();

        // 3. Remove Pixel Fox folder from disk -> sync with only default
        let after_removal =
            sync_discovered_pets(&mut conn, std::slice::from_ref(&default_pack), 1_700_000_050)
                .unwrap();
        assert_eq!(after_removal.len(), 2);
        let fox_row = after_removal
            .iter()
            .find(|p| p.slug == "pixel-fox")
            .unwrap();
        assert!(!fox_row.is_available);

        // pet_state row must be completely preserved!
        let preserved_state = get_or_create_pet_state(&conn, "pixel-fox", 1_700_000_060).unwrap();
        assert_eq!(preserved_state.level, 7);
        assert_eq!(preserved_state.xp, 420);
        assert_eq!(preserved_state.current_wave, 12);
        assert_eq!(preserved_state.total_wins, 25);

        // 4. Restore Pixel Fox folder -> is_available returns to true
        let after_restore =
            sync_discovered_pets(&mut conn, &[default_pack, fox_pack], 1_700_000_100).unwrap();
        let fox_restored = after_restore
            .iter()
            .find(|p| p.slug == "pixel-fox")
            .unwrap();
        assert!(fox_restored.is_available);
    }

    #[test]
    fn input_buckets_composite_pk_accumulates_and_splits_by_mode() {
        let conn = open_in_memory_connection().unwrap();
        let bucket = 1_700_000_040; // aligned minute boundary

        // Accumulate twice in Companion Mode
        flush_input_bucket(&conn, bucket, false, 15, 4).unwrap();
        flush_input_bucket(&conn, bucket, false, 10, 2).unwrap();

        // Same minute, Idle RPG Mode
        flush_input_bucket(&conn, bucket, true, 30, 8).unwrap();

        // Zero flush is a no-op
        flush_input_bucket(&conn, bucket + 60, false, 0, 0).unwrap();

        let row_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM input_buckets", [], |r| r.get(0))
            .unwrap();
        assert_eq!(row_count, 2);

        let stats = get_activity_stats(&conn, 1, bucket + 30).unwrap();
        assert_eq!(stats.companion_keys, 25);
        assert_eq!(stats.companion_clicks, 6);
        assert_eq!(stats.rpg_keys, 30);
        assert_eq!(stats.rpg_clicks, 8);
        assert_eq!(stats.total_keys, 55);
        assert_eq!(stats.total_clicks, 14);
    }

    #[test]
    fn get_activity_stats_computes_365_day_heatmap_and_peak_hours() {
        let conn = open_in_memory_connection().unwrap();

        // Anchor: 2026-06-15 15:30:00 UTC = 1781537400
        // Day start: 2026-06-15 00:00:00 UTC = 1781481600
        let day_start = 1_781_481_600i64;
        let now = day_start + 15 * 3_600 + 30 * 60;

        // Today at 09:00 UTC (Companion) and 14:00 UTC (Idle RPG)
        flush_input_bucket(&conn, day_start + 9 * 3_600, false, 100, 20).unwrap();
        flush_input_bucket(&conn, day_start + 14 * 3_600, true, 50, 10).unwrap();

        // 100 days ago at 09:00 UTC (Companion) — inside 365-day window
        let d_minus_100 = day_start - 100 * 86_400;
        flush_input_bucket(&conn, d_minus_100 + 9 * 3_600, false, 40, 5).unwrap();

        // 365 days ago — outside the 365-calendar-day window (cutoff is day_start - 364*86400)
        let d_minus_365 = day_start - 365 * 86_400;
        flush_input_bucket(&conn, d_minus_365 + 10 * 3_600, false, 999, 999).unwrap();

        let stats = get_activity_stats(&conn, 365, now).unwrap();

        assert_eq!(stats.companion_keys, 140);
        assert_eq!(stats.companion_clicks, 25);
        assert_eq!(stats.rpg_keys, 50);
        assert_eq!(stats.rpg_clicks, 10);
        assert_eq!(stats.total_keys, 190);
        assert_eq!(stats.total_clicks, 35);

        assert_eq!(stats.daily_heatmap.len(), 2);
        assert_eq!(
            stats.daily_heatmap[0],
            DailyActivityPoint {
                date: "2026-03-07".to_string(),
                keys: 40,
                clicks: 5,
            }
        );
        assert_eq!(
            stats.daily_heatmap[1],
            DailyActivityPoint {
                date: "2026-06-15".to_string(),
                keys: 150,
                clicks: 30,
            }
        );

        assert_eq!(stats.peak_hours.len(), 24);
        assert_eq!(
            stats.peak_hours[9],
            HourlyActivityPoint {
                hour: 9,
                keys: 140,
                clicks: 25,
            }
        );
        assert_eq!(
            stats.peak_hours[14],
            HourlyActivityPoint {
                hour: 14,
                keys: 50,
                clicks: 10,
            }
        );
        assert_eq!(
            stats.peak_hours[10],
            HourlyActivityPoint {
                hour: 10,
                keys: 0,
                clicks: 0,
            }
        );
    }

    #[test]
    fn reminders_crud_and_due_firing_lifecycle() {
        let conn = open_in_memory_connection().unwrap();
        let now = 1_780_000_000i64;

        let created = upsert_reminder(
            &conn,
            &ReminderInput {
                id: None,
                title: "Stretch".to_string(),
                body: Some("Walk around for 2 mins".to_string()),
                schedule_type: ScheduleType::Interval,
                schedule_expr: None,
                timezone: None,
                next_fire_at: None,
                interval_secs: Some(1_800),
                is_enabled: true,
            },
            now + 1_800,
            now,
        )
        .unwrap();
        assert_eq!(created.title, "Stretch");
        assert!(created.is_enabled);
        assert_eq!(created.next_fire_at, now + 1_800);

        // Update existing reminder
        let updated = upsert_reminder(
            &conn,
            &ReminderInput {
                id: Some(created.id),
                title: "Stand & Stretch".to_string(),
                body: None,
                schedule_type: ScheduleType::Once,
                schedule_expr: None,
                timezone: None,
                next_fire_at: Some(now + 60),
                interval_secs: None,
                is_enabled: true,
            },
            now + 60,
            now + 10,
        )
        .unwrap();
        assert_eq!(updated.id, created.id);
        assert_eq!(updated.title, "Stand & Stretch");
        assert_eq!(updated.schedule_type, ScheduleType::Once);

        // Due query at now + 59 returns empty, at now + 60 returns it
        assert!(get_due_reminders(&conn, now + 59).unwrap().is_empty());
        let due = get_due_reminders(&conn, now + 60).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].id, created.id);

        // Mark once reminder fired -> disables it
        mark_reminder_fired(&conn, created.id, now + 60, None).unwrap();
        assert!(get_due_reminders(&conn, now + 120).unwrap().is_empty());
        let all = list_reminders(&conn).unwrap();
        assert_eq!(all.len(), 1);
        assert!(!all[0].is_enabled);
        assert_eq!(all[0].last_fired_at, Some(now + 60));

        // Delete reminder
        assert!(delete_reminder(&conn, created.id).unwrap());
        assert!(!delete_reminder(&conn, created.id).unwrap());
        assert!(list_reminders(&conn).unwrap().is_empty());
    }

    #[test]
    fn notification_log_enforces_7_day_and_500_row_rolling_pruning() {
        let mut conn = open_in_memory_connection().unwrap();
        let now = 1_780_000_000i64;

        // Insert an 8-day-old row and a 3-day-old row
        insert_notification_log_and_prune(
            &mut conn,
            "reminder",
            None,
            "Old Reminder",
            None,
            now - 8 * 86_400,
            7,
            500,
        )
        .unwrap();
        insert_notification_log_and_prune(
            &mut conn,
            "reminder",
            None,
            "Recent Reminder",
            None,
            now - 3 * 86_400,
            7,
            500,
        )
        .unwrap();

        // Inserting a row at `now` prunes the 8-day-old row but keeps the 3-day-old row
        insert_notification_log_and_prune(
            &mut conn,
            "reminder",
            None,
            "Current Reminder",
            None,
            now,
            7,
            500,
        )
        .unwrap();
        let entries = list_notification_log(&conn, 500).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].title, "Current Reminder");
        assert_eq!(entries[1].title, "Recent Reminder");

        // Now insert 505 more recent rows -> table must be capped at 500 newest rows
        for i in 1..=505i64 {
            insert_notification_log_and_prune(
                &mut conn,
                "reminder",
                None,
                &format!("Bulk {i}"),
                None,
                now + i,
                7,
                500,
            )
            .unwrap();
        }
        let capped = list_notification_log(&conn, 600).unwrap();
        assert_eq!(capped.len(), 500);
        assert_eq!(capped[0].title, "Bulk 505");
        assert_eq!(capped[499].title, "Bulk 6");
    }

    #[test]
    fn equipment_inventory_stacks_and_enforces_equipped_count_le_quantity() {
        let mut conn = open_in_memory_connection().unwrap();
        let default_pack = sample_pack("default", "Tap Pet", "bundled://default");
        let fox_pack = sample_pack("pixel-fox", "Pixel Fox", "C:\\pets\\pixel-fox");
        sync_discovered_pets(&mut conn, &[default_pack, fox_pack], 1_700_000_000).unwrap();

        let twig_bonus = StatBonus::new(2, 0, 0, 0.0);
        let clover_bonus = StatBonus::new(0, 1, 0, 0.02);

        // Add 1 Wooden Twig and 1 Lucky Clover
        let twig = add_inventory_item(
            &conn,
            "weapon_wooden_twig",
            EquipmentType::Weapon,
            "Wooden Twig",
            &twig_bonus,
            1_700_000_001,
        )
        .unwrap();
        assert_eq!(twig.quantity, 1);
        assert_eq!(twig.equipped_count, 0);

        add_inventory_item(
            &conn,
            "charm_lucky_clover",
            EquipmentType::Charm,
            "Lucky Clover",
            &clover_bonus,
            1_700_000_002,
        )
        .unwrap();

        // Equip twig on default Pet
        let eq = equip_item(
            &mut conn,
            "default",
            "weapon",
            Some("weapon_wooden_twig"),
            1_700_000_005,
        )
        .unwrap();
        assert_eq!(eq.len(), 1);

        // Second Pet cannot equip the same single-quantity weapon
        let err = equip_item(
            &mut conn,
            "pixel-fox",
            "weapon",
            Some("weapon_wooden_twig"),
            1_700_000_006,
        )
        .unwrap_err();
        assert!(err.contains("already equipped"), "unexpected err: {err}");

        // Cannot equip a charm into a weapon slot
        let slot_err = equip_item(
            &mut conn,
            "pixel-fox",
            "weapon",
            Some("charm_lucky_clover"),
            1_700_000_007,
        )
        .unwrap_err();
        assert!(slot_err.contains("cannot equip"), "unexpected err: {slot_err}");

        // Acquiring a second Wooden Twig increments quantity to 2 -> pixel-fox can now equip it
        let twig_stacked = add_inventory_item(
            &conn,
            "weapon_wooden_twig",
            EquipmentType::Weapon,
            "Wooden Twig",
            &twig_bonus,
            1_700_000_010,
        )
        .unwrap();
        assert_eq!(twig_stacked.quantity, 2);
        assert_eq!(twig_stacked.equipped_count, 1);

        equip_item(
            &mut conn,
            "pixel-fox",
            "weapon",
            Some("weapon_wooden_twig"),
            1_700_000_011,
        )
        .unwrap();

        // Equip charm on default and verify summed StatBonus
        equip_item(
            &mut conn,
            "default",
            "charm",
            Some("charm_lucky_clover"),
            1_700_000_012,
        )
        .unwrap();
        let bonuses = compute_pet_equipment_bonuses(&conn, "default").unwrap();
        assert_eq!(bonuses.attack_bonus, 2);
        assert_eq!(bonuses.defense_bonus, 1);
        assert!((bonuses.crit_bonus - 0.02).abs() < 1e-9);

        // Unequip weapon from default frees a copy
        let remaining = equip_item(&mut conn, "default", "weapon", None, 1_700_000_015).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].slot, "charm");
    }
}
