import { invoke } from "@tauri-apps/api/core";
import type {
  AppSettings,
  MonitorOption,
  OverlayWidth,
  TaskbarAnchor,
} from "../types/ipc.generated";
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
  return (
    <>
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
              Sprite Scale ({Math.round(settings.taskbar.sprite_scale * 100)}%)
            </label>
            <input
              id="sprite-scale"
              type="range"
              min={0.15}
              max={1.0}
              step={0.05}
              value={settings.taskbar.sprite_scale}
              onChange={(e) =>
                void patchSettings({
                  taskbar: { sprite_scale: parseFloat(e.target.value) },
                })
              }
            />
          </div>

          <div className="field">
            <label htmlFor="vertical-offset">Vertical Offset (px)</label>
            <input
              id="vertical-offset"
              type="number"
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
            Volume ({Math.round(settings.general.volume * 100)}%)
          </label>
          <input
            id="sound-volume"
            type="range"
            min={0}
            max={1}
            step={0.05}
            disabled={!settings.general.sound_enabled}
            value={settings.general.volume}
            onChange={(e) =>
              void patchSettings({
                general: { volume: parseFloat(e.target.value) },
              })
            }
          />
        </div>
      </section>

      <section className="card">
        <h2>Diagnostics</h2>
        <button
          type="button"
          className="btn"
          onClick={() => void invoke("open_logs_folder")}
        >
          Open Logs Folder
        </button>
      </section>
    </>
  );
}
