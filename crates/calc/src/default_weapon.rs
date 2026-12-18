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

#[cfg(test)]
mod tests {
    use super::*;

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
