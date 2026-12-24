//! Companion sources not included in the community calculator's actor list.
//! Join exact official stable IDs with the independently exported semantic
//! actor/action rows. The fixed-actor contract never substitutes Squire gear,
//! a similarly named daemon, or an animation-derived action rate.
use crate::{source_actors::Inputs, source_skills::SourceGem};
use serde_json::{Value, json};
use std::collections::BTreeMap;

struct FixedActor {
    grant: &'static str,
    wrapper: &'static str,
    minion_type: &'static str,
    actor: &'static str,
    native: &'static str,
    monster_type: &'static str,
    basic: &'static str,
    command: &'static str,
}
const FIXED: &[FixedActor] = &[FixedActor {
    grant: "SummonMistRavenPlayer",
    wrapper: "CommandMistRavenPlayer",
    minion_type: "MistRaven",
    actor: "MistRavenCompanion",
    native: "Metadata/Monsters/UniqueItemMonsters/MistRavenCompanion/MistRavenCompanion",
    monster_type: "MistRavenCompanionSummoned",
    basic: "MistRavenDriveByAttack",
    command: "MistRavenCommandDiveBomb",
}];
fn row<'a>(table: &'a Value, id: &str) -> Option<&'a Value> {
    let mut rows = table.as_array()?.iter().filter(|v| v["Id"] == id);
    let r = rows.next()?;
    rows.next().is_none().then_some(r)
}
fn refers(v: &Value, table: &str, id: &str) -> bool {
    v["TableName"] == table && v["Id"] == id
}
fn has(v: &Value, tag: &str) -> bool {
    v.as_array().is_some_and(|a| a.iter().any(|v| v == tag))
}
fn number(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(1.)
}
fn flag(set: &Value, id: &str) -> bool {
    set["stats"].as_array().is_some_and(|rows| {
        rows.iter()
            .filter(|v| v["id"] == id && v["type"] == "implicit" && v["value"] == 1)
            .count()
            == 1
    })
}
fn constant(set: &Value, id: &str) -> Option<f64> {
    let mut rows = set["static"]["stats"]
        .as_array()?
        .iter()
        .enumerate()
        .filter(|(_, r)| r["id"] == id);
    let (pos, r) = rows.next()?;
    if rows.next().is_some()
        || r["type"] != "constant"
        || set["per_level"]
            .as_object()?
            .values()
            .any(|l| !l["stats"][pos].is_null())
    {
        return None;
    }
    number(&r["value"])
}
fn checked_actor_weapon(
    i: Inputs<'_>,
    spec: &FixedActor,
    actor: &Value,
    ty: &Value,
    semantic: &Value,
) -> Option<Value> {
    if !refers(&actor["MonsterType"], "MonsterTypes", spec.monster_type)
        || semantic["monster_type"] != spec.monster_type
        || actor["GrantedEffects"]["TableName"] != "GrantedEffects"
        || actor["GrantedEffects"]["Ids"] != json!([spec.basic, spec.command])
        || semantic["granted_effects"] != actor["GrantedEffects"]["Ids"]
        || ty["IsSummoned"] != true
        || ty["BaseDamageIgnoresAttackSpeed"] != true
        || semantic["base"]["is_summoned"] != true
        || semantic["base"]["base_damage_ignores_attack_speed"] != true
        || actor["MainHand_ItemClass"].is_object()
        || actor["OffHand_ItemClass"].is_object()
        || actor["Name"] != semantic["name"]
    {
        return None;
    }
    // Only the independently reviewed non-combat actor modifications can be
    // left out of the weapon subtotal. Changed actual modifiers fail closed.
    if semantic["mods"]
        .as_array()?
        .iter()
        .any(|v| v != "MonsterNoDropsOrExperience" && v != "Nothing")
        || actor["Mods"]["Ids"]
            .as_array()?
            .iter()
            .any(|v| v != "MonsterNoDropsOrExperience" && v != "Nothing")
        || actor["Mods2"]["Ids"]
            .as_array()?
            .iter()
            .any(|v| v != "Nothing")
    {
        return None;
    }
    let factor = number(&actor["DamageMultiplier"])? / 100.;
    let spread = number(&ty["DamageSpread"])? / 100.;
    let crit = number(&actor["AttackCrit"])? * 100.;
    if factor <= 0.
        || !(0. ..=1.).contains(&spread)
        || !(0. ..=100.).contains(&crit)
        || !near(factor, number(&semantic["damage_multiplier"])? / 100.)
        || !near(spread, number(&semantic["base"]["damage_spread"])? / 100.)
        || !near(crit, number(&semantic["attack_crit_chance"])? * 100.)
    {
        return None;
    }
    let curve = i.misc["monsterAllyDamageTable"].as_array()?;
    let levels = i.misc["minionLevelTable"].as_array()?;
    let mut bounds = BTreeMap::new();
    for (j, v) in levels.iter().enumerate() {
        let level = v.as_u64().filter(|n| *n > 0)?;
        let key = (j + 1).to_string();
        if i.level_scaling["minion_gem_level"][&key]["minion_level"] != level {
            return None;
        }
        let base = number(&i.default_monster_stats[level.to_string()]["minion_damage"])?;
        if base <= 0. || !near(base, number(curve.get(usize::try_from(level - 1).ok()?)?)?) {
            return None;
        }
        let center = base.floor() * factor;
        let lo = (center * (1. - spread) + 1e-10).floor();
        let hi = (center * (1. + spread) + 1e-10).floor();
        if lo < 0. || hi < lo || !hi.is_finite() {
            return None;
        }
        bounds.insert(key, json!({"actorLevel":level,"physical":[lo,hi]}));
    }
    Some(
        json!({"schema":1,"actor":spec.actor,"native":spec.native,"actionIds":[spec.basic,spec.command],"crit":crit,"factor":factor,"spread":spread,"levels":bounds}),
    )
}

/// Exact action coefficient and constant conversions, never derived from a
/// displayed tooltip, an assumed projectile overlap or an attack rate.
fn action_component(weapon: &Value, id: &str, raw: &Value, controlled: bool) -> Option<Value> {
    let tags = &raw["active_skill"]["types"];
    if !has(tags, "Attack") || !has(tags, "Hit") {
        return None;
    }
    let [set] = raw["stat_sets"].as_array()?.as_slice() else {
        return None;
    };
    if set["id"] != id
        || !flag(
            &set["static"],
            "action_attack_or_cast_time_uses_animation_length",
        )
        || flag(&set["static"], "is_commandable_skill") != controlled
    {
        return None;
    }
    let mult = number(&set["static"]["damage_multiplier"])?;
    if mult <= 0.
        || mult.fract() != 0.
        || set["per_level"]
            .as_object()?
            .values()
            .any(|r| r.get("damage_multiplier").is_some())
    {
        return None;
    }
    let mut converted = 0.;
    let mut shares = BTreeMap::new();
    for stat in set["static"]["stats"].as_array()? {
        let sid = stat["id"].as_str()?;
        if sid.contains("convert_to") {
            let ty = sid
                .strip_prefix("active_skill_base_physical_damage_%_to_convert_to_")
                .filter(|t| matches!(*t, "cold" | "fire" | "lightning" | "chaos"))?;
            let n = constant(set, sid)?;
            if !(0. ..=100.).contains(&n) || n.fract() != 0. || shares.insert(ty, n).is_some() {
                return None;
            }
            converted += n;
        }
    }
    if converted > 100. {
        return None;
    }
    if converted < 100. {
        shares.insert("physical", 100. - converted);
    }
    let mut result = BTreeMap::new();
    for (rank, row) in weapon["levels"].as_object()? {
        let lo = number(&row["physical"][0])?;
        let hi = number(&row["physical"][1])?;
        let typed = shares
            .iter()
            .map(|(ty, pct)| {
                (
                    *ty,
                    json!([lo * mult * pct / 10000., hi * mult * pct / 10000.]),
                )
            })
            .collect::<BTreeMap<_, _>>();
        result.insert(rank,json!({"actorLevel":row["actorLevel"],"hitRange":[lo*mult/100.,hi*mult/100.],"types":typed}));
    }
    let radius = constant(set, "active_skill_base_area_of_effect_radius")
        .filter(|n| *n > 0.)
        .map(|n| n / 10.);
    Some(
        json!({"schema":1,"id":id,"name":set["label_text"],"weaponCoefficient":mult/100.,"levels":result,"context":{},"animationDerivedTime":true,"radiusMetres":radius,"ownerFrenzyChargeOnCull":flag(&set["static"],"grant_owner_a_frenzy_charge_when_culling_an_enemy")}),
    )
}
fn crit_bonus(i: Inputs<'_>, constants: &Value) -> Option<f64> {
    let key = "base_critical_hit_damage_bonus";
    let mut total = 0.;
    for (raw, export) in [
        ("monster", "monsterConstants"),
        ("player_minion_intrinsic", "playerMinionIntrinsicStats"),
    ] {
        let n = number(&constants[raw][key])?;
        if !(0. ..=10000.).contains(&n) || !near(n, number(&i.misc[export][key])?) {
            return None;
        }
        total += n;
    }
    (total <= 10000.).then_some(total)
}
fn checked(
    i: Inputs<'_>,
    tables: &BTreeMap<String, Value>,
    spec: &FixedActor,
    detail: &Value,
) -> Option<(Value, Value)> {
    let grants = tables.get("raw-tables/GrantedEffects.min.json")?;
    let monsters = tables.get("raw-tables/MonsterVarieties.min.json")?;
    let types = tables.get("raw-tables/MonsterTypes.min.json")?;
    let minion_types = tables.get("raw-tables/MinionType.min.json")?;
    if detail["state"] != "released"
        || detail["effects"]
            .as_array()?
            .iter()
            .map(|v| v["id"].as_str())
            .collect::<Option<Vec<_>>>()?
            != [spec.grant, spec.wrapper]
    {
        return None;
    }
    let grant = row(grants, spec.grant)?;
    let raw_grant = &i.raw_skills[spec.grant];
    if !refers(&grant["MinionType"], "MinionType", spec.minion_type)
        || ![
            "CreatesMinion",
            "CreatesCompanion",
            "MinionsAreUndamagable",
            "CommandableMinion",
        ]
        .iter()
        .all(|t| has(&raw_grant["active_skill"]["types"], t))
        || row(minion_types, spec.minion_type)?["Invulnerable"] != true
    {
        return None;
    }
    let [grant_set] = raw_grant["stat_sets"].as_array()?.as_slice() else {
        return None;
    };
    let count = constant(grant_set, "skill_desired_amount_override")?;
    if count.fract() != 0.
        || !(1. ..=100.).contains(&count)
        || !flag(
            &grant_set["static"],
            "use_owners_culling_threshold_instead_of_your_own",
        )
    {
        return None;
    }
    let actor = row(monsters, spec.native)?;
    let ty = row(types, spec.monster_type)?;
    let weapon = checked_actor_weapon(
        i,
        spec,
        actor,
        ty,
        &tables["monsters.min.json"][spec.native],
    )?;
    // The owning children are unique to this independently exported actor.
    for child in [spec.basic, spec.command] {
        let mut owners = monsters
            .as_array()?
            .iter()
            .filter(|v| has(&v["GrantedEffects"]["Ids"], child));
        if owners.next()?["Id"] != spec.native
            || owners.next().is_some()
            || row(grants, child)?["IsSupport"] != false
        {
            return None;
        }
    }
    let other = &tables["calculator/Skills/other.min.json"];
    let command = &i.raw_skills[spec.wrapper];
    let [wrap_set] = command["stat_sets"].as_array()?.as_slice() else {
        return None;
    };
    let export = &other[spec.wrapper];
    if other[spec.grant]["fromItem"] != true
        || export["fromItem"] != true
        || !has(&command["active_skill"]["types"], "CommandsMinions")
        || !flag(&wrap_set["static"], "skill_is_command")
        || !flag(&wrap_set["static"], "base_deal_no_damage")
        || !near(
            number(&command["cast_time"])? / 1000.,
            number(&export["castTime"])?,
        )
        || !export["levels"]
            .as_array()?
            .iter()
            .all(|v| v["cost"]["Mana"] == command["static"]["costs"]["Mana"])
    {
        return None;
    }
    let basic = action_component(&weapon, spec.basic, &i.raw_skills[spec.basic], false)?;
    let child = &i.raw_skills[spec.command];
    let component = action_component(&weapon, spec.command, child, true)?;
    let cooldown = child["static"]["cooldown"].as_u64().filter(|n| *n > 0)?;
    let uses = child["static"]["stored_uses"].as_u64().filter(|n| *n > 0)?;
    let rank_bases = weapon["levels"]
        .as_object()?
        .iter()
        .map(|(rank, r)| (rank.clone(), json!({"actorLevel":r["actorLevel"]})))
        .collect::<BTreeMap<_, _>>();
    let actions=[spec.basic,spec.command].iter().map(|id|{
        let raw=&i.raw_skills[*id];
        let sets=raw["stat_sets"].as_array()?.iter().map(|v|json!({"id":v["id"],"label":v["label_text"],"static":v["static"],"perLevel":v["per_level"]})).collect::<Vec<_>>();
        Some(json!({"id":id,"name":raw["active_skill"]["display_name"],"types":raw["active_skill"]["types"],"description":raw["active_skill"]["description"],"statSets":sets}))
    }).collect::<Option<Vec<_>>>()?;
    let actor_source = json!({"schema":1,"actors":{(spec.actor):{"grant":spec.grant,"source":{"actor":spec.actor,"nativeId":spec.native,"name":actor["Name"],"actions":actions,"baseDefence":{"rankBases":rank_bases},"invulnerable":true,"desiredCount":count,"usesOwnerCullThreshold":true}}},"baseCritBonus":crit_bonus(i,&tables["character_constants.min.json"])?});
    let hit = json!({"schema":1,"grant":spec.grant,"actor":spec.actor,"command":spec.wrapper,"action":spec.command,"name":component["name"],"description":child["active_skill"]["description"],"weapon":weapon,"component":component,"basicComponent":basic,"actionMs":null,"animationDerivedTime":true,"cooldownMs":cooldown,"storedUses":uses,"allyThresholds":null});
    Some((actor_source, hit))
}

/// Both current native staging and immutable source re-derivation use this
/// contract. Missing optional raw source/unknown future identity stays absent.
pub fn apply(gems: &mut BTreeMap<String, SourceGem>, tables: &BTreeMap<String, Value>) -> usize {
    if !tables.contains_key("raw-tables/GrantedEffects.min.json") {
        return 0;
    }
    let i = Inputs {
        raw_skills: &tables["skills.min.json"],
        actors: &tables["calculator/Minions.min.json"],
        actor_actions: &tables["calculator/Skills/minion.min.json"],
        misc: &tables["calculator/Misc.min.json"],
        level_scaling: &tables["level_scaling.min.json"],
        default_monster_stats: &tables["default_monster_stats.min.json"],
    };
    let mut count = 0;
    for gem in gems.values_mut() {
        if gem.detail.get("sourceMinionActors").is_some() {
            continue;
        }
        for spec in FIXED {
            if let Some((actor, hit)) = checked(i, tables, spec, &gem.detail) {
                gem.detail["sourceMinionActors"] = actor;
                gem.detail["sourceMinionWeaponCommand"] = hit;
                count += 1;
                break;
            }
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires independently verified official raw companion source"]
    fn actual_fixed_companion_actor_action_projection() {
        let root = std::path::PathBuf::from(std::env::var_os("EXILE_QA_COMPANION_SOURCE").unwrap());
        let raw = std::fs::read(root.join("manifest.json")).unwrap();
        let manifest: Value = serde_json::from_slice(&raw).unwrap();
        use sha2::{Digest, Sha256};
        let tables = patches::source_tables::open_verified_source(
            &root,
            manifest["gameVersion"].as_str().unwrap(),
            manifest["archive"]["sha256"].as_str().unwrap(),
            &format!("{:x}", Sha256::digest(&raw)),
        )
        .unwrap()
        .tables;
        let mut gems = crate::source_skills::normalize_gems(
            &tables["skill_gems.min.json"],
            &tables["skills.min.json"],
        )
        .unwrap();
        assert_eq!(apply(&mut gems, &tables), 1);
        let id = "Metadata/Items/Gems/SkillGemMistRaven";
        let d = &gems[id].detail;
        let row = &d["sourceMinionWeaponCommand"];
        assert_eq!(row["actor"], "MistRavenCompanion");
        assert_eq!(row["action"], "MistRavenCommandDiveBomb");
        assert_eq!(row["basicComponent"]["id"], "MistRavenDriveByAttack");
        assert_eq!(
            row["component"]["levels"]["20"]["hitRange"],
            json!([2440., 3670.])
        );
        assert_eq!(
            row["component"]["levels"]["20"]["types"]["chaos"],
            json!([1708., 2569.])
        );
        assert_eq!(
            row["basicComponent"]["levels"]["20"]["hitRange"],
            json!([732., 1101.])
        );
        assert_eq!(row["cooldownMs"], 12000);
        assert!(row["actionMs"].is_null());
        assert_eq!(row["animationDerivedTime"], true);
        assert_eq!(
            d["sourceMinionActors"]["actors"]["MistRavenCompanion"]["source"]["invulnerable"],
            true
        );
        assert!(d.get("sourceMinionBasic").is_none());
        let mut forged = tables.clone();
        let tab = forged
            .get_mut("raw-tables/MonsterVarieties.min.json")
            .unwrap()
            .as_array_mut()
            .unwrap();
        tab.iter_mut().find(|r| r["Id"] == FIXED[0].native).unwrap()["GrantedEffects"]["Ids"][1] =
            json!("SomeOtherAction");
        let mut gems = crate::source_skills::normalize_gems(
            &forged["skill_gems.min.json"],
            &forged["skills.min.json"],
        )
        .unwrap();
        assert_eq!(apply(&mut gems, &forged), 0);
    }
}
