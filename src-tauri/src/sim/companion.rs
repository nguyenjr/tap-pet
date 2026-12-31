use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::traits::RngSource;

/// Event-driven Companion Mode action emitted over `companion:action`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CompanionAction {
    PatrolTo { x: f64 },
    Idle,
    Wave,
    Jump,
    ReactToNotification,
}

/// Pure state machine driving Companion Mode ambient patrol and idle transitions at 2 Hz.
#[derive(Debug, Clone)]
pub struct CompanionEngine {
    current_x: f64,
    target_x: f64,
    ticks_until_next_action: u32,
    is_patrolling: bool,
}

impl CompanionEngine {
    pub fn new(initial_x: f64) -> Self {
        let x = initial_x.clamp(0.1, 0.9);
        Self {
            current_x: x,
            target_x: x,
            ticks_until_next_action: 10, // 5 seconds idle before first patrol
            is_patrolling: false,
        }
    }

    pub fn current_x(&self) -> f64 {
        self.current_x
    }

    /// Advances the Companion state machine by 1 tick (500 ms).
    /// Returns `Some(CompanionAction)` only when the directed action changes.
    pub fn tick(&mut self, rng: &mut dyn RngSource) -> Option<CompanionAction> {
        if self.is_patrolling {
            let delta = self.target_x - self.current_x;
            let step = 0.05;
            if delta.abs() <= step {
                self.current_x = self.target_x;
                self.is_patrolling = false;
                // Rest for 4..10 seconds (8..20 ticks)
                self.ticks_until_next_action = 8 + (rng.next_u64() % 13) as u32;
                return Some(CompanionAction::Idle);
            }
            self.current_x += delta.signum() * step;
            return None;
        }

        if self.ticks_until_next_action > 0 {
            self.ticks_until_next_action -= 1;
            return None;
        }

        // 20% chance to do a playful wave/jump, 80% chance to patrol to a new spot
        let roll = rng.next_f64();
        if roll < 0.12 {
            self.ticks_until_next_action = 6;
            return Some(CompanionAction::Wave);
        }
        if roll < 0.20 {
            self.ticks_until_next_action = 6;
            return Some(CompanionAction::Jump);
        }

        // Pick a target at least 0.15 away in [0.1, 0.9]
        let mut next_target = 0.1 + rng.next_f64() * 0.8;
        if (next_target - self.current_x).abs() < 0.15 {
            next_target = if self.current_x > 0.5 { 0.2 } else { 0.8 };
        }
        self.target_x = next_target.clamp(0.1, 0.9);
        self.is_patrolling = true;
        Some(CompanionAction::PatrolTo { x: self.target_x })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traits::SplitMix64Rng;

    #[test]
    fn companion_engine_transitions_between_idle_and_patrol_within_bounds() {
        let mut engine = CompanionEngine::new(0.5);
        let mut rng = SplitMix64Rng::seeded(99);
        let mut saw_patrol = false;
        let mut saw_idle = false;

        for _ in 0..80 {
            if let Some(action) = engine.tick(&mut rng) {
                match action {
                    CompanionAction::PatrolTo { x } => {
                        assert!((0.1..=0.9).contains(&x));
                        saw_patrol = true;
                    }
                    CompanionAction::Idle => saw_idle = true,
                    _ => {}
                }
            }
            assert!((0.1..=0.9).contains(&engine.current_x()));
        }

        assert!(saw_patrol, "expected CompanionEngine to emit PatrolTo");
        assert!(saw_idle, "expected CompanionEngine to return to Idle");
    }
}
