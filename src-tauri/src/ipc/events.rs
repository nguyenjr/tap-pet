use tauri::{AppHandle, Emitter};

use crate::db::queries::DiscoveredPet;
use crate::ipc::types::{
    InputPulseEvent, NotificationCard, NotificationExpireEvent, OverlayCursorEvent,
    OverlayVisibilityEvent, PetAssetMeta, COMPANION_ACTION_EVENT, INPUT_PULSE_EVENT,
    NOTIFICATION_EXPIRE_EVENT, NOTIFICATION_SHOW_EVENT, OVERLAY_CURSOR_EVENT,
    OVERLAY_VISIBILITY_EVENT, PETS_CATALOG_UPDATED_EVENT, PET_ACTIVE_CHANGED_EVENT,
    RPG_SNAPSHOT_EVENT, RPG_TICK_EVENT, SETTINGS_UPDATED_EVENT,
};
use crate::settings::AppSettings;
use crate::sim::companion::CompanionAction;
use crate::sim::rpg::{RpgSnapshot, RpgTickDiff};

pub fn emit_overlay_visibility(app: &AppHandle, visible: bool, reason: impl Into<String>) {
    let payload = OverlayVisibilityEvent {
        visible,
        reason: reason.into(),
    };
    if let Err(err) = app.emit(OVERLAY_VISIBILITY_EVENT, payload) {
        tracing::warn!(%err, "Failed to emit overlay:visibility event");
    }
}

pub fn emit_overlay_cursor(app: &AppHandle, x: f64, y: f64) {
    let payload = OverlayCursorEvent { x, y };
    if let Err(err) = app.emit(OVERLAY_CURSOR_EVENT, payload) {
        tracing::warn!(%err, "Failed to emit overlay:cursor event");
    }
}

pub fn emit_pets_catalog_updated(app: &AppHandle, pets: Vec<DiscoveredPet>) {
    if let Err(err) = app.emit(PETS_CATALOG_UPDATED_EVENT, pets) {
        tracing::warn!(%err, "Failed to emit pets:catalog_updated event");
    }
}

pub fn emit_notification_card(app: &AppHandle, card: NotificationCard) {
    if let Err(err) = app.emit(NOTIFICATION_SHOW_EVENT, card) {
        tracing::warn!(%err, "Failed to emit notification:show event");
    }
}

pub fn emit_notification_expire(app: &AppHandle, card_id: impl Into<String>) {
    let payload = NotificationExpireEvent {
        card_id: card_id.into(),
    };
    if let Err(err) = app.emit(NOTIFICATION_EXPIRE_EVENT, payload) {
        tracing::warn!(%err, "Failed to emit notification:expire event");
    }
}

pub fn emit_input_pulse(app: &AppHandle, keys: u32, clicks: u32) {
    if keys == 0 && clicks == 0 {
        return;
    }
    let payload = InputPulseEvent { keys, clicks };
    if let Err(err) = app.emit(INPUT_PULSE_EVENT, payload) {
        tracing::warn!(%err, "Failed to emit input:pulse event");
    }
}

pub fn emit_rpg_snapshot(app: &AppHandle, snapshot: RpgSnapshot) {
    if let Err(err) = app.emit(RPG_SNAPSHOT_EVENT, snapshot) {
        tracing::warn!(%err, "Failed to emit rpg:snapshot event");
    }
}

pub fn emit_rpg_tick(app: &AppHandle, diff: RpgTickDiff) {
    if let Err(err) = app.emit(RPG_TICK_EVENT, diff) {
        tracing::warn!(%err, "Failed to emit rpg:tick event");
    }
}

pub fn emit_companion_action(app: &AppHandle, action: CompanionAction) {
    if let Err(err) = app.emit(COMPANION_ACTION_EVENT, action) {
        tracing::warn!(%err, "Failed to emit companion:action event");
    }
}

pub fn emit_settings_updated(app: &AppHandle, settings: AppSettings) {
    if let Err(err) = app.emit(SETTINGS_UPDATED_EVENT, settings) {
        tracing::warn!(%err, "Failed to emit settings:updated event");
    }
}

pub fn emit_active_pet_changed(app: &AppHandle, pet: PetAssetMeta) {
    if let Err(err) = app.emit(PET_ACTIVE_CHANGED_EVENT, pet) {
        tracing::warn!(%err, "Failed to emit pet:active_changed event");
    }
}
