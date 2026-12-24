//! Verified secondary-hit scenarios; caller supplies a single observed event.
use crate::catalog_skill::{self, DamageType, IntrinsicDamage};
use crate::damage::{self, Actor, Basis, SkillReport};
use serde_json::Value;
use std::sync::LazyLock;

pub const ARCANE_PARRY: &str = "Metadata/Items/Gem/SkillGemArcaneParry";
const PARENT: &str = "ArcaneParryPlayer";
const CHILD: &str = "ArcaneParryExplosionPlayer";
static DATA: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("secondary-trigger-data.json"))
        .expect("pinned secondary trigger data")
});

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TriggerObservation {
    NotObserved,
    SuccessfulFullyImbuedParry,
}

pub(crate) fn scenario_only(action_id: &str) -> bool {
    action_id == CHILD
}

/// One triggered base Physical hit, not a fully scaled player tooltip. A
/// confirmed event means Arcane Parry was active, fully imbued and the next
/// Parry succeeded. Nothing is reported for an inactive/unobserved trigger.
pub fn observed_hit(
    gem: &str,
    detail: &Value,
    rank: u64,
    observation: TriggerObservation,
) -> Option<SkillReport> {
    if gem != ARCANE_PARRY
        || observation != TriggerObservation::SuccessfulFullyImbuedParry
        || detail["state"] != "released"
    {
        return None;
    }
    let evidence = catalog_skill::evaluate(detail, rank).ok()?;
    let [parent, child] = evidence.actions.as_slice() else {
        return None;
    };
    if parent.id != PARENT
        || !parent.has_type("HasReservation")
        || parent.has_type("Hit")
        || child.id != CHILD
        || child.activity != catalog_skill::Activity::Triggered
        || child.has_type("Minion")
        || child.has_type("MinionSkill")
        || !child.has_exact_level
        || !["Triggered", "InbuiltTrigger", "Hit", "NonWeaponAttack"]
            .iter()
            .all(|flag| child.has_type(flag))
    {
        return None;
    }
    let [component] = child.components.as_slice() else {
        return None;
    };
    if component.label != CHILD {
        return None;
    }
    let &[
        IntrinsicDamage::BaseContribution {
            element: DamageType::Physical,
            low,
            high,
        },
    ] = component.damage.as_slice()
    else {
        return None;
    };
    let index = usize::try_from(rank.checked_sub(1)?).ok()?;
    let range = DATA["base_physical"].get(index)?;
    if DATA["parent"] != PARENT
        || DATA["child"] != CHILD
        || DATA["gem"] != gem
        || range[0].as_f64()? != low
        || range[1].as_f64()? != high
    {
        return None;
    }
    let mut hit = damage::hit("Arcane Wave".into(), low, high, None);
    hit.kind = Basis::BaseReference;
    hit.typed_damage = vec![damage::TypedDamage {
        kind: crate::skill_modifiers::DamageType::Physical,
        share_bps: Some(10_000),
        bounds: [low, high],
    }];
    Some(SkillReport {
        minion_defences: None,
        minion_command: None,
        group_id: gem.into(),
        name: "Arcane Wave".into(),
        actor: Actor::TriggeredAction,
        effective_level: rank,
        repeatable: None,
        count: None,
        parts: vec![hit],
        sources: vec![
            format!("Pinned RePoE + PoB2: {PARENT} → {CHILD}, 40 agreeing exact base-stat rows; PoB2 file {} SHA-256 {}.",
                DATA["pob_file"].as_str()?, DATA["pob_sha256"].as_str()?),
            "Only the listed base Physical range. No attack effectiveness, added damage, passives, crit, overlap, frequency, or mitigation is applied.".into(),
        ],
    })
}
