//! Exact consequence families from the verified native currency descriptions.
//! These are conditional on the server accepting the input and selecting the
//! branch; an accepted target or a distribution cannot be inferred. A terminal
//! hypothetical destruction is not a portable equipment item or a recipe.
use super::{CurrencyEvidence, Hazard, HazardScope, Item, LoadError, Pool, inspect_hazard};
use rusqlite::Connection;
use serde_json::Value;

pub const CHANCE_PROTECTION: &str = "Metadata/Items/Currency/OmenOnChanceNotDestroy";
pub const RULESET: &str = "poe2-1.0.0.4-conditional-hazard-consequences-v1";

pub(super) fn load_chance_protection(db: &Connection) -> Result<CurrencyEvidence, LoadError> {
    let (name, json): (String, String) = db.query_row(
        "SELECT name,detail_json FROM entries WHERE id=?1 AND category='Omen'",
        [CHANCE_PROTECTION],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let d: Value = serde_json::from_str(&json)?;
    let description = d["properties"]["description"]
        .as_str()
        .ok_or("Missing Chance Omen description")?;
    let help = d["properties"]["directions"]
        .as_str()
        .ok_or("Missing Chance Omen instructions")?;
    if d["state"] != "released"
        || description.split_whitespace().collect::<Vec<_>>().join(" ")
            != "While this item is active in your inventory your next Orb of Chance will not destroy the Item"
        || help
            != "Right click this item in your inventory to set it to be active. This item is consumed when triggered."
    {
        return Err("Unverified Chance Omen semantics".into());
    }
    Ok(CurrencyEvidence {
        native_id: CHANCE_PROTECTION.into(),
        name,
        description: description.into(),
        help: help.into(),
    })
}

/// No implicit inference about the player's actual inventory or active Omens.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OmenScenario {
    Unspecified,
    NoActiveOmen,
    SoleChanceProtection,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Outcome {
    pub id: &'static str,
    pub label: &'static str,
    pub consequence: &'static str,
    pub survives: bool,
}

const DESTROYED: Outcome = Outcome {
    id: "destroyed",
    label: "Destroyed",
    consequence: "No item survives this outcome. The preview does not delete anything.",
    survives: false,
};
const UNIQUE: Outcome = Outcome {
    id: "unique_upgrade",
    label: "Unique upgrade",
    consequence: "A Unique item survives; its exact eligible identity and rolls are unverified.",
    survives: true,
};
const MODIFIED: Outcome = Outcome {
    id: "modified_corrupted",
    label: "Corrupted item modified",
    consequence: "The target survives with unpredictable modification; the exact corruption state is unverified.",
    survives: true,
};
const CORRUPTED: Outcome = Outcome {
    id: "corruption",
    label: "Corrupted item",
    consequence: "A successful item corruption produces a corrupted result; exact modifiers, sockets and other effects are unverified.",
    survives: true,
};
const PROTECTED: Outcome = Outcome {
    id: "destruction_prevented",
    label: "Destruction prevented",
    consequence: "The Omen explicitly prevents destruction. An exact surviving item or Omen consumption sequence is not asserted.",
    survives: true,
};

#[derive(Debug)]
pub struct Inspection {
    pub outcomes: Vec<Outcome>,
    pub note: &'static str,
    pub protection: Option<CurrencyEvidence>,
}

/// Reports *currency-description families*, not a target-specific exhaustive
/// roll table. Unknown or blocked scopes never become a valid crafting recipe.
pub fn inspect(
    pool: &Pool,
    item: &Item,
    hazard: Hazard,
    omen: OmenScenario,
) -> Result<Inspection, String> {
    let protection = match omen {
        OmenScenario::SoleChanceProtection if hazard != Hazard::Chance => {
            return Err("Omen of Chance applies only to Orb of Chance.".into());
        }
        OmenScenario::SoleChanceProtection => Some(
            pool.chance_protection_omen
                .clone()
                .ok_or("Exact Omen of Chance evidence is unavailable.")?,
        ),
        _ => None,
    };
    if let HazardScope::Blocked(_) = inspect_hazard(pool, item, hazard) {
        return Ok(Inspection {
            outcomes: Vec::new(),
            note: "Target is blocked by a reviewed restriction; no outcome is offered.",
            protection,
        });
    }
    let outcomes = match hazard {
        Hazard::Vaal => vec![CORRUPTED],
        Hazard::Chance if protection.is_some() => vec![UNIQUE, PROTECTED],
        Hazard::Chance => vec![UNIQUE, DESTROYED],
        Hazard::Architect => vec![MODIFIED, DESTROYED],
    };
    let note = match omen {
        OmenScenario::Unspecified => {
            "General outcome families for application without a mitigating Omen. This does not establish this target's server eligibility or the active inventory state."
        }
        OmenScenario::NoActiveOmen => {
            "Conditional on the server accepting this target without an active Omen and selecting the consequence. No target-specific eligibility or odds are established."
        }
        OmenScenario::SoleChanceProtection => {
            "Conditional on the server accepting this target with only the pinned Omen of Chance active. Destruction is excluded; exact surviving results and odds remain unknown."
        }
    };
    Ok(Inspection {
        outcomes,
        note,
        protection,
    })
}

/// Destruction's terminal consequence is exact when selected hypothetically;
/// there is deliberately no surviving Item, recipe or build mutation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DestructionPreview {
    pub outcome: Outcome,
    pub note: &'static str,
}
pub fn preview_destruction(
    pool: &Pool,
    item: &Item,
    hazard: Hazard,
    omen: OmenScenario,
) -> Result<DestructionPreview, String> {
    if omen != OmenScenario::NoActiveOmen {
        return Err("Destruction preview requires an explicit no-active-Omen scenario.".into());
    }
    let result = inspect(pool, item, hazard, omen)?;
    if !result.outcomes.contains(&DESTROYED) {
        return Err(
            "No reviewed destruction consequence for this target and currency scenario.".into(),
        );
    }
    Ok(DestructionPreview {
        outcome: DESTROYED,
        note: result.note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::{Rarity, portable};

    #[test]
    fn destruction_is_terminal_conditional_and_never_mutates_input() {
        let pool = Pool::load(
            &catalog::default_release(),
            "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2",
        )
        .unwrap();
        let item = Item::ordinary(&pool.base_id, 84, Rarity::Normal, vec![]);
        let before = portable::encode(&item, &pool).unwrap();
        let inspection = inspect(&pool, &item, Hazard::Chance, OmenScenario::NoActiveOmen).unwrap();
        assert_eq!(inspection.outcomes, [UNIQUE, DESTROYED]);
        let preview =
            preview_destruction(&pool, &item, Hazard::Chance, OmenScenario::NoActiveOmen).unwrap();
        assert_eq!(preview.outcome, DESTROYED);
        assert!(!preview.outcome.survives);
        assert_eq!(portable::encode(&item, &pool).unwrap(), before);
        assert!(
            preview_destruction(&pool, &item, Hazard::Chance, OmenScenario::Unspecified).is_err()
        );
        let protection = inspect(
            &pool,
            &item,
            Hazard::Chance,
            OmenScenario::SoleChanceProtection,
        )
        .unwrap();
        assert_eq!(protection.outcomes, [UNIQUE, PROTECTED]);
        assert_eq!(protection.protection.unwrap().native_id, CHANCE_PROTECTION);
        assert!(
            preview_destruction(
                &pool,
                &item,
                Hazard::Chance,
                OmenScenario::SoleChanceProtection
            )
            .is_err()
        );
        assert!(
            preview_destruction(&pool, &item, Hazard::Vaal, OmenScenario::NoActiveOmen).is_err()
        );
        assert!(
            preview_destruction(&pool, &item, Hazard::Architect, OmenScenario::NoActiveOmen)
                .is_err()
        );
        let mut corrupted = item.clone();
        corrupted.corrupted = true;
        assert_eq!(
            preview_destruction(
                &pool,
                &corrupted,
                Hazard::Architect,
                OmenScenario::NoActiveOmen
            )
            .unwrap()
            .outcome,
            DESTROYED
        );
        assert!(
            preview_destruction(
                &pool,
                &corrupted,
                Hazard::Chance,
                OmenScenario::NoActiveOmen
            )
            .is_err()
        );
        corrupted.mirrored = true;
        assert!(
            preview_destruction(
                &pool,
                &corrupted,
                Hazard::Architect,
                OmenScenario::NoActiveOmen
            )
            .is_err()
        );
    }
}
