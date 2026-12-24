//! Exact minion weapon foundations, independent of any basic attack or
//! command. An owned actor may have no automatic physical attack whatsoever.
use crate::source_actors::Inputs;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn finite(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6
}

/// Verify actor identity, the ordered action ownership, and every independently
/// exported rank/weapon input. Retain the game's unconverted actor weapon roll.
/// A caller must separately prove that a particular skill uses this weapon.
pub fn checked_weapon(
    i: Inputs<'_>,
    monsters: &Value,
    native: &str,
    actor_id: &str,
) -> Option<Value> {
    let actor = i.actors.get(actor_id)?;
    let raw = monsters.get(native)?;
    let owned = raw["granted_effects"].as_array()?;
    if owned.is_empty()
        || raw["granted_effects"] != actor["skillList"]
        || raw["base"]["is_summoned"] != true
        || raw["base"]["base_damage_ignores_attack_speed"] != true
        || actor["baseDamageIgnoresAttackSpeed"] != true
        || actor["hostile"] == true
        || actor
            .get("modList")
            .is_some_and(|v| !v.is_null() && !v.as_array().is_some_and(Vec::is_empty))
    {
        return None;
    }
    let factor = finite(&raw["damage_multiplier"])? / 100.;
    let spread = finite(&raw["base"]["damage_spread"])? / 100.;
    let crit = finite(&raw["attack_crit_chance"])? * 100.;
    let attack_time = finite(&raw["attack_time"])? / 1000.;
    if factor <= 0.
        || !(0. ..=1.).contains(&spread)
        || !(0. ..=100.).contains(&crit)
        || attack_time <= 0.
        || !same(factor, finite(&actor["damage"])?)
        || !same(spread, finite(&actor["damageSpread"])?)
        || !same(crit, finite(&actor["critChance"])?)
        || !same(attack_time, finite(&actor["attackTime"])?)
    {
        return None;
    }
    let levels = i.misc["minionLevelTable"].as_array()?;
    if levels.is_empty() {
        return None;
    }
    let curve = i.misc["monsterAllyDamageTable"].as_array()?;
    let mut bounds = BTreeMap::new();
    for (j, v) in levels.iter().enumerate() {
        let level = v.as_u64().filter(|n| *n > 0)?;
        let key = (j + 1).to_string();
        if i.level_scaling["minion_gem_level"][&key]["minion_level"] != level {
            return None;
        }
        let base = finite(&i.default_monster_stats[level.to_string()]["minion_damage"])?;
        if base <= 0. || !same(base, finite(curve.get(usize::try_from(level - 1).ok()?)?)?) {
            return None;
        }
        let center = base.floor() * factor;
        let lo = (center * (1. - spread) + 1e-10).floor();
        let hi = (center * (1. + spread) + 1e-10).floor();
        if !hi.is_finite() || hi < lo || lo < 0. {
            return None;
        }
        bounds.insert(key, json!({"actorLevel":level,"physical":[lo,hi]}));
    }
    // The source attack time is an identity check only, not a command rate.
    Some(json!({
        "schema":1,"actor":actor_id,"native":native,"actionIds":owned,
        "crit":crit,"factor":factor,"spread":spread,"levels":bounds
    }))
}

/// Independent typed weapon damage per command hit. Conversion is a partition
/// of one attack, not multiple hits/crit chances. Contextual extra damage is
/// separate; a consumer must not advertise this subtotal as complete damage.
pub fn checked_component(weapon: &Value, id: &str, raw: &Value, exported: &Value) -> Option<Value> {
    let owned = weapon["actionIds"].as_array()?;
    if owned.iter().filter(|v| *v == id).count() != 1
        || !["Attack", "Hit"].iter().all(|tag| {
            raw["active_skill"]["types"]
                .as_array()
                .is_some_and(|tags| tags.iter().any(|t| t == tag))
        })
    {
        return None;
    }
    let [set] = raw["stat_sets"].as_array()?.as_slice() else {
        return None;
    };
    let [export] = exported["statSets"].as_array()?.as_slice() else {
        return None;
    };
    if set["id"] != id {
        return None;
    }
    let stats = set["static"]["stats"].as_array()?;
    let command = stats
        .iter()
        .filter(|s| s["id"] == "is_commandable_skill" && s["value"] == 1)
        .count();
    if command != 1
        || !export["stats"]
            .as_array()?
            .iter()
            .any(|s| s == "is_commandable_skill")
    {
        return None;
    }
    let static_mult = finite(&set["static"]["damage_multiplier"])?;
    if static_mult <= 0.
        || static_mult.fract() != 0.
        || set["per_level"]
            .as_object()?
            .values()
            .any(|r| r.get("damage_multiplier").is_some())
    {
        return None;
    }
    let levels = exported["levels"].as_array()?;
    if levels.is_empty()
        || !levels
            .iter()
            .all(|r| finite(&r["baseMultiplier"]).is_some_and(|n| same(n, static_mult / 100.)))
    {
        return None;
    }
    let const_value = |id: &str| -> Option<f64> {
        let mut raw = stats
            .iter()
            .enumerate()
            .filter(|(_, s)| s["id"] == id && s["type"] == "constant");
        let (position, v) = raw.next()?;
        if raw.next().is_some()
            || set["per_level"]
                .as_object()?
                .values()
                .any(|r| !r["stats"][position].is_null())
        {
            return None;
        }
        let mut ex = export["constantStats"]
            .as_array()?
            .iter()
            .filter(|s| s[0] == id);
        let x = ex.next()?;
        if ex.next().is_some() {
            return None;
        }
        let n = finite(&v["value"])?;
        same(n, finite(&x[1])?).then_some(n)
    };
    let conversions = stats
        .iter()
        .filter_map(|s| s["id"].as_str().filter(|id| id.contains("convert_to")));
    let mut shares = BTreeMap::new();
    let mut converted = 0.;
    let prefix = "active_skill_base_physical_damage_%_to_convert_to_";
    for id in conversions {
        let ty = id
            .strip_prefix(prefix)
            .filter(|ty| matches!(*ty, "cold" | "fire" | "lightning" | "chaos"))?;
        let n = const_value(id)?;
        if !(0. ..=100.).contains(&n) || n.fract() != 0. || shares.insert(ty, n).is_some() {
            return None;
        }
        converted += n;
    }
    // A changed exporter-only conversion is not silently discarded.
    let ex = export["constantStats"].as_array()?;
    if converted > 100.
        || ex.iter().any(|s| {
            s[0].as_str()
                .is_some_and(|id| id.contains("convert_to") && !stats.iter().any(|v| v["id"] == id))
        })
    {
        return None;
    }
    if converted < 100. {
        shares.insert("physical", 100. - converted);
    }
    let mut result = BTreeMap::new();
    for (rank, row) in weapon["levels"].as_object()? {
        let [lo, hi] = [finite(&row["physical"][0])?, finite(&row["physical"][1])?];
        let bounds = [lo * static_mult / 100., hi * static_mult / 100.];
        // Whole source weapon rolls, coefficient and conversion percentages
        // form an exact integer numerator over 10000. Divide once rather
        // than subtracting rounded binary percentages (e.g. 1 - 0.7).
        let typed = shares
            .iter()
            .map(|(ty, pct)| {
                (
                    *ty,
                    json!([
                        lo * static_mult * pct / 10000.,
                        hi * static_mult * pct / 10000.
                    ]),
                )
            })
            .collect::<BTreeMap<_, _>>();
        result.insert(
            rank,
            json!({"actorLevel":row["actorLevel"],"hitRange":bounds,"types":typed}),
        );
    }
    let mut context = BTreeMap::new();
    // Exactly sourced additional/conditional inputs; they remain declarative.
    // No implicit target, raven count, overlapping volley, tick rate or uptime.
    for (source, key) in [
        (
            "arsonist_destructive_link_%_of_life_as_fire_damage",
            "extraFirePercentOfTargetAllyMaximumLife",
        ),
        ("death_from_above_number_of_volleys", "listedVolleys"),
        ("death_from_above_volley_delay_ms", "listedVolleyIntervalMs"),
        ("explosion_delay_ms", "listedExplosionDelayMs"),
        ("display_commanded_skill_ravens_expended", "ravensExpended"),
        (
            "tangmazu_mad_flight_damage_tick_delay_ms",
            "listedTickIntervalMs",
        ),
        ("base_skill_effect_duration", "listedDurationMs"),
    ] {
        if stats.iter().any(|s| s["id"] == source) {
            let n = const_value(source)?;
            if n < 0. {
                return None;
            }
            context.insert(key, json!(n));
        }
    }
    if context.contains_key("extraFirePercentOfTargetAllyMaximumLife") {
        let qid = "arsonist_destructive_link_%_of_life_as_fire_damage";
        let [q] = set["static"]["quality_stats"].as_array()?.as_slice() else {
            return None;
        };
        let [x] = exported["qualityStats"].as_array()?.as_slice() else {
            return None;
        };
        let n = finite(&q["stats"][qid])? / 1000.;
        if x[0] != qid || n < 0. || !same(n, finite(&x[1])?) {
            return None;
        }
        context.insert("extraFirePercentPerQualityPoint", json!(n));
    }
    Some(
        json!({"schema":1,"id":id,"weaponCoefficient":static_mult/100.,"levels":result,"context":context}),
    )
}

/// The player command's rank-specific selected ally eligibility is a separate
/// input from the minion actor's rank. Read the actual player tooltip stat from
/// both sources; do not index the child action's odd actor-level table as gems.
pub fn checked_ally_thresholds(raw: &Value, exported: &Value) -> Option<BTreeMap<String, f64>> {
    let id = "command_minion_target_ally_below_x_life";
    let [s] = raw["stat_sets"].as_array()?.as_slice() else {
        return None;
    };
    let [e] = exported["statSets"].as_array()?.as_slice() else {
        return None;
    };
    for flag in [
        "command_minion_target_untargeted_ally",
        "command_minion_cannot_target_non_damageable_minions",
    ] {
        let raws = s["static"]["stats"].as_array()?;
        if raws
            .iter()
            .filter(|v| v["id"] == flag && v["type"] == "implicit" && v["value"] == 1)
            .count()
            != 1
            || e["stats"]
                .as_array()?
                .iter()
                .filter(|v| **v == flag)
                .count()
                != 1
        {
            return None;
        }
    }
    let mut raw_ids = s["static"]["stats"]
        .as_array()?
        .iter()
        .enumerate()
        .filter(|(_, r)| r["id"] == id);
    let (ri, rs) = raw_ids.next()?;
    if raw_ids.next().is_some() || rs["interpolation"] != 1 || rs["type"] != "additional" {
        return None;
    }
    let mut exp_ids = e["stats"]
        .as_array()?
        .iter()
        .enumerate()
        .filter(|(_, v)| *v == id);
    let (ei, _) = exp_ids.next()?;
    if exp_ids.next().is_some() {
        return None;
    }
    let exp = e["levels"].as_array()?;
    if exp.is_empty() || exp.len() != s["per_level"].as_object()?.len() {
        return None;
    }
    let mut thresholds = BTreeMap::new();
    for (j, row) in exp.iter().enumerate() {
        let rank = (j + 1).to_string();
        let data = &s["per_level"][&rank];
        let n = finite(&data["stats"][ri]["value"])?;
        // The exporter serializes this continuous raw rank coordinate as f32.
        if (finite(&data["actor_level"])? - finite(&row["actorLevel"])?).abs() > 1e-4
            || n < 0.
            || row["statInterpolation"][ei] != 1
            || !same(n, finite(&row[(ei + 1).to_string()])?)
        {
            return None;
        }
        thresholds.insert(rank, n);
    }
    Some(thresholds)
}

/// Attach only independently proved owned weapon-command components. The
/// underlying grant (gem, ascendancy or equipped item) remains a separate
/// build ownership decision. This projection does not add a skill slot.
pub fn apply(
    gems: &mut BTreeMap<String, crate::source_skills::SourceGem>,
    i: Inputs<'_>,
    monsters: &Value,
    player_wrappers: &Value,
) -> usize {
    let identities: Value = serde_json::from_str(include_str!("source-actor-identities.json"))
        .expect("checked actor identifiers");
    let mut count = 0;
    for gem in gems.values_mut() {
        let project = (|| -> Option<Value> {
            if gem.detail["state"] != "released" || gem.detail.get("sourceMinionCommands").is_some()
            {
                return None;
            }
            let owners = gem.detail["sourceMinionActors"]["actors"].as_object()?;
            if owners.len() != 1 {
                return None;
            }
            let (actor, owner) = owners.iter().next()?;
            let (grant, wrapper, action) = match actor.as_str() {
                "RaisedSkeletonArsonist" => (
                    "SummonSkeletalArsonistsPlayer",
                    "CommandSkeletalArsonistPlayer",
                    "DestructiveLinkSkeletonBombadierMinion",
                ),
                "TacticianMinion" => (
                    "SupportingFirePlayer",
                    "CommandDeathFromAbovePlayer",
                    "DeathFromAboveDaemonMinion",
                ),
                "MistRaven" => (
                    "SummonSpiralingConspiracyPlayer",
                    "CommandMadFlightPlayer",
                    "TangmazuMadFlightMinion",
                ),
                _ => return None,
            };
            let effects = gem.detail["effects"].as_array()?;
            if effects.len() != 2
                || effects[0]["id"] != grant
                || effects[1]["id"] != wrapper
                || owner["grant"] != grant
            {
                return None;
            }
            let tags = i.raw_skills[grant]["active_skill"]["types"].as_array()?;
            if !tags.iter().any(|t| t == "CreatesMinion") {
                return None;
            }
            let wrapper_raw = &i.raw_skills[wrapper];
            if !wrapper_raw["active_skill"]["types"]
                .as_array()?
                .iter()
                .any(|t| t == "CommandsMinions")
            {
                return None;
            }
            let [wrapper_set] = wrapper_raw["stat_sets"].as_array()?.as_slice() else {
                return None;
            };
            let flags = wrapper_set["static"]["stats"].as_array()?;
            if !["skill_is_command", "base_deal_no_damage"]
                .iter()
                .all(|id| {
                    flags
                        .iter()
                        .filter(|s| s["id"] == *id && s["value"] == 1)
                        .count()
                        == 1
                })
            {
                return None;
            }
            let native = identities["actors"][actor].as_str()?;
            if owner["source"]["nativeId"] != native {
                return None;
            }
            let weapon = checked_weapon(i, monsters, native, actor)?;
            let raw = &i.raw_skills[action];
            let export = &i.actor_actions[action];
            let hit = checked_component(&weapon, action, raw, export)?;
            let action_ms = finite(&raw["cast_time"])?;
            if action_ms <= 0. || !same(action_ms / 1000., finite(&export["castTime"])?) {
                return None;
            }
            let cooldown = finite(&raw["static"]["cooldown"]);
            let stored = raw["static"]["stored_uses"].as_u64();
            if cooldown.is_some_and(|n| n < 0.)
                || stored == Some(0)
                || !export["levels"].as_array()?.iter().all(|e| {
                    let cd = match (cooldown, finite(&e["cooldown"])) {
                        (Some(a), Some(b)) => same(a / 1000., b),
                        (None, None) => e["cooldown"].is_null(),
                        _ => false,
                    };
                    cd && e["storedUses"].as_u64() == stored
                })
            {
                return None;
            }
            let thresholds = if hit["context"]
                .get("extraFirePercentOfTargetAllyMaximumLife")
                .is_some()
            {
                Some(checked_ally_thresholds(
                    wrapper_raw,
                    &player_wrappers[wrapper],
                )?)
            } else {
                None
            };
            Some(
                json!({"schema":1,"grant":grant,"actor":actor,"command":wrapper,"action":action,"name":export["name"],"description":raw["active_skill"]["description"],"weapon":weapon,"component":hit,"actionMs":action_ms,"cooldownMs":cooldown,"storedUses":stored,"allyThresholds":thresholds}),
            )
        })();
        if let Some(row) = project {
            gem.detail["sourceMinionWeaponCommand"] = row;
            count += 1;
        }
    }
    count
}

/// Exact class node for the single-owned Supporting Fire command. The generic
/// build ownership checker validates allocation and official displayed node.
pub fn apply_class_grant(
    gems: &mut BTreeMap<String, crate::source_skills::SourceGem>,
    tree: &Value,
) -> bool {
    let id = "Metadata/Items/Gems/SkillGemAscendancySupportingFire";
    let node = &tree["passives"]["1988"];
    if node["hash"] != 1988 || node["ascendancy"] != "Mercenary1" || node["granted_skill"] != id {
        return false;
    }
    let Some(g) = gems.get_mut(id) else {
        return false;
    };
    let row = &g.detail["sourceMinionWeaponCommand"];
    if row["actor"] != "TacticianMinion"
        || row["grant"] != "SupportingFirePlayer"
        || row["action"] != "DeathFromAboveDaemonMinion"
        || row["command"] != "CommandDeathFromAbovePlayer"
    {
        return false;
    }
    let actions = &g.detail["sourceMinionActors"]["actors"]["TacticianMinion"]["source"]["actions"];
    let Some([child]) = actions.as_array().map(Vec::as_slice) else {
        return false;
    };
    if child["id"] != row["action"] {
        return false;
    }
    g.detail["sourceGrantedCommand"] = json!({"schema":1,"node":"1988","ownerNode":"1988","ascendancy":"Mercenary1","ownerGem":id,
        "ownerGrant":row["grant"],"actor":row["actor"],"command":row["command"],"action":row["action"],"offset":0,"actionSource":child,"hit":row});
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_weapon_is_not_a_basic_attack_and_refuses_mismatched_raw_inputs() {
        let mut monsters = json!({"native":{"granted_effects":["SpecialCommand"],
            "base":{"is_summoned":true,"base_damage_ignores_attack_speed":true,"damage_spread":30},
            "damage_multiplier":70,"attack_crit_chance":0.05,"attack_time":1000}});
        let actors = json!({"actor":{"skillList":["SpecialCommand"],"baseDamageIgnoresAttackSpeed":true,
            "damage":0.7,"damageSpread":0.3,"critChance":5,"attackTime":1}});
        let misc = json!({"minionLevelTable":[1],"monsterAllyDamageTable":[204.0399932861328]});
        let levels = json!({"minion_gem_level":{"1":{"minion_level":1}}});
        let defaults = json!({"1":{"minion_damage":204.0399932861328}});
        let none = Value::Null;
        let i = Inputs {
            raw_skills: &none,
            actors: &actors,
            actor_actions: &none,
            misc: &misc,
            level_scaling: &levels,
            default_monster_stats: &defaults,
        };
        let row = checked_weapon(i, &monsters, "native", "actor").unwrap();
        assert_eq!(row["levels"]["1"]["physical"], json!([99.0, 185.0]));
        assert_eq!(row["crit"], 5.0);
        assert!(row.get("seconds").is_none());
        monsters["native"]["base"]["damage_spread"] = json!(20);
        assert!(checked_weapon(i, &monsters, "native", "actor").is_none());
        monsters["native"]["base"]["damage_spread"] = json!(30);
        monsters["native"]["granted_effects"] = json!(["OtherAction"]);
        assert!(checked_weapon(i, &monsters, "native", "actor").is_none());
    }
    #[test]
    #[ignore = "requires independently acquired and verified current source tables"]
    fn actual_current_weapon_foundations_have_exact_raw_export_parity() {
        let root = std::path::PathBuf::from(
            std::env::var_os("EXILE_QA_WEAPON_SOURCE").expect("verified current archive fixture"),
        );
        let read = |file: &str| -> Value {
            serde_json::from_slice(&std::fs::read(root.join(file)).unwrap()).unwrap()
        };
        let monsters = read("monsters.min.json");
        let actors = read("Minions.min.json");
        let misc = read("Misc.min.json");
        let levels = read("level_scaling.min.json");
        let defaults = read("default_monster_stats.min.json");
        let raw_skills = read("skills.min.json");
        let actions = read("minion.min.json");
        let wrappers = read("act_int.min.json");
        let i = Inputs {
            raw_skills: &raw_skills,
            actors: &actors,
            actor_actions: &actions,
            misc: &misc,
            level_scaling: &levels,
            default_monster_stats: &defaults,
        };
        let mut gems =
            crate::source_skills::normalize_gems(&read("skill_gems.min.json"), &raw_skills)
                .unwrap();
        crate::source_actor_rules::apply(&mut gems, i, &monsters).unwrap();
        assert_eq!(apply(&mut gems, i, &monsters, &wrappers), 3);
        for id in [
            "SkillGemSkeletalArsonist",
            "SkillGemAscendancySupportingFire",
            "SkillGemSpiralingConspiracy",
        ] {
            let gem = &gems[&format!("Metadata/Items/Gems/{id}")];
            assert_eq!(gem.detail["sourceMinionWeaponCommand"]["schema"], 1);
            let projected = &gem.detail["sourceMinionWeaponCommand"];
            assert_eq!(
                *projected,
                serde_json::from_slice::<Value>(&serde_json::to_vec(projected).unwrap()).unwrap()
            );
        }
        let thresholds = checked_ally_thresholds(
            &raw_skills["CommandSkeletalArsonistPlayer"],
            &wrappers["CommandSkeletalArsonistPlayer"],
        )
        .unwrap();
        assert_eq!(thresholds["20"], 1379.);
        let mut forged = wrappers["CommandSkeletalArsonistPlayer"].clone();
        forged["statSets"][0]["levels"][19]["1"] = json!(1380);
        assert!(
            checked_ally_thresholds(&raw_skills["CommandSkeletalArsonistPlayer"], &forged)
                .is_none()
        );
        let identities: Value =
            serde_json::from_str(include_str!("source-actor-identities.json")).unwrap();
        for (actor, expected) in [
            ("RaisedSkeletonArsonist", json!([99.0, 185.0])),
            ("TacticianMinion", json!([109.0, 164.0])),
            ("MistRaven", json!([109.0, 164.0])),
        ] {
            let native = identities["actors"][actor].as_str().unwrap();
            let row = checked_weapon(i, &monsters, native, actor).expect(actor);
            assert_eq!(row["levels"]["20"]["actorLevel"], 40);
            assert_eq!(row["levels"]["20"]["physical"], expected);
            assert_eq!(
                row["levels"].as_object().unwrap().len(),
                misc["minionLevelTable"].as_array().unwrap().len()
            );
            assert_eq!(row["crit"], 5.0);
            eprintln!("{actor}: all exact rank rows, Lv40 {}", row["levels"]["20"]);
            let (action, lo, hi) = match actor {
                "RaisedSkeletonArsonist" => ("DestructiveLinkSkeletonBombadierMinion", 297., 555.),
                "TacticianMinion" => ("DeathFromAboveDaemonMinion", 831.67, 1251.32),
                "MistRaven" => ("TangmazuMadFlightMinion", 599.5, 902.),
                _ => unreachable!(),
            };
            let component = checked_component(&row, action, &raw_skills[action], &actions[action])
                .expect(action);
            let rank = &component["levels"]["20"];
            assert!(same(finite(&rank["hitRange"][0]).unwrap(), lo));
            assert!(same(finite(&rank["hitRange"][1]).unwrap(), hi));
            if actor == "RaisedSkeletonArsonist" {
                assert_eq!(rank["types"]["fire"], json!([297., 555.]));
                assert_eq!(
                    component["context"]["extraFirePercentOfTargetAllyMaximumLife"],
                    8.
                );
                assert_eq!(component["context"]["extraFirePercentPerQualityPoint"], 0.2);
            } else if actor == "MistRaven" {
                assert!(same(finite(&rank["types"]["chaos"][0]).unwrap(), 419.65));
                assert!(same(finite(&rank["types"]["physical"][0]).unwrap(), 179.85));
                assert_eq!(component["context"]["ravensExpended"], 10.);
            } else {
                assert_eq!(component["context"]["listedVolleys"], 6.);
                assert_eq!(component["context"]["listedVolleyIntervalMs"], 750.);
            }
            eprintln!("{action}: {rank}; {}", component["context"]);
            let mut forged = actions[action].clone();
            forged["levels"][0]["baseMultiplier"] = json!(999.);
            assert!(checked_component(&row, action, &raw_skills[action], &forged).is_none());
        }
    }
}
