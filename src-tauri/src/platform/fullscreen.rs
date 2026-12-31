use crate::traits::{FullscreenProbe, MonitorInfo};

/// Thin Win32 fullscreen detector combining `SHQueryUserNotificationState`
/// with a foreground window bounds check against the target monitor.
#[derive(Debug, Clone, Copy)]
pub struct Win32FullscreenProbe {
    overlay_hwnd: isize,
}

impl Win32FullscreenProbe {
    pub const fn new(overlay_hwnd: isize) -> Self {
        Self { overlay_hwnd }
    }
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowRect, IsWindowVisible,
    };

    use crate::traits::MonitorInfo;

    const SHELL_WINDOW_CLASSES: &[&str] = &[
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "Windows.UI.Core.CoreWindow",
    ];

    fn window_class_name(hwnd: HWND) -> String {
        let mut buf = [0u16; 128];
        let len = unsafe { GetClassNameW(hwnd, &mut buf) };
        if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }

    pub fn is_fullscreen_on_monitor(overlay_hwnd: isize, monitor: &MonitorInfo) -> bool {
        unsafe {
            if let Ok(state) = SHQueryUserNotificationState() {
                if state == QUNS_BUSY || state == QUNS_RUNNING_D3D_FULL_SCREEN {
                    return true;
                }
            }

            let fg = GetForegroundWindow();
            if fg.0.is_null() || (fg.0 as isize) == overlay_hwnd {
                return false;
            }
            if !IsWindowVisible(fg).as_bool() {
                return false;
            }

            let class_name = window_class_name(fg);
            if SHELL_WINDOW_CLASSES.iter().any(|&c| c == class_name) {
                return false;
            }

            let mut rect = RECT::default();
            if GetWindowRect(fg, &mut rect).is_err() {
                return false;
            }

            let b = monitor.bounds;
            rect.left <= b.left
                && rect.top <= b.top
                && rect.right >= b.right
                && rect.bottom >= b.bottom
        }
    }
}

impl FullscreenProbe for Win32FullscreenProbe {
    fn is_fullscreen_on_monitor(&self, monitor: &MonitorInfo) -> bool {
        #[cfg(windows)]
        {
            imp::is_fullscreen_on_monitor(self.overlay_hwnd, monitor)
        }
        #[cfg(not(windows))]
        {
            let _ = (self.overlay_hwnd, monitor);
            false
        }
    }
}
