//! Single player-created source during confirmed contact, not cast repetition.
use crate::{
    catalog_skill::{Action, Component, DamageType, IntrinsicDamage},
    damage::{IntrinsicSpellScale, TypedDamage, total_typed},
    skill_resources::support_effect,
    skill_system::Input,
};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub enum Condition {
    PassiveOrb,
    MovingBall,
}
impl Condition {
    pub fn scenario_label(self) -> &'static str {
        match self {
            Self::PassiveOrb => {
                "One active orb; the one selected target stays in bolt range. No spell-triggered bolts, chains, other orbs or uptime."
            }
            Self::MovingBall => {
                "One uninfused ball; the same target stays in bolt range. No extra projectiles, infused explosion, ground damage or assumed time in contact."
            }
        }
    }

    pub fn event_label(self) -> &'static str {
        match self {
            Self::PassiveOrb => "Passive orb bolt",
            Self::MovingBall => "Ball Lightning discharge",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub struct SourceLimits {
    pub base_lifetime_ms: u32,
    pub max_sources: u32,
    pub total_bolts: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Output {
    pub condition: Condition,
    pub period_seconds: f64,
    pub base_creation_seconds: f64,
    pub mean_hit: f64,
    pub limits: Option<SourceLimits>,
}
impl Output {
    /// Only returned after explicit confirmation of the displayed one-source,
    /// eligible-target conditions. Not averaged over creation or expiration.
    pub fn damage_per_second_in_contact(self, confirmed: bool) -> Option<f64> {
        let amount = self.mean_hit / self.period_seconds;
        (confirmed && amount.is_finite() && amount > 0.).then_some(amount)
    }
}

#[derive(Deserialize)]
struct Pin {
    schema: u32,
    contracts: BTreeMap<String, Rule>,
}
#[derive(Deserialize)]
struct Rule {
    action: String,
    component: String,
    condition: Condition,
    period_ms: f64,
    period_line: String,
    cast_ms: f64,
    crit: f64,
    ranks: Vec<[f64; 2]>,
    limits: Option<SourceLimits>,
}

static PINS: LazyLock<Pin> = LazyLock::new(|| {
    let v: Pin = serde_json::from_str(include_str!("scheduled-hit-data.json"))
        .expect("generated exact scheduled hit contracts");
    assert_eq!(v.schema, 1);
    v
});

pub(crate) fn evaluate(
    gem: &str,
    rank: u64,
    input: &Input<'_>,
    action: &Action,
    component: &Component,
    typed_damage: &[TypedDamage],
    scale: &IntrinsicSpellScale,
) -> Option<Output> {
    let rule = PINS.contracts.get(gem)?;
    if input.detail["state"] != "released"
        || !action.is_direct_player_spell()
        || !action.has_exact_level
        || action.id != rule.action
        || action.listed_cast_ms != Some(rule.cast_ms)
        || action.cooldown_ms.is_some()
        || action.stored_uses.is_some()
        || !action.always.contains(&rule.period_line)
        || component.label != rule.component
    {
        return None;
    }
    let [
        IntrinsicDamage::Hit {
            element: DamageType::Lightning,
            low,
            high,
        },
    ] = component.damage.as_slice()
    else {
        return None;
    };
    if rule
        .ranks
        .get(usize::try_from(rank.checked_sub(1)?).ok()?)?
        != &[*low, *high]
        || typed_damage.is_empty()
    {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    for link in input.links? {
        let effect = support_effect(link)?;
        let expected = match link.id {
            "Metadata/Items/Gems/SupportGemArcaneTempo" => "SupportRapidCastingPlayer",
            "Metadata/Items/Gems/SupportGemArcaneTempoTwo" => "SupportRapidCastingPlayerTwo",
            "Metadata/Items/Gems/SupportGemInspiration" => "SupportEfficiencyPlayer",
            "Metadata/Items/Gems/SupportGemInspirationTwo" => "SupportEfficiencyPlayerTwo",
            "Metadata/Items/Gems/SupportGemLightningMastery" => "SupportLightningMasteryPlayer",
            _ => return None,
        };
        if !seen.insert(link.id) || effect["id"] != expected {
            return None;
        }
    }
    // Cast speed may affect creation but never multiplies source pulse cadence.
    let (_, weight) = scale.repeatable_inputs(rule.crit, input.passives)?;
    let [lo, hi] = total_typed(typed_damage);
    let mean_hit = (lo + hi) / 2. * weight;
    (mean_hit.is_finite() && mean_hit > 0.).then_some(Output {
        condition: rule.condition,
        period_seconds: rule.period_ms / 1000.,
        base_creation_seconds: rule.cast_ms / 1000.,
        mean_hit,
        limits: rule.limits,
    })
}
