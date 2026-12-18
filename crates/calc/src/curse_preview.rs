//! Rank-specific catalog evidence, and one explicit resistance-curse scenario.
//! It does not participate in damage, character stats or saved build inputs.
use crate::{skill_modifiers::DamageType, target_hit::Defences};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Debug, Deserialize)]
pub struct Source {
    pub schema: u8,
    pub version: String,
    pub engine: String,
    pub source_database_sha256: String,
    pub rows: Vec<Curse>,
}
#[derive(Debug, Deserialize)]
pub struct Curse {
    pub gem: String,
    pub name: String,
    pub action: String,
    pub cuttable: bool,
    pub source_row_sha256: String,
    pub always: Vec<String>,
    levels: BTreeMap<u8, Vec<EffectSet>>,
}
#[derive(Debug, Deserialize)]
pub struct EffectSet {
    pub id: String,
    pub lines: Vec<String>,
}
pub struct Evidence<'a> {
    pub curse: &'a Curse,
    pub rank: u8,
    pub effects: &'a [EffectSet],
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Axis {
    Fire,
    Cold,
    Lightning,
    Chaos,
    Elemental,
}
impl Axis {
    fn applies(self, kind: DamageType) -> bool {
        matches!(
            (self, kind),
            (Self::Fire | Self::Elemental, DamageType::Fire)
                | (Self::Cold | Self::Elemental, DamageType::Cold)
                | (Self::Lightning | Self::Elemental, DamageType::Lightning)
                | (Self::Chaos, DamageType::Chaos)
        )
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResistanceEffect {
    axis: Axis,
    pub reduction: i16,
    pub enemy_level_ceiling: Option<u8>,
}
impl ResistanceEffect {
    pub fn applies(self, kind: DamageType) -> bool {
        self.axis.applies(kind)
    }
}
static DATA: LazyLock<Source> = LazyLock::new(|| {
    let source: Source = serde_json::from_str(include_str!("curse-ranks.json"))
        .expect("validated pinned curse rank catalog");
    assert_eq!((source.schema, source.version.as_str()), (1, "1.0.0.4"));
    source
});
pub fn source() -> &'static Source {
    &DATA
}
pub fn evidence(gem: &str, rank: u8) -> Option<Evidence<'static>> {
    let curse = DATA.rows.iter().find(|row| row.gem == gem)?;
    let effects = curse.levels.get(&rank)?;
    Some(Evidence {
        curse,
        rank,
        effects,
    })
}

fn resistance_line(line: &str) -> Option<(Axis, i16)> {
    let (value, axis) = line.strip_prefix("Curse inflicts -")?.split_once("% to ")?;
    let axis = match axis {
        "Fire Resistance" => Axis::Fire,
        "Cold Resistance" => Axis::Cold,
        "Lightning Resistance" => Axis::Lightning,
        "Chaos Resistance" => Axis::Chaos,
        "Elemental Resistances" => Axis::Elemental,
        _ => return None,
    };
    let value = value
        .parse::<i16>()
        .ok()
        .filter(|n| (1..=100).contains(n))?;
    Some((axis, value))
}
fn resistance_effect(e: &Evidence<'_>) -> Option<ResistanceEffect> {
    let [component] = e.effects else { return None };
    // These are exact stat-set lines, never an approximate line/name match.
    let mut resistance = component
        .lines
        .iter()
        .filter_map(|line| resistance_line(line));
    let (axis, reduction) = resistance.next()?;
    if resistance.next().is_some() {
        return None;
    }
    let mut cap = None;
    for line in &component.lines {
        if let Some(level) = line.strip_prefix("Curse does not apply to enemies above level ") {
            let level = level.parse::<u8>().ok().filter(|n| (1..=100).contains(n))?;
            if cap.replace(level).is_some() {
                return None;
            }
        }
    }
    Some(ResistanceEffect {
        axis,
        reduction,
        enemy_level_ceiling: cap,
    })
}
/// Offer only cuttable gems for which every exact catalog rank describes one
/// unambiguous resistance reduction relevant to one of this hit's elements.
pub fn selectable(kinds: &[DamageType]) -> Vec<&'static Curse> {
    DATA.rows
        .iter()
        .filter(|curse| curse.cuttable && !curse.levels.is_empty())
        .filter(|c| {
            c.levels.keys().all(|rank| {
                effect(&c.gem, *rank).is_ok_and(|e| kinds.iter().any(|k| e.applies(*k)))
            })
        })
        .collect()
}
pub fn effect(gem: &str, rank: u8) -> Result<ResistanceEffect, &'static str> {
    let e = evidence(gem, rank).ok_or("Select a curse and enter an exact rank from 1 to 40.")?;
    if !e.curse.cuttable {
        return Err("This catalog curse has no verified cuttable gem.");
    }
    resistance_effect(&e).ok_or("No verified resistance reduction for this curse rank.")
}
/// Subtract the named curse's *base* rank reduction from explicitly entered
/// resistance. A blank stays unknown, and no cap or curse scaling is applied.
pub fn apply(
    before: Defences,
    effect: ResistanceEffect,
    enemy_level: Option<u8>,
) -> Result<Defences, &'static str> {
    let mut target = before.validate()?;
    if enemy_level.is_some_and(|level| !(1..=100).contains(&level)) {
        return Err("Enter a target level from 1 to 100.");
    }
    if let Some(cap) = effect.enemy_level_ceiling {
        let level = enemy_level
            .ok_or("Enter target level for this curse rank's listed enemy level limit.")?;
        if level > cap {
            return Err("This curse rank does not apply above its listed enemy level limit.");
        }
    }
    for (kind, input) in [
        (DamageType::Fire, &mut target.fire),
        (DamageType::Cold, &mut target.cold),
        (DamageType::Lightning, &mut target.lightning),
        (DamageType::Chaos, &mut target.chaos),
    ] {
        if effect.applies(kind)
            && let Some(value) = input
        {
            *value = value
                .checked_sub(effect.reduction)
                .ok_or("Resistance arithmetic overflow.")?;
        }
    }
    target.validate().map_err(|_| "Result falls outside the target preview's supported resistance input range; no clamp was applied.")
}

#[cfg(test)]
mod tests {
    use super::*;
    const ELEM: &str = "Metadata/Items/Gem/SkillGemElementalWeakness";
    const DESPAIR: &str = "Metadata/Items/Gems/SkillGemDespair";

    #[test]
    fn exact_curse_catalog_covers_every_rank_and_preserves_known_non_resistance_text() {
        assert_eq!(source().rows.len(), 10);
        assert!(source().rows.iter().all(|r| r.levels.len() == 40));
        let v = evidence("Metadata/Items/Gems/SkillGemVulnerability", 20).unwrap();
        assert_eq!(v.curse.action, "VulnerabilityPlayer");
        assert!(
            v.effects[0]
                .lines
                .iter()
                .any(|line| line == "Curse inflicts -19210 to Total Armour")
        );
        assert!(effect(&v.curse.gem, 20).is_err());
        assert_eq!(
            selectable(&DamageType::ALL)
                .iter()
                .map(|r| r.gem.as_str())
                .collect::<Vec<_>>(),
            [ELEM, DESPAIR]
        );
        assert!(effect(DESPAIR, 0).is_err());
        assert!(effect("Despair", 20).is_err());
    }

    #[test]
    fn explicit_rank_resistance_is_type_local_and_fails_closed_for_unknowns() {
        let before = Defences {
            armour: Some(50),
            fire: Some(25),
            cold: None,
            chaos: Some(-20),
            ..Default::default()
        };
        let ele = effect(ELEM, 20).unwrap();
        assert_eq!((ele.reduction, ele.enemy_level_ceiling), (59, None));
        let after = apply(before, ele, None).unwrap();
        assert_eq!(
            (after.fire, after.cold, after.chaos, after.armour),
            (Some(-34), None, Some(-20), Some(50))
        );
        let cap = effect(DESPAIR, 10).unwrap();
        assert_eq!((cap.reduction, cap.enemy_level_ceiling), (41, Some(52)));
        assert!(apply(before, cap, None).is_err());
        assert!(apply(before, cap, Some(53)).is_err());
        assert_eq!(apply(before, cap, Some(52)).unwrap().chaos, Some(-61));
        assert!(
            apply(
                Defences {
                    fire: Some(-200),
                    ..before
                },
                ele,
                None
            )
            .is_err()
        );
    }
}
