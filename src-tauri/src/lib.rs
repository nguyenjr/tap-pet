pub mod ipc;
pub mod platform;
pub mod settings;
pub mod state;
pub mod traits;

use std::path::PathBuf;
use std::time::Duration;

use tauri::{AppHandle, Manager, RunEvent, WebviewWindow};

use crate::ipc::commands::{get_overlay_bootstrap, update_hit_rects};
use crate::ipc::events::emit_overlay_visibility;
use crate::ipc::protocol::handle_pet_asset_request;
use crate::platform::fullscreen::Win32FullscreenProbe;
use crate::platform::geometry::{compute_overlay_placement, select_target_monitor};
use crate::platform::hit_test::spawn_hit_test_poller;
use crate::platform::taskbar::{
    apply_overlay_ex_styles, position_overlay_window, Win32DisplayProbe,
};
use crate::state::AppState;
use crate::traits::{DisplayProbe, FullscreenProbe};

const DISPLAY_POLL_INTERVAL: Duration = Duration::from_millis(500);

fn resolve_default_pet_dir(app: &AppHandle) -> PathBuf {
    if let Ok(res_dir) = app.path().resource_dir() {
        let bundled = res_dir.join("resources").join("default-pet");
        if bundled.is_dir() {
            return bundled;
        }
        let direct = res_dir.join("default-pet");
        if direct.is_dir() {
            return direct;
        }
    }

    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("default-pet")
}

#[cfg(windows)]
fn window_hwnd_raw(window: &WebviewWindow) -> Option<isize> {
    window.hwnd().ok().map(|h| h.0 as isize)
}

#[cfg(not(windows))]
fn window_hwnd_raw(_window: &WebviewWindow) -> Option<isize> {
    None
}

fn sync_overlay_placement_and_visibility(
    app: &AppHandle,
    window: &WebviewWindow,
    overlay_hwnd: isize,
    display_probe: &dyn DisplayProbe,
    fullscreen_probe: &dyn FullscreenProbe,
    initial_setup: bool,
) {
    let settings = app.state::<AppState>().current_settings();
    let monitors = display_probe.monitors();
    let Some(monitor) = select_target_monitor(&monitors, settings.taskbar.monitor_id.as_deref())
    else {
        return;
    };

    let taskbar = display_probe.taskbar_state(monitor);
    let mut placement = compute_overlay_placement(monitor, &taskbar, &settings.taskbar);

    if placement.visible
        && settings.general.hide_during_fullscreen
        && fullscreen_probe.is_fullscreen_on_monitor(monitor)
    {
        placement.visible = false;
        placement.hide_reason = Some("fullscreen".to_string());
    }

    let (geometry_changed, visibility_changed, next_visible, next_reason) = {
        let state = app.state::<AppState>();
        let Ok(mut overlay) = state.overlay.write() else {
            return;
        };

        let geom_changed = overlay
            .placement
            .as_ref()
            .map(|prev| prev.rect != placement.rect || prev.dpi_scale != placement.dpi_scale)
            .unwrap_or(true);
        let vis_changed = initial_setup || overlay.visible != placement.visible;

        overlay.set_placement(placement.clone());
        overlay.visible = placement.visible;
        overlay.hide_reason = placement.hide_reason.clone();

        (
            geom_changed,
            vis_changed,
            placement.visible,
            placement
                .hide_reason
                .unwrap_or_else(|| "visible".to_string()),
        )
    };

    if geometry_changed {
        position_overlay_window(overlay_hwnd, placement.rect);
    }

    if visibility_changed {
        if next_visible {
            let _ = window.show();
        } else {
            let _ = window.hide();
        }
        emit_overlay_visibility(app, next_visible, next_reason);
    }
}

fn spawn_display_and_visibility_loop(app: AppHandle, overlay_hwnd: isize) {
    let state = app.state::<AppState>();
    let shutdown = state.shutdown.clone();
    let mut settings_rx = state.settings_tx.subscribe();

    tauri::async_runtime::spawn(async move {
        let display_probe = Win32DisplayProbe;
        let fullscreen_probe = Win32FullscreenProbe::new(overlay_hwnd);
        let mut ticker = tokio::time::interval(DISPLAY_POLL_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = ticker.tick() => {},
                changed = settings_rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                }
            }

            let app_for_main = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(window) = app_for_main.get_webview_window("overlay") {
                    sync_overlay_placement_and_visibility(
                        &app_for_main,
                        &window,
                        overlay_hwnd,
                        &display_probe,
                        &fullscreen_probe,
                        false,
                    );
                }
            });
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .register_uri_scheme_protocol("pet-asset", |ctx, request| {
            let app_handle = ctx.app_handle();
            let catalog = app_handle
                .try_state::<AppState>()
                .and_then(|state| state.pet_catalog.read().ok().map(|g| g.clone()))
                .unwrap_or_default();
            handle_pet_asset_request(&catalog, request)
        })
        .invoke_handler(tauri::generate_handler![
            get_overlay_bootstrap,
            update_hit_rects,
        ])
        .setup(|app| {
            let default_pet_dir = resolve_default_pet_dir(app.handle());
            app.manage(AppState::new(default_pet_dir));

            if let Some(overlay_window) = app.get_webview_window("overlay") {
                if let Some(hwnd_raw) = window_hwnd_raw(&overlay_window) {
                    apply_overlay_ex_styles(hwnd_raw);

                    let display_probe = Win32DisplayProbe;
                    let fullscreen_probe = Win32FullscreenProbe::new(hwnd_raw);
                    sync_overlay_placement_and_visibility(
                        app.handle(),
                        &overlay_window,
                        hwnd_raw,
                        &display_probe,
                        &fullscreen_probe,
                        true,
                    );

                    spawn_hit_test_poller(app.handle().clone(), hwnd_raw);
                    spawn_display_and_visibility_loop(app.handle().clone(), hwnd_raw);
                } else {
                    let _ = overlay_window.show();
                }
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Tap Pet application");

    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { .. } | RunEvent::Exit = event {
            if let Some(state) = app_handle.try_state::<AppState>() {
                state.shutdown.cancel();
            }
        }
    });
}
