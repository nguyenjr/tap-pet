use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};

use crate::assets::parser::ATLAS_VERSION_V2;
use crate::ipc::events::emit_overlay_cursor;
use crate::platform::geometry::HitTestState;
use crate::platform::taskbar::set_click_through;
use crate::state::AppState;
use crate::traits::{CursorProbe, PhysicalRect};

/// 25 Hz cursor polling interval (40 ms), within the locked 20–30 Hz contract (ADR-0002).
const POLL_INTERVAL: Duration = Duration::from_millis(40);

/// Maximum emission rate (~10 Hz) for ephemeral v2 Pet cursor-tracking coordinates.
pub const CURSOR_EMIT_MIN_INTERVAL: Duration = Duration::from_millis(100);

/// Logical pixel radius around the Overlay within which v2 Pet cursor tracking activates.
pub const CURSOR_TRACK_RADIUS_LOGICAL_PX: f64 = 240.0;

/// Pure filter gating ephemeral window-local cursor emissions for v2 (`8x11`) Pet Packs.
///
/// Emits only when:
/// - the Overlay is visible, in Companion Mode (`!rpg_active`), and running a v2 Pet Pack
/// - the cursor is within `CURSOR_TRACK_RADIUS_LOGICAL_PX` of the Overlay bounds
/// - coordinates changed by at least 1 logical px and at least `CURSOR_EMIT_MIN_INTERVAL` elapsed
///
/// Coordinates are strictly ephemeral and never persisted or logged.
#[derive(Debug, Default)]
pub struct CursorTrackerFilter {
    last_emitted: Option<(f64, f64)>,
    last_emit_at: Option<Instant>,
}

impl CursorTrackerFilter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn evaluate(
        &mut self,
        now: Instant,
        cursor_phys: (i32, i32),
        overlay_rect: PhysicalRect,
        dpi_scale: f64,
        enabled: bool,
    ) -> Option<(f64, f64)> {
        if !enabled {
            self.last_emitted = None;
            return None;
        }

        let safe_dpi = if dpi_scale > 0.0 { dpi_scale } else { 1.0 };
        let logical_w = (overlay_rect.width().max(1) as f64) / safe_dpi;
        let logical_h = (overlay_rect.height().max(1) as f64) / safe_dpi;
        let local_x = ((cursor_phys.0 - overlay_rect.left) as f64) / safe_dpi;
        let local_y = ((cursor_phys.1 - overlay_rect.top) as f64) / safe_dpi;

        let dx = if local_x < 0.0 {
            -local_x
        } else if local_x > logical_w {
            local_x - logical_w
        } else {
            0.0
        };
        let dy = if local_y < 0.0 {
            -local_y
        } else if local_y > logical_h {
            local_y - logical_h
        } else {
            0.0
        };

        if dx * dx + dy * dy > CURSOR_TRACK_RADIUS_LOGICAL_PX * CURSOR_TRACK_RADIUS_LOGICAL_PX {
            return None;
        }

        let rounded = (local_x.round(), local_y.round());
        if self.last_emitted == Some(rounded) {
            return None;
        }

        if let Some(prev) = self.last_emit_at {
            if now.saturating_duration_since(prev) < CURSOR_EMIT_MIN_INTERVAL {
                return None;
            }
        }

        self.last_emitted = Some(rounded);
        self.last_emit_at = Some(now);
        Some(rounded)
    }
}

/// Thin Win32 `GetCursorPos` adapter implementing `CursorProbe` (ADR-0005).
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32CursorProbe;

impl CursorProbe for Win32CursorProbe {
    fn cursor_pos(&self) -> Option<(i32, i32)> {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::POINT;
            use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

            let mut pt = POINT::default();
            let ok = unsafe { GetCursorPos(&mut pt) }.is_ok();
            ok.then_some((pt.x, pt.y))
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
}

/// Spawns the 25 Hz cursor-polling loop toggling `WS_EX_TRANSPARENT` on the Overlay window
/// and emitting ephemeral window-local cursor positions for v2 Pet Packs in Companion Mode.
pub fn spawn_hit_test_poller(app: AppHandle, overlay_hwnd: isize) {
    let shutdown = app.state::<AppState>().shutdown.clone();

    tauri::async_runtime::spawn(async move {
        let cursor_probe = Win32CursorProbe;
        let mut ticker = tokio::time::interval(POLL_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut hit_state = HitTestState::new();
        let mut last_interactive = false;
        let mut cursor_filter = CursorTrackerFilter::new();

        loop {
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = ticker.tick() => {
                    let Some((cx, cy)) = cursor_probe.cursor_pos() else {
                        continue;
                    };

                    let state = app.state::<AppState>();
                    let (rects, placement_rect, dpi_scale, visible) = {
                        let guard = match state.overlay.read() {
                            Ok(g) => g,
                            Err(_) => continue,
                        };
                        let (rect, dpi) = guard
                            .placement
                            .as_ref()
                            .map(|p| (Some(p.rect), p.dpi_scale))
                            .unwrap_or((None, 1.0));
                        (guard.physical_hit_rects.clone(), rect, dpi, guard.visible)
                    };

                    let next_interactive = if visible {
                        hit_state.evaluate(cx, cy, &rects, dpi_scale)
                    } else {
                        hit_state.evaluate(cx, cy, &[], dpi_scale)
                    };

                    if next_interactive != last_interactive {
                        last_interactive = next_interactive;
                        // Click-through is ON when NOT interactive.
                        set_click_through(overlay_hwnd, !next_interactive);
                    }

                    if let Some(overlay_rect) = placement_rect {
                        let is_v2 = state
                            .active_pet_meta
                            .read()
                            .map(|m| m.atlas_version == ATLAS_VERSION_V2)
                            .unwrap_or(false);
                        let rpg_active = state.current_settings().rpg.rpg_active;
                        let tracking_enabled = visible && is_v2 && !rpg_active;

                        if let Some((lx, ly)) = cursor_filter.evaluate(
                            Instant::now(),
                            (cx, cy),
                            overlay_rect,
                            dpi_scale,
                            tracking_enabled,
                        ) {
                            emit_overlay_cursor(&app, lx, ly);
                        }
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_tracker_emits_only_when_enabled_within_radius_and_throttled() {
        let mut filter = CursorTrackerFilter::new();
        let rect = PhysicalRect::new(1000, 900, 1480, 1060);
        let t0 = Instant::now();

        // Disabled (v1 or RPG mode) -> None
        assert_eq!(filter.evaluate(t0, (1200, 950), rect, 1.0, false), None);

        // Outside 240 px radius -> None
        assert_eq!(filter.evaluate(t0, (500, 500), rect, 1.0, true), None);

        // Inside/near Overlay -> emits window-local logical coords
        assert_eq!(
            filter.evaluate(t0, (1200, 820), rect, 1.0, true),
            Some((200.0, -80.0))
        );

        // Same rounded position -> suppressed
        let t1 = t0 + Duration::from_millis(150);
        assert_eq!(filter.evaluate(t1, (1200, 820), rect, 1.0, true), None);

        // Moved, but within 100 ms throttle -> suppressed
        let t2 = t0 + Duration::from_millis(40);
        assert_eq!(filter.evaluate(t2, (1250, 820), rect, 1.0, true), None);

        // Moved after throttle -> emits
        assert_eq!(
            filter.evaluate(t1, (1250, 820), rect, 1.0, true),
            Some((250.0, -80.0))
        );
    }

    #[test]
    fn cursor_tracker_scales_for_high_dpi() {
        let mut filter = CursorTrackerFilter::new();
        let rect = PhysicalRect::new(0, 1000, 960, 1320); // 480x160 logical at 2.0x DPI
        let t0 = Instant::now();
        assert_eq!(
            filter.evaluate(t0, (480, 800), rect, 2.0, true),
            Some((240.0, -100.0))
        );
    }
}
