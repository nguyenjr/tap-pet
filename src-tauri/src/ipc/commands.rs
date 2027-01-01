use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt;

use crate::assets::parser::{import_pet_pack_from_dir, ImportPetPackResult, ImportPetPackStatus};
use crate::assets::watcher::sync_catalog_once;

use crate::db::queries::{ActivityStats, EquippedItem, PetState};
use crate::ipc::events::{
    emit_active_pet_changed, emit_notification_expire, emit_rpg_snapshot, emit_settings_updated,
};
use crate::ipc::types::{BootstrapPayload, InventorySnapshot, MonitorOption, PetAssetMeta};
use crate::notifications::action_center::ActionCenterStatus;
use crate::notifications::reminders::{compute_next_fire_at, ReminderInput, ReminderRecord};
use crate::platform::geometry::HitRect;
use crate::platform::open_folder_in_explorer;
use crate::platform::taskbar::Win32DisplayProbe;
use crate::settings::{save_atomic, AppSettings, PetSettingsPatch, SettingsPatch};
use crate::sim::rpg::LootClaimResult;
use crate::sim::{ensure_rpg_engine_ready, switch_active_pet_in_rpg, switch_mode};
use crate::state::AppState;
use crate::traits::{Clock, DisplayProbe, SystemClock};

pub async fn build_bootstrap_payload(state: &AppState) -> Result<BootstrapPayload, String> {
    let settings = (*state.current_settings()).clone();
    let discovered_pets = state.db.list_discovered_pets().await?;
    if let Ok(mut cache) = state.sim.discovered_pets_cache.write() {
        *cache = discovered_pets.clone();
    }

    let active_pet = state
        .active_pet_meta
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default();

    let now_secs = SystemClock.now_secs();
    let active_pet_state = state
        .db
        .get_or_create_pet_state(active_pet.slug.clone(), now_secs)
        .await?;
    let rpg_profile = state.db.get_rpg_profile().await?;
    let inventory = state.db.list_inventory_items().await?;
    let equipped_items = state.db.list_equipped_items(None).await?;

    let rpg_snapshot = if settings.rpg.rpg_active {
        ensure_rpg_engine_ready(state).await?;
        state.sim.snapshot_rpg()
    } else {
        None
    };

    let active_notification = state.active_notification();
    let action_center_status = state.effective_action_center_status();
    let action_center_available =
        state.notifications.action_center_capability() == ActionCenterStatus::Available;

    Ok(BootstrapPayload {
        settings,
        discovered_pets,
        active_pet,
        active_pet_state,
        rpg_profile,
        rpg_snapshot,
        inventory,
        equipped_items,
        active_notification,
        action_center_status,
        action_center_available,
        settings_recovered: state.settings_recovered,
    })
}

#[tauri::command]
pub async fn bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapPayload, String> {
    build_bootstrap_payload(&state).await
}

pub fn sync_autostart_state(app: &AppHandle, enabled: bool) {
    let manager = app.autolaunch();
    let res = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
    if let Err(err) = res {
        tracing::warn!(%err, enabled, "Failed to update autostart registration");
    }
}

/// Applies a validated `SettingsPatch`, saves atomically to `settings.json`, updates autostart
/// if toggled, broadcasts the new `Arc<AppSettings>` over `watch::Sender`, and refreshes tray labels.
pub fn apply_and_broadcast_settings_patch(
    app: &AppHandle,
    state: &AppState,
    patch: SettingsPatch,
) -> Result<AppSettings, String> {
    let (previous, updated) = {
        let _lock = state
            .settings_lock
            .lock()
            .map_err(|_| "settings lock poisoned".to_string())?;
        let previous = state.current_settings();
        let mut updated = (*previous).clone();
        updated.apply_patch(patch);

        save_atomic(&state.settings_path, &updated)?;
        let _ = state.settings_tx.send(Arc::new(updated.clone()));
        (previous, updated)
    };

    if updated.general.launch_on_startup != previous.general.launch_on_startup {
        sync_autostart_state(app, updated.general.launch_on_startup);
    }

    state
        .raw_input
        .counters()
        .sync_from_settings(&updated.input_tracking);

    state.sync_tray_labels();
    emit_settings_updated(app, updated.clone());

    Ok(updated)
}

#[tauri::command]
pub async fn set_mode(
    rpg_active: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    switch_mode(&app, &state, rpg_active).await
}

#[tauri::command]
pub async fn select_active_pet(
    slug: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PetState, String> {
    let discovered = state.db.list_discovered_pets().await?;
    let target = discovered
        .iter()
        .find(|p| p.slug == slug && p.is_available)
        .ok_or_else(|| format!("Pet Pack '{slug}' is not available"))?
        .clone();

    let next_meta = state
        .pet_meta_cache
        .read()
        .ok()
        .and_then(|cache| cache.get(&target.slug).cloned())
        .unwrap_or_else(|| PetAssetMeta::from_discovered(&target));

    let patch = SettingsPatch {
        pet: Some(PetSettingsPatch {
            active_pet_slug: Some(target.slug.clone()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let updated_settings = apply_and_broadcast_settings_patch(&app, &state, patch)?;

    if let Ok(mut guard) = state.active_pet_meta.write() {
        *guard = next_meta.clone();
    }
    emit_active_pet_changed(&app, next_meta.clone());

    switch_active_pet_in_rpg(
        &app,
        &state,
        &next_meta,
        &discovered,
        &updated_settings.rpg.excluded_enemy_slugs,
        updated_settings.rpg.rpg_active,
    )
    .await
}

#[tauri::command]
pub async fn claim_loot(
    drop_id: u64,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<LootClaimResult, String> {
    let (claimed_opt, next_snapshot) = {
        let mut rpg_guard = state
            .sim
            .rpg
            .lock()
            .map_err(|_| "RPG engine lock poisoned".to_string())?;
        if let Some(engine) = rpg_guard.as_mut() {
            let claimed = engine.claim_loot(drop_id);
            let snap = if claimed.is_some() {
                Some(engine.build_snapshot())
            } else {
                None
            };
            (claimed, snap)
        } else {
            (None, None)
        }
    };

    let Some(claimed) = claimed_opt else {
        return Ok(LootClaimResult {
            claimed: false,
            item_id: None,
            item_name: None,
            item_type: None,
        });
    };

    let now_secs = SystemClock.now_secs();
    if let Err(err) = state
        .db
        .add_inventory_item(
            claimed.item_id.clone(),
            claimed.item_type,
            claimed.item_name.clone(),
            claimed.bonuses,
            now_secs,
        )
        .await
    {
        if let Ok(mut rpg_guard) = state.sim.rpg.lock() {
            if let Some(engine) = rpg_guard.as_mut() {
                engine.restore_loot(claimed);
            }
        }
        return Err(err);
    }

    if let Some(snap) = next_snapshot {
        emit_rpg_snapshot(&app, snap);
    }

    Ok(LootClaimResult {
        claimed: true,
        item_id: Some(claimed.item_id),
        item_name: Some(claimed.item_name),
        item_type: Some(claimed.item_type),
    })
}

#[tauri::command]
pub async fn equip_item(
    pet_slug: String,
    slot: String,
    item_id: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<EquippedItem>, String> {
    let now_secs = SystemClock.now_secs();
    let equipped = state
        .db
        .equip_item(pet_slug.clone(), slot, item_id, now_secs)
        .await?;

    let bonuses = state
        .db
        .compute_pet_equipment_bonuses(pet_slug.clone())
        .await?;

    let snapshot_if_active = {
        let mut rpg_guard = state
            .sim
            .rpg
            .lock()
            .map_err(|_| "RPG engine lock poisoned".to_string())?;
        if let Some(engine) = rpg_guard.as_mut() {
            if engine.pet_state().pet_slug == pet_slug {
                engine.set_equipment_bonuses(bonuses);
                Some(engine.build_snapshot())
            } else {
                None
            }
        } else {
            None
        }
    };

    if let Some(snap) = snapshot_if_active {
        if state.current_settings().rpg.rpg_active {
            emit_rpg_snapshot(&app, snap);
        }
    }

    Ok(equipped)
}

#[tauri::command]
pub async fn get_inventory(state: State<'_, AppState>) -> Result<InventorySnapshot, String> {
    let inventory = state.db.list_inventory_items().await?;
    let equipped = state.db.list_equipped_items(None).await?;
    Ok(InventorySnapshot {
        inventory,
        equipped,
    })
}

#[tauri::command]
pub fn update_settings(
    patch: SettingsPatch,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppSettings, String> {
    apply_and_broadcast_settings_patch(&app, &state, patch)
}

#[tauri::command]
pub fn update_hit_rects(rects: Vec<HitRect>, state: State<'_, AppState>) {
    if let Ok(mut overlay) = state.overlay.write() {
        overlay.set_logical_hit_rects(rects);
    }
}

#[tauri::command]
pub fn dismiss_notification(card_id: String, app: AppHandle, state: State<'_, AppState>) {
    let dismissed = state
        .notifications
        .queue
        .lock()
        .map(|mut q| q.dismiss(&card_id))
        .unwrap_or(false);

    if dismissed {
        emit_notification_expire(&app, card_id);
        state.notifications.wake.notify_one();
    }
}

#[tauri::command]
pub fn snooze_notification(
    card_id: String,
    minutes: u32,
    app: AppHandle,
    state: State<'_, AppState>,
) -> bool {
    let clamped_mins = minutes.clamp(1, 120);
    let delay_ms = i64::from(clamped_mins) * 60_000;
    let now_ms = SystemClock.now_ms();
    let snoozed = state
        .notifications
        .queue
        .lock()
        .map(|mut q| q.snooze_active(&card_id, delay_ms, now_ms))
        .unwrap_or(false);

    if snoozed {
        emit_notification_expire(&app, card_id);
        state.notifications.wake.notify_one();
    }
    snoozed
}

#[tauri::command]
pub async fn import_pet_pack(
    source_dir: String,
    overwrite: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ImportPetPackResult, String> {
    let settings = state.current_settings();
    let existing_watch = settings
        .pet
        .watch_directories
        .iter()
        .find(|d| !d.trim().is_empty())
        .map(PathBuf::from);

    let (target_watch_root, needs_settings_update) = match existing_watch {
        Some(dir) => (dir, false),
        None => {
            let fallback = app
                .path()
                .app_local_data_dir()
                .map_err(|e| format!("failed to resolve app local data directory: {e}"))?
                .join("pets");
            (fallback, true)
        }
    };

    let src = PathBuf::from(source_dir.trim());
    let dst = target_watch_root.clone();
    let result = tokio::task::spawn_blocking(move || import_pet_pack_from_dir(&src, &dst, overwrite))
        .await
        .map_err(|e| format!("pet pack import task failed: {e}"))??;

    if result.status == ImportPetPackStatus::Imported {
        if needs_settings_update {
            let mut next_dirs = settings.pet.watch_directories.clone();
            let fallback_str = target_watch_root.to_string_lossy().to_string();
            if !next_dirs.contains(&fallback_str) {
                next_dirs.push(fallback_str);
            }
            let patch = SettingsPatch {
                pet: Some(PetSettingsPatch {
                    watch_directories: Some(next_dirs),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let _ = apply_and_broadcast_settings_patch(&app, &state, patch)?;
        }
        let _ = sync_catalog_once(&app).await?;
    }

    Ok(result)
}

#[tauri::command]
pub async fn upsert_reminder(
    reminder: ReminderInput,
    state: State<'_, AppState>,
) -> Result<ReminderRecord, String> {
    let now_secs = SystemClock.now_secs();
    let next_fire_at = compute_next_fire_at(&reminder, now_secs)?;
    let record = state
        .db
        .upsert_reminder(reminder, next_fire_at, now_secs)
        .await?;
    state.notifications.wake.notify_one();
    Ok(record)
}

#[tauri::command]
pub async fn delete_reminder(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    state.db.delete_reminder(id).await?;
    Ok(())
}

#[tauri::command]
pub async fn list_reminders(state: State<'_, AppState>) -> Result<Vec<ReminderRecord>, String> {
    state.db.list_reminders().await
}

#[tauri::command]
pub async fn get_activity_stats(
    range_days: u32,
    state: State<'_, AppState>,
) -> Result<ActivityStats, String> {
    state
        .db
        .get_activity_stats(range_days, SystemClock.now_secs())
        .await
}

#[tauri::command]
pub fn list_monitors() -> Vec<MonitorOption> {
    Win32DisplayProbe
        .monitors()
        .into_iter()
        .map(|m| MonitorOption {
            id: m.id,
            is_primary: m.is_primary,
            width: m.bounds.width(),
            height: m.bounds.height(),
            dpi_scale: m.dpi_scale,
        })
        .collect()
}

#[tauri::command]
pub fn open_logs_folder(state: State<'_, AppState>) -> Result<(), String> {
    fs::create_dir_all(&state.logs_dir)
        .map_err(|e| format!("failed to ensure logs folder exists: {e}"))?;

    open_folder_in_explorer(&state.logs_dir)
}

#[tauri::command]
pub fn open_sparse_package_scripts_folder(app: AppHandle) -> Result<(), String> {
    let bundled_dir = app
        .path()
        .resource_dir()
        .ok()
        .map(|d| d.join("scripts"))
        .filter(|d| d.is_dir());

    let scripts_dir = bundled_dir.unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("scripts")
    });

    if !scripts_dir.is_dir() {
        return Err(format!(
            "Sparse Package scripts folder not found at {}",
            scripts_dir.display()
        ));
    }

    open_folder_in_explorer(&scripts_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::actor::DbActorHandle;
    use crate::db::queries::DiscoveredPet;
    use crate::platform::raw_input::RawInputHandle;
    use crate::sim::{ensure_rpg_engine_ready, persist_rpg_milestone};
    use crate::state::AppStateInit;
    use tempfile::tempdir;

    async fn test_app_state(
        action_center_capability: ActionCenterStatus,
        action_center_mirroring: bool,
    ) -> AppState {
        let dir = tempdir().unwrap();
        let mut settings = AppSettings::default();
        settings.notifications.action_center_mirroring = action_center_mirroring;
        let db = DbActorHandle::spawn_in_memory().unwrap();
        db.sync_discovered_pets(
            vec![DiscoveredPet {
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
            }],
            1_700_000_000,
        )
        .await
        .unwrap();
        let raw_input = RawInputHandle::detached(&settings.input_tracking);
        AppState::new(AppStateInit {
            initial_settings: settings,
            settings_path: dir.path().join("settings.json"),
            settings_recovered: false,
            default_pet_dir: dir.path().to_path_buf(),
            logs_dir: dir.path().join("logs"),
            db,
            raw_input,
            action_center_capability,
            log_guard: None,
        })
    }

    #[tokio::test]
    async fn bootstrap_reports_action_center_available_when_capability_is_available_and_mirroring_is_off() {
        let state = test_app_state(ActionCenterStatus::Available, false).await;
        let payload = build_bootstrap_payload(&state).await.unwrap();

        assert_eq!(payload.action_center_status, ActionCenterStatus::Disabled);
        assert!(
            payload.action_center_available,
            "action_center_available must be true when OS capability is Available even if mirroring is off"
        );
    }

    #[tokio::test]
    async fn bootstrap_reports_action_center_unavailable_when_no_package_identity() {
        let state = test_app_state(ActionCenterStatus::NoPackageIdentity, false).await;
        let payload = build_bootstrap_payload(&state).await.unwrap();

        assert_eq!(
            payload.action_center_status,
            ActionCenterStatus::NoPackageIdentity
        );
        assert!(!payload.action_center_available);
    }

    #[tokio::test]
    async fn persist_rpg_milestone_saves_pet_state_and_profile_to_sqlite() {
        let state = test_app_state(ActionCenterStatus::NoPackageIdentity, false).await;
        ensure_rpg_engine_ready(&state).await.unwrap();

        // Advance RPG engine in memory so gold/kills/wave/xp diverge from initial SQLite row
        {
            let mut rpg_guard = state.sim.rpg.lock().unwrap();
            let engine = rpg_guard.as_mut().unwrap();
            let mut rng = state.sim.rng.lock().unwrap();
            let discovered = state.sim.discovered_pets_cache.read().unwrap().clone();
            let meta_cache = state.pet_meta_cache.read().unwrap().clone();
            for step in 0..40 {
                let _ = engine.tick(
                    0.15,
                    true,
                    &discovered,
                    &meta_cache,
                    &[],
                    1_700_000_000 + step,
                    &mut *rng,
                );
            }
        }

        let (expected_pet, expected_profile) = {
            let guard = state.sim.rpg.lock().unwrap();
            let engine = guard.as_ref().unwrap();
            (engine.pet_state().clone(), engine.profile().clone())
        };

        persist_rpg_milestone(&state).await;

        let saved_pet = state
            .db
            .get_or_create_pet_state("default".to_string(), 1_700_000_000)
            .await
            .unwrap();
        let saved_profile = state.db.get_rpg_profile().await.unwrap();

        assert_eq!(saved_pet.current_wave, expected_pet.current_wave);
        assert_eq!(saved_pet.xp, expected_pet.xp);
        assert_eq!(saved_pet.hp_current, expected_pet.hp_current);
        assert_eq!(saved_profile.gold, expected_profile.gold);
        assert_eq!(saved_profile.total_kills, expected_profile.total_kills);
    }
}
