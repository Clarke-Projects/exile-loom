//! Damage eligibility is a rule of the condition, not a new damage conversion.
use super::{Condition, Effects, conditional::Fact};
use crate::skill_modifiers::DamageType;
use serde::Serialize;
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Rule {
    pub condition: Condition,
    pub damage_types: Vec<DamageType>,
    pub eligible: bool,
    pub requires: Vec<Fact>,
    pub source: String,
}
pub(super) fn parse(out: &mut Effects, line: &str, source: &str) -> bool {
    use Condition::*;
    use DamageType::*;
    let l = line
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let (cs, types, eligible, requires): (&[Condition], &[DamageType], bool, &[Fact]) = match l
        .as_str()
    {
        "physical damage from hits also contributes to freeze buildup" => {
            (&[Freeze], &[Physical], true, &[])
        }
        "chaos damage from hits with supported skills also contributes to freeze buildup" => {
            (&[Freeze], &[Chaos], true, &[])
        }
        "physical damage from supported skill is pinning" => (&[Pin], &[Physical], true, &[]),
        "hits are pinning" => (&[Pin], &DamageType::ALL, true, &[]),
        "lightning damage from supported skills contributes to electrocution buildup" => {
            (&[Electrocute], &[Lightning], true, &[])
        }
        "lightning damage from hits against enemies on shocked ground contributes to electrocution buildup" => {
            (
                &[Electrocute],
                &[Lightning],
                true,
                &[Fact::EnemyOnShockedGround],
            )
        }
        "lightning damage from hits contributes to electrocution buildup" => {
            (&[Electrocute], &[Lightning], true, &[])
        }
        "all damage from hits contributes to chill magnitude" => {
            (&[Chill], &DamageType::ALL, true, &[])
        }
        "all damage from hits contributes to shock chance" => {
            (&[Shock], &DamageType::ALL, true, &[])
        }
        "chaos damage from hits with supported skills also contributes to shock chance" => {
            (&[Shock], &[Chaos], true, &[])
        }
        "lightning damage from hits does not contribute to shock chance" => {
            (&[Shock], &[Lightning], false, &[])
        }
        "cold damage from hits also contributes to flammability and ignite magnitudes" => {
            (&[Ignite, Flammability], &[Cold], true, &[])
        }
        "chaos damage from hits with supported skills also contributes to flammability and ignite magnitudes" => {
            (&[Ignite, Flammability], &[Chaos], true, &[])
        }
        "chaos damage from fire spells contributes to flammability and ignite magnitudes" => (
            &[Ignite, Flammability],
            &[Chaos],
            true,
            &[Fact::Spell, Fact::FireSkill],
        ),
        "elemental damage also contributes to bleeding magnitude" => {
            (&[Bleeding], &[Fire, Cold, Lightning], true, &[])
        }
        _ => return false,
    };
    for &condition in cs {
        out.eligibility.push(Rule {
            condition,
            damage_types: types.to_vec(),
            eligible,
            requires: requires.to_vec(),
            source: source.into(),
        });
    }
    true
}
pub fn types(e: &Effects, c: Condition) -> Vec<DamageType> {
    use Condition::*;
    use DamageType::*;
    let mut t = match c {
        Freeze | Chill => vec![Cold],
        Shock => vec![Lightning],
        Ignite | Flammability => vec![Fire],
        Poison => vec![Physical, Chaos],
        Bleeding => vec![Physical],
        _ => vec![],
    };
    for r in e
        .eligibility
        .iter()
        .filter(|r| r.condition == c && r.requires.is_empty() && r.eligible)
    {
        for &kind in &r.damage_types {
            if !t.contains(&kind) {
                t.push(kind);
            }
        }
    }
    for r in e
        .eligibility
        .iter()
        .filter(|r| r.condition == c && r.requires.is_empty() && !r.eligible)
    {
        t.retain(|kind| !r.damage_types.contains(kind));
    }
    t
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::conditions::{ActorEffects, passive, support};
    #[test]
    fn damage_types_expand_without_conversion_or_scope_leaks() {
        let mut a = ActorEffects::default();
        passive(
            &mut a,
            "all",
            "All Damage from Hits Contributes to Shock Chance",
        );
        passive(
            &mut a,
            "no lightning",
            "Lightning damage from Hits does not Contribute to Shock Chance",
        );
        assert_eq!(types(&a.player, Condition::Shock).len(), 4);
        assert_eq!(
            types(&a.minion, Condition::Shock),
            vec![DamageType::Lightning]
        );
        support(
            &mut a.player,
            "freeze",
            "Chaos Damage from Hits with Supported Skills also Contributes to Freeze Buildup",
        );
        assert!(types(&a.player, Condition::Freeze).contains(&DamageType::Chaos));
        passive(
            &mut a,
            "ground",
            "Lightning Damage from Hits against enemies on Shocked Ground Contributes to Electrocution Buildup",
        );
        assert!(types(&a.player, Condition::Electrocute).is_empty());
        assert_eq!(
            types(
                &a.player.scenario(&[Fact::EnemyOnShockedGround]).unwrap(),
                Condition::Electrocute
            ),
            vec![DamageType::Lightning]
        );
    }
}
