import { describe, expect, it } from "vitest";
import {
  buildReminderInput,
  dateTimeLocalToEpochSecs,
  epochSecsToDateTimeLocal,
} from "./reminderForm";

describe("reminderForm helpers", () => {
  it("round-trips epoch seconds through datetime-local format", () => {
    const base = 1_767_225_600; // exact minute boundary
    const formatted = epochSecsToDateTimeLocal(base);
    expect(formatted).toMatch(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}$/);
    expect(dateTimeLocalToEpochSecs(formatted)).toBe(base);
  });

  it("rejects past timestamps for enabled once reminders", () => {
    const now = 1_767_225_600;
    const past = epochSecsToDateTimeLocal(now - 300);
    const res = buildReminderInput(
      {
        editingId: null,
        title: "Meeting",
        body: "",
        scheduleType: "once",
        intervalMins: 30,
        cronExpr: "09:00",
        timezone: "UTC",
        onceDateTime: past,
        isEnabled: true,
      },
      now,
    );
    expect(res.ok).toBe(false);
  });

  it("builds valid payload when editing an existing daily_cron reminder", () => {
    const now = 1_767_225_600;
    const res = buildReminderInput(
      {
        editingId: 42,
        title: "Standup",
        body: "Daily sync",
        scheduleType: "daily_cron",
        intervalMins: 30,
        cronExpr: "09:30",
        timezone: "America/Chicago",
        onceDateTime: "",
        isEnabled: true,
      },
      now,
    );
    expect(res).toEqual({
      ok: true,
      input: {
        id: 42,
        title: "Standup",
        body: "Daily sync",
        schedule_type: "daily_cron",
        schedule_expr: "09:30",
        timezone: "America/Chicago",
        interval_secs: null,
        next_fire_at: null,
        is_enabled: true,
      },
    });
  });
});
