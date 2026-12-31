use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::ipc::protocol::PetPackEntry;
use crate::ipc::types::PetAssetMeta;
use crate::platform::geometry::{
    logical_hit_rects_to_physical, HitRect, OverlayPlacement, PhysicalHitRect,
};
use crate::settings::AppSettings;

#[derive(Debug, Clone, Default)]
pub struct OverlayRuntimeState {
    pub placement: Option<OverlayPlacement>,
    pub logical_hit_rects: Vec<HitRect>,
    pub physical_hit_rects: Vec<PhysicalHitRect>,
    pub visible: bool,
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

pub struct AppState {
    pub settings_tx: watch::Sender<Arc<AppSettings>>,
    pub shutdown: CancellationToken,
    pub pet_catalog: RwLock<Vec<PetPackEntry>>,
    pub active_pet_meta: RwLock<PetAssetMeta>,
    pub overlay: RwLock<OverlayRuntimeState>,
}

impl AppState {
    pub fn new(default_pet_dir: PathBuf) -> Self {
        let initial_settings = Arc::new(AppSettings::default());
        let (settings_tx, _rx) = watch::channel(initial_settings);

        let default_pack = PetPackEntry {
            slug: "default".to_string(),
            root_dir: default_pet_dir,
            is_available: true,
        };

        Self {
            settings_tx,
            shutdown: CancellationToken::new(),
            pet_catalog: RwLock::new(vec![default_pack]),
            active_pet_meta: RwLock::new(PetAssetMeta::default()),
            overlay: RwLock::new(OverlayRuntimeState::default()),
        }
    }

    pub fn current_settings(&self) -> Arc<AppSettings> {
        self.settings_tx.borrow().clone()
    }
}
