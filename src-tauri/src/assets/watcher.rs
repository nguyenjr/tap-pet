use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{AppHandle, Manager};
use tokio::sync::mpsc;

use crate::assets::parser::scan_pet_pack_roots;
use crate::db::queries::DiscoveredPet;
use crate::ipc::events::{emit_active_pet_changed, emit_pets_catalog_updated};
use crate::ipc::protocol::PetPackEntry;
use crate::ipc::types::{NotificationCard, PetAssetMeta};
use crate::settings::save_atomic;
use crate::sim::switch_active_pet_in_rpg;
use crate::state::AppState;
use crate::traits::{Clock, SystemClock};

const WATCHER_DEBOUNCE: Duration = Duration::from_millis(500);

/// Pure policy check: if the active Pet Pack is no longer available in the catalog,
/// returns `Some("default")` so the app falls back cleanly without losing `pet_state`.
pub fn resolve_active_pet_fallback(active_slug: &str, catalog: &[DiscoveredPet]) -> Option<String> {
    if active_slug == "default" {
        return None;
    }

    let is_still_available = catalog
        .iter()
        .any(|pet| pet.slug == active_slug && pet.is_available);

    if is_still_available {
        None
    } else {
        Some("default".to_string())
    }
}

/// Returns the default local Pet Pack watch directories (`~/.codex/pets` and `~/.petdex/pets`).
pub fn default_watch_directories() -> Vec<PathBuf> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    vec![
        home.join(".codex").join("pets"),
        home.join(".petdex").join("pets"),
    ]
}

/// Combines default watch directories with user-configured `watch_directories` (deduplicated).
pub fn all_watch_directories(custom: &[String]) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();

    for path in default_watch_directories()
        .into_iter()
        .chain(custom.iter().filter(|s| !s.trim().is_empty()).map(PathBuf::from))
    {
        if seen.insert(path.clone()) {
            dirs.push(path);
        }
    }

    dirs
}

/// Scans Pet Pack directories, syncs SQLite `discovered_pets`, updates in-memory catalog,
/// performs automatic `"default"` fallback if the active Pet disappeared, and emits `pets:catalog_updated`.
pub async fn sync_catalog_once(app: &AppHandle) -> Result<Vec<DiscoveredPet>, String> {
    let state = app.state::<AppState>();
    let settings = state.current_settings();
    let watch_dirs = all_watch_directories(&settings.pet.watch_directories);
    let default_pet_dir = state.default_pet_dir.clone();

    let scan = tokio::task::spawn_blocking(move || scan_pet_pack_roots(&default_pet_dir, &watch_dirs))
        .await
        .map_err(|e| format!("pet scan task failed: {e}"))?;

    for warning in &scan.warnings {
        tracing::warn!("{warning}");
    }

    let now_secs = SystemClock.now_secs();
    let discovered_inputs: Vec<DiscoveredPet> = scan
        .packs
        .iter()
        .map(|p| p.to_discovered_pet(now_secs))
        .collect();

    let synced = state
        .db
        .sync_discovered_pets(discovered_inputs, now_secs)
        .await?;

    // Update in-memory pet-asset:// catalog, parsed metadata cache, and sim discovered_pets_cache
    let entries: Vec<PetPackEntry> = scan.packs.iter().map(|p| p.to_pack_entry()).collect();
    let meta_map: HashMap<String, PetAssetMeta> = scan
        .packs
        .iter()
        .map(|p| (p.slug.clone(), p.to_asset_meta()))
        .collect();
    if let Ok(mut guard) = state.pet_catalog.write() {
        *guard = entries;
    }
    if let Ok(mut guard) = state.pet_meta_cache.write() {
        *guard = meta_map;
    }
    if let Ok(mut cache) = state.sim.discovered_pets_cache.write() {
        *cache = synced.clone();
    }

    // Check active Pet fallback
    let mut active_slug = settings.pet.active_pet_slug.clone();
    let mut fell_back = false;
    if let Some(fallback_slug) = resolve_active_pet_fallback(&active_slug, &synced) {
        let previous_slug = active_slug.clone();
        tracing::warn!(
            %previous_slug,
            "Active Pet Pack became unavailable; falling back to default"
        );
        active_slug = fallback_slug;
        fell_back = true;

        if let Ok(_lock) = state.settings_lock.lock() {
            let mut updated = (*state.current_settings()).clone();
            updated.pet.active_pet_slug = active_slug.clone();
            if let Err(err) = save_atomic(&state.settings_path, &updated) {
                tracing::error!(%err, "Failed to save settings after active Pet fallback");
            }
            let _ = state.settings_tx.send(std::sync::Arc::new(updated));
        }

        state.enqueue_notification(
            NotificationCard::system(
                format!("pet-fallback-{now_secs}"),
                "Pet Pack Unavailable",
                format!(
                    "'{previous_slug}' could not be found on disk. Switched to Default Pet; your progress is preserved."
                ),
            ),
            now_secs * 1_000,
        );
    }

    // Update active PetAssetMeta
    let active_meta = scan
        .packs
        .iter()
        .find(|p| p.slug == active_slug)
        .or_else(|| scan.packs.iter().find(|p| p.slug == "default"))
        .map(|p| p.to_asset_meta())
        .unwrap_or_else(PetAssetMeta::default);

    if let Ok(mut guard) = state.active_pet_meta.write() {
        let changed = *guard != active_meta;
        *guard = active_meta.clone();
        if changed {
            emit_active_pet_changed(app, active_meta.clone());
        }
    }

    // If the active Pet Pack fell back to default while Idle RPG is initialized,
    // switch the RPG engine to default while preserving the missing Pet's progression.
    if fell_back {
        let current_settings = state.current_settings();
        if let Err(err) = switch_active_pet_in_rpg(
            app,
            &state,
            &active_meta,
            &synced,
            &current_settings.rpg.excluded_enemy_slugs,
            current_settings.rpg.rpg_active,
        )
        .await
        {
            tracing::warn!(%err, "Failed to switch RPG engine to default Pet on fallback");
        }
    }

    emit_pets_catalog_updated(app, synced.clone());
    Ok(synced)
}

fn configure_watcher_paths(watcher: &mut RecommendedWatcher, dirs: &[PathBuf]) {
    for dir in dirs {
        if dir.is_dir() {
            if let Err(err) = watcher.watch(dir, RecursiveMode::Recursive) {
                tracing::warn!(path = %dir.display(), %err, "Failed to watch Pet Pack directory");
            }
        }
    }
}

/// Spawns the debounced (~500 ms) Pet Pack filesystem watcher task.
pub fn spawn_pet_watcher(app: AppHandle) {
    let state = app.state::<AppState>();
    let shutdown = state.shutdown.clone();
    let mut settings_rx = state.settings_tx.subscribe();

    tauri::async_runtime::spawn(async move {
        let (fs_tx, mut fs_rx) = mpsc::channel::<()>(32);
        let mut watcher = match notify::recommended_watcher(move |res: notify::Result<Event>| {
            if res.is_ok() {
                let _ = fs_tx.try_send(());
            }
        }) {
            Ok(w) => w,
            Err(err) => {
                tracing::error!(%err, "Failed to initialize Pet Pack filesystem watcher");
                return;
            }
        };

        let mut watched_dirs = {
            let current = settings_rx.borrow().clone();
            all_watch_directories(&current.pet.watch_directories)
        };
        configure_watcher_paths(&mut watcher, &watched_dirs);

        let mut pending_sync = false;
        let debounce_sleep = tokio::time::sleep(WATCHER_DEBOUNCE);
        tokio::pin!(debounce_sleep);

        loop {
            tokio::select! {
                _ = shutdown.cancelled() => break,
                maybe_event = fs_rx.recv() => {
                    if maybe_event.is_none() {
                        break;
                    }
                    pending_sync = true;
                    debounce_sleep.as_mut().reset(tokio::time::Instant::now() + WATCHER_DEBOUNCE);
                }
                changed = settings_rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    let next_dirs = {
                        let current = settings_rx.borrow().clone();
                        all_watch_directories(&current.pet.watch_directories)
                    };
                    if next_dirs != watched_dirs {
                        for old in &watched_dirs {
                            let _ = watcher.unwatch(old);
                        }
                        configure_watcher_paths(&mut watcher, &next_dirs);
                        watched_dirs = next_dirs;
                        pending_sync = true;
                        debounce_sleep.as_mut().reset(tokio::time::Instant::now() + WATCHER_DEBOUNCE);
                    }
                }
                _ = &mut debounce_sleep, if pending_sync => {
                    pending_sync = false;
                    if let Err(err) = sync_catalog_once(&app).await {
                        tracing::error!(%err, "Debounced Pet Pack catalog sync failed");
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pet(slug: &str, is_available: bool) -> DiscoveredPet {
        DiscoveredPet {
            slug: slug.to_string(),
            display_name: slug.to_string(),
            source_path: format!("C:\\pets\\{slug}"),
            atlas_version: 1,
            sprite_file: "spritesheet.png".to_string(),
            kind: None,
            is_available,
            is_unlocked: true,
            use_as_enemy: true,
            last_seen_at: 1_700_000_000,
        }
    }

    #[test]
    fn active_pet_falls_back_to_default_when_unavailable_or_missing() {
        let catalog = vec![pet("default", true), pet("fox-pack", false)];
        assert_eq!(
            resolve_active_pet_fallback("fox-pack", &catalog),
            Some("default".to_string())
        );
        assert_eq!(
            resolve_active_pet_fallback("deleted-pack", &catalog),
            Some("default".to_string())
        );
        assert_eq!(resolve_active_pet_fallback("default", &catalog), None);
    }

    #[test]
    fn active_pet_remains_unchanged_when_available() {
        let catalog = vec![pet("default", true), pet("fox-pack", true)];
        assert_eq!(resolve_active_pet_fallback("fox-pack", &catalog), None);
    }
}
