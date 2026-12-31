use tauri::{AppHandle, Emitter};

use crate::ipc::types::{OverlayVisibilityEvent, OVERLAY_VISIBILITY_EVENT};

pub fn emit_overlay_visibility(app: &AppHandle, visible: bool, reason: impl Into<String>) {
    let payload = OverlayVisibilityEvent {
        visible,
        reason: reason.into(),
    };
    if let Err(err) = app.emit(OVERLAY_VISIBILITY_EVENT, payload) {
        tracing::warn!(%err, "Failed to emit overlay:visibility event");
    }
}
