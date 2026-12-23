//! Verified current Against the Darkness rolls; historical percent Life/Mana
//! rows do not prove availability on this item's current pool.
use super::{Affix, Error, Jewel, Roll, Side};
use crate::radius_jewels::NodeKind;
use catalog::Module;
use serde_json::Value;
use std::path::Path;

pub const ID: &str = "unique:267";

const fn rule(
    id: &'static str,
    group: &'static str,
    min: u16,
    max: u16,
    stat: &'static str,
) -> Affix {
    Affix {
        id,
        side: Side::Unique,
        group,
        pool_family: group,
        min,
        max,
        stat_id: stat,
        effects: &[],
    }
}

pub(super) const AFFIXES: [Affix; 18] = [
    rule(
        "UniqueJewelRadiusDamageAsChaos",
        "ChaosDamage",
        2,
        4,
        "non_skill_base_all_damage_%_to_gain_as_chaos",
    ),
    rule(
        "UniqueJewelRadiusDamageAsCold",
        "ColdDamage",
        2,
        4,
        "non_skill_base_all_damage_%_to_gain_as_cold",
    ),
    rule(
        "UniqueJewelRadiusDamageAsFire",
        "FireDamage",
        2,
        4,
        "non_skill_base_all_damage_%_to_gain_as_fire",
    ),
    rule(
        "UniqueJewelRadiusDamageAsLightning",
        "LightningDamage",
        2,
        4,
        "non_skill_base_all_damage_%_to_gain_as_lightning",
    ),
    rule(
        "UniqueJewelRadiusMaxChaosResistance",
        "MaximumChaosResistance",
        1,
        1,
        "base_maximum_chaos_damage_resistance_%",
    ),
    rule(
        "UniqueJewelRadiusMaxColdResistance",
        "MaximumColdResist",
        1,
        1,
        "base_maximum_cold_damage_resistance_%",
    ),
    rule(
        "UniqueJewelRadiusMaxFireResistance",
        "MaximumFireResist",
        1,
        1,
        "base_maximum_fire_damage_resistance_%",
    ),
    rule(
        "UniqueJewelRadiusMaxLightningResistance",
        "MaximumLightningResistance",
        1,
        1,
        "base_maximum_lightning_damage_resistance_%",
    ),
    rule(
        "UniqueJewelRadiusPercentDexterity",
        "PercentageDexterity",
        2,
        3,
        "dexterity_+%",
    ),
    rule(
        "UniqueJewelRadiusPercentIntelligence",
        "PercentageIntelligence",
        2,
        3,
        "intelligence_+%",
    ),
    rule(
        "UniqueJewelRadiusPercentStrenth",
        "PercentageStrength",
        2,
        3,
        "strength_+%",
    ),
    rule(
        "UniqueJewelRadiusIncreasedLife",
        "IncreasedLife",
        8,
        8,
        "base_maximum_life",
    ),
    rule(
        "UniqueJewelRadiusIncreasedMana",
        "IncreasedMana",
        8,
        8,
        "base_maximum_mana",
    ),
    rule(
        "UniqueJewelRadiusFireResistance",
        "FireResistance",
        2,
        4,
        "base_fire_damage_resistance_%",
    ),
    rule(
        "UniqueJewelRadiusColdResistance",
        "ColdResistance",
        2,
        4,
        "base_cold_damage_resistance_%",
    ),
    rule(
        "UniqueJewelRadiusLightningResistance",
        "LightningResistance",
        2,
        4,
        "base_lightning_damage_resistance_%",
    ),
    rule(
        "UniqueJewelRadiusChaosResistance",
        "ChaosResistance",
        2,
        3,
        "base_chaos_damage_resistance_%",
    ),
    rule("UniqueJewelRadiusSpirit", "BaseSpirit", 6, 8, "base_spirit"),
];

pub fn title(id: &str) -> Option<&'static str> {
    Some(match id {
        "UniqueJewelRadiusDamageAsChaos" => "Notables: gain Damage as Extra Chaos Damage",
        "UniqueJewelRadiusDamageAsCold" => "Notables: gain Damage as Extra Cold Damage",
        "UniqueJewelRadiusDamageAsFire" => "Notables: gain Damage as Extra Fire Damage",
        "UniqueJewelRadiusDamageAsLightning" => "Notables: gain Damage as Extra Lightning Damage",
        "UniqueJewelRadiusMaxChaosResistance" => "Notables: additional Maximum Chaos Resistance",
        "UniqueJewelRadiusMaxColdResistance" => "Notables: additional Maximum Cold Resistance",
        "UniqueJewelRadiusMaxFireResistance" => "Notables: additional Maximum Fire Resistance",
        "UniqueJewelRadiusMaxLightningResistance" => {
            "Notables: additional Maximum Lightning Resistance"
        }
        "UniqueJewelRadiusPercentDexterity" => "Notables: increased Dexterity",
        "UniqueJewelRadiusPercentIntelligence" => "Notables: increased Intelligence",
        "UniqueJewelRadiusPercentStrenth" => "Notables: increased Strength",
        "UniqueJewelRadiusIncreasedLife" => "Small passives also grant maximum Life",
        "UniqueJewelRadiusIncreasedMana" => "Small passives also grant maximum Mana",
        "UniqueJewelRadiusFireResistance" => "Small passives also grant Fire Resistance",
        "UniqueJewelRadiusColdResistance" => "Small passives also grant Cold Resistance",
        "UniqueJewelRadiusLightningResistance" => "Small passives also grant Lightning Resistance",
        "UniqueJewelRadiusChaosResistance" => "Small passives also grant Chaos Resistance",
        "UniqueJewelRadiusSpirit" => "Notables also grant Spirit",
        _ => return None,
    })
}

pub(super) fn line(roll: &Roll, kind: NodeKind) -> Option<String> {
    let n = roll.roll;
    Some(match (roll.id.as_str(), kind) {
        ("UniqueJewelRadiusDamageAsChaos", NodeKind::Notable) => {
            format!("Gain {n}% of Damage as Extra Chaos Damage")
        }
        ("UniqueJewelRadiusDamageAsCold", NodeKind::Notable) => {
            format!("Gain {n}% of Damage as Extra Cold Damage")
        }
        ("UniqueJewelRadiusDamageAsFire", NodeKind::Notable) => {
            format!("Gain {n}% of Damage as Extra Fire Damage")
        }
        ("UniqueJewelRadiusDamageAsLightning", NodeKind::Notable) => {
            format!("Gain {n}% of Damage as Extra Lightning Damage")
        }
        ("UniqueJewelRadiusMaxChaosResistance", NodeKind::Notable) => {
            format!("+{n}% to Maximum Chaos Resistance")
        }
        ("UniqueJewelRadiusMaxColdResistance", NodeKind::Notable) => {
            format!("+{n}% to Maximum Cold Resistance")
        }
        ("UniqueJewelRadiusMaxFireResistance", NodeKind::Notable) => {
            format!("+{n}% to Maximum Fire Resistance")
        }
        ("UniqueJewelRadiusMaxLightningResistance", NodeKind::Notable) => {
            format!("+{n}% to Maximum Lightning Resistance")
        }
        ("UniqueJewelRadiusPercentDexterity", NodeKind::Notable) => {
            format!("{n}% increased Dexterity")
        }
        ("UniqueJewelRadiusPercentIntelligence", NodeKind::Notable) => {
            format!("{n}% increased Intelligence")
        }
        ("UniqueJewelRadiusPercentStrenth", NodeKind::Notable) => {
            format!("{n}% increased Strength")
        }
        ("UniqueJewelRadiusIncreasedLife", NodeKind::Small) => format!("+{n} to maximum Life"),
        ("UniqueJewelRadiusIncreasedMana", NodeKind::Small) => format!("+{n} to maximum Mana"),
        ("UniqueJewelRadiusFireResistance", NodeKind::Small) => format!("+{n}% to Fire Resistance"),
        ("UniqueJewelRadiusColdResistance", NodeKind::Small) => format!("+{n}% to Cold Resistance"),
        ("UniqueJewelRadiusLightningResistance", NodeKind::Small) => {
            format!("+{n}% to Lightning Resistance")
        }
        ("UniqueJewelRadiusChaosResistance", NodeKind::Small) => {
            format!("+{n}% to Chaos Resistance")
        }
        ("UniqueJewelRadiusSpirit", NodeKind::Notable) => format!("+{n} to Spirit"),
        _ => return None,
    })
}

pub(super) fn verify(release: &Path, jewel: &Jewel) -> Result<(), Error> {
    let fail = || {
        Error::Catalog(
            "The current Against the Darkness catalog record differs from its checked rolls."
                .into(),
        )
    };
    let base = catalog::exact(release, Module::Uniques, ID)
        .map_err(|e| Error::Catalog(e.to_string()))?
        .ok_or_else(fail)?;
    let raw: Value =
        serde_json::from_str(&base.detail).map_err(|e| Error::Catalog(e.to_string()))?;
    if base.category != "Jewels"
        || base.name != "Against the Darkness"
        || raw["currentTemplate"]["base"] != "Time-Lost Diamond"
        || raw["currentTemplate"]["implicit"]
            != serde_json::json!(["local jewel effect base radius [1000]"])
        || raw["currentTemplate"]["explicit"] != serde_json::json!(["[2 Random Jewel Modifiers]"])
    {
        return Err(fail());
    }
    for roll in jewel.mods() {
        let rule = AFFIXES.iter().find(|r| r.id == roll.id).ok_or_else(fail)?;
        let row = catalog::exact(release, Module::Specials, &format!("mod:{}", rule.id))
            .map_err(|e| Error::Catalog(e.to_string()))?
            .ok_or_else(fail)?;
        let raw: Value =
            serde_json::from_str(&row.detail).map_err(|e| Error::Catalog(e.to_string()))?;
        if raw["generation"] != "unique"
            || raw["domain"] != "misc"
            || raw["groups"] != serde_json::json!([rule.group])
            || !raw["stats"].as_array().is_some_and(|a| {
                a.len() == 1
                    && a[0]["id"] == rule.stat_id
                    && a[0]["min"].as_u64() == Some(u64::from(rule.min))
                    && a[0]["max"].as_u64() == Some(u64::from(rule.max))
            })
        {
            return Err(fail());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jewels::Rarity;
    #[test]
    fn exact_all_additive_current_unique_rows() {
        let release = catalog::default_release();
        for a in AFFIXES {
            let other = AFFIXES
                .iter()
                .find(|r| r.id != a.id && r.group != a.group)
                .unwrap();
            let roll = Roll {
                id: a.id.into(),
                roll: a.max,
            };
            let j = Jewel::new(
                ID,
                Rarity::Unique,
                vec![
                    roll.clone(),
                    Roll {
                        id: other.id.into(),
                        roll: other.max,
                    },
                ],
            )
            .unwrap();
            verify(&release, &j).unwrap_or_else(|e| panic!("{} {e}", a.id));
            assert_ne!(
                line(&roll, NodeKind::Small).is_some(),
                line(&roll, NodeKind::Notable).is_some(),
                "{}",
                a.id
            );
            assert!(line(&roll, NodeKind::Attribute).is_none());
        }
    }
}
