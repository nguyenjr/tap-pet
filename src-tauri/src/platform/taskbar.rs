use crate::traits::{DisplayProbe, IdleProbe, MonitorInfo, PhysicalRect, TaskbarInfo};

#[derive(Debug, Default, Clone, Copy)]
pub struct Win32DisplayProbe;

#[derive(Debug, Default, Clone, Copy)]
pub struct Win32IdleProbe;

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    use windows::Win32::UI::Shell::{
        SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETSTATE,
        ABM_GETTASKBARPOS, ABS_AUTOHIDE, APPBARDATA,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowLongW, GetWindowRect, IsWindowVisible, SetWindowLongW, SetWindowPos,
        GWL_EXSTYLE, HWND_TOPMOST, MONITORINFOF_PRIMARY, SWP_NOACTIVATE, SWP_NOOWNERZORDER,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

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
                let tray_class: Vec<u16> = "Shell_TrayWnd\0".encode_utf16().collect();
                let tray_hwnd = FindWindowW(PCWSTR(tray_class.as_ptr()), PCWSTR::null())
                    .unwrap_or(HWND(std::ptr::null_mut()));
                if !tray_hwnd.0.is_null() && IsWindowVisible(tray_hwnd).as_bool() {
                    let mut tray_rect = RECT::default();
                    if GetWindowRect(tray_hwnd, &mut tray_rect).is_ok() {
                        // When auto-hidden at bottom, the taskbar slides down so only ~2px peeks.
                        (tray_rect.bottom - tray_rect.top) > 10
                            && tray_rect.top < monitor.bounds.bottom - 10
                    } else {
                        false
                    }
                } else {
                    false
                }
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

    pub fn query_idle_ms() -> u64 {
        unsafe {
            let mut lii = LASTINPUTINFO {
                cbSize: size_of::<LASTINPUTINFO>() as u32,
                dwTime: 0,
            };
            if GetLastInputInfo(&mut lii).as_bool() {
                let now = GetTickCount();
                now.wrapping_sub(lii.dwTime) as u64
            } else {
                0
            }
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

impl IdleProbe for Win32IdleProbe {
    fn idle_ms(&self) -> u64 {
        #[cfg(windows)]
        {
            imp::query_idle_ms()
        }
        #[cfg(not(windows))]
        {
            0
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
