import type { ActivityStats, AppSettings } from "../types/ipc.generated";
import { ActivityHeatmap } from "./ActivityHeatmap";
import type { PatchSettingsFn } from "./types";

interface StatsTabProps {
  settings: AppSettings;
  activityStats: ActivityStats | null;
  patchSettings: PatchSettingsFn;
}

export function StatsTab({
  settings,
  activityStats,
  patchSettings,
}: StatsTabProps) {
  return (
    <>
      {activityStats && (
        <>
          <section className="grid-4">
            <div className="stat-box">
              <div className="stat-label">Total Keystrokes</div>
              <div className="stat-value">
                {activityStats.total_keys.toLocaleString()}
              </div>
            </div>
            <div className="stat-box">
              <div className="stat-label">Total Mouse Clicks</div>
              <div className="stat-value">
                {activityStats.total_clicks.toLocaleString()}
              </div>
            </div>
            <div className="stat-box">
              <div className="stat-label">Companion Mode</div>
              <div className="stat-value" style={{ fontSize: 14 }}>
                {activityStats.companion_keys.toLocaleString()}k ·{" "}
                {activityStats.companion_clicks.toLocaleString()}c
              </div>
            </div>
            <div className="stat-box">
              <div className="stat-label">Idle RPG Mode</div>
              <div className="stat-value" style={{ fontSize: 14 }}>
                {activityStats.rpg_keys.toLocaleString()}k ·{" "}
                {activityStats.rpg_clicks.toLocaleString()}c
              </div>
            </div>
          </section>

          <ActivityHeatmap stats={activityStats} />
        </>
      )}

      <section className="card">
        <h2>Privacy-First Input Tracking</h2>
        <div className="toggle-row">
          <div className="toggle-meta">
            <span className="toggle-title">Enable Input Tracking</span>
            <span className="toggle-desc">
              Counts aggregate keystrokes &amp; clicks only (zero key codes,
              characters, or coordinates).
            </span>
          </div>
          <input
            type="checkbox"
            checked={settings.input_tracking.enabled}
            onChange={(e) =>
              void patchSettings({
                input_tracking: { enabled: e.target.checked },
              })
            }
          />
        </div>

        <div className="toggle-row">
          <div className="toggle-meta">
            <span className="toggle-title">Count Keystrokes</span>
            <span className="toggle-desc">
              Include keyboard events in Input Buckets.
            </span>
          </div>
          <input
            type="checkbox"
            checked={settings.input_tracking.count_keystrokes}
            onChange={(e) =>
              void patchSettings({
                input_tracking: { count_keystrokes: e.target.checked },
              })
            }
          />
        </div>

        <div className="toggle-row">
          <div className="toggle-meta">
            <span className="toggle-title">Count Mouse Clicks</span>
            <span className="toggle-desc">
              Include mouse button clicks in Input Buckets.
            </span>
          </div>
          <input
            type="checkbox"
            checked={settings.input_tracking.count_mouse_clicks}
            onChange={(e) =>
              void patchSettings({
                input_tracking: { count_mouse_clicks: e.target.checked },
              })
            }
          />
        </div>

        <div className="toggle-row">
          <div className="toggle-meta">
            <span className="toggle-title">Ignore Key Auto-Repeat</span>
            <span className="toggle-desc">
              Count a held key once instead of repeating while held.
            </span>
          </div>
          <input
            type="checkbox"
            checked={settings.input_tracking.ignore_key_repeat}
            onChange={(e) =>
              void patchSettings({
                input_tracking: { ignore_key_repeat: e.target.checked },
              })
            }
          />
        </div>

        <div className="field" style={{ marginTop: 10, maxWidth: 240 }}>
          <label htmlFor="max-inputs">Max Combined Inputs / Second</label>
          <input
            id="max-inputs"
            type="number"
            min={1}
            max={100}
            value={settings.input_tracking.max_inputs_per_sec}
            onChange={(e) =>
              void patchSettings({
                input_tracking: {
                  max_inputs_per_sec: Math.max(
                    1,
                    parseInt(e.target.value, 10) || 15,
                  ),
                },
              })
            }
          />
        </div>
      </section>
    </>
  );
}
