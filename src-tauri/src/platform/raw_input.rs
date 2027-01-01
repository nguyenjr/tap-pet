use std::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::settings::InputTrackingSettings;
use crate::traits::IdleProbe;

pub const DEFAULT_BUCKET_INTERVAL_SECS: i64 = 60;
const RATE_LIMIT_WINDOW_MS: i64 = 1_000;

/// Pure configuration snapshot for input classification and rate limiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputConfig {
    pub enabled: bool,
    pub count_keystrokes: bool,
    pub count_mouse_clicks: bool,
    pub ignore_key_repeat: bool,
    pub max_inputs_per_sec: u32,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            count_keystrokes: true,
            count_mouse_clicks: true,
            ignore_key_repeat: true,
            max_inputs_per_sec: 15,
        }
    }
}

impl From<&InputTrackingSettings> for InputConfig {
    fn from(settings: &InputTrackingSettings) -> Self {
        Self {
            enabled: settings.enabled,
            count_keystrokes: settings.count_keystrokes,
            count_mouse_clicks: settings.count_mouse_clicks,
            ignore_key_repeat: settings.ignore_key_repeat,
            max_inputs_per_sec: settings.max_inputs_per_sec.max(1),
        }
    }
}

/// Transient decoded Raw Input signal.
///
/// Key identifiers are used strictly inside `InputRateLimiter` for zero-allocation
/// auto-repeat filtering and are discarded immediately—never stored, returned, or logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawInputEvent {
    KeyDown { key_id: u16 },
    KeyUp { key_id: u16 },
    MouseClick { count: u32 },
}

/// Accepted, rate-limited input counts produced by `InputRateLimiter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CountedInput {
    pub keys: u32,
    pub clicks: u32,
}

impl CountedInput {
    pub const ZERO: Self = Self { keys: 0, clicks: 0 };

    pub const fn is_empty(&self) -> bool {
        self.keys == 0 && self.clicks == 0
    }
}

/// Pure, zero-allocation input classifier and combined per-second rate limiter.
///
/// Designed to run directly inside the `WM_INPUT` callback on the dedicated Raw Input thread
/// with zero heap allocations and zero locks.
#[derive(Debug, Clone)]
pub struct InputRateLimiter {
    /// Fixed 256-bit stack bitset tracking currently held virtual keys (0..=255)
    /// solely to filter OS auto-repeat events.
    pressed_keys: [u64; 4],
    window_start_ms: Option<i64>,
    window_count: u32,
    was_enabled: bool,
}

impl Default for InputRateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl InputRateLimiter {
    pub const fn new() -> Self {
        Self {
            pressed_keys: [0; 4],
            window_start_ms: None,
            window_count: 0,
            was_enabled: true,
        }
    }

    pub fn clear_pressed_keys(&mut self) {
        self.pressed_keys = [0; 4];
    }

    fn key_bit_index(key_id: u16) -> (usize, u64) {
        let idx = (key_id & 0xFF) as usize;
        (idx >> 6, 1u64 << (idx & 63))
    }

    fn reset_window_if_elapsed(&mut self, now_ms: i64) {
        match self.window_start_ms {
            Some(start) if now_ms >= start && now_ms - start < RATE_LIMIT_WINDOW_MS => {}
            _ => {
                self.window_start_ms = Some(now_ms);
                self.window_count = 0;
            }
        }
    }

    /// Classifies a single transient `RawInputEvent` against `config` and the combined
    /// `max_inputs_per_sec` budget for the current 1-second window.
    pub fn process(
        &mut self,
        event: RawInputEvent,
        now_ms: i64,
        config: InputConfig,
    ) -> CountedInput {
        if !config.enabled {
            if self.was_enabled {
                self.clear_pressed_keys();
                self.was_enabled = false;
            }
            return CountedInput::ZERO;
        }
        self.was_enabled = true;

        match event {
            RawInputEvent::KeyUp { key_id } => {
                let (word, mask) = Self::key_bit_index(key_id);
                self.pressed_keys[word] &= !mask;
                CountedInput::ZERO
            }
            RawInputEvent::KeyDown { key_id } => {
                let (word, mask) = Self::key_bit_index(key_id);
                let already_down = (self.pressed_keys[word] & mask) != 0;
                self.pressed_keys[word] |= mask;

                if !config.count_keystrokes {
                    return CountedInput::ZERO;
                }
                if config.ignore_key_repeat && already_down {
                    return CountedInput::ZERO;
                }

                self.reset_window_if_elapsed(now_ms);
                let cap = config.max_inputs_per_sec.max(1);
                if self.window_count < cap {
                    self.window_count += 1;
                    CountedInput { keys: 1, clicks: 0 }
                } else {
                    CountedInput::ZERO
                }
            }
            RawInputEvent::MouseClick { count } => {
                if !config.count_mouse_clicks || count == 0 {
                    return CountedInput::ZERO;
                }

                self.reset_window_if_elapsed(now_ms);
                let cap = config.max_inputs_per_sec.max(1);
                let remaining = cap.saturating_sub(self.window_count);
                let accepted = count.min(remaining);
                self.window_count += accepted;
                CountedInput {
                    keys: 0,
                    clicks: accepted,
                }
            }
        }
    }
}

/// Aligns a Unix timestamp (seconds) down to the start of its Input Bucket interval.
pub fn align_bucket_start(ts_secs: i64, bucket_interval_secs: i64) -> i64 {
    let interval = if bucket_interval_secs > 0 {
        bucket_interval_secs
    } else {
        DEFAULT_BUCKET_INTERVAL_SECS
    };
    ts_secs.div_euclid(interval) * interval
}

/// A single mode-tagged Input Bucket payload ready to be upserted into SQLite `input_buckets`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputBucketFlush {
    pub bucket_start: i64,
    pub rpg_active: bool,
    pub keys: u32,
    pub clicks: u32,
}

/// Pure coordinator that attributes drained counts to `(bucket_start, rpg_active)` so
/// mid-minute Companion Mode <-> Idle RPG Mode toggles split cleanly across composite PKs.
#[derive(Debug, Clone)]
pub struct InputBucketPlanner {
    current_rpg_active: bool,
    bucket_interval_secs: i64,
}

impl InputBucketPlanner {
    pub const fn new(initial_rpg_active: bool, bucket_interval_secs: i64) -> Self {
        Self {
            current_rpg_active: initial_rpg_active,
            bucket_interval_secs: if bucket_interval_secs > 0 {
                bucket_interval_secs
            } else {
                DEFAULT_BUCKET_INTERVAL_SECS
            },
        }
    }

    pub const fn current_rpg_active(&self) -> bool {
        self.current_rpg_active
    }

    /// Produces a flush payload for periodic ticks using the current mode.
    pub fn plan_periodic_flush(
        &self,
        now_secs: i64,
        drained_keys: u32,
        drained_clicks: u32,
    ) -> Option<InputBucketFlush> {
        if drained_keys == 0 && drained_clicks == 0 {
            return None;
        }
        Some(InputBucketFlush {
            bucket_start: align_bucket_start(now_secs, self.bucket_interval_secs),
            rpg_active: self.current_rpg_active,
            keys: drained_keys,
            clicks: drained_clicks,
        })
    }

    /// Handles a mode toggle by attributing any pending counts to the *previous* mode
    /// before switching `current_rpg_active` to `new_rpg_active`.
    pub fn plan_mode_change(
        &mut self,
        now_secs: i64,
        new_rpg_active: bool,
        drained_keys: u32,
        drained_clicks: u32,
    ) -> Option<InputBucketFlush> {
        let prev_mode = self.current_rpg_active;
        self.current_rpg_active = new_rpg_active;
        if drained_keys == 0 && drained_clicks == 0 {
            return None;
        }
        Some(InputBucketFlush {
            bucket_start: align_bucket_start(now_secs, self.bucket_interval_secs),
            rpg_active: prev_mode,
            keys: drained_keys,
            clicks: drained_clicks,
        })
    }
}

/// Lock-free atomic bridge shared between the `WM_INPUT` OS thread, the periodic SQLite
/// flusher, the `input:pulse` emitter, and typing-pause idle probes.
pub struct InputCounters {
    pending_keys: AtomicU32,
    pending_clicks: AtomicU32,
    pulse_keys: AtomicU32,
    pulse_clicks: AtomicU32,
    last_input_ms: AtomicI64,
    enabled: AtomicBool,
    count_keystrokes: AtomicBool,
    count_mouse_clicks: AtomicBool,
    ignore_key_repeat: AtomicBool,
    max_inputs_per_sec: AtomicU32,
}

impl InputCounters {
    pub fn new(settings: &InputTrackingSettings) -> Self {
        Self {
            pending_keys: AtomicU32::new(0),
            pending_clicks: AtomicU32::new(0),
            pulse_keys: AtomicU32::new(0),
            pulse_clicks: AtomicU32::new(0),
            last_input_ms: AtomicI64::new(0),
            enabled: AtomicBool::new(settings.enabled),
            count_keystrokes: AtomicBool::new(settings.count_keystrokes),
            count_mouse_clicks: AtomicBool::new(settings.count_mouse_clicks),
            ignore_key_repeat: AtomicBool::new(settings.ignore_key_repeat),
            max_inputs_per_sec: AtomicU32::new(settings.max_inputs_per_sec.max(1)),
        }
    }

    pub fn sync_from_settings(&self, settings: &InputTrackingSettings) {
        self.enabled.store(settings.enabled, Ordering::Relaxed);
        self.count_keystrokes
            .store(settings.count_keystrokes, Ordering::Relaxed);
        self.count_mouse_clicks
            .store(settings.count_mouse_clicks, Ordering::Relaxed);
        self.ignore_key_repeat
            .store(settings.ignore_key_repeat, Ordering::Relaxed);
        self.max_inputs_per_sec
            .store(settings.max_inputs_per_sec.max(1), Ordering::Relaxed);
    }

    pub fn read_config(&self) -> InputConfig {
        InputConfig {
            enabled: self.enabled.load(Ordering::Relaxed),
            count_keystrokes: self.count_keystrokes.load(Ordering::Relaxed),
            count_mouse_clicks: self.count_mouse_clicks.load(Ordering::Relaxed),
            ignore_key_repeat: self.ignore_key_repeat.load(Ordering::Relaxed),
            max_inputs_per_sec: self.max_inputs_per_sec.load(Ordering::Relaxed).max(1),
        }
    }

    /// Records rate-limited counts into lock-free atomics (zero allocations, zero locks).
    pub fn record_counted(&self, counted: CountedInput, now_ms: i64) {
        if counted.keys > 0 {
            self.pending_keys.fetch_add(counted.keys, Ordering::Relaxed);
            self.pulse_keys.fetch_add(counted.keys, Ordering::Relaxed);
        }
        if counted.clicks > 0 {
            self.pending_clicks
                .fetch_add(counted.clicks, Ordering::Relaxed);
            self.pulse_clicks
                .fetch_add(counted.clicks, Ordering::Relaxed);
        }
        if !counted.is_empty() {
            self.last_input_ms.store(now_ms, Ordering::Relaxed);
        }
    }

    /// Updates `last_input_ms` even when an input was rate-limited, keeping typing-pause accurate.
    pub fn touch_last_input(&self, now_ms: i64) {
        self.last_input_ms.store(now_ms, Ordering::Relaxed);
    }

    /// Atomically drains pending counts destined for SQLite `input_buckets`.
    pub fn drain_pending(&self) -> (u32, u32) {
        let keys = self.pending_keys.swap(0, Ordering::AcqRel);
        let clicks = self.pending_clicks.swap(0, Ordering::AcqRel);
        (keys, clicks)
    }

    /// Atomically drains batched counts destined for the `input:pulse` frontend event.
    pub fn drain_pulse(&self) -> (u32, u32) {
        let keys = self.pulse_keys.swap(0, Ordering::AcqRel);
        let clicks = self.pulse_clicks.swap(0, Ordering::AcqRel);
        (keys, clicks)
    }

    pub fn last_input_ms(&self) -> i64 {
        self.last_input_ms.load(Ordering::Relaxed)
    }
}

/// Handle to the dedicated `tappet-raw-input` OS thread running `HWND_MESSAGE` + `WM_INPUT`.
pub struct RawInputHandle {
    counters: Arc<InputCounters>,
    hwnd: Arc<AtomicIsize>,
    thread_id: Arc<AtomicU32>,
    join_handle: Mutex<Option<JoinHandle<()>>>,
}

impl RawInputHandle {
    pub fn counters(&self) -> &Arc<InputCounters> {
        &self.counters
    }

    /// Creates a detached handle without spawning a Windows thread (used in unit tests).
    pub fn detached(settings: &InputTrackingSettings) -> Self {
        Self {
            counters: Arc::new(InputCounters::new(settings)),
            hwnd: Arc::new(AtomicIsize::new(0)),
            thread_id: Arc::new(AtomicU32::new(0)),
            join_handle: Mutex::new(None),
        }
    }

    #[cfg(windows)]
    pub fn spawn(settings: &InputTrackingSettings) -> Result<Self, String> {
        win32_impl::spawn_raw_input_thread(settings)
    }

    #[cfg(not(windows))]
    pub fn spawn(settings: &InputTrackingSettings) -> Result<Self, String> {
        Ok(Self::detached(settings))
    }

    /// Signals the Raw Input message loop to exit (`WM_QUIT`) and joins the OS thread.
    pub fn shutdown(&self) {
        #[cfg(windows)]
        win32_impl::signal_shutdown(
            self.hwnd.load(Ordering::Acquire),
            self.thread_id.load(Ordering::Acquire),
        );

        #[cfg(not(windows))]
        {
            let _ = (&self.hwnd, &self.thread_id);
        }

        if let Ok(mut guard) = self.join_handle.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for RawInputHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Thin Win32 `GetLastInputInfo` adapter implementing `IdleProbe` for typing-pause fallback
/// when `input_tracking.enabled` is `false`.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32IdleProbe;

impl IdleProbe for Win32IdleProbe {
    fn idle_ms(&self) -> u64 {
        #[cfg(windows)]
        {
            win32_impl::query_win32_idle_ms()
        }
        #[cfg(not(windows))]
        {
            0
        }
    }
}

#[cfg(windows)]
mod win32_impl {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::thread;

    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::{
        GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
        RAWINPUTHEADER, RAWKEYBOARD, RAWMOUSE, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEKEYBOARD,
        RIM_TYPEMOUSE,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        GetWindowLongPtrW, PostMessageW, PostQuitMessage, PostThreadMessageW, RegisterClassW,
        SetWindowLongPtrW, UnregisterClassW, GWLP_USERDATA, HWND_MESSAGE, MSG, RI_KEY_BREAK,
        RI_MOUSE_BUTTON_4_DOWN, RI_MOUSE_BUTTON_5_DOWN, RI_MOUSE_LEFT_BUTTON_DOWN,
        RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_DOWN, WINDOW_EX_STYLE, WINDOW_STYLE,
        WM_CLOSE, WM_DESTROY, WM_INPUT, WM_QUIT, WNDCLASSW,
    };

    use super::{InputCounters, InputRateLimiter, RawInputEvent, RawInputHandle};
    use crate::settings::InputTrackingSettings;
    use crate::traits::{Clock, SystemClock};

    static CLASS_SEQ: AtomicU32 = AtomicU32::new(1);

    struct CallbackState {
        counters: Arc<InputCounters>,
        rate_limiter: InputRateLimiter,
    }

    fn count_mouse_down_buttons(button_flags: u16) -> u32 {
        let flags = u32::from(button_flags);
        let mut count = 0u32;
        if (flags & RI_MOUSE_LEFT_BUTTON_DOWN) != 0 {
            count += 1;
        }
        if (flags & RI_MOUSE_RIGHT_BUTTON_DOWN) != 0 {
            count += 1;
        }
        if (flags & RI_MOUSE_MIDDLE_BUTTON_DOWN) != 0 {
            count += 1;
        }
        if (flags & RI_MOUSE_BUTTON_4_DOWN) != 0 {
            count += 1;
        }
        if (flags & RI_MOUSE_BUTTON_5_DOWN) != 0 {
            count += 1;
        }
        count
    }

    unsafe extern "system" fn raw_input_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_INPUT => {
                let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CallbackState;
                if !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    let mut raw = RAWINPUT::default();
                    let mut size = size_of::<RAWINPUT>() as u32;
                    let written = GetRawInputData(
                        HRAWINPUT(lparam.0 as *mut c_void),
                        RID_INPUT,
                        Some(&mut raw as *mut RAWINPUT as *mut c_void),
                        &mut size,
                        size_of::<RAWINPUTHEADER>() as u32,
                    );

                    if written != u32::MAX && (written as usize) >= size_of::<RAWINPUTHEADER>() {
                        let config = state.counters.read_config();
                        let now_ms = SystemClock.now_ms();

                        if raw.header.dwType == RIM_TYPEKEYBOARD.0
                            && (written as usize)
                                >= size_of::<RAWINPUTHEADER>() + size_of::<RAWKEYBOARD>()
                        {
                            let vkey = raw.data.keyboard.VKey;
                            let is_break = (raw.data.keyboard.Flags & (RI_KEY_BREAK as u16)) != 0;
                            let event = if is_break {
                                RawInputEvent::KeyUp { key_id: vkey }
                            } else {
                                if config.enabled {
                                    state.counters.touch_last_input(now_ms);
                                }
                                RawInputEvent::KeyDown { key_id: vkey }
                            };
                            let counted = state.rate_limiter.process(event, now_ms, config);
                            state.counters.record_counted(counted, now_ms);
                        } else if raw.header.dwType == RIM_TYPEMOUSE.0
                            && (written as usize)
                                >= size_of::<RAWINPUTHEADER>() + size_of::<RAWMOUSE>()
                        {
                            let button_flags = raw.data.mouse.Anonymous.Anonymous.usButtonFlags;
                            let clicks = count_mouse_down_buttons(button_flags);
                            if clicks > 0 {
                                if config.enabled {
                                    state.counters.touch_last_input(now_ms);
                                }
                                let counted = state.rate_limiter.process(
                                    RawInputEvent::MouseClick { count: clicks },
                                    now_ms,
                                    config,
                                );
                                state.counters.record_counted(counted, now_ms);
                            }
                        }
                    }
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn spawn_raw_input_thread(
        settings: &InputTrackingSettings,
    ) -> Result<RawInputHandle, String> {
        let counters = Arc::new(InputCounters::new(settings));
        let counters_for_thread = Arc::clone(&counters);
        let hwnd_slot = Arc::new(AtomicIsize::new(0));
        let tid_slot = Arc::new(AtomicU32::new(0));
        let hwnd_for_thread = Arc::clone(&hwnd_slot);
        let tid_for_thread = Arc::clone(&tid_slot);

        let (init_tx, init_rx) = mpsc::channel::<Result<(), String>>();

        let join_handle = thread::Builder::new()
            .name("tappet-raw-input".to_string())
            .spawn(move || unsafe {
                let tid = windows::Win32::System::Threading::GetCurrentThreadId();
                tid_for_thread.store(tid, Ordering::Release);

                let hinstance: HINSTANCE = match GetModuleHandleW(None) {
                    Ok(m) => m.into(),
                    Err(err) => {
                        let _ = init_tx.send(Err(format!("GetModuleHandleW failed: {err}")));
                        return;
                    }
                };

                let seq = CLASS_SEQ.fetch_add(1, Ordering::Relaxed);
                let class_name_str = format!("TapPetRawInputMsgWindow_{seq}\0");
                let class_name_wide: Vec<u16> = class_name_str.encode_utf16().collect();
                let class_name_pcwstr = PCWSTR(class_name_wide.as_ptr());

                let wc = WNDCLASSW {
                    lpfnWndProc: Some(raw_input_wndproc),
                    hInstance: hinstance,
                    lpszClassName: class_name_pcwstr,
                    ..Default::default()
                };

                if RegisterClassW(&wc) == 0 {
                    let _ = init_tx.send(Err("RegisterClassW failed for raw input window".into()));
                    return;
                }

                let hwnd = match CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class_name_pcwstr,
                    w!("TapPetRawInput"),
                    WINDOW_STYLE(0),
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    None,
                    hinstance,
                    None,
                ) {
                    Ok(h) => h,
                    Err(err) => {
                        let _ = UnregisterClassW(class_name_pcwstr, hinstance);
                        let _ = init_tx.send(Err(format!("CreateWindowExW failed: {err}")));
                        return;
                    }
                };

                let state_box = Box::new(CallbackState {
                    counters: counters_for_thread,
                    rate_limiter: InputRateLimiter::new(),
                });
                let state_ptr = Box::into_raw(state_box);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

                let devices = [
                    RAWINPUTDEVICE {
                        usUsagePage: 0x01, // Generic Desktop Controls
                        usUsage: 0x06,     // Keyboard
                        dwFlags: RIDEV_INPUTSINK,
                        hwndTarget: hwnd,
                    },
                    RAWINPUTDEVICE {
                        usUsagePage: 0x01, // Generic Desktop Controls
                        usUsage: 0x02,     // Mouse
                        dwFlags: RIDEV_INPUTSINK,
                        hwndTarget: hwnd,
                    },
                ];

                if let Err(err) =
                    RegisterRawInputDevices(&devices, size_of::<RAWINPUTDEVICE>() as u32)
                {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(state_ptr));
                    let _ = DestroyWindow(hwnd);
                    let _ = UnregisterClassW(class_name_pcwstr, hinstance);
                    let _ = init_tx.send(Err(format!("RegisterRawInputDevices failed: {err}")));
                    return;
                }

                hwnd_for_thread.store(hwnd.0 as isize, Ordering::Release);
                let _ = init_tx.send(Ok(()));

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
                    DispatchMessageW(&msg);
                }

                hwnd_for_thread.store(0, Ordering::Release);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(hwnd);
                let _ = UnregisterClassW(class_name_pcwstr, hinstance);
                drop(Box::from_raw(state_ptr));
            })
            .map_err(|e| format!("failed to spawn tappet-raw-input thread: {e}"))?;

        init_rx
            .recv()
            .map_err(|e| format!("raw input init channel closed: {e}"))??;

        Ok(RawInputHandle {
            counters,
            hwnd: hwnd_slot,
            thread_id: tid_slot,
            join_handle: Mutex::new(Some(join_handle)),
        })
    }

    pub fn signal_shutdown(hwnd_raw: isize, tid: u32) {
        unsafe {
            if hwnd_raw != 0 {
                let _ = PostMessageW(HWND(hwnd_raw as *mut c_void), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            if tid != 0 {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn query_win32_idle_ms() -> u64 {
        unsafe {
            let mut lii = LASTINPUTINFO {
                cbSize: size_of::<LASTINPUTINFO>() as u32,
                dwTime: 0,
            };
            if GetLastInputInfo(&mut lii).as_bool() {
                let now_tick = GetTickCount();
                u64::from(now_tick.wrapping_sub(lii.dwTime))
            } else {
                0
            }
        }
    }
}

const INPUT_PULSE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);
const INPUT_FLUSH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);

async fn flush_planned_bucket(
    db: &crate::db::actor::DbActorHandle,
    flush: &InputBucketFlush,
    context: &str,
) {
    if let Err(err) = db
        .flush_input_bucket(
            flush.bucket_start,
            flush.rpg_active,
            flush.keys,
            flush.clicks,
        )
        .await
    {
        tracing::warn!(%err, context, "Failed to flush input bucket");
    }
}

/// Spawns the background loop that emits `input:pulse` events (2 Hz) and flushes
/// aggregate input buckets to SQLite every 10 seconds or on mode transitions.
pub fn spawn_input_flusher(app: tauri::AppHandle) {
    use tauri::Manager;

    use crate::ipc::events::emit_input_pulse;
    use crate::state::AppState;
    use crate::traits::{Clock, SystemClock};

    let state = app.state::<AppState>();
    let shutdown = state.shutdown.clone();
    let mut settings_rx = state.settings_tx.subscribe();
    let initial_rpg_active = state.current_settings().rpg.rpg_active;

    tauri::async_runtime::spawn(async move {
        let mut planner = InputBucketPlanner::new(initial_rpg_active, DEFAULT_BUCKET_INTERVAL_SECS);
        let mut pulse_ticker = tokio::time::interval(INPUT_PULSE_INTERVAL);
        pulse_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut flush_ticker = tokio::time::interval(INPUT_FLUSH_INTERVAL);
        flush_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = pulse_ticker.tick() => {
                    let state = app.state::<AppState>();
                    let (keys, clicks) = state.raw_input.counters().drain_pulse();
                    if keys > 0 || clicks > 0 {
                        emit_input_pulse(&app, keys, clicks);
                    }
                }
                _ = flush_ticker.tick() => {
                    let state = app.state::<AppState>();
                    let (keys, clicks) = state.raw_input.counters().drain_pending();
                    if let Some(flush) = planner.plan_periodic_flush(SystemClock.now_secs(), keys, clicks) {
                        flush_planned_bucket(&state.db, &flush, "periodic").await;
                    }
                }
                changed = settings_rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    let state = app.state::<AppState>();
                    let next_settings = settings_rx.borrow_and_update().clone();
                    state
                        .raw_input
                        .counters()
                        .sync_from_settings(&next_settings.input_tracking);

                    if next_settings.rpg.rpg_active != planner.current_rpg_active() {
                        let (keys, clicks) = state.raw_input.counters().drain_pending();
                        if let Some(flush) = planner.plan_mode_change(
                            SystemClock.now_secs(),
                            next_settings.rpg.rpg_active,
                            keys,
                            clicks,
                        ) {
                            flush_planned_bucket(&state.db, &flush, "mode-split").await;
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
    fn rate_limiter_enforces_combined_15_per_sec_cap_across_keys_and_clicks() {
        let mut limiter = InputRateLimiter::new();
        let config = InputConfig::default(); // max_inputs_per_sec = 15

        let mut total_keys = 0;
        let mut total_clicks = 0;

        // 10 distinct key presses + 10 mouse clicks in the same 1-second window
        for i in 0..10u16 {
            let c = limiter.process(
                RawInputEvent::KeyDown { key_id: 65 + i },
                10_000 + i64::from(i) * 10,
                config,
            );
            total_keys += c.keys;
            total_clicks += c.clicks;
        }
        for i in 0..10u16 {
            let c = limiter.process(
                RawInputEvent::MouseClick { count: 1 },
                10_200 + i64::from(i) * 10,
                config,
            );
            total_keys += c.keys;
            total_clicks += c.clicks;
        }

        assert_eq!(total_keys, 10);
        assert_eq!(total_clicks, 5);
        assert_eq!(total_keys + total_clicks, 15);

        // Next 1-second window resets the combined budget cleanly
        let next_window = limiter.process(RawInputEvent::MouseClick { count: 2 }, 11_000, config);
        assert_eq!(next_window, CountedInput { keys: 0, clicks: 2 });
    }

    #[test]
    fn rate_limiter_filters_os_auto_repeat_until_key_up() {
        let mut limiter = InputRateLimiter::new();
        let config = InputConfig {
            ignore_key_repeat: true,
            ..Default::default()
        };

        // Hold key 'A' (0x41) across multiple repeat events
        assert_eq!(
            limiter.process(RawInputEvent::KeyDown { key_id: 0x41 }, 1_000, config),
            CountedInput { keys: 1, clicks: 0 }
        );
        assert_eq!(
            limiter.process(RawInputEvent::KeyDown { key_id: 0x41 }, 1_050, config),
            CountedInput::ZERO
        );
        assert_eq!(
            limiter.process(RawInputEvent::KeyDown { key_id: 0x41 }, 1_100, config),
            CountedInput::ZERO
        );

        // A different key pressed while 'A' is still held still counts
        assert_eq!(
            limiter.process(RawInputEvent::KeyDown { key_id: 0x42 }, 1_120, config),
            CountedInput { keys: 1, clicks: 0 }
        );

        // Releasing 'A' allows the next press of 'A' to count
        assert_eq!(
            limiter.process(RawInputEvent::KeyUp { key_id: 0x41 }, 1_150, config),
            CountedInput::ZERO
        );
        assert_eq!(
            limiter.process(RawInputEvent::KeyDown { key_id: 0x41 }, 1_200, config),
            CountedInput { keys: 1, clicks: 0 }
        );
    }

    #[test]
    fn rate_limiter_allows_repeats_when_ignore_key_repeat_is_false() {
        let mut limiter = InputRateLimiter::new();
        let config = InputConfig {
            ignore_key_repeat: false,
            ..Default::default()
        };

        assert_eq!(
            limiter.process(RawInputEvent::KeyDown { key_id: 0x41 }, 1_000, config),
            CountedInput { keys: 1, clicks: 0 }
        );
        assert_eq!(
            limiter.process(RawInputEvent::KeyDown { key_id: 0x41 }, 1_050, config),
            CountedInput { keys: 1, clicks: 0 }
        );
    }

    #[test]
    fn rate_limiter_respects_enabled_and_channel_toggles() {
        let mut limiter = InputRateLimiter::new();

        let paused = InputConfig {
            enabled: false,
            ..Default::default()
        };
        assert_eq!(
            limiter.process(RawInputEvent::KeyDown { key_id: 0x41 }, 1_000, paused),
            CountedInput::ZERO
        );
        assert_eq!(
            limiter.process(RawInputEvent::MouseClick { count: 1 }, 1_010, paused),
            CountedInput::ZERO
        );

        // Keystrokes disabled, clicks enabled
        let clicks_only = InputConfig {
            enabled: true,
            count_keystrokes: false,
            count_mouse_clicks: true,
            ..Default::default()
        };
        assert_eq!(
            limiter.process(RawInputEvent::KeyDown { key_id: 0x41 }, 2_000, clicks_only),
            CountedInput::ZERO
        );
        assert_eq!(
            limiter.process(RawInputEvent::MouseClick { count: 1 }, 2_010, clicks_only),
            CountedInput { keys: 0, clicks: 1 }
        );

        // Clicks disabled, keystrokes enabled
        let keys_only = InputConfig {
            enabled: true,
            count_keystrokes: true,
            count_mouse_clicks: false,
            ..Default::default()
        };
        assert_eq!(
            limiter.process(RawInputEvent::KeyDown { key_id: 0x42 }, 2_020, keys_only),
            CountedInput { keys: 1, clicks: 0 }
        );
        assert_eq!(
            limiter.process(RawInputEvent::MouseClick { count: 1 }, 2_030, keys_only),
            CountedInput::ZERO
        );
    }

    #[test]
    fn align_bucket_start_floors_to_minute_boundaries() {
        assert_eq!(align_bucket_start(1_700_000_040, 60), 1_700_000_040);
        assert_eq!(align_bucket_start(1_700_000_045, 60), 1_700_000_040);
        assert_eq!(align_bucket_start(1_700_000_099, 60), 1_700_000_040);
        assert_eq!(align_bucket_start(1_700_000_100, 60), 1_700_000_100);
    }

    #[test]
    fn mode_split_planner_splits_mid_minute_toggle_across_rpg_active_flag() {
        let mut planner = InputBucketPlanner::new(false, 60);

        // At 12:00:30, user toggles Companion Mode -> Idle RPG Mode after 12 keys + 3 clicks
        let companion_flush = planner
            .plan_mode_change(1_700_000_070, true, 12, 3)
            .expect("expected companion flush before mode switch");
        assert_eq!(
            companion_flush,
            InputBucketFlush {
                bucket_start: 1_700_000_040,
                rpg_active: false,
                keys: 12,
                clicks: 3,
            }
        );
        assert!(planner.current_rpg_active());

        // At 12:00:55 (same minute!), periodic flush records Idle RPG counts separately
        let rpg_flush = planner
            .plan_periodic_flush(1_700_000_095, 25, 7)
            .expect("expected rpg flush");
        assert_eq!(
            rpg_flush,
            InputBucketFlush {
                bucket_start: 1_700_000_040,
                rpg_active: true,
                keys: 25,
                clicks: 7,
            }
        );
    }

    #[test]
    fn counters_separate_pulse_drain_from_sqlite_pending_drain() {
        let counters = InputCounters::new(&InputTrackingSettings::default());
        counters.record_counted(CountedInput { keys: 4, clicks: 2 }, 5_000);

        assert_eq!(counters.drain_pulse(), (4, 2));
        assert_eq!(counters.drain_pulse(), (0, 0));

        // SQLite pending counts remain intact until explicitly drained
        assert_eq!(counters.drain_pending(), (4, 2));
        assert_eq!(counters.drain_pending(), (0, 0));
        assert_eq!(counters.last_input_ms(), 5_000);
    }

    #[test]
    fn raw_input_handle_spawns_and_shuts_down_cleanly() {
        let handle = RawInputHandle::spawn(&InputTrackingSettings::default())
            .expect("raw input thread should spawn cleanly");
        handle.shutdown();
        // Idempotent second shutdown
        handle.shutdown();
    }
}
