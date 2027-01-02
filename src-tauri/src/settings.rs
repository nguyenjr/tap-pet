use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(1);

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarAnchor {
    #[default]
    SystemTray,
    Center,
    Left,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[serde(rename_all = "snake_case")]
pub enum OverlayWidth {
    Full,
    Half,
    #[default]
    Quarter,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[serde(rename_all = "snake_case")]
pub enum UiTheme {
    #[default]
    Default,
    Materia,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(default)]
pub struct TaskbarSettings {
    /// Stable Win32 display device name or EDID-derived ID (`None` = primary display).
    pub monitor_id: Option<String>,
    /// Overlay strip width relative to the target monitor's taskbar.
    pub width: OverlayWidth,
    /// Horizontal anchor region for Half/Quarter widths and Companion Mode idling.
    pub anchor: TaskbarAnchor,
    /// Logical pixel offset above the taskbar top edge.
    pub vertical_offset_px: i32,
    /// Scale multiplier for 192x208 Codex/Petdex sprites (e.g., 0.25 = 48x52 px).
    pub sprite_scale: f32,
    /// Stay hidden when the Windows taskbar auto-hides.
    pub respect_auto_hide: bool,
}

impl Default for TaskbarSettings {
    fn default() -> Self {
        Self {
            monitor_id: None,
            width: OverlayWidth::Quarter,
            anchor: TaskbarAnchor::SystemTray,
            vertical_offset_px: 0,
            sprite_scale: 0.35,
            respect_auto_hide: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(default)]
pub struct GeneralSettings {
    pub launch_on_startup: bool,
    pub hide_during_fullscreen: bool,
    pub sound_enabled: bool,
    pub volume: f32,
    pub ui_theme: UiTheme,
    pub ui_theme_variant: Option<String>,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            launch_on_startup: false,
            hide_during_fullscreen: true,
            sound_enabled: true,
            volume: 0.5,
            ui_theme: UiTheme::Default,
            ui_theme_variant: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(default)]
pub struct PetSettings {
    pub active_pet_slug: String,
    pub watch_directories: Vec<String>,
}

impl Default for PetSettings {
    fn default() -> Self {
        Self {
            active_pet_slug: "default".to_string(),
            watch_directories: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(default)]
pub struct NotificationSettings {
    pub hydration_enabled: bool,
    pub hydration_interval_mins: u32,
    pub break_enabled: bool,
    pub break_interval_mins: u32,
    pub respect_typing_pause: bool,
    pub action_center_mirroring: bool,
    pub log_mirrored_notifications: bool,
    pub ignored_apps: Vec<String>,
    pub card_duration_secs: u32,
    pub retention_days: u32,
    pub retention_max_rows: u32,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            hydration_enabled: false,
            hydration_interval_mins: 45,
            break_enabled: false,
            break_interval_mins: 60,
            respect_typing_pause: true,
            action_center_mirroring: false,
            log_mirrored_notifications: false,
            ignored_apps: Vec::new(),
            card_duration_secs: 8,
            retention_days: 7,
            retention_max_rows: 500,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(default)]
pub struct InputTrackingSettings {
    pub enabled: bool,
    pub count_keystrokes: bool,
    pub count_mouse_clicks: bool,
    pub ignore_key_repeat: bool,
    pub max_inputs_per_sec: u32,
}

impl Default for InputTrackingSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            count_keystrokes: true,
            count_mouse_clicks: true,
            ignore_key_repeat: true,
            max_inputs_per_sec: 15,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(default)]
pub struct RpgSettings {
    pub rpg_active: bool,
    pub start_in_rpg_mode: bool,
    pub auto_advance_waves: bool,
    pub show_damage_numbers: bool,
    pub show_health_bars: bool,
    pub excluded_enemy_slugs: Vec<String>,
}

impl Default for RpgSettings {
    fn default() -> Self {
        Self {
            rpg_active: false,
            start_in_rpg_mode: false,
            auto_advance_waves: true,
            show_damage_numbers: true,
            show_health_bars: true,
            excluded_enemy_slugs: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(default)]
pub struct AppSettings {
    pub version: u32,
    pub general: GeneralSettings,
    pub taskbar: TaskbarSettings,
    pub pet: PetSettings,
    pub notifications: NotificationSettings,
    pub input_tracking: InputTrackingSettings,
    pub rpg: RpgSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: 1,
            general: GeneralSettings::default(),
            taskbar: TaskbarSettings::default(),
            pet: PetSettings::default(),
            notifications: NotificationSettings::default(),
            input_tracking: InputTrackingSettings::default(),
            rpg: RpgSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, TS)]
#[serde(default)]
pub struct GeneralSettingsPatch {
    pub launch_on_startup: Option<bool>,
    pub hide_during_fullscreen: Option<bool>,
    pub sound_enabled: Option<bool>,
    pub volume: Option<f32>,
    pub ui_theme: Option<UiTheme>,
    /// `Some(Some(variant))` sets a Theme Variant; `Some(None)` clears it; `None` leaves unchanged.
    pub ui_theme_variant: Option<Option<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, TS)]
#[serde(default)]
pub struct TaskbarSettingsPatch {
    /// `Some(Some(id))` sets a specific monitor; `Some(None)` resets to primary; `None` leaves unchanged.
    pub monitor_id: Option<Option<String>>,
    pub width: Option<OverlayWidth>,
    pub anchor: Option<TaskbarAnchor>,
    pub vertical_offset_px: Option<i32>,
    pub sprite_scale: Option<f32>,
    pub respect_auto_hide: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq, TS)]
#[serde(default)]
pub struct PetSettingsPatch {
    pub active_pet_slug: Option<String>,
    pub watch_directories: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq, TS)]
#[serde(default)]
pub struct NotificationSettingsPatch {
    pub hydration_enabled: Option<bool>,
    pub hydration_interval_mins: Option<u32>,
    pub break_enabled: Option<bool>,
    pub break_interval_mins: Option<u32>,
    pub respect_typing_pause: Option<bool>,
    pub action_center_mirroring: Option<bool>,
    pub log_mirrored_notifications: Option<bool>,
    pub ignored_apps: Option<Vec<String>>,
    pub card_duration_secs: Option<u32>,
    pub retention_days: Option<u32>,
    pub retention_max_rows: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq, TS)]
#[serde(default)]
pub struct InputTrackingSettingsPatch {
    pub enabled: Option<bool>,
    pub count_keystrokes: Option<bool>,
    pub count_mouse_clicks: Option<bool>,
    pub ignore_key_repeat: Option<bool>,
    pub max_inputs_per_sec: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq, TS)]
#[serde(default)]
pub struct RpgSettingsPatch {
    pub rpg_active: Option<bool>,
    pub start_in_rpg_mode: Option<bool>,
    pub auto_advance_waves: Option<bool>,
    pub show_damage_numbers: Option<bool>,
    pub show_health_bars: Option<bool>,
    pub excluded_enemy_slugs: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, TS)]
#[serde(default)]
pub struct SettingsPatch {
    pub general: Option<GeneralSettingsPatch>,
    pub taskbar: Option<TaskbarSettingsPatch>,
    pub pet: Option<PetSettingsPatch>,
    pub notifications: Option<NotificationSettingsPatch>,
    pub input_tracking: Option<InputTrackingSettingsPatch>,
    pub rpg: Option<RpgSettingsPatch>,
}

impl AppSettings {
    pub fn apply_patch(&mut self, patch: SettingsPatch) {
        if let Some(g) = patch.general {
            if let Some(v) = g.launch_on_startup {
                self.general.launch_on_startup = v;
            }
            if let Some(v) = g.hide_during_fullscreen {
                self.general.hide_during_fullscreen = v;
            }
            if let Some(v) = g.sound_enabled {
                self.general.sound_enabled = v;
            }
            if let Some(v) = g.volume {
                self.general.volume = v;
            }
            if let Some(v) = g.ui_theme {
                self.general.ui_theme = v;
            }
            if let Some(v) = g.ui_theme_variant {
                self.general.ui_theme_variant = v.and_then(|s| {
                    let trimmed = s.trim().to_string();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed)
                    }
                });
            }
        }
        if let Some(t) = patch.taskbar {
            if let Some(v) = t.monitor_id {
                self.taskbar.monitor_id = v;
            }
            if let Some(v) = t.width {
                self.taskbar.width = v;
            }
            if let Some(v) = t.anchor {
                self.taskbar.anchor = v;
            }
            if let Some(v) = t.vertical_offset_px {
                self.taskbar.vertical_offset_px = v;
            }
            if let Some(v) = t.sprite_scale {
                self.taskbar.sprite_scale = v;
            }
            if let Some(v) = t.respect_auto_hide {
                self.taskbar.respect_auto_hide = v;
            }
        }
        if let Some(p) = patch.pet {
            if let Some(v) = p.active_pet_slug {
                self.pet.active_pet_slug = v;
            }
            if let Some(v) = p.watch_directories {
                self.pet.watch_directories = v;
            }
        }
        if let Some(n) = patch.notifications {
            if let Some(v) = n.hydration_enabled {
                self.notifications.hydration_enabled = v;
            }
            if let Some(v) = n.hydration_interval_mins {
                self.notifications.hydration_interval_mins = v;
            }
            if let Some(v) = n.break_enabled {
                self.notifications.break_enabled = v;
            }
            if let Some(v) = n.break_interval_mins {
                self.notifications.break_interval_mins = v;
            }
            if let Some(v) = n.respect_typing_pause {
                self.notifications.respect_typing_pause = v;
            }
            if let Some(v) = n.action_center_mirroring {
                self.notifications.action_center_mirroring = v;
            }
            if let Some(v) = n.log_mirrored_notifications {
                self.notifications.log_mirrored_notifications = v;
            }
            if let Some(v) = n.ignored_apps {
                self.notifications.ignored_apps = v;
            }
            if let Some(v) = n.card_duration_secs {
                self.notifications.card_duration_secs = v;
            }
            if let Some(v) = n.retention_days {
                self.notifications.retention_days = v;
            }
            if let Some(v) = n.retention_max_rows {
                self.notifications.retention_max_rows = v;
            }
        }
        if let Some(i) = patch.input_tracking {
            if let Some(v) = i.enabled {
                self.input_tracking.enabled = v;
            }
            if let Some(v) = i.count_keystrokes {
                self.input_tracking.count_keystrokes = v;
            }
            if let Some(v) = i.count_mouse_clicks {
                self.input_tracking.count_mouse_clicks = v;
            }
            if let Some(v) = i.ignore_key_repeat {
                self.input_tracking.ignore_key_repeat = v;
            }
            if let Some(v) = i.max_inputs_per_sec {
                self.input_tracking.max_inputs_per_sec = v;
            }
        }
        if let Some(r) = patch.rpg {
            if let Some(v) = r.rpg_active {
                self.rpg.rpg_active = v;
            }
            if let Some(v) = r.start_in_rpg_mode {
                self.rpg.start_in_rpg_mode = v;
            }
            if let Some(v) = r.auto_advance_waves {
                self.rpg.auto_advance_waves = v;
            }
            if let Some(v) = r.show_damage_numbers {
                self.rpg.show_damage_numbers = v;
            }
            if let Some(v) = r.show_health_bars {
                self.rpg.show_health_bars = v;
            }
            if let Some(v) = r.excluded_enemy_slugs {
                self.rpg.excluded_enemy_slugs = v;
            }
        }
        self.validate_and_clamp();
    }

    pub fn validate_and_clamp(&mut self) {
        self.general.volume = if self.general.volume.is_finite() {
            self.general.volume.clamp(0.0, 1.0)
        } else {
            0.5
        };
        self.taskbar.vertical_offset_px = self.taskbar.vertical_offset_px.clamp(-500, 500);
        self.taskbar.sprite_scale = if self.taskbar.sprite_scale.is_finite() {
            self.taskbar.sprite_scale.clamp(0.1, 2.0)
        } else {
            0.35
        };
        if self.pet.active_pet_slug.trim().is_empty() {
            self.pet.active_pet_slug = "default".to_string();
        }
        self.notifications.hydration_interval_mins =
            self.notifications.hydration_interval_mins.max(1);
        self.notifications.break_interval_mins = self.notifications.break_interval_mins.max(1);
        self.notifications.card_duration_secs =
            self.notifications.card_duration_secs.clamp(2, 60);
        self.notifications.retention_days = self.notifications.retention_days.max(1);
        self.notifications.retention_max_rows = self.notifications.retention_max_rows.max(10);
        self.input_tracking.max_inputs_per_sec =
            self.input_tracking.max_inputs_per_sec.clamp(1, 100);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsLoadOutcome {
    pub settings: AppSettings,
    pub recovered_from_corrupt: bool,
    pub backup_path: Option<PathBuf>,
}

/// Atomically writes `settings.json` using a sibling temp file + `sync_all` + rename.
pub fn save_atomic(path: &Path, settings: &AppSettings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create settings directory: {e}"))?;
    }

    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("failed to serialize settings: {e}"))?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("settings.json");
    let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!("{file_name}.tmp.{}.{seq}", std::process::id());
    let tmp_path = path.with_file_name(tmp_name);

    {
        let mut file = fs::File::create(&tmp_path)
            .map_err(|e| format!("failed to create temp settings file: {e}"))?;
        file.write_all(json.as_bytes())
            .map_err(|e| format!("failed to write temp settings file: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("failed to sync temp settings file: {e}"))?;
    }

    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("failed to atomically replace settings file: {e}")
    })?;

    Ok(())
}

/// Loads `settings.json` or recovers cleanly if missing or corrupted.
///
/// If JSON parsing fails, renames the corrupt file to `settings.json.bak.<timestamp_secs>`,
/// persists fresh default settings atomically, and returns `recovered_from_corrupt = true`.
pub fn load_or_recover(path: &Path, now_secs: i64) -> Result<SettingsLoadOutcome, String> {
    if !path.exists() {
        let defaults = AppSettings::default();
        save_atomic(path, &defaults)?;
        return Ok(SettingsLoadOutcome {
            settings: defaults,
            recovered_from_corrupt: false,
            backup_path: None,
        });
    }

    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed to read settings file: {e}"))?;

    match serde_json::from_str::<AppSettings>(&raw) {
        Ok(mut settings) => {
            settings.validate_and_clamp();
            Ok(SettingsLoadOutcome {
                settings,
                recovered_from_corrupt: false,
                backup_path: None,
            })
        }
        Err(parse_err) => {
            tracing::warn!(%parse_err, "Corrupt settings.json detected; backing up and loading defaults");
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("settings.json");
            let backup_path = path.with_file_name(format!("{file_name}.bak.{now_secs}"));
            fs::rename(path, &backup_path)
                .map_err(|e| format!("failed to back up corrupt settings file: {e}"))?;

            let defaults = AppSettings::default();
            save_atomic(path, &defaults)?;

            Ok(SettingsLoadOutcome {
                settings: defaults,
                recovered_from_corrupt: true,
                backup_path: Some(backup_path),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn atomic_save_and_load_round_trip_overwrites_existing() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("settings.json");

        let mut first = AppSettings::default();
        first.general.launch_on_startup = true;
        first.taskbar.width = OverlayWidth::Half;
        first.taskbar.anchor = TaskbarAnchor::Center;
        first.pet.active_pet_slug = "codex-cat".to_string();
        first.input_tracking.enabled = false;
        first.rpg.rpg_active = true;

        save_atomic(&path, &first).unwrap();
        let loaded = load_or_recover(&path, 1_700_000_000).unwrap();
        assert!(!loaded.recovered_from_corrupt);
        assert_eq!(loaded.backup_path, None);
        assert_eq!(loaded.settings, first);

        // Overwrite existing file atomically
        let mut second = first.clone();
        second.general.volume = 0.25;
        second.notifications.hydration_enabled = true;
        second.notifications.hydration_interval_mins = 30;
        save_atomic(&path, &second).unwrap();

        let reloaded = load_or_recover(&path, 1_700_000_010).unwrap();
        assert!(!reloaded.recovered_from_corrupt);
        assert_eq!(reloaded.settings, second);
    }

    #[test]
    fn partial_json_backfills_missing_fields_via_serde_default() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("settings.json");
        let legacy_json = r#"{
            "general": { "sound_enabled": false },
            "taskbar": { "width": "full" }
        }"#;
        fs::write(&path, legacy_json).unwrap();

        let outcome = load_or_recover(&path, 1_700_000_000).unwrap();
        assert!(!outcome.recovered_from_corrupt);
        assert!(!outcome.settings.general.sound_enabled);
        assert!(outcome.settings.general.hide_during_fullscreen);
        assert_eq!(outcome.settings.general.ui_theme, UiTheme::Default);
        assert_eq!(outcome.settings.general.ui_theme_variant, None);
        assert_eq!(outcome.settings.taskbar.width, OverlayWidth::Full);
        assert_eq!(outcome.settings.taskbar.anchor, TaskbarAnchor::SystemTray);
        assert_eq!(outcome.settings.pet.active_pet_slug, "default");
        assert_eq!(outcome.settings.input_tracking.max_inputs_per_sec, 15);
        assert!(outcome.settings.input_tracking.enabled);
        assert!(!outcome.settings.rpg.rpg_active);
    }

    #[test]
    fn corrupt_json_is_backed_up_and_recovers_with_defaults() {
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("settings.json");
        let corrupt = "{ invalid json !!!";
        fs::write(&path, corrupt).unwrap();

        let outcome = load_or_recover(&path, 1_712_345_678).unwrap();
        assert!(outcome.recovered_from_corrupt);
        assert_eq!(outcome.settings, AppSettings::default());

        let expected_bak = tmp.path().join("settings.json.bak.1712345678");
        assert_eq!(outcome.backup_path, Some(expected_bak.clone()));
        assert!(expected_bak.exists());
        assert_eq!(fs::read_to_string(&expected_bak).unwrap(), corrupt);

        // Recovered settings.json is now valid JSON
        let next = load_or_recover(&path, 1_712_345_999).unwrap();
        assert!(!next.recovered_from_corrupt);
        assert_eq!(next.settings, AppSettings::default());
    }

    #[test]
    fn apply_patch_updates_targeted_fields_and_clamps_ranges() {
        let mut settings = AppSettings::default();
        settings.apply_patch(SettingsPatch {
            general: Some(GeneralSettingsPatch {
                volume: Some(2.5),
                launch_on_startup: Some(true),
                ui_theme: Some(UiTheme::Materia),
                ui_theme_variant: Some(Some("mako".to_string())),
                ..Default::default()
            }),
            taskbar: Some(TaskbarSettingsPatch {
                sprite_scale: Some(0.01),
                monitor_id: Some(Some("\\\\.\\DISPLAY2".to_string())),
                ..Default::default()
            }),
            input_tracking: Some(InputTrackingSettingsPatch {
                max_inputs_per_sec: Some(0),
                ..Default::default()
            }),
            ..Default::default()
        });

        assert_eq!(settings.general.volume, 1.0);
        assert!(settings.general.launch_on_startup);
        assert_eq!(settings.general.ui_theme, UiTheme::Materia);
        assert_eq!(settings.general.ui_theme_variant.as_deref(), Some("mako"));

        // Switching back to Default preserves ui_theme_variant unless explicitly cleared
        settings.apply_patch(SettingsPatch {
            general: Some(GeneralSettingsPatch {
                ui_theme: Some(UiTheme::Default),
                ..Default::default()
            }),
            ..Default::default()
        });
        assert_eq!(settings.general.ui_theme, UiTheme::Default);
        assert_eq!(settings.general.ui_theme_variant.as_deref(), Some("mako"));
        assert_eq!(settings.taskbar.sprite_scale, 0.1);
        assert_eq!(
            settings.taskbar.monitor_id.as_deref(),
            Some("\\\\.\\DISPLAY2")
        );
        assert_eq!(settings.input_tracking.max_inputs_per_sec, 1);
    }
}
