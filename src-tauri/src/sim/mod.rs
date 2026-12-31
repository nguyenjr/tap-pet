pub mod catalog;
pub mod companion;
pub mod rpg;

pub const SIM_TICK_INTERVAL_MS: i64 = 500;
/// Maximum elapsed delta processed per wakeup; prevents simulating hours of offline combat
/// when Windows resumes from sleep/hibernation.
pub const MAX_SIM_DELTA_MS: i64 = 1_500;

/// Pure sleep/wake delta clamper for the 2 Hz simulation loop.
#[derive(Debug, Clone, Default)]
pub struct SimDeltaClamper {
    last_tick_ms: Option<i64>,
}

impl SimDeltaClamper {
    pub const fn new() -> Self {
        Self { last_tick_ms: None }
    }

    /// Records the current wall-clock timestamp and returns the number of 2 Hz ticks
    /// to execute (`0` or `1`, never bursting on sleep/wake resume).
    pub fn ticks_for_now(&mut self, now_ms: i64) -> u32 {
        let Some(prev) = self.last_tick_ms else {
            self.last_tick_ms = Some(now_ms);
            return 1;
        };

        if now_ms < prev {
            // Clock jumped backwards; reset baseline safely
            self.last_tick_ms = Some(now_ms);
            return 0;
        }

        let elapsed = now_ms - prev;
        if elapsed < SIM_TICK_INTERVAL_MS {
            return 0;
        }

        self.last_tick_ms = Some(now_ms);
        let clamped = elapsed.min(MAX_SIM_DELTA_MS);
        // Never simulate more than 1 tick per wakeup even after hours of sleep.
        if clamped >= SIM_TICK_INTERVAL_MS {
            1
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_wake_delta_clamping_never_bursts_offline_combat_ticks() {
        let mut clamper = SimDeltaClamper::new();
        assert_eq!(clamper.ticks_for_now(10_000), 1);

        // Sub-interval jitter does not double-tick
        assert_eq!(clamper.ticks_for_now(10_200), 0);

        // Normal 500ms tick
        assert_eq!(clamper.ticks_for_now(10_500), 1);

        // 8 hours of Windows sleep -> clamped to 1 tick (zero offline burst)
        let eight_hours_ms = 8 * 60 * 60 * 1_000;
        assert_eq!(clamper.ticks_for_now(10_500 + eight_hours_ms), 1);

        // Clock moving backwards resets safely without panicking or ticking
        assert_eq!(clamper.ticks_for_now(10_000), 0);
    }
}
