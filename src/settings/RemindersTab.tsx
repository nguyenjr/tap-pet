import { invoke } from "@tauri-apps/api/core";
import { useEffect, useMemo, useState } from "react";
import type {
  ActionCenterStatus,
  AppSettings,
  ReminderInput,
  ReminderRecord,
  ScheduleType,
} from "../types/ipc.generated";
import type { PatchSettingsFn } from "./types";
import {
  buildReminderInput,
  epochSecsToDateTimeLocal,
  type ReminderFormFields,
} from "./reminderForm";

interface RemindersTabProps {
  settings: AppSettings;
  reminders: ReminderRecord[];
  actionCenterStatus: ActionCenterStatus;
  actionCenterAvailable: boolean;
  patchSettings: PatchSettingsFn;
  refreshReminders: () => Promise<void>;
  onError: (message: string | null) => void;
}

function actionCenterBadge(status: ActionCenterStatus): {
  label: string;
  className: string;
} {
  switch (status) {
    case "available":
      return { label: "Action Center: Active", className: "badge badge-ok" };
    case "disabled":
      return { label: "Action Center: Off", className: "badge badge-muted" };
    case "permission_denied":
      return {
        label: "Action Center: Permission Denied",
        className: "badge badge-warn",
      };
    case "no_package_identity":
      return {
        label: "Action Center: Unsigned Build (Unavailable)",
        className: "badge badge-muted",
      };
  }
}

function detectLocalTimezone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  } catch {
    return "UTC";
  }
}

const FALLBACK_TIMEZONES = [
  "UTC",
  "America/New_York",
  "America/Chicago",
  "America/Denver",
  "America/Los_Angeles",
  "Europe/London",
  "Europe/Berlin",
  "Asia/Tokyo",
  "Asia/Singapore",
  "Australia/Sydney",
];

function getSupportedTimezones(): string[] {
  try {
    const supportedValuesOf = (
      Intl as unknown as { supportedValuesOf?: (key: string) => string[] }
    ).supportedValuesOf;
    if (typeof supportedValuesOf === "function") {
      const list = supportedValuesOf("timeZone");
      if (list.length > 0) {
        return list.includes("UTC") ? list : ["UTC", ...list];
      }
    }
  } catch {
    // Fall back to curated list
  }
  return FALLBACK_TIMEZONES;
}

function defaultOnceDateTime(): string {
  return epochSecsToDateTimeLocal(Math.floor(Date.now() / 1000) + 15 * 60);
}

function createInitialReminderForm(): ReminderFormFields {
  return {
    editingId: null,
    title: "",
    body: "",
    scheduleType: "interval",
    intervalMins: 30,
    cronExpr: "09:00",
    timezone: detectLocalTimezone(),
    onceDateTime: defaultOnceDateTime(),
    isEnabled: true,
  };
}

export function RemindersTab({
  settings,
  reminders,
  actionCenterStatus,
  actionCenterAvailable,
  patchSettings,
  refreshReminders,
  onError,
}: RemindersTabProps) {
  const [form, setForm] = useState<ReminderFormFields>(createInitialReminderForm);
  const [ignoredAppsInput, setIgnoredAppsInput] = useState(
    settings.notifications.ignored_apps.join(", "),
  );
  const [copiedSetupCmd, setCopiedSetupCmd] = useState(false);
  const timezones = useMemo(() => getSupportedTimezones(), []);

  useEffect(() => {
    setIgnoredAppsInput(settings.notifications.ignored_apps.join(", "));
  }, [settings.notifications.ignored_apps]);

  const effectiveActionCenterStatus: ActionCenterStatus = actionCenterAvailable
    ? settings.notifications.action_center_mirroring
      ? "available"
      : "disabled"
    : actionCenterStatus;
  const acBadge = actionCenterBadge(effectiveActionCenterStatus);

  const resetReminderForm = () => {
    setForm(createInitialReminderForm());
  };

  const handleStartEditReminder = (r: ReminderRecord) => {
    setForm({
      editingId: r.id,
      title: r.title,
      body: r.body ?? "",
      scheduleType: r.schedule_type,
      intervalMins: r.interval_secs
        ? Math.max(1, Math.round(r.interval_secs / 60))
        : 30,
      cronExpr: r.schedule_expr ?? "09:00",
      timezone: r.timezone ?? detectLocalTimezone(),
      onceDateTime:
        r.schedule_type === "once"
          ? epochSecsToDateTimeLocal(r.next_fire_at)
          : defaultOnceDateTime(),
      isEnabled: r.is_enabled,
    });
    onError(null);
  };

  const handleSaveReminder = async (e: React.FormEvent) => {
    e.preventDefault();
    const built = buildReminderInput(
      {
        ...form,
        isEnabled: form.editingId === null ? true : form.isEnabled,
      },
      Math.floor(Date.now() / 1000),
    );
    if (!built.ok) {
      onError(built.error);
      return;
    }
    try {
      await invoke("upsert_reminder", { reminder: built.input });
      resetReminderForm();
      await refreshReminders();
      onError(null);
    } catch (err) {
      onError(String(err));
    }
  };

  const handleToggleReminder = async (r: ReminderRecord) => {
    const input: ReminderInput = {
      id: r.id,
      title: r.title,
      body: r.body,
      schedule_type: r.schedule_type,
      schedule_expr: r.schedule_expr,
      timezone: r.timezone,
      interval_secs: r.interval_secs,
      next_fire_at: r.next_fire_at,
      is_enabled: !r.is_enabled,
    };
    try {
      await invoke("upsert_reminder", { reminder: input });
      await refreshReminders();
    } catch (err) {
      onError(String(err));
    }
  };

  const handleDeleteReminder = async (id: number) => {
    try {
      await invoke("delete_reminder", { id });
      await refreshReminders();
    } catch (err) {
      onError(String(err));
    }
  };

  const handleSaveIgnoredApps = async () => {
    const apps = ignoredAppsInput
      .split(",")
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    await patchSettings({
      notifications: { ignored_apps: apps },
    });
  };

  return (
    <>
      <section className="card">
        <div
          className="row-inline"
          style={{ justifyContent: "space-between", marginBottom: 12 }}
        >
          <h2 style={{ margin: 0 }}>Windows Action Center Mirroring</h2>
          <span className={acBadge.className}>{acBadge.label}</span>
        </div>

        <div className="toggle-row">
          <div className="toggle-meta">
            <span className="toggle-title">Mirror Action Center Toasts</span>
            <span className="toggle-desc">
              Relay Windows notifications above the Pet (requires Package
              Identity &amp; OS permission).
            </span>
          </div>
          <input
            type="checkbox"
            checked={settings.notifications.action_center_mirroring}
            disabled={
              !actionCenterAvailable &&
              !settings.notifications.action_center_mirroring
            }
            onChange={(e) =>
              void patchSettings({
                notifications: { action_center_mirroring: e.target.checked },
              })
            }
          />
        </div>

        {effectiveActionCenterStatus === "no_package_identity" && (
          <details
            style={{
              marginTop: 8,
              marginBottom: 10,
              padding: "10px 12px",
              borderRadius: 8,
              background: "rgba(110, 168, 254, 0.08)",
              border: "1px solid rgba(110, 168, 254, 0.25)",
            }}
          >
            <summary style={{ cursor: "pointer", fontWeight: 600, fontSize: 13 }}>
              How to enable Action Center Mirroring
            </summary>
            <p className="toggle-desc" style={{ marginTop: 8, marginBottom: 8 }}>
              Windows requires MSIX Package Identity before an app can read Action
              Center notifications. Register the bundled Sparse Package once from
              PowerShell, then restart Tap Pet and grant notification access in
              Windows Settings:
            </p>
            <pre
              style={{
                margin: "0 0 8px",
                padding: "8px 10px",
                borderRadius: 6,
                background: "rgba(0, 0, 0, 0.35)",
                fontSize: 12,
                overflowX: "auto",
              }}
            >
              <code>.\register-sparse-package.ps1</code>
            </pre>
            <div className="row-inline">
              <button
                type="button"
                className="btn"
                onClick={() => {
                  void navigator.clipboard
                    ?.writeText(".\\register-sparse-package.ps1")
                    .then(() => {
                      setCopiedSetupCmd(true);
                      setTimeout(() => setCopiedSetupCmd(false), 2000);
                    });
                }}
              >
                {copiedSetupCmd ? "Copied!" : "Copy Command"}
              </button>
              <button
                type="button"
                className="btn"
                onClick={() =>
                  void invoke("open_sparse_package_scripts_folder").catch((err) =>
                    onError(String(err)),
                  )
                }
              >
                Open Setup Script Folder
              </button>
            </div>
          </details>
        )}

        <div className="toggle-row">
          <div className="toggle-meta">
            <span className="toggle-title">Respect Typing Pause</span>
            <span className="toggle-desc">
              Defer notifications until 3s of typing idle (60s max deferral
              cap).
            </span>
          </div>
          <input
            type="checkbox"
            checked={settings.notifications.respect_typing_pause}
            onChange={(e) =>
              void patchSettings({
                notifications: { respect_typing_pause: e.target.checked },
              })
            }
          />
        </div>

        <div className="toggle-row">
          <div className="toggle-meta">
            <span className="toggle-title">Log Mirrored Notifications</span>
            <span className="toggle-desc">
              Opt-in rolling history for mirrored Windows toasts (pruned to 7
              days / 500 rows).
            </span>
          </div>
          <input
            type="checkbox"
            checked={settings.notifications.log_mirrored_notifications}
            onChange={(e) =>
              void patchSettings({
                notifications: {
                  log_mirrored_notifications: e.target.checked,
                },
              })
            }
          />
        </div>

        <div className="field" style={{ marginTop: 10 }}>
          <label htmlFor="ignored-apps">
            Ignored Apps (comma-separated app names or AUMIDs)
          </label>
          <div className="row-inline">
            <input
              id="ignored-apps"
              type="text"
              style={{ flex: 1 }}
              value={ignoredAppsInput}
              placeholder="e.g. Slack, Discord, Microsoft.Teams"
              onChange={(e) => setIgnoredAppsInput(e.target.value)}
            />
            <button
              type="button"
              className="btn"
              onClick={() => void handleSaveIgnoredApps()}
            >
              Save
            </button>
          </div>
        </div>
      </section>

      <section className="card">
        <h2>Built-in Wellness Reminders</h2>
        <div className="grid-2">
          <div className="field">
            <label className="row-inline">
              <input
                type="checkbox"
                checked={settings.notifications.hydration_enabled}
                onChange={(e) =>
                  void patchSettings({
                    notifications: { hydration_enabled: e.target.checked },
                  })
                }
              />
              <span>Hydration Reminder (mins)</span>
            </label>
            <input
              type="number"
              min={1}
              value={settings.notifications.hydration_interval_mins}
              onChange={(e) =>
                void patchSettings({
                  notifications: {
                    hydration_interval_mins: Math.max(
                      1,
                      parseInt(e.target.value, 10) || 45,
                    ),
                  },
                })
              }
            />
          </div>

          <div className="field">
            <label className="row-inline">
              <input
                type="checkbox"
                checked={settings.notifications.break_enabled}
                onChange={(e) =>
                  void patchSettings({
                    notifications: { break_enabled: e.target.checked },
                  })
                }
              />
              <span>Break Reminder (mins)</span>
            </label>
            <input
              type="number"
              min={1}
              value={settings.notifications.break_interval_mins}
              onChange={(e) =>
                void patchSettings({
                  notifications: {
                    break_interval_mins: Math.max(
                      1,
                      parseInt(e.target.value, 10) || 60,
                    ),
                  },
                })
              }
            />
          </div>
        </div>
      </section>

      <section className="card">
        <h2>Custom Reminders</h2>
        <form
          onSubmit={(e) => void handleSaveReminder(e)}
          style={{ marginBottom: 14 }}
        >
          <div className="grid-2" style={{ marginBottom: 8 }}>
            <div className="field">
              <label htmlFor="rem-title">Title</label>
              <input
                id="rem-title"
                type="text"
                placeholder="Stand up and stretch"
                value={form.title}
                onChange={(e) => setForm((f) => ({ ...f, title: e.target.value }))}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="rem-body">Body (optional)</label>
              <input
                id="rem-body"
                type="text"
                placeholder="Take a 2-minute walk"
                value={form.body}
                onChange={(e) => setForm((f) => ({ ...f, body: e.target.value }))}
              />
            </div>
            <div className="field">
              <label htmlFor="rem-type">Schedule</label>
              <select
                id="rem-type"
                value={form.scheduleType}
                onChange={(e) =>
                  setForm((f) => ({
                    ...f,
                    scheduleType: e.target.value as ScheduleType,
                  }))
                }
              >
                <option value="interval">Repeating Interval</option>
                <option value="once">One-Time (Date &amp; Time)</option>
                <option value="daily_cron">Daily Time / Cron</option>
              </select>
            </div>
            {form.scheduleType === "daily_cron" ? (
              <>
                <div className="field">
                  <label htmlFor="rem-expr">Time (HH:MM or 5-field cron)</label>
                  <input
                    id="rem-expr"
                    type="text"
                    value={form.cronExpr}
                    onChange={(e) =>
                      setForm((f) => ({ ...f, cronExpr: e.target.value }))
                    }
                  />
                </div>
                <div className="field">
                  <label htmlFor="rem-tz">Timezone (IANA or UTC)</label>
                  <input
                    id="rem-tz"
                    type="text"
                    list="iana-timezones"
                    placeholder="e.g. America/Chicago or UTC"
                    value={form.timezone}
                    onChange={(e) =>
                      setForm((f) => ({ ...f, timezone: e.target.value }))
                    }
                  />
                  <datalist id="iana-timezones">
                    {timezones.map((tz) => (
                      <option key={tz} value={tz} />
                    ))}
                  </datalist>
                </div>
              </>
            ) : form.scheduleType === "once" ? (
              <div className="field">
                <label htmlFor="rem-once-dt">Date &amp; Time</label>
                <input
                  id="rem-once-dt"
                  type="datetime-local"
                  value={form.onceDateTime}
                  onChange={(e) =>
                    setForm((f) => ({ ...f, onceDateTime: e.target.value }))
                  }
                  required
                />
              </div>
            ) : (
              <div className="field">
                <label htmlFor="rem-mins">Minutes</label>
                <input
                  id="rem-mins"
                  type="number"
                  min={1}
                  value={form.intervalMins}
                  onChange={(e) =>
                    setForm((f) => ({
                      ...f,
                      intervalMins: Math.max(1, parseInt(e.target.value, 10) || 15),
                    }))
                  }
                />
              </div>
            )}
          </div>
          <div className="row-inline">
            <button type="submit" className="btn btn-primary">
              {form.editingId === null ? "Add Custom Reminder" : "Save Changes"}
            </button>
            {form.editingId !== null && (
              <button
                type="button"
                className="btn"
                onClick={resetReminderForm}
              >
                Cancel Edit
              </button>
            )}
          </div>
        </form>

        <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
          {reminders.length === 0 ? (
            <span className="toggle-desc">
              No Custom Reminders configured yet.
            </span>
          ) : (
            reminders.map((r) => (
              <div key={r.id} className="reminder-item">
                <div>
                  <strong>{r.title}</strong>
                  {r.body && <div className="toggle-desc">{r.body}</div>}
                  <div className="toggle-desc">
                    {r.schedule_type}
                    {r.schedule_type === "once"
                      ? ` · ${new Date(r.next_fire_at * 1000).toLocaleString()}`
                      : ""}
                    {r.interval_secs
                      ? ` · every ${Math.round(r.interval_secs / 60)}m`
                      : ""}
                    {r.schedule_expr ? ` · ${r.schedule_expr}` : ""}
                    {r.timezone ? ` (${r.timezone})` : ""}
                  </div>
                </div>
                <div className="row-inline">
                  <input
                    type="checkbox"
                    checked={r.is_enabled}
                    onChange={() => void handleToggleReminder(r)}
                  />
                  <button
                    type="button"
                    className="btn"
                    onClick={() => handleStartEditReminder(r)}
                  >
                    Edit
                  </button>
                  <button
                    type="button"
                    className="btn btn-danger"
                    onClick={() => void handleDeleteReminder(r.id)}
                  >
                    Delete
                  </button>
                </div>
              </div>
            ))
          )}
        </div>
      </section>
    </>
  );
}
