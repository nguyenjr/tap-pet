use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use tauri::menu::MenuItem;
use tauri::Wry;
use tokio::sync::{watch, Notify};
use tokio_util::sync::CancellationToken;
use tracing_appender::non_blocking::WorkerGuard;

use crate::db::actor::DbActorHandle;
use crate::db::queries::{DiscoveredPet, PetState, RpgProfile};
use crate::ipc::protocol::PetPackEntry;
use crate::ipc::types::{NotificationCard, PetAssetMeta};
use crate::notifications::action_center::{
    resolve_effective_action_center_status, ActionCenterStatus,
};
use crate::notifications::NotificationQueue;
use crate::platform::geometry::{
    logical_hit_rects_to_physical, HitRect, OverlayPlacement, OverlayVisibilityReason,
    PhysicalHitRect,
};
use crate::platform::raw_input::RawInputHandle;
use crate::settings::AppSettings;
use crate::sim::companion::CompanionEngine;
use crate::sim::rpg::{compute_engagement_distance, RpgEngine, RpgSnapshot};
use crate::traits::{Clock, SplitMix64Rng, SystemClock};

#[derive(Debug, Clone, Default)]
pub struct OverlayRuntimeState {
    pub placement: Option<OverlayPlacement>,
    pub logical_hit_rects: Vec<HitRect>,
    pub physical_hit_rects: Vec<PhysicalHitRect>,
    pub visible: bool,
    pub user_hidden: bool,
    pub hide_reason: Option<OverlayVisibilityReason>,
    pub last_taskbar_hwnd: Option<isize>,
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

    /// Computes normalized Idle RPG engagement distance from the current Overlay logical width
    /// and the active Pet's rendered sprite width.
    pub fn engagement_distance(&self, pet_meta: &PetAssetMeta, sprite_scale: f32) -> f64 {
        let overlay_logical_width = self
            .placement
            .as_ref()
            .map(|p| {
                let dpi = if p.dpi_scale > 0.0 { p.dpi_scale } else { 1.0 };
                f64::from(p.rect.width()) / dpi
            })
            .unwrap_or(480.0);
        let sprite_width = f64::from(pet_meta.cell_width) * f64::from(sprite_scale);
        compute_engagement_distance(sprite_width, overlay_logical_width)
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

pub struct NotificationRuntime {
    pub queue: Mutex<NotificationQueue>,
    pub action_center_capability: ActionCenterStatus,
    pub wake: Notify,
}

impl NotificationRuntime {
    pub fn new(action_center_capability: ActionCenterStatus) -> Self {
        Self {
            queue: Mutex::new(NotificationQueue::new()),
            action_center_capability,
            wake: Notify::new(),
        }
    }

    pub fn action_center_capability(&self) -> ActionCenterStatus {
        self.action_center_capability
    }
}

pub struct SimRuntime {
    pub rpg: Mutex<Option<RpgEngine>>,
    pub companion: Mutex<CompanionEngine>,
    pub rng: Mutex<SplitMix64Rng>,
    pub discovered_pets_cache: RwLock<Vec<DiscoveredPet>>,
}

impl SimRuntime {
    pub fn new(seed: u64) -> Self {
        Self {
            rpg: Mutex::new(None),
            companion: Mutex::new(CompanionEngine::new(0.5)),
            rng: Mutex::new(SplitMix64Rng::seeded(seed)),
            discovered_pets_cache: RwLock::new(Vec::new()),
        }
    }

    /// Builds a fresh authoritative `RpgSnapshot` if the RPG engine is initialized.
    pub fn snapshot_rpg(&self) -> Option<RpgSnapshot> {
        self.rpg
            .lock()
            .ok()
            .and_then(|mut guard| guard.as_mut().map(|engine| engine.build_snapshot()))
    }

    /// Captures the current in-memory `(PetState, RpgProfile)` pair for SQLite persistence.
    pub fn capture_rpg_persistence(&self) -> Option<(PetState, RpgProfile)> {
        self.rpg
            .lock()
            .ok()
            .and_then(|guard| {
                guard
                    .as_ref()
                    .map(|engine| (engine.pet_state().clone(), engine.profile().clone()))
            })
    }
}

pub struct AppState {
    pub settings_tx: watch::Sender<Arc<AppSettings>>,
    pub settings_lock: Mutex<()>,
    pub settings_path: PathBuf,
    pub settings_recovered: bool,
    pub default_pet_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub db: DbActorHandle,
    pub raw_input: RawInputHandle,
    pub notifications: NotificationRuntime,
    pub sim: SimRuntime,
    pub shutdown: CancellationToken,
    pub pet_catalog: RwLock<Vec<PetPackEntry>>,
    pub pet_meta_cache: RwLock<HashMap<String, PetAssetMeta>>,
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
    pub action_center_capability: ActionCenterStatus,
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

        let seed = (SystemClock.now_ms() as u64) ^ 0x5eed_cafe_1234_5678;

        let mut initial_meta_cache = HashMap::new();
        let default_meta = PetAssetMeta::default();
        initial_meta_cache.insert(default_meta.slug.clone(), default_meta.clone());

        Self {
            settings_tx,
            settings_lock: Mutex::new(()),
            settings_path: init.settings_path,
            settings_recovered: init.settings_recovered,
            default_pet_dir: init.default_pet_dir,
            logs_dir: init.logs_dir,
            db: init.db,
            raw_input: init.raw_input,
            notifications: NotificationRuntime::new(init.action_center_capability),
            sim: SimRuntime::new(seed),
            shutdown: CancellationToken::new(),
            pet_catalog: RwLock::new(vec![default_pack]),
            pet_meta_cache: RwLock::new(initial_meta_cache),
            active_pet_meta: RwLock::new(default_meta),
            overlay: RwLock::new(OverlayRuntimeState::default()),
            tray_menu: RwLock::new(None),
            _log_guard: Mutex::new(init.log_guard),
        }
    }

    pub fn current_settings(&self) -> Arc<AppSettings> {
        self.settings_tx.borrow().clone()
    }

    pub fn effective_action_center_status(&self) -> ActionCenterStatus {
        let mirroring = self.current_settings().notifications.action_center_mirroring;
        resolve_effective_action_center_status(
            self.notifications.action_center_capability,
            mirroring,
        )
    }

    pub fn enqueue_notification(&self, card: NotificationCard, now_ms: i64) {
        if let Ok(mut queue) = self.notifications.queue.lock() {
            queue.enqueue(card, now_ms);
        }
        self.notifications.wake.notify_one();
    }

    pub fn active_notification(&self) -> Option<NotificationCard> {
        self.notifications
            .queue
            .lock()
            .ok()
            .and_then(|q| q.active_card().cloned())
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
