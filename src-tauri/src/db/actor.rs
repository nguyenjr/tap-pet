use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use rusqlite::Connection;
use tokio::sync::{mpsc, oneshot};

use crate::db::queries::{
    add_inventory_item, checkpoint_wal_truncate, compute_pet_equipment_bonuses, delete_reminder,
    equip_item, flush_input_bucket, get_activity_stats, get_due_reminders, get_or_create_pet_state,
    get_rpg_profile, insert_notification_log_and_prune, list_discovered_pets, list_equipped_items,
    list_inventory_items, list_notification_log, list_reminders, mark_reminder_fired,
    save_pet_state, save_rpg_profile, sync_discovered_pets, upsert_reminder, ActivityStats,
    DiscoveredPet, EquippedItem, InventoryItem, NotificationLogEntry, PetState, RpgProfile,
};
use crate::db::{open_file_connection, open_in_memory_connection};
use crate::notifications::reminders::{ReminderInput, ReminderRecord};
use crate::sim::catalog::{EquipmentType, StatBonus};

const DB_CHANNEL_CAPACITY: usize = 128;

pub enum DbCommand {
    SyncDiscoveredPets {
        packs: Vec<DiscoveredPet>,
        now_secs: i64,
        reply: oneshot::Sender<Result<Vec<DiscoveredPet>, String>>,
    },
    ListDiscoveredPets {
        reply: oneshot::Sender<Result<Vec<DiscoveredPet>, String>>,
    },
    GetOrCreatePetState {
        pet_slug: String,
        now_secs: i64,
        reply: oneshot::Sender<Result<PetState, String>>,
    },
    SavePetState {
        state: PetState,
        reply: oneshot::Sender<Result<(), String>>,
    },
    GetRpgProfile {
        reply: oneshot::Sender<Result<RpgProfile, String>>,
    },
    SaveRpgProfile {
        profile: RpgProfile,
        reply: oneshot::Sender<Result<(), String>>,
    },
    AddInventoryItem {
        item_id: String,
        item_type: EquipmentType,
        name: String,
        stat_bonus: StatBonus,
        now_secs: i64,
        reply: oneshot::Sender<Result<InventoryItem, String>>,
    },
    ListInventoryItems {
        reply: oneshot::Sender<Result<Vec<InventoryItem>, String>>,
    },
    ListEquippedItems {
        pet_slug: Option<String>,
        reply: oneshot::Sender<Result<Vec<EquippedItem>, String>>,
    },
    EquipItem {
        pet_slug: String,
        slot: String,
        item_id: Option<String>,
        now_secs: i64,
        reply: oneshot::Sender<Result<Vec<EquippedItem>, String>>,
    },
    ComputePetEquipmentBonuses {
        pet_slug: String,
        reply: oneshot::Sender<Result<StatBonus, String>>,
    },
    FlushInputBucket {
        bucket_start: i64,
        rpg_active: bool,
        keys: u32,
        clicks: u32,
        reply: oneshot::Sender<Result<(), String>>,
    },
    GetActivityStats {
        range_days: u32,
        now_epoch_secs: i64,
        reply: oneshot::Sender<Result<ActivityStats, String>>,
    },
    UpsertReminder {
        input: ReminderInput,
        next_fire_at: i64,
        now_secs: i64,
        reply: oneshot::Sender<Result<ReminderRecord, String>>,
    },
    DeleteReminder {
        id: i64,
        reply: oneshot::Sender<Result<bool, String>>,
    },
    ListReminders {
        reply: oneshot::Sender<Result<Vec<ReminderRecord>, String>>,
    },
    GetDueReminders {
        now_secs: i64,
        reply: oneshot::Sender<Result<Vec<ReminderRecord>, String>>,
    },
    MarkReminderFired {
        id: i64,
        fired_at: i64,
        next_fire_at: Option<i64>,
        reply: oneshot::Sender<Result<(), String>>,
    },
    LogNotificationAndPrune {
        source: String,
        app_name: Option<String>,
        title: String,
        body: Option<String>,
        shown_at: i64,
        retention_days: u32,
        retention_max_rows: u32,
        reply: oneshot::Sender<Result<i64, String>>,
    },
    ListNotificationLog {
        limit: u32,
        reply: oneshot::Sender<Result<Vec<NotificationLogEntry>, String>>,
    },
    Shutdown {
        reply: oneshot::Sender<Result<(), String>>,
    },
}

/// Cloneable handle to the single dedicated SQLite actor OS thread.
#[derive(Clone)]
pub struct DbActorHandle {
    tx: mpsc::Sender<DbCommand>,
    join_handle: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl DbActorHandle {
    pub fn spawn_file(path: PathBuf) -> Result<Self, String> {
        Self::spawn_with_opener(move || open_file_connection(&path))
    }

    pub fn spawn_in_memory() -> Result<Self, String> {
        Self::spawn_with_opener(open_in_memory_connection)
    }

    fn spawn_with_opener<F>(opener: F) -> Result<Self, String>
    where
        F: FnOnce() -> rusqlite::Result<Connection> + Send + 'static,
    {
        let (tx, mut rx) = mpsc::channel::<DbCommand>(DB_CHANNEL_CAPACITY);
        let (init_tx, init_rx) = std::sync::mpsc::channel::<Result<(), String>>();

        let handle = thread::Builder::new()
            .name("tappet-sqlite".to_string())
            .spawn(move || {
                let mut conn = match opener() {
                    Ok(c) => {
                        let _ = init_tx.send(Ok(()));
                        c
                    }
                    Err(err) => {
                        let _ = init_tx.send(Err(format!("failed to open SQLite DB: {err}")));
                        return;
                    }
                };

                while let Some(cmd) = rx.blocking_recv() {
                    match cmd {
                        DbCommand::SyncDiscoveredPets {
                            packs,
                            now_secs,
                            reply,
                        } => {
                            let res = sync_discovered_pets(&mut conn, &packs, now_secs)
                                .map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::ListDiscoveredPets { reply } => {
                            let res = list_discovered_pets(&conn).map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::GetOrCreatePetState {
                            pet_slug,
                            now_secs,
                            reply,
                        } => {
                            let res = get_or_create_pet_state(&conn, &pet_slug, now_secs)
                                .map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::SavePetState { state, reply } => {
                            let res = save_pet_state(&conn, &state).map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::GetRpgProfile { reply } => {
                            let res = get_rpg_profile(&conn).map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::SaveRpgProfile { profile, reply } => {
                            let res = save_rpg_profile(&conn, &profile).map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::AddInventoryItem {
                            item_id,
                            item_type,
                            name,
                            stat_bonus,
                            now_secs,
                            reply,
                        } => {
                            let res = add_inventory_item(
                                &conn,
                                &item_id,
                                item_type,
                                &name,
                                &stat_bonus,
                                now_secs,
                            )
                            .map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::ListInventoryItems { reply } => {
                            let res = list_inventory_items(&conn).map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::ListEquippedItems { pet_slug, reply } => {
                            let res = list_equipped_items(&conn, pet_slug.as_deref())
                                .map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::EquipItem {
                            pet_slug,
                            slot,
                            item_id,
                            now_secs,
                            reply,
                        } => {
                            let res = equip_item(
                                &mut conn,
                                &pet_slug,
                                &slot,
                                item_id.as_deref(),
                                now_secs,
                            );
                            let _ = reply.send(res);
                        }
                        DbCommand::ComputePetEquipmentBonuses { pet_slug, reply } => {
                            let res = compute_pet_equipment_bonuses(&conn, &pet_slug)
                                .map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::FlushInputBucket {
                            bucket_start,
                            rpg_active,
                            keys,
                            clicks,
                            reply,
                        } => {
                            let res =
                                flush_input_bucket(&conn, bucket_start, rpg_active, keys, clicks)
                                    .map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::GetActivityStats {
                            range_days,
                            now_epoch_secs,
                            reply,
                        } => {
                            let res = get_activity_stats(&conn, range_days, now_epoch_secs)
                                .map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::UpsertReminder {
                            input,
                            next_fire_at,
                            now_secs,
                            reply,
                        } => {
                            let res = upsert_reminder(&conn, &input, next_fire_at, now_secs)
                                .map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::DeleteReminder { id, reply } => {
                            let res = delete_reminder(&conn, id).map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::ListReminders { reply } => {
                            let res = list_reminders(&conn).map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::GetDueReminders { now_secs, reply } => {
                            let res = get_due_reminders(&conn, now_secs).map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::MarkReminderFired {
                            id,
                            fired_at,
                            next_fire_at,
                            reply,
                        } => {
                            let res = mark_reminder_fired(&conn, id, fired_at, next_fire_at)
                                .map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::LogNotificationAndPrune {
                            source,
                            app_name,
                            title,
                            body,
                            shown_at,
                            retention_days,
                            retention_max_rows,
                            reply,
                        } => {
                            let res = insert_notification_log_and_prune(
                                &mut conn,
                                &source,
                                app_name.as_deref(),
                                &title,
                                body.as_deref(),
                                shown_at,
                                retention_days,
                                retention_max_rows,
                            )
                            .map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::ListNotificationLog { limit, reply } => {
                            let res =
                                list_notification_log(&conn, limit).map_err(|e| e.to_string());
                            let _ = reply.send(res);
                        }
                        DbCommand::Shutdown { reply } => {
                            let res = checkpoint_wal_truncate(&conn)
                                .map(|_| ())
                                .map_err(|e| e.to_string());
                            let _ = reply.send(res);
                            break;
                        }
                    }
                }
            })
            .map_err(|e| format!("failed to spawn SQLite actor thread: {e}"))?;

        init_rx
            .recv()
            .map_err(|e| format!("SQLite actor init channel closed: {e}"))??;

        Ok(Self {
            tx,
            join_handle: Arc::new(Mutex::new(Some(handle))),
        })
    }

    pub async fn sync_discovered_pets(
        &self,
        packs: Vec<DiscoveredPet>,
        now_secs: i64,
    ) -> Result<Vec<DiscoveredPet>, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::SyncDiscoveredPets {
                packs,
                now_secs,
                reply,
            })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn list_discovered_pets(&self) -> Result<Vec<DiscoveredPet>, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::ListDiscoveredPets { reply })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn get_or_create_pet_state(
        &self,
        pet_slug: String,
        now_secs: i64,
    ) -> Result<PetState, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::GetOrCreatePetState {
                pet_slug,
                now_secs,
                reply,
            })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn save_pet_state(&self, state: PetState) -> Result<(), String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::SavePetState { state, reply })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub fn save_pet_state_blocking(&self, state: PetState) -> Result<(), String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .blocking_send(DbCommand::SavePetState { state, reply })
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.blocking_recv()
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn get_rpg_profile(&self) -> Result<RpgProfile, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::GetRpgProfile { reply })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn save_rpg_profile(&self, profile: RpgProfile) -> Result<(), String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::SaveRpgProfile { profile, reply })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub fn save_rpg_profile_blocking(&self, profile: RpgProfile) -> Result<(), String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .blocking_send(DbCommand::SaveRpgProfile { profile, reply })
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.blocking_recv()
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn add_inventory_item(
        &self,
        item_id: String,
        item_type: EquipmentType,
        name: String,
        stat_bonus: StatBonus,
        now_secs: i64,
    ) -> Result<InventoryItem, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::AddInventoryItem {
                item_id,
                item_type,
                name,
                stat_bonus,
                now_secs,
                reply,
            })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn list_inventory_items(&self) -> Result<Vec<InventoryItem>, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::ListInventoryItems { reply })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn list_equipped_items(
        &self,
        pet_slug: Option<String>,
    ) -> Result<Vec<EquippedItem>, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::ListEquippedItems { pet_slug, reply })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn equip_item(
        &self,
        pet_slug: String,
        slot: String,
        item_id: Option<String>,
        now_secs: i64,
    ) -> Result<Vec<EquippedItem>, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::EquipItem {
                pet_slug,
                slot,
                item_id,
                now_secs,
                reply,
            })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn compute_pet_equipment_bonuses(&self, pet_slug: String) -> Result<StatBonus, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::ComputePetEquipmentBonuses { pet_slug, reply })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn flush_input_bucket(
        &self,
        bucket_start: i64,
        rpg_active: bool,
        keys: u32,
        clicks: u32,
    ) -> Result<(), String> {
        if keys == 0 && clicks == 0 {
            return Ok(());
        }
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::FlushInputBucket {
                bucket_start,
                rpg_active,
                keys,
                clicks,
                reply,
            })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    /// Synchronous flush helper used during ordered shutdown after stopping Raw Input.
    pub fn flush_input_bucket_blocking(
        &self,
        bucket_start: i64,
        rpg_active: bool,
        keys: u32,
        clicks: u32,
    ) -> Result<(), String> {
        if keys == 0 && clicks == 0 {
            return Ok(());
        }
        let (reply, rx) = oneshot::channel();
        self.tx
            .blocking_send(DbCommand::FlushInputBucket {
                bucket_start,
                rpg_active,
                keys,
                clicks,
                reply,
            })
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.blocking_recv()
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn get_activity_stats(
        &self,
        range_days: u32,
        now_epoch_secs: i64,
    ) -> Result<ActivityStats, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::GetActivityStats {
                range_days,
                now_epoch_secs,
                reply,
            })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn upsert_reminder(
        &self,
        input: ReminderInput,
        next_fire_at: i64,
        now_secs: i64,
    ) -> Result<ReminderRecord, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::UpsertReminder {
                input,
                next_fire_at,
                now_secs,
                reply,
            })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn delete_reminder(&self, id: i64) -> Result<bool, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::DeleteReminder { id, reply })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn list_reminders(&self) -> Result<Vec<ReminderRecord>, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::ListReminders { reply })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn get_due_reminders(&self, now_secs: i64) -> Result<Vec<ReminderRecord>, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::GetDueReminders { now_secs, reply })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn mark_reminder_fired(
        &self,
        id: i64,
        fired_at: i64,
        next_fire_at: Option<i64>,
    ) -> Result<(), String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::MarkReminderFired {
                id,
                fired_at,
                next_fire_at,
                reply,
            })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn log_notification_and_prune(
        &self,
        source: String,
        app_name: Option<String>,
        title: String,
        body: Option<String>,
        shown_at: i64,
        retention_days: u32,
        retention_max_rows: u32,
    ) -> Result<i64, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::LogNotificationAndPrune {
                source,
                app_name,
                title,
                body,
                shown_at,
                retention_days,
                retention_max_rows,
                reply,
            })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    pub async fn list_notification_log(
        &self,
        limit: u32,
    ) -> Result<Vec<NotificationLogEntry>, String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(DbCommand::ListNotificationLog { limit, reply })
            .await
            .map_err(|_| "SQLite actor channel closed".to_string())?;
        rx.await
            .map_err(|_| "SQLite actor dropped reply".to_string())?
    }

    /// Sends `DbCommand::Shutdown`, waits for WAL truncation checkpoint, and joins the OS thread.
    pub async fn shutdown(&self) -> Result<(), String> {
        let (reply, rx) = oneshot::channel();
        let _ = self.tx.send(DbCommand::Shutdown { reply }).await;
        let res = match rx.await {
            Ok(inner) => inner,
            Err(_) => Ok(()),
        };
        if let Ok(mut guard) = self.join_handle.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
        res
    }

    /// Synchronous shutdown helper for Tauri `RunEvent::Exit` cleanup.
    pub fn shutdown_blocking(&self) {
        let (reply, rx) = oneshot::channel();
        let _ = self.tx.blocking_send(DbCommand::Shutdown { reply });
        let _ = rx.blocking_recv();
        if let Ok(mut guard) = self.join_handle.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[tokio::test]
    async fn actor_serves_reads_writes_and_checkpoints_wal_on_shutdown() {
        let tmp = tempdir().unwrap();
        let db_path = tmp.path().join("tappet.db");

        let actor = DbActorHandle::spawn_file(db_path.clone()).unwrap();

        let default_pack = DiscoveredPet {
            slug: "default".to_string(),
            display_name: "Tap Pet".to_string(),
            source_path: "bundled://default".to_string(),
            atlas_version: 1,
            sprite_file: "spritesheet.png".to_string(),
            kind: Some("companion".to_string()),
            is_available: true,
            is_unlocked: true,
            use_as_enemy: true,
            last_seen_at: 1_700_000_000,
        };

        let pets = actor
            .sync_discovered_pets(vec![default_pack], 1_700_000_000)
            .await
            .unwrap();
        assert_eq!(pets.len(), 1);

        let mut pet_state = actor
            .get_or_create_pet_state("default".to_string(), 1_700_000_001)
            .await
            .unwrap();
        pet_state.current_wave = 5;
        pet_state.level = 3;
        actor.save_pet_state(pet_state).await.unwrap();

        let profile = actor.get_rpg_profile().await.unwrap();
        assert_eq!(profile.highest_wave, 1);

        // Graceful shutdown drains queue and checkpoints WAL (TRUNCATE)
        actor.shutdown().await.unwrap();

        let wal_path = tmp.path().join("tappet.db-wal");
        if wal_path.exists() {
            let wal_len = fs::metadata(&wal_path).unwrap().len();
            assert_eq!(wal_len, 0, "expected WAL file to be truncated to 0 bytes");
        }

        // Reopen and verify persistence survived shutdown
        let reopened = DbActorHandle::spawn_file(db_path).unwrap();
        let loaded_state = reopened
            .get_or_create_pet_state("default".to_string(), 1_700_000_010)
            .await
            .unwrap();
        assert_eq!(loaded_state.current_wave, 5);
        assert_eq!(loaded_state.level, 3);
        reopened.shutdown().await.unwrap();
    }

    #[test]
    fn shutdown_drain_flushes_pending_input_buckets_and_truncates_wal() {
        use crate::platform::raw_input::{align_bucket_start, CountedInput, InputCounters};
        use crate::settings::InputTrackingSettings;

        let tmp = tempdir().unwrap();
        let db_path = tmp.path().join("tappet-shutdown-drain.db");
        let actor = DbActorHandle::spawn_file(db_path.clone()).unwrap();

        let counters = InputCounters::new(&InputTrackingSettings::default());
        counters.record_counted(CountedInput { keys: 18, clicks: 6 }, 1_781_485_200_000);

        let now_secs = 1_781_485_245;
        let bucket_start = align_bucket_start(now_secs, 60);
        let (keys, clicks) = counters.drain_pending();
        actor
            .flush_input_bucket_blocking(bucket_start, true, keys, clicks)
            .unwrap();
        actor.shutdown_blocking();

        let wal_path = tmp.path().join("tappet-shutdown-drain.db-wal");
        if wal_path.exists() {
            let wal_len = fs::metadata(&wal_path).unwrap().len();
            assert_eq!(wal_len, 0, "expected WAL file to be truncated to 0 bytes");
        }

        // Reopen via runtime and verify drained counts survived shutdown
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let reopened = DbActorHandle::spawn_file(db_path).unwrap();
            let stats = reopened
                .get_activity_stats(1, now_secs + 10)
                .await
                .unwrap();
            assert_eq!(stats.rpg_keys, 18);
            assert_eq!(stats.rpg_clicks, 6);
            assert_eq!(stats.total_keys, 18);
            assert_eq!(stats.total_clicks, 6);
            reopened.shutdown().await.unwrap();
        });
    }
}
