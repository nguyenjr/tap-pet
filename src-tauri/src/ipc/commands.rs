use std::fs;
use std::process::Command;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

use crate::db::queries::ActivityStats;
use crate::ipc::types::BootstrapPayload;
use crate::platform::geometry::HitRect;
use crate::settings::{save_atomic, AppSettings, SettingsPatch};
use crate::state::AppState;

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[tauri::command]
pub async fn bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapPayload, String> {
    let settings = (*state.current_settings()).clone();
    let discovered_pets = state.db.list_discovered_pets().await?;
    let active_pet = state
        .active_pet_meta
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default();

    let now_secs = now_unix_secs();
    let active_pet_state = state
        .db
        .get_or_create_pet_state(active_pet.slug.clone(), now_secs)
        .await?;
    let rpg_profile = state.db.get_rpg_profile().await?;

    Ok(BootstrapPayload {
        settings,
        discovered_pets,
        active_pet,
        active_pet_state,
        rpg_profile,
        action_center_available: false,
        settings_recovered: state.settings_recovered,
    })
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

    Ok(updated)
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
pub async fn get_activity_stats(
    range_days: u32,
    state: State<'_, AppState>,
) -> Result<ActivityStats, String> {
    state
        .db
        .get_activity_stats(range_days, now_unix_secs())
        .await
}

#[tauri::command]
pub fn open_logs_folder(state: State<'_, AppState>) -> Result<(), String> {
    fs::create_dir_all(&state.logs_dir)
        .map_err(|e| format!("failed to ensure logs folder exists: {e}"))?;

    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg(&state.logs_dir)
            .spawn()
            .map_err(|e| format!("failed to open logs folder in Explorer: {e}"))?;
    }

    #[cfg(not(windows))]
    {
        let _ = &state.logs_dir;
    }

    Ok(())
}
