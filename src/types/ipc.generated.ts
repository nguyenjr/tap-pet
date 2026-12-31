// This file is generated from Rust IPC types via `ts-rs`.
// Do not edit manually; run `UPDATE_TS_BINDINGS=1 cargo test export_typescript_bindings` in `src-tauri/`.

export type TaskbarAnchor = "system_tray" | "center" | "left";

export type OverlayWidth = "full" | "half" | "quarter";

export type TaskbarSettings = { 
/**
 * Stable Win32 display device name or EDID-derived ID (`None` = primary display).
 */
monitor_id: string | null, 
/**
 * Overlay strip width relative to the target monitor's taskbar.
 */
width: OverlayWidth, 
/**
 * Horizontal anchor region for Half/Quarter widths and Companion Mode idling.
 */
anchor: TaskbarAnchor, 
/**
 * Logical pixel offset above the taskbar top edge.
 */
vertical_offset_px: number, 
/**
 * Scale multiplier for 192x208 Codex/Petdex sprites (e.g., 0.25 = 48x52 px).
 */
sprite_scale: number, 
/**
 * Stay hidden when the Windows taskbar auto-hides.
 */
respect_auto_hide: boolean, };

export type GeneralSettings = { launch_on_startup: boolean, hide_during_fullscreen: boolean, sound_enabled: boolean, volume: number, };

export type PetSettings = { active_pet_slug: string, watch_directories: Array<string>, };

export type NotificationSettings = { hydration_enabled: boolean, hydration_interval_mins: number, break_enabled: boolean, break_interval_mins: number, respect_typing_pause: boolean, action_center_mirroring: boolean, log_mirrored_notifications: boolean, ignored_apps: Array<string>, card_duration_secs: number, retention_days: number, retention_max_rows: number, };

export type InputTrackingSettings = { enabled: boolean, count_keystrokes: boolean, count_mouse_clicks: boolean, ignore_key_repeat: boolean, max_inputs_per_sec: number, };

export type RpgSettings = { rpg_active: boolean, auto_advance_waves: boolean, excluded_enemy_slugs: Array<string>, };

export type AppSettings = { version: number, general: GeneralSettings, taskbar: TaskbarSettings, pet: PetSettings, notifications: NotificationSettings, input_tracking: InputTrackingSettings, rpg: RpgSettings, };

export type GeneralSettingsPatch = { launch_on_startup: boolean | null, hide_during_fullscreen: boolean | null, sound_enabled: boolean | null, volume: number | null, };

export type TaskbarSettingsPatch = { 
/**
 * `Some(Some(id))` sets a specific monitor; `Some(None)` resets to primary; `None` leaves unchanged.
 */
monitor_id: string | null | null, width: OverlayWidth | null, anchor: TaskbarAnchor | null, vertical_offset_px: number | null, sprite_scale: number | null, respect_auto_hide: boolean | null, };

export type PetSettingsPatch = { active_pet_slug: string | null, watch_directories: Array<string> | null, };

export type NotificationSettingsPatch = { hydration_enabled: boolean | null, hydration_interval_mins: number | null, break_enabled: boolean | null, break_interval_mins: number | null, respect_typing_pause: boolean | null, action_center_mirroring: boolean | null, log_mirrored_notifications: boolean | null, ignored_apps: Array<string> | null, card_duration_secs: number | null, retention_days: number | null, retention_max_rows: number | null, };

export type InputTrackingSettingsPatch = { enabled: boolean | null, count_keystrokes: boolean | null, count_mouse_clicks: boolean | null, ignore_key_repeat: boolean | null, max_inputs_per_sec: number | null, };

export type RpgSettingsPatch = { rpg_active: boolean | null, auto_advance_waves: boolean | null, excluded_enemy_slugs: Array<string> | null, };

export type SettingsPatch = { general: GeneralSettingsPatch | null, taskbar: TaskbarSettingsPatch | null, pet: PetSettingsPatch | null, notifications: NotificationSettingsPatch | null, input_tracking: InputTrackingSettingsPatch | null, rpg: RpgSettingsPatch | null, };

export type HitRect = { id: string, x: number, y: number, width: number, height: number, };

export type OverlayVisibilityEvent = { visible: boolean, reason: string, };

export type NotificationSource = "reminder" | "rpg_milestone" | "action_center" | "system";

export type NotificationCard = { card_id: string, source: NotificationSource, title: string, body: string | null, app_name: string | null, };

export type NotificationExpireEvent = { card_id: string, };

export type ActionCenterStatus = "available" | "no_package_identity" | "permission_denied" | "disabled";

export type ScheduleType = "once" | "interval" | "daily_cron";

export type ReminderInput = { id: number | null, title: string, body: string | null, schedule_type: ScheduleType, schedule_expr: string | null, timezone: string | null, next_fire_at: number | null, interval_secs: number | null, is_enabled: boolean, };

export type ReminderRecord = { id: number, title: string, body: string | null, schedule_type: ScheduleType, schedule_expr: string | null, timezone: string | null, next_fire_at: number, interval_secs: number | null, is_enabled: boolean, last_fired_at: number | null, created_at: number, };

export type NotificationLogEntry = { id: number, source: string, app_name: string | null, title: string, body: string | null, shown_at: number, };

export type InputPulseEvent = { keys: number, clicks: number, };

export type PetAssetMeta = { slug: string, display_name: string, sprite_url: string, atlas_version: number, cell_width: number, cell_height: number, columns: number, rows: number, };

export type DiscoveredPet = { slug: string, display_name: string, source_path: string, atlas_version: number, sprite_file: string, kind: string | null, is_available: boolean, is_unlocked: boolean, use_as_enemy: boolean, last_seen_at: number, };

export type PetState = { pet_slug: string, level: number, xp: number, current_wave: number, hp_current: number, hp_max: number, base_attack: number, base_defense: number, crit_chance: number, total_wins: number, total_losses: number, updated_at: number, };

export type RpgProfile = { gold: number, focus_shards: number, highest_wave: number, total_kills: number, updated_at: number, };

export type DailyActivityPoint = { 
/**
 * UTC date formatted as `YYYY-MM-DD`.
 */
date: string, keys: number, clicks: number, };

export type HourlyActivityPoint = { hour: number, keys: number, clicks: number, };

export type ActivityStats = { total_keys: number, total_clicks: number, daily_heatmap: Array<DailyActivityPoint>, peak_hours: Array<HourlyActivityPoint>, companion_keys: number, companion_clicks: number, rpg_keys: number, rpg_clicks: number, };

export type BootstrapPayload = { settings: AppSettings, discovered_pets: Array<DiscoveredPet>, active_pet: PetAssetMeta, active_pet_state: PetState, rpg_profile: RpgProfile, active_notification: NotificationCard | null, action_center_status: ActionCenterStatus, action_center_available: boolean, settings_recovered: boolean, };
