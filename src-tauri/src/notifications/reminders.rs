use chrono::{DateTime, Datelike, Local, Timelike, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::settings::NotificationSettings;

/// Maximum elapsed tick delta applied to in-memory Built-in Reminders (1 minute).
/// Clamping prevents sleep/wake resume from firing a burst of missed hydration/break reminders.
pub const MAX_REMINDER_TICK_DELTA_MS: i64 = 60_000;

/// Kind of Built-in Reminder driven from `settings.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltInReminderKind {
    Hydration,
    Break,
}

impl BuiltInReminderKind {
    pub const fn title(self) -> &'static str {
        match self {
            Self::Hydration => "Hydration Reminder",
            Self::Break => "Break Reminder",
        }
    }

    pub const fn body(self) -> &'static str {
        match self {
            Self::Hydration => "Time for a quick sip of water.",
            Self::Break => "Stand up, stretch, and rest your eyes for a moment.",
        }
    }
}

/// Pure in-memory scheduler for Built-in Reminders (hydration & break) driven from `settings.json`.
///
/// Resets cleanly when settings change and clamps sleep/wake elapsed deltas so waking from
/// sleep never emits a burst of queued reminders.
#[derive(Debug, Clone)]
pub struct BuiltInReminderScheduler {
    hydration_enabled: bool,
    hydration_interval_ms: i64,
    hydration_remaining_ms: Option<i64>,
    break_enabled: bool,
    break_interval_ms: i64,
    break_remaining_ms: Option<i64>,
    last_tick_ms: Option<i64>,
}

impl BuiltInReminderScheduler {
    pub fn new(settings: &NotificationSettings, now_ms: i64) -> Self {
        let hydration_interval_ms = Self::mins_to_ms(settings.hydration_interval_mins);
        let break_interval_ms = Self::mins_to_ms(settings.break_interval_mins);

        Self {
            hydration_enabled: settings.hydration_enabled,
            hydration_interval_ms,
            hydration_remaining_ms: settings.hydration_enabled.then_some(hydration_interval_ms),
            break_enabled: settings.break_enabled,
            break_interval_ms,
            break_remaining_ms: settings.break_enabled.then_some(break_interval_ms),
            last_tick_ms: Some(now_ms),
        }
    }

    fn mins_to_ms(mins: u32) -> i64 {
        i64::from(mins.max(1)) * 60_000
    }

    /// Reactively updates timers when `NotificationSettings` change.
    /// Any timer whose enabled flag or interval changed is reset cleanly to its new interval.
    pub fn sync_settings(&mut self, settings: &NotificationSettings, now_ms: i64) {
        let next_hydration_ms = Self::mins_to_ms(settings.hydration_interval_mins);
        if settings.hydration_enabled != self.hydration_enabled
            || next_hydration_ms != self.hydration_interval_ms
        {
            self.hydration_enabled = settings.hydration_enabled;
            self.hydration_interval_ms = next_hydration_ms;
            self.hydration_remaining_ms = settings.hydration_enabled.then_some(next_hydration_ms);
        }

        let next_break_ms = Self::mins_to_ms(settings.break_interval_mins);
        if settings.break_enabled != self.break_enabled || next_break_ms != self.break_interval_ms {
            self.break_enabled = settings.break_enabled;
            self.break_interval_ms = next_break_ms;
            self.break_remaining_ms = settings.break_enabled.then_some(next_break_ms);
        }

        self.last_tick_ms = Some(now_ms);
    }

    /// Advances Built-in Reminder timers with sleep/wake delta clamping.
    /// Returns at most one event per reminder kind per tick.
    pub fn tick(&mut self, now_ms: i64) -> Vec<BuiltInReminderKind> {
        let prev_ms = match self.last_tick_ms {
            Some(prev) => prev,
            None => {
                self.last_tick_ms = Some(now_ms);
                return Vec::new();
            }
        };
        self.last_tick_ms = Some(now_ms);

        let raw_delta = now_ms.saturating_sub(prev_ms).max(0);
        let clamped_delta = raw_delta.min(MAX_REMINDER_TICK_DELTA_MS);
        if clamped_delta == 0 {
            return Vec::new();
        }

        let mut fired = Vec::new();

        if let Some(remaining) = self.hydration_remaining_ms.as_mut() {
            *remaining -= clamped_delta;
            if *remaining <= 0 {
                fired.push(BuiltInReminderKind::Hydration);
                *remaining = self.hydration_interval_ms;
            }
        }

        if let Some(remaining) = self.break_remaining_ms.as_mut() {
            *remaining -= clamped_delta;
            if *remaining <= 0 {
                fired.push(BuiltInReminderKind::Break);
                *remaining = self.break_interval_ms;
            }
        }

        fired
    }
}

/// Schedule type for a persisted SQLite Custom Reminder.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleType {
    Once,
    Interval,
    DailyCron,
}

impl ScheduleType {
    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::Interval => "interval",
            Self::DailyCron => "daily_cron",
        }
    }

    pub fn from_db_str(raw: &str) -> Result<Self, String> {
        match raw {
            "once" => Ok(Self::Once),
            "interval" => Ok(Self::Interval),
            "daily_cron" => Ok(Self::DailyCron),
            other => Err(format!("unknown reminder schedule_type: {other}")),
        }
    }
}

/// IPC payload for creating or updating a Custom Reminder via `upsert_reminder`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct ReminderInput {
    #[ts(type = "number | null")]
    pub id: Option<i64>,
    pub title: String,
    pub body: Option<String>,
    pub schedule_type: ScheduleType,
    pub schedule_expr: Option<String>,
    pub timezone: Option<String>,
    #[ts(type = "number | null")]
    pub next_fire_at: Option<i64>,
    #[ts(type = "number | null")]
    pub interval_secs: Option<i64>,
    pub is_enabled: bool,
}

/// Persisted Custom Reminder row in SQLite `reminders`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct ReminderRecord {
    #[ts(type = "number")]
    pub id: i64,
    pub title: String,
    pub body: Option<String>,
    pub schedule_type: ScheduleType,
    pub schedule_expr: Option<String>,
    pub timezone: Option<String>,
    #[ts(type = "number")]
    pub next_fire_at: i64,
    #[ts(type = "number | null")]
    pub interval_secs: Option<i64>,
    pub is_enabled: bool,
    #[ts(type = "number | null")]
    pub last_fired_at: Option<i64>,
    #[ts(type = "number")]
    pub created_at: i64,
}

/// Calculates the initial `next_fire_at` (Unix epoch seconds) for a `ReminderInput`.
pub fn compute_next_fire_at(input: &ReminderInput, now_secs: i64) -> Result<i64, String> {
    if input.title.trim().is_empty() {
        return Err("reminder title cannot be empty".to_string());
    }

    match input.schedule_type {
        ScheduleType::Once => {
            let ts = if let Some(ts) = input.next_fire_at {
                ts
            } else if let Some(ref expr) = input.schedule_expr {
                let trimmed = expr.trim();
                if let Ok(ts) = trimmed.parse::<i64>() {
                    ts
                } else if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
                    dt.timestamp()
                } else {
                    return Err(format!("invalid 'once' schedule_expr: {trimmed}"));
                }
            } else {
                return Err("once reminder requires next_fire_at or schedule_expr".to_string());
            };
            if input.is_enabled && ts <= now_secs {
                return Err("one-time reminder must be scheduled in the future".to_string());
            }
            Ok(ts)
        }
        ScheduleType::Interval => {
            let secs = input
                .interval_secs
                .ok_or_else(|| "interval reminder requires interval_secs".to_string())?;
            if secs < 1 {
                return Err("interval_secs must be >= 1".to_string());
            }
            Ok(now_secs.saturating_add(secs))
        }
        ScheduleType::DailyCron => {
            let expr = input
                .schedule_expr
                .as_deref()
                .ok_or_else(|| "daily_cron reminder requires schedule_expr".to_string())?;
            compute_next_daily_cron(expr, input.timezone.as_deref(), now_secs)
        }
    }
}

/// Computes the next fire timestamp after a Custom Reminder has fired at `now_secs`.
/// Returns `Ok(None)` for `Once` reminders (indicating they should be disabled).
pub fn compute_next_after_fire(
    record: &ReminderRecord,
    now_secs: i64,
) -> Result<Option<i64>, String> {
    match record.schedule_type {
        ScheduleType::Once => Ok(None),
        ScheduleType::Interval => {
            let secs = record.interval_secs.unwrap_or(60).max(1);
            Ok(Some(now_secs.saturating_add(secs)))
        }
        ScheduleType::DailyCron => {
            let expr = record
                .schedule_expr
                .as_deref()
                .ok_or_else(|| "daily_cron reminder missing schedule_expr".to_string())?;
            let next = compute_next_daily_cron(expr, record.timezone.as_deref(), now_secs)?;
            Ok(Some(next))
        }
    }
}

#[derive(Debug, Clone)]
struct CronField {
    allowed: Vec<bool>,
    min_val: u32,
}

impl CronField {
    fn parse(raw: &str, min_val: u32, max_val: u32, allow_seven_as_zero: bool) -> Result<Self, String> {
        let len = (max_val - min_val + 1) as usize;
        let mut allowed = vec![false; len];

        for part in raw.split(',') {
            let part = part.trim();
            if part.is_empty() {
                return Err(format!("empty cron field segment in '{raw}'"));
            }

            let (range_part, step) = if let Some((left, step_str)) = part.split_once('/') {
                let s: u32 = step_str
                    .parse()
                    .map_err(|_| format!("invalid cron step '{step_str}'"))?;
                if s == 0 {
                    return Err("cron step must be >= 1".to_string());
                }
                (left, s)
            } else {
                (part, 1)
            };

            let (start, end) = if range_part == "*" {
                (min_val, max_val)
            } else if let Some((a_str, b_str)) = range_part.split_once('-') {
                let a = parse_cron_num(a_str, min_val, max_val, allow_seven_as_zero)?;
                let b = parse_cron_num(b_str, min_val, max_val, allow_seven_as_zero)?;
                if a > b {
                    return Err(format!("invalid cron range '{range_part}'"));
                }
                (a, b)
            } else {
                let v = parse_cron_num(range_part, min_val, max_val, allow_seven_as_zero)?;
                (v, v)
            };

            let mut v = start;
            while v <= end {
                allowed[(v - min_val) as usize] = true;
                match v.checked_add(step) {
                    Some(next) => v = next,
                    None => break,
                }
            }
        }

        if !allowed.iter().any(|&b| b) {
            return Err(format!("cron field '{raw}' matches no values"));
        }

        Ok(Self { allowed, min_val })
    }

    fn matches(&self, val: u32) -> bool {
        val >= self.min_val
            && ((val - self.min_val) as usize) < self.allowed.len()
            && self.allowed[(val - self.min_val) as usize]
    }
}

fn parse_cron_num(raw: &str, min_val: u32, max_val: u32, allow_seven_as_zero: bool) -> Result<u32, String> {
    let mut v: u32 = raw
        .parse()
        .map_err(|_| format!("invalid cron number '{raw}'"))?;
    if allow_seven_as_zero && v == 7 {
        v = 0;
    }
    if v < min_val || v > max_val {
        return Err(format!(
            "cron value {v} out of range [{min_val}, {max_val}]"
        ));
    }
    Ok(v)
}

#[derive(Debug, Clone)]
struct ParsedCron {
    minute: CronField,
    hour: CronField,
    dom: CronField,
    month: CronField,
    dow: CronField,
}

impl ParsedCron {
    fn parse(expr: &str) -> Result<Self, String> {
        let trimmed = expr.trim();

        // Support shorthand "HH:MM" (24-hour daily schedule)
        if let Some((h_str, m_str)) = trimmed.split_once(':') {
            if !trimmed.contains(char::is_whitespace) {
                let h = parse_cron_num(h_str, 0, 23, false)?;
                let m = parse_cron_num(m_str, 0, 59, false)?;
                return Ok(Self {
                    minute: CronField::parse(&m.to_string(), 0, 59, false)?,
                    hour: CronField::parse(&h.to_string(), 0, 23, false)?,
                    dom: CronField::parse("*", 1, 31, false)?,
                    month: CronField::parse("*", 1, 12, false)?,
                    dow: CronField::parse("*", 0, 6, true)?,
                });
            }
        }

        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() != 5 {
            return Err(format!(
                "daily_cron expression must be 'HH:MM' or 5-field cron, got '{trimmed}'"
            ));
        }

        Ok(Self {
            minute: CronField::parse(parts[0], 0, 59, false)?,
            hour: CronField::parse(parts[1], 0, 23, false)?,
            dom: CronField::parse(parts[2], 1, 31, false)?,
            month: CronField::parse(parts[3], 1, 12, false)?,
            dow: CronField::parse(parts[4], 0, 6, true)?,
        })
    }

    fn matches_date(&self, month: u32, dom: u32, dow_sun0: u32) -> bool {
        self.month.matches(month) && self.dom.matches(dom) && self.dow.matches(dow_sun0)
    }
}

enum ResolvedTz {
    Iana(Tz),
    Local,
}

impl ResolvedTz {
    fn parse(tz: Option<&str>) -> Result<Self, String> {
        match tz.map(str::trim).filter(|s| !s.is_empty()) {
            None => Ok(Self::Local),
            Some(s) if s.eq_ignore_ascii_case("local") => Ok(Self::Local),
            Some(s) => s
                .parse::<Tz>()
                .map(Self::Iana)
                .map_err(|_| format!("invalid IANA timezone '{s}'")),
        }
    }

    fn parts_at(&self, epoch_secs: i64) -> Option<(u32, u32, u32, u32, u32)> {
        let utc = DateTime::<Utc>::from_timestamp(epoch_secs, 0)?;
        match self {
            Self::Iana(tz) => {
                let dt = utc.with_timezone(tz);
                Some((
                    dt.month(),
                    dt.day(),
                    dt.weekday().num_days_from_sunday(),
                    dt.hour(),
                    dt.minute(),
                ))
            }
            Self::Local => {
                let dt = utc.with_timezone(&Local);
                Some((
                    dt.month(),
                    dt.day(),
                    dt.weekday().num_days_from_sunday(),
                    dt.hour(),
                    dt.minute(),
                ))
            }
        }
    }
}

/// Computes the next Unix epoch timestamp strictly after `now_secs` matching `expr`
/// in the given optional IANA `timezone` (or local system time if omitted).
pub fn compute_next_daily_cron(
    expr: &str,
    timezone: Option<&str>,
    now_secs: i64,
) -> Result<i64, String> {
    let cron = ParsedCron::parse(expr)?;
    let tz = ResolvedTz::parse(timezone)?;

    // Start at the next whole minute strictly after `now_secs`.
    let mut candidate = (now_secs.div_euclid(60) + 1) * 60;
    // Search up to 4 years + 2 days (covers leap day Feb 29).
    let max_ts = candidate + (4 * 366 + 2) * 86_400;

    while candidate <= max_ts {
        let Some((month, dom, dow, hour, minute)) = tz.parts_at(candidate) else {
            return Err("timestamp out of chrono range".to_string());
        };

        if !cron.matches_date(month, dom, dow) {
            // Advance safely without overshooting midnight (00:00..00:29) or a DST transition.
            let step_secs = if hour < 22 {
                3_600
            } else if hour == 22 {
                1_800
            } else {
                let mins_to_midnight = (60 - minute).clamp(1, 30);
                i64::from(mins_to_midnight) * 60
            };
            candidate += step_secs;
            continue;
        }

        if !cron.hour.matches(hour) {
            // Step at most 30 minutes to respect half-hour timezones and DST shifts.
            let mins_to_next = if minute < 30 {
                30 - minute
            } else {
                60 - minute
            };
            candidate += i64::from(mins_to_next.max(1)) * 60;
            continue;
        }

        if cron.minute.matches(minute) {
            return Ok(candidate);
        }

        candidate += 60;
    }

    Err(format!(
        "no matching fire time found within 4 years for '{expr}'"
    ))
}

const NOTIFICATION_TICK_INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);
const REMINDER_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

/// Spawns the notification & reminder scheduler loop (built-in reminders, SQLite custom reminders,
/// Action Center mirroring, and typing-pause-gated FIFO queue advancement).
pub fn spawn_notification_loop(
    app: tauri::AppHandle,
    action_center: crate::notifications::action_center::WinRtActionCenterBridge,
) {
    use tauri::Manager;

    use crate::ipc::events::{emit_notification_card, emit_notification_expire};
    use crate::ipc::types::NotificationCard;
    use crate::notifications::action_center::{ActionCenterStatus, NotificationBridge};
    use crate::notifications::{effective_idle_ms, should_log_notification, NotificationSource};
    use crate::platform::raw_input::Win32IdleProbe;
    use crate::state::AppState;
    use crate::traits::{Clock, SystemClock};

    let state = app.state::<AppState>();
    let shutdown = state.shutdown.clone();
    let mut settings_rx = state.settings_tx.subscribe();
    let initial_settings = state.current_settings();
    let action_center = std::sync::Arc::new(action_center);

    tauri::async_runtime::spawn(async move {
        let idle_probe = Win32IdleProbe;
        let mut built_in =
            BuiltInReminderScheduler::new(&initial_settings.notifications, SystemClock.now_ms());
        let mut card_seq: u64 = 1;

        let mut tick_interval = tokio::time::interval(NOTIFICATION_TICK_INTERVAL);
        tick_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut reminder_interval = tokio::time::interval(REMINDER_POLL_INTERVAL);
        reminder_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            let one_hz_tick_fired = {
                let state = app.state::<AppState>();
                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    _ = tick_interval.tick() => false,
                    _ = reminder_interval.tick() => true,
                    _ = state.notifications.wake.notified() => false,
                    changed = settings_rx.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        let next = settings_rx.borrow_and_update().clone();
                        built_in.sync_settings(&next.notifications, SystemClock.now_ms());
                        false
                    }
                }
            };

            let state = app.state::<AppState>();
            let settings = state.current_settings();
            let now_ms = SystemClock.now_ms();
            let now_secs = now_ms / 1_000;

            // 1. Built-in Reminders (in-memory hydration & break with sleep/wake clamping)
            let fired_built_in = built_in.tick(now_ms);
            if !fired_built_in.is_empty() {
                if let Ok(mut queue) = state.notifications.queue.lock() {
                    for kind in fired_built_in {
                        card_seq += 1;
                        queue.enqueue(
                            NotificationCard::new(
                                format!("builtin-{now_secs}-{card_seq}"),
                                NotificationSource::Reminder,
                                kind.title().to_string(),
                                Some(kind.body().to_string()),
                            ),
                            now_ms,
                        );
                    }
                }
            }

            // 2. SQLite Custom Reminders & Action Center Mirrored Notifications (1 Hz)
            if one_hz_tick_fired {
                match state.db.get_due_reminders(now_secs).await {
                    Ok(due) => {
                        for record in due {
                            let next_fire = match compute_next_after_fire(&record, now_secs) {
                                Ok(n) => n,
                                Err(err) => {
                                    tracing::warn!(
                                        reminder_id = record.id,
                                        %err,
                                        "Failed to compute next fire time for Custom Reminder; disabling"
                                    );
                                    None
                                }
                            };
                            if let Err(err) = state
                                .db
                                .mark_reminder_fired(record.id, now_secs, next_fire)
                                .await
                            {
                                tracing::warn!(
                                    reminder_id = record.id,
                                    %err,
                                    "Failed to mark Custom Reminder fired"
                                );
                            }
                            if let Ok(mut queue) = state.notifications.queue.lock() {
                                card_seq += 1;
                                queue.enqueue(
                                    NotificationCard::new(
                                        format!("reminder-{}-{card_seq}", record.id),
                                        NotificationSource::Reminder,
                                        record.title,
                                        record.body,
                                    ),
                                    now_ms,
                                );
                            }
                        }
                    }
                    Err(err) => {
                        tracing::warn!(%err, "Failed to poll due Custom Reminders");
                    }
                }

                if settings.notifications.action_center_mirroring
                    && action_center.capability_status() == ActionCenterStatus::Available
                {
                    let bridge = std::sync::Arc::clone(&action_center);
                    let toasts = tokio::task::spawn_blocking(move || bridge.poll_new_notifications())
                        .await
                        .unwrap_or_default();
                    if !toasts.is_empty() {
                        if let Ok(mut queue) = state.notifications.queue.lock() {
                            for toast in toasts {
                                card_seq += 1;
                                queue.enqueue_mirrored(
                                    NotificationCard {
                                        card_id: format!("ac-{}-{card_seq}", toast.os_id),
                                        source: NotificationSource::ActionCenter,
                                        title: toast.title,
                                        body: toast.body,
                                        app_name: toast.app_name,
                                    },
                                    toast.app_aumid.as_deref(),
                                    &settings.notifications.ignored_apps,
                                    now_ms,
                                );
                            }
                        }
                    }
                }
            }

            // 3. Advance priority FIFO queue with uniform 3s typing-pause / 60s deferral cap
            let idle_ms = effective_idle_ms(
                now_ms,
                settings.input_tracking.enabled,
                state.raw_input.counters().last_input_ms(),
                &idle_probe,
            );
            let tick_events = state
                .notifications
                .queue
                .lock()
                .map(|mut queue| {
                    queue.tick(
                        now_ms,
                        idle_ms,
                        settings.notifications.respect_typing_pause,
                        settings.notifications.card_duration_secs,
                    )
                })
                .unwrap_or_default();

            if let Some(expired_id) = tick_events.expired {
                emit_notification_expire(&app, expired_id);
            }

            if let Some(shown_card) = tick_events.shown {
                emit_notification_card(&app, shown_card.clone());

                if should_log_notification(
                    shown_card.source,
                    settings.notifications.log_mirrored_notifications,
                ) {
                    if let Err(err) = state
                        .db
                        .log_notification_and_prune(
                            shown_card.source.as_db_str().to_string(),
                            shown_card.app_name,
                            shown_card.title,
                            shown_card.body,
                            now_secs,
                            settings.notifications.retention_days,
                            settings.notifications.retention_max_rows,
                        )
                        .await
                    {
                        tracing::warn!(%err, "Failed to log notification history");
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
    fn built_in_reminders_fire_at_configured_interval_and_reset_on_settings_change() {
        let mut settings = NotificationSettings {
            hydration_enabled: true,
            hydration_interval_mins: 1, // 60_000 ms
            break_enabled: false,
            ..Default::default()
        };

        let mut scheduler = BuiltInReminderScheduler::new(&settings, 0);
        assert!(scheduler.tick(30_000).is_empty());

        // Reaches 60_000 ms -> fires Hydration once
        assert_eq!(scheduler.tick(60_000), vec![BuiltInReminderKind::Hydration]);

        // Advance 40s (20s remaining), then edit hydration interval to 2 mins -> resets cleanly
        assert!(scheduler.tick(100_000).is_empty());
        settings.hydration_interval_mins = 2;
        scheduler.sync_settings(&settings, 100_000);

        // 60s later (only 1 min elapsed out of new 2-min interval) -> does not fire yet
        assert!(scheduler.tick(160_000).is_empty());
        // Another 60s later -> fires at 2 mins
        assert_eq!(scheduler.tick(220_000), vec![BuiltInReminderKind::Hydration]);
    }

    #[test]
    fn built_in_reminders_clamp_sleep_wake_delta_so_no_burst_fires() {
        let settings = NotificationSettings {
            hydration_enabled: true,
            hydration_interval_mins: 1, // 60_000 ms
            break_enabled: true,
            break_interval_mins: 2, // 120_000 ms
            ..Default::default()
        };

        let mut scheduler = BuiltInReminderScheduler::new(&settings, 1_000);

        // Simulate 4-hour system sleep (14_400_000 ms jump)
        let wake_ts = 1_000 + 4 * 3_600 * 1_000;
        let fired = scheduler.tick(wake_ts);

        // Delta clamped to 60_000 ms: Hydration fires at most ONCE; Break (120_000 ms) has 60s left
        assert_eq!(fired, vec![BuiltInReminderKind::Hydration]);

        // Immediately ticking 1s later must NOT fire any backlog burst
        assert!(scheduler.tick(wake_ts + 1_000).is_empty());
    }

    #[test]
    fn once_and_interval_custom_reminders_compute_expected_fire_times() {
        let now = 1_700_000_000;

        let once_input = ReminderInput {
            id: None,
            title: "Standup".to_string(),
            body: None,
            schedule_type: ScheduleType::Once,
            schedule_expr: Some("2026-06-01T15:30:00Z".to_string()),
            timezone: None,
            next_fire_at: None,
            interval_secs: None,
            is_enabled: true,
        };
        let once_ts = compute_next_fire_at(&once_input, now).unwrap();
        assert_eq!(once_ts, 1_780_327_800);

        let interval_input = ReminderInput {
            id: None,
            title: "Posture check".to_string(),
            body: None,
            schedule_type: ScheduleType::Interval,
            schedule_expr: None,
            timezone: None,
            next_fire_at: None,
            interval_secs: Some(1_800),
            is_enabled: true,
        };
        assert_eq!(compute_next_fire_at(&interval_input, now).unwrap(), now + 1_800);
    }

    #[test]
    fn daily_cron_hhmm_respects_iana_timezone_and_dst_transition() {
        // 2026-03-07 15:00:00 UTC = 2026-03-07 10:00:00 EST (America/New_York, UTC-5)
        let before_dst_utc = DateTime::parse_from_rfc3339("2026-03-07T15:00:00Z")
            .unwrap()
            .timestamp();

        // Schedule "09:30" in America/New_York:
        // Next occurrence is 2026-03-08 09:30 EDT (DST springs forward at 02:00 on 2026-03-08 -> UTC-4)
        // 09:30 EDT = 13:30:00 UTC
        let next_ts =
            compute_next_daily_cron("09:30", Some("America/New_York"), before_dst_utc).unwrap();
        let expected_utc = DateTime::parse_from_rfc3339("2026-03-08T13:30:00Z")
            .unwrap()
            .timestamp();
        assert_eq!(next_ts, expected_utc);
    }

    #[test]
    fn daily_cron_five_field_supports_weekdays_and_steps() {
        // 2026-06-06 is Saturday 12:00:00 UTC
        let sat_noon = DateTime::parse_from_rfc3339("2026-06-06T12:00:00Z")
            .unwrap()
            .timestamp();

        // "0 9 * * 1-5" -> Monday 2026-06-08 09:00:00 UTC
        let next_weekday = compute_next_daily_cron("0 9 * * 1-5", Some("UTC"), sat_noon).unwrap();
        let mon_nine = DateTime::parse_from_rfc3339("2026-06-08T09:00:00Z")
            .unwrap()
            .timestamp();
        assert_eq!(next_weekday, mon_nine);

        // "*/15 * * * *" from 12:00:00 -> 12:15:00 UTC
        let next_quarter = compute_next_daily_cron("*/15 * * * *", Some("UTC"), sat_noon).unwrap();
        assert_eq!(next_quarter, sat_noon + 15 * 60);

        // Regression test: Sunday 23:50 UTC -> Monday 00:15 UTC must not jump past 00:15
        let sun_late = DateTime::parse_from_rfc3339("2026-06-07T23:50:00Z")
            .unwrap()
            .timestamp();
        let mon_early = DateTime::parse_from_rfc3339("2026-06-08T00:15:00Z")
            .unwrap()
            .timestamp();
        assert_eq!(
            compute_next_daily_cron("15 0 * * 1", Some("UTC"), sun_late).unwrap(),
            mon_early
        );
    }

    #[test]
    fn invalid_daily_cron_or_timezone_returns_error() {
        assert!(compute_next_daily_cron("25:99", Some("UTC"), 1_700_000_000).is_err());
        assert!(compute_next_daily_cron("09:00", Some("Mars/Olympus"), 1_700_000_000).is_err());
    }

    #[test]
    fn once_reminder_rejects_past_timestamp_when_enabled_but_allows_disabling() {
        let now = 1_700_000_000;
        let past_enabled = ReminderInput {
            id: None,
            title: "Past".to_string(),
            body: None,
            schedule_type: ScheduleType::Once,
            schedule_expr: None,
            timezone: None,
            next_fire_at: Some(now - 60),
            interval_secs: None,
            is_enabled: true,
        };
        assert!(compute_next_fire_at(&past_enabled, now).is_err());

        let mut past_disabled = past_enabled.clone();
        past_disabled.is_enabled = false;
        assert_eq!(compute_next_fire_at(&past_disabled, now).unwrap(), now - 60);

        let mut future_enabled = past_enabled;
        future_enabled.next_fire_at = Some(now + 300);
        assert_eq!(compute_next_fire_at(&future_enabled, now).unwrap(), now + 300);
    }
}
