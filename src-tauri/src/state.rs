use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use tauri::menu::MenuItem;
use tauri::Wry;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use tracing_appender::non_blocking::WorkerGuard;

use crate::db::actor::DbActorHandle;
use crate::ipc::protocol::PetPackEntry;
use crate::ipc::types::PetAssetMeta;
use crate::platform::geometry::{
    logical_hit_rects_to_physical, HitRect, OverlayPlacement, PhysicalHitRect,
};
use crate::platform::raw_input::RawInputHandle;
use crate::settings::AppSettings;

#[derive(Debug, Clone, Default)]
pub struct OverlayRuntimeState {
    pub placement: Option<OverlayPlacement>,
    pub logical_hit_rects: Vec<HitRect>,
    pub physical_hit_rects: Vec<PhysicalHitRect>,
    pub visible: bool,
    pub user_hidden: bool,
    pub hide_reason: Option<String>,
}

impl OverlayRuntimeState {
    pub fn set_logical_hit_rects(&mut self, rects: Vec<HitRect>) {
        self.logical_hit_rects = rects;
        self.recompute_physical_hit_rects();
    }

    pub fn set_placement(&mut self, placement: OverlayPlacement) {
        self.placement = Some(placement);
        self.recompute_physical_hit_rects();
    }

    pub fn recompute_physical_hit_rects(&mut self) {
        if let Some(placement) = &self.placement {
            self.physical_hit_rects = logical_hit_rects_to_physical(
                placement.rect.left,
                placement.rect.top,
                placement.dpi_scale,
                &self.logical_hit_rects,
            );
        } else {
            self.physical_hit_rects.clear();
        }
    }
}

pub struct TrayMenuItems {
    pub toggle_mode: MenuItem<Wry>,
    pub toggle_input: MenuItem<Wry>,
    pub toggle_overlay: MenuItem<Wry>,
}

impl TrayMenuItems {
    pub fn sync_labels(&self, settings: &AppSettings, user_hidden: bool) {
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
        let overlay_label = if user_hidden {
            "Show Overlay"
        } else {
            "Hide Overlay"
        };

        let _ = self.toggle_mode.set_text(mode_label);
        let _ = self.toggle_input.set_text(input_label);
        let _ = self.toggle_overlay.set_text(overlay_label);
    }
}

pub struct AppState {
    pub settings_tx: watch::Sender<Arc<AppSettings>>,
    pub settings_path: PathBuf,
    pub settings_recovered: bool,
    pub default_pet_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub db: DbActorHandle,
    pub raw_input: RawInputHandle,
    pub shutdown: CancellationToken,
    pub pet_catalog: RwLock<Vec<PetPackEntry>>,
    pub active_pet_meta: RwLock<PetAssetMeta>,
    pub overlay: RwLock<OverlayRuntimeState>,
    pub tray_menu: RwLock<Option<TrayMenuItems>>,
    pub _log_guard: Mutex<Option<WorkerGuard>>,
}

pub struct AppStateInit {
    pub initial_settings: AppSettings,
    pub settings_path: PathBuf,
    pub settings_recovered: bool,
    pub default_pet_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub db: DbActorHandle,
    pub raw_input: RawInputHandle,
    pub log_guard: Option<WorkerGuard>,
}

impl AppState {
    pub fn new(init: AppStateInit) -> Self {
        let (settings_tx, _rx) = watch::channel(Arc::new(init.initial_settings));

        let default_pack = PetPackEntry {
            slug: "default".to_string(),
            root_dir: init.default_pet_dir.clone(),
            is_available: true,
        };

        Self {
            settings_tx,
            settings_path: init.settings_path,
            settings_recovered: init.settings_recovered,
            default_pet_dir: init.default_pet_dir,
            logs_dir: init.logs_dir,
            db: init.db,
            raw_input: init.raw_input,
            shutdown: CancellationToken::new(),
            pet_catalog: RwLock::new(vec![default_pack]),
            active_pet_meta: RwLock::new(PetAssetMeta::default()),
            overlay: RwLock::new(OverlayRuntimeState::default()),
            tray_menu: RwLock::new(None),
            _log_guard: Mutex::new(init.log_guard),
        }
    }

    pub fn current_settings(&self) -> Arc<AppSettings> {
        self.settings_tx.borrow().clone()
    }

    pub fn sync_tray_labels(&self) {
        let settings = self.current_settings();
        let user_hidden = self
            .overlay
            .read()
            .map(|o| o.user_hidden)
            .unwrap_or(false);
        if let Ok(guard) = self.tray_menu.read() {
            if let Some(items) = guard.as_ref() {
                items.sync_labels(&settings, user_hidden);
            }
        }
    }
}
