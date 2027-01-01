use crate::traits::{DisplayProbe, MonitorInfo, PhysicalRect, TaskbarEdge, TaskbarInfo};

/// Pure helper checking whether an auto-hide taskbar rectangle is currently expanded on `monitor_bounds`.
pub fn is_auto_hide_taskbar_visible(
    edge: TaskbarEdge,
    tray: PhysicalRect,
    monitor: PhysicalRect,
) -> bool {
    const PEEK_THRESHOLD_PX: i32 = 10;
    match edge {
        TaskbarEdge::Bottom | TaskbarEdge::Unknown => {
            tray.height() > PEEK_THRESHOLD_PX && tray.top < monitor.bottom - PEEK_THRESHOLD_PX
        }
        TaskbarEdge::Top => {
            tray.height() > PEEK_THRESHOLD_PX && tray.bottom > monitor.top + PEEK_THRESHOLD_PX
        }
        TaskbarEdge::Left => {
            tray.width() > PEEK_THRESHOLD_PX && tray.right > monitor.left + PEEK_THRESHOLD_PX
        }
        TaskbarEdge::Right => {
            tray.width() > PEEK_THRESHOLD_PX && tray.left < monitor.right - PEEK_THRESHOLD_PX
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Win32DisplayProbe;

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Shell::{
        SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETSTATE,
        ABM_GETTASKBARPOS, ABS_AUTOHIDE, APPBARDATA,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, FindWindowW, GetWindowLongW, GetWindowRect, IsWindowVisible,
        SetWindowLongW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST, MONITORINFOF_PRIMARY,
        SWP_NOACTIVATE, SWP_NOOWNERZORDER, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    use super::is_auto_hide_taskbar_visible;
    use crate::traits::{MonitorInfo, PhysicalRect, TaskbarEdge, TaskbarInfo};

    fn wide_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    unsafe extern "system" fn enum_monitor_proc(
        hmonitor: HMONITOR,
        _hdc: HDC,
        _lprect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let list = &mut *(lparam.0 as *mut Vec<MonitorInfo>);

        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmonitor, &mut info.monitorInfo as *mut _).as_bool() {
            let mut dpi_x: u32 = 96;
            let mut dpi_y: u32 = 96;
            let dpi_scale = if GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y)
                .is_ok()
                && dpi_x > 0
            {
                (dpi_x as f64) / 96.0
            } else {
                1.0
            };

            let rc = info.monitorInfo.rcMonitor;
            let wa = info.monitorInfo.rcWork;
            let id = wide_to_string(&info.szDevice);
            let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;

            list.push(MonitorInfo {
                id,
                is_primary,
                bounds: PhysicalRect::new(rc.left, rc.top, rc.right, rc.bottom),
                work_area: PhysicalRect::new(wa.left, wa.top, wa.right, wa.bottom),
                dpi_scale,
            });
        }

        BOOL(1)
    }

    pub fn enumerate_monitors() -> Vec<MonitorInfo> {
        let mut monitors = Vec::new();
        unsafe {
            let _ = EnumDisplayMonitors(
                HDC::default(),
                None,
                Some(enum_monitor_proc),
                LPARAM(&mut monitors as *mut Vec<MonitorInfo> as isize),
            );
        }
        monitors
    }

    unsafe fn find_taskbar_rect_for_monitor(monitor: &MonitorInfo) -> Option<PhysicalRect> {
        let to_phys = |r: RECT| PhysicalRect::new(r.left, r.top, r.right, r.bottom);
        let overlaps_monitor = |r: PhysicalRect| {
            const MARGIN: i32 = 16;
            r.right > monitor.bounds.left - MARGIN
                && r.left < monitor.bounds.right + MARGIN
                && r.bottom > monitor.bounds.top - MARGIN
                && r.top < monitor.bounds.bottom + MARGIN
        };

        if monitor.is_primary {
            let tray_class: Vec<u16> = "Shell_TrayWnd\0".encode_utf16().collect();
            let hwnd = FindWindowW(PCWSTR(tray_class.as_ptr()), PCWSTR::null())
                .unwrap_or(HWND(std::ptr::null_mut()));
            if !hwnd.0.is_null() && IsWindowVisible(hwnd).as_bool() {
                let mut r = RECT::default();
                if GetWindowRect(hwnd, &mut r).is_ok() {
                    return Some(to_phys(r));
                }
            }
            return None;
        }

        let sec_class: Vec<u16> = "Shell_SecondaryTrayWnd\0".encode_utf16().collect();
        let mut prev = HWND(std::ptr::null_mut());
        for _ in 0..32 {
            let Ok(hwnd) = FindWindowExW(
                HWND(std::ptr::null_mut()),
                prev,
                PCWSTR(sec_class.as_ptr()),
                PCWSTR::null(),
            ) else {
                break;
            };
            if hwnd.0.is_null() {
                break;
            }
            prev = hwnd;
            if !IsWindowVisible(hwnd).as_bool() {
                continue;
            }
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_ok() {
                let phys = to_phys(r);
                if overlaps_monitor(phys) {
                    return Some(phys);
                }
            }
        }
        None
    }

    pub fn query_taskbar_state(monitor: &MonitorInfo) -> TaskbarInfo {
        unsafe {
            let mut state_data = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                ..Default::default()
            };
            let state = SHAppBarMessage(ABM_GETSTATE, &mut state_data);
            let auto_hide = (state & (ABS_AUTOHIDE as usize)) != 0;

            let mut pos_data = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                ..Default::default()
            };
            let has_pos = SHAppBarMessage(ABM_GETTASKBARPOS, &mut pos_data) != 0;

            let (edge, rect) = if has_pos {
                let edge = match pos_data.uEdge {
                    ABE_BOTTOM => TaskbarEdge::Bottom,
                    ABE_TOP => TaskbarEdge::Top,
                    ABE_LEFT => TaskbarEdge::Left,
                    ABE_RIGHT => TaskbarEdge::Right,
                    _ => TaskbarEdge::Unknown,
                };
                let r = pos_data.rc;
                // For secondary monitors, synthesize bottom taskbar strip from work_area if
                // the primary taskbar rect falls outside this monitor's bounds.
                let on_this_monitor = r.left >= monitor.bounds.left - 4
                    && r.right <= monitor.bounds.right + 4
                    && r.top >= monitor.bounds.top - 4
                    && r.bottom <= monitor.bounds.bottom + 4;
                if on_this_monitor {
                    (edge, PhysicalRect::new(r.left, r.top, r.right, r.bottom))
                } else if monitor.work_area.bottom < monitor.bounds.bottom {
                    (
                        TaskbarEdge::Bottom,
                        PhysicalRect::new(
                            monitor.bounds.left,
                            monitor.work_area.bottom,
                            monitor.bounds.right,
                            monitor.bounds.bottom,
                        ),
                    )
                } else {
                    (TaskbarEdge::Unknown, monitor.work_area)
                }
            } else {
                (TaskbarEdge::Unknown, monitor.work_area)
            };

            let visible = if auto_hide {
                find_taskbar_rect_for_monitor(monitor)
                    .map(|tray_rect| is_auto_hide_taskbar_visible(edge, tray_rect, monitor.bounds))
                    .unwrap_or(false)
            } else {
                true
            };

            TaskbarInfo {
                edge,
                rect,
                auto_hide,
                visible,
            }
        }
    }

    pub fn apply_overlay_ex_styles(hwnd_raw: isize) {
        let hwnd = HWND(hwnd_raw as *mut c_void);
        unsafe {
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let target = ex_style
                | (WS_EX_TOOLWINDOW.0 as i32)
                | (WS_EX_NOACTIVATE.0 as i32)
                | (WS_EX_TRANSPARENT.0 as i32);
            let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, target);
        }
    }

    pub fn set_click_through(hwnd_raw: isize, click_through: bool) {
        let hwnd = HWND(hwnd_raw as *mut c_void);
        unsafe {
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let next = if click_through {
                ex_style | (WS_EX_TRANSPARENT.0 as i32)
            } else {
                ex_style & !(WS_EX_TRANSPARENT.0 as i32)
            };
            if next != ex_style {
                let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, next);
            }
        }
    }

    pub fn query_shell_tray_hwnd() -> Option<isize> {
        let tray_class: Vec<u16> = "Shell_TrayWnd\0".encode_utf16().collect();
        let hwnd = unsafe {
            FindWindowW(PCWSTR(tray_class.as_ptr()), PCWSTR::null())
                .unwrap_or(HWND(std::ptr::null_mut()))
        };
        if hwnd.0.is_null() {
            None
        } else {
            Some(hwnd.0 as isize)
        }
    }

    pub fn position_overlay_window(hwnd_raw: isize, rect: PhysicalRect) {
        let hwnd = HWND(hwnd_raw as *mut c_void);
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                rect.left,
                rect.top,
                rect.width().max(1),
                rect.height().max(1),
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}

impl DisplayProbe for Win32DisplayProbe {
    fn monitors(&self) -> Vec<MonitorInfo> {
        #[cfg(windows)]
        {
            imp::enumerate_monitors()
        }
        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }

    fn taskbar_state(&self, monitor: &MonitorInfo) -> TaskbarInfo {
        #[cfg(windows)]
        {
            imp::query_taskbar_state(monitor)
        }
        #[cfg(not(windows))]
        {
            let _ = monitor;
            TaskbarInfo {
                edge: crate::traits::TaskbarEdge::Unknown,
                rect: PhysicalRect::new(0, 0, 0, 0),
                auto_hide: false,
                visible: true,
            }
        }
    }
}

pub fn apply_overlay_ex_styles(hwnd_raw: isize) {
    #[cfg(windows)]
    imp::apply_overlay_ex_styles(hwnd_raw);
    #[cfg(not(windows))]
    let _ = hwnd_raw;
}

pub fn set_click_through(hwnd_raw: isize, click_through: bool) {
    #[cfg(windows)]
    imp::set_click_through(hwnd_raw, click_through);
    #[cfg(not(windows))]
    let _ = (hwnd_raw, click_through);
}

pub fn position_overlay_window(hwnd_raw: isize, rect: PhysicalRect) {
    #[cfg(windows)]
    imp::position_overlay_window(hwnd_raw, rect);
    #[cfg(not(windows))]
    let _ = (hwnd_raw, rect);
}

pub fn query_shell_tray_hwnd() -> Option<isize> {
    #[cfg(windows)]
    {
        imp::query_shell_tray_hwnd()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

const DISPLAY_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);

/// Recomputes Overlay placement/visibility and re-anchors the window on geometry, DPI,
/// or Explorer-restart (`Shell_TrayWnd` HWND) changes.
pub fn sync_overlay_placement_and_visibility(
    app: &tauri::AppHandle,
    window: &tauri::WebviewWindow,
    overlay_hwnd: isize,
    display_probe: &dyn DisplayProbe,
    fullscreen_probe: &dyn crate::traits::FullscreenProbe,
    initial_setup: bool,
) {
    use tauri::Manager;

    use crate::ipc::events::{emit_overlay_visibility, emit_rpg_snapshot};
    use crate::platform::geometry::{
        compute_overlay_placement, select_target_monitor, OverlayVisibilityReason,
    };
    use crate::state::AppState;

    let state = app.state::<AppState>();
    let settings = state.current_settings();
    let user_hidden = state
        .overlay
        .read()
        .map(|o| o.user_hidden)
        .unwrap_or(false);

    let monitors = display_probe.monitors();
    let Some(monitor) = select_target_monitor(&monitors, settings.taskbar.monitor_id.as_deref())
    else {
        return;
    };

    let taskbar = display_probe.taskbar_state(monitor);
    let mut placement = compute_overlay_placement(monitor, &taskbar, &settings.taskbar);

    if user_hidden {
        placement.visible = false;
        placement.hide_reason = Some(OverlayVisibilityReason::TrayHidden);
    } else if placement.visible
        && settings.general.hide_during_fullscreen
        && fullscreen_probe.is_fullscreen_on_monitor(monitor)
    {
        placement.visible = false;
        placement.hide_reason = Some(OverlayVisibilityReason::Fullscreen);
    }

    let current_tray_hwnd = query_shell_tray_hwnd();

    let (reanchor_needed, visibility_changed, next_visible, next_reason) = {
        let Ok(mut overlay) = state.overlay.write() else {
            return;
        };

        let geom_changed = overlay
            .placement
            .as_ref()
            .map(|prev| prev.rect != placement.rect || prev.dpi_scale != placement.dpi_scale)
            .unwrap_or(true);
        let explorer_restarted = current_tray_hwnd.is_some()
            && overlay.last_taskbar_hwnd.is_some()
            && overlay.last_taskbar_hwnd != current_tray_hwnd;
        if current_tray_hwnd.is_some() {
            overlay.last_taskbar_hwnd = current_tray_hwnd;
        }

        let vis_changed = initial_setup || overlay.visible != placement.visible;

        overlay.set_placement(placement.clone());
        overlay.visible = placement.visible;
        overlay.hide_reason = placement.hide_reason;

        (
            geom_changed || explorer_restarted,
            vis_changed,
            placement.visible,
            placement
                .hide_reason
                .unwrap_or(OverlayVisibilityReason::Visible)
                .as_str()
                .to_string(),
        )
    };

    if reanchor_needed {
        position_overlay_window(overlay_hwnd, placement.rect);
    }

    if visibility_changed {
        if next_visible {
            let _ = window.show();
        } else {
            let _ = window.hide();
        }
        emit_overlay_visibility(app, next_visible, next_reason);

        // On visibility resume (false -> true) in Idle RPG Mode, emit a fresh authoritative snapshot
        // so the frontend snaps cleanly without replaying hidden ticks.
        if next_visible && !initial_setup && settings.rpg.rpg_active {
            if let Some(snap) = state.sim.snapshot_rpg() {
                emit_rpg_snapshot(app, snap);
            }
        }
    }
}

/// Spawns the display topology, Explorer-restart, and fullscreen-suppression polling loop.
pub fn spawn_display_and_visibility_loop(app: tauri::AppHandle, overlay_hwnd: isize) {
    use tauri::Manager;

    use crate::platform::display_events::spawn_display_event_listener;
    use crate::platform::fullscreen::Win32FullscreenProbe;
    use crate::state::AppState;

    let state = app.state::<AppState>();
    let shutdown = state.shutdown.clone();
    let display_notify = spawn_display_event_listener(shutdown.clone());
    let mut settings_rx = state.settings_tx.subscribe();

    tauri::async_runtime::spawn(async move {
        let display_probe = Win32DisplayProbe;
        let fullscreen_probe = Win32FullscreenProbe::new(overlay_hwnd);
        let mut ticker = tokio::time::interval(DISPLAY_POLL_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = display_notify.notified() => {},
                _ = ticker.tick() => {},
                changed = settings_rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                }
            }

            let app_for_main = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(window) = app_for_main.get_webview_window("overlay") {
                    sync_overlay_placement_and_visibility(
                        &app_for_main,
                        &window,
                        overlay_hwnd,
                        &display_probe,
                        &fullscreen_probe,
                        false,
                    );
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_hide_visibility_checks_each_taskbar_edge_against_monitor_bounds() {
        let mon = PhysicalRect::new(0, 0, 1920, 1080);

        // Bottom: retracted (top at 1078) vs expanded (top at 1040)
        assert!(!is_auto_hide_taskbar_visible(
            TaskbarEdge::Bottom,
            PhysicalRect::new(0, 1078, 1920, 1118),
            mon
        ));
        assert!(is_auto_hide_taskbar_visible(
            TaskbarEdge::Bottom,
            PhysicalRect::new(0, 1040, 1920, 1080),
            mon
        ));

        // Top: retracted (bottom at 2) vs expanded (bottom at 40)
        assert!(!is_auto_hide_taskbar_visible(
            TaskbarEdge::Top,
            PhysicalRect::new(0, -38, 1920, 2),
            mon
        ));
        assert!(is_auto_hide_taskbar_visible(
            TaskbarEdge::Top,
            PhysicalRect::new(0, 0, 1920, 40),
            mon
        ));

        // Left & Right edges
        assert!(!is_auto_hide_taskbar_visible(
            TaskbarEdge::Left,
            PhysicalRect::new(-78, 0, 2, 1080),
            mon
        ));
        assert!(is_auto_hide_taskbar_visible(
            TaskbarEdge::Left,
            PhysicalRect::new(0, 0, 80, 1080),
            mon
        ));
        assert!(!is_auto_hide_taskbar_visible(
            TaskbarEdge::Right,
            PhysicalRect::new(1918, 0, 1998, 1080),
            mon
        ));
        assert!(is_auto_hide_taskbar_visible(
            TaskbarEdge::Right,
            PhysicalRect::new(1840, 0, 1920, 1080),
            mon
        ));
    }
}
