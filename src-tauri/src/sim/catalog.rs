use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::traits::RngSource;

pub const STANDARD_LOOT_DROP_RATE: f64 = 0.08;
pub const BOSS_LOOT_DROP_RATE: f64 = 1.0;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentType {
    Weapon,
    Charm,
}

impl EquipmentType {
    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::Weapon => "weapon",
            Self::Charm => "charm",
        }
    }

    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "weapon" => Some(Self::Weapon),
            "charm" => Some(Self::Charm),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default, TS)]
#[serde(default)]
pub struct StatBonus {
    pub attack_bonus: i32,
    pub defense_bonus: i32,
    pub hp_bonus: i32,
    pub crit_bonus: f64,
}

impl StatBonus {
    pub const fn new(attack_bonus: i32, defense_bonus: i32, hp_bonus: i32, crit_bonus: f64) -> Self {
        Self {
            attack_bonus,
            defense_bonus,
            hp_bonus,
            crit_bonus,
        }
    }

    pub fn combine(self, other: Self) -> Self {
        Self {
            attack_bonus: self.attack_bonus + other.attack_bonus,
            defense_bonus: self.defense_bonus + other.defense_bonus,
            hp_bonus: self.hp_bonus + other.hp_bonus,
            crit_bonus: self.crit_bonus + other.crit_bonus,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CatalogItem {
    pub item_id: &'static str,
    pub name: &'static str,
    pub item_type: EquipmentType,
    pub min_wave: u32,
    pub max_wave: Option<u32>,
    pub bonuses: StatBonus,
}

const V1_EQUIPMENT_CATALOG: &[CatalogItem] = &[
    // Tier 1: Waves 1–5
    CatalogItem {
        item_id: "weapon_wooden_twig",
        name: "Wooden Twig",
        item_type: EquipmentType::Weapon,
        min_wave: 1,
        max_wave: Some(5),
        bonuses: StatBonus::new(2, 0, 0, 0.0),
    },
    CatalogItem {
        item_id: "weapon_copper_claw",
        name: "Copper Claw",
        item_type: EquipmentType::Weapon,
        min_wave: 1,
        max_wave: Some(5),
        bonuses: StatBonus::new(4, 0, 0, 0.01),
    },
    CatalogItem {
        item_id: "charm_pebble_pendant",
        name: "Pebble Pendant",
        item_type: EquipmentType::Charm,
        min_wave: 1,
        max_wave: Some(5),
        bonuses: StatBonus::new(0, 1, 10, 0.0),
    },
    CatalogItem {
        item_id: "charm_lucky_clover",
        name: "Lucky Clover",
        item_type: EquipmentType::Charm,
        min_wave: 1,
        max_wave: Some(5),
        bonuses: StatBonus::new(0, 1, 0, 0.02),
    },
    // Tier 2: Waves 6–15
    CatalogItem {
        item_id: "weapon_iron_fang",
        name: "Iron Fang",
        item_type: EquipmentType::Weapon,
        min_wave: 6,
        max_wave: Some(15),
        bonuses: StatBonus::new(8, 0, 0, 0.02),
    },
    CatalogItem {
        item_id: "weapon_pixel_blade",
        name: "Pixel Blade",
        item_type: EquipmentType::Weapon,
        min_wave: 6,
        max_wave: Some(15),
        bonuses: StatBonus::new(11, 0, 15, 0.0),
    },
    CatalogItem {
        item_id: "charm_bronze_buckler",
        name: "Bronze Buckler",
        item_type: EquipmentType::Charm,
        min_wave: 6,
        max_wave: Some(15),
        bonuses: StatBonus::new(0, 4, 25, 0.0),
    },
    CatalogItem {
        item_id: "charm_amber_amulet",
        name: "Amber Amulet",
        item_type: EquipmentType::Charm,
        min_wave: 6,
        max_wave: Some(15),
        bonuses: StatBonus::new(2, 2, 0, 0.03),
    },
    // Tier 3: Waves 16+
    CatalogItem {
        item_id: "weapon_starlight_edge",
        name: "Starlight Edge",
        item_type: EquipmentType::Weapon,
        min_wave: 16,
        max_wave: None,
        bonuses: StatBonus::new(18, 0, 0, 0.04),
    },
    CatalogItem {
        item_id: "weapon_chrono_sabre",
        name: "Chrono Sabre",
        item_type: EquipmentType::Weapon,
        min_wave: 16,
        max_wave: None,
        bonuses: StatBonus::new(22, 0, 30, 0.03),
    },
    CatalogItem {
        item_id: "charm_aegis_prism",
        name: "Aegis Prism",
        item_type: EquipmentType::Charm,
        min_wave: 16,
        max_wave: None,
        bonuses: StatBonus::new(0, 8, 60, 0.0),
    },
    CatalogItem {
        item_id: "charm_celestial_bell",
        name: "Celestial Bell",
        item_type: EquipmentType::Charm,
        min_wave: 16,
        max_wave: None,
        bonuses: StatBonus::new(5, 5, 40, 0.05),
    },
];

pub const fn catalog_items() -> &'static [CatalogItem] {
    V1_EQUIPMENT_CATALOG
}

pub fn find_catalog_item(item_id: &str) -> Option<&'static CatalogItem> {
    V1_EQUIPMENT_CATALOG
        .iter()
        .find(|item| item.item_id == item_id)
}

/// Returns the Equipment items eligible to drop on `wave`.
pub fn items_for_wave(wave: u32) -> Vec<&'static CatalogItem> {
    let w = wave.max(1);
    V1_EQUIPMENT_CATALOG
        .iter()
        .filter(|item| w >= item.min_wave && item.max_wave.map(|max| w <= max).unwrap_or(true))
        .collect()
}

/// Rolls an Equipment loot drop for `wave` using deterministic `rng`.
/// Boss Waves guarantee a 100% drop; standard Waves roll against an 8% drop chance.
pub fn roll_loot_drop(
    wave: u32,
    is_boss: bool,
    rng: &mut dyn RngSource,
) -> Option<&'static CatalogItem> {
    let chance = if is_boss {
        BOSS_LOOT_DROP_RATE
    } else {
        STANDARD_LOOT_DROP_RATE
    };

    if !is_boss && rng.next_f64() >= chance {
        return None;
    }

    let pool = items_for_wave(wave);
    if pool.is_empty() {
        return None;
    }
    let idx = (rng.next_u64() as usize) % pool.len();
    Some(pool[idx])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traits::SplitMix64Rng;
    use std::collections::HashSet;

    #[test]
    fn catalog_contains_unique_ids_across_all_three_wave_tiers() {
        let items = catalog_items();
        assert_eq!(items.len(), 12);

        let ids: HashSet<&str> = items.iter().map(|i| i.item_id).collect();
        assert_eq!(ids.len(), items.len());

        assert_eq!(items_for_wave(1).len(), 4);
        assert_eq!(items_for_wave(5).len(), 4);
        assert_eq!(items_for_wave(6).len(), 4);
        assert_eq!(items_for_wave(15).len(), 4);
        assert_eq!(items_for_wave(16).len(), 4);
        assert_eq!(items_for_wave(50).len(), 4);
    }

    #[test]
    fn boss_waves_always_drop_tier_appropriate_equipment_with_seeded_rng() {
        let mut rng = SplitMix64Rng::seeded(42);
        for wave in [5, 10, 15, 20, 25] {
            let item = roll_loot_drop(wave, true, &mut rng)
                .expect("boss wave must guarantee a loot drop");
            assert!(wave >= item.min_wave);
            if let Some(max) = item.max_wave {
                assert!(wave <= max);
            }
        }
    }

    #[test]
    fn standard_wave_loot_drop_rate_tracks_eight_percent_over_seeded_trials() {
        let mut rng = SplitMix64Rng::seeded(1337);
        let trials = 5_000;
        let mut drops = 0;
        for _ in 0..trials {
            if let Some(item) = roll_loot_drop(3, false, &mut rng) {
                assert_eq!(item.min_wave, 1);
                drops += 1;
            }
        }
        let rate = (drops as f64) / (trials as f64);
        assert!(
            (0.065..=0.095).contains(&rate),
            "expected ~8% drop rate, got {rate:.4} ({drops}/{trials})"
        );
    }
}
