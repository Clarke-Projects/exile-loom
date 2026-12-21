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

pub(super) const AFFIXES: [Affix; 7] = [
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
