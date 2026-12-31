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
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::menu::{MenuBuilder, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_autostart::MacosLauncher;

use crate::assets::watcher::spawn_pet_watcher;
use crate::db::actor::DbActorHandle;
use crate::ipc::commands::{
    apply_and_broadcast_settings_patch, bootstrap_state, claim_loot, delete_reminder,
    dismiss_notification, ensure_rpg_engine_ready, equip_item, get_activity_stats, get_inventory,
    list_reminders, open_logs_folder, select_active_pet, set_mode, sync_autostart_state,
    update_hit_rects, update_settings, upsert_reminder,
};
use crate::ipc::events::{
    emit_companion_action, emit_input_pulse, emit_notification_card, emit_notification_expire,
    emit_overlay_visibility, emit_rpg_snapshot, emit_rpg_tick,
};
use crate::ipc::protocol::handle_pet_asset_request;
use crate::ipc::types::NotificationCard;
use crate::logging::init_logging;
use crate::notifications::action_center::{
    ActionCenterStatus, NotificationBridge, WinRtActionCenterBridge,
};
use crate::notifications::reminders::{compute_next_after_fire, BuiltInReminderScheduler};
use crate::notifications::{effective_idle_ms, should_log_notification, NotificationSource};
use crate::platform::fullscreen::Win32FullscreenProbe;
use crate::platform::geometry::{compute_overlay_placement, select_target_monitor};
use crate::platform::hit_test::spawn_hit_test_poller;
use crate::platform::raw_input::{
    align_bucket_start, InputBucketPlanner, RawInputHandle, Win32IdleProbe,
    DEFAULT_BUCKET_INTERVAL_SECS,
};
use crate::platform::taskbar::{
    apply_overlay_ex_styles, position_overlay_window, Win32DisplayProbe,
};
use crate::settings::{
    load_or_recover, InputTrackingSettingsPatch, RpgSettingsPatch, SettingsPatch,
};
use crate::sim::companion::CompanionAction;
use crate::sim::rpg::compute_engagement_distance;
use crate::sim::SimDeltaClamper;
use crate::state::{AppState, AppStateInit, TrayMenuItems};
use crate::traits::{DisplayProbe, FullscreenProbe};

const DISPLAY_POLL_INTERVAL: Duration = Duration::from_millis(500);
const SIM_TICK_INTERVAL: Duration = Duration::from_millis(500);
const INPUT_PULSE_INTERVAL: Duration = Duration::from_millis(500);
const INPUT_FLUSH_INTERVAL: Duration = Duration::from_secs(10);
const NOTIFICATION_TICK_INTERVAL: Duration = Duration::from_millis(250);
const REMINDER_POLL_INTERVAL: Duration = Duration::from_secs(1);

const TRAY_ID_TOGGLE_MODE: &str = "tray_toggle_mode";
const TRAY_ID_TOGGLE_INPUT: &str = "tray_toggle_input";
const TRAY_ID_TOGGLE_OVERLAY: &str = "tray_toggle_overlay";
const TRAY_ID_OPEN_SETTINGS: &str = "tray_open_settings";
const TRAY_ID_QUIT: &str = "tray_quit";

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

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

fn sync_overlay_placement_and_visibility(
    app: &AppHandle,
    window: &WebviewWindow,
    overlay_hwnd: isize,
    display_probe: &dyn DisplayProbe,
    fullscreen_probe: &dyn FullscreenProbe,
    initial_setup: bool,
) {
    let state = app.state::<AppState>();
    let settings = state.current_settings();
    let user_hidden = state
        .overlay
        .read()
        .map(|o| o.user_hidden)
        .unwrap_or(false);

    let monitors = display_probe.monitors();
    let Some(monitor) = select_target_monitor(&monitors, settings.taskbar.monitor_id.as_deref())
    else {
        return;
    };

    let taskbar = display_probe.taskbar_state(monitor);
    let mut placement = compute_overlay_placement(monitor, &taskbar, &settings.taskbar);

    if user_hidden {
        placement.visible = false;
        placement.hide_reason = Some("tray_hidden".to_string());
    } else if placement.visible
        && settings.general.hide_during_fullscreen
        && fullscreen_probe.is_fullscreen_on_monitor(monitor)
    {
        placement.visible = false;
        placement.hide_reason = Some("fullscreen".to_string());
    }

    let (geometry_changed, visibility_changed, next_visible, next_reason) = {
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

        // On visibility resume (false -> true) in Idle RPG Mode, emit a fresh authoritative snapshot
        // so the frontend snaps cleanly without replaying hidden ticks.
        if next_visible && !initial_setup && settings.rpg.rpg_active {
            if let Ok(mut guard) = state.sim.rpg.lock() {
                if let Some(engine) = guard.as_mut() {
                    emit_rpg_snapshot(app, engine.build_snapshot());
                }
            }
        }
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

fn spawn_input_flusher(app: AppHandle) {
    let state = app.state::<AppState>();
    let shutdown = state.shutdown.clone();
    let mut settings_rx = state.settings_tx.subscribe();
    let initial_rpg_active = state.current_settings().rpg.rpg_active;

    tauri::async_runtime::spawn(async move {
        let mut planner = InputBucketPlanner::new(initial_rpg_active, DEFAULT_BUCKET_INTERVAL_SECS);
        let mut pulse_ticker = tokio::time::interval(INPUT_PULSE_INTERVAL);
        pulse_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut flush_ticker = tokio::time::interval(INPUT_FLUSH_INTERVAL);
        flush_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = pulse_ticker.tick() => {
                    let state = app.state::<AppState>();
                    let (keys, clicks) = state.raw_input.counters().drain_pulse();
                    if keys > 0 || clicks > 0 {
                        emit_input_pulse(&app, keys, clicks);
                    }
                }
                _ = flush_ticker.tick() => {
                    let state = app.state::<AppState>();
                    let (keys, clicks) = state.raw_input.counters().drain_pending();
                    if let Some(flush) = planner.plan_periodic_flush(now_unix_secs(), keys, clicks) {
                        if let Err(err) = state
                            .db
                            .flush_input_bucket(
                                flush.bucket_start,
                                flush.rpg_active,
                                flush.keys,
                                flush.clicks,
                            )
                            .await
                        {
                            tracing::warn!(%err, "Failed to flush periodic input bucket");
                        }
                    }
                }
                changed = settings_rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    let state = app.state::<AppState>();
                    let next_settings = settings_rx.borrow_and_update().clone();
                    state
                        .raw_input
                        .counters()
                        .sync_from_settings(&next_settings.input_tracking);

                    if next_settings.rpg.rpg_active != planner.current_rpg_active() {
                        let (keys, clicks) = state.raw_input.counters().drain_pending();
                        if let Some(flush) = planner.plan_mode_change(
                            now_unix_secs(),
                            next_settings.rpg.rpg_active,
                            keys,
                            clicks,
                        ) {
                            if let Err(err) = state
                                .db
                                .flush_input_bucket(
                                    flush.bucket_start,
                                    flush.rpg_active,
                                    flush.keys,
                                    flush.clicks,
                                )
                                .await
                            {
                                tracing::warn!(%err, "Failed to flush mode-split input bucket");
                            }
                        }
                    }
                }
            }
        }
    });
}

fn spawn_notification_loop(app: AppHandle, action_center: WinRtActionCenterBridge) {
    let state = app.state::<AppState>();
    let shutdown = state.shutdown.clone();
    let mut settings_rx = state.settings_tx.subscribe();
    let initial_settings = state.current_settings();

    tauri::async_runtime::spawn(async move {
        let idle_probe = Win32IdleProbe;
        let mut built_in =
            BuiltInReminderScheduler::new(&initial_settings.notifications, now_unix_ms());
        let mut card_seq: u64 = 1;

        let mut tick_interval = tokio::time::interval(NOTIFICATION_TICK_INTERVAL);
        tick_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut reminder_interval = tokio::time::interval(REMINDER_POLL_INTERVAL);
        reminder_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            let poll_reminders_and_ac = {
                let state = app.state::<AppState>();
                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    _ = tick_interval.tick() => false,
                    _ = reminder_interval.tick() => true,
                    _ = state.notifications.wake.notified() => false,
                    changed = settings_rx.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        let next = settings_rx.borrow_and_update().clone();
                        built_in.sync_settings(&next.notifications, now_unix_ms());
                        false
                    }
                }
            };

            let state = app.state::<AppState>();
            let settings = state.current_settings();
            let now_ms = now_unix_ms();
            let now_secs = now_ms / 1_000;

            // 1. Built-in Reminders (in-memory hydration & break with sleep/wake clamping)
            let fired_built_in = built_in.tick(now_ms);
            if !fired_built_in.is_empty() {
                if let Ok(mut queue) = state.notifications.queue.lock() {
                    for kind in fired_built_in {
                        card_seq += 1;
                        queue.enqueue(
                            NotificationCard {
                                card_id: format!("builtin-{now_secs}-{card_seq}"),
                                source: NotificationSource::Reminder,
                                title: kind.title().to_string(),
                                body: Some(kind.body().to_string()),
                                app_name: None,
                            },
                            now_ms,
                        );
                    }
                }
            }

            // 2. SQLite Custom Reminders & Action Center Mirrored Notifications (1 Hz)
            if poll_reminders_and_ac {
                match state.db.get_due_reminders(now_secs).await {
                    Ok(due) => {
                        for record in due {
                            let next_fire = match compute_next_after_fire(&record, now_secs) {
                                Ok(n) => n,
                                Err(err) => {
                                    tracing::warn!(
                                        reminder_id = record.id,
                                        %err,
                                        "Failed to compute next fire time for Custom Reminder; disabling"
                                    );
                                    None
                                }
                            };
                            if let Err(err) = state
                                .db
                                .mark_reminder_fired(record.id, now_secs, next_fire)
                                .await
                            {
                                tracing::warn!(
                                    reminder_id = record.id,
                                    %err,
                                    "Failed to mark Custom Reminder fired"
                                );
                            }
                            if let Ok(mut queue) = state.notifications.queue.lock() {
                                card_seq += 1;
                                queue.enqueue(
                                    NotificationCard {
                                        card_id: format!("reminder-{}-{card_seq}", record.id),
                                        source: NotificationSource::Reminder,
                                        title: record.title,
                                        body: record.body,
                                        app_name: None,
                                    },
                                    now_ms,
                                );
                            }
                        }
                    }
                    Err(err) => {
                        tracing::warn!(%err, "Failed to poll due Custom Reminders");
                    }
                }

                if settings.notifications.action_center_mirroring
                    && action_center.capability_status() == ActionCenterStatus::Available
                {
                    let toasts = action_center.poll_new_notifications();
                    if !toasts.is_empty() {
                        if let Ok(mut queue) = state.notifications.queue.lock() {
                            for toast in toasts {
                                card_seq += 1;
                                queue.enqueue_mirrored(
                                    NotificationCard {
                                        card_id: format!("ac-{}-{card_seq}", toast.os_id),
                                        source: NotificationSource::ActionCenter,
                                        title: toast.title,
                                        body: toast.body,
                                        app_name: toast.app_name,
                                    },
                                    toast.app_aumid.as_deref(),
                                    &settings.notifications.ignored_apps,
                                    now_ms,
                                );
                            }
                        }
                    }
                }
            }

            // 3. Advance priority FIFO queue with uniform 3s typing-pause / 60s deferral cap
            let idle_ms = effective_idle_ms(
                now_ms,
                settings.input_tracking.enabled,
                state.raw_input.counters().last_input_ms(),
                &idle_probe,
            );
            let tick_events = state
                .notifications
                .queue
                .lock()
                .map(|mut queue| {
                    queue.tick(
                        now_ms,
                        idle_ms,
                        settings.notifications.respect_typing_pause,
                        settings.notifications.card_duration_secs,
                    )
                })
                .unwrap_or_default();

            if let Some(expired_id) = tick_events.expired {
                emit_notification_expire(&app, expired_id);
            }

            if let Some(shown_card) = tick_events.shown {
                emit_notification_card(&app, shown_card.clone());

                if should_log_notification(
                    shown_card.source,
                    settings.notifications.log_mirrored_notifications,
                ) {
                    if let Err(err) = state
                        .db
                        .log_notification_and_prune(
                            shown_card.source.as_db_str().to_string(),
                            shown_card.app_name,
                            shown_card.title,
                            shown_card.body,
                            now_secs,
                            settings.notifications.retention_days,
                            settings.notifications.retention_max_rows,
                        )
                        .await
                    {
                        tracing::warn!(%err, "Failed to log notification history");
                    }
                }
            }
        }
    });
}

fn spawn_sim_loop(app: AppHandle) {
    let state = app.state::<AppState>();
    let shutdown = state.shutdown.clone();
    let mut settings_rx = state.settings_tx.subscribe();

    tauri::async_runtime::spawn(async move {
        let mut clamper = SimDeltaClamper::new();
        let mut ticker = tokio::time::interval(SIM_TICK_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = ticker.tick() => {},
                changed = settings_rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    let next = settings_rx.borrow_and_update().clone();
                    if next.rpg.rpg_active {
                        let state = app.state::<AppState>();
                        if ensure_rpg_engine_ready(&state).await.is_ok() {
                            if let Ok(mut guard) = state.sim.rpg.lock() {
                                if let Some(engine) = guard.as_mut() {
                                    emit_rpg_snapshot(&app, engine.build_snapshot());
                                }
                            }
                        }
                    }
                    continue;
                }
            }

            let now_ms = now_unix_ms();
            if clamper.ticks_for_now(now_ms) == 0 {
                continue;
            }

            let state = app.state::<AppState>();
            let settings = state.current_settings();
            let overlay_visible = state
                .overlay
                .read()
                .map(|o| o.visible)
                .unwrap_or(true);

            if !settings.rpg.rpg_active {
                if overlay_visible {
                    let action = {
                        let Ok(mut comp) = state.sim.companion.lock() else {
                            continue;
                        };
                        let Ok(mut rng) = state.sim.rng.lock() else {
                            continue;
                        };
                        comp.tick(&mut *rng)
                    };
                    if let Some(act) = action {
                        emit_companion_action(&app, act);
                    }
                }
                continue;
            }

            if let Err(err) = ensure_rpg_engine_ready(&state).await {
                tracing::warn!(%err, "Failed to initialize RPG engine");
                continue;
            }

            // Compute dynamic engagement distance from rendered sprite width vs Overlay logical width
            let (overlay_logical_width, sprite_width) = {
                let overlay_w = state
                    .overlay
                    .read()
                    .ok()
                    .and_then(|o| {
                        o.placement.as_ref().map(|p| {
                            let dpi = if p.dpi_scale > 0.0 { p.dpi_scale } else { 1.0 };
                            f64::from(p.rect.width()) / dpi
                        })
                    })
                    .unwrap_or(480.0);
                let cell_w = state
                    .active_pet_meta
                    .read()
                    .map(|m| f64::from(m.cell_width))
                    .unwrap_or(192.0);
                (overlay_w, cell_w * f64::from(settings.taskbar.sprite_scale))
            };
            let d_engage = compute_engagement_distance(sprite_width, overlay_logical_width);
            let discovered_pets = state
                .sim
                .discovered_pets_cache
                .read()
                .map(|g| g.clone())
                .unwrap_or_default();
            let now_secs = now_ms / 1_000;

            let (tick_output, snapshot_for_persist) = {
                let Ok(mut rpg_guard) = state.sim.rpg.lock() else {
                    continue;
                };
                let Some(engine) = rpg_guard.as_mut() else {
                    continue;
                };
                let Ok(mut rng) = state.sim.rng.lock() else {
                    continue;
                };
                let output = engine.tick(
                    d_engage,
                    settings.rpg.auto_advance_waves,
                    &discovered_pets,
                    &settings.rpg.excluded_enemy_slugs,
                    now_secs,
                    &mut *rng,
                );
                let persist_pair = if output.persist_needed {
                    Some((engine.pet_state().clone(), engine.profile().clone()))
                } else {
                    None
                };
                (output, persist_pair)
            };

            // Persist any auto-claimed loot items to SQLite inventory_items
            for claimed in tick_output.claimed_loot_items {
                if let Err(err) = state
                    .db
                    .add_inventory_item(
                        claimed.item_id,
                        claimed.item_type,
                        claimed.item_name,
                        claimed.bonuses,
                        now_secs,
                    )
                    .await
                {
                    tracing::warn!(%err, "Failed to persist auto-claimed loot item");
                }
            }

            // Persist discrete RPG milestones (KO, level-up, Wave clear/defeat, loot claim)
            if let Some((pet_state, profile)) = snapshot_for_persist {
                if let Err(err) = state.db.save_pet_state(pet_state).await {
                    tracing::warn!(%err, "Failed to persist PetState milestone");
                }
                if let Err(err) = state.db.save_rpg_profile(profile).await {
                    tracing::warn!(%err, "Failed to persist RpgProfile milestone");
                }
            }

            // Emit IPC updates only while Overlay is visible (simulation still ran authoritatively above)
            if overlay_visible {
                if let Some(wave_snap) = tick_output.wave_snapshot {
                    emit_rpg_snapshot(&app, wave_snap);
                } else {
                    emit_rpg_tick(&app, tick_output.tick_diff);
                }
            }
        }
    });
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
                    align_bucket_start(now_unix_secs(), DEFAULT_BUCKET_INTERVAL_SECS);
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
            let rpg_to_save = state
                .sim
                .rpg
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|e| (e.pet_state().clone(), e.profile().clone())));
            if let Some((mut pet_state, mut profile)) = rpg_to_save {
                let now_secs = now_unix_secs();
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
                let state = app.state::<AppState>();
                let next = !state.current_settings().rpg.rpg_active;
                let patch = SettingsPatch {
                    rpg: Some(RpgSettingsPatch {
                        rpg_active: Some(next),
                        ..Default::default()
                    }),
                    ..Default::default()
                };
                if let Err(err) = apply_and_broadcast_settings_patch(app, &state, patch) {
                    tracing::error!(%err, "Failed to toggle Companion / Idle RPG Mode");
                } else if !next {
                    emit_companion_action(app, CompanionAction::Idle);
                }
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
            upsert_reminder,
            delete_reminder,
            list_reminders,
            get_activity_stats,
            open_logs_folder,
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

            let mut load_outcome = load_or_recover(&settings_path, now_unix_secs())?;
            if load_outcome.settings.rpg.start_in_rpg_mode {
                load_outcome.settings.rpg.rpg_active = true;
            }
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
                    let now_ms = now_unix_ms();
                    state.enqueue_notification(
                        NotificationCard {
                            card_id: format!("settings-recovered-{}", now_ms / 1_000),
                            source: NotificationSource::System,
                            title: "Settings Reset to Defaults".to_string(),
                            body: Some(
                                "Corrupt settings.json was backed up and replaced with defaults."
                                    .to_string(),
                            ),
                            app_name: None,
                        },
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
