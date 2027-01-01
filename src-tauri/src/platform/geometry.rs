use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::settings::{OverlayWidth, TaskbarAnchor, TaskbarSettings};
use crate::traits::{MonitorInfo, PhysicalRect, TaskbarEdge, TaskbarInfo};

/// Fixed logical height of the Overlay strip (CSS/logical pixels),
/// tall enough for the active Pet plus a notification card above it.
pub const OVERLAY_LOGICAL_HEIGHT_PX: i32 = 160;

/// Exit hysteresis pad in logical pixels to prevent 1px border flicker
/// when toggling `WS_EX_TRANSPARENT`.
pub const HIT_EXIT_HYSTERESIS_LOGICAL_PX: f64 = 4.0;

/// Interactive bounding box sent from the frontend in window-local logical CSS pixels.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct HitRect {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Converted interactive bounding box in physical virtual-screen coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhysicalHitRect {
    pub id: String,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Reason for the Overlay window's current visibility state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayVisibilityReason {
    Visible,
    TrayHidden,
    Fullscreen,
    TaskbarAutoHide,
}

impl OverlayVisibilityReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Visible => "visible",
            Self::TrayHidden => "tray_hidden",
            Self::Fullscreen => "fullscreen",
            Self::TaskbarAutoHide => "taskbar_auto_hide",
        }
    }
}

/// Resolved physical placement and visibility for the Overlay window.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayPlacement {
    pub monitor_id: String,
    pub rect: PhysicalRect,
    pub dpi_scale: f64,
    pub visible: bool,
    pub hide_reason: Option<OverlayVisibilityReason>,
}

/// Selects the target monitor by preferred stable ID, falling back to the primary monitor,
/// or the first available monitor if none is marked primary.
pub fn select_target_monitor<'a>(
    monitors: &'a [MonitorInfo],
    preferred_id: Option<&str>,
) -> Option<&'a MonitorInfo> {
    if monitors.is_empty() {
        return None;
    }

    if let Some(target_id) = preferred_id {
        if let Some(found) = monitors.iter().find(|m| m.id == target_id) {
            return Some(found);
        }
    }

    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
}

/// Computes the physical Overlay window placement along the target monitor's taskbar
/// (or bottom of work area when the taskbar is docked elsewhere).
pub fn compute_overlay_placement(
    monitor: &MonitorInfo,
    taskbar: &TaskbarInfo,
    settings: &TaskbarSettings,
) -> OverlayPlacement {
    let dpi_scale = if monitor.dpi_scale > 0.0 {
        monitor.dpi_scale
    } else {
        1.0
    };

    let (strip_left, strip_right, baseline_y) = match taskbar.edge {
        TaskbarEdge::Bottom => (taskbar.rect.left, taskbar.rect.right, taskbar.rect.top),
        _ => (
            monitor.work_area.left,
            monitor.work_area.right,
            monitor.work_area.bottom,
        ),
    };

    let strip_width = (strip_right - strip_left).max(1);
    let overlay_width = match settings.width {
        OverlayWidth::Full => strip_width,
        OverlayWidth::Half => (strip_width / 2).max(1),
        OverlayWidth::Quarter => (strip_width / 4).max(1),
    };

    let left = match settings.anchor {
        TaskbarAnchor::Left => strip_left,
        TaskbarAnchor::Center => strip_left + (strip_width - overlay_width) / 2,
        TaskbarAnchor::SystemTray => strip_right - overlay_width,
    };
    let right = left + overlay_width;

    let height_phys = ((OVERLAY_LOGICAL_HEIGHT_PX as f64) * dpi_scale)
        .round()
        .max(1.0) as i32;
    let offset_phys = ((settings.vertical_offset_px as f64) * dpi_scale).round() as i32;
    let bottom = baseline_y - offset_phys;
    let top = bottom - height_phys;

    let hidden_by_auto_hide =
        settings.respect_auto_hide && taskbar.auto_hide && !taskbar.visible;

    OverlayPlacement {
        monitor_id: monitor.id.clone(),
        rect: PhysicalRect::new(left, top, right, bottom),
        dpi_scale,
        visible: !hidden_by_auto_hide,
        hide_reason: if hidden_by_auto_hide {
            Some(OverlayVisibilityReason::TaskbarAutoHide)
        } else {
            None
        },
    }
}

/// Converts window-local logical CSS `HitRect`s into virtual-screen physical pixel rects.
pub fn logical_hit_rects_to_physical(
    origin_x: i32,
    origin_y: i32,
    dpi_scale: f64,
    rects: &[HitRect],
) -> Vec<PhysicalHitRect> {
    let scale = if dpi_scale > 0.0 { dpi_scale } else { 1.0 };
    rects
        .iter()
        .map(|r| {
            let left = origin_x + (r.x * scale).round() as i32;
            let top = origin_y + (r.y * scale).round() as i32;
            let width = (r.width * scale).round().max(0.0) as i32;
            let height = (r.height * scale).round().max(0.0) as i32;
            PhysicalHitRect {
                id: r.id.clone(),
                left,
                top,
                right: left + width,
                bottom: top + height,
            }
        })
        .collect()
}

/// Stateful hit-test evaluator applying 4 logical px exit hysteresis.
#[derive(Debug, Default, Clone)]
pub struct HitTestState {
    is_interactive: bool,
}

impl HitTestState {
    pub const fn new() -> Self {
        Self {
            is_interactive: false,
        }
    }

    pub const fn is_interactive(&self) -> bool {
        self.is_interactive
    }

    /// Evaluates cursor position against physical `HitRect`s and updates interactive state.
    /// Returns `true` when click-through should be disabled (`WS_EX_TRANSPARENT` off).
    pub fn evaluate(
        &mut self,
        cursor_x: i32,
        cursor_y: i32,
        rects: &[PhysicalHitRect],
        dpi_scale: f64,
    ) -> bool {
        if rects.is_empty() {
            self.is_interactive = false;
            return false;
        }

        let scale = if dpi_scale > 0.0 { dpi_scale } else { 1.0 };
        let pad = if self.is_interactive {
            (HIT_EXIT_HYSTERESIS_LOGICAL_PX * scale).round().max(0.0) as i32
        } else {
            0
        };

        let hit = rects.iter().any(|r| {
            cursor_x >= r.left - pad
                && cursor_x < r.right + pad
                && cursor_y >= r.top - pad
                && cursor_y < r.bottom + pad
        });

        self.is_interactive = hit;
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn primary_1080p_monitor() -> MonitorInfo {
        MonitorInfo {
            id: r"\\.\DISPLAY1".to_string(),
            is_primary: true,
            bounds: PhysicalRect::new(0, 0, 1920, 1080),
            work_area: PhysicalRect::new(0, 0, 1920, 1040),
            dpi_scale: 1.0,
        }
    }

    fn secondary_hidpi_monitor() -> MonitorInfo {
        // Secondary monitor positioned to the right of primary at 150% DPI (2560x1440)
        MonitorInfo {
            id: r"\\.\DISPLAY2".to_string(),
            is_primary: false,
            bounds: PhysicalRect::new(1920, 0, 4480, 1440),
            work_area: PhysicalRect::new(1920, 0, 4480, 1380),
            dpi_scale: 1.5,
        }
    }

    fn bottom_taskbar(monitor: &MonitorInfo) -> TaskbarInfo {
        TaskbarInfo {
            edge: TaskbarEdge::Bottom,
            rect: PhysicalRect::new(
                monitor.bounds.left,
                monitor.work_area.bottom,
                monitor.bounds.right,
                monitor.bounds.bottom,
            ),
            auto_hide: false,
            visible: true,
        }
    }

    #[test]
    fn selects_preferred_monitor_and_falls_back_to_primary_when_disconnected() {
        let monitors = vec![primary_1080p_monitor(), secondary_hidpi_monitor()];

        let selected = select_target_monitor(&monitors, Some(r"\\.\DISPLAY2")).unwrap();
        assert_eq!(selected.id, r"\\.\DISPLAY2");

        let fallback = select_target_monitor(&monitors, Some(r"\\.\DISPLAY99")).unwrap();
        assert_eq!(fallback.id, r"\\.\DISPLAY1");

        let default_primary = select_target_monitor(&monitors, None).unwrap();
        assert_eq!(default_primary.id, r"\\.\DISPLAY1");

        assert!(select_target_monitor(&[], None).is_none());
    }

    #[test]
    fn computes_full_half_quarter_widths_across_all_anchors() {
        let monitor = primary_1080p_monitor();
        let taskbar = bottom_taskbar(&monitor);

        // Full width spans entire 1920px taskbar, height 160px above y=1040 -> top=880
        let full_settings = TaskbarSettings {
            width: OverlayWidth::Full,
            anchor: TaskbarAnchor::SystemTray,
            ..Default::default()
        };
        let full = compute_overlay_placement(&monitor, &taskbar, &full_settings);
        assert!(full.visible);
        assert_eq!(full.rect, PhysicalRect::new(0, 880, 1920, 1040));

        // Half width (960px) anchored Left, Center, SystemTray
        let half_left = compute_overlay_placement(
            &monitor,
            &taskbar,
            &TaskbarSettings {
                width: OverlayWidth::Half,
                anchor: TaskbarAnchor::Left,
                ..Default::default()
            },
        );
        assert_eq!(half_left.rect, PhysicalRect::new(0, 880, 960, 1040));

        let half_center = compute_overlay_placement(
            &monitor,
            &taskbar,
            &TaskbarSettings {
                width: OverlayWidth::Half,
                anchor: TaskbarAnchor::Center,
                ..Default::default()
            },
        );
        assert_eq!(half_center.rect, PhysicalRect::new(480, 880, 1440, 1040));

        let half_tray = compute_overlay_placement(
            &monitor,
            &taskbar,
            &TaskbarSettings {
                width: OverlayWidth::Half,
                anchor: TaskbarAnchor::SystemTray,
                ..Default::default()
            },
        );
        assert_eq!(half_tray.rect, PhysicalRect::new(960, 880, 1920, 1040));

        // Quarter width (480px) anchored SystemTray, Center, Left
        let q_tray = compute_overlay_placement(
            &monitor,
            &taskbar,
            &TaskbarSettings {
                width: OverlayWidth::Quarter,
                anchor: TaskbarAnchor::SystemTray,
                ..Default::default()
            },
        );
        assert_eq!(q_tray.rect, PhysicalRect::new(1440, 880, 1920, 1040));

        let q_center = compute_overlay_placement(
            &monitor,
            &taskbar,
            &TaskbarSettings {
                width: OverlayWidth::Quarter,
                anchor: TaskbarAnchor::Center,
                ..Default::default()
            },
        );
        assert_eq!(q_center.rect, PhysicalRect::new(720, 880, 1200, 1040));

        let q_left = compute_overlay_placement(
            &monitor,
            &taskbar,
            &TaskbarSettings {
                width: OverlayWidth::Quarter,
                anchor: TaskbarAnchor::Left,
                ..Default::default()
            },
        );
        assert_eq!(q_left.rect, PhysicalRect::new(0, 880, 480, 1040));
    }

    #[test]
    fn falls_back_to_work_area_bottom_when_taskbar_docked_elsewhere() {
        let monitor = MonitorInfo {
            id: r"\\.\DISPLAY1".to_string(),
            is_primary: true,
            bounds: PhysicalRect::new(0, 0, 1920, 1080),
            work_area: PhysicalRect::new(80, 0, 1920, 1080), // Left-docked taskbar
            dpi_scale: 1.0,
        };
        let left_taskbar = TaskbarInfo {
            edge: TaskbarEdge::Left,
            rect: PhysicalRect::new(0, 0, 80, 1080),
            auto_hide: false,
            visible: true,
        };
        let settings = TaskbarSettings {
            width: OverlayWidth::Half,
            anchor: TaskbarAnchor::SystemTray,
            vertical_offset_px: 10,
            ..Default::default()
        };

        let placement = compute_overlay_placement(&monitor, &left_taskbar, &settings);
        // Work area is [80..1920] (width 1840), half = 920, right-aligned -> [1000..1920]
        // Bottom = 1080 - 10 = 1070, top = 1070 - 160 = 910
        assert_eq!(placement.rect, PhysicalRect::new(1000, 910, 1920, 1070));
    }

    #[test]
    fn scales_height_and_offset_on_mixed_dpi_secondary_monitor() {
        let monitor = secondary_hidpi_monitor();
        let taskbar = bottom_taskbar(&monitor);
        let settings = TaskbarSettings {
            width: OverlayWidth::Quarter,
            anchor: TaskbarAnchor::SystemTray,
            vertical_offset_px: 4,
            ..Default::default()
        };

        let placement = compute_overlay_placement(&monitor, &taskbar, &settings);
        // Monitor width = 2560 -> Quarter = 640 -> right-aligned [3840..4480]
        // Logical height 160 * 1.5 = 240; offset 4 * 1.5 = 6
        // Taskbar top = 1380 -> bottom = 1374, top = 1134
        assert_eq!(placement.dpi_scale, 1.5);
        assert_eq!(placement.rect, PhysicalRect::new(3840, 1134, 4480, 1374));
    }

    #[test]
    fn hides_overlay_when_taskbar_auto_hides_and_respect_auto_hide_enabled() {
        let monitor = primary_1080p_monitor();
        let hidden_taskbar = TaskbarInfo {
            edge: TaskbarEdge::Bottom,
            rect: PhysicalRect::new(0, 1078, 1920, 1080),
            auto_hide: true,
            visible: false,
        };

        let respected = compute_overlay_placement(
            &monitor,
            &hidden_taskbar,
            &TaskbarSettings {
                respect_auto_hide: true,
                ..Default::default()
            },
        );
        assert!(!respected.visible);
        assert_eq!(
            respected.hide_reason,
            Some(OverlayVisibilityReason::TaskbarAutoHide)
        );

        let ignored = compute_overlay_placement(
            &monitor,
            &hidden_taskbar,
            &TaskbarSettings {
                respect_auto_hide: false,
                ..Default::default()
            },
        );
        assert!(ignored.visible);
    }

    #[test]
    fn converts_logical_hit_rects_to_physical_screen_coordinates_with_dpi() {
        let logical = vec![HitRect {
            id: "pet".to_string(),
            x: 100.0,
            y: 40.0,
            width: 64.0,
            height: 72.0,
        }];

        // Overlay on secondary 150% DPI monitor starting at (3840, 1140)
        let physical = logical_hit_rects_to_physical(3840, 1140, 1.5, &logical);
        assert_eq!(physical.len(), 1);
        assert_eq!(
            physical[0],
            PhysicalHitRect {
                id: "pet".to_string(),
                left: 3990,
                top: 1200,
                right: 4086,
                bottom: 1308,
            }
        );
    }

    #[test]
    fn hit_test_applies_4_logical_px_exit_hysteresis_scaled_by_dpi() {
        let rects = vec![PhysicalHitRect {
            id: "pet".to_string(),
            left: 100,
            top: 200,
            right: 200,
            bottom: 300,
        }];
        let mut state = HitTestState::new();

        // At 150% DPI, 4 logical px = 6 physical px hysteresis pad.
        // Outside rect (even within 6px pad) should NOT enter interactive mode.
        assert!(!state.evaluate(97, 250, &rects, 1.5));
        assert!(!state.is_interactive());

        // Enter inside the rect -> becomes interactive
        assert!(state.evaluate(100, 250, &rects, 1.5));
        assert!(state.is_interactive());

        // Move 5px outside left edge (x = 95, within 6px pad [94..206)) -> stays interactive!
        assert!(state.evaluate(95, 250, &rects, 1.5));
        assert!(state.is_interactive());

        // Move 7px outside left edge (x = 93, outside 6px pad) -> exits interactive mode
        assert!(!state.evaluate(93, 250, &rects, 1.5));
        assert!(!state.is_interactive());

        // Re-entering at x = 95 (inside pad, outside rect) remains click-through
        assert!(!state.evaluate(95, 250, &rects, 1.5));
    }

    #[test]
    fn hit_test_returns_to_click_through_when_rects_become_empty() {
        let rects = vec![PhysicalHitRect {
            id: "pet".to_string(),
            left: 10,
            top: 10,
            right: 50,
            bottom: 50,
        }];
        let mut state = HitTestState::new();
        assert!(state.evaluate(25, 25, &rects, 1.0));
        assert!(!state.evaluate(25, 25, &[], 1.0));
        assert!(!state.is_interactive());
    }
}
