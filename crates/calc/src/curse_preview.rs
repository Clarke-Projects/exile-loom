//! Rank-specific catalog evidence and one explicitly active target curse.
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
enum EffectKind {
    Resistance { axis: Axis, reduction: i16 },
    FlatArmourIgnored(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurseEffect {
    kind: EffectKind,
    pub enemy_level_ceiling: Option<u8>,
}
impl CurseEffect {
    pub fn applies(self, kind: DamageType) -> bool {
        match self.kind {
            EffectKind::Resistance { axis, .. } => axis.applies(kind),
            EffectKind::FlatArmourIgnored(_) => kind == DamageType::Physical,
        }
    }

    pub fn resistance_reduction(self) -> Option<i16> {
        match self.kind {
            EffectKind::Resistance { reduction, .. } => Some(reduction),
            _ => None,
        }
    }

    pub fn flat_armour_ignored(self) -> Option<u32> {
        match self.kind {
            EffectKind::FlatArmourIgnored(amount) => Some(amount),
            _ => None,
        }
    }
}

/// Armour overlap must be explicitly ruled out. The numeric Armour input alone
/// cannot distinguish an ordinary total from a broken or already adjusted one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmourBasis {
    UnconfirmedOrOverlapping,
    NoOtherArmourEffect,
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
fn rank_effect(e: &Evidence<'_>) -> Option<CurseEffect> {
    let [component] = e.effects else { return None };
    if component.id != e.curse.action {
        return None;
    }
    let mut kind = None;
    let mut cap = None;
    for line in &component.lines {
        let effect = if let Some((axis, reduction)) = resistance_line(line) {
            Some(EffectKind::Resistance { axis, reduction })
        } else if let Some(value) = line
            .strip_prefix("Curse inflicts -")
            .and_then(|line| line.strip_suffix(" to Total Armour"))
        {
            // Exact stat maps to enemy IgnoreArmour BASE, not Armour Break
            // (PoB2 v0.26.0 act_int.lua, VulnerabilityPlayer).
            if e.curse.action != "VulnerabilityPlayer" {
                return None;
            }
            Some(EffectKind::FlatArmourIgnored(
                value.parse::<u32>().ok().filter(|n| *n > 0)?,
            ))
        } else if let Some(level) =
            line.strip_prefix("Curse does not apply to enemies above level ")
        {
            let level = level.parse::<u8>().ok().filter(|n| (1..=100).contains(n))?;
            if cap.replace(level).is_some() {
                return None;
            }
            None
        } else if line.starts_with("Curse radius is ") || line.starts_with("Curse duration is ") {
            None
        } else {
            // Do not partially project a compound effect or altered data row.
            return None;
        };
        if let Some(effect) = effect
            && kind.replace(effect).is_some()
        {
            return None;
        }
    }
    Some(CurseEffect {
        kind: kind?,
        enemy_level_ceiling: cap,
    })
}
/// Offer only cuttable gems for which every exact catalog rank describes one
/// unambiguous supported effect relevant to one of this hit's damage types.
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
pub fn effect(gem: &str, rank: u8) -> Result<CurseEffect, &'static str> {
    let e = evidence(gem, rank).ok_or("Select a curse and enter an exact rank from 1 to 40.")?;
    if !e.curse.cuttable {
        return Err("This catalog curse has no verified cuttable gem.");
    }
    rank_effect(&e).ok_or("No verified target effect for this curse rank.")
}
/// Resolve one active base-rank curse against entered pre-curse defences.
/// No curse stacking or curse magnitude is inferred.
pub fn apply(
    before: Defences,
    effect: CurseEffect,
    enemy_level: Option<u8>,
    armour_basis: ArmourBasis,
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
    if let Some(amount) = effect.flat_armour_ignored() {
        let armour = target
            .armour
            .ok_or("Enter pre-curse Total Armour to preview Vulnerability.")?;
        if armour_basis != ArmourBasis::NoOtherArmourEffect {
            return Err(
                "Confirm no other Armour Break, Armour Ignore, or Armour-altering effect applies to this hit.",
            );
        }
        // PoB2 CalcOffence: subtract IgnoreArmour from resolved positive Armour,
        // floor at zero, then use that value in the physical hit's mitigation.
        target.armour = Some(armour.saturating_sub(amount));
        return Ok(target);
    }
    let reduction = effect
        .resistance_reduction()
        .ok_or("No verified resistance reduction for this curse rank.")?;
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
                .checked_sub(reduction)
                .ok_or("Resistance arithmetic overflow.")?;
        }
    }
    target.validate().map_err(|_| "Result falls outside the target preview's supported resistance input range; no clamp was applied.")
}

#[cfg(test)]
mod tests {
    use super::*;
    const ELEM: &str = "Metadata/Items/Gem/SkillGemElementalWeakness";
    const VULN: &str = "Metadata/Items/Gems/SkillGemVulnerability";
    const STANDALONE: ArmourBasis = ArmourBasis::NoOtherArmourEffect;
    const DESPAIR: &str = "Metadata/Items/Gems/SkillGemDespair";

    #[test]
    fn exact_curse_catalog_covers_every_rank_and_preserves_known_non_resistance_text() {
        assert_eq!(source().rows.len(), 10);
        assert!(source().rows.iter().all(|r| r.levels.len() == 40));
        let v = evidence(VULN, 20).unwrap();
        assert_eq!(v.curse.action, "VulnerabilityPlayer");
        assert!(
            v.effects[0]
                .lines
                .iter()
                .any(|line| line == "Curse inflicts -19210 to Total Armour")
        );
        assert_eq!(
            effect(&v.curse.gem, 20).unwrap().flat_armour_ignored(),
            Some(19_210)
        );
        assert_eq!(
            selectable(&DamageType::ALL)
                .iter()
                .map(|r| r.gem.as_str())
                .collect::<Vec<_>>(),
            [ELEM, DESPAIR, VULN]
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
        assert_eq!(
            (ele.resistance_reduction(), ele.enemy_level_ceiling),
            (Some(59), None)
        );
        let after = apply(before, ele, None, STANDALONE).unwrap();
        assert_eq!(
            (after.fire, after.cold, after.chaos, after.armour),
            (Some(-34), None, Some(-20), Some(50))
        );
        let cap = effect(DESPAIR, 10).unwrap();
        assert_eq!(
            (cap.resistance_reduction(), cap.enemy_level_ceiling),
            (Some(41), Some(52))
        );
        assert!(apply(before, cap, None, STANDALONE).is_err());
        assert!(apply(before, cap, Some(53), STANDALONE).is_err());
        assert_eq!(
            apply(before, cap, Some(52), STANDALONE).unwrap().chaos,
            Some(-61)
        );
        assert!(
            apply(
                Defences {
                    fire: Some(-200),
                    ..before
                },
                ele,
                None,
                STANDALONE,
            )
            .is_err()
        );
    }
    #[test]
    fn vulnerability_rank_applies_only_to_entered_armour_before_mitigation() {
        use crate::{damage::TypedDamage, target_hit::preview};
        let solo = effect(VULN, 20).unwrap();
        let capped = effect(VULN, 10).unwrap();
        assert_eq!(
            (capped.flat_armour_ignored(), capped.enemy_level_ceiling),
            (Some(1_136), Some(52))
        );
        assert!(effect(VULN, 41).is_err());
        assert_eq!(
            effect(VULN, 40).unwrap().flat_armour_ignored(),
            Some(57_100)
        );
        assert_eq!(selectable(&[DamageType::Cold])[0].gem, ELEM);
        assert!(
            selectable(&[DamageType::Cold])
                .iter()
                .all(|row| row.gem != VULN)
        );
        let target = Defences {
            armour: Some(20_210),
            cold: Some(25),
            ..Default::default()
        };
        assert!(apply(Defences::default(), solo, None, STANDALONE).is_err());
        assert!(apply(target, solo, None, ArmourBasis::UnconfirmedOrOverlapping).is_err());
        assert!(apply(target, capped, None, STANDALONE).is_err());
        assert!(apply(target, capped, Some(53), STANDALONE).is_err());
        assert_eq!(
            apply(target, capped, Some(52), STANDALONE).unwrap().armour,
            Some(19_074)
        );
        let after = apply(target, solo, None, STANDALONE).unwrap();
        assert_eq!(after.armour, Some(1_000));
        let floored = apply(
            Defences {
                armour: Some(5_000),
                ..target
            },
            solo,
            None,
            STANDALONE,
        )
        .unwrap();
        assert_eq!(floored.armour, Some(0));

        let parts = [
            TypedDamage {
                kind: DamageType::Physical,
                share_bps: None,
                bounds: [100.; 2],
            },
            TypedDamage {
                kind: DamageType::Cold,
                share_bps: None,
                bounds: [100.; 2],
            },
        ];
        assert_eq!(
            preview(&parts, [200.; 2], target).unwrap().bounds,
            [100.; 2]
        );
        assert_eq!(preview(&parts, [200.; 2], after).unwrap().bounds, [125.; 2]);
        assert_eq!(
            preview(&parts, [200.; 2], floored).unwrap().bounds,
            [175.; 2]
        );
        assert_eq!(
            preview(&parts[1..], [100.; 2], after).unwrap().bounds,
            [75.; 2]
        );
        assert_eq!(
            preview(&parts[1..], [100.; 2], target).unwrap().bounds,
            [75.; 2]
        );
        assert_eq!(parts[0].bounds, [100.; 2]);
    }
}
