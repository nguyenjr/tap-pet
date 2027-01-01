use std::sync::Arc;

use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// Returns `true` if a Win32 window message indicates display topology, DPI, or Explorer
/// taskbar changes that require re-anchoring the Overlay.
pub fn is_display_reanchor_message(msg: u32, taskbar_created_msg: u32) -> bool {
    const WM_DISPLAYCHANGE_CODE: u32 = 0x007E;
    const WM_DPICHANGED_CODE: u32 = 0x02E0;

    msg == WM_DISPLAYCHANGE_CODE
        || msg == WM_DPICHANGED_CODE
        || (taskbar_created_msg != 0 && msg == taskbar_created_msg)
}

/// Spawns a dedicated lightweight OS thread hosting a hidden top-level `WS_EX_TOOLWINDOW`
/// to receive Windows broadcast messages (`TaskbarCreated`, `WM_DISPLAYCHANGE`, `WM_DPICHANGED`).
///
/// Top-level (rather than `HWND_MESSAGE`) is required because Windows only delivers
/// `TaskbarCreated` and `WM_DISPLAYCHANGE` broadcasts to top-level windows.
/// Shuts down cleanly via `PostMessageW(WM_CLOSE)` when `shutdown` is cancelled, using an
/// atomic HWND slot + post-create cancellation check so shutdown never races window creation.
pub fn spawn_display_event_listener(shutdown: CancellationToken) -> Arc<Notify> {
    let notify = Arc::new(Notify::new());

    #[cfg(windows)]
    {
        use std::sync::atomic::{AtomicIsize, Ordering};

        let notify_for_thread = Arc::clone(&notify);
        let hwnd_slot = Arc::new(AtomicIsize::new(0));
        let hwnd_for_thread = Arc::clone(&hwnd_slot);
        let shutdown_for_thread = shutdown.clone();
        let shutdown_for_closer = shutdown;

        std::thread::Builder::new()
            .name("tappet-display-events".to_string())
            .spawn(move || {
                imp::run_display_event_loop(
                    notify_for_thread,
                    hwnd_for_thread,
                    shutdown_for_thread,
                );
            })
            .ok();

        tauri::async_runtime::spawn(async move {
            shutdown_for_closer.cancelled().await;
            let hwnd_raw = hwnd_slot.load(Ordering::Acquire);
            imp::close_listener_window(hwnd_raw);
        });
    }

    #[cfg(not(windows))]
    {
        let _ = shutdown;
    }

    notify
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
    use std::sync::Arc;

    use tokio::sync::Notify;
    use tokio_util::sync::CancellationToken;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        GetWindowLongPtrW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
        SetWindowLongPtrW, TranslateMessage, GWLP_USERDATA, MSG, WM_CLOSE, WM_DESTROY,
        WM_NCDESTROY, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    use super::is_display_reanchor_message;

    static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

    unsafe extern "system" fn display_event_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let taskbar_msg = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
        if is_display_reanchor_message(msg, taskbar_msg) {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Notify;
            if !ptr.is_null() {
                (*ptr).notify_one();
            }
            return LRESULT(0);
        }

        match msg {
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_NCDESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Notify;
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Arc::from_raw(ptr));
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn run_display_event_loop(
        notify: Arc<Notify>,
        hwnd_slot: Arc<AtomicIsize>,
        shutdown: CancellationToken,
    ) {
        unsafe {
            let taskbar_str: Vec<u16> = "TaskbarCreated\0".encode_utf16().collect();
            let registered = RegisterWindowMessageW(PCWSTR(taskbar_str.as_ptr()));
            TASKBAR_CREATED_MSG.store(registered, Ordering::Relaxed);

            let hinstance = GetModuleHandleW(None).unwrap_or_default();
            let class_name: Vec<u16> = "TapPetDisplayEventWindow\0".encode_utf16().collect();

            let wc = WNDCLASSW {
                lpfnWndProc: Some(display_event_wndproc),
                hInstance: hinstance.into(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = match CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(class_name.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                hinstance,
                None,
            ) {
                Ok(h) => h,
                Err(err) => {
                    tracing::warn!(%err, "Failed to create Win32 display event listener window");
                    return;
                }
            };

            let raw_notify = Arc::into_raw(notify);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_notify as isize);
            hwnd_slot.store(hwnd.0 as isize, Ordering::Release);

            // If shutdown cancelled while the window was being created, tear down immediately.
            if shutdown.is_cancelled() {
                hwnd_slot.store(0, Ordering::Release);
                let _ = DestroyWindow(hwnd);
                return;
            }

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            hwnd_slot.store(0, Ordering::Release);
        }
    }

    pub fn close_listener_window(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut c_void),
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_display_dpi_and_taskbar_created_messages() {
        const TASKBAR_MSG: u32 = 0xC123;
        assert!(is_display_reanchor_message(0x007E, TASKBAR_MSG)); // WM_DISPLAYCHANGE
        assert!(is_display_reanchor_message(0x02E0, TASKBAR_MSG)); // WM_DPICHANGED
        assert!(is_display_reanchor_message(TASKBAR_MSG, TASKBAR_MSG)); // TaskbarCreated
        assert!(!is_display_reanchor_message(0x001A, TASKBAR_MSG)); // WM_SETTINGCHANGE excluded
        assert!(!is_display_reanchor_message(0x000F, TASKBAR_MSG)); // WM_PAINT
        assert!(!is_display_reanchor_message(0, 0));
    }

    #[tokio::test]
    async fn notify_wakes_waiter_immediately() {
        let notify = Arc::new(Notify::new());
        let waiter = Arc::clone(&notify);
        let handle = tokio::spawn(async move {
            waiter.notified().await;
            true
        });
        tokio::task::yield_now().await;
        notify.notify_one();
        assert!(handle.await.unwrap());
    }
}
