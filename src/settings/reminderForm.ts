import type { ReminderInput, ScheduleType } from "../types/ipc.generated";

/**
 * Formats a Unix epoch timestamp (seconds) into a local `datetime-local` input value
 * (`YYYY-MM-DDTHH:MM`).
 */
export function epochSecsToDateTimeLocal(epochSecs: number): string {
  const date = new Date(epochSecs * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(
    date.getHours(),
  )}:${pad(date.getMinutes())}`;
}

/**
 * Parses a local `datetime-local` input value (`YYYY-MM-DDTHH:MM`) into Unix epoch seconds.
 * Returns `null` if invalid.
 */
export function dateTimeLocalToEpochSecs(value: string): number | null {
  const trimmed = value.trim();
  if (!trimmed) return null;
  const ms = Date.parse(trimmed);
  if (Number.isNaN(ms)) return null;
  return Math.floor(ms / 1000);
}

export interface ReminderFormFields {
  editingId: number | null;
  title: string;
  body: string;
  scheduleType: ScheduleType;
  intervalMins: number;
  cronExpr: string;
  timezone: string;
  onceDateTime: string;
  isEnabled: boolean;
}

export type BuildReminderResult =
  | { ok: true; input: ReminderInput }
  | { ok: false; error: string };

/**
 * Validates form fields and builds a `ReminderInput` payload for `upsert_reminder`.
 */
export function buildReminderInput(
  fields: ReminderFormFields,
  nowSecs: number,
): BuildReminderResult {
  const title = fields.title.trim();
  if (!title) {
    return { ok: false, error: "Reminder title is required." };
  }

  let nextFireAt: number | null = null;
  if (fields.scheduleType === "once") {
    const parsed = dateTimeLocalToEpochSecs(fields.onceDateTime);
    if (parsed === null) {
      return { ok: false, error: "Please choose a valid date and time." };
    }
    if (fields.isEnabled && parsed <= nowSecs) {
      return {
        ok: false,
        error: "One-time reminder must be scheduled in the future.",
      };
    }
    nextFireAt = parsed;
  }

  return {
    ok: true,
    input: {
      id: fields.editingId,
      title,
      body: fields.body.trim() ? fields.body.trim() : null,
      schedule_type: fields.scheduleType,
      schedule_expr:
        fields.scheduleType === "daily_cron" ? fields.cronExpr.trim() : null,
      timezone:
        fields.scheduleType === "daily_cron" && fields.timezone.trim()
          ? fields.timezone.trim()
          : null,
      interval_secs:
        fields.scheduleType === "interval"
          ? Math.max(60, Math.round(fields.intervalMins) * 60)
          : null,
      next_fire_at: nextFireAt,
      is_enabled: fields.isEnabled,
    },
  };
}
