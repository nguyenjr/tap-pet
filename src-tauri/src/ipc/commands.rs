use std::fs;
use std::sync::Arc;

use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

use crate::db::queries::{ActivityStats, EquippedItem, PetState};
use crate::ipc::events::{
    emit_active_pet_changed, emit_companion_action, emit_notification_expire, emit_rpg_snapshot,
    emit_settings_updated,
};
use crate::ipc::types::{BootstrapPayload, InventorySnapshot, PetAssetMeta};
use crate::notifications::action_center::ActionCenterStatus;
use crate::notifications::reminders::{compute_next_fire_at, ReminderInput, ReminderRecord};
use crate::platform::geometry::HitRect;
use crate::platform::open_folder_in_explorer;
use crate::settings::{
    save_atomic, AppSettings, PetSettingsPatch, RpgSettingsPatch, SettingsPatch,
};
use crate::sim::companion::CompanionAction;
use crate::sim::rpg::{LootClaimResult, RpgEngine};
use crate::state::AppState;
use crate::traits::{Clock, SystemClock};

/// Ensures `state.sim.rpg` is initialized with the active Pet, Equipment bonuses, and `RpgProfile`.
pub async fn ensure_rpg_engine_ready(state: &AppState) -> Result<(), String> {
    let already_init = state
        .sim
        .rpg
        .lock()
        .map(|guard| guard.is_some())
        .unwrap_or(false);
    if already_init {
        return Ok(());
    }

    let settings = state.current_settings();
    let active_meta = state
        .active_pet_meta
        .read()
        .map(|g| g.clone())
        .unwrap_or_default();
    let now_secs = SystemClock.now_secs();

    let pet_state = state
        .db
        .get_or_create_pet_state(active_meta.slug.clone(), now_secs)
        .await?;
    let profile = state.db.get_rpg_profile().await?;
    let bonuses = state
        .db
        .compute_pet_equipment_bonuses(active_meta.slug.clone())
        .await?;
    let discovered_pets = state.db.list_discovered_pets().await?;
    if let Ok(mut cache) = state.sim.discovered_pets_cache.write() {
        *cache = discovered_pets.clone();
    }

    let mut rpg_guard = state
        .sim
        .rpg
        .lock()
        .map_err(|_| "RPG engine lock poisoned".to_string())?;
    if rpg_guard.is_none() {
        let mut rng = state
            .sim
            .rng
            .lock()
            .map_err(|_| "RNG lock poisoned".to_string())?;
        let engine = RpgEngine::new(
            pet_state,
            active_meta.display_name,
            active_meta.sprite_url,
            active_meta.atlas_version,
            bonuses,
            profile,
            &discovered_pets,
            &settings.rpg.excluded_enemy_slugs,
            &mut *rng,
        );
        *rpg_guard = Some(engine);
    }

    Ok(())
}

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
        state
            .sim
            .rpg
            .lock()
            .ok()
            .and_then(|mut guard| guard.as_mut().map(|engine| engine.build_snapshot()))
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
    let previous = state.current_settings();
    let mut updated = (*previous).clone();
    updated.apply_patch(patch);

    save_atomic(&state.settings_path, &updated)?;

    if updated.general.launch_on_startup != previous.general.launch_on_startup {
        sync_autostart_state(app, updated.general.launch_on_startup);
    }

    state
        .raw_input
        .counters()
        .sync_from_settings(&updated.input_tracking);

    let _ = state.settings_tx.send(Arc::new(updated.clone()));
    state.sync_tray_labels();
    emit_settings_updated(app, updated.clone());

    Ok(updated)
}

/// Persists the current in-memory RPG `PetState` and `RpgProfile` milestone to SQLite
/// when leaving Idle RPG Mode (shared by both `set_mode` IPC and the System Tray toggle).
pub async fn persist_rpg_milestone(state: &AppState) {
    let to_save = state
        .sim
        .rpg
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|e| (e.pet_state().clone(), e.profile().clone())));
    if let Some((pet_state, profile)) = to_save {
        if let Err(err) = state.db.save_pet_state(pet_state).await {
            tracing::warn!(%err, "Failed to persist PetState milestone on mode switch");
        }
        if let Err(err) = state.db.save_rpg_profile(profile).await {
            tracing::warn!(%err, "Failed to persist RpgProfile milestone on mode switch");
        }
    }
}

/// Switches between Companion Mode and Idle RPG Mode, broadcasting updated settings,
/// emitting the initial snapshot or Companion Idle action, and persisting RPG milestones
/// when leaving Idle RPG Mode.
pub async fn switch_mode(
    app: &AppHandle,
    state: &AppState,
    rpg_active: bool,
) -> Result<(), String> {
    let patch = SettingsPatch {
        rpg: Some(RpgSettingsPatch {
            rpg_active: Some(rpg_active),
            ..Default::default()
        }),
        ..Default::default()
    };
    apply_and_broadcast_settings_patch(app, state, patch)?;

    if rpg_active {
        ensure_rpg_engine_ready(state).await?;
        let snapshot = state
            .sim
            .rpg
            .lock()
            .ok()
            .and_then(|mut g| g.as_mut().map(|e| e.build_snapshot()));
        if let Some(snap) = snapshot {
            emit_rpg_snapshot(app, snap);
        }
    } else {
        persist_rpg_milestone(state).await;
        emit_companion_action(app, CompanionAction::Idle);
    }

    Ok(())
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

    let next_meta = PetAssetMeta {
        slug: target.slug.clone(),
        display_name: target.display_name.clone(),
        sprite_url: format!("pet-asset://localhost/{}/{}", target.slug, target.sprite_file),
        atlas_version: target.atlas_version,
        cell_width: 192,
        cell_height: 208,
        columns: 8,
        rows: if target.atlas_version == 2 { 11 } else { 9 },
    };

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

    let now_secs = SystemClock.now_secs();
    let incoming_state = state
        .db
        .get_or_create_pet_state(target.slug.clone(), now_secs)
        .await?;
    let incoming_bonuses = state
        .db
        .compute_pet_equipment_bonuses(target.slug.clone())
        .await?;

    // If RPG engine is running, persist outgoing Pet mid-wave and spawn fresh Wave for incoming Pet
    let switch_result = {
        let mut rpg_guard = state
            .sim
            .rpg
            .lock()
            .map_err(|_| "RPG engine lock poisoned".to_string())?;
        if let Some(engine) = rpg_guard.as_mut() {
            let mut rng = state
                .sim
                .rng
                .lock()
                .map_err(|_| "RNG lock poisoned".to_string())?;
            Some(engine.switch_pet(
                incoming_state.clone(),
                next_meta.display_name.clone(),
                next_meta.sprite_url.clone(),
                next_meta.atlas_version,
                incoming_bonuses,
                &discovered,
                &updated_settings.rpg.excluded_enemy_slugs,
                &mut *rng,
            ))
        } else {
            None
        }
    };

    if let Some((outgoing_state, snapshot)) = switch_result {
        let _ = state.db.save_pet_state(outgoing_state).await;
        if updated_settings.rpg.rpg_active {
            emit_rpg_snapshot(&app, snapshot);
        }
    }

    Ok(incoming_state)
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
    state
        .db
        .add_inventory_item(
            claimed.item_id.clone(),
            claimed.item_type,
            claimed.item_name.clone(),
            claimed.bonuses,
            now_secs,
        )
        .await?;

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
pub fn open_logs_folder(state: State<'_, AppState>) -> Result<(), String> {
    fs::create_dir_all(&state.logs_dir)
        .map_err(|e| format!("failed to ensure logs folder exists: {e}"))?;

    open_folder_in_explorer(&state.logs_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::actor::DbActorHandle;
    use crate::db::queries::DiscoveredPet;
    use crate::platform::raw_input::RawInputHandle;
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

        assert_eq!(payload.action_center_status, ActionCenterStatus::Disabled);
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
            for step in 0..40 {
                let _ = engine.tick(0.15, true, &discovered, &[], 1_700_000_000 + step, &mut *rng);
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
