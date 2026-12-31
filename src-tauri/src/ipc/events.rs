use tauri::{AppHandle, Emitter};

use crate::db::queries::DiscoveredPet;
use crate::ipc::types::{
    InputPulseEvent, NotificationCard, NotificationExpireEvent, OverlayVisibilityEvent,
    INPUT_PULSE_EVENT, NOTIFICATION_EXPIRE_EVENT, NOTIFICATION_SHOW_EVENT,
    OVERLAY_VISIBILITY_EVENT, PETS_CATALOG_UPDATED_EVENT,
};

pub fn emit_overlay_visibility(app: &AppHandle, visible: bool, reason: impl Into<String>) {
    let payload = OverlayVisibilityEvent {
        visible,
        reason: reason.into(),
    };
    if let Err(err) = app.emit(OVERLAY_VISIBILITY_EVENT, payload) {
        tracing::warn!(%err, "Failed to emit overlay:visibility event");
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
