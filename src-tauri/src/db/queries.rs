use std::collections::HashSet;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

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
}
