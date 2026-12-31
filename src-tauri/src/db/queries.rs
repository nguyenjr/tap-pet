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
}
