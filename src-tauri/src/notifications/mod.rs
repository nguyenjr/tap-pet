pub mod action_center;
pub mod reminders;

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ipc::types::NotificationCard;
use crate::traits::IdleProbe;

/// Minimum idle duration (ms) before dequeuing a notification when `respect_typing_pause` is enabled.
pub const TYPING_PAUSE_THRESHOLD_MS: u64 = 3_000;

/// Maximum deferral cap (ms) under continuous typing so no notification is ever starved.
pub const MAX_DEFERRAL_MS: i64 = 60_000;

/// Origin category for an Overlay notification card and `notification_log` entry.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum NotificationSource {
    Reminder,
    RpgMilestone,
    ActionCenter,
    System,
}

impl NotificationSource {
    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::Reminder => "reminder",
            Self::RpgMilestone => "rpg_milestone",
            Self::ActionCenter => "action_center",
            Self::System => "system",
        }
    }

    pub const fn is_high_priority(self) -> bool {
        matches!(self, Self::Reminder | Self::RpgMilestone | Self::System)
    }
}

/// Returns whether a shown notification should be persisted to `notification_log`.
///
/// Mirrored Notifications (`ActionCenter`) are only logged when the user explicitly opts in
/// via `log_mirrored_notifications: true`.
pub const fn should_log_notification(
    source: NotificationSource,
    log_mirrored_notifications: bool,
) -> bool {
    match source {
        NotificationSource::ActionCenter => log_mirrored_notifications,
        NotificationSource::Reminder
        | NotificationSource::RpgMilestone
        | NotificationSource::System => true,
    }
}

/// Computes the effective idle duration (ms) for typing-pause gating.
///
/// Uses lock-free `last_input_ms` from Raw Input when `input_tracking_enabled` is `true`,
/// and falls back to `IdleProbe::idle_ms()` (`Win32IdleProbe` / `GetLastInputInfo`) when `false`.
pub fn effective_idle_ms(
    now_ms: i64,
    input_tracking_enabled: bool,
    last_input_ms: i64,
    idle_probe: &dyn IdleProbe,
) -> u64 {
    if input_tracking_enabled {
        if last_input_ms <= 0 {
            u64::MAX
        } else {
            now_ms.saturating_sub(last_input_ms).max(0) as u64
        }
    } else {
        idle_probe.idle_ms()
    }
}

/// Returns `true` if a Mirrored Notification's AUMID or display name matches any pattern
/// in `ignored_apps` (case-insensitive exact or substring match).
pub fn is_app_ignored(
    ignored_apps: &[String],
    aumid: Option<&str>,
    display_name: Option<&str>,
) -> bool {
    let aumid_lower = aumid.map(|s| s.to_ascii_lowercase());
    let name_lower = display_name.map(|s| s.to_ascii_lowercase());

    for raw_pattern in ignored_apps {
        let pattern = raw_pattern.trim();
        if pattern.is_empty() {
            continue;
        }
        let pattern_lower = pattern.to_ascii_lowercase();
        if let Some(ref a) = aumid_lower {
            if a.contains(&pattern_lower) {
                return true;
            }
        }
        if let Some(ref n) = name_lower {
            if n.contains(&pattern_lower) {
                return true;
            }
        }
    }
    false
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct QueuedNotification {
    card: NotificationCard,
    enqueued_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActiveNotification {
    card: NotificationCard,
    shown_at_ms: i64,
    expires_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SnoozedNotification {
    card: NotificationCard,
    fire_at_ms: i64,
}

/// Output produced by a single `NotificationQueue::tick` evaluation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueueTickEvents {
    pub expired: Option<String>,
    pub shown: Option<NotificationCard>,
}

/// Pure priority FIFO notification queue showing at most 1 active `NotificationCard` at a time.
///
/// `Reminder`, `RpgMilestone`, and `System` notifications are prioritized ahead of
/// `ActionCenter` Mirrored Notifications. Dequeuing obeys the uniform 3-second typing-pause
/// gate with a 60-second maximum deferral cap.
#[derive(Debug, Default)]
pub struct NotificationQueue {
    active: Option<ActiveNotification>,
    high_priority: VecDeque<QueuedNotification>,
    low_priority: VecDeque<QueuedNotification>,
    snoozed: Vec<SnoozedNotification>,
}

impl NotificationQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_card(&self) -> Option<&NotificationCard> {
        self.active.as_ref().map(|a| &a.card)
    }

    pub fn pending_len(&self) -> usize {
        self.high_priority.len() + self.low_priority.len()
    }

    /// Enqueues a notification card into the appropriate priority FIFO lane.
    pub fn enqueue(&mut self, card: NotificationCard, now_ms: i64) {
        let entry = QueuedNotification {
            card,
            enqueued_at_ms: now_ms,
        };
        if entry.card.source.is_high_priority() {
            self.high_priority.push_back(entry);
        } else {
            self.low_priority.push_back(entry);
        }
    }

    /// Enqueues a Mirrored Notification if its source app is not in `ignored_apps`.
    /// Returns `true` if enqueued, `false` if filtered out.
    pub fn enqueue_mirrored(
        &mut self,
        card: NotificationCard,
        aumid: Option<&str>,
        ignored_apps: &[String],
        now_ms: i64,
    ) -> bool {
        if is_app_ignored(ignored_apps, aumid, card.app_name.as_deref()) {
            return false;
        }
        self.enqueue(card, now_ms);
        true
    }

    /// Dismisses the active card if its `card_id` matches.
    /// Returns `true` when the active card was dismissed.
    pub fn dismiss(&mut self, card_id: &str) -> bool {
        if let Some(ref active) = self.active {
            if active.card.card_id == card_id {
                self.active = None;
                return true;
            }
        }
        false
    }

    /// Dismisses an active `Reminder` card and schedules a one-shot in-memory deferral
    /// after `delay_ms`. Returns `true` when snoozed; returns `false` if no matching
    /// reminder card is active.
    pub fn snooze_active(&mut self, card_id: &str, delay_ms: i64, now_ms: i64) -> bool {
        let Some(ref active) = self.active else {
            return false;
        };
        if active.card.card_id != card_id || active.card.source != NotificationSource::Reminder {
            return false;
        }
        let mut snoozed_card = active.card.clone();
        snoozed_card.card_id = format!("{card_id}-snooze-{now_ms}");
        self.active = None;
        self.snoozed.push(SnoozedNotification {
            card: snoozed_card,
            fire_at_ms: now_ms.saturating_add(delay_ms.max(1_000)),
        });
        true
    }

    fn is_eligible(entry: &QueuedNotification, now_ms: i64, idle_ms: u64, respect_typing_pause: bool) -> bool {
        if !respect_typing_pause {
            return true;
        }
        if idle_ms >= TYPING_PAUSE_THRESHOLD_MS {
            return true;
        }
        now_ms.saturating_sub(entry.enqueued_at_ms) >= MAX_DEFERRAL_MS
    }

    /// Advances expiry and attempts to dequeue the next eligible notification card.
    pub fn tick(
        &mut self,
        now_ms: i64,
        idle_ms: u64,
        respect_typing_pause: bool,
        card_duration_secs: u32,
    ) -> QueueTickEvents {
        let mut events = QueueTickEvents::default();

        // Release any due snoozed reminders back into the normal priority queue so they
        // obey the 3-second typing-pause gate and 60-second max deferral cap.
        let mut remaining_snoozed = Vec::with_capacity(self.snoozed.len());
        let mut due_snoozed = Vec::new();
        for item in self.snoozed.drain(..) {
            if now_ms >= item.fire_at_ms {
                due_snoozed.push(item);
            } else {
                remaining_snoozed.push(item);
            }
        }
        self.snoozed = remaining_snoozed;
        for item in due_snoozed {
            self.enqueue(item.card, now_ms);
        }

        if let Some(ref active) = self.active {
            if now_ms >= active.expires_at_ms {
                events.expired = Some(active.card.card_id.clone());
                self.active = None;
            }
        }

        if self.active.is_some() {
            return events;
        }

        let next_entry = if let Some(front) = self.high_priority.front() {
            if Self::is_eligible(front, now_ms, idle_ms, respect_typing_pause) {
                self.high_priority.pop_front()
            } else if let Some(low_front) = self.low_priority.front() {
                // Never starve a low-priority card past the 60s deferral cap.
                if now_ms.saturating_sub(low_front.enqueued_at_ms) >= MAX_DEFERRAL_MS {
                    self.low_priority.pop_front()
                } else {
                    None
                }
            } else {
                None
            }
        } else if let Some(low_front) = self.low_priority.front() {
            if Self::is_eligible(low_front, now_ms, idle_ms, respect_typing_pause) {
                self.low_priority.pop_front()
            } else {
                None
            }
        } else {
            None
        };

        if let Some(entry) = next_entry {
            let duration_ms = i64::from(card_duration_secs.max(1)) * 1_000;
            let card = entry.card;
            self.active = Some(ActiveNotification {
                card: card.clone(),
                shown_at_ms: now_ms,
                expires_at_ms: now_ms.saturating_add(duration_ms),
            });
            events.shown = Some(card);
        }

        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubIdleProbe(u64);

    impl IdleProbe for StubIdleProbe {
        fn idle_ms(&self) -> u64 {
            self.0
        }
    }

    fn make_card(id: &str, source: NotificationSource, app_name: Option<&str>) -> NotificationCard {
        NotificationCard {
            card_id: id.to_string(),
            source,
            title: format!("Title {id}"),
            body: Some(format!("Body {id}")),
            app_name: app_name.map(|s| s.to_string()),
        }
    }

    #[test]
    fn priority_fifo_shows_reminders_and_milestones_ahead_of_action_center_one_at_a_time() {
        let mut queue = NotificationQueue::new();
        queue.enqueue(make_card("ac-1", NotificationSource::ActionCenter, Some("Slack")), 1_000);
        queue.enqueue(make_card("rem-1", NotificationSource::Reminder, None), 1_010);
        queue.enqueue(make_card("rpg-1", NotificationSource::RpgMilestone, None), 1_020);
        queue.enqueue(make_card("ac-2", NotificationSource::ActionCenter, Some("Teams")), 1_030);

        // First tick shows rem-1 (high-priority FIFO ahead of ac-1)
        let ev1 = queue.tick(2_000, 10_000, true, 8);
        assert_eq!(ev1.shown.as_ref().map(|c| c.card_id.as_str()), Some("rem-1"));
        assert_eq!(ev1.expired, None);

        // While rem-1 is active, subsequent tick does not show another card
        let ev_busy = queue.tick(5_000, 10_000, true, 8);
        assert_eq!(ev_busy.shown, None);
        assert_eq!(ev_busy.expired, None);

        // Dismissing rem-1 allows rpg-1 next
        assert!(queue.dismiss("rem-1"));
        let ev2 = queue.tick(5_100, 10_000, true, 8);
        assert_eq!(ev2.shown.as_ref().map(|c| c.card_id.as_str()), Some("rpg-1"));

        // Expiry after 8s advances to ac-1
        let ev3 = queue.tick(13_100, 10_000, true, 8);
        assert_eq!(ev3.expired.as_deref(), Some("rpg-1"));
        assert_eq!(ev3.shown.as_ref().map(|c| c.card_id.as_str()), Some("ac-1"));

        // Dismissing ac-1 advances to ac-2
        assert!(queue.dismiss("ac-1"));
        let ev4 = queue.tick(13_200, 10_000, true, 8);
        assert_eq!(ev4.shown.as_ref().map(|c| c.card_id.as_str()), Some("ac-2"));
        assert_eq!(queue.pending_len(), 0);
    }

    #[test]
    fn typing_pause_defers_under_3s_idle_and_releases_at_3s() {
        let mut queue = NotificationQueue::new();
        queue.enqueue(make_card("rem-1", NotificationSource::Reminder, None), 10_000);

        // Active typing: idle 500ms < 3000ms -> deferred
        let ev_defer1 = queue.tick(10_500, 500, true, 8);
        assert_eq!(ev_defer1.shown, None);

        // Still under 3000ms (2999ms) -> deferred
        let ev_defer2 = queue.tick(12_999, 2_999, true, 8);
        assert_eq!(ev_defer2.shown, None);

        // Idle reaches 3000ms -> shown immediately
        let ev_show = queue.tick(13_000, 3_000, true, 8);
        assert_eq!(ev_show.shown.as_ref().map(|c| c.card_id.as_str()), Some("rem-1"));
    }

    #[test]
    fn typing_pause_enforces_60s_max_deferral_cap_under_continuous_typing() {
        let mut queue = NotificationQueue::new();
        queue.enqueue(make_card("rem-cap", NotificationSource::Reminder, None), 100_000);

        // Continuous typing (idle = 100ms) at 59.999s -> still deferred
        let ev_before = queue.tick(159_999, 100, true, 8);
        assert_eq!(ev_before.shown, None);

        // At exactly enqueued_at + 60_000ms -> force-shown despite active typing
        let ev_cap = queue.tick(160_000, 100, true, 8);
        assert_eq!(
            ev_cap.shown.as_ref().map(|c| c.card_id.as_str()),
            Some("rem-cap")
        );
    }

    #[test]
    fn typing_pause_disabled_shows_immediately_even_while_typing() {
        let mut queue = NotificationQueue::new();
        queue.enqueue(make_card("rem-now", NotificationSource::Reminder, None), 1_000);

        let ev = queue.tick(1_050, 50, false, 8);
        assert_eq!(ev.shown.as_ref().map(|c| c.card_id.as_str()), Some("rem-now"));
    }

    #[test]
    fn effective_idle_uses_last_input_when_tracking_enabled_and_falls_back_to_idle_probe_when_disabled() {
        let probe = StubIdleProbe(4_200);

        // Tracking enabled: uses now_ms - last_input_ms (1_500ms) instead of probe
        assert_eq!(effective_idle_ms(10_000, true, 8_500, &probe), 1_500);

        // Tracking enabled with no recorded input yet (0): treated as idle
        assert_eq!(effective_idle_ms(10_000, true, 0, &probe), u64::MAX);

        // Tracking disabled: falls back to IdleProbe (Win32 GetLastInputInfo)
        assert_eq!(effective_idle_ms(10_000, false, 9_900, &probe), 4_200);
    }

    #[test]
    fn ignored_apps_filters_case_insensitively_by_aumid_or_display_name() {
        let ignored = vec![
            "Microsoft.Teams".to_string(),
            "  discord  ".to_string(),
            "".to_string(),
        ];

        assert!(is_app_ignored(
            &ignored,
            Some("MSTeams_8wekyb3d8bbwe!microsoft.teams"),
            Some("Teams"),
        ));
        assert!(is_app_ignored(
            &ignored,
            Some("com.squirrel.Discord.Discord"),
            Some("Discord"),
        ));
        assert!(!is_app_ignored(
            &ignored,
            Some("com.slack.Slack"),
            Some("Slack"),
        ));

        let mut queue = NotificationQueue::new();
        let filtered = queue.enqueue_mirrored(
            make_card("ac-ignored", NotificationSource::ActionCenter, Some("Discord")),
            Some("com.squirrel.Discord.Discord"),
            &ignored,
            1_000,
        );
        assert!(!filtered);
        assert_eq!(queue.pending_len(), 0);

        let allowed = queue.enqueue_mirrored(
            make_card("ac-allowed", NotificationSource::ActionCenter, Some("Slack")),
            Some("com.slack.Slack"),
            &ignored,
            1_000,
        );
        assert!(allowed);
        assert_eq!(queue.pending_len(), 1);
    }

    #[test]
    fn mirrored_notification_logging_respects_opt_in_flag() {
        assert!(!should_log_notification(NotificationSource::ActionCenter, false));
        assert!(should_log_notification(NotificationSource::ActionCenter, true));
        assert!(should_log_notification(NotificationSource::Reminder, false));
        assert!(should_log_notification(NotificationSource::RpgMilestone, false));
        assert!(should_log_notification(NotificationSource::System, false));
    }

    #[test]
    fn snooze_defers_active_reminder_and_obeys_typing_pause_on_refire() {
        let mut queue = NotificationQueue::new();

        // Non-reminder card cannot be snoozed
        queue.enqueue(
            make_card("ac-1", NotificationSource::ActionCenter, Some("Slack")),
            1_000,
        );
        let ev0 = queue.tick(1_000, 5_000, true, 8);
        assert_eq!(ev0.shown.as_ref().unwrap().card_id, "ac-1");
        assert!(!queue.snooze_active("ac-1", 300_000, 2_000));
        assert!(queue.dismiss("ac-1"));

        // Reminder card can be snoozed for 5 minutes (300_000 ms)
        queue.enqueue(make_card("rem-1", NotificationSource::Reminder, None), 3_000);
        let ev1 = queue.tick(3_000, 5_000, true, 8);
        assert_eq!(ev1.shown.as_ref().unwrap().card_id, "rem-1");
        assert!(queue.snooze_active("rem-1", 300_000, 4_000));
        assert!(queue.active_card().is_none());

        // Before snooze expires -> nothing shown
        let ev2 = queue.tick(300_000, 5_000, true, 8);
        assert!(ev2.shown.is_none());

        // At snooze expiry (304_000 ms) while user is actively typing (idle 500 ms) -> deferred
        let ev3 = queue.tick(304_000, 500, true, 8);
        assert!(ev3.shown.is_none());

        // Once user pauses typing (idle 3_500 ms) -> snoozed reminder shows
        let ev4 = queue.tick(308_000, 3_500, true, 8);
        let shown = ev4.shown.expect("snoozed reminder should show after typing pause");
        assert!(shown.card_id.starts_with("rem-1-snooze-"));
        assert_eq!(shown.source, NotificationSource::Reminder);
    }
}
