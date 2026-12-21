//! Exact Time-Lost affix subset cross-checked against the runtime pool and
//! PoB2 v0.26.0 Data/ModJewel.lua node types. Unmodeled modifiers are refused.
use super::{Affix, Error, Jewel, Roll, Side};
use crate::radius_jewels::{self as radius, NodeKind, Size};
use catalog::Module;
use serde_json::Value;
use std::path::Path;

pub(super) fn family(id: &str) -> Option<&'static radius::Family> {
    radius::FAMILIES
        .iter()
        .find(|f| f.id == id && f.kind == radius::Kind::TimeLost)
}

const fn rule(
    id: &'static str,
    side: Side,
    group: &'static str,
    min: u16,
    max: u16,
    stat: &'static str,
) -> Affix {
    Affix {
        id,
        side,
        group,
        pool_family: group,
        min,
        max,
        stat_id: stat,
        effects: &[],
    }
}

const AFFIXES: [Affix; 6] = [
    rule(
        "JewelRadiusPhysicalDamage",
        Side::Prefix,
        "PhysicalDamagePercent",
        1,
        2,
        "physical_damage_+%",
    ),
    rule(
        "JewelRadiusAttackSpeed",
        Side::Suffix,
        "IncreasedAttackSpeed",
        1,
        2,
        "attack_speed_+%",
    ),
    rule(
        "JewelRadiusMinionDamage",
        Side::Prefix,
        "MinionDamage",
        1,
        2,
        "minion_damage_+%",
    ),
    rule(
        "JewelRadiusEnergyShield",
        Side::Prefix,
        "EnergyShieldPercent",
        2,
        3,
        "maximum_energy_shield_+%",
    ),
    rule(
        "JewelRadiusCastSpeed",
        Side::Suffix,
        "IncreasedCastSpeed",
        1,
        2,
        "base_cast_speed_+%",
    ),
    rule(
        "JewelRadiusMediumSize",
        Side::Prefix,
        "JewelRadiusLargerRadius",
        150,
        150,
        "local_jewel_effect_base_radius",
    ),
];

pub(super) fn affixes(id: &str) -> Option<impl Iterator<Item = &'static Affix>> {
    let f = family(id)?;
    let allowed: &[usize] = match f.name {
        "Time-Lost Ruby" => &[0, 5],
        "Time-Lost Emerald" => &[1, 5],
        "Time-Lost Sapphire" => &[2, 3, 4, 5],
        "Time-Lost Diamond" => &[0, 1, 2, 3, 4, 5],
        _ => return None,
    };
    Some(allowed.iter().map(|&index| &AFFIXES[index]))
}

pub fn title(id: &str) -> Option<&'static str> {
    Some(match id {
        "JewelRadiusPhysicalDamage" => "Small passives also grant increased Global Physical Damage",
        "JewelRadiusAttackSpeed" => "Notables also grant increased Attack Speed",
        "JewelRadiusMinionDamage" => "Small passives also grant increased Minion Damage",
        "JewelRadiusEnergyShield" => "Small passives also grant increased Maximum Energy Shield",
        "JewelRadiusCastSpeed" => "Notables also grant increased Cast Speed",
        "JewelRadiusMediumSize" => "Upgrades radius to Medium",
        _ => return None,
    })
}

pub(super) fn size(jewel: &Jewel) -> Size {
    if jewel.mods().iter().any(|r| r.id == "JewelRadiusMediumSize") {
        Size::Medium
    } else {
        Size::Small
    }
}

pub(super) fn line(roll: &Roll, kind: NodeKind) -> Option<String> {
    let n = roll.roll;
    Some(match (roll.id.as_str(), kind) {
        ("JewelRadiusPhysicalDamage", NodeKind::Small) => format!("{n}% increased Physical Damage"),
        ("JewelRadiusAttackSpeed", NodeKind::Notable) => format!("{n}% increased Attack Speed"),
        ("JewelRadiusMinionDamage", NodeKind::Small) => {
            format!("Minions deal {n}% increased Damage")
        }
        ("JewelRadiusEnergyShield", NodeKind::Small) => {
            format!("{n}% increased maximum Energy Shield")
        }
        ("JewelRadiusCastSpeed", NodeKind::Notable) => format!("{n}% increased Cast Speed"),
        _ => return None,
    })
}

pub(super) fn verify(release: &Path, jewel: &Jewel) -> Result<(), Error> {
    let data_err = |e: &dyn std::fmt::Display| Error::Catalog(e.to_string());
    let fail = || {
        Error::Catalog(format!(
            "Time-Lost item {} or its modifier pool differs from the checked rules.",
            jewel.id()
        ))
    };
    let base = catalog::exact(release, Module::Bases, jewel.id())
        .map_err(|e| data_err(&e))?
        .ok_or_else(fail)?;
    let raw: Value = serde_json::from_str(&base.detail).map_err(|e| data_err(&e))?;
    if base.category != "Jewels"
        || raw["state"] != "released"
        || raw["implicits"] != serde_json::json!(["JewelRadiusImplicit"])
    {
        return Err(fail());
    }
    let pool = catalog::pool_candidates(release, jewel.id(), 1).map_err(|e| data_err(&e))?;
    for roll in jewel.mods() {
        let rule = affixes(jewel.id())
            .and_then(|mut rules| rules.find(|a| a.id == roll.id))
            .ok_or_else(fail)?;
        let id = format!("mod:{}", rule.id);
        if pool
            .iter()
            .filter(|(candidate, _, side, gate)| {
                candidate == &id && side == rule.side.key() && *gate == 1
            })
            .count()
            != 1
        {
            return Err(fail());
        }
        let row = catalog::exact(release, rule.side.module(), &id)
            .map_err(|e| data_err(&e))?
            .ok_or_else(fail)?;
        let raw: Value = serde_json::from_str(&row.detail).map_err(|e| data_err(&e))?;
        let stats = raw["stats"].as_array().ok_or_else(fail)?;
        let has_stat = |id: &str, min: u16, max: u16| {
            stats.iter().any(|v| {
                v["id"] == id
                    && v["min"].as_u64() == Some(u64::from(min))
                    && v["max"].as_u64() == Some(u64::from(max))
            })
        };
        let good = has_stat(rule.stat_id, rule.min, rule.max)
            && if rule.id == "JewelRadiusMediumSize" {
                stats.len() == 2 && has_stat("local_jewel_display_radius_change", 1, 1)
            } else {
                stats.len() == 1
            };
        if raw["domain"] != "misc"
            || raw["generation"] != rule.side.key()
            || raw["groups"] != serde_json::json!([rule.group])
            || !good
        {
            return Err(fail());
        }
    }
    Ok(())
}
