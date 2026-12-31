use std::time::{SystemTime, UNIX_EPOCH};

/// Physical screen rectangle in virtual-screen coordinates (pixels).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PhysicalRect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// Metadata for a connected display monitor.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorInfo {
    /// Stable Win32 display device name (e.g. `\\.\DISPLAY1`) or EDID-derived ID.
    pub id: String,
    pub is_primary: bool,
    /// Full physical monitor bounds in virtual-screen pixels.
    pub bounds: PhysicalRect,
    /// Monitor work area excluding docked taskbars/appbars, in physical pixels.
    pub work_area: PhysicalRect,
    /// Effective DPI scale factor (e.g., 1.0 for 96 DPI, 1.5 for 144 DPI).
    pub dpi_scale: f64,
}

/// Edge of the monitor where the Windows taskbar is docked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskbarEdge {
    Bottom,
    Top,
    Left,
    Right,
    Unknown,
}

/// Current taskbar geometry and auto-hide state for a monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskbarInfo {
    pub edge: TaskbarEdge,
    pub rect: PhysicalRect,
    pub auto_hide: bool,
    pub visible: bool,
}

/// Wall-clock time seam for deterministic testing.
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> i64;

    fn now_secs(&self) -> i64 {
        self.now_ms() / 1_000
    }
}

/// Production wall-clock implementation backed by `SystemTime`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }
}

/// Randomness seam for deterministic simulation and loot tests.
pub trait RngSource: Send {
    fn next_u64(&mut self) -> u64;

    fn next_f64(&mut self) -> f64 {
        // 53 bits of precision mapped into [0.0, 1.0)
        ((self.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }
}

/// Lightweight SplitMix64 PRNG implementing `RngSource`.
#[derive(Debug, Clone)]
pub struct SplitMix64Rng {
    state: u64,
}

impl SplitMix64Rng {
    pub const fn seeded(seed: u64) -> Self {
        Self { state: seed }
    }
}

impl RngSource for SplitMix64Rng {
    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

/// Display topology and taskbar geometry probe seam.
pub trait DisplayProbe: Send + Sync {
    fn monitors(&self) -> Vec<MonitorInfo>;
    fn taskbar_state(&self, monitor: &MonitorInfo) -> TaskbarInfo;
}

/// Fullscreen application detection probe seam.
pub trait FullscreenProbe: Send + Sync {
    fn is_fullscreen_on_monitor(&self, monitor: &MonitorInfo) -> bool;
}

/// User input idle duration probe seam (milliseconds since last input).
pub trait IdleProbe: Send + Sync {
    fn idle_ms(&self) -> u64;
}

/// Cursor screen-position probe seam (physical virtual-screen coordinates).
pub trait CursorProbe: Send + Sync {
    fn cursor_pos(&self) -> Option<(i32, i32)>;
}
