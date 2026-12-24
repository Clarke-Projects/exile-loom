//! Meta companions with a separate equipment/skill recipient. This contract
//! establishes exact ownership and eligibility; it deliberately does not
//! infer equipped gear, socket count, action cadence or damage.
use crate::source_skills::SourceGem;
use serde_json::{Value, json};
use std::collections::BTreeMap;
const OWNER_GEM: &str = "Metadata/Items/Gems/SkillGemAscendancySquireCompanion";
const OWNER_GRANT: &str = "SquireCompanionPlayer";
const SUPPORT: &str = "SquireCompanionSupport";
const NODE: &str = "52006";
const MINION_TYPE: &str = "MercenaryCompanion";
const VARIETY: &str = "Squire";
const CLONE: &str = "Metadata/Monsters/SummonedMercenaryCompanionClone";
const COMMANDS: &[(&str, &str, &str)] = &[
    (
        "Metadata/Items/Gem/SkillGemAscendancyCommandSquireLeapSlam",
        "CommandSquireLeapSlamPlayer",
        "LeapSlamSquire",
    ),
    (
        "Metadata/Items/Gem/SkillGemAscendancyCommandSquireShieldWall",
        "CommandSquireShieldWallPlayer",
        "ShieldWallSquire",
    ),
    (
        "Metadata/Items/Gem/SkillGemAscendancyCommandSquireWarcry",
        "CommandSquireWarcryPlayer",
        "WarcrySquire",
    ),
];
fn row<'a>(table: &'a Value, id: &str) -> Option<&'a Value> {
    let mut rows = table.as_array()?.iter().filter(|r| r["Id"] == id);
    let r = rows.next()?;
    rows.next().is_none().then_some(r)
}
fn refers(v: &Value, table: &str, id: &str) -> bool {
    v["TableName"] == table && v["Id"] == id
}
fn has(v: &Value, id: &str) -> bool {
    v.as_array().is_some_and(|r| r.iter().any(|v| v == id))
}
fn flag(s: &Value, id: &str) -> bool {
    s["stats"].as_array().is_some_and(|r| {
        r.iter()
            .filter(|v| v["id"] == id && v["type"] == "implicit" && v["value"] == 1)
            .count()
            == 1
    })
}
fn constant(set: &Value, id: &str) -> Option<i64> {
    let mut r = set["static"]["stats"]
        .as_array()?
        .iter()
        .enumerate()
        .filter(|(_, r)| r["id"] == id);
    let (p, v) = r.next()?;
    if r.next().is_some()
        || v["type"] != "constant"
        || set["per_level"]
            .as_object()?
            .values()
            .any(|l| !l["stats"][p].is_null())
    {
        return None;
    }
    v["value"].as_i64()
}
/// Derive classes from the current official Martial Weapons glossary and
/// the actual item class-to-keyword links. Only definitions explicitly
/// identifying a melee weapon qualify, and Talismans are expressly excluded.
fn melee_martial_classes(t: &BTreeMap<String, Value>) -> Option<Vec<String>> {
    let keywords = t.get("keywords.min.json")?;
    let classes = t.get("item_classes.min.json")?.as_object()?;
    let martial = keywords["MartialWeapon"]["definition"].as_str()?;
    let mut families = std::collections::BTreeSet::new();
    for token in martial.split('[').skip(1) {
        let link = token.split_once(']')?.0;
        let Some((id, _)) = link.split_once('|') else {
            continue;
        };
        let definition = keywords[id]["definition"].as_str()?;
        if id != "Talisman" && definition.split(". ").next()?.contains("[Melee] weapons") {
            families.insert(id);
        }
    }
    if families.is_empty() {
        return None;
    }
    let mut result = Vec::new();
    for (id, value) in classes {
        let Some(category) = value["category"].as_str() else {
            continue;
        };
        let Some(link) = category.strip_prefix('[').and_then(|v| v.strip_suffix(']')) else {
            continue;
        };
        let family = link.split('|').next()?;
        if families.contains(family) && value["name"].as_str().is_some_and(|s| !s.is_empty()) {
            result.push(id.clone());
        }
    }
    (!result.is_empty()).then_some(result)
}

/// Check a versioned ordinary base-item record. An off-hand shield is
/// deliberately not classified as a weapon; equipment slot/pair rules and
/// exact base/unique identity remain the responsibility of the shared editor.
pub fn martial_weapon_eligible(contract: &Value, base: &Value) -> bool {
    contract["schema"] == 1
        && contract["equipmentScope"] == "separateCompanion"
        && base["sourceItemSchema"] == 1
        && base["state"] == "released"
        && base["sourceClass"].is_string()
        && contract["allowedMartialWeaponClasses"]
            .as_array()
            .is_some_and(|c| c.contains(&base["sourceClass"]))
        && has(&base["tags"], "weapon")
        && !has(&base["tags"], "ranged")
        && !has(&base["tags"], "talisman")
        && base["properties"]["attack_time"]
            .as_u64()
            .is_some_and(|n| n > 0)
}
fn checked(t: &BTreeMap<String, Value>, gems: &BTreeMap<String, SourceGem>) -> Option<Value> {
    let grants = t.get("raw-tables/GrantedEffects.min.json")?;
    let minion_types = t.get("raw-tables/MinionType.min.json")?;
    let varieties = t.get("raw-tables/MercenaryCompanionVarieties.min.json")?;
    let monsters = t.get("raw-tables/MonsterVarieties.min.json")?;
    let skills = t.get("skills.min.json")?;
    let other = t.get("calculator/Skills/other.min.json")?;
    let node = &t.get("passive_skill_trees/Default.min.json")?["passives"][NODE];
    let detail = &gems.get(OWNER_GEM)?.detail;
    if detail["state"] != "released"
        || node["hash"] != 52006
        || node["ascendancy"] != "Duelist2"
        || node["granted_skill"] != OWNER_GEM
        || detail["effects"]
            .as_array()?
            .iter()
            .map(|r| r["id"].as_str())
            .collect::<Option<Vec<_>>>()?
            != [OWNER_GRANT, SUPPORT]
        || other[OWNER_GRANT]["fromTree"] != true
        || other[SUPPORT]["support"] != true
        || !refers(
            &row(grants, OWNER_GRANT)?["MinionType"],
            "MinionType",
            MINION_TYPE,
        )
        || row(minion_types, MINION_TYPE)?["Invulnerable"] != false
        || !refers(
            &row(varieties, VARIETY)?["MonsterVariety"],
            "MonsterVarieties",
            CLONE,
        )
    {
        return None;
    }
    let actor = row(monsters, CLONE)?;
    let raw = t.get("monsters.min.json")?.get(CLONE)?;
    if actor["GrantedEffects"]["TableName"] != "GrantedEffects"
        || actor["GrantedEffects"]["Ids"] != raw["granted_effects"]
        || actor["MonsterType"]["Id"] != raw["monster_type"]
    {
        return None;
    }
    let owner = &skills[OWNER_GRANT];
    let [owner_set] = owner["stat_sets"].as_array()?.as_slice() else {
        return None;
    };
    if !["CreatesMinion", "CreatesCompanion", "Meta"]
        .iter()
        .all(|v| has(&owner["active_skill"]["types"], v))
        || ![
            "mercenary_companion_level_equals_player_level_minus_1",
            "mercenary_companion_equipment_and_skill_restriction",
            "does_not_use_item_granted_skills_except_block_parry",
        ]
        .iter()
        .all(|v| flag(&owner_set["static"], v))
    {
        return None;
    }
    let sup = &skills[SUPPORT];
    let [sup_set] = sup["stat_sets"].as_array()?.as_slice() else {
        return None;
    };
    if sup["is_support"] != true
        || !["skill_unusable", "used_by_squire"]
            .iter()
            .all(|v| flag(&sup_set["static"], v))
        || sup["support_gem"]["ignore_minion_types"] != true
    {
        return None;
    }
    let allowed = sup["support_gem"]["allowed_types"].as_array()?;
    let excluded = sup["support_gem"]["excluded_types"].as_array()?;
    if allowed.is_empty()
        || allowed.iter().any(|v| v.as_str().is_none())
        || excluded.iter().any(|v| v.as_str().is_none())
    {
        return None;
    }
    // The intrinsic resistance and the attribute doubling rule are not
    // derivable from the numeric per-socket value alone. Bind both to the
    // exact raw stat identity and its verified translated rule.
    let attribute_rule = &owner_set["static"]["stat_text"]["mercenary_companion_attributes_per_socketed_gem_of_attribute"];
    if !flag(&owner_set["static"], "minion_elemental_resistance_30%")
        || owner_set["static"]["stat_text"]["minion_elemental_resistance_30%"]
            != "Squire has +30% to all Elemental [Resistances]"
        || attribute_rule.as_str()?.split(", ").nth(1)
            != Some("doubled for Single-[Attributes|Attribute] Gems")
    {
        return None;
    }
    let base_stats = owner_set["static"]["stats"].as_array()?;
    let mut attr_rows = base_stats
        .iter()
        .enumerate()
        .filter(|(_, row)| row["id"] == "additional_all_attributes");
    let (attr_index, attr_row) = attr_rows.next()?;
    if attr_rows.next().is_some() || attr_row["type"] != "additional" {
        return None;
    }
    let mut attributes_by_rank = BTreeMap::new();
    for (rank, row) in owner_set["per_level"].as_object()? {
        let rank_num = rank.parse::<u8>().ok()?;
        let stats = row["stats"].as_array()?;
        if !(1..=40).contains(&rank_num) || stats.len() != base_stats.len() {
            return None;
        }
        let attr = &stats[attr_index];
        if attr
            .get("id")
            .is_some_and(|id| id != "additional_all_attributes")
        {
            return None;
        }
        let value = attr["value"].as_u64()?;
        attributes_by_rank.insert(rank_num.to_string(), value);
    }
    if attributes_by_rank.len() != 40 {
        return None;
    }
    let weapon_classes = melee_martial_classes(t)?;
    let count = constant(owner_set, "skill_desired_amount_override")?;
    let attributes = constant(
        owner_set,
        "mercenary_companion_attributes_per_socketed_gem_of_attribute",
    )?;
    let recent = constant(
        owner_set,
        "dynamic_minion_skills_used_in_8_seconds_damage_+%_final",
    )?;
    let damage_taken = constant(owner_set, "active_skill_minion_damage_taken_+%_final")?;
    let life_toughness = constant(
        owner_set,
        "combined_life_+%_instead_applies_%_to_monster_difficulty_tankiness_+%",
    )?;
    if !(1..=100).contains(&count)
        || !(0..=1000).contains(&attributes)
        || !(0..=1000).contains(&recent)
        || !(-100..=0).contains(&damage_taken)
        || !(0..=1000).contains(&life_toughness)
    {
        return None;
    }
    let mut commands = Vec::new();
    for (offset, (gem, wrapper, action)) in COMMANDS.iter().enumerate() {
        let detail = &gems.get(*gem)?.detail;
        if detail["state"] != "released"
            || detail["effects"]
                .as_array()?
                .iter()
                .map(|r| r["id"].as_str())
                .collect::<Option<Vec<_>>>()?
                != [*wrapper]
            || !refers(
                &row(grants, wrapper)?["MinionType"],
                "MinionType",
                MINION_TYPE,
            )
            || other[*wrapper]["fromTree"] != true
        {
            return None;
        }
        let w = &skills[*wrapper];
        let [ws] = w["stat_sets"].as_array()?.as_slice() else {
            return None;
        };
        let child = &skills[*action];
        let [cs] = child["stat_sets"].as_array()?.as_slice() else {
            return None;
        };
        if !has(&w["active_skill"]["types"], "CommandsMinions")
            || !flag(&ws["static"], "skill_is_command")
            || !flag(&ws["static"], "base_deal_no_damage")
            || constant(ws, "command_minion_skill_index_offset")? != offset as i64
            || !flag(&cs["static"], "is_commandable_skill")
            || row(grants, action)?["IsSupport"] != false
        {
            return None;
        }
        // This is a declared child reference, not a pre-assigned cloned
        // monster action or an assertion that the command is active.
        let mut ranks = BTreeMap::new();
        for (rank, v) in cs["per_level"].as_object()? {
            let rank_num = rank.parse::<usize>().ok()?.checked_sub(1)?;
            let cost = w["per_level"][rank]["costs"]["Mana"].as_u64()?;
            if other[*wrapper]["levels"][rank_num]["cost"]["Mana"] != cost {
                return None;
            }
            ranks.insert(rank.clone(),json!({"wrapperMana":cost,"damageMultiplier":v["damage_multiplier"],"sourceStats":v["stats"]}));
        }
        commands.push(json!({"gem":gem,"wrapper":wrapper,"childReference":action,"offset":offset,"types":child["active_skill"]["types"],"sourceStatSet":cs["static"],"ranks":ranks,"cooldownMs":child["static"]["cooldown"],"storedUses":child["static"]["stored_uses"],"cooldownBypass":child["static"]["cooldown_bypass_type"],"requiresSeparateEquipment":true}));
    }
    Some(
        json!({"schema":1,"equipmentScope":"separateCompanion","allowedMartialWeaponClasses":weapon_classes,"ownerGem":OWNER_GEM,"ownerGrant":OWNER_GRANT,"ownerNode":NODE,"ascendancy":"Duelist2","minionType":MINION_TYPE,"variety":VARIETY,"cloneNative":CLONE,"desiredCount":count,"actorLevelRule":"playerMinusOne","skillSupport":SUPPORT,"allowedTypes":allowed,"excludedTypes":excluded,"attributesPerSocketedGem":attributes,"singleAttributeGemMultiplier":2,"baseAllAttributesByRank":attributes_by_rank,"elementalResistanceBonus":30,"moreDamagePerDifferentSkillRecently":recent,"damageTakenFinalPercent":damage_taken,"lifeIncreasesToToughnessPercent":life_toughness,"commands":commands}),
    )
}

/// Exact unmodified, supported socketed action eligibility, not permission
/// to place a gem in the player's ordinary skill slots.
pub fn skill_eligible(contract: &Value, detail: &Value) -> bool {
    if contract["schema"] != 1
        || contract["equipmentScope"] != "separateCompanion"
        || detail["state"] != "released"
        || detail["tier"].as_u64().is_none_or(|t| t == 0)
    {
        return false;
    }
    let (Some(allowed), Some(excluded)) = (
        contract["allowedTypes"].as_array(),
        contract["excludedTypes"].as_array(),
    ) else {
        return false;
    };
    let Some(effects) = detail["effects"].as_array() else {
        return false;
    };
    !effects.is_empty()
        && effects.iter().all(|effect| {
            let Some(types) = effect["types"].as_array() else {
                return false;
            };
            allowed.iter().all(Value::is_string)
                && excluded.iter().all(Value::is_string)
                && allowed.iter().any(|t| types.contains(t))
                && !excluded.iter().any(|t| types.contains(t))
        })
}

/// Calculate the intrinsic attribute contribution of one known socketed
/// skill gem, not the companion's equipment, player stats, or aggregate
/// requirements. A missing rank or unsupported skill is not a zero bonus.
pub fn socketed_skill_attributes(contract: &Value, detail: &Value, rank: u8) -> Option<[u64; 3]> {
    if !skill_eligible(contract, detail) || !(1..=40).contains(&rank) {
        return None;
    }
    let requirement = detail["sourceRequirements"][rank.to_string()].as_object()?;
    let mut present = [false; 3];
    for (slot, attribute) in present
        .iter_mut()
        .zip(["strength", "dexterity", "intelligence"])
    {
        *slot = match requirement.get(attribute) {
            Some(value) => value.as_u64()? > 0,
            None => false,
        };
    }
    let count = present.iter().filter(|v| **v).count();
    let value = contract["attributesPerSocketedGem"].as_u64()?;
    let bonus = if count == 1 {
        value.checked_mul(contract["singleAttributeGemMultiplier"].as_u64()?)?
    } else {
        value
    };
    Some(present.map(|requires| if requires { bonus } else { 0 }))
}

/// Expose an independently verified equipment recipient and raw command
/// references. No command hit is credited until companion gear is recorded.
pub fn apply(gems: &mut BTreeMap<String, SourceGem>, tables: &BTreeMap<String, Value>) -> bool {
    let Some(contract) = checked(tables, gems) else {
        return false;
    };
    gems.get_mut(OWNER_GEM).expect("checked owner").detail["sourceEquippedCompanion"] = contract;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires exact verified current official companion raw archive"]
    fn actual_equipped_companion_contract_separate_recipient_and_skill_eligibility() {
        let root = std::path::PathBuf::from(std::env::var_os("EXILE_QA_COMPANION_SOURCE").unwrap());
        let raw = std::fs::read(root.join("manifest.json")).unwrap();
        let m: Value = serde_json::from_slice(&raw).unwrap();
        use sha2::{Digest, Sha256};
        let tables = patches::source_tables::open_verified_source(
            &root,
            m["gameVersion"].as_str().unwrap(),
            m["archive"]["sha256"].as_str().unwrap(),
            &format!("{:x}", Sha256::digest(&raw)),
        )
        .unwrap()
        .tables;
        let mut gems = crate::source_skills::normalize_gems(
            &tables["skill_gems.min.json"],
            &tables["skills.min.json"],
        )
        .unwrap();
        assert!(apply(&mut gems, &tables));
        let c = &gems[OWNER_GEM].detail["sourceEquippedCompanion"];
        assert_eq!(c["equipmentScope"], "separateCompanion");
        assert_eq!(c["actorLevelRule"], "playerMinusOne");
        assert_eq!(c["attributesPerSocketedGem"], 25);
        assert_eq!(c["singleAttributeGemMultiplier"], 2);
        assert_eq!(c["baseAllAttributesByRank"]["20"], 120);
        assert_eq!(c["elementalResistanceBonus"], 30);
        let expected = [
            "Claw",
            "Dagger",
            "Flail",
            "One Hand Axe",
            "One Hand Mace",
            "One Hand Sword",
            "Spear",
            "Two Hand Axe",
            "Two Hand Mace",
            "Two Hand Sword",
            "Warstaff",
        ];
        assert_eq!(c["allowedMartialWeaponClasses"], json!(expected));
        let base_rows = tables["base_items.min.json"].as_object().unwrap();
        let mut accepted = std::collections::BTreeSet::new();
        for row in base_rows
            .values()
            .filter(|v| v["release_state"] == "released")
        {
            let base = json!({"sourceItemSchema":1,"state":row["release_state"],"sourceClass":row["item_class"],"tags":row["tags"],"properties":row["properties"]});
            let expected = expected.iter().any(|c| base["sourceClass"] == *c);
            assert_eq!(
                martial_weapon_eligible(c, &base),
                expected,
                "{}",
                row["item_class"]
            );
            if expected {
                accepted.insert(base["sourceClass"].as_str().unwrap().to_owned());
            }
        }
        assert_eq!(accepted.len(), 11);
        assert_eq!(c["lifeIncreasesToToughnessPercent"], 100);
        assert_eq!(c["damageTakenFinalPercent"], -80);
        assert_eq!(c["commands"][0]["ranks"]["20"]["damageMultiplier"], 286);
        assert_eq!(c["commands"][1]["ranks"]["20"]["damageMultiplier"], 204);
        assert_eq!(c["commands"][2]["cooldownMs"], 8000);
        assert_eq!(c["commands"][2]["ranks"]["20"]["wrapperMana"], 85);
        let an_attack = gems
            .values()
            .find(|g| g.name == "Sunder" && g.detail["tier"].as_u64().is_some_and(|n| n > 0))
            .unwrap();
        let a_spell = gems
            .values()
            .find(|g| g.name == "Fireball" && g.detail["tier"].as_u64().is_some_and(|n| n > 0))
            .unwrap();
        assert!(skill_eligible(c, &an_attack.detail));
        assert_eq!(
            socketed_skill_attributes(c, &an_attack.detail, 20),
            Some([50, 0, 0])
        );
        assert_eq!(socketed_skill_attributes(c, &an_attack.detail, 0), None);
        assert_eq!(socketed_skill_attributes(c, &an_attack.detail, 40), None);
        assert_eq!(socketed_skill_attributes(c, &a_spell.detail, 20), None);
        assert!(!skill_eligible(c, &a_spell.detail));
        assert!(!skill_eligible(c, &gems[OWNER_GEM].detail));
        let mut wrong = tables.clone();
        wrong
            .get_mut("raw-tables/MercenaryCompanionVarieties.min.json")
            .unwrap()[0]["MonsterVariety"]["Id"] =
            json!("Metadata/Monsters/Companions/SquirePlayerSummoned");
        assert!(checked(&wrong, &gems).is_none());
    }
}
