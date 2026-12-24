//! Companion capacity is a roster rule, not a minion-count or DPS multiplier.
//! A pack occupies one capacity unit. Exact runtime type IDs come from checked
//! GrantedEffects -> MinionType references, not display names or gem labels.
use crate::{Module, source_items::SourceItems, source_skills::SourceGem};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const COMPANION: &str = "Companions are a type of [Reviving] [Minion] that are more complex and powerful than typical [Minion|Minions]. By default you can only have one Companion of any type summoned at a time.";
const PACK: &str = "Pack [Companion] skills summon a group of [Companion|Companions] as a Pack. The Pack is treated as a single [Companion] for effects that limit the number of [Companion|Companions] you can have, regardless of the number of [Companion|Companions] in the Pack.";
const EXEMPTION: &str = "You can have any number of Companions of different types";
const RAW_EXEMPTION: &str = "You can have any number of [Companion|Companions] of different types";
const MOD: &str = "UniqueUnlimitedCompanionsOfDifferentTypes1";

fn unique_row<'a>(rows: &'a Value, id: &str) -> Option<&'a Value> {
    let mut matches = rows.as_array()?.iter().filter(|r| r["Id"] == id);
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}
fn verified_rule(tables: &BTreeMap<String, Value>) -> bool {
    let Some(k) = tables.get("keywords.min.json") else {
        return false;
    };
    k["Companion"]["definition"] == COMPANION && k["PackCompanion"]["definition"] == PACK
}
fn action_row(tables: &BTreeMap<String, Value>, effect: &Value) -> Option<Value> {
    let id = effect["id"].as_str()?;
    let skill = &tables.get("skills.min.json")?[id]["active_skill"];
    let types = skill["types"].as_array()?;
    let has = |t: &str| types.iter().any(|x| x == t);
    if !has("CreatesCompanion") || !has("Companion") || !has("Persistent") || !has("HasReservation")
    {
        return None;
    }
    if !effect["types"]
        .as_array()?
        .iter()
        .any(|x| x == "CreatesCompanion")
    {
        return None;
    }
    let raw = unique_row(tables.get("raw-tables/GrantedEffects.min.json")?, id)?;
    if raw["IsSupport"] != false
        || raw["ActiveSkill"]["TableName"] != "ActiveSkills"
        || raw["ActiveSkill"]["Id"] != skill["id"]
        || raw["MinionType"]["TableName"] != "MinionType"
    {
        return None;
    }
    let kind = raw["MinionType"]["Id"].as_str()?;
    unique_row(tables.get("raw-tables/MinionType.min.json")?, kind)?;
    Some(
        json!({"action":id,"minion_type":kind,"pack":has("CreatesPackCompanion"),"capacity_units":1}),
    )
}
pub(crate) fn apply_gems(
    gems: &mut BTreeMap<String, SourceGem>,
    tables: &BTreeMap<String, Value>,
) -> usize {
    let rule = verified_rule(tables);
    let mut n = 0;
    for gem in gems.values_mut().filter(|g| g.module == Module::Skills) {
        let Some(effects) = gem.detail["effects"].as_array() else {
            continue;
        };
        let creating: Vec<_> = effects
            .iter()
            .filter(|e| {
                e["types"]
                    .as_array()
                    .is_some_and(|t| t.iter().any(|x| x == "CreatesCompanion"))
            })
            .collect();
        if creating.is_empty() {
            continue;
        }
        let verified = if rule && creating.len() == 1 {
            action_row(tables, creating[0])
        } else {
            None
        };
        let result = if let Some(action) = verified {
            n += 1;
            json!({"schema":1,"status":"verified","default_capacity":1,"action":action})
        } else {
            json!({"schema":1,"status":"unverified"})
        };
        gem.detail["sourceCompanionCapacity"] = result;
    }
    n
}

/// The actual fixed line on the hash-verified, exact current unique template
/// is matched to the sole direct-source fixed mod translation. This is not a
/// general raw unique -> mod-ID relationship or an inferred variable roll.
pub(crate) fn apply_unique(items: &mut SourceItems, tables: &BTreeMap<String, Value>) -> usize {
    if !verified_rule(tables) {
        return 0;
    }
    let Some(mods) = tables.get("mods.min.json").and_then(Value::as_object) else {
        return 0;
    };
    let matching: Vec<_> = mods
        .iter()
        .filter(|(_, r)| r["text"] == RAW_EXEMPTION)
        .collect();
    let [(id, m)] = matching.as_slice() else {
        return 0;
    };
    if id.as_str() != MOD
        || m["generation_type"] != "unique"
        || m["domain"] != "item"
        || m["stats"] != json!([{"id":"can_have_unlimited_companions","min":1,"max":1}])
    {
        return 0;
    }
    let mut matching = items.rows.values_mut().filter(|r| {
        r.module == Module::Uniques
            && r.detail["currentTemplate"]["explicit"]
                .as_array()
                .is_some_and(|a| a.iter().any(|l| l == EXEMPTION))
    });
    let Some(row) = matching.next() else {
        return 0;
    };
    if matching.next().is_some()
        || row.detail["sourceUniqueTemplateSchema"] != 1
        || row.detail["referenceVisualMatches"] != true
        || !row.detail["currentTemplate"]["sourceBaseId"].is_string()
        || !row.detail["referenceSourceSha256"]
            .as_str()
            .is_some_and(|s| s.len() == 64)
    {
        return 0;
    }
    row.detail["sourceCompanionCapacityExemption"] = json!({"schema":1,"mod_id":MOD,"rule":"different_types","source":"exact current fixed template line and sole direct-source fixed modifier translation"});
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_companion_capacity_and_raw_type_proof_required() {
        let mut tables = BTreeMap::from([
            (
                "keywords.min.json".into(),
                json!({"Companion":{"definition":COMPANION},"PackCompanion":{"definition":PACK}}),
            ),
            (
                "skills.min.json".into(),
                json!({"PackPlayer":{"active_skill":{"id":"pack","types":["Companion","CreatesCompanion","Persistent","HasReservation","CreatesPackCompanion"]}}}),
            ),
            (
                "raw-tables/GrantedEffects.min.json".into(),
                json!([{"Id":"PackPlayer","IsSupport":false,"ActiveSkill":{"TableName":"ActiveSkills","Id":"pack"},"MinionType":{"TableName":"MinionType","Id":"PackType"}}]),
            ),
            (
                "raw-tables/MinionType.min.json".into(),
                json!([{"Id":"PackType"}]),
            ),
        ]);
        assert!(verified_rule(&tables));
        let effect = json!({"id":"PackPlayer","types":["CreatesCompanion","CreatesPackCompanion"]});
        let action = action_row(&tables, &effect).unwrap();
        assert_eq!(action["capacity_units"], 1);
        assert_eq!(action["pack"], true);
        assert_eq!(action["minion_type"], "PackType");
        tables.get_mut("keywords.min.json").unwrap()["Companion"]["definition"] =
            json!("You can have two.");
        assert!(!verified_rule(&tables));
        tables.get_mut("raw-tables/MinionType.min.json").unwrap()[0]["Id"] = json!("DifferentType");
        assert!(action_row(&tables, &effect).is_none());
    }
}
