pub mod catalog;
pub mod companion;
pub mod rpg;

use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::db::queries::{DiscoveredPet, PetState};
use crate::ipc::commands::apply_and_broadcast_settings_patch;
use crate::ipc::events::{emit_companion_action, emit_rpg_snapshot, emit_rpg_tick};
use crate::ipc::types::PetAssetMeta;
use crate::settings::{RpgSettingsPatch, SettingsPatch};
use crate::sim::companion::CompanionAction;
use crate::sim::rpg::RpgEngine;
use crate::state::AppState;
use crate::traits::{Clock, SystemClock};

pub const SIM_TICK_INTERVAL_MS: i64 = 500;
/// Maximum elapsed delta processed per wakeup; prevents simulating hours of offline combat
/// when Windows resumes from sleep/hibernation.
pub const MAX_SIM_DELTA_MS: i64 = 1_500;

/// Pure sleep/wake delta clamper for the 2 Hz simulation loop.
#[derive(Debug, Clone, Default)]
pub struct SimDeltaClamper {
    last_tick_ms: Option<i64>,
}

impl SimDeltaClamper {
    pub const fn new() -> Self {
        Self { last_tick_ms: None }
    }

    /// Records the current wall-clock timestamp and returns the number of 2 Hz ticks
    /// to execute (`0` or `1`, never bursting on sleep/wake resume).
    pub fn ticks_for_now(&mut self, now_ms: i64) -> u32 {
        let Some(prev) = self.last_tick_ms else {
            self.last_tick_ms = Some(now_ms);
            return 1;
        };

        if now_ms < prev {
            // Clock jumped backwards; reset baseline safely
            self.last_tick_ms = Some(now_ms);
            return 0;
        }

        let elapsed = now_ms - prev;
        if elapsed < SIM_TICK_INTERVAL_MS {
            return 0;
        }

        self.last_tick_ms = Some(now_ms);
        let clamped = elapsed.min(MAX_SIM_DELTA_MS);
        // Never simulate more than 1 tick per wakeup even after hours of sleep.
        if clamped >= SIM_TICK_INTERVAL_MS {
            1
        } else {
            0
        }
    }
}

/// Ensures `state.sim.rpg` is initialized with the active Pet, Equipment bonuses, and `RpgProfile`.
pub async fn ensure_rpg_engine_ready(state: &AppState) -> Result<(), String> {
    let already_init = state
        .sim
        .rpg
        .lock()
        .map(|guard| guard.is_some())
        .unwrap_or(false);
    if already_init {
        return Ok(());
    }

    let settings = state.current_settings();
    let active_meta = state
        .active_pet_meta
        .read()
        .map(|g| g.clone())
        .unwrap_or_default();
    let now_secs = SystemClock.now_secs();

    let pet_state = state
        .db
        .get_or_create_pet_state(active_meta.slug.clone(), now_secs)
        .await?;
    let profile = state.db.get_rpg_profile().await?;
    let bonuses = state
        .db
        .compute_pet_equipment_bonuses(active_meta.slug.clone())
        .await?;
    let discovered_pets = state.db.list_discovered_pets().await?;
    if let Ok(mut cache) = state.sim.discovered_pets_cache.write() {
        *cache = discovered_pets.clone();
    }

    let pet_meta_cache = state
        .pet_meta_cache
        .read()
        .map(|g| g.clone())
        .unwrap_or_default();

    let mut rpg_guard = state
        .sim
        .rpg
        .lock()
        .map_err(|_| "RPG engine lock poisoned".to_string())?;
    if rpg_guard.is_none() {
        let mut rng = state
            .sim
            .rng
            .lock()
            .map_err(|_| "RNG lock poisoned".to_string())?;
        let engine = RpgEngine::new(
            pet_state,
            &active_meta,
            bonuses,
            profile,
            &discovered_pets,
            &pet_meta_cache,
            &settings.rpg.excluded_enemy_slugs,
            &mut *rng,
        );
        *rpg_guard = Some(engine);
    }

    Ok(())
}

/// Persists the current in-memory RPG `PetState` and `RpgProfile` milestone to SQLite.
pub async fn persist_rpg_milestone(state: &AppState) {
    if let Some((pet_state, profile)) = state.sim.capture_rpg_persistence() {
        if let Err(err) = state.db.save_pet_state(pet_state).await {
            tracing::warn!(%err, "Failed to persist PetState milestone");
        }
        if let Err(err) = state.db.save_rpg_profile(profile).await {
            tracing::warn!(%err, "Failed to persist RpgProfile milestone");
        }
    }
}

/// Switches between Companion Mode and Idle RPG Mode, broadcasting updated settings,
/// emitting the initial snapshot or Companion Idle action, and persisting RPG milestones
/// when leaving Idle RPG Mode.
pub async fn switch_mode(
    app: &AppHandle,
    state: &AppState,
    rpg_active: bool,
) -> Result<(), String> {
    let patch = SettingsPatch {
        rpg: Some(RpgSettingsPatch {
            rpg_active: Some(rpg_active),
            ..Default::default()
        }),
        ..Default::default()
    };
    apply_and_broadcast_settings_patch(app, state, patch)?;

    if rpg_active {
        ensure_rpg_engine_ready(state).await?;
        if let Some(snap) = state.sim.snapshot_rpg() {
            emit_rpg_snapshot(app, snap);
        }
    } else {
        persist_rpg_milestone(state).await;
        emit_companion_action(app, CompanionAction::Idle);
    }

    Ok(())
}

/// Switches the active Pet inside the running Idle RPG engine (if initialized),
/// persisting the outgoing Pet's state and spawning a fresh Wave for the incoming Pet.
/// Returns the incoming Pet's loaded `PetState`.
pub async fn switch_active_pet_in_rpg(
    app: &AppHandle,
    state: &AppState,
    incoming_meta: &PetAssetMeta,
    discovered: &[DiscoveredPet],
    excluded_enemy_slugs: &[String],
    rpg_active: bool,
) -> Result<PetState, String> {
    let now_secs = SystemClock.now_secs();
    let incoming_state = state
        .db
        .get_or_create_pet_state(incoming_meta.slug.clone(), now_secs)
        .await?;
    let incoming_bonuses = state
        .db
        .compute_pet_equipment_bonuses(incoming_meta.slug.clone())
        .await?;

    let pet_meta_cache = state
        .pet_meta_cache
        .read()
        .map(|g| g.clone())
        .unwrap_or_default();

    let switch_result = {
        let mut rpg_guard = state
            .sim
            .rpg
            .lock()
            .map_err(|_| "RPG engine lock poisoned".to_string())?;
        if let Some(engine) = rpg_guard.as_mut() {
            let mut rng = state
                .sim
                .rng
                .lock()
                .map_err(|_| "RNG lock poisoned".to_string())?;
            Some(engine.switch_pet(
                incoming_state.clone(),
                incoming_meta,
                incoming_bonuses,
                discovered,
                &pet_meta_cache,
                excluded_enemy_slugs,
                &mut *rng,
            ))
        } else {
            None
        }
    };

    if let Some((outgoing_state, claimed_loot, snapshot)) = switch_result {
        if let Some(loot) = claimed_loot {
            if let Err(err) = state
                .db
                .add_inventory_item(
                    loot.item_id,
                    loot.item_type,
                    loot.item_name,
                    loot.bonuses,
                    now_secs,
                )
                .await
            {
                tracing::warn!(%err, "Failed to persist auto-claimed loot on Pet switch");
            }
        }
        if let Err(err) = state.db.save_pet_state(outgoing_state).await {
            tracing::warn!(%err, "Failed to persist outgoing PetState on Pet switch");
        }
        if rpg_active {
            emit_rpg_snapshot(app, snapshot);
        }
    }

    Ok(incoming_state)
}

/// Spawns the authoritative 2 Hz simulation loop (Companion Mode + Idle RPG Mode).
pub fn spawn_sim_loop(app: AppHandle) {
    let state = app.state::<AppState>();
    let shutdown = state.shutdown.clone();
    let mut settings_rx = state.settings_tx.subscribe();

    tauri::async_runtime::spawn(async move {
        let mut clamper = SimDeltaClamper::new();
        let mut ticker = tokio::time::interval(Duration::from_millis(SIM_TICK_INTERVAL_MS as u64));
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
                            if let Some(snap) = state.sim.snapshot_rpg() {
                                emit_rpg_snapshot(&app, snap);
                            }
                        }
                    }
                    continue;
                }
            }

            let now_ms = SystemClock.now_ms();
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

            let active_meta = state
                .active_pet_meta
                .read()
                .map(|m| m.clone())
                .unwrap_or_default();
            let d_engage = state
                .overlay
                .read()
                .map(|o| o.engagement_distance(&active_meta, settings.taskbar.sprite_scale))
                .unwrap_or(0.12);
            let discovered_pets = state
                .sim
                .discovered_pets_cache
                .read()
                .map(|g| g.clone())
                .unwrap_or_default();
            let pet_meta_cache = state
                .pet_meta_cache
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
                    &pet_meta_cache,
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

            // Persist any auto-claimed Equipment to SQLite inventory_items
            for claimed in tick_output.claimed_equipment {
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
                    tracing::warn!(%err, "Failed to persist auto-claimed Equipment");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_wake_delta_clamping_never_bursts_offline_combat_ticks() {
        let mut clamper = SimDeltaClamper::new();
        assert_eq!(clamper.ticks_for_now(10_000), 1);

        // Sub-interval jitter does not double-tick
        assert_eq!(clamper.ticks_for_now(10_200), 0);

        // Normal 500ms tick
        assert_eq!(clamper.ticks_for_now(10_500), 1);

        // 8 hours of Windows sleep -> clamped to 1 tick (zero offline burst)
        let eight_hours_ms = 8 * 60 * 60 * 1_000;
        assert_eq!(clamper.ticks_for_now(10_500 + eight_hours_ms), 1);

        // Clock moving backwards resets safely without panicking or ticking
        assert_eq!(clamper.ticks_for_now(10_000), 0);
    }
}
