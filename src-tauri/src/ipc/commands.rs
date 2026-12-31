use tauri::State;

use crate::ipc::types::OverlayBootstrapPayload;
use crate::platform::geometry::HitRect;
use crate::state::AppState;

#[tauri::command]
pub fn get_overlay_bootstrap(state: State<'_, AppState>) -> OverlayBootstrapPayload {
    let settings = (*state.current_settings()).clone();
    let active_pet = state
        .active_pet_meta
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default();

    OverlayBootstrapPayload {
        settings,
        active_pet,
    }
}

#[tauri::command]
pub fn update_hit_rects(rects: Vec<HitRect>, state: State<'_, AppState>) {
    if let Ok(mut overlay) = state.overlay.write() {
        overlay.set_logical_hit_rects(rects);
    }
}
