pub mod actor;
pub mod queries;

use std::fs;
use std::path::Path;

use rusqlite::Connection;

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

const MIGRATION_V1_SQL: &str = r#"
-- 1. Discovered Pet Packs (bundled "default" + local watch dirs; soft-delete via is_available)
CREATE TABLE IF NOT EXISTS discovered_pets (
    slug          TEXT PRIMARY KEY,
    display_name  TEXT NOT NULL,
    source_path   TEXT NOT NULL,
    atlas_version INTEGER NOT NULL DEFAULT 1,
    sprite_file   TEXT NOT NULL,
    kind          TEXT,
    is_available  INTEGER NOT NULL DEFAULT 1,
    is_unlocked   INTEGER NOT NULL DEFAULT 1,
    use_as_enemy  INTEGER NOT NULL DEFAULT 1,
    last_seen_at  INTEGER NOT NULL
);

-- 2. Persistent Pet Progression (per-Pet current_wave; no ON DELETE CASCADE)
CREATE TABLE IF NOT EXISTS pet_state (
    pet_slug      TEXT PRIMARY KEY REFERENCES discovered_pets(slug),
    level         INTEGER NOT NULL DEFAULT 1,
    xp            INTEGER NOT NULL DEFAULT 0,
    current_wave  INTEGER NOT NULL DEFAULT 1,
    hp_current    INTEGER NOT NULL DEFAULT 100,
    hp_max        INTEGER NOT NULL DEFAULT 100,
    base_attack   INTEGER NOT NULL DEFAULT 10,
    base_defense  INTEGER NOT NULL DEFAULT 2,
    crit_chance   REAL    NOT NULL DEFAULT 0.05,
    total_wins    INTEGER NOT NULL DEFAULT 0,
    total_losses  INTEGER NOT NULL DEFAULT 0,
    updated_at    INTEGER NOT NULL
);

-- 3. Global RPG Economy & Records (Singleton row id = 1)
CREATE TABLE IF NOT EXISTS rpg_profile (
    id             INTEGER PRIMARY KEY CHECK (id = 1),
    gold           INTEGER NOT NULL DEFAULT 0,
    focus_shards   INTEGER NOT NULL DEFAULT 0,
    highest_wave   INTEGER NOT NULL DEFAULT 1,
    total_kills    INTEGER NOT NULL DEFAULT 0,
    updated_at     INTEGER NOT NULL
);

INSERT OR IGNORE INTO rpg_profile (id, gold, focus_shards, highest_wave, total_kills, updated_at)
VALUES (1, 0, 0, 1, 0, strftime('%s', 'now'));

-- 4. Stackable Equipment Inventory
CREATE TABLE IF NOT EXISTS inventory_items (
    item_id         TEXT PRIMARY KEY,
    item_type       TEXT NOT NULL,
    name            TEXT NOT NULL,
    quantity        INTEGER NOT NULL DEFAULT 1,
    stat_bonus_json TEXT,
    acquired_at     INTEGER NOT NULL
);

-- 5. Per-Pet Equipped Assignments (Rust enforces total equipped count <= inventory_items.quantity)
CREATE TABLE IF NOT EXISTS equipped_items (
    pet_slug    TEXT NOT NULL REFERENCES discovered_pets(slug),
    slot        TEXT NOT NULL,
    item_id     TEXT NOT NULL REFERENCES inventory_items(item_id) ON DELETE CASCADE,
    equipped_at INTEGER NOT NULL,
    PRIMARY KEY (pet_slug, slot)
);

-- 6. Privacy-First Input Buckets (split by mode)
CREATE TABLE IF NOT EXISTS input_buckets (
    bucket_start  INTEGER NOT NULL,
    rpg_active    INTEGER NOT NULL DEFAULT 0,
    key_count     INTEGER NOT NULL DEFAULT 0,
    click_count   INTEGER NOT NULL DEFAULT 0,
    xp_awarded    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (bucket_start, rpg_active)
);

CREATE INDEX IF NOT EXISTS idx_input_buckets_rpg
    ON input_buckets (rpg_active, bucket_start);

-- 7. User-Created Custom Reminders (Built-in hydration/break timers live in memory from settings.json)
CREATE TABLE IF NOT EXISTS reminders (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    title         TEXT NOT NULL,
    body          TEXT,
    schedule_type TEXT NOT NULL,
    schedule_expr TEXT,
    timezone      TEXT,
    next_fire_at  INTEGER NOT NULL,
    interval_secs INTEGER,
    is_enabled    INTEGER NOT NULL DEFAULT 1,
    last_fired_at INTEGER,
    created_at    INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_reminders_due
    ON reminders (is_enabled, next_fire_at);

-- 8. Rolling Notification History (mirrored toast logging opt-in; pruned to 7 days / 500 rows)
CREATE TABLE IF NOT EXISTS notification_log (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    source        TEXT NOT NULL,
    app_name      TEXT,
    title         TEXT NOT NULL,
    body          TEXT,
    shown_at      INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_notification_log_shown
    ON notification_log (shown_at DESC);
"#;

fn configure_pragmas(conn: &Connection, enable_wal: bool) -> rusqlite::Result<()> {
    if enable_wal {
        conn.pragma_update(None, "journal_mode", "WAL")?;
    }
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    Ok(())
}

/// Opens a file-backed SQLite database in WAL mode and runs pending forward-only migrations.
pub fn open_file_connection(path: &Path) -> rusqlite::Result<Connection> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut conn = Connection::open(path)?;
    configure_pragmas(&conn, true)?;
    run_migrations(&mut conn)?;
    Ok(conn)
}

/// Opens an in-memory SQLite database and runs pending forward-only migrations.
pub fn open_in_memory_connection() -> rusqlite::Result<Connection> {
    let mut conn = Connection::open_in_memory()?;
    configure_pragmas(&conn, false)?;
    run_migrations(&mut conn)?;
    Ok(conn)
}

/// Executes embedded forward-only transactional SQL migrations tracked via `PRAGMA user_version`.
pub fn run_migrations(conn: &mut Connection) -> rusqlite::Result<u32> {
    let mut version: u32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;

    if version < 1 {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATION_V1_SQL)?;
        tx.pragma_update(None, "user_version", 1)?;
        tx.commit()?;
        version = 1;
    }

    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn migrations_apply_cleanly_to_in_memory_db_and_are_idempotent() {
        let mut conn = open_in_memory_connection().unwrap();
        let version: u32 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, CURRENT_SCHEMA_VERSION);

        // Re-running migrations should be a safe no-op
        assert_eq!(run_migrations(&mut conn).unwrap(), CURRENT_SCHEMA_VERSION);

        // Verify all 8 tables exist
        let expected_tables = [
            "discovered_pets",
            "pet_state",
            "rpg_profile",
            "inventory_items",
            "equipped_items",
            "input_buckets",
            "reminders",
            "notification_log",
        ];
        for table in expected_tables {
            let exists: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(exists, 1, "expected table {table} to exist");
        }

        // Singleton rpg_profile row is seeded
        let profile_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM rpg_profile WHERE id = 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(profile_count, 1);
    }

    #[test]
    fn file_connection_enables_wal_and_foreign_keys() {
        let tmp = tempdir().unwrap();
        let db_path = tmp.path().join("tappet.db");
        let conn = open_file_connection(&db_path).unwrap();

        let journal_mode: String = conn
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");

        let fk: i64 = conn
            .pragma_query_value(None, "foreign_keys", |row| row.get(0))
            .unwrap();
        assert_eq!(fk, 1);
    }
}
