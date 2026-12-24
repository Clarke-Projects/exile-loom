//! Direct official inventory identities for an independently equipped actor.
//! The six companion inventories must correlate to the same canonical slot
//! and inventory type keys as the corresponding player inventory rows.
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const SLOT_SUFFIXES: &[(&str, &str, &str)] = &[
    ("mainHand", "Weapon1", "weapon"),
    ("offHand", "Offhand1", "offhand"),
    ("body", "BodyArmour1", "Body Armour"),
    ("helmet", "Helm1", "Helmet"),
    ("gloves", "Gloves1", "Gloves"),
    ("boots", "Boots1", "Boots"),
];
fn row<'a>(table: &'a Value, id: &str) -> Option<&'a Value> {
    let mut m = table.as_array()?.iter().filter(|v| v["Id"] == id);
    let r = m.next()?;
    m.next().is_none().then_some(r)
}
fn refers(v: &Value, table: &str, id: &str) -> bool {
    v["TableName"] == table && v["Id"] == id
}

/// An exact current-version inventory contract, not inferred from the
/// player's UI slot layout. Unknown inventory variants fail closed.
pub fn checked(tables: &BTreeMap<String, Value>, owner_contract: &Value) -> Option<Value> {
    if owner_contract["schema"] != 1
        || owner_contract["equipmentScope"] != "separateCompanion"
        || owner_contract["minionType"] != "MercenaryCompanion"
    {
        return None;
    }
    let prefix = owner_contract["minionType"].as_str()?;
    let inv = tables.get("raw-tables/Inventories.min.json")?;
    let classes = tables.get("raw-tables/ItemClasses.min.json")?;
    let wieldables = tables
        .get("raw-tables/WieldableClasses.min.json")?
        .as_array()?;
    let keywords = tables.get("keywords.min.json")?;
    let actual = inv
        .as_array()?
        .iter()
        .filter_map(|r| r["Id"].as_str())
        .filter(|id| id.starts_with(prefix))
        .collect::<BTreeSet<_>>();
    let expected = SLOT_SUFFIXES
        .iter()
        .map(|(_, suffix, _)| format!("{prefix}{suffix}"))
        .collect::<BTreeSet<_>>();
    if actual.len() != expected.len() || !actual.iter().all(|id| expected.contains(*id)) {
        return None;
    }
    let mut slots = Vec::new();
    for (slot, suffix, kind) in SLOT_SUFFIXES {
        let id = format!("{prefix}{suffix}");
        let record = row(inv, &id)?;
        let counterpart = row(inv, suffix)?;
        let key = record["InventoryIdKey"].as_u64()?;
        let type_key = &record["InventoryTypeKey"];
        if counterpart["InventoryIdKey"] != key
            || type_key != &counterpart["InventoryTypeKey"]
            || type_key["TableName"] != "InventoryType"
            || type_key["RowIndex"].as_u64().is_none()
        {
            return None;
        }
        if !matches!(*kind, "weapon" | "offhand") {
            row(classes, kind)?;
        }
        slots.push(json!({"slot":slot,"inventory_id":id,"inventory_key":key,"inventory_type":type_key,"canonical_slot":suffix,"kind":kind}));
    }
    // A shield is an armour offhand, not a non-martial weapon. Independent
    // raw Squire command and owner grant prove the shield/parry recipient.
    let raw = tables.get("skills.min.json")?;
    let shield_action = &raw["ShieldWallSquire"]["stat_sets"];
    let [shield_set] = shield_action.as_array()?.as_slice() else {
        return None;
    };
    if !shield_set["static"]["stats"].as_array()?.iter().any(|r| {
        r["id"] == "replace_off_hand_unarmed_attack_stats_with_shield_wieldable_type"
            && r["type"] == "implicit"
            && r["value"] == 1
    }) {
        return None;
    }
    let [owner_set] = raw[owner_contract["ownerGrant"].as_str()?]["stat_sets"]
        .as_array()?
        .as_slice()
    else {
        return None;
    };
    if !owner_set["static"]["stats"].as_array()?.iter().any(|r| {
        r["id"] == "does_not_use_item_granted_skills_except_block_parry"
            && r["type"] == "implicit"
            && r["value"] == 1
    }) {
        return None;
    }
    let shield = keywords["Shield"]["definition"].as_str()?;
    if !shield.contains("equipped in your off hand") {
        return None;
    }
    let mut shield_classes = Vec::new();
    for id in ["TowerShield", "CrestShield", "Targe", "Buckler"] {
        if !shield.contains(&format!("[{id}|"))
            || !keywords[id]["definition"]
                .as_str()?
                .contains("type of [Shield]")
        {
            return None;
        }
        row(classes, id)?;
        let mut rows = wieldables
            .iter()
            .filter(|r| refers(&r["ItemClass"], "ItemClasses", id));
        let r = rows.next()?;
        if rows.next().is_some() || r["TwoWeaponSlots"] != false {
            return None;
        }
        shield_classes.push(id);
    }
    let mut weapon_slots = BTreeMap::new();
    for id in owner_contract["allowedMartialWeaponClasses"]
        .as_array()?
        .iter()
        .map(Value::as_str)
    {
        let id = id?;
        let mut rows = wieldables
            .iter()
            .filter(|r| refers(&r["ItemClass"], "ItemClasses", id));
        let r = rows.next()?;
        if rows.next().is_some() {
            return None;
        }
        let two = r["TwoWeaponSlots"].as_bool()?;
        if weapon_slots.insert(id, two).is_some() {
            return None;
        }
    }
    Some(
        json!({"schema":1,"inventory_slots":slots,"shield_classes":shield_classes,
        "wieldable_two_weapon_slots":weapon_slots,"source":"Exact official Inventories stable identities and matching canonical slot keys, WieldableClasses item-class FKs, and Squire shield-action/owner stat identities. No jewelry/flask/charm slot or support socket count inferred."}),
    )
}

/// Add inventory proof only in the new versioned projection, never rewrite
/// an earlier activated row. Unknown future native slots remain unavailable.
pub fn apply(
    gems: &mut BTreeMap<String, crate::source_skills::SourceGem>,
    tables: &BTreeMap<String, Value>,
) -> usize {
    let mut count = 0;
    for gem in gems.values_mut() {
        let Some(c) = gem.detail.get_mut("sourceEquippedCompanion") else {
            continue;
        };
        if let Some(inventory) = checked(tables, c) {
            c["sourceInventory"] = inventory;
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires verified source plus independent current inventory table export"]
    fn actual_companion_inventory_exact_six_slots_and_shields() {
        let root = std::path::PathBuf::from(std::env::var_os("EXILE_QA_COMPANION_SOURCE").unwrap());
        let manifest_raw = std::fs::read(root.join("manifest.json")).unwrap();
        let m: Value = serde_json::from_slice(&manifest_raw).unwrap();
        use sha2::{Digest, Sha256};
        let mut tables = patches::source_tables::open_verified_source(
            &root,
            m["gameVersion"].as_str().unwrap(),
            m["archive"]["sha256"].as_str().unwrap(),
            &format!("{:x}", Sha256::digest(&manifest_raw)),
        )
        .unwrap()
        .tables;
        let direct =
            std::path::PathBuf::from(std::env::var_os("EXILE_QA_INVENTORY_TABLE_EXPORT").unwrap());
        let report: Value =
            serde_json::from_slice(&std::fs::read(direct.join("export_report.json")).unwrap())
                .unwrap();
        assert_eq!(report["version"], m["gameVersion"]);
        assert_eq!(report["tables_written"], 4);
        assert_eq!(report["tables_failed"], json!([]));
        assert_eq!(report["tables_left_out"], json!([]));
        for n in ["Inventories", "WieldableClasses", "ItemClasses"] {
            tables.insert(
                format!("raw-tables/{n}.min.json"),
                serde_json::from_slice(&std::fs::read(direct.join(format!("{n}.json"))).unwrap())
                    .unwrap(),
            );
        }
        let mut gems = crate::source_skills::normalize_gems(
            &tables["skill_gems.min.json"],
            &tables["skills.min.json"],
        )
        .unwrap();
        assert!(crate::source_equipped_companions::apply(&mut gems, &tables));
        let c = &gems["Metadata/Items/Gems/SkillGemAscendancySquireCompanion"].detail["sourceEquippedCompanion"];
        let inventory = checked(&tables, c).unwrap();
        assert_eq!(inventory["inventory_slots"].as_array().unwrap().len(), 6);
        assert_eq!(
            inventory["wieldable_two_weapon_slots"]["Two Hand Mace"],
            true
        );
        assert_eq!(
            inventory["wieldable_two_weapon_slots"]["One Hand Mace"],
            false
        );
        assert_eq!(
            inventory["shield_classes"],
            json!(["TowerShield", "CrestShield", "Targe", "Buckler"])
        );
        let mut wrong = tables.clone();
        let rows = wrong
            .get_mut("raw-tables/Inventories.min.json")
            .unwrap()
            .as_array_mut()
            .unwrap();
        rows.iter_mut()
            .find(|r| r["Id"] == "MercenaryCompanionHelm1")
            .unwrap()["InventoryIdKey"] = json!(7);
        assert!(checked(&wrong, c).is_none());
    }
}
