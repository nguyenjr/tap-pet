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
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            launch_on_startup: false,
            hide_during_fullscreen: true,
            sound_enabled: true,
            volume: 0.5,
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, TS)]
#[serde(default)]
pub struct AppSettings {
    pub general: GeneralSettings,
    pub taskbar: TaskbarSettings,
    pub pet: PetSettings,
}
