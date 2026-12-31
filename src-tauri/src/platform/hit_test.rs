use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::platform::geometry::HitTestState;
use crate::platform::taskbar::set_click_through;
use crate::state::AppState;
use crate::traits::CursorProbe;

/// 25 Hz cursor polling interval (40 ms), within the locked 20–30 Hz contract (ADR-0002).
const POLL_INTERVAL: Duration = Duration::from_millis(40);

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

/// Spawns the 25 Hz cursor-polling loop toggling `WS_EX_TRANSPARENT` on the Overlay window.
pub fn spawn_hit_test_poller(app: AppHandle, overlay_hwnd: isize) {
    let shutdown = app.state::<AppState>().shutdown.clone();

    tauri::async_runtime::spawn(async move {
        let cursor_probe = Win32CursorProbe;
        let mut ticker = tokio::time::interval(POLL_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut hit_state = HitTestState::new();
        let mut last_interactive = false;

        loop {
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = ticker.tick() => {
                    let Some((cx, cy)) = cursor_probe.cursor_pos() else {
                        continue;
                    };

                    let (rects, dpi_scale, visible) = {
                        let state = app.state::<AppState>();
                        let guard = match state.overlay.read() {
                            Ok(g) => g,
                            Err(_) => continue,
                        };
                        let dpi = guard
                            .placement
                            .as_ref()
                            .map(|p| p.dpi_scale)
                            .unwrap_or(1.0);
                        (guard.physical_hit_rects.clone(), dpi, guard.visible)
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
                }
            }
        }
    });
}
