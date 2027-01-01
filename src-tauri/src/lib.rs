pub mod assets;
pub mod db;
pub mod ipc;
pub mod logging;
pub mod notifications;
pub mod platform;
pub mod settings;
pub mod sim;
pub mod state;
pub mod traits;

use std::path::PathBuf;
use std::time::Duration;

use tauri::menu::{MenuBuilder, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_autostart::MacosLauncher;

use crate::assets::watcher::{spawn_pet_watcher, sync_catalog_once};
use crate::db::actor::DbActorHandle;
use crate::ipc::commands::{
    apply_and_broadcast_settings_patch, bootstrap_state, claim_loot, delete_reminder,
    dismiss_notification, equip_item, get_activity_stats, get_inventory, import_pet_pack,
    list_monitors, list_reminders, open_logs_folder, open_sparse_package_scripts_folder,
    select_active_pet, set_mode, snooze_notification, sync_autostart_state, update_hit_rects,
    update_settings, upsert_reminder,
};
use crate::ipc::protocol::handle_pet_asset_request;
use crate::ipc::types::NotificationCard;
use crate::logging::init_logging;
use crate::notifications::action_center::{NotificationBridge, WinRtActionCenterBridge};
use crate::notifications::reminders::spawn_notification_loop;
use crate::platform::fullscreen::Win32FullscreenProbe;
use crate::platform::hit_test::spawn_hit_test_poller;
use crate::platform::raw_input::{
    align_bucket_start, spawn_input_flusher, RawInputHandle, DEFAULT_BUCKET_INTERVAL_SECS,
};
use crate::platform::taskbar::{
    apply_overlay_ex_styles, spawn_display_and_visibility_loop,
    sync_overlay_placement_and_visibility, Win32DisplayProbe,
};
use crate::settings::{load_or_recover, InputTrackingSettingsPatch, SettingsPatch};
use crate::sim::{spawn_sim_loop, switch_mode};
use crate::state::{AppState, AppStateInit, TrayMenuItems};
use crate::traits::{Clock, SystemClock};

const TRAY_ID_TOGGLE_MODE: &str = "tray_toggle_mode";
const TRAY_ID_TOGGLE_INPUT: &str = "tray_toggle_input";
const TRAY_ID_TOGGLE_OVERLAY: &str = "tray_toggle_overlay";
const TRAY_ID_OPEN_SETTINGS: &str = "tray_open_settings";
const TRAY_ID_QUIT: &str = "tray_quit";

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

/// Opens the lazy-created Settings & Stats window, or focuses it if already open.
pub fn open_or_focus_settings_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("settings") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }

    match WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("Tap Pet — Settings & Stats")
        .inner_size(900.0, 650.0)
        .min_inner_size(720.0, 520.0)
        .center()
        .resizable(true)
        .build()
    {
        Ok(window) => {
            let _ = window.show();
            let _ = window.set_focus();
        }
        Err(err) => {
            tracing::error!(%err, "Failed to create lazy Settings & Stats window");
        }
    }
}

fn perform_ordered_shutdown(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        if !state.shutdown.is_cancelled() {
            tracing::info!("Initiating ordered Tap Pet shutdown");
            state.shutdown.cancel();
            state.raw_input.shutdown();

            let (keys, clicks) = state.raw_input.counters().drain_pending();
            if keys > 0 || clicks > 0 {
                let bucket_start =
                    align_bucket_start(SystemClock.now_secs(), DEFAULT_BUCKET_INTERVAL_SECS);
                let rpg_active = state.current_settings().rpg.rpg_active;
                if let Err(err) =
                    state
                        .db
                        .flush_input_bucket_blocking(bucket_start, rpg_active, keys, clicks)
                {
                    tracing::warn!(%err, "Failed to flush final input bucket on shutdown");
                }
            }

            // Persist active Pet HP/XP/current_wave and global rpg_profile before closing SQLite
            if let Some((mut pet_state, mut profile)) = state.sim.capture_rpg_persistence() {
                let now_secs = SystemClock.now_secs();
                pet_state.updated_at = now_secs;
                profile.updated_at = now_secs;
                if let Err(err) = state.db.save_pet_state_blocking(pet_state) {
                    tracing::warn!(%err, "Failed to persist final PetState on shutdown");
                }
                if let Err(err) = state.db.save_rpg_profile_blocking(profile) {
                    tracing::warn!(%err, "Failed to persist final RpgProfile on shutdown");
                }
            }

            state.db.shutdown_blocking();
        }
    }
}

fn setup_system_tray(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let state = app.state::<AppState>();
    let settings = state.current_settings();

    let mode_label = if settings.rpg.rpg_active {
        "Switch to Companion Mode"
    } else {
        "Switch to Idle RPG Mode"
    };
    let input_label = if settings.input_tracking.enabled {
        "Pause Input Tracking"
    } else {
        "Resume Input Tracking"
    };

    let toggle_mode = MenuItem::with_id(app, TRAY_ID_TOGGLE_MODE, mode_label, true, None::<&str>)?;
    let toggle_input =
        MenuItem::with_id(app, TRAY_ID_TOGGLE_INPUT, input_label, true, None::<&str>)?;
    let toggle_overlay =
        MenuItem::with_id(app, TRAY_ID_TOGGLE_OVERLAY, "Hide Overlay", true, None::<&str>)?;
    let open_settings = MenuItem::with_id(
        app,
        TRAY_ID_OPEN_SETTINGS,
        "Settings & Stats…",
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, TRAY_ID_QUIT, "Quit", true, None::<&str>)?;

    let menu = MenuBuilder::new(app)
        .item(&toggle_mode)
        .item(&toggle_input)
        .item(&toggle_overlay)
        .separator()
        .item(&open_settings)
        .separator()
        .item(&quit)
        .build()?;

    if let Ok(mut guard) = state.tray_menu.write() {
        *guard = Some(TrayMenuItems {
            toggle_mode,
            toggle_input,
            toggle_overlay,
        });
    }

    let mut tray_builder = TrayIconBuilder::with_id("tap-pet-tray")
        .menu(&menu)
        .tooltip("Tap Pet")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            TRAY_ID_TOGGLE_MODE => {
                let app_handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let state = app_handle.state::<AppState>();
                    let next = !state.current_settings().rpg.rpg_active;
                    if let Err(err) = switch_mode(&app_handle, &state, next).await {
                        tracing::error!(%err, "Failed to toggle Companion / Idle RPG Mode");
                    }
                });
            }
            TRAY_ID_TOGGLE_INPUT => {
                let state = app.state::<AppState>();
                let next = !state.current_settings().input_tracking.enabled;
                let patch = SettingsPatch {
                    input_tracking: Some(InputTrackingSettingsPatch {
                        enabled: Some(next),
                        ..Default::default()
                    }),
                    ..Default::default()
                };
                if let Err(err) = apply_and_broadcast_settings_patch(app, &state, patch) {
                    tracing::error!(%err, "Failed to toggle Input Tracking");
                }
            }
            TRAY_ID_TOGGLE_OVERLAY => {
                let state = app.state::<AppState>();
                if let Ok(mut overlay) = state.overlay.write() {
                    overlay.user_hidden = !overlay.user_hidden;
                }
                state.sync_tray_labels();

                if let Some(window) = app.get_webview_window("overlay") {
                    if let Some(hwnd_raw) = window_hwnd_raw(&window) {
                        let display_probe = Win32DisplayProbe;
                        let fullscreen_probe = Win32FullscreenProbe::new(hwnd_raw);
                        sync_overlay_placement_and_visibility(
                            app,
                            &window,
                            hwnd_raw,
                            &display_probe,
                            &fullscreen_probe,
                            false,
                        );
                    }
                }
            }
            TRAY_ID_OPEN_SETTINGS => {
                open_or_focus_settings_window(app);
            }
            TRAY_ID_QUIT => {
                perform_ordered_shutdown(app);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                open_or_focus_settings_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        tray_builder = tray_builder.icon(icon.clone());
    }

    tray_builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tracing::info!("Second instance detected; focusing Settings & Stats window");
            open_or_focus_settings_window(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_dialog::init())
        .register_uri_scheme_protocol("pet-asset", |ctx, request| {
            let app_handle = ctx.app_handle();
            let catalog = app_handle
                .try_state::<AppState>()
                .and_then(|state| state.pet_catalog.read().ok().map(|g| g.clone()))
                .unwrap_or_default();
            handle_pet_asset_request(&catalog, request)
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap_state,
            update_settings,
            update_hit_rects,
            set_mode,
            select_active_pet,
            claim_loot,
            equip_item,
            get_inventory,
            dismiss_notification,
            snooze_notification,
            import_pet_pack,
            upsert_reminder,
            delete_reminder,
            list_reminders,
            get_activity_stats,
            list_monitors,
            open_logs_folder,
            open_sparse_package_scripts_folder,
        ])
        .setup(|app| {
            let data_dir = app
                .path()
                .app_local_data_dir()
                .map_err(|e| format!("failed to resolve app_local_data_dir: {e}"))?;
            let logs_dir = data_dir.join("logs");
            let settings_path = data_dir.join("settings.json");
            let db_path = data_dir.join("tappet.db");

            let log_guard = match init_logging(&logs_dir) {
                Ok(g) => Some(g),
                Err(err) => {
                    eprintln!("Warning: failed to initialize file logging: {err}");
                    None
                }
            };

            tracing::info!("Starting Tap Pet");

            let mut load_outcome = load_or_recover(&settings_path, SystemClock.now_secs())?;
            load_outcome.settings.rpg.rpg_active = load_outcome.settings.rpg.start_in_rpg_mode;
            let db = DbActorHandle::spawn_file(db_path)?;
            let raw_input = match RawInputHandle::spawn(&load_outcome.settings.input_tracking) {
                Ok(handle) => handle,
                Err(err) => {
                    tracing::error!(%err, "Failed to start Raw Input thread; continuing with detached counters");
                    RawInputHandle::detached(&load_outcome.settings.input_tracking)
                }
            };
            let default_pet_dir = resolve_default_pet_dir(app.handle());
            let action_center_bridge = WinRtActionCenterBridge::probe_startup();
            let action_center_capability = action_center_bridge.capability_status();

            sync_autostart_state(app.handle(), load_outcome.settings.general.launch_on_startup);

            app.manage(AppState::new(AppStateInit {
                initial_settings: load_outcome.settings,
                settings_path,
                settings_recovered: load_outcome.recovered_from_corrupt,
                default_pet_dir,
                logs_dir,
                db,
                raw_input,
                action_center_capability,
                log_guard,
            }));

            setup_system_tray(app.handle())?;

            // Complete initial Pet Pack catalog sync before showing the Overlay or starting
            // the simulation loop so `discovered_pets` and `active_pet_meta` are ready.
            if let Err(err) = tauri::async_runtime::block_on(sync_catalog_once(app.handle())) {
                tracing::error!(%err, "Initial Pet Pack catalog sync failed");
            }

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

            spawn_pet_watcher(app.handle().clone());
            spawn_sim_loop(app.handle().clone());
            spawn_input_flusher(app.handle().clone());
            spawn_notification_loop(app.handle().clone(), action_center_bridge);

            if load_outcome.recovered_from_corrupt {
                let app_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    let state = app_handle.state::<AppState>();
                    let now_ms = SystemClock.now_ms();
                    state.enqueue_notification(
                        NotificationCard::system(
                            format!("settings-recovered-{}", now_ms / 1_000),
                            "Settings Reset to Defaults",
                            "Corrupt settings.json was backed up and replaced with defaults.",
                        ),
                        now_ms,
                    );
                });
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Tap Pet application");

    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { .. } | RunEvent::Exit = event {
            perform_ordered_shutdown(app_handle);
        }
    });
}
