//! Current-source minion base actions. Exact grant/actor ownership comes from
//! the independently reviewed stable game IDs; every curve value and action
//! identity is re-derived from the selected version's official export.
use crate::source_skills::SourceGem;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub struct Inputs<'a> {
    pub raw_skills: &'a Value,
    pub actors: &'a Value,
    pub actor_actions: &'a Value,
    pub misc: &'a Value,
    pub level_scaling: &'a Value,
    pub default_monster_stats: &'a Value,
}

/// Produce ordinary basic attacks for all singly-owned actors with verified
/// automatic single-hit weapon rolls; do not infer commands, summons or AI.
pub fn apply_basic_attacks(
    gems: &mut BTreeMap<String, SourceGem>,
    i: Inputs<'_>,
) -> Result<usize, String> {
    let registry: Value =
        serde_json::from_str(include_str!("../../calc/src/minion-condition-actions.json"))
            .map_err(|e| e.to_string())?;
    let grants = registry["grants"]
        .as_object()
        .ok_or("Missing checked grant ownership registry.")?;
    let levels = i.misc["minionLevelTable"]
        .as_array()
        .ok_or("Missing current minion rank table.")?;
    let damage = i.misc["monsterAllyDamageTable"]
        .as_array()
        .ok_or("Missing current ally damage curve.")?;
    if levels.is_empty() || damage.is_empty() {
        return Err("Empty current minion curve.".into());
    }
    let mut verified = BTreeMap::new();
    for (index, v) in levels.iter().enumerate() {
        let level = v
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or("Invalid current minion level.")?;
        let rank = (index + 1).to_string();
        if i.level_scaling["minion_gem_level"][&rank]["minion_level"] != level {
            return Err("Current raw and exported minion levels disagree.".into());
        }
        let raw = i.default_monster_stats[level.to_string()]["minion_damage"]
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.)
            .ok_or("Missing exact raw ally damage.")?;
        let projected = damage
            .get(level as usize - 1)
            .and_then(Value::as_f64)
            .ok_or("Missing generated ally damage.")?;
        if (raw - projected).abs() > 1e-6 {
            return Err("Current raw and exported ally damage disagree.".into());
        }
        verified.insert(rank, raw.floor());
    }
    let mut count = 0;
    for gem in gems.values_mut() {
        if let Some(detail) = gem.detail.as_object_mut() {
            detail.remove("sourceMinionBasic");
        }
        if gem.detail["state"] != "released" {
            continue;
        }
        let Some(effects) = gem.detail["effects"].as_array() else {
            continue;
        };
        let mut matches = effects.iter().filter_map(|e| {
            e["id"]
                .as_str()
                .and_then(|id| grants.get(id).map(|a| (id, a)))
        });
        let Some((grant, ids)) = matches.next() else {
            continue;
        };
        if matches.next().is_some() {
            continue;
        }
        let Some(ids) = ids.as_array() else {
            continue;
        };
        let [actor_id] = ids.as_slice() else {
            continue;
        };
        let Some(actor_id) = actor_id.as_str() else {
            continue;
        };
        let actor = &i.actors[actor_id];
        let Some(action) = actor["skillList"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_str)
        else {
            continue;
        };
        let source = &i.raw_skills[action];
        let current = &i.actor_actions[action];
        if current["name"] != "Basic Attack"
            || source["active_skill"]["display_name"] != "Basic Attack"
            || !source["active_skill"]["types"]
                .as_array()
                .is_some_and(|tags| {
                    tags.iter().any(|t| t == "Attack") && tags.iter().any(|t| t == "Hit")
                })
            || actor["baseDamageIgnoresAttackSpeed"] != true
        {
            continue;
        }
        if actor
            .get("modList")
            .is_some_and(|v| !v.is_null() && !v.as_array().is_some_and(Vec::is_empty))
        {
            continue;
        }
        let Some(factor) = actor["damage"]
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.)
        else {
            continue;
        };
        let Some(spread) = actor["damageSpread"]
            .as_f64()
            .filter(|n| (0. ..=1.).contains(n))
        else {
            continue;
        };
        let Some(seconds) = actor["attackTime"]
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.)
        else {
            continue;
        };
        let Some(crit) = actor["critChance"]
            .as_f64()
            .filter(|n| (0. ..=100.).contains(n))
        else {
            continue;
        };
        let bounds = verified
            .iter()
            .map(|(rank, base)| {
                let center = base * factor;
                (
                    rank.clone(),
                    json!([
                        (center * (1. - spread) + 1e-10).floor(),
                        (center * (1. + spread) + 1e-10).floor(),
                        1
                    ]),
                )
            })
            .collect::<BTreeMap<_, _>>();
        gem.detail["sourceMinionBasic"] = json!({"schema":1,"grant":grant,"actor":actor_id,"action":action,"name":"Basic Attack","element":"physical","attack":true,"seconds":seconds,"crit":crit,"levels":bounds,"source":"Current official ally level/damage, exact actor factor/spread, exact basic action and independent grant ownership registry"});
        count += 1;
    }
    Ok(count)
}

/// Reuse the exact actor-level effectiveness formula proven in PoB2
/// v0.26.0 CalcTools.lua buildSkillInstanceStats (interpolation type 3).
/// Both raw and calculator exports must agree on every parameter/row.
/// Only known repeatable primary spell actions are eligible: no command,
/// explosion overlap, infusion or trigger frequency is inferred.
pub fn apply_current_basic_actions(
    gems: &mut BTreeMap<String, SourceGem>,
    i: Inputs<'_>,
    game_constants: &Value,
) -> Result<usize, String> {
    let count = apply_basic_attacks(gems, i)?;
    let registry: Value =
        serde_json::from_str(include_str!("../../calc/src/minion-condition-actions.json"))
            .map_err(|e| e.to_string())?;
    let grants = registry["grants"]
        .as_object()
        .ok_or("Missing checked grant registry.")?;
    let levels = i.misc["minionLevelTable"]
        .as_array()
        .ok_or("Missing current minion rank table.")?;
    let base_constant = game_constants["SkillDamageBaseEffectiveness"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.)
        .ok_or("Missing current spell scaling constant.")?;
    if i.misc["gameConstants"]["SkillDamageBaseEffectiveness"].as_f64() != Some(base_constant) {
        return Err("Raw and calculator spell effectiveness constants disagree.".into());
    }
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let mut spells = 0;
    for gem in gems.values_mut() {
        if gem.detail["state"] != "released" || gem.detail.get("sourceMinionBasic").is_some() {
            continue;
        }
        let Some(effects) = gem.detail["effects"].as_array() else {
            continue;
        };
        let owned = effects
            .iter()
            .filter_map(|e| {
                let grant = e["id"].as_str()?;
                let [actor] = grants.get(grant)?.as_array()?.as_slice() else {
                    return None;
                };
                Some((grant, actor.as_str()?))
            })
            .collect::<Vec<_>>();
        let [(grant, actor_id)] = owned.as_slice() else {
            continue;
        };
        let actor = &i.actors[*actor_id];
        if actor
            .get("modList")
            .is_some_and(|v| !v.is_null() && !v.as_array().is_some_and(Vec::is_empty))
        {
            continue;
        }
        let Some(action) = actor["skillList"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_str)
        else {
            continue;
        };
        let (element, part) = match action {
            "FrostBoltSkeletonMageMinion" => ("cold", "Ice Shard · Projectile"),
            "ArcSkeletonMageMinion" => ("lightning", "Arc · primary hit"),
            _ => continue,
        };
        let raw = &i.raw_skills[action];
        let export = &i.actor_actions[action];
        let types = raw["active_skill"]["types"]
            .as_array()
            .ok_or("Missing current caster action types.")?;
        if !types.iter().any(|t| t == "Spell")
            || !types.iter().any(|t| t == "Hit")
            || types
                .iter()
                .any(|t| t == "Cooldown" || t == "DetonatesAfterTime")
        {
            continue;
        }
        let derive = (|| -> Option<Value> {
            let raw_set = raw["stat_sets"].as_array()?.first()?;
            let exp_set = export["statSets"].as_array()?.first()?;
            if raw_set["id"] != action || raw["active_skill"]["display_name"] != export["name"] {
                return None;
            }
            let cast = raw["cast_time"].as_f64()? / 1000.;
            let crit = raw_set["static"]["crit_chance"].as_f64()? / 100.;
            if !near(cast, export["castTime"].as_f64()?)
                || !(0.01..=10.).contains(&cast)
                || !near(crit, export["levels"][0]["critChance"].as_f64()?)
                || !(0. ..=100.).contains(&crit)
            {
                return None;
            }
            let base = raw_set["base_effectiveness"].as_f64()?;
            let inc = raw_set["incremental_effectiveness"].as_f64()?;
            let damage_inc = raw_set["damage_incremental_effectiveness"].as_f64()?;
            for (raw, exp) in [
                (base, "baseEffectiveness"),
                (inc, "incrementalEffectiveness"),
                (damage_inc, "damageIncrementalEffectiveness"),
            ] {
                if !raw.is_finite() || raw < 0. || !near(raw, exp_set[exp].as_f64()?) {
                    return None;
                }
            }
            let stats = raw_set["static"]["stats"].as_array()?;
            let ids = [
                format!("spell_minimum_base_{element}_damage"),
                format!("spell_maximum_base_{element}_damage"),
            ];
            let mut coefficient = [0.; 2];
            for (j, id) in ids.iter().enumerate() {
                let stat = stats.get(j)?;
                if stat["id"] != *id
                    || stat["interpolation"] != 3
                    || stat["interpolation_base"] != "DamageValue"
                    || exp_set["stats"][j] != *id
                {
                    return None;
                }
                coefficient[j] = stat["float_value"].as_f64()?;
            }
            let rows = exp_set["levels"].as_array()?;
            if rows.is_empty() || rows.len() >= 5 {
                return None;
            }
            let formula = |level: f64| -> Option<[f64; 2]> {
                let x = base_constant
                    * base
                    * (1. + inc * (level - 1.))
                    * (1. + damage_inc).powf(level - 1.);
                let result = [(x * coefficient[0]).round(), (x * coefficient[1]).round()];
                (result[0].is_finite()
                    && result[1].is_finite()
                    && result[0] >= 0.
                    && result[1] > 0.
                    && result[0] <= result[1])
                    .then_some(result)
            };
            let mut observed = BTreeMap::<u64, [f64; 2]>::new();
            for (j, row) in rows.iter().enumerate() {
                if row["statInterpolation"][0] != 3
                    || row["statInterpolation"][1] != 3
                    || !near(row["1"].as_f64()?, coefficient[0])
                    || !near(row["2"].as_f64()?, coefficient[1])
                {
                    return None;
                }
                let level = row["actorLevel"].as_f64()?;
                let source_rank = &raw_set["per_level"][(j + 1).to_string()];
                let source_level = source_rank["actor_level"]
                    .as_f64()
                    .or_else(|| raw_set["static"]["actor_level"].as_f64())?;
                if !near(level, source_level) {
                    return None;
                }
                let expected = formula(level)?;
                let mut exact = expected;
                for (k, v) in expected.iter().enumerate() {
                    let actual = source_rank["stats"][k]["value"]
                        .as_f64()
                        .or_else(|| stats.get(k)?["value"].as_f64())?;
                    // At actor level 1 the official Storm Mage tooltip
                    // explicitly records 1 instead of rounded 0. Preserve
                    // that exact row; do not infer an unrecorded clamp.
                    if actual != *v && !(*v == 0. && actual == 1.) {
                        return None;
                    }
                    exact[k] = actual;
                }
                if level.fract() == 0. {
                    observed.insert(level as u64, exact);
                }
            }
            let mut bounds = BTreeMap::new();
            for (j, lv) in levels.iter().enumerate() {
                let level = lv.as_f64()?;
                let rank = (j + 1).to_string();
                if i.level_scaling["minion_gem_level"][&rank]["minion_level"].as_f64()
                    != Some(level)
                {
                    return None;
                }
                let calculated = formula(level)?;
                let exact = observed.get(&(level as u64)).copied();
                if exact.is_none() && calculated[0] == 0. {
                    continue;
                }
                let [low, high] = exact.unwrap_or(calculated);
                bounds.insert(rank, json!([low, high, 1]));
            }
            Some(
                json!({"schema":1,"grant":grant,"actor":actor_id,"action":action,"name":part,"element":element,"attack":false,"seconds":cast,"crit":crit,"levels":bounds,"source":"Exact current actor-level type-3 spell effectiveness interpolation; primary action only"}),
            )
        })();
        if let Some(projected) = derive {
            gem.detail["sourceMinionBasic"] = projected;
            spells += 1;
        }
    }
    Ok(count + spells)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires exact independently captured official current-version semantic/calculator source"]
    fn current_minion_basic_curves_are_derived_from_exact_actor_data() {
        let root =
            std::path::PathBuf::from(std::env::var_os("EXILE_DIRECT_CURRENT_SOURCE").unwrap());
        let read = |file: &str| {
            serde_json::from_slice::<Value>(&std::fs::read(root.join(file)).unwrap()).unwrap()
        };
        let semantic = |file: &str| read(&format!("direct-semantic-export/{file}.min.json"));
        let calc = |file: &str| read(&format!("direct-calculator-export/{file}.min.json"));
        let skills = semantic("skills");
        let mut gems =
            crate::source_skills::normalize_gems(&semantic("skill_gems"), &skills).unwrap();
        let actors = calc("Minions");
        let actions = calc("Skills/minion");
        let misc = calc("Misc");
        let scaling = semantic("level_scaling");
        let monster = semantic("default_monster_stats");
        let make = |g: &mut BTreeMap<String, SourceGem>, a: &Value| {
            apply_basic_attacks(
                g,
                Inputs {
                    raw_skills: &skills,
                    actors: a,
                    actor_actions: &actions,
                    misc: &misc,
                    level_scaling: &scaling,
                    default_monster_stats: &monster,
                },
            )
        };
        let count = make(&mut gems, &actors).unwrap();
        let brute = &gems["Metadata/Items/Gems/SkillGemSkeletalBrute"].detail["sourceMinionBasic"];
        assert_eq!(brute["levels"]["20"], json!([342., 636., 1]));
        assert_eq!(brute["seconds"], 1.75);
        let sniper = gems
            .values()
            .find(|r| r.detail["sourceMinionBasic"]["actor"] == "RaisedSkeletonSniper")
            .unwrap();
        assert_eq!(
            sniper.detail["sourceMinionBasic"]["levels"]["20"],
            json!([164., 304., 1])
        );
        assert_eq!(sniper.detail["sourceMinionBasic"]["seconds"], 1.5);
        let mut changed = actors.clone();
        changed["RaisedSkeletonBrute"]["damage"] = json!(3.0);
        make(&mut gems, &changed).unwrap();
        assert_eq!(
            gems["Metadata/Items/Gems/SkillGemSkeletalBrute"].detail["sourceMinionBasic"]["levels"]
                ["20"],
            json!([428., 795., 1])
        );
        println!("{count} gem rows with current-source actor basic damage and cadence");
        assert!(count >= 5);
    }
}
