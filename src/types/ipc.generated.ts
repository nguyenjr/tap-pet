// This file is generated from Rust IPC types via `ts-rs`.
// Do not edit manually; run `UPDATE_TS_BINDINGS=1 cargo test export_typescript_bindings` in `src-tauri/`.

export type TaskbarAnchor = "system_tray" | "center" | "left";

export type OverlayWidth = "full" | "half" | "quarter";

export type TaskbarSettings = { 
/**
 * Stable Win32 display device name or EDID-derived ID (`None` = primary display).
 */
monitor_id: string | null, 
/**
 * Overlay strip width relative to the target monitor's taskbar.
 */
width: OverlayWidth, 
/**
 * Horizontal anchor region for Half/Quarter widths and Companion Mode idling.
 */
anchor: TaskbarAnchor, 
/**
 * Logical pixel offset above the taskbar top edge.
 */
vertical_offset_px: number, 
/**
 * Scale multiplier for 192x208 Codex/Petdex sprites (e.g., 0.25 = 48x52 px).
 */
sprite_scale: number, 
/**
 * Stay hidden when the Windows taskbar auto-hides.
 */
respect_auto_hide: boolean, };

export type GeneralSettings = { launch_on_startup: boolean, hide_during_fullscreen: boolean, sound_enabled: boolean, volume: number, };

export type PetSettings = { active_pet_slug: string, watch_directories: Array<string>, };

export type AppSettings = { general: GeneralSettings, taskbar: TaskbarSettings, pet: PetSettings, };

export type HitRect = { id: string, x: number, y: number, width: number, height: number, };

export type OverlayVisibilityEvent = { visible: boolean, reason: string, };

export type PetAssetMeta = { slug: string, display_name: string, sprite_url: string, atlas_version: number, cell_width: number, cell_height: number, columns: number, rows: number, };

export type OverlayBootstrapPayload = { settings: AppSettings, active_pet: PetAssetMeta, };
