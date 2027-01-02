import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import type {
  AppSettings,
  MonitorOption,
  OverlayWidth,
  TaskbarAnchor,
  UiTheme,
} from "../types/ipc.generated";
import { playMenuSfx } from "../theme/menuAudio";
import { resolveThemeSelection, THEME_REGISTRY } from "../theme/registry";
import type { PatchSettingsFn } from "./types";

interface GeneralTabProps {
  settings: AppSettings;
  monitors: MonitorOption[];
  patchSettings: PatchSettingsFn;
}

export function GeneralTab({
  settings,
  monitors,
  patchSettings,
}: GeneralTabProps) {
  const [spriteScaleDraft, setSpriteScaleDraft] = useState(
    settings.taskbar.sprite_scale,
  );
  const [volumeDraft, setVolumeDraft] = useState(settings.general.volume);
  const spriteTimerRef = useRef<number | null>(null);
  const volumeTimerRef = useRef<number | null>(null);

  useEffect(() => {
    setSpriteScaleDraft(settings.taskbar.sprite_scale);
  }, [settings.taskbar.sprite_scale]);

  useEffect(() => {
    setVolumeDraft(settings.general.volume);
  }, [settings.general.volume]);

  useEffect(() => {
    return () => {
      if (spriteTimerRef.current !== null) clearTimeout(spriteTimerRef.current);
      if (volumeTimerRef.current !== null) clearTimeout(volumeTimerRef.current);
    };
  }, []);

  const handleSpriteScaleChange = (value: number) => {
    setSpriteScaleDraft(value);
    if (spriteTimerRef.current !== null) clearTimeout(spriteTimerRef.current);
    spriteTimerRef.current = window.setTimeout(() => {
      spriteTimerRef.current = null;
      void patchSettings({ taskbar: { sprite_scale: value } });
    }, 150);
  };

  const handleVolumeChange = (value: number) => {
    setVolumeDraft(value);
    if (volumeTimerRef.current !== null) clearTimeout(volumeTimerRef.current);
    volumeTimerRef.current = window.setTimeout(() => {
      volumeTimerRef.current = null;
      void patchSettings({ general: { volume: value } });
    }, 150);
  };

  const resolvedTheme = resolveThemeSelection(
    settings.general.ui_theme,
    settings.general.ui_theme_variant,
  );

  const handleSelectTheme = (themeId: UiTheme) => {
    if (themeId === settings.general.ui_theme) return;
    playMenuSfx("confirm", { ...settings.general, ui_theme: themeId });
    void patchSettings({ general: { ui_theme: themeId } });
  };

  const handleSelectVariant = (variantId: string) => {
    if (variantId === resolvedTheme.variant?.id) return;
    playMenuSfx("cursor", settings.general);
    void patchSettings({ general: { ui_theme_variant: variantId } });
  };

  return (
    <>
      <section className="card">
        <h2>Appearance</h2>
        <div className="theme-grid">
          {THEME_REGISTRY.map((theme) => {
            const isActive = theme.id === resolvedTheme.theme.id;
            return (
              <button
                key={theme.id}
                type="button"
                className={`theme-card ${isActive ? "active" : ""}`}
                aria-pressed={isActive}
                onClick={() => handleSelectTheme(theme.id)}
              >
                <div
                  className="row-inline"
                  style={{ justifyContent: "space-between", width: "100%" }}
                >
                  <strong>{theme.name}</strong>
                  {isActive && <span className="badge badge-ok">Active</span>}
                </div>
                <div
                  className="theme-preview"
                  style={{
                    background: theme.preview.background,
                    borderColor: theme.preview.border,
                  }}
                >
                  <span
                    className="theme-preview-dot"
                    style={{ background: theme.preview.accent }}
                  />
                  <span
                    className="theme-preview-bar"
                    style={{ background: theme.preview.bar }}
                  />
                </div>
                <span className="toggle-desc">{theme.description}</span>
              </button>
            );
          })}
        </div>

        {resolvedTheme.theme.variants &&
          resolvedTheme.theme.variants.length > 0 && (
            <div className="variant-section">
              <span className="stat-label">
                Theme Variant ({resolvedTheme.theme.name} Palette)
              </span>
              <div className="variant-pills">
                {resolvedTheme.theme.variants.map((variant) => {
                  const isSelected = variant.id === resolvedTheme.variant?.id;
                  return (
                    <button
                      key={variant.id}
                      type="button"
                      className={`variant-pill ${isSelected ? "active" : ""}`}
                      aria-pressed={isSelected}
                      style={{ background: variant.previewGradient }}
                      onClick={() => handleSelectVariant(variant.id)}
                    >
                      <span
                        className="variant-dot"
                        style={{ background: variant.accent }}
                      />
                      {variant.label}
                    </button>
                  );
                })}
              </div>
            </div>
          )}
      </section>

      <section className="card">
        <h2>Taskbar Overlay Layout</h2>
        <div className="grid-2">
          <div className="field">
            <label htmlFor="target-monitor">Display Monitor</label>
            <select
              id="target-monitor"
              value={settings.taskbar.monitor_id ?? ""}
              onChange={(e) =>
                void patchSettings({
                  taskbar: {
                    monitor_id: e.target.value === "" ? null : e.target.value,
                  },
                })
              }
            >
              <option value="">Primary Monitor (Auto)</option>
              {monitors.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.id} ({m.width}×{m.height} · {Math.round(m.dpi_scale * 100)}%)
                  {m.is_primary ? " — Primary" : ""}
                </option>
              ))}
            </select>
          </div>

          <div className="field">
            <label htmlFor="overlay-width">Overlay Width</label>
            <select
              id="overlay-width"
              value={settings.taskbar.width}
              onChange={(e) =>
                void patchSettings({
                  taskbar: { width: e.target.value as OverlayWidth },
                })
              }
            >
              <option value="quarter">Quarter (25%)</option>
              <option value="half">Half (50%)</option>
              <option value="full">Full (100%)</option>
            </select>
          </div>

          <div className="field">
            <label htmlFor="taskbar-anchor">Taskbar Anchor</label>
            <select
              id="taskbar-anchor"
              value={settings.taskbar.anchor}
              onChange={(e) =>
                void patchSettings({
                  taskbar: { anchor: e.target.value as TaskbarAnchor },
                })
              }
            >
              <option value="system_tray">System Tray (Right)</option>
              <option value="center">Center</option>
              <option value="left">Left</option>
            </select>
          </div>

          <div className="field">
            <label htmlFor="sprite-scale">
              Sprite Scale ({Math.round(spriteScaleDraft * 100)}%)
            </label>
            <input
              id="sprite-scale"
              type="range"
              min={0.15}
              max={1.0}
              step={0.05}
              value={spriteScaleDraft}
              onChange={(e) => handleSpriteScaleChange(parseFloat(e.target.value))}
            />
          </div>

          <div className="field">
            <label htmlFor="vertical-offset">Vertical Offset (px)</label>
            <input
              id="vertical-offset"
              type="number"
              min={-500}
              max={500}
              value={settings.taskbar.vertical_offset_px}
              onChange={(e) =>
                void patchSettings({
                  taskbar: {
                    vertical_offset_px: parseInt(e.target.value, 10) || 0,
                  },
                })
              }
            />
          </div>
        </div>
      </section>

      <section className="card">
        <h2>Behavior &amp; Audio</h2>
        <div className="toggle-row">
          <div className="toggle-meta">
            <span className="toggle-title">Launch on Windows Startup</span>
            <span className="toggle-desc">
              Start Tap Pet automatically when you sign in.
            </span>
          </div>
          <input
            type="checkbox"
            checked={settings.general.launch_on_startup}
            onChange={(e) =>
              void patchSettings({
                general: { launch_on_startup: e.target.checked },
              })
            }
          />
        </div>

        <div className="toggle-row">
          <div className="toggle-meta">
            <span className="toggle-title">Hide During Fullscreen</span>
            <span className="toggle-desc">
              Automatically hide the Overlay during fullscreen games or videos.
            </span>
          </div>
          <input
            type="checkbox"
            checked={settings.general.hide_during_fullscreen}
            onChange={(e) =>
              void patchSettings({
                general: { hide_during_fullscreen: e.target.checked },
              })
            }
          />
        </div>

        <div className="toggle-row">
          <div className="toggle-meta">
            <span className="toggle-title">Respect Taskbar Auto-Hide</span>
            <span className="toggle-desc">
              Hide the Overlay when the Windows taskbar retracts.
            </span>
          </div>
          <input
            type="checkbox"
            checked={settings.taskbar.respect_auto_hide}
            onChange={(e) =>
              void patchSettings({
                taskbar: { respect_auto_hide: e.target.checked },
              })
            }
          />
        </div>

        <div className="toggle-row">
          <div className="toggle-meta">
            <span className="toggle-title">Start in Idle RPG Mode</span>
            <span className="toggle-desc">
              Automatically launch into Idle RPG Mode instead of Companion Mode.
            </span>
          </div>
          <input
            type="checkbox"
            checked={settings.rpg.start_in_rpg_mode}
            onChange={(e) =>
              void patchSettings({
                rpg: { start_in_rpg_mode: e.target.checked },
              })
            }
          />
        </div>

        <div className="toggle-row">
          <div className="toggle-meta">
            <span className="toggle-title">Sound Chimes</span>
            <span className="toggle-desc">
              Play subtle Web Audio chimes for reminders, loot, and level-ups.
            </span>
          </div>
          <input
            type="checkbox"
            checked={settings.general.sound_enabled}
            onChange={(e) =>
              void patchSettings({
                general: { sound_enabled: e.target.checked },
              })
            }
          />
        </div>

        <div className="field" style={{ marginTop: 10 }}>
          <label htmlFor="sound-volume">
            Volume ({Math.round(volumeDraft * 100)}%)
          </label>
          <input
            id="sound-volume"
            type="range"
            min={0}
            max={1}
            step={0.05}
            disabled={!settings.general.sound_enabled}
            value={volumeDraft}
            onChange={(e) => handleVolumeChange(parseFloat(e.target.value))}
          />
        </div>
      </section>

      <section className="card">
        <h2>Diagnostics</h2>
        <button
          type="button"
          className="btn"
          onClick={() => void invoke("open_logs_folder").catch(() => {})}
        >
          Open Logs Folder
        </button>
      </section>
    </>
  );
}
