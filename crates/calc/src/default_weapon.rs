//! Verified natural rank/effectiveness for the ordinary default attack family.
//! This is an action contract, not a held-weapon grant verifier or DPS result.
//! A caller must first check the active equipment set, exact weapon categories,
//! and absence of an item-specific displayed grant override.

use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NaturalAttack {
    pub gem: &'static str,
    pub action: &'static str,
    pub rank: u8,
    pub attack_effectiveness_bps: u32,
}

#[derive(serde::Deserialize)]
struct Contract {
    gem: String,
    action: String,
    category: String,
    allowed_offhand: Option<String>,
    ranks: Vec<[u32; 2]>,
}

#[derive(serde::Deserialize)]
struct Data {
    contracts: Vec<Contract>,
    ordinary_weapon_base_aps: std::collections::BTreeMap<String, (String, u32, u64, u64, u32)>,
}

static DATA: LazyLock<Data> = LazyLock::new(|| {
    serde_json::from_str(include_str!("default-weapon-data.json"))
        .expect("pinned default weapon contracts")
});

/// Main-hand ordinary fallback only. `None` offhand means confirmed empty,
/// not an unrecorded or missing capture. An explicit supported Quiver is
/// allowed with Bow; an occupied melee offhand needs separate pairing proof.
/// Natural rank cannot exceed the recorded cap even if the raw curve goes
/// further. No character/gem modifier or free choice of a level is inferred.
pub fn natural_attack(
    main_category: &str,
    known_off_category: Option<&str>,
    character_level: u8,
) -> Option<NaturalAttack> {
    if !(1..=100).contains(&character_level) {
        return None;
    }
    let entry = DATA
        .contracts
        .iter()
        .find(|row| row.category == main_category)?;
    if known_off_category.is_some() && known_off_category != entry.allowed_offhand.as_deref() {
        return None;
    }
    let (index, [_, attack_effectiveness_bps]) = entry
        .ranks
        .iter()
        .enumerate()
        .rfind(|(_, [requirement, _])| *requirement <= u32::from(character_level))?;
    Some(NaturalAttack {
        gem: &entry.gem,
        action: &entry.action,
        rank: u8::try_from(index + 1).ok()?,
        attack_effectiveness_bps: *attack_effectiveness_bps,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BasePhysicalRate {
    pub attacks_per_second_hundredths: u32,
    /// Sum of both hit bounds (in 1/10000 units) × APS (in 1/100 units).
    /// Divide by 2,000,000 to get average Physical contribution per second.
    numerator: u64,
}

impl BasePhysicalRate {
    pub fn physical_per_second(self) -> f64 {
        self.numerator as f64 / 2_000_000.
    }
}

/// One ordinary landed main-weapon hit per completed use (no approach).
/// Unknown/missing weapon rate leaves the hit projection unchanged; the
/// action's allocation/tooltip cast time is never used as a fallback.
pub fn base_physical_rate(
    attack: NaturalAttack,
    weapon_id: &str,
    weapon_category: &str,
    weapon_attack_time_ms: Option<u32>,
    bare_physical: [u64; 2],
) -> Option<BasePhysicalRate> {
    let contract = DATA.contracts.iter().find(|row| row.gem == attack.gem)?;
    if attack.action != contract.action
        || weapon_category != contract.category
        || contract
            .ranks
            .get(usize::from(attack.rank.checked_sub(1)?))?[1]
            != attack.attack_effectiveness_bps
    {
        return None;
    }
    let (category, ms, min, max, aps) = DATA.ordinary_weapon_base_aps.get(weapon_id)?;
    if category != weapon_category
        || weapon_attack_time_ms? != *ms
        || bare_physical != [*min, *max]
        || crate::repeatable_player::weapon_base_aps_hundredths(f64::from(*ms))? != *aps
    {
        return None;
    }
    Some(BasePhysicalRate {
        attacks_per_second_hundredths: *aps,
        numerator: min
            .checked_add(*max)?
            .checked_mul(u64::from(attack.attack_effectiveness_bps))?
            .checked_mul(u64::from(*aps))?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pinned_weapon_base_time_drives_the_rate() {
        let bow = natural_attack("Bows", None, 90).unwrap();
        let id = "Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow1";
        let dps = base_physical_rate(bow, id, "Bows", Some(833), [6, 9]).unwrap();
        assert_eq!(dps.attacks_per_second_hundredths, 120);
        assert_eq!(dps.physical_per_second(), 28.08);
        assert!(base_physical_rate(bow, id, "Bows", None, [6, 9]).is_none());
        assert!(base_physical_rate(bow, id, "Bows", Some(1000), [6, 9]).is_none());
        assert!(base_physical_rate(bow, id, "Bows", Some(833), [7, 9]).is_none());
        assert!(base_physical_rate(bow, "unverified", "Bows", Some(833), [6, 9]).is_none());
        let mace = natural_attack("One Hand Maces", None, 90).unwrap();
        assert!(base_physical_rate(mace, id, "Bows", Some(833), [6, 9]).is_none());
    }

    #[test]
    fn supported_ordinary_pairs_get_their_own_ids_and_verified_natural_rank() {
        for (category, action) in [
            ("Bows", "MeleeBowPlayer"),
            ("One Hand Maces", "Melee1HMacePlayer"),
            ("Two Hand Maces", "Melee2HMacePlayer"),
            ("Quarterstaves", "MeleeQuarterstaffPlayer"),
        ] {
            let lvl90 = natural_attack(category, None, 90).unwrap();
            assert_eq!(lvl90.action, action);
            assert_eq!(lvl90.rank, 20);
            assert_eq!(lvl90.attack_effectiveness_bps, 31_200);
            assert_eq!(natural_attack(category, None, 100), Some(lvl90));
            assert_eq!(natural_attack(category, None, 36).unwrap().rank, 10);
            assert_eq!(natural_attack(category, None, 35).unwrap().rank, 9);
            assert_eq!(
                natural_attack(category, None, 1)
                    .unwrap()
                    .attack_effectiveness_bps,
                10_000
            );
            assert!(natural_attack(category, Some("One Hand Maces"), 90).is_none());
        }
        assert_eq!(
            natural_attack("Bows", Some("Quivers"), 90),
            natural_attack("Bows", None, 90)
        );
        assert!(natural_attack("Crossbows", None, 90).is_none());
        assert!(natural_attack("Traps", None, 90).is_none());
        assert!(natural_attack("Bows", None, 0).is_none());
    }
}
