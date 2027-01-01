use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::assets::parser::{
    rows_for_atlas_version, ImportPetPackResult, ImportPetPackStatus, ATLAS_VERSION_V2,
    DEFAULT_CELL_HEIGHT, DEFAULT_CELL_WIDTH, DEFAULT_COLUMNS,
};
use crate::db::queries::{
    ActivityStats, DailyActivityPoint, DiscoveredPet, EquippedItem, HourlyActivityPoint,
    InventoryItem, NotificationLogEntry, PetState, RpgProfile,
};
use crate::notifications::action_center::ActionCenterStatus;
use crate::notifications::reminders::{ReminderInput, ReminderRecord, ScheduleType};
use crate::notifications::NotificationSource;
use crate::settings::AppSettings;
use crate::sim::catalog::{EquipmentType, StatBonus};
use crate::sim::companion::CompanionAction;
use crate::sim::rpg::{
    CombatEvent, LootClaimResult, PendingLootDrop, RpgAnimState, RpgEnemyState, RpgEnemyTickDelta,
    RpgSnapshot, RpgTickDiff,
};

pub const OVERLAY_VISIBILITY_EVENT: &str = "overlay:visibility";
pub const OVERLAY_CURSOR_EVENT: &str = "overlay:cursor";
pub const PETS_CATALOG_UPDATED_EVENT: &str = "pets:catalog_updated";
pub const NOTIFICATION_SHOW_EVENT: &str = "notification:show";
pub const NOTIFICATION_EXPIRE_EVENT: &str = "notification:expire";
pub const INPUT_PULSE_EVENT: &str = "input:pulse";
pub const RPG_SNAPSHOT_EVENT: &str = "rpg:snapshot";
pub const RPG_TICK_EVENT: &str = "rpg:tick";
pub const COMPANION_ACTION_EVENT: &str = "companion:action";
pub const SETTINGS_UPDATED_EVENT: &str = "settings:updated";
pub const PET_ACTIVE_CHANGED_EVENT: &str = "pet:active_changed";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct InputPulseEvent {
    pub keys: u32,
    pub clicks: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct OverlayVisibilityEvent {
    pub visible: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, TS)]
pub struct OverlayCursorEvent {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct NotificationCard {
    pub card_id: String,
    pub source: NotificationSource,
    pub title: String,
    pub body: Option<String>,
    pub app_name: Option<String>,
}

impl NotificationCard {
    pub fn new(
        card_id: String,
        source: NotificationSource,
        title: String,
        body: Option<String>,
    ) -> Self {
        Self {
            card_id,
            source,
            title,
            body,
            app_name: None,
        }
    }

    pub fn system(card_id: String, title: impl Into<String>, body: impl Into<String>) -> Self {
        Self::new(
            card_id,
            NotificationSource::System,
            title.into(),
            Some(body.into()),
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct NotificationExpireEvent {
    pub card_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct PetAssetMeta {
    pub slug: String,
    pub display_name: String,
    pub sprite_url: String,
    pub atlas_version: u8,
    pub cell_width: u32,
    pub cell_height: u32,
    pub columns: u32,
    pub rows: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct MonitorOption {
    pub id: String,
    pub is_primary: bool,
    pub width: i32,
    pub height: i32,
    pub dpi_scale: f64,
}

impl PetAssetMeta {
    pub fn from_discovered(pet: &DiscoveredPet) -> Self {
        Self {
            slug: pet.slug.clone(),
            display_name: pet.display_name.clone(),
            sprite_url: format!("pet-asset://localhost/{}/{}", pet.slug, pet.sprite_file),
            atlas_version: pet.atlas_version,
            cell_width: DEFAULT_CELL_WIDTH,
            cell_height: DEFAULT_CELL_HEIGHT,
            columns: DEFAULT_COLUMNS,
            rows: rows_for_atlas_version(pet.atlas_version),
        }
    }
}

impl Default for PetAssetMeta {
    fn default() -> Self {
        Self {
            slug: "default".to_string(),
            display_name: "Tap Pet".to_string(),
            sprite_url: "pet-asset://localhost/default/spritesheet.png".to_string(),
            atlas_version: ATLAS_VERSION_V2,
            cell_width: DEFAULT_CELL_WIDTH,
            cell_height: DEFAULT_CELL_HEIGHT,
            columns: DEFAULT_COLUMNS,
            rows: rows_for_atlas_version(ATLAS_VERSION_V2),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct InventorySnapshot {
    pub inventory: Vec<InventoryItem>,
    pub equipped: Vec<EquippedItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct BootstrapPayload {
    pub settings: AppSettings,
    pub discovered_pets: Vec<DiscoveredPet>,
    pub active_pet: PetAssetMeta,
    pub active_pet_state: PetState,
    pub rpg_profile: RpgProfile,
    pub rpg_snapshot: Option<RpgSnapshot>,
    pub inventory: Vec<InventoryItem>,
    pub equipped_items: Vec<EquippedItem>,
    pub active_notification: Option<NotificationCard>,
    pub action_center_status: ActionCenterStatus,
    pub action_center_available: bool,
    pub settings_recovered: bool,
}

/// Renders the canonical TypeScript bindings file from `ts-rs` type declarations.
pub fn render_typescript_bindings() -> String {
    use crate::platform::geometry::HitRect;
    use crate::settings::{
        GeneralSettings, GeneralSettingsPatch, InputTrackingSettings, InputTrackingSettingsPatch,
        NotificationSettings, NotificationSettingsPatch, OverlayWidth, PetSettings,
        PetSettingsPatch, RpgSettings, RpgSettingsPatch, SettingsPatch, TaskbarAnchor,
        TaskbarSettings, TaskbarSettingsPatch,
    };

    let header = "// This file is generated from Rust IPC types via `ts-rs`.\n\
// Do not edit manually; run `UPDATE_TS_BINDINGS=1 cargo test export_typescript_bindings` in `src-tauri/`.\n\n";

    let decls = [
        TaskbarAnchor::decl(),
        OverlayWidth::decl(),
        TaskbarSettings::decl(),
        GeneralSettings::decl(),
        PetSettings::decl(),
        NotificationSettings::decl(),
        InputTrackingSettings::decl(),
        RpgSettings::decl(),
        AppSettings::decl(),
        GeneralSettingsPatch::decl(),
        TaskbarSettingsPatch::decl(),
        PetSettingsPatch::decl(),
        NotificationSettingsPatch::decl(),
        InputTrackingSettingsPatch::decl(),
        RpgSettingsPatch::decl(),
        SettingsPatch::decl(),
        HitRect::decl(),
        MonitorOption::decl(),
        OverlayVisibilityEvent::decl(),
        OverlayCursorEvent::decl(),
        NotificationSource::decl(),
        NotificationCard::decl(),
        NotificationExpireEvent::decl(),
        ActionCenterStatus::decl(),
        ScheduleType::decl(),
        ReminderInput::decl(),
        ReminderRecord::decl(),
        NotificationLogEntry::decl(),
        InputPulseEvent::decl(),
        PetAssetMeta::decl(),
        ImportPetPackStatus::decl(),
        ImportPetPackResult::decl(),
        DiscoveredPet::decl(),
        PetState::decl(),
        RpgProfile::decl(),
        EquipmentType::decl(),
        StatBonus::decl(),
        InventoryItem::decl(),
        EquippedItem::decl(),
        InventorySnapshot::decl(),
        RpgAnimState::decl(),
        RpgEnemyState::decl(),
        PendingLootDrop::decl(),
        LootClaimResult::decl(),
        CombatEvent::decl(),
        RpgSnapshot::decl(),
        RpgEnemyTickDelta::decl(),
        RpgTickDiff::decl(),
        CompanionAction::decl(),
        DailyActivityPoint::decl(),
        HourlyActivityPoint::decl(),
        ActivityStats::decl(),
        BootstrapPayload::decl(),
    ];

    let mut out = String::from(header);
    for decl in decls {
        out.push_str("export ");
        out.push_str(&decl);
        out.push_str("\n\n");
    }
    out.trim_end().to_string() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn export_typescript_bindings() {
        let generated = render_typescript_bindings();
        let target_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("src")
            .join("types")
            .join("ipc.generated.ts");

        if std::env::var("UPDATE_TS_BINDINGS").as_deref() == Ok("1") {
            if let Some(parent) = target_path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&target_path, &generated).unwrap();
        }

        let existing = fs::read_to_string(&target_path)
            .expect("src/types/ipc.generated.ts missing; run with UPDATE_TS_BINDINGS=1");
        assert_eq!(
            existing.replace("\r\n", "\n"),
            generated.replace("\r\n", "\n"),
            "src/types/ipc.generated.ts drifted from Rust IPC types; regenerate with UPDATE_TS_BINDINGS=1 cargo test export_typescript_bindings"
        );
    }
}
