use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Availability and permission status of the Windows Action Center Mirrored Notification bridge.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum ActionCenterStatus {
    Available,
    NoPackageIdentity,
    PermissionDenied,
    Disabled,
}

/// Raw toast payload extracted from Windows Action Center before `ignored_apps` filtering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirroredToast {
    pub os_id: u32,
    pub app_aumid: Option<String>,
    pub app_name: Option<String>,
    pub title: String,
    pub body: Option<String>,
}

/// Thin platform seam for Windows Action Center (`UserNotificationListener`) mirroring.
pub trait NotificationBridge: Send + Sync {
    /// Underlying OS capability and permission state independent of the user's toggle.
    fn capability_status(&self) -> ActionCenterStatus;

    /// Returns any newly observed Action Center toasts since the last poll.
    fn poll_new_notifications(&self) -> Vec<MirroredToast>;
}

/// Combines OS capability status with the user's `action_center_mirroring` setting.
///
/// Unsigned builds (`NoPackageIdentity`) always report `NoPackageIdentity` even when
/// `mirroring_enabled` is `false`, so Settings clearly indicates unavailability.
pub const fn resolve_effective_action_center_status(
    capability: ActionCenterStatus,
    mirroring_enabled: bool,
) -> ActionCenterStatus {
    match capability {
        ActionCenterStatus::NoPackageIdentity => ActionCenterStatus::NoPackageIdentity,
        ActionCenterStatus::Available
        | ActionCenterStatus::PermissionDenied
        | ActionCenterStatus::Disabled => {
            if !mirroring_enabled {
                ActionCenterStatus::Disabled
            } else {
                capability
            }
        }
    }
}

/// Runtime Package Identity probe via Win32 `GetCurrentPackageFullName`.
#[cfg(windows)]
pub fn has_windows_package_identity() -> bool {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{
        APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS,
    };
    use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;

    let mut length: u32 = 0;
    let err = unsafe { GetCurrentPackageFullName(&mut length, PWSTR::null()) };
    if err == APPMODEL_ERROR_NO_PACKAGE {
        return false;
    }
    err == ERROR_INSUFFICIENT_BUFFER || err == ERROR_SUCCESS
}

#[cfg(not(windows))]
pub fn has_windows_package_identity() -> bool {
    false
}

#[cfg(all(windows, feature = "winrt-action-center"))]
#[derive(Default)]
struct SeenToasts {
    initialized: bool,
    ids: std::collections::HashSet<u32>,
}

/// Production Windows Action Center bridge with graceful degradation when unsigned or denied.
pub struct WinRtActionCenterBridge {
    capability: ActionCenterStatus,
    #[cfg(all(windows, feature = "winrt-action-center"))]
    seen_state: std::sync::Mutex<SeenToasts>,
}

impl WinRtActionCenterBridge {
    pub fn probe_startup() -> Self {
        if !has_windows_package_identity() {
            tracing::info!(
                "No Windows Package Identity detected; Action Center mirroring will degrade gracefully"
            );
            return Self {
                capability: ActionCenterStatus::NoPackageIdentity,
                #[cfg(all(windows, feature = "winrt-action-center"))]
                seen_state: std::sync::Mutex::new(SeenToasts::default()),
            };
        }

        #[cfg(all(windows, feature = "winrt-action-center"))]
        {
            let capability = winrt_impl::query_access_status();
            tracing::info!(?capability, "Action Center WinRT listener capability probed");
            Self {
                capability,
                seen_state: std::sync::Mutex::new(SeenToasts::default()),
            }
        }

        #[cfg(not(all(windows, feature = "winrt-action-center")))]
        {
            tracing::info!(
                "Built without `winrt-action-center` feature; Action Center mirroring unavailable"
            );
            Self {
                capability: ActionCenterStatus::NoPackageIdentity,
            }
        }
    }
}

impl NotificationBridge for WinRtActionCenterBridge {
    fn capability_status(&self) -> ActionCenterStatus {
        self.capability
    }

    fn poll_new_notifications(&self) -> Vec<MirroredToast> {
        if self.capability != ActionCenterStatus::Available {
            return Vec::new();
        }

        #[cfg(all(windows, feature = "winrt-action-center"))]
        {
            winrt_impl::poll_toasts(&self.seen_state)
        }

        #[cfg(not(all(windows, feature = "winrt-action-center")))]
        {
            Vec::new()
        }
    }
}

#[cfg(all(windows, feature = "winrt-action-center"))]
mod winrt_impl {
    use std::collections::HashSet;
    use std::sync::Mutex;

    use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};
    use windows::UI::Notifications::Management::{
        UserNotificationListener, UserNotificationListenerAccessStatus,
    };

    use super::{ActionCenterStatus, MirroredToast, SeenToasts};

    pub fn query_access_status() -> ActionCenterStatus {
        let Ok(listener) = UserNotificationListener::Current() else {
            return ActionCenterStatus::NoPackageIdentity;
        };
        match listener.GetAccessStatus() {
            Ok(UserNotificationListenerAccessStatus::Allowed) => ActionCenterStatus::Available,
            Ok(UserNotificationListenerAccessStatus::Denied) => {
                ActionCenterStatus::PermissionDenied
            }
            Ok(UserNotificationListenerAccessStatus::Unspecified) => {
                // Attempt to request access once if unspecified.
                match listener.RequestAccessAsync().and_then(|op| op.get()) {
                    Ok(UserNotificationListenerAccessStatus::Allowed) => {
                        ActionCenterStatus::Available
                    }
                    Ok(UserNotificationListenerAccessStatus::Denied) => {
                        ActionCenterStatus::PermissionDenied
                    }
                    _ => ActionCenterStatus::PermissionDenied,
                }
            }
            _ => ActionCenterStatus::PermissionDenied,
        }
    }

    pub fn poll_toasts(seen_state: &Mutex<SeenToasts>) -> Vec<MirroredToast> {
        let Ok(listener) = UserNotificationListener::Current() else {
            return Vec::new();
        };
        let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast) else {
            return Vec::new();
        };
        let Ok(list) = op.get() else {
            return Vec::new();
        };

        let mut seen = match seen_state.lock() {
            Ok(guard) => guard,
            Err(_) => return Vec::new(),
        };

        let count = list.Size().unwrap_or(0);
        let mut current_ids = HashSet::with_capacity(count as usize);

        // On the first poll, seed existing toasts so turning on mirroring never floods old alerts.
        if !seen.initialized {
            for i in 0..count {
                if let Ok(id) = list.GetAt(i).and_then(|n| n.Id()) {
                    current_ids.insert(id);
                }
            }
            seen.ids = current_ids;
            seen.initialized = true;
            return Vec::new();
        }

        let mut out = Vec::new();
        let toast_binding_name = KnownNotificationBindings::ToastGeneric().ok();

        for i in 0..count {
            let Ok(notif) = list.GetAt(i) else {
                continue;
            };
            let Ok(id) = notif.Id() else {
                continue;
            };
            current_ids.insert(id);
            if seen.ids.contains(&id) {
                continue;
            }

            let app_info = notif.AppInfo().ok();
            let app_aumid = app_info
                .as_ref()
                .and_then(|info| info.AppUserModelId().ok())
                .map(|s| s.to_string());
            let app_name = app_info
                .as_ref()
                .and_then(|info| info.DisplayInfo().ok())
                .and_then(|di| di.DisplayName().ok())
                .map(|s| s.to_string());

            let mut lines: Vec<String> = Vec::new();
            if let (Some(ref binding_name), Ok(visual)) = (
                &toast_binding_name,
                notif.Notification().and_then(|n| n.Visual()),
            ) {
                if let Ok(binding) = visual.GetBinding(binding_name) {
                    if let Ok(text_elems) = binding.GetTextElements() {
                        let t_count = text_elems.Size().unwrap_or(0);
                        for j in 0..t_count {
                            if let Ok(elem) = text_elems.GetAt(j) {
                                if let Ok(text) = elem.Text() {
                                    let s = text.to_string();
                                    if !s.trim().is_empty() {
                                        lines.push(s);
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if lines.is_empty() {
                continue;
            }

            let title = lines.remove(0);
            let body = if lines.is_empty() {
                None
            } else {
                Some(lines.join(" "))
            };

            out.push(MirroredToast {
                os_id: id,
                app_aumid,
                app_name,
                title,
                body,
            });
        }

        // Replace seen IDs with currently present toasts so dismissed notifications do not leak memory.
        seen.ids = current_ids;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_status_reports_disabled_when_capable_and_mirroring_is_off() {
        assert_eq!(
            resolve_effective_action_center_status(ActionCenterStatus::Available, false),
            ActionCenterStatus::Disabled
        );
        assert_eq!(
            resolve_effective_action_center_status(ActionCenterStatus::NoPackageIdentity, false),
            ActionCenterStatus::NoPackageIdentity
        );
    }

    #[test]
    fn effective_status_preserves_os_capability_when_mirroring_is_on() {
        assert_eq!(
            resolve_effective_action_center_status(ActionCenterStatus::Available, true),
            ActionCenterStatus::Available
        );
        assert_eq!(
            resolve_effective_action_center_status(ActionCenterStatus::NoPackageIdentity, true),
            ActionCenterStatus::NoPackageIdentity
        );
        assert_eq!(
            resolve_effective_action_center_status(ActionCenterStatus::PermissionDenied, true),
            ActionCenterStatus::PermissionDenied
        );
    }

    #[test]
    fn startup_probe_degrades_gracefully_without_package_identity() {
        let bridge = WinRtActionCenterBridge::probe_startup();
        // Unsigned cargo test binaries do not have MSIX Package Identity.
        assert_eq!(bridge.capability_status(), ActionCenterStatus::NoPackageIdentity);
        assert!(bridge.poll_new_notifications().is_empty());
    }
}
